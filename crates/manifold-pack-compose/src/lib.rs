//! Algorithmic, generative, harmonic, and microtonal composition pack for Manifold.
//!
//! Exports 6 real-time-safe MIDI + CV composition primitives through
//! `manifold-node-v1` (`manifold-compose.wasm`) and exposes raw structs for native hosts.

mod attack_gate;
pub use attack_gate::AttackGate;

pub mod chord_engine;
pub mod euclidean_seq;
pub mod markov_melody;
pub mod microtonal_mapper;
pub mod scales;
pub mod step_sequencer;
pub mod turing_machine;
#[cfg(all(feature = "module", target_arch = "wasm32"))]
mod warm;

pub mod pack;
pub use pack::register_all;

mod event_counter;
pub use event_counter::EventCounter;
