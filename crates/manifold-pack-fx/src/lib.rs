//! Modular FX DSP pack for Manifold.
//!
//! Exports the pure audio FX nodes through the `manifold-node-v1` dynamic module
//! ABI (`manifold-fx.wasm`) and also exposes the raw DSP structs for static
//! linking into native CLAP/VST3/host builds.

pub mod adaa;
pub mod allpass;
pub mod analog_filter;
pub mod biquad;
pub mod bitcrusher;
pub mod chorus;
pub mod comb;
pub mod compressor;
pub mod convolver;
pub mod delay_tap;
pub mod diffuser;
pub mod distortion;
pub mod early_reflections;
pub mod fdn_tank;
pub mod formant_filter;
pub mod frequency_shift;
pub mod gain_computer;
pub mod hilbert;
pub mod limiter;
pub mod micro_looper;
pub mod mid_side;
pub mod mod_delay;
pub mod modal_bank;
pub mod multiband_dynamics;
pub mod multiband_split;
pub mod multitap_delay;
pub mod noise_gate;
pub mod phaser;
pub mod pitch_shifter;
pub mod resonator;
pub mod reverb;
pub mod reverse_delay;
pub mod ring;
pub mod shimmer;
pub mod splicer;
pub mod stereo_delay;
pub mod stereo_detector;
pub mod stereo_widener;
pub mod stutter;
pub mod tail;
pub mod tank;
pub mod time_shaper;
pub mod transient_shaper;
pub mod wavefolder;
pub mod waveshaper;

pub mod pack;
#[cfg(not(target_arch = "wasm32"))]
pub mod presentation;
pub use pack::register_all;
