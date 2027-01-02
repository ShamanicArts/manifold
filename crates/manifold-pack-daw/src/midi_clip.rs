//! Multi-bar polyphonic MIDI pattern / arrangement clip synced to host PPQ.
//!
//! Emits sample-accurate MIDI `NoteOn` / `NoteOff` events via `drain_midi_output`
//! (zero allocations on the audio thread) and tracks all sounding notes so stopping,
//! wrapping, or transposing never leaves stuck notes.
//!
//! Runtime editing via `apply_command(opcode = 1, args)`:
//! `args` is a packed slice of 5-float note tuples `[beat, duration, note, velocity, prob, ...]`
//! (up to 1024 notes). Built-in musical presets (`preset = 1..4`) work out of the box.

use manifold_node::{EventKind, TransportSpan, TransportState};

mod bank;

pub const PARAM_PLAY: u32 = 0;
pub const PARAM_LENGTH_BEATS: u32 = 1;
pub const PARAM_TEMPO: u32 = 2;
pub const PARAM_SWING: u32 = 3;
pub const PARAM_TRANSPOSE: u32 = 4;
pub const PARAM_VEL_SCALE: u32 = 5;
pub const PARAM_GATE_SCALE: u32 = 6;
pub const PARAM_PRESET: u32 = 7; // 0=Custom, 1=BassGroove, 2=ChordStabs, 3=AcidArp, 4=PolyRhythm

/// Multi-slot quantized pattern bank selector (`0..slots-1`, default 2 slots A/B, up to 16).
pub const PARAM_PATTERN_SLOT: u32 = 8;
/// Swing pair grid (`0 = 1/8` eighth-note pairs [legacy default, 1-beat pair], `1 = 1/16` MPC 16th-note pairs [0.5-beat pair]).
pub const PARAM_SWING_GRID: u32 = 9;

pub const CMD_SET_NOTES: u32 = 1;
pub const CMD_LOAD_PATTERN_SLOT: u32 = 2;
pub const DEFAULT_PATTERN_SLOTS: usize = 2;
pub const MAX_PATTERN_SLOTS: usize = 16;
const MAX_NOTES: usize = 1024;
const MAX_ACTIVE: usize = 128;
const MAX_QUEUE: usize = 1024;
const MAX_CANDIDATES: usize = 64;

#[derive(Clone, Copy, Default)]
pub struct ClipNote {
    pub beat: f32,
    pub duration: f32,
    pub note: u8,
    pub velocity: u8,
    pub prob: f32,
}

#[derive(Clone, Copy, Default)]
struct ActiveNote {
    active: bool,
    note: u8,
    remaining_beats: f64,
}

pub struct MidiClip {
    sample_rate: f32,
    play: bool,
    length_beats: f32,
    tempo_bpm: f32,
    swing: f32,
    swing_grid: u8,
    transpose: i32,
    vel_scale: f32,
    gate_scale: f32,
    preset: u32,

    notes: [ClipNote; MAX_NOTES],
    note_count: usize,
    // A zero quantum selects the original single-clip path.
    quantum: f64,
    slot_count: usize,
    slot_capacity: usize,
    pattern_lengths: [f64; MAX_PATTERN_SLOTS],
    pattern_counts: [usize; MAX_PATTERN_SLOTS],
    active_pattern: usize,
    requested_pattern: usize,
    origin: f64,
    active: [ActiveNote; MAX_ACTIVE],
    active_count: usize,
    cand_buf: [usize; MAX_CANDIDATES],
    out_queue: [EventKind; MAX_QUEUE],
    out_offsets: [usize; MAX_QUEUE],
    out_count: usize,

    was_playing: bool,
    span_last_ppq: f64,
    span_end_ppq: f64,
    span_has_last: bool,
    rng: u32,
    prev_trigger: f32,
    ext_last_beat: f64,
    ext_has_last: bool,
}

impl MidiClip {
    pub fn new(sample_rate: f32) -> Self {
        Self::with_slots(sample_rate, DEFAULT_PATTERN_SLOTS)
    }

    pub fn with_slots(sample_rate: f32, slots: usize) -> Self {
        let slot_count = slots.clamp(DEFAULT_PATTERN_SLOTS, MAX_PATTERN_SLOTS);
        let slot_capacity = MAX_NOTES / slot_count;
        let mut s = Self {
            sample_rate: sample_rate.max(8_000.0),
            play: true,
            length_beats: 4.0,
            tempo_bpm: 120.0,
            swing: 0.0,
            swing_grid: 0,
            transpose: 0,
            vel_scale: 1.0,
            gate_scale: 1.0,
            preset: 1,
            notes: [ClipNote::default(); MAX_NOTES],
            note_count: 0,
            quantum: 0.0,
            slot_count,
            slot_capacity,
            pattern_lengths: [0.0; MAX_PATTERN_SLOTS],
            pattern_counts: [0; MAX_PATTERN_SLOTS],
            active_pattern: 0,
            requested_pattern: 0,
            origin: 0.0,
            active: [ActiveNote::default(); MAX_ACTIVE],
            active_count: 0,
            cand_buf: [0; MAX_CANDIDATES],
            out_queue: [EventKind::AllNotesOff; MAX_QUEUE],
            out_offsets: [0; MAX_QUEUE],
            out_count: 0,
            was_playing: false,
            span_last_ppq: 0.0,
            span_end_ppq: 0.0,
            span_has_last: false,
            rng: 0x1234_5678,
            prev_trigger: 0.0,
            ext_last_beat: 0.0,
            ext_has_last: false,
        };
        s.load_preset(1);
        s
    }

    #[inline]
    fn next_rand(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x as f32) / (u32::MAX as f32)
    }

    #[inline]
    fn push_event_at(&mut self, offset: usize, ev: EventKind) -> bool {
        if self.out_count < MAX_QUEUE {
            self.out_queue[self.out_count] = ev;
            self.out_offsets[self.out_count] = offset;
            self.out_count += 1;
            true
        } else {
            false
        }
    }

    fn release_all_active_at(&mut self, offset: usize) {
        if self.active_count == 0 {
            return;
        }
        for slot_index in 0..MAX_ACTIVE {
            if self.active[slot_index].active {
                let n = self.active[slot_index].note;
                if self.push_event_at(
                    offset,
                    EventKind::NoteOff {
                        channel: 0,
                        note: n,
                    },
                ) {
                    self.active[slot_index].active = false;
                    self.active_count = self.active_count.saturating_sub(1);
                }
            }
        }
    }

    fn release_all_active(&mut self) {
        self.release_all_active_at(0);
    }

    pub fn load_preset(&mut self, preset: u32) {
        self.quantum = 0.0;
        self.origin = 0.0;
        self.note_count = 0;
        let pat: &[(f32, f32, u8, u8)] = match preset {
            // 1: Deep house / synthwave bass groove (4 beats)
            1 => &[
                (0.0, 0.35, 36, 112),
                (0.75, 0.22, 36, 94),
                (1.5, 0.35, 39, 108),
                (2.0, 0.30, 43, 102),
                (2.75, 0.22, 41, 92),
                (3.25, 0.25, 39, 98),
                (3.75, 0.20, 43, 106),
            ],
            // 2: Syncopated minor-9th chord stabs (4 beats)
            2 => &[
                (0.0, 0.45, 55, 96),
                (0.0, 0.45, 60, 100),
                (0.0, 0.45, 63, 98),
                (0.0, 0.45, 67, 94),
                (0.0, 0.45, 70, 90),
                (1.75, 0.35, 58, 92),
                (1.75, 0.35, 62, 95),
                (1.75, 0.35, 65, 94),
                (1.75, 0.35, 70, 92),
                (3.0, 0.55, 56, 98),
                (3.0, 0.55, 60, 102),
                (3.0, 0.55, 63, 100),
                (3.0, 0.55, 67, 96),
            ],
            // 3: 16th-note acid arpeggio (4 beats)
            3 => &[
                (0.0, 0.20, 48, 115),
                (0.25, 0.18, 60, 88),
                (0.5, 0.20, 51, 102),
                (0.75, 0.18, 55, 92),
                (1.0, 0.22, 58, 112),
                (1.25, 0.18, 60, 86),
                (1.5, 0.20, 55, 100),
                (1.75, 0.18, 51, 90),
                (2.0, 0.22, 48, 118),
                (2.25, 0.18, 63, 94),
                (2.5, 0.20, 62, 104),
                (2.75, 0.18, 60, 92),
                (3.0, 0.22, 55, 110),
                (3.25, 0.18, 58, 94),
                (3.5, 0.20, 60, 102),
                (3.75, 0.20, 67, 116),
            ],
            // 4: Melodic polyrhythm (4 beats)
            4 => &[
                (0.0, 0.6, 60, 104),
                (0.0, 0.6, 67, 92),
                (0.75, 0.4, 72, 96),
                (1.5, 0.5, 63, 100),
                (2.25, 0.45, 70, 94),
                (3.0, 0.7, 65, 106),
                (3.0, 0.7, 74, 90),
            ],
            _ => &[],
        };
        for &(beat, duration, note, velocity) in pat.iter().take(MAX_NOTES) {
            self.notes[self.note_count] = ClipNote {
                beat,
                duration,
                note,
                velocity,
                prob: 1.0,
            };
            self.note_count += 1;
        }
    }

    pub fn slot_count(&self) -> usize {
        self.slot_count
    }

    pub fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        if opcode != CMD_SET_NOTES || !args.len().is_multiple_of(5) {
            return false;
        }
        let row_count = args.len() / 5;
        if row_count > MAX_NOTES {
            return false;
        }
        self.preset = 0;
        self.quantum = 0.0;
        self.origin = 0.0;
        self.note_count = 0;
        for row in 0..row_count {
            let base = row * 5;
            let beat = args[base];
            let duration = args[base + 1];
            let note = args[base + 2];
            let velocity = args[base + 3];
            let prob = args[base + 4];
            if !beat.is_finite()
                || !duration.is_finite()
                || !note.is_finite()
                || !velocity.is_finite()
                || !prob.is_finite()
            {
                continue;
            }
            self.notes[self.note_count] = ClipNote {
                beat: beat.max(0.0),
                duration: duration.clamp(0.02, 256.0),
                note: note.round().clamp(0.0, 127.0) as u8,
                velocity: velocity.round().clamp(1.0, 127.0) as u8,
                prob: prob.clamp(0.0, 1.0),
            };
            self.note_count += 1;
        }
        true
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_PLAY => self.play = value >= 0.5,
            PARAM_PATTERN_SLOT => {
                let max_slot = self.slot_count.saturating_sub(1) as f32;
                self.requested_pattern = value.round().clamp(0.0, max_slot) as usize;
            }
            PARAM_LENGTH_BEATS => self.length_beats = value.clamp(0.5, 1024.0),
            PARAM_TEMPO => self.tempo_bpm = value.clamp(40.0, 240.0),
            PARAM_SWING => self.swing = value.clamp(0.0, 0.75),
            PARAM_SWING_GRID => self.swing_grid = if value >= 0.5 { 1 } else { 0 },
            PARAM_TRANSPOSE => self.transpose = value.round().clamp(-24.0, 24.0) as i32,
            PARAM_VEL_SCALE => self.vel_scale = value.clamp(0.0, 2.0),
            PARAM_GATE_SCALE => self.gate_scale = value.clamp(0.1, 2.0),
            PARAM_PRESET => {
                let p = value.round().clamp(0.0, 4.0) as u32;
                if p != self.preset {
                    self.preset = p;
                    if p > 0 {
                        self.load_preset(p);
                    }
                }
            }
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_PLAY => f32::from(self.play),
            PARAM_PATTERN_SLOT => self.requested_pattern as f32,
            PARAM_LENGTH_BEATS => self.length_beats,
            PARAM_TEMPO => self.tempo_bpm,
            PARAM_SWING => self.swing,
            PARAM_SWING_GRID => f32::from(self.swing_grid),
            PARAM_TRANSPOSE => self.transpose as f32,
            PARAM_VEL_SCALE => self.vel_scale,
            PARAM_GATE_SCALE => self.gate_scale,
            PARAM_PRESET => self.preset as f32,
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        self.release_all_active();
        self.active_pattern = 0;
        self.origin = 0.0;
        self.was_playing = false;
        self.span_last_ppq = 0.0;
        self.span_end_ppq = 0.0;
        self.span_has_last = false;
        self.prev_trigger = 0.0;
        self.ext_last_beat = 0.0;
        self.ext_has_last = false;
    }

    pub fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        let n = self.out_count.min(out.len());
        for (dst, &ev) in out.iter_mut().zip(&self.out_queue[..n]) {
            *dst = (0, ev);
        }
        if n < self.out_count {
            let rem = self.out_count - n;
            self.out_queue.copy_within(n..self.out_count, 0);
            self.out_offsets.copy_within(n..self.out_count, 0);
            self.out_count = rem;
        } else {
            self.out_count = 0;
        }
        n
    }

    /// Drain queued MIDI events as `(sample_offset, event)` pairs.
    ///
    /// `sample_offset` is the exact in-block frame offset in `0..frames` where
    /// the event was produced. `drain_midi_output` remains the port-indexed ABI
    /// used by the graph host.
    pub fn drain_midi_output_with_offsets(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        let n = self.out_count.min(out.len());
        for (dst, (&ev, &offset)) in out
            .iter_mut()
            .zip(self.out_queue[..n].iter().zip(&self.out_offsets[..n]))
        {
            *dst = (offset, ev);
        }
        if n < self.out_count {
            let rem = self.out_count - n;
            self.out_queue.copy_within(n..self.out_count, 0);
            self.out_offsets.copy_within(n..self.out_count, 0);
            self.out_count = rem;
        } else {
            self.out_count = 0;
        }
        n
    }

    #[inline]
    fn swung_beat_f64(&self, b: f64) -> f64 {
        // Monotone piecewise-linear swing over each pair (`1.0` beat for legacy default 1/8
        // swing, `0.5` beat for 1/16 MPC swing): maps [0, 0.5] -> [0, mid] and [0.5, 1.0] ->
        // [mid, 1.0] with mid = 0.5 + 0.25 * swing strictly inside (0, 1), preserving strict
        // note ordering for arbitrary microtiming.
        let pair_len = if self.swing_grid == 1 { 0.5 } else { 1.0 };
        let pair_start = (b / pair_len).floor() * pair_len;
        let u = (b - pair_start) / pair_len;
        let mid = 0.5 + f64::from(self.swing.clamp(0.0, 0.75)) * 0.25;
        let swung_u = if u < 0.5 {
            u * (2.0 * mid)
        } else {
            mid + (u - 0.5) * (2.0 * (1.0 - mid))
        };
        pair_start + swung_u * pair_len
    }

    #[inline]
    fn swung_beat(&self, beat: f32) -> f64 {
        self.swung_beat_f64(f64::from(beat))
    }

    #[inline]
    fn span_is_playing(span: TransportSpan) -> bool {
        span.valid
            && span.start_ppq.is_finite()
            && span.end_ppq.is_finite()
            && (span.end_ppq > span.start_ppq || span.loop_wrap_sample >= 0)
    }

    fn fire_note_at(&mut self, offset: usize, n: ClipNote) {
        if !(n.prob >= 0.999 || self.next_rand() <= n.prob) {
            return;
        }
        let pitched = (n.note as i32 + self.transpose).clamp(0, 127) as u8;
        let vel = ((n.velocity as f32) * self.vel_scale)
            .round()
            .clamp(1.0, 127.0) as u8;
        let raw_dur = f64::from(n.duration) * f64::from(self.gate_scale);
        let dur = if self.swing > 1e-6 && raw_dur.is_finite() {
            let start = f64::from(n.beat);
            self.swung_beat_f64(start + raw_dur) - self.swung_beat_f64(start)
        } else {
            raw_dur
        };
        let dur = if dur.is_finite() { dur.max(0.02) } else { 0.02 };

        let mut same_pitch_slot = MAX_ACTIVE;
        let mut free_slot = MAX_ACTIVE;
        if self.active_count == 0 {
            free_slot = 0;
        } else {
            // Indexed loop required: manifold-blood lowers this kernel without `.iter().enumerate()`.
            #[allow(clippy::needless_range_loop)]
            for index in 0..MAX_ACTIVE {
                let slot = self.active[index];
                if slot.active {
                    if slot.note == pitched && same_pitch_slot == MAX_ACTIVE {
                        same_pitch_slot = index;
                    }
                } else if free_slot == MAX_ACTIVE {
                    free_slot = index;
                }
            }
        }
        let needs_steal = same_pitch_slot == MAX_ACTIVE && free_slot == MAX_ACTIVE;
        let extra_off = if same_pitch_slot != MAX_ACTIVE || needs_steal {
            1usize
        } else {
            0usize
        };
        if self.out_count + 1 + extra_off > MAX_QUEUE {
            return;
        }

        let slot_index = if same_pitch_slot != MAX_ACTIVE {
            self.active[same_pitch_slot].active = false;
            self.push_event_at(
                offset,
                EventKind::NoteOff {
                    channel: 0,
                    note: pitched,
                },
            );
            same_pitch_slot
        } else if free_slot != MAX_ACTIVE {
            self.active_count += 1;
            free_slot
        } else {
            let old_note = self.active[0].note;
            self.active[0].active = false;
            self.push_event_at(
                offset,
                EventKind::NoteOff {
                    channel: 0,
                    note: old_note,
                },
            );
            0
        };

        self.push_event_at(
            offset,
            EventKind::NoteOn {
                channel: 0,
                note: pitched,
                velocity: vel,
            },
        );
        self.active[slot_index] = ActiveNote {
            active: true,
            note: pitched,
            remaining_beats: dur,
        };
    }

    #[inline]
    fn trigger_single_note_at(
        &mut self,
        offset: usize,
        note: ClipNote,
        lower: f64,
        upper: f64,
        inclusive_start: bool,
        len: f64,
    ) {
        const EPS: f64 = 1e-12;
        let pos = self.swung_beat(note.beat).rem_euclid(len);
        if !pos.is_finite() || !upper.is_finite() {
            return;
        }
        if inclusive_start {
            let k = ((upper - pos) / len).round();
            if !k.is_finite() {
                return;
            }
            let occ = pos + k * len;
            if (occ - upper).abs() <= EPS {
                self.fire_note_at(offset, note);
            }
            return;
        }
        if !lower.is_finite() || upper <= lower {
            return;
        }
        // Use identical shifted half-open bounds `(lower + EPS, upper + EPS]`
        // across consecutive samples so exact beat boundaries fire once and
        // never double-fire when floating-point rounding lands just below a beat.
        let low_bound = lower + EPS;
        let high_bound = upper + EPS;
        let kf = ((low_bound - pos) / len).floor();
        if !kf.is_finite() {
            return;
        }
        let mut k = kf as i64;
        let mut occ = pos + k as f64 * len;
        let mut advance_guard = 0usize;
        while occ <= low_bound && advance_guard < 4 {
            k = k.saturating_add(1);
            occ = pos + k as f64 * len;
            advance_guard += 1;
        }
        let mut guard = 0usize;
        while occ > low_bound && occ <= high_bound && guard < 64 {
            self.fire_note_at(offset, note);
            k = k.saturating_add(1);
            occ = pos + k as f64 * len;
            guard += 1;
        }
    }

    fn trigger_onsets_at(
        &mut self,
        offset: usize,
        lower: f64,
        upper: f64,
        inclusive_start: bool,
        len: f64,
    ) {
        let (first, count) = if self.quantum > 0.0 {
            (
                self.active_pattern * self.slot_capacity,
                self.pattern_counts[self.active_pattern],
            )
        } else {
            (0, self.note_count)
        };
        for index in first..first + count {
            let note = self.notes[index];
            self.trigger_single_note_at(offset, note, lower, upper, inclusive_start, len);
        }
    }

    fn trigger_onsets_from_candidates_at(
        &mut self,
        offset: usize,
        lower: f64,
        upper: f64,
        len: f64,
        cand_count: usize,
    ) {
        for ci in 0..cand_count {
            let note = self.notes[self.cand_buf[ci]];
            self.trigger_single_note_at(offset, note, lower, upper, false, len);
        }
    }

    /// Collect indices of active-pattern notes whose swung beat modulo `len`
    /// can intersect `[lo_local, hi_local]` (padded by `1e-9` around `EPS = 1e-12`)
    /// into `self.cand_buf`. Returns `0..=MAX_CANDIDATES` on success, or
    /// `MAX_CANDIDATES + 1` on overflow.
    fn collect_segment_candidates(&mut self, lo_local: f64, hi_local: f64, len: f64) -> usize {
        let (first, count) = if self.quantum > 0.0 {
            (
                self.active_pattern * self.slot_capacity,
                self.pattern_counts[self.active_pattern],
            )
        } else {
            (0, self.note_count)
        };
        if count == 0 {
            return 0;
        }
        const PREFILTER_EPS: f64 = 1e-9;
        let d_total = (hi_local - lo_local).max(0.0);
        let wraps_full =
            !lo_local.is_finite() || !hi_local.is_finite() || d_total + 2.0 * PREFILTER_EPS >= len;
        let lo_m = if wraps_full {
            0.0
        } else {
            lo_local.rem_euclid(len)
        };
        let hi_m = if wraps_full {
            len
        } else {
            hi_local.rem_euclid(len)
        };
        let lo_pad = lo_m - PREFILTER_EPS;
        let hi_pad = hi_m + PREFILTER_EPS;
        let wrapped_mod = !wraps_full && hi_m < lo_m;
        let has_swing = self.swing != 0.0;

        let mut found = 0usize;
        for index in first..first + count {
            let raw_beat = f64::from(self.notes[index].beat);
            let pos = if !has_swing && raw_beat >= 0.0 && raw_beat < len {
                raw_beat
            } else {
                self.swung_beat_f64(raw_beat).rem_euclid(len)
            };
            let in_window = if wraps_full || !pos.is_finite() {
                true
            } else if wrapped_mod {
                pos >= lo_pad || pos <= hi_pad
            } else {
                (pos >= lo_pad && pos <= hi_pad)
                    || (lo_pad < 0.0 && pos >= len + lo_pad)
                    || (hi_pad >= len && pos <= hi_pad - len)
            };
            if in_window {
                if found >= MAX_CANDIDATES {
                    return MAX_CANDIDATES + 1;
                }
                self.cand_buf[found] = index;
                found += 1;
            }
        }
        found
    }

    fn active_expires_within(&self, d_total: f64) -> bool {
        if self.active_count == 0 {
            return false;
        }
        let threshold = d_total + 1e-9;
        #[allow(clippy::needless_range_loop)] // Blood-lowered active slot scan
        for slot_index in 0..MAX_ACTIVE {
            if self.active[slot_index].active
                && self.active[slot_index].remaining_beats <= threshold
            {
                return true;
            }
        }
        false
    }

    fn advance_active_bulk(&mut self, d_total: f64) {
        if self.active_count == 0 || d_total <= 0.0 || !d_total.is_finite() {
            return;
        }
        #[allow(clippy::needless_range_loop)] // Blood-lowered active slot update
        for slot_index in 0..MAX_ACTIVE {
            if self.active[slot_index].active {
                self.active[slot_index].remaining_beats -= d_total;
            }
        }
    }

    fn launch_possible_in_segment(
        &self,
        has_prev: bool,
        is_wrap_start: bool,
        prev_ppq: f64,
        first_ppq: f64,
        last_ppq: f64,
    ) -> bool {
        if self.quantum <= 0.0 || self.requested_pattern == self.active_pattern {
            return false;
        }
        const EPS: f64 = 1e-12;
        if !last_ppq.is_finite() || !first_ppq.is_finite() {
            return true;
        }
        let grid_last = ((last_ppq + EPS) / self.quantum).floor() * self.quantum;
        if !has_prev || is_wrap_start {
            (first_ppq - grid_last).abs() <= EPS || grid_last > first_ppq + EPS
        } else {
            grid_last > prev_ppq + EPS
        }
    }

    #[allow(clippy::too_many_arguments)] // Monotone span segment fast-path avoids O(frames * notes)
    fn process_span_segment(
        &mut self,
        seg_start: usize,
        seg_end: usize,
        frames: usize,
        span: TransportSpan,
        mut has_prev: bool,
        mut prev_ppq: f64,
        is_wrap_start: bool,
        p: &mut [f32],
    ) -> (bool, f64) {
        if seg_start >= seg_end {
            return (has_prev, prev_ppq);
        }
        let raw_first = span.ppq_at_frame(seg_start, frames);
        let first_ppq = if raw_first.is_finite() {
            raw_first
        } else {
            prev_ppq
        };
        let raw_last = span.ppq_at_frame(seg_end - 1, frames);
        let last_ppq = if raw_last.is_finite() {
            raw_last
        } else {
            first_ppq
        };

        if self.launch_possible_in_segment(has_prev, is_wrap_start, prev_ppq, first_ppq, last_ppq) {
            for i in seg_start..seg_end {
                let is_wrap = is_wrap_start && i == seg_start;
                let ppq = span.ppq_at_frame(i, frames);
                let ppq = if ppq.is_finite() { ppq } else { prev_ppq };
                let phase = self.sample_at(i, prev_ppq, ppq, has_prev, is_wrap);
                has_prev = true;
                prev_ppq = ppq;
                if i < p.len() {
                    p[i] = phase;
                }
            }
            return (has_prev, prev_ppq);
        }

        let mut cur_start = seg_start;
        if !has_prev || is_wrap_start {
            let phase = self.sample_at(seg_start, prev_ppq, first_ppq, has_prev, is_wrap_start);
            if seg_start < p.len() {
                p[seg_start] = phase;
            }
            has_prev = true;
            prev_ppq = first_ppq;
            cur_start = seg_start + 1;
            if cur_start >= seg_end {
                return (has_prev, prev_ppq);
            }
        }

        let len = self.cycle_length();
        let lo_local = prev_ppq - self.origin;
        let hi_local = last_ppq - self.origin;
        if !lo_local.is_finite() || !hi_local.is_finite() || hi_local + 1e-12 < lo_local {
            for i in cur_start..seg_end {
                let ppq = span.ppq_at_frame(i, frames);
                let ppq = if ppq.is_finite() { ppq } else { prev_ppq };
                let phase = self.sample_at(i, prev_ppq, ppq, has_prev, false);
                has_prev = true;
                prev_ppq = ppq;
                if i < p.len() {
                    p[i] = phase;
                }
            }
            return (has_prev, prev_ppq);
        }

        let d_total = (hi_local - lo_local).max(0.0);
        let cand_count = self.collect_segment_candidates(lo_local, hi_local, len);

        if cand_count == 0 && !self.active_expires_within(d_total) {
            self.advance_active_bulk(d_total);
            let fill_end = seg_end.min(p.len());
            if cur_start < fill_end {
                let inv_len = 1.0 / len;
                if span.tempo_segment_count == 0 {
                    let start_ppq_seg = span.ppq_at_frame(cur_start, frames);
                    let start_ppq_seg = if start_ppq_seg.is_finite() {
                        start_ppq_seg
                    } else {
                        prev_ppq
                    };
                    let step = if seg_end > cur_start + 1 {
                        (last_ppq - start_ppq_seg) / ((seg_end - 1 - cur_start) as f64)
                    } else {
                        0.0
                    };
                    let d_phase = step * inv_len;
                    #[allow(clippy::manual_range_contains)] // Blood-lowered scalar check
                    if d_phase >= 0.0 && d_phase < 0.5 && d_phase.is_finite() {
                        let mut ph = (start_ppq_seg - self.origin).rem_euclid(len) * inv_len;
                        if !ph.is_finite() {
                            ph = 0.0;
                        }
                        #[allow(clippy::needless_range_loop)] // Blood-lowered phase fill
                        for i in cur_start..fill_end {
                            p[i] = ph as f32;
                            ph += d_phase;
                            if ph >= 1.0 {
                                ph -= 1.0;
                            }
                        }
                    } else {
                        #[allow(clippy::needless_range_loop)] // Blood-lowered phase fill
                        for i in cur_start..fill_end {
                            let ppq = span.ppq_at_frame(i, frames);
                            let phase = ((ppq - self.origin).rem_euclid(len) * inv_len) as f32;
                            p[i] = if phase.is_finite() { phase } else { 0.0 };
                        }
                    }
                } else {
                    #[allow(clippy::needless_range_loop)] // Blood-lowered phase fill
                    for i in cur_start..fill_end {
                        let ppq = span.ppq_at_frame(i, frames);
                        let phase = ((ppq - self.origin).rem_euclid(len) * inv_len) as f32;
                        p[i] = if phase.is_finite() { phase } else { 0.0 };
                    }
                }
            }
            return (true, last_ppq);
        }

        if cand_count <= MAX_CANDIDATES {
            let inv_len = 1.0 / len;
            for i in cur_start..seg_end {
                let raw_ppq = span.ppq_at_frame(i, frames);
                let ppq = if raw_ppq.is_finite() {
                    raw_ppq
                } else {
                    prev_ppq
                };
                let prev_local = prev_ppq - self.origin;
                let local = ppq - self.origin;
                let dppq = (local - prev_local).max(0.0);
                self.tick_active_notes_at(i, dppq);
                if cand_count > 0 {
                    self.trigger_onsets_from_candidates_at(i, prev_local, local, len, cand_count);
                }
                prev_ppq = ppq;
                if i < p.len() {
                    let phase = (local.rem_euclid(len) * inv_len) as f32;
                    p[i] = if phase.is_finite() { phase } else { 0.0 };
                }
            }
            return (true, prev_ppq);
        }

        for i in cur_start..seg_end {
            let raw_ppq = span.ppq_at_frame(i, frames);
            let ppq = if raw_ppq.is_finite() {
                raw_ppq
            } else {
                prev_ppq
            };
            let phase = self.sample_at(i, prev_ppq, ppq, true, false);
            prev_ppq = ppq;
            if i < p.len() {
                p[i] = phase;
            }
        }
        (true, prev_ppq)
    }

    fn process_span_segments(
        &mut self,
        frames: usize,
        wrap: usize,
        span: TransportSpan,
        has_prev: bool,
        prev_ppq: f64,
        p: &mut [f32],
    ) -> f64 {
        if wrap == usize::MAX || wrap >= frames {
            let (_, last_ppq) =
                self.process_span_segment(0, frames, frames, span, has_prev, prev_ppq, false, p);
            last_ppq
        } else if wrap == 0 {
            let (_, last_ppq) =
                self.process_span_segment(0, frames, frames, span, has_prev, prev_ppq, true, p);
            last_ppq
        } else {
            let (hp, mid_ppq) =
                self.process_span_segment(0, wrap, frames, span, has_prev, prev_ppq, false, p);
            let (_, last_ppq) =
                self.process_span_segment(wrap, frames, frames, span, hp, mid_ppq, true, p);
            last_ppq
        }
    }

    fn process_linear_midi(
        &mut self,
        frames: usize,
        start: f64,
        step: f64,
        mut has_prev: bool,
        mut prev: f64,
    ) -> f64 {
        let last_ppq = start + step * ((frames - 1) as f64);
        let mut cur_start = 0usize;
        if !has_prev {
            self.sample_at(0, prev, start, false, false);
            has_prev = true;
            prev = start;
            cur_start = 1;
        }
        if cur_start >= frames {
            return prev;
        }

        let cur_len = self.cycle_length();
        let lo_local = prev - self.origin;
        let hi_local = last_ppq - self.origin;
        let d_total = (hi_local - lo_local).max(0.0);
        let cand_count =
            if lo_local.is_finite() && hi_local.is_finite() && hi_local + 1e-12 >= lo_local {
                self.collect_segment_candidates(lo_local, hi_local, cur_len)
            } else {
                MAX_CANDIDATES + 1
            };

        if cand_count == 0 && !self.active_expires_within(d_total) {
            self.advance_active_bulk(d_total);
            return last_ppq;
        }

        if cand_count <= MAX_CANDIDATES {
            for i in cur_start..frames {
                let ppq = start + step * (i as f64);
                let prev_local = prev - self.origin;
                let local = ppq - self.origin;
                let dppq = (local - prev_local).max(0.0);
                self.tick_active_notes_at(i, dppq);
                if cand_count > 0 {
                    self.trigger_onsets_from_candidates_at(
                        i, prev_local, local, cur_len, cand_count,
                    );
                }
                prev = ppq;
            }
            return prev;
        }

        for i in cur_start..frames {
            let ppq = start + step * (i as f64);
            self.sample_at(i, prev, ppq, has_prev, false);
            prev = ppq;
        }
        prev
    }

    /// Span-driven block processing: evaluates sub-block PPQ per sample, splits
    /// cleanly at `span.loop_wrap_sample`, releases active notes across loop
    /// discontinuities, and records exact in-block sample offsets for every
    /// emitted event.
    pub fn process_block_with_span(
        &mut self,
        frames: usize,
        span: TransportSpan,
        phase_out: Option<&mut [f32]>,
    ) {
        if frames == 0 {
            return;
        }
        if !span.valid {
            // Only this direction of fallback is permitted. The local clock
            // handles both single clips and banks without constructing a span.
            self.process_block(frames, TransportState::inactive(), phase_out);
            return;
        }
        let len = self.cycle_length();
        if !self.play || !Self::span_is_playing(span) {
            if self.was_playing || !self.play {
                self.release_all_active_at(0);
            }
            self.was_playing = false;
            self.span_has_last = false;
            if let Some(p) = phase_out {
                let held = if span.start_ppq.is_finite() {
                    ((span.start_ppq - self.origin).rem_euclid(len) / len) as f32
                } else {
                    0.0
                };
                let held = if held.is_finite() { held } else { 0.0 };
                {
                    let n = frames.min(p.len());
                    p[..n].fill(held);
                }
            }
            return;
        }

        let wrap = if span.loop_wrap_sample >= 0 {
            (span.loop_wrap_sample as usize).min(frames)
        } else {
            usize::MAX
        };
        let start_ppq = if span.start_ppq.is_finite() {
            span.start_ppq
        } else {
            0.0
        };
        let mut has_prev = self.span_has_last && self.was_playing;
        let mut prev_ppq = if has_prev {
            self.span_last_ppq
        } else {
            start_ppq
        };
        const SEEK_DISCONTINUITY_BEATS: f64 = 1e-5;
        let is_backward_jump = start_ppq + 1e-9 < prev_ppq;
        let is_forward_seek = self.span_end_ppq.is_finite()
            && (start_ppq - self.span_end_ppq) > SEEK_DISCONTINUITY_BEATS;
        if has_prev && (is_backward_jump || is_forward_seek) {
            self.release_all_active_at(0);
            has_prev = false;
            prev_ppq = start_ppq;
        }
        self.was_playing = true;

        let last_ppq = if let Some(p) = phase_out {
            self.process_span_segments(frames, wrap, span, has_prev, prev_ppq, p)
        } else {
            let mut empty = [0.0f32; 0];
            self.process_span_segments(frames, wrap, span, has_prev, prev_ppq, &mut empty)
        };
        self.span_last_ppq = last_ppq;
        self.span_end_ppq = if span.end_ppq.is_finite() {
            span.end_ppq
        } else {
            prev_ppq
        };
        self.span_has_last = true;
    }

    fn cycle_length(&self) -> f64 {
        if self.quantum > 0.0 {
            self.pattern_lengths[self.active_pattern]
        } else {
            (self.length_beats as f64).max(0.5)
        }
    }

    // Both clocks share one owner transition. A discontinuity can launch
    // only on an actual grid line. Between consecutive samples, include
    // pickups between the fractional boundary and the first sample past it.
    fn sample_at(&mut self, i: usize, prev: f64, ppq: f64, has_prev: bool, wrap: bool) -> f32 {
        let mut launch = false;
        if self.quantum > 0.0 && self.requested_pattern != self.active_pattern {
            const EPS: f64 = 1e-12;
            let grid = ((ppq + EPS) / self.quantum).floor() * self.quantum;
            launch = if has_prev && !wrap {
                grid > prev + EPS
            } else {
                (ppq - grid).abs() <= EPS
            };
            if launch {
                self.active_pattern = self.requested_pattern;
                self.origin = grid;
            }
        }
        let len = self.cycle_length();
        let local = if launch {
            (ppq - self.origin).max(0.0)
        } else {
            ppq - self.origin
        };
        if launch || wrap {
            self.release_all_active_at(i);
        }
        if launch {
            self.trigger_onsets_at(i, -2e-12, local, false, len);
        } else if !has_prev || wrap {
            self.trigger_onsets_at(i, local, local, true, len);
        } else {
            self.advance_at(i, prev - self.origin, local, len);
        }
        let phase = (local.rem_euclid(len) / len) as f32;
        if phase.is_finite() { phase } else { 0.0 }
    }

    fn advance_at(&mut self, i: usize, prev_ppq: f64, ppq: f64, len: f64) {
        let dppq = (ppq - prev_ppq).max(0.0);
        self.tick_active_notes_at(i, dppq);
        self.trigger_onsets_at(i, prev_ppq, ppq, false, len);
    }

    fn tick_active_notes_at(&mut self, offset: usize, dbeat: f64) {
        if self.active_count == 0 || dbeat <= 0.0 || !dbeat.is_finite() {
            return;
        }
        for slot_index in 0..MAX_ACTIVE {
            if self.active[slot_index].active {
                self.active[slot_index].remaining_beats -= dbeat;
                if self.active[slot_index].remaining_beats <= 1e-12 {
                    let note = self.active[slot_index].note;
                    if self.push_event_at(offset, EventKind::NoteOff { channel: 0, note }) {
                        self.active[slot_index].active = false;
                        self.active_count = self.active_count.saturating_sub(1);
                    }
                }
            }
        }
    }

    /// Composable block processor supporting optional external `phase` scrub
    /// (`0..1` over the clip cycle) and `trigger` restart CV inputs.
    pub fn process_block_ext(
        &mut self,
        frames: usize,
        span: TransportSpan,
        phase_in: Option<&[f32]>,
        trigger_in: Option<&[f32]>,
        mut phase_out: Option<&mut [f32]>,
    ) {
        if phase_in.is_none() && trigger_in.is_none() {
            self.process_block_with_span(frames, span, phase_out);
            return;
        }
        if frames == 0 {
            return;
        }
        let len = self.cycle_length();
        if !self.play {
            if self.was_playing {
                self.release_all_active_at(0);
            }
            self.was_playing = false;
            self.ext_has_last = false;
            if let Some(p) = phase_out.as_deref_mut() {
                let n = frames.min(p.len());
                p[..n].fill(0.0);
            }
            return;
        }
        if let Some(ph_in) = phase_in {
            self.was_playing = true;
            for i in 0..frames {
                let raw = ph_in
                    .get(i)
                    .copied()
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0);
                let norm = raw.rem_euclid(1.0);
                let cur_beat = f64::from(norm) * len;
                if !self.ext_has_last {
                    self.ext_has_last = true;
                    self.ext_last_beat = cur_beat;
                    self.trigger_onsets_at(i, cur_beat, cur_beat, true, len);
                } else {
                    let prev_beat = self.ext_last_beat;
                    if cur_beat + 1e-9 < prev_beat {
                        // Phase wrapped forward across 1.0 -> 0.0 or scrubbed backward.
                        let d_wrap = (len - prev_beat) + cur_beat;
                        if d_wrap < len * 0.5 {
                            self.tick_active_notes_at(i, d_wrap);
                            self.trigger_onsets_at(i, prev_beat, len, false, len);
                            self.trigger_onsets_at(i, 0.0, cur_beat, true, len);
                        } else {
                            self.release_all_active_at(i);
                            self.trigger_onsets_at(i, cur_beat, cur_beat, true, len);
                        }
                    } else {
                        let dbeat = (cur_beat - prev_beat).max(0.0);
                        self.tick_active_notes_at(i, dbeat);
                        self.trigger_onsets_at(i, prev_beat, cur_beat, false, len);
                    }
                    self.ext_last_beat = cur_beat;
                }
                if let Some(p) = phase_out.as_deref_mut()
                    && i < p.len()
                {
                    p[i] = norm;
                }
            }
            return;
        }

        // Trigger-restartable playback: rising edge on `trigger` restarts at beat 0.
        let mut restart_at: Option<usize> = None;
        if let Some(trig) = trigger_in {
            for (i, &sample) in trig.iter().enumerate().take(frames) {
                let t = if sample.is_finite() { sample } else { 0.0 };
                if t > 0.5 && self.prev_trigger <= 0.5 && restart_at.is_none() {
                    restart_at = Some(i);
                }
                self.prev_trigger = t;
            }
        }
        if let Some(offset) = restart_at {
            self.release_all_active_at(offset);
            self.origin = if span.valid && span.start_ppq.is_finite() {
                span.ppq_at_frame(offset, frames)
            } else {
                self.span_end_ppq
            };
            self.span_has_last = false;
            self.span_end_ppq = self.origin;
        }
        self.process_block_with_span(frames, span, phase_out);
    }

    // Also used by the Blood target, whose transport carries one tempo
    // and position per callback. The span entry point handles tempo curves.
    pub fn process_block(
        &mut self,
        frames: usize,
        transport: TransportState,
        phase_out: Option<&mut [f32]>,
    ) {
        if frames == 0 {
            return;
        }
        let len = self.cycle_length();
        let start = if transport.valid && transport.ppq_position.is_finite() {
            transport.ppq_position
        } else {
            self.span_end_ppq
        };
        if !self.play || (transport.valid && !transport.playing) {
            self.release_all_active_at(0);
            self.was_playing = false;
            self.span_has_last = false;
            if let Some(p) = phase_out {
                let held = ((start - self.origin).rem_euclid(len) / len) as f32;
                let n = frames.min(p.len());
                p[..n].fill(held);
            }
            return;
        }
        let bpm = if transport.valid && transport.tempo_bpm.is_finite() && transport.tempo_bpm > 1.0
        {
            transport.tempo_bpm
        } else {
            self.tempo_bpm as f64
        };
        let step = (bpm / 60.0) / (self.sample_rate as f64);
        let mut has_prev = self.span_has_last && self.was_playing;
        if has_prev && (start + 1e-9 < self.span_last_ppq || start - self.span_end_ppq > 1e-5) {
            self.release_all_active_at(0);
            has_prev = false;
        }
        let mut prev = self.span_last_ppq;
        let last_ppq = start + step * ((frames - 1) as f64);
        // Blood lowers direct optional output slices. A short or absent
        // phase buffer must never shorten MIDI processing.
        if self.launch_possible_in_segment(has_prev, false, prev, start, last_ppq) {
            let mut rendered = 0;
            if let Some(p) = phase_out {
                for (i, sample) in p.iter_mut().enumerate().take(frames) {
                    let ppq = start + step * (i as f64);
                    *sample = self.sample_at(i, prev, ppq, has_prev, false);
                    has_prev = true;
                    prev = ppq;
                    rendered = i + 1;
                }
            }
            for i in rendered..frames {
                let ppq = start + step * (i as f64);
                self.sample_at(i, prev, ppq, has_prev, false);
                has_prev = true;
                prev = ppq;
            }
        } else {
            prev = self.process_linear_midi(frames, start, step, has_prev, prev);
            if let Some(p) = phase_out {
                let cur_len = self.cycle_length();
                let inv_len = 1.0 / cur_len;
                let d_phase = step * inv_len;
                #[allow(clippy::manual_range_contains)] // Blood-lowered scalar check
                if d_phase >= 0.0 && d_phase < 0.5 && d_phase.is_finite() {
                    let mut ph = (start - self.origin).rem_euclid(cur_len) * inv_len;
                    if !ph.is_finite() {
                        ph = 0.0;
                    }
                    let n = frames.min(p.len());
                    #[allow(clippy::needless_range_loop)] // Blood-lowered phase fill
                    for i in 0..n {
                        p[i] = ph as f32;
                        ph += d_phase;
                        if ph >= 1.0 {
                            ph -= 1.0;
                        }
                    }
                } else {
                    for (i, sample) in p.iter_mut().enumerate().take(frames) {
                        let ppq = start + step * (i as f64);
                        let phase = ((ppq - self.origin).rem_euclid(cur_len) * inv_len) as f32;
                        *sample = if phase.is_finite() { phase } else { 0.0 };
                    }
                }
            }
        }
        self.span_last_ppq = prev;
        self.span_end_ppq = start + step * (frames as f64);
        self.span_has_last = true;
        self.was_playing = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packed_notes(count: usize, pitch_base: u8) -> Vec<f32> {
        let mut args = Vec::with_capacity(count * 5);
        for i in 0..count {
            args.push((i as f32) * 0.25);
            args.push(0.2);
            args.push((pitch_base as usize + (i % 24)) as f32);
            args.push(100.0);
            args.push(1.0);
        }
        args
    }

    #[test]
    fn cmd_set_notes_accepts_capacity_and_rejects_overflow_without_mutating_clip() {
        let mut clip = MidiClip::new(48_000.0);
        let exact = packed_notes(MAX_NOTES, 48);
        assert!(clip.apply_command(CMD_SET_NOTES, &exact));
        assert_eq!(clip.note_count, MAX_NOTES);
        assert_eq!(clip.notes[0].note, 48);
        assert_eq!(
            clip.notes[MAX_NOTES - 1].note,
            (48 + ((MAX_NOTES - 1) % 24)) as u8
        );

        let overflow = packed_notes(MAX_NOTES + 1, 72);
        assert!(
            !clip.apply_command(CMD_SET_NOTES, &overflow),
            "overflowing CMD_SET_NOTES must return false instead of silently dropping tail rows"
        );
        assert_eq!(clip.note_count, MAX_NOTES);
        assert_eq!(
            clip.notes[0].note, 48,
            "rejected CMD_SET_NOTES must preserve prior clip notes intact"
        );

        let malformed = vec![0.0_f32; 7];
        assert!(!clip.apply_command(CMD_SET_NOTES, &malformed));
        assert_eq!(clip.note_count, MAX_NOTES);
        assert_eq!(clip.notes[0].note, 48);
    }

    #[test]
    fn forward_seek_past_short_note_does_not_fire_skipped_attack() {
        use manifold_node::TempoMap;

        let sr = 48_000.0;
        let map = TempoMap::constant(120.0, 4, 4).unwrap();
        let mut clip = MidiClip::new(sr as f32);
        assert!(clip.set_parameter(PARAM_LENGTH_BEATS, 4.0));
        // Single short note at PPQ 1.0, duration 0.25 beats.
        assert!(clip.apply_command(CMD_SET_NOTES, &[1.0, 0.25, 60.0, 100.0, 1.0]));

        let mut buf = [(0usize, EventKind::AllNotesOff); 64];

        // Block 1: play 32 samples starting at PPQ 0.0.
        let span0 = map.span_for_block(0, 32, sr, None);
        clip.process_block_with_span(32, span0, None);
        assert_eq!(clip.drain_midi_output_with_offsets(&mut buf), 0);

        // Block 2: jump forward directly to PPQ 2.0 (sample 48_000 at 120 BPM).
        let span_seek = map.span_for_block(48_000, 32, sr, None);
        assert!((span_seek.start_ppq - 2.0).abs() < 1e-12);
        clip.process_block_with_span(32, span_seek, None);
        let n = clip.drain_midi_output_with_offsets(&mut buf);
        let note_ons: Vec<_> = buf[..n]
            .iter()
            .filter(|(_, ev)| matches!(ev, EventKind::NoteOn { .. }))
            .collect();
        assert!(
            note_ons.is_empty(),
            "seeking from PPQ 0 past note at PPQ 1 to PPQ 2 must not replay skipped attack, got {note_ons:?}"
        );

        // Jumping directly onto a note at the destination boundary still fires it once.
        assert!(clip.apply_command(CMD_SET_NOTES, &[3.0, 0.25, 64.0, 100.0, 1.0]));
        let span_dest = map.span_for_block(72_000, 32, sr, None);
        assert!((span_dest.start_ppq - 3.0).abs() < 1e-12);
        clip.process_block_with_span(32, span_dest, None);
        let n_dest = clip.drain_midi_output_with_offsets(&mut buf);
        let dest_ons: Vec<_> = buf[..n_dest]
            .iter()
            .filter(|(_, ev)| matches!(ev, EventKind::NoteOn { note: 64, .. }))
            .collect();
        assert_eq!(dest_ons.len(), 1);
        assert_eq!(dest_ons[0].0, 0);
    }

    #[test]
    fn swing_preserves_monotone_order_across_adjacent_notes() {
        use manifold_node::TempoMap;

        let sr = 48_000.0;
        let map = TempoMap::constant(120.0, 4, 4).unwrap();
        let mut clip = MidiClip::new(sr as f32);
        assert!(clip.set_parameter(PARAM_LENGTH_BEATS, 4.0));
        assert!(clip.set_parameter(PARAM_SWING, 0.5));

        // Default swingGrid = 0 (legacy 1/8): offbeat eighth (0.5) shifts to
        // 0.5 + 0.25 * 0.5 = 0.625, preserving pre-v0.2.71 saved-project recall.
        assert!((clip.swung_beat(0.5) - 0.625).abs() < 1e-12);
        // Adjacent microtimed notes straddling the legacy 0.55 cutoff preserve strict order.
        let s_early = clip.swung_beat(0.549);
        let s_late = clip.swung_beat(0.551);
        assert!(
            s_early < s_late,
            "swing must remain strictly monotone: 0.549 -> {s_early}, 0.551 -> {s_late}"
        );

        // Explicit swingGrid = 1 (1/16 MPC swing): 8th-note offbeats (0.5) stay on-grid,
        // while odd 16ths (0.25) delay by 0.125 * 0.5 = 0.0625 beats -> 0.3125.
        assert!(clip.set_parameter(PARAM_SWING_GRID, 1.0));
        assert!((clip.swung_beat(0.5) - 0.5).abs() < 1e-12);
        assert!((clip.swung_beat(0.25) - 0.3125).abs() < 1e-12);
        assert!(clip.swung_beat(0.274) < clip.swung_beat(0.276));

        // Switch back to legacy 1/8 for the rendered playback monotonicity check at 0.549 / 0.551.
        assert!(clip.set_parameter(PARAM_SWING_GRID, 0.0));

        // Verify in rendered playback that velocity 20 (at 0.549) arrives before velocity 80 (at 0.551).
        assert!(clip.apply_command(
            CMD_SET_NOTES,
            &[
                0.549, 0.1, 60.0, 20.0, 1.0, // earlier note
                0.551, 0.1, 62.0, 80.0, 1.0, // later note
            ]
        ));
        let mut attacks = Vec::new();
        let mut buf = [(0usize, EventKind::AllNotesOff); 64];
        for block in 0..200u64 {
            let start = block * 128;
            let span = map.span_for_block(start, 128, sr, None);
            clip.process_block_with_span(128, span, None);
            let n = clip.drain_midi_output_with_offsets(&mut buf);
            for &(off, ev) in &buf[..n] {
                if let EventKind::NoteOn { note, velocity, .. } = ev {
                    attacks.push((start + off as u64, note, velocity));
                }
            }
        }
        assert_eq!(attacks.len(), 2, "expected both attacks, got {attacks:?}");
        assert_eq!(attacks[0].1, 60);
        assert_eq!(attacks[0].2, 20);
        assert_eq!(attacks[1].1, 62);
        assert_eq!(attacks[1].2, 80);
        assert!(
            attacks[0].0 < attacks[1].0,
            "earlier note (0.549) must trigger before later note (0.551): {attacks:?}"
        );
    }

    #[test]
    fn swing_scales_legato_duration_so_next_note_on_precedes_note_off() {
        use manifold_node::TempoMap;

        let sr = 48_000.0;
        let map = TempoMap::constant(130.5, 4, 4).unwrap();
        let mut clip = MidiClip::new(sr as f32);
        assert!(clip.set_parameter(PARAM_LENGTH_BEATS, 2.0));
        assert!(clip.set_parameter(PARAM_SWING, 0.14));
        assert!(clip.set_parameter(PARAM_SWING_GRID, 1.0)); // 1/16 MPC swing
        assert!(clip.set_parameter(PARAM_GATE_SCALE, 1.06));

        // Two adjacent 16th notes (0.0 and 0.25) with duration 0.25 and gate 1.06.
        // Without swung-duration scaling, beat 0.25 delays to 0.25 + 0.125*0.14 = 0.2675
        // while unscaled duration 0.25*1.06 = 0.2650 would emit NoteOff BEFORE NoteOn!
        assert!(clip.apply_command(
            CMD_SET_NOTES,
            &[
                0.0, 0.25, 48.0, 100.0, 1.0, // first 16th
                0.25, 0.25, 50.0, 100.0, 1.0, // swung odd 16th
            ]
        ));

        let mut note48_off: Option<u64> = None;
        let mut note50_on: Option<u64> = None;
        let mut buf = [(0usize, EventKind::AllNotesOff); 64];
        for block in 0..300u64 {
            let start = block * 128;
            let span = map.span_for_block(start, 128, sr, None);
            clip.process_block_with_span(128, span, None);
            let n = clip.drain_midi_output_with_offsets(&mut buf);
            for &(off, ev) in &buf[..n] {
                match ev {
                    EventKind::NoteOff { note: 48, .. } if note48_off.is_none() => {
                        note48_off = Some(start + off as u64);
                    }
                    EventKind::NoteOn { note: 50, .. } if note50_on.is_none() => {
                        note50_on = Some(start + off as u64);
                    }
                    _ => {}
                }
            }
        }
        let off = note48_off.expect("note 48 NoteOff expected");
        let on = note50_on.expect("note 50 NoteOn expected");
        assert!(
            on < off,
            "legato overlap must survive swing: note 50 NoteOn ({on}) must precede note 48 NoteOff ({off})"
        );
    }

    #[test]
    fn multi_slot_bank_launches_eight_scenes_quantized_and_reports_pending_slot() {
        let sr = 48_000.0;
        let mut clip = MidiClip::with_slots(sr, 8);
        assert_eq!(clip.slot_count(), 8);

        // Preload 4 distinct scenes (slots 0..3) via CMD_LOAD_PATTERN_SLOT with 4-beat quantum.
        for (slot, note) in [(0, 48.0), (1, 55.0), (2, 60.0), (3, 67.0)] {
            assert!(clip.load_pattern_slot_command(&[
                slot as f32,
                4.0,
                4.0,
                0.0,
                0.25,
                note,
                100.0,
                1.0
            ],));
        }
        assert!(clip.set_parameter(PARAM_PATTERN_SLOT, 0.0));

        let map = manifold_node::TempoMap::constant(120.0, 4, 4).unwrap();
        let mut buf = [(0usize, EventKind::AllNotesOff); 64];
        let mut bar0_notes = Vec::new();
        let mut bar1_notes = Vec::new();
        // 1 bar at 120 BPM = 2.0s = 96,000 samples = 750 blocks of 128 frames.
        for block in 0..1_500u64 {
            if block == 200 {
                // Mid-bar 0: request slot 3 (note 67). Must remain pending until bar 1!
                assert!(clip.set_parameter(PARAM_PATTERN_SLOT, 3.0));
                assert_eq!(clip.pattern_status(), Some((0, true)));
                assert_eq!(clip.pending_pattern_slot(), Some(3));
            }
            let start = block * 128;
            let span = map.span_for_block(start, 128, f64::from(sr), None);
            clip.process_block_with_span(128, span, None);
            let n = clip.drain_midi_output_with_offsets(&mut buf);
            for &(_, ev) in &buf[..n] {
                if let EventKind::NoteOn { note, .. } = ev {
                    if block < 749 {
                        bar0_notes.push(note);
                    } else {
                        bar1_notes.push(note);
                    }
                }
            }
        }
        assert_eq!(bar0_notes, vec![48]);
        assert_eq!(bar1_notes, vec![67]);
        assert_eq!(clip.pattern_status(), Some((3, false)));
        assert_eq!(clip.pending_pattern_slot(), None);
    }

    /// Reference sample-by-sample span processor matching the pre-RIVET-39 behavior.
    fn run_reference_span_block(
        clip: &mut MidiClip,
        frames: usize,
        span: TransportSpan,
        phase_out: &mut [f32],
    ) {
        let wrap = if span.loop_wrap_sample >= 0 {
            (span.loop_wrap_sample as usize).min(frames)
        } else {
            usize::MAX
        };
        let start_ppq = span.start_ppq;
        let mut has_prev = clip.span_has_last && clip.was_playing;
        let mut prev_ppq = if has_prev {
            clip.span_last_ppq
        } else {
            start_ppq
        };
        if has_prev && (start_ppq + 1e-9 < prev_ppq || (start_ppq - clip.span_end_ppq) > 1e-5) {
            clip.release_all_active_at(0);
            has_prev = false;
            prev_ppq = start_ppq;
        }
        clip.was_playing = true;
        for (i, slot) in phase_out.iter_mut().enumerate().take(frames) {
            let is_wrap = wrap != usize::MAX && i == wrap;
            let ppq = span.ppq_at_frame(i, frames);
            let phase = clip.sample_at(i, prev_ppq, ppq, has_prev, is_wrap);
            has_prev = true;
            prev_ppq = ppq;
            *slot = phase;
        }
        clip.span_last_ppq = prev_ppq;
        clip.span_end_ppq = span.end_ppq;
        clip.span_has_last = true;
    }

    #[test]
    fn segment_fast_path_is_bit_exact_against_per_sample_oracle_on_dense_clip() {
        use manifold_node::TempoMap;

        let sr = 48_000.0;
        let map = TempoMap::constant(165.81, 4, 4).unwrap();
        let make_dense_clip = || {
            let mut clip = MidiClip::new(sr as f32);
            assert!(clip.set_parameter(PARAM_LENGTH_BEATS, 32.0));
            assert!(clip.set_parameter(PARAM_SWING, 0.22));
            assert!(clip.set_parameter(PARAM_SWING_GRID, 1.0));
            assert!(clip.set_parameter(PARAM_GATE_SCALE, 1.06));
            // 512 dense drum/bass notes with chords, varied durations, and prob < 1.
            let mut args = Vec::with_capacity(512 * 5);
            for i in 0..512 {
                let beat = ((i as f32) * 0.0625) % 32.0;
                let dur = if i % 5 == 0 { 0.25 } else { 0.08 };
                let note = (36 + (i % 24)) as f32;
                let vel = (70 + (i % 50)) as f32;
                let prob = if i % 7 == 0 { 0.8 } else { 1.0 };
                args.extend_from_slice(&[beat, dur, note, vel, prob]);
            }
            assert!(clip.apply_command(CMD_SET_NOTES, &args));
            clip
        };

        let mut fast = make_dense_clip();
        let mut oracle = make_dense_clip();
        let mut fast_buf = [(0usize, EventKind::AllNotesOff); 256];
        let mut oracle_buf = [(0usize, EventKind::AllNotesOff); 256];
        let mut fast_phase = [0.0f32; 128];
        let mut oracle_phase = [0.0f32; 128];

        // Run 4000 blocks (~10.67 s, > 29 beats + loop wrap at 16 beats)
        let mut total_events = 0usize;
        let mut max_phase_err = 0.0f32;
        for blk in 0..4_000u64 {
            let start_sample = blk * 128;
            let span = map.span_for_block(start_sample, 128, sr, Some((0.0, 16.0)));
            fast.process_block_with_span(128, span, Some(&mut fast_phase));
            run_reference_span_block(&mut oracle, 128, span, &mut oracle_phase);

            let fn_count = fast.drain_midi_output_with_offsets(&mut fast_buf);
            let on_count = oracle.drain_midi_output_with_offsets(&mut oracle_buf);
            assert_eq!(
                fn_count, on_count,
                "event count diverged at block {blk} (start_sample={start_sample})"
            );
            assert_eq!(
                &fast_buf[..fn_count],
                &oracle_buf[..on_count],
                "events/offsets diverged at block {blk}"
            );
            assert_eq!(
                fast.active_count,
                fast.active.iter().filter(|s| s.active).count(),
                "active_count drift at block {blk}"
            );
            total_events += fn_count;
            for i in 0..128 {
                let err = (fast_phase[i] - oracle_phase[i]).abs();
                if err > max_phase_err {
                    max_phase_err = err;
                }
            }
        }
        assert!(
            total_events > 800,
            "expected dense event traffic, got {total_events}"
        );
        assert!(
            max_phase_err < 1e-5,
            "phase_out diverged from oracle: max_phase_err={max_phase_err}"
        );
    }
}
