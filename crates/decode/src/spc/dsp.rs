//! The SNES sound chip (S-DSP), from the public hardware notes (fullsnes "SNES APU DSP ..."): 8 BRR voices with
//! Gaussian interpolation, ADSR/GAIN envelopes, pitch modulation, noise, and the echo unit with its 8-tap FIR.
//! One [`Dsp::sample`] is one 32 kHz stereo sample.

use super::gauss::GAUSS;

/// Samples between envelope/noise steps for each 5-bit rate (0 = never), and the phase of each rate's step
/// against the shared counter.
#[rustfmt::skip]
const RATES: [u32; 32] = [
    0, 2048, 1536, 1280, 1024, 768, 640, 512, 384, 320, 256, 192, 160, 128, 96, 80,
    64, 48, 40, 32, 24, 20, 16, 12, 10, 8, 6, 5, 4, 3, 2, 1,
];
#[rustfmt::skip]
const OFFSETS: [u32; 32] = [
    0, 0, 1040, 536, 0, 1040, 536, 0, 1040, 536, 0, 1040, 536, 0, 1040, 536,
    0, 1040, 536, 0, 1040, 536, 0, 1040, 536, 0, 1040, 536, 0, 1040, 0, 0,
];
const COUNTER_RANGE: u32 = 2048 * 5 * 3;

#[derive(Clone, Copy, PartialEq, Default)]
enum Mode {
    #[default]
    Release,
    Attack,
    Decay,
    Sustain,
}

#[derive(Clone, Copy, Default)]
struct Voice {
    /// Address of the BRR block being played.
    addr: u16,
    header: u8,
    /// Sample position: bits 12+ index the block's 16 samples, bits 4..11 the Gaussian table.
    counter: u32,
    /// Three samples of the previous block, then this block's 16 (15-bit).
    s: [i32; 19],
    env: i32,
    hidden_env: i32,
    mode: Mode,
    /// Samples to wait after key on before playing.
    kon_delay: u8,
    out: i32,
}

#[derive(Clone)]
pub struct Dsp {
    pub regs: [u8; 128],
    v: [Voice; 8],
    endx: u8,
    /// KON written since the last key-on poll.
    new_kon: u8,
    every_other: bool,
    counter: u32,
    noise: i32,
    echo_pos: usize,
    echo_len: usize,
    fir: [[i32; 8]; 2],
    fir_pos: usize,
}

fn clamp16(v: i32) -> i32 {
    v.clamp(-0x8000, 0x7FFF)
}

impl Dsp {
    pub fn new() -> Self {
        let mut d = Dsp {
            regs: [0; 128],
            v: [Voice::default(); 8],
            endx: 0,
            new_kon: 0,
            every_other: false,
            counter: 0,
            noise: 0x4000,
            echo_pos: 0,
            echo_len: 0,
            fir: [[0; 8]; 2],
            fir_pos: 0,
        };
        d.regs[0x6C] = 0xE0;
        d
    }

    /// Takes a register snapshot (an SPC file's): voices start silent; KON keys on what it says.
    pub fn load(&mut self, regs: &[u8]) {
        self.regs.copy_from_slice(&regs[..128]);
        self.endx = self.regs[0x7C];
        self.new_kon = self.regs[0x4C];
    }

    pub fn read(&self, r: u8) -> u8 {
        match r & 0x7F {
            0x7C => self.endx,
            r if r & 0xF == 8 => (self.v[(r >> 4) as usize].env >> 4) as u8,
            r if r & 0xF == 9 => (self.v[(r >> 4) as usize].out >> 7) as u8,
            r => self.regs[r as usize],
        }
    }

    pub fn write(&mut self, r: u8, v: u8) {
        self.regs[r as usize] = v;
        match r {
            0x4C => self.new_kon = v,
            0x7C => self.endx = 0,
            _ => {}
        }
    }

    fn reg(&self, voice: usize, r: usize) -> u8 {
        self.regs[voice * 0x10 + r]
    }

    /// True when a step at `rate` falls on this sample.
    fn tick(&self, rate: u32) -> bool {
        rate != 0 && (self.counter + OFFSETS[rate as usize]).is_multiple_of(RATES[rate as usize])
    }

    fn dir_entry(&self, ram: &[u8], voice: usize, loop_: bool) -> u16 {
        let a = (self.regs[0x5D] as usize * 0x100 + self.reg(voice, 4) as usize * 4 + if loop_ { 2 } else { 0 }) & 0xFFFF;
        u16::from_le_bytes([ram[a], ram[(a + 1) & 0xFFFF]])
    }

    /// Decodes the BRR block at the voice's address (9 bytes, 16 samples).
    fn decode(&mut self, ram: &[u8], i: usize) {
        let v = &mut self.v[i];
        let a = v.addr as usize;
        let hdr = ram[a];
        v.header = hdr;
        let shift = hdr >> 4;
        let filter = (hdr >> 2) & 3;
        v.s.copy_within(16..19, 0);
        let (mut p1, mut p2) = (v.s[2], v.s[1]);
        for j in 0..16 {
            let byte = ram[(a + 1 + j / 2) & 0xFFFF];
            let nib = if j & 1 == 0 { byte >> 4 } else { byte & 0xF };
            let nib = ((nib as i8) << 4 >> 4) as i32;
            let mut s = if shift <= 12 { (nib << shift) >> 1 } else if nib < 0 { -0x800 } else { 0 };
            s += match filter {
                0 => 0,
                1 => p1 + ((-p1) >> 4),
                2 => p1 * 2 + ((-p1 * 3) >> 5) - p2 + (p2 >> 4),
                _ => p1 * 2 + ((-p1 * 13) >> 6) - p2 + ((p2 * 3) >> 4),
            };
            // clamp to 16 bits, then keep 15 (the hardware loses the sign bit)
            let s = ((clamp16(s) as i16) << 1) as i32 >> 1;
            v.s[3 + j] = s;
            p2 = p1;
            p1 = s;
        }
    }

    fn envelope(&mut self, i: usize) {
        let adsr1 = self.reg(i, 5);
        let gain = self.reg(i, 7);
        let v = self.v[i];
        let mut env = v.env;
        if v.mode == Mode::Release {
            self.v[i].env = (env - 8).max(0);
            return;
        }
        let rate;
        let mut data = self.reg(i, 6);
        if adsr1 & 0x80 != 0 {
            if matches!(v.mode, Mode::Decay | Mode::Sustain) {
                env -= 1;
                env -= env >> 8;
                rate = if v.mode == Mode::Decay { ((adsr1 >> 3) & 0x0E) as u32 + 0x10 } else { (data & 0x1F) as u32 };
            } else {
                let r = (adsr1 & 0x0F) as u32 * 2 + 1;
                env += if r < 31 { 0x20 } else { 0x400 };
                rate = r;
            }
        } else {
            data = gain;
            let mode = gain >> 5;
            if mode < 4 {
                env = gain as i32 * 0x10;
                rate = 31;
            } else {
                rate = (gain & 0x1F) as u32;
                match mode {
                    4 => env -= 0x20,
                    5 => {
                        env -= 1;
                        env -= env >> 8;
                    }
                    6 => env += 0x20,
                    _ => env += if (v.hidden_env as u32) < 0x600 { 0x20 } else { 0x8 },
                }
            }
        }
        let vm = &mut self.v[i];
        if (env >> 8) == (data >> 5) as i32 && vm.mode == Mode::Decay {
            vm.mode = Mode::Sustain;
        }
        vm.hidden_env = env;
        if !(0..=0x7FF).contains(&env) {
            env = if env < 0 { 0 } else { 0x7FF };
            if vm.mode == Mode::Attack {
                vm.mode = Mode::Decay;
            }
        }
        if self.tick(rate) {
            self.v[i].env = env;
        }
    }

    /// One 32 kHz stereo sample (16-bit range).
    pub fn sample(&mut self, ram: &mut [u8]) -> (i32, i32) {
        self.counter = if self.counter == 0 { COUNTER_RANGE - 1 } else { self.counter - 1 };
        let flg = self.regs[0x6C];
        if self.tick((flg & 0x1F) as u32) {
            let fb = (self.noise << 13) ^ (self.noise << 14);
            self.noise = (fb & 0x4000) ^ (self.noise >> 1);
        }
        // KON/KOFF are polled at 16 kHz
        self.every_other = !self.every_other;
        let (mut kon, mut koff) = (0, 0);
        if self.every_other {
            kon = std::mem::take(&mut self.new_kon);
            koff = self.regs[0x5C];
        }
        let (pmon, non, eon) = (self.regs[0x2D], self.regs[0x3D], self.regs[0x4D]);
        let (mut main, mut echo) = ([0i32; 2], [0i32; 2]);
        let mut prev_out = 0;
        for i in 0..8 {
            let bit = 1u8 << i;
            if kon & bit != 0 {
                let v = &mut self.v[i];
                v.kon_delay = 5;
                v.mode = Mode::Attack;
                v.env = 0;
                v.hidden_env = 0;
                v.counter = 0;
                v.s = [0; 19];
                self.v[i].addr = self.dir_entry(ram, i, false);
                self.endx &= !bit;
            }
            if koff & bit != 0 || flg & 0x80 != 0 {
                self.v[i].mode = Mode::Release;
                if flg & 0x80 != 0 {
                    self.v[i].env = 0;
                }
            }
            if self.v[i].kon_delay > 0 {
                self.v[i].kon_delay -= 1;
                if self.v[i].kon_delay == 0 {
                    self.decode(ram, i);
                    if self.v[i].header & 1 != 0 {
                        self.endx |= bit;
                    }
                }
                self.v[i].out = 0;
                prev_out = 0;
                continue;
            }
            // sample at the current position
            let v = &self.v[i];
            let sample = if non & bit != 0 {
                (self.noise << 17) >> 17
            } else {
                let idx = (v.counter >> 12) as usize;
                let g = ((v.counter >> 4) & 0xFF) as usize;
                let mut o = (GAUSS[0xFF - g] * v.s[idx]) >> 10;
                o += (GAUSS[0x1FF - g] * v.s[idx + 1]) >> 10;
                o += (GAUSS[0x100 + g] * v.s[idx + 2]) >> 10;
                o += (GAUSS[g] * v.s[idx + 3]) >> 10;
                clamp16(o) >> 1
            };
            self.envelope(i);
            let v = &mut self.v[i];
            let out = (sample * v.env) >> 11;
            v.out = out;
            for (c, m) in main.iter_mut().enumerate() {
                let amp = (out * self.regs[i * 0x10 + c] as i8 as i32) >> 6;
                *m = clamp16(*m + amp);
                if eon & bit != 0 {
                    echo[c] = clamp16(echo[c] + amp);
                }
            }
            // pitch, modulated by the previous voice
            let mut step = (self.regs[i * 0x10 + 2] as u32 | (self.regs[i * 0x10 + 3] as u32) << 8) & 0x3FFF;
            if i > 0 && pmon & bit != 0 {
                step = ((step as i32 * ((prev_out >> 4) + 0x400)) >> 10).clamp(0, 0x7FFF) as u32;
            }
            prev_out = out;
            v.counter += step;
            while self.v[i].counter >= 16 << 12 {
                self.v[i].counter -= 16 << 12;
                let v = &mut self.v[i];
                if v.header & 1 != 0 {
                    if v.header & 2 == 0 {
                        v.mode = Mode::Release;
                        v.env = 0;
                    }
                    self.v[i].addr = self.dir_entry(ram, i, true);
                } else {
                    v.addr = v.addr.wrapping_add(9);
                }
                self.decode(ram, i);
                if self.v[i].header & 1 != 0 {
                    self.endx |= bit;
                }
            }
        }
        // echo: read the oldest entry, filter, feed back, write
        let base = self.regs[0x6D] as usize * 0x100;
        if self.echo_pos == 0 {
            self.echo_len = (self.regs[0x7D] & 0xF) as usize * 0x800;
        }
        let at = (base + self.echo_pos) & 0xFFFF;
        self.fir_pos = (self.fir_pos + 1) & 7;
        let mut fir_out = [0i32; 2];
        for (c, out) in fir_out.iter_mut().enumerate() {
            let a = (at + c * 2) & 0xFFFF;
            self.fir[c][self.fir_pos] = i16::from_le_bytes([ram[a], ram[(a + 1) & 0xFFFF]]) as i32 >> 1;
            let mut sum = 0;
            for t in 0..7 {
                sum += (self.fir[c][(self.fir_pos + 1 + t) & 7] * self.regs[t * 0x10 + 0xF] as i8 as i32) >> 6;
            }
            sum = (sum as i16) as i32;
            sum += (self.fir[c][self.fir_pos] * self.regs[0x7F] as i8 as i32) >> 6;
            *out = clamp16(sum) & !1;
        }
        let mut lr = [0i32; 2];
        for c in 0..2 {
            let mvol = self.regs[0x0C + c * 0x10] as i8 as i32;
            let evol = self.regs[0x2C + c * 0x10] as i8 as i32;
            lr[c] = clamp16(((main[c] * mvol) >> 7) + ((fir_out[c] * evol) >> 7));
            let efb = self.regs[0x0D] as i8 as i32;
            let input = clamp16(echo[c] + ((fir_out[c] * efb) >> 7)) & !1;
            if flg & 0x20 == 0 {
                let a = (at + c * 2) & 0xFFFF;
                let b = (input as i16).to_le_bytes();
                ram[a] = b[0];
                ram[(a + 1) & 0xFFFF] = b[1];
            }
        }
        self.echo_pos += 4;
        if self.echo_pos >= self.echo_len {
            self.echo_pos = 0;
        }
        if flg & 0x40 != 0 {
            return (0, 0);
        }
        (lr[0], lr[1])
    }
}
