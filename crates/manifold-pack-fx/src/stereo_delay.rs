//! Stereo delay with tempo sync, ducking, freeze, cross-feedback and ping-pong.
//!
//! Echoes are read with 4-point cubic interpolation so repeats keep their top
//! end while the time glides, and the feedback path has a DC blocker and a soft
//! ceiling so settings above unity self-oscillate instead of running away.

use crate::ring::{Clock, Ring};
use crate::tail::{
    DcBlocker, SleepGate, TailFlusher, block_peak, glide, glide_coefficient, soft_ceiling,
};

const DEFAULTS: [f32; 16] = [
    250.0, 375.0, 0.3, 0.0, 0.0, 4000.0, 0.5, 0.5, 0.0, 1.0, 0.0, 0.0, 0.0, 3.0, 6.0, 120.0,
];

pub fn defaults() -> [f32; 16] {
    DEFAULTS
}

pub fn set_value(params: &mut [f32; 16], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let range = match id {
        0 | 1 => (1.0, 5000.0),
        2 => (0.0, 1.2),
        3 | 7 | 9 | 11 => (0.0, 1.0),
        4 | 8 | 10 | 12 => (0.0, 1.0),
        5 => (20.0, 20_000.0),
        6 => (0.0, 1.0),
        13 | 14 => (0.0, 10.0),
        15 => (20.0, 300.0),
        _ => return false,
    };
    params[id as usize] = if matches!(id, 4 | 8 | 10 | 12) {
        f32::from(value >= 0.5)
    } else if matches!(id, 13 | 14) {
        value.round().clamp(range.0, range.1)
    } else {
        value.clamp(range.0, range.1)
    };
    true
}

/// Gain from the input into the echo line; part of the node's calibrated level.
const SEND: f32 = 0.7;

pub struct StereoDelay {
    sample_rate: f32,
    lines: [Ring; 2],
    clock: Clock,
    /// Smoothed copies of `target[2..12]`; times glide separately, in samples.
    current: [f32; 12],
    times: [f32; 2],
    fade_from: [f32; 2],
    fade_pos: [f32; 2],
    fade_inc: f32,
    target: [f32; 16],
    time_smoothing: f32,
    other_smoothing: f32,
    filter_z: [f32; 2],
    dc: [DcBlocker; 2],
    duck_envelope: f32,
    dormant_bypass: bool,
    gate: SleepGate,
    flusher: TailFlusher,
}

impl StereoDelay {
    pub fn new(sample_rate: f32, params: [f32; 16]) -> Self {
        let mut initial = defaults();
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut initial, id as u32, value);
        }
        let longest = (f64::from(sample_rate) * 5.0) as usize + 2;
        let mut node = Self {
            sample_rate,
            lines: [Ring::new(longest), Ring::new(longest)],
            clock: Clock::default(),
            current: initial[..12].try_into().unwrap(),
            times: [0.0; 2],
            fade_from: [0.0; 2],
            fade_pos: [1.0; 2],
            fade_inc: 1.0 / (0.015 * sample_rate).max(16.0),
            target: initial,
            time_smoothing: glide_coefficient(sample_rate, 0.020),
            other_smoothing: glide_coefficient(sample_rate, 0.010),
            filter_z: [0.0; 2],
            dc: [DcBlocker::new(sample_rate, 5.0); 2],
            duck_envelope: 1.0,
            dormant_bypass: false,
            gate: SleepGate::new(),
            flusher: TailFlusher::new(),
        };
        node.times = node.desired_times();
        node.fade_from = node.times;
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

    pub fn clear_history(&mut self) {
        self.clock.clear();
        for line in &mut self.lines {
            line.seal(self.clock);
        }
        self.filter_z = [0.0; 2];
        self.dc.iter_mut().for_each(DcBlocker::reset);
        self.duck_envelope = 1.0;
        self.gate.reset();
    }

    pub fn reset(&mut self) {
        self.clear_history();
        self.flusher.reset();
        self.land_controls();
    }

    fn land_controls(&mut self) {
        self.current.copy_from_slice(&self.target[..12]);
        self.times = self.desired_times();
        self.fade_from = self.times;
        self.fade_pos = [1.0; 2];
    }

    /// Left and right delay in samples, after tempo sync and the ping-pong swap.
    fn desired_times(&self) -> [f32; 2] {
        let [mut left, mut right] = if self.target[12] >= 0.5 {
            [
                self.division_samples(self.target[13]),
                self.division_samples(self.target[14]),
            ]
        } else {
            let ms = 0.001 * self.sample_rate;
            [self.target[0] * ms, self.target[1] * ms]
        };
        if self.target[8] >= 0.5 {
            std::mem::swap(&mut left, &mut right);
        }
        let longest = self.lines[0].max_delay().min(5.0 * self.sample_rate);
        [left.clamp(1.0, longest), right.clamp(1.0, longest)]
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let freeze = self.target[10] >= 0.5;
        let flushing = self.flusher.is_active();
        let dormant = !freeze
            && !flushing
            && self.target[7] <= 1e-4
            && self.current[7] <= 1e-4
            && self.target[2] <= 1e-4
            && self.current[2] <= 1e-4
            && self.target[3] <= 1e-4
            && self.current[3] <= 1e-4;
        if dormant != self.dormant_bypass {
            self.reset();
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
        let desired = self.desired_times();
        for id in [0, 1, 4, 6, 8, 10] {
            self.current[id] = self.target[id];
        }
        let ping_pong = self.target[8] >= 0.5;
        let sync_on = self.target[12] >= 0.5;
        let filter_on = self.target[4] >= 0.5;
        let gliding = self.current[..] != self.target[..12];
        let mut filter_gain = self.filter_gain();
        let mut activity = input_peak;
        for frame in 0..frames {
            if gliding {
                for id in [2, 3, 5, 7, 9, 11] {
                    let snap = if id == 5 { 0.05 } else { 1e-6 };
                    glide(
                        &mut self.current[id],
                        self.target[id],
                        self.other_smoothing,
                        snap,
                    );
                }
                if filter_on && self.current[5] != self.target[5] {
                    filter_gain = self.filter_gain();
                }
            }
            let mut echo = [0.0_f32; 2];
            #[allow(clippy::needless_range_loop)] // Blood-lowered stereo tap crossfade loop
            for ch in 0..2 {
                if self.fade_pos[ch] >= 1.0 {
                    let diff = desired[ch] - self.times[ch];
                    if (sync_on && diff.abs() > 0.5) || diff.abs() > 256.0 {
                        self.fade_from[ch] = self.times[ch];
                        self.times[ch] = desired[ch];
                        self.fade_pos[ch] = 0.0;
                    } else if diff.abs() > 0.01 {
                        let step = (diff * self.time_smoothing).clamp(-2.0, 2.0);
                        self.times[ch] += step;
                    } else {
                        self.times[ch] = desired[ch];
                    }
                }
                if self.fade_pos[ch] < 1.0 {
                    let old = self.lines[ch].read(self.clock, self.fade_from[ch]);
                    let cur = self.lines[ch].read(self.clock, self.times[ch]);
                    let t = self.fade_pos[ch];
                    let w = t * t * (3.0 - 2.0 * t);
                    echo[ch] = old * (1.0 - w) + cur * w;
                    self.fade_pos[ch] = (t + self.fade_inc).min(1.0);
                } else {
                    echo[ch] = self.lines[ch].read(self.clock, self.times[ch]);
                }
            }
            let dry = [in_l[frame], in_r[frame]];
            let ducking = self.current[11];
            if ducking > 0.0 {
                let level = (dry[0].abs() + dry[1].abs()) * 0.5;
                let (goal, keep) = if level > 0.01 {
                    (1.0 - ducking, 0.1)
                } else {
                    (1.0, 0.995)
                };
                self.duck_envelope = goal + (self.duck_envelope - goal) * keep;
                echo = echo.map(|sample| sample * self.duck_envelope);
            }
            let width = self.current[9];
            if width < 1.0 {
                let mono = (echo[0] + echo[1]) * 0.5;
                echo = echo.map(|sample| mono + (sample - mono) * width);
            }
            let (flush_scale, flush_done) = self.flusher.step();
            let echo_out = [echo[0] * flush_scale, echo[1] * flush_scale];
            let mix = self.current[7];
            out_l[frame] = dry[0] * (1.0 - mix) + echo_out[0] * mix;
            out_r[frame] = dry[1] * (1.0 - mix) + echo_out[1] * mix;
            activity = activity.max(echo_out[0].abs().max(echo_out[1].abs()));

            if flush_done {
                self.clear_history();
                continue;
            }

            // Ping-pong sends each side's repeats to the opposite side; crossfeed
            // then blends back towards straight repeats.
            let cross = if ping_pong {
                1.0 - self.current[3]
            } else {
                self.current[3]
            };
            let mut returns = [
                echo[0] * (1.0 - cross) + echo[1] * cross,
                echo[1] * (1.0 - cross) + echo[0] * cross,
            ];
            for channel in 0..2 {
                if filter_on {
                    let v = (returns[channel] - self.filter_z[channel]) * filter_gain;
                    let low = v + self.filter_z[channel];
                    self.filter_z[channel] = low + v;
                    returns[channel] = low;
                }
                let stored = if freeze {
                    // Hold the loop exactly: no new input, no feedback decay.
                    returns[channel]
                } else {
                    let fed = self.dc[channel].process(returns[channel] * self.current[2]);
                    soft_ceiling(fed, 1.0, 2.0) + dry[channel] * SEND
                };
                self.lines[channel].put(self.clock, stored);
            }
            self.clock.advance(1);
        }
        let longest = self.times[0]
            .max(self.times[1])
            .max(self.fade_from[0])
            .max(self.fade_from[1])
            .max(desired[0])
            .max(desired[1]);
        let hidden = self.dc[0].level().max(self.dc[1].level());
        if !freeze
            && self
                .gate
                .settle(activity.max(hidden), frames, longest as usize + 1024)
        {
            self.reset();
        }
    }

    /// TPT one-pole gain for the feedback low-pass.
    fn filter_gain(&self) -> f32 {
        let hz = self.current[5].min(0.45 * self.sample_rate);
        let g = (std::f32::consts::PI * hz / self.sample_rate).tan();
        g / (1.0 + g)
    }

    fn division_samples(&self, division: f32) -> f32 {
        const BEATS: [f32; 11] = [
            0.125, 0.25, 0.5, 1.0, 2.0, 4.0, 0.75, 1.5, 0.166666, 0.333333, 0.666666,
        ];
        BEATS[division as usize] * 60.0 / self.target[15] * self.sample_rate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(node: &mut StereoDelay, left: &[f32], right: &[f32]) -> [Vec<f32>; 2] {
        let (mut l, mut r) = (vec![0.0; left.len()], vec![0.0; left.len()]);
        for start in (0..left.len()).step_by(128) {
            let end = (start + 128).min(left.len());
            node.process_planar(
                [&left[start..end], &right[start..end]],
                [&mut l[start..end], &mut r[start..end]],
            );
        }
        [l, r]
    }

    #[test]
    fn impulse_survives_block_boundaries() {
        let mut settings = defaults();
        settings[0] = 10.0;
        settings[1] = 10.0;
        settings[2] = 0.0;
        settings[7] = 1.0;
        let mut node = StereoDelay::new(1000.0, settings);
        let mut first_l = vec![0.0; 6];
        first_l[0] = 1.0;
        let first_r = first_l.clone();
        let mut output_l = vec![0.0; 6];
        let mut output_r = output_l.clone();
        node.process_planar([&first_l, &first_r], [&mut output_l, &mut output_r]);
        let silent = vec![0.0; 6];
        node.process_planar([&silent, &silent], [&mut output_l, &mut output_r]);
        assert!((output_l[4] - 0.7).abs() < 1e-5, "{:?}", output_l);
        assert_eq!(output_l, output_r);
    }

    #[test]
    fn ping_pong_repeats_alternate_sides() {
        let mut settings = defaults();
        settings[0] = 10.0;
        settings[1] = 10.0;
        settings[2] = 0.5;
        settings[7] = 1.0;
        settings[8] = 1.0;
        let mut node = StereoDelay::new(48_000.0, settings);
        let mut left = vec![0.0; 2000];
        left[0] = 1.0;
        let [l, r] = run(&mut node, &left, &vec![0.0; 2000]);
        assert!(l[480] > 0.6 && r[480].abs() < 1e-6);
        assert!(r[960] > 0.3 && l[960].abs() < 1e-3);
        assert!(l[1440] > 0.15 && r[1440].abs() < 1e-3);
    }

    #[test]
    fn runaway_feedback_is_bounded_and_centred() {
        let mut settings = defaults();
        settings[0] = 20.0;
        settings[1] = 31.0;
        settings[2] = 1.2;
        settings[7] = 1.0;
        let mut node = StereoDelay::new(48_000.0, settings);
        let input: Vec<f32> = (0..480_000)
            .map(|i| 0.4 * (i as f32 * 0.05).sin() + 0.2)
            .collect();
        let [l, _] = run(&mut node, &input, &input);
        assert!(l.iter().all(|s| s.is_finite() && s.abs() < 3.0));
        let tail = &l[240_000..];
        let mean = tail.iter().sum::<f32>() / tail.len() as f32;
        assert!(mean.abs() < 0.25, "offset accumulates in the loop: {mean}");
    }

    #[test]
    fn drained_echoes_sleep() {
        let mut node = StereoDelay::new(48_000.0, defaults());
        let mut click = vec![0.0; 480_000];
        click[0] = 0.8;
        run(&mut node, &click, &click);
        assert!(node.gate.skip(0.0));
    }
}
