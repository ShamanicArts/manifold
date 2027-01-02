use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, GraphError, NodeCapabilities,
};

use super::{
    STEREO_CAPABILITIES, STEREO_RECONVERGE_SAMPLES, blend_stereo_reconverge, param,
    tail_for_seconds,
};

struct ChorusNode {
    inner: crate::chorus::Chorus,
    inner_r: crate::chorus::Chorus,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
    tail: u32,
    stereo_mask: u32,
    stereo_split_active: bool,
    reconverge_rem: usize,
    split_processed: bool,
}
impl CustomNode for ChorusNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let tr = ctx.transport();
        self.inner.apply_host_transport(tr);
        self.inner_r.apply_host_transport(tr);
        let tier = ctx.quality_tier();
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let mod_cv = ctx.connected_input_control(1);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.inner.set_quality_tier(tier);
        if !self.stereo_split_active {
            self.inner.process_planar_with_cv(input, mod_cv, output);
            return;
        }
        self.inner_r.set_quality_tier(tier);
        self.split_processed = true;
        let frames = output[0]
            .len()
            .min(output[1].len())
            .min(input[0].len())
            .min(input[1].len());
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let cap = self.scratch_l.len().min(self.scratch_r.len());
        let mut off = 0;
        while off < frames {
            let n = (frames - off).min(cap);
            let sub_in = [&in_l[off..off + n], &in_r[off..off + n]];
            let sub_cv = mod_cv.and_then(|c| c.get(off..off + n));
            if !self.stereo_split_active {
                self.inner.process_planar_with_cv(
                    sub_in,
                    sub_cv,
                    [&mut out_l[off..off + n], &mut out_r[off..off + n]],
                );
            } else {
                self.inner.process_planar_with_cv(
                    sub_in,
                    sub_cv,
                    [&mut out_l[off..off + n], &mut self.scratch_r[..n]],
                );
                self.inner_r.process_planar_with_cv(
                    sub_in,
                    sub_cv,
                    [&mut self.scratch_l[..n], &mut out_r[off..off + n]],
                );
                if self.reconverge_rem > 0 {
                    let xfade = n.min(self.reconverge_rem);
                    if blend_stereo_reconverge(
                        &mut out_r[off..off + xfade],
                        &self.scratch_r[..xfade],
                        &mut self.reconverge_rem,
                    ) {
                        if xfade < n {
                            out_r[off + xfade..off + n].copy_from_slice(&self.scratch_r[xfade..n]);
                        }
                        self.stereo_split_active = false;
                        self.split_processed = false;
                    }
                }
            }
            off += n;
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let ok = self.inner.set_parameter(id, value);
        if ok {
            let _ = self.inner_r.set_parameter(id, value);
            if id < 32 {
                self.stereo_mask &= !(1u32 << id);
            }
            if self.stereo_mask == 0 && self.stereo_split_active {
                if !self.split_processed {
                    self.stereo_split_active = false;
                    self.reconverge_rem = 0;
                } else if self.reconverge_rem == 0 {
                    self.reconverge_rem = STEREO_RECONVERGE_SAMPLES;
                }
            }
        }
        ok
    }
    fn set_parameter_stereo(&mut self, id: u32, left: f32, right: f32) -> bool {
        if !left.is_finite() || !right.is_finite() {
            return false;
        }
        if left.to_bits() == right.to_bits() || (left - right).abs() <= 1e-6 {
            return self.set_parameter(id, left);
        }
        if !self.stereo_split_active {
            self.inner_r.transfer_state_from(&self.inner);
        }
        let ok = self.inner.set_parameter(id, left);
        if ok {
            let _ = self.inner_r.set_parameter(id, right);
            self.stereo_split_active = true;
            self.reconverge_rem = 0;
            if id < 32 {
                self.stereo_mask |= 1u32 << id;
            }
        }
        ok
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.inner.target_parameter(id)
    }
    fn reset(&mut self) {
        self.inner.reset();
        self.inner_r.reset();
        self.reconverge_rem = 0;
        self.split_processed = false;
        self.stereo_split_active = self.stereo_mask != 0;
    }
    fn apply_command(&mut self, opcode: u32, _args: &[f32]) -> bool {
        if opcode == crate::tail::CMD_CLEAR_TAIL {
            self.inner.trigger_clear_tail();
            self.inner_r.trigger_clear_tail();
            true
        } else {
            false
        }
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
            reconverge_rem: 0,
            split_processed: false,
        }))
    }
}

pub fn chorus_factory() -> ChorusFactory {
    ChorusFactory(CustomNodeSpec {
        type_id: "manifold/chorus".into(),
        display_name: "Chorus".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::control("modCv"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "rateHz", 0.05_f32, 10.0_f32, 0.6_f32, false),
            param(1, "depth", 0.0_f32, 1.0_f32, 0.45_f32, false),
            param(2, "voices", 1.0_f32, 4.0_f32, 3.0_f32, true),
            param(3, "spread", 0.0_f32, 1.0_f32, 0.7_f32, false),
            param(4, "feedback", 0.0_f32, 0.95_f32, 0.1_f32, false),
            param(5, "waveform", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(6, "mix", 0.0_f32, 1.0_f32, 0.5_f32, false),
            param(7, "tempoSync", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(8, "division", 0.0_f32, 8.0_f32, 4.0_f32, true),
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
    reconverge_rem: usize,
    split_processed: bool,
}
impl CustomNode for PhaserNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let tr = ctx.transport();
        self.inner.apply_host_transport(tr);
        self.inner_r.apply_host_transport(tr);
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let mod_cv = ctx.connected_input_control(1);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        if !self.stereo_split_active {
            self.inner.process_planar_with_cv(input, mod_cv, output);
            return;
        }
        self.split_processed = true;
        let frames = output[0]
            .len()
            .min(output[1].len())
            .min(input[0].len())
            .min(input[1].len());
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let cap = self.scratch_l.len().min(self.scratch_r.len());
        let mut off = 0;
        while off < frames {
            let n = (frames - off).min(cap);
            let sub_in = [&in_l[off..off + n], &in_r[off..off + n]];
            let sub_cv = mod_cv.and_then(|c| c.get(off..off + n));
            if !self.stereo_split_active {
                self.inner.process_planar_with_cv(
                    sub_in,
                    sub_cv,
                    [&mut out_l[off..off + n], &mut out_r[off..off + n]],
                );
            } else {
                self.inner.process_planar_with_cv(
                    sub_in,
                    sub_cv,
                    [&mut out_l[off..off + n], &mut self.scratch_r[..n]],
                );
                self.inner_r.process_planar_with_cv(
                    sub_in,
                    sub_cv,
                    [&mut self.scratch_l[..n], &mut out_r[off..off + n]],
                );
                if self.reconverge_rem > 0 {
                    let xfade = n.min(self.reconverge_rem);
                    if blend_stereo_reconverge(
                        &mut out_r[off..off + xfade],
                        &self.scratch_r[..xfade],
                        &mut self.reconverge_rem,
                    ) {
                        if xfade < n {
                            out_r[off + xfade..off + n].copy_from_slice(&self.scratch_r[xfade..n]);
                        }
                        self.stereo_split_active = false;
                        self.split_processed = false;
                    }
                }
            }
            off += n;
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let ok = self.inner.set_parameter(id, value);
        if ok {
            let _ = self.inner_r.set_parameter(id, value);
            if id < 32 {
                self.stereo_mask &= !(1u32 << id);
            }
            if self.stereo_mask == 0 && self.stereo_split_active {
                if !self.split_processed {
                    self.stereo_split_active = false;
                    self.reconverge_rem = 0;
                } else if self.reconverge_rem == 0 {
                    self.reconverge_rem = STEREO_RECONVERGE_SAMPLES;
                }
            }
        }
        ok
    }
    fn set_parameter_stereo(&mut self, id: u32, left: f32, right: f32) -> bool {
        if !left.is_finite() || !right.is_finite() {
            return false;
        }
        if left.to_bits() == right.to_bits() || (left - right).abs() <= 1e-6 {
            return self.set_parameter(id, left);
        }
        if !self.stereo_split_active {
            self.inner_r.transfer_state_from(&self.inner);
        }
        let ok = self.inner.set_parameter(id, left);
        if ok {
            let _ = self.inner_r.set_parameter(id, right);
            self.stereo_split_active = true;
            self.reconverge_rem = 0;
            if id < 32 {
                self.stereo_mask |= 1u32 << id;
            }
        }
        ok
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.inner.target_parameter(id)
    }
    fn reset(&mut self) {
        self.inner.reset();
        self.inner_r.reset();
        self.reconverge_rem = 0;
        self.split_processed = false;
        self.stereo_split_active = self.stereo_mask != 0;
    }
    fn apply_command(&mut self, opcode: u32, _args: &[f32]) -> bool {
        if opcode == crate::tail::CMD_CLEAR_TAIL {
            self.inner.trigger_clear_tail();
            self.inner_r.trigger_clear_tail();
            true
        } else {
            false
        }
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
            reconverge_rem: 0,
            split_processed: false,
        }))
    }
}

pub fn phaser_factory() -> PhaserFactory {
    PhaserFactory(CustomNodeSpec {
        type_id: "manifold/phaser".into(),
        display_name: "Phaser".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::control("modCv"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "rateHz", 0.1_f32, 10.0_f32, 0.4_f32, false),
            param(1, "depth", 0.0_f32, 1.0_f32, 0.7_f32, false),
            param(2, "stages", 6.0_f32, 12.0_f32, 6.0_f32, true),
            param(3, "feedback", -0.95_f32, 0.95_f32, 0.2_f32, false),
            param(4, "spreadDegrees", 0.0_f32, 180.0_f32, 90.0_f32, false),
            param(5, "tempoSync", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(6, "division", 0.0_f32, 8.0_f32, 4.0_f32, true),
            param(7, "tempoBpm", 20.0_f32, 300.0_f32, 120.0_f32, false),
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

#[cfg(test)]
mod tests {
    use super::*;
    use manifold_node::{
        CustomNodeConfig, CustomNodeFactory, CustomProcessCtx, MAX_CUSTOM_PORTS, SignalKind,
    };

    fn run_stereo_block(
        node: &mut dyn CustomNode,
        in_l: &[f32],
        in_r: &[f32],
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) {
        let frames = in_l.len();
        let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let in_ls = [in_l; MAX_CUSTOM_PORTS];
        let in_rs = [in_r; MAX_CUSTOM_PORTS];
        let mut extra = Vec::new();
        let mut ctx = CustomProcessCtx::new(
            frames, 48_000.0, frames, 1, in_sigs, in_ls, in_rs, 1, out_sigs, out_l, out_r,
            &mut extra,
        );
        node.process(&mut ctx);
    }

    #[test]
    fn chorus_and_phaser_first_stereo_split_preserve_right_channel_history() {
        let mut chorus = chorus_factory()
            .prepare(&CustomNodeConfig::default(), 48_000.0, 128)
            .unwrap();
        assert!(chorus.set_parameter(0, 0.5)); // rateHz
        assert!(chorus.set_parameter(1, 0.0)); // depth
        assert!(chorus.set_parameter(2, 1.0)); // voices
        assert!(chorus.set_parameter(3, 0.0)); // spread
        assert!(chorus.set_parameter(4, 0.0)); // feedback
        assert!(chorus.set_parameter(6, 1.0)); // mix

        let in_l = [0.2_f32; 128];
        let in_r = [0.2_f32; 128];
        let mut out_l = [0.0_f32; 128];
        let mut out_r = [0.0_f32; 128];
        for _ in 0..32 {
            run_stereo_block(chorus.as_mut(), &in_l, &in_r, &mut out_l, &mut out_r);
        }
        assert!(out_r[127] > 0.15);

        // First-time stereo split must not drop R to 0 for 12ms (576 frames).
        assert!(chorus.set_parameter_stereo(0, 0.5, 0.9));
        run_stereo_block(chorus.as_mut(), &in_l, &in_r, &mut out_l, &mut out_r);
        assert!(
            (out_l[0] - out_r[0]).abs() < 1e-3 && out_r[0] > 0.15,
            "chorus first stereo split dropped R: L={} R={}",
            out_l[0],
            out_r[0]
        );

        let mut phaser = phaser_factory()
            .prepare(&CustomNodeConfig::default(), 48_000.0, 128)
            .unwrap();
        assert!(phaser.set_parameter(1, 0.0));
        assert!(phaser.set_parameter(3, 0.5));
        for _ in 0..16 {
            run_stereo_block(phaser.as_mut(), &in_l, &in_r, &mut out_l, &mut out_r);
        }
        assert!(phaser.set_parameter_stereo(0, 0.4, 0.8));
        run_stereo_block(phaser.as_mut(), &in_l, &in_r, &mut out_l, &mut out_r);
        assert!(
            (out_l[0] - out_r[0]).abs() < 1e-3,
            "phaser first stereo split jumped: L={} R={}",
            out_l[0],
            out_r[0]
        );
    }

    #[test]
    fn pc059a_chorus_and_phaser_clear_stereo_split_active_on_mono_return() {
        let sr = 48_000.0;
        let tone: Vec<f32> = (0..128)
            .map(|i| 0.35 * (std::f32::consts::TAU * 330.0 * i as f32 / sr).sin())
            .collect();
        let mut out_l = [0.0_f32; 128];
        let mut out_r = [0.0_f32; 128];

        let mut chorus = ChorusNode {
            inner: crate::chorus::Chorus::new(sr, crate::chorus::defaults()),
            inner_r: crate::chorus::Chorus::new(sr, crate::chorus::defaults()),
            scratch_l: vec![0.0; 128],
            scratch_r: vec![0.0; 128],
            tail: tail_for_seconds(sr, 0.5),
            stereo_mask: 0,
            stereo_split_active: false,
            reconverge_rem: 0,
            split_processed: false,
        };
        assert!(chorus.set_parameter_stereo(1, 0.1, 0.9));
        for _ in 0..8 {
            run_stereo_block(&mut chorus, &tone, &tone, &mut out_l, &mut out_r);
        }
        assert!(chorus.stereo_split_active);
        assert!(chorus.set_parameter(1, 0.45));
        run_stereo_block(&mut chorus, &tone, &tone, &mut out_l, &mut out_r);
        assert_eq!(chorus.stereo_mask, 0);
        assert!(
            !chorus.stereo_split_active,
            "PC-059a: ChorusNode leaked stereo_split_active"
        );

        let mut phaser = PhaserNode {
            inner: crate::phaser::Phaser::new(sr, crate::phaser::defaults()),
            inner_r: crate::phaser::Phaser::new(sr, crate::phaser::defaults()),
            scratch_l: vec![0.0; 128],
            scratch_r: vec![0.0; 128],
            tail: tail_for_seconds(sr, 0.5),
            stereo_mask: 0,
            stereo_split_active: false,
            reconverge_rem: 0,
            split_processed: false,
        };
        assert!(phaser.set_parameter_stereo(1, 0.1, 0.9));
        for _ in 0..8 {
            run_stereo_block(&mut phaser, &tone, &tone, &mut out_l, &mut out_r);
        }
        assert!(phaser.stereo_split_active);
        assert!(phaser.set_parameter(1, 0.7));
        run_stereo_block(&mut phaser, &tone, &tone, &mut out_l, &mut out_r);
        assert_eq!(phaser.stereo_mask, 0);
        assert!(
            !phaser.stereo_split_active,
            "PC-059a: PhaserNode leaked stereo_split_active"
        );
    }

    fn run_stereo_block_with_tier(
        node: &mut dyn CustomNode,
        in_l: &[f32],
        in_r: &[f32],
        out_l: &mut [f32],
        out_r: &mut [f32],
        tier: u8,
    ) {
        let frames = in_l.len();
        let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let in_ls = [in_l; MAX_CUSTOM_PORTS];
        let in_rs = [in_r; MAX_CUSTOM_PORTS];
        let mut extra = Vec::new();
        let mut ctx = CustomProcessCtx::new(
            frames, 48_000.0, frames, 1, in_sigs, in_ls, in_rs, 1, out_sigs, out_l, out_r,
            &mut extra,
        )
        .with_quality_tier(tier);
        node.process(&mut ctx);
    }

    #[test]
    fn pc064b_chorus_eco_voice_crossfade_gain_matched_tail_intact_and_zero_pdc_jump() {
        let sr = 48_000.0;
        let frames = 128usize;
        let mut studio = chorus_factory()
            .prepare(&CustomNodeConfig::default(), sr, frames)
            .unwrap();
        let mut live = chorus_factory()
            .prepare(&CustomNodeConfig::default(), sr, frames)
            .unwrap();
        let mut eco = chorus_factory()
            .prepare(&CustomNodeConfig::default(), sr, frames)
            .unwrap();
        for n in [&mut studio, &mut live, &mut eco] {
            assert!(n.set_parameter(0, 0.8)); // rateHz
            assert!(n.set_parameter(1, 0.55)); // depth
            assert!(n.set_parameter(2, 4.0)); // 4 voices -> Eco caps to 2 with equal-power RMS comp
            assert!(n.set_parameter(3, 0.8)); // spread
            assert!(n.set_parameter(4, 0.6)); // feedback (live tail)
            assert!(n.set_parameter(6, 1.0)); // full wet
        }
        assert_eq!(studio.latency_samples(), 0);
        assert_eq!(live.latency_samples(), 0);
        assert_eq!(eco.latency_samples(), 0);

        // 1. Studio (0) and Live (1) must be bit-identical, and steady-state Eco RMS matches Studio.
        let mut sum_sq_s = 0.0_f64;
        let mut sum_sq_e = 0.0_f64;
        let mut count = 0usize;
        let (mut sl, mut sr_b) = ([0.0_f32; 128], [0.0_f32; 128]);
        let (mut ll, mut lr) = ([0.0_f32; 128], [0.0_f32; 128]);
        let (mut el, mut er) = ([0.0_f32; 128], [0.0_f32; 128]);
        let mut in_buf = [0.0_f32; 128];
        for blk in 0..80 {
            for (i, slot) in in_buf.iter_mut().enumerate() {
                let t = (blk * frames + i) as f32 / sr;
                *slot = 0.3 * (std::f32::consts::TAU * 220.0 * t).sin()
                    + 0.15 * (std::f32::consts::TAU * 554.37 * t).sin();
            }
            run_stereo_block_with_tier(studio.as_mut(), &in_buf, &in_buf, &mut sl, &mut sr_b, 0);
            run_stereo_block_with_tier(live.as_mut(), &in_buf, &in_buf, &mut ll, &mut lr, 1);
            run_stereo_block_with_tier(eco.as_mut(), &in_buf, &in_buf, &mut el, &mut er, 2);
            assert_eq!(sl, ll, "Chorus Live diverged from Studio L at block {blk}");
            assert_eq!(
                sr_b, lr,
                "Chorus Live diverged from Studio R at block {blk}"
            );
            assert_eq!(studio.latency_samples(), 0);
            assert_eq!(eco.latency_samples(), 0);
            if blk >= 24 {
                for i in 0..frames {
                    assert!(el[i].is_finite() && er[i].is_finite());
                    sum_sq_s += f64::from(sl[i]) * f64::from(sl[i])
                        + f64::from(sr_b[i]) * f64::from(sr_b[i]);
                    sum_sq_e +=
                        f64::from(el[i]) * f64::from(el[i]) + f64::from(er[i]) * f64::from(er[i]);
                    count += 2;
                }
            }
        }
        let rms_s = (sum_sq_s / count as f64).sqrt() as f32;
        let rms_e = (sum_sq_e / count as f64).sqrt() as f32;
        assert!(
            rms_s > 0.05 && (rms_e / rms_s - 1.0).abs() < 0.2,
            "Chorus Eco equal-power RMS mismatch: studio={rms_s:.4}, eco={rms_e:.4}"
        );

        // 2. Mid-audio Studio -> Eco -> Studio switch (active audio AND mid-tail into silence):
        //    zero NaNs, click-free crossfade, delay tails survive intact, latency stays 0.
        let zero = [0.0_f32; 128];
        let mut prev_l = sl[frames - 1];
        let mut prev_r = sr_b[frames - 1];
        let mut baseline_step = 0.0_f32;
        let mut switch_step = 0.0_f32;
        for blk in 0..32 {
            let tier = if blk < 4 {
                0
            } else if blk < 18 {
                2
            } else {
                0
            };
            let sig: &[f32] = if blk < 12 {
                for (i, slot) in in_buf.iter_mut().enumerate() {
                    let t = ((80 + blk) * frames + i) as f32 / sr;
                    *slot = 0.3 * (std::f32::consts::TAU * 220.0 * t).sin();
                }
                &in_buf
            } else {
                &zero
            };
            run_stereo_block_with_tier(studio.as_mut(), sig, sig, &mut sl, &mut sr_b, tier);
            assert_eq!(studio.latency_samples(), 0);
            for i in 0..frames {
                assert!(sl[i].is_finite() && sr_b[i].is_finite());
                let step = (sl[i] - prev_l).abs().max((sr_b[i] - prev_r).abs());
                if blk == 2 {
                    baseline_step = baseline_step.max(step);
                } else if matches!(blk, 4..=8 | 18..=22) {
                    switch_step = switch_step.max(step);
                }
                prev_l = sl[i];
                prev_r = sr_b[i];
            }
            if blk == 18 {
                let tail_rms = (sl.iter().map(|v| v * v).sum::<f32>() / frames as f32).sqrt();
                assert!(
                    tail_rms > 0.005,
                    "Chorus delay tail was reset on Eco->Studio switch (rms={tail_rms})"
                );
            }
        }
        assert!(
            switch_step <= (baseline_step * 2.5).max(0.15),
            "Chorus click on Studio<->Eco switch: switch={switch_step:.4}, baseline={baseline_step:.4}"
        );
    }

    #[test]
    fn chorus_and_pitch_shifter_nodes_support_clear_tail_command() {
        let sr = 48_000.0;
        let frames = 256;
        let hot: Vec<f32> = (0..frames)
            .map(|i| 0.6 * (std::f32::consts::TAU * 220.0 * i as f32 / sr).sin())
            .collect();
        let quiet = vec![0.0_f32; frames];
        let (mut ol, mut or) = (vec![0.0_f32; frames], vec![0.0_f32; frames]);

        // ChorusNode (including stereo-split mode: flushes both inner and inner_r)
        let mut chorus = chorus_factory()
            .prepare(&CustomNodeConfig::default(), sr, frames)
            .unwrap();
        assert!(chorus.set_parameter(4, 0.92)); // feedback
        assert!(chorus.set_parameter(6, 1.0)); // mix
        assert!(chorus.set_parameter_stereo(0, 0.4, 2.2)); // trigger stereo split
        for _ in 0..32 {
            run_stereo_block(chorus.as_mut(), &hot, &hot, &mut ol, &mut or);
        }
        run_stereo_block(chorus.as_mut(), &quiet, &quiet, &mut ol, &mut or);
        let pre_l = ol.iter().fold(0.0_f32, |m, &x| m.max(x.abs()));
        let pre_r = or.iter().fold(0.0_f32, |m, &x| m.max(x.abs()));
        assert!(
            pre_l > 0.05 && pre_r > 0.05,
            "expected stereo chorus tail: L={pre_l}, R={pre_r}"
        );
        assert!(!chorus.apply_command(999, &[]));
        assert!(chorus.apply_command(crate::tail::CMD_CLEAR_TAIL, &[]));
        run_stereo_block(chorus.as_mut(), &quiet, &quiet, &mut ol, &mut or);
        run_stereo_block(chorus.as_mut(), &quiet, &quiet, &mut ol, &mut or);
        let post_l = ol.iter().fold(0.0_f32, |m, &x| m.max(x.abs()));
        let post_r = or.iter().fold(0.0_f32, |m, &x| m.max(x.abs()));
        assert!(
            post_l <= 1e-6 && post_r <= 1e-6,
            "expected cleared stereo chorus tail <= 1e-6: L={post_l}, R={post_r}"
        );

        // PitchShifterNode
        let mut ps = pitch_shifter_factory()
            .prepare(&CustomNodeConfig::default(), sr, frames)
            .unwrap();
        assert!(ps.set_parameter(0, 7.0)); // +7 st
        assert!(ps.set_parameter(2, 0.88)); // feedback
        assert!(ps.set_parameter(3, 1.0)); // mix
        for _ in 0..40 {
            run_stereo_block(ps.as_mut(), &hot, &hot, &mut ol, &mut or);
        }
        run_stereo_block(ps.as_mut(), &quiet, &quiet, &mut ol, &mut or);
        let ps_pre = ol.iter().chain(&or).fold(0.0_f32, |m, &x| m.max(x.abs()));
        assert!(
            ps_pre > 0.05,
            "expected loud pitch-shifter feedback tail, got {ps_pre}"
        );
        assert!(!ps.apply_command(999, &[]));
        assert!(ps.apply_command(crate::tail::CMD_CLEAR_TAIL, &[]));
        run_stereo_block(ps.as_mut(), &quiet, &quiet, &mut ol, &mut or);
        run_stereo_block(ps.as_mut(), &quiet, &quiet, &mut ol, &mut or);
        let ps_post = ol.iter().chain(&or).fold(0.0_f32, |m, &x| m.max(x.abs()));
        assert!(
            ps_post <= 1e-6,
            "expected cleared pitch-shifter tail <= 1e-6, got {ps_post}"
        );
    }
}
