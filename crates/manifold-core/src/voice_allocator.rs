//! Polyphonic note ownership as a graph primitive: MIDI in, one gate / note /
//! pitch / velocity control lane per voice out. The steal rule is the
//! original Main VoiceManager's: a free slot, else the quietest releasing
//! slot, else the oldest. Envelope levels fed back on the `level` inputs let
//! the allocator see releases; an unplugged level treats note-off as free.

use crate::events::EventKind;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VoiceLane {
    pub active: bool,
    pub gate: bool,
    pub channel: u8,
    pub note: u8,
    pub velocity: f32,
    /// Per-note tuning offset in semitones from CLAP/VST3/MPE NoteExpression.
    pub note_tuning_semitones: f64,
    /// Per-note pressure (`0..=1`) from PolyPressure or NoteExpression.
    pub note_pressure: f32,
    /// Latest fed-back envelope level, or `None` when the port is unplugged.
    pub level: Option<f32>,
    pub stamp: u64,
}

impl VoiceLane {
    fn releasing(&self) -> bool {
        self.active && !self.gate
    }
}

pub struct VoiceAllocator {
    lanes: Vec<VoiceLane>,
    bend_ratio: [f64; 16],
    bend_range: f32,
    stamp: u64,
}

impl VoiceAllocator {
    pub fn new(voices: usize) -> Self {
        Self {
            lanes: vec![VoiceLane::default(); voices.max(1)],
            bend_ratio: [1.0; 16],
            bend_range: 2.0,
            stamp: 0,
        }
    }

    pub fn voices(&self) -> usize {
        self.lanes.len()
    }

    pub fn lane(&self, index: usize) -> Option<&VoiceLane> {
        self.lanes.get(index)
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.bend_range),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.bend_range = value.clamp(0.0, 48.0),
            _ => return false,
        }
        true
    }

    pub fn reset(&mut self) {
        self.lanes.fill(VoiceLane::default());
        self.bend_ratio = [1.0; 16];
        self.stamp = 0;
    }

    /// Report a voice's envelope level from its `level` input, or `None` when
    /// nothing is plugged in. A released voice whose level has died is free.
    pub fn report_level(&mut self, index: usize, level: Option<f32>) {
        let Some(lane) = self.lanes.get_mut(index) else {
            return;
        };
        lane.level = level
            .filter(|level| level.is_finite())
            .map(|level| level.clamp(0.0, 1.0));
        if lane.releasing() && lane.level.is_some_and(|level| level <= 1e-4) {
            lane.active = false;
        }
    }

    fn choose(&self) -> usize {
        if let Some(index) = self.lanes.iter().position(|lane| !lane.active) {
            return index;
        }
        let mut best = None;
        let mut best_level = f32::INFINITY;
        for (index, lane) in self.lanes.iter().enumerate() {
            if lane.releasing() {
                let level = lane.level.unwrap_or(0.0);
                if level < best_level {
                    best = Some(index);
                    best_level = level;
                }
            }
        }
        if let Some(index) = best {
            return index;
        }
        self.lanes
            .iter()
            .enumerate()
            .min_by_key(|(_, lane)| lane.stamp)
            .map_or(0, |(index, _)| index)
    }

    pub fn event(&mut self, event: EventKind) {
        match event {
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } if velocity > 0 => {
                let index = self.choose();
                self.stamp = self.stamp.wrapping_add(1);
                let level = self.lanes[index].level;
                self.lanes[index] = VoiceLane {
                    active: true,
                    gate: true,
                    channel: channel & 15,
                    note,
                    velocity: f32::from(velocity) / 127.0,
                    note_tuning_semitones: 0.0,
                    note_pressure: 0.0,
                    level,
                    stamp: self.stamp,
                };
            }
            EventKind::NoteOn { channel, note, .. } | EventKind::NoteOff { channel, note } => {
                for lane in &mut self.lanes {
                    if lane.active && lane.gate && lane.note == note && lane.channel == channel & 15
                    {
                        lane.gate = false;
                        if lane.level.is_none() {
                            lane.active = false;
                        }
                    }
                }
            }
            EventKind::PitchBend { channel, value } => {
                // 14-bit bend, 8192 at rest.
                let bend = (f64::from(value.min(16383)) - 8192.0) / 8192.0;
                let semitones = bend * f64::from(self.bend_range);
                self.bend_ratio[usize::from(channel & 15)] = 2f64.powf(semitones / 12.0);
            }
            EventKind::AllNotesOff => {
                for lane in &mut self.lanes {
                    lane.gate = false;
                    if lane.level.is_none() {
                        lane.active = false;
                    }
                }
            }
            EventKind::PolyPressure {
                channel,
                note,
                pressure,
            } => {
                let p = f32::from(pressure.min(127)) / 127.0;
                for lane in &mut self.lanes {
                    if lane.active && lane.channel == (channel & 15) && lane.note == note {
                        lane.note_pressure = p;
                    }
                }
            }
            EventKind::NoteExpression {
                channel,
                note,
                expression_id,
                value,
            } => {
                if !value.is_finite() {
                    return;
                }
                for lane in &mut self.lanes {
                    if !lane.active {
                        continue;
                    }
                    if (channel != 255 && lane.channel != (channel & 15))
                        || (note != 255 && lane.note != note)
                    {
                        continue;
                    }
                    match expression_id {
                        manifold_node::events::note_expression::TUNING => {
                            lane.note_tuning_semitones = value.clamp(-120.0, 120.0);
                        }
                        manifold_node::events::note_expression::PRESSURE => {
                            lane.note_pressure = (value as f32).clamp(0.0, 1.0);
                        }
                        _ => {}
                    }
                }
            }
            EventKind::ControlChange { .. }
            | EventKind::ChannelPressure { .. }
            | EventKind::Control { .. } => {}
        }
    }

    /// Current control values of one lane: gate, MIDI note, pitch in Hz with
    /// the channel's bend applied, and velocity 0–1. A free lane holds its
    /// last note so a releasing envelope keeps its pitch.
    pub fn outputs(&self, index: usize) -> [f32; 4] {
        let lane = self.lanes[index];
        let pitch = 440.0
            * 2f64.powf((f64::from(lane.note) + lane.note_tuning_semitones - 69.0) / 12.0)
            * self.bend_ratio[usize::from(lane.channel)];
        [
            if lane.gate { 1.0 } else { 0.0 },
            f32::from(lane.note),
            pitch as f32,
            lane.velocity,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(note: u8, velocity: u8) -> EventKind {
        EventKind::NoteOn {
            channel: 0,
            note,
            velocity,
        }
    }
    fn off(note: u8) -> EventKind {
        EventKind::NoteOff { channel: 0, note }
    }

    #[test]
    fn notes_take_free_lanes_then_the_quietest_release_then_the_oldest() {
        let mut allocator = VoiceAllocator::new(2);
        allocator.event(on(60, 100));
        allocator.event(on(64, 50));
        assert_eq!(allocator.outputs(0)[1], 60.0);
        assert_eq!(allocator.outputs(1)[1], 64.0);
        assert!((allocator.outputs(1)[3] - 50.0 / 127.0).abs() < 1e-6);
        // Both lanes report envelope levels; release the first and let it decay.
        allocator.report_level(0, Some(0.9));
        allocator.report_level(1, Some(0.9));
        allocator.event(off(60));
        assert_eq!(allocator.outputs(0)[0], 0.0, "gate drops on note-off");
        allocator.report_level(0, Some(0.3));
        // A third note steals the releasing lane, not the held one.
        allocator.event(on(67, 80));
        assert_eq!(allocator.outputs(0)[1], 67.0);
        assert_eq!(allocator.outputs(1)[1], 64.0);
        // With every lane held, the oldest goes.
        allocator.event(on(72, 80));
        assert_eq!(allocator.outputs(1)[1], 72.0);
    }

    #[test]
    fn unplugged_level_frees_on_note_off_and_bend_moves_pitch() {
        let mut allocator = VoiceAllocator::new(1);
        allocator.event(on(69, 127));
        assert!((allocator.outputs(0)[2] - 440.0).abs() < 1e-3);
        allocator.event(EventKind::PitchBend {
            channel: 0,
            value: 16383,
        });
        assert!((allocator.outputs(0)[2] - 440.0 * 2f32.powf(2.0 / 12.0)).abs() < 1e-2);
        allocator.event(off(69));
        assert!(!allocator.lane(0).unwrap().active);
        assert_eq!(
            allocator.outputs(0)[1],
            69.0,
            "pitch holds for the release tail"
        );
        allocator.event(on(60, 1));
        assert_eq!(allocator.outputs(0)[1], 60.0);
    }

    #[test]
    fn a_released_lane_with_a_dead_level_is_free_again() {
        let mut allocator = VoiceAllocator::new(1);
        allocator.report_level(0, Some(0.0));
        allocator.event(on(60, 90));
        allocator.report_level(0, Some(0.5));
        allocator.event(off(60));
        assert!(allocator.lane(0).unwrap().active, "still releasing");
        allocator.report_level(0, Some(0.0));
        assert!(!allocator.lane(0).unwrap().active);
    }
}
