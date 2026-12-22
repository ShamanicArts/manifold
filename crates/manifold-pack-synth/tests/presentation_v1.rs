//! P4a: Static presentation spec v1 + portable golden JSON fixture verification
//! for `manifold/plucked-string` (cross-checked against Forge F21).

use manifold_node::{
    CustomNodeFactory, PRESENTATION_SCHEMA_VERSION_V1, ParamRole, PresentationFallbackReason,
    ResolvedPresentation, parse_presentation_json,
};
use manifold_pack_synth::pack::plucked_string_factory;
use manifold_pack_synth::presentation::{
    PLUCKED_STRING_MODE_POLY_VOICE, plucked_string_presentation,
};
use serde_json::{Map, Value, json};

const GOLDEN_FIXTURE_JSON: &str = include_str!("fixtures/plucked_string_presentation_v1.json");

fn build_golden_fixture() -> Value {
    let factory = plucked_string_factory();
    let node_spec = factory.spec();
    let pres = plucked_string_presentation();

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

    json!({
        "fixture_kind": "manifold_device_presentation_golden_v1",
        "license": "MIT",
        "step_units": "raw_factory",
        "descriptor": node_spec.to_json(),
        "presentation": pres.to_json(),
        "mode_examples": {
            "default_standalone": resolve_mode_table(None),
            "poly-voice": resolve_mode_table(Some(PLUCKED_STRING_MODE_POLY_VOICE)),
            "unknown_future_mode": resolve_mode_table(Some("unknown-future-mode")),
        },
        "host_ownership_notes": {
            "poly_voice_exposed_ids": [1, 2, 3, 4, 5, 6, 7],
            "poly_voice_internal_ids": [0, 8],
            "host_attack_ids_in_spec": [],
            "level_f21_note": "In Studio / polyphonic hosts owning voice-mix gain, kernel level (id 7) may be held at 1.0 to avoid zero-level idle-cleanup tail erasure while voice mix owns portable level.",
        },
    })
}

#[test]
fn plucked_string_golden_fixture_and_poly_voice_contract() {
    let factory = plucked_string_factory();
    let node_spec = factory.spec();
    let pres = plucked_string_presentation();

    assert_eq!(
        pres.resolve_against(node_spec),
        ResolvedPresentation::Validated(pres)
    );

    let generated = build_golden_fixture();
    let canonical = format!(
        "{}\n",
        serde_json::to_string_pretty(&generated).expect("serialize golden")
    );
    assert_eq!(canonical, GOLDEN_FIXTURE_JSON);
    let expected: Value =
        serde_json::from_str(GOLDEN_FIXTURE_JSON).expect("golden fixture must be valid JSON");
    let reparsed: Value = serde_json::from_str(&canonical).expect("reparse canonical golden");
    assert_eq!(reparsed, expected);

    // Verify poly-voice mode exposes ONLY 1..=7 as User, marks 0 & 8 Internal, and has zero host attack IDs.
    let user_ids: Vec<u32> = pres
        .parameters
        .iter()
        .filter(|p| p.role_for_mode(Some(PLUCKED_STRING_MODE_POLY_VOICE)) == ParamRole::User)
        .map(|p| p.param_id)
        .collect();
    let internal_ids: Vec<u32> = pres
        .parameters
        .iter()
        .filter(|p| p.role_for_mode(Some(PLUCKED_STRING_MODE_POLY_VOICE)) == ParamRole::Internal)
        .map(|p| p.param_id)
        .collect();
    assert_eq!(user_ids, vec![1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(internal_ids, vec![0, 8]);
    assert!(
        pres.parameters
            .iter()
            .all(|p| !p.label.to_ascii_lowercase().contains("attack"))
    );

    // Unknown mode falls back cleanly to base role (all User in standalone mode).
    for p in pres.parameters {
        let res = p.resolve_role_for_mode(Some("unknown-future-mode"));
        assert_eq!(res.role, p.role);
        assert!(!res.matched_mode);
    }

    // Portable JSON parser round-trip + schema v99 fallback check.
    let parsed = parse_presentation_json(&expected["presentation"]).expect("parse v1");
    assert_eq!(parsed.schema_version, PRESENTATION_SCHEMA_VERSION_V1);
    assert_eq!(parsed.device_type_id, "manifold/plucked-string");
    assert_eq!(parsed.widget_hints.len(), 9);

    let mut future = expected["presentation"].clone();
    future["schema_version"] = json!(99);
    assert_eq!(
        parse_presentation_json(&future),
        Err(PresentationFallbackReason::UnsupportedSchemaVersion {
            found: 99,
            supported: PRESENTATION_SCHEMA_VERSION_V1,
        })
    );
}
