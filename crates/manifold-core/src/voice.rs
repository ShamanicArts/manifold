//! A compact polyphonic voice baseline with explicit event and envelope state.

use crate::events::EventKind;
use manifold_node::dsp_math::flush_denormal;
use std::f64::consts::TAU;

const MAX_VOICES: usize = 16;

/// Second-order polynomial band-limited step (PolyBLEP) residual for
/// anti-aliased sawtooth, square, and pulse transitions.
#[inline]
pub(crate) fn poly_blep(t: f64, dt: f64) -> f64 {
    if dt <= 0.0 || dt >= 0.5 {
        return 0.0;
    }
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

#[inline]
fn render_wave(waveform: u32, phase_rad: f64, p: f64, dt_norm: f64) -> f32 {
    match waveform {
        1 => ((p * 2.0 - 1.0) - poly_blep(p, dt_norm)) as f32,
        2 => {
            let base = if p < 0.5 { 1.0 } else { -1.0 };
            let half = if p + 0.5 >= 1.0 { p - 0.5 } else { p + 0.5 };
            (base + poly_blep(p, dt_norm) - poly_blep(half, dt_norm)) as f32
        }
        3 => (4.0 * (p - 0.5).abs() - 1.0) as f32,
        _ => phase_rad.sin() as f32,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Off,
    Attack,
    Decay,
    Sustain,
    Release,
}

#[derive(Clone, Copy)]
struct Voice {
    channel: u8,
    note: u8,
    note_id: Option<i32>,
    velocity: f32,
    phase: f64,
    frequency: f64,
    note_tuning_semitones: f64,
    note_gain: f32,
    note_pressure: f32,
    note_brightness: f32,
    level: f32,
    release_level: f32,
    stage_time: f32,
    stage: Stage,
    serial: u64,
    last_raw: f32,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            channel: 0,
            note: 0,
            note_id: None,
            velocity: 0.0,
            phase: 0.0,
            frequency: 0.0,
            note_tuning_semitones: 0.0,
            note_gain: 1.0,
            note_pressure: 0.0,
            note_brightness: 0.0,
            level: 0.0,
            release_level: 0.0,
            stage_time: 0.0,
            stage: Stage::Off,
            serial: 0,
            last_raw: 0.0,
        }
    }
}

pub struct VoiceSynth {
    sample_rate: f32,
    voices: [Voice; MAX_VOICES],
    bend_ratio: [f64; 16],
    serial: u64,
    waveform: u32,
    attack: f32,
    decay: f32,
    sustain: f32,
    release: f32,
    level: f32,
    declick_level: f32,
    declick_coeff: f32,
}

impl VoiceSynth {
    pub fn new(sample_rate: f32) -> Self {
        let sr = if sample_rate.is_finite() && sample_rate > 1.0 {
            sample_rate
        } else {
            48_000.0
        };
        Self {
            sample_rate: sr,
            voices: [Voice::default(); MAX_VOICES],
            bend_ratio: [1.0; 16],
            serial: 0,
            waveform: 0,
            attack: 0.010,
            decay: 0.120,
            sustain: 0.65,
            release: 0.180,
            level: 0.25,
            declick_level: 0.0,
            declick_coeff: (-1.0_f64 / (0.005 * f64::from(sr))).exp() as f32,
        }
    }

    /// Clear sounding and releasing voices immediately, retaining sound controls.
    /// This is safe to call from a prepared host's audio reset callback.
    pub fn reset(&mut self) {
        self.voices.fill(Voice::default());
        self.bend_ratio.fill(1.0);
        self.serial = 0;
        self.declick_level = 0.0;
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.waveform = value.round().clamp(0.0, 3.0) as u32,
            1 => self.attack = value.clamp(0.001, 10.0),
            2 => self.decay = value.clamp(0.001, 10.0),
            3 => self.sustain = value.clamp(0.0, 1.0),
            4 => self.release = value.clamp(0.001, 10.0),
            5 => self.level = value.clamp(0.0, 1.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.waveform as f32),
            1 => Some(self.attack),
            2 => Some(self.decay),
            3 => Some(self.sustain),
            4 => Some(self.release),
            5 => Some(self.level),
            _ => None,
        }
    }

    /// Voices and wheel state move together; authored sound controls stay in
    /// the candidate. All sounding state has fixed capacity.
    pub fn transfer_processing_state_from(&mut self, previous: &Self) -> bool {
        if self.sample_rate != previous.sample_rate {
            return false;
        }
        self.voices = previous.voices;
        self.bend_ratio = previous.bend_ratio;
        self.serial = previous.serial;
        self.declick_level = previous.declick_level;
        true
    }

    fn attack(&mut self, channel: u8, note: u8, note_id: Option<i32>, velocity: f32) {
        let slot = self
            .voices
            .iter()
            .position(|voice| {
                voice.stage != Stage::Off
                    && voice.channel == channel
                    && voice.note_id == note_id
                    && (note_id.is_some() || voice.note == note)
            })
            .or_else(|| {
                self.voices
                    .iter()
                    .position(|voice| voice.stage == Stage::Off)
            })
            .or_else(|| {
                // Prefer stealing the oldest releasing voice before cutting a held note.
                self.voices
                    .iter()
                    .enumerate()
                    .filter(|(_, voice)| voice.stage == Stage::Release)
                    .min_by_key(|(_, voice)| voice.serial)
                    .map(|(idx, _)| idx)
            })
            .unwrap_or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, voice)| voice.serial)
                    .map(|(idx, _)| idx)
                    .unwrap_or(0)
            });
        let prev = self.voices[slot];
        if prev.stage != Stage::Off {
            let prev_contrib = prev.last_raw * self.level;
            self.declick_level = (self.declick_level + prev_contrib).clamp(-2.0, 2.0);
        }
        self.serial = self.serial.wrapping_add(1);
        self.voices[slot] = Voice {
            channel,
            note,
            velocity,
            note_id,
            phase: 0.0,
            frequency: 440.0 * 2.0f64.powf((note as f64 - 69.0) / 12.0),
            stage: Stage::Attack,
            serial: self.serial,
            ..Voice::default()
        };
    }

    pub fn event(&mut self, event: EventKind) {
        if !event.is_valid() {
            return;
        }
        match event {
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } if velocity != 0 => {
                self.attack(channel, note, None, f32::from(velocity) / 127.0);
            }
            EventKind::NoteOnId {
                channel,
                note,
                note_id,
                velocity,
            } => {
                self.attack(channel, note, (note_id >= 0).then_some(note_id), velocity);
            }
            EventKind::NoteOn { channel, note, .. }
            | EventKind::NoteOff { channel, note }
            | EventKind::NoteOffId { channel, note, .. } => {
                for voice in &mut self.voices {
                    if let EventKind::NoteOffId { note_id, .. } = event
                        && note_id >= 0
                        && voice.note_id != Some(note_id)
                    {
                        continue;
                    }
                    if !matches!(voice.stage, Stage::Off | Stage::Release)
                        && (channel == 255 || voice.channel == channel)
                        && (note == 255 || voice.note == note)
                    {
                        voice.release_level = voice.level;
                        voice.stage = Stage::Release;
                        voice.stage_time = 0.0;
                    }
                }
            }
            EventKind::Panic => self.reset(),
            EventKind::AllNotesOff => {
                for voice in &mut self.voices {
                    if voice.stage != Stage::Off {
                        voice.release_level = voice.level;
                        voice.stage = Stage::Release;
                        voice.stage_time = 0.0;
                    }
                }
            }
            EventKind::PitchBend { channel, value } => {
                if channel < 16 && value < 16384 {
                    self.bend_ratio[channel as usize] =
                        2.0f64.powf((value as f64 - 8192.0) / 8192.0);
                }
            }
            EventKind::PolyPressure {
                channel,
                note,
                pressure,
            } => {
                let p = f32::from(pressure.min(127)) / 127.0;
                for voice in &mut self.voices {
                    if voice.stage != Stage::Off && voice.channel == channel && voice.note == note {
                        voice.note_pressure = p;
                    }
                }
            }
            EventKind::NoteExpressionId {
                channel,
                note,
                expression_id,
                value,
                ..
            }
            | EventKind::NoteExpression {
                channel,
                note,
                expression_id,
                value,
            } => {
                for voice in &mut self.voices {
                    if let EventKind::NoteExpressionId { note_id, .. } = event
                        && (voice.stage == Stage::Release || voice.note_id != Some(note_id))
                    {
                        continue;
                    }
                    if voice.stage == Stage::Off {
                        continue;
                    }
                    if (channel != 255 && voice.channel != channel)
                        || (note != 255 && voice.note != note)
                    {
                        continue;
                    }
                    match expression_id {
                        manifold_node::events::note_expression::VOLUME => {
                            voice.note_gain = (value as f32).clamp(0.0, 4.0);
                        }
                        manifold_node::events::note_expression::TUNING => {
                            voice.note_tuning_semitones = value.clamp(-120.0, 120.0);
                        }
                        manifold_node::events::note_expression::BRIGHTNESS => {
                            voice.note_brightness = (value as f32).clamp(0.0, 1.0);
                        }
                        manifold_node::events::note_expression::PRESSURE => {
                            voice.note_pressure = (value as f32).clamp(0.0, 1.0);
                        }
                        _ => {}
                    }
                }
            }
            EventKind::ControlChange { .. }
            | EventKind::ChannelPressure { .. }
            | EventKind::Control { .. }
            | _ => {}
        }
    }

    pub fn active_voices(&self) -> usize {
        self.voices
            .iter()
            .filter(|voice| voice.stage != Stage::Off)
            .count()
    }

    pub fn process_sample(&mut self) -> f32 {
        let mut sum = 0.0f32;
        let mut count = 0usize;
        for voice in &mut self.voices {
            if voice.stage == Stage::Off {
                continue;
            }
            let dt = 1.0 / self.sample_rate;
            match voice.stage {
                Stage::Off => {}
                Stage::Attack => {
                    voice.level = (voice.stage_time / self.attack).min(1.0);
                    if voice.stage_time >= self.attack {
                        voice.level = 1.0;
                        voice.stage = Stage::Decay;
                        voice.stage_time = 0.0;
                    }
                }
                Stage::Decay => {
                    voice.level =
                        1.0 - (1.0 - self.sustain) * (voice.stage_time / self.decay).min(1.0);
                    if voice.stage_time >= self.decay {
                        voice.level = self.sustain;
                        voice.stage = Stage::Sustain;
                        voice.stage_time = 0.0;
                    }
                }
                Stage::Sustain => voice.level = self.sustain,
                Stage::Release => {
                    voice.level =
                        voice.release_level * (1.0 - voice.stage_time / self.release).max(0.0);
                    if voice.stage_time >= self.release {
                        voice.level = 0.0;
                        voice.stage = Stage::Off;
                    }
                }
            }
            if voice.stage == Stage::Off {
                continue;
            }
            let phase = voice.phase / TAU;
            let tuning_ratio = if voice.note_tuning_semitones != 0.0 {
                2.0f64.powf(voice.note_tuning_semitones / 12.0)
            } else {
                1.0
            };
            let phase_inc_norm = voice.frequency
                * tuning_ratio
                * self
                    .bend_ratio
                    .get(voice.channel as usize)
                    .copied()
                    .unwrap_or(1.0)
                / self.sample_rate as f64;
            let mut wave = render_wave(self.waveform, voice.phase, phase, phase_inc_norm);
            if voice.note_brightness > 0.0 {
                let b = voice.note_brightness;
                let shaped = (wave * (1.0 + 2.5 * b)).tanh();
                wave = wave + (shaped - wave) * b;
            }
            let pressure_gain = 1.0 + 0.35 * voice.note_pressure;
            let raw = wave * voice.velocity * voice.level * voice.note_gain * pressure_gain;
            voice.level = flush_denormal(voice.level);
            voice.release_level = flush_denormal(voice.release_level);
            voice.last_raw = flush_denormal(raw);
            sum += raw;
            count += 1;
            voice.phase += TAU * phase_inc_norm;
            if voice.phase >= TAU {
                voice.phase -= TAU;
            }
            voice.stage_time += dt;
        }
        let declick = self.declick_level;
        if declick.abs() > 1e-6 {
            self.declick_level = flush_denormal(self.declick_level * self.declick_coeff);
        } else {
            self.declick_level = 0.0;
        }
        if count > 0 {
            sum * self.level + declick
        } else {
            declick
        }
    }

    /// Batched 4-wide SOA block renderer with zero-cost idle-voice skipping.
    /// Produces stereo output scaled by `FRAC_1_SQRT_2` (matching the graph
    /// stereo bus convention) while keeping all 16 voice slots in L1-hot arrays.
    pub fn process_block(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        if frames == 0 {
            return;
        }
        let mut active_indices = [0usize; MAX_VOICES];
        let mut active_len = 0usize;
        for (i, voice) in self.voices.iter().enumerate() {
            if voice.stage != Stage::Off {
                active_indices[active_len] = i;
                active_len += 1;
            }
        }
        if active_len == 0 {
            if self.declick_level.abs() <= 1e-6 {
                self.declick_level = 0.0;
                left[..frames].fill(0.0);
                right[..frames].fill(0.0);
                return;
            }
            let coeff = self.declick_coeff;
            let mut dc = self.declick_level;
            for frame in 0..frames {
                let s = dc * std::f32::consts::FRAC_1_SQRT_2;
                left[frame] = s;
                right[frame] = s;
                dc *= coeff;
            }
            self.declick_level = if dc.abs() > 1e-6 {
                flush_denormal(dc)
            } else {
                0.0
            };
            return;
        }

        // Fast batched path when all active voices stay in Sustain for the whole block
        // or step envelope+oscillator in 4-wide SOA chunks.
        let dt = 1.0 / self.sample_rate;
        let inv_sr = 1.0 / self.sample_rate as f64;
        let inv_tau = 1.0 / TAU;
        let waveform = self.waveform;
        let attack = self.attack;
        let decay = self.decay;
        let sustain = self.sustain;
        let release = self.release;
        let master = self.level * std::f32::consts::FRAC_1_SQRT_2;

        // Precompute per-voice phase increments once per block (bend is block-constant
        // between sample-accurate event splits in ExecutionPlan).
        let mut inc = [0.0f64; MAX_VOICES];
        for &idx in &active_indices[..active_len] {
            let v = &self.voices[idx];
            let bend = self
                .bend_ratio
                .get(v.channel as usize)
                .copied()
                .unwrap_or(1.0);
            let tuning_ratio = if v.note_tuning_semitones != 0.0 {
                2.0f64.powf(v.note_tuning_semitones / 12.0)
            } else {
                1.0
            };
            inc[idx] = TAU * v.frequency * tuning_ratio * bend * inv_sr;
        }

        // Fast SIMD-friendly 4-wide lane pass when every active voice is steady in Sustain
        // and no voice has brightness wave-shaping active.
        let all_sustain = active_indices[..active_len].iter().all(|&idx| {
            self.voices[idx].stage == Stage::Sustain && self.voices[idx].note_brightness == 0.0
        });
        if all_sustain {
            let norm = master;
            left[..frames].fill(0.0);
            let mut cursor = 0usize;
            while cursor < active_len {
                let chunk_len = (active_len - cursor).min(4);
                let mut phase = [0.0f64; 4];
                let mut step = [0.0f64; 4];
                let mut gain = [0.0f32; 4];
                for lane in 0..chunk_len {
                    let idx = active_indices[cursor + lane];
                    let v = &self.voices[idx];
                    phase[lane] = v.phase;
                    step[lane] = inc[idx];
                    let pressure_gain = 1.0 + 0.35 * v.note_pressure;
                    gain[lane] = v.velocity * sustain * v.note_gain * pressure_gain * norm;
                }
                let mut last_wave = [0.0f32; 4];
                for sample in &mut left[..frames] {
                    let mut lane_sum = 0.0f32;
                    for lane in 0..4 {
                        let p = phase[lane] * inv_tau;
                        let wave = render_wave(waveform, phase[lane], p, step[lane] * inv_tau);
                        last_wave[lane] = wave;
                        lane_sum += wave * gain[lane];
                        let mut next = phase[lane] + step[lane];
                        if next >= TAU {
                            next -= TAU;
                        }
                        phase[lane] = next;
                    }
                    *sample += lane_sum;
                }
                for lane in 0..chunk_len {
                    let idx = active_indices[cursor + lane];
                    let v = &mut self.voices[idx];
                    v.phase = phase[lane];
                    v.level = flush_denormal(sustain);
                    v.release_level = flush_denormal(v.release_level);
                    v.stage_time += dt * frames as f32;
                    let pressure_gain = 1.0 + 0.35 * v.note_pressure;
                    v.last_raw = flush_denormal(
                        last_wave[lane] * v.velocity * sustain * v.note_gain * pressure_gain,
                    );
                }
                cursor += chunk_len;
            }
            if self.declick_level.abs() > 1e-6 {
                let coeff = self.declick_coeff;
                let mut dc = self.declick_level;
                for sample in &mut left[..frames] {
                    *sample += dc * std::f32::consts::FRAC_1_SQRT_2;
                    dc *= coeff;
                }
                self.declick_level = if dc.abs() > 1e-6 {
                    flush_denormal(dc)
                } else {
                    0.0
                };
            } else {
                self.declick_level = 0.0;
            }
            right[..frames].copy_from_slice(&left[..frames]);
            return;
        }

        // General path: only iterate over active voice indices (skipping all idle voices).
        for frame in 0..frames {
            let mut sum = 0.0f32;
            let mut count = 0usize;
            for &idx in &active_indices[..active_len] {
                let voice = &mut self.voices[idx];
                if voice.stage == Stage::Off {
                    continue;
                }
                match voice.stage {
                    Stage::Off => {}
                    Stage::Attack => {
                        voice.level = (voice.stage_time / attack).min(1.0);
                        if voice.stage_time >= attack {
                            voice.level = 1.0;
                            voice.stage = Stage::Decay;
                            voice.stage_time = 0.0;
                        }
                    }
                    Stage::Decay => {
                        voice.level = 1.0 - (1.0 - sustain) * (voice.stage_time / decay).min(1.0);
                        if voice.stage_time >= decay {
                            voice.level = sustain;
                            voice.stage = Stage::Sustain;
                            voice.stage_time = 0.0;
                        }
                    }
                    Stage::Sustain => voice.level = sustain,
                    Stage::Release => {
                        voice.level =
                            voice.release_level * (1.0 - voice.stage_time / release).max(0.0);
                        if voice.stage_time >= release {
                            voice.level = 0.0;
                            voice.stage = Stage::Off;
                        }
                    }
                }
                if voice.stage == Stage::Off {
                    continue;
                }
                let p = voice.phase * inv_tau;
                let mut wave = render_wave(waveform, voice.phase, p, inc[idx] * inv_tau);
                if voice.note_brightness > 0.0 {
                    let b = voice.note_brightness;
                    let shaped = (wave * (1.0 + 2.5 * b)).tanh();
                    wave = wave + (shaped - wave) * b;
                }
                let pressure_gain = 1.0 + 0.35 * voice.note_pressure;
                let raw = wave * voice.velocity * voice.level * voice.note_gain * pressure_gain;
                voice.level = flush_denormal(voice.level);
                voice.release_level = flush_denormal(voice.release_level);
                voice.last_raw = flush_denormal(raw);
                sum += raw;
                count += 1;
                voice.phase += inc[idx];
                if voice.phase >= TAU {
                    voice.phase -= TAU;
                }
                voice.stage_time += dt;
            }
            let dc = self.declick_level;
            if dc.abs() > 1e-6 {
                self.declick_level = flush_denormal(self.declick_level * self.declick_coeff);
            } else {
                self.declick_level = 0.0;
            }
            let out = if count > 0 {
                sum * master + dc * std::f32::consts::FRAC_1_SQRT_2
            } else {
                dc * std::f32::consts::FRAC_1_SQRT_2
            };
            left[frame] = out;
            right[frame] = out;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_silences_held_voice_and_retains_current_sound_controls() {
        let mut synth = VoiceSynth::new(48_000.0);
        assert!(synth.set_parameter(0, 2.0));
        assert!(synth.set_parameter(5, 0.7));
        synth.event(EventKind::PitchBend {
            channel: 0,
            value: 12288,
        });
        synth.event(EventKind::NoteOn {
            channel: 0,
            note: 69,
            velocity: 100,
        });
        for _ in 0..2048 {
            synth.process_sample();
        }
        assert_eq!(synth.active_voices(), 1);
        synth.reset();
        assert_eq!(synth.active_voices(), 0);
        assert_eq!(synth.process_sample(), 0.0);
        assert_eq!(synth.bend_ratio[0], 1.0);
        let mut fresh = VoiceSynth::new(48_000.0);
        assert!(fresh.set_parameter(0, 2.0));
        assert!(fresh.set_parameter(5, 0.7));
        let note = EventKind::NoteOn {
            channel: 0,
            note: 69,
            velocity: 100,
        };
        synth.event(note);
        fresh.event(note);
        for _ in 0..128 {
            assert_eq!(synth.process_sample(), fresh.process_sample());
        }
    }

    #[test]
    fn note_off_during_attack_releases_without_stuck_voice() {
        let mut synth = VoiceSynth::new(48_000.0);
        synth.set_parameter(1, 0.1);
        synth.set_parameter(4, 0.002);
        synth.event(EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        });
        for _ in 0..48 {
            synth.process_sample();
        }
        assert_eq!(synth.active_voices(), 1);
        synth.event(EventKind::NoteOff {
            channel: 0,
            note: 60,
        });
        for _ in 0..100 {
            synth.process_sample();
        }
        assert_eq!(synth.active_voices(), 0);
    }

    #[test]
    fn seventeenth_note_steals_oldest_voice_without_click() {
        let mut synth = VoiceSynth::new(48_000.0);
        synth.set_parameter(0, 0.0); // sine
        synth.set_parameter(1, 0.001);
        synth.set_parameter(3, 1.0);
        synth.set_parameter(5, 0.8);
        for note in 48..64 {
            synth.event(EventKind::NoteOn {
                channel: 0,
                note,
                velocity: 127,
            });
        }
        assert_eq!(synth.active_voices(), MAX_VOICES);
        // Advance into full sustain where voices have large non-zero instantaneous amplitude.
        let mut last = 0.0f32;
        for _ in 0..317 {
            last = synth.process_sample();
        }
        // Trigger 17th note, stealing oldest active voice (note 48).
        synth.event(EventKind::NoteOn {
            channel: 0,
            note: 72,
            velocity: 127,
        });
        assert_eq!(synth.active_voices(), MAX_VOICES);
        assert!(!synth.voices.iter().any(|voice| voice.note == 48));
        assert!(synth.voices.iter().any(|voice| voice.note == 72));
        let first_after = synth.process_sample();
        let jump = (first_after - last).abs();
        assert!(
            jump < 0.08,
            "voice stealing must de-click smoothly (jump={jump:.4}, before={last:.4}, after={first_after:.4})"
        );
    }

    #[test]
    fn pitch_bend_follows_channel_and_applies_to_future_notes() {
        let mut synth = VoiceSynth::new(48_000.0);
        synth.event(EventKind::PitchBend {
            channel: 1,
            value: 12288,
        });
        for channel in [0, 1] {
            synth.event(EventKind::NoteOn {
                channel,
                note: 69,
                velocity: 100,
            });
        }
        assert_eq!(synth.bend_ratio[0], 1.0);
        assert!((synth.bend_ratio[1] - 2.0f64.sqrt()).abs() < 1e-12);
        synth.process_sample();
        let before: Vec<f64> = synth
            .voices
            .iter()
            .filter(|voice| voice.stage != Stage::Off)
            .map(|voice| voice.phase)
            .collect();
        assert!((before[1] / before[0] - 2.0f64.sqrt()).abs() < 1e-12);
        synth.event(EventKind::PitchBend {
            channel: 1,
            value: 8192,
        });
        synth.process_sample();
        let after: Vec<f64> = synth
            .voices
            .iter()
            .filter(|voice| voice.stage != Stage::Off)
            .map(|voice| voice.phase)
            .collect();
        assert!((after[1] - before[1] - (after[0] - before[0])).abs() < 1e-12);
    }

    #[test]
    fn invalid_midi_channel_does_not_panic_in_core() {
        let mut synth = VoiceSynth::new(48_000.0);
        synth.event(EventKind::NoteOn {
            channel: 255,
            note: 69,
            velocity: 100,
        });
        synth.event(EventKind::PitchBend {
            channel: 255,
            value: 12288,
        });
        assert!(synth.process_sample().is_finite());
    }

    #[test]
    fn polyblep_sawtooth_suppresses_upper_octave_aliasing() {
        let sr = 48_000.0;
        let mut synth = VoiceSynth::new(sr);
        synth.set_parameter(0, 1.0); // Saw
        synth.set_parameter(1, 0.001);
        synth.set_parameter(3, 1.0);
        synth.set_parameter(5, 1.0);
        // Note 105 = A7 = 3520 Hz; 13th harmonic (45760 Hz) folds to 2240 Hz (deep in-band!).
        synth.event(EventKind::NoteOn {
            channel: 0,
            note: 105,
            velocity: 127,
        });
        let mut warm_l = [0.0f32; 512];
        let mut warm_r = [0.0f32; 512];
        synth.process_block(&mut warm_l, &mut warm_r);
        let mut buf_l = [0.0f32; 4096];
        let mut buf_r = [0.0f32; 4096];
        synth.process_block(&mut buf_l, &mut buf_r);

        let mut naive = [0.0f32; 4096];
        let mut phase = 0.0f64;
        let inc = 3520.0 / f64::from(sr);
        for s in &mut naive {
            *s = (phase * 2.0 - 1.0) as f32;
            phase = (phase + inc) % 1.0;
        }
        let dft_db = |sig: &[f32], freq: f64| -> f64 {
            let n = sig.len();
            let (mut re, mut im) = (0.0, 0.0);
            for (k, &s) in sig.iter().enumerate() {
                let w = 0.5 * (1.0 - (2.0 * std::f64::consts::PI * k as f64 / n as f64).cos());
                let a = 2.0 * std::f64::consts::PI * freq * k as f64 / f64::from(sr);
                re += f64::from(s) * w * a.cos();
                im -= f64::from(s) * w * a.sin();
            }
            20.0 * (re * re + im * im).sqrt().max(1e-12).log10()
        };
        let poly_ratio = dft_db(&buf_l, 2240.0) - dft_db(&buf_l, 3520.0);
        let naive_ratio = dft_db(&naive, 2240.0) - dft_db(&naive, 3520.0);
        assert!(
            poly_ratio < naive_ratio - 20.0,
            "PolyBLEP must cut 2240 Hz fold-back alias by >20 dB: naive={naive_ratio:.1} dB, polyblep={poly_ratio:.1} dB"
        );
    }

    #[test]
    fn adding_and_releasing_second_note_does_not_step_or_duck_held_note() {
        let sr = 48_000.0;
        let setup = || {
            let mut s = VoiceSynth::new(sr);
            s.set_parameter(0, 0.0); // sine
            s.set_parameter(1, 0.002); // 2 ms attack
            s.set_parameter(3, 1.0); // full sustain
            s.set_parameter(4, 0.005); // 5 ms release
            s.set_parameter(5, 0.25); // default headroom level
            s
        };

        // 1. Sample-by-sample check: holding C4 while triggering a quiet E4 (vel=1)
        //    must NOT drop C4 by 3 dB on NoteOn or pop +3 dB when E4 reaches Stage::Off.
        let mut solo = setup();
        let mut duo = setup();
        let c4 = EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 127,
        };
        solo.event(c4);
        duo.event(c4);
        let mut prev_duo = 0.0f32;
        for _ in 0..512 {
            let _ = solo.process_sample();
            prev_duo = duo.process_sample();
        }
        // Trigger E4 at velocity=1: contribution is tiny, so any 1/sqrt(2) step on C4 stands out.
        duo.event(EventKind::NoteOn {
            channel: 0,
            note: 64,
            velocity: 1,
        });
        assert_eq!(duo.active_voices(), 2);
        let after_on = duo.process_sample();
        let ref_on = solo.process_sample();
        assert!(
            (after_on - ref_on).abs() < 0.005,
            "held note must not duck when 2nd note starts: duo={after_on:.5} solo={ref_on:.5} prev={prev_duo:.5}"
        );
        // Advance, then release E4 and run past Stage::Off; held C4 must match solo with zero pop.
        for _ in 0..256 {
            let _ = solo.process_sample();
            let _ = duo.process_sample();
        }
        duo.event(EventKind::NoteOff {
            channel: 0,
            note: 64,
        });
        let mut max_step_err = 0.0f32;
        for _ in 0..1024 {
            let r = solo.process_sample();
            let d = duo.process_sample();
            max_step_err = max_step_err.max((d - r).abs());
        }
        assert_eq!(duo.active_voices(), 1);
        assert!(
            max_step_err < 0.005,
            "held note must not jump when 2nd note finishes releasing (max_err={max_step_err:.5})"
        );
        // After E4 is completely Off, duo and solo must match bit-for-bit on held C4.
        for _ in 0..128 {
            assert_eq!(
                duo.process_sample().to_bits(),
                solo.process_sample().to_bits()
            );
        }

        // 2. Block renderer linear superposition check: process_block(C4 + G4) == C4 + G4.
        let mut s_c4 = setup();
        let mut s_g4 = setup();
        let mut s_both = setup();
        let g4 = EventKind::NoteOn {
            channel: 0,
            note: 67,
            velocity: 100,
        };
        s_c4.event(c4);
        s_both.event(c4);
        let (mut l1, mut r1) = ([0.0f32; 256], [0.0f32; 256]);
        let (mut l2, mut r2) = ([0.0f32; 256], [0.0f32; 256]);
        let (mut lb, mut rb) = ([0.0f32; 256], [0.0f32; 256]);
        s_c4.process_block(&mut l1, &mut r1);
        s_both.process_block(&mut lb, &mut rb);
        // Add G4 mid-hold; block output must equal exact linear sum of independent voices.
        s_g4.event(g4);
        s_both.event(g4);
        s_c4.process_block(&mut l1, &mut r1);
        s_g4.process_block(&mut l2, &mut r2);
        s_both.process_block(&mut lb, &mut rb);
        for i in 0..256 {
            assert!(
                (lb[i] - (l1[i] + l2[i])).abs() < 1e-6 && (rb[i] - (r1[i] + r2[i])).abs() < 1e-6,
                "block superposition broken at frame {i}: both={} sum={}",
                lb[i],
                l1[i] + l2[i]
            );
        }
    }
}
