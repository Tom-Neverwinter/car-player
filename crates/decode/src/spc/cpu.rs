//! The SNES sound CPU (S-SMP: SPC700 core, 64 KB RAM, I/O ports, three timers, boot ROM), from the public
//! hardware notes (fullsnes "SNES APU SPC700 CPU" and "I/O Ports").

use super::dsp::Dsp;

/// SPC700 cycles per opcode (taken branches add 2), from fullsnes's per-opcode timings.
#[rustfmt::skip]
const CYCLES: [u8; 256] = [
    2,8,4,5,3,4,3,6,2,6,5,4,5,4,6,8,
    2,8,4,5,4,5,5,6,5,5,6,5,2,2,4,6,
    2,8,4,5,3,4,3,6,2,6,5,4,5,4,5,4,
    2,8,4,5,4,5,5,6,5,5,6,5,2,2,3,8,
    2,8,4,5,3,4,3,6,2,6,4,4,5,4,6,6,
    2,8,4,5,4,5,5,6,5,5,4,5,2,2,4,3,
    2,8,4,5,3,4,3,6,2,6,4,4,5,4,5,5,
    2,8,4,5,4,5,5,6,5,5,5,5,2,2,3,6,
    2,8,4,5,3,4,3,6,2,6,5,4,5,2,4,5,
    2,8,4,5,4,5,5,6,5,5,5,5,2,2,12,5,
    3,8,4,5,3,4,3,6,2,6,4,4,5,2,4,4,
    2,8,4,5,4,5,5,6,5,5,5,5,2,2,3,4,
    3,8,4,5,4,5,4,7,2,5,6,4,5,2,4,9,
    2,8,4,5,5,6,6,7,4,5,5,5,2,2,6,3,
    2,8,4,5,3,4,3,6,2,4,5,3,4,3,4,3,
    2,8,4,5,4,5,5,6,3,4,5,4,2,2,4,3,
];

/// The 64-byte boot ROM at FFC0h (fullsnes "Boot ROM Disassembly").
#[rustfmt::skip]
pub const IPL: [u8; 64] = [
    0xCD, 0xEF, 0xBD, 0xE8, 0x00, 0xC6, 0x1D, 0xD0, 0xFC, 0x8F, 0xAA, 0xF4, 0x8F, 0xBB, 0xF5, 0x78,
    0xCC, 0xF4, 0xD0, 0xFB, 0x2F, 0x19, 0xEB, 0xF4, 0xD0, 0xFC, 0x7E, 0xF4, 0xD0, 0x0B, 0xE4, 0xF5,
    0xCB, 0xF4, 0xD7, 0x00, 0xFC, 0xD0, 0xF3, 0xAB, 0x01, 0x10, 0xEF, 0x7E, 0xF4, 0x10, 0xEB, 0xBA,
    0xF6, 0xDA, 0x00, 0xBA, 0xF4, 0xC4, 0xF4, 0xDD, 0x5D, 0xD0, 0xDB, 0x1F, 0x00, 0x00, 0xC0, 0xFF,
];

const N: u8 = 0x80;
const V: u8 = 0x40;
const P: u8 = 0x20;
const B: u8 = 0x10;
const H: u8 = 0x08;
const I: u8 = 0x04;
const Z: u8 = 0x02;
const C: u8 = 0x01;

#[derive(Clone, Copy, Default)]
struct Timer {
    div: u8,
    stage: u8,
    out: u8,
}

#[derive(Clone)]
pub struct Smp {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub psw: u8,
    pub pc: u16,
    pub ram: Vec<u8>,
    pub dsp: Dsp,
    pub dsp_addr: u8,
    pub control: u8,
    /// What the main CPU last wrote to ports F4h..F7h.
    pub input: [u8; 4],
    timers: [Timer; 3],
    /// CPU cycles toward the next 8 kHz / 64 kHz timer tick.
    tick: u32,
    pub halted: bool,
    /// Cycles left over from the last sample (an opcode may overrun its 32-cycle slot).
    debt: i32,
}

impl Smp {
    pub fn new() -> Self {
        Smp {
            a: 0,
            x: 0,
            y: 0,
            sp: 0xEF,
            psw: 0x02,
            pc: 0xFFC0,
            ram: vec![0; 0x1_0000],
            dsp: Dsp::new(),
            dsp_addr: 0,
            control: 0x80,
            input: [0; 4],
            timers: [Timer::default(); 3],
            tick: 0,
            halted: false,
            debt: 0,
        }
    }

    /// Restores the ports and timers from a snapshot whose RAM is already in place.
    pub fn load_io(&mut self) {
        let r = |a: usize| self.ram[a];
        self.dsp_addr = r(0xF2);
        self.input = [r(0xF4), r(0xF5), r(0xF6), r(0xF7)];
        self.control = r(0xF1);
        for t in 0..3 {
            self.timers[t] = Timer { div: r(0xFA + t), stage: 0, out: r(0xFD + t) & 0xF };
        }
    }

    // ------------------------------------------------------------------ memory

    pub fn read(&mut self, a: u16) -> u8 {
        match a {
            0xF0..=0xFF => self.io_read(a),
            0xFFC0.. if self.control & 0x80 != 0 => IPL[(a - 0xFFC0) as usize],
            _ => self.ram[a as usize],
        }
    }

    pub fn write(&mut self, a: u16, v: u8) {
        if (0xF0..=0xFF).contains(&a) {
            self.io_write(a, v);
        }
        self.ram[a as usize] = v;
    }

    fn io_read(&mut self, a: u16) -> u8 {
        match a {
            0xF2 => self.dsp_addr,
            0xF3 => self.dsp.read(self.dsp_addr & 0x7F),
            0xF4..=0xF7 => self.input[(a - 0xF4) as usize],
            0xF8 | 0xF9 => self.ram[a as usize],
            0xFD..=0xFF => std::mem::take(&mut self.timers[(a - 0xFD) as usize].out),
            _ => 0,
        }
    }

    fn io_write(&mut self, a: u16, v: u8) {
        match a {
            0xF1 => {
                for t in 0..3 {
                    if v & (1 << t) != 0 && self.control & (1 << t) == 0 {
                        self.timers[t].stage = 0;
                        self.timers[t].out = 0;
                    }
                }
                if v & 0x10 != 0 {
                    self.input[0] = 0;
                    self.input[1] = 0;
                }
                if v & 0x20 != 0 {
                    self.input[2] = 0;
                    self.input[3] = 0;
                }
                self.control = v;
            }
            0xF2 => self.dsp_addr = v,
            0xF3 => {
                if self.dsp_addr < 0x80 {
                    self.dsp.write(self.dsp_addr, v);
                }
            }
            0xFA..=0xFC => self.timers[(a - 0xFA) as usize].div = v,
            _ => {}
        }
    }

    fn timers_run(&mut self, cycles: u32) {
        // timer 2 ticks every 16 cycles (64 kHz), timers 0/1 every 128 (8 kHz)
        for _ in 0..cycles {
            self.tick += 1;
            if !self.tick.is_multiple_of(16) {
                continue;
            }
            let slow = self.tick.is_multiple_of(128);
            for t in 0..3 {
                if (t == 2 || slow) && self.control & (1 << t) != 0 {
                    let tm = &mut self.timers[t];
                    tm.stage = tm.stage.wrapping_add(1);
                    if tm.stage == tm.div {
                        tm.stage = 0;
                        tm.out = (tm.out + 1) & 0xF;
                    }
                }
            }
        }
        self.tick %= 128;
    }

    /// One 32 kHz stereo sample: 32 CPU cycles, then the DSP.
    pub fn sample(&mut self) -> (i32, i32) {
        let mut ran = 0i32;
        let budget = 32 - self.debt;
        while ran < budget {
            let c = if self.halted { budget - ran } else { self.step() as i32 };
            ran += c;
        }
        self.debt = ran - budget;
        self.timers_run(32);
        let (dsp, ram) = (&mut self.dsp, &mut self.ram);
        dsp.sample(ram)
    }

    // ------------------------------------------------------------------ CPU helpers

    fn fetch(&mut self) -> u8 {
        let v = self.read(self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }

    fn fetch16(&mut self) -> u16 {
        let lo = self.fetch() as u16;
        lo | (self.fetch() as u16) << 8
    }

    fn dp(&self, a: u8) -> u16 {
        (if self.psw & P != 0 { 0x100 } else { 0 }) | a as u16
    }

    fn dp_word(&mut self, a: u8) -> u16 {
        let lo = self.read(self.dp(a)) as u16;
        lo | (self.read(self.dp(a.wrapping_add(1))) as u16) << 8
    }

    fn set_dp_word(&mut self, a: u8, v: u16) {
        let (lo, hi) = (self.dp(a), self.dp(a.wrapping_add(1)));
        self.write(lo, v as u8);
        self.write(hi, (v >> 8) as u8);
    }

    fn nz(&mut self, v: u8) {
        self.psw = (self.psw & !(N | Z)) | (v & N) | if v == 0 { Z } else { 0 };
    }

    fn nz16(&mut self, v: u16) {
        self.psw = (self.psw & !(N | Z)) | ((v >> 8) as u8 & N) | if v == 0 { Z } else { 0 };
    }

    fn flag(&mut self, f: u8, on: bool) {
        if on {
            self.psw |= f;
        } else {
            self.psw &= !f;
        }
    }

    fn push(&mut self, v: u8) {
        self.write(0x100 | self.sp as u16, v);
        self.sp = self.sp.wrapping_sub(1);
    }

    fn pop(&mut self) -> u8 {
        self.sp = self.sp.wrapping_add(1);
        self.read(0x100 | self.sp as u16)
    }

    fn call(&mut self, to: u16) {
        self.push((self.pc >> 8) as u8);
        self.push(self.pc as u8);
        self.pc = to;
    }

    fn ya(&self) -> u16 {
        (self.y as u16) << 8 | self.a as u16
    }

    fn set_ya(&mut self, v: u16) {
        self.a = v as u8;
        self.y = (v >> 8) as u8;
    }

    fn adc(&mut self, a: u8, b: u8) -> u8 {
        let r = a as u16 + b as u16 + (self.psw & C) as u16;
        let v = r as u8;
        self.flag(C, r > 0xFF);
        self.flag(H, (a ^ b ^ v) & 0x10 != 0);
        self.flag(V, !(a ^ b) & (a ^ v) & 0x80 != 0);
        self.nz(v);
        v
    }

    fn cmp(&mut self, a: u8, b: u8) {
        self.flag(C, a >= b);
        self.nz(a.wrapping_sub(b));
    }

    /// The six ALU operations (OR AND EOR CMP ADC SBC by opcode row); None for CMP (nothing written).
    fn alu(&mut self, row: u8, a: u8, b: u8) -> Option<u8> {
        let v = match row {
            0 => a | b,
            1 => a & b,
            2 => a ^ b,
            3 => {
                self.cmp(a, b);
                return None;
            }
            4 => return Some(self.adc(a, b)),
            _ => return Some(self.adc(a, !b)),
        };
        self.nz(v);
        Some(v)
    }

    /// ASL ROL LSR ROR DEC INC by opcode row.
    fn shift(&mut self, row: u8, v: u8) -> u8 {
        let c = self.psw & C;
        let r = match row {
            0 | 1 => {
                self.flag(C, v & 0x80 != 0);
                (v << 1) | if row == 1 { c } else { 0 }
            }
            2 | 3 => {
                self.flag(C, v & 1 != 0);
                (v >> 1) | if row == 3 { c << 7 } else { 0 }
            }
            4 => v.wrapping_sub(1),
            _ => v.wrapping_add(1),
        };
        self.nz(r);
        r
    }

    fn branch(&mut self, take: bool) -> u32 {
        let rel = self.fetch() as i8;
        if take {
            self.pc = self.pc.wrapping_add(rel as u16);
            2
        } else {
            0
        }
    }

    /// Address of a 13-bit "aaa.b" operand, and the bit number.
    fn bit_addr(&mut self) -> (u16, u8) {
        let w = self.fetch16();
        (w & 0x1FFF, (w >> 13) as u8)
    }

    /// Executes one opcode; returns the cycles it took.
    pub fn step(&mut self) -> u32 {
        let op = self.fetch();
        let mut extra = 0;
        let row = op >> 5;
        match op {
            // ---- ALU group: OR/AND/EOR/CMP/ADC/SBC on rows 00..A0
            _ if op < 0xC0 && matches!(op & 0x1F, 0x04..=0x09 | 0x14..=0x19) => {
                let lo = op & 0x1F;
                match lo {
                    0x09 => {
                        let src = self.fetch();
                        let s = self.read(self.dp(src));
                        let dst = self.fetch();
                        let d = self.read(self.dp(dst));
                        if let Some(v) = self.alu(row, d, s) {
                            self.write(self.dp(dst), v);
                        }
                    }
                    0x18 => {
                        let s = self.fetch();
                        let dst = self.fetch();
                        let d = self.read(self.dp(dst));
                        if let Some(v) = self.alu(row, d, s) {
                            self.write(self.dp(dst), v);
                        }
                    }
                    0x19 => {
                        let s = self.read(self.dp(self.y));
                        let d = self.read(self.dp(self.x));
                        if let Some(v) = self.alu(row, d, s) {
                            self.write(self.dp(self.x), v);
                        }
                    }
                    _ => {
                        let addr = self.operand(lo);
                        let b = match addr {
                            Some(a) => self.read(a),
                            None => self.fetch(), // #imm
                        };
                        if let Some(v) = self.alu(row, self.a, b) {
                            self.a = v;
                        }
                    }
                }
            }
            // ---- shifts / inc / dec on rows 00..A0
            _ if op < 0xC0 && matches!(op & 0x1F, 0x0B | 0x0C | 0x1B) => {
                let a = match op & 0x1F {
                    0x0B => {
                        let d = self.fetch();
                        self.dp(d)
                    }
                    0x0C => self.fetch16(),
                    _ => {
                        let d = self.fetch().wrapping_add(self.x);
                        self.dp(d)
                    }
                };
                let v = self.read(a);
                let r = self.shift(row, v);
                self.write(a, r);
            }
            _ if op < 0xC0 && op & 0x1F == 0x1C => self.a = self.shift(row, self.a),
            0x1D => self.x = self.shift(4, self.x),
            0x3D => self.x = self.shift(5, self.x),
            0xDC => self.y = self.shift(4, self.y),
            0xFC => self.y = self.shift(5, self.y),
            // ---- TCALL, SET1/CLR1, BBS/BBC
            _ if op & 0x0F == 0x01 => {
                let n = (op >> 4) as u16;
                let lo = self.read(0xFFDE - n * 2) as u16;
                let to = lo | (self.read(0xFFDF - n * 2) as u16) << 8;
                self.call(to);
            }
            _ if op & 0x0F == 0x02 => {
                let d = self.fetch();
                let a = self.dp(d);
                let v = self.read(a);
                let bit = 1 << (op >> 5);
                self.write(a, if op & 0x10 == 0 { v | bit } else { v & !bit });
            }
            _ if op & 0x0F == 0x03 => {
                let d = self.fetch();
                let v = self.read(self.dp(d));
                let set = v & (1 << (op >> 5)) != 0;
                extra = self.branch(set == (op & 0x10 == 0));
            }
            // ---- branches
            0x10 => extra = self.branch(self.psw & N == 0),
            0x30 => extra = self.branch(self.psw & N != 0),
            0x50 => extra = self.branch(self.psw & V == 0),
            0x70 => extra = self.branch(self.psw & V != 0),
            0x90 => extra = self.branch(self.psw & C == 0),
            0xB0 => extra = self.branch(self.psw & C != 0),
            0xD0 => extra = self.branch(self.psw & Z == 0),
            0xF0 => extra = self.branch(self.psw & Z != 0),
            0x2F => {
                self.branch(true);
            }
            0x2E | 0xDE => {
                let d = self.fetch();
                let d = if op == 0xDE { d.wrapping_add(self.x) } else { d };
                let v = self.read(self.dp(d));
                extra = self.branch(self.a != v);
            }
            0x6E => {
                let d = self.fetch();
                let a = self.dp(d);
                let v = self.read(a).wrapping_sub(1);
                self.write(a, v);
                extra = self.branch(v != 0);
            }
            0xFE => {
                self.y = self.y.wrapping_sub(1);
                extra = self.branch(self.y != 0);
            }
            // ---- jumps and calls
            0x5F => self.pc = self.fetch16(),
            0x1F => {
                let a = self.fetch16().wrapping_add(self.x as u16);
                let lo = self.read(a) as u16;
                self.pc = lo | (self.read(a.wrapping_add(1)) as u16) << 8;
            }
            0x3F => {
                let to = self.fetch16();
                self.call(to);
            }
            0x4F => {
                let to = 0xFF00 | self.fetch() as u16;
                self.call(to);
            }
            0x6F => {
                let lo = self.pop() as u16;
                self.pc = lo | (self.pop() as u16) << 8;
            }
            0x7F => {
                self.psw = self.pop();
                let lo = self.pop() as u16;
                self.pc = lo | (self.pop() as u16) << 8;
            }
            0x0F => {
                self.push((self.pc >> 8) as u8);
                self.push(self.pc as u8);
                self.push(self.psw);
                self.psw = (self.psw | B) & !I;
                let lo = self.read(0xFFDE) as u16;
                self.pc = lo | (self.read(0xFFDF) as u16) << 8;
            }
            0xEF | 0xFF => self.halted = true,
            // ---- flags
            0x00 => {}
            0x20 => self.psw &= !P,
            0x40 => self.psw |= P,
            0x60 => self.psw &= !C,
            0x80 => self.psw |= C,
            0xA0 => self.psw |= I,
            0xC0 => self.psw &= !I,
            0xE0 => self.psw &= !(V | H),
            0xED => self.psw ^= C,
            // ---- loads and stores
            0xC4..=0xC7 | 0xD4..=0xD7 => {
                let a = self.operand(op & 0x1F).unwrap();
                self.write(a, self.a);
            }
            0xE4..=0xE7 | 0xF4..=0xF7 => {
                let a = self.operand(op & 0x1F).unwrap();
                self.a = self.read(a);
                self.nz(self.a);
            }
            0xE8 => {
                self.a = self.fetch();
                self.nz(self.a);
            }
            0xCD => {
                self.x = self.fetch();
                self.nz(self.x);
            }
            0x8D => {
                self.y = self.fetch();
                self.nz(self.y);
            }
            0x7D => {
                self.a = self.x;
                self.nz(self.a);
            }
            0x5D => {
                self.x = self.a;
                self.nz(self.x);
            }
            0xDD => {
                self.a = self.y;
                self.nz(self.a);
            }
            0xFD => {
                self.y = self.a;
                self.nz(self.y);
            }
            0x9D => {
                self.x = self.sp;
                self.nz(self.x);
            }
            0xBD => self.sp = self.x,
            0xBF => {
                self.a = self.read(self.dp(self.x));
                self.x = self.x.wrapping_add(1);
                self.nz(self.a);
            }
            0xAF => {
                self.write(self.dp(self.x), self.a);
                self.x = self.x.wrapping_add(1);
            }
            0xF8 | 0xF9 | 0xE9 => {
                let a = match op {
                    0xF8 => {
                        let d = self.fetch();
                        self.dp(d)
                    }
                    0xF9 => {
                        let d = self.fetch().wrapping_add(self.y);
                        self.dp(d)
                    }
                    _ => self.fetch16(),
                };
                self.x = self.read(a);
                self.nz(self.x);
            }
            0xEB | 0xFB | 0xEC => {
                let a = match op {
                    0xEB => {
                        let d = self.fetch();
                        self.dp(d)
                    }
                    0xFB => {
                        let d = self.fetch().wrapping_add(self.x);
                        self.dp(d)
                    }
                    _ => self.fetch16(),
                };
                self.y = self.read(a);
                self.nz(self.y);
            }
            0xD8 | 0xD9 | 0xC9 => {
                let a = match op {
                    0xD8 => {
                        let d = self.fetch();
                        self.dp(d)
                    }
                    0xD9 => {
                        let d = self.fetch().wrapping_add(self.y);
                        self.dp(d)
                    }
                    _ => self.fetch16(),
                };
                self.write(a, self.x);
            }
            0xCB | 0xDB | 0xCC => {
                let a = match op {
                    0xCB => {
                        let d = self.fetch();
                        self.dp(d)
                    }
                    0xDB => {
                        let d = self.fetch().wrapping_add(self.x);
                        self.dp(d)
                    }
                    _ => self.fetch16(),
                };
                self.write(a, self.y);
            }
            0x8F => {
                let v = self.fetch();
                let d = self.fetch();
                self.write(self.dp(d), v);
            }
            0xFA => {
                let s = self.fetch();
                let v = self.read(self.dp(s));
                let d = self.fetch();
                self.write(self.dp(d), v);
            }
            0xBA => {
                let d = self.fetch();
                let w = self.dp_word(d);
                self.set_ya(w);
                self.nz16(w);
            }
            0xDA => {
                let d = self.fetch();
                self.set_dp_word(d, self.ya());
            }
            // ---- stack
            0x2D => self.push(self.a),
            0x4D => self.push(self.x),
            0x6D => self.push(self.y),
            0x0D => self.push(self.psw),
            0xAE => self.a = self.pop(),
            0xCE => self.x = self.pop(),
            0xEE => self.y = self.pop(),
            0x8E => self.psw = self.pop(),
            // ---- compares with X and Y
            0xC8 | 0x3E | 0x1E | 0xAD | 0x7E | 0x5E => {
                let b = match op {
                    0xC8 | 0xAD => self.fetch(),
                    0x3E | 0x7E => {
                        let d = self.fetch();
                        self.read(self.dp(d))
                    }
                    _ => {
                        let a = self.fetch16();
                        self.read(a)
                    }
                };
                let r = if matches!(op, 0xC8 | 0x3E | 0x1E) { self.x } else { self.y };
                self.cmp(r, b);
            }
            // ---- 16-bit
            0x7A | 0x9A => {
                let d = self.fetch();
                let w = self.dp_word(d);
                let ya = self.ya();
                let w = if op == 0x9A { !w } else { w };
                let r = ya as u32 + w as u32 + (op == 0x9A) as u32;
                let v = r as u16;
                self.flag(C, r > 0xFFFF);
                self.flag(H, (ya ^ w ^ v) & 0x1000 != 0);
                self.flag(V, !(ya ^ w) & (ya ^ v) & 0x8000 != 0);
                self.set_ya(v);
                self.nz16(v);
            }
            0x5A => {
                let d = self.fetch();
                let w = self.dp_word(d);
                let ya = self.ya();
                self.flag(C, ya >= w);
                self.nz16(ya.wrapping_sub(w));
            }
            0x3A | 0x1A => {
                let d = self.fetch();
                let w = self.dp_word(d);
                let w = if op == 0x3A { w.wrapping_add(1) } else { w.wrapping_sub(1) };
                self.set_dp_word(d, w);
                self.nz16(w);
            }
            0xCF => {
                let r = self.y as u16 * self.a as u16;
                self.set_ya(r);
                self.nz(self.y);
            }
            0x9E => {
                let ya = self.ya() as u32;
                let (x, y) = (self.x as u32, self.y as u32);
                self.flag(H, (y & 15) >= (x & 15));
                self.flag(V, y >= x);
                let (a, y) = if y < (x << 1) {
                    let a = ya / x.max(1);
                    (a, ya.wrapping_sub(a * x))
                } else {
                    let rest = ya - (x << 9);
                    (255 - rest / (256 - x), x + rest % (256 - x))
                };
                self.a = a as u8;
                self.y = y as u8;
                self.nz(self.a);
            }
            // ---- bit operations on aaa.b
            0x0A | 0x2A | 0x4A | 0x6A | 0x8A | 0xAA => {
                let (a, b) = self.bit_addr();
                let bit = (self.read(a) >> b) & 1 != 0;
                let c = self.psw & C != 0;
                let r = match op {
                    0x0A => c | bit,
                    0x2A => c | !bit,
                    0x4A => c & bit,
                    0x6A => c & !bit,
                    0x8A => c ^ bit,
                    _ => bit,
                };
                self.flag(C, r);
            }
            0xCA | 0xEA => {
                let (a, b) = self.bit_addr();
                let v = self.read(a);
                let r = if op == 0xEA {
                    v ^ (1 << b)
                } else if self.psw & C != 0 {
                    v | (1 << b)
                } else {
                    v & !(1 << b)
                };
                self.write(a, r);
            }
            0x0E | 0x4E => {
                let a = self.fetch16();
                let v = self.read(a);
                self.nz(self.a.wrapping_sub(v));
                self.write(a, if op == 0x0E { v | self.a } else { v & !self.a });
            }
            // ---- misc
            0x9F => {
                self.a = self.a.rotate_left(4);
                self.nz(self.a);
            }
            0xDF => {
                if self.psw & C != 0 || self.a > 0x99 {
                    self.a = self.a.wrapping_add(0x60);
                    self.psw |= C;
                }
                if self.psw & H != 0 || self.a & 0xF > 9 {
                    self.a = self.a.wrapping_add(6);
                }
                self.nz(self.a);
            }
            0xBE => {
                if self.psw & C == 0 || self.a > 0x99 {
                    self.a = self.a.wrapping_sub(0x60);
                    self.psw &= !C;
                }
                if self.psw & H == 0 || self.a & 0xF > 9 {
                    self.a = self.a.wrapping_sub(6);
                }
                self.nz(self.a);
            }
            _ => unreachable!("opcode {op:02X} has no case"),
        }
        CYCLES[op as usize] as u32 + extra
    }

    /// Effective address for the low-five-bit operand forms shared by the ALU and MOV A rows (None: #imm).
    fn operand(&mut self, lo: u8) -> Option<u16> {
        Some(match lo {
            0x04 => {
                let d = self.fetch();
                self.dp(d)
            }
            0x05 => self.fetch16(),
            0x06 => self.dp(self.x),
            0x07 => {
                let d = self.fetch().wrapping_add(self.x);
                self.dp_word(d)
            }
            0x08 => return None,
            0x14 => {
                let d = self.fetch().wrapping_add(self.x);
                self.dp(d)
            }
            0x15 => self.fetch16().wrapping_add(self.x as u16),
            0x16 => self.fetch16().wrapping_add(self.y as u16),
            _ => {
                let d = self.fetch();
                self.dp_word(d).wrapping_add(self.y as u16)
            }
        })
    }
}
