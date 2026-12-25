//! Real-time hardware MIDI input adapter backed by [`midir`] (ALSA Sequencer,
//! CoreMIDI, WinMM/WinRT).
//!
//! Enabled via the opt-in `midir-backend` (or `hardware`) feature. Each
//! connected hardware MIDI port receives exclusive ownership of a lock-free
//! [`MidiInputProducer`] so OS MIDI callbacks push [`RawMidiPacket`]s directly
//! to the audio thread with zero locks and zero heap allocations.

use std::collections::HashMap;
use std::time::Instant;

use midir::{Ignore, MidiInput, MidiInputConnection};

use crate::midi::{
    MidiHotPlugEvent, MidiInputConsumer, MidiInputProducer, MidiInputQueue, MidiIoBackend,
    MidiIoError, MidiPortInfo, RawMidiPacket,
};

struct ActiveMidiPort {
    info: MidiPortInfo,
    _connection: MidiInputConnection<MidiInputProducer>,
    internal_consumer: Option<MidiInputConsumer>,
}

/// Hardware [`MidiIoBackend`] backed by [`midir`].
pub struct MidirMidiBackend {
    client_name: String,
    epoch: Instant,
    known_ports: Vec<MidiPortInfo>,
    active: HashMap<String, ActiveMidiPort>,
    pending_hotplug: Vec<MidiHotPlugEvent>,
}

impl MidirMidiBackend {
    /// Create a new hardware MIDI backend using the given OS client name.
    pub fn new(client_name: impl Into<String>) -> Self {
        let mut backend = Self {
            client_name: client_name.into(),
            epoch: Instant::now(),
            known_ports: Vec::new(),
            active: HashMap::new(),
            pending_hotplug: Vec::new(),
        };
        if let Ok(initial) = backend.scan_ports() {
            backend.known_ports = initial;
        }
        backend
    }

    /// Monotonic timestamp (nanoseconds since backend creation) matching the
    /// timestamps stamped onto incoming [`RawMidiPacket`]s.
    pub fn now_ns(&self) -> u64 {
        self.epoch.elapsed().as_nanos().min(u64::MAX as u128) as u64
    }

    fn scan_ports(&self) -> Result<Vec<MidiPortInfo>, MidiIoError> {
        let mut midi_in = MidiInput::new(&self.client_name)
            .map_err(|e| MidiIoError::PortNotFound(e.to_string()))?;
        midi_in.ignore(Ignore::SysexAndTime);
        let mut out = Vec::new();
        for port in midi_in.ports() {
            let id = port.id();
            let name = midi_in.port_name(&port).unwrap_or_else(|_| id.clone());
            let connected = self.active.contains_key(&id);
            out.push(MidiPortInfo {
                id,
                name,
                is_input: true,
                connected,
            });
        }
        Ok(out)
    }

    /// Poll OS MIDI ports for newly connected or disconnected devices, queuing
    /// [`MidiHotPlugEvent`]s and automatically closing handles for vanished ports.
    pub fn poll_hotplug(&mut self) -> Result<usize, MidiIoError> {
        let current = self.scan_ports()?;
        let mut events_added = 0usize;

        for port in &current {
            if !self.known_ports.iter().any(|k| k.id == port.id) {
                self.pending_hotplug
                    .push(MidiHotPlugEvent::PortConnected(port.clone()));
                events_added += 1;
            }
        }

        let removed: Vec<MidiPortInfo> = self
            .known_ports
            .iter()
            .filter(|k| !current.iter().any(|c| c.id == k.id))
            .cloned()
            .collect();
        for mut gone in removed {
            self.active.remove(&gone.id);
            gone.connected = false;
            self.pending_hotplug
                .push(MidiHotPlugEvent::PortDisconnected(gone));
            events_added += 1;
        }

        self.known_ports = current;
        Ok(events_added)
    }

    /// Connect a hardware MIDI input port directly to a caller-owned lock-free
    /// [`MidiInputProducer`], returning immediately without storing an internal
    /// consumer so the audio thread owns the matching [`MidiInputConsumer`].
    pub fn connect_port_with_producer(
        &mut self,
        port_id: &str,
        producer: MidiInputProducer,
    ) -> Result<(), MidiIoError> {
        let mut midi_in = MidiInput::new(&self.client_name)
            .map_err(|e| MidiIoError::PortNotFound(e.to_string()))?;
        let sync = producer.wants_transport();
        midi_in.ignore(if sync {
            Ignore::SysexAndActiveSense
        } else {
            Ignore::SysexAndTime
        });
        let port = midi_in
            .find_port_by_id(port_id)
            .or_else(|| {
                midi_in.ports().into_iter().find(|p| {
                    midi_in
                        .port_name(p)
                        .ok()
                        .is_some_and(|name| name == port_id)
                })
            })
            .ok_or_else(|| MidiIoError::PortNotFound(port_id.to_string()))?;

        let resolved_id = port.id();
        if self.active.contains_key(&resolved_id) {
            return Err(MidiIoError::AlreadyConnected(resolved_id));
        }
        let name = midi_in
            .port_name(&port)
            .unwrap_or_else(|_| resolved_id.clone());
        let epoch = self.epoch;
        let mut clock = PortClock::default();
        let connection = midi_in
            .connect(
                &port,
                &format!("{}:{name}", self.client_name),
                move |midir_us, message, prod| {
                    if message.is_empty() || message.len() > 3 {
                        return;
                    }
                    let arrival_ns = epoch.elapsed().as_nanos().min(u64::MAX as u128) as u64;
                    let ts_ns = if sync {
                        clock.map(midir_us, arrival_ns)
                    } else {
                        arrival_ns
                    };
                    let _ = prod.try_push(RawMidiPacket::from_bytes(ts_ns, message));
                },
                producer,
            )
            .map_err(|e| MidiIoError::PortNotFound(e.to_string()))?;

        let info = MidiPortInfo {
            id: resolved_id.clone(),
            name,
            is_input: true,
            connected: true,
        };
        self.active.insert(
            resolved_id,
            ActiveMidiPort {
                info,
                _connection: connection,
                internal_consumer: None,
            },
        );
        Ok(())
    }

    /// Take the internal [`MidiInputConsumer`] created by
    /// [`MidiIoBackend::connect_port`] so the caller can hand it to the audio thread.
    pub fn take_port_consumer(&mut self, port_id: &str) -> Option<MidiInputConsumer> {
        if let Some(entry) = self.active.get_mut(port_id) {
            return entry.internal_consumer.take();
        }
        self.active
            .values_mut()
            .find(|entry| entry.info.name == port_id)
            .and_then(|entry| entry.internal_consumer.take())
    }
}

impl MidiIoBackend for MidirMidiBackend {
    fn enumerate_ports(&self) -> Result<Vec<MidiPortInfo>, MidiIoError> {
        self.scan_ports()
    }

    fn connect_port(&mut self, port_id: &str) -> Result<(), MidiIoError> {
        let (producer, consumer) = MidiInputQueue::new(1024);
        self.connect_port_with_producer(port_id, producer)?;
        if let Some(entry) = self.active.get_mut(port_id) {
            entry.internal_consumer = Some(consumer);
        } else if let Some(entry) = self.active.values_mut().find(|e| e.info.name == port_id) {
            entry.internal_consumer = Some(consumer);
        }
        Ok(())
    }

    fn disconnect_port(&mut self, port_id: &str) -> Result<(), MidiIoError> {
        if self.active.remove(port_id).is_some() {
            return Ok(());
        }
        let key = self
            .active
            .iter()
            .find(|(_, v)| v.info.name == port_id)
            .map(|(k, _)| k.clone());
        if let Some(k) = key {
            self.active.remove(&k);
            Ok(())
        } else {
            Err(MidiIoError::NotConnected(port_id.to_string()))
        }
    }

    fn drain_hotplug_events(&mut self, out: &mut Vec<MidiHotPlugEvent>) -> usize {
        let _ = self.poll_hotplug();
        let count = self.pending_hotplug.len();
        out.append(&mut self.pending_hotplug);
        count
    }
}

// Midir timestamps have a backend-defined epoch. Preserve their spacing from
// the first receipt instead of folding subsequent callback jitter into every
// interval. Reset the mapping on backward time or implausible one-second skew.
#[derive(Default)]
struct PortClock {
    last: Option<(u64, u64)>,
}

impl PortClock {
    fn map(&mut self, device_us: u64, arrival_ns: u64) -> u64 {
        let mapped = self
            .last
            .and_then(|(prev, host)| {
                host.checked_add(device_us.checked_sub(prev)?.checked_mul(1000)?)
            })
            .filter(|ns| ns.abs_diff(arrival_ns) < 1_000_000_000)
            .unwrap_or(arrival_ns);
        self.last = Some((device_us, mapped));
        mapped
    }
}

#[cfg(test)]
mod tests {
    use super::PortClock;
    #[test]
    fn maps_capture_intervals_independently_of_callback_jitter_and_recovers_after_reset() {
        let mut clock = PortClock::default();
        assert_eq!(clock.map(9_000_000, 100_000_000), 100_000_000);
        assert_eq!(clock.map(9_020_833, 124_000_000), 120_833_000);
        assert_eq!(clock.map(0, 150_000_000), 150_000_000);
        assert_eq!(clock.map(u64::MAX, 200_000_000), 200_000_000);
    }
}
