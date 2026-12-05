//! The tone generator: 91 free-running wheels.
//!
//! Every wheel is a periodic table read by its own phase accumulator, so the
//! generator never needs to be "restarted" and the wheels beat against each
//! other exactly like a gear-driven bank (the tuning is intentionally not
//! crystal-locked: `drift` detunes each wheel by a fraction of a cent).

use crate::tables;

const TABLE_BITS: usize = 12;
const TABLE_LEN: usize = 1 << TABLE_BITS;
pub const WHEELS: usize = 91;

pub struct Bank {
    inc: [f64; WHEELS],
    phase: [f64; WHEELS],
    table: Box<[f32]>,
    sr: f64,
}

impl Bank {
    /// `tuning`: A4 in Hz. Each wheel gets its gear frequency, plus a tiny
    /// deterministic detune so the bank beats like the real thing.
    pub fn new(sr: f64, tuning: f64) -> Self {
        let mut table = vec![0.0f32; TABLE_LEN * WHEELS];
        let mut inc = [0.0; WHEELS];
        for w in 1..=WHEELS {
            let base = tables::wheel_frequency(w as u32, tuning);
            // ±0.35 cent spread, deterministic per wheel
            let detune = 2f64.powf(((hash(w) % 1000) as f64 / 1000.0 - 0.5) * 0.0007 / 12.0);
            let f = base * detune;
            inc[w - 1] = f * TABLE_LEN as f64 / sr;
            // A real wheel is not a pure sine: the magnet/coil geometry puts
            // a measurable 2nd harmonic in, less 3rd, and each wheel in the
            // bank is a bit different, which is what makes chords shimmer.
            let r = (hash(w) % 1000) as f64 / 1000.0;
            // A tonewheel is a very pure sine: the character of the
            // instrument does not come from wheel harmonics but from the
            // contacts, the scanner and the cabinet.
            let h2 = 0.006 + 0.004 * r;
            let h3 = 0.0015 + 0.0020 * (1.0 - r);
            let slot = &mut table[(w - 1) * TABLE_LEN..w * TABLE_LEN];
            for (i, s) in slot.iter_mut().enumerate() {
                let t = i as f64 / TABLE_LEN as f64;
                let ph = std::f64::consts::TAU * t;
                *s = (ph.sin()
                    + h2 * (2.0 * ph).sin()
                    + h3 * (3.0 * ph).sin()
                    + 0.0005 * (4.0 * ph).sin()) as f32;
            }
            // normalise so all wheels carry the same RMS
            let norm = 1.0 / (1.0 + (h2 * h2) / 4.0 + (h3 * h3) / 9.0).sqrt();
            for s in slot.iter_mut() {
                *s *= norm as f32;
            }
        }
        Self { inc, phase: [0.0; WHEELS], table: table.into_boxed_slice(), sr }
    }

    pub fn set_tuning(&mut self, tuning: f64) {
        for w in 1..=WHEELS {
            let base = tables::wheel_frequency(w as u32, tuning);
            let detune = 2f64.powf(((hash(w) % 1000) as f64 / 1000.0 - 0.5) * 0.0007 / 12.0);
            self.inc[w - 1] = base * detune * TABLE_LEN as f64 / self.sr;
        }
    }

    /// Fill `out` with the current value of every wheel.
    #[inline]
    pub fn sample(&mut self, out: &mut [f32; WHEELS]) {
        for w in 0..WHEELS {
            let ph = self.phase[w];
            let i = ph as usize;
            let frac = (ph - i as f64) as f32;
            let base = w * TABLE_LEN;
            let a = self.table[base + i];
            let b = self.table[base + ((i + 1) & (TABLE_LEN - 1))];
            out[w] = a + (b - a) * frac;
            let mut p = ph + self.inc[w];
            if p >= TABLE_LEN as f64 {
                p -= TABLE_LEN as f64;
            }
            self.phase[w] = p;
        }
    }
}

fn hash(w: usize) -> u64 {
    let mut x = (w as u64).wrapping_mul(0x9E3779B97F4A7C15);
    x ^= x >> 29;
    x.wrapping_mul(0xBF58476D1CE4E5B9)
}
