//! The SN76489 / Sega PSG: three square-wave tone channels and a noise channel, 2 dB volume steps, Game Gear
//! stereo. Clocked at its input clock / 16.

/// Linear amplitude for each 4-bit attenuation (2 dB a step; 15 is off), scaled so four channels fit.
const VOLUME: [f32; 16] = {
    let mut t = [0f32; 16];
    let mut i = 0;
    let mut v = 0.25f32;
    while i < 15 {
        t[i] = v;
        v *= 0.794_328_2; // -2 dB
        i += 1;
    }
    t
};

#[derive(Clone)]
pub struct Psg {
    period: [u16; 4],
    vol: [u8; 4],
    counter: [u16; 4],
    out: [bool; 4],
    latched: usize,
    latched_vol: bool,
    lfsr: u32,
    feedback: u32,
    width: u32,
    /// Game Gear stereo: bits 4-7 left, 0-3 right, per channel.
    pub stereo: u8,
}

impl Psg {
    pub fn new(feedback: u16, width: u8) -> Self {
        let feedback = if feedback == 0 { 0x0009 } else { feedback as u32 };
        let width = if width == 0 { 16 } else { width as u32 };
        Psg { period: [0; 4], vol: [15; 4], counter: [0; 4], out: [false; 4], latched: 0, latched_vol: false, lfsr: 1 << (width - 1), feedback, width, stereo: 0xFF }
    }

    pub fn write(&mut self, v: u8) {
        if v & 0x80 != 0 {
            self.latched = ((v >> 5) & 3) as usize;
            self.latched_vol = v & 0x10 != 0;
            if self.latched_vol {
                self.vol[self.latched] = v & 15;
            } else if self.latched == 3 {
                self.period[3] = (v & 7) as u16;
                self.lfsr = 1 << (self.width - 1);
            } else {
                self.period[self.latched] = (self.period[self.latched] & 0x3F0) | (v & 15) as u16;
            }
        } else if self.latched_vol {
            self.vol[self.latched] = v & 15;
        } else if self.latched == 3 {
            self.period[3] = (v & 7) as u16;
            self.lfsr = 1 << (self.width - 1);
        } else {
            self.period[self.latched] = (self.period[self.latched] & 15) | ((v & 0x3F) as u16) << 4;
        }
    }

    /// One tick (input clock / 16).
    pub fn clock(&mut self) {
        for c in 0..3 {
            if self.counter[c] > 0 {
                self.counter[c] -= 1;
            }
            if self.counter[c] == 0 {
                self.counter[c] = self.period[c];
                self.out[c] = !self.out[c];
            }
        }
        if self.counter[3] > 0 {
            self.counter[3] -= 1;
        }
        if self.counter[3] == 0 {
            let p = self.period[3] & 3;
            self.counter[3] = if p == 3 { self.period[2] } else { 0x10 << p };
            self.out[3] = !self.out[3];
            // the shift register moves on the rising edge only
            if self.out[3] {
                let fb = if self.period[3] & 4 != 0 { (self.lfsr & self.feedback).count_ones() & 1 } else { self.lfsr & 1 };
                self.lfsr = (self.lfsr >> 1) | (fb << (self.width - 1));
            }
        }
    }

    pub fn output(&self) -> (f32, f32) {
        let (mut l, mut r) = (0.0, 0.0);
        for c in 0..4 {
            let on = match c {
                // periods 0 and 1 hold the output high: games play samples through the volume
                0..=2 => self.period[c] <= 1 || self.out[c],
                _ => self.lfsr & 1 != 0,
            };
            let a = if on { VOLUME[self.vol[c] as usize] } else { -VOLUME[self.vol[c] as usize] };
            if self.stereo & (0x10 << c) != 0 {
                l += a;
            }
            if self.stereo & (1 << c) != 0 {
                r += a;
            }
        }
        (l, r)
    }
}
