//! Main's pitch routing and FM/Sync motion as control-rate nodes. `keytrack`
//! turns a voice frequency into a sample speed ratio, a wave frequency and a
//! semitone offset by Main's three keytrack modes; `pitch-motion` is the
//! original sample_synth.lua control-block motion with its inputs (voice
//! frequency, sample speed, sample playhead, gate) on ports instead of inside
//! one voice kernel.

use crate::pitch_motion::MainDirectionalMotion;
use crate::pitch_routing::route_main_pitch;

pub const KEYTRACK_DEFAULTS: [f32; 3] = [60.0, 0.0, 1.0];

/// Modes follow Main: 0 wave (frequency follows the voice, the sample does
/// not), 1 sample (the sample follows the voice, the wave sits on the root),
/// 2 both.
pub struct Keytrack {
    root_note: f32,
    semitones: f32,
    mode: u32,
}

impl Keytrack {
    pub fn new(params: [f32; 3]) -> Self {
        let mut node = Self {
            root_note: 60.0,
            semitones: 0.0,
            mode: 1,
        };
        for (id, value) in params.into_iter().enumerate() {
            node.set_parameter(id as u32, value);
        }
        node
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.root_note),
            1 => Some(self.semitones),
            2 => Some(self.mode as f32),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.root_note = value.clamp(0.0, 127.0),
            1 => self.semitones = value.clamp(-24.0, 24.0),
            2 => self.mode = value.round().clamp(0.0, 2.0) as u32,
            _ => return false,
        }
        true
    }

    /// `[frequency, ratio, semitones]` for one voice frequency in Hz. An
    /// unplugged input (0 or non-finite) is treated as the root note.
    pub fn outputs(&self, voice_frequency: f32) -> [f32; 3] {
        let root_frequency = 440.0_f32 * 2.0_f32.powf((self.root_note - 69.0) / 12.0);
        let frequency = if voice_frequency.is_finite() && voice_frequency > 0.0 {
            voice_frequency
        } else {
            root_frequency
        };
        let route = route_main_pitch(frequency, self.root_note, self.mode, self.semitones, 0);
        [
            route.wave_frequency,
            route.desired_sample_ratio,
            12.0 * route.desired_sample_ratio.max(1e-6).log2(),
        ]
    }
}

pub const MOTION_DEFAULTS: [f32; 6] = [0.0, 0.5, 0.5, 0.0, 1.0, 1.0];

/// Main's directional motion. Parameter 0 is the mode as authors see it
/// (0 off, 1 FM, 2 sync); the original kernel numbered those 0, 2, 3.
pub struct PitchMotion {
    motion: MainDirectionalMotion,
    mode: u32,
    depth: f32,
    wave_to_sample: f32,
    sample_to_wave: f32,
    retrigger: bool,
    blend_position: f32,
}

impl PitchMotion {
    pub fn new(sample_rate: f32, params: [f32; 6]) -> Self {
        let mut node = Self {
            motion: MainDirectionalMotion::new(sample_rate),
            mode: 0,
            depth: 0.5,
            wave_to_sample: 0.5,
            sample_to_wave: 0.0,
            retrigger: true,
            blend_position: 1.0,
        };
        for (id, value) in params.into_iter().enumerate() {
            node.set_parameter(id as u32, value);
        }
        node
    }

    pub fn reset(&mut self) {
        self.motion.reset();
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.mode as f32),
            1..=5 => self.motion_parameter(id),
            _ => None,
        }
    }

    fn motion_parameter(&self, id: u32) -> Option<f32> {
        // The kernel keeps its values privately; mirror what set_parameter accepted.
        Some(match id {
            1 => self.depth,
            2 => self.wave_to_sample,
            3 => self.sample_to_wave,
            4 => f32::from(self.retrigger),
            5 => self.blend_position,
            _ => return None,
        })
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => {
                self.mode = value.round().clamp(0.0, 2.0) as u32;
                let kernel_mode = [0.0, 2.0, 3.0][self.mode as usize];
                self.motion.set_parameter(0, kernel_mode)
            }
            1 => {
                self.depth = value.clamp(0.0, 1.0);
                self.motion.set_parameter(3, self.depth)
            }
            2 => {
                self.wave_to_sample = value.clamp(0.0, 1.0);
                self.motion.set_parameter(4, self.wave_to_sample)
            }
            3 => {
                self.sample_to_wave = value.clamp(0.0, 1.0);
                self.motion.set_parameter(5, self.sample_to_wave)
            }
            4 => {
                self.retrigger = value >= 0.5;
                self.motion.set_parameter(6, value)
            }
            5 => {
                self.blend_position = value.clamp(-1.0, 1.0);
                self.motion.set_parameter(7, self.blend_position)
            }
            _ => false,
        }
    }

    /// One block: `[frequency, speed, sync, retrigger, play]`. With the mode
    /// off or the gate low the frequency and speed pass through unchanged.
    pub fn tick(
        &mut self,
        frames: usize,
        frequency: f32,
        speed: f32,
        position: f32,
        gate: bool,
    ) -> [f32; 5] {
        let frequency = if frequency.is_finite() && frequency > 0.0 {
            frequency
        } else {
            220.0
        };
        let speed = if speed.is_finite() && speed > 0.0 {
            speed
        } else {
            1.0
        };
        self.motion.set_parameter(1, frequency);
        self.motion.set_parameter(8, if gate { 1.0 } else { 0.0 });
        match self.motion.tick_with_speed(frames, position, speed) {
            Some(update) => [
                update.oscillator_frequency,
                update.sample_speed,
                if update.sync_enabled { 1.0 } else { 0.0 },
                if update.sample_retrigger { 1.0 } else { 0.0 },
                if update.sample_play { 1.0 } else { 0.0 },
            ],
            None => [
                frequency.clamp(20.0, 8000.0),
                speed.clamp(0.05, 8.0),
                0.0,
                0.0,
                0.0,
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keytrack_modes_match_main() {
        // Sample mode: the wave sits on the root, the sample follows the key.
        let sample = Keytrack::new([69.0, 0.0, 1.0]);
        let [frequency, ratio, semitones] = sample.outputs(880.0);
        assert!((frequency - 440.0).abs() < 1e-3);
        assert!((ratio - 2.0).abs() < 1e-6);
        assert!((semitones - 12.0).abs() < 1e-4);
        // Wave mode: the wave follows the key, the sample only takes the offset.
        let wave = Keytrack::new([69.0, 7.0, 0.0]);
        let [frequency, ratio, _] = wave.outputs(880.0);
        assert_eq!(frequency, 880.0);
        assert!((ratio - 2.0f32.powf(7.0 / 12.0)).abs() < 1e-5);
        // Both: wave frequency carries the offset too; unplugged input = root.
        let both = Keytrack::new([69.0, 12.0, 2.0]);
        assert!((both.outputs(440.0)[0] - 880.0).abs() < 1e-3);
        assert!((both.outputs(0.0)[1] - 2.0).abs() < 1e-6);
    }

    #[test]
    fn motion_passes_through_when_off_and_pulses_retriggers_in_sync() {
        let mut node = PitchMotion::new(48_000.0, MOTION_DEFAULTS);
        assert_eq!(
            node.tick(128, 330.0, 1.5, 0.2, true),
            [330.0, 1.5, 0.0, 0.0, 0.0]
        );
        assert!(node.set_parameter(0, 2.0), "sync");
        // 400 Hz at 48 kHz: the phase wraps every 120 frames.
        let mut pulses = 0;
        for _ in 0..10 {
            pulses += node.tick(64, 400.0, 1.0, 0.3, true)[3] as usize;
        }
        assert_eq!(pulses, 5, "ten 64-frame blocks hold five 120-frame wraps");
        assert_eq!(
            node.tick(64, 400.0, 1.0, 0.3, false),
            [400.0, 1.0, 0.0, 0.0, 0.0],
            "gate low"
        );
        assert!(node.set_parameter(0, 1.0), "fm");
        let fm = node.tick(128, 220.0, 1.0, 0.25, true);
        assert!((fm[1] - 1.0).abs() > 1e-4, "speed is modulated: {fm:?}");
        assert_eq!(fm[3], 0.0);
    }
}
