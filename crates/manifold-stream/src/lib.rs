//! MIT-clean, opt-in streaming audio I/O for Manifold.
//!
//! This crate depends only on `std` (plus the lightweight `manifold-node` contract
//! crate) and keeps all file I/O, allocation, and locking off the real-time audio
//! thread. Audio-thread handles use preallocated lock-free rings or paged playback.

pub mod backend;
pub mod nodes;
pub mod pages;
pub mod peaks;
pub mod playback;
pub mod record;
pub mod ring;
pub mod warp;
pub mod wav;
pub mod worker;

pub use backend::StreamError;
pub use backend::StreamFormat;
pub use backend::StreamReadBackend;
pub use backend::StreamReadBackend as StreamBackend;
pub use backend::StreamWriteBackend;
pub use nodes::{
    CMD_SEEK, CMD_SET_LOOP_RANGE, STREAM_PLAYER_TYPE_ID, STREAM_RECORDER_TYPE_ID,
    StreamPlayerFactory, StreamPlayerNode, StreamPlayerSource, StreamRecorderFactory,
    StreamRecorderNode, register_stream_nodes, register_stream_player, register_stream_recorder,
};
pub use pages::{PageConfig, PageCursor, PageRead, PagedPlayback};
pub use peaks::{PEAK_LOD_FACTOR, PEAK_LOD_LEVELS, PeakBin, PeakSummary, StreamingPeakCache};
pub use playback::{LoopPlaybackConfig, LoopedPlaybackStream};
pub use record::{
    MultiTrackRecordHandle, MultiTrackRecorder, MultiTrackRecordingSession, PeakCacheHandle,
    PeakingWriteBackend, RecordedTrackSummary,
};
pub use ring::{AudioRingBuffer, AudioRingConsumer, AudioRingProducer};
pub use warp::{
    PagedWarp, WSOLA_HOP_FRAMES, WSOLA_SEARCH_RADIUS, WSOLA_WINDOW_FRAMES, WarpEngine, WarpError,
    WarpMap, WarpMarker, WarpMode, WarpRead,
};
pub use wav::{WavReader, WavSampleFormat, WavWriter};
pub use worker::{
    PlaybackStream, RecordGap, RecordStream, RecordSummary, StreamIoConfig, StreamIoWorker,
};
