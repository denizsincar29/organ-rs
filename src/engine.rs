//! Tone generator runtime: free-running wheels mixed into 27 key contacts.

use crate::matrix::PlayMatrix;
use crate::wheel::Wheel;

pub const BUSES: usize = 27;
pub const MAX_KEYS: usize = 160;

/// Master gain matching setBfree's `outputLevelTrim` * swell pedal, calibrated
/// against the reference render.
pub const OUTPUT_TRIM: f32 = 0.07 * 0.07;

pub struct Organ {
    pub sr: f64,
    pub tuning: f64,
    wheels: Vec<Wheel>,
    matrix: PlayMatrix,
    drawbar: [f32; BUSES],
    active: [bool; MAX_KEYS],
    bus: [f32; BUSES],
}

impl Organ {
    pub fn new(sr: f64, tuning: f64) -> Self {
        let mut wheels = Vec::with_capacity(92);
        for i in 1..=91 {
            wheels.push(Wheel::new(i, tuning, sr, 0.001, &[1.0]));
        }
        Self {
            sr,
            tuning,
            wheels,
            matrix: PlayMatrix::load(),
            drawbar: [0.0; BUSES],
            active: [false; MAX_KEYS],
            bus: [0.0; BUSES],
        }
    }

    /// `upper` is nine drawbar positions 0..=8, 16' first.
    pub fn set_upper_drawbars(&mut self, upper: &[u8; 9]) {
        for (i, &v) in upper.iter().enumerate() {
            self.drawbar[i] = v as f32 / 8.0;
        }
    }

    pub fn key_on(&mut self, key: usize) {
        if key < MAX_KEYS {
            self.active[key] = true;
        }
    }

    pub fn key_off(&mut self, key: usize) {
        if key < MAX_KEYS {
            self.active[key] = false;
        }
    }

    pub fn process(&mut self, out: &mut [f32]) {
        // The tone generator free-runs: every wheel advances exactly once per
        // sample, and its current value is distributed to the key contacts.
        let mut wv = [0.0f32; 92];
        for sample in out.iter_mut() {
            for (i, w) in self.wheels.iter_mut().enumerate() {
                wv[i + 1] = w.next();
            }
            self.bus = [0.0; BUSES];
            for key in 0..MAX_KEYS {
                if !self.active[key] {
                    continue;
                }
                for e in &self.matrix.keys[key] {
                    self.bus[e.bus as usize] += wv[e.wheel as usize] * e.gain;
                }
            }
            let mut acc = 0.0;
            for b in 0..BUSES {
                acc += self.bus[b] * self.drawbar[b];
            }
            *sample = acc * OUTPUT_TRIM;
        }
    }
}
