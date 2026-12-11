//! The NES sound hardware (2A03 APU): two pulse channels, triangle, noise, DMC and the frame counter, mixed with
//! the console's nonlinear DAC curves. Clocked once per CPU cycle.

#[rustfmt::skip]
const LENGTHS: [u8; 32] = [
    10, 254, 20, 2, 40, 4, 80, 6, 160, 8, 60, 10, 14, 12, 26, 14,
    12, 16, 24, 18, 48, 20, 96, 22, 192, 24, 72, 26, 16, 28, 32, 30,
];
const DUTY: [u8; 4] = [0b0100_0000, 0b0110_0000, 0b0111_1000, 0b1001_1111];
#[rustfmt::skip]
const TRIANGLE: [u8; 32] = [
    15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0,
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
];
const NOISE_NTSC: [u16; 16] = [4, 8, 16, 32, 64, 96, 128, 160, 202, 254, 380, 508, 762, 1016, 2034, 4068];
const NOISE_PAL: [u16; 16] = [4, 8, 14, 30, 60, 88, 118, 148, 188, 236, 354, 472, 708, 944, 1890, 3778];
const DMC_NTSC: [u16; 16] = [428, 380, 340, 320, 286, 254, 226, 214, 190, 160, 142, 128, 106, 84, 72, 54];
const DMC_PAL: [u16; 16] = [398, 354, 316, 298, 276, 236, 210, 198, 176, 148, 132, 118, 98, 78, 66, 50];

#[derive(Clone, Copy, Default)]
struct Envelope {
    start: bool,
    divider: u8,
    decay: u8,
}

impl Envelope {
    /// Quarter-frame clock; `reg` is the channel's first register (loop flag bit 5, volume/period bits 0-3).
    fn clock(&mut self, reg: u8) {
        if self.start {
            self.start = false;
            self.decay = 15;
            self.divider = reg & 15;
        } else if self.divider == 0 {
            self.divider = reg & 15;
            if self.decay > 0 {
                self.decay -= 1;
            } else if reg & 0x20 != 0 {
                self.decay = 15;
            }
        } else {
            self.divider -= 1;
        }
    }

    fn volume(&self, reg: u8) -> u8 {
        if reg & 0x10 != 0 { reg & 15 } else { self.decay }
    }
}

#[derive(Clone, Copy, Default)]
struct Pulse {
    regs: [u8; 4],
    timer: u16,
    step: u8,
    length: u8,
    env: Envelope,
    sweep_div: u8,
    sweep_reload: bool,
    /// Pulse 1 subtracts one more when sweeping down (ones' complement).
    second: bool,
}

impl Pulse {
    fn period(&self) -> u16 {
        self.regs[2] as u16 | ((self.regs[3] as u16 & 7) << 8)
    }

    fn target(&self) -> u16 {
        let p = self.period();
        let change = p >> (self.regs[1] & 7);
        if self.regs[1] & 8 != 0 {
            p.saturating_sub(change + if self.second { 0 } else { 1 })
        } else {
            p + change
        }
    }

    fn muted(&self) -> bool {
        self.period() < 8 || self.target() > 0x7FF
    }

    fn write(&mut self, r: usize, v: u8, enabled: bool) {
        self.regs[r] = v;
        match r {
            1 => self.sweep_reload = true,
            3 => {
                if enabled {
                    self.length = LENGTHS[(v >> 3) as usize];
                }
                self.step = 0;
                self.env.start = true;
            }
            _ => {}
        }
    }

    /// Every other CPU cycle.
    fn clock(&mut self) {
        if self.timer == 0 {
            self.timer = self.period();
            self.step = (self.step + 1) & 7;
        } else {
            self.timer -= 1;
        }
    }

    fn half_frame(&mut self) {
        if self.length > 0 && self.regs[0] & 0x20 == 0 {
            self.length -= 1;
        }
        let s = self.regs[1];
        if self.sweep_div == 0 && s & 0x80 != 0 && s & 7 != 0 && !self.muted() {
            let t = self.target();
            self.regs[2] = t as u8;
            self.regs[3] = (self.regs[3] & !7) | ((t >> 8) as u8 & 7);
        }
        if self.sweep_div == 0 || self.sweep_reload {
            self.sweep_div = (s >> 4) & 7;
            self.sweep_reload = false;
        } else {
            self.sweep_div -= 1;
        }
    }

    fn output(&self) -> u8 {
        let duty = DUTY[(self.regs[0] >> 6) as usize];
        if self.length == 0 || self.muted() || duty & (0x80 >> self.step) == 0 {
            0
        } else {
            self.env.volume(self.regs[0])
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Triangle {
    regs: [u8; 4],
    timer: u16,
    step: u8,
    length: u8,
    linear: u8,
    reload: bool,
}

#[derive(Clone, Copy, Default)]
struct Noise {
    regs: [u8; 4],
    timer: u16,
    shift: u16,
    length: u8,
    env: Envelope,
}

#[derive(Clone, Copy, Default)]
struct Dmc {
    regs: [u8; 4],
    timer: u16,
    level: u8,
    addr: u16,
    remaining: u16,
    buffer: Option<u8>,
    shift: u8,
    bits: u8,
    silent: bool,
    irq: bool,
}

#[derive(Clone)]
pub struct Apu {
    pulse: [Pulse; 2],
    tri: Triangle,
    noise: Noise,
    dmc: Dmc,
    status: u8,
    frame_mode: u8,
    frame_cycle: u32,
    odd: bool,
    pal: bool,
    /// A DMC sample byte is wanted from this address (the bus fetches it).
    pub dmc_fetch: Option<u16>,
}

impl Apu {
    pub fn new(pal: bool) -> Self {
        let mut a = Apu {
            pulse: [Pulse::default(), Pulse { second: true, ..Pulse::default() }],
            tri: Triangle::default(),
            noise: Noise { shift: 1, ..Noise::default() },
            dmc: Dmc { silent: true, bits: 8, ..Dmc::default() },
            status: 0,
            frame_mode: 0,
            frame_cycle: 0,
            odd: false,
            pal,
            dmc_fetch: None,
        };
        for r in 0x4000..=0x4013 {
            a.write(r, 0);
        }
        a.write(0x4015, 0x0F);
        a.write(0x4017, 0x40);
        a
    }

    pub fn read_status(&mut self) -> u8 {
        let mut s = 0;
        for (i, p) in self.pulse.iter().enumerate() {
            if p.length > 0 {
                s |= 1 << i;
            }
        }
        if self.tri.length > 0 {
            s |= 4;
        }
        if self.noise.length > 0 {
            s |= 8;
        }
        if self.dmc.remaining > 0 {
            s |= 0x10;
        }
        if self.dmc.irq {
            s |= 0x80;
        }
        s
    }

    pub fn write(&mut self, addr: u16, v: u8) {
        let r = (addr & 3) as usize;
        match addr {
            0x4000..=0x4007 => {
                let i = ((addr - 0x4000) >> 2) as usize;
                let en = self.status & (1 << i) != 0;
                self.pulse[i].write(r, v, en);
            }
            0x4008..=0x400B => {
                self.tri.regs[r] = v;
                if r == 3 {
                    if self.status & 4 != 0 {
                        self.tri.length = LENGTHS[(v >> 3) as usize];
                    }
                    self.tri.reload = true;
                }
            }
            0x400C..=0x400F => {
                self.noise.regs[r] = v;
                if r == 3 {
                    if self.status & 8 != 0 {
                        self.noise.length = LENGTHS[(v >> 3) as usize];
                    }
                    self.noise.env.start = true;
                }
            }
            0x4010..=0x4013 => {
                self.dmc.regs[r] = v;
                match r {
                    0 if v & 0x80 == 0 => self.dmc.irq = false,
                    1 => self.dmc.level = v & 0x7F,
                    _ => {}
                }
            }
            0x4015 => {
                self.status = v;
                if v & 1 == 0 {
                    self.pulse[0].length = 0;
                }
                if v & 2 == 0 {
                    self.pulse[1].length = 0;
                }
                if v & 4 == 0 {
                    self.tri.length = 0;
                }
                if v & 8 == 0 {
                    self.noise.length = 0;
                }
                self.dmc.irq = false;
                if v & 0x10 == 0 {
                    self.dmc.remaining = 0;
                } else if self.dmc.remaining == 0 {
                    self.dmc_restart();
                }
            }
            0x4017 => {
                self.frame_mode = v;
                self.frame_cycle = 0;
                if v & 0x80 != 0 {
                    self.quarter_frame();
                    self.half_frame();
                }
            }
            _ => {}
        }
    }

    fn dmc_restart(&mut self) {
        self.dmc.addr = 0xC000 | (self.dmc.regs[2] as u16) << 6;
        self.dmc.remaining = (self.dmc.regs[3] as u16) << 4 | 1;
    }

    /// The bus answers a DMC fetch.
    pub fn dmc_byte(&mut self, b: u8) {
        self.dmc.buffer = Some(b);
        self.dmc.addr = self.dmc.addr.wrapping_add(1) | 0x8000;
        self.dmc.remaining -= 1;
        if self.dmc.remaining == 0 {
            if self.dmc.regs[0] & 0x40 != 0 {
                self.dmc_restart();
            } else if self.dmc.regs[0] & 0x80 != 0 {
                self.dmc.irq = true;
            }
        }
    }

    fn quarter_frame(&mut self) {
        for i in 0..2 {
            let reg = self.pulse[i].regs[0];
            self.pulse[i].env.clock(reg);
        }
        let reg = self.noise.regs[0];
        self.noise.env.clock(reg);
        let t = &mut self.tri;
        if t.reload {
            t.linear = t.regs[0] & 0x7F;
        } else if t.linear > 0 {
            t.linear -= 1;
        }
        if t.regs[0] & 0x80 == 0 {
            t.reload = false;
        }
    }

    fn half_frame(&mut self) {
        for p in &mut self.pulse {
            p.half_frame();
        }
        if self.tri.length > 0 && self.tri.regs[0] & 0x80 == 0 {
            self.tri.length -= 1;
        }
        if self.noise.length > 0 && self.noise.regs[0] & 0x20 == 0 {
            self.noise.length -= 1;
        }
    }

    /// One CPU cycle.
    pub fn clock(&mut self) {
        // frame counter (NTSC timings; PAL's are close enough for music)
        self.frame_cycle += 1;
        let five = self.frame_mode & 0x80 != 0;
        match self.frame_cycle {
            7457 | 22371 => self.quarter_frame(),
            14913 => {
                self.quarter_frame();
                self.half_frame();
            }
            29829 if !five => {
                self.quarter_frame();
                self.half_frame();
                self.frame_cycle = 0;
            }
            37281 if five => {
                self.quarter_frame();
                self.half_frame();
                self.frame_cycle = 0;
            }
            _ => {}
        }
        // triangle runs at the CPU rate
        let t = &mut self.tri;
        if t.timer == 0 {
            t.timer = t.regs[2] as u16 | ((t.regs[3] as u16 & 7) << 8);
            if t.length > 0 && t.linear > 0 {
                t.step = (t.step + 1) & 31;
            }
        } else {
            t.timer -= 1;
        }
        self.odd = !self.odd;
        if !self.odd {
            return;
        }
        for p in &mut self.pulse {
            p.clock();
        }
        let n = &mut self.noise;
        if n.timer == 0 {
            n.timer = (if self.pal { NOISE_PAL } else { NOISE_NTSC })[(n.regs[2] & 15) as usize] / 2;
            let tap = if n.regs[2] & 0x80 != 0 { 6 } else { 1 };
            let fb = (n.shift ^ (n.shift >> tap)) & 1;
            n.shift = (n.shift >> 1) | (fb << 14);
        } else {
            n.timer -= 1;
        }
        let d = &mut self.dmc;
        if d.timer == 0 {
            d.timer = (if self.pal { DMC_PAL } else { DMC_NTSC })[(d.regs[0] & 15) as usize] / 2;
            if !d.silent {
                if d.shift & 1 != 0 {
                    if d.level <= 125 {
                        d.level += 2;
                    }
                } else if d.level >= 2 {
                    d.level -= 2;
                }
            }
            d.shift >>= 1;
            d.bits -= 1;
            if d.bits == 0 {
                d.bits = 8;
                match d.buffer.take() {
                    Some(b) => {
                        d.shift = b;
                        d.silent = false;
                    }
                    None => d.silent = true,
                }
            }
        } else {
            d.timer -= 1;
        }
        if self.dmc.buffer.is_none() && self.dmc.remaining > 0 {
            self.dmc_fetch = Some(self.dmc.addr);
        }
    }

    /// The mixed output, 0..~1 (nonlinear, like the console's DAC).
    pub fn output(&self) -> f32 {
        let p = (self.pulse[0].output() + self.pulse[1].output()) as f32;
        let pulse = if p == 0.0 { 0.0 } else { 95.88 / (8128.0 / p + 100.0) };
        let t = if self.tri.timer_valid() { TRIANGLE[self.tri.step as usize] } else { 7 } as f32;
        let n = if self.noise.length > 0 && self.noise.shift & 1 == 0 { self.noise.env.volume(self.noise.regs[0]) } else { 0 } as f32;
        let d = self.dmc.level as f32;
        let sum = t / 8227.0 + n / 12241.0 + d / 22638.0;
        let tnd = if sum == 0.0 { 0.0 } else { 159.79 / (1.0 / sum + 100.0) };
        pulse + tnd
    }
}

impl Triangle {
    /// Ultrasonic periods are silenced (as most players do) instead of producing a hiss.
    fn timer_valid(&self) -> bool {
        (self.regs[2] as u16 | ((self.regs[3] as u16 & 7) << 8)) >= 2
    }
}
