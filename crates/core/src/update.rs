//! Updating from the project's GitHub releases: find the newest release (test builds included), and download its
//! file for this platform, checked against the SHA-256 GitHub publishes. Installing is the platform's job; on
//! Android the system installer only accepts an APK signed with the same key as the installed app.

use std::io::{Read, Write};
use std::path::Path;

use sha2::Digest;

pub const RELEASES: &str = "https://api.github.com/repos/Tom-Neverwinter/snowbeat";

/// A release's version and the file for this platform.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// "0.2.1" (the tag without its "v").
    pub version: String,
    pub name: String,
    pub url: String,
    /// Lowercase hex, when GitHub gave one.
    pub sha256: Option<String>,
    pub size: u64,
}

/// The newest release that has a file whose name ends with `suffix` ("-arm64.apk", "-windows-x64.exe").
pub fn latest(base: &str, suffix: &str) -> Result<Option<Release>, String> {
    let mut res = crate::net::agent()
        .get(format!("{base}/releases?per_page=10"))
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| crate::net::error_text(&e))?;
    if res.status().as_u16() != 200 {
        return Err(format!("HTTP {}", res.status().as_u16()));
    }
    let body = res.body_mut().with_config().limit(4 << 20).read_to_string().map_err(|e| crate::net::error_text(&e))?;
    Ok(pick(&body, suffix))
}

/// From GitHub's list of releases (newest first): the first one, not a draft, with a matching file.
fn pick(body: &str, suffix: &str) -> Option<Release> {
    // releases are split on "assets_url", a key only release objects have
    let parts: Vec<&str> = body.split("\"assets_url\"").skip(1).collect();
    for rel in parts {
        let Some(tag) = json_str(rel, "tag_name") else { continue };
        if rel.contains("\"draft\": true") || rel.contains("\"draft\":true") {
            continue;
        }
        // each asset ends with its "browser_download_url"; its name (the first "name" after the asset starts), size
        // and digest come before it. The first asset starts at "assets", after the release's own name.
        let assets = &rel[rel.find("\"assets\"").unwrap_or(0)..];
        let pieces: Vec<&str> = assets.split("\"browser_download_url\"").collect();
        for (i, asset) in pieces.iter().enumerate().take(pieces.len().saturating_sub(1)) {
            let Some(at) = asset.find("\"name\"") else { continue };
            let asset = &asset[at..];
            let Some(name) = json_str(asset, "name") else { continue };
            if !name.ends_with(suffix) {
                continue;
            }
            let url = json_str(&format!("\"u\"{}", pieces[i + 1]), "u")?;
            let sha256 = json_str(asset, "digest").and_then(|d| d.strip_prefix("sha256:").map(str::to_ascii_lowercase));
            let size = json_num(asset, "size").unwrap_or(0);
            return Some(Release { version: tag.trim_start_matches('v').to_string(), name, url, sha256, size });
        }
    }
    None
}

/// A string value after `"key":`, spaces allowed around the colon.
fn json_str(s: &str, key: &str) -> Option<String> {
    let at = s.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = s[at..].trim_start().strip_prefix(':')?.trim_start();
    crate::lastfm::json_str(&format!("\"v\":{rest}"), "v")
}

fn json_num(s: &str, key: &str) -> Option<u64> {
    let at = s.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = s[at..].trim_start().strip_prefix(':')?.trim_start();
    rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// Whether `candidate` ("0.3.0") is newer than `current` ("0.2.1"): numeric parts compared in order.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let parts = |v: &str| v.split(['.', '-']).map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    let (a, b) = (parts(candidate), parts(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// Downloads `rel` to `dest`, calling `progress(done, total)`; fails, deleting the file, if the SHA-256 differs.
pub fn download(rel: &Release, dest: &Path, mut progress: impl FnMut(u64, u64)) -> Result<(), String> {
    let mut res = crate::net::stream_agent().get(&rel.url).call().map_err(|e| crate::net::error_text(&e))?;
    if res.status().as_u16() != 200 {
        return Err(format!("HTTP {}", res.status().as_u16()));
    }
    let mut reader = res.body_mut().as_reader();
    let tmp = dest.with_extension("part");
    let result = (|| {
        let mut out = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        let mut hash = sha2::Sha256::new();
        let (mut done, mut buf) = (0u64, vec![0u8; 64 << 10]);
        loop {
            let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            hash.update(&buf[..n]);
            done += n as u64;
            progress(done, rel.size);
        }
        out.sync_all().map_err(|e| e.to_string())?;
        let hex: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        match &rel.sha256 {
            Some(want) if *want != hex => Err("the download doesn't match GitHub's checksum".to_string()),
            _ if rel.size > 0 && done != rel.size => Err("the download was cut short".to_string()),
            _ => Ok(()),
        }
    })();
    match result {
        Ok(()) => std::fs::rename(&tmp, dest).map_err(|e| e.to_string()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"[
  {
    "url": "https://api.github.com/repos/o/r/releases/2",
    "assets_url": "https://api.github.com/repos/o/r/releases/2/assets",
    "tag_name": "v0.3.0",
    "draft": true,
    "assets": [ { "url": "x", "name": "snowbeat-0.3.0-arm64.apk", "size": 5, "digest": null,
      "browser_download_url": "https://example/d.apk" } ]
  },
  {
    "url": "https://api.github.com/repos/o/r/releases/1",
    "assets_url": "https://api.github.com/repos/o/r/releases/1/assets",
    "tag_name": "v0.2.1",
    "draft": false,
    "prerelease": true,
    "assets": [
      { "url": "a", "name": "Snowbeat-0.2.1-windows-x64.exe", "size": 9, "digest": "sha256:AA",
        "browser_download_url": "https://example/w.exe" },
      { "url": "b", "name": "snowbeat-0.2.1-arm64.apk", "size": 16209833, "digest": "sha256:97ab",
        "browser_download_url": "https://example/a.apk" }
    ]
  }
]"#;

    #[test]
    fn picks_the_newest_published_release_and_the_right_file() {
        let apk = pick(LIST, "-arm64.apk").unwrap();
        assert_eq!(apk, Release {
            version: "0.2.1".into(),
            name: "snowbeat-0.2.1-arm64.apk".into(),
            url: "https://example/a.apk".into(),
            sha256: Some("97ab".into()),
            size: 16209833,
        });
        assert_eq!(pick(LIST, "-windows-x64.exe").unwrap().url, "https://example/w.exe");
        assert_eq!(pick(LIST, ".dmg"), None);
    }

    #[test]
    fn version_order() {
        assert!(is_newer("0.3.0", "0.2.1"));
        assert!(is_newer("0.2.10", "0.2.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("0.2.1", "0.2.1"));
        assert!(!is_newer("0.2.0", "0.2.1"));
    }

    #[test]
    fn download_checks_the_checksum() {
        use std::net::TcpListener;
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in l.incoming().take(2) {
                let mut s = s.unwrap();
                let mut b = [0u8; 2048];
                let _ = s.read(&mut b);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello");
            }
        });
        let dir = std::env::temp_dir().join(format!("snowbeat-update-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("u.apk");
        let good = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        let mut rel = Release { version: "1".into(), name: "u".into(), url: format!("http://127.0.0.1:{port}/u"), sha256: Some("00".into()), size: 5 };
        assert!(download(&rel, &dest, |_, _| {}).is_err());
        assert!(!dest.exists() && !dest.with_extension("part").exists(), "a bad download is deleted");
        rel.sha256 = Some(good.into());
        let mut last = 0;
        download(&rel, &dest, |d, _| last = d).unwrap();
        assert_eq!((std::fs::read(&dest).unwrap(), last), (b"hello".to_vec(), 5));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
#[test]
#[ignore = "asks GitHub"]
fn live_release_list_parses() {
    let r = latest(RELEASES, "-arm64.apk").unwrap().unwrap();
    eprintln!("{r:?}");
    assert!(r.url.ends_with("-arm64.apk") && r.sha256.as_deref().is_some_and(|h| h.len() == 64) && r.size > 1_000_000);
}
