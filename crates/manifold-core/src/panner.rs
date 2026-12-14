//! Stereo panner with equal-power or linear law and audio-rate CV modulation.
//! Center pan (`0.0`) passes both channels at unity (`1.0`).

use std::f32::consts::{FRAC_PI_4, SQRT_2};

pub struct Panner {
    pan: f32,
    law: u32,
}

impl Panner {
    pub fn new(pan: f32, law: u32) -> Self {
        Self {
            pan: pan.clamp(-1.0, 1.0),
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

    pub fn reset(&mut self) {}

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
        let base_pan = self.pan;
        let law = self.law;
        if let Some(mod_cv) = cv {
            for frame in 0..frames {
                let (gl, gr) = Self::gains(base_pan + mod_cv[frame], law);
                out_left[frame] = in_left[frame] * gl;
                out_right[frame] = in_right[frame] * gr;
            }
        } else {
            let (gl, gr) = Self::gains(base_pan, law);
            for frame in 0..frames {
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
        p.process_stereo(&input, &input, None, &mut l, &mut r);
        assert!(r[0] > 0.6 && l[0].abs() < 1e-5);
    }
}
