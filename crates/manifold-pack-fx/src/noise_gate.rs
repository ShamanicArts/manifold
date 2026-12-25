//! Stereo noise gate / expander with attack, hold, release, range floor,
//! dry/wet mix, and optional external sidechain key input.

pub struct NoiseGate {
    sample_rate: f32,
    threshold_db: f32,
    attack_ms: f32,
    hold_ms: f32,
    release_ms: f32,
    range_db: f32,
    mix: f32,
    sidechain: bool,
    attack_alpha: f64,
    release_alpha: f64,
    hold_samples: usize,
    hold_counter: usize,
    open: bool,
    gain: f64,
    meter_db: f32,
}

impl NoiseGate {
    fn alpha(sr: f32, ms: f32) -> f64 {
        let seconds = (f64::from(ms) * 0.001).max(1e-5);
        let samples = (f64::from(sr) * seconds).max(1e-6);
        (1.0 - (-1.0_f64 / samples).exp()).clamp(1.0e-7, 0.9999)
    }

    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(1.0);
        let mut node = Self {
            sample_rate: sr,
            threshold_db: -40.0,
            attack_ms: 1.0,
            hold_ms: 30.0,
            release_ms: 120.0,
            range_db: -60.0,
            mix: 1.0,
            sidechain: false,
            attack_alpha: Self::alpha(sr, 1.0),
            release_alpha: Self::alpha(sr, 120.0),
            hold_samples: (sr * 0.03).round() as usize,
            hold_counter: 0,
            open: false,
            gain: f64::from(10.0_f32.powf(-60.0 * 0.05)),
            meter_db: -60.0,
        };
        node.refresh_timings();
        node
    }

    fn refresh_timings(&mut self) {
        self.attack_alpha = Self::alpha(self.sample_rate, self.attack_ms);
        self.release_alpha = Self::alpha(self.sample_rate, self.release_ms);
        self.hold_samples = (self.sample_rate * self.hold_ms * 0.001).round() as usize;
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.threshold_db = value.clamp(-80.0, 0.0),
            1 => {
                self.attack_ms = value.clamp(0.1, 100.0);
                self.refresh_timings();
            }
            2 => {
                self.hold_ms = value.clamp(0.0, 500.0);
                self.refresh_timings();
            }
            3 => {
                self.release_ms = value.clamp(5.0, 2000.0);
                self.refresh_timings();
            }
            4 => self.range_db = value.clamp(-80.0, 0.0),
            5 => self.mix = value.clamp(0.0, 1.0),
            6 => self.sidechain = value >= 0.5,
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.threshold_db),
            1 => Some(self.attack_ms),
            2 => Some(self.hold_ms),
            3 => Some(self.release_ms),
            4 => Some(self.range_db),
            5 => Some(self.mix),
            6 => Some(if self.sidechain { 1.0 } else { 0.0 }),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        self.hold_counter = 0;
        self.open = false;
        self.gain = f64::from(10.0_f32.powf(self.range_db * 0.05));
        self.meter_db = self.range_db;
    }

    pub fn gain_reduction_db(&self) -> f32 {
        self.meter_db
    }

    pub fn process_planar(
        &mut self,
        input: [&[f32]; 2],
        sidechain: Option<[&[f32]; 2]>,
        output: [&mut [f32]; 2],
    ) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let key = if self.sidechain {
            sidechain.unwrap_or(input)
        } else {
            input
        };
        let threshold_lin = 10.0_f32.powf(self.threshold_db * 0.05);
        let floor_gain = f64::from(10.0_f32.powf(self.range_db * 0.05));
        let mix = self.mix;
        let dry = 1.0 - mix;

        for frame in 0..in_l.len().min(out_l.len()) {
            let level = key[0][frame].abs().max(key[1][frame].abs());
            // Closing takes 4 dB less than opening, so a level resting on the
            // threshold does not make the gate chatter.
            let limit = threshold_lin * if self.open { 0.63 } else { 1.0 };
            self.open = level >= limit;
            let target = if self.open {
                self.hold_counter = self.hold_samples;
                1.0_f64
            } else if self.hold_counter > 0 {
                self.hold_counter -= 1;
                1.0_f64
            } else {
                floor_gain
            };
            let alpha = if target > self.gain {
                self.attack_alpha
            } else {
                self.release_alpha
            };
            self.gain += alpha * (target - self.gain);
            let g = dry + (self.gain as f32) * mix;
            out_l[frame] = in_l[frame] * g;
            out_r[frame] = in_r[frame] * g;
        }
        self.meter_db = if self.gain > 1e-6 {
            20.0 * (self.gain as f32).log10()
        } else {
            -120.0
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closes_on_quiet_signal_and_opens_on_loud_key() {
        let mut gate = NoiseGate::new(48_000.0);
        assert!(gate.set_parameter(0, -20.0));
        assert!(gate.set_parameter(2, 0.0));
        assert!(gate.set_parameter(3, 5.0));
        let quiet = [0.001_f32; 2048];
        let mut out_l = [0.0; 2048];
        let mut out_r = [0.0; 2048];
        gate.process_planar([&quiet, &quiet], None, [&mut out_l, &mut out_r]);
        assert!(
            out_l[2047].abs() < 0.0001,
            "gate should attenuate quiet signal"
        );
        assert!(gate.gain_reduction_db() < -20.0);

        // External sidechain opens the gate for the quiet main signal.
        assert!(gate.set_parameter(6, 1.0));
        let loud_key = [0.8_f32; 512];
        let quiet_short = [0.001_f32; 512];
        let mut ol = [0.0; 512];
        let mut or = [0.0; 512];
        gate.process_planar(
            [&quiet_short, &quiet_short],
            Some([&loud_key, &loud_key]),
            [&mut ol, &mut or],
        );
        assert!(ol[511].abs() > 0.0008, "sidechain key should open gate");
    }

    #[test]
    fn long_release_time_matches_label_at_192khz() {
        let sr = 192_000.0f32;
        for release_ms in [120.0f32, 1000.0f32] {
            let mut gate = NoiseGate::new(sr);
            assert!(gate.set_parameter(0, -20.0));
            assert!(gate.set_parameter(1, 0.1));
            assert!(gate.set_parameter(2, 0.0)); // no hold
            assert!(gate.set_parameter(3, release_ms));
            assert!(gate.set_parameter(4, -60.0));

            // Open gate fully with 10 ms loud signal.
            let open_n = (sr * 0.01) as usize;
            let loud = vec![1.0f32; open_n];
            let (mut ol, mut or) = (vec![0.0f32; open_n], vec![0.0f32; open_n]);
            gate.process_planar([&loud, &loud], None, [&mut ol, &mut or]);
            let floor = 10.0_f64.powf(-60.0 * 0.05);
            let start_above = gate.gain - floor;
            assert!(start_above > 0.9, "gate did not open: gain={}", gate.gain);

            // Process exactly one release time constant of silence.
            let rel_n = (sr * release_ms * 0.001).round() as usize;
            let quiet = vec![0.0f32; 4096];
            let (mut ql, mut qr) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
            let mut remaining = rel_n;
            while remaining > 0 {
                let chunk = remaining.min(4096);
                gate.process_planar(
                    [&quiet[..chunk], &quiet[..chunk]],
                    None,
                    [&mut ql[..chunk], &mut qr[..chunk]],
                );
                remaining -= chunk;
            }
            let ratio = (gate.gain - floor) / start_above;
            let expected = (-1.0_f64).exp();
            assert!(
                (ratio - expected).abs() < 0.02,
                "NoiseGate @ 192kHz release={release_ms} ms: remaining ratio={ratio:.4} (expected ~{expected:.4})"
            );
        }
    }
}
