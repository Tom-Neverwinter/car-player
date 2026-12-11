//! The PlayStation's sound chip (SPU), from the public hardware notes (psx-spx): 24 ADPCM voices with 4-point
//! Gaussian interpolation, ADSR and sweep envelopes, noise, pitch modulation, the reverb unit, the voice/CD
//! capture buffers and the SPU RAM interrupt. One call to [`Spu::tick`] is one 44.1 kHz output sample.

const RAM: usize = 0x8_0000;
const FILTER: [(i32, i32); 5] = [(0, 0), (60, 0), (115, -52), (98, -55), (122, -60)];

/// Envelope phases.
#[derive(Clone, Copy, PartialEq, Default)]
enum Phase {
    #[default]
    Off,
    Attack,
    Decay,
    Sustain,
    Release,
}

/// One envelope step (psx-spx "Envelope Operation"): returns the new level and sets `wait` (44.1 kHz cycles).
fn envelope(level: i32, shift: u32, step: i32, exponential: bool, decrease: bool, wait: &mut u32) -> i32 {
    if *wait > 0 {
        *wait -= 1;
        return level;
    }
    let mut cycles = 1u32 << shift.saturating_sub(11);
    let mut st = step << 11u32.saturating_sub(shift);
    if exponential && !decrease && level > 0x6000 {
        cycles *= 4;
    }
    if exponential && decrease {
        st = st * level / 0x8000;
    }
    *wait = cycles - 1;
    (level + st).clamp(0, 0x7FFF)
}

/// A voice or main volume: fixed, or sweeping by itself.
#[derive(Clone, Copy, Default)]
struct Volume {
    reg: u16,
    level: i32,
    wait: u32,
}

impl Volume {
    fn set(&mut self, v: u16) {
        self.reg = v;
        if v & 0x8000 == 0 {
            self.level = ((v << 1) as i16) as i32;
        }
        self.wait = 0;
    }

    fn tick(&mut self) {
        let v = self.reg;
        if v & 0x8000 == 0 {
            return;
        }
        let (exp, dec, neg) = (v & 0x4000 != 0, v & 0x2000 != 0, v & 0x1000 != 0);
        let raw = (v & 3) as i32;
        let step = if dec { -8 + raw } else { 7 - raw };
        let mag = envelope(self.level.abs(), ((v >> 2) & 0x1F) as u32, step, exp, dec, &mut self.wait);
        self.level = if neg { -mag } else { mag };
    }
}

#[derive(Clone, Default)]
struct Voice {
    vol_l: Volume,
    vol_r: Volume,
    pitch: u16,
    start: u32,
    adsr: u32,
    repeat: u32,
    /// The CPU wrote the repeat address: loop-start flags no longer move it (until the next key on).
    repeat_fixed: bool,
    cur: u32,
    counter: u32,
    flags: u8,
    /// Three samples of the previous block, then this block's 28.
    s: [i16; 31],
    phase: Phase,
    level: i32,
    wait: u32,
    out: i32,
}

#[derive(Clone)]
pub struct Spu {
    pub ram: Vec<u8>,
    regs: [u16; 0x200],
    v: Vec<Voice>,
    main_l: Volume,
    main_r: Volume,
    pub cnt: u16,
    stat_irq: bool,
    xfer: u32,
    irq_addr: u32,
    pmon: u32,
    non: u32,
    eon: u32,
    endx: u32,
    noise: i32,
    noise_timer: i32,
    rev_pos: u32,
    rev_in: (i32, i32),
    rev_out: (i32, i32),
    odd: bool,
    capture: u32,
    /// Set when the SPU raises its interrupt (IRQ9); the bus takes it.
    pub irq: bool,
}

impl Spu {
    pub fn new() -> Self {
        Spu {
            ram: vec![0; RAM],
            regs: [0; 0x200],
            v: vec![Voice::default(); 24],
            main_l: Volume::default(),
            main_r: Volume::default(),
            cnt: 0,
            stat_irq: false,
            xfer: 0,
            irq_addr: 0,
            pmon: 0,
            non: 0,
            eon: 0,
            endx: 0,
            noise: 1,
            noise_timer: 0,
            rev_pos: 0,
            rev_in: (0, 0),
            rev_out: (0, 0),
            odd: false,
            capture: 0,
            irq: false,
        }
    }

    fn check_irq(&mut self, addr: u32, len: u32) {
        if self.cnt & 0x40 != 0 && self.irq_addr.wrapping_sub(addr) < len && !self.stat_irq {
            self.stat_irq = true;
            self.irq = true;
        }
    }

    fn rd(&self, a: u32) -> i32 {
        let a = (a & (RAM as u32 - 2)) as usize;
        i16::from_le_bytes([self.ram[a], self.ram[a + 1]]) as i32
    }

    fn wr(&mut self, a: u32, v: i32) {
        let a = (a & (RAM as u32 - 2)) as usize;
        self.ram[a..a + 2].copy_from_slice(&(v.clamp(-0x8000, 0x7FFF) as i16).to_le_bytes());
    }

    /// A halfword into SPU RAM at the transfer address (FIFO or DMA).
    pub fn push(&mut self, v: u16) {
        let a = self.xfer;
        self.check_irq(a, 2);
        self.ram[a as usize..a as usize + 2].copy_from_slice(&v.to_le_bytes());
        self.xfer = (a + 2) & (RAM as u32 - 1);
    }

    /// A halfword from SPU RAM at the transfer address (DMA read).
    pub fn pull(&mut self) -> u16 {
        let a = self.xfer as usize;
        self.xfer = (self.xfer + 2) & (RAM as u32 - 1);
        u16::from_le_bytes([self.ram[a], self.ram[a + 1]])
    }

    pub fn read(&self, off: u32) -> u16 {
        let off = off & 0x3FE;
        if off < 0x180 {
            let v = &self.v[(off >> 4) as usize];
            return match off & 0xF {
                0xC => v.level as u16,
                0xE => (v.repeat >> 3) as u16,
                _ => self.regs[(off >> 1) as usize],
            };
        }
        match off {
            0x19C => self.endx as u16,
            0x19E => (self.endx >> 16) as u16,
            0x1AA => self.cnt,
            0x1AE => (self.cnt & 0x3F) | if self.stat_irq { 0x40 } else { 0 } | if self.capture >= 0x100 { 0x800 } else { 0 },
            0x1B8 => self.main_l.level as u16,
            0x1BA => self.main_r.level as u16,
            0x200..=0x25F => {
                let v = &self.v[((off - 0x200) >> 2) as usize];
                (if off & 2 == 0 { v.vol_l.level } else { v.vol_r.level }) as u16
            }
            _ => self.regs[(off >> 1) as usize],
        }
    }

    pub fn write(&mut self, off: u32, val: u16) {
        let off = off & 0x3FE;
        self.regs[(off >> 1) as usize] = val;
        if off < 0x180 {
            let v = &mut self.v[(off >> 4) as usize];
            match off & 0xF {
                0x0 => v.vol_l.set(val),
                0x2 => v.vol_r.set(val),
                0x4 => v.pitch = val,
                0x6 => v.start = (val as u32) << 3,
                0x8 => v.adsr = (v.adsr & 0xFFFF_0000) | val as u32,
                0xA => v.adsr = (v.adsr & 0xFFFF) | (val as u32) << 16,
                0xC => v.level = val as i16 as i32,
                _ => {
                    v.repeat = (val as u32) << 3;
                    v.repeat_fixed = true;
                }
            }
            return;
        }
        let lo = |w: u32, v: u16| (w & 0xFFFF_0000) | v as u32;
        let hi = |w: u32, v: u16| (w & 0xFFFF) | ((v as u32 & 0xFF) << 16);
        match off {
            0x180 => self.main_l.set(val),
            0x182 => self.main_r.set(val),
            0x188 => self.key_on(val as u32),
            0x18A => self.key_on((val as u32 & 0xFF) << 16),
            0x18C => self.key_off(val as u32),
            0x18E => self.key_off((val as u32 & 0xFF) << 16),
            0x190 => self.pmon = lo(self.pmon, val),
            0x192 => self.pmon = hi(self.pmon, val),
            0x194 => self.non = lo(self.non, val),
            0x196 => self.non = hi(self.non, val),
            0x198 => self.eon = lo(self.eon, val),
            0x19A => self.eon = hi(self.eon, val),
            0x1A2 => self.rev_pos = (val as u32) << 3,
            0x1A4 => self.irq_addr = (val as u32) << 3,
            0x1A6 => self.xfer = (val as u32) << 3,
            0x1A8 => self.push(val),
            0x1AA => {
                self.cnt = val;
                if val & 0x40 == 0 {
                    self.stat_irq = false; // acknowledge
                }
                if val & 0x8000 == 0 {
                    for v in &mut self.v {
                        v.phase = Phase::Off;
                        v.level = 0;
                    }
                }
            }
            _ => {}
        }
    }

    fn key_on(&mut self, bits: u32) {
        if self.cnt & 0x8000 == 0 {
            return;
        }
        for i in 0..24 {
            if bits & (1 << i) == 0 {
                continue;
            }
            let v = &mut self.v[i];
            v.cur = v.start & !7;
            v.counter = 0;
            v.phase = Phase::Attack;
            v.level = 0;
            v.wait = 0;
            v.repeat_fixed = false;
            v.s = [0; 31];
            self.endx &= !(1 << i);
            self.decode(i);
        }
    }

    fn key_off(&mut self, bits: u32) {
        for i in 0..24 {
            if bits & (1 << i) != 0 && self.v[i].phase != Phase::Off {
                self.v[i].phase = Phase::Release;
                self.v[i].wait = 0;
            }
        }
    }

    /// Decodes the 28 samples of the block at the voice's current address.
    fn decode(&mut self, i: usize) {
        let cur = self.v[i].cur & (RAM as u32 - 16);
        self.check_irq(cur, 16);
        let b = &self.ram[cur as usize..cur as usize + 16];
        let (hdr, flags) = (b[0], b[1]);
        let mut shift = (hdr & 0xF) as u32;
        if shift > 12 {
            shift = 9;
        }
        let (f0, f1) = FILTER[((hdr >> 4) & 7).min(4) as usize];
        let mut d = [0i16; 28];
        for (j, o) in d.iter_mut().enumerate() {
            let nib = (b[2 + j / 2] >> ((j & 1) * 4)) & 0xF;
            *o = ((nib as i16) << 12) >> shift;
        }
        let v = &mut self.v[i];
        v.flags = flags;
        if flags & 4 != 0 && !v.repeat_fixed {
            v.repeat = cur;
        }
        v.s.copy_within(28..31, 0);
        let (mut old, mut older) = (v.s[2] as i32, v.s[1] as i32);
        for (j, &x) in d.iter().enumerate() {
            let s = (x as i32 + ((old * f0 + older * f1 + 32) >> 6)).clamp(-0x8000, 0x7FFF);
            v.s[3 + j] = s as i16;
            older = old;
            old = s;
        }
    }

    /// The block after the current one: loops, ends, or the next 16 bytes.
    fn next_block(&mut self, i: usize) {
        let v = &mut self.v[i];
        if v.flags & 1 != 0 {
            self.endx |= 1 << i;
            v.cur = v.repeat;
            if v.flags & 2 == 0 {
                v.phase = Phase::Off;
                v.level = 0;
            }
        } else {
            v.cur = (v.cur + 16) & (RAM as u32 - 1);
        }
        self.decode(i);
    }

    fn adsr_tick(v: &mut Voice) {
        let a = v.adsr;
        match v.phase {
            Phase::Off => v.level = 0,
            Phase::Attack => {
                v.level = envelope(v.level, (a >> 10) & 0x1F, 7 - ((a >> 8) & 3) as i32, a & 0x8000 != 0, false, &mut v.wait);
                if v.level >= 0x7FFF {
                    v.phase = Phase::Decay;
                    v.wait = 0;
                }
            }
            Phase::Decay => {
                v.level = envelope(v.level, (a >> 4) & 0xF, -8, true, true, &mut v.wait);
                if v.level <= (((a & 0xF) as i32) + 1) * 0x800 {
                    v.phase = Phase::Sustain;
                    v.wait = 0;
                }
            }
            Phase::Sustain => {
                let dec = a & (1 << 30) != 0;
                let raw = ((a >> 22) & 3) as i32;
                v.level = envelope(v.level, (a >> 24) & 0x1F, if dec { -8 + raw } else { 7 - raw }, a & (1 << 31) != 0, dec, &mut v.wait);
            }
            Phase::Release => {
                v.level = envelope(v.level, (a >> 16) & 0x1F, -8, a & (1 << 21) != 0, true, &mut v.wait);
                if v.level == 0 {
                    v.phase = Phase::Off;
                }
            }
        }
    }

    /// One 44.1 kHz stereo sample, 16-bit range.
    pub fn tick(&mut self) -> (i32, i32) {
        // noise generator
        let step = 4 + ((self.cnt >> 8) & 3) as i32;
        let nshift = ((self.cnt >> 10) & 0xF) as i32;
        self.noise_timer -= step;
        let n = self.noise as u32;
        let parity = ((n >> 15) ^ (n >> 12) ^ (n >> 11) ^ (n >> 10) ^ 1) & 1;
        if self.noise_timer < 0 {
            self.noise = ((n << 1) | parity) as u16 as i16 as i32;
            self.noise_timer += 0x20000 >> nshift;
            if self.noise_timer < 0 {
                self.noise_timer += 0x20000 >> nshift;
            }
        }
        let (mut dl, mut dr, mut rl, mut rr) = (0i32, 0i32, 0i32, 0i32);
        let mut prev_out = 0;
        for i in 0..24 {
            let v = &mut self.v[i];
            let idx = (v.counter >> 12) as usize;
            let g = ((v.counter >> 4) & 0xFF) as usize;
            let sample = if self.non & (1 << i) != 0 {
                self.noise
            } else {
                ((super::gauss::GAUSS[0xFF - g] * v.s[idx] as i32) >> 15)
                    + ((super::gauss::GAUSS[0x1FF - g] * v.s[idx + 1] as i32) >> 15)
                    + ((super::gauss::GAUSS[0x100 + g] * v.s[idx + 2] as i32) >> 15)
                    + ((super::gauss::GAUSS[g] * v.s[idx + 3] as i32) >> 15)
            };
            Self::adsr_tick(v);
            v.vol_l.tick();
            v.vol_r.tick();
            let out = (sample * v.level) >> 15;
            v.out = out;
            let (l, r) = ((out * v.vol_l.level) >> 15, (out * v.vol_r.level) >> 15);
            dl += l;
            dr += r;
            if self.eon & (1 << i) != 0 {
                rl += l;
                rr += r;
            }
            // pitch, with modulation by the previous voice's output
            let mut step = v.pitch as u32;
            if i > 0 && self.pmon & (1 << i) != 0 {
                let factor = (prev_out + 0x8000) as u32;
                step = (((step as i16 as i32) * factor as i32) >> 15) as u32 & 0xFFFF;
            }
            prev_out = out;
            v.counter += step.min(0x4000);
            while self.v[i].counter >= 28 << 12 {
                self.v[i].counter -= 28 << 12;
                self.next_block(i);
            }
        }
        // capture buffers: CD (silent here), voice 1 and voice 3
        let c = self.capture * 2;
        let (v1, v3) = (self.v[1].out, self.v[3].out);
        for (base, val) in [(0, 0), (0x400, 0), (0x800, v1), (0xC00, v3)] {
            self.wr(base + c, val);
            self.check_irq(base + c, 2);
        }
        self.capture = (self.capture + 1) & 0x1FF;
        // reverb at 22.05 kHz
        self.rev_in = (self.rev_in.0 + rl, self.rev_in.1 + rr);
        self.odd = !self.odd;
        if !self.odd {
            let input = (self.rev_in.0 / 2, self.rev_in.1 / 2);
            self.rev_in = (0, 0);
            self.rev_out = self.reverb(input);
        }
        self.main_l.tick();
        self.main_r.tick();
        let l = ((dl + self.rev_out.0).clamp(-0x8000, 0x7FFF) * self.main_l.level) >> 15;
        let r = ((dr + self.rev_out.1).clamp(-0x8000, 0x7FFF) * self.main_r.level) >> 15;
        if self.cnt & 0x4000 == 0 {
            return (0, 0);
        }
        (l.clamp(-0x8000, 0x7FFF), r.clamp(-0x8000, 0x7FFF))
    }

    /// psx-spx "SPU Reverb Formula", left and right together.
    fn reverb(&mut self, (inl, inr): (i32, i32)) -> (i32, i32) {
        let reg = |r: usize| self.regs[(0x1C0 >> 1) + r] as i16 as i32;
        let off = |r: usize| (self.regs[(0x1C0 >> 1) + r] as u32) << 3;
        let base = (self.regs[0x1A2 >> 1] as u32) << 3;
        let size = (RAM as u32).saturating_sub(base).max(2);
        let pos = self.rev_pos;
        let at = |o: u32| -> u32 { base + (pos.wrapping_sub(base).wrapping_add(o)) % size };
        let m = |x: i32| x >> 15;
        let (d_apf1, d_apf2) = (off(0), off(1));
        let (v_iir, v_c1, v_c2, v_c3, v_c4, v_wall, v_apf1, v_apf2) = (reg(2), reg(3), reg(4), reg(5), reg(6), reg(7), reg(8), reg(9));
        let (ml_same, mr_same, ml_c1, mr_c1, ml_c2, mr_c2) = (off(0xA), off(0xB), off(0xC), off(0xD), off(0xE), off(0xF));
        let (dl_same, dr_same, ml_diff, mr_diff, ml_c3, mr_c3) = (off(0x10), off(0x11), off(0x12), off(0x13), off(0x14), off(0x15));
        let (ml_c4, mr_c4, dl_diff, dr_diff, ml_apf1, mr_apf1, ml_apf2, mr_apf2) =
            (off(0x16), off(0x17), off(0x18), off(0x19), off(0x1A), off(0x1B), off(0x1C), off(0x1D));
        let (v_lin, v_rin) = (reg(0x1E), reg(0x1F));
        let lin = m(inl * v_lin);
        let rin = m(inr * v_rin);
        let enabled = self.cnt & 0x80 != 0;
        if enabled {
            let same = |s: &Self, input: i32, dst: u32, src: u32| {
                let prev = s.rd(at(dst.wrapping_sub(2)));
                m((input + m(s.rd(at(src)) * v_wall) - prev) * v_iir) + prev
            };
            let l = same(self, lin, ml_same, dl_same);
            let r = same(self, rin, mr_same, dr_same);
            let ld = same(self, lin, ml_diff, dr_diff);
            let rd = same(self, rin, mr_diff, dl_diff);
            self.wr(at(ml_same), l);
            self.wr(at(mr_same), r);
            self.wr(at(ml_diff), ld);
            self.wr(at(mr_diff), rd);
        }
        let comb = |s: &Self, a: u32, b: u32, c: u32, d: u32| {
            m(v_c1 * s.rd(at(a))) + m(v_c2 * s.rd(at(b))) + m(v_c3 * s.rd(at(c))) + m(v_c4 * s.rd(at(d)))
        };
        let mut lo = comb(self, ml_c1, ml_c2, ml_c3, ml_c4);
        let mut ro = comb(self, mr_c1, mr_c2, mr_c3, mr_c4);
        for (dst_l, dst_r, d, v) in [(ml_apf1, mr_apf1, d_apf1, v_apf1), (ml_apf2, mr_apf2, d_apf2, v_apf2)] {
            let (pl, pr) = (self.rd(at(dst_l.wrapping_sub(d))), self.rd(at(dst_r.wrapping_sub(d))));
            lo = (lo - m(v * pl)).clamp(-0x8000, 0x7FFF);
            ro = (ro - m(v * pr)).clamp(-0x8000, 0x7FFF);
            if enabled {
                self.wr(at(dst_l), lo);
                self.wr(at(dst_r), ro);
            }
            lo = m(lo * v) + pl;
            ro = m(ro * v) + pr;
        }
        self.rev_pos = at(2);
        let (vl, vr) = (self.regs[0x184 >> 1] as i16 as i32, self.regs[0x186 >> 1] as i16 as i32);
        (m(lo.clamp(-0x8000, 0x7FFF) * vl), m(ro.clamp(-0x8000, 0x7FFF) * vr))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A looping block of a square wave keyed on at 44.1 kHz comes out at full level, with the loop working.
    #[test]
    fn a_keyed_voice_plays_and_loops() {
        let mut s = Spu::new();
        s.write(0x1AA, 0xC000); // on, unmuted
        s.write(0x180, 0x3FFF);
        s.write(0x182, 0x3FFF);
        // block at 0x1000: shift 0, filter 0, loop start + end + repeat; nibbles 7,7,...,9,9 (a square wave)
        let mut blk = [0u8; 16];
        blk[1] = 0b111;
        for (j, b) in blk[2..].iter_mut().enumerate() {
            *b = if j < 7 { 0x77 } else { 0x99 };
        }
        s.ram[0x1000..0x1010].copy_from_slice(&blk);
        s.write(0x000, 0x3FFF);
        s.write(0x002, 0x3FFF);
        s.write(0x004, 0x1000); // 44.1 kHz
        s.write(0x006, 0x1000 >> 3);
        s.write(0x008, 0x000F); // fastest attack, sustain level max
        s.write(0x00A, 0x0000);
        s.write(0x188, 1);
        let out: Vec<i32> = (0..2000).map(|_| s.tick().0).collect();
        let peak = out[1000..].iter().map(|x| x.abs()).max().unwrap();
        assert!(peak > 12000, "{peak}");
        assert_eq!(s.read(0x19C) & 1, 1, "ENDX after the first pass");
        assert_eq!(s.v[0].cur, 0x1000, "looped back");
    }
}
