//! b3 — tonewheel organ. Terminal-first: MIDI in, default audio out, drawbars
//! from the command line.

use b3_organ_lib::{
    audio, midiin,
    params::Params,
    repl,
    synth::{Event, Queue, Synth},
    wav,
};
use std::sync::{Arc, Mutex};

fn usage() -> ! {
    eprintln!(
        "b3 — tonewheel organ (Hammond-style, Leslie, scanner, overdrive)\n\
         \n\
         использование:\n\
         \x20 b3                      играть: MIDI-вход + аудиовыход по умолчанию\n\
         \x20 b3 --list-devices       список аудиовыходов\n\
         \x20 b3 --list-midi          список MIDI-входов\n\
         \x20 b3 --midi nord --out hdmi   выбор портов по подстроке имени\n\
         \x20 b3 --drawbars 888400000 --rotary slow\n\
         \x20 b3 --render out.wav --seconds 5   офлайн-рендер\n\
         \n\
         в работающем органе: db 3 8, preset 888000000, rotary fast, help"
    );
    std::process::exit(2)
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--list-devices") {
        for d in audio::list_devices() {
            println!("{d}");
        }
        return;
    }
    if args.iter().any(|a| a == "--list-midi") {
        for p in midiin::list_ports() {
            println!("{p}");
        }
        return;
    }

    let params = Arc::new(Params::new());
    if let Some(d) = arg(&args, "--drawbars") {
        if let Err(e) = params.set_bars(&d) {
            eprintln!("{e}");
            std::process::exit(2);
        }
    }
    if let Some(r) = arg(&args, "--rotary") {
        params.rotary.store(
            match r.as_str() { "fast" | "f" => 2, "slow" | "s" => 1, _ => 0 },
            std::sync::atomic::Ordering::Relaxed,
        );
    }
    if args.iter().any(|a| a == "--no-perc") {
        params.perc_on.store(false, std::sync::atomic::Ordering::Relaxed);
    }
    if args.iter().any(|a| a == "--perc") {
        params.perc_on.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(v) = arg(&args, "--vib") {
        let n = match v.as_str() {
            "v1" => 1, "v2" => 2, "v3" => 3,
            "c1" => 4, "c2" => 5, "c3" => 6,
            _ => v.parse().unwrap_or(0),
        };
        params.vibrato.store(n, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(d) = arg(&args, "--drive") {
        if let Ok(v) = d.parse::<u32>() {
            params.drive.store(v.min(127), std::sync::atomic::Ordering::Relaxed);
        }
    }

    let queue: Queue = Arc::new(Mutex::new(Vec::<Event>::new()));

    if let Some(out) = arg(&args, "--render") {
        let sr = arg(&args, "--sr").and_then(|v| v.parse().ok()).unwrap_or(48_000f64);
        let seconds: f64 = arg(&args, "--seconds").and_then(|v| v.parse().ok()).unwrap_or(3.0);
        let mut synth = Synth::new(sr, params.clone(), queue.clone());
        synth.dry = args.iter().any(|a| a == "--dry");
        let frames = (seconds * sr) as usize;
        let mut l = Vec::with_capacity(frames);
        let mut r = Vec::with_capacity(frames);
        let notes: Vec<u8> = arg(&args, "--notes")
            .map(|v| v.split(',').filter_map(|k| k.trim().parse().ok()).collect())
            .unwrap_or_else(|| vec![48, 52, 55]);
        let mut block = vec![0.0f32; 512];
        let mut done = 0usize;
        let hold_until = (seconds * 0.55 * sr) as usize;
        let mut started = false;
        while done < frames {
            let n = (frames - done).min(256);
            if !started && done >= (0.15 * sr) as usize {
                for &k in &notes { synth.note_on(k, 110); }
                started = true;
            }
            block.iter_mut().for_each(|s| *s = 0.0);
            synth.process(&mut block[..n * 2]);
            for i in 0..n {
                l.push(block[i * 2]);
                r.push(block[i * 2 + 1]);
            }
            done += n;
            if started && done >= hold_until && done < hold_until + 256 {
                for &k in &notes { synth.note_off(k); }
            }
        }
        match wav::write_wav(&out, &l, &r, sr as u32) {
            Ok(()) => {
                let rms = (l.iter().map(|s| s * s).sum::<f32>() / l.len().max(1) as f32).sqrt();
                let peak = l.iter().chain(r.iter()).fold(0.0f32, |a, b| a.max(b.abs()));
                println!("wrote {out}: {frames} frames @ {sr} Hz, rms {rms:.4}, peak {peak:.3}");
            }
            Err(e) => eprintln!("не записалось: {e}"),
        }
        return;
    }

    // --selftest: play a chord through the real audio device and report levels
    if let Some(secs) = arg(&args, "--selftest") {
        let seconds: f64 = secs.parse().unwrap_or(3.0);
        let (device, config, format) = match audio::open(arg(&args, "--out").as_deref()) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("аудио: {e}");
                std::process::exit(1);
            }
        };
        let sr = config.sample_rate.0 as f64;
        eprintln!("audio: {} каналов, {} Гц", config.channels, sr);
        let probe = audio::Probe::new();
        let synth = Synth::new(sr, params.clone(), queue.clone()).with_probe(probe.clone());
        let _stream = match audio::start(device, config, format, synth) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("не удалось открыть поток: {e}");
                std::process::exit(1);
            }
        };
        std::thread::sleep(std::time::Duration::from_millis(300));
        for &n in &[48u8, 52, 55] {
            queue.lock().unwrap().push(Event::On(n, 100));
        }
        std::thread::sleep(std::time::Duration::from_secs_f64(seconds * 0.7));
        for &n in &[48u8, 52, 55] {
            queue.lock().unwrap().push(Event::Off(n));
        }
        std::thread::sleep(std::time::Duration::from_secs_f64(seconds * 0.3));
        let (peak, rms) = probe.report();
        println!("selftest: peak {peak:.3}, rms {rms:.3}");
        if peak > 0.01 {
            println!("audio в порядке: звук идёт в устройство");
        } else {
            println!("ТИШИНА: поток открылся, но сигнал не дошёл");
            std::process::exit(3);
        }
        return;
    }

    let want_buffer = arg(&args, "--buffer").and_then(|b| b.parse::<u32>().ok()).unwrap_or(512);
    audio::set_buffer(want_buffer);
    // PipeWire sizes the client's graph from this: without it the ALSA plugin
    // negotiates its own (larger) quantum and the extra buffering shows up as
    // latency and, on a busy machine, as xruns.
    if std::env::var_os("PIPEWIRE_LATENCY").is_none() {
        std::env::set_var(
            "PIPEWIRE_LATENCY",
            format!("{}/{}", want_buffer, arg(&args, "--sr").unwrap_or_else(|| "48000".into())),
        );
    }
    let out_name = arg(&args, "--out");
    let (device, config, format) = match audio::open(out_name.as_deref()) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("аудио: {e}");
            eprintln!("доступные выходы:");
            for d in audio::list_devices() { eprintln!("  {d}"); }
            std::process::exit(1);
        }
    };
    let sr = config.sample_rate.0 as f64;
    eprintln!("audio: {} каналов, {} Hz", config.channels, sr);

    let synth = Synth::new(sr, params.clone(), queue.clone());
    let _stream = match audio::start(device, config, format, synth) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("не удалось открыть поток: {e}");
            std::process::exit(1);
        }
    };

    if !args.iter().any(|a| a == "--no-midi") {
        let q = queue.clone();
        let midi_name = arg(&args, "--midi");
        match midiin::start(
            params.clone(),
            {
                let q = q.clone();
                move |n, v| {
                    if let Ok(mut q) = q.lock() { q.push(Event::On(n, v)); }
                }
            },
            {
                let q = q.clone();
                move |n| {
                    if let Ok(mut q) = q.lock() { q.push(Event::Off(n)); }
                }
            },
            {
                let q = q.clone();
                move || {
                    if let Ok(mut q) = q.lock() { q.push(Event::AllOff); }
                }
            },
            midi_name.as_deref(),
        ) {
            Ok(_m) => {
                // keep the connection alive for the whole session
                std::mem::forget(_m);
            }
            Err(e) => eprintln!("midi: {e}"),
        }
    }

    repl::run(&params);
    eprintln!("пока.");
}
