//! Modern synthesis DSP pack for Manifold.
//!
//! Exports composable synthesis generators through the `manifold-node-v1`
//! dynamic module ABI (`manifold-synth.wasm`) and also exposes the raw DSP
//! structs for static linking into native CLAP/VST3/host builds.

pub mod bowed_string;
pub mod chaos_osc;
pub mod fm_operator;
pub mod membrane_drum;
pub mod mseg;
pub mod plucked_string;
pub mod wavetable_osc;

pub mod pack;
pub use pack::register_all;
