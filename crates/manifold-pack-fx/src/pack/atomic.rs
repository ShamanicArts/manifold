//! `manifold-node-v1` adapters for atomic composable FX building blocks:
//! `manifold/biquad`, `manifold/gain-computer`, and `manifold/hilbert-transform`.

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, GraphError, NodeCapabilities,
};

use super::{
    LIVE_STATE_STEREO_CAPABILITIES, STEREO_RECONVERGE_SAMPLES, blend_stereo_reconverge, param,
    sibling, tail_for_seconds,
};

// ============================================================================
// 1. manifold/biquad
// ============================================================================

struct BiquadNode {
    inner: crate::biquad::BiquadFilter,
    inner_r: crate::biquad::BiquadFilter,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
    tail: u32,
    stereo_mask: u32,
    stereo_split_active: bool,
    reconverge_rem: usize,
    split_processed: bool,
}

impl CustomNode for BiquadNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let n = frames
            .min(input[0].len())
            .min(input[1].len())
            .min(self.scratch_l.len());
        if n == 0 {
            return;
        }
        if !self.stereo_split_active {
            self.inner.process_planar(
                [&input[0][..n], &input[1][..n]],
                [&mut self.scratch_l[..n], &mut self.scratch_r[..n]],
            );
        } else {
            self.split_processed = true;
            let mut tmp_l = [0.0_f32; 64];
            let mut tmp_r = [0.0_f32; 64];
            let mut pos = 0;
            while pos < n {
                let chunk = (n - pos).min(64);
                let sub_in = [&input[0][pos..pos + chunk], &input[1][pos..pos + chunk]];
                if !self.stereo_split_active {
                    self.inner.process_planar(
                        sub_in,
                        [
                            &mut self.scratch_l[pos..pos + chunk],
                            &mut self.scratch_r[pos..pos + chunk],
                        ],
                    );
                } else {
                    self.inner.process_planar(
                        sub_in,
                        [&mut self.scratch_l[pos..pos + chunk], &mut tmp_r[..chunk]],
                    );
                    self.inner_r.process_planar(
                        sub_in,
                        [&mut tmp_l[..chunk], &mut self.scratch_r[pos..pos + chunk]],
                    );
                    if self.reconverge_rem > 0 {
                        let xfade = chunk.min(self.reconverge_rem);
                        if blend_stereo_reconverge(
                            &mut self.scratch_r[pos..pos + xfade],
                            &tmp_r[..xfade],
                            &mut self.reconverge_rem,
                        ) {
                            if xfade < chunk {
                                self.scratch_r[pos + xfade..pos + chunk]
                                    .copy_from_slice(&tmp_r[xfade..chunk]);
                            }
                            self.stereo_split_active = false;
                            self.split_processed = false;
                        }
                    }
                }
                pos += chunk;
            }
        }
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            let m = n.min(out_l.len()).min(out_r.len());
            out_l[..m].copy_from_slice(&self.scratch_l[..m]);
            out_r[..m].copy_from_slice(&self.scratch_r[..m]);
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

    fn tail_samples(&self) -> Option<u32> {
        Some(self.tail)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct BiquadFactory(CustomNodeSpec);

impl CustomNodeFactory for BiquadFactory {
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
        Ok(Box::new(BiquadNode {
            inner: crate::biquad::BiquadFilter::new(sr),
            inner_r: crate::biquad::BiquadFilter::new(sr),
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

pub fn biquad_factory() -> BiquadFactory {
    let d = crate::biquad::DEFAULTS;
    BiquadFactory(CustomNodeSpec {
        type_id: "manifold/biquad".into(),
        display_name: "Biquad Filter".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "mode", 0.0, 7.0, d[0], true),
            param(1, "freqHz", 20.0, 20_000.0, d[1], false),
            param(2, "q", 0.1, 24.0, d[2], false),
            param(3, "gainDb", -24.0, 24.0, d[3], false),
            param(4, "mix", 0.0, 1.0, d[4], false),
        ],
    })
}

// ============================================================================
// 2. manifold/gain-computer
// ============================================================================

struct GainComputerNode {
    inner: crate::gain_computer::GainComputer,
}

impl CustomNode for GainComputerNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        const CHUNK: usize = 64;
        let frames = ctx.frames();
        if frames == 0 {
            return;
        }
        let level = ctx.input_control(0);
        let total = level.map_or(frames, |l| frames.min(l.len()));
        let zeros = [0.0_f32; CHUNK];
        let mut gain_buf = [0.0_f32; CHUNK];
        let mut db_buf = [0.0_f32; CHUNK];
        let mut pos = 0;
        while pos < total {
            let chunk = (total - pos).min(CHUNK);
            let in_slice = match level {
                Some(l) => &l[pos..pos + chunk],
                None => &zeros[..chunk],
            };
            self.inner.process_control_with_db(
                in_slice,
                &mut gain_buf[..chunk],
                Some(&mut db_buf[..chunk]),
            );
            if let Some(out) = ctx.output_control(0)
                && pos < out.len()
            {
                let m = chunk.min(out.len() - pos);
                out[pos..pos + m].copy_from_slice(&gain_buf[..m]);
            }
            if let Some(out_db) = ctx.output_control(1)
                && pos < out_db.len()
            {
                let m = chunk.min(out_db.len() - pos);
                out_db[pos..pos + m].copy_from_slice(&db_buf[..m]);
            }
            pos += chunk;
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.inner.set_parameter(id, value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.inner.parameter_target(id)
    }

    fn meter(&self, band: usize) -> Option<f32> {
        (band == 0).then(|| self.inner.gain_reduction_db())
    }

    fn reset(&mut self) {
        self.inner.reset();
    }
}

pub struct GainComputerFactory(CustomNodeSpec);

impl CustomNodeFactory for GainComputerFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(GainComputerNode {
            inner: crate::gain_computer::GainComputer::new(),
        }))
    }
}

pub fn gain_computer_factory() -> GainComputerFactory {
    let d = crate::gain_computer::DEFAULTS;
    GainComputerFactory(CustomNodeSpec {
        type_id: "manifold/gain-computer".into(),
        display_name: "Gain Computer".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::control("level")],
        outputs: vec![
            CustomPortSpec::control("gain"),
            CustomPortSpec::control("gainDb"),
        ],
        parameters: vec![
            param(0, "mode", 0.0, 4.0, d[0], true),
            param(1, "thresholdDb", -80.0, 0.0, d[1], false),
            param(2, "ratio", 1.0, 40.0, d[2], false),
            param(3, "kneeDb", 0.0, 24.0, d[3], false),
            param(4, "hysteresisDb", 0.0, 18.0, d[4], false),
            param(5, "rangeDb", 0.0, 80.0, d[5], false),
            param(6, "makeupDb", -24.0, 24.0, d[6], false),
            CustomParamSpec::float(7, "floorDb", "Floor", -120.0, 0.0, d[7], "dB"),
        ],
    })
}

// ============================================================================
// 3. manifold/hilbert-transform
// ============================================================================

struct HilbertTransformNode {
    inner: crate::hilbert::HilbertTransform,
    inner_r: crate::hilbert::HilbertTransform,
    i_l: Vec<f32>,
    i_r: Vec<f32>,
    q_l: Vec<f32>,
    q_r: Vec<f32>,
    stereo_mask: u32,
    stereo_split_active: bool,
    reconverge_rem: usize,
    split_processed: bool,
}

impl CustomNode for HilbertTransformNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let n = frames
            .min(input[0].len())
            .min(input[1].len())
            .min(self.i_l.len());
        if n == 0 {
            return;
        }
        if !self.stereo_split_active {
            self.inner.process_planar(
                [&input[0][..n], &input[1][..n]],
                [&mut self.i_l[..n], &mut self.i_r[..n]],
                [&mut self.q_l[..n], &mut self.q_r[..n]],
            );
        } else {
            self.split_processed = true;
            let mut scratch_il = [0.0_f32; 64];
            let mut scratch_ql = [0.0_f32; 64];
            let mut scratch_ir = [0.0_f32; 64];
            let mut scratch_qr = [0.0_f32; 64];
            let mut pos = 0;
            while pos < n {
                let chunk = (n - pos).min(64);
                let sub_in = [&input[0][pos..pos + chunk], &input[1][pos..pos + chunk]];
                if !self.stereo_split_active {
                    self.inner.process_planar(
                        sub_in,
                        [
                            &mut self.i_l[pos..pos + chunk],
                            &mut self.i_r[pos..pos + chunk],
                        ],
                        [
                            &mut self.q_l[pos..pos + chunk],
                            &mut self.q_r[pos..pos + chunk],
                        ],
                    );
                } else {
                    self.inner.process_planar(
                        sub_in,
                        [&mut self.i_l[pos..pos + chunk], &mut scratch_ir[..chunk]],
                        [&mut self.q_l[pos..pos + chunk], &mut scratch_qr[..chunk]],
                    );
                    self.inner_r.process_planar(
                        sub_in,
                        [&mut scratch_il[..chunk], &mut self.i_r[pos..pos + chunk]],
                        [&mut scratch_ql[..chunk], &mut self.q_r[pos..pos + chunk]],
                    );
                    if self.reconverge_rem > 0 {
                        let xfade = chunk.min(self.reconverge_rem);
                        let mut rem_q = self.reconverge_rem;
                        let done = blend_stereo_reconverge(
                            &mut self.i_r[pos..pos + xfade],
                            &scratch_ir[..xfade],
                            &mut self.reconverge_rem,
                        );
                        let _ = blend_stereo_reconverge(
                            &mut self.q_r[pos..pos + xfade],
                            &scratch_qr[..xfade],
                            &mut rem_q,
                        );
                        if done {
                            if xfade < chunk {
                                self.i_r[pos + xfade..pos + chunk]
                                    .copy_from_slice(&scratch_ir[xfade..chunk]);
                                self.q_r[pos + xfade..pos + chunk]
                                    .copy_from_slice(&scratch_qr[xfade..chunk]);
                            }
                            self.stereo_split_active = false;
                            self.split_processed = false;
                        }
                    }
                }
                pos += chunk;
            }
        }
        if let Some([out_il, out_ir]) = ctx.output_audio(0) {
            let m = n.min(out_il.len()).min(out_ir.len());
            out_il[..m].copy_from_slice(&self.i_l[..m]);
            out_ir[..m].copy_from_slice(&self.i_r[..m]);
        }
        if let Some([out_ql, out_qr]) = ctx.output_audio(1) {
            let m = n.min(out_ql.len()).min(out_qr.len());
            out_ql[..m].copy_from_slice(&self.q_l[..m]);
            out_qr[..m].copy_from_slice(&self.q_r[..m]);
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

pub struct HilbertTransformFactory(CustomNodeSpec);

impl CustomNodeFactory for HilbertTransformFactory {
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
        Ok(Box::new(HilbertTransformNode {
            inner: crate::hilbert::HilbertTransform::new(sr),
            inner_r: crate::hilbert::HilbertTransform::new(sr),
            i_l: vec![0.0; cap],
            i_r: vec![0.0; cap],
            q_l: vec![0.0; cap],
            q_r: vec![0.0; cap],
            stereo_mask: 0,
            stereo_split_active: false,
            reconverge_rem: 0,
            split_processed: false,
        }))
    }
}

pub fn hilbert_transform_factory() -> HilbertTransformFactory {
    HilbertTransformFactory(CustomNodeSpec {
        type_id: "manifold/hilbert-transform".into(),
        display_name: "Hilbert Transform".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![
            CustomPortSpec::audio("inPhase"),
            CustomPortSpec::audio("quadrature"),
        ],
        parameters: vec![param(0, "phaseDeg", -180.0, 180.0, 0.0, false)],
    })
}

// ============================================================================
// 4. manifold/delay-tap
// ============================================================================

struct DelayTapNode {
    inner: crate::delay_tap::DelayTap,
    inner_r: crate::delay_tap::DelayTap,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
    stereo_mask: u32,
    stereo_split_active: bool,
    reconverge_rem: usize,
    split_processed: bool,
}

impl CustomNode for DelayTapNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let n = frames
            .min(input[0].len())
            .min(input[1].len())
            .min(self.scratch_l.len());
        if n == 0 {
            return;
        }
        if !self.stereo_split_active {
            self.inner.process_planar(
                [&input[0][..n], &input[1][..n]],
                [&mut self.scratch_l[..n], &mut self.scratch_r[..n]],
            );
        } else {
            self.split_processed = true;
            let mut tmp_l = [0.0_f32; 64];
            let mut tmp_r = [0.0_f32; 64];
            let mut pos = 0;
            while pos < n {
                let chunk = (n - pos).min(64);
                let sub_in = [&input[0][pos..pos + chunk], &input[1][pos..pos + chunk]];
                if !self.stereo_split_active {
                    self.inner.process_planar(
                        sub_in,
                        [
                            &mut self.scratch_l[pos..pos + chunk],
                            &mut self.scratch_r[pos..pos + chunk],
                        ],
                    );
                } else {
                    self.inner.process_planar(
                        sub_in,
                        [&mut self.scratch_l[pos..pos + chunk], &mut tmp_r[..chunk]],
                    );
                    self.inner_r.process_planar(
                        sub_in,
                        [&mut tmp_l[..chunk], &mut self.scratch_r[pos..pos + chunk]],
                    );
                    if self.reconverge_rem > 0 {
                        let xfade = chunk.min(self.reconverge_rem);
                        if blend_stereo_reconverge(
                            &mut self.scratch_r[pos..pos + xfade],
                            &tmp_r[..xfade],
                            &mut self.reconverge_rem,
                        ) {
                            if xfade < chunk {
                                self.scratch_r[pos + xfade..pos + chunk]
                                    .copy_from_slice(&tmp_r[xfade..chunk]);
                            }
                            self.stereo_split_active = false;
                            self.split_processed = false;
                        }
                    }
                }
                pos += chunk;
            }
        }
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            let m = n.min(out_l.len()).min(out_r.len());
            out_l[..m].copy_from_slice(&self.scratch_l[..m]);
            out_r[..m].copy_from_slice(&self.scratch_r[..m]);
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

    fn tail_samples(&self) -> Option<u32> {
        Some(self.inner.tail_samples().max(self.inner_r.tail_samples()))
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

pub struct DelayTapFactory(CustomNodeSpec);

impl CustomNodeFactory for DelayTapFactory {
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
        let max_ms = config.get_f32("maxDelayMs").unwrap_or(2000.0);
        let cap = max_frames.max(64);
        Ok(Box::new(DelayTapNode {
            inner: crate::delay_tap::DelayTap::new(sr, max_ms),
            inner_r: crate::delay_tap::DelayTap::new(sr, max_ms),
            scratch_l: vec![0.0; cap],
            scratch_r: vec![0.0; cap],
            stereo_mask: 0,
            stereo_split_active: false,
            reconverge_rem: 0,
            split_processed: false,
        }))
    }
}

pub fn delay_tap_factory() -> DelayTapFactory {
    let d = crate::delay_tap::DEFAULTS;
    DelayTapFactory(CustomNodeSpec {
        type_id: "manifold/delay-tap".into(),
        display_name: "Delay Tap".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "delayMs", 0.0, 4000.0, d[0], false),
            param(1, "mode", 0.0, 1.0, d[1], true),
            param(2, "smoothMs", 0.1, 200.0, d[2], false),
            param(3, "freeze", 0.0, 1.0, d[3], true),
            param(4, "mix", 0.0, 1.0, d[4], false),
        ],
    })
}

// ============================================================================
// 5. manifold/micro-looper
// ============================================================================

struct MicroLooperNode {
    inner: crate::micro_looper::MicroLooper,
    inner_r: crate::micro_looper::MicroLooper,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
    stereo_mask: u32,
    stereo_split_active: bool,
    reconverge_rem: usize,
    split_processed: bool,
}

impl CustomNode for MicroLooperNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let transport = ctx.transport();
        self.inner.apply_host_transport(transport);
        self.inner_r.apply_host_transport(transport);
        let frames = ctx.frames();
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let n = frames
            .min(input[0].len())
            .min(input[1].len())
            .min(self.scratch_l.len());
        if n == 0 {
            return;
        }
        if !self.stereo_split_active {
            self.inner.process_planar(
                [&input[0][..n], &input[1][..n]],
                [&mut self.scratch_l[..n], &mut self.scratch_r[..n]],
            );
        } else {
            self.split_processed = true;
            let mut tmp_l = [0.0_f32; 64];
            let mut tmp_r = [0.0_f32; 64];
            let mut pos = 0;
            while pos < n {
                let chunk = (n - pos).min(64);
                let sub_in = [&input[0][pos..pos + chunk], &input[1][pos..pos + chunk]];
                if !self.stereo_split_active {
                    self.inner.process_planar(
                        sub_in,
                        [
                            &mut self.scratch_l[pos..pos + chunk],
                            &mut self.scratch_r[pos..pos + chunk],
                        ],
                    );
                } else {
                    self.inner.process_planar(
                        sub_in,
                        [&mut self.scratch_l[pos..pos + chunk], &mut tmp_r[..chunk]],
                    );
                    self.inner_r.process_planar(
                        sub_in,
                        [&mut tmp_l[..chunk], &mut self.scratch_r[pos..pos + chunk]],
                    );
                    if self.reconverge_rem > 0 {
                        let xfade = chunk.min(self.reconverge_rem);
                        if blend_stereo_reconverge(
                            &mut self.scratch_r[pos..pos + xfade],
                            &tmp_r[..xfade],
                            &mut self.reconverge_rem,
                        ) {
                            if xfade < chunk {
                                self.scratch_r[pos + xfade..pos + chunk]
                                    .copy_from_slice(&tmp_r[xfade..chunk]);
                            }
                            self.stereo_split_active = false;
                            self.split_processed = false;
                        }
                    }
                }
                pos += chunk;
            }
        }
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            let m = n.min(out_l.len()).min(out_r.len());
            out_l[..m].copy_from_slice(&self.scratch_l[..m]);
            out_r[..m].copy_from_slice(&self.scratch_r[..m]);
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

pub struct MicroLooperFactory(CustomNodeSpec);

impl CustomNodeFactory for MicroLooperFactory {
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
        let cap = max_frames.max(64);
        let max_loop_seconds = config
            .get_f32("maxLoopSeconds")
            .unwrap_or(crate::micro_looper::DEFAULT_MAX_LOOP_SEC as f32);
        Ok(Box::new(MicroLooperNode {
            inner: crate::micro_looper::MicroLooper::with_max_loop_seconds(sr, max_loop_seconds),
            inner_r: crate::micro_looper::MicroLooper::with_max_loop_seconds(sr, max_loop_seconds),
            scratch_l: vec![0.0; cap],
            scratch_r: vec![0.0; cap],
            stereo_mask: 0,
            stereo_split_active: false,
            reconverge_rem: 0,
            split_processed: false,
        }))
    }
}

pub fn micro_looper_factory() -> MicroLooperFactory {
    let d = crate::micro_looper::DEFAULTS;
    MicroLooperFactory(CustomNodeSpec {
        type_id: "manifold/micro-looper".into(),
        display_name: "Micro Looper".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "loopMs", 1.0, 4000.0, d[0], false),
            param(1, "speed", -2.0, 4.0, d[1], false),
            param(2, "freeze", 0.0, 1.0, d[2], true),
            param(3, "crossfade", 0.02, 0.5, d[3], false),
            param(4, "mix", 0.0, 1.0, d[4], false),
            param(5, "tempoSync", 0.0, 1.0, d[5], true),
            param(6, "division", 0.0, 7.0, d[6], true),
            param(7, "bpm", 20.0, 300.0, d[7], false),
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use manifold_node::{MAX_CUSTOM_PORTS, SignalKind};

    fn run_stereo_1out(
        node: &mut dyn CustomNode,
        sr: f32,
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
            frames, sr, frames, 1, in_sigs, in_ls, in_rs, 1, out_sigs, out_l, out_r, &mut extra,
        );
        node.process(&mut ctx);
    }

    fn run_stereo_2out(
        node: &mut dyn CustomNode,
        sr: f32,
        in_l: &[f32],
        in_r: &[f32],
        out0_l: &mut [f32],
        out0_r: &mut [f32],
        out1_buf: &mut [f32],
    ) {
        let frames = in_l.len();
        let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let in_ls = [in_l; MAX_CUSTOM_PORTS];
        let in_rs = [in_r; MAX_CUSTOM_PORTS];
        let mut extra = vec![vec![0.0_f32; frames * 2]];
        let mut ctx = CustomProcessCtx::new(
            frames, sr, frames, 1, in_sigs, in_ls, in_rs, 2, out_sigs, out0_l, out0_r, &mut extra,
        );
        node.process(&mut ctx);
        out1_buf.copy_from_slice(&extra[0][..out1_buf.len()]);
    }

    #[test]
    fn biquad_and_hilbert_stereo_split_and_reconverge_stay_click_free() {
        let sr = 48_000.0;
        let frames = 128;
        let inp = vec![0.25_f32; frames];

        let mut bq = biquad_factory()
            .prepare(&CustomNodeConfig::default(), sr, frames)
            .expect("biquad prepare");
        bq.set_parameter(0, 0.0); // Lowpass
        bq.set_parameter(1, 500.0);
        bq.set_parameter(2, 0.707);

        let mut out_l = vec![0.0_f32; frames];
        let mut out_r = vec![0.0_f32; frames];
        for _ in 0..8 {
            run_stereo_1out(bq.as_mut(), sr, &inp, &inp, &mut out_l, &mut out_r);
        }
        bq.set_parameter_stereo(1, 500.0, 1800.0);
        for _ in 0..4 {
            run_stereo_1out(bq.as_mut(), sr, &inp, &inp, &mut out_l, &mut out_r);
        }
        bq.set_parameter_stereo(1, 500.0, 500.0);
        run_stereo_1out(bq.as_mut(), sr, &inp, &inp, &mut out_l, &mut out_r);
        let first_step = (out_l[0] - out_r[0]).abs();
        assert!(
            first_step < 1e-2,
            "biquad reconvergence must not jump to zero on sample 0 (step={first_step})"
        );
        for _ in 0..32 {
            run_stereo_1out(bq.as_mut(), sr, &inp, &inp, &mut out_l, &mut out_r);
        }
        let max_lr = out_l
            .iter()
            .zip(&out_r)
            .fold(0.0_f32, |m, (&a, &b)| m.max((a - b).abs()));
        assert!(
            max_lr < 1e-4,
            "biquad must reconverge tightly after smoothing settles (max |L-R|={max_lr})"
        );

        let mut ht = hilbert_transform_factory()
            .prepare(&CustomNodeConfig::default(), sr, frames)
            .expect("hilbert prepare");
        let mut il = vec![0.0_f32; frames];
        let mut ir = vec![0.0_f32; frames];
        let mut q_buf = vec![0.0_f32; frames * 2];
        let tone: Vec<f32> = (0..frames)
            .map(|i| (std::f32::consts::TAU * 440.0 * i as f32 / sr).sin())
            .collect();
        ht.set_parameter_stereo(0, 0.0, 180.0);
        for _ in 0..32 {
            run_stereo_2out(ht.as_mut(), sr, &tone, &tone, &mut il, &mut ir, &mut q_buf);
        }
        let sum_peak = il
            .iter()
            .zip(&ir)
            .fold(0.0_f32, |m, (&a, &b)| m.max((a + b).abs()));
        assert!(
            sum_peak < 1e-2,
            "hilbert stereo 0/180 phase split must invert R relative to L (sum_peak={sum_peak})"
        );
    }

    #[test]
    fn gain_computer_node_outputs_calibrated_linear_and_db_ports() {
        let factory = gain_computer_factory();
        let spec = factory.spec();
        assert_eq!(spec.outputs.len(), 2);
        assert_eq!(spec.outputs[0], CustomPortSpec::control("gain"));
        assert_eq!(spec.outputs[1], CustomPortSpec::control("gainDb"));
        let floor_param = spec.parameter_by_id(7).expect("floorDb param");
        assert_eq!(floor_param.name, "floorDb");
        assert_eq!(floor_param.label, "Floor");
        assert_eq!(floor_param.unit, "dB");
        assert_eq!(floor_param.min, -120.0);
        assert_eq!(floor_param.max, 0.0);
        assert_eq!(floor_param.default, -115.0);
        assert!(!floor_param.discrete);

        let frames = 128; // > CHUNK (64) to exercise chunked stack buffering
        let mut node = factory
            .prepare(&CustomNodeConfig::default(), 48_000.0, frames)
            .expect("gain-computer prepare");
        assert!(node.set_parameter(crate::gain_computer::PARAM_MODE, 0.0)); // DownwardComp
        assert!(node.set_parameter(crate::gain_computer::PARAM_THRESHOLD_DB, -20.0));
        assert!(node.set_parameter(crate::gain_computer::PARAM_RATIO, 4.0));
        assert!(node.set_parameter(crate::gain_computer::PARAM_KNEE_DB, 0.0));
        assert!(node.set_parameter(crate::gain_computer::PARAM_MAKEUP_DB, 3.0));

        let level_in: Vec<f32> = (0..frames)
            .map(|i| {
                let db = if i < 64 { -8.0 } else { -24.0 };
                10.0_f32.powf(db / 20.0)
            })
            .collect();
        let empty = vec![0.0_f32; frames];
        let mut in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        in_sigs[0] = SignalKind::Control;
        let mut out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        out_sigs[0] = SignalKind::Control;
        out_sigs[1] = SignalKind::Control;
        let in_ls = [level_in.as_slice(); MAX_CUSTOM_PORTS];
        let in_rs = [empty.as_slice(); MAX_CUSTOM_PORTS];
        let mut out_gain = vec![0.0_f32; frames];
        let mut out_unused_r = vec![0.0_f32; frames];
        let mut extra = vec![vec![0.0_f32; frames]];
        let mut ctx = CustomProcessCtx::new(
            frames,
            48_000.0,
            frames,
            1,
            in_sigs,
            in_ls,
            in_rs,
            2,
            out_sigs,
            &mut out_gain,
            &mut out_unused_r,
            &mut extra,
        );
        node.process(&mut ctx);

        let out_db = &extra[0];
        // First 64 frames: -8 dBFS (+12 dB over -20 at 4:1 => -9 dB GR) + 3 dB makeup = -6 dB
        assert!((out_db[0] - (-6.0)).abs() < 1e-3, "got {}", out_db[0]);
        assert!((out_db[63] - (-6.0)).abs() < 1e-3, "got {}", out_db[63]);
        // Second 64 frames: -24 dBFS (below -20 => 0 dB GR) + 3 dB makeup = +3 dB
        assert!((out_db[64] - 3.0).abs() < 1e-3, "got {}", out_db[64]);
        assert!((out_db[127] - 3.0).abs() < 1e-3, "got {}", out_db[127]);

        for (&g, &db) in out_gain.iter().zip(out_db.iter()) {
            let from_lin = 20.0 * f64::from(g).log10();
            assert!(
                (from_lin - f64::from(db)).abs() < 1e-4,
                "port mismatch: gain={g} (={from_lin} dB) vs gainDb={db}"
            );
        }
    }

    #[test]
    fn pc059a_atomic_stereo_nodes_clear_stereo_split_active_on_mono_return() {
        let sr = 48_000.0;
        let tone: Vec<f32> = (0..128)
            .map(|i| 0.35 * (std::f32::consts::TAU * 440.0 * i as f32 / sr).sin())
            .collect();
        let mut out_l = [0.0_f32; 128];
        let mut out_r = [0.0_f32; 128];
        let mut extra = vec![vec![0.0_f32; 256]];
        let run = |node: &mut dyn CustomNode,
                   out_ports: usize,
                   ol: &mut [f32],
                   or: &mut [f32],
                   ex: &mut Vec<Vec<f32>>| {
            let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
            let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
            let mut ctx = CustomProcessCtx::new(
                128,
                sr,
                128,
                1,
                in_sigs,
                [&tone[..]; MAX_CUSTOM_PORTS],
                [&tone[..]; MAX_CUSTOM_PORTS],
                out_ports,
                out_sigs,
                ol,
                or,
                ex,
            );
            node.process(&mut ctx);
        };

        // 1) BiquadNode
        let mut bq = biquad_factory()
            .prepare(&CustomNodeConfig::default(), sr, 128)
            .unwrap();
        assert!(bq.set_parameter_stereo(1, 300.0, 4000.0));
        for _ in 0..4 {
            run(bq.as_mut(), 1, &mut out_l, &mut out_r, &mut extra);
        }
        assert!(
            bq.as_any_mut()
                .unwrap()
                .downcast_mut::<BiquadNode>()
                .unwrap()
                .stereo_split_active
        );
        assert!(bq.set_parameter(1, 1200.0));
        run(bq.as_mut(), 1, &mut out_l, &mut out_r, &mut extra);
        let bq_c = bq
            .as_any_mut()
            .unwrap()
            .downcast_mut::<BiquadNode>()
            .unwrap();
        assert_eq!(bq_c.stereo_mask, 0);
        assert!(
            !bq_c.stereo_split_active,
            "PC-059a: BiquadNode leaked stereo_split_active"
        );

        // 2) HilbertTransformNode
        let mut ht = hilbert_transform_factory()
            .prepare(&CustomNodeConfig::default(), sr, 128)
            .unwrap();
        assert!(ht.set_parameter_stereo(0, -45.0, 90.0));
        for _ in 0..4 {
            run(ht.as_mut(), 2, &mut out_l, &mut out_r, &mut extra);
        }
        assert!(
            ht.as_any_mut()
                .unwrap()
                .downcast_mut::<HilbertTransformNode>()
                .unwrap()
                .stereo_split_active
        );
        assert!(ht.set_parameter(0, 0.0));
        run(ht.as_mut(), 2, &mut out_l, &mut out_r, &mut extra);
        let ht_c = ht
            .as_any_mut()
            .unwrap()
            .downcast_mut::<HilbertTransformNode>()
            .unwrap();
        assert_eq!(ht_c.stereo_mask, 0);
        assert!(
            !ht_c.stereo_split_active,
            "PC-059a: HilbertTransformNode leaked stereo_split_active"
        );

        // 3) DelayTapNode
        let mut dt = delay_tap_factory()
            .prepare(&CustomNodeConfig::default(), sr, 128)
            .unwrap();
        assert!(dt.set_parameter_stereo(0, 5.0, 25.0));
        for _ in 0..4 {
            run(dt.as_mut(), 1, &mut out_l, &mut out_r, &mut extra);
        }
        assert!(
            dt.as_any_mut()
                .unwrap()
                .downcast_mut::<DelayTapNode>()
                .unwrap()
                .stereo_split_active
        );
        assert!(dt.set_parameter(0, 10.0));
        run(dt.as_mut(), 1, &mut out_l, &mut out_r, &mut extra);
        let dt_c = dt
            .as_any_mut()
            .unwrap()
            .downcast_mut::<DelayTapNode>()
            .unwrap();
        assert_eq!(dt_c.stereo_mask, 0);
        assert!(
            !dt_c.stereo_split_active,
            "PC-059a: DelayTapNode leaked stereo_split_active"
        );

        // 4) MicroLooperNode
        let mut ml = micro_looper_factory()
            .prepare(&CustomNodeConfig::default(), sr, 128)
            .unwrap();
        assert!(ml.set_parameter_stereo(4, 0.1, 0.9));
        for _ in 0..4 {
            run(ml.as_mut(), 1, &mut out_l, &mut out_r, &mut extra);
        }
        assert!(
            ml.as_any_mut()
                .unwrap()
                .downcast_mut::<MicroLooperNode>()
                .unwrap()
                .stereo_split_active
        );
        assert!(ml.set_parameter(4, 0.5));
        run(ml.as_mut(), 1, &mut out_l, &mut out_r, &mut extra);
        let ml_c = ml
            .as_any_mut()
            .unwrap()
            .downcast_mut::<MicroLooperNode>()
            .unwrap();
        assert_eq!(ml_c.stereo_mask, 0);
        assert!(
            !ml_c.stereo_split_active,
            "PC-059a: MicroLooperNode leaked stereo_split_active"
        );
    }
}
