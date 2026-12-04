//! Everything between MIDI and the sound card.

use crate::engine::Organ;
use crate::leslie::Leslie;
use crate::overdrive::Preamp;
use crate::audio::Probe;
use crate::params::Params;
use crate::scanner::Scanner;
use std::sync::atomic::Ordering;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug)]
pub enum Event {
    On(u8, u8),
    Off(u8),
    AllOff,
}

pub type Queue = std::sync::Arc<Mutex<Vec<Event>>>;

pub struct Synth {
    pub organ: Organ,
    scanner: Scanner,
    preamp: Preamp,
    leslie: Leslie,
    params: std::sync::Arc<Params>,
    sr: f64,
    block_counter: u32,
    drive: f32,
    volume: f32,
    vib_setting: u32,
    rotary: u32,
    dc_l: f32,
    dc_r: f32,
    queue: Queue,
    probe: Option<std::sync::Arc<Probe>>,
}

impl Synth {
    pub fn new(sr: f64, params: std::sync::Arc<Params>, queue: Queue) -> Self {
        Self {
            organ: Organ::new(sr),
            scanner: Scanner::new(sr),
            preamp: Preamp::new(sr),
            leslie: Leslie::new(sr),
            params,
            sr,
            block_counter: 0,
            drive: 0.2,
            volume: 0.8,
            vib_setting: 99,
            rotary: 99,
            dc_l: 0.0,
            dc_r: 0.0,
            queue,
            probe: None,
        }
    }

    /// Snapshot the shared parameters; called once per block.
    fn refresh(&mut self) {
        self.organ.update_params(&self.params);
        let v = self.params.vibrato.load(Ordering::Relaxed);
        if v != self.vib_setting {
            self.scanner.set(v, self.sr);
            self.vib_setting = v;
        }
        self.drive = self.params.drive.load(Ordering::Relaxed) as f32 / 127.0;
        self.volume = (self.params.volume.load(Ordering::Relaxed) as f32 / 127.0).powf(1.6);
        self.rotary = self.params.rotary.load(Ordering::Relaxed);
    }

    pub fn note_on(&mut self, note: u8, vel: u8) {
        self.organ.note_on(note, vel);
    }

    pub fn note_off(&mut self, note: u8) {
        self.organ.note_off(note);
    }

    pub fn all_notes_off(&mut self) {
        self.organ.all_notes_off();
    }

    /// Render interleaved stereo.
    pub fn with_probe(mut self, probe: std::sync::Arc<Probe>) -> Self {
        self.probe = Some(probe);
        self
    }

    fn drain(&mut self) {
        let events: Vec<Event> = {
            match self.queue.try_lock() {
                Ok(mut q) => {
                    let v = q.clone();
                    q.clear();
                    v
                }
                Err(_) => Vec::new(),
            }
        };
        if std::env::var("B3_DEBUG").is_ok() && !events.is_empty() {
            eprintln!("drain {} events", events.len());
        }
        for ev in events {
            match ev {
                Event::On(n, v) => self.organ.note_on(n, v),
                Event::Off(n) => self.organ.note_off(n),
                Event::AllOff => self.organ.all_notes_off(),
            }
        }
    }

    pub fn process(&mut self, out: &mut [f32]) {
        self.drain();
        self.refresh();
        let frames = out.len() / 2;
        let mut mono = vec![0.0f32; frames];
        self.organ.process(&mut mono);
        for (i, m) in mono.iter().enumerate() {
            let pre = self.preamp.process(*m, self.drive);
            let sc = self.scanner.process(pre);
            let (l, r) = self.leslie.process(sc, self.rotary);
            let g = self.volume * 0.9;
            // DC blocker: the asymmetric tube stage leaves a small offset
            self.dc_l += 0.0004 * (l - self.dc_l);
            self.dc_r += 0.0004 * (r - self.dc_r);
            let lo = ((l - self.dc_l) * g).clamp(-1.0, 1.0);
            let ro = ((r - self.dc_r) * g).clamp(-1.0, 1.0);
            if let Some(p) = &self.probe {
                p.feed(lo, ro);
            }
            out[i * 2] = lo;
            out[i * 2 + 1] = ro;
        }
        self.block_counter = self.block_counter.wrapping_add(1);
    }
}
