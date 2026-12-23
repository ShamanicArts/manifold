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
pub mod promotion;

use manifold_node::custom_node::NodeRegistry;

pub use abi::{
    BloodLoadError, BloodNodeHandle, BloodNodeManifestEntry, BloodNodeVtable, parse_manifest_specs,
};
pub use adapter::{BloodNodeAdapter, BloodNodeFactory};
pub use dynamic::{BloodDynamicPack, BloodLibraryHandle};
#[cfg(feature = "lowerer")]
pub use lowerer::{
    CtorArgBinding, LowerConfig, LowerError, LowerTailSpec, LoweredBloodPackage,
    lower_rust_dsp_to_blood,
};
pub use oracle::{
    AbbaTiming, OracleReport, OracleThresholds, ScenarioResult, evaluate_equivalence,
};
pub use promotion::{
    BackendDecision, CandidateBinding, DeploymentTarget, PromotionEntry, PromotionManifest,
    decide_promotion, register_promoted_factory, spec_capabilities_fingerprint,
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
            let [in0_l, in0_r] = ctx.input_audio(0).expect("in0");
            let [in1_l, in1_r] = ctx.input_audio(1).expect("in1");
            let (a_l, a_r, b_l, b_r) = if self.swap_inputs {
                (in1_l, in1_r, in0_l, in0_r)
            } else {
                (in0_l, in0_r, in1_l, in1_r)
            };
            {
                let [out0_l, out0_r] = ctx.output_audio(0).expect("out0");
                for i in 0..frames {
                    out0_l[i] = a_l[i] * 0.7 + b_l[i] * 0.3;
                    out0_r[i] = a_r[i] * 0.7 + b_r[i] * 0.3;
                }
            }
            {
                let [out1_l, out1_r] = ctx.output_audio(1).expect("out1");
                for i in 0..frames {
                    if self.corrupt_second_output {
                        out1_l[i] = 0.0;
                        out1_r[i] = 0.0;
                    } else {
                        out1_l[i] = b_l[i] - a_l[i] * 0.25;
                        out1_r[i] = b_r[i] - a_r[i] * 0.25;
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

        // Non-transferable decision binding (P1 #5): a passing `test/gain` decision MUST NOT
        // register an unrelated node type or a different candidate factory type!
        if host_target.blood_supported() {
            let ok_decision = decide_promotion(host_target, &host_report);
            let mut reg = NodeRegistry::new();
            let wrong_type = DualPortFactory::new(false, false);
            assert!(
                register_promoted_factory(
                    &mut reg,
                    RefGainFactory::clean(),
                    wrong_type,
                    &ok_decision
                )
                .is_err(),
                "decision for test/gain must fail closed when paired with a different candidate"
            );
            // A foreign-target decision must also be rejected even if the type_ids match.
            let foreign_decision = decide_promotion(other_target, &host_report);
            assert!(
                register_promoted_factory(
                    &mut reg,
                    RefGainFactory::clean(),
                    RefGainFactory::clean(),
                    &foreign_decision,
                )
                .is_err(),
                "foreign-target decision must fail closed on host registry"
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

        let mut reg = NodeRegistry::new();
        let winner =
            register_promoted_factory(&mut reg, RefGainFactory::clean(), drifted, &decision)
                .expect("register fallback");
        assert_eq!(winner, "rust");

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

        // Node declaring MIDI ports must fail closed instead of blindly passing.
        struct MidiOnlyFactory(CustomNodeSpec);
        impl CustomNodeFactory for MidiOnlyFactory {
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
        let midi_spec = CustomNodeSpec {
            type_id: "test/midi-gen".into(),
            display_name: "MIDI Gen".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::midi("midi_in")],
            outputs: vec![CustomPortSpec::midi("midi_out")],
            parameters: vec![],
        };
        let mf = MidiOnlyFactory(midi_spec);
        let midi_report = evaluate_equivalence(&mf, &mf, 48_000.0, thresholds);
        assert!(!midi_report.passed);
        assert!(
            midi_report
                .scenarios
                .iter()
                .any(|s| s.name == "port_signal_coverage" && !s.passed)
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
            reset: mock_reset,
            meter: None,
            latency: None,
            tail: None,
            set_transport: None,
            state_schema: None,
            state_size: None,
            export_state: None,
            import_state: None,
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
            BloodNodeFactory::from_static(stereo_spec, NodeCapabilities::default(), base_vtable)
        };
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
    }

    #[cfg(not(unix))]
    #[test]
    fn non_unix_dynamic_open_fails_closed_with_unsupported_platform() {
        let err = unsafe { BloodDynamicPack::open("nonexistent.dll") }
            .err()
            .expect("non-unix must return UnsupportedPlatform");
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
                package_name: "lowered_mid_side",
                struct_name: Some("MidSide"),
                spec: ms_factory.spec(),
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
                meter_method: None,
                tail: LowerTailSpec::Zero,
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
                package_name: "lowered_noise_gate",
                struct_name: Some("NoiseGate"),
                spec: ng_factory.spec(),
                ctor_args: vec![],
                meter_method: Some("gain_reduction_db"),
                tail: LowerTailSpec::Zero,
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
                package_name: "lowered_allpass",
                struct_name: Some("Allpass"),
                spec: ap_factory.spec(),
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
                meter_method: None,
                tail: LowerTailSpec::Seconds(4.0),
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
                package_name: "lowered_comb",
                struct_name: Some("Comb"),
                spec: comb_factory.spec(),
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
                meter_method: None,
                tail: LowerTailSpec::Seconds(4.0),
            },
        )
        .expect("lower comb.rs with 4 Ring delay lines");
        assert!(comb_pkg.lib_blood.contains("ring_read("));

        let conv_src =
            std::fs::read_to_string(root.join("crates/manifold-pack-fx/src/convolver.rs"))
                .expect("read convolver.rs");
        let conv_factory = manifold_pack_fx::pack::convolver_factory();
        let err = lower_rust_dsp_to_blood(
            &conv_src,
            &LowerConfig {
                package_name: "lowered_convolver",
                struct_name: Some("Convolver"),
                spec: conv_factory.spec(),
                ctor_args: vec![],
                meter_method: None,
                tail: LowerTailSpec::Zero,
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
            package_name: "lowered_synth",
            struct_name: Some("Synth"),
            spec: &dummy_spec,
            ctor_args: vec![],
            meter_method: None,
            tail: LowerTailSpec::Zero,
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
            pkg.lib_blood.contains("while k <= __end_k"),
            "inclusive `0..=2` loop must emit `<=`"
        );
        assert!(
            pkg.lib_blood.contains("let __end_m: u64 = s.n")
                && pkg.lib_blood.contains("while m < __end_m"),
            "half-open loop must capture `end` once before the loop"
        );
        assert!(
            pkg.lib_blood.contains("while __zi < 2u64"),
            "unequal `.zip()` must iterate min(4, 2) = 2 times"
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
            !pkg.lib_blood.contains("s.params[11u64]"),
            "`let use_sidechain` must lower its real AST, not hardcoded `params[11]`"
        );
        assert!(pkg.lib_blood.contains("(s.gain > 0.25f32)"));

        // 1b. `.zip()` assigning to something other than `*cur` MUST be rejected!
        let bad_zip_src = r#"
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
        assert!(matches!(
            lower_rust_dsp_to_blood(bad_zip_src, &cfg),
            Err(LowerError::UnsupportedConstruct(_))
        ));

        // 2. Partial `.fill()` MUST be rejected with LowerError instead of filling all `frames`!
        let partial_fill_src = r#"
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
    }
}
