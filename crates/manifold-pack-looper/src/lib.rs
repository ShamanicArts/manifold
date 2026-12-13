//! Looper DSP pack for Manifold: retrospective/loop capture rings, loop layers,
//! transport and record-mode control nodes, and capture timing.
//!
//! `manifold-core` re-exports these modules at their historical paths. They are
//! linked into the lean `manifold.wasm` because its capture staging/publish ABI
//! (`manifold_capture_*`) drives the capture kernels directly.

pub mod capture_timing;
pub mod loop_capture;
pub mod loop_layer;
pub mod looper_control;
