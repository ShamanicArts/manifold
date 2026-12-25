use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, GraphError, NodeCapabilities,
};

use super::{STEREO_CAPABILITIES, param, tail_for_seconds};

struct ChorusNode {
    inner: crate::chorus::Chorus,
    inner_r: crate::chorus::Chorus,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
    tail: u32,
    stereo_mask: u32,
    stereo_split_active: bool,
}
impl CustomNode for ChorusNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        if !self.stereo_split_active {
            self.inner.process_planar(input, output);
            return;
        }
        let n = output[0]
            .len()
            .min(output[1].len())
            .min(self.scratch_l.len())
            .min(self.scratch_r.len());
        let [out_l, out_r] = output;
        self.inner
            .process_planar(input, [&mut out_l[..n], &mut self.scratch_r[..n]]);
        self.inner_r
            .process_planar(input, [&mut self.scratch_l[..n], &mut out_r[..n]]);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let ok = self.inner.set_parameter(id, value);
        if ok {
            let _ = self.inner_r.set_parameter(id, value);
            if id < 32 {
                self.stereo_mask &= !(1u32 << id);
            }
        }
        ok
    }
    fn set_parameter_stereo(&mut self, id: u32, left: f32, right: f32) -> bool {
        if !left.is_finite() || !right.is_finite() {
            return false;
        }
        if (left - right).abs() <= 1e-6 {
            return self.set_parameter(id, left);
        }
        let ok = self.inner.set_parameter(id, left);
        if ok {
            let _ = self.inner_r.set_parameter(id, right);
            if id < 32 {
                self.stereo_mask |= 1u32 << id;
            }
            self.stereo_split_active = true;
        }
        ok
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.inner.target_parameter(id)
    }
    fn reset(&mut self) {
        self.inner.reset();
        self.inner_r.reset();
        self.stereo_split_active = self.stereo_mask != 0;
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(self.tail)
    }
}

pub struct ChorusFactory(CustomNodeSpec);
impl CustomNodeFactory for ChorusFactory {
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
        let _ = config;
        let cap = max_frames.max(1);
        Ok(Box::new(ChorusNode {
            inner: crate::chorus::Chorus::new(sr, crate::chorus::defaults()),
            inner_r: crate::chorus::Chorus::new(sr, crate::chorus::defaults()),
            scratch_l: vec![0.0; cap],
            scratch_r: vec![0.0; cap],
            tail: tail_for_seconds(sr, 0.5),
            stereo_mask: 0,
            stereo_split_active: false,
        }))
    }
}

pub fn chorus_factory() -> ChorusFactory {
    ChorusFactory(CustomNodeSpec {
        type_id: "manifold/chorus".into(),
        display_name: "Chorus".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "rateHz", 0.05_f32, 10.0_f32, 0.6_f32, false),
            param(1, "depth", 0.0_f32, 1.0_f32, 0.45_f32, false),
            param(2, "voices", 1.0_f32, 4.0_f32, 3.0_f32, true),
            param(3, "spread", 0.0_f32, 1.0_f32, 0.7_f32, false),
            param(4, "feedback", 0.0_f32, 0.95_f32, 0.1_f32, false),
            param(5, "waveform", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(6, "mix", 0.0_f32, 1.0_f32, 0.5_f32, false),
        ],
    })
}

struct FrequencyShiftNode(crate::frequency_shift::FrequencyShift);
impl CustomNode for FrequencyShiftNode {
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
    fn latency_samples(&self) -> usize {
        self.0.latency_samples()
    }
}

pub struct FrequencyShiftFactory(CustomNodeSpec);
impl CustomNodeFactory for FrequencyShiftFactory {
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
        Ok(Box::new(FrequencyShiftNode(
            crate::frequency_shift::FrequencyShift::new(sr, crate::frequency_shift::DEFAULTS),
        )))
    }
}

pub fn frequency_shift_factory() -> FrequencyShiftFactory {
    FrequencyShiftFactory(CustomNodeSpec {
        type_id: "manifold/frequency-shift".into(),
        display_name: "Frequency Shift".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "shiftHz", -5000.0_f32, 5000.0_f32, 0.0_f32, false),
            param(1, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
        ],
    })
}

struct PhaserNode {
    inner: crate::phaser::Phaser,
    inner_r: crate::phaser::Phaser,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
    tail: u32,
    stereo_mask: u32,
    stereo_split_active: bool,
}
impl CustomNode for PhaserNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        if !self.stereo_split_active {
            self.inner.process_planar(input, output);
            return;
        }
        let n = output[0]
            .len()
            .min(output[1].len())
            .min(self.scratch_l.len())
            .min(self.scratch_r.len());
        let [out_l, out_r] = output;
        self.inner
            .process_planar(input, [&mut out_l[..n], &mut self.scratch_r[..n]]);
        self.inner_r
            .process_planar(input, [&mut self.scratch_l[..n], &mut out_r[..n]]);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let ok = self.inner.set_parameter(id, value);
        if ok {
            let _ = self.inner_r.set_parameter(id, value);
            if id < 32 {
                self.stereo_mask &= !(1u32 << id);
            }
        }
        ok
    }
    fn set_parameter_stereo(&mut self, id: u32, left: f32, right: f32) -> bool {
        if !left.is_finite() || !right.is_finite() {
            return false;
        }
        if (left - right).abs() <= 1e-6 {
            return self.set_parameter(id, left);
        }
        let ok = self.inner.set_parameter(id, left);
        if ok {
            let _ = self.inner_r.set_parameter(id, right);
            if id < 32 {
                self.stereo_mask |= 1u32 << id;
            }
            self.stereo_split_active = true;
        }
        ok
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.inner.target_parameter(id)
    }
    fn reset(&mut self) {
        self.inner.reset();
        self.inner_r.reset();
        self.stereo_split_active = self.stereo_mask != 0;
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(self.tail)
    }
}

pub struct PhaserFactory(CustomNodeSpec);
impl CustomNodeFactory for PhaserFactory {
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
        let _ = config;
        let cap = max_frames.max(1);
        Ok(Box::new(PhaserNode {
            inner: crate::phaser::Phaser::new(sr, crate::phaser::defaults()),
            inner_r: crate::phaser::Phaser::new(sr, crate::phaser::defaults()),
            scratch_l: vec![0.0; cap],
            scratch_r: vec![0.0; cap],
            tail: tail_for_seconds(sr, 0.5),
            stereo_mask: 0,
            stereo_split_active: false,
        }))
    }
}

pub fn phaser_factory() -> PhaserFactory {
    PhaserFactory(CustomNodeSpec {
        type_id: "manifold/phaser".into(),
        display_name: "Phaser".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "rateHz", 0.1_f32, 10.0_f32, 0.4_f32, false),
            param(1, "depth", 0.0_f32, 1.0_f32, 0.7_f32, false),
            param(2, "stages", 6.0_f32, 12.0_f32, 6.0_f32, true),
            param(3, "feedback", -0.95_f32, 0.95_f32, 0.2_f32, false),
            param(4, "spreadDegrees", 0.0_f32, 180.0_f32, 90.0_f32, false),
        ],
    })
}

struct PitchShifterNode(crate::pitch_shifter::PitchShifter, u32);
impl CustomNode for PitchShifterNode {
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
    fn tail_samples(&self) -> Option<u32> {
        Some(self.1)
    }
}

pub struct PitchShifterFactory(CustomNodeSpec);
impl CustomNodeFactory for PitchShifterFactory {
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
        Ok(Box::new(PitchShifterNode(
            crate::pitch_shifter::PitchShifter::new(sr, crate::pitch_shifter::DEFAULTS),
            tail_for_seconds(sr, 0.5),
        )))
    }
}

pub fn pitch_shifter_factory() -> PitchShifterFactory {
    PitchShifterFactory(CustomNodeSpec {
        type_id: "manifold/pitch-shifter".into(),
        display_name: "Pitch Shifter".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "pitchSemitones", -24.0_f32, 24.0_f32, 0.0_f32, false),
            param(1, "windowMs", 20.0_f32, 200.0_f32, 80.0_f32, false),
            param(2, "feedback", 0.0_f32, 0.95_f32, 0.0_f32, false),
            param(3, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
        ],
    })
}
