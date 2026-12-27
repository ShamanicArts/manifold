//! Stereo panner with equal-power or linear law and audio-rate CV modulation.
//! Center pan (`0.0`) passes both channels at unity (`1.0`).

use std::f32::consts::{FRAC_PI_4, SQRT_2};

pub struct Panner {
    pan: f32,
    cur_pan: f32,
    smoothing: f32,
    law: u32,
}

impl Panner {
    pub fn new(pan: f32, law: u32) -> Self {
        Self::new_with_sample_rate(pan, law, 48_000.0)
    }

    pub fn new_with_sample_rate(pan: f32, law: u32, sample_rate: f32) -> Self {
        let clamped = pan.clamp(-1.0, 1.0);
        let sr = (sample_rate as f64).max(8_000.0);
        let smoothing = ((1.0 - (-1.0 / (0.005 * sr)).exp()) as f32).clamp(0.0001, 1.0);
        Self {
            pan: clamped,
            cur_pan: clamped,
            smoothing,
            law: law.min(1),
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.pan = value.clamp(-1.0, 1.0),
            1 => self.law = value.round().clamp(0.0, 1.0) as u32,
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.pan),
            1 => Some(self.law as f32),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        self.cur_pan = self.pan;
    }

    #[inline]
    fn gains(pan: f32, law: u32) -> (f32, f32) {
        let p = pan.clamp(-1.0, 1.0);
        if law == 1 {
            ((1.0 - p).min(1.0), (1.0 + p).min(1.0))
        } else {
            let angle = (p + 1.0) * FRAC_PI_4;
            (angle.cos() * SQRT_2, angle.sin() * SQRT_2)
        }
    }

    pub fn process_stereo(
        &mut self,
        in_left: &[f32],
        in_right: &[f32],
        cv: Option<&[f32]>,
        out_left: &mut [f32],
        out_right: &mut [f32],
    ) {
        let frames = in_left.len().min(out_left.len());
        let target_pan = self.pan;
        let law = self.law;
        let steady = (target_pan - self.cur_pan).abs() <= 1e-6;
        if let Some(mod_cv) = cv {
            if steady {
                self.cur_pan = target_pan;
                for frame in 0..frames {
                    let (gl, gr) = Self::gains(target_pan + mod_cv[frame], law);
                    out_left[frame] = in_left[frame] * gl;
                    out_right[frame] = in_right[frame] * gr;
                }
            } else {
                let s = self.smoothing;
                for frame in 0..frames {
                    let next = self.cur_pan + (target_pan - self.cur_pan) * s;
                    self.cur_pan = if next == self.cur_pan {
                        target_pan
                    } else {
                        next
                    };
                    let (gl, gr) = Self::gains(self.cur_pan + mod_cv[frame], law);
                    out_left[frame] = in_left[frame] * gl;
                    out_right[frame] = in_right[frame] * gr;
                }
            }
        } else if steady {
            self.cur_pan = target_pan;
            let (gl, gr) = Self::gains(target_pan, law);
            for frame in 0..frames {
                out_left[frame] = in_left[frame] * gl;
                out_right[frame] = in_right[frame] * gr;
            }
        } else {
            let s = self.smoothing;
            for frame in 0..frames {
                let next = self.cur_pan + (target_pan - self.cur_pan) * s;
                self.cur_pan = if next == self.cur_pan {
                    target_pan
                } else {
                    next
                };
                let (gl, gr) = Self::gains(self.cur_pan, law);
                out_left[frame] = in_left[frame] * gl;
                out_right[frame] = in_right[frame] * gr;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hard_left_and_right_pan_isolate_channels() {
        let mut p = Panner::new(-1.0, 0);
        let input = [0.5_f32; 16];
        let mut l = [0.0; 16];
        let mut r = [0.0; 16];
        p.process_stereo(&input, &input, None, &mut l, &mut r);
        assert!(l[0] > 0.6 && r[0].abs() < 1e-5);
        assert!(p.set_parameter(0, 1.0));
        // Live pan changes glide smoothly without clicking, then reach hard-right isolation.
        let mut prev_l = l[15];
        let mut prev_r = r[15];
        let mut max_step = 0.0_f32;
        for _ in 0..200 {
            p.process_stereo(&input, &input, None, &mut l, &mut r);
            for i in 0..16 {
                max_step = max_step
                    .max((l[i] - prev_l).abs())
                    .max((r[i] - prev_r).abs());
                prev_l = l[i];
                prev_r = r[i];
            }
        }
        assert!(
            max_step < 0.02,
            "pan jump clicked instead of gliding (max_step={max_step:.5})"
        );
        assert!(r[15] > 0.6 && l[15].abs() < 1e-4);
    }
}
