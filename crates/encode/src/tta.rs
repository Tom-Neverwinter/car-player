//! TTA's adaptive filter and Rice coder state, shared by the decoder (player-core) and the encoder.

#[derive(Clone, Copy)]
pub struct TtaFilter {
    round: i32,
    shift: u32,
    error: i32,
    qm: [i32; 8],
    dx: [i32; 8],
    dl: [i32; 8],
}

impl TtaFilter {
    pub fn new(bits: u16) -> Self {
        let shift = match bits {
            1..=8 => 10,
            9..=16 => 9,
            _ => 10,
        };
        Self {
            round: 1 << (shift - 1),
            shift,
            error: 0,
            qm: [0; 8],
            dx: [0; 8],
            dl: [0; 8],
        }
    }

    fn step_weights(&mut self) -> i32 {
        if self.error < 0 {
            for i in 0..8 {
                self.qm[i] -= self.dx[i];
            }
        } else if self.error > 0 {
            for i in 0..8 {
                self.qm[i] += self.dx[i];
            }
        }
        let mut sum = self.round;
        for i in 0..8 {
            sum = sum.wrapping_add(self.dl[i].wrapping_mul(self.qm[i]));
        }
        sum
    }

    fn push_sample(&mut self, out: i32) {
        self.dx[0] = self.dx[1];
        self.dx[1] = self.dx[2];
        self.dx[2] = self.dx[3];
        self.dx[3] = self.dx[4];
        self.dl[0] = self.dl[1];
        self.dl[1] = self.dl[2];
        self.dl[2] = self.dl[3];
        self.dl[3] = self.dl[4];

        self.dx[4] = (self.dl[4] >> 30) | 1;
        self.dx[5] = ((self.dl[5] >> 30) | 2) & !1;
        self.dx[6] = ((self.dl[6] >> 30) | 2) & !1;
        self.dx[7] = ((self.dl[7] >> 30) | 4) & !3;

        self.dl[4] = -self.dl[5];
        self.dl[5] = -self.dl[6];
        self.dl[6] = out.wrapping_sub(self.dl[7]);
        self.dl[7] = out;
        self.dl[5] = self.dl[5].wrapping_add(self.dl[6]);
        self.dl[4] = self.dl[4].wrapping_add(self.dl[5]);
    }

    pub fn decode(&mut self, v: i32) -> i32 {
        let sum = self.step_weights();
        self.error = v;
        let out = v.wrapping_add(sum >> self.shift);
        self.push_sample(out);
        out
    }

    pub fn encode(&mut self, out: i32) -> i32 {
        let sum = self.step_weights();
        let v = out.wrapping_sub(sum >> self.shift);
        self.error = v;
        self.push_sample(out);
        v
    }
}

#[derive(Clone, Copy)]
pub struct TtaRice {
    pub k0: u32,
    pub k1: u32,
    pub sum0: u32,
    pub sum1: u32,
}

impl TtaRice {
    pub fn new() -> Self {
        Self { k0: 10, k1: 10, sum0: 1 << 14, sum1: 1 << 14 }
    }
}

impl Default for TtaRice {
    fn default() -> Self {
        Self::new()
    }
}
