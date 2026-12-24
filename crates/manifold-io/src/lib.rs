//! Opt-in, MIT-clean host I/O ports for Manifold.
//!
//! This crate deliberately has zero mandatory OS C-library or external crate
//! dependencies. Platform drivers plug into the [`audio::AudioIoBackend`] and
//! [`midi::MidiIoBackend`] ports; deterministic loopback/registry backends make
//! every path testable on any host.
//!
//! Real-time callback paths in [`audio`], [`midi`], and [`latency_ping`]
//! perform no heap allocation, no locking, and no panics.

pub mod audio;
pub mod latency_ping;
pub mod midi;

pub use audio::{
    AudioCallback, AudioDeviceDirection, AudioDeviceInfo, AudioIoBackend, AudioIoError,
    AudioStreamConfig, AudioStreamHandle, IoTelemetrySnapshot, LoopbackAudioBackend,
    MAX_LOOPBACK_DELAY_FRAMES, XrunInjection,
};
pub use latency_ping::{DuplexLatencyPing, PROBE_LEN, PingResult, RecordingOffsetCompensator};
pub use midi::{
    ClockOffsetEstimator, MAX_DEVICE_DISCONNECT_EVENTS, MidiBlockAligner, MidiHotPlugEvent,
    MidiInputConsumer, MidiInputProducer, MidiInputQueue, MidiIoBackend, MidiIoError, MidiPortInfo,
    MidiPortRegistry, RawMidiPacket,
};
