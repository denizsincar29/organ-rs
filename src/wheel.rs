//! One tonewheel: a band-limited periodic wavetable whose length is chosen so
//! that the loop closes exactly on a sample boundary (setBfree `fitWave()`).

use crate::tables;

pub struct Wheel {
    pub freq: f64,
    pub table: Vec<f32>,
    pub pos: usize,
}

/// Number of samples that make `hz` repeat with the least mismatch.
fn fit_wave(hz: f64, precision: f64, min_samples: usize, max_samples: usize, sr: f64) -> usize {
    let min_waves = ((hz * min_samples as f64) / sr).ceil() as i64;
    let max_waves = ((hz * max_samples as f64) / sr).floor() as i64;
    let mut min_err = 99999.9;
    let mut min_spn = 0.0;
    for waves in min_waves..=max_waves.max(min_waves) {
        let nws = (sr * waves as f64) / hz;
        let spn = nws.round();
        let err = (nws - spn).abs();
        if err < min_err {
            min_err = err;
            min_spn = spn;
        }
        if err < precision {
            break;
        }
    }
    assert!(min_spn > 0.0, "no wave length found for {hz} Hz");
    min_spn as usize
}

struct XorShift(u64);
impl XorShift {
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 40) as f32 / 16777216.0
    }
}

impl Wheel {
    /// `harmonics[i]` is the amplitude of partial `i + 1` (default: fundamental
    /// only, like setBfree's built-in `wheel_Harmonics`).
    pub fn new(wheel_nr: u32, tuning: f64, sr: f64, precision: f64, harmonics: &[f64]) -> Self {
        let freq = tables::wheel_frequency(wheel_nr, tuning);
        let len = fit_wave(freq, precision, 3 * 200, ((sr / 48000.0).ceil() * 4096.0) as usize, sr);
        let amp_sum: f64 = harmonics.iter().map(|a| a.abs()).sum();
        let u = 1.0 / amp_sum;
        let mut rng = XorShift(0x2545F4914F6CDD1D ^ wheel_nr as u64);
        let mut table = Vec::with_capacity(len);
        for i in 0..len {
            let mut s = 0.0;
            for (h, a) in harmonics.iter().enumerate() {
                let pl_hz = freq * (h + 1) as f64;
                if pl_hz >= sr * 0.5 {
                    continue;
                }
                let phase = (pl_hz * std::f64::consts::TAU * i as f64) / sr;
                s += a * phase.sin();
            }
            // setBfree adds one bit of dither to diffuse quantisation artefacts.
            let dither = if rng.next() < 0.5 { 1.0 / 32767.0 } else { 0.0 };
            table.push((u * s) as f32 + dither);
        }
        Self { freq, table, pos: 0 }
    }

    #[inline]
    pub fn next(&mut self) -> f32 {
        let v = self.table[self.pos];
        self.pos += 1;
        if self.pos == self.table.len() {
            self.pos = 0;
        }
        v
    }
}
