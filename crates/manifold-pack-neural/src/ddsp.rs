//! `manifold/ddsp-voice`: Differentiable Digital Signal Processing (DDSP)
//! harmonic + filtered-noise voice node.
//!
//! Splits neural DDSP parameter prediction from additive synthesis so Manifold's
//! native `partial-shape -> partial-drive -> partial-morph -> sine-bank` graph
//! renders up to 32 calibrated harmonics over `SignalKind::Partials`, while this
//! node simultaneously synthesizes phase-continuous stereo 65-band Hann-windowed
//! FIR filtered white noise using true Overlap-Add (OLA) tail preservation.
//!
//! All three built-in presets (`BowedString`, `BreathyFlute`, `BrassHorn`) use
//! 100% original MIT analytically constructed GRU + head weights. Custom trained
//! `MFNN-DDSP` v1 binaries hot-swap atomically via `receive_resource` + `ModelSlot`
//! with strictly zero audio-thread allocations or deallocations.

use manifold_neural_rt::{
    Activation, DenseLayer, GruLayer, GruModel, LoadError, MfnnKind, MlpModel, ModelMetadata,
    ModelSlot, decode_mfnn_blob, encode_mfnn_blob, exp_sigmoid_f32, flush_subnormal_f32,
    sanitize_input_f32,
};
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, EventKind, GraphError, PARTIALS_BLOCK_FLOATS, SignalKind,
    resource,
};

use crate::fft_mini::{
    Biquad, MpmPitchTracker, RealFft, hann_window_symmetric, raised_cosine_taper,
};

pub const DDSP_TYPE_ID: &str = "manifold/ddsp-voice";
pub const MAX_DDSP_HARMONICS: usize = 32;
pub const DDSP_NOISE_BANDS: usize = 65;
pub const DDSP_PAYLOAD_VERSION: u32 = 1;

const OLA_IR_LEN: usize = 128;
const OLA_CHUNK: usize = 128;
const OLA_FFT_LEN: usize = 256;

// Parameter IDs.
pub const PARAM_INPUT_MODE: u32 = 0;
pub const PARAM_PITCH_SHIFT: u32 = 1;
pub const PARAM_HARMONIC_GAIN: u32 = 2;
pub const PARAM_NOISE_GAIN: u32 = 3;
pub const PARAM_TIMBRE_BIAS: u32 = 4;
pub const PARAM_CLARITY_GATE: u32 = 5;
pub const PARAM_PRESET: u32 = 6;

// ============================================================================
// MFNN-DDSP v1 Model & Binary Codec
// ============================================================================

/// Prepared real-time DDSP neural control predictor (`Input MLP -> GRU -> Output MLP/Heads`).
///
/// All scratch vectors are pre-allocated at construction time so [`Self::step_hop`]
/// and [`Self::reset`] perform strictly zero heap allocations.
#[derive(Debug, Clone)]
pub struct DdspModel {
    pub in_dim: usize,
    pub n_harmonics: usize,
    pub n_noise_bands: usize,
    pub noise_bias: f32,
    pub hop_ms: f32,
    pub source_sample_rate: f32,
    pub metadata: ModelMetadata,
    in_mlp: Option<MlpModel>,
    gru: GruModel,
    out_mlp: Option<MlpModel>,
    in_scratch: Vec<f32>,
    gru_in_scratch: Vec<f32>,
    gru_out_scratch: Vec<f32>,
    head_out_scratch: Vec<f32>,
}

impl DdspModel {
    /// Construct a validated `DdspModel` from prepared `manifold-neural-rt` blocks.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        in_dim: usize,
        n_harmonics: usize,
        n_noise_bands: usize,
        noise_bias: f32,
        hop_ms: f32,
        source_sample_rate: f32,
        in_mlp: Option<MlpModel>,
        gru: GruModel,
        out_mlp: Option<MlpModel>,
        metadata: ModelMetadata,
    ) -> Result<Self, LoadError> {
        if !(2..=32).contains(&in_dim) {
            return Err(LoadError::InvalidConfig(
                "DDSP in_dim must be in 2..=32".into(),
            ));
        }
        if !(1..=MAX_DDSP_HARMONICS).contains(&n_harmonics) {
            return Err(LoadError::InvalidConfig(
                "DDSP n_harmonics must be in 1..=32".into(),
            ));
        }
        if !(1..=DDSP_NOISE_BANDS).contains(&n_noise_bands) {
            return Err(LoadError::InvalidConfig(
                "DDSP n_noise_bands must be in 1..=65".into(),
            ));
        }
        if !noise_bias.is_finite()
            || !hop_ms.is_finite()
            || !(1.0..=100.0).contains(&hop_ms)
            || !source_sample_rate.is_finite()
            || !(8_000.0..=192_000.0).contains(&source_sample_rate)
        {
            return Err(LoadError::InvalidConfig(
                "DDSP scalar config values out of range".into(),
            ));
        }

        let gru_in_dim = match &in_mlp {
            Some(mlp) => {
                if mlp.in_dim() != in_dim {
                    return Err(LoadError::InvalidConfig(
                        "DDSP in_mlp.in_dim mismatch".into(),
                    ));
                }
                mlp.out_dim()
            }
            None => in_dim,
        };
        if gru.in_dim() != gru_in_dim {
            return Err(LoadError::InvalidConfig(
                "DDSP gru.in_dim does not match input projection".into(),
            ));
        }

        let expected_head_dim = 1 + n_harmonics + n_noise_bands;
        match &out_mlp {
            Some(mlp) => {
                if mlp.in_dim() != gru.out_dim() || mlp.out_dim() != expected_head_dim {
                    return Err(LoadError::InvalidConfig(
                        "DDSP out_mlp dimensions do not match GRU / head outputs".into(),
                    ));
                }
            }
            None => {
                if gru.out_dim() != expected_head_dim {
                    return Err(LoadError::InvalidConfig(
                        "DDSP gru.out_dim does not match 1 + n_harmonics + n_noise_bands".into(),
                    ));
                }
            }
        }

        let gru_out_dim = gru.out_dim();
        Ok(Self {
            in_dim,
            n_harmonics,
            n_noise_bands,
            noise_bias,
            hop_ms,
            source_sample_rate,
            metadata,
            in_mlp,
            gru,
            out_mlp,
            in_scratch: vec![0.0; in_dim],
            gru_in_scratch: vec![0.0; gru_in_dim],
            gru_out_scratch: vec![0.0; gru_out_dim],
            head_out_scratch: vec![0.0; expected_head_dim],
        })
    }

    pub fn reset(&mut self) {
        if let Some(mlp) = &mut self.in_mlp {
            mlp.reset();
        }
        self.gru.reset();
        if let Some(mlp) = &mut self.out_mlp {
            mlp.reset();
        }
        self.in_scratch.fill(0.0);
        self.gru_in_scratch.fill(0.0);
        self.gru_out_scratch.fill(0.0);
        self.head_out_scratch.fill(0.0);
    }

    /// Run one causal hop predicting `(total_amp, harm_amps[0..32], noise_mags[0..65])`.
    /// Strictly zero heap allocations.
    pub fn step_hop(
        &mut self,
        f0_norm: f32,
        ld_norm: f32,
        timbre_bias: f32,
        out_harm_amps: &mut [f32; MAX_DDSP_HARMONICS],
        out_noise_mags: &mut [f32; DDSP_NOISE_BANDS],
    ) -> f32 {
        self.in_scratch.fill(0.0);
        self.in_scratch[0] = sanitize_input_f32(f0_norm);
        self.in_scratch[1] = sanitize_input_f32(ld_norm);
        if self.in_dim >= 3 {
            self.in_scratch[2] = sanitize_input_f32(timbre_bias);
        }

        if let Some(mlp) = &mut self.in_mlp {
            mlp.process_frame(&self.in_scratch, &mut self.gru_in_scratch);
        } else {
            self.gru_in_scratch.copy_from_slice(&self.in_scratch);
        }

        self.gru
            .process_block(&self.gru_in_scratch, &[], &mut self.gru_out_scratch);

        if let Some(mlp) = &mut self.out_mlp {
            mlp.process_frame(&self.gru_out_scratch, &mut self.head_out_scratch);
        } else {
            self.head_out_scratch.copy_from_slice(&self.gru_out_scratch);
        }

        // Exact DDSP output activation: exp_sigmoid(x) = 2 * sigmoid(x)^ln(10) + 1e-7.
        let total_amp = exp_sigmoid_f32(self.head_out_scratch[0]);

        // Harmonic distribution normalized to sum = 1, then scaled by total_amp.
        let mut harm_sum = 0.0_f32;
        out_harm_amps.fill(0.0);
        for (k, dst) in out_harm_amps.iter_mut().enumerate().take(self.n_harmonics) {
            let v = exp_sigmoid_f32(self.head_out_scratch[1 + k]);
            *dst = v;
            harm_sum += v;
        }
        let inv_sum = if harm_sum > 1.0e-12 {
            total_amp / harm_sum
        } else {
            0.0
        };
        for dst in out_harm_amps.iter_mut().take(self.n_harmonics) {
            *dst = flush_subnormal_f32(*dst * inv_sum);
        }

        // Filtered noise band magnitudes with explicit `noise_bias` (default -5.0).
        let noise_off = 1 + self.n_harmonics;
        out_noise_mags.fill(0.0);
        for (b, dst) in out_noise_mags
            .iter_mut()
            .enumerate()
            .take(self.n_noise_bands)
        {
            let logit = self.head_out_scratch[noise_off + b] + self.noise_bias;
            *dst = flush_subnormal_f32(exp_sigmoid_f32(logit));
        }

        total_amp
    }

    /// Encode this `DdspModel` into an `MFNN` v1 binary blob (`MfnnKind::Ddsp`).
    pub fn to_mfnn_bytes(&self) -> Vec<u8> {
        let mut w = PayloadWriter::new();
        w.write_u32(DDSP_PAYLOAD_VERSION);
        w.write_u32(self.in_dim as u32);
        w.write_u32(self.n_harmonics as u32);
        w.write_u32(self.n_noise_bands as u32);
        w.write_f32(self.noise_bias);
        w.write_f32(self.hop_ms);
        w.write_f32(self.source_sample_rate);

        write_opt_mlp(&mut w, self.in_mlp.as_ref());

        let gru_layers = self.gru.layers();
        w.write_u32(gru_layers.len() as u32);
        for layer in gru_layers {
            w.write_u32(layer.in_dim() as u32);
            w.write_u32(layer.hidden_size() as u32);
            w.write_f32_slice(&layer.w_ih().to_row_major());
            w.write_f32_slice(&layer.w_hh().to_row_major());
            w.write_f32_slice(layer.b_ih());
            w.write_f32_slice(layer.b_hh());
            w.write_f32_slice(layer.h_init());
        }
        w.write_u32(self.gru.out_dim() as u32);
        w.write_f32_slice(&self.gru.head_weight().to_row_major());
        w.write_f32_slice(self.gru.head_bias());

        write_opt_mlp(&mut w, self.out_mlp.as_ref());

        encode_mfnn_blob(MfnnKind::Ddsp, &self.metadata, &w.buf)
    }

    /// Decode an `MFNN` v1 binary blob (`MfnnKind::Ddsp`) into a prepared `DdspModel`.
    pub fn from_mfnn_bytes(bytes: &[u8]) -> Result<Self, LoadError> {
        let blob = decode_mfnn_blob(bytes)?;
        if blob.kind != MfnnKind::Ddsp {
            return Err(LoadError::InvalidBinary(format!(
                "expected MFNN Ddsp blob, found {:?}",
                blob.kind
            )));
        }

        let mut r = PayloadReader::new(blob.payload);
        let version = r.read_u32()?;
        if version != DDSP_PAYLOAD_VERSION {
            return Err(LoadError::UnsupportedVersion(format!(
                "unsupported MFNN-DDSP payload version {version}"
            )));
        }

        let in_dim = r.read_u32()? as usize;
        let n_harmonics = r.read_u32()? as usize;
        let n_noise_bands = r.read_u32()? as usize;
        let noise_bias = r.read_f32()?;
        let hop_ms = r.read_f32()?;
        let source_sample_rate = r.read_f32()?;

        let in_mlp = read_opt_mlp(&mut r)?;

        let n_gru = r.read_u32()? as usize;
        if !(1..=4).contains(&n_gru) {
            return Err(LoadError::InvalidBinary(
                "MFNN-DDSP requires 1..=4 GRU layers".into(),
            ));
        }
        let mut gru_layers = Vec::with_capacity(n_gru);
        for _ in 0..n_gru {
            let l_in = r.read_u32()? as usize;
            let hidden = r.read_u32()? as usize;
            if l_in == 0 || hidden == 0 || l_in > 512 || hidden > 512 {
                return Err(LoadError::InvalidBinary(
                    "MFNN-DDSP GRU dimensions out of bounds".into(),
                ));
            }
            let w_ih = r.read_f32_vec()?;
            let w_hh = r.read_f32_vec()?;
            let b_ih = r.read_f32_vec()?;
            let b_hh = r.read_f32_vec()?;
            let h_init = r.read_f32_vec()?;
            gru_layers.push(
                GruLayer::new(l_in, hidden, &w_ih, &w_hh, b_ih, b_hh, h_init)
                    .map_err(|e| LoadError::InvalidBinary(e.into()))?,
            );
        }
        let gru_head_out = r.read_u32()? as usize;
        let gru_head_w = r.read_f32_vec()?;
        let gru_head_b = r.read_f32_vec()?;
        if gru_head_b.len() != gru_head_out {
            return Err(LoadError::InvalidBinary(
                "MFNN-DDSP GRU head bias length mismatch".into(),
            ));
        }
        let gru = GruModel::new(
            gru_layers,
            &gru_head_w,
            gru_head_b,
            false,
            blob.metadata.clone(),
        )
        .map_err(|e| LoadError::InvalidBinary(e.into()))?;

        let out_mlp = read_opt_mlp(&mut r)?;

        if !r.is_eof() {
            return Err(LoadError::InvalidBinary(
                "trailing bytes in MFNN-DDSP payload".into(),
            ));
        }

        Self::new(
            in_dim,
            n_harmonics,
            n_noise_bands,
            noise_bias,
            hop_ms,
            source_sample_rate,
            in_mlp,
            gru,
            out_mlp,
            blob.metadata,
        )
    }

    /// Build one of the 8 100%-original MIT analytically constructed starter DDSP presets:
    /// `0 = BowedString`, `1 = BreathyFlute`, `2 = BrassHorn`, `3 = VelvetCello`,
    /// `4 = VocalChoir`, `5 = GlassMarimba`, `6 = ReedClarinet`, `7 = MetallicBell`.
    pub const BUILTIN_COUNT: usize = 8;

    pub fn builtin_preset(preset_idx: usize) -> Self {
        let idx = preset_idx.min(Self::BUILTIN_COUNT - 1);
        let (
            name,
            harm_slope,
            odd_bias,
            formant_k,
            formant_w,
            formant_g,
            noise_center,
            noise_bw,
            noise_level,
            dyn_bright,
        ) = match idx {
            0 => (
                "BowedString (MIT Starter)",
                1.15_f32, // rich 1/k^1.15 saw-like harmonic decay
                0.0_f32,
                4.0_f32, // cello/violin body resonance around H4
                2.5_f32,
                0.85_f32,
                26.0_f32, // ~3.2 kHz rosin friction peak (at 16 kHz / 64 bins = 125 Hz/bin)
                14.0_f32,
                3.2_f32, // logit offset on top of noise_bias=-5.0 -> ~ -1.8
                2.1_f32, // bow pressure brightness response
            ),
            1 => (
                "BreathyFlute (MIT Starter)",
                2.35_f32, // steep flute rolloff above H3-H4
                0.55_f32, // mild odd-harmonic air-column character
                2.0_f32,
                1.4_f32,
                0.45_f32,
                32.0_f32, // ~4.0 kHz breath chiff band
                18.0_f32,
                4.3_f32, // stronger breath turbulence than bowed string
                1.1_f32,
            ),
            2 => (
                "BrassHorn (MIT Starter)",
                0.95_f32, // strong upper harmonics when blown loud
                -0.15_f32,
                6.5_f32, // brass bell formant around H6-H7
                3.5_f32,
                1.15_f32,
                12.0_f32, // ~1.5 kHz lip/bore air burst
                9.0_f32,
                2.6_f32,
                3.4_f32, // strong brass dynamic brightness bloom
            ),
            3 => (
                "VelvetCello (MIT Starter)",
                1.45_f32, // warm dark low-register bowed cello rolloff
                -0.10_f32,
                2.6_f32, // low wood chest formant
                1.8_f32,
                1.05_f32,
                18.0_f32, // warm low rosin body
                10.0_f32,
                2.9_f32,
                1.7_f32,
            ),
            4 => (
                "VocalChoir (MIT Starter)",
                1.65_f32, // smooth vocal harmonic envelope
                0.05_f32,
                3.4_f32, // resonant vocal vowel peak
                1.5_f32,
                1.35_f32,
                36.0_f32, // silky breath air halo
                16.0_f32,
                3.5_f32,
                1.4_f32,
            ),
            5 => (
                "GlassMarimba (MIT Starter)",
                2.85_f32, // steep woody/glass fundamental clarity
                0.25_f32,
                1.8_f32,
                1.1_f32,
                0.65_f32,
                42.0_f32, // crisp mallet transient air
                12.0_f32,
                2.1_f32,
                0.8_f32,
            ),
            6 => (
                "ReedClarinet (MIT Starter)",
                1.35_f32, // cylindrical bore harmonic body
                1.45_f32, // pronounced odd-harmonic clarinet character
                5.0_f32,
                2.2_f32,
                0.90_f32,
                22.0_f32, // woody reed throat turbulence
                11.0_f32,
                2.7_f32,
                1.9_f32,
            ),
            _ => (
                "MetallicBell (MIT Starter)",
                0.72_f32, // bright upper-partial crystalline sustain
                -0.25_f32,
                9.5_f32, // shimmering upper bell cluster
                4.5_f32,
                1.25_f32,
                48.0_f32, // high metallic friction shimmer
                14.0_f32,
                3.0_f32,
                2.5_f32,
            ),
        };

        const IN_DIM: usize = 3;
        const H: usize = 16;
        const OUT_DIM: usize = 1 + MAX_DDSP_HARMONICS + DDSP_NOISE_BANDS; // 98

        // 1. Input MLP: 3 -> 16 (Tanh) encoding multi-scale loudness, pitch, timbre, and nonlinearities.
        let mut in_w = vec![0.0_f32; H * IN_DIM];
        let mut in_b = vec![0.0_f32; H];
        // Hidden unit layout:
        // 0..4: loudness scales & soft-knee saturation curves
        // 4..8: pitch register encoding (low/mid/high)
        // 8..12: timbre bias & loudness*timbre cross-terms
        // 12..16: attack/breath & brass nonlinear bloom detectors
        let in_rows: [[f32; 4]; H] = [
            // [w_f0, w_ld, w_timbre, bias]
            [0.0, 1.0, 0.0, 0.0],   // 0: linear loudness
            [0.0, 1.8, 0.0, -0.7],  // 1: high-loudness bloom
            [0.0, 1.6, 0.0, 0.6],   // 2: low-loudness presence
            [0.0, -1.2, 0.0, 0.3],  // 3: soft-dynamic darkness
            [0.9, 0.0, 0.0, 0.0],   // 4: pitch register
            [-0.9, 0.0, 0.0, 0.4],  // 5: low pitch warmth
            [1.2, 0.0, 0.0, -0.5],  // 6: high pitch rolloff
            [0.5, 0.5, 0.0, 0.0],   // 7: pitch + loudness synergy
            [0.0, 0.0, 1.1, 0.0],   // 8: timbre bias
            [0.0, 0.7, 0.8, -0.2],  // 9: bright dynamic push
            [0.0, 0.7, -0.8, -0.2], // 10: dark dynamic push
            [0.4, 0.0, 0.7, 0.0],   // 11: pitch-timbre coupling
            [0.0, 2.0, 0.3, -1.0],  // 12: strong fortissimo trigger
            [-0.4, 1.2, 0.4, -0.1], // 13: breath/bow excitation
            [0.3, 1.0, -0.4, 0.2],  // 14: warm body mode
            [0.0, 0.8, 0.5, 0.4],   // 15: sustained air/rosin floor
        ];
        for (r, row) in in_rows.iter().enumerate() {
            in_w[r * IN_DIM] = row[0];
            in_w[r * IN_DIM + 1] = row[1];
            in_w[r * IN_DIM + 2] = row[2];
            in_b[r] = row[3];
        }
        let in_dense = DenseLayer::new(IN_DIM, H, &in_w, Some(in_b), Activation::Tanh)
            .expect("valid starter DDSP input dense");
        let in_mlp = MlpModel::new(vec![in_dense], false, 1, ModelMetadata::default())
            .expect("valid starter DDSP input MLP");

        // 2. Causal GRU (16 -> 16) in canonical (z, r, n) order:
        //    Acts as a learned multi-timescale temporal envelope / resonator!
        let mut w_ih = vec![0.0_f32; 3 * H * H];
        let mut w_hh = vec![0.0_f32; 3 * H * H];
        let mut b_ih = vec![0.0_f32; 3 * H];
        let b_hh = vec![0.0_f32; 3 * H];
        let h_init = vec![0.0_f32; H];

        for j in 0..H {
            // z gate (rows 0..H): controls temporal smoothing inertia (0.25 fast .. 0.72 slow)
            let z_bias = match j {
                0..=3 => -0.9,  // fast amplitude response (~15 ms)
                4..=7 => -0.4,  // pitch-register tracking
                8..=11 => -0.3, // timbre tracking
                _ => 0.35,      // slower body / breath resonance inertia
            };
            b_ih[j] = z_bias;

            // r gate (rows H..2H): moderate reset coupling
            b_ih[H + j] = 0.0;

            // n candidate (rows 2H..3H): diagonal projection from input MLP + mild cross-coupling
            let n_row = (2 * H + j) * H;
            w_ih[n_row + j] = 1.25;
            w_hh[n_row + ((j + 1) % H)] = 0.08;
            w_hh[n_row + ((j + H - 1) % H)] = -0.05;
        }
        let gru_layer = GruLayer::new(H, H, &w_ih, &w_hh, b_ih, b_hh, h_init)
            .expect("valid starter DDSP GRU layer");

        // 3. Linear head (16 -> 98): [total_amp, harm[0..32], noise[0..65]].
        let mut head_w = vec![0.0_f32; OUT_DIM * H];
        let mut head_b = vec![0.0_f32; OUT_DIM];

        // Row 0: total amplitude logit driven strongly by loudness units 0, 1, 2.
        head_w[0] = 2.1;
        head_w[1] = 0.75;
        head_w[2] = 0.55;
        head_b[0] = 0.15;

        // Rows 1..=32: harmonic distribution logits with formant + dynamic brightness + timbre tilt.
        for k in 0..MAX_DDSP_HARMONICS {
            let row = (1 + k) * H;
            let harm_num = (k + 1) as f32;
            let log_h = harm_num.ln();

            let base_rolloff = -harm_slope * log_h;
            let odd_term = if k % 2 == 0 {
                odd_bias
            } else {
                -odd_bias * 0.5
            };
            let dist = (harm_num - formant_k) / formant_w;
            let formant = formant_g * (-0.5 * dist * dist).exp();

            head_b[1 + k] = 1.4 + base_rolloff + odd_term + formant;

            // Dynamic brightness: higher loudness pushes upper harmonics up.
            let upper_weight = (log_h / 3.465_736).clamp(0.0, 1.0); // ln(32) = 3.4657
            head_w[row + 1] = dyn_bright * upper_weight;
            head_w[row + 12] = 0.5 * dyn_bright * upper_weight;
            // High pitch gently darkens extreme harmonics (natural acoustic damping).
            head_w[row + 6] = -0.8 * upper_weight;
            // Timbre bias tilts spectrum smoothly.
            head_w[row + 8] = 1.6 * (upper_weight - 0.35);
            head_w[row + 9] = 0.6 * upper_weight;
            head_w[row + 14] = 0.45 * formant;
        }

        // Rows 33..98: 65-band noise magnitude logits (with explicit noise_bias = -5.0 applied later).
        for b in 0..DDSP_NOISE_BANDS {
            let row = (1 + MAX_DDSP_HARMONICS + b) * H;
            let bf = b as f32;
            let band_dist = (bf - noise_center) / noise_bw;
            let env_shape = (-0.5 * band_dist * band_dist).exp();
            // Gentle sub-low rolloff so DC / 0 Hz bin stays quiet.
            let dc_taper = if b == 0 {
                0.05
            } else if b == 1 {
                0.35
            } else {
                1.0
            };
            head_b[1 + MAX_DDSP_HARMONICS + b] = -1.2 + noise_level * env_shape * dc_taper;
            head_w[row] = 1.35 * env_shape * dc_taper;
            head_w[row + 13] = 0.95 * env_shape * dc_taper;
            head_w[row + 15] = 0.45 * env_shape * dc_taper;
            // Timbre bias tilts noise spectrum brighter/darker.
            let norm_b = (bf / 64.0) - 0.5;
            head_w[row + 8] = 1.4 * norm_b;
        }

        let metadata = ModelMetadata {
            name: Some(name.into()),
            gear_type: Some("DDSP Voice".into()),
            architecture: "MFNN-DDSP v1".into(),
            sample_rate: Some(16_000.0),
            ..ModelMetadata::default()
        };

        let gru = GruModel::new(vec![gru_layer], &head_w, head_b, false, metadata.clone())
            .expect("valid starter DDSP GRU model");

        Self::new(
            IN_DIM,
            MAX_DDSP_HARMONICS,
            DDSP_NOISE_BANDS,
            -5.0,
            10.0,
            16_000.0,
            Some(in_mlp),
            gru,
            None,
            metadata,
        )
        .expect("valid starter DDSP model")
    }
}

// ============================================================================
// Binary Serialization Helpers for MFNN-DDSP
// ============================================================================

struct PayloadWriter {
    buf: Vec<u8>,
}

impl PayloadWriter {
    fn new() -> Self {
        Self { buf: Vec::new() }
    }
    fn write_u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    fn write_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn write_f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn write_f32_slice(&mut self, data: &[f32]) {
        self.write_u32(data.len() as u32);
        self.buf.reserve(data.len() * 4);
        for &v in data {
            self.write_f32(v);
        }
    }
}

struct PayloadReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> PayloadReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }
    fn is_eof(&self) -> bool {
        self.pos == self.bytes.len()
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], LoadError> {
        let end = self.pos.checked_add(n).ok_or(LoadError::UnexpectedEof)?;
        if end > self.bytes.len() {
            return Err(LoadError::UnexpectedEof);
        }
        let s = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn read_u8(&mut self) -> Result<u8, LoadError> {
        Ok(self.take(1)?[0])
    }
    fn read_u32(&mut self) -> Result<u32, LoadError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn read_f32(&mut self) -> Result<f32, LoadError> {
        let b = self.take(4)?;
        let f = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        if !f.is_finite() {
            return Err(LoadError::InvalidBinary(
                "non-finite f32 in MFNN-DDSP".into(),
            ));
        }
        Ok(f)
    }
    fn read_f32_vec(&mut self) -> Result<Vec<f32>, LoadError> {
        let len = self.read_u32()? as usize;
        let byte_len = len.checked_mul(4).ok_or(LoadError::UnexpectedEof)?;
        let raw = self.take(byte_len)?;
        let mut out = Vec::with_capacity(len);
        let (chunks, _) = raw.as_chunks::<4>();
        for &chunk in chunks {
            let f = f32::from_le_bytes(chunk);
            if !f.is_finite() {
                return Err(LoadError::InvalidBinary(
                    "non-finite f32 in MFNN-DDSP tensor".into(),
                ));
            }
            out.push(f);
        }
        Ok(out)
    }
}

fn write_activation(w: &mut PayloadWriter, act: &Activation) {
    match act {
        Activation::Identity => w.write_u8(0),
        Activation::Tanh => w.write_u8(1),
        Activation::FastTanh => w.write_u8(2),
        Activation::HardTanh => w.write_u8(3),
        Activation::ReLU => w.write_u8(4),
        Activation::LeakyReLU(s) => {
            w.write_u8(5);
            w.write_f32(*s);
        }
        Activation::Sigmoid => w.write_u8(7),
        Activation::SiLU => w.write_u8(8),
        Activation::HardSwish => w.write_u8(9),
        Activation::Softsign => w.write_u8(11),
        _ => w.write_u8(1),
    }
}

fn read_activation(r: &mut PayloadReader<'_>) -> Result<Activation, LoadError> {
    match r.read_u8()? {
        0 => Ok(Activation::Identity),
        1 => Ok(Activation::Tanh),
        2 => Ok(Activation::FastTanh),
        3 => Ok(Activation::HardTanh),
        4 => Ok(Activation::ReLU),
        5 => Ok(Activation::LeakyReLU(r.read_f32()?)),
        7 => Ok(Activation::Sigmoid),
        8 => Ok(Activation::SiLU),
        9 => Ok(Activation::HardSwish),
        11 => Ok(Activation::Softsign),
        t => Err(LoadError::InvalidBinary(format!(
            "unsupported MFNN-DDSP activation tag {t}"
        ))),
    }
}

fn write_opt_mlp(w: &mut PayloadWriter, mlp: Option<&MlpModel>) {
    match mlp {
        Some(m) => {
            w.write_u32(m.layers().len() as u32);
            for layer in m.layers() {
                w.write_u32(layer.in_dim() as u32);
                w.write_u32(layer.out_dim() as u32);
                write_activation(w, &layer.activation);
                w.write_f32_slice(&layer.weight.to_row_major());
                match &layer.bias {
                    Some(b) => {
                        w.write_u8(1);
                        w.write_f32_slice(b);
                    }
                    None => w.write_u8(0),
                }
            }
        }
        None => w.write_u32(0),
    }
}

fn read_opt_mlp(r: &mut PayloadReader<'_>) -> Result<Option<MlpModel>, LoadError> {
    let n = r.read_u32()? as usize;
    if n == 0 {
        return Ok(None);
    }
    if n > 8 {
        return Err(LoadError::InvalidBinary(
            "MFNN-DDSP MLP exceeds 8 layers".into(),
        ));
    }
    let mut layers = Vec::with_capacity(n);
    for _ in 0..n {
        let in_d = r.read_u32()? as usize;
        let out_d = r.read_u32()? as usize;
        if in_d == 0 || out_d == 0 || in_d > 1024 || out_d > 1024 {
            return Err(LoadError::InvalidBinary(
                "MFNN-DDSP DenseLayer dimensions out of bounds".into(),
            ));
        }
        let act = read_activation(r)?;
        let weights = r.read_f32_vec()?;
        let has_bias = r.read_u8()?;
        let bias = match has_bias {
            0 => None,
            1 => Some(r.read_f32_vec()?),
            v => {
                return Err(LoadError::InvalidBinary(format!(
                    "invalid bool byte {v} in MFNN-DDSP"
                )));
            }
        };
        layers.push(
            DenseLayer::new(in_d, out_d, &weights, bias, act)
                .map_err(|e| LoadError::InvalidBinary(e.into()))?,
        );
    }
    let mlp = MlpModel::new(layers, false, 1, ModelMetadata::default())
        .map_err(|e| LoadError::InvalidBinary(e.into()))?;
    Ok(Some(mlp))
}

// ============================================================================
// Causal 65-Band Frequency-Sampled Hann-Windowed FIR Stereo OLA Noise Synth
// ============================================================================

/// Deterministic xorshift64* PRNG for decorrelated stereo white noise in `[-1, 1]`.
#[derive(Debug, Clone, Copy)]
struct FastRng {
    state: u64,
}

impl FastRng {
    const fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }

    #[inline]
    fn next_f32(&mut self) -> f32 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        let bits = x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40; // 24-bit unsigned
        (bits as f32) * (1.0 / 8_388_608.0) - 1.0
    }
}

/// True Overlap-Add (OLA) causal 65-band linear-phase Hann-windowed FIR filtered
/// stereo white noise synthesizer.
///
/// Decouples internal convolution framing (`F = 128`, `L = 128`, `N_fft = 256`) from
/// arbitrary host audio block sizes so block-boundary tails are preserved losslessly
/// with zero IRCAM-style block-boundary clicks. Properly rescales source-SR (16 kHz)
/// frequency bins to host sample rate.
#[derive(Debug, Clone)]
struct OlaNoiseSynth {
    host_sr: f32,
    ir_fft: RealFft,
    conv_fft: RealFft,
    hann_ir: Vec<f32>,
    rng_l: FastRng,
    rng_r: FastRng,
    // Pre-allocated scratch buffers (0 audio-thread allocations).
    host_mags: [f32; DDSP_NOISE_BANDS],
    zero_half_im: [f32; DDSP_NOISE_BANDS],
    ir_time: Vec<f32>,
    ir_im: Vec<f32>,
    h_re: Vec<f32>,
    h_im: Vec<f32>,
    z_re: Vec<f32>,
    z_im: Vec<f32>,
    // Overlap-add tails & output FIFO (length OLA_CHUNK = 128).
    tail_l: [f32; OLA_CHUNK],
    tail_r: [f32; OLA_CHUNK],
    fifo_l: [f32; OLA_CHUNK],
    fifo_r: [f32; OLA_CHUNK],
    fifo_read: usize,
    fifo_avail: usize,
}

impl OlaNoiseSynth {
    fn new(host_sample_rate: f32) -> Self {
        Self {
            host_sr: host_sample_rate.max(8_000.0),
            ir_fft: RealFft::new(OLA_IR_LEN),
            conv_fft: RealFft::new(OLA_FFT_LEN),
            hann_ir: hann_window_symmetric(OLA_IR_LEN),
            rng_l: FastRng::new(0xD15E_A5E1_0000_0001),
            rng_r: FastRng::new(0xC0FF_EE42_0000_0002),
            host_mags: [0.0; DDSP_NOISE_BANDS],
            zero_half_im: [0.0; DDSP_NOISE_BANDS],
            ir_time: vec![0.0; OLA_IR_LEN],
            ir_im: vec![0.0; OLA_IR_LEN],
            h_re: vec![0.0; OLA_FFT_LEN],
            h_im: vec![0.0; OLA_FFT_LEN],
            z_re: vec![0.0; OLA_FFT_LEN],
            z_im: vec![0.0; OLA_FFT_LEN],
            tail_l: [0.0; OLA_CHUNK],
            tail_r: [0.0; OLA_CHUNK],
            fifo_l: [0.0; OLA_CHUNK],
            fifo_r: [0.0; OLA_CHUNK],
            fifo_read: 0,
            fifo_avail: 0,
        }
    }

    fn reset(&mut self) {
        self.rng_l = FastRng::new(0xD15E_A5E1_0000_0001);
        self.rng_r = FastRng::new(0xC0FF_EE42_0000_0002);
        self.host_mags.fill(0.0);
        self.tail_l.fill(0.0);
        self.tail_r.fill(0.0);
        self.fifo_l.fill(0.0);
        self.fifo_r.fill(0.0);
        self.fifo_read = 0;
        self.fifo_avail = 0;
    }

    /// Synthesize one 128-sample OLA stereo noise chunk from 65 source-SR magnitudes.
    fn produce_chunk(
        &mut self,
        src_mags: &[f32; DDSP_NOISE_BANDS],
        src_bins: usize,
        source_sr: f32,
        scale: f32,
        timbre_bias: f32,
    ) {
        let valid_bins = src_bins.clamp(2, DDSP_NOISE_BANDS);
        let max_src_idx = (valid_bins - 1) as f32;
        let src_nyq = (source_sr.max(8_000.0)) * 0.5;
        let host_nyq = self.host_sr * 0.5;

        // 1. Rescale source-SR (e.g. 16 kHz) 65-band spectrum onto host-SR 65-band grid.
        let mut max_mag = 0.0_f32;
        for (k, dst) in self.host_mags.iter_mut().enumerate() {
            let f_hz = (k as f32 / (DDSP_NOISE_BANDS - 1) as f32) * host_nyq;
            let src_pos = (f_hz / src_nyq) * max_src_idx;
            let base_mag = if src_pos <= max_src_idx {
                let lo = (src_pos.floor() as usize).min(valid_bins - 1);
                let hi = (lo + 1).min(valid_bins - 1);
                let frac = src_pos - (lo as f32);
                src_mags[lo] + frac * (src_mags[hi] - src_mags[lo])
            } else {
                // Smooth ultrasonic rolloff above source Nyquist (no brickwall step).
                let excess = (src_pos - max_src_idx) / 16.0;
                src_mags[valid_bins - 1] * (-1.5 * excess).exp()
            };
            // Apply subtle spectral tilt from timbreBias.
            let norm_f = (k as f32 / 64.0) - 0.5;
            let tilt = 1.0 + (timbre_bias * 0.5 * norm_f).clamp(-0.6, 0.8);
            let m = (base_mag * scale * tilt).clamp(0.0, 4.0);
            *dst = m;
            if m > max_mag {
                max_mag = m;
            }
        }

        // Fast path: if filter magnitudes are zero, still drain any existing overlap tail cleanly!
        if max_mag <= 1.0e-7 {
            self.fifo_l.copy_from_slice(&self.tail_l);
            self.fifo_r.copy_from_slice(&self.tail_r);
            self.tail_l.fill(0.0);
            self.tail_r.fill(0.0);
            self.fifo_read = 0;
            self.fifo_avail = OLA_CHUNK;
            return;
        }

        // 2. Inverse 128-pt real FFT -> zero-phase IR -> circular shift by 64 -> Hann window.
        self.ir_fft.inverse_half_spectrum(
            &self.host_mags,
            &self.zero_half_im,
            &mut self.ir_time,
            &mut self.ir_im,
        );

        let half_ir = OLA_IR_LEN / 2;
        self.h_re[..OLA_FFT_LEN].fill(0.0);
        self.h_im[..OLA_FFT_LEN].fill(0.0);
        for n in 0..OLA_IR_LEN {
            let shifted = self.ir_time[(n + half_ir) & (OLA_IR_LEN - 1)];
            self.h_re[n] = shifted * self.hann_ir[n];
        }
        // Forward 256-pt FFT of real causal FIR `h`.
        self.conv_fft
            .fft_complex(&mut self.h_re, &mut self.h_im, false);

        // 3. Stereo white noise packed into a single complex vector `z = x_l + j * x_r`
        //    (zero-padded to 256). Since `h` is real, `IFFT(FFT(z) * FFT(h))` equals
        //    `(x_l * h) + j * (x_r * h)` exactly in one complex FFT pair!
        for n in 0..OLA_CHUNK {
            self.z_re[n] = self.rng_l.next_f32();
            self.z_im[n] = self.rng_r.next_f32();
        }
        self.z_re[OLA_CHUNK..OLA_FFT_LEN].fill(0.0);
        self.z_im[OLA_CHUNK..OLA_FFT_LEN].fill(0.0);

        self.conv_fft
            .fft_complex(&mut self.z_re, &mut self.z_im, false);

        for k in 0..OLA_FFT_LEN {
            let zr = self.z_re[k];
            let zi = self.z_im[k];
            let hr = self.h_re[k];
            let hi = self.h_im[k];
            self.z_re[k] = zr * hr - zi * hi;
            self.z_im[k] = zr * hi + zi * hr;
        }

        self.conv_fft
            .fft_complex(&mut self.z_re, &mut self.z_im, true);

        // 4. Overlap-Add: add previous tail to head, save new tail for next chunk!
        for n in 0..OLA_CHUNK {
            self.fifo_l[n] = flush_subnormal_f32(self.tail_l[n] + self.z_re[n]);
            self.fifo_r[n] = flush_subnormal_f32(self.tail_r[n] + self.z_im[n]);
            self.tail_l[n] = flush_subnormal_f32(self.z_re[OLA_CHUNK + n]);
            self.tail_r[n] = flush_subnormal_f32(self.z_im[OLA_CHUNK + n]);
        }
        self.fifo_read = 0;
        self.fifo_avail = OLA_CHUNK;
    }

    /// Generate `frames` stereo samples into `(out_l, out_r)`, producing 128-sample OLA
    /// chunks on demand so host block size boundaries are completely seamless.
    #[allow(clippy::too_many_arguments)]
    fn render_stereo(
        &mut self,
        frames: usize,
        out_l: &mut [f32],
        out_r: &mut [f32],
        src_mags: &[f32; DDSP_NOISE_BANDS],
        src_bins: usize,
        source_sr: f32,
        scale: f32,
        timbre_bias: f32,
    ) {
        let mut written = 0usize;
        while written < frames {
            if self.fifo_avail == 0 {
                self.produce_chunk(src_mags, src_bins, source_sr, scale, timbre_bias);
            }
            let take = (frames - written).min(self.fifo_avail);
            let r_end = self.fifo_read + take;
            out_l[written..written + take].copy_from_slice(&self.fifo_l[self.fifo_read..r_end]);
            out_r[written..written + take].copy_from_slice(&self.fifo_r[self.fifo_read..r_end]);
            self.fifo_read = r_end;
            self.fifo_avail -= take;
            written += take;
        }
    }
}

// ============================================================================
// Monophonic MIDI State (Zero-Alloc Stack Note Stack)
// ============================================================================

#[derive(Debug, Clone)]
struct MonoMidiState {
    stack: [(u8, f32); 16],
    stack_len: usize,
    gate: bool,
    last_note: u8,
    target_vel: f32,
    env: f32,
    pitch_bend_st: f32,
    expression: f32,
    sustain: bool,
    attack_coeff: f32,
    release_coeff: f32,
}

impl MonoMidiState {
    fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        Self {
            stack: [(60, 0.0); 16],
            stack_len: 0,
            gate: false,
            last_note: 57, // A3 = 220 Hz
            target_vel: 0.0,
            env: 0.0,
            pitch_bend_st: 0.0,
            expression: 1.0,
            sustain: false,
            attack_coeff: 1.0 - (-1.0 / (0.006 * sr)).exp(),
            release_coeff: 1.0 - (-1.0 / (0.055 * sr)).exp(),
        }
    }

    fn reset(&mut self) {
        self.stack_len = 0;
        self.gate = false;
        self.target_vel = 0.0;
        self.env = 0.0;
        self.pitch_bend_st = 0.0;
        self.expression = 1.0;
        self.sustain = false;
    }

    fn note_on(&mut self, note: u8, vel: f32) {
        let vel = vel.clamp(0.0, 1.0);
        if vel <= 0.0 {
            self.note_off(note);
            return;
        }
        // Remove existing instance of this note if present.
        let mut write = 0;
        for read in 0..self.stack_len {
            if self.stack[read].0 != note {
                self.stack[write] = self.stack[read];
                write += 1;
            }
        }
        self.stack_len = write;
        if self.stack_len >= self.stack.len() {
            self.stack.copy_within(1.., 0);
            self.stack_len -= 1;
        }
        self.stack[self.stack_len] = (note, vel);
        self.stack_len += 1;
        self.last_note = note;
        self.target_vel = vel;
        self.gate = true;
    }

    fn note_off(&mut self, note: u8) {
        let mut write = 0;
        for read in 0..self.stack_len {
            if self.stack[read].0 != note {
                self.stack[write] = self.stack[read];
                write += 1;
            }
        }
        self.stack_len = write;
        if self.stack_len > 0 {
            let (top_note, top_vel) = self.stack[self.stack_len - 1];
            self.last_note = top_note;
            self.target_vel = top_vel;
            self.gate = true;
        } else if !self.sustain {
            self.gate = false;
        }
    }

    fn handle_event(&mut self, event: EventKind) {
        match event {
            EventKind::NoteOn { note, velocity, .. } => {
                self.note_on(note, f32::from(velocity) / 127.0);
            }
            EventKind::NoteOnId { note, velocity, .. } => {
                self.note_on(note, velocity);
            }
            EventKind::NoteOff { note, .. } | EventKind::NoteOffId { note, .. } => {
                self.note_off(note);
            }
            EventKind::PitchBend { value, .. } => {
                let norm = (f32::from(value) - 8192.0) / 8192.0;
                self.pitch_bend_st = norm.clamp(-1.0, 1.0) * 2.0;
            }
            EventKind::ControlChange {
                controller, value, ..
            } => match controller {
                2 | 11 => self.expression = (f32::from(value) / 127.0).clamp(0.0, 1.0),
                64 => {
                    self.sustain = value >= 64;
                    if !self.sustain && self.stack_len == 0 {
                        self.gate = false;
                    }
                }
                120 => {
                    self.reset();
                }
                123 => {
                    self.stack_len = 0;
                    if !self.sustain {
                        self.gate = false;
                    }
                }
                _ => {}
            },
            EventKind::AllNotesOff => {
                self.stack_len = 0;
                if !self.sustain {
                    self.gate = false;
                }
            }
            EventKind::Panic => {
                self.reset();
            }
            _ => {}
        }
    }

    #[inline]
    fn current_f0(&self) -> f32 {
        let semi = (f32::from(self.last_note) - 69.0) + self.pitch_bend_st;
        440.0 * (semi / 12.0).exp2()
    }

    #[inline]
    fn step_env(&mut self) -> f32 {
        let target = if self.gate {
            self.target_vel * self.expression
        } else {
            0.0
        };
        let coeff = if target > self.env {
            self.attack_coeff
        } else {
            self.release_coeff
        };
        self.env = flush_subnormal_f32(self.env + coeff * (target - self.env));
        self.env
    }
}

// ============================================================================
// DdspVoiceNode & DdspVoiceFactory
// ============================================================================

/// Real-time `manifold/ddsp-voice` node implementing [`CustomNode`].
pub struct DdspVoiceNode {
    sample_rate: f32,
    // Parameters
    input_mode: u8,
    pitch_shift: f32,
    harmonic_gain: f32,
    noise_gain: f32,
    timbre_bias: f32,
    clarity_gate: f32,
    preset: usize,
    // Models (8 pre-built MIT starter presets + wait-free hot-swappable custom slot)
    builtins: [DdspModel; DdspModel::BUILTIN_COUNT],
    custom_model: Option<Box<DdspModel>>,
    model_slot: ModelSlot<DdspModel>,
    use_custom: bool,
    // Control-thread cached export blob (touched ONLY in receive_resource / export_resource)
    custom_bytes: Option<Vec<u8>>,
    // Audio tracking (decimated ~16 kHz MPM + A-weighted RMS loudness)
    pitch_tracker: MpmPitchTracker,
    loudness_hpf: Biquad,
    rms_sq_env: f32,
    rms_att_coeff: f32,
    rms_rel_coeff: f32,
    tracked_f0: f32,
    tracked_loudness: f32,
    tracked_clarity: f32,
    voiced_gain: f32,
    // MIDI state
    midi: MonoMidiState,
    // Neural hop & block-boundary linear interpolation state
    hop_samples: usize,
    hop_accum: usize,
    has_run_hop: bool,
    prev_harm_amps: [f32; MAX_DDSP_HARMONICS],
    next_harm_amps: [f32; MAX_DDSP_HARMONICS],
    prev_noise_mags: [f32; DDSP_NOISE_BANDS],
    next_noise_mags: [f32; DDSP_NOISE_BANDS],
    interp_noise_mags: [f32; DDSP_NOISE_BANDS],
    // Partials wire revision counter (1..=0x00FF_FFFF)
    partials_revision: u32,
    // Stereo OLA noise synth
    noise_synth: OlaNoiseSynth,
    // Cached meters / control readouts
    active_f0: f32,
    active_loudness: f32,
    last_total_amp: f32,
    // Pre-allocated control output scratch (size max_frames)
    f0_scratch: Vec<f32>,
    ld_scratch: Vec<f32>,
    noise_l_scratch: Vec<f32>,
    noise_r_scratch: Vec<f32>,
}

impl DdspVoiceNode {
    pub fn new(sample_rate: f32, max_frames: usize) -> Self {
        let sr = sample_rate.max(8_000.0);
        let mf = max_frames.max(64);
        let builtins = std::array::from_fn(DdspModel::builtin_preset);
        let hop_samples = ((sr * builtins[0].hop_ms * 0.001).round() as usize).max(64);
        Self {
            sample_rate: sr,
            input_mode: 0,
            pitch_shift: 0.0,
            harmonic_gain: 1.0,
            noise_gain: 0.35,
            timbre_bias: 0.0,
            clarity_gate: 0.45,
            preset: 0,
            builtins,
            custom_model: None,
            model_slot: ModelSlot::new(),
            use_custom: false,
            custom_bytes: None,
            pitch_tracker: MpmPitchTracker::new(sr),
            loudness_hpf: Biquad::highpass_butterworth(sr, 110.0),
            rms_sq_env: 0.0,
            rms_att_coeff: 1.0 - (-1.0 / (0.005 * sr)).exp(),
            rms_rel_coeff: 1.0 - (-1.0 / (0.025 * sr)).exp(),
            tracked_f0: 220.0,
            tracked_loudness: 0.0,
            tracked_clarity: 0.0,
            voiced_gain: 1.0,
            midi: MonoMidiState::new(sr),
            hop_samples,
            hop_accum: hop_samples,
            has_run_hop: false,
            prev_harm_amps: [0.0; MAX_DDSP_HARMONICS],
            next_harm_amps: [0.0; MAX_DDSP_HARMONICS],
            prev_noise_mags: [0.0; DDSP_NOISE_BANDS],
            next_noise_mags: [0.0; DDSP_NOISE_BANDS],
            interp_noise_mags: [0.0; DDSP_NOISE_BANDS],
            partials_revision: 1,
            noise_synth: OlaNoiseSynth::new(sr),
            active_f0: 220.0,
            active_loudness: 0.0,
            last_total_amp: 0.0,
            f0_scratch: vec![220.0; mf],
            ld_scratch: vec![0.0; mf],
            noise_l_scratch: vec![0.0; mf],
            noise_r_scratch: vec![0.0; mf],
        }
    }

    #[inline]
    fn active_model_mut(&mut self) -> &mut DdspModel {
        if self.use_custom
            && let Some(ref mut m) = self.custom_model
        {
            return m.as_mut();
        }
        &mut self.builtins[self.preset.min(DdspModel::BUILTIN_COUNT - 1)]
    }

    #[inline]
    fn active_model(&self) -> &DdspModel {
        if self.use_custom
            && let Some(ref m) = self.custom_model
        {
            return m.as_ref();
        }
        &self.builtins[self.preset.min(DdspModel::BUILTIN_COUNT - 1)]
    }

    fn update_hop_samples(&mut self) {
        let hop_ms = self.active_model().hop_ms;
        self.hop_samples = ((self.sample_rate * hop_ms * 0.001).round() as usize).max(64);
    }

    fn run_neural_hop(&mut self, f0_hz: f32, loudness: f32) {
        let f0_norm = ((f0_hz.max(20.0) / 440.0).log2() / 4.0).clamp(-1.5, 1.5);
        let ld_norm = (2.0 * loudness.clamp(0.0, 1.0) - 1.0).clamp(-1.0, 1.0);
        let bias = self.timbre_bias;

        self.prev_harm_amps = self.next_harm_amps;
        self.prev_noise_mags = self.next_noise_mags;

        let mut new_harms = [0.0_f32; MAX_DDSP_HARMONICS];
        let mut new_noise = [0.0_f32; DDSP_NOISE_BANDS];
        let total_amp = self.active_model_mut().step_hop(
            f0_norm,
            ld_norm,
            bias,
            &mut new_harms,
            &mut new_noise,
        );

        self.next_harm_amps = new_harms;
        self.next_noise_mags = new_noise;
        if !self.has_run_hop {
            // Seed initial hop directly so block 0 emits calibrated partials immediately.
            self.prev_harm_amps = self.next_harm_amps;
            self.prev_noise_mags = self.next_noise_mags;
            self.has_run_hop = true;
        }
        self.last_total_amp = total_amp;
    }

    fn advance_revision(&mut self) {
        self.partials_revision = if self.partials_revision >= 0x00FF_FFFF {
            1
        } else {
            self.partials_revision + 1
        };
    }
}

impl CustomNode for DdspVoiceNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        // Wait-free check for hot-swapped MFNN-DDSP model (0 allocs, 0 drops!).
        if self.model_slot.poll_swap_option(&mut self.custom_model) {
            self.use_custom = true;
            self.has_run_hop = false;
            self.update_hop_samples();
            self.hop_accum = self.hop_samples;
        }

        let frames = ctx.frames();
        if frames == 0 {
            return;
        }
        let n = frames.min(self.f0_scratch.len());

        let audio_in = ctx.connected_input_audio(0);
        let pitch_in = ctx.connected_input_control(1);
        let loudness_in = ctx.connected_input_control(2);

        let shift_ratio = (self.pitch_shift / 12.0).exp2();
        let track_audio = self.input_mode == 1 || self.input_mode == 2;
        let allow_ctrl = self.input_mode == 0 || self.input_mode == 2;

        // Track audio pitch & loudness sample-by-sample when AudioTrack or Hybrid is enabled.
        let mut need_mpm_analyze = false;
        for i in 0..n {
            if track_audio {
                let mono = match audio_in {
                    Some([l, r]) => {
                        let ls = sanitize_input_f32(l.get(i).copied().unwrap_or(0.0));
                        let rs = sanitize_input_f32(r.get(i).copied().unwrap_or(0.0));
                        0.5 * (ls + rs)
                    }
                    None => 0.0,
                };
                if self.pitch_tracker.push_sample(mono) {
                    need_mpm_analyze = true;
                }
                let weighted = self.loudness_hpf.process_sample(mono);
                let sq = weighted * weighted;
                let c = if sq > self.rms_sq_env {
                    self.rms_att_coeff
                } else {
                    self.rms_rel_coeff
                };
                self.rms_sq_env = flush_subnormal_f32(self.rms_sq_env + c * (sq - self.rms_sq_env));
                let rms = self.rms_sq_env.sqrt();
                let db = 20.0 * (rms + 1.0e-6).log10();
                self.tracked_loudness = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
            }

            let midi_env = self.midi.step_env();
            let ctrl_pitch = pitch_in
                .and_then(|s| s.get(i).copied())
                .map(sanitize_input_f32)
                .unwrap_or(0.0);
            let ctrl_ld = loudness_in
                .and_then(|s| s.get(i).copied())
                .map(sanitize_input_f32)
                .unwrap_or(0.0)
                .clamp(0.0, 1.0);

            let (raw_f0, ld) = match self.input_mode {
                // 0 = MidiOrControl (0 ms latency pitch/loudness)
                0 => {
                    let f0 = if self.midi.gate {
                        self.midi.current_f0()
                    } else if ctrl_pitch > 15.0 {
                        ctrl_pitch
                    } else if midi_env > 1.0e-5 {
                        self.midi.current_f0()
                    } else {
                        self.active_f0
                    };
                    let l = midi_env.max(ctrl_ld);
                    (f0, l)
                }
                // 1 = AudioTrack
                1 => (self.tracked_f0, self.tracked_loudness),
                // 2 = Hybrid (MIDI/control overrides when active, otherwise AudioTrack)
                _ => {
                    let f0 = if allow_ctrl && self.midi.gate {
                        self.midi.current_f0()
                    } else if allow_ctrl && ctrl_pitch > 15.0 {
                        ctrl_pitch
                    } else {
                        self.tracked_f0
                    };
                    let l = if allow_ctrl && (midi_env > 1.0e-4 || ctrl_ld > 1.0e-4) {
                        midi_env.max(ctrl_ld)
                    } else {
                        self.tracked_loudness
                    };
                    (f0, l)
                }
            };

            let shifted_f0 = (raw_f0 * shift_ratio).clamp(20.0, 0.49 * self.sample_rate);
            self.f0_scratch[i] = shifted_f0;
            self.ld_scratch[i] = ld;
            self.active_f0 = shifted_f0;
            self.active_loudness = ld;

            self.hop_accum += 1;
            if self.hop_accum >= self.hop_samples {
                self.hop_accum -= self.hop_samples;
                if track_audio && need_mpm_analyze {
                    let (f0_mpm, clarity) = self.pitch_tracker.analyze();
                    self.tracked_clarity = clarity;
                    if clarity >= self.clarity_gate && self.tracked_loudness > 0.01 {
                        self.tracked_f0 = f0_mpm;
                    }
                    need_mpm_analyze = false;
                }
                let hop_f0 = if self.input_mode == 1 {
                    (self.tracked_f0 * shift_ratio).clamp(20.0, 0.49 * self.sample_rate)
                } else {
                    shifted_f0
                };
                self.active_f0 = hop_f0;
                self.run_neural_hop(hop_f0, ld);
            }
        }

        // Run MPM once at end of block if audio arrived and hop didn't yet coincide.
        if track_audio && need_mpm_analyze {
            let (f0_mpm, clarity) = self.pitch_tracker.analyze();
            self.tracked_clarity = clarity;
            if clarity >= self.clarity_gate && self.tracked_loudness > 0.01 {
                self.tracked_f0 = f0_mpm;
                if self.input_mode == 1 {
                    let shifted =
                        (self.tracked_f0 * shift_ratio).clamp(20.0, 0.49 * self.sample_rate);
                    self.active_f0 = shifted;
                    self.f0_scratch[n - 1] = shifted;
                }
            }
        }

        // Voiced gate smoothly attenuates harmonics when unvoiced in AudioTrack mode.
        let target_voiced = if self.input_mode == 1 {
            if self.tracked_clarity >= self.clarity_gate {
                1.0
            } else {
                0.0
            }
        } else {
            1.0
        };
        self.voiced_gain += 0.35 * (target_voiced - self.voiced_gain);

        // Smooth loudness activity gate so true silence outputs exact 0.0.
        let activity_gate = (self.active_loudness / 0.01).clamp(0.0, 1.0);
        let hop_frac = (self.hop_accum as f32 / (self.hop_samples.max(1) as f32)).clamp(0.0, 1.0);

        // Interpolate noise magnitudes between previous and next neural hop.
        let (n_harmonics, n_noise_bands, source_sr) = {
            let m = self.active_model();
            (m.n_harmonics, m.n_noise_bands, m.source_sample_rate)
        };
        for b in 0..DDSP_NOISE_BANDS {
            self.interp_noise_mags[b] = self.prev_noise_mags[b]
                + hop_frac * (self.next_noise_mags[b] - self.prev_noise_mags[b]);
        }

        // 1. Emit `partials` output (port 0, SignalKind::Partials, PARTIALS_BLOCK_FLOATS = 131).
        self.advance_revision();
        let rev = self.partials_revision;
        let f0_out = self.active_f0;
        let sr = self.sample_rate;
        let nyq_start = 0.45 * sr;
        let nyq_end = 0.495 * sr;
        let nyq_span = (nyq_end - nyq_start).max(1.0);
        let harm_scale = self.harmonic_gain * self.voiced_gain * activity_gate;

        if let Some(out_partials) = ctx.output_partials(0)
            && out_partials.len() >= PARTIALS_BLOCK_FLOATS
        {
            out_partials[0] = (rev & 0x00FF_FFFF).max(1) as f32;
            let count = n_harmonics.min(MAX_DDSP_HARMONICS);
            out_partials[1] = count as f32;
            out_partials[2] = f0_out;

            // Stable slot mapping: slot k ALWAYS corresponds to harmonic k + 1!
            for k in 0..count {
                let raw_freq = f0_out * (k + 1) as f32;
                let base = 3 + k * 4;
                // Keep freq <= 0.5*sr (<= 24 kHz at 48 kHz) while preserving > 0.495*sr marker.
                out_partials[base] = raw_freq.min(0.5 * sr);

                let amp = if raw_freq >= nyq_end || harm_scale <= 0.0 {
                    0.0
                } else {
                    let interp = self.prev_harm_amps[k]
                        + hop_frac * (self.next_harm_amps[k] - self.prev_harm_amps[k]);
                    let taper = if raw_freq <= nyq_start {
                        1.0
                    } else {
                        raised_cosine_taper((raw_freq - nyq_start) / nyq_span)
                    };
                    let val = flush_subnormal_f32((interp * harm_scale * taper).max(0.0));
                    if val.is_finite() { val } else { 0.0 }
                };
                out_partials[base + 1] = amp;
                out_partials[base + 2] = 0.0;
                out_partials[base + 3] = 0.0;
            }
            out_partials[3 + count * 4..PARTIALS_BLOCK_FLOATS].fill(0.0);
        }

        // 2. Render stereo OLA 65-band filtered white noise (port 1, SignalKind::Audio).
        let noise_scale = self.noise_gain * activity_gate;
        self.noise_synth.render_stereo(
            n,
            &mut self.noise_l_scratch[..n],
            &mut self.noise_r_scratch[..n],
            &self.interp_noise_mags,
            n_noise_bands,
            source_sr,
            noise_scale,
            self.timbre_bias,
        );
        if let Some([out_l, out_r]) = ctx.output_audio(1) {
            let copy_n = n.min(out_l.len()).min(out_r.len());
            out_l[..copy_n].copy_from_slice(&self.noise_l_scratch[..copy_n]);
            out_r[..copy_n].copy_from_slice(&self.noise_r_scratch[..copy_n]);
            if copy_n < out_l.len() {
                out_l[copy_n..].fill(0.0);
            }
            if copy_n < out_r.len() {
                out_r[copy_n..].fill(0.0);
            }
        }

        // 3. Emit `f0Out` (port 2) and `loudnessOut` (port 3).
        if let Some(dst) = ctx.output_control(2) {
            let copy_n = n.min(dst.len());
            dst[..copy_n].copy_from_slice(&self.f0_scratch[..copy_n]);
            if copy_n < dst.len() {
                dst[copy_n..].fill(self.active_f0);
            }
        }
        if let Some(dst) = ctx.output_control(3) {
            let copy_n = n.min(dst.len());
            dst[..copy_n].copy_from_slice(&self.ld_scratch[..copy_n]);
            if copy_n < dst.len() {
                dst[copy_n..].fill(self.active_loudness);
            }
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_INPUT_MODE => {
                self.input_mode = (value.round() as i32).clamp(0, 2) as u8;
                true
            }
            PARAM_PITCH_SHIFT => {
                self.pitch_shift = value.clamp(-24.0, 24.0);
                true
            }
            PARAM_HARMONIC_GAIN => {
                self.harmonic_gain = value.clamp(0.0, 2.0);
                true
            }
            PARAM_NOISE_GAIN => {
                self.noise_gain = value.clamp(0.0, 2.0);
                true
            }
            PARAM_TIMBRE_BIAS => {
                self.timbre_bias = value.clamp(-1.0, 1.0);
                true
            }
            PARAM_CLARITY_GATE => {
                self.clarity_gate = value.clamp(0.0, 1.0);
                true
            }
            PARAM_PRESET => {
                let next =
                    (value.round() as i32).clamp(0, (DdspModel::BUILTIN_COUNT - 1) as i32) as usize;
                if next != self.preset || self.use_custom {
                    self.preset = next;
                    self.use_custom = false;
                    self.update_hop_samples();
                }
                true
            }
            _ => false,
        }
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        match id {
            PARAM_INPUT_MODE => Some(f32::from(self.input_mode)),
            PARAM_PITCH_SHIFT => Some(self.pitch_shift),
            PARAM_HARMONIC_GAIN => Some(self.harmonic_gain),
            PARAM_NOISE_GAIN => Some(self.noise_gain),
            PARAM_TIMBRE_BIAS => Some(self.timbre_bias),
            PARAM_CLARITY_GATE => Some(self.clarity_gate),
            PARAM_PRESET => Some(self.preset as f32),
            _ => None,
        }
    }

    fn send_event(&mut self, event: EventKind) {
        self.midi.handle_event(event);
    }

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.active_f0),
            1 => Some(self.active_loudness),
            2 => Some(self.tracked_clarity),
            3 => Some(self.last_total_amp),
            _ => None,
        }
    }

    fn reset(&mut self) {
        for m in &mut self.builtins {
            m.reset();
        }
        if let Some(m) = &mut self.custom_model {
            m.reset();
        }
        self.pitch_tracker.reset();
        self.loudness_hpf.reset();
        self.rms_sq_env = 0.0;
        self.tracked_f0 = 220.0;
        self.tracked_loudness = 0.0;
        self.tracked_clarity = 0.0;
        self.voiced_gain = 1.0;
        self.midi.reset();
        self.hop_accum = self.hop_samples;
        self.has_run_hop = false;
        self.prev_harm_amps.fill(0.0);
        self.next_harm_amps.fill(0.0);
        self.prev_noise_mags.fill(0.0);
        self.next_noise_mags.fill(0.0);
        self.interp_noise_mags.fill(0.0);
        self.noise_synth.reset();
        self.active_f0 = 220.0;
        self.active_loudness = 0.0;
        self.last_total_amp = 0.0;
    }

    fn tail_samples(&self) -> Option<u32> {
        None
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
        let Ok(model) = DdspModel::from_mfnn_bytes(&raw) else {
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
            owned = self.builtins[self.preset.min(DdspModel::BUILTIN_COUNT - 1)].to_mfnn_bytes();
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

/// Factory for `manifold/ddsp-voice`.
pub struct DdspVoiceFactory(CustomNodeSpec);

#[allow(clippy::too_many_arguments)]
fn ddsp_param(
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

/// Construct the [`DdspVoiceFactory`] ready for registration in a [`manifold_node::NodeRegistry`].
pub fn ddsp_voice_factory() -> DdspVoiceFactory {
    DdspVoiceFactory(CustomNodeSpec {
        type_id: DDSP_TYPE_ID.into(),
        display_name: "DDSP Voice".into(),
        version: "1.0.0".into(),
        inputs: vec![
            CustomPortSpec {
                name: "audio".into(),
                signal: SignalKind::Audio,
            },
            CustomPortSpec::control("pitch"),
            CustomPortSpec::control("loudness"),
            CustomPortSpec::midi("midi"),
        ],
        outputs: vec![
            CustomPortSpec::partials("partials"),
            CustomPortSpec::audio("noise"),
            CustomPortSpec::control("f0Out"),
            CustomPortSpec::control("loudnessOut"),
        ],
        parameters: vec![
            ddsp_param(
                PARAM_INPUT_MODE,
                "inputMode",
                "Input Mode",
                0.0,
                2.0,
                0.0,
                "",
                true,
            ),
            ddsp_param(
                PARAM_PITCH_SHIFT,
                "pitchShift",
                "Pitch Shift",
                -24.0,
                24.0,
                0.0,
                "st",
                false,
            ),
            ddsp_param(
                PARAM_HARMONIC_GAIN,
                "harmonicGain",
                "Harmonic Gain",
                0.0,
                2.0,
                1.0,
                "",
                false,
            ),
            ddsp_param(
                PARAM_NOISE_GAIN,
                "noiseGain",
                "Noise Gain",
                0.0,
                2.0,
                0.35,
                "",
                false,
            ),
            ddsp_param(
                PARAM_TIMBRE_BIAS,
                "timbreBias",
                "Timbre Bias",
                -1.0,
                1.0,
                0.0,
                "",
                false,
            ),
            ddsp_param(
                PARAM_CLARITY_GATE,
                "clarityGate",
                "Clarity Gate",
                0.0,
                1.0,
                0.45,
                "",
                false,
            ),
            ddsp_param(
                PARAM_PRESET,
                "preset",
                "Preset",
                0.0,
                (DdspModel::BUILTIN_COUNT - 1) as f32,
                0.0,
                "",
                true,
            ),
        ],
    })
}

impl CustomNodeFactory for DdspVoiceFactory {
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
        let mut node = DdspVoiceNode::new(sample_rate, max_frames);
        if let Some(p) = config.get_f32("preset") {
            let _ = node.set_parameter(PARAM_PRESET, p);
        }
        if let Some(m) = config.get_f32("inputMode") {
            let _ = node.set_parameter(PARAM_INPUT_MODE, m);
        }
        Ok(Box::new(node))
    }
}
