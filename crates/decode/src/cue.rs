//! CUE sheets: one big file (an album rip) shown and played as its tracks. A track's path is the cue file's path
//! with `#NN` after it (`Album.cue#03`); the decoder opens the real file and plays just that stretch.
//! shortcut: only single-FILE sheets; with several FILE lines each file is a song already, so the sheet is ignored.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CueTrack {
    pub n: u32,
    pub title: String,
    pub performer: String,
    pub start_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cue {
    /// The audio file the sheet describes (resolved next to the sheet).
    pub file: PathBuf,
    pub album: String,
    pub performer: String,
    pub genre: String,
    pub year: u32,
    pub tracks: Vec<CueTrack>,
}

impl Cue {
    /// Where track `n` starts and ends (`None` = to the end of the file), in ms.
    pub fn span(&self, n: u32) -> Option<(u64, Option<u64>)> {
        let i = self.tracks.iter().position(|t| t.n == n)?;
        Some((self.tracks[i].start_ms, self.tracks.get(i + 1).map(|t| t.start_ms)))
    }
}

/// `Album.cue#03` for track 3 of `Album.cue`.
pub fn track_path(cue: &Path, n: u32) -> PathBuf {
    let mut s = cue.as_os_str().to_owned();
    s.push(format!("#{n:02}"));
    PathBuf::from(s)
}

/// The sheet and track number of a `….cue#NN` path; `None` for an ordinary file.
pub fn split(path: &Path) -> Option<(PathBuf, u32)> {
    let s = path.to_str()?;
    let (cue, n) = s.rsplit_once('#')?;
    if !cue.to_ascii_lowercase().ends_with(".cue") || n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((PathBuf::from(cue), n.parse().ok()?))
}

/// Reads a sheet (UTF-8, or Windows-1252 as old rippers wrote them). `None` if it isn't a usable single-file sheet.
pub fn parse(cue_path: &Path) -> Option<Cue> {
    let bytes = std::fs::read(cue_path).ok()?;
    let text = match std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)) {
        Ok(t) => t.to_string(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(&bytes).0.into_owned(),
    };
    let mut cue = Cue::default();
    let mut files = 0;
    for line in text.lines() {
        let line = line.trim();
        let (cmd, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        let cur = cue.tracks.last_mut();
        match cmd.to_ascii_uppercase().as_str() {
            "FILE" => {
                files += 1;
                cue.file = cue_path.with_file_name(quoted(rest));
            }
            "TRACK" => cue.tracks.push(CueTrack { n: rest.split_whitespace().next()?.parse().ok()?, start_ms: u64::MAX, ..CueTrack::default() }),
            "TITLE" => match cur {
                Some(t) => t.title = quoted(rest),
                None => cue.album = quoted(rest),
            },
            "PERFORMER" => match cur {
                Some(t) => t.performer = quoted(rest),
                None => cue.performer = quoted(rest),
            },
            "INDEX" => {
                let mut w = rest.split_whitespace();
                if let (Some("01"), Some(at), Some(t)) = (w.next(), w.next(), cur) {
                    t.start_ms = msf_ms(at)?;
                }
            }
            "REM" => {
                let (k, v) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                match k.to_ascii_uppercase().as_str() {
                    "GENRE" => cue.genre = quoted(v.trim()),
                    "DATE" => cue.year = v.trim().get(..4).and_then(|y| y.parse().ok()).unwrap_or(0),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    cue.tracks.retain(|t| t.start_ms != u64::MAX);
    (files == 1 && !cue.tracks.is_empty()).then_some(cue)
}

fn quoted(s: &str) -> String {
    s.strip_prefix('"').and_then(|s| s.rsplit_once('"')).map_or(s, |(v, _)| v).trim().to_string()
}

/// `mm:ss:ff` with 75 frames a second.
fn msf_ms(s: &str) -> Option<u64> {
    let mut p = s.split(':').map(|v| v.parse::<u64>().ok());
    let (m, sec, f) = (p.next()??, p.next()??, p.next()??);
    Some(m * 60_000 + sec * 1000 + f * 1000 / 75)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_sheet_and_its_track_paths() {
        let dir = std::env::temp_dir().join(format!("cue-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("Album.cue");
        std::fs::write(
            &p,
            "REM GENRE \"Jazz\"\nREM DATE 1959\nPERFORMER \"Band\"\nTITLE \"Live\"\nFILE \"Album.flac\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"One\"\n    INDEX 00 00:00:00\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE \"Two\"\n    PERFORMER \"Guest\"\n    INDEX 01 03:20:37\n",
        )
        .unwrap();
        let c = parse(&p).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!((c.album.as_str(), c.performer.as_str(), c.genre.as_str(), c.year), ("Live", "Band", "Jazz", 1959));
        assert_eq!(c.file, dir.join("Album.flac"));
        assert_eq!(c.tracks.len(), 2);
        assert_eq!((c.tracks[1].title.as_str(), c.tracks[1].performer.as_str(), c.tracks[1].start_ms), ("Two", "Guest", 200_493));
        assert_eq!(c.span(1), Some((0, Some(200_493))));
        assert_eq!(c.span(2), Some((200_493, None)));
        let t = track_path(&p, 2);
        assert_eq!(split(&t), Some((p.clone(), 2)));
        assert_eq!(split(Path::new("/m/Song #1.mp3")), None);
    }
}
