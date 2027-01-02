//! `manifold/neural-amp`: real-time neural guitar/bass/preamp/pedal amplifier
//! and nonlinear saturator powered by `manifold-neural-rt`.
//!
//! Real-time invariants:
//! - Strictly zero heap allocations, zero deallocations, zero locks, and zero
//!   panics inside `process()`, `set_parameter()`, `reset()`, and `meter()`.
//! - Weight loading (`MFNN` binary or `.nam`/`.aidax`/Proteus `.json`) happens
//!   off-audio in `receive_resource()` / `apply_command()` and swaps into the
//!   audio thread via `ModelSlot`.

use manifold_neural_rt::{
    BlockResampler, MFNN_MAGIC, ModelSlot, NeuralEffectModel, decode_mfnn, encode_mfnn,
    fast_exp_f32, flush_subnormal_f32, sanitize_input_f32,
};
use manifold_node::{
    CustomProcessCtx,
    dsp_math::{fast_db_to_lin, fast_lin_to_db},
    resource,
};

use crate::starter_weights::AmpStarter;

pub const PARAM_INPUT_DB: u32 = 0;
pub const PARAM_OUTPUT_DB: u32 = 1;
pub const PARAM_MIX: u32 = 2;
pub const PARAM_COND1: u32 = 3;
pub const PARAM_COND2: u32 = 4;
pub const PARAM_COND3: u32 = 5;
pub const PARAM_CALIBRATE: u32 = 6;
pub const PARAM_DC_BLOCK: u32 = 7;
pub const PARAM_STEREO_MODE: u32 = 8;

/// Command opcode 1: reset and re-prewarm model internal state.
pub const CMD_REPREWARM: u32 = 1;
/// Command opcode 2: select built-in MIT starter model (`0..=7`).
pub const CMD_SELECT_STARTER: u32 = 2;

const AMP_CHUNK: usize = 64;
const MAX_COND_STACK: usize = 8;
const RAMP_SAMPLES: usize = 32;
const FIFO_PRIME: usize = 2;
const SAFE_AUDIO_CLAMP: f32 = 1.0e4;
const SAFE_COND_CLAMP: f32 = 10.0;
const NAM_REF_DBU: f64 = 12.0;
const NAM_TARGET_LOUDNESS_LUFS: f64 = -18.0;
const MIN_RMS_DB: f32 = -120.0;
const MAX_RMS_DB: f32 = 60.0;

#[inline]
fn sanitize_audio(x: f32) -> f32 {
    sanitize_input_f32(x).clamp(-SAFE_AUDIO_CLAMP, SAFE_AUDIO_CLAMP)
}

#[inline]
fn sanitize_cond(x: f32) -> f32 {
    sanitize_input_f32(x).clamp(-SAFE_COND_CLAMP, SAFE_COND_CLAMP)
}

#[inline]
fn db_to_lin(db: f32) -> f32 {
    fast_db_to_lin(db)
}

/// Number of external conditioning channels expected by `model` in addition to
/// mono audio.
fn external_cond_count(model: &NeuralEffectModel) -> usize {
    match model {
        NeuralEffectModel::WaveNet(m) => {
            if let Some(cdsp) = m.condition_dsp() {
                external_cond_count(cdsp)
            } else {
                m.condition_size().saturating_sub(m.in_channels())
            }
        }
        NeuralEffectModel::Lstm(m) => m.in_dim().saturating_sub(1),
        NeuralEffectModel::Gru(m) => m.in_dim().saturating_sub(1),
        NeuralEffectModel::Mlp(m) => m.in_dim().saturating_sub(1),
        NeuralEffectModel::Linear(_) => 0,
    }
}

/// Compute NAM input and output linear calibration gains from model metadata.
fn compute_calibration_gains(model: &NeuralEffectModel) -> (f32, f32) {
    let meta = model.metadata();
    let in_cal_gain = match meta.input_level_dbu {
        Some(in_dbu) if in_dbu.is_finite() => {
            let db = (NAM_REF_DBU - in_dbu).clamp(-24.0, 24.0) as f32;
            fast_db_to_lin(db)
        }
        _ => 1.0,
    };
    let out_cal_gain = match meta.loudness {
        Some(loudness) if loudness.is_finite() => {
            let db = (NAM_TARGET_LOUDNESS_LUFS - loudness).clamp(-24.0, 24.0) as f32;
            fast_db_to_lin(db)
        }
        _ => match meta.output_level_dbu {
            Some(out_dbu) if out_dbu.is_finite() => {
                let db = (out_dbu - NAM_REF_DBU).clamp(-24.0, 24.0) as f32;
                fast_db_to_lin(db)
            }
            _ => 1.0,
        },
    };
    (in_cal_gain, out_cal_gain)
}

/// First-order 10 Hz DC blocker (`y[n] = x[n] - x[n-1] + r * y[n-1]`).
#[derive(Debug, Clone, Copy, Default)]
struct DcBlocker {
    x_prev: f32,
    y_prev: f32,
}

impl DcBlocker {
    #[inline]
    fn process(&mut self, x: f32, r: f32) -> f32 {
        let x = sanitize_audio(x);
        let y = sanitize_audio(flush_subnormal_f32(x - self.x_prev + r * self.y_prev));
        self.x_prev = x;
        self.y_prev = y;
        y
    }

    #[inline]
    fn reset(&mut self) {
        self.x_prev = 0.0;
        self.y_prev = 0.0;
    }
}

/// Pre-allocated power-of-two sample FIFO absorbing +/-1 sample fractional jitter
/// across non-integer `in_resampler -> model -> out_resampler` block boundaries.
struct SampleFifo {
    buf: Vec<f32>,
    mask: usize,
    read: usize,
    write: usize,
    prime: usize,
}

impl SampleFifo {
    fn new(min_capacity: usize, prime: usize) -> Self {
        let cap = min_capacity.max(prime + 16).next_power_of_two();
        Self {
            buf: vec![0.0; cap],
            mask: cap - 1,
            read: 0,
            write: prime,
            prime,
        }
    }

    #[inline]
    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.read = 0;
        self.write = self.prime;
    }

    #[inline]
    fn len(&self) -> usize {
        self.write.wrapping_sub(self.read)
    }

    #[inline]
    fn push_slice(&mut self, src: &[f32]) {
        let cap = self.buf.len();
        for &s in src {
            if self.len() >= cap {
                self.read = self.read.wrapping_add(1);
            }
            self.buf[self.write & self.mask] = s;
            self.write = self.write.wrapping_add(1);
        }
    }

    #[inline]
    fn pop_into(&mut self, dst: &mut [f32]) {
        for slot in dst.iter_mut() {
            if self.read != self.write {
                *slot = self.buf[self.read & self.mask];
                self.read = self.read.wrapping_add(1);
            } else {
                *slot = 0.0;
            }
        }
    }
}

/// Pre-allocated per-channel neural model + optional sample-rate resamplers.
struct AmpChannelChain {
    model: NeuralEffectModel,
    ext_cond: usize,
    model_in_ch: usize,
    model_out_ch: usize,
    in_resampler: Option<BlockResampler>,
    out_resampler: Option<BlockResampler>,
    cond_resamplers: [Option<BlockResampler>; 3],
    rs_in_buf: Vec<f32>,
    rs_cond_bufs: [Vec<f32>; 3],
    rs_zero_buf: Vec<f32>,
    rs_out_tmp: Vec<f32>,
    model_in_buf: Vec<f32>,
    model_out_buf: Vec<f32>,
    out_fifo: SampleFifo,
}

impl AmpChannelChain {
    fn new(mut model: NeuralEffectModel, host_sr: f64, model_sr: f64) -> Self {
        model.prewarm();
        let ext_cond = external_cond_count(&model).min(MAX_COND_STACK);
        let model_in_ch = match &model {
            NeuralEffectModel::WaveNet(m) => m.in_channels().max(1),
            NeuralEffectModel::Linear(m) => m.in_channels().max(1),
            _ => 1,
        };
        let model_out_ch = model.output_channels().max(1);
        let needs_resample = (model_sr - host_sr).abs() > 1.0;

        if needs_resample {
            let in_rs = BlockResampler::with_max_block(host_sr, model_sr, AMP_CHUNK);
            let max_model_chunk = in_rs.max_output_frames(AMP_CHUNK) + 16;
            let out_rs = BlockResampler::with_max_block(model_sr, host_sr, max_model_chunk);
            let max_back_chunk = out_rs.max_output_frames(max_model_chunk) + 16;
            let cond_count = ext_cond.min(3);
            let cond_resamplers = std::array::from_fn(|i| {
                if i < cond_count {
                    Some(BlockResampler::with_max_block(host_sr, model_sr, AMP_CHUNK))
                } else {
                    None
                }
            });
            let rs_cond_bufs = std::array::from_fn(|i| {
                if i < cond_count {
                    vec![0.0; max_model_chunk]
                } else {
                    Vec::new()
                }
            });
            let rs_zero_buf = if ext_cond > 3 {
                vec![0.0; max_model_chunk]
            } else {
                Vec::new()
            };
            let model_in_buf = if model_in_ch > 1 {
                vec![0.0; max_model_chunk * model_in_ch]
            } else {
                Vec::new()
            };
            let model_out_buf = vec![0.0; max_model_chunk * model_out_ch];
            let out_fifo = SampleFifo::new((max_back_chunk * 4).max(512), FIFO_PRIME);

            Self {
                model,
                ext_cond,
                model_in_ch,
                model_out_ch,
                in_resampler: Some(in_rs),
                out_resampler: Some(out_rs),
                cond_resamplers,
                rs_in_buf: vec![0.0; max_model_chunk],
                rs_cond_bufs,
                rs_zero_buf,
                rs_out_tmp: vec![0.0; max_back_chunk],
                model_in_buf,
                model_out_buf,
                out_fifo,
            }
        } else {
            let model_in_buf = if model_in_ch > 1 {
                vec![0.0; AMP_CHUNK * model_in_ch]
            } else {
                Vec::new()
            };
            let model_out_buf = if model_out_ch > 1 {
                vec![0.0; AMP_CHUNK * model_out_ch]
            } else {
                Vec::new()
            };
            Self {
                model,
                ext_cond,
                model_in_ch,
                model_out_ch,
                in_resampler: None,
                out_resampler: None,
                cond_resamplers: [None, None, None],
                rs_in_buf: Vec::new(),
                rs_cond_bufs: [Vec::new(), Vec::new(), Vec::new()],
                rs_zero_buf: Vec::new(),
                rs_out_tmp: Vec::new(),
                model_in_buf,
                model_out_buf,
                out_fifo: SampleFifo::new(16, 0),
            }
        }
    }

    fn latency_samples(&self) -> f64 {
        match (&self.in_resampler, &self.out_resampler) {
            (Some(in_rs), Some(out_rs)) => {
                in_rs.input_latency_samples() + out_rs.latency_samples() + FIFO_PRIME as f64
            }
            _ => 0.0,
        }
    }

    #[inline]
    fn reset(&mut self) {
        self.model.reset();
        if let Some(ref mut rs) = self.in_resampler {
            rs.reset();
        }
        if let Some(ref mut rs) = self.out_resampler {
            rs.reset();
        }
        for rs in self.cond_resamplers.iter_mut().flatten() {
            rs.reset();
        }
        self.out_fifo.reset();
    }

    fn re_prewarm(&mut self) {
        self.reset();
        self.model.prewarm();
    }

    /// Process a chunk of `len <= AMP_CHUNK` samples with strictly zero allocations.
    fn process_chunk(
        &mut self,
        input: &[f32],
        conds: &[&[f32]; 3],
        zero_host: &[f32],
        output: &mut [f32],
    ) {
        let len = input.len().min(output.len());
        if len == 0 {
            return;
        }

        if let (Some(in_rs), Some(out_rs)) = (&mut self.in_resampler, &mut self.out_resampler) {
            let n_model = in_rs.process(&input[..len], &mut self.rs_in_buf);
            if n_model > 0 {
                let active_cond = self.ext_cond.min(3);
                for c in 0..active_cond {
                    if let Some(ref mut c_rs) = self.cond_resamplers[c] {
                        let written = c_rs.process(&conds[c][..len], &mut self.rs_cond_bufs[c]);
                        if written < n_model {
                            let fill = if written > 0 {
                                self.rs_cond_bufs[c][written - 1]
                            } else {
                                0.0
                            };
                            self.rs_cond_bufs[c][written..n_model].fill(fill);
                        }
                    }
                }

                let mut cond_slices: [&[f32]; MAX_COND_STACK] = [&[]; MAX_COND_STACK];
                for (i, slot) in cond_slices.iter_mut().enumerate().take(self.ext_cond) {
                    *slot = if i < 3 {
                        &self.rs_cond_bufs[i][..n_model]
                    } else {
                        &self.rs_zero_buf[..n_model]
                    };
                }

                let model_in: &[f32] = if self.model_in_ch == 1 {
                    &self.rs_in_buf[..n_model]
                } else {
                    for f in 0..n_model {
                        let s = self.rs_in_buf[f];
                        let base = f * self.model_in_ch;
                        self.model_in_buf[base..base + self.model_in_ch].fill(s);
                    }
                    &self.model_in_buf[..n_model * self.model_in_ch]
                };

                let out_len = n_model * self.model_out_ch;
                self.model.process_block(
                    model_in,
                    &cond_slices[..self.ext_cond],
                    &mut self.model_out_buf[..out_len],
                );

                // Extract channel 0 into `rs_in_buf` (reused safely after model run) if multi-output.
                let mono_wet: &[f32] = if self.model_out_ch == 1 {
                    &self.model_out_buf[..n_model]
                } else {
                    for f in 0..n_model {
                        self.rs_in_buf[f] = self.model_out_buf[f * self.model_out_ch];
                    }
                    &self.rs_in_buf[..n_model]
                };

                let n_back = out_rs.process(mono_wet, &mut self.rs_out_tmp);
                self.out_fifo.push_slice(&self.rs_out_tmp[..n_back]);
            }
            self.out_fifo.pop_into(&mut output[..len]);
            return;
        }

        // Direct (no resampling) zero-latency path.
        let mut cond_slices: [&[f32]; MAX_COND_STACK] = [&[]; MAX_COND_STACK];
        for (i, slot) in cond_slices.iter_mut().enumerate().take(self.ext_cond) {
            *slot = if i < 3 {
                &conds[i][..len]
            } else {
                &zero_host[..len]
            };
        }

        let model_in: &[f32] = if self.model_in_ch == 1 {
            &input[..len]
        } else {
            for (f, &s) in input.iter().enumerate().take(len) {
                let base = f * self.model_in_ch;
                self.model_in_buf[base..base + self.model_in_ch].fill(s);
            }
            &self.model_in_buf[..len * self.model_in_ch]
        };

        if self.model_out_ch == 1 {
            self.model
                .process_block(model_in, &cond_slices[..self.ext_cond], &mut output[..len]);
        } else {
            let out_len = len * self.model_out_ch;
            self.model.process_block(
                model_in,
                &cond_slices[..self.ext_cond],
                &mut self.model_out_buf[..out_len],
            );
            for f in 0..len {
                output[f] = self.model_out_buf[f * self.model_out_ch];
            }
        }
    }
}

/// Complete off-audio-prepared model bundle swapped atomically via `ModelSlot`.
struct PreparedAmpModel {
    left: AmpChannelChain,
    right: AmpChannelChain,
    expected_sample_rate: f64,
    latency_samples: f64,
    in_cal_gain: f32,
    out_cal_gain: f32,
}

impl PreparedAmpModel {
    #[inline(never)]
    fn from_pair(
        left_model: NeuralEffectModel,
        right_model: NeuralEffectModel,
        host_sr: f32,
    ) -> Self {
        let host_sr_f64 = f64::from(host_sr.max(8_000.0));
        let expected_sample_rate = match left_model.expected_sample_rate() {
            Some(sr) if sr.is_finite() && sr > 1_000.0 => sr,
            _ => host_sr_f64,
        };
        let (in_cal_gain, out_cal_gain) = compute_calibration_gains(&left_model);
        let left = AmpChannelChain::new(left_model, host_sr_f64, expected_sample_rate);
        let right = AmpChannelChain::new(right_model, host_sr_f64, expected_sample_rate);
        let latency_samples = left.latency_samples();
        Self {
            left,
            right,
            expected_sample_rate,
            latency_samples,
            in_cal_gain,
            out_cal_gain,
        }
    }

    #[inline]
    fn reset(&mut self) {
        self.left.reset();
        self.right.reset();
    }

    fn re_prewarm(&mut self) {
        self.left.re_prewarm();
        self.right.re_prewarm();
    }
}

/// Real-time neural amplifier / saturator processor (`manifold/neural-amp`).
pub struct NeuralAmp {
    sample_rate: f32,
    dc_coeff: f32,

    // Target parameters
    input_db: f32,
    output_db: f32,
    input_gain_target: f32,
    output_gain_target: f32,
    mix: f32,
    cond_params: [f32; 3],
    calibrate: bool,
    dc_block: bool,
    dual_mono: bool,

    // Smoothed parameter state (linear short ramp per block, zero allocation)
    cur_input_gain: f32,
    cur_output_gain: f32,
    cur_mix: f32,
    cur_cond: [f32; 3],

    // DC blockers for L & R wet paths
    dc_l: DcBlocker,
    dc_r: DcBlocker,

    // Active model + lock-free atomic swap mailbox
    active: Box<PreparedAmpModel>,
    model_slot: ModelSlot<PreparedAmpModel>,

    // Canonical MFNN bytes for off-audio export_resource round-tripping
    exported_bytes: Vec<u8>,

    // Telemetry meters
    output_rms_db: f32,
}

impl NeuralAmp {
    pub fn new(sample_rate: f32) -> Self {
        let sr = if sample_rate.is_finite() && sample_rate > 1_000.0 {
            sample_rate
        } else {
            48_000.0
        };
        let dc_coeff = fast_exp_f32(-std::f32::consts::TAU * 10.0 / sr);
        let left = AmpStarter::WarmTubeGru.build();
        let right = AmpStarter::WarmTubeGru.build();
        let exported_bytes = encode_mfnn(&left);
        let active = Box::new(PreparedAmpModel::from_pair(left, right, sr));

        Self {
            sample_rate: sr,
            dc_coeff,
            input_db: 0.0,
            output_db: 0.0,
            input_gain_target: 1.0,
            output_gain_target: 1.0,
            mix: 1.0,
            cond_params: [0.0; 3],
            calibrate: true,
            dc_block: true,
            dual_mono: false,
            cur_input_gain: 1.0,
            cur_output_gain: 1.0,
            cur_mix: 1.0,
            cur_cond: [0.0; 3],
            dc_l: DcBlocker::default(),
            dc_r: DcBlocker::default(),
            active,
            model_slot: ModelSlot::new(),
            exported_bytes,
            output_rms_db: MIN_RMS_DB,
        }
    }

    /// Reclaim any models retired by the audio thread (control-thread only).
    pub fn reclaim_retired(&self) -> usize {
        self.model_slot.reclaim_retired()
    }

    /// Number of retired models currently waiting in the retire queue.
    pub fn retired_count(&self) -> usize {
        self.model_slot.retired_count()
    }

    /// Stage a prepared pair of L/R models off-audio for wait-free audio swap.
    #[inline(never)]
    fn stage_pair(
        &mut self,
        left: NeuralEffectModel,
        right: NeuralEffectModel,
        exported_bytes: Vec<u8>,
    ) {
        self.exported_bytes = exported_bytes;
        let prepared = PreparedAmpModel::from_pair(left, right, self.sample_rate);
        self.model_slot.stage(Box::new(prepared));
        self.model_slot.reclaim_retired();
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_INPUT_DB => {
                self.input_db = value.clamp(-24.0, 24.0);
                self.input_gain_target = db_to_lin(self.input_db);
            }
            PARAM_OUTPUT_DB => {
                self.output_db = value.clamp(-24.0, 24.0);
                self.output_gain_target = db_to_lin(self.output_db);
            }
            PARAM_MIX => {
                self.mix = value.clamp(0.0, 1.0);
            }
            PARAM_COND1 => {
                self.cond_params[0] = value.clamp(-1.0, 1.0);
            }
            PARAM_COND2 => {
                self.cond_params[1] = value.clamp(-1.0, 1.0);
            }
            PARAM_COND3 => {
                self.cond_params[2] = value.clamp(-1.0, 1.0);
            }
            PARAM_CALIBRATE => {
                self.calibrate = value.round().clamp(0.0, 1.0) >= 0.5;
            }
            PARAM_DC_BLOCK => {
                let enable = value.round().clamp(0.0, 1.0) >= 0.5;
                if enable != self.dc_block {
                    self.dc_l.reset();
                    self.dc_r.reset();
                }
                self.dc_block = enable;
            }
            PARAM_STEREO_MODE => {
                let dual = value.round().clamp(0.0, 1.0) >= 0.5;
                if dual && !self.dual_mono {
                    self.active.right.reset();
                    self.dc_r.reset();
                }
                self.dual_mono = dual;
            }
            _ => return false,
        }
        true
    }

    pub fn parameter_target(&self, id: u32) -> Option<f32> {
        match id {
            PARAM_INPUT_DB => Some(self.input_db),
            PARAM_OUTPUT_DB => Some(self.output_db),
            PARAM_MIX => Some(self.mix),
            PARAM_COND1 => Some(self.cond_params[0]),
            PARAM_COND2 => Some(self.cond_params[1]),
            PARAM_COND3 => Some(self.cond_params[2]),
            PARAM_CALIBRATE => Some(if self.calibrate { 1.0 } else { 0.0 }),
            PARAM_DC_BLOCK => Some(if self.dc_block { 1.0 } else { 0.0 }),
            PARAM_STEREO_MODE => Some(if self.dual_mono { 1.0 } else { 0.0 }),
            _ => None,
        }
    }

    pub fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.output_rms_db),
            1 => Some(1.0),
            2 => Some(self.active.expected_sample_rate as f32),
            3 => Some(self.active.latency_samples as f32),
            _ => None,
        }
    }

    pub fn latency_samples(&self) -> usize {
        self.active.latency_samples.round() as usize
    }

    pub fn reset(&mut self) {
        self.active.reset();
        self.dc_l.reset();
        self.dc_r.reset();
        self.cur_input_gain = self.input_gain_target;
        self.cur_output_gain = self.output_gain_target;
        self.cur_mix = self.mix;
        self.cur_cond = self.cond_params;
        self.output_rms_db = MIN_RMS_DB;
    }

    /// Off-audio weight loader: accepts `MFNN` binary or (when `json` is enabled)
    /// `.nam` / `.aidax` / GuitarML Proteus `.json` payloads via `OPAQUE_STATE`.
    #[inline(never)]
    pub fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if slot != 0 || kind != resource::OPAQUE_STATE {
            return false;
        }
        let mut bytes = Vec::new();
        if !resource::decode_opaque_bytes(meta, data, &mut bytes) || bytes.is_empty() {
            return false;
        }

        let (left, right, exported) = if bytes.starts_with(&MFNN_MAGIC) {
            let Ok(left) = decode_mfnn(&bytes) else {
                return false;
            };
            let Ok(right) = decode_mfnn(&bytes) else {
                return false;
            };
            (left, right, bytes)
        } else {
            let Some(left) = parse_json_model(&bytes) else {
                return false;
            };
            let mfnn = encode_mfnn(&left);
            let Ok(right) = decode_mfnn(&mfnn) else {
                return false;
            };
            (left, right, mfnn)
        };

        if left.input_channels() == 0 || left.output_channels() == 0 {
            return false;
        }

        self.stage_pair(left, right, exported);
        true
    }

    /// Off-audio state readback exporting compact `MFNN` bytes of the active/staged model.
    pub fn export_resource(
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
        let bytes = &self.exported_bytes;
        let total_floats = resource::opaque_state_float_len(bytes.len());
        if meta_out.is_empty() && data_out.is_empty() {
            return Some((2, total_floats));
        }
        let meta = resource::encode_opaque_meta(bytes.len());
        let meta_written = meta.len().min(meta_out.len());
        meta_out[..meta_written].copy_from_slice(&meta[..meta_written]);
        let data_written = resource::encode_opaque_bytes_at(bytes, offset as usize, data_out);
        Some((meta_written, data_written))
    }

    /// Off-audio command handler:
    /// - `opcode = 1`: reset and re-prewarm active model state.
    /// - `opcode = 2`: select built-in MIT starter model (`0 = WarmTubeGru`,
    ///   `1 = CrunchWaveNet`, `2 = CleanPreampMlp`).
    pub fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        match opcode {
            CMD_REPREWARM => {
                self.active.re_prewarm();
                self.dc_l.reset();
                self.dc_r.reset();
                self.model_slot.reclaim_retired();
                true
            }
            CMD_SELECT_STARTER => {
                let Some(&raw_idx) = args.first() else {
                    return false;
                };
                if !raw_idx.is_finite()
                    || raw_idx < -0.5
                    || raw_idx > (AmpStarter::COUNT as f32 - 0.5)
                {
                    return false;
                }
                let Some(starter) = AmpStarter::from_index(raw_idx.round() as u32) else {
                    return false;
                };
                let left = starter.build();
                let right = starter.build();
                let mfnn = encode_mfnn(&left);
                self.stage_pair(left, right, mfnn);
                true
            }
            _ => false,
        }
    }

    /// Zero-allocation audio-thread live-edit state handoff.
    pub fn transfer_state_from(&mut self, previous: &mut Self) -> bool {
        if (self.sample_rate - previous.sample_rate).abs() > 1.0 {
            return false;
        }
        std::mem::swap(&mut self.active, &mut previous.active);
        std::mem::swap(&mut self.model_slot, &mut previous.model_slot);
        std::mem::swap(&mut self.exported_bytes, &mut previous.exported_bytes);
        std::mem::swap(&mut self.dc_l, &mut previous.dc_l);
        std::mem::swap(&mut self.dc_r, &mut previous.dc_r);
        self.output_rms_db = previous.output_rms_db;
        true
    }

    /// Real-time audio callback (strictly zero allocations, zero deallocations, zero locks).
    pub fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        // Wait-free atomic pickup of any model staged off-audio.
        if self.model_slot.poll_swap(&mut self.active) {
            self.dc_l.reset();
            self.dc_r.reset();
        }

        let frames = ctx.frames();
        if frames == 0 {
            return;
        }

        let in_audio = ctx.input_audio(0);
        let c1_in = ctx.connected_input_control(1);
        let c2_in = ctx.connected_input_control(2);
        let c3_in = ctx.connected_input_control(3);

        let Some([out_l, out_r]) = ctx.output_audio(0) else {
            return;
        };

        let in_cal = if self.calibrate {
            self.active.in_cal_gain
        } else {
            1.0
        };
        let out_cal = if self.calibrate {
            self.active.out_cal_gain
        } else {
            1.0
        };

        let ramp_total = frames.min(RAMP_SAMPLES);
        let inv_ramp = 1.0 / (ramp_total as f32);
        let step_in_gain = (self.input_gain_target - self.cur_input_gain) * inv_ramp;
        let step_out_gain = (self.output_gain_target - self.cur_output_gain) * inv_ramp;
        let step_mix = (self.mix - self.cur_mix) * inv_ramp;
        let step_cond = [
            (self.cond_params[0] - self.cur_cond[0]) * inv_ramp,
            (self.cond_params[1] - self.cur_cond[1]) * inv_ramp,
            (self.cond_params[2] - self.cur_cond[2]) * inv_ramp,
        ];

        let mut dry_l = [0.0_f32; AMP_CHUNK];
        let mut dry_r = [0.0_f32; AMP_CHUNK];
        let mut drive_l = [0.0_f32; AMP_CHUNK];
        let mut drive_r = [0.0_f32; AMP_CHUNK];
        let mut wet_l = [0.0_f32; AMP_CHUNK];
        let mut wet_r = [0.0_f32; AMP_CHUNK];
        let mut cond_bufs = [[0.0_f32; AMP_CHUNK]; 3];
        let mut in_gain_buf = [0.0_f32; AMP_CHUNK];
        let mut out_gain_buf = [0.0_f32; AMP_CHUNK];
        let mut mix_buf = [0.0_f32; AMP_CHUNK];
        let zero_chunk = [0.0_f32; AMP_CHUNK];

        let mut rms_sum_sq = 0.0_f64;
        let mut sample_idx = 0_usize;

        for start in (0..frames).step_by(AMP_CHUNK) {
            let end = (start + AMP_CHUNK).min(frames);
            let len = end - start;

            for i in 0..len {
                let g_idx = start + i;
                if sample_idx < ramp_total {
                    self.cur_input_gain += step_in_gain;
                    self.cur_output_gain += step_out_gain;
                    self.cur_mix += step_mix;
                    for k in 0..3 {
                        self.cur_cond[k] += step_cond[k];
                    }
                    sample_idx += 1;
                    if sample_idx == ramp_total {
                        self.cur_input_gain = self.input_gain_target;
                        self.cur_output_gain = self.output_gain_target;
                        self.cur_mix = self.mix;
                        self.cur_cond = self.cond_params;
                    }
                }
                in_gain_buf[i] = self.cur_input_gain * in_cal;
                out_gain_buf[i] = self.cur_output_gain * out_cal;
                mix_buf[i] = self.cur_mix;

                let (dl, dr) = match in_audio {
                    Some([il, ir]) => (sanitize_audio(il[g_idx]), sanitize_audio(ir[g_idx])),
                    None => (0.0, 0.0),
                };
                dry_l[i] = dl;
                dry_r[i] = dr;

                if self.dual_mono {
                    drive_l[i] = sanitize_audio(dl * in_gain_buf[i]);
                    drive_r[i] = sanitize_audio(dr * in_gain_buf[i]);
                } else {
                    drive_l[i] = sanitize_audio(0.5 * (dl + dr) * in_gain_buf[i]);
                }

                let c1 = c1_in.map_or(0.0, |s| sanitize_cond(s[g_idx]));
                let c2 = c2_in.map_or(0.0, |s| sanitize_cond(s[g_idx]));
                let c3 = c3_in.map_or(0.0, |s| sanitize_cond(s[g_idx]));
                cond_bufs[0][i] = sanitize_cond(self.cur_cond[0] + c1);
                cond_bufs[1][i] = sanitize_cond(self.cur_cond[1] + c2);
                cond_bufs[2][i] = sanitize_cond(self.cur_cond[2] + c3);
            }

            let cond_refs: [&[f32]; 3] = [
                &cond_bufs[0][..len],
                &cond_bufs[1][..len],
                &cond_bufs[2][..len],
            ];

            self.active.left.process_chunk(
                &drive_l[..len],
                &cond_refs,
                &zero_chunk[..len],
                &mut wet_l[..len],
            );

            if self.dual_mono {
                self.active.right.process_chunk(
                    &drive_r[..len],
                    &cond_refs,
                    &zero_chunk[..len],
                    &mut wet_r[..len],
                );
            }

            for i in 0..len {
                let mut wl = sanitize_audio(wet_l[i]);
                if self.dc_block {
                    wl = self.dc_l.process(wl, self.dc_coeff);
                }
                wl = sanitize_audio(wl * out_gain_buf[i]);

                let wr = if self.dual_mono {
                    let mut r = sanitize_audio(wet_r[i]);
                    if self.dc_block {
                        r = self.dc_r.process(r, self.dc_coeff);
                    }
                    sanitize_audio(r * out_gain_buf[i])
                } else {
                    wl
                };

                let m = mix_buf[i];
                let dry_m = 1.0 - m;
                let ol = flush_subnormal_f32(dry_m * dry_l[i] + m * wl);
                let or = flush_subnormal_f32(dry_m * dry_r[i] + m * wr);
                out_l[start + i] = ol;
                out_r[start + i] = or;
                rms_sum_sq += f64::from(ol) * f64::from(ol) + f64::from(or) * f64::from(or);
            }
        }

        let mean_sq = rms_sum_sq / (2.0 * frames as f64);
        let rms = mean_sq.sqrt() as f32;
        self.output_rms_db = if rms <= 1.0e-6 {
            MIN_RMS_DB
        } else {
            fast_lin_to_db(rms).clamp(MIN_RMS_DB, MAX_RMS_DB)
        };
    }
}

#[cfg(any(feature = "json", not(target_arch = "wasm32")))]
fn parse_json_model(bytes: &[u8]) -> Option<NeuralEffectModel> {
    manifold_neural_rt::load_json_model(bytes).ok()
}

#[cfg(not(any(feature = "json", not(target_arch = "wasm32"))))]
fn parse_json_model(_bytes: &[u8]) -> Option<NeuralEffectModel> {
    None
}
