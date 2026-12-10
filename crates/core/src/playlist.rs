//! Playlist parsers and writers (`.m3u`, `.m3u8`, `.pls`, `.xspf`), following `docs/specs/formats/README.md` §5:
//! normalizes Windows/Unix separators, strips `file://` and percent-encoding, resolves relative paths against the
//! playlist's directory, and falls back to case-insensitive filename matching when moved from a PC to Android.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const PLAYLIST_EXTENSIONS: &[&str] = &["m3u", "m3u8", "pls", "xspf"];

/// Reads track references from an `.m3u`, `.m3u8`, `.pls`, or `.xspf` file and resolves each entry against
/// `playlist_path.parent()` or `known_by_filename` (lowercased filename -> full library path).
pub fn parse_playlist(playlist_path: &Path, known_by_filename: &HashMap<String, String>) -> Vec<PathBuf> {
    let Ok(bytes) = std::fs::read(playlist_path) else {
        return Vec::new();
    };
    let text = decode_text_lossy(&bytes);
    let ext = playlist_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();

    let raw_entries = match ext.as_str() {
        "pls" => parse_pls(&text),
        "xspf" => parse_xspf(&text),
        _ => parse_m3u(&text),
    };

    let base_dir = playlist_path.parent().unwrap_or_else(|| Path::new("."));
    let mut out = Vec::with_capacity(raw_entries.len());
    for raw in raw_entries {
        if let Some(resolved) = resolve_entry(&raw, base_dir, known_by_filename) {
            out.push(resolved);
        }
    }
    out
}

/// Exports a list of track paths as an extended `.m3u8` UTF-8 playlist relative to `out_path.parent()` when possible.
pub fn write_m3u8(out_path: &Path, tracks: &[(PathBuf, String, String, u64)]) -> Result<(), String> {
    let base = out_path.parent().unwrap_or_else(|| Path::new("."));
    let mut s = String::from("#EXTM3U\n");
    for (path, title, artist, dur_ms) in tracks {
        let secs = (*dur_ms / 1000) as i64;
        let label = if artist.is_empty() {
            title.clone()
        } else {
            format!("{artist} - {title}")
        };
        s.push_str(&format!("#EXTINF:{secs},{label}\n"));
        let rel = path
            .strip_prefix(base)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| path.to_string_lossy().into_owned());
        s.push_str(&rel);
        s.push('\n');
    }
    std::fs::write(out_path, s.as_bytes()).map_err(|e| e.to_string())
}

fn decode_text_lossy(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

fn parse_m3u(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(ToOwned::to_owned)
        .collect()
}

fn parse_pls(text: &str) -> Vec<String> {
    let mut numbered: Vec<(usize, String)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some((k, v)) = line.split_once('=') {
            let k_low = k.trim().to_ascii_lowercase();
            if let Some(num_str) = k_low.strip_prefix("file")
                && let Ok(idx) = num_str.parse::<usize>()
            {
                let v = v.trim();
                if !v.is_empty() {
                    numbered.push((idx, v.to_string()));
                }
            }
        }
    }
    numbered.sort_by_key(|(i, _)| *i);
    numbered.into_iter().map(|(_, v)| v).collect()
}

fn parse_xspf(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("<location>") {
        let after = &rest[start + 10..];
        let Some(end) = after.find("</location>") else { break };
        let loc = xml_unescape(after[..end].trim());
        if !loc.is_empty() {
            out.push(loc);
        }
        rest = &after[end + 11..];
    }
    out
}

fn xml_unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = ((bytes[i + 1] as char).to_digit(16), (bytes[i + 2] as char).to_digit(16))
        {
            out.push(((h << 4) | l) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn resolve_entry(raw: &str, base_dir: &Path, known_by_filename: &HashMap<String, String>) -> Option<PathBuf> {
    let mut s = raw.trim().to_string();
    if s.starts_with("http://") || s.starts_with("https://") {
        return None;
    }
    if let Some(stripped) = s.strip_prefix("file:///") {
        s = if stripped.as_bytes().get(1) == Some(&b':') {
            stripped.to_string()
        } else {
            format!("/{stripped}")
        };
        s = percent_decode(&s);
    } else if let Some(stripped) = s.strip_prefix("file://") {
        s = percent_decode(stripped);
    }

    let direct = PathBuf::from(&s);
    if direct.is_file() {
        return Some(direct);
    }

    let norm = s.replace('\\', "/");
    let joined = base_dir.join(&norm);
    if joined.is_file() {
        return Some(joined);
    }

    // Fallback for PC playlists synced to Android: match by filename against the indexed SQLite library
    let fname = norm.rsplit('/').next()?.to_ascii_lowercase();
    known_by_filename.get(&fname).map(PathBuf::from)
}
