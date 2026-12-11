//! Artist bios from Wikipedia's page summaries: free, no key or account. Text is CC BY-SA, credited where shown.

/// English Wikipedia. shortcut: English only; use the phone's language's Wikipedia if people ask.
pub const WIKIPEDIA: &str = "https://en.wikipedia.org";

/// Words in a page's one-line description that mark it as being about a musician or band.
const MUSIC: [&str; 15] = [
    "band", "singer", "musician", "rapper", "songwriter", "composer", "group", "duo", "trio", "dj", "disc jockey", "guitarist",
    "pianist", "drummer", "orchestra",
];

/// The first paragraph of the artist's Wikipedia page, as plain text; `Ok(None)` when no page about a musician is
/// found. Tries the name, then "(band)", "(musician)", "(singer)", "(rapper)" for names shared with other things.
pub fn artist_bio(base: &str, artist: &str) -> Result<Option<String>, String> {
    for suffix in ["", " (band)", " (musician)", " (singer)", " (rapper)"] {
        let title = format!("{artist}{suffix}").replace(' ', "_");
        let mut res = crate::net::agent()
            .get(format!("{base}/api/rest_v1/page/summary/{}", encode(&title)))
            .call()
            .map_err(|e| crate::net::error_text(&e))?;
        match res.status().as_u16() {
            404 => continue,
            200 => {}
            c => return Err(format!("HTTP {c}")),
        }
        let body = res.body_mut().with_config().limit(1 << 20).read_to_string().map_err(|e| crate::net::error_text(&e))?;
        if let Some(text) = musical_extract(&body) {
            return Ok(Some(text));
        }
    }
    Ok(None)
}

/// The summary's text, if the page is an ordinary one about music.
fn musical_extract(body: &str) -> Option<String> {
    if crate::lastfm::json_str(body, "type").as_deref() != Some("standard") {
        return None;
    }
    let desc = crate::lastfm::json_str(body, "description")?.to_lowercase();
    let musical = desc.split(|c: char| !c.is_alphanumeric()).any(|w| MUSIC.iter().any(|m| !m.contains(' ') && w == *m))
        || MUSIC.iter().any(|m| m.contains(' ') && desc.contains(m))
        || desc.contains("singer-songwriter");
    if !musical {
        return None;
    }
    crate::lastfm::json_str(body, "extract").filter(|t| !t.trim().is_empty())
}

/// A page title for a URL path: letters, digits and `_-.()` as they are, the rest as %XX UTF-8 bytes.
fn encode(title: &str) -> String {
    let mut out = String::new();
    for b in title.bytes() {
        if b.is_ascii_alphanumeric() || b"_-.()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_music_pages_count() {
        let page = |t: &str, d: &str| format!(r#"{{"type":"{t}","description":"{d}","extract":"About them."}}"#);
        assert_eq!(musical_extract(&page("standard", "British rock band")).as_deref(), Some("About them."));
        assert_eq!(musical_extract(&page("standard", "English singer-songwriter (born 1988)")).as_deref(), Some("About them."));
        assert_eq!(musical_extract(&page("standard", "Liberation from repeated rebirth")), None);
        assert_eq!(musical_extract(&page("disambiguation", "Topics referred to by the same term")), None);
        assert_eq!(musical_extract(&page("standard", "Grouping of stars")), None, "whole words only");
        assert_eq!(encode("Sigur Rós (band)"), "Sigur%20R%C3%B3s%20(band)");
    }

    #[test]
    fn falls_through_to_the_band_page() {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut paths = Vec::new();
            for _ in 0..2 {
                let (mut c, _) = l.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = c.read(&mut buf).unwrap();
                let path = String::from_utf8_lossy(&buf[..n]).split_whitespace().nth(1).unwrap().to_string();
                let body = if path.ends_with("(band)") {
                    r#"{"type":"standard","description":"American rock band","extract":"Nirvana was a band."}"#
                } else {
                    r#"{"type":"standard","description":"Liberation from rebirth","extract":"A concept."}"#
                };
                write!(c, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                paths.push(path);
            }
            paths
        });
        assert_eq!(artist_bio(&base, "Nirvana").unwrap().as_deref(), Some("Nirvana was a band."));
        assert_eq!(server.join().unwrap(), ["/api/rest_v1/page/summary/Nirvana", "/api/rest_v1/page/summary/Nirvana_(band)"]);
    }
}
