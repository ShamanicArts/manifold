//! `manifold-node-v1` dynamic module adapters for all 7 DAW & mixing pack nodes.

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, EventKind, GraphError, NodeCapabilities, NodeRegistry,
    resource,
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
// manifold/channel-strip
// ---------------------------------------------------------------------------
struct ChannelStripNode(crate::channel_strip::ChannelStrip, u32);
impl CustomNode for ChannelStripNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let frames = ctx.frames();
        let mut aux_a_l = [0.0f32; 2048];
        let mut aux_a_r = [0.0f32; 2048];
        let mut aux_b_l = [0.0f32; 2048];
        let mut aux_b_r = [0.0f32; 2048];
        let has_aux = frames <= 2048 && ctx.output_count() >= 3;
        {
            let Some(main) = ctx.output_audio(0) else {
                return;
            };
            if has_aux {
                self.0.process_planar(
                    input,
                    main,
                    Some([&mut aux_a_l[..frames], &mut aux_a_r[..frames]]),
                    Some([&mut aux_b_l[..frames], &mut aux_b_r[..frames]]),
                );
            } else {
                self.0.process_planar(input, main, None, None);
            }
        }
        if has_aux {
            if let Some([al, ar]) = ctx.output_audio(1) {
                al.copy_from_slice(&aux_a_l[..frames]);
                ar.copy_from_slice(&aux_a_r[..frames]);
            }
            if let Some([bl, br]) = ctx.output_audio(2) {
                bl.copy_from_slice(&aux_b_l[..frames]);
                br.copy_from_slice(&aux_b_r[..frames]);
            }
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn meter(&self, band: usize) -> Option<f32> {
        self.0.meter(band)
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(self.1)
    }
}

pub struct ChannelStripFactory(CustomNodeSpec);
pub fn channel_strip_factory() -> ChannelStripFactory {
    use crate::channel_strip::*;
    ChannelStripFactory(CustomNodeSpec {
        type_id: "manifold/channel-strip".into(),
        display_name: "Channel Strip".into(),
        version: "1.0.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::audio("auxA"),
            CustomPortSpec::audio("auxB"),
        ],
        parameters: vec![
            param(
                PARAM_TRIM_DB,
                "trimDb",
                "Trim",
                -24.0,
                24.0,
                0.0,
                "dB",
                false,
            ),
            param(
                PARAM_PHASE_INVERT,
                "phaseInvert",
                "Phase",
                0.0,
                1.0,
                0.0,
                "",
                true,
            ),
            param(PARAM_HPF_HZ, "hpfHz", "HPF", 20.0, 500.0, 20.0, "Hz", false),
            param(
                PARAM_LOW_GAIN_DB,
                "lowGainDb",
                "Low EQ",
                -15.0,
                15.0,
                0.0,
                "dB",
                false,
            ),
            param(
                PARAM_MID_FREQ_HZ,
                "midFreqHz",
                "Mid Freq",
                200.0,
                6_000.0,
                1_000.0,
                "Hz",
                false,
            ),
            param(
                PARAM_MID_GAIN_DB,
                "midGainDb",
                "Mid EQ",
                -15.0,
                15.0,
                0.0,
                "dB",
                false,
            ),
            param(
                PARAM_HIGH_GAIN_DB,
                "highGainDb",
                "High EQ",
                -15.0,
                15.0,
                0.0,
                "dB",
                false,
            ),
            param(PARAM_PAN, "pan", "Pan", -1.0, 1.0, 0.0, "", false),
            param(
                PARAM_FADER_DB,
                "faderDb",
                "Fader",
                -60.0,
                12.0,
                0.0,
                "dB",
                false,
            ),
            param(PARAM_MUTE, "mute", "Mute", 0.0, 1.0, 0.0, "", true),
            param(PARAM_AUX_A, "auxASend", "Aux A", 0.0, 1.5, 0.0, "", false),
            param(PARAM_AUX_B, "auxBSend", "Aux B", 0.0, 1.5, 0.0, "", false),
            param(
                PARAM_AUX_PRE,
                "auxPreFader",
                "Aux Pre",
                0.0,
                1.0,
                0.0,
                "",
                true,
            ),
        ],
    })
}
impl CustomNodeFactory for ChannelStripFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(ChannelStripNode(
            crate::channel_strip::ChannelStrip::new(sample_rate),
            (sample_rate.max(1.0) * 0.5).ceil() as u32,
        )))
    }
}

// ---------------------------------------------------------------------------
// manifold/bus-mixer
// ---------------------------------------------------------------------------
struct BusMixerNode(crate::bus_mixer::BusMixer);
impl CustomNode for BusMixerNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let inputs = [
            ctx.input_audio(0),
            ctx.input_audio(1),
            ctx.input_audio(2),
            ctx.input_audio(3),
            ctx.input_audio(4),
            ctx.input_audio(5),
            ctx.input_audio(6),
            ctx.input_audio(7),
        ];
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar(inputs, output);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn meter(&self, band: usize) -> Option<f32> {
        self.0.meter(band)
    }
    fn reset(&mut self) {
        self.0.reset();
    }
}

pub struct BusMixerFactory(CustomNodeSpec);
pub fn bus_mixer_factory() -> BusMixerFactory {
    let mut parameters = Vec::with_capacity(33);
    for ch in 0..8u32 {
        let n = ch + 1;
        parameters.push(param(
            ch,
            &format!("gain{n}"),
            &format!("Ch {n} Gain"),
            0.0,
            2.0,
            1.0,
            "",
            false,
        ));
    }
    for ch in 0..8u32 {
        let n = ch + 1;
        parameters.push(param(
            8 + ch,
            &format!("pan{n}"),
            &format!("Ch {n} Pan"),
            -1.0,
            1.0,
            0.0,
            "",
            false,
        ));
    }
    for ch in 0..8u32 {
        let n = ch + 1;
        parameters.push(param(
            16 + ch,
            &format!("mute{n}"),
            &format!("Ch {n} Mute"),
            0.0,
            1.0,
            0.0,
            "",
            true,
        ));
    }
    for ch in 0..8u32 {
        let n = ch + 1;
        parameters.push(param(
            24 + ch,
            &format!("solo{n}"),
            &format!("Ch {n} Solo"),
            0.0,
            1.0,
            0.0,
            "",
            true,
        ));
    }
    parameters.push(param(
        32, "masterDb", "Master", -60.0, 12.0, 0.0, "dB", false,
    ));

    BusMixerFactory(CustomNodeSpec {
        type_id: "manifold/bus-mixer".into(),
        display_name: "Bus Mixer 8".into(),
        version: "1.0.0".into(),
        inputs: (1..=8)
            .map(|n| CustomPortSpec::audio(format!("ch{n}")))
            .collect(),
        outputs: vec![CustomPortSpec::audio("audio")],
        parameters,
    })
}
impl CustomNodeFactory for BusMixerFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(BusMixerNode(crate::bus_mixer::BusMixer::new(
            sample_rate,
        ))))
    }
}

// ---------------------------------------------------------------------------
// manifold/clip-player
// ---------------------------------------------------------------------------
struct ClipPlayerNode {
    player: crate::clip_player::ClipPlayer,
    phase_buf: Vec<f32>,
}
impl CustomNode for ClipPlayerNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let gate = ctx.input_control(0);
        let phase_in = ctx.connected_input_control(1);
        let span = ctx.transport_span();
        let need_phase = ctx.output_count() > 1;
        let phase_out = if need_phase {
            self.phase_buf.get_mut(..frames)
        } else {
            None
        };
        {
            let Some(output) = ctx.output_audio(0) else {
                return;
            };
            self.player
                .process_planar_ext(gate, phase_in, span, output, phase_out);
        }
        if need_phase
            && let (Some(dst), Some(src)) = (ctx.output_control(1), self.phase_buf.get(..frames))
        {
            let n = dst.len().min(src.len());
            dst[..n].copy_from_slice(&src[..n]);
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.player.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.player.target_parameter(id)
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
        if (slot != 0 && slot != 1) || kind != resource::STEREO_PCM || meta.len() != 1 {
            return false;
        }
        self.player.load_stereo_interleaved(data, meta[0])
    }
}

pub struct ClipPlayerFactory(CustomNodeSpec);
pub fn clip_player_factory() -> ClipPlayerFactory {
    use crate::clip_player::*;
    ClipPlayerFactory(CustomNodeSpec {
        type_id: "manifold/clip-player".into(),
        display_name: "Clip Player".into(),
        version: "1.0.0".into(),
        inputs: vec![
            CustomPortSpec::control("gate"),
            CustomPortSpec::control("phase"),
        ],
        outputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::control("phase"),
        ],
        parameters: vec![
            param(PARAM_PLAY, "play", "Play", 0.0, 1.0, 0.0, "", true),
            param(PARAM_LOOP_MODE, "loopMode", "Mode", 0.0, 2.0, 0.0, "", true),
            param(
                PARAM_QUANTIZE,
                "quantize",
                "Quantize",
                0.0,
                2.0,
                0.0,
                "",
                true,
            ),
            param(
                PARAM_LOOP_START,
                "loopStart",
                "Start",
                0.0,
                0.99,
                0.0,
                "",
                false,
            ),
            param(PARAM_LOOP_END, "loopEnd", "End", 0.01, 1.0, 1.0, "", false),
            param(PARAM_SPEED, "speed", "Speed", 0.25, 4.0, 1.0, "x", false),
            param(
                PARAM_CLIP_BPM,
                "clipBpm",
                "Clip BPM",
                0.0,
                240.0,
                0.0,
                "BPM",
                false,
            ),
            param(
                PARAM_GAIN_DB,
                "gainDb",
                "Gain",
                -36.0,
                12.0,
                0.0,
                "dB",
                false,
            ),
            param(
                PARAM_FADE_MS,
                "fadeMs",
                "Fade",
                0.0,
                100.0,
                6.0,
                "ms",
                false,
            ),
            param(
                PARAM_REGION_START_BEAT,
                "regionStartBeat",
                "Region Start",
                -1.0,
                1024.0,
                -1.0,
                "beats",
                false,
            ),
            param(
                PARAM_REGION_LENGTH_BEATS,
                "regionLengthBeats",
                "Region Length",
                0.25,
                1024.0,
                4.0,
                "beats",
                false,
            ),
        ],
    })
}
impl CustomNodeFactory for ClipPlayerFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            accepts_pcm_asset: true,
            ..NodeCapabilities::NONE
        }
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(ClipPlayerNode {
            player: crate::clip_player::ClipPlayer::new(sample_rate),
            phase_buf: vec![0.0; max_frames],
        }))
    }
}

// ---------------------------------------------------------------------------
// manifold/midi-clip
// ---------------------------------------------------------------------------
struct MidiClipNode(crate::midi_clip::MidiClip);
impl CustomNode for MidiClipNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let span = ctx.transport_span();
        let phase_in = ctx.connected_input_control(0);
        let trigger_in = ctx.connected_input_control(1);
        let phase = ctx.output_control(1);
        self.0
            .process_block_ext(frames, span, phase_in, trigger_in, phase);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        self.0.drain_midi_output(out)
    }
    fn drain_midi_output_timed(&mut self, out: &mut [(usize, usize, EventKind)]) -> usize {
        let mut written = 0usize;
        let mut buf = [(0usize, EventKind::AllNotesOff); 64];
        while written < out.len() {
            let take = (out.len() - written).min(buf.len());
            let n = self.0.drain_midi_output_with_offsets(&mut buf[..take]);
            if n == 0 {
                break;
            }
            for (dst, &(off, ev)) in out[written..written + n].iter_mut().zip(&buf[..n]) {
                *dst = (0, off, ev);
            }
            written += n;
            if n < take {
                break;
            }
        }
        written
    }
    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        // Keep overlays in separate resource slots. A host that persists
        // uploads by (node, slot) must retain the initial bank on reopen.
        let valid_slot = match (slot, meta) {
            (0, [1.0 | 3.0, ..]) => true,
            (s, [2.0, target, ..])
                if s >= 1
                    && target.is_finite()
                    && target.fract() == 0.0
                    && *target >= 0.0
                    && *target < self.0.slot_count() as f32
                    && (*target as u32) + 1 == s =>
            {
                true
            }
            _ => false,
        };
        valid_slot && kind == resource::OPAQUE_STATE && self.0.receive_patterns(meta, data)
    }
    fn meter(&self, band: usize) -> Option<f32> {
        let (slot, pending) = self.0.pattern_status()?;
        match band {
            0 => Some(slot as f32),
            1 => Some(f32::from(pending)),
            2 => Some(
                self.0
                    .pending_pattern_slot()
                    .map_or(-1.0, |target| target as f32),
            ),
            _ => None,
        }
    }
    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        if opcode == crate::midi_clip::CMD_LOAD_PATTERN_SLOT {
            return self.0.load_pattern_slot_command(args);
        }
        self.0.apply_command(opcode, args)
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn tail_samples(&self) -> Option<u32> {
        None
    }
}

pub struct MidiClipFactory(CustomNodeSpec);
pub fn midi_clip_factory() -> MidiClipFactory {
    use crate::midi_clip::*;
    MidiClipFactory(CustomNodeSpec {
        type_id: "manifold/midi-clip".into(),
        display_name: "MIDI Clip".into(),
        version: "1.0.0".into(),
        inputs: vec![
            CustomPortSpec::control("phase"),
            CustomPortSpec::control("trigger"),
        ],
        outputs: vec![
            CustomPortSpec::midi("midi"),
            CustomPortSpec::control("phase"),
        ],
        parameters: vec![
            param(PARAM_PLAY, "play", "Play", 0.0, 1.0, 1.0, "", true),
            param(
                PARAM_LENGTH_BEATS,
                "lengthBeats",
                "Length",
                0.5,
                1024.0,
                4.0,
                "beats",
                false,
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
            param(
                PARAM_VEL_SCALE,
                "velScale",
                "Vel Scale",
                0.0,
                2.0,
                1.0,
                "x",
                false,
            ),
            param(
                PARAM_GATE_SCALE,
                "gateScale",
                "Gate",
                0.1,
                2.0,
                1.0,
                "x",
                false,
            ),
            param(PARAM_PRESET, "preset", "Pattern", 0.0, 4.0, 1.0, "", true),
            param(
                PARAM_PATTERN_SLOT,
                "patternSlot",
                "Launch",
                0.0,
                15.0,
                0.0,
                "",
                true,
            ),
            param(
                PARAM_SWING_GRID,
                "swingGrid",
                "Swing Grid",
                0.0,
                1.0,
                0.0,
                "",
                true,
            ),
        ],
    })
}
impl CustomNodeFactory for MidiClipFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let slots = config
            .get_f32("slots")
            .map(|v| v.round() as usize)
            .unwrap_or(crate::midi_clip::DEFAULT_PATTERN_SLOTS);
        Ok(Box::new(MidiClipNode(
            crate::midi_clip::MidiClip::with_slots(sample_rate, slots),
        )))
    }
}

// ---------------------------------------------------------------------------
// manifold/automation-lane
// ---------------------------------------------------------------------------
struct AutomationLaneNode(crate::automation_lane::AutomationLane);
impl CustomNode for AutomationLaneNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let span = ctx.transport_span();
        let phase_in = ctx.connected_input_control(0);
        let trigger_in = ctx.connected_input_control(1);
        let Some(out) = ctx.output_control(0) else {
            return;
        };
        self.0.process_control_ext(span, phase_in, trigger_in, out);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        let valid_slot = matches!(
            (slot, meta),
            (0, [1.0, ..]) | (1, [2.0, 0.0, ..]) | (2, [2.0, 1.0, ..])
        );
        valid_slot && kind == resource::OPAQUE_STATE && self.0.receive_patterns(meta, data)
    }
    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => self
                .0
                .has_pattern_bank()
                .then(|| self.0.active_pattern_slot() as f32),
            1 => self
                .0
                .has_pattern_bank()
                .then(|| f32::from(self.0.pattern_swap_pending())),
            2 => Some(f32::from(self.0.deadline_active())),
            3 => Some(self.0.deadline_progress()),
            _ => None,
        }
    }
    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        self.0.apply_command(opcode, args)
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn tail_samples(&self) -> Option<u32> {
        None
    }
}

pub struct AutomationLaneFactory(CustomNodeSpec);
pub fn automation_lane_factory() -> AutomationLaneFactory {
    use crate::automation_lane::*;
    AutomationLaneFactory(CustomNodeSpec {
        type_id: "manifold/automation-lane".into(),
        display_name: "Automation Lane".into(),
        version: "1.0.0".into(),
        inputs: vec![
            CustomPortSpec::control("phase"),
            CustomPortSpec::control("trigger"),
        ],
        outputs: vec![CustomPortSpec::control("cv")],
        parameters: vec![
            param(
                PARAM_LENGTH_BEATS,
                "lengthBeats",
                "Length",
                0.5,
                1024.0,
                4.0,
                "beats",
                false,
            ),
            param(
                PARAM_MIN_OUT,
                "minOut",
                "Min",
                -20_000.0,
                20_000.0,
                0.0,
                "",
                false,
            ),
            param(
                PARAM_MAX_OUT,
                "maxOut",
                "Max",
                -20_000.0,
                20_000.0,
                1.0,
                "",
                false,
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
            param(
                PARAM_SMOOTH_MS,
                "smoothMs",
                "Smooth",
                0.0,
                100.0,
                4.0,
                "ms",
                false,
            ),
            param(PARAM_LOOP, "loopEnabled", "Loop", 0.0, 1.0, 1.0, "", true),
            param(PARAM_PRESET, "preset", "Curve", 0.0, 5.0, 3.0, "", true),
            param(
                PARAM_PATTERN_SLOT,
                "patternSlot",
                "Launch",
                0.0,
                1.0,
                0.0,
                "",
                true,
            ),
        ],
    })
}
impl CustomNodeFactory for AutomationLaneFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(AutomationLaneNode(
            crate::automation_lane::AutomationLane::new(sample_rate),
        )))
    }
}

// ---------------------------------------------------------------------------
// manifold/loudness-meter
// ---------------------------------------------------------------------------
struct LoudnessMeterNode(crate::loudness_meter::LoudnessMeter);
impl CustomNode for LoudnessMeterNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar(input, output);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn meter(&self, band: usize) -> Option<f32> {
        self.0.meter(band)
    }
    fn reset(&mut self) {
        self.0.reset();
    }
}

pub struct LoudnessMeterFactory(CustomNodeSpec);
pub fn loudness_meter_factory() -> LoudnessMeterFactory {
    use crate::loudness_meter::*;
    LoudnessMeterFactory(CustomNodeSpec {
        type_id: "manifold/loudness-meter".into(),
        display_name: "Loudness Meter (R128)".into(),
        version: "1.0.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("audio")],
        parameters: vec![
            param(
                PARAM_RESET_INTEGRATED,
                "resetIntegrated",
                "Reset",
                0.0,
                1.0,
                0.0,
                "",
                true,
            ),
            param(
                PARAM_TARGET_LUFS,
                "targetLufs",
                "Target",
                -24.0,
                -6.0,
                -14.0,
                "LUFS",
                false,
            ),
        ],
    })
}
impl CustomNodeFactory for LoudnessMeterFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn always_active(&self) -> bool {
        true
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(LoudnessMeterNode(
            crate::loudness_meter::LoudnessMeter::new(sample_rate),
        )))
    }
}

// ---------------------------------------------------------------------------
// manifold/crossfade-router
// ---------------------------------------------------------------------------
struct CrossfadeRouterNode(crate::crossfade_router::CrossfadeRouter);
impl CustomNode for CrossfadeRouterNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let inputs = [
            ctx.input_audio(0),
            ctx.input_audio(1),
            ctx.input_audio(2),
            ctx.input_audio(3),
        ];
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar(inputs, output);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn reset(&mut self) {
        self.0.reset();
    }
}

pub struct CrossfadeRouterFactory(CustomNodeSpec);
pub fn crossfade_router_factory() -> CrossfadeRouterFactory {
    use crate::crossfade_router::*;
    CrossfadeRouterFactory(CustomNodeSpec {
        type_id: "manifold/crossfade-router".into(),
        display_name: "Crossfade Router".into(),
        version: "1.0.0".into(),
        inputs: vec![
            CustomPortSpec::audio("a"),
            CustomPortSpec::audio("b"),
            CustomPortSpec::audio("c"),
            CustomPortSpec::audio("d"),
        ],
        outputs: vec![CustomPortSpec::audio("audio")],
        parameters: vec![
            param(
                PARAM_POSITION,
                "position",
                "Scene A-D",
                0.0,
                3.0,
                0.0,
                "",
                false,
            ),
            param(PARAM_DIM, "dim", "Dim -20dB", 0.0, 1.0, 0.0, "", true),
            param(PARAM_MONO, "mono", "Mono Check", 0.0, 1.0, 0.0, "", true),
            param(
                PARAM_SOLO_SIDE,
                "soloSide",
                "Solo Side",
                0.0,
                1.0,
                0.0,
                "",
                true,
            ),
            param(
                PARAM_GAIN_DB,
                "gainDb",
                "Gain",
                -24.0,
                12.0,
                0.0,
                "dB",
                false,
            ),
            param(PARAM_MUTE, "mute", "Mute", 0.0, 1.0, 0.0, "", true),
        ],
    })
}
impl CustomNodeFactory for CrossfadeRouterFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(CrossfadeRouterNode(
            crate::crossfade_router::CrossfadeRouter::new(sample_rate),
        )))
    }
}

pub fn register_all(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register_or_match(channel_strip_factory())?;
    registry.register_or_match(bus_mixer_factory())?;
    registry.register_or_match(clip_player_factory())?;
    registry.register_or_match(midi_clip_factory())?;
    registry.register_or_match(automation_lane_factory())?;
    registry.register_or_match(loudness_meter_factory())?;
    registry.register_or_match(crossfade_router_factory())?;
    Ok(())
}

#[cfg(all(feature = "module", target_arch = "wasm32"))]
manifold_node::export_node_module!(
    crate::warm::warm(channel_strip_factory),
    crate::warm::warm(bus_mixer_factory),
    crate::warm::warm(clip_player_factory),
    crate::warm::warm(midi_clip_factory),
    crate::warm::warm(automation_lane_factory),
    crate::warm::warm(loudness_meter_factory),
    crate::warm::warm(crossfade_router_factory),
);

#[cfg(all(feature = "module", not(target_arch = "wasm32")))]
manifold_node::export_node_module!(
    channel_strip_factory,
    bus_mixer_factory,
    clip_player_factory,
    midi_clip_factory,
    automation_lane_factory,
    loudness_meter_factory,
    crossfade_router_factory,
);
