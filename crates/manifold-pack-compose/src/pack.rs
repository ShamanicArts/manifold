//! `manifold-node-v1` dynamic module adapters for composition nodes.

mod counter;
pub use counter::{EventCounterFactory, event_counter_factory};

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, EventKind, GraphError, NodeRegistry,
};

#[allow(clippy::too_many_arguments)]
fn param(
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

// ---------------------------------------------------------------------------
// manifold/euclidean-seq
// ---------------------------------------------------------------------------
struct EuclideanSeqNode {
    seq: crate::euclidean_seq::EuclideanSeq,
    gate: Vec<f32>,
    vel: Vec<f32>,
    phase: Vec<f32>,
    step: Vec<f32>,
}
impl CustomNode for EuclideanSeqNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let span = ctx.transport_span();
        let trigger = ctx.connected_input_control(0);
        let reset = ctx.connected_input_control(1);
        let select = ctx.connected_input_control(2);
        let need_phase = ctx.output_count() > 3;
        let need_step = ctx.output_count() > 4;
        let g = self.gate.get_mut(..frames);
        let v = self.vel.get_mut(..frames);
        let ph = if need_phase {
            self.phase.get_mut(..frames)
        } else {
            None
        };
        let st = if need_step {
            self.step.get_mut(..frames)
        } else {
            None
        };
        self.seq
            .process_block_ext(frames, span, trigger, reset, select, g, v, ph, st);
        if let (Some(dst), Some(src)) = (ctx.output_control(1), self.gate.get(..frames)) {
            dst.copy_from_slice(src);
        }
        if let (Some(dst), Some(src)) = (ctx.output_control(2), self.vel.get(..frames)) {
            dst.copy_from_slice(src);
        }
        if let (Some(dst), Some(src)) = (ctx.output_control(3), self.phase.get(..frames)) {
            dst.copy_from_slice(src);
        }
        if let (Some(dst), Some(src)) = (ctx.output_control(4), self.step.get(..frames)) {
            dst.copy_from_slice(src);
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.seq.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.seq.target_parameter(id)
    }
    fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        self.seq.drain_midi_output(out)
    }
    fn drain_midi_output_timed(&mut self, out: &mut [(usize, usize, EventKind)]) -> usize {
        let mut tmp = [(0usize, EventKind::AllNotesOff); 64];
        let limit = out.len().min(tmp.len());
        let count = self.seq.drain_midi_output_with_offsets(&mut tmp[..limit]);
        for (dst, &(offset, ev)) in out[..count].iter_mut().zip(&tmp[..count]) {
            *dst = (0, offset, ev);
        }
        count
    }
    fn reset(&mut self) {
        self.seq.reset();
    }
    fn tail_samples(&self) -> Option<u32> {
        None
    }
}

pub struct EuclideanSeqFactory(CustomNodeSpec);
pub fn euclidean_seq_factory() -> EuclideanSeqFactory {
    use crate::euclidean_seq::*;
    EuclideanSeqFactory(CustomNodeSpec {
        type_id: "manifold/euclidean-seq".into(),
        display_name: "Euclidean Sequencer".into(),
        version: "1.0.0".into(),
        inputs: vec![
            CustomPortSpec::control("trigger"),
            CustomPortSpec::control("reset"),
            CustomPortSpec::control("select"),
        ],
        outputs: vec![
            CustomPortSpec::midi("midi"),
            CustomPortSpec::control("gate"),
            CustomPortSpec::control("velocity"),
            CustomPortSpec::control("phase"),
            CustomPortSpec::control("step"),
        ],
        parameters: vec![
            param(PARAM_PLAY, "play", "Play", 0.0, 1.0, 1.0, "", true),
            param(PARAM_STEPS, "steps", "Steps", 1.0, 32.0, 16.0, "", true),
            param(PARAM_PULSES, "pulses", "Pulses", 0.0, 32.0, 5.0, "", true),
            param(
                PARAM_ROTATION,
                "rotation",
                "Rotate",
                0.0,
                31.0,
                0.0,
                "",
                true,
            ),
            param(PARAM_NOTE, "note", "Note", 0.0, 127.0, 60.0, "", true),
            param(
                PARAM_VELOCITY,
                "velocity",
                "Velocity",
                1.0,
                127.0,
                100.0,
                "",
                true,
            ),
            param(PARAM_ACCENT, "accent", "Accent", 0.0, 1.0, 0.25, "", false),
            param(PARAM_GATE, "gate", "Gate", 0.05, 0.95, 0.45, "", false),
            param(
                PARAM_PROBABILITY,
                "probability",
                "Prob",
                0.0,
                1.0,
                1.0,
                "",
                false,
            ),
            param(PARAM_SWING, "swing", "Swing", 0.0, 0.75, 0.0, "", false),
            param(
                PARAM_DIVISION,
                "division",
                "Division",
                0.0,
                5.0,
                3.0,
                "",
                true,
            ),
            param(
                PARAM_TEMPO,
                "tempo",
                "Tempo",
                40.0,
                240.0,
                120.0,
                "BPM",
                false,
            ),
            param(PARAM_SEED, "seed", "Seed", 0.0, 65535.0, 0.0, "", true),
            param(
                PARAM_CLOCK_SOURCE,
                "clockSource",
                "Clock",
                0.0,
                2.0,
                0.0,
                "",
                true,
            ),
        ],
    })
}
impl CustomNodeFactory for EuclideanSeqFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(EuclideanSeqNode {
            seq: crate::euclidean_seq::EuclideanSeq::new(sr),
            gate: vec![0.0; max_frames],
            vel: vec![0.0; max_frames],
            phase: vec![0.0; max_frames],
            step: vec![0.0; max_frames],
        }))
    }
}

// ---------------------------------------------------------------------------
// manifold/step-sequencer
// ---------------------------------------------------------------------------
struct StepSequencerNode {
    seq: crate::step_sequencer::StepSequencer,
    pitch: Vec<f32>,
    gate: Vec<f32>,
    phase: Vec<f32>,
    step: Vec<f32>,
    trigger_port: Option<usize>,
    phase_port: Option<usize>,
    step_port: Option<usize>,
    midi_port: usize,
}
impl CustomNode for StepSequencerNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let span = ctx.transport_span();
        let trigger_in = ctx.connected_input_control(0);
        let reset_in = ctx.connected_input_control(1);
        let select_in = ctx.connected_input_control(2);
        let pitch = self.pitch.get_mut(..frames);
        let gate = self.gate.get_mut(..frames);
        let phase = if self.phase_port.is_some_and(|p| p < ctx.output_count()) {
            self.phase.get_mut(..frames)
        } else {
            None
        };
        let step = if self.step_port.is_some_and(|p| p < ctx.output_count()) {
            self.step.get_mut(..frames)
        } else {
            None
        };
        let v2 = self.trigger_port.is_some();
        let trigger_out = self.trigger_port.and_then(|port| ctx.output_control(port));
        self.seq.process_block_ext(
            frames,
            span,
            trigger_in,
            reset_in,
            select_in,
            pitch,
            gate,
            trigger_out,
            phase,
            step,
            v2,
        );
        if let (Some(dst), Some(src)) = (ctx.output_control(1), self.pitch.get(..frames)) {
            dst.copy_from_slice(src);
        }
        if let (Some(dst), Some(src)) = (ctx.output_control(2), self.gate.get(..frames)) {
            dst.copy_from_slice(src);
        }
        if let Some(port) = self.phase_port
            && let (Some(dst), Some(src)) = (ctx.output_control(port), self.phase.get(..frames))
        {
            dst.copy_from_slice(src);
        }
        if let Some(port) = self.step_port
            && let (Some(dst), Some(src)) = (ctx.output_control(port), self.step.get(..frames))
        {
            dst.copy_from_slice(src);
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.seq.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.seq.target_parameter(id)
    }
    fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        let count = self.seq.drain_midi_output(out);
        for (port, _) in &mut out[..count] {
            *port = self.midi_port;
        }
        count
    }
    fn drain_midi_output_timed(&mut self, out: &mut [(usize, usize, EventKind)]) -> usize {
        let mut tmp = [(0usize, EventKind::AllNotesOff); 64];
        let limit = out.len().min(tmp.len());
        let count = self.seq.drain_midi_output_with_offsets(&mut tmp[..limit]);
        for (dst, &(offset, ev)) in out[..count].iter_mut().zip(&tmp[..count]) {
            *dst = (self.midi_port, offset, ev);
        }
        count
    }
    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        // In V2, reject invalid complete rows before touching the pattern.
        // Legacy commands retain their partial-import semantics.
        if self.trigger_port.is_some()
            && (args.len() > 5 * crate::step_sequencer::MAX_STEPS
                || !args.iter().all(|v| v.is_finite()))
        {
            return false;
        }
        self.seq.apply_command(opcode, args)
    }
    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        // A versioned initial pattern for project save/reload. Like ModMatrix,
        // this node uses a float layout, with rows identical to the live command.
        self.trigger_port.is_some()
            && slot == 0
            && kind == manifold_node::resource::OPAQUE_STATE
            && meta == [1.0]
            && self.apply_command(crate::step_sequencer::CMD_SET_STEPS, data)
    }
    fn meter(&self, band: usize) -> Option<f32> {
        (band == 0).then(|| self.seq.dropped_midi_attacks() as f32)
    }
    fn reset(&mut self) {
        self.seq.reset();
    }
    fn tail_samples(&self) -> Option<u32> {
        None
    }
}

pub struct StepSequencerFactory(CustomNodeSpec);
pub fn step_sequencer_factory() -> StepSequencerFactory {
    use crate::step_sequencer::*;
    StepSequencerFactory(CustomNodeSpec {
        type_id: "manifold/step-sequencer".into(),
        display_name: "Step Sequencer".into(),
        version: "1.0.0".into(),
        inputs: vec![
            CustomPortSpec::control("trigger"),
            CustomPortSpec::control("reset"),
            CustomPortSpec::control("select"),
        ],
        outputs: vec![
            CustomPortSpec::midi("midi"),
            CustomPortSpec::control("pitchCv"),
            CustomPortSpec::control("gate"),
        ],
        parameters: vec![
            param(PARAM_PLAY, "play", "Play", 0.0, 1.0, 1.0, "", true),
            param(PARAM_LENGTH, "length", "Length", 1.0, 16.0, 8.0, "", true),
            param(
                PARAM_DIRECTION,
                "direction",
                "Direction",
                0.0,
                3.0,
                0.0,
                "",
                true,
            ),
            param(
                PARAM_DIVISION,
                "division",
                "Division",
                0.0,
                5.0,
                3.0,
                "",
                true,
            ),
            param(
                PARAM_TEMPO,
                "tempo",
                "Tempo",
                40.0,
                240.0,
                120.0,
                "BPM",
                false,
            ),
            param(PARAM_SWING, "swing", "Swing", 0.0, 0.75, 0.0, "", false),
            param(
                PARAM_TRANSPOSE,
                "transpose",
                "Transpose",
                -24.0,
                24.0,
                0.0,
                "st",
                true,
            ),
            param(PARAM_PRESET, "preset", "Pattern", 0.0, 4.0, 1.0, "", true),
            param(
                PARAM_CLOCK_SOURCE,
                "clockSource",
                "Clock",
                0.0,
                2.0,
                0.0,
                "",
                true,
            ),
        ],
    })
}
/// A distinct type keeps the exact port contract of saved three-output patches.
pub fn step_sequencer_v2_factory() -> StepSequencerFactory {
    let mut spec = step_sequencer_factory().0;
    spec.type_id = "manifold/step-sequencer-v2".into();
    spec.display_name = "Step Sequencer with Trigger".into();
    spec.version = "2.0.0".into();
    spec.outputs.push(CustomPortSpec::control("trigger"));
    spec.outputs.push(CustomPortSpec::control("phase"));
    spec.outputs.push(CustomPortSpec::control("step"));
    StepSequencerFactory(spec)
}

impl CustomNodeFactory for StepSequencerFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let midi_port = self
            .0
            .outputs
            .iter()
            .position(|port| port.signal == manifold_node::SignalKind::Midi && port.name == "midi")
            .ok_or(GraphError::InvalidPreparation)?;
        let trigger_port = self.0.outputs.iter().position(|port| {
            port.signal == manifold_node::SignalKind::Control && port.name == "trigger"
        });
        let phase_port = self.0.outputs.iter().position(|port| {
            port.signal == manifold_node::SignalKind::Control && port.name == "phase"
        });
        let step_port = self.0.outputs.iter().position(|port| {
            port.signal == manifold_node::SignalKind::Control && port.name == "step"
        });
        Ok(Box::new(StepSequencerNode {
            seq: crate::step_sequencer::StepSequencer::new(sr),
            pitch: vec![0.0; max_frames],
            gate: vec![0.0; max_frames],
            phase: vec![0.0; max_frames],
            step: vec![0.0; max_frames],
            trigger_port,
            phase_port,
            step_port,
            midi_port,
        }))
    }
}

// ---------------------------------------------------------------------------
// manifold/turing-machine
// ---------------------------------------------------------------------------
struct TuringMachineNode {
    tm: crate::turing_machine::TuringMachine,
    pitch: Vec<f32>,
    gate: Vec<f32>,
    phase: Vec<f32>,
    step: Vec<f32>,
}
impl CustomNode for TuringMachineNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let span = ctx.transport_span();
        let trigger = ctx.connected_input_control(0);
        let reset = ctx.connected_input_control(1);
        let select = ctx.connected_input_control(2);
        let need_phase = ctx.output_count() > 3;
        let need_step = ctx.output_count() > 4;
        let p = self.pitch.get_mut(..frames);
        let g = self.gate.get_mut(..frames);
        let ph = if need_phase {
            self.phase.get_mut(..frames)
        } else {
            None
        };
        let st = if need_step {
            self.step.get_mut(..frames)
        } else {
            None
        };
        self.tm
            .process_block_ext(frames, span, trigger, reset, select, p, g, ph, st);
        if let (Some(dst), Some(src)) = (ctx.output_control(1), self.pitch.get(..frames)) {
            dst.copy_from_slice(src);
        }
        if let (Some(dst), Some(src)) = (ctx.output_control(2), self.gate.get(..frames)) {
            dst.copy_from_slice(src);
        }
        if let (Some(dst), Some(src)) = (ctx.output_control(3), self.phase.get(..frames)) {
            dst.copy_from_slice(src);
        }
        if let (Some(dst), Some(src)) = (ctx.output_control(4), self.step.get(..frames)) {
            dst.copy_from_slice(src);
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.tm.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.tm.target_parameter(id)
    }
    fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        self.tm.drain_midi_output(out)
    }
    fn drain_midi_output_timed(&mut self, out: &mut [(usize, usize, EventKind)]) -> usize {
        let mut tmp = [(0usize, EventKind::AllNotesOff); 64];
        let limit = out.len().min(tmp.len());
        let count = self.tm.drain_midi_output_with_offsets(&mut tmp[..limit]);
        for (dst, &(offset, ev)) in out[..count].iter_mut().zip(&tmp[..count]) {
            *dst = (0, offset, ev);
        }
        count
    }
    fn reset(&mut self) {
        self.tm.reset();
    }
    fn tail_samples(&self) -> Option<u32> {
        None
    }
}

pub struct TuringMachineFactory(CustomNodeSpec);
pub fn turing_machine_factory() -> TuringMachineFactory {
    use crate::turing_machine::*;
    TuringMachineFactory(CustomNodeSpec {
        type_id: "manifold/turing-machine".into(),
        display_name: "Turing Machine".into(),
        version: "1.0.0".into(),
        inputs: vec![
            CustomPortSpec::control("trigger"),
            CustomPortSpec::control("reset"),
            CustomPortSpec::control("select"),
        ],
        outputs: vec![
            CustomPortSpec::midi("midi"),
            CustomPortSpec::control("pitchCv"),
            CustomPortSpec::control("gate"),
            CustomPortSpec::control("phase"),
            CustomPortSpec::control("step"),
        ],
        parameters: vec![
            param(PARAM_PLAY, "play", "Play", 0.0, 1.0, 1.0, "", true),
            param(PARAM_LOCK, "lock", "Lock", 0.0, 1.0, 0.85, "", false),
            param(PARAM_LENGTH, "length", "Length", 2.0, 16.0, 8.0, "", true),
            param(PARAM_ROOT, "root", "Root", 0.0, 11.0, 0.0, "", true),
            param(PARAM_SCALE, "scale", "Scale", 0.0, 7.0, 5.0, "", true),
            param(
                PARAM_BASE_OCTAVE,
                "baseOctave",
                "Octave",
                2.0,
                6.0,
                3.0,
                "",
                true,
            ),
            param(
                PARAM_RANGE_OCT,
                "rangeOct",
                "Range",
                1.0,
                3.0,
                2.0,
                "oct",
                true,
            ),
            param(
                PARAM_DIVISION,
                "division",
                "Division",
                0.0,
                5.0,
                3.0,
                "",
                true,
            ),
            param(
                PARAM_TEMPO,
                "tempo",
                "Tempo",
                40.0,
                240.0,
                120.0,
                "BPM",
                false,
            ),
            param(PARAM_GATE, "gate", "Gate", 0.1, 0.95, 0.55, "", false),
            param(
                PARAM_PITCH_TAP,
                "pitchTap",
                "Pitch tap",
                0.0,
                2.0,
                0.0,
                "",
                true,
            ),
            param(
                PARAM_CLOCK_SOURCE,
                "clockSource",
                "Clock",
                0.0,
                2.0,
                0.0,
                "",
                true,
            ),
            param(
                PARAM_SCALE_MASK,
                "scaleMask",
                "Scale Mask",
                0.0,
                4095.0,
                0.0,
                "",
                true,
            ),
        ],
    })
}
impl CustomNodeFactory for TuringMachineFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(TuringMachineNode {
            tm: crate::turing_machine::TuringMachine::new(sr),
            pitch: vec![0.0; max_frames],
            gate: vec![0.0; max_frames],
            phase: vec![0.0; max_frames],
            step: vec![0.0; max_frames],
        }))
    }
}

// ---------------------------------------------------------------------------
// manifold/chord-engine
// ---------------------------------------------------------------------------
struct ChordEngineNode(crate::chord_engine::ChordEngine);
impl CustomNode for ChordEngineNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        self.0.process_block(ctx.frames());
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn send_event(&mut self, event: EventKind) {
        self.0.send_event(event);
    }
    fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        self.0.drain_midi_output(out)
    }
    fn drain_midi_output_timed(&mut self, out: &mut [(usize, usize, EventKind)]) -> usize {
        let mut tmp = [(0usize, EventKind::AllNotesOff); 64];
        let limit = out.len().min(tmp.len());
        let count = self.0.drain_midi_output_with_offsets(&mut tmp[..limit]);
        for (dst, &(offset, ev)) in out[..count].iter_mut().zip(&tmp[..count]) {
            *dst = (0, offset, ev);
        }
        count
    }
    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        self.0.apply_command(opcode, args)
    }
    fn reset(&mut self) {
        self.0.reset();
    }
}

pub struct ChordEngineFactory(CustomNodeSpec);
pub fn chord_engine_factory() -> ChordEngineFactory {
    use crate::chord_engine::*;
    ChordEngineFactory(CustomNodeSpec {
        type_id: "manifold/chord-engine".into(),
        display_name: "Chord Engine".into(),
        version: "1.0.0".into(),
        inputs: vec![CustomPortSpec::midi("midi")],
        outputs: vec![CustomPortSpec::midi("midi")],
        parameters: vec![
            param(PARAM_ROOT, "root", "Root", 0.0, 11.0, 0.0, "", true),
            param(PARAM_SCALE, "scale", "Scale", 0.0, 7.0, 2.0, "", true),
            param(PARAM_VOICING, "voicing", "Voicing", 0.0, 6.0, 1.0, "", true),
            param(
                PARAM_INVERSION,
                "inversion",
                "Inversion",
                0.0,
                3.0,
                0.0,
                "",
                true,
            ),
            param(
                PARAM_VOICE_LEAD,
                "voiceLead",
                "Voice Lead",
                0.0,
                1.0,
                1.0,
                "",
                true,
            ),
            param(
                PARAM_SPREAD_OCT,
                "spreadOct",
                "Spread",
                0.0,
                2.0,
                0.0,
                "oct",
                true,
            ),
            param(
                PARAM_VEL_SPREAD,
                "velSpread",
                "Vel Spread",
                0.0,
                1.0,
                0.18,
                "",
                false,
            ),
            param(PARAM_ENABLED, "enabled", "Enabled", 0.0, 1.0, 1.0, "", true),
            param(
                PARAM_SCALE_MASK,
                "scaleMask",
                "Scale Mask",
                0.0,
                4095.0,
                0.0,
                "",
                true,
            ),
            param(
                PARAM_STRUM_MS,
                "strumMs",
                "Strum",
                0.0,
                250.0,
                0.0,
                "ms",
                false,
            ),
        ],
    })
}
impl CustomNodeFactory for ChordEngineFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        _mf: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(ChordEngineNode(
            crate::chord_engine::ChordEngine::with_sample_rate(sr),
        )))
    }
}

// ---------------------------------------------------------------------------
// manifold/markov-melody
// ---------------------------------------------------------------------------
struct MarkovMelodyNode {
    mm: crate::markov_melody::MarkovMelody,
    pitch: Vec<f32>,
    gate: Vec<f32>,
    phase: Vec<f32>,
    step: Vec<f32>,
}
impl CustomNode for MarkovMelodyNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let span = ctx.transport_span();
        let trigger = ctx.connected_input_control(0);
        let reset = ctx.connected_input_control(1);
        let select = ctx.connected_input_control(2);
        let need_phase = ctx.output_count() > 3;
        let need_step = ctx.output_count() > 4;
        let p = self.pitch.get_mut(..frames);
        let g = self.gate.get_mut(..frames);
        let ph = if need_phase {
            self.phase.get_mut(..frames)
        } else {
            None
        };
        let st = if need_step {
            self.step.get_mut(..frames)
        } else {
            None
        };
        self.mm
            .process_block_ext(frames, span, trigger, reset, select, p, g, ph, st);
        if let (Some(dst), Some(src)) = (ctx.output_control(1), self.pitch.get(..frames)) {
            dst.copy_from_slice(src);
        }
        if let (Some(dst), Some(src)) = (ctx.output_control(2), self.gate.get(..frames)) {
            dst.copy_from_slice(src);
        }
        if let (Some(dst), Some(src)) = (ctx.output_control(3), self.phase.get(..frames)) {
            dst.copy_from_slice(src);
        }
        if let (Some(dst), Some(src)) = (ctx.output_control(4), self.step.get(..frames)) {
            dst.copy_from_slice(src);
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.mm.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.mm.target_parameter(id)
    }
    fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        self.mm.drain_midi_output(out)
    }
    fn drain_midi_output_timed(&mut self, out: &mut [(usize, usize, EventKind)]) -> usize {
        let mut tmp = [(0usize, EventKind::AllNotesOff); 64];
        let limit = out.len().min(tmp.len());
        let count = self.mm.drain_midi_output_with_offsets(&mut tmp[..limit]);
        for (dst, &(offset, ev)) in out[..count].iter_mut().zip(&tmp[..count]) {
            *dst = (0, offset, ev);
        }
        count
    }
    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        self.mm.apply_command(opcode, args)
    }
    fn reset(&mut self) {
        self.mm.reset();
    }
    fn tail_samples(&self) -> Option<u32> {
        None
    }
}

pub struct MarkovMelodyFactory(CustomNodeSpec);
pub fn markov_melody_factory() -> MarkovMelodyFactory {
    use crate::markov_melody::*;
    MarkovMelodyFactory(CustomNodeSpec {
        type_id: "manifold/markov-melody".into(),
        display_name: "Markov Melody".into(),
        version: "1.0.0".into(),
        inputs: vec![
            CustomPortSpec::control("trigger"),
            CustomPortSpec::control("reset"),
            CustomPortSpec::control("select"),
        ],
        outputs: vec![
            CustomPortSpec::midi("midi"),
            CustomPortSpec::control("pitchCv"),
            CustomPortSpec::control("gate"),
            CustomPortSpec::control("phase"),
            CustomPortSpec::control("step"),
        ],
        parameters: vec![
            param(PARAM_PLAY, "play", "Play", 0.0, 1.0, 1.0, "", true),
            param(PARAM_ROOT, "root", "Root", 0.0, 11.0, 0.0, "", true),
            param(PARAM_SCALE, "scale", "Scale", 0.0, 7.0, 3.0, "", true),
            param(
                PARAM_BASE_OCTAVE,
                "baseOctave",
                "Octave",
                2.0,
                6.0,
                4.0,
                "",
                true,
            ),
            param(
                PARAM_GRAVITY,
                "gravity",
                "Gravity",
                0.0,
                1.0,
                0.45,
                "",
                false,
            ),
            param(
                PARAM_STEP_BIAS,
                "stepBias",
                "Step Bias",
                0.0,
                1.0,
                0.7,
                "",
                false,
            ),
            param(
                PARAM_REST_PROB,
                "restProb",
                "Rest Prob",
                0.0,
                0.7,
                0.15,
                "",
                false,
            ),
            param(
                PARAM_PHRASE_LEN,
                "phraseLen",
                "Phrase",
                4.0,
                32.0,
                8.0,
                "",
                true,
            ),
            param(
                PARAM_DIVISION,
                "division",
                "Division",
                0.0,
                5.0,
                1.0,
                "",
                true,
            ),
            param(
                PARAM_TEMPO,
                "tempo",
                "Tempo",
                40.0,
                240.0,
                118.0,
                "BPM",
                false,
            ),
            param(
                PARAM_CLOCK_SOURCE,
                "clockSource",
                "Clock",
                0.0,
                2.0,
                0.0,
                "",
                true,
            ),
            param(
                PARAM_SCALE_MASK,
                "scaleMask",
                "Scale Mask",
                0.0,
                4095.0,
                0.0,
                "",
                true,
            ),
        ],
    })
}
impl CustomNodeFactory for MarkovMelodyFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(MarkovMelodyNode {
            mm: crate::markov_melody::MarkovMelody::new(sr),
            pitch: vec![0.0; max_frames],
            gate: vec![0.0; max_frames],
            phase: vec![0.0; max_frames],
            step: vec![0.0; max_frames],
        }))
    }
}

// ---------------------------------------------------------------------------
// manifold/microtonal-mapper
// ---------------------------------------------------------------------------
struct MicrotonalMapperNode(crate::microtonal_mapper::MicrotonalMapper);
impl CustomNode for MicrotonalMapperNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let mut f_buf = [0.0f32; 2048];
        let mut g_buf = [0.0f32; 2048];
        if frames <= 2048 {
            self.0.process_cv(
                frames,
                Some(&mut f_buf[..frames]),
                Some(&mut g_buf[..frames]),
            );
            if let Some(f) = ctx.output_control(1) {
                f.copy_from_slice(&f_buf[..frames]);
            }
            if let Some(g) = ctx.output_control(2) {
                g.copy_from_slice(&g_buf[..frames]);
            }
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn send_event(&mut self, event: EventKind) {
        self.0.send_event(event);
    }
    fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        self.0.drain_midi_output(out)
    }
    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        self.0.apply_command(opcode, args)
    }
    fn reset(&mut self) {
        self.0.reset();
    }
}

pub struct MicrotonalMapperFactory(CustomNodeSpec);
pub fn microtonal_mapper_factory() -> MicrotonalMapperFactory {
    use crate::microtonal_mapper::*;
    MicrotonalMapperFactory(CustomNodeSpec {
        type_id: "manifold/microtonal-mapper".into(),
        display_name: "Microtonal Mapper".into(),
        version: "1.0.0".into(),
        inputs: vec![CustomPortSpec::midi("midi")],
        outputs: vec![
            CustomPortSpec::midi("midi"),
            CustomPortSpec::control("freqHz"),
            CustomPortSpec::control("gate"),
        ],
        parameters: vec![
            param(PARAM_TUNING, "tuning", "Tuning", 0.0, 7.0, 1.0, "", true),
            param(
                PARAM_REF_NOTE,
                "refNote",
                "Ref Note",
                0.0,
                127.0,
                69.0,
                "",
                true,
            ),
            param(
                PARAM_REF_HZ,
                "refHz",
                "Ref Hz",
                392.0,
                466.0,
                440.0,
                "Hz",
                false,
            ),
            param(
                PARAM_BEND_RANGE,
                "bendRange",
                "Bend Range",
                1.0,
                48.0,
                48.0,
                "st",
                false,
            ),
            param(
                PARAM_MPE_ROTATE,
                "mpeRotate",
                "MPE Rotate",
                0.0,
                1.0,
                1.0,
                "",
                true,
            ),
        ],
    })
}
impl CustomNodeFactory for MicrotonalMapperFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sr: f32,
        _mf: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(MicrotonalMapperNode(
            crate::microtonal_mapper::MicrotonalMapper::new(),
        )))
    }
}

pub fn register_all(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register_or_match(euclidean_seq_factory())?;
    registry.register_or_match(step_sequencer_factory())?;
    registry.register_or_match(turing_machine_factory())?;
    registry.register_or_match(chord_engine_factory())?;
    registry.register_or_match(markov_melody_factory())?;
    registry.register_or_match(microtonal_mapper_factory())?;
    registry.register_or_match(step_sequencer_v2_factory())?;
    registry.register_or_match(event_counter_factory())?;
    Ok(())
}

#[cfg(all(feature = "module", target_arch = "wasm32"))]
manifold_node::export_node_module!(
    crate::warm::warm(euclidean_seq_factory),
    crate::warm::warm(step_sequencer_factory),
    crate::warm::warm(turing_machine_factory),
    crate::warm::warm(chord_engine_factory),
    crate::warm::warm(markov_melody_factory),
    crate::warm::warm(microtonal_mapper_factory),
    crate::warm::warm(step_sequencer_v2_factory),
    crate::warm::warm(event_counter_factory),
);

#[cfg(all(feature = "module", not(target_arch = "wasm32")))]
manifold_node::export_node_module!(
    euclidean_seq_factory,
    step_sequencer_factory,
    turing_machine_factory,
    chord_engine_factory,
    markov_melody_factory,
    microtonal_mapper_factory,
    step_sequencer_v2_factory,
    event_counter_factory,
);
