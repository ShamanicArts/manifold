//! Additive, standalone, GUI-free device presentation hints (`DevicePresentationSpec` v1).
//!
//! This module describes optional human-facing grouping, accessibility labels/help,
//! display units/scaling, precision gesture step hints (in **raw factory parameter units**),
//! discrete choice labels, operating-mode applicability, and bounded visualization hints
//! for [`CustomNodeSpec`] devices.
//!
//! # Architectural Boundaries
//! - **Authoritative DSP bounds and defaults stay in [`CustomParamSpec`].** This module
//!   never duplicates `min`, `max`, or `default` values.
//! - **Zero GUI/renderer coupling:** contains plain static Rust data and `serde_json`
//!   serialization/parsing only — no egui, Rune, WebView, or theme types.
//! - **Zero ABI/graph/state impact:** optional static metadata beside existing specs;
//!   adds no fields to [`CustomParamSpec`] and no methods to [`crate::CustomNodeFactory`].
//! - **No host/project state:** adapter `rootKey`, note ownership, automation lanes,
//!   and saved project state remain strictly outside this specification.

use std::collections::{BTreeMap, HashSet};

use serde_json::{Value, json};

use crate::custom_node::{CustomNodeSpec, CustomParamSpec};

/// Current supported `DevicePresentationSpec` schema version.
pub const PRESENTATION_SCHEMA_VERSION_V1: u32 = 1;

/// Unit convention identifier recorded in serialized fixtures to make clear that
/// `step.coarse` and `step.fine` are always expressed in raw factory DSP units.
pub const STEP_UNITS_RAW_FACTORY: &str = "raw_factory";

/// Host visibility/density tier (maps cleanly to compact / standard / expanded host policies).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PresentationTier {
    Primary,
    Secondary,
    Advanced,
}

impl PresentationTier {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Secondary => "secondary",
            Self::Advanced => "advanced",
        }
    }

    pub fn from_str_opt(value: &str) -> Option<Self> {
        match value {
            "primary" => Some(Self::Primary),
            "secondary" => Some(Self::Secondary),
            "advanced" => Some(Self::Advanced),
            _ => None,
        }
    }
}

/// Logical parameter group within a device presentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresentationGroupSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub tier: PresentationTier,
}

impl PresentationGroupSpec {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "label": self.label,
            "tier": self.tier.as_str(),
        })
    }
}

/// Recommended control taper/mapping between normalized gesture travel and raw DSP value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamScale {
    Linear,
    Logarithmic,
    /// Bipolar or center-detented scale around `center` (in raw factory DSP units).
    SymmetricCentered {
        center: f32,
    },
}

impl ParamScale {
    /// Map a physical value in raw factory units to normalized `[0.0, 1.0]`.
    ///
    /// Returns `None` for non-finite inputs, reversed/degenerate domains (`!(max > min)`),
    /// `Logarithmic` with `min <= 0.0`, or `SymmetricCentered` with non-finite/out-of-range
    /// `center`. Out-of-range finite `value` clamps to `[min, max]` with exact endpoints.
    pub fn value_to_norm(self, value: f64, min: f64, max: f64) -> Option<f64> {
        if !value.is_finite() || !min.is_finite() || !max.is_finite() || max <= min {
            return None;
        }
        let clamped = value.clamp(min, max);
        match self {
            Self::Linear => {
                if clamped <= min {
                    Some(0.0)
                } else if clamped >= max {
                    Some(1.0)
                } else {
                    Some(((clamped - min) / (max - min)).clamp(0.0, 1.0))
                }
            }
            Self::Logarithmic => {
                if min <= 0.0 {
                    return None;
                }
                if clamped <= min {
                    Some(0.0)
                } else if clamped >= max {
                    Some(1.0)
                } else {
                    Some(((clamped / min).ln() / (max / min).ln()).clamp(0.0, 1.0))
                }
            }
            Self::SymmetricCentered { center } => {
                let c = f64::from(center);
                if !c.is_finite() || c < min || c > max {
                    return None;
                }
                if clamped <= min {
                    Some(0.0)
                } else if clamped >= max {
                    Some(1.0)
                } else if c <= min || c >= max {
                    Some(((clamped - min) / (max - min)).clamp(0.0, 1.0))
                } else if clamped == c {
                    Some(0.5)
                } else if clamped < c {
                    Some((0.5 * (clamped - min) / (c - min)).clamp(0.0, 0.5))
                } else {
                    Some((0.5 + 0.5 * (clamped - c) / (max - c)).clamp(0.5, 1.0))
                }
            }
        }
    }

    /// Map normalized `[0.0, 1.0]` back to a physical value in raw factory units.
    ///
    /// Exact inverse of [`Self::value_to_norm`], returning `None` on non-finite inputs
    /// or invalid domains and guaranteeing exact endpoints (`0.0 -> min`, `1.0 -> max`,
    /// and `0.5 -> center` for interior `SymmetricCentered`).
    pub fn norm_to_value(self, norm: f64, min: f64, max: f64) -> Option<f64> {
        if !norm.is_finite() || !min.is_finite() || !max.is_finite() || max <= min {
            return None;
        }
        let k = norm.clamp(0.0, 1.0);
        match self {
            Self::Linear => {
                if k == 0.0 {
                    Some(min)
                } else if k == 1.0 {
                    Some(max)
                } else {
                    Some((min + k * (max - min)).clamp(min, max))
                }
            }
            Self::Logarithmic => {
                if min <= 0.0 {
                    return None;
                }
                if k == 0.0 {
                    Some(min)
                } else if k == 1.0 {
                    Some(max)
                } else {
                    Some((min * (max / min).powf(k)).clamp(min, max))
                }
            }
            Self::SymmetricCentered { center } => {
                let c = f64::from(center);
                if !c.is_finite() || c < min || c > max {
                    return None;
                }
                if k == 0.0 {
                    Some(min)
                } else if k == 1.0 {
                    Some(max)
                } else if c <= min || c >= max {
                    Some((min + k * (max - min)).clamp(min, max))
                } else if k == 0.5 {
                    Some(c)
                } else if k < 0.5 {
                    Some((min + (k * 2.0) * (c - min)).clamp(min, c))
                } else {
                    Some((c + ((k - 0.5) * 2.0) * (max - c)).clamp(c, max))
                }
            }
        }
    }

    pub fn to_json(&self) -> Value {
        match *self {
            Self::Linear => json!({ "kind": "linear" }),
            Self::Logarithmic => json!({ "kind": "logarithmic" }),
            Self::SymmetricCentered { center } => json!({
                "kind": "symmetric_centered",
                "center": crate::custom_node::decimal_f64(center),
            }),
        }
    }
}

/// Optional coarse and fine step increments in **raw factory parameter units**.
///
/// For normalized `[0.0, 1.0]` parameters displayed as percentages (`display_scale = 100.0`,
/// `unit = "%"`), steps remain in `[0.0, 1.0]` raw units (e.g., `coarse = Some(0.05)` means
/// `5%` at the formatting/parsing boundary, `fine = Some(0.005)` means `0.5%`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ParamStepHint {
    pub coarse: Option<f32>,
    pub fine: Option<f32>,
}

impl ParamStepHint {
    pub const NONE: Self = Self {
        coarse: None,
        fine: None,
    };

    pub const fn new(coarse: f32, fine: f32) -> Self {
        Self {
            coarse: Some(coarse),
            fine: Some(fine),
        }
    }

    /// Advance `current` by `delta_steps` strictly in **raw factory parameter units**.
    ///
    /// - When `discrete == true`, steps by integer `1.0` and snaps to `[min, max]` integer bounds
    ///   (choice/toggle/enum indices ignore continuous `coarse`/`fine` fractions).
    /// - When `discrete == false`, uses `self.fine` (when `fine == true`) or `self.coarse`,
    ///   falling back to `(max - min) / 1000.0` (fine) or `(max - min) / 100.0` (coarse) when
    ///   unset, and returning `None` if an explicit hint is non-finite or `<= 0.0`.
    pub fn apply_step(
        self,
        current: f64,
        delta_steps: i32,
        fine: bool,
        min: f64,
        max: f64,
        discrete: bool,
    ) -> Option<f64> {
        if !current.is_finite() || !min.is_finite() || !max.is_finite() || min > max {
            return None;
        }
        if discrete {
            let lo = min.ceil();
            let hi = max.floor();
            let stepped = current.round() + f64::from(delta_steps);
            return if lo <= hi {
                Some(stepped.clamp(lo, hi))
            } else {
                Some(stepped.clamp(min, max))
            };
        }
        if max == min {
            return Some(min);
        }
        let explicit = if fine { self.fine } else { self.coarse };
        let inc = match explicit {
            Some(v) => {
                let inc = f64::from(v);
                if !inc.is_finite() || inc <= 0.0 {
                    return None;
                }
                inc
            }
            None => {
                let div = if fine { 1000.0 } else { 100.0 };
                (max - min) / div
            }
        };
        Some((current + f64::from(delta_steps) * inc).clamp(min, max))
    }

    pub fn to_json(&self) -> Value {
        json!({
            "units": STEP_UNITS_RAW_FACTORY,
            "coarse": self.coarse.map(crate::custom_node::decimal_f64),
            "fine": self.fine.map(crate::custom_node::decimal_f64),
        })
    }
}

/// Fixed lower frequency bound (Hz) for `manifold/eq8`'s 64-bin log response grid.
pub const EQ8_FIXED_MIN_HZ: f64 = 20.0;
/// Fixed upper frequency bound (Hz) for `manifold/eq8`'s 64-bin log response grid.
pub const EQ8_FIXED_MAX_HZ: f64 = 20_000.0;

/// Compute the fixed log-spaced frequency (Hz) for bin `bin` in `0..bins` over `[min_hz, max_hz]`.
///
/// Coordinates depend strictly on `(bin, bins, min_hz, max_hz)` and are intentionally decoupled
/// from host sample-rate Nyquist availability (check [`is_bin_below_nyquist`] separately).
/// Returns `None` for out-of-range `bin`, `bins == 0`, non-finite bounds, `min_hz <= 0.0`,
/// or reversed/degenerate `!(max_hz > min_hz)`.
pub fn log_freq_bin_hz(bin: usize, bins: usize, min_hz: f64, max_hz: f64) -> Option<f64> {
    if bins == 0
        || bin >= bins
        || !min_hz.is_finite()
        || !max_hz.is_finite()
        || min_hz <= 0.0
        || max_hz <= min_hz
    {
        return None;
    }
    if bins == 1 || bin == 0 {
        return Some(min_hz);
    }
    if bin == bins - 1 {
        return Some(max_hz);
    }
    let t = bin as f64 / (bins - 1) as f64;
    Some(min_hz * (max_hz / min_hz).powf(t))
}

/// Map a positive frequency `hz` onto normalized `[0.0, 1.0]` along a log frequency axis `[min_hz, max_hz]`.
pub fn freq_hz_to_log_norm(hz: f64, min_hz: f64, max_hz: f64) -> Option<f64> {
    if !hz.is_finite() || hz <= 0.0 {
        return None;
    }
    ParamScale::Logarithmic.value_to_norm(hz, min_hz, max_hz)
}

/// Returns `true` iff `bin_hz` lies strictly below Nyquist (`sample_rate_hz * 0.5`) with finite
/// positive inputs, matching `Eq8::response_db_at` availability.
pub fn is_bin_below_nyquist(bin_hz: f64, sample_rate_hz: f64) -> bool {
    bin_hz.is_finite()
        && sample_rate_hz.is_finite()
        && bin_hz > 0.0
        && sample_rate_hz > 0.0
        && bin_hz < sample_rate_hz * 0.5
}

/// Accessible label for one integer value of a discrete [`CustomParamSpec`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChoiceLabel {
    pub value: i32,
    pub label: &'static str,
}

impl ChoiceLabel {
    pub fn to_json(&self) -> Value {
        json!({
            "value": self.value,
            "label": self.label,
        })
    }
}

/// Preferred semantic control hint (renderers remain free to substitute native equivalents
/// and must fall back to a generic slider/toggle on unrecognized hints).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WidgetHint {
    Slider,
    Knob,
    Toggle,
    SegmentedChoice,
    /// Endpoint of a normalized crop/region bracket pair (e.g., `regionStart` / `regionEnd`).
    RegionBound,
    Hidden,
}

impl WidgetHint {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Slider => "slider",
            Self::Knob => "knob",
            Self::Toggle => "toggle",
            Self::SegmentedChoice => "segmented_choice",
            Self::RegionBound => "region_bound",
            Self::Hidden => "hidden",
        }
    }

    pub fn from_str_opt(value: &str) -> Option<Self> {
        match value {
            "slider" => Some(Self::Slider),
            "knob" => Some(Self::Knob),
            "toggle" => Some(Self::Toggle),
            "segmented_choice" => Some(Self::SegmentedChoice),
            "region_bound" => Some(Self::RegionBound),
            "hidden" => Some(Self::Hidden),
            _ => None,
        }
    }
}

/// Control role / applicability for a parameter in a given operating mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParamRole {
    /// Normal user-editable control.
    User,
    /// Active in DSP, but owned/managed by the host or instrument wrapper rather than
    /// exposed as a primary user control (stored values should still be preserved).
    Internal,
    /// DSP no-op / inactive in this operating mode; omit from user controls while
    /// preserving any stored project parameter value.
    UnsupportedInMode,
}

impl ParamRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Internal => "internal",
            Self::UnsupportedInMode => "unsupported_in_mode",
        }
    }

    pub fn from_str_opt(value: &str) -> Option<Self> {
        match value {
            "user" => Some(Self::User),
            "internal" => Some(Self::Internal),
            "unsupported_in_mode" => Some(Self::UnsupportedInMode),
            _ => None,
        }
    }
}

/// Mode-specific override for [`ParamPresentationSpec::role`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParamModeRole {
    pub mode: &'static str,
    pub role: ParamRole,
    pub reason: &'static str,
}

impl ParamModeRole {
    pub fn to_json(&self) -> Value {
        json!({
            "mode": self.mode,
            "role": self.role.as_str(),
            "reason": self.reason,
        })
    }
}

/// Result of resolving a parameter's role for a requested operating mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedParamRole {
    pub role: ParamRole,
    /// `true` when an explicit mode override matched `mode`; `false` when the base role
    /// was used (either `mode == None` or an unrecognized mode fell back cleanly).
    pub matched_mode: bool,
    pub reason: Option<&'static str>,
}

/// Static presentation metadata for one numeric parameter on a [`CustomNodeSpec`].
///
/// Authoritative `min`, `max`, `default`, and `discrete` live solely in [`CustomParamSpec`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamPresentationSpec {
    pub param_id: u32,
    pub group_id: &'static str,
    pub tier: PresentationTier,
    pub label: &'static str,
    pub help: &'static str,
    /// Display unit string (e.g., `"ms"`, `"grains/s"`, `"st"`, `"%"`, `""`).
    pub unit: &'static str,
    /// Display-only formatting/parsing multiplier applied at the UI boundary (e.g., `100.0`
    /// to format `[0.0, 1.0]` as `0..100%`, `1.0` for raw units). Raw parameter values and
    /// [`ParamStepHint`] increments are NEVER pre-multiplied by `display_scale`.
    pub display_scale: f32,
    pub scale: ParamScale,
    pub step: ParamStepHint,
    pub choices: &'static [ChoiceLabel],
    pub widget: WidgetHint,
    pub role: ParamRole,
    pub mode_roles: &'static [ParamModeRole],
}

impl ParamPresentationSpec {
    /// Resolve this parameter's role for `mode`, falling back cleanly to `self.role`
    /// when `mode` is `None` or unrecognized.
    pub fn resolve_role_for_mode(&self, mode: Option<&str>) -> ResolvedParamRole {
        if let Some(requested) = mode
            && let Some(entry) = self.mode_roles.iter().find(|m| m.mode == requested)
        {
            return ResolvedParamRole {
                role: entry.role,
                matched_mode: true,
                reason: Some(entry.reason),
            };
        }
        ResolvedParamRole {
            role: self.role,
            matched_mode: false,
            reason: None,
        }
    }

    /// Convenience wrapper returning only the effective [`ParamRole`] for `mode`.
    pub fn role_for_mode(&self, mode: Option<&str>) -> ParamRole {
        self.resolve_role_for_mode(mode).role
    }

    pub fn to_json(&self) -> Value {
        json!({
            "param_id": self.param_id,
            "group_id": self.group_id,
            "tier": self.tier.as_str(),
            "label": self.label,
            "help": self.help,
            "unit": self.unit,
            "display_scale": crate::custom_node::decimal_f64(self.display_scale),
            "scale": self.scale.to_json(),
            "step": self.step.to_json(),
            "choices": self.choices.iter().map(ChoiceLabel::to_json).collect::<Vec<_>>(),
            "widget": self.widget.as_str(),
            "role": self.role.as_str(),
            "mode_roles": self.mode_roles.iter().map(ParamModeRole::to_json).collect::<Vec<_>>(),
        })
    }
}

/// Coordinate space used by a bounded buffer visualization hint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BufferCoordSpace {
    /// Normalized `i / N` over the entire PCM buffer supplied to the kernel (`[0, N)`),
    /// never re-normalized to an inner crop window.
    FullSuppliedBuffer,
}

impl BufferCoordSpace {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FullSuppliedBuffer => "full_supplied_buffer",
        }
    }

    pub fn from_str_opt(value: &str) -> Option<Self> {
        match value {
            "full_supplied_buffer" => Some(Self::FullSuppliedBuffer),
            _ => None,
        }
    }
}

/// Optional bounded visualization hint for native renderers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VisualHintSpec {
    /// Granular cloud & crop overlay driven by bounded grain snapshots (`i / N` over the
    /// full supplied buffer).
    ///
    /// Scan geometry in supplied-buffer frames for an active half-open crop `[first, end)`
    /// with `region_len = end - first`:
    /// - scan center: `first + position * (region_len - 1)`
    /// - symmetric spray half-width: `spray_span_fraction * spray * (region_len - 1)`
    ///   (for `manifold/granulator`, `spray_span_fraction = 0.2`)
    GranularCloud {
        id: &'static str,
        group_id: &'static str,
        tier: PresentationTier,
        label: &'static str,
        help: &'static str,
        coord_space: BufferCoordSpace,
        max_snapshots: u16,
        recommended_hz: u16,
        /// Fraction of `(region_len - 1)` used as symmetric spray half-width at `spray = 1.0`.
        spray_span_fraction: f32,
        position_param_id: u32,
        spray_param_id: u32,
        region_start_param_id: u32,
        region_end_param_id: u32,
    },
}

impl VisualHintSpec {
    pub fn id(&self) -> &'static str {
        match *self {
            Self::GranularCloud { id, .. } => id,
        }
    }

    pub fn group_id(&self) -> &'static str {
        match *self {
            Self::GranularCloud { group_id, .. } => group_id,
        }
    }

    pub fn to_json(&self) -> Value {
        match *self {
            Self::GranularCloud {
                id,
                group_id,
                tier,
                label,
                help,
                coord_space,
                max_snapshots,
                recommended_hz,
                spray_span_fraction,
                position_param_id,
                spray_param_id,
                region_start_param_id,
                region_end_param_id,
            } => json!({
                "kind": "granular_cloud",
                "id": id,
                "group_id": group_id,
                "tier": tier.as_str(),
                "label": label,
                "help": help,
                "coord_space": coord_space.as_str(),
                "max_snapshots": max_snapshots,
                "recommended_hz": recommended_hz,
                "spray_span_fraction": crate::custom_node::decimal_f64(spray_span_fraction),
                "scan_geometry": {
                    "center": "first + position * (region_len - 1)",
                    "spray_half_width": "spray_span_fraction * spray * (region_len - 1)",
                    "snapshot_position": "i / N",
                },
                "bindings": {
                    "position_param_id": position_param_id,
                    "spray_param_id": spray_param_id,
                    "region_start_param_id": region_start_param_id,
                    "region_end_param_id": region_end_param_id,
                },
            }),
        }
    }
}

/// Complete static, GUI-free presentation specification for a [`CustomNodeSpec`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DevicePresentationSpec {
    pub schema_version: u32,
    pub device_type_id: &'static str,
    pub device_version: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub groups: &'static [PresentationGroupSpec],
    pub parameters: &'static [ParamPresentationSpec],
    pub visuals: &'static [VisualHintSpec],
}

/// Specific binding or domain violation found by [`DevicePresentationSpec::validate_against`].
#[derive(Clone, Debug, PartialEq)]
pub enum PresentationValidationError {
    UnsupportedSchemaVersion {
        found: u32,
        supported: u32,
    },
    DeviceTypeMismatch {
        spec_type_id: String,
        node_type_id: String,
    },
    DeviceVersionMismatch {
        spec_version: String,
        node_version: String,
    },
    EmptyTitle,
    EmptyGroupId,
    EmptyGroupLabel {
        group_id: String,
    },
    DuplicateGroupId(String),
    DuplicateParamId(u32),
    UnknownParamId(u32),
    UnknownGroupRef {
        owner: String,
        group_id: String,
    },
    EmptyParamLabel(u32),
    InvalidDisplayScale {
        param_id: u32,
        display_scale: f32,
    },
    InvalidStep {
        param_id: u32,
        coarse: Option<f32>,
        fine: Option<f32>,
    },
    FineExceedsCoarse {
        param_id: u32,
        coarse: f32,
        fine: f32,
    },
    InvalidScaleCenter {
        param_id: u32,
        center: f32,
        min: f32,
        max: f32,
    },
    LogarithmicRequiresPositiveRange {
        param_id: u32,
        min: f32,
        max: f32,
    },
    ChoicesOnContinuousParam(u32),
    DuplicateChoiceValue {
        param_id: u32,
        value: i32,
    },
    EmptyChoiceLabel {
        param_id: u32,
        value: i32,
    },
    ChoiceOutOfRange {
        param_id: u32,
        value: i32,
        min: f32,
        max: f32,
    },
    DuplicateModeOverride {
        param_id: u32,
        mode: String,
    },
    EmptyModeOverrideName(u32),
    DuplicateVisualId(String),
    EmptyVisualId,
    EmptyVisualLabel(String),
    InvalidVisualBounds {
        visual_id: String,
        reason: &'static str,
    },
    VisualUnknownParamRef {
        visual_id: String,
        field: &'static str,
        param_id: u32,
    },
}

/// Reason a host should fall back cleanly from a presentation spec to raw [`CustomNodeSpec`].
#[derive(Clone, Debug, PartialEq)]
pub enum PresentationFallbackReason {
    UnsupportedSchemaVersion { found: u32, supported: u32 },
    ValidationFailed(Vec<PresentationValidationError>),
    MalformedJson(String),
}

/// Outcome of resolving a static [`DevicePresentationSpec`] against an authoritative [`CustomNodeSpec`].
#[derive(Clone, Debug, PartialEq)]
pub enum ResolvedPresentation<'a> {
    Validated(&'a DevicePresentationSpec),
    FallbackToRawDescriptor { reason: PresentationFallbackReason },
}

impl DevicePresentationSpec {
    /// Returns `true` if `self.schema_version` is understood by this build.
    pub const fn is_supported_schema_version(&self) -> bool {
        self.schema_version == PRESENTATION_SCHEMA_VERSION_V1
    }

    /// Look up one parameter's presentation spec by numeric `param_id`.
    pub fn parameter(&self, param_id: u32) -> Option<&ParamPresentationSpec> {
        self.parameters.iter().find(|p| p.param_id == param_id)
    }

    /// Resolve a parameter's role for an optional operating mode, returning `None` if the
    /// parameter ID is absent from this presentation spec (caller falls back to raw descriptor).
    pub fn resolve_param_role(
        &self,
        param_id: u32,
        mode: Option<&str>,
    ) -> Option<ResolvedParamRole> {
        self.parameter(param_id)
            .map(|p| p.resolve_role_for_mode(mode))
    }

    /// Validate all device/parameter/group/choice/step/scale/visual bindings against the
    /// authoritative [`CustomNodeSpec`].
    pub fn validate_against(
        &self,
        node_spec: &CustomNodeSpec,
    ) -> Result<(), Vec<PresentationValidationError>> {
        let mut errors = Vec::new();

        if self.schema_version != PRESENTATION_SCHEMA_VERSION_V1 {
            errors.push(PresentationValidationError::UnsupportedSchemaVersion {
                found: self.schema_version,
                supported: PRESENTATION_SCHEMA_VERSION_V1,
            });
        }
        if self.device_type_id != node_spec.type_id {
            errors.push(PresentationValidationError::DeviceTypeMismatch {
                spec_type_id: self.device_type_id.to_string(),
                node_type_id: node_spec.type_id.clone(),
            });
        }
        if self.device_version != node_spec.version {
            errors.push(PresentationValidationError::DeviceVersionMismatch {
                spec_version: self.device_version.to_string(),
                node_version: node_spec.version.clone(),
            });
        }
        if self.title.trim().is_empty() {
            errors.push(PresentationValidationError::EmptyTitle);
        }

        let mut group_ids = HashSet::with_capacity(self.groups.len());
        for group in self.groups {
            if group.id.trim().is_empty() {
                errors.push(PresentationValidationError::EmptyGroupId);
                continue;
            }
            if !group_ids.insert(group.id) {
                errors.push(PresentationValidationError::DuplicateGroupId(
                    group.id.to_string(),
                ));
            }
            if group.label.trim().is_empty() {
                errors.push(PresentationValidationError::EmptyGroupLabel {
                    group_id: group.id.to_string(),
                });
            }
        }

        let node_params: BTreeMap<u32, &CustomParamSpec> =
            node_spec.parameters.iter().map(|p| (p.id, p)).collect();
        let mut seen_params = HashSet::with_capacity(self.parameters.len());

        for param in self.parameters {
            if !seen_params.insert(param.param_id) {
                errors.push(PresentationValidationError::DuplicateParamId(
                    param.param_id,
                ));
            }
            if !group_ids.contains(param.group_id) {
                errors.push(PresentationValidationError::UnknownGroupRef {
                    owner: format!("param:{}", param.param_id),
                    group_id: param.group_id.to_string(),
                });
            }
            if param.label.trim().is_empty() {
                errors.push(PresentationValidationError::EmptyParamLabel(param.param_id));
            }
            if !param.display_scale.is_finite() || param.display_scale <= 0.0 {
                errors.push(PresentationValidationError::InvalidDisplayScale {
                    param_id: param.param_id,
                    display_scale: param.display_scale,
                });
            }
            let coarse_invalid = param
                .step
                .coarse
                .is_some_and(|v| !v.is_finite() || v <= 0.0);
            let fine_invalid = param.step.fine.is_some_and(|v| !v.is_finite() || v <= 0.0);
            if coarse_invalid || fine_invalid {
                errors.push(PresentationValidationError::InvalidStep {
                    param_id: param.param_id,
                    coarse: param.step.coarse,
                    fine: param.step.fine,
                });
            } else if let (Some(coarse), Some(fine)) = (param.step.coarse, param.step.fine)
                && fine > coarse
            {
                errors.push(PresentationValidationError::FineExceedsCoarse {
                    param_id: param.param_id,
                    coarse,
                    fine,
                });
            }

            let mut seen_modes = HashSet::with_capacity(param.mode_roles.len());
            for mr in param.mode_roles {
                if mr.mode.trim().is_empty() {
                    errors.push(PresentationValidationError::EmptyModeOverrideName(
                        param.param_id,
                    ));
                } else if !seen_modes.insert(mr.mode) {
                    errors.push(PresentationValidationError::DuplicateModeOverride {
                        param_id: param.param_id,
                        mode: mr.mode.to_string(),
                    });
                }
            }

            let Some(node_param) = node_params.get(&param.param_id).copied() else {
                errors.push(PresentationValidationError::UnknownParamId(param.param_id));
                continue;
            };

            match param.scale {
                ParamScale::Linear => {}
                ParamScale::Logarithmic => {
                    if !(node_param.min > 0.0 && node_param.max > node_param.min) {
                        errors.push(
                            PresentationValidationError::LogarithmicRequiresPositiveRange {
                                param_id: param.param_id,
                                min: node_param.min,
                                max: node_param.max,
                            },
                        );
                    }
                }
                ParamScale::SymmetricCentered { center } => {
                    if !center.is_finite() || center < node_param.min || center > node_param.max {
                        errors.push(PresentationValidationError::InvalidScaleCenter {
                            param_id: param.param_id,
                            center,
                            min: node_param.min,
                            max: node_param.max,
                        });
                    }
                }
            }

            if !param.choices.is_empty() && !node_param.discrete {
                errors.push(PresentationValidationError::ChoicesOnContinuousParam(
                    param.param_id,
                ));
            }
            let mut seen_choices = HashSet::with_capacity(param.choices.len());
            for choice in param.choices {
                if !seen_choices.insert(choice.value) {
                    errors.push(PresentationValidationError::DuplicateChoiceValue {
                        param_id: param.param_id,
                        value: choice.value,
                    });
                }
                if choice.label.trim().is_empty() {
                    errors.push(PresentationValidationError::EmptyChoiceLabel {
                        param_id: param.param_id,
                        value: choice.value,
                    });
                }
                let val_f = choice.value as f32;
                if val_f < node_param.min || val_f > node_param.max {
                    errors.push(PresentationValidationError::ChoiceOutOfRange {
                        param_id: param.param_id,
                        value: choice.value,
                        min: node_param.min,
                        max: node_param.max,
                    });
                }
            }
        }

        let mut seen_visuals = HashSet::with_capacity(self.visuals.len());
        for visual in self.visuals {
            let visual_id = visual.id();
            if visual_id.trim().is_empty() {
                errors.push(PresentationValidationError::EmptyVisualId);
            } else if !seen_visuals.insert(visual_id) {
                errors.push(PresentationValidationError::DuplicateVisualId(
                    visual_id.to_string(),
                ));
            }
            if !group_ids.contains(visual.group_id()) {
                errors.push(PresentationValidationError::UnknownGroupRef {
                    owner: format!("visual:{visual_id}"),
                    group_id: visual.group_id().to_string(),
                });
            }
            match *visual {
                VisualHintSpec::GranularCloud {
                    id,
                    label,
                    max_snapshots,
                    recommended_hz,
                    spray_span_fraction,
                    position_param_id,
                    spray_param_id,
                    region_start_param_id,
                    region_end_param_id,
                    ..
                } => {
                    if label.trim().is_empty() {
                        errors.push(PresentationValidationError::EmptyVisualLabel(
                            id.to_string(),
                        ));
                    }
                    if max_snapshots == 0 {
                        errors.push(PresentationValidationError::InvalidVisualBounds {
                            visual_id: id.to_string(),
                            reason: "max_snapshots must be > 0",
                        });
                    }
                    if recommended_hz == 0 {
                        errors.push(PresentationValidationError::InvalidVisualBounds {
                            visual_id: id.to_string(),
                            reason: "recommended_hz must be > 0",
                        });
                    }
                    if !spray_span_fraction.is_finite()
                        || spray_span_fraction <= 0.0
                        || spray_span_fraction > 1.0
                    {
                        errors.push(PresentationValidationError::InvalidVisualBounds {
                            visual_id: id.to_string(),
                            reason: "spray_span_fraction must be finite and in (0, 1]",
                        });
                    }
                    for (field, pid) in [
                        ("position_param_id", position_param_id),
                        ("spray_param_id", spray_param_id),
                        ("region_start_param_id", region_start_param_id),
                        ("region_end_param_id", region_end_param_id),
                    ] {
                        if !node_params.contains_key(&pid) {
                            errors.push(PresentationValidationError::VisualUnknownParamRef {
                                visual_id: id.to_string(),
                                field,
                                param_id: pid,
                            });
                        }
                    }
                }
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Resolve this presentation spec against `node_spec`, returning an explicit fallback
    /// outcome if the schema version is unsupported or any binding fails validation.
    pub fn resolve_against<'a>(&'a self, node_spec: &CustomNodeSpec) -> ResolvedPresentation<'a> {
        if !self.is_supported_schema_version() {
            return ResolvedPresentation::FallbackToRawDescriptor {
                reason: PresentationFallbackReason::UnsupportedSchemaVersion {
                    found: self.schema_version,
                    supported: PRESENTATION_SCHEMA_VERSION_V1,
                },
            };
        }
        match self.validate_against(node_spec) {
            Ok(()) => ResolvedPresentation::Validated(self),
            Err(errors) => ResolvedPresentation::FallbackToRawDescriptor {
                reason: PresentationFallbackReason::ValidationFailed(errors),
            },
        }
    }

    /// Serialize this static presentation specification to portable JSON (v1).
    pub fn to_json(&self) -> Value {
        json!({
            "schema_version": self.schema_version,
            "device_type_id": self.device_type_id,
            "device_version": self.device_version,
            "title": self.title,
            "summary": self.summary,
            "groups": self.groups.iter().map(PresentationGroupSpec::to_json).collect::<Vec<_>>(),
            "parameters": self.parameters.iter().map(ParamPresentationSpec::to_json).collect::<Vec<_>>(),
            "visuals": self.visuals.iter().map(VisualHintSpec::to_json).collect::<Vec<_>>(),
        })
    }
}

/// Result of parsing a widget hint string from a portable JSON fixture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParsedWidgetHint {
    Known(WidgetHint),
    /// Unknown/future widget hint: consumer should fall back to a generic raw slider/toggle.
    Unsupported(String),
}

/// Result of parsing a visual hint object from a portable JSON fixture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParsedVisualHint {
    GranularCloud {
        id: String,
        max_snapshots: u16,
        recommended_hz: u16,
    },
    /// Unknown/future visual kind: consumer should skip this visual cleanly.
    Unsupported { id: String, kind: String },
}

/// Owned summary parsed from a portable `DevicePresentationSpec` JSON payload for
/// cross-version/fallback ingestion by external native consumers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedPresentationEnvelope {
    pub schema_version: u32,
    pub device_type_id: String,
    pub device_version: String,
    pub widget_hints: Vec<(u32, ParsedWidgetHint)>,
    pub visual_hints: Vec<ParsedVisualHint>,
}

/// Parse a portable JSON `DevicePresentationSpec` payload with explicit fallback behavior:
/// - Unknown `schema_version != 1` returns `Err(PresentationFallbackReason::UnsupportedSchemaVersion)`.
/// - Unknown `widget` or `visual.kind` strings are preserved as `Unsupported(...)` rather than
///   failing the whole document, allowing native consumers to degrade per-control cleanly.
pub fn parse_presentation_json(
    value: &Value,
) -> Result<ParsedPresentationEnvelope, PresentationFallbackReason> {
    let obj = value.as_object().ok_or_else(|| {
        PresentationFallbackReason::MalformedJson("root must be an object".into())
    })?;
    let schema_version = obj
        .get("schema_version")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| {
            PresentationFallbackReason::MalformedJson("missing integer `schema_version`".into())
        })?;
    if schema_version != PRESENTATION_SCHEMA_VERSION_V1 {
        return Err(PresentationFallbackReason::UnsupportedSchemaVersion {
            found: schema_version,
            supported: PRESENTATION_SCHEMA_VERSION_V1,
        });
    }
    let device_type_id = obj
        .get("device_type_id")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            PresentationFallbackReason::MalformedJson("missing string `device_type_id`".into())
        })?
        .to_string();
    let device_version = obj
        .get("device_version")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            PresentationFallbackReason::MalformedJson("missing string `device_version`".into())
        })?
        .to_string();

    let params_arr = obj
        .get("parameters")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            PresentationFallbackReason::MalformedJson("missing array `parameters`".into())
        })?;
    let mut widget_hints = Vec::with_capacity(params_arr.len());
    for entry in params_arr {
        let pobj = entry.as_object().ok_or_else(|| {
            PresentationFallbackReason::MalformedJson("parameter entry must be an object".into())
        })?;
        let param_id = pobj
            .get("param_id")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| {
                PresentationFallbackReason::MalformedJson("parameter missing u32 `param_id`".into())
            })?;
        let widget_str = pobj.get("widget").and_then(Value::as_str).ok_or_else(|| {
            PresentationFallbackReason::MalformedJson("parameter missing string `widget`".into())
        })?;
        let parsed = match WidgetHint::from_str_opt(widget_str) {
            Some(known) => ParsedWidgetHint::Known(known),
            None => ParsedWidgetHint::Unsupported(widget_str.to_string()),
        };
        widget_hints.push((param_id, parsed));
    }

    let visuals_arr = obj
        .get("visuals")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            PresentationFallbackReason::MalformedJson("missing array `visuals`".into())
        })?;
    let mut visual_hints = Vec::with_capacity(visuals_arr.len());
    for entry in visuals_arr {
        let vobj = entry.as_object().ok_or_else(|| {
            PresentationFallbackReason::MalformedJson("visual entry must be an object".into())
        })?;
        let id = vobj
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let kind = vobj.get("kind").and_then(Value::as_str).ok_or_else(|| {
            PresentationFallbackReason::MalformedJson("visual missing string `kind`".into())
        })?;
        if kind == "granular_cloud" {
            let max_snapshots = vobj
                .get("max_snapshots")
                .and_then(Value::as_u64)
                .and_then(|v| u16::try_from(v).ok())
                .ok_or_else(|| {
                    PresentationFallbackReason::MalformedJson(
                        "granular_cloud missing u16 `max_snapshots`".into(),
                    )
                })?;
            let recommended_hz = vobj
                .get("recommended_hz")
                .and_then(Value::as_u64)
                .and_then(|v| u16::try_from(v).ok())
                .ok_or_else(|| {
                    PresentationFallbackReason::MalformedJson(
                        "granular_cloud missing u16 `recommended_hz`".into(),
                    )
                })?;
            visual_hints.push(ParsedVisualHint::GranularCloud {
                id,
                max_snapshots,
                recommended_hz,
            });
        } else {
            visual_hints.push(ParsedVisualHint::Unsupported {
                id,
                kind: kind.to_string(),
            });
        }
    }

    Ok(ParsedPresentationEnvelope {
        schema_version,
        device_type_id,
        device_version,
        widget_hints,
        visual_hints,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::custom_node::CustomPortSpec;

    fn sample_node_spec() -> CustomNodeSpec {
        let mut mode = CustomParamSpec::float(1, "mode", "Mode", 0.0, 2.0, 0.0, "");
        mode.discrete = true;
        CustomNodeSpec {
            type_id: "test/device".into(),
            display_name: "Test Device".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![
                CustomParamSpec::float(0, "gain", "Gain", 0.0, 1.0, 0.5, ""),
                mode,
            ],
        }
    }

    const SAMPLE_GROUPS: &[PresentationGroupSpec] = &[PresentationGroupSpec {
        id: "main",
        label: "Main",
        tier: PresentationTier::Primary,
    }];

    const SAMPLE_CHOICES: &[ChoiceLabel] = &[
        ChoiceLabel {
            value: 0,
            label: "Clean",
        },
        ChoiceLabel {
            value: 1,
            label: "Warm",
        },
        ChoiceLabel {
            value: 2,
            label: "Drive",
        },
    ];

    const SAMPLE_MODE_ROLES: &[ParamModeRole] = &[ParamModeRole {
        mode: "source-only",
        role: ParamRole::Internal,
        reason: "host manages gain in source-only mode",
    }];

    const SAMPLE_PARAMS: &[ParamPresentationSpec] = &[
        ParamPresentationSpec {
            param_id: 0,
            group_id: "main",
            tier: PresentationTier::Primary,
            label: "Gain",
            help: "Output level.",
            unit: "%",
            display_scale: 100.0,
            scale: ParamScale::Linear,
            step: ParamStepHint::new(0.05, 0.005),
            choices: &[],
            widget: WidgetHint::Slider,
            role: ParamRole::User,
            mode_roles: SAMPLE_MODE_ROLES,
        },
        ParamPresentationSpec {
            param_id: 1,
            group_id: "main",
            tier: PresentationTier::Secondary,
            label: "Mode",
            help: "Saturation character.",
            unit: "",
            display_scale: 1.0,
            scale: ParamScale::Linear,
            step: ParamStepHint::NONE,
            choices: SAMPLE_CHOICES,
            widget: WidgetHint::SegmentedChoice,
            role: ParamRole::User,
            mode_roles: &[],
        },
    ];

    const SAMPLE_SPEC: DevicePresentationSpec = DevicePresentationSpec {
        schema_version: PRESENTATION_SCHEMA_VERSION_V1,
        device_type_id: "test/device",
        device_version: "0.1.0",
        title: "Test Device",
        summary: "Minimal valid presentation spec.",
        groups: SAMPLE_GROUPS,
        parameters: SAMPLE_PARAMS,
        visuals: &[],
    };

    #[test]
    fn valid_spec_resolves_and_handles_mode_fallback() {
        let node = sample_node_spec();
        assert_eq!(
            SAMPLE_SPEC.resolve_against(&node),
            ResolvedPresentation::Validated(&SAMPLE_SPEC)
        );
        let gain = SAMPLE_SPEC.parameter(0).unwrap();
        assert_eq!(
            gain.resolve_role_for_mode(None),
            ResolvedParamRole {
                role: ParamRole::User,
                matched_mode: false,
                reason: None,
            }
        );
        assert_eq!(
            gain.resolve_role_for_mode(Some("source-only")),
            ResolvedParamRole {
                role: ParamRole::Internal,
                matched_mode: true,
                reason: Some("host manages gain in source-only mode"),
            }
        );
        // Unknown mode falls back cleanly to base role with matched_mode == false.
        assert_eq!(
            gain.resolve_role_for_mode(Some("unknown-future-mode")),
            ResolvedParamRole {
                role: ParamRole::User,
                matched_mode: false,
                reason: None,
            }
        );
    }

    #[test]
    fn unsupported_schema_version_and_unknown_json_hints_fall_back() {
        let node = sample_node_spec();
        let future_spec = DevicePresentationSpec {
            schema_version: 99,
            ..SAMPLE_SPEC
        };
        assert_eq!(
            future_spec.resolve_against(&node),
            ResolvedPresentation::FallbackToRawDescriptor {
                reason: PresentationFallbackReason::UnsupportedSchemaVersion {
                    found: 99,
                    supported: PRESENTATION_SCHEMA_VERSION_V1,
                },
            }
        );

        let mut payload = SAMPLE_SPEC.to_json();
        payload["schema_version"] = json!(99);
        assert_eq!(
            parse_presentation_json(&payload),
            Err(PresentationFallbackReason::UnsupportedSchemaVersion {
                found: 99,
                supported: PRESENTATION_SCHEMA_VERSION_V1,
            })
        );

        let mut degraded = SAMPLE_SPEC.to_json();
        degraded["parameters"][0]["widget"] = json!("radial_warp_v2");
        degraded["visuals"] = json!([{
            "id": "future-viz",
            "kind": "hologram_v9"
        }]);
        let parsed = parse_presentation_json(&degraded).expect("v1 payload should degrade cleanly");
        assert_eq!(
            parsed.widget_hints[0],
            (0, ParsedWidgetHint::Unsupported("radial_warp_v2".into()))
        );
        assert_eq!(
            parsed.visual_hints[0],
            ParsedVisualHint::Unsupported {
                id: "future-viz".into(),
                kind: "hologram_v9".into(),
            }
        );
    }

    #[test]
    fn scale_helpers_pin_endpoints_domains_and_roundtrips() {
        // Linear endpoints, clamp, and round-trip
        assert_eq!(ParamScale::Linear.value_to_norm(0.0, 0.0, 1.0), Some(0.0));
        assert_eq!(ParamScale::Linear.value_to_norm(1.0, 0.0, 1.0), Some(1.0));
        assert_eq!(ParamScale::Linear.value_to_norm(-5.0, 0.0, 1.0), Some(0.0));
        assert_eq!(ParamScale::Linear.value_to_norm(5.0, 0.0, 1.0), Some(1.0));
        assert_eq!(
            ParamScale::Linear.norm_to_value(0.0, 10.0, 20.0),
            Some(10.0)
        );
        assert_eq!(
            ParamScale::Linear.norm_to_value(1.0, 10.0, 20.0),
            Some(20.0)
        );
        assert_eq!(
            ParamScale::Linear.norm_to_value(-0.5, 10.0, 20.0),
            Some(10.0)
        );
        assert_eq!(
            ParamScale::Linear.norm_to_value(1.5, 10.0, 20.0),
            Some(20.0)
        );

        // Logarithmic requires min > 0, pins endpoints, and round-trips cleanly
        assert_eq!(ParamScale::Logarithmic.value_to_norm(0.5, 0.0, 1.0), None);
        assert_eq!(ParamScale::Logarithmic.value_to_norm(0.5, -1.0, 1.0), None);
        assert_eq!(ParamScale::Logarithmic.norm_to_value(0.5, 0.0, 1.0), None);
        assert_eq!(
            ParamScale::Logarithmic.value_to_norm(20.0, 20.0, 20_000.0),
            Some(0.0)
        );
        assert_eq!(
            ParamScale::Logarithmic.value_to_norm(20_000.0, 20.0, 20_000.0),
            Some(1.0)
        );
        assert_eq!(
            ParamScale::Logarithmic.norm_to_value(0.0, 20.0, 20_000.0),
            Some(20.0)
        );
        assert_eq!(
            ParamScale::Logarithmic.norm_to_value(1.0, 20.0, 20_000.0),
            Some(20_000.0)
        );
        for hz in [20.0, 63.245553, 200.0, 1000.0, 6324.5553, 20_000.0] {
            let t = ParamScale::Logarithmic
                .value_to_norm(hz, 20.0, 20_000.0)
                .unwrap();
            let back = ParamScale::Logarithmic
                .norm_to_value(t, 20.0, 20_000.0)
                .unwrap();
            assert!((back - hz).abs() < 1e-6);
        }

        // SymmetricCentered pins min->0.0, center->0.5, max->1.0, and asymmetric centers
        let sym = ParamScale::SymmetricCentered { center: 0.0 };
        assert_eq!(sym.value_to_norm(-24.0, -24.0, 24.0), Some(0.0));
        assert_eq!(sym.value_to_norm(0.0, -24.0, 24.0), Some(0.5));
        assert_eq!(sym.value_to_norm(24.0, -24.0, 24.0), Some(1.0));
        assert_eq!(sym.norm_to_value(0.5, -24.0, 24.0), Some(0.0));
        let asym = ParamScale::SymmetricCentered { center: 1.0 };
        assert_eq!(asym.value_to_norm(1.0, 0.0, 4.0), Some(0.5));
        assert_eq!(asym.norm_to_value(0.25, 0.0, 4.0), Some(0.5));
        assert_eq!(asym.norm_to_value(0.75, 0.0, 4.0), Some(2.5));
        assert_eq!(
            ParamScale::SymmetricCentered { center: 50.0 }.value_to_norm(0.0, -24.0, 24.0),
            None
        );

        // Non-finite, reversed, and degenerate domains return None
        for scale in [
            ParamScale::Linear,
            ParamScale::Logarithmic,
            ParamScale::SymmetricCentered { center: 5.0 },
        ] {
            assert_eq!(scale.value_to_norm(f64::NAN, 1.0, 10.0), None);
            assert_eq!(scale.value_to_norm(5.0, f64::INFINITY, 10.0), None);
            assert_eq!(scale.value_to_norm(5.0, 10.0, 1.0), None);
            assert_eq!(scale.value_to_norm(5.0, 5.0, 5.0), None);
            assert_eq!(scale.norm_to_value(f64::NAN, 1.0, 10.0), None);
            assert_eq!(scale.norm_to_value(0.5, 10.0, 1.0), None);
            assert_eq!(scale.norm_to_value(0.5, 5.0, 5.0), None);
        }
    }

    #[test]
    fn step_hint_and_fixed_eq8_frequency_grid_separate_nyquist() {
        // Continuous raw factory units (coarse vs fine)
        let step = ParamStepHint::new(0.05, 0.005);
        let c = step.apply_step(0.5, 1, false, 0.0, 1.0, false).unwrap();
        assert!((c - 0.55).abs() < 1e-6);
        let f = step.apply_step(0.5, -2, true, 0.0, 1.0, false).unwrap();
        assert!((f - 0.49).abs() < 1e-6);
        assert_eq!(step.apply_step(0.98, 5, false, 0.0, 1.0, false), Some(1.0));
        assert_eq!(
            ParamStepHint {
                coarse: Some(0.0),
                fine: Some(f32::NAN)
            }
            .apply_step(0.5, 1, false, 0.0, 1.0, false),
            None
        );

        // Discrete / choice integer stepping ignores fractional hints and clamps to [min, max]
        assert_eq!(
            ParamStepHint::NONE.apply_step(0.0, 1, false, 0.0, 4.0, true),
            Some(1.0)
        );
        assert_eq!(
            ParamStepHint::NONE.apply_step(3.0, 5, true, 0.0, 4.0, true),
            Some(4.0)
        );
        assert_eq!(
            ParamStepHint::NONE.apply_step(1.0, -5, false, 0.0, 4.0, true),
            Some(0.0)
        );
        assert_eq!(
            ParamStepHint::NONE.apply_step(0.0, 1, false, 4.0, 0.0, true),
            None
        );

        // Fixed EQ8 64-bin grid endpoints & exact decade ticks (independent of sample rate!)
        assert_eq!(
            log_freq_bin_hz(0, 64, EQ8_FIXED_MIN_HZ, EQ8_FIXED_MAX_HZ),
            Some(20.0)
        );
        assert_eq!(
            log_freq_bin_hz(63, 64, EQ8_FIXED_MIN_HZ, EQ8_FIXED_MAX_HZ),
            Some(20_000.0)
        );
        assert!(
            (log_freq_bin_hz(21, 64, EQ8_FIXED_MIN_HZ, EQ8_FIXED_MAX_HZ).unwrap() - 200.0).abs()
                < 1e-9
        );
        assert!(
            (log_freq_bin_hz(42, 64, EQ8_FIXED_MIN_HZ, EQ8_FIXED_MAX_HZ).unwrap() - 2_000.0).abs()
                < 1e-9
        );
        assert_eq!(
            log_freq_bin_hz(64, 64, EQ8_FIXED_MIN_HZ, EQ8_FIXED_MAX_HZ),
            None
        );
        assert_eq!(
            log_freq_bin_hz(0, 0, EQ8_FIXED_MIN_HZ, EQ8_FIXED_MAX_HZ),
            None
        );
        assert_eq!(log_freq_bin_hz(0, 64, 0.0, EQ8_FIXED_MAX_HZ), None);
        assert_eq!(log_freq_bin_hz(0, 64, 20_000.0, 20.0), None);

        assert_eq!(freq_hz_to_log_norm(20.0, 20.0, 20_000.0), Some(0.0));
        assert_eq!(freq_hz_to_log_norm(20_000.0, 20.0, 20_000.0), Some(1.0));
        assert!((freq_hz_to_log_norm(200.0, 20.0, 20_000.0).unwrap() - (1.0 / 3.0)).abs() < 1e-12);
        assert_eq!(freq_hz_to_log_norm(0.0, 20.0, 20_000.0), None);
        assert_eq!(freq_hz_to_log_norm(-10.0, 20.0, 20_000.0), None);

        // Sample-rate Nyquist availability checked separately from fixed grid coordinates
        let f63 = log_freq_bin_hz(63, 64, EQ8_FIXED_MIN_HZ, EQ8_FIXED_MAX_HZ).unwrap();
        assert!(is_bin_below_nyquist(f63, 48_000.0));
        assert!(is_bin_below_nyquist(f63, 44_100.0));
        assert!(!is_bin_below_nyquist(f63, 40_000.0));
        assert!(!is_bin_below_nyquist(f63, 24_000.0));
        assert!(!is_bin_below_nyquist(f64::NAN, 48_000.0));
    }
}
