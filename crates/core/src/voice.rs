//! Voice search ("Hey Google, play Skyfall by Adele on Snowbeat"): picks what was asked for from Android's
//! play-from-search extras (focus, artist, album, title, genre) and the spoken text. Pure matching over rows the
//! library hands in, so it can be tested without a database.

use crate::library::SEP;

/// One track's searchable tags.
pub struct Row {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub genre: String,
}

/// A voice request: Android's extras plus the spoken text. Any field may be empty.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Query {
    /// `MediaStore.EXTRA_MEDIA_FOCUS`, e.g. `vnd.android.cursor.item/album`.
    pub focus: String,
    pub artist: String,
    pub album: String,
    pub title: String,
    pub genre: String,
    pub text: String,
}

impl Query {
    /// The JNI form: `focus␟artist␟album␟title␟genre␟text`.
    pub fn parse(s: &str) -> Self {
        let mut f = s.split(SEP).map(str::to_string);
        let mut next = || f.next().unwrap_or_default();
        Query { focus: next(), artist: next(), album: next(), title: next(), genre: next(), text: next() }
    }

    pub fn is_empty(&self) -> bool {
        [&self.artist, &self.album, &self.title, &self.genre, &self.text].iter().all(|s| s.trim().is_empty())
    }
}

/// What to play. Row and playlist numbers index the slices given to [`pick`].
#[derive(Debug, PartialEq)]
pub enum Pick {
    /// An artist, album or genre: these rows, in this order.
    Tracks { rows: Vec<usize>, shuffle: bool, album: bool },
    /// One song; the caller fills the rest of the queue.
    Song(usize),
    Playlist(usize),
    Nothing,
}

/// Tie-break order when two kinds match equally well, unless the request's focus names one.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Kind {
    Genre,
    Playlist,
    Album,
    Title,
    Artist,
}

/// Lowercase words, `&` as "and", apostrophes dropped ("Don't" = "dont"), a leading "the" dropped.
/// Returns the full form and the form without (…)/[…] parts ("Skyfall (Remastered)" → "skyfall").
fn keys(s: &str) -> (String, String) {
    fn words(s: &str, skip_brackets: bool) -> String {
        let mut out = String::new();
        let mut depth = 0u32;
        for c in s.to_lowercase().replace('&', " and ").chars() {
            match c {
                '(' | '[' => {
                    depth += 1;
                    out.push(' ');
                }
                ')' | ']' => {
                    depth = depth.saturating_sub(1);
                    out.push(' ');
                }
                '\'' | '\u{2019}' => {}
                _ if skip_brackets && depth > 0 => {}
                c if c.is_alphanumeric() => out.push(c),
                _ => out.push(' '),
            }
        }
        let w = out.split_whitespace().collect::<Vec<_>>().join(" ");
        w.strip_prefix("the ").map(str::to_string).unwrap_or(w)
    }
    (words(s, false), words(s, true))
}

/// How well a tag matches what was said: 3 exactly, 2 as a whole phrase inside it, 1 all words somewhere, 0 not.
fn score(tag: &str, want: &str) -> u8 {
    if want.is_empty() {
        return 0;
    }
    let (full, bare) = keys(tag);
    let mut best = 0;
    for t in [&full, &bare] {
        let s = if t.is_empty() {
            0
        } else if t == want {
            3
        } else if format!(" {t} ").contains(&format!(" {want} ")) {
            2
        } else if want.split(' ').all(|w| t.split(' ').any(|x| x == w)) {
            1
        } else {
            0
        };
        best = best.max(s);
    }
    best
}

/// Spoken lead-ins that name a kind: "the album Thriller", "songs by Adele".
const LEAD_INS: &[(&str, Kind)] = &[
    ("the song ", Kind::Title),
    ("song ", Kind::Title),
    ("the track ", Kind::Title),
    ("the album ", Kind::Album),
    ("album ", Kind::Album),
    ("the artist ", Kind::Artist),
    ("artist ", Kind::Artist),
    ("songs by ", Kind::Artist),
    ("music by ", Kind::Artist),
    ("my playlist ", Kind::Playlist),
    ("the playlist ", Kind::Playlist),
    ("playlist ", Kind::Playlist),
];

pub fn pick(rows: &[Row], playlists: &[String], q: &Query) -> Pick {
    let mut focus = match q.focus.as_str() {
        f if f.ends_with("/artist") => Some(Kind::Artist),
        f if f.ends_with("/album") => Some(Kind::Album),
        f if f.ends_with("/audio") => Some(Kind::Title),
        f if f.ends_with("/genre") => Some(Kind::Genre),
        f if f.ends_with("/playlist") => Some(Kind::Playlist),
        _ => None,
    };
    let norm = |s: &str| keys(s).0;

    // Attempts: (what, who, specific). Extras first; then the text whole, and split at its last " by ".
    let mut attempts: Vec<(String, String, bool)> = Vec::new();
    let (artist, album, title, genre) = (norm(&q.artist), norm(&q.album), norm(&q.title), norm(&q.genre));
    if !title.is_empty() {
        attempts.push((title, artist.clone(), true));
    } else if !album.is_empty() {
        attempts.push((album, artist.clone(), true));
    } else if !artist.is_empty() {
        attempts.push((artist.clone(), String::new(), true));
    } else if !genre.is_empty() {
        attempts.push((genre, String::new(), true));
    }
    let mut text = norm(&q.text);
    for (lead, kind) in LEAD_INS {
        if let Some(rest) = text.strip_prefix(lead) {
            focus = focus.or(Some(*kind));
            text = rest.to_string();
            break;
        }
    }
    for (tail, kind) in [(" playlist", Kind::Playlist), (" album", Kind::Album), (" songs", Kind::Artist)] {
        if let Some(rest) = text.strip_suffix(tail) {
            focus = focus.or(Some(kind));
            text = rest.to_string();
            break;
        }
    }
    if !text.is_empty() {
        attempts.push((text.clone(), String::new(), false));
        // "stand by me" is a title, "skyfall by adele" is title + artist: try both, the better match wins
        if let Some((what, who)) = text.rsplit_once(" by ") {
            attempts.push((what.to_string(), who.to_string(), true));
        }
    }

    // best = (score, focused, specific, kind), then which row or playlist
    let mut best: Option<((u8, bool, bool, Kind), usize)> = None;
    let mut consider = |s: u8, kind: Kind, specific: bool, at: usize| {
        if s == 0 {
            return;
        }
        let key = (s, focus == Some(kind), specific, kind);
        if best.as_ref().is_none_or(|(k, _)| key > *k) {
            best = Some((key, at));
        }
    };
    for (what, who, specific) in &attempts {
        for (i, r) in rows.iter().enumerate() {
            if !who.is_empty() && score(&r.artist, who).max(score(&r.album_artist, who)) == 0 {
                continue;
            }
            consider(score(&r.title, what), Kind::Title, *specific, i);
            consider(score(&r.album, what), Kind::Album, *specific, i);
            if who.is_empty() {
                consider(score(&r.artist, what).max(score(&r.album_artist, what)), Kind::Artist, *specific, i);
                let g = what.strip_suffix(" music").unwrap_or(what);
                consider(score(&r.genre, g), Kind::Genre, *specific, i);
            }
        }
        if who.is_empty() {
            for (j, name) in playlists.iter().enumerate() {
                consider(score(name, what), Kind::Playlist, *specific, j);
            }
        }
    }

    let who = |r: &Row| norm(if r.album_artist.is_empty() { &r.artist } else { &r.album_artist });
    let Some(((_, _, _, kind), at)) = best else {
        // nothing matched a single tag: every word somewhere in title, artist or album ("adele skyfall")
        let words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
        let rows: Vec<usize> = (0..rows.len())
            .filter(|&i| {
                let r = &rows[i];
                let all = norm(&format!("{} {} {} {}", r.title, r.artist, r.album, r.album_artist));
                !words.is_empty() && words.iter().all(|w| all.split(' ').any(|x| x == *w))
            })
            .collect();
        return if rows.is_empty() { Pick::Nothing } else { Pick::Tracks { rows, shuffle: false, album: false } };
    };
    let all = |f: &dyn Fn(&Row) -> bool| (0..rows.len()).filter(|&i| f(&rows[i])).collect::<Vec<_>>();
    match kind {
        Kind::Title => Pick::Song(at),
        Kind::Playlist => Pick::Playlist(at),
        Kind::Album => {
            let (a, w) = (norm(&rows[at].album), who(&rows[at]));
            Pick::Tracks { rows: all(&|r| norm(&r.album) == a && who(r) == w), shuffle: false, album: true }
        }
        Kind::Artist => {
            let r0 = &rows[at];
            let name = [&r0.artist, &r0.album_artist]
                .into_iter()
                .max_by_key(|n| attempts.iter().map(|(w, _, _)| score(n, w)).max().unwrap_or(0))
                .map(|n| norm(n))
                .unwrap_or_default();
            Pick::Tracks { rows: all(&|r| norm(&r.artist) == name || norm(&r.album_artist) == name), shuffle: true, album: false }
        }
        Kind::Genre => {
            let g = norm(&rows[at].genre);
            Pick::Tracks { rows: all(&|r| norm(&r.genre) == g), shuffle: true, album: false }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(title: &str, artist: &str, album: &str, genre: &str) -> Row {
        Row { title: title.into(), artist: artist.into(), album: album.into(), album_artist: String::new(), genre: genre.into() }
    }

    fn lib() -> Vec<Row> {
        vec![
            row("Skyfall", "Adele", "Skyfall", "Pop"),                         // 0
            row("Rolling in the Deep", "Adele", "21", "Pop"),                  // 1
            row("Someone Like You", "Adele", "21", "Pop"),                     // 2
            row("Thriller", "Michael Jackson", "Thriller", "Pop"),             // 3
            row("Beat It", "Michael Jackson", "Thriller", "Pop"),              // 4
            row("Stand by Me", "Ben E. King", "Don't Play That Song", "Soul"), // 5
            row("Don't Stop Believin' (Remastered)", "Journey", "Escape", "Rock"), // 6
            row("Take Five", "Dave Brubeck", "Time Out", "Jazz"),              // 7
        ]
    }

    fn text(t: &str) -> Query {
        Query { text: t.into(), ..Default::default() }
    }

    #[test]
    fn picks_what_was_asked_for() {
        let l = lib();
        let p = |q: Query| pick(&l, &["Road Trip".to_string()], &q);
        assert_eq!(p(text("Skyfall by Adele")), Pick::Song(0));
        assert_eq!(p(text("skyfall")), Pick::Song(0), "a song beats its same-named single");
        assert_eq!(p(text("Stand by Me")), Pick::Song(5), "\"by\" inside a title");
        assert_eq!(p(text("dont stop believin")), Pick::Song(6), "no apostrophes, no (Remastered)");
        assert_eq!(p(text("Adele")), Pick::Tracks { rows: vec![0, 1, 2], shuffle: true, album: false });
        assert_eq!(p(text("the album Thriller")), Pick::Tracks { rows: vec![3, 4], shuffle: false, album: true });
        assert_eq!(p(text("21 by adele")), Pick::Tracks { rows: vec![1, 2], shuffle: false, album: true });
        assert_eq!(p(text("jazz music")), Pick::Tracks { rows: vec![7], shuffle: true, album: false });
        assert_eq!(p(text("road trip playlist")), Pick::Playlist(0));
        assert_eq!(p(text("Thriller album")), Pick::Tracks { rows: vec![3, 4], shuffle: false, album: true });
        assert_eq!(p(text("playlist road trip")), Pick::Playlist(0));
        assert_eq!(p(text("adele deep")), Pick::Tracks { rows: vec![1], shuffle: false, album: false });
        assert_eq!(p(text("nothing like this")), Pick::Nothing);
    }

    #[test]
    fn uses_androids_extras() {
        let l = lib();
        let album = Query {
            focus: "vnd.android.cursor.item/album".into(),
            album: "Thriller".into(),
            artist: "Michael Jackson".into(),
            text: "thriller".into(),
            ..Default::default()
        };
        assert_eq!(pick(&l, &[], &album), Pick::Tracks { rows: vec![3, 4], shuffle: false, album: true });
        let song = Query { focus: "vnd.android.cursor.item/audio".into(), title: "Thriller".into(), ..Default::default() };
        assert_eq!(pick(&l, &[], &song), Pick::Song(3));
        assert_eq!(Query::parse("f\u{1f}a\u{1f}\u{1f}t"), Query { focus: "f".into(), artist: "a".into(), title: "t".into(), ..Default::default() });
        assert!(Query::parse("").is_empty());
    }
}

/// A mood asked for in words ("play something upbeat", "chill music"), answered from the songs' measured tempo,
/// loudness, key and brightness instead of a language model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mood {
    Upbeat,
    Calm,
    Sad,
    Happy,
}

const MOOD_WORDS: &[(&str, Mood)] = &[
    ("upbeat", Mood::Upbeat),
    ("energetic", Mood::Upbeat),
    ("energy", Mood::Upbeat),
    ("party", Mood::Upbeat),
    ("workout", Mood::Upbeat),
    ("hype", Mood::Upbeat),
    ("pump", Mood::Upbeat),
    ("fast", Mood::Upbeat),
    ("dance", Mood::Upbeat),
    ("chill", Mood::Calm),
    ("calm", Mood::Calm),
    ("relax", Mood::Calm),
    ("relaxing", Mood::Calm),
    ("mellow", Mood::Calm),
    ("sleep", Mood::Calm),
    ("quiet", Mood::Calm),
    ("soft", Mood::Calm),
    ("slow", Mood::Calm),
    ("focus", Mood::Calm),
    ("sad", Mood::Sad),
    ("dark", Mood::Sad),
    ("moody", Mood::Sad),
    ("melancholy", Mood::Sad),
    ("gloomy", Mood::Sad),
    ("happy", Mood::Happy),
    ("cheerful", Mood::Happy),
    ("bright", Mood::Happy),
    ("sunny", Mood::Happy),
    ("feel good", Mood::Happy),
];

/// The mood a request names, if it's a mood request: "something upbeat", "chill music", "a sad song".
pub fn mood_of(text: &str) -> Option<Mood> {
    let (t, _) = keys(text);
    let t = format!(" {t} ");
    MOOD_WORDS.iter().find(|(w, _)| t.contains(&format!(" {w} "))).map(|m| m.1)
}

/// Songs for a mood, best first: each song scored against the rest of the library (so "upbeat" means upbeat for
/// this library), the best third kept.
pub fn mood_pick(songs: &[(String, crate::sonic::Features)], mood: Mood) -> Vec<String> {
    if songs.is_empty() {
        return Vec::new();
    }
    let z = |f: fn(&crate::sonic::Features) -> f32| {
        let v: Vec<f32> = songs.iter().map(|s| f(&s.1)).collect();
        let mean = v.iter().sum::<f32>() / v.len() as f32;
        let sd = (v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / v.len() as f32).sqrt().max(1e-6);
        v.into_iter().map(move |x| (x - mean) / sd).collect::<Vec<f32>>()
    };
    let (bpm, energy, bright) = (z(|f| f.bpm), z(|f| f.energy), z(|f| f.bright));
    let mut scored: Vec<(f32, &String)> = songs
        .iter()
        .enumerate()
        .map(|(i, (p, f))| {
            let major = if f.key < 12 { 1.0 } else { -1.0 };
            let s = match mood {
                Mood::Upbeat => bpm[i] + energy[i] + 0.3 * major,
                Mood::Calm => -bpm[i] - energy[i],
                Mood::Sad => -major - bright[i] - 0.5 * bpm[i],
                Mood::Happy => major + bright[i] + 0.5 * bpm[i],
            };
            (s, p)
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.truncate(songs.len().div_ceil(3));
    scored.into_iter().map(|(_, p)| p.clone()).collect()
}

/// Whether a genre fits a mood, for songs not measured yet.
pub fn mood_genre(genre: &str, mood: Mood) -> bool {
    let g = genre.to_lowercase();
    let words: &[&str] = match mood {
        Mood::Upbeat => &["dance", "electro", "edm", "house", "techno", "trance", "disco", "pop", "rock", "metal", "punk", "hip hop", "hip-hop", "rap", "drum", "dubstep", "funk"],
        Mood::Calm => &["ambient", "chill", "lo-fi", "lofi", "classical", "jazz", "acoustic", "new age", "piano", "soundtrack", "folk"],
        Mood::Sad => &["blues", "emo", "goth", "darkwave", "doom", "slowcore", "singer-songwriter"],
        Mood::Happy => &["pop", "disco", "funk", "soul", "reggae", "ska", "motown", "country"],
    };
    words.iter().any(|w| g.contains(w))
}

#[cfg(test)]
mod mood_tests {
    use super::*;
    use crate::sonic::Features;

    #[test]
    fn moods_from_words_and_features() {
        assert_eq!(mood_of("play something upbeat"), Some(Mood::Upbeat));
        assert_eq!(mood_of("Some chill music"), Some(Mood::Calm));
        assert_eq!(mood_of("a sad song"), Some(Mood::Sad));
        assert_eq!(mood_of("Skyfall by Adele"), None);
        let f = |bpm, key, energy, bright| Features { bpm, key, energy, bright };
        let songs = vec![
            ("fast loud".to_string(), f(170.0, 2, -8.0, 3000.0)),
            ("slow quiet".to_string(), f(70.0, 14, -24.0, 1200.0)),
            ("middle".to_string(), f(110.0, 5, -15.0, 2000.0)),
        ];
        assert_eq!(mood_pick(&songs, Mood::Upbeat), ["fast loud"]);
        assert_eq!(mood_pick(&songs, Mood::Calm), ["slow quiet"]);
        assert_eq!(mood_pick(&songs, Mood::Sad), ["slow quiet"]);
        assert_eq!(mood_pick(&songs, Mood::Happy), ["fast loud"]);
        assert!(mood_genre("Electronic", Mood::Upbeat) && mood_genre("Lo-Fi Hip Hop", Mood::Calm) && !mood_genre("Opera", Mood::Upbeat));
    }
}
