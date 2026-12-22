//! UP-P3: Exhaustive validation, fallback behavior, bounded no-load check,
//! scan/spray geometry cross-check, and portable golden JSON fixture parity
//! for `DevicePresentationSpec` v1 (`manifold/granulator`).

use manifold_node::{
    BufferCoordSpace, ChoiceLabel, CustomNodeFactory, DevicePresentationSpec,
    PRESENTATION_SCHEMA_VERSION_V1, ParamModeRole, ParamPresentationSpec, ParamRole, ParamScale,
    ParamStepHint, ParsedVisualHint, ParsedWidgetHint, PresentationFallbackReason,
    PresentationGroupSpec, PresentationTier, PresentationValidationError, ResolvedPresentation,
    VisualHintSpec, WidgetHint, parse_presentation_json,
};
use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, GrainSnapshot, Granulator, GranulatorBehavior, MAX_GRAINS,
    SharedStereoSource,
};
use manifold_pack_spectral::pack::granulator_factory;
use manifold_pack_spectral::presentation::{
    GRANULATOR_MODE_SOURCE_ONLY, GRANULATOR_PRESENTATION, GRANULATOR_SPRAY_SPAN_FRACTION,
    granulator_presentation,
};
use serde_json::{Map, Value, json};

const GOLDEN_FIXTURE_JSON: &str = include_str!("fixtures/granulator_presentation_v1.json");

fn build_portable_golden_fixture() -> Value {
    let factory = granulator_factory();
    let node_spec = factory.spec();
    let pres = granulator_presentation();

    let resolve_mode_table = |mode: Option<&str>| -> Map<String, Value> {
        let mut map = Map::new();
        for p in pres.parameters {
            let resolved = p.resolve_role_for_mode(mode);
            let name = node_spec
                .parameter_by_id(p.param_id)
                .map(|s| s.name.as_str())
                .unwrap_or("");
            map.insert(
                p.param_id.to_string(),
                json!({
                    "name": name,
                    "role": resolved.role.as_str(),
                    "matched_mode": resolved.matched_mode,
                    "reason": resolved.reason,
                }),
            );
        }
        map
    };

    let mut unloaded = Granulator::new_source_only_unloaded(48_000.0, DEFAULTS);
    let silence = [0.0f32; 128];
    let mut out_l = [0.0f32; 128];
    let mut out_r = [0.0f32; 128];
    for _ in 0..4 {
        unloaded.process_planar([&silence, &silence], [&mut out_l, &mut out_r]);
    }
    let mut snap_buf = [GrainSnapshot::default(); MAX_GRAINS];
    let snap_written = unloaded.snapshot_active_grains(&mut snap_buf);

    let mut future_schema = pres.to_json();
    future_schema["schema_version"] = json!(99);

    let mut unknown_hints = pres.to_json();
    unknown_hints["parameters"][0]["widget"] = json!("radial_warp_future");
    unknown_hints["visuals"][0] = json!({
        "id": "future-overlay",
        "kind": "ribbon_3d_future"
    });

    json!({
        "fixture_kind": "manifold_device_presentation_golden_v1",
        "license": "MIT",
        "step_units": "raw_factory",
        "descriptor": node_spec.to_json(),
        "presentation": pres.to_json(),
        "mode_examples": {
            "default_live_fx": resolve_mode_table(None),
            "source-only": resolve_mode_table(Some(GRANULATOR_MODE_SOURCE_ONLY)),
            "unknown_future_mode": resolve_mode_table(Some("unknown-future-mode")),
        },
        "no_load_bounded_example": {
            "mode": GRANULATOR_MODE_SOURCE_ONLY,
            "loaded": unloaded.shared_source().is_some(),
            "capture_ring_bytes": unloaded.capture_ring_bytes(),
            "active_grain_count": unloaded.active_grain_count(),
            "snapshot_written": snap_written,
            "max_snapshots": MAX_GRAINS,
            "recommended_hz": 30,
        },
        "fallback_examples": {
            "unknown_schema_version": {
                "schema_version": future_schema["schema_version"],
                "expected_fallback": "unsupported_schema_version",
                "supported_version": PRESENTATION_SCHEMA_VERSION_V1,
            },
            "unknown_widget_and_visual_hints": {
                "param_0_widget": unknown_hints["parameters"][0]["widget"],
                "visual_0_kind": unknown_hints["visuals"][0]["kind"],
                "expected_behavior": "degrade_per_item_to_raw_descriptor",
            },
        },
    })
}

#[test]
fn golden_fixture_matches_live_provider_and_factory_descriptor() {
    let generated = build_portable_golden_fixture();
    let expected: Value =
        serde_json::from_str(GOLDEN_FIXTURE_JSON).expect("golden fixture must be valid JSON");
    assert_eq!(
        generated, expected,
        "granulator_presentation_v1.json drifted from live GRANULATOR_PRESENTATION / granulator_factory()"
    );

    let canonical = format!(
        "{}\n",
        serde_json::to_string_pretty(&generated).expect("serialize golden")
    );
    assert_eq!(
        canonical, GOLDEN_FIXTURE_JSON,
        "granulator_presentation_v1.json formatting drifted from canonical pretty JSON"
    );

    // Ensure the embedded presentation payload parses cleanly via the portable parser.
    let parsed = parse_presentation_json(&expected["presentation"])
        .expect("golden presentation JSON must parse cleanly");
    assert_eq!(parsed.schema_version, PRESENTATION_SCHEMA_VERSION_V1);
    assert_eq!(parsed.device_type_id, "manifold/granulator");
    assert_eq!(parsed.device_version, "0.1.0");
    assert_eq!(parsed.widget_hints.len(), 11);
    assert_eq!(
        parsed.visual_hints,
        vec![ParsedVisualHint::GranularCloud {
            id: "cloud-view".into(),
            max_snapshots: 64,
            recommended_hz: 30,
        }]
    );
}

#[test]
fn validation_rejects_every_malformed_binding_and_domain_violation() {
    let factory = granulator_factory();
    let node_spec = factory.spec();
    let base = GRANULATOR_PRESENTATION;
    assert_eq!(base.validate_against(node_spec), Ok(()));

    // 1. Unsupported schema version + device type/version mismatch + empty title
    let bad_header = DevicePresentationSpec {
        schema_version: 99,
        device_type_id: "manifold/other",
        device_version: "9.9.9",
        title: "   ",
        ..base
    };
    let header_errs = bad_header.validate_against(node_spec).unwrap_err();
    assert!(
        header_errs.contains(&PresentationValidationError::UnsupportedSchemaVersion {
            found: 99,
            supported: 1,
        })
    );
    assert!(
        header_errs.contains(&PresentationValidationError::DeviceTypeMismatch {
            spec_type_id: "manifold/other".into(),
            node_type_id: "manifold/granulator".into(),
        })
    );
    assert!(
        header_errs.contains(&PresentationValidationError::DeviceVersionMismatch {
            spec_version: "9.9.9".into(),
            node_version: "0.1.0".into(),
        })
    );
    assert!(header_errs.contains(&PresentationValidationError::EmptyTitle));
    assert_eq!(
        bad_header.resolve_against(node_spec),
        ResolvedPresentation::FallbackToRawDescriptor {
            reason: PresentationFallbackReason::UnsupportedSchemaVersion {
                found: 99,
                supported: 1,
            },
        }
    );

    // 2. Group errors: empty id, duplicate id, empty label
    const BAD_GROUPS: &[PresentationGroupSpec] = &[
        PresentationGroupSpec {
            id: "",
            label: "Empty",
            tier: PresentationTier::Primary,
        },
        PresentationGroupSpec {
            id: "dup",
            label: "First",
            tier: PresentationTier::Primary,
        },
        PresentationGroupSpec {
            id: "dup",
            label: " ",
            tier: PresentationTier::Secondary,
        },
    ];
    let bad_group_spec = DevicePresentationSpec {
        groups: BAD_GROUPS,
        parameters: &[],
        visuals: &[],
        ..base
    };
    let g_errs = bad_group_spec.validate_against(node_spec).unwrap_err();
    assert!(g_errs.contains(&PresentationValidationError::EmptyGroupId));
    assert!(g_errs.contains(&PresentationValidationError::DuplicateGroupId("dup".into())));
    assert!(
        g_errs.contains(&PresentationValidationError::EmptyGroupLabel {
            group_id: "dup".into(),
        })
    );

    // 3. Duplicate param ID, unknown param ID, unknown group, empty label, bad display_scale,
    //    bad steps (non-finite / non-positive / fine > coarse), duplicate/empty mode overrides
    const BAD_MODES: &[ParamModeRole] = &[
        ParamModeRole {
            mode: "",
            role: ParamRole::Internal,
            reason: "empty",
        },
        ParamModeRole {
            mode: "source-only",
            role: ParamRole::Internal,
            reason: "first",
        },
        ParamModeRole {
            mode: "source-only",
            role: ParamRole::User,
            reason: "dup",
        },
    ];
    const BAD_PARAMS: &[ParamPresentationSpec] = &[
        ParamPresentationSpec {
            param_id: 0,
            group_id: "missing-group",
            tier: PresentationTier::Primary,
            label: " ",
            help: "",
            unit: "ms",
            display_scale: f32::NAN,
            scale: ParamScale::Linear,
            step: ParamStepHint {
                coarse: Some(f32::INFINITY),
                fine: Some(-0.1),
            },
            choices: &[],
            widget: WidgetHint::Knob,
            role: ParamRole::User,
            mode_roles: BAD_MODES,
        },
        ParamPresentationSpec {
            param_id: 0,
            group_id: "cloud",
            tier: PresentationTier::Primary,
            label: "Dup",
            help: "",
            unit: "ms",
            display_scale: 0.0,
            scale: ParamScale::Linear,
            step: ParamStepHint::new(0.01, 0.05),
            choices: &[],
            widget: WidgetHint::Knob,
            role: ParamRole::User,
            mode_roles: &[],
        },
        ParamPresentationSpec {
            param_id: 99,
            group_id: "cloud",
            tier: PresentationTier::Primary,
            label: "Unknown",
            help: "",
            unit: "",
            display_scale: 1.0,
            scale: ParamScale::Linear,
            step: ParamStepHint::NONE,
            choices: &[],
            widget: WidgetHint::Slider,
            role: ParamRole::User,
            mode_roles: &[],
        },
    ];
    let bad_param_spec = DevicePresentationSpec {
        parameters: BAD_PARAMS,
        visuals: &[],
        ..base
    };
    let p_errs = bad_param_spec.validate_against(node_spec).unwrap_err();
    assert!(p_errs.contains(&PresentationValidationError::DuplicateParamId(0)));
    assert!(p_errs.contains(&PresentationValidationError::UnknownParamId(99)));
    assert!(
        p_errs.contains(&PresentationValidationError::UnknownGroupRef {
            owner: "param:0".into(),
            group_id: "missing-group".into(),
        })
    );
    assert!(p_errs.contains(&PresentationValidationError::EmptyParamLabel(0)));
    assert!(p_errs.iter().any(|e| matches!(
        e,
        PresentationValidationError::InvalidDisplayScale { param_id: 0, display_scale }
            if display_scale.is_nan()
    )));
    assert!(
        p_errs.contains(&PresentationValidationError::InvalidDisplayScale {
            param_id: 0,
            display_scale: 0.0,
        })
    );
    assert!(p_errs.iter().any(|e| matches!(
        e,
        PresentationValidationError::InvalidStep { param_id: 0, .. }
    )));
    assert!(
        p_errs.contains(&PresentationValidationError::FineExceedsCoarse {
            param_id: 0,
            coarse: 0.01,
            fine: 0.05,
        })
    );
    assert!(p_errs.contains(&PresentationValidationError::EmptyModeOverrideName(0)));
    assert!(
        p_errs.contains(&PresentationValidationError::DuplicateModeOverride {
            param_id: 0,
            mode: "source-only".into(),
        })
    );

    // 4. Domain scale & choice violations
    const BAD_CHOICES_CONTINUOUS: &[ChoiceLabel] = &[ChoiceLabel {
        value: 1,
        label: "Bad",
    }];
    const BAD_CHOICES_DISCRETE: &[ChoiceLabel] = &[
        ChoiceLabel {
            value: 0,
            label: "Hann",
        },
        ChoiceLabel {
            value: 0,
            label: "",
        },
        ChoiceLabel {
            value: 5,
            label: "OutOfRange",
        },
    ];
    const BAD_DOMAIN_PARAMS: &[ParamPresentationSpec] = &[
        // position has min = 0.0 -> Logarithmic invalid
        ParamPresentationSpec {
            param_id: 2,
            group_id: "crop",
            tier: PresentationTier::Primary,
            label: "Position",
            help: "",
            unit: "%",
            display_scale: 100.0,
            scale: ParamScale::Logarithmic,
            step: ParamStepHint::NONE,
            choices: BAD_CHOICES_CONTINUOUS,
            widget: WidgetHint::Slider,
            role: ParamRole::User,
            mode_roles: &[],
        },
        // pitch has [-24, 24] -> center = 48.0 invalid
        ParamPresentationSpec {
            param_id: 3,
            group_id: "cloud",
            tier: PresentationTier::Primary,
            label: "Pitch",
            help: "",
            unit: "st",
            display_scale: 1.0,
            scale: ParamScale::SymmetricCentered { center: 48.0 },
            step: ParamStepHint::NONE,
            choices: &[],
            widget: WidgetHint::Knob,
            role: ParamRole::User,
            mode_roles: &[],
        },
        // envelope has [0, 4] discrete -> dup 0, empty label, out-of-range 5
        ParamPresentationSpec {
            param_id: 7,
            group_id: "shape",
            tier: PresentationTier::Secondary,
            label: "Envelope",
            help: "",
            unit: "",
            display_scale: 1.0,
            scale: ParamScale::Linear,
            step: ParamStepHint::NONE,
            choices: BAD_CHOICES_DISCRETE,
            widget: WidgetHint::SegmentedChoice,
            role: ParamRole::User,
            mode_roles: &[],
        },
    ];
    let bad_domain_spec = DevicePresentationSpec {
        parameters: BAD_DOMAIN_PARAMS,
        visuals: &[],
        ..base
    };
    let d_errs = bad_domain_spec.validate_against(node_spec).unwrap_err();
    assert!(d_errs.contains(
        &PresentationValidationError::LogarithmicRequiresPositiveRange {
            param_id: 2,
            min: 0.0,
            max: 1.0,
        }
    ));
    assert!(d_errs.contains(&PresentationValidationError::ChoicesOnContinuousParam(2)));
    assert!(
        d_errs.contains(&PresentationValidationError::InvalidScaleCenter {
            param_id: 3,
            center: 48.0,
            min: -24.0,
            max: 24.0,
        })
    );
    assert!(
        d_errs.contains(&PresentationValidationError::DuplicateChoiceValue {
            param_id: 7,
            value: 0,
        })
    );
    assert!(
        d_errs.contains(&PresentationValidationError::EmptyChoiceLabel {
            param_id: 7,
            value: 0,
        })
    );
    assert!(
        d_errs.contains(&PresentationValidationError::ChoiceOutOfRange {
            param_id: 7,
            value: 5,
            min: 0.0,
            max: 4.0,
        })
    );

    // 5. Visual hint errors: empty/dup id, unknown group, zero bounds, bad spray fraction, unknown param ref
    const BAD_VISUALS: &[VisualHintSpec] = &[
        VisualHintSpec::GranularCloud {
            id: "v",
            group_id: "no-such-group",
            tier: PresentationTier::Primary,
            label: " ",
            help: "",
            coord_space: BufferCoordSpace::FullSuppliedBuffer,
            max_snapshots: 0,
            recommended_hz: 0,
            spray_span_fraction: 0.0,
            position_param_id: 99,
            spray_param_id: 4,
            region_start_param_id: 9,
            region_end_param_id: 10,
        },
        VisualHintSpec::GranularCloud {
            id: "v",
            group_id: "crop",
            tier: PresentationTier::Primary,
            label: "Dup",
            help: "",
            coord_space: BufferCoordSpace::FullSuppliedBuffer,
            max_snapshots: 64,
            recommended_hz: 30,
            spray_span_fraction: 1.5,
            position_param_id: 2,
            spray_param_id: 4,
            region_start_param_id: 9,
            region_end_param_id: 10,
        },
    ];
    let bad_vis_spec = DevicePresentationSpec {
        visuals: BAD_VISUALS,
        ..base
    };
    let v_errs = bad_vis_spec.validate_against(node_spec).unwrap_err();
    assert!(v_errs.contains(&PresentationValidationError::DuplicateVisualId("v".into())));
    assert!(
        v_errs.contains(&PresentationValidationError::UnknownGroupRef {
            owner: "visual:v".into(),
            group_id: "no-such-group".into(),
        })
    );
    assert!(v_errs.contains(&PresentationValidationError::EmptyVisualLabel("v".into())));
    assert!(
        v_errs.contains(&PresentationValidationError::VisualUnknownParamRef {
            visual_id: "v".into(),
            field: "position_param_id",
            param_id: 99,
        })
    );
    assert!(v_errs.iter().any(|e| matches!(
        e,
        PresentationValidationError::InvalidVisualBounds { visual_id, .. } if visual_id == "v"
    )));
    assert!(matches!(
        bad_vis_spec.resolve_against(node_spec),
        ResolvedPresentation::FallbackToRawDescriptor {
            reason: PresentationFallbackReason::ValidationFailed(_)
        }
    ));
}

#[test]
fn unknown_mode_unknown_schema_and_unsupported_hints_fall_back_cleanly() {
    let pres = granulator_presentation();

    // Unknown operating mode falls back to base role for every parameter with matched_mode == false.
    for param in pres.parameters {
        let base_res = param.resolve_role_for_mode(None);
        let unknown_res = param.resolve_role_for_mode(Some("future-tape-mode"));
        assert_eq!(unknown_res.role, base_res.role);
        assert!(!unknown_res.matched_mode);
        assert_eq!(unknown_res.reason, None);
    }

    // Source-only mode explicitly omits freeze, keeps wetMix & enabled internal, exposes crop bounds.
    assert_eq!(
        pres.resolve_param_role(6, Some(GRANULATOR_MODE_SOURCE_ONLY))
            .unwrap()
            .role,
        ParamRole::UnsupportedInMode
    );
    assert_eq!(
        pres.resolve_param_role(5, Some(GRANULATOR_MODE_SOURCE_ONLY))
            .unwrap()
            .role,
        ParamRole::Internal
    );
    assert_eq!(
        pres.resolve_param_role(8, Some(GRANULATOR_MODE_SOURCE_ONLY))
            .unwrap()
            .role,
        ParamRole::Internal
    );
    assert_eq!(
        pres.resolve_param_role(9, Some(GRANULATOR_MODE_SOURCE_ONLY))
            .unwrap()
            .role,
        ParamRole::User
    );
    assert_eq!(
        pres.resolve_param_role(10, Some(GRANULATOR_MODE_SOURCE_ONLY))
            .unwrap()
            .role,
        ParamRole::User
    );

    // Unknown schema version in JSON falls back to raw descriptor.
    let mut future_json = pres.to_json();
    future_json["schema_version"] = json!(99);
    assert_eq!(
        parse_presentation_json(&future_json),
        Err(PresentationFallbackReason::UnsupportedSchemaVersion {
            found: 99,
            supported: PRESENTATION_SCHEMA_VERSION_V1,
        })
    );

    // Unknown widget / visual kind in v1 JSON degrades cleanly per item without failing the rest.
    let mut partial_unknown = pres.to_json();
    partial_unknown["parameters"][0]["widget"] = json!("radial_warp_future");
    partial_unknown["visuals"][0] = json!({
        "id": "future-overlay",
        "kind": "ribbon_3d_future"
    });
    let parsed = parse_presentation_json(&partial_unknown)
        .expect("v1 payload with unknown widget/visual must degrade per item");
    assert_eq!(
        parsed.widget_hints[0],
        (
            0,
            ParsedWidgetHint::Unsupported("radial_warp_future".into())
        )
    );
    assert_eq!(
        parsed.widget_hints[1],
        (1, ParsedWidgetHint::Known(WidgetHint::Knob))
    );
    assert_eq!(
        parsed.visual_hints,
        vec![ParsedVisualHint::Unsupported {
            id: "future-overlay".into(),
            kind: "ribbon_3d_future".into(),
        }]
    );
}

#[test]
fn bounded_no_load_and_live_scan_spray_geometry_match_spec() {
    let pres = granulator_presentation();
    let VisualHintSpec::GranularCloud {
        coord_space,
        max_snapshots,
        recommended_hz,
        spray_span_fraction,
        ..
    } = pres.visuals[0];
    assert_eq!(coord_space, BufferCoordSpace::FullSuppliedBuffer);
    assert_eq!(max_snapshots as usize, MAX_GRAINS);
    assert_eq!(recommended_hz, 30);
    assert_eq!(spray_span_fraction, GRANULATOR_SPRAY_SPAN_FRACTION);

    // Bounded no-load source-only granulator: 0 ring bytes, 0 active grains, 0 snapshots written.
    let mut unloaded = Granulator::new_source_only_unloaded(48_000.0, DEFAULTS);
    let silence = [0.0f32; 128];
    let mut out_l = [0.0f32; 128];
    let mut out_r = [0.0f32; 128];
    for _ in 0..8 {
        unloaded.process_planar([&silence, &silence], [&mut out_l, &mut out_r]);
    }
    assert_eq!(unloaded.capture_ring_bytes(), 0);
    assert_eq!(unloaded.active_grain_count(), 0);
    let mut snaps = [GrainSnapshot::default(); MAX_GRAINS];
    assert_eq!(unloaded.snapshot_active_grains(&mut snaps), 0);
    assert_eq!(unloaded.snapshot_active_grains(&mut []), 0);

    // Live scan/spray geometry check against the kernel's actual spawn_grain math:
    // N = 4000, crop [0.25, 0.75) => first = 1000, end = 3000, region_len = 2000.
    // position = 0.5 => center = 1000 + 0.5 * 1999 = 1999.5.
    // spray = 0.5 => half_width = 0.2 * 0.5 * 1999 = 199.9.
    // After 1 sample advance at pitch=0 (increment=1.0), grain read_pos must lie in
    // [center - half_width + 1, center + half_width + 1], and snapshot normalized_position = frame / 4000.
    let n_frames = 4000usize;
    let pcm = vec![0.25f32; n_frames * 2];
    let src =
        SharedStereoSource::from_interleaved(&pcm, 48_000.0, 48_000.0, DEFAULT_MAX_SOURCE_FRAMES)
            .expect("valid shared source");

    let mut params = DEFAULTS;
    params[0] = 40.0; // grainSize ms
    params[1] = 20.0; // density grains/s
    params[2] = 0.5; // position
    params[3] = 0.0; // pitch (increment = 1.0)
    params[4] = 0.5; // spray
    params[5] = 1.0; // wetMix
    params[8] = 1.0; // enabled
    params[9] = 0.25; // regionStart
    params[10] = 0.75; // regionEnd

    let mut gran = Granulator::new_source_only(48_000.0, params, src)
        .expect("install shared source")
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(42),
            immediate_first_grain: true,
        });
    assert_eq!(gran.source_region_bounds(), Some((1000, 3000)));

    let first = 1000.0f32;
    let region_len = 2000.0f32;
    let center = first + params[2] * (region_len - 1.0);
    let half_width = spray_span_fraction * params[4] * (region_len - 1.0);

    // Run 1-frame blocks across 128 deterministic seeds to sample the spawn distribution.
    let one_zero = [0.0f32; 1];
    let mut one_l = [0.0f32; 1];
    let mut one_r = [0.0f32; 1];
    let mut min_frame = f32::INFINITY;
    let mut max_frame = f32::NEG_INFINITY;
    for seed in 1u64..=128 {
        gran.reset_with_seed(seed * 7919);
        gran.process_planar([&one_zero, &one_zero], [&mut one_l, &mut one_r]);
        let count = gran.snapshot_active_grains(&mut snaps);
        assert_eq!(count, 1);
        let frame_pos = snaps[0].normalized_position * n_frames as f32;
        assert!(
            (1000.0..3000.0).contains(&frame_pos),
            "grain frame {frame_pos} escaped crop [1000, 3000)"
        );
        // Grain advanced by 1 sample (increment=1.0) during the 1-frame block.
        let spawned_frame = frame_pos - 1.0;
        assert!(
            spawned_frame >= center - half_width - 1e-2
                && spawned_frame <= center + half_width + 1e-2,
            "spawned frame {spawned_frame} outside [{}, {}]",
            center - half_width,
            center + half_width
        );
        min_frame = min_frame.min(spawned_frame);
        max_frame = max_frame.max(spawned_frame);
    }
    // Verify spray actually spanned both sides of scan center (non-degenerate distribution).
    assert!(min_frame < center - half_width * 0.5);
    assert!(max_frame > center + half_width * 0.5);
}
