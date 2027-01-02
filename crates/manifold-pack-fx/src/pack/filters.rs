use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, GraphError, NodeCapabilities,
};

use super::{
    LIVE_STATE_STEREO_CAPABILITIES, OversampleStage, STEREO_CAPABILITIES,
    STEREO_RECONVERGE_SAMPLES, blend_stereo_reconverge, param, sibling, tail_for_seconds,
};

struct FormantFilterNode {
    inner: crate::formant_filter::FormantFilter,
    inner_r: crate::formant_filter::FormantFilter,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
    tail: u32,
    stereo_mask: u32,
    stereo_split_active: bool,
    reconverge_rem: usize,
    split_processed: bool,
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
            if !self.stereo_split_active {
                self.inner
                    .process_planar(sub_in, [&mut out_l[off..off + n], &mut out_r[off..off + n]]);
            } else {
                self.inner
                    .process_planar(sub_in, [&mut out_l[off..off + n], &mut self.scratch_r[..n]]);
                self.inner_r
                    .process_planar(sub_in, [&mut self.scratch_l[..n], &mut out_r[off..off + n]]);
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
    fn tail_samples(&self) -> Option<u32> {
        Some(self.tail)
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
            tail: tail_for_seconds(sr, 0.25),
            stereo_mask: 0,
            stereo_split_active: false,
            reconverge_rem: 0,
            split_processed: false,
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
            param(5, "subBypassHz", 0.0_f32, 300.0_f32, 0.0_f32, false),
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
    stereo_mask: u32,
    stereo_split_active: bool,
    reconverge_rem: usize,
    split_processed: bool,
}

impl CustomNode for AnalogFilterNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let tier = ctx.quality_tier();
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let fm = ctx.input_audio(1);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.inner.set_quality_tier(tier);
        if self.stereo_split_active {
            self.inner_r.set_quality_tier(tier);
        }
        if (!self.stereo_split_active && self.inner.is_bypassed())
            || (self.stereo_split_active && self.inner.is_bypassed() && self.inner_r.is_bypassed())
        {
            let n = output[0]
                .len()
                .min(output[1].len())
                .min(input[0].len())
                .min(input[1].len());
            if matches!(self.oversample, OversampleStage::Off) {
                output[0][..n].copy_from_slice(&input[0][..n]);
                output[1][..n].copy_from_slice(&input[1][..n]);
            } else {
                let [in_l, in_r] = input;
                let [out_l, out_r] = output;
                for i in 0..n {
                    let (dl, dr) = self.inner.push_read_dry_delay(in_l[i], in_r[i]);
                    let (fl, fr) = match fm {
                        Some([a, b]) => (
                            a.get(i).copied().unwrap_or(0.0),
                            b.get(i).copied().unwrap_or(0.0),
                        ),
                        None => (0.0, 0.0),
                    };
                    self.inner.push_fm(fl, fr);
                    if self.stereo_split_active {
                        let _ = self.inner_r.push_read_dry_delay(in_l[i], in_r[i]);
                        self.inner_r.push_fm(fl, fr);
                    }
                    out_l[i] = dl;
                    out_r[i] = dr;
                }
                self.oversample.reset();
            }
            self.inner.snap_bypassed();
            self.inner_r.snap_bypassed();
            self.reconverge_rem = 0;
            self.split_processed = false;
            self.stereo_split_active = self.stereo_mask != 0;
            return;
        }
        if self.stereo_split_active {
            self.split_processed = true;
        }
        let n = output[0]
            .len()
            .min(output[1].len())
            .min(input[0].len())
            .min(input[1].len());
        let total = STEREO_RECONVERGE_SAMPLES as f32;
        match &mut self.oversample {
            OversampleStage::Off => {
                if !self.stereo_split_active {
                    self.inner.process_planar(input, fm, output);
                } else if self.reconverge_rem == 0 {
                    let [in_l, in_r] = input;
                    let [out_l, out_r] = output;
                    let fm_l = fm.map(|[a, _]| &a[..n.min(a.len())]).unwrap_or(&[]);
                    let fm_r = fm.map(|[_, b]| &b[..n.min(b.len())]).unwrap_or(&[]);
                    self.inner
                        .process_mono_channel_planar(0, &in_l[..n], fm_l, &mut out_l[..n]);
                    self.inner_r
                        .process_mono_channel_planar(1, &in_r[..n], fm_r, &mut out_r[..n]);
                } else {
                    let [in_l, in_r] = input;
                    let [out_l, out_r] = output;
                    let xfade_n = n.min(self.reconverge_rem);
                    for i in 0..xfade_n {
                        let done = STEREO_RECONVERGE_SAMPLES - self.reconverge_rem + 1;
                        let alpha = done as f32 / total;
                        self.reconverge_rem -= 1;
                        let (fl, fr) = match fm {
                            Some([a, b]) => (
                                a.get(i).copied().unwrap_or(0.0),
                                b.get(i).copied().unwrap_or(0.0),
                            ),
                            None => (0.0, 0.0),
                        };
                        let (ol, or_new) = self.inner.process_frame(in_l[i], in_r[i], fl, fr);
                        let or_old = self.inner_r.process_mono_channel(1, in_r[i], fr);
                        out_l[i] = ol;
                        out_r[i] = or_old + (or_new - or_old) * alpha;
                    }
                    if self.reconverge_rem == 0 {
                        self.stereo_split_active = false;
                        self.split_processed = false;
                    }
                    if xfade_n < n {
                        let fm_tail = fm.map(|[a, b]| {
                            let s_a = xfade_n.min(a.len());
                            let s_b = xfade_n.min(b.len());
                            [&a[s_a..n.min(a.len())], &b[s_b..n.min(b.len())]]
                        });
                        self.inner.process_planar(
                            [&in_l[xfade_n..n], &in_r[xfade_n..n]],
                            fm_tail,
                            [&mut out_l[xfade_n..n], &mut out_r[xfade_n..n]],
                        );
                    }
                }
            }
            OversampleStage::X2(os) => {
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
                    let split = self.stereo_split_active;
                    let alpha = if split && self.reconverge_rem > 0 {
                        let done = STEREO_RECONVERGE_SAMPLES - self.reconverge_rem + 1;
                        self.reconverge_rem -= 1;
                        Some(done as f32 / total)
                    } else {
                        None
                    };
                    self.inner.push_fm(fl, fr);
                    if split {
                        self.inner_r.push_fm(fl, fr);
                    }
                    let mut sub = 0usize;
                    let (wl, wr) = os.process_frame(in_l[i], in_r[i], |l, r| {
                        let (fl_s, fr_s) = self.inner.read_fm_aligned(2, sub);
                        sub += 1;
                        if !split {
                            self.inner.process_frame_wet(l, r, fl_s, fr_s)
                        } else if let Some(a) = alpha {
                            let (ol, or_new) = self.inner.process_frame_wet(l, r, fl_s, fr_s);
                            let or_old = self.inner_r.process_mono_channel_wet(1, r, fr_s);
                            (ol, or_old + (or_new - or_old) * a)
                        } else {
                            let ol = self.inner.process_mono_channel_wet(0, l, fl_s);
                            let or = self.inner_r.process_mono_channel_wet(1, r, fr_s);
                            (ol, or)
                        }
                    });
                    let (dl, dr) = self.inner.push_read_dry_delay(in_l[i], in_r[i]);
                    let mix_l = self.inner.current_mix();
                    let mix_r = if split {
                        let _ = self.inner_r.push_read_dry_delay(in_l[i], in_r[i]);
                        let mr = self.inner_r.current_mix();
                        if let Some(a) = alpha {
                            mr + (mix_l - mr) * a
                        } else {
                            mr
                        }
                    } else {
                        mix_l
                    };
                    out_l[i] = dl * (1.0 - mix_l) + wl * mix_l;
                    out_r[i] = dr * (1.0 - mix_r) + wr * mix_r;
                    if alpha.is_some() && self.reconverge_rem == 0 {
                        self.stereo_split_active = false;
                        self.split_processed = false;
                    }
                }
            }
            OversampleStage::X4(os) => {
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
                    let split = self.stereo_split_active;
                    let alpha = if split && self.reconverge_rem > 0 {
                        let done = STEREO_RECONVERGE_SAMPLES - self.reconverge_rem + 1;
                        self.reconverge_rem -= 1;
                        Some(done as f32 / total)
                    } else {
                        None
                    };
                    self.inner.push_fm(fl, fr);
                    if split {
                        self.inner_r.push_fm(fl, fr);
                    }
                    let mut sub = 0usize;
                    let (wl, wr) = os.process_frame(in_l[i], in_r[i], |l, r| {
                        let (fl_s, fr_s) = self.inner.read_fm_aligned(4, sub);
                        sub += 1;
                        if !split {
                            self.inner.process_frame_wet(l, r, fl_s, fr_s)
                        } else if let Some(a) = alpha {
                            let (ol, or_new) = self.inner.process_frame_wet(l, r, fl_s, fr_s);
                            let or_old = self.inner_r.process_mono_channel_wet(1, r, fr_s);
                            (ol, or_old + (or_new - or_old) * a)
                        } else {
                            let ol = self.inner.process_mono_channel_wet(0, l, fl_s);
                            let or = self.inner_r.process_mono_channel_wet(1, r, fr_s);
                            (ol, or)
                        }
                    });
                    let (dl, dr) = self.inner.push_read_dry_delay(in_l[i], in_r[i]);
                    let mix_l = self.inner.current_mix();
                    let mix_r = if split {
                        let _ = self.inner_r.push_read_dry_delay(in_l[i], in_r[i]);
                        let mr = self.inner_r.current_mix();
                        if let Some(a) = alpha {
                            mr + (mix_l - mr) * a
                        } else {
                            mr
                        }
                    } else {
                        mix_l
                    };
                    out_l[i] = dl * (1.0 - mix_l) + wl * mix_l;
                    out_r[i] = dr * (1.0 - mix_r) + wr * mix_r;
                    if alpha.is_some() && self.reconverge_rem == 0 {
                        self.stereo_split_active = false;
                        self.split_processed = false;
                    }
                }
            }
            OversampleStage::X8(os) => {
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
                    let split = self.stereo_split_active;
                    let alpha = if split && self.reconverge_rem > 0 {
                        let done = STEREO_RECONVERGE_SAMPLES - self.reconverge_rem + 1;
                        self.reconverge_rem -= 1;
                        Some(done as f32 / total)
                    } else {
                        None
                    };
                    self.inner.push_fm(fl, fr);
                    if split {
                        self.inner_r.push_fm(fl, fr);
                    }
                    let mut sub = 0usize;
                    let (wl, wr) = os.process_frame(in_l[i], in_r[i], |l, r| {
                        let (fl_s, fr_s) = self.inner.read_fm_aligned(8, sub);
                        sub += 1;
                        if !split {
                            self.inner.process_frame_wet(l, r, fl_s, fr_s)
                        } else if let Some(a) = alpha {
                            let (ol, or_new) = self.inner.process_frame_wet(l, r, fl_s, fr_s);
                            let or_old = self.inner_r.process_mono_channel_wet(1, r, fr_s);
                            (ol, or_old + (or_new - or_old) * a)
                        } else {
                            let ol = self.inner.process_mono_channel_wet(0, l, fl_s);
                            let or = self.inner_r.process_mono_channel_wet(1, r, fr_s);
                            (ol, or)
                        }
                    });
                    let (dl, dr) = self.inner.push_read_dry_delay(in_l[i], in_r[i]);
                    let mix_l = self.inner.current_mix();
                    let mix_r = if split {
                        let _ = self.inner_r.push_read_dry_delay(in_l[i], in_r[i]);
                        let mr = self.inner_r.current_mix();
                        if let Some(a) = alpha {
                            mr + (mix_l - mr) * a
                        } else {
                            mr
                        }
                    } else {
                        mix_l
                    };
                    out_l[i] = dl * (1.0 - mix_l) + wl * mix_l;
                    out_r[i] = dr * (1.0 - mix_r) + wr * mix_r;
                    if alpha.is_some() && self.reconverge_rem == 0 {
                        self.stereo_split_active = false;
                        self.split_processed = false;
                    }
                }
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
            if self.stereo_mask == 0 && self.stereo_split_active {
                if !self.split_processed {
                    self.stereo_split_active = false;
                    self.reconverge_rem = 0;
                } else if self.reconverge_rem == 0 {
                    self.inner.sync_right_channel_from(&self.inner_r);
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
            let _ = self.inner_r.transfer_state_from(&self.inner);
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
    fn input_port_demanded(&self, port: usize) -> bool {
        if port == 1 {
            self.inner.uses_fm_input() || (self.stereo_split_active && self.inner_r.uses_fm_input())
        } else {
            true
        }
    }
    fn param_affects_demand(&self, id: u32) -> bool {
        matches!(id, 6 | 7)
    }
    fn latency_samples(&self) -> usize {
        self.oversample.latency_samples()
    }
    fn tail_samples(&self) -> Option<u32> {
        // Resonant analog topologies (Ladder24, Diode303, SallenKey) sustain self-oscillation
        // indefinitely at high resonance and both topology and resonance can be live-automated.
        // Report unbounded tail so hosts and offline bounces never truncate self-oscillation
        // (AnalogFilter sleeps internally when resonance < 0.90 and states are silent).
        None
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
            || !self.inner.transfer_state_from(&prev.inner)
        {
            return false;
        }
        let _ = self.inner_r.transfer_state_from(&prev.inner_r);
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
        let dry_latency = oversample.latency_samples();
        let mut inner =
            crate::analog_filter::AnalogFilter::new(eff_sr, crate::analog_filter::DEFAULTS);
        let mut inner_r =
            crate::analog_filter::AnalogFilter::new(eff_sr, crate::analog_filter::DEFAULTS);
        inner.set_dry_latency(dry_latency);
        inner_r.set_dry_latency(dry_latency);
        Ok(Box::new(AnalogFilterNode {
            inner,
            inner_r,
            oversample,
            stereo_mask: 0,
            stereo_split_active: false,
            reconverge_rem: 0,
            split_processed: false,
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
    reconverge_rem: usize,
    split_processed: bool,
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
            if !self.stereo_split_active {
                self.inner
                    .process_planar(sub_in, [&mut out_l[off..off + n], &mut out_r[off..off + n]]);
            } else {
                self.inner
                    .process_planar(sub_in, [&mut out_l[off..off + n], &mut self.scratch_r[..n]]);
                self.inner_r
                    .process_planar(sub_in, [&mut self.scratch_l[..n], &mut out_r[off..off + n]]);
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
            let _ = self.inner_r.transfer_state_from(&self.inner);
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
        self.reconverge_rem = prev.reconverge_rem;
        self.split_processed = prev.split_processed;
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
            reconverge_rem: 0,
            split_processed: false,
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

    #[test]
    fn oversampled_dry_and_wet_paths_align_sample_accurately_at_2x_4x_8x_and_crossfade() {
        let factory = analog_filter_factory();
        let sr = 48_000.0;
        let n = 128usize;
        let mut imp = vec![0.0_f32; n];
        imp[0] = 1.0;
        let zero = vec![0.0_f32; n];

        for &(os, expected_lat) in &[(1.0_f64, 0usize), (2.0, 29), (4.0, 36), (8.0, 38)] {
            let cfg = CustomNodeConfig::new().with("oversample", os);
            for &mix in &[0.0_f32, 0.0001, 0.5, 1.0] {
                let mut node = factory.prepare(&cfg, sr, n).unwrap();
                assert_eq!(node.latency_samples(), expected_lat);
                assert!(node.set_parameter(1, 18_000.0)); // wide-open LP so wet impulse stays sharp
                assert!(node.set_parameter(2, 0.0));
                assert!(node.set_parameter(7, mix));
                node.reset();

                let mut out_l = vec![0.0_f32; n];
                let mut out_r = vec![0.0_f32; n];
                run_block(
                    node.as_mut(),
                    &imp,
                    &imp,
                    &zero,
                    &zero,
                    &mut out_l,
                    &mut out_r,
                );
                let (peak_idx, peak_val) =
                    out_l
                        .iter()
                        .enumerate()
                        .fold((0usize, 0.0_f32), |(bi, bv), (i, &v)| {
                            if v.abs() > bv { (i, v.abs()) } else { (bi, bv) }
                        });
                let expected_peak = if mix >= 0.99 {
                    // 4-pole 24 dB LP at 18 kHz has ~1 sample intrinsic filter group delay at 1x;
                    // at 2x/4x/8x its impulse peaks at expected_lat (or +1).
                    expected_lat..=expected_lat + 1
                } else {
                    expected_lat..=expected_lat
                };
                assert!(
                    expected_peak.contains(&peak_idx) && peak_val > 0.25,
                    "F01 regression: os={os}x mix={mix} expected peak in {expected_peak:?}, got peak_idx={peak_idx} (val={peak_val})"
                );
            }

            // Crossfade from mix=0 to mix=0.5 mid-stream must stay latency-aligned with zero jump.
            let mut cf = factory.prepare(&cfg, sr, n).unwrap();
            assert!(cf.set_parameter(1, 18_000.0));
            assert!(cf.set_parameter(2, 0.0));
            assert!(cf.set_parameter(7, 0.0));
            cf.reset();
            let dc = vec![0.4_f32; n];
            let mut out_l = vec![0.0_f32; n];
            let mut out_r = vec![0.0_f32; n];
            run_block(cf.as_mut(), &dc, &dc, &zero, &zero, &mut out_l, &mut out_r);
            let prev = out_l[n - 1];
            assert!(cf.set_parameter(7, 0.5));
            run_block(cf.as_mut(), &dc, &dc, &zero, &zero, &mut out_l, &mut out_r);
            let step0 = (out_l[0] - prev).abs();
            assert!(
                step0 < 0.05,
                "F01 crossfade regression: os={os}x jumped on mix 0->0.5: prev={prev}, out0={}",
                out_l[0]
            );
        }
    }

    #[test]
    fn oversampled_audio_rate_fm_aligns_with_signal_at_zero_offset() {
        let factory = analog_filter_factory();
        let sr = 48_000.0;
        let n = 128usize;
        let imp_frame = 16usize;
        let mut audio = vec![0.0_f32; n];
        audio[imp_frame] = 0.1;
        let zero = vec![0.0_f32; n];

        for &os in &[1.0_f64, 2.0, 4.0, 8.0] {
            let cfg = CustomNodeConfig::new().with("oversample", os);
            let run_with_fm = |fm_slice: &[f32]| -> Vec<f32> {
                let mut node = factory.prepare(&cfg, sr, n).unwrap();
                assert!(node.set_parameter(0, 0.0)); // Ladder24
                assert!(node.set_parameter(1, 1000.0));
                assert!(node.set_parameter(2, 0.0));
                assert!(node.set_parameter(4, 0.0));
                assert!(node.set_parameter(6, 1.0)); // fmDepth = 1
                assert!(node.set_parameter(7, 1.0));
                node.reset();
                let mut ol = vec![0.0_f32; n];
                let mut or = vec![0.0_f32; n];
                run_block(
                    node.as_mut(),
                    &audio,
                    &audio,
                    fm_slice,
                    fm_slice,
                    &mut ol,
                    &mut or,
                );
                ol
            };

            let ref_out = run_with_fm(&zero);
            let mut sync_effect = 0.0_f32;
            let mut best_offset = 0usize;
            let mut best_effect = 0.0_f32;
            for offset in 0..=40usize {
                let mut fm = vec![0.0_f32; n];
                if imp_frame + offset < n {
                    fm[imp_frame + offset] = 1.0;
                }
                let out = run_with_fm(&fm);
                let diff = out
                    .iter()
                    .zip(&ref_out)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0_f32, f32::max);
                if offset == 0 {
                    sync_effect = diff;
                }
                if diff > best_effect {
                    best_effect = diff;
                    best_offset = offset;
                }
            }
            assert!(
                sync_effect > 0.01 && best_offset <= 2,
                "F02 regression: os={os}x FM misaligned: sync_effect={sync_effect}, best_offset={best_offset} (best_effect={best_effect})"
            );
        }
    }

    #[test]
    fn self_oscillating_analog_filter_reports_unbounded_tail_and_sustains_past_half_second() {
        let factory = analog_filter_factory();
        let sr = 48_000.0;
        let block = 128usize;
        let total = 48_000usize; // 1.0 second

        for &topo in &[0.0_f32, 1.0, 2.0] {
            let mut node = factory
                .prepare(&CustomNodeConfig::new(), sr, block)
                .unwrap();
            assert_eq!(
                node.tail_samples(),
                None,
                "F04 regression: AnalogFilter must report unbounded tail (None) for self-oscillation safety"
            );
            assert!(node.set_parameter(0, topo));
            assert!(node.set_parameter(1, 1000.0));
            assert!(node.set_parameter(2, 1.05));
            assert!(node.set_parameter(7, 1.0));
            node.reset();

            let zero = vec![0.0_f32; block];
            let mut imp = vec![0.0_f32; block];
            imp[0] = 0.1;
            let mut out_l = vec![0.0_f32; block];
            let mut out_r = vec![0.0_f32; block];
            let mut late_sq_sum = 0.0_f64;
            let mut late_count = 0usize;
            for blk_idx in 0..(total / block) {
                let inp = if blk_idx == 0 { &imp } else { &zero };
                run_block(
                    node.as_mut(),
                    inp,
                    inp,
                    &zero,
                    &zero,
                    &mut out_l,
                    &mut out_r,
                );
                assert!(out_l.iter().all(|v| v.is_finite()));
                let frame_start = blk_idx * block;
                if frame_start >= 36_000 {
                    for &s in &out_l {
                        late_sq_sum += f64::from(s) * f64::from(s);
                        late_count += 1;
                    }
                }
            }
            let late_rms = (late_sq_sum / late_count as f64).sqrt();
            assert!(
                late_rms > 0.02,
                "F04 regression: topo={topo} at res=1.05 expected sustained oscillation at 0.75..1.0s, got rms={late_rms}"
            );
        }
    }

    #[test]
    fn pc059a_filter_nodes_clear_stereo_split_active_on_mono_return() {
        let sr = 48_000.0;
        let tone: Vec<f32> = (0..128)
            .map(|i| 0.35 * (std::f32::consts::TAU * 330.0 * i as f32 / sr).sin())
            .collect();
        let zero = [0.0_f32; 128];
        let mut out_l = [0.0_f32; 128];
        let mut out_r = [0.0_f32; 128];

        // 1) AnalogFilterNode at 1x and 2x oversampling
        let af_factory = analog_filter_factory();
        for os in [1.0_f64, 2.0] {
            let mut node = af_factory
                .prepare(&CustomNodeConfig::new().with("oversample", os), sr, 128)
                .unwrap();
            assert!(!node.set_parameter_stereo(999, 0.1, 0.9));
            {
                let c = node
                    .as_any_mut()
                    .unwrap()
                    .downcast_mut::<AnalogFilterNode>()
                    .unwrap();
                assert!(!c.stereo_split_active);
            }
            assert!(node.set_parameter_stereo(1, 400.0, 2400.0));
            for _ in 0..8 {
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
            let diff = out_l
                .iter()
                .zip(out_r.iter())
                .map(|(a, b)| (a - b).abs())
                .fold(0.0_f32, f32::max);
            assert!(diff > 0.05, "AnalogFilter os={os} did not diverge: {diff}");
            {
                let c = node
                    .as_any_mut()
                    .unwrap()
                    .downcast_mut::<AnalogFilterNode>()
                    .unwrap();
                assert!(c.stereo_split_active);
            }
            assert!(node.set_parameter(1, 1200.0));
            run_block(
                node.as_mut(),
                &tone,
                &tone,
                &zero,
                &zero,
                &mut out_l,
                &mut out_r,
            );
            {
                let c = node
                    .as_any_mut()
                    .unwrap()
                    .downcast_mut::<AnalogFilterNode>()
                    .unwrap();
                assert_eq!(c.stereo_mask, 0);
                assert!(
                    !c.stereo_split_active,
                    "PC-059a: AnalogFilterNode os={os} leaked stereo_split_active"
                );
            }
        }

        // 2) FormantFilterNode (direct concrete struct so we verify private stereo_split_active)
        let mut ff = FormantFilterNode {
            inner: crate::formant_filter::FormantFilter::new(sr, crate::formant_filter::DEFAULTS),
            inner_r: crate::formant_filter::FormantFilter::new(sr, crate::formant_filter::DEFAULTS),
            scratch_l: vec![0.0; 128],
            scratch_r: vec![0.0; 128],
            tail: tail_for_seconds(sr, 0.25),
            stereo_mask: 0,
            stereo_split_active: false,
            reconverge_rem: 0,
            split_processed: false,
        };
        assert!(ff.set_parameter_stereo(0, 0.0, 3.0));
        for _ in 0..8 {
            run_block(&mut ff, &tone, &tone, &zero, &zero, &mut out_l, &mut out_r);
        }
        assert!(ff.stereo_split_active);
        assert!(ff.set_parameter(0, 1.0));
        run_block(&mut ff, &tone, &tone, &zero, &zero, &mut out_l, &mut out_r);
        assert_eq!(ff.stereo_mask, 0);
        assert!(
            !ff.stereo_split_active,
            "PC-059a: FormantFilterNode leaked stereo_split_active"
        );

        // 3) ModalBankNode
        let mut mb = modal_bank_factory()
            .prepare(&CustomNodeConfig::default(), sr, 128)
            .unwrap();
        assert!(mb.set_parameter(6, 0.0));
        assert!(mb.set_parameter_stereo(1, 220.0, 520.0));
        for _ in 0..8 {
            run_block(
                mb.as_mut(),
                &tone,
                &tone,
                &zero,
                &zero,
                &mut out_l,
                &mut out_r,
            );
        }
        assert!(
            mb.as_any_mut()
                .unwrap()
                .downcast_mut::<ModalBankNode>()
                .unwrap()
                .stereo_split_active
        );
        assert!(mb.set_parameter(1, 300.0));
        run_block(
            mb.as_mut(),
            &tone,
            &tone,
            &zero,
            &zero,
            &mut out_l,
            &mut out_r,
        );
        let mb_c = mb
            .as_any_mut()
            .unwrap()
            .downcast_mut::<ModalBankNode>()
            .unwrap();
        assert_eq!(mb_c.stereo_mask, 0);
        assert!(
            !mb_c.stereo_split_active,
            "PC-059a: ModalBankNode leaked stereo_split_active"
        );
    }

    #[test]
    fn pc059b_analog_filter_stereo_split_single_channel_matches_dual_reference() {
        let factory = analog_filter_factory();
        let sr = 48_000.0;
        let in_l: Vec<f32> = (0..128)
            .map(|i| 0.35 * (std::f32::consts::TAU * 220.0 * i as f32 / sr).sin())
            .collect();
        let in_r: Vec<f32> = (0..128)
            .map(|i| 0.30 * (2.0 * (530.0 * i as f32 / sr).fract() - 1.0))
            .collect();
        let fm_l: Vec<f32> = (0..128)
            .map(|i| 0.4 * (std::f32::consts::TAU * 85.0 * i as f32 / sr).sin())
            .collect();
        let fm_r: Vec<f32> = (0..128)
            .map(|i| 0.4 * (std::f32::consts::TAU * 145.0 * i as f32 / sr).cos())
            .collect();

        // Verify all 8 topologies (Ladder24, Diode303, SallenKey, SemMorph, Comb+, Comb-, Formant, RingMod)
        // at 1x, 2x, and 4x oversampling against independent single-config reference instances.
        for topo in 0..8 {
            for os in [1.0_f64, 2.0, 4.0] {
                let cfg = CustomNodeConfig::new().with("oversample", os);
                let mut split = factory.prepare(&cfg, sr, 128).unwrap();
                let mut ref_l = factory.prepare(&cfg, sr, 128).unwrap();
                let mut ref_r = factory.prepare(&cfg, sr, 128).unwrap();

                for n in [&mut split, &mut ref_l, &mut ref_r] {
                    assert!(n.set_parameter(0, topo as f32));
                    assert!(n.set_parameter(3, 6.0)); // driveDb
                    assert!(n.set_parameter(7, 0.85)); // mix
                }
                // Divergent cutoff, resonance, morph, and fmDepth on L vs R
                assert!(split.set_parameter_stereo(1, 550.0, 2100.0));
                assert!(split.set_parameter_stereo(2, 0.35, 0.78));
                assert!(split.set_parameter_stereo(5, 0.15, 0.8));
                assert!(split.set_parameter_stereo(6, 0.25, -0.35));

                assert!(ref_l.set_parameter(1, 550.0));
                assert!(ref_l.set_parameter(2, 0.35));
                assert!(ref_l.set_parameter(5, 0.15));
                assert!(ref_l.set_parameter(6, 0.25));

                assert!(ref_r.set_parameter(1, 2100.0));
                assert!(ref_r.set_parameter(2, 0.78));
                assert!(ref_r.set_parameter(5, 0.8));
                assert!(ref_r.set_parameter(6, -0.35));

                split.reset();
                ref_l.reset();
                ref_r.reset();

                let mut sl = [0.0_f32; 128];
                let mut sr_out = [0.0_f32; 128];
                let mut rl = [0.0_f32; 128];
                let mut rd1 = [0.0_f32; 128];
                let mut rd2 = [0.0_f32; 128];
                let mut rr = [0.0_f32; 128];

                let mut max_err_l = 0.0_f32;
                let mut max_err_r = 0.0_f32;
                for _ in 0..8 {
                    run_block(
                        split.as_mut(),
                        &in_l,
                        &in_r,
                        &fm_l,
                        &fm_r,
                        &mut sl,
                        &mut sr_out,
                    );
                    run_block(
                        ref_l.as_mut(),
                        &in_l,
                        &in_r,
                        &fm_l,
                        &fm_r,
                        &mut rl,
                        &mut rd1,
                    );
                    run_block(
                        ref_r.as_mut(),
                        &in_l,
                        &in_r,
                        &fm_l,
                        &fm_r,
                        &mut rd2,
                        &mut rr,
                    );
                    for i in 0..128 {
                        assert!(sl[i].is_finite() && sr_out[i].is_finite());
                        max_err_l = max_err_l.max((sl[i] - rl[i]).abs());
                        max_err_r = max_err_r.max((sr_out[i] - rr[i]).abs());
                    }
                }
                assert!(
                    max_err_l < 1e-5 && max_err_r < 1e-5,
                    "PC-059b AnalogFilter topo={topo} os={os}x diverged from independent refs: err_l={max_err_l}, err_r={max_err_r}"
                );
            }
        }
    }

    fn run_block_with_tier(
        node: &mut dyn CustomNode,
        input: [&[f32]; 2],
        fm: [&[f32]; 2],
        output: [&mut [f32]; 2],
        tier: u8,
    ) {
        let [in_l, in_r] = input;
        let [fm_l, fm_r] = fm;
        let [out_l, out_r] = output;
        let frames = in_l.len();
        let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let mut in_ls = [in_l; MAX_CUSTOM_PORTS];
        let mut in_rs = [in_r; MAX_CUSTOM_PORTS];
        in_ls[1] = fm_l;
        in_rs[1] = fm_r;
        let mut extra = Vec::new();
        let mut ctx = CustomProcessCtx::new(
            frames, 48_000.0, frames, 2, in_sigs, in_ls, in_rs, 1, out_sigs, out_l, out_r,
            &mut extra,
        )
        .with_quality_tier(tier);
        node.process(&mut ctx);
    }

    #[test]
    fn pc064b_analog_filter_eco_zero_pdc_jump_bit_identical_studio_live_and_click_free_switch() {
        let sr = 48_000.0;
        let frames = 128usize;
        let factory = analog_filter_factory();
        let zero = [0.0_f32; 128];

        // 1. Latency invariance across 1x, 2x, 4x, 8x oversampling and all quality tiers.
        for (os, expected_lat) in [(1.0_f64, 0usize), (2.0, 29), (4.0, 36), (8.0, 38)] {
            let cfg = CustomNodeConfig::new().with("oversample", os);
            let mut node = factory.prepare(&cfg, sr, frames).unwrap();
            let (mut ol, mut or) = ([0.0_f32; 128], [0.0_f32; 128]);
            for tier in [0u8, 1, 2, 1, 0] {
                assert_eq!(
                    node.latency_samples(),
                    expected_lat,
                    "os={os}x before tier {tier}"
                );
                run_block_with_tier(
                    node.as_mut(),
                    [&zero, &zero],
                    [&zero, &zero],
                    [&mut ol, &mut or],
                    tier,
                );
                assert_eq!(
                    node.latency_samples(),
                    expected_lat,
                    "os={os}x after tier {tier}"
                );
            }
        }

        // 2. Across all 8 topologies at 1x and 2x OS:
        //    - Studio (0) and Live (1) are bit-identical
        //    - Eco (2) is finite, gain-matched, and Studio -> Eco -> Studio is click-free.
        let mut in_buf = [0.0_f32; 128];
        for (os, expected_lat) in [(1.0_f64, 0usize), (2.0, 29)] {
            let cfg = CustomNodeConfig::new().with("oversample", os);
            for topo in 0..8usize {
                let mut studio = factory.prepare(&cfg, sr, frames).unwrap();
                let mut live = factory.prepare(&cfg, sr, frames).unwrap();
                let mut eco = factory.prepare(&cfg, sr, frames).unwrap();
                for n in [&mut studio, &mut live, &mut eco] {
                    assert!(n.set_parameter(0, topo as f32));
                    assert!(n.set_parameter(1, 1100.0)); // cutoffHz
                    assert!(n.set_parameter(2, 0.55)); // resonance
                    assert!(n.set_parameter(3, 6.0)); // driveDb
                    assert!(n.set_parameter(4, 0.4)); // bassComp
                    assert!(n.set_parameter(5, 0.35)); // morph
                    assert!(n.set_parameter(7, 1.0)); // mix
                }
                let (mut sl, mut sr_b) = ([0.0_f32; 128], [0.0_f32; 128]);
                let (mut ll, mut lr) = ([0.0_f32; 128], [0.0_f32; 128]);
                let (mut el, mut er) = ([0.0_f32; 128], [0.0_f32; 128]);
                let mut sq_s = 0.0_f64;
                let mut sq_e = 0.0_f64;
                let mut count = 0usize;
                for blk in 0..24 {
                    for (i, slot) in in_buf.iter_mut().enumerate() {
                        let t = (blk * frames + i) as f32 / sr;
                        *slot = 0.25 * (std::f32::consts::TAU * 261.63 * t).sin()
                            + 0.12 * (std::f32::consts::TAU * 659.25 * t).sin();
                    }
                    run_block_with_tier(
                        studio.as_mut(),
                        [&in_buf, &in_buf],
                        [&zero, &zero],
                        [&mut sl, &mut sr_b],
                        0,
                    );
                    run_block_with_tier(
                        live.as_mut(),
                        [&in_buf, &in_buf],
                        [&zero, &zero],
                        [&mut ll, &mut lr],
                        1,
                    );
                    run_block_with_tier(
                        eco.as_mut(),
                        [&in_buf, &in_buf],
                        [&zero, &zero],
                        [&mut el, &mut er],
                        2,
                    );
                    assert_eq!(sl, ll, "topo={topo} os={os}x: Live diverged from Studio L");
                    assert_eq!(
                        sr_b, lr,
                        "topo={topo} os={os}x: Live diverged from Studio R"
                    );
                    assert_eq!(eco.latency_samples(), expected_lat);
                    if blk >= 8 {
                        for i in 0..frames {
                            assert!(el[i].is_finite() && er[i].is_finite());
                            sq_s += f64::from(sl[i]) * f64::from(sl[i]);
                            sq_e += f64::from(el[i]) * f64::from(el[i]);
                            count += 1;
                        }
                    }
                }
                let rms_s = (sq_s / count as f64).sqrt() as f32;
                let rms_e = (sq_e / count as f64).sqrt() as f32;
                assert!(
                    rms_s > 0.01 && (rms_e / rms_s - 1.0).abs() < 0.2,
                    "topo={topo} os={os}x: Eco RMS mismatch studio={rms_s:.4} eco={rms_e:.4}"
                );

                // Mid-audio Studio -> Eco -> Studio switch
                let mut prev_l = sl[frames - 1];
                let mut prev_r = sr_b[frames - 1];
                let mut baseline_step = 0.0_f32;
                let mut switch_step = 0.0_f32;
                for (blk, &tier) in [0u8, 0, 2, 2, 2, 0, 0].iter().enumerate() {
                    for (i, slot) in in_buf.iter_mut().enumerate() {
                        let t = ((24 + blk) * frames + i) as f32 / sr;
                        *slot = 0.25 * (std::f32::consts::TAU * 261.63 * t).sin()
                            + 0.12 * (std::f32::consts::TAU * 659.25 * t).sin();
                    }
                    run_block_with_tier(
                        studio.as_mut(),
                        [&in_buf, &in_buf],
                        [&zero, &zero],
                        [&mut sl, &mut sr_b],
                        tier,
                    );
                    assert_eq!(studio.latency_samples(), expected_lat);
                    for i in 0..frames {
                        assert!(sl[i].is_finite() && sr_b[i].is_finite());
                        let step = (sl[i] - prev_l).abs().max((sr_b[i] - prev_r).abs());
                        if blk == 1 {
                            baseline_step = baseline_step.max(step);
                        } else if (blk == 2 || blk == 5) && i < 8 {
                            switch_step = switch_step.max(step);
                        }
                        prev_l = sl[i];
                        prev_r = sr_b[i];
                    }
                }
                assert!(
                    switch_step <= (baseline_step * 2.5).max(0.25),
                    "topo={topo} os={os}x: click on Studio<->Eco switch (switch={switch_step:.4}, baseline={baseline_step:.4})"
                );
            }
        }

        // 3. Ladder24 self-oscillation at res=1.03 stays bounded & active in Eco.
        let mut self_osc = factory
            .prepare(&CustomNodeConfig::default(), sr, frames)
            .unwrap();
        assert!(self_osc.set_parameter(0, 0.0));
        assert!(self_osc.set_parameter(1, 880.0));
        assert!(self_osc.set_parameter(2, 1.03));
        let mut seed = [0.0_f32; 128];
        seed[0] = 1e-3;
        let (mut ol, mut or) = ([0.0_f32; 128], [0.0_f32; 128]);
        for blk in 0..96 {
            let inp = if blk == 0 { &seed } else { &zero };
            run_block_with_tier(
                self_osc.as_mut(),
                [inp, inp],
                [&zero, &zero],
                [&mut ol, &mut or],
                2,
            );
            assert!(
                ol.iter()
                    .chain(or.iter())
                    .all(|s| s.is_finite() && s.abs() < 2.5)
            );
        }
        let tail_rms = (ol.iter().map(|s| s * s).sum::<f32>() / frames as f32).sqrt();
        assert!(
            tail_rms > 0.15,
            "Ladder24 Eco self-oscillation died out: rms={tail_rms}"
        );
    }
}
