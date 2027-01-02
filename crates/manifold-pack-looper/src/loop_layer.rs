//! Looping substrate: a rolling capture ring, a double-buffered loop buffer,
//! a playhead and the `LoopLayer` that composes them into one audio-domain
//! node kernel. Storage is prepared from the authored capacity off the audio
//! callback; commits copy a bounded number of frames per block.
//!
//! Behavior follows the legacy `LoopBuffer`/`Playhead` primitives and
//! `LoopPlaybackNode` (seek crossfade, 4,410-frame seam crossfade, stop resets
//! the playhead), and Main's layer bundle (overdub length policy). Main's
//! looper builds its four layers on this module so there is one owner of the
//! looping DSP.

pub const COPY_PER_BLOCK: usize = 4096;
pub const CAPTURE_PEAK_BLOCK: usize = 64;
pub const CAPTURE_COARSE_FACTOR: usize = 16;
pub const CAPTURE_COARSE_BLOCK: usize = CAPTURE_PEAK_BLOCK * CAPTURE_COARSE_FACTOR;
pub const SEAM_CROSSFADE_FRAMES: usize = 4410;
pub const SEEK_CROSSFADE_FRAMES: u32 = 64;
/// Mandatory overlap crossfade length for record↔loop mode switches, commit swaps, and undo swaps.
pub const MODE_CROSSFADE_FRAMES: usize = 256;
pub const CMD_LOOP_UNDO: u32 = 1;
/// Queue an explicit one-shot quantized loop action:
/// `args = [actionCode, quantizeBeats?]`, where `actionCode` is:
/// `0 = cancelPending`, `1 = play`, `2 = stop`, `3 = toggleMute`,
/// `4 = clear`, `5 = muteOn`, `6 = muteOff`.
pub const CMD_LOOP_QUEUE_ACTION: u32 = 2;

/// Rolling interleaved-stereo capture ring with a 2-level prepared peak pyramid
/// (64-frame fine blocks + 1024-frame coarse blocks) so a presentation can ask
/// for exact peaks over any age span (even 16-bar strips) in O(span / 1024)
/// without dropping transients or scanning the ring.
pub struct CaptureRing {
    pcm: Vec<f32>,
    peaks: Vec<f32>,
    coarse_peaks: Vec<f32>,
    write: usize,
    captured: usize,
}

impl CaptureRing {
    pub fn new(frames: usize) -> Self {
        let frames = frames.max(1);
        let fine_blocks = frames.div_ceil(CAPTURE_PEAK_BLOCK);
        let coarse_blocks = frames.div_ceil(CAPTURE_COARSE_BLOCK);
        Self {
            pcm: vec![0.0; frames * 2],
            peaks: vec![0.0; fine_blocks],
            coarse_peaks: vec![0.0; coarse_blocks],
            write: 0,
            captured: 0,
        }
    }
    pub fn capacity(&self) -> usize {
        self.pcm.len() / 2
    }
    /// Frames currently retained, up to the capacity.
    pub fn captured(&self) -> usize {
        self.captured
    }
    pub fn write_index(&self) -> usize {
        self.write
    }
    pub fn clear(&mut self) {
        self.write = 0;
        self.captured = 0;
    }
    pub fn write(&mut self, left: f32, right: f32) {
        let frame = self.write;
        self.pcm[frame * 2] = left;
        self.pcm[frame * 2 + 1] = right;
        let block = frame / CAPTURE_PEAK_BLOCK;
        let coarse = frame / CAPTURE_COARSE_BLOCK;
        let magnitude = left.abs().max(right.abs());
        if frame.is_multiple_of(CAPTURE_PEAK_BLOCK) {
            self.peaks[block] = magnitude;
        } else {
            self.peaks[block] = self.peaks[block].max(magnitude);
        }
        if frame.is_multiple_of(CAPTURE_COARSE_BLOCK) {
            self.coarse_peaks[coarse] = magnitude;
        } else {
            self.coarse_peaks[coarse] = self.coarse_peaks[coarse].max(magnitude);
        }
        self.write = (frame + 1) % self.capacity();
        self.captured = (self.captured + 1).min(self.capacity());
    }
    /// Physical frame index of the sample written `age` frames ago.
    pub fn physical(&self, age: usize) -> usize {
        let capacity = self.capacity();
        (self.write + capacity - 1 - age % capacity) % capacity
    }
    pub fn sample(&self, physical: usize, channel: usize) -> f32 {
        self.pcm[physical * 2 + channel]
    }
    /// Physical start of the most recent `frames` frames.
    pub fn start_of_recent(&self, frames: usize) -> usize {
        let capacity = self.capacity();
        (self.write + capacity - frames.min(capacity) % capacity) % capacity
    }
    /// Peak magnitude between `start_ago` and `end_ago` frames ago.
    pub fn peak(&self, start_ago: usize, end_ago: usize) -> f32 {
        let capacity = self.capacity();
        let mut age = start_ago.min(self.captured);
        let end = end_ago.min(self.captured);
        let dirty_fine = if self.write.is_multiple_of(CAPTURE_PEAK_BLOCK) {
            None
        } else {
            Some(self.write / CAPTURE_PEAK_BLOCK)
        };
        let dirty_coarse = if self.write.is_multiple_of(CAPTURE_COARSE_BLOCK) {
            None
        } else {
            Some(self.write / CAPTURE_COARSE_BLOCK)
        };
        let mut peak = 0.0_f32;
        while age < end {
            let physical = (self.write + capacity - 1 - age) % capacity;
            // Fast path: full clean 1024-frame coarse pyramid block
            let coarse = physical / CAPTURE_COARSE_BLOCK;
            let coarse_start = coarse * CAPTURE_COARSE_BLOCK;
            let coarse_size = (capacity - coarse_start).min(CAPTURE_COARSE_BLOCK);
            let coarse_run = (physical - coarse_start + 1).min(end - age);
            if coarse_run == coarse_size && dirty_coarse != Some(coarse) {
                peak = peak.max(self.coarse_peaks[coarse]);
                age += coarse_run;
                continue;
            }
            // Mid path: full clean 64-frame fine pyramid block
            let block = physical / CAPTURE_PEAK_BLOCK;
            let block_start = block * CAPTURE_PEAK_BLOCK;
            let block_size = (capacity - block_start).min(CAPTURE_PEAK_BLOCK);
            let run = (physical - block_start + 1).min(end - age);
            if run == block_size && dirty_fine != Some(block) {
                peak = peak.max(self.peaks[block]);
            } else {
                for offset in 0..run {
                    let frame = physical - offset;
                    peak = peak.max(self.pcm[frame * 2].abs());
                    peak = peak.max(self.pcm[frame * 2 + 1].abs());
                }
            }
            age += run;
        }
        peak.min(1.0)
    }
    /// Copy the most recent `frames` frames in chronological order.
    pub fn copy_recent_interleaved(&self, frames: usize, output: &mut [f32]) -> usize {
        let frames = frames.min(self.captured).min(output.len() / 2);
        let start = self.start_of_recent(frames);
        for frame in 0..frames {
            let physical = (start + frame) % self.capacity();
            output[frame * 2] = self.pcm[physical * 2];
            output[frame * 2 + 1] = self.pcm[physical * 2 + 1];
        }
        frames
    }
}

struct Commit {
    requested: usize,
    target: usize,
    copied: usize,
    rescued: usize,
    start: usize,
    overdub: bool,
    overdub_feedback: f32,
}

struct Loading {
    frames: usize,
    copied: usize,
    bars: f32,
    position: f64,
    playing: bool,
}

/// Double-buffered loop storage. A commit or load fills the inactive buffer
/// over several blocks and swaps it in when complete, so the audible loop is
/// never partially overwritten.
pub struct LoopBuffer {
    loops: [Vec<f32>; 2],
    active: usize,
    length: usize,
    bars: f32,
    undo_slot: usize,
    undo_length: usize,
    undo_bars: f32,
    undo_available: bool,
    commit: Option<Commit>,
    loading: Option<Loading>,
    /// Bumped on every swap or clear, so a host copying the loop can tell
    /// that the PCM it read belongs to one committed take.
    generation: u64,
}

/// Result of finishing a bounded copy step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyStep {
    Idle,
    Pending,
    Swapped,
}

impl LoopBuffer {
    pub fn new(frames: usize) -> Self {
        let frames = frames.max(1);
        Self {
            loops: [vec![0.0; frames * 2], vec![0.0; frames * 2]],
            active: 0,
            length: 0,
            bars: 0.0,
            undo_slot: 1,
            undo_length: 0,
            undo_bars: 0.0,
            undo_available: false,
            commit: None,
            loading: None,
            generation: 0,
        }
    }
    pub fn capacity(&self) -> usize {
        self.loops[0].len() / 2
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn active_slot(&self) -> usize {
        self.active
    }
    pub fn can_undo(&self) -> bool {
        self.undo_available && !self.busy()
    }
    pub fn length(&self) -> usize {
        self.length
    }
    pub fn bars(&self) -> f32 {
        self.bars
    }
    pub fn busy(&self) -> bool {
        self.commit.is_some() || self.loading.is_some()
    }
    /// Fraction of a pending commit that has been copied, 0 when idle.
    pub fn pending(&self) -> f32 {
        self.commit
            .as_ref()
            .map_or(0.0, |c| (c.copied + 1) as f32 / c.target as f32)
    }
    pub fn sample(&self, frame: usize, channel: usize) -> f32 {
        self.loops[self.active][frame * 2 + channel]
    }
    /// Read a sample from a specific internal bank slot (used for overlap crossfades).
    pub fn sample_slot(&self, slot: usize, frame: usize, channel: usize) -> f32 {
        self.loops[slot & 1][frame * 2 + channel]
    }
    pub fn active_pcm(&self) -> &[f32] {
        &self.loops[self.active][..self.length * 2]
    }
    pub fn clear(&mut self) {
        self.commit = None;
        self.loading = None;
        if self.length > 0 {
            self.undo_slot = self.active;
            self.undo_length = self.length;
            self.undo_bars = self.bars;
            self.undo_available = true;
        }
        self.length = 0;
        self.bars = 0.0;
        self.generation += 1;
    }
    /// 1-level O(1) non-destructive Undo/Redo swap across the pre-allocated double buffer.
    /// Returns `Some((previous_active_slot, previous_length))` on success for overlap crossfading.
    pub fn undo(&mut self) -> Option<(usize, usize)> {
        if self.busy() || !self.undo_available {
            return None;
        }
        let prev_slot = self.active;
        let prev_length = self.length;
        let prev_bars = self.bars;
        self.active = self.undo_slot;
        self.length = self.undo_length;
        self.bars = self.undo_bars;
        self.undo_slot = prev_slot;
        self.undo_length = prev_length;
        self.undo_bars = prev_bars;
        self.generation += 1;
        Some((prev_slot, prev_length))
    }
    /// Schedule a commit of the most recent `frames` frames of `ring`. With
    /// overdub the existing loop is summed in; the longer length wins unless
    /// `length_wins` asks for the incoming length.
    pub fn begin_commit(
        &mut self,
        ring: &CaptureRing,
        frames: usize,
        bars: f32,
        overdub: bool,
        length_wins: bool,
    ) -> bool {
        self.begin_commit_with_feedback(ring, frames, bars, overdub, length_wins, 1.0)
    }

    pub fn begin_commit_with_feedback(
        &mut self,
        ring: &CaptureRing,
        frames: usize,
        bars: f32,
        overdub: bool,
        length_wins: bool,
        overdub_feedback: f32,
    ) -> bool {
        if frames == 0 || self.busy() {
            return false;
        }
        let requested = frames.min(ring.capacity()).min(self.capacity());
        let target = if overdub && self.length > 0 && !length_wins {
            self.length.max(requested)
        } else {
            requested
        };
        self.commit = Some(Commit {
            requested,
            target,
            copied: 0,
            rescued: 0,
            start: ring.start_of_recent(requested),
            overdub,
            overdub_feedback: overdub_feedback.clamp(0.0, 1.0),
        });
        self.bars = bars;
        true
    }
    /// Copy any pending commit frames sourced from `ring.write_index()` before
    /// a new capture sample overwrites that ring slot.
    pub fn preserve_before_write(&mut self, ring: &CaptureRing) {
        let Some(job) = self.commit.as_mut() else {
            return;
        };
        let capacity = ring.capacity();
        let write_idx = ring.write_index();
        let offset = (write_idx + capacity - job.start) % capacity;
        if offset >= job.requested || offset < job.rescued {
            return;
        }
        let next = 1 - self.active;
        let mut frame = offset;
        while frame < job.target {
            if frame >= job.copied {
                for channel in 0..2 {
                    let incoming = ring.sample(write_idx, channel);
                    let previous = if job.overdub && self.length > 0 {
                        self.loops[self.active][(frame % self.length) * 2 + channel]
                            * job.overdub_feedback
                    } else {
                        0.0
                    };
                    self.loops[next][frame * 2 + channel] = previous + incoming;
                }
            }
            frame += job.requested;
        }
        job.rescued = offset + 1;
    }
    /// Copy up to `COPY_PER_BLOCK` frames of a pending commit. Returns
    /// `Swapped` on the block that completes it.
    pub fn copy_commit(&mut self, ring: &CaptureRing) -> CopyStep {
        let Some(mut job) = self.commit.take() else {
            return CopyStep::Idle;
        };
        let end = (job.copied + COPY_PER_BLOCK).min(job.target);
        let next = 1 - self.active;
        let capacity = ring.capacity();
        for frame in job.copied..end {
            if frame % job.requested < job.rescued {
                continue;
            }
            let source = (job.start + frame % job.requested) % capacity;
            for channel in 0..2 {
                let incoming = ring.sample(source, channel);
                let previous = if job.overdub && self.length > 0 {
                    self.loops[self.active][(frame % self.length) * 2 + channel]
                        * job.overdub_feedback
                } else {
                    0.0
                };
                self.loops[next][frame * 2 + channel] = previous + incoming;
            }
        }
        job.copied = end;
        if end == job.target {
            self.undo_slot = self.active;
            self.undo_length = self.length;
            self.undo_bars = self.bars;
            self.undo_available = true;
            self.active = next;
            self.length = job.target;
            self.generation += 1;
            CopyStep::Swapped
        } else {
            self.commit = Some(job);
            CopyStep::Pending
        }
    }
    pub fn begin_load(&mut self, frames: usize, bars: f32, position: f64, playing: bool) -> bool {
        if frames == 0
            || frames > self.capacity()
            || self.busy()
            || !bars.is_finite()
            || !position.is_finite()
            || bars < 0.0
            || !(0.0..=1.0).contains(&position)
        {
            return false;
        }
        self.loading = Some(Loading {
            frames,
            copied: 0,
            bars,
            position,
            playing,
        });
        true
    }
    pub fn load_chunk(&mut self, offset: usize, values: &[f32]) -> bool {
        let Some(job) = self.loading.as_mut() else {
            return false;
        };
        let frames = values.len() / 2;
        if offset != job.copied
            || !values.len().is_multiple_of(2)
            || frames == 0
            || frames > COPY_PER_BLOCK
            || offset + frames > job.frames
            || values.iter().any(|v| !v.is_finite())
        {
            self.loading = None;
            return false;
        }
        let next = 1 - self.active;
        self.loops[next][offset * 2..(offset + frames) * 2].copy_from_slice(values);
        job.copied += frames;
        true
    }
    /// Swap a fully loaded buffer in. Returns the saved playhead position
    /// (frames) and playing flag for the caller to apply.
    pub fn finish_load(&mut self) -> Option<(f64, bool)> {
        let job = self.loading.take()?;
        if job.copied != job.frames {
            return None;
        }
        self.undo_slot = self.active;
        self.undo_length = self.length;
        self.undo_bars = self.bars;
        self.undo_available = true;
        self.active = 1 - self.active;
        self.length = job.frames;
        self.bars = job.bars;
        self.generation += 1;
        Some((
            (job.position * job.frames as f64).rem_euclid(job.frames as f64),
            job.playing,
        ))
    }
    pub fn cancel_load(&mut self) {
        self.loading = None;
    }
    pub fn loading(&self) -> bool {
        self.loading.is_some()
    }
    pub fn peak(&self, start: usize, end: usize) -> f32 {
        let count = self.length;
        if count == 0 {
            return 0.0;
        }
        let first = start.min(count);
        let last = end.min(count);
        let stride = last.saturating_sub(first).div_ceil(64).max(1);
        let pcm = &self.loops[self.active];
        let mut peak: f32 = 0.0;
        for frame in (first..last).step_by(stride) {
            peak = peak.max(pcm[frame * 2].abs()).max(pcm[frame * 2 + 1].abs());
        }
        peak.min(1.0)
    }
    pub fn copy_interleaved(&self, start: usize, output: &mut [f32]) -> usize {
        if start >= self.length {
            return 0;
        }
        let frames = (output.len() / 2).min(self.length - start);
        output[..frames * 2]
            .copy_from_slice(&self.loops[self.active][start * 2..(start + frames) * 2]);
        frames
    }
}

/// Fractional playhead with speed, direction, seek crossfade, and optional
/// pitch-preserving dual-grain OLA time-stretch (`stretch_mode != 0`).
pub struct Playhead {
    pub position: f64,
    seek_source: f64,
    seek_remaining: u32,
    pub speed: f32,
    pub reversed: bool,
    pub stretch_mode: u8,
    grain_phase: f64,
    grain_a_anchor: f64,
    grain_b_anchor: f64,
}

impl Default for Playhead {
    fn default() -> Self {
        Self {
            position: 0.0,
            seek_source: 0.0,
            seek_remaining: 0,
            speed: 1.0,
            reversed: false,
            stretch_mode: 0,
            grain_phase: 0.0,
            grain_a_anchor: 0.0,
            grain_b_anchor: 0.0,
        }
    }
}

impl Playhead {
    pub fn increment(&self) -> f32 {
        if self.reversed {
            -self.speed
        } else {
            self.speed
        }
    }
    pub fn reset(&mut self) {
        self.position = 0.0;
        self.seek_remaining = 0;
        self.grain_phase = 0.0;
        self.grain_a_anchor = 0.0;
        self.grain_b_anchor = 0.0;
    }
    pub fn seek_remaining(&self) -> u32 {
        self.seek_remaining
    }
    /// Wrap into a new length after a commit or load.
    pub fn fit(&mut self, length: usize) {
        self.position = if length == 0 {
            0.0
        } else {
            self.position.rem_euclid(length as f64)
        };
        self.seek_remaining = 0;
        self.grain_a_anchor = self.position;
        self.grain_b_anchor = self.position;
    }
    /// Jump to a normalized position, crossfading from the old one when the
    /// jump is audible.
    pub fn seek(&mut self, normalized: f32, length: usize) {
        let next = (normalized.clamp(0.0, 1.0) as f64 * length.saturating_sub(1) as f64).floor();
        if length > 0 && (next - self.position).abs() > 1.0 {
            self.seek_source = self.position;
            self.seek_remaining = SEEK_CROSSFADE_FRAMES;
        } else {
            self.seek_remaining = 0;
        }
        self.position = next;
        self.grain_a_anchor = next;
        self.grain_b_anchor = next;
        self.grain_phase = 0.0;
    }

    fn read_linear(buffer: &LoopBuffer, pos: f64, channel: usize) -> f32 {
        let len = buffer.length();
        if len == 0 {
            return 0.0;
        }
        let wrapped = pos.rem_euclid(len as f64);
        let i0 = wrapped.floor() as usize % len;
        let i1 = (i0 + 1) % len;
        let frac = (wrapped - wrapped.floor()) as f32;
        let a = buffer.sample(i0, channel);
        let b = buffer.sample(i1, channel);
        a + (b - a) * frac
    }

    /// Read one stereo frame from `buffer` at the playhead and advance.
    /// When `stretch_mode != 0` (`1 = Beats`, `2 = WSOLA`) and `effective_ratio != 1.0`,
    /// uses zero-alloc dual-grain Hann OLA to preserve pitch while tracking tempo/speed.
    pub fn read_with_rate(
        &mut self,
        buffer: &LoopBuffer,
        sample_rate: f32,
        tempo_ratio: f32,
    ) -> [f32; 2] {
        let length = buffer.length();
        if length == 0 {
            return [0.0; 2];
        }
        let effective_speed = (self.speed * tempo_ratio).clamp(0.0, 4.0);
        let signed_inc = if self.reversed {
            -effective_speed
        } else {
            effective_speed
        };
        if self.stretch_mode != 0 && (effective_speed - 1.0).abs() > 1e-3 && effective_speed > 1e-4
        {
            let grain_ms = if self.stretch_mode == 1 {
                28.0_f64
            } else {
                42.0_f64
            };
            let grain_len = ((f64::from(sample_rate.max(8_000.0)) * grain_ms * 0.001).round()
                as usize)
                .clamp(256, (length / 2).max(256)) as f64;
            let half = grain_len * 0.5;
            let prev_phase = self.grain_phase;
            let next_phase = (prev_phase + 1.0) % grain_len;
            if next_phase < prev_phase {
                self.grain_a_anchor = self.position;
            }
            if prev_phase < half && next_phase >= half {
                self.grain_b_anchor = self.position;
            }
            let dir = if self.reversed { -1.0 } else { 1.0 };
            let pos_a = self.grain_a_anchor + dir * self.grain_phase;
            let phase_b = (self.grain_phase + half) % grain_len;
            let pos_b = self.grain_b_anchor + dir * phase_b;
            let win_a = 0.5 * (1.0 - (std::f64::consts::TAU * self.grain_phase / grain_len).cos());
            let win_b = 1.0 - win_a;
            let out = [
                (Self::read_linear(buffer, pos_a, 0) as f64 * win_a
                    + Self::read_linear(buffer, pos_b, 0) as f64 * win_b) as f32,
                (Self::read_linear(buffer, pos_a, 1) as f64 * win_a
                    + Self::read_linear(buffer, pos_b, 1) as f64 * win_b) as f32,
            ];
            self.grain_phase = next_phase;
            self.position = (self.position + signed_inc as f64).rem_euclid(length as f64);
            return out;
        }
        self.read_with_increment(buffer, signed_inc)
    }

    /// Read one stereo frame from `buffer` at the playhead and advance using `self.increment()`.
    pub fn read(&mut self, buffer: &LoopBuffer) -> [f32; 2] {
        let inc = self.increment();
        self.read_with_increment(buffer, inc)
    }

    /// Read one stereo frame from `buffer` and advance both playback and seek cursors by `increment`.
    pub fn read_with_increment(&mut self, buffer: &LoopBuffer, increment: f32) -> [f32; 2] {
        let length = buffer.length();
        if length == 0 {
            return [0.0; 2];
        }
        let index = self.position.floor() as usize;
        let mut out = [0.0; 2];
        for (channel, slot) in out.iter_mut().enumerate() {
            let mut sample = buffer.sample(index, channel);
            // LoopPlaybackNode blends the last SEAM_CROSSFADE_FRAMES into the
            // loop head when moving forward.
            if increment > 0.0
                && length > SEAM_CROSSFADE_FRAMES
                && index >= length - SEAM_CROSSFADE_FRAMES
            {
                let head_index = index - (length - SEAM_CROSSFADE_FRAMES);
                let head = buffer.sample(head_index, channel);
                let mix = head_index as f32 / SEAM_CROSSFADE_FRAMES as f32;
                sample = sample * (mix * std::f32::consts::FRAC_PI_2).cos()
                    + head * (mix * std::f32::consts::FRAC_PI_2).sin();
            }
            if self.seek_remaining > 0 {
                let source_index = self.seek_source.floor() as usize;
                let source = buffer.sample(source_index, channel);
                let t = 1.0 - self.seek_remaining as f32 / SEEK_CROSSFADE_FRAMES as f32;
                sample = source * (1.0 - t) + sample * t;
            }
            *slot = sample;
        }
        if self.seek_remaining > 0 {
            self.seek_source = (self.seek_source + increment as f64).rem_euclid(length as f64);
            self.seek_remaining -= 1;
        }
        self.position = (self.position + increment as f64).rem_euclid(length as f64);
        out
    }
}

/// One looping layer: capture ring, loop buffer and playhead with the
/// per-layer transport flags Main's bundle exposed, plus 1-level undo and
/// mandatory overlap crossfades across record↔loop and buffer swap boundaries.
pub struct LoopLayer {
    pub capture: CaptureRing,
    pub buffer: LoopBuffer,
    pub playhead: Playhead,
    pub playing: bool,
    pub muted: bool,
    pub volume: f32,
    xfade_remaining: usize,
    xfade_total: usize,
    xfade_use_slot: bool,
    xfade_from_slot: usize,
    xfade_from_length: usize,
    xfade_from_pos: f64,
    xfade_from_sample: [f32; 2],
    last_out: [f32; 2],
}

impl LoopLayer {
    pub fn new(frames: usize) -> Self {
        Self {
            capture: CaptureRing::new(frames),
            buffer: LoopBuffer::new(frames),
            playhead: Playhead::default(),
            playing: false,
            muted: false,
            volume: 1.0,
            xfade_remaining: 0,
            xfade_total: 0,
            xfade_use_slot: false,
            xfade_from_slot: 0,
            xfade_from_length: 0,
            xfade_from_pos: 0.0,
            xfade_from_sample: [0.0; 2],
            last_out: [0.0; 2],
        }
    }
    pub fn capacity(&self) -> usize {
        self.capture.capacity()
    }
    pub fn length(&self) -> usize {
        self.buffer.length()
    }
    pub fn can_undo(&self) -> bool {
        self.buffer.can_undo()
    }
    /// Normalized playhead position, 0 when empty.
    pub fn position(&self) -> f64 {
        if self.buffer.length() == 0 {
            0.0
        } else {
            self.playhead.position / self.buffer.length() as f64
        }
    }
    pub fn write_capture(&mut self, left: f32, right: f32) {
        self.buffer.preserve_before_write(&self.capture);
        self.capture.write(left, right);
    }
    pub fn capture_peak(&self, start_ago: usize, end_ago: usize) -> f32 {
        self.capture.peak(start_ago, end_ago)
    }
    fn start_slot_crossfade(&mut self, from_slot: usize, from_length: usize, from_pos: f64) {
        let fade = MODE_CROSSFADE_FRAMES
            .min(from_length)
            .min(self.buffer.length());
        if fade >= MODE_CROSSFADE_FRAMES {
            self.xfade_remaining = fade;
            self.xfade_total = fade;
            self.xfade_use_slot = true;
            self.xfade_from_slot = from_slot;
            self.xfade_from_length = from_length;
            self.xfade_from_pos = from_pos.rem_euclid(from_length as f64);
        }
    }
    fn start_sample_crossfade(&mut self, from: [f32; 2]) {
        if self.buffer.length() >= MODE_CROSSFADE_FRAMES {
            self.xfade_remaining = MODE_CROSSFADE_FRAMES;
            self.xfade_total = MODE_CROSSFADE_FRAMES;
            self.xfade_use_slot = false;
            self.xfade_from_sample = from;
        }
    }
    /// Trigger an overlap crossfade on an explicit record↔loop / overdub mode switch.
    pub fn trigger_mode_crossfade(&mut self) {
        if self.playing && self.buffer.length() >= MODE_CROSSFADE_FRAMES {
            self.start_sample_crossfade(self.last_out);
        }
    }
    /// Forget the loop and layer controls; the capture ring keeps rolling.
    pub fn clear(&mut self) {
        self.buffer.clear();
        self.playhead = Playhead::default();
        self.playing = false;
        self.muted = false;
        self.volume = 1.0;
        self.xfade_remaining = 0;
        self.last_out = [0.0; 2];
    }
    /// 1-level non-destructive Undo/Redo with overlap crossfade.
    pub fn undo(&mut self) -> bool {
        let old_pos = self.playhead.position;
        let was_playing = self.playing;
        let Some((old_slot, old_length)) = self.buffer.undo() else {
            return false;
        };
        let new_length = self.buffer.length();
        self.playhead.fit(new_length);
        self.playing = new_length > 0;
        if was_playing && old_length > 0 && new_length > 0 && old_slot != self.buffer.active_slot()
        {
            self.start_slot_crossfade(old_slot, old_length, old_pos);
        } else if new_length > 0 {
            self.start_sample_crossfade(self.last_out);
        } else {
            self.xfade_remaining = 0;
            self.last_out = [0.0; 2];
        }
        true
    }
    pub fn begin_commit(
        &mut self,
        frames: usize,
        bars: f32,
        overdub: bool,
        length_wins: bool,
    ) -> bool {
        self.begin_commit_with_feedback(frames, bars, overdub, length_wins, 1.0)
    }

    pub fn begin_commit_with_feedback(
        &mut self,
        frames: usize,
        bars: f32,
        overdub: bool,
        length_wins: bool,
        overdub_feedback: f32,
    ) -> bool {
        self.buffer.begin_commit_with_feedback(
            &self.capture,
            frames,
            bars,
            overdub,
            length_wins,
            overdub_feedback,
        )
    }
    /// Advance a pending commit; a completed commit starts playback with a
    /// mandatory overlap crossfade across the record→loop / overdub boundary.
    pub fn copy_commit(&mut self) {
        let old_slot = self.buffer.active_slot();
        let old_length = self.buffer.length();
        let old_pos = self.playhead.position;
        let was_playing = self.playing;
        if self.buffer.copy_commit(&self.capture) == CopyStep::Swapped {
            self.playhead.fit(self.buffer.length());
            self.playing = true;
            if was_playing && old_length > 0 && old_slot != self.buffer.active_slot() {
                self.start_slot_crossfade(old_slot, old_length, old_pos);
            } else if !was_playing && self.capture.captured() > 0 {
                let phys = self.capture.physical(0);
                let tail = [self.capture.sample(phys, 0), self.capture.sample(phys, 1)];
                if tail[0].abs().max(tail[1].abs()) > 1.0e-4 {
                    self.start_sample_crossfade(tail);
                }
            }
        }
    }
    pub fn begin_load(&mut self, frames: usize, bars: f32, position: f64, playing: bool) -> bool {
        self.buffer.begin_load(frames, bars, position, playing)
    }
    pub fn load_chunk(&mut self, offset: usize, values: &[f32]) -> bool {
        self.buffer.load_chunk(offset, values)
    }
    pub fn finish_load(&mut self) -> bool {
        let Some((position, playing)) = self.buffer.finish_load() else {
            return false;
        };
        self.playhead.position = position;
        self.playhead.seek_remaining = 0;
        self.xfade_remaining = 0;
        self.playing = playing;
        true
    }
    pub fn seek(&mut self, normalized: f32) {
        self.xfade_remaining = 0;
        self.playhead.seek(normalized, self.buffer.length());
    }
    pub fn stop(&mut self) {
        self.playing = false;
        self.playhead.reset();
        self.xfade_remaining = 0;
        self.last_out = [0.0; 2];
    }
    pub fn pause(&mut self) {
        self.playing = false;
        self.xfade_remaining = 0;
    }
    pub fn play(&mut self) {
        self.playing = self.buffer.length() > 0;
    }
    /// Gate output (pre-volume, muted to silence) and post-volume output.
    pub fn sample(&mut self) -> ([f32; 2], [f32; 2]) {
        self.sample_with_rate(48_000.0, 1.0)
    }

    /// Gate output and post-volume output with optional pitch-preserving tempo-follow ratio.
    pub fn sample_with_rate(&mut self, sample_rate: f32, tempo_ratio: f32) -> ([f32; 2], [f32; 2]) {
        if !self.playing || self.buffer.length() == 0 {
            self.last_out = [0.0; 2];
            return ([0.0; 2], [0.0; 2]);
        }
        let mut read = self
            .playhead
            .read_with_rate(&self.buffer, sample_rate, tempo_ratio);
        if self.xfade_remaining > 0 && self.xfade_total > 0 {
            let t = 1.0 - (self.xfade_remaining as f32 / self.xfade_total as f32);
            let old = if self.xfade_use_slot && self.xfade_from_length > 0 {
                let idx = self.xfade_from_pos.floor() as usize % self.xfade_from_length;
                let s = [
                    self.buffer.sample_slot(self.xfade_from_slot, idx, 0),
                    self.buffer.sample_slot(self.xfade_from_slot, idx, 1),
                ];
                let inc = self.playhead.increment() as f64;
                self.xfade_from_pos =
                    (self.xfade_from_pos + inc).rem_euclid(self.xfade_from_length as f64);
                s
            } else {
                self.xfade_from_sample
            };
            read[0] = old[0] * (1.0 - t) + read[0] * t;
            read[1] = old[1] * (1.0 - t) + read[1] * t;
            self.xfade_remaining -= 1;
        }
        let out = if self.muted { [0.0; 2] } else { read };
        self.last_out = out;
        (out, [out[0] * self.volume, out[1] * self.volume])
    }
}

/// Pending quantized transport action queued via `launchQuantizeBeats` or `CMD_LOOP_QUEUE_ACTION`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum PendingLoopAction {
    #[default]
    Idle,
    Play,
    Stop,
    ToggleMute,
    Clear,
    MuteOn,
    MuteOff,
}

impl PendingLoopAction {
    fn meter_code(self) -> f32 {
        match self {
            Self::Idle => 0.0,
            Self::Play => 1.0,
            Self::Stop => 2.0,
            Self::ToggleMute | Self::MuteOn | Self::MuteOff => 3.0,
            Self::Clear => 4.0,
        }
    }
}

/// The `loop-layer` graph node: a `LoopLayer` driven by control signals.
/// Inputs: audio, `commit` (bars; fires on its rise above zero), `play`
/// (a gate whose rising edge plays and falling edge pauses), `stop` and
/// `clear` triggers. Outputs: audio, normalized position, loop bars and a
/// playing gate. Tempo, overdub policy, volume, speed, direction, mute,
/// seek, overdub feedback, quantized launch, and stretch mode are parameters.
pub struct LoopLayerNode {
    layer: LoopLayer,
    sample_rate: f32,
    tempo: f32,
    recorded_tempo: f32,
    overdub: bool,
    length_wins: bool,
    overdub_feedback: f32,
    launch_quantize_beats: f32,
    seek: f32,
    pending_action: PendingLoopAction,
    pending_target_ppq: f64,
    pending_beats_remaining: f64,
    transport_span: manifold_node::TransportSpan,
    transport_playing: bool,
    commit: Edge,
    play: Edge,
    stop: Edge,
    clear: Edge,
}

#[derive(Clone, Copy, Debug, Default)]
struct Edge {
    high: bool,
}

impl Edge {
    fn rose(&mut self, high: bool) -> bool {
        let rose = high && !self.high;
        self.high = high;
        rose
    }
    fn step(&mut self, high: bool) -> (bool, bool) {
        let rose = high && !self.high;
        let fell = !high && self.high;
        self.high = high;
        (rose, fell)
    }
}

/// Frames in the capture ring and both loop buffers for one layer.
pub fn layer_frames(sample_rate: f32, capacity_seconds: f32) -> Option<usize> {
    let frames = crate::loop_capture::capacity_frames(sample_rate, capacity_seconds)?;
    frames.checked_mul(24).map(|_| frames)
}

impl LoopLayerNode {
    pub fn new(sample_rate: f32, capacity_seconds: f32) -> Option<Self> {
        let frames = layer_frames(sample_rate, capacity_seconds)?;
        Some(Self {
            layer: LoopLayer::new(frames),
            sample_rate,
            tempo: 120.0,
            recorded_tempo: 120.0,
            overdub: false,
            length_wins: false,
            overdub_feedback: 1.0,
            launch_quantize_beats: 0.0,
            seek: 0.0,
            pending_action: PendingLoopAction::Idle,
            pending_target_ppq: 0.0,
            pending_beats_remaining: 0.0,
            transport_span: manifold_node::TransportSpan::inactive(),
            transport_playing: false,
            commit: Edge::default(),
            play: Edge::default(),
            stop: Edge::default(),
            clear: Edge::default(),
        })
    }
    pub fn layer(&self) -> &LoopLayer {
        &self.layer
    }
    pub fn layer_mut(&mut self) -> &mut LoopLayer {
        &mut self.layer
    }
    pub fn capacity(&self) -> usize {
        self.layer.capacity()
    }
    pub fn tempo(&self) -> f32 {
        self.tempo
    }
    pub fn samples_per_bar(&self) -> f32 {
        self.sample_rate * 240.0 / self.tempo
    }
    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.tempo = value.clamp(20.0, 300.0),
            1 => {
                let next = value >= 0.5;
                if next != self.overdub {
                    self.overdub = next;
                    self.layer.trigger_mode_crossfade();
                }
            }
            2 => self.length_wins = value >= 0.5,
            3 => self.layer.volume = value.clamp(0.0, 2.0),
            4 => self.layer.playhead.speed = value.clamp(0.0, 4.0),
            5 => self.layer.playhead.reversed = value >= 0.5,
            6 => {
                let next_muted = value >= 0.5;
                if self.launch_quantize_beats > 0.0
                    && self.transport_span.valid
                    && self.transport_playing
                    && next_muted != self.layer.muted
                {
                    let action = if next_muted {
                        PendingLoopAction::MuteOn
                    } else {
                        PendingLoopAction::MuteOff
                    };
                    self.queue_action_at(
                        action,
                        self.launch_quantize_beats,
                        self.transport_span.start_ppq,
                    );
                } else {
                    self.layer.muted = next_muted;
                }
            }
            7 => {
                self.seek = value.clamp(0.0, 1.0);
                self.layer.seek(self.seek);
            }
            8 => self.overdub_feedback = value.clamp(0.0, 1.0),
            9 => self.launch_quantize_beats = value.clamp(0.0, 16.0),
            10 => self.layer.playhead.stretch_mode = value.round().clamp(0.0, 2.0) as u8,
            _ => return false,
        }
        true
    }
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            0 => self.tempo,
            1 => f32::from(self.overdub),
            2 => f32::from(self.length_wins),
            3 => self.layer.volume,
            4 => self.layer.playhead.speed,
            5 => f32::from(self.layer.playhead.reversed),
            6 => f32::from(self.layer.muted),
            7 => self.seek,
            8 => self.overdub_feedback,
            9 => self.launch_quantize_beats,
            10 => f32::from(self.layer.playhead.stretch_mode),
            _ => return None,
        })
    }
    /// Presentation meters: position, bars, playing, length in frames,
    /// pending commit progress, 1-level undo availability, and pending quantized action.
    pub fn meter(&self, band: usize) -> Option<f32> {
        Some(match band {
            0 => self.layer.position() as f32,
            1 => self.layer.buffer.bars(),
            2 => f32::from(self.layer.playing && self.layer.length() > 0),
            3 => self.layer.length() as f32,
            4 => self.layer.buffer.pending(),
            5 => f32::from(self.layer.can_undo()),
            6 => self.pending_action.meter_code(),
            _ => return None,
        })
    }
    pub fn undo(&mut self) -> bool {
        self.layer.undo()
    }
    pub fn apply_transport_span(&mut self, span: manifold_node::TransportSpan, playing: bool) {
        self.transport_span = span;
        self.transport_playing = playing;
        if span.valid && span.start_bpm.is_finite() && span.start_bpm >= 20.0 {
            self.tempo = (span.start_bpm as f32).clamp(20.0, 300.0);
        }
    }
    fn execute_action(&mut self, action: PendingLoopAction) {
        match action {
            PendingLoopAction::Idle => {}
            PendingLoopAction::Play => self.layer.play(),
            PendingLoopAction::Stop => self.layer.stop(),
            PendingLoopAction::ToggleMute => {
                self.layer.muted = !self.layer.muted;
                self.layer.trigger_mode_crossfade();
            }
            PendingLoopAction::MuteOn => {
                self.layer.muted = true;
                self.layer.trigger_mode_crossfade();
            }
            PendingLoopAction::MuteOff => {
                self.layer.muted = false;
                self.layer.trigger_mode_crossfade();
            }
            PendingLoopAction::Clear => {
                let volume = self.layer.volume;
                let speed = self.layer.playhead.speed;
                let reversed = self.layer.playhead.reversed;
                let stretch_mode = self.layer.playhead.stretch_mode;
                let muted = self.layer.muted;
                self.layer.clear();
                self.layer.volume = volume;
                self.layer.playhead.speed = speed;
                self.layer.playhead.reversed = reversed;
                self.layer.playhead.stretch_mode = stretch_mode;
                self.layer.muted = muted;
            }
        }
    }
    fn queue_action_at(
        &mut self,
        action: PendingLoopAction,
        quantize_beats: f32,
        current_ppq: f64,
    ) {
        if action == PendingLoopAction::Idle {
            self.pending_action = PendingLoopAction::Idle;
            return;
        }
        let q = f64::from(quantize_beats.clamp(0.0, 16.0));
        if q <= 1e-6 || !self.transport_span.valid || !self.transport_playing {
            self.pending_action = PendingLoopAction::Idle;
            self.execute_action(action);
            return;
        }
        let next_grid = ((current_ppq / q).floor() + 1.0) * q;
        self.pending_action = action;
        self.pending_target_ppq = next_grid;
        self.pending_beats_remaining = (next_grid - current_ppq).max(1e-9);
    }
    pub fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        if opcode == CMD_LOOP_UNDO {
            return args.is_empty() && self.undo();
        }
        if opcode == CMD_LOOP_QUEUE_ACTION {
            if args.is_empty() || !args.iter().all(|v| v.is_finite()) {
                return false;
            }
            let action = match args[0].round() as i32 {
                0 => PendingLoopAction::Idle,
                1 => PendingLoopAction::Play,
                2 => PendingLoopAction::Stop,
                3 => PendingLoopAction::ToggleMute,
                4 => PendingLoopAction::Clear,
                5 => PendingLoopAction::MuteOn,
                6 => PendingLoopAction::MuteOff,
                _ => return false,
            };
            let q = args
                .get(1)
                .copied()
                .unwrap_or(self.launch_quantize_beats)
                .clamp(0.0, 16.0);
            self.queue_action_at(action, q, self.transport_span.start_ppq);
            return true;
        }
        false
    }
    /// Restart playback from the loop head without erasing the loop or the
    /// capture history, for host processing resets.
    pub fn reset_processing(&mut self) {
        self.layer.playhead.reset();
        self.pending_action = PendingLoopAction::Idle;
        self.pending_beats_remaining = 0.0;
        self.commit = Edge::default();
        self.play = Edge::default();
        self.stop = Edge::default();
        self.clear = Edge::default();
    }
    /// Move the previous instance's audio history into this one when a live
    /// edit replaces the node. No allocation: buffers are swapped.
    /// Generation of the committed loop; changes on commit, load and clear.
    pub fn revision(&self) -> u64 {
        self.layer.buffer.generation()
    }
    /// Length of the committed loop when no commit or load is in flight.
    pub fn stable_length(&self) -> Option<usize> {
        (!self.layer.buffer.busy()).then_some(self.layer.buffer.length())
    }
    /// Copy committed loop frames from `start_frame`, interleaved stereo.
    pub fn copy_interleaved(&self, start_frame: usize, output: &mut [f32]) -> usize {
        if self.layer.buffer.busy() {
            return 0;
        }
        self.layer.buffer.copy_interleaved(start_frame, output)
    }
    /// Install a saved take as the committed loop before processing resumes:
    /// a control-thread operation that resamples to the engine rate, derives
    /// the bar count from the layer tempo and leaves the transport stopped.
    pub fn load_stereo(&mut self, stereo: Vec<f32>, source_rate: f32, sample_rate: f32) -> bool {
        if !source_rate.is_finite()
            || source_rate <= 1.0
            || !sample_rate.is_finite()
            || sample_rate <= 1.0
            || stereo.len() < 2
            || !stereo.len().is_multiple_of(2)
            || stereo.iter().any(|v| !v.is_finite())
        {
            return false;
        }
        let resampled = if (source_rate - sample_rate).abs() < 0.01 {
            stereo
        } else {
            let source_frames = stereo.len() / 2;
            let frames = ((source_frames as f64) * f64::from(sample_rate) / f64::from(source_rate))
                .round()
                .max(1.0) as usize;
            let mut out = vec![0.0; frames * 2];
            for frame in 0..frames {
                let position = frame as f64 * f64::from(source_rate) / f64::from(sample_rate);
                let i0 = (position.floor() as usize).min(source_frames - 1);
                let i1 = (i0 + 1).min(source_frames - 1);
                let t = (position - i0 as f64) as f32;
                for channel in 0..2 {
                    let a = stereo[i0 * 2 + channel];
                    let b = stereo[i1 * 2 + channel];
                    out[frame * 2 + channel] = a + (b - a) * t;
                }
            }
            out
        };
        let frames = resampled.len() / 2;
        if frames > self.layer.buffer.capacity() {
            return false;
        }
        let bars = frames as f32 / self.samples_per_bar().max(1.0);
        if !self.layer.begin_load(frames, bars, 0.0, false) {
            return false;
        }
        let mut offset = 0;
        while offset < frames {
            let end = (offset + COPY_PER_BLOCK).min(frames);
            if !self
                .layer
                .load_chunk(offset, &resampled[offset * 2..end * 2])
            {
                return false;
            }
            offset = end;
        }
        self.layer.finish_load()
    }

    pub fn transfer_from(&mut self, previous: &mut Self) -> bool {
        if self.capacity() != previous.capacity() || self.sample_rate != previous.sample_rate {
            return false;
        }
        let volume = self.layer.volume;
        let speed = self.layer.playhead.speed;
        let reversed = self.layer.playhead.reversed;
        let muted = self.layer.muted;
        std::mem::swap(&mut self.layer, &mut previous.layer);
        self.layer.volume = volume;
        self.layer.playhead.speed = speed;
        self.layer.playhead.reversed = reversed;
        self.layer.muted = muted;
        self.commit = previous.commit;
        self.play = previous.play;
        self.stop = previous.stop;
        self.clear = previous.clear;
        true
    }
    /// Advance a pending commit by one bounded step. Call once per block.
    pub fn begin_block(&mut self) {
        self.layer.copy_commit();
    }
    pub fn commit_bars(&mut self, bars: f32) -> bool {
        if !bars.is_finite() || bars <= 0.0 {
            return false;
        }
        let frames = (bars * self.samples_per_bar()).round().max(1.0) as usize;
        if self.layer.begin_commit_with_feedback(
            frames,
            bars,
            self.overdub,
            self.length_wins,
            self.overdub_feedback,
        ) {
            if !self.overdub || self.layer.length() == 0 {
                self.recorded_tempo = self.tempo;
            }
            true
        } else {
            false
        }
    }
    /// One frame inside a block of `block_frames`, advancing quantized transport
    /// boundaries sample-accurately when `launchQuantizeBeats > 0`.
    // Per-sample DSP kernel taking frame index, block length, stereo audio, and four control gates.
    #[allow(clippy::too_many_arguments)]
    pub fn process_sample_at(
        &mut self,
        frame: usize,
        block_frames: usize,
        input: [f32; 2],
        commit: f32,
        play: f32,
        stop: f32,
        clear: f32,
    ) -> [f32; 2] {
        let (current_ppq, step_beats, wrapped_boundary) = if self.transport_span.valid
            && block_frames > 0
        {
            let wrap = self.transport_span.loop_wrap_sample;
            if wrap >= 0 && (wrap as usize) < block_frames {
                let wrap_u = wrap as usize;
                let pre_span =
                    (self.transport_span.loop_end_ppq - self.transport_span.start_ppq).max(0.0);
                let post_span =
                    (self.transport_span.end_ppq - self.transport_span.loop_start_ppq).max(0.0);
                if frame < wrap_u {
                    let step = pre_span / wrap_u.max(1) as f64;
                    (
                        self.transport_span.start_ppq + step * frame as f64,
                        step,
                        false,
                    )
                } else {
                    let post_frames = (block_frames - wrap_u).max(1);
                    let step = post_span / post_frames as f64;
                    let post_idx = frame - wrap_u;
                    (
                        self.transport_span.loop_start_ppq + step * post_idx as f64,
                        step,
                        frame == wrap_u,
                    )
                }
            } else {
                let delta = (self.transport_span.end_ppq - self.transport_span.start_ppq).max(0.0);
                let step = delta / block_frames as f64;
                (
                    self.transport_span.start_ppq + step * frame as f64,
                    step,
                    false,
                )
            }
        } else {
            (0.0, 0.0, false)
        };

        if self.pending_action != PendingLoopAction::Idle
            && self.transport_span.valid
            && self.transport_playing
        {
            let wrap_crossed = wrapped_boundary
                && self.pending_target_ppq <= self.transport_span.loop_end_ppq + 1e-9;
            let non_wrap_crossed = self.transport_span.loop_wrap_sample < 0
                && current_ppq + 1e-9 >= self.pending_target_ppq;
            if wrap_crossed || non_wrap_crossed || self.pending_beats_remaining <= 1e-9 {
                let action = self.pending_action;
                self.pending_action = PendingLoopAction::Idle;
                self.pending_beats_remaining = 0.0;
                self.execute_action(action);
            } else {
                self.pending_beats_remaining = (self.pending_beats_remaining - step_beats).max(0.0);
            }
        }
        if self.commit.rose(commit > 0.0) {
            self.commit_bars(commit);
        }
        if self.clear.rose(clear >= 0.5) {
            self.queue_action_at(
                PendingLoopAction::Clear,
                self.launch_quantize_beats,
                current_ppq,
            );
        }
        if self.stop.rose(stop >= 0.5) {
            self.queue_action_at(
                PendingLoopAction::Stop,
                self.launch_quantize_beats,
                current_ppq,
            );
        }
        let (rose, fell) = self.play.step(play >= 0.5);
        if rose {
            self.queue_action_at(
                PendingLoopAction::Play,
                self.launch_quantize_beats,
                current_ppq,
            );
        } else if fell {
            self.layer.pause();
        }
        let tempo_ratio = if self.layer.playhead.stretch_mode != 0 && self.recorded_tempo > 1.0 {
            (self.tempo / self.recorded_tempo).clamp(0.25, 4.0)
        } else {
            1.0
        };
        let (_, out) = self.layer.sample_with_rate(self.sample_rate, tempo_ratio);
        self.layer.write_capture(input[0], input[1]);
        out
    }
    /// One frame: capture the input, apply control edges, and return the
    /// post-volume output.
    pub fn process_sample(
        &mut self,
        input: [f32; 2],
        commit: f32,
        play: f32,
        stop: f32,
        clear: f32,
    ) -> [f32; 2] {
        self.process_sample_at(0, 1, input, commit, play, stop, clear)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(layer: &mut LoopLayer, value: f32, frames: usize) {
        for _ in 0..frames {
            layer.write_capture(value, value);
        }
    }
    fn settle(layer: &mut LoopLayer) {
        while layer.buffer.busy() {
            layer.copy_commit();
        }
    }

    #[test]
    fn commit_takes_the_most_recent_frames_and_starts_playback() {
        let mut layer = LoopLayer::new(10_000);
        fill(&mut layer, 0.1, 3_000);
        fill(&mut layer, 0.5, 2_000);
        assert!(layer.begin_commit(2_000, 1.0, false, false));
        assert!(!layer.playing);
        settle(&mut layer);
        assert!(layer.playing);
        assert_eq!(layer.length(), 2_000);
        assert!((layer.sample().1[0] - 0.5).abs() < 1e-6);
        assert!((layer.buffer.peak(0, 2_000) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn commit_copies_a_bounded_number_of_frames_per_block() {
        let mut layer = LoopLayer::new(20_000);
        fill(&mut layer, 0.2, 20_000);
        assert!(layer.begin_commit(10_000, 1.0, false, false));
        layer.copy_commit();
        assert_eq!(layer.length(), 0, "audible loop untouched mid-copy");
        assert!(layer.buffer.pending() > 0.4 && layer.buffer.pending() < 0.42);
        layer.copy_commit();
        layer.copy_commit();
        assert_eq!(layer.length(), 10_000);
    }

    #[test]
    fn overdub_sums_into_the_existing_loop_and_longer_length_wins_unless_asked() {
        let mut layer = LoopLayer::new(10_000);
        fill(&mut layer, 0.1, 2_000);
        assert!(layer.begin_commit(2_000, 1.0, false, false));
        settle(&mut layer);
        fill(&mut layer, 0.2, 1_000);
        assert!(layer.begin_commit(1_000, 0.5, true, false));
        settle(&mut layer);
        assert_eq!(layer.length(), 2_000, "longer existing loop wins");
        assert!((layer.buffer.sample(0, 0) - 0.3).abs() < 1e-6);
        assert!(
            (layer.buffer.sample(1_500, 0) - 0.3).abs() < 1e-6,
            "short take repeats"
        );
        fill(&mut layer, 0.3, 500);
        assert!(layer.begin_commit(500, 0.25, true, true));
        settle(&mut layer);
        assert_eq!(layer.length(), 500, "incoming length wins when asked");
        assert!((layer.buffer.sample(0, 0) - 0.6).abs() < 1e-6);
    }

    #[test]
    fn commit_wraps_around_the_capture_ring_edge() {
        let mut layer = LoopLayer::new(1_000);
        for frame in 0..1_500 {
            layer.write_capture(frame as f32, 0.0);
        }
        assert!(layer.begin_commit(300, 1.0, false, false));
        settle(&mut layer);
        assert_eq!(layer.buffer.sample(0, 0), 1_200.0);
        assert_eq!(layer.buffer.sample(299, 0), 1_499.0);
    }

    #[test]
    fn playhead_steps_at_speed_reverses_and_crossfades_a_seek() {
        let mut layer = LoopLayer::new(16);
        for frame in 0..8 {
            layer.write_capture(frame as f32, frame as f32);
        }
        assert!(layer.begin_commit(8, 1.0, false, false));
        settle(&mut layer);
        layer.playhead.speed = 0.5;
        assert_eq!(layer.sample().1[0], 0.0);
        assert_eq!(layer.sample().1[0], 0.0);
        assert_eq!(layer.sample().1[0], 1.0);
        layer.seek(1.0);
        assert_eq!(layer.playhead.seek_remaining(), SEEK_CROSSFADE_FRAMES);
        assert_eq!(
            layer.sample().1[0],
            1.0,
            "old source on the first jumped frame"
        );
        layer.playhead.speed = 1.0;
        layer.playhead.reversed = true;
        layer.playhead.reset();
        layer.sample();
        assert_eq!(layer.playhead.position, 7.0, "reverse wraps to the end");
    }

    #[test]
    fn seam_crossfade_blends_the_tail_into_the_head_when_moving_forward() {
        let frames = SEAM_CROSSFADE_FRAMES * 2;
        let mut layer = LoopLayer::new(frames);
        for frame in 0..frames {
            let v = if frame < SEAM_CROSSFADE_FRAMES {
                1.0
            } else {
                -1.0
            };
            layer.write_capture(v, v);
        }
        assert!(layer.begin_commit(frames, 1.0, false, false));
        settle(&mut layer);
        layer.seek((frames - 1) as f32 / frames as f32);
        for _ in 0..SEEK_CROSSFADE_FRAMES {
            layer.sample();
        }
        // Last frame of the loop is almost entirely the head value.
        layer.seek((frames - 1) as f32 / frames as f32);
        layer.playhead.seek_remaining = 0;
        let last = layer.sample().1[0];
        assert!(last > 0.99, "{last}");
        layer.playhead.reversed = true;
        layer.playhead.position = (frames - 1) as f64;
        assert_eq!(layer.sample().1[0], -1.0, "no seam blend in reverse");
    }

    #[test]
    fn stop_resets_the_playhead_and_pause_keeps_it() {
        let mut layer = LoopLayer::new(100);
        fill(&mut layer, 0.1, 100);
        assert!(layer.begin_commit(50, 1.0, false, false));
        settle(&mut layer);
        for _ in 0..10 {
            layer.sample();
        }
        layer.pause();
        assert_eq!(layer.playhead.position, 10.0);
        layer.play();
        layer.stop();
        assert_eq!(layer.playhead.position, 0.0);
        assert_eq!(layer.sample(), ([0.0; 2], [0.0; 2]));
    }

    #[test]
    fn mute_silences_the_gate_output_while_the_playhead_keeps_moving() {
        let mut layer = LoopLayer::new(100);
        fill(&mut layer, 0.4, 100);
        assert!(layer.begin_commit(50, 1.0, false, false));
        settle(&mut layer);
        layer.muted = true;
        layer.volume = 2.0;
        assert_eq!(layer.sample(), ([0.0; 2], [0.0; 2]));
        assert_eq!(layer.playhead.position, 1.0);
        layer.muted = false;
        let (gate, out) = layer.sample();
        assert!((gate[0] - 0.4).abs() < 1e-6);
        assert!((out[0] - 0.8).abs() < 1e-6);
    }

    #[test]
    fn load_replaces_the_loop_only_when_complete() {
        let mut layer = LoopLayer::new(1_000);
        fill(&mut layer, 0.2, 1_000);
        assert!(layer.begin_commit(100, 1.0, false, false));
        settle(&mut layer);
        assert!(layer.begin_load(100, 1.0, 0.5, true));
        assert!(
            !layer.load_chunk(1, &[0.4; 200]),
            "chunks must be contiguous"
        );
        assert!((layer.buffer.sample(0, 0) - 0.2).abs() < 1e-6);
        assert!(layer.begin_load(100, 1.0, 0.5, true));
        assert!(layer.load_chunk(0, &[0.4; 100]));
        assert!(!layer.finish_load(), "incomplete load does not swap");
        assert!(layer.begin_load(100, 1.0, 0.5, true));
        assert!(layer.load_chunk(0, &[0.4; 200]));
        assert!(layer.finish_load());
        assert_eq!(layer.playhead.position, 50.0);
        assert!((layer.sample().1[0] - 0.4).abs() < 1e-6);
    }

    #[test]
    fn capture_ring_exposes_recent_audio_in_order() {
        let mut ring = CaptureRing::new(4);
        for frame in 0..6 {
            ring.write(frame as f32, -(frame as f32));
        }
        let mut out = [0.0; 6];
        assert_eq!(ring.copy_recent_interleaved(3, &mut out), 3);
        assert_eq!(out, [3.0, -3.0, 4.0, -4.0, 5.0, -5.0]);
        assert_eq!(ring.captured(), 4);
        assert_eq!(ring.sample(ring.physical(0), 0), 5.0);
        assert_eq!(ring.sample(ring.physical(3), 0), 2.0);
    }

    #[test]
    fn capture_peak_keeps_single_frame_transients_through_wrap_and_partial_overwrite() {
        let mut ring = CaptureRing::new(130); // final peak block is only two frames
        for frame in 0..130 {
            ring.write(0.0, if frame == 50 { 0.9 } else { 0.0 });
        }
        assert!((ring.peak(0, 130) - 0.9).abs() < 1e-6);
        assert_eq!(ring.peak(0, 79), 0.0);
        assert!((ring.peak(79, 80) - 0.9).abs() < 1e-6);
        ring.write(0.0, 0.0); // a partially overwritten cache block
        assert!((ring.peak(0, 130) - 0.9).abs() < 1e-6);
        for _ in 0..50 {
            ring.write(0.0, 0.0);
        }
        assert_eq!(ring.peak(0, 130), 0.0);
        for _ in 0..77 {
            ring.write(0.0, 0.0);
        }
        ring.write(0.7, 0.0); // first frame of the short final block
        assert!((ring.peak(0, 130) - 0.7).abs() < 1e-6);
    }

    #[test]
    fn capture_peak_index_agrees_with_every_sample_across_ring_edges() {
        let mut ring = CaptureRing::new(130);
        for frame in 0..390 {
            let left = if frame % 43 == 11 { 0.83 } else { 0.0 };
            let right = if frame % 29 == 7 { 0.67 } else { 0.0 };
            ring.write(left, right);
            if frame % 13 != 0 {
                continue;
            }
            for start in [0, 1, 17, 63, 64, 65, 97, 129] {
                for end in [1, 18, 64, 65, 96, 130] {
                    let expected = (start.min(ring.captured())..end.min(ring.captured()))
                        .map(|age| {
                            let physical = ring.physical(age);
                            ring.sample(physical, 0)
                                .abs()
                                .max(ring.sample(physical, 1).abs())
                        })
                        .fold(0.0_f32, f32::max);
                    assert_eq!(
                        ring.peak(start, end),
                        expected,
                        "frame={frame}, range={start}..{end}"
                    );
                }
            }
        }
    }

    #[test]
    fn loop_layer_node_commits_on_the_commit_edge_and_follows_play_edges() {
        let mut node = LoopLayerNode::new(8_000.0, 1.0).unwrap();
        assert!(node.set_parameter(0, 120.0));
        for _ in 0..4_000 {
            node.process_sample([0.3, 0.3], 0.0, 0.0, 0.0, 0.0);
        }
        // Commit a quarter bar (4,000 frames at 120 bpm, 8 kHz): the most recent frames.
        node.process_sample([0.3, 0.3], 0.25, 0.0, 0.0, 0.0);
        node.begin_block();
        assert_eq!(node.layer().length(), 4_000);
        assert_eq!(node.meter(2), Some(1.0), "commit starts playback");
        let out = node.process_sample([0.0, 0.0], 0.25, 0.0, 0.0, 0.0);
        assert!((out[0] - 0.3).abs() < 1e-6);
        // Holding commit high is not a new commit; stop resets the playhead.
        node.process_sample([0.0, 0.0], 0.25, 0.0, 1.0, 0.0);
        assert_eq!(node.meter(0), Some(0.0));
        assert_eq!(node.meter(2), Some(0.0));
        // A play gate rising edge plays, falling edge pauses.
        node.process_sample([0.0, 0.0], 0.0, 1.0, 1.0, 0.0);
        assert_eq!(node.meter(2), Some(1.0));
        node.process_sample([0.0, 0.0], 0.0, 0.0, 0.0, 0.0);
        assert_eq!(node.meter(2), Some(0.0));
        assert!(node.meter(0).unwrap() > 0.0, "pause keeps the position");
        // Clear forgets the loop but keeps capturing.
        node.process_sample([0.0, 0.0], 0.0, 0.0, 0.0, 1.0);
        assert_eq!(node.layer().length(), 0);
        assert_eq!(node.meter(1), Some(0.0));
        assert!(node.layer().capture.captured() > 4_000);
    }

    #[test]
    fn loop_layer_node_transfer_keeps_audio_and_new_parameters() {
        let mut old = LoopLayerNode::new(8_000.0, 0.5).unwrap();
        for _ in 0..1_000 {
            old.process_sample([0.2, 0.2], 0.0, 0.0, 0.0, 0.0);
        }
        old.process_sample([0.2, 0.2], 0.0625, 0.0, 0.0, 0.0);
        old.begin_block();
        assert_eq!(old.layer().length(), 1_000);
        let mut next = LoopLayerNode::new(8_000.0, 0.5).unwrap();
        assert!(next.set_parameter(3, 0.5));
        assert!(next.transfer_from(&mut old));
        assert_eq!(next.layer().length(), 1_000);
        assert!((next.process_sample([0.0, 0.0], 0.0625, 0.0, 0.0, 0.0)[0] - 0.1).abs() < 1e-6);
        let mut other = LoopLayerNode::new(8_000.0, 0.25).unwrap();
        assert!(
            !other.transfer_from(&mut next),
            "different capacity keeps its own storage"
        );
    }

    #[test]
    fn full_capacity_commit_on_32_frame_block_preserves_oldest_frames() {
        // 1.0 s at 8 kHz = 8_000 frames; 120 bpm -> 16_000 frames/bar -> 0.5 bars = 8_000 frames (exact capacity).
        let mut node = LoopLayerNode::new(8_000.0, 1.0).unwrap();
        assert!(node.set_parameter(0, 120.0));
        let cap = node.capacity();
        assert_eq!(cap, 8_000);

        // Fill the retrospective ring to exact capacity in 32-frame blocks.
        let mut sample_idx = 0usize;
        while sample_idx < cap {
            node.begin_block();
            for _ in 0..32 {
                let v = (sample_idx + 1) as f32;
                node.process_sample([v, -v], 0.0, 0.0, 0.0, 0.0);
                sample_idx += 1;
            }
        }

        // Fire a full-capacity retrospective commit on frame 0 of a 32-frame block
        // while new sentinel audio (-9999.0) streams into the ring.
        node.begin_block();
        for frame in 0..32 {
            let commit = if frame == 0 { 0.5 } else { 0.0 };
            node.process_sample([-9999.0, -9999.0], commit, 0.0, 0.0, 0.0);
        }

        // Continue processing 32-frame blocks with sentinel audio until commit swaps.
        for _ in 0..8 {
            node.begin_block();
            for _ in 0..32 {
                node.process_sample([-9999.0, -9999.0], 0.0, 0.0, 0.0, 0.0);
            }
            if node.layer().length() == cap {
                break;
            }
        }

        assert_eq!(node.layer().length(), cap);
        for frame in 0..cap {
            let expected = (frame + 1) as f32;
            let got_l = node.layer().buffer.sample(frame, 0);
            let got_r = node.layer().buffer.sample(frame, 1);
            assert_eq!(
                got_l, expected,
                "frame {frame} left was overwritten (expected {expected}, got {got_l})"
            );
            assert_eq!(
                got_r, -expected,
                "frame {frame} right was overwritten (expected {}, got {got_r})",
                -expected
            );
        }
    }

    #[test]
    fn undo_swaps_takes_and_recovers_from_accidental_clear_with_overlap_crossfade() {
        let mut layer = LoopLayer::new(4_000);
        assert!(!layer.can_undo());

        // Take 1: 1_000 frames of +0.4
        fill(&mut layer, 0.4, 1_000);
        assert!(layer.begin_commit(1_000, 1.0, false, false));
        settle(&mut layer);
        assert!(layer.can_undo());
        assert_eq!(layer.length(), 1_000);
        for _ in 0..MODE_CROSSFADE_FRAMES + 4 {
            layer.sample();
        }
        assert!((layer.sample().1[0] - 0.4).abs() < 1e-5);

        // Take 2 (overdub +0.3 -> 0.7): overlap crossfade should bound sample-to-sample jump!
        fill(&mut layer, 0.3, 1_000);
        assert!(layer.begin_commit(1_000, 1.0, true, false));
        settle(&mut layer);
        let mut prev = 0.4_f32;
        let mut max_step = 0.0_f32;
        for _ in 0..MODE_CROSSFADE_FRAMES + 8 {
            let cur = layer.sample().1[0];
            max_step = max_step.max((cur - prev).abs());
            prev = cur;
        }
        assert!(
            max_step < 0.02,
            "overdub swap must crossfade without a click (max_step={max_step})"
        );
        assert!((prev - 0.7).abs() < 1e-5);

        // Undo reverts to Take 1 (+0.4) with smooth crossfade; second Undo redoes Take 2 (+0.7).
        assert!(layer.undo());
        let mut prev_u = 0.7_f32;
        let mut max_undo_step = 0.0_f32;
        for _ in 0..MODE_CROSSFADE_FRAMES + 8 {
            let cur = layer.sample().1[0];
            max_undo_step = max_undo_step.max((cur - prev_u).abs());
            prev_u = cur;
        }
        assert!(
            max_undo_step < 0.02,
            "undo swap must crossfade cleanly (max_undo_step={max_undo_step})"
        );
        assert!((prev_u - 0.4).abs() < 1e-5);

        // Accidental Clear can also be undone cleanly!
        layer.clear();
        assert_eq!(layer.length(), 0);
        assert!(layer.can_undo());
        assert!(layer.undo());
        assert_eq!(layer.length(), 1_000);
        assert!(layer.playing);
    }

    #[test]
    fn record_to_loop_commit_crossfades_discontinuous_boundary_without_click() {
        let mut layer = LoopLayer::new(4_000);
        // Capture starts at -0.8 (loop head) and ends at +0.8 (live audio right before commit).
        for i in 0..1_000 {
            let v = if i < 500 { -0.8 } else { 0.8 };
            layer.write_capture(v, v);
        }
        assert!(layer.begin_commit(1_000, 1.0, false, false));
        settle(&mut layer);
        let mut prev = 0.8_f32;
        let mut max_step = 0.0_f32;
        for _ in 0..MODE_CROSSFADE_FRAMES + 4 {
            let cur = layer.sample().1[0];
            max_step = max_step.max((cur - prev).abs());
            prev = cur;
        }
        assert!(
            max_step < 0.02,
            "record->loop transition must crossfade from trailing capture (max_step={max_step})"
        );
        assert!((prev - (-0.8)).abs() < 1e-5);
    }

    #[test]
    fn pack_spec_matches_param_ids_and_wave1_overdub_quantize_wsola_work() {
        use manifold_node::{CustomNodeFactory, TransportSpan};

        // 1. Verify pack.rs param IDs match LoopLayerNode::set_parameter (BUG fix for ids 2 & 6).
        let factory = crate::pack::loop_layer_factory();
        let params = &factory.spec().parameters;
        let find_name = |id: u32| params.iter().find(|p| p.id == id).map(|p| p.name.as_str());
        assert_eq!(find_name(2), Some("overdubLengthWins"));
        assert_eq!(find_name(6), Some("mute"));
        assert_eq!(find_name(8), Some("overdubFeedback"));
        assert_eq!(find_name(9), Some("launchQuantizeBeats"));
        assert_eq!(find_name(10), Some("stretchMode"));

        // 2. Overdub feedback decay (param 8 = 0.5): 0.8 * 0.5 + 0.2 = 0.6.
        let mut node = LoopLayerNode::new(1_000.0, 2.0).unwrap();
        assert!(node.set_parameter(0, 120.0)); // 1 bar = 2000 frames; 0.25 bar = 500 frames
        for _ in 0..500 {
            node.process_sample([0.8, 0.8], 0.0, 0.0, 0.0, 0.0);
        }
        node.process_sample([0.8, 0.8], 0.25, 0.0, 0.0, 0.0);
        for _ in 0..10 {
            node.begin_block();
            node.process_sample([0.0, 0.0], 0.0, 0.0, 0.0, 0.0);
        }
        assert_eq!(node.layer().length(), 500);

        assert!(node.set_parameter(1, 1.0)); // overdub = on
        assert!(node.set_parameter(8, 0.5)); // overdubFeedback = 0.5
        for _ in 0..500 {
            node.process_sample([0.2, 0.2], 0.0, 0.0, 0.0, 0.0);
        }
        node.process_sample([0.2, 0.2], 0.25, 0.0, 0.0, 0.0);
        for _ in 0..10 {
            node.begin_block();
            node.process_sample([0.0, 0.0], 0.0, 0.0, 0.0, 0.0);
        }
        let mid_sample = node.layer().buffer.sample(250, 0);
        assert!(
            (mid_sample - 0.6).abs() < 1e-4,
            "expected decayed overdub 0.8 * 0.5 + 0.2 = 0.6, got {mid_sample}"
        );

        // 3. Bar-quantized launch/mute via launchQuantizeBeats (param 9) + CMD_LOOP_QUEUE_ACTION.
        assert!(node.set_parameter(9, 4.0));
        let mut span_before = TransportSpan::inactive();
        span_before.valid = true;
        span_before.start_ppq = 2.5;
        span_before.end_ppq = 3.5;
        span_before.start_bpm = 120.0;
        span_before.end_bpm = 120.0;
        node.apply_transport_span(span_before, true);
        // Queue MuteOn (action 5) on next 4-beat boundary (ppq 4.0).
        assert!(node.apply_command(CMD_LOOP_QUEUE_ACTION, &[5.0, 4.0]));
        assert_eq!(node.meter(6), Some(3.0)); // mutePending
        assert!(!node.layer().muted);

        // Process block ending at ppq 3.5 -> still pending, not yet muted.
        for f in 0..10 {
            node.process_sample_at(f, 10, [0.0, 0.0], 0.0, 0.0, 0.0, 0.0);
        }
        assert!(!node.layer().muted);
        assert_eq!(node.meter(6), Some(3.0));

        // Next block crosses ppq 4.0 -> executes MuteOn and clears pending meter(6) to 0.
        let mut span_cross = span_before;
        span_cross.start_ppq = 3.5;
        span_cross.end_ppq = 4.5;
        node.apply_transport_span(span_cross, true);
        for f in 0..10 {
            node.process_sample_at(f, 10, [0.0, 0.0], 0.0, 0.0, 0.0, 0.0);
        }
        assert!(node.layer().muted);
        assert_eq!(node.meter(6), Some(0.0));

        // 4. Pitch-preserving WSOLA stretchMode (param 10 = 2) at 1.5x speed stays finite & audible.
        assert!(node.set_parameter(9, 0.0)); // immediate unmute
        assert!(node.set_parameter(6, 0.0));
        assert!(node.set_parameter(4, 1.5)); // speed = 1.5x
        assert!(node.set_parameter(10, 2.0)); // stretchMode = WSOLA
        let mut energy = 0.0f32;
        for _ in 0..256 {
            let out = node.process_sample([0.0, 0.0], 0.0, 0.0, 0.0, 0.0);
            assert!(out[0].is_finite() && out[1].is_finite());
            energy += out[0].abs();
        }
        assert!(energy > 10.0, "expected audible WSOLA output, got {energy}");
    }
}
