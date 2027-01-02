//! Triggerable percussive Attack/Decay envelope with shaped curve and optional loop.
//! Outputs both VCA-modulated stereo audio and a 0–1 control level.

use manifold_node::dsp_math::flush_denormal;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Idle,
    Attack,
    Decay,
}

pub struct AdEnvelope {
    sample_rate: f32,
    attack_s: f32,
    decay_s: f32,
    curve: f32,
    loop_mode: bool,
    stage: Stage,
    phase: f32,
    level: f32,
    start_level: f32,
    prev_trig: f32,
}

impl AdEnvelope {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate: sample_rate.max(1.0),
            attack_s: 0.005,
            decay_s: 0.25,
            curve: 2.0,
            loop_mode: false,
            stage: Stage::Idle,
            phase: 0.0,
            level: 0.0,
            start_level: 0.0,
            prev_trig: 0.0,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.attack_s = value.clamp(0.0001, 5.0),
            1 => self.decay_s = value.clamp(0.001, 10.0),
            2 => self.curve = value.clamp(0.25, 4.0),
            3 => self.loop_mode = value >= 0.5,
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.attack_s),
            1 => Some(self.decay_s),
            2 => Some(self.curve),
            3 => Some(if self.loop_mode { 1.0 } else { 0.0 }),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        self.stage = Stage::Idle;
        self.phase = 0.0;
        self.level = 0.0;
        self.start_level = 0.0;
        self.prev_trig = 0.0;
    }

    pub fn transfer_processing_state_from(&mut self, previous: &Self) -> bool {
        if self.sample_rate != previous.sample_rate {
            return false;
        }
        self.stage = previous.stage;
        self.phase = previous.phase;
        self.level = previous.level;
        self.start_level = previous.start_level;
        self.prev_trig = previous.prev_trig;
        true
    }

    #[inline]
    pub fn step(&mut self, trig: f32) -> f32 {
        self.step_with_triggers(trig).0
    }

    /// Advance one sample and return `(level, end_of_attack_trig, end_of_cycle_trig)`.
    #[inline]
    pub fn step_with_triggers(&mut self, trig: f32) -> (f32, f32, f32) {
        let mut eoa = 0.0f32;
        let mut eoc = 0.0f32;
        let rising = trig > 0.5 && self.prev_trig <= 0.5;
        self.prev_trig = trig;
        if rising {
            self.stage = Stage::Attack;
            self.phase = 0.0;
            self.start_level = self.level;
        } else if self.loop_mode && self.stage == Stage::Idle {
            self.stage = Stage::Attack;
            self.phase = 0.0;
            self.start_level = 0.0;
        }
        match self.stage {
            Stage::Idle => {
                self.level = 0.0;
            }
            Stage::Attack => {
                let inc = 1.0 / (self.attack_s * self.sample_rate).max(1.0);
                self.phase += inc;
                if self.phase >= 1.0 {
                    self.level = 1.0;
                    self.stage = Stage::Decay;
                    self.phase = 0.0;
                    eoa = 1.0;
                } else {
                    self.level = self.start_level + (1.0 - self.start_level) * self.phase;
                }
            }
            Stage::Decay => {
                let inc = 1.0 / (self.decay_s * self.sample_rate).max(1.0);
                self.phase += inc;
                if self.phase >= 1.0 {
                    self.level = 0.0;
                    self.phase = 0.0;
                    eoc = 1.0;
                    self.stage = if self.loop_mode {
                        self.start_level = 0.0;
                        Stage::Attack
                    } else {
                        Stage::Idle
                    };
                } else {
                    self.level = (1.0 - self.phase).powf(self.curve);
                }
            }
        }
        self.level = flush_denormal(self.level);
        self.start_level = flush_denormal(self.start_level);
        (self.level, eoa, eoc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rising_trigger_attacks_to_peak_then_decays_to_zero() {
        let mut env = AdEnvelope::new(1000.0);
        assert!(env.set_parameter(0, 0.01)); // 10 samples attack
        assert!(env.set_parameter(1, 0.05)); // 50 samples decay
        let mut peak = 0.0_f32;
        for i in 0..80 {
            let v = env.step(if i == 0 { 1.0 } else { 0.0 });
            peak = peak.max(v);
        }
        assert!((peak - 1.0).abs() < 1e-4);
        assert_eq!(env.step(0.0), 0.0);
    }

    #[test]
    fn sub_millisecond_attack_reaches_peak_within_point_two_ms() {
        let mut env = AdEnvelope::new(48_000.0);
        assert!(env.set_parameter(0, 0.0001));
        assert!((env.target_parameter(0).unwrap() - 0.0001).abs() < 1e-7);
        assert!(env.set_parameter(1, 0.05));
        let mut peak_sample = None;
        for i in 0..48 {
            let v = env.step(if i == 0 { 1.0 } else { 0.0 });
            if v >= 0.999 {
                peak_sample = Some(i);
                break;
            }
        }
        let peak_idx = peak_sample.expect("ad-envelope should reach peak");
        assert!(
            peak_idx <= 8,
            "0.1 ms attack at 48 kHz should peak within ~5 samples, peaked at {peak_idx}"
        );
    }
}
