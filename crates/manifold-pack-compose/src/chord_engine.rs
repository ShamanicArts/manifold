//! Diatonic, modal & extended harmonic chord & voice-leading engine (`manifold/chord-engine`).
//!
//! Converts incoming single MIDI notes into rich voiced chords (Triad, 7th, 9th,
//! Sus2/4, Quartal, Drop-2, Power/Octave) in any root + scale, with optional
//! smooth voice-leading (minimal pitch-center jump from the previous chord),
//! inversions, and zero stuck notes on release!

use manifold_node::EventKind;

use crate::scales::scale_degrees_or_mask;

pub const PARAM_ROOT: u32 = 0; // 0..11
pub const PARAM_SCALE: u32 = 1; // 0..7
pub const PARAM_VOICING: u32 = 2; // 0=Triad, 1=Seventh, 2=Ninth, 3=Sus4, 4=Quartal, 5=Drop2, 6=PowerOct
pub const PARAM_INVERSION: u32 = 3; // 0..3
pub const PARAM_VOICE_LEAD: u32 = 4; // 0/1
pub const PARAM_SPREAD_OCT: u32 = 5; // 0..2
pub const PARAM_VEL_SPREAD: u32 = 6; // 0..1
pub const PARAM_ENABLED: u32 = 7; // 0=bypass passthrough, 1=active
pub const PARAM_SCALE_MASK: u32 = 8; // 0=use named scale, 1..4095=12-bit custom scale mask
pub const PARAM_STRUM_MS: u32 = 9; // 0..250 ms strum spread between chord voices

/// Upload 1..=5 signed semitone offsets relative to trigger note (`[]` clears custom chord).
pub const CMD_SET_CUSTOM_INTERVALS: u32 = 1;

const MAX_CHORD_VOICES: usize = 5;
const MAX_HELD_KEYS: usize = 16;
const MAX_QUEUE: usize = 512;
const MAX_PENDING_STRUM: usize = 64;

#[derive(Clone, Copy, Default)]
struct PendingStrum {
    active: bool,
    samples_left: usize,
    channel: u8,
    note: u8,
    velocity: u8,
    trigger_note: u8,
}

#[derive(Clone, Copy, Default)]
struct HeldChord {
    active: bool,
    trigger_note: u8,
    channel: u8,
    notes: [u8; MAX_CHORD_VOICES],
    count: usize,
    seq: u64,
}

pub struct ChordEngine {
    sample_rate: f32,
    root: u8,
    scale: u32,
    voicing: u32,
    inversion: u32,
    voice_lead: bool,
    spread_oct: u32,
    vel_spread: f32,
    enabled: bool,
    scale_mask: u16,
    strum_ms: f32,
    custom_intervals: [i32; MAX_CHORD_VOICES],
    custom_interval_count: usize,

    last_center: f32,
    held: [HeldChord; MAX_HELD_KEYS],
    pending_strum: [PendingStrum; MAX_PENDING_STRUM],
    next_seq: u64,
    queue: [EventKind; MAX_QUEUE],
    q_offsets: [usize; MAX_QUEUE],
    q_len: usize,
}

impl Default for ChordEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl ChordEngine {
    pub fn new() -> Self {
        Self::with_sample_rate(48_000.0)
    }

    pub fn with_sample_rate(sample_rate: f32) -> Self {
        Self {
            sample_rate: sample_rate.max(8_000.0),
            root: 0,
            scale: 2,   // Natural Minor
            voicing: 1, // Seventh
            inversion: 0,
            voice_lead: true,
            spread_oct: 0,
            vel_spread: 0.18,
            enabled: true,
            scale_mask: 0,
            strum_ms: 0.0,
            custom_intervals: [0; MAX_CHORD_VOICES],
            custom_interval_count: 0,
            last_center: 64.0,
            held: [HeldChord::default(); MAX_HELD_KEYS],
            pending_strum: [PendingStrum::default(); MAX_PENDING_STRUM],
            next_seq: 0,
            queue: [EventKind::AllNotesOff; MAX_QUEUE],
            q_offsets: [0; MAX_QUEUE],
            q_len: 0,
        }
    }

    #[inline]
    fn push_at(&mut self, offset: usize, ev: EventKind) {
        if self.q_len < self.queue.len() {
            self.queue[self.q_len] = ev;
            self.q_offsets[self.q_len] = offset;
            self.q_len += 1;
        }
    }

    #[inline]
    fn push(&mut self, ev: EventKind) {
        self.push_at(0, ev);
    }

    pub fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        if opcode != CMD_SET_CUSTOM_INTERVALS {
            return false;
        }
        if args.is_empty() {
            self.custom_interval_count = 0;
            return true;
        }
        if args.len() > MAX_CHORD_VOICES {
            return false;
        }
        #[allow(clippy::needless_range_loop)] // Blood-lowered loop
        for i in 0..args.len() {
            if !args[i].is_finite() {
                return false;
            }
        }
        #[allow(clippy::needless_range_loop)] // Blood-lowered loop
        for i in 0..args.len() {
            self.custom_intervals[i] = args[i].round().clamp(-36.0, 36.0) as i32;
        }
        self.custom_interval_count = args.len();
        true
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_ROOT => self.root = value.round().clamp(0.0, 11.0) as u8,
            PARAM_SCALE => self.scale = value.round().clamp(0.0, 7.0) as u32,
            PARAM_VOICING => self.voicing = value.round().clamp(0.0, 6.0) as u32,
            PARAM_INVERSION => self.inversion = value.round().clamp(0.0, 3.0) as u32,
            PARAM_VOICE_LEAD => self.voice_lead = value >= 0.5,
            PARAM_SPREAD_OCT => self.spread_oct = value.round().clamp(0.0, 2.0) as u32,
            PARAM_VEL_SPREAD => self.vel_spread = value.clamp(0.0, 1.0),
            PARAM_ENABLED => {
                let next = value >= 0.5;
                if self.enabled && !next {
                    self.release_all_held();
                }
                self.enabled = next;
            }
            PARAM_SCALE_MASK => self.scale_mask = value.round().clamp(0.0, 4095.0) as u16,
            PARAM_STRUM_MS => self.strum_ms = value.clamp(0.0, 250.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_ROOT => self.root as f32,
            PARAM_SCALE => self.scale as f32,
            PARAM_VOICING => self.voicing as f32,
            PARAM_INVERSION => self.inversion as f32,
            PARAM_VOICE_LEAD => f32::from(self.voice_lead),
            PARAM_SPREAD_OCT => self.spread_oct as f32,
            PARAM_VEL_SPREAD => self.vel_spread,
            PARAM_ENABLED => {
                if self.enabled {
                    1.0
                } else {
                    0.0
                }
            }
            PARAM_SCALE_MASK => self.scale_mask as f32,
            PARAM_STRUM_MS => self.strum_ms,
            _ => return None,
        })
    }

    fn release_all_held(&mut self) {
        for i in 0..self.pending_strum.len() {
            self.pending_strum[i].active = false;
        }
        for slot in &mut self.held {
            if slot.active {
                for &n in &slot.notes[..slot.count] {
                    if self.q_len < self.queue.len() {
                        self.queue[self.q_len] = EventKind::NoteOff {
                            channel: slot.channel,
                            note: n,
                        };
                        self.q_offsets[self.q_len] = 0;
                        self.q_len += 1;
                    }
                }
                slot.active = false;
            }
        }
    }

    pub fn reset(&mut self) {
        self.release_all_held();
        self.next_seq = 0;
    }

    fn build_chord(&mut self, trigger_note: u8) -> ([u8; MAX_CHORD_VOICES], usize) {
        let mut notes = [0i32; MAX_CHORD_VOICES];
        let count = if self.custom_interval_count > 0 {
            let c = self.custom_interval_count.min(MAX_CHORD_VOICES);
            for k in 0..c {
                notes[k] = trigger_note as i32 + self.custom_intervals[k];
            }
            c
        } else {
            let mut deg_buf = [0u8; 12];
            let dlen = scale_degrees_or_mask(self.scale, self.scale_mask, &mut deg_buf);
            let rel = (trigger_note as i32 - self.root as i32).rem_euclid(12) as u8;
            let oct_base = trigger_note as i32 - rel as i32;

            // Snap trigger pitch to nearest scale degree across adjacent octave periods.
            let trigger_i32 = trigger_note as i32;
            let mut best_deg = 0usize;
            let mut best_oct_shift = 0i32;
            let mut best_dist = i32::MAX;
            for oct_shift in -1..=1 {
                #[allow(clippy::needless_range_loop)] // Blood-lowered loop
                for i in 0..dlen {
                    let d = deg_buf[i];
                    let candidate = oct_base + oct_shift * 12 + d as i32;
                    if !(0..=127).contains(&candidate) {
                        continue;
                    }
                    let dist = (candidate - trigger_i32).abs();
                    if dist < best_dist {
                        best_dist = dist;
                        best_deg = i;
                        best_oct_shift = oct_shift;
                    }
                }
            }
            let snapped_oct_base = oct_base + best_oct_shift * 12;

            // Stack scale-degree offsets for the requested voicing
            let offsets: &[usize] = match self.voicing {
                0 => &[0, 2, 4],       // Triad
                1 => &[0, 2, 4, 6],    // Seventh
                2 => &[0, 2, 4, 6, 8], // Ninth
                3 => &[0, 3, 4],       // Sus4
                4 => &[0, 3, 6, 9],    // Quartal
                5 => &[0, 2, 4, 6],    // Drop-2 (applied below)
                _ => &[0, 4, 7],       // Power + Octave
            };

            let c = offsets.len().min(MAX_CHORD_VOICES);
            for (k, &off) in offsets.iter().take(c).enumerate() {
                let deg_idx = best_deg + off;
                let extra_oct = (deg_idx / dlen) as i32;
                let semi = deg_buf[deg_idx % dlen] as i32;
                notes[k] = snapped_oct_base + extra_oct * 12 + semi;
            }
            c
        };

        // Apply inversion
        for _ in 0..(self.inversion as usize).min(count) {
            notes[0] += 12;
            notes[..count].sort_unstable();
        }

        // Drop-2: drop second-highest voice down an octave
        if self.voicing == 5 && count >= 4 {
            notes[count - 2] -= 12;
            notes[..count].sort_unstable();
        }

        // Optional voice leading: fold upper voices into octave nearest `last_center`
        if self.voice_lead && count >= 3 {
            let target = self.last_center;
            for n in notes[1..count].iter_mut() {
                while (*n as f32) - target > 6.5 {
                    *n -= 12;
                }
                while target - (*n as f32) > 6.5 {
                    *n += 12;
                }
            }
            notes[..count].sort_unstable();
        }

        // Optional spread: lift alternating voices
        if self.spread_oct > 0 && count >= 3 {
            for (k, n) in notes[..count].iter_mut().enumerate() {
                if k % 2 == 1 {
                    *n += 12 * (self.spread_oct as i32);
                }
            }
        }

        let mut out = [60u8; MAX_CHORD_VOICES];
        let mut center_sum = 0.0f32;
        for (k, &n) in notes[..count].iter().enumerate() {
            let clamped = n.clamp(0, 127) as u8;
            out[k] = clamped;
            center_sum += clamped as f32;
        }
        if count > 0 {
            self.last_center = center_sum / (count as f32);
        }
        (out, count)
    }

    pub fn send_event(&mut self, event: EventKind) {
        if !self.enabled {
            match event {
                EventKind::AllNotesOff => {
                    self.reset();
                    self.push(EventKind::AllNotesOff);
                }
                EventKind::Panic => {
                    self.reset();
                    self.push(EventKind::Panic);
                }
                other => self.push(other),
            }
            return;
        }
        match event {
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } => {
                if velocity == 0 {
                    self.release_trigger(channel, note);
                    return;
                }
                self.release_trigger(channel, note);
                let (chord, count) = self.build_chord(note);
                // Select a free slot, or steal the oldest active slot and release
                // its notes before emitting the new chord so no NoteOn is ever orphaned.
                let mut found_free = false;
                let mut slot_index = 0usize;
                // Indexed loop required: manifold-blood lowers this kernel without `.iter()`.
                #[allow(clippy::needless_range_loop)]
                for i in 0..self.held.len() {
                    if !self.held[i].active {
                        slot_index = i;
                        found_free = true;
                        break;
                    }
                }
                if !found_free {
                    let mut victim = 0usize;
                    let mut min_seq = self.held[0].seq;
                    #[allow(clippy::needless_range_loop)]
                    for i in 1..self.held.len() {
                        if self.held[i].seq < min_seq {
                            min_seq = self.held[i].seq;
                            victim = i;
                        }
                    }
                    if self.q_len + self.held[victim].count + count > self.queue.len() {
                        return;
                    }
                    let v_ch = self.held[victim].channel;
                    let v_count = self.held[victim].count;
                    let v_notes = self.held[victim].notes;
                    for &cn in &v_notes[..v_count] {
                        self.push(EventKind::NoteOff {
                            channel: v_ch,
                            note: cn,
                        });
                    }
                    self.held[victim].active = false;
                    slot_index = victim;
                }
                if self.q_len + count > self.queue.len() {
                    return;
                }
                let strum_step = if self.strum_ms > 0.01 {
                    ((self.strum_ms * 0.001) * self.sample_rate).round() as usize
                } else {
                    0
                };
                #[allow(clippy::needless_range_loop)] // Blood-lowered loop
                for k in 0..count {
                    let cn = chord[k];
                    let v_scale = 1.0 - (k as f32 / count.max(1) as f32) * self.vel_spread * 0.35;
                    let vel = ((velocity as f32) * v_scale).round().clamp(1.0, 127.0) as u8;
                    let delay = k * strum_step;
                    if delay == 0 {
                        self.push(EventKind::NoteOn {
                            channel,
                            note: cn,
                            velocity: vel,
                        });
                    } else {
                        let mut queued = false;
                        for pi in 0..self.pending_strum.len() {
                            if !self.pending_strum[pi].active {
                                self.pending_strum[pi] = PendingStrum {
                                    active: true,
                                    samples_left: delay,
                                    channel,
                                    note: cn,
                                    velocity: vel,
                                    trigger_note: note,
                                };
                                queued = true;
                                break;
                            }
                        }
                        if !queued {
                            self.push(EventKind::NoteOn {
                                channel,
                                note: cn,
                                velocity: vel,
                            });
                        }
                    }
                }
                let seq = self.next_seq;
                self.next_seq = self.next_seq.wrapping_add(1);
                self.held[slot_index] = HeldChord {
                    active: true,
                    trigger_note: note,
                    channel,
                    notes: chord,
                    count,
                    seq,
                };
            }
            EventKind::NoteOff { channel, note } => {
                self.release_trigger(channel, note);
            }
            EventKind::AllNotesOff => {
                self.reset();
                self.push(EventKind::AllNotesOff);
            }
            EventKind::Panic => {
                self.reset();
                self.push(EventKind::Panic);
            }
            other => self.push(other),
        }
    }

    fn release_trigger(&mut self, channel: u8, note: u8) {
        for pi in 0..self.pending_strum.len() {
            if self.pending_strum[pi].active
                && self.pending_strum[pi].channel == channel
                && self.pending_strum[pi].trigger_note == note
            {
                self.pending_strum[pi].active = false;
            }
        }
        for slot in &mut self.held {
            if slot.active && slot.trigger_note == note && slot.channel == channel {
                for &cn in &slot.notes[..slot.count] {
                    if self.q_len < self.queue.len() {
                        self.queue[self.q_len] = EventKind::NoteOff { channel, note: cn };
                        self.q_offsets[self.q_len] = 0;
                        self.q_len += 1;
                    }
                }
                slot.active = false;
            }
        }
    }

    pub fn process_block(&mut self, frames: usize) {
        if frames == 0 {
            return;
        }
        for pi in 0..self.pending_strum.len() {
            if !self.pending_strum[pi].active {
                continue;
            }
            if self.pending_strum[pi].samples_left < frames {
                let offset = self.pending_strum[pi].samples_left;
                let ev = EventKind::NoteOn {
                    channel: self.pending_strum[pi].channel,
                    note: self.pending_strum[pi].note,
                    velocity: self.pending_strum[pi].velocity,
                };
                self.pending_strum[pi].active = false;
                if self.q_len < self.queue.len() {
                    self.queue[self.q_len] = ev;
                    self.q_offsets[self.q_len] = offset;
                    self.q_len += 1;
                }
            } else {
                self.pending_strum[pi].samples_left -= frames;
            }
        }
    }

    pub fn drain_midi_output_with_offsets(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        let n = self.q_len.min(out.len());
        for (dst, (&ev, &offset)) in out
            .iter_mut()
            .zip(self.queue[..n].iter().zip(&self.q_offsets[..n]))
        {
            *dst = (offset, ev);
        }
        if n < self.q_len {
            self.queue.copy_within(n..self.q_len, 0);
            self.q_offsets.copy_within(n..self.q_len, 0);
            self.q_len -= n;
        } else {
            self.q_len = 0;
        }
        n
    }

    pub fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        let n = self.q_len.min(out.len());
        for (dst, &ev) in out.iter_mut().zip(&self.queue[..n]) {
            *dst = (0, ev);
        }
        if n < self.q_len {
            self.queue.copy_within(n..self.q_len, 0);
            self.q_offsets.copy_within(n..self.q_len, 0);
            self.q_len -= n;
        } else {
            self.q_len = 0;
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twenty_four_simultaneous_triggers_leave_zero_orphaned_notes() {
        let mut engine = ChordEngine::new();
        let mut emitted = Vec::new();
        let drain_all = |eng: &mut ChordEngine, dst: &mut Vec<EventKind>| {
            let mut buf = [(0usize, EventKind::AllNotesOff); 64];
            loop {
                let n = eng.drain_midi_output(&mut buf);
                if n == 0 {
                    break;
                }
                for &(_, ev) in &buf[..n] {
                    dst.push(ev);
                }
                if n < buf.len() {
                    break;
                }
            }
        };

        // Fire 24 distinct trigger notes without releasing (exceeds MAX_HELD_KEYS=16).
        for key in 48u8..72u8 {
            engine.send_event(EventKind::NoteOn {
                channel: 0,
                note: key,
                velocity: 100,
            });
            drain_all(&mut engine, &mut emitted);
        }
        // Release all 24 triggers.
        for key in 48u8..72u8 {
            engine.send_event(EventKind::NoteOff {
                channel: 0,
                note: key,
            });
            drain_all(&mut engine, &mut emitted);
        }

        let mut note_ons = 0usize;
        let mut note_offs = 0usize;
        let mut pitch_balance = [0i32; 128];
        for ev in &emitted {
            match *ev {
                EventKind::NoteOn { note, .. } => {
                    note_ons += 1;
                    pitch_balance[note as usize] += 1;
                }
                EventKind::NoteOff { note, .. } => {
                    note_offs += 1;
                    pitch_balance[note as usize] -= 1;
                }
                _ => {}
            }
        }
        assert_eq!(note_ons, 24 * 4);
        assert_eq!(note_offs, 24 * 4);
        assert!(
            pitch_balance.iter().all(|&b| b == 0),
            "orphaned pitch balance: {pitch_balance:?}"
        );
    }

    #[test]
    fn closest_scale_degree_search_crosses_adjacent_octave_boundary() {
        let mut engine = ChordEngine::new();
        assert!(engine.set_parameter(PARAM_ROOT, 0.0));
        assert!(engine.set_parameter(PARAM_SCALE, 6.0)); // Hirajoshi: [0, 2, 3, 7, 8]
        assert!(engine.set_parameter(PARAM_VOICING, 0.0)); // Triad
        assert!(engine.set_parameter(PARAM_VOICE_LEAD, 0.0)); // Disabled

        engine.send_event(EventKind::NoteOn {
            channel: 0,
            note: 71,
            velocity: 100,
        });
        let mut buf = [(0usize, EventKind::AllNotesOff); 16];
        let n = engine.drain_midi_output(&mut buf);
        let pitches: Vec<u8> = buf[..n]
            .iter()
            .filter_map(|&(_, ev)| match ev {
                EventKind::NoteOn { note, .. } => Some(note),
                _ => None,
            })
            .collect();
        // 71 is 1 semitone from 72 (next octave root) vs 3 semitones from 68.
        assert_eq!(
            pitches.first().copied(),
            Some(72),
            "trigger 71 must snap to adjacent-octave 72 over 68, got {pitches:?}"
        );
        assert_eq!(pitches, vec![72, 75, 80]);
    }
}
