//! Reverse delay: overlapping grains of the recent past played backwards.
//!
//! Two heads run half a grain apart under equal-power windows, so the reversed
//! signal is continuous. A single windowed head, as this node used to have, is
//! a full-depth tremolo at the grain rate.

use crate::ring::{Clock, Ring};
use crate::tail::{SleepGate, block_peak, glide, glide_coefficient};
use manifold_node::dsp_math::fast_sin_unit;

pub const PARAM_COUNT: usize = 4;
pub const DEFAULTS: [f32; PARAM_COUNT] = [420.0, 120.0, 0.35, 0.5];
const LIMITS: [(f32, f32); PARAM_COUNT] = [(50.0, 2000.0), (20.0, 400.0), (0.0, 0.95), (0.0, 1.0)];
/// Pool of overlapping grain slots so shrinking `timeMs` / `grainMs` under LFO
/// modulation never overwrites an active grain mid-window.
const MAX_GRAINS: usize = 8;

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    let Some(&(low, high)) = LIMITS.get(id as usize) else {
        return false;
    };
    if !value.is_finite() {
        return false;
    }
    params[id as usize] = value.clamp(low, high);
    true
}

#[derive(Clone, Copy, Default)]
struct Grain {
    /// Distance behind the write position; grows by two per sample.
    delay: usize,
    age: usize,
    length: usize,
}

pub struct ReverseDelay {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smooth: f32,
    lines: [Ring; 2],
    clock: Clock,
    grains: [Grain; MAX_GRAINS],
    /// Samples until the next grain starts.
    until_next: usize,
    dormant_bypass: bool,
    gate: SleepGate,
}

impl ReverseDelay {
    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let rate = if sample_rate > 1.0 {
            sample_rate
        } else {
            44_100.0
        };
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        let longest = (rate * 0.001 * (LIMITS[0].1 + LIMITS[1].1)) as usize + 2;
        Self {
            sample_rate: rate,
            target,
            current: target,
            smooth: glide_coefficient(rate, 0.01),
            lines: [Ring::new(longest), Ring::new(longest)],
            clock: Clock::default(),
            grains: [Grain::default(); MAX_GRAINS],
            until_next: 0,
            dormant_bypass: false,
            gate: SleepGate::new(),
        }
    }

    fn clear_history(&mut self) {
        self.clock.clear();
        for line in &mut self.lines {
            line.seal(self.clock);
        }
        self.grains = [Grain::default(); MAX_GRAINS];
        self.until_next = 0;
        self.gate.reset();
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
        self.clear_history();
        self.dormant_bypass = false;
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    fn start_grain(&mut self) {
        let ms = 0.001 * self.sample_rate;
        let delay = ((self.current[0] * ms) as usize).max(16);
        let length = ((self.current[1] * ms) as usize).clamp(16, delay) & !1;
        let mut chosen = 0usize;
        let mut min_remaining = usize::MAX;
        #[allow(clippy::needless_range_loop)] // Blood-lowered fixed grain-pool scan
        for i in 0..MAX_GRAINS {
            let grain = self.grains[i];
            if grain.age >= grain.length {
                chosen = i;
                break;
            }
            let remaining = grain.length - grain.age;
            if remaining < min_remaining {
                min_remaining = remaining;
                chosen = i;
            }
        }
        self.grains[chosen] = Grain {
            delay: delay - length + 1,
            age: 0,
            length,
        };
        self.until_next = length / 2;
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let dormant = self.target[3] <= 1.0e-4
            && self.current[3] <= 1.0e-4
            && self.target[2] <= 1.0e-4
            && self.current[2] <= 1.0e-4;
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
        if self.gate.skip(input_peak) {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            self.current = self.target;
            return;
        }
        let gliding = self.current != self.target;
        let mut activity = input_peak;
        for frame in 0..frames {
            if gliding {
                for id in 0..PARAM_COUNT {
                    glide(&mut self.current[id], self.target[id], self.smooth, 1e-5);
                }
            }
            if self.until_next == 0 {
                self.start_grain();
            }
            self.until_next -= 1;
            let mut wet = [0.0; 2];
            for grain in &mut self.grains {
                if grain.age >= grain.length {
                    continue;
                }
                let window = fast_sin_unit(0.5 * grain.age as f32 / grain.length as f32);
                for (sum, line) in wet.iter_mut().zip(&self.lines) {
                    *sum += window * line.read_int(self.clock, grain.delay);
                }
                grain.delay += 2;
                grain.age += 1;
            }
            let [_, _, feedback, mix] = self.current;
            let dry = [in_l[frame], in_r[frame]];
            self.lines[0].put(self.clock, dry[0] + wet[0] * feedback);
            self.lines[1].put(self.clock, dry[1] + wet[1] * feedback);
            self.clock.advance(1);
            out_l[frame] = dry[0] + (wet[0] - dry[0]) * mix;
            out_r[frame] = dry[1] + (wet[1] - dry[1]) * mix;
            activity = activity.max(wet[0].abs().max(wet[1].abs()));
        }
        let memory =
            (self.sample_rate * 0.001 * (self.current[0] + 2.0 * self.current[1])) as usize;
        if self.gate.settle(activity, frames, memory) {
            self.clear_history();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dormant_bypass_clears_history_without_allocating() {
        let mut node = ReverseDelay::new(48_000.0, [50.0, 20.0, 0.0, 1.0]);
        let impulse = [1.0; 128];
        let silence = [0.0; 128];
        let mut out_l = [0.0; 128];
        let mut out_r = [0.0; 128];
        node.process_planar([&impulse, &silence], [&mut out_l, &mut out_r]);
        node.reset_to([50.0, 20.0, 0.0, 0.0]);
        node.process_planar([&silence, &silence], [&mut out_l, &mut out_r]);
        assert_eq!(out_l, silence);
        node.set_parameter(3, 1.0);
        node.process_planar([&silence, &silence], [&mut out_l, &mut out_r]);
        assert_eq!(out_l, silence);
        assert_eq!(out_r, silence);
    }

    #[test]
    fn a_steady_tone_keeps_a_steady_level_and_plays_backwards() {
        let mut node = ReverseDelay::new(48_000.0, [200.0, 100.0, 0.0, 1.0]);
        let n = 48_000;
        // A rising ramp on a quiet bed: reversed grains must fall.
        let ramp: Vec<f32> = (0..n).map(|i| i as f32 / n as f32).collect();
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        node.process_planar([&ramp, &ramp], [&mut l, &mut r]);
        let mut noise = 7u32;
        let hiss: Vec<f32> = (0..n)
            .map(|_| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                noise as f32 / u32::MAX as f32 - 0.5
            })
            .collect();
        node.reset();
        node.process_planar([&hiss, &hiss], [&mut l, &mut r]);
        let levels: Vec<f32> = l[14_400..]
            .as_chunks::<1200>()
            .0
            .iter()
            .map(|c| (c.iter().map(|x| x * x).sum::<f32>() / 1200.0).sqrt())
            .collect();
        let loudest = levels.iter().fold(0.0f32, |a, &b| a.max(b));
        let quietest = levels.iter().fold(f32::MAX, |a, &b| a.min(b));
        assert!(
            quietest > 0.7 * loudest,
            "grain tremolo: {quietest}..{loudest}"
        );
    }

    #[test]
    fn shrinking_time_under_lfo_modulation_never_clicks_active_grains() {
        use std::f32::consts::TAU;
        let sr = 48_000.0_f32;
        let mut node = ReverseDelay::new(sr, [420.0, 300.0, 0.25, 1.0]);
        let block = 128usize;
        let mut sample_idx = 0usize;
        let mut prev2 = 0.0_f32;
        let mut prev1 = 0.0_f32;
        let mut max_d2 = 0.0_f32;

        // Warm up delay line for 0.6 s on a continuous 220 Hz sine.
        for _ in 0..225 {
            let mut inp = [0.0_f32; 128];
            for s in &mut inp {
                *s = 0.5 * (TAU * 220.0 * sample_idx as f32 / sr).sin();
                sample_idx += 1;
            }
            let mut ol = [0.0_f32; 128];
            let mut or = [0.0_f32; 128];
            node.process_planar([&inp, &inp], [&mut ol, &mut or]);
            prev2 = ol[block - 2];
            prev1 = ol[block - 1];
        }

        // Modulate timeMs rapidly between 420 ms and 50 ms (~2 Hz LFO over 1.5 s).
        for step in 0..560 {
            let phase = step as f32 * block as f32 / sr;
            let time_ms = 235.0 + 185.0 * (TAU * 2.0 * phase).cos();
            assert!(node.set_parameter(0, time_ms));
            let mut inp = [0.0_f32; 128];
            for s in &mut inp {
                *s = 0.5 * (TAU * 220.0 * sample_idx as f32 / sr).sin();
                sample_idx += 1;
            }
            let mut ol = [0.0_f32; 128];
            let mut or = [0.0_f32; 128];
            node.process_planar([&inp, &inp], [&mut ol, &mut or]);
            for &s in &ol {
                let d2 = (s - 2.0 * prev1 + prev2).abs();
                max_d2 = max_d2.max(d2);
                prev2 = prev1;
                prev1 = s;
            }
        }
        assert!(
            max_d2 < 0.02,
            "ReverseDelay LFO modulation clicked mid-grain (max_d2={max_d2:.5})"
        );
    }
}
