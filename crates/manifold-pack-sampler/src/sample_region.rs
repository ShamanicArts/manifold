//! File-backed stereo region playback. Decoding and storage replacement happen before processing.

use manifold_node::events::EventKind;
use std::sync::Arc;

pub const MAX_SAMPLE_SECONDS: usize = 30;
pub const MAX_SAMPLE_FRAMES: usize = 48_000 * MAX_SAMPLE_SECONDS;
pub const SAMPLE_RECEIPT_BINS: usize = 64;
pub const SAMPLE_RECEIPT_META_LEN: usize = 7;

/// Precomputed off-audio capture/publish receipt exported via
/// `export_resource(slot = 0, kind = resource::OPAQUE_STATE)` with zero audio-thread allocation.
#[derive(Clone, Debug)]
pub struct SampleReceipt {
    pub version: u32,
    pub last_slot: u32,
    pub frames: u32,
    pub source_rate: f32,
    pub peak_l: f32,
    pub peak_r: f32,
    pub bins: usize,
    pub peaks: [f32; SAMPLE_RECEIPT_BINS],
}

impl Default for SampleReceipt {
    fn default() -> Self {
        Self {
            version: 0,
            last_slot: 0,
            frames: 0,
            source_rate: 0.0,
            peak_l: 0.0,
            peak_r: 0.0,
            bins: 0,
            peaks: [0.0; SAMPLE_RECEIPT_BINS],
        }
    }
}

impl SampleReceipt {
    pub fn from_stereo(version: u32, slot: u32, stereo: &[f32], source_rate: f32) -> Self {
        let frames = stereo.len() / 2;
        if frames == 0 {
            return Self {
                version,
                last_slot: slot,
                frames: 0,
                source_rate,
                peak_l: 0.0,
                peak_r: 0.0,
                bins: 0,
                peaks: [0.0; SAMPLE_RECEIPT_BINS],
            };
        }
        let bins = frames.min(SAMPLE_RECEIPT_BINS);
        let mut peaks = [0.0_f32; SAMPLE_RECEIPT_BINS];
        let mut peak_l = 0.0_f32;
        let mut peak_r = 0.0_f32;
        for (frame, pair) in stereo.as_chunks::<2>().0.iter().enumerate() {
            let l = pair[0].abs();
            let r = pair[1].abs();
            if l > peak_l {
                peak_l = l;
            }
            if r > peak_r {
                peak_r = r;
            }
            let bin = (frame * bins) / frames;
            let m = l.max(r);
            if m > peaks[bin] {
                peaks[bin] = m;
            }
        }
        Self {
            version,
            last_slot: slot,
            frames: frames as u32,
            source_rate,
            peak_l,
            peak_r,
            bins,
            peaks,
        }
    }

    pub fn export_opaque(
        &self,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        if self.version == 0 {
            return None;
        }
        if meta_out.is_empty() && data_out.is_empty() {
            return Some((SAMPLE_RECEIPT_META_LEN, self.bins));
        }
        let meta = [
            self.version as f32,
            self.last_slot as f32,
            self.frames as f32,
            self.source_rate,
            self.peak_l,
            self.peak_r,
            self.bins as f32,
        ];
        let meta_len = meta_out.len().min(meta.len());
        meta_out[..meta_len].copy_from_slice(&meta[..meta_len]);
        let start = (offset as usize).min(self.bins);
        let count = (self.bins - start).min(data_out.len());
        if count > 0 {
            data_out[..count].copy_from_slice(&self.peaks[start..start + count]);
        }
        Some((meta_len, count))
    }
}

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

/// PCM that was checked before publication. Only constructors in this module
/// can create it, so the audio-thread source switch does not rescan the file.
pub struct ValidatedStereo {
    stereo: Vec<f32>,
    source_rate: f32,
}

/// Allocation and finite-value validation completed on a control thread.
/// The audio thread may clone this Arc without allocating or scanning PCM.
pub struct PreparedStereo {
    stereo: Arc<Vec<f32>>,
    source_rate: f32,
}

/// Keep the displaced source alive until a control thread can drop it.
pub struct RetiredStereo {
    stereo: Arc<Vec<f32>>,
}

impl ValidatedStereo {
    pub fn from_stereo(stereo: Vec<f32>, source_rate: f32) -> Option<Self> {
        if !valid_shape(stereo.len(), source_rate)
            || stereo.iter().any(|sample| !sample.is_finite())
        {
            return None;
        }
        Some(Self {
            stereo,
            source_rate,
        })
    }

    pub fn prepare(self) -> PreparedStereo {
        PreparedStereo {
            stereo: Arc::new(self.stereo),
            source_rate: self.source_rate,
        }
    }

    pub fn stereo(&self) -> &[f32] {
        &self.stereo
    }

    pub fn source_rate(&self) -> f32 {
        self.source_rate
    }
}

impl PreparedStereo {
    pub(crate) fn from_parts(stereo: Arc<Vec<f32>>, source_rate: f32) -> Self {
        Self {
            stereo,
            source_rate,
        }
    }

    pub(crate) fn stereo_arc(&self) -> Arc<Vec<f32>> {
        Arc::clone(&self.stereo)
    }

    pub(crate) fn source_rate(&self) -> f32 {
        self.source_rate
    }
}

impl RetiredStereo {
    pub(crate) fn from_arc(stereo: Arc<Vec<f32>>) -> Self {
        Self { stereo }
    }

    pub fn frames(&self) -> usize {
        self.stereo.len() / 2
    }
}

/// Storage for a decoded source whose values arrive in bounded chunks.
/// Validation must advance in order through every frame before publication.
pub struct StereoSampleUpload {
    stereo: Vec<f32>,
    source_rate: f32,
    total_frames: usize,
    validated_frames: usize,
}

impl StereoSampleUpload {
    pub fn new(frames: usize, source_rate: f32) -> Option<Self> {
        if !valid_shape(frames.checked_mul(2)?, source_rate) {
            return None;
        }
        let mut stereo = Vec::new();
        stereo.try_reserve_exact(frames * 2).ok()?;
        Some(Self {
            stereo,
            source_rate,
            total_frames: frames,
            validated_frames: 0,
        })
    }

    pub fn prepare_next(&mut self, start_frame: usize, frames: usize) -> bool {
        let Some(end) = start_frame.checked_add(frames) else {
            return false;
        };
        if frames == 0
            || start_frame != self.validated_frames
            || self.stereo.len() != start_frame * 2
            || end > self.total_frames
        {
            return false;
        }
        self.stereo.resize(end * 2, 0.0);
        true
    }

    pub fn as_mut_ptr(&mut self) -> *mut f32 {
        self.stereo.as_mut_ptr()
    }

    pub fn samples_mut(&mut self) -> &mut [f32] {
        &mut self.stereo
    }

    pub fn validate_next(&mut self, start_frame: usize, frames: usize) -> bool {
        if frames == 0
            || start_frame != self.validated_frames
            || start_frame
                .checked_add(frames)
                .is_none_or(|end| end > self.total_frames || self.stereo.len() != end * 2)
        {
            return false;
        }
        let start = start_frame * 2;
        let end = (start_frame + frames) * 2;
        if self.stereo[start..end]
            .iter()
            .any(|sample| !sample.is_finite())
        {
            return false;
        }
        self.validated_frames += frames;
        true
    }

    pub fn is_complete(&self) -> bool {
        self.validated_frames == self.total_frames && self.stereo.len() == self.total_frames * 2
    }

    pub fn finish(self) -> Option<ValidatedStereo> {
        self.is_complete().then_some(ValidatedStereo {
            stereo: self.stereo,
            source_rate: self.source_rate,
        })
    }
}

fn valid_shape(sample_count: usize, source_rate: f32) -> bool {
    sample_count >= 2
        && sample_count.is_multiple_of(2)
        && source_rate.is_finite()
        && (8_000.0..=384_000.0).contains(&source_rate)
}

#[derive(Clone)]
pub struct SampleRegion {
    output_rate: f32,
    source_rate: f32,
    stereo: Arc<Vec<f32>>,
    position: f64,
    unison_positions: [f64; 7],
    unison_active: [bool; 8],
    unison_voice_gains: [f32; 8],
    unison_smoothing: f32,
    speed: f32,
    unison: usize,
    detune_cents: f32,
    spread: f32,
    speed_multipliers: [f64; 8],
    pan_gains: [[f32; 2]; 8],
    unison_gain: f32,
    reverse: bool,
    one_shot: bool,
    ping_pong: bool,
    bounce_flipped: [bool; 8],
    play_start: f32,
    loop_start: f32,
    loop_end: f32,
    crossfade: f32,
    playing: bool,
    trigger_level: f32,
}

impl SampleRegion {
    pub fn new(output_rate: f32) -> Self {
        Self {
            output_rate,
            source_rate: output_rate,
            stereo: Arc::new(Vec::new()),
            position: 0.0,
            unison_positions: [0.0; 7],
            unison_active: [false; 8],
            unison_voice_gains: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            unison_smoothing: (1.0 - (-1.0 / (0.008 * output_rate)).exp()).clamp(0.0001, 1.0),
            speed: 1.0,
            unison: 1,
            detune_cents: 0.0,
            spread: 0.0,
            speed_multipliers: [1.0; 8],
            pan_gains: [[0.0; 2]; 8],
            unison_gain: 1.0,
            reverse: false,
            one_shot: false,
            ping_pong: false,
            bounce_flipped: [false; 8],
            play_start: 0.0,
            loop_start: 0.0,
            loop_end: 1.0,
            crossfade: 0.0,
            playing: false,
            trigger_level: 0.0,
        }
    }

    /// A control `trigger` input: a rise through 0.5 starts the region like a
    /// note-on, so a pulse from any node (pitch-motion, a clock, an edge
    /// detector) can retrigger it without MIDI.
    pub fn trigger_edge(&mut self, value: f32) {
        let value = if value.is_finite() { value } else { 0.0 };
        if value >= 0.5 && self.trigger_level < 0.5 {
            self.trigger();
        }
        self.trigger_level = value;
    }

    /// Stop playback and rewind without releasing prepared PCM or changing region controls.
    pub fn reset(&mut self) {
        self.position = 0.0;
        self.unison_positions.fill(0.0);
        self.unison_active.fill(false);
        self.bounce_flipped.fill(false);
        self.reset_unison_voice_gains();
        self.playing = false;
    }

    pub fn load_stereo(&mut self, stereo: Vec<f32>, source_rate: f32) -> bool {
        let Some(source) = ValidatedStereo::from_stereo(stereo, source_rate) else {
            return false;
        };
        self.load_validated(source);
        true
    }

    pub fn clear_sample(&mut self) {
        self.stereo = Arc::new(Vec::new());
        self.source_rate = self.output_rate;
        self.position = 0.0;
        self.unison_positions.fill(0.0);
        self.unison_active.fill(false);
        self.bounce_flipped.fill(false);
        self.reset_unison_voice_gains();
        self.playing = false;
    }

    pub fn load_validated(&mut self, source: ValidatedStereo) {
        self.stereo = Arc::new(source.stereo);
        self.source_rate = source.source_rate;
        self.playing = false;
        self.position = 0.0;
        self.unison_positions.fill(0.0);
        self.unison_active.fill(false);
        self.bounce_flipped.fill(false);
        self.reset_unison_voice_gains();
    }

    pub fn replace_prepared(&mut self, source: &PreparedStereo) -> RetiredStereo {
        let old = std::mem::replace(&mut self.stereo, Arc::clone(&source.stereo));
        self.source_rate = source.source_rate;
        self.playing = false;
        self.position = 0.0;
        self.unison_positions.fill(0.0);
        self.unison_active.fill(false);
        self.bounce_flipped.fill(false);
        self.reset_unison_voice_gains();
        RetiredStereo { stereo: old }
    }

    pub fn prepared_source(&self) -> Option<PreparedStereo> {
        (!self.stereo.is_empty()).then(|| PreparedStereo {
            stereo: Arc::clone(&self.stereo),
            source_rate: self.source_rate,
        })
    }

    /// Author targets are distinct from display meters and trigger actions.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            0 => self.speed,
            1 => self.reverse as u32 as f32,
            2 => self.one_shot as u32 as f32,
            3 => self.play_start,
            4 => self.loop_start,
            5 => self.loop_end,
            6 => self.playing as u32 as f32,
            7 => 0.0,
            8 => self.crossfade,
            9 => self.unison as f32,
            10 => self.detune_cents,
            11 => self.spread,
            12 => self.ping_pong as u32 as f32,
            _ => return None,
        })
    }

    /// Move PCM and bounded playback history without dropping an Arc in audio.
    /// The host establishes equal authored PCM before selecting this transfer.
    pub fn transfer_owned_history(&mut self, old: &mut Self) -> bool {
        if self.output_rate != old.output_rate {
            return false;
        }
        let targets: [f32; 13] =
            std::array::from_fn(|id| self.target_parameter(id as u32).unwrap());
        std::mem::swap(self, old);
        for (id, value) in targets.into_iter().enumerate() {
            // Playing/trigger are event state, not authored scalar targets.
            if id != 6 && id != 7 {
                self.set_parameter(id as u32, value);
            }
        }
        true
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.speed = value.clamp(0.0625, 16.0),
            1 => self.reverse = value >= 0.5,
            2 => self.one_shot = value >= 0.5,
            3 => self.play_start = value.clamp(0.0, 1.0),
            4 => self.loop_start = value.clamp(0.0, 1.0),
            5 => self.loop_end = value.clamp(0.0, 1.0),
            6 => self.playing = value >= 0.5 && !self.stereo.is_empty(),
            7 if value >= 0.5 => self.trigger(),
            7 => {}
            8 => self.crossfade = value.clamp(0.0, 0.5),
            9 => {
                let count = value.round().clamp(1.0, 8.0) as usize;
                for voice in self.unison..count {
                    self.unison_positions[voice - 1] = self.position;
                    self.unison_active[voice] = self.playing;
                    self.bounce_flipped[voice] = self.bounce_flipped[0];
                    self.unison_voice_gains[voice] = 0.0;
                }
                self.unison = count;
                if self.one_shot {
                    self.playing = self.unison_active[..count].iter().any(|active| *active);
                }
            }
            10 => self.detune_cents = value.clamp(0.0, 100.0),
            11 => self.spread = value.clamp(0.0, 1.0),
            12 => {
                let enabled = value >= 0.5;
                self.ping_pong = enabled;
                if !enabled {
                    self.bounce_flipped.fill(false);
                }
            }
            _ => return false,
        }
        if (9..=11).contains(&id) {
            self.refresh_stack_coefficients();
        }
        true
    }

    fn refresh_stack_coefficients(&mut self) {
        let center = (self.unison - 1) as f32 * 0.5;
        let max_offset = center.max(1.0);
        for voice in 0..self.unison {
            let offset = (voice as f32 - center) / max_offset;
            self.speed_multipliers[voice] =
                2.0_f64.powf(f64::from(offset * self.detune_cents) / 1200.0);
            let pan = (0.5 + offset * self.spread * 0.5).clamp(0.0, 1.0);
            self.pan_gains[voice] = [(1.0 - pan).sqrt(), pan.sqrt()];
        }
        self.unison_gain = 1.0 / (self.unison as f32).sqrt();
    }

    pub fn event(&mut self, event: EventKind) {
        match event {
            EventKind::NoteOn { velocity, .. } if velocity > 0 => self.trigger(),
            EventKind::NoteOnId { velocity, .. } if velocity.is_finite() => self.trigger(),
            EventKind::AllNotesOff | EventKind::Panic => self.playing = false,
            EventKind::PitchBend { .. } => {}
            _ => {}
        }
    }

    pub fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(if self.stereo.len() > 2 {
                (self.position / (self.stereo.len() / 2 - 1) as f64).clamp(0.0, 1.0) as f32
            } else {
                0.0
            }),
            1 => Some(if self.playing { 1.0 } else { 0.0 }),
            _ => None,
        }
    }

    pub fn sample_frames(&self) -> usize {
        self.stereo.len() / 2
    }

    /// Copy a bounded chronological span for host-side state export.
    pub fn copy_stereo_interleaved(&self, start_frame: usize, destination: &mut [f32]) -> usize {
        if !destination.len().is_multiple_of(2) || start_frame >= self.sample_frames() {
            return 0;
        }
        let frames = (destination.len() / 2).min(self.sample_frames() - start_frame);
        destination[..frames * 2]
            .copy_from_slice(&self.stereo[start_frame * 2..(start_frame + frames) * 2]);
        frames
    }

    /// Bounded display peak in chronological sample order.
    pub fn sample_peak(&self, start: usize, end: usize) -> f32 {
        let first = start.min(self.sample_frames());
        let last = end.min(self.sample_frames());
        let stride = last.saturating_sub(first).div_ceil(64).max(1);
        let mut peak = 0.0_f32;
        for frame in (first..last).step_by(stride) {
            peak = peak
                .max(self.stereo[frame * 2].abs())
                .max(self.stereo[frame * 2 + 1].abs());
        }
        peak
    }

    /// Old Main's per-block modulator reads an integer playback cursor divided by sample length.
    pub fn legacy_normalized_position(&self) -> f32 {
        let frames = self.stereo.len() / 2;
        if frames == 0 {
            return 0.0;
        }
        self.position.floor().clamp(0.0, (frames - 1) as f64) as f32 / frames as f32
    }

    pub fn share_sample_from(&mut self, source: &Self) {
        self.stereo = Arc::clone(&source.stereo);
        self.source_rate = source.source_rate;
        self.position = 0.0;
        self.unison_positions.fill(0.0);
        self.unison_active.fill(false);
        self.bounce_flipped.fill(false);
        self.reset_unison_voice_gains();
        self.playing = false;
    }

    /// Rebind PCM from `source` while keeping active playback running at the same
    /// normalized playhead position (for live overdub / crossfade-loop buffer updates).
    pub fn share_sample_preserving_position(&mut self, source: &Self) {
        let old_frames = self.stereo.len() / 2;
        let new_frames = source.stereo.len() / 2;
        self.stereo = Arc::clone(&source.stereo);
        self.source_rate = source.source_rate;
        if new_frames == 0 {
            self.position = 0.0;
            self.unison_positions.fill(0.0);
            self.unison_active.fill(false);
            self.playing = false;
            return;
        }
        let max_new = (new_frames - 1) as f64;
        if old_frames > 1 {
            let scale = max_new / (old_frames - 1) as f64;
            self.position = (self.position * scale).clamp(0.0, max_new);
            for pos in &mut self.unison_positions {
                *pos = (*pos * scale).clamp(0.0, max_new);
            }
        } else {
            self.position = self.position.clamp(0.0, max_new);
            for pos in &mut self.unison_positions {
                *pos = pos.clamp(0.0, max_new);
            }
        }
    }

    pub fn shares_sample_with(&self, source: &Self) -> bool {
        Arc::ptr_eq(&self.stereo, &source.stereo)
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn trigger(&mut self) {
        if self.stereo.is_empty() {
            return;
        }
        let frames = self.stereo.len() / 2;
        let start = ((frames - 1) as f64 * self.play_start as f64).floor();
        let end = ((frames - 1) as f64 * self.loop_end.max(self.loop_start) as f64).floor();
        self.position = if self.reverse { end } else { start };
        self.unison_positions.fill(self.position);
        self.unison_active.fill(false);
        self.unison_active[..self.unison].fill(true);
        self.bounce_flipped.fill(false);
        self.reset_unison_voice_gains();
        self.playing = true;
    }

    fn reset_unison_voice_gains(&mut self) {
        self.unison_voice_gains = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    }

    fn cubic_hermite_frames(
        &self,
        idx0: usize,
        idx1: usize,
        idx2: usize,
        idx3: usize,
        frac: f32,
    ) -> [f32; 2] {
        let mut output = [0.0; 2];
        for (channel, sample) in output.iter_mut().enumerate() {
            *sample = catmull_rom(
                self.stereo[idx0 * 2 + channel],
                self.stereo[idx1 * 2 + channel],
                self.stereo[idx2 * 2 + channel],
                self.stereo[idx3 * 2 + channel],
                frac,
            );
        }
        output
    }

    /// Cubic read at a non-looping edge where a neighboring tap falls outside
    /// the valid region. The out-of-range tap is linearly extended from the
    /// two in-range samples (2*y1 - y2 / 2*y2 - y1) so constant and linear
    /// ramps remain mathematically identical to linear interpolation.
    fn cubic_hermite_edge_frames(
        &self,
        taps: [usize; 4],
        frac: f32,
        extend_left: bool,
        extend_right: bool,
    ) -> [f32; 2] {
        let [idx0, idx1, idx2, idx3] = taps;
        if !extend_left && !extend_right {
            return self.cubic_hermite_frames(idx0, idx1, idx2, idx3, frac);
        }
        let mut output = [0.0; 2];
        for (channel, sample) in output.iter_mut().enumerate() {
            let y1 = self.stereo[idx1 * 2 + channel];
            let y2 = self.stereo[idx2 * 2 + channel];
            let y0 = if extend_left {
                2.0 * y1 - y2
            } else {
                self.stereo[idx0 * 2 + channel]
            };
            let y3 = if extend_right {
                2.0 * y2 - y1
            } else {
                self.stereo[idx3 * 2 + channel]
            };
            *sample = catmull_rom(y0, y1, y2, y3, frac);
        }
        output
    }

    fn read_in_region(
        &self,
        position: f64,
        region_start: usize,
        region_end: usize,
        wrap_end: bool,
    ) -> [f32; 2] {
        if position < region_start as f64 {
            // Pre-roll before loop_start in forward playback: stay within [0, region_start].
            let lo = 0usize;
            let hi = region_start;
            let pos = position.clamp(0.0, hi as f64);
            let idx1 = (pos.floor() as usize).clamp(lo, hi);
            let frac = (pos - idx1 as f64).clamp(0.0, 1.0) as f32;
            let idx0 = idx1.saturating_sub(1).max(lo);
            let idx2 = idx1.saturating_add(1).min(hi);
            let idx3 = idx1.saturating_add(2).min(hi);
            return self.cubic_hermite_edge_frames(
                [idx0, idx1, idx2, idx3],
                frac,
                idx1 <= lo,
                idx1.saturating_add(2) > hi,
            );
        }
        let max_pos = if wrap_end {
            (region_end + 1) as f64
        } else {
            region_end as f64
        };
        let pos = position.clamp(region_start as f64, max_pos);
        let idx1 = (pos.floor() as usize).min(region_end);
        let frac = (pos - idx1 as f64).clamp(0.0, 1.0) as f32;
        let lo = region_start;
        let hi = region_end;
        if wrap_end {
            if idx1 >= hi {
                // Seam crossing from the last loop frame back to the first:
                // wrap the neighboring taps around the loop period.
                let len = (hi - lo + 1) as i64;
                let base = lo as i64;
                let wrap =
                    |index: i64| -> usize { (base + (index - base).rem_euclid(len)) as usize };
                let center = idx1 as i64;
                return self.cubic_hermite_frames(
                    wrap(center - 1),
                    wrap(center),
                    wrap(center + 1),
                    wrap(center + 2),
                    frac,
                );
            }
            // Interior loop intervals use real neighboring samples when they
            // exist; at the loop's first/last interval extend linearly beyond
            // the region edge so non-periodic samples (transients, ramps) never
            // pre-ring backward from `region_end` on sample 1 of playback.
            let idx0 = idx1.saturating_sub(1).max(lo);
            let idx2 = idx1.saturating_add(1).min(hi);
            let idx3 = idx1.saturating_add(2).min(hi);
            return self.cubic_hermite_edge_frames(
                [idx0, idx1, idx2, idx3],
                frac,
                idx1 <= lo,
                idx1.saturating_add(2) > hi,
            );
        }
        let idx0 = idx1.saturating_sub(1).max(lo);
        let idx2 = idx1.saturating_add(1).min(hi);
        let idx3 = idx1.saturating_add(2).min(hi);
        self.cubic_hermite_edge_frames(
            [idx0, idx1, idx2, idx3],
            frac,
            idx1 <= lo,
            idx1.saturating_add(2) > hi,
        )
    }

    fn render_voice(
        &self,
        mut position: f64,
        increment: f64,
        bounce_flipped: bool,
    ) -> ([f32; 2], f64, bool, bool) {
        let frames = self.stereo.len() / 2;
        let region_start = ((frames - 1) as f64 * self.loop_start as f64).floor() as usize;
        let region_end = ((frames - 1) as f64 * self.loop_end as f64).floor() as usize;
        if region_start >= region_end {
            return ([0.0; 2], position, false, bounce_flipped);
        }
        if self.ping_pong && !self.one_shot {
            let start = region_start as f64;
            let end = region_end as f64;
            let span = end - start;
            let two_span = 2.0 * span;
            position = position.clamp(0.0, end);
            let output = self.read_in_region(position, region_start, region_end, false);
            let dir_rev = self.reverse ^ bounce_flipped;
            position += if dir_rev { -increment } else { increment };
            let mut next_dir_rev = dir_rev;
            if !dir_rev && position > end {
                let d = (position - start).rem_euclid(two_span);
                if d <= span {
                    position = start + d;
                    next_dir_rev = false;
                } else {
                    position = start + (two_span - d);
                    next_dir_rev = true;
                }
            } else if dir_rev && position < start {
                let d = (start - position).rem_euclid(two_span);
                if d <= span {
                    position = start + d;
                    next_dir_rev = false;
                } else {
                    position = start + (two_span - d);
                    next_dir_rev = true;
                }
            }
            return (output, position, true, next_dir_rev ^ self.reverse);
        }
        let upper_bound = if self.one_shot {
            (frames - 1) as f64
        } else {
            frames as f64
        };
        position = position.clamp(0.0, upper_bound);
        let window = region_end - region_start + 1;
        let fade = ((self.crossfade * window as f32).round() as usize).min(window - 1);
        let seam = if fade == 0 {
            false
        } else if self.reverse {
            position <= (region_start + fade - 1) as f64
        } else {
            position >= (region_end + 1 - fade) as f64
        };
        let output = if !self.one_shot && fade > 0 && seam {
            let seam_offset = if self.reverse {
                region_start as f64 + fade as f64 - 1.0 - position
            } else {
                position - (region_end + 1 - fade) as f64
            };
            let other_position = if self.reverse {
                region_end as f64 - seam_offset
            } else {
                region_start as f64 + seam_offset
            };
            let mix = (seam_offset / fade as f64).clamp(0.0, 1.0) as f32;
            let tail_gain = (mix * std::f32::consts::FRAC_PI_2).cos();
            let head_gain = (mix * std::f32::consts::FRAC_PI_2).sin();
            let tail = self.read_in_region(position, region_start, region_end, false);
            let head = self.read_in_region(other_position, region_start, region_end, false);
            [
                tail[0] * tail_gain + head[0] * head_gain,
                tail[1] * tail_gain + head[1] * head_gain,
            ]
        } else {
            self.read_in_region(
                position,
                region_start,
                region_end,
                !self.one_shot && fade == 0,
            )
        };
        position += if self.reverse { -increment } else { increment };
        let mut active = true;
        if self.reverse {
            if position < region_start as f64 {
                if self.one_shot {
                    active = false;
                } else {
                    let period = (window - fade) as f64;
                    position =
                        region_start as f64 + (position - region_start as f64).rem_euclid(period);
                }
            }
        } else if self.one_shot {
            if position > region_end as f64 {
                active = false;
            }
        } else if position >= (region_end + 1) as f64 {
            let period = (window - fade) as f64;
            position = (region_start + fade) as f64
                + (position - (region_end + 1) as f64).rem_euclid(period);
        }
        (output, position, active, false)
    }

    pub fn process_sample(&mut self) -> [f32; 2] {
        if !self.playing || self.stereo.is_empty() {
            return [0.0; 2];
        }
        let base_increment = self.speed as f64 * self.source_rate as f64 / self.output_rate as f64;
        if self.unison == 1 {
            let (output, position, active, flipped) =
                self.render_voice(self.position, base_increment, self.bounce_flipped[0]);
            self.position = position;
            self.playing = active;
            self.bounce_flipped[0] = flipped;
            // The original SampleRegionPlaybackNode applies equal-power center
            // pan even with one voice, before its contributor normalization.
            return [
                output[0] * std::f32::consts::FRAC_1_SQRT_2,
                output[1] * std::f32::consts::FRAC_1_SQRT_2,
            ];
        }
        let mut mixed = [0.0; 2];
        let mut contributors = 0;
        for voice in 0..self.unison {
            // The historical node starts secondary unison voices at zero on
            // each trigger and fades them in over about eight milliseconds.
            self.unison_voice_gains[voice] +=
                (1.0 - self.unison_voice_gains[voice]) * self.unison_smoothing;
            if self.one_shot && !self.unison_active[voice] {
                continue;
            }
            let old_position = if voice == 0 {
                self.position
            } else {
                self.unison_positions[voice - 1]
            };
            let (sample, next_position, active, flipped) = self.render_voice(
                old_position,
                base_increment * self.speed_multipliers[voice],
                self.bounce_flipped[voice],
            );
            if voice == 0 {
                self.position = next_position;
            } else {
                self.unison_positions[voice - 1] = next_position;
            }
            self.unison_active[voice] = active;
            self.bounce_flipped[voice] = flipped;
            let voice_gain = self.unison_voice_gains[voice];
            mixed[0] += sample[0] * self.pan_gains[voice][0] * voice_gain;
            mixed[1] += sample[1] * self.pan_gains[voice][1] * voice_gain;
            contributors += 1;
        }
        if contributors == 0 {
            self.playing = false;
            return [0.0; 2];
        }
        if self.one_shot {
            self.playing = self.unison_active[..self.unison]
                .iter()
                .any(|active| *active);
        }
        let gain = if contributors == self.unison {
            self.unison_gain
        } else {
            1.0 / (contributors as f32).sqrt()
        };
        [mixed[0] * gain, mixed[1] * gain]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_upload_requires_ordered_finite_complete_pcm() {
        let mut upload = StereoSampleUpload::new(4, 8000.0).unwrap();
        assert!(!upload.prepare_next(2, 2));
        assert!(upload.prepare_next(0, 2));
        upload.samples_mut()[2] = f32::NAN;
        assert!(!upload.validate_next(0, 2));
        upload.samples_mut()[2] = 0.25;
        assert!(upload.validate_next(0, 2));
        assert!(!upload.is_complete());
        assert!(upload.prepare_next(2, 2));
        assert!(upload.validate_next(2, 2));
        assert!(upload.is_complete());
        let source = upload.finish().unwrap();
        let mut player = SampleRegion::new(8000.0);
        player.load_validated(source);
        player.trigger();
        assert_eq!(player.process_sample(), [0.0, 0.0]);
        assert_eq!(
            player.process_sample(),
            [0.25 * std::f32::consts::FRAC_1_SQRT_2, 0.0]
        );
    }

    #[test]
    fn loops_and_plays_once_in_both_directions() {
        let mut player = SampleRegion::new(8000.0);
        assert!(player.load_stereo(vec![0., 0., 1., -1., 2., -2., 3., -3.], 8000.0));
        player.trigger();
        let forward: Vec<_> = (0..6).map(|_| player.process_sample()[0]).collect();
        let center = std::f32::consts::FRAC_1_SQRT_2;
        assert_eq!(forward, [0., center, 2. * center, 3. * center, 0., center]);
        player.set_parameter(1, 1.0);
        player.set_parameter(2, 1.0);
        player.trigger();
        let reverse: Vec<_> = (0..6).map(|_| player.process_sample()[0]).collect();
        assert_eq!(reverse, [3. * center, 2. * center, center, 0., 0., 0.]);
    }

    #[test]
    fn unison_uses_independent_detuned_cursors_and_stereo_spread() {
        let pcm: Vec<f32> = (0..512)
            .flat_map(|frame| {
                let value = (frame as f32 * 0.12).sin();
                [value, value]
            })
            .collect();
        let mut single = SampleRegion::new(48_000.0);
        let mut stacked = SampleRegion::new(48_000.0);
        assert!(single.load_stereo(pcm.clone(), 48_000.0));
        assert!(stacked.load_stereo(pcm, 48_000.0));
        assert!(stacked.set_parameter(9, 2.0));
        assert!(stacked.set_parameter(10, 100.0));
        assert!(stacked.set_parameter(11, 1.0));
        single.trigger();
        stacked.trigger();
        let mut separated = false;
        let mut changed = false;
        for _ in 0..128 {
            let base = single.process_sample();
            let pair = stacked.process_sample();
            separated |= (pair[0] - pair[1]).abs() > 0.001;
            changed |= (pair[0] - base[0]).abs() > 0.001;
            assert!(pair.iter().all(|sample| sample.is_finite()));
        }
        assert!(separated);
        assert!(changed);
        assert!(stacked.is_playing());
    }

    #[test]
    fn secondary_unison_voices_ramp_from_zero_after_each_trigger() {
        let mut player = SampleRegion::new(48_000.0);
        assert!(player.load_stereo(vec![1.0; 9600], 48_000.0));
        assert!(player.set_parameter(9, 3.0));
        player.trigger();
        let first = player.process_sample()[0];
        let expected_gain = 1.0 - (-1.0_f32 / (0.008 * 48_000.0)).exp();
        let expected =
            (1.0 + 2.0 * expected_gain) / 3.0_f32.sqrt() * std::f32::consts::FRAC_1_SQRT_2;
        assert!((first - expected).abs() < 1.0e-6);
        let late = (0..512).map(|_| player.process_sample()[0]).last().unwrap();
        assert!(late > first * 2.0);
        player.trigger();
        assert!((player.process_sample()[0] - first).abs() < 1.0e-6);
    }

    #[test]
    fn one_voice_uses_legacy_equal_power_center_pan() {
        let mut player = SampleRegion::new(48_000.0);
        assert!(player.load_stereo(vec![1.0, -1.0, 1.0, -1.0], 48_000.0));
        player.trigger();
        assert_eq!(
            player.process_sample(),
            [
                std::f32::consts::FRAC_1_SQRT_2,
                -std::f32::consts::FRAC_1_SQRT_2,
            ]
        );
    }

    #[test]
    fn source_rate_and_region_are_respected() {
        let mut player = SampleRegion::new(8000.0);
        assert!(player.load_stereo(vec![0., 0., 1., 1., 2., 2., 3., 3.], 16000.0));
        player.set_parameter(3, 1.0 / 3.0);
        player.set_parameter(4, 1.0 / 3.0);
        player.set_parameter(5, 1.0);
        player.trigger();
        let center = std::f32::consts::FRAC_1_SQRT_2;
        assert_eq!(player.process_sample(), [center, center]);
        assert_eq!(player.process_sample(), [3. * center, 3. * center]);
        assert_eq!(player.process_sample(), [2. * center, 2. * center]);
    }

    #[test]
    fn crossfade_blends_the_seam_and_skips_the_overlapped_head() {
        let mut player = SampleRegion::new(8000.0);
        assert!(player.load_stereo(vec![1., 1., 1., 1., -1., -1., -1., -1.], 8000.0));
        player.set_parameter(8, 0.5);
        player.trigger();
        let forward: Vec<_> = (0..5).map(|_| player.process_sample()[0]).collect();
        let center = std::f32::consts::FRAC_1_SQRT_2;
        assert_eq!(forward[..3], [center, center, -center]);
        assert!(forward[3].abs() < 0.0001);
        assert_eq!(forward[4], -center);
        player.set_parameter(1, 1.0);
        player.trigger();
        let reverse: Vec<_> = (0..5).map(|_| player.process_sample()[0]).collect();
        assert_eq!(reverse[..3], [-center, -center, center]);
        assert!(reverse[3].abs() < 0.0001);
        assert_eq!(reverse[4], center);
    }

    #[test]
    fn display_peaks_follow_uploaded_sample_head_to_tail() {
        let mut player = SampleRegion::new(8_000.0);
        assert!(player.load_stereo(vec![0.8, -0.7, 0.8, -0.7, 0.1, -0.05, 0.1, -0.05], 8_000.0));
        assert_eq!(player.sample_frames(), 4);
        assert!((player.sample_peak(0, 2) - 0.8).abs() < 1e-6);
        assert!((player.sample_peak(2, 4) - 0.1).abs() < 1e-6);
        assert_eq!(player.sample_peak(4, 8), 0.0);
    }

    #[test]
    fn half_rate_loop_stays_strictly_inside_loop_region() {
        // 10 frames: sentinels outside [2..=5], gentle positive values inside [2..=5].
        let mut pcm = Vec::with_capacity(20);
        for frame in 0..10 {
            let v = if frame < 2 {
                -10.0
            } else if frame <= 5 {
                0.1 * (frame - 1) as f32 // 0.1, 0.2, 0.3, 0.4
            } else {
                10.0
            };
            pcm.push(v);
            pcm.push(v);
        }
        let center = std::f32::consts::FRAC_1_SQRT_2;
        let max_in_region = 0.4 * std::f32::consts::SQRT_2 * center; // allows equal-power seam gain

        for &reverse in &[false, true] {
            for &crossfade in &[0.0_f32, 0.25] {
                let mut player = SampleRegion::new(8_000.0);
                assert!(player.load_stereo(pcm.clone(), 8_000.0));
                assert!(player.set_parameter(0, 0.5)); // 0.5x rate
                assert!(player.set_parameter(1, if reverse { 1.0 } else { 0.0 }));
                assert!(player.set_parameter(3, 2.0 / 9.0)); // play_start = frame 2
                assert!(player.set_parameter(4, 2.0 / 9.0)); // loop_start = frame 2
                assert!(player.set_parameter(5, 5.0 / 9.0)); // loop_end = frame 5
                assert!(player.set_parameter(8, crossfade));
                player.trigger();

                for step in 0..48 {
                    let s = player.process_sample();
                    assert!(
                        s[0] >= 0.0 && s[0] <= max_in_region + 1e-5,
                        "reverse={reverse}, crossfade={crossfade}, step={step}: leaked out-of-region sample {}",
                        s[0]
                    );
                    assert_eq!(s[0], s[1]);
                }
            }
        }

        // Full-sample loop (loop_end = 1.0) at 0.5x must wrap cleanly without sticking at frames - 1.
        let mut full = SampleRegion::new(8_000.0);
        assert!(full.load_stereo(vec![0., 0., 1., 1., 2., 2., 3., 3.], 8_000.0));
        assert!(full.set_parameter(0, 0.5));
        full.trigger();
        let seq: Vec<f32> = (0..10).map(|_| full.process_sample()[0] / center).collect();
        let expected = [0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 1.5, 0.0, 0.5];
        for (idx, (a, b)) in seq.iter().zip(expected.iter()).enumerate() {
            assert!(
                (a - b).abs() < 1e-5,
                "full-sample 0.5x step {idx}: got {a}, expected {b}"
            );
        }
    }

    #[test]
    fn wide_speed_clamps_and_advances_at_exact_rates() {
        let frames = 256usize;
        let pcm: Vec<f32> = (0..frames)
            .flat_map(|i| {
                let v = i as f32;
                [v, v]
            })
            .collect();
        let center = std::f32::consts::FRAC_1_SQRT_2;

        // Slow extreme: 0.0625x (clamped from below too)
        let mut slow = SampleRegion::new(48_000.0);
        assert!(slow.load_stereo(pcm.clone(), 48_000.0));
        assert!(slow.set_parameter(0, 0.001));
        assert_eq!(slow.target_parameter(0), Some(0.0625));
        slow.trigger();
        for step in 0..32 {
            let s = slow.process_sample();
            assert!(s[0].is_finite() && s[1].is_finite());
            let expected = (step as f32 * 0.0625) * center;
            assert!(
                (s[0] - expected).abs() < 1e-4,
                "0.0625x step {step}: got {}, expected {expected}",
                s[0]
            );
        }

        // Fast extreme: 16.0x (clamped from above too)
        let mut fast = SampleRegion::new(48_000.0);
        assert!(fast.load_stereo(pcm, 48_000.0));
        assert!(fast.set_parameter(0, 64.0));
        assert_eq!(fast.target_parameter(0), Some(16.0));
        fast.trigger();
        for step in 0..16 {
            let s = fast.process_sample();
            assert!(s[0].is_finite() && s[1].is_finite());
            let expected = (step as f32 * 16.0) * center;
            assert!(
                (s[0] - expected).abs() < 1e-3,
                "16.0x step {step}: got {}, expected {expected}",
                s[0]
            );
        }
    }

    #[test]
    fn ping_pong_bounces_smoothly_like_triangle_wave_across_block_sizes() {
        // Linear ramp 0.0 ..= 1.0 over 32 frames (span = 31)
        let frames = 32usize;
        let pcm: Vec<f32> = (0..frames)
            .flat_map(|i| {
                let v = i as f32 / (frames - 1) as f32;
                [v, v]
            })
            .collect();
        let center = std::f32::consts::FRAC_1_SQRT_2;

        // 1. Exact integer-step triangle wave at speed = 1.0: 0, 1, ..., 31, 30, ..., 1, 0, 1, ...
        let mut player = SampleRegion::new(8_000.0);
        assert!(player.load_stereo(pcm.clone(), 8_000.0));
        assert!(player.set_parameter(12, 1.0)); // pingPong = on
        assert_eq!(player.target_parameter(12), Some(1.0));
        player.trigger();
        let seq: Vec<f32> = (0..130)
            .map(|_| player.process_sample()[0] / center * (frames - 1) as f32)
            .collect();
        for (i, &val) in seq.iter().enumerate() {
            let cycle = i % 62;
            let expected = if cycle <= 31 {
                cycle as f32
            } else {
                (62 - cycle) as f32
            };
            assert!(
                (val - expected).abs() < 1e-4,
                "pingPong 1.0x step {i}: got {val}, expected {expected}"
            );
        }

        // 2. Smooth triangle-wave continuity across fractional/fast speeds and block sizes 17, 64, 128
        for speed in [0.7f32, 1.35, 3.25, 16.0] {
            let mut full_seq = Vec::new();
            for block_size in [17usize, 64, 128] {
                let mut p = SampleRegion::new(48_000.0);
                assert!(p.load_stereo(pcm.clone(), 48_000.0));
                assert!(p.set_parameter(0, speed));
                assert!(p.set_parameter(12, 1.0));
                p.trigger();

                let mut out = Vec::with_capacity(block_size * 4);
                for _ in 0..4 {
                    for _ in 0..block_size {
                        let s = p.process_sample();
                        assert!(s[0].is_finite() && s[1].is_finite());
                        out.push(s[0] / center);
                    }
                }
                let max_step = out
                    .windows(2)
                    .map(|w| (w[1] - w[0]).abs())
                    .fold(0.0f32, f32::max);
                let expected_max_step = speed / (frames - 1) as f32 + 1e-4;
                assert!(
                    max_step <= expected_max_step,
                    "pingPong speed={speed} block={block_size} had discontinuity: max_step={max_step} > {expected_max_step}"
                );
                if block_size == 17 {
                    full_seq = out;
                } else {
                    // Block size must never alter sample-accurate playback trajectory
                    for (idx, (&a, &b)) in full_seq.iter().zip(out.iter()).enumerate() {
                        assert!(
                            (a - b).abs() < 1e-6,
                            "pingPong speed={speed} diverged across block sizes at {idx}: {a} vs {b}"
                        );
                    }
                }
            }
        }

        // 3. Turning pingPong off or resetting restores forward direction cleanly
        player.set_parameter(12, 0.0);
        player.reset();
        player.trigger();
        let wrap_seq: Vec<f32> = (0..35)
            .map(|_| player.process_sample()[0] / center * (frames - 1) as f32)
            .collect();
        assert!((wrap_seq[31] - 31.0).abs() < 1e-4);
        assert!(wrap_seq[32].abs() < 1e-4, "pingPong=0 must wrap back to 0");
    }
    fn approx_eq(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn cubic_hermite_is_exact_at_integers_and_on_linear_ramps() {
        assert_eq!(catmull_rom(1.0, 2.0, 3.0, 4.0, 0.0), 2.0);
        assert!(approx_eq(catmull_rom(1.0, 2.0, 3.0, 4.0, 1.0), 3.0, 1e-6));
        for t in [0.0_f32, 0.25, 0.5, 0.75, 1.0] {
            let expected = 2.0 + t;
            assert!(
                approx_eq(catmull_rom(1.0, 2.0, 3.0, 4.0, t), expected, 1e-6),
                "linear ramp mismatch at t={t}"
            );
        }

        let frames = 64usize;
        let mut pcm = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let v = i as f32;
            pcm.push(v);
            pcm.push(-v);
        }
        let mut player = SampleRegion::new(8_000.0);
        assert!(player.load_stereo(pcm, 8_000.0));

        // Non-wrapping region: exact at integers and fractional linear reads.
        for step in 0..200 {
            let pos = 2.0 + step as f64 * 0.23;
            let expected = pos.clamp(2.0, 58.0) as f32;
            let out = player.read_in_region(pos, 2, 58, false);
            assert!(approx_eq(out[0], expected, 1e-4), "pos={pos}: {out:?}");
            assert!(approx_eq(out[1], -expected, 1e-4), "pos={pos}: {out:?}");
        }
        // Pre-roll stays within [0, region_start] and remains exact on the ramp.
        for step in 0..30 {
            let pos = step as f64 * 0.17;
            let out = player.read_in_region(pos, 6, 58, false);
            let expected = pos.clamp(0.0, 6.0) as f32;
            assert!(approx_eq(out[0], expected, 1e-4));
        }
        // Wrapped integer positions are exact sample values.
        for i in 2..=58 {
            let out = player.read_in_region(i as f64, 2, 58, true);
            assert_eq!(out, [i as f32, -(i as f32)]);
        }
    }

    #[test]
    fn cubic_hermite_handles_loop_seams_and_tiny_buffers_safely() {
        let mut constant = SampleRegion::new(8_000.0);
        assert!(constant.load_stereo(
            vec![0.25, -0.5, 0.25, -0.5, 0.25, -0.5, 0.25, -0.5],
            8_000.0
        ));
        for wrap in [false, true] {
            for pos in [-1.0, 0.0, 0.37, 1.5, 2.999, 3.25, 4.0, 5.0] {
                let out = constant.read_in_region(pos, 0, 3, wrap);
                assert!(out.iter().all(|v| v.is_finite()));
                assert!(
                    approx_eq(out[0], 0.25, 1e-6) && approx_eq(out[1], -0.5, 1e-6),
                    "constant signal changed at pos={pos} wrap={wrap}: {out:?}"
                );
            }
        }

        // One-sample buffer: every tap clamps to frame 0 and never panics.
        let mut one = SampleRegion::new(8_000.0);
        one.stereo = Arc::new(vec![0.5, -0.25]);
        for wrap in [false, true] {
            for pos in [-2.0, 0.0, 0.5, 1.0, 2.0] {
                let out = one.read_in_region(pos, 0, 0, wrap);
                assert!(out.iter().all(|v| v.is_finite()));
            }
            assert_eq!(one.read_in_region(0.0, 0, 0, wrap), [0.5, -0.25]);
        }

        // Two-sample buffer: integer positions remain exact across the loop seam.
        let mut two = SampleRegion::new(8_000.0);
        two.stereo = Arc::new(vec![0.25, -0.25, 0.75, -0.75]);
        for wrap in [false, true] {
            for pos in [-1.0, 0.0, 0.5, 1.0, 1.5, 2.0, 3.0] {
                let out = two.read_in_region(pos, 0, 1, wrap);
                assert!(out.iter().all(|v| v.is_finite()));
            }
            assert_eq!(two.read_in_region(0.0, 0, 1, wrap), [0.25, -0.25]);
            assert_eq!(two.read_in_region(1.0, 0, 1, wrap), [0.75, -0.75]);
        }
    }

    #[test]
    fn cubic_hermite_beats_linear_on_fractional_high_frequency_sine() {
        let frames = 1024usize;
        let freq = 0.17_f32;
        let two_pi = std::f32::consts::TAU;
        let mut pcm = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let v = (two_pi * freq * i as f32).sin();
            pcm.push(v);
            pcm.push(-v);
        }
        let mut player = SampleRegion::new(48_000.0);
        assert!(player.load_stereo(pcm.clone(), 48_000.0));

        let mut cubic_sq = 0.0_f64;
        let mut linear_sq = 0.0_f64;
        let mut count = 0usize;
        let mut pos = 4.0_f64;
        while pos < (frames - 5) as f64 {
            let frac = (pos - pos.floor()) as f32;
            let i0 = pos.floor() as usize;
            let expected = (two_pi * freq * pos as f32).sin();
            let cubic = player.read_in_region(pos, 0, frames - 1, false)[0];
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
    fn cubic_hermite_looping_region_preserves_seam_continuity_without_attack_ringing() {
        // Periodic sine wave: value continuity across the loop seam (hi -> lo)
        // holds exactly at both endpoints.
        let period = 16usize;
        let two_pi = std::f32::consts::TAU;
        let mut pcm = Vec::with_capacity(period * 2);
        for i in 0..period {
            let v = (two_pi * i as f32 / period as f32).sin();
            pcm.push(v);
            pcm.push(v);
        }
        let mut player = SampleRegion::new(48_000.0);
        assert!(player.load_stereo(pcm, 48_000.0));

        let eps = 1e-3_f64;
        let at_start = player.read_in_region(0.0, 0, period - 1, true)[0];
        let at_seam_end = player.read_in_region(period as f64, 0, period - 1, true)[0];
        let just_before_seam = player.read_in_region(period as f64 - eps, 0, period - 1, true)[0];
        assert!(
            (at_seam_end - at_start).abs() < 1e-5,
            "loop seam value mismatch: start={at_start}, end={at_seam_end}"
        );
        assert!(
            (just_before_seam - at_start).abs() < 0.01,
            "loop seam jumped before wrap: before={just_before_seam}, start={at_start}"
        );
    }
}
