//! Deterministic stereo noise source following the legacy scalar node.

pub struct NoiseGenerator {
    sample_rate: f32,
    target_level: f32,
    target_color: f32,
    target_stereo_spread: f32,
    level: f32,
    color: f32,
    stereo_spread: f32,
    smooth: f32,
    started: bool,
    rng: [u32; 2],
    lowpass: [f32; 2],
}

impl NoiseGenerator {
    pub fn new(sample_rate: f32, level: f32, color: f32) -> Self {
        let smooth = (1.0 - (-1.0 / (0.01 * sample_rate as f64)).exp()) as f32;
        Self {
            sample_rate,
            target_level: level.clamp(0.0, 1.0),
            target_color: color.clamp(0.0, 1.0),
            target_stereo_spread: 1.0,
            level: level.clamp(0.0, 1.0),
            color: color.clamp(0.0, 1.0),
            stereo_spread: 1.0,
            smooth: smooth.clamp(0.0001, 1.0),
            started: false,
            rng: [0x1234_5678, 0x8765_4321],
            lowpass: [0.0; 2],
        }
    }

    /// Preserve the sequence and smoothing at a prepared graph publication.
    pub fn transfer_processing_state_from(&mut self, old: &Self) -> bool {
        if self.sample_rate != old.sample_rate {
            return false;
        }
        self.level = old.level;
        self.color = old.color;
        self.stereo_spread = old.stereo_spread;
        self.started = old.started;
        self.rng = old.rng;
        self.lowpass = old.lowpass;
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.target_level),
            1 => Some(self.target_color),
            2 => Some(self.target_stereo_spread),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.target_level = value.clamp(0.0, 1.0),
            1 => self.target_color = value.clamp(0.0, 1.0),
            2 => {
                let v = value.clamp(0.0, 1.0);
                self.target_stereo_spread = v;
                if !self.started {
                    self.stereo_spread = v;
                }
            }
            _ => return false,
        }
        true
    }

    pub fn reset(&mut self) {
        self.level = self.target_level;
        self.color = self.target_color;
        self.stereo_spread = self.target_stereo_spread;
        self.started = false;
        self.rng = [0x1234_5678, 0x8765_4321];
        self.lowpass = [0.0; 2];
    }

    pub fn process_sample(&mut self) -> [f32; 2] {
        self.started = true;
        self.level += (self.target_level - self.level) * self.smooth;
        self.color += (self.target_color - self.color) * self.smooth;
        self.stereo_spread += (self.target_stereo_spread - self.stereo_spread) * self.smooth;
        let cutoff = 16_000.0 + self.color * (600.0 - 16_000.0);
        let two_pi_cutoff = 2.0 * std::f32::consts::PI * cutoff;
        let a = (two_pi_cutoff / (two_pi_cutoff + self.sample_rate)).clamp(0.0001, 1.0);
        let mut output = [0.0; 2];
        for (channel, item) in output.iter_mut().enumerate() {
            let mut x = self.rng[channel];
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            self.rng[channel] = x;
            let n = (x as f32) * (1.0f32 / 4_294_967_295.0f32) * 2.0 - 1.0;
            self.lowpass[channel] += a * (n - self.lowpass[channel]);
            *item = self.lowpass[channel] * self.level;
        }
        if self.stereo_spread >= 1.0 - 1e-6 {
            output
        } else if self.stereo_spread <= 1e-6 {
            [output[0], output[0]]
        } else {
            let angle = self.stereo_spread * std::f32::consts::FRAC_PI_2;
            [output[0], output[0] * angle.cos() + output[1] * angle.sin()]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_restarts_noise_at_current_level_and_color() {
        let mut noise = NoiseGenerator::new(48_000.0, 0.1, 0.2);
        assert!(noise.set_parameter(0, 0.7));
        assert!(noise.set_parameter(1, 0.8));
        for _ in 0..1024 {
            noise.process_sample();
        }
        noise.reset();
        let mut fresh = NoiseGenerator::new(48_000.0, 0.7, 0.8);
        for _ in 0..128 {
            assert_eq!(noise.process_sample(), fresh.process_sample());
        }
    }

    #[test]
    fn seeded_noise_is_repeatable_and_stereo_independent() {
        let mut a = NoiseGenerator::new(48_000.0, 0.5, 0.3);
        let mut b = NoiseGenerator::new(48_000.0, 0.5, 0.3);
        for _ in 0..1024 {
            let first = a.process_sample();
            assert_eq!(first, b.process_sample());
            assert_ne!(first[0], first[1]);
        }
    }

    #[test]
    fn stereo_spread_zero_produces_bit_exact_mono_noise() {
        let mut mono = NoiseGenerator::new(48_000.0, 0.5, 0.25);
        assert!(mono.set_parameter(2, 0.0));
        assert_eq!(mono.target_parameter(2), Some(0.0));
        mono.reset();
        let mut saw_nonzero = false;
        for _ in 0..1024 {
            let frame = mono.process_sample();
            assert_eq!(frame[0], frame[1], "stereoSpread=0 must produce exact L==R");
            if frame[0].abs() > 0.01 {
                saw_nonzero = true;
            }
        }
        assert!(saw_nonzero, "mono noise should emit audible signal");
    }
}
