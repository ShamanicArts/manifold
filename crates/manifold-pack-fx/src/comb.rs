//! Comb filter from the legacy CombNode: `y = gain·x + feedforward·x[n−d] +
//! feedback·y[n−d]` with separate input and output delay lines, cubic
//! interpolated reads and smoothed parameters. The maximum delay is fixed at
//! construction so processing never allocates.

use crate::ring::{Clock, Ring};
use crate::tail::{SILENCE, SleepGate, block_peak, glide, glide_coefficient};

pub const PARAM_COUNT: usize = 4;
pub const DEFAULTS: [f32; PARAM_COUNT] = [2.0, 1.0, 0.0, 0.0];
pub const ABSOLUTE_MAX_DELAY_MS: f32 = 2000.0;

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let bounded = match id {
        0 => value.clamp(0.0, ABSOLUTE_MAX_DELAY_MS),
        1 | 2 => value.clamp(-4.0, 4.0),
        3 => value.clamp(-0.999, 0.999),
        _ => return false,
    };
    params[id as usize] = bounded;
    true
}

pub struct Comb {
    sample_rate: f32,
    max_delay_ms: f32,
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smooth: f32,
    input_lines: [Ring; 2],
    output_lines: [Ring; 2],
    clock: Clock,
    gate: SleepGate,
}

impl Comb {
    pub fn new(sample_rate: f32, max_delay_ms: f32, params: [f32; PARAM_COUNT]) -> Self {
        let rate = if sample_rate > 1.0 {
            sample_rate
        } else {
            44_100.0
        };
        let max_delay_ms = if max_delay_ms.is_finite() {
            max_delay_ms.clamp(0.1, ABSOLUTE_MAX_DELAY_MS)
        } else {
            50.0
        };
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        target[0] = target[0].min(max_delay_ms);
        let longest = ((max_delay_ms * 0.001 * rate).ceil() as usize).max(2) + 2;
        Self {
            sample_rate: rate,
            max_delay_ms,
            target,
            current: target,
            smooth: glide_coefficient(rate, 0.005),
            input_lines: [Ring::new(longest), Ring::new(longest)],
            output_lines: [Ring::new(longest), Ring::new(longest)],
            clock: Clock::default(),
            gate: SleepGate::new(),
        }
    }

    pub fn max_delay_ms(&self) -> f32 {
        self.max_delay_ms
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !set_value(&mut self.target, id, value) {
            return false;
        }
        self.target[0] = self.target[0].min(self.max_delay_ms);
        true
    }

    pub fn reset(&mut self) {
        self.clock.clear();
        for line in self
            .input_lines
            .iter_mut()
            .chain(self.output_lines.iter_mut())
        {
            line.seal(self.clock);
        }
        self.gate.reset();
        self.current = self.target;
    }

    pub fn process_sample(&mut self, input: [f32; 2]) -> [f32; 2] {
        for (current, target) in self.current.iter_mut().zip(self.target) {
            glide(current, target, self.smooth, 1e-6);
        }
        let [delay_ms, gain, feedforward, feedback] = self.current;
        let delay_samples = (delay_ms * 0.001 * self.sample_rate).max(1.0);
        let mut out = [0.0; 2];
        for channel in 0..2 {
            let delayed_input = self.input_lines[channel].read(self.clock, delay_samples);
            let delayed_output = self.output_lines[channel].read(self.clock, delay_samples);
            let x = if input[channel].is_finite() {
                input[channel]
            } else {
                0.0
            };
            let y = gain * x + feedforward * delayed_input + feedback * delayed_output;
            let y = if y.is_finite() { y } else { 0.0 };
            self.input_lines[channel].put(self.clock, x);
            self.output_lines[channel].put(self.clock, y);
            out[channel] = y;
        }
        self.clock.advance(1);
        out
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [left, right] = output;
        let frames = left.len().min(right.len());
        let input_peak = block_peak([&input[0][..frames], &input[1][..frames]]);
        if self.gate.skip(input_peak) {
            left[..frames].fill(0.0);
            right[..frames].fill(0.0);
            self.current = self.target;
            return;
        }
        for frame in 0..frames {
            let out = self.process_sample([input[0][frame], input[1][frame]]);
            left[frame] = out[0];
            right[frame] = out[1];
        }
        if input_peak <= SILENCE {
            let activity = block_peak([&left[..frames], &right[..frames]]);
            let memory = (self.current[0] * 0.001 * self.sample_rate) as usize + 1024;
            if self.gate.settle(activity, frames, memory) {
                self.reset();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feedforward_comb_echoes_the_input_after_the_delay() {
        // 10 ms at 1 kHz is 10 samples.
        let mut comb = Comb::new(1000.0, 50.0, [10.0, 1.0, 0.5, 0.0]);
        let mut out = Vec::new();
        for frame in 0..30 {
            let x = if frame == 0 { 1.0 } else { 0.0 };
            out.push(comb.process_sample([x, x])[0]);
        }
        assert_eq!(out[0], 1.0);
        assert!((out[10] - 0.5).abs() < 1e-6, "{out:?}");
        assert!(out[1..10].iter().all(|v| v.abs() < 1e-6));
        assert!(out[11..].iter().all(|v| v.abs() < 1e-6));
    }

    #[test]
    fn feedback_comb_decays_geometrically() {
        let mut comb = Comb::new(1000.0, 50.0, [10.0, 1.0, 0.0, 0.5]);
        let mut out = Vec::new();
        for frame in 0..40 {
            let x = if frame == 0 { 1.0 } else { 0.0 };
            out.push(comb.process_sample([x, x])[1]);
        }
        assert!((out[10] - 0.5).abs() < 1e-6);
        assert!((out[20] - 0.25).abs() < 1e-6);
        assert!((out[30] - 0.125).abs() < 1e-6);
    }

    #[test]
    fn delay_is_capped_by_the_constructed_maximum() {
        let mut comb = Comb::new(48_000.0, 20.0, [500.0, 1.0, 1.0, 0.0]);
        assert_eq!(comb.target_parameter(0), Some(20.0));
        assert!(comb.set_parameter(0, 1000.0));
        assert_eq!(comb.target_parameter(0), Some(20.0));
        assert!(!comb.set_parameter(3, f32::NAN));
    }

    #[test]
    fn near_unity_feedback_stays_stable_at_fractional_delays() {
        for delay_ms in [1.003, 1.017, 2.6183, 7.7777] {
            for feedback in [0.999, -0.999] {
                let mut comb = Comb::new(48_000.0, 50.0, [delay_ms, 0.0, 1.0, feedback]);
                let mut early = 0.0f32;
                let mut late = 0.0f32;
                for frame in 0..400_000 {
                    let x = if frame < 64 { 0.5 } else { 0.0 };
                    let y = comb.process_sample([x, x])[0].abs();
                    if frame < 20_000 {
                        early = early.max(y);
                    } else if frame > 380_000 {
                        late = late.max(y);
                    }
                }
                assert!(late < early, "{delay_ms} ms grows: {early} -> {late}");
            }
        }
    }
}
