//! Mid/side encoder and decoder from the legacy MSEncoderNode/MSDecoderNode:
//! `m = (l + r) / √2`, `s = (l − r) / √2 · width` and the inverse.

use std::f32::consts::FRAC_1_SQRT_2;

use crate::tail::block_peak;

pub struct MidSide {
    mode: u32,
    width_target: f32,
    width: f32,
    smooth: f32,
}

impl MidSide {
    pub fn new(sample_rate: f32, mode: u32, width: f32) -> Self {
        let rate = if sample_rate > 1.0 {
            sample_rate
        } else {
            44_100.0
        };
        let width = if width.is_finite() {
            width.clamp(0.0, 2.0)
        } else {
            1.0
        };
        Self {
            mode: mode.min(1),
            width_target: width,
            width,
            smooth: ((1.0 - (-1.0 / (0.01 * rate as f64)).exp()) as f32).clamp(0.0001, 1.0),
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.mode as f32),
            1 => Some(self.width_target),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 if value == 0.0 || value == 1.0 => self.mode = value as u32,
            1 if (0.0..=2.0).contains(&value) => self.width_target = value,
            _ => return false,
        }
        true
    }

    pub fn reset(&mut self) {
        self.width = self.width_target;
    }

    pub fn process_sample(&mut self, input: [f32; 2]) -> [f32; 2] {
        self.width += (self.width_target - self.width) * self.smooth;
        let [a, b] = input;
        if self.mode == 0 {
            [
                (a + b) * FRAC_1_SQRT_2,
                (a - b) * FRAC_1_SQRT_2 * self.width,
            ]
        } else {
            [(a + b) * FRAC_1_SQRT_2, (a - b) * FRAC_1_SQRT_2]
        }
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [left, right] = output;
        let frames = left
            .len()
            .min(right.len())
            .min(input[0].len())
            .min(input[1].len());
        if frames == 0 {
            return;
        }
        if block_peak([&input[0][..frames], &input[1][..frames]]) <= 1e-7 {
            left[..frames].fill(0.0);
            right[..frames].fill(0.0);
            self.width = self.width_target;
            return;
        }
        if (self.width - self.width_target).abs() < 1e-6 {
            self.width = self.width_target;
            let side_scale = if self.mode == 0 {
                FRAC_1_SQRT_2 * self.width
            } else {
                FRAC_1_SQRT_2
            };
            for frame in 0..frames {
                let a = input[0][frame];
                let b = input[1][frame];
                left[frame] = (a + b) * FRAC_1_SQRT_2;
                right[frame] = (a - b) * side_scale;
            }
            return;
        }
        for frame in 0..frames {
            let out = self.process_sample([input[0][frame], input[1][frame]]);
            left[frame] = out[0];
            right[frame] = out[1];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_then_decode_restores_stereo_at_unit_width() {
        let mut encoder = MidSide::new(48_000.0, 0, 1.0);
        let mut decoder = MidSide::new(48_000.0, 1, 1.0);
        let input = [0.6, -0.2];
        let mid_side = encoder.process_sample(input);
        assert!((mid_side[0] - 0.4 * FRAC_1_SQRT_2).abs() < 1e-6);
        assert!((mid_side[1] - 0.8 * FRAC_1_SQRT_2).abs() < 1e-6);
        let restored = decoder.process_sample(mid_side);
        assert!((restored[0] - input[0]).abs() < 1e-6);
        assert!((restored[1] - input[1]).abs() < 1e-6);
    }

    #[test]
    fn zero_width_collapses_side_to_mono() {
        let mut encoder = MidSide::new(48_000.0, 0, 0.0);
        let mut decoder = MidSide::new(48_000.0, 1, 1.0);
        let out = decoder.process_sample(encoder.process_sample([1.0, -1.0]));
        assert!(out[0].abs() < 1e-6 && out[1].abs() < 1e-6);
        let mut mono = encoder.process_sample([1.0, 1.0]);
        mono = decoder.process_sample(mono);
        assert!((mono[0] - 1.0).abs() < 1e-6 && (mono[1] - 1.0).abs() < 1e-6);
    }
}
