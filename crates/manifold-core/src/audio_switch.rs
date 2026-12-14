//! Selects one of two audio inputs with a short equal-gain crossfade so
//! switching never clicks.

pub struct AudioSwitch {
    select: u32,
    mix: f32,
    smooth: f32,
}

impl AudioSwitch {
    pub fn new(sample_rate: f32, select: u32) -> Self {
        let rate = if sample_rate > 1.0 {
            sample_rate
        } else {
            44_100.0
        };
        let select = select.min(1);
        Self {
            select,
            mix: select as f32,
            smooth: ((1.0 - (-1.0 / (0.005 * rate as f64)).exp()) as f32).clamp(0.0001, 1.0),
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        (id == 0).then_some(self.select as f32)
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id != 0 || !(value == 0.0 || value == 1.0) {
            return false;
        }
        self.select = value as u32;
        true
    }

    pub fn reset(&mut self) {
        self.mix = self.select as f32;
    }

    pub fn mix(&self) -> f32 {
        self.mix
    }

    pub fn process_sample(&mut self, a: [f32; 2], b: [f32; 2], select: f32) -> [f32; 2] {
        let chosen = if select.is_finite() && select + self.select as f32 >= 0.5 {
            1.0
        } else {
            0.0
        };
        self.mix += (chosen - self.mix) * self.smooth;
        if (chosen - self.mix).abs() < 1e-4 {
            self.mix = chosen;
        }
        let dry = 1.0 - self.mix;
        [a[0] * dry + b[0] * self.mix, a[1] * dry + b[1] * self.mix]
    }

    pub fn process_planar(
        &mut self,
        a: [&[f32]; 2],
        b: [&[f32]; 2],
        select: &[f32],
        output: [&mut [f32]; 2],
    ) {
        let [left, right] = output;
        for frame in 0..left.len().min(right.len()) {
            let out = self.process_sample(
                [a[0][frame], a[1][frame]],
                [b[0][frame], b[1][frame]],
                select[frame],
            );
            left[frame] = out[0];
            right[frame] = out[1];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_crossfades_between_inputs() {
        let mut switch = AudioSwitch::new(1000.0, 0);
        assert_eq!(
            switch.process_sample([1.0, 1.0], [-1.0, -1.0], 0.0),
            [1.0, 1.0]
        );
        let first = switch.process_sample([1.0, 1.0], [-1.0, -1.0], 1.0);
        assert!(first[0] < 1.0 && first[0] > -1.0, "fade starts: {first:?}");
        for _ in 0..200 {
            switch.process_sample([1.0, 1.0], [-1.0, -1.0], 1.0);
        }
        assert_eq!(
            switch.process_sample([1.0, 1.0], [-1.0, -1.0], 1.0),
            [-1.0, -1.0]
        );
        assert!(switch.set_parameter(0, 1.0));
        assert_eq!(
            switch.process_sample([1.0, 1.0], [-1.0, -1.0], 0.0),
            [-1.0, -1.0]
        );
    }
}
