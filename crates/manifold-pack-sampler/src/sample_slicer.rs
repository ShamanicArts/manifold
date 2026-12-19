//! Multi-slice sample chopper with monophonic/group choke, per-slice reverse/pitch/gain,
//! live cue editing, and onset-based auto-slicing (`manifold/sample-slicer`).
//!
//! Real-time audio discipline: `process_sample()` never allocates, locks, or scans PCM.
//! Sample loading/replacement and onset detection run off-block via `receive_resource` /
//! `apply_command`, swapping an `Arc<Vec<f32>>` atomically.

use std::sync::Arc;

use manifold_node::events::EventKind;

use crate::sample_region::{PreparedStereo, RetiredStereo, ValidatedStereo};

pub const MAX_SLICES: usize = 32;
pub const MAX_VOICES: usize = 8;

pub const PARAM_SPEED: u32 = 0;
pub const PARAM_PITCH: u32 = 1;
pub const PARAM_REVERSE: u32 = 2;
pub const PARAM_CHOKE: u32 = 3;
pub const PARAM_ONE_SHOT: u32 = 4;
pub const PARAM_SLICE_COUNT: u32 = 5;
pub const PARAM_BASE_NOTE: u32 = 6;
pub const PARAM_ATTACK_MS: u32 = 7;
pub const PARAM_RELEASE_MS: u32 = 8;
pub const PARAM_GAIN: u32 = 9;
pub const PARAM_LOOP_SLICE: u32 = 10;
pub const PARAM_PLAY_START: u32 = 11;

const CHOKE_FADE_MS: f32 = 2.5;

#[derive(Clone, Copy, Debug)]
pub struct SliceDef {
    /// Normalized start/end positions in `[0.0, 1.0]`.
    pub start: f32,
    pub end: f32,
    pub reverse: bool,
    pub gain: f32,
    pub pitch_semitones: f32,
    /// `0` = polyphonic (no group choke); `1..=8` = choke group ID.
    pub choke_group: u8,
}

impl Default for SliceDef {
    fn default() -> Self {
        Self {
            start: 0.0,
            end: 1.0,
            reverse: false,
            gain: 1.0,
            pitch_semitones: 0.0,
            choke_group: 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VoiceStage {
    Idle,
    Attack,
    Play,
    Release,
    Choke,
}

#[derive(Clone, Copy, Debug)]
struct Voice {
    stage: VoiceStage,
    slice_index: usize,
    note: u8,
    channel: u8,
    choke_group: u8,
    reverse: bool,
    start_frame: f64,
    end_frame: f64,
    position: f64,
    rate_ratio: f64,
    velocity_gain: f32,
    env: f32,
    age: u64,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            stage: VoiceStage::Idle,
            slice_index: 0,
            note: 0,
            channel: 0,
            choke_group: 1,
            reverse: false,
            start_frame: 0.0,
            end_frame: 0.0,
            position: 0.0,
            rate_ratio: 1.0,
            velocity_gain: 1.0,
            env: 0.0,
            age: 0,
        }
    }
}

#[derive(Clone)]
pub struct SampleSlicer {
    output_rate: f32,
    source_rate: f32,
    stereo: Arc<Vec<f32>>,
    slices: [SliceDef; MAX_SLICES],
    slice_count: usize,
    voices: [Voice; MAX_VOICES],
    voice_counter: u64,

    // Parameters
    speed: f32,
    pitch_semitones: f32,
    reverse_all: bool,
    choke_all: bool,
    one_shot: bool,
    base_note: u8,
    attack_ms: f32,
    release_ms: f32,
    gain: f32,
    loop_slice: bool,
    play_start: f32,

    // Live meters (updated on audio thread, zero alloc)
    meter_playhead: f32,
    meter_active_slice: f32,
    meter_active_voices: f32,
    meter_peak: f32,
    last_triggered_voice: Option<usize>,
}

impl SampleSlicer {
    pub fn new(output_rate: f32) -> Self {
        let safe_rate = if output_rate.is_finite() && output_rate >= 8_000.0 {
            output_rate
        } else {
            48_000.0
        };
        let mut this = Self {
            output_rate: safe_rate,
            source_rate: safe_rate,
            stereo: Arc::new(Vec::new()),
            slices: [SliceDef::default(); MAX_SLICES],
            slice_count: 16,
            voices: [Voice::default(); MAX_VOICES],
            voice_counter: 0,
            speed: 1.0,
            pitch_semitones: 0.0,
            reverse_all: false,
            choke_all: true,
            one_shot: true,
            base_note: 60,
            attack_ms: 1.5,
            release_ms: 6.0,
            gain: 1.0,
            loop_slice: false,
            play_start: 0.0,
            meter_playhead: 0.0,
            meter_active_slice: -1.0,
            meter_active_voices: 0.0,
            meter_peak: 0.0,
            last_triggered_voice: None,
        };
        this.set_equal_slices(16);
        this
    }

    pub fn sample_frames(&self) -> usize {
        self.stereo.len() / 2
    }

    pub fn source_rate(&self) -> f32 {
        self.source_rate
    }

    pub fn slice_count(&self) -> usize {
        self.slice_count
    }

    pub fn slice(&self, index: usize) -> Option<SliceDef> {
        (index < self.slice_count).then(|| self.slices[index])
    }

    pub fn load_stereo(&mut self, stereo: Vec<f32>, source_rate: f32) -> bool {
        let Some(validated) = ValidatedStereo::from_stereo(stereo, source_rate) else {
            return false;
        };
        drop(self.replace_prepared(&validated.prepare()));
        true
    }

    pub fn replace_prepared(&mut self, prepared: &PreparedStereo) -> RetiredStereo {
        let prev = std::mem::replace(&mut self.stereo, prepared.stereo_arc());
        self.source_rate = prepared.source_rate();
        // Keep active voices safe against shorter replacement buffers.
        let frames = self.sample_frames();
        if frames < 2 {
            self.stop_all_immediately();
        } else {
            let max_pos = (frames - 1) as f64;
            for v in &mut self.voices {
                if v.stage != VoiceStage::Idle {
                    v.start_frame = v.start_frame.min(max_pos);
                    v.end_frame = v.end_frame.clamp(v.start_frame + 1.0, frames as f64);
                    v.position = v.position.clamp(v.start_frame, v.end_frame - 1.0);
                }
            }
        }
        RetiredStereo::from_arc(prev)
    }

    pub fn prepared_source(&self) -> Option<PreparedStereo> {
        if self.sample_frames() == 0 {
            return None;
        }
        Some(PreparedStereo::from_parts(
            Arc::clone(&self.stereo),
            self.source_rate,
        ))
    }

    pub fn copy_stereo_interleaved(&self, start_frame: usize, out: &mut [f32]) -> usize {
        let total = self.sample_frames();
        if start_frame >= total || out.len() < 2 {
            return 0;
        }
        let max_frames = out.len() / 2;
        let count = (total - start_frame).min(max_frames);
        let src_start = start_frame * 2;
        out[..count * 2].copy_from_slice(&self.stereo[src_start..src_start + count * 2]);
        count
    }

    pub fn set_equal_slices(&mut self, count: usize) -> bool {
        if !(1..=MAX_SLICES).contains(&count) {
            return false;
        }
        self.slice_count = count;
        let inv = 1.0 / (count as f32);
        for i in 0..count {
            self.slices[i] = SliceDef {
                start: (i as f32) * inv,
                end: if i + 1 == count {
                    1.0
                } else {
                    ((i + 1) as f32) * inv
                },
                reverse: false,
                gain: 1.0,
                pitch_semitones: 0.0,
                choke_group: 1,
            };
        }
        true
    }

    /// Set contiguous cut points `[c0, c1, ..., cN]` (`N` in `1..=MAX_SLICES`).
    /// Preserves per-slice reverse/gain/pitch/choke_group when updating boundaries.
    pub fn set_cuts(&mut self, cuts: &[f32]) -> bool {
        if cuts.len() < 2 || cuts.len() > MAX_SLICES + 1 {
            return false;
        }
        if cuts.iter().any(|v| !v.is_finite()) {
            return false;
        }
        let count = cuts.len() - 1;
        // Validate non-decreasing in [0, 1] with minimum span.
        let mut prev = 0.0f32;
        for (idx, &raw) in cuts.iter().enumerate() {
            let v = raw.clamp(0.0, 1.0);
            if idx == 0 {
                prev = v;
            } else {
                if v <= prev + 1e-5 {
                    return false;
                }
                prev = v;
            }
        }
        self.slice_count = count;
        for i in 0..count {
            self.slices[i].start = cuts[i].clamp(0.0, 1.0);
            self.slices[i].end = cuts[i + 1].clamp(0.0, 1.0);
        }
        true
    }

    /// Surgically configure one slice (`index`, `SliceDef`).
    pub fn set_slice(&mut self, index: usize, slice: SliceDef) -> bool {
        if index >= MAX_SLICES
            || !slice.start.is_finite()
            || !slice.end.is_finite()
            || !slice.gain.is_finite()
            || !slice.pitch_semitones.is_finite()
        {
            return false;
        }
        let s = slice.start.clamp(0.0, 0.999);
        let e = slice.end.clamp(s + 1e-4, 1.0);
        if index >= self.slice_count {
            self.slice_count = index + 1;
        }
        self.slices[index] = SliceDef {
            start: s,
            end: e,
            reverse: slice.reverse,
            gain: slice.gain.clamp(0.0, 2.0),
            pitch_semitones: slice.pitch_semitones.clamp(-24.0, 24.0),
            choke_group: slice.choke_group.min(8),
        };
        true
    }

    /// Detect transients on the loaded stereo buffer (off-block via `apply_command`)
    /// and snap `count` slices to the strongest energy-flux peaks.
    pub fn auto_slice(&mut self, count: usize, sensitivity: f32) -> bool {
        if !(1..=MAX_SLICES).contains(&count) {
            return false;
        }
        let frames = self.sample_frames();
        if count == 1 || frames < 1024 {
            return self.set_equal_slices(count);
        }
        let hop = 256usize;
        let hops = frames / hop;
        if hops < count * 3 {
            return self.set_equal_slices(count);
        }

        let mut energy = vec![0.0f32; hops];
        for (h, slot) in energy.iter_mut().enumerate() {
            let base = h * hop * 2;
            let mut sum = 0.0f32;
            for i in 0..hop {
                let l = self.stereo[base + i * 2];
                let r = self.stereo[base + i * 2 + 1];
                sum += l * l + r * r;
            }
            *slot = (sum / (hop as f32)).sqrt();
        }

        let mut flux = vec![0.0f32; hops];
        for h in 2..hops {
            let prev = 0.5 * (energy[h - 1] + energy[h - 2]);
            let cur = 0.5 * (energy[h] + energy[(h + 1).min(hops - 1)]);
            flux[h] = (cur - prev).max(0.0);
        }

        let mut candidates: Vec<(f32, usize)> = Vec::new();
        for h in 3..hops.saturating_sub(3) {
            if flux[h] > flux[h - 1] && flux[h] >= flux[h + 1] && flux[h] > 1e-4 {
                candidates.push((flux[h], h));
            }
        }
        candidates.sort_by(|a, b| b.0.total_cmp(&a.0));

        let sens = if sensitivity.is_finite() {
            sensitivity.clamp(0.1, 1.0)
        } else {
            0.65
        };
        let min_gap = ((hops as f32) / ((count as f32) * (1.8 + sens * 2.2))).max(2.0) as usize;

        let mut chosen: Vec<usize> = Vec::with_capacity(count - 1);
        for &(_strength, h) in &candidates {
            if chosen.len() >= count - 1 {
                break;
            }
            if chosen.iter().any(|&c| c.abs_diff(h) < min_gap) {
                continue;
            }
            chosen.push(h);
        }

        if chosen.len() < count - 1 {
            return self.set_equal_slices(count);
        }
        chosen.sort_unstable();

        let mut cuts = [0.0f32; MAX_SLICES + 1];
        cuts[0] = 0.0;
        for (i, &h) in chosen.iter().enumerate() {
            let raw = ((h * hop) as f32) / (frames as f32);
            let lo = cuts[i] + 0.005;
            cuts[i + 1] = raw.clamp(lo, 0.995);
        }
        cuts[count] = 1.0;
        self.set_cuts(&cuts[..=count])
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_SPEED => {
                self.speed = value.clamp(0.125, 4.0);
                true
            }
            PARAM_PITCH => {
                self.pitch_semitones = value.clamp(-24.0, 24.0);
                true
            }
            PARAM_REVERSE => {
                self.reverse_all = value >= 0.5;
                true
            }
            PARAM_CHOKE => {
                self.choke_all = value >= 0.5;
                true
            }
            PARAM_ONE_SHOT => {
                self.one_shot = value >= 0.5;
                true
            }
            PARAM_SLICE_COUNT => {
                let next = value.round().clamp(1.0, MAX_SLICES as f32) as usize;
                if next != self.slice_count {
                    self.set_equal_slices(next);
                }
                true
            }
            PARAM_BASE_NOTE => {
                self.base_note = value.round().clamp(0.0, 96.0) as u8;
                true
            }
            PARAM_ATTACK_MS => {
                self.attack_ms = value.clamp(0.2, 50.0);
                true
            }
            PARAM_RELEASE_MS => {
                self.release_ms = value.clamp(1.0, 200.0);
                true
            }
            PARAM_GAIN => {
                self.gain = value.clamp(0.0, 2.0);
                true
            }
            PARAM_LOOP_SLICE => {
                self.loop_slice = value >= 0.5;
                true
            }
            PARAM_PLAY_START => {
                self.play_start = value.clamp(0.0, 0.95);
                true
            }
            _ => false,
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            PARAM_SPEED => Some(self.speed),
            PARAM_PITCH => Some(self.pitch_semitones),
            PARAM_REVERSE => Some(if self.reverse_all { 1.0 } else { 0.0 }),
            PARAM_CHOKE => Some(if self.choke_all { 1.0 } else { 0.0 }),
            PARAM_ONE_SHOT => Some(if self.one_shot { 1.0 } else { 0.0 }),
            PARAM_SLICE_COUNT => Some(self.slice_count as f32),
            PARAM_BASE_NOTE => Some(f32::from(self.base_note)),
            PARAM_ATTACK_MS => Some(self.attack_ms),
            PARAM_RELEASE_MS => Some(self.release_ms),
            PARAM_GAIN => Some(self.gain),
            PARAM_LOOP_SLICE => Some(if self.loop_slice { 1.0 } else { 0.0 }),
            PARAM_PLAY_START => Some(self.play_start),
            _ => None,
        }
    }

    pub fn event(&mut self, event: EventKind) {
        match event {
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } => {
                if velocity == 0 {
                    self.release_note(channel, note);
                    return;
                }
                if let Some((slice_idx, bank_reverse)) = self.map_note(note) {
                    let vel = (f32::from(velocity) / 127.0).clamp(0.05, 1.0);
                    self.trigger_slice_internal(slice_idx, vel, bank_reverse, channel, note);
                }
            }
            EventKind::NoteOff { channel, note } => {
                self.release_note(channel, note);
            }
            EventKind::AllNotesOff => {
                for v in &mut self.voices {
                    if v.stage != VoiceStage::Idle {
                        v.stage = VoiceStage::Choke;
                    }
                }
            }
            _ => {}
        }
    }

    /// Direct command trigger (outside MIDI), respecting choke groups and reverse.
    pub fn trigger_slice(
        &mut self,
        slice_idx: usize,
        velocity: f32,
        reverse_override: bool,
    ) -> bool {
        if slice_idx >= self.slice_count || !velocity.is_finite() {
            return false;
        }
        let vel = velocity.clamp(0.05, 1.0);
        let note = self.base_note.saturating_add(slice_idx as u8).min(127);
        self.trigger_slice_internal(slice_idx, vel, reverse_override, 0, note);
        true
    }

    fn map_note(&self, note: u8) -> Option<(usize, bool)> {
        if note < self.base_note {
            return None;
        }
        let offset = usize::from(note - self.base_note);
        if offset < self.slice_count {
            Some((offset, false))
        } else if offset < self.slice_count * 2 {
            Some((offset - self.slice_count, true))
        } else {
            None
        }
    }

    fn release_note(&mut self, channel: u8, note: u8) {
        if self.one_shot {
            return;
        }
        for v in &mut self.voices {
            if v.stage != VoiceStage::Idle
                && v.stage != VoiceStage::Choke
                && v.channel == channel
                && v.note == note
            {
                v.stage = VoiceStage::Release;
            }
        }
    }

    fn trigger_slice_internal(
        &mut self,
        slice_idx: usize,
        velocity: f32,
        bank_reverse: bool,
        channel: u8,
        note: u8,
    ) {
        let frames = self.sample_frames();
        if frames < 2 || slice_idx >= self.slice_count {
            return;
        }
        let slice = self.slices[slice_idx];
        let start_frame = ((slice.start as f64) * (frames as f64)).clamp(0.0, (frames - 2) as f64);
        let end_frame =
            ((slice.end as f64) * (frames as f64)).clamp(start_frame + 2.0, frames as f64);
        let span = (end_frame - start_frame).max(2.0);
        let reverse = self.reverse_all ^ slice.reverse ^ bank_reverse;

        // Smoothly choke competing voices before allocating the new voice slot.
        for v in &mut self.voices {
            if v.stage == VoiceStage::Idle {
                continue;
            }
            let same_group = slice.choke_group > 0 && v.choke_group == slice.choke_group;
            if self.choke_all || same_group {
                v.stage = VoiceStage::Choke;
            }
        }

        // Pick an idle voice, else oldest choking/releasing voice, else oldest voice.
        let slot = self.pick_voice_slot();
        self.voice_counter = self.voice_counter.wrapping_add(1);
        let offset_frames = (self.play_start as f64) * span;
        let init_pos = if reverse {
            (end_frame - 1.0 - offset_frames).clamp(start_frame, end_frame - 1.0)
        } else {
            (start_frame + offset_frames).clamp(start_frame, end_frame - 1.0)
        };
        let slice_pitch_ratio = 2.0f64.powf((slice.pitch_semitones as f64) / 12.0);
        let rate_ratio = (self.source_rate as f64 / self.output_rate as f64) * slice_pitch_ratio;

        self.voices[slot] = Voice {
            stage: VoiceStage::Attack,
            slice_index: slice_idx,
            note,
            channel,
            choke_group: slice.choke_group,
            reverse,
            start_frame,
            end_frame,
            position: init_pos,
            rate_ratio,
            velocity_gain: velocity * slice.gain,
            env: 0.0,
            age: self.voice_counter,
        };
        self.last_triggered_voice = Some(slot);
    }

    fn pick_voice_slot(&self) -> usize {
        if let Some((idx, _)) = self
            .voices
            .iter()
            .enumerate()
            .find(|(_, v)| v.stage == VoiceStage::Idle)
        {
            return idx;
        }
        // Prefer stealing a voice that is already choking or releasing.
        if let Some((idx, _)) = self
            .voices
            .iter()
            .enumerate()
            .filter(|(_, v)| matches!(v.stage, VoiceStage::Choke | VoiceStage::Release))
            .min_by_key(|(_, v)| v.age)
        {
            return idx;
        }
        self.voices
            .iter()
            .enumerate()
            .min_by_key(|(_, v)| v.age)
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    #[inline]
    pub fn process_sample(&mut self, speed_cv: Option<f32>) -> [f32; 2] {
        let frames = self.sample_frames();
        if frames < 2 {
            self.meter_active_voices = 0.0;
            self.meter_active_slice = -1.0;
            self.meter_peak *= 0.99;
            return [0.0, 0.0];
        }

        let eff_speed = match speed_cv {
            Some(cv) if cv.is_finite() => cv.clamp(0.125, 4.0),
            _ => self.speed,
        };
        let global_pitch = 2.0f64.powf((self.pitch_semitones as f64) / 12.0);
        let speed_mult = (eff_speed as f64) * global_pitch;

        let attack_step = 1.0 / ((self.attack_ms * 0.001 * self.output_rate).max(1.0));
        let release_step = 1.0 / ((self.release_ms * 0.001 * self.output_rate).max(1.0));
        let choke_step = 1.0 / ((CHOKE_FADE_MS * 0.001 * self.output_rate).max(1.0));
        let end_fade_frames = (self.release_ms * 0.001 * self.source_rate) as f64;

        let pcm = self.stereo.as_slice();
        let max_idx = frames - 1;
        let mut sum_l = 0.0f32;
        let mut sum_r = 0.0f32;
        let mut active_count = 0usize;

        for voice in &mut self.voices {
            if voice.stage == VoiceStage::Idle {
                continue;
            }
            active_count += 1;

            // Update envelope
            match voice.stage {
                VoiceStage::Attack => {
                    voice.env += attack_step;
                    if voice.env >= 1.0 {
                        voice.env = 1.0;
                        voice.stage = VoiceStage::Play;
                    }
                }
                VoiceStage::Play => {
                    voice.env = 1.0;
                }
                VoiceStage::Release => {
                    voice.env -= release_step;
                    if voice.env <= 0.0 {
                        voice.env = 0.0;
                        voice.stage = VoiceStage::Idle;
                        continue;
                    }
                }
                VoiceStage::Choke => {
                    voice.env -= choke_step;
                    if voice.env <= 0.0 {
                        voice.env = 0.0;
                        voice.stage = VoiceStage::Idle;
                        continue;
                    }
                }
                VoiceStage::Idle => continue,
            }

            // Linear interpolation sample read
            let pos = voice.position.clamp(0.0, max_idx as f64);
            let i0 = pos as usize;
            let i1 = (i0 + 1).min(max_idx);
            let frac = (pos - (i0 as f64)) as f32;
            let l0 = pcm[i0 * 2];
            let r0 = pcm[i0 * 2 + 1];
            let l1 = pcm[i1 * 2];
            let r1 = pcm[i1 * 2 + 1];
            let s_l = l0 + (l1 - l0) * frac;
            let s_r = r0 + (r1 - r0) * frac;

            // Soft edge ramp near slice boundary to prevent clicks at arbitrary cue points
            let dist_to_end = if voice.reverse {
                (voice.position - voice.start_frame).max(0.0)
            } else {
                (voice.end_frame - 1.0 - voice.position).max(0.0)
            };
            let edge_gain =
                if !self.loop_slice && end_fade_frames > 1.0 && dist_to_end < end_fade_frames {
                    (dist_to_end / end_fade_frames) as f32
                } else {
                    1.0
                };

            let g = voice.env * edge_gain * voice.velocity_gain * self.gain;
            sum_l += s_l * g;
            sum_r += s_r * g;

            // Advance cursor
            let step = voice.rate_ratio * speed_mult;
            if voice.reverse {
                voice.position -= step;
                if voice.position <= voice.start_frame {
                    if self.loop_slice
                        && matches!(voice.stage, VoiceStage::Attack | VoiceStage::Play)
                    {
                        let span = (voice.end_frame - voice.start_frame).max(1.0);
                        voice.position += span;
                    } else {
                        voice.stage = VoiceStage::Idle;
                    }
                }
            } else {
                voice.position += step;
                if voice.position >= voice.end_frame - 1.0 {
                    if self.loop_slice
                        && matches!(voice.stage, VoiceStage::Attack | VoiceStage::Play)
                    {
                        let span = (voice.end_frame - voice.start_frame).max(1.0);
                        voice.position -= span;
                    } else {
                        voice.stage = VoiceStage::Idle;
                    }
                }
            }
        }

        // Update meters from the most recently triggered active voice
        let inv_frames = 1.0 / (frames as f64);
        if let Some(slot) = self.last_triggered_voice {
            let v = &self.voices[slot];
            if v.stage != VoiceStage::Idle {
                self.meter_playhead = (v.position * inv_frames).clamp(0.0, 1.0) as f32;
                self.meter_active_slice = v.slice_index as f32;
            } else {
                self.meter_active_slice = -1.0;
            }
        }
        self.meter_active_voices = active_count as f32;
        let pk = sum_l.abs().max(sum_r.abs());
        self.meter_peak = pk.max(self.meter_peak * 0.999);

        [sum_l, sum_r]
    }

    pub fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.meter_playhead),
            1 => Some(self.meter_active_slice),
            2 => Some(self.meter_active_voices),
            3 => Some(self.meter_peak),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        self.stop_all_immediately();
    }

    fn stop_all_immediately(&mut self) {
        for v in &mut self.voices {
            *v = Voice::default();
        }
        self.meter_playhead = 0.0;
        self.meter_active_slice = -1.0;
        self.meter_active_voices = 0.0;
        self.meter_peak = 0.0;
        self.last_triggered_voice = None;
    }

    pub fn transfer_owned_history(&mut self, previous: &mut Self) -> bool {
        if previous.sample_frames() == 0 {
            return false;
        }
        self.stereo = Arc::clone(&previous.stereo);
        self.source_rate = previous.source_rate;
        self.slices = previous.slices;
        self.slice_count = previous.slice_count;
        self.voices = previous.voices;
        self.voice_counter = previous.voice_counter;
        self.last_triggered_voice = previous.last_triggered_voice;
        self.meter_playhead = previous.meter_playhead;
        self.meter_active_slice = previous.meter_active_slice;
        self.meter_active_voices = previous.meter_active_voices;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_ramp_break(frames: usize) -> Vec<f32> {
        let mut pcm = vec![0.0f32; frames * 2];
        for i in 0..frames {
            let v = (i as f32) / (frames as f32);
            pcm[i * 2] = v;
            pcm[i * 2 + 1] = -v;
        }
        pcm
    }

    fn make_impulse_break(frames: usize, hits: &[usize]) -> Vec<f32> {
        let mut pcm = vec![0.0f32; frames * 2];
        for &h in hits {
            for k in 0..600 {
                let idx = h + k;
                if idx >= frames {
                    break;
                }
                let env = (-(k as f32) / 140.0).exp();
                let v = ((k as f32) * 0.25).sin() * env;
                pcm[idx * 2] += v;
                pcm[idx * 2 + 1] += v;
            }
        }
        pcm
    }

    #[test]
    fn monophonic_choke_cuts_previous_slice_cleanly() {
        let mut slicer = SampleSlicer::new(48_000.0);
        // 1 second stereo ramp, 4 slices (each 12000 frames)
        assert!(slicer.load_stereo(make_ramp_break(48_000), 48_000.0));
        assert!(slicer.set_equal_slices(4));

        // Trigger slice 0 (note 60)
        slicer.event(EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 127,
        });
        for _ in 0..500 {
            let _ = slicer.process_sample(None);
        }
        assert_eq!(slicer.meter(1), Some(0.0));
        assert_eq!(slicer.meter(2), Some(1.0));

        // Trigger slice 3 (note 63) -> slice 0 enters Choke and fades out in ~2.5 ms (120 samples)
        slicer.event(EventKind::NoteOn {
            channel: 0,
            note: 63,
            velocity: 127,
        });
        for _ in 0..300 {
            let _ = slicer.process_sample(None);
        }
        assert_eq!(slicer.meter(1), Some(3.0));
        assert_eq!(slicer.meter(2), Some(1.0));
        // Playhead should now be inside slice 3 (>= 0.75)
        let playhead = slicer.meter(0).unwrap();
        assert!(
            playhead > 0.75,
            "expected playhead in slice 3, got {playhead}"
        );
    }

    #[test]
    fn polyphonic_mode_overlaps_slices_when_choke_disabled() {
        let mut slicer = SampleSlicer::new(48_000.0);
        assert!(slicer.load_stereo(make_ramp_break(48_000), 48_000.0));
        assert!(slicer.set_equal_slices(4));
        assert!(slicer.set_parameter(PARAM_CHOKE, 0.0));
        // Clear per-slice choke groups to 0 (poly)
        for i in 0..4 {
            let mut s = slicer.slice(i).unwrap();
            s.choke_group = 0;
            assert!(slicer.set_slice(i, s));
        }

        slicer.event(EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 127,
        });
        for _ in 0..100 {
            let _ = slicer.process_sample(None);
        }
        slicer.event(EventKind::NoteOn {
            channel: 0,
            note: 62,
            velocity: 127,
        });
        for _ in 0..100 {
            let _ = slicer.process_sample(None);
        }
        assert_eq!(slicer.meter(2), Some(2.0));
    }

    #[test]
    fn reverse_bank_and_reverse_all_play_backward() {
        let mut slicer = SampleSlicer::new(48_000.0);
        assert!(slicer.load_stereo(make_ramp_break(48_000), 48_000.0));
        assert!(slicer.set_equal_slices(4));
        // Reverse bank note = baseNote(60) + sliceCount(4) + slice(0) = 64
        slicer.event(EventKind::NoteOn {
            channel: 0,
            note: 64,
            velocity: 127,
        });
        let _ = slicer.process_sample(None);
        let p0 = slicer.meter(0).unwrap();
        for _ in 0..500 {
            let _ = slicer.process_sample(None);
        }
        let p1 = slicer.meter(0).unwrap();
        assert!(
            p1 < p0,
            "expected reverse playhead to move backward: {p0} -> {p1}"
        );
    }

    #[test]
    fn live_set_cuts_and_auto_slice_update_boundaries() {
        let mut slicer = SampleSlicer::new(48_000.0);
        let hits = [0, 12_000, 24_000, 36_000];
        assert!(slicer.load_stereo(make_impulse_break(48_000, &hits), 48_000.0));
        assert!(slicer.auto_slice(4, 0.7));
        assert_eq!(slicer.slice_count(), 4);
        assert!((slicer.slice(0).unwrap().start - 0.0).abs() < 1e-5);
        assert!((slicer.slice(3).unwrap().end - 1.0).abs() < 1e-5);

        let custom = [0.0, 0.1, 0.45, 0.7, 1.0];
        assert!(slicer.set_cuts(&custom));
        assert!((slicer.slice(1).unwrap().start - 0.1).abs() < 1e-5);
        assert!((slicer.slice(1).unwrap().end - 0.45).abs() < 1e-5);
    }
}
