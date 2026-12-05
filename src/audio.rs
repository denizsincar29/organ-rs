//! cpal output: system default device, or one picked by name.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, StreamConfig};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::synth::Synth;

/// Denormals are poison in a feedback DSP chain: the filter states decay into
/// the denormal range and the CPU falls off a cliff exactly when the organ is
/// quiet, which shows up as periodic crackle. FTZ/DAZ makes those numbers
/// zero instead of slow.
#[inline]
pub fn enable_ftz() {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        use std::arch::x86_64::{_mm_getcsr, _mm_setcsr};
        const FTZ: u32 = 0x8000;
        const DAZ: u32 = 0x0040;
        let csr = _mm_getcsr();
        _mm_setcsr(csr | FTZ | DAZ);
    }
}

/// Period we ask for, in frames. Small = playable latency; if the device
/// refuses it we fall back to whatever the server suggests.
static WANT_BUFFER: AtomicU32 = AtomicU32::new(512);

pub fn set_buffer(frames: u32) {
    // 0 = let the server choose the period (still low-latency via PIPEWIRE_LATENCY)
    WANT_BUFFER.store(frames, Ordering::Relaxed);
}

/// Level meter, so `--selftest` can prove sound is actually flowing.
#[derive(Default)]
pub struct Probe {
    peak: AtomicU64,
    sum_sq: AtomicU64,
    frames: AtomicU64,
}

impl Probe {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }
    pub fn reset(&self) {
        self.peak.store(0, Ordering::Relaxed);
        self.sum_sq.store(0, Ordering::Relaxed);
        self.frames.store(0, Ordering::Relaxed);
    }
    pub fn feed(&self, l: f32, r: f32) {
        let m = l.abs().max(r.abs());
        if m > f32::from_bits(self.peak.load(Ordering::Relaxed) as u32) {
            self.peak.store(m.to_bits() as u64, Ordering::Relaxed);
        }
        let e = (0.5 * (l * l + r * r) as f64 * 1e9) as u64;
        self.sum_sq.fetch_add(e, Ordering::Relaxed);
        self.frames.fetch_add(1, Ordering::Relaxed);
    }
    pub fn report(&self) -> (f32, f32) {
        let peak = f32::from_bits(self.peak.load(Ordering::Relaxed) as u32);
        let sum = self.sum_sq.load(Ordering::Relaxed) as f64 * 1e-9;
        let n = self.frames.load(Ordering::Relaxed).max(1) as f64;
        (peak, (sum / n).sqrt() as f32)
    }
}

pub fn list_devices() -> Vec<String> {
    let host = cpal::default_host();
    let mut out = Vec::new();
    let def = host.default_output_device().and_then(|d| d.name().ok());
    if let Ok(devices) = host.output_devices() {
        for d in devices {
            if let Ok(name) = d.name() {
                let mark = if Some(&name) == def.as_ref() { "  (по умолчанию)" } else { "" };
                out.push(format!("{name}{mark}"));
            }
        }
    }
    out
}

pub fn open(name: Option<&str>) -> Result<(cpal::Device, StreamConfig, SampleFormat), String> {
    let host = cpal::default_host();
    let device = match name {
        Some(n) => host
            .output_devices()
            .map_err(|e| e.to_string())?
            .find(|d| {
                d.name()
                    .map(|x| x.to_lowercase().contains(&n.to_lowercase()))
                    .unwrap_or(false)
            })
            .ok_or_else(|| format!("аудиоустройство {n:?} не найдено"))?,
        None => host.default_output_device().ok_or("нет аудиоустройства по умолчанию")?,
    };
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let format = supported.sample_format();
    let mut config: StreamConfig = supported.into();
    if config.channels > 2 {
        if let Ok(ranges) = device.supported_output_configs() {
            if let Some(s) = ranges.into_iter().find(|c| c.channels() == 2) {
                config = s.with_max_sample_rate().config();
            }
        }
    }
    Ok((device, config, format))
}

fn err_fn(e: cpal::StreamError) {
    eprintln!("audio: {e}");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("/tmp/b3.audio.log")
    {
        use std::io::Write;
        let _ = writeln!(f, "audio: {e}");
    }
}

fn build(
    device: &cpal::Device,
    config: &StreamConfig,
    format: SampleFormat,
    synth: Arc<Mutex<Synth>>,
) -> Result<cpal::Stream, String> {
    let channels = config.channels as usize;
    let mut scratch: Vec<f32> = Vec::new();
    match format {
        SampleFormat::F32 => device.build_output_stream(
            config,
            move |data: &mut [f32], _| {
                enable_ftz();
                let Ok(mut synth) = synth.try_lock() else { return };
                scratch.resize(data.len() * 2 / channels.max(1), 0.0);
                synth.process(&mut scratch);
                write_frames(data, &scratch, channels);
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_output_stream(
            config,
            move |data: &mut [i16], _| {
                enable_ftz();
                let Ok(mut synth) = synth.try_lock() else { return };
                scratch.resize(data.len() * 2 / channels.max(1), 0.0);
                synth.process(&mut scratch);
                for (i, frame) in data.chunks_mut(channels).enumerate() {
                    let l = scratch.get(i * 2).copied().unwrap_or(0.0);
                    let r = scratch.get(i * 2 + 1).copied().unwrap_or(l);
                    frame[0] = (l * 32767.0) as i16;
                    if channels > 1 {
                        frame[1] = (r * 32767.0) as i16;
                    }
                    for c in frame.iter_mut().skip(2) {
                        *c = 0;
                    }
                }
            },
            err_fn,
            None,
        ),
        f => return Err(format!("формат {f:?} не поддерживается")),
    }
    .map_err(|e| e.to_string())
}

pub fn start(
    device: cpal::Device,
    config: StreamConfig,
    format: SampleFormat,
    synth: Synth,
) -> Result<cpal::Stream, String> {
    // warm up outside the callback: first-block page faults look exactly like
    // an underrun to the driver
    let mut s = synth;
    let mut warm = vec![0.0f32; 1024];
    s.process(&mut warm);

    if std::env::var_os("PIPEWIRE_LATENCY").is_none() {
        let want = WANT_BUFFER.load(Ordering::Relaxed);
        if want > 0 {
            std::env::set_var(
                "PIPEWIRE_LATENCY",
                format!("{}/{}", want, config.sample_rate.0),
            );
        }
    }
    let shared = Arc::new(Mutex::new(s));
    let want = WANT_BUFFER.load(Ordering::Relaxed);

    // ask for a small period first: that is what makes it playable under the
    // fingers. Only if the device refuses do we take the server's default.
    let mut cfg = config.clone();
    cfg.buffer_size = if want == 0 {
        cpal::BufferSize::Default
    } else {
        cpal::BufferSize::Fixed(want)
    };
    match build(&device, &cfg, format, shared.clone()) {
        Ok(stream) => {
            stream.play().map_err(|e| e.to_string())?;
            if want == 0 {
                eprintln!("audio: период выбирает сервер");
            } else {
                eprintln!("audio: период {} сэмплов", want);
            }
            if device.name().map(|n| n == "default" || n == "pipewire").unwrap_or(false) {
                eprintln!(
                    "audio: играю через PipeWire; если слышно треск — попробуй прямой путь, \
                     например --out hw:CARD=Device,DEV=0"
                );
            }
            Ok(stream)
        }
        Err(e) => {
            eprintln!("audio: период {} не принят ({e}), беру серверный", want);
            let mut cfg = config;
            cfg.buffer_size = cpal::BufferSize::Default;
            let stream = build(&device, &cfg, format, shared)?;
            stream.play().map_err(|e| e.to_string())?;
            Ok(stream)
        }
    }
}

fn write_frames(data: &mut [f32], stereo: &[f32], channels: usize) {
    for (i, frame) in data.chunks_mut(channels).enumerate() {
        let l = stereo.get(i * 2).copied().unwrap_or(0.0);
        let r = stereo.get(i * 2 + 1).copied().unwrap_or(l);
        if channels == 1 {
            frame[0] = 0.5 * (l + r);
        } else {
            frame[0] = l;
            frame[1] = r;
            for c in frame.iter_mut().skip(2) {
                *c = 0.0;
            }
        }
    }
}
