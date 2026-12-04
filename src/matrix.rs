//! The compiled play matrix: for every key of the manuals, which tonewheel
//! feeds which bus contact and at what level (taper, foldback, crosstalk).
//!
//! Extracted from a setBfree run built with `-DDEBUG_TONEGEN_OSC=1`
//! (`osc_runtime.txt`), tone generator model TG_91FB12, default configuration.

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub wheel: u8,
    pub bus: u8,
    pub gain: f32,
}

pub struct PlayMatrix {
    pub keys: Vec<Vec<Entry>>,
}

impl PlayMatrix {
    pub fn load() -> Self {
        let raw = include_str!("../assets/key_matrix.tsv");
        let mut keys: Vec<Vec<Entry>> = vec![Vec::new(); 160];
        for line in raw.lines() {
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            let mut it = line.split('\t');
            let key: usize = it.next().unwrap().parse().unwrap();
            let wheel: u8 = it.next().unwrap().parse().unwrap();
            let bus: u8 = it.next().unwrap().parse().unwrap();
            let gain: f64 = it.next().unwrap().parse().unwrap();
            keys[key].push(Entry { wheel, bus, gain: gain as f32 });
        }
        Self { keys }
    }
}
