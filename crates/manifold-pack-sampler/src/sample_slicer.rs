//! Multi-slice sample chopper with per-slice bipolar LP/HP filter, per-slice attack/release/pitch/stretch,
//! click-free monophonic/group choke, continuous through-zero vinyl/tape scratch, Akai-style rhythmic
//! timestretch, live cue editing, and onset-based auto-slicing (`manifold/sample-slicer`).
//!
//! Real-time audio discipline: `process_sample()` never allocates, locks, or scans PCM.
//! Sample loading/replacement and onset detection run off-block via `receive_resource` /
//! `apply_command`, swapping an `Arc<Vec<f32>>` atomically.

use std::f32::consts::PI;
use std::sync::Arc;

mod boundary;
#[cfg(test)]
mod boundary_tests;
pub use boundary::SliceBoundaries;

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
pub const PARAM_SCRATCH_VEL: u32 = 12;
pub const PARAM_SCRATCH_ENGAGE: u32 = 13;
pub const PARAM_STRETCH: u32 = 14;
pub const PARAM_STRETCH_MODE: u32 = 15;

pub const STRETCH_MODE_AKAI: u8 = 0;
pub const STRETCH_MODE_BEATS: u8 = 1;
pub const STRETCH_MODE_WSOLA: u8 = 2;
pub const STRETCH_MODE_TEXTURE: u8 = 3;
pub const STRETCH_MODE_TAPE: u8 = 4;

const CHOKE_FADE_MS: f32 = 2.5;
const GRAIN_WINDOW_MS: f64 = 30.0;
const BEATS_TRANSIENT_MS: f64 = 28.0;

/// 4-point cubic Hermite (Catmull-Rom) interpolation between `y1` and `y2`.
/// Exact at integer positions (`t == 0.0` returns `y1`), and identical to
/// linear interpolation on constant or linear ramp signals.
#[inline]
fn catmull_rom(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let c0 = y1;
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * t + c2) * t + c1) * t + c0
}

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
    /// Bipolar 12 dB/oct SVF: `-1.0` = deep LP (140 Hz), `0.0` = bypass, `+1.0` = bright HP (5.5 kHz).
    pub filter: f32,
    /// Per-slice attack in ms (`0.0` = inherit global `attack_ms`).
    pub attack_ms: f32,
    /// Per-slice release in ms (`0.0` = inherit global `release_ms`).
    pub release_ms: f32,
    /// Akai-style slice time-stretch factor (`0.25..2.0`, `1.0` = normal speed).
    pub stretch: f32,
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
            filter: 0.0,
            attack_ms: 0.0,
            release_ms: 0.0,
            stretch: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct StereoSvf {
    ic1_l: f32,
    ic2_l: f32,
    ic1_r: f32,
    ic2_r: f32,
}

impl StereoSvf {
    #[inline]
    fn reset(&mut self) {
        self.ic1_l = 0.0;
        self.ic2_l = 0.0;
        self.ic1_r = 0.0;
        self.ic2_r = 0.0;
    }

    #[inline]
    fn process_bipolar(&mut self, l: f32, r: f32, bipolar: f32, sr: f32) -> (f32, f32) {
        if bipolar.abs() < 0.012 {
            return (l, r);
        }
        let is_hp = bipolar > 0.0;
        let amt = bipolar.abs().clamp(0.0, 1.0);
        let cutoff = if is_hp {
            // 35 Hz -> 5600 Hz
            35.0 * (5600.0 / 35.0f32).powf(amt)
        } else {
            // 16500 Hz -> 140 Hz
            16500.0 * (140.0 / 16500.0f32).powf(amt)
        };
        let fc = cutoff.clamp(25.0, sr * 0.44);
        let g = (PI * fc / sr).tan();
        let k = 1.12f32; // Musical ~0.9 Q without shrill whistle
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;

        // Left
        let v3_l = l - self.ic2_l;
        let v1_l = a1 * self.ic1_l + a2 * v3_l;
        let v2_l = self.ic2_l + a2 * self.ic1_l + a3 * v3_l;
        self.ic1_l = 2.0 * v1_l - self.ic1_l;
        self.ic2_l = 2.0 * v2_l - self.ic2_l;
        let out_l = if is_hp { l - k * v1_l - v2_l } else { v2_l };

        // Right
        let v3_r = r - self.ic2_r;
        let v1_r = a1 * self.ic1_r + a2 * v3_r;
        let v2_r = self.ic2_r + a2 * self.ic1_r + a3 * v3_r;
        self.ic1_r = 2.0 * v1_r - self.ic1_r;
        self.ic2_r = 2.0 * v2_r - self.ic2_r;
        let out_r = if is_hp { r - k * v1_r - v2_r } else { v2_r };

        (out_l, out_r)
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
    cursor_error: f64,
    rate_ratio: f64,
    velocity_gain: f32,
    attack_ms: f32,
    release_ms: f32,
    filter: f32,
    stretch: f32,
    grain_phase: f64,
    grain_anchor_a: f64,
    grain_anchor_b: f64,
    grain_rng: u32,
    samples_played: u32,
    svf: StereoSvf,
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
            cursor_error: 0.0,
            rate_ratio: 1.0,
            velocity_gain: 1.0,
            attack_ms: 1.5,
            release_ms: 6.0,
            filter: 0.0,
            stretch: 1.0,
            grain_phase: 0.0,
            grain_anchor_a: 0.0,
            grain_anchor_b: 0.0,
            grain_rng: 0x1234_5678,
            samples_played: 0,
            svf: StereoSvf::default(),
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
    pending: SliceBoundaries,

    // Global parameters
    speed: f32,
    pitch_semitones: f32,
    global_pitch_mult: f64,
    scratch_slew: f64,
    reverse_all: bool,
    choke_all: bool,
    one_shot: bool,
    base_note: u8,
    attack_ms: f32,
    release_ms: f32,
    gain: f32,
    loop_slice: bool,
    play_start: f32,
    scratch_vel: f32,
    scratch_vel_smooth: f64,
    scratch_engage: bool,
    global_stretch: f32,
    stretch_mode: u8,

    // Live meters (updated on audio thread, zero alloc)
    meter_playhead: f32,
    meter_active_slice: f32,
    meter_active_voices: f32,
    meter_peak: f32,
    last_triggered_voice: Option<usize>,
    last_slice_index: usize,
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
            pending: SliceBoundaries::default(),
            speed: 1.0,
            pitch_semitones: 0.0,
            global_pitch_mult: 1.0,
            scratch_slew: 1.0 - (-1.0 / (0.0035 * f64::from(safe_rate))).exp(),
            reverse_all: false,
            choke_all: true,
            one_shot: true,
            base_note: 60,
            attack_ms: 1.5,
            release_ms: 6.0,
            gain: 1.0,
            loop_slice: false,
            play_start: 0.0,
            scratch_vel: 1.0,
            scratch_vel_smooth: 1.0,
            scratch_engage: false,
            global_stretch: 1.0,
            stretch_mode: STRETCH_MODE_AKAI,
            meter_playhead: 0.0,
            meter_active_slice: -1.0,
            meter_active_voices: 0.0,
            meter_peak: 0.0,
            last_triggered_voice: None,
            last_slice_index: 0,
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
        self.pending = SliceBoundaries::default();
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
                    v.grain_anchor_a = v.position;
                    v.cursor_error = 0.0;
                    v.grain_anchor_b = v.position;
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
        for (i, slot) in self.slices.iter_mut().enumerate().take(count) {
            *slot = SliceDef {
                start: (i as f32) * inv,
                end: if i + 1 == count {
                    1.0
                } else {
                    ((i + 1) as f32) * inv
                },
                ..SliceDef::default()
            };
        }
        true
    }

    /// Set contiguous cut points `[c0, c1, ..., cN]` (`N` in `1..=MAX_SLICES`).
    /// Preserves per-slice sculpting (filter/pitch/reverse/gain/stretch/choke) when updating cuts.
    pub fn set_cuts(&mut self, cuts: &[f32]) -> bool {
        if cuts.len() < 2 || cuts.len() > MAX_SLICES + 1 {
            return false;
        }
        if cuts.iter().any(|v| !v.is_finite()) {
            return false;
        }
        let count = cuts.len() - 1;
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
            || !slice.filter.is_finite()
            || !slice.attack_ms.is_finite()
            || !slice.release_ms.is_finite()
            || !slice.stretch.is_finite()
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
            filter: slice.filter.clamp(-1.0, 1.0),
            attack_ms: slice.attack_ms.clamp(0.0, 150.0),
            release_ms: slice.release_ms.clamp(0.0, 400.0),
            stretch: slice.stretch.clamp(0.25, 2.0),
        };
        // Live-update sounding voices playing this slice so dragging filter/pitch/stretch/env responds immediately
        let pitch_ratio = 2.0f64.powf((self.slices[index].pitch_semitones as f64) / 12.0);
        let rate_ratio = (self.source_rate as f64 / self.output_rate as f64) * pitch_ratio;
        let attack_ms = if self.slices[index].attack_ms > 0.1 {
            self.slices[index].attack_ms
        } else {
            self.attack_ms
        };
        let release_ms = if self.slices[index].release_ms > 0.5 {
            self.slices[index].release_ms
        } else {
            self.release_ms
        };
        for v in &mut self.voices {
            if v.stage != VoiceStage::Idle && v.slice_index == index {
                v.filter = self.slices[index].filter;
                v.stretch = self.slices[index].stretch;
                v.rate_ratio = rate_ratio;
                v.attack_ms = attack_ms;
                v.release_ms = release_ms;
            }
        }
        true
    }

    /// Batch-sculpt every active slice (Serato `SELECT ALL` workflow).
    pub fn set_all_slices_sculpt(
        &mut self,
        filter: f32,
        attack_ms: f32,
        release_ms: f32,
        stretch: f32,
        pitch_semitones: f32,
        gain: f32,
    ) -> bool {
        if ![
            filter,
            attack_ms,
            release_ms,
            stretch,
            pitch_semitones,
            gain,
        ]
        .iter()
        .all(|v| v.is_finite())
        {
            return false;
        }
        let f = filter.clamp(-1.0, 1.0);
        let a = attack_ms.clamp(0.0, 150.0);
        let r = release_ms.clamp(0.0, 400.0);
        let st = stretch.clamp(0.25, 2.0);
        let p = pitch_semitones.clamp(-24.0, 24.0);
        let g = gain.clamp(0.0, 2.0);
        for i in 0..self.slice_count {
            self.slices[i].filter = f;
            self.slices[i].attack_ms = a;
            self.slices[i].release_ms = r;
            self.slices[i].stretch = st;
            self.slices[i].pitch_semitones = p;
            self.slices[i].gain = g;
        }
        let pitch_ratio = 2.0f64.powf((p as f64) / 12.0);
        let rate_ratio = (self.source_rate as f64 / self.output_rate as f64) * pitch_ratio;
        let live_attack = if a > 0.1 { a } else { self.attack_ms };
        let live_release = if r > 0.5 { r } else { self.release_ms };
        for v in &mut self.voices {
            if v.stage != VoiceStage::Idle {
                v.filter = f;
                v.stretch = st;
                v.rate_ratio = rate_ratio;
                v.attack_ms = live_attack;
                v.release_ms = live_release;
            }
        }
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
                self.global_pitch_mult = 2.0f64.powf(f64::from(self.pitch_semitones) / 12.0);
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
                self.attack_ms = value.clamp(0.2, 150.0);
                true
            }
            PARAM_RELEASE_MS => {
                self.release_ms = value.clamp(1.0, 400.0);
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
            PARAM_SCRATCH_VEL => {
                self.scratch_vel = value.clamp(-3.0, 3.0);
                true
            }
            PARAM_SCRATCH_ENGAGE => {
                let next = value >= 0.5;
                if next && !self.scratch_engage {
                    // Seed scratch velocity from current normal direction so braking down from +1.0 is seamless
                    self.scratch_vel_smooth = f64::from(self.speed);
                    // If deck is currently idle, grab the last played slice so scratching works immediately
                    let any_active = self.voices.iter().any(|v| v.stage != VoiceStage::Idle);
                    if !any_active && self.sample_frames() >= 2 {
                        let idx = self
                            .last_slice_index
                            .min(self.slice_count.saturating_sub(1));
                        self.trigger_slice_internal(
                            idx,
                            0.95,
                            false,
                            0,
                            self.base_note + idx as u8,
                        );
                    }
                }
                self.scratch_engage = next;
                true
            }
            PARAM_STRETCH => {
                self.global_stretch = value.clamp(0.25, 2.0);
                true
            }
            PARAM_STRETCH_MODE => {
                self.stretch_mode = (value.round() as i32).clamp(0, 4) as u8;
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
            PARAM_SCRATCH_VEL => Some(self.scratch_vel),
            PARAM_SCRATCH_ENGAGE => Some(if self.scratch_engage { 1.0 } else { 0.0 }),
            PARAM_STRETCH => Some(self.global_stretch),
            PARAM_STRETCH_MODE => Some(f32::from(self.stretch_mode)),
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
            EventKind::NoteOnId {
                channel,
                note,
                velocity,
                ..
            } if velocity.is_finite() => {
                if let Some((slice_idx, bank_reverse)) = self.map_note(note) {
                    let vel = velocity.clamp(0.05, 1.0);
                    self.trigger_slice_internal(slice_idx, vel, bank_reverse, channel, note);
                }
            }
            EventKind::NoteOff { channel, note } | EventKind::NoteOffId { channel, note, .. } => {
                self.release_note(channel, note);
            }
            EventKind::AllNotesOff | EventKind::Panic => {
                self.pending = SliceBoundaries::default();
                for v in &mut self.voices {
                    if v.stage != VoiceStage::Idle {
                        v.stage = VoiceStage::Choke;
                    }
                }
            }
            _ => {}
        }
    }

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
        let start_frame = ((slice.start as f64) * (frames as f64))
            .round()
            .clamp(0.0, (frames - 2) as f64);
        let end_frame = ((slice.end as f64) * (frames as f64))
            .round()
            .clamp(start_frame + 2.0, frames as f64);
        let span = (end_frame - start_frame).max(2.0);
        let reverse = self.reverse_all ^ slice.reverse ^ bank_reverse;

        for v in &mut self.voices {
            if v.stage == VoiceStage::Idle {
                continue;
            }
            let same_group = slice.choke_group > 0 && v.choke_group == slice.choke_group;
            if self.choke_all || same_group {
                v.stage = VoiceStage::Choke;
            }
        }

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
        let attack_ms = if slice.attack_ms > 0.1 {
            slice.attack_ms
        } else {
            self.attack_ms
        };
        let release_ms = if slice.release_ms > 0.5 {
            slice.release_ms
        } else {
            self.release_ms
        };

        let mut svf = StereoSvf::default();
        svf.reset();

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
            cursor_error: 0.0,
            rate_ratio,
            velocity_gain: velocity * slice.gain,
            attack_ms,
            release_ms,
            filter: slice.filter,
            stretch: slice.stretch,
            grain_phase: 0.0,
            grain_anchor_a: init_pos,
            grain_anchor_b: init_pos,
            grain_rng: (self.voice_counter as u32)
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223)
                ^ ((slice_idx as u32) << 16),
            samples_played: 0,
            svf,
            env: 0.0,
            age: self.voice_counter,
        };
        self.last_triggered_voice = Some(slot);
        self.last_slice_index = slice_idx;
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
    fn read_cubic_bounded(
        pcm: &[f32],
        lo_idx: usize,
        hi_idx: usize,
        wrap: bool,
        pos: f64,
    ) -> (f32, f32) {
        let lo = lo_idx.min(hi_idx);
        let hi = hi_idx.max(lo);
        if lo == hi {
            return (pcm[lo * 2], pcm[lo * 2 + 1]);
        }
        if wrap {
            let len = (hi - lo + 1) as i64;
            let base = lo as i64;
            let rel = (pos - lo as f64).rem_euclid(len as f64);
            let center = (rel.floor() as i64).clamp(0, len - 1);
            let frac = (rel - center as f64).clamp(0.0, 1.0) as f32;
            let wrap_idx = |offset: i64| -> usize { (base + offset.rem_euclid(len)) as usize };
            let i0 = wrap_idx(center - 1);
            let i1 = wrap_idx(center);
            let i2 = wrap_idx(center + 1);
            let i3 = wrap_idx(center + 2);
            return (
                catmull_rom(pcm[i0 * 2], pcm[i1 * 2], pcm[i2 * 2], pcm[i3 * 2], frac),
                catmull_rom(
                    pcm[i0 * 2 + 1],
                    pcm[i1 * 2 + 1],
                    pcm[i2 * 2 + 1],
                    pcm[i3 * 2 + 1],
                    frac,
                ),
            );
        }
        let clamped = pos.clamp(lo as f64, hi as f64);
        let i1 = (clamped as usize).clamp(lo, hi);
        let i0 = i1.saturating_sub(1).max(lo);
        let i2 = i1.saturating_add(1).min(hi);
        let i3 = i1.saturating_add(2).min(hi);
        let frac = (clamped - (i1 as f64)).clamp(0.0, 1.0) as f32;
        let extend_left = i1 <= lo;
        let extend_right = i1.saturating_add(2) > hi;
        let mut out = [0.0f32; 2];
        for (channel, sample) in out.iter_mut().enumerate() {
            let y1 = pcm[i1 * 2 + channel];
            let y2 = pcm[i2 * 2 + channel];
            let y0 = if extend_left {
                2.0 * y1 - y2
            } else {
                pcm[i0 * 2 + channel]
            };
            let y3 = if extend_right {
                2.0 * y2 - y1
            } else {
                pcm[i3 * 2 + channel]
            };
            *sample = catmull_rom(y0, y1, y2, y3, frac);
        }
        (out[0], out[1])
    }

    #[cfg(test)]
    #[inline]
    fn read_cubic(pcm: &[f32], max_idx: usize, pos: f64) -> (f32, f32) {
        Self::read_cubic_bounded(pcm, 0, max_idx, false, pos)
    }

    /// Bounded zero-allocation WSOLA cross-correlation search: aligns the next grain anchor
    /// within `±search_frames` to match the outgoing head's waveform phase cleanly.
    #[allow(clippy::too_many_arguments)]
    fn find_wsola_anchor(
        pcm: &[f32],
        max_idx: usize,
        ref_pos: f64,
        target: f64,
        lo: f64,
        hi: f64,
        dir: f64,
        search_frames: f64,
    ) -> f64 {
        let mut best_pos = target.clamp(lo, hi);
        let mut best_score = f32::NEG_INFINITY;
        const OFFSETS: i32 = 12;
        const TAPS: usize = 12;
        const TAP_STRIDE: f64 = 6.0;
        let step = (search_frames / f64::from(OFFSETS)).max(2.0);

        let lo_idx = (lo.floor().max(0.0) as usize).min(max_idx);
        let hi_idx = (hi.floor().max(0.0) as usize).clamp(lo_idx, max_idx);
        for k in -OFFSETS..=OFFSETS {
            let cand = (target + f64::from(k) * step).clamp(lo, hi);
            let mut dot = 0.0f32;
            let mut ea = 1e-6f32;
            let mut eb = 1e-6f32;
            for t in 0..TAPS {
                let d = dir * (t as f64) * TAP_STRIDE;
                let (rl, rr) = Self::read_cubic_bounded(
                    pcm,
                    lo_idx,
                    hi_idx,
                    false,
                    (ref_pos + d).clamp(lo, hi),
                );
                let (cl, cr) =
                    Self::read_cubic_bounded(pcm, lo_idx, hi_idx, false, (cand + d).clamp(lo, hi));
                let r_m = (rl + rr) * 0.5;
                let c_m = (cl + cr) * 0.5;
                dot += r_m * c_m;
                ea += r_m * r_m;
                eb += c_m * c_m;
            }
            let score = dot / (ea * eb).sqrt();
            if score > best_score {
                best_score = score;
                best_pos = cand;
            }
        }
        best_pos
    }

    #[inline]
    pub fn has_active_voices(&self) -> bool {
        self.pending != SliceBoundaries::default()
            || self.voices.iter().any(|v| v.stage != VoiceStage::Idle)
    }

    /// Zero-work block advance when all voices are idle (preserves meter decay & slew state).
    pub fn advance_idle_block(&mut self, frames: usize) {
        self.meter_active_voices = 0.0;
        self.meter_active_slice = -1.0;
        if self.meter_peak > 1e-6 {
            self.meter_peak *= 0.999_f32.powi(frames as i32);
            if self.meter_peak < 1e-6 {
                self.meter_peak = 0.0;
            }
        }
        self.scratch_vel_smooth = f64::from(self.scratch_vel);
    }

    #[inline]
    pub fn process_sample(&mut self, speed_cv: Option<f32>) -> [f32; 2] {
        self.process_sample_with_boundaries(speed_cv).0
    }

    /// Returns audio and crossings due on this sample, including crossings
    /// scheduled on the last frame of the previous process block.
    #[inline]
    pub fn process_sample_with_boundaries(
        &mut self,
        speed_cv: Option<f32>,
    ) -> ([f32; 2], SliceBoundaries) {
        let due = std::mem::take(&mut self.pending);
        (self.advance_sample(speed_cv), due)
    }

    fn advance_sample(&mut self, speed_cv: Option<f32>) -> [f32; 2] {
        let frames = self.sample_frames();
        if frames < 2 {
            self.meter_active_voices = 0.0;
            self.meter_active_slice = -1.0;
            self.meter_peak *= 0.99;
            return [0.0, 0.0];
        }

        let eff_speed = match speed_cv {
            // Unconnected control inputs arrive as zero-filled slices in manifold-core;
            // only override `self.speed` when a positive speed CV is actually driven.
            Some(cv) if cv.is_finite() && cv > 1e-4 => cv.clamp(0.125, 4.0),
            _ => self.speed,
        };
        let global_pitch = self.global_pitch_mult;
        let speed_mult = (eff_speed as f64) * global_pitch;

        // Smooth through-zero scratch velocity (~3.5 ms exponential slew, precomputed in new())
        let target_scratch = f64::from(self.scratch_vel);
        self.scratch_vel_smooth += (target_scratch - self.scratch_vel_smooth) * self.scratch_slew;

        let choke_step = 1.0 / ((CHOKE_FADE_MS * 0.001 * self.output_rate).max(1.0));

        let pcm = self.stereo.as_slice();
        let max_idx = frames - 1;
        let frames_f64 = frames as f64;
        let sr = self.output_rate;
        let mut sum_l = 0.0f32;
        let mut sum_r = 0.0f32;
        let mut active_count = 0usize;

        for voice in &mut self.voices {
            if voice.stage == VoiceStage::Idle {
                continue;
            }
            active_count += 1;

            let attack_step = 1.0 / ((voice.attack_ms * 0.001 * sr).max(1.0));
            let release_step = 1.0 / ((voice.release_ms * 0.001 * sr).max(1.0));
            let buf_edge_frames = (1.5 * 0.001 * self.source_rate) as f64;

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

            let eff_stretch = f64::from((voice.stretch * self.global_stretch).clamp(0.25, 2.0));
            let stretch_active = !self.scratch_engage && (eff_stretch - 1.0).abs() > 0.025;
            let mode = self.stretch_mode;
            let beats_transient_frames = ((BEATS_TRANSIENT_MS * 0.001) * f64::from(sr)) as u32;
            let in_beats_transient =
                mode == STRETCH_MODE_BEATS && voice.samples_played < beats_transient_frames;
            let use_grain = stretch_active && mode != STRETCH_MODE_TAPE && !in_beats_transient;

            let (raw_l, raw_r) = if use_grain {
                let mode_grain_ms = match mode {
                    STRETCH_MODE_WSOLA => 42.0,
                    STRETCH_MODE_BEATS => 36.0,
                    STRETCH_MODE_TEXTURE => 24.0,
                    _ => GRAIN_WINDOW_MS,
                };
                let mode_grain_len = ((mode_grain_ms * 0.001) * f64::from(sr)).max(64.0);
                let mode_grain_inc = 1.0 / mode_grain_len;
                let dir = if voice.reverse { -1.0 } else { 1.0 };
                let (lo, hi) = if matches!(voice.stage, VoiceStage::Release | VoiceStage::Choke) {
                    (0.0, (frames_f64 - 1.0).max(0.0))
                } else {
                    (
                        voice.start_frame,
                        (voice.end_frame - 1.0).max(voice.start_frame),
                    )
                };

                let ph_a = voice.grain_phase;
                let ph_b = (ph_a + 0.5).fract();
                let win_a = (0.5 - 0.5 * (2.0 * std::f64::consts::PI * ph_a).cos()) as f32;
                let win_b = (0.5 - 0.5 * (2.0 * std::f64::consts::PI * ph_b).cos()) as f32;

                let pos_a = (voice.grain_anchor_a + dir * ph_a * mode_grain_len).clamp(lo, hi);
                let pos_b = (voice.grain_anchor_b + dir * ph_b * mode_grain_len).clamp(lo, hi);

                let lo_idx = (lo.floor().max(0.0) as usize).min(max_idx);
                let hi_idx = (hi.floor().max(0.0) as usize).clamp(lo_idx, max_idx);
                let (la, ra, lb, rb) = if mode == STRETCH_MODE_TEXTURE {
                    let st_off = dir * (0.0045 * f64::from(sr));
                    let (la, _) = Self::read_cubic_bounded(pcm, lo_idx, hi_idx, false, pos_a);
                    let (_, ra) = Self::read_cubic_bounded(
                        pcm,
                        lo_idx,
                        hi_idx,
                        false,
                        (pos_a + st_off).clamp(lo, hi),
                    );
                    let (lb, _) = Self::read_cubic_bounded(pcm, lo_idx, hi_idx, false, pos_b);
                    let (_, rb) = Self::read_cubic_bounded(
                        pcm,
                        lo_idx,
                        hi_idx,
                        false,
                        (pos_b - st_off).clamp(lo, hi),
                    );
                    (la, ra, lb, rb)
                } else {
                    let (la, ra) = Self::read_cubic_bounded(pcm, lo_idx, hi_idx, false, pos_a);
                    let (lb, rb) = Self::read_cubic_bounded(pcm, lo_idx, hi_idx, false, pos_b);
                    (la, ra, lb, rb)
                };

                let next_phase =
                    voice.grain_phase + mode_grain_inc * voice.rate_ratio * global_pitch;
                let search_frames = 0.005 * f64::from(sr);
                let jitter_frames = 0.014 * f64::from(sr);
                if next_phase >= 1.0 {
                    voice.grain_phase = next_phase.fract();
                    voice.grain_anchor_a = match mode {
                        STRETCH_MODE_WSOLA => Self::find_wsola_anchor(
                            pcm,
                            max_idx,
                            pos_b,
                            voice.position,
                            lo,
                            hi,
                            dir,
                            search_frames,
                        ),
                        STRETCH_MODE_TEXTURE => {
                            voice.grain_rng = voice
                                .grain_rng
                                .wrapping_mul(1_664_525)
                                .wrapping_add(1_013_904_223);
                            let u = (f64::from(voice.grain_rng >> 8) / 16_777_216.0) * 2.0 - 1.0;
                            (voice.position + u * jitter_frames).clamp(lo, hi)
                        }
                        _ => voice.position,
                    };
                } else {
                    if voice.grain_phase < 0.5 && next_phase >= 0.5 {
                        voice.grain_anchor_b = match mode {
                            STRETCH_MODE_WSOLA => Self::find_wsola_anchor(
                                pcm,
                                max_idx,
                                pos_a,
                                voice.position,
                                lo,
                                hi,
                                dir,
                                search_frames,
                            ),
                            STRETCH_MODE_TEXTURE => {
                                voice.grain_rng = voice
                                    .grain_rng
                                    .wrapping_mul(1_664_525)
                                    .wrapping_add(1_013_904_223);
                                let u =
                                    (f64::from(voice.grain_rng >> 8) / 16_777_216.0) * 2.0 - 1.0;
                                (voice.position + u * jitter_frames).clamp(lo, hi)
                            }
                            _ => voice.position,
                        };
                    }
                    voice.grain_phase = next_phase;
                }
                (la * win_a + lb * win_b, ra * win_a + rb * win_b)
            } else {
                if in_beats_transient {
                    voice.grain_anchor_a = voice.position;
                    voice.grain_anchor_b = voice.position;
                    voice.grain_phase = 0.0;
                }
                // Keep fractional cubic taps strictly inside the sounding slice
                // so adjacent slices never leak across cuts. Release tails and
                // scratch retain whole-buffer access.
                if !self.scratch_engage
                    && matches!(voice.stage, VoiceStage::Attack | VoiceStage::Play)
                {
                    let lo_idx = (voice.start_frame.floor().max(0.0) as usize).min(max_idx);
                    let hi_idx = ((voice.end_frame - 1.0).floor().max(voice.start_frame) as usize)
                        .clamp(lo_idx, max_idx);
                    Self::read_cubic_bounded(pcm, lo_idx, hi_idx, self.loop_slice, voice.position)
                } else {
                    Self::read_cubic_bounded(pcm, 0, max_idx, false, voice.position)
                }
            };
            voice.samples_played = voice.samples_played.saturating_add(1);

            let (filt_l, filt_r) = voice.svf.process_bipolar(raw_l, raw_r, voice.filter, sr);

            let edge_gain = if self.scratch_engage || self.loop_slice {
                1.0
            } else {
                let dist_to_buf_end = if voice.reverse {
                    voice.position.max(0.0)
                } else {
                    (frames_f64 - 1.0 - voice.position).max(0.0)
                };
                if buf_edge_frames > 1.0 && dist_to_buf_end < buf_edge_frames {
                    (dist_to_buf_end / buf_edge_frames) as f32
                } else {
                    1.0
                }
            };

            // Mute gentle DC when vinyl is stopped dead (`|vel| < 0.004`)
            let scratch_stop_gain = if self.scratch_engage {
                (self.scratch_vel_smooth.abs() / 0.025).min(1.0) as f32
            } else {
                1.0
            };

            let g = voice.env * edge_gain * scratch_stop_gain * voice.velocity_gain * self.gain;
            sum_l += filt_l * g;
            sum_r += filt_r * g;

            // Advance cursor
            if self.scratch_engage {
                // Continuous through-zero scrub across the entire loaded break buffer
                let step = voice.rate_ratio * self.scratch_vel_smooth;
                voice.cursor_error = 0.0;
                voice.position += step;
                if voice.position < 0.0 {
                    voice.position += frames_f64 - 1.0;
                } else if voice.position >= frames_f64 - 1.0 {
                    voice.position -= frames_f64 - 1.0;
                }
                voice.position = voice.position.clamp(0.0, frames_f64 - 1.0);
            } else {
                let cursor_scale = if in_beats_transient {
                    1.0
                } else if stretch_active {
                    eff_stretch
                } else {
                    1.0
                };
                let step = voice.rate_ratio * speed_mult * cursor_scale;
                voice.advance_slice(step, self.loop_slice, frames_f64, &mut self.pending);
            }
        }

        let inv_frames = 1.0 / frames_f64;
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
        self.pending = SliceBoundaries::default();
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
        self.pending = previous.pending;
        self.last_triggered_voice = previous.last_triggered_voice;
        self.last_slice_index = previous.last_slice_index;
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

    fn make_tone_break(frames: usize, freq_hz: f32) -> Vec<f32> {
        let mut pcm = vec![0.0f32; frames * 2];
        for i in 0..frames {
            let v = (2.0 * PI * freq_hz * (i as f32) / 48_000.0).sin() * 0.8;
            pcm[i * 2] = v;
            pcm[i * 2 + 1] = v;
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
        assert!(slicer.load_stereo(make_ramp_break(48_000), 48_000.0));
        assert!(slicer.set_equal_slices(4));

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

    #[test]
    fn per_slice_bipolar_filter_attenuates_highs_and_lows() {
        // High-frequency 6 kHz tone should be heavily attenuated by LP (-0.85) vs bypass (0.0)
        let mut slicer = SampleSlicer::new(48_000.0);
        assert!(slicer.load_stereo(make_tone_break(24_000, 6_000.0), 48_000.0));
        assert!(slicer.set_equal_slices(2));

        let mut measure_rms = |filter: f32| -> f32 {
            let mut s = slicer.slice(0).unwrap();
            s.filter = filter;
            assert!(slicer.set_slice(0, s));
            slicer.event(EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            });
            let mut sum = 0.0f32;
            for i in 0..4000 {
                let out = slicer.process_sample(None);
                if i > 500 {
                    sum += out[0] * out[0];
                }
            }
            (sum / 3500.0).sqrt()
        };

        let dry = measure_rms(0.0);
        let lp = measure_rms(-0.85);
        assert!(
            lp < dry * 0.25,
            "expected LP to attenuate 6kHz: dry={dry} lp={lp}"
        );
    }

    #[test]
    fn through_zero_scratch_reverses_cursor_smoothly_and_akai_stretch_extends_slice() {
        let mut slicer = SampleSlicer::new(48_000.0);
        assert!(slicer.load_stereo(make_tone_break(48_000, 220.0), 48_000.0));
        assert!(slicer.set_equal_slices(4));

        // Start slice 1 (0.25..0.50), let it advance, then engage scratch at -1.5x
        slicer.event(EventKind::NoteOn {
            channel: 0,
            note: 61,
            velocity: 127,
        });
        for _ in 0..2000 {
            let _ = slicer.process_sample(None);
        }
        let before = slicer.meter(0).unwrap();
        assert!(slicer.set_parameter(PARAM_SCRATCH_ENGAGE, 1.0));
        assert!(slicer.set_parameter(PARAM_SCRATCH_VEL, -1.5));
        let mut peak = 0.0f32;
        for _ in 0..2500 {
            let out = slicer.process_sample(None);
            peak = peak.max(out[0].abs());
        }
        let after = slicer.meter(0).unwrap();
        assert!(
            after < before,
            "expected negative scratch velocity to move backward: {before} -> {after}"
        );
        assert!(peak > 0.2, "expected audible scratch audio, got {peak}");

        // Disengage scratch and verify Akai stretch=0.5 extends slice playback cleanly
        assert!(slicer.set_parameter(PARAM_SCRATCH_ENGAGE, 0.0));
        assert!(slicer.set_parameter(PARAM_STRETCH, 0.5));
        slicer.event(EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 127,
        });
        // Normal slice 0 is 12,000 frames; at stretch=0.5 it should still be active at frame 15,000!
        for _ in 0..15_000 {
            let _ = slicer.process_sample(None);
        }
        assert_eq!(slicer.meter(2), Some(1.0));
    }

    #[test]
    fn all_five_stretch_modes_render_finite_audible_audio() {
        for mode in 0..=4 {
            let mut slicer = SampleSlicer::new(48_000.0);
            assert!(slicer.load_stereo(make_tone_break(48_000, 260.0), 48_000.0));
            assert!(slicer.set_equal_slices(4));
            assert!(slicer.set_parameter(PARAM_STRETCH, 0.5));
            assert!(slicer.set_parameter(PARAM_STRETCH_MODE, mode as f32));
            assert_eq!(
                slicer.target_parameter(PARAM_STRETCH_MODE),
                Some(mode as f32)
            );
            slicer.event(EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            });
            let mut peak = 0.0f32;
            for _ in 0..10_000 {
                let [l, r] = slicer.process_sample(None);
                assert!(
                    l.is_finite() && r.is_finite(),
                    "mode {mode} produced non-finite"
                );
                peak = peak.max(l.abs()).max(r.abs());
            }
            assert!(peak > 0.15, "mode {mode} produced silent output: {peak}");
        }
    }

    #[test]
    fn longer_release_produces_longer_audible_tail_past_slice_end() {
        // 16 equal slices on a 1.6s 48kHz tone => each slice is 4,800 frames (100 ms).
        let measure = |release_ms: f32| -> (f32, f32, f32) {
            let mut slicer = SampleSlicer::new(48_000.0);
            assert!(slicer.load_stereo(make_tone_break(76_800, 330.0), 48_000.0));
            assert!(slicer.set_equal_slices(16));
            assert!(slicer.set_all_slices_sculpt(0.0, 1.0, release_ms, 1.0, 0.0, 1.0));
            slicer.event(EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            });
            let mut body_sq = 0.0f32;
            let mut tail_sq = 0.0f32;
            let mut body_n = 0usize;
            let mut tail_n = 0usize;
            for i in 0..12_000 {
                let [l, _] = slicer.process_sample(None);
                if (480..4_500).contains(&i) {
                    body_sq += l * l;
                    body_n += 1;
                } else if (6_000..9_600).contains(&i) {
                    tail_sq += l * l;
                    tail_n += 1;
                }
            }
            let body_rms = (body_sq / body_n as f32).sqrt();
            let tail_rms = (tail_sq / tail_n as f32).sqrt();
            let active_after_250ms = slicer.meter(2).unwrap_or(0.0);
            (body_rms, tail_rms, active_after_250ms)
        };

        let (short_body, short_tail, short_active) = measure(5.0);
        let (long_body, long_tail, long_active) = measure(250.0);

        // Long release must NOT attenuate the slice body!
        assert!(
            (long_body - short_body).abs() < 0.02,
            "long release attenuated slice body: short={short_body} long={long_body}"
        );
        // Short release (5 ms) must already be completely silent 25..100 ms past slice end.
        assert!(
            short_tail < 1e-4 && short_active == 0.0,
            "short release did not end cleanly: tail={short_tail} active={short_active}"
        );
        // Long release (250 ms) must ring strongly past slice end and still be active at 250 ms total (150 ms into tail).
        assert!(
            long_tail > 0.25 && long_active == 1.0,
            "long release did not sustain tail past slice end: tail={long_tail} active={long_active}"
        );
    }

    #[test]
    fn loop_slice_loops_single_full_buffer_slice_continuously() {
        let mut slicer = SampleSlicer::new(48_000.0);
        assert!(slicer.load_stereo(make_tone_break(1024, 440.0), 48_000.0));
        assert!(slicer.set_equal_slices(1)); // single slice [0.0, 1.0]
        assert!(slicer.set_parameter(PARAM_LOOP_SLICE, 1.0));
        slicer.event(EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 127,
        });
        // Process 4x buffer length (4096 samples): voice must keep looping, never idle!
        let mut tail_peak = 0.0f32;
        for i in 0..4096 {
            let [l, _] = slicer.process_sample(None);
            if i >= 3072 {
                tail_peak = tail_peak.max(l.abs());
            }
        }
        assert!(
            tail_peak > 0.2 && slicer.meter(2).unwrap_or(0.0) == 1.0,
            "loopSlice=1 on [0,1] slice died instead of looping: tail_peak={tail_peak} active={:?}",
            slicer.meter(2)
        );
    }
    #[test]
    fn cubic_hermite_is_exact_at_integers_and_on_linear_ramps() {
        let frames = 64usize;
        let max_idx = frames - 1;
        let mut pcm = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let v = i as f32 * 0.5;
            pcm.push(v);
            pcm.push(-v);
        }
        for i in 0..frames {
            let (l, r) = SampleSlicer::read_cubic(&pcm, max_idx, i as f64);
            assert_eq!(l, i as f32 * 0.5);
            assert_eq!(r, -(i as f32 * 0.5));
        }
        for step in 0..300 {
            let pos = step as f64 * 0.21;
            let expected = pos.clamp(0.0, max_idx as f64) as f32 * 0.5;
            let (l, r) = SampleSlicer::read_cubic(&pcm, max_idx, pos);
            assert!(
                (l - expected).abs() < 1e-4 && (r + expected).abs() < 1e-4,
                "pos={pos}: got ({l}, {r}), expected ({expected}, {})",
                -expected
            );
        }
    }

    #[test]
    fn cubic_hermite_handles_one_and_two_sample_buffers_safely() {
        let one = [0.5_f32, -0.25];
        for pos in [-2.0, 0.0, 0.25, 0.5, 1.0, 2.0] {
            let (l, r) = SampleSlicer::read_cubic(&one, 0, pos);
            assert!(l.is_finite() && r.is_finite());
        }
        assert_eq!(SampleSlicer::read_cubic(&one, 0, 0.0), (0.5, -0.25));

        let two = [0.25_f32, -0.25, 0.75, -0.75];
        for pos in [-1.0, 0.0, 0.5, 1.0, 1.25, 2.0] {
            let (l, r) = SampleSlicer::read_cubic(&two, 1, pos);
            assert!(l.is_finite() && r.is_finite());
        }
        assert_eq!(SampleSlicer::read_cubic(&two, 1, 0.0), (0.25, -0.25));
        assert_eq!(SampleSlicer::read_cubic(&two, 1, 1.0), (0.75, -0.75));
    }

    #[test]
    fn cubic_hermite_beats_linear_on_fractional_high_frequency_sine() {
        let frames = 1024usize;
        let max_idx = frames - 1;
        let freq = 0.17_f32;
        let mut pcm = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let v = (std::f32::consts::TAU * freq * i as f32).sin();
            pcm.push(v);
            pcm.push(v);
        }
        let mut cubic_sq = 0.0_f64;
        let mut linear_sq = 0.0_f64;
        let mut count = 0usize;
        let mut pos = 4.0_f64;
        while pos < (frames - 5) as f64 {
            let frac = (pos - pos.floor()) as f32;
            let i0 = pos.floor() as usize;
            let expected = (std::f32::consts::TAU * freq * pos as f32).sin();
            let (cubic, _) = SampleSlicer::read_cubic(&pcm, max_idx, pos);
            let linear = pcm[i0 * 2] * (1.0 - frac) + pcm[(i0 + 1) * 2] * frac;
            cubic_sq += f64::from((cubic - expected).powi(2));
            linear_sq += f64::from((linear - expected).powi(2));
            count += 1;
            pos += 0.37;
        }
        let cubic_rms = (cubic_sq / count as f64).sqrt();
        let linear_rms = (linear_sq / count as f64).sqrt();
        assert!(linear_rms > 1e-3);
        assert!(
            cubic_rms < linear_rms * 0.5,
            "cubic RMS {cubic_rms} should be significantly below linear RMS {linear_rms}"
        );
    }

    #[test]
    fn cubic_hermite_slice_playback_never_leaks_across_adjacent_slice_boundary() {
        let frames = 256usize;
        let cut = 128usize;
        let mut pcm = vec![0.0_f32; frames * 2];
        // Slice 0 (frames 0..128) is pure silence; slice 1 starts with a full-scale transient.
        for i in cut..frames {
            pcm[i * 2] = 1.0;
            pcm[i * 2 + 1] = -1.0;
        }
        let mut slicer = SampleSlicer::new(48_000.0);
        assert!(slicer.load_stereo(pcm, 48_000.0));
        assert!(slicer.set_equal_slices(2));
        assert!(slicer.set_parameter(PARAM_SPEED, 0.73));
        assert!(slicer.set_parameter(PARAM_ATTACK_MS, 0.0));

        // 1. One-shot active playback right up to the slice cut (before release tail crosses cut).
        slicer.event(EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 127,
        });
        let mut max_abs = 0.0_f32;
        let mut active_samples = 0usize;
        while matches!(
            slicer.voices[0].stage,
            VoiceStage::Attack | VoiceStage::Play
        ) {
            let [l, r] = slicer.process_sample(None);
            max_abs = max_abs.max(l.abs()).max(r.abs());
            active_samples += 1;
            assert!(active_samples < 400);
        }
        assert!(active_samples >= 170);
        assert_eq!(
            max_abs, 0.0,
            "silent slice 0 leaked audio from slice 1 transient during active playback: max_abs={max_abs}"
        );

        // 2. Looping slice 0 across multiple cycles at fractional speed must stay strictly silent.
        slicer.reset();
        assert!(slicer.set_parameter(PARAM_LOOP_SLICE, 1.0));
        slicer.event(EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 127,
        });
        let mut loop_max = 0.0_f32;
        for _ in 0..400 {
            let [l, r] = slicer.process_sample(None);
            loop_max = loop_max.max(l.abs()).max(r.abs());
        }
        assert_eq!(
            loop_max, 0.0,
            "looping silent slice 0 leaked audio from slice 1 transient: loop_max={loop_max}"
        );
    }
}
