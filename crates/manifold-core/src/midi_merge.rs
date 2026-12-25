//! Merges up to four MIDI inputs (`in-1`..`in-4`) into one output.
//!
//! Each `(channel, note)` keeps a bitmask of the inputs currently holding it.
//! Downstream sees exactly one `NoteOn` when the first input presses a note
//! and exactly one `NoteOff` when the last holder releases it, so two
//! controllers playing the same note can never double-allocate a voice or cut
//! each other off. `AllNotesOff` on one input releases only that input's
//! notes. Channel messages pass straight through. Zero heap allocations.

use crate::events::EventKind;
use crate::midi_note_router::MAX_OUTPUT_EVENTS;

pub const MERGE_INPUTS: usize = 4;
const CHANNELS: usize = 16;
const NOTES: usize = 128;

#[derive(Clone, Copy)]
pub struct MidiMerge {
    /// Bit `n` set: input `n` holds this note.
    holders: [[u8; NOTES]; CHANNELS],
}

impl Default for MidiMerge {
    fn default() -> Self {
        Self::new()
    }
}

impl MidiMerge {
    pub fn new() -> Self {
        Self {
            holders: [[0; NOTES]; CHANNELS],
        }
    }

    /// Forget held notes without emitting anything (prepared-graph reset).
    pub fn reset(&mut self) {
        self.holders = [[0; NOTES]; CHANNELS];
    }

    /// Carry held-note ownership across a live graph swap.
    pub fn transfer_state_from(&mut self, previous: &Self) {
        self.holders = previous.holders;
    }

    /// Number of distinct notes sounding downstream.
    pub fn sounding_notes(&self) -> usize {
        self.holders
            .iter()
            .flatten()
            .filter(|&&mask| mask != 0)
            .count()
    }

    fn holders_mut(&mut self, channel: u8, note: u8) -> Option<&mut u8> {
        self.holders
            .get_mut(usize::from(channel))
            .and_then(|notes| notes.get_mut(usize::from(note)))
    }

    /// Merge one event arriving on `input_port` (`0..4`). Returns how many
    /// events were written to `out`.
    pub fn handle(
        &mut self,
        input_port: usize,
        event: EventKind,
        out: &mut [EventKind; MAX_OUTPUT_EVENTS],
    ) -> usize {
        if input_port >= MERGE_INPUTS {
            return 0;
        }
        let bit = 1u8 << input_port;
        match event {
            EventKind::NoteOn {
                channel,
                note,
                velocity: 0,
            } => self.handle(input_port, EventKind::NoteOff { channel, note }, out),
            EventKind::NoteOn { channel, note, .. } => {
                let Some(mask) = self.holders_mut(channel, note) else {
                    return 0;
                };
                let first = *mask == 0;
                *mask |= bit;
                if first {
                    out[0] = event;
                    1
                } else {
                    // Already sounding: a second NoteOn would stack a voice
                    // that one NoteOff could never release.
                    0
                }
            }
            EventKind::NoteOnId {
                channel,
                note,
                note_id,
                ..
            } => {
                if note_id >= 0 {
                    out[0] = event;
                    return 1;
                }
                let Some(mask) = self.holders_mut(channel, note) else {
                    return 0;
                };
                let first = *mask == 0;
                *mask |= bit;
                if first {
                    out[0] = event;
                    1
                } else {
                    0
                }
            }
            EventKind::NoteOff { channel, note } => {
                let Some(mask) = self.holders_mut(channel, note) else {
                    return 0;
                };
                if *mask & bit == 0 {
                    return 0;
                }
                *mask &= !bit;
                if *mask == 0 {
                    out[0] = event;
                    1
                } else {
                    0
                }
            }
            EventKind::NoteOffId {
                channel,
                note,
                note_id,
            } => {
                if note_id >= 0 || channel == 255 || note == 255 {
                    if channel == 255 || note == 255 {
                        for (ch, notes) in self.holders.iter_mut().enumerate() {
                            if channel != 255 && ch != usize::from(channel) {
                                continue;
                            }
                            for (n, mask) in notes.iter_mut().enumerate() {
                                if note != 255 && n != usize::from(note) {
                                    continue;
                                }
                                *mask &= !bit;
                            }
                        }
                    }
                    out[0] = event;
                    return 1;
                }
                let Some(mask) = self.holders_mut(channel, note) else {
                    return 0;
                };
                if *mask & bit == 0 {
                    return 0;
                }
                *mask &= !bit;
                if *mask == 0 {
                    out[0] = event;
                    1
                } else {
                    0
                }
            }
            EventKind::AllNotesOff => self.release_input(input_port, out),
            EventKind::Panic => {
                self.holders = [[0; NOTES]; CHANNELS];
                out[0] = event;
                1
            }
            other => {
                out[0] = other;
                1
            }
        }
    }

    /// Release everything `input_port` holds, e.g. when that input is
    /// disconnected. Notes still held by other inputs keep sounding.
    pub fn release_input(
        &mut self,
        input_port: usize,
        out: &mut [EventKind; MAX_OUTPUT_EVENTS],
    ) -> usize {
        if input_port >= MERGE_INPUTS {
            return 0;
        }
        self.release_where(1u8 << input_port, out)
    }

    /// Release every sounding note downstream.
    pub fn release_all(&mut self, out: &mut [EventKind; MAX_OUTPUT_EVENTS]) -> usize {
        self.release_where(u8::MAX, out)
    }

    fn release_where(&mut self, bits: u8, out: &mut [EventKind; MAX_OUTPUT_EVENTS]) -> usize {
        let mut count = 0;
        for (channel, notes) in self.holders.iter_mut().enumerate() {
            for (note, mask) in notes.iter_mut().enumerate() {
                if *mask & bits == 0 {
                    continue;
                }
                *mask &= !bits;
                if *mask != 0 {
                    continue;
                }
                if count == MAX_OUTPUT_EVENTS {
                    // More releases than one call can carry: silence the
                    // output wholesale and forget everything so no later
                    // NoteOff can be unbalanced.
                    self.holders = [[0; NOTES]; CHANNELS];
                    out[0] = EventKind::AllNotesOff;
                    return 1;
                }
                out[count] = EventKind::NoteOff {
                    channel: channel as u8,
                    note: note as u8,
                };
                count += 1;
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(channel: u8, note: u8) -> EventKind {
        EventKind::NoteOn {
            channel,
            note,
            velocity: 100,
        }
    }

    fn off(channel: u8, note: u8) -> EventKind {
        EventKind::NoteOff { channel, note }
    }

    struct Harness {
        merge: MidiMerge,
        out: [EventKind; MAX_OUTPUT_EVENTS],
        /// Downstream note state as a synth would see it.
        downstream: [[i32; NOTES]; CHANNELS],
    }

    impl Harness {
        fn new() -> Self {
            Self {
                merge: MidiMerge::new(),
                out: [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS],
                downstream: [[0; NOTES]; CHANNELS],
            }
        }

        fn send(&mut self, input: usize, event: EventKind) -> Vec<EventKind> {
            let count = self.merge.handle(input, event, &mut self.out);
            let emitted = self.out[..count].to_vec();
            for event in &emitted {
                match *event {
                    EventKind::NoteOn { channel, note, .. } => {
                        self.downstream[channel as usize][note as usize] += 1
                    }
                    EventKind::NoteOff { channel, note } => {
                        self.downstream[channel as usize][note as usize] -= 1
                    }
                    EventKind::AllNotesOff => self.downstream = [[0; NOTES]; CHANNELS],
                    _ => {}
                }
            }
            emitted
        }

        fn sounding(&self) -> usize {
            self.downstream
                .iter()
                .flatten()
                .filter(|&&n| n != 0)
                .count()
        }

        fn assert_balanced(&self) {
            assert!(
                self.downstream.iter().flatten().all(|&n| n == 0 || n == 1),
                "a note was stacked or released twice downstream"
            );
        }
    }

    #[test]
    fn shared_note_sounds_until_every_holder_releases() {
        let mut h = Harness::new();
        assert_eq!(h.send(0, on(0, 60)), vec![on(0, 60)]);
        assert_eq!(h.send(2, on(0, 60)), vec![], "second press must not stack");
        assert_eq!(h.send(0, off(0, 60)), vec![], "in-3 still holds it");
        assert_eq!(h.sounding(), 1);
        assert_eq!(h.send(2, off(0, 60)), vec![off(0, 60)]);
        assert_eq!(h.sounding(), 0);
        h.assert_balanced();
    }

    #[test]
    fn overlapping_chords_from_four_inputs_end_with_zero_stuck_notes() {
        let mut h = Harness::new();
        let chords: [[u8; 3]; 4] = [[60, 64, 67], [64, 67, 71], [67, 71, 74], [60, 67, 72]];
        for (input, chord) in chords.iter().enumerate() {
            for &note in chord {
                h.send(input, on(0, note));
                h.assert_balanced();
            }
        }
        // C4 E4 G4 B4 D5 C5: six distinct notes however many inputs hold them.
        assert_eq!(h.sounding(), 6);
        // Release in a different order than pressed, with velocity-0 NoteOns.
        for input in [2, 0, 3, 1] {
            for &note in chords[input].iter().rev() {
                h.send(
                    input,
                    EventKind::NoteOn {
                        channel: 0,
                        note,
                        velocity: 0,
                    },
                );
                h.assert_balanced();
            }
        }
        assert_eq!(h.sounding(), 0);
        assert_eq!(h.merge.sounding_notes(), 0);
    }

    #[test]
    fn stray_release_from_a_non_holder_is_swallowed() {
        let mut h = Harness::new();
        h.send(0, on(3, 50));
        assert_eq!(h.send(1, off(3, 50)), vec![]);
        assert_eq!(h.sounding(), 1);
        assert_eq!(h.send(1, off(3, 51)), vec![]);
    }

    #[test]
    fn all_notes_off_releases_only_that_inputs_notes() {
        let mut h = Harness::new();
        h.send(0, on(0, 60));
        h.send(0, on(0, 64));
        h.send(1, on(0, 64));
        h.send(1, on(1, 40));
        let released = h.send(0, EventKind::AllNotesOff);
        assert_eq!(released, vec![off(0, 60)], "E4 is still held by in-2");
        assert_eq!(h.sounding(), 2);
        assert_eq!(
            h.send(1, EventKind::AllNotesOff),
            vec![off(0, 64), off(1, 40)]
        );
        assert_eq!(h.sounding(), 0);
        h.assert_balanced();
    }

    #[test]
    fn release_all_and_overflow_never_leave_stuck_notes() {
        let mut h = Harness::new();
        for note in 0..10 {
            h.send(0, on(0, note));
            h.send(1, on(0, note));
        }
        let count = h.merge.release_all(&mut h.out);
        assert_eq!(count, 10);
        assert_eq!(h.merge.sounding_notes(), 0);

        for note in 0..40 {
            h.send(3, on(5, note));
        }
        assert_eq!(
            h.send(3, EventKind::AllNotesOff),
            vec![EventKind::AllNotesOff]
        );
        assert_eq!(h.sounding(), 0);
        assert_eq!(h.merge.sounding_notes(), 0);
        assert_eq!(h.send(3, off(5, 20)), vec![]);
    }

    #[test]
    fn channel_messages_pass_through_and_bad_ports_are_ignored() {
        let mut h = Harness::new();
        let bend = EventKind::PitchBend {
            channel: 0,
            value: 0,
        };
        assert_eq!(h.send(3, bend), vec![bend]);
        assert_eq!(h.send(4, on(0, 60)), vec![]);
        assert_eq!(h.merge.sounding_notes(), 0);
    }

    #[test]
    fn reset_forgets_without_emitting() {
        let mut h = Harness::new();
        h.send(0, on(0, 60));
        h.merge.reset();
        assert_eq!(h.merge.sounding_notes(), 0);
        assert_eq!(h.send(0, off(0, 60)), vec![]);
    }
}
