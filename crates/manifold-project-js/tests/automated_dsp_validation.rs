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
const GLASS_VIOLA_BYTES: &[u8] = include_bytes!("fixtures/glass-viola.manifold.json");
const GLASS_VIOLA_UNSAFE_BYTES: &[u8] =
    include_bytes!("fixtures/glass-viola-unsafe-refusal.manifold.json");
const SPECTRAL_RESYNTH_BYTES: &[u8] = include_bytes!("fixtures/spectral-resynth.manifold.json");
const SPECTRAL_MISSING_SOURCE_BYTES: &[u8] =
    include_bytes!("fixtures/spectral-resynth-missing-source-refusal.manifold.json");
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

#[test]
fn new_devices_pass_automated_validation_preset_sweep_and_malformed_state_controls() {
    let registry = full_registry();
    let cfg = DspValidationConfig::default();

    // 1. Full automated DSP validation + preset sweep on Glass Viola (`#63`).
    let viola = validate_device_package(GLASS_VIOLA_BYTES, &registry, &cfg)
        .expect("glass-viola must pass automated DSP validation");
    assert_eq!(viola.device_kind, "instrument");
    assert_eq!(viola.input_channels, 0);
    assert_eq!(viola.output_channels, 2);
    assert_eq!(viola.control_count, 12);
    assert_eq!(viola.latency_samples, 0);
    assert!(viola.silence_peak <= cfg.max_silence_peak);
    assert!(viola.excitation_peak >= cfg.min_excitation_peak);
    assert!(viola.excitation_peak <= cfg.max_excitation_peak);
    assert!(viola.extreme_min_peak > 0.0 && viola.extreme_min_peak <= cfg.max_extreme_peak);
    assert!(viola.extreme_max_peak > 0.0 && viola.extreme_max_peak <= cfg.max_extreme_peak);
    assert_eq!(viola.native_pcm_sha256, viola.repeat_pcm_sha256);
    assert_eq!(viola.native_pcm_sha256, viola.offline_pcm_sha256);
    assert_eq!(viola.preset_peaks.len(), 2);
    assert_eq!(viola.preset_peaks[0].0, "Concert Glass Viola");
    assert_eq!(viola.preset_peaks[1].0, "Sul Ponticello Cello");
    assert!(viola.preset_peaks[0].1 >= cfg.min_excitation_peak);
    assert!(viola.preset_peaks[1].1 >= cfg.min_excitation_peak);
    assert!(
        (viola.preset_peaks[0].1 - viola.preset_peaks[1].1).abs() > 1e-3,
        "Glass Viola presets must produce distinct audible responses: {:?}",
        viola.preset_peaks
    );
    assert!(viola.resource_total_bytes <= cfg.resource_limits.max_total_bytes);

    // 2. Full automated DSP validation + preset sweep on Spectral Chime Resynth (`#64`).
    let spectral = validate_device_package(SPECTRAL_RESYNTH_BYTES, &registry, &cfg)
        .expect("spectral-resynth must pass automated DSP validation");
    assert_eq!(spectral.device_kind, "instrument");
    assert_eq!(spectral.input_channels, 0);
    assert_eq!(spectral.output_channels, 2);
    assert_eq!(spectral.control_count, 10);
    assert_eq!(spectral.latency_samples, 0);
    assert!(spectral.silence_peak <= cfg.max_silence_peak);
    assert!(spectral.excitation_peak >= cfg.min_excitation_peak);
    assert!(spectral.excitation_peak <= cfg.max_excitation_peak);
    assert!(spectral.extreme_min_peak > 0.0 && spectral.extreme_min_peak <= cfg.max_extreme_peak);
    assert!(spectral.extreme_max_peak > 0.0 && spectral.extreme_max_peak <= cfg.max_extreme_peak);
    assert_eq!(spectral.native_pcm_sha256, spectral.repeat_pcm_sha256);
    assert_eq!(spectral.native_pcm_sha256, spectral.offline_pcm_sha256);
    assert_eq!(spectral.preset_peaks.len(), 2);
    assert_eq!(spectral.preset_peaks[0].0, "Harmonic Chime");
    assert_eq!(spectral.preset_peaks[1].0, "Warm Sub Pad");
    assert!(spectral.preset_peaks[0].1 >= cfg.min_excitation_peak);
    assert!(spectral.preset_peaks[1].1 >= cfg.min_excitation_peak);
    assert!(
        (spectral.preset_peaks[0].1 - spectral.preset_peaks[1].1).abs() > 1e-3,
        "Spectral Resynth presets must produce distinct audible responses: {:?}",
        spectral.preset_peaks
    );
    assert_eq!(spectral.resource_charge.decoded_resources_bytes, 131_072);
    assert!(spectral.resource_total_bytes <= cfg.resource_limits.max_total_bytes);

    // 3. Malformed-state controls on BOTH new devices fail closed with structured diagnostics.
    let check_refusal =
        |label: &str, bytes: &[u8], test_cfg: &DspValidationConfig, expected_stage: &str| {
            let err = validate_device_package(bytes, &registry, test_cfg)
                .expect_err(&format!("{label} must fail closed"));
            assert_eq!(
                err.stage, expected_stage,
                "{label}: expected stage={expected_stage}, got stage={} ({})",
                err.stage, err.reason
            );
            assert!(!err.engine_version.is_empty());
            assert_eq!(err.fixture_sha256.len(), 64);
            assert_eq!(err.to_json()["passed"], false);
        };

    // (a) Versioned out-of-range Glass Viola fixture (`bowForce = 999.0`).
    check_refusal(
        "glass-viola-unsafe",
        GLASS_VIOLA_UNSAFE_BYTES,
        &cfg,
        "parse",
    );

    // (b) Versioned missing-source Spectral Resynth fixture.
    check_refusal(
        "spectral-missing-source",
        SPECTRAL_MISSING_SOURCE_BYTES,
        &cfg,
        "parse",
    );

    // (c) Glass Viola with non-numeric preset state value fails closed in preset sweep.
    let mut viola_bad_preset_type: serde_json::Value =
        serde_json::from_slice(GLASS_VIOLA_BYTES).unwrap();
    viola_bad_preset_type["state"]["presets"][0]["values"]["/bowForce"] =
        serde_json::Value::String("not-a-number".into());
    check_refusal(
        "viola-bad-preset-type",
        &serde_json::to_vec(&viola_bad_preset_type).unwrap(),
        &cfg,
        "parse",
    );

    // (d) Glass Viola with out-of-range preset value (`bowForce = 999.0`) fails closed.
    let mut viola_oob_preset: serde_json::Value =
        serde_json::from_slice(GLASS_VIOLA_BYTES).unwrap();
    viola_oob_preset["state"]["presets"][0]["values"]["/bowForce"] = serde_json::json!(999.0);
    check_refusal(
        "viola-oob-preset",
        &serde_json::to_vec(&viola_oob_preset).unwrap(),
        &cfg,
        "presets",
    );

    // (e) Spectral Resynth with corrupted `state.signal.nodes` fails closed at parse.
    let mut spectral_bad_signal: serde_json::Value =
        serde_json::from_slice(SPECTRAL_RESYNTH_BYTES).unwrap();
    spectral_bad_signal["state"]["signal"]["nodes"] = serde_json::json!("corrupt-nodes");
    check_refusal(
        "spectral-corrupt-signal",
        &serde_json::to_vec(&spectral_bad_signal).unwrap(),
        &cfg,
        "parse",
    );

    // (f) Spectral Resynth with tampered `control.sha256` fails closed at parse.
    let mut spectral_bad_sha: serde_json::Value =
        serde_json::from_slice(SPECTRAL_RESYNTH_BYTES).unwrap();
    spectral_bad_sha["control"]["sha256"] = serde_json::Value::String("0".repeat(64));
    check_refusal(
        "spectral-tampered-bundle-sha",
        &serde_json::to_vec(&spectral_bad_sha).unwrap(),
        &cfg,
        "parse",
    );

    // (g) Spectral Resynth under tight decoded-resource ceiling (64 KiB < 131,072 B) fails at resource_budget.
    let tight_pcm_cfg = DspValidationConfig {
        resource_limits: ResourceLimits::with_total_bytes(64 * 1024 * 1024)
            .max_decoded_resources_bytes(64 * 1024),
        ..DspValidationConfig::default()
    };
    check_refusal(
        "spectral-decoded-budget",
        SPECTRAL_RESYNTH_BYTES,
        &tight_pcm_cfg,
        "resource_budget",
    );

    println!(
        "[#69-NEW-DEVICES] PASS | glass-viola: controls={} presets={:?} min={:.4} max={:.4} sha={} | spectral-resynth: controls={} presets={:?} min={:.4} max={:.4} decoded={}B sha={} | malformed_controls_refused=7/7",
        viola.control_count,
        viola.preset_peaks,
        viola.extreme_min_peak,
        viola.extreme_max_peak,
        viola.native_pcm_sha256,
        spectral.control_count,
        spectral.preset_peaks,
        spectral.extreme_min_peak,
        spectral.extreme_max_peak,
        spectral.resource_charge.decoded_resources_bytes,
        spectral.native_pcm_sha256,
    );
}
