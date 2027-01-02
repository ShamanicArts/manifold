//! Stable graph ABI type codes and node construction, independent of host adapters.

use std::sync::Arc;

use crate::custom_node::{CustomNodeConfig, NodeRegistry};
use crate::graph::NodeKind;

/// Constructor metadata for the portable graph-workspace subset. Browser and Rust
/// authoring both consume this table; processing rules remain in `NodeKind`.
#[derive(Clone, Copy, Debug)]
pub struct WorkspaceType {
    pub id: &'static str,
    pub code: u32,
    pub a: f64,
    pub b: f64,
    pub arg_count: u8,
}

pub const WORKSPACE_TYPES: [WorkspaceType; 187] = [
    WorkspaceType {
        id: "wave-shaper",
        code: 37,
        a: 2.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "adsr",
        code: 12,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "input.raw",
        code: 0,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "input.sidechain",
        code: 65,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "output",
        code: 7,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "gain",
        code: 3,
        a: 0.7,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "fixed-gain",
        code: 67,
        a: 4.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "distortion",
        code: 17,
        a: 2.0,
        b: 0.7,
        arg_count: 2,
    },
    WorkspaceType {
        id: "svf",
        code: 6,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "modulated-svf",
        code: 16,
        a: 2000.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "eq8",
        code: 36,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "sum2",
        code: 4,
        a: 1.0,
        b: 1.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "mixer",
        code: 9,
        a: 32.0,
        b: 1.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "crossfader",
        code: 8,
        a: 0.0,
        b: 1.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "ring-modulator",
        code: 42,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "audio-fm",
        code: 71,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "audio-sync",
        code: 72,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "loop-capture",
        code: 20,
        a: 2.0,
        b: 1.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "retrospective-capture",
        code: 66,
        a: 30.0,
        b: 0.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "loop-layer",
        code: 74,
        a: 30.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "playback-gate",
        code: 75,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "transport-state",
        code: 76,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "record-state",
        code: 77,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "record-mode-policy",
        code: 78,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "musical-quantizer",
        code: 79,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "tempo-inference",
        code: 80,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "forward-commit-scheduler",
        code: 81,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "control-value",
        code: 82,
        a: 0.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "mid-side",
        code: 83,
        a: 0.0,
        b: 1.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "cv-math",
        code: 84,
        a: 0.0,
        b: 0.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "cv-curve",
        code: 85,
        a: 0.0,
        b: 1.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "cv-select",
        code: 86,
        a: 0.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "audio-switch",
        code: 87,
        a: 0.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "cv-convert",
        code: 88,
        a: 0.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "clock",
        code: 89,
        a: 120.0,
        b: 2.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "ramp",
        code: 90,
        a: 1000.0,
        b: 0.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "edge-detector",
        code: 91,
        a: 0.5,
        b: 0.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "signal-analysis",
        code: 92,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "comb",
        code: 93,
        a: 50.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "allpass",
        code: 94,
        a: 10.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "frequency-shift",
        code: 95,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "voice-allocator",
        code: 96,
        a: 8.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "cv-feedback",
        code: 97,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "partial-set",
        code: 98,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "partial-shape",
        code: 99,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "partial-drive",
        code: 100,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "partial-morph",
        code: 101,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "temporal-resynth",
        code: 102,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "keytrack",
        code: 103,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "pitch-motion",
        code: 104,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "midi-cc",
        code: 105,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "midi-bend",
        code: 106,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "control-input",
        code: 107,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "link-clock",
        code: 108,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "midi-switch",
        code: 109,
        a: 0.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "sine-bank",
        code: 61,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "oscillator",
        code: 11,
        a: 220.0,
        b: 0.4,
        arg_count: 2,
    },
    WorkspaceType {
        id: "extended-oscillator",
        code: 73,
        a: 220.0,
        b: 0.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "pulse-oscillator",
        code: 70,
        a: 220.0,
        b: 0.4,
        arg_count: 2,
    },
    WorkspaceType {
        id: "noise",
        code: 13,
        a: 0.08,
        b: 0.5,
        arg_count: 2,
    },
    WorkspaceType {
        id: "lfo",
        code: 14,
        a: 2.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "modulated-gain",
        code: 15,
        a: 0.5,
        b: 0.4,
        arg_count: 2,
    },
    WorkspaceType {
        id: "slew-control",
        code: 30,
        a: 16.0,
        b: 16.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "attenuverter-bias",
        code: 31,
        a: 1.0,
        b: 0.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "sample-hold",
        code: 32,
        a: 0.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "cv-mix",
        code: 33,
        a: 1.0,
        b: 0.5,
        arg_count: 2,
    },
    WorkspaceType {
        id: "cv-compare",
        code: 68,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "cv-range",
        code: 69,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "stereo-widener",
        code: 38,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "midi-input",
        code: 54,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "midi-transpose",
        code: 55,
        a: 0.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "voice-synth",
        code: 10,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "sample-instrument",
        code: 27,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "sample-region",
        code: 26,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "phase-vocoder",
        code: 62,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "granulator",
        code: 51,
        a: 0.0,
        b: 0.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "main-voice-bank",
        code: 64,
        a: 9.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "compressor",
        code: 24,
        a: 0.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "limiter",
        code: 25,
        a: 2.0,
        b: 1.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "stereo-delay",
        code: 18,
        a: 250.0,
        b: 375.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "phaser",
        code: 34,
        a: 0.4,
        b: 0.7,
        arg_count: 2,
    },
    WorkspaceType {
        id: "chorus",
        code: 35,
        a: 0.6,
        b: 0.45,
        arg_count: 2,
    },
    WorkspaceType {
        id: "reverb",
        code: 40,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "multitap-delay",
        code: 41,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "transient-shaper",
        code: 43,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "bit-crusher",
        code: 44,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "three-band-eq",
        code: 45,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "formant-filter",
        code: 46,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "resonator",
        code: 60,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "reverse-delay",
        code: 47,
        a: 0.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "stutter",
        code: 48,
        a: 0.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "pitch-shifter",
        code: 49,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "shimmer",
        code: 50,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "spectrum-analyzer",
        code: 21,
        a: 1.0,
        b: 0.85,
        arg_count: 2,
    },
    WorkspaceType {
        id: "fft-spectrum",
        code: 28,
        a: 0.45,
        b: -72.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "envelope-follower",
        code: 22,
        a: 10.0,
        b: 120.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "envelope-control",
        code: 23,
        a: 10.0,
        b: 120.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "midi-note-filter",
        code: 56,
        a: 36.0,
        b: 96.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "midi-scale-quantizer",
        code: 57,
        a: 0.0,
        b: 1.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "midi-velocity-mapper",
        code: 58,
        a: 1.0,
        b: 0.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "midi-arpeggiator",
        code: 59,
        a: 8.0,
        b: 0.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "constant",
        code: 2,
        a: 0.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "linear-blend",
        code: 5,
        a: 0.5,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "slew-audio",
        code: 29,
        a: 64.0,
        b: 64.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "phrase-gain",
        code: 63,
        a: 1.0,
        b: 0.2,
        arg_count: 2,
    },
    WorkspaceType {
        id: "dc-blocker",
        code: 110,
        a: 20.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "panner",
        code: 111,
        a: 0.0,
        b: 0.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "delay",
        code: 112,
        a: 200.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "ad-envelope",
        code: 113,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "noise-gate",
        code: 114,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "midi-output",
        code: 115,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "midi-merge",
        code: 116,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "midi-channel-split",
        code: 117,
        a: 0.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "midi-note-split",
        code: 118,
        a: 60.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "feedback-zone",
        code: 119,
        a: 2048.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "feedback-send",
        code: 120,
        a: 0.0,
        b: 2000.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "feedback-return",
        code: 121,
        a: 0.0,
        b: 2000.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "mod-delay",
        code: 122,
        a: 5000.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "diffuser",
        code: 123,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "early-reflections",
        code: 124,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "fdn-tank",
        code: 125,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "analog-filter",
        code: 126,
        a: 1.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "wavefolder",
        code: 127,
        a: 2.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "modal-bank",
        code: 128,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "wavetable-osc",
        code: 129,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "fm-operator",
        code: 130,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "audio-tap",
        code: 131,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "plucked-string",
        code: 132,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "mseg",
        code: 133,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "foa-encoder",
        code: 134,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "foa-rotator",
        code: 135,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "foa-binaural",
        code: 136,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "foa-decoder",
        code: 137,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "foa-mixer",
        code: 138,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "foa-reverb",
        code: 139,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "spatial-panner",
        code: 140,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "channel-strip",
        code: 141,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "bus-mixer",
        code: 142,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "clip-player",
        code: 143,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "midi-clip",
        code: 144,
        a: 2.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "automation-lane",
        code: 145,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "loudness-meter",
        code: 146,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "crossfade-router",
        code: 147,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "convolver",
        code: 148,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "multiband-dynamics",
        code: 149,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "vocoder",
        code: 150,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "bowed-string",
        code: 151,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "membrane-drum",
        code: 152,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "chaos-osc",
        code: 153,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "euclidean-seq",
        code: 154,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "step-sequencer",
        code: 155,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "turing-machine",
        code: 156,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "chord-engine",
        code: 157,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "markov-melody",
        code: 158,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "microtonal-mapper",
        code: 159,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "sample-slicer",
        code: 160,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "multiband-split",
        code: 161,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "time-shaper",
        code: 162,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "cv-quantizer",
        code: 163,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "pitch-detector",
        code: 164,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "pitch-sync-mangler",
        code: 165,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "harmonic-fm-shifter",
        code: 166,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "spectral-smear",
        code: 167,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "mod-matrix",
        code: 168,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "biquad",
        code: 169,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "gain-computer",
        code: 170,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "hilbert-transform",
        code: 171,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "quadrature-osc",
        code: 172,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "schmitt-trigger",
        code: 173,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    // Codes 174..=176 reserved for PR #53 (step-v2, event-counter, region-selector).
    WorkspaceType {
        id: "step-sequencer-v2",
        code: 174,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "event-counter",
        code: 175,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "region-selector",
        code: 176,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "delay-tap",
        code: 177,
        a: 2000.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "micro-looper",
        code: 178,
        a: 0.6,
        b: 0.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "spectral-freeze",
        code: 179,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "through-zero-osc",
        code: 190,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "hammer-bank",
        code: 191,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "scanned-bank",
        code: 192,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "vented-reed",
        code: 193,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "spectral-features",
        code: 194,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "spectral-mask",
        code: 195,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "stereo-detector",
        code: 196,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "neural-amp",
        code: 197,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "neural-mlp",
        code: 198,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "ddsp-voice",
        code: 199,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "neural-classifier",
        code: 200,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "neural-sampler",
        code: 201,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
];

pub fn workspace_type(id: &str) -> Option<&'static WorkspaceType> {
    WORKSPACE_TYPES.iter().find(|entry| entry.id == id)
}

/// Catalog constructor arguments (`a`, then `b`) that an official pack node
/// reads from its named config instead of positionally. Mirrors
/// `PACK_CONSTRUCTOR_ARGS` in `packages/manifold/pack-manifest.js`.
pub fn pack_constructor_args(id: &str) -> &'static [&'static str] {
    match id {
        "allpass" | "comb" | "delay-tap" | "mod-delay" => &["maxDelayMs"],
        "analog-filter" | "distortion" | "wave-shaper" | "wavefolder" => &["oversample"],
        "compressor" => &["lookaheadMs"],
        "granulator" => &["resetSeed", "immediateFirstGrain"],
        "limiter" => &["lookaheadMs", "truePeak"],
        "loop-capture" => &["capacitySeconds", "mix"],
        "loop-layer" | "retrospective-capture" => &["capacitySeconds"],
        "main-voice-bank" => &["fftOrder"],
        "micro-looper" => &["maxLoopSeconds", "keepHistoryWarm"],
        "mid-side" => &["mode", "width"],
        "midi-clip" => &["slots"],
        "reverse-delay" | "stutter" => &["keepHistoryWarm"],
        "spectrum-analyzer" => &["sensitivity", "smoothing"],
        "fft-spectrum" => &["smoothing", "floorDb"],
        _ => &[],
    }
}

/// Named config for an official pack node built from positional catalog args.
pub fn pack_constructor_config(id: &str, a: f32, b: f32) -> CustomNodeConfig {
    pack_constructor_args(id)
        .iter()
        .zip([a, b])
        .fold(CustomNodeConfig::new(), |config, (name, value)| {
            config.with(*name, f64::from(value))
        })
}

/// Structural settings; live controls continue to use the parameter catalog.
#[derive(Clone, Copy, Debug)]
pub struct ConstructorField {
    pub name: &'static str,
    pub argument: usize,
    pub min: f64,
    pub max: Option<f64>,
}

pub fn constructor_fields(id: &str) -> &'static [ConstructorField] {
    match id {
        "mixer" => &[ConstructorField {
            name: "inputs",
            argument: 0,
            min: 1.0,
            max: None,
        }],
        "voice-allocator" => &[ConstructorField {
            name: "voices",
            argument: 0,
            min: 1.0,
            max: None,
        }],
        "loop-capture" => &[ConstructorField {
            name: "capacitySeconds",
            argument: 0,
            min: 0.0,
            max: None,
        }],
        "retrospective-capture" => &[ConstructorField {
            name: "capacitySeconds",
            argument: 0,
            min: 0.0,
            max: None,
        }],
        "loop-layer" => &[ConstructorField {
            name: "capacitySeconds",
            argument: 0,
            min: 0.0,
            max: None,
        }],
        "control-value" => &[ConstructorField {
            name: "value",
            argument: 0,
            min: -1_000_000.0,
            max: Some(1_000_000.0),
        }],
        "mid-side" => &[
            ConstructorField {
                name: "mode",
                argument: 0,
                min: 0.0,
                max: Some(1.0),
            },
            ConstructorField {
                name: "width",
                argument: 1,
                min: 0.0,
                max: Some(2.0),
            },
        ],
        "cv-math" => &[
            ConstructorField {
                name: "operation",
                argument: 0,
                min: 0.0,
                max: Some(7.0),
            },
            ConstructorField {
                name: "constant",
                argument: 1,
                min: -1_000_000.0,
                max: Some(1_000_000.0),
            },
        ],
        "cv-curve" => &[
            ConstructorField {
                name: "shape",
                argument: 0,
                min: 0.0,
                max: Some(4.0),
            },
            ConstructorField {
                name: "amount",
                argument: 1,
                min: 0.0,
                max: Some(1.0),
            },
        ],
        "cv-select" => &[ConstructorField {
            name: "select",
            argument: 0,
            min: 0.0,
            max: Some(7.0),
        }],
        "audio-switch" => &[ConstructorField {
            name: "select",
            argument: 0,
            min: 0.0,
            max: Some(1.0),
        }],
        "midi-switch" => &[ConstructorField {
            name: "select",
            argument: 0,
            min: 0.0,
            max: Some(1.0),
        }],
        "midi-channel-split" => &[ConstructorField {
            name: "channel",
            argument: 0,
            min: 0.0,
            max: Some(15.0),
        }],
        "midi-note-split" => &[ConstructorField {
            name: "splitNote",
            argument: 0,
            min: 0.0,
            max: Some(127.0),
        }],
        "feedback-zone" => &[ConstructorField {
            name: "maxDelaySamples",
            argument: 0,
            min: 1.0,
            max: Some(crate::feedback_zone::MAX_FEEDBACK_DELAY_SAMPLES as f64),
        }],
        "feedback-send" | "feedback-return" => &[
            ConstructorField {
                name: "busId",
                argument: 0,
                min: 0.0,
                max: Some(63.0),
            },
            ConstructorField {
                name: "maxDelayMs",
                argument: 1,
                min: 10.0,
                max: Some(5000.0),
            },
        ],
        "analog-filter" | "distortion" | "wave-shaper" | "wavefolder" => &[ConstructorField {
            name: "oversample",
            argument: 0,
            min: 1.0,
            max: Some(8.0),
        }],
        "granulator" => &[
            ConstructorField {
                name: "resetSeed",
                argument: 0,
                min: 0.0,
                max: Some(16_777_215.0),
            },
            ConstructorField {
                name: "immediateFirstGrain",
                argument: 1,
                min: 0.0,
                max: Some(1.0),
            },
        ],
        "compressor" => &[ConstructorField {
            name: "lookaheadMs",
            argument: 0,
            min: 0.0,
            max: Some(10.0),
        }],
        "limiter" => &[
            ConstructorField {
                name: "lookaheadMs",
                argument: 0,
                min: 0.0,
                max: Some(10.0),
            },
            ConstructorField {
                name: "truePeak",
                argument: 1,
                min: 0.0,
                max: Some(1.0),
            },
        ],
        "cv-convert" => &[ConstructorField {
            name: "mode",
            argument: 0,
            min: 0.0,
            max: Some(9.0),
        }],
        "clock" => &[
            ConstructorField {
                name: "tempo",
                argument: 0,
                min: 20.0,
                max: Some(300.0),
            },
            ConstructorField {
                name: "division",
                argument: 1,
                min: 0.0,
                max: Some(9.0),
            },
        ],
        "ramp" => &[
            ConstructorField {
                name: "durationMs",
                argument: 0,
                min: 1.0,
                max: Some(600_000.0),
            },
            ConstructorField {
                name: "mode",
                argument: 1,
                min: 0.0,
                max: Some(2.0),
            },
        ],
        "edge-detector" => &[
            ConstructorField {
                name: "threshold",
                argument: 0,
                min: -1.0,
                max: Some(1.0),
            },
            ConstructorField {
                name: "holdMs",
                argument: 1,
                min: 0.0,
                max: Some(1000.0),
            },
        ],
        "comb" => &[ConstructorField {
            name: "maxDelayMs",
            argument: 0,
            min: 0.1,
            max: Some(2000.0_f64),
        }],
        "allpass" => &[ConstructorField {
            name: "maxDelayMs",
            argument: 0,
            min: 0.1,
            max: Some(2000.0_f64),
        }],
        "delay-tap" => &[ConstructorField {
            name: "maxDelayMs",
            argument: 0,
            min: 10.0,
            max: Some(8000.0_f64),
        }],
        "micro-looper" => &[
            ConstructorField {
                name: "maxLoopSeconds",
                argument: 0,
                min: 0.6,
                max: Some(4.0_f64),
            },
            ConstructorField {
                name: "keepHistoryWarm",
                argument: 1,
                min: 0.0,
                max: Some(1.0_f64),
            },
        ],
        "reverse-delay" | "stutter" => &[ConstructorField {
            name: "keepHistoryWarm",
            argument: 0,
            min: 0.0,
            max: Some(1.0_f64),
        }],
        "midi-clip" => &[ConstructorField {
            name: "slots",
            argument: 0,
            min: 2.0,
            max: Some(16.0_f64),
        }],
        "mod-delay" => &[ConstructorField {
            name: "maxDelayMs",
            argument: 0,
            min: 10.0,
            max: Some(5000.0_f64),
        }],
        "delay" => &[ConstructorField {
            name: "maxDelayMs",
            argument: 0,
            min: 1.0,
            max: Some(2000.0_f64),
        }],
        "fixed-gain" => &[ConstructorField {
            name: "gain",
            argument: 0,
            min: -4.0,
            max: Some(4.0),
        }],
        _ => &[],
    }
}

impl WorkspaceType {
    pub fn matches_kind(&self, kind: &NodeKind) -> bool {
        kind.workspace_type_id() == Some(self.id)
            || self.id == "mixer" && matches!(kind, NodeKind::Mixer { .. })
    }

    /// Construct this catalog type. Core kinds decode from their ABI code;
    /// official pack kinds (`fx`, `spectral`, `sampler`, `looper`, `main`)
    /// become [`NodeKind::Custom`] from `registry`'s `manifold/<id>` factory,
    /// so a host decides which packs exist by what it registers.
    pub fn node_kind(&self, a: f32, b: f32, registry: &NodeRegistry) -> Option<NodeKind> {
        if let Some(kind) = NodeKind::from_abi_code(self.code, a, b) {
            return Some(kind);
        }
        let factory = registry.get(&format!("manifold/{}", self.id))?;
        Some(NodeKind::Custom {
            spec: Arc::new(factory.spec().clone()),
            config: pack_constructor_config(self.id, a, b),
        })
    }

    pub fn valid_arguments(&self, arguments: [f64; 2]) -> bool {
        (self.id != "granulator" || arguments.iter().all(|v| v.fract() == 0.0))
            && (self.id != "voice-allocator"
                || (arguments[0] >= 1.0 && arguments[0].fract() == 0.0))
            && (self.id != "mixer"
                || (arguments[0] >= 1.0
                    && arguments[0].fract() == 0.0
                    && arguments[0] == (arguments[0] as f32) as f64
                    && crate::parameter_catalog::mixer_input_parameter(
                        arguments[0] as usize - 1,
                        true,
                    )
                    .is_some()))
            && (!matches!(
                self.id,
                "loop-capture" | "retrospective-capture" | "loop-layer"
            ) || arguments[0] > 0.0)
            && arguments.into_iter().enumerate().all(|(index, value)| {
                if let Some(field) = constructor_fields(self.id)
                    .iter()
                    .find(|field| field.argument == index)
                {
                    value.is_finite()
                        && value >= field.min
                        && field.max.is_none_or(|max| value <= max)
                } else {
                    value == [self.a, self.b][index]
                }
            })
    }

    /// Validate all fields before updating an author's document.
    pub fn configure(&self, mut arguments: [f64; 2], values: &[(&str, f64)]) -> Option<[f64; 2]> {
        for (index, &(name, value)) in values.iter().enumerate() {
            if values[..index]
                .iter()
                .any(|(previous, _)| *previous == name)
            {
                return None;
            }
            let field = constructor_fields(self.id)
                .iter()
                .find(|field| field.name == name)?;
            arguments[field.argument] = value;
        }
        self.valid_arguments(arguments).then_some(arguments)
    }
}

impl NodeKind {
    /// Stable names currently accepted by the portable graph-workspace document.
    pub fn workspace_type_id(&self) -> Option<&'static str> {
        Some(match self {
            Self::InputRaw => "input.raw",
            Self::InputSidechain => "input.sidechain",
            Self::Output => "output",
            Self::AdsrEnvelope => "adsr",
            Self::Gain { .. } => "gain",
            Self::FixedGain { .. } => "fixed-gain",
            Self::Svf => "svf",
            Self::ModulatedSvf { .. } => "modulated-svf",
            Self::Sum2 { .. } => "sum2",
            Self::Mixer { .. } => "mixer",
            Self::Crossfader { .. } => "crossfader",
            Self::RingModulator { .. } => "ring-modulator",
            Self::AudioFm { .. } => "audio-fm",
            Self::AudioSync { .. } => "audio-sync",
            Self::ControlValue { .. } => "control-value",
            Self::CvMath { .. } => "cv-math",
            Self::CvCurve { .. } => "cv-curve",
            Self::CvSelect { .. } => "cv-select",
            Self::AudioSwitch { .. } => "audio-switch",
            Self::CvConvert { .. } => "cv-convert",
            Self::Clock { .. } => "clock",
            Self::Ramp { .. } => "ramp",
            Self::EdgeDetector { .. } => "edge-detector",
            Self::SignalAnalysis { .. } => "signal-analysis",
            Self::VoiceAllocator { .. } => "voice-allocator",
            Self::CvFeedback => "cv-feedback",
            Self::Keytrack { .. } => "keytrack",
            Self::PitchMotion { .. } => "pitch-motion",
            Self::MidiCc { .. } => "midi-cc",
            Self::MidiBend { .. } => "midi-bend",
            Self::ControlInput { .. } => "control-input",
            Self::LinkClock { .. } => "link-clock",
            Self::MidiSwitch { .. } => "midi-switch",
            Self::MidiOutput => "midi-output",
            Self::MidiMerge => "midi-merge",
            Self::MidiChannelSplit { .. } => "midi-channel-split",
            Self::MidiNoteSplit { .. } => "midi-note-split",
            Self::FeedbackZone { .. } => "feedback-zone",
            Self::FeedbackSend { .. } => "feedback-send",
            Self::FeedbackReturn { .. } => "feedback-return",
            Self::Oscillator { .. } => "oscillator",
            Self::ExtendedOscillator { .. } => "extended-oscillator",
            Self::PulseOscillator { .. } => "pulse-oscillator",
            Self::NoiseGenerator { .. } => "noise",
            Self::Lfo { .. } => "lfo",
            Self::ModulatedGain { .. } => "modulated-gain",
            Self::SlewControl { .. } => "slew-control",
            Self::AttenuverterBias { .. } => "attenuverter-bias",
            Self::SampleHold { .. } => "sample-hold",
            Self::CvMix { .. } => "cv-mix",
            Self::CvCompare => "cv-compare",
            Self::CvRange => "cv-range",
            Self::MidiInput => "midi-input",
            Self::MidiTranspose { .. } => "midi-transpose",
            Self::VoiceSynth => "voice-synth",
            // Official pack nodes are custom nodes named `manifold/<catalog id>`.
            Self::Custom { spec, .. } => {
                let id = spec.type_id.strip_prefix("manifold/")?;
                return workspace_type(id).map(|entry| entry.id);
            }
            Self::EnvelopeFollower { .. } => "envelope-follower",
            Self::EnvelopeControl { .. } => "envelope-control",
            Self::MidiNoteFilter { .. } => "midi-note-filter",
            Self::MidiScaleQuantizer { .. } => "midi-scale-quantizer",
            Self::MidiVelocityMapper { .. } => "midi-velocity-mapper",
            Self::MidiArpeggiator { .. } => "midi-arpeggiator",
            Self::Constant { .. } => "constant",
            Self::LinearBlend { .. } => "linear-blend",
            Self::SlewAudio { .. } => "slew-audio",
            Self::PhraseGain { .. } => "phrase-gain",
            Self::DcBlocker { .. } => "dc-blocker",
            Self::AudioTap => "audio-tap",
            Self::Panner { .. } => "panner",
            Self::Delay { .. } => "delay",
            Self::AdEnvelope => "ad-envelope",
            _ => return None,
        })
    }

    /// Decode the versioned graph ABI type in the DSP crate, shared by Wasm and catalog generation.
    pub fn from_abi_code(code: u32, a: f32, b: f32) -> Option<Self> {
        let kind = match code {
            0 => Self::InputRaw,
            1 => Self::InputMonitor { gain: a },
            2 => Self::Constant { value: a },
            3 => Self::Gain { gain: a },
            4 => Self::Sum2 {
                gain_a: a,
                gain_b: b,
            },
            5 => Self::LinearBlend { mix: a },
            6 => Self::Svf,
            7 => Self::Output,
            8 => Self::Crossfader {
                position: a,
                curve: b,
                mix: 1.0,
            },
            9 if a.is_finite() && a.fract() == 0.0 && a >= 1.0 => {
                let inputs = a as usize;
                crate::parameter_catalog::mixer_input_parameter(inputs - 1, true)?;
                let mut gains = crate::io::prepare_planar_buffer(1, inputs).ok()?;
                gains.fill(1.0);
                Self::Mixer {
                    inputs,
                    gains,
                    pans: crate::io::prepare_planar_buffer(1, inputs).ok()?,
                    master: b,
                }
            }
            10 => Self::VoiceSynth,
            11 => Self::Oscillator {
                frequency: a,
                amplitude: b,
                waveform: 0,
            },
            73 => Self::ExtendedOscillator {
                frequency: a,
                amplitude: b,
                waveform: 1,
            },
            70 => Self::PulseOscillator {
                frequency: a,
                amplitude: b,
                width: 0.25,
            },
            12 => Self::AdsrEnvelope,
            13 => Self::NoiseGenerator { level: a, color: b },
            14 => Self::Lfo {
                waveform: 0,
                rate: a,
            },
            15 => Self::ModulatedGain { base: a, depth: b },
            16 => Self::ModulatedSvf { depth_hz: a },
            82 => Self::ControlValue { value: a },
            84 => Self::CvMath {
                operation: a as u32,
                constant: b,
            },
            85 => Self::CvCurve {
                shape: a as u32,
                amount: b,
            },
            86 => Self::CvSelect { index: a as u32 },
            87 => Self::AudioSwitch { select: a as u32 },
            88 => Self::CvConvert { mode: a as u32 },
            89 => Self::Clock {
                tempo: a,
                division: b as u32,
            },
            90 => Self::Ramp {
                duration_ms: a,
                mode: b as u32,
            },
            91 => Self::EdgeDetector {
                threshold: a,
                hold_ms: b,
            },
            92 => Self::SignalAnalysis {
                params: crate::signal_analysis::DEFAULTS,
            },
            96 => Self::VoiceAllocator {
                voices: a.max(1.0) as usize,
            },
            97 => Self::CvFeedback,
            103 => Self::Keytrack {
                params: crate::pitch_nodes::KEYTRACK_DEFAULTS,
            },
            104 => Self::PitchMotion {
                params: crate::pitch_nodes::MOTION_DEFAULTS,
            },
            105 => Self::MidiCc {
                params: crate::midi_cv::CC_DEFAULTS,
            },
            106 => Self::MidiBend {
                params: crate::midi_cv::BEND_DEFAULTS,
            },
            107 => Self::ControlInput {
                params: crate::remote_control::CONTROL_INPUT_DEFAULTS,
            },
            108 => Self::LinkClock {
                params: crate::remote_control::LINK_CLOCK_DEFAULTS,
            },
            109 => Self::MidiSwitch { select: a as u32 },
            110 => Self::DcBlocker { cutoff_hz: a },
            131 => Self::AudioTap,
            111 => Self::Panner {
                pan: a,
                law: b as u32,
            },
            112 => Self::Delay { max_delay_ms: a },
            113 => Self::AdEnvelope,
            115 => Self::MidiOutput,
            116 => Self::MidiMerge,
            117 => Self::MidiChannelSplit {
                channel: a.round().clamp(0.0, 15.0) as u8,
            },
            118 => Self::MidiNoteSplit {
                split_note: a.round().clamp(0.0, 127.0) as u8,
            },
            119 => Self::FeedbackZone {
                max_delay_samples: a
                    .round()
                    .clamp(1.0, crate::feedback_zone::MAX_FEEDBACK_DELAY_SAMPLES as f32)
                    as usize,
            },
            120 => Self::FeedbackSend {
                bus_id: a.round().clamp(0.0, 63.0) as u32,
                max_delay_ms: b.clamp(10.0, 5000.0),
            },
            121 => Self::FeedbackReturn {
                bus_id: a.round().clamp(0.0, 63.0) as u32,
                max_delay_ms: b.clamp(10.0, 5000.0),
            },
            67 => Self::FixedGain { gain: a },
            22 => Self::EnvelopeFollower {
                attack_ms: a,
                release_ms: b,
                sensitivity: 1.0,
                highpass_hz: 80.0,
                mode: 0,
            },
            23 => Self::EnvelopeControl {
                attack_ms: a,
                release_ms: b,
                sensitivity: 1.0,
                highpass_hz: 80.0,
                mode: 0,
            },
            29 => Self::SlewAudio { up: a, down: b },
            30 => Self::SlewControl { up: a, down: b },
            31 => Self::AttenuverterBias { amount: a, bias: b },
            32 => Self::SampleHold {
                mode: a.round().clamp(0.0, 2.0) as u32,
            },
            33 => Self::CvMix {
                levels: [a, b, 0.0, 0.0],
                offset: 0.0,
            },
            68 => Self::CvCompare,
            69 => Self::CvRange,
            42 => Self::RingModulator {
                params: crate::ring_modulator::DEFAULTS,
            },
            71 => Self::AudioFm {
                params: crate::audio_fm::DEFAULTS,
            },
            72 => Self::AudioSync {
                params: crate::audio_sync::DEFAULTS,
            },
            63 => Self::PhraseGain {
                amount: a,
                reference: b,
            },
            65 => Self::InputSidechain,
            54 => Self::MidiInput,
            55 => Self::MidiTranspose { semitones: a },
            56 => Self::MidiNoteFilter {
                low: a,
                high: b,
                mode: 0,
            },
            57 => Self::MidiScaleQuantizer {
                root: a,
                scale: b,
                direction: 1.0,
            },
            58 => Self::MidiVelocityMapper {
                amount: a,
                curve: b,
                offset: 0.0,
            },
            59 => Self::MidiArpeggiator { rate: a, mode: b },
            _ => return None,
        };
        Some(kind)
    }
}
