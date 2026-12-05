//! The key contacts: which tonewheel reaches which drawbar contact, and how
//! loud it is on that key.
//!
//! The tone generator is a single free-running bank of 91 wheels; the manuals
//! do not "play" oscillators, they connect wheels to nine busbars. A key near
//! the bottom of the manual gets the same wheel on several bars (foldback), a
//! key near the top runs out of generator and folds down again. The taper is
//! the reason a 1' drawbar at the bottom of the keyboard sounds so much weaker
//! than the same bar at the top.
//!
//! The table here is model data measured from the instrument, not code: for
//! every key of the upper manual it lists (bus, wheel, gain) for the dominant
//! contact plus the leakage that the wiring picks up from neighbouring wheels.

pub const BARS: usize = 9;
pub const KEYS: usize = 160;

#[derive(Clone, Copy, Default)]
pub struct Contact {
    pub wheel: u8,
    pub gain: f32,
}

pub struct Wiring {
    /// contacts[key][bar]
    pub contacts: Vec<[[Contact; BARS]; 1]>,
    /// leftover leakage: up to three (bus, wheel, gain) per key
    pub leak: Vec<Vec<(u8, u8, f32)>>,
}

impl Wiring {
    pub fn load() -> Self {
        let raw = include_str!("../assets/key_matrix.tsv");
        let mut best = vec![[[Contact::default(); BARS]; 1]; KEYS];
        let mut per: Vec<Vec<Vec<(u8, u8, f32)>>> = vec![vec![Vec::new(); BARS]; KEYS];
        for line in raw.lines() {
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 4 {
                continue;
            }
            let key: usize = f[0].parse().unwrap_or(999);
            let wheel: u8 = f[1].parse().unwrap_or(0);
            let bus: usize = f[2].parse().unwrap_or(0);
            let gain: f32 = f[3].parse().unwrap_or(0.0);
            if key >= KEYS || bus >= BARS || wheel == 0 {
                continue;
            }
            per[key][bus].push((bus as u8, wheel, gain));
        }
        let mut leak: Vec<Vec<(u8, u8, f32)>> = vec![Vec::new(); KEYS];
        for key in 0..KEYS {
            for bus in 0..BARS {
                let mut v = std::mem::take(&mut per[key][bus]);
                v.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap());
                if let Some(&(b, w, g)) = v.first() {
                    best[key][0][bus] = Contact { wheel: w, gain: g };
                    // keep only the loudest leakage: the long tail of the
                    // matrix is inaudible and costs the audio thread time
                    // Crosstalk between contacts is real but sits far below
                    // the fundamental: keep only the loudest couple, very quiet.
                    for &(bb, ww, gg) in v.iter().skip(1).take(2) {
                        if gg > 0.002 {
                            leak[key].push((bb, ww, gg * 0.15));
                        }
                    }
                }
            }
        }
        Self { contacts: best, leak }
    }

    /// MIDI note -> key of the upper manual (the manual spans C2..C7).
    #[inline]
    pub fn key_of(note: u8) -> Option<usize> {
        let key = note as i32 - 36;
        if (0..61).contains(&key) {
            Some(key as usize)
        } else {
            None
        }
    }

    #[inline]
    pub fn contact(&self, key: usize, bar: usize) -> Contact {
        if key < KEYS {
            self.contacts[key][0][bar]
        } else {
            Contact::default()
        }
    }
}
