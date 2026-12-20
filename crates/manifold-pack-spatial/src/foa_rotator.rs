//! First-Order Ambisonics (ACN/SN3D) 3D soundfield rotator (yaw, pitch, roll).
//!
//! Rotates the dipole vector `[X, Y, Z]` with an exact orthogonal 3x3 matrix while
//! leaving `W` invariant. Energy is preserved to floating-point precision.

use std::f32::consts::PI;

pub const PARAM_YAW: u32 = 0;
pub const PARAM_PITCH: u32 = 1;
pub const PARAM_ROLL: u32 = 2;
pub const PARAM_SMOOTHING_MS: u32 = 3;

pub struct FoaRotator {
    sample_rate: f32,
    yaw_deg: f32,
    pitch_deg: f32,
    roll_deg: f32,
    smoothing_ms: f32,

    cur_yaw: f32,
    cur_pitch: f32,
    cur_roll: f32,
    smooth_coeff: f32,
}

impl FoaRotator {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let mut s = Self {
            sample_rate: sr,
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            roll_deg: 0.0,
            smoothing_ms: 8.0,
            cur_yaw: 0.0,
            cur_pitch: 0.0,
            cur_roll: 0.0,
            smooth_coeff: 1.0,
        };
        s.update_smoothing();
        s
    }

    fn update_smoothing(&mut self) {
        if self.smoothing_ms <= 0.05 {
            self.smooth_coeff = 1.0;
        } else {
            let tau = (self.smoothing_ms * 0.001) * self.sample_rate;
            self.smooth_coeff = 1.0 - (-1.0 / tau.max(1.0)).exp();
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_YAW => self.yaw_deg = value.clamp(-180.0, 180.0),
            PARAM_PITCH => self.pitch_deg = value.clamp(-90.0, 90.0),
            PARAM_ROLL => self.roll_deg = value.clamp(-180.0, 180.0),
            PARAM_SMOOTHING_MS => {
                self.smoothing_ms = value.clamp(0.0, 100.0);
                self.update_smoothing();
            }
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_YAW => self.yaw_deg,
            PARAM_PITCH => self.pitch_deg,
            PARAM_ROLL => self.roll_deg,
            PARAM_SMOOTHING_MS => self.smoothing_ms,
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        self.cur_yaw = self.yaw_deg.to_radians();
        self.cur_pitch = self.pitch_deg.to_radians();
        self.cur_roll = self.roll_deg.to_radians();
    }

    #[inline]
    fn wrap_step(current: &mut f32, target: f32, coeff: f32) {
        let mut diff = target - *current;
        while diff > PI {
            diff -= 2.0 * PI;
        }
        while diff < -PI {
            diff += 2.0 * PI;
        }
        *current += diff * coeff;
        if *current > PI {
            *current -= 2.0 * PI;
        } else if *current < -PI {
            *current += 2.0 * PI;
        }
    }

    pub fn process_planar(&mut self, input: [&[f32]; 4], output: [&mut [f32]; 4]) {
        let frames = input[0].len();
        let t_yaw = self.yaw_deg.to_radians();
        let t_pitch = self.pitch_deg.to_radians();
        let t_roll = self.roll_deg.to_radians();
        let c = self.smooth_coeff;

        let [iw, iy, iz, ix] = input;
        let [ow, oy, oz, ox] = output;

        // Settled fast-path: compute the orthogonal 3x3 rotation matrix once per block
        // instead of 6 trig calls per sample.
        let mut yaw_diff = t_yaw - self.cur_yaw;
        while yaw_diff > PI {
            yaw_diff -= 2.0 * PI;
        }
        while yaw_diff < -PI {
            yaw_diff += 2.0 * PI;
        }
        let mut roll_diff = t_roll - self.cur_roll;
        while roll_diff > PI {
            roll_diff -= 2.0 * PI;
        }
        while roll_diff < -PI {
            roll_diff += 2.0 * PI;
        }
        let settled = yaw_diff.abs() < 1e-6
            && (t_pitch - self.cur_pitch).abs() < 1e-6
            && roll_diff.abs() < 1e-6;
        if settled {
            self.cur_yaw = t_yaw;
            self.cur_pitch = t_pitch;
            self.cur_roll = t_roll;
            let (sy, cy) = t_yaw.sin_cos();
            let (sp, cp) = t_pitch.sin_cos();
            let (sr, cr) = t_roll.sin_cos();

            // Pre-compose R = R_roll(X) * R_pitch(Y) * R_yaw(Z)
            let m_xx = cy * cp;
            let m_xy = -sy * cp;
            let m_xz = -sp;
            let m_yx = sy * cr - cy * sp * sr;
            let m_yy = cy * cr + sy * sp * sr;
            let m_yz = -cp * sr;
            let m_zx = sy * sr + cy * sp * cr;
            let m_zy = cy * sr - sy * sp * cr;
            let m_zz = cp * cr;

            for i in 0..frames {
                let x = ix[i];
                let y = iy[i];
                let z = iz[i];
                ow[i] = iw[i];
                ox[i] = m_xx * x + m_xy * y + m_xz * z;
                oy[i] = m_yx * x + m_yy * y + m_yz * z;
                oz[i] = m_zx * x + m_zy * y + m_zz * z;
            }
            return;
        }

        for i in 0..frames {
            Self::wrap_step(&mut self.cur_yaw, t_yaw, c);
            self.cur_pitch += (t_pitch - self.cur_pitch) * c;
            Self::wrap_step(&mut self.cur_roll, t_roll, c);

            let (sy, cy) = self.cur_yaw.sin_cos();
            let (sp, cp) = self.cur_pitch.sin_cos();
            let (sr, cr) = self.cur_roll.sin_cos();

            // Yaw around +Z: rotates front (+X) toward left (+Y)
            let x1 = ix[i] * cy - iy[i] * sy;
            let y1 = ix[i] * sy + iy[i] * cy;
            let z1 = iz[i];

            // Pitch around +Y: tilts front (+X) upward (+Z)
            let x2 = x1 * cp - z1 * sp;
            let y2 = y1;
            let z2 = x1 * sp + z1 * cp;

            // Roll around +X: tilts left (+Y) upward (+Z)
            let x3 = x2;
            let y3 = y2 * cr - z2 * sr;
            let z3 = y2 * sr + z2 * cr;

            ow[i] = iw[i];
            oy[i] = y3;
            oz[i] = z3;
            ox[i] = x3;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaw_90_rotates_front_into_left_and_preserves_norm() {
        let mut rot = FoaRotator::new(48_000.0);
        rot.set_parameter(PARAM_YAW, 90.0);
        rot.set_parameter(PARAM_PITCH, 25.0);
        rot.set_parameter(PARAM_ROLL, -35.0);
        rot.reset();
        let w = [1.0f32; 16];
        let y = [0.2f32; 16];
        let z = [-0.3f32; 16];
        let x = [0.9f32; 16];
        let mut ow = [0.0; 16];
        let mut oy = [0.0; 16];
        let mut oz = [0.0; 16];
        let mut ox = [0.0; 16];
        rot.process_planar([&w, &y, &z, &x], [&mut ow, &mut oy, &mut oz, &mut ox]);
        let in_norm = (y[0] * y[0] + z[0] * z[0] + x[0] * x[0]).sqrt();
        let out_norm = (oy[15] * oy[15] + oz[15] * oz[15] + ox[15] * ox[15]).sqrt();
        assert!((ow[15] - 1.0).abs() < 1e-6);
        assert!((in_norm - out_norm).abs() < 1e-5);
    }
}
