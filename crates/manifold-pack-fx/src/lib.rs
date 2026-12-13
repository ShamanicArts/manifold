//! Modular FX DSP pack for Manifold.
//!
//! Exports 22 pure audio FX nodes through the `manifold-node-v1` dynamic module
//! ABI (`manifold-fx.wasm`) and also exposes the raw DSP structs for static
//! linking into native CLAP/VST3/host builds.

pub mod allpass;
pub mod bitcrusher;
pub mod chorus;
pub mod comb;
pub mod compressor;
pub mod distortion;
pub mod formant_filter;
pub mod frequency_shift;
pub mod fx_routing;
pub mod limiter;
pub mod mid_side;
pub mod multitap_delay;
pub mod phaser;
pub mod pitch_shifter;
pub mod resonator;
pub mod reverb;
pub mod reverse_delay;
pub mod shimmer;
pub mod stereo_delay;
pub mod stereo_widener;
pub mod stutter;
pub mod transient_shaper;
pub mod waveshaper;

pub mod pack;
pub use pack::register_all;
