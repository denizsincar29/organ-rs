//! The terminal: `db 3 7` and friends. Everything here only touches atoms, so
//! it is safe to type while the organ is playing.

use crate::params::{Params, BARS};
use std::io::{BufRead, Write};
use std::sync::atomic::Ordering;

pub fn banner(p: &Params) {
    println!(
        "\n\
         b3, тонвиловый орган. Команды:\n\
         db 1..9 0..8     драубары: 1=16 футов, 2=5 1/3, 3=8, 4=4, 5=2 2/3, 6=2, 7=1 3/5, 8=1 1/3, 9=1\n\
         preset 888000000   весь регистр одной строкой\n\
         rotary fast, rotary slow, rotary brake   (или педаль и модуляция с Nord)\n\
         perc on, perc off, perc third, perc second, perc soft, perc fast\n\
         vib off, vib v1, vib v2, vib v3, vib c1, vib c2, vib c3\n\
         drive 0..127, vol 0..127, tune 440\n\
         status, help, quit\n\
         регистр сейчас: {}, rotary: {}\n",
        p.bars_string(),
        match p.rotary.load(Ordering::Relaxed) {
            2 => "fast",
            1 => "slow",
            _ => "brake",
        }
    );
}

fn status(p: &Params) {
    println!(
        "регистр {}  rotary {}  drive {}  vol {}  perc {}  vib {}  tune {:.1}",
        p.bars_string(),
        match p.rotary.load(Ordering::Relaxed) { 2 => "fast", 1 => "slow", _ => "brake" },
        p.drive.load(Ordering::Relaxed),
        p.volume.load(Ordering::Relaxed),
        if p.perc_on.load(Ordering::Relaxed) { "on" } else { "off" },
        p.vibrato.load(Ordering::Relaxed),
        p.tuning_mhz.load(Ordering::Relaxed) as f64 / 1000.0
    );
}

/// Returns false when the user asked to quit.
pub fn handle(line: &str, p: &Params) -> bool {
    let mut it = line.split_whitespace();
    let Some(cmd) = it.next() else { return true };
    let args: Vec<&str> = it.collect();
    let err = |m: String| eprintln!("  {m}");
    match cmd.to_lowercase().as_str() {
        "db" | "d" | "bar" => {
            let (a, b) = match (args.first(), args.get(1)) {
                (Some(a), Some(b)) => (*a, *b),
                _ => {
                    eprintln!("  формат: db <1..9> <0..8>");
                    return true;
                }
            };
            let bar = match a.parse::<usize>() {
                Ok(v) if (1..=BARS).contains(&v) => v,
                _ => {
                    eprintln!("  номер драубара 1..9");
                    return true;
                }
            };
            let raw = match b.parse::<i32>() {
                Ok(v) => v,
                Err(_) => {
                    eprintln!("  значение 0..8");
                    return true;
                }
            };
            // accept 0..127 too, mapping MIDI-style
            let pos = if raw <= 8 { raw } else { (raw as f32 / 127.0 * 8.0).round() as i32 };
            if !(0..=8).contains(&pos) {
                eprintln!("  значение 0..8 (или 0..127)");
                return true;
            }
            p.bars[bar - 1].store(pos as u32, Ordering::Relaxed);
            println!("  {}  {}", p.bars_string(), bar_marks(bar - 1));
        }
        "preset" | "p" => {
            if let Some(s) = args.first() {
                match p.set_bars(s) {
                    Ok(()) => println!("  {}  {}", p.bars_string(), bar_marks(9)),
                    Err(e) => err(e),
                }
            }
        }
        "rotary" | "rot" => {
            let v = match args.first().map(|s| s.to_lowercase()) {
                Some(s) if s.starts_with("fast") || s == "f" => 2,
                Some(s) if s.starts_with("slow") || s.starts_with("chor") || s == "s" => 1,
                Some(s) if s.starts_with("brake") || s.starts_with("stop") || s == "b" => 0,
                _ => {
                    let cur = p.rotary.load(Ordering::Relaxed);
                    if cur == 2 { 1 } else { 2 }
                }
            };
            p.rotary.store(v, Ordering::Relaxed);
            println!("  rotary {}", match v { 2 => "fast", 1 => "slow", _ => "brake" });
        }
        "perc" | "percussion" => {
            match args.first().map(|s| s.to_lowercase()).as_deref() {
                Some("on") => p.perc_on.store(true, Ordering::Relaxed),
                Some("off") => p.perc_on.store(false, Ordering::Relaxed),
                Some("third") | Some("3rd") => {
                    p.perc_on.store(true, Ordering::Relaxed);
                    p.perc_third.store(true, Ordering::Relaxed)
                }
                Some("second") | Some("2nd") => {
                    p.perc_on.store(true, Ordering::Relaxed);
                    p.perc_third.store(false, Ordering::Relaxed)
                }
                Some("soft") => p.perc_soft.store(true, Ordering::Relaxed),
                Some("normal") => p.perc_soft.store(false, Ordering::Relaxed),
                Some("fast") => p.perc_fast.store(true, Ordering::Relaxed),
                Some("slow") => p.perc_fast.store(false, Ordering::Relaxed),
                _ => eprintln!("  perc on|off|third|second|soft|normal|fast|slow"),
            }
            println!(
                "  perc {} {}{} {}",
                if p.perc_on.load(Ordering::Relaxed) { "on" } else { "off" },
                if p.perc_third.load(Ordering::Relaxed) { "3rd" } else { "2nd" },
                "",
                if p.perc_fast.load(Ordering::Relaxed) { "fast" } else { "slow" }
            );
        }
        "vib" | "vibrato" | "chorus" => {
            let v = match args.first().map(|s| s.to_lowercase()).as_deref() {
                Some("off") | Some("0") | None => 0,
                Some("v1") => 1,
                Some("v2") => 2,
                Some("v3") => 3,
                Some("c1") => 4,
                Some("c2") => 5,
                Some("c3") => 6,
                Some(other) => other.parse().unwrap_or(0),
            };
            p.vibrato.store(v, Ordering::Relaxed);
            println!("  vib {v}");
        }
        "drive" | "od" => {
            if let Ok(v) = args.first().unwrap_or(&"0").parse::<u32>() {
                p.drive.store(v.min(127), Ordering::Relaxed);
                println!("  drive {}", v.min(127));
            }
        }
        "vol" | "volume" => {
            if let Ok(v) = args.first().unwrap_or(&"0").parse::<u32>() {
                p.volume.store(v.min(127), Ordering::Relaxed);
                println!("  vol {}", v.min(127));
            }
        }
        "tune" => {
            if let Ok(v) = args.first().unwrap_or(&"440").parse::<f64>() {
                p.tuning_mhz.store((v * 1000.0) as u32, Ordering::Relaxed);
                println!("  tune {v:.1} Hz");
            }
        }
        "status" | "s" => status(p),
        "help" | "?" | "h" => banner(p),
        "quit" | "exit" | "q" => return false,
        other => eprintln!("  ?  {other}"),
    }
    true
}

fn bar_marks(active: usize) -> String {
    let mut s = String::new();
    for i in 0..BARS {
        s.push(if i == active { '^' } else { ' ' });
    }
    s
}

pub fn run(p: &Params) {
    banner(p);
    let stdin = std::io::stdin();
    loop {
        print!("b3> ");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        match stdin.lock().read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                if !handle(line.trim(), p) {
                    break;
                }
            }
            Err(_) => break,
        }
    }
}
