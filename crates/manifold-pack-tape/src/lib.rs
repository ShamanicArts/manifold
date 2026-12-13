//! M-201 TapeDeck pack for Manifold.
//!
//! - [`tape_deck`]: the multi-track tape deck (retrospective capture, bar
//!   commits, shuffle matrix, scrub). `manifold-core` re-exports it under its
//!   `pack-tape` feature for native/M-201 hosts.
//! - [`node`]: a `manifold/tape-deck` [`manifold_node::CustomNode`] that runs
//!   the deck inside any Manifold graph; reels arrive through the typed
//!   resource port and transport actions through `apply_command`.
//! - `abi` (feature `module`): the standalone `manifold-tape.wasm` exports
//!   (`manifold_tape_*`) that previously lived in core `manifold.wasm`.

pub mod node;
pub mod tape_deck;

#[cfg(feature = "module")]
pub mod abi;

pub use node::{register_all, tape_deck_factory};

#[cfg(feature = "module")]
manifold_node::export_node_module!(tape_deck_factory);
