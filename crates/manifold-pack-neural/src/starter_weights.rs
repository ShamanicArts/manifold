//! Built-in deterministic MIT starter weights for `manifold/neural-amp` and
//! `manifold/neural-mlp`.
//!
//! Every model here is analytically designed from first-principles audio DSP
//! topologies (cascaded asymmetric triode stages, dilated gated crunch,
//! transformer soft-clipping, smooth macro regression, and SIREN wavefolding)
//! so both nodes produce musical, stable, DC-balanced output immediately on
//! instantiation without requiring an external weight upload.

use manifold_neural_rt::{
    Activation, CausalConv1d, Conv1x1, DEFAULT_MAX_BLOCK, DenseLayer, GatingMode, GruLayer,
    GruModel, MlpModel, ModelMetadata, NeuralEffectModel, WaveNetLayer, WaveNetLayerArray,
    WaveNetLayerFilms, WaveNetModel, fast_sigmoid_f32, fast_tanh_f32, flush_subnormal_f32,
};

/// Built-in starter model selector for `manifold/neural-amp` (`apply_command` opcode 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum AmpStarter {
    WarmTubeGru = 0,
    CrunchWaveNet = 1,
    CleanPreampMlp = 2,
    HighGain5150WaveNet = 3,
    BritishPlexiWaveNet = 4,
    BassSvtGru = 5,
    FuzzOctaveMlp = 6,
    TapeConsoleGru = 7,
}

impl AmpStarter {
    pub const COUNT: u32 = 8;

    pub fn from_index(index: u32) -> Option<Self> {
        match index {
            0 => Some(Self::WarmTubeGru),
            1 => Some(Self::CrunchWaveNet),
            2 => Some(Self::CleanPreampMlp),
            3 => Some(Self::HighGain5150WaveNet),
            4 => Some(Self::BritishPlexiWaveNet),
            5 => Some(Self::BassSvtGru),
            6 => Some(Self::FuzzOctaveMlp),
            7 => Some(Self::TapeConsoleGru),
            _ => None,
        }
    }

    pub fn build(self) -> NeuralEffectModel {
        match self {
            Self::WarmTubeGru => warm_tube_gru(),
            Self::CrunchWaveNet => crunch_wavenet(),
            Self::CleanPreampMlp => clean_preamp_mlp(),
            Self::HighGain5150WaveNet => high_gain_5150_wavenet(),
            Self::BritishPlexiWaveNet => british_plexi_wavenet(),
            Self::BassSvtGru => bass_svt_gru(),
            Self::FuzzOctaveMlp => fuzz_octave_mlp(),
            Self::TapeConsoleGru => tape_console_gru(),
        }
    }
}

/// Built-in starter preset selector for `manifold/neural-mlp` (parameter `4: preset`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum MlpStarter {
    SmoothMacroMap = 0,
    SirenWavefolder = 1,
    HarmonicShaper = 2,
    SubHarmonicFold = 3,
    ChebyBrassFold = 4,
    ChaosAttractorMap = 5,
}

impl MlpStarter {
    pub const COUNT: usize = 6;

    pub fn from_index(index: u32) -> Option<Self> {
        match index {
            0 => Some(Self::SmoothMacroMap),
            1 => Some(Self::SirenWavefolder),
            2 => Some(Self::HarmonicShaper),
            3 => Some(Self::SubHarmonicFold),
            4 => Some(Self::ChebyBrassFold),
            5 => Some(Self::ChaosAttractorMap),
            _ => None,
        }
    }

    pub fn build(self) -> MlpModel {
        match self {
            Self::SmoothMacroMap => smooth_macro_map(),
            Self::SirenWavefolder => siren_wavefolder(),
            Self::HarmonicShaper => harmonic_shaper(),
            Self::SubHarmonicFold => sub_harmonic_fold(),
            Self::ChebyBrassFold => cheby_brass_fold(),
            Self::ChaosAttractorMap => chaos_attractor_map(),
        }
    }
}

// ============================================================================
// Static weight tables (stored compactly in .rodata rather than codegen)
// ============================================================================

const GRU_H: usize = 8;
const GRU_IN: usize = 4;

static GRU_Z_BIAS: [f32; GRU_H] = [-2.2, -2.0, 0.75, 2.5, -1.5, -2.7, -1.3, -1.3];
static GRU_R_BIAS: [f32; GRU_H] = [0.2, 0.3, 0.0, -0.2, 0.4, 0.1, 0.2, 0.2];
static GRU_N_BIAS: [f32; GRU_H] = [0.24, -0.14, 0.12, 0.28, 0.32, -0.16, 0.58, -0.46];
static GRU_HEAD_W: [f32; GRU_H] = [0.26, 0.20, 0.14, -0.05, 0.18, 0.12, 0.09, 0.07];

#[rustfmt::skip]
static GRU_N_IH: [[f32; GRU_IN]; GRU_H] = [
    [2.5, 0.45,  0.35,  0.10],
    [2.9, 0.50, -0.30,  0.15],
    [1.9, 0.25,  0.15, -0.30],
    [1.4, 0.30,  0.20,  0.00],
    [3.4, 0.65,  0.25,  0.20],
    [2.1, 0.25, -0.15,  0.55],
    [2.8, 0.40,  0.50,  0.10],
    [2.8, 0.40, -0.45,  0.10],
];

// Sparse (gate, row, col, weight) entries for GRU z/r input and n recurrent weights.
static GRU_SPARSE_IH: &[(u8, u8, u8, f32)] = &[
    (0, 0, 3, -0.6),
    (0, 2, 3, -0.5),
    (0, 4, 3, -0.5),
    (0, 4, 1, -0.4),
    (1, 3, 0, 1.4),
    (1, 1, 1, 1.2),
    (1, 4, 1, 1.6),
    (1, 6, 1, 1.0),
];

static GRU_SPARSE_HH: &[(u8, u8, f32)] = &[
    (0, 1, 0.20),
    (1, 0, 0.28),
    (3, 0, 0.40),
    (3, 1, -0.30),
    (4, 0, 0.72),
    (4, 3, -0.25),
    (5, 2, -0.55),
    (6, 2, -0.25),
    (7, 2, -0.20),
];

/// `WarmTubeGru`: 1-layer H=8 GRU (`in_dim = 4`: `[audio, cond1, cond2, cond3]`,
/// `out_dim = 1`).
#[inline(never)]
pub fn warm_tube_gru() -> NeuralEffectModel {
    let mut w_ih = [0.0_f32; 3 * GRU_H * GRU_IN];
    let mut w_hh = [0.0_f32; 3 * GRU_H * GRU_H];
    let mut b_ih = [0.0_f32; 3 * GRU_H];
    let mut b_hh = [0.0_f32; 3 * GRU_H];

    b_ih[..GRU_H].copy_from_slice(&GRU_Z_BIAS);
    b_ih[GRU_H..(2 * GRU_H)].copy_from_slice(&GRU_R_BIAS);
    b_ih[(2 * GRU_H)..].copy_from_slice(&GRU_N_BIAS);

    for &(gate, row, col, val) in GRU_SPARSE_IH {
        w_ih[(gate as usize * GRU_H + row as usize) * GRU_IN + col as usize] = val;
    }
    for (j, row) in GRU_N_IH.iter().enumerate() {
        let base = (2 * GRU_H + j) * GRU_IN;
        w_ih[base..base + GRU_IN].copy_from_slice(row);
    }
    for &(row, col, val) in GRU_SPARSE_HH {
        w_hh[(2 * GRU_H + row as usize) * GRU_H + col as usize] = val;
    }
    b_hh[2 * GRU_H + 4] = 0.10;

    // Solve zero-input fixed point `h_steady` so sample 0 after `new()` or `reset()`
    // starts at exact quiescent equilibrium (zero turn-on thump).
    let mut h_steady = [0.0_f32; GRU_H];
    for _ in 0..256 {
        let mut h_next = [0.0_f32; GRU_H];
        for j in 0..GRU_H {
            let mut hh_n = b_hh[2 * GRU_H + j];
            let row_base = (2 * GRU_H + j) * GRU_H;
            for (k, &hk) in h_steady.iter().enumerate() {
                hh_n += w_hh[row_base + k] * hk;
            }
            let z_t = fast_sigmoid_f32(b_ih[j]);
            let r_t = fast_sigmoid_f32(b_ih[GRU_H + j]);
            let n_t = fast_tanh_f32(b_ih[2 * GRU_H + j] + r_t * hh_n);
            h_next[j] = flush_subnormal_f32((1.0 - z_t) * n_t + z_t * h_steady[j]);
        }
        h_steady = h_next;
    }

    let dc: f32 = GRU_HEAD_W.iter().zip(&h_steady).map(|(w, h)| w * h).sum();
    let meta = ModelMetadata {
        name: Some("Warm Tube GRU".into()),
        gear_type: Some("amp".into()),
        architecture: "GRU".into(),
        sample_rate: Some(48_000.0),
        ..ModelMetadata::default()
    };
    let layer = GruLayer::new(
        GRU_IN,
        GRU_H,
        &w_ih,
        &w_hh,
        b_ih.to_vec(),
        b_hh.to_vec(),
        h_steady.to_vec(),
    )
    .unwrap();
    NeuralEffectModel::Gru(Box::new(
        GruModel::new(vec![layer], &GRU_HEAD_W, vec![-dc], false, meta).unwrap(),
    ))
}

// --- CrunchWaveNet static weights ---

static WN_RECHANNEL_W: [f32; 4] = [1.25, -1.10, 0.95, 1.40];
static WN_CONV0_TAPS: &[(u8, u8, [f32; 3])] = &[
    (0, 0, [-0.30, 0.45, 1.55]),
    (0, 2, [0.10, 0.25, 0.40]),
    (1, 1, [-0.25, 0.50, 1.65]),
    (1, 3, [-0.15, 0.20, 0.35]),
    (2, 2, [0.35, 0.55, 0.70]),
    (2, 0, [0.20, 0.30, 0.25]),
    (3, 3, [-0.45, 0.35, 1.80]),
    (3, 1, [0.15, -0.25, 0.45]),
    (4, 0, [0.10, 0.25, 0.65]),
    (5, 1, [0.15, 0.20, -0.60]),
    (6, 2, [0.20, 0.35, 0.45]),
    (7, 3, [-0.15, 0.30, 0.75]),
];
static WN_CONV0_B: [f32; 8] = [0.28, -0.20, 0.36, -0.24, 0.55, 0.45, 0.65, 0.50];

#[rustfmt::skip]
static WN_MIXIN0_W: [f32; 32] = [
    1.40,  0.40,  0.45,  0.15,
   -1.35,  0.35, -0.40,  0.20,
    0.95,  0.25,  0.30, -0.45,
    1.70,  0.50, -0.35,  0.55,
    0.35,  0.90,  0.10,  0.10,
   -0.30,  0.85, -0.10,  0.15,
    0.25,  0.75,  0.15, -0.25,
    0.40,  1.00, -0.15,  0.35,
];

#[rustfmt::skip]
static WN_L1X1_0_W: [f32; 16] = [
    0.55, -0.25,  0.20,  0.15,
   -0.20,  0.55,  0.15, -0.25,
    0.25,  0.20,  0.50,  0.10,
    0.15, -0.30, -0.15,  0.60,
];
static WN_L1X1_0_B: [f32; 4] = [0.05, -0.04, 0.06, -0.05];

static WN_CONV1_TAPS: &[(u8, u8, [f32; 3])] = &[
    (0, 0, [0.25, 0.65, 1.35]),
    (0, 3, [-0.20, 0.30, 0.55]),
    (1, 1, [-0.30, 0.55, 1.45]),
    (1, 2, [0.20, 0.25, -0.35]),
    (2, 2, [0.40, 0.60, 0.55]),
    (2, 0, [0.15, -0.20, 0.45]),
    (3, 3, [-0.35, 0.45, 1.50]),
    (3, 1, [-0.15, 0.35, 0.40]),
    (4, 0, [0.15, 0.30, 0.55]),
    (5, 1, [-0.10, 0.25, 0.55]),
    (6, 2, [0.25, 0.30, 0.40]),
    (7, 3, [0.10, 0.35, 0.60]),
];
static WN_CONV1_B: [f32; 8] = [-0.18, 0.30, -0.22, 0.26, 0.60, 0.50, 0.55, 0.65];

#[rustfmt::skip]
static WN_MIXIN1_W: [f32; 32] = [
    0.85,  0.35, -0.30,  0.20,
   -0.80,  0.40,  0.35,  0.15,
    0.65,  0.25,  0.20, -0.35,
    1.05,  0.45, -0.25,  0.45,
    0.25,  0.80,  0.10,  0.10,
   -0.25,  0.75, -0.10,  0.10,
    0.20,  0.65,  0.10, -0.20,
    0.30,  0.90, -0.10,  0.30,
];

static WN_HEAD_W: [f32; 4] = [0.36, -0.32, 0.24, 0.30];

fn build_wn_conv(taps: &[(u8, u8, [f32; 3])], bias: &[f32; 8], dilation: usize) -> CausalConv1d {
    let mut w = [0.0_f32; 8 * 4 * 3];
    for &(o, i, k) in taps {
        let base = (o as usize * 4 + i as usize) * 3;
        w[base..base + 3].copy_from_slice(&k);
    }
    CausalConv1d::from_pytorch_weights(
        4,
        8,
        3,
        dilation,
        1,
        &w,
        Some(bias.to_vec()),
        DEFAULT_MAX_BLOCK,
    )
    .unwrap()
}

/// `CrunchWaveNet`: compact 2-layer dilated gated WaveNet (`channels = 4`,
/// `bottleneck = 4`, `kernel_size = 3`, `dilations = [1, 2]`, `condition_size = 4`).
#[inline(never)]
pub fn crunch_wavenet() -> NeuralEffectModel {
    let build = |head_bias: f32| -> NeuralEffectModel {
        let gating = GatingMode::Gated {
            input_act: Activation::Tanh,
            gate_act: Activation::Sigmoid,
        };
        let rechannel = Conv1x1::from_pytorch_weights(1, 4, 1, &WN_RECHANNEL_W, None).unwrap();
        let layer0 = WaveNetLayer {
            channels: 4,
            bottleneck: 4,
            condition_size: 4,
            conv: build_wn_conv(WN_CONV0_TAPS, &WN_CONV0_B, 1),
            input_mixin: Conv1x1::from_pytorch_weights(4, 8, 1, &WN_MIXIN0_W, None).unwrap(),
            layer1x1: Some(
                Conv1x1::from_pytorch_weights(4, 4, 1, &WN_L1X1_0_W, Some(WN_L1X1_0_B.to_vec()))
                    .unwrap(),
            ),
            head1x1: None,
            activation: Activation::Tanh,
            gating_mode: gating.clone(),
            films: WaveNetLayerFilms::default(),
        };
        let layer1 = WaveNetLayer {
            channels: 4,
            bottleneck: 4,
            condition_size: 4,
            conv: build_wn_conv(WN_CONV1_TAPS, &WN_CONV1_B, 2),
            input_mixin: Conv1x1::from_pytorch_weights(4, 8, 1, &WN_MIXIN1_W, None).unwrap(),
            layer1x1: None,
            head1x1: None,
            activation: Activation::Tanh,
            gating_mode: gating,
            films: WaveNetLayerFilms::default(),
        };
        let head_rechannel =
            Conv1x1::from_pytorch_weights(4, 1, 1, &WN_HEAD_W, Some(vec![head_bias])).unwrap();
        let arr = WaveNetLayerArray::new(
            1,
            4,
            1,
            4,
            4,
            true,
            rechannel,
            vec![layer0, layer1],
            head_rechannel,
            DEFAULT_MAX_BLOCK,
        )
        .unwrap();
        let meta = ModelMetadata {
            name: Some("Crunch WaveNet".into()),
            gear_type: Some("amp".into()),
            architecture: "WaveNet".into(),
            sample_rate: Some(48_000.0),
            ..ModelMetadata::default()
        };
        NeuralEffectModel::WaveNet(Box::new(
            WaveNetModel::new(vec![arr], None, 0.72, None, DEFAULT_MAX_BLOCK, meta).unwrap(),
        ))
    };

    let mut probe = build(0.0);
    let silence = [0.0_f32; 32];
    let mut out = [0.0_f32; 32];
    probe.process_block(&silence, &[], &mut out);
    build(-out[31] / 0.72)
}

// ============================================================================
// Shared 3-layer MLP builder (compact single codegen path for all 4 MLPs)
// ============================================================================

struct ThreeLayerMlpSpec {
    in_dim: usize,
    h1: usize,
    h2: usize,
    out_dim: usize,
    w0: &'static [f32],
    b0: &'static [f32],
    act0: fn() -> Activation,
    w1: &'static [f32],
    b1: &'static [f32],
    act1: fn() -> Activation,
    w2: &'static [f32],
    act2: fn() -> Activation,
    name: &'static str,
    gear_type: Option<&'static str>,
    arch: &'static str,
    sample_rate: Option<f64>,
}

/// Build a 3-layer MLP and calibrate its final pre-activation bias so origin
/// `[0; in_dim]` maps cleanly to `[0; out_dim]` (zero quiescent DC offset).
#[inline(never)]
fn build_calibrated_3layer_mlp(s: &ThreeLayerMlpSpec) -> MlpModel {
    let meta = ModelMetadata {
        name: Some(s.name.into()),
        gear_type: s.gear_type.map(String::from),
        architecture: s.arch.into(),
        sample_rate: s.sample_rate,
        ..ModelMetadata::default()
    };

    // Run 2 hidden layers once on zero input to compute exact origin offset without
    // rebuilding the first two PackedMatrix layers twice.
    let mut h1_val = [0.0_f32; 16];
    let a0 = (s.act0)();
    for (j, slot) in h1_val.iter_mut().enumerate().take(s.h1) {
        *slot = a0.apply_scalar(s.b0[j], j);
    }
    let mut h2_val = [0.0_f32; 16];
    let a1 = (s.act1)();
    for (j, slot) in h2_val.iter_mut().enumerate().take(s.h2) {
        let mut acc = s.b1[j];
        let row = &s.w1[j * s.h1..(j + 1) * s.h1];
        for (k, &w) in row.iter().enumerate() {
            acc += w * h1_val[k];
        }
        *slot = a1.apply_scalar(acc, j);
    }
    let mut b2 = vec![0.0_f32; s.out_dim];
    for (o, bias_slot) in b2.iter_mut().enumerate() {
        let mut acc = 0.0_f32;
        let row = &s.w2[o * s.h2..(o + 1) * s.h2];
        for (k, &w) in row.iter().enumerate() {
            acc += w * h2_val[k];
        }
        *bias_slot = -acc;
    }

    let l0 = DenseLayer::new(s.in_dim, s.h1, s.w0, Some(s.b0.to_vec()), a0).unwrap();
    let l1 = DenseLayer::new(s.h1, s.h2, s.w1, Some(s.b1.to_vec()), a1).unwrap();
    let l2 = DenseLayer::new(s.h2, s.out_dim, s.w2, Some(b2), (s.act2)()).unwrap();
    MlpModel::new(vec![l0, l1, l2], false, DEFAULT_MAX_BLOCK, meta).unwrap()
}

fn act_tanh() -> Activation {
    Activation::Tanh
}
fn act_fast_tanh() -> Activation {
    Activation::FastTanh
}
fn act_identity() -> Activation {
    Activation::Identity
}
fn act_silu() -> Activation {
    Activation::SiLU
}
fn act_siren_28() -> Activation {
    Activation::Siren(2.8)
}
fn act_siren_15() -> Activation {
    Activation::Siren(1.5)
}

// --- CleanPreampMlp static weights ---

#[rustfmt::skip]
static CLEAN_W0: [f32; 8 * 4] = [
    0.85,  0.12,  0.00,  0.05,
    1.75,  0.30,  0.38,  0.08,
    1.75,  0.30, -0.38,  0.08,
    2.70,  0.48,  0.22,  0.15,
   -2.40, -0.40,  0.18, -0.10,
    2.10,  0.25, -0.12,  0.42,
    1.30,  0.18,  0.45, -0.25,
    3.20,  0.55, -0.25,  0.20,
];
static CLEAN_B0: [f32; 8] = [0.00, 0.34, -0.30, 0.22, -0.18, 0.14, -0.42, 0.28];

#[rustfmt::skip]
static CLEAN_W1: [f32; 8 * 8] = [
    0.95,  0.14,  0.14,  0.06, -0.06,  0.08,  0.05,  0.04,
    0.18,  0.62, -0.22,  0.24, -0.18,  0.12,  0.15,  0.10,
   -0.12, -0.20,  0.64, -0.18,  0.26, -0.10, -0.14,  0.16,
    0.22,  0.28,  0.18,  0.52, -0.24,  0.20,  0.08,  0.28,
   -0.25, -0.15,  0.22, -0.22,  0.56, -0.16, -0.12, -0.20,
    0.15,  0.10, -0.12,  0.18, -0.14,  0.65, -0.18,  0.22,
    0.12,  0.24, -0.16,  0.10, -0.10, -0.14,  0.58, -0.12,
    0.10,  0.16,  0.12,  0.26, -0.20,  0.22, -0.08,  0.48,
];
static CLEAN_B1: [f32; 8] = [0.02, 0.08, -0.06, 0.10, -0.08, 0.05, -0.07, 0.04];
static CLEAN_W2: [f32; 8] = [0.68, 0.18, 0.16, 0.14, -0.12, 0.11, 0.08, 0.09];

static CLEAN_PREAMP_SPEC: ThreeLayerMlpSpec = ThreeLayerMlpSpec {
    in_dim: 4,
    h1: 8,
    h2: 8,
    out_dim: 1,
    w0: &CLEAN_W0,
    b0: &CLEAN_B0,
    act0: act_tanh,
    w1: &CLEAN_W1,
    b1: &CLEAN_B1,
    act1: act_fast_tanh,
    w2: &CLEAN_W2,
    act2: act_identity,
    name: "Clean Preamp MLP",
    gear_type: Some("preamp"),
    arch: "MLP",
    sample_rate: Some(48_000.0),
};

/// `CleanPreampMlp`: 3-layer transformer-inspired clean preamp (`4 -> 8 -> 8 -> 1`).
pub fn clean_preamp_mlp() -> NeuralEffectModel {
    NeuralEffectModel::Mlp(Box::new(build_calibrated_3layer_mlp(&CLEAN_PREAMP_SPEC)))
}

// --- SmoothMacroMap static weights ---

#[rustfmt::skip]
static MACRO_W0: [f32; 8 * 4] = [
    1.15,  0.30, -0.20,  0.10,
   -0.35,  1.20,  0.25,  0.15,
    0.25, -0.30,  1.15, -0.25,
    0.15,  0.25, -0.30,  1.20,
    0.85,  0.80, -0.15,  0.20,
    0.80, -0.85,  0.25, -0.15,
   -0.20,  0.45,  0.85,  0.75,
    0.40, -0.25, -0.75,  0.85,
];
static MACRO_B0: [f32; 8] = [0.10, -0.12, 0.08, -0.08, 0.25, -0.20, 0.15, -0.18];

#[rustfmt::skip]
static MACRO_W1: [f32; 8 * 8] = [
    0.72, -0.18,  0.15,  0.10,  0.30,  0.22, -0.12,  0.14,
    0.16,  0.74, -0.14,  0.18,  0.25, -0.28,  0.15, -0.10,
   -0.15,  0.20,  0.70, -0.16, -0.12,  0.18,  0.32, -0.24,
    0.12, -0.14,  0.22,  0.74,  0.14, -0.10,  0.28,  0.30,
    0.35,  0.30, -0.18,  0.12,  0.52, -0.20,  0.10,  0.15,
   -0.28,  0.35,  0.14, -0.20, -0.18,  0.55, -0.16,  0.12,
    0.14, -0.22,  0.38,  0.28,  0.12, -0.14,  0.54, -0.18,
   -0.16,  0.14, -0.26,  0.38,  0.16,  0.12, -0.20,  0.52,
];
static MACRO_B1: [f32; 8] = [-0.06, 0.08, -0.05, 0.06, 0.10, -0.08, 0.07, -0.09];

#[rustfmt::skip]
static MACRO_W2: [f32; 4 * 8] = [
    0.78, -0.14,  0.16,  0.08,  0.28,  0.18, -0.10,  0.12,
   -0.16,  0.76,  0.12,  0.18, -0.22,  0.30,  0.14, -0.12,
    0.12, -0.18,  0.78, -0.14,  0.16, -0.12,  0.30, -0.24,
    0.10,  0.16, -0.14,  0.80, -0.12,  0.14,  0.24,  0.32,
];

static SMOOTH_MACRO_SPEC: ThreeLayerMlpSpec = ThreeLayerMlpSpec {
    in_dim: 4,
    h1: 8,
    h2: 8,
    out_dim: 4,
    w0: &MACRO_W0,
    b0: &MACRO_B0,
    act0: act_tanh,
    w1: &MACRO_W1,
    b1: &MACRO_B1,
    act1: act_tanh,
    w2: &MACRO_W2,
    act2: act_tanh,
    name: "Smooth Macro Map",
    gear_type: None,
    arch: "MLP",
    sample_rate: None,
};

/// `SmoothMacroMap` (`manifold/neural-mlp` preset 0): smooth 4D -> 4D nonlinear
/// macro regressor (`4 -> 8 (Tanh) -> 8 (Tanh) -> 4 (Tanh)`).
pub fn smooth_macro_map() -> MlpModel {
    build_calibrated_3layer_mlp(&SMOOTH_MACRO_SPEC)
}

// --- SirenWavefolder static weights ---

#[rustfmt::skip]
static SIREN_W0: [f32; 10 * 5] = [
    0.75,  0.35,  0.10, -0.05,  0.12,
    1.45,  0.55, -0.25,  0.15,  0.08,
    2.30,  0.70,  0.30,  0.25, -0.15,
   -1.85,  0.45, -0.40,  0.20,  0.22,
    3.10,  0.60,  0.20,  0.45, -0.10,
   -2.75, -0.50,  0.35, -0.30,  0.25,
    1.10, -0.30,  0.50,  0.18,  0.30,
   -0.95,  0.25, -0.45,  0.35, -0.28,
    2.00,  0.40,  0.15, -0.40,  0.35,
   -3.50,  0.55, -0.20,  0.50,  0.15,
];
static SIREN_B0: [f32; 10] = [
    0.0, 0.25, -0.18, 0.42, -0.30, 0.55, -0.12, 0.36, -0.48, 0.20,
];

#[rustfmt::skip]
static SIREN_W1: [f32; 10 * 10] = [
    0.55,  0.28, -0.18,  0.15,  0.12, -0.10,  0.20, -0.12,  0.14, -0.08,
   -0.22,  0.52,  0.26, -0.14,  0.18,  0.12, -0.15,  0.16, -0.10,  0.14,
    0.18, -0.24,  0.50,  0.25, -0.20,  0.15,  0.12, -0.18,  0.22, -0.12,
   -0.14,  0.20, -0.22,  0.54,  0.24, -0.18,  0.14,  0.20, -0.15,  0.16,
    0.20,  0.14,  0.26, -0.20,  0.48,  0.22, -0.16,  0.12,  0.18, -0.22,
   -0.16, -0.18,  0.14,  0.22, -0.24,  0.52,  0.25, -0.14,  0.12,  0.20,
    0.24, -0.12,  0.18, -0.16,  0.14, -0.20,  0.56,  0.24, -0.18,  0.10,
   -0.18,  0.22, -0.14,  0.18, -0.12,  0.16, -0.22,  0.54,  0.24, -0.15,
    0.15, -0.16,  0.24, -0.12,  0.20, -0.14,  0.18, -0.20,  0.50,  0.26,
   -0.12,  0.18, -0.16,  0.22, -0.20,  0.24, -0.12,  0.16, -0.22,  0.48,
];
static SIREN_B1: [f32; 10] = [
    0.08, -0.12, 0.16, -0.10, 0.22, -0.18, 0.06, -0.14, 0.12, -0.08,
];

#[rustfmt::skip]
static SIREN_W2: [f32; 4 * 10] = [
    0.42,  0.34,  0.28, -0.24,  0.22, -0.18,  0.20, -0.16,  0.18, -0.14,
   -0.25,  0.40, -0.22,  0.32, -0.18,  0.26,  0.18, -0.20,  0.14,  0.20,
    0.18, -0.22,  0.38,  0.20, -0.30,  0.22, -0.24,  0.28, -0.16,  0.18,
   -0.20,  0.16, -0.18, -0.28,  0.32, -0.24,  0.30,  0.18, -0.26,  0.24,
];

static SIREN_SPEC: ThreeLayerMlpSpec = ThreeLayerMlpSpec {
    in_dim: 5,
    h1: 10,
    h2: 10,
    out_dim: 4,
    w0: &SIREN_W0,
    b0: &SIREN_B0,
    act0: act_siren_28,
    w1: &SIREN_W1,
    b1: &SIREN_B1,
    act1: act_siren_15,
    w2: &SIREN_W2,
    act2: act_tanh,
    name: "SIREN Wavefolder",
    gear_type: None,
    arch: "SIREN",
    sample_rate: None,
};

/// `SirenWavefolder` (`manifold/neural-mlp` preset 1): SIREN audio-rate neural
/// wavefolder (`5 -> 10 (Siren(2.8)) -> 10 (Siren(1.5)) -> 4 (Tanh)`).
pub fn siren_wavefolder() -> MlpModel {
    build_calibrated_3layer_mlp(&SIREN_SPEC)
}

// --- HarmonicShaper static weights ---

#[rustfmt::skip]
static HARM_W0: [f32; 8 * 5] = [
    1.10,  0.20,  0.15, -0.10,  0.08,
    2.20,  0.40, -0.25,  0.18,  0.12,
   -2.00,  0.35,  0.30, -0.15, -0.10,
    3.10,  0.55,  0.22,  0.30, -0.14,
   -2.80, -0.45, -0.28,  0.20,  0.25,
    1.65, -0.25,  0.45,  0.25,  0.18,
   -1.45,  0.30, -0.35, -0.30,  0.22,
    2.60,  0.48,  0.18, -0.25,  0.35,
];
static HARM_B0: [f32; 8] = [0.05, 0.35, -0.28, 0.45, -0.40, 0.22, -0.18, 0.30];

#[rustfmt::skip]
static HARM_W1: [f32; 8 * 8] = [
    0.70,  0.22, -0.18,  0.15, -0.12,  0.16, -0.10,  0.14,
   -0.15,  0.68,  0.20,  0.24, -0.18,  0.12,  0.14,  0.16,
    0.18, -0.20,  0.66, -0.16,  0.26, -0.14,  0.18, -0.12,
    0.22,  0.26, -0.14,  0.62, -0.20,  0.18, -0.12,  0.24,
   -0.20, -0.16,  0.24, -0.18,  0.64, -0.16,  0.20, -0.18,
    0.14,  0.18, -0.12,  0.20, -0.14,  0.68, -0.16,  0.22,
   -0.12,  0.14,  0.20, -0.14,  0.18, -0.18,  0.66, -0.14,
    0.16,  0.20, -0.16,  0.24, -0.22,  0.18, -0.12,  0.62,
];
static HARM_B1: [f32; 8] = [0.10, -0.08, 0.12, -0.06, 0.14, -0.10, 0.08, -0.12];

#[rustfmt::skip]
static HARM_W2: [f32; 4 * 8] = [
    0.58,  0.34, -0.28,  0.26, -0.22,  0.20, -0.16,  0.22,
   -0.24,  0.48,  0.30, -0.20,  0.24, -0.18,  0.26, -0.14,
    0.20, -0.26,  0.46,  0.28, -0.24,  0.30, -0.20,  0.18,
   -0.18,  0.22, -0.24,  0.32,  0.42, -0.26,  0.22,  0.30,
];

static HARMONIC_SPEC: ThreeLayerMlpSpec = ThreeLayerMlpSpec {
    in_dim: 5,
    h1: 8,
    h2: 8,
    out_dim: 4,
    w0: &HARM_W0,
    b0: &HARM_B0,
    act0: act_tanh,
    w1: &HARM_W1,
    b1: &HARM_B1,
    act1: act_silu,
    w2: &HARM_W2,
    act2: act_tanh,
    name: "Harmonic Shaper",
    gear_type: None,
    arch: "MLP",
    sample_rate: None,
};

/// `HarmonicShaper` (`manifold/neural-mlp` preset 2): smooth `Tanh` + `SiLU`
/// asymmetric harmonic waveshaper (`5 -> 8 (Tanh) -> 8 (SiLU) -> 4 (Tanh)`).
pub fn harmonic_shaper() -> MlpModel {
    build_calibrated_3layer_mlp(&HARMONIC_SPEC)
}

// ============================================================================
// Additional built-in MIT neural amp & MLP/SIREN models (zero extra bloat)
// ============================================================================

fn build_voiced_gru_amp(
    name: &'static str,
    gear_type: &'static str,
    z_shift: f32,
    input_drive: f32,
    asym_scale: f32,
    recur_scale: f32,
    head_scale: f32,
) -> NeuralEffectModel {
    let mut w_ih = [0.0_f32; 3 * GRU_H * GRU_IN];
    let mut w_hh = [0.0_f32; 3 * GRU_H * GRU_H];
    let mut b_ih = [0.0_f32; 3 * GRU_H];
    let mut b_hh = [0.0_f32; 3 * GRU_H];

    for j in 0..GRU_H {
        b_ih[j] = GRU_Z_BIAS[j] + z_shift;
        b_ih[GRU_H + j] = GRU_R_BIAS[j];
        b_ih[2 * GRU_H + j] = GRU_N_BIAS[j] * asym_scale;
    }
    for &(gate, row, col, val) in GRU_SPARSE_IH {
        w_ih[(gate as usize * GRU_H + row as usize) * GRU_IN + col as usize] = val;
    }
    for (j, row) in GRU_N_IH.iter().enumerate() {
        let base = (2 * GRU_H + j) * GRU_IN;
        w_ih[base] = row[0] * input_drive;
        w_ih[base + 1] = row[1] * input_drive;
        w_ih[base + 2] = row[2];
        w_ih[base + 3] = row[3];
    }
    for &(row, col, val) in GRU_SPARSE_HH {
        w_hh[(2 * GRU_H + row as usize) * GRU_H + col as usize] = val * recur_scale;
    }
    b_hh[2 * GRU_H + 4] = 0.10 * asym_scale;

    let mut h_steady = [0.0_f32; GRU_H];
    for _ in 0..256 {
        let mut h_next = [0.0_f32; GRU_H];
        for j in 0..GRU_H {
            let mut hh_n = b_hh[2 * GRU_H + j];
            let row_base = (2 * GRU_H + j) * GRU_H;
            for (k, &hk) in h_steady.iter().enumerate() {
                hh_n += w_hh[row_base + k] * hk;
            }
            let z_t = fast_sigmoid_f32(b_ih[j]);
            let r_t = fast_sigmoid_f32(b_ih[GRU_H + j]);
            let n_t = fast_tanh_f32(b_ih[2 * GRU_H + j] + r_t * hh_n);
            h_next[j] = flush_subnormal_f32((1.0 - z_t) * n_t + z_t * h_steady[j]);
        }
        h_steady = h_next;
    }

    let head_w: [f32; GRU_H] = std::array::from_fn(|i| GRU_HEAD_W[i] * head_scale);
    let dc: f32 = head_w.iter().zip(&h_steady).map(|(w, h)| w * h).sum();
    let meta = ModelMetadata {
        name: Some(name.into()),
        gear_type: Some(gear_type.into()),
        architecture: "GRU".into(),
        sample_rate: Some(48_000.0),
        ..ModelMetadata::default()
    };
    let layer = GruLayer::new(
        GRU_IN,
        GRU_H,
        &w_ih,
        &w_hh,
        b_ih.to_vec(),
        b_hh.to_vec(),
        h_steady.to_vec(),
    )
    .unwrap();
    NeuralEffectModel::Gru(Box::new(
        GruModel::new(vec![layer], &head_w, vec![-dc], false, meta).unwrap(),
    ))
}

fn build_voiced_wavenet_amp(
    name: &'static str,
    rechannel_gain: f32,
    conv_drive: f32,
    mixin_drive: f32,
    bias_scale: f32,
    head_scale: f32,
    dil1: usize,
) -> NeuralEffectModel {
    let build = |head_bias: f32| -> NeuralEffectModel {
        let gating = GatingMode::Gated {
            input_act: Activation::Tanh,
            gate_act: Activation::Sigmoid,
        };
        let rech_w: [f32; 4] = std::array::from_fn(|i| WN_RECHANNEL_W[i] * rechannel_gain);
        let rechannel = Conv1x1::from_pytorch_weights(1, 4, 1, &rech_w, None).unwrap();

        let scale_conv = |taps: &[(u8, u8, [f32; 3])], bias: &[f32; 8], dil: usize| {
            let mut w = [0.0_f32; 8 * 4 * 3];
            for &(o, i, k) in taps {
                let base = (o as usize * 4 + i as usize) * 3;
                w[base] = k[0] * conv_drive;
                w[base + 1] = k[1] * conv_drive;
                w[base + 2] = k[2] * conv_drive;
            }
            let b: Vec<f32> = bias.iter().map(|&v| v * bias_scale).collect();
            CausalConv1d::from_pytorch_weights(4, 8, 3, dil, 1, &w, Some(b), DEFAULT_MAX_BLOCK)
                .unwrap()
        };
        let mix0: [f32; 32] = std::array::from_fn(|i| WN_MIXIN0_W[i] * mixin_drive);
        let mix1: [f32; 32] = std::array::from_fn(|i| WN_MIXIN1_W[i] * mixin_drive);

        let layer0 = WaveNetLayer {
            channels: 4,
            bottleneck: 4,
            condition_size: 4,
            conv: scale_conv(WN_CONV0_TAPS, &WN_CONV0_B, 1),
            input_mixin: Conv1x1::from_pytorch_weights(4, 8, 1, &mix0, None).unwrap(),
            layer1x1: Some(
                Conv1x1::from_pytorch_weights(4, 4, 1, &WN_L1X1_0_W, Some(WN_L1X1_0_B.to_vec()))
                    .unwrap(),
            ),
            head1x1: None,
            activation: Activation::Tanh,
            gating_mode: gating.clone(),
            films: WaveNetLayerFilms::default(),
        };
        let layer1 = WaveNetLayer {
            channels: 4,
            bottleneck: 4,
            condition_size: 4,
            conv: scale_conv(WN_CONV1_TAPS, &WN_CONV1_B, dil1),
            input_mixin: Conv1x1::from_pytorch_weights(4, 8, 1, &mix1, None).unwrap(),
            layer1x1: None,
            head1x1: None,
            activation: Activation::Tanh,
            gating_mode: gating,
            films: WaveNetLayerFilms::default(),
        };
        let head_rechannel =
            Conv1x1::from_pytorch_weights(4, 1, 1, &WN_HEAD_W, Some(vec![head_bias])).unwrap();
        let arr = WaveNetLayerArray::new(
            1,
            4,
            1,
            4,
            4,
            true,
            rechannel,
            vec![layer0, layer1],
            head_rechannel,
            DEFAULT_MAX_BLOCK,
        )
        .unwrap();
        let meta = ModelMetadata {
            name: Some(name.into()),
            gear_type: Some("amp".into()),
            architecture: "WaveNet".into(),
            sample_rate: Some(48_000.0),
            ..ModelMetadata::default()
        };
        NeuralEffectModel::WaveNet(Box::new(
            WaveNetModel::new(vec![arr], None, head_scale, None, DEFAULT_MAX_BLOCK, meta).unwrap(),
        ))
    };

    let mut probe = build(0.0);
    let silence = [0.0_f32; 48];
    let mut out = [0.0_f32; 48];
    probe.process_block(&silence, &[], &mut out);
    build(-out[47] / head_scale)
}

/// `HighGain5150WaveNet` (starter 3): tight modern high-gain metal/lead WaveNet.
pub fn high_gain_5150_wavenet() -> NeuralEffectModel {
    build_voiced_wavenet_amp("High-Gain 5150 WaveNet", 1.75, 1.45, 1.65, 1.35, 0.78, 4)
}

/// `BritishPlexiWaveNet` (starter 4): dynamic mid-forward EL34 British Plexi WaveNet.
pub fn british_plexi_wavenet() -> NeuralEffectModel {
    build_voiced_wavenet_amp("British Plexi WaveNet", 1.18, 1.12, 1.20, 0.85, 0.76, 2)
}

/// `BassSvtGru` (starter 5): thick 8x10 sub-preserving tube bass GRU with warm even bloom.
pub fn bass_svt_gru() -> NeuralEffectModel {
    build_voiced_gru_amp(
        "Bass SVT Tube GRU",
        "bass-amp",
        0.55,
        0.85,
        1.35,
        0.85,
        1.12,
    )
}

/// `TapeConsoleGru` (starter 7): smooth magnetic tape & studio console GRU saturator.
pub fn tape_console_gru() -> NeuralEffectModel {
    build_voiced_gru_amp("Tape Console GRU", "preamp", 0.85, 0.62, 0.65, 0.55, 1.24)
}

fn act_siren_16() -> Activation {
    Activation::Siren(1.6)
}
fn act_siren_42() -> Activation {
    Activation::Siren(4.2)
}
fn act_siren_22() -> Activation {
    Activation::Siren(2.2)
}
fn act_siren_19() -> Activation {
    Activation::Siren(1.9)
}

#[rustfmt::skip]
static FUZZ_W0: [f32; 8 * 4] = [
    4.20,  1.20,  0.60,  0.25,
   -4.20,  1.20, -0.60,  0.25,
    5.60,  1.50,  0.40, -0.35,
   -5.40, -1.40,  0.50,  0.30,
    3.10,  0.80, -0.75,  0.55,
   -3.30,  0.85,  0.75, -0.50,
    6.40,  1.80,  0.30,  0.40,
   -6.10,  1.70, -0.35, -0.40,
];
static FUZZ_B0: [f32; 8] = [0.22, 0.22, -0.38, 0.34, 0.55, -0.50, -0.18, 0.18];
static FUZZ_W2: [f32; 8] = [0.34, 0.30, 0.28, -0.26, 0.22, -0.20, 0.26, -0.24];

static FUZZ_OCTAVE_SPEC: ThreeLayerMlpSpec = ThreeLayerMlpSpec {
    in_dim: 4,
    h1: 8,
    h2: 8,
    out_dim: 1,
    w0: &FUZZ_W0,
    b0: &FUZZ_B0,
    act0: act_silu,
    w1: &CLEAN_W1,
    b1: &CLEAN_B1,
    act1: act_fast_tanh,
    w2: &FUZZ_W2,
    act2: act_tanh,
    name: "Fuzz Octave MLP",
    gear_type: Some("pedal"),
    arch: "MLP",
    sample_rate: Some(48_000.0),
};

/// `FuzzOctaveMlp` (starter 6): full-wave octave-up neural fuzz pedal MLP.
pub fn fuzz_octave_mlp() -> NeuralEffectModel {
    NeuralEffectModel::Mlp(Box::new(build_calibrated_3layer_mlp(&FUZZ_OCTAVE_SPEC)))
}

static SUB_FOLD_SPEC: ThreeLayerMlpSpec = ThreeLayerMlpSpec {
    in_dim: 5,
    h1: 10,
    h2: 10,
    out_dim: 4,
    w0: &SIREN_W0,
    b0: &SIREN_B0,
    act0: act_siren_16,
    w1: &SIREN_W1,
    b1: &SIREN_B1,
    act1: act_tanh,
    w2: &SIREN_W2,
    act2: act_tanh,
    name: "Sub-Harmonic Fold",
    gear_type: None,
    arch: "SIREN",
    sample_rate: None,
};

/// `SubHarmonicFold` (`manifold/neural-mlp` preset 3): warm low-order SIREN wavefolder.
pub fn sub_harmonic_fold() -> MlpModel {
    build_calibrated_3layer_mlp(&SUB_FOLD_SPEC)
}

static CHEBY_BRASS_SPEC: ThreeLayerMlpSpec = ThreeLayerMlpSpec {
    in_dim: 5,
    h1: 10,
    h2: 10,
    out_dim: 4,
    w0: &SIREN_W0,
    b0: &SIREN_B0,
    act0: act_siren_42,
    w1: &SIREN_W1,
    b1: &SIREN_B1,
    act1: act_siren_22,
    w2: &SIREN_W2,
    act2: act_tanh,
    name: "Cheby Brass Fold",
    gear_type: None,
    arch: "SIREN",
    sample_rate: None,
};

/// `ChebyBrassFold` (`manifold/neural-mlp` preset 4): high-order Chebyshev-style SIREN folder.
pub fn cheby_brass_fold() -> MlpModel {
    build_calibrated_3layer_mlp(&CHEBY_BRASS_SPEC)
}

static CHAOS_MACRO_SPEC: ThreeLayerMlpSpec = ThreeLayerMlpSpec {
    in_dim: 4,
    h1: 8,
    h2: 8,
    out_dim: 4,
    w0: &MACRO_W0,
    b0: &MACRO_B0,
    act0: act_siren_19,
    w1: &MACRO_W1,
    b1: &MACRO_B1,
    act1: act_tanh,
    w2: &MACRO_W2,
    act2: act_tanh,
    name: "Chaos Attractor Map",
    gear_type: None,
    arch: "SIREN",
    sample_rate: None,
};

/// `ChaosAttractorMap` (`manifold/neural-mlp` preset 5): expressive nonlinear 4D->4D SIREN macro map.
pub fn chaos_attractor_map() -> MlpModel {
    build_calibrated_3layer_mlp(&CHAOS_MACRO_SPEC)
}
