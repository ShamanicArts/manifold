//! Scalar port of the legacy CompressorNode. The detector envelope is shared by
//! the two channels and attack/release coefficients are fixed at preparation.

pub const PARAM_COUNT: usize = 13;

pub const DEFAULTS: [f32; PARAM_COUNT] = [
    -12.0, 4.0, 10.0, 100.0, 0.0, 0.0, 1.0, 0.0, 0.0, 20.0, 1.0, 0.0, 20_000.0,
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
        12 => value.clamp(60.0, 20_000.0),
        _ => unreachable!(),
    };
    true
}

use manifold_node::dsp_math::{fast_db_to_lin, fast_lin_to_db};

pub const MAX_LOOKAHEAD_MS: f32 = 10.0;

pub struct Compressor {
    sample_rate: f32,
    params: [f32; PARAM_COUNT],
    attack_alpha: f64,
    release_alpha: f64,
    threshold_lin: f32,
    knee_min_lin: f32,
    makeup_target: f32,
    makeup_current: f32,
    makeup_alpha: f32,
    slope: f32,
    envelope: f64,
    sc_hpf_alpha: f32,
    sc_lpf_alpha: f32,
    sc_hpf_prev_in: [f32; 2],
    sc_hpf_prev_out: [f32; 2],
    sc_lpf_state: [f32; 2],
    lookahead_ms: f32,
    delay_samples: usize,
    delay_l: Vec<f32>,
    delay_r: Vec<f32>,
    delay_pos: usize,
}

impl Compressor {
    fn timing_alpha(sample_rate: f32, milliseconds: f32) -> f64 {
        let seconds = f64::from(milliseconds) * 0.001;
        let samples = (f64::from(sample_rate) * seconds).max(1e-6);
        (1.0 - (-1.0_f64 / samples).exp()).clamp(1.0e-7, 0.9999)
    }

    fn one_pole_hpf_alpha(sample_rate: f32, cutoff_hz: f32) -> f32 {
        let sr = f64::from(sample_rate.max(1.0));
        let fc = f64::from(cutoff_hz.clamp(20.0, 1000.0)).min(sr * 0.45);
        let rc = 1.0 / (std::f64::consts::TAU * fc);
        let dt = 1.0 / sr;
        (rc / (rc + dt)) as f32
    }

    fn one_pole_lpf_alpha(sample_rate: f32, cutoff_hz: f32) -> f32 {
        let sr = f64::from(sample_rate.max(1.0));
        let fc = f64::from(cutoff_hz.clamp(60.0, 20_000.0)).min(sr * 0.45);
        (1.0 - (-std::f64::consts::TAU * fc / sr).exp()).clamp(1e-5, 1.0) as f32
    }

    #[inline]
    fn compute_reduction_db(level: f32, threshold: f32, knee: f32, slope: f32) -> f64 {
        if level <= 1e-12 {
            return 0.0;
        }
        let over = fast_lin_to_db(level) - threshold;
        if knee <= 1e-4 {
            if over > 0.0 {
                f64::from(over * slope)
            } else {
                0.0
            }
        } else {
            let half = 0.5 * knee;
            if over <= -half {
                0.0
            } else if over >= half {
                f64::from(over * slope)
            } else {
                let d = over + half;
                f64::from((d * d) / (2.0 * knee) * slope)
            }
        }
    }

    pub fn new(sample_rate: f32, values: [f32; PARAM_COUNT]) -> Self {
        Self::with_lookahead(sample_rate, values, 0.0)
    }

    pub fn with_lookahead(sample_rate: f32, values: [f32; PARAM_COUNT], lookahead_ms: f32) -> Self {
        let mut params = defaults();
        for (id, value) in values.into_iter().enumerate() {
            assert!(set_value(&mut params, id as u32, value));
        }
        let sr = sample_rate.max(1.0);
        let lookahead = if lookahead_ms.is_finite() {
            lookahead_ms.clamp(0.0, MAX_LOOKAHEAD_MS)
        } else {
            0.0
        };
        let delay_samples = ((lookahead * 0.001) * sr).round() as usize;
        let makeup_lin = 10.0_f32.powf(params[5] * 0.05);
        Self {
            sample_rate: sr,
            attack_alpha: Self::timing_alpha(sr, params[2]),
            release_alpha: Self::timing_alpha(sr, params[3]),
            threshold_lin: 10.0_f32.powf(params[0] * 0.05),
            knee_min_lin: 10.0_f32.powf((params[0] - 0.5 * params[4]) * 0.05),
            makeup_target: makeup_lin,
            makeup_current: makeup_lin,
            makeup_alpha: Self::timing_alpha(sr, 5.0) as f32,
            slope: 1.0 - 1.0 / params[1],
            sc_hpf_alpha: Self::one_pole_hpf_alpha(sr, params[9]),
            sc_lpf_alpha: Self::one_pole_lpf_alpha(sr, params[12]),
            sc_hpf_prev_in: [0.0; 2],
            sc_hpf_prev_out: [0.0; 2],
            sc_lpf_state: [0.0; 2],
            lookahead_ms: lookahead,
            delay_samples,
            delay_l: vec![0.0; delay_samples],
            delay_r: vec![0.0; delay_samples],
            delay_pos: 0,
            params,
            envelope: 0.0,
        }
    }

    pub fn latency_samples(&self) -> usize {
        self.delay_samples
    }

    pub fn reprepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(1.0);
        self.attack_alpha = Self::timing_alpha(self.sample_rate, self.params[2]);
        self.release_alpha = Self::timing_alpha(self.sample_rate, self.params[3]);
        self.makeup_alpha = Self::timing_alpha(self.sample_rate, 5.0) as f32;
        self.sc_hpf_alpha = Self::one_pole_hpf_alpha(self.sample_rate, self.params[9]);
        self.sc_lpf_alpha = Self::one_pole_lpf_alpha(self.sample_rate, self.params[12]);
        let delay_samples = ((self.lookahead_ms * 0.001) * self.sample_rate).round() as usize;
        if delay_samples != self.delay_samples {
            self.delay_samples = delay_samples;
            self.delay_l = vec![0.0; delay_samples];
            self.delay_r = vec![0.0; delay_samples];
            self.delay_pos = 0;
        }
    }

    pub fn reset(&mut self) {
        self.envelope = 0.0;
        self.makeup_current = self.makeup_target;
        self.sc_hpf_prev_in = [0.0; 2];
        self.sc_hpf_prev_out = [0.0; 2];
        self.sc_lpf_state = [0.0; 2];
        self.delay_l.fill(0.0);
        self.delay_r.fill(0.0);
        self.delay_pos = 0;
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
            0 => {
                self.threshold_lin = 10.0_f32.powf(self.params[0] * 0.05);
                self.knee_min_lin = 10.0_f32.powf((self.params[0] - 0.5 * self.params[4]) * 0.05);
            }
            1 => self.slope = 1.0 - 1.0 / self.params[1],
            2 => self.attack_alpha = Self::timing_alpha(self.sample_rate, self.params[2]),
            3 => self.release_alpha = Self::timing_alpha(self.sample_rate, self.params[3]),
            4 => self.knee_min_lin = 10.0_f32.powf((self.params[0] - 0.5 * self.params[4]) * 0.05),
            5 => self.makeup_target = 10.0_f32.powf(self.params[5] * 0.05),
            9 => self.sc_hpf_alpha = Self::one_pole_hpf_alpha(self.sample_rate, self.params[9]),
            12 => self.sc_lpf_alpha = Self::one_pole_lpf_alpha(self.sample_rate, self.params[12]),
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
        if in_peak < 1e-7 && self.delay_samples == 0 {
            out_left[..frames].fill(0.0);
            out_right[..frames].fill(0.0);
            if !use_sidechain && self.envelope < 1e-5 {
                self.envelope = 0.0;
                return;
            }
        }

        let threshold = self.params[0];
        let knee = self.params[4];
        let detect_min_lin = if knee <= 1e-4 {
            self.threshold_lin
        } else {
            self.knee_min_lin
        };
        let slope = self.slope;
        let makeup_target = self.makeup_target;
        let makeup_alpha = self.makeup_alpha;
        let mut makeup_lin = self.makeup_current;
        let mix = self.params[10];
        let dry_mix = 1.0 - mix;
        let atk = self.attack_alpha;
        let rel = self.release_alpha;
        let mut env = self.envelope;
        let use_hpf = self.params[9] > 20.5;
        let use_lpf = self.params[12] < 19_900.0;
        let hpf_a = self.sc_hpf_alpha;
        let lpf_a = self.sc_lpf_alpha;
        let mut hpf_in = self.sc_hpf_prev_in;
        let mut hpf_out = self.sc_hpf_prev_out;
        let mut lpf_st = self.sc_lpf_state;

        #[inline]
        #[allow(clippy::too_many_arguments)] // Inner per-sample sidechain HPF/LPF kernel
        fn filter_key(
            x: f32,
            ch: usize,
            use_hpf: bool,
            use_lpf: bool,
            hpf_a: f32,
            lpf_a: f32,
            hpf_in: &mut [f32; 2],
            hpf_out: &mut [f32; 2],
            lpf_st: &mut [f32; 2],
        ) -> f32 {
            let mut y = x;
            if use_hpf {
                let hp = hpf_a * (hpf_out[ch] + y - hpf_in[ch]);
                hpf_in[ch] = y;
                hpf_out[ch] = if hp.abs() < 1e-24 { 0.0 } else { hp };
                y = hpf_out[ch];
            }
            if use_lpf {
                let lp = lpf_st[ch] + lpf_a * (y - lpf_st[ch]);
                lpf_st[ch] = if lp.abs() < 1e-24 { 0.0 } else { lp };
                y = lpf_st[ch];
            }
            y
        }

        if in_peak < 1e-7 && self.delay_samples == 0 {
            // Audio input is silent (e.g. idle sidechain ducker): keep detector envelope accurate
            // without running output gain math.
            for frame in 0..frames {
                let kl = filter_key(
                    key_left[frame],
                    0,
                    use_hpf,
                    use_lpf,
                    hpf_a,
                    lpf_a,
                    &mut hpf_in,
                    &mut hpf_out,
                    &mut lpf_st,
                );
                let kr = filter_key(
                    key_right[frame],
                    1,
                    use_hpf,
                    use_lpf,
                    hpf_a,
                    lpf_a,
                    &mut hpf_in,
                    &mut hpf_out,
                    &mut lpf_st,
                );
                let level = kl.abs().max(kr.abs());
                let target_reduction = if level > detect_min_lin {
                    Self::compute_reduction_db(level, threshold, knee, slope)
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
            self.sc_hpf_prev_in = hpf_in;
            self.sc_hpf_prev_out = hpf_out;
            self.sc_lpf_state = lpf_st;
            return;
        }

        for frame in 0..frames {
            // One detector for both channels, updated once per frame: the timing
            // controls mean what they say and the image does not lean.
            let kl = filter_key(
                key_left[frame],
                0,
                use_hpf,
                use_lpf,
                hpf_a,
                lpf_a,
                &mut hpf_in,
                &mut hpf_out,
                &mut lpf_st,
            );
            let kr = filter_key(
                key_right[frame],
                1,
                use_hpf,
                use_lpf,
                hpf_a,
                lpf_a,
                &mut hpf_in,
                &mut hpf_out,
                &mut lpf_st,
            );
            let level = kl.abs().max(kr.abs());
            let target_reduction = if level > detect_min_lin {
                Self::compute_reduction_db(level, threshold, knee, slope)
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
            let (dl, dr) = if self.delay_samples > 0 {
                let idx = self.delay_pos;
                let out_l = self.delay_l[idx];
                let out_r = self.delay_r[idx];
                self.delay_l[idx] = left[frame];
                self.delay_r[idx] = right[frame];
                self.delay_pos = if idx + 1 == self.delay_samples {
                    0
                } else {
                    idx + 1
                };
                (out_l, out_r)
            } else {
                (left[frame], right[frame])
            };
            out_left[frame] = dl * gain;
            out_right[frame] = dr * gain;
        }
        self.envelope = env;
        self.makeup_current = makeup_lin;
        self.sc_hpf_prev_in = hpf_in;
        self.sc_hpf_prev_out = hpf_out;
        self.sc_lpf_state = lpf_st;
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

    #[test]
    fn soft_knee_and_sidechain_hpf_lpf_shape_detector_response() {
        let sr = 48_000.0;
        let frames = 2_048;

        // 1. Soft knee compresses gently at threshold (0 dB over -> hard knee gives 0 dB GR, 12 dB knee gives > 1 dB GR).
        let level_at_thresh = 10.0_f32.powf(-12.0 * 0.05);
        let sig = vec![level_at_thresh; frames];
        let mut hard = Compressor::new(sr, defaults());
        hard.set_parameter(0, -12.0);
        hard.set_parameter(1, 8.0);
        hard.set_parameter(2, 0.5);
        hard.set_parameter(4, 0.0);
        let mut soft = Compressor::new(sr, defaults());
        soft.set_parameter(0, -12.0);
        soft.set_parameter(1, 8.0);
        soft.set_parameter(2, 0.5);
        soft.set_parameter(4, 12.0);
        let (mut ol, mut or) = (vec![0.0; frames], vec![0.0; frames]);
        hard.process_planar([&sig, &sig], [&mut ol, &mut or]);
        soft.process_planar([&sig, &sig], [&mut ol, &mut or]);
        assert!(hard.gain_reduction_db().abs() < 0.05);
        // At threshold (over=0) with knee=12 dB and ratio=8 (slope=7/8), exact quadratic soft-knee GR is:
        // (6^2 / 24) * 0.875 = 1.3125 dB.
        assert!(
            (soft.gain_reduction_db() + 1.3125).abs() < 0.05,
            "12 dB soft knee at threshold must equal -1.3125 dB, got {} dB",
            soft.gain_reduction_db()
        );

        // 2. Sidechain LPF (120 Hz) extracts kick (60 Hz) while rejecting hi-hat (8 kHz)!
        let kick: Vec<f32> = (0..frames)
            .map(|i| (std::f32::consts::TAU * 60.0 * i as f32 / sr).sin() * 0.9)
            .collect();
        let hat: Vec<f32> = (0..frames)
            .map(|i| (std::f32::consts::TAU * 8_000.0 * i as f32 / sr).sin() * 0.9)
            .collect();
        let pad = vec![0.5; frames];

        let mut sc_kick_only = Compressor::new(sr, defaults());
        sc_kick_only.set_parameter(0, -18.0);
        sc_kick_only.set_parameter(1, 8.0);
        sc_kick_only.set_parameter(2, 1.0);
        sc_kick_only.set_parameter(11, 1.0); // external sidechain
        sc_kick_only.set_parameter(12, 120.0); // 120 Hz LPF
        sc_kick_only.process_planar_with_sidechain(
            [&pad, &pad],
            Some([&hat, &hat]),
            [&mut ol, &mut or],
        );
        let hat_gr = sc_kick_only.gain_reduction_db();

        sc_kick_only.reset();
        sc_kick_only.process_planar_with_sidechain(
            [&pad, &pad],
            Some([&kick, &kick]),
            [&mut ol, &mut or],
        );
        let kick_gr = sc_kick_only.gain_reduction_db();
        assert!(
            kick_gr < hat_gr - 6.0,
            "120 Hz sidechain LPF must duck heavily on 60 Hz kick ({kick_gr:.2} dB) vs 8 kHz hat ({hat_gr:.2} dB)"
        );

        // 3. Sidechain HPF (500 Hz) ignores 60 Hz sub while triggering on 4 kHz snare/hat!
        let mut sc_hpf = Compressor::new(sr, defaults());
        sc_hpf.set_parameter(0, -18.0);
        sc_hpf.set_parameter(1, 8.0);
        sc_hpf.set_parameter(2, 1.0);
        sc_hpf.set_parameter(9, 500.0); // 500 Hz HPF
        sc_hpf.set_parameter(11, 1.0);
        sc_hpf.process_planar_with_sidechain(
            [&pad, &pad],
            Some([&kick, &kick]),
            [&mut ol, &mut or],
        );
        let sub_gr = sc_hpf.gain_reduction_db();
        sc_hpf.reset();
        sc_hpf.process_planar_with_sidechain([&pad, &pad], Some([&hat, &hat]), [&mut ol, &mut or]);
        let bright_gr = sc_hpf.gain_reduction_db();
        assert!(
            bright_gr < sub_gr - 6.0,
            "500 Hz sidechain HPF must reject 60 Hz sub ({sub_gr:.2} dB) vs 8 kHz hat ({bright_gr:.2} dB)"
        );
    }

    #[test]
    fn lookahead_reports_latency_and_ducks_transient_without_peak_leak() {
        let sr = 48_000.0;
        let frames = 512;
        // Sudden loud burst starting at sample 64.
        let mut sig = vec![0.0_f32; frames];
        for s in &mut sig[64..256] {
            *s = 1.0;
        }

        let mut no_la = Compressor::with_lookahead(sr, defaults(), 0.0);
        let mut with_la = Compressor::with_lookahead(sr, defaults(), 3.0);
        assert_eq!(no_la.latency_samples(), 0);
        assert_eq!(with_la.latency_samples(), 144); // 3 ms @ 48 kHz

        for c in [&mut no_la, &mut with_la] {
            c.set_parameter(0, -24.0); // threshold -24 dB
            c.set_parameter(1, 20.0); // heavy ratio
            c.set_parameter(2, 1.5); // 1.5 ms attack
            c.set_parameter(3, 50.0);
            c.set_parameter(4, 0.0); // hard knee
            c.set_parameter(5, 0.0); // 0 dB makeup
        }

        let (mut ol0, mut or0) = (vec![0.0; frames], vec![0.0; frames]);
        let (mut ol1, mut or1) = (vec![0.0; frames], vec![0.0; frames]);
        no_la.process_planar([&sig, &sig], [&mut ol0, &mut or0]);
        with_la.process_planar([&sig, &sig], [&mut ol1, &mut or1]);

        let peak_no_la = ol0.iter().fold(0.0_f32, |m, &x| m.max(x.abs()));
        let peak_with_la = ol1.iter().fold(0.0_f32, |m, &x| m.max(x.abs()));
        assert!(
            peak_no_la > 0.9,
            "without lookahead, 1.5 ms attack lets initial transient leak: {peak_no_la}"
        );
        assert!(
            peak_with_la < 0.25,
            "3 ms lookahead must duck the delayed transient before it arrives: {peak_with_la}"
        );
    }
}
