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

const SHIMMER_GROUPS: &[PresentationGroupSpec] = &[
    PresentationGroupSpec {
        id: "space",
        label: "Tank & Decay",
        tier: PresentationTier::Primary,
    },
    PresentationGroupSpec {
        id: "bloom",
        label: "Pitch Bloom",
        tier: PresentationTier::Primary,
    },
    PresentationGroupSpec {
        id: "tone",
        label: "Damping & Mix",
        tier: PresentationTier::Secondary,
    },
];

const SHIMMER_PARAMS: &[ParamPresentationSpec] = &[
    ParamPresentationSpec {
        param_id: 0,
        group_id: "space",
        tier: PresentationTier::Primary,
        label: "Size",
        help: "Scales the 8-line FDN tank lengths (0.55x..1.50x) and target decay scaling.",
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
        param_id: 1,
        group_id: "bloom",
        tier: PresentationTier::Primary,
        label: "Pitch",
        help: "Shimmer return pitch shift in semitones (splicer active when |pitch| > 0.01 and feedback > 1e-4).",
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
        param_id: 2,
        group_id: "space",
        tier: PresentationTier::Primary,
        label: "Feedback",
        help: "Controls FDN target decay parameter (0.30 + 13.5 * fb^2 * (0.65 + 0.70 * size), target decay not measured RT60) and shimmer return gain.",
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
        group_id: "tone",
        tier: PresentationTier::Primary,
        label: "Mix",
        help: "Linear dry/wet blend between input and shimmer reverb.",
        unit: "%",
        display_scale: 100.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::new(0.05, 0.01),
        choices: &[],
        widget: WidgetHint::Slider,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 4,
        group_id: "bloom",
        tier: PresentationTier::Secondary,
        label: "Modulation",
        help: "FDN delay sway depth (peak (0.18 + 0.82 * mod) * 1.4 ms; 0.252 ms baseline sway remains at 0%).",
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
        group_id: "tone",
        tier: PresentationTier::Secondary,
        label: "Cutoff",
        help: "In-tank 1-pole lowpass damping cutoff frequency in Hz.",
        unit: "Hz",
        display_scale: 1.0,
        scale: ParamScale::Logarithmic,
        step: ParamStepHint::new(250.0, 25.0),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 6,
        group_id: "space",
        tier: PresentationTier::Secondary,
        label: "Freeze",
        help: "Infinite lossless hold of the shimmer tank (still flushable via CMD_CLEAR_TAIL).",
        unit: "",
        display_scale: 1.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::NONE,
        choices: &[
            ChoiceLabel {
                value: 0,
                label: "Off",
            },
            ChoiceLabel {
                value: 1,
                label: "On",
            },
        ],
        widget: WidgetHint::Toggle,
        role: ParamRole::User,
        mode_roles: &[],
    },
];

/// Static presentation specification v1 for `manifold/shimmer`.
///
/// Calculated decay from `size` and `feedback` is a **target decay parameter**, not a
/// measured RT60 (actual RT60 depends on damping `cutoffHz`, pitch splicer activity, and soft ceiling).
pub const SHIMMER_PRESENTATION: DevicePresentationSpec = DevicePresentationSpec {
    schema_version: PRESENTATION_SCHEMA_VERSION_V1,
    device_type_id: "manifold/shimmer",
    device_version: "0.1.0",
    title: "Shimmer",
    summary: "8-line Jot FDN reverb with waveform-aligned pitch bloom (target decay parameter, not measured RT60).",
    groups: SHIMMER_GROUPS,
    parameters: SHIMMER_PARAMS,
    visuals: &[],
};

/// Return the static [`DevicePresentationSpec`] v1 for `manifold/shimmer`.
pub const fn shimmer_presentation() -> &'static DevicePresentationSpec {
    &SHIMMER_PRESENTATION
}

const MULTIBAND_GROUPS: &[PresentationGroupSpec] = &[
    PresentationGroupSpec {
        id: "crossovers",
        label: "Crossovers",
        tier: PresentationTier::Primary,
    },
    PresentationGroupSpec {
        id: "dynamics",
        label: "OTT Dynamics",
        tier: PresentationTier::Primary,
    },
    PresentationGroupSpec {
        id: "bands",
        label: "Band Gains & Mix",
        tier: PresentationTier::Secondary,
    },
];

const MULTIBAND_PARAMS: &[ParamPresentationSpec] = &[
    ParamPresentationSpec {
        param_id: 0,
        group_id: "crossovers",
        tier: PresentationTier::Primary,
        label: "Low Xover",
        help: "LR4 Low/Mid crossover target in Hz (60..600 Hz; always below High Xover).",
        unit: "Hz",
        display_scale: 1.0,
        scale: ParamScale::Logarithmic,
        step: ParamStepHint::new(10.0, 1.0),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 1,
        group_id: "crossovers",
        tier: PresentationTier::Primary,
        label: "High Xover",
        help: "LR4 Mid/High crossover target in Hz (900..9000 Hz; effective filter clamps at 0.45 * sr when sr < 20 kHz without mutating target).",
        unit: "Hz",
        display_scale: 1.0,
        scale: ParamScale::Logarithmic,
        step: ParamStepHint::new(100.0, 10.0),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 2,
        group_id: "dynamics",
        tier: PresentationTier::Primary,
        label: "Threshold",
        help: "Downward compression threshold in dB (upward OTT threshold sits 14 dB below; deadband in [thresh-14, thresh]).",
        unit: "dB",
        display_scale: 1.0,
        scale: ParamScale::Linear,
        step: ParamStepHint::new(1.0, 0.2),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 3,
        group_id: "dynamics",
        tier: PresentationTier::Primary,
        label: "Down Ratio",
        help: "Downward compression ratio above Threshold (meter reports negative dB).",
        unit: ":1",
        display_scale: 1.0,
        scale: ParamScale::Logarithmic,
        step: ParamStepHint::new(0.5, 0.1),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 4,
        group_id: "dynamics",
        tier: PresentationTier::Primary,
        label: "Up Depth",
        help: "OTT upward expansion depth below Threshold-14 dB and above -62 dB floor (meter reports positive dB up to +18 dB).",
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
        group_id: "dynamics",
        tier: PresentationTier::Secondary,
        label: "Attack",
        help: "Per-band envelope attack time in milliseconds.",
        unit: "ms",
        display_scale: 1.0,
        scale: ParamScale::Logarithmic,
        step: ParamStepHint::new(2.0, 0.25),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 6,
        group_id: "dynamics",
        tier: PresentationTier::Secondary,
        label: "Release",
        help: "Per-band envelope release time in milliseconds.",
        unit: "ms",
        display_scale: 1.0,
        scale: ParamScale::Logarithmic,
        step: ParamStepHint::new(10.0, 1.0),
        choices: &[],
        widget: WidgetHint::Knob,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 7,
        group_id: "bands",
        tier: PresentationTier::Secondary,
        label: "Low Gain",
        help: "Post-dynamics makeup gain for the Low band in dB.",
        unit: "dB",
        display_scale: 1.0,
        scale: ParamScale::SymmetricCentered { center: 0.0 },
        step: ParamStepHint::new(1.0, 0.1),
        choices: &[],
        widget: WidgetHint::Slider,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 8,
        group_id: "bands",
        tier: PresentationTier::Secondary,
        label: "Mid Gain",
        help: "Post-dynamics makeup gain for the Mid band in dB.",
        unit: "dB",
        display_scale: 1.0,
        scale: ParamScale::SymmetricCentered { center: 0.0 },
        step: ParamStepHint::new(1.0, 0.1),
        choices: &[],
        widget: WidgetHint::Slider,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 9,
        group_id: "bands",
        tier: PresentationTier::Secondary,
        label: "High Gain",
        help: "Post-dynamics makeup gain for the High band in dB.",
        unit: "dB",
        display_scale: 1.0,
        scale: ParamScale::SymmetricCentered { center: 0.0 },
        step: ParamStepHint::new(1.0, 0.1),
        choices: &[],
        widget: WidgetHint::Slider,
        role: ParamRole::User,
        mode_roles: &[],
    },
    ParamPresentationSpec {
        param_id: 10,
        group_id: "bands",
        tier: PresentationTier::Primary,
        label: "Mix",
        help: "Per-band phase-coherent wet/dry blend (0% bypass zeroes all 3 GR meter bands).",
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

/// Static presentation specification v1 for `manifold/multiband-dynamics`.
///
/// Meter bands `0..3` (`Low`, `Mid`, `High`) report signed bipolar dB (negative downward
/// compression, positive upward expansion, `0.0` in deadband/bypass); `band >= 3` returns `None`.
pub const MULTIBAND_DYNAMICS_PRESENTATION: DevicePresentationSpec = DevicePresentationSpec {
    schema_version: PRESENTATION_SCHEMA_VERSION_V1,
    device_type_id: "manifold/multiband-dynamics",
    device_version: "0.1.0",
    title: "Multiband Dynamics (OTT)",
    summary: "3-band phase-coherent LR4 upward/downward dynamics processor with signed bipolar per-band GR meters.",
    groups: MULTIBAND_GROUPS,
    parameters: MULTIBAND_PARAMS,
    visuals: &[],
};

/// Return the static [`DevicePresentationSpec`] v1 for `manifold/multiband-dynamics`.
pub const fn multiband_dynamics_presentation() -> &'static DevicePresentationSpec {
    &MULTIBAND_DYNAMICS_PRESENTATION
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
