//! Eight-tap panned delay. Tap times and gains glide, so moving a tap bends its
//! echo instead of clicking.

use crate::ring::{Clock, FixedTap, MAX_CHUNK as CHUNK, Ring};
use crate::tail::{SleepGate, TailFlusher, block_peak, glide, glide_coefficient, soft_ceiling};

pub const PARAM_COUNT: usize = 27;
pub const DEFAULTS: [f32; PARAM_COUNT] = [
    4.0,
    0.3,
    0.5, // tap count, feedback, mix
    120.0,
    0.5,
    -0.5,
    240.0,
    0.25,
    0.5,
    360.0,
    0.5 / 3.0,
    -0.5,
    480.0,
    0.125,
    0.5,
    600.0,
    0.1,
    -0.5,
    720.0,
    0.5 / 6.0,
    0.5,
    840.0,
    0.5 / 7.0,
    -0.5,
    960.0,
    0.0625,
    0.5,
];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() || id as usize >= PARAM_COUNT {
        return false;
    }
    params[id as usize] = match id {
        0 => value.round().clamp(1.0, 8.0),
        1 => value.clamp(0.0, 0.95),
        2 => value.clamp(0.0, 1.0),
        _ if (id - 3).is_multiple_of(3) => value.clamp(1.0, 3000.0),
        _ if (id - 3) % 3 == 1 => value.clamp(0.0, 1.0),
        _ => value.clamp(-1.0, 1.0),
    };
    true
}

const MAX_TAPS: usize = 8;

/// One tap's delay in samples and its left/right gains.
#[derive(Clone, Copy, Default, PartialEq)]
struct Tap {
    delay: f32,
    gains: [f32; 2],
}

pub struct MultitapDelay {
    target: [f32; PARAM_COUNT],
    feedback: f32,
    mix: f32,
    taps: [Tap; MAX_TAPS],
    smooth: f32,
    time_smooth: f32,
    sample_rate: f32,
    lines: [Ring; 2],
    clock: Clock,
    dormant_bypass: bool,
    gate: SleepGate,
    flusher: TailFlusher,
}

impl MultitapDelay {
    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        let sample_rate = if sample_rate > 1.0 {
            sample_rate
        } else {
            44100.0
        };
        let longest = (sample_rate * 3.0) as usize + 2;
        let mut node = Self {
            target,
            feedback: target[1],
            mix: target[2],
            taps: [Tap::default(); MAX_TAPS],
            smooth: glide_coefficient(sample_rate, 0.01),
            time_smooth: glide_coefficient(sample_rate, 0.03),
            sample_rate,
            lines: [Ring::new(longest), Ring::new(longest)],
            clock: Clock::default(),
            dormant_bypass: false,
            gate: SleepGate::new(),
            flusher: TailFlusher::new(),
        };
        node.taps = node.desired_taps();
        node
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    /// Arm a click-free ~3 ms raised-cosine wet fade-out followed by O(1) line clear.
    pub fn trigger_clear_tail(&mut self) {
        self.flusher.arm(self.sample_rate);
    }

    pub fn reset(&mut self) {
        self.reset_to(self.target);
    }

    pub fn reset_to(&mut self, params: [f32; PARAM_COUNT]) {
        self.target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut self.target, id as u32, value);
        }
        self.clear_history();
        self.flusher.reset();
        self.dormant_bypass = false;
        self.land_controls();
    }

    fn clear_history(&mut self) {
        self.clock.clear();
        for line in &mut self.lines {
            line.seal(self.clock);
        }
        self.gate.reset();
    }

    fn land_controls(&mut self) {
        self.feedback = self.target[1];
        self.mix = self.target[2];
        self.taps = self.desired_taps();
    }

    /// Equal-power panned taps; taps beyond the active count fade to silence.
    fn desired_taps(&self) -> [Tap; MAX_TAPS] {
        let active = self.target[0] as usize;
        std::array::from_fn(|index| {
            let [time_ms, gain, pan] = [0, 1, 2].map(|field| self.target[3 + index * 3 + field]);
            // Each tap plays the mono sum of both lines.
            let gain = if index < active { 0.5 * gain } else { 0.0 };
            Tap {
                delay: time_ms * 0.001 * self.sample_rate,
                gains: [
                    gain * (0.5 * (1.0 - pan)).sqrt(),
                    gain * (0.5 * (1.0 + pan)).sqrt(),
                ],
            }
        })
    }

    /// Sum the sounding taps for one chunk, gliding any that are moving.
    #[inline]
    fn read_taps(
        &mut self,
        desired: &[Tap; MAX_TAPS],
        sounding: usize,
        frames: usize,
    ) -> [[f32; CHUNK]; 2] {
        let per_frame = 1.0 / frames as f32;
        let gain_amount = 1.0 - (1.0 - self.smooth).powi(frames as i32);
        let time_amount = 1.0 - (1.0 - self.time_smooth).powi(frames as i32);
        let mut wet = [[0.0; CHUNK]; 2];
        for (tap, goal) in self.taps[..sounding].iter_mut().zip(desired) {
            let before = *tap;
            let mut sum = [0.0; CHUNK];
            if before == *goal && before.delay >= 2.0 {
                let fixed = FixedTap::new(before.delay);
                for line in &self.lines {
                    line.accumulate_tap(self.clock, &fixed, 1.0, &mut sum[..frames]);
                }
            } else {
                glide(&mut tap.delay, goal.delay, time_amount, 0.01);
                for (gain, goal) in tap.gains.iter_mut().zip(goal.gains) {
                    glide(gain, goal, gain_amount, 1e-6);
                }
                let step = (tap.delay - before.delay) * per_frame;
                for line in &self.lines {
                    let mut row = [0.0; CHUNK];
                    line.read_glide(self.clock, before.delay, step, &mut row[..frames]);
                    for (total, sample) in sum.iter_mut().zip(row) {
                        *total += sample;
                    }
                }
            }
            for (channel, row) in wet.iter_mut().enumerate() {
                let mut gain = before.gains[channel];
                let step = (tap.gains[channel] - gain) * per_frame;
                for (total, sample) in row.iter_mut().zip(sum) {
                    gain += step;
                    *total += sample * gain;
                }
            }
        }
        wet
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let flushing = self.flusher.is_active();
        let dormant = !flushing
            && self.target[2] <= 1e-4
            && self.mix <= 1e-4
            && self.target[1] <= 1e-4
            && self.feedback <= 1e-4;
        if dormant != self.dormant_bypass {
            self.clear_history();
            self.dormant_bypass = dormant;
        }
        if dormant {
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
            return;
        }
        let input_peak = block_peak([&in_l[..frames], &in_r[..frames]]);
        if !flushing && self.gate.skip(input_peak) {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            self.land_controls();
            return;
        }
        let desired = self.desired_taps();
        let mut sounding = MAX_TAPS;
        while sounding > 0
            && self.taps[sounding - 1].gains == [0.0; 2]
            && desired[sounding - 1].gains == [0.0; 2]
        {
            sounding -= 1;
            self.taps[sounding] = desired[sounding];
        }
        // The shortest tap bounds how far ahead a chunk can be read.
        let nearest = self.taps[..sounding]
            .iter()
            .chain(&desired[..sounding])
            .fold(CHUNK as f32 + 3.0, |nearest, tap| nearest.min(tap.delay));
        let chunk = (nearest as usize).saturating_sub(3).clamp(1, CHUNK);
        let mut activity = input_peak;
        let mut start = 0;
        while start < frames {
            let chunk_limit = if self.flusher.is_active() {
                chunk.min(self.flusher.remaining())
            } else {
                chunk
            };
            let end = (start + chunk_limit).min(frames);
            let count = end - start;
            let mut wet = self.read_taps(&desired, sounding, count);
            let mut flush_done = false;
            if self.flusher.is_active() {
                for i in 0..count {
                    let (scale, done) = self.flusher.step();
                    wet[0][i] *= scale;
                    wet[1][i] *= scale;
                    if done {
                        flush_done = true;
                    }
                }
            }
            let amount = 1.0 - (1.0 - self.smooth).powi(count as i32);
            glide(&mut self.feedback, self.target[1], amount, 1e-6);
            let mix_from = self.mix;
            glide(&mut self.mix, self.target[2], amount, 1e-6);
            let mix_step = (self.mix - mix_from) / count as f32;
            for (channel, (input, output)) in [(in_l, &mut *out_l), (in_r, &mut *out_r)]
                .into_iter()
                .enumerate()
            {
                let mut stored = [0.0; CHUNK];
                let mut mix = mix_from;
                for i in 0..count {
                    let dry = input[start + i];
                    let echo = wet[channel][i];
                    // Eight loud taps can sum past unity; bend instead of exploding.
                    stored[i] = dry + soft_ceiling(echo * self.feedback, 1.0, 2.0);
                    mix += mix_step;
                    output[start + i] = dry + (echo - dry) * mix;
                    activity = activity.max(echo.abs());
                }
                if !flush_done {
                    self.lines[channel].put_block(self.clock, &stored[..count]);
                }
            }
            if flush_done {
                self.clear_history();
            } else {
                self.clock.advance(count);
            }
            start = end;
        }
        let longest = desired[..sounding]
            .iter()
            .fold(0.0f32, |longest, tap| longest.max(tap.delay));
        if self.gate.settle(activity, frames, longest as usize + 1024) {
            self.clear_history();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tap_arrives_after_block_boundary_and_reset_clears_tail() {
        let mut params = DEFAULTS;
        params[0] = 1.0;
        params[1] = 0.0;
        params[2] = 1.0;
        params[3] = 10.0;
        params[4] = 1.0;
        params[5] = 0.0;
        let mut delay = MultitapDelay::new(48_000.0, params);
        let mut input = [0.0; 512];
        input[0] = 1.0;
        let silence = [0.0; 512];
        let mut left = [0.0; 512];
        let mut right = [0.0; 512];
        delay.process_planar([&input, &silence], [&mut left, &mut right]);
        assert!(left[480] > 0.1 && right[480] > 0.1);
        delay.reset_to(params);
        delay.process_planar([&silence, &silence], [&mut left, &mut right]);
        assert!(
            left.iter()
                .chain(right.iter())
                .all(|value| value.abs() < 1e-6)
        );
    }

    #[test]
    fn eight_loud_taps_with_full_feedback_stay_bounded() {
        let mut params = DEFAULTS;
        params[0] = 8.0;
        params[1] = 0.95;
        params[2] = 1.0;
        for tap in 0..8 {
            params[4 + tap * 3] = 1.0;
            params[5 + tap * 3] = 0.0;
        }
        let mut delay = MultitapDelay::new(48_000.0, params);
        let input: [f32; 512] = std::array::from_fn(|i| (i as f32 * 0.1).sin());
        let (mut left, mut right) = ([0.0; 512], [0.0; 512]);
        for _ in 0..2000 {
            delay.process_planar([&input, &input], [&mut left, &mut right]);
            assert!(left.iter().all(|s| s.is_finite() && s.abs() < 20.0));
        }
    }
}
