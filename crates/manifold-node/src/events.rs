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
    AllNotesOff,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventError {
    OffsetOutOfRange,
    Unsorted,
    UnknownTarget,
}
