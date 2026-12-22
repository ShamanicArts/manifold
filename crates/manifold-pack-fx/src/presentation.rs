//! Static, GUI-free [`DevicePresentationSpec`] v1 providers for `manifold-pack-fx`.
//!
//! Authoritative parameter ranges, defaults, and discrete flags remain in
//! `crate::pack::wavefolder_factory().spec()`. Zero new ABI or widget types.

use manifold_node::presentation::{
    ChoiceLabel, DevicePresentationSpec, PRESENTATION_SCHEMA_VERSION_V1, ParamPresentationSpec,
    ParamRole, ParamScale, ParamStepHint, PresentationGroupSpec, PresentationTier, WidgetHint,
};

const WAVEFOLDER_GROUPS: &[PresentationGroupSpec] = &[
    PresentationGroupSpec {
        id: "fold",
        label: "Fold Stage",
        tier: PresentationTier::Primary,
    },
    PresentationGroupSpec {
        id: "tone",
        label: "Tone & Mix",
        tier: PresentationTier::Secondary,
    },
];

const TOPOLOGY_CHOICES: &[ChoiceLabel] = &[
    ChoiceLabel {
        value: 0,
        label: "Buchla",
    },
    ChoiceLabel {
        value: 1,
        label: "Serge",
    },
    ChoiceLabel {
        value: 2,
        label: "Chebyshev",
    },
    ChoiceLabel {
        value: 3,
        label: "Asymmetric",
    },
];

const WAVEFOLDER_PARAMS: &[ParamPresentationSpec] = &[
    ParamPresentationSpec {
        param_id: 0,
        group_id: "fold",
        tier: PresentationTier::Primary,
        label: "Topology",
        help: "Wavefolding nonlinearity topology (Buchla, Serge, Chebyshev, or Asymmetric).",
        unit: "",
        display_scale: 1.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::NONE,
        choices: TOPOLOGY_CHOICES,
        widget: WidgetHint::SegmentedChoice,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 1,
        group_id: "fold",
        tier: PresentationTier::Primary,
        label: "Folds",
        help: "Continuous wavefolding drive intensity.",
        unit: "x",
        display_scale: 1.0,
        scale: ParamScale::Logarithmic,
        step: ParamStepHint::new(0.25, 0.05),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 2,
        group_id: "fold",
        tier: PresentationTier::Primary,
        label: "Symmetry",
        help: "Pre-fold DC offset sweeping between odd-only (0) and even+odd harmonics.",
        unit: "%",
        display_scale: 100.0,
        scale: ParamScale::SymmetricCentered { center: 0.0 },
        step: ParamStepHint::new(0.05, 0.005),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 3,
        group_id: "tone",
        tier: PresentationTier::Secondary,
        label: "Damp",
        help: "Post-fold TPT lowpass tone damping cutoff frequency in Hz.",
        unit: "Hz",
        display_scale: 1.0,
        scale: ParamScale::Logarithmic,
        step: ParamStepHint::new(500.0, 50.0),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 4,
        group_id: "tone",
        tier: PresentationTier::Primary,
        label: "Mix",
        help: "Linear dry/wet blend between input and folded signal.",
        unit: "%",
        display_scale: 100.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::new(0.05, 0.01),
        choices: &[],
        widget: WidgetHint::Slider,
        role: ParamRole::User,
        mode_roles: &[],
    },
];

/// Static presentation specification v1 for `manifold/wavefolder`.
///
/// Consumers rendering an analytical static transfer curve may pair this spec with
/// `crate::wavefolder::sample_static_transfer_curve` (ignoring ADAA, oversampling,
/// DC blocker, smoothing, and damping).
pub const WAVEFOLDER_PRESENTATION: DevicePresentationSpec = DevicePresentationSpec {
    schema_version: PRESENTATION_SCHEMA_VERSION_V1,
    device_type_id: "manifold/wavefolder",
    device_version: "0.1.0",
    title: "Wavefolder",
    summary: "West-Coast multi-stage wavefolder with Buchla, Serge, Chebyshev, and Asymmetric topologies.",
    groups: WAVEFOLDER_GROUPS,
    parameters: WAVEFOLDER_PARAMS,
    visuals: &[],
};

/// Return the static [`DevicePresentationSpec`] v1 for `manifold/wavefolder`.
pub const fn wavefolder_presentation() -> &'static DevicePresentationSpec {
    &WAVEFOLDER_PRESENTATION
}

#[cfg(test)]
mod tests {
    use manifold_node::{CustomNodeFactory, ResolvedPresentation};

    use super::*;
    use crate::pack::wavefolder_factory;

    #[test]
    fn wavefolder_presentation_binds_exact_factory_descriptor() {
        let factory = wavefolder_factory();
        let node_spec = factory.spec();
        let pres = wavefolder_presentation();
        assert_eq!(
            pres.resolve_against(node_spec),
            ResolvedPresentation::Validated(pres)
        );
        assert_eq!(pres.parameters.len(), node_spec.parameters.len());
    }
}
