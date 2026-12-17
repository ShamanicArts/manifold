//! `manifold-node-v1` dynamic pack wrapping [`MainVoiceBank`] (`manifold/main-voice-bank`).
//!
//! All state uploads (stereo PCM, additive partial targets, prepared temporal
//! targets, raw temporal frames) and commands (clear temporal, set temporal speed)
//! cross the generic `manifold-node-v1` resource/command port — zero bespoke
//! `manifold_main_*` exports in core `manifold.wasm`.

pub mod voice_bank;

use std::sync::Arc;

use manifold_core::graph::NodeKind;
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, EventKind, GraphError, NodeCapabilities, NodeRegistry,
    resource,
};
use manifold_pack_spectral::sine_bank::{MAX_PARTIALS, Partial, PartialSet};
use manifold_pack_spectral::spectral_targets::{AddFlavor, MorphRecipe, SpectralShape};
use manifold_pack_spectral::temporal_partials::{MAX_TEMPORAL_FRAMES, TemporalFrame};

/// `main-voice-bank`: sample source PCM asset plus two partial-set targets
/// (0 = wave set, 1 = source set).
pub const MAIN_VOICE_BANK_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    accepts_pcm_asset: true,
    partial_target_slots: 2,
    transfers_state: true,
    ..NodeCapabilities::NONE
};
use voice_bank::{MAX_MAIN_TEMPORAL_TARGETS, MainTemporalRecipe, MainVoiceBank};

/// Command opcodes accepted by `manifold/main-voice-bank`:
/// - `1`: clear temporal source targets (no args)
/// - `2`: set temporal playback speed (`args = [speed]`)
pub const CMD_CLEAR_TEMPORAL: u32 = 1;
pub const CMD_SET_TEMPORAL_SPEED: u32 = 2;

fn param(id: u32, name: &str, min: f32, max: f32, default: f32, discrete: bool) -> CustomParamSpec {
    let mut p = CustomParamSpec::float(id, name, name, min, max, default, "");
    p.discrete = discrete;
    p
}

struct MainVoiceBankNode(Box<MainVoiceBank>);

impl CustomNode for MainVoiceBankNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar(output);
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }

    fn send_event(&mut self, event: EventKind) {
        self.0.event(event);
    }

    fn meter(&self, band: usize) -> Option<f32> {
        self.0.meter(band)
    }

    fn reset(&mut self) {
        self.0.reset_processing();
    }

    fn tail_samples(&self) -> Option<u32> {
        None
    }

    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        match kind {
            resource::STEREO_PCM => {
                if slot != 0 || meta.len() != 1 {
                    return false;
                }
                self.0.load_stereo(data.to_vec(), meta[0])
            }
            resource::PARTIAL_SET => {
                if meta.is_empty()
                    || !meta[0].is_finite()
                    || meta[0] <= 0.0
                    || !data.len().is_multiple_of(4)
                {
                    return false;
                }
                let count = data.len() / 4;
                if count > MAX_PARTIALS {
                    return false;
                }
                let mut set = PartialSet {
                    fundamental: meta[0],
                    count,
                    partials: [Partial::default(); MAX_PARTIALS],
                };
                for i in 0..count {
                    set.partials[i] = Partial {
                        frequency: data[i * 4],
                        amplitude: data[i * 4 + 1],
                        phase: data[i * 4 + 2],
                        decay_rate: data[i * 4 + 3],
                    };
                }
                if !set.validate() {
                    return false;
                }
                self.0.load_partials(slot, set)
            }
            resource::TEMPORAL_FRAMES => {
                if slot != 0 || meta.is_empty() {
                    return false;
                }
                let frame_count = meta[0].round() as usize;
                let stride = 2 + MAX_PARTIALS * 4;
                if !(2..=MAX_MAIN_TEMPORAL_TARGETS).contains(&frame_count)
                    || data.len() != frame_count * stride
                {
                    return false;
                }
                let mut targets = Vec::with_capacity(frame_count);
                for frame in data.chunks_exact(stride) {
                    let count = frame[0];
                    if !count.is_finite()
                        || count.fract() != 0.0
                        || !(0.0..=MAX_PARTIALS as f32).contains(&count)
                    {
                        return false;
                    }
                    let mut set = PartialSet {
                        fundamental: frame[1],
                        count: count as usize,
                        ..PartialSet::default()
                    };
                    for (idx, p) in frame[2..2 + set.count * 4]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .enumerate()
                    {
                        set.partials[idx] = Partial {
                            frequency: p[0],
                            amplitude: p[1],
                            phase: p[2],
                            decay_rate: p[3],
                        };
                    }
                    if !set.validate() {
                        return false;
                    }
                    targets.push(set);
                }
                self.0.load_temporal_source_targets(targets)
            }
            resource::TEMPORAL_RAW_FRAMES => {
                // meta = [frame_count, ...10 recipe floats], data = packed raw frames (1 + frames * (3 + 128))
                if slot != 0 || meta.len() != 11 {
                    return false;
                }
                let count = meta[0].round() as usize;
                let stride = 3 + MAX_PARTIALS * 4;
                if !(2..=MAX_TEMPORAL_FRAMES).contains(&count)
                    || data.len() != 1 + count * stride
                    || data[0] != count as f32
                {
                    return false;
                }
                let controls = &meta[1..11];
                if controls.iter().any(|v| !v.is_finite())
                    || controls[3].fract() != 0.0
                    || controls[4].fract() != 0.0
                    || controls[5].fract() != 0.0
                    || controls[9].fract() != 0.0
                    || !(0.0..=1.0).contains(&controls[4])
                    || !(0.0..=2.0).contains(&controls[3])
                    || !(0.0..=7.0).contains(&controls[5])
                    || !(0.0..=2.0).contains(&controls[9])
                {
                    return false;
                }
                let mut frames = Vec::with_capacity(count);
                for packed in data[1..].chunks_exact(stride) {
                    let active = packed[2];
                    if !active.is_finite()
                        || active.fract() != 0.0
                        || !(0.0..=MAX_PARTIALS as f32).contains(&active)
                    {
                        return false;
                    }
                    let mut partials = PartialSet {
                        fundamental: packed[1],
                        count: active as usize,
                        ..PartialSet::default()
                    };
                    for (idx, fields) in packed[3..3 + partials.count * 4]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .enumerate()
                    {
                        partials.partials[idx] = Partial {
                            frequency: fields[0],
                            amplitude: fields[1],
                            phase: fields[2],
                            decay_rate: fields[3],
                        };
                    }
                    frames.push(TemporalFrame {
                        position: packed[0],
                        source_start: 0,
                        rms: 0.0,
                        brightness: 0.0,
                        partials,
                    });
                }
                let recipe = MainTemporalRecipe {
                    smooth: controls[0],
                    contrast: controls[1],
                    shape: SpectralShape {
                        stretch: controls[2],
                        tilt_mode: controls[3] as u8,
                    },
                    add_flavor: if controls[4] >= 0.5 {
                        AddFlavor::Driven {
                            waveform: controls[5] as u8,
                            pulse_width: controls[6],
                        }
                    } else {
                        AddFlavor::SelfResynthesis
                    },
                    morph: MorphRecipe {
                        position: controls[7],
                        depth: controls[8],
                        curve: controls[9] as u8,
                    },
                };
                self.0.load_temporal_source_frames(frames, recipe)
            }
            _ => false,
        }
    }

    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        match opcode {
            CMD_CLEAR_TEMPORAL if args.is_empty() => {
                self.0.clear_temporal_source_targets();
                true
            }
            CMD_SET_TEMPORAL_SPEED if args.len() == 1 => self.0.set_temporal_speed(args[0]),
            _ => false,
        }
    }
}

pub struct MainVoiceBankFactory(CustomNodeSpec);

impl CustomNodeFactory for MainVoiceBankFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn capabilities(&self) -> NodeCapabilities {
        MAIN_VOICE_BANK_CAPABILITIES
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let fft_order = config
            .get_f32("fftOrder")
            .unwrap_or(9.0)
            .round()
            .clamp(9.0, 12.0) as u32;
        Ok(Box::new(MainVoiceBankNode(Box::new(MainVoiceBank::new(
            sr, max_frames, fft_order,
        )))))
    }
}

pub fn main_voice_bank_factory() -> MainVoiceBankFactory {
    MainVoiceBankFactory(CustomNodeSpec {
        type_id: "manifold/main-voice-bank".into(),
        display_name: "Main Voice Bank".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::midi("midi")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "waveShape", 0.0, 4.0, 0.0, true),
            param(1, "waveSample", -1.0, 1.0, 0.0, false),
            param(2, "sampleRoot", 36.0, 84.0, 60.0, false),
            param(3, "keytrack", 0.0, 2.0, 2.0, true),
            param(4, "samplePitch", -24.0, 24.0, 0.0, false),
            param(5, "pitchEngine", 0.0, 2.0, 0.0, true),
            param(6, "blendMode", 0.0, 5.0, 0.0, true),
            param(7, "directionDepth", 0.0, 1.0, 0.5, false),
            param(8, "waveToSample", 0.0, 1.0, 0.5, false),
            param(9, "sampleToWave", 0.0, 1.0, 0.0, false),
            param(10, "syncRetrigger", 0.0, 1.0, 1.0, true),
            param(11, "attack", 0.001, 0.5, 0.005, false),
            param(12, "decay", 0.001, 1.0, 0.08, false),
            param(13, "sustain", 0.0, 1.0, 0.8, false),
            param(14, "release", 0.001, 2.0, 0.16, false),
            param(15, "output", 0.0, 2.0, 1.0, false),
            param(16, "vocoderTime", 0.25, 4.0, 1.0, false),
            param(17, "phraseContour", 0.0, 1.0, 0.0, false),
            param(18, "phraseReference", 0.05, 0.6, 0.2, false),
            param(19, "addWaveSource", 0.0, 1.0, 0.0, true),
        ],
    })
}

pub fn main_voice_bank_kind(fft_order: u32) -> NodeKind {
    NodeKind::Custom {
        spec: Arc::new(main_voice_bank_factory().spec().clone()),
        config: CustomNodeConfig::new().with("fftOrder", fft_order as f64),
    }
}

/// Encode temporal frames + recipe into the `(meta, data)` slices expected by
/// `manifold/main-voice-bank`'s `resource::TEMPORAL_FRAMES` resource port.
pub fn encode_temporal_frames_resource(
    frames: &[TemporalFrame],
    recipe: &MainTemporalRecipe,
) -> (Vec<f32>, Vec<f32>) {
    let (driven, waveform, pulse_width) = match recipe.add_flavor {
        AddFlavor::SelfResynthesis => (0.0, 0.0, 0.5),
        AddFlavor::Driven {
            waveform,
            pulse_width,
        } => (1.0, waveform as f32, pulse_width),
    };
    let meta = vec![
        frames.len() as f32,
        recipe.smooth,
        recipe.contrast,
        recipe.shape.stretch,
        recipe.shape.tilt_mode as f32,
        driven,
        waveform,
        pulse_width,
        recipe.morph.position,
        recipe.morph.depth,
        recipe.morph.curve as f32,
    ];
    let stride = 3 + MAX_PARTIALS * 4;
    let mut data = vec![0.0f32; 1 + frames.len() * stride];
    data[0] = frames.len() as f32;
    for (idx, frame) in frames.iter().enumerate() {
        let base = 1 + idx * stride;
        data[base] = frame.position;
        data[base + 1] = frame.partials.fundamental;
        data[base + 2] = frame.partials.count as f32;
        let partial_count = frame.partials.count.min(MAX_PARTIALS);
        for (p, part) in frame
            .partials
            .partials
            .iter()
            .enumerate()
            .take(partial_count)
        {
            let pbase = base + 3 + p * 4;
            data[pbase] = part.frequency;
            data[pbase + 1] = part.amplitude;
            data[pbase + 2] = part.phase;
            data[pbase + 3] = part.decay_rate;
        }
    }
    (meta, data)
}

pub fn register_all(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register_or_match(main_voice_bank_factory())?;
    Ok(())
}

#[cfg(feature = "module")]
manifold_node::export_node_module!(main_voice_bank_factory);

#[cfg(test)]
mod tests {
    use super::*;
    use manifold_core::events::TimedEvent;
    use manifold_core::graph::{Connection, GraphDescription, NodeSpec};

    #[test]
    fn main_voice_bank_renders_timed_chord_and_releases_one_note() {
        let mut registry = NodeRegistry::new();
        register_all(&mut registry).unwrap();
        let description = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: main_voice_bank_kind(9),
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![Connection {
                from: 1,
                output_port: 0,
                to: 2,
                input_port: 0,
            }],
        };
        let mut plan = description
            .compile_with_registry(8_000.0, 128, false, None, &registry)
            .unwrap();
        assert!(plan.load_sample_stereo(1, vec![0.5; 8_000 * 2], 8_000.0));
        assert!(plan.set_parameter(1, 1, 1.0));
        assert!(plan.set_parameter(1, 11, 0.001));
        assert!(plan.set_parameter(1, 14, 0.001));
        let silence = [0.0; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        let events = [
            TimedEvent {
                offset: 10,
                node: 1,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 100,
                },
            },
            TimedEvent {
                offset: 32,
                node: 1,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 67,
                    velocity: 100,
                },
            },
            TimedEvent {
                offset: 64,
                node: 1,
                kind: EventKind::NoteOff {
                    channel: 0,
                    note: 60,
                },
            },
        ];
        plan.process_with_events([&silence, &silence], [&mut left, &mut right], &events)
            .unwrap();
        assert!(left[..10].iter().all(|value| *value == 0.0));
        assert!(left[18..32].iter().any(|value| *value > 0.01));
        assert!(left[40] > left[25]);
        assert_eq!(plan.node_meter(1, 0), Some(1.0));
        assert!(left[100] > 0.01);
        assert_eq!(left, right);
    }
}
