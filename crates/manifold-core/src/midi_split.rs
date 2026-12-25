//! Shared held-note ownership for one-input, two-output MIDI splitters
//! ([`MidiChannelSplit`](crate::midi_channel_split::MidiChannelSplit) and
//! [`MidiNoteSplit`](crate::midi_note_split::MidiNoteSplit)).
//!
//! Every sounding note remembers the output it was sent to, so its `NoteOff`
//! always follows its `NoteOn` regardless of later routing changes. When a
//! routing parameter changes mid-chord, held notes whose route changes are
//! released on the output that is holding them (and their later input
//! `NoteOff` is swallowed); notes whose route is unchanged keep sounding.
//! Anonymous MIDI keeps the fixed `16 x 128` routing table. Typed notes
//! have an independent bounded list so two IDs at one pitch can release
//! separately. On saturation an explicit off precedes slot reuse.

use crate::events::EventKind;
use crate::midi_note_router::MAX_OUTPUT_EVENTS;

const CHANNELS: usize = 16;
const NOTES: usize = 128;
const UNROUTED: u8 = u8::MAX;

/// Number of outputs on a splitter.
pub const SPLIT_OUTPUTS: usize = 2;

/// Fixed-capacity events produced for each splitter output by one call.
#[derive(Clone, Copy, Debug)]
pub struct SplitEvents {
    events: [[EventKind; MAX_OUTPUT_EVENTS]; SPLIT_OUTPUTS],
    counts: [usize; SPLIT_OUTPUTS],
}

impl Default for SplitEvents {
    fn default() -> Self {
        Self::new()
    }
}

impl SplitEvents {
    pub fn new() -> Self {
        Self {
            events: [[EventKind::AllNotesOff; MAX_OUTPUT_EVENTS]; SPLIT_OUTPUTS],
            counts: [0; SPLIT_OUTPUTS],
        }
    }

    pub fn clear(&mut self) {
        self.counts = [0; SPLIT_OUTPUTS];
    }

    /// Events written to output `port` since the last [`clear`](Self::clear).
    pub fn port(&self, port: usize) -> &[EventKind] {
        &self.events[port][..self.counts[port]]
    }

    pub fn is_empty(&self) -> bool {
        self.counts.iter().all(|&count| count == 0)
    }

    fn push(&mut self, port: usize, event: EventKind) -> bool {
        let count = self.counts[port];
        if count == MAX_OUTPUT_EVENTS {
            return false;
        }
        self.events[port][count] = event;
        self.counts[port] = count + 1;
        true
    }

    fn replace_with_all_notes_off(&mut self, port: usize) {
        self.events[port][0] = EventKind::AllNotesOff;
        self.counts[port] = 1;
    }
}

/// Maximum typed notes held per splitter. Anonymous keys use separate storage.
pub const SCOPED_SPLIT_CAPACITY: usize = 256;

#[derive(Clone, Copy)]
struct ScopedRoute {
    channel: u8,
    note: u8,
    note_id: i32,
    port: u8,
}

impl ScopedRoute {
    fn matches(self, channel: u8, note: u8, note_id: i32) -> bool {
        (channel == 255 || self.channel == channel)
            && (note == 255 || self.note == note)
            && (note_id == -1 || self.note_id == note_id)
    }

    fn release(self) -> EventKind {
        EventKind::NoteOffId {
            channel: self.channel,
            note: self.note,
            note_id: self.note_id,
        }
    }
}

/// Which output holds each key or typed occurrence.
#[derive(Clone, Copy)]
pub(crate) struct SplitTracker {
    route: [[u8; NOTES]; CHANNELS],
    scoped: [Option<ScopedRoute>; SCOPED_SPLIT_CAPACITY],
    steal: usize,
}

impl Default for SplitTracker {
    fn default() -> Self {
        Self {
            route: [[UNROUTED; NOTES]; CHANNELS],
            scoped: [None; SCOPED_SPLIT_CAPACITY],
            steal: 0,
        }
    }
}

impl SplitTracker {
    pub(crate) fn reset(&mut self) {
        self.route = [[UNROUTED; NOTES]; CHANNELS];
        self.scoped.fill(None);
        self.steal = 0;
    }

    pub(crate) fn held_on(&self, port: usize) -> usize {
        self.route
            .iter()
            .flatten()
            .filter(|&&route| usize::from(route) == port)
            .count()
            + self
                .scoped
                .iter()
                .flatten()
                .filter(|owner| usize::from(owner.port) == port)
                .count()
    }

    fn slot_mut(&mut self, channel: u8, note: u8) -> Option<&mut u8> {
        self.route
            .get_mut(usize::from(channel))
            .and_then(|notes| notes.get_mut(usize::from(note)))
    }

    /// Clear ownership of every note on `port` and replace its pending output
    /// with a single `AllNotesOff`: the overflow fallback when more notes must
    /// be released than one call can carry.
    fn flush_port(&mut self, port: usize, out: &mut SplitEvents) {
        for route in self.route.iter_mut().flatten() {
            if usize::from(*route) == port {
                *route = UNROUTED;
            }
        }
        for slot in &mut self.scoped {
            if slot.is_some_and(|entry| usize::from(entry.port) == port) {
                *slot = None;
            }
        }
        out.replace_with_all_notes_off(port);
    }

    fn emit(&mut self, port: usize, event: EventKind, out: &mut SplitEvents) {
        if !out.push(port, event) {
            self.flush_port(port, out);
        }
    }

    fn begin_scoped(&mut self, owner: ScopedRoute, event: EventKind, out: &mut SplitEvents) {
        let index = self
            .scoped
            .iter()
            .position(|slot| {
                slot.is_some_and(|prior| {
                    prior.channel == owner.channel && prior.note_id == owner.note_id
                })
            })
            .or_else(|| self.scoped.iter().position(Option::is_none))
            .unwrap_or_else(|| {
                let index = self.steal;
                self.steal = (index + 1) % SCOPED_SPLIT_CAPACITY;
                index
            });
        if let Some(previous) = self.scoped[index].replace(owner) {
            self.emit(usize::from(previous.port), previous.release(), out);
        }
        self.emit(usize::from(owner.port), event, out);
    }

    fn release_scoped(&mut self, channel: u8, note: u8, note_id: i32, out: &mut SplitEvents) {
        for index in 0..SCOPED_SPLIT_CAPACITY {
            if let Some(owner) = self.scoped[index]
                && owner.matches(channel, note, note_id)
            {
                self.scoped[index] = None;
                self.emit(usize::from(owner.port), owner.release(), out);
            }
        }
    }

    /// Route one input event. `route(channel, note)` picks the output for new
    /// notes; `route_channel(channel)` picks the output for channel messages
    /// (`None` sends them to both outputs).
    pub(crate) fn handle(
        &mut self,
        event: EventKind,
        route: impl Fn(u8, u8) -> usize,
        route_channel: impl Fn(u8) -> Option<usize>,
        out: &mut SplitEvents,
    ) {
        match event {
            EventKind::NoteOnId {
                channel,
                note,
                note_id,
                ..
            } if note_id >= 0 => {
                if channel < 16 && note < 128 && event.is_valid() {
                    let owner = ScopedRoute {
                        channel,
                        note,
                        note_id,
                        port: route(channel, note) as u8,
                    };
                    self.begin_scoped(owner, event, out);
                }
            }
            EventKind::NoteOffId {
                channel,
                note,
                note_id,
            } if note_id >= 0 => {
                self.release_scoped(channel, note, note_id, out);
            }
            EventKind::NoteExpressionId {
                channel,
                note,
                note_id,
                expression_id,
                value,
            } => {
                if !event.is_valid() {
                    return;
                }
                for index in 0..SCOPED_SPLIT_CAPACITY {
                    if let Some(owner) = self.scoped[index]
                        && owner.matches(channel, note, note_id)
                    {
                        self.emit(
                            usize::from(owner.port),
                            EventKind::NoteExpressionId {
                                channel: owner.channel,
                                note: owner.note,
                                note_id,
                                expression_id,
                                value,
                            },
                            out,
                        );
                    }
                }
            }
            EventKind::NoteOn {
                channel,
                note,
                velocity: 0,
            } => self.handle(
                EventKind::NoteOff { channel, note },
                route,
                route_channel,
                out,
            ),
            EventKind::NoteOn { channel, note, .. } | EventKind::NoteOnId { channel, note, .. } => {
                let port = route(channel, note);
                let Some(slot) = self.slot_mut(channel, note) else {
                    return;
                };
                let previous = *slot;
                *slot = port as u8;
                if previous != UNROUTED && usize::from(previous) != port {
                    // Cannot happen through `reroute`, which clears moved
                    // notes, but never leave the old output hanging.
                    self.emit(
                        usize::from(previous),
                        EventKind::NoteOff { channel, note },
                        out,
                    );
                }
                self.emit(port, event, out);
            }
            EventKind::NoteOff { channel, note } | EventKind::NoteOffId { channel, note, .. } => {
                if channel == 255 || note == 255 {
                    // The wildcard is forwarded below. Retire matching
                    // owners without sending a second copy of the off.
                    for slot in &mut self.scoped {
                        if slot.is_some_and(|owner| owner.matches(channel, note, -1)) {
                            *slot = None;
                        }
                    }
                    for (ch, notes) in self.route.iter_mut().enumerate() {
                        if channel != 255 && ch != usize::from(channel) {
                            continue;
                        }
                        for (n, route_slot) in notes.iter_mut().enumerate() {
                            if note != 255 && n != usize::from(note) {
                                continue;
                            }
                            *route_slot = UNROUTED;
                        }
                    }
                    for port in 0..SPLIT_OUTPUTS {
                        self.emit(port, event, out);
                    }
                    return;
                }
                let Some(slot) = self.slot_mut(channel, note) else {
                    return;
                };
                let held = std::mem::replace(slot, UNROUTED);
                self.release_scoped(channel, note, -1, out);
                if held != UNROUTED {
                    self.emit(usize::from(held), event, out);
                }
            }
            EventKind::AllNotesOff | EventKind::Panic => {
                self.reset();
                for port in 0..SPLIT_OUTPUTS {
                    self.emit(port, event, out);
                }
            }
            EventKind::PitchBend { channel, .. }
            | EventKind::ControlChange { channel, .. }
            | EventKind::ChannelPressure { channel, .. }
            | EventKind::PolyPressure { channel, .. }
            | EventKind::NoteExpression { channel, .. } => match route_channel(channel) {
                Some(port) => self.emit(port, event, out),
                None => {
                    for port in 0..SPLIT_OUTPUTS {
                        self.emit(port, event, out);
                    }
                }
            },
            // Host control lanes and any channel-less message go to both outputs.
            other => {
                for port in 0..SPLIT_OUTPUTS {
                    self.emit(port, other, out);
                }
            }
        }
    }

    /// After a routing change, release every held note whose route moved.
    pub(crate) fn reroute(&mut self, route: impl Fn(u8, u8) -> usize, out: &mut SplitEvents) {
        for index in 0..SCOPED_SPLIT_CAPACITY {
            if let Some(owner) = self.scoped[index]
                && route(owner.channel, owner.note) != usize::from(owner.port)
            {
                self.scoped[index] = None;
                self.emit(usize::from(owner.port), owner.release(), out);
            }
        }
        for channel in 0..CHANNELS {
            for note in 0..NOTES {
                let held = self.route[channel][note];
                if held == UNROUTED {
                    continue;
                }
                let (channel, note) = (channel as u8, note as u8);
                if route(channel, note) != usize::from(held) {
                    self.route[usize::from(channel)][usize::from(note)] = UNROUTED;
                    self.emit(usize::from(held), EventKind::NoteOff { channel, note }, out);
                }
            }
        }
    }
}
