//! Fixed eight-slot note ownership shared by MIDI event transforms.
//!
//! Preserves signed 32-bit `note_id` and `f32` velocity for `NoteOnId`/`NoteOffId`
//! (allowing overlapping same-pitch notes with distinct occurrence IDs) and
//! forwards `EventKind::Panic` cleanly after clearing held ownership.

use crate::events::EventKind;

pub const VOICES: usize = 8;
pub const MAX_OUTPUT_EVENTS: usize = VOICES * 2;
/// The standard expression dimensions (volume through pressure). Extension
/// IDs still route in real time and are not retained across a remap.
pub const EXPRESSION_DIMENSIONS: usize = crate::events::note_expression::PRESSURE as usize + 1;

#[derive(Clone, Copy, Default)]
struct HeldNote {
    active: bool,
    channel: u8,
    input: u8,
    output: Option<u8>,
    velocity: u8,
    note_id: Option<i32>,
    velocity_f32: f32,
    expression: [Option<f64>; EXPRESSION_DIMENSIONS],
    stamp: u64,
}

impl HeldNote {
    #[inline]
    fn emit_off(&self, output_note: u8) -> EventKind {
        match self.note_id {
            Some(note_id) => EventKind::NoteOffId {
                channel: self.channel,
                note: output_note,
                note_id,
            },
            None => EventKind::NoteOff {
                channel: self.channel,
                note: output_note,
            },
        }
    }

    #[inline]
    fn emit_on(&self, output_note: u8, mapped_vel_u8: u8, velocity_changed: bool) -> EventKind {
        match self.note_id {
            Some(note_id) => {
                let velocity = if velocity_changed {
                    f32::from(mapped_vel_u8) / 127.0
                } else {
                    self.velocity_f32
                };
                EventKind::NoteOnId {
                    channel: self.channel,
                    note: output_note,
                    note_id,
                    velocity,
                }
            }
            None => EventKind::NoteOn {
                channel: self.channel,
                note: output_note,
                velocity: mapped_vel_u8,
            },
        }
    }
}

#[derive(Default)]
pub struct MidiNoteRouter {
    held: [HeldNote; VOICES],
    stamp: u64,
}

impl MidiNoteRouter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.held.fill(HeldNote::default());
        self.stamp = 0;
    }

    pub fn transfer_processing_state_from(&mut self, previous: &Self) {
        self.held = previous.held;
        self.stamp = previous.stamp;
    }

    /// After remapping held notes, restore the last scoped gestures for one
    /// new output attack. No new expression is invented for a fresh note.
    /// Restoring separately keeps the off/on buffer bound unchanged.
    pub fn restore_expression(
        &self,
        attack: EventKind,
        out: &mut [EventKind; EXPRESSION_DIMENSIONS],
    ) -> usize {
        let EventKind::NoteOnId {
            channel,
            note,
            note_id,
            ..
        } = attack
        else {
            return 0;
        };
        let Some(owner) = self.held.iter().find(|entry| {
            entry.active
                && entry.channel == channel
                && entry.note_id == Some(note_id)
                && entry.output == Some(note)
        }) else {
            return 0;
        };
        let mut count = 0;
        for (index, &saved) in owner.expression.iter().enumerate() {
            if let Some(value) = saved {
                out[count] = EventKind::NoteExpressionId {
                    channel,
                    note,
                    note_id,
                    expression_id: index as u32,
                    value,
                };
                count += 1;
            }
        }
        count
    }

    /// Re-evaluate held inputs after a parameter change. All offs precede ons.
    /// Follow each new typed attack with [`Self::restore_expression`] when
    /// the consumer reinitializes its expression state on note-on.
    pub fn remap(
        &mut self,
        map: impl Fn(u8) -> Option<u8>,
        out: &mut [EventKind; MAX_OUTPUT_EVENTS],
    ) -> usize {
        self.remap_mapped(|note, velocity| map(note).map(|note| (note, velocity)), out)
    }

    pub fn remap_mapped(
        &mut self,
        map: impl Fn(u8, u8) -> Option<(u8, u8)>,
        out: &mut [EventKind; MAX_OUTPUT_EVENTS],
    ) -> usize {
        let mut count = 0;
        for note in self.held.iter().filter(|note| note.active) {
            if let Some(output) = note.output {
                out[count] = note.emit_off(output);
                count += 1;
            }
        }
        for slot in &mut self.held {
            if slot.active {
                let mapped = map(slot.input, slot.velocity).filter(|(_, velocity)| *velocity > 0);
                slot.output = mapped.map(|(note, _)| note);
                if let Some((output, velocity)) = mapped {
                    out[count] = slot.emit_on(output, velocity, velocity != slot.velocity);
                    count += 1;
                }
            }
        }
        count
    }

    pub fn handle(
        &mut self,
        event: EventKind,
        map: impl Fn(u8) -> Option<u8>,
        out: &mut [EventKind; MAX_OUTPUT_EVENTS],
    ) -> usize {
        self.handle_mapped(
            event,
            |note, velocity| map(note).map(|note| (note, velocity)),
            out,
        )
    }

    pub fn handle_mapped(
        &mut self,
        event: EventKind,
        map: impl Fn(u8, u8) -> Option<(u8, u8)>,
        out: &mut [EventKind; MAX_OUTPUT_EVENTS],
    ) -> usize {
        if !event.is_valid() {
            return 0;
        }
        match event {
            EventKind::NoteOn {
                channel,
                note,
                velocity: 0,
            } => self.handle_mapped(EventKind::NoteOff { channel, note }, map, out),
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } => self.handle_note_on(channel, note, velocity, None, 0.0, map, out),
            EventKind::NoteOnId {
                channel,
                note,
                note_id,
                velocity,
            } => {
                // A typed attack at velocity zero stays an attack. Keep a
                // nonzero 7-bit surrogate for the legacy map callback only.
                let vel_u8 = ((velocity * 127.0).round() as u8).max(1);
                self.handle_note_on(channel, note, vel_u8, Some(note_id), velocity, map, out)
            }
            EventKind::NoteOff { channel, note } => {
                let Some(index) = self.held.iter().position(|entry| {
                    entry.active
                        && entry.note_id.is_none()
                        && entry.channel == channel
                        && entry.input == note
                }) else {
                    return 0;
                };
                let entry = self.held[index];
                self.held[index].active = false;
                if let Some(output) = entry.output {
                    out[0] = entry.emit_off(output);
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
                // Resolve both address constraints against the original note.
                // ID -1 is a CLAP wildcard, not a shared ID for all keys.
                let mut count = 0;
                for entry in &mut self.held {
                    if entry.active
                        && (channel == 255 || entry.channel == channel)
                        && (note == 255 || entry.input == note)
                        && (note_id == -1 || entry.note_id == Some(note_id))
                    {
                        entry.active = false;
                        if let Some(output) = entry.output {
                            out[count] = entry.emit_off(output);
                            count += 1;
                        }
                    }
                }
                count
            }
            EventKind::NoteExpressionId {
                channel,
                note,
                note_id,
                expression_id,
                value,
            } => {
                let mut count = 0;
                for entry in &mut self.held {
                    if entry.active
                        && entry.note_id == Some(note_id)
                        && (channel == 255 || entry.channel == channel)
                        && (note == 255 || entry.input == note)
                    {
                        if let Some(saved) = entry.expression.get_mut(expression_id as usize) {
                            *saved = Some(value);
                        }
                        let Some(output) = entry.output else {
                            continue;
                        };
                        out[count] = EventKind::NoteExpressionId {
                            channel: entry.channel,
                            note: output,
                            note_id,
                            expression_id,
                            value,
                        };
                        count += 1;
                    }
                }
                count
            }
            EventKind::AllNotesOff => {
                let mut count = 0;
                for note in &mut self.held {
                    if note.active {
                        if let Some(output) = note.output {
                            out[count] = note.emit_off(output);
                            count += 1;
                        }
                        note.active = false;
                    }
                }
                count
            }
            EventKind::Panic => {
                self.reset();
                out[0] = EventKind::Panic;
                1
            }
            other => {
                out[0] = other;
                1
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_note_on(
        &mut self,
        channel: u8,
        note: u8,
        velocity: u8,
        note_id: Option<i32>,
        velocity_f32: f32,
        map: impl Fn(u8, u8) -> Option<(u8, u8)>,
        out: &mut [EventKind; MAX_OUTPUT_EVENTS],
    ) -> usize {
        let existing = match note_id {
            Some(id) => self.held.iter().position(|entry| {
                entry.active
                    && entry.channel == channel
                    && entry.note_id == Some(id)
                    && (id != -1 || entry.input == note)
            }),
            None => self.held.iter().position(|entry| {
                entry.active
                    && entry.note_id.is_none()
                    && entry.channel == channel
                    && entry.input == note
            }),
        };
        let free = self.held.iter().position(|entry| !entry.active);
        let index = existing.or(free).unwrap_or_else(|| {
            self.held
                .iter()
                .enumerate()
                .min_by_key(|(_, entry)| entry.stamp)
                .map(|(idx, _)| idx)
                .unwrap_or(0)
        });
        let mut count = 0;
        if (existing.is_some() && note_id.is_some() || existing.is_none() && free.is_none())
            && let Some(output) = self.held[index].output
        {
            out[count] = self.held[index].emit_off(output);
            count += 1;
        }
        self.stamp = self.stamp.wrapping_add(1);
        let mapped = map(note, velocity).filter(|(_, v)| *v > 0);
        let output = mapped.map(|(n, _)| n);
        let entry = HeldNote {
            active: true,
            channel,
            input: note,
            output,
            velocity,
            note_id,
            velocity_f32,
            expression: [None; EXPRESSION_DIMENSIONS],
            stamp: self.stamp,
        };
        self.held[index] = entry;
        if let Some((out_note, out_vel)) = mapped {
            out[count] = entry.emit_on(out_note, out_vel, out_vel != velocity);
            count += 1;
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_signed_note_ids_f32_velocity_overlapping_pitch_and_panic() {
        let mut router = MidiNoteRouter::new();
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];

        // Reject out-of-range velocity on typed ingress.
        assert_eq!(
            router.handle(
                EventKind::NoteOnId {
                    channel: 0,
                    note: 60,
                    note_id: 101,
                    velocity: 1.5,
                },
                |n| Some(n + 5),
                &mut out,
            ),
            0
        );

        // Two overlapping same-pitch notes with distinct signed IDs survive transpose losslessly.
        assert_eq!(
            router.handle(
                EventKind::NoteOnId {
                    channel: 0,
                    note: 60,
                    note_id: -101,
                    velocity: 0.75,
                },
                |n| Some(n + 7),
                &mut out,
            ),
            1
        );
        assert_eq!(
            out[0],
            EventKind::NoteOnId {
                channel: 0,
                note: 67,
                note_id: -101,
                velocity: 0.75,
            }
        );

        assert_eq!(
            router.handle(
                EventKind::NoteOnId {
                    channel: 0,
                    note: 60,
                    note_id: 202,
                    velocity: 0.375,
                },
                |n| Some(n + 7),
                &mut out,
            ),
            1
        );
        assert_eq!(
            out[0],
            EventKind::NoteOnId {
                channel: 0,
                note: 67,
                note_id: 202,
                velocity: 0.375,
            }
        );

        // Release only the first ID; the second stays active and releases cleanly later.
        assert_eq!(
            router.handle(
                EventKind::NoteOffId {
                    channel: 0,
                    note: 60,
                    note_id: -101,
                },
                |n| Some(n + 7),
                &mut out,
            ),
            1
        );
        assert_eq!(
            out[0],
            EventKind::NoteOffId {
                channel: 0,
                note: 67,
                note_id: -101,
            }
        );

        // Panic clears held state and forwards Panic intact (never downgraded to AllNotesOff).
        assert_eq!(
            router.handle(EventKind::Panic, |n| Some(n + 7), &mut out),
            1
        );
        assert_eq!(out[0], EventKind::Panic);
        // After panic, releasing 202 emits nothing.
        assert_eq!(
            router.handle(
                EventKind::NoteOffId {
                    channel: 0,
                    note: 60,
                    note_id: 202,
                },
                |n| Some(n + 7),
                &mut out,
            ),
            0
        );
    }
}
