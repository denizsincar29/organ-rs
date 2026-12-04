//! Shared state between the audio callback, the MIDI thread and the REPL.
//! Plain atomics: the audio thread never locks and never allocates.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub const BARS: usize = 9;
pub const SPEEDS: u8 = 3; // 0 brake, 1 slow, 2 fast

pub struct Params {
    /// Drawbar positions 0..=8, 16' first.
    pub bars: [AtomicU32; BARS],
    /// 0 = brake, 1 = slow, 2 = fast.
    pub rotary: AtomicU32,
    /// Master volume 0..=127 (MIDI-style).
    pub volume: AtomicU32,
    /// Overdrive amount 0..=127.
    pub drive: AtomicU32,
    /// Percussion on/off, and its character.
    pub perc_on: AtomicBool,
    pub perc_third: AtomicBool,
    pub perc_soft: AtomicBool,
    pub perc_fast: AtomicBool,
    /// Scanner: 0 = off, 1..=3 = V1..V3, 4..=6 = C1..C3.
    pub vibrato: AtomicU32,
    /// Tuning in millihertz (Hz * 1000).
    pub tuning_mhz: AtomicU32,
}

impl Params {
    pub fn new() -> Self {
        let p = Self {
            bars: Default::default(),
            rotary: AtomicU32::new(1),
            volume: AtomicU32::new(100),
            drive: AtomicU32::new(18),
            perc_on: AtomicBool::new(true),
            perc_third: AtomicBool::new(true),
            perc_soft: AtomicBool::new(false),
            perc_fast: AtomicBool::new(true),
            vibrato: AtomicU32::new(6),
            tuning_mhz: AtomicU32::new(440_000),
        };
        p.set_bars("888000000").unwrap();
        p
    }

    pub fn set_bars(&self, s: &str) -> Result<(), String> {
        let digits: Vec<u8> = s
            .chars()
            .filter(|c| c.is_ascii_digit())
            .map(|c| c as u8 - b'0')
            .collect();
        if digits.len() != 9 || digits.iter().any(|&d| d > 8) {
            return Err(format!("нужно 9 цифр 0..8, а не {s:?}"));
        }
        for (i, d) in digits.iter().enumerate() {
            self.bars[i].store(*d as u32, Ordering::Relaxed);
        }
        Ok(())
    }

    pub fn bar(&self, i: usize) -> u32 {
        self.bars[i].load(Ordering::Relaxed)
    }

    /// Linear-in-position taper with a slight perceptual curve.
    pub fn bar_gain(&self, i: usize) -> f32 {
        let p = self.bar(i) as f32 / 8.0;
        p.powf(1.35)
    }

    pub fn bars_string(&self) -> String {
        (0..BARS).map(|i| char::from(b'0' + self.bar(i) as u8)).collect()
    }
}
