//! Fixed-output MIDI adapter for the prepared selector. Each port is a stable
//! region ID. Attack routes are held until their matching off. Release routes
//! are for one-shot players (e.g. sample-region with oneShot enabled): emit an on/off pair at the
//! release sample, with the *captured attack* key, velocity and articulation.
//! Gain scales outgoing note velocity. Choose a velocity-sensitive target when
//! that distinction matters. A zero gain disables the lane.
//!
//! Use distinct nonnegative IDs for independent simultaneous strikes. An
//! anonymous repeated key retriggers the previous anonymous voice. A group
//! release (wildcard matching several owners, panic, CC120/123, all-notes-off)
//! stops the selected voices without launching a burst of new release sounds.

use std::collections::VecDeque;

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, EventKind, GraphError, NodeCapabilities,
};

use crate::region_selector::{MAX_HELD, MAX_LAYERS, Region, Strike, Trigger, select};
use crate::take_sequence::{Domain, TakeSequence};

pub const REGION_SELECTOR_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    transfers_live_state: true,
    supports_note_occurrence_id: true,
    supports_note_expression_id: true,
    supports_note_expression: true,
    supports_panic: true,
    supports_poly_pressure: true,
    supports_atomic_parameter_commit: true,
    ..NodeCapabilities::NONE
};

const PORTS: usize = MAX_LAYERS;
const FIELDS: usize = 7;
const TAKE_COUNT: usize = 1 + PORTS * FIELDS;
const TAKE_DOMAIN: usize = TAKE_COUNT + 1;
const PARAM_COUNT: usize = TAKE_DOMAIN + 1;
// One input emits at most one old off, one release pair and one new
// attack per port, with attacks and releases mutually exclusive on a port.
// Upstream graph dispatch drains 32 events per input.
const MAX_BATCH: usize = PORTS * 3;
const QUEUE: usize = 128;
const _: () = assert!(MAX_BATCH <= manifold_node::node_abi::MAX_MIDI_OUT_EVENTS);
const _: () = assert!(PARAM_COUNT <= manifold_node::MAX_CUSTOM_PARAMETERS);

pub struct RegionSelectorFactory(CustomNodeSpec);

pub fn region_selector_factory() -> RegionSelectorFactory {
    let mut parameters = vec![CustomParamSpec::float(
        0,
        "articulation",
        "Articulation",
        0.0,
        127.0,
        0.0,
        "",
    )];
    parameters[0].discrete = true;
    let mut outputs = Vec::with_capacity(PORTS);
    for id in 1..=PORTS {
        outputs.push(CustomPortSpec::midi(format!("region{id}")));
        for (name, min, max, default) in [
            ("trigger", 0.0, 2.0, f32::from(id == 1)),
            ("keyMin", 0.0, 127.0, 0.0),
            ("keyMax", 0.0, 127.0, 127.0),
            ("velMin", 0.0, 127.0, 0.0),
            ("velMax", 0.0, 127.0, 127.0),
            ("articulation", -1.0, 127.0, -1.0),
            ("gain", 0.0, 1.0, 1.0),
        ] {
            let mut param = CustomParamSpec::float(
                parameters.len() as u32,
                format!("{name}{id}"),
                format!("{name} {id}"),
                min,
                max,
                default,
                "",
            );
            param.discrete = name != "gain";
            parameters.push(param);
        }
    }
    for (id, name, label, min, max) in [
        (TAKE_COUNT, "takeCount", "Take Count", 1.0, PORTS as f32),
        (TAKE_DOMAIN, "takeDomain", "Take Domain", 0.0, 2.0),
    ] {
        let mut param = CustomParamSpec::float(id as u32, name, label, min, max, min, "");
        param.discrete = true;
        parameters.push(param);
    }
    RegionSelectorFactory(CustomNodeSpec {
        type_id: "manifold/region-selector".into(),
        display_name: "Region Selector".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::midi("midi")],
        outputs,
        parameters,
    })
}

impl CustomNodeFactory for RegionSelectorFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn capabilities(&self) -> NodeCapabilities {
        REGION_SELECTOR_CAPABILITIES
    }

    fn prepare(
        &self,
        _: &CustomNodeConfig,
        _: f32,
        _: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(Router {
            params: std::array::from_fn(|index| self.0.parameters[index].default),
            bounds: std::array::from_fn(|index| {
                let p = &self.0.parameters[index];
                (p.min, p.max, p.discrete)
            }),
            takes: TakeSequence::default(),
            held: vec![None; MAX_HELD].into_boxed_slice(),
            queue: VecDeque::with_capacity(QUEUE),
            rejected: 0,
            overflow: 0,
        }))
    }
}

#[derive(Clone, Copy)]
struct Owner {
    channel: u8,
    note: u8,
    id: Option<i32>,
    velocity: f32,
    hit: Strike,
}

impl Owner {
    fn matches(&self, channel: u8, note: u8, id: Option<i32>) -> bool {
        (channel == 255 || channel == self.channel)
            && (note == 255 || note == self.note)
            && (id.is_some_and(|i| i < 0) || id == self.id)
    }

    fn mask(&self) -> u8 {
        self.hit
            .attack
            .as_slice()
            .iter()
            .fold(0, |m, layer| m | (1 << (layer.id - 1)))
    }

    fn on(&self, gain: f32) -> EventKind {
        let channel = self.channel;
        let note = self.note;
        let velocity = self.velocity * gain;
        if let Some(note_id) = self.id {
            EventKind::NoteOnId {
                channel,
                note,
                note_id,
                velocity,
            }
        } else {
            EventKind::NoteOn {
                channel,
                note,
                velocity: ((velocity * 127.0).round() as u8).max(1),
            }
        }
    }

    fn off(&self) -> EventKind {
        let channel = self.channel;
        let note = self.note;
        if let Some(note_id) = self.id {
            EventKind::NoteOffId {
                channel,
                note,
                note_id,
            }
        } else {
            EventKind::NoteOff { channel, note }
        }
    }
}

struct Router {
    params: [f32; PARAM_COUNT],
    bounds: [(f32, f32, bool); PARAM_COUNT],
    takes: TakeSequence,
    held: Box<[Option<Owner>]>,
    queue: VecDeque<(usize, EventKind)>,
    rejected: u32,
    overflow: u32,
}

impl Router {
    fn region(&self, port: usize) -> Option<Region> {
        let index = 1 + port * FIELDS;
        let row = &self.params[index..index + FIELDS];
        if row[6] == 0.0 {
            return None;
        }
        let trigger = match row[0] as u8 {
            1 => Trigger::Attack,
            2 => Trigger::Release,
            _ => return None,
        };
        Some(Region {
            id: (port + 1) as u32,
            key: [row[1] as u8, row[2] as u8],
            velocity: [row[3] as u8, row[4] as u8],
            articulation: (row[5] >= 0.0).then_some(row[5] as u8),
            trigger,
            gain: row[6],
        })
    }

    fn routes(&mut self, mask: u8, event: EventKind) {
        for port in 0..PORTS {
            if mask & (1 << port) != 0 {
                self.queue.push_back((port, event));
            }
        }
    }

    fn finish(&mut self, owner: Owner) {
        self.routes(owner.mask(), owner.off());
        for layer in owner.hit.release.as_slice() {
            let port = (layer.id - 1) as usize;
            self.queue.push_back((port, owner.on(layer.gain)));
            self.queue.push_back((port, owner.off()));
        }
    }

    fn attack(&mut self, channel: u8, note: u8, id: Option<i32>, velocity: f32) {
        if channel > 15 || note > 127 || !(0.0..=1.0).contains(&velocity) {
            self.rejected = self.rejected.saturating_add(1);
            return;
        }
        // IDs must be unique on this input even when later expression omits
        // the key and channel. Reject reuse before disturbing either owner.
        if id.is_some_and(|i| i >= 0) && self.held.iter().flatten().any(|o| o.id == id) {
            self.rejected = self.rejected.saturating_add(1);
            return;
        }
        let Ok(mut hit) = select(
            (0..PORTS).filter_map(|p| self.region(p)),
            note,
            (velocity * 127.0).round() as u8,
            self.params[0] as u8,
        ) else {
            self.rejected = self.rejected.saturating_add(1);
            return;
        };
        if id.is_none_or(|i| i < 0) {
            let old = self
                .held
                .iter_mut()
                .find(|s| s.is_some_and(|o| o.id == id && o.channel == channel && o.note == note))
                .and_then(Option::take);
            if let Some(old) = old {
                self.finish(old);
            }
        }
        if hit.attack.is_empty() && hit.release.is_empty() {
            return;
        }
        let Some(slot) = self.held.iter_mut().find(|s| s.is_none()) else {
            self.rejected = self.rejected.saturating_add(1);
            return;
        };
        // Reserve first. Rejected notes, full ownership tables and empty
        // ranges consume no takes. Indices are interleaved within each bank.
        let count = self.params[TAKE_COUNT] as u8;
        if count > 1 {
            let domain = match self.params[TAKE_DOMAIN] as u8 {
                1 => Domain::Key(note),
                2 => Domain::Articulation(self.params[0] as u8),
                _ => Domain::Instrument,
            };
            let candidates = if hit.attack.is_empty() {
                &hit.release
            } else {
                &hit.attack
            };
            let mask = candidates
                .as_slice()
                .iter()
                .fold(0u8, |m, layer| m | (1 << ((layer.id as u8 - 1) % count)));
            let Some(take) = self.takes.strike(domain, mask) else {
                return;
            };
            hit.attack.retain_take(count, take);
            hit.release.retain_take(count, take);
        }
        let owner = Owner {
            channel,
            note,
            id,
            velocity,
            hit,
        };
        *slot = Some(owner);
        for layer in hit.attack.as_slice() {
            self.queue
                .push_back(((layer.id - 1) as usize, owner.on(layer.gain)));
        }
    }

    fn release(&mut self, channel: u8, note: u8, id: Option<i32>) {
        let mut last = None;
        let mut count = 0;
        let mut mask = 0;
        for slot in &mut self.held {
            if let Some(owner) = *slot
                && owner.matches(channel, note, id)
            {
                mask |= owner.mask();
                count += 1;
                last = slot.take();
            }
        }
        if count > 1 {
            // A wildcard is the only selector that can reach several owners.
            self.routes(
                mask,
                EventKind::NoteOffId {
                    channel,
                    note,
                    note_id: -1,
                },
            );
        } else if let Some(owner) = last {
            self.finish(owner);
        }
    }

    fn expression(&mut self, channel: u8, note: u8, id: i32, event: EventKind) {
        let mask = self
            .held
            .iter()
            .flatten()
            .filter(|owner| owner.matches(channel, note, Some(id)))
            .fold(0, |mask, owner| mask | owner.mask());
        self.routes(mask, event);
    }
}

impl CustomNode for Router {
    fn process(&mut self, _: &mut CustomProcessCtx<'_>) {}

    fn validate_parameter(&self, id: u32, value: f32) -> bool {
        self.bounds
            .get(id as usize)
            .is_some_and(|&(min, max, _)| (min..=max).contains(&value))
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !self.validate_parameter(id, value) {
            return false;
        }
        let index = id as usize;
        self.params[index] = if self.bounds[index].2 {
            value.round()
        } else {
            value
        };
        true
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.params.get(id as usize).copied()
    }

    fn send_event(&mut self, event: EventKind) {
        if !event.is_valid() {
            self.rejected = self.rejected.saturating_add(1);
            return;
        }
        if matches!(event, EventKind::Panic) || self.queue.len() + MAX_BATCH > QUEUE {
            if !matches!(event, EventKind::Panic) {
                self.overflow = self.overflow.saturating_add(1);
            }
            self.queue.clear();
            self.held.fill(None);
            self.routes(u8::MAX, EventKind::Panic);
            return;
        }
        match event {
            EventKind::NoteOn {
                channel,
                note,
                velocity: 0,
            }
            | EventKind::NoteOff { channel, note } => self.release(channel, note, None),
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } => self.attack(channel, note, None, velocity as f32 / 127.0),
            EventKind::NoteOnId {
                channel,
                note,
                note_id,
                velocity,
            } => self.attack(channel, note, Some(note_id), velocity),
            EventKind::NoteOffId {
                channel,
                note,
                note_id,
            } => self.release(channel, note, Some(note_id)),
            EventKind::NoteExpressionId {
                channel,
                note,
                note_id,
                ..
            } => self.expression(channel, note, note_id, event),
            EventKind::NoteExpression { channel, note, .. }
            | EventKind::PolyPressure { channel, note, .. } => {
                self.expression(channel, note, -1, event)
            }
            EventKind::AllNotesOff => {
                self.held.fill(None);
                self.routes(u8::MAX, event);
            }
            EventKind::ControlChange {
                channel,
                controller: 120 | 123,
                ..
            } => {
                for slot in &mut self.held {
                    if slot.is_some_and(|owner| owner.channel == channel) {
                        *slot = None;
                    }
                }
                self.routes(
                    u8::MAX,
                    EventKind::NoteOffId {
                        channel,
                        note: 255,
                        note_id: -1,
                    },
                );
                self.routes(u8::MAX, event);
            }
            EventKind::ControlChange { .. }
            | EventKind::ChannelPressure { .. }
            | EventKind::PitchBend { .. } => self.routes(u8::MAX, event),
            _ => {}
        }
    }

    fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        let n = out.len().min(self.queue.len());
        for (slot, event) in out[..n].iter_mut().zip(self.queue.drain(..n)) {
            *slot = event;
        }
        n
    }

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.held.iter().flatten().count() as f32),
            1 => Some(self.rejected as f32),
            2 => Some(self.overflow as f32),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.queue.clear();
        self.held.fill(None);
        self.takes.reset();
        self.rejected = 0;
        self.overflow = 0;
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|p| p.downcast_mut::<Self>()) else {
            return false;
        };
        std::mem::swap(&mut self.held, &mut prev.held);
        std::mem::swap(&mut self.queue, &mut prev.queue);
        std::mem::swap(&mut self.takes, &mut prev.takes);
        self.rejected = prev.rejected;
        self.overflow = prev.overflow;
        true
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

#[cfg(test)]
#[path = "region_router_tests.rs"]
mod tests;
