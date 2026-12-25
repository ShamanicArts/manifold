//! Hardware MIDI I/O ports, lock-free SPSC input queue, sample-accurate block
//! alignment, and hot-plug note-ownership cleanup.
//!
//! The hardware callback pushes fixed-size [`RawMidiPacket`]s into a preallocated
//! SPSC ring. The audio thread peeks and drains packets into sample-offset
//! [`TimedEvent`]s without allocating or locking. Disconnecting a device
//! synthesizes `NoteOff` for every owned note and releases every held sustain
//! pedal so unplugging hardware can never leave stuck notes.

use std::cell::{Cell, UnsafeCell};
use std::fmt;
use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use manifold_core::events::{EventKind, TimedEvent};
use manifold_node::NodeId;

use crate::midi_transport::{MidiTransport, TimedMidiTransport};

/// Maximum number of release events emitted by a single device disconnect:
/// every note on every channel plus every channel's sustain pedal.
pub const MAX_DEVICE_DISCONNECT_EVENTS: usize = 16 * 128 + 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MidiPortInfo {
    pub id: String,
    pub name: String,
    pub is_input: bool,
    pub connected: bool,
}

/// Fixed-size MIDI packet. Copy with zero heap allocation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawMidiPacket {
    pub timestamp_ns: u64,
    pub len: u8,
    pub bytes: [u8; 3],
}

impl RawMidiPacket {
    pub fn from_bytes(timestamp_ns: u64, bytes: &[u8]) -> Self {
        let mut packet = Self {
            timestamp_ns,
            len: bytes.len().min(3) as u8,
            bytes: [0; 3],
        };
        for (slot, byte) in packet.bytes.iter_mut().zip(bytes.iter()) {
            *slot = *byte;
        }
        packet
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MidiIoError {
    PortNotFound(String),
    AlreadyConnected(String),
    NotConnected(String),
}

impl fmt::Display for MidiIoError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PortNotFound(id) => write!(formatter, "MIDI port not found: {id}"),
            Self::AlreadyConnected(id) => write!(formatter, "MIDI port already connected: {id}"),
            Self::NotConnected(id) => write!(formatter, "MIDI port is not connected: {id}"),
        }
    }
}

impl std::error::Error for MidiIoError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MidiHotPlugEvent {
    PortConnected(MidiPortInfo),
    PortDisconnected(MidiPortInfo),
}

/// Port implemented by OS MIDI backends.
pub trait MidiIoBackend {
    fn enumerate_ports(&self) -> Result<Vec<MidiPortInfo>, MidiIoError>;
    fn connect_port(&mut self, port_id: &str) -> Result<(), MidiIoError>;
    fn disconnect_port(&mut self, port_id: &str) -> Result<(), MidiIoError>;
    /// Append pending hot-plug notifications to `out` and return how many were
    /// appended.
    fn drain_hotplug_events(&mut self, out: &mut Vec<MidiHotPlugEvent>) -> usize;
}

/// In-memory [`MidiIoBackend`] and port registry for hosts and deterministic tests.
#[derive(Clone, Debug, Default)]
pub struct MidiPortRegistry {
    ports: Vec<MidiPortInfo>,
    events: Vec<MidiHotPlugEvent>,
}

impl MidiPortRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_ports(ports: Vec<MidiPortInfo>) -> Self {
        Self {
            ports,
            events: Vec::new(),
        }
    }

    /// Insert a port without emitting a hot-plug event (initial enumeration).
    pub fn insert_port(&mut self, info: MidiPortInfo) {
        if let Some(existing) = self.ports.iter_mut().find(|port| port.id == info.id) {
            *existing = info;
        } else {
            self.ports.push(info);
        }
    }

    /// Simulate plugging in or updating a port; emits [`MidiHotPlugEvent::PortConnected`].
    pub fn hot_plug_port(&mut self, mut info: MidiPortInfo) {
        info.connected = false;
        self.insert_port(info.clone());
        self.events.push(MidiHotPlugEvent::PortConnected(info));
    }

    /// Simulate unplugging a port; emits [`MidiHotPlugEvent::PortDisconnected`].
    pub fn remove_port(&mut self, port_id: &str) -> Option<MidiPortInfo> {
        let index = self.ports.iter().position(|port| port.id == port_id)?;
        let mut removed = self.ports.remove(index);
        removed.connected = false;
        self.events
            .push(MidiHotPlugEvent::PortDisconnected(removed.clone()));
        Some(removed)
    }
}

impl MidiIoBackend for MidiPortRegistry {
    fn enumerate_ports(&self) -> Result<Vec<MidiPortInfo>, MidiIoError> {
        Ok(self.ports.clone())
    }

    fn connect_port(&mut self, port_id: &str) -> Result<(), MidiIoError> {
        let port = self
            .ports
            .iter_mut()
            .find(|port| port.id == port_id)
            .ok_or_else(|| MidiIoError::PortNotFound(port_id.to_string()))?;
        if port.connected {
            return Err(MidiIoError::AlreadyConnected(port_id.to_string()));
        }
        port.connected = true;
        Ok(())
    }

    fn disconnect_port(&mut self, port_id: &str) -> Result<(), MidiIoError> {
        let port = self
            .ports
            .iter_mut()
            .find(|port| port.id == port_id)
            .ok_or_else(|| MidiIoError::PortNotFound(port_id.to_string()))?;
        if !port.connected {
            return Err(MidiIoError::NotConnected(port_id.to_string()));
        }
        port.connected = false;
        Ok(())
    }

    fn drain_hotplug_events(&mut self, out: &mut Vec<MidiHotPlugEvent>) -> usize {
        let count = self.events.len();
        out.append(&mut self.events);
        count
    }
}

#[repr(align(64))]
struct CachePadded<T>(T);

struct MidiInputRing {
    slots: Box<[UnsafeCell<RawMidiPacket>]>,
    head: CachePadded<AtomicUsize>,
    tail: CachePadded<AtomicUsize>,
    dropped: CachePadded<AtomicUsize>,
    mask: usize,
    capacity: usize,
}

// SAFETY: `head` is written only by the single consumer and `tail` only by the
// single producer. Slots are initialized with `RawMidiPacket` before publication
// via the release/acquire cursor pair, and each slot is read/written by only one
// side for any given cursor range.
unsafe impl Sync for MidiInputRing {}

struct ProducerMarker(PhantomData<Cell<()>>);
struct ConsumerMarker(PhantomData<Cell<()>>);

/// Factory for a lock-free SPSC MIDI input ring.
pub struct MidiInputQueue;

impl MidiInputQueue {
    /// Return one hardware producer and independent (channel, transport)
    /// consumers. Each queue is FIFO by capture time. A distant clock cannot
    /// delay a note, and either queue may fill without blocking the other.
    /// Unsupported system messages are discarded in this mode.
    pub fn with_transport(
        note_capacity: usize,
        transport_capacity: usize,
    ) -> (MidiInputProducer, MidiInputConsumer, MidiInputConsumer) {
        let (mut producer, notes) = Self::new(note_capacity);
        let (clock, transport) = Self::new(transport_capacity);
        producer.transport = Some(clock.ring);
        (producer, notes, transport)
    }

    // Factory returns the disjoint producer/consumer halves rather than Self.
    #[allow(clippy::new_ret_no_self)]
    pub fn new(capacity: usize) -> (MidiInputProducer, MidiInputConsumer) {
        let capacity = capacity.max(1).next_power_of_two();
        let slots = (0..capacity)
            .map(|_| UnsafeCell::new(RawMidiPacket::default()))
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let ring = Arc::new(MidiInputRing {
            slots,
            head: CachePadded(AtomicUsize::new(0)),
            tail: CachePadded(AtomicUsize::new(0)),
            dropped: CachePadded(AtomicUsize::new(0)),
            mask: capacity - 1,
            capacity,
        });
        (
            MidiInputProducer {
                ring: ring.clone(),
                transport: None,
                _marker: ProducerMarker(PhantomData),
            },
            MidiInputConsumer {
                ring,
                _marker: ConsumerMarker(PhantomData),
            },
        )
    }
}

/// Single-producer handle for pushing hardware MIDI packets. `Send + !Sync + !Clone`.
pub struct MidiInputProducer {
    transport: Option<Arc<MidiInputRing>>,
    ring: Arc<MidiInputRing>,
    _marker: ProducerMarker,
}

impl MidiInputProducer {
    pub fn wants_transport(&self) -> bool {
        self.transport.is_some()
    }

    /// Channel queue capacity. Length and fullness also refer to this queue.
    pub fn capacity(&self) -> usize {
        self.ring.capacity
    }

    pub fn len(&self) -> usize {
        let tail = self.ring.tail.0.load(Ordering::Relaxed);
        let head = self.ring.head.0.load(Ordering::Acquire);
        tail.wrapping_sub(head)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn is_full(&self) -> bool {
        self.len() >= self.ring.capacity
    }

    /// Push one packet. Returns `Err(packet)` when the ring is full; cursors are
    /// never rewound.
    pub fn try_push(&mut self, packet: RawMidiPacket) -> Result<(), RawMidiPacket> {
        let ring = match &self.transport {
            Some(transport) if packet.bytes[0] >= 0xf0 => {
                if MidiTransport::decode(packet).is_none() {
                    return Ok(());
                }
                transport
            }
            _ => &self.ring,
        };
        let tail = ring.tail.0.load(Ordering::Relaxed);
        let head = ring.head.0.load(Ordering::Acquire);
        if tail.wrapping_sub(head) >= ring.capacity {
            ring.dropped.0.fetch_add(1, Ordering::Relaxed);
            return Err(packet);
        }
        let index = tail & ring.mask;
        // SAFETY: single producer owns this slot until tail is published.
        unsafe {
            let slot = ring.slots.get_unchecked(index).get();
            *slot = packet;
        }
        ring.tail.0.store(tail.wrapping_add(1), Ordering::Release);
        Ok(())
    }
}

/// Single-consumer handle with peekable access for deferring future packets.
/// `Send + !Sync + !Clone`.
pub struct MidiInputConsumer {
    ring: Arc<MidiInputRing>,
    _marker: ConsumerMarker,
}

impl MidiInputConsumer {
    /// Number of rejected pushes on this lane, modulo usize. An observed
    /// change on the transport lane can mean a dropped Stop or pointer.
    pub fn dropped(&self) -> usize {
        self.ring.dropped.0.load(Ordering::Relaxed)
    }

    pub fn capacity(&self) -> usize {
        self.ring.capacity
    }

    pub fn len(&self) -> usize {
        let head = self.ring.head.0.load(Ordering::Relaxed);
        let tail = self.ring.tail.0.load(Ordering::Acquire);
        tail.wrapping_sub(head)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Inspect the oldest packet without advancing the consumer cursor.
    pub fn try_peek(&self) -> Option<RawMidiPacket> {
        let head = self.ring.head.0.load(Ordering::Relaxed);
        let tail = self.ring.tail.0.load(Ordering::Acquire);
        if head == tail {
            return None;
        }
        let index = head & self.ring.mask;
        // SAFETY: slot was published before tail advanced and cannot be
        // overwritten until this consumer advances head.
        Some(unsafe { *self.ring.slots.get_unchecked(index).get() })
    }

    /// Remove and return the oldest packet, advancing the monotonic head cursor.
    pub fn try_pop(&mut self) -> Option<RawMidiPacket> {
        let head = self.ring.head.0.load(Ordering::Relaxed);
        let tail = self.ring.tail.0.load(Ordering::Acquire);
        if head == tail {
            return None;
        }
        let index = head & self.ring.mask;
        // SAFETY: see `try_peek`; single consumer advances head monotonically.
        let packet = unsafe { *self.ring.slots.get_unchecked(index).get() };
        self.ring
            .head
            .0
            .store(head.wrapping_add(1), Ordering::Release);
        Some(packet)
    }
}

const DLL_ALPHA: f64 = 0.25;

// Opt-in phase / frequency loop. Times are nanoseconds. Both phase slew
// and frequency trim are bounded to 500 ppm between accepted anchors.
const MAX_TRIM: f64 = 500e-6;
const MAX_SPAN: i128 = 2_000_000_000;
const GATE_NS: f64 = 500_000.0;

#[derive(Clone, Copy, Debug, Default)]
struct Drift {
    last: (u64, u64),
    slope: f64,
    pending: Option<(u64, u64)>,
}

impl Drift {
    fn predict(&self, timestamp: u64) -> f64 {
        let dt = timestamp as i128 - self.last.0 as i128;
        dt.clamp(-MAX_SPAN, MAX_SPAN) as f64 * self.slope
    }

    // A pair of plausible, increasing anchors confirms a discontinuity.
    // Epoch subtraction stays wide. A duplicate cannot confirm a reset.
    fn consistent(old: (u64, u64), new: (u64, u64)) -> bool {
        let dt = new.0 as i128 - old.0 as i128;
        let host = new.1 as i128 - old.1 as i128;
        dt > 0 && host > 0 && (host - dt).abs() as f64 <= GATE_NS + MAX_TRIM * dt as f64
    }
}

/// Outcome of a paired clock measurement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockObservation {
    /// First anchor after construction or explicit reset.
    Locked,
    /// Offset and, if enabled, rate correction updated.
    Updated,
    /// Duplicate or unconfirmed discontinuity. Last valid mapping retained.
    Rejected,
    /// A pair confirmed a jump, or a long hiatus required a fresh anchor.
    Reacquired,
}

/// Smoothed delay-locked loop estimating `host_time_ns - hardware_time_ns`.
///
/// The full-magnitude epoch anchor is kept in `i128`; only the small residual
/// correction is filtered in `f64`, preserving nanosecond precision on real
/// monotonic clocks near `1_798_000_000_000_000_000 ns`.
#[derive(Clone, Copy, Debug)]
pub struct ClockOffsetEstimator {
    base_offset_ns: i128,
    residual_ns: f64,
    anchors: u64,
    drift: Option<Drift>,
}

impl ClockOffsetEstimator {
    pub fn new(initial_offset_ns: i64) -> Self {
        Self {
            base_offset_ns: initial_offset_ns as i128,
            residual_ns: 0.0,
            anchors: 0,
            drift: None,
        }
    }

    pub fn set_offset_ns(&mut self, offset_ns: i64) {
        self.base_offset_ns = offset_ns as i128;
        self.residual_ns = 0.0;
        self.anchors = 0;
        if self.drift.is_some() {
            self.drift = Some(Drift::default());
        }
    }

    pub fn offset_ns_i128(&self) -> i128 {
        self.base_offset_ns + self.residual_ns.round() as i128
    }

    pub fn offset_ns(&self) -> i64 {
        self.offset_ns_i128()
            .clamp(i64::MIN as i128, i64::MAX as i128) as i64
    }

    pub fn offset_ns_f64(&self) -> f64 {
        self.base_offset_ns as f64 + self.residual_ns
    }

    pub fn anchors(&self) -> u64 {
        self.anchors
    }

    /// Opt into an affine timestamp mapping. Re-lock on the next paired
    /// observation. Intended for independent timestamp epochs with ordered
    /// observations roughly 10 ms to 1 s apart. This only maps timestamps.
    /// The default estimator remains offset-only for same-clock backends.
    pub fn with_drift_tracking(mut self) -> Self {
        self.drift = Some(Drift::default());
        self.anchors = 0;
        self
    }

    /// Signed rate adjustment *added* to the hardware clock in ppm.
    /// A fast device needs a negative correction. No slope is available
    /// before two accepted anchors or when tracking is disabled.
    pub fn rate_correction_ppm(&self) -> Option<f64> {
        self.drift
            .filter(|_| self.anchors >= 2)
            .map(|d| d.slope * 1e6)
    }

    /// Offset at a specific packet timestamp, including up to two seconds
    /// of rate prediction in either direction from the last accepted anchor.
    pub fn offset_at_ns(&self, timestamp: u64) -> i128 {
        let change = self.drift.map_or(0., |d| d.predict(timestamp));
        self.base_offset_ns + (self.residual_ns + change).round() as i128
    }

    /// Feed one hardware-clock timestamp paired with a host-clock timestamp.
    /// The first anchor locks directly in i128. The legacy path filters
    /// only the small residual and accepts every subsequent observation.
    pub fn observe(&mut self, hardware_timestamp_ns: u64, host_timestamp_ns: u64) {
        self.observe_checked(hardware_timestamp_ns, host_timestamp_ns);
    }

    /// Return the tracking outcome. The optional alpha-beta loop uses the
    /// elapsed hardware time for rate updates and filters timing noise in
    /// the offset separately. A single large jump cannot move an active
    /// mapping. A second consistent pair re-locks immediately. After a known
    /// disconnect call [Self::set_offset_ns] to invalidate the old epoch.
    pub fn observe_checked(&mut self, hw: u64, host: u64) -> ClockObservation {
        let raw = host as i128 - hw as i128;
        let mut outcome = ClockObservation::Updated;
        let mut lock = self.anchors == 0;
        if let Some(d) = &mut self.drift {
            let dt = hw as i128 - d.last.0 as i128;
            let elapsed = dt as f64;
            let predicted = d.predict(hw);
            let error = (raw - self.base_offset_ns) as f64 - self.residual_ns - predicted;
            if !lock {
                if (hw, host) == d.last {
                    return ClockObservation::Rejected;
                }
                let plausible = if dt > MAX_SPAN {
                    Drift::consistent(d.last, (hw, host))
                } else {
                    dt > 0 && host > d.last.1 && error.abs() <= GATE_NS + 2. * MAX_TRIM * elapsed
                };
                if !plausible {
                    if !d
                        .pending
                        .is_some_and(|old| Drift::consistent(old, (hw, host)))
                    {
                        d.pending = Some((hw, host));
                        return ClockObservation::Rejected;
                    }
                    lock = true;
                } else if dt > MAX_SPAN {
                    lock = true;
                }
            }
            if lock {
                d.slope = 0.;
            } else {
                let limit = MAX_TRIM * elapsed;
                let correction = (0.45 * error).clamp(-limit, limit);
                let total = self.residual_ns + predicted + correction;
                self.base_offset_ns += total.trunc() as i128;
                self.residual_ns = total.fract();
                // Very short intervals have little frequency information.
                let beta = 0.09 / elapsed.max(10_000_000.);
                d.slope = (d.slope + beta * error).clamp(-MAX_TRIM, MAX_TRIM);
            }
            d.pending = None;
            d.last = (hw, host);
        } else if !lock {
            let residual = (raw - self.base_offset_ns) as f64;
            self.residual_ns += DLL_ALPHA * (residual - self.residual_ns);
        }
        if lock {
            outcome = if self.anchors == 0 {
                ClockObservation::Locked
            } else {
                ClockObservation::Reacquired
            };
            self.anchors = 0;
            self.base_offset_ns = raw;
            self.residual_ns = 0.;
        }
        self.anchors = self.anchors.saturating_add(1);
        outcome
    }
}

fn ns_to_frames_round(relative_ns: i128, sample_rate: u32) -> i128 {
    let numerator = relative_ns * sample_rate as i128;
    let denominator = 1_000_000_000i128;
    if numerator >= 0 {
        (numerator + denominator / 2) / denominator
    } else {
        -((-numerator + denominator / 2) / denominator)
    }
}

/// Converts hardware-timestamped MIDI packets into sample-offset
/// [`TimedEvent`]s and owns note/pedal state for hot-plug safety.
pub struct MidiBlockAligner {
    sample_rate: u32,
    target_node: NodeId,
    clock: ClockOffsetEstimator,
    active_notes: [u128; 16],
    sustain_held: u16,
}

impl MidiBlockAligner {
    pub fn new(sample_rate: u32, target_node: NodeId) -> Self {
        Self {
            sample_rate: sample_rate.max(1),
            target_node,
            clock: ClockOffsetEstimator::new(0),
            active_notes: [0; 16],
            sustain_held: 0,
        }
    }

    pub fn with_clock_offset_ns(mut self, offset_ns: i64) -> Self {
        self.clock.set_offset_ns(offset_ns);
        self
    }

    /// Enable rate prediction for an independent, timestamped MIDI device.
    /// Supply paired observations via [Self::calibrate_clock]. Leave this
    /// off for the midir backend, which timestamps on the host clock.
    pub fn with_clock_drift_tracking(mut self) -> Self {
        self.clock = self.clock.with_drift_tracking();
        self
    }

    /// Feed an anchor and report whether the mapping changed.
    pub fn calibrate_clock_checked(
        &mut self,
        hardware_timestamp_ns: u64,
        host_timestamp_ns: u64,
    ) -> ClockObservation {
        self.clock
            .observe_checked(hardware_timestamp_ns, host_timestamp_ns)
    }

    pub fn set_clock_offset_ns(&mut self, offset_ns: i64) {
        self.clock.set_offset_ns(offset_ns);
    }

    pub fn clock_offset_ns(&self) -> i64 {
        self.clock.offset_ns()
    }

    pub fn calibrate_clock(&mut self, hardware_timestamp_ns: u64, host_timestamp_ns: u64) {
        self.clock.observe(hardware_timestamp_ns, host_timestamp_ns);
    }

    pub fn clock_estimator(&self) -> &ClockOffsetEstimator {
        &self.clock
    }

    pub fn target_node(&self) -> NodeId {
        self.target_node
    }

    pub fn held_note_count(&self) -> u32 {
        self.active_notes.iter().map(|bits| bits.count_ones()).sum()
    }

    pub fn sustain_held(&self) -> u16 {
        self.sustain_held
    }

    fn relative_ns_for_timestamp(&self, hardware_timestamp_ns: u64, block_start_ns: u64) -> i128 {
        let host_timestamp_ns =
            hardware_timestamp_ns as i128 + self.clock.offset_at_ns(hardware_timestamp_ns);
        host_timestamp_ns - block_start_ns as i128
    }

    fn set_note_held(&mut self, channel: u8, note: u8) {
        if channel < 16 && note < 128 {
            self.active_notes[channel as usize] |= 1u128 << note;
        }
    }

    fn clear_note_held(&mut self, channel: u8, note: u8) {
        if channel < 16 && note < 128 {
            self.active_notes[channel as usize] &= !(1u128 << note);
        }
    }

    /// Drain all packets that belong to the current block into `out`, returning
    /// the number of events written. Packets scheduled past `block_frames` are
    /// left at the head of the peekable queue for the next block, unless their
    /// timestamp is absurdly far in the future (`> block_end + 5s`), in which
    /// case the corrupted packet is dropped so it cannot head-of-line block
    /// valid events. Late packets clamp to offset `0`.
    pub fn drain_into_block(
        &mut self,
        consumer: &mut MidiInputConsumer,
        block_start_ns: u64,
        block_frames: usize,
        out: &mut [TimedEvent],
    ) -> usize {
        self.drain_lane::<_, false>(
            consumer,
            block_start_ns,
            block_frames,
            out,
            Self::decode_packet,
            |event| event.offset,
        )
    }

    /// Align a dedicated transport lane without modifying note ownership.
    /// Equal-offset messages retain wire order (e.g. SPP then Continue).
    pub fn drain_transport_into_block(
        &mut self,
        consumer: &mut MidiInputConsumer,
        block_start_ns: u64,
        block_frames: usize,
        out: &mut [TimedMidiTransport],
    ) -> usize {
        self.drain_lane::<_, true>(
            consumer,
            block_start_ns,
            block_frames,
            out,
            |_, packet, offset| {
                Some(TimedMidiTransport {
                    offset,
                    timestamp_ns: packet.timestamp_ns,
                    kind: MidiTransport::decode(packet)?,
                })
            },
            |event| event.offset,
        )
    }

    fn drain_lane<T, const TRANSPORT: bool>(
        &mut self,
        consumer: &mut MidiInputConsumer,
        block_start_ns: u64,
        block_frames: usize,
        out: &mut [T],
        decode: fn(&mut Self, RawMidiPacket, usize) -> Option<T>,
        offset_of: fn(&T) -> usize,
    ) -> usize {
        const MAX_FUTURE_SCHEDULE_NS: i128 = 5_000_000_000;
        if block_frames == 0 || out.is_empty() {
            return 0;
        }
        let block_duration_ns =
            (block_frames as i128).saturating_mul(1_000_000_000i128) / (self.sample_rate as i128);
        let max_future_ns = block_duration_ns.saturating_add(MAX_FUTURE_SCHEDULE_NS);
        let mut written = 0usize;
        // One finite snapshot bounds work even while malformed input arrives.
        for _ in 0..consumer.len() {
            if written == out.len() {
                break;
            }
            let Some(packet) = consumer.try_peek() else {
                break;
            };
            let relative_ns = self.relative_ns_for_timestamp(packet.timestamp_ns, block_start_ns);
            // The legacy channel-only queue can still receive system traffic.
            // Ignore it before checking deadlines to avoid starving notes.
            if (!TRANSPORT && packet.bytes[0] >= 0xf0) || relative_ns > max_future_ns {
                consumer.try_pop();
                continue;
            }
            let frame_offset = ns_to_frames_round(relative_ns, self.sample_rate);
            if frame_offset >= block_frames as i128 {
                break;
            }
            let offset = frame_offset.max(0) as usize;
            if consumer.try_pop().is_none() {
                break;
            }
            if let Some(event) = decode(self, packet, offset) {
                out[written] = event;
                written += 1;
            }
        }
        for index in 1..written {
            let mut cursor = index;
            while cursor > 0 && offset_of(&out[cursor - 1]) > offset_of(&out[cursor]) {
                out.swap(cursor - 1, cursor);
                cursor -= 1;
            }
        }
        written
    }

    fn decode_packet(&mut self, packet: RawMidiPacket, offset: usize) -> Option<TimedEvent> {
        let len = (packet.len as usize).min(3);
        if len == 0 {
            return None;
        }
        let bytes = packet.bytes;
        let status = bytes[0];
        if !(0x80..0xF0).contains(&status) {
            return None;
        }
        let channel = status & 0x0F;
        let kind = match status & 0xF0 {
            0x80 => {
                if len < 3 || bytes[1] >= 0x80 || bytes[2] >= 0x80 {
                    return None;
                }
                let note = bytes[1];
                self.clear_note_held(channel, note);
                EventKind::NoteOff { channel, note }
            }
            0x90 => {
                if len < 3 || bytes[1] >= 0x80 || bytes[2] >= 0x80 {
                    return None;
                }
                let note = bytes[1];
                let velocity = bytes[2];
                if velocity == 0 {
                    self.clear_note_held(channel, note);
                    EventKind::NoteOff { channel, note }
                } else {
                    self.set_note_held(channel, note);
                    EventKind::NoteOn {
                        channel,
                        note,
                        velocity,
                    }
                }
            }
            0xA0 => {
                if len < 3 || bytes[1] >= 0x80 || bytes[2] >= 0x80 {
                    return None;
                }
                EventKind::PolyPressure {
                    channel,
                    note: bytes[1],
                    pressure: bytes[2],
                }
            }
            0xB0 => {
                if len < 3 || bytes[1] >= 0x80 || bytes[2] >= 0x80 {
                    return None;
                }
                let controller = bytes[1];
                let value = bytes[2];
                if controller == 64 {
                    if value >= 64 {
                        self.sustain_held |= 1u16 << channel;
                    } else {
                        self.sustain_held &= !(1u16 << channel);
                    }
                }
                if controller == 120 || controller == 123 {
                    self.active_notes[channel as usize] = 0;
                }
                if controller == 120 || controller == 121 {
                    self.sustain_held &= !(1u16 << channel);
                }
                EventKind::ControlChange {
                    channel,
                    controller,
                    value,
                }
            }
            0xD0 => {
                if len < 2 || bytes[1] >= 0x80 {
                    return None;
                }
                EventKind::ChannelPressure {
                    channel,
                    pressure: bytes[1],
                }
            }
            0xE0 => {
                if len < 3 || bytes[1] >= 0x80 || bytes[2] >= 0x80 {
                    return None;
                }
                let value = bytes[1] as u16 | ((bytes[2] as u16) << 7);
                EventKind::PitchBend { channel, value }
            }
            _ => return None,
        };
        Some(TimedEvent {
            offset,
            node: self.target_node,
            kind,
        })
    }

    /// Synthesize immediate `NoteOff` events for every held note and `CC 64=0`
    /// for every held sustain pedal, clearing ownership as events are written.
    /// Returns the number of events written.
    pub fn on_device_disconnected(&mut self, out: &mut [TimedEvent]) -> usize {
        let mut written = 0usize;
        for channel in 0..16usize {
            loop {
                let bits = self.active_notes[channel];
                if bits == 0 {
                    break;
                }
                if written >= out.len() {
                    return written;
                }
                let note = bits.trailing_zeros() as u8;
                self.active_notes[channel] &= !(1u128 << note);
                out[written] = TimedEvent {
                    offset: 0,
                    node: self.target_node,
                    kind: EventKind::NoteOff {
                        channel: channel as u8,
                        note,
                    },
                };
                written += 1;
            }
        }
        for channel in 0..16usize {
            let mask = 1u16 << channel;
            if self.sustain_held & mask != 0 {
                if written >= out.len() {
                    return written;
                }
                self.sustain_held &= !mask;
                out[written] = TimedEvent {
                    offset: 0,
                    node: self.target_node,
                    kind: EventKind::ControlChange {
                        channel: channel as u8,
                        controller: 64,
                        value: 0,
                    },
                };
                written += 1;
            }
        }
        written
    }
}
