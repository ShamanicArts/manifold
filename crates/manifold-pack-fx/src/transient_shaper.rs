//! Dual-envelope transient shaper.
//!
//! The gap between a fast and a slow envelope is measured relative to the level
//! itself, so a ghost note gets the same treatment as a full-scale hit. Both
//! channels share one detector: the image holds still while the gain moves.

use crate::tail::block_peak;
use manifold_node::dsp_math::fast_exp2;

/// Octaves of gain at full control and a full-size transient: 12 dB either way.
const RANGE: f32 = 2.0;
/// Envelopes below this count as the noise floor and are left alone.
const FLOOR: f32 = 1.0e-3;

pub const PARAM_COUNT: usize = 4;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.5, 0.0, 1.0, 1.0];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() || id as usize >= PARAM_COUNT {
        return false;
    }
    params[id as usize] = match id {
        0 | 1 => value.clamp(-1.0, 1.0),
        2 => value.clamp(0.1, 4.0),
        3 => value.clamp(0.0, 1.0),
        _ => unreachable!(),
    };
    true
}

pub struct TransientShaper {
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smoothing: f32,
    fast_attack: f32,
    fast_release: f32,
    slow_attack: f32,
    slow_release: f32,
    fast_env: f32,
    slow_env: f32,
    gain: f32,
    gain_smoothing: f32,
    meter: f32,
}

impl TransientShaper {
    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let sample_rate = if sample_rate > 1.0 {
            sample_rate
        } else {
            44100.0
        };
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        let coefficient = |ms: f32| {
            let seconds = (ms * 0.001).max(0.0001);
            1.0 - (-1.0 / (sample_rate * seconds)).exp()
        };
        Self {
            target,
            current: target,
            smoothing: ((1.0 - (-1.0 / (0.01 * sample_rate as f64)).exp()) as f32)
                .clamp(0.0001, 1.0),
            fast_attack: coefficient(1.0),
            fast_release: coefficient(20.0),
            slow_attack: coefficient(20.0),
            slow_release: coefficient(300.0),
            fast_env: 0.0,
            slow_env: 0.0,
            gain: 0.0,
            gain_smoothing: coefficient(0.5),
            meter: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.reset_to(self.target);
    }

    pub fn reset_to(&mut self, params: [f32; PARAM_COUNT]) {
        self.target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut self.target, id as u32, value);
        }
        self.current = self.target;
        self.fast_env = 0.0;
        self.slow_env = 0.0;
        self.gain = 0.0;
        self.meter = 0.0;
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn meter(&self) -> f32 {
        self.meter
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        if block_peak(input) == 0.0 && self.fast_env.max(self.slow_env) < 1.0e-6 {
            out_l.fill(0.0);
            out_r.fill(0.0);
            self.fast_env = 0.0;
            self.slow_env = 0.0;
            self.gain = 0.0;
            self.current = self.target;
            self.meter = 0.0;
            return;
        }
        let mut transient_sum = 0.0f32;
        for frame in 0..in_l.len() {
            for (current, target) in self.current.iter_mut().zip(self.target) {
                *current += (target - *current) * self.smoothing;
            }
            let [attack, sustain, sensitivity, mix] = self.current;
            let level = in_l[frame].abs().max(in_r[frame].abs());
            let fast = if level > self.fast_env {
                self.fast_attack
            } else {
                self.fast_release
            };
            let slow = if level > self.slow_env {
                self.slow_attack
            } else {
                self.slow_release
            };
            self.fast_env += (level - self.fast_env) * fast;
            self.slow_env += (level - self.slow_env) * slow;

            let reference = self.fast_env.max(self.slow_env).max(FLOOR);
            let gap = ((self.fast_env - self.slow_env) / reference * sensitivity).clamp(-1.0, 1.0);
            // A rising gap is the attack, a falling one the body and its decay.
            let amount = if gap > 0.0 { attack } else { sustain };
            self.gain += (amount * gap.abs() * RANGE - self.gain) * self.gain_smoothing;
            let gain = 1.0 + (fast_exp2(self.gain) - 1.0) * mix;
            out_l[frame] = in_l[frame] * gain;
            out_r[frame] = in_r[frame] * gain;
            transient_sum += gap.abs();
        }
        self.meter = transient_sum / in_l.len().max(1) as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transient_gain_and_meter_follow_an_attack() {
        let mut node = TransientShaper::new(48_000.0, [1.0, 0.0, 2.0, 1.0]);
        let input = [1.0; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        node.process_planar([&input, &input], [&mut left, &mut right]);
        assert!(left[127] > input[127]);
        assert!(node.meter() > 0.0);
        node.reset_to([0.0, 0.0, 1.0, 0.0]);
        assert_eq!(node.meter(), 0.0);
    }

    /// Peak gain in the first 10 ms of a decaying hit, and over its decay.
    fn gains(params: [f32; PARAM_COUNT], level: f32) -> [f32; 2] {
        let mut node = TransientShaper::new(48_000.0, params);
        let hit: Vec<f32> = (0..9_600)
            .map(|i| level * (i as f32 * 0.2).sin() * (-(i as f32) / 2_400.0).exp())
            .collect();
        let mut out = [vec![0.0; hit.len()], vec![0.0; hit.len()]];
        let [left, right] = &mut out;
        node.process_planar([&hit, &hit], [left, right]);
        let energy = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>().sqrt();
        [0..480, 2_400..7_200].map(|span| energy(&left[span.clone()]) / energy(&hit[span]))
    }

    #[test]
    fn quiet_and_loud_hits_are_shaped_alike() {
        let loud = gains([1.0, 1.0, 1.0, 1.0], 0.9);
        let quiet = gains([1.0, 1.0, 1.0, 1.0], 0.05);
        for (loud, quiet) in loud.into_iter().zip(quiet) {
            assert!(loud > 1.3, "no shaping: {loud}");
            assert!((loud / quiet - 1.0).abs() < 0.05, "{loud} against {quiet}");
        }
        let softened = gains([-1.0, -1.0, 1.0, 1.0], 0.9);
        assert!(softened[0] < 0.75 && softened[1] < 0.75, "{softened:?}");
    }
}
