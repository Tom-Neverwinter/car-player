//! Lyrics: a `.lrc` file next to the song, else the lyrics tag inside it; LRC timestamps make them synced.

use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// When the line starts, for synced lyrics.
    pub at_ms: Option<u64>,
    pub text: String,
    /// Enhanced LRC word timings (`<00:12.30>word`): each word's start and its byte range end in `text`.
    pub words: Vec<(u64, usize)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    pub lines: Vec<Line>,
    pub synced: bool,
}

impl Lyrics {
    /// LRC (`[01:02.50]text`, several stamps per line, `[offset:+250]`, metadata tags dropped) or plain text.
    pub fn parse(text: &str) -> Lyrics {
        let text = text.trim_start_matches('\u{feff}');
        let mut offset: i64 = 0;
        let mut timed = Vec::new();
        let mut plain = Vec::new();
        for raw in text.lines() {
            let mut rest = raw.trim();
            let mut stamps = Vec::new();
            let mut meta = false;
            while let Some(inner) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
                let (tag, after) = inner;
                if let Some(ms) = parse_stamp(tag) {
                    stamps.push(ms);
                } else if let Some((k, v)) = tag.split_once(':') {
                    meta = true;
                    if k.trim().eq_ignore_ascii_case("offset") {
                        offset = v.trim().parse().unwrap_or(0);
                    }
                } else {
                    break;
                }
                rest = after;
            }
            if stamps.is_empty() {
                if !meta {
                    plain.push(raw.trim_end().to_string());
                }
                continue;
            }
            for ms in stamps {
                timed.push((ms, rest.trim().to_string()));
            }
        }
        if timed.is_empty() {
            while plain.last().is_some_and(|l| l.is_empty()) {
                plain.pop();
            }
            let start = plain.iter().position(|l| !l.is_empty()).unwrap_or(plain.len());
            return Lyrics {
                lines: plain[start..].iter().map(|t| Line { at_ms: None, text: t.clone(), words: Vec::new() }).collect(),
                synced: false,
            };
        }
        timed.sort_by_key(|t| t.0);
        // LRC's offset: positive shows the lines earlier
        let shift = |ms: u64| (ms as i64 - offset).max(0) as u64;
        let lines = timed
            .into_iter()
            .map(|(ms, raw)| {
                let (text, words) = word_stamps(&raw);
                Line { at_ms: Some(shift(ms)), text, words: words.into_iter().map(|(at, end)| (shift(at), end)).collect() }
            })
            .collect();
        Lyrics { lines, synced: true }
    }

    /// How much of line `i` has been sung at `pos_ms`, as a byte length of its text (word-synced lyrics only).
    pub fn sung_len(&self, i: usize, pos_ms: u64) -> Option<usize> {
        let words = &self.lines.get(i)?.words;
        if words.is_empty() {
            return None;
        }
        Some(words.iter().take_while(|w| w.0 <= pos_ms).last().map_or(0, |w| w.1))
    }

    /// The line being sung at `pos_ms`, for synced lyrics.
    pub fn current(&self, pos_ms: u64) -> Option<usize> {
        if !self.synced {
            return None;
        }
        self.lines.iter().rposition(|l| l.at_ms.is_some_and(|at| at <= pos_ms))
    }

    /// The song's lyrics: `song.lrc` beside it first, then the tags.
    pub fn load(song: &Path) -> Option<Lyrics> {
        Some(Lyrics::parse(&raw_text(song)?)).filter(|l| !l.lines.is_empty())
    }
}

/// The lyrics as written (LRC or plain): `song.lrc` beside the song, else its tags.
pub fn raw_text(song: &Path) -> Option<String> {
    std::fs::read(song.with_extension("lrc"))
        .ok()
        .map(|b| String::from_utf8(b.clone()).unwrap_or_else(|_| b.iter().map(|&c| c as char).collect()))
        .or_else(|| crate::decode::embedded_lyrics(song))
}

/// Removes `<mm:ss.xx>` word stamps from a line: the plain text, and each stamped word's (start, end byte in text).
fn word_stamps(raw: &str) -> (String, Vec<(u64, usize)>) {
    let mut text = String::new();
    let mut starts: Vec<(u64, usize)> = Vec::new(); // (time, start byte)
    let mut rest = raw;
    while let Some(i) = rest.find('<') {
        let Some(j) = rest[i..].find('>') else { break };
        match parse_stamp(&rest[i + 1..i + j]) {
            Some(ms) => {
                text.push_str(&rest[..i]);
                starts.push((ms, text.len()));
            }
            None => text.push_str(&rest[..i + j + 1]),
        }
        rest = &rest[i + j + 1..];
    }
    text.push_str(rest);
    // a word runs to the next stamp; a stamp at the very end only marks when the last word ends
    let mut words = Vec::new();
    for (k, &(ms, start)) in starts.iter().enumerate() {
        let end = starts.get(k + 1).map_or(text.len(), |n| n.1);
        if end > start {
            words.push((ms, end));
        }
    }
    let trimmed = text.trim_end().len();
    let lead = text.len() - text.trim_start().len();
    let words = words.into_iter().map(|(ms, end)| (ms, end.min(trimmed).saturating_sub(lead))).collect();
    (text.trim().to_string(), words)
}

/// `mm:ss`, `mm:ss.xx` or `mm:ss.xxx` in milliseconds.
fn parse_stamp(s: &str) -> Option<u64> {
    let (m, rest) = s.split_once(':')?;
    let m: u64 = m.trim().parse().ok()?;
    let (sec, frac) = rest.split_once(['.', ':']).unwrap_or((rest, ""));
    let sec: u64 = sec.trim().parse().ok()?;
    if sec >= 60 || !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let frac_ms = match frac.len() {
        0 => 0,
        1 => frac.parse::<u64>().ok()? * 100,
        2 => frac.parse::<u64>().ok()? * 10,
        _ => frac[..3].parse::<u64>().ok()?,
    };
    Some(m * 60_000 + sec * 1000 + frac_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_parses_stamps_offset_and_metadata() {
        let l = Lyrics::parse("\u{feff}[ti:Song]\n[ar:Band]\n[offset:+500]\n[00:12.00]First\n[00:05.5][01:00.25]Chorus\n\n[00:20]Last");
        assert!(l.synced);
        let got: Vec<_> = l.lines.iter().map(|x| (x.at_ms.unwrap(), x.text.as_str())).collect();
        assert_eq!(got, [(5000, "Chorus"), (11_500, "First"), (19_500, "Last"), (59_750, "Chorus")]);
        assert_eq!(l.current(0), None);
        assert_eq!(l.current(12_000), Some(1));
        assert_eq!(l.current(999_999), Some(3));
    }

    #[test]
    fn word_stamps_mark_how_far_the_line_is_sung() {
        let l = Lyrics::parse("[00:10.00]<00:10.00>Hello <00:11.00>bright <00:12.50>world<00:13.00>");
        assert_eq!(l.lines[0].text, "Hello bright world");
        assert_eq!(l.sung_len(0, 9_000), Some(0));
        assert_eq!(l.sung_len(0, 10_500), Some("Hello ".len()));
        assert_eq!(l.sung_len(0, 11_200), Some("Hello bright ".len()));
        assert_eq!(l.sung_len(0, 20_000), Some("Hello bright world".len()));
        assert_eq!(Lyrics::parse("[00:01.00]plain <b>").sung_len(0, 5000), None);
    }

    #[test]
    fn plain_text_stays_unsynced() {
        let l = Lyrics::parse("\nLine one\n\nLine two\n\n");
        assert!(!l.synced);
        assert_eq!(l.lines.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), ["Line one", "", "Line two"]);
        assert_eq!(l.current(5000), None);
        assert_eq!(parse_stamp("1:02.345"), Some(62_345));
        assert_eq!(parse_stamp("ar:Band"), None);
    }
}
