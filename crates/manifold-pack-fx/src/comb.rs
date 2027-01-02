//! Comb filter from the legacy CombNode: `y = gain·x + feedforward·x[n−d] +
//! feedback·y[n−d]` with separate input and output delay lines, cubic
//! interpolated reads and smoothed parameters. The maximum delay is fixed at
//! construction so processing never allocates.

use crate::ring::{Clock, Ring};
use crate::tail::{SILENCE, SleepGate, TailFlusher, block_peak, glide, glide_coefficient};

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
    flusher: TailFlusher,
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
            flusher: TailFlusher::new(),
        }
    }

    /// Arm a click-free ~3 ms raised-cosine tail fade-out followed by O(1) ring clear.
    pub fn trigger_clear_tail(&mut self) {
        self.flusher.arm(self.sample_rate);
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

    fn clear_history(&mut self) {
        self.clock.clear();
        for line in self
            .input_lines
            .iter_mut()
            .chain(self.output_lines.iter_mut())
        {
            line.seal(self.clock);
        }
        self.gate.reset();
    }

    pub fn reset(&mut self) {
        self.clear_history();
        self.flusher.reset();
        self.current = self.target;
    }

    pub fn process_sample(&mut self, input: [f32; 2]) -> [f32; 2] {
        for (current, target) in self.current.iter_mut().zip(self.target) {
            glide(current, target, self.smooth, 1e-6);
        }
        let [delay_ms, gain, feedforward, feedback] = self.current;
        let delay_samples = (delay_ms * 0.001 * self.sample_rate).max(1.0);
        let (flush_scale, flush_done) = self.flusher.step();
        let mut out = [0.0; 2];
        let mut clean_x = [0.0; 2];
        for channel in 0..2 {
            let delayed_input = self.input_lines[channel].read(self.clock, delay_samples);
            let delayed_output = self.output_lines[channel].read(self.clock, delay_samples);
            let x = if input[channel].is_finite() {
                input[channel]
            } else {
                0.0
            };
            clean_x[channel] = x;
            let tail = (feedforward * delayed_input + feedback * delayed_output) * flush_scale;
            let y = gain * x + tail;
            let y = if y.is_finite() { y } else { 0.0 };
            out[channel] = y;
        }
        if flush_done {
            self.clear_history();
        } else {
            for channel in 0..2 {
                self.input_lines[channel].put(self.clock, clean_x[channel]);
                self.output_lines[channel].put(self.clock, out[channel]);
            }
            self.clock.advance(1);
        }
        out
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [left, right] = output;
        let frames = left.len().min(right.len());
        let input_peak = block_peak([&input[0][..frames], &input[1][..frames]]);
        if !self.flusher.is_active() && self.gate.skip(input_peak) {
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
        if input_peak <= SILENCE && !self.flusher.is_active() {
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

    #[test]
    fn clear_tail_flushes_high_feedback_comb_cleanly() {
        let sr = 48_000.0_f32;
        let mut comb = Comb::new(sr, 100.0, [20.0, 1.0, 0.0, 0.95]);
        let mut inp = vec![0.0_f32; 4800];
        for (i, s) in inp.iter_mut().take(128).enumerate() {
            *s = 0.8 * (std::f32::consts::TAU * 220.0 * i as f32 / sr).sin();
        }
        let (mut ol, mut or) = (vec![0.0_f32; 4800], vec![0.0_f32; 4800]);
        comb.process_planar([&inp, &inp], [&mut ol, &mut or]);
        let pre_peak = ol[3800..].iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
        assert!(
            pre_peak > 0.1,
            "expected resonant comb tail, got {pre_peak}"
        );

        comb.trigger_clear_tail();
        let silence = vec![0.0_f32; 480];
        let (mut fl, mut fr) = (vec![0.0_f32; 480], vec![0.0_f32; 480]);
        comb.process_planar([&silence, &silence], [&mut fl, &mut fr]);
        let after_peak = fl[192..]
            .iter()
            .chain(&fr[192..])
            .fold(0.0_f32, |m, &s| m.max(s.abs()));
        assert!(
            after_peak < 1e-6,
            "CMD_CLEAR_TAIL must flush comb tail within 4 ms, got {after_peak}"
        );
    }
}
