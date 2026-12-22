//! P10c: `manifold/wavefolder` `DevicePresentationSpec` v1 binding & fallback tests.

use manifold_node::{
    CustomNodeFactory, DevicePresentationSpec, PRESENTATION_SCHEMA_VERSION_V1,
    PresentationFallbackReason, ResolvedPresentation, parse_presentation_json,
};
use manifold_pack_fx::pack::wavefolder_factory;
use manifold_pack_fx::presentation::{WAVEFOLDER_PRESENTATION, wavefolder_presentation};
use serde_json::json;

#[test]
fn wavefolder_presentation_validates_against_factory_and_falls_back_on_unknown_version_or_mode() {
    let factory = wavefolder_factory();
    let spec = factory.spec();
    let pres = wavefolder_presentation();

    assert_eq!(
        pres.resolve_against(spec),
        ResolvedPresentation::Validated(pres)
    );
    assert_eq!(pres.parameters.len(), 5);
    assert_eq!(pres.parameter(0).unwrap().choices.len(), 4);
    assert_eq!(pres.parameter(1).unwrap().unit, "x");
    assert_eq!(pres.parameter(2).unwrap().unit, "%");
    assert_eq!(pres.parameter(2).unwrap().display_scale, 100.0);
    assert_eq!(pres.parameter(3).unwrap().unit, "Hz");
    assert_eq!(pres.parameter(4).unwrap().unit, "%");

    // Unknown mode falls back cleanly to base role
    for p in pres.parameters {
        let res = p.resolve_role_for_mode(Some("unknown-mode"));
        assert_eq!(res.role, p.role);
        assert!(!res.matched_mode);
    }

    // Unknown schema version falls back to raw descriptor
    let future = DevicePresentationSpec {
        schema_version: 99,
        ..WAVEFOLDER_PRESENTATION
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
    let parsed = parse_presentation_json(&payload).expect("v1 json parses cleanly");
    assert_eq!(parsed.device_type_id, "manifold/wavefolder");
    assert_eq!(parsed.widget_hints.len(), 5);

    payload["schema_version"] = json!(99);
    assert_eq!(
        parse_presentation_json(&payload),
        Err(PresentationFallbackReason::UnsupportedSchemaVersion {
            found: 99,
            supported: PRESENTATION_SCHEMA_VERSION_V1,
        })
    );
}
