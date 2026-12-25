//! Multi-bar polyphonic MIDI pattern / arrangement clip synced to host PPQ.
//!
//! Emits sample-accurate MIDI `NoteOn` / `NoteOff` events via `drain_midi_output`
//! (zero allocations on the audio thread) and tracks all sounding notes so stopping,
//! wrapping, or transposing never leaves stuck notes.
//!
//! Runtime editing via `apply_command(opcode = 1, args)`:
//! `args` is a packed slice of 5-float note tuples `[beat, duration, note, velocity, prob, ...]`
//! (up to 128 notes). Built-in musical presets (`preset = 1..4`) work out of the box.

use manifold_node::{EventKind, TransportSpan, TransportState};

pub const PARAM_PLAY: u32 = 0;
pub const PARAM_LENGTH_BEATS: u32 = 1;
pub const PARAM_TEMPO: u32 = 2;
pub const PARAM_SWING: u32 = 3;
pub const PARAM_TRANSPOSE: u32 = 4;
pub const PARAM_VEL_SCALE: u32 = 5;
pub const PARAM_GATE_SCALE: u32 = 6;
pub const PARAM_PRESET: u32 = 7; // 0=Custom, 1=BassGroove, 2=ChordStabs, 3=AcidArp, 4=PolyRhythm

pub const CMD_SET_NOTES: u32 = 1;
const MAX_NOTES: usize = 1024;
const MAX_ACTIVE: usize = 128;
const MAX_QUEUE: usize = 1024;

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
    transpose: i32,
    vel_scale: f32,
    gate_scale: f32,
    preset: u32,

    notes: [ClipNote; MAX_NOTES],
    note_count: usize,
    active: [ActiveNote; MAX_ACTIVE],
    out_queue: [EventKind; MAX_QUEUE],
    out_offsets: [usize; MAX_QUEUE],
    out_count: usize,

    beat_phase: f64,
    was_playing: bool,
    span_last_ppq: f64,
    span_has_last: bool,
    rng: u32,
}

impl MidiClip {
    pub fn new(sample_rate: f32) -> Self {
        let mut s = Self {
            sample_rate: sample_rate.max(8_000.0),
            play: true,
            length_beats: 4.0,
            tempo_bpm: 120.0,
            swing: 0.0,
            transpose: 0,
            vel_scale: 1.0,
            gate_scale: 1.0,
            preset: 1,
            notes: [ClipNote::default(); MAX_NOTES],
            note_count: 0,
            active: [ActiveNote::default(); MAX_ACTIVE],
            out_queue: [EventKind::AllNotesOff; MAX_QUEUE],
            out_offsets: [0; MAX_QUEUE],
            out_count: 0,
            beat_phase: 0.0,
            was_playing: false,
            span_last_ppq: 0.0,
            span_has_last: false,
            rng: 0x1234_5678,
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

    #[inline]
    fn push_event(&mut self, ev: EventKind) -> bool {
        self.push_event_at(0, ev)
    }

    fn release_all_active_at(&mut self, offset: usize) {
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
                }
            }
        }
    }

    fn release_all_active(&mut self) {
        self.release_all_active_at(0);
    }

    pub fn load_preset(&mut self, preset: u32) {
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

    pub fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        if opcode != CMD_SET_NOTES || !args.len().is_multiple_of(5) {
            return false;
        }
        let row_count = args.len() / 5;
        if row_count > MAX_NOTES {
            return false;
        }
        self.preset = 0;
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
            PARAM_LENGTH_BEATS => self.length_beats = value.clamp(0.5, 1024.0),
            PARAM_TEMPO => self.tempo_bpm = value.clamp(40.0, 240.0),
            PARAM_SWING => self.swing = value.clamp(0.0, 0.75),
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
            PARAM_LENGTH_BEATS => self.length_beats,
            PARAM_TEMPO => self.tempo_bpm,
            PARAM_SWING => self.swing,
            PARAM_TRANSPOSE => self.transpose as f32,
            PARAM_VEL_SCALE => self.vel_scale,
            PARAM_GATE_SCALE => self.gate_scale,
            PARAM_PRESET => self.preset as f32,
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        self.release_all_active();
        self.beat_phase = 0.0;
        self.was_playing = false;
        self.span_last_ppq = 0.0;
        self.span_has_last = false;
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
    fn swung_beat(&self, beat: f32) -> f64 {
        // Apply classic 16th/8th offbeat swing
        let eighth = (beat * 2.0).floor();
        let frac = (beat * 2.0) - eighth;
        let is_off = (eighth as i32) & 1 != 0;
        let offset = if is_off && frac < 0.1 {
            (self.swing as f64) * 0.25
        } else {
            0.0
        };
        (beat as f64) + offset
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
        let dur = (n.duration as f64) * (self.gate_scale as f64);
        let dur = if dur.is_finite() { dur.max(0.02) } else { 0.02 };

        let mut same_pitch_slot = MAX_ACTIVE;
        let mut free_slot = MAX_ACTIVE;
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

    fn trigger_onsets_at(
        &mut self,
        offset: usize,
        lower: f64,
        upper: f64,
        inclusive_start: bool,
        len: f64,
    ) {
        const EPS: f64 = 1e-12;
        let count = self.note_count;
        for index in 0..count {
            let note = self.notes[index];
            let pos = self.swung_beat(note.beat).rem_euclid(len);
            if !pos.is_finite() || !upper.is_finite() {
                continue;
            }
            if inclusive_start {
                let k = ((upper - pos) / len).round();
                if !k.is_finite() {
                    continue;
                }
                let occ = pos + k * len;
                if (occ - upper).abs() <= EPS {
                    self.fire_note_at(offset, note);
                }
                continue;
            }
            if !lower.is_finite() || upper <= lower {
                continue;
            }
            // Use identical shifted half-open bounds `(lower + EPS, upper + EPS]`
            // across consecutive samples so exact beat boundaries fire once and
            // never double-fire when floating-point rounding lands just below a beat.
            let low_bound = lower + EPS;
            let high_bound = upper + EPS;
            let kf = ((low_bound - pos) / len).floor();
            if !kf.is_finite() {
                continue;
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
    }

    /// Span-driven block processing: evaluates sub-block PPQ per sample, splits
    /// cleanly at `span.loop_wrap_sample`, releases active notes across loop
    /// discontinuities, and records exact in-block sample offsets for every
    /// emitted event.
    pub fn process_block_with_span(
        &mut self,
        frames: usize,
        span: TransportSpan,
        mut phase_out: Option<&mut [f32]>,
    ) {
        if !span.valid {
            self.process_block(frames, TransportState::inactive(), phase_out);
            return;
        }
        let len = (self.length_beats as f64).max(0.5);
        if !self.play || !Self::span_is_playing(span) {
            if self.was_playing || !self.play {
                self.release_all_active_at(0);
            }
            self.was_playing = false;
            self.span_has_last = false;
            if let Some(p) = phase_out {
                let held = if span.start_ppq.is_finite() {
                    (span.start_ppq.rem_euclid(len) / len) as f32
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
        if has_prev && start_ppq + 1e-9 < prev_ppq {
            self.release_all_active_at(0);
            has_prev = false;
            prev_ppq = start_ppq;
        }
        self.was_playing = true;

        for i in 0..frames {
            let is_wrap = wrap != usize::MAX && i == wrap;
            let ppq = span.ppq_at_frame(i, frames);
            let ppq = if ppq.is_finite() { ppq } else { prev_ppq };
            if is_wrap {
                self.release_all_active_at(i);
                prev_ppq = ppq;
                has_prev = true;
                self.trigger_onsets_at(i, ppq, ppq, true, len);
            } else if i == 0 && !has_prev {
                prev_ppq = ppq;
                has_prev = true;
                self.trigger_onsets_at(i, ppq, ppq, true, len);
            } else {
                let dppq = (ppq - prev_ppq).max(0.0);
                if dppq > 0.0 {
                    for slot_index in 0..MAX_ACTIVE {
                        if self.active[slot_index].active {
                            self.active[slot_index].remaining_beats -= dppq;
                            if self.active[slot_index].remaining_beats <= 0.0 {
                                let note = self.active[slot_index].note;
                                if self.push_event_at(i, EventKind::NoteOff { channel: 0, note }) {
                                    self.active[slot_index].active = false;
                                }
                            }
                        }
                    }
                }
                self.trigger_onsets_at(i, prev_ppq, ppq, false, len);
                prev_ppq = ppq;
            }
            if let Some(p) = phase_out.as_deref_mut()
                && i < p.len()
            {
                let phase = (ppq.rem_euclid(len) / len) as f32;
                p[i] = if phase.is_finite() { phase } else { 0.0 };
            }
        }
        self.beat_phase = if span.end_ppq.is_finite() {
            span.end_ppq.rem_euclid(len)
        } else {
            prev_ppq.rem_euclid(len)
        };
        self.span_last_ppq = prev_ppq;
        self.span_has_last = true;
    }

    pub fn process_block(
        &mut self,
        frames: usize,
        transport: TransportState,
        phase_out: Option<&mut [f32]>,
    ) {
        if !self.play || (transport.valid && !transport.playing) {
            if self.was_playing {
                self.release_all_active();
                self.was_playing = false;
            }
            if let Some(p) = phase_out {
                let len = (self.length_beats as f64).max(0.5);
                let held = if transport.valid {
                    (transport.ppq_position.rem_euclid(len) / len) as f32
                } else {
                    0.0
                };
                p.fill(held);
            }
            return;
        }

        let len = (self.length_beats as f64).max(0.5);
        let bpm = if transport.valid && transport.tempo_bpm > 1.0 {
            transport.tempo_bpm
        } else {
            self.tempo_bpm as f64
        };
        let beats_per_sample = (bpm / 60.0) / (self.sample_rate as f64);
        let block_beats = beats_per_sample * (frames as f64);

        let start_beat = if transport.valid && transport.playing {
            transport.ppq_position.rem_euclid(len)
        } else {
            self.beat_phase
        };
        let end_beat = start_beat + block_beats;
        let wrapped = end_beat >= len;

        // Tick down active notes and emit NoteOff when their gate expires
        for i in 0..MAX_ACTIVE {
            if self.active[i].active {
                self.active[i].remaining_beats -= block_beats;
                if self.active[i].remaining_beats <= 0.0 {
                    let note = self.active[i].note;
                    if self.push_event(EventKind::NoteOff { channel: 0, note }) {
                        self.active[i].active = false;
                    }
                }
            }
        }

        // Fire notes whose swung onset lies in [start_beat, end_beat) (including beat 0 on start)
        let first_block = !self.was_playing;
        self.was_playing = true;
        let count = self.note_count;
        for idx in 0..count {
            let n = self.notes[idx];
            let pos = self.swung_beat(n.beat).rem_euclid(len);
            let hit = if first_block && start_beat < 1e-6 && pos < 1e-6 {
                true
            } else if !wrapped {
                pos >= start_beat && pos < end_beat
            } else {
                pos >= start_beat || pos < (end_beat - len)
            };
            if hit {
                self.fire_note_at(0, n);
            }
        }

        if let Some(p) = phase_out {
            for (i, sample) in p.iter_mut().enumerate().take(frames) {
                let b = (start_beat + beats_per_sample * i as f64).rem_euclid(len);
                *sample = (b / len) as f32;
            }
        }
        self.beat_phase = end_beat.rem_euclid(len);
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
}
