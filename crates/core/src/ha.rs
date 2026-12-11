//! Home Assistant over its REST API with a long-lived access token (HA profile → Security): the app shows up as
//! `media_player.snowbeat` (state and what's playing, for automations), and can follow an `input_boolean` for
//! holiday music.

pub struct Ha {
    base: String,
    token: String,
}

pub const ENTITY: &str = "media_player.snowbeat";

/// What's playing, for the entity.
pub struct Playing<'a> {
    /// "playing", "paused" or "idle".
    pub state: &'a str,
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    pub pos_ms: u64,
    pub dur_ms: u64,
}

impl Ha {
    /// `url` is "http://homeassistant.local:8123" or similar.
    pub fn new(url: &str, token: &str) -> Ha {
        let url = url.trim().trim_end_matches('/');
        let base = if url.contains("://") { url.to_string() } else { format!("http://{url}") };
        Ha { base, token: token.trim().to_string() }
    }

    /// Sets the app's entity. HA keeps it until it restarts; the next change sets it again.
    pub fn push(&self, p: &Playing) -> Result<(), String> {
        let body = format!(
            r#"{{"state":"{}","attributes":{{"friendly_name":"Snowbeat","media_content_type":"music","media_title":"{}","media_artist":"{}","media_album_name":"{}","media_position":{},"media_duration":{},"media_position_updated_at":"{}"}}}}"#,
            esc(p.state),
            esc(p.title),
            esc(p.artist),
            esc(p.album),
            p.pos_ms / 1000,
            p.dur_ms / 1000,
            iso_at(crate::library::now_unix())
        );
        let r = crate::net::agent()
            .post(&format!("{}/api/states/{ENTITY}", self.base))
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("Content-Type", "application/json")
            .send(body.as_bytes())
            .map_err(|e| crate::net::error_text(&e))?;
        status_ok(r.status().as_u16())
    }

    /// Whether an on/off entity (`input_boolean.holiday_music`) is on. None: it doesn't exist.
    pub fn is_on(&self, entity: &str) -> Result<Option<bool>, String> {
        let mut r = crate::net::agent()
            .get(&format!("{}/api/states/{}", self.base, entity.trim()))
            .header("Authorization", &format!("Bearer {}", self.token))
            .call()
            .map_err(|e| crate::net::error_text(&e))?;
        if r.status().as_u16() == 404 {
            return Ok(None);
        }
        status_ok(r.status().as_u16())?;
        let text = r.body_mut().read_to_string().map_err(|e| crate::net::error_text(&e))?;
        Ok(Some(text.replace(' ', "").contains(r#""state":"on""#)))
    }
}

fn status_ok(code: u16) -> Result<(), String> {
    match code {
        200 | 201 => Ok(()),
        401 => Err("Home Assistant refused the token".into()),
        c => Err(format!("Home Assistant answered HTTP {c}")),
    }
}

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

/// Unix seconds as ISO 8601 UTC, for `media_position_updated_at`.
fn iso_at(s: i64) -> String {
    let (days, rem) = (s.div_euclid(86_400), s.rem_euclid(86_400));
    // civil date from days since 1970 (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}+00:00", rem / 3600, rem / 60 % 60, rem % 60)
}

#[cfg(test)]
mod tests {
    #[test]
    fn iso_time_is_the_right_date() {
        assert_eq!(super::iso_at(0), "1970-01-01T00:00:00+00:00");
        assert_eq!(super::iso_at(1_709_211_909), "2024-02-29T13:05:09+00:00");
        assert_eq!(super::iso_at(1_796_860_800), "2026-12-10T00:00:00+00:00");
    }
}
