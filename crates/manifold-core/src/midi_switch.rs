//! Selects one of two MIDI inputs (`in-1` or `in-2`) and cleanly releases any
//! held notes from the outgoing input when switching, so switching mid-chord
//! never leaves stuck notes downstream. Zero heap allocations in the event path.

use crate::events::EventKind;
use crate::midi_note_router::MAX_OUTPUT_EVENTS;

const CHANNELS: usize = 16;
const NOTES: usize = 128;

pub struct MidiSwitch {
    select: u32,
    active: [[bool; NOTES]; CHANNELS],
}

impl Default for MidiSwitch {
    fn default() -> Self {
        Self::new(0)
    }
}

impl MidiSwitch {
    pub fn new(select: u32) -> Self {
        Self {
            select: select.min(1),
            active: [[false; NOTES]; CHANNELS],
        }
    }

    pub fn select(&self) -> u32 {
        self.select
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        (id == 0).then_some(self.select as f32)
    }

    pub fn reset(&mut self) {
        self.active = [[false; NOTES]; CHANNELS];
    }

    /// Change the active input (`0.0` = `in-1`, `1.0` = `in-2`), emitting `NoteOff`
    /// events for any currently held downstream notes so nothing hangs.
    pub fn set_parameter(
        &mut self,
        id: u32,
        value: f32,
        out: &mut [EventKind; MAX_OUTPUT_EVENTS],
    ) -> Option<usize> {
        if id != 0 || !(value == 0.0 || value == 1.0) {
            return None;
        }
        let next = value as u32;
        if next == self.select {
            return Some(0);
        }
        self.select = next;
        Some(self.release_active_notes(out))
    }

    /// Route an incoming MIDI event arriving on `input_port` (`0` = `in-1`, `1` = `in-2`).
    pub fn handle(
        &mut self,
        input_port: usize,
        event: EventKind,
        out: &mut [EventKind; MAX_OUTPUT_EVENTS],
    ) -> usize {
        if input_port != self.select as usize {
            return 0;
        }
        match event {
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } if velocity > 0 => {
                if let Some(slot) = self.slot_mut(channel, note) {
                    *slot = true;
                }
                out[0] = event;
                1
            }
            EventKind::NoteOnId { channel, note, .. } => {
                if let Some(slot) = self.slot_mut(channel, note) {
                    *slot = true;
                }
                out[0] = event;
                1
            }
            EventKind::NoteOn { channel, note, .. } | EventKind::NoteOff { channel, note } => {
                if let Some(slot) = self.slot_mut(channel, note) {
                    *slot = false;
                }
                out[0] = event;
                1
            }
            EventKind::NoteOffId { channel, note, .. } => {
                if channel == 255 || note == 255 {
                    for (ch, notes) in self.active.iter_mut().enumerate() {
                        if channel != 255 && ch != usize::from(channel) {
                            continue;
                        }
                        for (n, held) in notes.iter_mut().enumerate() {
                            if note != 255 && n != usize::from(note) {
                                continue;
                            }
                            *held = false;
                        }
                    }
                } else if let Some(slot) = self.slot_mut(channel, note) {
                    *slot = false;
                }
                out[0] = event;
                1
            }
            EventKind::AllNotesOff | EventKind::Panic => {
                self.reset();
                out[0] = event;
                1
            }
            other => {
                out[0] = other;
                1
            }
        }
    }

    fn slot_mut(&mut self, channel: u8, note: u8) -> Option<&mut bool> {
        self.active
            .get_mut(usize::from(channel))
            .and_then(|notes| notes.get_mut(usize::from(note)))
    }

    fn release_active_notes(&mut self, out: &mut [EventKind; MAX_OUTPUT_EVENTS]) -> usize {
        let mut count = 0usize;
        for (channel, notes) in self.active.iter_mut().enumerate() {
            for (note, held) in notes.iter_mut().enumerate() {
                if *held {
                    *held = false;
                    if count < MAX_OUTPUT_EVENTS {
                        out[count] = EventKind::NoteOff {
                            channel: channel as u8,
                            note: note as u8,
                        };
                        count += 1;
                    } else {
                        self.reset();
                        out[0] = EventKind::AllNotesOff;
                        return 1;
                    }
                }
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwards_selected_input_and_blocks_other_input() {
        let mut sw = MidiSwitch::new(0);
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        let c4 = EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        };
        let e4 = EventKind::NoteOn {
            channel: 0,
            note: 64,
            velocity: 90,
        };
        assert_eq!(sw.handle(0, c4, &mut out), 1);
        assert_eq!(out[0], c4);
        assert_eq!(sw.handle(1, e4, &mut out), 0);
    }

    #[test]
    fn switching_releases_held_notes_cleanly_without_hanging() {
        let mut sw = MidiSwitch::new(0);
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        assert_eq!(
            sw.handle(
                0,
                EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 100
                },
                &mut out
            ),
            1
        );
        assert_eq!(
            sw.handle(
                0,
                EventKind::NoteOn {
                    channel: 0,
                    note: 67,
                    velocity: 100
                },
                &mut out
            ),
            1
        );

        let flushed = sw.set_parameter(0, 1.0, &mut out).unwrap();
        assert_eq!(flushed, 2);
        assert_eq!(
            out[0],
            EventKind::NoteOff {
                channel: 0,
                note: 60
            }
        );
        assert_eq!(
            out[1],
            EventKind::NoteOff {
                channel: 0,
                note: 67
            }
        );
        assert_eq!(sw.target_parameter(0), Some(1.0));

        // Now input 1 forwards and input 0 is blocked
        let g4 = EventKind::NoteOn {
            channel: 0,
            note: 67,
            velocity: 110,
        };
        assert_eq!(sw.handle(0, g4, &mut out), 0);
        assert_eq!(sw.handle(1, g4, &mut out), 1);
        assert_eq!(out[0], g4);
        assert!(sw.set_parameter(0, 2.0, &mut out).is_none());
    }
}
