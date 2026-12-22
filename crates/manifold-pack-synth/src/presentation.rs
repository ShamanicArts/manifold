//! Static, GUI-free [`DevicePresentationSpec`] v1 providers for `manifold-pack-synth`.
//!
//! Authoritative parameter ranges, defaults, and discrete flags remain in
//! `crate::pack::plucked_string_factory().spec()`. Host-owned polyphony,
//! MIDI note/velocity/attack routing, and voice-mix `level` ownership stay
//! strictly outside this specification.

use manifold_node::presentation::{
    ChoiceLabel, DevicePresentationSpec, PRESENTATION_SCHEMA_VERSION_V1, ParamModeRole,
    ParamPresentationSpec, ParamRole, ParamScale, ParamStepHint, PresentationGroupSpec,
    PresentationTier, WidgetHint,
};

/// Operating-mode identifier for polyphonic voice-managed hosts wrapping
/// `manifold/plucked-string` per voice (exposes `1..=7` as `User`, marks
/// `0 freqHz` and `8 trigger` as `Internal`, zero host attack IDs).
pub const PLUCKED_STRING_MODE_POLY_VOICE: &str = "poly-voice";

const PLUCKED_STRING_GROUPS: &[PresentationGroupSpec] = &[
    PresentationGroupSpec {
        id: "voice",
        label: "Voice Input",
        tier: PresentationTier::Advanced,
    },
    PresentationGroupSpec {
        id: "string",
        label: "String Body",
        tier: PresentationTier::Primary,
    },
    PresentationGroupSpec {
        id: "output",
        label: "Space & Output",
        tier: PresentationTier::Secondary,
    },
];

const TRIGGER_CHOICES: &[ChoiceLabel] = &[
    ChoiceLabel {
        value: 0,
        label: "Idle",
    },
    ChoiceLabel {
        value: 1,
        label: "Pluck",
    },
];

const FREQ_MODE_ROLES: &[ParamModeRole] = &[ParamModeRole {
    mode: PLUCKED_STRING_MODE_POLY_VOICE,
    role: ParamRole::Internal,
    reason: "per-voice fundamental frequency driven by host MIDI note/pitch-bend",
}];

const TRIGGER_MODE_ROLES: &[ParamModeRole] = &[ParamModeRole {
    mode: PLUCKED_STRING_MODE_POLY_VOICE,
    role: ParamRole::Internal,
    reason: "per-voice rising-edge pluck input driven by host note-on; never saved patch state",
}];

const PLUCKED_STRING_PARAMS: &[ParamPresentationSpec] = &[
    ParamPresentationSpec {
        param_id: 0,
        group_id: "voice",
        tier: PresentationTier::Advanced,
        label: "Frequency",
        help: "Waveguide fundamental frequency in Hz (unclamped floor max(20 Hz, sr / 8184)).",
        unit: "Hz",
        display_scale: 1.0,
        scale: ParamScale::Logarithmic,
        step: ParamStepHint::new(10.0, 0.5),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: FREQ_MODE_ROLES,
    },
    ParamPresentationSpec {
        param_id: 1,
        group_id: "string",
        tier: PresentationTier::Primary,
        label: "Decay",
        help: "Waveguide T60 loop decay duration in seconds.",
        unit: "s",
        display_scale: 1.0,
        scale: ParamScale::Logarithmic,
        step: ParamStepHint::new(0.25, 0.02),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 2,
        group_id: "string",
        tier: PresentationTier::Primary,
        label: "Brightness",
        help: "Loop damping filter openness (higher values preserve upper harmonics).",
        unit: "%",
        display_scale: 100.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::new(0.05, 0.005),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 3,
        group_id: "string",
        tier: PresentationTier::Primary,
        label: "Pick Position",
        help: "Normalized pluck excitation point along the string (comb-notch placement).",
        unit: "%",
        display_scale: 100.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::new(0.05, 0.005),
        choices: &[],
        widget: WidgetHint::Slider,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 4,
        group_id: "string",
        tier: PresentationTier::Secondary,
        label: "Stiffness",
        help: "Allpass waveguide dispersion amount (metallic inharmonicity).",
        unit: "%",
        display_scale: 100.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::new(0.05, 0.005),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 5,
        group_id: "string",
        tier: PresentationTier::Primary,
        label: "Bow Pressure",
        help: "Continuous stick-slip bow excitation pressure (0 = pluck-only).",
        unit: "%",
        display_scale: 100.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::new(0.05, 0.005),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 6,
        group_id: "output",
        tier: PresentationTier::Secondary,
        label: "Stereo Width",
        help: "Right-channel secondary pickup tap offset for stereo spread.",
        unit: "%",
        display_scale: 100.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::new(0.05, 0.005),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 7,
        group_id: "output",
        tier: PresentationTier::Secondary,
        label: "Level",
        help: "Linear output multiplier (hosts owning voice-mix gain may hold kernel level at 1.0 to avoid zero-level idle-cleanup tail erasure).",
        unit: "x",
        display_scale: 1.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::new(0.05, 0.01),
        choices: &[],
        widget: WidgetHint::Slider,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 8,
        group_id: "voice",
        tier: PresentationTier::Advanced,
        label: "Trigger",
        help: "Rising-edge pluck trigger for standalone node mode.",
        unit: "",
        display_scale: 1.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::NONE,
        choices: TRIGGER_CHOICES,
        widget: WidgetHint::Toggle,
        role: ParamRole::User,
        mode_roles: TRIGGER_MODE_ROLES,
    },
];

/// Static presentation specification v1 for `manifold/plucked-string`.
pub const PLUCKED_STRING_PRESENTATION: DevicePresentationSpec = DevicePresentationSpec {
    schema_version: PRESENTATION_SCHEMA_VERSION_V1,
    device_type_id: "manifold/plucked-string",
    device_version: "0.1.0",
    title: "Plucked String",
    summary: "Physical-modeling digital waveguide plucked and continuously bowed string voice.",
    groups: PLUCKED_STRING_GROUPS,
    parameters: PLUCKED_STRING_PARAMS,
    visuals: &[],
};

/// Return the static [`DevicePresentationSpec`] v1 for `manifold/plucked-string`.
pub const fn plucked_string_presentation() -> &'static DevicePresentationSpec {
    &PLUCKED_STRING_PRESENTATION
}

#[cfg(test)]
mod tests {
    use manifold_node::{CustomNodeFactory, ParamRole, ResolvedPresentation};

    use super::*;
    use crate::pack::plucked_string_factory;

    #[test]
    fn plucked_string_presentation_binds_factory_and_poly_voice_roles() {
        let factory = plucked_string_factory();
        let node_spec = factory.spec();
        let pres = plucked_string_presentation();

        assert_eq!(
            pres.resolve_against(node_spec),
            ResolvedPresentation::Validated(pres)
        );
        assert_eq!(pres.parameters.len(), node_spec.parameters.len());

        // poly-voice exposes ONLY 1..=7 as User, marks 0 (freqHz) & 8 (trigger) Internal
        assert_eq!(
            pres.resolve_param_role(0, Some(PLUCKED_STRING_MODE_POLY_VOICE))
                .unwrap()
                .role,
            ParamRole::Internal
        );
        for id in 1..=7 {
            assert_eq!(
                pres.resolve_param_role(id, Some(PLUCKED_STRING_MODE_POLY_VOICE))
                    .unwrap()
                    .role,
                ParamRole::User
            );
        }
        assert_eq!(
            pres.resolve_param_role(8, Some(PLUCKED_STRING_MODE_POLY_VOICE))
                .unwrap()
                .role,
            ParamRole::Internal
        );
    }
}
