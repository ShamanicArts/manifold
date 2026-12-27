//! Scalar port of the legacy CompressorNode. The detector envelope is shared by
//! the two channels and attack/release coefficients are fixed at preparation.

pub const PARAM_COUNT: usize = 12;

pub const DEFAULTS: [f32; PARAM_COUNT] = [
    -12.0, 4.0, 10.0, 100.0, 6.0, 0.0, 1.0, 0.0, 0.0, 20.0, 1.0, 0.0,
];

pub fn defaults() -> [f32; PARAM_COUNT] {
    DEFAULTS
}

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let index = id as usize;
    if index >= PARAM_COUNT {
        return false;
    }
    params[index] = match id {
        0 => value.clamp(-60.0, 0.0),
        1 => value.clamp(1.0, 100.0),
        2 => value.clamp(0.01, 500.0),
        3 => value.clamp(1.0, 5000.0),
        4 => value.clamp(0.0, 20.0),
        5 => value.clamp(0.0, 40.0),
        6 => f32::from(value >= 0.5),
        7 | 8 => value.round(),
        9 => value.clamp(20.0, 1000.0),
        10 => value.clamp(0.0, 1.0),
        11 => f32::from(value >= 0.5),
        _ => unreachable!(),
    };
    true
}

use manifold_node::dsp_math::{fast_db_to_lin, fast_lin_to_db};

pub struct Compressor {
    sample_rate: f32,
    params: [f32; PARAM_COUNT],
    attack_alpha: f64,
    release_alpha: f64,
    threshold_lin: f32,
    makeup_target: f32,
    makeup_current: f32,
    makeup_alpha: f32,
    slope: f32,
    envelope: f64,
}

impl Compressor {
    fn timing_alpha(sample_rate: f32, milliseconds: f32) -> f64 {
        let seconds = f64::from(milliseconds) * 0.001;
        let samples = (f64::from(sample_rate) * seconds).max(1e-6);
        (1.0 - (-1.0_f64 / samples).exp()).clamp(1.0e-7, 0.9999)
    }

    pub fn new(sample_rate: f32, values: [f32; PARAM_COUNT]) -> Self {
        let mut params = defaults();
        for (id, value) in values.into_iter().enumerate() {
            assert!(set_value(&mut params, id as u32, value));
        }
        let sr = sample_rate.max(1.0);
        let makeup_lin = 10.0_f32.powf(params[5] * 0.05);
        Self {
            sample_rate: sr,
            attack_alpha: Self::timing_alpha(sr, params[2]),
            release_alpha: Self::timing_alpha(sr, params[3]),
            threshold_lin: 10.0_f32.powf(params[0] * 0.05),
            makeup_target: makeup_lin,
            makeup_current: makeup_lin,
            makeup_alpha: Self::timing_alpha(sr, 5.0) as f32,
            slope: 1.0 - 1.0 / params[1],
            params,
            envelope: 0.0,
        }
    }

    pub fn reprepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(1.0);
        self.attack_alpha = Self::timing_alpha(self.sample_rate, self.params[2]);
        self.release_alpha = Self::timing_alpha(self.sample_rate, self.params[3]);
        self.makeup_alpha = Self::timing_alpha(self.sample_rate, 5.0) as f32;
    }

    pub fn reset(&mut self) {
        self.envelope = 0.0;
        self.makeup_current = self.makeup_target;
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.params.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !set_value(&mut self.params, id, value) {
            return false;
        }
        match id {
            0 => self.threshold_lin = 10.0_f32.powf(self.params[0] * 0.05),
            1 => self.slope = 1.0 - 1.0 / self.params[1],
            2 => self.attack_alpha = Self::timing_alpha(self.sample_rate, self.params[2]),
            3 => self.release_alpha = Self::timing_alpha(self.sample_rate, self.params[3]),
            5 => self.makeup_target = 10.0_f32.powf(self.params[5] * 0.05),
            _ => {}
        }
        true
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        self.process_planar_with_sidechain(input, None, output);
    }

    pub fn process_planar_with_sidechain(
        &mut self,
        input: [&[f32]; 2],
        sidechain: Option<[&[f32]; 2]>,
        output: [&mut [f32]; 2],
    ) {
        let [left, right] = input;
        let use_sidechain = self.params[11] >= 0.5 && sidechain.is_some();
        let [key_left, key_right] = if use_sidechain {
            sidechain.unwrap_or(input)
        } else {
            input
        };
        let [out_left, out_right] = output;
        let frames = left
            .len()
            .min(right.len())
            .min(out_left.len())
            .min(out_right.len());

        // Fast check for silent audio input: skip per-sample gain math when output is guaranteed zero.
        let mut in_peak = 0.0_f32;
        for i in 0..frames {
            let p = left[i].abs().max(right[i].abs());
            if p > in_peak {
                in_peak = p;
            }
        }
        if in_peak < 1e-7 {
            out_left[..frames].fill(0.0);
            out_right[..frames].fill(0.0);
            if !use_sidechain && self.envelope < 1e-5 {
                self.envelope = 0.0;
                return;
            }
        }

        let threshold = self.params[0];
        let threshold_lin = self.threshold_lin;
        let slope = self.slope;
        let makeup_target = self.makeup_target;
        let makeup_alpha = self.makeup_alpha;
        let mut makeup_lin = self.makeup_current;
        let mix = self.params[10];
        let dry_mix = 1.0 - mix;
        let atk = self.attack_alpha;
        let rel = self.release_alpha;
        let mut env = self.envelope;

        if in_peak < 1e-7 {
            // Audio input is silent (e.g. idle sidechain ducker): keep detector envelope accurate
            // without running output gain math.
            for frame in 0..frames {
                let level = key_left[frame].abs().max(key_right[frame].abs());
                let target_reduction = if level > threshold_lin {
                    f64::from((fast_lin_to_db(level) - threshold) * slope)
                } else {
                    0.0
                };
                if target_reduction > env {
                    env += atk * (target_reduction - env);
                } else {
                    env += rel * (target_reduction - env);
                }
                makeup_lin += (makeup_target - makeup_lin) * makeup_alpha;
            }
            self.envelope = if env < 1e-6 { 0.0 } else { env };
            self.makeup_current = makeup_lin;
            return;
        }

        for frame in 0..frames {
            // One detector for both channels, updated once per frame: the timing
            // controls mean what they say and the image does not lean.
            let level = key_left[frame].abs().max(key_right[frame].abs());
            let target_reduction = if level > threshold_lin {
                f64::from((fast_lin_to_db(level) - threshold) * slope)
            } else {
                0.0
            };
            if target_reduction > env {
                env += atk * (target_reduction - env);
            } else {
                env += rel * (target_reduction - env);
            }
            makeup_lin += (makeup_target - makeup_lin) * makeup_alpha;
            let gain = if env < 1e-5 {
                makeup_lin
            } else {
                fast_db_to_lin(-(env as f32)) * makeup_lin
            };
            let gain = dry_mix + gain * mix;
            out_left[frame] = left[frame] * gain;
            out_right[frame] = right[frame] * gain;
        }
        self.envelope = env;
        self.makeup_current = makeup_lin;
    }

    /// Legacy telemetry is negative dB for reduction.
    pub fn gain_reduction_db(&self) -> f32 {
        -(self.envelope as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compresses_stereo_and_reports_reduction() {
        let mut compressor = Compressor::new(48_000.0, defaults());
        let left = [0.9; 512];
        let right = [0.7; 512];
        let mut out_left = [0.0; 512];
        let mut out_right = [0.0; 512];
        compressor.process_planar([&left, &right], [&mut out_left, &mut out_right]);
        assert!(out_left[511] < 0.9 && out_right[511] < 0.7);
        assert!(compressor.gain_reduction_db() < 0.0);
        assert!(!compressor.set_parameter(0, f32::NAN));
    }

    #[test]
    fn live_attack_and_release_update_envelope_response() {
        let measure = |attack_ms: f32, release_ms: f32| -> (f32, f32) {
            let mut comp = Compressor::new(48_000.0, defaults());
            assert!(comp.set_parameter(0, -24.0));
            assert!(comp.set_parameter(1, 10.0));
            assert!(comp.set_parameter(2, attack_ms));
            assert!(comp.set_parameter(3, release_ms));
            let burst = [0.9; 240]; // 5 ms burst
            let mut out_l = [0.0; 240];
            let mut out_r = [0.0; 240];
            comp.process_planar([&burst, &burst], [&mut out_l, &mut out_r]);
            let after_attack_gr = comp.gain_reduction_db();

            let silence = [0.0; 1_200]; // 25 ms silence
            let mut sil_l = [0.0; 1_200];
            let mut sil_r = [0.0; 1_200];
            comp.process_planar([&silence, &silence], [&mut sil_l, &mut sil_r]);
            let after_release_gr = comp.gain_reduction_db();
            (after_attack_gr, after_release_gr)
        };

        let (fast_atk, fast_rel) = measure(0.5, 5.0);
        let (slow_atk, slow_rel) = measure(120.0, 500.0);
        // Fast attack clamps much harder (more negative dB) after 5 ms than slow attack.
        assert!(
            fast_atk < slow_atk - 5.0,
            "expected fast attack to compress deeper: fast={fast_atk} slow={slow_atk}"
        );
        // Fast release recovers much closer to 0 dB after 25 ms silence than slow release.
        let (_, fast_rel_after_fast_atk) = measure(0.5, 5.0);
        let (_, slow_rel_after_fast_atk) = measure(0.5, 500.0);
        assert!(
            fast_rel_after_fast_atk > slow_rel_after_fast_atk + 5.0,
            "expected fast release to recover faster: fast={fast_rel_after_fast_atk} slow={slow_rel_after_fast_atk} ({fast_rel}, {slow_rel})"
        );
    }

    #[test]
    fn attack_time_matches_its_label_and_channels_share_one_gain() {
        let mut params = defaults();
        params[0] = -20.0;
        params[1] = 100.0;
        params[2] = 20.0;
        let mut comp = Compressor::new(48_000.0, params);
        // 20 ms of full-scale DC on the left only, a quiet right channel beside it.
        let (left, right) = ([1.0; 960], [0.1; 960]);
        let (mut out_left, mut out_right) = ([0.0; 960], [0.0; 960]);
        comp.process_planar([&left, &right], [&mut out_left, &mut out_right]);
        // One time constant covers 63 % of the 19.8 dB reduction.
        let reached = -comp.gain_reduction_db() / 19.8;
        assert!((reached - 0.632).abs() < 0.02, "reached {reached}");
        for frame in 0..960 {
            assert!((out_left[frame] * 0.1 - out_right[frame]).abs() < 1e-6);
        }
    }

    #[test]
    fn long_release_time_matches_label_at_48khz_and_192khz() {
        for (sr, release_ms) in [
            (48_000.0f32, 1000.0f32),
            (192_000.0, 1000.0),
            (192_000.0, 5000.0),
        ] {
            let mut params = defaults();
            params[0] = -20.0;
            params[1] = 100.0;
            params[2] = 0.5;
            params[3] = release_ms;
            let mut comp = Compressor::new(sr, params);

            // Saturate detector envelope with 20 ms full-scale burst.
            let attack_n = (sr * 0.02) as usize;
            let burst = vec![1.0f32; attack_n];
            let (mut ol, mut or) = (vec![0.0f32; attack_n], vec![0.0f32; attack_n]);
            comp.process_planar([&burst, &burst], [&mut ol, &mut or]);
            let peak_gr = -comp.gain_reduction_db();
            assert!(peak_gr > 15.0, "expected strong GR, got {peak_gr}");

            // Process exactly one release time constant of silence.
            let rel_n = (sr * release_ms * 0.001).round() as usize;
            let silence = vec![0.0f32; 4096];
            let (mut sl, mut sr_buf) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
            let mut remaining = rel_n;
            while remaining > 0 {
                let chunk = remaining.min(4096);
                comp.process_planar(
                    [&silence[..chunk], &silence[..chunk]],
                    [&mut sl[..chunk], &mut sr_buf[..chunk]],
                );
                remaining -= chunk;
            }
            let remaining_ratio = -comp.gain_reduction_db() / peak_gr;
            let expected = (-1.0_f32).exp(); // ~0.3679
            assert!(
                (remaining_ratio - expected).abs() < 0.02,
                "sr={sr} release={release_ms} ms: remaining ratio={remaining_ratio:.4} (expected ~{expected:.4})"
            );
        }
    }
}
