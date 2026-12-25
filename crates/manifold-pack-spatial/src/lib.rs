//! Spatial audio and First-Order Ambisonics (ACN/SN3D) DSP pack for Manifold.
//!
//! Exports 7 real-time-safe spatial nodes through the `manifold-node-v1`
//! dynamic module ABI (`manifold-spatial.wasm`) and exposes the raw DSP
//! structs for static linking into native CLAP/VST3/AUv3/host builds.

pub mod emitters;
pub mod foa_binaural;
pub mod foa_decoder;
pub mod foa_encoder;
pub mod foa_mixer;
pub mod foa_reverb;
pub mod foa_rotator;
pub mod measured;
pub mod spatial_panner;
#[cfg(all(feature = "module", target_arch = "wasm32"))]
mod warm;

pub mod pack;
pub use pack::register_all;
