//! Stereo port of the original FormantFilterNode.

use std::f32::consts::PI;

pub const PARAM_COUNT: usize = 5;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.0, 0.0, 6.0, 1.2, 1.0];
const LIMITS: [(f32, f32); PARAM_COUNT] = [
    (0.0, 4.0),
    (-12.0, 12.0),
    (1.0, 20.0),
    (0.5, 8.0),
    (0.0, 1.0),
];
const FORMANTS: [[f32; 3]; 5] = [
    [800.0, 1150.0, 2900.0],
    [400.0, 1700.0, 2600.0],
    [350.0, 1900.0, 2800.0],
    [450.0, 800.0, 2830.0],
    [325.0, 700.0, 2700.0],
];
const GAINS: [f32; 3] = [1.0, 0.8, 0.55];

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
struct State {
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

#[derive(Clone, Copy, Default)]
struct Coeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Coeffs {
    fn bandpass(sample_rate: f32, frequency: f32, q: f32) -> Self {
        let f = frequency.clamp(40.0, 16_000.0);
        let q = q.clamp(0.2, 50.0);
        let w0 = 2.0 * PI * f / sample_rate;
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: alpha / a0,
            b1: 0.0,
            b2: -alpha / a0,
            a1: -2.0 * w0.cos() / a0,
            a2: (1.0 - alpha) / a0,
        }
    }

    fn process(self, x: f32, state: &mut State) -> f32 {
        let y = self.b0 * x + self.b1 * state.x1 + self.b2 * state.x2
            - self.a1 * state.y1
            - self.a2 * state.y2;
        state.x2 = state.x1;
        state.x1 = x;
        state.y2 = state.y1;
        state.y1 = y;
        y
    }
}

pub struct FormantFilter {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    last_coeff: [f32; 3],
    smooth: f32,
    coeffs: [Coeffs; 3],
    states: [[State; 3]; 2],
}

impl FormantFilter {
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
        let mut node = Self {
            sample_rate: rate,
            target,
            current: target,
            last_coeff: [0.0; 3],
            smooth: ((1.0 - (-1.0 / (0.01 * rate as f64)).exp()) as f32).clamp(0.0001, 1.0),
            coeffs: [Coeffs::default(); 3],
            states: [[State::default(); 3]; 2],
        };
        node.update_coeffs(true);
        node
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
        self.states = [[State::default(); 3]; 2];
        self.update_coeffs(true);
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    fn update_coeffs(&mut self, force: bool) {
        let current = [self.current[0], self.current[1], self.current[2]];
        if !force
            && (current[0] - self.last_coeff[0]).abs() <= 0.01
            && (current[1] - self.last_coeff[1]).abs() <= 0.02
            && (current[2] - self.last_coeff[2]).abs() <= 0.02
        {
            return;
        }
        let low = self.current[0].floor().clamp(0.0, 4.0) as usize;
        let high = (low + 1).min(4);
        let fraction = (self.current[0] - low as f32).clamp(0.0, 1.0);
        let shift = 2.0_f32.powf(self.current[1] / 12.0);
        let bands = FORMANTS[low].iter().zip(&FORMANTS[high]);
        for (coeffs, (&low_hz, &high_hz)) in self.coeffs.iter_mut().zip(bands) {
            let base = low_hz + fraction * (high_hz - low_hz);
            *coeffs = Coeffs::bandpass(self.sample_rate, base * shift, self.current[2]);
        }
        self.last_coeff = current;
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        if self.target[4] <= 1.0e-4 && self.current[4] <= 1.0e-4 {
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
            self.current = self.target;
            self.states = [[State::default(); 3]; 2];
            self.update_coeffs(false);
            return;
        }
        let states_silent = self.states.iter().all(|ch| {
            ch.iter().all(|s| {
                s.x1.abs() < 1e-7 && s.x2.abs() < 1e-7 && s.y1.abs() < 1e-7 && s.y2.abs() < 1e-7
            })
        });
        if states_silent {
            let mut in_peak = 0.0f32;
            for i in 0..frames {
                let a = in_l[i].abs().max(in_r[i].abs());
                if a > in_peak {
                    in_peak = a;
                }
            }
            if in_peak <= 1e-7 {
                out_l[..frames].fill(0.0);
                out_r[..frames].fill(0.0);
                self.current = self.target;
                self.update_coeffs(false);
                return;
            }
        }
        let smooth_needed =
            (0..PARAM_COUNT).any(|id| (self.target[id] - self.current[id]).abs() > 1e-5);
        if !smooth_needed {
            let drive = self.current[3];
            let mix = self.current[4];
            let dry_g = 1.0 - mix;
            let [c0, c1, c2] = self.coeffs;
            for frame in 0..frames {
                for (ch, dry, out) in [
                    (0, in_l[frame], &mut out_l[frame]),
                    (1, in_r[frame], &mut out_r[frame]),
                ] {
                    let driven = manifold_node::dsp_math::fast_tanh(dry * drive);
                    let st = &mut self.states[ch];
                    let wet = c0.process(driven, &mut st[0]) * GAINS[0]
                        + c1.process(driven, &mut st[1]) * GAINS[1]
                        + c2.process(driven, &mut st[2]) * GAINS[2];
                    let wet = manifold_node::dsp_math::fast_tanh(wet);
                    *out = dry * dry_g + wet * mix;
                }
            }
        } else {
            for frame in 0..frames {
                for id in 0..PARAM_COUNT {
                    self.current[id] += (self.target[id] - self.current[id]) * self.smooth;
                }
                self.update_coeffs(false);
                let drive = self.current[3];
                let mix = self.current[4];
                let dry_g = 1.0 - mix;
                for (ch, dry, out) in [
                    (0, in_l[frame], &mut out_l[frame]),
                    (1, in_r[frame], &mut out_r[frame]),
                ] {
                    let driven = manifold_node::dsp_math::fast_tanh(dry * drive);
                    let mut wet = 0.0;
                    for (band, gain) in GAINS.into_iter().enumerate() {
                        wet += self.coeffs[band].process(driven, &mut self.states[ch][band]) * gain;
                    }
                    wet = manifold_node::dsp_math::fast_tanh(wet);
                    *out = dry * dry_g + wet * mix;
                }
            }
        }
        for ch in &mut self.states {
            for s in ch {
                s.x1 = manifold_node::dsp_math::flush_denormal(s.x1);
                s.x2 = manifold_node::dsp_math::flush_denormal(s.x2);
                s.y1 = manifold_node::dsp_math::flush_denormal(s.y1);
                s.y2 = manifold_node::dsp_math::flush_denormal(s.y2);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dry_bypass_and_vowel_change_preserve_stereo() {
        let mut node = FormantFilter::new(48_000.0, [0.0, 0.0, 7.0, 1.4, 0.0]);
        let input_l = [0.2; 512];
        let input_r = [-0.15; 512];
        let mut out_l = [0.0; 512];
        let mut out_r = [0.0; 512];
        node.process_planar([&input_l, &input_r], [&mut out_l, &mut out_r]);
        assert_eq!(out_l, input_l);
        assert_eq!(out_r, input_r);
        node.set_parameter(0, 4.0);
        node.set_parameter(4, 1.0);
        node.process_planar([&input_l, &input_r], [&mut out_l, &mut out_r]);
        assert!(out_l[511].is_finite() && out_r[511].is_finite());
        assert_ne!(out_l[511], input_l[511]);
    }
}
