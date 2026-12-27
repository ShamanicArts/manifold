//! Static, GUI-free [`DevicePresentationSpec`] v1 providers for `manifold-pack-spectral`.
//!
//! Authoritative parameter ranges, defaults, and discrete flags remain in
//! `crate::pack::granulator_factory().spec()`. Host-owned adapter state
//! (`rootKey`, MIDI note ownership, automation, project state) stays strictly
//! outside these presentation specs.

use manifold_node::presentation::{
    BufferCoordSpace, ChoiceLabel, DevicePresentationSpec, PRESENTATION_SCHEMA_VERSION_V1,
    ParamModeRole, ParamPresentationSpec, ParamRole, ParamScale, ParamStepHint,
    PresentationGroupSpec, PresentationTier, VisualHintSpec, WidgetHint,
};

use crate::granulator::MAX_GRAINS;

/// Operating-mode identifier for preloaded source-only granular voices
/// (`Granulator::new_source_only` / `Granulator::new_source_only_unloaded`).
pub const GRANULATOR_MODE_SOURCE_ONLY: &str = "source-only";

/// Symmetric spray half-width fraction matching `Granulator::spawn_grain`
/// (`spray_range = spray * 0.2 * (region_len - 1)`).
pub const GRANULATOR_SPRAY_SPAN_FRACTION: f32 = 0.2;

const GRANULATOR_GROUPS: &[PresentationGroupSpec] = &[
    PresentationGroupSpec {
        id: "cloud",
        label: "Cloud",
        tier: PresentationTier::Primary,
    },
    PresentationGroupSpec {
        id: "crop",
        label: "Crop & Position",
        tier: PresentationTier::Primary,
    },
    PresentationGroupSpec {
        id: "shape",
        label: "Window & Mix",
        tier: PresentationTier::Secondary,
    },
];

const FREEZE_CHOICES: &[ChoiceLabel] = &[
    ChoiceLabel {
        value: 0,
        label: "Capture",
    },
    ChoiceLabel {
        value: 1,
        label: "Freeze",
    },
];

const ENVELOPE_CHOICES: &[ChoiceLabel] = &[
    ChoiceLabel {
        value: 0,
        label: "Hann",
    },
    ChoiceLabel {
        value: 1,
        label: "Triangle",
    },
    ChoiceLabel {
        value: 2,
        label: "Blackman",
    },
    ChoiceLabel {
        value: 3,
        label: "Tukey",
    },
    ChoiceLabel {
        value: 4,
        label: "Rectangle",
    },
];

const ENABLED_CHOICES: &[ChoiceLabel] = &[
    ChoiceLabel {
        value: 0,
        label: "Off",
    },
    ChoiceLabel {
        value: 1,
        label: "On",
    },
];

const WET_MIX_MODE_ROLES: &[ParamModeRole] = &[ParamModeRole {
    mode: GRANULATOR_MODE_SOURCE_ONLY,
    role: ParamRole::Internal,
    reason: "source-only voice has silent dry input; keep wetMix internal at 1.0 while preserving stored inputs",
}];

const FREEZE_MODE_ROLES: &[ParamModeRole] = &[ParamModeRole {
    mode: GRANULATOR_MODE_SOURCE_ONLY,
    role: ParamRole::UnsupportedInMode,
    reason: "DSP no-op when a preloaded source is installed; omit from source-only controls while preserving stored value",
}];

const ENABLED_MODE_ROLES: &[ParamModeRole] = &[ParamModeRole {
    mode: GRANULATOR_MODE_SOURCE_ONLY,
    role: ParamRole::Internal,
    reason: "active in DSP (< 0.5 silences output and clears grains); host voice/slot gating manages enabled internally",
}];

const REGION_BOUND_MODE_ROLES: &[ParamModeRole] = &[ParamModeRole {
    mode: GRANULATOR_MODE_SOURCE_ONLY,
    role: ParamRole::User,
    reason: "defines the active half-open crop [start, end) in full supplied-buffer coordinates",
}];

const TRIGGER_MODE_CHOICES: &[ChoiceLabel] = &[
    ChoiceLabel {
        value: 0,
        label: "Auto",
    },
    ChoiceLabel {
        value: 1,
        label: "Density",
    },
    ChoiceLabel {
        value: 2,
        label: "External",
    },
    ChoiceLabel {
        value: 3,
        label: "Both",
    },
];

const GRANULATOR_PARAMS: &[ParamPresentationSpec] = &[
    ParamPresentationSpec {
        param_id: 0,
        group_id: "cloud",
        tier: PresentationTier::Primary,
        label: "Grain Size",
        help: "Duration of each grain in milliseconds (minimum 4 samples in DSP).",
        unit: "ms",
        display_scale: 1.0,
        scale: ParamScale::Logarithmic,
        step: ParamStepHint::new(5.0, 0.5),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 1,
        group_id: "cloud",
        tier: PresentationTier::Primary,
        label: "Density",
        help: "Grain spawn rate in grains per second.",
        unit: "grains/s",
        display_scale: 1.0,
        scale: ParamScale::Logarithmic,
        step: ParamStepHint::new(2.0, 0.25),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 2,
        group_id: "crop",
        tier: PresentationTier::Primary,
        label: "Position",
        help: "Normalized scan center within the active crop (first + position * (region_len - 1)).",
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
        param_id: 3,
        group_id: "cloud",
        tier: PresentationTier::Primary,
        label: "Pitch",
        help: "Grain playback pitch transposition in semitones.",
        unit: "st",
        display_scale: 1.0,
        scale: ParamScale::SymmetricCentered { center: 0.0 },
        step: ParamStepHint::new(1.0, 0.05),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 4,
        group_id: "cloud",
        tier: PresentationTier::Primary,
        label: "Spray",
        help: "Random position scatter around Position (half-width = 0.2 * spray * (region_len - 1)).",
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
        group_id: "shape",
        tier: PresentationTier::Secondary,
        label: "Wet Mix",
        help: "Linear dry/wet balance between live input and granular cloud.",
        unit: "%",
        display_scale: 100.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::new(0.05, 0.01),
        choices: &[],
        widget: WidgetHint::Slider,
        role: ParamRole::User,
        mode_roles: WET_MIX_MODE_ROLES,
    },
    ParamPresentationSpec {
        param_id: 6,
        group_id: "cloud",
        tier: PresentationTier::Primary,
        label: "Freeze",
        help: "Hold the live capture ring without writing new incoming audio.",
        unit: "",
        display_scale: 1.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::NONE,
        choices: FREEZE_CHOICES,
        widget: WidgetHint::Toggle,
        role: ParamRole::User,
        mode_roles: FREEZE_MODE_ROLES,
    },
    ParamPresentationSpec {
        param_id: 7,
        group_id: "shape",
        tier: PresentationTier::Secondary,
        label: "Envelope",
        help: "Grain amplitude window shape.",
        unit: "",
        display_scale: 1.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::NONE,
        choices: ENVELOPE_CHOICES,
        widget: WidgetHint::SegmentedChoice,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 8,
        group_id: "shape",
        tier: PresentationTier::Secondary,
        label: "Enabled",
        help: "Enable or silence grain generation and clear active grains when off.",
        unit: "",
        display_scale: 1.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::NONE,
        choices: ENABLED_CHOICES,
        widget: WidgetHint::Toggle,
        role: ParamRole::User,
        mode_roles: ENABLED_MODE_ROLES,
    },
    ParamPresentationSpec {
        param_id: 9,
        group_id: "crop",
        tier: PresentationTier::Primary,
        label: "Region Start",
        help: "Start of the half-open preloaded source crop in full supplied-buffer coordinates.",
        unit: "%",
        display_scale: 100.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::new(0.02, 0.002),
        choices: &[],
        widget: WidgetHint::RegionBound,
        role: ParamRole::UnsupportedInMode,
        mode_roles: REGION_BOUND_MODE_ROLES,
    },
    ParamPresentationSpec {
        param_id: 10,
        group_id: "crop",
        tier: PresentationTier::Primary,
        label: "Region End",
        help: "End of the half-open preloaded source crop in full supplied-buffer coordinates.",
        unit: "%",
        display_scale: 100.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::new(0.02, 0.002),
        choices: &[],
        widget: WidgetHint::RegionBound,
        role: ParamRole::UnsupportedInMode,
        mode_roles: REGION_BOUND_MODE_ROLES,
    },
    ParamPresentationSpec {
        param_id: 11,
        group_id: "cloud",
        tier: PresentationTier::Advanced,
        label: "Trigger Mode",
        help: "Grain scheduling source: Auto (external trigger CV when patched, else density), Density, External, or Both.",
        unit: "",
        display_scale: 1.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::NONE,
        choices: TRIGGER_MODE_CHOICES,
        widget: WidgetHint::SegmentedChoice,
        role: ParamRole::User,
        mode_roles: &[],
    },
];

const GRANULATOR_VISUALS: &[VisualHintSpec] = &[VisualHintSpec::GranularCloud {
    id: "cloud-view",
    group_id: "crop",
    tier: PresentationTier::Primary,
    label: "Grain Cloud",
    help: "Bounded grain cloud overlay in full supplied-buffer coordinates (i / N), max 64 snapshots, recommended 30 Hz.",
    coord_space: BufferCoordSpace::FullSuppliedBuffer,
    max_snapshots: MAX_GRAINS as u16,
    recommended_hz: 30,
    spray_span_fraction: GRANULATOR_SPRAY_SPAN_FRACTION,
    position_param_id: 2,
    spray_param_id: 4,
    region_start_param_id: 9,
    region_end_param_id: 10,
}];

/// Static presentation specification v1 for `manifold/granulator`.
pub const GRANULATOR_PRESENTATION: DevicePresentationSpec = DevicePresentationSpec {
    schema_version: PRESENTATION_SCHEMA_VERSION_V1,
    device_type_id: "manifold/granulator",
    device_version: "0.1.0",
    title: "Granulator",
    summary: "Overlap-add stereo granular engine operating on a live capture ring or a shared preloaded PCM source.",
    groups: GRANULATOR_GROUPS,
    parameters: GRANULATOR_PARAMS,
    visuals: GRANULATOR_VISUALS,
};

/// Return the static [`DevicePresentationSpec`] v1 for `manifold/granulator`.
pub const fn granulator_presentation() -> &'static DevicePresentationSpec {
    &GRANULATOR_PRESENTATION
}

#[cfg(test)]
mod tests {
    use manifold_node::{CustomNodeFactory, ParamRole, ResolvedPresentation};

    use super::*;
    use crate::pack::granulator_factory;

    #[test]
    fn granulator_presentation_binds_exact_factory_descriptor() {
        let factory = granulator_factory();
        let node_spec = factory.spec();
        let pres = granulator_presentation();

        assert_eq!(
            pres.resolve_against(node_spec),
            ResolvedPresentation::Validated(pres)
        );
        assert_eq!(pres.parameters.len(), node_spec.parameters.len());

        // Default (live capture FX) roles
        assert_eq!(
            pres.resolve_param_role(6, None).unwrap().role,
            ParamRole::User
        );
        assert_eq!(
            pres.resolve_param_role(9, None).unwrap().role,
            ParamRole::UnsupportedInMode
        );
        assert_eq!(
            pres.resolve_param_role(10, None).unwrap().role,
            ParamRole::UnsupportedInMode
        );

        // Source-only mode roles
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

        // Unknown mode falls back cleanly to base role
        let unknown = pres.resolve_param_role(6, Some("unknown-mode")).unwrap();
        assert_eq!(unknown.role, ParamRole::User);
        assert!(!unknown.matched_mode);
    }
}
