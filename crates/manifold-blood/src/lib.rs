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
    CtorArgBinding, LowerConfig, LowerError, LoweredBloodPackage, lower_rust_dsp_to_blood,
};
pub use oracle::{
    AbbaTiming, OracleReport, OracleThresholds, ScenarioResult, evaluate_equivalence,
};
pub use promotion::{
    BackendDecision, DeploymentTarget, PromotionEntry, PromotionManifest, decide_promotion,
    register_promoted_factory,
};

/// Register every node exported by a dynamically loaded [`BloodDynamicPack`] into `registry`.
pub fn register_dynamic_blood_pack(
    registry: &mut NodeRegistry,
    pack: &BloodDynamicPack,
) -> Result<Vec<BloodNodeManifestEntry>, BloodLoadError> {
    let mut registered = Vec::with_capacity(pack.entries().len());
    for entry in pack.entries() {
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
        let factory = BloodNodeFactory::from_static(entry.spec.clone(), entry.capabilities, vtable);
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
    use manifold_node::GraphError;
    use manifold_node::custom_node::{
        CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
        CustomPortSpec, CustomProcessCtx, NodeRegistry,
    };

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

        // 1. Clean twin passes and promotes on supported targets, keeps Rust on Windows.
        let clean = RefGainFactory::clean();
        let ok_report = evaluate_equivalence(&reference, &clean, 48_000.0, thresholds);
        assert!(
            ok_report.passed,
            "clean twin failed: {}",
            ok_report.summary_reason
        );
        assert!(decide_promotion(DeploymentTarget::Wasm32, &ok_report).is_blood());
        assert!(decide_promotion(DeploymentTarget::LinuxX86_64, &ok_report).is_blood());
        assert!(!decide_promotion(DeploymentTarget::WindowsX86_64, &ok_report).is_blood());

        // 2. 2% gain error fails audio parity and falls back to Rust.
        let mut drifted = RefGainFactory::clean();
        drifted.buggy_gain_scale = 1.02;
        let drift_report = evaluate_equivalence(&reference, &drifted, 48_000.0, thresholds);
        assert!(!drift_report.passed);
        assert!(!drift_report.parity_passed);
        let decision = decide_promotion(DeploymentTarget::Wasm32, &drift_report);
        assert!(!decision.is_blood());

        let mut reg = NodeRegistry::new();
        let winner =
            register_promoted_factory(&mut reg, RefGainFactory::clean(), drifted, &decision)
                .expect("register fallback");
        assert_eq!(winner, "rust");

        // 3. Accepting NaN/out-of-range params fails invalid_param_rejection.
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

        // 4. Forgetting to clear filter/meter state on reset() fails reset_determinism.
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
    fn dynamic_blood_pack_runs_inside_native_manifold_core_graph() {
        let so_path = std::env::var("MANIFOLD_BLOOD_TEST_SO")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                workspace_root()
                    .join("examples/blood-tape-saturator/dist/libblood_tape_saturator.so")
            });
        if !so_path.exists() {
            return;
        }
        run_native_graph_check(&so_path);
    }

    fn run_native_graph_check(so_path: &PathBuf) {
        let pack = unsafe { BloodDynamicPack::open(so_path) }.expect("load Blood cdylib");
        assert_eq!(pack.entries().len(), 1);
        assert_eq!(pack.entries()[0].spec.type_id, "shamanic/tape-saturator");
        assert!(
            pack.entries()[0]
                .capabilities
                .supports_atomic_parameter_commit
        );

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
            },
        )
        .expect("lower mid_side.rs");
        assert!(ms_pkg.lib_blood.contains("@overflow(wrap)"));
        assert!(
            ms_pkg
                .lib_blood
                .contains("@budget(max_heap_allocs: 0, max_buffer_copies: 0)")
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
            },
        )
        .expect("lower allpass.rs with Ring delay lines");
        assert!(ap_pkg.lib_blood.contains("ring_new("));
        assert!(ap_pkg.lib_blood.contains("ring_free("));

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
            },
        )
        .expect_err("convolver FFT node should cleanly decline lowering");
        assert!(matches!(err, LowerError::UnsupportedFieldType { .. }));
    }
}
