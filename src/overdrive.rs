//! Preamp / tube overdrive.
//!
//! Asymmetric soft clipping (the tube conducts one way more than the other),
//! with a bass-shy input and a tone stage after it. Dialled by `drive` 0..127;
//! at 0 the stage is transparent so the clean registration stays clean.

pub struct Preamp {
    lp: f32,
    lp2: f32,
    hp: f32,
    dc: f32,
    sr: f32,
    /// Presence shelf state.
    shelf: f32,
}

impl Preamp {
    pub fn new(sr: f64) -> Self {
        Self { lp: 0.0, lp2: 0.0, hp: 0.0, dc: 0.0, sr: sr as f32, shelf: 0.0 }
    }

    #[inline]
    pub fn process(&mut self, x: f32, drive: f32) -> f32 {
        // Even with the overdrive all the way down the preamp is not flat:
        // the coupling caps roll the sub-bass off and the tone stack lifts
        // the presence range.
        let a = 1.0 - (-std::f32::consts::TAU * 70.0 / self.sr).exp();
        self.hp += a * (x - self.hp);
        // presence lift, like a bright cap across the volume pot
        let s = 1.0 - (-std::f32::consts::TAU * 2500.0 / self.sr).exp();
        self.shelf += s * (x - self.shelf);
        let shaped = (x - self.hp * 0.85) + 0.55 * (x - self.shelf);
        if drive <= 0.001 {
            return shaped;
        }
        let x = shaped;
        // gentle input rolloff: keep the bass out of the clipper
        let a = 1.0 - (-std::f32::consts::TAU * 120.0 / self.sr).exp();
        self.hp += a * (x - self.hp);
        let pre = (x - self.hp * 0.55) * (1.0 + 7.0 * drive);

        // asymmetric saturation
        let bias = 0.18 * drive;
        let sat = (pre + bias).tanh() - bias.tanh();
        // remove the DC the asymmetry introduces
        self.dc += 0.0008 * (sat - self.dc);
        let mut y = sat - self.dc;

        // post tone: tame the fizz, restore some body
        let b = 1.0 - (-std::f32::consts::TAU * 5200.0 / self.sr).exp();
        self.lp += b * (y - self.lp);
        self.lp2 += b * (self.lp - self.lp2);
        y = self.lp2 * 0.35 + y * 0.65;

        // output compensation so turning drive up does not just get louder
        y / (1.0 + 0.9 * drive) * 1.6
    }
}
