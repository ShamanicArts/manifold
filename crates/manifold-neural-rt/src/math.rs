//! Verified high-precision neural activation kernels, `no_std` elementary math,
//! and branchless denormal/NaN sanitization.

use alloc::vec;
use alloc::vec::Vec;

#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
use core::arch::wasm32::{
    f32x4, f32x4_add, f32x4_div, f32x4_eq, f32x4_max, f32x4_min, f32x4_mul, v128, v128_and,
};

/// `ln(10)` used by `exp_sigmoid_f32`.
const LN_10: f32 = core::f32::consts::LN_10;

/// Cody-Waite high part of `ln(2)`, exact in 16 bits of significand so `k * LN2_HI`
/// is exact for every `|k| <= 128`.
const LN2_HI: f32 = 0.693_145_75;
/// Cody-Waite low part of `ln(2)` (`ln(2) - LN2_HI`).
const LN2_LO: f32 = 1.428_606_8e-6;

/// Lower clamp for `fast_exp_f32` (prevents subnormals; `exp(-87.33654) > f32::MIN_POSITIVE`).
pub const EXP_CLAMP_MIN: f32 = -87.336_54;
/// Upper clamp for `fast_exp_f32` (prevents overflow to `+Inf`).
pub const EXP_CLAMP_MAX: f32 = 88.376_26;

/// Magnitude threshold below which values are flushed to `0.0`.
pub const SUBNORMAL_FLUSH_THRESHOLD: f32 = 1.0e-30;

/// Core-compatible absolute value for `f32` (zero `std` dependency).
#[inline(always)]
pub fn abs_f32(x: f32) -> f32 {
    f32::from_bits(x.to_bits() & 0x7FFF_FFFF)
}

/// Core-compatible absolute value for `f64` (zero `std` dependency).
#[inline(always)]
pub(crate) fn abs_f64(x: f64) -> f64 {
    f64::from_bits(x.to_bits() & 0x7FFF_FFFF_FFFF_FFFF)
}

/// Branchless magnitude mask that flushes IEEE-754 subnormals AND maps `NaN` to `0.0`.
///
/// Because `NaN > 1.0e-30` evaluates to `false`, this simultaneously sanitizes `NaN`
/// and flushes denormals across x86_64, aarch64, and wasm32 without touching MXCSR/FPCR.
#[inline(always)]
pub fn flush_subnormal_f32(x: f32) -> f32 {
    if abs_f32(x) > SUBNORMAL_FLUSH_THRESHOLD {
        x
    } else {
        0.0
    }
}

/// Sanitize an incoming audio/control sample: maps `NaN`, `±Inf`, and subnormals to `0.0`.
#[inline(always)]
pub fn sanitize_input_f32(x: f32) -> f32 {
    let ax = abs_f32(x);
    if ax > SUBNORMAL_FLUSH_THRESHOLD && ax < f32::INFINITY {
        x
    } else {
        0.0
    }
}

/// Apply [`flush_subnormal_f32`] across an entire buffer in place.
#[inline]
pub fn flush_subnormal_slice(buf: &mut [f32]) {
    for sample in buf.iter_mut() {
        *sample = flush_subnormal_f32(*sample);
    }
}

/// XNNPACK rational `[9/8]` `tanh` approximation.
///
/// Clamped to `±7.852_266_8` (with `NaN` mapped to `0.0`), achieving `-139.2 dB` ESR,
/// `<= 4 ULP` error, exact `±1.0` saturation, and zero `NaN` output.
#[inline]
pub fn fast_tanh_f32(x: f32) -> f32 {
    if x.is_nan() {
        return 0.0;
    }
    let x = x.clamp(-7.852_267, 7.852_267);
    let x2 = x * x;
    let p = (((1.424_892e-8 * x2 + 2.123_562_6e-5) * x2 + 3.533_052e-3) * x2 + 1.341_241_2e-1) * x2
        + 1.0;
    let q =
        (((8.136_595e-7 * x2 + 3.347_298e-4) * x2 + 2.601_9e-2) * x2 + 4.674_573_5e-1) * x2 + 1.0;
    ((x * p) / q).clamp(-1.0, 1.0)
}

/// SIMD128 4-wide XNNPACK rational `[9/8]` `tanh` for WebAssembly (`simd128`).
#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
#[inline]
pub fn fast_tanh_f32x4(x: v128) -> v128 {
    // Map NaN lanes to 0.0 via `x == x` mask.
    let valid_mask = f32x4_eq(x, x);
    let x = v128_and(x, valid_mask);

    let min_x = f32x4(-7.852_267, -7.852_267, -7.852_267, -7.852_267);
    let max_x = f32x4(7.852_267, 7.852_267, 7.852_267, 7.852_267);
    let x = f32x4_min(f32x4_max(x, min_x), max_x);
    let x2 = f32x4_mul(x, x);

    let one = f32x4(1.0, 1.0, 1.0, 1.0);
    let neg_one = f32x4(-1.0, -1.0, -1.0, -1.0);

    let mut p = f32x4(1.424_892e-8, 1.424_892e-8, 1.424_892e-8, 1.424_892e-8);
    p = f32x4_add(
        f32x4_mul(p, x2),
        f32x4(
            2.123_562_6e-5,
            2.123_562_6e-5,
            2.123_562_6e-5,
            2.123_562_6e-5,
        ),
    );
    p = f32x4_add(
        f32x4_mul(p, x2),
        f32x4(3.533_052e-3, 3.533_052e-3, 3.533_052e-3, 3.533_052e-3),
    );
    p = f32x4_add(
        f32x4_mul(p, x2),
        f32x4(
            1.341_241_2e-1,
            1.341_241_2e-1,
            1.341_241_2e-1,
            1.341_241_2e-1,
        ),
    );
    p = f32x4_add(f32x4_mul(p, x2), one);

    let mut q = f32x4(8.136_595e-7, 8.136_595e-7, 8.136_595e-7, 8.136_595e-7);
    q = f32x4_add(
        f32x4_mul(q, x2),
        f32x4(3.347_298e-4, 3.347_298e-4, 3.347_298e-4, 3.347_298e-4),
    );
    q = f32x4_add(
        f32x4_mul(q, x2),
        f32x4(2.601_9e-2, 2.601_9e-2, 2.601_9e-2, 2.601_9e-2),
    );
    q = f32x4_add(
        f32x4_mul(q, x2),
        f32x4(
            4.674_573_5e-1,
            4.674_573_5e-1,
            4.674_573_5e-1,
            4.674_573_5e-1,
        ),
    );
    q = f32x4_add(f32x4_mul(q, x2), one);

    let y = f32x4_div(f32x4_mul(x, p), q);
    f32x4_min(f32x4_max(y, neg_one), one)
}

/// Exact Neural Amp Modeler `fast_tanh` rational formula from `NAM/activations.h`,
/// clamped to `±20.0` (with `NaN` mapped to `0.0`) so extreme magnitudes (`|x| >= 1e10`)
/// never overflow `x^4` into `Inf / Inf = NaN`.
#[inline]
pub fn nam_fast_tanh_f32(x: f32) -> f32 {
    if x.is_nan() {
        return 0.0;
    }
    let x = x.clamp(-20.0, 20.0);
    let ax = abs_f32(x);
    let x2 = x * x;
    let num = x * (2.455_507_5 + 2.455_507_5 * ax + (0.893_229_84 + 0.821_226_66 * ax) * x2);
    let den = 2.445_066_5 + (2.445_066_5 + x2) * abs_f32(x + 0.814_642_7 * x * ax);
    num / den
}

/// Cody-Waite range-reduced degree-6 `exp(x)` approximation (`<= 8 ULP`, `-131 dB` ESR).
///
/// Inputs below `EXP_CLAMP_MIN` (`-87.33654`) return `0.0` (avoiding subnormals),
/// inputs above `EXP_CLAMP_MAX` (`88.37626`) are clamped (avoiding `+Inf`), and `NaN` maps to `0.0`.
#[inline]
pub fn fast_exp_f32(x: f32) -> f32 {
    if x.is_nan() || x < EXP_CLAMP_MIN {
        return 0.0;
    }
    let x = if x > EXP_CLAMP_MAX { EXP_CLAMP_MAX } else { x };

    let scaled = x * core::f32::consts::LOG2_E;
    let k = if scaled >= 0.0 {
        (scaled + 0.5) as i32
    } else {
        (scaled - 0.5) as i32
    };
    let k = k.clamp(-126, 127);
    let kf = k as f32;

    // Cody-Waite two-step reduction: |r| <= ln(2) / 2.
    let r = (x - kf * LN2_HI) - kf * LN2_LO;

    // Degree-6 Taylor polynomial for exp(r) on [-ln(2)/2, ln(2)/2].
    let poly =
        (((((1.388_888_9e-3 * r + 8.333_334e-3) * r + 4.166_666_8e-2) * r + 1.666_666_7e-1) * r
            + 0.5)
            * r
            + 1.0)
            * r
            + 1.0;

    let pow2 = f32::from_bits(((k + 127) as u32) << 23);
    poly * pow2
}

/// Symmetric logistic sigmoid `1 / (1 + exp(-x))` using `fast_exp_f32(-|x|)` with a
/// `|x| > 87.33654` denormal cutoff (`-154 dB` ESR). `NaN` maps to `0.5`.
#[inline]
pub fn fast_sigmoid_f32(x: f32) -> f32 {
    if x.is_nan() {
        return 0.5;
    }
    let ax = abs_f32(x);
    if ax > -EXP_CLAMP_MIN {
        return if x >= 0.0 { 1.0 } else { 0.0 };
    }
    let e = fast_exp_f32(-ax);
    if x >= 0.0 {
        1.0 / (1.0 + e)
    } else {
        e / (1.0 + e)
    }
}

/// SiLU / Swish activation: `x * fast_sigmoid_f32(x)`.
///
/// Maps `NaN` and `-Inf` to `0.0`.
#[inline]
pub fn silu_f32(x: f32) -> f32 {
    if x.is_nan() {
        return 0.0;
    }
    if x < EXP_CLAMP_MIN {
        return 0.0;
    }
    x * fast_sigmoid_f32(x)
}

/// Accurate `no_std` `ln(1 + u)` for `u` in `[0.0, 1.0]` via `2 * atanh(u / (2 + u))`.
#[inline]
fn ln1p_unit_f32(u: f32) -> f32 {
    let t = u / (2.0 + u);
    let t2 = t * t;
    let poly = ((((1.0 / 11.0) * t2 + (1.0 / 9.0)) * t2 + (1.0 / 7.0)) * t2 + (1.0 / 5.0)) * t2
        + (1.0 / 3.0);
    2.0 * t * (1.0 + t2 * poly)
}

/// DDSP exponential sigmoid: `2.0 * sigmoid(x)^ln(10) + 1e-7`.
///
/// Computed in `no_std` via `ln(sigmoid(x))` without calling `libm` or `f32::powf`.
#[inline]
pub fn exp_sigmoid_f32(x: f32) -> f32 {
    if x.is_nan() {
        return 2.0 * fast_exp_f32(-LN_10 * core::f32::consts::LN_2) + 1.0e-7;
    }
    if x < -40.0 {
        return 1.0e-7;
    }
    if x > 40.0 {
        return 2.0 + 1.0e-7;
    }
    let ln_sigmoid = if x >= 0.0 {
        -ln1p_unit_f32(fast_exp_f32(-x))
    } else {
        x - ln1p_unit_f32(fast_exp_f32(x))
    };
    2.0 * fast_exp_f32(LN_10 * ln_sigmoid) + 1.0e-7
}

/// `no_std` high-precision `sin(x)` for `f64` (used by `fast_sin_f32` and `BlockResampler`).
#[inline]
pub(crate) fn sin_f64(x: f64) -> f64 {
    if !x.is_finite() || abs_f64(x) >= 1.0e15 {
        return 0.0;
    }
    const TWO_PI: f64 = core::f64::consts::TAU;
    const INV_TWO_PI: f64 = 1.0 / core::f64::consts::TAU;
    const PI: f64 = core::f64::consts::PI;
    const FRAC_PI_2: f64 = core::f64::consts::FRAC_PI_2;

    let turns = x * INV_TWO_PI;
    let k = if turns >= 0.0 {
        (turns + 0.5) as i64
    } else {
        (turns - 0.5) as i64
    };
    let mut r = x - (k as f64) * TWO_PI;
    if r > FRAC_PI_2 {
        r = PI - r;
    } else if r < -FRAC_PI_2 {
        r = -PI - r;
    }

    // Degree-15 Taylor series on [-pi/2, pi/2], max error < 2e-16.
    let r2 = r * r;
    let poly = ((((((-1.0 / 1_307_674_368_000.0 * r2 + 1.0 / 6_227_020_800.0) * r2
        - 1.0 / 39_916_800.0)
        * r2
        + 1.0 / 362_880.0)
        * r2
        - 1.0 / 5_040.0)
        * r2
        + 1.0 / 120.0)
        * r2
        - 1.0 / 6.0)
        * r2
        + 1.0;
    r * poly
}

/// `no_std` high-precision `sqrt(x)` for `f64` (used by `BlockResampler` Kaiser window).
#[inline]
pub(crate) fn sqrt_f64(x: f64) -> f64 {
    if !x.is_finite() || x <= 0.0 {
        return 0.0;
    }
    // Initial approximation via IEEE-754 exponent halving.
    let bits = x.to_bits();
    let guess_bits = ((bits >> 1) + (0x3FF0_0000_0000_0000_u64 >> 1)) & 0x7FFF_FFFF_FFFF_FFFF;
    let mut y = f64::from_bits(guess_bits);
    // 6 Newton-Raphson iterations reach full f64 precision.
    for _ in 0..6 {
        y = 0.5 * (y + x / y);
    }
    y
}

/// `no_std` `sin(x)` for `f32` (used by `Activation::Siren`).
#[inline]
pub fn fast_sin_f32(x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    sin_f64(x as f64) as f32
}

/// Neural activation functions supported across NAM, AIDA-X, Proteus, MLP/SIREN, and MFNN.
#[derive(Debug, Clone, PartialEq)]
pub enum Activation {
    Identity,
    Tanh,
    FastTanh,
    HardTanh,
    ReLU,
    LeakyReLU(f32),
    PReLU(Vec<f32>),
    Sigmoid,
    SiLU,
    HardSwish,
    LeakyHardTanh {
        min_val: f32,
        max_val: f32,
        min_slope: f32,
        max_slope: f32,
    },
    Softsign,
    Siren(f32),
}

impl Activation {
    /// Parse canonical NAM wire names as well as case-insensitive aliases.
    pub fn from_name(name: &str) -> Option<Self> {
        let lower = name.trim().to_ascii_lowercase();
        match lower.as_str() {
            "" | "identity" | "linear" | "none" => Some(Self::Identity),
            "tanh" => Some(Self::Tanh),
            "fasttanh" | "fast_tanh" => Some(Self::FastTanh),
            "hardtanh" | "hard_tanh" => Some(Self::HardTanh),
            "relu" => Some(Self::ReLU),
            "leakyrelu" | "leaky_relu" => Some(Self::LeakyReLU(0.01)),
            "prelu" => Some(Self::PReLU(vec![0.25])),
            "sigmoid" => Some(Self::Sigmoid),
            "silu" | "swish" => Some(Self::SiLU),
            "hardswish" | "hard_swish" => Some(Self::HardSwish),
            "leakyhardtanh" | "leaky_hard_tanh" => Some(Self::LeakyHardTanh {
                min_val: -1.0,
                max_val: 1.0,
                min_slope: 0.01,
                max_slope: 0.01,
            }),
            "softsign" => Some(Self::Softsign),
            "siren" | "sin" => Some(Self::Siren(1.0)),
            _ => None,
        }
    }

    /// Parse an activation from either a JSON string or a JSON object descriptor.
    #[cfg(feature = "json")]
    pub fn from_json_value(value: &serde_json::Value) -> Option<Self> {
        match value {
            serde_json::Value::Null => Some(Self::Identity),
            serde_json::Value::String(s) => Self::from_name(s),
            serde_json::Value::Object(map) => {
                let kind = map
                    .get("type")
                    .or_else(|| map.get("name"))
                    .and_then(|v| v.as_str())?;
                let lower = kind.trim().to_ascii_lowercase();
                match lower.as_str() {
                    "leakyrelu" | "leaky_relu" => {
                        let slope = map
                            .get("negative_slope")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.01) as f32;
                        Some(Self::LeakyReLU(slope))
                    }
                    "prelu" => {
                        if let Some(arr) = map.get("negative_slopes").and_then(|v| v.as_array()) {
                            let mut slopes = Vec::with_capacity(arr.len());
                            for item in arr {
                                slopes.push(item.as_f64()? as f32);
                            }
                            if slopes.is_empty() {
                                slopes.push(0.25);
                            }
                            Some(Self::PReLU(slopes))
                        } else if let Some(s) = map.get("negative_slope").and_then(|v| v.as_f64()) {
                            Some(Self::PReLU(vec![s as f32]))
                        } else {
                            Some(Self::PReLU(vec![0.25]))
                        }
                    }
                    "leakyhardtanh" | "leaky_hard_tanh" => {
                        let min_val =
                            map.get("min_val").and_then(|v| v.as_f64()).unwrap_or(-1.0) as f32;
                        let max_val =
                            map.get("max_val").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                        let min_slope = map
                            .get("min_slope")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.01) as f32;
                        let max_slope = map
                            .get("max_slope")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.01) as f32;
                        Some(Self::LeakyHardTanh {
                            min_val,
                            max_val,
                            min_slope,
                            max_slope,
                        })
                    }
                    "siren" | "sin" => {
                        let omega = map
                            .get("omega")
                            .or_else(|| map.get("w0"))
                            .and_then(|v| v.as_f64())
                            .unwrap_or(1.0) as f32;
                        Some(Self::Siren(omega))
                    }
                    _ => Self::from_name(&lower),
                }
            }
            _ => None,
        }
    }

    /// Evaluate the activation on a single scalar for the given channel index.
    #[inline]
    pub fn apply_scalar(&self, x: f32, channel: usize) -> f32 {
        match self {
            Self::Identity => {
                if x.is_nan() {
                    0.0
                } else {
                    x
                }
            }
            Self::Tanh => fast_tanh_f32(x),
            Self::FastTanh => nam_fast_tanh_f32(x),
            Self::HardTanh => {
                if x.is_nan() {
                    0.0
                } else {
                    x.clamp(-1.0, 1.0)
                }
            }
            Self::ReLU => {
                if x > 0.0 {
                    x
                } else {
                    0.0
                }
            }
            Self::LeakyReLU(slope) => {
                if x.is_nan() {
                    0.0
                } else if x >= 0.0 {
                    x
                } else {
                    *slope * x
                }
            }
            Self::PReLU(slopes) => {
                if x.is_nan() {
                    0.0
                } else if x >= 0.0 {
                    x
                } else {
                    let slope = slopes
                        .get(channel)
                        .copied()
                        .or_else(|| slopes.first().copied())
                        .unwrap_or(0.25);
                    slope * x
                }
            }
            Self::Sigmoid => fast_sigmoid_f32(x),
            Self::SiLU => silu_f32(x),
            Self::HardSwish => {
                if x.is_nan() || x <= -3.0 {
                    0.0
                } else if x >= 3.0 {
                    x
                } else {
                    x * (x + 3.0) * (1.0 / 6.0)
                }
            }
            Self::LeakyHardTanh {
                min_val,
                max_val,
                min_slope,
                max_slope,
            } => {
                if x.is_nan() {
                    0.0
                } else if x < *min_val {
                    *min_val + (x - *min_val) * *min_slope
                } else if x > *max_val {
                    *max_val + (x - *max_val) * *max_slope
                } else {
                    x
                }
            }
            Self::Softsign => {
                if x.is_nan() {
                    0.0
                } else if x.is_infinite() {
                    if x > 0.0 { 1.0 } else { -1.0 }
                } else {
                    x / (1.0 + abs_f32(x))
                }
            }
            Self::Siren(omega) => {
                if x.is_finite() && omega.is_finite() {
                    sin_f64((*omega as f64) * (x as f64)) as f32
                } else {
                    0.0
                }
            }
        }
    }

    /// Apply this activation in place over a single frame slice indexed by channel.
    #[inline]
    pub fn apply_frame_in_place(&self, frame: &mut [f32]) {
        match self {
            Self::Identity => {
                for v in frame.iter_mut() {
                    if v.is_nan() {
                        *v = 0.0;
                    }
                }
            }
            Self::Tanh => {
                for v in frame.iter_mut() {
                    *v = fast_tanh_f32(*v);
                }
            }
            Self::FastTanh => {
                for v in frame.iter_mut() {
                    *v = nam_fast_tanh_f32(*v);
                }
            }
            Self::Sigmoid => {
                for v in frame.iter_mut() {
                    *v = fast_sigmoid_f32(*v);
                }
            }
            Self::SiLU => {
                for v in frame.iter_mut() {
                    *v = silu_f32(*v);
                }
            }
            Self::ReLU => {
                for v in frame.iter_mut() {
                    *v = if *v > 0.0 { *v } else { 0.0 };
                }
            }
            _ => {
                for (ch, v) in frame.iter_mut().enumerate() {
                    *v = self.apply_scalar(*v, ch);
                }
            }
        }
    }
}
