//! AC-3 (Dolby Digital, ATSC A/52): raw `.ac3` elementary streams (and AC-3 inside WAV, tag 0x2000), decoded by
//! our own code from the spec. All channel modes 1/0 to 3/2 plus LFE, 48/44.1/32 kHz, block switching,
//! coupling, rematrixing and delta bit allocation. Dynamic range compression is not applied (full range out).
//! E-AC-3 is refused with a clear error.

mod frame;
mod tables;

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::codecs::{FormatDecoder, OpenedCustom};
use crate::decode::Tags;
use frame::Header;

const FRAME: usize = 6 * frame::BLOCK;
/// How far past a bad spot we look for the next frame.
const SCAN: usize = 1 << 20;

pub fn is_ac3(head: &[u8]) -> bool {
    head.starts_with(&[0x0B, 0x77])
}

pub fn open(path: &Path) -> Result<OpenedCustom, String> {
    let mut f = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let len = f.metadata().map_err(|e| format!("{}: {e}", path.display()))?.len();
    let mut head = vec![0; 1 << 16];
    let n = read_at(&mut f, 0, &mut head);
    head.truncate(n);
    // the first sync word with a sane header (a WAV's header comes before it); E-AC-3 is reported, not skipped
    let mut start = None;
    for i in (0..n.saturating_sub(7)).filter(|&i| is_ac3(&head[i..])) {
        match frame::header(&head[i..]) {
            Ok(h) => {
                start = Some((i as u64, h));
                break;
            }
            Err(e) if e.starts_with("E-AC-3") => return Err(format!("{}: {e}", path.display())),
            Err(_) => {}
        }
    }
    let (start, h) = start.ok_or_else(|| format!("{}: no AC-3 frames", path.display()))?;
    let total = ((len - start) as f64 / avg_bytes(&h)) as u64 * FRAME as u64;
    let dec = Ac3 { f, len, start, pos: start, first: h, dec: frame::Decoder::default(), skip: 0 };
    crate::log(&format!("AC-3: {} Hz, {} kbps, acmod {}, lfe {}", h.rate, h.kbps, h.acmod, h.lfeon));
    Ok(OpenedCustom { dec: Box::new(dec), rate: h.rate, frames: Some(total), tags: Tags::default() })
}

/// Average frame length: 44.1 kHz streams pad every other frame or so by one word.
fn avg_bytes(h: &Header) -> f64 {
    if h.fscod == 1 { h.kbps as f64 * 1000.0 * FRAME as f64 / 8.0 / 44_100.0 } else { h.bytes as f64 }
}

fn read_at(f: &mut File, off: u64, buf: &mut [u8]) -> usize {
    if f.seek(SeekFrom::Start(off)).is_err() {
        return 0;
    }
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..]) {
            Ok(0) | Err(_) => break,
            Ok(k) => n += k,
        }
    }
    n
}

struct Ac3 {
    f: File,
    len: u64,
    start: u64,
    /// File offset of the next frame.
    pos: u64,
    first: Header,
    dec: frame::Decoder,
    /// Samples still to drop after a seek.
    skip: usize,
}

impl Ac3 {
    /// The frame at `pos`, or after resyncing past junk; None at the end.
    fn next_frame(&mut self) -> Option<(Header, Vec<u8>)> {
        let mut b = vec![0; 7];
        if read_at(&mut self.f, self.pos, &mut b) == 7
            && let Ok(h) = frame::header(&b)
        {
            let mut buf = vec![0; h.bytes];
            if read_at(&mut self.f, self.pos, &mut buf) == h.bytes {
                self.pos += h.bytes as u64;
                return Some((h, buf));
            }
            return None;
        }
        self.pos = self.resync(self.pos + 1)?;
        crate::log("AC-3: lost sync, skipped ahead");
        self.next_frame()
    }

    /// The next offset at or after `from` where a frame starts and the one after it does too (or the file ends).
    fn resync(&mut self, from: u64) -> Option<u64> {
        let mut buf = vec![0; SCAN + 7];
        let n = read_at(&mut self.f, from, &mut buf);
        let mut next = [0u8; 7];
        for i in (0..n.saturating_sub(7)).filter(|&i| is_ac3(&buf[i..])) {
            let Ok(h) = frame::header(&buf[i..]) else { continue };
            let after = from + (i + h.bytes) as u64;
            if after >= self.len || (read_at(&mut self.f, after, &mut next) == 7 && frame::header(&next).is_ok()) {
                return Some(from + i as u64);
            }
        }
        None
    }

    /// One frame as interleaved PCM in WAV/SMPTE order (see [`layout`]) and its channel count.
    fn decode_next(&mut self) -> Option<(Vec<f32>, usize)> {
        let (h, b) = self.next_frame()?;
        let n = h.nfchans() + h.lfeon as usize;
        let mut pcm = vec![vec![0.0f32; FRAME]; n];
        if let Err(e) = self.dec.frame(&b, &h, &mut pcm) {
            crate::log(&format!("AC-3: {e}"));
            pcm.iter_mut().for_each(|c| c.fill(0.0));
            self.dec.reset();
        }
        let (slots, outs) = layout(&h);
        let pcm = &pcm;
        let out = (0..FRAME).flat_map(|i| outs.iter().map(move |&s| slots[s].map_or(0.0, |c| pcm[c][i]))).collect();
        Some((out, outs.len()))
    }
}

/// Which decoded channel feeds each of the six WAV/SMPTE slots (L R C LFE Ls Rs), and the slots to output: the
/// layouts `downmix_to_stereo` knows (mono, L R, L R C, L R Ls Rs, L R C Ls Rs) as they are, anything else as
/// full 5.1 with empty slots silent. A single surround (2/1, 3/1) feeds both Ls and Rs.
fn layout(h: &Header) -> ([Option<usize>; 6], Vec<usize>) {
    // slot of each channel in bitstream order (Table 5.8); 6 = the lone surround
    let order: &[usize] = match h.acmod {
        0 | 2 => &[0, 1],
        1 => &[2],
        3 => &[0, 2, 1],
        4 => &[0, 1, 6],
        5 => &[0, 2, 1, 6],
        6 => &[0, 1, 4, 5],
        _ => &[0, 2, 1, 4, 5],
    };
    let mut slots = [None; 6];
    for (c, &s) in order.iter().enumerate() {
        if s == 6 {
            (slots[4], slots[5]) = (Some(c), Some(c));
        } else {
            slots[s] = Some(c);
        }
    }
    if h.lfeon {
        slots[3] = Some(order.len());
    }
    let used: Vec<usize> = (0..6).filter(|&s| slots[s].is_some()).collect();
    let known: [&[usize]; 5] = [&[2], &[0, 1], &[0, 1, 2], &[0, 1, 4, 5], &[0, 1, 2, 4, 5]];
    let outs = if known.contains(&used.as_slice()) { used } else { (0..6).collect() };
    (slots, outs)
}

impl FormatDecoder for Ac3 {
    fn next_stereo(&mut self) -> Option<Vec<f32>> {
        loop {
            let (pcm, ch) = self.decode_next()?;
            let skip = self.skip.min(FRAME);
            self.skip -= skip;
            if skip < FRAME {
                return Some(crate::decode::downmix_to_stereo(&pcm[skip * ch..], ch));
            }
        }
    }

    fn native_channels(&self) -> u16 {
        layout(&self.first).1.len() as u16
    }

    fn next_native(&mut self) -> Option<Vec<f32>> {
        loop {
            let (pcm, ch) = self.decode_next()?;
            let skip = self.skip.min(FRAME);
            self.skip -= skip;
            if skip < FRAME {
                return Some(pcm[skip * ch..].to_vec());
            }
        }
    }

    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        let sample = ms * self.first.rate as u64 / 1000;
        let idx = sample / FRAME as u64;
        // start a frame early so the overlap is filled, then drop that frame
        let from = idx.saturating_sub(1);
        let guess = self.start + (from as f64 * avg_bytes(&self.first)) as u64;
        if guess >= self.len {
            self.pos = self.len;
            return Ok(());
        }
        self.pos = if self.first.fscod == 1 { self.resync(guess.saturating_sub(4).max(self.start)).unwrap_or(self.len) } else { guess };
        self.dec.reset();
        self.skip = (sample - from * FRAME as u64) as usize;
        Ok(())
    }

    fn channels(&self) -> u16 {
        (self.first.nfchans() + self.first.lfeon as usize) as u16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-fixtures/decoders/ac3-51-tones.ac3");

    /// Every frame of a file, interleaved, as `decode_next` gives it.
    fn decode_all(path: &Path) -> (Header, Vec<f32>, usize) {
        let o = open(path).unwrap();
        drop(o.dec);
        let mut f = File::open(path).unwrap();
        let mut head = [0u8; 7];
        f.read_exact(&mut head).unwrap();
        let first = frame::header(&head).unwrap();
        let len = f.metadata().unwrap().len();
        let mut d = Ac3 { f, len, start: 0, pos: 0, first, dec: frame::Decoder::default(), skip: 0 };
        let (mut all, mut ch) = (Vec::new(), 0);
        while let Some((p, c)) = d.decode_next() {
            all.extend(p);
            ch = c;
        }
        (first, all, ch)
    }

    /// Strength of `hz` in one channel (Goertzel), relative to the channel's RMS.
    fn tone(x: &[f32], ch: usize, nch: usize, rate: f64, hz: f64) -> (f64, f64) {
        let s: Vec<f64> = x.iter().skip(ch).step_by(nch).map(|&v| v as f64).collect();
        let k = 2.0 * (2.0 * std::f64::consts::PI * hz / rate).cos();
        let (mut a, mut b) = (0.0, 0.0);
        for &v in &s {
            (a, b) = (v + k * a - b, a);
        }
        let n = s.len() as f64;
        let amp = (a * a + b * b - k * a * b).sqrt() * 2.0 / n;
        let rms = (s.iter().map(|v| v * v).sum::<f64>() / n).sqrt();
        (amp, rms)
    }

    /// The fixture: ffmpeg's encoder, 5.1 at 48 kHz, 256 kbps, a different sine in each channel (L 440 Hz, R 660,
    /// C 880, LFE 55, Ls 1100, Rs 1320; amplitude 0.25), 0.5 s. Each channel must come out with its own tone.
    #[test]
    fn five_one_tones_land_in_wav_order() {
        let (h, pcm, ch) = decode_all(Path::new(FIXTURE));
        assert_eq!((h.rate, h.acmod, h.lfeon, ch), (48_000, 7, true, 6));
        // skip the first frame (the encoder's start-up) when measuring
        let pcm = &pcm[FRAME * ch..];
        for (c, hz) in [440.0, 660.0, 880.0, 55.0, 1100.0, 1320.0].into_iter().enumerate() {
            let (amp, rms) = tone(pcm, c, ch, 48_000.0, hz);
            assert!((amp - 0.25).abs() < 0.02, "channel {c}: {hz} Hz at {amp}");
            // a pure sine: RMS = amplitude / sqrt 2, so nothing else in the channel
            assert!((rms - amp / 2f64.sqrt()).abs() < 0.01, "channel {c}: rms {rms} vs tone {amp}");
        }
    }

    #[test]
    fn opens_and_seeks_through_the_trait() {
        let mut o = open(Path::new(FIXTURE)).unwrap();
        assert_eq!((o.rate, o.dec.channels()), (48_000, 6));
        let first = o.dec.next_stereo().unwrap();
        assert_eq!(first.len(), FRAME * 2);
        o.dec.seek_ms(250).unwrap();
        let after = o.dec.next_stereo().unwrap();
        // 250 ms = 12000 samples = 7 frames + 1248, so the rest of frame 7: 288 samples
        assert_eq!(after.len(), (FRAME - 1248) * 2);
    }

    #[test]
    fn eac3_is_refused() {
        let dir = std::env::temp_dir().join(format!("ac3-eac3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("x.ec3");
        // sync word, then strmtyp/substreamid/frmsiz, fscod, acmod/lfeon and bsid 16
        let mut b = vec![0x0B, 0x77, 0x00, 0x2F, 0x30, 0x80, 0x00];
        b.resize(200, 0);
        std::fs::write(&p, &b).unwrap();
        let e = open(&p).err().unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert!(e.contains("E-AC-3 isn't supported yet"), "{e}");
    }

    /// Compares with ffmpeg's decoder: set AC3_REF_DIR to a folder of `name.ac3` + `name.wav` (ffmpeg's float
    /// output, `-drc_scale 0`) pairs. Prints the RMS and peak error per file.
    #[test]
    #[ignore]
    fn matches_reference_decodes() {
        let dir = std::env::var("AC3_REF_DIR").expect("AC3_REF_DIR");
        let mut names: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "ac3")).collect();
        names.sort();
        for p in names {
            let (_, ours, ch) = decode_all(&p);
            let wav = std::fs::read(p.with_extension("wav")).unwrap();
            let at = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
            let theirs: Vec<f32> = wav[at..].as_chunks::<4>().0.iter().map(|&b| f32::from_le_bytes(b)).collect();
            let n = ours.len().min(theirs.len());
            let mut worst = 0f64;
            let mut sum = 0f64;
            for i in 0..n {
                let d = (ours[i] - theirs[i]) as f64;
                sum += d * d;
                worst = worst.max(d.abs());
            }
            let sig = (theirs[..n].iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / n as f64).sqrt();
            println!("{}: {ch} ch, {} vs {} samples, rms error {:.2e}, peak {:.2e}, signal rms {:.3}", p.display(), ours.len(), theirs.len(), (sum / n as f64).sqrt(), worst, sig);
        }
    }
}
