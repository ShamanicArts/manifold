//! Stereo constant-peak bandpass resonator using Topology-Preserving Transform
//! (Cytomic SVF, Simper 2013) in `f64` internal state.
//!
//! Replaces the Direct Form I `f32` biquad while preserving exact parameter IDs,
//! ranges, and unity peak gain at resonance (`gain * (v1 / Q)`), gaining
//! unconditional modulation stability up to `Q = 500`, accurate bass tuning,
//! denormal flushing, and zero-CPU idle sleep.

use std::f64::consts::PI;

use crate::tail::{SleepGate, block_peak};

pub const PARAM_COUNT: usize = 3;
pub const DEFAULTS: [f32; PARAM_COUNT] = [1.0, 1000.0, 10.0];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let (low, high) = match id {
        0 => (0.0, 4.0),
        1 => (20.0, 20_000.0),
        2 => (0.01, 500.0),
        _ => return false,
    };
    params[id as usize] = value.clamp(low, high);
    true
}

#[derive(Clone, Copy, Default)]
struct SvfState {
    ic1eq: f64,
    ic2eq: f64,
}

impl SvfState {
    fn reset(&mut self) {
        self.ic1eq = 0.0;
        self.ic2eq = 0.0;
    }

    fn flush(&mut self) {
        if self.ic1eq.abs() < 1e-24 {
            self.ic1eq = 0.0;
        }
        if self.ic2eq.abs() < 1e-24 {
            self.ic2eq = 0.0;
        }
    }

    #[inline(always)]
    fn level(&self) -> f32 {
        (self.ic1eq.abs().max(self.ic2eq.abs())) as f32
    }
}

#[derive(Clone, Copy)]
struct SvfCoeffs {
    a1: f64,
    a2: f64,
    a3: f64,
    out_scale: f64,
}

#[inline]
fn coefficients(sample_rate: f64, gain: f64, frequency: f64, q: f64) -> SvfCoeffs {
    let f = frequency.clamp(20.0, sample_rate * 0.45);
    let q_clamped = q.clamp(0.01, 500.0);
    let g = (PI * f / sample_rate).tan();
    let k = 1.0 / q_clamped;
    let a1 = 1.0 / (1.0 + g * (g + k));
    let a2 = g * a1;
    let a3 = g * a2;
    // Constant 0 dB peak gain at resonance: |H_bp(j*w0)| = Q = 1/k => k * v1 has unity peak.
    SvfCoeffs {
        a1,
        a2,
        a3,
        out_scale: k * gain,
    }
}

pub struct Resonator {
    sample_rate: f64,
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    states: [SvfState; 2],
    gate: SleepGate,
}

impl Resonator {
    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        Self {
            sample_rate: if sample_rate > 1.0 {
                f64::from(sample_rate)
            } else {
                44_100.0
            },
            target,
            current: target,
            states: [SvfState::default(); 2],
            gate: SleepGate::new(),
        }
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
        self.states = [SvfState::default(); 2];
        self.gate.reset();
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let frames = input[0].len();
        assert_eq!(frames, input[1].len());
        assert_eq!(frames, output[0].len());
        assert_eq!(frames, output[1].len());
        if frames == 0 {
            return;
        }
        let target = [
            self.target[0],
            self.target[1].clamp(20.0, (self.sample_rate * 0.45) as f32),
            self.target[2],
        ];
        let in_peak = block_peak(input);
        if self.gate.skip(in_peak) {
            output[0].fill(0.0);
            output[1].fill(0.0);
            self.current = target;
            return;
        }

        let step = std::array::from_fn::<_, PARAM_COUNT, _>(|id| {
            (target[id] - self.current[id]) / frames as f32
        });
        let steady = if step == [0.0; PARAM_COUNT] {
            Some(coefficients(
                self.sample_rate,
                f64::from(target[0]),
                f64::from(target[1]),
                f64::from(target[2]),
            ))
        } else {
            None
        };

        let mut gain = self.current[0];
        let mut frequency = self.current[1];
        let mut q = self.current[2];
        let mut out_peak = 0.0f32;
        for frame in 0..frames {
            gain += step[0];
            frequency += step[1];
            q += step[2];
            let c = steady.unwrap_or_else(|| {
                coefficients(
                    self.sample_rate,
                    f64::from(gain),
                    f64::from(frequency),
                    f64::from(q),
                )
            });
            for channel in 0..2 {
                let st = &mut self.states[channel];
                let x = f64::from(input[channel][frame]);
                let v3 = x - st.ic2eq;
                let v1 = c.a1 * st.ic1eq + c.a2 * v3;
                let v2 = st.ic2eq + c.a2 * st.ic1eq + c.a3 * v3;
                st.ic1eq = 2.0 * v1 - st.ic1eq;
                st.ic2eq = 2.0 * v2 - st.ic2eq;
                let mut y = (v1 * c.out_scale) as f32;
                if !y.is_finite() {
                    y = 0.0;
                    st.reset();
                }
                output[channel][frame] = y;
                out_peak = out_peak.max(y.abs());
            }
        }
        self.current = target;
        self.states[0].flush();
        self.states[1].flush();

        let hidden = in_peak
            .max(out_peak)
            .max(self.states[0].level())
            .max(self.states[1].level());
        // High Q can ring for seconds; sleep once filter state itself has decayed.
        let memory = (0.15 * self.sample_rate) as usize;
        if self.gate.settle(hidden, frames, memory) {
            self.states[0].reset();
            self.states[1].reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impulse_rings_and_parameters_reach_target_after_block() {
        let mut resonator = Resonator::new(48_000.0, DEFAULTS);
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        let mut impulse = [0.0; 128];
        impulse[0] = 1.0;
        resonator.process_planar([&impulse, &impulse], [&mut left, &mut right]);
        assert_eq!(left, right);
        assert!(left[0] > 0.0 && left[1] > 0.0);
        assert!(left.iter().all(|value| value.is_finite()));
        assert!(resonator.set_parameter(1, 2200.0));
        resonator.process_planar([&impulse, &impulse], [&mut left, &mut right]);
        assert_eq!(resonator.current[1], 2200.0);
        assert!(left.iter().all(|value| value.is_finite()));
    }

    #[test]
    fn extreme_q_500_stays_accurate_in_bass_and_stable_under_fast_sweep() {
        let sr = 48_000.0;
        let mut res = Resonator::new(sr, [1.0, 60.0, 500.0]);
        // At f0=60 Hz, Q=500, ring-up time constant is tau = Q / (pi * f0) = 2.653 s.
        // Verify after 1.0 s that the envelope matches exact analytical theory (1 - e^(-1/tau) ≈ 0.314).
        let n = 48_000;
        let sine60: Vec<f32> = (0..n)
            .map(|i| (std::f32::consts::TAU * 60.0 * i as f32 / sr).sin())
            .collect();
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        for start in (0..n).step_by(128) {
            let end = (start + 128).min(n);
            res.process_planar(
                [&sine60[start..end], &sine60[start..end]],
                [&mut l[start..end], &mut r[start..end]],
            );
        }
        let expected_1s = 1.0 - (-1.0_f32 / (500.0 / (std::f32::consts::PI * 60.0))).exp();
        let tail_peak = l[47_000..].iter().fold(0.0f32, |a, b| a.max(b.abs()));
        assert!(
            (tail_peak - expected_1s).abs() < 0.02,
            "Q=500 60 Hz tuning drifted: tail_peak={tail_peak}, expected≈{expected_1s}"
        );

        // And at 400 Hz, Q=500 (tau=0.398 s), steady peak reaches >0.9 after 1 s.
        let mut res400 = Resonator::new(sr, [1.0, 400.0, 500.0]);
        let sine400: Vec<f32> = (0..n)
            .map(|i| (std::f32::consts::TAU * 400.0 * i as f32 / sr).sin())
            .collect();
        let (mut l4, mut r4) = (vec![0.0; n], vec![0.0; n]);
        for start in (0..n).step_by(128) {
            let end = (start + 128).min(n);
            res400.process_planar(
                [&sine400[start..end], &sine400[start..end]],
                [&mut l4[start..end], &mut r4[start..end]],
            );
        }
        let peak400 = l4[46_000..].iter().fold(0.0f32, |a, b| a.max(b.abs()));
        assert!(
            peak400 > 0.90 && peak400 < 1.05,
            "Q=500 400 Hz steady gain drifted: peak400={peak400}"
        );

        // Rapid sweep from 60 Hz to 14 kHz and back at Q=500 must stay bounded and finite.
        for block in 0..40 {
            let f = if block % 2 == 0 { 14_000.0 } else { 40.0 };
            res.set_parameter(1, f);
            let mut bl = [0.0f32; 128];
            let mut br = [0.0f32; 128];
            res.process_planar([&sine60[..128], &sine60[..128]], [&mut bl, &mut br]);
            assert!(
                bl.iter().all(|v| v.is_finite() && v.abs() < 4.0),
                "TPT resonator blew up under Q=500 sweep"
            );
        }
    }
}
