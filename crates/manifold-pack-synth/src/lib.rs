//! Modern synthesis DSP pack for Manifold.
//!
//! Exports composable synthesis generators through the `manifold-node-v1`
//! dynamic module ABI (`manifold-synth.wasm`) and also exposes the raw DSP
//! structs for static linking into native CLAP/VST3/host builds.

pub mod bowed_string;
pub mod chaos_osc;
pub mod cv_quantizer;
pub mod fm_operator;
pub mod hammer_bank;
pub mod membrane_drum;
pub mod mod_matrix;
pub mod mseg;
pub mod plucked_string;
pub mod quadrature_osc;
pub mod schmitt_trigger;
pub mod through_zero_osc;
mod vented_reed;
#[cfg(all(feature = "module", target_arch = "wasm32"))]
pub(crate) mod warm;
pub mod wavetable_osc;

pub mod pack;
#[cfg(not(target_arch = "wasm32"))]
pub mod presentation;
pub use pack::register_all;
