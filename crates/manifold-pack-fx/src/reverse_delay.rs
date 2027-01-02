//! Reverse delay: overlapping grains of the recent past played backwards.
//!
//! Two heads run half a grain apart under equal-power windows, so the reversed
//! signal is continuous. A single windowed head, as this node used to have, is
//! a full-depth tremolo at the grain rate.

use crate::ring::{Clock, Ring};
use crate::tail::{SleepGate, TailFlusher, block_peak, glide, glide_coefficient};
use manifold_node::dsp_math::fast_sin_unit;

pub const PARAM_COUNT: usize = 4;
pub const DEFAULTS: [f32; PARAM_COUNT] = [420.0, 120.0, 0.35, 0.5];
const LIMITS: [(f32, f32); PARAM_COUNT] = [(50.0, 2000.0), (20.0, 400.0), (0.0, 0.95), (0.0, 1.0)];
/// Beat multipliers matching `StereoDelay` divisions (`0..=10`).
const DIVISION_BEATS: [f32; 11] = [
    0.125, 0.25, 0.5, 1.0, 2.0, 4.0, 0.75, 1.5, 0.166_666, 0.333_333, 0.666_666,
];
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
    tempo_sync: bool,
    division: u8,
    tempo_bpm: f32,
    stereo_spread: f32,
    max_read_delay: usize,
    flusher: TailFlusher,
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
        let longest = (rate * 0.001 * (LIMITS[0].1 + 1.5 * LIMITS[1].1)) as usize + 4;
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
            tempo_sync: false,
            division: 3,
            tempo_bpm: 120.0,
            stereo_spread: 0.0,
            max_read_delay: longest.saturating_sub(2),
            flusher: TailFlusher::new(),
        }
    }

    /// Arm a click-free ~3 ms raised-cosine wet fade-out followed by O(1) history clear.
    pub fn trigger_clear_tail(&mut self) {
        self.flusher.arm(self.sample_rate);
    }

    fn effective_time_ms(&self) -> f32 {
        if self.tempo_sync {
            let beats = DIVISION_BEATS[(self.division as usize).min(DIVISION_BEATS.len() - 1)];
            let ms = beats * 60_000.0 / self.tempo_bpm.clamp(20.0, 300.0);
            ms.clamp(LIMITS[0].0, LIMITS[0].1)
        } else {
            self.target[0]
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
        self.flusher.reset();
        self.dormant_bypass = false;
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            4 => Some(f32::from(self.tempo_sync)),
            5 => Some(f32::from(self.division)),
            6 => Some(self.tempo_bpm),
            7 => Some(self.stereo_spread),
            _ => self.target.get(id as usize).copied(),
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            4 => {
                self.tempo_sync = value >= 0.5;
                true
            }
            5 => {
                self.division = value.round().clamp(0.0, 10.0) as u8;
                true
            }
            6 => {
                self.tempo_bpm = value.clamp(20.0, 300.0);
                true
            }
            7 => {
                self.stereo_spread = value.clamp(0.0, 1.0);
                true
            }
            _ => set_value(&mut self.target, id, value),
        }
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
        let dormant = !self.flusher.is_active()
            && self.target[3] <= 1.0e-4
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
        let target_time = self.effective_time_ms();
        let input_peak = block_peak([&in_l[..frames], &in_r[..frames]]);
        if !self.flusher.is_active() && self.gate.skip(input_peak) {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            self.current = self.target;
            self.current[0] = target_time;
            return;
        }
        let gliding = self.current[0] != target_time
            || self.current[1] != self.target[1]
            || self.current[2] != self.target[2]
            || self.current[3] != self.target[3];
        let mut activity = input_peak;
        for frame in 0..frames {
            if gliding {
                glide(&mut self.current[0], target_time, self.smooth, 1e-5);
                for id in 1..PARAM_COUNT {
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
                wet[0] += window * self.lines[0].read_int(self.clock, grain.delay);
                let r_delay = if self.stereo_spread <= 1e-6 {
                    grain.delay
                } else {
                    let shift = (self.stereo_spread * 0.45 * grain.length as f32) as usize;
                    (grain.delay + shift).min(self.max_read_delay)
                };
                wet[1] += window * self.lines[1].read_int(self.clock, r_delay);
                grain.delay += 2;
                grain.age += 1;
            }
            let (flush_scale, flush_done) = self.flusher.step();
            let wet_out = [wet[0] * flush_scale, wet[1] * flush_scale];
            let [_, _, feedback, mix] = self.current;
            let dry = [in_l[frame], in_r[frame]];
            if flush_done {
                self.clear_history();
            } else {
                self.lines[0].put(self.clock, dry[0] + wet[0] * feedback);
                self.lines[1].put(self.clock, dry[1] + wet[1] * feedback);
                self.clock.advance(1);
            }
            out_l[frame] = dry[0] + (wet_out[0] - dry[0]) * mix;
            out_r[frame] = dry[1] + (wet_out[1] - dry[1]) * mix;
            activity = activity.max(wet_out[0].abs().max(wet_out[1].abs()));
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

    #[test]
    fn tempo_sync_and_clear_tail_work_cleanly() {
        let sr = 48_000.0_f32;
        let mut node = ReverseDelay::new(sr, [420.0, 120.0, 0.85, 1.0]);
        // Enable tempoSync (param 4), division 2 = 1/8 note (0.5 beats, param 5), tempo 150 BPM (param 6).
        // 0.5 beats @ 150 BPM = 200 ms.
        assert!(node.set_parameter(4, 1.0));
        assert!(node.set_parameter(5, 2.0));
        assert!(node.set_parameter(6, 150.0));
        assert!((node.effective_time_ms() - 200.0).abs() < 1e-3);

        // Excite with a tone burst so the delay feedback tail rings loudly.
        let n = 24_000;
        let mut inp = vec![0.0_f32; n];
        for (i, s) in inp.iter_mut().take(4800).enumerate() {
            *s = 0.7 * (std::f32::consts::TAU * 330.0 * i as f32 / sr).sin();
        }
        let (mut ol, mut or) = (vec![0.0_f32; n], vec![0.0_f32; n]);
        node.process_planar([&inp, &inp], [&mut ol, &mut or]);
        let pre_peak = ol[n - 1024..].iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
        assert!(
            pre_peak > 0.05,
            "expected live reverse delay tail, got {pre_peak}"
        );

        // Arm CMD_CLEAR_TAIL and process 10 ms (480 samples) of silence.
        node.trigger_clear_tail();
        let silence = vec![0.0_f32; 480];
        let (mut fl, mut fr) = (vec![0.0_f32; 480], vec![0.0_f32; 480]);
        node.process_planar([&silence, &silence], [&mut fl, &mut fr]);
        // After 4 ms (192 samples), wet tail must be exact 0.0.
        let after_peak = fl[192..]
            .iter()
            .chain(&fr[192..])
            .fold(0.0_f32, |m, &s| m.max(s.abs()));
        assert!(
            after_peak < 1e-6,
            "CMD_CLEAR_TAIL must flush reverse delay tail within 4 ms, got {after_peak}"
        );
    }

    #[test]
    fn stereo_spread_widens_mono_input_while_zero_stays_dual_mono() {
        let sr = 48_000.0_f32;
        let n = 32_000;
        let mut mono_in = vec![0.0_f32; n];
        for (i, s) in mono_in.iter_mut().take(12_000).enumerate() {
            let env = (i as f32 / 12_000.0).min(1.0);
            *s = env * 0.7 * (std::f32::consts::TAU * 220.0 * i as f32 / sr).sin();
        }

        let mut dual_mono = ReverseDelay::new(sr, [200.0, 120.0, 0.3, 1.0]);
        assert_eq!(dual_mono.target_parameter(7), Some(0.0));
        let (mut dl, mut dr) = (vec![0.0_f32; n], vec![0.0_f32; n]);
        dual_mono.process_planar([&mono_in, &mono_in], [&mut dl, &mut dr]);
        assert_eq!(dl, dr, "stereoSpread=0 must stay bit-exact dual-mono");

        let mut wide = ReverseDelay::new(sr, [200.0, 120.0, 0.3, 1.0]);
        assert!(wide.set_parameter(7, 0.8));
        let (mut wl, mut wr) = (vec![0.0_f32; n], vec![0.0_f32; n]);
        wide.process_planar([&mono_in, &mono_in], [&mut wl, &mut wr]);
        let max_side = wl
            .iter()
            .zip(wr.iter())
            .map(|(l, r)| (l - r).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            max_side > 0.05,
            "stereoSpread=0.8 must produce wide stereo output on mono input, got {max_side}"
        );
    }
}
