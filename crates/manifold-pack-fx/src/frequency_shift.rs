//! Single-sideband frequency shifter: an all-pass quadrature network, a
//! quadrature oscillator and a dry/wet mix. Shifts below 1 mHz pass the input
//! through untouched.
//!
//! The network is a 12-section elliptic half-band pair rotated by a quarter of
//! the sample rate. It holds the unwanted sideband 60 dB down from 10 Hz to
//! within 10 Hz of Nyquist, where a short Hilbert FIR lets bass leak both ways.

use manifold_node::dsp_math::{QuadraturePhasor, flush_denormal, wrap_tau_f64};
use std::f64::consts::{PI, TAU};

use crate::tail::{SILENCE, SleepGate, block_peak, glide, glide_coefficient};

pub const PARAM_COUNT: usize = 2;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.0, 1.0];
/// Reported latency. Hosts and saved projects already compensate for it, so it is
/// part of the node's contract even though the network itself needs none.
const DELAY: usize = 32;
/// All-pass sections in each of the two quadrature branches.
const SECTIONS: usize = 6;
/// Lowest frequency the quadrature network is designed for.
const LOWEST_HZ: f64 = 20.0;
/// How long the network can ring below its output level after the input stops.
const MEMORY: usize = 8_192;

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

/// Elliptic half-band all-pass coefficients (Valenzuela and Constantinides),
/// smallest first; they alternate between the two branches.
fn quadrature_coefficients(sample_rate: f64) -> [[f32; 2]; SECTIONS] {
    const COUNT: usize = SECTIONS * 2;
    let transition = (LOWEST_HZ / sample_rate).clamp(1e-5, 0.1);
    let k = ((1.0 - transition * 2.0) * PI / 4.0).tan().powi(2);
    let root = (1.0 - k * k).powf(0.25);
    let e = 0.5 * (1.0 - root) / (1.0 + root);
    let e4 = e.powi(4);
    let q = e * (1.0 + e4 * (2.0 + e4 * (15.0 + 150.0 * e4)));
    let order = (COUNT * 2 + 1) as f64;
    let sign = |j: i32| if j % 2 == 0 { 1.0 } else { -1.0 };

    let mut sections = [[0.0; 2]; SECTIONS];
    for index in 0..COUNT {
        let angle = (index + 1) as f64 * PI / order;
        let above: f64 = (0..10)
            .map(|j| sign(j) * q.powi(j * (j + 1)) * (f64::from(2 * j + 1) * angle).sin())
            .sum();
        let below: f64 = (1..10)
            .map(|j| sign(j) * q.powi(j * j) * (f64::from(2 * j) * angle).cos())
            .sum();
        let w = (above * q.powf(0.25) / (0.5 + below)).powi(2);
        let x = ((1.0 - w * k) * (1.0 - w / k)).sqrt() / (1.0 + w);
        sections[index / 2][index % 2] = ((1.0 - x) / (1.0 + x)) as f32;
    }
    sections
}

/// Two all-pass chains per channel whose outputs sit 90 degrees apart.
/// Lanes are `[left, right]` of the first branch, then of the second.
struct Quadrature {
    coefficients: [[f32; 4]; SECTIONS],
    /// Every section boundary one and two samples ago, indexed by `parity`.
    states: [[[f32; 4]; SECTIONS + 1]; 2],
    parity: usize,
    previous: [f32; 2],
}

impl Quadrature {
    fn new(sample_rate: f64) -> Self {
        Self {
            coefficients: quadrature_coefficients(sample_rate)
                .map(|[first, second]| [first, first, second, second]),
            states: [[[0.0; 4]; SECTIONS + 1]; 2],
            parity: 0,
            previous: [0.0; 2],
        }
    }

    fn reset(&mut self) {
        self.states = [[[0.0; 4]; SECTIONS + 1]; 2];
        self.previous = [0.0; 2];
    }

    /// In-phase and quadrature parts of a stereo frame.
    #[inline(always)]
    fn process(&mut self, input: [f32; 2]) -> ([f32; 2], [f32; 2]) {
        let older = &mut self.states[self.parity];
        self.parity ^= 1;
        let mut x = [input[0], input[1], self.previous[0], self.previous[1]];
        self.previous = input;
        for (section, coefficient) in self.coefficients.iter().enumerate() {
            let mut y = [0.0; 4];
            for lane in 0..4 {
                y[lane] =
                    coefficient[lane] * (x[lane] + older[section + 1][lane]) - older[section][lane];
            }
            older[section] = x;
            x = y;
        }
        older[SECTIONS] = x;
        ([x[2], x[3]], [-x[0], -x[1]])
    }

    fn flush(&mut self) {
        for value in self.states.as_flattened_mut().as_flattened_mut() {
            *value = flush_denormal(*value);
        }
    }
}

pub struct FrequencyShift {
    sample_rate: f64,
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smooth: f32,
    quadrature: Quadrature,
    delay: [[f32; 2]; DELAY],
    write: usize,
    phase: f64,
    sleep: SleepGate,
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
            smooth: glide_coefficient(rate as f32, 0.01),
            quadrature: Quadrature::new(rate),
            delay: [[0.0; 2]; DELAY],
            write: 0,
            phase: 0.0,
            sleep: SleepGate::new(),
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
        self.quadrature.reset();
        self.delay = [[0.0; 2]; DELAY];
        self.write = 0;
        self.phase = 0.0;
        self.current = self.target;
        self.sleep.reset();
    }

    #[inline(always)]
    fn delayed(&mut self, input: [f32; 2]) -> [f32; 2] {
        let finite = input.map(|x| if x.is_finite() { x } else { 0.0 });
        let output = std::mem::replace(&mut self.delay[self.write], finite);
        self.write = (self.write + 1) % DELAY;
        output
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = out_l.len().min(out_r.len()).min(in_l.len()).min(in_r.len());
        if frames == 0 {
            return;
        }
        let input_peak = block_peak([&in_l[..frames], &in_r[..frames]]);
        if self.sleep.skip(input_peak) {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            self.current = self.target;
            return;
        }

        let [shift, mix] = self.target;
        glide(&mut self.current[0], shift, 0.0, 1.0e-3);
        glide(&mut self.current[1], mix, 0.0, 1.0e-5);
        let settled = self.current == self.target;
        let transparent = settled && (shift.abs() < 0.001 || mix <= 1.0e-5);
        if transparent {
            for frame in 0..frames {
                let dry = self.delayed([in_l[frame], in_r[frame]]);
                // Keep the network running so a new shift starts from live history.
                self.quadrature.process(dry);
                out_l[frame] = dry[0];
                out_r[frame] = dry[1];
            }
        } else if settled {
            let increment = TAU * f64::from(shift) / self.sample_rate;
            let mut phasor = QuadraturePhasor::new(wrap_tau_f64(self.phase + increment), increment);
            for frame in 0..frames {
                let (sin, cos) = phasor.step();
                let dry = self.delayed([in_l[frame], in_r[frame]]);
                let wet = self.shifted(dry, sin as f32, cos as f32);
                out_l[frame] = dry[0] + (wet[0] - dry[0]) * mix;
                out_r[frame] = dry[1] + (wet[1] - dry[1]) * mix;
            }
            self.phase = wrap_tau_f64(self.phase + increment * frames as f64);
        } else {
            for frame in 0..frames {
                glide(&mut self.current[0], shift, self.smooth, 1.0e-3);
                glide(&mut self.current[1], mix, self.smooth, 1.0e-5);
                let [shift, mix] = self.current;
                self.phase = wrap_tau_f64(self.phase + TAU * f64::from(shift) / self.sample_rate);
                let (sin, cos) = self.phase.sin_cos();
                let dry = self.delayed([in_l[frame], in_r[frame]]);
                let wet = self.shifted(dry, sin as f32, cos as f32);
                out_l[frame] = dry[0] + (wet[0] - dry[0]) * mix;
                out_r[frame] = dry[1] + (wet[1] - dry[1]) * mix;
            }
        }
        self.quadrature.flush();
        let output_peak = block_peak([&out_l[..frames], &out_r[..frames]]);
        let activity = input_peak.max(output_peak);
        if self.sleep.settle(activity, frames, MEMORY) {
            debug_assert!(activity <= SILENCE);
            self.quadrature.reset();
            self.delay = [[0.0; 2]; DELAY];
        }
    }

    #[inline(always)]
    fn shifted(&mut self, dry: [f32; 2], sin: f32, cos: f32) -> [f32; 2] {
        let (in_phase, quadrature) = self.quadrature.process(dry);
        [0, 1].map(|channel| in_phase[channel] * cos - quadrature[channel] * sin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(node: &mut FrequencyShift, input: &[f32]) -> Vec<f32> {
        let (mut left, mut right) = (vec![0.0; input.len()], vec![0.0; input.len()]);
        for start in (0..input.len()).step_by(128) {
            let span = start..(start + 128).min(input.len());
            node.process_planar(
                [&input[span.clone()], &input[span.clone()]],
                [&mut left[span.clone()], &mut right[span]],
            );
        }
        assert_eq!(left, right);
        left
    }

    fn sine(hz: f64, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|n| (TAU * hz * n as f64 / 48_000.0).sin() as f32)
            .collect()
    }

    /// Amplitude of one frequency, over a whole number of seconds.
    fn amplitude(signal: &[f32], hz: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (n, &x) in signal.iter().enumerate() {
            let (s, c) = (TAU * hz * n as f64 / 48_000.0).sin_cos();
            re += f64::from(x) * c;
            im += f64::from(x) * s;
        }
        2.0 * re.hypot(im) / signal.len() as f64
    }

    #[test]
    fn shifts_every_register_by_the_requested_hertz_without_an_image() {
        for (tone, shift) in [(60.0, 25.0), (440.0, 200.0), (6_000.0, -700.0)] {
            let mut node = FrequencyShift::new(48_000.0, [shift, 1.0]);
            let out = render(&mut node, &sine(tone, 96_000));
            let steady = &out[48_000..];
            let wanted = amplitude(steady, tone + f64::from(shift));
            let image = amplitude(steady, tone - f64::from(shift));
            assert!(
                (wanted - 1.0).abs() < 0.01,
                "{tone} Hz came out at {wanted}"
            );
            assert!(image < 0.003, "{tone} Hz left an image of {image}");
        }
    }

    #[test]
    fn zero_shift_is_transparent_after_the_reported_latency() {
        let mut node = FrequencyShift::new(48_000.0, [0.0, 1.0]);
        let latency = node.latency_samples();
        let input = sine(500.0, 512);
        let out = render(&mut node, &input);
        assert_eq!(out[latency..], input[..512 - latency]);
    }

    #[test]
    fn falls_silent_after_its_input() {
        let mut node = FrequencyShift::new(48_000.0, [120.0, 1.0]);
        render(&mut node, &sine(80.0, 9_600));
        render(&mut node, &vec![0.0; 48_000]);
        assert!(node.sleep.skip(0.0));
    }
}
