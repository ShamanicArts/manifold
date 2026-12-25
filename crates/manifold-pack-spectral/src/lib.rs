//! Spectral / additive DSP pack for Manifold.
//!
//! Owns the phase vocoder, granulator, sine bank, partial and temporal
//! resynthesis kernels, spectral targets, FFT/spectrum analysis and the EQ
//! family. `manifold-core` links these modules statically (its voice bank and
//! partial host ABIs depend on the additive engine); the pure audio nodes are
//! additionally exported through the `manifold-node-v1` ABI as
//! `manifold-spectral.wasm` so the lean core `manifold.wasm` can omit them.

pub mod eq8;
pub mod fft_spectrum;
pub mod granulator;
pub mod harmonic_fm_shifter;
pub mod partial_nodes;
pub mod phase_vocoder;
pub mod pitch_detector;
pub mod pitch_sync_mangler;
pub mod sine_bank;
pub mod spectral_features;
pub mod spectral_freeze;
pub mod spectral_mask;
pub mod spectral_smear;
pub mod spectral_targets;
pub mod spectrum_analyzer;
pub mod stereo_fft;
pub mod temporal_partials;
pub mod three_band_eq;
pub mod vocoder;
#[cfg(all(feature = "module", target_arch = "wasm32"))]
pub(crate) mod warm;

pub mod pack;
#[cfg(not(target_arch = "wasm32"))]
pub mod presentation;
pub use pack::register_all;
