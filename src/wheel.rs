//! One tonewheel: a periodic wavetable read by a phase accumulator.
//!
//! Design note (independent implementation): instead of picking an exact
//! integer loop length per wheel, the table is a fixed power-of-two size and
//! the phase is tracked in table samples with linear interpolation at the
//! readout. That keeps the CPU predictable, lets the tuning drift smoothly
//! (the real generator is gear-driven, not crystal-locked) and needs no
//! per-wheel bookkeeping.

use crate::tables;

const TABLE_BITS: usize = 12;
const TABLE_LEN: usize = 1 << TABLE_BITS;

pub struct Wheel {
    /// Nominal frequency in Hz at the current tuning.
    pub freq: f64,
    /// Phase increment in table samples per output sample.
    inc: f64,
    phase: f64,
    table: [f32; TABLE_LEN + 1],
}

/// Cheap deterministic noise, used for the one-bit dither that keeps the
/// table from quantising into audible buzz.
struct XorShift(u64);
impl XorShift {
    fn next(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 40) as f64 / 16777216.0
    }
}

impl Wheel {
    /// `harmonics[i]` is the amplitude of partial `i + 1`; the default
    /// instrument is a plain sine per wheel, the timbre comes from the
    /// drawbar network mixing nine wheels per key.
    pub fn new(wheel_nr: u32, tuning: f64, sr: f64, harmonics: &[f64]) -> Self {
        let freq = tables::wheel_frequency(wheel_nr, tuning);
        let amp_sum: f64 = harmonics.iter().map(|a| a.abs()).sum::<f64>().max(1e-12);
        let mut rng = XorShift(0x9E3779B97F4A7C15 ^ (wheel_nr as u64).wrapping_mul(0x2545F491));
        let mut table = [0.0f32; TABLE_LEN + 1];
        for (i, slot) in table.iter_mut().enumerate().take(TABLE_LEN) {
            let t = i as f64 / TABLE_LEN as f64;
            let mut s = 0.0;
            for (h, a) in harmonics.iter().enumerate() {
                let f = freq * (h + 1) as f64;
                if f >= sr * 0.5 {
                    continue;
                }
                s += a * (std::f64::consts::TAU * f * t).sin();
            }
            // one bit of dither under the LSB of the old 16-bit tables
            let dither = if rng.next() < 0.5 { 1.0 / 32767.0 } else { 0.0 };
            *slot = (s / amp_sum) as f32 + dither as f32;
        }
        table[TABLE_LEN] = table[0]; // guard sample for interpolation
        Self { freq, inc: freq * TABLE_LEN as f64 / sr, phase: 0.0, table }
    }

    /// Retune without rebuilding the table (motor speed / tuning drift).
    pub fn set_frequency(&mut self, hz: f64, sr: f64) {
        self.freq = hz;
        self.inc = hz * TABLE_LEN as f64 / sr;
    }

    #[inline]
    pub fn next(&mut self) -> f32 {
        let i = self.phase as usize;
        let frac = (self.phase - i as f64) as f32;
        let a = self.table[i];
        let b = self.table[i + 1];
        self.phase += self.inc;
        if self.phase >= TABLE_LEN as f64 {
            self.phase -= TABLE_LEN as f64;
        }
        a + (b - a) * frac
    }
}
