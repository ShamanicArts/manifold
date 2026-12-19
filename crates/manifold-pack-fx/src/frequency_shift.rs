//! Single-sideband frequency shifter from the legacy FrequencyShiftNode: a
//! 65-tap Hamming-windowed Hilbert FIR, a quadrature oscillator and a dry/wet
//! mix. Shifts below 1 mHz pass the input through untouched.

use manifold_node::dsp_math::{QuadraturePhasor, wrap_tau_f64};
use std::f64::consts::{PI, TAU};

pub const PARAM_COUNT: usize = 2;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.0, 1.0];
const TAPS: usize = 65;
const DELAY: usize = (TAPS - 1) / 2;
const HALF_ODD_TAPS: usize = DELAY / 2; // 16 antisymmetric odd pairs: k = 1, 3, ..., 31
const HIST_LEN: usize = 128; // power-of-2 ring buffer -> zero integer divisions
const HIST_MASK: usize = HIST_LEN - 1;

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let bounded = match id {
        0 => value.clamp(-5000.0, 5000.0),
        1 => value.clamp(0.0, 1.0),
        _ => return false,
    };
    params[id as usize] = bounded;
    true
}

/// Computes the 16 non-zero odd positive-offset Hilbert FIR taps `h[DELAY + (2*j + 1)]`.
/// Because the Hamming-windowed Hilbert impulse response is strictly antisymmetric
/// (`h[DELAY - k] = -h[DELAY + k]` and even `k` are zero), evaluating the 65-tap FIR
/// requires only 16 multiply-adds per sample instead of 65.
fn hilbert_odd_taps() -> [f32; HALF_ODD_TAPS] {
    let mut odd = [0.0f32; HALF_ODD_TAPS];
    for (j, tap) in odd.iter_mut().enumerate() {
        let k = (2 * j + 1) as f64;
        let n = DELAY + (2 * j + 1);
        let ideal = (2.0 / PI) / k; // sin^2(pi * k / 2) == 1 for all odd k
        let window = 0.54 - 0.46 * (TAU * n as f64 / (TAPS - 1) as f64).cos();
        *tap = (ideal * window) as f32;
    }
    odd
}

pub struct FrequencyShift {
    sample_rate: f64,
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smooth: f32,
    odd_taps: [f32; HALF_ODD_TAPS],
    history: [[f32; HIST_LEN]; 2],
    write: usize,
    phase: f64,
    silent_samples: usize,
}

impl FrequencyShift {
    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let rate = if sample_rate > 1.0 {
            sample_rate as f64
        } else {
            44_100.0
        };
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        Self {
            sample_rate: rate,
            target,
            current: target,
            smooth: ((1.0 - (-1.0 / (0.01 * rate)).exp()) as f32).clamp(0.0001, 1.0),
            odd_taps: hilbert_odd_taps(),
            history: [[0.0; HIST_LEN]; 2],
            write: 0,
            phase: 0.0,
            silent_samples: TAPS,
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn latency_samples(&self) -> usize {
        DELAY
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn reset(&mut self) {
        self.history = [[0.0; HIST_LEN]; 2];
        self.write = 0;
        self.phase = 0.0;
        self.current = self.target;
        self.silent_samples = TAPS;
    }

    /// Returns the delayed in-phase sample and its Hilbert transform using the
    /// 16 antisymmetric odd tap pairs and bitmasked power-of-2 ring addressing.
    #[inline(always)]
    fn analytic(&mut self, channel: usize, input: f32) -> (f32, f32) {
        let history = &mut self.history[channel];
        let w = self.write;
        history[w] = input;
        let center = w.wrapping_sub(DELAY) & HIST_MASK;
        let in_phase = history[center];
        let mut quadrature = 0.0f32;
        for (j, &tap) in self.odd_taps.iter().enumerate() {
            let k = 2 * j + 1;
            let older = history[center.wrapping_sub(k) & HIST_MASK];
            let newer = history[(center + k) & HIST_MASK];
            quadrature += tap * (older - newer);
        }
        (in_phase, quadrature)
    }

    pub fn process_sample(&mut self, input: [f32; 2]) -> [f32; 2] {
        for (current, target) in self.current.iter_mut().zip(self.target) {
            *current += (target - *current) * self.smooth;
        }
        let [shift, mix] = self.current;
        let transparent = shift.abs() < 0.001 || mix <= 1.0e-5;
        let (cos, sin) = if transparent {
            (1.0, 0.0)
        } else {
            self.phase = wrap_tau_f64(self.phase + TAU * shift as f64 / self.sample_rate);
            let (s, c) = self.phase.sin_cos();
            (c as f32, s as f32)
        };
        let mut out = [0.0; 2];
        let mut peak = 0.0f32;
        for channel in 0..2 {
            let x = if input[channel].is_finite() {
                input[channel]
            } else {
                0.0
            };
            peak = peak.max(x.abs());
            if transparent {
                let history = &mut self.history[channel];
                history[self.write] = x;
                out[channel] = history[self.write.wrapping_sub(DELAY) & HIST_MASK];
            } else {
                let (in_phase, quadrature) = self.analytic(channel, x);
                let shifted = in_phase * cos - quadrature * sin;
                out[channel] = in_phase * (1.0 - mix) + shifted * mix;
            }
        }
        self.write = (self.write + 1) & HIST_MASK;
        if peak > 1.0e-7 {
            self.silent_samples = 0;
        } else {
            self.silent_samples = self.silent_samples.saturating_add(1).min(TAPS);
        }
        out
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = out_l.len().min(out_r.len()).min(in_l.len()).min(in_r.len());
        if frames == 0 {
            return;
        }

        let mut in_peak = 0.0f32;
        for i in 0..frames {
            let a = in_l[i].abs().max(in_r[i].abs());
            if a > in_peak {
                in_peak = a;
            }
        }
        if in_peak <= 1.0e-7 && self.silent_samples >= TAPS {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            self.current = self.target;
            let shift = self.current[0];
            if shift.abs() >= 0.001 {
                self.phase = wrap_tau_f64(
                    self.phase + (TAU * shift as f64 / self.sample_rate) * frames as f64,
                );
            }
            return;
        }

        let smooth_needed = (self.target[0] - self.current[0]).abs() > 1.0e-4
            || (self.target[1] - self.current[1]).abs() > 1.0e-5;

        if !smooth_needed {
            let [shift, mix] = self.current;
            if shift.abs() < 0.001 || mix <= 1.0e-5 {
                // Latency-preserving pure delay bypass: zero Hilbert FIR or trig work.
                for i in 0..frames {
                    let xl = if in_l[i].is_finite() { in_l[i] } else { 0.0 };
                    let xr = if in_r[i].is_finite() { in_r[i] } else { 0.0 };
                    let w = self.write;
                    let c = w.wrapping_sub(DELAY) & HIST_MASK;
                    self.history[0][w] = xl;
                    self.history[1][w] = xr;
                    out_l[i] = self.history[0][c];
                    out_r[i] = self.history[1][c];
                    self.write = (w + 1) & HIST_MASK;
                }
            } else {
                let inc = TAU * shift as f64 / self.sample_rate;
                let mut phasor = QuadraturePhasor::new(wrap_tau_f64(self.phase + inc), inc);
                let dry_g = 1.0 - mix;
                let full_wet = mix >= 0.999_99;
                for i in 0..frames {
                    let (s, c) = phasor.step();
                    let cos = c as f32;
                    let sin = s as f32;
                    let xl = if in_l[i].is_finite() { in_l[i] } else { 0.0 };
                    let xr = if in_r[i].is_finite() { in_r[i] } else { 0.0 };
                    let (ip_l, q_l) = self.analytic(0, xl);
                    let (ip_r, q_r) = self.analytic(1, xr);
                    let sh_l = ip_l * cos - q_l * sin;
                    let sh_r = ip_r * cos - q_r * sin;
                    if full_wet {
                        out_l[i] = sh_l;
                        out_r[i] = sh_r;
                    } else {
                        out_l[i] = ip_l * dry_g + sh_l * mix;
                        out_r[i] = ip_r * dry_g + sh_r * mix;
                    }
                    self.write = (self.write + 1) & HIST_MASK;
                }
                self.phase = wrap_tau_f64(self.phase + inc * frames as f64);
            }
            if in_peak > 1.0e-7 {
                self.silent_samples = 0;
            } else {
                self.silent_samples = self.silent_samples.saturating_add(frames).min(TAPS);
            }
            return;
        }

        for frame in 0..frames {
            let out = self.process_sample([in_l[frame], in_r[frame]]);
            out_l[frame] = out[0];
            out_r[frame] = out[1];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dominant_frequency(signal: &[f32], sample_rate: f32) -> f32 {
        // Zero-crossing period estimate over the steady part of the signal.
        let mut crossings = Vec::new();
        for i in 1..signal.len() {
            if signal[i - 1] < 0.0 && signal[i] >= 0.0 {
                crossings.push(i);
            }
        }
        let periods = crossings
            .windows(2)
            .map(|w| (w[1] - w[0]) as f32)
            .collect::<Vec<_>>();
        sample_rate / (periods.iter().sum::<f32>() / periods.len() as f32)
    }

    #[test]
    fn shifts_a_sine_by_the_requested_hertz() {
        let rate = 48_000.0f32;
        let mut shifter = FrequencyShift::new(rate, [200.0, 1.0]);
        let mut out = Vec::new();
        for n in 0..24_000 {
            let x = (TAU * 440.0 * n as f64 / rate as f64).sin() as f32;
            out.push(shifter.process_sample([x, x])[0]);
        }
        let measured = dominant_frequency(&out[4000..], rate);
        assert!((measured - 640.0).abs() < 2.0, "measured {measured} Hz");
        let peak = out[4000..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.9 && peak < 1.1, "peak {peak}");
    }

    #[test]
    fn zero_shift_is_transparent() {
        let mut shifter = FrequencyShift::new(48_000.0, [0.0, 1.0]);
        let delay = shifter.latency_samples();
        assert_eq!(delay, DELAY);
        let inputs: Vec<f32> = (0..120).map(|n| (n as f32 * 0.1).sin()).collect();
        let outputs: Vec<[f32; 2]> = inputs
            .iter()
            .map(|&x| shifter.process_sample([x, -x]))
            .collect();
        for n in delay..inputs.len() {
            assert!(
                (outputs[n][0] - inputs[n - delay]).abs() < 1e-6
                    && (outputs[n][1] + inputs[n - delay]).abs() < 1e-6,
                "frame {n}: expected ({}, {}), got {:?}",
                inputs[n - delay],
                -inputs[n - delay],
                outputs[n]
            );
        }
    }
}
