//! MIDI input (ALSA sequencer through midir). Any channel is accepted: the
//! Nord sends its own layers on separate channels and we fold them together.

use crate::params::Params;
use midir::{MidiInput, MidiInputConnection};
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub fn list_ports() -> Vec<String> {
    let input = match MidiInput::new("b3-list") { Ok(i) => i, Err(_) => return vec![] };
    input.ports().iter().filter_map(|p| input.port_name(p).ok()).collect()
}

pub struct Midi {
    _conn: MidiInputConnection<()>,
}

pub fn start(
    params: Arc<Params>,
    note_on: impl Fn(u8, u8) + Send + 'static,
    note_off: impl Fn(u8) + Send + 'static,
    all_off: impl Fn() + Send + 'static,
    port_match: Option<&str>,
) -> Result<Midi, String> {
    let input = MidiInput::new("b3").map_err(|e| e.to_string())?;
    let ports = input.ports();
    let port = match port_match {
        Some(m) => ports
            .iter()
            .find(|p| input.port_name(p).map(|n| n.to_lowercase().contains(&m.to_lowercase())).unwrap_or(false))
            .cloned()
            .ok_or_else(|| format!("MIDI-порт {m:?} не найден"))?,
        None => ports
            .iter()
            .find(|p| {
                input
                    .port_name(p)
                    .map(|n| {
                        let n = n.to_lowercase();
                        n.contains("nord") || n.contains("piano") || n.contains("clavia")
                    })
                    .unwrap_or(false)
            })
            .or_else(|| ports.first())
            .cloned()
            .ok_or("нет MIDI-входов")?,
    };
    let name = input.port_name(&port).unwrap_or_default();
    eprintln!("midi: подключено к {name}");

    let vol = params.clone();
    let p2 = params.clone();
    let debug = std::env::var("B3_DEBUG").is_ok();
    let conn = input
        .connect(
            &port,
            "b3-in",
            move |_stamp, msg, _| {
                if msg.is_empty() {
                    return;
                }
                let status = msg[0] & 0xF0;
                if debug {
                    eprintln!("midi {:02x} {:?}", msg[0], &msg[1..]);
                }
                match status {
                    0x90 if msg.len() >= 3 => {
                        let (n, v) = (msg[1], msg[2]);
                        if v > 0 {
                            note_on(n, v);
                        } else {
                            note_off(n);
                        }
                    }
                    0x80 if msg.len() >= 3 => note_off(msg[1]),
                    0xB0 if msg.len() >= 3 => {
                        let (cc, v) = (msg[1], msg[2]);
                        match cc {
                            64 if v >= 64 => {
                                let cur = p2.rotary.load(Ordering::Relaxed);
                                let next = if cur == 2 { 1 } else { 2 };
                                p2.rotary.store(next, Ordering::Relaxed);
                            }
                            1 => {
                                // mod wheel: rotary speed, like a real B3 half-moon
                                let next = if v >= 64 { 2 } else { 1 };
                                p2.rotary.store(next, Ordering::Relaxed);
                            }
                            7 => vol.volume.store(v as u32, Ordering::Relaxed),
                            11 => {
                                vol.volume.store((v as u32 * 127 / 127).min(127), Ordering::Relaxed)
                            }
                            120 | 123 => all_off(),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            },
            (),
        )
        .map_err(|e| e.to_string())?;
    Ok(Midi { _conn: conn })
}
