//! Shared-ring multi-track varispeed tape deck, retrospective looper, and
//! sample-accurate 8-step Beat Shuffle matrix.
//!
//! Designed for both native and WebAssembly targets:
//! - One shared `CaptureRing` (authored capacity prepared off the audio callback,
//!   e.g. 30s stereo ~11 MB) feeds N independent loop/stem tracks without per-layer
//!   ring duplication.
//! - Uses `loop_layer::CaptureRing` (2-level peak pyramid for flicker-free 9-strip
//!   compressing capture planes) and `looper_control::infer_tempo` for First Loop.
//! - Zero heap allocation inside `process()`; tracks allocate/swap storage only
//!   during off-callback preparation or explicit load/commit commands.

use manifold_pack_looper::loop_layer::CaptureRing;
use manifold_pack_looper::looper_control::infer_tempo;
use std::f64::consts::TAU;

/// Compressing capture plane strip edges in bars (16 bars down to 1/16 bar).
pub const CAPTURE_STRIP_BARS: [f32; 9] = [16.0, 8.0, 4.0, 2.0, 1.0, 0.5, 0.25, 0.125, 0.0625];
pub const CAPTURE_STRIP_PREV: [f32; 9] = [8.0, 4.0, 2.0, 1.0, 0.5, 0.25, 0.125, 0.0625, 0.0];
pub const MATRIX_STEPS: usize = 8;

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

/// Read a stereo tape track at a fractional looping position using 4-point
/// Catmull-Rom interpolation with periodic wrap-around taps.
#[inline]
fn read_track_cubic(left: &[f32], right: &[f32], pos: f64) -> (f32, f32) {
    let len = left.len().min(right.len());
    if len == 0 {
        return (0.0, 0.0);
    }
    let wrapped = pos.rem_euclid(len as f64);
    let i1 = (wrapped as usize).min(len - 1);
    let frac = (wrapped - wrapped.floor()) as f32;
    let i0 = if i1 == 0 { len - 1 } else { i1 - 1 };
    let i2 = if i1 + 1 == len { 0 } else { i1 + 1 };
    let i3 = if i2 + 1 == len { 0 } else { i2 + 1 };
    (
        catmull_rom(left[i0], left[i1], left[i2], left[i3], frac),
        catmull_rom(right[i0], right[i1], right[i2], right[i3], frac),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureSource {
    External,
    Track(usize),
}

#[derive(Clone, Debug)]
pub struct ShuffleMatrix {
    pub step_beats: f32,
    pub shuffle_on: [bool; MATRIX_STEPS],
    pub shuffle_map: [u8; MATRIX_STEPS],
    pub repeat_on: [bool; MATRIX_STEPS],
    pub rev_on: [bool; MATRIX_STEPS],
    pub warp_on: [bool; MATRIX_STEPS],
}

impl Default for ShuffleMatrix {
    fn default() -> Self {
        Self {
            step_beats: 0.5,
            shuffle_on: [false; MATRIX_STEPS],
            shuffle_map: [0, 1, 2, 3, 4, 5, 6, 7],
            repeat_on: [false; MATRIX_STEPS],
            rev_on: [false; MATRIX_STEPS],
            warp_on: [false; MATRIX_STEPS],
        }
    }
}

pub struct TapeTrack {
    left: Vec<f32>,
    right: Vec<f32>,
    gain: f32,
    target_gain: f32,
    bars: f32,
    rms_acc: f32,
    rms_samples: u32,
    rms_last: f32,
    last_pos_norm: f32,
}

impl TapeTrack {
    fn with_capacity(cap_frames: usize) -> Self {
        Self {
            left: Vec::with_capacity(cap_frames),
            right: Vec::with_capacity(cap_frames),
            gain: 1.0,
            target_gain: 1.0,
            bars: 0.0,
            rms_acc: 0.0,
            rms_samples: 0,
            rms_last: 0.0,
            last_pos_norm: 0.0,
        }
    }

    pub fn len(&self) -> usize {
        self.left.len()
    }

    pub fn is_empty(&self) -> bool {
        self.left.is_empty()
    }

    pub fn bars(&self) -> f32 {
        self.bars
    }

    pub fn rms(&self) -> f32 {
        self.rms_last
    }

    pub fn pos_norm(&self) -> f32 {
        self.last_pos_norm
    }

    pub fn left(&self) -> &[f32] {
        &self.left
    }

    pub fn right(&self) -> &[f32] {
        &self.right
    }

    pub fn write_peaks(&self, out: &mut [f32]) {
        if out.is_empty() {
            return;
        }
        let len = self.left.len();
        if len == 0 {
            out.fill(0.0);
            return;
        }
        let bins = out.len();
        let step = len as f64 / bins as f64;
        for (b, slot) in out.iter_mut().enumerate() {
            let s0 = (b as f64 * step).floor() as usize;
            let s1 = (((b + 1) as f64 * step).floor() as usize)
                .max(s0 + 1)
                .min(len);
            let stride = ((s1 - s0) / 32).max(1);
            let mut mx = 0.0_f32;
            let mut i = s0;
            while i < s1 {
                let a = self.left[i].abs().max(self.right[i].abs());
                if a > mx {
                    mx = a;
                }
                i += stride;
            }
            *slot = mx.min(1.0);
        }
    }
}

pub struct TapeDeck {
    sample_rate: f32,
    ring: CaptureRing,
    tracks: Vec<TapeTrack>,
    master_length: usize,
    pos: f64,
    vel: f32,
    acceleration: f32,
    braking: f32,
    scrub_response: f32,
    target_vel: f32,
    effective_vel: f32,
    speed_setting: f32,
    playing: bool,
    scrubbing: bool,
    scrub_vel: f32,
    wow_phase: f64,
    wow_amt: f32,

    bpm: f32,
    base_bpm: f32,
    tempo_ratio: f32,
    matrix: ShuffleMatrix,
    last_step_idx: isize,
    current_step_idx: usize,
    step_xfade: f32,
    prev_out_l: f32,
    prev_out_r: f32,

    capture_source: CaptureSource,
    total_frames: u64,
    first_loop_active: bool,
    first_loop_start_frame: u64,
    commit_scratch_l: Vec<f32>,
    commit_scratch_r: Vec<f32>,
}

impl TapeDeck {
    /// Prepare a shared-ring tape deck with authored capture duration and track count.
    /// No arbitrary track or duration cap; storage is prepared once up front.
    pub fn new(sample_rate: f32, capture_seconds: f32, track_count: usize) -> Self {
        let sr = if sample_rate.is_finite() {
            sample_rate.clamp(8_000.0, 192_000.0)
        } else {
            48_000.0
        };
        // Preserve the original 48 kHz flywheel poles in seconds. Keep the
        // authored f32 coefficients unchanged at the reference rate.
        let response = |step: f32| {
            if sr == 48_000.0 {
                step
            } else {
                (1.0 - (1.0 - f64::from(step)).powf(48_000.0 / f64::from(sr))) as f32
            }
        };
        let secs = if capture_seconds.is_finite() {
            capture_seconds.max(1.0)
        } else {
            30.0
        };
        let cap_frames = ((sr * secs).ceil() as usize).max(1024);
        let tracks = (0..track_count.max(1))
            .map(|_| TapeTrack::with_capacity(cap_frames))
            .collect();
        Self {
            sample_rate: sr,
            ring: CaptureRing::new(cap_frames),
            tracks,
            master_length: 0,
            pos: 0.0,
            vel: 0.0,
            acceleration: response(0.0045),
            braking: response(0.0022),
            scrub_response: response(0.18),
            target_vel: 0.0,
            effective_vel: 0.0,
            speed_setting: 1.0,
            playing: false,
            scrubbing: false,
            scrub_vel: 0.0,
            wow_phase: 0.0,
            wow_amt: 0.0022,
            bpm: 110.0,
            base_bpm: 110.0,
            tempo_ratio: 1.0,
            matrix: ShuffleMatrix::default(),
            last_step_idx: -1,
            current_step_idx: 0,
            step_xfade: 1.0,
            prev_out_l: 0.0,
            prev_out_r: 0.0,
            capture_source: CaptureSource::External,
            total_frames: 0,
            first_loop_active: false,
            first_loop_start_frame: 0,
            commit_scratch_l: vec![0.0_f32; cap_frames],
            commit_scratch_r: vec![0.0_f32; cap_frames],
        }
    }

    /// Rewind signal history in place. Keep the loaded reel, matrix, playback
    /// intent, source routing and accepted controls. Discard uncommitted input.
    pub(crate) fn reset_processing(&mut self) {
        self.ring.clear();
        self.total_frames = 0;
        self.first_loop_active = false;
        self.first_loop_start_frame = 0;
        self.pos = 0.0;
        self.vel = 0.0;
        self.effective_vel = 0.0;
        self.scrubbing = false;
        self.scrub_vel = 0.0;
        self.target_vel = if self.playing {
            self.speed_setting
        } else {
            0.0
        };
        self.wow_phase = 0.0;
        self.last_step_idx = -1;
        self.current_step_idx = 0;
        self.step_xfade = 1.0;
        self.prev_out_l = 0.0;
        self.prev_out_r = 0.0;
        for track in &mut self.tracks {
            track.gain = track.target_gain;
            track.rms_acc = 0.0;
            track.rms_samples = 0;
            track.rms_last = 0.0;
            track.last_pos_norm = 0.0;
        }
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    pub fn track(&self, index: usize) -> Option<&TapeTrack> {
        self.tracks.get(index)
    }

    pub fn bpm(&self) -> f32 {
        self.bpm
    }

    pub fn playing(&self) -> bool {
        self.playing
    }

    pub fn velocity(&self) -> f32 {
        self.effective_vel
    }

    pub fn step_index(&self) -> usize {
        self.current_step_idx
    }

    pub fn pos_norm(&self) -> f32 {
        if self.master_length == 0 {
            0.0
        } else {
            (self.pos.rem_euclid(self.master_length as f64) / self.master_length as f64) as f32
        }
    }

    pub fn first_loop_seconds(&self) -> f32 {
        if !self.first_loop_active {
            0.0
        } else {
            self.total_frames
                .saturating_sub(self.first_loop_start_frame) as f32
                / self.sample_rate
        }
    }

    /// Replace a track's stereo PCM buffer (off-callback load).
    pub fn load_track(
        &mut self,
        index: usize,
        left: Vec<f32>,
        right: Vec<f32>,
        bars: f32,
        gain: f32,
    ) -> bool {
        let Some(track) = self.tracks.get_mut(index) else {
            return false;
        };
        let len = left.len().min(right.len());
        track.left = left;
        track.right = right;
        track.left.truncate(len);
        track.right.truncate(len);
        track.bars = if len > 0 { bars.max(0.0625) } else { 0.0 };
        let g = gain.clamp(0.0, 1.25);
        track.gain = g;
        track.target_gain = g;
        track.rms_last = 0.0;
        track.last_pos_norm = 0.0;
        self.recompute_master_length();
        true
    }

    pub fn finish_reel_load(&mut self, bpm: f32, autoplay: bool) {
        let clamped = if bpm.is_finite() {
            bpm.clamp(40.0, 240.0)
        } else {
            110.0
        };
        self.bpm = clamped;
        self.base_bpm = clamped;
        self.tempo_ratio = 1.0;
        self.pos = 0.0;
        self.recompute_master_length();
        if autoplay && self.master_length > 0 {
            self.playing = true;
            self.target_vel = self.speed_setting;
        }
    }

    pub fn clear_track(&mut self, index: usize) -> bool {
        let Some(track) = self.tracks.get_mut(index) else {
            return false;
        };
        track.left.clear();
        track.right.clear();
        track.bars = 0.0;
        track.rms_last = 0.0;
        track.last_pos_norm = 0.0;
        self.recompute_master_length();
        true
    }

    pub fn clear_all(&mut self, bpm: f32) {
        for track in &mut self.tracks {
            track.left.clear();
            track.right.clear();
            track.bars = 0.0;
            track.rms_last = 0.0;
            track.last_pos_norm = 0.0;
        }
        self.master_length = 0;
        self.pos = 0.0;
        self.playing = false;
        self.vel = 0.0;
        self.target_vel = 0.0;
        self.effective_vel = 0.0;
        let clamped = if bpm.is_finite() {
            bpm.clamp(40.0, 240.0)
        } else {
            110.0
        };
        self.bpm = clamped;
        self.base_bpm = clamped;
        self.tempo_ratio = 1.0;
    }

    pub fn play(&mut self) {
        self.playing = true;
        self.target_vel = self.speed_setting;
    }

    pub fn pause(&mut self) {
        self.playing = false;
        self.target_vel = 0.0;
    }

    pub fn set_speed(&mut self, speed: f32) {
        if !speed.is_finite() {
            return;
        }
        self.speed_setting = speed.clamp(-2.0, 2.0);
        if self.playing {
            self.target_vel = self.speed_setting;
        }
    }

    pub fn set_bpm(&mut self, bpm: f32, tape_linked: bool) {
        if !bpm.is_finite() {
            return;
        }
        let next = bpm.clamp(40.0, 240.0);
        self.bpm = next;
        self.tempo_ratio = if tape_linked && self.base_bpm > 0.0 {
            next / self.base_bpm
        } else {
            1.0
        };
    }

    pub fn set_track_gain(&mut self, index: usize, gain: f32) {
        if !gain.is_finite() {
            return;
        }
        if let Some(track) = self.tracks.get_mut(index) {
            track.target_gain = gain.clamp(0.0, 1.25);
        }
    }

    pub fn set_capture_source(&mut self, source: CaptureSource) {
        self.capture_source = source;
    }

    pub fn scrub_start(&mut self) {
        self.scrubbing = true;
        self.scrub_vel = self.vel;
    }

    pub fn scrub_velocity(&mut self, velocity: f32) {
        if velocity.is_finite() {
            self.scrub_vel = velocity.clamp(-4.0, 4.0);
        }
    }

    pub fn scrub_end(&mut self, release_velocity: Option<f32>) {
        self.scrubbing = false;
        if let Some(rv) = release_velocity
            && rv.is_finite()
        {
            self.vel = rv.clamp(-4.0, 4.0);
        }
        self.target_vel = if self.playing {
            self.speed_setting
        } else {
            0.0
        };
    }

    pub fn matrix_mut(&mut self) -> &mut ShuffleMatrix {
        &mut self.matrix
    }

    pub fn first_loop_start(&mut self) {
        self.first_loop_active = true;
        self.first_loop_start_frame = self.total_frames;
    }

    /// Stop First Loop, infer tempo with Manifold's `infer_tempo`, and commit
    /// the captured take from the shared retrospective ring to `track_index`.
    pub fn first_loop_stop(&mut self, track_index: usize, target_bpm: f32) -> Option<(f32, f32)> {
        if !self.first_loop_active {
            return None;
        }
        self.first_loop_active = false;
        let cap = self.ring.capacity().saturating_sub(64).max(2048);
        let elapsed = self
            .total_frames
            .saturating_sub(self.first_loop_start_frame)
            .clamp(2048, cap as u64) as usize;
        let inferred = infer_tempo(elapsed as f32, self.sample_rate, target_bpm.max(40.0))?;
        self.bpm = inferred.tempo;
        self.base_bpm = inferred.tempo;
        self.tempo_ratio = 1.0;
        self.commit_from_ring(track_index, elapsed, inferred.bars, false, true)?;
        Some((inferred.tempo, inferred.bars))
    }

    /// Commit `bars` from the shared rolling capture ring into `track_index` (replace or overdub).
    pub fn commit_bars(&mut self, track_index: usize, bars: f32, overdub: bool) -> Option<f32> {
        let clamped_bars = bars.clamp(0.0625, 16.0);
        let spb = (self.sample_rate as f64 * 240.0) / self.bpm.max(40.0) as f64;
        let max_frames = self.ring.capacity().saturating_sub(64).max(1024);
        let frames = (clamped_bars as f64 * spb)
            .round()
            .clamp(1024.0, max_frames as f64) as usize;
        self.commit_from_ring(track_index, frames, clamped_bars, overdub, false)?;
        Some(self.tracks[track_index].bars)
    }

    fn commit_from_ring(
        &mut self,
        track_index: usize,
        frames: usize,
        bars: f32,
        overdub: bool,
        is_first_loop: bool,
    ) -> Option<()> {
        if track_index >= self.tracks.len() {
            return None;
        }
        let cap = self.ring.capacity();
        let avail = frames
            .min(cap.saturating_sub(1))
            .min(self.commit_scratch_l.len())
            .max(1);
        // CaptureRing::clear resets the cursors without touching PCM. Pad a
        // short capture on the left so no pre-reset samples leak into a take.
        let padding = avail.saturating_sub(self.ring.captured());
        self.commit_scratch_l[..padding].fill(0.0);
        self.commit_scratch_r[..padding].fill(0.0);
        let start = self.ring.start_of_recent(avail);
        for i in padding..avail {
            let p = (start + i) % cap;
            self.commit_scratch_l[i] = self.ring.sample(p, 0);
            self.commit_scratch_r[i] = self.ring.sample(p, 1);
        }

        // Crisp <=4ms (192-sample @ 48kHz) de-click seam crossfade so short 1/16th beats stay punchy
        let fade = (avail / 24).min(192);
        for i in 0..fade {
            let w = i as f32 / fade as f32;
            let tail = avail - fade + i;
            self.commit_scratch_l[i] =
                self.commit_scratch_l[i] * w + self.commit_scratch_l[tail] * (1.0 - w);
            self.commit_scratch_r[i] =
                self.commit_scratch_r[i] * w + self.commit_scratch_r[tail] * (1.0 - w);
            self.commit_scratch_l[tail] *= w;
            self.commit_scratch_r[tail] *= w;
        }

        let track = &mut self.tracks[track_index];
        let new_l = &self.commit_scratch_l[..avail];
        let new_r = &self.commit_scratch_r[..avail];
        if overdub && !track.is_empty() {
            let old_len = track.len();
            let max_cap = track.left.capacity().min(track.right.capacity());
            let out_len = old_len.max(avail).min(max_cap).max(old_len);
            if out_len > old_len {
                track.left.resize(out_len, 0.0);
                track.right.resize(out_len, 0.0);
                for i in old_len..out_len {
                    track.left[i] = track.left[i % old_len];
                    track.right[i] = track.right[i % old_len];
                }
            }
            for i in 0..out_len {
                track.left[i] = (track.left[i] + new_l[i % avail]).clamp(-0.98, 0.98);
                track.right[i] = (track.right[i] + new_r[i % avail]).clamp(-0.98, 0.98);
            }
            track.bars = track.bars.max(bars);
        } else {
            let max_cap = track.left.capacity().min(track.right.capacity());
            let write_len = avail.min(max_cap);
            track.left.clear();
            track.right.clear();
            track.left.extend_from_slice(&new_l[..write_len]);
            track.right.extend_from_slice(&new_r[..write_len]);
            track.bars = bars;
        }
        track.target_gain = 1.0;
        track.gain = 1.0;

        self.recompute_master_length();
        if is_first_loop || !self.playing {
            self.pos = 0.0;
            self.playing = true;
            if self.speed_setting == 0.0 {
                self.speed_setting = 1.0;
            }
            self.target_vel = self.speed_setting;
            self.vel = self.speed_setting;
        }
        Some(())
    }

    fn recompute_master_length(&mut self) {
        self.master_length = self.tracks.iter().map(TapeTrack::len).max().unwrap_or(0);
    }

    /// Fill `9 * bins` peak values for the compressing logarithmic capture plane
    /// (`[16, 8, 4, 2, 1, 1/2, 1/4, 1/8, 1/16]` bars) using `CaptureRing`'s
    /// 2-level peak pyramid so zero transients are dropped and zero flicker occurs.
    pub fn fill_capture_strips(&self, bins: usize, out: &mut [f32]) {
        if bins == 0 || out.len() < CAPTURE_STRIP_BARS.len() * bins {
            return;
        }
        let spb = (self.sample_rate as f64 * 240.0) / self.bpm.max(40.0) as f64;
        let captured = self.ring.captured();
        for s in 0..CAPTURE_STRIP_BARS.len() {
            let prev_frames = (CAPTURE_STRIP_PREV[s] as f64 * spb).floor() as usize;
            let curr_frames = (CAPTURE_STRIP_BARS[s] as f64 * spb).floor() as usize;
            let span = curr_frames.saturating_sub(prev_frames).max(1);
            let base = s * bins;
            for b in 0..bins {
                let age_hi =
                    prev_frames + ((bins - b) as f64 / bins as f64 * span as f64).ceil() as usize;
                let age_lo = prev_frames
                    + ((bins - b - 1) as f64 / bins as f64 * span as f64).floor() as usize;
                let peak = if age_lo >= captured {
                    0.0
                } else {
                    self.ring.peak(age_lo, age_hi.max(age_lo + 1))
                };
                out[base + b] = peak;
            }
        }
    }

    /// Process one audio block (planar stereo f32). Zero allocations, zero locks.
    pub fn process(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let n = out_l.len().min(out_r.len()).min(in_l.len()).min(in_r.len());

        let sr = self.sample_rate as f64;
        let spb = (sr * 60.0) / self.bpm.max(40.0) as f64;
        let step_len = (spb * self.matrix.step_beats.max(0.125) as f64).max(128.0);
        let bar_len = step_len * MATRIX_STEPS as f64;
        let has_audio = self.master_length > 0;

        for i in 0..n {
            // 1. Flywheel / capstan velocity inertia + analog wow
            if self.scrubbing {
                self.vel += (self.scrub_vel - self.vel) * self.scrub_response;
            } else {
                let rate = if self.vel.abs() > self.target_vel.abs() {
                    self.braking
                } else {
                    self.acceleration
                };
                self.vel += (self.target_vel - self.vel) * rate;
                if !self.playing && self.vel.abs() < 0.002 {
                    self.vel = 0.0;
                }
            }

            self.wow_phase += (TAU * 0.52) / sr;
            if self.wow_phase > TAU {
                self.wow_phase -= TAU;
            }
            let wow = if self.vel.abs() > 0.02 {
                (self.wow_phase.sin() as f32) * self.wow_amt
            } else {
                0.0
            };
            let eff_vel = (self.vel + wow) * self.tempo_ratio;
            self.effective_vel = eff_vel;

            let mut mix_l = 0.0_f32;
            let mut mix_r = 0.0_f32;
            let mut cap_l = in_l[i];
            let mut cap_r = in_r[i];

            if has_audio {
                let step_raw = (self.pos / step_len).floor() as i64;
                let step_idx = step_raw.rem_euclid(MATRIX_STEPS as i64) as usize;
                let bar_start = (self.pos / bar_len).floor() * bar_len;
                let in_step = self.pos - step_raw as f64 * step_len;

                if step_idx as isize != self.last_step_idx {
                    self.last_step_idx = step_idx as isize;
                    self.step_xfade = 0.0;
                }
                self.current_step_idx = step_idx;

                let mut read_base = self.pos;
                if self.matrix.shuffle_on[step_idx] {
                    let target_slot = (self.matrix.shuffle_map[step_idx] as usize) % MATRIX_STEPS;
                    read_base = bar_start + target_slot as f64 * step_len + in_step;
                }
                if self.matrix.repeat_on[step_idx] {
                    let sub_len = (step_len * 0.25).max(64.0);
                    let sub_off = in_step.rem_euclid(sub_len);
                    let src_slot = if self.matrix.shuffle_on[step_idx] {
                        (self.matrix.shuffle_map[step_idx] as usize) % MATRIX_STEPS
                    } else {
                        step_idx
                    };
                    read_base = bar_start + src_slot as f64 * step_len + sub_off;
                }
                if self.matrix.rev_on[step_idx] {
                    let slot = if self.matrix.shuffle_on[step_idx] {
                        (self.matrix.shuffle_map[step_idx] as usize) % MATRIX_STEPS
                    } else {
                        step_idx
                    };
                    read_base = bar_start + (slot + 1) as f64 * step_len - in_step;
                }

                let active_playback = self.vel.abs() > 0.0025;
                for (t_idx, tr) in self.tracks.iter_mut().enumerate() {
                    tr.gain += (tr.target_gain - tr.gain) * 0.005;
                    let t_len = tr.left.len();
                    if t_len == 0 {
                        tr.last_pos_norm = 0.0;
                        continue;
                    }
                    let t_len_f = t_len as f64;
                    let t_pos = read_base.rem_euclid(t_len_f);
                    tr.last_pos_norm = (t_pos / t_len_f) as f32;
                    let (raw_l, raw_r) = read_track_cubic(&tr.left, &tr.right, t_pos);

                    let sl = raw_l * tr.gain;
                    let sr_s = raw_r * tr.gain;

                    if active_playback {
                        mix_l += sl;
                        mix_r += sr_s;
                        tr.rms_acc += 0.5 * (sl * sl + sr_s * sr_s);
                    }
                    tr.rms_samples += 1;

                    if self.capture_source == CaptureSource::Track(t_idx) {
                        cap_l = sl;
                        cap_r = sr_s;
                    }
                }

                // 3ms step-boundary crossfade to keep Beat Shuffle cuts click-free
                if self.step_xfade < 1.0 {
                    self.step_xfade = (self.step_xfade + 0.008).min(1.0);
                    mix_l = self.prev_out_l * (1.0 - self.step_xfade) + mix_l * self.step_xfade;
                    mix_r = self.prev_out_r * (1.0 - self.step_xfade) + mix_r * self.step_xfade;
                }
                self.prev_out_l = mix_l;
                self.prev_out_r = mix_r;

                self.pos = (self.pos + eff_vel as f64).rem_euclid(self.master_length as f64);
            }

            // Record selected source into the shared 2-level peak pyramid capture ring
            self.ring.write(cap_l, cap_r);
            self.total_frames += 1;

            out_l[i] = mix_l;
            out_r[i] = mix_r;
        }

        // Update smoothed per-track RMS meters once per block
        for tr in &mut self.tracks {
            if tr.rms_samples >= 512 {
                let rms = (tr.rms_acc / tr.rms_samples as f32).sqrt() * 2.8;
                tr.rms_last = rms.min(1.0);
                tr.rms_acc = 0.0;
                tr.rms_samples = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn advance(deck: &mut TapeDeck, mut frames: usize) -> f32 {
        let silent = [0.0; 127];
        let mut left = silent;
        let mut right = silent;
        while frames > 0 {
            let n = frames.min(silent.len());
            deck.process([&silent, &silent], [&mut left[..n], &mut right[..n]]);
            frames -= n;
        }
        deck.velocity()
    }

    #[test]
    fn transport_retains_the_48k_flywheel_trajectory() {
        let mut deck = TapeDeck::new(48_000.0, 1.0, 1);
        deck.wow_amt = 0.0;
        let mut expected = 0.0_f32;
        for (stage, target, rate, frames) in [
            (0, 1.0_f32, 0.0045_f32, 960),
            (1, -1.0, 0.0045, 480),
            (2, 0.0, 0.0022, 500),
            (3, 1.5, 0.18, 64),
        ] {
            match stage {
                0 => deck.play(),
                1 => deck.set_speed(target),
                2 => deck.pause(),
                _ => {
                    deck.scrub_start();
                    deck.scrub_velocity(target);
                }
            }
            for _ in 0..frames {
                expected += (target - expected) * rate;
                assert_eq!(advance(&mut deck, 1), expected);
            }
        }
    }

    #[test]
    fn transport_follows_wall_time_through_start_reversal_braking_and_scrub() {
        for sr in [8_000_u32, 44_100, 48_000, 96_000, 192_000] {
            let mut deck = TapeDeck::new(sr as f32, 1.0, 1);
            deck.wow_amt = 0.0;
            let mut expected = 0.0_f64;
            let mut check = |deck: &mut TapeDeck, frames: u32, target: f64, rate: f64| {
                // Integrate the original 48 kHz pole over the actual elapsed time.
                let steps = frames as f64 * 48_000.0 / sr as f64;
                expected = target + (expected - target) * (1.0 - rate).powf(steps);
                let got = advance(deck, frames as usize);
                assert!(
                    (got as f64 - expected).abs() < 1e-5,
                    "{sr} Hz, target {target}, got {got}, expected {expected}"
                );
            };
            deck.play();
            check(&mut deck, sr / 200, 1.0, 0.0045);
            deck.set_speed(-1.0);
            check(&mut deck, sr / 100, -1.0, 0.0045);
            deck.pause();
            check(&mut deck, sr / 100, 0.0, 0.0022);
            deck.scrub_start();
            deck.scrub_velocity(1.75);
            check(&mut deck, (sr / 8_000).max(1), 1.75, 0.18);
            deck.scrub_end(Some(-1.0));
            assert_eq!(advance(&mut deck, (sr / 10) as usize), 0.0);
        }
    }

    #[test]
    fn short_take_after_reset_never_reads_the_old_capture_ring() {
        let mut deck = TapeDeck::new(8_000.0, 1.0, 1);
        let loud = [0.8; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        for _ in 0..64 {
            deck.process([&loud, &loud], [&mut left, &mut right]);
        }
        deck.reset_processing();
        let mut quiet = [0.0; 128];
        quiet[24] = 0.1;
        deck.process([&quiet, &quiet], [&mut left, &mut right]);
        deck.commit_bars(0, 0.0625, false).unwrap();
        let take = deck.track(0).unwrap();
        for channel in [take.left(), take.right()] {
            assert_eq!(channel[channel.len() - 128 + 24], 0.1);
            assert_eq!(channel.iter().filter(|&&s| s != 0.0).count(), 1);
        }
    }

    #[test]
    fn first_loop_infers_tempo_and_commits_clean_loop() {
        let sr = 48_000.0;
        let mut deck = TapeDeck::new(sr, 10.0, 4);
        deck.first_loop_start();

        // Feed 2.0 seconds of a 440Hz tone (2.0s @ 120 BPM = exactly 1.0 bar!)
        let total = 96_000;
        let mut in_l = vec![0.0_f32; 128];
        let mut in_r = vec![0.0_f32; 128];
        let mut out_l = vec![0.0_f32; 128];
        let mut out_r = vec![0.0_f32; 128];
        for blk in 0..(total / 128) {
            for i in 0..128 {
                let s = (((blk * 128 + i) as f32) * 0.05).sin() * 0.6;
                in_l[i] = s;
                in_r[i] = s;
            }
            deck.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        }

        let (bpm, bars) = deck.first_loop_stop(0, 120.0).expect("commit succeeds");
        assert!((bpm - 120.0).abs() < 0.25, "expected ~120 BPM, got {bpm}");
        assert!((bars - 1.0).abs() < 1e-4, "expected 1 bar, got {bars}");
        assert!(deck.playing());
        assert_eq!(deck.track(0).unwrap().len(), total);

        // Next block should immediately emit non-zero playback audio!
        in_l.fill(0.0);
        in_r.fill(0.0);
        deck.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        let energy: f32 = out_l.iter().map(|v| v * v).sum();
        assert!(
            energy > 0.5,
            "expected active loop playback, got energy={energy}"
        );
    }

    #[test]
    fn shared_ring_capture_strips_preserve_single_sample_transient_across_wide_bars() {
        let sr = 48_000.0;
        let mut deck = TapeDeck::new(sr, 30.0, 4);
        deck.set_bpm(120.0, false); // 1 bar = 96,000 samples

        // Feed 1.5 bars of silence with one sharp transient impulse at ~0.75 bar ago
        let silence = vec![0.0_f32; 128];
        let mut out_l = vec![0.0_f32; 128];
        let mut out_r = vec![0.0_f32; 128];
        let impulse_block = 500; // ~64,000 samples in
        let total_blocks = 1200; // ~153,600 samples (~1.6 bars)
        for blk in 0..total_blocks {
            if blk == impulse_block {
                let mut hit = vec![0.0_f32; 128];
                hit[17] = 0.92;
                deck.process([&hit, &hit], [&mut out_l, &mut out_r]);
            } else {
                deck.process([&silence, &silence], [&mut out_l, &mut out_r]);
            }
        }

        let bins = 96;
        let mut strips = vec![0.0_f32; 9 * bins];
        deck.fill_capture_strips(bins, &mut strips);
        // Impulse is ~89,600 samples ago -> lies in the 1-bar strip (0.5..1.0 bars = 48k..96k, index 4)!
        let strip_1bar = &strips[4 * bins..5 * bins];
        let max_peak = strip_1bar.iter().copied().fold(0.0_f32, f32::max);
        assert!(
            max_peak > 0.90,
            "transient lost in 1-bar strip: max={max_peak}"
        );
    }

    #[test]
    fn reverse_and_short_sixteenth_loop_stay_in_phase_and_punchy() {
        let sr = 48_000.0;
        let mut deck = TapeDeck::new(sr, 10.0, 4);
        deck.set_bpm(120.0, false); // 1/16 bar = 6000 samples

        // Load a crisp 1/16-bar pulse on track 0 and a 4-bar tone on track 1
        let mut pulse = vec![0.0_f32; 6000];
        pulse[..400].fill(0.85);
        deck.load_track(0, pulse.clone(), pulse, 0.0625, 1.0);
        deck.load_track(1, vec![0.1; 96_000], vec![0.1; 96_000], 1.0, 0.0);
        deck.finish_reel_load(120.0, true);

        // Run forward 6000 samples (one full 1/16 bar) -> track 0 pos_norm should wrap cleanly!
        let silence = vec![0.0_f32; 128];
        let mut out_l = vec![0.0_f32; 128];
        let mut out_r = vec![0.0_f32; 128];
        for _ in 0..40 {
            deck.process([&silence, &silence], [&mut out_l, &mut out_r]);
        }
        let fwd_pos = deck.track(0).unwrap().pos_norm();
        assert!(fwd_pos > 0.0 && fwd_pos < 1.0);

        // Now reverse at -1.0x and verify velocity goes negative!
        deck.set_speed(-1.0);
        for _ in 0..100 {
            deck.process([&silence, &silence], [&mut out_l, &mut out_r]);
        }
        assert!(
            deck.velocity() < -0.5,
            "expected negative reverse velocity, got {}",
            deck.velocity()
        );
    }
    #[test]
    fn cubic_track_read_is_exact_at_integers_and_on_linear_ramps() {
        assert_eq!(catmull_rom(1.0, 2.0, 3.0, 4.0, 0.0), 2.0);
        assert!((catmull_rom(1.0, 2.0, 3.0, 4.0, 1.0) - 3.0).abs() < 1e-6);
        for t in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
            let expected = 2.0 + t;
            assert!((catmull_rom(1.0, 2.0, 3.0, 4.0, t) - expected).abs() < 1e-6);
        }

        let len = 64usize;
        let left: Vec<f32> = (0..len).map(|i| i as f32).collect();
        let right: Vec<f32> = (0..len).map(|i| -(i as f32)).collect();
        for i in 0..len {
            let (l, r) = read_track_cubic(&left, &right, i as f64);
            assert_eq!(l, i as f32);
            assert_eq!(r, -(i as f32));
        }
        // Interior linear ramp reads stay exact at fractional positions.
        for step in 0..200 {
            let pos = 2.0 + step as f64 * 0.23;
            let (l, r) = read_track_cubic(&left, &right, pos);
            let expected = pos as f32;
            assert!((l - expected).abs() < 1e-4, "pos={pos}: {l} vs {expected}");
            assert!((r + expected).abs() < 1e-4);
        }
        // Constant signal stays exact across the ring wrap seam.
        let constant = vec![0.25_f32; len];
        let neg_constant = vec![-0.5_f32; len];
        for pos in [0.0, 0.37, 31.5, 63.75, 64.0, 128.25] {
            let (l, r) = read_track_cubic(&constant, &neg_constant, pos);
            assert!((l - 0.25).abs() < 1e-6 && (r + 0.5).abs() < 1e-6);
        }
    }

    #[test]
    fn cubic_track_read_handles_one_and_two_sample_buffers_safely() {
        for len in [1usize, 2] {
            let left: Vec<f32> = (0..len).map(|i| 0.25 + i as f32).collect();
            let right: Vec<f32> = (0..len).map(|i| -0.25 - i as f32).collect();
            for pos in [-2.0, 0.0, 0.5, 1.0, 1.5, 2.0] {
                let (l, r) = read_track_cubic(&left, &right, pos);
                assert!(l.is_finite() && r.is_finite());
            }
            let (l, r) = read_track_cubic(&left, &right, 0.0);
            assert_eq!((l, r), (left[0], right[0]));
        }
    }

    #[test]
    fn cubic_track_read_beats_linear_on_fractional_high_frequency_sine() {
        let len = 512usize;
        let cycles = 83.0_f32; // integer cycles make the buffer seamlessly periodic
        let mut left = Vec::with_capacity(len);
        let mut right = Vec::with_capacity(len);
        for i in 0..len {
            let v = (std::f32::consts::TAU * cycles * i as f32 / len as f32).sin();
            left.push(v);
            right.push(-v);
        }
        let mut cubic_sq = 0.0_f64;
        let mut linear_sq = 0.0_f64;
        let mut count = 0usize;
        let mut pos = 4.0_f64;
        while pos < (len - 5) as f64 {
            let frac = (pos - pos.floor()) as f32;
            let i0 = pos.floor() as usize;
            let i1 = (i0 + 1) % len;
            let expected = (std::f32::consts::TAU * cycles * pos as f32 / len as f32).sin();
            let (cubic, _) = read_track_cubic(&left, &right, pos);
            let linear = left[i0] * (1.0 - frac) + left[i1] * frac;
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
}
