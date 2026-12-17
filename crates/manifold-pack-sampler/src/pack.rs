//! `manifold-node-v1` dynamic pack exports for `manifold-pack-sampler`:
//! `manifold/sample-region` and `manifold/sample-instrument`.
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

use crate::sample_instrument::SampleInstrument;
use crate::sample_region::{SampleRegion, StereoSampleUpload, ValidatedStereo};

pub const CMD_REPLACE_BEGIN: u32 = 1;
pub const CMD_REPLACE_COMMIT: u32 = 2;
pub const CMD_REPLACE_CANCEL: u32 = 3;

fn param(id: u32, name: &str, min: f32, max: f32, default: f32, discrete: bool) -> CustomParamSpec {
    let mut p = CustomParamSpec::float(id, name, name, min, max, default, "");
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
        Ok(Box::new(SampleRegionNode {
            player: SampleRegion::new(sr),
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
            param(0, "speed", 0.25, 2.0, 1.0, false),
            param(1, "loop", 0.0, 1.0, 0.0, true),
            param(2, "reverse", 0.0, 1.0, 0.0, true),
            param(3, "start", 0.0, 1.0, 0.0, false),
            param(4, "length", 0.0, 1.0, 0.0, false),
            param(5, "level", 0.0, 1.0, 1.0, false),
            param(8, "crossfade", 0.0, 0.5, 0.08, false),
            param(9, "unison", 1.0, 8.0, 1.0, true),
            param(10, "detune", 0.0, 100.0, 0.0, false),
            param(11, "spread", 0.0, 1.0, 0.0, false),
        ],
    })
}

// ---- Sample Instrument ----

struct SampleInstrumentNode {
    instrument: SampleInstrument,
    pending_upload: Option<StereoSampleUpload>,
}

impl CustomNode for SampleInstrumentNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some([left, right]) = ctx.output_audio(0) else {
            return;
        };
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
                self.instrument.load_stereo(data.to_vec(), meta[0])
            }
            1 => {
                if meta.len() != 1 {
                    return false;
                }
                self.instrument.publish_stereo(data.to_vec(), meta[0])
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
                self.instrument.publish_validated(validated)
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
        self.instrument.transfer_owned_history(&mut prev.instrument)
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
        Ok(Box::new(SampleInstrumentNode {
            instrument: SampleInstrument::new(sr),
            pending_upload: None,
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
            param(0, "rootNote", 36.0, 84.0, 60.0, false),
            param(1, "level", 0.0, 1.0, 1.0, false),
            param(2, "release", 0.0, 0.5, 0.25, false),
            param(3, "speed", 0.25, 2.0, 1.0, false),
            param(4, "loop", 0.0, 1.0, 0.0, true),
            param(5, "reverse", 0.0, 1.0, 0.0, true),
            param(6, "start", 0.0, 1.0, 0.0, false),
            param(7, "length", 0.0, 1.0, 0.0, false),
            param(8, "playbackLevel", 0.0, 1.0, 1.0, false),
            param(9, "crossfade", 0.0, 0.5, 0.08, false),
            param(10, "attack", 0.0, 0.2, 0.01, false),
            param(11, "unison", 1.0, 4.0, 1.0, false),
            param(12, "detune", 0.0, 100.0, 0.0, false),
            param(13, "spread", 0.0, 1.0, 0.0, false),
        ],
    })
}

pub fn register_all(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register_or_match(sample_region_factory())?;
    registry.register_or_match(sample_instrument_factory())?;
    Ok(())
}

#[cfg(feature = "module")]
manifold_node::export_node_module!(sample_region_factory, sample_instrument_factory);
