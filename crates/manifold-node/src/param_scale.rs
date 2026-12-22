//! Canonical parameter response curve / taper scale shared across
//! `manifold-node`, `manifold-core::descriptor_catalog`, and `presentation`.

use serde_json::{Value, json};

/// Canonical control taper/mapping between normalized `[0.0, 1.0]` travel and
/// raw DSP parameter units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamScale {
    Linear,
    Logarithmic,
    /// Bipolar or center-detented scale around `center` (in raw factory DSP units).
    SymmetricCentered {
        center: f32,
    },
    /// Discrete / stepped parameter values (snapped to integer/choice steps).
    Stepped,
}

impl ParamScale {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::Logarithmic => "logarithmic",
            Self::SymmetricCentered { .. } => "symmetric_centered",
            Self::Stepped => "stepped",
        }
    }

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
            Self::Linear | Self::Stepped => {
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
            Self::Linear | Self::Stepped => {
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
            Self::Stepped => json!({ "kind": "stepped" }),
        }
    }
}
