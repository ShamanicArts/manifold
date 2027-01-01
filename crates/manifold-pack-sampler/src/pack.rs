//! `manifold-node-v1` dynamic pack exports for `manifold-pack-sampler`:
//! `manifold/sample-region`, `manifold/sample-instrument`, `manifold/sample-slicer`
//! and `manifold/region-selector`.
//!
//! Resource slots (`resource::STEREO_PCM`):
//! - `slot 0`: initial/full stereo PCM load (`meta = [sourceRate]`, `data = interleaved_stereo`)
//! - `slot 1`: live atomic replacement (`meta = [sourceRate]`, `data = interleaved_stereo`)
//! - `slot 2`: bounded replacement chunk (`meta = [startFrame]`, `data = chunk_interleaved_stereo`)
//!
//! Command opcodes:
//! - `1`: begin bounded sample replacement (`args = [frames, sourceRate]`)
//! - `2`: commit bounded sample replacement (`args = []`)
//! - `3`: cancel bounded sample replacement (`args = []`)

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, EventKind, GraphError, NodeCapabilities, NodeRegistry,
    resource,
};

/// `sample-region`: plays an embedded PCM asset, can share another region's
/// asset through `sampleBindings`, and hands its playback state across swaps.
pub const SAMPLE_REGION_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    accepts_pcm_asset: true,
    supports_sample_sharing: true,
    transfers_state: true,
    ..NodeCapabilities::NONE
};

/// `sample-instrument`: polyphonic PCM instrument; held voices survive swaps.
pub const SAMPLE_INSTRUMENT_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    accepts_pcm_asset: true,
    transfers_state: true,
    ..NodeCapabilities::NONE
};

/// `sample-slicer`: multi-slice chopper with choke groups, live cue editing,
/// and onset auto-slicing; shares a single PCM asset and preserves state across swaps.
pub const SAMPLE_SLICER_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    accepts_pcm_asset: true,
    supports_sample_sharing: true,
    transfers_state: true,
    ..NodeCapabilities::NONE
};

pub use crate::region_router::{
    REGION_SELECTOR_CAPABILITIES, RegionSelectorFactory, region_selector_factory,
};
use crate::sample_instrument::SampleInstrument;
use crate::sample_region::{SampleReceipt, SampleRegion, StereoSampleUpload, ValidatedStereo};
use crate::sample_slicer::SampleSlicer;

pub const CMD_REPLACE_BEGIN: u32 = 1;
pub const CMD_REPLACE_COMMIT: u32 = 2;
pub const CMD_REPLACE_CANCEL: u32 = 3;
pub const CMD_REPLACE_COMMIT_LIVE: u32 = 4;
pub const CMD_SLICER_SET_CUTS: u32 = 10;
pub const CMD_SLICER_SET_SLICE: u32 = 11;
pub const CMD_SLICER_AUTO_SLICE: u32 = 12;
pub const CMD_SLICER_EQUAL_SLICES: u32 = 13;
pub const CMD_SLICER_TRIGGER_SLICE: u32 = 14;
pub const CMD_SLICER_SET_SLICE_EXT: u32 = 15;
pub const CMD_SLICER_SET_ALL_SLICES: u32 = 16;

fn param(id: u32, name: &str, min: f32, max: f32, default: f32, discrete: bool) -> CustomParamSpec {
    let mut p = CustomParamSpec::float(id, name, name, min, max, default, "");
    p.discrete = discrete;
    p
}

fn param_labeled(
    id: u32,
    name: &str,
    label: &str,
    min: f32,
    max: f32,
    default: f32,
    discrete: bool,
) -> CustomParamSpec {
    let mut p = CustomParamSpec::float(id, name, label, min, max, default, "");
    p.discrete = discrete;
    p
}

// ---- Sample Region ----

struct SampleRegionNode {
    player: SampleRegion,
    source_rate: f32,
    pending_upload: Option<(StereoSampleUpload, f32)>,
    pos_buf: Vec<f32>,
    play_buf: Vec<f32>,
}

impl CustomNode for SampleRegionNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames().min(self.pos_buf.len());
        let trigger = ctx.input_control(1);
        if let Some([left, right]) = ctx.output_audio(0) {
            for frame in 0..frames {
                if let Some(trig) = trigger {
                    self.player.trigger_edge(trig[frame]);
                }
                let value = self.player.process_sample();
                left[frame] = value[0];
                right[frame] = value[1];
                self.pos_buf[frame] = self.player.meter(0).unwrap_or(0.0);
                self.play_buf[frame] = self.player.meter(1).unwrap_or(0.0);
            }
        }
        if let Some(position) = ctx.output_control(1) {
            position[..frames].copy_from_slice(&self.pos_buf[..frames]);
        }
        if let Some(playing) = ctx.output_control(2) {
            playing[..frames].copy_from_slice(&self.play_buf[..frames]);
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.player.set_parameter(id, value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.player.target_parameter(id)
    }

    fn send_event(&mut self, event: EventKind) {
        self.player.event(event);
    }

    fn meter(&self, band: usize) -> Option<f32> {
        self.player.meter(band)
    }

    fn reset(&mut self) {
        self.player.reset();
    }

    fn tail_samples(&self) -> Option<u32> {
        None
    }

    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if kind != resource::STEREO_PCM {
            return false;
        }
        match slot {
            0 => {
                if meta.len() != 1 {
                    return false;
                }
                let ok = self.player.load_stereo(data.to_vec(), meta[0]);
                if ok {
                    self.source_rate = meta[0];
                }
                ok
            }
            1 => {
                if meta.len() != 1 {
                    return false;
                }
                let Some(validated) = ValidatedStereo::from_stereo(data.to_vec(), meta[0]) else {
                    return false;
                };
                drop(self.player.replace_prepared(&validated.prepare()));
                self.source_rate = meta[0];
                true
            }
            2 => {
                if meta.len() != 1
                    || !data.len().is_multiple_of(2)
                    || !meta[0].is_finite()
                    || meta[0] < 0.0
                {
                    return false;
                }
                let Some((upload, _)) = self.pending_upload.as_mut() else {
                    return false;
                };
                let start_frame = meta[0].round() as usize;
                let count = data.len() / 2;
                if !upload.prepare_next(start_frame, count) {
                    return false;
                }
                let dst = &mut upload.samples_mut()[start_frame * 2..(start_frame + count) * 2];
                dst.copy_from_slice(data);
                upload.validate_next(start_frame, count)
            }
            _ => false,
        }
    }

    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        match opcode {
            CMD_REPLACE_BEGIN => {
                if self.pending_upload.is_some()
                    || args.len() != 2
                    || !args[0].is_finite()
                    || args[0] <= 0.0
                    || !args[1].is_finite()
                {
                    return false;
                }
                let Some(upload) = StereoSampleUpload::new(args[0].round() as usize, args[1])
                else {
                    return false;
                };
                self.pending_upload = Some((upload, args[1]));
                true
            }
            CMD_REPLACE_COMMIT => {
                if !args.is_empty()
                    || !self
                        .pending_upload
                        .as_ref()
                        .is_some_and(|(upload, _)| upload.is_complete())
                {
                    return false;
                }
                let Some((upload, rate)) = self.pending_upload.take() else {
                    return false;
                };
                let Some(validated) = upload.finish() else {
                    return false;
                };
                drop(self.player.replace_prepared(&validated.prepare()));
                self.source_rate = rate;
                true
            }
            CMD_REPLACE_CANCEL => {
                if !args.is_empty() {
                    return false;
                }
                self.pending_upload.take();
                true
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
        if slot != 0 || kind != resource::STEREO_PCM {
            return None;
        }
        let total_frames = self.player.sample_frames();
        if total_frames == 0 {
            return None;
        }
        if meta_out.is_empty() && data_out.is_empty() {
            return Some((1, total_frames * 2));
        }
        let max_frames = data_out.len() / 2;
        let copied = self
            .player
            .copy_stereo_interleaved(offset as usize, &mut data_out[..max_frames * 2]);
        let meta_len = if !meta_out.is_empty() {
            meta_out[0] = self.source_rate;
            1
        } else {
            0
        };
        Some((meta_len, copied * 2))
    }

    fn share_resource_with(&self, slot: u32, target: &mut dyn CustomNode) -> bool {
        if slot != 0 {
            return false;
        }
        let Some(prepared) = self.player.prepared_source() else {
            return false;
        };
        let Some(target) = target.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        // Each region keeps its own cursor; the retired source drops here, off `process`.
        drop(target.player.replace_prepared(&prepared));
        target.source_rate = self.source_rate;
        true
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        let ok = self.player.transfer_owned_history(&mut prev.player);
        if ok {
            self.source_rate = prev.source_rate;
        }
        ok
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct SampleRegionFactory(CustomNodeSpec);

impl CustomNodeFactory for SampleRegionFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn capabilities(&self) -> NodeCapabilities {
        SAMPLE_REGION_CAPABILITIES
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let mut player = SampleRegion::new(sr);
        player.set_parameter(8, 0.08);
        Ok(Box::new(SampleRegionNode {
            player,
            source_rate: sr,
            pending_upload: None,
            pos_buf: vec![0.0; max_frames],
            play_buf: vec![0.0; max_frames],
        }))
    }
}

pub fn sample_region_factory() -> SampleRegionFactory {
    SampleRegionFactory(CustomNodeSpec {
        type_id: "manifold/sample-region".into(),
        display_name: "Sample Region".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::midi("midi"),
            CustomPortSpec::control("trigger"),
        ],
        outputs: vec![
            CustomPortSpec::audio("out"),
            CustomPortSpec::control("position"),
            CustomPortSpec::control("playing"),
        ],
        parameters: vec![
            param(0, "speed", 0.0625, 16.0, 1.0, false),
            param(1, "reverse", 0.0, 1.0, 0.0, true),
            param(2, "oneShot", 0.0, 1.0, 0.0, true),
            param(3, "playStart", 0.0, 1.0, 0.0, false),
            param(4, "loopStart", 0.0, 1.0, 0.0, false),
            param(5, "loopEnd", 0.0, 1.0, 1.0, false),
            param(8, "crossfade", 0.0, 0.5, 0.08, false),
            param(9, "unison", 1.0, 8.0, 1.0, true),
            param(10, "detune", 0.0, 100.0, 0.0, false),
            param(11, "spread", 0.0, 1.0, 0.0, false),
            param_labeled(12, "pingPong", "Ping-Pong", 0.0, 1.0, 0.0, true),
        ],
    })
}

// ---- Sample Instrument ----

struct SampleInstrumentNode {
    instrument: SampleInstrument,
    pending_upload: Option<StereoSampleUpload>,
    receipt: SampleReceipt,
    receipt_version: u32,
}

impl CustomNode for SampleInstrumentNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some([left, right]) = ctx.output_audio(0) else {
            return;
        };
        if !self.instrument.has_active_voices() {
            left[..frames].fill(0.0);
            right[..frames].fill(0.0);
            return;
        }
        for frame in 0..frames {
            let value = self.instrument.process_sample();
            left[frame] = value[0];
            right[frame] = value[1];
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.instrument.set_parameter(id, value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.instrument.target_parameter(id)
    }

    fn send_event(&mut self, event: EventKind) {
        self.instrument.event(event);
    }

    fn meter(&self, band: usize) -> Option<f32> {
        self.instrument.meter(band)
    }

    fn reset(&mut self) {
        self.instrument.reset();
    }

    fn tail_samples(&self) -> Option<u32> {
        None
    }

    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if kind != resource::STEREO_PCM {
            return false;
        }
        match slot {
            0 => {
                if meta.len() != 1 {
                    return false;
                }
                let ok = self.instrument.load_stereo(data.to_vec(), meta[0]);
                if ok {
                    self.receipt_version = self.receipt_version.wrapping_add(1).max(1);
                    self.receipt =
                        SampleReceipt::from_stereo(self.receipt_version, slot, data, meta[0]);
                }
                ok
            }
            1 => {
                if meta.len() != 1 {
                    return false;
                }
                let ok = self.instrument.publish_stereo(data.to_vec(), meta[0]);
                if ok {
                    self.receipt_version = self.receipt_version.wrapping_add(1).max(1);
                    self.receipt =
                        SampleReceipt::from_stereo(self.receipt_version, slot, data, meta[0]);
                }
                ok
            }
            2 => {
                if meta.len() != 1
                    || !data.len().is_multiple_of(2)
                    || !meta[0].is_finite()
                    || meta[0] < 0.0
                {
                    return false;
                }
                let Some(upload) = self.pending_upload.as_mut() else {
                    return false;
                };
                let start_frame = meta[0].round() as usize;
                let count = data.len() / 2;
                if !upload.prepare_next(start_frame, count) {
                    return false;
                }
                let dst = &mut upload.samples_mut()[start_frame * 2..(start_frame + count) * 2];
                dst.copy_from_slice(data);
                upload.validate_next(start_frame, count)
            }
            3 => {
                if meta.len() != 1 {
                    return false;
                }
                let ok = self.instrument.publish_stereo_live(data.to_vec(), meta[0]);
                if ok {
                    self.receipt_version = self.receipt_version.wrapping_add(1).max(1);
                    self.receipt =
                        SampleReceipt::from_stereo(self.receipt_version, slot, data, meta[0]);
                }
                ok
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
        if slot == 0 && kind == resource::OPAQUE_STATE {
            return self.receipt.export_opaque(offset, meta_out, data_out);
        }
        None
    }

    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        match opcode {
            CMD_REPLACE_BEGIN => {
                if self.pending_upload.is_some()
                    || args.len() != 2
                    || !args[0].is_finite()
                    || args[0] <= 0.0
                    || !args[1].is_finite()
                {
                    return false;
                }
                let Some(upload) = StereoSampleUpload::new(args[0].round() as usize, args[1])
                else {
                    return false;
                };
                self.pending_upload = Some(upload);
                true
            }
            CMD_REPLACE_COMMIT => {
                if !args.is_empty()
                    || !self
                        .pending_upload
                        .as_ref()
                        .is_some_and(StereoSampleUpload::is_complete)
                {
                    return false;
                }
                let Some(upload) = self.pending_upload.take() else {
                    return false;
                };
                let Some(validated) = upload.finish() else {
                    return false;
                };
                let next_version = self.receipt_version.wrapping_add(1).max(1);
                let next_receipt = SampleReceipt::from_stereo(
                    next_version,
                    1,
                    validated.stereo(),
                    validated.source_rate(),
                );
                let ok = self.instrument.publish_validated(validated);
                if ok {
                    self.receipt_version = next_version;
                    self.receipt = next_receipt;
                }
                ok
            }
            CMD_REPLACE_COMMIT_LIVE => {
                if !args.is_empty()
                    || !self
                        .pending_upload
                        .as_ref()
                        .is_some_and(StereoSampleUpload::is_complete)
                {
                    return false;
                }
                let Some(upload) = self.pending_upload.take() else {
                    return false;
                };
                let Some(validated) = upload.finish() else {
                    return false;
                };
                let next_version = self.receipt_version.wrapping_add(1).max(1);
                let next_receipt = SampleReceipt::from_stereo(
                    next_version,
                    3,
                    validated.stereo(),
                    validated.source_rate(),
                );
                let ok = self.instrument.publish_validated_live(validated);
                if ok {
                    self.receipt_version = next_version;
                    self.receipt = next_receipt;
                }
                ok
            }
            CMD_REPLACE_CANCEL => {
                if !args.is_empty() {
                    return false;
                }
                self.pending_upload.take();
                true
            }
            _ => false,
        }
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        let ok = self.instrument.transfer_owned_history(&mut prev.instrument);
        if ok {
            self.receipt = prev.receipt.clone();
            self.receipt_version = prev.receipt_version;
        }
        ok
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct SampleInstrumentFactory(CustomNodeSpec);

impl CustomNodeFactory for SampleInstrumentFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn capabilities(&self) -> NodeCapabilities {
        SAMPLE_INSTRUMENT_CAPABILITIES
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let mut instrument = SampleInstrument::new(sr);
        instrument.set_parameter(9, 0.08);
        Ok(Box::new(SampleInstrumentNode {
            instrument,
            pending_upload: None,
            receipt: SampleReceipt::default(),
            receipt_version: 0,
        }))
    }
}

pub fn sample_instrument_factory() -> SampleInstrumentFactory {
    SampleInstrumentFactory(CustomNodeSpec {
        type_id: "manifold/sample-instrument".into(),
        display_name: "Sample Instrument".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::midi("midi")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param_labeled(0, "rootNote", "Root Note", 0.0, 127.0, 60.0, false),
            param_labeled(1, "keyTracking", "Key Tracking", 0.0, 1.0, 1.0, false),
            param_labeled(2, "level", "Level", 0.0, 1.0, 0.25, false),
            param_labeled(3, "speed", "Speed", 0.0, 8.0, 1.0, false),
            param_labeled(4, "reverse", "Reverse", 0.0, 1.0, 0.0, true),
            param_labeled(5, "oneShot", "One Shot", 0.0, 1.0, 0.0, true),
            param_labeled(6, "playStart", "Play Start", 0.0, 1.0, 0.0, false),
            param_labeled(7, "loopStart", "Loop Start", 0.0, 1.0, 0.0, false),
            param_labeled(8, "loopEnd", "Loop End", 0.0, 1.0, 1.0, false),
            param_labeled(9, "crossfade", "Crossfade", 0.0, 0.5, 0.08, false),
            param_labeled(10, "release", "Release", 0.0, 1.0, 0.01, false),
            param_labeled(11, "unison", "Unison", 1.0, 4.0, 1.0, false),
            param_labeled(12, "detune", "Detune", 0.0, 100.0, 0.0, false),
            param_labeled(13, "spread", "Spread", 0.0, 1.0, 0.0, false),
            param_labeled(14, "pingPong", "Ping-Pong", 0.0, 1.0, 0.0, true),
        ],
    })
}

// ---- Sample Slicer ----

struct SampleSlicerNode {
    slicer: SampleSlicer,
    pending_upload: Option<(StereoSampleUpload, f32)>,
    pos_buf: Vec<f32>,
    slice_buf: Vec<f32>,
    crossings: [Vec<f32>; 4],
}

impl CustomNode for SampleSlicerNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames().min(self.pos_buf.len());
        if !self.slicer.has_active_voices() {
            self.slicer.advance_idle_block(frames);
            if let Some([left, right]) = ctx.output_audio(0) {
                left[..frames].fill(0.0);
                right[..frames].fill(0.0);
            }
            if let Some(position) = ctx.output_control(1) {
                position[..frames].fill(self.slicer.meter(0).unwrap_or(0.0));
            }
            if let Some(active_slice) = ctx.output_control(2) {
                active_slice[..frames].fill(-1.0);
            }
            for lane in 0..self.crossings.len() {
                if let Some(out) = ctx.output_control(3 + lane) {
                    out[..frames].fill(0.0);
                }
            }
            return;
        }
        let speed_cv = ctx.input_control(1);
        if let Some([left, right]) = ctx.output_audio(0) {
            for frame in 0..frames {
                let cv = speed_cv.map(|buf| buf[frame]);
                let (value, boundaries) = self.slicer.process_sample_with_boundaries(cv);
                for (buffer, count) in self.crossings.iter_mut().zip(boundaries.lanes()) {
                    buffer[frame] = count;
                }
                left[frame] = value[0];
                right[frame] = value[1];
                self.pos_buf[frame] = self.slicer.meter(0).unwrap_or(0.0);
                self.slice_buf[frame] = self.slicer.meter(1).unwrap_or(-1.0);
            }
        }
        if let Some(position) = ctx.output_control(1) {
            position[..frames].copy_from_slice(&self.pos_buf[..frames]);
        }
        if let Some(active_slice) = ctx.output_control(2) {
            active_slice[..frames].copy_from_slice(&self.slice_buf[..frames]);
        }
        for (lane, buffer) in self.crossings.iter().enumerate() {
            if let Some(out) = ctx.output_control(3 + lane) {
                out[..frames].copy_from_slice(&buffer[..frames]);
            }
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.slicer.set_parameter(id, value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.slicer.target_parameter(id)
    }

    fn send_event(&mut self, event: EventKind) {
        self.slicer.event(event);
    }

    fn meter(&self, band: usize) -> Option<f32> {
        self.slicer.meter(band)
    }

    fn reset(&mut self) {
        self.slicer.reset();
    }

    fn tail_samples(&self) -> Option<u32> {
        None
    }

    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if kind != resource::STEREO_PCM {
            return false;
        }
        match slot {
            0 => {
                if meta.len() != 1 {
                    return false;
                }
                self.slicer.load_stereo(data.to_vec(), meta[0])
            }
            1 => {
                if meta.len() != 1 {
                    return false;
                }
                let Some(validated) = ValidatedStereo::from_stereo(data.to_vec(), meta[0]) else {
                    return false;
                };
                drop(self.slicer.replace_prepared(&validated.prepare()));
                true
            }
            2 => {
                if meta.len() != 1
                    || !data.len().is_multiple_of(2)
                    || !meta[0].is_finite()
                    || meta[0] < 0.0
                {
                    return false;
                }
                let Some((upload, _)) = self.pending_upload.as_mut() else {
                    return false;
                };
                let start_frame = meta[0].round() as usize;
                let count = data.len() / 2;
                if !upload.prepare_next(start_frame, count) {
                    return false;
                }
                let dst = &mut upload.samples_mut()[start_frame * 2..(start_frame + count) * 2];
                dst.copy_from_slice(data);
                upload.validate_next(start_frame, count)
            }
            _ => false,
        }
    }

    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        match opcode {
            CMD_REPLACE_BEGIN => {
                if self.pending_upload.is_some()
                    || args.len() != 2
                    || !args[0].is_finite()
                    || args[0] <= 0.0
                    || !args[1].is_finite()
                {
                    return false;
                }
                let Some(upload) = StereoSampleUpload::new(args[0].round() as usize, args[1])
                else {
                    return false;
                };
                self.pending_upload = Some((upload, args[1]));
                true
            }
            CMD_REPLACE_COMMIT => {
                if !args.is_empty()
                    || !self
                        .pending_upload
                        .as_ref()
                        .is_some_and(|(upload, _)| upload.is_complete())
                {
                    return false;
                }
                let Some((upload, _rate)) = self.pending_upload.take() else {
                    return false;
                };
                let Some(validated) = upload.finish() else {
                    return false;
                };
                drop(self.slicer.replace_prepared(&validated.prepare()));
                true
            }
            CMD_REPLACE_CANCEL => {
                if !args.is_empty() {
                    return false;
                }
                self.pending_upload.take();
                true
            }
            CMD_SLICER_SET_CUTS => self.slicer.set_cuts(args),
            CMD_SLICER_SET_SLICE => {
                if args.len() < 3 || !args[0].is_finite() || args[0] < 0.0 {
                    return false;
                }
                let index = args[0].round() as usize;
                let prev = self.slicer.slice(index).unwrap_or_default();
                let start = args[1];
                let end = args[2];
                let reverse = args
                    .get(3)
                    .copied()
                    .unwrap_or(if prev.reverse { 1.0 } else { 0.0 })
                    >= 0.5;
                let gain = args.get(4).copied().unwrap_or(prev.gain);
                let pitch = args.get(5).copied().unwrap_or(prev.pitch_semitones);
                let choke_group = args
                    .get(6)
                    .copied()
                    .unwrap_or(f32::from(prev.choke_group))
                    .round()
                    .clamp(0.0, 8.0) as u8;
                self.slicer.set_slice(
                    index,
                    crate::sample_slicer::SliceDef {
                        start,
                        end,
                        reverse,
                        gain,
                        pitch_semitones: pitch,
                        choke_group,
                        ..prev
                    },
                )
            }
            CMD_SLICER_SET_SLICE_EXT => {
                if args.len() < 11 || !args[0].is_finite() || args[0] < 0.0 {
                    return false;
                }
                let index = args[0].round() as usize;
                self.slicer.set_slice(
                    index,
                    crate::sample_slicer::SliceDef {
                        start: args[1],
                        end: args[2],
                        reverse: args[3] >= 0.5,
                        gain: args[4],
                        pitch_semitones: args[5],
                        choke_group: args[6].round().clamp(0.0, 8.0) as u8,
                        filter: args[7],
                        attack_ms: args[8],
                        release_ms: args[9],
                        stretch: args[10],
                    },
                )
            }
            CMD_SLICER_SET_ALL_SLICES => {
                if args.len() < 6 {
                    return false;
                }
                self.slicer
                    .set_all_slices_sculpt(args[0], args[1], args[2], args[3], args[4], args[5])
            }
            CMD_SLICER_AUTO_SLICE => {
                let count = args
                    .first()
                    .copied()
                    .unwrap_or(self.slicer.slice_count() as f32)
                    .round()
                    .clamp(1.0, crate::sample_slicer::MAX_SLICES as f32)
                    as usize;
                let sensitivity = args.get(1).copied().unwrap_or(0.65);
                self.slicer.auto_slice(count, sensitivity)
            }
            CMD_SLICER_EQUAL_SLICES => {
                let count = args
                    .first()
                    .copied()
                    .unwrap_or(self.slicer.slice_count() as f32)
                    .round()
                    .clamp(1.0, crate::sample_slicer::MAX_SLICES as f32)
                    as usize;
                self.slicer.set_equal_slices(count)
            }
            CMD_SLICER_TRIGGER_SLICE => {
                if args.is_empty() || !args[0].is_finite() || args[0] < 0.0 {
                    return false;
                }
                let slice_idx = args[0].round() as usize;
                let velocity = args.get(1).copied().unwrap_or(1.0);
                let reverse = args.get(2).copied().unwrap_or(0.0) >= 0.5;
                self.slicer.trigger_slice(slice_idx, velocity, reverse)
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
        if slot != 0 || kind != resource::STEREO_PCM {
            return None;
        }
        let total_frames = self.slicer.sample_frames();
        if total_frames == 0 {
            return None;
        }
        if meta_out.is_empty() && data_out.is_empty() {
            return Some((1, total_frames * 2));
        }
        let max_frames = data_out.len() / 2;
        let copied = self
            .slicer
            .copy_stereo_interleaved(offset as usize, &mut data_out[..max_frames * 2]);
        let meta_len = if !meta_out.is_empty() {
            meta_out[0] = self.slicer.source_rate();
            1
        } else {
            0
        };
        Some((meta_len, copied * 2))
    }

    fn share_resource_with(&self, slot: u32, target: &mut dyn CustomNode) -> bool {
        if slot != 0 {
            return false;
        }
        let Some(prepared) = self.slicer.prepared_source() else {
            return false;
        };
        let Some(target) = target.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        drop(target.slicer.replace_prepared(&prepared));
        true
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        self.slicer.transfer_owned_history(&mut prev.slicer)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct SampleSlicerFactory(CustomNodeSpec);

impl CustomNodeFactory for SampleSlicerFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn capabilities(&self) -> NodeCapabilities {
        SAMPLE_SLICER_CAPABILITIES
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(SampleSlicerNode {
            slicer: SampleSlicer::new(sr),
            pending_upload: None,
            pos_buf: vec![0.0; max_frames],
            slice_buf: vec![-1.0; max_frames],
            crossings: std::array::from_fn(|_| vec![0.0; max_frames]),
        }))
    }
}

pub fn sample_slicer_factory() -> SampleSlicerFactory {
    SampleSlicerFactory(CustomNodeSpec {
        type_id: "manifold/sample-slicer".into(),
        display_name: "Sample Slicer".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::midi("midi"),
            CustomPortSpec::control("speed"),
        ],
        outputs: vec![
            CustomPortSpec::audio("out"),
            CustomPortSpec::control("position"),
            CustomPortSpec::control("active-slice"),
            CustomPortSpec::control("end-forward"),
            CustomPortSpec::control("end-reverse"),
            CustomPortSpec::control("wrap-forward"),
            CustomPortSpec::control("wrap-reverse"),
        ],
        parameters: vec![
            param(0, "speed", 0.125, 4.0, 1.0, false),
            param(1, "pitchSemitones", -24.0, 24.0, 0.0, false),
            param(2, "reverse", 0.0, 1.0, 0.0, true),
            param(3, "choke", 0.0, 1.0, 1.0, true),
            param(4, "oneShot", 0.0, 1.0, 1.0, true),
            param(5, "sliceCount", 1.0, 32.0, 16.0, true),
            param(6, "baseNote", 0.0, 96.0, 60.0, true),
            param(7, "attackMs", 0.2, 150.0, 1.5, false),
            param(8, "releaseMs", 1.0, 400.0, 6.0, false),
            param(9, "gain", 0.0, 2.0, 1.0, false),
            param(10, "loopSlice", 0.0, 1.0, 0.0, true),
            param(11, "playStart", 0.0, 0.95, 0.0, false),
            param(12, "scratchVelocity", -3.0, 3.0, 1.0, false),
            param(13, "scratchEngage", 0.0, 1.0, 0.0, true),
            param(14, "stretch", 0.25, 2.0, 1.0, false),
            param(15, "stretchMode", 0.0, 4.0, 0.0, true),
        ],
    })
}

pub fn register_all(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register_or_match(sample_region_factory())?;
    registry.register_or_match(sample_instrument_factory())?;
    registry.register_or_match(sample_slicer_factory())?;
    registry.register_or_match(region_selector_factory())?;
    Ok(())
}

#[cfg(all(feature = "module", target_arch = "wasm32"))]
manifold_node::export_node_module!(
    crate::warm::warm(sample_region_factory),
    crate::warm::warm(sample_instrument_factory),
    crate::warm::warm(sample_slicer_factory),
    crate::warm::warm(region_selector_factory),
);

#[cfg(all(feature = "module", not(target_arch = "wasm32")))]
manifold_node::export_node_module!(
    sample_region_factory,
    sample_instrument_factory,
    sample_slicer_factory,
    region_selector_factory
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slicer_replaces_loaded_pcm_without_affecting_another_instance() {
        let prepare = || {
            sample_slicer_factory()
                .prepare(&CustomNodeConfig::default(), 48_000.0, 128)
                .unwrap()
        };
        let mut first = prepare();
        let mut second = prepare();
        for node in [&mut first, &mut second] {
            assert!(node.receive_resource(0, resource::STEREO_PCM, &[48_000.0], &[0.25; 512]));
        }
        assert!(first.receive_resource(0, resource::STEREO_PCM, &[44_100.0], &[-0.5; 512]));
        for (node, rate, value) in [(first, 44_100.0, -0.5), (second, 48_000.0, 0.25)] {
            let mut meta = [0.0];
            let mut pcm = [0.0; 512];
            assert_eq!(
                node.export_resource(0, resource::STEREO_PCM, 0, &mut meta, &mut pcm),
                Some((1, pcm.len()))
            );
            assert_eq!(meta, [rate]);
            assert_eq!(pcm, [value; 512]);
        }
    }

    #[test]
    fn prepared_sampler_nodes_match_spec_defaults() {
        let region_factory = sample_region_factory();
        let region = region_factory
            .prepare(&CustomNodeConfig::default(), 48_000.0, 128)
            .unwrap();
        for p in &region_factory.spec().parameters {
            assert_eq!(
                region.parameter_target(p.id),
                Some(p.default),
                "sample-region param {} ({}) mismatch",
                p.id,
                p.name
            );
        }
        let speed_spec = region_factory
            .spec()
            .parameters
            .iter()
            .find(|p| p.id == 0)
            .unwrap();
        assert_eq!(
            (speed_spec.min, speed_spec.max, speed_spec.default),
            (0.0625, 16.0, 1.0)
        );
        let pp_spec = region_factory
            .spec()
            .parameters
            .iter()
            .find(|p| p.id == 12)
            .unwrap();
        assert_eq!(pp_spec.name, "pingPong");
        assert_eq!(pp_spec.label, "Ping-Pong");
        assert!(pp_spec.discrete);
        assert_eq!((pp_spec.min, pp_spec.max, pp_spec.default), (0.0, 1.0, 0.0));

        let inst_factory = sample_instrument_factory();
        let inst = inst_factory
            .prepare(&CustomNodeConfig::default(), 48_000.0, 128)
            .unwrap();
        for p in &inst_factory.spec().parameters {
            assert_eq!(
                inst.parameter_target(p.id),
                Some(p.default),
                "sample-instrument param {} ({}) mismatch",
                p.id,
                p.name
            );
        }
    }

    #[test]
    fn sample_instrument_live_publish_exports_zero_alloc_receipt_with_slot_and_peaks() {
        let inst_factory = sample_instrument_factory();
        let mut inst = inst_factory
            .prepare(&CustomNodeConfig::default(), 48_000.0, 128)
            .unwrap();
        // Before any upload, receipt is absent.
        assert!(
            inst.export_resource(0, resource::OPAQUE_STATE, 0, &mut [], &mut [])
                .is_none()
        );

        // Publish 128 stereo frames via slot 3 (publish_stereo_live): first half L=0.25/R=0.1, second half L=0.9/R=0.6
        let mut pcm = vec![0.0_f32; 128 * 2];
        for frame in 0..128 {
            if frame < 64 {
                pcm[frame * 2] = 0.25;
                pcm[frame * 2 + 1] = -0.1;
            } else {
                pcm[frame * 2] = -0.9;
                pcm[frame * 2 + 1] = 0.6;
            }
        }
        assert!(inst.receive_resource(3, resource::STEREO_PCM, &[48_000.0], &pcm));

        let size = inst
            .export_resource(0, resource::OPAQUE_STATE, 0, &mut [], &mut [])
            .expect("receipt available");
        assert_eq!(size, (7, 64));

        let mut meta = [0.0_f32; 7];
        let mut peaks = [0.0_f32; 64];
        let got = inst
            .export_resource(0, resource::OPAQUE_STATE, 0, &mut meta, &mut peaks)
            .unwrap();
        assert_eq!(got, (7, 64));
        assert_eq!(meta[0], 1.0, "version=1");
        assert_eq!(meta[1], 3.0, "slotId=3 (live publish)");
        assert_eq!(meta[2], 128.0, "frames=128");
        assert_eq!(meta[3], 48_000.0, "sampleRate");
        assert!((meta[4] - 0.9).abs() < 1e-6, "peakL");
        assert!((meta[5] - 0.6).abs() < 1e-6, "peakR");
        assert_eq!(meta[6], 64.0, "bins");
        assert!((peaks[0] - 0.25).abs() < 1e-6);
        assert!((peaks[63] - 0.9).abs() < 1e-6);
    }
}
