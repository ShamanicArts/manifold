//! Scalar stereo port of the legacy LimiterNode, including its block-averaged
//! gain-reduction meter. All processing state is owned by the prepared graph.

pub const PARAM_COUNT: usize = 5;

pub fn defaults() -> [f32; PARAM_COUNT] {
    [-1.0, 60.0, 0.0, 0.2, 1.0]
}

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let Some(target) = params.get_mut(id as usize) else {
        return false;
    };
    *target = match id {
        0 => value.clamp(-24.0, 0.0),
        1 => value.clamp(1.0, 500.0),
        2 => value.clamp(0.0, 18.0),
        3 | 4 => value.clamp(0.0, 1.0),
        _ => unreachable!(),
    };
    true
}

/// Maximum lookahead window in milliseconds (0 = legacy zero-latency mode).
pub const MAX_LOOKAHEAD_MS: f32 = 10.0;

pub struct Limiter {
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smooth: f32,
    sample_rate: f32,
    gain: f32,
    reduction_db: f32,
    lookahead_samples: usize,
    delay_l: Vec<f32>,
    delay_r: Vec<f32>,
    peak_ring: Vec<f32>,
    ring_write: usize,
}

impl Limiter {
    pub fn new(sample_rate: f32, values: [f32; PARAM_COUNT]) -> Self {
        Self::with_lookahead_ms(sample_rate, values, 0.0)
    }

    pub fn with_lookahead_ms(
        sample_rate: f32,
        values: [f32; PARAM_COUNT],
        lookahead_ms: f32,
    ) -> Self {
        let mut target = defaults();
        for (id, value) in values.into_iter().enumerate() {
            assert!(set_value(&mut target, id as u32, value));
        }
        let sr = if sample_rate.is_finite() && sample_rate > 1.0 {
            sample_rate
        } else {
            48_000.0
        };
        let la_ms = if lookahead_ms.is_finite() {
            lookahead_ms.clamp(0.0, MAX_LOOKAHEAD_MS)
        } else {
            0.0
        };
        let lookahead_samples = (la_ms * 0.001 * sr).round() as usize;
        let cap = lookahead_samples.max(1);
        Self {
            target,
            current: target,
            smooth: (1.0 - (-1.0 / (0.01 * sr as f64)).exp() as f32).clamp(0.0001, 1.0),
            sample_rate: sr,
            gain: 1.0,
            reduction_db: 0.0,
            lookahead_samples,
            delay_l: if lookahead_samples > 0 {
                vec![0.0; cap]
            } else {
                Vec::new()
            },
            delay_r: if lookahead_samples > 0 {
                vec![0.0; cap]
            } else {
                Vec::new()
            },
            peak_ring: if lookahead_samples > 0 {
                vec![0.0; cap]
            } else {
                Vec::new()
            },
            ring_write: 0,
        }
    }

    pub fn latency_samples(&self) -> usize {
        self.lookahead_samples
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn reset(&mut self) {
        self.current = self.target;
        self.gain = 1.0;
        self.reduction_db = 0.0;
        self.delay_l.fill(0.0);
        self.delay_r.fill(0.0);
        self.peak_ring.fill(0.0);
        self.ring_write = 0;
    }

    pub fn process_sample(&mut self, input: [f32; 2]) -> [f32; 2] {
        for id in 0..PARAM_COUNT {
            self.current[id] += (self.target[id] - self.current[id]) * self.smooth;
        }
        let [threshold_db, release_ms, makeup_db, soft_clip, mix] = self.current;
        let threshold = 10.0_f32.powf(threshold_db / 20.0);
        let makeup = 10.0_f32.powf(makeup_db / 20.0);
        let in_peak = input[0].abs().max(input[1].abs());
        let (dry, peak) = if self.lookahead_samples > 0 {
            let idx = self.ring_write;
            let delayed = [self.delay_l[idx], self.delay_r[idx]];
            self.delay_l[idx] = input[0];
            self.delay_r[idx] = input[1];
            self.peak_ring[idx] = in_peak;
            self.ring_write = if idx + 1 == self.lookahead_samples {
                0
            } else {
                idx + 1
            };
            let mut window_peak = 0.0f32;
            for &p in &self.peak_ring {
                if p > window_peak {
                    window_peak = p;
                }
            }
            (delayed, window_peak)
        } else {
            (input, in_peak)
        };
        let target_gain = if peak > threshold && peak > 0.0 {
            threshold / peak
        } else {
            1.0
        };
        let release = (-1.0 / ((release_ms * 0.001).max(0.0001) * self.sample_rate)).exp();
        if self.lookahead_samples > 0 {
            let next_gain = if target_gain < self.gain {
                let attack = (-4.0 / self.lookahead_samples as f32).exp();
                attack * self.gain + (1.0 - attack) * target_gain
            } else {
                release * self.gain + (1.0 - release) * target_gain
            };
            let dry_peak = dry[0].abs().max(dry[1].abs());
            let hard_cap = if dry_peak > threshold && dry_peak > 0.0 {
                threshold / dry_peak
            } else {
                1.0
            };
            self.gain = next_gain.min(hard_cap);
        } else if target_gain < self.gain {
            self.gain = target_gain;
        } else {
            self.gain = release * self.gain + (1.0 - release) * target_gain;
        }
        let mut wet = [dry[0] * self.gain * makeup, dry[1] * self.gain * makeup];
        if soft_clip > 0.0001 {
            let drive = 1.0 + soft_clip * 6.0;
            wet[0] = (wet[0] * drive).tanh() / drive;
            wet[1] = (wet[1] * drive).tanh() / drive;
        }
        [
            dry[0] * (1.0 - mix) + wet[0] * mix,
            dry[1] * (1.0 - mix) + wet[1] * mix,
        ]
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [left, right] = input;
        let [out_left, out_right] = output;
        let mut reduction = 0.0;
        for frame in 0..left.len() {
            let value = self.process_sample([left[frame], right[frame]]);
            out_left[frame] = value[0];
            out_right[frame] = value[1];
            reduction += -20.0 * self.gain.max(0.000001).log10();
        }
        self.reduction_db = if left.is_empty() {
            0.0
        } else {
            reduction / left.len() as f32
        };
    }

    pub fn gain_reduction_db(&self) -> f32 {
        self.reduction_db
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_stereo_peak_and_reports_block_average_reduction() {
        let mut limiter = Limiter::new(48_000.0, [-6.0, 60.0, 0.0, 0.0, 1.0]);
        let left = [0.9; 128];
        let right = [0.3; 128];
        let mut out_left = [0.0; 128];
        let mut out_right = [0.0; 128];
        limiter.process_planar([&left, &right], [&mut out_left, &mut out_right]);
        assert!(
            out_left
                .iter()
                .all(|sample| *sample <= 10.0_f32.powf(-6.0 / 20.0) + 1e-6)
        );
        assert!(limiter.gain_reduction_db() > 0.0);
        assert!(!limiter.set_parameter(0, f32::NAN));
    }

    #[test]
    fn lookahead_reports_exact_pdc_and_pre_attenuates_sudden_transients() {
        let mut limiter = Limiter::with_lookahead_ms(48_000.0, [-6.0, 60.0, 0.0, 0.0, 1.0], 5.0);
        assert_eq!(limiter.latency_samples(), 240);
        let threshold = 10.0_f32.powf(-6.0 / 20.0);
        let mut left = vec![0.1f32; 1024];
        for s in &mut left[300..500] {
            *s = 2.0; // sudden +12 dB brick transient
        }
        let right = left.clone();
        let mut out_l = vec![0.0f32; 1024];
        let mut out_r = vec![0.0f32; 1024];
        limiter.process_planar([&left, &right], [&mut out_l, &mut out_r]);
        // Output never exceeds ceiling.
        let max_out = out_l.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
        assert!(
            max_out <= threshold + 1e-4,
            "lookahead limiter overshot ceiling: {max_out} > {threshold}"
        );
        // Transient arrives at output index 300 + 240 = 540, and pre-attenuation
        // already reduced the quiet 0.1 floor smoothly BEFORE sample 540.
        assert!(
            out_l[500] < 0.09,
            "lookahead must pre-attenuate smoothly before transient arrives (got {})",
            out_l[500]
        );
    }
}
