//! Tone generator, key contacts, key click and percussion.
//!
//! The generator runs free; the manuals only gate its output through the
//! contact matrix. Everything here is per-sample: one pass over 91 wheels, then
//! one pass over the keys that are sounding.

use crate::params::Params;
use crate::wheels::{Bank, WHEELS};
use crate::wiring::{Wiring, BARS};
use std::sync::atomic::Ordering;

/// Percussion taps the 4' (2nd harmonic) or 2 2/3' (3rd harmonic) contact.
const PERC_BAR_3RD: usize = 4;

struct Click {
    env: f32,
    decay: f32,
    seed: u32,
    prev: f32,
}

impl Click {
    const SILENT: Self = Self { env: 0.0, decay: 0.0, seed: 1, prev: 0.0 };
    #[inline]
    fn next(&mut self) -> f32 {
        if self.env <= 1e-5 {
            return 0.0;
        }
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        let n = (self.seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
        let hp = n - self.prev; // differentiate: a click is mostly HF
        self.prev = n;
        let out = hp * self.env;
        self.env *= self.decay;
        out
    }
}

pub struct Organ {
    pub bank: Bank,
    wiring: Wiring,
    sr: f64,
    env: [f32; 128],
    held: [bool; 128],
    sounding: Vec<u8>,
    held_count: u32,
    clicks: [Click; 8],
    perc_env: f32,
    perc_decay: f32,
    perc_wheel: usize,
    bar_gain: [f32; BARS],
    perc_on: bool,
    perc_3rd: bool,
    perc_soft: bool,
    perc_fast: bool,
}

impl Organ {
    pub fn new(sr: f64) -> Self {
        Self {
            bank: Bank::new(sr, 440.0),
            wiring: Wiring::load(),
            sr,
            env: [0.0; 128],
            held: [false; 128],
            sounding: Vec::with_capacity(32),
            held_count: 0,
            clicks: [Click::SILENT; 8],
            perc_env: 0.0,
            perc_decay: 0.0,
            perc_wheel: 1,
            bar_gain: [0.0; BARS],
            perc_on: false,
            perc_3rd: true,
            perc_soft: false,
            perc_fast: true,
        }
    }

    pub fn update_params(&mut self, p: &Params) {
        for i in 0..BARS {
            self.bar_gain[i] = p.bar_gain(i);
        }
        self.perc_on = p.perc_on.load(Ordering::Relaxed);
        self.perc_3rd = p.perc_third.load(Ordering::Relaxed);
        self.perc_soft = p.perc_soft.load(Ordering::Relaxed);
        self.perc_fast = p.perc_fast.load(Ordering::Relaxed);
        let tuning = p.tuning_mhz.load(Ordering::Relaxed) as f64 / 1000.0;
        self.bank.set_tuning(tuning);
    }

    pub fn note_on(&mut self, note: u8, velocity: u8) {
        let n = note as usize;
        if !self.held[n] {
            self.held[n] = true;
            // Only keys that actually exist on the manual count: a stray note
            // from a controller layer must not keep the percussion from
            // re-triggering for the rest of the session.
            if Wiring::key_of(note).is_some() {
                self.held_count += 1;
            }
            if !self.sounding.contains(&note) {
                self.sounding.push(note);
            }
        }
        let vel = (velocity as f32 / 127.0).max(0.2);
        let idx = (n + 1) % 8;
        self.clicks[idx] = Click {
            env: 0.55 * vel,
            decay: (-1.0 / (0.0045 * self.sr)).exp() as f32,
            seed: 0x9E37_79B9 ^ (n as u32).wrapping_mul(2_654_435_761),
            prev: 0.0,
        };
        // percussion: single-triggered, upper manual, taken from the key's
        // 4' or 2 2/3' contact
        if self.perc_on && self.held_count <= 1 && Wiring::key_of(note).is_some() {
            if let Some(key) = Wiring::key_of(note) {
                let c = self.wiring.contact(key, if self.perc_3rd { PERC_BAR_3RD } else { 3 });
                if c.wheel > 0 {
                    self.perc_wheel = c.wheel as usize;
                    // -60 dB in `secs`, i.e. a knock and not a pad
                    let secs = if self.perc_fast { 0.30 } else { 1.25 };
                    if std::env::var("B3_DEBUG").is_ok() {
                        eprintln!("perc: note {} key {} wheel {} env {:.2}", note, key, c.wheel,
                                  if self.perc_soft { 1.1 } else { 2.2 });
                    }
                    self.perc_env = if self.perc_soft { 1.1 } else { 2.2 };
                    self.perc_decay = ((0.001f64).ln() / (secs * self.sr)).exp() as f32;
                }
            }
        }
    }

    pub fn note_off(&mut self, note: u8) {
        let n = note as usize;
        if self.held[n] {
            self.held[n] = false;
            if Wiring::key_of(note).is_some() {
                self.held_count = self.held_count.saturating_sub(1);
            }
        }
        // The percussive tone lives on the key contacts: let go of the keys
        // and it stops, it does not ring on by itself.
        if self.held_count == 0 {
            self.perc_env = 0.0;
        }
        let idx = (n + 2) % 8;
        self.clicks[idx] = Click {
            env: 0.25,
            decay: (-1.0 / (0.003 * self.sr)).exp() as f32,
            seed: 0x85EB_CA6B ^ (n as u32).wrapping_mul(40503),
            prev: 0.0,
        };
    }

    pub fn all_notes_off(&mut self) {
        for n in 0..128 {
            self.held[n] = false;
        }
        self.held_count = 0;
    }

    pub fn process(&mut self, out: &mut [f32]) {
        let mut wv = [0.0f32; WHEELS];
        let attack = 1.0 - (-1.0 / (0.0030 * self.sr)).exp();
        let release = 1.0 - (-1.0 / (0.028 * self.sr)).exp();
        let atk = attack as f32;
        let rel = release as f32;

        for s in out.iter_mut() {
            self.bank.sample(&mut wv);
            let mut acc = 0.0f32;

            for idx in 0..self.sounding.len() {
                let note = self.sounding[idx] as usize;
                let target = if self.held[note] { 1.0 } else { 0.0 };
                let e = &mut self.env[note];
                let coef = if target > *e { atk } else { rel };
                *e += (target - *e) * coef;
                if *e < 1e-4 && target == 0.0 {
                    continue;
                }
                let Some(key) = Wiring::key_of(note as u8) else { continue };
                let mut level = 0.0f32;
                for bar in 0..BARS {
                    let bg = self.bar_gain[bar];
                    if bg <= 0.0 {
                        continue;
                    }
                    let c = self.wiring.contact(key, bar);
                    if c.wheel > 0 {
                        level += wv[c.wheel as usize - 1] * c.gain * bg;
                    }
                }
                for &(bus, wheel, gain) in &self.wiring.leak[key] {
                    let bg = self.bar_gain[bus as usize];
                    if bg > 0.0 {
                        level += wv[wheel as usize - 1] * gain * bg;
                    }
                }
                acc += level * *e;
            }

            if self.perc_env > 1e-4 && self.perc_wheel > 0 {
                acc += wv[self.perc_wheel - 1] * self.perc_env * 0.5;
                self.perc_env *= self.perc_decay;
            }
            for c in self.clicks.iter_mut() {
                acc += c.next() * 0.12;
            }
            *s = acc * 0.22;
        }
        self.sounding.retain(|&n| self.held[n as usize] || self.env[n as usize] > 1e-4);
    }
}
