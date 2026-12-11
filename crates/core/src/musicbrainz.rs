//! MusicBrainz (musicbrainz.org, free, no key) for fixing a song's tags: search recordings by title, artist and
//! length, and offer each as the tags of its best release. Only when the user asks; nothing is written here.

use serde_json::Value;

pub const MUSICBRAINZ: &str = "https://musicbrainz.org";

/// One recording as tags.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Match {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub year: u32,
    pub track: u32,
    pub length_ms: u64,
    /// MusicBrainz's own 0–100 search score.
    pub score: u32,
}

/// Up to 5 recordings matching `title` and `artist` (either may be empty, not both), closest length first among
/// equally good matches. `version` goes in the User-Agent, which MusicBrainz requires to name the app.
pub fn search(base: &str, version: &str, title: &str, artist: &str, length_ms: u64) -> Result<Vec<Match>, String> {
    let found = search_once(base, version, title, artist, length_ms)?;
    let clean = clean_title(title);
    if !found.is_empty() || clean == title.trim() || clean.is_empty() {
        return Ok(found);
    }
    // a video-style title ("Song | Game OST [Official]"): the song's own name, then without the uploader as artist,
    // a second apart (MusicBrainz allows about one request a second)
    for a in [artist, ""] {
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let found = search_once(base, version, &clean, a, length_ms)?;
        if !found.is_empty() {
            return Ok(found);
        }
    }
    Ok(Vec::new())
}

/// "Queen's Gold | The Division 2 OST (Official Audio) [HD]" → "Queen's Gold".
fn clean_title(title: &str) -> String {
    let mut t = title.split(" | ").next().unwrap_or("").to_string();
    for (open, close) in [('(', ')'), ('[', ']')] {
        while let (Some(a), Some(b)) = (t.find(open), t.find(close)) {
            if b < a {
                break;
            }
            t.replace_range(a..=b, "");
        }
    }
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn search_once(base: &str, version: &str, title: &str, artist: &str, length_ms: u64) -> Result<Vec<Match>, String> {
    let quote = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
    let mut q = Vec::new();
    if !title.trim().is_empty() {
        q.push(format!("recording:{}", quote(title.trim())));
    }
    if !artist.trim().is_empty() {
        q.push(format!("artist:{}", quote(artist.trim())));
    }
    if q.is_empty() {
        return Err("needs a title or an artist".into());
    }
    request(base, version, &q.join(" AND "), length_ms)
}

/// The recordings with these MusicBrainz IDs (from AcoustID), as tags, closest length first.
pub fn by_ids(base: &str, version: &str, ids: &[String], length_ms: u64) -> Result<Vec<Match>, String> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let q: Vec<String> = ids.iter().take(10).map(|id| format!("rid:{id}")).collect();
    request(base, version, &q.join(" OR "), length_ms)
}

fn request(base: &str, version: &str, query: &str, length_ms: u64) -> Result<Vec<Match>, String> {
    let mut tries = 0;
    let mut res = loop {
        let res = crate::net::agent()
            .get(format!("{base}/ws/2/recording"))
            .query("query", query)
            .query("fmt", "json")
            .query("limit", "15")
            .header("User-Agent", format!("Snowbeat/{version} ( https://github.com/Tom-Neverwinter/snowbeat )"))
            .call()
            .map_err(|e| crate::net::error_text(&e))?;
        match res.status().as_u16() {
            200 => break res,
            // throttled (often all of MusicBrainz at once, X-RateLimit-Zone: global): wait as long as it says
            503 if tries < 3 => {
                tries += 1;
                let wait = res.headers().get("retry-after").and_then(|v| v.to_str().ok()?.trim().parse::<u64>().ok()).unwrap_or(1);
                std::thread::sleep(std::time::Duration::from_millis(wait.clamp(1, 5) * 1000 + 200));
            }
            503 => return Err("busy, try again in a minute".into()),
            c => return Err(format!("HTTP {c}")),
        }
    };
    let body = res.body_mut().with_config().limit(8 << 20).read_to_string().map_err(|e| crate::net::error_text(&e))?;
    Ok(parse(&body, length_ms))
}

fn parse(body: &str, length_ms: u64) -> Vec<Match> {
    let Ok(v) = serde_json::from_str::<Value>(body) else { return Vec::new() };
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let credit = |v: &Value| {
        v.get("artist-credit").and_then(Value::as_array).map_or(String::new(), |a| {
            a.iter().map(|c| format!("{}{}", s(c, "name"), s(c, "joinphrase"))).collect()
        })
    };
    let year = |d: &str| d.get(..4).and_then(|y| y.parse().ok()).unwrap_or(0);
    let mut out: Vec<Match> = v["recordings"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            let artist = credit(r);
            let releases = r["releases"].as_array().cloned().unwrap_or_default();
            // an official album first, then the earliest release
            let rank = |rel: &Value| {
                let official = s(rel, "status") == "Official";
                let album = rel["release-group"]["primary-type"].as_str() == Some("Album");
                let date = s(rel, "date");
                (!official, !album, if date.is_empty() { "9999".to_string() } else { date })
            };
            let best = releases.iter().min_by_key(|rel| rank(rel));
            let (album, album_artist, date, track) = best.map_or((String::new(), String::new(), String::new(), 0), |rel| {
                // "number" is what's printed ("7", or "A3" on vinyl); "position" is always the count on the disc
                let t = &rel["media"][0]["track"][0];
                let track = t["number"].as_str().and_then(|n| n.parse().ok()).or_else(|| t["position"].as_u64().map(|n| n as u32)).unwrap_or(0);
                let aa = credit(rel);
                (s(rel, "title"), if aa.is_empty() { artist.clone() } else { aa }, s(rel, "date"), track)
            });
            // the year of the album these tags name; the recording's first release when it has none
            let first = s(r, "first-release-date");
            Match {
                title: s(r, "title"),
                album,
                album_artist,
                year: if date.is_empty() { year(&first) } else { year(&date) },
                track,
                length_ms: r["length"].as_u64().unwrap_or(0),
                score: r["score"].as_u64().unwrap_or(0) as u32,
                artist,
            }
        })
        .collect();
    let off = |m: &Match| if length_ms == 0 || m.length_ms == 0 { u64::MAX / 2 } else { m.length_ms.abs_diff(length_ms) };
    // a length within 3 s counts as the same song; among those, the better score
    out.sort_by_key(|m| (off(m) > 3000, std::cmp::Reverse(m.score), off(m)));
    out.dedup_by(|a, b| a.title == b.title && a.artist == b.artist && a.album == b.album);
    out.truncate(5);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = r#"{"recordings":[
      {"id":"1","score":100,"title":"Skyfall","length":200000,
       "artist-credit":[{"name":"Adele","joinphrase":""}],
       "releases":[{"title":"Skyfall (Karaoke)","status":"Official","date":"2013","release-group":{"primary-type":"Single"},
                    "media":[{"track":[{"number":"2"}]}]}]},
      {"id":"2","score":95,"title":"Skyfall","length":286000,"first-release-date":"2012-10-05",
       "artist-credit":[{"name":"Adele","joinphrase":" & "},{"name":"Paul Epworth","joinphrase":""}],
       "releases":[
         {"title":"Skyfall","status":"Official","date":"2012-10-05","release-group":{"primary-type":"Single"},
          "media":[{"track":[{"number":"1"}]}]},
         {"title":"Bond Hits","status":"Official","date":"2014-01-01","release-group":{"primary-type":"Album"},
          "artist-credit":[{"name":"Various Artists","joinphrase":""}],
          "media":[{"track":[{"number":"7"}]}]},
         {"title":"Bootleg","status":"Bootleg","date":"2011","release-group":{"primary-type":"Album"},"media":[]},
         {"title":"Bond Hits (vinyl)","status":"Official","date":"2013-06-01","release-group":{"primary-type":"Album"},
          "media":[{"track":[{"number":"A3","position":3}]}]}
       ]}
    ]}"#;

    #[test]
    fn closest_length_first_and_the_official_album_release() {
        let m = parse(BODY, 287_000);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0], Match {
            title: "Skyfall".into(),
            artist: "Adele & Paul Epworth".into(),
            album: "Bond Hits (vinyl)".into(),
            album_artist: "Adele & Paul Epworth".into(),
            year: 2013,
            track: 3,
            length_ms: 286_000,
            score: 95,
        });
        assert_eq!((m[1].album.as_str(), m[1].album_artist.as_str(), m[1].track, m[1].year), ("Skyfall (Karaoke)", "Adele", 2, 2013));
        // no length to go on: the better score first
        assert_eq!(parse(BODY, 0)[0].score, 100);
        assert!(parse("not json", 0).is_empty());
    }

    #[test]
    fn video_titles_are_cut_to_the_song() {
        assert_eq!(clean_title("Queen's Gold  | Tom Clancy's The Division 2: Warlords of New York"), "Queen's Gold");
        assert_eq!(clean_title("Song Name (Official Audio) [HD]"), "Song Name");
        assert_eq!(clean_title("Plain"), "Plain");
    }
}

#[cfg(test)]
#[test]
#[ignore = "asks MusicBrainz"]
fn live_search_finds_a_known_song() {
    let m = search(MUSICBRAINZ, "test", "Bohemian Rhapsody", "Queen", 354_000).unwrap();
    eprintln!("{m:#?}");
    assert!(m.first().is_some_and(|m| m.artist.contains("Queen") && m.year >= 1975 && !m.album.is_empty()));
}
