//! Single-sideband frequency shifter from the legacy FrequencyShiftNode: a
//! 65-tap Hamming-windowed Hilbert FIR, a quadrature oscillator and a dry/wet
//! mix. Shifts below 1 mHz pass the input through untouched.

use std::f64::consts::{PI, TAU};

pub const PARAM_COUNT: usize = 2;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.0, 1.0];
const TAPS: usize = 65;
const DELAY: usize = (TAPS - 1) / 2;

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

fn hilbert_taps() -> [f32; TAPS] {
    let mut taps = [0.0f32; TAPS];
    for (n, tap) in taps.iter_mut().enumerate() {
        let k = n as f64 - DELAY as f64;
        if k == 0.0 {
            continue;
        }
        let ideal = (2.0 / PI) * (PI * k / 2.0).sin().powi(2) / k;
        let window = 0.54 - 0.46 * (TAU * n as f64 / (TAPS - 1) as f64).cos();
        *tap = (ideal * window) as f32;
    }
    taps
}

pub struct FrequencyShift {
    sample_rate: f64,
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smooth: f32,
    taps: [f32; TAPS],
    history: [[f32; TAPS]; 2],
    write: usize,
    phase: f64,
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
            taps: hilbert_taps(),
            history: [[0.0; TAPS]; 2],
            write: 0,
            phase: 0.0,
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
        self.history = [[0.0; TAPS]; 2];
        self.write = 0;
        self.phase = 0.0;
        self.current = self.target;
    }

    /// Returns the delayed in-phase sample and its Hilbert transform.
    fn analytic(&mut self, channel: usize, input: f32) -> (f32, f32) {
        let history = &mut self.history[channel];
        history[self.write] = input;
        let mut quadrature = 0.0f32;
        for (n, tap) in self.taps.iter().enumerate() {
            if *tap == 0.0 {
                continue;
            }
            let index = (self.write + TAPS - n) % TAPS;
            quadrature += tap * history[index];
        }
        let in_phase = history[(self.write + TAPS - DELAY) % TAPS];
        (in_phase, quadrature)
    }

    pub fn process_sample(&mut self, input: [f32; 2]) -> [f32; 2] {
        for (current, target) in self.current.iter_mut().zip(self.target) {
            *current += (target - *current) * self.smooth;
        }
        let [shift, mix] = self.current;
        let transparent = shift.abs() < 0.001;
        let (cos, sin) = if transparent {
            (1.0, 0.0)
        } else {
            self.phase += TAU * shift as f64 / self.sample_rate;
            self.phase = self.phase.rem_euclid(TAU);
            (self.phase.cos() as f32, self.phase.sin() as f32)
        };
        let mut out = [0.0; 2];
        for channel in 0..2 {
            let x = if input[channel].is_finite() {
                input[channel]
            } else {
                0.0
            };
            let (in_phase, quadrature) = self.analytic(channel, x);
            out[channel] = if transparent {
                in_phase
            } else {
                let shifted = in_phase * cos - quadrature * sin;
                in_phase * (1.0 - mix) + shifted * mix
            };
        }
        self.write = (self.write + 1) % TAPS;
        out
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [left, right] = output;
        for frame in 0..left.len().min(right.len()) {
            let out = self.process_sample([input[0][frame], input[1][frame]]);
            left[frame] = out[0];
            right[frame] = out[1];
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
