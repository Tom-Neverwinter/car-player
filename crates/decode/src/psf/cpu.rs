//! The parts of a PlayStation a sound driver touches: the R3000A CPU (interpreter, with load and branch delay
//! slots and COP0 exceptions), 2 MB of RAM, the scratchpad, the interrupt controller, the three root counters,
//! DMA to the SPU, and VBlank. GPU, CD-ROM and pads answer as idle. From the public hardware notes (psx-spx).

use super::bios::Kernel;
use super::spu::Spu;

pub const CLOCK: u64 = 33_868_800;
/// CPU cycles per 44.1 kHz sample.
pub const PER_SAMPLE: u64 = CLOCK / 44_100;
/// Average cycles per instruction (loads and the cache make the real figure about this).
const CPI: u64 = 2;

#[derive(Clone, Copy, Default)]
struct Timer {
    count: u32,
    mode: u32,
    target: u32,
    /// Sub-tick remainder for divided clock sources.
    frac: u64,
    fired: bool,
}

#[derive(Clone)]
pub struct Psx {
    pub r: [u32; 32],
    pub pc: u32,
    pub next_pc: u32,
    /// The instruction at `pc` sits in a branch delay slot.
    in_delay: bool,
    cur_pc: u32,
    cur_delay: bool,
    pub hi: u32,
    pub lo: u32,
    pub sr: u32,
    pub cause: u32,
    pub epc: u32,
    /// A load waiting for its delay slot: (register, value).
    load: (usize, u32),
    pub ram: Vec<u8>,
    scratch: Vec<u8>,
    pub istat: u32,
    pub imask: u32,
    timers: [Timer; 3],
    dma: [[u32; 3]; 7],
    dpcr: u32,
    dicr: u32,
    pub spu: Spu,
    /// Cycles run so far, and when the next VBlank is due.
    pub cycles: u64,
    vblank_at: u64,
    vblank_period: u64,
    vblanks: u64,
    /// Cycles of hblank (timer 1's other source).
    hblank_period: u64,
    /// Waiting for an interrupt (WaitEvent on an event that isn't ready).
    pub halted: bool,
    pub k: Kernel,
}

impl Psx {
    pub fn new(pal: bool) -> Self {
        let mut p = Psx {
            r: [0; 32],
            pc: 0,
            next_pc: 4,
            in_delay: false,
            cur_pc: 0,
            cur_delay: false,
            hi: 0,
            lo: 0,
            sr: 0x0000_0401,
            cause: 0,
            epc: 0,
            load: (0, 0),
            ram: vec![0; 0x20_0000],
            scratch: vec![0; 0x400],
            istat: 0,
            imask: 0,
            timers: [Timer::default(); 3],
            dma: [[0; 3]; 7],
            dpcr: 0x0765_4321,
            dicr: 0,
            spu: Spu::new(),
            cycles: 0,
            vblank_at: 0,
            vblank_period: CLOCK / if pal { 50 } else { 60 },
            vblanks: 0,
            hblank_period: CLOCK / if pal { 15_625 } else { 15_734 },
            halted: false,
            k: Kernel::default(),
        };
        p.vblank_at = p.vblank_period;
        p.install_stubs();
        p
    }

    pub fn set_pc(&mut self, pc: u32) {
        self.pc = pc;
        self.next_pc = pc.wrapping_add(4);
        self.in_delay = false;
    }

    // ------------------------------------------------------------------ memory

    pub fn read8(&mut self, a: u32) -> u8 {
        let p = a & 0x1FFF_FFFF;
        match p {
            0..=0x7F_FFFF => self.ram[(p & 0x1F_FFFF) as usize],
            0x1F80_0000..=0x1F80_03FF => self.scratch[(p & 0x3FF) as usize],
            0x1F80_1000..=0x1F80_2FFF => (self.io_read(p & !1) >> ((p & 1) * 8)) as u8,
            _ => 0,
        }
    }

    pub fn read16(&mut self, a: u32) -> u16 {
        let p = a & 0x1FFF_FFFE;
        match p {
            0..=0x7F_FFFF => {
                let i = (p & 0x1F_FFFF) as usize;
                u16::from_le_bytes([self.ram[i], self.ram[i + 1]])
            }
            0x1F80_0000..=0x1F80_03FF => {
                let i = (p & 0x3FF) as usize;
                u16::from_le_bytes([self.scratch[i], self.scratch[i + 1]])
            }
            0x1F80_1000..=0x1F80_2FFF => self.io_read(p),
            _ => 0,
        }
    }

    pub fn read32(&mut self, a: u32) -> u32 {
        let p = a & 0x1FFF_FFFC;
        match p {
            0..=0x7F_FFFF => {
                let i = (p & 0x1F_FFFF) as usize;
                u32::from_le_bytes([self.ram[i], self.ram[i + 1], self.ram[i + 2], self.ram[i + 3]])
            }
            0x1F80_0000..=0x1F80_03FF => {
                let i = (p & 0x3FF) as usize;
                u32::from_le_bytes([self.scratch[i], self.scratch[i + 1], self.scratch[i + 2], self.scratch[i + 3]])
            }
            0x1F80_1000..=0x1F80_2FFF => self.io_read32(p),
            _ => 0,
        }
    }

    /// With the cache isolated (SR bit 16), stores go to the cache, not to memory.
    fn isolated(&self) -> bool {
        self.sr & 0x1_0000 != 0
    }

    pub fn write8(&mut self, a: u32, v: u8) {
        if self.isolated() {
            return;
        }
        let p = a & 0x1FFF_FFFF;
        match p {
            0..=0x7F_FFFF => self.ram[(p & 0x1F_FFFF) as usize] = v,
            0x1F80_0000..=0x1F80_03FF => self.scratch[(p & 0x3FF) as usize] = v,
            0x1F80_1000..=0x1F80_2FFF => self.io_write(p & !1, (v as u16) << ((p & 1) * 8)),
            _ => {}
        }
    }

    pub fn write16(&mut self, a: u32, v: u16) {
        if self.isolated() {
            return;
        }
        let p = a & 0x1FFF_FFFE;
        match p {
            0..=0x7F_FFFF => {
                let i = (p & 0x1F_FFFF) as usize;
                self.ram[i..i + 2].copy_from_slice(&v.to_le_bytes());
            }
            0x1F80_0000..=0x1F80_03FF => {
                let i = (p & 0x3FF) as usize;
                self.scratch[i..i + 2].copy_from_slice(&v.to_le_bytes());
            }
            0x1F80_1000..=0x1F80_2FFF => self.io_write(p, v),
            _ => {}
        }
    }

    pub fn write32(&mut self, a: u32, v: u32) {
        if self.isolated() {
            return;
        }
        let p = a & 0x1FFF_FFFC;
        match p {
            0..=0x7F_FFFF => {
                let i = (p & 0x1F_FFFF) as usize;
                self.ram[i..i + 4].copy_from_slice(&v.to_le_bytes());
            }
            0x1F80_0000..=0x1F80_03FF => {
                let i = (p & 0x3FF) as usize;
                self.scratch[i..i + 4].copy_from_slice(&v.to_le_bytes());
            }
            0x1F80_1000..=0x1F80_2FFF => self.io_write32(p, v),
            _ => {}
        }
    }

    // ------------------------------------------------------------------ I/O

    fn io_read32(&mut self, p: u32) -> u32 {
        match p {
            0x1F80_1070 => self.istat,
            0x1F80_1074 => self.imask,
            0x1F80_1080..=0x1F80_10EF => self.dma[((p - 0x1F80_1080) >> 4) as usize][((p >> 2) & 3).min(2) as usize],
            0x1F80_10F0 => self.dpcr,
            0x1F80_10F4 => self.dicr,
            0x1F80_1100..=0x1F80_112F => self.timer_read(p) as u32,
            // GPU: ready for commands and DMA; the field bit flips every VBlank
            0x1F80_1814 => 0x1C00_0000 | ((self.vblanks & 1) as u32) << 31,
            0x1F80_1C00..=0x1F80_1FFF => self.io_read(p) as u32 | (self.io_read(p + 2) as u32) << 16,
            _ => 0,
        }
    }

    fn io_read(&mut self, p: u32) -> u16 {
        match p {
            0x1F80_1C00..=0x1F80_1FFF => self.spu.read(p - 0x1F80_1C00),
            0x1F80_1100..=0x1F80_112F => self.timer_read(p),
            0x1F80_1044 => 0x0007, // pad/memory card serial: ready, nothing plugged in
            0x1F80_1040 => 0xFF,
            _ => {
                let w = self.io_read32(p & !3);
                (w >> ((p & 2) * 8)) as u16
            }
        }
    }

    fn io_write32(&mut self, p: u32, v: u32) {
        match p {
            0x1F80_1070 => self.istat &= v,
            0x1F80_1074 => self.imask = v & 0x7FF,
            0x1F80_1080..=0x1F80_10EF => {
                let ch = ((p - 0x1F80_1080) >> 4) as usize;
                match (p >> 2) & 3 {
                    0 => self.dma[ch][0] = v & 0xFF_FFFF,
                    1 => self.dma[ch][1] = v,
                    _ => {
                        self.dma[ch][2] = v;
                        if v & 0x0100_0000 != 0 {
                            self.dma_run(ch);
                        }
                    }
                }
            }
            0x1F80_10F0 => self.dpcr = v,
            0x1F80_10F4 => {
                let flags = (self.dicr & 0x7F00_0000) & !(v & 0x7F00_0000);
                self.dicr = (v & 0x00FF_803F) | flags;
                self.dicr_update();
            }
            0x1F80_1100..=0x1F80_112F => self.timer_write(p, v),
            0x1F80_1C00..=0x1F80_1FFF => {
                self.io_write(p, v as u16);
                self.io_write(p + 2, (v >> 16) as u16);
            }
            _ => {}
        }
    }

    fn io_write(&mut self, p: u32, v: u16) {
        match p {
            0x1F80_1C00..=0x1F80_1FFF => self.spu.write(p - 0x1F80_1C00, v),
            0x1F80_1100..=0x1F80_112F => self.timer_write(p, v as u32),
            0x1F80_1070 | 0x1F80_1074 => self.io_write32(p, v as u32 | if p == 0x1F80_1070 { 0xFFFF_0000 } else { 0 }),
            _ if p & 2 == 0 => self.io_write32(p, v as u32),
            _ => {}
        }
    }

    // ------------------------------------------------------------------ DMA

    fn dma_run(&mut self, ch: usize) {
        let [madr, bcr, chcr] = self.dma[ch];
        let words = if (chcr >> 9) & 3 == 1 { (bcr & 0xFFFF).max(1) * (bcr >> 16).max(1) } else { (bcr & 0xFFFF).max(1) };
        let step = if chcr & 2 != 0 { 4u32.wrapping_neg() } else { 4 };
        let mut a = madr & 0x1F_FFFC;
        match ch {
            4 => {
                for _ in 0..words {
                    if chcr & 1 != 0 {
                        let w = self.read32(a);
                        self.spu.push(w as u16);
                        self.spu.push((w >> 16) as u16);
                    } else {
                        let w = self.spu.pull() as u32 | (self.spu.pull() as u32) << 16;
                        self.write32(a, w);
                    }
                    a = a.wrapping_add(step) & 0x1F_FFFC;
                }
            }
            6 => {
                // ordering table clear: a list running down to the end marker
                let n = bcr & 0xFFFF;
                for i in 0..n {
                    let v = if i + 1 == n { 0xFF_FFFF } else { a.wrapping_sub(4) & 0x1F_FFFC };
                    self.write32(a, v);
                    a = a.wrapping_sub(4) & 0x1F_FFFC;
                }
            }
            _ => {}
        }
        if (chcr >> 9) & 3 == 1 {
            self.dma[ch][0] = a;
            self.dma[ch][1] &= 0xFFFF;
        }
        self.dma[ch][2] &= !0x1100_0000;
        if self.dicr & (1 << (16 + ch)) != 0 {
            self.dicr |= 1 << (24 + ch);
        }
        self.dicr_update();
    }

    fn dicr_update(&mut self) {
        let on = self.dicr & 0x8000 != 0 || (self.dicr & 0x80_0000 != 0 && (self.dicr >> 16) & (self.dicr >> 24) & 0x7F != 0);
        if on && self.dicr & 0x8000_0000 == 0 {
            self.istat |= 1 << 3;
        }
        self.dicr = if on { self.dicr | 0x8000_0000 } else { self.dicr & 0x7FFF_FFFF };
    }

    // ------------------------------------------------------------------ timers

    fn timer_read(&mut self, p: u32) -> u16 {
        let t = &mut self.timers[((p >> 4) & 3).min(2) as usize];
        match p & 0xC {
            0 => t.count as u16,
            4 => {
                let m = t.mode;
                t.mode &= !0x1800; // reached flags clear on read
                m as u16
            }
            8 => t.target as u16,
            _ => 0,
        }
    }

    fn timer_write(&mut self, p: u32, v: u32) {
        let t = &mut self.timers[((p >> 4) & 3).min(2) as usize];
        match p & 0xC {
            0 => t.count = v & 0xFFFF,
            4 => {
                t.mode = (v & 0x3FF) | 0x400;
                t.count = 0;
                t.frac = 0;
                t.fired = false;
            }
            8 => t.target = v & 0xFFFF,
            _ => {}
        }
    }

    fn timers_run(&mut self, cycles: u64) {
        for n in 0..3 {
            let hblank = self.hblank_period;
            let t = &mut self.timers[n];
            let src = (t.mode >> 8) & 3;
            let sync = t.mode & 1 != 0;
            if n == 2 && sync && matches!((t.mode >> 1) & 3, 0 | 3) {
                continue; // stopped
            }
            let div = match (n, src) {
                (0, 1 | 3) => 5, // dot clock, roughly
                (1, 1 | 3) => hblank,
                (2, 2 | 3) => 8,
                _ => 1,
            };
            let total = t.frac + cycles;
            let ticks = (total / div) as u32;
            t.frac = total % div;
            if ticks == 0 {
                continue;
            }
            let at_target = t.mode & 8 != 0;
            let period = if at_target { t.target + 1 } else { 0x1_0000 };
            let before = t.count;
            let after = before + ticks;
            let hit_target = if at_target { after > t.target } else { before <= t.target && after > t.target };
            let hit_max = after > 0xFFFF;
            t.count = after % period.max(1);
            if hit_target {
                t.mode |= 0x800;
            }
            if hit_max {
                t.mode |= 0x1000;
            }
            let irq = (hit_target && t.mode & 0x10 != 0) || (hit_max && t.mode & 0x20 != 0);
            if irq && (t.mode & 0x40 != 0 || !t.fired) {
                t.fired = true;
                self.istat |= 1 << (4 + n);
            }
        }
    }

    // ------------------------------------------------------------------ CPU

    fn set(&mut self, r: u32, v: u32) {
        self.r[r as usize] = v;
        self.r[0] = 0;
    }

    /// The register as a following load-dependent instruction (LWL/LWR) sees it.
    fn reg_with_load(&self, r: usize) -> u32 {
        if self.load.0 == r && r != 0 { self.load.1 } else { self.r[r] }
    }

    pub fn exception(&mut self, code: u32) {
        self.cause = (self.cause & !0x8000_007C) | (code << 2);
        if self.cur_delay {
            self.epc = self.cur_pc.wrapping_sub(4);
            self.cause |= 1 << 31;
        } else {
            self.epc = self.cur_pc;
        }
        self.sr = (self.sr & !0x3F) | ((self.sr << 2) & 0x3F);
        self.set_pc(0x8000_0080);
    }

    pub fn irq_pending(&self) -> bool {
        self.istat & self.imask != 0 && self.sr & 0x401 == 0x401
    }

    /// Runs until `until` cycles (a sample's worth at a time).
    pub fn run(&mut self, until: u64) {
        while self.cycles < until {
            if self.halted {
                if self.irq_pending() {
                    self.halted = false;
                } else {
                    self.cycles = until;
                    break;
                }
            }
            self.step();
        }
    }

    /// One instruction (or one HLE call in place of a BIOS entry point).
    pub fn step(&mut self) {
        self.cycles += CPI;
        if self.k.depth == 0 && self.irq_pending() {
            self.cur_pc = self.pc;
            self.cur_delay = self.in_delay;
            self.flush_load();
            self.exception(0);
        }
        if self.pc & 0x1FFF_E000 == 0 && self.hle_entry() {
            return;
        }
        let pc = self.pc;
        let ins = self.read32(pc);
        self.cur_pc = pc;
        self.cur_delay = self.in_delay;
        self.pc = self.next_pc;
        self.next_pc = self.pc.wrapping_add(4);
        self.in_delay = false;
        let (lr, lv) = std::mem::take(&mut self.load);
        let written = self.execute(ins);
        if lr != 0 && lr != written {
            self.r[lr] = lv;
        }
    }

    pub fn flush_load(&mut self) {
        let (lr, lv) = std::mem::take(&mut self.load);
        if lr != 0 {
            self.r[lr] = lv;
        }
    }

    fn branch(&mut self, target: u32) {
        self.next_pc = target;
        self.in_delay = true;
        // `b .` with a nop in its slot (a driver's idle loop): nothing changes until an interrupt
        if target == self.cur_pc && self.k.depth == 0 && self.read32(self.pc) == 0 {
            self.halted = true;
        }
    }

    /// Executes one instruction; returns the register it wrote directly (0 for none), so a pending load into
    /// the same register is dropped.
    fn execute(&mut self, i: u32) -> usize {
        let op = i >> 26;
        let rs = ((i >> 21) & 31) as usize;
        let rt = ((i >> 16) & 31) as usize;
        let rd = ((i >> 11) & 31) as usize;
        let imm = i & 0xFFFF;
        let simm = (i as i16) as i32 as u32;
        let s = self.r[rs];
        let t = self.r[rt];
        let link = self.cur_pc.wrapping_add(8);
        match op {
            0 => {
                let sh = (i >> 6) & 31;
                let v = match i & 0x3F {
                    0x00 => t << sh,
                    0x02 => t >> sh,
                    0x03 => ((t as i32) >> sh) as u32,
                    0x04 => t << (s & 31),
                    0x06 => t >> (s & 31),
                    0x07 => ((t as i32) >> (s & 31)) as u32,
                    0x08 => {
                        self.branch(s);
                        return 0;
                    }
                    0x09 => {
                        self.branch(s);
                        link
                    }
                    0x0C => {
                        self.flush_load();
                        self.exception(8);
                        return 0;
                    }
                    0x0D => {
                        self.flush_load();
                        self.exception(9);
                        return 0;
                    }
                    0x10 => self.hi,
                    0x11 => {
                        self.hi = s;
                        return 0;
                    }
                    0x12 => self.lo,
                    0x13 => {
                        self.lo = s;
                        return 0;
                    }
                    0x18 => {
                        let p = (s as i32 as i64) * (t as i32 as i64);
                        (self.hi, self.lo) = ((p >> 32) as u32, p as u32);
                        return 0;
                    }
                    0x19 => {
                        let p = s as u64 * t as u64;
                        (self.hi, self.lo) = ((p >> 32) as u32, p as u32);
                        return 0;
                    }
                    0x1A => {
                        let (n, d) = (s as i32, t as i32);
                        (self.lo, self.hi) = if d == 0 {
                            (if n >= 0 { 0xFFFF_FFFF } else { 1 }, n as u32)
                        } else if n == i32::MIN && d == -1 {
                            (0x8000_0000, 0)
                        } else {
                            ((n / d) as u32, (n % d) as u32)
                        };
                        return 0;
                    }
                    0x1B => {
                        (self.lo, self.hi) = s.checked_div(t).map_or((0xFFFF_FFFF, s), |q| (q, s % t));
                        return 0;
                    }
                    0x20 => match (s as i32).checked_add(t as i32) {
                        Some(v) => v as u32,
                        None => {
                            self.exception(12);
                            return 0;
                        }
                    },
                    0x21 => s.wrapping_add(t),
                    0x22 => match (s as i32).checked_sub(t as i32) {
                        Some(v) => v as u32,
                        None => {
                            self.exception(12);
                            return 0;
                        }
                    },
                    0x23 => s.wrapping_sub(t),
                    0x24 => s & t,
                    0x25 => s | t,
                    0x26 => s ^ t,
                    0x27 => !(s | t),
                    0x2A => ((s as i32) < (t as i32)) as u32,
                    0x2B => (s < t) as u32,
                    _ => return 0,
                };
                self.set(rd as u32, v);
                rd
            }
            1 => {
                let take = if rt & 1 != 0 { (s as i32) >= 0 } else { (s as i32) < 0 };
                if rt & 0x1E == 0x10 {
                    self.set(31, link);
                }
                if take {
                    self.branch(self.pc.wrapping_add(simm << 2));
                }
                if rt & 0x1E == 0x10 { 31 } else { 0 }
            }
            2 | 3 => {
                self.branch((self.pc & 0xF000_0000) | ((i & 0x03FF_FFFF) << 2));
                if op == 3 {
                    self.set(31, link);
                    return 31;
                }
                0
            }
            4..=7 => {
                let take = match op {
                    4 => s == t,
                    5 => s != t,
                    6 => (s as i32) <= 0,
                    _ => (s as i32) > 0,
                };
                if take {
                    self.branch(self.pc.wrapping_add(simm << 2));
                }
                0
            }
            8..=0xF => {
                let v = match op {
                    8 => match (s as i32).checked_add(simm as i32) {
                        Some(v) => v as u32,
                        None => {
                            self.exception(12);
                            return 0;
                        }
                    },
                    9 => s.wrapping_add(simm),
                    0xA => ((s as i32) < (simm as i32)) as u32,
                    0xB => (s < simm) as u32,
                    0xC => s & imm,
                    0xD => s | imm,
                    0xE => s ^ imm,
                    _ => imm << 16,
                };
                self.set(rt as u32, v);
                rt
            }
            0x10 => {
                match rs {
                    0 => {
                        let v = match rd {
                            12 => self.sr,
                            13 => self.cause,
                            14 => self.epc,
                            15 => 2,
                            _ => 0,
                        };
                        self.load = (rt, v);
                    }
                    4 => match rd {
                        12 => self.sr = t,
                        13 => self.cause = (self.cause & !0x300) | (t & 0x300),
                        14 => self.epc = t,
                        _ => {}
                    },
                    0x10 if i & 0x3F == 0x10 => self.sr = (self.sr & !0xF) | ((self.sr >> 2) & 0xF),
                    _ => {}
                }
                0
            }
            0x12 => {
                // GTE: sound drivers don't use it; reads give 0
                if rs == 0 || rs == 2 {
                    self.load = (rt, 0);
                }
                0
            }
            0x20..=0x26 => {
                let a = s.wrapping_add(simm);
                let v = match op {
                    0x20 => self.read8(a) as i8 as i32 as u32,
                    0x21 => self.read16(a) as i16 as i32 as u32,
                    0x22 => {
                        let w = self.read32(a & !3);
                        let cur = self.reg_with_load(rt);
                        match a & 3 {
                            0 => (cur & 0x00FF_FFFF) | (w << 24),
                            1 => (cur & 0x0000_FFFF) | (w << 16),
                            2 => (cur & 0x0000_00FF) | (w << 8),
                            _ => w,
                        }
                    }
                    0x23 => self.read32(a),
                    0x24 => self.read8(a) as u32,
                    0x25 => self.read16(a) as u32,
                    _ => {
                        let w = self.read32(a & !3);
                        let cur = self.reg_with_load(rt);
                        match a & 3 {
                            0 => w,
                            1 => (cur & 0xFF00_0000) | (w >> 8),
                            2 => (cur & 0xFFFF_0000) | (w >> 16),
                            _ => (cur & 0xFFFF_FF00) | (w >> 24),
                        }
                    }
                };
                if rt != 0 {
                    self.load = (rt, v);
                }
                0
            }
            0x28..=0x2E => {
                let a = s.wrapping_add(simm);
                match op {
                    0x28 => self.write8(a, t as u8),
                    0x29 => self.write16(a, t as u16),
                    0x2A => {
                        let m = self.read32(a & !3);
                        let v = match a & 3 {
                            0 => (m & 0xFFFF_FF00) | (t >> 24),
                            1 => (m & 0xFFFF_0000) | (t >> 16),
                            2 => (m & 0xFF00_0000) | (t >> 8),
                            _ => t,
                        };
                        self.write32(a & !3, v);
                    }
                    0x2B => self.write32(a, t),
                    0x2E => {
                        let m = self.read32(a & !3);
                        let v = match a & 3 {
                            0 => t,
                            1 => (m & 0x0000_00FF) | (t << 8),
                            2 => (m & 0x0000_FFFF) | (t << 16),
                            _ => (m & 0x00FF_FFFF) | (t << 24),
                        };
                        self.write32(a & !3, v);
                    }
                    _ => {}
                }
                0
            }
            _ => 0,
        }
    }

    /// Advances the hardware by one sample's worth of cycles after the CPU ran: timers, VBlank, SPU.
    pub fn sample(&mut self) -> (i32, i32) {
        let start = self.cycles;
        let end = (start / PER_SAMPLE + 1) * PER_SAMPLE;
        self.run(end);
        self.timers_run(self.cycles - start);
        if self.cycles >= self.vblank_at {
            self.vblank_at += self.vblank_period;
            self.vblanks += 1;
            self.istat |= 1;
        }
        let out = self.spu.tick();
        if std::mem::take(&mut self.spu.irq) {
            self.istat |= 1 << 9;
        }
        out
    }
}
