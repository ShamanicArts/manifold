//! P20b: Reusable upstream presentation-validator conformance across the full
//! P1–P14 device set (`granulator`, `plucked-string`, `wavefolder`, `shimmer`,
//! `multiband-dynamics`).
//!
//! Pure validator/contract conformance — zero host project parser, zero GUI deps,
//! zero DSP/ABI changes. Verifies:
//! 1. Cross-device uniqueness & 100% factory parameter binding across all 5 devices.
//! 2. Units, `ParamScale` domain round-trip, and raw-factory `ParamStepHint` hygiene.
//! 3. ID collision rejection (groups, params, choices, mode overrides, visuals, device type).
//! 4. Invalid optional bindings & unit/scale domain violations -> explicit errors & fallback.
//! 5. Unsupported schema version / unknown future widget & visual capability fallback.

use std::collections::HashSet;

use manifold_node::presentation::{
    BufferCoordSpace, ChoiceLabel, DevicePresentationSpec, PRESENTATION_SCHEMA_VERSION_V1,
    ParamModeRole, ParamPresentationSpec, ParamRole, ParamScale, ParamStepHint, ParsedVisualHint,
    ParsedWidgetHint, PresentationFallbackReason, PresentationGroupSpec, PresentationTier,
    PresentationValidationError, ResolvedPresentation, VisualHintSpec, WidgetHint,
    parse_presentation_json,
};
use manifold_node::{CustomNodeFactory, CustomNodeSpec, NodeRegistry};
use manifold_pack_fx::pack::{multiband_dynamics_factory, shimmer_factory, wavefolder_factory};
use manifold_pack_fx::presentation::{
    MULTIBAND_DYNAMICS_PRESENTATION, SHIMMER_PRESENTATION, WAVEFOLDER_PRESENTATION,
};
use manifold_pack_spectral::pack::granulator_factory;
use manifold_pack_spectral::presentation::GRANULATOR_PRESENTATION;
use manifold_pack_synth::pack::plucked_string_factory;
use manifold_pack_synth::presentation::PLUCKED_STRING_PRESENTATION;
use serde_json::json;

struct DeviceEntry {
    presentation: &'static DevicePresentationSpec,
    node_spec: CustomNodeSpec,
}

fn p1_to_p14_device_set() -> Vec<DeviceEntry> {
    vec![
        DeviceEntry {
            presentation: &GRANULATOR_PRESENTATION,
            node_spec: granulator_factory().spec().clone(),
        },
        DeviceEntry {
            presentation: &PLUCKED_STRING_PRESENTATION,
            node_spec: plucked_string_factory().spec().clone(),
        },
        DeviceEntry {
            presentation: &WAVEFOLDER_PRESENTATION,
            node_spec: wavefolder_factory().spec().clone(),
        },
        DeviceEntry {
            presentation: &SHIMMER_PRESENTATION,
            node_spec: shimmer_factory().spec().clone(),
        },
        DeviceEntry {
            presentation: &MULTIBAND_DYNAMICS_PRESENTATION,
            node_spec: multiband_dynamics_factory().spec().clone(),
        },
    ]
}

/// Reusable conformance audit for any `(DevicePresentationSpec, CustomNodeSpec)` pair.
fn assert_device_presentation_conforms(entry: &DeviceEntry) {
    let pres = entry.presentation;
    let spec = &entry.node_spec;

    // 1. Authoritative validator & resolver succeed cleanly.
    assert!(pres.is_supported_schema_version());
    assert_eq!(
        pres.validate_against(spec),
        Ok(()),
        "{}: presentation failed validate_against",
        spec.type_id
    );
    assert_eq!(
        pres.resolve_against(spec),
        ResolvedPresentation::Validated(pres),
        "{}: resolve_against must return Validated",
        spec.type_id
    );

    // 2. 100% factory parameter coverage (no orphaned DSP parameter without presentation).
    let spec_ids: HashSet<u32> = spec.parameters.iter().map(|p| p.id).collect();
    let pres_ids: HashSet<u32> = pres.parameters.iter().map(|p| p.param_id).collect();
    assert_eq!(
        spec_ids, pres_ids,
        "{}: presentation param IDs must match factory spec 1:1",
        spec.type_id
    );

    // 3. Units, scale round-trip, and raw-factory step hygiene on every parameter.
    for p in pres.parameters {
        let raw = spec
            .parameters
            .iter()
            .find(|rp| rp.id == p.param_id)
            .unwrap();
        let min = f64::from(raw.min);
        let max = f64::from(raw.max);
        let default = f64::from(raw.default);
        let span = max - min;

        assert!(
            !p.label.trim().is_empty() && !p.help.trim().is_empty(),
            "{} param {}: label and help must be non-empty",
            spec.type_id,
            p.param_id
        );
        assert!(
            p.display_scale.is_finite() && p.display_scale > 0.0,
            "{} param {}: invalid display_scale",
            spec.type_id,
            p.param_id
        );

        // Scale endpoints & default round-trip in raw factory units.
        let n_min = p
            .scale
            .value_to_norm(min, min, max)
            .expect("min must map cleanly");
        let n_max = p
            .scale
            .value_to_norm(max, min, max)
            .expect("max must map cleanly");
        let n_def = p
            .scale
            .value_to_norm(default, min, max)
            .expect("default must map cleanly");
        assert_eq!(n_min, 0.0);
        assert_eq!(n_max, 1.0);
        assert!((0.0..=1.0).contains(&n_def));
        let def_rt = p.scale.norm_to_value(n_def, min, max).unwrap();
        assert!(
            (def_rt - default).abs() < 1e-6 * span.max(1.0),
            "{} param {}: scale round-trip drifted ({default} -> {n_def} -> {def_rt})",
            spec.type_id,
            p.param_id
        );

        // Step hint must be in raw factory DSP units (never exceeding the parameter span).
        if let Some(coarse) = p.step.coarse {
            assert!(
                coarse.is_finite() && coarse > 0.0 && f64::from(coarse) <= span + 1e-6,
                "{} param {}: coarse step {coarse} exceeds raw span {span}",
                spec.type_id,
                p.param_id
            );
        }
        if let Some(fine) = p.step.fine {
            assert!(
                fine.is_finite() && fine > 0.0 && f64::from(fine) <= span + 1e-6,
                "{} param {}: fine step {fine} exceeds raw span {span}",
                spec.type_id,
                p.param_id
            );
        }
        if let Some(stepped) = p.step.apply_step(default, 1, false, min, max, raw.discrete) {
            assert!(
                (min..=max).contains(&stepped),
                "{} param {}: apply_step escaped [{min}, {max}]",
                spec.type_id,
                p.param_id
            );
        }

        // Unknown optional mode cleanly resolves to default role (no panic/error).
        let fallback_role = pres.resolve_param_role(p.param_id, Some("unknown_future_mode"));
        assert!(fallback_role.is_some());
    }

    // Unknown param_id returns None cleanly (raw descriptor fallback).
    assert_eq!(pres.resolve_param_role(u32::MAX, None), None);

    // 4. Portable JSON v1 serialization & envelope parse round-trip.
    let json_val = pres.to_json();
    let envelope = parse_presentation_json(&json_val)
        .unwrap_or_else(|e| panic!("{}: JSON parse failed: {e:?}", spec.type_id));
    assert_eq!(envelope.schema_version, PRESENTATION_SCHEMA_VERSION_V1);
    assert_eq!(envelope.device_type_id, spec.type_id);
    assert_eq!(envelope.device_version, spec.version);
    assert_eq!(envelope.widget_hints.len(), pres.parameters.len());
    assert!(
        envelope
            .widget_hints
            .iter()
            .all(|(_, w)| matches!(w, ParsedWidgetHint::Known(_))),
        "{}: all built-in widgets must parse as Known",
        spec.type_id
    );
    assert!(
        envelope
            .visual_hints
            .iter()
            .all(|v| !matches!(v, ParsedVisualHint::Unsupported { .. })),
        "{}: all built-in visuals must be supported",
        spec.type_id
    );
}

#[test]
fn all_p1_to_p14_devices_conform_and_have_unique_ids() {
    let devices = p1_to_p14_device_set();
    assert_eq!(devices.len(), 5);

    // Register all 5 factories into one shared NodeRegistry to confirm zero type_id collisions.
    let mut registry = NodeRegistry::new();
    registry.register_or_match(granulator_factory()).unwrap();
    registry
        .register_or_match(plucked_string_factory())
        .unwrap();
    registry.register_or_match(wavefolder_factory()).unwrap();
    registry.register_or_match(shimmer_factory()).unwrap();
    registry
        .register_or_match(multiband_dynamics_factory())
        .unwrap();

    let mut seen_type_ids = HashSet::new();
    for entry in &devices {
        assert!(
            seen_type_ids.insert(entry.presentation.device_type_id),
            "duplicate device_type_id across P1-P14 set: {}",
            entry.presentation.device_type_id
        );
        assert_device_presentation_conforms(entry);
    }

    // Cross-device mismatch check: validating every device's presentation against every OTHER
    // device's CustomNodeSpec must fail with DeviceTypeMismatch and resolve to FallbackToRawDescriptor.
    for (i, a) in devices.iter().enumerate() {
        for (j, b) in devices.iter().enumerate() {
            if i == j {
                continue;
            }
            let errs = a.presentation.validate_against(&b.node_spec).unwrap_err();
            assert!(
                errs.iter()
                    .any(|e| matches!(e, PresentationValidationError::DeviceTypeMismatch { .. })),
                "expected DeviceTypeMismatch for {} vs {}",
                a.presentation.device_type_id,
                b.node_spec.type_id
            );
            assert!(matches!(
                a.presentation.resolve_against(&b.node_spec),
                ResolvedPresentation::FallbackToRawDescriptor {
                    reason: PresentationFallbackReason::ValidationFailed(_)
                }
            ));
        }
    }
}

#[test]
fn validator_catches_id_collisions_unit_violations_and_invalid_optional_bindings() {
    let wf_spec = wavefolder_factory().spec().clone();
    let gran_spec = granulator_factory().spec().clone();

    // 1. Group ID collision, duplicate param_id, unknown group ref, unknown param_id,
    //    duplicate mode override, invalid units/scale/steps, and invalid choice bindings.
    static BAD_GROUPS: &[PresentationGroupSpec] = &[
        PresentationGroupSpec {
            id: "dup",
            label: "First",
            tier: PresentationTier::Primary,
        },
        PresentationGroupSpec {
            id: "dup",
            label: "Second",
            tier: PresentationTier::Secondary,
        },
    ];
    static BAD_CHOICES: &[ChoiceLabel] = &[
        ChoiceLabel {
            value: 0,
            label: "Zero",
        },
        ChoiceLabel {
            value: 0,
            label: "DuplicateZero",
        },
        ChoiceLabel {
            value: 99,
            label: "OutOfRange",
        },
    ];
    static BAD_MODES: &[ParamModeRole] = &[
        ParamModeRole {
            mode: "live",
            role: ParamRole::User,
            reason: "first",
        },
        ParamModeRole {
            mode: "live",
            role: ParamRole::UnsupportedInMode,
            reason: "duplicate mode",
        },
    ];
    static BAD_PARAMS: &[ParamPresentationSpec] = &[
        // Param 1 (drive, continuous 1..20): invalid fine > coarse, invalid display_scale,
        // choices on continuous param, unknown group, duplicate mode override.
        ParamPresentationSpec {
            param_id: 1,
            group_id: "nonexistent_group",
            tier: PresentationTier::Primary,
            widget: WidgetHint::Knob,
            label: "Drive",
            help: "Test",
            unit: "x",
            display_scale: -1.0,
            scale: ParamScale::SymmetricCentered { center: 999.0 },
            step: ParamStepHint {
                coarse: Some(0.1),
                fine: Some(0.5), // fine > coarse!
            },
            choices: BAD_CHOICES,
            role: ParamRole::User,
            mode_roles: BAD_MODES,
        },
        // Duplicate param_id 1!
        ParamPresentationSpec {
            param_id: 1,
            group_id: "dup",
            tier: PresentationTier::Primary,
            widget: WidgetHint::Knob,
            label: "Drive Dup",
            help: "Test",
            unit: "x",
            display_scale: 1.0,
            scale: ParamScale::Linear,
            step: ParamStepHint::NONE,
            choices: &[],
            role: ParamRole::User,
            mode_roles: &[],
        },
        // Param 2 (symmetry, -1..1): Logarithmic scale on non-positive min!
        ParamPresentationSpec {
            param_id: 2,
            group_id: "dup",
            tier: PresentationTier::Primary,
            widget: WidgetHint::Knob,
            label: "Symmetry",
            help: "Test",
            unit: "",
            display_scale: 1.0,
            scale: ParamScale::Logarithmic,
            step: ParamStepHint::NONE,
            choices: &[],
            role: ParamRole::User,
            mode_roles: &[],
        },
        // Invalid optional binding: param_id 999 does not exist in wavefolder!
        ParamPresentationSpec {
            param_id: 999,
            group_id: "dup",
            tier: PresentationTier::Advanced,
            widget: WidgetHint::Slider,
            label: "Ghost Param",
            help: "Test",
            unit: "",
            display_scale: 1.0,
            scale: ParamScale::Linear,
            step: ParamStepHint::NONE,
            choices: &[],
            role: ParamRole::User,
            mode_roles: &[],
        },
    ];

    let bad_wf = DevicePresentationSpec {
        schema_version: PRESENTATION_SCHEMA_VERSION_V1,
        device_type_id: "manifold/wavefolder",
        device_version: "0.1.0",
        title: "Broken Wavefolder",
        summary: "Negative conformance fixture",
        groups: BAD_GROUPS,
        parameters: BAD_PARAMS,
        visuals: &[],
    };

    let errs = bad_wf.validate_against(&wf_spec).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| matches!(e, PresentationValidationError::DuplicateGroupId(_)))
    );
    assert!(
        errs.iter()
            .any(|e| matches!(e, PresentationValidationError::DuplicateParamId(1)))
    );
    assert!(
        errs.iter()
            .any(|e| matches!(e, PresentationValidationError::UnknownParamId(999)))
    );
    assert!(
        errs.iter()
            .any(|e| matches!(e, PresentationValidationError::UnknownGroupRef { .. }))
    );
    assert!(errs.iter().any(|e| matches!(
        e,
        PresentationValidationError::InvalidDisplayScale { param_id: 1, .. }
    )));
    assert!(errs.iter().any(|e| matches!(
        e,
        PresentationValidationError::InvalidScaleCenter { param_id: 1, .. }
    )));
    assert!(errs.iter().any(|e| matches!(
        e,
        PresentationValidationError::FineExceedsCoarse { param_id: 1, .. }
    )));
    assert!(
        errs.iter()
            .any(|e| matches!(e, PresentationValidationError::ChoicesOnContinuousParam(1)))
    );
    assert!(errs.iter().any(|e| matches!(
        e,
        PresentationValidationError::DuplicateChoiceValue {
            param_id: 1,
            value: 0
        }
    )));
    assert!(errs.iter().any(|e| matches!(
        e,
        PresentationValidationError::ChoiceOutOfRange {
            param_id: 1,
            value: 99,
            ..
        }
    )));
    assert!(errs.iter().any(|e| matches!(
        e,
        PresentationValidationError::DuplicateModeOverride { param_id: 1, .. }
    )));
    assert!(errs.iter().any(|e| matches!(
        e,
        PresentationValidationError::LogarithmicRequiresPositiveRange { param_id: 2, .. }
    )));

    // 2. Duplicate visual ID + invalid optional visual param binding on granulator.
    static BAD_VISUALS: &[VisualHintSpec] = &[
        VisualHintSpec::GranularCloud {
            id: "cloud",
            group_id: "cloud",
            tier: PresentationTier::Primary,
            label: "Cloud",
            help: "Valid id, invalid optional param binding",
            coord_space: BufferCoordSpace::FullSuppliedBuffer,
            max_snapshots: 64,
            recommended_hz: 30,
            spray_span_fraction: 0.25,
            position_param_id: 2,
            spray_param_id: 4,
            region_start_param_id: 9,
            region_end_param_id: 777, // nonexistent!
        },
        VisualHintSpec::GranularCloud {
            id: "cloud", // duplicate visual ID!
            group_id: "cloud",
            tier: PresentationTier::Primary,
            label: "Cloud Dup",
            help: "Duplicate visual id and invalid bounds",
            coord_space: BufferCoordSpace::FullSuppliedBuffer,
            max_snapshots: 0,
            recommended_hz: 0,
            spray_span_fraction: 0.0,
            position_param_id: 2,
            spray_param_id: 4,
            region_start_param_id: 9,
            region_end_param_id: 10,
        },
    ];
    let bad_gran = DevicePresentationSpec {
        visuals: BAD_VISUALS,
        ..GRANULATOR_PRESENTATION
    };
    let g_errs = bad_gran.validate_against(&gran_spec).unwrap_err();
    assert!(g_errs.iter().any(|e| matches!(
        e,
        PresentationValidationError::VisualUnknownParamRef {
            field: "region_end_param_id",
            param_id: 777,
            ..
        }
    )));
    assert!(
        g_errs
            .iter()
            .any(|e| matches!(e, PresentationValidationError::DuplicateVisualId(_)))
    );
    assert!(
        g_errs
            .iter()
            .any(|e| matches!(e, PresentationValidationError::InvalidVisualBounds { .. }))
    );
    assert!(matches!(
        bad_gran.resolve_against(&gran_spec),
        ResolvedPresentation::FallbackToRawDescriptor {
            reason: PresentationFallbackReason::ValidationFailed(_)
        }
    ));
}

#[test]
fn unsupported_schema_and_future_capability_fallback_contracts() {
    let shimmer_spec = shimmer_factory().spec().clone();

    // 1. Static spec with unsupported future schema version -> clean FallbackToRawDescriptor.
    let future_spec = DevicePresentationSpec {
        schema_version: 99,
        ..SHIMMER_PRESENTATION
    };
    assert!(!future_spec.is_supported_schema_version());
    assert_eq!(
        future_spec.resolve_against(&shimmer_spec),
        ResolvedPresentation::FallbackToRawDescriptor {
            reason: PresentationFallbackReason::UnsupportedSchemaVersion {
                found: 99,
                supported: PRESENTATION_SCHEMA_VERSION_V1,
            }
        }
    );

    // 2. JSON v99 -> Err(UnsupportedSchemaVersion).
    let mut future_json = SHIMMER_PRESENTATION.to_json();
    future_json["schema_version"] = json!(99);
    assert_eq!(
        parse_presentation_json(&future_json),
        Err(PresentationFallbackReason::UnsupportedSchemaVersion {
            found: 99,
            supported: PRESENTATION_SCHEMA_VERSION_V1,
        })
    );

    // 3. JSON v1 with unknown future widget & unknown future visual kind ->
    //    succeeds with per-entry `Unsupported(...)` markers so hosts degrade gracefully
    //    instead of discarding the entire valid presentation spec!
    let mut ext_json = GRANULATOR_PRESENTATION.to_json();
    ext_json["parameters"][0]["widget"] = json!("hologram_ribbon_v2");
    ext_json["visuals"].as_array_mut().unwrap().push(json!({
        "kind": "spectral_waterfall_3d",
        "id": "waterfall"
    }));
    let parsed =
        parse_presentation_json(&ext_json).expect("v1 unknown capabilities must degrade, not fail");
    assert_eq!(
        parsed.widget_hints[0],
        (
            0,
            ParsedWidgetHint::Unsupported("hologram_ribbon_v2".into())
        )
    );
    assert!(
        parsed.widget_hints[1..]
            .iter()
            .all(|(_, w)| matches!(w, ParsedWidgetHint::Known(_)))
    );
    assert!(parsed.visual_hints.iter().any(|v| {
        matches!(
            v,
            ParsedVisualHint::Unsupported { id, kind }
                if id == "waterfall" && kind == "spectral_waterfall_3d"
        )
    }));

    // 4. Malformed JSON payloads return MalformedJson cleanly.
    assert!(matches!(
        parse_presentation_json(&json!(42)),
        Err(PresentationFallbackReason::MalformedJson(_))
    ));
    assert!(matches!(
        parse_presentation_json(&json!({ "device_type_id": "manifold/shimmer" })),
        Err(PresentationFallbackReason::MalformedJson(_))
    ));
}
