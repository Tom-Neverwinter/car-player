//! One AC-3 sync frame (A/52 sections 5 and 7): header, six audio blocks, bit allocation, mantissas,
//! coupling, rematrixing and the IMDCT. Dynamic range words (dynrng/compr) are read and not applied.

use super::tables::*;

pub const BLOCK: usize = 256;
const CPL: usize = 6;
const LFE: usize = 5;

/// What syncinfo and bsi say about a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub fscod: usize,
    pub rate: u32,
    pub bytes: usize,
    pub kbps: u32,
    pub acmod: usize,
    pub lfeon: bool,
}

impl Header {
    /// Full-bandwidth channels, in bitstream order (Table 5.8).
    pub fn nfchans(&self) -> usize {
        [2, 1, 2, 3, 3, 4, 4, 5][self.acmod]
    }
}

/// Reads syncinfo and the first bsi fields from the first 7 bytes of a frame.
pub fn header(b: &[u8]) -> Result<Header, String> {
    if b.len() < 7 || b[0] != 0x0B || b[1] != 0x77 {
        return Err("AC-3: no sync word".into());
    }
    let bsid = b[5] >> 3;
    if bsid > 10 {
        return Err("E-AC-3 isn't supported yet".into());
    }
    if bsid > 8 {
        return Err(format!("AC-3: bitstream id {bsid} isn't supported"));
    }
    let (fscod, frmsizecod) = ((b[4] >> 6) as usize, (b[4] & 0x3F) as usize);
    if fscod == 3 || frmsizecod >= 38 {
        return Err("AC-3: bad sample rate or frame size code".into());
    }
    const KBPS: [u32; 19] = [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448, 512, 576, 640];
    let kbps = KBPS[frmsizecod / 2];
    // Table 5.18 in 16-bit words: 48 kHz 2 words per kbps, 32 kHz 3, 44.1 kHz floor(kbps * 960 / 441) plus the odd code's pad word
    let words = match fscod {
        0 => kbps * 2,
        1 => kbps * 960 / 441 + (frmsizecod & 1) as u32,
        _ => kbps * 3,
    };
    let mut br = Bits { d: b, pos: 45 };
    br.skip(3);
    let acmod = br.get(3) as usize;
    if acmod & 1 != 0 && acmod != 1 {
        br.skip(2);
    }
    if acmod & 4 != 0 {
        br.skip(2);
    }
    if acmod == 2 {
        br.skip(2);
    }
    let lfeon = br.get(1) == 1;
    Ok(Header { fscod, rate: [48_000, 44_100, 32_000][fscod], bytes: words as usize * 2, kbps, acmod, lfeon })
}

/// MSB-first bit reader; reads past the end give zeros.
struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
}

impl Bits<'_> {
    fn get(&mut self, n: u32) -> u32 {
        let mut v = 0;
        for _ in 0..n {
            let byte = self.d.get(self.pos >> 3).copied().unwrap_or(0);
            v = v << 1 | ((byte >> (7 - (self.pos & 7))) & 1) as u32;
            self.pos += 1;
        }
        v
    }
    fn bit(&mut self) -> bool {
        self.get(1) == 1
    }
    fn skip(&mut self, n: usize) {
        self.pos += n;
    }
    fn signed(&mut self, n: u32) -> i32 {
        ((self.get(n) << (32 - n)) as i32) >> (32 - n)
    }
}

/// State carried from block to block inside one frame (block 0 sets it all).
struct Blocks {
    chincpl: [bool; 5],
    cplinu: bool,
    phsflginu: bool,
    cplbegf: usize,
    ncplsubnd: usize,
    cplbndstrc: [bool; 18],
    /// Coupling coordinate per channel and coupling sub-band (counted from cplbegf).
    cplco: [[f32; 18]; 5],
    phsflg: [bool; 18],
    rematflg: [bool; 4],
    /// Exponents of fbw 0..5, LFE (5) and the coupling channel (6).
    exps: [[u8; 256]; 7],
    endmant: [usize; 7],
    sdcycod: usize,
    fdcycod: usize,
    sgaincod: usize,
    dbpbcod: usize,
    floorcod: usize,
    csnroffst: i32,
    fsnroffst: [i32; 7],
    fgaincod: [usize; 7],
    cplfleak: i32,
    cplsleak: i32,
    /// Delta bit allocation segments (offset, length, ba) of fbw channels and the coupling channel.
    delta: [Vec<(usize, usize, u32)>; 7],
}

impl Default for Blocks {
    fn default() -> Self {
        Blocks {
            chincpl: [false; 5],
            cplinu: false,
            phsflginu: false,
            cplbegf: 0,
            ncplsubnd: 0,
            cplbndstrc: [false; 18],
            cplco: [[0.0; 18]; 5],
            phsflg: [false; 18],
            rematflg: [false; 4],
            exps: [[0; 256]; 7],
            endmant: [0; 7],
            sdcycod: 0,
            fdcycod: 0,
            sgaincod: 0,
            dbpbcod: 0,
            floorcod: 0,
            csnroffst: 0,
            fsnroffst: [0; 7],
            fgaincod: [0; 7],
            cplfleak: 0,
            cplsleak: 0,
            delta: Default::default(),
        }
    }
}

/// Grouped mantissas (bap 1, 2 and 4) waiting to be used; groups run on across channels within a block.
#[derive(Default)]
struct Groups {
    v: [[f32; 3]; 3],
    left: [usize; 3],
}

impl Groups {
    fn mant(&mut self, br: &mut Bits, bap: u8) -> f32 {
        let (slot, levels, bits, n) = match bap {
            1 => (0, 3, 5, 3),
            2 => (1, 5, 7, 3),
            4 => (2, 11, 7, 2),
            3 => return (2 * br.get(3) as i32 - 6) as f32 / 7.0,
            5 => return (2 * br.get(4) as i32 - 14) as f32 / 15.0,
            _ => {
                let q = [5, 6, 7, 8, 9, 10, 11, 12, 14, 16][bap as usize - 6];
                return br.signed(q) as f32 / (1 << (q - 1)) as f32;
            }
        };
        if self.left[slot] == 0 {
            let mut g = br.get(bits);
            for i in (0..n).rev() {
                let c = g % levels;
                g /= levels;
                self.v[slot][i] = (2 * c as i32 - (levels as i32 - 1)) as f32 / levels as f32;
            }
            self.left[slot] = n;
        }
        let v = self.v[slot][n - self.left[slot]];
        self.left[slot] -= 1;
        v
    }
}

/// Decoder state that lasts across frames: the overlap halves and the dither generator.
pub struct Decoder {
    delay: [[f32; BLOCK]; 6],
    rng: u32,
    window: [f32; 256],
    tw1: Vec<(f32, f32)>,
    tw2: Vec<(f32, f32)>,
    fft128: Vec<(f32, f32)>,
}

impl Default for Decoder {
    fn default() -> Self {
        let tw = |n: usize, d: f64| {
            (0..n)
                .map(|k| {
                    let (c, s) = ang(2.0 * std::f64::consts::PI * (8 * k + 1) as f64 / d);
                    (-c, -s)
                })
                .collect()
        };
        Decoder {
            delay: [[0.0; BLOCK]; 6],
            rng: 0x1234_5678,
            window: kbd_window(),
            // xcos1/xsin1 = -cos/-sin(2pi(8k+1)/(8N)), xcos2/xsin2 with 4N; N = 512
            tw1: tw(128, 4096.0),
            tw2: tw(64, 2048.0),
            fft128: (0..64).map(|k| ang(2.0 * std::f64::consts::PI * k as f64 / 128.0)).collect(),
        }
    }
}

/// (cos a, sin a) as f32.
fn ang(a: f64) -> (f32, f32) {
    (a.cos() as f32, a.sin() as f32)
}

/// The A/52 transform window: Kaiser-Bessel derived, alpha 5, first half of 512.
fn kbd_window() -> [f32; 256] {
    let i0 = |x: f64| {
        let (mut sum, mut term, mut k) = (1.0, 1.0, 1.0);
        while term > 1e-12 * sum {
            term *= (x / (2.0 * k)) * (x / (2.0 * k));
            sum += term;
            k += 1.0;
        }
        sum
    };
    let n = 256.0;
    let kaiser: Vec<f64> = (0..=256).map(|j| i0(std::f64::consts::PI * 5.0 * (1.0 - (2.0 * j as f64 / n - 1.0).powi(2)).max(0.0).sqrt())).collect();
    let total: f64 = kaiser.iter().sum();
    let mut w = [0.0; 256];
    let mut acc = 0.0;
    for (i, v) in w.iter_mut().enumerate() {
        acc += kaiser[i];
        *v = (acc / total).sqrt() as f32;
    }
    w
}

/// 2^-e for exponents 0..=24 (and a little past, for coupling coordinates).
fn pow2(e: u32) -> f32 {
    f32::from_bits((127u32.saturating_sub(e).max(1)) << 23)
}

impl Decoder {
    fn dither(&mut self) -> f32 {
        // xorshift32, scaled to +-0.707 as A/52 7.3.4 suggests
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng as i32) as f32 * (0.707 / 2_147_483_648.0)
    }

    /// Forgets the overlap halves (after a seek).
    pub fn reset(&mut self) {
        self.delay = [[0.0; BLOCK]; 6];
    }

    /// Decodes one whole frame into `out`: 1536 samples per coded channel, in bitstream order with the LFE last.
    pub fn frame(&mut self, b: &[u8], h: &Header, out: &mut [Vec<f32>]) -> Result<(), String> {
        if b.len() < h.bytes {
            return Err("AC-3: frame cut short".into());
        }
        let mut br = Bits { d: &b[..h.bytes], pos: 40 };
        // bsi
        br.skip(5 + 3 + 3);
        let acmod = h.acmod;
        if acmod & 1 != 0 && acmod != 1 {
            br.skip(2);
        }
        if acmod & 4 != 0 {
            br.skip(2);
        }
        if acmod == 2 {
            br.skip(2);
        }
        br.skip(1); // lfeon
        // dialnorm, compr, langcod, mixlevel/roomtyp; once more for Ch2 in 1+1 mode
        for _ in 0..if acmod == 0 { 2 } else { 1 } {
            br.skip(5);
            for len in [8, 8, 7] {
                if br.bit() {
                    br.skip(len);
                }
            }
        }
        br.skip(2); // copyrightb, origbs
        if br.bit() {
            br.skip(14);
        }
        if br.bit() {
            br.skip(14);
        }
        if br.bit() {
            let l = br.get(6) as usize;
            br.skip((l + 1) * 8);
        }

        let mut s = Blocks::default();
        for blk in 0..6 {
            self.block(&mut br, h, &mut s, blk, out)?;
        }
        if br.pos > h.bytes * 8 {
            return Err("AC-3: frame data ran past the frame".into());
        }
        Ok(())
    }

    fn block(&mut self, br: &mut Bits, h: &Header, s: &mut Blocks, blk: usize, out: &mut [Vec<f32>]) -> Result<(), String> {
        let (nf, acmod) = (h.nfchans(), h.acmod);
        let mut blksw = [false; 5];
        let mut dith = [false; 5];
        for b in &mut blksw[..nf] {
            *b = br.bit();
        }
        for d in &mut dith[..nf] {
            *d = br.bit();
        }
        // dynrng (and dynrng2 in 1+1 mode): read, not applied
        for _ in 0..if acmod == 0 { 2 } else { 1 } {
            if br.bit() {
                br.skip(8);
            }
        }
        // coupling strategy
        if br.bit() {
            s.cplinu = br.bit();
            if s.cplinu {
                for c in &mut s.chincpl[..nf] {
                    *c = br.bit();
                }
                s.phsflginu = acmod == 2 && br.bit();
                s.cplbegf = br.get(4) as usize;
                let cplendf = br.get(4) as usize;
                if s.cplbegf > cplendf + 2 {
                    return Err("AC-3: coupling ends before it begins".into());
                }
                s.ncplsubnd = 3 + cplendf - s.cplbegf;
                s.cplbndstrc = [false; 18];
                for b in 1..s.ncplsubnd {
                    s.cplbndstrc[b] = br.bit();
                }
            } else {
                s.chincpl = [false; 5];
            }
        } else if blk == 0 {
            return Err("AC-3: block 0 has no coupling strategy".into());
        }
        let cplstrt = 37 + 12 * s.cplbegf;
        let cplend = cplstrt + 12 * s.ncplsubnd;
        // coupling coordinates and phase flags
        if s.cplinu {
            let ncplbnd = s.ncplsubnd - s.cplbndstrc[..s.ncplsubnd].iter().filter(|&&b| b).count();
            // cplcoe[0] || cplcoe[1]
            let mut new_front = false;
            for ch in 0..nf {
                if !s.chincpl[ch] || !br.bit() {
                    continue;
                }
                new_front |= ch < 2;
                let mstr = 3 * br.get(2);
                let mut co = [0.0f32; 18];
                for c in &mut co[..ncplbnd] {
                    let (e, m) = (br.get(4), br.get(4) as f32);
                    let mant = if e == 15 { m / 16.0 } else { (m + 16.0) / 32.0 };
                    *c = mant * pow2(e + mstr);
                }
                let mut bnd = 0;
                for sb in 0..s.ncplsubnd {
                    if sb > 0 && !s.cplbndstrc[sb] {
                        bnd += 1;
                    }
                    s.cplco[ch][sb] = co[bnd];
                }
            }
            if acmod == 2 && s.phsflginu && new_front {
                let mut f = [false; 18];
                for x in &mut f[..ncplbnd] {
                    *x = br.bit();
                }
                let mut bnd = 0;
                for sb in 0..s.ncplsubnd {
                    if sb > 0 && !s.cplbndstrc[sb] {
                        bnd += 1;
                    }
                    s.phsflg[sb] = f[bnd];
                }
            }
            if !s.phsflginu {
                s.phsflg = [false; 18];
            }
        }
        // rematrixing
        let nrematbd = if !s.cplinu || s.cplbegf > 2 {
            4
        } else if s.cplbegf > 0 {
            3
        } else {
            2
        };
        if acmod == 2 && br.bit() {
            for f in &mut s.rematflg[..nrematbd] {
                *f = br.bit();
            }
        }
        // exponent strategies
        let cplexpstr = if s.cplinu { br.get(2) } else { 0 };
        let mut chexpstr = [0u32; 5];
        for e in &mut chexpstr[..nf] {
            *e = br.get(2);
        }
        let lfeexpstr = h.lfeon && br.bit();
        for (ch, &es) in chexpstr[..nf].iter().enumerate() {
            if es != 0 {
                if s.chincpl[ch] && s.cplinu {
                    s.endmant[ch] = cplstrt;
                } else {
                    let bw = br.get(6) as usize;
                    if bw > 60 {
                        return Err("AC-3: bad channel bandwidth code".into());
                    }
                    s.endmant[ch] = (bw + 12) * 3 + 37;
                }
            } else if blk == 0 {
                return Err("AC-3: block 0 reuses exponents".into());
            }
        }
        // exponents
        if s.cplinu && cplexpstr != 0 {
            let abs = br.get(4) as i32 * 2;
            let g = 1 << (cplexpstr - 1);
            exponents(br, abs, (cplend - cplstrt) / (3 * g), g, &mut s.exps[CPL][cplstrt - 1..]);
        }
        for (ch, &es) in chexpstr[..nf].iter().enumerate() {
            if es != 0 {
                let abs = br.get(4) as i32;
                let g = 1 << (es - 1);
                let ngrps = (s.endmant[ch] - 1 + 3 * g - 3) / (3 * g);
                exponents(br, abs, ngrps, g, &mut s.exps[ch]);
                br.skip(2); // gainrng
            }
        }
        if lfeexpstr {
            let abs = br.get(4) as i32;
            exponents(br, abs, 2, 1, &mut s.exps[LFE]);
        }
        s.endmant[LFE] = 7;
        s.endmant[CPL] = cplend;
        // bit allocation parameters
        if br.bit() {
            s.sdcycod = br.get(2) as usize;
            s.fdcycod = br.get(2) as usize;
            s.sgaincod = br.get(2) as usize;
            s.dbpbcod = br.get(2) as usize;
            s.floorcod = br.get(3) as usize;
        }
        if br.bit() {
            s.csnroffst = br.get(6) as i32;
            if s.cplinu {
                s.fsnroffst[CPL] = br.get(4) as i32;
                s.fgaincod[CPL] = br.get(3) as usize;
            }
            for ch in 0..nf {
                s.fsnroffst[ch] = br.get(4) as i32;
                s.fgaincod[ch] = br.get(3) as usize;
            }
            if h.lfeon {
                s.fsnroffst[LFE] = br.get(4) as i32;
                s.fgaincod[LFE] = br.get(3) as usize;
            }
        }
        if s.cplinu && br.bit() {
            s.cplfleak = br.get(3) as i32;
            s.cplsleak = br.get(3) as i32;
        }
        // delta bit allocation
        if br.bit() {
            let mut deltbae = [0u32; 7];
            if s.cplinu {
                deltbae[CPL] = br.get(2);
            }
            for d in &mut deltbae[..nf] {
                *d = br.get(2);
            }
            for ch in [CPL, 0, 1, 2, 3, 4] {
                match deltbae[ch] {
                    1 => {
                        let n = br.get(3) + 1;
                        s.delta[ch] = (0..n).map(|_| (br.get(5) as usize, br.get(4) as usize, br.get(3))).collect();
                    }
                    2 => s.delta[ch].clear(),
                    _ => {}
                }
            }
        }
        // skipped data
        if br.bit() {
            let l = br.get(9) as usize;
            br.skip(l * 8);
        }

        // bit allocation for every channel in use
        let mut bap = [[0u8; 256]; 7];
        let zero = s.csnroffst == 0
            && (0..nf).all(|c| s.fsnroffst[c] == 0)
            && (!s.cplinu || s.fsnroffst[CPL] == 0)
            && (!h.lfeon || s.fsnroffst[LFE] == 0);
        if !zero {
            let mut chans: Vec<usize> = (0..nf).collect();
            if h.lfeon {
                chans.push(LFE);
            }
            if s.cplinu {
                chans.push(CPL);
            }
            for ch in chans {
                let start = if ch == CPL { cplstrt } else { 0 };
                allocate(s, h.fscod, ch, start, s.endmant[ch], &mut bap[ch]);
            }
        }

        // mantissas
        let mut coef = [[0.0f32; 256]; 6];
        let mut cplm = [0.0f32; 256];
        let mut cpl_dith = [false; 256];
        let mut groups = Groups::default();
        let mut got_cpl = false;
        let mut chans: Vec<usize> = (0..nf).collect();
        if h.lfeon {
            chans.push(LFE);
        }
        for ch in chans {
            for bin in 0..s.endmant[ch] {
                let m = match bap[ch][bin] {
                    0 if ch != LFE && dith[ch] => self.dither(),
                    0 => 0.0,
                    b => groups.mant(br, b),
                };
                coef[ch][bin] = m * pow2(s.exps[ch][bin] as u32);
            }
            if ch < 5 && s.cplinu && s.chincpl[ch] && !got_cpl {
                got_cpl = true;
                for bin in cplstrt..cplend {
                    match bap[CPL][bin] {
                        0 => cpl_dith[bin] = true,
                        b => cplm[bin] = groups.mant(br, b),
                    }
                }
            }
        }
        // decoupling
        if s.cplinu {
            for ch in 0..nf {
                if !s.chincpl[ch] {
                    continue;
                }
                for sb in 0..s.ncplsubnd {
                    let neg = acmod == 2 && ch == 1 && s.phsflg[sb];
                    let co = s.cplco[ch][sb] * if neg { -8.0 } else { 8.0 };
                    for bin in cplstrt + 12 * sb..cplstrt + 12 * sb + 12 {
                        let m = if !cpl_dith[bin] {
                            cplm[bin]
                        } else if dith[ch] {
                            self.dither()
                        } else {
                            0.0
                        };
                        coef[ch][bin] = m * pow2(s.exps[CPL][bin] as u32) * co;
                    }
                }
            }
        }
        // rematrixing
        if acmod == 2 {
            let end = if s.cplinu { cplstrt } else { s.endmant[0].min(s.endmant[1]) };
            const EDGES: [usize; 5] = [13, 25, 37, 61, 253];
            for (i, &f) in s.rematflg[..nrematbd].iter().enumerate() {
                if f {
                    let (lo, hi) = (EDGES[i], EDGES[i + 1].min(end).max(EDGES[i]));
                    let [l, r, ..] = &mut coef;
                    for (l, r) in l[lo..hi].iter_mut().zip(&mut r[lo..hi]) {
                        (*l, *r) = (*l + *r, *l - *r);
                    }
                }
            }
        }
        // transforms
        let nout = nf + h.lfeon as usize;
        for (o, ch) in (0..nf).chain(h.lfeon.then_some(LFE)).enumerate().take(nout) {
            let mut x = [0.0f32; 512];
            self.imdct(&coef[ch], ch < 5 && blksw[ch], &mut x);
            let d = &mut self.delay[ch];
            let dst = &mut out[o][blk * BLOCK..(blk + 1) * BLOCK];
            for n in 0..BLOCK {
                dst[n] = 2.0 * (x[n] + d[n]);
                d[n] = x[BLOCK + n];
            }
        }
        Ok(())
    }

    /// A/52 7.9.4: the inverse transform through an N/4 (or two N/8) point complex IFFT, windowed, into 512 samples.
    fn imdct(&self, xk: &[f32; 256], short: bool, x: &mut [f32; 512]) {
        let w = &self.window;
        if !short {
            let mut z = [(0.0f32, 0.0f32); 128];
            for (k, zk) in z.iter_mut().enumerate() {
                let (re, im) = (xk[255 - 2 * k], xk[2 * k]);
                let (c, s) = self.tw1[k];
                *zk = (re * c - im * s, im * c + re * s);
            }
            self.ifft(&mut z);
            let y: Vec<(f32, f32)> = z.iter().zip(&self.tw1).map(|(&(zr, zi), &(c, s))| (zr * c - zi * s, zi * c + zr * s)).collect();
            for n in 0..64 {
                x[2 * n] = -y[64 + n].1 * w[2 * n];
                x[2 * n + 1] = y[63 - n].0 * w[2 * n + 1];
                x[128 + 2 * n] = -y[n].0 * w[128 + 2 * n];
                x[128 + 2 * n + 1] = y[127 - n].1 * w[128 + 2 * n + 1];
                x[256 + 2 * n] = -y[64 + n].0 * w[255 - 2 * n];
                x[256 + 2 * n + 1] = y[63 - n].1 * w[254 - 2 * n];
                x[384 + 2 * n] = y[n].1 * w[127 - 2 * n];
                x[384 + 2 * n + 1] = -y[127 - n].0 * w[126 - 2 * n];
            }
        } else {
            let mut y = [[(0.0f32, 0.0f32); 64]; 2];
            for (h, yh) in y.iter_mut().enumerate() {
                for (k, zk) in yh.iter_mut().enumerate() {
                    let (re, im) = (xk[2 * (127 - 2 * k) + h], xk[2 * (2 * k) + h]);
                    let (c, s) = self.tw2[k];
                    *zk = (re * c - im * s, im * c + re * s);
                }
                self.ifft(yh);
                for (v, &(c, s)) in yh.iter_mut().zip(&self.tw2) {
                    let (zr, zi) = *v;
                    *v = (zr * c - zi * s, zi * c + zr * s);
                }
            }
            let [y1, y2] = &y;
            for n in 0..64 {
                x[2 * n] = -y1[n].1 * w[2 * n];
                x[2 * n + 1] = y1[63 - n].0 * w[2 * n + 1];
                x[128 + 2 * n] = -y1[n].0 * w[128 + 2 * n];
                x[128 + 2 * n + 1] = y1[63 - n].1 * w[128 + 2 * n + 1];
                x[256 + 2 * n] = -y2[n].0 * w[255 - 2 * n];
                x[256 + 2 * n + 1] = y2[63 - n].1 * w[254 - 2 * n];
                x[384 + 2 * n] = y2[n].1 * w[127 - 2 * n];
                x[384 + 2 * n + 1] = -y2[63 - n].0 * w[126 - 2 * n];
            }
        }
    }

    /// In-place complex IFFT (no scaling), 64 or 128 points, radix 2.
    fn ifft(&self, a: &mut [(f32, f32)]) {
        let n = a.len();
        let bits = n.trailing_zeros();
        for i in 0..n {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if j > i {
                a.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let step = 128 / len;
            for blk in (0..n).step_by(len) {
                for k in 0..len / 2 {
                    let (c, s) = self.fft128[k * step];
                    let (br, bi) = a[blk + k + len / 2];
                    let t = (br * c - bi * s, br * s + bi * c);
                    let u = a[blk + k];
                    a[blk + k] = (u.0 + t.0, u.1 + t.1);
                    a[blk + k + len / 2] = (u.0 - t.0, u.1 - t.1);
                }
            }
            len *= 2;
        }
    }
}

/// A/52 7.1.3: grouped differential exponents into `out[1..]`, with `out[0]` = the absolute exponent.
fn exponents(br: &mut Bits, abs: i32, ngrps: usize, grpsize: usize, out: &mut [u8]) {
    out[0] = abs.clamp(0, 24) as u8;
    let mut prev = abs;
    let mut i = 1;
    for _ in 0..ngrps {
        let g = br.get(7) as i32;
        for d in [g / 25, g % 25 / 5, g % 5] {
            prev += d - 2;
            for _ in 0..grpsize {
                if let Some(o) = out.get_mut(i) {
                    *o = prev.clamp(0, 24) as u8;
                }
                i += 1;
            }
        }
    }
}

/// Band number of each bin (Table 7.13), from the band edges.
fn masktab(bin: usize) -> usize {
    BNDTAB.partition_point(|&b| b <= bin).saturating_sub(1).min(49)
}

/// A/52 7.2.2: the parametric bit allocation of one channel's bins start..end.
fn allocate(s: &Blocks, fscod: usize, ch: usize, start: usize, end: usize, bap: &mut [u8; 256]) {
    if end <= start {
        return;
    }
    let sdecay = SLOWDEC[s.sdcycod];
    let fdecay = FASTDEC[s.fdcycod];
    let sgain = SLOWGAIN[s.sgaincod];
    let dbknee = DBPBTAB[s.dbpbcod];
    let floor = FLOORTAB[s.floorcod];
    let fgain = FASTGAIN[s.fgaincod[ch]];
    let snroffset = (((s.csnroffst - 15) << 4) + s.fsnroffst[ch]) << 2;
    let exps = &s.exps[ch];
    let psd: Vec<i32> = (0..256).map(|b| 3072 - ((exps[b] as i32) << 7)).collect();

    // PSD integration
    let mut bndpsd = [0i32; 51];
    let mut j = start;
    let mut k = masktab(start);
    loop {
        let lastbin = BNDTAB[k + 1].min(end);
        bndpsd[k] = psd[j];
        j += 1;
        while j < lastbin {
            bndpsd[k] = logadd(bndpsd[k], psd[j]);
            j += 1;
        }
        k += 1;
        if end <= lastbin {
            break;
        }
    }

    // excitation
    let bndstrt = masktab(start);
    let bndend = masktab(end - 1) + 1;
    let mut excite = [0i32; 50];
    let (mut fastleak, mut slowleak) = (0, 0);
    let begin;
    if bndstrt == 0 {
        let lfe_last = |bin: usize| bndend == 7 && bin == 6;
        let mut lowcomp = calc_lowcomp(0, bndpsd[0], bndpsd[1], 0);
        excite[0] = bndpsd[0] - fgain - lowcomp;
        lowcomp = calc_lowcomp(lowcomp, bndpsd[1], bndpsd[2], 1);
        excite[1] = bndpsd[1] - fgain - lowcomp;
        let mut b = 7;
        for bin in 2..7 {
            if !lfe_last(bin) {
                lowcomp = calc_lowcomp(lowcomp, bndpsd[bin], bndpsd[bin + 1], bin);
            }
            fastleak = bndpsd[bin] - fgain;
            slowleak = bndpsd[bin] - sgain;
            excite[bin] = fastleak - lowcomp;
            if !lfe_last(bin) && bndpsd[bin] <= bndpsd[bin + 1] {
                b = bin + 1;
                break;
            }
        }
        for bin in b..bndend.min(22) {
            if !lfe_last(bin) {
                lowcomp = calc_lowcomp(lowcomp, bndpsd[bin], bndpsd[bin + 1], bin);
            }
            fastleak = (fastleak - fdecay).max(bndpsd[bin] - fgain);
            slowleak = (slowleak - sdecay).max(bndpsd[bin] - sgain);
            excite[bin] = (fastleak - lowcomp).max(slowleak);
        }
        begin = 22;
    } else {
        fastleak = (s.cplfleak << 8) + 768;
        slowleak = (s.cplsleak << 8) + 768;
        begin = bndstrt;
    }
    for bin in begin..bndend {
        fastleak = (fastleak - fdecay).max(bndpsd[bin] - fgain);
        slowleak = (slowleak - sdecay).max(bndpsd[bin] - sgain);
        excite[bin] = fastleak.max(slowleak);
    }

    // masking curve
    let mut mask = [0i32; 50];
    for bin in bndstrt..bndend {
        if bndpsd[bin] < dbknee {
            excite[bin] += (dbknee - bndpsd[bin]) >> 2;
        }
        mask[bin] = excite[bin].max(HTH[fscod][bin]);
    }

    // delta bit allocation
    let mut band = 0;
    for &(off, len, ba) in &s.delta[ch] {
        band += off;
        let delta = if ba >= 4 { (ba as i32 - 3) << 7 } else { (ba as i32 - 4) << 7 };
        for _ in 0..len {
            if let Some(m) = mask.get_mut(band) {
                *m += delta;
            }
            band += 1;
        }
    }

    // bit allocation pointers
    let mut i = start;
    let mut j = masktab(start);
    loop {
        let lastbin = BNDTAB[j + 1].min(end);
        let m = (((mask[j] - snroffset - floor).max(0)) & 0x1fe0) + floor;
        while i < lastbin {
            bap[i] = BAPTAB[((psd[i] - m) >> 5).clamp(0, 63) as usize];
            i += 1;
        }
        j += 1;
        if end <= lastbin {
            break;
        }
    }
}

fn logadd(a: i32, b: i32) -> i32 {
    let c = a - b;
    let addr = ((c.abs() >> 1) as usize).min(255);
    if c >= 0 { a + LATAB[addr] } else { b + LATAB[addr] }
}

fn calc_lowcomp(a: i32, b0: i32, b1: i32, bin: usize) -> i32 {
    if bin < 7 {
        if b0 + 256 == b1 {
            384
        } else if b0 > b1 {
            (a - 64).max(0)
        } else {
            a
        }
    } else if bin < 20 {
        if b0 + 256 == b1 {
            320
        } else if b0 > b1 {
            (a - 64).max(0)
        } else {
            a
        }
    } else {
        (a - 128).max(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_matches_table_7_33() {
        let w = kbd_window();
        for (i, v) in [(0, 0.00014), (10, 0.00220), (110, 0.54033), (190, 0.98905), (200, 0.99558), (210, 0.99850), (255, 1.0)] {
            assert!((w[i] - v).abs() < 1e-5, "w[{i}] = {}", w[i]);
        }
    }

    #[test]
    fn masktab_matches_table_7_13() {
        assert_eq!([0, 27, 28, 30, 31, 49, 55, 84, 85, 132, 133, 252].map(masktab), [0, 27, 28, 28, 29, 35, 36, 40, 41, 44, 45, 49]);
    }

    /// The A/52 8.2.3 forward transform of a windowed block (long, or the two short halves interleaved), then
    /// our inverse with overlap-add must give the input back, with long and short blocks mixed (ffmpeg's encoder
    /// never switches blocks, so this is what covers the short transform).
    #[test]
    fn transforms_reconstruct_with_block_switching() {
        let d = Decoder::default();
        let w = |n: usize| if n < 256 { d.window[n] } else { d.window[511 - n] } as f64;
        let fwd = |x: &[f64], n: usize, alpha: f64, k: usize| {
            let pi = std::f64::consts::PI;
            -2.0 / n as f64
                * (0..n).map(|i| x[i] * (2.0 * pi / (4.0 * n as f64) * (2 * i + 1) as f64 * (2 * k + 1) as f64 + pi / 4.0 * (2 * k + 1) as f64 * (1.0 + alpha)).cos()).sum::<f64>()
        };
        let mut rng = 1u32;
        let sig: Vec<f64> = (0..256 * 10)
            .map(|_| {
                rng = rng.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (rng >> 8) as f64 / (1u32 << 24) as f64 - 0.5
            })
            .collect();
        let mut delay = [0.0f32; 256];
        for b in 0..9 {
            let x: Vec<f64> = (0..512).map(|n| sig[256 * b + n] * w(n)).collect();
            let short = b % 3 == 1 || b == 5;
            let mut coef = [0.0f32; 256];
            for k in 0..128 {
                if short {
                    coef[2 * k] = fwd(&x[..256], 256, -1.0, k) as f32;
                    coef[2 * k + 1] = fwd(&x[256..], 256, 1.0, k) as f32;
                } else {
                    coef[k] = fwd(&x, 512, 0.0, k) as f32;
                    coef[k + 128] = fwd(&x, 512, 0.0, k + 128) as f32;
                }
            }
            let mut y = [0.0f32; 512];
            d.imdct(&coef, short, &mut y);
            for n in 0..256 {
                let pcm = 2.0 * (y[n] + delay[n]);
                delay[n] = y[256 + n];
                if b > 0 {
                    assert!((pcm as f64 - sig[256 * b + n]).abs() < 1e-4, "block {b} sample {n}: {pcm} vs {}", sig[256 * b + n]);
                }
            }
        }
    }
}
