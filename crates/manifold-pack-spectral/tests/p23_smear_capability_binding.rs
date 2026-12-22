//! P23 / P24a: Optional `manifold/spectral-smear` capability notes & fixture binding
//! verified against exact `spectral_smear_factory()` and live branch timing.
//!
//! Implements Astra's `P17a` decision (Option C with Option A's unchanged DSP) and `P24a`:
//! zero ABI extension, zero changes to `manifold-node` or `spectral_smear.rs`.
//! Commits `fixtures/spectral_smear_capability_v1.json` and verifies:
//! 1. Exact 1:1 binding to `spectral_smear_factory().spec()` (type_id, version,
//!    all 4 input ports, 1 output port, and all 6 parameters with exact IDs/names/bounds).
//! 2. Explicit numeric `onset_abs_threshold = 1e-6` with unambiguous key names (no `gt_1e6`).
//! 3. Parses the committed JSON fixture back and asserts EVERY live DSP timing measurement
//!    directly against the parsed JSON fields (`reported_latency_samples`,
//!    `impulse_first_nonzero_sample`, `impulse_onset_above_abs_threshold_sample`,
//!    `measured_48k_45ms_impulse_onset_sample`, `measured_48k_8ms_burst_onset_above_abs_threshold_sample`).
//! 4. Byte-exact canonical match against `fixtures/spectral_smear_capability_v1.json`.

use manifold_node::{CustomNodeConfig, CustomNodeFactory};
use manifold_pack_spectral::pack::spectral_smear_factory;
use manifold_pack_spectral::spectral_smear::SpectralSmear;
use serde_json::{Value, json};

const ONSET_ABS_THRESHOLD: f64 = 1e-6;

fn clean_f32(v: f32) -> f64 {
    format!("{v}").parse::<f64>().unwrap_or(f64::from(v))
}

fn build_smear_capability_fixture() -> Value {
    let spec = spectral_smear_factory().spec().clone();
    let params: Vec<Value> = spec
        .parameters
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "name": p.name,
                "min": clean_f32(p.min),
                "max": clean_f32(p.max),
                "default": clean_f32(p.default),
                "discrete": p.discrete,
            })
        })
        .collect();
    let inputs: Vec<Value> = spec
        .inputs
        .iter()
        .map(|p| {
            json!({
                "name": p.name,
                "signal": format!("{:?}", p.signal),
            })
        })
        .collect();
    let outputs: Vec<Value> = spec
        .outputs
        .iter()
        .map(|p| {
            json!({
                "name": p.name,
                "signal": format!("{:?}", p.signal),
            })
        })
        .collect();

    json!({
        "schema": "manifold.device_capability_notes.v1",
        "device_type_id": spec.type_id,
        "device_version": spec.version,
        "display_name": spec.display_name,
        "ports": {
            "inputs": inputs,
            "outputs": outputs,
        },
        "parameters": params,
        "alignment_contract": {
            "decision": "option_c_with_unchanged_dsp",
            "reported_latency_samples": 0,
            "phase_aligned_parallel_dry_wet_supported": false,
            "recommended_host_role": "creative_wet_texture_or_send_insert",
            "neutral_bypass_latency_samples": 0,
            "onset_abs_threshold": ONSET_ABS_THRESHOLD,
            "neutral_bypass_conditions": [
                "smear == 0.0 && freeze == 0.0 (fast-path dry copy, skips STFT hops)",
                "mix == 0.0 (wet == 0.0, exact dry copy while STFT hops continue)"
            ],
            "dry_wet_mix_law": "wet = clamp(smear.powf(0.65) * mix, 0.0, 1.0); dry = 1.0 - wet",
            "branches": {
                "stft": {
                    "fft_size": 512,
                    "hop_size": 128,
                    "ola_ring_offset_samples": 512,
                    "impulse_first_nonzero_sample": 513,
                    "impulse_onset_above_abs_threshold_sample": 519,
                    "active_threshold_morph_gt": 0.005,
                    "sample_rate_independent_pipeline_samples": true,
                    "effect_spread_note": "smear_mag persistence shifts energy centroid and peak past pipeline onset (e.g. centroid 1498.4 at smear=0.02/decay=0.05 vs 4262.2 at smear=1.0/decay=0.99)"
                },
                "micro_loop": {
                    "loop_ms_min": 8.0,
                    "loop_ms_max": 250.0,
                    "capture_delay_cap_samples": 768,
                    "crossfade_samples": 96,
                    "measured_48k_8ms_burst_onset_above_abs_threshold_sample": 385,
                    "measured_48k_45ms_impulse_onset_sample": 768,
                    "branch_latency_is_parameter_dependent": true
                },
                "hybrid": {
                    "morph_law": "cos(morph * pi/2) * micro_loop + sin(morph * pi/2) * stft",
                    "f32_morph_1_micro_bleed_note": "cos(pi/2_f32) = -4.37e-8 leaves sub--147 dB micro-loop residual before STFT onset at 513"
                }
            }
        }
    })
}

#[test]
fn smear_capability_fixture_binds_exact_factory_and_live_branch_timings() {
    let factory = spectral_smear_factory();
    let spec = factory.spec();
    let sr = 48_000.0_f32;

    // 1. Canonical fixture generation & exact match check.
    let generated = build_smear_capability_fixture();
    let pretty = format!("{}\n", serde_json::to_string_pretty(&generated).unwrap());

    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/spectral_smear_capability_v1.json"
        );
        std::fs::write(path, &pretty).unwrap();
    }

    let committed = include_str!("../fixtures/spectral_smear_capability_v1.json");
    assert_eq!(
        pretty, committed,
        "spectral_smear_capability_v1.json drifted from factory spec / alignment contract"
    );

    // 2. Parse the committed JSON back and verify factory identity + live measurements
    //    directly against the parsed JSON fields (P24a).
    let doc: Value = serde_json::from_str(committed).expect("fixture must be valid JSON");
    assert_eq!(doc["device_type_id"].as_str(), Some(spec.type_id.as_str()));
    assert_eq!(doc["device_version"].as_str(), Some(spec.version.as_str()));
    assert_eq!(
        doc["ports"]["inputs"].as_array().unwrap().len(),
        spec.inputs.len()
    );
    assert_eq!(
        doc["ports"]["outputs"].as_array().unwrap().len(),
        spec.outputs.len()
    );
    assert_eq!(
        doc["parameters"].as_array().unwrap().len(),
        spec.parameters.len()
    );

    let contract = &doc["alignment_contract"];
    let json_latency = contract["reported_latency_samples"].as_u64().unwrap() as usize;
    let abs_threshold = contract["onset_abs_threshold"].as_f64().unwrap() as f32;
    assert_eq!(abs_threshold, 1e-6_f32);
    let json_stft_nz = contract["branches"]["stft"]["impulse_first_nonzero_sample"]
        .as_u64()
        .unwrap() as usize;
    let json_stft_thresh = contract["branches"]["stft"]["impulse_onset_above_abs_threshold_sample"]
        .as_u64()
        .unwrap() as usize;
    let json_micro_45ms =
        contract["branches"]["micro_loop"]["measured_48k_45ms_impulse_onset_sample"]
            .as_u64()
            .unwrap() as usize;
    let json_micro_8ms = contract["branches"]["micro_loop"]
        ["measured_48k_8ms_burst_onset_above_abs_threshold_sample"]
        .as_u64()
        .unwrap() as usize;

    // 3. Assert live factory & DSP measurements directly against parsed JSON values!
    let node = factory.prepare(&CustomNodeConfig::new(), sr, 256).unwrap();
    assert_eq!(node.latency_samples(), json_latency);

    let total = 2048usize;
    let mut imp = vec![0.0f32; total];
    imp[0] = 1.0;

    // STFT branch (morph=1.0, smear=1.0, mix=1.0)
    let mut stft = SpectralSmear::new(sr, [1.0, 1.0, 45.0, 0.85, 1.0, 0.0]);
    let (mut sl, mut sr_buf) = (vec![0.0f32; total], vec![0.0f32; total]);
    {
        let mut outs = [&mut sl[..], &mut sr_buf[..]];
        stft.process_planar(&[&imp, &imp], None, None, None, &mut outs);
    }
    let measured_stft_nz = sl.iter().position(|&s| s != 0.0).unwrap();
    let measured_stft_thresh = sl.iter().position(|&s| s.abs() > abs_threshold).unwrap();
    assert_eq!(measured_stft_nz, json_stft_nz);
    assert_eq!(measured_stft_thresh, json_stft_thresh);

    // Micro-loop 45 ms impulse onset
    let mut micro_imp = SpectralSmear::new(sr, [1.0, 0.0, 45.0, 0.85, 1.0, 0.0]);
    let (mut ml, mut mr) = (vec![0.0f32; total], vec![0.0f32; total]);
    {
        let mut outs = [&mut ml[..], &mut mr[..]];
        micro_imp.process_planar(&[&imp, &imp], None, None, None, &mut outs);
    }
    let measured_micro_45ms = ml.iter().position(|&s| s != 0.0).unwrap();
    assert_eq!(measured_micro_45ms, json_micro_45ms);

    // Micro-loop 8 ms burst onset above `abs_threshold` (1e-6)
    let mut burst = vec![0.0f32; total];
    for (i, slot) in burst.iter_mut().enumerate().take(480) {
        let env = 1.0 - (i as f32 / 480.0);
        *slot = 0.8 * env * (std::f32::consts::TAU * 220.0 * i as f32 / sr).sin();
    }
    let mut micro_8ms = SpectralSmear::new(sr, [1.0, 0.0, 8.0, 0.85, 1.0, 0.0]);
    let (mut bl, mut br) = (vec![0.0f32; total], vec![0.0f32; total]);
    {
        let mut outs = [&mut bl[..], &mut br[..]];
        micro_8ms.process_planar(&[&burst, &burst], None, None, None, &mut outs);
    }
    let measured_micro_8ms = bl.iter().position(|&s| s.abs() > abs_threshold).unwrap();
    assert_eq!(measured_micro_8ms, json_micro_8ms);
}
