//! Rotary speaker cabinet.
//!
//! Two rotors with different geometry and inertia, exactly like the real
//! cabinet: a treble horn with a strong forward lobe, and a bass drum that
//! radiates almost omni-directionally. Each rotor is heard by two virtual
//! microphones at the front-left and front-right of the cabinet.
//!
//! For a source on a circle of radius `r` turning at angle `theta`, the path
//! to a microphone at azimuth `phi` is `R - r*cos(theta - phi)`; the signal is
//! delayed by that path over the speed of sound (Doppler), attenuated by the
//! distance and, for the horn, filtered by its directivity pattern. Nothing
//! here is a chorus: the pitch shift is the derivative of the real path.

const SOUND_SPEED: f64 = 343.0;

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
    b0: f32, b1: f32, b2: f32, a1: f32, a2: f32,
    x1: f32, x2: f32, y1: f32, y2: f32,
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
            x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0,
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
            x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0,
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
    angle: f64,
    speed: f64,
    radius: f64,
    /// Seconds to spin up / coast down (they differ: the drum is heavy).
    up: f64,
    down: f64,
    delay: [Delay; 2],
    /// Horn lobe strength 0..1, drum ~0.15.
    lobe: f32,
    /// Directivity lowpass state per mic.
    dir: [Biquad; 2],
    br: f32,
    sr: f64,
}

impl Rotor {
    fn new(sr: f64, radius: f64, up: f64, down: f64, lobe: f32, dir_hz: f64) -> Self {
        let maxd = 2.0 * radius / SOUND_SPEED + 0.006;
        Self {
            angle: 0.0,
            speed: 0.0,
            radius,
            up,
            down,
            delay: [Delay::new(sr, maxd * 2.0), Delay::new(sr, maxd * 2.0)],
            lobe,
            dir: [Biquad::lowpass(sr, dir_hz, 0.7), Biquad::lowpass(sr, dir_hz, 0.7)],
            br: maxd as f32,
            sr,
        }
    }

    fn set_speed_target(&mut self, hz: f64, sr: f64) {
        let target = hz;
        let tau = if target.abs() > self.speed.abs() { self.up } else { self.down };
        let coef = 1.0 - (-1.0 / (tau * sr)).exp();
        self.speed += (target - self.speed) * coef;
    }
}

pub struct Leslie {
    horn: Rotor,
    drum: Rotor,
    lp: [Biquad; 2],
    hp: [Biquad; 2],
    sr: f64,
    /// The cabinet does not reproduce sub-bass; without this the 16' and pedal
    /// tones turn the mix to mud.
    cab_hp: [Biquad; 2],
    /// Cabinet/amp coloration.
    cab_lp: [f32; 2],
    cab_dc: [f32; 2],
}

impl Leslie {
    pub fn new(sr: f64) -> Self {
        // LR4 at 800 Hz: two cascaded 2nd-order sections
        Self {
            horn: Rotor::new(sr, 0.11, 0.85, 1.6, 0.85, 9000.0),
            drum: Rotor::new(sr, 0.20, 2.4, 1.1, 0.18, 2200.0),
            lp: [Biquad::lowpass(sr, 800.0, 0.707), Biquad::lowpass(sr, 800.0, 0.707)],
            hp: [Biquad::highpass(sr, 800.0, 0.707), Biquad::highpass(sr, 800.0, 0.707)],
            sr,
            cab_hp: [Biquad::highpass(sr, 95.0, 0.7), Biquad::highpass(sr, 95.0, 0.7)],
            cab_lp: [0.0; 2],
            cab_dc: [0.0; 2],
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
        self.horn.set_speed_target(horn_hz, self.sr);
        self.drum.set_speed_target(drum_hz, self.sr);
        self.horn.angle += std::f64::consts::TAU * self.horn.speed / self.sr;
        self.drum.angle += std::f64::consts::TAU * self.drum.speed / self.sr;
        if self.horn.angle >= std::f64::consts::TAU { self.horn.angle -= std::f64::consts::TAU; }
        if self.drum.angle >= std::f64::consts::TAU { self.drum.angle -= std::f64::consts::TAU; }

        // crossover
        let t = self.lp[0].run(x);
        let low = self.lp[1].run(t);
        let high = x - low;

        // push into the rotor delay lines
        self.horn.delay[0].push(high);
        self.horn.delay[1].push(high);
        self.drum.delay[0].push(low);
        self.drum.delay[1].push(low);

        let mut out = [0.0f32; 2];
        // The two microphones are not a symmetric pair: real cabinets are
        // recorded with one mic closer to the horn and the other further out
        // and off-axis, which is what gives the cabinet its stereo image even
        // when the rotors stand still.
        for (m, mic) in out.iter_mut().enumerate() {
            let (phi, dist) = if m == 0 { (-0.80f64, 0.95f64) } else { (0.95f64, 1.18f64) };
            let mut acc = 0.0;
            for rotor_idx in 0..2 {
                let rotor = if rotor_idx == 0 { &mut self.horn } else { &mut self.drum };
                let dtheta = rotor.angle - phi;
                let cos = dtheta.cos();
                // extra path length relative to the mic's own distance
                let path = rotor.radius * (1.0 - cos) / SOUND_SPEED;
                let delay = rotor.br as f64 + path * rotor.sr;
                let raw = rotor.delay[m].read(delay);
                // distance law plus the horn's forward lobe
                let lobe = rotor.lobe;
                let far = (1.0 / dist).powf(1.2) as f32;
                let amp = far * (1.0 - lobe * 0.6 + lobe * 0.6 * (0.5 + 0.5 * cos).powf(1.7) as f32);
                let y = if lobe > 0.5 {
                    // off-axis HF loss
                    let f = (16000.0 * (0.25 + 0.75 * (0.5 + 0.5 * cos))) as f64;
                    let w = std::f64::consts::TAU * f / self.sr;
                    let alpha = w.sin() / (2.0 * 0.7);
                    let a0 = 1.0 + alpha;
                    let b0 = ((1.0 - w.cos()) / 2.0 / a0) as f32;
                    let b1 = ((1.0 - w.cos()) / a0) as f32;
                    let a1 = (-2.0 * w.cos() / a0) as f32;
                    let a2 = ((1.0 - alpha) / a0) as f32;
                    let d = &mut rotor.dir[m];
                    let o = b0 * raw + b1 * d.x1 + b0 * d.x2 - a1 * d.y1 - a2 * d.y2;
                    d.x2 = d.x1;
                    d.x1 = raw;
                    d.y2 = d.y1;
                    d.y1 = o;
                    o
                } else {
                    raw
                };
                acc += y * amp;
            }
            *mic = acc;
        }

        // cabinet: slight low-mid resonance and a soft amp stage
        for (m, s) in out.iter_mut().enumerate() {
            // two cascaded sections: the cabinet simply will not move air below
            // ~95 Hz, and the 16' register otherwise dominates everything
            let t = self.cab_hp[m].run(*s);
            let v = self.cab_hp[m].run(t);
            let a = 1.0 - (-std::f32::consts::TAU * 11000.0 / self.sr as f32).exp();
            self.cab_lp[m] += a * (v - self.cab_lp[m]);
            let cab = self.cab_lp[m] * 0.18 + v * 0.82;
            self.cab_dc[m] += 0.0006 * (cab - self.cab_dc[m]);
            *s = (cab - self.cab_dc[m]).tanh();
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
        assert!((l.horn_speed() - 6.7).abs() < 0.15, "horn {}", l.horn_speed());
        assert!((l.drum_speed() - 5.75).abs() < 0.15, "drum {}", l.drum_speed());
        for _ in 0..(sr as usize * 8) {
            l.process(0.0, 0);
        }
        assert!(l.horn_speed().abs() < 0.1, "horn still {}", l.horn_speed());
    }
}
