//! Scalar stereo wave shaper: seven curves, drive/output gain, one-pole
//! pre/post tone filters, bias and wet mix.

pub const PARAM_COUNT: usize = 7;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.0, 12.0, 0.0, 0.0, 0.0, 0.0, 1.0];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let bounded = match id {
        0 => value.round().clamp(0.0, 6.0),
        1 => value.clamp(0.0, 40.0),
        2 => value.clamp(-20.0, 20.0),
        3 | 4 => {
            if value <= 20.0 {
                0.0
            } else {
                value.clamp(20.0, 20_000.0)
            }
        }
        5 => value.clamp(-1.0, 1.0),
        6 => value.clamp(0.0, 1.0),
        _ => return false,
    };
    params[id as usize] = bounded;
    true
}

use manifold_node::dsp_math::{fast_db_to_lin, fast_tanh};

pub struct WaveShaper {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smoothing: f32,
    filter_smoothing: f32,
    pre_state: [f32; 2],
    post_state: [f32; 2],
    pre_coef: f32,
    post_coef: f32,
    cached_drive_db: f32,
    cached_drive_gain: f32,
    cached_out_db: f32,
    cached_out_gain: f32,
}
impl WaveShaper {
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }
    pub fn transfer_processing_state_from(&mut self, previous: &Self) -> bool {
        if self.sample_rate != previous.sample_rate {
            return false;
        }
        self.current = previous.current;
        self.pre_state = previous.pre_state;
        self.post_state = previous.post_state;
        self.pre_coef = previous.pre_coef;
        self.post_coef = previous.post_coef;
        self.cached_drive_db = previous.cached_drive_db;
        self.cached_drive_gain = previous.cached_drive_gain;
        self.cached_out_db = previous.cached_out_db;
        self.cached_out_gain = previous.cached_out_gain;
        true
    }
    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        let drive_gain = 10.0f32.powf(target[1] * 0.05);
        let out_gain = 10.0f32.powf(target[2] * 0.05);
        let mut node = Self {
            sample_rate,
            target,
            current: target,
            smoothing: ((1.0 - (-1.0 / (0.005 * sample_rate as f64)).exp()) as f32)
                .clamp(0.0001, 1.0),
            filter_smoothing: ((1.0 - (-1.0 / (0.05 * sample_rate as f64)).exp()) as f32)
                .clamp(0.0001, 1.0),
            pre_state: [0.0; 2],
            post_state: [0.0; 2],
            pre_coef: 0.0,
            post_coef: 0.0,
            cached_drive_db: target[1],
            cached_drive_gain: drive_gain,
            cached_out_db: target[2],
            cached_out_gain: out_gain,
        };
        node.update_filter_coefficients();
        node
    }
    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }
    pub fn reset(&mut self) {
        self.pre_state = [0.0; 2];
        self.post_state = [0.0; 2];
    }
    fn update_filter_coefficients(&mut self) {
        self.pre_coef = self.filter_coefficient(self.current[3]);
        self.post_coef = self.filter_coefficient(self.current[4]);
    }
    fn filter_coefficient(&self, frequency: f32) -> f32 {
        if frequency <= 20.0 {
            return 0.0;
        }
        let fc = frequency;
        (-2.0 * std::f32::consts::PI * fc / self.sample_rate)
            .exp()
            .clamp(0.0, 0.999)
    }
    #[inline(always)]
    fn filter(input: f32, state: &mut f32, coefficient: f32) -> f32 {
        if coefficient <= 0.0 {
            return input;
        }
        let output = (1.0 - coefficient) * input + coefficient * *state;
        *state = output;
        output
    }
    #[inline(always)]
    fn shape(x: f32, curve: i32) -> f32 {
        match curve {
            1 => {
                if x >= 0.0 {
                    fast_tanh(x * 1.2)
                } else {
                    fast_tanh(x * 0.8) * 0.9
                }
            }
            2 => (2.0 / std::f32::consts::PI) * (x * 1.5).atan(),
            3 => x.clamp(-1.0, 1.0),
            4 => {
                let abs = x.abs();
                if abs <= 1.0 {
                    x
                } else {
                    let folded = (1.0 - (abs - 1.0)).clamp(-1.0, 1.0);
                    if x > 0.0 { folded } else { -folded }
                }
            }
            5 => x / (1.0 + x * x).sqrt(),
            6 => {
                let ax = x.abs();
                if ax <= 0.5 {
                    x
                } else {
                    let sign = if x > 0.0 { 1.0 } else { -1.0 };
                    sign * (0.5 + fast_tanh(ax - 0.5) * 0.5)
                }
            }
            _ => fast_tanh(x),
        }
    }
    #[inline(always)]
    fn refresh_gains(&mut self) {
        if (self.current[1] - self.cached_drive_db).abs() > 1e-5 {
            self.cached_drive_db = self.current[1];
            self.cached_drive_gain = fast_db_to_lin(self.cached_drive_db);
        }
        if (self.current[2] - self.cached_out_db).abs() > 1e-5 {
            self.cached_out_db = self.current[2];
            self.cached_out_gain = fast_db_to_lin(self.cached_out_db);
        }
    }
    pub fn process_sample(&mut self, input: [f32; 2]) -> [f32; 2] {
        for id in [1, 2, 5, 6] {
            self.current[id] += (self.target[id] - self.current[id]) * self.smoothing;
        }
        for id in [3, 4] {
            self.current[id] += (self.target[id] - self.current[id]) * self.filter_smoothing;
        }
        self.current[0] = self.target[0];
        if (self.current[3] - self.target[3]).abs() > 0.1
            || (self.current[4] - self.target[4]).abs() > 0.1
        {
            self.update_filter_coefficients();
        }
        self.refresh_gains();
        let drive_gain = self.cached_drive_gain;
        let out_gain = self.cached_out_gain;
        let bias = self.current[5];
        let wet_mix = self.current[6];
        let curve = self.current[0] as i32;
        [0, 1].map(|channel| {
            let dry = input[channel];
            let mut wet = Self::filter(dry, &mut self.pre_state[channel], self.pre_coef);
            wet += bias;
            wet *= drive_gain;
            wet = Self::shape(wet, curve);
            wet *= out_gain;
            wet = Self::filter(wet, &mut self.post_state[channel], self.post_coef);
            dry * (1.0 - wet_mix) + wet * wet_mix
        })
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        self.current[0] = self.target[0];

        // True zero-cost dry bypass when wet mix has settled at 0.
        if self.target[6] <= 1e-6 && self.current[6] <= 1e-6 {
            self.current[6] = 0.0;
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
            return;
        }

        let smooth_needed = (self.target[1] - self.current[1]).abs() > 1e-5
            || (self.target[2] - self.current[2]).abs() > 1e-5
            || (self.target[5] - self.current[5]).abs() > 1e-6
            || (self.target[6] - self.current[6]).abs() > 1e-6
            || (self.target[3] - self.current[3]).abs() > 0.1
            || (self.target[4] - self.current[4]).abs() > 0.1;

        if !smooth_needed {
            self.refresh_gains();
            let drive_gain = self.cached_drive_gain;
            let out_gain = self.cached_out_gain;
            let bias = self.current[5];
            let wet_mix = self.current[6];
            let dry_mix = 1.0 - wet_mix;
            let curve = self.current[0] as i32;
            let pre_c = self.pre_coef;
            let post_c = self.post_coef;
            let use_filters = pre_c > 0.0 || post_c > 0.0;
            if !use_filters && curve == 0 && bias == 0.0 && wet_mix >= 0.999_99 {
                for i in 0..frames {
                    out_l[i] = fast_tanh(in_l[i] * drive_gain) * out_gain;
                    out_r[i] = fast_tanh(in_r[i] * drive_gain) * out_gain;
                }
            } else {
                for i in 0..frames {
                    let dl = in_l[i];
                    let dr = in_r[i];
                    let wl = Self::filter(dl, &mut self.pre_state[0], pre_c);
                    let wl = Self::shape((wl + bias) * drive_gain, curve) * out_gain;
                    let wl = Self::filter(wl, &mut self.post_state[0], post_c);
                    out_l[i] = dl * dry_mix + wl * wet_mix;

                    let wr = Self::filter(dr, &mut self.pre_state[1], pre_c);
                    let wr = Self::shape((wr + bias) * drive_gain, curve) * out_gain;
                    let wr = Self::filter(wr, &mut self.post_state[1], post_c);
                    out_r[i] = dr * dry_mix + wr * wet_mix;
                }
            }
            return;
        }

        let curve = self.current[0] as i32;
        for i in 0..frames {
            for id in [1, 2, 5, 6] {
                self.current[id] += (self.target[id] - self.current[id]) * self.smoothing;
            }
            let filter_moving = (self.current[3] - self.target[3]).abs() > 0.1
                || (self.current[4] - self.target[4]).abs() > 0.1;
            if filter_moving {
                for id in [3, 4] {
                    self.current[id] +=
                        (self.target[id] - self.current[id]) * self.filter_smoothing;
                }
                self.update_filter_coefficients();
            }
            self.refresh_gains();
            let drive_gain = self.cached_drive_gain;
            let out_gain = self.cached_out_gain;
            let bias = self.current[5];
            let wet_mix = self.current[6];
            let dry_mix = 1.0 - wet_mix;
            let pre_c = self.pre_coef;
            let post_c = self.post_coef;

            let dl = in_l[i];
            let wl = Self::filter(dl, &mut self.pre_state[0], pre_c);
            let wl = Self::shape((wl + bias) * drive_gain, curve) * out_gain;
            let wl = Self::filter(wl, &mut self.post_state[0], post_c);
            out_l[i] = dl * dry_mix + wl * wet_mix;

            let dr = in_r[i];
            let wr = Self::filter(dr, &mut self.pre_state[1], pre_c);
            let wr = Self::shape((wr + bias) * drive_gain, curve) * out_gain;
            let wr = Self::filter(wr, &mut self.post_state[1], post_c);
            out_r[i] = dr * dry_mix + wr * wet_mix;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seven_curves_stay_finite_and_bypass_preserves_stereo() {
        let mut node = WaveShaper::new(48_000.0, DEFAULTS);
        let left = [-2.0, -1.0, 0.0, 1.0, 2.0];
        let right = [0.2, 0.3, 0.4, 0.5, 0.6];
        let mut out_l = [0.0; 5];
        let mut out_r = [0.0; 5];
        for curve in 0..7 {
            node.set_parameter(0, curve as f32);
            node.process_planar([&left, &right], [&mut out_l, &mut out_r]);
            assert!(out_l.iter().chain(out_r.iter()).all(|x| x.is_finite()));
        }
        node.set_parameter(6, 0.0);
        let zero = [0.0; 2048];
        let mut rendered_l = [0.0; 2048];
        let mut rendered_r = [0.0; 2048];
        node.process_planar([&zero, &zero], [&mut rendered_l, &mut rendered_r]);
        assert!(
            rendered_l
                .iter()
                .chain(rendered_r.iter())
                .all(|x| x.is_finite())
        );
        let mut dry_l = [0.0; 5];
        let mut dry_r = [0.0; 5];
        node.process_planar([&left, &right], [&mut dry_l, &mut dry_r]);
        for (actual, expected) in dry_l.iter().zip(left) {
            assert!((actual - expected).abs() < 0.01);
        }
        for (actual, expected) in dry_r.iter().zip(right) {
            assert!((actual - expected).abs() < 0.01);
        }
    }
}
