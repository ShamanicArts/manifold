//! Short modulatable stereo fractional delay line for core DSP composition
//! (Karplus-Strong plucks, flangers, choruses, Haas widening).
//! Delay buffers are pre-allocated at construction (`prepare`); `process` never allocates.

pub struct ShortDelay {
    sample_rate: f32,
    max_delay_ms: f32,
    time_ms: f32,
    current_delay_samples: f64,
    delay_smoothing: f64,
    started: bool,
    feedback: f32,
    mix: f32,
    cv_depth_ms: f32,
    left: Vec<f32>,
    right: Vec<f32>,
    write: usize,
}

impl ShortDelay {
    pub fn new(sample_rate: f32, max_delay_ms: f32) -> Self {
        let sr = sample_rate.max(1.0);
        let max_ms = max_delay_ms.clamp(1.0, 2000.0);
        let samples = ((sr * max_ms * 0.001).ceil() as usize + 4).max(8);
        let time_ms = 15.0_f32.min(max_ms);
        let delay_smoothing = (1.0 - (-1.0 / (0.006 * f64::from(sr))).exp()).clamp(0.0001, 1.0);
        Self {
            sample_rate: sr,
            max_delay_ms: max_ms,
            time_ms,
            current_delay_samples: f64::from(time_ms) * f64::from(sr) * 0.001,
            delay_smoothing,
            started: false,
            feedback: 0.0,
            mix: 1.0,
            cv_depth_ms: 0.0,
            left: vec![0.0; samples],
            right: vec![0.0; samples],
            write: 0,
        }
    }

    pub fn max_delay_ms(&self) -> f32 {
        self.max_delay_ms
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => {
                self.time_ms = value.clamp(0.1, 2000.0);
                // Snap configuration changes made before audio starts; live
                // changes while processing glide smoothly.
                if !self.started {
                    self.current_delay_samples =
                        f64::from(self.time_ms) * f64::from(self.sample_rate) * 0.001;
                }
            }
            1 => self.feedback = value.clamp(-0.98, 0.98),
            2 => self.mix = value.clamp(0.0, 1.0),
            3 => self.cv_depth_ms = value.clamp(0.0, 50.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.time_ms),
            1 => Some(self.feedback),
            2 => Some(self.mix),
            3 => Some(self.cv_depth_ms),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        self.left.fill(0.0);
        self.right.fill(0.0);
        self.write = 0;
        self.started = false;
        self.current_delay_samples = f64::from(self.time_ms) * f64::from(self.sample_rate) * 0.001;
    }

    pub fn transfer_processing_state_from(&mut self, previous: &Self) -> bool {
        if self.sample_rate != previous.sample_rate || self.left.len() != previous.left.len() {
            return false;
        }
        self.left.copy_from_slice(&previous.left);
        self.right.copy_from_slice(&previous.right);
        self.write = previous.write;
        if previous.started {
            self.current_delay_samples = previous.current_delay_samples;
            self.started = true;
        }
        true
    }

    #[inline]
    fn read_linear(buf: &[f32], write: usize, delay_samples: f32) -> f32 {
        let len = buf.len();
        let d = delay_samples.clamp(1.0, (len - 2) as f32);
        let d_floor = d.floor();
        let frac = d - d_floor;
        let i0 = (write + len - d_floor as usize) % len;
        let i1 = (i0 + len - 1) % len;
        buf[i0] + (buf[i1] - buf[i0]) * frac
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
        let len = self.left.len();
        let ms_to_samples = f64::from(self.sample_rate) * 0.001;
        let max_ms = f64::from(self.max_delay_ms);
        let fb = self.feedback;
        let mix = self.mix;
        let dry_gain = 1.0 - mix;
        let depth = f64::from(self.cv_depth_ms);
        let target_delay_samples = f64::from(self.time_ms).clamp(0.1, max_ms) * ms_to_samples;
        let smoothing = self.delay_smoothing;
        let mut current_delay_samples = if self.started {
            self.current_delay_samples
        } else {
            target_delay_samples
        };
        self.started = true;

        for frame in 0..frames {
            current_delay_samples += (target_delay_samples - current_delay_samples) * smoothing;
            let mod_samples = cv.map_or(0.0, |c| f64::from(c[frame]) * depth) * ms_to_samples;
            let delay_samples = (current_delay_samples + mod_samples)
                .clamp(0.1 * ms_to_samples, max_ms * ms_to_samples)
                as f32;
            let wet_l = Self::read_linear(&self.left, self.write, delay_samples);
            let wet_r = Self::read_linear(&self.right, self.write, delay_samples);

            let dry_l = in_left[frame];
            let dry_r = in_right[frame];
            let next_l = dry_l + wet_l * fb;
            let next_r = dry_r + wet_r * fb;
            self.left[self.write] = if next_l.is_finite() {
                manifold_node::dsp_math::flush_denormal(next_l)
            } else {
                0.0
            };
            self.right[self.write] = if next_r.is_finite() {
                manifold_node::dsp_math::flush_denormal(next_r)
            } else {
                0.0
            };
            self.write += 1;
            if self.write == len {
                self.write = 0;
            }
            out_left[frame] = dry_l * dry_gain + wet_l * mix;
            out_right[frame] = dry_r * dry_gain + wet_r * mix;
        }
        self.current_delay_samples = current_delay_samples;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_impulse_by_configured_time() {
        let mut delay = ShortDelay::new(1000.0, 100.0);
        assert!(delay.set_parameter(0, 10.0)); // 10 samples at 1 kHz
        let mut input = [0.0_f32; 32];
        input[0] = 1.0;
        let mut out_l = [0.0_f32; 32];
        let mut out_r = [0.0_f32; 32];
        delay.process_stereo(&input, &input, None, &mut out_l, &mut out_r);
        assert!(
            (out_l[10] - 1.0).abs() < 1e-4,
            "expected impulse at 10, got {:?}",
            &out_l[8..13]
        );
    }

    #[test]
    fn live_delay_time_change_glides_without_single_sample_jump() {
        let mut delay = ShortDelay::new(1000.0, 100.0);
        assert!(delay.set_parameter(0, 10.0));
        let silence = [0.0_f32; 64];
        let mut out_l = [0.0_f32; 64];
        let mut out_r = [0.0_f32; 64];
        delay.process_stereo(&silence, &silence, None, &mut out_l, &mut out_r);
        assert_eq!(delay.current_delay_samples, 10.0);

        assert!(delay.set_parameter(0, 30.0));
        let one = [0.0_f32; 1];
        let mut step_l = [0.0_f32; 1];
        let mut step_r = [0.0_f32; 1];
        delay.process_stereo(&one, &one, None, &mut step_l, &mut step_r);
        let first = delay.current_delay_samples;
        assert!(first > 10.0 && first < 25.0, "first step jumped to {first}");
        let mut previous = first;
        let mut max_step = first - 10.0;
        for _ in 0..300 {
            delay.process_stereo(&one, &one, None, &mut step_l, &mut step_r);
            let step = (delay.current_delay_samples - previous).abs();
            max_step = max_step.max(step);
            previous = delay.current_delay_samples;
        }
        assert!(
            max_step < 15.0,
            "live delay time change must glide, not hard jump (max_step={max_step})"
        );
        assert!(
            (previous - 30.0).abs() < 0.01,
            "delay should settle on new time, got {previous}"
        );
    }

    #[test]
    fn long_delay_sweep_converges_without_f32_ulp_stall() {
        for sr in [48_000.0_f32, 96_000.0_f32] {
            let mut delay = ShortDelay::new(sr, 2000.0);
            assert!(delay.set_parameter(0, 10.0));
            let silence = [0.0_f32; 256];
            let mut out_l = [0.0_f32; 256];
            let mut out_r = [0.0_f32; 256];
            delay.process_stereo(&silence, &silence, None, &mut out_l, &mut out_r);

            assert!(delay.set_parameter(0, 2000.0));
            // 0.25s = >40 smoothing time constants -> must settle well within 1e-3 samples.
            let blocks = ((sr * 0.25) / 256.0).ceil() as usize;
            for _ in 0..blocks {
                delay.process_stereo(&silence, &silence, None, &mut out_l, &mut out_r);
            }
            let expected = 2.0 * f64::from(sr);
            let err = (delay.current_delay_samples - expected).abs();
            assert!(
                err < 1e-3,
                "sr={sr}: long delay sweep stalled with error {err} samples"
            );
        }
    }

    #[test]
    fn feedback_silence_tail_flushes_denormals_in_ring() {
        let mut delay = ShortDelay::new(48_000.0, 10.0);
        assert!(delay.set_parameter(0, 1.0));
        assert!(delay.set_parameter(1, 0.5));
        let mut impulse = [0.0_f32; 64];
        impulse[0] = 1e-18;
        let silence = [0.0_f32; 64];
        let mut out_l = [0.0_f32; 64];
        let mut out_r = [0.0_f32; 64];
        delay.process_stereo(&impulse, &impulse, None, &mut out_l, &mut out_r);
        for _ in 0..64 {
            delay.process_stereo(&silence, &silence, None, &mut out_l, &mut out_r);
        }
        assert!(
            delay
                .left
                .iter()
                .chain(delay.right.iter())
                .all(|&s| s == 0.0 || s.abs() >= 1e-20),
            "feedback ring retained subnormal/denormal tail samples"
        );
    }
}
