//! Splits one MIDI input by channel: events on the selected `channel`
//! (parameter 0, `0..=15`) go to output `match` (port 0), everything else to
//! `other` (port 1). Notes keep the output they started on; changing `channel`
//! mid-chord releases exactly the held notes whose route changed, so neither
//! output is left with stuck notes. Zero heap allocations in the event path.

use crate::events::EventKind;
use crate::midi_split::{SplitEvents, SplitTracker};

pub const MATCH_PORT: usize = 0;
pub const OTHER_PORT: usize = 1;
pub const PARAM_CHANNEL: u32 = 0;

#[derive(Clone, Copy, Default)]
pub struct MidiChannelSplit {
    channel: u8,
    tracker: SplitTracker,
}

impl MidiChannelSplit {
    /// `channel` is zero-based (`0` = MIDI channel 1) and clamped to `0..=15`.
    pub fn new(channel: u8) -> Self {
        Self {
            channel: channel.min(15),
            tracker: SplitTracker::default(),
        }
    }

    pub fn channel(&self) -> u8 {
        self.channel
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        (id == PARAM_CHANNEL).then_some(f32::from(self.channel))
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

    fn port_for(selected: u8, channel: u8) -> usize {
        if channel == selected {
            MATCH_PORT
        } else {
            OTHER_PORT
        }
    }

    /// Accepts whole-number channels `0..=15`. On a change, `out` receives
    /// `NoteOff`s for held notes that now belong to the other output.
    pub fn set_parameter(&mut self, id: u32, value: f32, out: &mut SplitEvents) -> bool {
        out.clear();
        if id != PARAM_CHANNEL || !(0.0..=15.0).contains(&value) || value.fract() != 0.0 {
            return false;
        }
        let next = value as u8;
        if next != self.channel {
            self.channel = next;
            self.tracker
                .reroute(|channel, _| Self::port_for(next, channel), out);
        }
        true
    }

    /// Route one input event; `out` is cleared and then filled per output.
    pub fn handle(&mut self, event: EventKind, out: &mut SplitEvents) {
        out.clear();
        let selected = self.channel;
        self.tracker.handle(
            event,
            |channel, _| Self::port_for(selected, channel),
            |channel| (channel < 16).then(|| Self::port_for(selected, channel)),
            out,
        );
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

    #[test]
    fn routes_selected_channel_to_match_and_the_rest_to_other() {
        let mut split = MidiChannelSplit::new(2);
        let mut out = SplitEvents::new();
        split.handle(on(2, 60), &mut out);
        assert_eq!(out.port(MATCH_PORT), &[on(2, 60)]);
        assert!(out.port(OTHER_PORT).is_empty());
        split.handle(on(0, 64), &mut out);
        assert!(out.port(MATCH_PORT).is_empty());
        assert_eq!(out.port(OTHER_PORT), &[on(0, 64)]);

        let bend = EventKind::PitchBend {
            channel: 2,
            value: 9000,
        };
        split.handle(bend, &mut out);
        assert_eq!(out.port(MATCH_PORT), &[bend]);
        let cc = EventKind::ControlChange {
            channel: 5,
            controller: 64,
            value: 127,
        };
        split.handle(cc, &mut out);
        assert_eq!(out.port(OTHER_PORT), &[cc]);
    }

    #[test]
    fn velocity_zero_note_on_releases_like_note_off() {
        let mut split = MidiChannelSplit::new(0);
        let mut out = SplitEvents::new();
        split.handle(on(0, 60), &mut out);
        split.handle(
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 0,
            },
            &mut out,
        );
        // Released as a canonical NoteOff on the output holding the note.
        assert_eq!(out.port(MATCH_PORT), &[off(0, 60)]);
        assert_eq!(split.held_notes(MATCH_PORT), 0);
    }

    #[test]
    fn changing_channel_mid_chord_releases_moved_notes_and_keeps_the_rest() {
        let mut split = MidiChannelSplit::new(0);
        let mut out = SplitEvents::new();
        // Chord on channel 1 (match), bass on channel 2 and pad on channel 3 (other).
        for note in [60, 64, 67] {
            split.handle(on(0, note), &mut out);
        }
        split.handle(on(1, 36), &mut out);
        split.handle(on(2, 48), &mut out);

        // Select channel 2: the channel-1 chord moves to `other` and the bass
        // moves to `match`. All four are released where they sound; the pad
        // on channel 3 was and stays on `other`.
        assert!(split.set_parameter(PARAM_CHANNEL, 1.0, &mut out));
        assert_eq!(out.port(MATCH_PORT), &[off(0, 60), off(0, 64), off(0, 67)]);
        assert_eq!(out.port(OTHER_PORT), &[off(1, 36)]);
        assert_eq!(split.held_notes(MATCH_PORT), 0);
        assert_eq!(split.held_notes(OTHER_PORT), 1);

        // Late releases of the moved notes are swallowed: nothing doubles up.
        for event in [off(0, 60), off(0, 64), off(0, 67), off(1, 36)] {
            split.handle(event, &mut out);
            assert!(out.is_empty(), "stray release for {event:?}");
        }
        // The untouched pad still releases on `other`.
        split.handle(off(2, 48), &mut out);
        assert_eq!(out.port(OTHER_PORT), &[off(2, 48)]);

        // New notes follow the new channel.
        split.handle(on(1, 40), &mut out);
        assert_eq!(out.port(MATCH_PORT), &[on(1, 40)]);
        split.handle(off(1, 40), &mut out);
        assert_eq!(out.port(MATCH_PORT), &[off(1, 40)]);
        assert_eq!(
            split.held_notes(MATCH_PORT) + split.held_notes(OTHER_PORT),
            0
        );
    }

    #[test]
    fn same_channel_and_invalid_values_emit_nothing() {
        let mut split = MidiChannelSplit::new(3);
        let mut out = SplitEvents::new();
        split.handle(on(3, 60), &mut out);
        assert!(split.set_parameter(PARAM_CHANNEL, 3.0, &mut out));
        assert!(out.is_empty());
        for bad in [-1.0, 16.0, 2.5, f32::NAN] {
            assert!(!split.set_parameter(PARAM_CHANNEL, bad, &mut out));
        }
        assert!(!split.set_parameter(1, 0.0, &mut out));
        assert_eq!(split.target_parameter(PARAM_CHANNEL), Some(3.0));
        assert_eq!(split.held_notes(MATCH_PORT), 1);
    }

    #[test]
    fn all_notes_off_reaches_both_outputs_and_clears_tracking() {
        let mut split = MidiChannelSplit::new(0);
        let mut out = SplitEvents::new();
        split.handle(on(0, 60), &mut out);
        split.handle(on(9, 38), &mut out);
        split.handle(EventKind::AllNotesOff, &mut out);
        assert_eq!(out.port(MATCH_PORT), &[EventKind::AllNotesOff]);
        assert_eq!(out.port(OTHER_PORT), &[EventKind::AllNotesOff]);
        assert!(split.set_parameter(PARAM_CHANNEL, 9.0, &mut out));
        assert!(out.is_empty(), "nothing is held after AllNotesOff");
    }

    #[test]
    fn releasing_more_notes_than_one_call_carries_falls_back_to_all_notes_off() {
        let mut split = MidiChannelSplit::new(0);
        let mut out = SplitEvents::new();
        for note in 0..40 {
            split.handle(on(0, note), &mut out);
        }
        assert!(split.set_parameter(PARAM_CHANNEL, 1.0, &mut out));
        assert_eq!(out.port(MATCH_PORT), &[EventKind::AllNotesOff]);
        assert_eq!(split.held_notes(MATCH_PORT), 0);
        split.handle(off(0, 10), &mut out);
        assert!(out.is_empty());
    }
}
