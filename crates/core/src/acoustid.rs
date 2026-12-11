//! AcoustID (#214): identifies a song by its sound. The fingerprint is Chromaprint's default algorithm (TEST2),
//! written here from Chromaprint's MIT-licensed source: chroma of 11025 Hz audio, a 5-tap filter, and 16
//! Haar-like classifiers over it giving one 32-bit word per frame. AcoustID's server matches it to MusicBrainz
//! recordings; their tags then come from MusicBrainz.

use base64::Engine;

pub const API: &str = "https://api.acoustid.org/v2/lookup";
const RATE: u32 = 11025;
const FRAME: usize = 4096;
const HOP: usize = FRAME / 3;
/// fpcalc's default: the first two minutes.
const SECONDS: usize = 120;

/// (filter type, first chroma band, bands, frames) and the quantizer's three thresholds: Chromaprint's
/// kClassifiersTest2.
#[rustfmt::skip]
const CLASSIFIERS: [(u8, usize, usize, usize, [f64; 3]); 16] = [
    (0, 4, 3, 15, [1.98215, 2.35817, 2.63523]),
    (4, 4, 6, 15, [-1.03809, -0.651211, -0.282167]),
    (1, 0, 4, 16, [-0.298702, 0.119262, 0.558497]),
    (3, 8, 2, 12, [-0.105439, 0.0153946, 0.135898]),
    (3, 4, 4, 8, [-0.142891, 0.0258736, 0.200632]),
    (4, 0, 3, 5, [-0.826319, -0.590612, -0.368214]),
    (1, 2, 2, 9, [-0.557409, -0.233035, 0.0534525]),
    (2, 7, 3, 4, [-0.0646826, 0.00620476, 0.0784847]),
    (2, 6, 2, 16, [-0.192387, -0.029699, 0.215855]),
    (2, 1, 3, 2, [-0.0397818, -0.00568076, 0.0292026]),
    (5, 10, 1, 15, [-0.53823, -0.369934, -0.190235]),
    (3, 6, 2, 10, [-0.124877, 0.0296483, 0.139239]),
    (2, 1, 1, 14, [-0.101475, 0.0225617, 0.231971]),
    (3, 5, 6, 4, [-0.0799915, -0.00729616, 0.063262]),
    (1, 9, 2, 12, [-0.272556, 0.019424, 0.302559]),
    (3, 4, 2, 14, [-0.164292, -0.0321188, 0.0846339]),
];
const WIDEST: usize = 16;

/// The raw fingerprint of mono samples at 11025 Hz.
pub fn raw(x: &[f32]) -> Vec<u32> {
    let window: Vec<f32> = (0..FRAME).map(|i| (0.54 - 0.46 * (std::f64::consts::TAU * i as f64 / (FRAME - 1) as f64).cos()) as f32).collect();
    let index = |f: f64| (FRAME as f64 * f / RATE as f64).round() as usize;
    let (lo, hi) = (index(28.0).max(1), index(3520.0).min(FRAME / 2));
    let note: Vec<usize> = (0..hi)
        .map(|i| {
            let octave = (i as f64 * RATE as f64 / FRAME as f64 / (440.0 / 16.0)).log2();
            (12.0 * (octave - octave.floor())) as usize
        })
        .collect();
    let mut buf = vec![(0f32, 0f32); FRAME];
    let chroma: Vec<[f64; 12]> = x
        .windows(FRAME)
        .step_by(HOP)
        .map(|frame| {
            for (b, (s, w)) in buf.iter_mut().zip(frame.iter().zip(&window)) {
                *b = (s * w, 0.0);
            }
            crate::sonic::fft(&mut buf);
            let mut c = [0f64; 12];
            for i in lo..hi {
                c[note[i]] += (buf[i].0 as f64).powi(2) + (buf[i].1 as f64).powi(2);
            }
            c
        })
        .collect();
    // 5-frame smoothing, then each frame scaled to unit length (near-silent frames to zero)
    const TAPS: [f64; 5] = [0.25, 0.75, 1.0, 0.75, 0.25];
    let rows: Vec<[f64; 12]> = chroma
        .windows(5)
        .map(|w| {
            let mut r = [0f64; 12];
            for (frame, t) in w.iter().zip(TAPS) {
                for (o, v) in r.iter_mut().zip(frame) {
                    *o += v * t;
                }
            }
            let norm = r.iter().map(|v| v * v).sum::<f64>().sqrt();
            r.map(|v| if norm < 0.01 { 0.0 } else { v / norm })
        })
        .collect();
    // integral image: sum[t][b] = everything before frame t and below band b
    let mut sum = vec![[0f64; 13]; rows.len() + 1];
    for (t, r) in rows.iter().enumerate() {
        for b in 0..12 {
            sum[t + 1][b + 1] = r[b] + sum[t][b + 1] + sum[t + 1][b] - sum[t][b];
        }
    }
    let area = |t1: usize, b1: usize, t2: usize, b2: usize| sum[t2][b2] - sum[t1][b2] - sum[t2][b1] + sum[t1][b1];
    let cmp = |a: f64, b: f64| ((1.0 + a) / (1.0 + b)).ln();
    (0..(rows.len() + 1).saturating_sub(WIDEST))
        .map(|x| {
            CLASSIFIERS.iter().fold(0u32, |bits, &(kind, y, h, w, [t0, t1, t2])| {
                let v = match kind {
                    0 => cmp(area(x, y, x + w, y + h), 0.0),
                    1 => cmp(area(x, y + h / 2, x + w, y + h), area(x, y, x + w, y + h / 2)),
                    2 => cmp(area(x + w / 2, y, x + w, y + h), area(x, y, x + w / 2, y + h)),
                    3 => {
                        let (w2, h2) = (w / 2, h / 2);
                        cmp(
                            area(x, y + h2, x + w2, y + h) + area(x + w2, y, x + w, y + h2),
                            area(x, y, x + w2, y + h2) + area(x + w2, y + h2, x + w, y + h),
                        )
                    }
                    4 => {
                        let h3 = h / 3;
                        cmp(area(x, y + h3, x + w, y + 2 * h3), area(x, y, x + w, y + h3) + area(x, y + 2 * h3, x + w, y + h))
                    }
                    _ => {
                        let w3 = w / 3;
                        cmp(area(x + w3, y, x + 2 * w3, y + h), area(x, y, x + w3, y + h) + area(x + 2 * w3, y, x + w, y + h))
                    }
                };
                let q = if v < t1 { if v < t0 { 0 } else { 1 } } else if v < t2 { 2 } else { 3 };
                (bits << 2) | [0, 1, 3, 2][q]
            })
        })
        .collect()
}

/// Chromaprint's compressed form, before base64: algorithm, count, then the gaps between set bits of each word
/// XOR the one before (3 bits each, 7 meaning "and more" in a 5-bit list after), packed little-endian.
pub fn compress(fp: &[u32], algorithm: u8) -> Vec<u8> {
    let (mut normal, mut extra) = (Vec::new(), Vec::new());
    let mut prev = 0;
    for &w in fp {
        let (mut x, mut bit, mut last) = (w ^ prev, 1u32, 0u32);
        prev = w;
        while x != 0 {
            if x & 1 != 0 {
                let gap = bit - last;
                normal.push(gap.min(7) as u8);
                if gap >= 7 {
                    extra.push((gap - 7) as u8);
                }
                last = bit;
            }
            x >>= 1;
            bit += 1;
        }
        normal.push(0);
    }
    let n = fp.len();
    let mut out = vec![algorithm, (n >> 16) as u8, (n >> 8) as u8, n as u8];
    pack(&mut out, &normal, 3);
    pack(&mut out, &extra, 5);
    out
}

fn pack(out: &mut Vec<u8>, vals: &[u8], bits: u32) {
    let (mut acc, mut have) = (0u32, 0u32);
    for &v in vals {
        acc |= (v as u32) << have;
        have += bits;
        while have >= 8 {
            out.push(acc as u8);
            acc >>= 8;
            have -= 8;
        }
    }
    if have > 0 {
        out.push(acc as u8);
    }
}

/// A song's fingerprint as AcoustID takes it, and its length in seconds. None: unreadable or under 10 s.
pub fn fingerprint(path: &std::path::Path) -> Option<(String, u64)> {
    let mut d = crate::decode::Decoder::open(path).ok()?;
    let mut rs = crate::engine::StereoResampler::new(d.rate, RATE);
    let mut mono = Vec::with_capacity(RATE as usize * SECONDS);
    let mut decoded = 0u64;
    while let Some(b) = d.next() {
        decoded += b.len() as u64 / 2;
        if mono.len() < RATE as usize * SECONDS {
            mono.extend(rs.process(&b).chunks_exact(2).map(|s| (s[0] + s[1]) * 0.5));
        } else if d.frames.is_some() {
            break;
        }
    }
    let secs = d.frames.unwrap_or(decoded) / d.rate.max(1) as u64;
    mono.truncate(RATE as usize * SECONDS);
    if secs < 10 {
        return None;
    }
    let fp = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(compress(&raw(&mono), 1));
    Some((fp, secs))
}

/// The MusicBrainz recordings AcoustID matches to a fingerprint, best first, with its 0–1 score.
pub fn lookup(base: &str, client: &str, fp: &str, secs: u64) -> Result<Vec<(String, f64)>, String> {
    let mut res = crate::net::agent()
        .post(base)
        .send_form([("client", client), ("format", "json"), ("meta", "recordingids"), ("duration", &secs.to_string()), ("fingerprint", fp)])
        .map_err(|e| crate::net::error_text(&e))?;
    let body = res.body_mut().with_config().limit(4 << 20).read_to_string().map_err(|e| crate::net::error_text(&e))?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    if v["status"] != "ok" {
        return Err(v["error"]["message"].as_str().unwrap_or("AcoustID didn't answer").to_string());
    }
    let mut out: Vec<(String, f64)> = Vec::new();
    for r in v["results"].as_array().into_iter().flatten() {
        let score = r["score"].as_f64().unwrap_or(0.0);
        for rec in r["recordings"].as_array().into_iter().flatten() {
            if let Some(id) = rec["id"].as_str().filter(|id| !out.iter().any(|(o, _)| o == id)) {
                out.push((id.to_string(), score));
            }
        }
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compress_matches_chromaprints_own_tests() {
        assert_eq!(compress(&[1], 0), [0, 0, 0, 1, 1]);
        assert_eq!(compress(&[7], 0), [0, 0, 0, 1, 73, 0]);
        assert_eq!(compress(&[1 << 6], 0), [0, 0, 0, 1, 7, 0]);
        assert_eq!(compress(&[1 << 8], 0), [0, 0, 0, 1, 7, 2]);
        assert_eq!(compress(&[1, 0], 0), [0, 0, 0, 2, 65, 0]);
        assert_eq!(compress(&[1, 1], 0), [0, 0, 0, 2, 1, 0]);
    }

    #[test]
    fn raw_gives_one_word_per_frame_and_tells_songs_apart() {
        let tone = |f: f32| (0..RATE as usize * 20).map(|i| (std::f32::consts::TAU * f * i as f32 / RATE as f32).sin() * 0.5).collect::<Vec<f32>>();
        let (a, b) = (raw(&tone(440.0)), raw(&tone(523.25)));
        // frames, less 4 for the smoothing and 15 for the widest classifier
        assert_eq!(a.len(), (RATE as usize * 20 - FRAME) / HOP + 1 - 4 - 15);
        let differ = a.iter().zip(&b).map(|(x, y)| (x ^ y).count_ones()).sum::<u32>() as f32 / (a.len() * 32) as f32;
        assert!(differ > 0.02, "{differ}"); // steady tones: only the pitch classifiers differ
        assert_eq!(raw(&tone(440.0)), a);
    }
}

/// A real lookup: `ACOUSTID_TEST_FILE=<song> ACOUSTID_API_KEY=<key> cargo test -p player-core --lib acoustid -- --ignored`
#[cfg(test)]
#[test]
#[ignore]
fn real_song_is_found() {
    let (Ok(path), Ok(key)) = (std::env::var("ACOUSTID_TEST_FILE"), std::env::var("ACOUSTID_API_KEY")) else { return };
    let (fp, secs) = fingerprint(std::path::Path::new(&path)).expect("fingerprint");
    let found = lookup(API, &key, &fp, secs).expect("lookup");
    eprintln!("{secs} s, {} chars: {:?}", fp.len(), found.iter().take(3).collect::<Vec<_>>());
    assert!(found.first().is_some_and(|(_, s)| *s > 0.8), "{found:?}");
    let ids: Vec<String> = found.into_iter().map(|(id, _)| id).collect();
    let tags = crate::musicbrainz::by_ids(crate::musicbrainz::MUSICBRAINZ, "test", &ids, secs * 1000).expect("MusicBrainz");
    eprintln!("{:?}", tags.first());
    assert!(!tags.is_empty());
}
