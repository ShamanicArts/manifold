//! `manifold-node-v1` dynamic module adapters for the Synth pack nodes.

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, GraphError, NodeCapabilities, NodeRegistry,
};

pub const LIVE_STATE_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    transfers_live_state: true,
    ..NodeCapabilities::NONE
};

pub const LIVE_STATE_STEREO_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    transfers_live_state: true,
    supports_stereo_params: true,
    ..NodeCapabilities::NONE
};

const STEREO_RECONVERGE_SAMPLES: usize = 64;

#[inline]
fn blend_stereo_reconverge(
    dst_r: &mut [f32],
    target_r: &[f32],
    reconverge_rem: &mut usize,
) -> bool {
    let n = dst_r.len().min(target_r.len()).min(*reconverge_rem);
    let total = STEREO_RECONVERGE_SAMPLES as f32;
    for i in 0..n {
        let done = STEREO_RECONVERGE_SAMPLES - *reconverge_rem + 1;
        let alpha = done as f32 / total;
        dst_r[i] += (target_r[i] - dst_r[i]) * alpha;
        *reconverge_rem -= 1;
    }
    *reconverge_rem == 0
}

fn sibling<T: 'static>(previous: &mut dyn CustomNode) -> Option<&mut T> {
    previous
        .as_any_mut()
        .and_then(|any| any.downcast_mut::<T>())
}

fn param(id: u32, name: &str, min: f32, max: f32, default: f32, discrete: bool) -> CustomParamSpec {
    let mut p = CustomParamSpec::float(id, name, name, min, max, default, "");
    p.discrete = discrete;
    p
}

fn param_labeled(
    id: u32,
    name: &str,
    label: &str,
    min: f32,
    max: f32,
    default: f32,
    discrete: bool,
) -> CustomParamSpec {
    let mut p = CustomParamSpec::float(id, name, label, min, max, default, "");
    p.discrete = discrete;
    p
}

struct WavetableOscNode {
    inner: crate::wavetable_osc::WavetableOsc,
    inner_r: crate::wavetable_osc::WavetableOsc,
    scratch_r: Vec<f32>,
    stereo_mask: u32,
    stereo_split_active: bool,
    reconverge_rem: usize,
    split_processed: bool,
}
impl CustomNode for WavetableOscNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let tier = ctx.quality_tier();
        let pm = ctx.input_audio(0);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        if !self.stereo_split_active {
            self.inner.set_min_os_factor(1);
            self.inner.set_quality_tier(tier);
            self.inner.process_planar(pm, output);
            return;
        }
        self.split_processed = true;
        let [out_l, out_r] = output;
        let n = out_l.len().min(out_r.len());
        if n == 0 {
            return;
        }
        self.inner.set_min_os_factor(1);
        self.inner_r.set_min_os_factor(1);
        let has_pm = pm.is_some();
        let shared_os = self
            .inner
            .resolve_os_factor(has_pm)
            .max(self.inner_r.resolve_os_factor(has_pm));
        self.inner.set_min_os_factor(shared_os);
        self.inner_r.set_min_os_factor(shared_os);
        self.inner.set_quality_tier(tier);
        self.inner_r.set_quality_tier(tier);
        if self.reconverge_rem == 0 {
            self.inner.process_channel(0, pm, &mut out_l[..n]);
            self.inner_r.process_channel(1, pm, &mut out_r[..n]);
            return;
        }
        let xfade_n = n.min(self.reconverge_rem).min(self.scratch_r.len());
        let pm_head = pm.map(|[a, b]| [&a[..xfade_n.min(a.len())], &b[..xfade_n.min(b.len())]]);
        self.inner.process_planar(
            pm_head,
            [&mut out_l[..xfade_n], &mut self.scratch_r[..xfade_n]],
        );
        self.inner_r
            .process_channel(1, pm_head, &mut out_r[..xfade_n]);
        if blend_stereo_reconverge(
            &mut out_r[..xfade_n],
            &self.scratch_r[..xfade_n],
            &mut self.reconverge_rem,
        ) {
            self.stereo_split_active = false;
            self.split_processed = false;
            self.inner.set_min_os_factor(1);
            self.inner_r.set_min_os_factor(1);
            if xfade_n < n {
                let pm_tail = pm.map(|[a, b]| {
                    let sa = xfade_n.min(a.len());
                    let sb = xfade_n.min(b.len());
                    [&a[sa..n.min(a.len())], &b[sb..n.min(b.len())]]
                });
                self.inner
                    .process_planar(pm_tail, [&mut out_l[xfade_n..n], &mut out_r[xfade_n..n]]);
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
        if port == 0 {
            self.inner.uses_pm_input() || (self.stereo_split_active && self.inner_r.uses_pm_input())
        } else {
            true
        }
    }
    fn param_affects_demand(&self, id: u32) -> bool {
        matches!(id, 3 | 4 | 9)
    }
    fn latency_samples(&self) -> usize {
        if self.stereo_split_active {
            self.inner
                .latency_samples()
                .max(self.inner_r.latency_samples())
        } else {
            self.inner.latency_samples()
        }
    }
    fn reset(&mut self) {
        self.inner.reset();
        self.inner_r.reset();
        self.reconverge_rem = 0;
        self.split_processed = false;
        self.stereo_split_active = self.stereo_mask != 0;
    }
    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if slot == 0 && kind == manifold_node::resource::WAVETABLE {
            let ok = self.inner.set_custom_wavetable(meta, data);
            if ok {
                let _ = self.inner_r.set_custom_wavetable(meta, data);
            }
            ok
        } else {
            false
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
        (kind == manifold_node::resource::WAVETABLE)
            .then(|| {
                self.inner
                    .export_wavetable(slot, offset, meta_out, data_out)
            })
            .flatten()
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = sibling::<Self>(previous) else {
            return false;
        };
        let ok = self.inner.transfer_state_from(&prev.inner);
        if ok {
            let _ = self.inner_r.transfer_state_from(&prev.inner_r);
            self.stereo_mask = prev.stereo_mask;
            self.stereo_split_active = prev.stereo_split_active;
            self.reconverge_rem = prev.reconverge_rem;
            self.split_processed = prev.split_processed;
        }
        ok
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct WavetableOscFactory(CustomNodeSpec);
impl CustomNodeFactory for WavetableOscFactory {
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
        let cap = max_frames.max(STEREO_RECONVERGE_SAMPLES);
        Ok(Box::new(WavetableOscNode {
            inner: crate::wavetable_osc::WavetableOsc::new(sr, crate::wavetable_osc::DEFAULTS),
            inner_r: crate::wavetable_osc::WavetableOsc::new(sr, crate::wavetable_osc::DEFAULTS),
            scratch_r: vec![0.0; cap],
            stereo_mask: 0,
            stereo_split_active: false,
            reconverge_rem: 0,
            split_processed: false,
        }))
    }
}

pub fn wavetable_osc_factory() -> WavetableOscFactory {
    WavetableOscFactory(CustomNodeSpec {
        type_id: "manifold/wavetable-osc".into(),
        display_name: "Wavetable Osc".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("pm")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "table", 0.0_f32, 8.0_f32, 0.0_f32, true),
            param(1, "freqHz", 15.0_f32, 20000.0_f32, 220.0_f32, false),
            param(2, "tablePos", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(3, "warpMode", 0.0_f32, 10.0_f32, 0.0_f32, true),
            param(4, "warp", -1.0_f32, 1.0_f32, 0.0_f32, false),
            param(5, "unison", 1.0_f32, 16.0_f32, 1.0_f32, true),
            param(6, "detuneCents", 0.0_f32, 100.0_f32, 15.0_f32, false),
            param(7, "spread", 0.0_f32, 1.0_f32, 0.75_f32, false),
            param(8, "phaseRand", 0.0_f32, 1.0_f32, 0.25_f32, false),
            param(9, "pmIndex", 0.0_f32, 8.0_f32, 0.0_f32, false),
            param(10, "level", 0.0_f32, 2.0_f32, 0.8_f32, false),
            param(11, "unisonBlend", 0.0_f32, 1.0_f32, 0.75_f32, false),
            param(12, "unisonStack", 0.0_f32, 6.0_f32, 0.0_f32, true),
            param(13, "phaseOffset", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param_labeled(
                14,
                "spectralMode",
                "Spectral Mode",
                0.0_f32,
                11.0_f32,
                0.0_f32,
                true,
            ),
            param_labeled(
                15,
                "spectralAmount",
                "Spectral Amount",
                -1.0_f32,
                1.0_f32,
                0.0_f32,
                false,
            ),
        ],
    })
}

struct FmOperatorNode(crate::fm_operator::FmOperator);
impl CustomNode for FmOperatorNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let pm = ctx.input_audio(0);
        let sync = ctx.input_audio(1);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar(pm, sync, output);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn input_port_demanded(&self, port: usize) -> bool {
        if port == 0 {
            self.0.uses_pm_input()
        } else {
            true
        }
    }
    fn param_affects_demand(&self, id: u32) -> bool {
        id == 7
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous).is_some_and(|prev| self.0.transfer_state_from(&prev.0))
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct FmOperatorFactory(CustomNodeSpec);
impl CustomNodeFactory for FmOperatorFactory {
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
        let _ = (config, max_frames);
        Ok(Box::new(FmOperatorNode(
            crate::fm_operator::FmOperator::new(sr, crate::fm_operator::DEFAULTS),
        )))
    }
}

pub fn fm_operator_factory() -> FmOperatorFactory {
    FmOperatorFactory(CustomNodeSpec {
        type_id: "manifold/fm-operator".into(),
        display_name: "FM Operator".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("pm"), CustomPortSpec::audio("sync")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "waveform", 0.0_f32, 7.0_f32, 0.0_f32, true),
            param(1, "freqHz", 15.0_f32, 20000.0_f32, 220.0_f32, false),
            param(2, "ratio", 0.25_f32, 16.0_f32, 1.0_f32, false),
            param(3, "detuneHz", -50.0_f32, 50.0_f32, 0.0_f32, false),
            param(4, "fixedMode", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(5, "fixedHz", 1.0_f32, 16000.0_f32, 440.0_f32, false),
            param(6, "level", 0.0_f32, 2.0_f32, 0.8_f32, false),
            param(7, "pmIndex", 0.0_f32, 12.0_f32, 1.0_f32, false),
            param(8, "feedback", 0.0_f32, 1.0_f32, 0.0_f32, false),
        ],
    })
}

struct PluckedStringNode(crate::plucked_string::PluckedString);
impl CustomNode for PluckedStringNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let exciter = ctx.input_audio(0);
        let gate = ctx.input_control(1);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar(exciter, gate, output);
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
        Some(self.0.tail_samples())
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous).is_some_and(|prev| self.0.transfer_state_from(&prev.0))
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct PluckedStringFactory(CustomNodeSpec);
impl CustomNodeFactory for PluckedStringFactory {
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
        Some(&crate::presentation::PLUCKED_STRING_PRESENTATION)
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = (config, max_frames);
        Ok(Box::new(PluckedStringNode(
            crate::plucked_string::PluckedString::new(sr, crate::plucked_string::DEFAULTS),
        )))
    }
}

pub fn plucked_string_factory() -> PluckedStringFactory {
    PluckedStringFactory(CustomNodeSpec {
        type_id: "manifold/plucked-string".into(),
        display_name: "Plucked String".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("exciter"),
            CustomPortSpec::control("gate"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "freqHz", 20.0_f32, 8000.0_f32, 220.0_f32, false),
            param(1, "decay", 0.05_f32, 20.0_f32, 2.5_f32, false),
            param(2, "brightness", 0.0_f32, 1.0_f32, 0.72_f32, false),
            param(3, "pickPosition", 0.05_f32, 0.95_f32, 0.22_f32, false),
            param(4, "stiffness", 0.0_f32, 0.95_f32, 0.12_f32, false),
            param(5, "bowPressure", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(6, "stereoWidth", 0.0_f32, 1.0_f32, 0.35_f32, false),
            param(7, "level", 0.0_f32, 2.0_f32, 0.85_f32, false),
            param(8, "trigger", 0.0_f32, 1.0_f32, 0.0_f32, true),
        ],
    })
}

struct MsegNode(crate::mseg::Mseg);
impl CustomNode for MsegNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let tr = ctx.transport();
        if tr.valid {
            self.0.apply_host_transport(tr);
        }
        let gate = ctx.input_control(0);
        let phase_cv = ctx.input_control(1);
        let Some(output) = ctx.output_control(0) else {
            return;
        };
        self.0.process_block_with_phase(gate, phase_cv, output);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn meter(&self, band: usize) -> Option<f32> {
        self.0.meter_band(band)
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        slot == 0
            && kind == manifold_node::resource::MSEG_POINTS
            && self.0.set_custom_points(meta, data)
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous).is_some_and(|prev| self.0.transfer_state_from(&prev.0))
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct MsegFactory(CustomNodeSpec);
impl CustomNodeFactory for MsegFactory {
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
        let _ = (config, max_frames);
        Ok(Box::new(MsegNode(crate::mseg::Mseg::new(
            sr,
            crate::mseg::DEFAULTS,
        ))))
    }
}

pub fn mseg_factory() -> MsegFactory {
    MsegFactory(CustomNodeSpec {
        type_id: "manifold/mseg".into(),
        display_name: "MSEG Envelope".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::control("gate"),
            CustomPortSpec::control("phase"),
        ],
        outputs: vec![CustomPortSpec::control("out")],
        parameters: vec![
            param(0, "mode", 0.0_f32, 3.0_f32, 0.0_f32, true),
            param(1, "rateHz", 0.05_f32, 20.0_f32, 1.0_f32, false),
            param(2, "sync", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(3, "division", 0.0_f32, 8.0_f32, 4.0_f32, true),
            param(4, "tempo", 20.0_f32, 300.0_f32, 120.0_f32, false),
            param(5, "preset", 0.0_f32, 4.0_f32, 0.0_f32, true),
            param(6, "bipolar", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(7, "smoothMs", 0.0_f32, 50.0_f32, 1.5_f32, false),
        ],
    })
}

struct BowedStringNode(crate::bowed_string::BowedString);
impl CustomNode for BowedStringNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let exciter = ctx.connected_input_audio(1);
        let gate = ctx.connected_input_control(2);
        let pitch_hz = ctx.connected_input_control(3);
        let pressure = ctx.connected_input_control(4);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0
            .process_planar_ext(exciter, gate, pitch_hz, pressure, output);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn send_event(&mut self, event: manifold_node::events::EventKind) {
        self.0.send_event(event);
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn tail_samples(&self) -> Option<u32> {
        let tail = self.0.tail_samples();
        (tail != u32::MAX).then_some(tail)
    }
}

pub const BOWED_STRING_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    supports_panic: true,
    ..NodeCapabilities::NONE
};

pub struct BowedStringFactory(CustomNodeSpec);
impl CustomNodeFactory for BowedStringFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        BOWED_STRING_CAPABILITIES
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(BowedStringNode(
            crate::bowed_string::BowedString::new(sr),
        )))
    }
}

pub fn bowed_string_factory() -> BowedStringFactory {
    BowedStringFactory(CustomNodeSpec {
        type_id: "manifold/bowed-string".into(),
        display_name: "Bowed String".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::midi("midi"),
            CustomPortSpec::audio("exciter"),
            CustomPortSpec::control("gate"),
            CustomPortSpec::control("pitchHz"),
            CustomPortSpec::control("pressure"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "freqHz", 32.0, 4_200.0, 220.0, false),
            param(1, "bowForce", 0.5, 8.0, 3.2, false),
            param(2, "bowVelocity", 0.0, 1.0, 0.55, false),
            param(3, "bowPosition", 0.05, 0.45, 0.14, false),
            param(4, "brightness", 0.0, 1.0, 0.65, false),
            param(5, "bodyResonance", 0.0, 1.0, 0.55, false),
            param(6, "vibratoRate", 0.5, 10.0, 5.4, false),
            param(7, "vibratoDepth", 0.0, 1.0, 0.18, false),
            param(8, "level", 0.0, 1.5, 0.5, false),
        ],
    })
}

struct HammerBankNode(crate::hammer_bank::HammerBank);
impl CustomNode for HammerBankNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let exciter = ctx.connected_input_audio(1);
        let trigger = ctx.connected_input_control(2);
        let pitch_note = ctx.connected_input_control(3);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0
            .process_planar_ext(exciter, trigger, pitch_note, output);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn send_event(&mut self, event: manifold_node::events::EventKind) {
        self.0.send_event(event);
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn tail_samples(&self) -> Option<u32> {
        None
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous).is_some_and(|prev| self.0.transfer_state_from(&prev.0))
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub const HAMMER_BANK_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    supports_panic: true,
    supports_note_occurrence_id: true,
    ..LIVE_STATE_CAPABILITIES
};

pub struct HammerBankFactory(CustomNodeSpec);
impl CustomNodeFactory for HammerBankFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        HAMMER_BANK_CAPABILITIES
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(HammerBankNode(
            crate::hammer_bank::HammerBank::new(sr),
        )))
    }
}

pub fn hammer_bank_factory() -> HammerBankFactory {
    HammerBankFactory(CustomNodeSpec {
        type_id: "manifold/hammer-bank".into(),
        display_name: "Hammer Bank".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::midi("midi"),
            CustomPortSpec::audio("exciter"),
            CustomPortSpec::control("trigger"),
            CustomPortSpec::control("pitchNote"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: crate::hammer_bank::PARAMETERS
            .iter()
            .enumerate()
            .map(|(id, &(name, min, max, default))| {
                param(id as u32, name, min, max, default, false)
            })
            .collect(),
    })
}

struct VentedReedNode(crate::vented_reed::VentedReed);

impl CustomNode for VentedReedNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let inputs = std::array::from_fn(|i| ctx.input_control(i));
        if let Some(output) = ctx.output_audio(0) {
            self.0.process(inputs, output);
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.parameter_target(id)
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn tail_samples(&self) -> Option<u32> {
        self.0.tail_samples()
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous).is_some_and(|p| self.0.transfer_state_from(&p.0))
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct VentedReedFactory(CustomNodeSpec);

impl CustomNodeFactory for VentedReedFactory {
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
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        if !(8_000.0..=192_000.0).contains(&sr) {
            return Err(GraphError::InvalidPreparation);
        }
        Ok(Box::new(VentedReedNode(
            crate::vented_reed::VentedReed::new(sr),
        )))
    }
}

pub fn vented_reed_factory() -> VentedReedFactory {
    VentedReedFactory(CustomNodeSpec {
        type_id: "manifold/vented-reed".into(),
        display_name: "Vented Reed".into(),
        version: "0.1.0".into(),
        inputs: ["pitchHz", "gate", "blow", "register"]
            .into_iter()
            .map(CustomPortSpec::control)
            .collect(),
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: crate::vented_reed::PARAMETERS
            .iter()
            .enumerate()
            .map(|(id, &(name, min, max, default))| {
                param(id as u32, name, min, max, default, name == "hold")
            })
            .collect(),
    })
}

struct MembraneDrumNode(crate::membrane_drum::MembraneDrum);
impl CustomNode for MembraneDrumNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let exciter = ctx.connected_input_audio(1);
        let trigger = ctx.connected_input_control(2);
        let pitch_hz = ctx.connected_input_control(3);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0
            .process_planar_ext(exciter, trigger, pitch_hz, output);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn send_event(&mut self, event: manifold_node::events::EventKind) {
        self.0.send_event(event);
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(self.0.tail_samples())
    }
}

pub struct MembraneDrumFactory(CustomNodeSpec);
impl CustomNodeFactory for MembraneDrumFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(MembraneDrumNode(
            crate::membrane_drum::MembraneDrum::new(sr),
        )))
    }
}

pub fn membrane_drum_factory() -> MembraneDrumFactory {
    MembraneDrumFactory(CustomNodeSpec {
        type_id: "manifold/membrane-drum".into(),
        display_name: "Membrane Drum".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::midi("midi"),
            CustomPortSpec::audio("exciter"),
            CustomPortSpec::control("trigger"),
            CustomPortSpec::control("pitchHz"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "pitchHz", 30.0, 800.0, 110.0, false),
            param(1, "decayS", 0.04, 4.0, 0.45, false),
            param(2, "pitchDrop", 0.0, 24.0, 8.0, false),
            param(3, "pitchDecayMs", 5.0, 300.0, 45.0, false),
            param(4, "strikePos", 0.0, 1.0, 0.3, false),
            param(5, "hardness", 0.0, 1.0, 0.65, false),
            param(6, "inharmonic", 0.0, 2.0, 1.0, false),
            param(7, "snareBuzz", 0.0, 1.0, 0.0, false),
            param(8, "level", 0.0, 1.5, 0.7, false),
            param(9, "trigger", 0.0, 1.0, 0.0, true),
            param(10, "pitchTrack", 0.0, 1.0, 1.0, true),
            param(11, "stereoSpread", 0.0, 1.0, 0.24, false),
        ],
    })
}

struct ChaosOscNode {
    osc: crate::chaos_osc::ChaosOsc,
    cv_buf: Vec<f32>,
}
impl CustomNode for ChaosOscNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let sync = ctx.connected_input_control(0);
        let excite = ctx.connected_input_control(1);
        let has_cv = ctx.output_count() > 1;
        let cv_slice = if has_cv {
            self.cv_buf.get_mut(..frames)
        } else {
            None
        };
        {
            let Some(output) = ctx.output_audio(0) else {
                return;
            };
            self.osc.process_planar_ext(sync, excite, output, cv_slice);
        }
        if has_cv && let (Some(dst), Some(src)) = (ctx.output_control(1), self.cv_buf.get(..frames))
        {
            let n = dst.len().min(src.len());
            dst[..n].copy_from_slice(&src[..n]);
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.osc.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.osc.target_parameter(id)
    }
    fn reset(&mut self) {
        self.osc.reset();
    }
    fn tail_samples(&self) -> Option<u32> {
        None
    }
}

pub struct ChaosOscFactory(CustomNodeSpec);
impl CustomNodeFactory for ChaosOscFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(ChaosOscNode {
            osc: crate::chaos_osc::ChaosOsc::new(sr),
            cv_buf: vec![0.0; max_frames],
        }))
    }
}

pub fn chaos_osc_factory() -> ChaosOscFactory {
    ChaosOscFactory(CustomNodeSpec {
        type_id: "manifold/chaos-osc".into(),
        display_name: "Chaos Oscillator".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::control("sync"),
            CustomPortSpec::control("excite"),
        ],
        outputs: vec![CustomPortSpec::audio("out"), CustomPortSpec::control("cv")],
        parameters: vec![
            param(0, "mode", 0.0, 3.0, 0.0, true),
            param(1, "rateHz", 0.05, 4_000.0, 110.0, false),
            param(2, "chaos", 0.0, 1.0, 0.65, false),
            param(3, "stereoSpread", 0.0, 1.0, 0.85, false),
            param(4, "level", 0.0, 1.5, 0.45, false),
        ],
    })
}

struct CvQuantizerNode {
    quant: crate::cv_quantizer::CvQuantizer,
    out_buf: Vec<f32>,
    changed_buf: Vec<f32>,
}
impl CustomNode for CvQuantizerNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let input = ctx.input_control(0);
        let trigger = ctx.connected_input_control(1);
        let need_changed = ctx.output_count() > 1;
        let n = frames.min(self.out_buf.len());
        let ch = if need_changed {
            self.changed_buf.get_mut(..n)
        } else {
            None
        };
        self.quant
            .process_block_ext(input, trigger, &mut self.out_buf[..n], ch);
        if let Some(output) = ctx.output_control(0) {
            let k = n.min(output.len());
            output[..k].copy_from_slice(&self.out_buf[..k]);
        }
        if let Some(changed) = ctx.output_control(1) {
            let k = n.min(changed.len());
            changed[..k].copy_from_slice(&self.changed_buf[..k]);
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.quant.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.quant.target_parameter(id)
    }
    fn reset(&mut self) {
        self.quant.reset();
    }
}

pub struct CvQuantizerFactory(CustomNodeSpec);
impl CustomNodeFactory for CvQuantizerFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(CvQuantizerNode {
            quant: crate::cv_quantizer::CvQuantizer::new(crate::cv_quantizer::DEFAULTS),
            out_buf: vec![0.0; max_frames],
            changed_buf: vec![0.0; max_frames],
        }))
    }
}

pub fn cv_quantizer_factory() -> CvQuantizerFactory {
    CvQuantizerFactory(CustomNodeSpec {
        type_id: "manifold/cv-quantizer".into(),
        display_name: "CV Scale Quantizer".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::control("in"),
            CustomPortSpec::control("trigger"),
        ],
        outputs: vec![
            CustomPortSpec::control("out"),
            CustomPortSpec::control("changed"),
        ],
        parameters: vec![
            param(0, "scale", 0.0_f32, 8.0_f32, 2.0_f32, true),
            param(1, "root", 0.0_f32, 11.0_f32, 0.0_f32, true),
            param(2, "mode", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param_labeled(
                3,
                "scaleMask",
                "Scale Mask",
                0.0_f32,
                4095.0_f32,
                0.0_f32,
                true,
            ),
            param_labeled(4, "enabled", "Enabled", 0.0_f32, 1.0_f32, 1.0_f32, true),
        ],
    })
}

struct ModMatrixNode(crate::mod_matrix::ModMatrix);
impl CustomNode for ModMatrixNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let srcs = [
            ctx.input_control(0),
            ctx.input_control(1),
            ctx.input_control(2),
            ctx.input_control(3),
            ctx.input_control(4),
            ctx.input_control(5),
            ctx.input_control(6),
            ctx.input_control(7),
        ];
        self.0.process_block(srcs, frames);
        for dst in 0..crate::mod_matrix::MAX_TARGETS {
            if let Some(out) = ctx.output_control(dst) {
                let n = frames.min(out.len());
                out[..n].copy_from_slice(self.0.out_slice(dst, n));
            }
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        self.0.apply_command(opcode, args)
    }
    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        slot == 0
            && kind == manifold_node::resource::OPAQUE_STATE
            && receive_mod_matrix_opaque_state(&mut self.0, meta, data)
    }
    fn export_resource(
        &self,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        (slot == 0 && kind == manifold_node::resource::OPAQUE_STATE)
            .then(|| export_mod_matrix_opaque_state(&self.0, offset, meta_out, data_out))
            .flatten()
    }
    fn meter(&self, band: usize) -> Option<f32> {
        self.0.meter_band(band)
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous).is_some_and(|prev| self.0.transfer_state_from(&prev.0))
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct ModMatrixFactory(CustomNodeSpec);
impl CustomNodeFactory for ModMatrixFactory {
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
        let mut matrix = crate::mod_matrix::ModMatrix::new(sr, max_frames.max(4096));
        if !config.values.is_empty() {
            apply_mod_matrix_config(&mut matrix, &config.values);
        }
        Ok(Box::new(ModMatrixNode(matrix)))
    }
}

pub fn mod_matrix_factory() -> ModMatrixFactory {
    let inputs = (1..=crate::mod_matrix::MAX_SOURCES)
        .map(|i| CustomPortSpec::control(format!("src-{i}")))
        .collect();
    let outputs = (1..=crate::mod_matrix::MAX_TARGETS)
        .map(|i| CustomPortSpec::control(format!("out-{i}")))
        .collect();
    let mut parameters = Vec::with_capacity(1 + crate::mod_matrix::MAX_TARGETS);
    parameters.push(param(0, "smoothMs", 0.0_f32, 50.0_f32, 3.0_f32, false));
    for i in 1..=crate::mod_matrix::MAX_TARGETS {
        parameters.push(param(
            i as u32,
            &format!("base{i}"),
            -1_000_000.0_f32,
            1_000_000.0_f32,
            0.0_f32,
            false,
        ));
    }
    ModMatrixFactory(CustomNodeSpec {
        type_id: "manifold/mod-matrix".into(),
        display_name: "Mod Matrix".into(),
        version: "0.1.0".into(),
        inputs,
        outputs,
        parameters,
    })
}

fn apply_mod_matrix_config(matrix: &mut crate::mod_matrix::ModMatrix, values: &[(String, f64)]) {
    use crate::mod_matrix::{MAX_SOURCES, MAX_TARGETS, ROUTE_EPS};
    for (key, raw) in values {
        if !raw.is_finite() {
            continue;
        }
        let val = *raw as f32;
        if key == "smoothMs" {
            let _ = matrix.set_parameter(0, val);
            continue;
        }
        if let Some(rest) = key.strip_prefix('t') {
            if let Some((idx_s, field)) = rest.split_once('_')
                && let Ok(dst) = idx_s.parse::<usize>()
                && dst < MAX_TARGETS
            {
                match field {
                    "base" => matrix.targets[dst].base = val.clamp(-1e6, 1e6),
                    "span" => matrix.targets[dst].span = val.clamp(-1e6, 1e6),
                    "min" => {
                        matrix.targets[dst].min = val;
                        if matrix.targets[dst].max < matrix.targets[dst].min {
                            matrix.targets[dst].max = matrix.targets[dst].min;
                        }
                    }
                    "max" => {
                        matrix.targets[dst].max = val;
                        if matrix.targets[dst].min > matrix.targets[dst].max {
                            matrix.targets[dst].min = matrix.targets[dst].max;
                        }
                    }
                    _ => {}
                }
            }
            continue;
        }
        if let Some(rest) = key.strip_prefix('r')
            && let Some((src_s, dst_s)) = rest.split_once('_')
            && let (Ok(src), Ok(dst)) = (src_s.parse::<usize>(), dst_s.parse::<usize>())
            && src < MAX_SOURCES
            && dst < MAX_TARGETS
        {
            let d = val.clamp(-4.0, 4.0);
            matrix.routes[src][dst] = if d.abs() <= ROUTE_EPS { 0.0 } else { d };
            continue;
        }
        if let Some(rest) = key.strip_prefix('x')
            && let Some((a_s, b_s)) = rest.split_once('_')
            && let (Ok(a), Ok(b)) = (a_s.parse::<usize>(), b_s.parse::<usize>())
            && a < MAX_SOURCES
            && b < MAX_SOURCES
            && a != b
        {
            let d = val.clamp(-4.0, 4.0);
            matrix.xmods[a][b] = if d.abs() <= ROUTE_EPS { 0.0 } else { d };
        }
    }
    matrix.rebuild_active_routes();
    matrix.rebuild_active_xmods();
}

/// Serialize full target ranges, routes, and xmods into a versioned,
/// finite-float `OPAQUE_STATE` resource (`meta = [1, targets, routes, xmods]`).
/// Zero heap allocation.
fn export_mod_matrix_opaque_state(
    matrix: &crate::mod_matrix::ModMatrix,
    offset: u32,
    meta_out: &mut [f32],
    data_out: &mut [f32],
) -> Option<(usize, usize)> {
    use crate::mod_matrix::MAX_TARGETS;
    let rc = matrix.active_route_count;
    let xc = matrix.active_xmod_count;
    let total = MAX_TARGETS * 4 + rc * 3 + xc * 3;
    if meta_out.is_empty() && data_out.is_empty() {
        return Some((4, total));
    }
    let meta = [1.0, MAX_TARGETS as f32, rc as f32, xc as f32];
    let meta_written = meta.len().min(meta_out.len());
    meta_out[..meta_written].copy_from_slice(&meta[..meta_written]);

    let start = offset as usize;
    if start >= total || data_out.is_empty() {
        return Some((meta_written, 0));
    }
    let count = (total - start).min(data_out.len());
    let targets_end = MAX_TARGETS * 4;
    let routes_end = targets_end + rc * 3;
    for (i, dst_slot) in data_out[..count].iter_mut().enumerate() {
        let pos = start + i;
        *dst_slot = if pos < targets_end {
            let t = &matrix.targets[pos / 4];
            match pos % 4 {
                0 => t.base,
                1 => t.span,
                2 => t.min,
                _ => t.max,
            }
        } else if pos < routes_end {
            let rel = pos - targets_end;
            let (s, d, depth) = matrix.active_routes[rel / 3];
            match rel % 3 {
                0 => f32::from(s),
                1 => f32::from(d),
                _ => depth,
            }
        } else {
            let rel = pos - routes_end;
            let (a, b, depth) = matrix.active_xmods[rel / 3];
            match rel % 3 {
                0 => f32::from(a),
                1 => f32::from(b),
                _ => depth,
            }
        };
    }
    Some((meta_written, count))
}

/// Restore full target ranges, routes, and xmods from an `OPAQUE_STATE`
/// v1 payload atomically (invalid payloads fail closed without mutating state).
fn receive_mod_matrix_opaque_state(
    matrix: &mut crate::mod_matrix::ModMatrix,
    meta: &[f32],
    data: &[f32],
) -> bool {
    use crate::mod_matrix::{
        MAX_ROUTES, MAX_SOURCES, MAX_TARGETS, MAX_XMODS, ROUTE_EPS, TargetConfig,
    };
    if meta.len() < 4 || !meta.iter().take(4).all(|v| v.is_finite()) {
        return false;
    }
    if meta[0].round() != 1.0 {
        return false;
    }
    let target_count = meta[1].round() as isize;
    let route_count = meta[2].round() as isize;
    let xmod_count = meta[3].round() as isize;
    if !(0..=MAX_TARGETS as isize).contains(&target_count)
        || !(0..=MAX_ROUTES as isize).contains(&route_count)
        || !(0..=MAX_XMODS as isize).contains(&xmod_count)
    {
        return false;
    }
    let tc = target_count as usize;
    let rc = route_count as usize;
    let xc = xmod_count as usize;
    let expected = tc * 4 + rc * 3 + xc * 3;
    if data.len() < expected || !data[..expected].iter().all(|v| v.is_finite()) {
        return false;
    }

    let keep_bases = meta.get(4).is_some_and(|v| v.is_finite() && *v >= 0.5);
    let mut next_targets = matrix.targets;
    for (i, slot) in next_targets.iter_mut().enumerate().take(tc) {
        let base = if keep_bases {
            slot.base
        } else {
            data[i * 4].clamp(-1e6, 1e6)
        };
        let span = data[i * 4 + 1].clamp(-1e6, 1e6);
        let a = data[i * 4 + 2];
        let b = data[i * 4 + 3];
        *slot = TargetConfig {
            base,
            span,
            min: a.min(b),
            max: a.max(b),
        };
    }

    let mut next_routes = [[0.0f32; MAX_TARGETS]; MAX_SOURCES];
    let routes_base = tc * 4;
    for i in 0..rc {
        let src = data[routes_base + i * 3].round() as isize;
        let dst = data[routes_base + i * 3 + 1].round() as isize;
        if !(0..MAX_SOURCES as isize).contains(&src) || !(0..MAX_TARGETS as isize).contains(&dst) {
            return false;
        }
        let d = data[routes_base + i * 3 + 2].clamp(-4.0, 4.0);
        next_routes[src as usize][dst as usize] = if d.abs() <= ROUTE_EPS { 0.0 } else { d };
    }

    let mut next_xmods = [[0.0f32; MAX_SOURCES]; MAX_SOURCES];
    let xmods_base = routes_base + rc * 3;
    for i in 0..xc {
        let a = data[xmods_base + i * 3].round() as isize;
        let b = data[xmods_base + i * 3 + 1].round() as isize;
        if !(0..MAX_SOURCES as isize).contains(&a)
            || !(0..MAX_SOURCES as isize).contains(&b)
            || a == b
        {
            return false;
        }
        let d = data[xmods_base + i * 3 + 2].clamp(-4.0, 4.0);
        next_xmods[a as usize][b as usize] = if d.abs() <= ROUTE_EPS { 0.0 } else { d };
    }

    matrix.targets = next_targets;
    matrix.routes = next_routes;
    matrix.xmods = next_xmods;
    matrix.rebuild_active_routes();
    matrix.rebuild_active_xmods();
    true
}

struct QuadratureOscNode {
    inner: crate::quadrature_osc::QuadratureOsc,
    inner_r: crate::quadrature_osc::QuadratureOsc,
    sin_l: Vec<f32>,
    sin_r: Vec<f32>,
    cos_l: Vec<f32>,
    cos_r: Vec<f32>,
    stereo_mask: u32,
    stereo_split_active: bool,
    reconverge_rem: usize,
    split_processed: bool,
}

impl CustomNode for QuadratureOscNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames().min(self.sin_l.len());
        if frames == 0 {
            return;
        }
        if !self.stereo_split_active {
            self.inner.process_planar(
                [&mut self.sin_l[..frames], &mut self.sin_r[..frames]],
                [&mut self.cos_l[..frames], &mut self.cos_r[..frames]],
            );
        } else {
            self.split_processed = true;
            let mut scratch_sl = [0.0_f32; 64];
            let mut scratch_cl = [0.0_f32; 64];
            let mut scratch_sr = [0.0_f32; 64];
            let mut scratch_cr = [0.0_f32; 64];
            let mut pos = 0;
            while pos < frames {
                let chunk = (frames - pos).min(64);
                if !self.stereo_split_active {
                    self.inner.process_planar(
                        [
                            &mut self.sin_l[pos..pos + chunk],
                            &mut self.sin_r[pos..pos + chunk],
                        ],
                        [
                            &mut self.cos_l[pos..pos + chunk],
                            &mut self.cos_r[pos..pos + chunk],
                        ],
                    );
                } else {
                    self.inner.process_planar(
                        [&mut self.sin_l[pos..pos + chunk], &mut scratch_sr[..chunk]],
                        [&mut self.cos_l[pos..pos + chunk], &mut scratch_cr[..chunk]],
                    );
                    self.inner_r.process_planar(
                        [&mut scratch_sl[..chunk], &mut self.sin_r[pos..pos + chunk]],
                        [&mut scratch_cl[..chunk], &mut self.cos_r[pos..pos + chunk]],
                    );
                    if self.reconverge_rem > 0 {
                        let xfade = chunk.min(self.reconverge_rem);
                        let mut rem_c = self.reconverge_rem;
                        let done = blend_stereo_reconverge(
                            &mut self.sin_r[pos..pos + xfade],
                            &scratch_sr[..xfade],
                            &mut self.reconverge_rem,
                        );
                        let _ = blend_stereo_reconverge(
                            &mut self.cos_r[pos..pos + xfade],
                            &scratch_cr[..xfade],
                            &mut rem_c,
                        );
                        if done {
                            if xfade < chunk {
                                self.sin_r[pos + xfade..pos + chunk]
                                    .copy_from_slice(&scratch_sr[xfade..chunk]);
                                self.cos_r[pos + xfade..pos + chunk]
                                    .copy_from_slice(&scratch_cr[xfade..chunk]);
                            }
                            self.stereo_split_active = false;
                            self.split_processed = false;
                        }
                    }
                }
                pos += chunk;
            }
        }
        if let Some(out_s) = ctx.output_audio(0) {
            let m = frames.min(out_s[0].len()).min(out_s[1].len());
            out_s[0][..m].copy_from_slice(&self.sin_l[..m]);
            out_s[1][..m].copy_from_slice(&self.sin_r[..m]);
        }
        if let Some(out_c) = ctx.output_audio(1) {
            let m = frames.min(out_c[0].len()).min(out_c[1].len());
            out_c[0][..m].copy_from_slice(&self.cos_l[..m]);
            out_c[1][..m].copy_from_slice(&self.cos_r[..m]);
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
        self.inner.parameter_target(id)
    }

    fn reset(&mut self) {
        self.inner.reset();
        self.inner_r.reset();
        self.reconverge_rem = 0;
        self.split_processed = false;
        self.stereo_split_active = self.stereo_mask != 0;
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

pub struct QuadratureOscFactory(CustomNodeSpec);

impl CustomNodeFactory for QuadratureOscFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn capabilities(&self) -> NodeCapabilities {
        LIVE_STATE_STEREO_CAPABILITIES
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let cap = max_frames.max(64);
        Ok(Box::new(QuadratureOscNode {
            inner: crate::quadrature_osc::QuadratureOsc::new(sr),
            inner_r: crate::quadrature_osc::QuadratureOsc::new(sr),
            sin_l: vec![0.0; cap],
            sin_r: vec![0.0; cap],
            cos_l: vec![0.0; cap],
            cos_r: vec![0.0; cap],
            stereo_mask: 0,
            stereo_split_active: false,
            reconverge_rem: 0,
            split_processed: false,
        }))
    }
}

pub fn quadrature_osc_factory() -> QuadratureOscFactory {
    let d = crate::quadrature_osc::DEFAULTS;
    QuadratureOscFactory(CustomNodeSpec {
        type_id: "manifold/quadrature-osc".into(),
        display_name: "Quadrature Oscillator".into(),
        version: "0.1.0".into(),
        inputs: vec![],
        outputs: vec![CustomPortSpec::audio("sin"), CustomPortSpec::audio("cos")],
        parameters: vec![
            param(0, "freqHz", -20_000.0, 20_000.0, d[0], false),
            param(1, "phase", 0.0, 1.0, d[1], false),
            param(2, "level", 0.0, 2.0, d[2], false),
        ],
    })
}

struct ThroughZeroNode(crate::through_zero_osc::ThroughZeroOsc);

impl CustomNode for ThroughZeroNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let fm = ctx.input_audio(0);
        let pm = ctx.input_audio(1);
        let sync = ctx.input_audio(2);
        let am = ctx.input_audio(3);
        if let Some(out) = ctx.output_audio(0) {
            self.0.process_planar(fm, pm, sync, am, out);
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.parameter_target(id)
    }

    fn reset(&mut self) {
        self.0.reset();
    }

    fn latency_samples(&self) -> usize {
        crate::through_zero_osc::LATENCY
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous).is_some_and(|prev| self.0.transfer_state_from(&prev.0))
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct ThroughZeroFactory(CustomNodeSpec);

impl CustomNodeFactory for ThroughZeroFactory {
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
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(ThroughZeroNode(
            crate::through_zero_osc::ThroughZeroOsc::new(sr),
        )))
    }
}

pub fn through_zero_osc_factory() -> ThroughZeroFactory {
    ThroughZeroFactory(CustomNodeSpec {
        type_id: "manifold/through-zero-osc".into(),
        display_name: "Through-zero oscillator".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("fm"),
            CustomPortSpec::audio("pm"),
            CustomPortSpec::audio("sync"),
            CustomPortSpec::audio("am"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: crate::through_zero_osc::PARAMETERS
            .iter()
            .enumerate()
            .map(|(id, &(name, min, max, default, discrete))| {
                param(id as u32, name, min, max, default, discrete)
            })
            .collect(),
    })
}

struct SchmittTriggerNode {
    inner: crate::schmitt_trigger::SchmittTrigger,
    gate: Vec<f32>,
    rise: Vec<f32>,
    fall: Vec<f32>,
}

impl CustomNode for SchmittTriggerNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames().min(self.gate.len());
        if frames == 0 {
            return;
        }
        if let Some(cv) = ctx.input_control(0) {
            let n = frames.min(cv.len());
            self.inner.process_control(
                &cv[..n],
                &mut self.gate[..n],
                &mut self.rise[..n],
                &mut self.fall[..n],
            );
        } else {
            let zeros = [0.0_f32; 64];
            let mut pos = 0;
            while pos < frames {
                let chunk = (frames - pos).min(zeros.len());
                self.inner.process_control(
                    &zeros[..chunk],
                    &mut self.gate[pos..pos + chunk],
                    &mut self.rise[pos..pos + chunk],
                    &mut self.fall[pos..pos + chunk],
                );
                pos += chunk;
            }
        }
        if let Some(out_g) = ctx.output_control(0) {
            let m = frames.min(out_g.len());
            out_g[..m].copy_from_slice(&self.gate[..m]);
        }
        if let Some(out_r) = ctx.output_control(1) {
            let m = frames.min(out_r.len());
            out_r[..m].copy_from_slice(&self.rise[..m]);
        }
        if let Some(out_f) = ctx.output_control(2) {
            let m = frames.min(out_f.len());
            out_f[..m].copy_from_slice(&self.fall[..m]);
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.inner.set_parameter(id, value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.inner.parameter_target(id)
    }

    fn meter(&self, band: usize) -> Option<f32> {
        (band == 0).then_some(if self.inner.is_high() { 1.0 } else { 0.0 })
    }

    fn reset(&mut self) {
        self.inner.reset();
    }
}

pub struct SchmittTriggerFactory(CustomNodeSpec);

impl CustomNodeFactory for SchmittTriggerFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let cap = max_frames.max(64);
        Ok(Box::new(SchmittTriggerNode {
            inner: crate::schmitt_trigger::SchmittTrigger::new(sr),
            gate: vec![0.0; cap],
            rise: vec![0.0; cap],
            fall: vec![0.0; cap],
        }))
    }
}

pub fn schmitt_trigger_factory() -> SchmittTriggerFactory {
    let d = crate::schmitt_trigger::DEFAULTS;
    SchmittTriggerFactory(CustomNodeSpec {
        type_id: "manifold/schmitt-trigger".into(),
        display_name: "Schmitt Trigger".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::control("cv")],
        outputs: vec![
            CustomPortSpec::control("gate"),
            CustomPortSpec::control("rise"),
            CustomPortSpec::control("fall"),
        ],
        parameters: vec![
            param(0, "highThreshold", -10.0, 10.0, d[0], false),
            param(1, "lowThreshold", -10.0, 10.0, d[1], false),
            param(2, "refractoryMs", 0.0, 1000.0, d[2], false),
            param(3, "invert", 0.0, 1.0, d[3], true),
        ],
    })
}

pub fn register_all(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register_or_match(bowed_string_factory())?;
    registry.register_or_match(chaos_osc_factory())?;
    registry.register_or_match(cv_quantizer_factory())?;
    registry.register_or_match(fm_operator_factory())?;
    registry.register_or_match(hammer_bank_factory())?;
    registry.register_or_match(membrane_drum_factory())?;
    registry.register_or_match(mod_matrix_factory())?;
    registry.register_or_match(mseg_factory())?;
    registry.register_or_match(plucked_string_factory())?;
    registry.register_or_match(quadrature_osc_factory())?;
    registry.register_or_match(schmitt_trigger_factory())?;
    registry.register_or_match(through_zero_osc_factory())?;
    registry.register_or_match(vented_reed_factory())?;
    registry.register_or_match(wavetable_osc_factory())?;
    Ok(())
}

#[cfg(all(feature = "module", target_arch = "wasm32"))]
manifold_node::export_node_module!(
    crate::warm::warm_with(bowed_string_factory, |n| {
        n.send_event(manifold_node::EventKind::NoteOn {
            channel: 0,
            note: 69,
            velocity: 100,
        });
    }),
    crate::warm::warm(chaos_osc_factory),
    crate::warm::warm(cv_quantizer_factory),
    crate::warm::warm(fm_operator_factory),
    crate::warm::warm_with(hammer_bank_factory, |n| {
        n.send_event(manifold_node::EventKind::NoteOn {
            channel: 0,
            note: 69,
            velocity: 100,
        });
    }),
    crate::warm::warm_with(membrane_drum_factory, |n| {
        n.set_parameter(9, 1.0);
    }),
    crate::warm::warm(mod_matrix_factory),
    crate::warm::warm(mseg_factory),
    crate::warm::warm_with(plucked_string_factory, |n| {
        n.set_parameter(8, 1.0);
    }),
    crate::warm::warm(quadrature_osc_factory),
    crate::warm::warm(schmitt_trigger_factory),
    crate::warm::warm(through_zero_osc_factory),
    crate::warm::warm_with(vented_reed_factory, |n| {
        n.set_parameter(8, 1.0);
    }),
    crate::warm::warm(wavetable_osc_factory)
);

#[cfg(test)]
mod mod_matrix_pack_tests {
    use super::*;
    use crate::mod_matrix::{MAX_TARGETS, ModMatrix};

    #[test]
    fn opaque_state_and_config_round_trip_routes_targets_and_xmods() {
        let mut a = ModMatrix::new(48_000.0, 128);
        apply_mod_matrix_config(
            &mut a,
            &[
                ("smoothMs".into(), 0.0),
                ("t0_base".into(), 440.0),
                ("t0_span".into(), 2000.0),
                ("t0_min".into(), 20.0),
                ("t0_max".into(), 20_000.0),
                ("r0_0".into(), 0.5),
                ("x1_0".into(), 0.4),
            ],
        );
        let (meta_len, data_len) = export_mod_matrix_opaque_state(&a, 0, &mut [], &mut []).unwrap();
        assert_eq!(meta_len, 4);
        assert_eq!(data_len, MAX_TARGETS * 4 + 3 + 3);

        let mut meta = vec![0.0f32; meta_len];
        let mut data = vec![0.0f32; data_len];
        let (mw, dw1) = export_mod_matrix_opaque_state(&a, 0, &mut meta, &mut data[..20]).unwrap();
        assert_eq!((mw, dw1), (4, 20));
        let (_, dw2) = export_mod_matrix_opaque_state(&a, 20, &mut [], &mut data[20..]).unwrap();
        assert_eq!(dw1 + dw2, data_len);

        let mut b = ModMatrix::new(48_000.0, 128);
        assert!(b.set_parameter(0, 0.0));
        assert!(receive_mod_matrix_opaque_state(&mut b, &meta, &data));
        assert!(!receive_mod_matrix_opaque_state(
            &mut b,
            &[99.0, 16.0, 0.0, 0.0],
            &data
        ));

        let s0 = [0.5f32; 32];
        let s1 = [0.5f32; 32];
        let srcs = [
            Some(&s0[..]),
            Some(&s1[..]),
            None,
            None,
            None,
            None,
            None,
            None,
        ];
        a.process_block(srcs, 32);
        b.process_block(srcs, 32);
        assert!((a.out_slice(0, 32)[31] - 1040.0).abs() < 1e-3);
        assert!((b.out_slice(0, 32)[31] - 1040.0).abs() < 1e-3);
    }
}

#[cfg(test)]
mod wavetable_osc_pack_tests {
    use super::*;
    use manifold_node::{MAX_CUSTOM_PORTS, SignalKind};

    fn run_osc_block(
        node: &mut dyn CustomNode,
        pm: Option<(&[f32], &[f32])>,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) {
        let frames = out_l.len();
        let silence = vec![0.0f32; frames];
        let (pm_l, pm_r, in_count) = match pm {
            Some((l, r)) => (l, r, 1),
            None => (silence.as_slice(), silence.as_slice(), 0),
        };
        let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let in_ls = [pm_l; MAX_CUSTOM_PORTS];
        let in_rs = [pm_r; MAX_CUSTOM_PORTS];
        let mut extra = Vec::new();
        let mut ctx = CustomProcessCtx::new(
            frames, 48_000.0, frames, in_count, in_sigs, in_ls, in_rs, 1, out_sigs, out_l, out_r,
            &mut extra,
        );
        node.process(&mut ctx);
    }

    #[test]
    fn wavetable_osc_prepare_matches_spec_defaults_for_all_16_params() {
        let factory = wavetable_osc_factory();
        let spec = factory.spec();
        assert_eq!(spec.parameters.len(), crate::wavetable_osc::PARAM_COUNT);
        assert_eq!(spec.parameters.len(), 16);

        let mut node = factory
            .prepare(&CustomNodeConfig::default(), 48_000.0, 256)
            .unwrap();
        for p in &spec.parameters {
            let actual = node
                .parameter_target(p.id)
                .expect("every spec param must have a target");
            assert!(
                (actual - p.default).abs() < 1e-6,
                "param {} ({}) default mismatch: spec={}, node={}",
                p.id,
                p.name,
                p.default,
                actual
            );
        }
        assert!(node.parameter_target(16).is_none());
        assert!(!node.set_parameter(16, 0.5));
        assert!(!node.set_parameter(11, f32::NAN));
        assert!(!node.set_parameter(13, f32::NAN));
        assert!(!node.set_parameter(14, f32::NAN));
        assert!(!node.set_parameter(15, f32::NAN));

        // Verify widened and appended param bounds & rounding
        assert!(node.set_parameter(3, 10.0));
        assert_eq!(node.parameter_target(3), Some(10.0));
        assert!(node.set_parameter(3, 99.0));
        assert_eq!(node.parameter_target(3), Some(10.0));
        assert!(node.set_parameter(5, 16.0));
        assert_eq!(node.parameter_target(5), Some(16.0));
        assert!(node.set_parameter(5, 99.0));
        assert_eq!(node.parameter_target(5), Some(16.0));
        assert!(node.set_parameter(11, 0.25));
        assert_eq!(node.parameter_target(11), Some(0.25));
        assert!(node.set_parameter(12, 6.0));
        assert_eq!(node.parameter_target(12), Some(6.0));
        assert!(node.set_parameter(12, 99.0));
        assert_eq!(node.parameter_target(12), Some(6.0));
        assert!(node.set_parameter(13, 0.25));
        assert_eq!(node.parameter_target(13), Some(0.25));
        assert!(node.set_parameter(13, 2.0));
        assert_eq!(node.parameter_target(13), Some(1.0));
        assert!(node.set_parameter(13, -0.5));
        assert_eq!(node.parameter_target(13), Some(0.0));
        assert!(node.set_parameter(14, 11.0));
        assert_eq!(node.parameter_target(14), Some(11.0));
        assert!(node.set_parameter(14, 99.0));
        assert_eq!(node.parameter_target(14), Some(11.0));
        assert!(node.set_parameter(15, -0.75));
        assert_eq!(node.parameter_target(15), Some(-0.75));
        assert!(node.set_parameter(15, 2.0));
        assert_eq!(node.parameter_target(15), Some(1.0));
        assert!(node.set_parameter(15, -2.0));
        assert_eq!(node.parameter_target(15), Some(-1.0));
    }

    #[test]
    fn wavetable_osc_stereo_param_phase_offset_shifts_channels_independently() {
        let factory = wavetable_osc_factory();
        let mut node = factory
            .prepare(&CustomNodeConfig::default(), 48_000.0, 256)
            .unwrap();

        assert!(node.set_parameter(0, 0.0)); // BasicShapes
        assert!(node.set_parameter(1, 220.0));
        assert!(node.set_parameter(2, 0.0)); // Pure sine
        assert!(node.set_parameter(5, 1.0)); // 1 voice
        assert!(node.set_parameter(8, 0.0)); // phaseRand = 0
        assert!(node.set_parameter(10, 1.0)); // unity level
        assert!(node.set_parameter_stereo(13, 0.0, 0.25)); // L=0.0 (sin=0), R=0.25 (sin=1)
        node.reset();

        let mut out_l = [0.0f32; 64];
        let mut out_r = [0.0f32; 64];
        run_osc_block(node.as_mut(), None, &mut out_l, &mut out_r);
        assert!(
            out_l[0].abs() < 1e-3,
            "L channel at phaseOffset=0.0 must start near 0.0, got {}",
            out_l[0]
        );
        assert!(
            (out_r[0] - 1.0).abs() < 1e-3,
            "R channel at phaseOffset=0.25 must start near +1.0, got {}",
            out_r[0]
        );

        // Reconverge to equal phaseOffset and verify L == R after reset
        assert!(node.set_parameter_stereo(13, 0.25, 0.25));
        node.reset();
        run_osc_block(node.as_mut(), None, &mut out_l, &mut out_r);
        let max_diff = out_l
            .iter()
            .zip(out_r.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_diff < 1e-6 && (out_l[0] - 1.0).abs() < 1e-3,
            "Reconverged phaseOffset=0.25 must match L/R at +1.0: diff={max_diff}, l0={}",
            out_l[0]
        );
    }

    #[test]
    fn wavetable_osc_stereo_param_split_and_reconvergence_on_unison_blend() {
        let factory = wavetable_osc_factory();
        assert!(factory.capabilities().supports_stereo_params);
        let mut node = factory
            .prepare(&CustomNodeConfig::default(), 48_000.0, 256)
            .unwrap();

        // Configure 5-voice sawtooth unison with zero spread so L == R whenever unisonBlend matches.
        assert!(node.set_parameter(0, 0.0)); // BasicShapes
        assert!(node.set_parameter(1, 220.0));
        assert!(node.set_parameter(2, 0.5)); // Saw
        assert!(node.set_parameter(5, 5.0)); // 5-voice unison
        assert!(node.set_parameter(6, 35.0)); // detune
        assert!(node.set_parameter(7, 0.0)); // mono pan spread -> L/R identical unless stereo-split
        assert!(node.set_parameter(10, 1.0));
        assert!(node.set_parameter(11, 0.75));
        node.reset();

        let mut out_l = [0.0f32; 256];
        let mut out_r = [0.0f32; 256];
        for _ in 0..8 {
            run_osc_block(node.as_mut(), None, &mut out_l, &mut out_r);
        }
        let mono_diff = out_l
            .iter()
            .zip(out_r.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            mono_diff < 1e-6,
            "Unsplit zero-spread unison must be bit-identical L/R: diff={mono_diff}"
        );

        // Split unisonBlend L=0.0 (center only) vs R=1.0 (full unison)
        assert!(node.set_parameter_stereo(11, 0.0, 1.0));
        let mut split_diff_sq = 0.0f32;
        for _ in 0..16 {
            run_osc_block(node.as_mut(), None, &mut out_l, &mut out_r);
            split_diff_sq += out_l
                .iter()
                .zip(out_r.iter())
                .map(|(a, b)| (a - b) * (a - b))
                .sum::<f32>();
        }
        let split_diff_rms = (split_diff_sq / (16.0 * 256.0)).sqrt();
        assert!(
            split_diff_rms > 0.15,
            "Stereo split on unisonBlend must diverge L and R: diff_rms={split_diff_rms}"
        );

        // Reconverge via set_parameter_stereo with equal L/R (delegates to set_parameter)
        assert!(node.set_parameter_stereo(11, 0.75, 0.75));
        for _ in 0..24 {
            run_osc_block(node.as_mut(), None, &mut out_l, &mut out_r);
        }
        let reconv_diff = out_l
            .iter()
            .zip(out_r.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            reconv_diff < 1e-3,
            "Reconverged unisonBlend must collapse L/R difference: diff={reconv_diff}"
        );
    }

    #[test]
    fn wavetable_osc_stereo_param_spectral_amount_diverges_and_reconverges_click_free() {
        let factory = wavetable_osc_factory();
        let mut node = factory
            .prepare(&CustomNodeConfig::default(), 48_000.0, 256)
            .unwrap();

        assert!(node.set_parameter(0, 0.0)); // BasicShapes
        assert!(node.set_parameter(1, 220.0));
        assert!(node.set_parameter(2, 0.5)); // Sawtooth
        assert!(node.set_parameter(5, 1.0)); // 1 voice
        assert!(node.set_parameter(10, 1.0)); // unity level
        assert!(node.set_parameter(14, 7.0)); // LowPass spectral mode
        assert!(node.set_parameter(15, 0.1));
        node.reset();

        let mut out_l = [0.0f32; 128];
        let mut out_r = [0.0f32; 128];
        for _ in 0..4 {
            run_osc_block(node.as_mut(), None, &mut out_l, &mut out_r);
        }
        let mono_diff = out_l
            .iter()
            .zip(out_r.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            mono_diff < 1e-6,
            "Unsplit spectralAmount must match L/R: diff={mono_diff}"
        );

        // Split spectralAmount L=0.0 (bright saw) vs R=0.85 (dark lowpass)
        assert!(node.set_parameter_stereo(15, 0.0, 0.85));
        let mut split_diff_sq = 0.0f32;
        let mut prev_r = out_r[127];
        let mut max_step_r = 0.0f32;
        for _ in 0..16 {
            run_osc_block(node.as_mut(), None, &mut out_l, &mut out_r);
            for &s in &out_r {
                max_step_r = max_step_r.max((s - prev_r).abs());
                prev_r = s;
            }
            split_diff_sq += out_l
                .iter()
                .zip(out_r.iter())
                .map(|(a, b)| (a - b) * (a - b))
                .sum::<f32>();
        }
        let split_diff_rms = (split_diff_sq / (16.0 * 128.0)).sqrt();
        assert!(
            split_diff_rms > 0.1,
            "Stereo split on spectralAmount must diverge L and R: diff_rms={split_diff_rms}"
        );
        assert!(
            max_step_r < 0.45,
            "Stereo split transition on spectralAmount caused click: max_step_r={max_step_r}"
        );

        // Reconverge L and R to equal spectralAmount=0.4
        assert!(node.set_parameter_stereo(15, 0.4, 0.4));
        for _ in 0..24 {
            run_osc_block(node.as_mut(), None, &mut out_l, &mut out_r);
        }
        let reconv_diff = out_l
            .iter()
            .zip(out_r.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            reconv_diff < 1e-3,
            "Reconverged spectralAmount must collapse L/R difference: diff={reconv_diff}"
        );
    }

    #[test]
    fn bowed_string_reports_no_fixed_bound_for_its_measured_release() {
        use crate::bowed_string::{
            PARAM_BODY_RESONANCE, PARAM_BOW_POSITION, PARAM_BRIGHTNESS, PARAM_LEVEL,
            PARAM_VIBRATO_DEPTH,
        };
        use manifold_node::EventKind;

        let mut node = bowed_string_factory()
            .prepare(&CustomNodeConfig::default(), 48_000.0, 128)
            .unwrap();
        // A plan can cache the factory value before the preset is applied.
        let initial = node.tail_samples();
        for (id, value) in [
            (PARAM_BOW_POSITION, 0.05),
            (PARAM_BRIGHTNESS, 1.0),
            (PARAM_BODY_RESONANCE, 1.0),
            (PARAM_LEVEL, 1.0),
            (PARAM_VIBRATO_DEPTH, 0.0),
        ] {
            assert!(node.set_parameter(id, value));
        }
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        let mut render_second = |node: &mut dyn CustomNode| {
            let mut peak = 0.0_f32;
            for _ in 0..375 {
                run_osc_block(node, None, &mut left, &mut right);
                for sample in left.iter().chain(&right) {
                    assert!(sample.is_finite());
                    peak = peak.max(sample.abs());
                }
            }
            peak
        };
        node.send_event(EventKind::NoteOn {
            channel: 3,
            note: 24,
            velocity: 127,
        });
        assert!(render_second(node.as_mut()) > 0.01);
        node.send_event(EventKind::NoteOff {
            channel: 3,
            note: 24,
        });
        for _ in 0..10 {
            render_second(node.as_mut());
        }
        // Even a ten-second bound could discard signal above −100 dBFS.
        assert!(render_second(node.as_mut()) > 1e-5);
        assert_eq!(initial, None);
        assert_eq!(node.tail_samples(), None);
        node.send_event(EventKind::Panic);
        assert_eq!(render_second(node.as_mut()), 0.0);
    }

    #[test]
    fn pluck_and_membrane_report_bounded_sample_rate_scaled_tail_samples() {
        let factories: [(&str, Box<dyn CustomNodeFactory>); 2] = [
            ("plucked-string", Box::new(plucked_string_factory())),
            ("membrane-drum", Box::new(membrane_drum_factory())),
        ];
        for (name, factory) in factories {
            let node_48k = factory
                .prepare(&CustomNodeConfig::default(), 48_000.0, 256)
                .unwrap();
            let node_96k = factory
                .prepare(&CustomNodeConfig::default(), 96_000.0, 256)
                .unwrap();
            let tail_48k = node_48k
                .tail_samples()
                .unwrap_or_else(|| panic!("{name} must report Some(tail_samples)"));
            let tail_96k = node_96k
                .tail_samples()
                .unwrap_or_else(|| panic!("{name} must report Some(tail_samples) at 96 kHz"));
            assert!(
                (48_000..=48_000 * 10).contains(&tail_48k),
                "{name} tail_samples at 48 kHz must be in [1s, 10s], got {tail_48k}"
            );
            let ratio = tail_96k as f64 / tail_48k as f64;
            assert!(
                (ratio - 2.0).abs() < 0.01,
                "{name} tail_samples must scale linearly with sample rate: 48k={tail_48k}, 96k={tail_96k}"
            );
        }
    }

    #[test]
    fn pc059a_synth_stereo_nodes_clear_stereo_split_active_on_mono_return() {
        let sr = 48_000.0;
        let mut out_l = [0.0_f32; 128];
        let mut out_r = [0.0_f32; 128];

        // 1) WavetableOscNode: stereo split -> diverge -> mono set_parameter -> drops stereo_split_active
        let mut wt = wavetable_osc_factory()
            .prepare(&CustomNodeConfig::default(), sr, 128)
            .unwrap();
        assert!(wt.set_parameter(2, 0.5)); // Saw
        assert!(wt.set_parameter(5, 5.0)); // 5-voice unison
        assert!(wt.set_parameter(7, 0.0)); // mono spread so L == R once mono
        assert!(wt.set_parameter(10, 1.0));
        wt.reset();

        // Invalid param ID must never leak stereo_split_active.
        assert!(!wt.set_parameter_stereo(999, 0.1, 0.9));
        {
            let concrete = wt
                .as_any_mut()
                .unwrap()
                .downcast_mut::<WavetableOscNode>()
                .unwrap();
            assert!(!concrete.stereo_split_active);
            assert_eq!(concrete.stereo_mask, 0);
        }

        // Split unisonBlend -> active & divergent
        assert!(wt.set_parameter_stereo(11, 0.0, 1.0));
        for _ in 0..8 {
            run_osc_block(wt.as_mut(), None, &mut out_l, &mut out_r);
        }
        let split_diff = out_l
            .iter()
            .zip(out_r.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            split_diff > 0.1,
            "WavetableOsc did not diverge: {split_diff}"
        );
        {
            let concrete = wt
                .as_any_mut()
                .unwrap()
                .downcast_mut::<WavetableOscNode>()
                .unwrap();
            assert!(concrete.stereo_split_active);
            assert_ne!(concrete.stereo_mask, 0);
        }

        // Return to mono via set_parameter -> reconverges in <=64 samples & clears stereo_split_active!
        assert!(wt.set_parameter(11, 0.75));
        run_osc_block(wt.as_mut(), None, &mut out_l, &mut out_r);
        {
            let concrete = wt
                .as_any_mut()
                .unwrap()
                .downcast_mut::<WavetableOscNode>()
                .unwrap();
            assert_eq!(concrete.stereo_mask, 0);
            assert!(
                !concrete.stereo_split_active,
                "PC-059a: WavetableOscNode leaked stereo_split_active after returning to mono"
            );
        }
        // Subsequent blocks run 1x single-instance mono; once the 10 Hz DC blocker settles,
        // L and R are identical with spread=0.
        for _ in 0..24 {
            run_osc_block(wt.as_mut(), None, &mut out_l, &mut out_r);
        }
        let mono_diff = out_l
            .iter()
            .zip(out_r.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(mono_diff < 1e-3, "post-reconverge mono L!=R: {mono_diff}");

        // 2) QuadratureOscNode: stereo split -> diverge -> bit-equal set_parameter_stereo -> clears stereo_split_active
        let mut qo = quadrature_osc_factory()
            .prepare(&CustomNodeConfig::default(), sr, 128)
            .unwrap();
        let mut extra = vec![vec![0.0_f32; 256]];
        let run_qo = |node: &mut dyn CustomNode,
                      sl: &mut [f32],
                      sr_b: &mut [f32],
                      extra: &mut Vec<Vec<f32>>| {
            let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
            let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
            let empty: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
            let mut ctx = CustomProcessCtx::new(
                128, sr, 128, 0, in_sigs, empty, empty, 2, out_sigs, sl, sr_b, extra,
            );
            node.process(&mut ctx);
        };
        assert!(qo.set_parameter_stereo(2, 0.2, 1.0)); // level split
        for _ in 0..4 {
            run_qo(qo.as_mut(), &mut out_l, &mut out_r, &mut extra);
        }
        {
            let concrete = qo
                .as_any_mut()
                .unwrap()
                .downcast_mut::<QuadratureOscNode>()
                .unwrap();
            assert!(concrete.stereo_split_active);
        }
        assert!(qo.set_parameter_stereo(2, 0.8, 0.8));
        run_qo(qo.as_mut(), &mut out_l, &mut out_r, &mut extra);
        {
            let concrete = qo
                .as_any_mut()
                .unwrap()
                .downcast_mut::<QuadratureOscNode>()
                .unwrap();
            assert_eq!(concrete.stereo_mask, 0);
            assert!(
                !concrete.stereo_split_active,
                "PC-059a: QuadratureOscNode leaked stereo_split_active after returning to mono"
            );
        }
        run_qo(qo.as_mut(), &mut out_l, &mut out_r, &mut extra);
        let qo_diff = out_l
            .iter()
            .zip(out_r.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            qo_diff < 1e-6,
            "QuadratureOsc post-reconverge L!=R: {qo_diff}"
        );
    }

    #[test]
    fn pc059b_wavetable_osc_node_stereo_split_single_channel_matches_independent_instances() {
        let sr = 48_000.0;
        let factory = wavetable_osc_factory();

        for (label, wm, warp, unison, sm, sa_l, sa_r) in [
            ("1x_plain_5v", 0.0, 0.0, 5.0, 0.0, 0.0, 0.0),
            ("2x_bend_16v", 1.0, 0.65, 16.0, 0.0, 0.0, 0.0),
            ("4x_sync_5v", 2.0, 0.5, 5.0, 0.0, 0.0, 0.0),
            ("2x_spectral_5v", 1.0, 0.35, 5.0, 7.0, 0.1, 0.75),
        ] {
            let mut split = factory
                .prepare(&CustomNodeConfig::default(), sr, 128)
                .unwrap();
            let mut ref_l = factory
                .prepare(&CustomNodeConfig::default(), sr, 128)
                .unwrap();
            let mut ref_r = factory
                .prepare(&CustomNodeConfig::default(), sr, 128)
                .unwrap();

            for n in [&mut split, &mut ref_l, &mut ref_r] {
                assert!(n.set_parameter(0, 0.0));
                assert!(n.set_parameter(1, 220.0));
                assert!(n.set_parameter(3, wm));
                assert!(n.set_parameter(4, warp));
                assert!(n.set_parameter(5, unison));
                assert!(n.set_parameter(6, 25.0));
                assert!(n.set_parameter(7, 0.75));
                assert!(n.set_parameter(10, 0.9));
                assert!(n.set_parameter(14, sm));
            }
            assert!(split.set_parameter_stereo(2, 0.15, 0.85)); // tablePos split
            assert!(ref_l.set_parameter(2, 0.15));
            assert!(ref_r.set_parameter(2, 0.85));
            if sm > 0.0 {
                assert!(split.set_parameter_stereo(15, sa_l, sa_r));
                assert!(ref_l.set_parameter(15, sa_l));
                assert!(ref_r.set_parameter(15, sa_r));
            }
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
                run_osc_block(split.as_mut(), None, &mut sl, &mut sr_out);
                run_osc_block(ref_l.as_mut(), None, &mut rl, &mut rd1);
                run_osc_block(ref_r.as_mut(), None, &mut rd2, &mut rr);
                for i in 0..128 {
                    max_err_l = max_err_l.max((sl[i] - rl[i]).abs());
                    max_err_r = max_err_r.max((sr_out[i] - rr[i]).abs());
                }
            }
            assert!(
                max_err_l < 1e-6 && max_err_r < 1e-6,
                "PC-059b WavetableOscNode {label} single-channel diverged from independent refs: err_l={max_err_l}, err_r={max_err_r}"
            );
        }
    }

    #[test]
    fn pc063d_pc064_wavetable_osc_node_honest_pdc_latency_and_quality_tier_invariance() {
        let sr = 48_000.0;
        let factory = wavetable_osc_factory();
        let mut node = factory
            .prepare(&CustomNodeConfig::default(), sr, 128)
            .unwrap();

        let run_with_tier = |n: &mut dyn CustomNode,
                             pm: Option<[&[f32]; 2]>,
                             out_l: &mut [f32],
                             out_r: &mut [f32],
                             tier: u8| {
            let frames = out_l.len();
            let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
            let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
            let zero = [0.0_f32; 128];
            let (in_count, in_l, in_r) = match pm {
                Some([a, b]) => (1, [a; MAX_CUSTOM_PORTS], [b; MAX_CUSTOM_PORTS]),
                None => (
                    0,
                    [&zero[..frames]; MAX_CUSTOM_PORTS],
                    [&zero[..frames]; MAX_CUSTOM_PORTS],
                ),
            };
            let mut extra = Vec::new();
            let mut ctx = CustomProcessCtx::new(
                frames, sr, frames, in_count, in_sigs, in_l, in_r, 1, out_sigs, out_l, out_r,
                &mut extra,
            )
            .with_quality_tier(tier);
            n.process(&mut ctx);
        };

        let (mut out_l, mut out_r) = ([0.0_f32; 128], [0.0_f32; 128]);
        let pm_sig: Vec<f32> = (0..128)
            .map(|i| 0.3 * (std::f32::consts::TAU * 220.0 * i as f32 / sr).sin())
            .collect();

        // 1. Mono path: 0 at 1x, 15 at 2x (Bend / low PM), 18 at 4x (Sync / high PM).
        assert_eq!(node.latency_samples(), 0);
        assert!(node.set_parameter(5, 16.0)); // 16-voice unison
        assert!(node.set_parameter(6, 25.0));
        assert!(node.set_parameter(7, 0.8));
        assert!(node.set_parameter(10, 0.85));

        assert!(node.set_parameter(3, 1.0)); // Bend
        assert!(node.set_parameter(4, 0.5));
        assert_eq!(node.latency_samples(), 15);

        assert!(node.set_parameter(3, 2.0)); // Sync -> 4x
        assert_eq!(node.latency_samples(), 18);

        // PM-driven 2x/4x once PM cable is connected:
        assert!(node.set_parameter(3, 0.0));
        assert!(node.set_parameter(4, 0.0));
        assert!(node.set_parameter(9, 0.2)); // low PM -> 2x when connected
        run_with_tier(
            node.as_mut(),
            Some([&pm_sig, &pm_sig]),
            &mut out_l,
            &mut out_r,
            0,
        );
        assert_eq!(node.latency_samples(), 15);
        assert!(node.set_parameter(9, 0.8)); // high PM -> 4x when connected
        run_with_tier(
            node.as_mut(),
            Some([&pm_sig, &pm_sig]),
            &mut out_l,
            &mut out_r,
            0,
        );
        assert_eq!(node.latency_samples(), 18);

        // 2. Stereo-split path reports exact max active latency and stays aligned.
        assert!(node.set_parameter(9, 0.0));
        run_with_tier(node.as_mut(), None, &mut out_l, &mut out_r, 0);
        assert_eq!(node.latency_samples(), 0);

        assert!(node.set_parameter(3, 1.0)); // Bend
        assert!(node.set_parameter_stereo(4, 0.0, 0.5)); // L=1x, R=2x -> shared 2x (15)
        assert_eq!(node.latency_samples(), 15);
        run_with_tier(node.as_mut(), None, &mut out_l, &mut out_r, 0);
        assert_eq!(node.latency_samples(), 15);

        // 3. QualityTier switching mid-note (Studio -> Live -> Eco -> Studio) never jumps latency
        //    and produces finite, stereo, click-free audio.
        let mut prev_l = out_l[127];
        let mut prev_r = out_r[127];
        let mut max_step = 0.0_f32;
        for &tier in &[0u8, 1, 2, 1, 0] {
            run_with_tier(node.as_mut(), None, &mut out_l, &mut out_r, tier);
            assert_eq!(
                node.latency_samples(),
                15,
                "latency jumped during stereo-split tier {tier}"
            );
            for i in 0..128 {
                assert!(out_l[i].is_finite() && out_r[i].is_finite());
                if i < 4 {
                    max_step = max_step
                        .max((out_l[i] - prev_l).abs())
                        .max((out_r[i] - prev_r).abs());
                }
                prev_l = out_l[i];
                prev_r = out_r[i];
            }
        }
        assert!(
            max_step < 0.4,
            "WavetableOscNode clicked on mid-note tier switch (max_step={max_step})"
        );

        // Reconverge back to mono warp=0 -> latency returns to 0.
        assert!(node.set_parameter(4, 0.0));
        run_with_tier(node.as_mut(), None, &mut out_l, &mut out_r, 2);
        assert_eq!(node.latency_samples(), 0);
    }
}
