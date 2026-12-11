//! Artist bios and photos from Wikipedia's page summaries: free, no key or account. Text is CC BY-SA, credited where shown.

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
    Ok(summary(base, artist)?.and_then(|body| crate::lastfm::json_str(&body, "extract")).filter(|t| !t.trim().is_empty()))
}

/// The picture on the artist's Wikipedia page (its ~330 px thumbnail), as image bytes; `Ok(None)` when there's none.
pub fn artist_image(base: &str, artist: &str) -> Result<Option<Vec<u8>>, String> {
    // "source" first appears under "thumbnail"
    let Some(url) = summary(base, artist)?.and_then(|body| crate::lastfm::json_str(&body, "source")).filter(|u| u.starts_with("http")) else {
        return Ok(None);
    };
    let mut img = crate::net::agent().get(&url).call().map_err(|e| crate::net::error_text(&e))?;
    img.body_mut().with_config().limit(10 << 20).read_to_vec().map(Some).map_err(|e| crate::net::error_text(&e))
}

/// The summary JSON of the artist's page about music, trying the name and then the suffixed titles.
fn summary(base: &str, artist: &str) -> Result<Option<String>, String> {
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
        if is_musical(&body) {
            return Ok(Some(body));
        }
    }
    Ok(None)
}

/// Whether the summary is of an ordinary page about music.
fn is_musical(body: &str) -> bool {
    if crate::lastfm::json_str(body, "type").as_deref() != Some("standard") {
        return false;
    }
    let Some(desc) = crate::lastfm::json_str(body, "description").map(|d| d.to_lowercase()) else { return false };
    desc.split(|c: char| !c.is_alphanumeric()).any(|w| MUSIC.iter().any(|m| !m.contains(' ') && w == *m))
        || MUSIC.iter().any(|m| m.contains(' ') && desc.contains(m))
        || desc.contains("singer-songwriter")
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
        assert!(is_musical(&page("standard", "British rock band")));
        assert!(is_musical(&page("standard", "English singer-songwriter (born 1988)")));
        assert!(!is_musical(&page("standard", "Liberation from repeated rebirth")));
        assert!(!is_musical(&page("disambiguation", "Topics referred to by the same term")));
        assert!(!is_musical(&page("standard", "Grouping of stars")), "whole words only");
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

    #[test]
    fn fetches_the_page_picture() {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let summary = format!(
            r#"{{"type":"standard","description":"English rock band","thumbnail":{{"source":"{base}/img.jpg","width":330}},"originalimage":{{"source":"{base}/big.jpg"}}}}"#
        );
        let server = std::thread::spawn(move || {
            let mut paths = Vec::new();
            for _ in 0..2 {
                let (mut c, _) = l.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = c.read(&mut buf).unwrap();
                let path = String::from_utf8_lossy(&buf[..n]).split_whitespace().nth(1).unwrap().to_string();
                let body = if path == "/img.jpg" { "JPEG" } else { summary.as_str() };
                write!(c, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
                paths.push(path);
            }
            paths
        });
        assert_eq!(artist_image(&base, "Muse").unwrap().as_deref(), Some(&b"JPEG"[..]));
        assert_eq!(server.join().unwrap(), ["/api/rest_v1/page/summary/Muse", "/img.jpg"]);
    }
}
