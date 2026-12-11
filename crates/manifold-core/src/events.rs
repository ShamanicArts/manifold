//! Typed events use frame offsets within the next prepared audio block.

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
