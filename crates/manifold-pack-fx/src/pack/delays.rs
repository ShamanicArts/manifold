use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, GraphError, NodeCapabilities,
};

use super::{LIVE_STATE_CAPABILITIES, STEREO_CAPABILITIES, param, sibling, tail_for_seconds};

struct MultitapDelayNode(crate::multitap_delay::MultitapDelay, u32);
impl CustomNode for MultitapDelayNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        let _ = frames;
        self.0.process_planar(input, output);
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
    fn apply_command(&mut self, opcode: u32, _args: &[f32]) -> bool {
        if opcode == crate::tail::CMD_CLEAR_TAIL {
            self.0.trigger_clear_tail();
            true
        } else {
            false
        }
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(self.1)
    }
}

pub struct MultitapDelayFactory(CustomNodeSpec);
impl CustomNodeFactory for MultitapDelayFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = (config, max_frames);
        Ok(Box::new(MultitapDelayNode(
            crate::multitap_delay::MultitapDelay::new(sr, crate::multitap_delay::DEFAULTS),
            tail_for_seconds(sr, 4.0),
        )))
    }
}

pub fn multitap_delay_factory() -> MultitapDelayFactory {
    MultitapDelayFactory(CustomNodeSpec {
        type_id: "manifold/multitap-delay".into(),
        display_name: "Multitap Delay".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "taps", 1.0_f32, 8.0_f32, 4.0_f32, true),
            param(1, "feedback", 0.0_f32, 0.95_f32, 0.3_f32, false),
            param(2, "mix", 0.0_f32, 1.0_f32, 0.5_f32, false),
            param(3, "tap1TimeMs", 1.0_f32, 3000.0_f32, 120.0_f32, false),
            param(4, "tap1Gain", 0.0_f32, 1.0_f32, 0.5_f32, false),
            param(5, "tap1Pan", -1.0_f32, 1.0_f32, -0.5_f32, false),
            param(6, "tap2TimeMs", 1.0_f32, 3000.0_f32, 240.0_f32, false),
            param(7, "tap2Gain", 0.0_f32, 1.0_f32, 0.25_f32, false),
            param(8, "tap2Pan", -1.0_f32, 1.0_f32, 0.5_f32, false),
            param(9, "tap3TimeMs", 1.0_f32, 3000.0_f32, 360.0_f32, false),
            param(10, "tap3Gain", 0.0_f32, 1.0_f32, 1.0_f32 / 6.0, false),
            param(11, "tap3Pan", -1.0_f32, 1.0_f32, -0.5_f32, false),
            param(12, "tap4TimeMs", 1.0_f32, 3000.0_f32, 480.0_f32, false),
            param(13, "tap4Gain", 0.0_f32, 1.0_f32, 0.125_f32, false),
            param(14, "tap4Pan", -1.0_f32, 1.0_f32, 0.5_f32, false),
            param(15, "tap5TimeMs", 1.0_f32, 3000.0_f32, 600.0_f32, false),
            param(16, "tap5Gain", 0.0_f32, 1.0_f32, 0.1_f32, false),
            param(17, "tap5Pan", -1.0_f32, 1.0_f32, -0.5_f32, false),
            param(18, "tap6TimeMs", 1.0_f32, 3000.0_f32, 720.0_f32, false),
            param(19, "tap6Gain", 0.0_f32, 1.0_f32, 1.0_f32 / 12.0, false),
            param(20, "tap6Pan", -1.0_f32, 1.0_f32, 0.5_f32, false),
            param(21, "tap7TimeMs", 1.0_f32, 3000.0_f32, 840.0_f32, false),
            param(22, "tap7Gain", 0.0_f32, 1.0_f32, 1.0_f32 / 14.0, false),
            param(23, "tap7Pan", -1.0_f32, 1.0_f32, -0.5_f32, false),
            param(24, "tap8TimeMs", 1.0_f32, 3000.0_f32, 960.0_f32, false),
            param(25, "tap8Gain", 0.0_f32, 1.0_f32, 0.0625_f32, false),
            param(26, "tap8Pan", -1.0_f32, 1.0_f32, 0.5_f32, false),
        ],
    })
}

struct ReverseDelayNode(crate::reverse_delay::ReverseDelay, u32);
impl CustomNode for ReverseDelayNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let tr = ctx.transport();
        if tr.valid && self.0.target_parameter(4).is_some_and(|v| v >= 0.5) {
            self.0.set_parameter(6, tr.tempo_bpm as f32);
        }
        let frames = ctx.frames();
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        let _ = frames;
        self.0.process_planar(input, output);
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
    fn apply_command(&mut self, opcode: u32, _args: &[f32]) -> bool {
        if opcode == crate::tail::CMD_CLEAR_TAIL {
            self.0.trigger_clear_tail();
            true
        } else {
            false
        }
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(self.1)
    }
}

pub struct ReverseDelayFactory(CustomNodeSpec);
impl CustomNodeFactory for ReverseDelayFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = (config, max_frames);
        Ok(Box::new(ReverseDelayNode(
            crate::reverse_delay::ReverseDelay::new(sr, crate::reverse_delay::DEFAULTS),
            tail_for_seconds(sr, 4.0),
        )))
    }
}

pub fn reverse_delay_factory() -> ReverseDelayFactory {
    ReverseDelayFactory(CustomNodeSpec {
        type_id: "manifold/reverse-delay".into(),
        display_name: "Reverse Delay".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "timeMs", 50.0_f32, 2000.0_f32, 420.0_f32, false),
            param(1, "windowMs", 20.0_f32, 400.0_f32, 120.0_f32, false),
            param(2, "feedback", 0.0_f32, 0.95_f32, 0.35_f32, false),
            param(3, "mix", 0.0_f32, 1.0_f32, 0.5_f32, false),
            param(4, "tempoSync", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(5, "division", 0.0_f32, 10.0_f32, 3.0_f32, true),
            param(6, "tempoBpm", 20.0_f32, 300.0_f32, 120.0_f32, false),
            param(7, "stereoSpread", 0.0_f32, 1.0_f32, 0.0_f32, false),
        ],
    })
}

struct StereoDelayNode {
    inner: crate::stereo_delay::StereoDelay,
    tail: u32,
    stereo_mix: bool,
    mix_l: f32,
    mix_r: f32,
}
impl CustomNode for StereoDelayNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let tr = ctx.transport();
        if tr.valid && self.inner.target_parameter(12).is_some_and(|v| v >= 0.5) {
            self.inner.set_parameter(15, tr.tempo_bpm as f32);
        }
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some([out_l, out_r]) = ctx.output_audio(0) else {
            return;
        };
        self.inner.process_planar(input, [out_l, out_r]);
        if self.stereo_mix {
            let [in_l, in_r] = input;
            let n = out_l.len().min(out_r.len()).min(in_l.len()).min(in_r.len());
            let dry_l = 1.0 - self.mix_l;
            let wet_l = self.mix_l;
            let dry_r = 1.0 - self.mix_r;
            let wet_r = self.mix_r;
            for i in 0..n {
                out_l[i] = in_l[i] * dry_l + out_l[i] * wet_l;
                out_r[i] = in_r[i] * dry_r + out_r[i] * wet_r;
            }
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id == 7 {
            if !value.is_finite() {
                return false;
            }
            let clamped = value.clamp(0.0, 1.0);
            self.stereo_mix = false;
            self.mix_l = clamped;
            self.mix_r = clamped;
        }
        self.inner.set_parameter(id, value)
    }
    fn set_parameter_stereo(&mut self, id: u32, left: f32, right: f32) -> bool {
        if !left.is_finite() || !right.is_finite() {
            return false;
        }
        if (left - right).abs() <= 1e-6 {
            return self.set_parameter(id, left);
        }
        match id {
            7 => {
                self.stereo_mix = true;
                self.mix_l = left.clamp(0.0, 1.0);
                self.mix_r = right.clamp(0.0, 1.0);
                self.inner.set_parameter(7, 1.0)
            }
            0 => {
                let ok_l = self.inner.set_parameter(0, left);
                let ok_r = self.inner.set_parameter(1, right);
                ok_l && ok_r
            }
            _ => self.inner.set_parameter(id, 0.5 * (left + right)),
        }
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        if id == 7 && self.stereo_mix {
            return Some(0.5 * (self.mix_l + self.mix_r));
        }
        self.inner.target_parameter(id)
    }
    fn reset(&mut self) {
        self.inner.reset();
    }
    fn apply_command(&mut self, opcode: u32, _args: &[f32]) -> bool {
        if opcode == crate::tail::CMD_CLEAR_TAIL {
            self.inner.trigger_clear_tail();
            true
        } else {
            false
        }
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(self.tail)
    }
}

pub struct StereoDelayFactory(CustomNodeSpec);
impl CustomNodeFactory for StereoDelayFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        STEREO_CAPABILITIES
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = (config, max_frames);
        Ok(Box::new(StereoDelayNode {
            inner: crate::stereo_delay::StereoDelay::new(sr, crate::stereo_delay::defaults()),
            tail: tail_for_seconds(sr, 4.0),
            stereo_mix: false,
            mix_l: 0.5,
            mix_r: 0.5,
        }))
    }
}

pub fn stereo_delay_factory() -> StereoDelayFactory {
    StereoDelayFactory(CustomNodeSpec {
        type_id: "manifold/stereo-delay".into(),
        display_name: "Stereo Delay".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "leftTimeMs", 1.0_f32, 5000.0_f32, 250.0_f32, false),
            param(1, "rightTimeMs", 1.0_f32, 5000.0_f32, 375.0_f32, false),
            param(2, "feedback", 0.0_f32, 1.2_f32, 0.3_f32, false),
            param(3, "crossfeed", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(4, "lowpassEnabled", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(5, "cutoffHz", 20.0_f32, 20000.0_f32, 4000.0_f32, false),
            param(7, "mix", 0.0_f32, 1.0_f32, 0.5_f32, false),
            param(8, "pingPong", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(9, "width", 0.0_f32, 1.0_f32, 1.0_f32, false),
            param(10, "freeze", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(11, "ducking", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(12, "tempoSync", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(13, "leftDivision", 0.0_f32, 10.0_f32, 3.0_f32, true),
            param(14, "rightDivision", 0.0_f32, 10.0_f32, 6.0_f32, true),
            param(15, "tempoBpm", 20.0_f32, 300.0_f32, 120.0_f32, false),
        ],
    })
}

struct StutterNode(crate::stutter::Stutter, u32);
impl CustomNode for StutterNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        self.0.apply_host_transport(ctx.transport());
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let trigger = ctx.connected_input_control(1);
        let gate = ctx.connected_input_control(2);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar_with_cv(input, trigger, gate, output);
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
    fn apply_command(&mut self, opcode: u32, _args: &[f32]) -> bool {
        if opcode == crate::tail::CMD_CLEAR_TAIL {
            self.0.trigger_clear_tail();
            true
        } else {
            false
        }
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(self.1)
    }
}

pub struct StutterFactory(CustomNodeSpec);
impl CustomNodeFactory for StutterFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = (config, max_frames);
        Ok(Box::new(StutterNode(
            crate::stutter::Stutter::new(sr, max_frames, crate::stutter::DEFAULTS),
            tail_for_seconds(sr, 4.0),
        )))
    }
}

pub fn stutter_factory() -> StutterFactory {
    StutterFactory(CustomNodeSpec {
        type_id: "manifold/stutter".into(),
        display_name: "Stutter".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::control("trigger"),
            CustomPortSpec::control("gate"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "lengthBeats", 0.015625_f32, 8.0_f32, 0.5_f32, false),
            param(1, "gate", 0.0_f32, 1.0_f32, 0.8_f32, false),
            param(2, "filterDecay", 0.0_f32, 1.0_f32, 0.3_f32, false),
            param(3, "pitchDecay", 0.0_f32, 1.0_f32, 0.2_f32, false),
            param(4, "probability", 0.0_f32, 1.0_f32, 0.5_f32, false),
            param(5, "pattern", 0.0_f32, 255.0_f32, 255.0_f32, true),
            param(6, "tempoBpm", 20.0_f32, 300.0_f32, 120.0_f32, false),
            param(7, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
            param(8, "tempoSync", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(9, "triggerMode", 0.0_f32, 2.0_f32, 0.0_f32, true),
            param(10, "holdMode", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(
                11,
                "pitchRampSemitones",
                -24.0_f32,
                24.0_f32,
                0.0_f32,
                false,
            ),
            param(12, "filterMode", 0.0_f32, 2.0_f32, 0.0_f32, true),
            param(13, "stereoSpread", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(14, "rateRamp", 0.0_f32, 1.0_f32, 0.0_f32, false),
        ],
    })
}

struct ModDelayNode {
    delay: crate::mod_delay::ModDelay,
    tail: u32,
    send_l: Vec<f32>,
    send_r: Vec<f32>,
}

impl CustomNode for ModDelayNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let tr = ctx.transport();
        if tr.valid {
            self.delay.set_host_bpm(tr.tempo_bpm);
        }
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let insert = ctx.input_audio(1);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        let n = frames.min(self.send_l.len()).min(self.send_r.len());
        self.delay.process_planar(
            input,
            insert,
            output,
            Some([&mut self.send_l[..n], &mut self.send_r[..n]]),
        );
        if let Some([send_out_l, send_out_r]) = ctx.output_audio(1) {
            let m = n.min(send_out_l.len()).min(send_out_r.len());
            send_out_l[..m].copy_from_slice(&self.send_l[..m]);
            send_out_r[..m].copy_from_slice(&self.send_r[..m]);
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.delay.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.delay.target_parameter(id)
    }
    fn reset(&mut self) {
        self.delay.reset();
    }
    fn apply_command(&mut self, opcode: u32, _args: &[f32]) -> bool {
        if opcode == crate::tail::CMD_CLEAR_TAIL {
            self.delay.trigger_clear_tail();
            true
        } else {
            false
        }
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(self.tail)
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous)
            .is_some_and(|prev| self.delay.transfer_processing_state_from(&mut prev.delay))
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct ModDelayFactory(CustomNodeSpec);
impl CustomNodeFactory for ModDelayFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        LIVE_STATE_CAPABILITIES
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let cap = max_frames.max(256);
        let max_delay_ms = config
            .get_f32("maxDelayMs")
            .unwrap_or(crate::mod_delay::MAX_DELAY_MS);
        Ok(Box::new(ModDelayNode {
            delay: crate::mod_delay::ModDelay::new(sr, max_delay_ms, crate::mod_delay::DEFAULTS),
            tail: tail_for_seconds(sr, 6.0),
            send_l: vec![0.0; cap],
            send_r: vec![0.0; cap],
        }))
    }
}

pub fn mod_delay_factory() -> ModDelayFactory {
    ModDelayFactory(CustomNodeSpec {
        type_id: "manifold/mod-delay".into(),
        display_name: "Mod Delay".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::audio("insert"),
        ],
        outputs: vec![CustomPortSpec::audio("out"), CustomPortSpec::audio("send")],
        parameters: vec![
            param(0, "timeLeftMs", 1.0_f32, 5000.0_f32, 250.0_f32, false),
            param(1, "timeRightMs", 1.0_f32, 5000.0_f32, 375.0_f32, false),
            param(2, "feedback", 0.0_f32, 1.15_f32, 0.45_f32, false),
            param(3, "pingPong", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(4, "mode", 0.0_f32, 1.0_f32, 1.0_f32, true),
            param(5, "modRateHz", 0.05_f32, 8.0_f32, 0.6_f32, false),
            param(6, "modDepthMs", 0.0_f32, 12.0_f32, 0.8_f32, false),
            param(7, "lowCutHz", 20.0_f32, 2000.0_f32, 80.0_f32, false),
            param(8, "highCutHz", 800.0_f32, 20000.0_f32, 8000.0_f32, false),
            param(9, "saturation", 0.0_f32, 1.0_f32, 0.15_f32, false),
            param(10, "sync", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(11, "divLeft", 0.0_f32, 11.0_f32, 5.0_f32, true),
            param(12, "divRight", 0.0_f32, 11.0_f32, 6.0_f32, true),
            param(13, "freeze", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(14, "mix", 0.0_f32, 1.0_f32, 0.4_f32, false),
            param(15, "insertMix", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(16, "drift", 0.0_f32, 1.0_f32, 0.2_f32, false),
        ],
    })
}

struct TimeShaperNode(crate::time_shaper::TimeShaper, u32);
impl CustomNode for TimeShaperNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        self.0.apply_host_transport(ctx.transport());
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let time_cv = ctx.input_control(1);
        let stop_cv = ctx.input_control(2);
        let Some(mut output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar(&input, time_cv, stop_cv, &mut output);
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
    fn tail_samples(&self) -> Option<u32> {
        Some(self.1)
    }
}

pub struct TimeShaperFactory(CustomNodeSpec);
impl CustomNodeFactory for TimeShaperFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(TimeShaperNode(
            crate::time_shaper::TimeShaper::new(sr, crate::time_shaper::DEFAULTS),
            tail_for_seconds(sr, 2.0),
        )))
    }
}

pub fn time_shaper_factory() -> TimeShaperFactory {
    TimeShaperFactory(CustomNodeSpec {
        type_id: "manifold/time-shaper".into(),
        display_name: "Time Shaper".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::control("timeCv"),
            CustomPortSpec::control("stopCv"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "mode", 0.0_f32, 3.0_f32, 0.0_f32, true),
            param(1, "tempo", 20.0_f32, 300.0_f32, 120.0_f32, false),
            param(2, "windowBeats", 0.125_f32, 4.0_f32, 1.0_f32, false),
            param(3, "timeOffset", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(4, "stop", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(5, "brakeMs", 20.0_f32, 2000.0_f32, 450.0_f32, false),
            param(6, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
        ],
    })
}

struct MultibandSplitNode {
    dsp: crate::multiband_split::MultibandSplit,
    low_l: Vec<f32>,
    low_r: Vec<f32>,
    mid_l: Vec<f32>,
    mid_r: Vec<f32>,
    high_l: Vec<f32>,
    high_r: Vec<f32>,
    tail: u32,
}

impl CustomNode for MultibandSplitNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames().min(self.low_l.len());
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        {
            let mut low_buf = [&mut self.low_l[..frames], &mut self.low_r[..frames]];
            let mut mid_buf = [&mut self.mid_l[..frames], &mut self.mid_r[..frames]];
            let mut high_buf = [&mut self.high_l[..frames], &mut self.high_r[..frames]];
            self.dsp.process_split(
                &input,
                Some(&mut low_buf),
                Some(&mut mid_buf),
                Some(&mut high_buf),
            );
        }
        if let Some([l, r]) = ctx.output_audio(0) {
            let n = frames.min(l.len()).min(r.len());
            l[..n].copy_from_slice(&self.low_l[..n]);
            r[..n].copy_from_slice(&self.low_r[..n]);
        }
        if let Some([l, r]) = ctx.output_audio(1) {
            let n = frames.min(l.len()).min(r.len());
            l[..n].copy_from_slice(&self.mid_l[..n]);
            r[..n].copy_from_slice(&self.mid_r[..n]);
        }
        if let Some([l, r]) = ctx.output_audio(2) {
            let n = frames.min(l.len()).min(r.len());
            l[..n].copy_from_slice(&self.high_l[..n]);
            r[..n].copy_from_slice(&self.high_r[..n]);
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.dsp.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.dsp.target_parameter(id)
    }
    fn reset(&mut self) {
        self.dsp.reset();
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(self.tail)
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous).is_some_and(|prev| self.dsp.transfer_state_from(&prev.dsp))
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct MultibandSplitFactory(CustomNodeSpec);
impl CustomNodeFactory for MultibandSplitFactory {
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
        let cap = max_frames.max(4096);
        Ok(Box::new(MultibandSplitNode {
            dsp: crate::multiband_split::MultibandSplit::new(sr, crate::multiband_split::DEFAULTS),
            low_l: vec![0.0; cap],
            low_r: vec![0.0; cap],
            mid_l: vec![0.0; cap],
            mid_r: vec![0.0; cap],
            high_l: vec![0.0; cap],
            high_r: vec![0.0; cap],
            tail: tail_for_seconds(sr, 0.1),
        }))
    }
}

pub fn multiband_split_factory() -> MultibandSplitFactory {
    MultibandSplitFactory(CustomNodeSpec {
        type_id: "manifold/multiband-split".into(),
        display_name: "Multiband Split".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![
            CustomPortSpec::audio("low"),
            CustomPortSpec::audio("mid"),
            CustomPortSpec::audio("high"),
        ],
        parameters: vec![
            param(0, "lowHz", 40.0_f32, 1200.0_f32, 220.0_f32, false),
            param(1, "highHz", 800.0_f32, 12000.0_f32, 2800.0_f32, false),
        ],
    })
}

#[cfg(test)]
mod time_shaper_transport_tests {
    use super::*;
    use manifold_node::{MAX_CUSTOM_PORTS, SignalKind, TransportState};

    fn run_time_shaper(
        node: &mut dyn CustomNode,
        sr: f32,
        in_l: &[f32],
        in_r: &[f32],
        out_l: &mut [f32],
        out_r: &mut [f32],
        transport: TransportState,
    ) {
        let frames = in_l.len();
        let mut in_sigs = [SignalKind::Control; MAX_CUSTOM_PORTS];
        in_sigs[0] = SignalKind::Audio;
        let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let zero = [0.0f32; 1];
        let mut in_left: [&[f32]; MAX_CUSTOM_PORTS] = [&zero; MAX_CUSTOM_PORTS];
        let mut in_right: [&[f32]; MAX_CUSTOM_PORTS] = [&zero; MAX_CUSTOM_PORTS];
        in_left[0] = in_l;
        in_right[0] = in_r;
        let mut extra = Vec::new();
        let mut ctx = CustomProcessCtx::new(
            frames, sr, frames, 1, in_sigs, in_left, in_right, 1, out_sigs, out_l, out_r,
            &mut extra,
        )
        .with_transport(transport);
        node.process(&mut ctx);
    }

    #[test]
    fn pc063d_time_shaper_locks_to_transport_tempo_and_ppq_and_falls_back_when_invalid() {
        let sr = 48_000.0f32;
        let factory = time_shaper_factory();

        // 1. Tempo + PPQ lock matches an equivalent manual-tempo node and is partition-invariant
        //    across beat/bar boundaries in both HalfTime (mode 2) and Reverse (mode 3).
        for mode in [2.0f32, 3.0f32] {
            let mut synced_whole = factory
                .prepare(&CustomNodeConfig::default(), sr, 24_000)
                .unwrap();
            let mut synced_split = factory
                .prepare(&CustomNodeConfig::default(), sr, 256)
                .unwrap();
            let mut manual_180 = factory
                .prepare(&CustomNodeConfig::default(), sr, 24_000)
                .unwrap();
            let mut manual_120 = factory
                .prepare(&CustomNodeConfig::default(), sr, 24_000)
                .unwrap();

            for n in [
                &mut synced_whole,
                &mut synced_split,
                &mut manual_180,
                &mut manual_120,
            ] {
                assert!(n.set_parameter(0, mode)); // HalfTime / Reverse
                assert!(n.set_parameter(1, 120.0)); // Manual fallback tempo = 120 BPM
                assert!(n.set_parameter(2, 0.5)); // 0.5-beat window
                assert!(n.set_parameter(6, 1.0)); // 100% wet
            }
            assert!(manual_180.set_parameter(1, 180.0));

            let total = 20_480usize;
            let input: Vec<f32> = (0..total)
                .map(|i| {
                    let f = 180.0 + (i as f32 / total as f32) * 520.0;
                    (std::f32::consts::TAU * f * i as f32 / sr).sin() * 0.5
                })
                .collect();

            // Start synced nodes at bar 1 beat 3.75 so processing crosses the bar boundary (4.0).
            let start_ppq = 3.75f64;
            let host_bpm = 180.0f64;
            let tr_start = TransportState {
                playing: true,
                tempo_bpm: host_bpm,
                ppq_position: start_ppq,
                bar_start_ppq: 0.0,
                time_sig_num: 4,
                time_sig_den: 4,
                valid: true,
            };

            let (mut whole_l, mut whole_r) = (vec![0.0f32; total], vec![0.0f32; total]);
            run_time_shaper(
                synced_whole.as_mut(),
                sr,
                &input,
                &input,
                &mut whole_l,
                &mut whole_r,
                tr_start,
            );

            let (mut split_l, mut split_r) = (vec![0.0f32; total], vec![0.0f32; total]);
            let beat_samples = (60.0 / host_bpm) * f64::from(sr);
            let block = 256usize;
            for offset in (0..total).step_by(block) {
                let tr = TransportState {
                    ppq_position: start_ppq + (offset as f64 / beat_samples),
                    ..tr_start
                };
                run_time_shaper(
                    synced_split.as_mut(),
                    sr,
                    &input[offset..offset + block],
                    &input[offset..offset + block],
                    &mut split_l[offset..offset + block],
                    &mut split_r[offset..offset + block],
                    tr,
                );
            }

            let part_err = whole_l
                .iter()
                .zip(&split_l)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(
                part_err < 1e-5,
                "mode {mode}: TimeShaper transport sync diverged across block partitions & bar boundary (err={part_err})"
            );

            // Synced node starting at ppq=4.0 (bar downbeat, phase 0.0) at 180 BPM must match
            // manual 180 BPM and differ clearly from manual 120 BPM.
            synced_whole.reset();
            let tr_bar = TransportState {
                ppq_position: 4.0,
                bar_start_ppq: 4.0,
                ..tr_start
            };
            run_time_shaper(
                synced_whole.as_mut(),
                sr,
                &input,
                &input,
                &mut whole_l,
                &mut whole_r,
                tr_bar,
            );
            let (mut m180_l, mut m180_r) = (vec![0.0f32; total], vec![0.0f32; total]);
            run_time_shaper(
                manual_180.as_mut(),
                sr,
                &input,
                &input,
                &mut m180_l,
                &mut m180_r,
                TransportState::inactive(),
            );
            let (mut m120_l, mut m120_r) = (vec![0.0f32; total], vec![0.0f32; total]);
            run_time_shaper(
                manual_120.as_mut(),
                sr,
                &input,
                &input,
                &mut m120_l,
                &mut m120_r,
                TransportState::inactive(),
            );
            let err_vs_180 = whole_l
                .iter()
                .zip(&m180_l)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            let diff_vs_120 = whole_l[10_000..]
                .iter()
                .zip(&m120_l[10_000..])
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(
                err_vs_180 < 1e-5,
                "mode {mode}: synced 180 BPM at ppq=4.0 must match manual 180 BPM (err={err_vs_180})"
            );
            assert!(
                diff_vs_120 > 0.05,
                "mode {mode}: synced 180 BPM did not override manual 120 BPM (diff={diff_vs_120})"
            );
            // Manual tempo parameter target must never be clobbered by host transport.
            assert_eq!(synced_whole.parameter_target(1), Some(120.0));
        }

        // 2. When transport transitions from valid -> invalid, TimeShaper falls back to manual tempo.
        let mut fallback = factory
            .prepare(&CustomNodeConfig::default(), sr, 4096)
            .unwrap();
        let mut ref_manual = factory
            .prepare(&CustomNodeConfig::default(), sr, 4096)
            .unwrap();
        for n in [&mut fallback, &mut ref_manual] {
            assert!(n.set_parameter(0, 0.0)); // TimeCurve
            assert!(n.set_parameter(1, 90.0)); // Manual 90 BPM
            assert!(n.set_parameter(2, 1.0));
            assert!(n.set_parameter(3, 0.5)); // 0.5 window delay
            assert!(n.set_parameter(6, 1.0));
        }
        let chirp: Vec<f32> = (0..4096)
            .map(|i| (std::f32::consts::TAU * (150.0 + i as f32 * 0.08) * i as f32 / sr).sin())
            .collect();
        let (mut fl, mut fr) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        let (mut rl, mut rr) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        // First block with valid 240 BPM transport (short window), then reset & run invalid transport.
        run_time_shaper(
            fallback.as_mut(),
            sr,
            &chirp,
            &chirp,
            &mut fl,
            &mut fr,
            TransportState {
                playing: true,
                tempo_bpm: 240.0,
                ppq_position: 0.0,
                bar_start_ppq: 0.0,
                time_sig_num: 4,
                time_sig_den: 4,
                valid: true,
            },
        );
        // Now drop transport.valid -> false and settle back to manual 90 BPM.
        for _ in 0..8 {
            run_time_shaper(
                fallback.as_mut(),
                sr,
                &chirp,
                &chirp,
                &mut fl,
                &mut fr,
                TransportState::inactive(),
            );
            run_time_shaper(
                ref_manual.as_mut(),
                sr,
                &chirp,
                &chirp,
                &mut rl,
                &mut rr,
                TransportState::inactive(),
            );
        }
        let fallback_err = fl[2048..]
            .iter()
            .zip(&rl[2048..])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            fallback_err < 1e-3,
            "TimeShaper failed to fall back to manual 90 BPM when !transport.valid (err={fallback_err})"
        );
    }
}
