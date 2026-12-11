//! NSF / NSFe (NES music rips): the game's sound driver on our own 6502 ([`cpu`]) and 2A03 APU ([`apu`]).
//! Each song in a file is its own track (`game.nsf#03`). Expansion chips (VRC6, VRC7, FDS, MMC5, N163, 5B)
//! aren't emulated yet; their parts are silent.

mod apu;
mod cpu;

use std::path::Path;

use crate::codecs::{FormatDecoder, OpenedCustom};
use crate::decode::Tags;
use cpu::Nes;

const RATE: u32 = 44_100;
const NTSC_CLOCK: f64 = 1_789_773.0;
const PAL_CLOCK: f64 = 1_662_607.0;
/// Untimed songs play this long at most (many loop forever), then fade; silence ends them sooner.
const DEFAULT_LEN_MS: u64 = 150_000;
const DEFAULT_FADE_MS: u64 = 8_000;
/// Where INIT/PLAY return to; nothing is mapped there.
const SENTINEL: u16 = 0x3FF0;
/// Instructions INIT may run before it's taken to never return.
const INIT_BUDGET: u32 = 5_000_000;

pub fn is_nsf(head: &[u8]) -> bool {
    head.starts_with(b"NESM\x1A") || head.starts_with(b"NSFE")
}

#[derive(Clone, Default)]
struct Rip {
    load: u16,
    init: u16,
    play: u16,
    songs: u32,
    /// 0-based.
    first: u32,
    pal: bool,
    chips: u8,
    banks: Option<[u8; 8]>,
    speed_ntsc: u16,
    speed_pal: u16,
    data: Vec<u8>,
    game: String,
    artist: String,
    times: Vec<i32>,
    fades: Vec<i32>,
    labels: Vec<String>,
}

fn cstr(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).trim().to_string()
}

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn parse(f: &[u8]) -> Result<Rip, String> {
    if f.starts_with(b"NESM\x1A") {
        if f.len() < 0x80 {
            return Err("NSF header cut short".into());
        }
        let banks: [u8; 8] = f[0x70..0x78].try_into().unwrap();
        return Ok(Rip {
            load: u16_at(f, 8),
            init: u16_at(f, 0xA),
            play: u16_at(f, 0xC),
            songs: f[6].max(1) as u32,
            first: (f[7].max(1) - 1) as u32,
            pal: f[0x7A] & 3 == 1,
            chips: f[0x7B],
            banks: banks.iter().any(|&b| b != 0).then_some(banks),
            speed_ntsc: u16_at(f, 0x6E),
            speed_pal: u16_at(f, 0x78),
            data: f[0x80..].to_vec(),
            game: cstr(&f[0xE..0x2E]),
            artist: cstr(&f[0x2E..0x4E]),
            ..Rip::default()
        });
    }
    if !f.starts_with(b"NSFE") {
        return Err("not an NSF file".into());
    }
    let mut r = Rip { speed_ntsc: 16639, speed_pal: 19997, ..Rip::default() };
    let mut p = 4;
    let mut have_info = false;
    while p + 8 <= f.len() {
        let len = u32::from_le_bytes(f[p..p + 4].try_into().unwrap()) as usize;
        let id = &f[p + 4..p + 8];
        let d = &f[p + 8..(p + 8 + len).min(f.len())];
        p += 8 + len;
        match id {
            b"INFO" if d.len() >= 8 => {
                r.load = u16_at(d, 0);
                r.init = u16_at(d, 2);
                r.play = u16_at(d, 4);
                r.pal = d[6] & 3 == 1;
                r.chips = d[7];
                r.songs = d.get(8).map_or(1, |&n| n.max(1) as u32);
                r.first = d.get(9).copied().unwrap_or(0) as u32;
                have_info = true;
            }
            b"DATA" => r.data = d.to_vec(),
            b"BANK" => {
                let mut b = [0u8; 8];
                b[..d.len().min(8)].copy_from_slice(&d[..d.len().min(8)]);
                r.banks = Some(b);
            }
            b"RATE" if d.len() >= 2 => {
                r.speed_ntsc = u16_at(d, 0);
                if d.len() >= 4 {
                    r.speed_pal = u16_at(d, 2);
                }
            }
            b"time" => r.times = d.as_chunks::<4>().0.iter().map(|c| i32::from_le_bytes(*c)).collect(),
            b"fade" => r.fades = d.as_chunks::<4>().0.iter().map(|c| i32::from_le_bytes(*c)).collect(),
            b"tlbl" => r.labels = d.split(|&c| c == 0).map(|s| String::from_utf8_lossy(s).trim().to_string()).collect(),
            b"auth" => {
                let mut s = d.split(|&c| c == 0).map(|s| String::from_utf8_lossy(s).trim().to_string());
                r.game = s.next().unwrap_or_default();
                r.artist = s.next().unwrap_or_default();
            }
            b"NEND" => break,
            _ => {}
        }
    }
    if !have_info || r.data.is_empty() {
        return Err("NSFe without INFO or DATA".into());
    }
    Ok(r)
}

/// How many songs a rip holds (for the library to list each).
pub fn songs(path: &Path) -> Option<u32> {
    let f = std::fs::read(path).ok()?;
    parse(&f).ok().map(|r| r.songs)
}

struct Player {
    nes: Box<Nes>,
    /// CPU cycles per output sample and per PLAY call.
    per_sample: f64,
    per_play: f64,
    cycle_frac: f64,
    to_play: f64,
    in_call: bool,
    play: u16,
    dc: (f32, f32),
}

impl Player {
    fn new(r: &Rip, song: u32) -> Self {
        // the ROM in 4 KB pages: banked rips start at their load address's offset in a page
        let prg = match r.banks {
            Some(_) => {
                let mut p = vec![0u8; (r.load & 0xFFF) as usize];
                p.extend_from_slice(&r.data);
                p
            }
            None => {
                let mut p = vec![0u8; 0x8000];
                let at = r.load.saturating_sub(0x8000) as usize;
                let n = r.data.len().min(0x8000 - at);
                p[at..at + n].copy_from_slice(&r.data[..n]);
                p
            }
        };
        let mut nes = Box::new(Nes::new(prg, r.pal));
        if let Some(b) = r.banks {
            nes.banks = b;
        }
        let (clock, speed, default) = if r.pal { (PAL_CLOCK, r.speed_pal, 19997) } else { (NTSC_CLOCK, r.speed_ntsc, 16639) };
        let speed = if speed == 0 { default } else { speed };
        let mut p = Player {
            nes,
            per_sample: clock / RATE as f64,
            per_play: clock * speed as f64 / 1_000_000.0,
            cycle_frac: 0.0,
            to_play: 0.0,
            in_call: false,
            play: r.play,
            dc: (0.0, 0.0),
        };
        p.nes.a = song as u8;
        p.nes.x = r.pal as u8;
        p.call(r.init);
        let mut budget = INIT_BUDGET;
        let mut sink = 0.0;
        while p.in_call && budget > 0 {
            let c = p.step_cpu();
            p.nes.clock_apu(c, &mut sink);
            budget -= 1;
        }
        p.in_call = false;
        p
    }

    fn call(&mut self, to: u16) {
        let ret = SENTINEL.wrapping_sub(1);
        self.nes.push((ret >> 8) as u8);
        self.nes.push(ret as u8);
        self.nes.pc = to;
        self.in_call = true;
    }

    fn step_cpu(&mut self) -> u32 {
        let c = self.nes.step();
        if self.nes.pc == SENTINEL {
            self.in_call = false;
        }
        c
    }

    /// One output sample (mono; the NES is mono).
    fn sample(&mut self) -> f32 {
        self.cycle_frac += self.per_sample;
        let cycles = self.cycle_frac as u32;
        self.cycle_frac -= cycles as f64;
        let mut done = 0;
        let mut sum = 0.0;
        while done < cycles {
            if !self.in_call && self.to_play <= 0.0 {
                self.to_play += self.per_play;
                self.call(self.play);
            }
            let c = if self.in_call { self.step_cpu() } else { (cycles - done).min(self.to_play.ceil().max(1.0) as u32) };
            self.to_play -= c as f64;
            self.nes.clock_apu(c, &mut sum);
            done += c;
        }
        let x = sum / done.max(1) as f32;
        // DC blocker (the console's output is AC-coupled too)
        let y = x - self.dc.0 + 0.996 * self.dc.1;
        self.dc = (x, y);
        y
    }
}

pub fn open(path: &Path) -> Result<OpenedCustom, String> {
    let r = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display())).and_then(|f| parse(&f).map_err(|e| format!("{}: {e}", path.display())))?;
    open_rip(path, r.clone(), r.first)
}

/// One song (0-based) of a rip.
pub fn open_song(path: &Path, song: u32) -> Result<OpenedCustom, String> {
    let r = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display())).and_then(|f| parse(&f).map_err(|e| format!("{}: {e}", path.display())))?;
    if song >= r.songs {
        return Err(format!("{}: no song {}", path.display(), song + 1));
    }
    open_rip(path, r, song)
}

fn open_rip(path: &Path, r: Rip, song: u32) -> Result<OpenedCustom, String> {
    if r.chips != 0 {
        crate::log(&format!("{}: expansion sound chips ({:#04x}) not emulated yet", path.display(), r.chips));
    }
    let i = song as usize;
    let timed = r.times.get(i).filter(|&&t| t >= 0).map(|&t| t as u64);
    let len = timed.unwrap_or(DEFAULT_LEN_MS);
    let fade = r.fades.get(i).filter(|&&t| t >= 0).map_or(if timed.is_some() { 0 } else { DEFAULT_FADE_MS }, |&t| t as u64);
    let label = r.labels.get(i).filter(|l| !l.is_empty()).cloned();
    let tags = Tags {
        title: label.unwrap_or_else(|| format!("Song {}", song + 1)),
        artist: r.artist.clone(),
        album: r.game.clone(),
        track: song + 1,
        ..Tags::default()
    };
    let ms = |m: u64| m * RATE as u64 / 1000;
    let (fade_at, end) = (ms(len), ms(len + fade));
    let dec = NsfDecoder { rip: r, song, player: None, pos: 0, fade_at, end, quiet: 0 };
    Ok(OpenedCustom { dec: Box::new(dec), rate: RATE, frames: Some(end), tags })
}

struct NsfDecoder {
    rip: Rip,
    song: u32,
    /// Started on the first block, so scanning the library doesn't run INIT.
    player: Option<Player>,
    pos: u64,
    fade_at: u64,
    end: u64,
    /// Samples of silence in a row; a song that stops ends there.
    quiet: u64,
}

impl NsfDecoder {
    fn player(&mut self) -> &mut Player {
        if self.player.is_none() {
            self.player = Some(Player::new(&self.rip, self.song));
        }
        self.player.as_mut().unwrap()
    }
}

impl FormatDecoder for NsfDecoder {
    fn next_stereo(&mut self) -> Option<Vec<f32>> {
        if self.pos >= self.end {
            return None;
        }
        let n = 2048.min(self.end - self.pos);
        let (pos, fade_at, end) = (self.pos, self.fade_at, self.end);
        let mut out = Vec::with_capacity(n as usize * 2);
        let mut quiet = self.quiet;
        let p = self.player();
        for k in 0..n {
            let s = p.sample();
            quiet = if s.abs() < 1e-4 { quiet + 1 } else { 0 };
            let at = pos + k;
            let g = if at < fade_at { 1.0 } else { (end - at) as f32 / (end - fade_at).max(1) as f32 };
            out.push(s * g);
            out.push(s * g);
        }
        self.quiet = quiet;
        self.pos += n;
        // 3 s of silence after the first second: the song has ended
        if self.quiet > 3 * RATE as u64 && self.pos > RATE as u64 * 4 {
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

    /// A hand-built NSF: INIT turns on pulse 1 at 440 Hz; PLAY counts calls in RAM.
    fn rip() -> Vec<u8> {
        let mut f = vec![0u8; 0x80];
        f[..5].copy_from_slice(b"NESM\x1A");
        f[5] = 1;
        f[6] = 2;
        f[7] = 1;
        f[8..10].copy_from_slice(&0x8000u16.to_le_bytes());
        f[0xA..0xC].copy_from_slice(&0x8000u16.to_le_bytes());
        f[0xC..0xE].copy_from_slice(&0x8020u16.to_le_bytes());
        f[0xE..0x13].copy_from_slice(b"Tests");
        f[0x6E..0x70].copy_from_slice(&16639u16.to_le_bytes());
        // 440 Hz: period = 1789773 / (16 * 440) - 1 = 253
        #[rustfmt::skip]
        let init = [
            0x8D, 0x00, 0x02,       // STA $0200 (song number)
            0xA9, 0x01, 0x8D, 0x15, 0x40, // LDA #1, STA $4015
            0xA9, 0xBF, 0x8D, 0x00, 0x40, // duty 50%, constant volume 15
            0xA9, 0xFD, 0x8D, 0x02, 0x40, // period low
            0xA9, 0x08, 0x8D, 0x03, 0x40, // period high 0, length index 1
            0x60,                   // RTS
        ];
        let play = [0xEE, 0x01, 0x02, 0x60]; // INC $0201, RTS
        let mut data = vec![0u8; 0x40];
        data[..init.len()].copy_from_slice(&init);
        data[0x20..0x24].copy_from_slice(&play);
        f.extend_from_slice(&data);
        f
    }

    #[test]
    fn plays_a_440_hz_tone_and_calls_play_at_60_hz() {
        let r = parse(&rip()).unwrap();
        assert_eq!((r.songs, r.first, r.game.as_str()), (2, 0, "Tests"));
        let mut p = Player::new(&r, 1);
        let out: Vec<f32> = (0..RATE).map(|_| p.sample()).collect();
        let crossings = out[4410..].windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
        // 0.9 s of 440 Hz = ~792 crossings
        assert!((760..=830).contains(&crossings), "{crossings}");
        assert_eq!(p.nes.read(0x200), 1, "INIT got the song number");
        let plays = p.nes.read(0x201);
        assert!((59..=61).contains(&plays), "{plays} PLAY calls in a second");
    }

    #[test]
    fn song_paths_round_trip() {
        use crate::codecs::{song_path, split_song};
        let p = song_path(Path::new("music/Game.nsf"), 3);
        assert_eq!(p, Path::new("music/Game.nsf#03"));
        assert_eq!(split_song(&p), Some((Path::new("music/Game.nsf").to_path_buf(), 3)));
        assert_eq!(split_song(Path::new("album.cue#03")), None);
        assert_eq!(split_song(Path::new("a.nsf#x")), None);
    }

    #[test]
    fn every_opcode_runs() {
        for op in 0..=255u8 {
            let mut n = Nes::new(vec![op, 0x10, 0x20], false);
            n.pc = 0x8000;
            n.step();
        }
    }
}
