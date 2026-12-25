//! Sampler DSP pack for Manifold: prepared sample regions, the polyphonic
//! sample instrument, offline sample analysis, and their `manifold-node-v1`
//! dynamic `.wasm` pack (`packs/manifold-sampler.wasm`).

pub mod pack;
mod region_router;
pub mod region_selector;
pub mod sample_analysis;
pub mod sample_instrument;
pub mod sample_region;
pub mod sample_slicer;
pub mod take_sequence;
#[cfg(all(feature = "module", target_arch = "wasm32"))]
mod warm;
