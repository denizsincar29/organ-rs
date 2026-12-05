//! Rotary speaker cabinet.
//!
//! Two rotors with different geometry and inertia, two microphones at
//! different distance and angle. For a source on a circle of radius `r` at
//! angle `theta`, the path to a microphone at azimuth `phi` is
//! `R - r*cos(theta - phi)`: the signal is delayed by that path over the speed
//! of sound (Doppler), attenuated by distance and, for the horn, filtered by
//! its directivity pattern. Nothing here is a chorus — the pitch shift is the
//! derivative of a real path length.
//!
//! Everything in the sample loop is table lookups and biquads: no libm calls,
//! no allocation, because this runs in the audio callback.

const SOUND_SPEED: f64 = 343.0;

const SIN_BITS: usize = 12;
const SIN_LEN: usize = 1 << SIN_BITS;

/// sin/cos from a table, phase in turns (0..1).
struct Trig {
    sin: [f32; SIN_LEN + 1],
}

impl Trig {
    fn new() -> Self {
        let mut sin = [0.0f32; SIN_LEN + 1];
        for (i, s) in sin.iter_mut().enumerate().take(SIN_LEN) {
            *s = (std::f64::consts::TAU * i as f64 / SIN_LEN as f64).sin() as f32;
        }
        sin[SIN_LEN] = sin[0];
        Self { sin }
    }
    #[inline]
    fn sin(&self, phase: f32) -> f32 {
        let x = phase * SIN_LEN as f32;
        let i = (x as usize) & (SIN_LEN - 1);
        let f = x - x.floor();
        self.sin[i] + (self.sin[i + 1] - self.sin[i]) * f
    }
    #[inline]
    fn cos(&self, phase: f32) -> f32 {
        self.sin(phase + 0.25)
    }
}

struct Delay {
    buf: Vec<f32>,
    mask: usize,
    wr: usize,
}

impl Delay {
    fn new(sr: f64, seconds: f64) -> Self {
        let size = ((sr * seconds) as usize).next_power_of_two();
        Self { buf: vec![0.0; size], mask: size - 1, wr: 0 }
    }
    #[inline]
    fn push(&mut self, x: f32) {
        self.buf[self.wr] = x;
        self.wr = (self.wr + 1) & self.mask;
    }
    #[inline]
    fn read(&self, delay: f64) -> f32 {
        let pos = self.wr as f64 - delay;
        let pos = if pos < 0.0 { pos + self.buf.len() as f64 } else { pos };
        let i0 = pos as usize & self.mask;
        let i1 = (i0 + 1) & self.mask;
        let f = (pos - pos.floor()) as f32;
        self.buf[i0] + (self.buf[i1] - self.buf[i0]) * f
    }
}

struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    fn lowpass(sr: f64, f: f64, q: f64) -> Self {
        let w = std::f64::consts::TAU * f / sr;
        let (sn, cs) = w.sin_cos();
        let alpha = sn / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: ((1.0 - cs) / 2.0 / a0) as f32,
            b1: ((1.0 - cs) / a0) as f32,
            b2: ((1.0 - cs) / 2.0 / a0) as f32,
            a1: (-2.0 * cs / a0) as f32,
            a2: ((1.0 - alpha) / a0) as f32,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }
    fn highpass(sr: f64, f: f64, q: f64) -> Self {
        let w = std::f64::consts::TAU * f / sr;
        let (sn, cs) = w.sin_cos();
        let alpha = sn / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: ((1.0 + cs) / 2.0 / a0) as f32,
            b1: (-(1.0 + cs) / a0) as f32,
            b2: ((1.0 + cs) / 2.0 / a0) as f32,
            a1: (-2.0 * cs / a0) as f32,
            a2: ((1.0 - alpha) / a0) as f32,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }
    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

struct Rotor {
    /// Current angle, in turns.
    angle: f64,
    speed: f64,
    radius: f64,
    up: f64,
    down: f64,
    delay: [Delay; 2],
    /// Horn lobe strength; the drum is almost omni-directional.
    lobe: f32,
    /// On-axis and off-axis filters, blended by the angle (no libm in the
    /// audio thread and no coefficient crunching per sample).
    open: [Biquad; 2],
    dark: [Biquad; 2],
    base_delay: f32,
    sr: f64,
}

impl Rotor {
    fn new(sr: f64, radius: f64, up: f64, down: f64, lobe: f32, open_hz: f64, dark_hz: f64) -> Self {
        let maxd = 2.0 * radius / SOUND_SPEED + 0.006;
        Self {
            angle: 0.0,
            speed: 0.0,
            radius,
            up,
            down,
            delay: [Delay::new(sr, maxd * 2.0), Delay::new(sr, maxd * 2.0)],
            lobe,
            open: [Biquad::lowpass(sr, open_hz, 0.7), Biquad::lowpass(sr, open_hz, 0.7)],
            dark: [Biquad::lowpass(sr, dark_hz, 0.7), Biquad::lowpass(sr, dark_hz, 0.7)],
            base_delay: maxd as f32,
            sr,
        }
    }

    #[inline]
    fn approach(&mut self, target: f64, sr: f64) {
        let tau = if target.abs() > self.speed.abs() { self.up } else { self.down };
        let coef = 1.0 - (-1.0 / (tau * sr)).exp();
        self.speed += (target - self.speed) * coef;
    }
}

pub struct Leslie {
    horn: Rotor,
    drum: Rotor,
    lp: [Biquad; 2],
    cab_hp: [Biquad; 2],
    cab_lp: [f32; 2],
    cab_dc: [f32; 2],
    trig: Trig,
    sr: f64,
}

impl Leslie {
    pub fn new(sr: f64) -> Self {
        Self {
            // 17 cm horn that spins up fast, 20 cm drum that carries the bass
            horn: Rotor::new(sr, 0.11, 0.85, 1.6, 0.85, 15000.0, 2200.0),
            drum: Rotor::new(sr, 0.20, 2.4, 1.1, 0.18, 3000.0, 2200.0),
            // Linkwitz-Riley style crossover around 800 Hz
            lp: [Biquad::lowpass(sr, 800.0, 0.707), Biquad::lowpass(sr, 800.0, 0.707)],
            cab_hp: [Biquad::highpass(sr, 95.0, 0.7), Biquad::highpass(sr, 95.0, 0.7)],
            cab_lp: [0.0; 2],
            cab_dc: [0.0; 2],
            trig: Trig::new(),
            sr,
        }
    }

    pub fn horn_speed(&self) -> f64 {
        self.horn.speed
    }

    pub fn drum_speed(&self) -> f64 {
        self.drum.speed
    }

    /// `speed`: 0 = brake, 1 = slow (chorale), 2 = fast (tremolo).
    pub fn process(&mut self, x: f32, speed: u32) -> (f32, f32) {
        let (horn_hz, drum_hz) = match speed {
            2 => (6.7, 5.75),
            1 => (0.72, 0.58),
            _ => (0.0, 0.0),
        };
        self.horn.approach(horn_hz, self.sr);
        self.drum.approach(drum_hz, self.sr);
        self.horn.angle += self.horn.speed / self.sr;
        self.drum.angle += self.drum.speed / self.sr;
        if self.horn.angle >= 1.0 {
            self.horn.angle -= 1.0;
        }
        if self.drum.angle >= 1.0 {
            self.drum.angle -= 1.0;
        }

        let t = self.lp[0].run(x);
        let low = self.lp[1].run(t);
        let high = x - low;

        self.horn.delay[0].push(high);
        self.horn.delay[1].push(high);
        self.drum.delay[0].push(low);
        self.drum.delay[1].push(low);

        let mut out = [0.0f32; 2];
        for m in 0..2 {
            // not a symmetric pair: one mic sits closer and further off-axis,
            // which is what gives the cabinet its stereo image even at rest
            let (phi, dist) = if m == 0 { (-0.80f64, 0.95f64) } else { (0.95f64, 1.18f64) };
            let mut acc = 0.0f32;
            for r in 0..2 {
                let rotor = if r == 0 { &mut self.horn } else { &mut self.drum };
                let phase = (rotor.angle - phi / std::f64::consts::TAU) as f32;
                let c = self.trig.cos(phase);
                let path = rotor.radius * (1.0 - c as f64) / SOUND_SPEED;
                let delay = rotor.base_delay as f64 + path * rotor.sr;
                let raw = rotor.delay[m].read(delay);
                let lobe = rotor.lobe;
                let far = (1.0 / dist).powf(1.2) as f32;
                let front = 0.5 + 0.5 * c;
                let amp = far * (1.0 - lobe * 0.6 + lobe * 0.6 * front.powf(1.7));
                let w = 0.22 + 0.78 * front;
                let o = &mut rotor.open[m];
                let d = &mut rotor.dark[m];
                let yo = o.run(raw);
                let yd = d.run(raw);
                acc += (yo * w + yd * (1.0 - w)) * amp;
            }
            out[m] = acc;
        }

        // cabinet: no sub-bass, and a soft amp stage
        for m in 0..2 {
            let tmp = self.cab_hp[m].run(out[m]);
            let v = self.cab_hp[m].run(tmp);
            let a = 1.0 - (-std::f32::consts::TAU * 11000.0 / self.sr as f32).exp();
            self.cab_lp[m] += a * (v - self.cab_lp[m]);
            let cab = self.cab_lp[m] * 0.18 + v * 0.82;
            self.cab_dc[m] += 0.0006 * (cab - self.cab_dc[m]);
            // soft clip, but linear well past the levels we actually reach:
            // tanh() here was colouring the tone even at -10 dBFS
            let v = cab - self.cab_dc[m];
            let a = v.abs();
            out[m] = if a <= 0.7 {
                v * (1.0 - v * v * 0.09)
            } else {
                v.signum() * (0.7 * (1.0 - 0.49 * 0.09) + (a - 0.7) * 0.6)
            };
        }
        (out[0], out[1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotors_reach_their_speeds() {
        let sr = 48_000.0;
        let mut l = Leslie::new(sr);
        for _ in 0..(sr as usize * 14) {
            l.process(0.0, 2);
        }
        assert!((l.horn_speed() - 6.7).abs() < 0.2, "horn {}", l.horn_speed());
        assert!((l.drum_speed() - 5.75).abs() < 0.3, "drum {}", l.drum_speed());
        for _ in 0..(sr as usize * 10) {
            l.process(0.0, 0);
        }
        assert!(l.horn_speed().abs() < 0.1, "horn still {}", l.horn_speed());
    }
}
