//! Typed events use frame offsets within the next prepared audio block.

/// Standard CLAP / MPE per-note expression identifiers for [`EventKind::NoteExpression`].
pub mod note_expression {
    /// Linear gain multiplier (`0.0..=4.0`, `1.0` = unity / 0 dB).
    pub const VOLUME: u32 = 0;
    /// Stereo pan (`0.0` = left, `0.5` = center, `1.0` = right).
    pub const PAN: u32 = 1;
    /// Relative pitch offset in semitones (`-120.0..=120.0`).
    pub const TUNING: u32 = 2;
    /// Vibrato depth (`0.0..=1.0`).
    pub const VIBRATO: u32 = 3;
    /// Expression (`0.0..=1.0`).
    pub const EXPRESSION: u32 = 4;
    /// Brightness / MPE Slide / CC74 (`0.0..=1.0`).
    pub const BRIGHTNESS: u32 = 5;
    /// Polyphonic pressure / aftertouch (`0.0..=1.0`).
    pub const PRESSURE: u32 = 6;
}

#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EventKind {
    NoteOn {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    NoteOff {
        channel: u8,
        note: u8,
    },
    /// Note-on preserving a signed 32-bit occurrence ID and full `f32`
    /// normalized velocity (`0.0..=1.0`), for polyphonic voice ownership and
    /// overlapping same-pitch notes.
    NoteOnId {
        channel: u8,
        note: u8,
        note_id: i32,
        velocity: f32,
    },
    /// Note-off paired by exact occurrence `note_id` (velocity omitted).
    NoteOffId {
        channel: u8,
        note: u8,
        note_id: i32,
    },
    /// Sustain-preserving all-notes-off (MIDI CC 123 semantics).
    AllNotesOff,
    /// Immediate hard silence: clears gates, sustain pedal, expression, and
    /// running voices (distinct from sustain-preserving [`Self::AllNotesOff`]).
    Panic,
    /// Raw MIDI 14-bit wheel position; 8192 is center.
    PitchBend {
        channel: u8,
        value: u16,
    },
    /// A continuous controller: 0–127.
    ControlChange {
        channel: u8,
        controller: u8,
        value: u8,
    },
    /// MIDI channel aftertouch (channel pressure): 0–127.
    ChannelPressure {
        channel: u8,
        pressure: u8,
    },
    /// MIDI polyphonic key pressure (aftertouch): 0–127.
    PolyPressure {
        channel: u8,
        note: u8,
        pressure: u8,
    },
    /// Per-note expression (CLAP `CLAP_EVENT_NOTE_EXPRESSION` / VST3
    /// `kNoteExpressionValueEvent` / MPE). `channel == 255` or `note == 255`
    /// acts as a wildcard matching all channels/notes.
    NoteExpression {
        channel: u8,
        note: u8,
        expression_id: u32,
        value: f64,
    },
    /// Expression owned by a single typed note occurrence. A nonnegative
    /// ID is mandatory. Channel/key 255 omit that constraint, never the ID.
    /// Hosts must assign a distinct ID per overlapping note on an input and
    /// must not reuse an ID until all events for that occurrence have ended.
    /// Never widen an unmatched ID into key- or channel-wide expression.
    NoteExpressionId {
        channel: u8,
        note: u8,
        note_id: i32,
        expression_id: u32,
        value: f64,
    },
    /// A host-fed control value for nodes that take no MIDI: OSC and network
    /// messages, Link snapshots, scripts. `index` selects the lane of the
    /// target node (0 for a single value).
    Control {
        index: u8,
        value: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimedEvent {
    pub offset: usize,
    pub node: u64,
    pub kind: EventKind,
}

impl EventKind {
    /// Returns `false` if a typed event carries non-finite or out-of-range
    /// values (for example `NoteOnId` velocity outside `0.0..=1.0`, or
    /// non-finite `NoteExpression` / `Control` values).
    #[inline]
    pub fn is_valid(self) -> bool {
        match self {
            Self::NoteOnId { velocity, .. } => {
                velocity.is_finite() && (0.0..=1.0).contains(&velocity)
            }
            Self::NoteExpression { value, .. } => value.is_finite(),
            Self::NoteExpressionId {
                channel,
                note,
                note_id,
                value,
                ..
            } => {
                (channel <= 15 || channel == 255)
                    && (note <= 127 || note == 255)
                    && note_id >= 0
                    && value.is_finite()
            }
            Self::Control { value, .. } => value.is_finite(),
            _ => true,
        }
    }

    /// Downgrade extended occurrence-ID / float-velocity note events and
    /// `Panic` into their legacy 7-bit MIDI equivalents for core nodes that do
    /// not track per-note occurrence IDs. `CustomNode::send_event` and
    /// `MidiNoteRouter` transforms receive the lossless original [`EventKind`]
    /// directly.
    ///
    /// Note: `Panic` downgrades to MIDI CC 120 (`All Sound Off`, channel 0)
    /// rather than sustain-preserving CC 123 (`AllNotesOff`). Hosts requiring
    /// guaranteed per-voice hard silence / immediate transition panic must
    /// route directly to `Panic`-aware nodes rather than legacy MIDI sinks.
    #[inline]
    pub fn into_legacy_midi(self) -> Self {
        match self {
            Self::NoteOnId {
                channel,
                note,
                velocity,
                ..
            } => {
                let v = if !velocity.is_finite() || velocity <= 0.0 {
                    0
                } else {
                    ((velocity.clamp(0.0, 1.0) * 127.0).round() as u8).max(1)
                };
                Self::NoteOn {
                    channel,
                    note,
                    velocity: v,
                }
            }
            Self::NoteOffId { channel, note, .. } => Self::NoteOff { channel, note },
            Self::Panic => Self::ControlChange {
                channel: 0,
                controller: 120,
                value: 0,
            },
            other => other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventError {
    OffsetOutOfRange,
    Unsorted,
    UnknownTarget,
}
