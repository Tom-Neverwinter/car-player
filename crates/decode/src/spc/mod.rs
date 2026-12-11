//! SPC (SNES sound snapshots): the saved sound CPU and DSP state, played on our own S-SMP ([`cpu`]) and
//! S-DSP ([`dsp`]). Tags from ID666 (text or binary) and the xid6 extension.

mod cpu;
mod dsp;
mod gauss;

use std::path::{Path, PathBuf};

use crate::codecs::{FormatDecoder, OpenedCustom};
use crate::decode::Tags;
use cpu::Smp;

const RATE: u32 = 32_000;
const MAGIC: &[u8] = b"SNES-SPC700 Sound File Data";
const DEFAULT_LEN_MS: u64 = 180_000;
const DEFAULT_FADE_MS: u64 = 10_000;

pub fn is_spc(head: &[u8]) -> bool {
    head.starts_with(&MAGIC[..head.len().min(MAGIC.len())]) && head.len() >= 16
}

struct Info {
    tags: Tags,
    len_ms: Option<u64>,
    fade_ms: Option<u64>,
}

fn text(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).trim().to_string()
}

/// ID666 at 2Eh (if byte 23h says it's there), then xid6 after the snapshot.
fn info(f: &[u8]) -> Info {
    let mut i = Info { tags: Tags::default(), len_ms: None, fade_ms: None };
    if f.len() >= 0x100 && f[0x23] == 26 {
        i.tags.title = text(&f[0x2E..0x4E]);
        i.tags.album = text(&f[0x4E..0x6E]);
        // text and binary ID666 differ from A9h on; text has only digits (or nothing) in the length fields
        let is_text = f[0xA9..0xB1].iter().all(|&c| c == 0 || c.is_ascii_digit());
        if is_text {
            i.len_ms = text(&f[0xA9..0xAC]).parse::<u64>().ok().map(|s| s * 1000);
            i.fade_ms = text(&f[0xAC..0xB1]).parse().ok();
            i.tags.artist = text(&f[0xB1..0xD1]);
        } else {
            let secs = u32::from_le_bytes([f[0xA9], f[0xAA], f[0xAB], 0]) as u64;
            i.len_ms = Some(secs * 1000);
            i.fade_ms = Some(u32::from_le_bytes(f[0xAC..0xB0].try_into().unwrap()) as u64);
            i.tags.artist = text(&f[0xB0..0xD0]);
        }
        if i.len_ms == Some(0) {
            i.len_ms = None;
        }
    }
    xid6(f, &mut i);
    i
}

fn xid6(f: &[u8], i: &mut Info) {
    if f.len() < 0x10208 || &f[0x10200..0x10204] != b"xid6" {
        return;
    }
    let size = u32::from_le_bytes(f[0x10204..0x10208].try_into().unwrap()) as usize;
    let end = (0x10208 + size).min(f.len());
    let mut p = 0x10208;
    let (mut intro, mut loop_len, mut outro, mut loops) = (None, 0u64, 0u64, 1u64);
    while p + 4 <= end {
        let (id, ty, val) = (f[p], f[p + 1], u16::from_le_bytes([f[p + 2], f[p + 3]]) as usize);
        let data = if ty == 0 { &[][..] } else { &f[p + 4..(p + 4 + val).min(end)] };
        let num = || if data.len() >= 4 { u32::from_le_bytes(data[..4].try_into().unwrap()) as u64 } else { val as u64 };
        match id {
            0x01 => i.tags.title = text(data),
            0x02 => i.tags.album = text(data),
            0x03 => i.tags.artist = text(data),
            0x14 => i.tags.year = val as u32,
            0x30 => intro = Some(num()),
            0x31 => loop_len = num(),
            0x32 => outro = num(),
            0x33 => i.fade_ms = Some(num() / 64),
            0x35 => loops = (val as u64).max(1),
            _ => {}
        }
        p += 4 + if ty == 0 { 0 } else { (val + 3) & !3 };
    }
    // lengths are in 1/64000 s ticks
    if let Some(intro) = intro {
        i.len_ms = Some((intro + loop_len * loops + outro) / 64);
    }
}

fn boot(f: &[u8]) -> Result<Box<Smp>, String> {
    if f.len() < 0x10200 {
        return Err("SPC file is cut short".into());
    }
    let mut s = Box::new(Smp::new());
    s.ram.copy_from_slice(&f[0x100..0x10100]);
    // the RAM hidden under the boot ROM
    s.ram[0xFFC0..].copy_from_slice(&f[0x101C0..0x10200]);
    s.pc = u16::from_le_bytes([f[0x25], f[0x26]]);
    (s.a, s.x, s.y, s.psw, s.sp) = (f[0x27], f[0x28], f[0x29], f[0x2A], f[0x2B]);
    s.load_io();
    s.dsp.load(&f[0x10100..0x10180]);
    Ok(s)
}

pub fn open(path: &Path) -> Result<OpenedCustom, String> {
    let f = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !is_spc(&f) {
        return Err(format!("{}: not an SPC file", path.display()));
    }
    let i = info(&f);
    let len = i.len_ms.unwrap_or(DEFAULT_LEN_MS);
    let fade = i.fade_ms.unwrap_or(DEFAULT_FADE_MS);
    let ms = |m: u64| m * RATE as u64 / 1000;
    let (fade_at, end) = (ms(len), ms(len + fade));
    let dec = SpcDecoder { path: path.to_path_buf(), smp: None, start: None, pos: 0, fade_at, end };
    Ok(OpenedCustom { dec: Box::new(dec), rate: RATE, frames: Some(end), tags: i.tags })
}

struct SpcDecoder {
    path: PathBuf,
    /// Loaded on the first block, so scanning the library stays cheap.
    smp: Option<Box<Smp>>,
    start: Option<Box<Smp>>,
    pos: u64,
    fade_at: u64,
    end: u64,
}

impl SpcDecoder {
    fn machine(&mut self) -> Option<&mut Smp> {
        if self.smp.is_none() {
            match std::fs::read(&self.path).map_err(|e| e.to_string()).and_then(|f| boot(&f)) {
                Ok(s) => {
                    self.start = Some(s.clone());
                    self.smp = Some(s);
                }
                Err(e) => {
                    crate::log(&format!("{}: {e}", self.path.display()));
                    self.end = 0;
                    return None;
                }
            }
        }
        self.smp.as_deref_mut()
    }
}

impl FormatDecoder for SpcDecoder {
    fn next_stereo(&mut self) -> Option<Vec<f32>> {
        if self.pos >= self.end {
            return None;
        }
        let n = 2048.min(self.end - self.pos);
        let (pos, fade_at, end) = (self.pos, self.fade_at, self.end);
        let smp = self.machine()?;
        let mut out = Vec::with_capacity(n as usize * 2);
        for k in 0..n {
            let (l, r) = smp.sample();
            let p = pos + k;
            let g = if p < fade_at { 1.0 } else { (end - p) as f32 / (end - fade_at).max(1) as f32 };
            out.push(l as f32 / 32768.0 * g);
            out.push(r as f32 / 32768.0 * g);
        }
        self.pos += n;
        Some(out)
    }

    /// Seeking runs the chips to the target (from the start when going back); they run ~100x real time.
    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        let target = (ms * RATE as u64 / 1000).min(self.end);
        if self.machine().is_none() {
            return Err(format!("{}: can't start", self.path.display()));
        }
        if target < self.pos {
            self.smp = self.start.clone();
            self.pos = 0;
        }
        let smp = self.smp.as_deref_mut().unwrap();
        while self.pos < target {
            smp.sample();
            self.pos += 1;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hand-built snapshot: the CPU does some maths into RAM, the DSP plays a 2 kHz square wave.
    fn snapshot() -> Vec<u8> {
        let mut f = vec![0u8; 0x10200];
        f[..MAGIC.len()].copy_from_slice(MAGIC);
        f[0x23] = 26;
        f[0x2E..0x33].copy_from_slice(b"Tone!");
        f[0xA9..0xAB].copy_from_slice(b"10");
        f[0xAC..0xAD].copy_from_slice(b"0");
        f[0x25..0x27].copy_from_slice(&0x0200u16.to_le_bytes());
        f[0x2B] = 0xEF;
        let ram = &mut f[0x100..0x10100];
        #[rustfmt::skip]
        let code = [
            0xE8, 0x07, 0x8D, 0x06, 0xCF, 0xC4, 0x10, // A=7, Y=6, MUL, [10]=A (42)
            0xCD, 0x05, 0x9E, 0xC4, 0x11, 0xCB, 0x12, // X=5, DIV YA,X, [11]=A (8), [12]=Y (2)
            0x3F, 0x20, 0x02,                         // CALL 0220
            0x2F, 0xFE,                               // BRA self
        ];
        ram[0x200..0x200 + code.len()].copy_from_slice(&code);
        ram[0x220..0x225].copy_from_slice(&[0xE8, 0x99, 0x80, 0x88, 0x01]); // A=99h, SETC, ADC A,#1 (9Bh)
        ram[0x225..0x229].copy_from_slice(&[0xDF, 0xC4, 0x13, 0x6F]); // DAA (01h, C=1), [13]=A, RET
        ram[0x300..0x304].copy_from_slice(&[0x00, 0x04, 0x00, 0x04]); // DIR: start and loop 0400
        ram[0x400] = 0xC3; // shift 12, filter 0, end + loop
        ram[0x401..0x405].fill(0x77);
        ram[0x405..0x409].fill(0x99);
        let dsp = &mut f[0x10100..0x10180];
        for (r, v) in [(0x00, 0x7F), (0x01, 0x7F), (0x03, 0x10), (0x05, 0x8F), (0x06, 0xE0), (0x0C, 0x7F), (0x1C, 0x7F), (0x5D, 0x03), (0x6C, 0x20), (0x4C, 0x01)] {
            dsp[r] = v;
        }
        f
    }

    #[test]
    fn snapshot_runs_and_plays_a_square_wave() {
        let f = snapshot();
        let i = info(&f);
        assert_eq!(i.tags.title, "Tone!");
        assert_eq!(i.len_ms, Some(10_000));
        let mut s = boot(&f).unwrap();
        let out: Vec<i32> = (0..RATE).map(|_| s.sample().0).collect();
        assert_eq!(&s.ram[0x10..0x14], &[42, 8, 2, 0x01], "MUL, DIV, ADC+DAA results");
        let crossings = out.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count();
        assert!((3900..=4100).contains(&crossings), "{crossings} zero crossings, want ~4000 (2 kHz)");
        let peak = out.iter().map(|x| x.abs()).max().unwrap();
        assert!(peak > 8000, "{peak}");
    }

    /// Every opcode runs without panicking from any starting state.
    #[test]
    fn every_opcode_runs() {
        for op in 0..=255u8 {
            let mut s = Smp::new();
            s.control = 0;
            s.pc = 0x1000;
            s.ram[0x1000] = op;
            s.x = 3;
            s.step();
        }
    }

    #[test]
    #[ignore = "needs testfiles/spc"]
    fn test_files_make_sound() {
        let dir = std::env::var("SPC_DIR").map(PathBuf::from).unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testfiles/spc"));
        let mut silent = vec![];
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("spc")) {
                continue;
            }
            let mut o = open(&p).unwrap();
            let mut peak = 0f32;
            for _ in 0..(10 * RATE / 2048) {
                let Some(b) = o.dec.next_stereo() else { break };
                peak = b.iter().fold(peak, |m, x| m.max(x.abs()));
            }
            eprintln!("{peak:>6.2} peak  {}", p.display());
            if peak < 0.01 {
                silent.push(p);
            }
        }
        assert!(silent.is_empty(), "silent: {silent:#?}");
    }
}
