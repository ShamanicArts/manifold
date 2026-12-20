//! Looper DSP pack for Manifold: retrospective/loop capture rings, loop layers,
//! transport and record-mode control nodes, capture timing, and their
//! `manifold-node-v1` dynamic `.wasm` pack (`packs/manifold-looper.wasm`).

pub mod capture_timing;
pub mod loop_capture;
pub mod loop_layer;
pub mod looper_control;
pub mod pack;
#[cfg(all(feature = "module", target_arch = "wasm32"))]
mod warm;
