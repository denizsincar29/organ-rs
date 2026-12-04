//! Minimal 16-bit stereo WAV writer (used by `--render` and by the tests).

use std::io::{BufWriter, Write};

pub fn write_wav(path: &str, left: &[f32], right: &[f32], sr: u32) -> std::io::Result<()> {
    assert_eq!(left.len(), right.len());
    let data_len = (left.len() * 4) as u32;
    let f = std::fs::File::create(path)?;
    let mut w = BufWriter::new(f);
    w.write_all(b"RIFF")?;
    w.write_all(&(36 + data_len).to_le_bytes())?;
    w.write_all(b"WAVEfmt ")?;
    w.write_all(&16u32.to_le_bytes())?;
    w.write_all(&1u16.to_le_bytes())?;
    w.write_all(&2u16.to_le_bytes())?;
    w.write_all(&sr.to_le_bytes())?;
    w.write_all(&(sr * 4).to_le_bytes())?;
    w.write_all(&4u16.to_le_bytes())?;
    w.write_all(&16u16.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&data_len.to_le_bytes())?;
    for (l, r) in left.iter().zip(right) {
        for s in [l, r] {
            let q = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
            w.write_all(&q.to_le_bytes())?;
        }
    }
    Ok(())
}
