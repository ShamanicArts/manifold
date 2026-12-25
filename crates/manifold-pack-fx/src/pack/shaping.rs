use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, GraphError, NodeCapabilities,
};

use super::{
    LIVE_STATE_CAPABILITIES, LIVE_STATE_STEREO_CAPABILITIES, OversampleStage, STEREO_CAPABILITIES,
    STEREO_RECONVERGE_SAMPLES, blend_stereo_reconverge, param, sibling,
};

struct BitCrusherNode {
    inner: crate::bitcrusher::BitCrusher,
    inner_r: crate::bitcrusher::BitCrusher,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
    stereo_mask: u32,
    stereo_split_active: bool,
    reconverge_rem: usize,
    split_processed: bool,
}
impl CustomNode for BitCrusherNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let bus_b = ctx.input_audio(1);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        if !self.stereo_split_active {
            self.inner.process_planar(input, bus_b, output);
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
            self.reconverge_rem = 0;
            self.split_processed = false;
            self.stereo_split_active = self.stereo_mask != 0;
            return;
        }
        self.split_processed = true;
        let cap = self.scratch_l.len().min(self.scratch_r.len());
        let mut off = 0;
        while off < frames {
            let n = (frames - off).min(cap);
            let sub_in = [&in_l[off..off + n], &in_r[off..off + n]];
            let sub_bus_b = bus_b
                .filter(|[bl, br]| bl.len() >= off + n && br.len() >= off + n)
                .map(|[bl, br]| [&bl[off..off + n], &br[off..off + n]]);
            if !self.stereo_split_active {
                self.inner.process_planar(
                    sub_in,
                    sub_bus_b,
                    [&mut out_l[off..off + n], &mut out_r[off..off + n]],
                );
            } else {
                self.inner.process_planar(
                    sub_in,
                    sub_bus_b,
                    [&mut out_l[off..off + n], &mut self.scratch_r[..n]],
                );
                self.inner_r.process_planar(
                    sub_in,
                    sub_bus_b,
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
}

pub struct BitCrusherFactory(CustomNodeSpec);
impl CustomNodeFactory for BitCrusherFactory {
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
        Ok(Box::new(BitCrusherNode {
            inner: crate::bitcrusher::BitCrusher::new(sr, crate::bitcrusher::DEFAULTS),
            inner_r: crate::bitcrusher::BitCrusher::new(sr, crate::bitcrusher::DEFAULTS),
            scratch_l: vec![0.0; cap],
            scratch_r: vec![0.0; cap],
            stereo_mask: 0,
            stereo_split_active: false,
            reconverge_rem: 0,
            split_processed: false,
        }))
    }
}

pub fn bit_crusher_factory() -> BitCrusherFactory {
    BitCrusherFactory(CustomNodeSpec {
        type_id: "manifold/bit-crusher".into(),
        display_name: "Bit Crusher".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::audio("sidechain"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "bits", 2.0_f32, 16.0_f32, 8.0_f32, false),
            param(1, "rateReduction", 1.0_f32, 64.0_f32, 4.0_f32, false),
            param(2, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
            param(3, "output", 0.0_f32, 2.0_f32, 0.8_f32, false),
            param(4, "logic", 0.0_f32, 2.0_f32, 0.0_f32, true),
        ],
    })
}

struct DistortionNode {
    inner: crate::distortion::Distortion,
    inner_r: crate::distortion::Distortion,
    oversample: OversampleStage,
    stereo_mask: u32,
    stereo_split_active: bool,
    reconverge_rem: usize,
    split_processed: bool,
}
impl CustomNode for DistortionNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some([in_l, in_r]) = ctx.input_audio(0) else {
            return;
        };
        let Some([out_l, out_r]) = ctx.output_audio(0) else {
            return;
        };
        let (in_l, in_r) = (&in_l[..frames], &in_r[..frames]);
        if (!self.stereo_split_active && self.inner.skip([in_l, in_r]))
            || (self.stereo_split_active
                && self.inner.skip([in_l, in_r])
                && self.inner_r.skip([in_l, in_r]))
        {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            self.inner.reset();
            self.inner_r.reset();
            self.oversample.reset();
            self.reconverge_rem = 0;
            self.split_processed = false;
            self.stereo_split_active = self.stereo_mask != 0;
            return;
        }
        let was_stereo_split = self.stereo_split_active;
        if was_stereo_split {
            self.split_processed = true;
        }
        let total = STEREO_RECONVERGE_SAMPLES as f32;
        match &mut self.oversample {
            OversampleStage::Off => {
                if !self.stereo_split_active {
                    for i in 0..frames {
                        let [l, r] = self.inner.process_sample([in_l[i], in_r[i]]);
                        out_l[i] = l;
                        out_r[i] = r;
                    }
                } else if self.reconverge_rem == 0 {
                    for i in 0..frames {
                        let [l, _] = self.inner.process_sample([in_l[i], in_r[i]]);
                        let [_, r] = self.inner_r.process_sample([0.0, in_r[i]]);
                        out_l[i] = l;
                        out_r[i] = r;
                    }
                } else {
                    let xfade_n = frames.min(self.reconverge_rem);
                    for i in 0..xfade_n {
                        let done = STEREO_RECONVERGE_SAMPLES - self.reconverge_rem + 1;
                        let alpha = done as f32 / total;
                        self.reconverge_rem -= 1;
                        let [ol, or_new] = self.inner.process_sample([in_l[i], in_r[i]]);
                        let [_, or_old] = self.inner_r.process_sample([0.0, in_r[i]]);
                        out_l[i] = ol;
                        out_r[i] = or_old + (or_new - or_old) * alpha;
                    }
                    if self.reconverge_rem == 0 {
                        self.stereo_split_active = false;
                        self.split_processed = false;
                    }
                    for i in xfade_n..frames {
                        let [l, r] = self.inner.process_sample([in_l[i], in_r[i]]);
                        out_l[i] = l;
                        out_r[i] = r;
                    }
                }
            }
            OversampleStage::X2(os) => {
                for i in 0..frames {
                    let alpha = if self.stereo_split_active && self.reconverge_rem > 0 {
                        let done = STEREO_RECONVERGE_SAMPLES - self.reconverge_rem + 1;
                        self.reconverge_rem -= 1;
                        Some(done as f32 / total)
                    } else {
                        None
                    };
                    let split = self.stereo_split_active;
                    let (ol, or) = os.process_frame(in_l[i], in_r[i], |l, r| {
                        if !split {
                            let [ol, or] = self.inner.process_sample([l, r]);
                            (ol, or)
                        } else if let Some(a) = alpha {
                            let [ol, or_new] = self.inner.process_sample([l, r]);
                            let [_, or_old] = self.inner_r.process_sample([0.0, r]);
                            (ol, or_old + (or_new - or_old) * a)
                        } else {
                            let [ol, _] = self.inner.process_sample([l, r]);
                            let [_, or] = self.inner_r.process_sample([0.0, r]);
                            (ol, or)
                        }
                    });
                    out_l[i] = ol;
                    out_r[i] = or;
                    if alpha.is_some() && self.reconverge_rem == 0 {
                        self.stereo_split_active = false;
                        self.split_processed = false;
                    }
                }
            }
            OversampleStage::X4(os) => {
                for i in 0..frames {
                    let alpha = if self.stereo_split_active && self.reconverge_rem > 0 {
                        let done = STEREO_RECONVERGE_SAMPLES - self.reconverge_rem + 1;
                        self.reconverge_rem -= 1;
                        Some(done as f32 / total)
                    } else {
                        None
                    };
                    let split = self.stereo_split_active;
                    let (ol, or) = os.process_frame(in_l[i], in_r[i], |l, r| {
                        if !split {
                            let [ol, or] = self.inner.process_sample([l, r]);
                            (ol, or)
                        } else if let Some(a) = alpha {
                            let [ol, or_new] = self.inner.process_sample([l, r]);
                            let [_, or_old] = self.inner_r.process_sample([0.0, r]);
                            (ol, or_old + (or_new - or_old) * a)
                        } else {
                            let [ol, _] = self.inner.process_sample([l, r]);
                            let [_, or] = self.inner_r.process_sample([0.0, r]);
                            (ol, or)
                        }
                    });
                    out_l[i] = ol;
                    out_r[i] = or;
                    if alpha.is_some() && self.reconverge_rem == 0 {
                        self.stereo_split_active = false;
                        self.split_processed = false;
                    }
                }
            }
            OversampleStage::X8(os) => {
                for i in 0..frames {
                    let alpha = if self.stereo_split_active && self.reconverge_rem > 0 {
                        let done = STEREO_RECONVERGE_SAMPLES - self.reconverge_rem + 1;
                        self.reconverge_rem -= 1;
                        Some(done as f32 / total)
                    } else {
                        None
                    };
                    let split = self.stereo_split_active;
                    let (ol, or) = os.process_frame(in_l[i], in_r[i], |l, r| {
                        if !split {
                            let [ol, or] = self.inner.process_sample([l, r]);
                            (ol, or)
                        } else if let Some(a) = alpha {
                            let [ol, or_new] = self.inner.process_sample([l, r]);
                            let [_, or_old] = self.inner_r.process_sample([0.0, r]);
                            (ol, or_old + (or_new - or_old) * a)
                        } else {
                            let [ol, _] = self.inner.process_sample([l, r]);
                            let [_, or] = self.inner_r.process_sample([0.0, r]);
                            (ol, or)
                        }
                    });
                    out_l[i] = ol;
                    out_r[i] = or;
                    if alpha.is_some() && self.reconverge_rem == 0 {
                        self.stereo_split_active = false;
                        self.split_processed = false;
                    }
                }
            }
        }
        self.inner.settle([in_l, in_r]);
        if was_stereo_split {
            self.inner_r.settle([in_l, in_r]);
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
            self.inner_r.transfer_processing_state_from(&self.inner);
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
    fn latency_samples(&self) -> usize {
        self.oversample.latency_samples()
    }
    fn reset(&mut self) {
        self.inner.reset();
        self.inner_r.reset();
        self.oversample.reset();
        self.reconverge_rem = 0;
        self.split_processed = false;
        self.stereo_split_active = self.stereo_mask != 0;
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = sibling::<Self>(previous) else {
            return false;
        };
        if !self.oversample.transfer_state_from(&prev.oversample) {
            return false;
        }
        self.inner.transfer_processing_state_from(&prev.inner);
        self.inner_r.transfer_processing_state_from(&prev.inner_r);
        self.stereo_mask = prev.stereo_mask;
        self.stereo_split_active = prev.stereo_split_active;
        self.reconverge_rem = prev.reconverge_rem;
        self.split_processed = prev.split_processed;
        true
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct DistortionFactory(CustomNodeSpec);
impl CustomNodeFactory for DistortionFactory {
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
        let oversample = OversampleStage::from_config_default_x2(config);
        let eff_sr = sr * oversample.rate_multiplier();
        Ok(Box::new(DistortionNode {
            inner: crate::distortion::Distortion::new(eff_sr, 4.0, 0.7, 0.8),
            inner_r: crate::distortion::Distortion::new(eff_sr, 4.0, 0.7, 0.8),
            oversample,
            stereo_mask: 0,
            stereo_split_active: false,
            reconverge_rem: 0,
            split_processed: false,
        }))
    }
}

pub fn distortion_factory() -> DistortionFactory {
    DistortionFactory(CustomNodeSpec {
        type_id: "manifold/distortion".into(),
        display_name: "Distortion".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "drive", 1.0_f32, 30.0_f32, 4.0_f32, false),
            param(1, "wetMix", 0.0_f32, 1.0_f32, 0.7_f32, false),
            param(2, "output", 0.0_f32, 2.0_f32, 0.8_f32, false),
        ],
    })
}

struct WaveShaperNode {
    inner: crate::waveshaper::WaveShaper,
    inner_r: crate::waveshaper::WaveShaper,
    oversample: OversampleStage,
    stereo_mask: u32,
    stereo_split_active: bool,
    reconverge_rem: usize,
    split_processed: bool,
}
impl CustomNode for WaveShaperNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        let was_stereo_split = self.stereo_split_active;
        let total = STEREO_RECONVERGE_SAMPLES as f32;
        if matches!(self.oversample, OversampleStage::Off) {
            if !was_stereo_split {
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
            let (in_l, in_r) = (&in_l[..frames], &in_r[..frames]);
            if self.inner.is_bypassed() && self.inner_r.is_bypassed() {
                out_l[..frames].copy_from_slice(in_l);
                out_r[..frames].copy_from_slice(in_r);
                self.inner.reset();
                self.inner_r.reset();
                self.reconverge_rem = 0;
                self.split_processed = false;
                self.stereo_split_active = self.stereo_mask != 0;
                return;
            }
            if self.inner.skip([in_l, in_r]) && self.inner_r.skip([in_l, in_r]) {
                out_l[..frames].fill(0.0);
                out_r[..frames].fill(0.0);
                self.inner.reset();
                self.inner_r.reset();
                self.reconverge_rem = 0;
                self.split_processed = false;
                self.stereo_split_active = self.stereo_mask != 0;
                return;
            }
            self.split_processed = true;
            if self.reconverge_rem == 0 {
                for i in 0..frames {
                    let [l, _] = self.inner.process_sample([in_l[i], in_r[i]]);
                    let [_, r] = self.inner_r.process_sample([0.0, in_r[i]]);
                    out_l[i] = l;
                    out_r[i] = r;
                }
            } else {
                let xfade_n = frames.min(self.reconverge_rem);
                for i in 0..xfade_n {
                    let done = STEREO_RECONVERGE_SAMPLES - self.reconverge_rem + 1;
                    let alpha = done as f32 / total;
                    self.reconverge_rem -= 1;
                    let [ol, or_new] = self.inner.process_sample([in_l[i], in_r[i]]);
                    let [_, or_old] = self.inner_r.process_sample([0.0, in_r[i]]);
                    out_l[i] = ol;
                    out_r[i] = or_old + (or_new - or_old) * alpha;
                }
                if self.reconverge_rem == 0 {
                    self.stereo_split_active = false;
                    self.split_processed = false;
                }
                for i in xfade_n..frames {
                    let [l, r] = self.inner.process_sample([in_l[i], in_r[i]]);
                    out_l[i] = l;
                    out_r[i] = r;
                }
            }
            self.inner.settle([in_l, in_r]);
            self.inner_r.settle([in_l, in_r]);
            return;
        }
        if (!was_stereo_split && self.inner.skip(input))
            || (was_stereo_split && self.inner.skip(input) && self.inner_r.skip(input))
        {
            let [out_l, out_r] = output;
            out_l.fill(0.0);
            out_r.fill(0.0);
            self.inner.reset();
            self.inner_r.reset();
            self.oversample.reset();
            self.reconverge_rem = 0;
            self.split_processed = false;
            self.stereo_split_active = self.stereo_mask != 0;
            return;
        }
        if was_stereo_split {
            self.split_processed = true;
        }
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        match &mut self.oversample {
            OversampleStage::Off => {}
            OversampleStage::X2(os) => {
                for i in 0..frames {
                    let alpha = if self.stereo_split_active && self.reconverge_rem > 0 {
                        let done = STEREO_RECONVERGE_SAMPLES - self.reconverge_rem + 1;
                        self.reconverge_rem -= 1;
                        Some(done as f32 / total)
                    } else {
                        None
                    };
                    let split = self.stereo_split_active;
                    let (ol, or) = os.process_frame(in_l[i], in_r[i], |l, r| {
                        if !split {
                            let [ol, or] = self.inner.process_sample([l, r]);
                            (ol, or)
                        } else if let Some(a) = alpha {
                            let [ol, or_new] = self.inner.process_sample([l, r]);
                            let [_, or_old] = self.inner_r.process_sample([0.0, r]);
                            (ol, or_old + (or_new - or_old) * a)
                        } else {
                            let [ol, _] = self.inner.process_sample([l, r]);
                            let [_, or] = self.inner_r.process_sample([0.0, r]);
                            (ol, or)
                        }
                    });
                    out_l[i] = ol;
                    out_r[i] = or;
                    if alpha.is_some() && self.reconverge_rem == 0 {
                        self.stereo_split_active = false;
                        self.split_processed = false;
                    }
                }
            }
            OversampleStage::X4(os) => {
                for i in 0..frames {
                    let alpha = if self.stereo_split_active && self.reconverge_rem > 0 {
                        let done = STEREO_RECONVERGE_SAMPLES - self.reconverge_rem + 1;
                        self.reconverge_rem -= 1;
                        Some(done as f32 / total)
                    } else {
                        None
                    };
                    let split = self.stereo_split_active;
                    let (ol, or) = os.process_frame(in_l[i], in_r[i], |l, r| {
                        if !split {
                            let [ol, or] = self.inner.process_sample([l, r]);
                            (ol, or)
                        } else if let Some(a) = alpha {
                            let [ol, or_new] = self.inner.process_sample([l, r]);
                            let [_, or_old] = self.inner_r.process_sample([0.0, r]);
                            (ol, or_old + (or_new - or_old) * a)
                        } else {
                            let [ol, _] = self.inner.process_sample([l, r]);
                            let [_, or] = self.inner_r.process_sample([0.0, r]);
                            (ol, or)
                        }
                    });
                    out_l[i] = ol;
                    out_r[i] = or;
                    if alpha.is_some() && self.reconverge_rem == 0 {
                        self.stereo_split_active = false;
                        self.split_processed = false;
                    }
                }
            }
            OversampleStage::X8(os) => {
                for i in 0..frames {
                    let alpha = if self.stereo_split_active && self.reconverge_rem > 0 {
                        let done = STEREO_RECONVERGE_SAMPLES - self.reconverge_rem + 1;
                        self.reconverge_rem -= 1;
                        Some(done as f32 / total)
                    } else {
                        None
                    };
                    let split = self.stereo_split_active;
                    let (ol, or) = os.process_frame(in_l[i], in_r[i], |l, r| {
                        if !split {
                            let [ol, or] = self.inner.process_sample([l, r]);
                            (ol, or)
                        } else if let Some(a) = alpha {
                            let [ol, or_new] = self.inner.process_sample([l, r]);
                            let [_, or_old] = self.inner_r.process_sample([0.0, r]);
                            (ol, or_old + (or_new - or_old) * a)
                        } else {
                            let [ol, _] = self.inner.process_sample([l, r]);
                            let [_, or] = self.inner_r.process_sample([0.0, r]);
                            (ol, or)
                        }
                    });
                    out_l[i] = ol;
                    out_r[i] = or;
                    if alpha.is_some() && self.reconverge_rem == 0 {
                        self.stereo_split_active = false;
                        self.split_processed = false;
                    }
                }
            }
        }
        self.inner.settle(input);
        if was_stereo_split {
            self.inner_r.settle(input);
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
            let _ = self.inner_r.transfer_processing_state_from(&self.inner);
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
    fn latency_samples(&self) -> usize {
        self.oversample.latency_samples()
    }
    fn reset(&mut self) {
        self.inner.reset();
        self.inner_r.reset();
        self.oversample.reset();
        self.reconverge_rem = 0;
        self.split_processed = false;
        self.stereo_split_active = self.stereo_mask != 0;
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = sibling::<Self>(previous) else {
            return false;
        };
        if !self.oversample.is_compatible(&prev.oversample)
            || !self.inner.transfer_processing_state_from(&prev.inner)
        {
            return false;
        }
        let _ = self.inner_r.transfer_processing_state_from(&prev.inner_r);
        self.stereo_mask = prev.stereo_mask;
        self.stereo_split_active = prev.stereo_split_active;
        self.reconverge_rem = prev.reconverge_rem;
        self.split_processed = prev.split_processed;
        self.oversample.transfer_state_from(&prev.oversample)
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct WaveShaperFactory(CustomNodeSpec);
impl CustomNodeFactory for WaveShaperFactory {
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
        let oversample = OversampleStage::from_config_default_x2(config);
        let eff_sr = sr * oversample.rate_multiplier();
        Ok(Box::new(WaveShaperNode {
            inner: crate::waveshaper::WaveShaper::new(eff_sr, crate::waveshaper::DEFAULTS),
            inner_r: crate::waveshaper::WaveShaper::new(eff_sr, crate::waveshaper::DEFAULTS),
            oversample,
            stereo_mask: 0,
            stereo_split_active: false,
            reconverge_rem: 0,
            split_processed: false,
        }))
    }
}

pub fn wave_shaper_factory() -> WaveShaperFactory {
    WaveShaperFactory(CustomNodeSpec {
        type_id: "manifold/wave-shaper".into(),
        display_name: "Wave Shaper".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "curve", 0.0_f32, 6.0_f32, 0.0_f32, true),
            param(1, "driveDb", 0.0_f32, 40.0_f32, 12.0_f32, false),
            param(2, "outputDb", -20.0_f32, 20.0_f32, 0.0_f32, false),
            param(3, "preFilterHz", 0.0_f32, 20000.0_f32, 0.0_f32, false),
            param(4, "postFilterHz", 0.0_f32, 20000.0_f32, 0.0_f32, false),
            param(5, "bias", -1.0_f32, 1.0_f32, 0.0_f32, false),
            param(6, "wetMix", 0.0_f32, 1.0_f32, 1.0_f32, false),
        ],
    })
}

struct WavefolderNode {
    inner: crate::wavefolder::Wavefolder,
    oversample: OversampleStage,
}

impl CustomNode for WavefolderNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        if matches!(self.oversample, OversampleStage::Off) {
            if self.inner.is_bypassed() {
                let n = output[0]
                    .len()
                    .min(output[1].len())
                    .min(input[0].len())
                    .min(input[1].len());
                output[0][..n].copy_from_slice(&input[0][..n]);
                output[1][..n].copy_from_slice(&input[1][..n]);
                self.inner.snap_idle();
                return;
            }
            if self.inner.is_state_silent() {
                let n = output[0]
                    .len()
                    .min(output[1].len())
                    .min(input[0].len())
                    .min(input[1].len());
                let mut peak = 0.0f32;
                for (&l, &r) in input[0][..n].iter().zip(&input[1][..n]) {
                    let a = l.abs().max(r.abs());
                    if a > peak {
                        peak = a;
                    }
                }
                if peak <= 1e-7 {
                    output[0][..n].fill(0.0);
                    output[1][..n].fill(0.0);
                    self.inner.snap_idle();
                    return;
                }
            }
            self.inner.process_planar(input, output);
            return;
        }
        match &mut self.oversample {
            OversampleStage::Off => unreachable!(),
            OversampleStage::X2(os) => {
                os.process_block(input, output, |l, r| self.inner.process_frame(l, r));
            }
            OversampleStage::X4(os) => {
                os.process_block(input, output, |l, r| self.inner.process_frame(l, r));
            }
            OversampleStage::X8(os) => {
                os.process_block(input, output, |l, r| self.inner.process_frame(l, r));
            }
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.inner.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.inner.target_parameter(id)
    }
    fn latency_samples(&self) -> usize {
        self.oversample.latency_samples()
    }
    fn reset(&mut self) {
        self.inner.reset();
        self.oversample.reset();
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
        self.oversample.transfer_state_from(&prev.oversample)
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct WavefolderFactory(CustomNodeSpec);
impl CustomNodeFactory for WavefolderFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            supports_atomic_parameter_commit: true,
            ..LIVE_STATE_CAPABILITIES
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn presentation_spec(&self) -> Option<&'static manifold_node::DevicePresentationSpec> {
        Some(&crate::presentation::WAVEFOLDER_PRESENTATION)
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = max_frames;
        let oversample = OversampleStage::from_config_default_x2(config);
        let eff_sr = sr * oversample.rate_multiplier();
        Ok(Box::new(WavefolderNode {
            inner: crate::wavefolder::Wavefolder::new(eff_sr, crate::wavefolder::DEFAULTS),
            oversample,
        }))
    }
}

pub fn wavefolder_factory() -> WavefolderFactory {
    WavefolderFactory(CustomNodeSpec {
        type_id: "manifold/wavefolder".into(),
        display_name: "Wavefolder".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "topology", 0.0_f32, 3.0_f32, 0.0_f32, true),
            param(1, "folds", 1.0_f32, 8.0_f32, 2.5_f32, false),
            param(2, "symmetry", -1.0_f32, 1.0_f32, 0.0_f32, false),
            param(3, "dampHz", 1000.0_f32, 20000.0_f32, 14000.0_f32, false),
            param(4, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
        ],
    })
}

#[cfg(test)]
mod distortion_stereo_tests {
    use super::*;
    use manifold_node::{MAX_CUSTOM_PORTS, SignalKind};

    #[test]
    fn distortion_stereo_split_and_reconverge_stays_continuous() {
        let factory = distortion_factory();
        let config = CustomNodeConfig::new().with("oversample", 1.0);
        let mut node = factory.prepare(&config, 48_000.0, 256).unwrap();
        let tone: Vec<f32> = (0..128)
            .map(|i| 0.35 * (std::f32::consts::TAU * 220.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut out_l = [0.0_f32; 128];
        let mut out_r = [0.0_f32; 128];

        let run = |node: &mut dyn CustomNode, out_l: &mut [f32], out_r: &mut [f32]| {
            let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
            let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
            let mut extra = Vec::new();
            let mut ctx = CustomProcessCtx::new(
                128,
                48_000.0,
                128,
                1,
                in_sigs,
                [&tone[..]; MAX_CUSTOM_PORTS],
                [&tone[..]; MAX_CUSTOM_PORTS],
                1,
                out_sigs,
                out_l,
                out_r,
                &mut extra,
            );
            node.process(&mut ctx);
        };

        for _ in 0..8 {
            run(node.as_mut(), &mut out_l, &mut out_r);
        }
        assert!(node.set_parameter_stereo(0, 4.0, 6.0));
        for _ in 0..8 {
            run(node.as_mut(), &mut out_l, &mut out_r);
        }
        assert!(node.set_parameter_stereo(0, 4.0, 4.0));
        let mut prev_r = out_r[127];
        let mut max_step = 0.0_f32;
        for _ in 0..4 {
            run(node.as_mut(), &mut out_l, &mut out_r);
            for &s in &out_r {
                max_step = max_step.max((s - prev_r).abs());
                prev_r = s;
            }
        }
        assert!(
            max_step < 0.25,
            "Distortion clicked on stereo reconverge: max_step={max_step}"
        );
    }

    #[test]
    fn waveshaper_and_bitcrusher_stereo_params_diverge_and_stay_continuous() {
        let sr = 48_000.0;
        // 375 Hz = exact 1 full zero-mean sine cycle per 128-sample block at 48 kHz.
        let tone: Vec<f32> = (0..128)
            .map(|i| 0.4 * (std::f32::consts::TAU * 375.0 * i as f32 / sr).sin())
            .collect();
        let run = |node: &mut dyn CustomNode, out_l: &mut [f32], out_r: &mut [f32]| {
            let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
            let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
            let mut extra = Vec::new();
            let mut ctx = CustomProcessCtx::new(
                128,
                sr,
                128,
                1,
                in_sigs,
                [&tone[..]; MAX_CUSTOM_PORTS],
                [&tone[..]; MAX_CUSTOM_PORTS],
                1,
                out_sigs,
                out_l,
                out_r,
                &mut extra,
            );
            node.process(&mut ctx);
        };

        // 1) WaveShaper at 1x and 2x oversampling
        let ws_factory = wave_shaper_factory();
        assert!(ws_factory.capabilities().supports_stereo_params);
        assert!(ws_factory.capabilities().transfers_live_state);
        for os in [1.0_f64, 2.0] {
            let mut ws = ws_factory
                .prepare(&CustomNodeConfig::new().with("oversample", os), sr, 128)
                .unwrap();
            let mut out_l = [0.0_f32; 128];
            let mut out_r = [0.0_f32; 128];
            for _ in 0..8 {
                run(ws.as_mut(), &mut out_l, &mut out_r);
            }
            assert!(ws.set_parameter_stereo(1, 6.0, 28.0)); // driveDb split
            run(ws.as_mut(), &mut out_l, &mut out_r);
            assert!(
                (out_l[0] - out_r[0]).abs() < 2e-2,
                "WaveShaper os={os}x jumped on first split: L={} R={}",
                out_l[0],
                out_r[0]
            );
            for _ in 0..8 {
                run(ws.as_mut(), &mut out_l, &mut out_r);
            }
            let mut split_diff = 0.0_f32;
            for i in 0..128 {
                split_diff = split_diff.max((out_l[i] - out_r[i]).abs());
            }
            assert!(
                split_diff > 0.05,
                "WaveShaper os={os}x did not diverge L vs R: diff={split_diff}"
            );
            assert!(ws.set_parameter_stereo(1, 12.0, 12.0));
            for _ in 0..16 {
                run(ws.as_mut(), &mut out_l, &mut out_r);
            }
            let mut reconv_diff = 0.0_f32;
            for i in 0..128 {
                reconv_diff = reconv_diff.max((out_l[i] - out_r[i]).abs());
            }
            assert!(
                reconv_diff < 1e-3,
                "WaveShaper os={os}x failed to reconverge: diff={reconv_diff}"
            );
        }

        // 2) BitCrusher
        let bc_factory = bit_crusher_factory();
        assert!(bc_factory.capabilities().supports_stereo_params);
        let mut bc = bc_factory
            .prepare(&CustomNodeConfig::default(), sr, 128)
            .unwrap();
        let mut out_l = [0.0_f32; 128];
        let mut out_r = [0.0_f32; 128];
        for _ in 0..8 {
            run(bc.as_mut(), &mut out_l, &mut out_r);
        }
        assert!(bc.set_parameter_stereo(0, 12.0, 3.0)); // bits split
        run(bc.as_mut(), &mut out_l, &mut out_r);
        assert!(
            (out_l[0] - out_r[0]).abs() < 1e-2,
            "BitCrusher dropped held sample on first split: L={} R={}",
            out_l[0],
            out_r[0]
        );
        for _ in 0..16 {
            run(bc.as_mut(), &mut out_l, &mut out_r);
        }
        let mut bc_diff = 0.0_f32;
        for i in 0..128 {
            bc_diff = bc_diff.max((out_l[i] - out_r[i]).abs());
        }
        assert!(
            bc_diff > 0.05,
            "BitCrusher stereo split did not diverge: diff={bc_diff}"
        );
        assert!(bc.set_parameter_stereo(0, 8.0, 8.0));
        for _ in 0..64 {
            run(bc.as_mut(), &mut out_l, &mut out_r);
        }
        let mut bc_reconv = 0.0_f32;
        for i in 0..128 {
            bc_reconv = bc_reconv.max((out_l[i] - out_r[i]).abs());
        }
        assert!(
            bc_reconv < 1e-3,
            "BitCrusher failed to reconverge: diff={bc_reconv}"
        );
    }

    #[test]
    fn pc059a_shaping_nodes_clear_stereo_split_active_on_mono_return() {
        let sr = 48_000.0;
        let tone: Vec<f32> = (0..128)
            .map(|i| 0.35 * (std::f32::consts::TAU * 375.0 * i as f32 / sr).sin())
            .collect();
        let mut out_l = [0.0_f32; 128];
        let mut out_r = [0.0_f32; 128];
        let run = |node: &mut dyn CustomNode, out_l: &mut [f32], out_r: &mut [f32]| {
            let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
            let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
            let mut extra = Vec::new();
            let mut ctx = CustomProcessCtx::new(
                128,
                sr,
                128,
                1,
                in_sigs,
                [&tone[..]; MAX_CUSTOM_PORTS],
                [&tone[..]; MAX_CUSTOM_PORTS],
                1,
                out_sigs,
                out_l,
                out_r,
                &mut extra,
            );
            node.process(&mut ctx);
        };

        // 1) BitCrusherNode
        let mut bc = BitCrusherNode {
            inner: crate::bitcrusher::BitCrusher::new(sr, crate::bitcrusher::DEFAULTS),
            inner_r: crate::bitcrusher::BitCrusher::new(sr, crate::bitcrusher::DEFAULTS),
            scratch_l: vec![0.0; 128],
            scratch_r: vec![0.0; 128],
            stereo_mask: 0,
            stereo_split_active: false,
            reconverge_rem: 0,
            split_processed: false,
        };
        assert!(bc.set_parameter_stereo(0, 14.0, 3.0));
        for _ in 0..8 {
            run(&mut bc, &mut out_l, &mut out_r);
        }
        assert!(bc.stereo_split_active);
        assert!(bc.set_parameter(0, 8.0));
        run(&mut bc, &mut out_l, &mut out_r);
        assert_eq!(bc.stereo_mask, 0);
        assert!(
            !bc.stereo_split_active,
            "PC-059a: BitCrusherNode leaked stereo_split_active"
        );

        // 2) DistortionNode at 1x and 2x oversampling
        let dist_factory = distortion_factory();
        for os in [1.0_f64, 2.0] {
            let mut node = dist_factory
                .prepare(&CustomNodeConfig::new().with("oversample", os), sr, 128)
                .unwrap();
            assert!(node.set_parameter_stereo(0, 2.0, 16.0));
            for _ in 0..8 {
                run(node.as_mut(), &mut out_l, &mut out_r);
            }
            assert!(
                node.as_any_mut()
                    .unwrap()
                    .downcast_mut::<DistortionNode>()
                    .unwrap()
                    .stereo_split_active
            );
            assert!(node.set_parameter(0, 4.0));
            run(node.as_mut(), &mut out_l, &mut out_r);
            let c = node
                .as_any_mut()
                .unwrap()
                .downcast_mut::<DistortionNode>()
                .unwrap();
            assert_eq!(c.stereo_mask, 0);
            assert!(
                !c.stereo_split_active,
                "PC-059a: DistortionNode os={os} leaked stereo_split_active"
            );
        }

        // 3) WaveShaperNode at 1x and 2x oversampling
        let ws_factory = wave_shaper_factory();
        for os in [1.0_f64, 2.0] {
            let mut node = ws_factory
                .prepare(&CustomNodeConfig::new().with("oversample", os), sr, 128)
                .unwrap();
            assert!(node.set_parameter_stereo(1, 6.0, 26.0));
            for _ in 0..8 {
                run(node.as_mut(), &mut out_l, &mut out_r);
            }
            assert!(
                node.as_any_mut()
                    .unwrap()
                    .downcast_mut::<WaveShaperNode>()
                    .unwrap()
                    .stereo_split_active
            );
            assert!(node.set_parameter(1, 12.0));
            run(node.as_mut(), &mut out_l, &mut out_r);
            let c = node
                .as_any_mut()
                .unwrap()
                .downcast_mut::<WaveShaperNode>()
                .unwrap();
            assert_eq!(c.stereo_mask, 0);
            assert!(
                !c.stereo_split_active,
                "PC-059a: WaveShaperNode os={os} leaked stereo_split_active"
            );
        }
    }
}
