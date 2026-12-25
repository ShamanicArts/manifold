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
#[cfg(feature = "cpal-backend")]
pub mod cpal_backend;
pub mod latency_ping;
pub mod midi;
pub mod midi_transport;
#[cfg(feature = "midir-backend")]
pub mod midir_backend;
pub mod presentation;

pub use audio::{
    AudioCallback, AudioDeviceDirection, AudioDeviceInfo, AudioIoBackend, AudioIoError,
    AudioStreamConfig, AudioStreamHandle, IoTelemetrySnapshot, LoopbackAudioBackend,
    MAX_LOOPBACK_DELAY_FRAMES, XrunInjection,
};
#[cfg(feature = "cpal-backend")]
pub use cpal_backend::{CpalAudioBackend, CpalAudioStream};
pub use latency_ping::{DuplexLatencyPing, PROBE_LEN, PingResult, RecordingOffsetCompensator};
pub use midi::{
    ClockObservation, ClockOffsetEstimator, MAX_DEVICE_DISCONNECT_EVENTS, MidiBlockAligner,
    MidiHotPlugEvent, MidiInputConsumer, MidiInputProducer, MidiInputQueue, MidiIoBackend,
    MidiIoError, MidiPortInfo, MidiPortRegistry, RawMidiPacket,
};
#[cfg(feature = "midir-backend")]
pub use midir_backend::MidirMidiBackend;
