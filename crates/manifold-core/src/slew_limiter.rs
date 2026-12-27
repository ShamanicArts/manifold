//! Legacy Max-style asymmetric slide. One independent state per stereo channel.

pub struct SlewLimiter {
    target_up: f32,
    target_down: f32,
    current_up: f32,
    current_down: f32,
    last: [f64; 2],
}

impl SlewLimiter {
    pub fn new(up: f32, down: f32) -> Self {
        let up = up.max(1.0);
        let down = down.max(1.0);
        Self {
            target_up: up,
            target_down: down,
            current_up: up,
            current_down: down,
            last: [0.0; 2],
        }
    }

    pub fn transfer_processing_state_from(&mut self, old: &Self) {
        self.current_up = old.current_up;
        self.current_down = old.current_down;
        self.last = old.last;
    }

    pub fn is_silent(&self) -> bool {
        self.last[0].abs() <= 1e-7 && self.last[1].abs() <= 1e-7
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.target_up),
            1 => Some(self.target_down),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.target_up = value.max(1.0),
            1 => self.target_down = value.max(1.0),
            _ => return false,
        }
        true
    }

    pub fn reset(&mut self) {
        self.current_up = self.target_up;
        self.current_down = self.target_down;
        self.last = [0.0; 2];
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let frames = input[0].len();
        if frames == 0 {
            return;
        }
        let up_step = (self.target_up - self.current_up) / frames as f32;
        let down_step = (self.target_down - self.current_down) / frames as f32;
        for channel in 0..2 {
            let mut last = self.last[channel];
            let mut up = self.current_up;
            let mut down = self.current_down;
            for frame in 0..frames {
                up += up_step;
                down += down_step;
                let source = f64::from(input[channel][frame]);
                let divisor = if source > last {
                    f64::from(up.max(1.0))
                } else {
                    f64::from(down.max(1.0))
                };
                last += (source - last) / divisor;
                output[channel][frame] = last as f32;
            }
            // WebAssembly has no FTZ/DAZ, so flush silent tails to exact zero
            // before f64 state can drift into subnormals.
            if last.abs() < 1.0e-20 {
                last = f64::from(manifold_node::dsp_math::flush_denormal(last as f32));
            }
            self.last[channel] = last;
        }
        self.current_up = manifold_node::dsp_math::flush_denormal(self.target_up);
        self.current_down = manifold_node::dsp_math::flush_denormal(self.target_down);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rise_and_fall_are_independent_and_direct_below_one() {
        let mut slew = SlewLimiter::new(4.0, 2.0);
        let left = [1.0, 1.0, 0.0, 0.0];
        let right = [-1.0, -1.0, 0.0, 0.0];
        let mut out_left = [0.0; 4];
        let mut out_right = [0.0; 4];
        slew.process_planar([&left, &right], [&mut out_left, &mut out_right]);
        assert_eq!(out_left, [0.25, 0.4375, 0.21875, 0.109375]);
        assert_eq!(out_right, [-0.5, -0.75, -0.5625, -0.421875]);
        assert!(slew.set_parameter(0, 0.0));
        assert!(slew.set_parameter(1, 0.0));
        let mut direct_left = [0.0; 4];
        let mut direct_right = [0.0; 4];
        slew.process_planar([&left, &right], [&mut direct_left, &mut direct_right]);
        assert!(direct_left[0] > out_left[0]);
        assert!(!slew.set_parameter(2, 1.0));
        assert!(!slew.set_parameter(0, f32::NAN));
    }

    #[test]
    fn high_divisor_converges_without_f32_ulp_stall() {
        let mut slew = SlewLimiter::new(96_000.0, 96_000.0);
        let input = [1.0_f32; 1024];
        let zero = [0.0_f32; 1024];
        let mut out_l = [0.0_f32; 1024];
        let mut out_r = [0.0_f32; 1024];
        // ~12.5 time constants (~1.2M samples) should converge well past 0.99999
        // instead of stalling at f32 ULP limit (~0.997139).
        for _ in 0..1_200 {
            slew.process_planar([&input, &zero], [&mut out_l, &mut out_r]);
        }
        assert!(
            out_l[1023] > 0.99999,
            "96k slew stalled early at {}",
            out_l[1023]
        );
    }
}
