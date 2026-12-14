//! M-201 TapeDeck pack for Manifold.
//!
//! - [`tape_deck`]: the multi-track tape deck (retrospective capture, bar
//!   commits, shuffle matrix, scrub).
//! - [`node`]: a `manifold/tape-deck` [`manifold_node::CustomNode`] that runs
//!   the deck inside any Manifold graph; reels arrive through the typed
//!   resource port and transport actions through `apply_command`.

pub mod node;
pub mod tape_deck;

pub use node::{register_all, tape_deck_factory};

#[cfg(feature = "module")]
manifold_node::export_node_module!(tape_deck_factory);
