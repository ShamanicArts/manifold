//! Sampler DSP pack for Manifold: prepared sample regions, the polyphonic
//! sample instrument and offline sample analysis.
//!
//! `manifold-core` re-exports these modules at their historical paths. They are
//! linked into the lean `manifold.wasm` because its bounded sample-transfer ABI
//! (`manifold_sample_*`) and the voice bank own prepared regions directly; new
//! stateful nodes should take PCM through `CustomNode::receive_resource`
//! instead of growing that ABI.

pub mod sample_analysis;
pub mod sample_instrument;
pub mod sample_region;
