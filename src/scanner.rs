//! Scanner vibrato / chorus.
//!
//! The real scanner is a rotating capacitor bank that reads a delay line at a
//! moving tap: the pitch bends as the tap moves. Here the tap is moved by a
//! sine at the scanner rate. V1..V3 are pure vibrato, C1..C3 mix dry signal
//! back in (the classic "chorus" positions).

/// Peak tap movement in milliseconds for V1, V2, V3.
const DEPTH_MS: [f64; 3] = [0.09, 0.17, 0.26];

pub struct Scanner {
    buf: Vec<f32>,
    mask: usize,
    wr: usize,
    phase: f64,
    inc: f64,
    base: f64,
    depth: f64,
    mix: f32,
    enabled: bool,
}

impl Scanner {
    pub fn new(sr: f64) -> Self {
        let size = ((sr * 0.02) as usize).next_power_of_two();
        Self {
            buf: vec![0.0; size],
            mask: size - 1,
            wr: 0,
            phase: 0.0,
            inc: std::f64::consts::TAU * 7.25 / sr,
            base: sr * 0.002,
            depth: 0.0,
            mix: 0.0,
            enabled: false,
        }
    }

    /// `setting`: 0 = off, 1..=3 = V1..V3, 4..=6 = C1..C3.
    pub fn set(&mut self, setting: u32, sr: f64) {
        self.enabled = setting > 0;
        if !self.enabled {
            self.depth = 0.0;
            self.mix = 0.0;
            return;
        }
        let idx = ((setting - 1) % 3) as usize;
        self.depth = DEPTH_MS[idx] * 1e-3 * sr;
        self.mix = if setting > 3 { 0.707 } else { 0.0 };
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.buf[self.wr] = x;
        if !self.enabled {
            self.wr = (self.wr + 1) & self.mask;
            return x;
        }
        self.phase += self.inc;
        if self.phase >= std::f64::consts::TAU {
            self.phase -= std::f64::consts::TAU;
        }
        let delay = self.base + self.depth * self.phase.sin();
        let pos = self.wr as f64 - delay;
        let pos = if pos < 0.0 { pos + self.buf.len() as f64 } else { pos };
        let i0 = pos as usize & self.mask;
        let i1 = (i0 + 1) & self.mask;
        let frac = (pos - pos.floor()) as f32;
        let wet = self.buf[i0] + (self.buf[i1] - self.buf[i0]) * frac;
        self.wr = (self.wr + 1) & self.mask;
        if self.mix > 0.0 {
            x * self.mix + wet * (1.0 - self.mix)
        } else {
            wet
        }
    }
}
