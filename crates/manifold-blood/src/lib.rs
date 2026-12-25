//! Pure-MIT opt-in adapter bridging Blood-compiled DSP packs into Manifold's
//! `manifold-node-v1` (`CustomNode` + `CustomNodeFactory`) port, plus a
//! deterministic Rust-vs-Blood equivalence oracle and per-target promotion gate.
//!
//! A single `.blood` DSP package compiles with zero source changes to:
//! - `wasm32-unknown-unknown` (`--emit cdylib`) for `manifold.wasm`,
//! - Native shared library (`--emit cdylib`) loaded dynamically via [`BloodDynamicPack`],
//! - Native static library (`--emit staticlib --rt-prefix <name>`) registered via
//!   [`register_static_blood_pack`].
//!
//! Neither `manifold-core` nor `manifold-native` depends on `manifold-blood`.

pub mod abi;
pub mod adapter;
pub mod dynamic;
#[cfg(feature = "lowerer")]
pub mod lowerer;
pub mod oracle;
pub mod pack_loader;
pub mod promotion;

use manifold_node::custom_node::NodeRegistry;

pub use abi::{
    BloodLoadError, BloodNodeHandle, BloodNodeManifestEntry, BloodNodeVtable, parse_manifest_specs,
};
pub use adapter::{BloodNodeAdapter, BloodNodeFactory};
pub use dynamic::{BloodDynamicPack, BloodLibraryHandle};
#[cfg(feature = "lowerer")]
pub use lowerer::{
    CtorArgBinding, LowerBufferedOutputsSpec, LowerCommandSpec, LowerConfig, LowerError,
    LowerMeterSpec, LowerPartialResourceSpec, LowerPartialsInputHook, LowerPostCtor,
    LowerResourceSpec, LowerStereoPcmResourceSpec, LowerTailSpec, LoweredBloodPackage,
    lower_rust_dsp_to_blood, lower_rust_dsp_to_blood_oversampled,
};
pub use oracle::{
    AbbaTiming, OracleReport, OracleThresholds, ScenarioResult, evaluate_equivalence,
};
pub use pack_loader::{BloodPromotionPack, SkipReason, SkippedPromotionEntry};
pub use promotion::{
    BackendDecision, DeploymentTarget, EvaluatedCandidate, PromotionEntry, PromotionManifest,
    decide_promotion, evaluate_candidate, register_promoted_blood_factory,
    spec_capabilities_fingerprint,
};

/// Register every node exported by a dynamically loaded [`BloodDynamicPack`] into `registry`.
pub fn register_dynamic_blood_pack(
    registry: &mut NodeRegistry,
    pack: &BloodDynamicPack,
) -> Result<Vec<BloodNodeManifestEntry>, BloodLoadError> {
    let mut registered = Vec::with_capacity(pack.entries().len());
    for entry in pack.entries() {
        pack.vtable().validate_spec(&entry.spec)?;
        let factory = BloodNodeFactory::from_dynamic(
            entry.spec.clone(),
            entry.capabilities,
            entry.always_active,
            pack.vtable(),
            pack.library(),
        );
        registry.register(factory).map_err(|err| {
            BloodLoadError::InvalidManifest(format!(
                "failed to register `{}`: {err:?}",
                entry.spec.type_id
            ))
        })?;
        registered.push(entry.clone());
    }
    Ok(registered)
}

/// Register every node exported by a statically linked Blood `manifold-node-v1` vtable.
///
/// # Safety
/// Every function pointer in `vtable` must remain valid for `'static` and obey the
/// `manifold-node-v1` C ABI contract.
pub unsafe fn register_static_blood_pack(
    registry: &mut NodeRegistry,
    vtable: BloodNodeVtable,
) -> Result<Vec<BloodNodeManifestEntry>, BloodLoadError> {
    let entries = unsafe { vtable.read_manifest()? };
    for entry in &entries {
        let factory = unsafe {
            BloodNodeFactory::from_static(entry.spec.clone(), entry.capabilities, vtable)
        };
        registry.register(factory).map_err(|err| {
            BloodLoadError::InvalidManifest(format!(
                "failed to register `{}`: {err:?}",
                entry.spec.type_id
            ))
        })?;
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    #[cfg(unix)]
    use std::sync::Arc;

    use manifold_core::graph::{Connection, GraphDescription, NodeKind, NodeSpec};
    use manifold_node::custom_node::{
        CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
        CustomPortSpec, CustomProcessCtx, MAX_CUSTOM_PORTS, NodeCapabilities, NodeRegistry,
    };
    use manifold_node::events::EventKind;
    use manifold_node::node_abi::{MIDI_OUT_WORDS_PER_EVENT, NODE_ABI_VERSION, encode_event};
    use manifold_node::{FOA_CHANNELS, GraphError, PARTIALS_BLOCK_FLOATS, SignalKind};

    use super::*;

    fn workspace_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root")
            .to_path_buf()
    }

    struct RefGainNode {
        gain: f32,
        buggy_gain_scale: f32,
        accept_invalid: bool,
        forget_reset: bool,
        last_sample: f32,
        peak: f32,
    }

    impl CustomNode for RefGainNode {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            let frames = ctx.frames();
            let Some([in_l, in_r]) = ctx.input_audio(0) else {
                return;
            };
            let Some([out_l, out_r]) = ctx.output_audio(0) else {
                return;
            };
            let g = self.gain * self.buggy_gain_scale;
            let mut peak = 0.0_f32;
            for i in 0..frames {
                let l = in_l[i] * g + self.last_sample * 0.1;
                let r = in_r[i] * g;
                self.last_sample = in_l[i];
                out_l[i] = l;
                out_r[i] = r;
                peak = peak.max(l.abs()).max(r.abs());
            }
            self.peak = peak;
        }

        fn set_parameter(&mut self, id: u32, value: f32) -> bool {
            if id != 0 {
                return false;
            }
            if !self.accept_invalid && (!value.is_finite() || !(0.0..=2.0).contains(&value)) {
                return false;
            }
            self.gain = value;
            true
        }

        fn parameter_target(&self, id: u32) -> Option<f32> {
            (id == 0).then_some(self.gain)
        }

        fn meter(&self, band: usize) -> Option<f32> {
            (band == 0).then_some(self.peak)
        }

        fn reset(&mut self) {
            if !self.forget_reset {
                self.last_sample = 0.0;
                self.peak = 0.0;
            }
        }
    }

    struct RefGainFactory {
        spec: CustomNodeSpec,
        buggy_gain_scale: f32,
        accept_invalid: bool,
        forget_reset: bool,
    }

    impl RefGainFactory {
        fn clean() -> Self {
            Self {
                spec: CustomNodeSpec {
                    type_id: "test/gain".into(),
                    display_name: "Gain".into(),
                    version: "0.1.0".into(),
                    inputs: vec![CustomPortSpec::audio("in")],
                    outputs: vec![CustomPortSpec::audio("out")],
                    parameters: vec![CustomParamSpec::float(
                        0, "gain", "Gain", 0.0, 2.0, 1.0, "x",
                    )],
                },
                buggy_gain_scale: 1.0,
                accept_invalid: false,
                forget_reset: false,
            }
        }

        fn clean_with_spec(spec: CustomNodeSpec) -> Self {
            Self {
                spec,
                buggy_gain_scale: 1.0,
                accept_invalid: false,
                forget_reset: false,
            }
        }
    }

    impl CustomNodeFactory for RefGainFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.spec
        }

        fn prepare(
            &self,
            config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            let gain = config.get_f32("gain").unwrap_or(1.0).clamp(0.0, 2.0);
            Ok(Box::new(RefGainNode {
                gain,
                buggy_gain_scale: self.buggy_gain_scale,
                accept_invalid: self.accept_invalid,
                forget_reset: self.forget_reset,
                last_sample: 0.0,
                peak: 0.0,
            }))
        }
    }

    // Multi-port test node (2 audio inputs, 2 audio outputs) to verify oracle catches
    // swapped inputs and broken secondary outputs.
    struct DualPortNode {
        swap_inputs: bool,
        corrupt_second_output: bool,
    }

    impl CustomNode for DualPortNode {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            let frames = ctx.frames();
            let in0 = ctx.input_audio(0);
            let in1 = ctx.input_audio(1);
            let (a, b) = if self.swap_inputs {
                (in1, in0)
            } else {
                (in0, in1)
            };
            if let Some([out0_l, out0_r]) = ctx.output_audio(0) {
                for i in 0..frames {
                    let (al, ar) = a.map_or((0.0, 0.0), |[l, r]| (l[i], r[i]));
                    let (bl, br) = b.map_or((0.0, 0.0), |[l, r]| (l[i], r[i]));
                    out0_l[i] = al * 0.7 + bl * 0.3;
                    out0_r[i] = ar * 0.7 + br * 0.3;
                }
            }
            if let Some([out1_l, out1_r]) = ctx.output_audio(1) {
                for i in 0..frames {
                    let (al, ar) = a.map_or((0.0, 0.0), |[l, r]| (l[i], r[i]));
                    let (bl, br) = b.map_or((0.0, 0.0), |[l, r]| (l[i], r[i]));
                    if self.corrupt_second_output {
                        out1_l[i] = 0.0;
                        out1_r[i] = 0.0;
                    } else {
                        out1_l[i] = bl - al * 0.25;
                        out1_r[i] = br - ar * 0.25;
                    }
                }
            }
        }

        fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
            false
        }

        fn parameter_target(&self, _id: u32) -> Option<f32> {
            None
        }
    }

    struct DualPortFactory {
        spec: CustomNodeSpec,
        swap_inputs: bool,
        corrupt_second_output: bool,
    }

    impl DualPortFactory {
        fn new(swap_inputs: bool, corrupt_second_output: bool) -> Self {
            Self {
                spec: CustomNodeSpec {
                    type_id: "test/dual-port".into(),
                    display_name: "Dual Port".into(),
                    version: "0.1.0".into(),
                    inputs: vec![
                        CustomPortSpec::audio("in"),
                        CustomPortSpec::audio("sidechain"),
                    ],
                    outputs: vec![CustomPortSpec::audio("out"), CustomPortSpec::audio("aux")],
                    parameters: vec![],
                },
                swap_inputs,
                corrupt_second_output,
            }
        }
    }

    impl CustomNodeFactory for DualPortFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.spec
        }

        fn prepare(
            &self,
            _config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(DualPortNode {
                swap_inputs: self.swap_inputs,
                corrupt_second_output: self.corrupt_second_output,
            }))
        }
    }

    #[test]
    fn manifest_parser_validates_blood_tape_saturator_schema() {
        let json = r#"{
            "schemaVersion": 1,
            "nodes": [{
                "schemaVersion": 1,
                "typeId": "shamanic/tape-saturator",
                "displayName": "Tape Saturator",
                "version": "0.1.0",
                "supportsAtomicParameterCommit": true,
                "inputs": [{"name": "in", "signal": "audio"}],
                "outputs": [{"name": "out", "signal": "audio"}],
                "parameters": [
                    {"id": 0, "name": "drive", "label": "Drive", "unit": "x", "min": 0.5, "max": 12.0, "default": 2.0, "discrete": false}
                ]
            }]
        }"#;
        let entries = parse_manifest_specs(json).expect("valid manifest");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].spec.type_id, "shamanic/tape-saturator");
        assert!(entries[0].capabilities.supports_atomic_parameter_commit);
    }

    #[test]
    fn oracle_catches_drift_invalid_params_and_broken_reset_and_keeps_rust() {
        let reference = RefGainFactory::clean();
        let thresholds = OracleThresholds {
            abba_blocks: 0,
            ..OracleThresholds::parity_only()
        };

        // 1. Clean twin passes and promotes ONLY for the current host target (fails closed on
        //    Windows, Unknown, and mismatched targets).
        let clean = RefGainFactory::clean();
        let host_target = DeploymentTarget::current_host();
        let host_report = evaluate_equivalence(&reference, &clean, 48_000.0, thresholds);
        assert!(
            host_report.passed,
            "clean twin failed: {}",
            host_report.summary_reason
        );
        if host_target.blood_supported() {
            assert!(decide_promotion(host_target, &host_report).is_blood());
        }
        // Cross-target report binding: a host report CANNOT promote another target!
        let other_target = if host_target == DeploymentTarget::LinuxX86_64 {
            DeploymentTarget::MacosAarch64
        } else {
            DeploymentTarget::LinuxX86_64
        };
        assert!(!decide_promotion(other_target, &host_report).is_blood());
        assert!(!decide_promotion(DeploymentTarget::WindowsX86_64, &host_report).is_blood());
        assert!(!decide_promotion(DeploymentTarget::Unknown, &host_report).is_blood());
        assert!(!DeploymentTarget::Unknown.blood_supported());

        // Non-transferable decision binding (P1 #3):
        // (a) Opaque `EvaluatedCandidate<B>` owns the exact evaluated candidate instance through
        //     registration — impossible to substitute a drifted `RefGainFactory { buggy_gain_scale: 1.02 }`.
        // (b) Tampering with public fields on `OracleReport` (`report.passed = true`) fails closed.
        // (c) `register_promoted_blood_factory` rejects decisions lacking a verifiable BloodArtifactIdentity.
        if host_target.blood_supported() {
            let evaluated_clean =
                evaluate_candidate(&reference, RefGainFactory::clean(), 48_000.0, thresholds);
            assert!(evaluated_clean.decision().is_blood());
            let mut reg_eval = NodeRegistry::new();
            assert_eq!(
                evaluated_clean
                    .register_into(&mut reg_eval, RefGainFactory::clean())
                    .expect("register owned clean candidate"),
                "blood"
            );

            let mut drifted_cand = RefGainFactory::clean();
            drifted_cand.buggy_gain_scale = 1.02;
            let evaluated_drifted =
                evaluate_candidate(&reference, drifted_cand, 48_000.0, thresholds);
            assert!(!evaluated_drifted.decision().is_blood());
            // Tampering with `OracleReport.passed` after a failed evaluation MUST fail closed!
            let mut tampered_report = evaluated_drifted.report().clone();
            assert!(!tampered_report.passed);
            tampered_report.passed = true;
            assert!(
                !decide_promotion(host_target, &tampered_report).is_blood(),
                "tampered OracleReport.passed must fail closed"
            );
            let mut reg_drift = NodeRegistry::new();
            assert_eq!(
                evaluated_drifted
                    .register_into(&mut reg_drift, RefGainFactory::clean())
                    .expect("drifted candidate falls back to rust"),
                "rust"
            );
        }

        // 2. Missing timing evidence MUST fail closed when min_speedup > 0.0!
        let missing_timing_report = evaluate_equivalence(
            &reference,
            &clean,
            48_000.0,
            OracleThresholds {
                abba_blocks: 0,
                min_speedup: 0.95,
                ..OracleThresholds::default()
            },
        );
        assert!(missing_timing_report.parity_passed);
        assert!(!missing_timing_report.speed_passed);
        assert!(!missing_timing_report.passed);

        // 3. 2% gain error fails audio parity and falls back to Rust.
        let mut drifted = RefGainFactory::clean();
        drifted.buggy_gain_scale = 1.02;
        let drift_report = evaluate_equivalence(&reference, &drifted, 48_000.0, thresholds);
        assert!(!drift_report.passed);
        assert!(!drift_report.parity_passed);
        let decision = decide_promotion(host_target, &drift_report);
        assert!(!decision.is_blood());

        // 4. Accepting NaN/out-of-range params fails invalid_param_rejection.
        let mut bad_params = RefGainFactory::clean();
        bad_params.accept_invalid = true;
        let param_report = evaluate_equivalence(&reference, &bad_params, 48_000.0, thresholds);
        assert!(!param_report.passed);
        assert!(
            param_report
                .scenarios
                .iter()
                .any(|s| s.name == "invalid_param_rejection" && !s.passed)
        );

        // 5. Forgetting to clear filter/meter state on reset() fails reset_determinism.
        let mut bad_reset = RefGainFactory::clean();
        bad_reset.forget_reset = true;
        let reset_report = evaluate_equivalence(&reference, &bad_reset, 48_000.0, thresholds);
        assert!(!reset_report.passed);
        assert!(
            reset_report
                .scenarios
                .iter()
                .any(|s| s.name == "reset_determinism" && !s.passed)
        );
    }

    #[test]
    fn oracle_catches_swapped_inputs_broken_secondary_output_and_untested_midi() {
        let thresholds = OracleThresholds {
            abba_blocks: 0,
            ..OracleThresholds::parity_only()
        };

        let ref_dual = DualPortFactory::new(false, false);
        let clean_dual = DualPortFactory::new(false, false);
        let ok = evaluate_equivalence(&ref_dual, &clean_dual, 48_000.0, thresholds);
        assert!(ok.passed, "clean dual-port failed: {}", ok.summary_reason);

        // Swapped input ports must fail because port 0 and port 1 receive distinct signals.
        let swapped = DualPortFactory::new(true, false);
        let swap_report = evaluate_equivalence(&ref_dual, &swapped, 48_000.0, thresholds);
        assert!(!swap_report.passed, "swapped-input candidate should fail");

        // Broken secondary output port must fail because extra_outputs are backed and compared.
        let broken_aux = DualPortFactory::new(false, true);
        let aux_report = evaluate_equivalence(&ref_dual, &broken_aux, 48_000.0, thresholds);
        assert!(
            !aux_report.passed,
            "broken secondary output candidate should fail"
        );

        // Node exceeding MAX_CUSTOM_PORTS must fail closed (`port_signal_coverage`).
        struct TooManyPortsFactory(CustomNodeSpec);
        impl CustomNodeFactory for TooManyPortsFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _c: &CustomNodeConfig,
                _sr: f32,
                _mf: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Err(GraphError::InvalidPreparation)
            }
        }
        let oversized_spec = CustomNodeSpec {
            type_id: "test/oversized".into(),
            display_name: "Oversized".into(),
            version: "0.1.0".into(),
            inputs: (0..(manifold_node::custom_node::MAX_CUSTOM_PORTS + 1))
                .map(|i| CustomPortSpec::audio(format!("in_{i}")))
                .collect(),
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        };
        let of = TooManyPortsFactory(oversized_spec);
        let over_report = evaluate_equivalence(&of, &of, 48_000.0, thresholds);
        assert!(!over_report.passed);
        assert!(
            over_report
                .scenarios
                .iter()
                .any(|s| s.name == "port_signal_coverage" && !s.passed)
        );

        // Full 5-signal oracle coverage: Ambisonics (FOA 4-plane), Partials (131 floats), and MIDI!
        struct FoaNode {
            swap_yz: bool,
        }
        impl CustomNode for FoaNode {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let f = ctx.frames();
                let Some([iw, iy, iz, ix]) = ctx.input_ambisonics(0) else {
                    return;
                };
                let Some([ow, oy, oz, ox]) = ctx.output_ambisonics(0) else {
                    return;
                };
                ow[..f].copy_from_slice(&iw[..f]);
                if self.swap_yz {
                    oy[..f].copy_from_slice(&iz[..f]);
                    oz[..f].copy_from_slice(&iy[..f]);
                } else {
                    oy[..f].copy_from_slice(&iy[..f]);
                    oz[..f].copy_from_slice(&iz[..f]);
                }
                ox[..f].copy_from_slice(&ix[..f]);
            }
            fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
                false
            }
            fn parameter_target(&self, _id: u32) -> Option<f32> {
                None
            }
        }
        struct FoaFactory {
            spec: CustomNodeSpec,
            swap_yz: bool,
        }
        impl CustomNodeFactory for FoaFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.spec
            }
            fn prepare(
                &self,
                _c: &CustomNodeConfig,
                _sr: f32,
                _mf: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(FoaNode {
                    swap_yz: self.swap_yz,
                }))
            }
        }
        let foa_spec = CustomNodeSpec {
            type_id: "test/foa-rot".into(),
            display_name: "FOA Rot".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::ambisonics("foa_in")],
            outputs: vec![CustomPortSpec::ambisonics("foa_out")],
            parameters: vec![],
        };
        let foa_ref = FoaFactory {
            spec: foa_spec.clone(),
            swap_yz: false,
        };
        let foa_ok = evaluate_equivalence(&foa_ref, &foa_ref, 48_000.0, thresholds);
        assert!(
            foa_ok.passed,
            "FOA clean oracle failed: {}",
            foa_ok.summary_reason
        );
        let foa_bad = FoaFactory {
            spec: foa_spec,
            swap_yz: true,
        };
        let foa_fail = evaluate_equivalence(&foa_ref, &foa_bad, 48_000.0, thresholds);
        assert!(!foa_fail.passed, "FOA Y/Z swap must fail oracle");

        struct PartialsNode {
            skew: f32,
        }
        impl CustomNode for PartialsNode {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let Some(inp) = ctx.input_partials(0) else {
                    return;
                };
                let Some(out) = ctx.output_partials(0) else {
                    return;
                };
                let n = inp.len().min(out.len());
                out[..n].copy_from_slice(&inp[..n]);
                if n > 4 {
                    out[4] *= 1.0 + self.skew;
                }
            }
            fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
                false
            }
            fn parameter_target(&self, _id: u32) -> Option<f32> {
                None
            }
        }
        struct PartialsFactory {
            spec: CustomNodeSpec,
            skew: f32,
        }
        impl CustomNodeFactory for PartialsFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.spec
            }
            fn prepare(
                &self,
                _c: &CustomNodeConfig,
                _sr: f32,
                _mf: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(PartialsNode { skew: self.skew }))
            }
        }
        let partials_spec = CustomNodeSpec {
            type_id: "test/partials-thru".into(),
            display_name: "Partials Thru".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::partials("p_in")],
            outputs: vec![CustomPortSpec::partials("p_out")],
            parameters: vec![],
        };
        let p_ref = PartialsFactory {
            spec: partials_spec.clone(),
            skew: 0.0,
        };
        let p_ok = evaluate_equivalence(&p_ref, &p_ref, 48_000.0, thresholds);
        assert!(
            p_ok.passed,
            "Partials clean oracle failed: {}",
            p_ok.summary_reason
        );
        let p_bad = PartialsFactory {
            spec: partials_spec,
            skew: 0.15,
        };
        let p_fail = evaluate_equivalence(&p_ref, &p_bad, 48_000.0, thresholds);
        assert!(!p_fail.passed, "Partials skew must fail oracle");

        struct MidiEchoNode {
            drop_panic: bool,
            queue: Vec<(usize, manifold_node::events::EventKind)>,
        }
        impl CustomNode for MidiEchoNode {
            fn process(&mut self, _ctx: &mut CustomProcessCtx<'_>) {}
            fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
                false
            }
            fn parameter_target(&self, _id: u32) -> Option<f32> {
                None
            }
            fn send_event(&mut self, event: manifold_node::events::EventKind) {
                if self.drop_panic && matches!(event, manifold_node::events::EventKind::Panic) {
                    return;
                }
                self.queue.push((0, event));
            }
            fn drain_midi_output(
                &mut self,
                out: &mut [(usize, manifold_node::events::EventKind)],
            ) -> usize {
                let n = self.queue.len().min(out.len());
                for (dst, src) in out.iter_mut().zip(self.queue.drain(..n)) {
                    *dst = src;
                }
                n
            }
        }
        struct MidiEchoFactory {
            spec: CustomNodeSpec,
            drop_panic: bool,
        }
        impl CustomNodeFactory for MidiEchoFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.spec
            }
            fn prepare(
                &self,
                _c: &CustomNodeConfig,
                _sr: f32,
                _mf: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(MidiEchoNode {
                    drop_panic: self.drop_panic,
                    queue: Vec::new(),
                }))
            }
        }
        let midi_spec = CustomNodeSpec {
            type_id: "test/midi-echo".into(),
            display_name: "MIDI Echo".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::midi("midi_in")],
            outputs: vec![CustomPortSpec::midi("midi_out")],
            parameters: vec![],
        };
        let m_ref = MidiEchoFactory {
            spec: midi_spec.clone(),
            drop_panic: false,
        };
        let m_ok = evaluate_equivalence(&m_ref, &m_ref, 48_000.0, thresholds);
        assert!(
            m_ok.passed,
            "MIDI clean oracle failed: {}",
            m_ok.summary_reason
        );
        assert!(
            m_ok.scenarios
                .iter()
                .any(|s| s.name == "midi_events" && s.passed),
            "MIDI node must run midi_events scenario"
        );
        let m_bad = MidiEchoFactory {
            spec: midi_spec,
            drop_panic: true,
        };
        let m_fail = evaluate_equivalence(&m_ref, &m_bad, 48_000.0, thresholds);
        assert!(
            !m_fail.passed,
            "MIDI candidate dropping Panic must fail oracle"
        );
        assert!(
            m_fail
                .scenarios
                .iter()
                .any(|s| s.name == "midi_events" && !s.passed)
        );

        // P1 #4: Tail mismatch (e.g. 192,000 samples vs 0) MUST fail `config_init`!
        struct TailedGainNode {
            tail: Option<u32>,
        }
        impl CustomNode for TailedGainNode {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let frames = ctx.frames();
                let Some([il, ir]) = ctx.input_audio(0) else {
                    return;
                };
                let Some([ol, or]) = ctx.output_audio(0) else {
                    return;
                };
                ol[..frames].copy_from_slice(&il[..frames]);
                or[..frames].copy_from_slice(&ir[..frames]);
            }
            fn set_parameter(&mut self, _id: u32, _v: f32) -> bool {
                false
            }
            fn parameter_target(&self, _id: u32) -> Option<f32> {
                None
            }
            fn tail_samples(&self) -> Option<u32> {
                self.tail
            }
        }
        struct TailedGainFactory {
            spec: CustomNodeSpec,
            tail: Option<u32>,
        }
        impl CustomNodeFactory for TailedGainFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.spec
            }
            fn prepare(
                &self,
                _c: &CustomNodeConfig,
                _sr: f32,
                _mf: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(TailedGainNode { tail: self.tail }))
            }
        }
        let tail_spec = CustomNodeSpec {
            type_id: "test/tailed".into(),
            display_name: "Tailed".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        };
        let ref_tail = TailedGainFactory {
            spec: tail_spec.clone(),
            tail: Some(192_000),
        };
        let bad_tail = TailedGainFactory {
            spec: tail_spec.clone(),
            tail: Some(0),
        };
        let tail_report = evaluate_equivalence(&ref_tail, &bad_tail, 48_000.0, thresholds);
        assert!(!tail_report.passed, "tail mismatch must fail oracle");
        assert!(
            tail_report
                .scenarios
                .iter()
                .any(|s| s.name == "config_init" && !s.passed)
        );
        let good_tail = TailedGainFactory {
            spec: tail_spec,
            tail: Some(192_000),
        };
        let ok_tail = evaluate_equivalence(&ref_tail, &good_tail, 48_000.0, thresholds);
        assert!(ok_tail.passed);
    }

    // -----------------------------------------------------------------------
    // In-process mock BloodNodeVtable tests (always run in CI on all OSes!)
    // Covers P0 #2 (buffer bounds), P1 #9 (canonical FOA + MIDI output drain),
    // and missing MIDI export rejection.
    // -----------------------------------------------------------------------

    #[test]
    fn mock_vtable_enforces_buffer_bounds_canonical_foa_and_midi_output() {
        const CANARY: f32 = 12345.625;

        struct MockNode {
            kind: u8, // 0 = stereo guarded, 1 = FOA contiguous, 2 = MIDI out
            max_frames: usize,
            in_l: Vec<f32>,
            in_r: Vec<f32>,
            out_l: Vec<f32>,
            out_r: Vec<f32>,
            foa_in: Vec<f32>,
            foa_out: Vec<f32>,
            queried_nonzero_foa_ch: bool,
            midi_emitted: bool,
        }

        static mut MOCK_MIDI_WORDS: [u32; 16 * MIDI_OUT_WORDS_PER_EVENT] =
            [0u32; 16 * MIDI_OUT_WORDS_PER_EVENT];

        unsafe extern "C" fn mock_abi_version() -> u32 {
            NODE_ABI_VERSION
        }
        unsafe extern "C" fn mock_manifest_len() -> usize {
            0
        }
        unsafe extern "C" fn mock_manifest_copy(_p: *mut u8, _c: usize) -> usize {
            0
        }
        unsafe extern "C" fn mock_create(
            type_ptr: *const u8,
            type_len: usize,
            _cfg_ptr: *const u8,
            _cfg_len: usize,
            _sr: f32,
            max_frames: usize,
        ) -> BloodNodeHandle {
            let tid = unsafe {
                std::str::from_utf8(std::slice::from_raw_parts(type_ptr, type_len)).unwrap_or("")
            };
            let kind = match tid {
                "mock/stereo" => 0,
                "mock/foa" => 1,
                "mock/midi" => 2,
                _ => return std::ptr::null_mut(),
            };
            let mut in_l = vec![0.0_f32; max_frames + 8];
            let mut in_r = vec![0.0_f32; max_frames + 8];
            let mut out_l = vec![0.0_f32; max_frames + 8];
            let mut out_r = vec![0.0_f32; max_frames + 8];
            for i in max_frames..max_frames + 8 {
                in_l[i] = CANARY;
                in_r[i] = CANARY;
                out_l[i] = CANARY;
                out_r[i] = CANARY;
            }
            let boxed = Box::new(MockNode {
                kind,
                max_frames,
                in_l,
                in_r,
                out_l,
                out_r,
                foa_in: vec![0.0_f32; max_frames * FOA_CHANNELS],
                foa_out: vec![0.0_f32; max_frames * FOA_CHANNELS],
                queried_nonzero_foa_ch: false,
                midi_emitted: false,
            });
            Box::into_raw(boxed).cast()
        }
        unsafe extern "C" fn mock_destroy(h: BloodNodeHandle) {
            if !h.is_null() {
                drop(unsafe { Box::from_raw(h.cast::<MockNode>()) });
            }
        }
        unsafe extern "C" fn mock_input_ptr(
            h: BloodNodeHandle,
            port: usize,
            ch: usize,
        ) -> *mut f32 {
            let node = unsafe { &mut *h.cast::<MockNode>() };
            if port != 0 {
                return std::ptr::null_mut();
            }
            match (node.kind, ch) {
                (0, 0) => node.in_l.as_mut_ptr(),
                (0, 1) => node.in_r.as_mut_ptr(),
                (1, 0) => node.foa_in.as_mut_ptr(),
                (1, _) => {
                    node.queried_nonzero_foa_ch = true;
                    std::ptr::null_mut()
                }
                _ => std::ptr::null_mut(),
            }
        }
        unsafe extern "C" fn mock_output_ptr(
            h: BloodNodeHandle,
            port: usize,
            ch: usize,
        ) -> *const f32 {
            let node = unsafe { &mut *h.cast::<MockNode>() };
            if port != 0 {
                return std::ptr::null();
            }
            match (node.kind, ch) {
                (0, 0) => node.out_l.as_ptr(),
                (0, 1) => node.out_r.as_ptr(),
                (1, 0) => node.foa_out.as_ptr(),
                (1, _) => {
                    node.queried_nonzero_foa_ch = true;
                    std::ptr::null()
                }
                _ => std::ptr::null(),
            }
        }
        unsafe extern "C" fn mock_process(h: BloodNodeHandle, frames: usize) -> u32 {
            let node = unsafe { &mut *h.cast::<MockNode>() };
            match node.kind {
                0 => {
                    for i in 0..frames.min(node.max_frames) {
                        node.out_l[i] = node.in_l[i] * 2.0;
                        node.out_r[i] = node.in_r[i] * 0.5;
                    }
                    // Verify canaries right after `max_frames` were never overwritten!
                    for i in node.max_frames..node.max_frames + 8 {
                        assert_eq!(node.in_l[i], CANARY, "in_l canary overrun at {i}");
                        assert_eq!(node.in_r[i], CANARY, "in_r canary overrun at {i}");
                    }
                }
                1 => {
                    assert!(
                        !node.queried_nonzero_foa_ch,
                        "FOA ABI must only query channel 0"
                    );
                    // Scale each contiguous FOA plane `[W, Y, Z, X]` by `(ch + 1)`.
                    for ch in 0..FOA_CHANNELS {
                        for i in 0..frames {
                            let idx = ch * frames + i;
                            node.foa_out[idx] = node.foa_in[idx] * ((ch + 1) as f32);
                        }
                    }
                }
                2 => {
                    node.midi_emitted = true;
                }
                _ => return 0,
            }
            1
        }
        unsafe extern "C" fn mock_set_param(_h: BloodNodeHandle, _id: u32, _v: f32) -> u32 {
            0
        }
        unsafe extern "C" fn mock_param_target(_h: BloodNodeHandle, _id: u32) -> f32 {
            f32::NAN
        }
        unsafe extern "C" fn mock_reset(_h: BloodNodeHandle) {}
        unsafe extern "C" fn mock_drain_midi(h: BloodNodeHandle, max_events: usize) -> usize {
            let node = unsafe { &mut *h.cast::<MockNode>() };
            if !node.midi_emitted || max_events < 2 {
                return 0;
            }
            node.midi_emitted = false;
            let evs = [
                EventKind::NoteOnId {
                    channel: 1,
                    note: 64,
                    note_id: 77,
                    velocity: 0.75,
                },
                EventKind::Panic,
            ];
            for (i, ev) in evs.into_iter().enumerate() {
                let (kind, a, b, c, val) = encode_event(ev);
                let base = i * MIDI_OUT_WORDS_PER_EVENT;
                unsafe {
                    MOCK_MIDI_WORDS[base] = 0; // output port 0
                    MOCK_MIDI_WORDS[base + 1] = kind;
                    MOCK_MIDI_WORDS[base + 2] = a;
                    MOCK_MIDI_WORDS[base + 3] = b;
                    MOCK_MIDI_WORDS[base + 4] = c;
                    MOCK_MIDI_WORDS[base + 5] = val.to_bits();
                }
            }
            2
        }
        unsafe extern "C" fn mock_midi_out_ptr() -> *const u32 {
            std::ptr::addr_of!(MOCK_MIDI_WORDS).cast()
        }

        let base_vtable = BloodNodeVtable {
            abi_version: mock_abi_version,
            buffer: None,
            manifest_len: mock_manifest_len,
            manifest_copy: mock_manifest_copy,
            create: mock_create,
            destroy: mock_destroy,
            input_ptr: mock_input_ptr,
            output_ptr: mock_output_ptr,
            process: mock_process,
            set_parameter: mock_set_param,
            parameter_target: mock_param_target,
            send_event: None,
            drain_midi: Some(mock_drain_midi),
            midi_out_ptr: Some(mock_midi_out_ptr),
            handle_midi_out_ptr: None,
            reset: mock_reset,
            meter: None,
            latency: None,
            tail: None,
            set_transport: None,
            set_handle_transport: None,
            set_port_masks: None,
            state_schema: None,
            state_size: None,
            export_state: None,
            import_state: None,
            transfer_state: None,
            receive_resource: None,
            apply_command: None,
        };

        // 1. P0 #2: Prepare 16-frame stereo node, then pass a Partials context (131 floats)!
        let stereo_spec = CustomNodeSpec {
            type_id: "mock/stereo".into(),
            display_name: "Mock Stereo".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        };
        let stereo_factory = unsafe {
            BloodNodeFactory::from_static(
                stereo_spec.clone(),
                NodeCapabilities::default(),
                base_vtable,
            )
        };
        unsafe extern "C" fn mock_receive_resource(
            _h: BloodNodeHandle,
            _slot: u32,
            _kind: u32,
            _mp: *const f32,
            _ml: usize,
            _dp: *const f32,
            _dl: usize,
        ) -> u32 {
            1
        }
        let mut vtable_with_rr = base_vtable;
        vtable_with_rr.receive_resource = Some(mock_receive_resource);
        let stereo_factory_rr = unsafe {
            BloodNodeFactory::from_static(stereo_spec, NodeCapabilities::default(), vtable_with_rr)
        };
        assert_ne!(
            stereo_factory.artifact_fingerprint(),
            stereo_factory_rr.artifact_fingerprint(),
            "artifact_fingerprint (vtable_fingerprint) must distinguish receive_resource presence"
        );
        let mut stereo_node = stereo_factory
            .prepare(&CustomNodeConfig::new(), 48_000.0, 16)
            .expect("prepare mock stereo");
        let partials_in = vec![0.99_f32; PARTIALS_BLOCK_FLOATS];
        let mut partials_out = vec![0.5_f32; PARTIALS_BLOCK_FLOATS];
        let mut dummy_r = vec![0.0_f32; 16];
        let mut extra: Vec<Vec<f32>> = Vec::new();
        let mut in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        in_sigs[0] = SignalKind::Partials;
        let mut out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        out_sigs[0] = SignalKind::Partials;
        let mut in_l_arr: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
        in_l_arr[0] = &partials_in;
        let in_r_arr: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
        let mut bad_ctx = CustomProcessCtx::new(
            16,
            48_000.0,
            16,
            1,
            in_sigs,
            in_l_arr,
            in_r_arr,
            1,
            out_sigs,
            &mut partials_out,
            &mut dummy_r,
            &mut extra,
        );
        // Must NOT overrun the 16-float FFI plane (checked by mock_process canaries!)
        // and must zero mismatched output.
        stereo_node.process(&mut bad_ctx);
        assert!(partials_out.iter().all(|&v| v == 0.0));

        // 2. P1 #9 (FOA): Verify canonical contiguous channel-0 4-plane Ambisonics routing.
        let foa_spec = CustomNodeSpec {
            type_id: "mock/foa".into(),
            display_name: "Mock FOA".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::ambisonics("foa_in")],
            outputs: vec![CustomPortSpec::ambisonics("foa_out")],
            parameters: vec![],
        };
        let foa_factory = unsafe {
            BloodNodeFactory::from_static(foa_spec, NodeCapabilities::default(), base_vtable)
        };
        let mut foa_node = foa_factory
            .prepare(&CustomNodeConfig::new(), 48_000.0, 8)
            .expect("prepare mock FOA");
        let frames = 8usize;
        let mut foa_in_slab = vec![0.0_f32; frames * FOA_CHANNELS];
        for ch in 0..FOA_CHANNELS {
            for i in 0..frames {
                foa_in_slab[ch * frames + i] = (ch as f32 + 1.0) * 0.1 + i as f32 * 0.01;
            }
        }
        let mut foa_out_slab = vec![0.0_f32; frames * FOA_CHANNELS];
        let mut foa_dummy_r = vec![0.0_f32; frames];
        let mut foa_extra: Vec<Vec<f32>> = Vec::new();
        let mut foa_in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        foa_in_sigs[0] = SignalKind::Ambisonics;
        let mut foa_out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        foa_out_sigs[0] = SignalKind::Ambisonics;
        let mut foa_in_l: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
        foa_in_l[0] = &foa_in_slab;
        let foa_in_r: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
        let mut foa_ctx = CustomProcessCtx::new(
            frames,
            48_000.0,
            frames,
            1,
            foa_in_sigs,
            foa_in_l,
            foa_in_r,
            1,
            foa_out_sigs,
            &mut foa_out_slab,
            &mut foa_dummy_r,
            &mut foa_extra,
        );
        foa_node.process(&mut foa_ctx);
        for ch in 0..FOA_CHANNELS {
            for i in 0..frames {
                let expected = foa_in_slab[ch * frames + i] * ((ch + 1) as f32);
                let got = foa_out_slab[ch * frames + i];
                assert!(
                    (got - expected).abs() < 1e-6,
                    "FOA channel {ch} frame {i}: expected {expected}, got {got}"
                );
            }
        }

        // 3. P1 #9 (MIDI output): Drain works when exports present, and missing exports reject cleanly.
        let midi_out_spec = CustomNodeSpec {
            type_id: "mock/midi".into(),
            display_name: "Mock MIDI".into(),
            version: "0.1.0".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::midi("midi_out")],
            parameters: vec![],
        };
        let mut no_midi_vtable = base_vtable;
        no_midi_vtable.drain_midi = None;
        assert_eq!(
            no_midi_vtable.validate_spec(&midi_out_spec),
            Err(BloodLoadError::MissingSymbol("manifold_node_drain_midi"))
        );

        let midi_factory = unsafe {
            BloodNodeFactory::from_static(midi_out_spec, NodeCapabilities::default(), base_vtable)
        };
        let mut midi_node = midi_factory
            .prepare(&CustomNodeConfig::new(), 48_000.0, 8)
            .expect("prepare mock MIDI");
        let mut out0_l = vec![0.0_f32; 8];
        let mut out0_r = vec![0.0_f32; 8];
        let mut midi_extra: Vec<Vec<f32>> = Vec::new();
        let mut m_out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        m_out_sigs[0] = SignalKind::Midi;
        let mut midi_ctx = CustomProcessCtx::new(
            8,
            48_000.0,
            8,
            0,
            [SignalKind::Audio; MAX_CUSTOM_PORTS],
            [&[]; MAX_CUSTOM_PORTS],
            [&[]; MAX_CUSTOM_PORTS],
            1,
            m_out_sigs,
            &mut out0_l,
            &mut out0_r,
            &mut midi_extra,
        );
        midi_node.process(&mut midi_ctx);
        let mut drained = [(0usize, EventKind::AllNotesOff); 8];
        let n = midi_node.drain_midi_output(&mut drained);
        assert_eq!(n, 2);
        assert_eq!(
            drained[0],
            (
                0,
                EventKind::NoteOnId {
                    channel: 1,
                    note: 64,
                    note_id: 77,
                    velocity: 0.75,
                }
            )
        );
        assert_eq!(drained[1], (0, EventKind::Panic));

        // 4. P1 #4: Canonical `u32::MAX` infinite-tail sentinel decodes to `None`, finite decodes to `Some(t)`.
        unsafe extern "C" fn mock_tail_inf(_h: BloodNodeHandle) -> u32 {
            u32::MAX
        }
        unsafe extern "C" fn mock_tail_finite(_h: BloodNodeHandle) -> u32 {
            192_000
        }
        let mut inf_vtable = base_vtable;
        inf_vtable.tail = Some(mock_tail_inf);
        let inf_spec = CustomNodeSpec {
            type_id: "mock/stereo".into(),
            display_name: "Inf Tail".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        };
        let inf_factory = unsafe {
            BloodNodeFactory::from_static(inf_spec.clone(), NodeCapabilities::default(), inf_vtable)
        };
        let inf_node = inf_factory
            .prepare(&CustomNodeConfig::new(), 48_000.0, 16)
            .expect("prepare inf tail");
        assert_eq!(inf_node.tail_samples(), None);

        let mut fin_vtable = base_vtable;
        fin_vtable.tail = Some(mock_tail_finite);
        let fin_factory = unsafe {
            BloodNodeFactory::from_static(inf_spec, NodeCapabilities::default(), fin_vtable)
        };
        let fin_node = fin_factory
            .prepare(&CustomNodeConfig::new(), 48_000.0, 16)
            .expect("prepare fin tail");
        assert_eq!(fin_node.tail_samples(), Some(192_000));
        // Artifact fingerprint distinguishes two BloodNodeFactory vtables even for the same spec!
        assert_ne!(
            inf_factory.artifact_fingerprint(),
            fin_factory.artifact_fingerprint()
        );

        // P1 #3: Non-transferable static BloodNodeFactory promotion binding:
        // - A decision from a non-Blood factory (`RefGainFactory`) CANNOT register a `BloodNodeFactory`.
        // - A decision from static `BloodNodeFactory` A CANNOT register a distinct static `BloodNodeFactory` B,
        //   even when both share the exact same spec and vtable!
        if DeploymentTarget::current_host().blood_supported() {
            let thresholds = OracleThresholds {
                abba_blocks: 0,
                ..OracleThresholds::parity_only()
            };
            let ref_gain = RefGainFactory::clean();
            let non_blood_report =
                evaluate_equivalence(&ref_gain, &RefGainFactory::clean(), 48_000.0, thresholds);
            assert!(non_blood_report.passed);
            let non_blood_decision =
                decide_promotion(DeploymentTarget::current_host(), &non_blood_report);
            let fake_blood = unsafe {
                BloodNodeFactory::from_static(
                    ref_gain.spec().clone(),
                    NodeCapabilities::default(),
                    base_vtable,
                )
            };
            let mut reg = NodeRegistry::new();
            assert!(
                register_promoted_blood_factory(
                    &mut reg,
                    RefGainFactory::clean(),
                    fake_blood,
                    &non_blood_decision
                )
                .is_err(),
                "decision from non-Blood factory must not register a BloodNodeFactory"
            );

            // Two static factories with identical spec & vtable still get distinct instance IDs.
            let static_a = unsafe {
                BloodNodeFactory::from_static(
                    fin_factory.spec().clone(),
                    NodeCapabilities::default(),
                    fin_vtable,
                )
            };
            let static_b = unsafe {
                BloodNodeFactory::from_static(
                    fin_factory.spec().clone(),
                    NodeCapabilities::default(),
                    fin_vtable,
                )
            };
            let static_report = evaluate_equivalence(&static_a, &static_a, 48_000.0, thresholds);
            assert!(static_report.passed);
            let static_decision =
                decide_promotion(DeploymentTarget::current_host(), &static_report);
            // Attempting to substitute `static_b` for `static_a` must fail closed!
            assert!(
                register_promoted_blood_factory(
                    &mut reg,
                    RefGainFactory::clean(),
                    static_b,
                    &static_decision
                )
                .is_err()
            );
            let static_b_same_spec = unsafe {
                BloodNodeFactory::from_static(
                    fin_factory.spec().clone(),
                    NodeCapabilities::default(),
                    fin_vtable,
                )
            };
            let static_ref_same_spec = unsafe {
                BloodNodeFactory::from_static(
                    fin_factory.spec().clone(),
                    NodeCapabilities::default(),
                    fin_vtable,
                )
            };
            assert!(
                register_promoted_blood_factory(
                    &mut reg,
                    static_ref_same_spec,
                    static_b_same_spec,
                    &static_decision
                )
                .is_err(),
                "distinct static BloodNodeFactory instance must not inherit another instance's decision"
            );
            // Registering the exact evaluated `static_a` succeeds.
            let static_ref_ok = unsafe {
                BloodNodeFactory::from_static(
                    fin_factory.spec().clone(),
                    NodeCapabilities::default(),
                    fin_vtable,
                )
            };
            assert_eq!(
                register_promoted_blood_factory(
                    &mut reg,
                    static_ref_ok,
                    static_a,
                    &static_decision
                )
                .expect("exact evaluated static factory registers"),
                "blood"
            );
        }
    }

    /// Always-on native Unix test compiling a tiny C `manifold-node-v1` shared library
    /// directly against `crates/manifold-blood/src/lowerer/rt_mem.c` with the host `cc`.
    /// Runs on every Linux & macOS CI run without needing the `blood` compiler installed!
    ///
    /// Verifies:
    /// 1. P0 #1: Concurrent `manifold_node_buffer(8192)` across live threads returns distinct,
    ///    non-aliasing pointers, and `realloc` to 16384 on thread B never disturbs thread A.
    /// 2. Should-fix #1: Opening one pack and preparing on 80 consecutive short-lived worker
    ///    threads never exhausts a fixed thread table and reclaims per-thread scratch on exit.
    /// 3. P1 #3: Opening the same `.so`/`.dylib` twice yields distinct `library_id` handles,
    ///    so a passing decision for pack A fails closed when registering pack B.
    /// 4. Linux `dlinfo(RTLD_DI_TLS_DATA)`: pre-existing audio thread never allocates dynamic
    ///    TLS inside `process()` and materializes it cleanly via `prime_current_thread()`.
    #[cfg(unix)]
    #[test]
    fn native_rt_mem_scratch_and_worker_lifecycle_always_runs() {
        use std::process::Command;
        use std::sync::{Barrier, mpsc};

        struct TempDirGuard(PathBuf);
        impl Drop for TempDirGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let dir = std::env::temp_dir().join(format!(
            "manifold-blood-rtmem-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir for C rt_mem test");
        let _guard = TempDirGuard(dir.clone());

        let c_src = dir.join("test_pack.c");
        let rt_mem_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/lowerer/rt_mem.c");
        let ext = if cfg!(target_os = "macos") {
            "dylib"
        } else {
            "so"
        };
        let lib_path = dir.join(format!("libtest_rt_mem_pack.{ext}"));

        let harness_c = r#"
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

extern void *manifold_blood_alloc(size_t len, size_t align);
extern void manifold_blood_free(void *ptr, size_t len);
extern void *manifold_blood_scratch(size_t len);

static _Thread_local volatile uint32_t g_tls_probe = 1;

static const char MANIFEST[] =
    "{\"schemaVersion\":1,\"nodes\":[{\"schemaVersion\":1,"
    "\"typeId\":\"test/c-rtmem\",\"displayName\":\"C RTMem\",\"version\":\"0.1.0\","
    "\"inputs\":[{\"name\":\"in\",\"signal\":\"audio\"}],"
    "\"outputs\":[{\"name\":\"out\",\"signal\":\"audio\"}],"
    "\"parameters\":[{\"id\":0,\"name\":\"gain\",\"label\":\"Gain\",\"unit\":\"x\","
    "\"min\":0.0,\"max\":2.0,\"default\":1.0,\"discrete\":false}]}]}";

typedef struct {
    float gain;
    size_t max_frames;
    float *in_l;
    float *in_r;
    float *out_l;
    float *out_r;
} Node;

uint32_t manifold_node_abi_version(void) {
    /* Observable volatile PT_TLS access so -O2 never elides TLS materialization. */
    g_tls_probe = g_tls_probe + 1u;
    return 1u + (g_tls_probe & 0u);
}
void *manifold_node_buffer(size_t len) { return manifold_blood_scratch(len); }
size_t manifold_node_manifest_len(void) { return sizeof(MANIFEST) - 1; }
size_t manifold_node_manifest_copy(uint8_t *dst, size_t cap) {
    size_t n = sizeof(MANIFEST) - 1;
    if (cap < n) return 0;
    memcpy(dst, MANIFEST, n);
    return n;
}
void *manifold_node_create(const uint8_t *tp, size_t tl, const uint8_t *cp, size_t cl, float sr, size_t mf) {
    (void)tp; (void)tl; (void)cp; (void)cl; (void)sr;
    if (mf == 0) return NULL;
    Node *n = (Node *)manifold_blood_alloc(sizeof(Node), 16);
    if (!n) return NULL;
    n->gain = 1.0f;
    n->max_frames = mf;
    n->in_l = (float *)manifold_blood_alloc(mf * sizeof(float), 16);
    n->in_r = (float *)manifold_blood_alloc(mf * sizeof(float), 16);
    n->out_l = (float *)manifold_blood_alloc(mf * sizeof(float), 16);
    n->out_r = (float *)manifold_blood_alloc(mf * sizeof(float), 16);
    return n;
}
void manifold_node_destroy(void *h) {
    Node *n = (Node *)h;
    if (!n) return;
    manifold_blood_free(n->in_l, n->max_frames * sizeof(float));
    manifold_blood_free(n->in_r, n->max_frames * sizeof(float));
    manifold_blood_free(n->out_l, n->max_frames * sizeof(float));
    manifold_blood_free(n->out_r, n->max_frames * sizeof(float));
    manifold_blood_free(n, sizeof(Node));
}
float *manifold_node_input_ptr(void *h, size_t port, size_t ch) {
    Node *n = (Node *)h;
    if (!n || port != 0) return NULL;
    return ch == 0 ? n->in_l : (ch == 1 ? n->in_r : NULL);
}
const float *manifold_node_output_ptr(void *h, size_t port, size_t ch) {
    Node *n = (Node *)h;
    if (!n || port != 0) return NULL;
    return ch == 0 ? n->out_l : (ch == 1 ? n->out_r : NULL);
}
uint32_t manifold_node_process(void *h, size_t frames) {
    Node *n = (Node *)h;
    if (!n) return 0;
    size_t cnt = frames < n->max_frames ? frames : n->max_frames;
    float g = n->gain;
    for (size_t i = 0; i < cnt; ++i) {
        n->out_l[i] = n->in_l[i] * g;
        n->out_r[i] = n->in_r[i] * g;
    }
    return 1;
}
uint32_t manifold_node_set_parameter(void *h, uint32_t id, float v) {
    Node *n = (Node *)h;
    if (!n || id != 0 || !(v >= 0.0f && v <= 2.0f)) return 0;
    n->gain = v;
    return 1;
}
float manifold_node_parameter_target(void *h, uint32_t id) {
    Node *n = (Node *)h;
    if (!n || id != 0) return 0.0f / 0.0f;
    return n->gain;
}
void manifold_node_reset(void *h) { (void)h; }
uint32_t manifold_node_latency(void *h) { (void)h; return 7; }
uint32_t manifold_node_tail(void *h) { (void)h; return 64; }
"#;
        std::fs::write(&c_src, harness_c).expect("write C test pack");

        let mut cmd = Command::new("cc");
        if cfg!(target_os = "macos") {
            cmd.arg("-dynamiclib");
        } else {
            cmd.arg("-shared");
        }
        cmd.arg("-fPIC")
            .arg("-O2")
            .arg("-pthread")
            .arg("-o")
            .arg(&lib_path)
            .arg(&c_src)
            .arg(&rt_mem_path);
        let status = cmd
            .status()
            .expect("invoke host cc to build rt_mem test pack");
        assert!(status.success(), "cc failed building rt_mem test pack");

        let pack_a = Arc::new(
            unsafe { BloodDynamicPack::open(&lib_path) }.expect("dlopen C rt_mem test pack"),
        );

        // 1. P0 #1: Two simultaneously live threads calling `manifold_node_buffer(8192)` MUST
        //    receive distinct, non-aliasing pointers, and thread B growing its buffer to 16384
        //    must NEVER corrupt or free thread A's 8192-byte buffer!
        let buf_fn = pack_a.vtable().buffer.expect("manifold_node_buffer symbol");
        let barrier_alloc = Arc::new(Barrier::new(2));
        let barrier_filled = Arc::new(Barrier::new(2));
        let barrier_grown = Arc::new(Barrier::new(2));

        let ba1 = Arc::clone(&barrier_alloc);
        let bf1 = Arc::clone(&barrier_filled);
        let bg1 = Arc::clone(&barrier_grown);
        let t_a = std::thread::spawn(move || {
            let ptr = unsafe { buf_fn(8192) };
            assert!(!ptr.is_null());
            let addr = ptr as usize;
            ba1.wait();
            unsafe {
                std::ptr::write_bytes(ptr, 0xA5, 8192);
            }
            bf1.wait();
            // Wait while thread B reallocs its own scratch to 16384 and overwrites it with 0x5A.
            bg1.wait();
            let slice = unsafe { std::slice::from_raw_parts(ptr, 8192) };
            assert!(
                slice.iter().all(|&b| b == 0xA5),
                "thread A 8192-byte scratch was corrupted by thread B!"
            );
            addr
        });

        let ba2 = Arc::clone(&barrier_alloc);
        let bf2 = Arc::clone(&barrier_filled);
        let bg2 = Arc::clone(&barrier_grown);
        let t_b = std::thread::spawn(move || {
            let ptr = unsafe { buf_fn(8192) };
            assert!(!ptr.is_null());
            let addr = ptr as usize;
            ba2.wait();
            unsafe {
                std::ptr::write_bytes(ptr, 0x5A, 8192);
            }
            bf2.wait();
            // Grow thread B's thread-private scratch via realloc while thread A still holds its ptr!
            let ptr2 = unsafe { buf_fn(16384) };
            assert!(!ptr2.is_null());
            unsafe {
                std::ptr::write_bytes(ptr2, 0x3C, 16384);
            }
            bg2.wait();
            addr
        });

        let addr_a = t_a.join().expect("thread A scratch checks passed");
        let addr_b = t_b.join().expect("thread B scratch checks passed");
        assert_ne!(
            addr_a, addr_b,
            "concurrent 8192-byte scratch allocations MUST NOT alias across threads"
        );
        // Oversized native scratch (> 64 KiB) fails closed with NULL rather than leaking heap!
        assert!(
            !unsafe { buf_fn(65536) }.is_null(),
            "64 KiB OS-owned TLS scratch must succeed"
        );
        assert!(
            unsafe { buf_fn(65537) }.is_null(),
            "> 64 KiB native scratch must fail closed with NULL"
        );

        // 2. Should-fix #1: 80 consecutive short-lived worker threads preparing & processing on
        //    the same opened pack must NEVER exhaust a fixed thread table!
        for iter in 0..80usize {
            let factory = pack_a.factory("test/c-rtmem").expect("factory from pack_a");
            let handle = std::thread::spawn(move || {
                // Also touch >4 KiB scratch on each short-lived worker to exercise pthread dtor.
                let p = unsafe { buf_fn(8192) };
                assert!(!p.is_null());
                unsafe { std::ptr::write_bytes(p, (iter & 0xff) as u8, 8192) };

                let node = factory
                    .prepare(&CustomNodeConfig::new(), 48_000.0, 32)
                    .expect("prepare on short-lived worker");
                assert_eq!(node.latency_samples(), 7);
                assert_eq!(node.tail_samples(), Some(64));
                assert!((node.parameter_target(0).expect("gain") - 1.0).abs() < 1e-6);
            });
            handle
                .join()
                .unwrap_or_else(|_| panic!("worker thread {iter} panicked"));
        }

        // 2b. P0 #1: Stress worker thread exit (executing libc `free` on >4 KiB scratch)
        //     CONCURRENTLY with `dlclose()` unmapping a fresh copy of the pack!
        //     Because `rt_mem.c` registers libc's `free` directly (zero code inside the `.so`),
        //     exiting workers never execute unmapped pack code even when racing `dlclose()`.
        for round in 0..5usize {
            let race_lib = dir.join(format!("libtest_rt_mem_unload_race_{round}.{ext}"));
            std::fs::copy(&lib_path, &race_lib).expect("copy race so");
            let race_pack = unsafe { BloodDynamicPack::open(&race_lib) }.expect("open race so");
            let race_buf = race_pack.vtable().buffer.expect("race buffer symbol");
            let ready = Arc::new(Barrier::new(17));
            let go = Arc::new(Barrier::new(17));
            let mut workers = Vec::with_capacity(16);
            for w in 0..16usize {
                let r = Arc::clone(&ready);
                let g = Arc::clone(&go);
                workers.push(std::thread::spawn(move || {
                    let p = unsafe { race_buf(8192) };
                    assert!(!p.is_null());
                    unsafe { std::ptr::write_bytes(p, (w & 0xff) as u8, 8192) };
                    r.wait();
                    g.wait();
                    // Thread exits immediately here while main thread calls `dlclose()`!
                }));
            }
            ready.wait();
            // Also allocate >4 KiB scratch on the unloading thread itself to exercise self-slot free.
            let self_p = unsafe { race_buf(8192) };
            assert!(!self_p.is_null());
            unsafe { std::ptr::write_bytes(self_p, 0xEE, 8192) };
            // Release all 16 exiting workers and immediately `drop(race_pack)` (`dlclose`)!
            go.wait();
            drop(race_pack);
            for w in workers {
                w.join()
                    .expect("exiting worker survived concurrent dlclose");
            }
        }

        // 3. P1 #3: Opening the exact same shared library twice yields distinct monotonic
        //    `library_id` handles — a passing decision for pack A MUST fail closed for pack B!
        if DeploymentTarget::current_host().blood_supported() {
            let pack_b =
                unsafe { BloodDynamicPack::open(&lib_path) }.expect("second dlopen of test pack");
            assert_ne!(pack_a.library_id(), pack_b.library_id());

            let fa_eval = pack_a.factory("test/c-rtmem").expect("fa_eval");
            let fb_sub = pack_b.factory("test/c-rtmem").expect("fb_sub");
            let thresholds = OracleThresholds {
                abba_blocks: 0,
                ..OracleThresholds::parity_only()
            };
            let report_a = evaluate_equivalence(&fa_eval, &fa_eval, 48_000.0, thresholds);
            assert!(
                report_a.passed,
                "self-equivalence failed: {}",
                report_a.summary_reason
            );
            let decision_a = decide_promotion(DeploymentTarget::current_host(), &report_a);
            assert!(decision_a.is_blood());

            let mut reg = NodeRegistry::new();
            assert!(
                register_promoted_blood_factory(
                    &mut reg,
                    pack_a.factory("test/c-rtmem").unwrap(),
                    fb_sub,
                    &decision_a,
                )
                .is_err(),
                "decision bound to pack_a must fail closed when registering pack_b"
            );
            assert_eq!(
                register_promoted_blood_factory(
                    &mut reg,
                    pack_a.factory("test/c-rtmem").unwrap(),
                    fa_eval,
                    &decision_a,
                )
                .expect("decision bound to pack_a registers pack_a"),
                "blood"
            );
        }

        // 4. Linux TLS non-allocation check on the always-on C test pack (pre-spawned thread).
        #[cfg(target_os = "linux")]
        {
            let (ready_tx, ready_rx) = mpsc::channel::<()>();
            let (work_tx, work_rx) =
                mpsc::channel::<(Arc<BloodDynamicPack>, Box<dyn CustomNode>)>();
            let audio_t = std::thread::spawn(move || {
                ready_tx.send(()).unwrap();
                let (pack, mut node) = work_rx.recv().unwrap();
                assert_eq!(pack.current_thread_os_tls_allocated(), Some(false));
                let in_l = [0.5_f32; 32];
                let in_r = [-0.5_f32; 32];
                let mut out_l = [1.0_f32; 32];
                let mut out_r = [1.0_f32; 32];
                let mut extra: Vec<Vec<f32>> = Vec::new();
                let mut in_l_arr: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
                let mut in_r_arr: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
                in_l_arr[0] = &in_l;
                in_r_arr[0] = &in_r;
                {
                    let mut ctx = CustomProcessCtx::new(
                        32,
                        48_000.0,
                        32,
                        1,
                        [SignalKind::Audio; MAX_CUSTOM_PORTS],
                        in_l_arr,
                        in_r_arr,
                        1,
                        [SignalKind::Audio; MAX_CUSTOM_PORTS],
                        &mut out_l,
                        &mut out_r,
                        &mut extra,
                    );
                    node.process(&mut ctx);
                }
                assert!(out_l.iter().all(|&v| v == 0.0));
                assert_eq!(pack.current_thread_os_tls_allocated(), Some(false));
                assert!(pack.prime_current_thread());
                assert_eq!(pack.current_thread_os_tls_allocated(), Some(true));
                {
                    let mut ctx = CustomProcessCtx::new(
                        32,
                        48_000.0,
                        32,
                        1,
                        [SignalKind::Audio; MAX_CUSTOM_PORTS],
                        in_l_arr,
                        in_r_arr,
                        1,
                        [SignalKind::Audio; MAX_CUSTOM_PORTS],
                        &mut out_l,
                        &mut out_r,
                        &mut extra,
                    );
                    node.process(&mut ctx);
                }
                assert!((out_l[0] - 0.5).abs() < 1e-6);
            });
            ready_rx.recv().unwrap();
            // Copy to a distinct filename so glibc loads a brand-new dynamic TLS module!
            let lib_path_tls = dir.join("libtest_rt_mem_tls_fresh.so");
            std::fs::copy(&lib_path, &lib_path_tls).expect("copy fresh so");
            let pack_tls =
                Arc::new(unsafe { BloodDynamicPack::open(&lib_path_tls) }.expect("open fresh so"));
            let node = pack_tls
                .factory("test/c-rtmem")
                .unwrap()
                .prepare(&CustomNodeConfig::new(), 48_000.0, 32)
                .unwrap();
            work_tx.send((pack_tls, node)).unwrap();
            audio_t
                .join()
                .expect("pre-existing audio thread TLS check passed");
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_dynamic_open_uses_load_library_w_and_reports_missing_dll() {
        let missing = unsafe { BloodDynamicPack::open("nonexistent_manifold_blood_pack.dll") }
            .err()
            .expect("missing DLL must fail via LoadLibraryW");
        assert!(
            matches!(&missing, BloodLoadError::OpenFailed(msg) if msg.contains("LoadLibraryW")),
            "expected LoadLibraryW OpenFailed, got {missing:?}"
        );
        let nul = unsafe { BloodDynamicPack::open("bad\0path.dll") }
            .err()
            .expect("interior NUL path must fail");
        assert!(matches!(nul, BloodLoadError::OpenFailed(_)));
    }

    #[cfg(not(any(unix, windows)))]
    #[test]
    fn unsupported_platform_dynamic_open_fails_closed() {
        let err = unsafe { BloodDynamicPack::open("nonexistent.bin") }
            .err()
            .expect("unsupported platforms must return UnsupportedPlatform");
        assert_eq!(err, BloodLoadError::UnsupportedPlatform);
    }

    #[cfg(unix)]
    fn default_saturator_lib_path() -> PathBuf {
        let ext = if cfg!(target_os = "macos") {
            "dylib"
        } else {
            "so"
        };
        std::env::var("MANIFOLD_BLOOD_TEST_SO")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                workspace_root().join(format!(
                    "examples/blood-tape-saturator/dist/libblood_tape_saturator.{ext}"
                ))
            })
    }

    #[cfg(unix)]
    #[test]
    fn dynamic_blood_pack_runs_inside_native_manifold_core_graph() {
        let so_path = default_saturator_lib_path();
        if !so_path.exists() {
            assert!(
                std::env::var("MANIFOLD_BLOOD_REQUIRE_NATIVE_SO").is_err(),
                "MANIFOLD_BLOOD_REQUIRE_NATIVE_SO is set, but {} does not exist",
                so_path.display()
            );
            return;
        }
        run_native_graph_check(&so_path);
    }

    #[cfg(unix)]
    #[test]
    fn open_pack_on_thread_a_compile_on_thread_b_preserves_metadata() {
        let so_path = default_saturator_lib_path();
        if !so_path.exists() {
            assert!(
                std::env::var("MANIFOLD_BLOOD_REQUIRE_NATIVE_SO").is_err(),
                "MANIFOLD_BLOOD_REQUIRE_NATIVE_SO is set, but {} does not exist",
                so_path.display()
            );
            return;
        }

        // Open dynamic pack and register on thread A (main test thread).
        let pack = unsafe { BloodDynamicPack::open(&so_path) }.expect("open on thread A");
        let spec = Arc::new(pack.entries()[0].spec.clone());
        let mut registry = NodeRegistry::new();
        register_dynamic_blood_pack(&mut registry, &pack).expect("register on thread A");

        // Compile graph & query prepared metadata on a brand-new worker thread B!
        let handle = std::thread::spawn(move || {
            let desc = GraphDescription {
                nodes: vec![
                    NodeSpec {
                        id: 1,
                        kind: NodeKind::InputRaw,
                    },
                    NodeSpec {
                        id: 2,
                        kind: NodeKind::Custom {
                            spec,
                            config: CustomNodeConfig::new()
                                .with("drive", 6.25)
                                .with("mix", 0.75),
                        },
                    },
                    NodeSpec {
                        id: 3,
                        kind: NodeKind::Output,
                    },
                ],
                connections: vec![
                    Connection {
                        from: 1,
                        output_port: 0,
                        to: 2,
                        input_port: 0,
                    },
                    Connection {
                        from: 2,
                        output_port: 0,
                        to: 3,
                        input_port: 0,
                    },
                ],
            };
            let plan = desc
                .compile_with_registry(48_000.0, 128, false, None, &registry)
                .expect("compile on worker thread B");
            // Off-thread compilation must preserve parameter targets, latency, and tail!
            assert!((plan.parameter_target(2, 0).expect("drive target") - 6.25).abs() < 1e-6);
            assert!((plan.parameter_target(2, 3).expect("mix target") - 0.75).abs() < 1e-6);
            assert_eq!(plan.latency_samples(), 0);
            assert_eq!(plan.tail_samples(), Some(0));
        });
        handle.join().expect("worker thread B assertions passed");
    }

    #[cfg(unix)]
    fn run_native_graph_check(so_path: &PathBuf) {
        let pack = unsafe { BloodDynamicPack::open(so_path) }.expect("load Blood cdylib");
        assert_eq!(pack.entries().len(), 1);
        assert_eq!(pack.entries()[0].spec.type_id, "shamanic/tape-saturator");
        assert!(
            pack.entries()[0]
                .capabilities
                .supports_atomic_parameter_commit
        );

        // Verify scientific-notation JSON config parsing end-to-end (`{"mix": 1e-7}` != 1.0!).
        let factory = pack
            .factory("shamanic/tape-saturator")
            .expect("pack-owned factory");
        let sci_node = factory
            .prepare(&CustomNodeConfig::new().with("mix", 1e-7), 48_000.0, 128)
            .expect("prepare with scientific notation mix");
        let got_mix = sci_node.parameter_target(3).expect("mix target");
        assert!(
            (got_mix - 1e-7).abs() < 1e-9,
            "scientific notation mix failed: expected 1e-7, got {got_mix}"
        );
        drop(sci_node);

        // P0 #1: Drop `pack` while `factory` and prepared `node` survive — must NOT UAF!
        let mut surviving_node = factory
            .prepare(&CustomNodeConfig::new().with("drive", 5.0), 48_000.0, 128)
            .expect("prepare surviving node");
        drop(pack);
        drop(factory);
        assert!((surviving_node.parameter_target(0).unwrap() - 5.0).abs() < 1e-6);
        let in_l_s = [0.4_f32; 128];
        let in_r_s = [-0.4_f32; 128];
        let mut out_l_s = [0.0_f32; 128];
        let mut out_r_s = [0.0_f32; 128];
        let mut extra_s: Vec<Vec<f32>> = Vec::new();
        let mut in_l_arr: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
        let mut in_r_arr: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
        in_l_arr[0] = &in_l_s;
        in_r_arr[0] = &in_r_s;
        let mut ctx_s = CustomProcessCtx::new(
            128,
            48_000.0,
            128,
            1,
            [SignalKind::Audio; MAX_CUSTOM_PORTS],
            in_l_arr,
            in_r_arr,
            1,
            [SignalKind::Audio; MAX_CUSTOM_PORTS],
            &mut out_l_s,
            &mut out_r_s,
            &mut extra_s,
        );
        surviving_node.process(&mut ctx_s);
        assert!(out_l_s.iter().any(|&v| v.abs() > 0.1));
        drop(surviving_node);

        // Re-open pack and run full manifold-core ExecutionPlan check.
        let pack = unsafe { BloodDynamicPack::open(so_path) }.expect("reopen Blood cdylib");
        let spec = Arc::new(pack.entries()[0].spec.clone());
        let mut registry = NodeRegistry::new();
        register_dynamic_blood_pack(&mut registry, &pack).expect("register Blood pack");

        let desc = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec,
                        config: CustomNodeConfig::new()
                            .with("drive", 4.5)
                            .with("bias", 0.12)
                            .with("warmth", 0.55)
                            .with("mix", 0.85),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
            ],
        };

        let mut plan = desc
            .compile_with_registry(48_000.0, 128, false, None, &registry)
            .expect("compile native graph with Blood custom node");

        assert!((plan.parameter_target(2, 0).unwrap() - 4.5).abs() < 1e-6);
        assert!((plan.parameter_target(2, 1).unwrap() - 0.12).abs() < 1e-6);
        assert!((plan.parameter_target(2, 2).unwrap() - 0.55).abs() < 1e-6);
        assert!((plan.parameter_target(2, 3).unwrap() - 0.85).abs() < 1e-6);

        let mut in_l = [0.0_f32; 128];
        let mut in_r = [0.0_f32; 128];
        for i in 0..128 {
            let t = i as f32 / 48_000.0;
            in_l[i] = 0.65 * (std::f32::consts::TAU * 220.0 * t).sin();
            in_r[i] = 0.55 * (std::f32::consts::TAU * 330.0 * t).sin();
        }
        let mut out_l = [0.0_f32; 128];
        let mut out_r = [0.0_f32; 128];
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);

        let peak = out_l
            .iter()
            .chain(out_r.iter())
            .fold(0.0_f32, |acc, &s| acc.max(s.abs()));
        assert!(
            peak > 0.2 && peak < 1.5,
            "unexpected Blood native peak: {peak}"
        );
        assert!(out_l.iter().all(|s| s.is_finite()));
        assert!(out_r.iter().all(|s| s.is_finite()));

        assert!(plan.set_parameter(2, 0, 8.0));
        assert!(!plan.set_parameter(2, 0, 99.0));
        assert!(!plan.set_parameter(2, 0, f32::NAN));
        assert!((plan.parameter_target(2, 0).unwrap() - 8.0).abs() < 1e-6);

        let meter_peak = plan.node_meter(2, 0).expect("peak meter");
        let meter_sat = plan.node_meter(2, 1).expect("sat meter");
        assert!(meter_peak > 0.2);
        assert!(meter_sat > 0.1);

        plan.reset_processing();
        assert_eq!(plan.node_meter(2, 0).unwrap(), 0.0);
        assert!((plan.parameter_target(2, 0).unwrap() - 8.0).abs() < 1e-6);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn preexisting_audio_thread_never_allocates_tls_in_process() {
        use std::sync::mpsc;

        let so_path = default_saturator_lib_path();
        if !so_path.exists() {
            assert!(
                std::env::var("MANIFOLD_BLOOD_REQUIRE_NATIVE_SO").is_err(),
                "MANIFOLD_BLOOD_REQUIRE_NATIVE_SO is set, but {} does not exist",
                so_path.display()
            );
            return;
        }

        // Spawn the audio worker thread BEFORE `dlopen` (exact Gimlet P0 #4 reproducer!).
        let (ready_tx, ready_rx) = mpsc::channel::<()>();
        let (work_tx, work_rx) = mpsc::channel::<(Arc<BloodDynamicPack>, Box<dyn CustomNode>)>();

        let audio_thread = std::thread::spawn(move || {
            ready_tx.send(()).unwrap();
            let (pack, mut node) = work_rx.recv().unwrap();

            let in_l = [0.5_f32; 64];
            let in_r = [-0.5_f32; 64];
            let mut out_l = [9.0_f32; 64];
            let mut out_r = [9.0_f32; 64];
            let mut extra: Vec<Vec<f32>> = Vec::new();
            let mut in_l_arr: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
            let mut in_r_arr: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
            in_l_arr[0] = &in_l;
            in_r_arr[0] = &in_r;

            // 1. Before priming: OS TLS must be absent; calling `process()` on an unprimed
            //    audio thread MUST output clean silence and MUST NOT allocate TLS!
            assert_eq!(pack.current_thread_os_tls_allocated(), Some(false));
            {
                let mut ctx = CustomProcessCtx::new(
                    64,
                    48_000.0,
                    64,
                    1,
                    [SignalKind::Audio; MAX_CUSTOM_PORTS],
                    in_l_arr,
                    in_r_arr,
                    1,
                    [SignalKind::Audio; MAX_CUSTOM_PORTS],
                    &mut out_l,
                    &mut out_r,
                    &mut extra,
                );
                node.process(&mut ctx);
            }
            assert!(out_l.iter().all(|&v| v == 0.0));
            assert!(out_r.iter().all(|&v| v == 0.0));
            assert_eq!(
                pack.current_thread_os_tls_allocated(),
                Some(false),
                "unprimed process() must never allocate dynamic TLS on the audio thread"
            );

            // 2. Explicit off-RT thread prime materializes TLS BEFORE the RT loop starts.
            assert!(pack.prime_current_thread());
            assert_eq!(
                pack.current_thread_os_tls_allocated(),
                Some(true),
                "prime_current_thread() must materialize TLS before process()"
            );

            // 3. Subsequent `process()` runs real Blood DSP with TLS already materialized.
            {
                let mut ctx = CustomProcessCtx::new(
                    64,
                    48_000.0,
                    64,
                    1,
                    [SignalKind::Audio; MAX_CUSTOM_PORTS],
                    in_l_arr,
                    in_r_arr,
                    1,
                    [SignalKind::Audio; MAX_CUSTOM_PORTS],
                    &mut out_l,
                    &mut out_r,
                    &mut extra,
                );
                node.process(&mut ctx);
            }
            assert!(
                out_l.iter().any(|&v| v.abs() > 0.1),
                "primed audio thread must produce saturated audio"
            );
            assert_eq!(pack.current_thread_os_tls_allocated(), Some(true));
        });

        // Wait until the audio thread is alive, THEN `dlopen` the Blood `.so`.
        ready_rx.recv().unwrap();
        let pack = Arc::new(unsafe { BloodDynamicPack::open(&so_path) }.expect("dlopen Blood .so"));
        let factory = pack
            .factory("shamanic/tape-saturator")
            .expect("tape-saturator factory");
        let node = factory
            .prepare(&CustomNodeConfig::new().with("drive", 4.0), 48_000.0, 64)
            .expect("prepare on control thread");

        work_tx.send((pack, node)).unwrap();
        audio_thread.join().expect("audio thread assertions passed");
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn lowerer_translates_flat_fx_nodes_and_declines_ring_nodes() {
        let root = workspace_root();

        let mid_side_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/mid_side.rs"))
                .expect("read mid_side.rs");
        let ms_factory = manifold_pack_fx::pack::mid_side_factory();
        let ms_pkg = lower_rust_dsp_to_blood(
            &mid_side_src,
            &LowerConfig {
                struct_name: Some("MidSide"),
                ctor_args: vec![
                    CtorArgBinding {
                        config_key: Some("mode".into()),
                        default_blood: "0u32".into(),
                        blood_type: "u32".into(),
                        clamp_range: Some((0.0, 1.0)),
                    },
                    CtorArgBinding {
                        config_key: Some("width".into()),
                        default_blood: "1.0f32".into(),
                        blood_type: "f32".into(),
                        clamp_range: None,
                    },
                ],
                ..LowerConfig::for_factory("lowered_mid_side", &ms_factory)
            },
        )
        .expect("lower mid_side.rs");
        assert!(ms_pkg.lib_blood.contains("@overflow(wrap)"));
        assert!(
            ms_pkg
                .lib_blood
                .contains("@budget(max_heap_allocs: 0, max_buffer_copies: 0)")
        );
        // P0 #3 regression: root() must allocate `n` bytes (manifest_len), never hardcoded 16u64!
        assert!(
            ms_pkg.lib_blood.contains("let p = manifold_node_buffer(n)"),
            "root() must allocate full manifest length `n`"
        );

        let noise_gate_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/noise_gate.rs"))
                .expect("read noise_gate.rs");
        let ng_factory = manifold_pack_fx::pack::noise_gate_factory();
        let ng_pkg = lower_rust_dsp_to_blood(
            &noise_gate_src,
            &LowerConfig {
                struct_name: Some("NoiseGate"),
                meter_method: Some("gain_reduction_db"),
                ..LowerConfig::for_factory("lowered_noise_gate", &ng_factory)
            },
        )
        .expect("lower noise_gate.rs");
        assert!(ng_pkg.lib_blood.contains("dsp_gain_reduction_db"));

        let allpass_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/allpass.rs"))
                .expect("read allpass.rs");
        let ap_factory = manifold_pack_fx::pack::allpass_factory();
        let ap_pkg = lower_rust_dsp_to_blood(
            &allpass_src,
            &LowerConfig {
                struct_name: Some("Allpass"),
                ctor_args: vec![
                    CtorArgBinding {
                        config_key: Some("maxDelayMs".into()),
                        default_blood: "2000.0f32".into(),
                        blood_type: "f32".into(),
                        clamp_range: None,
                    },
                    CtorArgBinding {
                        config_key: None,
                        default_blood: "DEFAULTS".into(),
                        blood_type: "[f32; 2]".into(),
                        clamp_range: None,
                    },
                ],
                tail: LowerTailSpec::Seconds(4.0),
                ..LowerConfig::for_factory("lowered_allpass", &ap_factory)
            },
        )
        .expect("lower allpass.rs with Ring delay lines");
        assert!(ap_pkg.lib_blood.contains("ring_new("));
        assert!(ap_pkg.lib_blood.contains("ring_free("));
        assert!(ap_pkg.lib_blood.contains("tail_samples"));
        // P0 #6 regression: create must check `dsp_is_valid(dsp)` and unwind on Ring OOM!
        assert!(ap_pkg.lib_blood.contains("if !dsp_is_valid(dsp)"));

        let comb_src = std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/comb.rs"))
            .expect("read comb.rs");
        let comb_factory = manifold_pack_fx::pack::comb_factory();
        let comb_pkg = lower_rust_dsp_to_blood(
            &comb_src,
            &LowerConfig {
                struct_name: Some("Comb"),
                ctor_args: vec![
                    CtorArgBinding {
                        config_key: Some("maxDelayMs".into()),
                        default_blood: "2000.0f32".into(),
                        blood_type: "f32".into(),
                        clamp_range: None,
                    },
                    CtorArgBinding {
                        config_key: None,
                        default_blood: "DEFAULTS".into(),
                        blood_type: "[f32; 4]".into(),
                        clamp_range: None,
                    },
                ],
                tail: LowerTailSpec::Seconds(4.0),
                ..LowerConfig::for_factory("lowered_comb", &comb_factory)
            },
        )
        .expect("lower comb.rs with 4 Ring delay lines");
        assert!(comb_pkg.lib_blood.contains("ring_read("));

        let sd_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/stereo_delay.rs"))
                .expect("read stereo_delay.rs");
        let sd_factory = manifold_pack_fx::pack::stereo_delay_factory();
        let sd_pkg = lower_rust_dsp_to_blood(
            &sd_src,
            &LowerConfig {
                struct_name: Some("StereoDelay"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "fn_defaults()".into(),
                    blood_type: "[f32; 16]".into(),
                    clamp_range: None,
                }],
                tail: LowerTailSpec::Seconds(4.0),
                ..LowerConfig::for_factory("lowered_stereo_delay", &sd_factory)
            },
        )
        .expect("lower stereo_delay.rs with Ring + DcBlocker + soft_ceiling");
        assert!(sd_pkg.lib_blood.contains("dc_blocker_level("));
        assert!(sd_pkg.lib_blood.contains("soft_ceiling("));

        let bc_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/bitcrusher.rs"))
                .expect("read bitcrusher.rs");
        let bc_factory = manifold_pack_fx::pack::bit_crusher_factory();
        let bc_pkg = lower_rust_dsp_to_blood(
            &bc_src,
            &LowerConfig {
                struct_name: Some("BitCrusher"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 5]".into(),
                    clamp_range: None,
                }],
                ..LowerConfig::for_factory("lowered_bit_crusher", &bc_factory)
            },
        )
        .expect("lower bitcrusher.rs with sidechain bus_b logic modes");
        assert!(bc_pkg.lib_blood.contains("fn_quantize_code("));

        let conv_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/convolver.rs"))
                .expect("read convolver.rs");
        let conv_factory = manifold_pack_fx::pack::convolver_factory();
        let err = lower_rust_dsp_to_blood(
            &conv_src,
            &LowerConfig {
                struct_name: Some("Convolver"),
                ..LowerConfig::for_factory("lowered_convolver", &conv_factory)
            },
        )
        .expect_err("convolver FFT node should cleanly decline lowering");
        assert!(matches!(err, LowerError::UnsupportedFieldType { .. }));
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn lowerer_rejects_unsupported_patterns_and_preserves_range_semantics() {
        let dummy_spec = CustomNodeSpec {
            type_id: "test/synthetic".into(),
            display_name: "Synthetic".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec::float(0, "gain", "Gain", 0.0, 1.0, 0.5, "")],
        };
        let cfg = LowerConfig {
            struct_name: Some("Synth"),
            ..LowerConfig::for_spec("lowered_synth", &dummy_spec)
        };

        // 0. P0: Unsupported port specs (Partials, Ambisonics, extra outputs) MUST be declined!
        let minimal_src = r#"
            pub struct Synth { gain: f32 }
            impl Synth {
                pub fn new(_sr: f32) -> Self { Self { gain: 1.0 } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, _input: [&[f32]; 2], _output: [&mut [f32]; 2]) {}
            }
        "#;
        let partials_spec = CustomNodeSpec {
            type_id: "test/partials".into(),
            display_name: "Partials".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::partials("p_in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        };
        assert!(matches!(
            lower_rust_dsp_to_blood(
                minimal_src,
                &LowerConfig {
                    spec: &partials_spec,
                    ..cfg.clone()
                }
            ),
            Err(LowerError::UnsupportedConstruct(_))
        ));
        let foa_out_spec = CustomNodeSpec {
            type_id: "test/foa".into(),
            display_name: "FOA".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::ambisonics("foa_out")],
            parameters: vec![],
        };
        assert!(matches!(
            lower_rust_dsp_to_blood(
                minimal_src,
                &LowerConfig {
                    spec: &foa_out_spec,
                    ..cfg.clone()
                }
            ),
            Err(LowerError::UnsupportedConstruct(_))
        ));

        // 1. Inclusive loop (`..=`), exclusive `.contains()` (`0.0..1.0`), reversed slice bindings
        //    (`let [right, left] = output`), once-captured range bounds (`0..self.n`), and unequal
        //    zip lengths preserve exact Rust semantics!
        let valid_ranges_src = r#"
            pub struct Synth { gain: f32, n: usize, a: [f32; 4], b: [f32; 2] }
            impl Synth {
                pub fn new(_sample_rate: f32) -> Self { Self { gain: 0.5, n: 3, a: [0.0; 4], b: [1.0; 2] } }
                pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
                    if id == 0 && (0.0..1.0).contains(&value) { self.gain = value; true } else { false }
                }
                pub fn target_parameter(&self, id: u32) -> Option<f32> {
                    if id == 0 { Some(self.gain) } else { None }
                }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let [in_l, in_r] = input;
                    let [right, left] = output;
                    let frames = in_l.len().min(right.len());
                    let use_sidechain = self.gain > 0.25;
                    let mut scale = if use_sidechain { 1.0 } else { 0.5 };
                    for k in 0..=2 { scale += (k as f32) * 0.01; }
                    for m in 0..self.n { self.n += 1; scale += (m as f32) * 0.0; }
                    for (cur, tgt) in self.a.iter_mut().zip(self.b) { *cur += tgt; }
                    for i in 0..frames {
                        right[i] = in_l[i] * scale;
                        left[i] = in_r[i] * scale;
                    }
                }
            }
        "#;
        let pkg = lower_rust_dsp_to_blood(valid_ranges_src, &cfg).expect("lower valid ranges");
        assert!(
            pkg.lib_blood.contains("< (1.0f32)"),
            "half-open `.contains()` must emit `<`"
        );
        assert!(
            pkg.lib_blood.contains("<= __end_") && pkg.lib_blood.contains("while __more_"),
            "inclusive `0..=2` loop must emit closed-range `__more_` guard\n{}",
            pkg.lib_blood
        );
        assert!(
            pkg.lib_blood.contains("let __end_1: u64 = __self.n")
                && pkg.lib_blood.contains("while __idx_1 < __end_1"),
            "half-open loop must capture `end` once before the loop in a collision-free temp\n{}",
            pkg.lib_blood
        );
        assert!(
            pkg.lib_blood.contains("while __zi_2 < 2u64"),
            "unequal `.zip()` must iterate min(4, 2) = 2 times with a collision-free counter\n{}",
            pkg.lib_blood
        );
        assert!(
            pkg.lib_blood
                .contains("out_l.write_at(i, (in_l.read_at(i) * scale))")
                && pkg
                    .lib_blood
                    .contains("out_r.write_at(i, (in_r.read_at(i) * scale))"),
            "`let [right, left] = output` must map positional slot 0 (`right`) to `out_l` and slot 1 (`left`) to `out_r`"
        );
        assert!(
            !pkg.lib_blood.contains("__self.params[11u64]"),
            "`let use_sidechain` must lower its real AST, not hardcoded `params[11]`"
        );
        assert!(pkg.lib_blood.contains("(__self.gain > 0.25f32)"));

        // 1b. `.zip()` assigning to `self.sum` MUST lower faithfully to `__self.sum += t`
        // without corrupting `__self.cur[...]`!
        let sum_zip_src = r#"
            pub struct Synth { cur: [f32; 2], tgt: [f32; 2], sum: f32 }
            impl Synth {
                pub fn new(_sr: f32) -> Self { Self { cur: [0.0; 2], tgt: [1.0; 2], sum: 0.0 } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, _input: [&[f32]; 2], _output: [&mut [f32]; 2]) {
                    for (_c, t) in self.cur.iter_mut().zip(self.tgt) {
                        self.sum += t;
                    }
                }
            }
        "#;
        let sum_zip_pkg = lower_rust_dsp_to_blood(sum_zip_src, &cfg)
            .expect("general `.iter_mut().zip()` body must lower faithfully");
        assert!(
            sum_zip_pkg.lib_blood.contains("__self.sum += t"),
            "must emit real assignment to `__self.sum`\n{}",
            sum_zip_pkg.lib_blood
        );
        assert!(
            !sum_zip_pkg.lib_blood.contains("__self.cur[__zc_0] ="),
            "must NOT redirect `self.sum += t` into `__self.cur`\n{}",
            sum_zip_pkg.lib_blood
        );

        // 2. Prefix `.fill()` MUST clamp to `min_u64(8u64, frames)` (not all `frames`),
        //    and non-zero-start partial `.fill()` MUST be rejected with LowerError!
        let prefix_fill_src = r#"
            pub struct Synth { gain: f32 }
            impl Synth {
                pub fn new(_sr: f32) -> Self { Self { gain: 0.5 } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, _input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let [out_l, _out_r] = output;
                    out_l[..8].fill(0.0);
                }
            }
        "#;
        let prefix_fill_pkg =
            lower_rust_dsp_to_blood(prefix_fill_src, &cfg).expect("prefix fill lowers");
        assert!(
            prefix_fill_pkg
                .lib_blood
                .contains("fill_buf(out_l, min_u64(8u64, frames), 0.0f32)")
                && !prefix_fill_pkg
                    .lib_blood
                    .contains("fill_buf(out_l, frames, 0.0f32)"),
            "prefix `.fill()` must bound to min_u64(8u64, frames):\n{}",
            prefix_fill_pkg.lib_blood
        );
        let partial_fill_src = r#"
            pub struct Synth { gain: f32 }
            impl Synth {
                pub fn new(_sr: f32) -> Self { Self { gain: 0.5 } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, _input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let [out_l, _out_r] = output;
                    out_l[2..8].fill(0.0);
                }
            }
        "#;
        assert!(matches!(
            lower_rust_dsp_to_blood(partial_fill_src, &cfg),
            Err(LowerError::UnsupportedConstruct(_))
        ));

        // 3. Partial `.copy_from_slice()` MUST be rejected with LowerError!
        let partial_copy_src = r#"
            pub struct Synth { gain: f32 }
            impl Synth {
                pub fn new(_sr: f32) -> Self { Self { gain: 0.5 } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let [in_l, _in_r] = input;
                    let [out_l, _out_r] = output;
                    out_l[2..8].copy_from_slice(&in_l[2..8]);
                }
            }
        "#;
        assert!(matches!(
            lower_rust_dsp_to_blood(partial_copy_src, &cfg),
            Err(LowerError::UnsupportedConstruct(_))
        ));

        // 4. `for line in &mut self.lines` with a non-`seal` body MUST be rejected!
        let bad_ring_loop_src = r#"
            pub struct Synth { lines: [Ring; 2], clock: Clock }
            impl Synth {
                pub fn new(_sr: f32) -> Self { Self { lines: [Ring::new(64), Ring::new(64)], clock: Clock::default() } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {
                    for line in &mut self.lines {
                        line.put(self.clock, 1.0);
                    }
                }
                pub fn process_planar(&mut self, _input: [&[f32]; 2], _output: [&mut [f32]; 2]) {}
            }
        "#;
        assert!(matches!(
            lower_rust_dsp_to_blood(bad_ring_loop_src, &cfg),
            Err(LowerError::UnsupportedConstruct(_))
        ));

        // 5. P0 #2 & P1 #3:
        //    - Shadowing an output buffer binding with a local array MUST invalidate `out_r`.
        //    - Nested `{ ... }` blocks must restore outer buffer aliases on scope exit.
        //    - `let i: usize = 4; for i in 0..i` MUST evaluate `end` (`i` == 4) BEFORE introducing
        //      the loop-scoped `i` binding (4 iterations, NOT 0!).
        //    - `for i in self.advance()..self.n` MUST evaluate `start` BEFORE `end` (5 iterations).
        //    - Body-local shadowing `for k in 0..3 { let k = 10; ... }` MUST NOT corrupt the counter!
        //    - Shadowed `output` parameter (`let output: [f32; 2] = ...; let [a, b] = output;`)
        //      MUST lower as array destructuring, NOT audio output buffer aliasing!
        let shadow_src = r#"
            pub struct Synth { gain: f32, n: usize }
            impl Synth {
                pub fn new(_sr: f32) -> Self { Self { gain: 1.0, n: 4 } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {}
                fn advance(&mut self) -> usize { self.n = self.n + 1; 0 }
                pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let [_in_l, in_r] = input;
                    let [left, scratch] = output;
                    scratch.fill(0.0);
                    let mut acc: f32 = 0.0;
                    // `self.advance()` increments `self.n` from 4 -> 5 before `end` is read => 5 iterations (0..5)
                    for i in self.advance()..self.n {
                        acc += 1.0;
                        let _ = i;
                    }
                    // `let i = 4; for i in 0..i` MUST read outer `i` (4) for end => 4 iterations
                    let i: usize = 4;
                    for i in 0..i {
                        acc += 1.0;
                        let _ = i;
                    }
                    // Body-local shadowing of iterator MUST NOT corrupt the internal loop counter => 3 * 10 = 30
                    for k in 0..3 {
                        let k: usize = 10;
                        acc += k as f32;
                    }
                    // Shadowing `output` inside a nested block must lower as normal array destructuring!
                    {
                        let output: [f32; 2] = [0.25, 0.75];
                        let [a, b] = output;
                        acc += a + b;
                    }
                    {
                        let mut scratch: [f32; 32] = [0.0; 32];
                        scratch[31] = 1.0;
                        acc += scratch[31];
                    }
                    // Outer `scratch` -> `out_r` must be restored after the inner block exits!
                    scratch.copy_from_slice(in_r);
                    // Now shadow `scratch` in the outer scope as well:
                    let mut scratch: [f32; 32] = [0.0; 32];
                    scratch[31] = 0.5;
                    // Total expected `acc + scratch[31]` = 5 + 4 + 30 + 1.0 + 1.0 + 0.5 = 41.5
                    left.fill(acc + scratch[31]);
                }
            }
        "#;
        let shadow_pkg = lower_rust_dsp_to_blood(shadow_src, &cfg).expect("lower shadowed scratch");
        assert!(
            !shadow_pkg.lib_blood.contains("out_r.write_at(31"),
            "shadowed local array `scratch[31] = ...` MUST NOT write to `out_r`!\n{}",
            shadow_pkg.lib_blood
        );
        assert!(
            shadow_pkg.lib_blood.contains("scratch[31u64] = 1.0f32")
                && shadow_pkg.lib_blood.contains("scratch[31u64] = 0.5f32"),
            "shadowed local array writes must target local `scratch`\n{}",
            shadow_pkg.lib_blood
        );
        assert!(
            shadow_pkg.lib_blood.contains("out_r.write_at(__ci_")
                && shadow_pkg.lib_blood.contains(", in_r.read_at(__ci_"),
            "outer `scratch` binding must be restored after nested block exits\n{}",
            shadow_pkg.lib_blood
        );
        // `for i in self.advance()..self.n` must evaluate start BEFORE end into collision-free temps!
        let pos_start = shadow_pkg
            .lib_blood
            .find(": u64 = dsp_advance(mut __self)")
            .expect("start bound lowered");
        let pos_end = shadow_pkg
            .lib_blood
            .find(": u64 = __self.n")
            .expect("end bound lowered");
        assert!(
            pos_start < pos_end,
            "range start must be evaluated before range end in generated Blood"
        );

        // 5b. P0 #2 (closure capture shadowing): closure capturing local `scratch` MUST be rejected
        //     when `let [left, scratch] = output` rebinds `scratch` before calling `store(1.0)`!
        let closure_shadow_src = r#"
            pub struct Synth { gain: f32 }
            impl Synth {
                pub fn new(_sr: f32) -> Self { Self { gain: 1.0 } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, _input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let mut scratch: [f32; 32] = [0.0; 32];
                    let mut store = |v: f32| {
                        scratch[31] = v;
                    };
                    let [left, scratch] = output;
                    store(1.0);
                    left.fill(0.0);
                }
            }
        "#;
        assert!(
            matches!(
                lower_rust_dsp_to_blood(closure_shadow_src, &cfg),
                Err(LowerError::UnsupportedConstruct(_))
            ),
            "closure capturing shadowed local array must be rejected"
        );

        // 5c. P2: `enumerate()` loop variables shadowing reserved ABI names MUST be rejected!
        let bad_enum_src = r#"
            pub struct Synth { vals: [f32; 2] }
            impl Synth {
                pub fn new(_sr: f32) -> Self { Self { vals: [1.0, 2.0] } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, _input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let [left, _right] = output;
                    for (out_l, v) in self.vals.into_iter().enumerate() {
                        left.fill(v + out_l as f32);
                    }
                }
            }
        "#;
        assert!(matches!(
            lower_rust_dsp_to_blood(bad_enum_src, &cfg),
            Err(LowerError::UnsupportedConstruct(_))
        ));

        // 5d. P0 (transitive closure capture): nested closure expansion MUST be declined so
        //     inner closures cannot bypass outer shadowing of captured variables!
        let nested_closure_src = r#"
            pub struct Synth { gain: f32 }
            impl Synth {
                pub fn new(_sr: f32) -> Self { Self { gain: 1.0 } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, _input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let [_left, right] = output;
                    let offset: usize = 0;
                    let mut store = |v: f32| { right[offset] = v; };
                    let mut relay = |v: f32| { store(v); };
                    {
                        let offset: usize = 31;
                        relay(1.0);
                    }
                }
            }
        "#;
        assert!(
            matches!(
                lower_rust_dsp_to_blood(nested_closure_src, &cfg),
                Err(LowerError::UnsupportedConstruct(_))
            ),
            "nested closure expansion must be declined"
        );

        // 5e. P0 (indexed shadowed `input` and `key`): shadowing `input` or `key` with a local
        //     array MUST NEVER emit `in_r.read_at(...)` or `key_r.read_at(...)`!
        let shadowed_input_idx_src = r#"
            pub struct Synth { gain: f32 }
            impl Synth {
                pub fn new(_sr: f32) -> Self { Self { gain: 1.0 } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, _input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let [left, _] = output;
                    let input: [f32; 2] = [1.0, 2.0];
                    let key: [f32; 2] = [3.0, 4.0];
                    left.fill(input[1] + key[1]);
                }
            }
        "#;
        let shadowed_input_pkg = lower_rust_dsp_to_blood(shadowed_input_idx_src, &cfg)
            .expect("lower shadowed input/key 1D array");
        let pp_start = shadowed_input_pkg
            .lib_blood
            .find("fn dsp_process_planar")
            .expect("dsp_process_planar emitted");
        let pp_end = shadowed_input_pkg.lib_blood[pp_start..]
            .find("\nfn header_bytes")
            .map(|rel| pp_start + rel)
            .expect("header_bytes after dsp_process_planar");
        let pp_body = &shadowed_input_pkg.lib_blood[pp_start..pp_end];
        assert!(
            pp_body.contains("(input[1u64] + key[1u64])")
                && !pp_body.contains("in_r.read_at")
                && !pp_body.contains("key_r.read_at"),
            "shadowed `input`/`key` indexing must lower to `input[1u64] + key[1u64]`, NOT `in_r.read_at`/`key_r.read_at`:\n{pp_body}",
        );
        let shadowed_input_2d_src = r#"
            pub struct Synth { gain: f32 }
            impl Synth {
                pub fn new(_sr: f32) -> Self { Self { gain: 1.0 } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, _input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let [left, _] = output;
                    let input = [[1.0_f32; 128]; 2];
                    left.fill(input[1][127]);
                }
            }
        "#;
        match lower_rust_dsp_to_blood(shadowed_input_2d_src, &cfg) {
            Ok(p) => {
                let s = p.lib_blood.find("fn dsp_process_planar").unwrap();
                let e = p.lib_blood[s..].find("\nfn header_bytes").unwrap() + s;
                let body = &p.lib_blood[s..e];
                assert!(
                    !body.contains("in_r.read_at") && body.contains("input[1u64][127u64]"),
                    "shadowed 2D `input[1][127]` must lower to `input[1u64][127u64]`, NOT `in_r.read_at`:\n{body}",
                );
            }
            Err(LowerError::UnsupportedConstruct(_)) => {}
            Err(other) => panic!("unexpected error: {other:?}"),
        }

        // 5f. P0 (generated temporary namespace): user locals with `__` prefix MUST be rejected!
        let bad_temp_collision_src = r#"
            pub struct Synth { gain: f32 }
            impl Synth {
                pub fn new(_sr: f32) -> Self { Self { gain: 1.0 } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, _input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let [_, right] = output;
                    let __end_0: usize = 0;
                    for i in 0..right.len() {
                        right[__end_0] = i as f32;
                    }
                }
            }
        "#;
        assert!(
            matches!(
                lower_rust_dsp_to_blood(bad_temp_collision_src, &cfg),
                Err(LowerError::UnsupportedConstruct(_))
            ),
            "user local `__end_0` colliding with generated temporary namespace must be rejected"
        );

        // Locals colliding with planar ABI pointer names (`out_l`, `out_r`, `in_l`, ...) are
        // alpha-renamed in `FnScope::local_renames` so valid Rust code like `let out_l: f32 = 1.0;`
        // never shadows Blood's `out_l: MutPtr<f32>` parameter.
        let shadow_reserved_src = r#"
            pub struct Synth { gain: f32 }
            impl Synth {
                pub fn new(_sr: f32) -> Self { Self { gain: 1.0 } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, _input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let [left, _right] = output;
                    let out_l: f32 = 1.0;
                    left.fill(out_l);
                }
            }
        "#;
        let renamed_pkg = lower_rust_dsp_to_blood(shadow_reserved_src, &cfg)
            .expect("colliding planar local `out_l` should alpha-rename safely");
        assert!(
            renamed_pkg
                .lib_blood
                .contains("let __u_0_out_l: f32 = 1.0f32")
                && renamed_pkg
                    .lib_blood
                    .contains("fill_buf(out_l, frames, __u_0_out_l)"),
            "expected alpha-renamed local preserving ABI `out_l`:\n{}",
            renamed_pkg.lib_blood
        );

        // Should-fix #4: Canonical `src/lowerer/rt_mem.c` inside the crate must stay byte-identical
        // to `sdk/blood/manifold_node/c/rt_mem.c`.
        let crate_rt_mem = include_str!("lowerer/rt_mem.c");
        let sdk_rt_mem =
            std::fs::read_to_string(workspace_root().join("sdk/blood/manifold_node/c/rt_mem.c"))
                .expect("read sdk rt_mem.c");
        assert_eq!(
            crate_rt_mem, sdk_rt_mem,
            "crate and SDK rt_mem.c must stay identical"
        );

        // Executable canary regression (P0 #2): when the `blood` compiler is available,
        // compile `shadow_pkg` into a real native shared library and execute it with
        // `max_frames = 16`, verifying zero out-of-bounds write and exact expected audio
        // outputs (`out_l == 41.5`, `out_r == in_r`)!
        #[cfg(unix)]
        if let Ok(blood_bin) = std::process::Command::new("blood")
            .arg("--version")
            .output()
            .and_then(|o| {
                if o.status.success() {
                    Ok("blood")
                } else {
                    Err(std::io::Error::other("blood failed"))
                }
            })
        {
            struct DirGuard(PathBuf);
            impl Drop for DirGuard {
                fn drop(&mut self) {
                    let _ = std::fs::remove_dir_all(&self.0);
                }
            }
            let dir = std::env::temp_dir().join(format!(
                "manifold-blood-shadow-canary-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&dir).expect("create shadow canary dir");
            let _guard = DirGuard(dir.clone());
            shadow_pkg.write_to_dir(&dir).expect("write shadow_pkg");
            let ext = if cfg!(target_os = "macos") {
                "dylib"
            } else {
                "so"
            };
            let out_lib = dir.join(format!("libshadow_canary.{ext}"));
            let status = std::process::Command::new(blood_bin)
                .current_dir(&dir)
                .args([
                    "build",
                    "lowered_synth.root",
                    "--emit",
                    "cdylib",
                    "--opt",
                    "3",
                    "-o",
                ])
                .arg(&out_lib)
                .status()
                .expect("run blood build on shadow_pkg");
            assert!(status.success(), "blood build failed on lowered shadow_pkg");

            let pack = unsafe { BloodDynamicPack::open(&out_lib) }.expect("open shadow canary");
            let factory = pack.factory("test/synthetic").expect("shadow factory");
            let mut node = factory
                .prepare(&CustomNodeConfig::new(), 48_000.0, 16)
                .expect("prepare shadow canary at max_frames=16");
            let in_l = [0.25_f32; 16];
            let in_r = [0.75_f32; 16];
            let mut out_l = [0.0_f32; 16];
            let mut out_r = [0.0_f32; 16];
            let mut extra: Vec<Vec<f32>> = Vec::new();
            let mut in_l_arr: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
            let mut in_r_arr: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
            in_l_arr[0] = &in_l;
            in_r_arr[0] = &in_r;
            let mut ctx = CustomProcessCtx::new(
                16,
                48_000.0,
                16,
                1,
                [SignalKind::Audio; MAX_CUSTOM_PORTS],
                in_l_arr,
                in_r_arr,
                1,
                [SignalKind::Audio; MAX_CUSTOM_PORTS],
                &mut out_l,
                &mut out_r,
                &mut extra,
            );
            node.process(&mut ctx);
            assert!(
                out_l.iter().all(|&v| (v - 41.5).abs() < 1e-6),
                "expected out_l == 41.5 (5 + 4 + 30 + 1.0 + 1.0 + 0.5 proving range order, `0..i`, body shadowing, shadowed `output`, and shadowed `scratch[31]`), got {:?}",
                &out_l[..4]
            );
            assert!(
                out_r.iter().all(|&v| (v - 0.75).abs() < 1e-6),
                "expected restored outer scratch -> out_r == in_r (0.75), got {:?}",
                &out_r[..4]
            );
        }
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn lower_copy_helper_structs_and_multi_output_synth_generator() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();

        // 1. StereoWidener: same-file Copy helper structs (`HpCoeffs`, `HpStage`) + f64 PI/SQRT_2 + fold
        let sw_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/stereo_widener.rs"))
                .expect("read stereo_widener.rs");
        let sw_rust = manifold_pack_fx::pack::stereo_widener_factory();
        let sw_pkg = lower_rust_dsp_to_blood(
            &sw_src,
            &LowerConfig {
                struct_name: Some("StereoWidener"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 3]".into(),
                    clamp_range: None,
                }],
                meter_method: Some("correlation"),
                ..LowerConfig::for_factory("lowered_stereo_widener", &sw_rust)
            },
        )
        .expect("lower stereo_widener.rs");
        assert!(sw_pkg.lib_blood.contains("pub struct HpCoeffs"));
        assert!(sw_pkg.lib_blood.contains("pub struct HpStage"));
        assert!(sw_pkg.lib_blood.contains("fn h_HpCoeffs_butterworth_hp2"));
        assert!(sw_pkg.lib_blood.contains("fn h_HpStage_tick"));
        assert!(sw_pkg.lib_blood.contains("PI_F64"));

        // 2. ReverseDelay: same-file Copy `Grain` struct + `let Some(&(low, high)) = LIMITS.get(...) else`
        //    + mutable helper loop writeback on `continue` + `Ring::read_int` + `fast_sin_unit`
        let rd_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/reverse_delay.rs"))
                .expect("read reverse_delay.rs");
        let rd_rust = manifold_pack_fx::pack::reverse_delay_factory();
        let rd_pkg = lower_rust_dsp_to_blood(
            &rd_src,
            &LowerConfig {
                struct_name: Some("ReverseDelay"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 4]".into(),
                    clamp_range: None,
                }],
                tail: LowerTailSpec::Seconds(4.0),
                ..LowerConfig::for_factory("lowered_reverse_delay", &rd_rust)
            },
        )
        .expect("lower reverse_delay.rs");
        assert!(rd_pkg.lib_blood.contains("pub struct Grain"));
        assert!(rd_pkg.lib_blood.contains("const LIMITS: [(f32, f32); 4]"));
        assert!(rd_pkg.lib_blood.contains("fast_sin_unit("));
        assert!(rd_pkg.lib_blood.contains("ring_read_int("));
        assert!(rd_pkg.lib_blood.contains("continue"));

        // 3. ChaosOsc: 0 audio inputs (generator) + [Audio, Control] dual output + infinite tail
        let co_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-synth/src/chaos_osc.rs"))
                .expect("read chaos_osc.rs");
        let co_rust = manifold_pack_synth::pack::chaos_osc_factory();
        let co_pkg = lower_rust_dsp_to_blood(
            &co_src,
            &LowerConfig {
                struct_name: Some("ChaosOsc"),
                tail: LowerTailSpec::Infinite,
                ..LowerConfig::for_factory("lowered_chaos_osc", &co_rust)
            },
        )
        .expect("lower chaos_osc.rs");
        assert!(co_pkg.lib_blood.contains("pub struct ChaosOsc"));
        assert!(co_pkg.lib_blood.contains("0xffff_ffffu32"));
        assert!(co_pkg.lib_blood.contains("else if p == 1u64 && ch == 0u64"));
        assert!(co_pkg.lib_blood.contains("if !cv_out.is_null()"));

        // 4. Reject mismatched generator/output port shapes cleanly (e.g. [Audio, Audio] outputs)
        let bad_out_spec = CustomNodeSpec {
            type_id: "test/two-audio-out".into(),
            display_name: "Two Audio Out".into(),
            version: "0.1.0".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::audio("out1"), CustomPortSpec::audio("out2")],
            parameters: vec![],
        };
        assert!(matches!(
            lower_rust_dsp_to_blood(
                &co_src,
                &LowerConfig {
                    struct_name: Some("ChaosOsc"),
                    tail: LowerTailSpec::Infinite,
                    ..LowerConfig::for_spec("bad_out", &bad_out_spec)
                }
            ),
            Err(LowerError::UnsupportedConstruct(_))
        ));
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn lower_wave_a_foa_daw_and_filter_nodes() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();

        // 1. AnalogFilter: 4-topology ZDF filter + optional stereo FM match + nested &mut loops
        let af_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/analog_filter.rs"))
                .expect("read analog_filter.rs");
        let af_rust = manifold_pack_fx::pack::analog_filter_factory();
        let af_pkg = lower_rust_dsp_to_blood(
            &af_src,
            &LowerConfig {
                struct_name: Some("AnalogFilter"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 8]".into(),
                    clamp_range: None,
                }],
                tail: LowerTailSpec::Seconds(0.5),
                ..LowerConfig::for_factory("lowered_analog_filter", &af_rust)
            },
        )
        .expect("lower analog_filter.rs");
        assert!(af_pkg.lib_blood.contains("fast_tan("));
        assert!(af_pkg.lib_blood.contains("dsp_process_ladder24(mut "));

        // 2. Resonator: Cytomic TPT SVF + from_fn + OptHelper + dynamic stereo indexing
        let res_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/resonator.rs"))
                .expect("read resonator.rs");
        let res_rust = manifold_pack_fx::pack::resonator_factory();
        let res_pkg = lower_rust_dsp_to_blood(
            &res_src,
            &LowerConfig {
                struct_name: Some("Resonator"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 3]".into(),
                    clamp_range: None,
                }],
                tail: LowerTailSpec::Seconds(8.0),
                ..LowerConfig::for_factory("lowered_resonator", &res_rust)
            },
        )
        .expect("lower resonator.rs");
        assert!(res_pkg.lib_blood.contains("pub struct SvfCoeffs"));
        assert!(res_pkg.lib_blood.contains("(bool, SvfCoeffs)"));

        // 3. LoudnessMeter: 2D array `[[f32; 4]; 2]` + mut-ref alias + 8-band meter + f64 sum
        let lm_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-daw/src/loudness_meter.rs"))
                .expect("read loudness_meter.rs");
        let lm_rust = manifold_pack_daw::pack::loudness_meter_factory();
        let lm_pkg = lower_rust_dsp_to_blood(
            &lm_src,
            &LowerConfig {
                struct_name: Some("LoudnessMeter"),
                meter_method: Some("meter"),
                ..LowerConfig::for_factory("lowered_loudness_meter", &lm_rust)
            },
        )
        .expect("lower loudness_meter.rs");
        assert!(lm_pkg.lib_blood.contains("tp_hist: [[f32; 4]; 2]"));
        assert!(
            lm_pkg
                .lib_blood
                .contains("dsp_meter(dsp_ptr.read(), band.to_u64())")
        );
        assert!(lm_pkg.lib_blood.contains("let m_sum: f64 = 0.0"));

        // 4. ChannelStrip: 3 stereo outputs (`audio`, `auxA`, `auxB`) + tuple assignment + 5-band meter
        let cs_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-daw/src/channel_strip.rs"))
                .expect("read channel_strip.rs");
        let cs_rust = manifold_pack_daw::pack::channel_strip_factory();
        let cs_pkg = lower_rust_dsp_to_blood(
            &cs_src,
            &LowerConfig {
                struct_name: Some("ChannelStrip"),
                meter_method: Some("meter"),
                ..LowerConfig::for_factory("lowered_channel_strip", &cs_rust)
            },
        )
        .expect("lower channel_strip.rs");
        assert!(cs_pkg.lib_blood.contains("out1_l: std.ffi.MutPtr<f32>"));
        assert!(cs_pkg.lib_blood.contains("out2_r: std.ffi.MutPtr<f32>"));
        assert!(cs_pkg.lib_blood.contains("FRAC_PI_2_F32"));
        assert!(cs_pkg.lib_blood.contains("SQRT_2_F32"));

        // 5. FoaRotator & FoaDecoder: canonical 4-ch contiguous FOA Ambisonics (stride `n`)
        let fr_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-spatial/src/foa_rotator.rs"))
                .expect("read foa_rotator.rs");
        let fr_rust = manifold_pack_spatial::pack::foa_rotator_factory();
        let fr_pkg = lower_rust_dsp_to_blood(
            &fr_src,
            &LowerConfig {
                struct_name: Some("FoaRotator"),
                ..LowerConfig::for_factory("lowered_foa_rotator", &fr_rust)
            },
        )
        .expect("lower foa_rotator.rs");
        assert!(fr_pkg.lib_blood.contains("foa_in_3: std.ffi.Ptr<f32>"));
        assert!(fr_pkg.lib_blood.contains("foa_out_3: std.ffi.MutPtr<f32>"));
        assert!(fr_pkg.lib_blood.contains("+ 3u64 * n * 4u64"));

        let fd_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-spatial/src/foa_decoder.rs"))
                .expect("read foa_decoder.rs");
        let fd_rust = manifold_pack_spatial::pack::foa_decoder_factory();
        let fd_pkg = lower_rust_dsp_to_blood(
            &fd_src,
            &LowerConfig {
                struct_name: Some("FoaDecoder"),
                ..LowerConfig::for_factory("lowered_foa_decoder", &fd_rust)
            },
        )
        .expect("lower foa_decoder.rs");
        assert!(fd_pkg.lib_blood.contains("foa_in_0: std.ffi.Ptr<f32>"));
        assert!(fd_pkg.lib_blood.contains("out1_l: std.ffi.MutPtr<f32>"));
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn lower_wave_b_multi_bus_mixers_and_modal_bank() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();

        // 1. BusMixer: 8-bus bundled optional stereo inputs `[Option<[&[f32]; 2]>; 8]` + range match + `.any()`
        let bm_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-daw/src/bus_mixer.rs"))
                .expect("read bus_mixer.rs");
        let bm_rust = manifold_pack_daw::pack::bus_mixer_factory();
        let bm_pkg = lower_rust_dsp_to_blood(
            &bm_src,
            &LowerConfig {
                struct_name: Some("BusMixer"),
                meter_method: Some("meter"),
                ..LowerConfig::for_factory("lowered_bus_mixer", &bm_rust)
            },
        )
        .expect("lower bus_mixer.rs");
        assert!(bm_pkg.lib_blood.contains("in7_r: std.ffi.Ptr<f32>"));
        assert!(bm_pkg.lib_blood.contains("idx >= 0u64 && idx <= 7u64"));

        // 2. CrossfadeRouter: 4-bus bundled stereo inputs + dynamic `inputs[idx].map_or(...)`
        let cr_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-daw/src/crossfade_router.rs"))
                .expect("read crossfade_router.rs");
        let cr_rust = manifold_pack_daw::pack::crossfade_router_factory();
        let cr_pkg = lower_rust_dsp_to_blood(
            &cr_src,
            &LowerConfig {
                struct_name: Some("CrossfadeRouter"),
                ..LowerConfig::for_factory("lowered_crossfade_router", &cr_rust)
            },
        )
        .expect("lower crossfade_router.rs");
        assert!(cr_pkg.lib_blood.contains("in3_r: std.ffi.Ptr<f32>"));
        assert!(cr_pkg.lib_blood.contains("== 3u64 && !in3_l.is_null()"));

        // 3. FoaMixer: 4-bus bundled FOA inputs (16 contiguous input planes + 4 output planes) + `ow[i] += ...`
        let fm_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-spatial/src/foa_mixer.rs"))
                .expect("read foa_mixer.rs");
        let fm_rust = manifold_pack_spatial::pack::foa_mixer_factory();
        let fm_pkg = lower_rust_dsp_to_blood(
            &fm_src,
            &LowerConfig {
                struct_name: Some("FoaMixer"),
                ..LowerConfig::for_factory("lowered_foa_mixer", &fm_rust)
            },
        )
        .expect("lower foa_mixer.rs");
        assert!(fm_pkg.lib_blood.contains("foa_in3_3: std.ffi.Ptr<f32>"));
        assert!(fm_pkg.lib_blood.contains("foa_out_0.read_at("));

        // 4. ModalBank: const struct array `GEOMETRIES: [ModeTable; 6]` + `powi` + `step_by` + chained `.all()`
        let mb_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/modal_bank.rs"))
                .expect("read modal_bank.rs");
        let mb_rust = manifold_pack_fx::pack::modal_bank_factory();
        let mb_pkg = lower_rust_dsp_to_blood(
            &mb_src,
            &LowerConfig {
                struct_name: Some("ModalBank"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 8]".into(),
                    clamp_range: None,
                }],
                tail: LowerTailSpec::Seconds(6.0),
                ..LowerConfig::for_factory("lowered_modal_bank", &mb_rust)
            },
        )
        .expect("lower modal_bank.rs");
        assert!(
            mb_pkg
                .lib_blood
                .contains("const GEOMETRIES: [ModeTable; 6]")
        );
        assert!(mb_pkg.lib_blood.contains("powi_f32("));
        assert!(mb_pkg.lib_blood.contains("FRAC_PI_4_F32"));
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn lower_wave_c1_spectral_dynamics_and_modulation_nodes() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();

        // 1. MultibandDynamics: 3-band OTT compressor with helper methods & sub-block slicing
        let mbd_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/multiband_dynamics.rs"))
                .expect("read multiband_dynamics.rs");
        let mbd_rust = manifold_pack_fx::pack::multiband_dynamics_factory();
        let mbd_pkg = lower_rust_dsp_to_blood(
            &mbd_src,
            &LowerConfig {
                struct_name: Some("MultibandDynamics"),
                meter: LowerMeterSpec::Indexed("meter"),
                ..LowerConfig::for_factory("lowered_multiband_dynamics", &mbd_rust)
            },
        )
        .expect("lower multiband_dynamics.rs");
        assert!(mbd_pkg.lib_blood.contains("fn h_Biquad2_process("));
        assert!(mbd_pkg.lib_blood.contains("fn dsp_process_planar("));
        assert!(mbd_pkg.lib_blood.contains("supportsAtomicParameterCommit"));

        // 2. Vocoder: 20-band 4th-order stereo vocoder with optional modulator input (0 extra ctor args!)
        let voc_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-spectral/src/vocoder.rs"))
                .expect("read vocoder.rs");
        let voc_rust = manifold_pack_spectral::pack::vocoder_factory();
        let voc_pkg = lower_rust_dsp_to_blood(
            &voc_src,
            &LowerConfig {
                struct_name: Some("Vocoder"),
                ..LowerConfig::for_factory("lowered_vocoder", &voc_rust)
            },
        )
        .expect("lower vocoder.rs");
        assert!(voc_pkg.lib_blood.contains("sc_r: std.ffi.Ptr<f32>"));

        // 3. SpectrumAnalyzer: 8-band FFT-free filterbank meter node
        let sa_src = std::fs::read_to_string(
            root.join("crates/manifold-pack-spectral/src/spectrum_analyzer.rs"),
        )
        .expect("read spectrum_analyzer.rs");
        let sa_rust = manifold_pack_spectral::pack::spectrum_analyzer_factory();
        let sa_pkg = lower_rust_dsp_to_blood(
            &sa_src,
            &LowerConfig {
                struct_name: Some("SpectrumAnalyzer"),
                ctor_args: vec![
                    CtorArgBinding {
                        config_key: Some("sensitivity".into()),
                        default_blood: "1.0f32".into(),
                        blood_type: "f32".into(),
                        clamp_range: None,
                    },
                    CtorArgBinding {
                        config_key: Some("smoothing".into()),
                        default_blood: "0.85f32".into(),
                        blood_type: "f32".into(),
                        clamp_range: None,
                    },
                    CtorArgBinding {
                        config_key: Some("floorDb".into()),
                        default_blood: "-72.0f32".into(),
                        blood_type: "f32".into(),
                        clamp_range: None,
                    },
                ],
                meter_method: Some("band"),
                ..LowerConfig::for_factory("lowered_spectrum_analyzer", &sa_rust)
            },
        )
        .expect("lower spectrum_analyzer.rs");
        assert!(sa_pkg.lib_blood.contains("fn dsp_band("));

        // 4. ThreeBandEq: 3-band stereo EQ with module-local SILENCE + planar helper methods
        let eq3_src = std::fs::read_to_string(
            root.join("crates/manifold-pack-spectral/src/three_band_eq.rs"),
        )
        .expect("read three_band_eq.rs");
        let eq3_rust = manifold_pack_spectral::pack::three_band_eq_factory();
        let eq3_pkg = lower_rust_dsp_to_blood(
            &eq3_src,
            &LowerConfig {
                struct_name: Some("LegacyEq"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 9]".into(),
                    clamp_range: None,
                }],
                ..LowerConfig::for_factory("lowered_three_band_eq", &eq3_rust)
            },
        )
        .expect("lower three_band_eq.rs");
        assert!(eq3_pkg.lib_blood.contains("fn dsp_process_settled("));
        assert!(eq3_pkg.lib_blood.contains("fn dsp_process_gliding("));

        // 5. Phaser: const-generic 6/12-stage allpass phaser with sub-block loop & LFO
        let ph_src = std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/phaser.rs"))
            .expect("read phaser.rs");
        let ph_rust = manifold_pack_fx::pack::phaser_factory();
        let ph_pkg = lower_rust_dsp_to_blood(
            &ph_src,
            &LowerConfig {
                struct_name: Some("Phaser"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "fn_defaults()".into(),
                    blood_type: "[f32; 5]".into(),
                    clamp_range: None,
                }],
                tail: LowerTailSpec::Seconds(0.5),
                ..LowerConfig::for_factory("lowered_phaser", &ph_rust)
            },
        )
        .expect("lower phaser.rs");
        assert!(ph_pkg.lib_blood.contains("fn h_Chain_process_6("));
        assert!(ph_pkg.lib_blood.contains("fn h_Chain_process_12("));

        // 6. FrequencyShift: 12-section Hilbert SSB + QuadraturePhasor + 32-sample PDC latency
        let fs_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/frequency_shift.rs"))
                .expect("read frequency_shift.rs");
        let fs_rust = manifold_pack_fx::pack::frequency_shift_factory();
        let fs_pkg = lower_rust_dsp_to_blood(
            &fs_src,
            &LowerConfig {
                struct_name: Some("FrequencyShift"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 2]".into(),
                    clamp_range: None,
                }],
                ..LowerConfig::for_factory("lowered_frequency_shift", &fs_rust)
            },
        )
        .expect("lower frequency_shift.rs");
        assert!(fs_pkg.lib_blood.contains("fn dsp_latency_samples("));
        assert!(fs_pkg.lib_blood.contains("quad_phasor_step("));
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn lower_wave_c1b_split_fm_and_eq8_nodes() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();

        // 1. MultibandSplit: 3-band LR4 stereo crossover with 3 optional stereo outputs
        let mbs_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/multiband_split.rs"))
                .expect("read multiband_split.rs");
        let mbs_rust = manifold_pack_fx::pack::multiband_split_factory();
        let mbs_pkg = lower_rust_dsp_to_blood(
            &mbs_src,
            &LowerConfig {
                struct_name: Some("MultibandSplit"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 2]".into(),
                    clamp_range: None,
                }],
                ..LowerConfig::for_factory("lowered_multiband_split", &mbs_rust)
            },
        )
        .expect("lower multiband_split.rs");
        assert!(mbs_pkg.lib_blood.contains("out2_r: std.ffi.MutPtr<f32>"));

        // 2. HarmonicFmShifter: 12-pole Hilbert SSB + 4 optional Control CV inputs
        let hfm_src = std::fs::read_to_string(
            root.join("crates/manifold-pack-spectral/src/harmonic_fm_shifter.rs"),
        )
        .expect("read harmonic_fm_shifter.rs");
        let hfm_rust = manifold_pack_spectral::pack::harmonic_fm_shifter_factory();
        let hfm_pkg = lower_rust_dsp_to_blood(
            &hfm_src,
            &LowerConfig {
                struct_name: Some("HarmonicFmShifter"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 4]".into(),
                    clamp_range: None,
                }],
                ..LowerConfig::for_factory("lowered_harmonic_fm_shifter", &hfm_rust)
            },
        )
        .expect("lower harmonic_fm_shifter.rs");
        assert!(hfm_pkg.lib_blood.contains("cv_in_4: std.ffi.Ptr<f32>"));

        // 3. FmOperator: TX81Z 8-waveform thru-zero PM/FM operator + 4x Decimator4x
        let fmo_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-synth/src/fm_operator.rs"))
                .expect("read fm_operator.rs");
        let fmo_rust = manifold_pack_synth::pack::fm_operator_factory();
        let fmo_pkg = lower_rust_dsp_to_blood(
            &fmo_src,
            &LowerConfig {
                struct_name: Some("FmOperator"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 9]".into(),
                    clamp_range: None,
                }],
                ..LowerConfig::for_factory("lowered_fm_operator", &fmo_rust)
            },
        )
        .expect("lower fm_operator.rs");
        assert!(fmo_pkg.lib_blood.contains("decimator4x_process("));

        // 4. Eq8: 8-band Vicanek EQ with Simd4 cascade, as_chunks::<4>(), and 64-bin response meter
        let eq8_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-spectral/src/eq8.rs"))
                .expect("read eq8.rs");
        let eq8_rust = manifold_pack_spectral::pack::eq8_factory();
        let eq8_pkg = lower_rust_dsp_to_blood(
            &eq8_src,
            &LowerConfig {
                struct_name: Some("Eq8"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "fn_defaults()".into(),
                    blood_type: "[f32; 42]".into(),
                    clamp_range: None,
                }],
                meter: LowerMeterSpec::LogFreqResponse {
                    method: "response_db_at",
                    bins: 64,
                    min_hz: 20.0,
                    max_hz: 20_000.0,
                },
                ..LowerConfig::for_factory("lowered_eq8", &eq8_rust)
            },
        )
        .expect("lower eq8.rs");
        assert!(eq8_pkg.lib_blood.contains("simd4_mul_add("));
        assert!(eq8_pkg.lib_blood.contains("dsp_response_db_at("));
    }

    #[test]
    fn promotion_pack_filters_targets_rejects_traversal_and_falls_back_cleanly() {
        let dir = std::env::temp_dir().join(format!(
            "manifold-blood-pack-loader-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("create temp pack dir");
        struct DirCleanup(std::path::PathBuf);
        impl Drop for DirCleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _guard = DirCleanup(dir.clone());

        let host = DeploymentTarget::current_host();
        let other_target = if host == DeploymentTarget::LinuxX86_64 {
            "aarch64-apple-darwin"
        } else {
            "x86_64-unknown-linux-gnu"
        };

        // 1. Target-filtered + rust-kept entries load 0 libraries and record exact SkipReasons.
        let manifest = serde_json::json!({
            "schemaVersion": 1,
            "entries": [
                {
                    "typeId": "manifold/mid-side",
                    "target": host.as_str(),
                    "backend": "rust",
                    "reason": "Rust faster"
                },
                {
                    "typeId": "manifold/chaos-osc",
                    "target": other_target,
                    "backend": "blood",
                    "artifact": "liblowered_chaos_osc.so"
                }
            ]
        });
        std::fs::write(
            dir.join("promotion-manifest.json"),
            serde_json::to_string_pretty(&manifest).unwrap(),
        )
        .unwrap();
        let pack =
            unsafe { BloodPromotionPack::open_dir(&dir) }.expect("open target-filtered pack");
        assert_eq!(pack.promoted_count(), 0);
        assert_eq!(pack.loaded_library_count(), 0);
        assert_eq!(pack.skipped().len(), 2);
        assert_eq!(pack.skipped()[0].reason, SkipReason::KeptRust);
        assert_eq!(
            pack.skipped()[1].reason,
            SkipReason::DifferentTarget(other_target.to_string())
        );

        // 2. Path traversal (`../escape.so`) MUST be rejected on Blood-supported hosts.
        if host.blood_supported() {
            let evil_manifest = serde_json::json!({
                "schemaVersion": 1,
                "entries": [
                    {
                        "typeId": "blood/tape-saturator",
                        "target": host.as_str(),
                        "backend": "blood",
                        "artifact": "../escape.so"
                    }
                ]
            });
            std::fs::write(
                dir.join("promotion-manifest.json"),
                serde_json::to_string_pretty(&evil_manifest).unwrap(),
            )
            .unwrap();
            let err = unsafe { BloodPromotionPack::open_dir(&dir) }.unwrap_err();
            assert!(
                matches!(err, BloodLoadError::InvalidManifest(_)),
                "expected InvalidManifest for traversal, got {err:?}"
            );

            // 3. Lenient mode records missing artifacts as SkipReason::MissingArtifact instead of failing.
            let missing_manifest = serde_json::json!({
                "schemaVersion": 1,
                "entries": [
                    {
                        "typeId": "manifold/missing-node",
                        "target": host.as_str(),
                        "backend": "blood",
                        "artifact": "does_not_exist.so"
                    }
                ]
            });
            std::fs::write(
                dir.join("promotion-manifest.json"),
                serde_json::to_string_pretty(&missing_manifest).unwrap(),
            )
            .unwrap();
            assert!(matches!(
                unsafe { BloodPromotionPack::open_dir(&dir) },
                Err(BloodLoadError::OpenFailed(_))
            ));
            let lenient =
                unsafe { BloodPromotionPack::open_dir_lenient(&dir) }.expect("lenient open");
            assert_eq!(lenient.promoted_count(), 0);
            assert_eq!(lenient.skipped().len(), 1);
            assert!(matches!(
                lenient.skipped()[0].reason,
                SkipReason::MissingArtifact(_)
            ));
        }

        // 4. End-to-end real native `.so`/`.dylib` promotion directory + apply_overrides + spec mismatch guard.
        #[cfg(unix)]
        {
            let so_path = default_saturator_lib_path();
            if so_path.exists() {
                let filename = so_path.file_name().unwrap().to_string_lossy().into_owned();
                std::fs::copy(&so_path, dir.join(&filename)).expect("copy native blood saturator");
                let live_manifest = serde_json::json!({
                    "schemaVersion": 1,
                    "entries": [
                        {
                            "typeId": "shamanic/tape-saturator",
                            "target": host.as_str(),
                            "backend": "blood",
                            "artifact": filename
                        },
                        {
                            "typeId": "manifold/mid-side",
                            "target": host.as_str(),
                            "backend": "rust"
                        }
                    ]
                });
                std::fs::write(
                    dir.join("promotion-manifest.json"),
                    serde_json::to_string_pretty(&live_manifest).unwrap(),
                )
                .unwrap();

                let pack = unsafe { BloodPromotionPack::open_dir(&dir) }.expect("open live pack");
                assert_eq!(pack.promoted_count(), 1);
                assert_eq!(pack.loaded_library_count(), 1);
                assert_eq!(pack.promoted_type_ids(), vec!["shamanic/tape-saturator"]);

                // Prime a background worker thread cleanly before audio processing.
                let prime_pack_ok =
                    std::thread::scope(|s| s.spawn(|| pack.prime_current_thread()).join().unwrap());
                assert!(prime_pack_ok.is_ok(), "worker thread priming failed");

                // Apply override into an existing registry containing a Rust node with matching spec.
                let mut reg = NodeRegistry::new();
                let matching_spec = pack
                    .factory("shamanic/tape-saturator")
                    .expect("factory")
                    .spec()
                    .clone();
                reg.register(RefGainFactory::clean_with_spec(matching_spec.clone()))
                    .expect("register placeholder rust factory");
                let applied = pack
                    .apply_overrides(&mut reg)
                    .expect("apply matching Blood override");
                assert_eq!(applied, vec!["shamanic/tape-saturator"]);
                assert!(reg.contains("shamanic/tape-saturator"));

                // Mismatched existing spec MUST fail closed!
                let mut bad_reg = NodeRegistry::new();
                let mut mismatched_spec = matching_spec;
                mismatched_spec.parameters.pop();
                bad_reg
                    .register(RefGainFactory::clean_with_spec(mismatched_spec))
                    .expect("register mismatched spec");
                assert!(matches!(
                    pack.apply_overrides(&mut bad_reg),
                    Err(BloodLoadError::InvalidManifest(_))
                ));
            }
        }
        #[cfg(not(unix))]
        if !host.blood_supported() {
            let unsupported_manifest = serde_json::json!({
                "schemaVersion": 1,
                "entries": [
                    {
                        "typeId": "shamanic/tape-saturator",
                        "target": host.as_str(),
                        "backend": "blood",
                        "artifact": "blood_tape_saturator.dll"
                    }
                ]
            });
            std::fs::write(
                dir.join("promotion-manifest.json"),
                serde_json::to_string_pretty(&unsupported_manifest).unwrap(),
            )
            .unwrap();
            let pack =
                unsafe { BloodPromotionPack::open_dir(&dir) }.expect("unsupported target fallback");
            assert_eq!(pack.promoted_count(), 0);
            assert_eq!(pack.skipped().len(), 1);
            assert_eq!(
                pack.skipped()[0].reason,
                SkipReason::TargetUnsupported(host)
            );
        }
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn grug_round1_regressions_capabilities_optional_ports_and_ast_safety() {
        let root = workspace_root();

        // 1. P0 #1: Optional ports emit `manifold_node_set_port_masks` and pass `null` when
        //    disconnected (`Vocoder` optional modulator, `FmOperator` optional sync/pm).
        let voc_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-spectral/src/vocoder.rs"))
                .expect("read vocoder.rs");
        let voc_rust = manifold_pack_spectral::pack::vocoder_factory();
        let voc_pkg = lower_rust_dsp_to_blood(
            &voc_src,
            &LowerConfig {
                struct_name: Some("Vocoder"),
                ..LowerConfig::for_factory("lowered_vocoder", &voc_rust)
            },
        )
        .expect("lower vocoder");
        assert!(voc_pkg.lib_blood.contains("manifold_node_set_port_masks"));
        assert!(voc_pkg.lib_blood.contains("std.ffi.Ptr.null<f32>()"));

        // P0 #7: Wrong constructor arity must fail cleanly with `LowerError`.
        let bad_ctor = lower_rust_dsp_to_blood(
            &voc_src,
            &LowerConfig {
                struct_name: Some("Vocoder"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "0.0f32".into(),
                    blood_type: "f32".into(),
                    clamp_range: None,
                }],
                ..LowerConfig::for_factory("lowered_vocoder_bad", &voc_rust)
            },
        );
        assert!(
            matches!(bad_ctor, Err(LowerError::UnsupportedConstruct(_))),
            "wrong ctor arity must fail lowering"
        );

        // 2. P0 #2: Nested `capabilities` + `alwaysActive` round-trip through manifest parser
        //    and oracle fails closed on mismatch!
        let sa_src = std::fs::read_to_string(
            root.join("crates/manifold-pack-spectral/src/spectrum_analyzer.rs"),
        )
        .expect("read spectrum_analyzer.rs");
        let sa_rust = manifold_pack_spectral::pack::spectrum_analyzer_factory();
        let sa_pkg = lower_rust_dsp_to_blood(
            &sa_src,
            &LowerConfig {
                struct_name: Some("SpectrumAnalyzer"),
                ctor_args: vec![
                    CtorArgBinding {
                        config_key: Some("sensitivity".into()),
                        default_blood: "1.0f32".into(),
                        blood_type: "f32".into(),
                        clamp_range: None,
                    },
                    CtorArgBinding {
                        config_key: Some("smoothing".into()),
                        default_blood: "0.85f32".into(),
                        blood_type: "f32".into(),
                        clamp_range: None,
                    },
                    CtorArgBinding {
                        config_key: Some("floorDb".into()),
                        default_blood: "-72.0f32".into(),
                        blood_type: "f32".into(),
                        clamp_range: None,
                    },
                ],
                meter_method: Some("band"),
                ..LowerConfig::for_factory("lowered_sa", &sa_rust)
            },
        )
        .expect("lower spectrum_analyzer");
        assert!(sa_pkg.lib_blood.contains("\\\"alwaysActive\\\":true"));

        // Verify `parse_manifest_specs` parses canonical nested `capabilities` + `alwaysActive`.
        let manifest_json = r#"{
            "schemaVersion": 1,
            "nodes": [{
                "typeId": "test/cap-node",
                "displayName": "Cap Node",
                "version": "0.1.0",
                "inputs": [{"name": "in", "signal": "audio"}],
                "outputs": [{"name": "out", "signal": "audio"}],
                "parameters": [],
                "alwaysActive": true,
                "capabilities": {
                    "transfersLiveState": true,
                    "supportsAtomicParameterCommit": true
                }
            }]
        }"#;
        let parsed = parse_manifest_specs(manifest_json).expect("parse nested capabilities");
        assert_eq!(parsed.len(), 1);
        assert!(parsed[0].always_active);
        assert!(parsed[0].capabilities.transfers_live_state);
        assert!(parsed[0].capabilities.supports_atomic_parameter_commit);

        // Verify `oracle::evaluate_equivalence` fails closed when `always_active` or `capabilities` differ!
        struct CapOverrideFactory {
            inner: RefGainFactory,
            caps: NodeCapabilities,
            always_active: bool,
        }
        impl CustomNodeFactory for CapOverrideFactory {
            fn spec(&self) -> &CustomNodeSpec {
                self.inner.spec()
            }
            fn capabilities(&self) -> NodeCapabilities {
                self.caps
            }
            fn always_active(&self) -> bool {
                self.always_active
            }
            fn prepare(
                &self,
                config: &CustomNodeConfig,
                sample_rate: f32,
                max_frames: usize,
            ) -> Result<Box<dyn CustomNode>, manifold_node::GraphError> {
                self.inner.prepare(config, sample_rate, max_frames)
            }
        }
        let ref_active = CapOverrideFactory {
            inner: RefGainFactory::clean(),
            caps: NodeCapabilities::NONE,
            always_active: true,
        };
        let cand_inactive = CapOverrideFactory {
            inner: RefGainFactory::clean(),
            caps: NodeCapabilities::NONE,
            always_active: false,
        };
        let rep = evaluate_equivalence(
            &ref_active,
            &cand_inactive,
            48_000.0,
            OracleThresholds::default(),
        );
        assert!(
            !rep.passed,
            "oracle must fail closed on always_active mismatch"
        );

        let ref_atomic = CapOverrideFactory {
            inner: RefGainFactory::clean(),
            caps: NodeCapabilities {
                supports_atomic_parameter_commit: true,
                ..NodeCapabilities::NONE
            },
            always_active: false,
        };
        let rep_caps = evaluate_equivalence(
            &ref_atomic,
            &cand_inactive,
            48_000.0,
            OracleThresholds::default(),
        );
        assert!(
            !rep_caps.passed,
            "oracle must fail closed on capabilities mismatch"
        );

        // 3. P0 #3: `lower_local` AST safety — never silently drop conditions or bodies!
        let dummy_spec = CustomNodeSpec {
            type_id: "test/ast-safety".into(),
            display_name: "AstSafety".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec::float(0, "p", "P", 0.0, 1.0, 0.5, "")],
        };
        let base_cfg = LowerConfig {
            struct_name: Some("AstNode"),
            ..LowerConfig::for_spec("lowered_ast", &dummy_spec)
        };

        // 3a. Conditional input alias `let src = if self.swap { in_r } else { in_l };` MUST
        //     preserve the runtime `if __self.swap` branch!
        let cond_alias_src = r#"
            pub struct AstNode { swap: bool }
            impl AstNode {
                pub fn new(_sr: f32) -> Self { Self { swap: false } }
                pub fn set_parameter(&mut self, id: u32, v: f32) -> bool { if id == 0 { self.swap = v >= 0.5; true } else { false } }
                pub fn target_parameter(&self, id: u32) -> Option<f32> { if id == 0 { Some(if self.swap { 1.0 } else { 0.0 }) } else { None } }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let [in_l, in_r] = input;
                    let [out_l, out_r] = output;
                    let frames = in_l.len().min(out_l.len());
                    let src = if self.swap { in_r } else { in_l };
                    for i in 0..frames {
                        out_l[i] = src[i];
                        out_r[i] = src[i];
                    }
                }
            }
        "#;
        let cond_pkg = lower_rust_dsp_to_blood(cond_alias_src, &base_cfg)
            .expect("conditional input alias lowers");
        assert!(
            cond_pkg
                .lib_blood
                .contains("if __self.swap { in_r } else { in_l }"),
            "conditional input alias must preserve runtime branch"
        );

        // 3b. Non-zeroing closure on `&mut Option<&mut [&mut [f32]]>` MUST NOT be hijacked into fill(0.0)!
        let bad_zero_band_src = r#"
            pub struct AstNode { gain: f32 }
            impl AstNode {
                pub fn new(_sr: f32) -> Self { Self { gain: 0.5 } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, _input: &[&[f32]], mut out_band: Option<&mut [&mut [f32]]>) {
                    let scale_band = |band: &mut Option<&mut [&mut [f32]]>| {
                        if let Some(out) = band.as_deref_mut() {
                            for ch in out.iter_mut() {
                                ch.fill(0.5);
                            }
                        }
                    };
                    scale_band(&mut out_band);
                }
            }
        "#;
        assert!(
            lower_rust_dsp_to_blood(bad_zero_band_src, &base_cfg).is_err(),
            "non-zeroing closure on `&mut Option<&mut [&mut [f32]]>` must be rejected"
        );

        // 4. P0 #5: `continue` inside writeback loop and `break` inside `.chain()` must be rejected!
        let bad_continue_writeback_src = r#"
            pub struct AstNode { arr: [f32; 4] }
            impl AstNode {
                pub fn new(_sr: f32) -> Self { Self { arr: [0.0; 4] } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let [in_l, _] = input;
                    let [out_l, out_r] = output;
                    for s in self.arr.iter_mut() {
                        *s += 1.0;
                        if *s > 0.5 { continue; }
                        *s *= 0.5;
                    }
                    let frames = in_l.len().min(out_l.len());
                    for i in 0..frames {
                        out_l[i] = self.arr[0];
                        out_r[i] = self.arr[1];
                    }
                }
            }
        "#;
        let ok_continue_in_place = lower_rust_dsp_to_blood(bad_continue_writeback_src, &base_cfg)
            .expect("zero-copy in-place iter_mut supports continue safely");
        assert!(
            ok_continue_in_place.lib_blood.contains("__self.arr[__cur_")
                && !ok_continue_in_place.lib_blood.contains("let s: f32 ="),
            "iter_mut must mutate in place with zero value-copy writeback so continue is sound:\n{}",
            ok_continue_in_place.lib_blood
        );
        let bad_continue_flatten_src = r#"
            pub struct AstNode { arr: [[f32; 2]; 2] }
            impl AstNode {
                pub fn new(_sr: f32) -> Self { Self { arr: [[0.0; 2]; 2] } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let [in_l, _] = input;
                    let [out_l, out_r] = output;
                    for s in self.arr.iter_mut().flatten() {
                        *s += 1.0;
                        if *s > 0.5 { continue; }
                        *s *= 0.5;
                    }
                    let frames = in_l.len().min(out_l.len());
                    for i in 0..frames { out_l[i] = self.arr[0][0]; out_r[i] = self.arr[1][0]; }
                }
            }
        "#;
        assert!(
            lower_rust_dsp_to_blood(bad_continue_flatten_src, &base_cfg).is_err(),
            "`continue` inside writeback iter_mut().flatten() loop must be rejected"
        );

        let bad_chain_break_src = r#"
            pub struct AstNode { a: [f32; 2], b: [f32; 2] }
            impl AstNode {
                pub fn new(_sr: f32) -> Self { Self { a: [1.0; 2], b: [2.0; 2] } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let [in_l, _] = input;
                    let [out_l, out_r] = output;
                    let mut sum = 0.0f32;
                    for &x in self.a.iter().chain(self.b.iter()) {
                        sum += x;
                        if sum > 0.5 { break; }
                    }
                    let frames = in_l.len().min(out_l.len());
                    for i in 0..frames { out_l[i] = sum; out_r[i] = sum; }
                }
            }
        "#;
        assert!(
            lower_rust_dsp_to_blood(bad_chain_break_src, &base_cfg).is_err(),
            "`break` inside multi-loop `.chain()` must be rejected"
        );

        // 5. P0 #6: Guarded `Pat::Ident` catch-all match arm binds `v` BEFORE evaluating guard!
        let guarded_match_src = r#"
            pub struct AstNode { mode: u32 }
            impl AstNode {
                pub fn new(_sr: f32) -> Self { Self { mode: 0 } }
                pub fn set_parameter(&mut self, id: u32, v: f32) -> bool {
                    self.mode = match id {
                        0 => 1,
                        v if v > 2 => v + 1,
                        _ => 0,
                    };
                    v.is_finite()
                }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.mode as f32) }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let [in_l, in_r] = input;
                    let [out_l, out_r] = output;
                    let frames = in_l.len().min(out_l.len());
                    for i in 0..frames { out_l[i] = in_l[i]; out_r[i] = in_r[i]; }
                }
            }
        "#;
        let gm_pkg = lower_rust_dsp_to_blood(guarded_match_src, &base_cfg)
            .expect("guarded Pat::Ident catch-all match lowers");
        let bind_pos = gm_pkg.lib_blood.find("let v: u32 = id").expect("binds v");
        let guard_pos = gm_pkg
            .lib_blood
            .find("if (v > 2u32)")
            .expect("evaluates guard");
        assert!(
            bind_pos < guard_pos,
            "guarded Pat::Ident arm must bind `v` BEFORE evaluating `if (v > 2u32)`"
        );

        // 6. P1 #10: `transfers_live_state: true` on a `Ring`-owning node MUST be rejected!
        let ap_src = std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/allpass.rs"))
            .expect("read allpass.rs");
        let ap_rust = manifold_pack_fx::pack::allpass_factory();
        let bad_ring_live = lower_rust_dsp_to_blood(
            &ap_src,
            &LowerConfig {
                struct_name: Some("Allpass"),
                ctor_args: vec![
                    CtorArgBinding {
                        config_key: Some("maxDelayMs".into()),
                        default_blood: "2000.0f32".into(),
                        blood_type: "f32".into(),
                        clamp_range: None,
                    },
                    CtorArgBinding {
                        config_key: None,
                        default_blood: "DEFAULTS".into(),
                        blood_type: "[f32; 2]".into(),
                        clamp_range: None,
                    },
                ],
                capabilities: NodeCapabilities {
                    transfers_live_state: true,
                    ..NodeCapabilities::NONE
                },
                ..LowerConfig::for_factory("lowered_allpass_bad_live", &ap_rust)
            },
        );
        assert!(
            matches!(bad_ring_live, Err(LowerError::UnsupportedConstruct(_))),
            "Ring-owning node must reject raw POD transfers_live_state"
        );
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn lower_wave_c2_formant_and_oversampled_nonlinear_nodes() {
        let root = workspace_root();

        // 1. FormantFilter: 3-band vowel filter with ADAA saturation + loudness tracking
        let ff_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/formant_filter.rs"))
                .expect("read formant_filter.rs");
        let ff_rust = manifold_pack_fx::pack::formant_filter_factory();
        let ff_pkg = lower_rust_dsp_to_blood(
            &ff_src,
            &LowerConfig {
                struct_name: Some("FormantFilter"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 5]".into(),
                    clamp_range: None,
                }],
                ..LowerConfig::for_factory("lowered_formant_filter", &ff_rust)
            },
        )
        .expect("lower formant_filter.rs");
        assert!(ff_pkg.lib_blood.contains("adaa_"));

        // 2. Distortion: ADAA tube saturator wrapped in OversampleStage (2x) + live state handoff
        let dist_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/distortion.rs"))
                .expect("read distortion.rs");
        let dist_rust = manifold_pack_fx::pack::distortion_factory();
        let dist_pkg = lower_rust_dsp_to_blood_oversampled(
            &dist_src,
            &LowerConfig {
                struct_name: Some("Distortion"),
                ctor_args: vec![
                    CtorArgBinding {
                        config_key: None,
                        default_blood: "4.0f32".into(),
                        blood_type: "f32".into(),
                        clamp_range: None,
                    },
                    CtorArgBinding {
                        config_key: None,
                        default_blood: "0.7f32".into(),
                        blood_type: "f32".into(),
                        clamp_range: None,
                    },
                    CtorArgBinding {
                        config_key: None,
                        default_blood: "0.8f32".into(),
                        blood_type: "f32".into(),
                        clamp_range: None,
                    },
                ],
                ..LowerConfig::for_factory("lowered_distortion", &dist_rust)
            },
            2,
        )
        .expect("lower distortion.rs oversampled");
        assert!(dist_pkg.lib_blood.contains("Oversampler2x"));
        assert!(dist_pkg.lib_blood.contains("manifold_node_export_state"));

        // 3. WaveShaper: 7-curve ADAA wave shaper wrapped in OversampleStage (2x)
        let ws_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/waveshaper.rs"))
                .expect("read waveshaper.rs");
        let ws_rust = manifold_pack_fx::pack::wave_shaper_factory();
        let ws_pkg = lower_rust_dsp_to_blood_oversampled(
            &ws_src,
            &LowerConfig {
                struct_name: Some("WaveShaper"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 7]".into(),
                    clamp_range: None,
                }],
                ..LowerConfig::for_factory("lowered_wave_shaper", &ws_rust)
            },
            2,
        )
        .expect("lower waveshaper.rs oversampled");
        assert!(ws_pkg.lib_blood.contains("Oversampler2x"));
        assert!(ws_pkg.lib_blood.contains("manifold_node_export_state"));

        // 4. Wavefolder: 4-topology ADAA2 wavefolder wrapped in OversampleStage (2x)
        let wf_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/wavefolder.rs"))
                .expect("read wavefolder.rs");
        let wf_rust = manifold_pack_fx::pack::wavefolder_factory();
        let wf_pkg = lower_rust_dsp_to_blood_oversampled(
            &wf_src,
            &LowerConfig {
                struct_name: Some("Wavefolder"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 5]".into(),
                    clamp_range: None,
                }],
                ..LowerConfig::for_factory("lowered_wavefolder", &wf_rust)
            },
            2,
        )
        .expect("lower wavefolder.rs oversampled");
        assert!(wf_pkg.lib_blood.contains("Oversampler2x"));
        assert!(wf_pkg.lib_blood.contains("manifold_node_export_state"));
        assert!(!wf_pkg.lib_blood.contains("pub struct Instance {"));
        assert!(
            wf_pkg
                .lib_blood
                .contains("dsp_transfer_state_from(mut dsp, prev)")
        );
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn round2_audit_regressions_and_wave_d_nodes() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();

        // 1. All 3 canonical rt_mem.c copies must remain byte-identical and 16-byte aligned.
        let rt_lowerer = std::fs::read(root.join("crates/manifold-blood/src/lowerer/rt_mem.c"))
            .expect("read lowerer rt_mem.c");
        let rt_sdk = std::fs::read(root.join("sdk/blood/manifold_node/c/rt_mem.c"))
            .expect("read sdk rt_mem.c");
        let rt_pkg = std::fs::read(root.join("packages/manifold/runtime/blood-sdk/c/rt_mem.c"))
            .expect("read pkg rt_mem.c");
        assert_eq!(rt_lowerer, rt_sdk, "lowerer and sdk rt_mem.c drifted");
        assert_eq!(rt_lowerer, rt_pkg, "lowerer and package rt_mem.c drifted");

        let stereo_spec = CustomNodeSpec {
            type_id: "test/round2-reg".into(),
            display_name: "Round2".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        };

        // 2. First-arm guarded `Pat::Ident` catch-all match opens a block scope so `v` never leaks
        //    into the enclosing scope, AND range `for` loop scoping does not leak subslice aliases.
        let scoped_src = r#"
pub struct ScopedTest {
    mode: usize,
}
impl ScopedTest {
    pub fn new(_sample_rate: f32) -> Self {
        Self { mode: 1 }
    }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let mut scale = 0.0f32;
        match self.mode {
            v if v > 0 => { scale = v as f32; }
            _ => { scale = 0.5; }
        }
        let v: f32 = 2.0;
        for _ in 0..1 {
            let sub = &in_l[0..frames];
            for i in 0..frames {
                out_l[i] = sub[i] * scale;
            }
        }
        let sub: f32 = v * 0.25;
        for i in 0..frames {
            out_r[i] = in_r[i] * sub;
        }
    }
}
"#;
        let scoped_pkg = lower_rust_dsp_to_blood(
            scoped_src,
            &LowerConfig {
                struct_name: Some("ScopedTest"),
                ..LowerConfig::for_spec("lowered_scoped_test", &stereo_spec)
            },
        )
        .expect("lower guarded-match and range-scope test");
        assert!(
            scoped_pkg.lib_blood.contains("let sub: f32 ="),
            "outer `let sub: f32` must not be corrupted by inner loop subslice alias"
        );
        // The first-arm guarded `v if v > 0` must be enclosed in its own `{ let v: u64 = ... }`.
        assert!(
            scoped_pkg.lib_blood.contains("{\n        let v: u64 =")
                || scoped_pkg.lib_blood.contains("{\n            let v: u64 ="),
            "first-arm guarded Pat::Ident match arm must open a block scope"
        );

        // 3. `transfers_live_state: true` MUST fail closed when the DSP struct lacks a
        //    `transfer_state_from` / `transfer_processing_state_from` method.
        let mut live_cfg = LowerConfig {
            struct_name: Some("ScopedTest"),
            ..LowerConfig::for_spec("lowered_missing_transfer", &stereo_spec)
        };
        live_cfg.capabilities = manifold_node::NodeCapabilities {
            transfers_live_state: true,
            ..manifold_node::NodeCapabilities::NONE
        };
        assert!(
            matches!(
                lower_rust_dsp_to_blood(scoped_src, &live_cfg),
                Err(LowerError::UnsupportedConstruct(_))
            ),
            "transfers_live_state without transfer_*state_from must fail closed"
        );

        // 4. Post-lowering prelude usage detection catches glob-imported ADAA helpers without
        //    relying on explicit item names in `use` statements.
        let glob_adaa_src = r#"
use crate::adaa::*;
pub struct GlobAdaa {
    shaper: Shaper,
}
impl GlobAdaa {
    pub fn new(_sample_rate: f32) -> Self {
        Self { shaper: Shaper::new() }
    }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) { self.shaper.reset(); }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        for i in 0..frames {
            out_l[i] = self.shaper.process(Curve::Soft, in_l[i], 1.0, 0.0);
            out_r[i] = in_r[i];
        }
    }
}
"#;
        let glob_pkg = lower_rust_dsp_to_blood(
            glob_adaa_src,
            &LowerConfig {
                struct_name: Some("GlobAdaa"),
                ..LowerConfig::for_spec("lowered_glob_adaa", &stereo_spec)
            },
        )
        .expect("lower glob-imported ADAA");
        assert!(
            glob_pkg.lib_blood.contains("pub struct Shaper"),
            "post-lowering prelude detection must include BLOOD_ADAA_HELPERS under glob imports"
        );

        // 5. Wave D: `chorus` (sub-block stereo planar helper + Ring::read_glide/put_block)
        //    and `multitap-delay` (FixedTap + Ring::accumulate_tap + .map() element inference).
        let ch_src = std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/chorus.rs"))
            .expect("read chorus.rs");
        let ch_rust = manifold_pack_fx::pack::chorus_factory();
        let ch_pkg = lower_rust_dsp_to_blood(
            &ch_src,
            &LowerConfig {
                struct_name: Some("Chorus"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 7]".into(),
                    clamp_range: None,
                }],
                tail: LowerTailSpec::Seconds(0.5),
                ..LowerConfig::for_factory("lowered_chorus", &ch_rust)
            },
        )
        .expect("lower chorus.rs");
        assert!(ch_pkg.lib_blood.contains("fn dsp_process_chunk("));
        assert!(ch_pkg.lib_blood.contains("ring_read_glide_32("));

        let mt_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/multitap_delay.rs"))
                .expect("read multitap_delay.rs");
        let mt_rust = manifold_pack_fx::pack::multitap_delay_factory();
        let mt_pkg = lower_rust_dsp_to_blood(
            &mt_src,
            &LowerConfig {
                struct_name: Some("MultitapDelay"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 27]".into(),
                    clamp_range: None,
                }],
                tail: LowerTailSpec::Seconds(4.0),
                ..LowerConfig::for_factory("lowered_multitap_delay", &mt_rust)
            },
        )
        .expect("lower multitap_delay.rs");
        assert!(mt_pkg.lib_blood.contains("pub struct FixedTap"));
        assert!(mt_pkg.lib_blood.contains("ring_accumulate_tap_32("));
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn round3_audit_regressions_and_wave_e_lowering() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let stereo_spec = manifold_node::CustomNodeSpec {
            type_id: "test/round3".into(),
            display_name: "Round3".into(),
            version: "0.1.0".into(),
            inputs: vec![manifold_node::CustomPortSpec::audio("audio")],
            outputs: vec![manifold_node::CustomPortSpec::audio("out")],
            parameters: vec![],
        };

        // P0 #1: `is_multiple_of` must guard divisor == 0 (and i32::MIN % -1) without bare `%`.
        let mult_src = r#"
pub struct MultNode {
    d_u: usize,
    d_i: i32,
}
impl MultNode {
    pub fn new(_sample_rate: f32) -> Self { Self { d_u: 0, d_i: -1 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let a = frames.is_multiple_of(self.d_u);
        let b = (i32::MIN).is_multiple_of(self.d_i);
        let g = if a || b { 1.0 } else { 0.5 };
        for i in 0..frames {
            out_l[i] = in_l[i] * g;
            out_r[i] = in_r[i] * g;
        }
    }
}
"#;
        let mult_pkg = lower_rust_dsp_to_blood(
            mult_src,
            &LowerConfig {
                struct_name: Some("MultNode"),
                ..LowerConfig::for_spec("lowered_mult_guard", &stereo_spec)
            },
        )
        .expect("lower is_multiple_of guards");
        assert!(
            mult_pkg.lib_blood.contains("== 0u64") && mult_pkg.lib_blood.contains("== -1i32"),
            "is_multiple_of must guard divisor==0 and signed -1 overflow"
        );

        // P0 #2: POD byte-copy node declaring `transfer_state_from(&mut self, &mut Self)` MUST fail closed.
        let pod_mut_transfer_src = r#"
pub struct PodMutTransfer { x: f32 }
impl PodMutTransfer {
    pub fn new(_sr: f32) -> Self { Self { x: 0.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) { self.x = 0.0; }
    pub fn transfer_state_from(&mut self, previous: &mut Self) -> bool {
        self.x = previous.x;
        true
    }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        for i in 0..frames {
            out_l[i] = in_l[i] + self.x;
            out_r[i] = in_r[i];
        }
    }
}
"#;
        let mut live_pod_cfg = LowerConfig {
            struct_name: Some("PodMutTransfer"),
            ..LowerConfig::for_spec("lowered_pod_mut_transfer", &stereo_spec)
        };
        live_pod_cfg.capabilities.transfers_live_state = true;
        assert!(
            matches!(
                lower_rust_dsp_to_blood(pod_mut_transfer_src, &live_pod_cfg),
                Err(LowerError::UnsupportedConstruct(_))
            ),
            "POD byte-copy node with &mut Self transfer_state_from must fail closed"
        );

        // P0 #3: STATE_SCHEMA must change when nested HelperStructInfo fields change.
        let mk_helper_schema_src = |field_b_ty: &str| {
            format!(
                r#"
#[derive(Clone, Copy)]
struct Inner {{ a: f32, b: {field_b_ty} }}
pub struct SchemaNode {{ inner: Inner }}
impl SchemaNode {{
    pub fn new(_sr: f32) -> Self {{ Self {{ inner: Inner {{ a: 0.0, b: 0 as {field_b_ty} }} }} }}
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool {{ false }}
    pub fn target_parameter(&self, _id: u32) -> Option<f32> {{ None }}
    pub fn reset(&mut self) {{}}
    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {{
        self.inner = previous.inner;
        true
    }}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {{
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        for i in 0..frames {{
            out_l[i] = in_l[i] + self.inner.a;
            out_r[i] = in_r[i];
        }}
    }}
}}
"#
            )
        };
        let mut schema_cfg = LowerConfig {
            struct_name: Some("SchemaNode"),
            ..LowerConfig::for_spec("lowered_schema_node", &stereo_spec)
        };
        schema_cfg.capabilities.transfers_live_state = true;
        let pkg_f32 = lower_rust_dsp_to_blood(&mk_helper_schema_src("f32"), &schema_cfg)
            .expect("lower schema f32");
        let pkg_f64 = lower_rust_dsp_to_blood(&mk_helper_schema_src("f64"), &schema_cfg)
            .expect("lower schema f64");
        let extract_schema = |src: &str| -> String {
            src.lines()
                .find(|l| l.starts_with("const STATE_SCHEMA:"))
                .expect("STATE_SCHEMA line")
                .to_string()
        };
        let s1 = extract_schema(&pkg_f32.lib_blood);
        let s2 = extract_schema(&pkg_f64.lib_blood);
        assert_ne!(
            s1, s2,
            "STATE_SCHEMA must reflect nested helper field layout changes"
        );
        assert!(!s1.contains("0x0000000000000000u64"));

        // P1 #4: Unrolled stereo 0b-pair loop rejects `break`, and `return` inside iter_mut flushes writeback.
        let break_unroll_src = r#"
pub struct BreakPair { g: f32 }
impl BreakPair {
    pub fn new(_sr: f32) -> Self { Self { g: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        for (ch, (src, dst)) in [(in_l, out_l), (in_r, out_r)].into_iter().enumerate() {
            if ch == 1 { break; }
            for i in 0..frames { dst[i] = src[i] * self.g; }
        }
    }
}
"#;
        assert!(
            matches!(
                lower_rust_dsp_to_blood(
                    break_unroll_src,
                    &LowerConfig {
                        struct_name: Some("BreakPair"),
                        ..LowerConfig::for_spec("lowered_break_pair", &stereo_spec)
                    }
                ),
                Err(LowerError::UnsupportedConstruct(_))
            ),
            "break inside unrolled stereo 0b-pair loop must be rejected"
        );

        let early_ret_wb_src = r#"
pub struct EarlyRetWb { vals: [f32; 4] }
impl EarlyRetWb {
    pub fn new(_sr: f32) -> Self { Self { vals: [0.0; 4] } }
    pub fn set_parameter(&mut self, id: u32, v: f32) -> bool {
        for (i, dst) in self.vals.iter_mut().enumerate() {
            if i == id as usize {
                *dst = v;
                return true;
            }
        }
        false
    }
    pub fn target_parameter(&self, id: u32) -> Option<f32> { self.vals.get(id as usize).copied() }
    pub fn reset(&mut self) { self.vals = [0.0; 4]; }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        for i in 0..frames {
            out_l[i] = in_l[i] + self.vals[0];
            out_r[i] = in_r[i];
        }
    }
}
"#;
        let wb_pkg = lower_rust_dsp_to_blood(
            early_ret_wb_src,
            &LowerConfig {
                struct_name: Some("EarlyRetWb"),
                ..LowerConfig::for_spec("lowered_early_ret_wb", &stereo_spec)
            },
        )
        .expect("lower early return inside iter_mut");
        let wb_lines: Vec<&str> = wb_pkg.lib_blood.lines().map(str::trim).collect();
        assert!(
            wb_lines
                .windows(2)
                .any(|w| w[0] == "__self.vals[__cur_0] = dst" && w[1] == "return true"),
            "return inside iter_mut must flush element writeback before returning"
        );

        // P1 #5: `.map()` changing element type (f32 -> u64) with a shadowed outer variable name.
        let map_type_src = r#"
pub struct MapTypeNode { scale: [f32; 4] }
impl MapTypeNode {
    pub fn new(_sr: f32) -> Self { Self { scale: [1.0; 4] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let x: u64 = 99;
        let _ = x;
        let mapped: [u64; 4] = self.scale.map(|x| x as usize);
        let gain = mapped[0] as f32;
        for i in 0..frames {
            out_l[i] = in_l[i] * gain;
            out_r[i] = in_r[i] * gain;
        }
    }
}
"#;
        let map_pkg = lower_rust_dsp_to_blood(
            map_type_src,
            &LowerConfig {
                struct_name: Some("MapTypeNode"),
                ..LowerConfig::for_spec("lowered_map_type", &stereo_spec)
            },
        )
        .expect("lower type-changing .map() with shadowed param");
        assert!(map_pkg.lib_blood.contains("let mapped: [u64; 4]"));

        // P1 #6: Helper struct `==` must reject non-scalar fields (e.g. `SleepGate`).
        let non_scalar_eq_src = r#"
use crate::tail::SleepGate;
#[derive(Clone, Copy, PartialEq)]
struct BadEq { gate: SleepGate }
pub struct NonScalarEq { a: BadEq, b: BadEq }
impl NonScalarEq {
    pub fn new(_sr: f32) -> Self {
        Self { a: BadEq { gate: SleepGate::new() }, b: BadEq { gate: SleepGate::new() } }
    }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let g = if self.a == self.b { 1.0 } else { 0.0 };
        for i in 0..frames {
            out_l[i] = in_l[i] * g;
            out_r[i] = in_r[i] * g;
        }
    }
}
"#;
        assert!(
            matches!(
                lower_rust_dsp_to_blood(
                    non_scalar_eq_src,
                    &LowerConfig {
                        struct_name: Some("NonScalarEq"),
                        ..LowerConfig::for_spec("lowered_non_scalar_eq", &stereo_spec)
                    }
                ),
                Err(LowerError::UnsupportedConstruct(_))
            ),
            "helper struct `==` with non-scalar SleepGate field must fail closed"
        );

        // Wave E: `reverb` (O(1) handle-to-handle transfer_state + BlockAllpass/DelayBank/Wander)
        // and `early-reflections` (O(1) transfer_state + receive_resource TAP_TABLE).
        let rev_src = std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/reverb.rs"))
            .expect("read reverb.rs");
        let rev_rust = manifold_pack_fx::pack::reverb_factory();
        let rev_pkg = lower_rust_dsp_to_blood(
            &rev_src,
            &LowerConfig {
                struct_name: Some("Reverb"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 5]".into(),
                    clamp_range: None,
                }],
                tail: LowerTailSpec::Seconds(8.0),
                ..LowerConfig::for_factory("lowered_reverb", &rev_rust)
            },
        )
        .expect("lower reverb.rs");
        assert!(
            rev_pkg
                .lib_blood
                .contains("@export(\"manifold_node_transfer_state\")")
        );
        assert!(
            !rev_pkg
                .lib_blood
                .contains("@export(\"manifold_node_export_state\")")
        );
        assert!(rev_pkg.lib_blood.contains("pub struct DelayBank"));

        let er_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/early_reflections.rs"))
                .expect("read early_reflections.rs");
        let er_rust = manifold_pack_fx::pack::early_reflections_factory();
        let er_pkg = lower_rust_dsp_to_blood(
            &er_src,
            &LowerConfig {
                struct_name: Some("EarlyReflections"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 8]".into(),
                    clamp_range: None,
                }],
                tail: LowerTailSpec::Seconds(1.0),
                resource_receivers: vec![LowerResourceSpec {
                    slot: 0,
                    kind: manifold_node::resource::TAP_TABLE,
                    method: "set_custom_taps".into(),
                }],
                ..LowerConfig::for_factory("lowered_early_reflections", &er_rust)
            },
        )
        .expect("lower early_reflections.rs");
        assert!(
            er_pkg
                .lib_blood
                .contains("@export(\"manifold_node_transfer_state\")")
        );
        assert!(
            er_pkg
                .lib_blood
                .contains("@export(\"manifold_node_receive_resource\")")
        );
        assert!(er_pkg.lib_blood.contains("dsp_set_custom_taps("));

        // Resource receiver config with missing method must fail closed.
        let bad_rr = lower_rust_dsp_to_blood(
            &er_src,
            &LowerConfig {
                struct_name: Some("EarlyReflections"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 8]".into(),
                    clamp_range: None,
                }],
                tail: LowerTailSpec::Seconds(1.0),
                resource_receivers: vec![LowerResourceSpec {
                    slot: 0,
                    kind: manifold_node::resource::TAP_TABLE,
                    method: "nonexistent_receiver".into(),
                }],
                ..LowerConfig::for_factory("lowered_bad_rr", &er_rust)
            },
        );
        assert!(
            matches!(bad_rr, Err(LowerError::UnsupportedConstruct(_))),
            "missing resource_receivers method must fail closed"
        );
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn round4_audit_regressions_and_wave_f_lowering() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let stereo_spec = manifold_node::CustomNodeSpec {
            type_id: "test/round4".into(),
            display_name: "Round4".into(),
            version: "0.1.0".into(),
            inputs: vec![manifold_node::CustomPortSpec::audio("audio")],
            outputs: vec![manifold_node::CustomPortSpec::audio("out")],
            parameters: vec![],
        };

        // P0 #1: `let row = &mut scratch[..frames]` on `[f32; 32]` MUST clamp length to `32u64`.
        let row_clamp_src = r#"
pub struct RowClamp { scratch: [f32; 32] }
impl RowClamp {
    pub fn new(_sr: f32) -> Self { Self { scratch: [0.0; 32] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [out_l, out_r] = output;
        let frames = input[0].len().min(input[1].len()).min(out_l.len()).min(out_r.len());
        let row = &mut self.scratch[..frames];
        for (dst, (&l, &r)) in row.iter_mut().zip(input[0].iter().zip(input[1])) {
            *dst = l + r;
        }
        for i in 0..frames {
            out_l[i] = self.scratch[0];
            out_r[i] = input[1][i];
        }
    }
}
"#;
        let rc_pkg = lower_rust_dsp_to_blood(
            row_clamp_src,
            &LowerConfig {
                struct_name: Some("RowClamp"),
                ..LowerConfig::for_spec("lowered_row_clamp", &stereo_spec)
            },
        )
        .expect("lower RowClamp");
        assert!(
            rc_pkg.lib_blood.contains("min_u64(frames, 32u64)"),
            "mut_row_slice_aliases must clamp slice length to 32u64"
        );

        // P0 #2: Same-file `struct Row { ... }` MUST NOT be hijacked as `[f32; 32]`, and
        // local `type GainPair = [f32; 2];` MUST resolve cleanly without hardcoding.
        let local_row_src = r#"
type GainPair = [f32; 2];
#[derive(Clone, Copy)]
struct Row { gain: f32 }
pub struct LocalRowNode { row: Row, pair: GainPair }
impl LocalRowNode {
    pub fn new(_sr: f32) -> Self { Self { row: Row { gain: 0.5 }, pair: [1.0, 1.0] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        for i in 0..frames {
            out_l[i] = in_l[i] * self.row.gain * self.pair[0];
            out_r[i] = in_r[i] * self.row.gain * self.pair[1];
        }
    }
}
"#;
        let lr_pkg = lower_rust_dsp_to_blood(
            local_row_src,
            &LowerConfig {
                struct_name: Some("LocalRowNode"),
                ..LowerConfig::for_spec("lowered_local_row", &stereo_spec)
            },
        )
        .expect("lower LocalRowNode with local struct Row and type alias");
        assert!(lr_pkg.lib_blood.contains("pub struct Row {"));
        assert!(lr_pkg.lib_blood.contains("row: Row,"));
        assert!(lr_pkg.lib_blood.contains("pair: [f32; 2],"));

        // P1 #4: `ring_put_ptr` guards `ptr.is_null()`, `delay_bank_new` clamps non-finite/negative lengths.
        let rev_src = std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/reverb.rs"))
            .expect("read reverb.rs");
        let rev_rust = manifold_pack_fx::pack::reverb_factory();
        let rev_pkg = lower_rust_dsp_to_blood(
            &rev_src,
            &LowerConfig {
                struct_name: Some("Reverb"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 5]".into(),
                    clamp_range: None,
                }],
                tail: LowerTailSpec::Seconds(8.0),
                ..LowerConfig::for_factory("lowered_reverb_guards", &rev_rust)
            },
        )
        .expect("lower reverb for P1 #4 guard check");
        assert!(rev_pkg.lib_blood.contains("ptr.is_null()"));
        assert!(rev_pkg.lib_blood.contains("max_f32(raw_len, 0.0f32)"));

        // P1 #5a: Flattened 2D zip where RHS loop var shadows LHS array name hoists LHS.
        let zip_shadow_src = r#"
pub struct ZipShadow { g: f32 }
impl ZipShadow {
    pub fn new(_sr: f32) -> Self { Self { g: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let mut wet = [[0.0f32; 4]; 2];
        let src = [[1.0f32; 4]; 2];
        for (a, wet) in wet.iter_mut().flatten().zip(src.iter().flatten()) {
            *a += wet;
        }
        for i in 0..frames {
            out_l[i] = in_l[i] * wet[0][0] * self.g;
            out_r[i] = in_r[i];
        }
    }
}
"#;
        let zs_pkg = lower_rust_dsp_to_blood(
            zip_shadow_src,
            &LowerConfig {
                struct_name: Some("ZipShadow"),
                ..LowerConfig::for_spec("lowered_zip_shadow", &stereo_spec)
            },
        )
        .expect("lower ZipShadow");
        assert!(
            zs_pkg.lib_blood.contains("let __fzl_"),
            "flattened 2D zip must hoist LHS when RHS binding shadows LHS name"
        );

        // P1 #5b: Local closure param shadowing a `slice_f32_params` param must NOT read outer slice.
        let closure_slice_shadow_src = r#"
pub struct SliceShadow { acc: f32 }
impl SliceShadow {
    pub fn new(_sr: f32) -> Self { Self { acc: 0.0 } }
    pub fn set_custom(&mut self, packed: &[f32]) -> bool {
        let f = |packed: f32| packed * 2.0;
        self.acc = f(3.0) + if packed.len() > 0 { packed[0] } else { 0.0 };
        true
    }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        for i in 0..frames {
            out_l[i] = in_l[i] + self.acc;
            out_r[i] = in_r[i];
        }
    }
}
"#;
        let css_pkg = lower_rust_dsp_to_blood(
            closure_slice_shadow_src,
            &LowerConfig {
                struct_name: Some("SliceShadow"),
                resource_receivers: vec![LowerResourceSpec {
                    slot: 0,
                    kind: 1,
                    method: "set_custom".into(),
                }],
                ..LowerConfig::for_spec("lowered_slice_shadow", &stereo_spec)
            },
        )
        .expect("lower SliceShadow");
        assert!(css_pkg.lib_blood.contains("let packed: f32 = 3.0f32"));

        // Wave F: `cv-quantizer` + `foa-encoder` + RT-safety rejection of dynamic `Vec<f32>::push`
        // and `vec!` inside `process_planar` and `&Self` transfer on heap-owning `F32Buf`.
        let cvq_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-synth/src/cv_quantizer.rs"))
                .expect("read cv_quantizer.rs");
        let cvq_rust = manifold_pack_synth::pack::cv_quantizer_factory();
        let cvq_pkg = lower_rust_dsp_to_blood(
            &cvq_src,
            &LowerConfig {
                struct_name: Some("CvQuantizer"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 3]".into(),
                    clamp_range: None,
                }],
                ..LowerConfig::for_factory("lowered_cv_quantizer", &cvq_rust)
            },
        )
        .expect("lower cv_quantizer.rs");
        assert!(cvq_pkg.lib_blood.contains("rem_euclid_i32("));
        assert!(
            cvq_pkg
                .lib_blood
                .contains("fn dsp_reset(mut __self: CvQuantizer)")
        );

        let fe_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-spatial/src/foa_encoder.rs"))
                .expect("read foa_encoder.rs");
        let fe_rust = manifold_pack_spatial::pack::foa_encoder_factory();
        let fe_pkg = lower_rust_dsp_to_blood(
            &fe_src,
            &LowerConfig {
                struct_name: Some("FoaEncoder"),
                ..LowerConfig::for_factory("lowered_foa_encoder", &fe_rust)
            },
        )
        .expect("lower foa_encoder.rs");
        assert!(fe_pkg.lib_blood.contains("f32_buf_new("));
        assert!(fe_pkg.lib_blood.contains("f32_buf_free("));
        assert!(fe_pkg.lib_blood.contains("f32_buf_set("));

        let bad_vec_push_src = r#"
pub struct BadVecPush { buf: Vec<f32> }
impl BadVecPush {
    pub fn new(_sr: f32) -> Self { Self { buf: vec![0.0; 16] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) { self.buf.push(0.0); }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        for i in 0..frames { out_l[i] = in_l[i]; out_r[i] = in_r[i]; }
    }
}
"#;
        assert!(
            matches!(
                lower_rust_dsp_to_blood(
                    bad_vec_push_src,
                    &LowerConfig {
                        struct_name: Some("BadVecPush"),
                        ..LowerConfig::for_spec("lowered_bad_vec_push", &stereo_spec)
                    }
                ),
                Err(LowerError::UnsupportedConstruct(_))
            ),
            "dynamic Vec<f32>::push must fail closed"
        );

        let bad_heap_imm_transfer_src = r#"
pub struct BadHeapTransfer { buf: Vec<f32> }
impl BadHeapTransfer {
    pub fn new(_sr: f32) -> Self { Self { buf: vec![0.0; 16] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) { self.buf.fill(0.0); }
    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        self.buf = previous.buf;
        true
    }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        for i in 0..frames { out_l[i] = in_l[i]; out_r[i] = in_r[i]; }
    }
}
"#;
        let mut live_heap_cfg = LowerConfig {
            struct_name: Some("BadHeapTransfer"),
            ..LowerConfig::for_spec("lowered_bad_heap_transfer", &stereo_spec)
        };
        live_heap_cfg.capabilities.transfers_live_state = true;
        assert!(
            matches!(
                lower_rust_dsp_to_blood(bad_heap_imm_transfer_src, &live_heap_cfg),
                Err(LowerError::UnsupportedConstruct(_))
            ),
            "heap-owning F32Buf node with &Self transfer_state_from must fail closed"
        );
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn round5_audit_regressions_and_wave_g_lowering() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .expect("workspace root");
        let stereo_spec = CustomNodeSpec {
            type_id: "test/round5".into(),
            display_name: "Round5".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec::float(0, "p", "P", 0.0, 1.0, 0.5, "")],
        };

        // P0 #1: F32Buf compound assignment (`+=`, `*=`) must read-modify-write, never overwrite.
        let buf_accum_src = r#"
pub struct BufAccum { buf: Vec<f32> }
impl BufAccum {
    pub fn new(_sr: f32) -> Self { Self { buf: vec![0.0; 16] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) { self.buf.fill(0.0); }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        for i in 0..frames {
            let idx = i & 15;
            self.buf[idx] += in_l[i];
            self.buf[idx] *= 0.5;
            out_l[i] = self.buf[idx];
            out_r[i] = in_r[i];
        }
    }
}
"#;
        let ba_pkg = lower_rust_dsp_to_blood(
            buf_accum_src,
            &LowerConfig {
                struct_name: Some("BufAccum"),
                ..LowerConfig::for_spec("lowered_buf_accum", &stereo_spec)
            },
        )
        .expect("lower BufAccum");
        assert!(
            ba_pkg.lib_blood.contains("f32_buf_get(__self.buf, __bi_")
                && ba_pkg.lib_blood.contains(") + (")
                && ba_pkg.lib_blood.contains(") * (0.5f32)"),
            "F32Buf compound assignment must read-modify-write via f32_buf_get:\n{}",
            ba_pkg.lib_blood
        );

        // P0 #2: Unified OptF32 `(bool, f32)` across free fns, methods, `get().copied()`,
        // `if let Some(v)`, and `.unwrap_or()`, unwrapping to NaN ONLY at C ABI boundary.
        let opt_f32_src = r#"
fn maybe_scale(x: f32) -> Option<f32> {
    if x < 0.0 {
        return None;
    }
    Some(x * 0.5)
}
pub struct OptHelperNode { params: [f32; 2] }
impl OptHelperNode {
    pub fn new(_sr: f32) -> Self { Self { params: [0.5, 0.25] } }
    pub fn set_parameter(&mut self, id: u32, v: f32) -> bool {
        if id < 2 && v.is_finite() { self.params[id as usize] = v; true } else { false }
    }
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.params.get(id as usize).copied()
    }
    fn calc_gain(&self, x: f32) -> Option<f32> {
        if let Some(s) = maybe_scale(x) {
            Some(s + self.params[0])
        } else {
            None
        }
    }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        for i in 0..frames {
            let g = self.calc_gain(in_l[i]).unwrap_or(0.0);
            out_l[i] = g;
            out_r[i] = in_r[i];
        }
    }
}
"#;
        let opt_pkg = lower_rust_dsp_to_blood(
            opt_f32_src,
            &LowerConfig {
                struct_name: Some("OptHelperNode"),
                ..LowerConfig::for_spec("lowered_opt_helper", &stereo_spec)
            },
        )
        .expect("lower OptHelperNode");
        assert!(
            opt_pkg
                .lib_blood
                .contains("fn fn_maybe_scale(x: f32) -> (bool, f32)")
                && opt_pkg
                    .lib_blood
                    .contains("fn dsp_calc_gain(__self: OptHelperNode, x: f32) -> (bool, f32)")
                && opt_pkg.lib_blood.contains(
                    "fn dsp_target_parameter(__self: OptHelperNode, id: u32) -> (bool, f32)"
                )
                && opt_pkg.lib_blood.contains("return (false, 0.0f32)")
                && opt_pkg
                    .lib_blood
                    .contains("if __pt.0 { __pt.1 } else { 0.0f32 / 0.0f32 }"),
            "Option<f32> must uniformly lower as (bool, f32) internally and unwrap only at C ABI"
        );

        // P1 #3: `vec!` outside primary struct field init in `new()` and `F32Buf` reassignment
        // must both fail closed so heap allocations can never leak.
        for (label, bad_src) in [
            (
                "local vec in new",
                r#"
pub struct LeakLocal { buf: Vec<f32> }
impl LeakLocal {
    pub fn new(_sr: f32) -> Self { let _tmp = vec![0.0; 16]; Self { buf: vec![0.0; 16] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input; let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        for i in 0..frames { out_l[i] = in_l[i]; out_r[i] = in_r[i]; }
    }
}
"#,
            ),
            (
                "vec in reset",
                r#"
pub struct LeakReset { buf: Vec<f32> }
impl LeakReset {
    pub fn new(_sr: f32) -> Self { Self { buf: vec![0.0; 16] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) { self.buf = vec![0.0; 16]; }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input; let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        for i in 0..frames { out_l[i] = in_l[i]; out_r[i] = in_r[i]; }
    }
}
"#,
            ),
            (
                "F32Buf field alias reassign",
                r#"
pub struct LeakReassign { a: Vec<f32>, b: Vec<f32> }
impl LeakReassign {
    pub fn new(_sr: f32) -> Self { Self { a: vec![0.0; 16], b: vec![0.0; 16] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) { self.a = self.b; }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input; let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        for i in 0..frames { out_l[i] = in_l[i]; out_r[i] = in_r[i]; }
    }
}
"#,
            ),
        ] {
            assert!(
                matches!(
                    lower_rust_dsp_to_blood(
                        bad_src,
                        &LowerConfig::for_spec("lowered_leak_check", &stereo_spec)
                    ),
                    Err(LowerError::UnsupportedConstruct(_))
                ),
                "{label} must fail closed"
            );
        }

        // P1 #4: Shift RHS must not inherit LHS `expected` type (`1u16 << (pc + 1)` with `pc: i32`).
        let shift_src = r#"
pub struct ShiftCheck { mask: u16 }
impl ShiftCheck {
    pub fn new(_sr: f32) -> Self { Self { mask: 1 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let pc: i32 = 2;
        let bit = 1u16 << (pc + 1);
        let active = (self.mask & bit) != 0;
        let g = if active { 1.0 } else { 0.5 };
        for i in 0..frames {
            out_l[i] = in_l[i] * g;
            out_r[i] = in_r[i] * g;
        }
    }
}
"#;
        let sh_pkg = lower_rust_dsp_to_blood(
            shift_src,
            &LowerConfig {
                struct_name: Some("ShiftCheck"),
                ..LowerConfig::for_spec("lowered_shift_check", &stereo_spec)
            },
        )
        .expect("lower ShiftCheck");
        assert!(
            sh_pkg.lib_blood.contains("(pc + 1i32)")
                && sh_pkg.lib_blood.contains(".to_u16()")
                && sh_pkg.lib_blood.contains("let bit: u16 =")
                && !sh_pkg.lib_blood.contains("pc + 1u16"),
            "shift RHS must keep i32 arithmetic and infer LHS u16 type:\n{}",
            sh_pkg.lib_blood
        );

        // P1 #5: `new(gain: f32)` does not inject sample_rate; `new(sample_rate: f64)` converts via `.to_f64()`.
        let gain_ctor_src = r#"
pub struct GainOnlyCtor { gain: f32 }
impl GainOnlyCtor {
    pub fn new(gain: f32) -> Self { Self { gain } }
    pub fn set_parameter(&mut self, _id: u32, v: f32) -> bool { self.gain = v; true }
    pub fn target_parameter(&self, id: u32) -> Option<f32> { if id == 0 { Some(self.gain) } else { None } }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input; let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        for i in 0..frames { out_l[i] = in_l[i] * self.gain; out_r[i] = in_r[i] * self.gain; }
    }
}
"#;
        let gc_pkg = lower_rust_dsp_to_blood(
            gain_ctor_src,
            &LowerConfig {
                struct_name: Some("GainOnlyCtor"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "1.0f32".into(),
                    blood_type: "f32".into(),
                    clamp_range: None,
                }],
                ..LowerConfig::for_spec("lowered_gain_ctor", &stereo_spec)
            },
        )
        .expect("new(gain: f32) with 1 ctor_arg must succeed");
        assert!(
            gc_pkg.lib_blood.contains("dsp_new(1.0f32)")
                && !gc_pkg.lib_blood.contains("dsp_new(sample_rate")
        );
        assert!(
            matches!(
                lower_rust_dsp_to_blood(
                    gain_ctor_src,
                    &LowerConfig {
                        struct_name: Some("GainOnlyCtor"),
                        ..LowerConfig::for_spec("lowered_gain_ctor_bad", &stereo_spec)
                    },
                ),
                Err(LowerError::UnsupportedConstruct(_))
            ),
            "new(gain: f32) with 0 ctor_args must fail closed"
        );

        let f64_sr_src = r#"
pub struct F64SrCtor { sr: f64 }
impl F64SrCtor {
    pub fn new(sample_rate: f64) -> Self { Self { sr: sample_rate } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input; let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let g = (self.sr * 0.0) as f32 + 1.0;
        for i in 0..frames { out_l[i] = in_l[i] * g; out_r[i] = in_r[i] * g; }
    }
}
"#;
        let f64_pkg = lower_rust_dsp_to_blood(
            f64_sr_src,
            &LowerConfig {
                struct_name: Some("F64SrCtor"),
                ..LowerConfig::for_spec("lowered_f64_sr", &stereo_spec)
            },
        )
        .expect("new(sample_rate: f64) must succeed");
        assert!(f64_pkg.lib_blood.contains("dsp_new(sample_rate.to_f64())"));

        // Wave G: `membrane-drum` MIDI instrument lowers with `@export("manifold_node_send_event")`,
        // and a MIDI-input spec without `send_event` fails closed.
        let md_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-synth/src/membrane_drum.rs"))
                .expect("read membrane_drum.rs");
        let md_rust = manifold_pack_synth::pack::membrane_drum_factory();
        let md_pkg = lower_rust_dsp_to_blood(
            &md_src,
            &LowerConfig {
                struct_name: Some("MembraneDrum"),
                tail: LowerTailSpec::Infinite,
                ..LowerConfig::for_factory("lowered_membrane_drum", &md_rust)
            },
        )
        .expect("lower membrane_drum.rs");
        assert!(
            md_pkg
                .lib_blood
                .contains("@export(\"manifold_node_send_event\")")
        );
        assert!(md_pkg.lib_blood.contains("fn dsp_send_event("));
        assert!(md_pkg.lib_blood.contains(".kind == 0u32"));

        let missing_midi_src = r#"
pub struct MissingSendEvent { g: f32 }
impl MissingSendEvent {
    pub fn new(_sr: f32) -> Self { Self { g: 0.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, output: [&mut [f32]; 2]) {
        let [ol, or] = output;
        ol.fill(self.g);
        or.fill(self.g);
    }
}
"#;
        assert!(
            matches!(
                lower_rust_dsp_to_blood(
                    missing_midi_src,
                    &LowerConfig {
                        struct_name: Some("MissingSendEvent"),
                        ..LowerConfig::for_factory("lowered_missing_midi", &md_rust)
                    },
                ),
                Err(LowerError::UnsupportedConstruct(_))
            ),
            "MIDI-input spec without send_event method must fail closed"
        );
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn round6_audit_regressions_and_wave_h_lowering() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .expect("workspace root");
        let stereo_spec = CustomNodeSpec {
            type_id: "test/round6".into(),
            display_name: "Round6".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec::float(0, "p", "P", 0.0, 1.0, 0.5, "")],
        };

        // Round 6 P1 #1: `return Some(0.5)` / `return None` inside a typed `Some(match ...)`
        // must use `ctx.current_fn_ret_ty` (`OptF32`), NOT the enclosing expr's `tail_ty` (`F32`).
        // Also tests planar helper `current_fn_ret_ty` propagation AND P1 #2 (`[Midi, Audio]` hybrid).
        let hybrid_spec = CustomNodeSpec {
            type_id: "test/round6-hybrid".into(),
            display_name: "Round6Hybrid".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::midi("midi"), CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec::float(0, "g", "G", 0.0, 1.0, 0.5, "")],
        };
        let hybrid_src = r#"
use manifold_node::EventKind;
pub struct HybridReturnNode { g: f32 }
impl HybridReturnNode {
    pub fn new(_sr: f32) -> Self { Self { g: 0.5 } }
    pub fn set_parameter(&mut self, id: u32, v: f32) -> bool {
        if id == 0 && v.is_finite() { self.g = v; true } else { false }
    }
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            0 => self.g,
            1 => return Some(0.25),
            _ => return None,
        })
    }
    pub fn send_event(&mut self, event: EventKind) {
        if let EventKind::NoteOn { note, velocity, .. } = event && velocity > 0 && note >= 36 {
            self.g = velocity as f32 / 127.0;
        }
    }
    fn probe_peak(&mut self, input: [&[f32]; 2]) -> Option<f32> {
        let [il, ir] = input;
        if il.len() == 0 {
            return None;
        }
        Some(il[0].abs().max(ir[0].abs()))
    }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input;
        let [ol, or] = output;
        let frames = il.len().min(ir.len()).min(ol.len()).min(or.len());
        let p = self.probe_peak([il, ir]).unwrap_or(0.0);
        for i in 0..frames {
            ol[i] = il[i] * self.g + p * 0.0;
            or[i] = ir[i] * self.g;
        }
    }
}
"#;
        let hyb_pkg = lower_rust_dsp_to_blood(
            hybrid_src,
            &LowerConfig {
                struct_name: Some("HybridReturnNode"),
                ..LowerConfig::for_spec("lowered_hybrid_r6", &hybrid_spec)
            },
        )
        .expect("lower HybridReturnNode");
        assert!(
            hyb_pkg.lib_blood.contains("return (true, 0.25f32)")
                && hyb_pkg.lib_blood.contains("return (false, 0.0f32)")
                && hyb_pkg
                    .lib_blood
                    .contains("fn dsp_probe_peak(mut __self: HybridReturnNode, in_l: std.ffi.Ptr<f32>, in_r: std.ffi.Ptr<f32>, frames: u64) -> (bool, f32)")
                && hyb_pkg
                    .lib_blood
                    .contains("if ((velocity > 0u8)) && ((note >= 36u8))"),
            "Round 6 P1 #1/#2/#3 lowering mismatch:\n{}",
            hyb_pkg.lib_blood
        );

        // Round 6 P1 #3: bad `send_event` signature must fail closed at lowering time.
        let bad_se_src = r#"
use manifold_node::EventKind;
pub struct BadSendEvent { g: f32 }
impl BadSendEvent {
    pub fn new(_sr: f32) -> Self { Self { g: 0.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn send_event(&mut self, _port: usize, _event: EventKind) {}
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, output: [&mut [f32]; 2]) {
        let [ol, or] = output;
        ol.fill(self.g);
        or.fill(self.g);
    }
}
"#;
        assert!(
            matches!(
                lower_rust_dsp_to_blood(
                    bad_se_src,
                    &LowerConfig {
                        struct_name: Some("BadSendEvent"),
                        ..LowerConfig::for_spec("lowered_bad_se", &stereo_spec)
                    },
                ),
                Err(LowerError::UnsupportedConstruct(_))
            ),
            "wrong send_event signature must fail closed"
        );

        // Wave H: Limiter (`with_options`, `U64Buf`, `Vec::new()` empty sentinel, bool config, PDC + GR meter)
        let lim_src = std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/limiter.rs"))
            .expect("read limiter.rs");
        let lim_rust = manifold_pack_fx::pack::limiter_factory();
        let lim_pkg = lower_rust_dsp_to_blood(
            &lim_src,
            &LowerConfig {
                struct_name: Some("Limiter"),
                ctor_method: Some("with_options"),
                ctor_args: vec![
                    CtorArgBinding {
                        config_key: None,
                        default_blood: "fn_defaults()".into(),
                        blood_type: "[f32; 5]".into(),
                        clamp_range: None,
                    },
                    CtorArgBinding {
                        config_key: Some("lookaheadMs".into()),
                        default_blood: "2.0f32".into(),
                        blood_type: "f32".into(),
                        clamp_range: None,
                    },
                    CtorArgBinding {
                        config_key: Some("truePeak".into()),
                        default_blood: "true".into(),
                        blood_type: "bool".into(),
                        clamp_range: None,
                    },
                ],
                meter_method: Some("gain_reduction_db"),
                ..LowerConfig::for_factory("lowered_limiter", &lim_rust)
            },
        )
        .expect("lower limiter.rs");
        assert!(lim_pkg.lib_blood.contains("dsp_with_options("));
        assert!(lim_pkg.lib_blood.contains("u64_buf_new("));
        assert!(lim_pkg.lib_blood.contains("u64_buf_empty()"));
        assert!(lim_pkg.lib_blood.contains("u64_buf_free("));
        assert!(lim_pkg.lib_blood.contains("dsp_latency_samples("));
        assert!(lim_pkg.lib_blood.contains("dsp_gain_reduction_db("));

        // Wave H: BowedString (`FracDelay` heap-owning helper, `match EventKind`, `OptU8`,
        // `atan2`, alpha-renamed colliding local `out_r` without shadowing ABI `out_r`)
        let bow_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-synth/src/bowed_string.rs"))
                .expect("read bowed_string.rs");
        let bow_rust = manifold_pack_synth::pack::bowed_string_factory();
        let bow_pkg = lower_rust_dsp_to_blood(
            &bow_src,
            &LowerConfig {
                struct_name: Some("BowedString"),
                tail: LowerTailSpec::Infinite,
                ..LowerConfig::for_factory("lowered_bowed_string", &bow_rust)
            },
        )
        .expect("lower bowed_string.rs");
        assert!(bow_pkg.lib_blood.contains("h_FracDelay_is_valid("));
        assert!(bow_pkg.lib_blood.contains("h_FracDelay_drop("));
        assert!(bow_pkg.lib_blood.contains("std.f32.atan2("));
        assert!(bow_pkg.lib_blood.contains("_out_r"));
        assert!(bow_pkg.lib_blood.contains("out_r.write_at("));

        // Leak guards for heap-owning helpers (`FracDelay::new` outside ctor field init,
        // and reassigning a heap-owning helper field must both fail closed).
        for (label, bad_src) in [
            (
                "heap helper ctor in reset",
                r#"
struct BufH { buf: Vec<f32> }
impl BufH { fn new() -> Self { Self { buf: vec![0.0; 16] } } }
pub struct BadHReset { a: BufH }
impl BadHReset {
    pub fn new(_sr: f32) -> Self { Self { a: BufH::new() } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) { let _ = BufH::new(); }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output;
        let frames = il.len().min(ir.len()).min(ol.len()).min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#,
            ),
            (
                "heap helper local in new",
                r#"
struct BufH { buf: Vec<f32> }
impl BufH { fn new() -> Self { Self { buf: vec![0.0; 16] } } }
pub struct BadHLocal { a: BufH }
impl BadHLocal {
    pub fn new(_sr: f32) -> Self { let _tmp = BufH::new(); Self { a: BufH::new() } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output;
        let frames = il.len().min(ir.len()).min(ol.len()).min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#,
            ),
            (
                "heap helper field reassign",
                r#"
struct BufH { buf: Vec<f32> }
impl BufH { fn new() -> Self { Self { buf: vec![0.0; 16] } } }
pub struct BadHAssign { a: BufH, b: BufH }
impl BadHAssign {
    pub fn new(_sr: f32) -> Self { Self { a: BufH::new(), b: BufH::new() } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) { self.a = self.b; }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output;
        let frames = il.len().min(ir.len()).min(ol.len()).min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#,
            ),
        ] {
            assert!(
                matches!(
                    lower_rust_dsp_to_blood(
                        bad_src,
                        &LowerConfig::for_spec("lowered_bad_h", &stereo_spec)
                    ),
                    Err(LowerError::UnsupportedConstruct(_))
                ),
                "{label} must fail closed"
            );
        }
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn round7_audit_regressions_heap_safety_and_u64buf() {
        let stereo_spec = CustomNodeSpec {
            type_id: "test/round7".into(),
            display_name: "Round7".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec::float(0, "p", "P", 0.0, 1.0, 0.5, "")],
        };

        // P0 #1: All 5 heap-ownership bypasses must fail closed!
        for (label, bad_src) in [
            (
                "Array3D heap field",
                r#"
pub struct Bad3D { bufs: [[[Vec<f32>; 2]; 2]; 2] }
impl Bad3D {
    pub fn new(_sr: f32) -> Self { Self { bufs: [[[vec![0.0; 4]; 2]; 2]; 2] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output;
        let frames = il.len().min(ir.len()).min(ol.len()).min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#,
            ),
            (
                "OptHelper heap field",
                r#"
struct BufH { buf: Vec<f32> }
impl BufH { fn new() -> Self { Self { buf: vec![0.0; 16] } } }
pub struct BadOptH { h: Option<BufH> }
impl BadOptH {
    pub fn new(_sr: f32) -> Self { Self { h: Some(BufH::new()) } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output;
        let frames = il.len().min(ir.len()).min(ol.len()).min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#,
            ),
            (
                "Tuple2 heap field",
                r#"
struct BufH { buf: Vec<f32> }
impl BufH { fn new() -> Self { Self { buf: vec![0.0; 16] } } }
pub struct BadTupH { h: (BufH, f32) }
impl BadTupH {
    pub fn new(_sr: f32) -> Self { Self { h: (BufH::new(), 0.0) } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output;
        let frames = il.len().min(ir.len()).min(ol.len()).min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#,
            ),
            (
                "array fill on heap elements",
                r#"
pub struct BadArrFill { bufs: [Vec<f32>; 2] }
impl BadArrFill {
    pub fn new(_sr: f32) -> Self { Self { bufs: [vec![0.0; 4], vec![0.0; 4]] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) { self.bufs.fill(Vec::new()); }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output;
        let frames = il.len().min(ir.len()).min(ol.len()).min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#,
            ),
            (
                "tuple assign on heap fields",
                r#"
pub struct BadTupAssign { a: Vec<f32>, b: Vec<f32> }
impl BadTupAssign {
    pub fn new(_sr: f32) -> Self { Self { a: vec![0.0; 4], b: vec![0.0; 4] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) { (self.a, self.b) = (self.b, self.a); }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output;
        let frames = il.len().min(ir.len()).min(ol.len()).min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#,
            ),
            (
                "tuple assign into indexed F32Buf",
                r#"
pub struct BadTupIdx { buf: Vec<f32> }
impl BadTupIdx {
    pub fn new(_sr: f32) -> Self { Self { buf: vec![0.0; 4] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) { (self.buf[0], self.buf[1]) = (1.0, 2.0); }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output;
        let frames = il.len().min(ir.len()).min(ol.len()).min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#,
            ),
            (
                "discarded Self struct literal in ctor",
                r#"
pub struct BadDiscardSelf { buf: Vec<f32> }
impl BadDiscardSelf {
    pub fn new(_sr: f32) -> Self {
        let _tmp = Self { buf: vec![0.0; 16] };
        Self { buf: vec![0.0; 16] }
    }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output;
        let frames = il.len().min(ir.len()).min(ol.len()).min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#,
            ),
            (
                "discarded Self::with_options in ctor",
                r#"
pub struct BadDiscardCtor { buf: Vec<f32> }
impl BadDiscardCtor {
    pub fn new(sr: f32) -> Self {
        let _ = Self::with_options(sr);
        Self::with_options(sr)
    }
    pub fn with_options(_sr: f32) -> Self { Self { buf: vec![0.0; 16] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output;
        let frames = il.len().min(ir.len()).min(ol.len()).min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#,
            ),
            (
                "mut value-copy flatten loop over heap 2D array",
                r#"
pub struct BadMutHeapLoop { bufs: [[Vec<f32>; 2]; 2] }
impl BadMutHeapLoop {
    pub fn new(_sr: f32) -> Self { Self { bufs: [[vec![0.0; 4], vec![0.0; 4]], [vec![0.0; 4], vec![0.0; 4]]] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {
        for b in self.bufs.iter_mut().flatten() { b.fill(0.0); }
    }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output;
        let frames = il.len().min(ir.len()).min(ol.len()).min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#,
            ),
            (
                "reassignment of heap element inside in-place &mut loop",
                r#"
pub struct BadMutHeapReassign { bufs: [Vec<f32>; 2] }
impl BadMutHeapReassign {
    pub fn new(_sr: f32) -> Self { Self { bufs: [vec![0.0; 4], vec![0.0; 4]] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn reset(&mut self) {
        for b in &mut self.bufs { *b = self.bufs[0]; }
    }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output;
        let frames = il.len().min(ir.len()).min(ol.len()).min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#,
            ),
        ] {
            assert!(
                matches!(
                    lower_rust_dsp_to_blood(
                        bad_src,
                        &LowerConfig::for_spec("lowered_r7_bad", &stereo_spec)
                    ),
                    Err(LowerError::UnsupportedConstruct(_))
                ),
                "{label} must fail closed"
            );
        }

        // P0 #2 (U64Buf compound assign), P0 #3 (nested immutable 2D loop clears outer writeback),
        // P1 #4 (shadowing & non-overmatching infer_block_tail), P1 #5 (full OptU8 support).
        let ok_src = r#"
#[derive(Clone, Copy, Default)]
struct Ch { state: f32 }
pub struct Round7Valid {
    idx: Vec<u64>,
    chs: [Ch; 2],
    tp: [[f32; 4]; 2],
    note: Option<u8>,
}
impl Round7Valid {
    pub fn new(_sr: f32) -> Self {
        Self {
            idx: vec![0; 8],
            chs: [Ch::default(); 2],
            tp: [[0.0; 4]; 2],
            note: None,
        }
    }
    pub fn set_parameter(&mut self, id: u32, v: f32) -> bool {
        if id == 0 && v.is_finite() {
            self.note = if v >= 0.5 { Some(64u8) } else { None };
            true
        } else {
            false
        }
    }
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        if id == 0 {
            Some(if self.note.is_some() { self.note.unwrap_or(0) as f32 } else { 0.0 })
        } else {
            None
        }
    }
    pub fn reset(&mut self) {
        self.idx.fill(0);
        self.note = None;
    }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input;
        let [ol, or] = output;
        let frames = il.len().min(ir.len()).min(ol.len()).min(or.len());
        self.idx[0] += 1;
        self.idx[0] ^= 3;
        let f32_branch = if frames == 0 {
            1.0
        } else {
            let a = 1.0_f64;
            let b = a as f32;
            b + (a as f32)
        };
        let u32_branch = if frames == 0 {
            0
        } else {
            let x = 1.0_f64;
            let x = 2u32;
            x
        };
        let mut note_gain = if self.note.is_none() { 0.5f32 } else { 1.0f32 };
        if let Some(n) = self.note {
            note_gain = n as f32 / 127.0;
        }
        for ch in &mut self.chs {
            for phase in &self.tp {
                if phase[0] == 0.0 {
                    break;
                }
            }
            ch.state = f32_branch + (u32_branch as f32) * 0.0 + note_gain;
        }
        for i in 0..frames {
            ol[i] = il[i] * self.chs[0].state;
            or[i] = ir[i] * self.chs[1].state;
        }
    }
}
"#;
        let ok_pkg = lower_rust_dsp_to_blood(
            ok_src,
            &LowerConfig {
                struct_name: Some("Round7Valid"),
                ..LowerConfig::for_spec("lowered_r7_ok", &stereo_spec)
            },
        )
        .expect("lower Round7Valid");
        assert!(
            ok_pkg.lib_blood.contains("u64_buf_set(__self.idx, __bi_")
                && ok_pkg.lib_blood.contains("u64_buf_get(__self.idx, __bi_")
                && ok_pkg.lib_blood.contains("+ (1u64)")
                && ok_pkg.lib_blood.contains("^ (3u64)")
                && ok_pkg.lib_blood.contains("let f32_branch: f32 =")
                && ok_pkg.lib_blood.contains("let u32_branch: u32 =")
                && ok_pkg.lib_blood.contains("let n: u8 = __of_")
                && ok_pkg
                    .lib_blood
                    .contains("if (phase[0u64] == 0.0f32) {\n                break"),
            "Round 7 P0 #2/#3 + P1 #4/#5 lowering mismatch:\n{}",
            ok_pkg.lib_blood
        );
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn wave_i_and_round8_hygiene_regressions() {
        use crate::lowerer::{LowerConfig, lower_rust_dsp_to_blood};
        let stereo_spec = CustomNodeSpec {
            type_id: "test/wave-i".into(),
            display_name: "Wave I Regressions".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("out"), CustomPortSpec::audio("send")],
            parameters: vec![CustomParamSpec {
                id: 0,
                name: "gain".into(),
                label: "Gain".into(),
                min: 0.0,
                max: 2.0,
                default: 1.0,
                unit: String::new(),
                discrete: false,
            }],
        };

        // Zero-copy in-place `&mut self.bufs[..1]` and `self.bufs.iter_mut().enumerate()` over
        // heap-owning elements lower via `mut_ref_aliases` with zero local copy or writeback,
        // while reassigning `*b = ...` still fails closed.
        let mut_slice_heap = r#"
pub struct HeapSliceLoop { bufs: [Vec<f32>; 2] }
impl HeapSliceLoop {
    pub fn new(_sr: f32) -> Self { Self { bufs: [vec![0.0; 8], vec![0.0; 8]] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2], _send: Option<[&mut [f32]; 2]>) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for b in &mut self.bufs[..1] { b.fill(0.0); }
        for (_i, b) in self.bufs.iter_mut().enumerate() { b.fill(0.0); }
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        let ok_heap_loops = lower_rust_dsp_to_blood(
            mut_slice_heap,
            &LowerConfig {
                struct_name: Some("HeapSliceLoop"),
                ..LowerConfig::for_spec("lowered_wi_1", &stereo_spec)
            },
        )
        .expect("in-place mut_ref_aliases loops over heap elements must lower cleanly");
        assert!(
            ok_heap_loops
                .lib_blood
                .contains("f32_buf_fill(__self.bufs[__cur_")
                && !ok_heap_loops.lib_blood.contains("let b: F32Buf"),
            "in-place heap loops must never copy or write back F32Buf:\n{}",
            ok_heap_loops.lib_blood
        );

        let enum_heap_reassign = r#"
pub struct HeapEnumReassign { bufs: [Vec<f32>; 2] }
impl HeapEnumReassign {
    pub fn new(_sr: f32) -> Self { Self { bufs: [vec![0.0; 8], vec![0.0; 8]] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2], _send: Option<[&mut [f32]; 2]>) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for (_i, b) in self.bufs.iter_mut().enumerate() { *b = self.bufs[0]; }
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                enum_heap_reassign,
                &LowerConfig {
                    struct_name: Some("HeapEnumReassign"),
                    ..LowerConfig::for_spec("lowered_wi_2", &stereo_spec)
                }
            )
            .is_err(),
            "reassigning heap element inside iter_mut().enumerate() must fail closed"
        );

        // Round 8 hygiene #2: `in_ctor_return_expr` cleared in `if` cond, and `Expr::Let` scanned for `return`.
        let ctor_if_cond_leak = r#"
pub struct CtorIfCondLeak { buf: Vec<f32> }
impl CtorIfCondLeak {
    fn check(&self) -> bool { self.buf.len() > 0 }
    pub fn new(_sr: f32) -> Self {
        if (Self { buf: vec![0.0; 8] }).check() {
            Self { buf: vec![0.0; 8] }
        } else {
            Self { buf: vec![0.0; 8] }
        }
    }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2], _send: Option<[&mut [f32]; 2]>) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                ctor_if_cond_leak,
                &LowerConfig {
                    struct_name: Some("CtorIfCondLeak"),
                    ..LowerConfig::for_spec("lowered_wi_3", &stereo_spec)
                }
            )
            .is_err(),
            "heap-owning Self construction inside constructor `if` cond must fail closed"
        );

        // Wave I: `Box::new([0.0; N])` outside constructor field init must fail closed.
        let box_outside_ctor = r#"
pub struct BoxLeak { delay: Box<[f32; 8]> }
impl BoxLeak {
    pub fn new(_sr: f32) -> Self {
        let _tmp: Box<[f32; 8]> = Box::new([0.0; 8]);
        Self { delay: Box::new([0.0; 8]) }
    }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2], _send: Option<[&mut [f32]; 2]>) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                box_outside_ctor,
                &LowerConfig {
                    struct_name: Some("BoxLeak"),
                    ..LowerConfig::for_spec("lowered_wi_4", &stereo_spec)
                }
            )
            .is_err(),
            "Box::new([0.0; N]) outside constructor struct field init must fail closed"
        );

        // Wave I: guarded optional output `if cond && let Some(out) = send` preserves `cond`,
        // and multi-mutation `*w += ...; *w = *w * 2.0;` in remainder reads live updated slot.
        let wave_i_ok = r#"
pub struct WaveIOk { flag: bool }
impl WaveIOk {
    pub fn new(_sr: f32) -> Self { Self { flag: true } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
    pub fn reset(&mut self) {}
    pub fn process_planar(
        &mut self,
        input: [&[f32]; 2],
        output: [&mut [f32]; 2],
        mut send: Option<[&mut [f32]; 2]>,
    ) {
        let [il, ir] = input;
        let [ol, or] = output;
        let frames = ol.len().min(or.len());
        let mut row: [f32; 32] = [0.0; 32];
        let mut src: [f32; 32] = [1.0; 32];
        let n = frames.min(32);
        let (_wc, wr) = row[..n].as_chunks_mut::<4>();
        let (_ic, ir_rem) = src[..n].as_chunks::<4>();
        for (w, &x) in wr.iter_mut().zip(ir_rem.iter()) {
            *w += x;
            *w = *w * 2.0;
        }
        if self.flag && let Some(send) = &mut send {
            send.iter_mut().for_each(|s| s.fill(0.0));
        }
        for i in 0..frames {
            ol[i] = il[i] + row[i & 31];
            or[i] = ir[i];
        }
    }
}
"#;
        let ok_pkg = lower_rust_dsp_to_blood(
            wave_i_ok,
            &LowerConfig {
                struct_name: Some("WaveIOk"),
                ..LowerConfig::for_spec("lowered_wi_ok", &stereo_spec)
            },
        )
        .expect("lower WaveIOk");
        assert!(
            ok_pkg
                .lib_blood
                .contains("(__self.flag) && !out1_l.is_null() && !out1_r.is_null()")
                && ok_pkg.lib_blood.contains("row[__r4o_")
                && ok_pkg.lib_blood.contains("(row[__r4o_")
                && ok_pkg.lib_blood.contains("* 2.0f32"),
            "Wave I guarded opt-out & live deref-row mismatch:\n{}",
            ok_pkg.lib_blood
        );
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn round9_audit_regressions() {
        use crate::lowerer::{LowerConfig, lower_rust_dsp_to_blood};
        let dual_spec = CustomNodeSpec {
            type_id: "test/round9".into(),
            display_name: "Round 9 Regressions".into(),
            version: "0.1.0".into(),
            inputs: vec![
                CustomPortSpec::audio("audio"),
                CustomPortSpec::audio("insert"),
            ],
            outputs: vec![CustomPortSpec::audio("out"), CustomPortSpec::audio("send")],
            parameters: vec![CustomParamSpec {
                id: 0,
                name: "gain".into(),
                label: "Gain".into(),
                min: 0.0,
                max: 2.0,
                default: 1.0,
                unit: String::new(),
                discrete: false,
            }],
        };

        // P0 #1a: `continue` inside unrolled Pattern 0c (`send.iter_mut().zip(&wet)`) must fail closed.
        let p0_1a = r#"
pub struct UnrolledSendContinue { gain: f32 }
impl UnrolledSendContinue {
    pub fn new(_sr: f32) -> Self { Self { gain: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.gain) }
    pub fn reset(&mut self) {}
    pub fn process_planar(
        &mut self,
        input: [&[f32]; 2],
        _insert: Option<[&[f32]; 2]>,
        output: [&mut [f32]; 2],
        mut send: Option<[&mut [f32]; 2]>,
    ) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        let wet: [[f32; 32]; 2] = [[0.0; 32]; 2];
        if let Some(send) = &mut send {
            for (side, w) in send.iter_mut().zip(&wet) {
                if w[0] == 0.0 { continue; }
                side.fill(0.0);
            }
        }
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        let err_1a = lower_rust_dsp_to_blood(
            p0_1a,
            &LowerConfig {
                struct_name: Some("UnrolledSendContinue"),
                ..LowerConfig::for_spec("lowered_r9_1a", &dual_spec)
            },
        )
        .unwrap_err()
        .to_string();
        assert!(
            err_1a.contains("unrolled optional stereo output zip"),
            "unexpected error for P0 #1a: {err_1a}"
        );

        // P0 #1b: `break` inside unrolled Pattern 0e (`self.pre.iter_mut().zip(&mut rows).zip(input)`) must fail closed.
        let p0_1b = r#"
pub struct UnrolledTripleBreak { pre: [f32; 2] }
impl UnrolledTripleBreak {
    pub fn new(_sr: f32) -> Self { Self { pre: [0.0; 2] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
    pub fn reset(&mut self) {}
    pub fn process_planar(
        &mut self,
        input: [&[f32]; 2],
        _insert: Option<[&[f32]; 2]>,
        output: [&mut [f32]; 2],
        _send: Option<[&mut [f32]; 2]>,
    ) {
        let [ol, or] = output; let frames = ol.len().min(or.len());
        let mut rows: [[f32; 32]; 2] = [[0.0; 32]; 2];
        for ((p, r), dry) in self.pre.iter_mut().zip(&mut rows).zip(input) {
            if *p == 0.0 { break; }
            r[0] = dry[0];
        }
        for i in 0..frames { ol[i] = rows[0][0]; or[i] = rows[1][0]; }
    }
}
"#;
        let err_1b = lower_rust_dsp_to_blood(
            p0_1b,
            &LowerConfig {
                struct_name: Some("UnrolledTripleBreak"),
                ..LowerConfig::for_spec("lowered_r9_1b", &dual_spec)
            },
        )
        .unwrap_err()
        .to_string();
        assert!(
            err_1b.contains("unrolled stereo triple-zip"),
            "unexpected error for P0 #1b: {err_1b}"
        );

        // P0 #3: `get_disjoint_mut` on empty `outer_n == 0` array must fail closed.
        let p0_3_empty = r#"
pub struct EmptyDisjoint { gain: f32 }
impl EmptyDisjoint {
    pub fn new(_sr: f32) -> Self { Self { gain: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.gain) }
    pub fn reset(&mut self) {}
    pub fn process_planar(
        &mut self,
        input: [&[f32]; 2],
        _insert: Option<[&[f32]; 2]>,
        output: [&mut [f32]; 2],
        _send: Option<[&mut [f32]; 2]>,
    ) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        let mut rows: [[f64; 4]; 0] = [];
        let [r0] = rows.get_disjoint_mut([0]).unwrap();
        r0[0] = 1.0;
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        let err_3 = lower_rust_dsp_to_blood(
            p0_3_empty,
            &LowerConfig {
                struct_name: Some("EmptyDisjoint"),
                ..LowerConfig::for_spec("lowered_r9_3e", &dual_spec)
            },
        )
        .unwrap_err()
        .to_string();
        assert!(
            err_3.contains("empty `Array2D`"),
            "unexpected error for P0 #3 empty: {err_3}"
        );

        // P1 #5: Fixed-array `copy_from_slice` on heap-owning elements must fail closed.
        let p1_5_heap_copy = r#"
pub struct HeapArrCopy { a: [Vec<f32>; 2], b: [Vec<f32>; 2] }
impl HeapArrCopy {
    pub fn new(_sr: f32) -> Self {
        Self { a: [vec![0.0; 4], vec![0.0; 4]], b: [vec![0.0; 4], vec![0.0; 4]] }
    }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
    pub fn reset(&mut self) { self.a.copy_from_slice(&self.b); }
    pub fn process_planar(
        &mut self,
        input: [&[f32]; 2],
        _insert: Option<[&[f32]; 2]>,
        output: [&mut [f32]; 2],
        _send: Option<[&mut [f32]; 2]>,
    ) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        let err_5 = lower_rust_dsp_to_blood(
            p1_5_heap_copy,
            &LowerConfig {
                struct_name: Some("HeapArrCopy"),
                ..LowerConfig::for_spec("lowered_r9_5", &dual_spec)
            },
        )
        .unwrap_err()
        .to_string();
        assert!(
            err_5.contains("copy_from_slice") && err_5.contains("heap-owning"),
            "unexpected error for P1 #5: {err_5}"
        );

        // Positive regression: P0 #2 (`get_mut` with `else`), P0 #3 (typed `f64` `get_disjoint_mut` +
        // read inference), P0 #4 (3-port `min_u64` fold + null-guarded `OptInputStereo` length + `Some`),
        // P1 #6 (`subslice_output_bindings` `as_chunks_mut::<4>()`).
        let ok_src = r#"
use manifold_node::simd::Simd4;
pub struct Round9Ok { gain: f32 }
impl Round9Ok {
    pub fn new(_sr: f32) -> Self { Self { gain: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.gain) }
    pub fn reset(&mut self) {}
    fn helper(&mut self, dry: [&[f32]; 2], ins: Option<[&[f32]; 2]>, out: [&mut [f32]; 2]) {
        let [ol, or] = out;
        let frames = ol.len().min(or.len());
        for i in 0..frames {
            let add = if let Some(ins) = ins { ins[0][i] } else { 0.0 };
            ol[i] = dry[0][i] + add;
            or[i] = dry[1][i];
        }
    }
    pub fn process_planar(
        &mut self,
        input: [&[f32]; 2],
        insert: Option<[&[f32]; 2]>,
        output: [&mut [f32]; 2],
        _send: Option<[&mut [f32]; 2]>,
    ) {
        let [out_l, out_r] = output;
        let frames = out_l.len().min(out_r.len());
        let mut rows_f64: [[f64; 4]; 2] = [[0.0; 4]; 2];
        let [r0, r1] = rows_f64.get_disjoint_mut([0, 1]).unwrap();
        r0[0] = 1.5;
        r1[0] += 2.5;
        let x: f64 = r0[0].max(r1[0]);
        let dry = [&input[0][0..frames], &input[1][0..frames]];
        let ins_sub = insert.map(|p| [&p[0][0..frames], &p[1][0..frames]]);
        let outs = [&mut out_l[0..frames], &mut out_r[0..frames]];
        self.helper(dry, ins_sub, outs);
        self.helper(dry, Some(dry), outs);
        if let Some(side) = out_l.get_mut(0..frames) {
            let (oc, orem) = side.as_chunks_mut::<4>();
            let (ic, irem) = input[0].as_chunks::<4>();
            for (o, i4) in oc.iter_mut().zip(ic.iter()) {
                (Simd4::load(i4) + Simd4::splat(x as f32)).store(o);
            }
            for (s, &v) in orem.iter_mut().zip(irem.iter()) {
                *s = v;
            }
        } else {
            out_l.fill(0.0);
        }
    }
}
"#;
        let ok_pkg = lower_rust_dsp_to_blood(
            ok_src,
            &LowerConfig {
                struct_name: Some("Round9Ok"),
                ..LowerConfig::for_spec("lowered_r9_ok", &dual_spec)
            },
        )
        .expect("lower Round9Ok");
        assert!(
            ok_pkg.lib_blood.contains("rows_f64[__gdm_")
                && ok_pkg.lib_blood.contains("] = 1.5\n")
                && ok_pkg.lib_blood.contains("] += 2.5\n")
                && ok_pkg.lib_blood.contains("max_f64(rows_f64[__gdm_")
                && ok_pkg
                    .lib_blood
                    .contains("} else {\n            fill_buf(out_l, frames, 0.0f32)")
                && ok_pkg.lib_blood.contains("min_u64(min_u64(__sbn_")
                && ok_pkg.lib_blood.contains("if !__sbl_")
                && ok_pkg.lib_blood.contains("__gmp_"),
            "Round 9 P0 #2/#3/#4 + P1 #6 lowering mismatch:\n{}",
            ok_pkg.lib_blood
        );
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn wave_j_fixed_vec_nested_heap_and_dynamic_tail_regressions() {
        use crate::lowerer::{LowerConfig, LowerError, LowerTailSpec, lower_rust_dsp_to_blood};
        use manifold_node::{CustomNodeSpec, CustomParamSpec, CustomPortSpec};

        let stereo_spec = CustomNodeSpec {
            type_id: "test/wave-j".into(),
            display_name: "WaveJ".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec {
                id: 0,
                name: "decay".into(),
                label: "Decay".into(),
                min: 0.2,
                max: 10.0,
                default: 2.0,
                unit: "s".into(),
                discrete: false,
            }],
        };

        // 1. Dynamic `Vec<Helper>` mutation (`.push()` outside ctor) MUST fail closed.
        let dyn_push_src = r#"
const N: usize = 4;
struct Line { buf: Vec<f32> }
impl Line {
    fn new() -> Self { Self { buf: vec![0.0; 16] } }
}
pub struct DynVecNode { lines: Vec<Line> }
impl DynVecNode {
    pub fn new(_sr: f32) -> Self {
        Self { lines: (0..N).map(|_| Line::new()).collect() }
    }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool {
        self.lines.push(Line::new());
        true
    }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        assert!(
            matches!(
                lower_rust_dsp_to_blood(
                    dyn_push_src,
                    &LowerConfig {
                        struct_name: Some("DynVecNode"),
                        ..LowerConfig::for_spec("lowered_wj_dyn", &stereo_spec)
                    }
                ),
                Err(LowerError::UnsupportedFieldType { .. })
            ),
            "Vec<Helper> mutated with .push() must fail closed"
        );

        // 2. Discarded heap-owning helper struct literal outside ctor field init MUST fail closed.
        let leaked_helper_lit = r#"
struct Ear { delay: Vec<f32> }
impl Ear { fn new() -> Self { Self { delay: vec![0.0; 8] } } }
struct Speaker { left: Ear }
pub struct LeakLitNode { gain: f32 }
impl LeakLitNode {
    pub fn new(_sr: f32) -> Self { Self { gain: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.gain) }
    pub fn reset(&mut self) {
        let _leaked = Speaker { left: Ear::new() };
    }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                leaked_helper_lit,
                &LowerConfig {
                    struct_name: Some("LeakLitNode"),
                    ..LowerConfig::for_spec("lowered_wj_leak", &stereo_spec)
                }
            )
            .is_err(),
            "heap-owning helper literal outside ctor field init must fail closed"
        );

        // 3. Struct destructuring on a heap-owning helper MUST fail closed.
        let heap_destruct_src = r#"
struct HeapHelper { buf: Vec<f32>, gain: f32 }
impl HeapHelper { fn new() -> Self { Self { buf: vec![0.0; 8], gain: 1.0 } } }
pub struct DestructHeapNode { h: HeapHelper }
impl DestructHeapNode {
    pub fn new(_sr: f32) -> Self { Self { h: HeapHelper::new() } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.h.gain) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        let HeapHelper { gain, .. } = self.h;
        for i in 0..frames { ol[i] = il[i] * gain; or[i] = ir[i] * gain; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                heap_destruct_src,
                &LowerConfig {
                    struct_name: Some("DestructHeapNode"),
                    ..LowerConfig::for_spec("lowered_wj_destruct", &stereo_spec)
                }
            )
            .is_err(),
            "struct destructuring on heap-owning helper must fail closed"
        );

        // 4. `break`/`continue` inside unrolled 2-tuple array literal loop MUST fail closed.
        let tuple_ctrl_src = r#"
pub struct TupleCtrlNode { g: f32 }
impl TupleCtrlNode {
    pub fn new(_sr: f32) -> Self { Self { g: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.g) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        let mut s = 0.0f32;
        for (a, b) in [(0, 1), (2, 3)] {
            if a == 0 { continue; }
            s += (a + b) as f32;
        }
        for i in 0..frames { ol[i] = il[i] + s; or[i] = ir[i] + s; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                tuple_ctrl_src,
                &LowerConfig {
                    struct_name: Some("TupleCtrlNode"),
                    ..LowerConfig::for_spec("lowered_wj_tctrl", &stereo_spec)
                }
            )
            .is_err(),
            "continue inside unrolled 2-tuple array loop must fail closed"
        );

        // 5. Dynamic `LowerTailSpec::Method` validates missing / wrong-signature tail methods
        //    and emits live `dsp_tail_samples(dsp_ptr.read())` without redundant `.to_u32()` on `u32`.
        let dyn_tail_src = r#"
pub struct DynTailNode { sr: f32, decay: f32 }
impl DynTailNode {
    pub fn new(sr: f32) -> Self { Self { sr, decay: 2.0 } }
    pub fn set_parameter(&mut self, id: u32, v: f32) -> bool {
        if id == 0 && v.is_finite() { self.decay = v.clamp(0.2, 10.0); true } else { false }
    }
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        if id == 0 { Some(self.decay) } else { None }
    }
    pub fn reset(&mut self) {}
    pub fn tail_samples(&self) -> u32 { (self.decay * self.sr) as u32 }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                dyn_tail_src,
                &LowerConfig {
                    struct_name: Some("DynTailNode"),
                    tail: LowerTailSpec::Method("missing_tail"),
                    ..LowerConfig::for_spec("lowered_wj_tail_bad", &stereo_spec)
                }
            )
            .is_err(),
            "missing LowerTailSpec::Method must fail closed"
        );
        let tail_pkg = lower_rust_dsp_to_blood(
            dyn_tail_src,
            &LowerConfig {
                struct_name: Some("DynTailNode"),
                tail: LowerTailSpec::Method("tail_samples"),
                ..LowerConfig::for_spec("lowered_wj_tail_ok", &stereo_spec)
            },
        )
        .expect("valid LowerTailSpec::Method(tail_samples)");
        assert!(
            tail_pkg
                .lib_blood
                .contains("dsp_tail_samples(dsp_ptr.read())\n")
                && !tail_pkg
                    .lib_blood
                    .contains("dsp_tail_samples(dsp_ptr.read()).to_u32()"),
            "u32 tail method must not emit invalid .to_u32():\n{}",
            tail_pkg.lib_blood
        );
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn round11_and_wave_k_regressions() {
        use crate::lowerer::{LowerConfig, LowerTailSpec, lower_rust_dsp_to_blood};
        use manifold_node::{CustomNodeSpec, CustomParamSpec, CustomPortSpec};

        let stereo_spec = CustomNodeSpec {
            type_id: "test/r11k".into(),
            display_name: "R11K".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec {
                id: 0,
                name: "g".into(),
                label: "G".into(),
                min: 0.0,
                max: 1.0,
                default: 0.5,
                unit: "".into(),
                discrete: false,
            }],
        };

        // 1. Round 11 P0 #1: Ring::new / BlockAllpass::new / DelayBank::new MUST be rejected outside ctor field init.
        for (name, body) in [
            ("RingLeak", "let _tmp = Ring::new(64); Self { g: 1.0 }"),
            (
                "AllpassLeak",
                "let _tmp = BlockAllpass::new(16); Self { g: 1.0 }",
            ),
            (
                "DelayBankLeak",
                "let _tmp = DelayBank::new([64.0; 8]); Self { g: 1.0 }",
            ),
        ] {
            let src = format!(
                r#"
pub struct {name} {{ g: f32 }}
impl {name} {{
    pub fn new(_sr: f32) -> Self {{ {body} }}
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool {{ true }}
    pub fn target_parameter(&self, _id: u32) -> Option<f32> {{ Some(self.g) }}
    pub fn reset(&mut self) {{}}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {{
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for i in 0..frames {{ ol[i] = il[i]; or[i] = ir[i]; }}
    }}
}}
"#
            );
            assert!(
                lower_rust_dsp_to_blood(
                    &src,
                    &LowerConfig {
                        struct_name: Some(name),
                        ..LowerConfig::for_spec("lowered_r11_leak", &stereo_spec)
                    }
                )
                .is_err(),
                "{name} must reject leaked RtMem allocation outside struct field init"
            );
        }

        // 2. Round 11 P0 #2: (0..N).map().collect() length mismatch & untyped heap collect,
        //    plus Array::map / Array2D::map over heap-owning inputs or heap outputs outside ctor.
        let bad_range_len_src = r#"
struct H { b: Vec<f32> }
impl H { fn new() -> Self { Self { b: vec![0.0; 4] } } }
pub struct BadRangeLen { hs: [H; 4] }
impl BadRangeLen {
    pub fn new(_sr: f32) -> Self { Self { hs: (0..2).map(|_| H::new()).collect() } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                bad_range_len_src,
                &LowerConfig {
                    struct_name: Some("BadRangeLen"),
                    ..LowerConfig::for_spec("lowered_r11_rlen", &stereo_spec)
                }
            )
            .is_err(),
            "(0..2).map().collect() for [H; 4] must fail closed"
        );

        let heap_arr_map_src = r#"
struct H { b: Vec<f32> }
impl H { fn new() -> Self { Self { b: vec![0.0; 4] } } }
pub struct HeapArrMap { hs: [H; 2] }
impl HeapArrMap {
    pub fn new(_sr: f32) -> Self { Self { hs: [H::new(), H::new()] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        let _copy = self.hs.map(|x| x);
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                heap_arr_map_src,
                &LowerConfig {
                    struct_name: Some("HeapArrMap"),
                    ..LowerConfig::for_spec("lowered_r11_hmap", &stereo_spec)
                }
            )
            .is_err(),
            "Array::map over heap-owning elements must fail closed"
        );

        // 3. Round 11 P0 #3: reject double-move `Self { a: v, b: v }`, and accept renamed `Vec<H>` local -> field.
        let double_move_src = r#"
struct H { b: Vec<f32> }
impl H { fn new() -> Self { Self { b: vec![0.0; 4] } } }
pub struct DoubleMove { a: H, b: H }
impl DoubleMove {
    pub fn new(_sr: f32) -> Self {
        let h = H::new();
        Self { a: h, b: h }
    }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                double_move_src,
                &LowerConfig {
                    struct_name: Some("DoubleMove"),
                    ..LowerConfig::for_spec("lowered_r11_dmove", &stereo_spec)
                }
            )
            .is_err(),
            "double-move of heap local into two fields must fail closed"
        );
        let alias_copy_src = r#"
struct H { b: Vec<f32> }
impl H { fn new() -> Self { Self { b: vec![0.0; 4] } } }
pub struct AliasCopy { a: H, b: H }
impl AliasCopy {
    pub fn new(_sr: f32) -> Self {
        let h = H::new();
        let h2 = h;
        Self { a: h, b: h2 }
    }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                alias_copy_src,
                &LowerConfig {
                    struct_name: Some("AliasCopy"),
                    ..LowerConfig::for_spec("lowered_r11_acopy", &stereo_spec)
                }
            )
            .is_err(),
            "aliasing heap local through `let h2 = h` must fail closed"
        );

        let renamed_vec_src = r#"
const SPECS: [f32; 2] = [1.0, 2.0];
struct H { b: Vec<f32>, g: f32 }
impl H { fn new(g: f32) -> Self { Self { b: vec![0.0; 4], g } } }
pub struct RenamedVec { delay_lines: Vec<H> }
impl RenamedVec {
    pub fn new(_sr: f32) -> Self {
        let mut lines = Vec::with_capacity(2);
        for &g in &SPECS {
            lines.push(H::new(g));
        }
        Self { delay_lines: lines }
    }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.delay_lines[0].g) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        let renamed_pkg = lower_rust_dsp_to_blood(
            renamed_vec_src,
            &LowerConfig {
                struct_name: Some("RenamedVec"),
                ..LowerConfig::for_spec("lowered_r11_rvec", &stereo_spec)
            },
        )
        .expect("renamed Pattern B Vec<Helper> local moved into struct field must succeed");
        assert!(renamed_pkg.lib_blood.contains("delay_lines: [H; 2]"));

        // 4. Round 11 P1 #4: `usize` tail method MUST clamp with `min_u64(..., 0xffff_fffeu64).to_u32()`.
        let usize_tail_src = r#"
pub struct UsizeTail { sr: f32 }
impl UsizeTail {
    pub fn new(sr: f32) -> Self { Self { sr } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.sr) }
    pub fn reset(&mut self) {}
    pub fn tail_samples(&self) -> usize { self.sr as usize }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        let utail_pkg = lower_rust_dsp_to_blood(
            usize_tail_src,
            &LowerConfig {
                struct_name: Some("UsizeTail"),
                tail: LowerTailSpec::Method("tail_samples"),
                ..LowerConfig::for_spec("lowered_r11_utail", &stereo_spec)
            },
        )
        .expect("usize tail method");
        assert!(
            utail_pkg
                .lib_blood
                .contains("min_u64(dsp_tail_samples(dsp_ptr.read()), 0xffff_fffeu64).to_u32()"),
            "usize tail method must clamp below u32::MAX sentinel:\n{}",
            utail_pkg.lib_blood
        );

        // 5. Round 11 P1 #5: `infer_fixed_vec_helper_len` fails closed on early-return ctor branches.
        let branch_vec_src = r#"
struct H { b: Vec<f32> }
impl H { fn new() -> Self { Self { b: vec![0.0; 4] } } }
pub struct BranchVec { hs: Vec<H> }
impl BranchVec {
    pub fn new(sr: f32) -> Self {
        if sr < 1000.0 {
            return Self { hs: (0..2).map(|_| H::new()).collect() };
        }
        Self { hs: (0..4).map(|_| H::new()).collect() }
    }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                branch_vec_src,
                &LowerConfig {
                    struct_name: Some("BranchVec"),
                    ..LowerConfig::for_spec("lowered_r11_bvec", &stereo_spec)
                }
            )
            .is_err(),
            "early-return branching Vec<Helper> ctor must fail closed"
        );

        // 6. Round 11 P1 #6: `std::array::from_fn` rejects heap-owning output outside ctor or with early return.
        let bad_from_fn_src = r#"
struct H { b: Vec<f32> }
impl H { fn new() -> Self { Self { b: vec![0.0; 4] } } }
pub struct BadFromFn { g: f32 }
impl BadFromFn {
    pub fn new(_sr: f32) -> Self { Self { g: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.g) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        let _leak: [H; 2] = std::array::from_fn(|_| H::new());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                bad_from_fn_src,
                &LowerConfig {
                    struct_name: Some("BadFromFn"),
                    ..LowerConfig::for_spec("lowered_r11_ffn", &stereo_spec)
                }
            )
            .is_err(),
            "std::array::from_fn producing heap elements outside ctor must fail closed"
        );

        // 7. Wave K: reject by-value `for` loop over heap-owning array, and verify Wave K constructs lower cleanly.
        let heap_for_val_src = r#"
struct H { b: Vec<f32> }
impl H { fn new() -> Self { Self { b: vec![0.0; 4] } } }
pub struct HeapForVal { hs: [H; 2] }
impl HeapForVal {
    pub fn new(_sr: f32) -> Self { Self { hs: [H::new(), H::new()] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for _h in self.hs {}
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                heap_for_val_src,
                &LowerConfig {
                    struct_name: Some("HeapForVal"),
                    ..LowerConfig::for_spec("lowered_wk_hfor", &stereo_spec)
                }
            )
            .is_err(),
            "by-value for loop over heap-owning fixed array must fail closed"
        );

        let wave_k_ok_src = r#"
const TABLE: [f64; 3] = [0.25, 0.5, 1.0];
pub struct WaveKNode { a: [f32; 2], b: [f32; 2], c: [f32; 2] }
impl WaveKNode {
    pub fn new(_sr: f32) -> Self { Self { a: [0.0; 2], b: [0.0; 2], c: [0.0; 2] } }
    pub fn set_parameter(&mut self, id: u32, v: f32) -> bool {
        if id == 0 && v.is_finite() {
            let max_i = (TABLE.len() - 1) as f32;
            self.a[0] = v.clamp(0.0, max_i);
            true
        } else {
            false
        }
    }
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        if id == 0 { Some(self.a[0]) } else { None }
    }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        let (x, y) = if self.a[0] >= 0.5 {
            let scale = 2.0_f64;
            (TABLE[0] * scale, TABLE[1] * scale)
        } else {
            (f64::from(self.a[0]), f64::from(self.b[0]))
        };
        let peak = self
            .a
            .iter()
            .chain(self.b.iter())
            .chain(self.c.iter())
            .fold((x + y) as f32, |p, v| p.max(v.abs()));
        let weights = [0.25_f32, 0.25_f32, 0.25_f32, 0.25_f32];
        let mut acc = 0.0_f32;
        for w in weights {
            acc += w * peak;
        }
        let any_nz = [0, 1].iter().any(|&i| self.a[i].abs() > 1e-6);
        let mut tmp = [0.0_f32; 16];
        let mut dst = [0.0_f32; 16];
        let n = frames.min(16);
        dst[..n].copy_from_slice(&tmp[..n]);
        for i in 0..frames {
            let g = if any_nz { acc } else { dst[0] };
            ol[i] = il[i] + g;
            or[i] = ir[i] + g;
        }
    }
}
"#;
        let wk_pkg = lower_rust_dsp_to_blood(
            wave_k_ok_src,
            &LowerConfig {
                struct_name: Some("WaveKNode"),
                ..LowerConfig::for_spec("lowered_wk_ok", &stereo_spec)
            },
        )
        .expect("Wave K constructs must lower cleanly");
        assert!(wk_pkg.lib_blood.contains("(f64, f64)"));
        assert!(wk_pkg.lib_blood.contains("[0u64, 1u64]"));
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn wave_l_extra_sources_slice_fns_and_mut_slice_closure_regressions() {
        use crate::lowerer::{LowerConfig, lower_rust_dsp_to_blood};
        use manifold_node::{CustomNodeSpec, CustomParamSpec, CustomPortSpec};

        let stereo_spec = CustomNodeSpec {
            type_id: "test/wave-l".into(),
            display_name: "WaveL".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec {
                id: 0,
                name: "g".into(),
                label: "G".into(),
                min: 0.0,
                max: 1.0,
                default: 0.5,
                unit: "".into(),
                discrete: false,
            }],
        };

        // 1. Round 12 hygiene: `(h, 0.0)` tuple copy of a heap local MUST NOT pass `safe_scalar_read`.
        let tup_copy_src = r#"
struct H { b: Vec<f32> }
impl H { fn new() -> Self { Self { b: vec![0.0; 4] } } }
pub struct TupCopy { a: H }
impl TupCopy {
    pub fn new(_sr: f32) -> Self {
        let h = H::new();
        let _leak = (h, 0.0f32);
        Self { a: h }
    }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for i in 0..frames { ol[i] = il[i]; or[i] = ir[i]; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                tup_copy_src,
                &LowerConfig {
                    struct_name: Some("TupCopy"),
                    ..LowerConfig::for_spec("lowered_wl_tupcopy", &stereo_spec)
                }
            )
            .is_err(),
            "tuple wrapping a heap local must fail closed in constructor"
        );

        // 2. Duplicate symbols & conflicting f32/f64 math consts across `extra_sources` MUST fail closed.
        let primary_src = r#"
use std::f32::consts::PI;
const SHARED: f32 = 1.0;
pub struct MultiMod { g: f32 }
impl MultiMod {
    pub fn new(_sr: f32) -> Self { Self { g: SHARED + PI * 0.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.g) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        for i in 0..frames { ol[i] = il[i] * self.g; or[i] = ir[i] * self.g; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                primary_src,
                &LowerConfig {
                    struct_name: Some("MultiMod"),
                    extra_sources: vec!["const SHARED: f32 = 2.0;"],
                    ..LowerConfig::for_spec("lowered_wl_dupconst", &stereo_spec)
                }
            )
            .is_err(),
            "duplicate const across extra_sources must fail closed"
        );
        assert!(
            lower_rust_dsp_to_blood(
                primary_src,
                &LowerConfig {
                    struct_name: Some("MultiMod"),
                    extra_sources: vec!["use std::f64::consts::PI; const OTHER: f64 = PI;"],
                    ..LowerConfig::for_spec("lowered_wl_piconflict", &stereo_spec)
                }
            )
            .is_err(),
            "conflicting f32 vs f64 PI import across extra_sources must fail closed"
        );

        // 3. Recursive `&[f32]` slice free fn and `&mut` scalar param in slice free fn MUST fail closed.
        let rec_slice_src = r#"
fn bad_rec(a: &[f32]) -> f32 { bad_rec(a) }
pub struct RecSlice { g: f32 }
impl RecSlice {
    pub fn new(_sr: f32) -> Self { Self { g: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.g) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        let buf = [1.0f32; 8];
        let v = bad_rec(&buf);
        for i in 0..frames { ol[i] = il[i] * v; or[i] = ir[i] * v; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                rec_slice_src,
                &LowerConfig {
                    struct_name: Some("RecSlice"),
                    ..LowerConfig::for_spec("lowered_wl_rec", &stereo_spec)
                }
            )
            .is_err(),
            "recursive slice free function must fail closed"
        );

        let mut_param_slice_src = r#"
fn bad_mut(a: &[f32], out: &mut f32) -> f32 { *out = a[0]; a[0] }
pub struct MutSliceFn { g: f32 }
impl MutSliceFn {
    pub fn new(_sr: f32) -> Self { Self { g: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.g) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        let buf = [1.0f32; 8];
        let mut x = 0.0f32;
        let v = bad_mut(&buf, &mut x);
        for i in 0..frames { ol[i] = il[i] * v; or[i] = ir[i] * v; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                mut_param_slice_src,
                &LowerConfig {
                    struct_name: Some("MutSliceFn"),
                    ..LowerConfig::for_spec("lowered_wl_mutfn", &stereo_spec)
                }
            )
            .is_err(),
            "&mut scalar param in slice free function must fail closed"
        );

        // 4. Local closure with `&mut [f32]` + early `return` or planar buffer arg MUST fail closed.
        let mut_cl_ret_src = r#"
pub struct MutClRet { g: f32 }
impl MutClRet {
    pub fn new(_sr: f32) -> Self { Self { g: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.g) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input; let [ol, or] = output; let frames = ol.len().min(or.len());
        let fill_fn = |dst: &mut [f32]| {
            if dst.len() == 0 { return; }
            dst[0] = 1.0;
        };
        let mut arr = [0.0f32; 4];
        fill_fn(&mut arr);
        for i in 0..frames { ol[i] = il[i] * arr[0]; or[i] = ir[i] * arr[0]; }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                mut_cl_ret_src,
                &LowerConfig {
                    struct_name: Some("MutClRet"),
                    ..LowerConfig::for_spec("lowered_wl_clret", &stereo_spec)
                }
            )
            .is_err(),
            "&mut [f32] closure containing early return must fail closed"
        );

        // 5. Real `pitch_shifter.rs` + `shimmer.rs` with `extra_sources: [splicer.rs]` lower cleanly.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let splicer_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/splicer.rs")).unwrap();
        let ps_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/pitch_shifter.rs"))
                .unwrap();
        let ps_rust = manifold_pack_fx::pack::pitch_shifter_factory();
        let ps_pkg = lower_rust_dsp_to_blood(
            &ps_src,
            &LowerConfig {
                struct_name: Some("PitchShifter"),
                ctor_args: vec![crate::lowerer::CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 4]".into(),
                    clamp_range: None,
                }],
                tail: crate::lowerer::LowerTailSpec::Seconds(0.5),
                extra_sources: vec![&splicer_src],
                ..LowerConfig::for_factory("lowered_wl_ps", &ps_rust)
            },
        )
        .expect("lower PitchShifter with extra_sources splicer.rs");
        assert!(ps_pkg.lib_blood.contains("fn fn_dot_120_120("));
        assert!(ps_pkg.lib_blood.contains("fn fn_wsola_similarity_120_264("));
        assert!(ps_pkg.lib_blood.contains("pub struct BandLimiter"));

        let shim_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/shimmer.rs")).unwrap();
        let shim_rust = manifold_pack_fx::pack::shimmer_factory();
        let shim_pkg = lower_rust_dsp_to_blood(
            &shim_src,
            &LowerConfig {
                struct_name: Some("Shimmer"),
                ctor_args: vec![crate::lowerer::CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 6]".into(),
                    clamp_range: None,
                }],
                tail: crate::lowerer::LowerTailSpec::Seconds(8.0),
                extra_sources: vec![&splicer_src],
                ..LowerConfig::for_factory("lowered_wl_shim", &shim_rust)
            },
        )
        .expect("lower Shimmer with extra_sources splicer.rs");
        assert!(shim_pkg.lib_blood.contains("block_allpass_clear"));
        assert!(shim_pkg.lib_blood.contains("h_Splicer_read"));
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn tank_wake_uses_the_selected_port_and_rejects_short_views() {
        use crate::lowerer::{CtorArgBinding, LowerConfig, LowerTailSpec, lower_rust_dsp_to_blood};
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../manifold-pack-fx/src");
        for (file, ty, factory, params, tail) in [
            (
                "fdn_tank.rs",
                "FdnTank",
                &manifold_pack_fx::pack::fdn_tank_factory()
                    as &dyn manifold_node::custom_node::CustomNodeFactory,
                18,
                12.0,
            ),
            (
                "diffuser.rs",
                "Diffuser",
                &manifold_pack_fx::pack::diffuser_factory(),
                9,
                2.0,
            ),
        ] {
            let src = std::fs::read_to_string(root.join(file)).unwrap();
            let config = LowerConfig {
                struct_name: Some(ty),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: format!("[f32; {params}]"),
                    clamp_range: None,
                }],
                tail: LowerTailSpec::Seconds(tail),
                ..LowerConfig::for_factory("tank_wake", factory)
            };
            let code = lower_rust_dsp_to_blood(&src, &config)
                .expect("lower tank")
                .lib_blood;
            assert!(
                code.contains(
                    "sleep_gate_wake_offset(__self.gate, in_l, in_r, frames, input_peak)"
                )
            );
            assert!(code.contains("w.remaining = 32u64"));
            if ty == "FdnTank" {
                assert!(code.contains("block_peak_buf(sc_l, sc_r, frames)"));
                assert!(code.contains(
                    "sleep_gate_wake_offset(__self.gate, sc_l, sc_r, frames, input_peak)"
                ));
            }
            let bad = src.replace(
                ".wake_offset(input, input_peak)",
                ".wake_offset([&input[0][..1], &input[1][..1]], input_peak)",
            );
            assert_ne!(bad, src);
            assert!(lower_rust_dsp_to_blood(&bad, &config).is_err());
        }
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn round13_and_wave_m_regressions() {
        use crate::lowerer::{LowerConfig, LowerResourceSpec, lower_rust_dsp_to_blood};
        use manifold_node::{CustomNodeSpec, CustomParamSpec, CustomPortSpec};

        let stereo_spec = CustomNodeSpec {
            type_id: "test/round13".into(),
            display_name: "Round 13".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec {
                id: 0,
                name: "gain".into(),
                label: "Gain".into(),
                min: 0.0,
                max: 2.0,
                default: 1.0,
                unit: String::new(),
                discrete: false,
            }],
        };

        // 1a. Round 13 P1 #1: `&mut [f32]` closure shadowing caller `buf` via inner `let` must fail closed.
        let shadow_mut_slice_local = r#"
pub struct S { g: f32 }
impl S {
    pub fn new(_sr: f32) -> Self { Self { g: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, v: f32) -> bool { self.g = v; true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.g) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input;
        let [ol, or] = output;
        let mut buf = [0.0f32; 4];
        let fill = |dst: &mut [f32]| {
            let mut buf = [9.0f32; 4];
            dst[0] = buf[0];
        };
        fill(&mut buf);
        for i in 0..ol.len() {
            ol[i] = il[i] + buf[0];
            or[i] = ir[i];
        }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                shadow_mut_slice_local,
                &LowerConfig::for_spec("r13_sh1", &stereo_spec)
            )
            .is_err(),
            "closure shadowing caller `&mut [f32]` local must fail closed"
        );

        // 1b. Round 13 P1 #1: `&mut [f32]` closure shadowing caller `buf` via scalar param must fail closed.
        let shadow_mut_slice_param = r#"
pub struct S { g: f32 }
impl S {
    pub fn new(_sr: f32) -> Self { Self { g: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, v: f32) -> bool { self.g = v; true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.g) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input;
        let [ol, or] = output;
        let mut buf = [0.0f32; 4];
        let fill = |dst: &mut [f32], buf: f32| {
            dst[0] = buf;
        };
        fill(&mut buf, 1.0);
        for i in 0..ol.len() {
            ol[i] = il[i] + buf[0];
            or[i] = ir[i];
        }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                shadow_mut_slice_param,
                &LowerConfig::for_spec("r13_sh2", &stereo_spec)
            )
            .is_err(),
            "closure shadowing caller `&mut [f32]` via scalar param must fail closed"
        );

        // 1c. Round 13 P1 #1: `&mut f32` closure shadowing caller `acc` via inner `let` must fail closed.
        let shadow_mut_scalar = r#"
pub struct S { g: f32 }
impl S {
    pub fn new(_sr: f32) -> Self { Self { g: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, v: f32) -> bool { self.g = v; true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.g) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input;
        let [ol, or] = output;
        let mut acc: f32 = 0.0;
        let add = |dst: &mut f32| {
            let acc: f32 = 5.0;
            *dst = acc;
        };
        add(&mut acc);
        for i in 0..ol.len() {
            ol[i] = il[i] + acc;
            or[i] = ir[i];
        }
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                shadow_mut_scalar,
                &LowerConfig::for_spec("r13_sh3", &stereo_spec)
            )
            .is_err(),
            "closure shadowing caller `&mut f32` local must fail closed"
        );

        // 1d. Valid `&mut [f32]` closure where the mut-slice param itself shares caller name MUST succeed.
        let same_name_mut_slice = r#"
pub struct S { g: f32 }
impl S {
    pub fn new(_sr: f32) -> Self { Self { g: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, v: f32) -> bool { self.g = v; true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.g) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input;
        let [ol, or] = output;
        let mut buf = [0.0f32; 4];
        let fill = |buf: &mut [f32]| {
            for (i, slot) in buf.iter_mut().enumerate() {
                *slot = i as f32;
                let live = slot.abs();
                *slot = live + 1.0;
            }
        };
        fill(&mut buf);
        for i in 0..ol.len() {
            ol[i] = il[i] + buf[0];
            or[i] = ir[i];
        }
    }
}
"#;
        let pkg_1d = lower_rust_dsp_to_blood(
            same_name_mut_slice,
            &LowerConfig::for_spec("r13_sh4", &stereo_spec),
        )
        .expect("mut-slice closure with matching param name and live auto-deref must lower");
        assert!(
            pkg_1d.lib_blood.contains("abs_f32(buf["),
            "1c-mut-slice-enum must resolve bare auto-deref `slot.abs()` through live `mut_ref_aliases`"
        );

        // 2. Round 13 P1 #2: `0b-rem4/8` planar + row mutable zip must NOT emit stale `let w: f32`
        //    and MUST resolve bare `w.abs()` against the live slot.
        let rem4_live_src = r#"
pub struct S { g: f32 }
impl S {
    pub fn new(_sr: f32) -> Self { Self { g: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, v: f32) -> bool { self.g = v; true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.g) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input;
        let [ol, or] = output;
        let (_o_chunks, o_rem) = ol.as_chunks_mut::<4>();
        let (_i_chunks, i_rem) = il.as_chunks::<4>();
        for (w, &x) in o_rem.iter_mut().zip(i_rem) {
            *w = x - 2.0;
            let live = w.abs();
            *w = live;
        }
        let mut row = [0.0f32; 6];
        let src = [1.0f32; 6];
        let (_r_chunks, r_rem) = row.as_chunks_mut::<4>();
        let (_s_chunks, s_rem) = src.as_chunks::<4>();
        for (rw, &sx) in r_rem.iter_mut().zip(s_rem) {
            *rw = sx - 3.0;
            let rlive = rw.abs();
            *rw = rlive;
        }
        for i in 0..or.len() {
            or[i] = ir[i] + row[5];
        }
    }
}
"#;
        let rem4_pkg = lower_rust_dsp_to_blood(
            rem4_live_src,
            &LowerConfig::for_spec("r13_rem", &stereo_spec),
        )
        .expect("0b-rem4/8 live auto-deref must lower");
        assert!(
            !rem4_pkg.lib_blood.contains("let w: f32 ="),
            "0b-rem4/8 planar mut zip must not emit stale `let w: f32` snapshot"
        );
        assert!(
            !rem4_pkg.lib_blood.contains("let rw: f32 ="),
            "0b-rem4/8 row mut zip must not emit stale `let rw: f32` snapshot"
        );
        assert!(
            rem4_pkg.lib_blood.contains("abs_f32(out_l.read_at("),
            "0b-rem4/8 planar bare `w.abs()` must read live `out_l.read_at(...)`"
        );
        assert!(
            rem4_pkg.lib_blood.contains("abs_f32(row["),
            "0b-rem4/8 row bare `rw.abs()` must read live `row[...]`"
        );

        // 3. Round 13 P1 #3 & #4: slice free fn params named `in_l`/`frames` called from
        //    `process_planar`, plus primary-file `const` depending on an `extra_sources` `const`.
        let extra_const_src = r#"
pub const EXTRA_WINDOW: usize = 8;
pub fn dot(in_l: &[f32], frames: usize) -> f32 {
    let mut s = 0.0f32;
    let n = frames.min(in_l.len());
    for i in 0..n {
        s += in_l[i];
    }
    s
}
"#;
        let primary_const_src = r#"
const DOUBLED_WIN: usize = EXTRA_WINDOW * 2;
pub struct S { buf: [f32; DOUBLED_WIN], g: f32 }
impl S {
    pub fn new(_sr: f32) -> Self { Self { buf: [0.0; DOUBLED_WIN], g: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, v: f32) -> bool { self.g = v; true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.g) }
    pub fn reset(&mut self) {}
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input;
        let [ol, or] = output;
        let acc = dot(&self.buf, 4);
        for i in 0..ol.len() {
            ol[i] = il[i] + acc;
            or[i] = ir[i];
        }
    }
}
"#;
        let mut cfg_34 = LowerConfig::for_spec("r13_p34", &stereo_spec);
        cfg_34.extra_sources = vec![extra_const_src];
        let pkg_34 = lower_rust_dsp_to_blood(primary_const_src, &cfg_34).expect(
            "cross-file int_consts fixed-point and slice fn param `in_l`/`frames` must lower",
        );
        assert!(pkg_34.lib_blood.contains("buf: [f32; 16]"));
        assert!(pkg_34.lib_blood.contains("fn fn_dot_16("));

        // 4. Wave M: real `mseg.rs` and `automation_lane.rs` emit per-handle TransportState,
        //    2-slice `receive_resource`, `apply_command`, fieldless enum, and saturating cast.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mseg_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-synth/src/mseg.rs")).unwrap();
        let mseg_rust = manifold_pack_synth::pack::mseg_factory();
        let mseg_pkg = lower_rust_dsp_to_blood(
            &mseg_src,
            &LowerConfig {
                struct_name: Some("Mseg"),
                ctor_args: vec![crate::lowerer::CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 8]".into(),
                    clamp_range: None,
                }],
                meter_method: Some("meter_band"),
                resource_receivers: vec![LowerResourceSpec {
                    slot: 0,
                    kind: manifold_node::resource::MSEG_POINTS,
                    method: "set_custom_points".into(),
                }],
                ..LowerConfig::for_factory("lowered_wm_mseg", &mseg_rust)
            },
        )
        .expect("lower Mseg");
        assert!(
            mseg_pkg
                .lib_blood
                .contains("manifold_node_set_handle_transport")
        );
        assert!(
            mseg_pkg
                .lib_blood
                .contains("dsp_set_custom_points(mut dsp, meta_ptr, mlen, data_ptr, dlen)")
        );
        assert!(mseg_pkg.lib_blood.contains("f32_to_u64_sat("));

        let al_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-daw/src/automation_lane.rs"))
                .unwrap();
        let al_rust = manifold_pack_daw::pack::automation_lane_factory();
        let al_pkg = lower_rust_dsp_to_blood(
            &al_src,
            &LowerConfig {
                struct_name: Some("AutomationLane"),
                tail: crate::lowerer::LowerTailSpec::Infinite,
                ..LowerConfig::for_factory("lowered_wm_al", &al_rust)
            },
        )
        .expect("lower AutomationLane");
        assert!(
            al_pkg
                .lib_blood
                .contains("manifold_node_set_handle_transport")
        );
        assert!(al_pkg.lib_blood.contains("manifold_node_apply_command"));
        assert!(
            al_pkg
                .lib_blood
                .contains("dsp_apply_command(mut dsp, opcode, args_ptr, alen)")
        );
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn round14_and_wave_n_regressions() {
        use manifold_node::{CustomNodeSpec, CustomPortSpec};

        let stereo_spec = CustomNodeSpec {
            type_id: "test/r14-stereo".into(),
            display_name: "R14 Stereo".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        };

        // 1. Round 14 P1 #1: `oversample_wrap` + `apply_host_transport` must invoke
        //    `dsp_apply_host_transport` in BOTH `manifold_node_process` and `zero_alloc_budget_check`,
        //    and `oversample_wrap` + direct `TransportState` param must fail closed.
        let os_tr_src = r#"
use manifold_node::TransportState;
pub struct OsTr { bpm: f32 }
impl OsTr {
    pub fn new(_sr: f32) -> Self { Self { bpm: 120.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn apply_host_transport(&mut self, tr: TransportState) {
        if tr.valid { self.bpm = tr.tempo_bpm as f32; }
    }
    pub fn process_sample(&mut self, x: [f32; 2]) -> [f32; 2] {
        [x[0] * (self.bpm / 120.0), x[1] * (self.bpm / 120.0)]
    }
}
"#;
        let os_tr_pkg = crate::lowerer::lower_rust_dsp_to_blood_oversampled(
            os_tr_src,
            &LowerConfig {
                struct_name: Some("OsTr"),
                ..LowerConfig::for_spec("r14_os_tr", &stereo_spec)
            },
            2,
        )
        .expect("oversampled node with apply_host_transport must lower");
        assert!(
            os_tr_pkg
                .lib_blood
                .matches("dsp_apply_host_transport(mut dsp,")
                .count()
                >= 2,
            "expected dsp_apply_host_transport in both process and zero_alloc_budget_check"
        );

        let os_bad_src = r#"
use manifold_node::TransportState;
pub struct OsBad { bpm: f32 }
impl OsBad {
    pub fn new(_sr: f32) -> Self { Self { bpm: 120.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn process_sample(&mut self, x: [f32; 2]) -> [f32; 2] { x }
    pub fn process_planar(&mut self, _tr: TransportState, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        output[0].copy_from_slice(input[0]);
        output[1].copy_from_slice(input[1]);
    }
}
"#;
        let os_bad_err = crate::lowerer::lower_rust_dsp_to_blood_oversampled(
            os_bad_src,
            &LowerConfig {
                struct_name: Some("OsBad"),
                ..LowerConfig::for_spec("r14_os_bad", &stereo_spec)
            },
            2,
        )
        .expect_err("oversampled wrapper with direct TransportState param must fail closed");
        assert!(
            os_bad_err.to_string().contains("apply_host_transport"),
            "unexpected error: {os_bad_err}"
        );

        // 2. Round 14 P1 #2: `static_tuple3_slices` rejects catch-all `Pat::Ident` and arms after `_`,
        //    and accepts fieldless enums via `type_aliases`.
        let bad_t3_ident = r#"
pub struct BadT3 { x: f32 }
impl BadT3 {
    pub fn new(_sr: f32) -> Self { Self { x: 0.0 } }
    pub fn set_parameter(&mut self, id: u32, _v: f32) -> bool {
        let other = 99u32;
        let pts: &[(f32, f32, u8)] = match id {
            0 => &[(0.0, 1.0, 0)],
            other => &[(other as f32, 0.0, 1)],
        };
        let _ = pts.len();
        let _ = other;
        true
    }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        output[0].copy_from_slice(input[0]);
        output[1].copy_from_slice(input[1]);
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                bad_t3_ident,
                &LowerConfig::for_spec("r14_bad_t3_ident", &stereo_spec)
            )
            .is_err(),
            "catch-all Pat::Ident in static_tuple3_slices must fail closed"
        );

        let bad_t3_after_wild = r#"
pub struct BadT3W { x: f32 }
impl BadT3W {
    pub fn new(_sr: f32) -> Self { Self { x: 0.0 } }
    pub fn set_parameter(&mut self, id: u32, _v: f32) -> bool {
        let pts: &[(f32, f32, u8)] = match id {
            _ => &[(0.0, 1.0, 0)],
            1 => &[(1.0, 0.0, 1)],
        };
        let _ = pts.len();
        true
    }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        output[0].copy_from_slice(input[0]);
        output[1].copy_from_slice(input[1]);
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                bad_t3_after_wild,
                &LowerConfig::for_spec("r14_bad_t3_wild", &stereo_spec)
            )
            .is_err(),
            "arm after unconditional wildcard in static_tuple3_slices must fail closed"
        );

        // 3. Round 14 P1 #3 & P1 #5: saturating float casts for u16/i32/i64 and wildcard `_: TransportState`.
        let casts_and_wild_src = r#"
use manifold_node::TransportState;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode { A = 0, B = 1 }
pub struct CastsWild { a: i32, b: i64, c: u16, m: Mode }
impl CastsWild {
    pub fn new(_sr: f32) -> Self { Self { a: 0, b: 0, c: 0, m: Mode::A } }
    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let pts: &[(f32, f32, Mode)] = match id {
            0 => &[(0.0, 1.0, Mode::A)],
            _ => &[(1.0, 0.0, Mode::B)],
        };
        for &(x, _y, md) in pts.iter() {
            self.m = md;
            self.a = (x as f64 * 100.0) as i32;
            self.b = (value as f64) as i64;
            self.c = value as u16;
        }
        true
    }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.a as f32) }
    pub fn process_planar(&mut self, _: TransportState, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        output[0].copy_from_slice(input[0]);
        output[1].copy_from_slice(input[1]);
    }
}
"#;
        let cw_pkg = lower_rust_dsp_to_blood(
            casts_and_wild_src,
            &LowerConfig::for_spec("r14_casts_wild", &stereo_spec),
        )
        .expect(
            "enum tuple3 slice + saturating u16/i32/i64 casts + wildcard TransportState must lower",
        );
        assert!(cw_pkg.lib_blood.contains("f64_to_i32_sat("));
        assert!(cw_pkg.lib_blood.contains("f64_to_i64_sat("));
        assert!(cw_pkg.lib_blood.contains("f32_to_u16_sat("));
        assert!(cw_pkg.lib_blood.contains("_transport: TransportState"));

        // 4. Wave N: all 6 `manifold-pack-compose` nodes lower cleanly with per-handle MIDI output
        //    (`manifold_node_handle_midi_out_ptr` + `manifold_node_drain_midi`) and `@budget` drain coverage.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let scales_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-compose/src/scales.rs"))
                .unwrap();
        let compose_cases: Vec<(&str, &str, Box<dyn CustomNodeFactory>, bool)> = vec![
            (
                "crates/manifold-pack-compose/src/euclidean_seq.rs",
                "EuclideanSeq",
                Box::new(manifold_pack_compose::pack::euclidean_seq_factory()),
                true,
            ),
            (
                "crates/manifold-pack-compose/src/turing_machine.rs",
                "TuringMachine",
                Box::new(manifold_pack_compose::pack::turing_machine_factory()),
                true,
            ),
            (
                "crates/manifold-pack-compose/src/step_sequencer.rs",
                "StepSequencer",
                Box::new(manifold_pack_compose::pack::step_sequencer_factory()),
                true,
            ),
            (
                "crates/manifold-pack-compose/src/markov_melody.rs",
                "MarkovMelody",
                Box::new(manifold_pack_compose::pack::markov_melody_factory()),
                true,
            ),
            (
                "crates/manifold-pack-compose/src/microtonal_mapper.rs",
                "MicrotonalMapper",
                Box::new(manifold_pack_compose::pack::microtonal_mapper_factory()),
                false,
            ),
            (
                "crates/manifold-pack-compose/src/chord_engine.rs",
                "ChordEngine",
                Box::new(manifold_pack_compose::pack::chord_engine_factory()),
                true,
            ),
        ];
        for (rel, sname, fac, uses_scales) in compose_cases {
            let src = std::fs::read_to_string(root.join(rel)).unwrap();
            let mut cfg = LowerConfig::for_factory("wn_compose", fac.as_ref());
            cfg.struct_name = Some(sname);
            if uses_scales {
                cfg.extra_sources = vec![&scales_src];
            }
            let pkg = lower_rust_dsp_to_blood(&src, &cfg)
                .unwrap_or_else(|e| panic!("Wave N compose `{sname}` failed to lower: {e}"));
            assert!(
                pkg.lib_blood
                    .contains("@export(\"manifold_node_drain_midi\")"),
                "{sname} missing manifold_node_drain_midi"
            );
            assert!(
                pkg.lib_blood
                    .contains("@export(\"manifold_node_handle_midi_out_ptr\")"),
                "{sname} missing manifold_node_handle_midi_out_ptr"
            );
            assert!(
                pkg.lib_blood.contains("dsp_drain_midi_output(mut dsp,"),
                "{sname} missing @budget drain_midi_output check"
            );
        }
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn round15_and_midi_clip_regressions() {
        use manifold_node::{CustomNodeSpec, CustomPortSpec};

        let stereo_spec = CustomNodeSpec {
            type_id: "test/r15-stereo".into(),
            display_name: "R15 Stereo".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        };
        let midi_spec = CustomNodeSpec {
            type_id: "test/r15-midi".into(),
            display_name: "R15 MIDI".into(),
            version: "0.1.0".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::midi("midi")],
            parameters: vec![],
        };

        // 1. Round 15 P0 #1: `if let Some(slot) = arr.iter_mut().find(...)` MUST place `then_body`
        //    OUTSIDE the search `while` loop so `continue`/`break` target any enclosing loop.
        let find_ctrl_src = r#"
#[derive(Clone, Copy, Default)]
struct Slot { active: bool, val: f32 }
pub struct FindCtrl { slots: [Slot; 4] }
impl FindCtrl {
    pub fn new(_sr: f32) -> Self { Self { slots: [Slot::default(); 4] } }
    pub fn set_parameter(&mut self, _id: u32, v: f32) -> bool {
        for _ in 0..4usize {
            if let Some(slot) = self.slots.iter_mut().find(|s| !s.active) {
                slot.active = true;
                slot.val = v;
                continue;
            }
        }
        true
    }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.slots[0].val) }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        output[0].copy_from_slice(input[0]);
        output[1].copy_from_slice(input[1]);
    }
}
"#;
        let fc_pkg = lower_rust_dsp_to_blood(
            find_ctrl_src,
            &LowerConfig::for_spec("r15_find_ctrl", &stereo_spec),
        )
        .expect("if let Some(slot) = iter_mut().find(...) with continue must lower");
        let find_while = fc_pkg
            .lib_blood
            .find("if !(s.active) { break }")
            .expect("expected 2-phase search break");
        let after_if = fc_pkg
            .lib_blood
            .find("if __fmi_")
            .expect("expected post-search `if __fmi_ < 4u64`");
        assert!(
            find_while < after_if,
            "then_body must appear after the search loop exits"
        );

        // 2. Round 15 P0 #2: `for (dst, &v) in self.w.iter_mut().zip(args)` must alias bare `dst`
        //    via `mut_ref_aliases` so an outer `let dst` is never silently captured.
        let zip_alias_src = r#"
pub struct ZipAlias { w: [f32; 4] }
impl ZipAlias {
    pub fn new(_sr: f32) -> Self { Self { w: [0.0; 4] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn apply_command(&mut self, _op: u32, args: &[f32]) -> bool {
        let dst = 999.0f32;
        for (dst, &v) in self.w.iter_mut().zip(args) {
            *dst = dst.max(v);
        }
        let _ = dst;
        true
    }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        output[0].copy_from_slice(input[0]);
        output[1].copy_from_slice(input[1]);
    }
}
"#;
        let za_pkg = lower_rust_dsp_to_blood(
            zip_alias_src,
            &LowerConfig::for_spec("r15_zip_alias", &stereo_spec),
        )
        .expect("zip slice param with bare auto-deref `dst.max(v)` must lower");
        assert!(
            za_pkg.lib_blood.contains("max_f32(__self.w[__azc_"),
            "bare `dst.max(v)` must read `__self.w[__azc_...]`, not outer `dst`:\n{}",
            za_pkg.lib_blood
        );

        // 3. Round 15 P1 #3: `opt.take()` must reject side-effecting base expressions.
        let bad_take_src = r#"
#[derive(Clone, Copy, Default)]
struct Item { opt: Option<u8> }
pub struct BadTake { items: [Item; 4], cursor: usize }
impl BadTake {
    pub fn new(_sr: f32) -> Self { Self { items: [Item::default(); 4], cursor: 0 } }
    fn next_idx(&mut self) -> usize { let i = self.cursor; self.cursor = (self.cursor + 1) % 4; i }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool {
        let _ = self.items[self.next_idx()].opt.take();
        true
    }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        output[0].copy_from_slice(input[0]);
        output[1].copy_from_slice(input[1]);
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                bad_take_src,
                &LowerConfig::for_spec("r15_bad_take", &stereo_spec)
            )
            .is_err(),
            "side-effecting `.take()` receiver must fail closed"
        );

        // 4. Round 15 P1 #4: `drain_midi_output` rejects non-`(usize, EventKind)` slices and casts `usize` ports.
        let bad_drain_sig = r#"
pub struct BadDrain { q: [u32; 4] }
impl BadDrain {
    pub fn new(_sr: f32) -> Self { Self { q: [0; 4] } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn drain_midi_output(&mut self, _out: &mut [u32]) -> usize { 0 }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                bad_drain_sig,
                &LowerConfig::for_spec("r15_bad_drain", &midi_spec)
            )
            .is_err(),
            "drain_midi_output with wrong slice element type must fail closed"
        );

        let usize_port_drain = r#"
use manifold_node::EventKind;
pub struct UsizePort { queue: [EventKind; 8], q_len: usize }
impl UsizePort {
    pub fn new(_sr: f32) -> Self { Self { queue: [EventKind::AllNotesOff; 8], q_len: 0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        let port: usize = 0;
        let n = self.q_len.min(out.len());
        for (dst, &ev) in out.iter_mut().zip(&self.queue[..n]) {
            *dst = (port, ev);
        }
        self.q_len = 0;
        n
    }
}
"#;
        let up_pkg = lower_rust_dsp_to_blood(
            usize_port_drain,
            &LowerConfig::for_spec("r15_usize_port", &midi_spec),
        )
        .expect("drain_midi_output with usize port variable must lower");
        assert!(
            up_pkg.lib_blood.contains("(port).to_u32()"),
            "usize port expression must cast with `.to_u32()`"
        );

        // 5. Wave O1: real `midi_clip.rs` lowers cleanly with 4-tuple static slice + empty arm.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mc_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-daw/src/midi_clip.rs"))
                .unwrap();
        let mc_rust = manifold_pack_daw::pack::midi_clip_factory();
        let mc_pkg = lower_rust_dsp_to_blood(
            &mc_src,
            &LowerConfig {
                struct_name: Some("MidiClip"),
                tail: crate::lowerer::LowerTailSpec::Infinite,
                ..LowerConfig::for_factory("lowered_r15_mc", &mc_rust)
            },
        )
        .expect("lower MidiClip");
        assert!(
            mc_pkg
                .lib_blood
                .contains("@export(\"manifold_node_handle_midi_out_ptr\")")
        );
        assert!(mc_pkg.lib_blood.contains("fire_note_at"));
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn wave_o2_spatial_panner_regressions() {
        let stereo_spec = CustomNodeSpec {
            type_id: "test/wave-o2".into(),
            display_name: "Wave O2".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("audio")],
            parameters: vec![],
        };

        // 1. Identical scalar literal const + canonical `flush_denormal` deduplicate cleanly;
        //    differing const values, differing thresholds, or altered bodies MUST fail closed.
        let primary_src = r#"
const SPEED: f32 = 343.0;
fn flush_denormal(x: f32) -> f32 {
    if x.abs() < 1e-24 { 0.0 } else { x }
}
pub struct MainDsp { sub: SubHelper }
impl MainDsp {
    pub fn new(_sr: f32) -> Self { Self { sub: SubHelper::new() } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input;
        let [ol, or] = output;
        let n = il.len().min(ir.len()).min(ol.len()).min(or.len());
        for i in 0..n {
            ol[i] = flush_denormal(il[i]) + self.sub.scale() * 0.0;
            or[i] = flush_denormal(ir[i]);
        }
    }
}
"#;
        let matching_extra = r#"
const SPEED: f32 = 343.0;
fn flush_denormal(v: f32) -> f32 {
    if v.abs() < 1e-24 { 0.0 } else { v }
}
pub struct SubHelper { gain: f32 }
impl SubHelper {
    pub fn new() -> Self { Self { gain: SPEED } }
    pub fn scale(&self) -> f32 { flush_denormal(self.gain) }
}
"#;
        lower_rust_dsp_to_blood(
            primary_src,
            &LowerConfig {
                extra_sources: vec![matching_extra],
                ..LowerConfig::for_spec("o2_dedup_ok", &stereo_spec)
            },
        )
        .expect("identical scalar literal const and canonical flush_denormal must deduplicate");

        let diff_const_extra = matching_extra.replace("343.0", "340.0");
        assert!(
            lower_rust_dsp_to_blood(
                primary_src,
                &LowerConfig {
                    extra_sources: vec![&diff_const_extra],
                    ..LowerConfig::for_spec("o2_diff_const", &stereo_spec)
                },
            )
            .is_err(),
            "differing duplicate const across extra_sources must fail closed"
        );

        let diff_thresh_extra = matching_extra.replace("1e-24", "1e-18");
        assert!(
            lower_rust_dsp_to_blood(
                primary_src,
                &LowerConfig {
                    extra_sources: vec![&diff_thresh_extra],
                    ..LowerConfig::for_spec("o2_diff_thresh", &stereo_spec)
                },
            )
            .is_err(),
            "flush_denormal with differing threshold across extra_sources must fail closed"
        );

        let diff_body_extra =
            matching_extra.replace("if v.abs() < 1e-24 { 0.0 } else { v }", "v * 2.0");
        assert!(
            lower_rust_dsp_to_blood(
                primary_src,
                &LowerConfig {
                    extra_sources: vec![&diff_body_extra],
                    ..LowerConfig::for_spec("o2_diff_body", &stereo_spec)
                },
            )
            .is_err(),
            "flush_denormal with non-canonical body across extra_sources must fail closed"
        );

        // 2. Real `manifold/spatial-panner` lowers cleanly with companion `foa_encoder.rs` +
        //    `foa_binaural.rs` (helper planar arrays, helper fixed-Vec<VirtualSpeaker>,
        //    paired `&[f32]` helper fn `FoaEncoder::read_cubic`, and null-guarded F32Buf copy).
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let sp_src = std::fs::read_to_string(
            root.join("crates/manifold-pack-spatial/src/spatial_panner.rs"),
        )
        .unwrap();
        let enc_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-spatial/src/foa_encoder.rs"))
                .unwrap();
        let bin_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-spatial/src/foa_binaural.rs"))
                .unwrap();
        let sp_rust = manifold_pack_spatial::pack::spatial_panner_factory();
        let sp_pkg = lower_rust_dsp_to_blood(
            &sp_src,
            &LowerConfig {
                struct_name: Some("SpatialPanner"),
                extra_sources: vec![&enc_src, &bin_src],
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "__max_frames__".into(),
                    blood_type: "u64".into(),
                    clamp_range: None,
                }],
                ..LowerConfig::for_factory("lowered_o2_sp", &sp_rust)
            },
        )
        .expect("lower SpatialPanner");
        assert!(
            sp_pkg
                .lib_blood
                .contains("fn h_FoaEncoder_read_cubic(buf: std.ffi.Ptr<f32>, __len_buf: u64")
        );
        assert!(sp_pkg.lib_blood.contains("fn h_FoaEncoder_process_planar("));
        assert!(
            sp_pkg
                .lib_blood
                .contains("fn h_FoaBinaural_process_planar(")
        );
        assert!(sp_pkg.lib_blood.contains("speakers: [VirtualSpeaker; 8]"));
        assert!(
            sp_pkg
                .lib_blood
                .contains(".ptr.is_null() || in_l.is_null()")
        );
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn round17_and_wave_p1_regressions() {
        let stereo_spec = CustomNodeSpec {
            type_id: "test/r17-p1".into(),
            display_name: "R17 P1".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("audio")],
            parameters: vec![],
        };

        // 1. Round 17 P1 #1: multi-`impl` helper fixed-Vec<Helper> scans ALL inherent impl blocks:
        //    dynamic `.push()` in a second impl block MUST fail closed.
        let split_impl_bad = r#"
#[derive(Clone, Copy)]
struct Item { x: f32 }
impl Item { fn new() -> Self { Self { x: 0.0 } } }
struct Bank { items: Vec<Item> }
impl Bank {
    fn new() -> Self {
        let mut items: Vec<Item> = Vec::new();
        for _ in 0..4 { items.push(Item::new()); }
        Self { items }
    }
}
impl Bank {
    fn grow(&mut self) { self.items.push(Item::new()); }
}
pub struct Host { b: Bank }
impl Host {
    pub fn new(_sr: f32) -> Self { Self { b: Bank::new() } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { self.b.grow(); true }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        output[0].copy_from_slice(input[0]);
        output[1].copy_from_slice(input[1]);
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                split_impl_bad,
                &LowerConfig::for_spec("r17_split_bad", &stereo_spec)
            )
            .is_err(),
            "dynamic Vec::push in a secondary impl block must reject fixed-Vec<Helper> lowering"
        );

        // 2. Round 17 P1 #2: positional `method_planar_arrays` does NOT steal preceding `[f32; 2]` args.
        let planar_arg_pos = r#"
struct Mixer { gain: f32 }
impl Mixer {
    fn new() -> Self { Self { gain: 1.0 } }
    fn process_mix(&mut self, gains: [f32; 2], input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input;
        let [ol, or] = output;
        let n = il.len().min(ir.len()).min(ol.len()).min(or.len());
        for i in 0..n {
            ol[i] = il[i] * gains[0] * self.gain;
            or[i] = ir[i] * gains[1] * self.gain;
        }
    }
}
pub struct MixHost { m: Mixer }
impl MixHost {
    pub fn new(_sr: f32) -> Self { Self { m: Mixer::new() } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input;
        let [ol, or] = output;
        let frames = il.len().min(ir.len()).min(ol.len()).min(or.len());
        self.m.process_mix([0.5, 0.25], [&il[..frames], &ir[..frames]], [&mut ol[..frames], &mut or[..frames]]);
    }
}
"#;
        let pos_pkg = lower_rust_dsp_to_blood(
            planar_arg_pos,
            &LowerConfig::for_spec("r17_planar_pos", &stereo_spec),
        )
        .expect("preceding [f32; 2] arg before helper planar array must lower cleanly");
        assert!(pos_pkg.lib_blood.contains("[0.5f32, 0.25f32]"));

        // 3. Round 17 P1 #3: single-slice `has_slice_io` helper call null-guards its length expr.
        let single_slice_helper = r#"
struct CopyHelper { k: f32 }
impl CopyHelper {
    fn new() -> Self { Self { k: 1.0 } }
    fn run(&mut self, inp: &[f32], out: &mut [f32]) {
        for (o, &i) in out.iter_mut().zip(inp) { *o = i * self.k; }
    }
}
pub struct SingleSliceHost { h: CopyHelper }
impl SingleSliceHost {
    pub fn new(_sr: f32) -> Self { Self { h: CopyHelper::new() } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [il, ir] = input;
        let [ol, or] = output;
        self.h.run(il, ol);
        self.h.run(ir, or);
    }
}
"#;
        let ss_pkg = lower_rust_dsp_to_blood(
            single_slice_helper,
            &LowerConfig::for_spec("r17_single_slice", &stereo_spec),
        )
        .expect("single-slice helper call must lower");
        assert!(
            ss_pkg
                .lib_blood
                .contains("(if in_l.is_null() { 0u64 } else { frames })")
        );
        assert!(
            ss_pkg
                .lib_blood
                .contains("(if out_l.is_null() { 0u64 } else { frames })")
        );

        // 4. Wave P1: real `pitch_sync_mangler.rs` and `pitch_detector.rs` lower cleanly.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let psm_src = std::fs::read_to_string(
            root.join("crates/manifold-pack-spectral/src/pitch_sync_mangler.rs"),
        )
        .unwrap();
        let psm_rust = manifold_pack_spectral::pack::pitch_sync_mangler_factory();
        let psm_pkg = lower_rust_dsp_to_blood(
            &psm_src,
            &LowerConfig {
                struct_name: Some("PitchSyncMangler"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 9]".into(),
                    clamp_range: None,
                }],
                ..LowerConfig::for_factory("lowered_p1_psm", &psm_rust)
            },
        )
        .expect("lower PitchSyncMangler");
        assert!(psm_pkg.lib_blood.contains("rem_euclid_i64("));
        assert!(
            psm_pkg
                .lib_blood
                .contains("fn fn_read_ring_hermite_buf_buf(")
        );
        assert!(
            psm_pkg
                .lib_blood
                .contains("let free_slot: (bool, u64) = (false, 0u64)")
        );

        let pd_src = std::fs::read_to_string(
            root.join("crates/manifold-pack-spectral/src/pitch_detector.rs"),
        )
        .unwrap();
        let pd_rust = manifold_pack_spectral::pack::pitch_detector_factory();
        let pd_pkg = lower_rust_dsp_to_blood(
            &pd_src,
            &LowerConfig {
                struct_name: Some("PitchDetector"),
                meter_method: Some("meter_band"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 4]".into(),
                    clamp_range: None,
                }],
                ..LowerConfig::for_factory("lowered_p1_pd", &pd_rust)
            },
        )
        .expect("lower PitchDetector");
        assert!(
            pd_pkg
                .lib_blood
                .contains("fn fn_squared_difference_1152_1152(")
        );
        assert!(pd_pkg.lib_blood.contains("std.f64.pow(2.0,"));
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn wave_p2_fft_and_spectral_smear_regressions() {
        let stereo_spec = CustomNodeSpec {
            type_id: "test/wave-p2".into(),
            display_name: "Wave P2".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("audio")],
            parameters: vec![],
        };

        // 1. Non-leading `return` inside `std::array::from_fn` MUST fail closed (never leak `return` into enclosing fn).
        let bad_from_fn_ret = r#"
pub struct BadFromFn { tbl: [f32; 64] }
impl BadFromFn {
    pub fn new(_sr: f32) -> Self {
        let tbl = std::array::from_fn(|i| {
            let x = i as f32;
            if i == 3 { return 1.0; }
            x
        });
        Self { tbl }
    }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        output[0].copy_from_slice(input[0]);
        output[1].copy_from_slice(input[1]);
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                bad_from_fn_ret,
                &LowerConfig::for_spec("p2_bad_from_fn", &stereo_spec)
            )
            .is_err(),
            "non-leading `return` inside std::array::from_fn must fail closed"
        );

        // 2. `break`/`continue` inside `F32Buf::iter_mut().enumerate()` MUST fail closed (protects writeback).
        let bad_buf_enum_ctrl = r#"
pub struct BadBufEnum { buf: Vec<f32> }
impl BadBufEnum {
    pub fn new(_sr: f32) -> Self {
        let mut buf = vec![0.0f32; 16];
        for (i, slot) in buf.iter_mut().enumerate() {
            *slot = i as f32;
            if i == 4 { break; }
        }
        Self { buf }
    }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        output[0].copy_from_slice(input[0]);
        output[1].copy_from_slice(input[1]);
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                bad_buf_enum_ctrl,
                &LowerConfig::for_spec("p2_bad_buf_enum", &stereo_spec)
            )
            .is_err(),
            "break/continue inside F32Buf iter_mut().enumerate() must fail closed"
        );

        // 3. Real `fft_spectrum.rs` and `spectral_smear.rs` lower cleanly.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let fft_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-spectral/src/fft_spectrum.rs"))
                .unwrap();
        let fft_rust = manifold_pack_spectral::pack::fft_spectrum_factory();
        let fft_pkg = lower_rust_dsp_to_blood(
            &fft_src,
            &LowerConfig {
                struct_name: Some("FftSpectrum"),
                meter_method: Some("meter"),
                always_active: true,
                ctor_args: vec![
                    CtorArgBinding {
                        config_key: Some("smoothing".into()),
                        default_blood: "0.45f32".into(),
                        blood_type: "f32".into(),
                        clamp_range: None,
                    },
                    CtorArgBinding {
                        config_key: Some("floorDb".into()),
                        default_blood: "-72.0f32".into(),
                        blood_type: "f32".into(),
                        clamp_range: None,
                    },
                ],
                ..LowerConfig::for_factory("lowered_p2_fft", &fft_rust)
            },
        )
        .expect("lower FftSpectrum");
        assert!(fft_pkg.lib_blood.contains("trailing_zeros_u64("));
        assert!(fft_pkg.lib_blood.contains("reverse_bits_u64("));
        assert!(fft_pkg.lib_blood.contains("while __fi_"));

        let sm_src = std::fs::read_to_string(
            root.join("crates/manifold-pack-spectral/src/spectral_smear.rs"),
        )
        .unwrap();
        let sm_rust = manifold_pack_spectral::pack::spectral_smear_factory();
        let sm_pkg = lower_rust_dsp_to_blood(
            &sm_src,
            &LowerConfig {
                struct_name: Some("SpectralSmear"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 6]".into(),
                    clamp_range: None,
                }],
                ..LowerConfig::for_factory("lowered_p2_sm", &sm_rust)
            },
        )
        .expect("lower SpectralSmear");
        assert!(
            sm_pkg
                .lib_blood
                .contains("fn fn_fft_f_mbuf_mbuf_p256_ubuf(")
        );
        assert!(
            sm_pkg
                .lib_blood
                .contains("fn fn_fft_t_mbuf_mbuf_p256_ubuf(")
        );
        assert!(sm_pkg.lib_blood.contains("hypot_f32("));
        assert!(sm_pkg.lib_blood.contains("twiddle: [(f32, f32); 256]"));
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn round19_and_wave_p3_partials_regressions() {
        use crate::lowerer::{
            CtorArgBinding, LowerCommandSpec, LowerConfig, LowerPartialResourceSpec,
            LowerPartialsInputHook, LowerPostCtor, LowerTailSpec, lower_rust_dsp_to_blood,
        };
        use manifold_node::custom_node::{CustomNodeSpec, CustomPortSpec, NodeCapabilities};

        let stereo_spec = CustomNodeSpec {
            type_id: "test/r19_stereo".into(),
            display_name: "R19 Stereo".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        };

        // 1. Round 19 P1 #1–#4:
        //    - hypot_f64 guards ±inf so hypot(inf, inf) / hypot(inf, NaN) return +inf
        //    - Pattern 0-buf-enum freezes __bec_ before binding loop index `i`
        //    - Pure `&[usize]` / `&[(f32, f32)]` slice free fns route to slice_free_fns
        //    - const bool generic param named `input` does not trip caller's planar guard
        //    - Untyped `let mut best = None; best = Some(1.0_f64);` infers `OptF64` (`(bool, f64)`)
        let r19_src = r#"
fn lookup_idx(idxs: &[usize], k: usize) -> usize { idxs[k] }
fn lookup_tw<const input: bool>(tw: &[(f32, f32)], k: usize) -> f32 {
    if input { tw[k].0 } else { tw[k].1 }
}
pub struct R19Probe {
    buf: Vec<f32>,
    idxs: Vec<usize>,
    tw: Vec<(f32, f32)>,
}
impl R19Probe {
    pub fn new(_sr: f32) -> Self {
        let mut tw = Vec::with_capacity(4);
        for k in 0..4 {
            tw.push((k as f32, -(k as f32)));
        }
        Self {
            buf: vec![0.0; 4],
            idxs: vec![0usize; 4],
            tw,
        }
    }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        for (mut i, w) in self.buf.iter_mut().enumerate() {
            i += 1;
            *w = i as f32;
        }
        let mut best = None;
        best = Some(1.5_f64);
        let b = best.unwrap_or(0.0_f64) as f32;
        let idx = lookup_idx(&self.idxs, 0);
        let t = lookup_tw::<true>(&self.tw, idx);
        let h = t.hypot(b);
        let n = output[0].len();
        for f in 0..n {
            output[0][f] = input[0][f] + h;
            output[1][f] = input[1][f];
        }
    }
}
"#;
        let r19_pkg =
            lower_rust_dsp_to_blood(r19_src, &LowerConfig::for_spec("r19_probe", &stereo_spec))
                .expect("R19 P1 regressions must lower cleanly");
        assert!(
            r19_pkg
                .lib_blood
                .contains("if a == (1.0 / 0.0) || b == (1.0 / 0.0) { return 1.0 / 0.0 }")
        );
        assert!(r19_pkg.lib_blood.contains("let __bec_"));
        assert!(r19_pkg.lib_blood.contains("fn fn_lookup_idx_ubuf("));
        assert!(r19_pkg.lib_blood.contains("fn fn_lookup_tw_t_p4("));
        assert!(
            r19_pkg
                .lib_blood
                .contains("let best: (bool, f64) = (false, 0.0)")
        );

        // 2. Non-tail `return` inside `get_mut().map().unwrap_or()` MUST fail closed,
        //    and shadowing receiver inside `get_mut().map()` MUST fail closed.
        let bad_non_tail_ret = r#"
pub struct BadRet { p: [f32; 4] }
impl BadRet {
    pub fn new(_sr: f32) -> Self { Self { p: [0.0; 4] } }
    pub fn set_parameter(&mut self, id: u32, v: f32) -> bool {
        let ok = self.p.get_mut(id as usize).map(|s| {
            *s = match id { 0 => v, _ => return false };
            true
        }).unwrap_or(false);
        ok
    }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        output[0].copy_from_slice(input[0]);
        output[1].copy_from_slice(input[1]);
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                bad_non_tail_ret,
                &LowerConfig::for_spec("bad_non_tail_ret", &stereo_spec)
            )
            .is_err(),
            "non-tail return inside get_mut().map().unwrap_or() must fail closed"
        );

        let bad_shadow_loop = r#"
pub struct BadShadow { dummy: f32 }
impl BadShadow {
    pub fn new(_sr: f32) -> Self { Self { dummy: 0.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let mut arr = [0.0f32; 4];
        for p in &mut arr[..4] {
            let arr = [9.0f32; 4];
            *p = arr[0];
        }
        output[0].copy_from_slice(input[0]);
        output[1].copy_from_slice(input[1]);
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                bad_shadow_loop,
                &LowerConfig::for_spec("bad_shadow_loop", &stereo_spec)
            )
            .is_err(),
            "shadowing aliased array inside mutable prefix loop must fail closed"
        );

        // 3. Capability validation: `partial_target_slots > 0` without `partial_resource`
        //    and `transfers_state: true` without `partial_target_slots > 0` MUST fail closed.
        let minimal_src = r#"
pub struct Minimal { g: f32 }
impl Minimal {
    pub fn new(_sr: f32) -> Self { Self { g: 1.0 } }
    pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { false }
    pub fn target_parameter(&self, _id: u32) -> Option<f32> { None }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        output[0].copy_from_slice(input[0]);
        output[1].copy_from_slice(input[1]);
    }
}
"#;
        assert!(
            lower_rust_dsp_to_blood(
                minimal_src,
                &LowerConfig {
                    capabilities: NodeCapabilities {
                        partial_target_slots: 1,
                        ..NodeCapabilities::NONE
                    },
                    ..LowerConfig::for_spec("bad_cap_ps", &stereo_spec)
                }
            )
            .is_err()
        );
        assert!(
            lower_rust_dsp_to_blood(
                minimal_src,
                &LowerConfig {
                    capabilities: NodeCapabilities {
                        transfers_state: true,
                        ..NodeCapabilities::NONE
                    },
                    ..LowerConfig::for_spec("bad_cap_ts", &stereo_spec)
                }
            )
            .is_err()
        );

        // 4. All 6 Wave P3 real spectral partials nodes lower cleanly with `plane_floats(mf) >= 131`.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let sb_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-spectral/src/sine_bank.rs"))
                .unwrap();
        let sb_rust = manifold_pack_spectral::pack::sine_bank_factory();
        let sb_pkg = lower_rust_dsp_to_blood(
            &sb_src,
            &LowerConfig {
                struct_name: Some("SineBank"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DEFAULTS".into(),
                    blood_type: "[f32; 11]".into(),
                    clamp_range: None,
                }],
                tail: LowerTailSpec::Infinite,
                partials_input_hook: Some(LowerPartialsInputHook {
                    port_idx: 1,
                    method: "load_partials".into(),
                }),
                partial_resource: Some(LowerPartialResourceSpec {
                    slot: Some(0),
                    method: "load_partials".into(),
                }),
                post_ctor: LowerPostCtor::PreloadSingleSine("load_partials"),
                ..LowerConfig::for_factory("lowered_p3_sb", &sb_rust)
            },
        )
        .expect("lower SineBank");
        assert!(
            sb_pkg
                .lib_blood
                .contains("if mf < 131u64 { 131u64 } else { mf }")
        );
        assert!(sb_pkg.lib_blood.contains("seen_partials_rev: u32"));
        assert!(sb_pkg.lib_blood.contains("parse_partial_resource("));

        let pn_src = std::fs::read_to_string(
            root.join("crates/manifold-pack-spectral/src/partial_nodes.rs"),
        )
        .unwrap();
        let st_src = std::fs::read_to_string(
            root.join("crates/manifold-pack-spectral/src/spectral_targets.rs"),
        )
        .unwrap();
        let tp_src = std::fs::read_to_string(
            root.join("crates/manifold-pack-spectral/src/temporal_partials.rs"),
        )
        .unwrap();

        let pset_rust = manifold_pack_spectral::pack::partial_set_factory();
        let pset_pkg = lower_rust_dsp_to_blood(
            &pn_src,
            &LowerConfig {
                struct_name: Some("PartialSource"),
                partial_resource: Some(LowerPartialResourceSpec {
                    slot: Some(0),
                    method: "load".into(),
                }),
                ..LowerConfig::for_factory("lowered_p3_pset", &pset_rust)
            },
        )
        .expect("lower PartialSource");
        assert!(pset_pkg.lib_blood.contains("bump_partials_rev("));
        assert!(pset_pkg.lib_blood.contains("pack_partial_set("));

        let pshape_rust = manifold_pack_spectral::pack::partial_shape_factory();
        let _ = lower_rust_dsp_to_blood(
            &pn_src,
            &LowerConfig {
                struct_name: Some("PartialShape"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "SHAPE_DEFAULTS".into(),
                    blood_type: "[f32; 3]".into(),
                    clamp_range: None,
                }],
                extra_sources: vec![&st_src],
                ..LowerConfig::for_factory("lowered_p3_pshape", &pshape_rust)
            },
        )
        .expect("lower PartialShape");

        let pdrive_rust = manifold_pack_spectral::pack::partial_drive_factory();
        let _ = lower_rust_dsp_to_blood(
            &pn_src,
            &LowerConfig {
                struct_name: Some("PartialDrive"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "DRIVE_DEFAULTS".into(),
                    blood_type: "[f32; 2]".into(),
                    clamp_range: None,
                }],
                extra_sources: vec![&st_src],
                ..LowerConfig::for_factory("lowered_p3_pdrive", &pdrive_rust)
            },
        )
        .expect("lower PartialDrive");

        let pmorph_rust = manifold_pack_spectral::pack::partial_morph_factory();
        let _ = lower_rust_dsp_to_blood(
            &pn_src,
            &LowerConfig {
                struct_name: Some("PartialMorph"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "MORPH_DEFAULTS".into(),
                    blood_type: "[f32; 3]".into(),
                    clamp_range: None,
                }],
                extra_sources: vec![&st_src],
                ..LowerConfig::for_factory("lowered_p3_pmorph", &pmorph_rust)
            },
        )
        .expect("lower PartialMorph");

        let tres_rust = manifold_pack_spectral::pack::temporal_resynth_factory();
        let tres_pkg = lower_rust_dsp_to_blood(
            &pn_src,
            &LowerConfig {
                struct_name: Some("TemporalResynth"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "TEMPORAL_DEFAULTS".into(),
                    blood_type: "[f32; 3]".into(),
                    clamp_range: None,
                }],
                tail: LowerTailSpec::Infinite,
                partial_resource: Some(LowerPartialResourceSpec {
                    slot: None,
                    method: "load_frame".into(),
                }),
                commands: vec![LowerCommandSpec {
                    opcode: 1,
                    method: "clear".into(),
                }],
                extra_sources: vec![&tp_src],
                ..LowerConfig::for_factory("lowered_p3_tres", &tres_rust)
            },
        )
        .expect("lower TemporalResynth");
        assert!(
            tres_pkg
                .lib_blood
                .contains("temporal_frame_buf_new(128u64)")
        );
        assert!(
            tres_pkg
                .lib_blood
                .contains("temporal_frame_buf_get_bounded(")
        );
        assert!(tres_pkg.lib_blood.contains("dsp_clear(mut dsp)"));
        assert!(!tres_pkg.lib_blood.contains("analyze_temporal_stereo"));
    }

    #[cfg(feature = "lowerer")]
    #[test]
    fn round20_and_wave_q_regressions() {
        use manifold_node::custom_node::{
            CustomNodeFactory, CustomNodeSpec, CustomParamSpec, CustomPortSpec, NodeCapabilities,
        };

        let stereo_spec = CustomNodeSpec {
            type_id: "test/r20".into(),
            display_name: "R20".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("audio")],
            parameters: vec![CustomParamSpec {
                id: 0,
                name: "x".into(),
                label: "X".into(),
                min: 0.0,
                max: 1.0,
                default: 0.0,
                unit: String::new(),
                discrete: false,
            }],
        };

        // Round 20 P0 #1a: `!arr.get_mut(i).map(|s| { if *s > 0.0 { return true; } false }).unwrap_or(false)` must fail closed.
        let bad_not_tail = r#"
            pub struct BadNotTail { arr: [f32; 4] }
            impl BadNotTail {
                pub fn new(_sr: f32) -> Self { Self { arr: [0.0; 4] } }
                pub fn set_parameter(&mut self, id: u32, v: f32) -> bool {
                    !self.arr.get_mut(id as usize).map(|s| {
                        if *s > 0.0 { return true; }
                        *s = v;
                        false
                    }).unwrap_or(false)
                }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    output[0].copy_from_slice(input[0]);
                    output[1].copy_from_slice(input[1]);
                }
            }
        "#;
        let err = lower_rust_dsp_to_blood(
            bad_not_tail,
            &LowerConfig::for_spec("bad_not_tail", &stereo_spec),
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("function tail"),
            "expected tail-return rejection for `!get_mut().map()`, got: {err}"
        );

        // Round 20 P0 #1b: `1.0 + { arr.get_mut(...).map(|s| { return 2.0; }).unwrap_or(0.0) }` must fail closed.
        let bad_bin_block_tail = r#"
            pub struct BadBinBlock { arr: [f32; 4] }
            impl BadBinBlock {
                pub fn new(_sr: f32) -> Self { Self { arr: [0.0; 4] } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
                pub fn reset(&mut self) {}
                fn calc(&mut self, idx: usize) -> f32 {
                    1.0 + {
                        self.arr.get_mut(idx).map(|s| {
                            if *s > 0.0 { return 2.0; }
                            *s
                        }).unwrap_or(0.0)
                    }
                }
                pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    let _ = self.calc(0);
                    output[0].copy_from_slice(input[0]);
                    output[1].copy_from_slice(input[1]);
                }
            }
        "#;
        let err = lower_rust_dsp_to_blood(
            bad_bin_block_tail,
            &LowerConfig::for_spec("bad_bin_block", &stereo_spec),
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("function tail"),
            "expected tail-return rejection for `1.0 + {{ get_mut().map() }}`, got: {err}"
        );

        // Round 20 P0 #2a: inclusive `(0u8..=255u8).all(...)` must guard `== __ra_end` before increment
        // and use `1u8`; untyped `partials[..n].iter().map(|p| p.amplitude).sum()` must infer `f32`.
        let range_and_sum_ok = r#"
            use manifold_node::{Partial, PartialSet};
            pub struct RangeSumOk { set: PartialSet }
            impl RangeSumOk {
                pub fn new(_sr: f32) -> Self { Self { set: PartialSet::default() } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool {
                    let ok = (0u8..=255u8).all(|k| k <= 255u8);
                    let total = self.set.partials[..4].iter().map(|p| p.amplitude).sum();
                    ok && total >= 0.0
                }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    output[0].copy_from_slice(input[0]);
                    output[1].copy_from_slice(input[1]);
                }
            }
        "#;
        let pkg = lower_rust_dsp_to_blood(
            range_and_sum_ok,
            &LowerConfig::for_spec("range_sum_ok", &stereo_spec),
        )
        .expect("lower inclusive u8 range + untyped Partial sum");
        assert!(pkg.lib_blood.contains("== __ra_end_"));
        assert!(pkg.lib_blood.contains("+= 1u8"));
        assert!(pkg.lib_blood.contains(": f32 = 0.0f32"));

        // Round 20 P0 #2b: `return` inside range `.all()` and `arr.iter().map().sum()` must fail closed.
        let bad_range_ret = r#"
            pub struct BadRangeRet { x: f32 }
            impl BadRangeRet {
                pub fn new(_sr: f32) -> Self { Self { x: 0.0 } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool {
                    (0usize..4usize).all(|i| { if i == 1 { return true; } i < 4 })
                }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.x) }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    output[0].copy_from_slice(input[0]);
                    output[1].copy_from_slice(input[1]);
                }
            }
        "#;
        assert!(
            lower_rust_dsp_to_blood(
                bad_range_ret,
                &LowerConfig::for_spec("bad_range_ret", &stereo_spec),
            )
            .is_err()
        );

        let bad_map_sum_ret = r#"
            pub struct BadMapSumRet { a: [f32; 4] }
            impl BadMapSumRet {
                pub fn new(_sr: f32) -> Self { Self { a: [0.0; 4] } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> {
                    let s: f32 = self.a[..4].iter().map(|v| { return v; }).sum();
                    Some(s)
                }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    output[0].copy_from_slice(input[0]);
                    output[1].copy_from_slice(input[1]);
                }
            }
        "#;
        assert!(
            lower_rust_dsp_to_blood(
                bad_map_sum_ret,
                &LowerConfig::for_spec("bad_map_sum_ret", &stereo_spec),
            )
            .is_err()
        );

        // Round 20 P1 #3: subsliced `&[TemporalFrame]` forwarding preserves `__len_<param>`.
        let tf_fwd_src = r#"
            use manifold_node::TemporalFrame;
            fn inner_tf(frames: &[TemporalFrame]) -> f32 {
                if frames.is_empty() { 0.0 } else { frames[0].rms }
            }
            fn outer_tf(frames: &[TemporalFrame]) -> f32 {
                inner_tf(frames) + inner_tf(&frames[..2])
            }
            pub struct TfFwd {
                frames: Box<[TemporalFrame; 8]>,
                count: usize,
            }
            impl TfFwd {
                pub fn new(_sr: f32) -> Self {
                    Self {
                        frames: Box::new(std::array::from_fn(|_| TemporalFrame::default())),
                        count: 1,
                    }
                }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool { true }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> {
                    Some(outer_tf(&self.frames[..self.count]))
                }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    self.frames[0] = TemporalFrame::default();
                    output[0].copy_from_slice(input[0]);
                    output[1].copy_from_slice(input[1]);
                }
            }
        "#;
        let tf_pkg =
            lower_rust_dsp_to_blood(tf_fwd_src, &LowerConfig::for_spec("tf_fwd", &stereo_spec))
                .expect("lower TemporalFrame slice forwarding + whole-element assignment");
        assert!(
            tf_pkg.lib_blood.contains("__len_frames)"),
            "expected outer_tf -> inner_tf forwarding to propagate __len_frames"
        );
        assert!(
            tf_pkg.lib_blood.contains("min_u64(2u64, __len_frames)"),
            "expected outer_tf -> inner_tf(&frames[..2]) to clamp against __len_frames"
        );
        assert!(
            tf_pkg
                .lib_blood
                .contains("temporal_frame_buf_set(mut __self.frames, 0u64,")
        );

        // Round 20 P1 #5: nested/compound `TemporalFrameBuf` assignments fail closed, and
        // primary struct `..base` emits deterministic field order & rejects unknown fields.
        let bad_tf_nested = r#"
            use manifold_node::TemporalFrame;
            pub struct BadTfNested { frames: Box<[TemporalFrame; 4]> }
            impl BadTfNested {
                pub fn new(_sr: f32) -> Self { Self { frames: Box::new(std::array::from_fn(|_| TemporalFrame::default())) } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool {
                    self.frames[0].partials.count = 0;
                    true
                }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    output[0].copy_from_slice(input[0]);
                    output[1].copy_from_slice(input[1]);
                }
            }
        "#;
        assert!(
            lower_rust_dsp_to_blood(
                bad_tf_nested,
                &LowerConfig::for_spec("bad_tf_nested", &stereo_spec),
            )
            .is_err()
        );

        let bad_tf_compound = r#"
            use manifold_node::TemporalFrame;
            pub struct BadTfCompound { frames: Box<[TemporalFrame; 4]> }
            impl BadTfCompound {
                pub fn new(_sr: f32) -> Self { Self { frames: Box::new(std::array::from_fn(|_| TemporalFrame::default())) } }
                pub fn set_parameter(&mut self, _id: u32, _v: f32) -> bool {
                    self.frames[0].rms += 1.0;
                    true
                }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(0.0) }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    output[0].copy_from_slice(input[0]);
                    output[1].copy_from_slice(input[1]);
                }
            }
        "#;
        assert!(
            lower_rust_dsp_to_blood(
                bad_tf_compound,
                &LowerConfig::for_spec("bad_tf_compound", &stereo_spec),
            )
            .is_err()
        );

        // Round 20 P1 #4: reachability retains items referenced only by `impl Default for Helper` and `type` alias.
        let extra_reach = r#"
            const HELPER_DEF_VAL: f32 = 0.25;
            #[derive(Clone, Copy)]
            pub struct SubHelper { pub v: f32 }
            impl Default for SubHelper {
                fn default() -> Self { Self { v: HELPER_DEF_VAL } }
            }
            type SubAlias = SubHelper;
        "#;
        let main_reach = r#"
            pub struct ReachHost { h: SubAlias }
            impl ReachHost {
                pub fn new(_sr: f32) -> Self { Self { h: SubHelper::default() } }
                pub fn set_parameter(&mut self, _id: u32, v: f32) -> bool { self.h.v = v; true }
                pub fn target_parameter(&self, _id: u32) -> Option<f32> { Some(self.h.v) }
                pub fn reset(&mut self) {}
                pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
                    output[0].copy_from_slice(input[0]);
                    output[1].copy_from_slice(input[1]);
                }
            }
        "#;
        let reach_pkg = lower_rust_dsp_to_blood(
            main_reach,
            &LowerConfig {
                extra_sources: vec![extra_reach],
                ..LowerConfig::for_spec("reach_host", &stereo_spec)
            },
        )
        .expect("reachability must retain Default-referenced const and type-aliased helper");
        assert!(reach_pkg.lib_blood.contains("const HELPER_DEF_VAL"));
        assert!(reach_pkg.lib_blood.contains("pub struct SubHelper"));

        // Wave Q: real `ModMatrix` + `ClipPlayer` + fail-closed capability/config guards + 4 clean declines.
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();

        let mm_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-synth/src/mod_matrix.rs"))
                .unwrap();
        let mm_rust = manifold_pack_synth::pack::mod_matrix_factory();
        let mm_pkg = lower_rust_dsp_to_blood(
            &mm_src,
            &LowerConfig {
                struct_name: Some("ModMatrix"),
                ctor_args: vec![CtorArgBinding {
                    config_key: None,
                    default_blood: "__max_frames_min_4096__".into(),
                    blood_type: "u64".into(),
                    clamp_range: None,
                }],
                meter_method: Some("meter_band"),
                buffered_control_outputs: Some(LowerBufferedOutputsSpec {
                    buf_field: "out_bufs".into(),
                    stride_field: "buf_cap".into(),
                }),
                ..LowerConfig::for_factory("lowered_q_mod_matrix", &mm_rust)
            },
        )
        .expect("lower ModMatrix");
        assert!(mm_pkg.lib_blood.contains("max_u64(mf, 4096u64)"));
        assert!(mm_pkg.lib_blood.contains("f32_buf_get(__bco_buf,"));
        assert!(mm_pkg.lib_blood.contains("manifold_node_transfer_state"));
        assert!(mm_pkg.lib_blood.contains("manifold_node_apply_command"));

        let cp_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-daw/src/clip_player.rs"))
                .unwrap();
        let cp_rust = manifold_pack_daw::pack::clip_player_factory();
        // `accepts_pcm_asset: true` WITHOUT `stereo_pcm_resource` must fail closed.
        assert!(
            lower_rust_dsp_to_blood(
                &cp_src,
                &LowerConfig {
                    struct_name: Some("ClipPlayer"),
                    meter_method: Some("meter"),
                    tail: LowerTailSpec::Infinite,
                    ..LowerConfig::for_factory("lowered_q_cp_no_res", &cp_rust)
                },
            )
            .is_err()
        );
        let cp_pkg = lower_rust_dsp_to_blood(
            &cp_src,
            &LowerConfig {
                struct_name: Some("ClipPlayer"),
                meter_method: Some("meter"),
                tail: LowerTailSpec::Infinite,
                stereo_pcm_resource: Some(LowerStereoPcmResourceSpec {
                    slots: vec![0, 1],
                    method: "load_stereo_interleaved".into(),
                }),
                ..LowerConfig::for_factory("lowered_q_clip_player", &cp_rust)
            },
        )
        .expect("lower ClipPlayer");
        assert!(
            cp_pkg
                .lib_blood
                .contains("f32_buf_deinterleave_stereo(data, __len_data / 2u64,")
        );
        assert!(
            cp_pkg
                .lib_blood
                .contains("        dsp_ptr.write(dsp)\n        res")
        );
        assert!(mm_pkg.lib_blood.contains("if args.is_null() { 0u64 }"));
        assert!(cp_pkg.lib_blood.contains("fn dsp_load_stereo_interleaved("));
        // `dsp_process_planar` MUST NOT request `RtMem`!
        let proc_line = cp_pkg
            .lib_blood
            .lines()
            .find(|l| l.starts_with("fn dsp_process_planar("))
            .expect("dsp_process_planar signature");
        assert!(
            !proc_line.contains("RtMem"),
            "RT violation: dsp_process_planar must never need RtMem: {proc_line}"
        );

        // `buffered_control_outputs` with non-Control outputs must fail closed.
        assert!(
            lower_rust_dsp_to_blood(
                &mm_src,
                &LowerConfig {
                    struct_name: Some("ModMatrix"),
                    buffered_control_outputs: Some(LowerBufferedOutputsSpec {
                        buf_field: "out_bufs".into(),
                        stride_field: "buf_cap".into(),
                    }),
                    capabilities: NodeCapabilities::NONE,
                    ..LowerConfig::for_spec("bad_bco_audio", &stereo_spec)
                },
            )
            .is_err()
        );

        // All 4 architectural clean declines across all 6 official packs fail closed with `Err`.
        for (rel, st_name, fac) in [
            (
                "crates/manifold-pack-fx/src/convolver.rs",
                "Convolver",
                Box::new(manifold_pack_fx::pack::convolver_factory()) as Box<dyn CustomNodeFactory>,
            ),
            (
                "crates/manifold-pack-synth/src/wavetable_osc.rs",
                "WavetableOsc",
                Box::new(manifold_pack_synth::pack::wavetable_osc_factory()),
            ),
            (
                "crates/manifold-pack-spectral/src/granulator.rs",
                "Granulator",
                Box::new(manifold_pack_spectral::pack::granulator_factory()),
            ),
            (
                "crates/manifold-pack-spectral/src/phase_vocoder.rs",
                "PhaseVocoder",
                Box::new(manifold_pack_spectral::pack::phase_vocoder_factory()),
            ),
        ] {
            let src = std::fs::read_to_string(root.join(rel)).unwrap();
            assert!(
                lower_rust_dsp_to_blood(
                    &src,
                    &LowerConfig {
                        struct_name: Some(st_name),
                        ..LowerConfig::for_factory("clean_decline_probe", &*fac)
                    },
                )
                .is_err(),
                "{st_name} should cleanly decline"
            );
        }
    }
}
