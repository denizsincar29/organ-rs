//! Tonewheel organ, terminal-first. Slice 1: generator + play matrix + render.

use b3_organ_lib::{engine::Organ, wav};

fn usage() -> ! {
    eprintln!(
        "b3 — tonewheel organ\n\
         \n\
         b3 --render out.wav [--drawbars 888000000] [--keys 12,16,19] [--seconds 3] [--sr 48000]"
    );
    std::process::exit(2)
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let Some(out) = arg(&args, "--render") else { usage() };

    let sr: u32 = arg(&args, "--sr").map(|v| v.parse().unwrap()).unwrap_or(48_000);
    let seconds: f64 = arg(&args, "--seconds").map(|v| v.parse().unwrap()).unwrap_or(3.0);
    let mut drawbars = [8u8, 8, 8, 0, 0, 0, 0, 0, 0];
    if let Some(d) = arg(&args, "--drawbars") {
        for (i, c) in d.chars().take(9).enumerate() {
            drawbars[i] = c.to_digit(10).unwrap_or(0) as u8;
        }
    }
    let keys: Vec<usize> = arg(&args, "--keys")
        .map(|v| v.split(',').map(|k| k.trim().parse().unwrap()).collect())
        .unwrap_or_else(|| vec![12, 16, 19]);

    let mut organ = Organ::new(sr as f64, 440.0);
    organ.set_upper_drawbars(&drawbars);
    for &k in &keys {
        organ.key_on(k);
    }

    let total = (seconds * sr as f64) as usize;
    let mut left = vec![0.0f32; total];
    organ.process(&mut left);
    let right = left.clone();
    match wav::write_wav(&out, &left, &right, sr) {
        Ok(()) => {
            let rms = (left.iter().map(|s| s * s).sum::<f32>() / total as f32).sqrt();
            println!("wrote {out}: {total} frames @ {sr} Hz, rms {rms:.4}");
        }
        Err(e) => eprintln!("write failed: {e}"),
    }
}
