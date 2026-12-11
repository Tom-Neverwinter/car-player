//! Kodi over its JSON-RPC web interface (Settings → Services → Control → Allow remote control via HTTP):
//! continue the playing song on Kodi, use the phone as a remote, and copy thumbs to Kodi's user ratings.
//! Kodi plays its own copy of the song, found in its music library by title and artist.

use base64::Engine as _;

pub struct Kodi {
    url: String,
    auth: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Remote {
    PlayPause,
    Next,
    Previous,
    Stop,
}

impl Kodi {
    /// `host` is "192.168.1.20:8080" or a full "http://…" address; user and password as set in Kodi.
    pub fn new(host: &str, user: &str, pass: &str) -> Kodi {
        let host = host.trim().trim_end_matches('/');
        let base = if host.contains("://") { host.to_string() } else { format!("http://{host}") };
        let url = if base.ends_with("/jsonrpc") { base } else { format!("{base}/jsonrpc") };
        let auth = (!user.is_empty()).then(|| format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"))));
        Kodi { url, auth }
    }

    /// One JSON-RPC call; the reply's text, or Kodi's error message.
    fn call(&self, method: &str, params: &str) -> Result<String, String> {
        let body = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"{method}","params":{params}}}"#);
        let mut req = crate::net::agent().post(&self.url).header("Content-Type", "application/json");
        if let Some(a) = &self.auth {
            req = req.header("Authorization", a);
        }
        let mut resp = req.send(body.as_bytes()).map_err(|e| crate::net::error_text(&e))?;
        match resp.status().as_u16() {
            200 => {}
            401 => return Err("Kodi refused the user name or password".into()),
            c => return Err(format!("Kodi answered HTTP {c}")),
        }
        let text = resp.body_mut().read_to_string().map_err(|e| crate::net::error_text(&e))?;
        if text.contains(r#""error""#) {
            return Err(format!("Kodi: {}", json_after(&text, "\"message\"").unwrap_or("error")));
        }
        Ok(text)
    }

    /// Kodi's song id for this title and artist, if its library has it.
    pub fn find_song(&self, artist: &str, title: &str) -> Result<Option<i64>, String> {
        let params = format!(
            r#"{{"filter":{{"and":[{{"field":"title","operator":"is","value":"{}"}},{{"field":"artist","operator":"is","value":"{}"}}]}},"limits":{{"start":0,"end":1}}}}"#,
            esc(title),
            esc(artist)
        );
        let text = self.call("AudioLibrary.GetSongs", &params)?;
        Ok(json_after(&text, "\"songid\"").and_then(|v| v.parse().ok()))
    }

    /// Starts the song on Kodi `pos_ms` in.
    pub fn play_song(&self, song: i64, pos_ms: u64) -> Result<(), String> {
        self.call("Player.Open", &format!(r#"{{"item":{{"songid":{song}}}}}"#))?;
        if pos_ms >= 1000 {
            // the player exists once Open returns
            let p = self.player()?.ok_or("Kodi didn't start playing")?;
            let s = pos_ms / 1000;
            let time = format!(r#"{{"hours":{},"minutes":{},"seconds":{},"milliseconds":{}}}"#, s / 3600, s / 60 % 60, s % 60, pos_ms % 1000);
            self.call("Player.Seek", &format!(r#"{{"playerid":{p},"value":{{"time":{time}}}}}"#))?;
        }
        Ok(())
    }

    /// The id of Kodi's active audio player.
    fn player(&self) -> Result<Option<i64>, String> {
        let text = self.call("Player.GetActivePlayers", "{}")?;
        Ok(json_after(&text, "\"playerid\"").and_then(|v| v.parse().ok()))
    }

    pub fn remote(&self, what: Remote) -> Result<(), String> {
        let p = self.player()?.ok_or("Nothing is playing on Kodi")?;
        let (m, extra) = match what {
            Remote::PlayPause => ("Player.PlayPause", String::new()),
            Remote::Next => ("Player.GoTo", r#","to":"next""#.to_string()),
            Remote::Previous => ("Player.GoTo", r#","to":"previous""#.to_string()),
            Remote::Stop => ("Player.Stop", String::new()),
        };
        self.call(m, &format!(r#"{{"playerid":{p}{extra}}}"#)).map(|_| ())
    }

    /// Kodi's user rating (0 = none, 1–10) for a song.
    pub fn set_rating(&self, song: i64, rating: u8) -> Result<(), String> {
        self.call("AudioLibrary.SetSongDetails", &format!(r#"{{"songid":{song},"userrating":{}}}"#, rating.min(10))).map(|_| ())
    }
}

/// The app's thumbs as a Kodi user rating: 👍 10, 👎 1, neither 0.
pub fn rating_for(likes: i64, dislikes: i64) -> u8 {
    if likes > dislikes {
        10
    } else if dislikes > likes {
        1
    } else {
        0
    }
}

/// A string for inside JSON quotes.
fn esc(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            c if (c as u32) < 0x20 => o += &format!("\\u{:04x}", c as u32),
            c => o.push(c),
        }
    }
    o
}

/// The plain value after `"key"` and its colon: a number, or a string's contents (escapes not undone).
fn json_after<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let rest = text[text.find(key)? + key.len()..].trim_start().strip_prefix(':')?.trim_start();
    if let Some(s) = rest.strip_prefix('"') {
        return s.find('"').map(|e| &s[..e]);
    }
    let end = rest.find([',', '}', ']']).unwrap_or(rest.len());
    Some(rest[..end].trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_auth_and_json_bits() {
        let k = Kodi::new("192.168.1.20:8080/", "kodi", "pw");
        assert_eq!(k.url, "http://192.168.1.20:8080/jsonrpc");
        assert_eq!(k.auth.as_deref(), Some("Basic a29kaTpwdw=="));
        assert!(Kodi::new("https://tv/jsonrpc", "", "").auth.is_none());
        assert_eq!(esc("a \"b\"\\\n"), "a \\\"b\\\"\\\\\\u000a");
        assert_eq!(json_after(r#"{"songs":[{"label":"x","songid": 42}]}"#, "\"songid\""), Some("42"));
        assert_eq!(json_after(r#"{"error":{"code":-32602,"message":"Invalid params."}}"#, "\"message\""), Some("Invalid params."));
        assert_eq!((rating_for(2, 0), rating_for(0, 1), rating_for(1, 1)), (10, 1, 0));
    }
}
