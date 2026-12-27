//! Stereo audio-rate FM from the historical AudioFm primitive: a modulated,
//! interpolated short delay with all history allocated during preparation.

pub const PARAM_COUNT: usize = 2;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.0, 0.0];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() || id as usize >= PARAM_COUNT {
        return false;
    }
    params[id as usize] = value.clamp(0.0, 1.0);
    true
}

pub struct AudioFm {
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smooth: f32,
    sample_rate: f32,
    history: [Vec<f32>; 2],
    write: usize,
    was_modulated: bool,
    unpatch_fade: u32,
    unpatch_fade_len: u32,
}

impl AudioFm {
    pub fn new(sample_rate: f32, max_frames: usize, params: [f32; PARAM_COUNT]) -> Self {
        let sample_rate = if sample_rate > 1.0 {
            sample_rate
        } else {
            44_100.0
        };
        let size = 2048.max((sample_rate * 0.03).ceil() as usize + max_frames.max(4) + 8);
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        let unpatch_fade_len = ((sample_rate * 0.005).round() as u32).max(16);
        Self {
            target,
            current: target,
            smooth: (1.0 - (-1.0 / (0.01 * sample_rate as f64)).exp() as f32).clamp(0.0001, 1.0),
            sample_rate,
            history: [vec![0.0; size], vec![0.0; size]],
            write: 0,
            was_modulated: false,
            unpatch_fade: 0,
            unpatch_fade_len,
        }
    }

    pub fn reset(&mut self) {
        self.write = 0;
        self.current = self.target;
        self.was_modulated = false;
        self.unpatch_fade = 0;
        for channel in &mut self.history {
            channel.fill(0.0);
        }
    }

    pub fn transfer_processing_state_from(&mut self, previous: &Self) -> bool {
        if self.sample_rate != previous.sample_rate
            || self.history[0].len() != previous.history[0].len()
        {
            return false;
        }
        self.history[0].copy_from_slice(&previous.history[0]);
        self.history[1].copy_from_slice(&previous.history[1]);
        self.write = previous.write;
        self.current = previous.current;
        self.was_modulated = previous.was_modulated;
        self.unpatch_fade = previous.unpatch_fade;
        true
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    fn read(history: &[f32], index: f32) -> f32 {
        let len = history.len();
        let index = index.rem_euclid(len as f32);
        let a = (index.floor() as usize) % len;
        let b = (a + 1) % len;
        let frac = (index - index.floor()).clamp(0.0, 1.0);
        history[a] + (history[b] - history[a]) * frac
    }

    pub fn process_planar(
        &mut self,
        input: [&[f32]; 2],
        modulator: Option<[&[f32]; 2]>,
        output: [&mut [f32]; 2],
    ) {
        let size = self.history[0].len();
        let max_mod = (self.sample_rate * 0.005).clamp(1.0, (size - 8) as f32);
        let center = max_mod + 2.0;
        let [left, right] = output;
        if modulator.is_some() {
            self.was_modulated = true;
            self.unpatch_fade = 0;
        } else if self.was_modulated {
            self.was_modulated = false;
            self.unpatch_fade = self.unpatch_fade_len;
        }
        let inv_fade = 1.0 / self.unpatch_fade_len as f32;
        for frame in 0..left.len() {
            for id in 0..PARAM_COUNT {
                self.current[id] += (self.target[id] - self.current[id]) * self.smooth;
                self.current[id] = manifold_node::dsp_math::flush_denormal(self.current[id]);
            }
            let fade_alpha = if modulator.is_none() && self.unpatch_fade > 0 {
                let alpha = self.unpatch_fade as f32 * inv_fade;
                self.unpatch_fade -= 1;
                alpha
            } else {
                0.0
            };
            for channel in 0..2 {
                let carrier = input[channel][frame];
                // Always record carrier history so patching a modulator later has
                // valid samples available immediately.
                self.history[channel][self.write] = carrier;
                let result = match &modulator {
                    Some(bus) => {
                        let mod_sample = bus[channel][frame].clamp(-1.0, 1.0);
                        let delay = (center + mod_sample * self.current[0] * max_mod)
                            .clamp(1.0, (size - 4) as f32);
                        let delayed = Self::read(&self.history[channel], self.write as f32 - delay);
                        let wet = carrier + (delayed - carrier) * self.current[0];
                        carrier * (1.0 - self.current[1]) + wet * self.current[1]
                    }
                    // Unpatched modulator passes carrier directly with zero phantom
                    // delay once any live detach crossfade finishes.
                    None if fade_alpha > 0.0 => {
                        let delay = center.clamp(1.0, (size - 4) as f32);
                        let delayed = Self::read(&self.history[channel], self.write as f32 - delay);
                        let wet = carrier + (delayed - carrier) * self.current[0];
                        let prev_wet = carrier * (1.0 - self.current[1]) + wet * self.current[1];
                        carrier * (1.0 - fade_alpha) + prev_wet * fade_alpha
                    }
                    None => carrier,
                };
                if channel == 0 {
                    left[frame] = result;
                } else {
                    right[frame] = result;
                }
            }
            self.write = (self.write + 1) % size;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_modulation_changes_delayed_carrier_and_amount_zero_passes_through() {
        let mut node = AudioFm::new(48_000.0, 128, [1.0, 1.0]);
        let input = [0.5; 128];
        let positive = [1.0; 128];
        let negative = [-1.0; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        node.process_planar(
            [&input, &input],
            Some([&positive, &negative]),
            [&mut left, &mut right],
        );
        assert!(left.iter().zip(right).any(|(a, b)| (a - b).abs() > 0.1));
        let mut dry = AudioFm::new(48_000.0, 128, [0.0, 1.0]);
        dry.process_planar([&input, &input], None, [&mut left, &mut right]);
        assert!(left.iter().chain(right.iter()).all(|sample| *sample == 0.5));
    }

    #[test]
    fn unpatched_modulator_passes_carrier_without_phantom_delay() {
        let mut node = AudioFm::new(48_000.0, 128, [1.0, 1.0]);
        let input: Vec<f32> = (0..128).map(|frame| frame as f32 * 0.01 - 0.5).collect();
        let mut left = [0.0_f32; 128];
        let mut right = [0.0_f32; 128];
        node.process_planar([&input, &input], None, [&mut left, &mut right]);
        assert_eq!(left.as_slice(), input.as_slice());
        assert_eq!(right.as_slice(), input.as_slice());
        // History is still recorded for a modulator patched after this block.
        assert_eq!(node.history[0][127], input[127]);
        assert_eq!(node.history[1][127], input[127]);
    }

    #[test]
    fn read_handles_tiny_negative_index_where_f32_rem_euclid_rounds_to_len() {
        let history = vec![1.0_f32; 2048];
        // In IEEE-754 f32, (-1e-6_f32).rem_euclid(2048.0) rounds up to 2048.0 == history.len().
        assert_eq!(AudioFm::read(&history, -1e-6_f32), 1.0);
        assert_eq!(AudioFm::read(&history, -f32::EPSILON), 1.0);
    }

    #[test]
    fn live_transfer_preserves_history_for_attach_and_crossfades_on_detach() {
        let sr = 48_000.0;
        let block = 512;
        let carrier = [0.6_f32; 512];
        let zero_mod = [0.0_f32; 512];
        let mut left = [0.0_f32; 512];
        let mut right = [0.0_f32; 512];

        // Prime unpatched node so carrier history is warm, then transfer to a
        // replacement node that patches a modulator.
        let mut old = AudioFm::new(sr, block, [1.0, 1.0]);
        old.process_planar([&carrier, &carrier], None, [&mut left, &mut right]);
        let mut patched = AudioFm::new(sr, block, [1.0, 1.0]);
        assert!(patched.transfer_processing_state_from(&old));
        patched.process_planar(
            [&carrier, &carrier],
            Some([&zero_mod, &zero_mod]),
            [&mut left, &mut right],
        );
        assert!(
            (left[0] - 0.6).abs() < 1e-5,
            "live modulator attach dropped out on frame 0: {}",
            left[0]
        );

        // Now transfer to an unpatched node with a different carrier level and
        // confirm detach crossfades instead of hard-stepping, then reaches zero delay.
        let mut unpatched = AudioFm::new(sr, block, [1.0, 1.0]);
        assert!(unpatched.transfer_processing_state_from(&patched));
        let step_carrier: Vec<f32> = (0..block).map(|i| -0.6 + i as f32 * 0.001).collect();
        unpatched.process_planar(
            [&step_carrier, &step_carrier],
            None,
            [&mut left, &mut right],
        );
        // Frame 0 starts from the transferred delayed wet value (~0.6), not -0.6.
        assert!(
            (left[0] - 0.6).abs() < 0.02,
            "detach should start from previous wet output, got {}",
            left[0]
        );
        // After the 5ms crossfade (240 samples), output matches carrier with zero delay.
        assert_eq!(left[block - 1], step_carrier[block - 1]);
        assert_eq!(right[block - 1], step_carrier[block - 1]);
    }
}
