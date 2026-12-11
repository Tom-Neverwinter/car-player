//! The NES CPU (a 6502 without decimal mode, official and the common unofficial opcodes) and the memory map an
//! NSF sees: 2 KB RAM, 8 KB work RAM at 6000h, 4 KB-banked ROM at 8000h, the APU.

use super::apu::Apu;

#[rustfmt::skip]
const CYCLES: [u8; 256] = [
    7,6,2,8,3,3,5,5,3,2,2,2,4,4,6,6, 2,5,2,8,4,4,6,6,2,4,2,7,4,4,7,7,
    6,6,2,8,3,3,5,5,4,2,2,2,4,4,6,6, 2,5,2,8,4,4,6,6,2,4,2,7,4,4,7,7,
    6,6,2,8,3,3,5,5,3,2,2,2,3,4,6,6, 2,5,2,8,4,4,6,6,2,4,2,7,4,4,7,7,
    6,6,2,8,3,3,5,5,4,2,2,2,5,4,6,6, 2,5,2,8,4,4,6,6,2,4,2,7,4,4,7,7,
    2,6,2,6,3,3,3,3,2,2,2,2,4,4,4,4, 2,6,2,6,4,4,4,4,2,5,2,5,5,5,5,5,
    2,6,2,6,3,3,3,3,2,2,2,2,4,4,4,4, 2,5,2,5,4,4,4,4,2,4,2,4,4,4,4,4,
    2,6,2,8,3,3,5,5,2,2,2,2,4,4,6,6, 2,5,2,8,4,4,6,6,2,4,2,7,4,4,7,7,
    2,6,2,8,3,3,5,5,2,2,2,2,4,4,6,6, 2,5,2,8,4,4,6,6,2,4,2,7,4,4,7,7,
];

const C: u8 = 0x01;
const Z: u8 = 0x02;
const I: u8 = 0x04;
const D: u8 = 0x08;
const B: u8 = 0x10;
const U: u8 = 0x20;
const V: u8 = 0x40;
const N: u8 = 0x80;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Imm,
    Zp,
    ZpX,
    ZpY,
    Abs,
    AbsX,
    AbsY,
    IndX,
    IndY,
}

#[derive(Clone)]
pub struct Nes {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub s: u8,
    pub p: u8,
    pub pc: u16,
    ram: Vec<u8>,
    wram: Vec<u8>,
    /// The ROM image in 4 KB pages, and which page each 8000h+ window shows.
    prg: Vec<u8>,
    pub banks: [u8; 8],
    pub apu: Apu,
    /// A KIL opcode stopped the CPU.
    pub jammed: bool,
}

impl Nes {
    pub fn new(prg: Vec<u8>, pal: bool) -> Self {
        Nes {
            a: 0,
            x: 0,
            y: 0,
            s: 0xFD,
            p: I | U,
            pc: 0,
            ram: vec![0; 0x800],
            wram: vec![0; 0x2000],
            prg,
            banks: [0, 1, 2, 3, 4, 5, 6, 7],
            apu: Apu::new(pal),
            jammed: false,
        }
    }

    pub fn read(&mut self, a: u16) -> u8 {
        match a {
            0..=0x1FFF => self.ram[(a & 0x7FF) as usize],
            0x4015 => self.apu.read_status(),
            0x6000..=0x7FFF => self.wram[(a - 0x6000) as usize],
            0x8000.. => {
                let i = self.banks[((a - 0x8000) >> 12) as usize] as usize * 0x1000 + (a & 0xFFF) as usize;
                self.prg.get(i).copied().unwrap_or(0)
            }
            _ => 0,
        }
    }

    pub fn write(&mut self, a: u16, v: u8) {
        match a {
            0..=0x1FFF => self.ram[(a & 0x7FF) as usize] = v,
            0x4000..=0x4017 => self.apu.write(a, v),
            0x5FF8..=0x5FFF => self.banks[(a - 0x5FF8) as usize] = v,
            0x6000..=0x7FFF => self.wram[(a - 0x6000) as usize] = v,
            _ => {}
        }
    }

    /// Runs the APU for `cycles` CPU cycles, serving its DMC fetches. Returns the summed output.
    pub fn clock_apu(&mut self, cycles: u32, sum: &mut f32) {
        for _ in 0..cycles {
            self.apu.clock();
            if let Some(a) = self.apu.dmc_fetch.take() {
                let b = self.read(a);
                self.apu.dmc_byte(b);
            }
            *sum += self.apu.output();
        }
    }

    // ------------------------------------------------------------------ CPU

    fn fetch(&mut self) -> u8 {
        let v = self.read(self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }

    fn fetch16(&mut self) -> u16 {
        let lo = self.fetch() as u16;
        lo | (self.fetch() as u16) << 8
    }

    fn zp16(&mut self, a: u8) -> u16 {
        let lo = self.read(a as u16) as u16;
        lo | (self.read(a.wrapping_add(1) as u16) as u16) << 8
    }

    pub fn push(&mut self, v: u8) {
        self.write(0x100 | self.s as u16, v);
        self.s = self.s.wrapping_sub(1);
    }

    fn pop(&mut self) -> u8 {
        self.s = self.s.wrapping_add(1);
        self.read(0x100 | self.s as u16)
    }

    fn nz(&mut self, v: u8) -> u8 {
        self.p = (self.p & !(N | Z)) | (v & N) | if v == 0 { Z } else { 0 };
        v
    }

    fn flag(&mut self, f: u8, on: bool) {
        if on {
            self.p |= f;
        } else {
            self.p &= !f;
        }
    }

    /// Effective address; `extra` gets the page-crossing cycle for reads.
    fn addr(&mut self, m: Mode, extra: &mut u32) -> u16 {
        let cross = |base: u16, a: u16, e: &mut u32| {
            if base & 0xFF00 != a & 0xFF00 {
                *e = 1;
            }
            a
        };
        match m {
            Mode::Imm => {
                let a = self.pc;
                self.pc = self.pc.wrapping_add(1);
                a
            }
            Mode::Zp => self.fetch() as u16,
            Mode::ZpX => self.fetch().wrapping_add(self.x) as u16,
            Mode::ZpY => self.fetch().wrapping_add(self.y) as u16,
            Mode::Abs => self.fetch16(),
            Mode::AbsX => {
                let b = self.fetch16();
                cross(b, b.wrapping_add(self.x as u16), extra)
            }
            Mode::AbsY => {
                let b = self.fetch16();
                cross(b, b.wrapping_add(self.y as u16), extra)
            }
            Mode::IndX => {
                let z = self.fetch().wrapping_add(self.x);
                self.zp16(z)
            }
            Mode::IndY => {
                let z = self.fetch();
                let b = self.zp16(z);
                cross(b, b.wrapping_add(self.y as u16), extra)
            }
        }
    }

    fn adc(&mut self, v: u8) {
        let r = self.a as u16 + v as u16 + (self.p & C) as u16;
        let res = r as u8;
        self.flag(C, r > 0xFF);
        self.flag(V, (!(self.a ^ v) & (self.a ^ res) & 0x80) != 0);
        self.a = self.nz(res);
    }

    fn cmp(&mut self, r: u8, v: u8) {
        self.flag(C, r >= v);
        self.nz(r.wrapping_sub(v));
    }

    /// ASL/ROL/LSR/ROR (0..3) on a value.
    fn shift(&mut self, kind: u8, v: u8) -> u8 {
        let c = self.p & C;
        let (r, out) = match kind {
            0 => (v << 1, v >> 7),
            1 => ((v << 1) | c, v >> 7),
            2 => (v >> 1, v & 1),
            _ => ((v >> 1) | (c << 7), v & 1),
        };
        self.flag(C, out != 0);
        self.nz(r)
    }

    fn branch(&mut self, take: bool) -> u32 {
        let rel = self.fetch() as i8 as u16;
        if !take {
            return 0;
        }
        let to = self.pc.wrapping_add(rel);
        let extra = if to & 0xFF00 != self.pc & 0xFF00 { 2 } else { 1 };
        self.pc = to;
        extra
    }

    /// Executes one instruction; returns its cycles.
    pub fn step(&mut self) -> u32 {
        if self.jammed {
            return 2;
        }
        let op = self.fetch();
        let mut extra = 0;
        let (aaa, bbb, cc) = (op >> 5, (op >> 2) & 7, op & 3);
        let group_mode = |b: u8| [Mode::IndX, Mode::Zp, Mode::Imm, Mode::Abs, Mode::IndY, Mode::ZpX, Mode::AbsY, Mode::AbsX][b as usize];
        match cc {
            1 => {
                let m = group_mode(bbb);
                let a = self.addr(m, &mut extra);
                match aaa {
                    4 => {
                        // STA (89h is an immediate NOP); stores always take the full time
                        extra = 0;
                        if m != Mode::Imm {
                            self.write(a, self.a);
                        }
                    }
                    _ => {
                        let v = self.read(a);
                        match aaa {
                            0 => self.a = self.nz(self.a | v),
                            1 => self.a = self.nz(self.a & v),
                            2 => self.a = self.nz(self.a ^ v),
                            3 => self.adc(v),
                            5 => self.a = self.nz(v),
                            6 => self.cmp(self.a, v),
                            _ => self.adc(!v),
                        }
                    }
                }
            }
            2 => match (bbb, aaa) {
                (2, 0..=3) => self.a = self.shift(aaa, self.a),
                (2, 4) => self.a = self.nz(self.x),
                (2, 5) => self.x = self.nz(self.a),
                (2, 6) => self.x = self.nz(self.x.wrapping_sub(1)),
                (6, 4) => self.s = self.x,
                (6, 5) => self.x = self.nz(self.s),
                (2 | 6, _) => {}
                (0, 5) => {
                    let a = self.addr(Mode::Imm, &mut extra);
                    let v = self.read(a);
                    self.x = self.nz(v);
                }
                (0, _) if aaa < 4 => self.jammed = true,
                (0, _) => {
                    self.pc = self.pc.wrapping_add(1);
                }
                (4, _) => self.jammed = true,
                _ => {
                    let xy = aaa == 4 || aaa == 5;
                    let m = match bbb {
                        1 => Mode::Zp,
                        3 => Mode::Abs,
                        5 if xy => Mode::ZpY,
                        5 => Mode::ZpX,
                        _ if xy => Mode::AbsY,
                        _ => Mode::AbsX,
                    };
                    let a = self.addr(m, &mut extra);
                    match aaa {
                        4 => {
                            extra = 0;
                            // 9Eh (SHX): store X AND (high byte + 1)
                            let v = if op == 0x9E { self.x & ((a >> 8) as u8).wrapping_add(1) } else { self.x };
                            self.write(a, v);
                        }
                        5 => {
                            let v = self.read(a);
                            self.x = self.nz(v);
                        }
                        _ => {
                            extra = 0;
                            let v = self.read(a);
                            let r = match aaa {
                                6 => self.nz(v.wrapping_sub(1)),
                                7 => self.nz(v.wrapping_add(1)),
                                k => self.shift(k, v),
                            };
                            self.write(a, r);
                        }
                    }
                }
            },
            0 => match (bbb, aaa) {
                (0, 0) => {
                    self.pc = self.pc.wrapping_add(1);
                    self.push((self.pc >> 8) as u8);
                    self.push(self.pc as u8);
                    self.push(self.p | B | U);
                    self.p |= I;
                    let lo = self.read(0xFFFE) as u16;
                    self.pc = lo | (self.read(0xFFFF) as u16) << 8;
                }
                (0, 1) => {
                    let to = self.fetch16();
                    let ret = self.pc.wrapping_sub(1);
                    self.push((ret >> 8) as u8);
                    self.push(ret as u8);
                    self.pc = to;
                }
                (0, 2) => {
                    self.p = (self.pop() & !B) | U;
                    let lo = self.pop() as u16;
                    self.pc = lo | (self.pop() as u16) << 8;
                }
                (0, 3) => {
                    let lo = self.pop() as u16;
                    self.pc = (lo | (self.pop() as u16) << 8).wrapping_add(1);
                }
                (2, _) => match aaa {
                    0 => self.push(self.p | B | U),
                    1 => self.p = (self.pop() & !B) | U,
                    2 => self.push(self.a),
                    3 => {
                        let v = self.pop();
                        self.a = self.nz(v);
                    }
                    4 => self.y = self.nz(self.y.wrapping_sub(1)),
                    5 => self.y = self.nz(self.a),
                    6 => self.y = self.nz(self.y.wrapping_add(1)),
                    _ => self.x = self.nz(self.x.wrapping_add(1)),
                },
                (4, _) => {
                    let f = [N, V, C, Z][(aaa >> 1) as usize];
                    extra = self.branch((self.p & f != 0) == (aaa & 1 != 0));
                }
                (6, _) => match aaa {
                    0 => self.p &= !C,
                    1 => self.p |= C,
                    2 => self.p &= !I,
                    3 => self.p |= I,
                    4 => self.a = self.nz(self.y),
                    5 => self.p &= !V,
                    6 => self.p &= !D,
                    _ => self.p |= D,
                },
                (3, 2) => self.pc = self.fetch16(),
                (3, 3) => {
                    // JMP (ind), with the page-wrap bug
                    let ptr = self.fetch16();
                    let lo = self.read(ptr) as u16;
                    let hi = self.read((ptr & 0xFF00) | (ptr.wrapping_add(1) & 0xFF)) as u16;
                    self.pc = lo | hi << 8;
                }
                _ => {
                    let m = match bbb {
                        0 => Mode::Imm,
                        1 => Mode::Zp,
                        3 => Mode::Abs,
                        5 => Mode::ZpX,
                        _ => Mode::AbsX,
                    };
                    let a = self.addr(m, &mut extra);
                    // the rest of this group are NOPs that only read their operand
                    let real = matches!((bbb, aaa), (0, 5..=7) | (1 | 3, 1 | 4..=7) | (5 | 7, 4 | 5));
                    match if real { aaa } else { 0 } {
                        1 => {
                            let v = self.read(a);
                            self.flag(Z, self.a & v == 0);
                            self.p = (self.p & !(N | V)) | (v & (N | V));
                        }
                        4 => {
                            extra = 0;
                            let v = if op == 0x9C { self.y & ((a >> 8) as u8).wrapping_add(1) } else { self.y };
                            self.write(a, v);
                        }
                        5 => {
                            let v = self.read(a);
                            self.y = self.nz(v);
                        }
                        6 => {
                            let v = self.read(a);
                            self.cmp(self.y, v);
                        }
                        7 => {
                            let v = self.read(a);
                            self.cmp(self.x, v);
                        }
                        _ => {} // NOPs with operands
                    }
                }
            },
            _ => self.unofficial(op, aaa, bbb, &mut extra),
        }
        CYCLES[op as usize] as u32 + extra
    }

    /// The cc=3 opcodes: read-modify-write combos (SLO RLA SRE RRA DCP ISC), SAX, LAX and the immediates.
    fn unofficial(&mut self, op: u8, aaa: u8, bbb: u8, extra: &mut u32) {
        if bbb == 2 {
            let a = self.addr(Mode::Imm, extra);
            let v = self.read(a);
            match aaa {
                0 | 1 => {
                    self.a = self.nz(self.a & v);
                    self.flag(C, self.a & 0x80 != 0);
                }
                2 => {
                    self.a &= v;
                    self.a = self.shift(2, self.a);
                }
                3 => {
                    self.a &= v;
                    self.a = self.shift(3, self.a);
                    self.flag(C, self.a & 0x40 != 0);
                    self.flag(V, ((self.a >> 6) ^ (self.a >> 5)) & 1 != 0);
                }
                4 => self.a = self.nz(self.x & v),
                5 => {
                    self.a = self.nz(v);
                    self.x = self.a;
                }
                6 => {
                    let ax = self.a & self.x;
                    self.flag(C, ax >= v);
                    self.x = self.nz(ax.wrapping_sub(v));
                }
                _ => self.adc(!v),
            }
            return;
        }
        let xy = aaa == 4 || aaa == 5;
        let m = match bbb {
            0 => Mode::IndX,
            1 => Mode::Zp,
            3 => Mode::Abs,
            4 => Mode::IndY,
            5 if xy => Mode::ZpY,
            5 => Mode::ZpX,
            6 => Mode::AbsY,
            _ if xy => Mode::AbsY,
            _ => Mode::AbsX,
        };
        let a = self.addr(m, extra);
        match aaa {
            4 => {
                *extra = 0;
                if op == 0x9B {
                    self.s = self.a & self.x;
                }
                self.write(a, self.a & self.x);
            }
            5 => {
                let v = self.read(a);
                let v = if op == 0xBB { v & self.s } else { v };
                self.a = self.nz(v);
                self.x = v;
                if op == 0xBB {
                    self.s = v;
                }
            }
            _ => {
                *extra = 0;
                let v = self.read(a);
                let r = match aaa {
                    6 => v.wrapping_sub(1),
                    7 => v.wrapping_add(1),
                    k => self.shift(k, v),
                };
                self.write(a, r);
                match aaa {
                    0 => self.a = self.nz(self.a | r),
                    1 => self.a = self.nz(self.a & r),
                    2 => self.a = self.nz(self.a ^ r),
                    3 => self.adc(r),
                    6 => self.cmp(self.a, r),
                    _ => self.adc(!r),
                }
            }
        }
    }
}
