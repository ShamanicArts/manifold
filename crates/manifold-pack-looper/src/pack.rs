//! `manifold-node-v1` dynamic pack exports for `manifold-pack-looper`:
//! `manifold/loop-capture`, `manifold/retrospective-capture`, `manifold/loop-layer`,
//! `manifold/playback-gate`, `manifold/transport-state`, `manifold/record-state`,
//! `manifold/record-mode-policy`, `manifold/musical-quantizer`,
//! `manifold/tempo-inference`, and `manifold/forward-commit-scheduler`.
//!
//! Capture / loop meter bands (shared across `loop-capture`, `retrospective-capture`, `loop-layer`):
//! - `0..=2`: `loop-layer` live position / bars / playing meters
//! - `10`: `capture_length` (or `stable_length` for `loop-layer`), `NaN` when unavailable
//! - `11`: `stable_capture_length` (`NaN` when recording/overdubbing)
//! - `12`: `capture_revision`
//! - `13`: `capacity` (frames)
//! - `14`: `retrospective_write_offset` (`NaN` if not retrospective)
//! - `15`: `staging_status` (`0` = idle, `1` = copying, `2` = ready)
//! - `16`: `staged_length` (`NaN` when idle)
//!
//! Capture command opcodes (`loop-capture` / `retrospective-capture`):
//! - `1`: reserve staging capacity (`args = [frames]`)
//! - `2`: begin prepared staged snapshot recent (`args = [requested_frames]`)
//! - `3`: advance staged snapshot (`args = [max_frames?]`, default 128)
//! - `4`: cancel staged snapshot (`args = []`)
//! - `5`: begin staged snapshot on the control thread, growing staging storage
//!   if needed (`args = [requested_frames]`, `0` = the whole take)
//!
//! Export resource slots (`resource::STEREO_PCM`, `offset` = start frame):
//! - `slot 0`: live/stopped capture buffer (`meta_out[0] = frames_copied`, `data_out = interleaved stereo`)
//! - `slot 1`: staged snapshot buffer (`meta_out[0] = frames_copied`, `data_out = interleaved stereo`)

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, GraphError, NodeCapabilities, NodeRegistry, resource,
};

/// `loop-capture`: records a take into its capture ring; the take is saved
/// back as the node's PCM asset and survives live swaps.
pub const LOOP_CAPTURE_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    accepts_pcm_asset: true,
    capture_ring: true,
    transfers_state: true,
    ..NodeCapabilities::NONE
};

/// `retrospective-capture`: always-on capture ring (never saved as an asset).
pub const RETROSPECTIVE_CAPTURE_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    capture_ring: true,
    transfers_state: true,
    ..NodeCapabilities::NONE
};

/// `loop-layer`: plays a recorded layer saved back as its PCM asset.
pub const LOOP_LAYER_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    accepts_pcm_asset: true,
    loop_layer: true,
    transfers_state: true,
    ..NodeCapabilities::NONE
};

/// Transport, record, tempo and commit-scheduler state survives an
/// identity-matched live edit (the same carry the built-in kinds had).
pub const LIVE_STATE_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    transfers_live_state: true,
    ..NodeCapabilities::NONE
};

use crate::loop_capture::LoopCapture;
use crate::loop_layer::LoopLayerNode;
use crate::looper_control::{
    Division, ForwardCommitSchedulerNode, MusicalQuantizerNode, PlaybackGate, RecordModePolicy,
    RecordState, TempoInference, TransportState,
};

/// Stereo rings a looper node prepares for `config`: `(capacity_seconds,
/// ring_count)` — one ring for `loop-capture` / `retrospective-capture`, three
/// for `loop-layer` (take, overdub and playback). Hosts use it to budget
/// storage before preparing; `None` for other types. Defaults match `prepare`.
pub use manifold_node::protocol::looper::{
    CMD_ADVANCE_STAGING, CMD_BEGIN_STAGING, CMD_BEGIN_STAGING_GROW, CMD_CANCEL_STAGING,
    CMD_RESERVE_STAGING, ring_storage,
};

fn param(id: u32, name: &str, min: f32, max: f32, default: f32, discrete: bool) -> CustomParamSpec {
    let mut p = CustomParamSpec::float(id, name, name, min, max, default, "");
    p.discrete = discrete;
    p
}

// ---- Loop Capture & Retrospective Capture ----

struct LoopCapturePackNode {
    node: LoopCapture,
    sample_rate: f32,
}

impl CustomNode for LoopCapturePackNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.node.process_planar(input, output);
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.node.set_parameter(id, value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.node.parameter_target(id)
    }

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            10 => self.node.capture_length().map(|v| v as f32),
            11 => self.node.stable_capture_length().map(|v| v as f32),
            12 => Some(self.node.revision() as f32),
            13 => Some(self.node.capacity() as f32),
            14 => self
                .node
                .retrospective_cursor()
                .map(|(offset, _)| offset as f32),
            15 => Some(match self.node.staged_status() {
                None => 0.0,
                Some(false) => 1.0,
                Some(true) => 2.0,
            }),
            16 => self.node.staged_length().map(|v| v as f32),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.node.reset_processing();
    }

    fn tail_samples(&self) -> Option<u32> {
        None
    }

    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if (slot != 0 && slot != 1) || kind != resource::STEREO_PCM || meta.len() != 1 {
            return false;
        }
        self.node
            .load_stereo(data.to_vec(), meta[0], self.sample_rate)
    }

    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        match opcode {
            CMD_RESERVE_STAGING => {
                if args.len() != 1 || !args[0].is_finite() || args[0] < 0.0 {
                    return false;
                }
                self.node.reserve_staging_capacity(args[0].round() as usize)
            }
            CMD_BEGIN_STAGING => {
                if args.len() != 1 || !args[0].is_finite() || args[0] <= 0.0 {
                    return false;
                }
                self.node
                    .begin_prepared_staged_snapshot_recent(args[0].round() as usize)
            }
            CMD_ADVANCE_STAGING => {
                let step = args
                    .first()
                    .copied()
                    .filter(|v| v.is_finite() && *v >= 1.0)
                    .unwrap_or(128.0)
                    .round() as usize;
                self.node.advance_staged(step);
                self.node.staged_status().is_some()
            }
            CMD_CANCEL_STAGING => {
                if !args.is_empty() {
                    return false;
                }
                self.node.cancel_staged();
                true
            }
            CMD_BEGIN_STAGING_GROW => {
                if args.len() != 1 || !args[0].is_finite() || args[0] < 0.0 {
                    return false;
                }
                self.node
                    .begin_staged_snapshot_recent(args[0].round() as usize)
            }
            _ => false,
        }
    }

    fn export_resource(
        &self,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        if kind != resource::STEREO_PCM || slot > 2 {
            return None;
        }
        let total_frames = match slot {
            0 => self.node.capture_length()?,
            1 => self.node.staged_length()?,
            2 => self.node.length(),
            _ => return None,
        };
        if total_frames == 0 {
            return None;
        }
        if meta_out.is_empty() && data_out.is_empty() {
            return Some((1, total_frames * 2));
        }
        let max_frames = data_out.len() / 2;
        let copied = match slot {
            0 => self
                .node
                .copy_capture_interleaved(offset as usize, &mut data_out[..max_frames * 2]),
            1 => self
                .node
                .copy_staged_interleaved(offset as usize, &mut data_out[..max_frames * 2]),
            2 => self
                .node
                .copy_snapshot_interleaved(offset as usize, &mut data_out[..max_frames * 2]),
            _ => 0,
        };
        let meta_len = if !meta_out.is_empty() {
            meta_out[0] = copied as f32;
            1
        } else {
            0
        };
        Some((meta_len, copied * 2))
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        if meta.len() == 7 {
            let params = [
                meta[0], meta[1], meta[2], meta[3], meta[4], meta[5], meta[6],
            ];
            self.node
                .transfer_owned_history_from(&mut prev.node, params)
        } else if meta.is_empty() {
            self.node
                .transfer_retrospective_history_from(&mut prev.node)
        } else {
            false
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct LoopCaptureFactory(CustomNodeSpec);

impl CustomNodeFactory for LoopCaptureFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn capabilities(&self) -> NodeCapabilities {
        LOOP_CAPTURE_CAPABILITIES
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let capacity_seconds = config.get_f32("capacitySeconds").unwrap_or(2.0);
        let mix = config.get_f32("mix").unwrap_or(1.0);
        let node =
            LoopCapture::new(sr, capacity_seconds, mix).ok_or(GraphError::ResourceAllocation)?;
        Ok(Box::new(LoopCapturePackNode {
            node,
            sample_rate: sr,
        }))
    }
}

pub fn loop_capture_factory() -> LoopCaptureFactory {
    LoopCaptureFactory(CustomNodeSpec {
        type_id: "manifold/loop-capture".into(),
        display_name: "Loop Capture".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "record", 0.0, 1.0, 0.0, true),
            param(1, "play", 0.0, 1.0, 0.0, true),
            param(2, "overdub", 0.0, 1.0, 0.0, true),
            param(3, "speed", 0.25, 2.0, 1.0, false),
            param(4, "reverse", 0.0, 1.0, 0.0, true),
            param(5, "feedback", 0.0, 1.0, 1.0, false),
            param(6, "mix", 0.0, 1.0, 0.5, false),
        ],
    })
}

pub struct RetrospectiveCaptureFactory(CustomNodeSpec);

impl CustomNodeFactory for RetrospectiveCaptureFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn capabilities(&self) -> NodeCapabilities {
        RETROSPECTIVE_CAPTURE_CAPABILITIES
    }

    fn always_active(&self) -> bool {
        true
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let capacity_seconds = config.get_f32("capacitySeconds").unwrap_or(30.0);
        let node = LoopCapture::new_retrospective(sr, capacity_seconds)
            .ok_or(GraphError::ResourceAllocation)?;
        Ok(Box::new(LoopCapturePackNode {
            node,
            sample_rate: sr,
        }))
    }
}

pub fn retrospective_capture_factory() -> RetrospectiveCaptureFactory {
    RetrospectiveCaptureFactory(CustomNodeSpec {
        type_id: "manifold/retrospective-capture".into(),
        display_name: "Retrospective Capture".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![],
    })
}

// ---- Loop Layer ----

struct LoopLayerPackNode {
    node: LoopLayerNode,
    sample_rate: f32,
    pos_buf: Vec<f32>,
    bars_buf: Vec<f32>,
    play_buf: Vec<f32>,
}

impl CustomNode for LoopLayerPackNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        self.node
            .apply_transport_span(ctx.transport_span(), ctx.transport().playing);
        self.node.begin_block();
        let frames = ctx.frames().min(self.pos_buf.len());
        let Some([in_l, in_r]) = ctx.input_audio(0) else {
            return;
        };
        let commit = ctx.input_control(1);
        let play = ctx.input_control(2);
        let stop = ctx.input_control(3);
        let clear = ctx.input_control(4);
        if let Some([left, right]) = ctx.output_audio(0) {
            for frame in 0..frames {
                let out = self.node.process_sample_at(
                    frame,
                    frames,
                    [in_l[frame], in_r[frame]],
                    commit.map_or(0.0, |s| s[frame]),
                    play.map_or(0.0, |s| s[frame]),
                    stop.map_or(0.0, |s| s[frame]),
                    clear.map_or(0.0, |s| s[frame]),
                );
                left[frame] = out[0];
                right[frame] = out[1];
                self.pos_buf[frame] = self.node.meter(0).unwrap_or(0.0);
                self.bars_buf[frame] = self.node.meter(1).unwrap_or(0.0);
                self.play_buf[frame] = self.node.meter(2).unwrap_or(0.0);
            }
        }
        if let Some(pos) = ctx.output_control(1) {
            pos[..frames].copy_from_slice(&self.pos_buf[..frames]);
        }
        if let Some(bars) = ctx.output_control(2) {
            bars[..frames].copy_from_slice(&self.bars_buf[..frames]);
        }
        if let Some(playing) = ctx.output_control(3) {
            playing[..frames].copy_from_slice(&self.play_buf[..frames]);
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.node.set_parameter(id, value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.node.target_parameter(id)
    }

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            10 | 11 => self.node.stable_length().map(|v| v as f32),
            12 => Some(self.node.revision() as f32),
            _ => self.node.meter(band),
        }
    }

    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        self.node.apply_command(opcode, args)
    }

    fn reset(&mut self) {
        self.node.reset_processing();
    }

    fn tail_samples(&self) -> Option<u32> {
        None
    }

    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if (slot != 0 && slot != 1) || kind != resource::STEREO_PCM || meta.len() != 1 {
            return false;
        }
        self.node
            .load_stereo(data.to_vec(), meta[0], self.sample_rate)
    }

    fn export_resource(
        &self,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        if slot != 0 || kind != resource::STEREO_PCM {
            return None;
        }
        let total_frames = self.node.stable_length()?;
        if total_frames == 0 {
            return None;
        }
        if meta_out.is_empty() && data_out.is_empty() {
            return Some((1, total_frames * 2));
        }
        let max_frames = data_out.len() / 2;
        let copied = self
            .node
            .copy_interleaved(offset as usize, &mut data_out[..max_frames * 2]);
        let meta_len = if !meta_out.is_empty() {
            meta_out[0] = copied as f32;
            1
        } else {
            0
        };
        Some((meta_len, copied * 2))
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        self.node.transfer_from(&mut prev.node)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct LoopLayerFactory(CustomNodeSpec);

impl CustomNodeFactory for LoopLayerFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn capabilities(&self) -> NodeCapabilities {
        LOOP_LAYER_CAPABILITIES
    }

    fn always_active(&self) -> bool {
        true
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let capacity_seconds = config.get_f32("capacitySeconds").unwrap_or(30.0);
        let node =
            LoopLayerNode::new(sr, capacity_seconds).ok_or(GraphError::ResourceAllocation)?;
        Ok(Box::new(LoopLayerPackNode {
            node,
            sample_rate: sr,
            pos_buf: vec![0.0; max_frames],
            bars_buf: vec![0.0; max_frames],
            play_buf: vec![0.0; max_frames],
        }))
    }
}

pub fn loop_layer_factory() -> LoopLayerFactory {
    LoopLayerFactory(CustomNodeSpec {
        type_id: "manifold/loop-layer".into(),
        display_name: "Loop Layer".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::control("commit"),
            CustomPortSpec::control("play"),
            CustomPortSpec::control("stop"),
            CustomPortSpec::control("clear"),
        ],
        outputs: vec![
            CustomPortSpec::audio("out"),
            CustomPortSpec::control("position"),
            CustomPortSpec::control("bars"),
            CustomPortSpec::control("playing"),
        ],
        parameters: vec![
            param(0, "tempo", 20.0, 300.0, 120.0, false),
            param(1, "overdub", 0.0, 1.0, 0.0, true),
            param(2, "overdubLengthWins", 0.0, 1.0, 0.0, true),
            param(3, "volume", 0.0, 2.0, 1.0, false),
            param(4, "speed", 0.0, 4.0, 1.0, false),
            param(5, "reverse", 0.0, 1.0, 0.0, true),
            param(6, "mute", 0.0, 1.0, 0.0, true),
            param(7, "seek", 0.0, 1.0, 0.0, false),
            param(8, "overdubFeedback", 0.0, 1.0, 1.0, false),
            param(9, "launchQuantizeBeats", 0.0, 16.0, 0.0, false),
            param(10, "stretchMode", 0.0, 2.0, 0.0, true),
        ],
    })
}

// ---- Playback Gate ----

struct PlaybackGateNode(PlaybackGate);

impl CustomNode for PlaybackGateNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(audio) = ctx.input_audio(0) else {
            return;
        };
        let Some(playing) = ctx.input_control(1) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar(audio, playing, output);
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        id == 0 && self.0.set_muted(value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        (id == 0).then(|| f32::from(self.0.muted()))
    }

    fn meter(&self, band: usize) -> Option<f32> {
        (band == 0).then(|| self.0.gain())
    }

    fn reset(&mut self) {
        self.0.reset();
    }
}

pub struct PlaybackGateFactory(CustomNodeSpec);

impl CustomNodeFactory for PlaybackGateFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(PlaybackGateNode(PlaybackGate::new(sr))))
    }
}

pub fn playback_gate_factory() -> PlaybackGateFactory {
    PlaybackGateFactory(CustomNodeSpec {
        type_id: "manifold/playback-gate".into(),
        display_name: "Playback Gate".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::control("playing"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![param(0, "muted", 0.0, 1.0, 0.0, true)],
    })
}

// ---- Transport State ----

struct TransportStatePackNode {
    node: TransportState,
    state_buf: Vec<f32>,
    reset_buf: Vec<f32>,
}

impl CustomNode for TransportStatePackNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let span = ctx.transport_span();
        if span.valid && span.start_ppq.is_finite() {
            self.node.observe_transport_ppq(span.start_ppq);
        }
        let frames = ctx.frames().min(self.state_buf.len());
        let play = ctx.input_control(0);
        let pause = ctx.input_control(1);
        let stop = ctx.input_control(2);
        if let Some(playing) = ctx.output_control(0) {
            for frame in 0..frames {
                let out = self.node.process_sample(
                    play.map_or(0.0, |s| s[frame]),
                    pause.map_or(0.0, |s| s[frame]),
                    stop.map_or(0.0, |s| s[frame]),
                );
                playing[frame] = out.playing;
                self.state_buf[frame] = out.state;
                self.reset_buf[frame] = out.reset;
            }
        }
        if let Some(state) = ctx.output_control(1) {
            state[..frames].copy_from_slice(&self.state_buf[..frames]);
        }
        if let Some(reset) = ctx.output_control(2) {
            reset[..frames].copy_from_slice(&self.reset_buf[..frames]);
        }
    }

    fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
        false
    }

    fn parameter_target(&self, _id: u32) -> Option<f32> {
        None
    }

    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        self.node.apply_command(opcode, args)
    }

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.node.state() as u32 as f32),
            1 => Some(self.node.phase_origin_ppq() as f32),
            2 => Some(self.node.relative_ppq() as f32),
            3 => Some(self.node.bar_phase()),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.node.reset();
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        self.node = prev.node;
        true
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct TransportStateFactory(CustomNodeSpec);

impl CustomNodeFactory for TransportStateFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn capabilities(&self) -> NodeCapabilities {
        LIVE_STATE_CAPABILITIES
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(TransportStatePackNode {
            node: TransportState::new(),
            state_buf: vec![0.0; max_frames],
            reset_buf: vec![0.0; max_frames],
        }))
    }
}

pub fn transport_state_factory() -> TransportStateFactory {
    TransportStateFactory(CustomNodeSpec {
        type_id: "manifold/transport-state".into(),
        display_name: "Transport State".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::control("play"),
            CustomPortSpec::control("pause"),
            CustomPortSpec::control("stop"),
        ],
        outputs: vec![
            CustomPortSpec::control("playing"),
            CustomPortSpec::control("state"),
            CustomPortSpec::control("reset"),
        ],
        parameters: vec![],
    })
}

// ---- Record State ----

struct RecordStatePackNode {
    node: RecordState,
    recorded_buf: Vec<f32>,
    take_buf: Vec<f32>,
}

impl CustomNode for RecordStatePackNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames().min(self.recorded_buf.len());
        let record = ctx.input_control(0);
        let stop = ctx.input_control(1);
        if let Some(recording) = ctx.output_control(0) {
            for frame in 0..frames {
                let out = self.node.process_sample(
                    record.map_or(0.0, |s| s[frame]),
                    stop.map_or(0.0, |s| s[frame]),
                );
                recording[frame] = out.recording;
                self.recorded_buf[frame] = out.recorded;
                self.take_buf[frame] = out.take;
            }
        }
        if let Some(recorded) = ctx.output_control(1) {
            recorded[..frames].copy_from_slice(&self.recorded_buf[..frames]);
        }
        if let Some(take) = ctx.output_control(2) {
            take[..frames].copy_from_slice(&self.take_buf[..frames]);
        }
    }

    fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
        false
    }

    fn parameter_target(&self, _id: u32) -> Option<f32> {
        None
    }

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(f32::from(self.node.recording())),
            1 => Some(self.node.recorded() as f32),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.node.reset();
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        self.node = prev.node;
        true
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct RecordStateFactory(CustomNodeSpec);

impl CustomNodeFactory for RecordStateFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn capabilities(&self) -> NodeCapabilities {
        LIVE_STATE_CAPABILITIES
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(RecordStatePackNode {
            node: RecordState::new(),
            recorded_buf: vec![0.0; max_frames],
            take_buf: vec![0.0; max_frames],
        }))
    }
}

pub fn record_state_factory() -> RecordStateFactory {
    RecordStateFactory(CustomNodeSpec {
        type_id: "manifold/record-state".into(),
        display_name: "Record State".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::control("record"),
            CustomPortSpec::control("stop"),
        ],
        outputs: vec![
            CustomPortSpec::control("recording"),
            CustomPortSpec::control("recorded"),
            CustomPortSpec::control("take"),
        ],
        parameters: vec![],
    })
}

// ---- Record Mode Policy ----

struct RecordModePolicyPackNode(RecordModePolicy);

impl CustomNode for RecordModePolicyPackNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let out = self.0.output();
        if let Some(tempo) = ctx.output_control(0) {
            tempo[..frames].fill(out.infers_tempo);
        }
        if let Some(retro) = ctx.output_control(1) {
            retro[..frames].fill(out.retrospective);
        }
        if let Some(forward) = ctx.output_control(2) {
            forward[..frames].fill(out.forward);
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        id == 0 && self.0.set_mode(value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        (id == 0).then(|| self.0.mode() as u32 as f32)
    }
}

pub struct RecordModePolicyFactory(CustomNodeSpec);

impl CustomNodeFactory for RecordModePolicyFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(RecordModePolicyPackNode(RecordModePolicy::new(0))))
    }
}

pub fn record_mode_policy_factory() -> RecordModePolicyFactory {
    RecordModePolicyFactory(CustomNodeSpec {
        type_id: "manifold/record-mode-policy".into(),
        display_name: "Record Mode Policy".into(),
        version: "0.1.0".into(),
        inputs: vec![],
        outputs: vec![
            CustomPortSpec::control("tempo"),
            CustomPortSpec::control("retrospective"),
            CustomPortSpec::control("forward"),
        ],
        parameters: vec![param(0, "mode", 0.0, 3.0, 0.0, true)],
    })
}

// ---- Musical Quantizer ----

struct MusicalQuantizerPackNode {
    node: MusicalQuantizerNode,
    bars_buf: Vec<f32>,
}

impl CustomNode for MusicalQuantizerPackNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames().min(self.bars_buf.len());
        let take = ctx.input_control(0);
        let tempo = ctx.input_control(1);
        if let Some(out_frames) = ctx.output_control(0) {
            for frame in 0..frames {
                let out = self.node.process_sample(
                    take.map_or(0.0, |s| s[frame]),
                    tempo.map_or(0.0, |s| s[frame]),
                );
                out_frames[frame] = out.frames as f32;
                self.bars_buf[frame] = out.bars;
            }
        }
        if let Some(bars) = ctx.output_control(1) {
            bars[..frames].copy_from_slice(&self.bars_buf[..frames]);
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.node.set_parameter(id, value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.node.target_parameter(id)
    }

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.node.last().frames as f32),
            1 => Some(self.node.last().bars),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.node.reset();
    }
}

pub struct MusicalQuantizerFactory(CustomNodeSpec);

impl CustomNodeFactory for MusicalQuantizerFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(MusicalQuantizerPackNode {
            node: MusicalQuantizerNode::new(sr, Division::STRAIGHT),
            bars_buf: vec![0.0; max_frames],
        }))
    }
}

pub fn musical_quantizer_factory() -> MusicalQuantizerFactory {
    MusicalQuantizerFactory(CustomNodeSpec {
        type_id: "manifold/musical-quantizer".into(),
        display_name: "Musical Quantizer".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::control("frames"),
            CustomPortSpec::control("tempo"),
        ],
        outputs: vec![
            CustomPortSpec::control("frames"),
            CustomPortSpec::control("bars"),
        ],
        parameters: vec![
            param(0, "divisions", 1.0, 127.0, 31.0, true),
            param(1, "tempo", 20.0, 300.0, 120.0, false),
        ],
    })
}

// ---- Tempo Inference ----

struct TempoInferencePackNode {
    node: TempoInference,
    bars_buf: Vec<f32>,
}

impl CustomNode for TempoInferencePackNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames().min(self.bars_buf.len());
        let take = ctx.input_control(0);
        if let Some(tempo_out) = ctx.output_control(0) {
            for frame in 0..frames {
                let out = self.node.process_sample(take.map_or(0.0, |s| s[frame]));
                tempo_out[frame] = out.tempo;
                self.bars_buf[frame] = out.bars;
            }
        }
        if let Some(bars) = ctx.output_control(1) {
            bars[..frames].copy_from_slice(&self.bars_buf[..frames]);
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        id == 0 && self.node.set_target_bpm(value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        (id == 0).then(|| self.node.target_bpm())
    }

    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        self.node.apply_command(opcode, args)
    }

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.node.tempo()),
            1 => Some(self.node.last_bars()),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.node.reset();
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        self.node.restore(prev.node.tempo())
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct TempoInferenceFactory(CustomNodeSpec);

impl CustomNodeFactory for TempoInferenceFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn capabilities(&self) -> NodeCapabilities {
        LIVE_STATE_CAPABILITIES
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(TempoInferencePackNode {
            node: TempoInference::new(sr, 120.0),
            bars_buf: vec![0.0; max_frames],
        }))
    }
}

pub fn tempo_inference_factory() -> TempoInferenceFactory {
    TempoInferenceFactory(CustomNodeSpec {
        type_id: "manifold/tempo-inference".into(),
        display_name: "Tempo Inference".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::control("take")],
        outputs: vec![
            CustomPortSpec::control("tempo"),
            CustomPortSpec::control("bars"),
        ],
        parameters: vec![param(0, "targetBpm", 20.0, 300.0, 120.0, false)],
    })
}

// ---- Forward Commit Scheduler ----

struct ForwardCommitSchedulerPackNode {
    node: ForwardCommitSchedulerNode,
    fire_buf: Vec<f32>,
    progress_buf: Vec<f32>,
}

impl CustomNode for ForwardCommitSchedulerPackNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames().min(self.fire_buf.len());
        let arm = ctx.input_control(0);
        let clear = ctx.input_control(1);
        let tempo = ctx.input_control(2);
        if let Some(armed) = ctx.output_control(0) {
            for frame in 0..frames {
                let out = self.node.process_sample(
                    arm.map_or(0.0, |s| s[frame]),
                    clear.map_or(0.0, |s| s[frame]),
                    tempo.map_or(0.0, |s| s[frame]),
                );
                armed[frame] = out.armed;
                self.fire_buf[frame] = out.fire;
                self.progress_buf[frame] = out.progress;
            }
        }
        if let Some(fire) = ctx.output_control(1) {
            fire[..frames].copy_from_slice(&self.fire_buf[..frames]);
        }
        if let Some(progress) = ctx.output_control(2) {
            progress[..frames].copy_from_slice(&self.progress_buf[..frames]);
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        id == 0 && self.node.set_tempo(value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        (id == 0).then(|| self.node.tempo())
    }

    fn meter(&self, band: usize) -> Option<f32> {
        (band == 0).then(|| self.node.scheduler().armed().unwrap_or(0.0))
    }

    fn reset(&mut self) {
        self.node.reset();
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        let tempo = self.node.tempo();
        self.node = prev.node;
        self.node.set_tempo(tempo);
        true
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct ForwardCommitSchedulerFactory(CustomNodeSpec);

impl CustomNodeFactory for ForwardCommitSchedulerFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn capabilities(&self) -> NodeCapabilities {
        LIVE_STATE_CAPABILITIES
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(ForwardCommitSchedulerPackNode {
            node: ForwardCommitSchedulerNode::new(sr),
            fire_buf: vec![0.0; max_frames],
            progress_buf: vec![0.0; max_frames],
        }))
    }
}

pub fn forward_commit_scheduler_factory() -> ForwardCommitSchedulerFactory {
    ForwardCommitSchedulerFactory(CustomNodeSpec {
        type_id: "manifold/forward-commit-scheduler".into(),
        display_name: "Forward Commit Scheduler".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::control("arm"),
            CustomPortSpec::control("clear"),
            CustomPortSpec::control("tempo"),
        ],
        outputs: vec![
            CustomPortSpec::control("armed"),
            CustomPortSpec::control("fire"),
            CustomPortSpec::control("progress"),
        ],
        parameters: vec![param(0, "tempo", 20.0, 300.0, 120.0, false)],
    })
}

pub fn register_all(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register_or_match(loop_capture_factory())?;
    registry.register_or_match(retrospective_capture_factory())?;
    registry.register_or_match(loop_layer_factory())?;
    registry.register_or_match(playback_gate_factory())?;
    registry.register_or_match(transport_state_factory())?;
    registry.register_or_match(record_state_factory())?;
    registry.register_or_match(record_mode_policy_factory())?;
    registry.register_or_match(musical_quantizer_factory())?;
    registry.register_or_match(tempo_inference_factory())?;
    registry.register_or_match(forward_commit_scheduler_factory())?;
    Ok(())
}

#[cfg(all(feature = "module", target_arch = "wasm32"))]
manifold_node::export_node_module!(
    crate::warm::warm(loop_capture_factory),
    crate::warm::warm(retrospective_capture_factory),
    crate::warm::warm(loop_layer_factory),
    crate::warm::warm(playback_gate_factory),
    crate::warm::warm(transport_state_factory),
    crate::warm::warm(record_state_factory),
    crate::warm::warm(record_mode_policy_factory),
    crate::warm::warm(musical_quantizer_factory),
    crate::warm::warm(tempo_inference_factory),
    crate::warm::warm(forward_commit_scheduler_factory),
);

#[cfg(all(feature = "module", not(target_arch = "wasm32")))]
manifold_node::export_node_module!(
    loop_capture_factory,
    retrospective_capture_factory,
    loop_layer_factory,
    playback_gate_factory,
    transport_state_factory,
    record_state_factory,
    record_mode_policy_factory,
    musical_quantizer_factory,
    tempo_inference_factory,
    forward_commit_scheduler_factory
);
