//! MIT-clean, opt-in streaming audio I/O for Manifold.
//!
//! This crate depends only on `std` (plus the lightweight `manifold-node` contract
//! crate) and keeps all file I/O, allocation, and locking off the real-time audio
//! thread. Audio-thread handles read/write preallocated lock-free SPSC rings.

pub mod backend;
pub mod ring;
pub mod wav;
pub mod worker;

pub use backend::StreamError;
pub use backend::StreamFormat;
pub use backend::StreamReadBackend;
pub use backend::StreamReadBackend as StreamBackend;
pub use backend::StreamWriteBackend;
pub use ring::{AudioRingBuffer, AudioRingConsumer, AudioRingProducer};
pub use wav::{WavReader, WavSampleFormat, WavWriter};
pub use worker::{PlaybackStream, RecordStream, StreamIoConfig, StreamIoWorker};
