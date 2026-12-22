//! P14a & P14b: `manifold/shimmer` and `manifold/multiband-dynamics`
//! `DevicePresentationSpec` v1 binding, fallback, and descriptor-target vs
//! effective-crossover validity vectors (no silent writeback).

use manifold_node::{
    CustomNodeConfig, CustomNodeFactory, DevicePresentationSpec, PRESENTATION_SCHEMA_VERSION_V1,
    PresentationFallbackReason, ResolvedPresentation, parse_presentation_json,
};
use manifold_pack_fx::multiband_dynamics::effective_crossover_hz;
use manifold_pack_fx::pack::{multiband_dynamics_factory, shimmer_factory};
use manifold_pack_fx::presentation::{
    MULTIBAND_DYNAMICS_PRESENTATION, SHIMMER_PRESENTATION, multiband_dynamics_presentation,
    shimmer_presentation,
};
use serde_json::json;

#[test]
fn p14a_shimmer_presentation_binds_factory_and_labels_target_decay_honestly() {
    let factory = shimmer_factory();
    let spec = factory.spec();
    let pres = shimmer_presentation();

    assert_eq!(
        pres.resolve_against(spec),
        ResolvedPresentation::Validated(pres)
    );
    assert_eq!(pres.parameters.len(), 6);
    // Explicitly labeled as target decay, NOT measured RT60
    let fb = pres.parameter(2).unwrap();
    assert!(fb.help.contains("target decay"));
    assert!(fb.help.contains("not measured RT60"));
    assert!(pres.summary.contains("not measured RT60"));

    // Fallback check on unknown schema version
    let future = DevicePresentationSpec {
        schema_version: 99,
        ..SHIMMER_PRESENTATION
    };
    assert_eq!(
        future.resolve_against(spec),
        ResolvedPresentation::FallbackToRawDescriptor {
            reason: PresentationFallbackReason::UnsupportedSchemaVersion {
                found: 99,
                supported: PRESENTATION_SCHEMA_VERSION_V1,
            },
        }
    );

    let mut payload = pres.to_json();
    assert_eq!(
        parse_presentation_json(&payload).unwrap().device_type_id,
        "manifold/shimmer"
    );
    payload["schema_version"] = json!(99);
    assert_eq!(
        parse_presentation_json(&payload),
        Err(PresentationFallbackReason::UnsupportedSchemaVersion {
            found: 99,
            supported: PRESENTATION_SCHEMA_VERSION_V1,
        })
    );
}

#[test]
fn p14b_multiband_presentation_and_target_vs_effective_crossover_vectors_no_writeback() {
    let factory = multiband_dynamics_factory();
    let spec = factory.spec();
    let pres = multiband_dynamics_presentation();

    assert_eq!(
        pres.resolve_against(spec),
        ResolvedPresentation::Validated(pres)
    );
    assert_eq!(pres.parameters.len(), 11);

    // Descriptor target vs effective LR4 crossover vectors across sample rates
    // (no silent writeback to parameter_target(1)!).
    let cases = [
        // (sample_rate_hz, requested_high_hz, expected_effective_hz, is_clamped)
        (8_000.0_f32, 9_000.0_f32, 3_600.0_f32, true),
        (16_000.0_f32, 9_000.0_f32, 7_200.0_f32, true),
        (20_000.0_f32, 9_000.0_f32, 9_000.0_f32, false),
        (44_100.0_f32, 9_000.0_f32, 9_000.0_f32, false),
        (48_000.0_f32, 9_000.0_f32, 9_000.0_f32, false),
        (96_000.0_f32, 9_000.0_f32, 9_000.0_f32, false),
        (192_000.0_f32, 9_000.0_f32, 9_000.0_f32, false),
    ];
    for (sr, req_hi, exp_eff, clamped) in cases {
        let mut node = factory
            .prepare(&CustomNodeConfig::default(), sr, 128)
            .expect("prepare multiband");
        assert!(node.set_parameter(0, 600.0));
        assert!(node.set_parameter(1, req_hi));
        // Authoritative descriptor target MUST NOT be silently mutated by low-rate filter clamp!
        assert_eq!(node.parameter_target(0), Some(600.0));
        assert_eq!(node.parameter_target(1), Some(req_hi));

        let eff_lo = effective_crossover_hz(600.0, sr).unwrap();
        let eff_hi = effective_crossover_hz(req_hi, sr).unwrap();
        assert_eq!(eff_lo, 600.0);
        assert!((eff_hi - exp_eff).abs() < 1e-3, "sr={sr} eff_hi={eff_hi}");
        assert_eq!(eff_hi < req_hi, clamped);
        assert!(
            eff_lo < eff_hi,
            "low/high must remain strictly ordered at sr={sr}"
        );
    }

    // Invalid inputs to effective_crossover_hz return None
    assert_eq!(effective_crossover_hz(f32::NAN, 48_000.0), None);
    assert_eq!(effective_crossover_hz(1000.0, 0.0), None);
    assert_eq!(effective_crossover_hz(-10.0, 48_000.0), None);

    // Fallback check on unknown schema version
    let future = DevicePresentationSpec {
        schema_version: 99,
        ..MULTIBAND_DYNAMICS_PRESENTATION
    };
    assert_eq!(
        future.resolve_against(spec),
        ResolvedPresentation::FallbackToRawDescriptor {
            reason: PresentationFallbackReason::UnsupportedSchemaVersion {
                found: 99,
                supported: PRESENTATION_SCHEMA_VERSION_V1,
            },
        }
    );
}
