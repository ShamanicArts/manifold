//! Real-time-safe neural audio model architectures:
//! [`MlpModel`], [`LstmModel`], [`GruModel`], [`WaveNetModel`], [`LinearFirModel`],
//! and the unified [`NeuralEffectModel`] enum.
//!
//! All scratch and state buffers are pre-allocated at construction time so
//! `process_block`, `process_frame`, and `reset` execute with strictly zero heap allocations.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::conv1d::{CausalConv1d, Conv1x1, DEFAULT_MAX_BLOCK, FilmLayer};
use crate::gemm::{PackedMatrix, matmul_block, matvec};
use crate::math::{
    Activation, fast_sigmoid_f32, fast_tanh_f32, flush_subnormal_f32, sanitize_input_f32,
};

/// Maximum external conditioning channels sliced on the stack during chunked processing.
const MAX_STACK_COND: usize = 32;

/// Descriptive metadata carried alongside loaded neural models.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "json", derive(serde::Serialize, serde::Deserialize))]
pub struct ModelMetadata {
    pub name: Option<String>,
    pub gear_type: Option<String>,
    pub architecture: String,
    pub sample_rate: Option<f64>,
    pub input_level_dbu: Option<f64>,
    pub output_level_dbu: Option<f64>,
    pub loudness: Option<f64>,
    pub gain: Option<f64>,
}

/// Pack incoming audio + optional external conditioning channels for a single frame
/// into `dst[..total_in_dim]` with non-finite/subnormal sanitization.
#[inline]
fn pack_frame_input(
    input: &[f32],
    cond: &[&[f32]],
    frame: usize,
    total_in_dim: usize,
    dst: &mut [f32],
) {
    if cond.is_empty() {
        let base = frame * total_in_dim;
        for (c, slot) in dst.iter_mut().enumerate().take(total_in_dim) {
            let s = input.get(base + c).copied().unwrap_or(0.0);
            *slot = sanitize_input_f32(s);
        }
        return;
    }

    let cond_len = cond.len();
    let audio_ch = total_in_dim.saturating_sub(cond_len);
    for (c, slot) in dst.iter_mut().enumerate().take(audio_ch) {
        let s = input.get(frame * audio_ch + c).copied().unwrap_or(0.0);
        *slot = sanitize_input_f32(s);
    }
    for (k, ch_buf) in cond.iter().enumerate() {
        let idx = audio_ch + k;
        if idx < total_in_dim {
            let s = ch_buf.get(frame).copied().unwrap_or(0.0);
            dst[idx] = sanitize_input_f32(s);
        }
    }
}

/// Infer the number of frames represented by `(input, cond, output)` for a model with
/// `in_dim` total inputs and `out_dim` outputs.
#[inline]
fn infer_block_frames(
    input: &[f32],
    cond: &[&[f32]],
    output: &[f32],
    in_dim: usize,
    out_dim: usize,
) -> usize {
    if out_dim == 0 || in_dim == 0 {
        return 0;
    }
    let out_frames = output.len() / out_dim;
    let in_frames = if cond.is_empty() {
        input.len() / in_dim
    } else {
        let audio_ch = in_dim.saturating_sub(cond.len());
        let mut f = input.len().checked_div(audio_ch).unwrap_or(out_frames);
        for c in cond {
            f = f.min(c.len());
        }
        f
    };
    in_frames.min(out_frames)
}

// ============================================================================
// MLP / SIREN
// ============================================================================

/// Single dense layer (`y = act(W * x + b)`) inside [`MlpModel`].
#[derive(Debug, Clone)]
pub struct DenseLayer {
    pub weight: PackedMatrix,
    pub bias: Option<Vec<f32>>,
    pub activation: Activation,
}

impl DenseLayer {
    pub fn new(
        in_dim: usize,
        out_dim: usize,
        weights_row_major: &[f32],
        bias: Option<Vec<f32>>,
        activation: Activation,
    ) -> Result<Self, &'static str> {
        if in_dim == 0 || out_dim == 0 {
            return Err("DenseLayer dimensions must be non-zero");
        }
        if weights_row_major.len() != out_dim * in_dim {
            return Err("DenseLayer weight length mismatch");
        }
        if let Some(ref b) = bias
            && b.len() != out_dim
        {
            return Err("DenseLayer bias length mismatch");
        }
        Ok(Self {
            weight: PackedMatrix::from_row_major(out_dim, in_dim, weights_row_major),
            bias,
            activation,
        })
    }

    #[inline]
    pub fn in_dim(&self) -> usize {
        self.weight.cols()
    }

    #[inline]
    pub fn out_dim(&self) -> usize {
        self.weight.rows()
    }
}

/// Multi-layer perceptron supporting per-layer activations (including `Siren(omega)`),
/// optional residual skip, single-frame control-rate inference, and block audio-rate inference.
#[derive(Debug, Clone)]
pub struct MlpModel {
    layers: Vec<DenseLayer>,
    in_dim: usize,
    out_dim: usize,
    residual_skip: bool,
    max_block: usize,
    max_dim: usize,
    buf_a: Vec<f32>,
    buf_b: Vec<f32>,
    res_buf: Vec<f32>,
    metadata: ModelMetadata,
}

impl MlpModel {
    pub fn new(
        layers: Vec<DenseLayer>,
        residual_skip: bool,
        max_block: usize,
        metadata: ModelMetadata,
    ) -> Result<Self, &'static str> {
        if layers.is_empty() {
            return Err("MlpModel requires at least one DenseLayer");
        }
        for pair in layers.windows(2) {
            if pair[0].out_dim() != pair[1].in_dim() {
                return Err("MlpModel layer dimensions do not chain");
            }
        }
        let in_dim = layers[0].in_dim();
        let out_dim = layers[layers.len() - 1].out_dim();
        let max_block = max_block.max(1);
        let mut max_dim = in_dim.max(out_dim);
        for layer in &layers {
            max_dim = max_dim.max(layer.in_dim()).max(layer.out_dim());
        }
        let res_len = if residual_skip { max_block * in_dim } else { 0 };
        Ok(Self {
            layers,
            in_dim,
            out_dim,
            residual_skip,
            max_block,
            max_dim,
            buf_a: vec![0.0; max_block * max_dim],
            buf_b: vec![0.0; max_block * max_dim],
            res_buf: vec![0.0; res_len],
            metadata,
        })
    }

    #[inline]
    pub fn layers(&self) -> &[DenseLayer] {
        &self.layers
    }

    #[inline]
    pub fn in_dim(&self) -> usize {
        self.in_dim
    }

    #[inline]
    pub fn out_dim(&self) -> usize {
        self.out_dim
    }

    #[inline]
    pub fn residual_skip(&self) -> bool {
        self.residual_skip
    }

    #[inline]
    pub fn metadata(&self) -> &ModelMetadata {
        &self.metadata
    }

    #[inline]
    pub fn metadata_mut(&mut self) -> &mut ModelMetadata {
        &mut self.metadata
    }

    /// Stateless reset (zeroes scratch buffers without reallocating).
    #[inline]
    pub fn reset(&mut self) {
        self.buf_a.fill(0.0);
        self.buf_b.fill(0.0);
        self.res_buf.fill(0.0);
    }

    /// Single-frame control-rate forward pass (0 allocations).
    pub fn process_frame(&mut self, input: &[f32], output: &mut [f32]) {
        if input.len() < self.in_dim || output.len() < self.out_dim {
            return;
        }
        for c in 0..self.in_dim {
            let s = sanitize_input_f32(input[c]);
            self.buf_a[c] = s;
            if self.residual_skip {
                self.res_buf[c] = s;
            }
        }

        let mut src_is_a = true;
        for layer in &self.layers {
            let in_d = layer.in_dim();
            let out_d = layer.out_dim();
            if src_is_a {
                matvec(
                    &layer.weight,
                    &self.buf_a[..in_d],
                    layer.bias.as_deref(),
                    &mut self.buf_b[..out_d],
                );
                layer
                    .activation
                    .apply_frame_in_place(&mut self.buf_b[..out_d]);
            } else {
                matvec(
                    &layer.weight,
                    &self.buf_b[..in_d],
                    layer.bias.as_deref(),
                    &mut self.buf_a[..out_d],
                );
                layer
                    .activation
                    .apply_frame_in_place(&mut self.buf_a[..out_d]);
            }
            src_is_a = !src_is_a;
        }

        let final_buf = if src_is_a {
            &self.buf_a[..self.out_dim]
        } else {
            &self.buf_b[..self.out_dim]
        };

        let skip_ch = if self.residual_skip {
            self.in_dim.min(self.out_dim)
        } else {
            0
        };
        for c in 0..self.out_dim {
            let mut v = final_buf[c];
            if c < skip_ch {
                v += self.res_buf[c];
            }
            output[c] = flush_subnormal_f32(v);
        }
    }

    /// Block audio-rate forward pass (0 allocations).
    pub fn process_block(&mut self, input: &[f32], cond: &[&[f32]], output: &mut [f32]) {
        let frames = infer_block_frames(input, cond, output, self.in_dim, self.out_dim);
        if frames == 0 {
            return;
        }
        let stride = self.max_dim;
        let mut offset = 0;

        while offset < frames {
            let chunk = (frames - offset).min(self.max_block);

            for f in 0..chunk {
                let dst = &mut self.buf_a[f * stride..f * stride + self.in_dim];
                pack_frame_input(input, cond, offset + f, self.in_dim, dst);
                if self.residual_skip {
                    self.res_buf[f * self.in_dim..(f + 1) * self.in_dim].copy_from_slice(dst);
                }
            }

            let mut src_is_a = true;
            for layer in &self.layers {
                let out_d = layer.out_dim();
                if src_is_a {
                    matmul_block(
                        &layer.weight,
                        &self.buf_a,
                        stride,
                        chunk,
                        layer.bias.as_deref(),
                        &mut self.buf_b,
                        stride,
                    );
                    for f in 0..chunk {
                        layer
                            .activation
                            .apply_frame_in_place(&mut self.buf_b[f * stride..f * stride + out_d]);
                    }
                } else {
                    matmul_block(
                        &layer.weight,
                        &self.buf_b,
                        stride,
                        chunk,
                        layer.bias.as_deref(),
                        &mut self.buf_a,
                        stride,
                    );
                    for f in 0..chunk {
                        layer
                            .activation
                            .apply_frame_in_place(&mut self.buf_a[f * stride..f * stride + out_d]);
                    }
                }
                src_is_a = !src_is_a;
            }

            let final_buf = if src_is_a { &self.buf_a } else { &self.buf_b };
            let skip_ch = if self.residual_skip {
                self.in_dim.min(self.out_dim)
            } else {
                0
            };

            for f in 0..chunk {
                let src_row = &final_buf[f * stride..f * stride + self.out_dim];
                let out_row =
                    &mut output[(offset + f) * self.out_dim..(offset + f + 1) * self.out_dim];
                for c in 0..self.out_dim {
                    let mut v = src_row[c];
                    if c < skip_ch {
                        v += self.res_buf[f * self.in_dim + c];
                    }
                    out_row[c] = flush_subnormal_f32(v);
                }
            }

            offset += chunk;
        }
    }
}

// ============================================================================
// LSTM (canonical (i, f, g, o) gate order, packed [W_ih | W_hh])
// ============================================================================

/// Single LSTM layer with `[W_ih | W_hh]` packed in a [`PackedMatrix`], summed `bias[4H]`,
/// and trained initial state `(h_0, c_0)` restored on `reset()`.
#[derive(Debug, Clone)]
pub struct LstmLayer {
    in_dim: usize,
    hidden_size: usize,
    w_comb: PackedMatrix,
    bias: Vec<f32>,
    h_init: Vec<f32>,
    c_init: Vec<f32>,
    h: Vec<f32>,
    c: Vec<f32>,
    xh_scratch: Vec<f32>,
    gates_scratch: Vec<f32>,
}

impl LstmLayer {
    /// Construct from combined `[W_ih | W_hh]` row-major weights of shape `(4H, in_dim + H)`,
    /// summed `bias` of length `4H`, and initial states `(h_init, c_init)` of length `H`.
    pub fn new(
        in_dim: usize,
        hidden_size: usize,
        w_comb_row_major: &[f32],
        bias: Vec<f32>,
        h_init: Vec<f32>,
        c_init: Vec<f32>,
    ) -> Result<Self, &'static str> {
        if in_dim == 0 || hidden_size == 0 {
            return Err("LstmLayer dimensions must be non-zero");
        }
        let gates = 4 * hidden_size;
        let cols = in_dim + hidden_size;
        if w_comb_row_major.len() != gates * cols {
            return Err("LstmLayer weight length mismatch");
        }
        if bias.len() != gates || h_init.len() != hidden_size || c_init.len() != hidden_size {
            return Err("LstmLayer bias or initial state length mismatch");
        }
        let h = h_init.clone();
        let c = c_init.clone();
        Ok(Self {
            in_dim,
            hidden_size,
            w_comb: PackedMatrix::from_row_major(gates, cols, w_comb_row_major),
            bias,
            h_init,
            c_init,
            h,
            c,
            xh_scratch: vec![0.0; cols],
            gates_scratch: vec![0.0; gates],
        })
    }

    /// Construct from separate row-major `W_ih (4H, in_dim)`, `W_hh (4H, H)`, `b_ih`, `b_hh`.
    // Explicit weight/bias/state parameters match PyTorch/Keras LSTM parameterization cleanly.
    #[allow(clippy::too_many_arguments)]
    pub fn from_split_weights(
        in_dim: usize,
        hidden_size: usize,
        w_ih: &[f32],
        w_hh: &[f32],
        b_ih: &[f32],
        b_hh: &[f32],
        h_init: Vec<f32>,
        c_init: Vec<f32>,
    ) -> Result<Self, &'static str> {
        let gates = 4 * hidden_size;
        if w_ih.len() != gates * in_dim
            || w_hh.len() != gates * hidden_size
            || b_ih.len() != gates
            || b_hh.len() != gates
        {
            return Err("LstmLayer split weight or bias length mismatch");
        }
        let cols = in_dim + hidden_size;
        let mut w_comb = vec![0.0_f32; gates * cols];
        for r in 0..gates {
            let dst = r * cols;
            w_comb[dst..dst + in_dim].copy_from_slice(&w_ih[r * in_dim..(r + 1) * in_dim]);
            w_comb[dst + in_dim..dst + cols]
                .copy_from_slice(&w_hh[r * hidden_size..(r + 1) * hidden_size]);
        }
        let mut bias = vec![0.0_f32; gates];
        for i in 0..gates {
            bias[i] = b_ih[i] + b_hh[i];
        }
        Self::new(in_dim, hidden_size, &w_comb, bias, h_init, c_init)
    }

    #[inline]
    pub fn in_dim(&self) -> usize {
        self.in_dim
    }

    #[inline]
    pub fn hidden_size(&self) -> usize {
        self.hidden_size
    }

    #[inline]
    pub fn w_comb(&self) -> &PackedMatrix {
        &self.w_comb
    }

    #[inline]
    pub fn bias(&self) -> &[f32] {
        &self.bias
    }

    #[inline]
    pub fn h_init(&self) -> &[f32] {
        &self.h_init
    }

    #[inline]
    pub fn c_init(&self) -> &[f32] {
        &self.c_init
    }

    #[inline]
    pub fn reset(&mut self) {
        self.h.copy_from_slice(&self.h_init);
        self.c.copy_from_slice(&self.c_init);
    }

    #[inline]
    fn step(&mut self, x: &[f32]) {
        let h_len = self.hidden_size;
        self.xh_scratch[..self.in_dim].copy_from_slice(&x[..self.in_dim]);
        self.xh_scratch[self.in_dim..self.in_dim + h_len].copy_from_slice(&self.h);

        matvec(
            &self.w_comb,
            &self.xh_scratch,
            Some(&self.bias),
            &mut self.gates_scratch,
        );

        let f_off = h_len;
        let g_off = 2 * h_len;
        let o_off = 3 * h_len;

        for j in 0..h_len {
            let i_gate = fast_sigmoid_f32(self.gates_scratch[j]);
            let f_gate = fast_sigmoid_f32(self.gates_scratch[f_off + j]);
            let g_gate = fast_tanh_f32(self.gates_scratch[g_off + j]);
            let o_gate = fast_sigmoid_f32(self.gates_scratch[o_off + j]);

            let c_new = flush_subnormal_f32(f_gate * self.c[j] + i_gate * g_gate);
            let h_new = flush_subnormal_f32(o_gate * fast_tanh_f32(c_new));
            self.c[j] = c_new;
            self.h[j] = h_new;
        }
    }
}

/// Multi-layer real-time LSTM model with linear head and optional residual skip.
#[derive(Debug, Clone)]
pub struct LstmModel {
    layers: Vec<LstmLayer>,
    head_weight: PackedMatrix,
    head_bias: Vec<f32>,
    in_dim: usize,
    out_dim: usize,
    residual_skip: bool,
    in_scratch: Vec<f32>,
    out_scratch: Vec<f32>,
    metadata: ModelMetadata,
}

impl LstmModel {
    pub fn new(
        layers: Vec<LstmLayer>,
        head_weight_row_major: &[f32],
        head_bias: Vec<f32>,
        residual_skip: bool,
        metadata: ModelMetadata,
    ) -> Result<Self, &'static str> {
        if layers.is_empty() {
            return Err("LstmModel requires at least one LstmLayer");
        }
        for pair in layers.windows(2) {
            if pair[0].hidden_size() != pair[1].in_dim() {
                return Err("LstmModel layer hidden/input dimensions do not chain");
            }
        }
        let in_dim = layers[0].in_dim();
        let last_h = layers[layers.len() - 1].hidden_size();
        let out_dim = head_bias.len();
        if out_dim == 0 || head_weight_row_major.len() != out_dim * last_h {
            return Err("LstmModel head weight/bias length mismatch");
        }
        Ok(Self {
            layers,
            head_weight: PackedMatrix::from_row_major(out_dim, last_h, head_weight_row_major),
            head_bias,
            in_dim,
            out_dim,
            residual_skip,
            in_scratch: vec![0.0; in_dim],
            out_scratch: vec![0.0; out_dim],
            metadata,
        })
    }

    #[inline]
    pub fn layers(&self) -> &[LstmLayer] {
        &self.layers
    }

    #[inline]
    pub fn head_weight(&self) -> &PackedMatrix {
        &self.head_weight
    }

    #[inline]
    pub fn head_bias(&self) -> &[f32] {
        &self.head_bias
    }

    #[inline]
    pub fn in_dim(&self) -> usize {
        self.in_dim
    }

    #[inline]
    pub fn out_dim(&self) -> usize {
        self.out_dim
    }

    #[inline]
    pub fn residual_skip(&self) -> bool {
        self.residual_skip
    }

    #[inline]
    pub fn metadata(&self) -> &ModelMetadata {
        &self.metadata
    }

    #[inline]
    pub fn metadata_mut(&mut self) -> &mut ModelMetadata {
        &mut self.metadata
    }

    /// Restore every layer's `(h, c)` to its trained `(h_0, c_0)` without reallocating.
    #[inline]
    pub fn reset(&mut self) {
        for layer in &mut self.layers {
            layer.reset();
        }
    }

    /// Process a block of audio samples with zero heap allocations.
    pub fn process_block(&mut self, input: &[f32], cond: &[&[f32]], output: &mut [f32]) {
        let frames = infer_block_frames(input, cond, output, self.in_dim, self.out_dim);
        if frames == 0 {
            return;
        }
        let skip_ch = if self.residual_skip {
            self.in_dim.min(self.out_dim)
        } else {
            0
        };

        for f in 0..frames {
            pack_frame_input(input, cond, f, self.in_dim, &mut self.in_scratch);

            self.layers[0].step(&self.in_scratch);
            for l in 1..self.layers.len() {
                let (prev_layers, rest) = self.layers.split_at_mut(l);
                rest[0].step(&prev_layers[l - 1].h);
            }

            let last_h = &self.layers[self.layers.len() - 1].h;
            matvec(
                &self.head_weight,
                last_h,
                Some(&self.head_bias),
                &mut self.out_scratch,
            );

            let out_row = &mut output[f * self.out_dim..(f + 1) * self.out_dim];
            for c in 0..self.out_dim {
                let mut v = self.out_scratch[c];
                if c < skip_ch {
                    v += self.in_scratch[c];
                }
                out_row[c] = flush_subnormal_f32(v);
            }
        }
    }
}

// ============================================================================
// GRU (canonical (z, r, n) gate order, dual bias b_ih & b_hh, reset_after=true)
// ============================================================================

/// Single GRU layer in canonical `(z, r, n)` gate order with two separate bias vectors
/// `b_ih[3H]` and `b_hh[3H]` (`reset_after = true`).
#[derive(Debug, Clone)]
pub struct GruLayer {
    in_dim: usize,
    hidden_size: usize,
    w_ih: PackedMatrix,
    w_hh: PackedMatrix,
    b_ih: Vec<f32>,
    b_hh: Vec<f32>,
    h_init: Vec<f32>,
    h: Vec<f32>,
    ih_scratch: Vec<f32>,
    hh_scratch: Vec<f32>,
}

impl GruLayer {
    /// Construct from row-major `w_ih (3H, in_dim)`, `w_hh (3H, H)`, and separate `b_ih`, `b_hh`
    /// in canonical `(z, r, n)` gate order.
    pub fn new(
        in_dim: usize,
        hidden_size: usize,
        w_ih_row_major: &[f32],
        w_hh_row_major: &[f32],
        b_ih: Vec<f32>,
        b_hh: Vec<f32>,
        h_init: Vec<f32>,
    ) -> Result<Self, &'static str> {
        if in_dim == 0 || hidden_size == 0 {
            return Err("GruLayer dimensions must be non-zero");
        }
        let gates = 3 * hidden_size;
        if w_ih_row_major.len() != gates * in_dim
            || w_hh_row_major.len() != gates * hidden_size
            || b_ih.len() != gates
            || b_hh.len() != gates
            || h_init.len() != hidden_size
        {
            return Err("GruLayer weight, bias, or h_init length mismatch");
        }
        let h = h_init.clone();
        Ok(Self {
            in_dim,
            hidden_size,
            w_ih: PackedMatrix::from_row_major(gates, in_dim, w_ih_row_major),
            w_hh: PackedMatrix::from_row_major(gates, hidden_size, w_hh_row_major),
            b_ih,
            b_hh,
            h_init,
            h,
            ih_scratch: vec![0.0; gates],
            hh_scratch: vec![0.0; gates],
        })
    }

    #[inline]
    pub fn in_dim(&self) -> usize {
        self.in_dim
    }

    #[inline]
    pub fn hidden_size(&self) -> usize {
        self.hidden_size
    }

    #[inline]
    pub fn w_ih(&self) -> &PackedMatrix {
        &self.w_ih
    }

    #[inline]
    pub fn w_hh(&self) -> &PackedMatrix {
        &self.w_hh
    }

    #[inline]
    pub fn b_ih(&self) -> &[f32] {
        &self.b_ih
    }

    #[inline]
    pub fn b_hh(&self) -> &[f32] {
        &self.b_hh
    }

    #[inline]
    pub fn h_init(&self) -> &[f32] {
        &self.h_init
    }

    #[inline]
    pub fn reset(&mut self) {
        self.h.copy_from_slice(&self.h_init);
    }

    #[inline]
    fn step(&mut self, x: &[f32]) {
        let h_len = self.hidden_size;
        matvec(
            &self.w_ih,
            &x[..self.in_dim],
            Some(&self.b_ih),
            &mut self.ih_scratch,
        );
        matvec(&self.w_hh, &self.h, Some(&self.b_hh), &mut self.hh_scratch);

        let r_off = h_len;
        let n_off = 2 * h_len;

        for j in 0..h_len {
            let z_t = fast_sigmoid_f32(self.ih_scratch[j] + self.hh_scratch[j]);
            let r_t = fast_sigmoid_f32(self.ih_scratch[r_off + j] + self.hh_scratch[r_off + j]);
            let n_t = fast_tanh_f32(self.ih_scratch[n_off + j] + r_t * self.hh_scratch[n_off + j]);
            let h_new = (1.0 - z_t) * n_t + z_t * self.h[j];
            self.h[j] = flush_subnormal_f32(h_new);
        }
    }
}

/// Multi-layer real-time GRU model in canonical `(z, r, n)` gate order with dual biases,
/// linear head, and optional residual skip.
#[derive(Debug, Clone)]
pub struct GruModel {
    layers: Vec<GruLayer>,
    head_weight: PackedMatrix,
    head_bias: Vec<f32>,
    in_dim: usize,
    out_dim: usize,
    residual_skip: bool,
    in_scratch: Vec<f32>,
    out_scratch: Vec<f32>,
    metadata: ModelMetadata,
}

impl GruModel {
    pub fn new(
        layers: Vec<GruLayer>,
        head_weight_row_major: &[f32],
        head_bias: Vec<f32>,
        residual_skip: bool,
        metadata: ModelMetadata,
    ) -> Result<Self, &'static str> {
        if layers.is_empty() {
            return Err("GruModel requires at least one GruLayer");
        }
        for pair in layers.windows(2) {
            if pair[0].hidden_size() != pair[1].in_dim() {
                return Err("GruModel layer hidden/input dimensions do not chain");
            }
        }
        let in_dim = layers[0].in_dim();
        let last_h = layers[layers.len() - 1].hidden_size();
        let out_dim = head_bias.len();
        if out_dim == 0 || head_weight_row_major.len() != out_dim * last_h {
            return Err("GruModel head weight/bias length mismatch");
        }
        Ok(Self {
            layers,
            head_weight: PackedMatrix::from_row_major(out_dim, last_h, head_weight_row_major),
            head_bias,
            in_dim,
            out_dim,
            residual_skip,
            in_scratch: vec![0.0; in_dim],
            out_scratch: vec![0.0; out_dim],
            metadata,
        })
    }

    #[inline]
    pub fn layers(&self) -> &[GruLayer] {
        &self.layers
    }

    #[inline]
    pub fn head_weight(&self) -> &PackedMatrix {
        &self.head_weight
    }

    #[inline]
    pub fn head_bias(&self) -> &[f32] {
        &self.head_bias
    }

    #[inline]
    pub fn in_dim(&self) -> usize {
        self.in_dim
    }

    #[inline]
    pub fn out_dim(&self) -> usize {
        self.out_dim
    }

    #[inline]
    pub fn residual_skip(&self) -> bool {
        self.residual_skip
    }

    #[inline]
    pub fn metadata(&self) -> &ModelMetadata {
        &self.metadata
    }

    #[inline]
    pub fn metadata_mut(&mut self) -> &mut ModelMetadata {
        &mut self.metadata
    }

    /// Restore every layer's hidden state to `h_init` without reallocating.
    #[inline]
    pub fn reset(&mut self) {
        for layer in &mut self.layers {
            layer.reset();
        }
    }

    /// Process a block of audio samples with zero heap allocations.
    pub fn process_block(&mut self, input: &[f32], cond: &[&[f32]], output: &mut [f32]) {
        let frames = infer_block_frames(input, cond, output, self.in_dim, self.out_dim);
        if frames == 0 {
            return;
        }
        let skip_ch = if self.residual_skip {
            self.in_dim.min(self.out_dim)
        } else {
            0
        };

        for f in 0..frames {
            pack_frame_input(input, cond, f, self.in_dim, &mut self.in_scratch);

            self.layers[0].step(&self.in_scratch);
            for l in 1..self.layers.len() {
                let (prev_layers, rest) = self.layers.split_at_mut(l);
                rest[0].step(&prev_layers[l - 1].h);
            }

            let last_h = &self.layers[self.layers.len() - 1].h;
            matvec(
                &self.head_weight,
                last_h,
                Some(&self.head_bias),
                &mut self.out_scratch,
            );

            let out_row = &mut output[f * self.out_dim..(f + 1) * self.out_dim];
            for c in 0..self.out_dim {
                let mut v = self.out_scratch[c];
                if c < skip_ch {
                    v += self.in_scratch[c];
                }
                out_row[c] = flush_subnormal_f32(v);
            }
        }
    }
}

// ============================================================================
// WaveNet (NAM v0.5 – v0.7: Gated, Blended, all 8 FiLMs, head1x1, condition_dsp)
// ============================================================================

/// 3-way WaveNet layer activation/gating mode (NAM v0.5 – v0.7).
#[derive(Debug, Clone, PartialEq)]
pub enum GatingMode {
    None,
    Gated {
        input_act: Activation,
        gate_act: Activation,
    },
    Blended {
        input_act: Activation,
        blend_act: Activation,
    },
}

impl GatingMode {
    #[inline]
    pub fn is_dual_width(&self) -> bool {
        !matches!(self, Self::None)
    }
}

/// Optional 8 NAM v0.7 FiLM modulation hooks on a [`WaveNetLayer`] in exact pipeline order.
#[derive(Debug, Clone, Default)]
pub struct WaveNetLayerFilms {
    pub conv_pre: Option<FilmLayer>,
    pub conv_post: Option<FilmLayer>,
    pub input_mixin_pre: Option<FilmLayer>,
    pub input_mixin_post: Option<FilmLayer>,
    pub activation_pre: Option<FilmLayer>,
    pub activation_post: Option<FilmLayer>,
    pub layer1x1_post: Option<FilmLayer>,
    pub head1x1_post: Option<FilmLayer>,
}

/// Single dilated residual/skip layer inside a [`WaveNetLayerArray`].
#[derive(Debug, Clone)]
pub struct WaveNetLayer {
    pub channels: usize,
    pub bottleneck: usize,
    pub condition_size: usize,
    pub conv: CausalConv1d,
    pub input_mixin: Conv1x1,
    pub layer1x1: Option<Conv1x1>,
    pub head1x1: Option<Conv1x1>,
    pub activation: Activation,
    pub gating_mode: GatingMode,
    pub films: WaveNetLayerFilms,
}

impl WaveNetLayer {
    #[inline]
    pub fn reset(&mut self) {
        self.conv.reset();
    }

    #[inline]
    pub fn conv_out_channels(&self) -> usize {
        if self.gating_mode.is_dual_width() {
            2 * self.bottleneck
        } else {
            self.bottleneck
        }
    }

    #[inline]
    pub fn head_out_channels(&self) -> usize {
        self.head1x1
            .as_ref()
            .map_or(self.bottleneck, Conv1x1::out_channels)
    }
}

/// Pre-allocated per-`LayerArray` scratch workspace (sized for `max_block`).
#[derive(Debug, Clone)]
struct LayerArrayScratch {
    layer_buf: Vec<f32>,
    conv_in_buf: Vec<f32>,
    z_buf: Vec<f32>,
    mixin_in_buf: Vec<f32>,
    mixin_out_buf: Vec<f32>,
    res_buf: Vec<f32>,
    head_contrib_buf: Vec<f32>,
    head_accum_buf: Vec<f32>,
    head_out_buf: Vec<f32>,
}

impl LayerArrayScratch {
    fn new(
        max_block: usize,
        channels: usize,
        bottleneck: usize,
        condition_size: usize,
        head_in_channels: usize,
        head_size: usize,
    ) -> Self {
        Self {
            layer_buf: vec![0.0; max_block * channels],
            conv_in_buf: vec![0.0; max_block * channels],
            z_buf: vec![0.0; max_block * 2 * bottleneck],
            mixin_in_buf: vec![0.0; max_block * condition_size],
            mixin_out_buf: vec![0.0; max_block * 2 * bottleneck],
            res_buf: vec![0.0; max_block * channels],
            head_contrib_buf: vec![0.0; max_block * head_in_channels],
            head_accum_buf: vec![0.0; max_block * head_in_channels],
            head_out_buf: vec![0.0; max_block * head_size],
        }
    }
}

/// A stack of dilated [`WaveNetLayer`]s framed by `rechannel` and `head_rechannel`.
#[derive(Debug, Clone)]
pub struct WaveNetLayerArray {
    input_size: usize,
    condition_size: usize,
    head_size: usize,
    channels: usize,
    bottleneck: usize,
    head_in_channels: usize,
    head_bias: bool,
    rechannel: Conv1x1,
    layers: Vec<WaveNetLayer>,
    head_rechannel: Conv1x1,
    scratch: LayerArrayScratch,
}

impl WaveNetLayerArray {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        input_size: usize,
        condition_size: usize,
        head_size: usize,
        channels: usize,
        bottleneck: usize,
        head_bias: bool,
        rechannel: Conv1x1,
        layers: Vec<WaveNetLayer>,
        head_rechannel: Conv1x1,
        max_block: usize,
    ) -> Result<Self, &'static str> {
        if layers.is_empty() {
            return Err("WaveNetLayerArray requires at least one layer");
        }
        let head_in_channels = head_rechannel.in_channels();
        if rechannel.in_channels() != input_size || rechannel.out_channels() != channels {
            return Err("WaveNetLayerArray rechannel dimension mismatch");
        }
        if head_rechannel.out_channels() != head_size {
            return Err("WaveNetLayerArray head_rechannel dimension mismatch");
        }
        for layer in &layers {
            if layer.channels != channels
                || layer.bottleneck != bottleneck
                || layer.condition_size != condition_size
                || layer.head_out_channels() != head_in_channels
            {
                return Err("WaveNetLayer dimension mismatch within LayerArray");
            }
        }
        let scratch = LayerArrayScratch::new(
            max_block.max(1),
            channels,
            bottleneck,
            condition_size,
            head_in_channels,
            head_size,
        );
        Ok(Self {
            input_size,
            condition_size,
            head_size,
            channels,
            bottleneck,
            head_in_channels,
            head_bias,
            rechannel,
            layers,
            head_rechannel,
            scratch,
        })
    }

    #[inline]
    pub fn reset(&mut self) {
        for layer in &mut self.layers {
            layer.reset();
        }
    }

    #[inline]
    pub fn input_size(&self) -> usize {
        self.input_size
    }

    #[inline]
    pub fn condition_size(&self) -> usize {
        self.condition_size
    }

    #[inline]
    pub fn head_size(&self) -> usize {
        self.head_size
    }

    #[inline]
    pub fn channels(&self) -> usize {
        self.channels
    }

    #[inline]
    pub fn bottleneck(&self) -> usize {
        self.bottleneck
    }

    #[inline]
    pub fn head_in_channels(&self) -> usize {
        self.head_in_channels
    }

    #[inline]
    pub fn head_bias(&self) -> bool {
        self.head_bias
    }

    #[inline]
    pub fn rechannel(&self) -> &Conv1x1 {
        &self.rechannel
    }

    #[inline]
    pub fn layers(&self) -> &[WaveNetLayer] {
        &self.layers
    }

    #[inline]
    pub fn head_rechannel(&self) -> &Conv1x1 {
        &self.head_rechannel
    }

    #[inline]
    fn layer_out_slice(&self, frames: usize) -> &[f32] {
        &self.scratch.layer_buf[..frames * self.channels]
    }

    #[inline]
    fn head_out_slice(&self, frames: usize) -> &[f32] {
        &self.scratch.head_out_buf[..frames * self.head_size]
    }

    fn process_chunk(
        &mut self,
        input: &[f32],
        condition: &[f32],
        prev_head: Option<&[f32]>,
        frames: usize,
    ) {
        let ch = self.channels;
        let bn = self.bottleneck;
        let cond_dim = self.condition_size;
        let head_in_ch = self.head_in_channels;

        // 1. Rechannel input into `layer_buf`.
        self.rechannel.process_block(
            input,
            self.input_size,
            frames,
            &mut self.scratch.layer_buf,
            ch,
        );

        // 2. Initialize head accumulator from previous LayerArray's head output (or zeros).
        let head_accum_len = frames * head_in_ch;
        if let Some(prev) = prev_head {
            self.scratch.head_accum_buf[..head_accum_len].copy_from_slice(&prev[..head_accum_len]);
        } else {
            self.scratch.head_accum_buf[..head_accum_len].fill(0.0);
        }

        // 3. Process every dilated layer in sequence.
        for layer in &mut self.layers {
            let conv_out_ch = layer.conv_out_channels();

            // 3a. Optional conv_pre_film + CausalConv1d
            if let Some(ref mut film) = layer.films.conv_pre {
                let len = frames * ch;
                self.scratch.conv_in_buf[..len].copy_from_slice(&self.scratch.layer_buf[..len]);
                film.process_in_place(
                    &mut self.scratch.conv_in_buf,
                    ch,
                    condition,
                    cond_dim,
                    frames,
                );
                layer.conv.process_block(
                    &self.scratch.conv_in_buf,
                    ch,
                    frames,
                    &mut self.scratch.z_buf,
                    conv_out_ch,
                );
            } else {
                layer.conv.process_block(
                    &self.scratch.layer_buf,
                    ch,
                    frames,
                    &mut self.scratch.z_buf,
                    conv_out_ch,
                );
            }

            // 3b. Optional conv_post_film
            if let Some(ref mut film) = layer.films.conv_post {
                film.process_in_place(
                    &mut self.scratch.z_buf,
                    conv_out_ch,
                    condition,
                    cond_dim,
                    frames,
                );
            }

            // 3c. Optional input_mixin_pre_film + input_mixin
            if let Some(ref mut film) = layer.films.input_mixin_pre {
                let len = frames * cond_dim;
                self.scratch.mixin_in_buf[..len].copy_from_slice(&condition[..len]);
                film.process_in_place(
                    &mut self.scratch.mixin_in_buf,
                    cond_dim,
                    condition,
                    cond_dim,
                    frames,
                );
                layer.input_mixin.process_block(
                    &self.scratch.mixin_in_buf,
                    cond_dim,
                    frames,
                    &mut self.scratch.mixin_out_buf,
                    conv_out_ch,
                );
            } else {
                layer.input_mixin.process_block(
                    condition,
                    cond_dim,
                    frames,
                    &mut self.scratch.mixin_out_buf,
                    conv_out_ch,
                );
            }

            // 3d. Optional input_mixin_post_film
            if let Some(ref mut film) = layer.films.input_mixin_post {
                film.process_in_place(
                    &mut self.scratch.mixin_out_buf,
                    conv_out_ch,
                    condition,
                    cond_dim,
                    frames,
                );
            }

            // 3e. Sum conv + input_mixin into z_buf
            let z_len = frames * conv_out_ch;
            for i in 0..z_len {
                self.scratch.z_buf[i] += self.scratch.mixin_out_buf[i];
            }

            // 3f. Optional activation_pre_film
            if let Some(ref mut film) = layer.films.activation_pre {
                film.process_in_place(
                    &mut self.scratch.z_buf,
                    conv_out_ch,
                    condition,
                    cond_dim,
                    frames,
                );
            }

            // 3g. Activation / 3-way Gating -> compact activated values into `[frames][bn]`
            // We write the post-activation `[frames][bn]` into `mixin_out_buf` (stride `bn`)
            // so reading `[frames][conv_out_ch]` from `z_buf` never aliases.
            match &layer.gating_mode {
                GatingMode::None => {
                    for f in 0..frames {
                        let src = &self.scratch.z_buf[f * bn..f * bn + bn];
                        let dst = &mut self.scratch.mixin_out_buf[f * bn..f * bn + bn];
                        dst.copy_from_slice(src);
                        layer.activation.apply_frame_in_place(dst);
                    }
                }
                GatingMode::Gated {
                    input_act,
                    gate_act,
                } => {
                    for f in 0..frames {
                        let base = f * conv_out_ch;
                        let dst = &mut self.scratch.mixin_out_buf[f * bn..f * bn + bn];
                        for c in 0..bn {
                            let a = input_act.apply_scalar(self.scratch.z_buf[base + c], c);
                            let g = gate_act.apply_scalar(self.scratch.z_buf[base + bn + c], c);
                            dst[c] = a * g;
                        }
                    }
                }
                GatingMode::Blended {
                    input_act,
                    blend_act,
                } => {
                    for f in 0..frames {
                        let base = f * conv_out_ch;
                        let dst = &mut self.scratch.mixin_out_buf[f * bn..f * bn + bn];
                        for c in 0..bn {
                            let pre = self.scratch.z_buf[base + c];
                            let alpha =
                                blend_act.apply_scalar(self.scratch.z_buf[base + bn + c], c);
                            let act = input_act.apply_scalar(pre, c);
                            dst[c] = alpha * act + (1.0 - alpha) * pre;
                        }
                    }
                }
            }

            // 3h. Optional activation_post_film (on `[frames][bn]` in `mixin_out_buf`)
            if let Some(ref mut film) = layer.films.activation_post {
                film.process_in_place(
                    &mut self.scratch.mixin_out_buf,
                    bn,
                    condition,
                    cond_dim,
                    frames,
                );
            }

            // 3i. Optional layer1x1 + layer1x1_post_film + residual skip into `layer_buf`
            if let Some(ref layer1x1) = layer.layer1x1 {
                layer1x1.process_block(
                    &self.scratch.mixin_out_buf,
                    bn,
                    frames,
                    &mut self.scratch.res_buf,
                    ch,
                );
                if let Some(ref mut film) = layer.films.layer1x1_post {
                    film.process_in_place(
                        &mut self.scratch.res_buf,
                        ch,
                        condition,
                        cond_dim,
                        frames,
                    );
                }
                let len = frames * ch;
                for i in 0..len {
                    self.scratch.layer_buf[i] =
                        flush_subnormal_f32(self.scratch.layer_buf[i] + self.scratch.res_buf[i]);
                }
            }

            // 3j. Optional head1x1 + head1x1_post_film + head accumulation
            if let Some(ref head1x1) = layer.head1x1 {
                head1x1.process_block(
                    &self.scratch.mixin_out_buf,
                    bn,
                    frames,
                    &mut self.scratch.head_contrib_buf,
                    head_in_ch,
                );
                if let Some(ref mut film) = layer.films.head1x1_post {
                    film.process_in_place(
                        &mut self.scratch.head_contrib_buf,
                        head_in_ch,
                        condition,
                        cond_dim,
                        frames,
                    );
                }
                for i in 0..head_accum_len {
                    self.scratch.head_accum_buf[i] += self.scratch.head_contrib_buf[i];
                }
            } else if let Some(ref mut film) = layer.films.head1x1_post {
                self.scratch.head_contrib_buf[..head_accum_len]
                    .copy_from_slice(&self.scratch.mixin_out_buf[..head_accum_len]);
                film.process_in_place(
                    &mut self.scratch.head_contrib_buf,
                    head_in_ch,
                    condition,
                    cond_dim,
                    frames,
                );
                for i in 0..head_accum_len {
                    self.scratch.head_accum_buf[i] += self.scratch.head_contrib_buf[i];
                }
            } else {
                for i in 0..head_accum_len {
                    self.scratch.head_accum_buf[i] += self.scratch.mixin_out_buf[i];
                }
            }
        }

        // 4. Final head_rechannel -> `head_out_buf`
        self.head_rechannel.process_block(
            &self.scratch.head_accum_buf,
            head_in_ch,
            frames,
            &mut self.scratch.head_out_buf,
            self.head_size,
        );
    }
}

/// Optional post-stack head (`(Activation, CausalConv1d)` chain) for NAM WaveNet.
#[derive(Debug, Clone)]
pub struct WaveNetPostHead {
    layers: Vec<(Activation, CausalConv1d)>,
    in_channels: usize,
    out_channels: usize,
    max_dim: usize,
    buf_a: Vec<f32>,
    buf_b: Vec<f32>,
}

impl WaveNetPostHead {
    pub fn new(
        layers: Vec<(Activation, CausalConv1d)>,
        max_block: usize,
    ) -> Result<Self, &'static str> {
        if layers.is_empty() {
            return Err("WaveNetPostHead requires at least one layer");
        }
        for pair in layers.windows(2) {
            if pair[0].1.out_channels() != pair[1].1.in_channels() {
                return Err("WaveNetPostHead layer channels do not chain");
            }
        }
        let in_channels = layers[0].1.in_channels();
        let out_channels = layers[layers.len() - 1].1.out_channels();
        let mut max_dim = in_channels.max(out_channels);
        for (_, conv) in &layers {
            max_dim = max_dim.max(conv.in_channels()).max(conv.out_channels());
        }
        let max_block = max_block.max(1);
        Ok(Self {
            layers,
            in_channels,
            out_channels,
            max_dim,
            buf_a: vec![0.0; max_block * max_dim],
            buf_b: vec![0.0; max_block * max_dim],
        })
    }

    #[inline]
    pub fn layers(&self) -> &[(Activation, CausalConv1d)] {
        &self.layers
    }

    #[inline]
    pub fn in_channels(&self) -> usize {
        self.in_channels
    }

    #[inline]
    pub fn out_channels(&self) -> usize {
        self.out_channels
    }

    #[inline]
    pub fn reset(&mut self) {
        for (_, conv) in &mut self.layers {
            conv.reset();
        }
    }

    #[inline]
    pub fn lookback(&self) -> usize {
        self.layers.iter().map(|(_, c)| c.lookback()).sum()
    }

    fn process_chunk(&mut self, input: &[f32], frames: usize, output: &mut [f32]) {
        let stride = self.max_dim;
        for f in 0..frames {
            self.buf_a[f * stride..f * stride + self.in_channels]
                .copy_from_slice(&input[f * self.in_channels..(f + 1) * self.in_channels]);
        }

        let mut src_is_a = true;
        for (act, conv) in &mut self.layers {
            let in_c = conv.in_channels();
            if src_is_a {
                for f in 0..frames {
                    act.apply_frame_in_place(&mut self.buf_a[f * stride..f * stride + in_c]);
                }
                conv.process_block(&self.buf_a, stride, frames, &mut self.buf_b, stride);
            } else {
                for f in 0..frames {
                    act.apply_frame_in_place(&mut self.buf_b[f * stride..f * stride + in_c]);
                }
                conv.process_block(&self.buf_b, stride, frames, &mut self.buf_a, stride);
            }
            src_is_a = !src_is_a;
        }

        let final_buf = if src_is_a { &self.buf_a } else { &self.buf_b };
        for f in 0..frames {
            output[f * self.out_channels..(f + 1) * self.out_channels]
                .copy_from_slice(&final_buf[f * stride..f * stride + self.out_channels]);
        }
    }
}

/// Complete NAM v0.5 – v0.7 WaveNet model.
///
/// Chunks arbitrary host block lengths into internal `max_block = 64` slices with zero
/// heap allocations on the audio thread.
#[derive(Debug, Clone)]
pub struct WaveNetModel {
    in_channels: usize,
    condition_size: usize,
    out_channels: usize,
    layer_arrays: Vec<WaveNetLayerArray>,
    head: Option<WaveNetPostHead>,
    head_scale: f32,
    condition_dsp: Option<Box<NeuralEffectModel>>,
    max_block: usize,
    in_chunk_buf: Vec<f32>,
    cond_chunk_buf: Vec<f32>,
    out_chunk_buf: Vec<f32>,
    metadata: ModelMetadata,
}

impl WaveNetModel {
    pub fn new(
        layer_arrays: Vec<WaveNetLayerArray>,
        head: Option<WaveNetPostHead>,
        head_scale: f32,
        condition_dsp: Option<Box<NeuralEffectModel>>,
        max_block: usize,
        metadata: ModelMetadata,
    ) -> Result<Self, &'static str> {
        if layer_arrays.is_empty() {
            return Err("WaveNetModel requires at least one LayerArray");
        }
        let in_channels = layer_arrays[0].input_size();
        let condition_size = layer_arrays[0].condition_size();
        for pair in layer_arrays.windows(2) {
            if pair[0].channels() != pair[1].input_size() {
                return Err("WaveNetModel LayerArray channel/input_size mismatch");
            }
            if pair[0].head_size() != pair[1].head_in_channels() {
                return Err("WaveNetModel LayerArray head_size mismatch");
            }
            if pair[0].condition_size() != pair[1].condition_size() {
                return Err("WaveNetModel LayerArray condition_size mismatch");
            }
        }
        let last_head_size = layer_arrays[layer_arrays.len() - 1].head_size();
        let out_channels = if let Some(ref h) = head {
            if h.in_channels() != last_head_size {
                return Err("WaveNetModel PostHead input channels mismatch");
            }
            h.out_channels()
        } else {
            last_head_size
        };
        if let Some(ref cdsp) = condition_dsp
            && cdsp.output_channels() != condition_size
        {
            return Err("WaveNetModel condition_dsp output channels != condition_size");
        }

        let max_block = max_block.max(1);
        Ok(Self {
            in_channels,
            condition_size,
            out_channels,
            layer_arrays,
            head,
            head_scale,
            condition_dsp,
            max_block,
            in_chunk_buf: vec![0.0; max_block * in_channels],
            cond_chunk_buf: vec![0.0; max_block * condition_size],
            out_chunk_buf: vec![0.0; max_block * out_channels],
            metadata,
        })
    }

    #[inline]
    pub fn in_channels(&self) -> usize {
        self.in_channels
    }

    #[inline]
    pub fn condition_size(&self) -> usize {
        self.condition_size
    }

    #[inline]
    pub fn out_channels(&self) -> usize {
        self.out_channels
    }

    #[inline]
    pub fn layer_arrays(&self) -> &[WaveNetLayerArray] {
        &self.layer_arrays
    }

    #[inline]
    pub fn head(&self) -> Option<&WaveNetPostHead> {
        self.head.as_ref()
    }

    #[inline]
    pub fn head_scale(&self) -> f32 {
        self.head_scale
    }

    #[inline]
    pub fn condition_dsp(&self) -> Option<&NeuralEffectModel> {
        self.condition_dsp.as_deref()
    }

    #[inline]
    pub fn metadata(&self) -> &ModelMetadata {
        &self.metadata
    }

    #[inline]
    pub fn metadata_mut(&mut self) -> &mut ModelMetadata {
        &mut self.metadata
    }

    /// Receptive field in samples (used for pre-warming silence).
    pub fn receptive_field(&self) -> usize {
        let mut lookback: usize = 0;
        for arr in &self.layer_arrays {
            for layer in &arr.layers {
                lookback += layer.conv.lookback();
            }
        }
        if let Some(ref head) = self.head {
            lookback += head.lookback();
        }
        let cond_rf = self
            .condition_dsp
            .as_ref()
            .map_or(0, |c| c.prewarm_samples());
        (1 + lookback) + cond_rf
    }

    /// Clear all convolution ring buffers (and `condition_dsp`) without reallocating.
    #[inline]
    pub fn reset(&mut self) {
        for arr in &mut self.layer_arrays {
            arr.reset();
        }
        if let Some(ref mut head) = self.head {
            head.reset();
        }
        if let Some(ref mut cdsp) = self.condition_dsp {
            cdsp.reset();
        }
    }

    /// Process arbitrary block lengths in internal `max_block` chunks with zero allocations.
    pub fn process_block(&mut self, input: &[f32], cond: &[&[f32]], output: &mut [f32]) {
        if self.in_channels == 0 || self.out_channels == 0 {
            return;
        }
        let mut frames = (input.len() / self.in_channels).min(output.len() / self.out_channels);
        for c in cond {
            frames = frames.min(c.len());
        }
        if frames == 0 {
            return;
        }

        let in_ch = self.in_channels;
        let cond_dim = self.condition_size;
        let out_ch = self.out_channels;
        let mut offset = 0;

        while offset < frames {
            let chunk = (frames - offset).min(self.max_block);

            // 1. Copy & sanitize audio input chunk.
            let in_len = chunk * in_ch;
            let in_src = &input[offset * in_ch..offset * in_ch + in_len];
            for i in 0..in_len {
                self.in_chunk_buf[i] = sanitize_input_f32(in_src[i]);
            }

            // 2. Build conditioning buffer for this chunk.
            if let Some(ref mut cdsp) = self.condition_dsp {
                let mut cond_slices: [&[f32]; MAX_STACK_COND] = [&[]; MAX_STACK_COND];
                let n_cond = cond.len().min(MAX_STACK_COND);
                for i in 0..n_cond {
                    cond_slices[i] = &cond[i][offset..offset + chunk];
                }
                cdsp.process_block(
                    &self.in_chunk_buf[..in_len],
                    &cond_slices[..n_cond],
                    &mut self.cond_chunk_buf[..chunk * cond_dim],
                );
            } else if cond.is_empty() {
                if cond_dim == in_ch {
                    self.cond_chunk_buf[..in_len].copy_from_slice(&self.in_chunk_buf[..in_len]);
                } else {
                    self.cond_chunk_buf[..chunk * cond_dim].fill(0.0);
                    let copy_ch = cond_dim.min(in_ch);
                    for f in 0..chunk {
                        self.cond_chunk_buf[f * cond_dim..f * cond_dim + copy_ch]
                            .copy_from_slice(&self.in_chunk_buf[f * in_ch..f * in_ch + copy_ch]);
                    }
                }
            } else if cond.len() == cond_dim {
                for f in 0..chunk {
                    for (c, buf) in cond.iter().enumerate() {
                        self.cond_chunk_buf[f * cond_dim + c] = sanitize_input_f32(buf[offset + f]);
                    }
                }
            } else if in_ch + cond.len() == cond_dim {
                for f in 0..chunk {
                    let dst = f * cond_dim;
                    for c in 0..in_ch {
                        self.cond_chunk_buf[dst + c] = self.in_chunk_buf[f * in_ch + c];
                    }
                    for (k, buf) in cond.iter().enumerate() {
                        self.cond_chunk_buf[dst + in_ch + k] = sanitize_input_f32(buf[offset + f]);
                    }
                }
            } else {
                self.cond_chunk_buf[..chunk * cond_dim].fill(0.0);
                let copy_c = cond.len().min(cond_dim);
                for f in 0..chunk {
                    for (c, buf) in cond.iter().take(copy_c).enumerate() {
                        self.cond_chunk_buf[f * cond_dim + c] = sanitize_input_f32(buf[offset + f]);
                    }
                }
            }

            // 3. Run stacked LayerArrays.
            let cond_slice = &self.cond_chunk_buf[..chunk * cond_dim];
            self.layer_arrays[0].process_chunk(
                &self.in_chunk_buf[..in_len],
                cond_slice,
                None,
                chunk,
            );
            for i in 1..self.layer_arrays.len() {
                let (prev_slice, rest) = self.layer_arrays.split_at_mut(i);
                let prev = &prev_slice[i - 1];
                rest[0].process_chunk(
                    prev.layer_out_slice(chunk),
                    cond_slice,
                    Some(prev.head_out_slice(chunk)),
                    chunk,
                );
            }

            // 4. Optional post-stack head & head_scale.
            let last_head = self.layer_arrays[self.layer_arrays.len() - 1].head_out_slice(chunk);
            let out_len = chunk * out_ch;
            if let Some(ref mut head) = self.head {
                head.process_chunk(last_head, chunk, &mut self.out_chunk_buf[..out_len]);
            } else {
                self.out_chunk_buf[..out_len].copy_from_slice(&last_head[..out_len]);
            }

            let out_dst = &mut output[offset * out_ch..offset * out_ch + out_len];
            for i in 0..out_len {
                out_dst[i] = flush_subnormal_f32(self.out_chunk_buf[i] * self.head_scale);
            }

            offset += chunk;
        }
    }
}

// ============================================================================
// Linear FIR
// ============================================================================

/// Causal FIR model (`receptive_field`, optional `bias`).
#[derive(Debug, Clone)]
pub struct LinearFirModel {
    conv: CausalConv1d,
    in_channels: usize,
    out_channels: usize,
    receptive_field: usize,
    max_block: usize,
    in_scratch: Vec<f32>,
    out_scratch: Vec<f32>,
    metadata: ModelMetadata,
}

impl LinearFirModel {
    pub fn new(
        in_channels: usize,
        out_channels: usize,
        receptive_field: usize,
        weights: &[f32],
        bias: Option<Vec<f32>>,
        max_block: usize,
        metadata: ModelMetadata,
    ) -> Result<Self, &'static str> {
        let max_block = max_block.max(1);
        let conv = CausalConv1d::from_pytorch_weights(
            in_channels,
            out_channels,
            receptive_field,
            1,
            1,
            weights,
            bias,
            max_block,
        )?;
        Ok(Self {
            conv,
            in_channels,
            out_channels,
            receptive_field,
            max_block,
            in_scratch: vec![0.0; max_block * in_channels],
            out_scratch: vec![0.0; max_block * out_channels],
            metadata,
        })
    }

    #[inline]
    pub fn conv(&self) -> &CausalConv1d {
        &self.conv
    }

    #[inline]
    pub fn in_channels(&self) -> usize {
        self.in_channels
    }

    #[inline]
    pub fn out_channels(&self) -> usize {
        self.out_channels
    }

    #[inline]
    pub fn receptive_field(&self) -> usize {
        self.receptive_field
    }

    #[inline]
    pub fn metadata(&self) -> &ModelMetadata {
        &self.metadata
    }

    #[inline]
    pub fn metadata_mut(&mut self) -> &mut ModelMetadata {
        &mut self.metadata
    }

    #[inline]
    pub fn reset(&mut self) {
        self.conv.reset();
    }

    pub fn process_block(&mut self, input: &[f32], output: &mut [f32]) {
        if self.in_channels == 0 || self.out_channels == 0 {
            return;
        }
        let frames = (input.len() / self.in_channels).min(output.len() / self.out_channels);
        if frames == 0 {
            return;
        }
        let mut offset = 0;
        while offset < frames {
            let chunk = (frames - offset).min(self.max_block);
            let in_len = chunk * self.in_channels;
            let out_len = chunk * self.out_channels;
            let src = &input[offset * self.in_channels..offset * self.in_channels + in_len];
            for i in 0..in_len {
                self.in_scratch[i] = sanitize_input_f32(src[i]);
            }
            self.conv.process_block(
                &self.in_scratch[..in_len],
                self.in_channels,
                chunk,
                &mut self.out_scratch[..out_len],
                self.out_channels,
            );
            let dst = &mut output[offset * self.out_channels..offset * self.out_channels + out_len];
            for i in 0..out_len {
                dst[i] = flush_subnormal_f32(self.out_scratch[i]);
            }
            offset += chunk;
        }
    }
}

// ============================================================================
// Unified NeuralEffectModel
// ============================================================================

/// Unified real-time neural audio effect model across all supported architectures.
#[derive(Debug, Clone)]
pub enum NeuralEffectModel {
    WaveNet(Box<WaveNetModel>),
    Lstm(Box<LstmModel>),
    Gru(Box<GruModel>),
    Mlp(Box<MlpModel>),
    Linear(Box<LinearFirModel>),
}

impl NeuralEffectModel {
    /// Process a block of audio samples with optional conditioning channels (0 allocations).
    pub fn process_block(&mut self, input: &[f32], cond: &[&[f32]], output: &mut [f32]) {
        match self {
            Self::WaveNet(m) => m.process_block(input, cond, output),
            Self::Lstm(m) => m.process_block(input, cond, output),
            Self::Gru(m) => m.process_block(input, cond, output),
            Self::Mlp(m) => m.process_block(input, cond, output),
            Self::Linear(m) => m.process_block(input, output),
        }
    }

    /// Number of silence samples required to flush/settle the model's receptive field.
    pub fn prewarm_samples(&self) -> usize {
        match self {
            Self::WaveNet(m) => m.receptive_field(),
            Self::Linear(m) => m.receptive_field(),
            Self::Lstm(_) | Self::Gru(_) | Self::Mlp(_) => 0,
        }
    }

    /// Run silence through `prewarm_samples()` to settle convolution history / steady-state DC.
    pub fn prewarm(&mut self) {
        let mut remaining = self.prewarm_samples();
        if remaining == 0 {
            return;
        }
        let in_ch = self.input_channels().max(1);
        let out_ch = self.output_channels().max(1);
        const CHUNK: usize = DEFAULT_MAX_BLOCK;

        if in_ch <= 8 && out_ch <= 8 {
            let silence = [0.0_f32; CHUNK * 8];
            let mut discard = [0.0_f32; CHUNK * 8];
            while remaining > 0 {
                let n = remaining.min(CHUNK);
                self.process_block(&silence[..n * in_ch], &[], &mut discard[..n * out_ch]);
                remaining -= n;
            }
        } else {
            let silence = vec![0.0_f32; CHUNK * in_ch];
            let mut discard = vec![0.0_f32; CHUNK * out_ch];
            while remaining > 0 {
                let n = remaining.min(CHUNK);
                self.process_block(&silence[..n * in_ch], &[], &mut discard[..n * out_ch]);
                remaining -= n;
            }
        }
    }

    /// Reset all internal history and recurrent state without reallocating.
    pub fn reset(&mut self) {
        match self {
            Self::WaveNet(m) => m.reset(),
            Self::Lstm(m) => m.reset(),
            Self::Gru(m) => m.reset(),
            Self::Mlp(m) => m.reset(),
            Self::Linear(m) => m.reset(),
        }
    }

    #[inline]
    pub fn input_channels(&self) -> usize {
        match self {
            Self::WaveNet(m) => m.in_channels(),
            Self::Lstm(m) => m.in_dim(),
            Self::Gru(m) => m.in_dim(),
            Self::Mlp(m) => m.in_dim(),
            Self::Linear(m) => m.in_channels(),
        }
    }

    #[inline]
    pub fn output_channels(&self) -> usize {
        match self {
            Self::WaveNet(m) => m.out_channels(),
            Self::Lstm(m) => m.out_dim(),
            Self::Gru(m) => m.out_dim(),
            Self::Mlp(m) => m.out_dim(),
            Self::Linear(m) => m.out_channels(),
        }
    }

    #[inline]
    pub fn condition_channels(&self) -> usize {
        match self {
            Self::WaveNet(m) => m.condition_size(),
            Self::Lstm(m) => m.in_dim().saturating_sub(1),
            Self::Gru(m) => m.in_dim().saturating_sub(1),
            Self::Mlp(m) => m.in_dim().saturating_sub(1),
            Self::Linear(_) => 0,
        }
    }

    #[inline]
    pub fn expected_sample_rate(&self) -> Option<f64> {
        self.metadata().sample_rate
    }

    #[inline]
    pub fn metadata(&self) -> &ModelMetadata {
        match self {
            Self::WaveNet(m) => m.metadata(),
            Self::Lstm(m) => m.metadata(),
            Self::Gru(m) => m.metadata(),
            Self::Mlp(m) => m.metadata(),
            Self::Linear(m) => m.metadata(),
        }
    }

    #[inline]
    pub fn metadata_mut(&mut self) -> &mut ModelMetadata {
        match self {
            Self::WaveNet(m) => m.metadata_mut(),
            Self::Lstm(m) => m.metadata_mut(),
            Self::Gru(m) => m.metadata_mut(),
            Self::Mlp(m) => m.metadata_mut(),
            Self::Linear(m) => m.metadata_mut(),
        }
    }
}
