//! M-201 TapeDeck pack for Manifold.
//!
//! - [`tape_deck`]: the multi-track tape deck (retrospective capture, bar
//!   commits, shuffle matrix, scrub).
//! - [`node`]: a `manifold/tape-deck` [`manifold_node::CustomNode`] that runs
//!   the deck inside any Manifold graph; reels arrive through the typed
//!   resource port and transport actions through `apply_command`.

pub mod node;
pub mod tape_deck;
#[cfg(all(feature = "module", target_arch = "wasm32"))]
mod warm;

pub use node::{register_all, tape_deck_factory};

#[cfg(all(feature = "module", target_arch = "wasm32"))]
manifold_node::export_node_module!(crate::warm::warm(tape_deck_factory));

#[cfg(all(feature = "module", not(target_arch = "wasm32")))]
manifold_node::export_node_module!(tape_deck_factory);
