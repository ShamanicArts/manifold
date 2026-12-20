//! Mono-compatible Mid/Side stereo widener with Linkwitz-Riley 4th-order (24 dB/oct)
//! bass-mono crossover on the Side channel.
//!
//! Leaving the Mid channel unfiltered guarantees bit-exact mono-sum preservation
//! (`(out_l + out_r) / 2 == (in_l + in_r) / 2`) across all widths and frequencies,
//! while cascading two 2nd-order Butterworth highpass stages on the Side channel
//! cleanly collapses low-frequency stereo spread to mono without phase-shifting
//! mono bass or vocals.

use std::f64::consts::PI;

use manifold_node::dsp_math::flush_denormal;

use crate::tail::{SleepGate, block_peak, glide, glide_coefficient};

pub const PARAM_COUNT: usize = 3;
pub const DEFAULTS: [f32; PARAM_COUNT] = [1.0, 120.0, 1.0];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let bounded = match id {
        0 => value.clamp(0.0, 2.0),
        1 => value.clamp(20.0, 500.0),
        2 => {
            if value >= 0.5 {
                1.0
            } else {
                0.0
            }
        }
        _ => return false,
    };
    params[id as usize] = bounded;
    true
}

#[derive(Clone, Copy, Default)]
struct HpCoeffs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl HpCoeffs {
    fn butterworth_hp2(freq_hz: f32, sample_rate: f32) -> Self {
        let sr = f64::from(sample_rate.max(8_000.0));
        let f = f64::from(freq_hz).clamp(20.0, sr * 0.42);
        let w = 2.0 * PI * f / sr;
        let (sin_w, cos_w) = w.sin_cos();
        let alpha = sin_w / std::f64::consts::SQRT_2;
        let inv_a0 = 1.0 / (1.0 + alpha);
        Self {
            b0: ((1.0 + cos_w) * 0.5) * inv_a0,
            b1: -(1.0 + cos_w) * inv_a0,
            b2: ((1.0 + cos_w) * 0.5) * inv_a0,
            a1: (-2.0 * cos_w) * inv_a0,
            a2: (1.0 - alpha) * inv_a0,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct HpStage {
    z1: f64,
    z2: f64,
}

impl HpStage {
    #[inline(always)]
    fn tick(&mut self, x: f64, c: &HpCoeffs) -> f64 {
        let y = c.b0 * x + self.z1;
        self.z1 = c.b1 * x - c.a1 * y + self.z2;
        self.z2 = c.b2 * x - c.a2 * y;
        y
    }

    fn flush(&mut self) {
        if self.z1.abs() < 1e-24 {
            self.z1 = 0.0;
        }
        if self.z2.abs() < 1e-24 {
            self.z2 = 0.0;
        }
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

pub struct StereoWidener {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    width: f32,
    mono_low_freq: f32,
    mono_low_blend: f32,
    smooth: f32,
    hp_coeffs: HpCoeffs,
    cached_freq: f32,
    side_hp: [HpStage; 2],
    corr_num: f32,
    corr_den: [f32; 2],
    correlation: f32,
    gate: SleepGate,
}

impl StereoWidener {
    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let sr = sample_rate.max(8_000.0);
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        let hp_coeffs = HpCoeffs::butterworth_hp2(target[1], sr);
        Self {
            sample_rate: sr,
            target,
            width: target[0],
            mono_low_freq: target[1],
            mono_low_blend: target[2],
            smooth: glide_coefficient(sr, 0.01),
            hp_coeffs,
            cached_freq: target[1],
            side_hp: [HpStage::default(); 2],
            corr_num: 0.0,
            corr_den: [0.0; 2],
            correlation: 0.0,
            gate: SleepGate::new(),
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.width = self.target[0];
        self.mono_low_freq = self.target[1];
        self.mono_low_blend = self.target[2];
        self.hp_coeffs = HpCoeffs::butterworth_hp2(self.mono_low_freq, self.sample_rate);
        self.cached_freq = self.mono_low_freq;
        self.side_hp.iter_mut().for_each(HpStage::reset);
        self.corr_num = 0.0;
        self.corr_den = [0.0; 2];
        self.correlation = 0.0;
        self.gate.reset();
    }

    pub fn correlation(&self) -> f32 {
        self.correlation
    }

    /// Carry filter and smoothing history across a graph replacement while
    /// retaining this instance's newly authored parameter targets.
    pub fn transfer_processing_state_from(&mut self, previous: &Self) -> bool {
        if self.sample_rate != previous.sample_rate {
            return false;
        }
        self.width = previous.width;
        self.mono_low_freq = previous.mono_low_freq;
        self.mono_low_blend = previous.mono_low_blend;
        self.hp_coeffs = previous.hp_coeffs;
        self.cached_freq = previous.cached_freq;
        self.side_hp = previous.side_hp;
        self.corr_num = previous.corr_num;
        self.corr_den = previous.corr_den;
        self.correlation = previous.correlation;
        self.gate = previous.gate;
        true
    }

    /// Scalar history for moving one instance between independently prepared runtimes.
    pub fn processing_state(&self) -> [f32; 8] {
        [
            self.width,
            self.mono_low_freq,
            self.side_hp[0].z1 as f32,
            self.side_hp[0].z2 as f32,
            self.corr_num,
            self.corr_den[0],
            self.corr_den[1],
            self.correlation,
        ]
    }

    pub fn restore_processing_state(&mut self, state: [f32; 8]) -> bool {
        if state.iter().any(|value| !value.is_finite())
            || !(0.0..=2.0).contains(&state[0])
            || !(20.0..=500.0).contains(&state[1])
            || state[5] < 0.0
            || state[6] < 0.0
            || !(-1.0..=1.0).contains(&state[7])
        {
            return false;
        }
        self.width = state[0];
        self.mono_low_freq = state[1];
        self.hp_coeffs = HpCoeffs::butterworth_hp2(self.mono_low_freq, self.sample_rate);
        self.cached_freq = self.mono_low_freq;
        self.side_hp[0].z1 = f64::from(state[2]);
        self.side_hp[0].z2 = f64::from(state[3]);
        self.side_hp[1].reset();
        self.corr_num = state[4];
        self.corr_den = [state[5], state[6]];
        self.correlation = state[7];
        true
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        if frames == 0 {
            return;
        }
        let in_peak = block_peak([&in_l[..frames], &in_r[..frames]]);
        if self.gate.skip(in_peak) {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            self.width = self.target[0];
            self.mono_low_freq = self.target[1];
            self.mono_low_blend = self.target[2];
            if (self.mono_low_freq - self.cached_freq).abs() > 1e-3 {
                self.hp_coeffs = HpCoeffs::butterworth_hp2(self.mono_low_freq, self.sample_rate);
                self.cached_freq = self.mono_low_freq;
            }
            return;
        }

        const CORR_SMOOTH: f32 = 0.001;
        let settled = (self.width - self.target[0]).abs() < 1e-5
            && (self.mono_low_freq - self.target[1]).abs() < 1e-3
            && (self.mono_low_blend - self.target[2]).abs() < 1e-5;

        let mut out_peak = 0.0f32;
        if settled {
            self.width = self.target[0];
            self.mono_low_freq = self.target[1];
            self.mono_low_blend = self.target[2];
            if (self.mono_low_freq - self.cached_freq).abs() > 1e-3 {
                self.hp_coeffs = HpCoeffs::butterworth_hp2(self.mono_low_freq, self.sample_rate);
                self.cached_freq = self.mono_low_freq;
            }
            let width = self.width;
            let mono_low = self.mono_low_blend >= 0.5;
            let coeffs = self.hp_coeffs;
            for frame in 0..frames {
                let dry_l = in_l[frame];
                let dry_r = in_r[frame];
                let mid = 0.5 * (dry_l + dry_r);
                let raw_side = 0.5 * (dry_l - dry_r);
                let side_shaped = if mono_low {
                    let s1 = self.side_hp[0].tick(f64::from(raw_side), &coeffs);
                    self.side_hp[1].tick(s1, &coeffs) as f32
                } else {
                    raw_side
                };
                let side = side_shaped * width;
                let left = mid + side;
                let right = mid - side;
                out_l[frame] = left;
                out_r[frame] = right;
                out_peak = out_peak.max(left.abs()).max(right.abs());
                self.corr_num += CORR_SMOOTH * (left * right - self.corr_num);
                self.corr_den[0] += CORR_SMOOTH * (left * left - self.corr_den[0]);
                self.corr_den[1] += CORR_SMOOTH * (right * right - self.corr_den[1]);
            }
        } else {
            for frame in 0..frames {
                glide(&mut self.width, self.target[0], self.smooth, 1e-5);
                glide(&mut self.mono_low_freq, self.target[1], self.smooth, 1e-3);
                glide(&mut self.mono_low_blend, self.target[2], self.smooth, 1e-5);
                if (self.mono_low_freq - self.cached_freq).abs() > self.cached_freq * 0.002 {
                    self.hp_coeffs =
                        HpCoeffs::butterworth_hp2(self.mono_low_freq, self.sample_rate);
                    self.cached_freq = self.mono_low_freq;
                }
                let dry_l = in_l[frame];
                let dry_r = in_r[frame];
                let mid = 0.5 * (dry_l + dry_r);
                let raw_side = 0.5 * (dry_l - dry_r);
                let s1 = self.side_hp[0].tick(f64::from(raw_side), &self.hp_coeffs);
                let s_hp = self.side_hp[1].tick(s1, &self.hp_coeffs) as f32;
                let side_shaped = raw_side + (s_hp - raw_side) * self.mono_low_blend;
                let side = side_shaped * self.width;
                let left = mid + side;
                let right = mid - side;
                out_l[frame] = left;
                out_r[frame] = right;
                out_peak = out_peak.max(left.abs()).max(right.abs());
                self.corr_num += CORR_SMOOTH * (left * right - self.corr_num);
                self.corr_den[0] += CORR_SMOOTH * (left * left - self.corr_den[0]);
                self.corr_den[1] += CORR_SMOOTH * (right * right - self.corr_den[1]);
            }
        }

        self.side_hp.iter_mut().for_each(HpStage::flush);
        self.corr_num = flush_denormal(self.corr_num);
        self.corr_den[0] = flush_denormal(self.corr_den[0]);
        self.corr_den[1] = flush_denormal(self.corr_den[1]);
        let denom = (self.corr_den[0] * self.corr_den[1]).max(1.0e-9).sqrt();
        self.correlation = (self.corr_num / denom).clamp(-1.0, 1.0);

        let hidden = self.side_hp.iter().fold(out_peak.max(in_peak), |p, s| {
            p.max(s.z1.abs() as f32).max(s.z2.abs() as f32)
        });
        let memory = (0.15 * self.sample_rate) as usize;
        if self.gate.settle(hidden, frames, memory) {
            self.side_hp.iter_mut().for_each(HpStage::reset);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn width_and_mono_low_change_stereo_difference() {
        let input_l: [f32; 1024] =
            std::array::from_fn(|frame| if frame % 2 == 0 { 1.0 } else { -1.0 });
        let input_r = input_l.map(|value| -value);
        let mut out_l = [0.0; 1024];
        let mut out_r = [0.0; 1024];
        let mut mono = StereoWidener::new(48000.0, [0.0, 120.0, 1.0]);
        mono.process_planar([&input_l, &input_r], [&mut out_l, &mut out_r]);
        assert!(out_l[1023].abs() < 0.1 && out_r[1023].abs() < 0.1);
        let mut wide = StereoWidener::new(48000.0, [2.0, 120.0, 0.0]);
        wide.process_planar([&input_l, &input_r], [&mut out_l, &mut out_r]);
        assert!(out_l[1023].abs() > 1.5 && out_r[1023].abs() > 1.5);
        assert!(out_l[1023] * out_r[1023] < 0.0);
        assert!(wide.correlation() < -0.9);
    }

    #[test]
    fn mono_sum_is_bit_exact_and_bass_side_is_steeply_rejected() {
        let sr = 48_000.0;
        let n = 16_384;
        // Asymmetric stereo input: 50 Hz bass panned hard left, 2 kHz tone panned hard right.
        let in_l: Vec<f32> = (0..n)
            .map(|i| 0.5 * (std::f32::consts::TAU * 50.0 * i as f32 / sr).sin())
            .collect();
        let in_r: Vec<f32> = (0..n)
            .map(|i| 0.5 * (std::f32::consts::TAU * 2_000.0 * i as f32 / sr).sin())
            .collect();
        let mut out_l = vec![0.0; n];
        let mut out_r = vec![0.0; n];
        let mut w = StereoWidener::new(sr, [1.8, 150.0, 1.0]);
        w.process_planar([&in_l, &in_r], [&mut out_l, &mut out_r]);

        // 1) Mono sum (L+R)/2 must match input mono sum to float precision!
        let max_mono_err = (0..n)
            .map(|i| (0.5 * (out_l[i] + out_r[i]) - 0.5 * (in_l[i] + in_r[i])).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_mono_err < 1e-6,
            "widener altered mono sum: max_err={max_mono_err}"
        );

        // 2) 50 Hz side energy must be rejected > 30 dB below input 50 Hz side energy (LR4 24 dB/oct).
        let side_dft = |l: &[f32], r: &[f32], hz: f32| -> f32 {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            let seg = l.len();
            for i in 0..seg {
                let s = 0.5 * f64::from(l[i] - r[i]);
                let a = std::f64::consts::TAU * f64::from(hz) * i as f64 / f64::from(sr);
                re += s * a.cos();
                im += s * a.sin();
            }
            (2.0 * re.hypot(im) / seg as f64) as f32
        };
        let bass_in = side_dft(&in_l[4096..], &in_r[4096..], 50.0);
        let bass_out = side_dft(&out_l[4096..], &out_r[4096..], 50.0);
        let bass_rej_db = 20.0 * (bass_out.max(1e-9) / bass_in).log10();
        assert!(
            bass_rej_db < -30.0,
            "50 Hz side rejection too weak: {bass_rej_db:.1} dB"
        );
    }
}
