//! The Game Boy CPU (Sharp LR35902, with the CB-prefixed bit operations) and the memory map a GBS sees: banked
//! ROM, work RAM, high RAM, the sound registers, and the timer registers it reads its play rate from.

use super::apu::Apu;

/// Machine cycles per unprefixed opcode (conditional branches: the not-taken time; taken adds below).
#[rustfmt::skip]
const CYCLES: [u8; 256] = [
    1,3,2,2,1,1,2,1,5,2,2,2,1,1,2,1, 1,3,2,2,1,1,2,1,3,2,2,2,1,1,2,1,
    2,3,2,2,1,1,2,1,2,2,2,2,1,1,2,1, 2,3,2,2,3,3,3,1,2,2,2,2,1,1,2,1,
    1,1,1,1,1,1,2,1,1,1,1,1,1,1,2,1, 1,1,1,1,1,1,2,1,1,1,1,1,1,1,2,1,
    1,1,1,1,1,1,2,1,1,1,1,1,1,1,2,1, 2,2,2,2,2,2,1,2,1,1,1,1,1,1,2,1,
    1,1,1,1,1,1,2,1,1,1,1,1,1,1,2,1, 1,1,1,1,1,1,2,1,1,1,1,1,1,1,2,1,
    1,1,1,1,1,1,2,1,1,1,1,1,1,1,2,1, 1,1,1,1,1,1,2,1,1,1,1,1,1,1,2,1,
    2,3,3,4,3,4,2,4,2,4,3,1,3,6,2,4, 2,3,3,1,3,4,2,4,2,4,3,1,3,1,2,4,
    3,3,2,1,1,4,2,4,4,1,4,1,1,1,2,4, 3,3,2,1,1,4,2,4,3,2,4,1,1,1,2,4,
];

const ZF: u8 = 0x80;
const NF: u8 = 0x40;
const HF: u8 = 0x20;
const CF: u8 = 0x10;

#[derive(Clone)]
pub struct Gb {
    /// B C D E H L F A
    pub r: [u8; 8],
    pub sp: u16,
    pub pc: u16,
    rom: Vec<u8>,
    bank: usize,
    ram: Vec<u8>,
    pub apu: Apu,
    /// Where RST vectors land (GBS rips relocate them to the load address).
    pub rst_base: u16,
    pub halted: bool,
}

const B: usize = 0;
const C: usize = 1;
const H: usize = 4;
const F: usize = 6;
const A: usize = 7;

impl Gb {
    pub fn new(rom: Vec<u8>) -> Self {
        Gb { r: [0; 8], sp: 0xFFFE, pc: 0, rom, bank: 1, ram: vec![0; 0x8000], apu: Apu::new(), rst_base: 0, halted: false }
    }

    pub fn read(&self, a: u16) -> u8 {
        match a {
            0..=0x3FFF => self.rom.get(a as usize).copied().unwrap_or(0xFF),
            0x4000..=0x7FFF => self.rom.get(self.bank * 0x4000 + (a as usize - 0x4000)).copied().unwrap_or(0xFF),
            0xFF10..=0xFF3F => self.apu.read(a),
            0x8000..=0xFDFF => self.ram[(if a >= 0xE000 { a - 0x2000 } else { a } - 0x8000) as usize & 0x7FFF],
            _ => self.ram[(a as usize - 0x8000) & 0x7FFF],
        }
    }

    pub fn write(&mut self, a: u16, v: u8) {
        match a {
            0x2000..=0x3FFF => self.bank = (v as usize).max(1),
            0..=0x7FFF => {}
            0xFF10..=0xFF3F => self.apu.write(a, v),
            0x8000..=0xFDFF => self.ram[(if a >= 0xE000 { a - 0x2000 } else { a } - 0x8000) as usize & 0x7FFF] = v,
            _ => self.ram[(a as usize - 0x8000) & 0x7FFF] = v,
        }
    }

    fn fetch(&mut self) -> u8 {
        let v = self.read(self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }

    fn fetch16(&mut self) -> u16 {
        let lo = self.fetch() as u16;
        lo | (self.fetch() as u16) << 8
    }

    pub fn push(&mut self, v: u16) {
        self.sp = self.sp.wrapping_sub(2);
        self.write(self.sp, v as u8);
        self.write(self.sp.wrapping_add(1), (v >> 8) as u8);
    }

    fn pop(&mut self) -> u16 {
        let v = self.read(self.sp) as u16 | (self.read(self.sp.wrapping_add(1)) as u16) << 8;
        self.sp = self.sp.wrapping_add(2);
        v
    }

    fn pair(&self, hi: usize) -> u16 {
        (self.r[hi] as u16) << 8 | self.r[hi + 1] as u16
    }

    fn set_pair(&mut self, hi: usize, v: u16) {
        self.r[hi] = (v >> 8) as u8;
        self.r[hi + 1] = v as u8;
    }

    fn hl(&self) -> u16 {
        self.pair(H)
    }

    /// rp table: BC DE HL SP.
    fn rp(&self, p: u8) -> u16 {
        match p {
            0 => self.pair(B),
            1 => self.pair(2),
            2 => self.hl(),
            _ => self.sp,
        }
    }

    fn set_rp(&mut self, p: u8, v: u16) {
        match p {
            0 => self.set_pair(B, v),
            1 => self.set_pair(2, v),
            2 => self.set_pair(H, v),
            _ => self.sp = v,
        }
    }

    /// r table: B C D E H L (HL) A.
    fn get(&self, i: u8) -> u8 {
        match i {
            6 => self.read(self.hl()),
            7 => self.r[A],
            i => self.r[i as usize],
        }
    }

    fn put(&mut self, i: u8, v: u8) {
        match i {
            6 => self.write(self.hl(), v),
            7 => self.r[A] = v,
            i => self.r[i as usize] = v,
        }
    }

    fn flags(&mut self, z: bool, n: bool, h: bool, c: bool) {
        self.r[F] = (z as u8) << 7 | (n as u8) << 6 | (h as u8) << 5 | (c as u8) << 4;
    }

    fn cond(&self, y: u8) -> bool {
        let f = self.r[F];
        match y & 3 {
            0 => f & ZF == 0,
            1 => f & ZF != 0,
            2 => f & CF == 0,
            _ => f & CF != 0,
        }
    }

    fn alu(&mut self, op: u8, v: u8) {
        let a = self.r[A];
        let c = (self.r[F] & CF != 0) as u8;
        match op {
            0 | 1 => {
                let c = if op == 1 { c } else { 0 };
                let r = a as u16 + v as u16 + c as u16;
                self.flags(r as u8 == 0, false, (a & 15) + (v & 15) + c > 15, r > 0xFF);
                self.r[A] = r as u8;
            }
            2 | 3 | 7 => {
                let c = if op == 3 { c } else { 0 };
                let r = a as i16 - v as i16 - c as i16;
                self.flags(r as u8 == 0, true, ((a & 15) as i16) - ((v & 15) as i16) - (c as i16) < 0, r < 0);
                if op != 7 {
                    self.r[A] = r as u8;
                }
            }
            4 => {
                self.r[A] = a & v;
                self.flags(self.r[A] == 0, false, true, false);
            }
            5 => {
                self.r[A] = a ^ v;
                self.flags(self.r[A] == 0, false, false, false);
            }
            _ => {
                self.r[A] = a | v;
                self.flags(self.r[A] == 0, false, false, false);
            }
        }
    }

    fn add_sp(&mut self) -> u16 {
        let d = self.fetch() as i8 as i16 as u16;
        let sp = self.sp;
        self.flags(false, false, (sp & 0xF) + (d & 0xF) > 0xF, (sp & 0xFF) + (d & 0xFF) > 0xFF);
        sp.wrapping_add(d)
    }

    /// Executes one instruction; returns T-cycles.
    pub fn step(&mut self) -> u32 {
        if self.halted {
            return 4;
        }
        let op = self.fetch();
        let (x, y, z) = (op >> 6, (op >> 3) & 7, op & 7);
        let (p, q) = (y >> 1, y & 1);
        let mut extra = 0u32;
        match x {
            1 if op == 0x76 => self.halted = true,
            1 => {
                let v = self.get(z);
                self.put(y, v);
            }
            2 => {
                let v = self.get(z);
                self.alu(y, v);
            }
            0 => match z {
                0 => match y {
                    0 => {}
                    1 => {
                        let a = self.fetch16();
                        self.write(a, self.sp as u8);
                        self.write(a.wrapping_add(1), (self.sp >> 8) as u8);
                    }
                    2 => {
                        self.fetch();
                    }
                    _ => {
                        let d = self.fetch() as i8 as u16;
                        if y == 3 || self.cond(y - 4) {
                            self.pc = self.pc.wrapping_add(d);
                            extra = if y == 3 { 0 } else { 1 };
                        }
                    }
                },
                1 if q == 0 => {
                    let v = self.fetch16();
                    self.set_rp(p, v);
                }
                1 => {
                    let (hl, v) = (self.hl(), self.rp(p));
                    let r = hl as u32 + v as u32;
                    let zf = self.r[F] & ZF;
                    self.r[F] = zf | if (hl & 0xFFF) + (v & 0xFFF) > 0xFFF { HF } else { 0 } | if r > 0xFFFF { CF } else { 0 };
                    self.set_pair(H, r as u16);
                }
                2 => {
                    let addr = match p {
                        0 => self.pair(B),
                        1 => self.pair(2),
                        _ => self.hl(),
                    };
                    if q == 0 {
                        self.write(addr, self.r[A]);
                    } else {
                        self.r[A] = self.read(addr);
                    }
                    match p {
                        2 => self.set_pair(H, addr.wrapping_add(1)),
                        3 => self.set_pair(H, addr.wrapping_sub(1)),
                        _ => {}
                    }
                }
                3 => {
                    let v = self.rp(p);
                    self.set_rp(p, if q == 0 { v.wrapping_add(1) } else { v.wrapping_sub(1) });
                }
                4 | 5 => {
                    let v = self.get(y);
                    let r = if z == 4 { v.wrapping_add(1) } else { v.wrapping_sub(1) };
                    let h = if z == 4 { v & 15 == 15 } else { v & 15 == 0 };
                    let c = self.r[F] & CF != 0;
                    self.flags(r == 0, z == 5, h, c);
                    self.put(y, r);
                }
                6 => {
                    let v = self.fetch();
                    self.put(y, v);
                }
                _ => {
                    let a = self.r[A];
                    let c = self.r[F] & CF != 0;
                    match y {
                        0..=3 => {
                            let r = match y {
                                0 => a.rotate_left(1),
                                1 => a.rotate_right(1),
                                2 => (a << 1) | c as u8,
                                _ => (a >> 1) | (c as u8) << 7,
                            };
                            let out = if y & 1 == 0 { a & 0x80 != 0 } else { a & 1 != 0 };
                            self.flags(false, false, false, out);
                            self.r[A] = r;
                        }
                        4 => {
                            let f = self.r[F];
                            let mut adj = 0u8;
                            let mut carry = false;
                            if f & HF != 0 || (f & NF == 0 && a & 15 > 9) {
                                adj |= 6;
                            }
                            if f & CF != 0 || (f & NF == 0 && a > 0x99) {
                                adj |= 0x60;
                                carry = true;
                            }
                            let r = if f & NF != 0 { a.wrapping_sub(adj) } else { a.wrapping_add(adj) };
                            self.r[A] = r;
                            self.r[F] = if r == 0 { ZF } else { 0 } | (f & NF) | if carry { CF } else { 0 };
                        }
                        5 => {
                            self.r[A] = !a;
                            self.r[F] |= NF | HF;
                        }
                        6 => self.r[F] = (self.r[F] & ZF) | CF,
                        _ => self.r[F] = (self.r[F] & ZF) | if c { 0 } else { CF },
                    }
                }
            },
            _ => match z {
                0 => match y {
                    0..=3 => {
                        if self.cond(y) {
                            self.pc = self.pop();
                            extra = 3;
                        }
                    }
                    4 => {
                        let a = 0xFF00 | self.fetch() as u16;
                        self.write(a, self.r[A]);
                    }
                    5 => self.sp = self.add_sp(),
                    6 => {
                        let a = 0xFF00 | self.fetch() as u16;
                        self.r[A] = self.read(a);
                    }
                    _ => {
                        let v = self.add_sp();
                        self.set_pair(H, v);
                    }
                },
                1 if q == 0 => {
                    let v = self.pop();
                    match p {
                        0 => self.set_pair(B, v),
                        1 => self.set_pair(2, v),
                        2 => self.set_pair(H, v),
                        _ => {
                            self.r[A] = (v >> 8) as u8;
                            self.r[F] = v as u8 & 0xF0;
                        }
                    }
                }
                1 => match p {
                    0 | 1 => self.pc = self.pop(),
                    2 => self.pc = self.hl(),
                    _ => self.sp = self.hl(),
                },
                2 => match y {
                    0..=3 => {
                        let a = self.fetch16();
                        if self.cond(y) {
                            self.pc = a;
                            extra = 1;
                        }
                    }
                    4 => self.write(0xFF00 | self.r[C] as u16, self.r[A]),
                    5 => {
                        let a = self.fetch16();
                        self.write(a, self.r[A]);
                    }
                    6 => self.r[A] = self.read(0xFF00 | self.r[C] as u16),
                    _ => {
                        let a = self.fetch16();
                        self.r[A] = self.read(a);
                    }
                },
                3 => match y {
                    0 => self.pc = self.fetch16(),
                    1 => return self.cb(),
                    _ => {} // DI, EI, and the unused opcodes
                },
                4 => {
                    let a = self.fetch16();
                    if y < 4 && self.cond(y) {
                        self.push(self.pc);
                        self.pc = a;
                        extra = 3;
                    }
                }
                5 => match (q, p) {
                    (0, _) => {
                        let v = match p {
                            0 => self.pair(B),
                            1 => self.pair(2),
                            2 => self.hl(),
                            _ => (self.r[A] as u16) << 8 | self.r[F] as u16,
                        };
                        self.push(v);
                    }
                    (_, 0) => {
                        let a = self.fetch16();
                        self.push(self.pc);
                        self.pc = a;
                    }
                    _ => {}
                },
                6 => {
                    let v = self.fetch();
                    self.alu(y, v);
                }
                _ => {
                    self.push(self.pc);
                    self.pc = self.rst_base.wrapping_add(y as u16 * 8);
                }
            },
        }
        (CYCLES[op as usize] as u32 + extra) * 4
    }

    fn cb(&mut self) -> u32 {
        let op = self.fetch();
        let (x, y, z) = (op >> 6, (op >> 3) & 7, op & 7);
        let v = self.get(z);
        match x {
            0 => {
                let c = self.r[F] & CF != 0;
                let (r, out) = match y {
                    0 => (v.rotate_left(1), v & 0x80),
                    1 => (v.rotate_right(1), v & 1),
                    2 => ((v << 1) | c as u8, v & 0x80),
                    3 => ((v >> 1) | (c as u8) << 7, v & 1),
                    4 => (v << 1, v & 0x80),
                    5 => (((v as i8) >> 1) as u8, v & 1),
                    6 => (v.rotate_left(4), 0),
                    _ => (v >> 1, v & 1),
                };
                self.flags(r == 0, false, false, out != 0);
                self.put(z, r);
            }
            1 => {
                let c = self.r[F] & CF;
                self.r[F] = if v & (1 << y) == 0 { ZF } else { 0 } | HF | c;
                return if z == 6 { 12 } else { 8 };
            }
            2 => self.put(z, v & !(1 << y)),
            _ => self.put(z, v | (1 << y)),
        }
        if z == 6 { 16 } else { 8 }
    }
}
