//! Scalar stereo port of the legacy six/twelve-stage all-pass PhaserNode.

const DEFAULTS: [f32; 5] = [0.4, 0.7, 6.0, 0.2, 90.0];

pub fn defaults() -> [f32; 5] {
    DEFAULTS
}

pub struct Phaser {
    sample_rate: f32,
    target: [f32; 5],
    current: [f32; 4],
    smooth: f32,
    z1: [[f32; 12]; 2],
    feedback_state: [f32; 2],
    phase: f32,
}

impl Phaser {
    pub fn new(sample_rate: f32, params: [f32; 5]) -> Self {
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        let smooth = (1.0 - (-1.0 / (0.01 * sample_rate as f64)).exp()) as f32;
        Self {
            sample_rate,
            target,
            current: [target[0], target[1], target[3], target[4]],
            smooth: smooth.clamp(0.0001, 1.0),
            z1: [[0.0; 12]; 2],
            feedback_state: [0.0; 2],
            phase: 0.0,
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
        self.current = [
            self.target[0],
            self.target[1],
            self.target[3],
            self.target[4],
        ];
        self.z1 = [[0.0; 12]; 2];
        self.feedback_state = [0.0; 2];
        self.phase = 0.0;
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_left, in_right] = input;
        let [out_left, out_right] = output;
        let frames = in_left
            .len()
            .min(in_right.len())
            .min(out_left.len())
            .min(out_right.len());

        // Silent-sleep when input and all-pass states are quiet.
        let states_silent = self.feedback_state.iter().all(|v| v.abs() < 1e-7)
            && self.z1.iter().all(|ch| ch.iter().all(|v| v.abs() < 1e-7));
        if states_silent {
            let mut in_peak = 0.0f32;
            for i in 0..frames {
                let a = in_left[i].abs().max(in_right[i].abs());
                if a > in_peak {
                    in_peak = a;
                }
            }
            if in_peak <= 1e-7 {
                out_left[..frames].fill(0.0);
                out_right[..frames].fill(0.0);
                self.current = [
                    self.target[0],
                    self.target[1],
                    self.target[3],
                    self.target[4],
                ];
                self.phase = manifold_node::dsp_math::wrap_unit_f32(
                    self.phase + (self.current[0] / self.sample_rate) * frames as f32,
                );
                return;
            }
        }

        let stages = if self.target[2] >= 9.0 { 12 } else { 6 };
        let inv_sr = 1.0 / self.sample_rate;
        let pi_inv_sr = std::f32::consts::PI * inv_sr;

        // LFO is <= 10 Hz, so recomputing all-pass coefficients every 8 samples (6 kHz control rate)
        // is audibly identical while cutting trig/tan calls by 8x.
        for start in (0..frames).step_by(8) {
            let end = (start + 8).min(frames);
            let n = (end - start) as f32;
            let step_smooth = (1.0 - (1.0 - self.smooth).powi(end as i32 - start as i32)).min(1.0);
            self.current[0] += (self.target[0] - self.current[0]) * step_smooth;
            self.current[1] += (self.target[1] - self.current[1]) * step_smooth;
            self.current[2] += (self.target[3] - self.current[2]) * step_smooth;
            self.current[3] += (self.target[4] - self.current[3]) * step_smooth;

            let spread_phase = self.current[3] * (1.0 / 360.0);
            let mid_phase = self.phase + self.current[0] * inv_sr * (0.5 * n);
            let mut a_coeff = [0.0f32; 2];
            for (ch, coeff) in a_coeff.iter_mut().enumerate() {
                let p = mid_phase + if ch == 0 { 0.0 } else { spread_phase };
                let lfo = manifold_node::dsp_math::fast_sin_unit(p);
                let freq = (900.0 + lfo * 700.0 * self.current[1]).clamp(80.0, 4000.0);
                let g = manifold_node::dsp_math::fast_tan(pi_inv_sr * freq);
                *coeff = (g - 1.0) / (g + 1.0);
            }
            self.phase =
                manifold_node::dsp_math::wrap_unit_f32(self.phase + self.current[0] * inv_sr * n);

            let fb = self.current[2];
            let a_l = a_coeff[0];
            let a_r = a_coeff[1];
            for frame in start..end {
                let xl = in_left[frame];
                let mut x = xl + self.feedback_state[0] * fb;
                for z1 in self.z1[0].iter_mut().take(stages) {
                    let z = *z1;
                    let y = -a_l * x + z;
                    *z1 = x + a_l * y;
                    x = y;
                }
                self.feedback_state[0] = x;
                out_left[frame] = 0.5 * (xl + x);

                let xr = in_right[frame];
                let mut x = xr + self.feedback_state[1] * fb;
                for z1 in self.z1[1].iter_mut().take(stages) {
                    let z = *z1;
                    let y = -a_r * x + z;
                    *z1 = x + a_r * y;
                    x = y;
                }
                self.feedback_state[1] = x;
                out_right[frame] = 0.5 * (xr + x);
            }
        }
        for ch in 0..2 {
            self.feedback_state[ch] =
                manifold_node::dsp_math::flush_denormal(self.feedback_state[ch]);
            for z1 in &mut self.z1[ch] {
                *z1 = manifold_node::dsp_math::flush_denormal(*z1);
            }
        }
    }
}

pub fn set_value(values: &mut [f32; 5], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let bounded = match id {
        0 => value.clamp(0.1, 10.0),
        1 => value.clamp(0.0, 1.0),
        2 => {
            if value >= 9.0 {
                12.0
            } else {
                6.0
            }
        }
        3 => value.clamp(-0.95, 0.95),
        4 => value.clamp(0.0, 180.0),
        _ => return false,
    };
    values[id as usize] = bounded;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_spread_and_feedback_produce_finite_stereo() {
        let mut phaser = Phaser::new(48_000.0, defaults());
        let mut input_l = [0.0; 512];
        let mut input_r = [0.0; 512];
        input_l[0] = 1.0;
        input_r[0] = -0.5;
        let mut output_l = [0.0; 512];
        let mut output_r = [0.0; 512];
        phaser.process_planar([&input_l, &input_r], [&mut output_l, &mut output_r]);
        assert!(output_l.iter().all(|value| value.is_finite()));
        assert!(output_r.iter().all(|value| value.is_finite()));
        assert_ne!(output_l, output_r);
        assert!(phaser.set_parameter(2, 12.0));
        assert!(phaser.set_parameter(3, -0.75));
        phaser.process_planar([&input_l, &input_r], [&mut output_l, &mut output_r]);
        assert!(output_l.iter().all(|value| value.is_finite()));
        assert!(!phaser.set_parameter(5, 0.0));
    }
}
