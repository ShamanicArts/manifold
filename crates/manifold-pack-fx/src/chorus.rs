//! Stereo modulated delay port of the legacy ChorusNode scalar path.

pub const PARAM_COUNT: usize = 7;
const DEFAULTS: [f32; PARAM_COUNT] = [0.6, 0.45, 3.0, 0.7, 0.1, 0.0, 0.5];

pub fn defaults() -> [f32; PARAM_COUNT] {
    DEFAULTS
}

pub fn set_value(values: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let bounded = match id {
        0 => value.clamp(0.05, 10.0),
        1 | 3 | 6 => value.clamp(0.0, 1.0),
        2 => value.round().clamp(1.0, 4.0),
        4 => value.clamp(0.0, 0.95),
        5 => value.round().clamp(0.0, 1.0),
        _ => return false,
    };
    values[id as usize] = bounded;
    true
}

pub struct Chorus {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    current: [f32; 5],
    smooth: f32,
    phase: [[f32; 4]; 2],
    delay: [Vec<f32>; 2],
    valid: Vec<u32>,
    generation: u32,
    write_index: usize,
    silent_samples: usize,
}

impl Chorus {
    pub fn new(sample_rate: f32, max_block: usize, params: [f32; PARAM_COUNT]) -> Self {
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        let size =
            ((sample_rate as f64 * 0.08_f32 as f64).ceil() as usize + max_block.max(8)).max(512);
        let smooth = (1.0 - (-1.0 / (0.01 * sample_rate as f64)).exp()) as f32;
        let mut phase = [[0.0; 4]; 2];
        for (channel, voices) in phase.iter_mut().enumerate() {
            let channel_offset = if channel == 0 { 0.0 } else { 0.25 };
            for (voice, voice_phase) in voices.iter_mut().enumerate() {
                *voice_phase = (voice as f32 * 0.23 + channel_offset) % 1.0;
            }
        }
        Self {
            sample_rate,
            target,
            current: [target[0], target[1], target[3], target[4], target[6]],
            smooth: smooth.clamp(0.0001, 1.0),
            phase,
            delay: [vec![0.0; size], vec![0.0; size]],
            valid: vec![0; size],
            generation: 1,
            write_index: 0,
            silent_samples: size,
        }
    }

    /// Restart a selected slot using its prepared delay storage.
    pub fn reconfigure(&mut self, params: [f32; PARAM_COUNT]) {
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        self.target = target;
        self.current = [target[0], target[1], target[3], target[4], target[6]];
        for (channel, voices) in self.phase.iter_mut().enumerate() {
            let channel_offset = if channel == 0 { 0.0 } else { 0.25 };
            for (voice, voice_phase) in voices.iter_mut().enumerate() {
                *voice_phase = (voice as f32 * 0.23 + channel_offset) % 1.0;
            }
        }
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            self.valid.fill(0);
            self.generation = 1;
        }
        self.write_index = 0;
        self.silent_samples = self.delay[0].len();
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn reset(&mut self) {
        self.reconfigure(self.target);
    }

    #[inline(always)]
    fn read_delay(&self, channel: usize, delay_samples: f32) -> f32 {
        let size = self.delay[0].len();
        let size_f = size as f32;
        let mut position = self.write_index as f32 - delay_samples;
        if position < 0.0 {
            position += size_f;
        } else if position >= size_f {
            position -= size_f;
        }
        let first = (position as usize).min(size - 1);
        let next = if first + 1 < size { first + 1 } else { 0 };
        let fraction = position - first as f32;
        let generation = self.generation;
        let a = if self.valid[first] == generation {
            self.delay[channel][first]
        } else {
            0.0
        };
        let b = if self.valid[next] == generation {
            self.delay[channel][next]
        } else {
            0.0
        };
        a + (b - a) * fraction
    }

    #[allow(clippy::needless_range_loop)] // `channel` addresses parallel per-channel DSP state
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_left, in_right] = input;
        let [out_left, out_right] = output;
        let frames = in_left
            .len()
            .min(in_right.len())
            .min(out_left.len())
            .min(out_right.len());
        let delay_len = self.delay[0].len();

        // Fast dry bypass when wet mix has settled at 0 and feedback is 0.
        if self.target[6] <= 1e-5 && self.current[4] <= 1e-5 {
            out_left[..frames].copy_from_slice(&in_left[..frames]);
            out_right[..frames].copy_from_slice(&in_right[..frames]);
            self.current = [
                self.target[0],
                self.target[1],
                self.target[3],
                self.target[4],
                self.target[6],
            ];
            let inc = self.current[0] / self.sample_rate * frames as f32;
            for ch in &mut self.phase {
                for p in ch {
                    *p = manifold_node::dsp_math::wrap_unit_f32(*p + inc);
                }
            }
            self.generation = self.generation.wrapping_add(1);
            if self.generation == 0 {
                self.valid.fill(0);
                self.generation = 1;
            }
            self.silent_samples = delay_len;
            return;
        }

        // Silent-sleep when input is quiet and delay history has drained.
        let mut in_peak = 0.0f32;
        for i in 0..frames {
            let a = in_left[i].abs().max(in_right[i].abs());
            if a > in_peak {
                in_peak = a;
            }
        }
        if in_peak <= 1e-7 && self.silent_samples >= delay_len && self.target[4] < 0.9 {
            out_left[..frames].fill(0.0);
            out_right[..frames].fill(0.0);
            self.current = [
                self.target[0],
                self.target[1],
                self.target[3],
                self.target[4],
                self.target[6],
            ];
            let inc = self.current[0] / self.sample_rate * frames as f32;
            for ch in &mut self.phase {
                for p in ch {
                    *p = manifold_node::dsp_math::wrap_unit_f32(*p + inc);
                }
            }
            return;
        }

        let voices = (self.target[2] as usize).max(1);
        let inv_voices = 1.0 / voices as f32;
        let inv_sr = 1.0 / self.sample_rate;
        let sr_ms = 0.001 * self.sample_rate;
        let max_delay = (delay_len - 2) as f32;
        let triangle = self.target[5] >= 0.5;
        let targets = [
            self.target[0],
            self.target[1],
            self.target[3],
            self.target[4],
            self.target[6],
        ];
        let smooth_needed = (0..5).any(|i| (targets[i] - self.current[i]).abs() > 1e-6);

        let mut out_peak = 0.0f32;
        for frame in 0..frames {
            if smooth_needed {
                for i in 0..5 {
                    self.current[i] += (targets[i] - self.current[i]) * self.smooth;
                }
                self.current[1] = self.current[1].clamp(0.0, 1.0);
                self.current[2] = self.current[2].clamp(0.0, 1.0);
                self.current[4] = self.current[4].clamp(0.0, 1.0);
            }
            let phase_increment = self.current[0] * inv_sr;
            let depth_ms = self.current[1] * 20.0;
            let right_spread = 0.25 * self.current[2];
            let feedback = self.current[3];
            let mix = self.current[4];
            let dry = 1.0 - mix;
            let input_frame = [in_left[frame], in_right[frame]];
            let mut wet = [0.0; 2];
            for voice in 0..voices {
                let offset = (voice as f32 - (voices - 1) as f32 * 0.5) * 0.12;
                for channel in 0..2 {
                    let mut p = self.phase[channel][voice] + phase_increment;
                    if p >= 1.0 {
                        p -= 1.0;
                    }
                    self.phase[channel][voice] = p;
                    let phase = p + offset + if channel == 0 { 0.0 } else { right_spread };
                    let wrapped = manifold_node::dsp_math::wrap_unit_f32(phase);
                    let lfo = if triangle {
                        4.0 * (wrapped - 0.5).abs() - 1.0
                    } else {
                        manifold_node::dsp_math::fast_sin_unit(wrapped)
                    };
                    let delay_ms = 12.0 + depth_ms * (0.5 + 0.5 * lfo);
                    let delay_samples = (delay_ms * sr_ms).clamp(1.0, max_delay);
                    wet[channel] += self.read_delay(channel, delay_samples);
                }
            }
            wet[0] *= inv_voices;
            wet[1] *= inv_voices;
            let ol = input_frame[0] * dry + wet[0] * mix;
            let or = input_frame[1] * dry + wet[1] * mix;
            out_left[frame] = ol;
            out_right[frame] = or;
            out_peak = out_peak.max(ol.abs().max(or.abs()));
            self.delay[0][self.write_index] = input_frame[0] + wet[0] * feedback;
            self.delay[1][self.write_index] = input_frame[1] + wet[1] * feedback;
            self.valid[self.write_index] = self.generation;
            self.write_index += 1;
            if self.write_index >= delay_len {
                self.write_index = 0;
            }
        }
        if in_peak > 1e-7 || out_peak > 1e-7 {
            self.silent_samples = 0;
        } else {
            self.silent_samples = self.silent_samples.saturating_add(frames).min(delay_len);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_clears_delay_at_current_settings_without_reallocating() {
        let mut chorus = Chorus::new(48_000.0, 128, defaults());
        let storage = chorus.delay[0].as_ptr();
        assert!(chorus.set_parameter(1, 0.8));
        let impulse = [1.0; 1024];
        chorus.process_planar([&impulse, &impulse], [&mut [0.0; 1024], &mut [0.0; 1024]]);
        chorus.reset();
        assert_eq!(chorus.delay[0].as_ptr(), storage);
        let silence = [0.0; 1024];
        let mut left = [0.0; 1024];
        let mut right = [0.0; 1024];
        chorus.process_planar([&silence, &silence], [&mut left, &mut right]);
        assert_eq!(left, silence);
        assert_eq!(right, silence);
        assert_eq!(chorus.target[1], 0.8);
    }
    #[test]
    fn delayed_voices_survive_block_boundary_and_stay_finite() {
        let mut chorus = Chorus::new(48_000.0, 128, defaults());
        let mut left = [0.0; 1024];
        let right = [0.0; 1024];
        left[0] = 1.0;
        let mut output_l = [0.0; 1024];
        let mut output_r = [0.0; 1024];
        chorus.process_planar([&left, &right], [&mut output_l, &mut output_r]);
        assert!(output_l.iter().skip(500).any(|sample| sample.abs() > 0.0));
        assert!(output_l.iter().all(|sample| sample.is_finite()));
        assert!(chorus.set_parameter(2, 4.0));
        assert!(chorus.set_parameter(5, 1.0));
        assert!(!chorus.set_parameter(7, 0.0));
    }

    #[test]
    fn reconfigure_discards_old_delay_without_reallocating() {
        let mut reused = Chorus::new(48_000.0, 128, defaults());
        let original_capacity = reused.delay[0].capacity();
        let mut impulse = [0.0; 1024];
        impulse[0] = 1.0;
        let silence = [0.0; 1024];
        let mut discarded_l = [0.0; 1024];
        let mut discarded_r = [0.0; 1024];
        reused.process_planar([&impulse, &silence], [&mut discarded_l, &mut discarded_r]);
        let settings = [1.2, 0.8, 4.0, 0.5, 0.2, 1.0, 1.0];
        reused.reconfigure(settings);
        let mut fresh = Chorus::new(48_000.0, 128, settings);
        let mut reused_l = [0.0; 1024];
        let mut reused_r = [0.0; 1024];
        let mut fresh_l = [0.0; 1024];
        let mut fresh_r = [0.0; 1024];
        reused.process_planar([&silence, &silence], [&mut reused_l, &mut reused_r]);
        fresh.process_planar([&silence, &silence], [&mut fresh_l, &mut fresh_r]);
        assert_eq!(reused_l, fresh_l);
        assert_eq!(reused_r, fresh_r);
        assert_eq!(reused.delay[0].capacity(), original_capacity);
    }
}
