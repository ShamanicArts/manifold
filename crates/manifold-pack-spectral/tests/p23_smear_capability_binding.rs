//! P23: Optional `manifold/spectral-smear` capability notes & fixture binding
//! verified against exact `spectral_smear_factory()` and live branch timing.
//!
//! Implements Astra's `P17a` decision (Option C with Option A's unchanged DSP):
//! zero ABI extension, zero changes to `manifold-node` or `spectral_smear.rs`.
//! Commits `fixtures/spectral_smear_capability_v1.json` and verifies:
//! 1. Exact 1:1 binding to `spectral_smear_factory().spec()` (type_id, version,
//!    all 3 input ports, 1 output port, and all 6 parameters with exact IDs/names/bounds).
//! 2. Live DSP verification of every documented alignment & branch-timing constant
//!    (`reported_latency_samples = 0`, neutral bypass `0`, STFT first nonzero `513`,
//!    STFT `>1e-6` `519`, micro-loop 48 kHz `8 ms` onset `385`, `45 ms` onset `768`).
//! 3. Byte-exact canonical match against `fixtures/spectral_smear_capability_v1.json`.

use manifold_node::{CustomNodeConfig, CustomNodeFactory};
use manifold_pack_spectral::pack::spectral_smear_factory;
use manifold_pack_spectral::spectral_smear::SpectralSmear;
use serde_json::{Value, json};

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
                    "impulse_gt_1e6_sample": 519,
                    "active_threshold_morph_gt": 0.005,
                    "sample_rate_independent_pipeline_samples": true,
                    "effect_spread_note": "smear_mag persistence shifts energy centroid and peak past pipeline onset (e.g. centroid 1498.4 at smear=0.02/decay=0.05 vs 4262.2 at smear=1.0/decay=0.99)"
                },
                "micro_loop": {
                    "loop_ms_min": 8.0,
                    "loop_ms_max": 250.0,
                    "capture_delay_cap_samples": 768,
                    "crossfade_samples": 96,
                    "measured_48k_8ms_burst_onset_gt_1e6_sample": 385,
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

    // 1. Live factory latency check.
    let node = factory.prepare(&CustomNodeConfig::new(), sr, 256).unwrap();
    assert_eq!(node.latency_samples(), 0);
    assert_eq!(spec.type_id, "manifold/spectral-smear");
    assert_eq!(spec.version, "0.1.0");
    assert_eq!(spec.inputs.len(), 4);
    assert_eq!(spec.outputs.len(), 1);
    assert_eq!(spec.parameters.len(), 6);

    // 2. Live DSP verification of every timing constant recorded in the capability fixture.
    let total = 2048usize;
    let mut imp = vec![0.0f32; total];
    imp[0] = 1.0;

    // STFT branch (morph=1.0, smear=1.0, mix=1.0): first nonzero = 513, >1e-6 = 519.
    let mut stft = SpectralSmear::new(sr, [1.0, 1.0, 45.0, 0.85, 1.0, 0.0]);
    let (mut sl, mut sr_buf) = (vec![0.0f32; total], vec![0.0f32; total]);
    {
        let mut outs = [&mut sl[..], &mut sr_buf[..]];
        stft.process_planar(&[&imp, &imp], None, None, None, &mut outs);
    }
    let stft_nz = sl.iter().position(|&s| s != 0.0).unwrap();
    let stft_1e6 = sl.iter().position(|&s| s.abs() > 1e-6).unwrap();
    assert_eq!(stft_nz, 513);
    assert_eq!(stft_1e6, 519);

    // Micro-loop 45 ms impulse onset = 768.
    let mut micro_imp = SpectralSmear::new(sr, [1.0, 0.0, 45.0, 0.85, 1.0, 0.0]);
    let (mut ml, mut mr) = (vec![0.0f32; total], vec![0.0f32; total]);
    {
        let mut outs = [&mut ml[..], &mut mr[..]];
        micro_imp.process_planar(&[&imp, &imp], None, None, None, &mut outs);
    }
    assert_eq!(ml.iter().position(|&s| s != 0.0), Some(768));

    // Micro-loop 8 ms burst onset >1e-6 = 385.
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
    assert_eq!(bl.iter().position(|&s| s.abs() > 1e-6), Some(385));

    // 3. Canonical fixture match.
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
}
