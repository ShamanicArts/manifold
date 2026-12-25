//! Automated DSP validation suite (`#69`) exercising both native pilots
//! (`koto-harp` and `velvet-chamber`) plus intentional refusal cases through
//! `manifold_project_js::validation::validate_device_package`.

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_native::packs::register_official_packs;
use manifold_native::resource_budget::ResourceLimits;
use manifold_project_js::validation::{DspValidationConfig, validate_device_package};

const KOTO_HARP_BYTES: &[u8] = include_bytes!("fixtures/koto-harp.manifold.json");
const VELVET_CHAMBER_BYTES: &[u8] = include_bytes!("fixtures/velvet-chamber.manifold.json");
const RUNAWAY_REFUSAL_BYTES: &[u8] = include_bytes!("fixtures/runaway-gain-refusal.manifold.json");

fn full_registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    register_official_packs(&mut registry).expect("official packs register cleanly");
    Arc::new(registry)
}

#[test]
fn both_pilots_pass_automated_dsp_validation_with_native_offline_parity() {
    let registry = full_registry();
    let cfg = DspValidationConfig::default();

    let inst = validate_device_package(KOTO_HARP_BYTES, &registry, &cfg)
        .expect("koto-harp must pass automated DSP validation");
    assert_eq!(inst.device_kind, "instrument");
    assert_eq!(inst.input_channels, 0);
    assert_eq!(inst.output_channels, 2);
    assert_eq!(inst.control_count, 11);
    assert_eq!(inst.latency_samples, 0);
    assert!(inst.silence_peak <= cfg.max_silence_peak);
    assert!(inst.excitation_peak >= cfg.min_excitation_peak);
    assert!(inst.excitation_peak <= cfg.max_excitation_peak);
    assert!(
        inst.extreme_min_peak > 0.0,
        "min sweep must not be silently muted by outputLevel=0"
    );
    assert!(inst.extreme_min_peak <= cfg.max_extreme_peak);
    assert!(inst.extreme_max_peak <= cfg.max_extreme_peak);
    assert_eq!(inst.preset_peaks.len(), 2);
    assert_eq!(inst.native_pcm_sha256, inst.repeat_pcm_sha256);
    assert_eq!(inst.native_pcm_sha256, inst.offline_pcm_sha256);
    assert_eq!(inst.resource_charge.voices, 4);
    assert!(inst.resource_total_bytes <= cfg.resource_limits.max_total_bytes);

    let fx = validate_device_package(VELVET_CHAMBER_BYTES, &registry, &cfg)
        .expect("velvet-chamber must pass automated DSP validation");
    assert_eq!(fx.device_kind, "effect");
    assert_eq!(fx.input_channels, 2);
    assert_eq!(fx.output_channels, 2);
    assert_eq!(fx.control_count, 9);
    assert_eq!(fx.latency_samples, 29);
    assert!(fx.tail_samples.is_some());
    assert!(fx.silence_peak <= cfg.max_silence_peak);
    assert!(fx.excitation_peak >= cfg.min_excitation_peak);
    assert!(fx.excitation_peak <= cfg.max_excitation_peak);
    assert!(fx.extreme_min_peak <= cfg.max_extreme_peak);
    assert!(fx.extreme_max_peak <= cfg.max_extreme_peak);
    assert_eq!(fx.native_pcm_sha256, fx.offline_pcm_sha256);
    assert!(fx.resource_charge.pdc_aligner_bytes > 0);
    assert!(fx.resource_total_bytes <= cfg.resource_limits.max_total_bytes);

    eprintln!(
        "validation PASS:\n  koto-harp: {}\n  velvet-chamber: {}",
        inst.to_json(),
        fx.to_json()
    );
}

#[test]
fn intentional_refusal_cases_fail_with_revision_tagged_diagnostics() {
    let registry = full_registry();
    let cfg = DspValidationConfig::default();

    // 1. Runaway peak fixture (64x linear gain = 36 dB) trips excitation peak ceiling
    let runaway = validate_device_package(RUNAWAY_REFUSAL_BYTES, &registry, &cfg)
        .expect_err("runaway-gain fixture must be refused");
    assert_eq!(runaway.stage, "excitation");
    assert_eq!(
        runaway.package_id.as_deref(),
        Some("arts.shamanic.manifold.runaway-gain-refusal")
    );
    assert!(!runaway.engine_version.is_empty());
    assert_eq!(runaway.fixture_sha256.len(), 64);
    assert_eq!(runaway.to_json()["passed"], false);

    // 2. Resource ceiling refusal (strict 2-voice cap rejects 4-voice Koto Harp before DSP)
    let tight_cfg = DspValidationConfig {
        resource_limits: ResourceLimits::with_total_bytes(64 * 1024 * 1024).max_voices(2),
        ..DspValidationConfig::default()
    };
    let over_budget = validate_device_package(KOTO_HARP_BYTES, &registry, &tight_cfg)
        .expect_err("4-voice instrument must fail 2-voice resource budget");
    assert_eq!(over_budget.stage, "resource_budget");
    assert_eq!(over_budget.to_json()["passed"], false);

    // 3. Unknown custom node refusal (unregistered third-party node type fails parse)
    let mut unknown_doc: serde_json::Value = serde_json::from_slice(VELVET_CHAMBER_BYTES).unwrap();
    unknown_doc["state"]["signal"]["nodes"][1]["type"] =
        serde_json::Value::String("acme/unknown-resonator".into());
    let unknown_bytes = serde_json::to_vec(&unknown_doc).unwrap();
    let missing_node = validate_device_package(&unknown_bytes, &registry, &cfg)
        .expect_err("unregistered custom node must be refused");
    assert_eq!(missing_node.stage, "parse");
    assert_eq!(missing_node.to_json()["passed"], false);

    // 4. Malformed JSON refused cleanly with revision + fixture hash intact
    let malformed = validate_device_package(b"{not valid json", &registry, &cfg)
        .expect_err("malformed bytes must be refused");
    assert_eq!(malformed.stage, "parse");
    assert_eq!(malformed.fixture_sha256.len(), 64);

    eprintln!(
        "refusal diagnostics PASS:\n  runaway: {}\n  budget: {}",
        runaway.to_json(),
        over_budget.to_json()
    );
}
