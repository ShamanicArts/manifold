//! Real-time neural audio DSP pack for Manifold.
//!
//! Exports real-time-safe neural audio processors through the `manifold-node-v1`
//! dynamic module ABI (`manifold-neural.wasm`) and exposes the underlying DSP
//! types and factories for static linking into native CLAP/VST3/AUv3/host builds.

pub mod amp;
pub mod classifier;
pub mod ddsp;
pub mod fft_mini;
pub mod mlp;
pub mod pack;
pub mod starter_weights;

pub use amp::NeuralAmp;
pub use classifier::{NeuralClassifierFactory, NeuralClassifierNode, neural_classifier_factory};
pub use ddsp::{DdspVoiceFactory, DdspVoiceNode, ddsp_voice_factory};
pub use mlp::NeuralMlp;
pub use pack::{neural_amp_factory, neural_mlp_factory, register_all};
