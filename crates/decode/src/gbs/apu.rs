//! The Game Boy's sound hardware (FF10h-FF3Fh): two pulse channels (the first with sweep), the wave channel,
//! noise, the 512 Hz frame sequencer, panning and master volume. Clocked in T-cycles (4.19 MHz).

const DUTY: [u8; 4] = [0b0000_0001, 0b1000_0001, 0b1000_0111, 0b0111_1110];
const NOISE_DIV: [u32; 8] = [8, 16, 32, 48, 64, 80, 96, 112];
/// Register read masks (unused and write-only bits read as 1).
#[rustfmt::skip]
const READ_OR: [u8; 0x17] = [
    0x80, 0x3F, 0x00, 0xFF, 0xBF, 0xFF, 0x3F, 0x00, 0xFF, 0xBF, 0x7F, 0xFF, 0x9F, 0xFF, 0xBF, 0xFF,
    0xFF, 0x00, 0x00, 0xBF, 0x00, 0x00, 0x70,
];

#[derive(Clone, Copy, Default)]
struct Env {
    vol: u8,
    timer: u8,
}

impl Env {
    fn trigger(&mut self, reg: u8) {
        self.vol = reg >> 4;
        self.timer = reg & 7;
    }

    fn clock(&mut self, reg: u8) {
        let period = reg & 7;
        if period == 0 {
            return;
        }
        if self.timer > 0 {
            self.timer -= 1;
        }
        if self.timer == 0 {
            self.timer = period;
            if reg & 8 != 0 && self.vol < 15 {
                self.vol += 1;
            } else if reg & 8 == 0 && self.vol > 0 {
                self.vol -= 1;
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Chan {
    on: bool,
    length: u16,
    timer: u32,
    step: u8,
    env: Env,
}

#[derive(Clone)]
pub struct Apu {
    pub regs: [u8; 0x30],
    ch: [Chan; 4],
    sweep_timer: u8,
    sweep_on: bool,
    shadow: u16,
    lfsr: u16,
    seq_timer: u32,
    seq_step: u8,
}

impl Apu {
    pub fn new() -> Self {
        let mut a = Apu { regs: [0; 0x30], ch: [Chan::default(); 4], sweep_timer: 0, sweep_on: false, shadow: 0, lfsr: 0x7FFF, seq_timer: 0, seq_step: 0 };
        a.write(0xFF26, 0x80);
        a.write(0xFF24, 0x77);
        a.write(0xFF25, 0xF3);
        a
    }

    fn r(&self, a: u16) -> u8 {
        self.regs[(a - 0xFF10) as usize]
    }

    fn freq(&self, c: usize) -> u16 {
        let base = 0xFF13 + c as u16 * 5;
        self.r(base) as u16 | ((self.r(base + 1) as u16 & 7) << 8)
    }

    fn dac(&self, c: usize) -> bool {
        match c {
            2 => self.r(0xFF1A) & 0x80 != 0,
            _ => self.r(0xFF12 + c as u16 * 5) & 0xF8 != 0,
        }
    }

    pub fn read(&self, a: u16) -> u8 {
        match a {
            0xFF26 => (self.r(0xFF26) & 0x80) | 0x70 | (0..4).fold(0, |m, c| m | ((self.ch[c].on as u8) << c)),
            0xFF10..=0xFF26 => self.r(a) | READ_OR[(a - 0xFF10) as usize],
            0xFF27..=0xFF3F => self.r(a) | if a < 0xFF30 { 0xFF } else { 0 },
            _ => 0xFF,
        }
    }

    pub fn write(&mut self, a: u16, v: u8) {
        if !(0xFF10..=0xFF3F).contains(&a) {
            return;
        }
        let powered = self.r(0xFF26) & 0x80 != 0;
        if a == 0xFF26 {
            if v & 0x80 == 0 {
                self.regs[..0x16].fill(0);
                self.ch = [Chan::default(); 4];
            }
            self.regs[0x16] = v & 0x80;
            return;
        }
        if !powered && a < 0xFF30 {
            return;
        }
        self.regs[(a - 0xFF10) as usize] = v;
        let c = match a {
            0xFF10..=0xFF14 => 0,
            0xFF15..=0xFF19 => 1,
            0xFF1A..=0xFF1E => 2,
            0xFF1F..=0xFF23 => 3,
            _ => return,
        };
        let reg = (a - 0xFF10) as usize % 5;
        match reg {
            1 => self.ch[c].length = if c == 2 { 256 - v as u16 } else { 64 - (v & 63) as u16 },
            2 if c != 2 && !self.dac(c) => self.ch[c].on = false,
            0 if c == 2 && v & 0x80 == 0 => self.ch[2].on = false,
            4 if v & 0x80 != 0 => self.trigger(c),
            _ => {}
        }
    }

    fn trigger(&mut self, c: usize) {
        let dac = self.dac(c);
        let freq = self.freq(c.min(2));
        let ch = &mut self.ch[c];
        ch.on = dac;
        if ch.length == 0 {
            ch.length = if c == 2 { 256 } else { 64 };
        }
        match c {
            0 | 1 => {
                ch.timer = (2048 - freq as u32) * 4;
                let env_reg = self.regs[2 + c * 5];
                self.ch[c].env.trigger(env_reg);
            }
            2 => {
                ch.timer = (2048 - freq as u32) * 2;
                ch.step = 0;
            }
            _ => {
                let env_reg = self.regs[0x11];
                self.ch[3].env.trigger(env_reg);
                self.lfsr = 0x7FFF;
            }
        }
        if c == 0 {
            let s = self.regs[0];
            self.shadow = self.freq(0);
            self.sweep_timer = if (s >> 4) & 7 == 0 { 8 } else { (s >> 4) & 7 };
            self.sweep_on = s & 0x77 != 0;
            if s & 7 != 0 {
                self.sweep_calc();
            }
        }
    }

    fn sweep_calc(&mut self) -> u16 {
        let s = self.regs[0];
        let d = self.shadow >> (s & 7);
        let f = if s & 8 != 0 { self.shadow.wrapping_sub(d) } else { self.shadow + d };
        if f > 2047 {
            self.ch[0].on = false;
        }
        f
    }

    fn sequencer(&mut self) {
        let step = self.seq_step;
        self.seq_step = (step + 1) & 7;
        if step & 1 == 0 {
            for c in 0..4 {
                let len_en = self.regs[4 + c * 5] & 0x40 != 0;
                let ch = &mut self.ch[c];
                if len_en && ch.length > 0 {
                    ch.length -= 1;
                    if ch.length == 0 {
                        ch.on = false;
                    }
                }
            }
        }
        if step == 2 || step == 6 {
            if self.sweep_timer > 0 {
                self.sweep_timer -= 1;
            }
            if self.sweep_timer == 0 {
                let s = self.regs[0];
                let period = (s >> 4) & 7;
                self.sweep_timer = if period == 0 { 8 } else { period };
                if self.sweep_on && period != 0 {
                    let f = self.sweep_calc();
                    if f <= 2047 && s & 7 != 0 {
                        self.shadow = f;
                        self.regs[3] = f as u8;
                        self.regs[4] = (self.regs[4] & !7) | (f >> 8) as u8;
                        self.sweep_calc();
                    }
                }
            }
        }
        if step == 7 {
            for c in [0, 1, 3] {
                let reg = self.regs[2 + c * 5];
                self.ch[c].env.clock(reg);
            }
        }
    }

    /// Runs `t` T-cycles.
    pub fn clock(&mut self, t: u32) {
        if self.r(0xFF26) & 0x80 == 0 {
            return;
        }
        self.seq_timer += t;
        while self.seq_timer >= 8192 {
            self.seq_timer -= 8192;
            self.sequencer();
        }
        for c in 0..4 {
            let period = match c {
                0 | 1 => (2048 - self.freq(c) as u32) * 4,
                2 => (2048 - self.freq(2) as u32) * 2,
                _ => {
                    let r = self.regs[0x12];
                    NOISE_DIV[(r & 7) as usize] << (r >> 4)
                }
            };
            let mut left = t;
            while left > 0 {
                let ch = &mut self.ch[c];
                if ch.timer > left {
                    ch.timer -= left;
                    break;
                }
                left -= ch.timer;
                ch.timer = period.max(1);
                match c {
                    0 | 1 => ch.step = (ch.step + 1) & 7,
                    2 => ch.step = (ch.step + 1) & 31,
                    _ => {
                        let x = (self.lfsr ^ (self.lfsr >> 1)) & 1;
                        self.lfsr = (self.lfsr >> 1) | (x << 14);
                        if self.regs[0x12] & 8 != 0 {
                            self.lfsr = (self.lfsr & !0x40) | (x << 6);
                        }
                    }
                }
            }
        }
    }

    /// The current stereo output, roughly -1..1.
    pub fn output(&self) -> (f32, f32) {
        let mut lr = [0f32; 2];
        let pan = self.r(0xFF25);
        for c in 0..4 {
            if !self.dac(c) {
                continue;
            }
            let ch = &self.ch[c];
            let v = if !ch.on {
                0
            } else {
                match c {
                    0 | 1 => {
                        let duty = DUTY[(self.regs[1 + c * 5] >> 6) as usize];
                        if duty & (0x80 >> ch.step) != 0 { ch.env.vol } else { 0 }
                    }
                    2 => {
                        let b = self.regs[0x20 + (ch.step / 2) as usize];
                        let s = if ch.step & 1 == 0 { b >> 4 } else { b & 15 };
                        match (self.regs[0x0C] >> 5) & 3 {
                            0 => 0,
                            1 => s,
                            2 => s >> 1,
                            _ => s >> 2,
                        }
                    }
                    _ => {
                        if self.lfsr & 1 == 0 { ch.env.vol } else { 0 }
                    }
                }
            };
            let a = v as f32 / 7.5 - 1.0;
            if pan & (0x10 << c) != 0 {
                lr[0] += a;
            }
            if pan & (1 << c) != 0 {
                lr[1] += a;
            }
        }
        let vol = self.r(0xFF24);
        let (vl, vr) = ((((vol >> 4) & 7) + 1) as f32 / 8.0, ((vol & 7) + 1) as f32 / 8.0);
        (lr[0] / 4.0 * vl, lr[1] / 4.0 * vr)
    }
}
