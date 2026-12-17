//! Keyboard split: one MIDI input, notes below `split_note` (parameter 0,
//! `0..=127`, default 60 = C4) go to output `low` (port 0), notes at or above
//! it to `high` (port 1). Channel messages (pitch bend, CC such as sustain)
//! go to both zones. Notes keep the zone they started in; moving the split
//! mid-chord releases exactly the held notes that changed zone, so neither
//! output is left with stuck notes. Zero heap allocations in the event path.

use crate::events::EventKind;
use crate::midi_split::{SplitEvents, SplitTracker};

pub const LOW_PORT: usize = 0;
pub const HIGH_PORT: usize = 1;
pub const PARAM_SPLIT_NOTE: u32 = 0;
pub const DEFAULT_SPLIT_NOTE: u8 = 60;

#[derive(Clone, Copy)]
pub struct MidiNoteSplit {
    split_note: u8,
    tracker: SplitTracker,
}

impl Default for MidiNoteSplit {
    fn default() -> Self {
        Self::new(DEFAULT_SPLIT_NOTE)
    }
}

impl MidiNoteSplit {
    /// `split_note` is clamped to `0..=127`; it is the lowest note of `high`.
    pub fn new(split_note: u8) -> Self {
        Self {
            split_note: split_note.min(127),
            tracker: SplitTracker::default(),
        }
    }

    pub fn split_note(&self) -> u8 {
        self.split_note
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        (id == PARAM_SPLIT_NOTE).then_some(f32::from(self.split_note))
    }

    /// Forget held notes without emitting anything (prepared-graph reset).
    pub fn reset(&mut self) {
        self.tracker.reset();
    }

    /// Carry held-note ownership across a live graph swap.
    pub fn transfer_state_from(&mut self, previous: &Self) {
        self.tracker = previous.tracker;
    }

    /// Number of notes currently held on `port`.
    pub fn held_notes(&self, port: usize) -> usize {
        self.tracker.held_on(port)
    }

    fn port_for(split_note: u8, note: u8) -> usize {
        if note < split_note {
            LOW_PORT
        } else {
            HIGH_PORT
        }
    }

    /// Accepts whole-number notes `0..=127`. On a change, `out` receives
    /// `NoteOff`s for held notes that crossed into the other zone.
    pub fn set_parameter(&mut self, id: u32, value: f32, out: &mut SplitEvents) -> bool {
        out.clear();
        if id != PARAM_SPLIT_NOTE || !(0.0..=127.0).contains(&value) || value.fract() != 0.0 {
            return false;
        }
        let next = value as u8;
        if next != self.split_note {
            self.split_note = next;
            self.tracker
                .reroute(|_, note| Self::port_for(next, note), out);
        }
        true
    }

    /// Route one input event; `out` is cleared and then filled per output.
    pub fn handle(&mut self, event: EventKind, out: &mut SplitEvents) {
        out.clear();
        let split_note = self.split_note;
        self.tracker.handle(
            event,
            |_, note| Self::port_for(split_note, note),
            |_| None,
            out,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(note: u8) -> EventKind {
        EventKind::NoteOn {
            channel: 0,
            note,
            velocity: 90,
        }
    }

    fn off(note: u8) -> EventKind {
        EventKind::NoteOff { channel: 0, note }
    }

    #[test]
    fn splits_at_middle_c_by_default_and_shares_channel_messages() {
        let mut split = MidiNoteSplit::default();
        let mut out = SplitEvents::new();
        split.handle(on(59), &mut out);
        assert_eq!(out.port(LOW_PORT), &[on(59)]);
        assert!(out.port(HIGH_PORT).is_empty());
        split.handle(on(60), &mut out);
        assert_eq!(out.port(HIGH_PORT), &[on(60)]);
        assert!(out.port(LOW_PORT).is_empty());

        let sustain = EventKind::ControlChange {
            channel: 0,
            controller: 64,
            value: 127,
        };
        split.handle(sustain, &mut out);
        assert_eq!(out.port(LOW_PORT), &[sustain]);
        assert_eq!(out.port(HIGH_PORT), &[sustain]);
    }

    #[test]
    fn moving_the_split_mid_chord_never_leaves_stuck_notes() {
        let mut split = MidiNoteSplit::new(60);
        let mut out = SplitEvents::new();
        // Left hand C2-G2-C3 (low), right hand E4-G4-C5 (high).
        for note in [36, 43, 48, 64, 67, 72] {
            split.handle(on(note), &mut out);
        }
        assert_eq!(split.held_notes(LOW_PORT), 3);
        assert_eq!(split.held_notes(HIGH_PORT), 3);

        // Raise the split to G4: E4 now belongs to `low`, so it is released on
        // `high` where it is sounding. G4 and C5 stay on `high`.
        assert!(split.set_parameter(PARAM_SPLIT_NOTE, 67.0, &mut out));
        assert!(out.port(LOW_PORT).is_empty());
        assert_eq!(out.port(HIGH_PORT), &[off(64)]);

        // Drop the split to C#2: G2 and C3 cross to `high`; C2 stays `low`.
        assert!(split.set_parameter(PARAM_SPLIT_NOTE, 37.0, &mut out));
        assert_eq!(out.port(LOW_PORT), &[off(43), off(48)]);
        assert!(out.port(HIGH_PORT).is_empty());
        assert_eq!(split.held_notes(LOW_PORT), 1);

        // Release every key. Each output gets exactly one NoteOff per note it
        // still holds, and nothing else.
        let mut released = [Vec::new(), Vec::new()];
        for note in [36, 43, 48, 64, 67, 72] {
            split.handle(off(note), &mut out);
            for port in [LOW_PORT, HIGH_PORT] {
                released[port].extend_from_slice(out.port(port));
            }
        }
        assert_eq!(released[LOW_PORT], vec![off(36)]);
        assert_eq!(released[HIGH_PORT], vec![off(67), off(72)]);
        assert_eq!(split.held_notes(LOW_PORT) + split.held_notes(HIGH_PORT), 0);
    }

    #[test]
    fn crossing_notes_do_not_retrigger_and_new_strikes_use_the_new_zone() {
        let mut split = MidiNoteSplit::new(60);
        let mut out = SplitEvents::new();
        split.handle(on(62), &mut out);
        assert!(split.set_parameter(PARAM_SPLIT_NOTE, 64.0, &mut out));
        assert_eq!(out.port(HIGH_PORT), &[off(62)]);
        assert!(
            out.port(LOW_PORT).is_empty(),
            "no retrigger in the new zone"
        );
        split.handle(on(62), &mut out);
        assert_eq!(out.port(LOW_PORT), &[on(62)]);
        split.handle(off(62), &mut out);
        assert_eq!(out.port(LOW_PORT), &[off(62)]);
    }

    #[test]
    fn all_notes_off_and_invalid_parameters() {
        let mut split = MidiNoteSplit::new(60);
        let mut out = SplitEvents::new();
        split.handle(on(40), &mut out);
        split.handle(on(80), &mut out);
        split.handle(EventKind::AllNotesOff, &mut out);
        assert_eq!(out.port(LOW_PORT), &[EventKind::AllNotesOff]);
        assert_eq!(out.port(HIGH_PORT), &[EventKind::AllNotesOff]);
        assert_eq!(split.held_notes(LOW_PORT) + split.held_notes(HIGH_PORT), 0);

        for bad in [-1.0, 128.0, 60.5, f32::INFINITY] {
            assert!(!split.set_parameter(PARAM_SPLIT_NOTE, bad, &mut out));
        }
        assert_eq!(split.target_parameter(PARAM_SPLIT_NOTE), Some(60.0));
        assert!(split.set_parameter(PARAM_SPLIT_NOTE, 0.0, &mut out));
        split.handle(on(0), &mut out);
        assert_eq!(
            out.port(HIGH_PORT),
            &[on(0)],
            "split 0 sends everything high"
        );
    }

    #[test]
    fn live_swap_keeps_held_notes_releasable() {
        let mut old = MidiNoteSplit::new(60);
        let mut out = SplitEvents::new();
        old.handle(on(48), &mut out);
        let mut next = MidiNoteSplit::new(60);
        next.transfer_state_from(&old);
        next.handle(off(48), &mut out);
        assert_eq!(out.port(LOW_PORT), &[off(48)]);
    }
}
