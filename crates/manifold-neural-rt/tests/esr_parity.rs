//! Independent `f64` reference parity & Error-to-Signal Ratio (ESR) verification suite.
//!
//! Verifies:
//! - Elementary math approximations (`fast_tanh_f32`, `fast_sigmoid_f32`, `fast_exp_f32`,
//!   `nam_fast_tanh_f32`, `silu_f32`, `exp_sigmoid_f32`, `fast_sin_f32`)
//! - Packed GEMM & causal/grouped/depthwise Conv1D
//! - NAM WaveNet v0.5 (gated, multi-LayerArray, trailing `_head_scale`)
//! - NAM WaveNet v0.7 (blended, all 8 FiLM hooks, `head1x1`, nested `condition_dsp`)
//! - NAM LSTM (multi-layer with non-zero trained `h_0, c_0` + `reset()` parity)
//! - AIDA-X `.aidax` GRU (canonical `(z, r, n)`, distinct `b_ih` & `b_hh`, `in_skip`)
//! - GuitarML Proteus `.json` LSTM & GRU (PyTorch `state_dict`, `(r,z,n)->(z,r,n)`, unconditional skip)
//! - MLP / SIREN & every `Activation` variant
//! - NAM Linear FIR & `MFNN` binary round-trip across every architecture + typed blobs
//! - `BlockResampler` DC gain, latency, and rate adaptation

use manifold_neural_rt::{
    Activation, BlockResampler, CausalConv1d, DenseLayer, LoadError, MfnnKind, MlpModel,
    ModelMetadata, NeuralEffectModel, PackedMatrix, decode_mfnn, decode_mfnn_blob, encode_mfnn,
    encode_mfnn_blob, exp_sigmoid_f32, fast_exp_f32, fast_sigmoid_f32, fast_sin_f32, fast_tanh_f32,
    load_json_model, matmul_block, matmul_block_add, matvec, nam_fast_tanh_f32, silu_f32,
};
use serde_json::json;

/// Deterministic SplitMix64 PRNG for reproducible weights and audio test signals.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_f32(&mut self, scale: f32) -> f32 {
        let u = ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32);
        (u * 2.0 - 1.0) * scale
    }

    fn vec_f32(&mut self, len: usize, scale: f32) -> Vec<f32> {
        (0..len).map(|_| self.next_f32(scale)).collect()
    }
}

/// Error-to-Signal Ratio in dB: `10 * log10(sum((y - y_ref)^2) / sum(y_ref^2))`.
fn esr_db(actual: &[f32], reference: &[f64]) -> f64 {
    assert_eq!(actual.len(), reference.len());
    let mut err_sq = 0.0_f64;
    let mut ref_sq = 0.0_f64;
    for (&a, &r) in actual.iter().zip(reference.iter()) {
        let d = (a as f64) - r;
        err_sq += d * d;
        ref_sq += r * r;
    }
    assert!(ref_sq > 1.0e-12, "reference signal energy is near zero");
    if err_sq == 0.0 {
        -200.0
    } else {
        10.0 * (err_sq / ref_sq).log10()
    }
}

/// Mixed chirp + impulse + broadband noise test signal.
fn make_test_signal(len: usize, seed: u64) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let mut sig = Vec::with_capacity(len);
    for i in 0..len {
        let t = (i as f64) / (len as f64);
        let chirp = 0.4 * (2.0 * std::f64::consts::PI * (4.0 * t + 32.0 * t * t)).sin();
        let impulse = if i == 17 { 0.85 } else { 0.0 };
        let noise = rng.next_f32(0.2) as f64;
        sig.push((chirp + impulse + noise) as f32);
    }
    sig
}

/// Process a signal through `model` using irregular chunk sizes to verify block-size invariance.
fn run_chunked(model: &mut NeuralEffectModel, input: &[f32], chunks: &[usize]) -> Vec<f32> {
    let in_ch = model.input_channels();
    let out_ch = model.output_channels();
    let frames = input.len() / in_ch;
    let mut output = vec![0.0_f32; frames * out_ch];
    let mut pos = 0;
    let mut ci = 0;
    while pos < frames {
        let n = chunks[ci % chunks.len()].min(frames - pos);
        model.process_block(
            &input[pos * in_ch..(pos + n) * in_ch],
            &[],
            &mut output[pos * out_ch..(pos + n) * out_ch],
        );
        pos += n;
        ci += 1;
    }
    output
}

fn ulp_diff_f32(a: f32, b: f32) -> u32 {
    if a == b {
        return 0;
    }
    let ia = a.to_bits() as i32;
    let ib = b.to_bits() as i32;
    let oa = if ia < 0 { i32::MIN - ia } else { ia };
    let ob = if ib < 0 { i32::MIN - ib } else { ib };
    oa.abs_diff(ob)
}

// ============================================================================
// 1. Elementary Math Parity Tests
// ============================================================================

#[test]
fn test_math_esr_and_ulp() {
    // fast_tanh_f32 vs f64::tanh
    let n = 20_000;
    let mut tanh_actual = Vec::with_capacity(n);
    let mut tanh_ref = Vec::with_capacity(n);
    let mut max_tanh_ulp = 0_u32;
    let mut worst_x = 0.0_f32;
    for i in 0..n {
        let x = -8.0_f32 + 16.0_f32 * (i as f32) / ((n - 1) as f32);
        let y = fast_tanh_f32(x);
        let r = (x as f64).tanh();
        tanh_actual.push(y);
        tanh_ref.push(r);
        let u = ulp_diff_f32(y, r as f32);
        if u > max_tanh_ulp {
            max_tanh_ulp = u;
            worst_x = x;
        }
    }
    let tanh_esr = esr_db(&tanh_actual, &tanh_ref);
    eprintln!(
        "fast_tanh_f32: ESR={tanh_esr:.2} dB, max_ulp={max_tanh_ulp} at x={worst_x} (y={}, ref={})",
        fast_tanh_f32(worst_x),
        (worst_x as f64).tanh() as f32
    );
    assert!(
        tanh_esr < -130.0,
        "fast_tanh_f32 ESR {tanh_esr:.2} dB >= -130 dB"
    );
    assert!(
        max_tanh_ulp <= 6,
        "fast_tanh_f32 max ULP {max_tanh_ulp} > 6 at x={worst_x}"
    );
    assert_eq!(fast_tanh_f32(8.0), 1.0);
    assert_eq!(fast_tanh_f32(-8.0), -1.0);
    assert_eq!(fast_tanh_f32(f32::INFINITY), 1.0);
    assert_eq!(fast_tanh_f32(f32::NEG_INFINITY), -1.0);
    assert_eq!(fast_tanh_f32(f32::NAN), 0.0);

    // nam_fast_tanh_f32 vs f64 NAM reference
    let mut nam_actual = Vec::with_capacity(n);
    let mut nam_ref = Vec::with_capacity(n);
    for i in 0..n {
        let x = -20.0_f32 + 40.0_f32 * (i as f32) / ((n - 1) as f32);
        nam_actual.push(nam_fast_tanh_f32(x));
        let xd = x as f64;
        let ax = xd.abs();
        let x2 = xd * xd;
        let r = xd
            * (2.45550750702956
                + 2.45550750702956 * ax
                + (0.893229853513558 + 0.821226666969744 * ax) * x2)
            / (2.44506634652299
                + (2.44506634652299 + x2) * (xd + 0.814642734961073 * xd * ax).abs());
        nam_ref.push(r);
    }
    let nam_esr = esr_db(&nam_actual, &nam_ref);
    assert!(
        nam_esr < -130.0,
        "nam_fast_tanh_f32 ESR {nam_esr:.2} dB >= -130 dB"
    );
    assert!(nam_fast_tanh_f32(1.0e12).is_finite());
    assert!(nam_fast_tanh_f32(-1.0e12).is_finite());
    assert_eq!(nam_fast_tanh_f32(f32::NAN), 0.0);

    // fast_exp_f32 vs f64::exp
    let mut exp_actual = Vec::with_capacity(n);
    let mut exp_ref = Vec::with_capacity(n);
    let mut max_exp_ulp = 0_u32;
    for i in 0..n {
        let x = -15.0_f32 + 30.0_f32 * (i as f32) / ((n - 1) as f32);
        let y = fast_exp_f32(x);
        let r = (x as f64).exp();
        exp_actual.push(y);
        exp_ref.push(r);
        max_exp_ulp = max_exp_ulp.max(ulp_diff_f32(y, r as f32));
    }
    // Check ULP over wider normal range [-87, 88].
    for i in 0..5000 {
        let x = -87.0_f32 + 175.0_f32 * (i as f32) / 4999.0;
        let y = fast_exp_f32(x);
        let r = (x as f64).exp() as f32;
        max_exp_ulp = max_exp_ulp.max(ulp_diff_f32(y, r));
    }
    let exp_esr = esr_db(&exp_actual, &exp_ref);
    assert!(
        exp_esr < -125.0,
        "fast_exp_f32 ESR {exp_esr:.2} dB >= -125 dB"
    );
    assert!(max_exp_ulp <= 8, "fast_exp_f32 max ULP {max_exp_ulp} > 8");
    assert_eq!(fast_exp_f32(-90.0), 0.0);
    assert!(fast_exp_f32(100.0).is_finite());

    // fast_sigmoid_f32 vs f64 logistic
    let mut sig_actual = Vec::with_capacity(n);
    let mut sig_ref = Vec::with_capacity(n);
    for i in 0..n {
        let x = -20.0_f32 + 40.0_f32 * (i as f32) / ((n - 1) as f32);
        sig_actual.push(fast_sigmoid_f32(x));
        sig_ref.push(1.0 / (1.0 + (-(x as f64)).exp()));
    }
    let sig_esr = esr_db(&sig_actual, &sig_ref);
    assert!(
        sig_esr < -140.0,
        "fast_sigmoid_f32 ESR {sig_esr:.2} dB >= -140 dB"
    );
    assert_eq!(fast_sigmoid_f32(-90.0), 0.0);
    assert_eq!(fast_sigmoid_f32(90.0), 1.0);

    // silu_f32, exp_sigmoid_f32, fast_sin_f32
    let mut silu_a = Vec::new();
    let mut silu_r = Vec::new();
    let mut esig_a = Vec::new();
    let mut esig_r = Vec::new();
    let mut sin_a = Vec::new();
    let mut sin_r = Vec::new();
    for i in 0..2000 {
        let x = -10.0_f32 + 20.0_f32 * (i as f32) / 1999.0;
        let xd = x as f64;
        let s = 1.0 / (1.0 + (-xd).exp());
        silu_a.push(silu_f32(x));
        silu_r.push(xd * s);
        esig_a.push(exp_sigmoid_f32(x));
        esig_r.push(2.0 * s.powf(10.0_f64.ln()) + 1.0e-7);
        let arg = 30.0_f32 * x;
        sin_a.push(fast_sin_f32(arg));
        sin_r.push((arg as f64).sin());
    }
    let silu_esr = esr_db(&silu_a, &silu_r);
    let esig_esr = esr_db(&esig_a, &esig_r);
    let sin_esr = esr_db(&sin_a, &sin_r);
    eprintln!(
        "math ESRs: fast_tanh={tanh_esr:.2} dB, nam_fast_tanh={nam_esr:.2} dB, fast_exp={exp_esr:.2} dB (max_ulp={max_exp_ulp}), fast_sigmoid={sig_esr:.2} dB, silu={silu_esr:.2} dB, exp_sigmoid={esig_esr:.2} dB, fast_sin={sin_esr:.2} dB"
    );
    assert!(silu_esr < -130.0);
    assert!(esig_esr < -125.0);
    assert!(sin_esr < -125.0);

    // Activation name + JSON parsing
    for name in [
        "Tanh",
        "Fasttanh",
        "Hardtanh",
        "ReLU",
        "LeakyReLU",
        "PReLU",
        "Sigmoid",
        "SiLU",
        "Hardswish",
        "LeakyHardtanh",
        "Softsign",
        "tanh",
        "fast_tanh",
        "leaky_relu",
        "hard_swish",
        "leaky_hard_tanh",
        "siren",
    ] {
        assert!(
            Activation::from_name(name).is_some(),
            "failed to parse activation name '{name}'"
        );
    }
    assert_eq!(
        Activation::from_json_value(&json!({"type": "LeakyReLU", "negative_slope": 0.2})),
        Some(Activation::LeakyReLU(0.2))
    );
    assert_eq!(
        Activation::from_json_value(&json!({"type": "PReLU", "negative_slopes": [0.1, 0.3]})),
        Some(Activation::PReLU(vec![0.1, 0.3]))
    );
    assert_eq!(
        Activation::from_json_value(&json!({
            "type": "LeakyHardtanh",
            "min_val": -0.8,
            "max_val": 0.9,
            "min_slope": 0.05,
            "max_slope": 0.02
        })),
        Some(Activation::LeakyHardTanh {
            min_val: -0.8,
            max_val: 0.9,
            min_slope: 0.05,
            max_slope: 0.02,
        })
    );
}

// ============================================================================
// 2. Packed GEMM & Conv1D Parity
// ============================================================================

#[test]
fn test_gemm_and_conv1d_parity() {
    let mut rng = Rng::new(101);
    for &(rows, cols, frames) in &[(1, 3, 1), (7, 5, 5), (8, 8, 8), (13, 11, 19), (19, 7, 33)] {
        let w = rng.vec_f32(rows * cols, 0.5);
        let b = rng.vec_f32(rows, 0.2);
        let x = rng.vec_f32(frames * cols, 0.8);
        let pm = PackedMatrix::from_row_major(rows, cols, &w);
        assert_eq!(pm.to_row_major(), w);

        // Verify from_col_major equivalence.
        let mut w_cm = vec![0.0_f32; rows * cols];
        for r in 0..rows {
            for c in 0..cols {
                w_cm[c * rows + r] = w[r * cols + c];
            }
        }
        assert_eq!(PackedMatrix::from_col_major(rows, cols, &w_cm), pm);

        let mut out = vec![0.0_f32; frames * rows];
        matmul_block(&pm, &x, cols, frames, Some(&b), &mut out, rows);
        let mut out_add = vec![1.25_f32; frames * rows];
        matmul_block_add(&pm, &x, cols, frames, Some(&b), &mut out_add, rows);

        let mut out_ref = Vec::with_capacity(frames * rows);
        let mut out_add_ref = Vec::with_capacity(frames * rows);
        for f in 0..frames {
            for r in 0..rows {
                let mut acc = b[r] as f64;
                for c in 0..cols {
                    acc += (w[r * cols + c] as f64) * (x[f * cols + c] as f64);
                }
                out_ref.push(acc);
                out_add_ref.push(1.25 + acc);
            }
        }
        assert!(esr_db(&out, &out_ref) < -125.0);
        assert!(esr_db(&out_add, &out_add_ref) < -125.0);

        // Single-frame matvec check
        let mut mv_out = vec![0.0_f32; rows];
        matvec(&pm, &x[..cols], Some(&b), &mut mv_out);
        assert!(esr_db(&mv_out, &out_ref[..rows]) < -125.0);
    }

    // CausalConv1d: general, grouped, and depthwise over 600 frames (forcing ring rewinds!)
    for &(in_c, out_c, k, d, g) in &[(4, 6, 3, 4, 1), (4, 6, 3, 8, 2), (4, 4, 5, 16, 4)] {
        let in_pg = in_c / g;
        let out_pg = out_c / g;
        let w = rng.vec_f32(out_c * in_pg * k, 0.35);
        let b = rng.vec_f32(out_c, 0.15);
        let mut conv =
            CausalConv1d::from_pytorch_weights(in_c, out_c, k, d, g, &w, Some(b.clone()), 32)
                .unwrap();
        assert_eq!(conv.to_pytorch_weights(), w);

        let frames = 600;
        let x = rng.vec_f32(frames * in_c, 0.7);
        let mut y = vec![0.0_f32; frames * out_c];

        // Process in irregular chunks across ring buffer rewinds.
        let mut pos = 0;
        let chunks = [1, 7, 19, 32, 65];
        let mut ci = 0;
        while pos < frames {
            let n = chunks[ci % chunks.len()].min(frames - pos);
            conv.process_block(&x[pos * in_c..], in_c, n, &mut y[pos * out_c..], out_c);
            pos += n;
            ci += 1;
        }

        // Naive f64 reference
        let mut y_ref = vec![0.0_f64; frames * out_c];
        for t in 0..frames {
            for o in 0..out_c {
                let grp = o / out_pg;
                let mut acc = b[o] as f64;
                for j in 0..in_pg {
                    let c_in = grp * in_pg + j;
                    for ki in 0..k {
                        let delay = (k - 1 - ki) * d;
                        if t >= delay {
                            let xv = x[(t - delay) * in_c + c_in] as f64;
                            let wv = w[(o * in_pg + j) * k + ki] as f64;
                            acc += wv * xv;
                        }
                    }
                }
                y_ref[t * out_c + o] = acc;
            }
        }
        let db = esr_db(&y, &y_ref);
        assert!(
            db < -125.0,
            "CausalConv1d(in={in_c},out={out_c},k={k},d={d},g={g}) ESR {db:.2} dB"
        );
    }
}

// ============================================================================
// Independent f64 Reference Helpers for Neural Architectures
// ============================================================================

fn ref_sigmoid_f64(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

fn ref_nam_fast_tanh_f64(x: f64) -> f64 {
    let x = x.clamp(-20.0, 20.0);
    let ax = x.abs();
    let x2 = x * x;
    x * (2.45550750702956
        + 2.45550750702956 * ax
        + (0.893229853513558 + 0.821226666969744 * ax) * x2)
        / (2.44506634652299 + (2.44506634652299 + x2) * (x + 0.814642734961073 * x * ax).abs())
}

fn ref_act_f64(act: &Activation, x: f64, ch: usize) -> f64 {
    match act {
        Activation::Identity => x,
        Activation::Tanh => x.tanh(),
        Activation::FastTanh => ref_nam_fast_tanh_f64(x),
        Activation::HardTanh => x.clamp(-1.0, 1.0),
        Activation::ReLU => x.max(0.0),
        Activation::LeakyReLU(s) => {
            if x >= 0.0 {
                x
            } else {
                (*s as f64) * x
            }
        }
        Activation::PReLU(slopes) => {
            if x >= 0.0 {
                x
            } else {
                let s = slopes.get(ch).copied().unwrap_or(slopes[0]) as f64;
                s * x
            }
        }
        Activation::Sigmoid => ref_sigmoid_f64(x),
        Activation::SiLU => x * ref_sigmoid_f64(x),
        Activation::HardSwish => {
            if x <= -3.0 {
                0.0
            } else if x >= 3.0 {
                x
            } else {
                x * (x + 3.0) / 6.0
            }
        }
        Activation::LeakyHardTanh {
            min_val,
            max_val,
            min_slope,
            max_slope,
        } => {
            let mn = *min_val as f64;
            let mx = *max_val as f64;
            if x < mn {
                mn + (x - mn) * (*min_slope as f64)
            } else if x > mx {
                mx + (x - mx) * (*max_slope as f64)
            } else {
                x
            }
        }
        Activation::Softsign => x / (1.0 + x.abs()),
        Activation::Siren(w0) => ((*w0 as f64) * x).sin(),
    }
}

/// Naive `f64` 1x1 conv over `[frames][in_c]` -> `[frames][out_c]` (PyTorch layout).
fn ref_conv1x1(
    input: &[f64],
    frames: usize,
    in_c: usize,
    out_c: usize,
    groups: usize,
    w: &[f32],
    b: Option<&[f32]>,
) -> Vec<f64> {
    let in_pg = in_c / groups;
    let out_pg = out_c / groups;
    let mut out = vec![0.0_f64; frames * out_c];
    for t in 0..frames {
        for o in 0..out_c {
            let g = o / out_pg;
            let mut acc = b.map_or(0.0, |bs| bs[o] as f64);
            for j in 0..in_pg {
                acc += (w[o * in_pg + j] as f64) * input[t * in_c + g * in_pg + j];
            }
            out[t * out_c + o] = acc;
        }
    }
    out
}

/// Naive `f64` causal dilated Conv1D over `[frames][in_c]` -> `[frames][out_c]`.
#[allow(clippy::too_many_arguments)]
fn ref_conv1d(
    input: &[f64],
    frames: usize,
    in_c: usize,
    out_c: usize,
    k: usize,
    d: usize,
    groups: usize,
    w: &[f32],
    b: Option<&[f32]>,
) -> Vec<f64> {
    let in_pg = in_c / groups;
    let out_pg = out_c / groups;
    let mut out = vec![0.0_f64; frames * out_c];
    for t in 0..frames {
        for o in 0..out_c {
            let g = o / out_pg;
            let mut acc = b.map_or(0.0, |bs| bs[o] as f64);
            for j in 0..in_pg {
                let c_in = g * in_pg + j;
                for ki in 0..k {
                    let delay = (k - 1 - ki) * d;
                    if t >= delay {
                        acc +=
                            (w[(o * in_pg + j) * k + ki] as f64) * input[(t - delay) * in_c + c_in];
                    }
                }
            }
            out[t * out_c + o] = acc;
        }
    }
    out
}

/// Naive `f64` FiLM modulation in place.
#[allow(clippy::too_many_arguments)]
fn ref_film(
    data: &mut [f64],
    cond: &[f64],
    frames: usize,
    dim: usize,
    cond_dim: usize,
    shift: bool,
    w: &[f32],
    b: &[f32],
) {
    let out_c = if shift { 2 * dim } else { dim };
    let params = ref_conv1x1(cond, frames, cond_dim, out_c, 1, w, Some(b));
    for t in 0..frames {
        for c in 0..dim {
            let scale = params[t * out_c + c];
            if shift {
                let sh = params[t * out_c + dim + c];
                data[t * dim + c] = data[t * dim + c] * scale + sh;
            } else {
                data[t * dim + c] *= scale;
            }
        }
    }
}

struct RefWeightIter<'a> {
    w: &'a [f32],
    pos: usize,
}

impl<'a> RefWeightIter<'a> {
    fn new(w: &'a [f32]) -> Self {
        Self { w, pos: 0 }
    }
    fn take(&mut self, n: usize) -> &'a [f32] {
        let s = &self.w[self.pos..self.pos + n];
        self.pos += n;
        s
    }
    fn take_one(&mut self) -> f32 {
        let v = self.w[self.pos];
        self.pos += 1;
        v
    }
}

#[derive(Clone)]
struct RefLayerArraySpec {
    input_size: usize,
    condition_size: usize,
    head_size: usize,
    channels: usize,
    bottleneck: usize,
    kernel_size: usize,
    dilations: Vec<usize>,
    activation: Activation,
    secondary_act: Activation,
    gating: &'static str, // "none", "gated", "blended"
    head_bias: bool,
    head1x1_out: Option<usize>,
    films: [(bool, bool); 8], // (active, shift) for all 8 FiLM hooks
}

fn ref_run_wavenet(
    arrays: &[RefLayerArraySpec],
    weights: &[f32],
    input: &[f64],
    condition: &[f64],
    frames: usize,
) -> Vec<f64> {
    let mut it = RefWeightIter::new(weights);
    let mut layer_x = input.to_vec();
    let mut head_prev: Option<Vec<f64>> = None;

    for arr in arrays {
        let head_in_ch = arr.head1x1_out.unwrap_or(arr.bottleneck);
        let rech_w = it.take(arr.channels * arr.input_size);
        let mut x = ref_conv1x1(
            &layer_x,
            frames,
            arr.input_size,
            arr.channels,
            1,
            rech_w,
            None,
        );
        let mut head_accum = head_prev.unwrap_or_else(|| vec![0.0_f64; frames * head_in_ch]);

        let dual = arr.gating != "none";
        let conv_out_c = if dual {
            2 * arr.bottleneck
        } else {
            arr.bottleneck
        };

        for &dil in &arr.dilations {
            let conv_w = it.take(conv_out_c * arr.channels * arr.kernel_size);
            let conv_b = it.take(conv_out_c);
            let mixin_w = it.take(conv_out_c * arr.condition_size);
            let l1x1_w = it.take(arr.channels * arr.bottleneck);
            let l1x1_b = it.take(arr.channels);
            let h1x1 = arr
                .head1x1_out
                .map(|ho| (it.take(ho * arr.bottleneck), it.take(ho)));

            let film_dims = [
                arr.channels,
                conv_out_c,
                arr.condition_size,
                conv_out_c,
                conv_out_c,
                arr.bottleneck,
                arr.channels,
                head_in_ch,
            ];
            type FilmWeights<'a> = Option<(&'a [f32], &'a [f32], bool)>;
            let mut film_wb: [FilmWeights<'_>; 8] = [None; 8];
            for fi in 0..8 {
                let (active, shift) = arr.films[fi];
                if active {
                    let od = if shift {
                        2 * film_dims[fi]
                    } else {
                        film_dims[fi]
                    };
                    let fw = it.take(od * arr.condition_size);
                    let fb = it.take(od);
                    film_wb[fi] = Some((fw, fb, shift));
                }
            }

            // Forward pass
            let mut conv_in = x.clone();
            if let Some((fw, fb, sh)) = film_wb[0] {
                ref_film(
                    &mut conv_in,
                    condition,
                    frames,
                    arr.channels,
                    arr.condition_size,
                    sh,
                    fw,
                    fb,
                );
            }
            let mut z = ref_conv1d(
                &conv_in,
                frames,
                arr.channels,
                conv_out_c,
                arr.kernel_size,
                dil,
                1,
                conv_w,
                Some(conv_b),
            );
            if let Some((fw, fb, sh)) = film_wb[1] {
                ref_film(
                    &mut z,
                    condition,
                    frames,
                    conv_out_c,
                    arr.condition_size,
                    sh,
                    fw,
                    fb,
                );
            }

            let mut mix_in = condition.to_vec();
            if let Some((fw, fb, sh)) = film_wb[2] {
                ref_film(
                    &mut mix_in,
                    condition,
                    frames,
                    arr.condition_size,
                    arr.condition_size,
                    sh,
                    fw,
                    fb,
                );
            }
            let mut m = ref_conv1x1(
                &mix_in,
                frames,
                arr.condition_size,
                conv_out_c,
                1,
                mixin_w,
                None,
            );
            if let Some((fw, fb, sh)) = film_wb[3] {
                ref_film(
                    &mut m,
                    condition,
                    frames,
                    conv_out_c,
                    arr.condition_size,
                    sh,
                    fw,
                    fb,
                );
            }
            for i in 0..z.len() {
                z[i] += m[i];
            }
            if let Some((fw, fb, sh)) = film_wb[4] {
                ref_film(
                    &mut z,
                    condition,
                    frames,
                    conv_out_c,
                    arr.condition_size,
                    sh,
                    fw,
                    fb,
                );
            }

            let mut act_out = vec![0.0_f64; frames * arr.bottleneck];
            for t in 0..frames {
                for c in 0..arr.bottleneck {
                    act_out[t * arr.bottleneck + c] = match arr.gating {
                        "none" => ref_act_f64(&arr.activation, z[t * arr.bottleneck + c], c),
                        "gated" => {
                            let a = ref_act_f64(&arr.activation, z[t * conv_out_c + c], c);
                            let g = ref_act_f64(
                                &arr.secondary_act,
                                z[t * conv_out_c + arr.bottleneck + c],
                                c,
                            );
                            a * g
                        }
                        "blended" => {
                            let pre = z[t * conv_out_c + c];
                            let alpha = ref_act_f64(
                                &arr.secondary_act,
                                z[t * conv_out_c + arr.bottleneck + c],
                                c,
                            );
                            alpha * ref_act_f64(&arr.activation, pre, c) + (1.0 - alpha) * pre
                        }
                        _ => unreachable!(),
                    };
                }
            }
            if let Some((fw, fb, sh)) = film_wb[5] {
                ref_film(
                    &mut act_out,
                    condition,
                    frames,
                    arr.bottleneck,
                    arr.condition_size,
                    sh,
                    fw,
                    fb,
                );
            }

            let mut res = ref_conv1x1(
                &act_out,
                frames,
                arr.bottleneck,
                arr.channels,
                1,
                l1x1_w,
                Some(l1x1_b),
            );
            if let Some((fw, fb, sh)) = film_wb[6] {
                ref_film(
                    &mut res,
                    condition,
                    frames,
                    arr.channels,
                    arr.condition_size,
                    sh,
                    fw,
                    fb,
                );
            }
            for i in 0..x.len() {
                x[i] += res[i];
            }

            let mut hc = if let Some((hw, hb)) = h1x1 {
                ref_conv1x1(
                    &act_out,
                    frames,
                    arr.bottleneck,
                    head_in_ch,
                    1,
                    hw,
                    Some(hb),
                )
            } else {
                act_out
            };
            if let Some((fw, fb, sh)) = film_wb[7] {
                ref_film(
                    &mut hc,
                    condition,
                    frames,
                    head_in_ch,
                    arr.condition_size,
                    sh,
                    fw,
                    fb,
                );
            }
            for i in 0..head_accum.len() {
                head_accum[i] += hc[i];
            }
        }

        let hr_w = it.take(arr.head_size * head_in_ch);
        let hr_b = if arr.head_bias {
            Some(it.take(arr.head_size))
        } else {
            None
        };
        head_prev = Some(ref_conv1x1(
            &head_accum,
            frames,
            head_in_ch,
            arr.head_size,
            1,
            hr_w,
            hr_b,
        ));
        layer_x = x;
    }

    let head_scale = it.take_one() as f64;
    assert_eq!(it.pos, weights.len());
    let mut out = head_prev.unwrap();
    for v in &mut out {
        *v *= head_scale;
    }
    out
}

fn count_wavenet_weights(arrays: &[RefLayerArraySpec]) -> usize {
    let mut n = 0;
    for arr in arrays {
        let head_in_ch = arr.head1x1_out.unwrap_or(arr.bottleneck);
        n += arr.channels * arr.input_size;
        let dual = arr.gating != "none";
        let conv_out_c = if dual {
            2 * arr.bottleneck
        } else {
            arr.bottleneck
        };
        let film_dims = [
            arr.channels,
            conv_out_c,
            arr.condition_size,
            conv_out_c,
            conv_out_c,
            arr.bottleneck,
            arr.channels,
            head_in_ch,
        ];
        for _ in &arr.dilations {
            n += conv_out_c * arr.channels * arr.kernel_size + conv_out_c;
            n += conv_out_c * arr.condition_size;
            n += arr.channels * arr.bottleneck + arr.channels;
            if let Some(ho) = arr.head1x1_out {
                n += ho * arr.bottleneck + ho;
            }
            for fi in 0..8 {
                let (active, shift) = arr.films[fi];
                if active {
                    let od = if shift {
                        2 * film_dims[fi]
                    } else {
                        film_dims[fi]
                    };
                    n += od * arr.condition_size + od;
                }
            }
        }
        n += arr.head_size * head_in_ch;
        if arr.head_bias {
            n += arr.head_size;
        }
    }
    n + 1 // trailing _head_scale
}

// ============================================================================
// 3. NAM WaveNet v0.5 Gated Parity
// ============================================================================

#[test]
fn test_nam_wavenet_v05_gated_esr() {
    let mut rng = Rng::new(2025);
    let specs = vec![
        RefLayerArraySpec {
            input_size: 1,
            condition_size: 1,
            head_size: 6,
            channels: 8,
            bottleneck: 8,
            kernel_size: 3,
            dilations: vec![1, 2, 4, 8],
            activation: Activation::Tanh,
            secondary_act: Activation::Sigmoid,
            gating: "gated",
            head_bias: false,
            head1x1_out: None,
            films: [(false, true); 8],
        },
        RefLayerArraySpec {
            input_size: 8,
            condition_size: 1,
            head_size: 1,
            channels: 6,
            bottleneck: 6,
            kernel_size: 3,
            dilations: vec![1, 2, 4, 8],
            activation: Activation::FastTanh,
            secondary_act: Activation::Sigmoid,
            gating: "gated",
            head_bias: true,
            head1x1_out: None,
            films: [(false, true); 8],
        },
    ];

    let total_w = count_wavenet_weights(&specs);
    let mut weights = rng.vec_f32(total_w, 0.22);
    *weights.last_mut().unwrap() = 0.05; // _head_scale

    let nam_json = json!({
        "version": "0.5.4",
        "architecture": "WaveNet",
        "sample_rate": 48000.0,
        "metadata": {
            "name": "TestAmp v0.5",
            "gear_type": "amp",
            "input_level_dbu": 12.0,
            "output_level_dbu": 10.5,
            "loudness": -18.2
        },
        "config": {
            "layers": [
                {
                    "input_size": 1,
                    "condition_size": 1,
                    "head_size": 6,
                    "channels": 8,
                    "kernel_size": 3,
                    "dilations": [1, 2, 4, 8],
                    "activation": "Tanh",
                    "gated": true,
                    "head_bias": false
                },
                {
                    "input_size": 8,
                    "condition_size": 1,
                    "head_size": 1,
                    "channels": 6,
                    "kernel_size": 3,
                    "dilations": [1, 2, 4, 8],
                    "activation": "Fasttanh",
                    "gated": true,
                    "head_bias": true
                }
            ],
            "head": null,
            "head_scale": 0.05
        },
        "weights": weights
    });

    let bytes = serde_json::to_vec(&nam_json).unwrap();
    let mut model = load_json_model(&bytes).unwrap();
    assert_eq!(model.expected_sample_rate(), Some(48000.0));
    assert_eq!(model.metadata().name.as_deref(), Some("TestAmp v0.5"));
    assert_eq!(model.metadata().input_level_dbu, Some(12.0));
    assert_eq!(model.metadata().loudness, Some(-18.2));

    let sig = make_test_signal(512, 77);
    let sig_f64: Vec<f64> = sig.iter().map(|&v| v as f64).collect();
    let ref_out = ref_run_wavenet(&specs, &weights, &sig_f64, &sig_f64, sig.len());
    let actual = run_chunked(&mut model, &sig, &[1, 7, 13, 64, 128, 299]);

    let db = esr_db(&actual, &ref_out);
    eprintln!("NAM WaveNet v0.5 gated ESR: {db:.2} dB");
    assert!(
        db < -100.0,
        "NAM WaveNet v0.5 gated ESR {db:.2} dB >= -100 dB"
    );

    // Verify exact cursor weight validation & semver rejection.
    let mut bad_w = nam_json.clone();
    bad_w["weights"].as_array_mut().unwrap().pop();
    assert!(matches!(
        load_json_model(&serde_json::to_vec(&bad_w).unwrap()),
        Err(LoadError::WeightCountMismatch { .. })
    ));
    let mut bad_ver = nam_json;
    bad_ver["version"] = json!("1.0.0");
    assert!(matches!(
        load_json_model(&serde_json::to_vec(&bad_ver).unwrap()),
        Err(LoadError::UnsupportedVersion(_))
    ));
}

// ============================================================================
// 4. NAM WaveNet v0.7 Blended + All 8 FiLMs + head1x1 + condition_dsp Parity
// ============================================================================

#[test]
fn test_nam_wavenet_v07_blended_film_cond_dsp_esr() {
    let mut rng = Rng::new(3031);

    // Nested condition_dsp: 1 -> 2 channels WaveNet with its OWN weights.
    let cond_specs = vec![RefLayerArraySpec {
        input_size: 1,
        condition_size: 1,
        head_size: 2,
        channels: 4,
        bottleneck: 4,
        kernel_size: 3,
        dilations: vec![1, 2],
        activation: Activation::Tanh,
        secondary_act: Activation::Sigmoid,
        gating: "none",
        head_bias: true,
        head1x1_out: None,
        films: [(false, true); 8],
    }];
    let cond_w_len = count_wavenet_weights(&cond_specs);
    let mut cond_weights = rng.vec_f32(cond_w_len, 0.25);
    *cond_weights.last_mut().unwrap() = 0.2;

    // Parent v0.7 WaveNet: blended gating, bottleneck != channels, head1x1, ALL 8 FiLMs!
    let parent_specs = vec![RefLayerArraySpec {
        input_size: 1,
        condition_size: 2,
        head_size: 1,
        channels: 6,
        bottleneck: 4,
        kernel_size: 3,
        dilations: vec![1, 2, 4],
        activation: Activation::SiLU,
        secondary_act: Activation::Sigmoid,
        gating: "blended",
        head_bias: true,
        head1x1_out: Some(5),
        films: [
            (true, true),  // conv_pre
            (true, false), // conv_post (scale-only!)
            (true, true),  // input_mixin_pre
            (true, false), // input_mixin_post
            (true, true),  // activation_pre
            (true, true),  // activation_post
            (true, false), // layer1x1_post
            (true, true),  // head1x1_post
        ],
    }];
    let parent_w_len = count_wavenet_weights(&parent_specs);
    let mut parent_weights = rng.vec_f32(parent_w_len, 0.2);
    *parent_weights.last_mut().unwrap() = 0.15;

    let v07_json = json!({
        "version": "0.7.0",
        "architecture": "WaveNet",
        "sample_rate": 48000.0,
        "config": {
            "condition_dsp": {
                "version": "0.5.4",
                "architecture": "WaveNet",
                "config": {
                    "layers": [{
                        "input_size": 1,
                        "condition_size": 1,
                        "head_size": 2,
                        "channels": 4,
                        "kernel_size": 3,
                        "dilations": [1, 2],
                        "activation": "Tanh",
                        "gated": false,
                        "head_bias": true
                    }],
                    "head": null,
                    "head_scale": 0.2
                },
                "weights": cond_weights
            },
            "layers": [{
                "input_size": 1,
                "condition_size": 2,
                "head_size": 1,
                "channels": 6,
                "bottleneck": 4,
                "kernel_size": 3,
                "dilations": [1, 2, 4],
                "activation": "SiLU",
                "secondary_activation": "Sigmoid",
                "gating_mode": "blended",
                "head_bias": true,
                "head1x1": { "active": true, "out_channels": 5, "groups": 1 },
                "conv_pre_film": { "active": true, "shift": true, "groups": 1 },
                "conv_post_film": { "active": true, "shift": false, "groups": 1 },
                "input_mixin_pre_film": { "active": true, "shift": true, "groups": 1 },
                "input_mixin_post_film": { "active": true, "shift": false, "groups": 1 },
                "activation_pre_film": { "active": true, "shift": true, "groups": 1 },
                "activation_post_film": { "active": true, "shift": true, "groups": 1 },
                "layer1x1_post_film": { "active": true, "shift": false, "groups": 1 },
                "head1x1_post_film": { "active": true, "shift": true, "groups": 1 }
            }],
            "head": null,
            "head_scale": 0.15
        },
        "weights": parent_weights
    });

    let mut model = load_json_model(&serde_json::to_vec(&v07_json).unwrap()).unwrap();
    let sig = make_test_signal(400, 88);
    let sig_f64: Vec<f64> = sig.iter().map(|&v| v as f64).collect();

    let cond_ref = ref_run_wavenet(&cond_specs, &cond_weights, &sig_f64, &sig_f64, sig.len());
    let ref_out = ref_run_wavenet(
        &parent_specs,
        &parent_weights,
        &sig_f64,
        &cond_ref,
        sig.len(),
    );
    let actual = run_chunked(&mut model, &sig, &[5, 31, 64, 150]);

    let db = esr_db(&actual, &ref_out);
    eprintln!("NAM WaveNet v0.7 blended+8FiLM+head1x1+cond_dsp ESR: {db:.2} dB");
    assert!(
        db < -100.0,
        "NAM WaveNet v0.7 blended+FiLM+cond_dsp ESR {db:.2} dB >= -100 dB"
    );

    // Also verify MFNN binary round-trip preserves full v0.7 + condition_dsp bit-for-bit!
    model.reset();
    let encoded = encode_mfnn(&model);
    let mut decoded = decode_mfnn(&encoded).unwrap();
    let out_orig = run_chunked(&mut model, &sig, &[64]);
    let out_dec = run_chunked(&mut decoded, &sig, &[64]);
    assert_eq!(out_orig, out_dec);
}

// ============================================================================
// 5. NAM LSTM with Non-Zero (h_0, c_0) Parity
// ============================================================================

#[test]
fn test_nam_lstm_esr_and_reset() {
    let mut rng = Rng::new(404);
    let input_size = 1;
    let hidden = 12;
    let num_layers = 2;

    let mut weights = Vec::new();
    let mut layer_params = Vec::new();
    for l in 0..num_layers {
        let lin = if l == 0 { input_size } else { hidden };
        let w = rng.vec_f32(4 * hidden * (lin + hidden), 0.25);
        let b = rng.vec_f32(4 * hidden, 0.15);
        let h0 = rng.vec_f32(hidden, 0.35); // non-zero trained initial hidden state!
        let c0 = rng.vec_f32(hidden, 0.35); // non-zero trained initial cell state!
        weights.extend_from_slice(&w);
        weights.extend_from_slice(&b);
        weights.extend_from_slice(&h0);
        weights.extend_from_slice(&c0);
        layer_params.push((lin, w, b, h0, c0));
    }
    let head_w = rng.vec_f32(hidden, 0.3);
    let head_b = rng.vec_f32(1, 0.1);
    weights.extend_from_slice(&head_w);
    weights.extend_from_slice(&head_b);

    let nam_json = json!({
        "version": "0.5.4",
        "architecture": "LSTM",
        "sample_rate": 48000.0,
        "config": {
            "num_layers": num_layers,
            "input_size": input_size,
            "hidden_size": hidden
        },
        "weights": weights
    });

    let mut model = load_json_model(&serde_json::to_vec(&nam_json).unwrap()).unwrap();
    let sig = make_test_signal(512, 55);

    // Independent f64 LSTM reference starting at trained (h_0, c_0).
    let mut hs: Vec<Vec<f64>> = layer_params
        .iter()
        .map(|p| p.3.iter().map(|&v| v as f64).collect())
        .collect();
    let mut cs: Vec<Vec<f64>> = layer_params
        .iter()
        .map(|p| p.4.iter().map(|&v| v as f64).collect())
        .collect();
    let mut ref_out = Vec::with_capacity(sig.len());

    for &sample in &sig {
        let mut x = vec![sample as f64];
        for (l, (lin, w, b, _, _)) in layer_params.iter().enumerate() {
            let cols = lin + hidden;
            let mut xh = Vec::with_capacity(cols);
            xh.extend_from_slice(&x);
            xh.extend_from_slice(&hs[l]);

            let mut gates = vec![0.0_f64; 4 * hidden];
            for r in 0..4 * hidden {
                let mut acc = b[r] as f64;
                for c in 0..cols {
                    acc += (w[r * cols + c] as f64) * xh[c];
                }
                gates[r] = acc;
            }
            for j in 0..hidden {
                let i = ref_sigmoid_f64(gates[j]);
                let f = ref_sigmoid_f64(gates[hidden + j]);
                let g = gates[2 * hidden + j].tanh();
                let o = ref_sigmoid_f64(gates[3 * hidden + j]);
                cs[l][j] = f * cs[l][j] + i * g;
                hs[l][j] = o * cs[l][j].tanh();
            }
            x = hs[l].clone();
        }
        let mut y = head_b[0] as f64;
        for j in 0..hidden {
            y += (head_w[j] as f64) * hs[num_layers - 1][j];
        }
        ref_out.push(y);
    }

    let actual_first = run_chunked(&mut model, &sig, &[1, 17, 64, 100]);
    let db = esr_db(&actual_first, &ref_out);
    eprintln!("NAM LSTM (2-layer, non-zero h0/c0) ESR: {db:.2} dB");
    assert!(db < -100.0, "NAM LSTM ESR {db:.2} dB >= -100 dB");

    // Reset MUST restore non-zero (h_0, c_0) exactly!
    model.reset();
    let actual_after_reset = run_chunked(&mut model, &sig, &[64]);
    assert_eq!(actual_first, actual_after_reset);
}

// ============================================================================
// 6. AIDA-X .aidax GRU ((z, r, n) dual-bias + in_skip) Parity
// ============================================================================

#[test]
fn test_aidax_gru_esr() {
    let mut rng = Rng::new(606);
    let in_dim = 1;
    let h = 10;

    // Keras kernel: [in_dim, 3*H], recurrent_kernel: [H, 3*H], bias: [[b_ih; 3*H], [b_hh; 3*H]]
    let k0: Vec<Vec<f32>> = (0..in_dim).map(|_| rng.vec_f32(3 * h, 0.3)).collect();
    let rk0: Vec<Vec<f32>> = (0..h).map(|_| rng.vec_f32(3 * h, 0.25)).collect();
    let b_ih0 = rng.vec_f32(3 * h, 0.4);
    let b_hh0 = rng.vec_f32(3 * h, 0.45); // intentionally distinct from b_ih0!

    let dense_k: Vec<Vec<f32>> = (0..h).map(|_| rng.vec_f32(1, 0.35)).collect();
    let dense_b = rng.vec_f32(1, 0.1);

    let aidax_json = json!({
        "in_shape": [null, null, 1],
        "in_skip": 1,
        "metadata": { "name": "AIDA-X Test GRU" },
        "layers": [
            {
                "type": "gru",
                "shape": [null, null, h],
                "weights": [k0, rk0, [b_ih0, b_hh0]]
            },
            {
                "type": "dense",
                "shape": [null, null, 1],
                "weights": [dense_k, dense_b]
            }
        ]
    });

    let mut model = load_json_model(&serde_json::to_vec(&aidax_json).unwrap()).unwrap();
    assert_eq!(model.expected_sample_rate(), Some(48_000.0));

    let sig = make_test_signal(512, 99);

    // Independent f64 Keras GRU (z, r, n) with reset_after = true + in_skip.
    let mut state = vec![0.0_f64; h];
    let mut ref_out = Vec::with_capacity(sig.len());
    for &sample in &sig {
        let x = sample as f64;
        let mut ih = vec![0.0_f64; 3 * h];
        let mut hh = vec![0.0_f64; 3 * h];
        for g in 0..3 * h {
            ih[g] = (b_ih0[g] as f64) + (k0[0][g] as f64) * x;
            let mut acc = b_hh0[g] as f64;
            for j in 0..h {
                acc += (rk0[j][g] as f64) * state[j];
            }
            hh[g] = acc;
        }
        for j in 0..h {
            let z = ref_sigmoid_f64(ih[j] + hh[j]);
            let r = ref_sigmoid_f64(ih[h + j] + hh[h + j]);
            let n = (ih[2 * h + j] + r * hh[2 * h + j]).tanh();
            state[j] = (1.0 - z) * n + z * state[j];
        }
        let mut y = (dense_b[0] as f64) + x; // in_skip = 1
        for j in 0..h {
            y += (dense_k[j][0] as f64) * state[j];
        }
        ref_out.push(y);
    }

    let actual = run_chunked(&mut model, &sig, &[1, 9, 64, 128]);
    let db = esr_db(&actual, &ref_out);
    eprintln!("AIDA-X GRU (z,r,n dual-bias + in_skip) ESR: {db:.2} dB");
    assert!(db < -100.0, "AIDA-X GRU ESR {db:.2} dB >= -100 dB");
}

// ============================================================================
// 7. GuitarML Proteus .json LSTM & GRU Parity
// ============================================================================

#[test]
fn test_proteus_lstm_and_gru_esr() {
    let mut rng = Rng::new(707);
    let sig = make_test_signal(512, 123);

    // --- 7A. Proteus LSTM ---
    {
        let h = 10;
        let w_ih: Vec<Vec<f32>> = (0..4 * h).map(|_| rng.vec_f32(1, 0.3)).collect();
        let w_hh: Vec<Vec<f32>> = (0..4 * h).map(|_| rng.vec_f32(h, 0.25)).collect();
        let b_ih = rng.vec_f32(4 * h, 0.2);
        let b_hh = rng.vec_f32(4 * h, 0.2);
        let lin_w: Vec<Vec<f32>> = vec![rng.vec_f32(h, 0.35)];
        let lin_b = rng.vec_f32(1, 0.05);

        let proteus_lstm = json!({
            "model_data": {
                "unit_type": "LSTM",
                "hidden_size": h,
                "input_size": 1,
                "output_size": 1
            },
            "state_dict": {
                "rec.weight_ih_l0": w_ih,
                "rec.weight_hh_l0": w_hh,
                "rec.bias_ih_l0": b_ih,
                "rec.bias_hh_l0": b_hh,
                "lin.weight": lin_w,
                "lin.bias": lin_b
            }
        });

        let mut model = load_json_model(&serde_json::to_vec(&proteus_lstm).unwrap()).unwrap();
        assert_eq!(model.expected_sample_rate(), Some(44_100.0));

        let mut st_h = vec![0.0_f64; h];
        let mut st_c = vec![0.0_f64; h];
        let mut ref_out = Vec::with_capacity(sig.len());
        for &sample in &sig {
            let x = sample as f64;
            let mut gates = vec![0.0_f64; 4 * h];
            for r in 0..4 * h {
                let mut acc = (b_ih[r] as f64) + (b_hh[r] as f64) + (w_ih[r][0] as f64) * x;
                for j in 0..h {
                    acc += (w_hh[r][j] as f64) * st_h[j];
                }
                gates[r] = acc;
            }
            for j in 0..h {
                let i = ref_sigmoid_f64(gates[j]);
                let f = ref_sigmoid_f64(gates[h + j]);
                let g = gates[2 * h + j].tanh();
                let o = ref_sigmoid_f64(gates[3 * h + j]);
                st_c[j] = f * st_c[j] + i * g;
                st_h[j] = o * st_c[j].tanh();
            }
            let mut y = (lin_b[0] as f64) + x; // unconditional residual skip!
            for j in 0..h {
                y += (lin_w[0][j] as f64) * st_h[j];
            }
            ref_out.push(y);
        }

        let actual = run_chunked(&mut model, &sig, &[3, 32, 128]);
        let db = esr_db(&actual, &ref_out);
        eprintln!("Proteus LSTM (PyTorch state_dict + skip) ESR: {db:.2} dB");
        assert!(db < -100.0, "Proteus LSTM ESR {db:.2} dB >= -100 dB");
    }

    // --- 7B. Proteus GRU (PyTorch (r, z, n) -> canonical (z, r, n) + dual bias + skip) ---
    {
        let h = 10;
        let w_ih: Vec<Vec<f32>> = (0..3 * h).map(|_| rng.vec_f32(1, 0.3)).collect();
        let w_hh: Vec<Vec<f32>> = (0..3 * h).map(|_| rng.vec_f32(h, 0.25)).collect();
        let b_ih = rng.vec_f32(3 * h, 0.35);
        let b_hh = rng.vec_f32(3 * h, 0.45);
        let lin_w: Vec<Vec<f32>> = vec![rng.vec_f32(h, 0.35)];
        let lin_b = rng.vec_f32(1, 0.05);

        let proteus_gru = json!({
            "model_data": {
                "unit_type": "GRU",
                "hidden_size": h,
                "input_size": 1,
                "output_size": 1
            },
            "state_dict": {
                "rec.weight_ih_l0": w_ih,
                "rec.weight_hh_l0": w_hh,
                "rec.bias_ih_l0": b_ih,
                "rec.bias_hh_l0": b_hh,
                "lin.weight": lin_w,
                "lin.bias": lin_b
            }
        });

        let mut model = load_json_model(&serde_json::to_vec(&proteus_gru).unwrap()).unwrap();
        assert_eq!(model.expected_sample_rate(), Some(44_100.0));

        // Independent f64 PyTorch nn.GRU reference: (r, z, n) gate order!
        let mut st_h = vec![0.0_f64; h];
        let mut ref_out = Vec::with_capacity(sig.len());
        for &sample in &sig {
            let x = sample as f64;
            let mut ih = vec![0.0_f64; 3 * h];
            let mut hh = vec![0.0_f64; 3 * h];
            for row in 0..3 * h {
                ih[row] = (b_ih[row] as f64) + (w_ih[row][0] as f64) * x;
                let mut acc = b_hh[row] as f64;
                for j in 0..h {
                    acc += (w_hh[row][j] as f64) * st_h[j];
                }
                hh[row] = acc;
            }
            for j in 0..h {
                let r = ref_sigmoid_f64(ih[j] + hh[j]); // PyTorch row 0..H = reset!
                let z = ref_sigmoid_f64(ih[h + j] + hh[h + j]); // PyTorch row H..2H = update!
                let n = (ih[2 * h + j] + r * hh[2 * h + j]).tanh();
                st_h[j] = (1.0 - z) * n + z * st_h[j];
            }
            let mut y = (lin_b[0] as f64) + x; // unconditional skip!
            for j in 0..h {
                y += (lin_w[0][j] as f64) * st_h[j];
            }
            ref_out.push(y);
        }

        let actual = run_chunked(&mut model, &sig, &[7, 64, 99]);
        let db = esr_db(&actual, &ref_out);
        eprintln!("Proteus GRU (PyTorch rzn->zrn dual-bias + skip) ESR: {db:.2} dB");
        assert!(db < -100.0, "Proteus GRU ESR {db:.2} dB >= -100 dB");
    }
}

// ============================================================================
// 8. MLP / SIREN Parity
// ============================================================================

#[test]
fn test_mlp_siren_esr() {
    let mut rng = Rng::new(808);
    let w1 = rng.vec_f32(12 * 3, 0.25);
    let b1 = rng.vec_f32(12, 0.1);
    let w2 = rng.vec_f32(8 * 12, 0.25);
    let b2 = rng.vec_f32(8, 0.1);
    let w3 = rng.vec_f32(6 * 8, 0.25);
    let b3 = rng.vec_f32(6, 0.1);
    let w4 = rng.vec_f32(2 * 6, 0.25);
    let b4 = rng.vec_f32(2, 0.05);

    let act1 = Activation::Siren(30.0);
    let act2 = Activation::PReLU(vec![0.1, 0.2, 0.15, 0.25, 0.3, 0.05, 0.18, 0.22]);
    let act3 = Activation::LeakyHardTanh {
        min_val: -0.7,
        max_val: 0.8,
        min_slope: 0.05,
        max_slope: 0.03,
    };
    let act4 = Activation::Softsign;

    let layers = vec![
        DenseLayer::new(3, 12, &w1, Some(b1.clone()), act1.clone()).unwrap(),
        DenseLayer::new(12, 8, &w2, Some(b2.clone()), act2.clone()).unwrap(),
        DenseLayer::new(8, 6, &w3, Some(b3.clone()), act3.clone()).unwrap(),
        DenseLayer::new(6, 2, &w4, Some(b4.clone()), act4.clone()).unwrap(),
    ];
    let mut mlp = MlpModel::new(layers, true, 64, ModelMetadata::default()).unwrap();

    let frames = 200;
    let input = rng.vec_f32(frames * 3, 0.6);

    // Reference f64
    let mut ref_out = Vec::with_capacity(frames * 2);
    type MlpLayerRef<'a> = (&'a [f32], &'a [f32], usize, usize, &'a Activation);
    let spec: [MlpLayerRef<'_>; 4] = [
        (&w1, &b1, 3, 12, &act1),
        (&w2, &b2, 12, 8, &act2),
        (&w3, &b3, 8, 6, &act3),
        (&w4, &b4, 6, 2, &act4),
    ];
    for f in 0..frames {
        let x0: Vec<f64> = input[f * 3..(f + 1) * 3]
            .iter()
            .map(|&v| v as f64)
            .collect();
        let mut cur = x0.clone();
        for &(w, b, in_d, out_d, act) in &spec {
            let mut nxt = vec![0.0_f64; out_d];
            for o in 0..out_d {
                let mut acc = b[o] as f64;
                for i in 0..in_d {
                    acc += (w[o * in_d + i] as f64) * cur[i];
                }
                nxt[o] = ref_act_f64(act, acc, o);
            }
            cur = nxt;
        }
        cur[0] += x0[0];
        cur[1] += x0[1];
        ref_out.extend_from_slice(&cur);
    }

    let mut block_out = vec![0.0_f32; frames * 2];
    mlp.process_block(&input, &[], &mut block_out);
    let db = esr_db(&block_out, &ref_out);
    eprintln!("MLP/SIREN (4-layer + skip) ESR: {db:.2} dB");
    assert!(db < -100.0, "MLP/SIREN block ESR {db:.2} dB >= -100 dB");

    // Verify single-frame control-rate path matches block path!
    let mut frame_out = vec![0.0_f32; frames * 2];
    for f in 0..frames {
        mlp.process_frame(
            &input[f * 3..(f + 1) * 3],
            &mut frame_out[f * 2..(f + 1) * 2],
        );
    }
    assert!(esr_db(&frame_out, &ref_out) < -100.0);

    // MFNN round-trip
    let model = NeuralEffectModel::Mlp(Box::new(mlp));
    let mut decoded = decode_mfnn(&encode_mfnn(&model)).unwrap();
    let mut dec_out = vec![0.0_f32; frames * 2];
    decoded.process_block(&input, &[], &mut dec_out);
    assert_eq!(block_out, dec_out);
}

// ============================================================================
// 9. NAM Linear FIR & MFNN Round-Trip + Typed Blobs (Ddsp / MicroTcn)
// ============================================================================

#[test]
fn test_linear_and_mfnn_roundtrip() {
    let mut rng = Rng::new(909);
    let rf = 32;
    let w = rng.vec_f32(rf, 0.25);
    let b = 0.07_f32;
    let mut all_w = w.clone();
    all_w.push(b);

    let lin_json = json!({
        "version": "0.5.4",
        "architecture": "Linear",
        "sample_rate": 48000.0,
        "config": { "receptive_field": rf, "bias": true },
        "weights": all_w
    });

    let mut model = load_json_model(&serde_json::to_vec(&lin_json).unwrap()).unwrap();
    let sig = make_test_signal(256, 33);
    let sig_f64: Vec<f64> = sig.iter().map(|&v| v as f64).collect();
    let ref_out = ref_conv1d(&sig_f64, sig.len(), 1, 1, rf, 1, 1, &w, Some(&[b]));
    let actual = run_chunked(&mut model, &sig, &[5, 64, 100]);
    let lin_db = esr_db(&actual, &ref_out);
    eprintln!("NAM Linear FIR (32-tap) ESR: {lin_db:.2} dB");
    assert!(lin_db < -120.0);

    // MFNN round-trip for Linear
    model.reset();
    let mut dec = decode_mfnn(&encode_mfnn(&model)).unwrap();
    let dec_out = run_chunked(&mut dec, &sig, &[64]);
    assert_eq!(actual, dec_out);

    // Generic typed blob round-trip for Ddsp and MicroTcn
    let meta = ModelMetadata {
        name: Some("HarmonicSynth".into()),
        architecture: "DDSP".into(),
        sample_rate: Some(48_000.0),
        ..ModelMetadata::default()
    };
    let payload = [1_u8, 2, 3, 4, 5, 6, 7, 8];
    let ddsp_bin = encode_mfnn_blob(MfnnKind::Ddsp, &meta, &payload);
    let blob = decode_mfnn_blob(&ddsp_bin).unwrap();
    assert_eq!(blob.kind, MfnnKind::Ddsp);
    assert_eq!(blob.metadata, meta);
    assert_eq!(blob.payload, &payload);

    let tcn_bin = encode_mfnn_blob(MfnnKind::MicroTcn, &meta, &[9, 10, 11]);
    let tcn_blob = decode_mfnn_blob(&tcn_bin).unwrap();
    assert_eq!(tcn_blob.kind, MfnnKind::MicroTcn);
    assert_eq!(tcn_blob.payload, &[9, 10, 11]);
}

// ============================================================================
// 10. BlockResampler Accuracy (44.1k <-> 48k <-> 96k)
// ============================================================================

#[test]
fn test_resampler_rates_and_dc() {
    // 1. Unity bypass
    let mut unity = BlockResampler::new(48_000.0, 48_000.0);
    assert_eq!(unity.latency_samples(), 0.0);
    let inp = make_test_signal(128, 12);
    let mut out = vec![0.0_f32; 128];
    let written = unity.process(&inp, &mut out);
    assert_eq!(written, 128);
    assert_eq!(out, inp);

    // 2. DC unity gain across 44.1k -> 48k -> 96k -> 44.1k
    for &(src, dst) in &[
        (44_100.0, 48_000.0),
        (48_000.0, 96_000.0),
        (96_000.0, 44_100.0),
        (48_000.0, 44_100.0),
    ] {
        let mut rs = BlockResampler::new(src, dst);
        assert!(rs.latency_samples() > 0.0);
        let dc_in = vec![1.0_f32; 512];
        let mut dc_out = vec![0.0_f32; rs.max_output_frames(512)];
        let n = rs.process(&dc_in, &mut dc_out);
        assert!(n > 100);
        // After 24-tap filter flushes initial zero history, DC output must be ~1.0.
        let settle = ((24.0 * dst / src).ceil() as usize) + 4;
        for &v in &dc_out[settle..n] {
            assert!(
                (v - 1.0).abs() < 1.0e-5,
                "DC gain drift {v} at {src}->{dst}"
            );
        }
    }

    // 3. 1 kHz sine wave 44.1k -> 48k matches analytic delayed sine!
    let src_sr = 44_100.0_f64;
    let dst_sr = 48_000.0_f64;
    let freq = 1000.0_f64;
    let n_in = 1024;
    let sine_in: Vec<f32> = (0..n_in)
        .map(|i| (2.0 * std::f64::consts::PI * freq * (i as f64) / src_sr).sin() as f32)
        .collect();
    let mut rs = BlockResampler::new(src_sr, dst_sr);
    let mut sine_out = vec![0.0_f32; rs.max_output_frames(n_in)];
    let n_out = rs.process(&sine_in, &mut sine_out);
    let lat = rs.latency_samples();
    let start = 48;
    let end = n_out - 48;
    let ref_sine: Vec<f64> = (start..end)
        .map(|i| {
            let t = ((i as f64) - lat) / dst_sr;
            (2.0 * std::f64::consts::PI * freq * t).sin()
        })
        .collect();
    let db = esr_db(&sine_out[start..end], &ref_sine);
    eprintln!("BlockResampler 44.1k->48k 1kHz sine ESR: {db:.2} dB");
    assert!(
        db < -60.0,
        "BlockResampler 44.1k->48k 1kHz sine ESR {db:.2} dB >= -60 dB"
    );
}
