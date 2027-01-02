//! `manifold/neural-classifier`: ultra-low-latency (`< 10 ms` algorithmic latency)
//! dual-path percussion/beatbox onset classifier + continuous 2D MorphBank `(x, y)`
//! timbre encoder.
//!
//! Architecture:
//! - **Path A (0-frame-delay IIR onset gate):** 2nd-order Butterworth HPF (`75 Hz`) ->
//!   fast/slow asymmetric IIR envelopes -> Schmitt hysteresis (`onThresholdDb` /
//!   `offThresholdDb`) + ambient noise floor gate + minimum dwell (`32` samples) +
//!   refractory hold (`45 ms`, with flam override at `>= 20 ms` if `+14 dB` jump &
//!   class changes).
//! - **Path B (`2.67 ms` hop @ 48 kHz):** `256`-sample Hann window, `128`-sample hop,
//!   `512`-pt zero-padded real FFT -> `24` log-Mel bands (`log2(1 + 10*E)`) + `4`
//!   descriptors (`45–160 Hz` sub-bass biquad RMS, HFC ratio, spectral flatness,
//!   positive log-energy flux) = **`28` features/frame**.
//! - **Shared Backbone (exact `9,367` parameters, `C = 48`):**
//!   `PW(28->48) -> 3x [Causal DWConv1D(48, k=3, d=1,2,4) + ReLU + PW(48->48) + residual]`
//!   with fixed L1-resident ring buffers `[3, 5, 9] x 48` (`3,264` bytes):
//!   - **Head A (`48 -> 5` softmax):** committed 2 hops (`5.33 ms`) after onset
//!     (`p_max >= minConfidence && margin >= 0.20 && class != NONE`).
//!   - **4-Shot Live Prototype Calibration (`apply_command`):** captures committed
//!     hits' 48-dim embeddings into normalized cosine prototypes with zero allocs.
//!   - **Head B (`48 -> 2` `tanh`):** smoothed by a 1€ Filter + silence-hold VAD freeze.
//!
//! Built-in starter weights are 100% original MIT analytically constructed weights.
//! Custom `MFNN-TCN` binaries hot-swap atomically via `receive_resource` + `ModelSlot`.

use core::f32::consts::TAU;

use manifold_neural_rt::{
    LoadError, MfnnKind, ModelMetadata, ModelSlot, PackedMatrix, decode_mfnn_blob,
    encode_mfnn_blob, fast_exp_f32, fast_tanh_f32, flush_subnormal_f32, matvec, sanitize_input_f32,
};
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, EventKind, GraphError, resource,
};

use crate::fft_mini::{Biquad, MelFilterbank, RealFft, hann_window_periodic};

pub const CLASSIFIER_TYPE_ID: &str = "manifold/neural-classifier";
pub const TCN_PAYLOAD_VERSION: u32 = 1;

pub const TCN_IN_FEATURES: usize = 28;
pub const TCN_CHANNELS: usize = 48;
pub const TCN_BLOCKS: usize = 3;
pub const TCN_KERNEL: usize = 3;
pub const TCN_DILATIONS: [usize; TCN_BLOCKS] = [1, 2, 4];
pub const TCN_NUM_CLASSES: usize = 5; // 0=None, 1=Kick, 2=Snare, 3=ClosedHat, 4=OpenHat
pub const TCN_MORPH_DIMS: usize = 2;
pub const TCN_EXACT_PARAM_COUNT: usize = 9_367;

const STFT_WIN: usize = 256;
const STFT_HOP: usize = 128;
const STFT_FFT: usize = 512;
const N_MELS: usize = 24;
const COMMIT_MARGIN_MIN: f32 = 0.20;
const MIN_DWELL_SAMPLES: usize = 32;
const MIDI_QUEUE_CAP: usize = 32;

// Parameter IDs.
pub const PARAM_ON_THRESHOLD_DB: u32 = 0;
pub const PARAM_OFF_THRESHOLD_DB: u32 = 1;
pub const PARAM_NOISE_FLOOR_DB: u32 = 2;
pub const PARAM_REFRACTORY_MS: u32 = 3;
pub const PARAM_MIN_CONFIDENCE: u32 = 4;
pub const PARAM_ONE_EURO_MIN_CUTOFF: u32 = 5;
pub const PARAM_ONE_EURO_BETA: u32 = 6;
pub const PARAM_CALIBRATION_MODE: u32 = 7;

// Command opcodes.
pub const CMD_CALIBRATE_CLASS: u32 = 1;
pub const CMD_RESET_PROTOTYPES: u32 = 2;
pub const CMD_CALIBRATE_NOISE_FLOOR: u32 = 3;

// Default GM percussion MIDI note map (indexed by class 1..=4).
const DEFAULT_MIDI_NOTES: [u8; 4] = [36, 38, 42, 46]; // Kick, Snare, ClosedHat, OpenHat

// ============================================================================
// 1€ Filter (Casiez et al. 2012) — 12-line adaptive low-pass smoother
// ============================================================================

#[derive(Debug, Clone, Copy, Default)]
struct OneEuroFilter {
    initialized: bool,
    x_prev: f32,
    dx_prev: f32,
}

impl OneEuroFilter {
    #[inline]
    fn alpha(dt: f32, cutoff_hz: f32) -> f32 {
        let tau = 1.0 / (TAU * cutoff_hz.max(0.01));
        1.0 / (1.0 + tau / dt.max(1.0e-6))
    }

    #[inline]
    fn reset(&mut self) {
        self.initialized = false;
        self.x_prev = 0.0;
        self.dx_prev = 0.0;
    }

    #[inline]
    fn filter(&mut self, x: f32, dt: f32, min_cutoff: f32, beta: f32) -> f32 {
        if !self.initialized {
            self.initialized = true;
            self.x_prev = x;
            self.dx_prev = 0.0;
            return x;
        }
        let dx = (x - self.x_prev) / dt.max(1.0e-6);
        let dx_hat = self.dx_prev + Self::alpha(dt, 1.0) * (dx - self.dx_prev);
        let cutoff = min_cutoff + beta * dx_hat.abs();
        let x_hat = self.x_prev + Self::alpha(dt, cutoff) * (x - self.x_prev);
        self.x_prev = flush_subnormal_f32(x_hat);
        self.dx_prev = flush_subnormal_f32(dx_hat);
        self.x_prev
    }
}

// ============================================================================
// 9,367-Parameter C=48 DS-MicroTCN Model & MFNN-TCN Binary Codec
// ============================================================================

#[derive(Debug, Clone)]
struct DsTcnBlock {
    dilation: usize,
    /// Depthwise weights `[c][k]` where `k=0` is oldest (`t - 2*d`), `k=2` is current `t`.
    dw_w: [[f32; TCN_KERNEL]; TCN_CHANNELS],
    dw_b: [f32; TCN_CHANNELS],
    pw_w: PackedMatrix, // (48, 48)
    pw_b: [f32; TCN_CHANNELS],
}

/// Fixed L1-resident causal ring buffers (`[3, 5, 9] x 48` = `3,264` bytes).
#[derive(Debug, Clone)]
struct TcnRingState {
    ring0: [[f32; TCN_CHANNELS]; 3],
    ring1: [[f32; TCN_CHANNELS]; 5],
    ring2: [[f32; TCN_CHANNELS]; 9],
    pos: [usize; TCN_BLOCKS],
}

impl TcnRingState {
    fn new() -> Self {
        Self {
            ring0: [[0.0; TCN_CHANNELS]; 3],
            ring1: [[0.0; TCN_CHANNELS]; 5],
            ring2: [[0.0; TCN_CHANNELS]; 9],
            pos: [0; TCN_BLOCKS],
        }
    }

    fn reset(&mut self) {
        self.ring0 = [[0.0; TCN_CHANNELS]; 3];
        self.ring1 = [[0.0; TCN_CHANNELS]; 5];
        self.ring2 = [[0.0; TCN_CHANNELS]; 9];
        self.pos = [0; TCN_BLOCKS];
    }

    #[inline]
    fn ring_bytes() -> usize {
        core::mem::size_of::<[[f32; TCN_CHANNELS]; 3]>()
            + core::mem::size_of::<[[f32; TCN_CHANNELS]; 5]>()
            + core::mem::size_of::<[[f32; TCN_CHANNELS]; 9]>()
    }
}

/// Prepared `9,367`-parameter `C = 48` Depthwise-Separable MicroTCN backbone + dual heads.
#[derive(Debug, Clone)]
pub struct MicroTcnModel {
    pub metadata: ModelMetadata,
    stem_w: PackedMatrix, // (48, 28)
    stem_b: [f32; TCN_CHANNELS],
    blocks: [DsTcnBlock; TCN_BLOCKS],
    class_w: PackedMatrix, // (5, 48)
    class_b: [f32; TCN_NUM_CLASSES],
    morph_w: PackedMatrix, // (2, 48)
    morph_b: [f32; TCN_MORPH_DIMS],
    rings: TcnRingState,
    // Inline scratch buffers (zero heap allocations during inference).
    buf_x: [f32; TCN_CHANNELS],
    buf_dw: [f32; TCN_CHANNELS],
    buf_pw: [f32; TCN_CHANNELS],
}

impl MicroTcnModel {
    /// Exact trainable parameter count (`9,367`).
    #[inline]
    pub const fn param_count(&self) -> usize {
        let stem = TCN_CHANNELS * TCN_IN_FEATURES + TCN_CHANNELS;
        let per_block =
            TCN_CHANNELS * TCN_KERNEL + TCN_CHANNELS + TCN_CHANNELS * TCN_CHANNELS + TCN_CHANNELS;
        let head_a = TCN_NUM_CLASSES * TCN_CHANNELS + TCN_NUM_CLASSES;
        let head_b = TCN_MORPH_DIMS * TCN_CHANNELS + TCN_MORPH_DIMS;
        stem + TCN_BLOCKS * per_block + head_a + head_b
    }

    /// Inline L1 ring buffer footprint in bytes (`3,264` bytes).
    #[inline]
    pub const fn ring_buffer_bytes() -> usize {
        (3 + 5 + 9) * TCN_CHANNELS * core::mem::size_of::<f32>()
    }

    pub fn reset(&mut self) {
        self.rings.reset();
        self.buf_x.fill(0.0);
        self.buf_dw.fill(0.0);
        self.buf_pw.fill(0.0);
    }

    /// Run one causal hop (`28` features -> `48`-dim embedding `h_out`, `5` class logits,
    /// `2` `tanh` morph coordinates). Strictly zero heap allocations.
    pub fn step_frame(
        &mut self,
        features: &[f32; TCN_IN_FEATURES],
        h_out: &mut [f32; TCN_CHANNELS],
        class_logits: &mut [f32; TCN_NUM_CLASSES],
        morph_xy: &mut [f32; TCN_MORPH_DIMS],
    ) {
        // Stem: PW(28 -> 48).
        matvec(&self.stem_w, features, Some(&self.stem_b), &mut self.buf_x);

        // 3x [Causal DWConv1D(48, k=3, d=1,2,4) + ReLU + PW(48->48) + residual].
        for b in 0..TCN_BLOCKS {
            let block = &self.blocks[b];
            let d = block.dilation;
            let ring: &mut [[f32; TCN_CHANNELS]] = match b {
                0 => &mut self.rings.ring0,
                1 => &mut self.rings.ring1,
                _ => &mut self.rings.ring2,
            };
            let len = ring.len();
            let cur_idx = self.rings.pos[b];
            ring[cur_idx].copy_from_slice(&self.buf_x);

            let idx_t0 = (cur_idx + len - (2 * d % len)) % len;
            let idx_t1 = (cur_idx + len - (d % len)) % len;
            let idx_t2 = cur_idx;

            let tap0 = &ring[idx_t0];
            let tap1 = &ring[idx_t1];
            let tap2 = &ring[idx_t2];

            for c in 0..TCN_CHANNELS {
                let w = &block.dw_w[c];
                let v = w[0] * tap0[c] + w[1] * tap1[c] + w[2] * tap2[c] + block.dw_b[c];
                // ReLU activation.
                self.buf_dw[c] = if v > 0.0 { flush_subnormal_f32(v) } else { 0.0 };
            }

            self.rings.pos[b] = if cur_idx + 1 >= len { 0 } else { cur_idx + 1 };

            matvec(
                &block.pw_w,
                &self.buf_dw,
                Some(&block.pw_b),
                &mut self.buf_pw,
            );
            for c in 0..TCN_CHANNELS {
                self.buf_x[c] = flush_subnormal_f32(self.buf_x[c] + self.buf_pw[c]);
            }
        }

        h_out.copy_from_slice(&self.buf_x);

        // Head A: 48 -> 5 class logits.
        matvec(
            &self.class_w,
            &self.buf_x,
            Some(&self.class_b),
            class_logits,
        );

        // Head B: 48 -> 2 tanh morph coordinates.
        let mut morph_raw = [0.0_f32; TCN_MORPH_DIMS];
        matvec(
            &self.morph_w,
            &self.buf_x,
            Some(&self.morph_b),
            &mut morph_raw,
        );
        morph_xy[0] = fast_tanh_f32(morph_raw[0]);
        morph_xy[1] = fast_tanh_f32(morph_raw[1]);
    }

    /// Encode this `MicroTcnModel` into an `MFNN` v1 binary blob (`MfnnKind::MicroTcn`).
    pub fn to_mfnn_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(TCN_EXACT_PARAM_COUNT * 4 + 256);
        let push_u32 = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_le_bytes());
        let push_slice = |b: &mut Vec<u8>, data: &[f32]| {
            b.extend_from_slice(&(data.len() as u32).to_le_bytes());
            b.reserve(data.len() * 4);
            for &x in data {
                b.extend_from_slice(&x.to_le_bytes());
            }
        };

        push_u32(&mut buf, TCN_PAYLOAD_VERSION);
        push_u32(&mut buf, TCN_IN_FEATURES as u32);
        push_u32(&mut buf, TCN_CHANNELS as u32);
        push_u32(&mut buf, TCN_BLOCKS as u32);
        push_u32(&mut buf, TCN_NUM_CLASSES as u32);
        push_u32(&mut buf, TCN_MORPH_DIMS as u32);

        push_slice(&mut buf, &self.stem_w.to_row_major());
        push_slice(&mut buf, &self.stem_b);

        for block in &self.blocks {
            push_u32(&mut buf, block.dilation as u32);
            push_u32(&mut buf, TCN_KERNEL as u32);
            let mut flat_dw = [0.0_f32; TCN_CHANNELS * TCN_KERNEL];
            for c in 0..TCN_CHANNELS {
                for k in 0..TCN_KERNEL {
                    flat_dw[c * TCN_KERNEL + k] = block.dw_w[c][k];
                }
            }
            push_slice(&mut buf, &flat_dw);
            push_slice(&mut buf, &block.dw_b);
            push_slice(&mut buf, &block.pw_w.to_row_major());
            push_slice(&mut buf, &block.pw_b);
        }

        push_slice(&mut buf, &self.class_w.to_row_major());
        push_slice(&mut buf, &self.class_b);
        push_slice(&mut buf, &self.morph_w.to_row_major());
        push_slice(&mut buf, &self.morph_b);

        encode_mfnn_blob(MfnnKind::MicroTcn, &self.metadata, &buf)
    }

    /// Decode an `MFNN` v1 binary blob (`MfnnKind::MicroTcn`) into a prepared `MicroTcnModel`.
    pub fn from_mfnn_bytes(bytes: &[u8]) -> Result<Self, LoadError> {
        let blob = decode_mfnn_blob(bytes)?;
        if blob.kind != MfnnKind::MicroTcn {
            return Err(LoadError::InvalidBinary(format!(
                "expected MFNN MicroTcn blob, found {:?}",
                blob.kind
            )));
        }

        let mut pos = 0usize;
        let payload = blob.payload;

        let read_u32 = |p: &mut usize| -> Result<u32, LoadError> {
            let end = p.checked_add(4).ok_or(LoadError::UnexpectedEof)?;
            if end > payload.len() {
                return Err(LoadError::UnexpectedEof);
            }
            let v = u32::from_le_bytes([
                payload[*p],
                payload[*p + 1],
                payload[*p + 2],
                payload[*p + 3],
            ]);
            *p = end;
            Ok(v)
        };

        let read_f32_vec = |p: &mut usize, expected: usize| -> Result<Vec<f32>, LoadError> {
            let len = read_u32(p)? as usize;
            if len != expected {
                return Err(LoadError::WeightCountMismatch {
                    expected,
                    actual: len,
                });
            }
            let byte_len = len.checked_mul(4).ok_or(LoadError::UnexpectedEof)?;
            let end = p.checked_add(byte_len).ok_or(LoadError::UnexpectedEof)?;
            if end > payload.len() {
                return Err(LoadError::UnexpectedEof);
            }
            let raw = &payload[*p..end];
            *p = end;
            let mut out = Vec::with_capacity(len);
            let (chunks, _) = raw.as_chunks::<4>();
            for &chunk in chunks {
                let f = f32::from_le_bytes(chunk);
                if !f.is_finite() {
                    return Err(LoadError::InvalidBinary(
                        "non-finite weight in MFNN-TCN".into(),
                    ));
                }
                out.push(f);
            }
            Ok(out)
        };

        let version = read_u32(&mut pos)?;
        if version != TCN_PAYLOAD_VERSION {
            return Err(LoadError::UnsupportedVersion(format!(
                "unsupported MFNN-TCN version {version}"
            )));
        }
        let in_f = read_u32(&mut pos)? as usize;
        let ch = read_u32(&mut pos)? as usize;
        let n_blk = read_u32(&mut pos)? as usize;
        let n_cls = read_u32(&mut pos)? as usize;
        let n_morph = read_u32(&mut pos)? as usize;

        if in_f != TCN_IN_FEATURES
            || ch != TCN_CHANNELS
            || n_blk != TCN_BLOCKS
            || n_cls != TCN_NUM_CLASSES
            || n_morph != TCN_MORPH_DIMS
        {
            return Err(LoadError::InvalidConfig(format!(
                "MFNN-TCN shape mismatch: expected (28,48,3,5,2), got ({in_f},{ch},{n_blk},{n_cls},{n_morph})"
            )));
        }

        let stem_w_vec = read_f32_vec(&mut pos, TCN_CHANNELS * TCN_IN_FEATURES)?;
        let stem_b_vec = read_f32_vec(&mut pos, TCN_CHANNELS)?;
        let mut stem_b = [0.0_f32; TCN_CHANNELS];
        stem_b.copy_from_slice(&stem_b_vec);

        let mut parsed_blocks = Vec::with_capacity(TCN_BLOCKS);
        for (b_idx, &expected_d) in TCN_DILATIONS.iter().enumerate() {
            let dil = read_u32(&mut pos)? as usize;
            let k = read_u32(&mut pos)? as usize;
            if dil != expected_d || k != TCN_KERNEL {
                return Err(LoadError::InvalidConfig(format!(
                    "MFNN-TCN block {b_idx} expected (d={expected_d}, k={TCN_KERNEL}), got (d={dil}, k={k})"
                )));
            }
            let dw_flat = read_f32_vec(&mut pos, TCN_CHANNELS * TCN_KERNEL)?;
            let dw_b_vec = read_f32_vec(&mut pos, TCN_CHANNELS)?;
            let pw_w_vec = read_f32_vec(&mut pos, TCN_CHANNELS * TCN_CHANNELS)?;
            let pw_b_vec = read_f32_vec(&mut pos, TCN_CHANNELS)?;

            let mut dw_w = [[0.0_f32; TCN_KERNEL]; TCN_CHANNELS];
            for c in 0..TCN_CHANNELS {
                for tap in 0..TCN_KERNEL {
                    dw_w[c][tap] = dw_flat[c * TCN_KERNEL + tap];
                }
            }
            let mut dw_b = [0.0_f32; TCN_CHANNELS];
            dw_b.copy_from_slice(&dw_b_vec);
            let mut pw_b = [0.0_f32; TCN_CHANNELS];
            pw_b.copy_from_slice(&pw_b_vec);

            parsed_blocks.push(DsTcnBlock {
                dilation: dil,
                dw_w,
                dw_b,
                pw_w: PackedMatrix::from_row_major(TCN_CHANNELS, TCN_CHANNELS, &pw_w_vec),
                pw_b,
            });
        }

        let class_w_vec = read_f32_vec(&mut pos, TCN_NUM_CLASSES * TCN_CHANNELS)?;
        let class_b_vec = read_f32_vec(&mut pos, TCN_NUM_CLASSES)?;
        let morph_w_vec = read_f32_vec(&mut pos, TCN_MORPH_DIMS * TCN_CHANNELS)?;
        let morph_b_vec = read_f32_vec(&mut pos, TCN_MORPH_DIMS)?;

        if pos != payload.len() {
            return Err(LoadError::InvalidBinary(
                "trailing bytes in MFNN-TCN payload".into(),
            ));
        }

        let mut class_b = [0.0_f32; TCN_NUM_CLASSES];
        class_b.copy_from_slice(&class_b_vec);
        let mut morph_b = [0.0_f32; TCN_MORPH_DIMS];
        morph_b.copy_from_slice(&morph_b_vec);

        let blocks: [DsTcnBlock; TCN_BLOCKS] = parsed_blocks
            .try_into()
            .map_err(|_| LoadError::InvalidConfig("block count mismatch".into()))?;

        Ok(Self {
            metadata: blob.metadata,
            stem_w: PackedMatrix::from_row_major(TCN_CHANNELS, TCN_IN_FEATURES, &stem_w_vec),
            stem_b,
            blocks,
            class_w: PackedMatrix::from_row_major(TCN_NUM_CLASSES, TCN_CHANNELS, &class_w_vec),
            class_b,
            morph_w: PackedMatrix::from_row_major(TCN_MORPH_DIMS, TCN_CHANNELS, &morph_w_vec),
            morph_b,
            rings: TcnRingState::new(),
            buf_x: [0.0; TCN_CHANNELS],
            buf_dw: [0.0; TCN_CHANNELS],
            buf_pw: [0.0; TCN_CHANNELS],
        })
    }

    /// Build the 100%-original MIT analytically constructed `9,367`-parameter
    /// `C = 48` DS-MicroTCN starter weights.
    ///
    /// - Channels `0..28` preserve the full 28-feature spectral/descriptor signature so
    ///   4-shot cosine prototype calibration cleanly separates arbitrary custom timbres.
    /// - Channels `28..48` compute acoustic band energies, drum-class contrast features,
    ///   brightness/noisiness axes, and multi-scale dilated temporal sustain cues.
    pub fn builtin_starter() -> Self {
        // 1. Stem PW(28 -> 48).
        let mut stem_w = vec![0.0_f32; TCN_CHANNELS * TCN_IN_FEATURES];
        let mut stem_b = [0.0_f32; TCN_CHANNELS];

        // Identity pass-through on channels 0..28.
        for i in 0..TCN_IN_FEATURES {
            stem_w[i * TCN_IN_FEATURES + i] = 1.0;
        }

        // Helper to set weight on (out_ch, in_feat).
        let mut set_stem = |ch: usize, f: usize, val: f32| {
            stem_w[ch * TCN_IN_FEATURES + f] += val;
        };

        // ch 28: Low-bass / kick energy (mel 0..2 + sub_bass biquad feat 24).
        set_stem(28, 0, 0.38);
        set_stem(28, 1, 0.22);
        set_stem(28, 24, 0.72);

        // ch 29: Low-mid snare body (mel 1..5, ~200-800 Hz).
        for f in 1..5 {
            set_stem(29, f, 0.25);
        }

        // ch 30: Mid / snare crack & wire (mel 5..16, ~900-5200 Hz).
        for f in 5..16 {
            set_stem(30, f, 1.0 / 11.0);
        }

        // ch 31: High / hi-hat sizzle (mel 17..24, ~6-16 kHz).
        for f in 17..24 {
            set_stem(31, f, 1.0 / 7.0);
        }

        // ch 32: Kick contrast (low/sub minus mid wire noise, high sizzle, HFC, and flatness).
        set_stem(32, 0, 0.38);
        set_stem(32, 1, 0.22);
        set_stem(32, 24, 0.72);
        for f in 5..16 {
            set_stem(32, f, -2.2 / 11.0);
        }
        for f in 17..24 {
            set_stem(32, f, -1.8 / 7.0);
        }
        set_stem(32, 25, -5.0);
        set_stem(32, 26, -2.5);

        // ch 33: Snare contrast (mid crack/wire + body + flatness minus pure high sizzle).
        for f in 5..16 {
            set_stem(33, f, 2.6 / 11.0);
        }
        for f in 1..5 {
            set_stem(33, f, 0.40 / 4.0);
        }
        set_stem(33, 25, 2.0);
        set_stem(33, 26, 1.8);
        set_stem(33, 24, -0.35);
        for f in 17..24 {
            set_stem(33, f, -1.4 / 7.0);
        }

        // ch 34: Hi-hat contrast (high sizzle + HFC minus low/sub/body/mid).
        for f in 17..24 {
            set_stem(34, f, 2.0 / 7.0);
        }
        set_stem(34, 25, 4.5);
        set_stem(34, 0, -0.45);
        set_stem(34, 24, -0.90);
        for f in 1..5 {
            set_stem(34, f, -0.80 / 4.0);
        }
        for f in 5..15 {
            set_stem(34, f, -0.90 / 10.0);
        }

        // ch 35: Total broadband energy.
        for f in 0..24 {
            set_stem(35, f, 1.0 / 24.0);
        }
        set_stem(35, 24, 0.25);

        // ch 36: Brightness axis (HFC + high-vs-low Mel spectral tilt) -> MorphX.
        set_stem(36, 25, 3.6);
        for f in 14..24 {
            set_stem(36, f, 0.85 / 10.0);
        }
        for f in 7..14 {
            set_stem(36, f, 0.25 / 7.0);
        }
        for f in 0..6 {
            set_stem(36, f, -0.95 / 6.0);
        }
        set_stem(36, 24, -0.55);
        stem_b[36] = -0.35;

        // ch 37: Noisiness / transient axis (flatness + flux) -> MorphY.
        set_stem(37, 26, 3.2);
        set_stem(37, 27, 1.4);
        stem_b[37] = -0.78;

        // ch 38..43: Bipolar octave-band contrasts for sharp cosine prototype separation.
        for f in 0..3 {
            set_stem(38, f, 0.4);
        }
        for f in 3..6 {
            set_stem(38, f, -0.4);
        }
        for f in 3..7 {
            set_stem(39, f, 0.35);
        }
        for f in 7..11 {
            set_stem(39, f, -0.35);
        }
        for f in 7..11 {
            set_stem(40, f, 0.35);
        }
        for f in 11..15 {
            set_stem(40, f, -0.35);
        }
        for f in 11..15 {
            set_stem(41, f, 0.35);
        }
        for f in 15..19 {
            set_stem(41, f, -0.35);
        }
        for f in 15..19 {
            set_stem(42, f, 0.35);
        }
        for f in 19..24 {
            set_stem(42, f, -0.30);
        }
        for f in 19..24 {
            set_stem(43, f, 0.30);
        }
        for f in 0..5 {
            set_stem(43, f, -0.30);
        }

        // ch 44..47: Temporal sustain / transient tracking channels fed through dilated DWConv1D.
        for f in 16..24 {
            set_stem(44, f, 1.0 / 8.0);
        }
        for f in 5..16 {
            set_stem(45, f, 1.0 / 11.0);
        }
        set_stem(46, 0, 0.5);
        set_stem(46, 24, 0.5);
        set_stem(47, 27, 1.0);

        // 2. Three Causal Dilated Depthwise-Separable Residual Blocks (d = 1, 2, 4).
        let build_block = |block_idx: usize, dilation: usize| -> DsTcnBlock {
            let mut dw_w = [[0.0_f32; TCN_KERNEL]; TCN_CHANNELS];
            let dw_b = [0.0_f32; TCN_CHANNELS];
            let mut pw_w = vec![0.0_f32; TCN_CHANNELS * TCN_CHANNELS];
            let pw_b = [0.0_f32; TCN_CHANNELS];

            // Gentle temporal smoothing on summary/contrast channels (28..37) and sustain
            // integration on channel 44 (OpenHat persistence vs ClosedHat rapid decay).
            for c in 28..36 {
                dw_w[c] = match block_idx {
                    0 => [0.15, 0.30, 0.55],
                    1 => [0.10, 0.25, 0.65],
                    _ => [0.05, 0.15, 0.80],
                };
                pw_w[c * TCN_CHANNELS + c] = 0.12;
            }
            // Channel 44 integrates past high-frequency sustain across d=1, 2, 4 taps!
            dw_w[44] = match block_idx {
                0 => [0.40, 0.40, 0.20],
                1 => [0.45, 0.35, 0.20],
                _ => [0.50, 0.30, 0.20],
            };
            pw_w[44 * TCN_CHANNELS + 44] = 0.25;

            // Channel 47 tracks sharp transient peak at current hop.
            dw_w[47] = [-0.20, 0.10, 0.90];
            pw_w[47 * TCN_CHANNELS + 47] = 0.15;

            DsTcnBlock {
                dilation,
                dw_w,
                dw_b,
                pw_w: PackedMatrix::from_row_major(TCN_CHANNELS, TCN_CHANNELS, &pw_w),
                pw_b,
            }
        };

        let blocks = [
            build_block(0, TCN_DILATIONS[0]),
            build_block(1, TCN_DILATIONS[1]),
            build_block(2, TCN_DILATIONS[2]),
        ];

        // 3. Head A (48 -> 5): [0=None, 1=Kick, 2=Snare, 3=ClosedHat, 4=OpenHat].
        let mut class_w = vec![0.0_f32; TCN_NUM_CLASSES * TCN_CHANNELS];
        let class_b = [0.15, -0.45, -0.45, -0.45, -1.8];
        let mut set_cls = |cls: usize, ch: usize, val: f32| {
            class_w[cls * TCN_CHANNELS + ch] = val;
        };

        // Class 0: None (quiet / near-zero energy).
        set_cls(0, 35, -6.0);

        // Class 1: Kick.
        set_cls(1, 32, 3.2);
        set_cls(1, 28, 1.0);
        set_cls(1, 30, -3.8);
        set_cls(1, 31, -3.0);
        set_cls(1, 25, -6.0);
        set_cls(1, 26, -3.5);

        // Class 2: Snare.
        set_cls(2, 33, 3.0);
        set_cls(2, 30, 3.5);
        set_cls(2, 29, 0.5);
        set_cls(2, 26, 2.5);
        set_cls(2, 24, -0.6);
        set_cls(2, 31, -1.6);

        // Class 3: ClosedHat.
        set_cls(3, 34, 3.2);
        set_cls(3, 31, 2.8);
        set_cls(3, 25, 5.0);
        set_cls(3, 28, -2.5);
        set_cls(3, 29, -1.6);
        set_cls(3, 30, -0.8);
        set_cls(3, 44, -0.45);
        set_cls(3, 47, 0.60);

        // Class 4: OpenHat (sustained high-band energy across dilated taps on ch 44).
        set_cls(4, 34, 2.2);
        set_cls(4, 31, 2.0);
        set_cls(4, 25, 3.2);
        set_cls(4, 28, -2.5);
        set_cls(4, 44, 1.65);

        // 4. Head B (48 -> 2): [morphX (brightness), morphY (noisiness/transient)].
        let mut morph_w = vec![0.0_f32; TCN_MORPH_DIMS * TCN_CHANNELS];
        let morph_b = [0.0, 0.0];
        morph_w[36] = 1.15;
        morph_w[TCN_CHANNELS + 37] = 1.10;

        let metadata = ModelMetadata {
            name: Some("DS-MicroTCN Starter (MIT)".into()),
            gear_type: Some("Neural Classifier".into()),
            architecture: "MFNN-TCN v1 (C=48, 9367p)".into(),
            sample_rate: Some(48_000.0),
            ..ModelMetadata::default()
        };

        let model = Self {
            metadata,
            stem_w: PackedMatrix::from_row_major(TCN_CHANNELS, TCN_IN_FEATURES, &stem_w),
            stem_b,
            blocks,
            class_w: PackedMatrix::from_row_major(TCN_NUM_CLASSES, TCN_CHANNELS, &class_w),
            class_b,
            morph_w: PackedMatrix::from_row_major(TCN_MORPH_DIMS, TCN_CHANNELS, &morph_w),
            morph_b,
            rings: TcnRingState::new(),
            buf_x: [0.0; TCN_CHANNELS],
            buf_dw: [0.0; TCN_CHANNELS],
            buf_pw: [0.0; TCN_CHANNELS],
        };
        debug_assert_eq!(model.param_count(), TCN_EXACT_PARAM_COUNT);
        debug_assert_eq!(TcnRingState::ring_bytes(), 3_264);
        model
    }
}

// ============================================================================
// 4-Shot Cosine Prototype Head (Zero-Alloc In-Place Calibration)
// ============================================================================

#[derive(Debug, Clone)]
struct PrototypeBank {
    sums: [[f32; TCN_CHANNELS]; 4],
    units: [[f32; TCN_CHANNELS]; 4],
    counts: [u32; 4],
    total_shots: u32,
}

impl PrototypeBank {
    fn new() -> Self {
        Self {
            sums: [[0.0; TCN_CHANNELS]; 4],
            units: [[0.0; TCN_CHANNELS]; 4],
            counts: [0; 4],
            total_shots: 0,
        }
    }

    fn reset(&mut self) {
        self.sums = [[0.0; TCN_CHANNELS]; 4];
        self.units = [[0.0; TCN_CHANNELS]; 4];
        self.counts = [0; 4];
        self.total_shots = 0;
    }

    /// Accumulate embedding `h` into prototype for `class_idx` (`1..=4`) and update its
    /// unit-normalized cosine vector in place (zero allocations).
    fn add_shot(&mut self, class_idx: usize, h: &[f32; TCN_CHANNELS]) {
        if !(1..=4).contains(&class_idx) {
            return;
        }
        let slot = class_idx - 1;
        // Normalize each incoming shot first so louder/quieter calibration takes carry equal weight.
        let mut norm_sq = 0.0_f32;
        for &v in h {
            norm_sq += v * v;
        }
        let inv_n = if norm_sq > 1.0e-12 {
            1.0 / norm_sq.sqrt()
        } else {
            return;
        };

        let mut sum_sq = 0.0_f32;
        for c in 0..TCN_CHANNELS {
            let s = self.sums[slot][c] + h[c] * inv_n;
            self.sums[slot][c] = s;
            sum_sq += s * s;
        }
        let inv_proto = if sum_sq > 1.0e-12 {
            1.0 / sum_sq.sqrt()
        } else {
            0.0
        };
        for c in 0..TCN_CHANNELS {
            self.units[slot][c] = self.sums[slot][c] * inv_proto;
        }
        self.counts[slot] = self.counts[slot].saturating_add(1);
        self.total_shots = self.total_shots.saturating_add(1);
    }

    /// Evaluate cosine-prototype logits `[None, c1, c2, c3, c4]` with temperature scaling.
    fn logits(&self, h: &[f32; TCN_CHANNELS]) -> [f32; TCN_NUM_CLASSES] {
        let mut norm_sq = 0.0_f32;
        for &v in h {
            norm_sq += v * v;
        }
        if norm_sq <= 1.0e-12 {
            return [4.0, -10.0, -10.0, -10.0, -10.0];
        }
        let inv_n = 1.0 / norm_sq.sqrt();
        const TEMP: f32 = 10.0;
        let mut out = [0.25 * TEMP, -1.0e6, -1.0e6, -1.0e6, -1.0e6];
        for slot in 0..4 {
            if self.counts[slot] == 0 {
                continue;
            }
            let mut dot = 0.0_f32;
            for c in 0..TCN_CHANNELS {
                dot += (h[c] * inv_n) * self.units[slot][c];
            }
            out[slot + 1] = dot * TEMP;
        }
        out
    }

    #[inline]
    fn has_any(&self) -> bool {
        self.total_shots > 0
    }
}

#[inline]
fn softmax_5(logits: &[f32; TCN_NUM_CLASSES]) -> [f32; TCN_NUM_CLASSES] {
    let mut max_v = logits[0];
    for &v in &logits[1..] {
        if v > max_v {
            max_v = v;
        }
    }
    let mut probs = [0.0_f32; TCN_NUM_CLASSES];
    let mut sum = 0.0_f32;
    for i in 0..TCN_NUM_CLASSES {
        let e = fast_exp_f32((logits[i] - max_v).clamp(-60.0, 0.0));
        probs[i] = e;
        sum += e;
    }
    let inv = if sum > 1.0e-12 { 1.0 / sum } else { 0.2 };
    for p in &mut probs {
        *p *= inv;
    }
    probs
}

// ============================================================================
// NeuralClassifierNode & NeuralClassifierFactory
// ============================================================================

#[derive(Debug, Clone, Copy)]
struct PendingOnset {
    hops_remaining: u8,
    peak_db: f32,
    is_flam_candidate: bool,
}

/// Real-time `manifold/neural-classifier` node implementing [`CustomNode`].
pub struct NeuralClassifierNode {
    sample_rate: f32,
    // Parameters
    on_threshold_db: f32,
    off_threshold_db: f32,
    noise_floor_db: f32,
    refractory_ms: f32,
    min_confidence: f32,
    one_euro_min_cutoff: f32,
    one_euro_beta: f32,
    calibration_mode: u8,
    // MIDI config & fixed-capacity zero-alloc output queue
    midi_channel: u8,
    midi_notes: [u8; 4],
    midi_queue: [(usize, EventKind); MIDI_QUEUE_CAP],
    midi_queue_len: usize,
    active_note_timers: [usize; 4], // samples remaining until automatic NoteOff
    note_gate_samples: usize,
    // Path A: 0-frame-delay FluCoMa AmpSlice onset gate
    hpf_75hz: Biquad,
    hpf_rumble_stage2: Biquad,
    env_fast: f32,
    env_slow: f32,
    env_raw: f32,
    env_rumble_hp: f32,
    ambient_env: f32,
    fast_att: f32,
    fast_rel: f32,
    slow_att: f32,
    slow_rel: f32,
    ambient_coeff: f32,
    gate_high: bool,
    dwell_counter: usize,
    sample_clock: u64,
    last_commit_clock: u64,
    last_commit_db: f32,
    last_committed_class: usize,
    onset_env_db: f32,
    pending_onset: Option<PendingOnset>,
    onset_pulse_rem: usize,
    // Path B: STFT 256-win / 128-hop / 512-FFT -> 24 Mel + 4 descriptors
    sub_bass_bp: Biquad,
    sub_sq_accum: f32,
    raw_sq_accum: f32,
    hop_sample_count: usize,
    stft_ring: [f32; STFT_WIN],
    stft_ring_pos: usize,
    hann_win: Vec<f32>,
    inv_power_scale: f32,
    fft: RealFft,
    mel_bank: MelFilterbank,
    windowed_scratch: Vec<f32>,
    re_scratch: Vec<f32>,
    im_scratch: Vec<f32>,
    power_scratch: Vec<f32>,
    prev_mel: [f32; N_MELS],
    features: [f32; TCN_IN_FEATURES],
    // Shared 9,367-param DS-MicroTCN + wait-free ModelSlot hot-swap
    active_model: Box<MicroTcnModel>,
    model_slot: ModelSlot<MicroTcnModel>,
    custom_bytes: Option<Vec<u8>>,
    // 4-shot prototype calibration (zero allocs)
    prototypes: PrototypeBank,
    pending_cal_class: Option<usize>,
    // 1€ Filter for continuous MorphBank (x, y) + silence-hold freeze
    euro_x: OneEuroFilter,
    euro_y: OneEuroFilter,
    hop_dt: f32,
    morph_x: f32,
    morph_y: f32,
    // Published control values
    current_class_id: f32,
    current_confidence: f32,
    // Pre-allocated per-block output staging (size max_frames)
    out_morph_x: Vec<f32>,
    out_morph_y: Vec<f32>,
    out_onset_gate: Vec<f32>,
    out_class_id: Vec<f32>,
    out_confidence: Vec<f32>,
}

impl NeuralClassifierNode {
    pub fn new(sample_rate: f32, max_frames: usize) -> Self {
        let sr = sample_rate.max(8_000.0);
        let mf = max_frames.max(64);
        let hann_win = hann_window_periodic(STFT_WIN);
        let sum_w2: f32 = hann_win.iter().map(|w| w * w).sum();
        // Parseval one-sided power scale calibrated for `log2(1 + 10 * E)` dynamic range.
        let inv_power_scale = 8.0 / ((STFT_FFT as f32) * sum_w2.max(1.0));
        let f_max = (sr * 0.5).min(16_000.0);

        Self {
            sample_rate: sr,
            on_threshold_db: 9.0,
            off_threshold_db: 3.0,
            noise_floor_db: -50.0,
            refractory_ms: 45.0,
            min_confidence: 0.60,
            one_euro_min_cutoff: 1.2,
            one_euro_beta: 0.08,
            calibration_mode: 0,
            midi_channel: 0,
            midi_notes: DEFAULT_MIDI_NOTES,
            midi_queue: [(0, EventKind::AllNotesOff); MIDI_QUEUE_CAP],
            midi_queue_len: 0,
            active_note_timers: [0; 4],
            note_gate_samples: ((0.030 * sr).round() as usize).max(64),
            hpf_75hz: Biquad::highpass_butterworth(sr, 75.0),
            hpf_rumble_stage2: Biquad::highpass_butterworth(sr, 75.0),
            env_fast: 1.0e-6,
            env_slow: 1.0e-6,
            env_raw: 1.0e-6,
            env_rumble_hp: 1.0e-6,
            ambient_env: 1.0e-6,
            fast_att: 1.0 - (-1.0 / (0.0005 * sr)).exp(),
            fast_rel: 1.0 - (-1.0 / (0.018 * sr)).exp(),
            slow_att: 1.0 - (-1.0 / (0.012 * sr)).exp(),
            slow_rel: 1.0 - (-1.0 / (0.100 * sr)).exp(),
            ambient_coeff: 1.0 - (-1.0 / (0.250 * sr)).exp(),
            gate_high: false,
            dwell_counter: 0,
            sample_clock: 0,
            last_commit_clock: 0,
            last_commit_db: -120.0,
            last_committed_class: 0,
            onset_env_db: -120.0,
            pending_onset: None,
            onset_pulse_rem: 0,
            sub_bass_bp: Biquad::bandpass_hz(sr, 45.0, 160.0),
            sub_sq_accum: 0.0,
            raw_sq_accum: 0.0,
            hop_sample_count: 0,
            stft_ring: [0.0; STFT_WIN],
            stft_ring_pos: 0,
            hann_win,
            inv_power_scale,
            fft: RealFft::new(STFT_FFT),
            mel_bank: MelFilterbank::new(sr, STFT_FFT, N_MELS, 60.0, f_max),
            windowed_scratch: vec![0.0; STFT_WIN],
            re_scratch: vec![0.0; STFT_FFT],
            im_scratch: vec![0.0; STFT_FFT],
            power_scratch: vec![0.0; STFT_FFT / 2 + 1],
            prev_mel: [0.0; N_MELS],
            features: [0.0; TCN_IN_FEATURES],
            active_model: Box::new(MicroTcnModel::builtin_starter()),
            model_slot: ModelSlot::new(),
            custom_bytes: None,
            prototypes: PrototypeBank::new(),
            pending_cal_class: None,
            euro_x: OneEuroFilter::default(),
            euro_y: OneEuroFilter::default(),
            hop_dt: (STFT_HOP as f32) / sr,
            morph_x: 0.0,
            morph_y: 0.0,
            current_class_id: 0.0,
            current_confidence: 0.0,
            out_morph_x: vec![0.0; mf],
            out_morph_y: vec![0.0; mf],
            out_onset_gate: vec![0.0; mf],
            out_class_id: vec![0.0; mf],
            out_confidence: vec![0.0; mf],
        }
    }

    #[inline]
    fn push_midi(&mut self, offset: usize, event: EventKind) {
        if self.midi_queue_len < MIDI_QUEUE_CAP {
            self.midi_queue[self.midi_queue_len] = (offset, event);
            self.midi_queue_len += 1;
        }
    }

    /// Execute Path B on the completed 128-sample hop:
    /// 256-pt Hann window -> 512-pt FFT -> 28 features -> 9,367-param DS-MicroTCN ->
    /// Head B 1€ Filter MorphBank XY + Head A 2-hop onset commit / prototype capture.
    fn process_hop(&mut self, block_sample_offset: usize) {
        let inv_hop = 1.0 / (STFT_HOP as f32);
        let sub_rms = (self.sub_sq_accum * inv_hop).sqrt();
        let raw_mean_sq = self.raw_sq_accum * inv_hop;
        self.sub_sq_accum = 0.0;
        self.raw_sq_accum = 0.0;

        // 1. Linearize 256-sample STFT ring and apply Hann window.
        let pos = self.stft_ring_pos;
        let first_len = STFT_WIN - pos;
        for i in 0..first_len {
            self.windowed_scratch[i] = self.stft_ring[pos + i] * self.hann_win[i];
        }
        for i in 0..pos {
            self.windowed_scratch[first_len + i] = self.stft_ring[i] * self.hann_win[first_len + i];
        }

        // 2. 512-pt zero-padded real FFT + scaled one-sided power spectrum.
        self.fft.forward_real(
            &self.windowed_scratch,
            &mut self.re_scratch,
            &mut self.im_scratch,
        );
        self.fft
            .power_spectrum(&self.re_scratch, &self.im_scratch, &mut self.power_scratch);
        for p in &mut self.power_scratch {
            *p *= self.inv_power_scale;
        }

        // 3. 24 log-Mel bands: log2(1 + 10 * E).
        self.mel_bank
            .apply_log2(&self.power_scratch, &mut self.features[..N_MELS]);

        // 4. Four spectral/temporal descriptors (features 24..28).
        // Feature 24: 45-160 Hz sub-bass biquad RMS (log-scaled).
        self.features[24] = (1.0 + 10.0 * sub_rms).log2();

        // Feature 25 (HFC ratio) & Feature 26 (spectral flatness / Wiener entropy).
        let bins = STFT_FFT / 2 + 1;
        let mut weighted_sum = 0.0_f32;
        let mut total_power = 0.0_f32;
        let mut log_sum = 0.0_f32;
        for (k, &pk) in self.power_scratch.iter().enumerate().take(bins).skip(1) {
            weighted_sum += (k as f32) * pk;
            total_power += pk;
            log_sum += (pk + 1.0e-10).ln();
        }
        let hfc_ratio = if total_power > 1.0e-9 {
            (weighted_sum / ((bins - 1) as f32 * total_power)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let arith_mean = total_power / ((bins - 1) as f32);
        let geom_mean = fast_exp_f32((log_sum / ((bins - 1) as f32)).clamp(-60.0, 20.0));
        let flatness = if arith_mean > 1.0e-9 {
            (geom_mean / arith_mean).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.features[25] = hfc_ratio;
        self.features[26] = flatness;

        // Feature 27: positive log-Mel energy flux.
        let mut flux = 0.0_f32;
        for m in 0..N_MELS {
            let diff = self.features[m] - self.prev_mel[m];
            if diff > 0.0 {
                flux += diff;
            }
            self.prev_mel[m] = self.features[m];
        }
        self.features[27] = flux / (N_MELS as f32);

        // 5. Run shared 9,367-parameter DS-MicroTCN backbone + Head A & Head B.
        let mut embedding = [0.0_f32; TCN_CHANNELS];
        let mut raw_logits = [0.0_f32; TCN_NUM_CLASSES];
        let mut raw_morph = [0.0_f32; TCN_MORPH_DIMS];
        self.active_model.step_frame(
            &self.features,
            &mut embedding,
            &mut raw_logits,
            &mut raw_morph,
        );

        // 6. Head B: 1€ Filter smoothing + silence-hold VAD freezing.
        let frame_rms = raw_mean_sq.sqrt();
        let frame_db = 20.0 * (frame_rms + 1.0e-6).log10();
        let vad_active = frame_db >= self.noise_floor_db + 3.0;
        if vad_active {
            self.morph_x = self
                .euro_x
                .filter(
                    raw_morph[0],
                    self.hop_dt,
                    self.one_euro_min_cutoff,
                    self.one_euro_beta,
                )
                .clamp(-1.0, 1.0);
            self.morph_y = self
                .euro_y
                .filter(
                    raw_morph[1],
                    self.hop_dt,
                    self.one_euro_min_cutoff,
                    self.one_euro_beta,
                )
                .clamp(-1.0, 1.0);
        }

        // 7. Head A: 2-hop onset commit & optional 4-shot prototype capture.
        if let Some(mut pending) = self.pending_onset {
            if pending.hops_remaining > 1 {
                pending.hops_remaining -= 1;
                self.pending_onset = Some(pending);
                return;
            }
            self.pending_onset = None;

            // Reject sub-60 Hz breath rumble via phase-invariant envelope ratio through
            // cascaded 75 Hz Butterworth HPF (<= 0.245 at <= 60 Hz vs >= 0.31 at 80 Hz).
            let hp_env_ratio = self.env_rumble_hp / (self.env_raw + 1.0e-6);
            if hp_env_ratio < 0.25 && self.pending_cal_class.is_none() {
                return;
            }

            // If 4-shot calibration capture is armed via `opcode = 1`, record `h_t` in place!
            if let Some(cal_class) = self.pending_cal_class.take() {
                self.prototypes.add_shot(cal_class, &embedding);
                self.commit_hit(cal_class, 1.0, pending.peak_db, block_sample_offset);
                return;
            }

            let logits = if self.calibration_mode == 1 && self.prototypes.has_any() {
                self.prototypes.logits(&embedding)
            } else {
                raw_logits
            };
            let probs = softmax_5(&logits);

            // Pick top-1 and top-2 probabilities to check confidence & margin >= 0.20.
            let mut best_cls = 0usize;
            let mut best_p = probs[0];
            let mut second_p = 0.0_f32;
            for (c, &p) in probs.iter().enumerate().skip(1) {
                if p > best_p {
                    second_p = best_p;
                    best_p = p;
                    best_cls = c;
                } else if p > second_p {
                    second_p = p;
                }
            }
            let margin = best_p - second_p;

            if best_cls == 0 || best_p < self.min_confidence || margin < COMMIT_MARGIN_MIN {
                return;
            }
            // Flam override only commits if peak jumped >= +14 dB AND class changed!
            if pending.is_flam_candidate
                && (pending.peak_db < self.last_commit_db + 14.0
                    || best_cls == self.last_committed_class)
            {
                return;
            }

            self.commit_hit(best_cls, best_p, pending.peak_db, block_sample_offset);
        }
    }

    fn commit_hit(&mut self, class_idx: usize, confidence: f32, peak_db: f32, offset: usize) {
        if !(1..=4).contains(&class_idx) {
            return;
        }
        let slot = class_idx - 1;
        let note = self.midi_notes[slot];

        // Emit clean NoteOff first if this drum voice is still gated.
        if self.active_note_timers[slot] > 0 {
            self.push_midi(
                offset,
                EventKind::NoteOff {
                    channel: self.midi_channel,
                    note,
                },
            );
        }

        let vel = (((peak_db + 48.0) / 48.0) * 126.0 + 1.0).clamp(1.0, 127.0) as u8;
        self.push_midi(
            offset,
            EventKind::NoteOn {
                channel: self.midi_channel,
                note,
                velocity: vel,
            },
        );
        self.active_note_timers[slot] = self.note_gate_samples;

        self.last_commit_clock = self.sample_clock;
        self.last_commit_db = peak_db;
        self.last_committed_class = class_idx;
        self.current_class_id = class_idx as f32;
        self.current_confidence = confidence;
        // Emit a sample-accurate 32-sample trigger pulse on `onsetGate`.
        self.onset_pulse_rem = 32;
    }
}

impl CustomNode for NeuralClassifierNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        // Wait-free check for hot-swapped MFNN-TCN model (0 allocs, 0 drops!).
        if self.model_slot.poll_swap(&mut self.active_model) {
            self.active_model.reset();
        }

        let frames = ctx.frames();
        if frames == 0 {
            return;
        }
        let n = frames.min(self.out_morph_x.len());

        // Clear any un-drained MIDI events from a previous block.
        self.midi_queue_len = 0;

        let audio_in = ctx.connected_input_audio(0);
        let refractory_samples =
            ((self.refractory_ms * 0.001 * self.sample_rate).round() as u64).max(1);
        let flam_min_samples = ((0.020 * self.sample_rate).round() as u64).max(1);

        for i in 0..n {
            // Tick active drum MIDI note gate timers for clean NoteOff emission.
            for slot in 0..4 {
                if self.active_note_timers[slot] > 0 {
                    self.active_note_timers[slot] -= 1;
                    if self.active_note_timers[slot] == 0 {
                        self.push_midi(
                            i,
                            EventKind::NoteOff {
                                channel: self.midi_channel,
                                note: self.midi_notes[slot],
                            },
                        );
                    }
                }
            }

            let mono = match audio_in {
                Some([l, r]) => {
                    let ls = sanitize_input_f32(l.get(i).copied().unwrap_or(0.0));
                    let rs = sanitize_input_f32(r.get(i).copied().unwrap_or(0.0));
                    0.5 * (ls + rs)
                }
                None => 0.0,
            };

            // Path A: 75 Hz 2nd-order Butterworth HPF -> fast/slow asymmetric envelopes.
            let hp = self.hpf_75hz.process_sample(mono);
            let hp2 = self.hpf_rumble_stage2.process_sample(hp);
            let abs_hp = hp.abs();
            let abs_raw = mono.abs();
            let abs_hp2 = hp2.abs();

            let c_fast = if abs_hp > self.env_fast {
                self.fast_att
            } else {
                self.fast_rel
            };
            self.env_fast = flush_subnormal_f32(self.env_fast + c_fast * (abs_hp - self.env_fast));

            let c_raw = if abs_raw > self.env_raw {
                self.fast_att
            } else {
                self.fast_rel
            };
            self.env_raw = flush_subnormal_f32(self.env_raw + c_raw * (abs_raw - self.env_raw));

            let c_hp2 = if abs_hp2 > self.env_rumble_hp {
                self.fast_att
            } else {
                self.fast_rel
            };
            self.env_rumble_hp =
                flush_subnormal_f32(self.env_rumble_hp + c_hp2 * (abs_hp2 - self.env_rumble_hp));

            // Slow envelope tracks `env_fast` so steady tones settle cleanly to 0 dB ODF
            // while decaying tails remain strictly negative (zero double-triggers).
            let c_slow = if self.env_fast > self.env_slow {
                self.slow_att
            } else {
                self.slow_rel
            };
            self.env_slow =
                flush_subnormal_f32(self.env_slow + c_slow * (self.env_fast - self.env_slow));

            // Slow ambient background estimator for `opcode = 3` calibration.
            self.ambient_env = flush_subnormal_f32(
                self.ambient_env + self.ambient_coeff * (abs_hp - self.ambient_env),
            );

            let fast_db = 20.0 * (self.env_fast + 1.0e-6).log10();
            let slow_db = 20.0 * (self.env_slow + 1.0e-6).log10();
            let odf_db = fast_db - slow_db;
            self.onset_env_db = fast_db;

            // Schmitt hysteresis + minimum dwell (32 samples) + refractory & flam override.
            if self.gate_high {
                self.dwell_counter = self.dwell_counter.saturating_add(1);
                if self.dwell_counter >= MIN_DWELL_SAMPLES && odf_db < self.off_threshold_db {
                    self.gate_high = false;
                    self.dwell_counter = 0;
                }
                if let Some(ref mut pending) = self.pending_onset
                    && fast_db > pending.peak_db
                {
                    pending.peak_db = fast_db;
                }
            } else if odf_db >= self.on_threshold_db && fast_db >= self.noise_floor_db {
                let since_last = self.sample_clock.saturating_sub(self.last_commit_clock);
                let past_refractory =
                    self.last_commit_clock == 0 || since_last >= refractory_samples;
                let flam_candidate = !past_refractory && since_last >= flam_min_samples;

                if past_refractory || flam_candidate {
                    self.gate_high = true;
                    self.dwell_counter = 0;
                    // Guarantee ~2 full hops (192..320 samples = 4.0..6.67 ms @ 48 kHz)
                    // regardless of where the onset falls inside the current 128-sample hop.
                    let hops = if self.hop_sample_count > STFT_HOP / 2 {
                        3
                    } else {
                        2
                    };
                    self.pending_onset = Some(PendingOnset {
                        hops_remaining: hops,
                        peak_db: fast_db,
                        is_flam_candidate: flam_candidate,
                    });
                }
            }

            // Path B accumulation: sub-bass biquad + STFT ring + 128-sample hop counter.
            let sub = self.sub_bass_bp.process_sample(mono);
            self.sub_sq_accum += sub * sub;
            self.raw_sq_accum += mono * mono;

            self.stft_ring[self.stft_ring_pos] = mono;
            self.stft_ring_pos += 1;
            if self.stft_ring_pos >= STFT_WIN {
                self.stft_ring_pos = 0;
            }

            self.hop_sample_count += 1;
            if self.hop_sample_count >= STFT_HOP {
                self.hop_sample_count = 0;
                self.process_hop(i);
            }

            // Write sample-accurate control outputs.
            self.out_morph_x[i] = self.morph_x;
            self.out_morph_y[i] = self.morph_y;
            self.out_onset_gate[i] = if self.onset_pulse_rem > 0 {
                self.onset_pulse_rem -= 1;
                1.0
            } else {
                0.0
            };
            self.out_class_id[i] = self.current_class_id;
            self.out_confidence[i] = self.current_confidence;

            self.sample_clock = self.sample_clock.wrapping_add(1);
        }

        // Copy staged control buffers into `CustomProcessCtx` outputs.
        if let Some(dst) = ctx.output_control(1) {
            let m = n.min(dst.len());
            dst[..m].copy_from_slice(&self.out_morph_x[..m]);
        }
        if let Some(dst) = ctx.output_control(2) {
            let m = n.min(dst.len());
            dst[..m].copy_from_slice(&self.out_morph_y[..m]);
        }
        if let Some(dst) = ctx.output_control(3) {
            let m = n.min(dst.len());
            dst[..m].copy_from_slice(&self.out_onset_gate[..m]);
        }
        if let Some(dst) = ctx.output_control(4) {
            let m = n.min(dst.len());
            dst[..m].copy_from_slice(&self.out_class_id[..m]);
        }
        if let Some(dst) = ctx.output_control(5) {
            let m = n.min(dst.len());
            dst[..m].copy_from_slice(&self.out_confidence[..m]);
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_ON_THRESHOLD_DB => {
                self.on_threshold_db = value.clamp(2.0, 24.0);
                true
            }
            PARAM_OFF_THRESHOLD_DB => {
                self.off_threshold_db = value.clamp(0.5, 12.0);
                true
            }
            PARAM_NOISE_FLOOR_DB => {
                self.noise_floor_db = value.clamp(-80.0, -15.0);
                true
            }
            PARAM_REFRACTORY_MS => {
                self.refractory_ms = value.clamp(15.0, 150.0);
                true
            }
            PARAM_MIN_CONFIDENCE => {
                self.min_confidence = value.clamp(0.30, 0.95);
                true
            }
            PARAM_ONE_EURO_MIN_CUTOFF => {
                self.one_euro_min_cutoff = value.clamp(0.2, 10.0);
                true
            }
            PARAM_ONE_EURO_BETA => {
                self.one_euro_beta = value.clamp(0.0, 0.5);
                true
            }
            PARAM_CALIBRATION_MODE => {
                self.calibration_mode = (value.round() as i32).clamp(0, 1) as u8;
                true
            }
            _ => false,
        }
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        match id {
            PARAM_ON_THRESHOLD_DB => Some(self.on_threshold_db),
            PARAM_OFF_THRESHOLD_DB => Some(self.off_threshold_db),
            PARAM_NOISE_FLOOR_DB => Some(self.noise_floor_db),
            PARAM_REFRACTORY_MS => Some(self.refractory_ms),
            PARAM_MIN_CONFIDENCE => Some(self.min_confidence),
            PARAM_ONE_EURO_MIN_CUTOFF => Some(self.one_euro_min_cutoff),
            PARAM_ONE_EURO_BETA => Some(self.one_euro_beta),
            PARAM_CALIBRATION_MODE => Some(f32::from(self.calibration_mode)),
            _ => None,
        }
    }

    fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        let count = self.midi_queue_len.min(out.len());
        for (dst, &(_, ev)) in out[..count].iter_mut().zip(&self.midi_queue[..count]) {
            *dst = (0, ev);
        }
        if count < self.midi_queue_len {
            self.midi_queue.copy_within(count..self.midi_queue_len, 0);
        }
        self.midi_queue_len -= count;
        count
    }

    fn drain_midi_output_timed(&mut self, out: &mut [(usize, usize, EventKind)]) -> usize {
        let count = self.midi_queue_len.min(out.len());
        for (dst, &(offset, ev)) in out[..count].iter_mut().zip(&self.midi_queue[..count]) {
            *dst = (0, offset, ev);
        }
        if count < self.midi_queue_len {
            self.midi_queue.copy_within(count..self.midi_queue_len, 0);
        }
        self.midi_queue_len -= count;
        count
    }

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.current_class_id),
            1 => Some(self.current_confidence),
            2 => Some(self.morph_x),
            3 => Some(self.morph_y),
            4 => Some(self.onset_env_db),
            5 => Some(self.prototypes.total_shots as f32),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.midi_queue_len = 0;
        self.active_note_timers = [0; 4];
        self.hpf_75hz.reset();
        self.hpf_rumble_stage2.reset();
        self.env_fast = 1.0e-6;
        self.env_slow = 1.0e-6;
        self.env_raw = 1.0e-6;
        self.env_rumble_hp = 1.0e-6;
        self.ambient_env = 1.0e-6;
        self.gate_high = false;
        self.dwell_counter = 0;
        self.sample_clock = 0;
        self.last_commit_clock = 0;
        self.last_commit_db = -120.0;
        self.last_committed_class = 0;
        self.onset_env_db = -120.0;
        self.pending_onset = None;
        self.onset_pulse_rem = 0;
        self.sub_bass_bp.reset();
        self.sub_sq_accum = 0.0;
        self.raw_sq_accum = 0.0;
        self.hop_sample_count = 0;
        self.stft_ring.fill(0.0);
        self.stft_ring_pos = 0;
        self.prev_mel.fill(0.0);
        self.features.fill(0.0);
        self.active_model.reset();
        self.euro_x.reset();
        self.euro_y.reset();
        self.morph_x = 0.0;
        self.morph_y = 0.0;
        self.current_class_id = 0.0;
        self.current_confidence = 0.0;
    }

    fn latency_samples(&self) -> usize {
        2 * STFT_HOP // 2 hops = 256 samples = 5.33 ms @ 48 kHz
    }

    fn tail_samples(&self) -> Option<u32> {
        Some(self.note_gate_samples as u32)
    }

    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        match opcode {
            CMD_CALIBRATE_CLASS => {
                let Some(&raw_cls) = args.first() else {
                    return false;
                };
                if !raw_cls.is_finite() {
                    return false;
                }
                let cls = raw_cls.round() as i32;
                if !(1..=4).contains(&cls) {
                    return false;
                }
                self.pending_cal_class = Some(cls as usize);
                true
            }
            CMD_RESET_PROTOTYPES => {
                self.prototypes.reset();
                self.pending_cal_class = None;
                self.calibration_mode = 0;
                true
            }
            CMD_CALIBRATE_NOISE_FLOOR => {
                let ambient_db = 20.0 * (self.ambient_env + 1.0e-6).log10();
                let margin = args
                    .first()
                    .copied()
                    .filter(|v| v.is_finite())
                    .unwrap_or(6.0)
                    .clamp(0.0, 24.0);
                self.noise_floor_db = (ambient_db + margin).clamp(-80.0, -15.0);
                true
            }
            _ => false,
        }
    }

    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if slot != 0 || kind != resource::OPAQUE_STATE {
            return false;
        }
        // Reclaim previously retired models strictly on control thread.
        self.model_slot.reclaim_retired();

        let mut raw = Vec::new();
        if !resource::decode_opaque_bytes(meta, data, &mut raw) {
            return false;
        }
        let Ok(model) = MicroTcnModel::from_mfnn_bytes(&raw) else {
            return false;
        };
        let canonical = model.to_mfnn_bytes();
        self.custom_bytes = Some(canonical);
        self.model_slot.stage(Box::new(model));
        true
    }

    fn export_resource(
        &self,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        if slot != 0 || kind != resource::OPAQUE_STATE {
            return None;
        }
        let owned;
        let bytes: &[u8] = if let Some(ref custom) = self.custom_bytes {
            custom.as_slice()
        } else {
            owned = self.active_model.to_mfnn_bytes();
            owned.as_slice()
        };

        let total_floats = resource::opaque_state_float_len(bytes.len());
        if meta_out.is_empty() && data_out.is_empty() {
            return Some((2, total_floats));
        }

        let meta = resource::encode_opaque_meta(bytes.len());
        let meta_written = meta_out.len().min(2);
        meta_out[..meta_written].copy_from_slice(&meta[..meta_written]);

        let data_written = resource::encode_opaque_bytes_at(bytes, offset as usize, data_out);
        Some((meta_written, data_written))
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

/// Factory for `manifold/neural-classifier`.
pub struct NeuralClassifierFactory(CustomNodeSpec);

#[allow(clippy::too_many_arguments)]
fn cls_param(
    id: u32,
    name: &str,
    label: &str,
    min: f32,
    max: f32,
    default: f32,
    unit: &str,
    discrete: bool,
) -> CustomParamSpec {
    CustomParamSpec {
        id,
        name: name.into(),
        label: label.into(),
        unit: unit.into(),
        min,
        max,
        default,
        discrete,
    }
}

/// Construct the [`NeuralClassifierFactory`] ready for registration in a
/// [`manifold_node::NodeRegistry`].
pub fn neural_classifier_factory() -> NeuralClassifierFactory {
    NeuralClassifierFactory(CustomNodeSpec {
        type_id: CLASSIFIER_TYPE_ID.into(),
        display_name: "Neural Classifier".into(),
        version: "1.0.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![
            CustomPortSpec::midi("midi"),
            CustomPortSpec::control("morphX"),
            CustomPortSpec::control("morphY"),
            CustomPortSpec::control("onsetGate"),
            CustomPortSpec::control("classId"),
            CustomPortSpec::control("confidence"),
        ],
        parameters: vec![
            cls_param(
                PARAM_ON_THRESHOLD_DB,
                "onThresholdDb",
                "On Threshold",
                2.0,
                24.0,
                9.0,
                "dB",
                false,
            ),
            cls_param(
                PARAM_OFF_THRESHOLD_DB,
                "offThresholdDb",
                "Off Threshold",
                0.5,
                12.0,
                3.0,
                "dB",
                false,
            ),
            cls_param(
                PARAM_NOISE_FLOOR_DB,
                "noiseFloorDb",
                "Noise Floor",
                -80.0,
                -15.0,
                -50.0,
                "dB",
                false,
            ),
            cls_param(
                PARAM_REFRACTORY_MS,
                "refractoryMs",
                "Refractory",
                15.0,
                150.0,
                45.0,
                "ms",
                false,
            ),
            cls_param(
                PARAM_MIN_CONFIDENCE,
                "minConfidence",
                "Min Confidence",
                0.30,
                0.95,
                0.60,
                "",
                false,
            ),
            cls_param(
                PARAM_ONE_EURO_MIN_CUTOFF,
                "oneEuroMinCutoff",
                "1€ Min Cutoff",
                0.2,
                10.0,
                1.2,
                "Hz",
                false,
            ),
            cls_param(
                PARAM_ONE_EURO_BETA,
                "oneEuroBeta",
                "1€ Beta",
                0.0,
                0.5,
                0.08,
                "",
                false,
            ),
            cls_param(
                PARAM_CALIBRATION_MODE,
                "calibrationMode",
                "Calibration Mode",
                0.0,
                1.0,
                0.0,
                "",
                true,
            ),
        ],
    })
}

impl CustomNodeFactory for NeuralClassifierFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        if !sample_rate.is_finite() || sample_rate <= 0.0 || max_frames == 0 {
            return Err(GraphError::InvalidPreparation);
        }
        let mut node = NeuralClassifierNode::new(sample_rate, max_frames);
        if let Some(ch) = config.get("midiChannel") {
            node.midi_channel = (ch.round() as i32).clamp(0, 15) as u8;
        }
        for (idx, key) in ["kickNote", "snareNote", "closedHatNote", "openHatNote"]
            .iter()
            .enumerate()
        {
            if let Some(note) = config.get(key) {
                node.midi_notes[idx] = (note.round() as i32).clamp(0, 127) as u8;
            }
        }
        Ok(Box::new(node))
    }
}
