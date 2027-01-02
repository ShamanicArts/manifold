//! `manifold-neural-rt`: pure-Rust, MIT-clean, zero-allocation real-time neural audio
//! inference engine for native and WebAssembly hosts.
//!
//! Supports NAM v0.5–v0.7 (`WaveNet`, `LSTM`, `Linear`), AIDA-X / RTNeural Keras (`.aidax`),
//! GuitarML Proteus (`.json`), MLP / SIREN, and the `no_std`-compatible `MFNN` v1 binary codec.

#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub mod conv1d;
pub mod gemm;
pub mod layers;
pub mod loaders;
pub mod math;
pub mod resampler;
pub mod swap;

pub use conv1d::{CausalConv1d, Conv1dRingBuffer, Conv1x1, DEFAULT_MAX_BLOCK, FilmLayer};
pub use gemm::{
    PackedMatrix, gemm_4x8_add, gemv_1x8_add, matmul_block, matmul_block_add, matvec, matvec_add,
};
pub use layers::{
    DenseLayer, GatingMode, GruLayer, GruModel, LinearFirModel, LstmLayer, LstmModel, MlpModel,
    ModelMetadata, NeuralEffectModel, WaveNetLayer, WaveNetLayerArray, WaveNetLayerFilms,
    WaveNetModel, WaveNetPostHead,
};
#[cfg(feature = "json")]
pub use loaders::load_json_model;
pub use loaders::{
    LoadError, MFNN_MAGIC, MfnnBlob, MfnnKind, decode_mfnn, decode_mfnn_blob, encode_mfnn,
    encode_mfnn_blob,
};
pub use math::{
    Activation, exp_sigmoid_f32, fast_exp_f32, fast_sigmoid_f32, fast_sin_f32, fast_tanh_f32,
    flush_subnormal_f32, flush_subnormal_slice, nam_fast_tanh_f32, sanitize_input_f32, silu_f32,
};
pub use resampler::{BlockResampler, RESAMPLER_PHASES, RESAMPLER_TAPS};
pub use swap::{ModelSlot, RETIRE_QUEUE_CAPACITY, RetireQueue};
