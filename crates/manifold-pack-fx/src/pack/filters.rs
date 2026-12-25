use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, GraphError, NodeCapabilities,
};

use super::{
    LIVE_STATE_STEREO_CAPABILITIES, OversampleStage, STEREO_CAPABILITIES, param, sibling,
    tail_for_seconds,
};

struct FormantFilterNode {
    inner: crate::formant_filter::FormantFilter,
    inner_r: crate::formant_filter::FormantFilter,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
    stereo_mask: u32,
    stereo_split_active: bool,
}
impl CustomNode for FormantFilterNode {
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
        let frames = output[0]
            .len()
            .min(output[1].len())
            .min(input[0].len())
            .min(input[1].len());
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        if self.inner.is_bypassed() && self.inner_r.is_bypassed() {
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
            self.inner.reset();
            self.inner_r.reset();
            self.stereo_split_active = self.stereo_mask != 0;
            return;
        }
        let cap = self.scratch_l.len().min(self.scratch_r.len());
        let mut off = 0;
        while off < frames {
            let n = (frames - off).min(cap);
            let sub_in = [&in_l[off..off + n], &in_r[off..off + n]];
            self.inner
                .process_planar(sub_in, [&mut out_l[off..off + n], &mut self.scratch_r[..n]]);
            self.inner_r
                .process_planar(sub_in, [&mut self.scratch_l[..n], &mut out_r[off..off + n]]);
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
        if !self.stereo_split_active {
            self.inner_r.transfer_state_from(&self.inner);
            self.stereo_split_active = true;
        }
        let ok = self.inner.set_parameter(id, left);
        if ok {
            let _ = self.inner_r.set_parameter(id, right);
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
        self.stereo_split_active = self.stereo_mask != 0;
    }
}

pub struct FormantFilterFactory(CustomNodeSpec);
impl CustomNodeFactory for FormantFilterFactory {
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
        Ok(Box::new(FormantFilterNode {
            inner: crate::formant_filter::FormantFilter::new(sr, crate::formant_filter::DEFAULTS),
            inner_r: crate::formant_filter::FormantFilter::new(sr, crate::formant_filter::DEFAULTS),
            scratch_l: vec![0.0; cap],
            scratch_r: vec![0.0; cap],
            stereo_mask: 0,
            stereo_split_active: false,
        }))
    }
}

pub fn formant_filter_factory() -> FormantFilterFactory {
    FormantFilterFactory(CustomNodeSpec {
        type_id: "manifold/formant-filter".into(),
        display_name: "Formant Filter".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "vowel", 0.0_f32, 4.0_f32, 0.0_f32, false),
            param(1, "shiftSemitones", -12.0_f32, 12.0_f32, 0.0_f32, false),
            param(2, "resonance", 1.0_f32, 20.0_f32, 6.0_f32, false),
            param(3, "drive", 0.5_f32, 8.0_f32, 1.2_f32, false),
            param(4, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
        ],
    })
}

struct ResonatorNode(crate::resonator::Resonator, u32);
impl CustomNode for ResonatorNode {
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

pub struct ResonatorFactory(CustomNodeSpec);
impl CustomNodeFactory for ResonatorFactory {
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
        Ok(Box::new(ResonatorNode(
            crate::resonator::Resonator::new(sr, crate::resonator::DEFAULTS),
            tail_for_seconds(sr, 8.0),
        )))
    }
}

pub fn resonator_factory() -> ResonatorFactory {
    ResonatorFactory(CustomNodeSpec {
        type_id: "manifold/resonator".into(),
        display_name: "Resonator".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "gain", 0.0_f32, 4.0_f32, 1.0_f32, false),
            param(1, "frequencyHz", 20.0_f32, 20000.0_f32, 1000.0_f32, false),
            param(2, "q", 0.01_f32, 500.0_f32, 10.0_f32, false),
        ],
    })
}

struct AnalogFilterNode {
    inner: crate::analog_filter::AnalogFilter,
    inner_r: crate::analog_filter::AnalogFilter,
    oversample: OversampleStage,
    tail: u32,
    stereo_mask: u32,
    stereo_split_active: bool,
}

impl CustomNode for AnalogFilterNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let fm = ctx.input_audio(1);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        if (!self.stereo_split_active && self.inner.is_bypassed())
            || (self.stereo_split_active && self.inner.is_bypassed() && self.inner_r.is_bypassed())
        {
            let n = output[0]
                .len()
                .min(output[1].len())
                .min(input[0].len())
                .min(input[1].len());
            output[0][..n].copy_from_slice(&input[0][..n]);
            output[1][..n].copy_from_slice(&input[1][..n]);
            self.inner.snap_bypassed();
            self.inner_r.snap_bypassed();
            self.stereo_split_active = self.stereo_mask != 0;
            return;
        }
        let stereo_split = self.stereo_split_active;
        match &mut self.oversample {
            OversampleStage::Off => {
                if !stereo_split {
                    self.inner.process_planar(input, fm, output);
                } else {
                    let n = output[0]
                        .len()
                        .min(output[1].len())
                        .min(input[0].len())
                        .min(input[1].len());
                    let [in_l, in_r] = input;
                    let [out_l, out_r] = output;
                    for i in 0..n {
                        let (fl, fr) = match fm {
                            Some([a, b]) => (
                                a.get(i).copied().unwrap_or(0.0),
                                b.get(i).copied().unwrap_or(0.0),
                            ),
                            None => (0.0, 0.0),
                        };
                        let (ol, _) = self.inner.process_frame(in_l[i], 0.0, fl, 0.0);
                        let (_, or) = self.inner_r.process_frame(0.0, in_r[i], 0.0, fr);
                        out_l[i] = ol;
                        out_r[i] = or;
                    }
                }
            }
            OversampleStage::X2(os) => {
                let mut step = 0usize;
                os.process_block(input, output, |l, r| {
                    let idx = step >> 1;
                    step += 1;
                    let (fl, fr) = match fm {
                        Some([a, b]) => (
                            a.get(idx).copied().unwrap_or(0.0),
                            b.get(idx).copied().unwrap_or(0.0),
                        ),
                        None => (0.0, 0.0),
                    };
                    if !stereo_split {
                        self.inner.process_frame(l, r, fl, fr)
                    } else {
                        let (ol, _) = self.inner.process_frame(l, 0.0, fl, 0.0);
                        let (_, or) = self.inner_r.process_frame(0.0, r, 0.0, fr);
                        (ol, or)
                    }
                });
            }
            OversampleStage::X4(os) => {
                let mut step = 0usize;
                os.process_block(input, output, |l, r| {
                    let idx = step >> 2;
                    step += 1;
                    let (fl, fr) = match fm {
                        Some([a, b]) => (
                            a.get(idx).copied().unwrap_or(0.0),
                            b.get(idx).copied().unwrap_or(0.0),
                        ),
                        None => (0.0, 0.0),
                    };
                    if !stereo_split {
                        self.inner.process_frame(l, r, fl, fr)
                    } else {
                        let (ol, _) = self.inner.process_frame(l, 0.0, fl, 0.0);
                        let (_, or) = self.inner_r.process_frame(0.0, r, 0.0, fr);
                        (ol, or)
                    }
                });
            }
            OversampleStage::X8(os) => {
                let mut step = 0usize;
                os.process_block(input, output, |l, r| {
                    let idx = step >> 3;
                    step += 1;
                    let (fl, fr) = match fm {
                        Some([a, b]) => (
                            a.get(idx).copied().unwrap_or(0.0),
                            b.get(idx).copied().unwrap_or(0.0),
                        ),
                        None => (0.0, 0.0),
                    };
                    if !stereo_split {
                        self.inner.process_frame(l, r, fl, fr)
                    } else {
                        let (ol, _) = self.inner.process_frame(l, 0.0, fl, 0.0);
                        let (_, or) = self.inner_r.process_frame(0.0, r, 0.0, fr);
                        (ol, or)
                    }
                });
            }
        }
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
        if !self.stereo_split_active {
            let _ = self.inner_r.transfer_state_from(&self.inner);
            self.stereo_split_active = true;
        }
        let ok = self.inner.set_parameter(id, left);
        if ok {
            let _ = self.inner_r.set_parameter(id, right);
            if id < 32 {
                self.stereo_mask |= 1u32 << id;
            }
        }
        ok
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.inner.target_parameter(id)
    }
    fn latency_samples(&self) -> usize {
        self.oversample.latency_samples()
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(self.tail)
    }
    fn reset(&mut self) {
        self.inner.reset();
        self.inner_r.reset();
        self.oversample.reset();
        self.stereo_split_active = self.stereo_mask != 0;
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = sibling::<Self>(previous) else {
            return false;
        };
        if !self.oversample.is_compatible(&prev.oversample)
            || !self.inner.transfer_state_from(&prev.inner)
        {
            return false;
        }
        let _ = self.inner_r.transfer_state_from(&prev.inner_r);
        self.stereo_mask = prev.stereo_mask;
        self.stereo_split_active = prev.stereo_split_active;
        self.oversample.transfer_state_from(&prev.oversample)
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct AnalogFilterFactory(CustomNodeSpec);
impl CustomNodeFactory for AnalogFilterFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        LIVE_STATE_STEREO_CAPABILITIES
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = max_frames;
        let oversample = OversampleStage::from_config(config);
        let eff_sr = sr * oversample.rate_multiplier();
        Ok(Box::new(AnalogFilterNode {
            inner: crate::analog_filter::AnalogFilter::new(eff_sr, crate::analog_filter::DEFAULTS),
            inner_r: crate::analog_filter::AnalogFilter::new(
                eff_sr,
                crate::analog_filter::DEFAULTS,
            ),
            oversample,
            tail: tail_for_seconds(sr, 0.5),
            stereo_mask: 0,
            stereo_split_active: false,
        }))
    }
}

pub fn analog_filter_factory() -> AnalogFilterFactory {
    AnalogFilterFactory(CustomNodeSpec {
        type_id: "manifold/analog-filter".into(),
        display_name: "Analog Filter".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio"), CustomPortSpec::audio("fm")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "topology", 0.0_f32, 7.0_f32, 0.0_f32, true),
            param(1, "cutoffHz", 20.0_f32, 20000.0_f32, 1200.0_f32, false),
            param(2, "resonance", 0.0_f32, 1.05_f32, 0.35_f32, false),
            param(3, "driveDb", 0.0_f32, 24.0_f32, 0.0_f32, false),
            param(4, "bassComp", 0.0_f32, 1.0_f32, 0.35_f32, false),
            param(5, "morph", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(6, "fmDepth", -1.0_f32, 1.0_f32, 0.0_f32, false),
            param(7, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
        ],
    })
}

struct ModalBankNode {
    inner: crate::modal_bank::ModalBank,
    inner_r: crate::modal_bank::ModalBank,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
    tail: u32,
    stereo_mask: u32,
    stereo_split_active: bool,
}
impl CustomNode for ModalBankNode {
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
        let frames = output[0]
            .len()
            .min(output[1].len())
            .min(input[0].len())
            .min(input[1].len());
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        if self.inner.is_bypassed() && self.inner_r.is_bypassed() {
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
            self.inner.reset();
            self.inner_r.reset();
            self.stereo_split_active = self.stereo_mask != 0;
            return;
        }
        let cap = self.scratch_l.len().min(self.scratch_r.len());
        let mut off = 0;
        while off < frames {
            let n = (frames - off).min(cap);
            let sub_in = [&in_l[off..off + n], &in_r[off..off + n]];
            self.inner
                .process_planar(sub_in, [&mut out_l[off..off + n], &mut self.scratch_r[..n]]);
            self.inner_r
                .process_planar(sub_in, [&mut self.scratch_l[..n], &mut out_r[off..off + n]]);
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
        if !self.stereo_split_active {
            let _ = self.inner_r.transfer_state_from(&self.inner);
            self.stereo_split_active = true;
        }
        let ok = self.inner.set_parameter(id, left);
        if ok {
            let _ = self.inner_r.set_parameter(id, right);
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
        self.stereo_split_active = self.stereo_mask != 0;
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(self.tail)
    }
    fn receive_resource(&mut self, slot: u32, kind: u32, _meta: &[f32], data: &[f32]) -> bool {
        if slot != 0 || kind != manifold_node::resource::MODAL_TABLE {
            return false;
        }
        let ok = self.inner.set_custom_modes(data);
        if ok {
            let _ = self.inner_r.set_custom_modes(data);
        }
        ok
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = sibling::<Self>(previous) else {
            return false;
        };
        if !self.inner.transfer_state_from(&prev.inner) {
            return false;
        }
        let _ = self.inner_r.transfer_state_from(&prev.inner_r);
        self.stereo_mask = prev.stereo_mask;
        self.stereo_split_active = prev.stereo_split_active;
        true
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct ModalBankFactory(CustomNodeSpec);
impl CustomNodeFactory for ModalBankFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        LIVE_STATE_STEREO_CAPABILITIES
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = config;
        let cap = max_frames.max(1);
        Ok(Box::new(ModalBankNode {
            inner: crate::modal_bank::ModalBank::new(sr, crate::modal_bank::DEFAULTS),
            inner_r: crate::modal_bank::ModalBank::new(sr, crate::modal_bank::DEFAULTS),
            scratch_l: vec![0.0; cap],
            scratch_r: vec![0.0; cap],
            tail: tail_for_seconds(sr, 6.0),
            stereo_mask: 0,
            stereo_split_active: false,
        }))
    }
}

pub fn modal_bank_factory() -> ModalBankFactory {
    ModalBankFactory(CustomNodeSpec {
        type_id: "manifold/modal-bank".into(),
        display_name: "Modal Bank".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "geometry", 0.0_f32, 6.0_f32, 0.0_f32, true),
            param(1, "freqHz", 25.0_f32, 4000.0_f32, 220.0_f32, false),
            param(2, "structure", -1.0_f32, 1.0_f32, 0.0_f32, false),
            param(3, "brightness", 0.0_f32, 1.0_f32, 0.65_f32, false),
            param(4, "dampingSec", 0.05_f32, 15.0_f32, 2.0_f32, false),
            param(5, "position", 0.0_f32, 1.0_f32, 0.22_f32, false),
            param(6, "stereoSpread", 0.0_f32, 1.0_f32, 0.7_f32, false),
            param(7, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
        ],
    })
}

#[cfg(test)]
mod analog_filter_stereo_tests {
    use super::*;
    use manifold_node::{MAX_CUSTOM_PORTS, SignalKind};

    fn run_block(
        node: &mut dyn CustomNode,
        in_l: &[f32],
        in_r: &[f32],
        fm_l: &[f32],
        fm_r: &[f32],
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) {
        let frames = in_l.len();
        let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let mut in_ls = [fm_l; MAX_CUSTOM_PORTS];
        let mut in_rs = [fm_r; MAX_CUSTOM_PORTS];
        in_ls[0] = in_l;
        in_rs[0] = in_r;
        in_ls[1] = fm_l;
        in_rs[1] = fm_r;
        let mut extra = Vec::new();
        let mut ctx = CustomProcessCtx::new(
            frames, 48_000.0, frames, 2, in_sigs, in_ls, in_rs, 1, out_sigs, out_l, out_r,
            &mut extra,
        );
        node.process(&mut ctx);
    }

    #[test]
    fn stereo_param_split_and_reconverge_has_zero_lr_step_at_1x_and_8x() {
        let factory = analog_filter_factory();
        for os in [1.0_f64, 8.0_f64] {
            let config = CustomNodeConfig::new().with("oversample", os);
            let mut node = factory.prepare(&config, 48_000.0, 256).unwrap();
            let dc = [0.2_f32; 128];
            let zero = [0.0_f32; 128];
            let mut out_l = [0.0_f32; 128];
            let mut out_r = [0.0_f32; 128];

            // Warm 16 blocks at 0.2 DC
            for _ in 0..16 {
                run_block(
                    node.as_mut(),
                    &dc,
                    &dc,
                    &zero,
                    &zero,
                    &mut out_l,
                    &mut out_r,
                );
            }
            // Split stereo fmDepth (0.1, 0.2) for 16 blocks
            assert!(node.set_parameter_stereo(6, 0.1, 0.2));
            for _ in 0..16 {
                run_block(
                    node.as_mut(),
                    &dc,
                    &dc,
                    &zero,
                    &zero,
                    &mut out_l,
                    &mut out_r,
                );
            }
            // Reconverge to (0.0, 0.0) and verify zero L-R step/click across next blocks
            assert!(node.set_parameter_stereo(6, 0.0, 0.0));
            let mut max_lr_diff = 0.0_f32;
            for _ in 0..4 {
                run_block(
                    node.as_mut(),
                    &dc,
                    &dc,
                    &zero,
                    &zero,
                    &mut out_l,
                    &mut out_r,
                );
                for i in 0..128 {
                    max_lr_diff = max_lr_diff.max((out_l[i] - out_r[i]).abs());
                }
            }
            assert!(
                max_lr_diff < 1e-4,
                "AnalogFilter oversample={os}x clicked on stereo reconverge: max |L-R|={max_lr_diff}"
            );
        }
    }

    #[test]
    fn analog_filter_creative_topologies_stereo_first_split_and_reconverge_stay_continuous() {
        let factory = analog_filter_factory();
        assert_eq!(factory.spec().parameters[0].max, 7.0);
        assert!(factory.capabilities().supports_stereo_params);

        let sr = 48_000.0;
        let tone: Vec<f32> = (0..128)
            .map(|i| 0.35 * (std::f32::consts::TAU * 260.0 * i as f32 / sr).sin())
            .collect();
        let zero = [0.0_f32; 128];

        for topo in [4.0_f32, 5.0, 6.0, 7.0] {
            for os in [1.0_f64, 2.0] {
                let config = CustomNodeConfig::new().with("oversample", os);
                let mut node = factory.prepare(&config, sr, 256).unwrap();
                assert!(node.set_parameter(0, topo));
                assert!(node.set_parameter(1, 500.0));
                assert!(node.set_parameter(2, 0.75));
                assert!(node.set_parameter(5, 0.25));

                let mut out_l = [0.0_f32; 128];
                let mut out_r = [0.0_f32; 128];
                for _ in 0..16 {
                    run_block(
                        node.as_mut(),
                        &tone,
                        &tone,
                        &zero,
                        &zero,
                        &mut out_l,
                        &mut out_r,
                    );
                }

                // First stereo split must preserve R history (no dropout at sample 0) and diverge L vs R.
                assert!(node.set_parameter_stereo(1, 500.0, 900.0));
                run_block(
                    node.as_mut(),
                    &tone,
                    &tone,
                    &zero,
                    &zero,
                    &mut out_l,
                    &mut out_r,
                );
                assert!(
                    (out_l[0] - out_r[0]).abs() < 2e-2,
                    "AnalogFilter topo={topo} os={os}x jumped on first split: L={} R={}",
                    out_l[0],
                    out_r[0]
                );
                for _ in 0..16 {
                    run_block(
                        node.as_mut(),
                        &tone,
                        &tone,
                        &zero,
                        &zero,
                        &mut out_l,
                        &mut out_r,
                    );
                }
                let mut split_diff = 0.0_f32;
                for i in 0..128 {
                    split_diff = split_diff.max((out_l[i] - out_r[i]).abs());
                }
                assert!(
                    split_diff > 1e-2,
                    "AnalogFilter topo={topo} os={os}x failed to diverge L vs R: diff={split_diff}"
                );

                // Reconverge via a non-phase-drifting parameter (fmDepth with silent FM) -> max |L - R| < 1e-4.
                let mut node2 = factory.prepare(&config, sr, 256).unwrap();
                assert!(node2.set_parameter(0, topo));
                assert!(node2.set_parameter(1, 500.0));
                assert!(node2.set_parameter(2, 0.75));
                for _ in 0..16 {
                    run_block(
                        node2.as_mut(),
                        &tone,
                        &tone,
                        &zero,
                        &zero,
                        &mut out_l,
                        &mut out_r,
                    );
                }
                assert!(node2.set_parameter_stereo(6, 0.1, 0.2));
                for _ in 0..16 {
                    run_block(
                        node2.as_mut(),
                        &tone,
                        &tone,
                        &zero,
                        &zero,
                        &mut out_l,
                        &mut out_r,
                    );
                }
                assert!(node2.set_parameter_stereo(6, 0.0, 0.0));
                let mut max_lr_diff = 0.0_f32;
                for _ in 0..4 {
                    run_block(
                        node2.as_mut(),
                        &tone,
                        &tone,
                        &zero,
                        &zero,
                        &mut out_l,
                        &mut out_r,
                    );
                    for i in 0..128 {
                        max_lr_diff = max_lr_diff.max((out_l[i] - out_r[i]).abs());
                    }
                }
                assert!(
                    max_lr_diff < 1e-4,
                    "AnalogFilter topo={topo} os={os}x clicked on stereo reconverge: max |L-R|={max_lr_diff}"
                );
            }
        }
    }

    #[test]
    fn formant_filter_and_modal_bank_stereo_params_diverge_preserve_first_split_and_mirror_resource()
     {
        let sr = 48_000.0;
        let saw: Vec<f32> = (0..128)
            .map(|i| 0.3 * (2.0 * (220.0 * i as f32 / sr).fract() - 1.0))
            .collect();
        let zero = [0.0_f32; 128];

        // 1) FormantFilter
        let ff_factory = formant_filter_factory();
        assert!(ff_factory.capabilities().supports_stereo_params);
        let mut ff = ff_factory
            .prepare(&CustomNodeConfig::default(), sr, 128)
            .unwrap();
        let mut out_l = [0.0_f32; 128];
        let mut out_r = [0.0_f32; 128];
        for _ in 0..16 {
            run_block(
                ff.as_mut(),
                &saw,
                &saw,
                &zero,
                &zero,
                &mut out_l,
                &mut out_r,
            );
        }
        assert!(ff.set_parameter_stereo(0, 0.0, 2.5)); // vowel L=A, R=I/O
        run_block(
            ff.as_mut(),
            &saw,
            &saw,
            &zero,
            &zero,
            &mut out_l,
            &mut out_r,
        );
        assert!(
            (out_l[0] - out_r[0]).abs() < 1e-3,
            "FormantFilter jumped on first stereo split: L={} R={}",
            out_l[0],
            out_r[0]
        );
        for _ in 0..16 {
            run_block(
                ff.as_mut(),
                &saw,
                &saw,
                &zero,
                &zero,
                &mut out_l,
                &mut out_r,
            );
        }
        let mut ff_diff = 0.0_f32;
        for i in 0..128 {
            ff_diff = ff_diff.max((out_l[i] - out_r[i]).abs());
        }
        assert!(
            ff_diff > 1e-2,
            "FormantFilter stereo split did not diverge: {ff_diff}"
        );
        assert!(ff.set_parameter_stereo(0, 0.0, 0.0));
        let mut prev_r = out_r[127];
        let mut ff_max_step = 0.0_f32;
        // Allow the 60 ms level-match AGC to settle completely back together (~420 ms = 7 tau).
        for blk in 0..160 {
            run_block(
                ff.as_mut(),
                &saw,
                &saw,
                &zero,
                &zero,
                &mut out_l,
                &mut out_r,
            );
            if blk < 4 {
                for &s in &out_r {
                    ff_max_step = ff_max_step.max((s - prev_r).abs());
                    prev_r = s;
                }
            }
        }
        assert!(
            ff_max_step < 0.35,
            "FormantFilter clicked on stereo reconverge: max_step={ff_max_step}"
        );
        let mut ff_reconv = 0.0_f32;
        for i in 0..128 {
            ff_reconv = ff_reconv.max((out_l[i] - out_r[i]).abs());
        }
        assert!(
            ff_reconv < 1e-3,
            "FormantFilter failed to reconverge cleanly: diff={ff_reconv}"
        );

        // 2) ModalBank (including custom MODAL_TABLE mirrored to both inner & inner_r)
        let mb_factory = modal_bank_factory();
        assert!(mb_factory.capabilities().supports_stereo_params);
        assert!(mb_factory.capabilities().transfers_live_state);
        let mut mb = mb_factory
            .prepare(&CustomNodeConfig::default(), sr, 128)
            .unwrap();
        assert!(mb.set_parameter(6, 0.0)); // mono spread so L == R before split
        for _ in 0..16 {
            run_block(
                mb.as_mut(),
                &saw,
                &saw,
                &zero,
                &zero,
                &mut out_l,
                &mut out_r,
            );
        }
        assert!(mb.set_parameter_stereo(1, 220.0, 440.0)); // freqHz split
        run_block(
            mb.as_mut(),
            &saw,
            &saw,
            &zero,
            &zero,
            &mut out_l,
            &mut out_r,
        );
        assert!(
            (out_l[0] - out_r[0]).abs() < 2e-2,
            "ModalBank dropped R history on first stereo split: L={} R={}",
            out_l[0],
            out_r[0]
        );
        for _ in 0..16 {
            run_block(
                mb.as_mut(),
                &saw,
                &saw,
                &zero,
                &zero,
                &mut out_l,
                &mut out_r,
            );
        }
        let mut mb_diff = 0.0_f32;
        for i in 0..128 {
            mb_diff = mb_diff.max((out_l[i] - out_r[i]).abs());
        }
        assert!(
            mb_diff > 1e-2,
            "ModalBank stereo split did not diverge: {mb_diff}"
        );

        // Custom MODAL_TABLE resource must mirror to inner_r as well as inner.
        assert!(mb.set_parameter(0, 6.0)); // Custom geometry
        assert!(mb.set_parameter_stereo(1, 200.0, 300.0));
        assert!(mb.receive_resource(
            0,
            manifold_node::resource::MODAL_TABLE,
            &[],
            &[1.0, 1.0, 1.0, 2.75, 1.0, 1.0],
        ));
        let mut imp = [0.0_f32; 128];
        imp[0] = 0.8;
        run_block(
            mb.as_mut(),
            &imp,
            &imp,
            &zero,
            &zero,
            &mut out_l,
            &mut out_r,
        );
        let r_energy: f32 = out_r.iter().map(|v| v * v).sum();
        assert!(
            r_energy > 1e-4,
            "ModalBank right channel must ring with custom MODAL_TABLE: r_energy={r_energy}"
        );
    }
}
