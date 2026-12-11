//! Loudness per ITU-R BS.1770 / EBU R128 (K-weighting, 400 ms blocks, absolute and relative gates), for a
//! ReplayGain-style gain on songs that have no ReplayGain tags.

use std::path::Path;

/// ReplayGain 2.0's reference loudness.
pub const REFERENCE_LUFS: f64 = -18.0;

#[derive(Clone, Copy)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 3],
}

/// The K-weighting pre-filter (high shelf) and RLB high-pass for `rate`, as in libebur128.
fn k_weighting(rate: f64) -> [Biquad; 2] {
    let (f0, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
    let k = (std::f64::consts::PI * f0 / rate).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad {
        b: [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0],
        a: [1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
    };
    let (f0, q) = (38.13547087602444, 0.5003270373238773);
    let k = (std::f64::consts::PI * f0 / rate).tan();
    let a0 = 1.0 + k / q + k * k;
    let hp = Biquad { b: [1.0, -2.0, 1.0], a: [1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0] };
    [shelf, hp]
}

/// Streaming meter over interleaved stereo.
pub struct Meter {
    filters: [Biquad; 2],
    /// Per channel, per filter: the two delayed values (direct form II).
    state: [[[f64; 2]; 2]; 2],
    sub_len: usize,
    sub_pos: usize,
    sub_sum: f64,
    /// Mean square (channels summed) of each 100 ms piece.
    subs: Vec<f64>,
    pub peak: f32,
}

impl Meter {
    pub fn new(rate: u32) -> Self {
        Meter {
            filters: k_weighting(rate as f64),
            state: [[[0.0; 2]; 2]; 2],
            sub_len: (rate as usize / 10).max(1),
            sub_pos: 0,
            sub_sum: 0.0,
            subs: Vec::new(),
            peak: 0.0,
        }
    }

    pub fn push(&mut self, stereo: &[f32]) {
        for fr in stereo.chunks_exact(2) {
            for (ch, &x) in fr.iter().enumerate() {
                self.peak = self.peak.max(x.abs());
                let mut v = x as f64;
                for (f, st) in self.filters.iter().zip(self.state[ch].iter_mut()) {
                    let w = v - f.a[1] * st[0] - f.a[2] * st[1];
                    v = f.b[0] * w + f.b[1] * st[0] + f.b[2] * st[1];
                    *st = [w, st[0]];
                }
                self.sub_sum += v * v;
            }
            self.sub_pos += 1;
            if self.sub_pos == self.sub_len {
                self.subs.push(self.sub_sum / self.sub_len as f64);
                (self.sub_pos, self.sub_sum) = (0, 0.0);
            }
        }
    }

    /// Integrated loudness in LUFS; `None` for silence or under 400 ms of audio.
    pub fn integrated(&self) -> Option<f64> {
        let lufs = |z: f64| -0.691 + 10.0 * z.log10();
        let blocks: Vec<f64> = self.subs.windows(4).map(|w| w.iter().sum::<f64>() / 4.0).collect();
        let mean = |gate: f64| {
            let kept: Vec<f64> = blocks.iter().copied().filter(|&z| z > 0.0 && lufs(z) > gate).collect();
            (!kept.is_empty()).then(|| kept.iter().sum::<f64>() / kept.len() as f64)
        };
        let abs = mean(-70.0)?;
        mean(lufs(abs) - 10.0).map(lufs)
    }
}

/// For the library scan: `None` if the song already has ReplayGain tags (or can't be read), else its measured gain.
pub fn gain_if_untagged(path: &Path) -> Option<f32> {
    let d = crate::decode::Decoder::open(path).ok()?;
    if d.tags.rg_track.is_some() || d.tags.rg_album.is_some() {
        return None;
    }
    drop(d);
    measure_gain_db(path)
}

/// A song's ReplayGain-style gain in dB (to reach -18 LUFS), measured by decoding all of it.
pub fn measure_gain_db(path: &Path) -> Option<f32> {
    let mut d = crate::decode::Decoder::open(path).ok()?;
    let mut m = Meter::new(d.rate);
    while let Some(block) = d.next() {
        m.push(&block);
    }
    m.integrated().map(|l| (REFERENCE_LUFS - l) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: u32, secs: f32, dbfs: f32) -> Vec<f32> {
        let a = 10f32.powf(dbfs / 20.0);
        (0..(rate as f32 * secs) as usize).flat_map(|i| {
            let v = a * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / rate as f32).sin();
            [v, v]
        })
        .collect()
    }

    #[test]
    fn ebu_reference_tone_reads_minus_23() {
        // EBU Tech 3341 case 1: a 1 kHz stereo sine at -23 dBFS is -23 LUFS
        for rate in [44_100, 48_000] {
            let mut m = Meter::new(rate);
            m.push(&sine(rate, 20.0, -23.0));
            let l = m.integrated().unwrap();
            assert!((l + 23.0).abs() < 0.1, "{rate}: {l}");
        }
    }

    #[test]
    fn quiet_parts_are_gated_out() {
        // EBU case 3 style: -36, -23, -36 dBFS → the -36 parts fall under the relative gate
        let mut m = Meter::new(48_000);
        for (s, db) in [(10.0, -36.0), (60.0, -23.0), (10.0, -36.0)] {
            m.push(&sine(48_000, s, db));
        }
        assert!((m.integrated().unwrap() + 23.0).abs() < 0.1);
        assert_eq!(Meter::new(48_000).integrated(), None);
    }
}
