//! Model data of the 60 Hz tone generator.
//!
//! The gear pairs are the documented tooth counts of the Hammond generator's
//! synchronous motor drive (service documentation); everything else follows
//! from them arithmetically.

/// Gear ratios of a 60 Hz tone generator, one pair per semitone (C .. B).
pub const GEARS60: [(f64, f64); 12] = [
    (85.0, 104.0), // c
    (71.0, 82.0),  // c#
    (67.0, 73.0),  // d
    (35.0, 36.0),  // d#
    (69.0, 67.0),  // e
    (12.0, 11.0),  // f
    (37.0, 32.0),  // f#
    (49.0, 40.0),  // g
    (48.0, 37.0),  // g#
    (11.0, 8.0),   // a
    (67.0, 46.0),  // a#
    (54.0, 35.0),  // h
];

/// Frequency of tone generator `i` (1..=91) before tuning correction.
///
/// Wheel 1 is C2 at 32.7 Hz; `tuning` scales the whole generator
/// (A4 = 440 Hz nominal), exactly as `initOscillators()` does in setBfree.
pub fn wheel_frequency(i: u32, tuning: f64) -> f64 {
    let freq_nr = i as i32 - 1;
    let note = freq_nr.rem_euclid(12) as usize;
    let octave = freq_nr.div_euclid(12);
    let mut teeth = 2f64.powi(octave + 1);
    let mut select = note;
    if freq_nr >= 84 {
        select += 5;
        teeth = 192.0;
    }
    let (a, b) = GEARS60[select % 12];
    (20.0 * teeth * a) / b * (tuning / 440.0)
}
