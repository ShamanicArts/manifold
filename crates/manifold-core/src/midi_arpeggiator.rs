//! Fixed-capacity, sample-clocked MIDI arpeggiator based on the Main rack behavior.

use crate::events::EventKind;
use crate::midi_note_router::{MAX_OUTPUT_EVENTS, VOICES};

const MAX_SEQUENCE: usize = VOICES * 4;

/// Musical beat divisions for tempo-synced arpeggiation:
/// 0: 1/1, 1: 1/2, 2: 1/4, 3: 1/8, 4: 1/16, 5: 1/32, 6: 1/8d, 7: 1/8t, 8: 1/16t.
const ARP_DIVISION_BEATS: [f64; 9] = [4.0, 2.0, 1.0, 0.5, 0.25, 0.125, 0.75, 1.0 / 3.0, 1.0 / 6.0];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Note {
    active: bool,
    channel: u8,
    pitch: u8,
    velocity: u8,
    stamp: u64,
}

#[derive(Clone, Copy, Debug, Default)]
struct Lane {
    active: bool,
    channel: u8,
    pitch: u8,
    close_at: u64,
}

/// Read-only, GUI-independent timing snapshot derived strictly from existing
/// [`MidiArpeggiator`] state with zero additional counters or behavior changes.
///
/// # Units & Availability
/// - All `*_frame` and `*_frames` fields are in audio sample frames at the node's
///   `sample_rate_hz`.
/// - `next_step_index` is `None` when `active_sequence_len == 0` or in Random mode
///   (`mode == 3`, where selection occurs at fire time via xorshift).
/// - `direction` is `Some(1)` (Up), `Some(-1)` (Down), `Some(self.direction)` (UpDown),
///   or `None` when idle or in Random mode.
/// - `step_phase` (`[0.0, 1.0]` within the interval leading to `next_step_frame`) is
///   derived from `next_step` and the previous-parity step period; it is explicitly
///   `None` when idle, during the initial 30 ms `capture_pending` window, or if
///   `now_frame` falls outside `[next_step - prev_period, next_step]` (for example
///   immediately after an abrupt tempo increase).
/// - Exact `last_fired_step_frame` and host `ppq_position` phase are not tracked by
///   `MidiArpeggiator` and are intentionally omitted rather than guessed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArpTimingSnapshot {
    pub sample_rate_hz: f64,
    pub active_sequence_len: usize,
    pub next_step_index: Option<usize>,
    pub direction: Option<i8>,
    pub capture_pending: bool,
    pub hold: bool,
    pub sync: bool,
    pub active_lane_count: usize,
    pub next_step_frame: Option<u64>,
    pub next_gate_close_frame: Option<u64>,
    pub next_deadline_frame: Option<u64>,
    pub upcoming_step_period_frames: f64,
    pub frames_until_next_step: Option<u64>,
    pub step_phase: Option<f32>,
}

pub struct MidiArpeggiator {
    sample_rate: f64,
    rate: f32,
    mode: u8,
    octaves: u8,
    gate: f32,
    hold: bool,
    sync: bool,
    division: usize,
    tempo: f64,
    swing: f32,
    swing_odd: bool,
    pressed: [Note; VOICES],
    latched: [Note; VOICES],
    sequence: [Note; MAX_SEQUENCE],
    sequence_len: usize,
    lanes: [Lane; VOICES],
    next_lane: usize,
    step_index: usize,
    direction: i8,
    next_step: Option<f64>,
    capture_pending: bool,
    stamp: u64,
    random_state: u64,
}

impl MidiArpeggiator {
    pub fn new(sample_rate: f32, rate: f32, mode: f32) -> Self {
        Self {
            sample_rate: f64::from(sample_rate),
            rate: rate.clamp(0.25, 20.0),
            mode: discrete(mode, 0.0, 3.0),
            octaves: 1,
            gate: 0.6,
            hold: false,
            sync: false,
            division: 4, // 1/16
            tempo: 120.0,
            swing: 0.0,
            swing_odd: false,
            pressed: [Note::default(); VOICES],
            latched: [Note::default(); VOICES],
            sequence: [Note::default(); MAX_SEQUENCE],
            sequence_len: 0,
            lanes: [Lane::default(); VOICES],
            next_lane: 0,
            step_index: 0,
            direction: 1,
            next_step: None,
            capture_pending: false,
            stamp: 0,
            random_state: 0x9e37_79b9_7f4a_7c15,
        }
    }

    /// Clear held notes and scheduled gates, preserving rate and mode controls.
    pub fn reset(&mut self) {
        self.pressed.fill(Note::default());
        self.latched.fill(Note::default());
        self.sequence.fill(Note::default());
        self.sequence_len = 0;
        self.lanes.fill(Lane::default());
        self.next_lane = 0;
        self.step_index = 0;
        self.direction = 1;
        self.swing_odd = false;
        self.next_step = None;
        self.capture_pending = false;
        self.stamp = 0;
        self.random_state = 0x9e37_79b9_7f4a_7c15;
    }

    pub fn apply_host_transport(&mut self, transport: manifold_node::TransportState) {
        if self.sync
            && transport.valid
            && transport.tempo_bpm.is_finite()
            && transport.tempo_bpm > 0.0
        {
            self.tempo = transport.tempo_bpm.clamp(20.0, 300.0);
        }
    }

    #[inline]
    fn base_step_frames(&self) -> f64 {
        if self.sync {
            let beats = ARP_DIVISION_BEATS[self.division.min(ARP_DIVISION_BEATS.len() - 1)];
            let seconds = beats * 60.0 / self.tempo.clamp(20.0, 300.0);
            (seconds * self.sample_rate).max(1.0)
        } else {
            (self.sample_rate / f64::from(self.rate)).max(1.0)
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.rate),
            1 => Some(self.mode as f32),
            2 => Some(self.octaves as f32),
            3 => Some(self.gate),
            4 => Some(f32::from(self.hold)),
            5 => Some(f32::from(self.sync)),
            6 => Some(self.division as f32),
            7 => Some(self.tempo as f32),
            8 => Some(self.swing),
            _ => None,
        }
    }

    pub fn set_parameter(
        &mut self,
        id: u32,
        value: f32,
        now: u64,
        out: &mut [EventKind; MAX_OUTPUT_EVENTS],
    ) -> Option<usize> {
        if !value.is_finite() {
            return None;
        }
        match id {
            0 => self.rate = value.clamp(0.25, 20.0),
            1 => self.mode = discrete(value, 0.0, 3.0),
            2 => self.octaves = discrete(value, 1.0, 4.0),
            3 => self.gate = value.clamp(0.05, 1.0),
            4 => {
                let hold = value.clamp(0.0, 1.0) > 0.5;
                if hold && !self.hold {
                    self.latched = self.pressed;
                }
                self.hold = hold;
                if !self.hold {
                    self.latched.fill(Note::default());
                }
            }
            5 => self.sync = value.clamp(0.0, 1.0) >= 0.5,
            6 => self.division = discrete(value, 0.0, 8.0) as usize,
            7 => self.tempo = f64::from(value.clamp(20.0, 300.0)),
            8 => self.swing = value.clamp(0.0, 0.75),
            _ => return None,
        }
        Some(self.refresh_sequence(now, out))
    }

    pub fn handle(
        &mut self,
        event: EventKind,
        now: u64,
        out: &mut [EventKind; MAX_OUTPUT_EVENTS],
    ) -> usize {
        if matches!(event, EventKind::Panic) {
            self.pressed.fill(Note::default());
            self.latched.fill(Note::default());
            let mut count = self.refresh_sequence(now, out);
            if count < out.len() {
                out[count] = EventKind::Panic;
                count += 1;
            }
            return count;
        }
        match event.into_legacy_midi() {
            EventKind::NoteOn {
                channel,
                note,
                velocity: 0,
            }
            | EventKind::NoteOff { channel, note } => {
                if let Some(slot) = self
                    .pressed
                    .iter_mut()
                    .find(|slot| slot.active && slot.channel == channel && slot.pitch == note)
                {
                    slot.active = false;
                }
                self.refresh_sequence(now, out)
            }
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } => {
                self.stamp = self.stamp.wrapping_add(1);
                let entry = Note {
                    active: true,
                    channel,
                    pitch: note,
                    velocity,
                    stamp: self.stamp,
                };
                insert_note(&mut self.pressed, entry);
                if self.hold {
                    insert_note(&mut self.latched, entry);
                }
                self.refresh_sequence(now, out)
            }
            EventKind::AllNotesOff => {
                self.pressed.fill(Note::default());
                self.latched.fill(Note::default());
                self.refresh_sequence(now, out)
            }
            EventKind::PitchBend { .. }
            | EventKind::ControlChange { .. }
            | EventKind::ChannelPressure { .. }
            | EventKind::PolyPressure { .. }
            | EventKind::NoteExpression { .. }
            | EventKind::Control { .. } => {
                out[0] = event;
                1
            }
            _ => 0,
        }
    }

    pub fn next_deadline(&self) -> Option<u64> {
        let step = self.next_step.map(|time| time.ceil() as u64);
        self.lanes
            .iter()
            .filter(|lane| lane.active)
            .map(|lane| lane.close_at)
            .chain(step)
            .min()
    }

    /// Read-only timing & active-state snapshot at `now_frame`, computed solely from
    /// existing fields with zero allocations, zero mutation, and zero behavior changes.
    pub fn timing_snapshot(&self, now_frame: u64) -> ArpTimingSnapshot {
        let next_step_frame = self.next_step.map(|time| time.ceil() as u64);
        let next_gate_close_frame = self
            .lanes
            .iter()
            .filter(|lane| lane.active)
            .map(|lane| lane.close_at)
            .min();
        let next_deadline_frame = match (next_step_frame, next_gate_close_frame) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let active_lane_count = self.lanes.iter().filter(|lane| lane.active).count();

        let (next_step_index, direction) = if self.sequence_len == 0 {
            (None, None)
        } else {
            match self.mode {
                1 => (Some(self.sequence_len - 1 - self.step_index), Some(-1)),
                2 => (Some(self.step_index), Some(self.direction)),
                3 => (None, None),
                _ => (Some(self.step_index), Some(1)),
            }
        };

        let base_period = self.base_step_frames();
        let upcoming_swing_scale = if self.swing_odd {
            1.0 - f64::from(self.swing) * 0.5
        } else {
            1.0 + f64::from(self.swing) * 0.5
        };
        let upcoming_step_period_frames = (base_period * upcoming_swing_scale).max(1.0);
        let frames_until_next_step = next_step_frame.map(|target| target.saturating_sub(now_frame));

        let step_phase = if self.sequence_len == 0 || self.capture_pending {
            None
        } else if let Some(target_f) = self.next_step {
            let prev_swing_scale = if !self.swing_odd {
                1.0 - f64::from(self.swing) * 0.5
            } else {
                1.0 + f64::from(self.swing) * 0.5
            };
            let prev_period = (base_period * prev_swing_scale).max(1.0);
            let now_f = now_frame as f64;
            let remaining = target_f - now_f;
            if remaining >= 0.0 && remaining <= prev_period {
                Some(((prev_period - remaining) / prev_period).clamp(0.0, 1.0) as f32)
            } else {
                None
            }
        } else {
            None
        };

        ArpTimingSnapshot {
            sample_rate_hz: self.sample_rate,
            active_sequence_len: self.sequence_len,
            next_step_index,
            direction,
            capture_pending: self.capture_pending,
            hold: self.hold,
            sync: self.sync,
            active_lane_count,
            next_step_frame,
            next_gate_close_frame,
            next_deadline_frame,
            upcoming_step_period_frames,
            frames_until_next_step,
            step_phase,
        }
    }

    pub fn fire_due(&mut self, now: u64, out: &mut [EventKind; MAX_OUTPUT_EVENTS]) -> usize {
        let mut count = 0;
        for lane in &mut self.lanes {
            if lane.active && lane.close_at <= now {
                out[count] = EventKind::NoteOff {
                    channel: lane.channel,
                    note: lane.pitch,
                };
                lane.active = false;
                count += 1;
            }
        }
        if self.next_step.is_some_and(|time| time.ceil() as u64 <= now) && self.sequence_len > 0 {
            self.capture_pending = false;
            let entry = self.choose_step();
            let lane_index = (0..VOICES)
                .map(|offset| (self.next_lane + offset) % VOICES)
                .find(|&index| !self.lanes[index].active)
                .unwrap_or(self.next_lane);
            let base_period = self.base_step_frames();
            let swing_scale = if self.swing_odd {
                1.0 - f64::from(self.swing) * 0.5
            } else {
                1.0 + f64::from(self.swing) * 0.5
            };
            let period = (base_period * swing_scale).max(1.0);
            self.swing_odd = !self.swing_odd;
            let gate_frames = (period * f64::from(self.gate)).round().max(1.0) as u64;
            let lane = &mut self.lanes[lane_index];
            if lane.active {
                out[count] = EventKind::NoteOff {
                    channel: lane.channel,
                    note: lane.pitch,
                };
                count += 1;
            }
            *lane = Lane {
                active: true,
                channel: entry.channel,
                pitch: entry.pitch,
                close_at: now.saturating_add(gate_frames),
            };
            out[count] = EventKind::NoteOn {
                channel: entry.channel,
                note: entry.pitch,
                velocity: entry.velocity,
            };
            count += 1;
            self.next_lane = (lane_index + 1) % VOICES;
            self.next_step = self.next_step.map(|time| time + period);
        }
        count
    }

    fn choose_step(&mut self) -> Note {
        let len = self.sequence_len;
        let index = match self.mode {
            1 => {
                let index = len - 1 - self.step_index;
                self.step_index = (self.step_index + 1) % len;
                index
            }
            2 => {
                let index = self.step_index;
                if len > 1 {
                    if self.direction > 0 && self.step_index + 1 == len {
                        self.direction = -1;
                    } else if self.direction < 0 && self.step_index == 0 {
                        self.direction = 1;
                    }
                    self.step_index = self
                        .step_index
                        .wrapping_add_signed(isize::from(self.direction));
                }
                index
            }
            3 => {
                self.random_state ^= self.random_state << 13;
                self.random_state ^= self.random_state >> 7;
                self.random_state ^= self.random_state << 17;
                (self.random_state as usize) % len
            }
            _ => {
                let index = self.step_index;
                self.step_index = (self.step_index + 1) % len;
                index
            }
        };
        self.sequence[index]
    }

    fn refresh_sequence(&mut self, now: u64, out: &mut [EventKind; MAX_OUTPUT_EVENTS]) -> usize {
        let source = if self.hold {
            &self.latched
        } else {
            &self.pressed
        };
        let mut base = [Note::default(); VOICES];
        let mut len = 0;
        for &entry in source.iter().filter(|entry| entry.active) {
            if let Some(existing) = base[..len]
                .iter_mut()
                .find(|note| note.pitch == entry.pitch)
            {
                if entry.stamp > existing.stamp {
                    *existing = entry;
                }
            } else {
                base[len] = entry;
                len += 1;
            }
        }
        base[..len].sort_unstable_by_key(|note| (note.pitch, note.stamp));
        let mut expanded = [Note::default(); MAX_SEQUENCE];
        let mut expanded_len = 0;
        for octave in 0..self.octaves {
            for &entry in &base[..len] {
                expanded[expanded_len] = Note {
                    pitch: entry.pitch.saturating_add(octave * 12).min(127),
                    ..entry
                };
                expanded_len += 1;
            }
        }
        if expanded_len == self.sequence_len
            && expanded[..expanded_len] == self.sequence[..self.sequence_len]
        {
            return 0;
        }
        let was_empty = self.sequence_len == 0;
        self.sequence = expanded;
        self.sequence_len = expanded_len;
        self.step_index = 0;
        self.direction = 1;
        if expanded_len == 0 {
            self.next_step = None;
            self.capture_pending = false;
            let mut count = 0;
            for lane in &mut self.lanes {
                if lane.active {
                    out[count] = EventKind::NoteOff {
                        channel: lane.channel,
                        note: lane.pitch,
                    };
                    lane.active = false;
                    count += 1;
                }
            }
            count
        } else {
            if was_empty {
                self.capture_pending = true;
                self.next_step = Some((now + (self.sample_rate * 0.03).ceil() as u64) as f64);
            } else if !self.capture_pending {
                self.next_step = Some(self.next_step.unwrap_or(now as f64).max(now as f64));
            }
            0
        }
    }
}

fn discrete(value: f32, lo: f32, hi: f32) -> u8 {
    value.clamp(lo, hi).floor() as u8
}

fn insert_note(notes: &mut [Note; VOICES], note: Note) {
    let index = notes
        .iter()
        .position(|slot| slot.active && slot.channel == note.channel && slot.pitch == note.pitch)
        .or_else(|| notes.iter().position(|slot| !slot.active))
        .unwrap_or_else(|| {
            notes
                .iter()
                .enumerate()
                .min_by_key(|(_, slot)| slot.stamp)
                .map(|(idx, _)| idx)
                .unwrap_or(0)
        });
    notes[index] = note;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes_for_mode(mode: f32) -> Vec<u8> {
        let mut arp = MidiArpeggiator::new(48_000.0, 8.0, mode);
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        arp.set_parameter(2, 2.0, 0, &mut out);
        arp.handle(
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 90,
            },
            0,
            &mut out,
        );
        arp.handle(
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 100,
            },
            480,
            &mut out,
        );
        [1440, 7440, 13440, 19440, 25440]
            .into_iter()
            .map(|frame| {
                let count = arp.fire_due(frame, &mut out);
                out[..count]
                    .iter()
                    .find_map(|event| match event {
                        EventKind::NoteOn { note, .. } => Some(*note),
                        _ => None,
                    })
                    .unwrap()
            })
            .collect()
    }

    #[test]
    fn captures_chord_then_steps_and_closes_gate_at_sample_deadlines() {
        let mut arp = MidiArpeggiator::new(48_000.0, 8.0, 0.0);
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        assert_eq!(
            arp.handle(
                EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 90
                },
                0,
                &mut out
            ),
            0
        );
        assert_eq!(arp.next_deadline(), Some(1440));
        assert_eq!(
            arp.handle(
                EventKind::NoteOn {
                    channel: 0,
                    note: 64,
                    velocity: 100
                },
                480,
                &mut out
            ),
            0
        );
        assert_eq!(arp.next_deadline(), Some(1440));
        assert_eq!(arp.fire_due(1440, &mut out), 1);
        assert_eq!(
            out[0],
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 90
            }
        );
        assert_eq!(arp.next_deadline(), Some(5040));
        assert_eq!(arp.fire_due(5040, &mut out), 1);
        assert_eq!(
            out[0],
            EventKind::NoteOff {
                channel: 0,
                note: 60
            }
        );
        assert_eq!(arp.next_deadline(), Some(7440));
        assert_eq!(arp.fire_due(7440, &mut out), 1);
        assert_eq!(
            out[0],
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 100
            }
        );
    }

    #[test]
    fn modes_and_octaves_follow_sorted_legacy_sequence() {
        assert_eq!(notes_for_mode(0.0), [60, 64, 72, 76, 60]);
        assert_eq!(notes_for_mode(1.0), [76, 72, 64, 60, 76]);
        assert_eq!(notes_for_mode(2.0), [60, 64, 72, 76, 72]);
        assert_eq!(notes_for_mode(2.9), notes_for_mode(2.0));
    }

    #[test]
    fn hold_latches_released_key_until_switched_off() {
        let mut arp = MidiArpeggiator::new(48_000.0, 8.0, 0.0);
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        assert_eq!(arp.set_parameter(4, 1.0, 0, &mut out), Some(0));
        arp.handle(
            EventKind::NoteOn {
                channel: 2,
                note: 67,
                velocity: 80,
            },
            0,
            &mut out,
        );
        arp.handle(
            EventKind::NoteOff {
                channel: 2,
                note: 67,
            },
            600,
            &mut out,
        );
        assert_eq!(arp.next_deadline(), Some(1440));
        assert_eq!(arp.fire_due(1440, &mut out), 1);
        assert_eq!(
            out[0],
            EventKind::NoteOn {
                channel: 2,
                note: 67,
                velocity: 80
            }
        );
        assert_eq!(arp.set_parameter(4, 0.0, 2000, &mut out), Some(1));
        assert_eq!(
            out[0],
            EventKind::NoteOff {
                channel: 2,
                note: 67
            }
        );
        assert_eq!(arp.next_deadline(), None);
    }

    #[test]
    fn enabling_hold_captures_keys_already_pressed() {
        let mut arp = MidiArpeggiator::new(48_000.0, 8.0, 0.0);
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        arp.handle(
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
            0,
            &mut out,
        );
        assert_eq!(arp.set_parameter(4, 1.0, 100, &mut out), Some(0));
        arp.handle(
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
            200,
            &mut out,
        );
        assert_eq!(arp.next_deadline(), Some(1440));
        assert_eq!(arp.fire_due(1440, &mut out), 1);
        assert_eq!(
            out[0],
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            }
        );
    }

    #[test]
    fn tempo_sync_and_swing_follow_host_transport_with_exact_two_step_period() {
        // 1 kHz sample rate, sync on, 1/4 note (div 2 = 1.0 beat), 120 BPM => 500 frames/step.
        // With swing = 0.5: even step period = 625, odd step period = 375 => pair = 1000 exact.
        let mut arp = MidiArpeggiator::new(1000.0, 8.0, 0.0);
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        assert!(arp.set_parameter(5, 1.0, 0, &mut out).is_some()); // sync
        assert!(arp.set_parameter(6, 2.0, 0, &mut out).is_some()); // 1/4 note
        assert!(arp.set_parameter(8, 0.5, 0, &mut out).is_some()); // swing 0.5
        arp.apply_host_transport(manifold_node::TransportState {
            valid: true,
            playing: true,
            tempo_bpm: 120.0,
            ppq_position: 0.0,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
        });
        arp.handle(
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
            0,
            &mut out,
        );
        // First step fires after chord capture window at t0 -> next step at t0 + 625
        let t0 = arp.next_deadline().expect("scheduled initial step");
        assert_eq!(arp.fire_due(t0, &mut out), 1);
        assert_eq!(arp.next_step.map(|t| t.round() as u64), Some(t0 + 625));
        // Second (swung) step fires at t0 + 625 -> next even step lands dead-on at t0 + 1000
        assert!(arp.fire_due(t0 + 625, &mut out) >= 1);
        assert_eq!(arp.next_step.map(|t| t.round() as u64), Some(t0 + 1000));
    }
}
