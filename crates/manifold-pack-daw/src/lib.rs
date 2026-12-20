//! DAW, timeline, arrangement, mixing, and broadcast metering pack for Manifold.
//!
//! Exports 7 real-time-safe DAW primitives through `manifold-node-v1`
//! (`manifold-daw.wasm`) and exposes raw DSP structs for native hosts.

pub mod automation_lane;
pub mod bus_mixer;
pub mod channel_strip;
pub mod clip_player;
pub mod crossfade_router;
pub mod loudness_meter;
pub mod midi_clip;
#[cfg(all(feature = "module", target_arch = "wasm32"))]
mod warm;

pub mod pack;
pub use pack::register_all;
