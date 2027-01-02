//! `manifold/neural-mlp`: general-purpose real-time tiny neural control mapper
//! and audio-rate MLP/SIREN waveshaper powered by `manifold-neural-rt`.
//!
//! Real-time invariants:
//! - Strictly zero heap allocations, zero deallocations, zero locks, and zero
//!   panics inside `process()`, `set_parameter()`, `reset()`, and `meter()`.
//! - All 3 built-in starter MLPs are pre-built once in `new()` (off-audio) so
//!   switching `preset` on the audio thread never allocates or drops.
//! - Custom `MFNN` MLP/SIREN weights are loaded off-audio via `receive_resource`
//!   and swapped into the audio thread through `ModelSlot`.

use manifold_neural_rt::{
    MFNN_MAGIC, MlpModel, ModelSlot, NeuralEffectModel, decode_mfnn, encode_mfnn, fast_exp_f32,
    flush_subnormal_f32, sanitize_input_f32,
};
use manifold_node::{CustomProcessCtx, resource};

use crate::starter_weights::MlpStarter;

pub const PARAM_MODE: u32 = 0;
pub const PARAM_DRIVE: u32 = 1;
pub const PARAM_MIX: u32 = 2;
pub const PARAM_SLEW_MS: u32 = 3;
pub const PARAM_PRESET: u32 = 4;

const MLP_CHUNK: usize = 64;
const SAFE_AUDIO_CLAMP: f32 = 1.0e4;
const SAFE_CTRL_CLAMP: f32 = 1.0e4;
const SAFE_COND_CLAMP: f32 = 10.0;

#[inline]
fn sanitize_audio(x: f32) -> f32 {
    sanitize_input_f32(x).clamp(-SAFE_AUDIO_CLAMP, SAFE_AUDIO_CLAMP)
}

#[inline]
fn sanitize_ctrl(x: f32) -> f32 {
    sanitize_input_f32(x).clamp(-SAFE_CTRL_CLAMP, SAFE_CTRL_CLAMP)
}

#[inline]
fn sanitize_cond(x: f32) -> f32 {
    sanitize_input_f32(x).clamp(-SAFE_COND_CLAMP, SAFE_COND_CLAMP)
}

/// Operating mode of `manifold/neural-mlp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MlpMode {
    /// Block/control-rate evaluation `x0..x3 -> y0..y3` with 1-pole slew smoothing.
    ControlMap = 0,
    /// Audio-rate MLP/SIREN waveshaping on `audio -> out`, conditioned by `x0..x3`.
    AudioShaper = 1,
}

/// Pre-allocated MLP inference bundle with scratch buffers sized to the model's
/// exact `(in_dim, out_dim)` so `process()` performs zero heap allocations.
struct PreparedMlpModel {
    model: MlpModel,
    in_dim: usize,
    out_dim: usize,
    in_chunk_buf: Vec<f32>,
    out_chunk_buf: Vec<f32>,
    frame_in: Vec<f32>,
    frame_out: Vec<f32>,
}

impl PreparedMlpModel {
    fn new(model: MlpModel) -> Self {
        let in_dim = model.in_dim();
        let out_dim = model.out_dim();
        Self {
            model,
            in_dim,
            out_dim,
            in_chunk_buf: vec![0.0; MLP_CHUNK * in_dim],
            out_chunk_buf: vec![0.0; MLP_CHUNK * out_dim],
            frame_in: vec![0.0; in_dim],
            frame_out: vec![0.0; out_dim],
        }
    }

    #[inline]
    fn reset(&mut self) {
        self.model.reset();
        self.in_chunk_buf.fill(0.0);
        self.out_chunk_buf.fill(0.0);
        self.frame_in.fill(0.0);
        self.frame_out.fill(0.0);
    }

    /// Evaluate control-rate mapping `raw_x[0..4] -> target_y[0..4]` (0 allocations).
    fn eval_control(&mut self, raw_x: [f32; 4], drive: f32, mix: f32) -> [f32; 4] {
        for k in 0..self.in_dim {
            self.frame_in[k] = if k < 4 {
                sanitize_ctrl(raw_x[k] * drive)
            } else {
                0.0
            };
        }
        self.model
            .process_frame(&self.frame_in, &mut self.frame_out);

        let mut target = [0.0_f32; 4];
        let dry_mix = 1.0 - mix;
        for k in 0..4 {
            let wet = if k < self.out_dim {
                sanitize_ctrl(self.frame_out[k])
            } else {
                0.0
            };
            let dry = raw_x[k];
            target[k] = flush_subnormal_f32(dry_mix * dry + mix * wet);
        }
        target
    }

    /// Evaluate audio-rate waveshaping on one mono channel conditioned by `x0..x3`.
    /// Returns the last frame's first 4 output channels for control-output telemetry.
    #[allow(clippy::too_many_arguments)]
    fn eval_audio_channel(
        &mut self,
        input: &[f32],
        x_conds: [Option<&[f32]>; 4],
        start: usize,
        len: usize,
        drive: f32,
        mix: f32,
        output: &mut [f32],
    ) -> [f32; 4] {
        let in_d = self.in_dim;
        let out_d = self.out_dim;

        for i in 0..len {
            let g_idx = start + i;
            let dry = sanitize_audio(input[g_idx]);
            let base = i * in_d;
            self.in_chunk_buf[base] = sanitize_audio(dry * drive);
            for k in 1..in_d {
                let c = if k <= 4 {
                    x_conds[k - 1].map_or(0.0, |s| sanitize_cond(s[g_idx]))
                } else {
                    0.0
                };
                self.in_chunk_buf[base + k] = c;
            }
        }

        self.model.process_block(
            &self.in_chunk_buf[..len * in_d],
            &[],
            &mut self.out_chunk_buf[..len * out_d],
        );

        let dry_mix = 1.0 - mix;
        for i in 0..len {
            let dry = sanitize_audio(input[start + i]);
            let wet = sanitize_audio(self.out_chunk_buf[i * out_d]);
            output[i] = flush_subnormal_f32(dry_mix * dry + mix * wet);
        }

        let mut last_y = [0.0_f32; 4];
        if len > 0 {
            let last_base = (len - 1) * out_d;
            for (k, slot) in last_y.iter_mut().enumerate().take(out_d.min(4)) {
                *slot = sanitize_ctrl(self.out_chunk_buf[last_base + k]);
            }
        }
        last_y
    }
}

/// Real-time tiny neural control mapper and audio-rate waveshaper (`manifold/neural-mlp`).
pub struct NeuralMlp {
    sample_rate: f32,

    // Parameters
    mode: MlpMode,
    drive: f32,
    mix: f32,
    slew_ms: f32,
    preset: usize,

    // Pre-built starter presets + pre-encoded canonical MFNN snapshots (off-audio)
    builtins: [PreparedMlpModel; MlpStarter::COUNT],
    builtin_exported: [Vec<u8>; MlpStarter::COUNT],

    // Hot-swappable custom MLP slot + off-audio export buffer
    custom: Option<Box<PreparedMlpModel>>,
    custom_slot: ModelSlot<PreparedMlpModel>,
    custom_exported: Vec<u8>,
    use_custom: bool,

    // Smoothed control outputs y0..y3 (also reported by meter(0..3))
    cur_y: [f32; 4],
}

/// Encode an `MlpModel` into `MFNN` bytes without deriving or invoking `Clone`.
fn encode_mlp_bytes(model: MlpModel) -> (MlpModel, Vec<u8>) {
    let wrapped = NeuralEffectModel::Mlp(Box::new(model));
    let bytes = encode_mfnn(&wrapped);
    match wrapped {
        NeuralEffectModel::Mlp(boxed) => (*boxed, bytes),
        _ => unreachable!(),
    }
}

impl NeuralMlp {
    pub fn new(sample_rate: f32) -> Self {
        let sr = if sample_rate.is_finite() && sample_rate > 1_000.0 {
            sample_rate
        } else {
            48_000.0
        };

        let (m0, b0) = encode_mlp_bytes(MlpStarter::SmoothMacroMap.build());
        let (m1, b1) = encode_mlp_bytes(MlpStarter::SirenWavefolder.build());
        let (m2, b2) = encode_mlp_bytes(MlpStarter::HarmonicShaper.build());
        let (m3, b3) = encode_mlp_bytes(MlpStarter::SubHarmonicFold.build());
        let (m4, b4) = encode_mlp_bytes(MlpStarter::ChebyBrassFold.build());
        let (m5, b5) = encode_mlp_bytes(MlpStarter::ChaosAttractorMap.build());

        let builtin_exported = [b0, b1, b2, b3, b4, b5];
        let builtins = [
            PreparedMlpModel::new(m0),
            PreparedMlpModel::new(m1),
            PreparedMlpModel::new(m2),
            PreparedMlpModel::new(m3),
            PreparedMlpModel::new(m4),
            PreparedMlpModel::new(m5),
        ];

        Self {
            sample_rate: sr,
            mode: MlpMode::ControlMap,
            drive: 1.0,
            mix: 1.0,
            slew_ms: 5.0,
            preset: 0,
            builtins,
            builtin_exported,
            custom: None,
            custom_slot: ModelSlot::new(),
            custom_exported: Vec::new(),
            use_custom: false,
            cur_y: [0.0; 4],
        }
    }

    /// Reclaim any custom MLP models retired by the audio thread (control-thread only).
    pub fn reclaim_retired(&self) -> usize {
        self.custom_slot.reclaim_retired()
    }

    /// Number of retired custom MLP models currently queued for reclamation.
    pub fn retired_count(&self) -> usize {
        self.custom_slot.retired_count()
    }

    #[inline]
    fn slew_alpha(&self) -> f32 {
        if self.slew_ms <= 0.001 {
            1.0
        } else {
            let tau_samples = self.slew_ms * 0.001 * self.sample_rate;
            (1.0 - fast_exp_f32(-1.0 / tau_samples.max(1.0))).clamp(0.0, 1.0)
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_MODE => {
                self.mode = if value.round().clamp(0.0, 1.0) >= 0.5 {
                    MlpMode::AudioShaper
                } else {
                    MlpMode::ControlMap
                };
            }
            PARAM_DRIVE => {
                self.drive = value.clamp(0.1, 12.0);
            }
            PARAM_MIX => {
                self.mix = value.clamp(0.0, 1.0);
            }
            PARAM_SLEW_MS => {
                self.slew_ms = value.clamp(0.0, 200.0);
            }
            PARAM_PRESET => {
                let max_idx = (MlpStarter::COUNT - 1) as f32;
                self.preset = value.round().clamp(0.0, max_idx) as usize;
                self.use_custom = false;
            }
            _ => return false,
        }
        true
    }

    pub fn parameter_target(&self, id: u32) -> Option<f32> {
        match id {
            PARAM_MODE => Some(self.mode as u8 as f32),
            PARAM_DRIVE => Some(self.drive),
            PARAM_MIX => Some(self.mix),
            PARAM_SLEW_MS => Some(self.slew_ms),
            PARAM_PRESET => Some(self.preset as f32),
            _ => None,
        }
    }

    pub fn meter(&self, band: usize) -> Option<f32> {
        self.cur_y.get(band).copied()
    }

    pub fn reset(&mut self) {
        for b in &mut self.builtins {
            b.reset();
        }
        if let Some(ref mut c) = self.custom {
            c.reset();
        }
        self.cur_y = [0.0; 4];
    }

    /// Off-audio weight loader: hot-swaps any `MFNN` MLP/SIREN model via `ModelSlot`.
    pub fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if slot != 0 || kind != resource::OPAQUE_STATE {
            return false;
        }
        let mut bytes = Vec::new();
        if !resource::decode_opaque_bytes(meta, data, &mut bytes) || bytes.is_empty() {
            return false;
        }

        let (mlp_box, exported) = if bytes.starts_with(&MFNN_MAGIC) {
            let Ok(NeuralEffectModel::Mlp(mlp_box)) = decode_mfnn(&bytes) else {
                return false;
            };
            (mlp_box, bytes)
        } else {
            let Some(NeuralEffectModel::Mlp(mlp_box)) = parse_json_mlp(&bytes) else {
                return false;
            };
            let (m, mfnn) = encode_mlp_bytes(*mlp_box);
            (Box::new(m), mfnn)
        };
        if mlp_box.in_dim() == 0 || mlp_box.out_dim() == 0 {
            return false;
        }

        self.custom_exported = exported;
        let prepared = PreparedMlpModel::new(*mlp_box);
        self.custom_slot.stage(Box::new(prepared));
        self.custom_slot.reclaim_retired();
        true
    }

    /// Off-audio state readback exporting compact `MFNN` bytes of the active MLP.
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
        let bytes: &[u8] = if (self.use_custom || self.custom_slot.has_staged())
            && !self.custom_exported.is_empty()
        {
            &self.custom_exported
        } else {
            &self.builtin_exported[self.preset]
        };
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

    /// Zero-allocation audio-thread live-edit state handoff.
    pub fn transfer_state_from(&mut self, previous: &mut Self) -> bool {
        if (self.sample_rate - previous.sample_rate).abs() > 1.0 {
            return false;
        }
        std::mem::swap(&mut self.custom, &mut previous.custom);
        std::mem::swap(&mut self.custom_slot, &mut previous.custom_slot);
        std::mem::swap(&mut self.custom_exported, &mut previous.custom_exported);
        self.use_custom = previous.use_custom;
        self.cur_y = previous.cur_y;
        true
    }

    /// Real-time audio/control callback (strictly zero allocations, zero deallocations).
    pub fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        if self.custom_slot.poll_swap_option(&mut self.custom) {
            self.use_custom = true;
        }

        let frames = ctx.frames();
        if frames == 0 {
            return;
        }

        let in_audio = ctx.input_audio(0);
        let x_conds: [Option<&[f32]>; 4] = [
            ctx.connected_input_control(1),
            ctx.connected_input_control(2),
            ctx.connected_input_control(3),
            ctx.connected_input_control(4),
        ];

        let alpha = self.slew_alpha();
        let mode = self.mode;
        let drive = self.drive;
        let mix = self.mix;
        let preset = self.preset;
        let use_custom = self.use_custom;

        let mut out_l_buf = [0.0_f32; MLP_CHUNK];
        let mut out_r_buf = [0.0_f32; MLP_CHUNK];
        let mut y_bufs = [[0.0_f32; MLP_CHUNK]; 4];
        let zero_chunk = [0.0_f32; MLP_CHUNK];

        for start in (0..frames).step_by(MLP_CHUNK) {
            let end = (start + MLP_CHUNK).min(frames);
            let len = end - start;

            let active: &mut PreparedMlpModel = if use_custom {
                if let Some(ref mut c) = self.custom {
                    c.as_mut()
                } else {
                    &mut self.builtins[preset]
                }
            } else {
                &mut self.builtins[preset]
            };

            let target_y = match mode {
                MlpMode::ControlMap => {
                    // Pass audio through dry (sanitized) in ControlMap mode.
                    match in_audio {
                        Some([il, ir]) => {
                            for i in 0..len {
                                out_l_buf[i] = sanitize_audio(il[start + i]);
                                out_r_buf[i] = sanitize_audio(ir[start + i]);
                            }
                        }
                        None => {
                            out_l_buf[..len].fill(0.0);
                            out_r_buf[..len].fill(0.0);
                        }
                    }

                    let sample_idx = end - 1;
                    let raw_x = [
                        x_conds[0].map_or(0.0, |s| sanitize_ctrl(s[sample_idx])),
                        x_conds[1].map_or(0.0, |s| sanitize_ctrl(s[sample_idx])),
                        x_conds[2].map_or(0.0, |s| sanitize_ctrl(s[sample_idx])),
                        x_conds[3].map_or(0.0, |s| sanitize_ctrl(s[sample_idx])),
                    ];
                    active.eval_control(raw_x, drive, mix)
                }
                MlpMode::AudioShaper => match in_audio {
                    Some([il, ir]) => {
                        let y_l = active.eval_audio_channel(
                            il,
                            x_conds,
                            start,
                            len,
                            drive,
                            mix,
                            &mut out_l_buf[..len],
                        );
                        if il[start..end] == ir[start..end] {
                            out_r_buf[..len].copy_from_slice(&out_l_buf[..len]);
                        } else {
                            let _ = active.eval_audio_channel(
                                ir,
                                x_conds,
                                start,
                                len,
                                drive,
                                mix,
                                &mut out_r_buf[..len],
                            );
                        }
                        y_l
                    }
                    None => {
                        let y_z = active.eval_audio_channel(
                            &zero_chunk[..len],
                            x_conds,
                            0,
                            len,
                            drive,
                            mix,
                            &mut out_l_buf[..len],
                        );
                        out_r_buf[..len].copy_from_slice(&out_l_buf[..len]);
                        y_z
                    }
                },
            };

            for (k, y_buf) in y_bufs.iter_mut().enumerate() {
                for dst in y_buf.iter_mut().take(len) {
                    self.cur_y[k] =
                        flush_subnormal_f32(self.cur_y[k] + alpha * (target_y[k] - self.cur_y[k]));
                    *dst = self.cur_y[k];
                }
            }

            if let Some([ol, or]) = ctx.output_audio(0) {
                ol[start..end].copy_from_slice(&out_l_buf[..len]);
                or[start..end].copy_from_slice(&out_r_buf[..len]);
            }
            for (k, y_src) in y_bufs.iter().enumerate() {
                if let Some(y_dst) = ctx.output_control(1 + k) {
                    y_dst[start..end].copy_from_slice(&y_src[..len]);
                }
            }
        }
    }
}

#[cfg(any(feature = "json", not(target_arch = "wasm32")))]
fn parse_json_mlp(bytes: &[u8]) -> Option<NeuralEffectModel> {
    manifold_neural_rt::load_json_model(bytes).ok()
}

#[cfg(not(any(feature = "json", not(target_arch = "wasm32"))))]
fn parse_json_mlp(_bytes: &[u8]) -> Option<NeuralEffectModel> {
    None
}
