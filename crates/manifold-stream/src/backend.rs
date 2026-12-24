//! Port traits and shared types for streaming audio backends.

use std::fmt;
use std::io;

/// Immutable description of a linear PCM/float audio stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamFormat {
    pub sample_rate: u32,
    pub channels: u16,
    pub total_frames: u64,
    pub bits_per_sample: u16,
}

impl StreamFormat {
    /// Total interleaved samples implied by `frames`, or `None` on overflow.
    pub fn samples_for_frames(&self, frames: usize) -> Option<usize> {
        frames.checked_mul(usize::from(self.channels))
    }
}

/// Errors returned by stream backends, rings, and the I/O worker.
#[derive(Debug)]
pub enum StreamError {
    Io(io::Error),
    InvalidFormat(String),
    UnsupportedFormat(String),
    ChannelMismatch,
    Closed,
    BudgetExceeded,
}

impl fmt::Display for StreamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "stream I/O error: {err}"),
            Self::InvalidFormat(message) => write!(f, "invalid stream format: {message}"),
            Self::UnsupportedFormat(message) => write!(f, "unsupported stream format: {message}"),
            Self::ChannelMismatch => write!(f, "channel count does not match the stream format"),
            Self::Closed => write!(f, "stream is closed"),
            Self::BudgetExceeded => write!(f, "stream memory budget exceeded"),
        }
    }
}

impl std::error::Error for StreamError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for StreamError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

/// Off-audio source of interleaved frames that supports sample-accurate random reads.
///
/// The worker invokes these methods from its dedicated I/O thread, never from the
/// real-time audio thread.
pub trait StreamReadBackend: Send + 'static {
    fn format(&self) -> StreamFormat;

    /// Reads up to `out.len() / channels` frames beginning at `start_frame`.
    ///
    /// Returns the number of frames actually read (`0` at or beyond EOF). `out`
    /// must hold at least `frames * channels` samples for the frames requested.
    fn read_interleaved(&mut self, start_frame: u64, out: &mut [f32])
    -> Result<usize, StreamError>;
}

/// Off-audio sink for interleaved frames.
pub trait StreamWriteBackend: Send + 'static {
    fn format(&self) -> StreamFormat;

    /// Appends interleaved samples, returning the number of frames written.
    fn write_interleaved(&mut self, interleaved: &[f32]) -> Result<usize, StreamError>;

    /// Pushes buffered samples to the underlying storage without finalizing the header.
    fn flush(&mut self) -> Result<(), StreamError>;

    /// Flushes storage and finalizes any header/trailer metadata.
    fn finalize(&mut self) -> Result<(), StreamError>;
}
