//! Tone generator + key contacts + percussion, i.e. everything before the
//! preamp. The bus layout is the B3 one: nine contacts per manual, one per
//! drawbar foot, each contact wired to a wheel an exact number of semitones
//! away from the played note.

use crate::params::Params;
use crate::wheels::{Bank, WHEELS};
use std::sync::atomic::Ordering;

/// Drawbar foot -> semitone offset from the played note (8' = unison).
pub const BAR_OFFSET: [i32; 9] = [-12, 7, 0, 12, 19, 24, 28, 31, 36];
pub const BARS: usize = 9;

/// Key-contact taper: the upper half of the generator is progressively
/// attenuated, which is why the top drawbars sound softer than the bottom ones.
#[inline]
fn taper(wheel: i32) -> f32 {
    10f32.powf(-0.0035 * (wheel - 1) as f32)
}

/// Fold a wheel number into 1..=91 the way the manual's wiring does: run off
/// the top or bottom of the generator and you land an octave lower/higher.
#[inline]
pub fn fold(mut w: i32) -> usize {
    while w < 1 {
        w += 12;
    }
    while w > 91 {
        w -= 12;
    }
    w as usize
}

struct Click {
    env: f32,
    decay: f32,
    seed: u32,
    prev: f32,
}

impl Click {
    fn silent() -> Self {
        Self { env: 0.0, decay: 0.0, seed: 1, prev: 0.0 }
    }
    #[inline]
    fn next(&mut self) -> f32 {
        if self.env <= 1e-5 {
            return 0.0;
        }
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        let n = (self.seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
        // differentiate white noise -> highpassed click
        let hp = n - self.prev;
        self.prev = n;
        let out = hp * self.env;
        self.env *= self.decay;
        out
    }
}

pub struct Organ {
    pub bank: Bank,
    sr: f64,
    /// Per-key amplitude envelope and pressed state.
    env: [f32; 128],
    held: [bool; 128],
    /// Held key count, for percussion single-trigger.
    held_count: u32,
    /// Notes that are still sounding (held, or ringing out their release).
    sounding: Vec<u8>,
    clicks: [Click; 8],
    perc_env: f32,
    perc_wheel: usize,
    perc_decay: f32,
    // parameters snapshotted per block
    bar_gain: [f32; BARS],
    perc_on: bool,
    perc_third: bool,
    perc_soft: bool,
    perc_fast: bool,
}

impl Organ {
    pub fn new(sr: f64) -> Self {
        Self {
            bank: Bank::new(sr, 440.0),
            sr,
            env: [0.0; 128],
            held: [false; 128],
            held_count: 0,
            sounding: Vec::with_capacity(32),
            clicks: std::array::from_fn(|_| Click::silent()),
            perc_env: 0.0,
            perc_wheel: 0,
            perc_decay: 0.9999,
            bar_gain: [0.0; BARS],
            perc_on: false,
            perc_third: true,
            perc_soft: false,
            perc_fast: true,
        }
    }

    pub fn update_params(&mut self, p: &Params) {
        for i in 0..BARS {
            self.bar_gain[i] = p.bar_gain(i);
        }
        self.perc_on = p.perc_on.load(Ordering::Relaxed);
        self.perc_third = p.perc_third.load(Ordering::Relaxed);
        self.perc_soft = p.perc_soft.load(Ordering::Relaxed);
        self.perc_fast = p.perc_fast.load(Ordering::Relaxed);
        let tuning = p.tuning_mhz.load(Ordering::Relaxed) as f64 / 1000.0;
        self.bank.set_tuning(tuning);
    }

    pub fn note_on(&mut self, note: u8, velocity: u8) {
        let n = note as usize;
        if n > 127 {
            return;
        }
        if !self.held[n] {
            self.held[n] = true;
            self.held_count += 1;
            if !self.sounding.contains(&(n as u8)) {
                self.sounding.push(n as u8);
            }
        }
        // key click: a short burst of highpassed noise, louder on hard hits
        let idx = (n + 1) % self.clicks.len();
        let vel = (velocity as f32 / 127.0).max(0.15);
        self.clicks[idx] = Click {
            env: 0.5 * vel,
            decay: (-1.0 / (0.0045 * self.sr)).exp() as f32,
            seed: 0x9E37_79B9 ^ (n as u32).wrapping_mul(2654435761),
            prev: 0.0,
        };
        // percussion: single trigger, taken from the 4' or 2 2/3' contact of
        // the key that started the phrase
        if self.perc_on && self.held_count <= 1 {
            let off = if self.perc_third { BAR_OFFSET[4] } else { BAR_OFFSET[3] };
            self.perc_wheel = fold(n as i32 - 23 + off);
            let secs = if self.perc_fast { 0.38 } else { 1.6 };
            self.perc_env = if self.perc_soft { 0.35 } else { 0.7 };
            self.perc_decay = (-1.0 / (secs * self.sr)).exp() as f32;
        }
    }

    pub fn note_off(&mut self, note: u8) {
        let n = note as usize;
        if n > 127 {
            return;
        }
        if self.held[n] {
            self.held[n] = false;
            self.held_count = self.held_count.saturating_sub(1);
        }
        let idx = (n + 2) % self.clicks.len();
        self.clicks[idx] = Click {
            env: 0.22,
            decay: (-1.0 / (0.003 * self.sr)).exp() as f32,
            seed: 0x85EB_CA6B ^ (n as u32).wrapping_mul(40503),
            prev: 0.0,
        };
    }

    pub fn all_notes_off(&mut self) {
        for n in 0..128 {
            if self.held[n] {
                self.held[n] = false;
            }
        }
        self.held_count = 0;
    }

    /// Render one block into `out` (mono).
    pub fn process(&mut self, out: &mut [f32]) {
        let mut wv = [0.0f32; WHEELS];
        let attack = 1.0 - (-1.0 / (0.0025 * self.sr)).exp();
        let release = 1.0 - (-1.0 / (0.030 * self.sr)).exp();
        for s in out.iter_mut() {
            self.bank.sample(&mut wv);
            let mut acc = 0.0f32;
            for idx in 0..self.sounding.len() {
                let k = self.sounding[idx] as usize;
                let target = if self.held[k] { 1.0f32 } else { 0.0f32 };
                let e = &mut self.env[k];
                let coef = if target > *e { attack } else { release };
                *e += (target - *e) * coef as f32;
                if *e < 1e-4 && target == 0.0 {
                    continue;
                }
                let mut key = 0.0;
                for bar in 0..BARS {
                    if self.bar_gain[bar] <= 0.0 {
                        continue;
                    }
                    let w = fold(k as i32 - 23 + BAR_OFFSET[bar]);
                    key += wv[w - 1] * taper(w as i32) * self.bar_gain[bar];
                }
                acc += key * *e;
            }
            // percussion runs through the same scanner/leslie path
            if self.perc_env > 1e-4 {
                acc += wv[self.perc_wheel - 1] * taper(self.perc_wheel as i32) * self.perc_env * 1.4;
                self.perc_env *= self.perc_decay;
            }
            for c in self.clicks.iter_mut() {
                acc += c.next() * 0.10;
            }
            *s = acc * 0.42;
        }
        self.sounding
            .retain(|&k| self.held[k as usize] || self.env[k as usize] > 1e-4);
    }
}
