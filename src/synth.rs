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
    scratch: Vec<f32>,
    events: Vec<Event>,
    last_block: Option<std::time::Instant>,
    max_gap_us: u32,
    max_work_us: u32,
    blocks: u32,
    pub dry: bool,
    xruns: u32,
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
            scratch: Vec::new(),
            events: Vec::with_capacity(64),
            last_block: None,
            max_gap_us: 0,
            max_work_us: 0,
            blocks: 0,
            dry: false,
            xruns: 0,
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
        // no allocation in the audio thread: swap the queue into our own buffer
        let mut events = std::mem::take(&mut self.events);
        events.clear();
        if let Ok(mut q) = self.queue.try_lock() {
            events.extend_from_slice(&q);
            q.clear();
        }
        if std::env::var("B3_DEBUG").is_ok() && !events.is_empty() {
            eprintln!("drain {} events", events.len());
        }
        for i in 0..events.len() {
            match events[i] {
                Event::On(n, v) => self.organ.note_on(n, v),
                Event::Off(n) => self.organ.note_off(n),
                Event::AllOff => self.organ.all_notes_off(),
            }
        }
        self.events = events;
    }

    pub fn process(&mut self, out: &mut [f32]) {
        let now = std::time::Instant::now();
        self.blocks += 1;
        if let Some(prev) = self.last_block {
            let gap = now.duration_since(prev).as_micros() as u32;
            if gap > self.max_gap_us {
                self.max_gap_us = gap;
            }
        }
        self.last_block = Some(now);
        self.drain();
        self.refresh();
        let frames = out.len() / 2;

        // the audio thread never allocates: the scratch buffer is reused
        let mut mono = std::mem::take(&mut self.scratch);
        if mono.len() != frames {
            mono.resize(frames, 0.0);
        }
        let t0 = std::time::Instant::now();
        self.organ.process(&mut mono);
        let organ_us = t0.elapsed().as_micros() as u32;

        let g = self.volume * 0.9;
        let drive = self.drive;
        let rotary = self.rotary;
        for (i, m) in mono.iter().enumerate() {
            if self.dry {
                let v = (*m * g).clamp(-1.0, 1.0);
                out[i * 2] = v;
                out[i * 2 + 1] = v;
                continue;
            }
            let pre = self.preamp.process(*m, drive);
            let sc = self.scanner.process(pre);
            let (l, r) = self.leslie.process(sc, rotary);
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
        self.scratch = mono;
        let work = now.elapsed().as_micros() as u32;
        if work > self.max_work_us {
            self.max_work_us = work;
        }
        if self.blocks % 200 == 0 {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("/tmp/b3.perf.log")
            {
                let _ = writeln!(
                    f,
                    "blocks {}: nominal {:.2} ms, worst work {} us, worst gap {} us",
                    self.blocks,
                    frames as f64 * 1000.0 / self.sr,
                    self.max_work_us,
                    self.max_gap_us
                );
            }
            self.max_gap_us = 0;
            self.max_work_us = 0;
        }
        self.block_counter = self.block_counter.wrapping_add(1);

        // a block that takes longer than 70% of its own duration will underrun
        let budget_us = (frames as f64 * 1e6 / self.sr) as u32;
        if organ_us * 10 > budget_us * 7 {
            self.xruns += 1;
            if self.xruns % 50 == 1 {
                // never do blocking IO per block: one line every 50 slow blocks
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open("/tmp/b3.perf.log")
                {
                    let _ = writeln!(
                        f,
                        "slow block {} us of {} us budget ({} total)",
                        organ_us, budget_us, self.xruns
                    );
                }
            }
        }
    }
}
