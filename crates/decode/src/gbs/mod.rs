//! GBS (Game Boy music rips): the game's sound driver on our own LR35902 ([`cpu`]) and Game Boy APU ([`apu`]).
//! Each song in a file is its own track (`game.gbs#03`).

mod apu;
mod cpu;

use std::path::Path;

use crate::codecs::{FormatDecoder, OpenedCustom};
use crate::decode::Tags;
use cpu::Gb;

const RATE: u32 = 44_100;
const CLOCK: f64 = 4_194_304.0;
const DEFAULT_LEN_MS: u64 = 150_000;
const DEFAULT_FADE_MS: u64 = 8_000;
const SENTINEL: u16 = 0xF00D;
const INIT_BUDGET: u32 = 5_000_000;

pub fn is_gbs(head: &[u8]) -> bool {
    head.starts_with(b"GBS\x01")
}

#[derive(Clone)]
struct Rip {
    songs: u32,
    first: u32,
    load: u16,
    init: u16,
    play: u16,
    sp: u16,
    tma: u8,
    tac: u8,
    title: String,
    author: String,
    data: Vec<u8>,
}

fn cstr(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).trim().to_string()
}

fn parse(f: &[u8]) -> Result<Rip, String> {
    if !is_gbs(f) || f.len() < 0x70 {
        return Err("not a GBS file".into());
    }
    let w = |o: usize| u16::from_le_bytes([f[o], f[o + 1]]);
    Ok(Rip {
        songs: f[4].max(1) as u32,
        first: f[5].max(1) as u32 - 1,
        load: w(6),
        init: w(8),
        play: w(0xA),
        sp: w(0xC),
        tma: f[0xE],
        tac: f[0xF],
        title: cstr(&f[0x10..0x30]),
        author: cstr(&f[0x30..0x50]),
        data: f[0x70..].to_vec(),
    })
}

pub fn songs(path: &Path) -> Option<u32> {
    parse(&std::fs::read(path).ok()?).ok().map(|r| r.songs)
}

struct Player {
    gb: Box<Gb>,
    per_sample: f64,
    per_play: f64,
    frac: f64,
    to_play: f64,
    in_call: bool,
    play: u16,
    dc: [(f32, f32); 2],
}

impl Player {
    fn new(r: &Rip, song: u32) -> Self {
        let mut rom = vec![0u8; r.load as usize];
        rom.extend_from_slice(&r.data);
        let mut gb = Box::new(Gb::new(rom));
        gb.rst_base = r.load;
        gb.sp = r.sp;
        gb.write(0xFF06, r.tma);
        gb.write(0xFF07, r.tac);
        // play rate: the timer interrupt when the rip enables it, else VBlank
        let per_play = if r.tac & 4 != 0 {
            let input = [1024.0, 16.0, 64.0, 256.0][(r.tac & 3) as usize];
            let speed = if r.tac & 0x80 != 0 { 0.5 } else { 1.0 };
            input * (256 - r.tma as u32) as f64 * speed
        } else {
            70224.0
        };
        let mut p = Player { gb, per_sample: CLOCK / RATE as f64, per_play, frac: 0.0, to_play: 0.0, in_call: false, play: r.play, dc: [(0.0, 0.0); 2] };
        p.gb.r[7] = song as u8;
        p.call(r.init);
        let mut budget = INIT_BUDGET;
        while p.in_call && budget > 0 {
            let c = p.step_cpu();
            p.gb.apu.clock(c);
            budget -= 1;
        }
        p.in_call = false;
        p
    }

    fn call(&mut self, to: u16) {
        self.gb.push(SENTINEL);
        self.gb.pc = to;
        self.gb.halted = false;
        self.in_call = true;
    }

    fn step_cpu(&mut self) -> u32 {
        let c = self.gb.step();
        if self.gb.pc == SENTINEL || self.gb.halted {
            if self.gb.halted {
                // a HALT inside the routine waits for the next interrupt, i.e. the next PLAY
                self.gb.pop_return();
            }
            self.in_call = false;
        }
        c
    }

    fn sample(&mut self) -> (f32, f32) {
        self.frac += self.per_sample;
        let cycles = self.frac as u32;
        self.frac -= cycles as f64;
        let mut done = 0;
        let (mut l, mut r) = (0.0, 0.0);
        while done < cycles {
            if !self.in_call && self.to_play <= 0.0 {
                self.to_play += self.per_play;
                self.call(self.play);
            }
            let c = if self.in_call { self.step_cpu() } else { (cycles - done).min(self.to_play.ceil().max(1.0) as u32) };
            self.to_play -= c as f64;
            self.gb.apu.clock(c);
            let (a, b) = self.gb.apu.output();
            l += a * c as f32;
            r += b * c as f32;
            done += c;
        }
        let n = done.max(1) as f32;
        let mut out = [l / n, r / n];
        for (x, dc) in out.iter_mut().zip(self.dc.iter_mut()) {
            let y = *x - dc.0 + 0.996 * dc.1;
            *dc = (*x, y);
            *x = y;
        }
        (out[0], out[1])
    }
}

impl Gb {
    /// Drops the sentinel return address a halted routine left on the stack.
    fn pop_return(&mut self) {
        self.halted = false;
        self.sp = self.sp.wrapping_add(2);
    }
}

pub fn open(path: &Path) -> Result<OpenedCustom, String> {
    let r = read(path)?;
    let first = r.first;
    open_rip(r, first)
}

pub fn open_song(path: &Path, song: u32) -> Result<OpenedCustom, String> {
    let r = read(path)?;
    if song >= r.songs {
        return Err(format!("{}: no song {}", path.display(), song + 1));
    }
    open_rip(r, song)
}

fn read(path: &Path) -> Result<Rip, String> {
    let f = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&f).map_err(|e| format!("{}: {e}", path.display()))
}

fn open_rip(r: Rip, song: u32) -> Result<OpenedCustom, String> {
    let tags = Tags { title: format!("Song {}", song + 1), artist: r.author.clone(), album: r.title.clone(), track: song + 1, ..Tags::default() };
    let ms = |m: u64| m * RATE as u64 / 1000;
    let (fade_at, end) = (ms(DEFAULT_LEN_MS), ms(DEFAULT_LEN_MS + DEFAULT_FADE_MS));
    let dec = GbsDecoder { rip: r, song, player: None, pos: 0, fade_at, end, quiet: 0 };
    Ok(OpenedCustom { dec: Box::new(dec), rate: RATE, frames: Some(end), tags })
}

struct GbsDecoder {
    rip: Rip,
    song: u32,
    player: Option<Player>,
    pos: u64,
    fade_at: u64,
    end: u64,
    quiet: u64,
}

impl GbsDecoder {
    fn player(&mut self) -> &mut Player {
        if self.player.is_none() {
            self.player = Some(Player::new(&self.rip, self.song));
        }
        self.player.as_mut().unwrap()
    }
}

impl FormatDecoder for GbsDecoder {
    fn next_stereo(&mut self) -> Option<Vec<f32>> {
        if self.pos >= self.end {
            return None;
        }
        let n = 2048.min(self.end - self.pos);
        let (pos, fade_at, end) = (self.pos, self.fade_at, self.end);
        let mut quiet = self.quiet;
        let mut out = Vec::with_capacity(n as usize * 2);
        let p = self.player();
        for k in 0..n {
            let (l, r) = p.sample();
            quiet = if l.abs().max(r.abs()) < 1e-4 { quiet + 1 } else { 0 };
            let at = pos + k;
            let g = if at < fade_at { 1.0 } else { (end - at) as f32 / (end - fade_at).max(1) as f32 };
            out.push(l * g);
            out.push(r * g);
        }
        self.quiet = quiet;
        self.pos += n;
        if self.quiet > 3 * RATE as u64 && self.pos > 4 * RATE as u64 {
            self.end = self.pos;
        }
        Some(out)
    }

    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        let target = (ms * RATE as u64 / 1000).min(self.end);
        if target < self.pos || self.player.is_none() {
            self.player = None;
            self.pos = 0;
        }
        let mut pos = self.pos;
        let p = self.player();
        while pos < target {
            p.sample();
            pos += 1;
        }
        self.pos = pos;
        self.quiet = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hand-built GBS: INIT starts pulse 2 at about 440 Hz; PLAY counts calls.
    fn rip() -> Vec<u8> {
        let mut f = vec![0u8; 0x70];
        f[..4].copy_from_slice(b"GBS\x01");
        f[4] = 3;
        f[5] = 1;
        f[6..8].copy_from_slice(&0x0400u16.to_le_bytes());
        f[8..10].copy_from_slice(&0x0400u16.to_le_bytes());
        f[0xA..0xC].copy_from_slice(&0x0420u16.to_le_bytes());
        f[0xC..0xE].copy_from_slice(&0xFFFEu16.to_le_bytes());
        f[0x10..0x15].copy_from_slice(b"Tests");
        // 440 Hz: 131072 / (2048 - x) = 440 -> x = 1750 (0x6D6)
        #[rustfmt::skip]
        let init = [
            0xEA, 0x00, 0xC0,       // LD (C000),A (song number)
            0x3E, 0x80, 0xE0, 0x16, // NR21: duty 50%
            0x3E, 0xF0, 0xE0, 0x17, // NR22: volume 15, no envelope
            0x3E, 0xD6, 0xE0, 0x18, // NR23: frequency low
            0x3E, 0x86, 0xE0, 0x19, // NR24: trigger, frequency high 6
            0xC9,                   // RET
        ];
        let play = [0x21, 0x01, 0xC0, 0x34, 0xC9]; // LD HL,C001; INC (HL); RET
        let mut data = vec![0u8; 0x30];
        data[..init.len()].copy_from_slice(&init);
        data[0x20..0x25].copy_from_slice(&play);
        f.extend_from_slice(&data);
        f
    }

    #[test]
    fn plays_a_440_hz_tone_and_calls_play_at_vblank_rate() {
        let r = parse(&rip()).unwrap();
        assert_eq!((r.songs, r.title.as_str()), (3, "Tests"));
        let mut p = Player::new(&r, 2);
        let out: Vec<f32> = (0..RATE).map(|_| p.sample().0).collect();
        let crossings = out[4410..].windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
        assert!((760..=830).contains(&crossings), "{crossings}");
        assert_eq!(p.gb.read(0xC000), 2, "INIT got the song number");
        let plays = p.gb.read(0xC001);
        assert!((58..=61).contains(&plays), "{plays} PLAY calls in a second");
    }

    #[test]
    fn every_opcode_runs() {
        for op in 0..=255u8 {
            for cb in [false, true] {
                let mut g = Gb::new(if cb { vec![0xCB, op, 0, 0] } else { vec![op, 0x10, 0x20, 0] });
                g.step();
            }
        }
    }
}
