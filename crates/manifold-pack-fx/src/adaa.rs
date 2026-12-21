//! First-order antiderivative anti-aliasing for the pack's memoryless shapers.
//!
//! A shaper evaluated once per sample folds every harmonic above Nyquist back
//! into the audio band. Averaging the curve over the straight line between two
//! input samples instead removes most of that energy with no added latency
//! (Parker, Zavalishin & Le Bivic, "Reducing the aliasing of nonlinear
//! waveshaping using continuous-time convolution", DAFx-16). The average also
//! rolls off the top octave, so [`Emphasis`] lifts it beforehand; doing that
//! ahead of the curve keeps a clipper's ceiling exact.

use manifold_node::dsp_math::fast_tanh;

/// Below this input step the curve is nearly straight and two-point quadrature
/// beats a difference quotient, which would amplify rounding error.
const SMALL_STEP: f32 = 0.5;
/// `tanh_integral(3)`: from here on `fast_tanh` is exactly ±1.
const TANH_INTEGRAL_AT_LIMIT: f32 = 2.348_386_5;

/// Integral of [`fast_tanh`] from 0.
#[inline(always)]
fn tanh_integral(x: f32) -> f32 {
    let magnitude = x.abs();
    if magnitude >= 3.0 {
        magnitude - 3.0 + TANH_INTEGRAL_AT_LIMIT
    } else {
        let x2 = x * x;
        x2 * (1.0 / 18.0) + (4.0 / 3.0) * (x2 * (1.0 / 3.0)).ln_1p()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    Tanh,
    /// Unity gain through zero, negative half saturating earlier and softer.
    Tube,
    Arctangent,
    HardClip,
    Fold,
    Algebraic,
    SoftKnee,
}

/// Where the tube curve's negative half settles.
const TUBE_FLOOR: f32 = 0.8;
/// Asymmetric silicon/germanium diode positive and negative saturation ceilings
/// (index 6 `"Diode"` in the waveshaper catalog). Unity slope through 0 with strong
/// musical even harmonics (H2/H4) and zero DC offset at silence.
const DIODE_POS: f32 = 0.95;
const DIODE_NEG: f32 = 0.42;

impl Curve {
    pub fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Tube,
            2 => Self::Arctangent,
            3 => Self::HardClip,
            4 => Self::Fold,
            5 => Self::Algebraic,
            6 => Self::SoftKnee,
            _ => Self::Tanh,
        }
    }

    #[inline(always)]
    pub fn value(self, x: f32) -> f32 {
        match self {
            Self::Tanh => fast_tanh(x),
            Self::Tube if x >= 0.0 => fast_tanh(x),
            Self::Tube => TUBE_FLOOR * fast_tanh(x * (1.0 / TUBE_FLOOR)),
            Self::Arctangent => std::f32::consts::FRAC_2_PI * (x * 1.5).atan(),
            Self::HardClip => x.clamp(-1.0, 1.0),
            Self::Fold => {
                let magnitude = x.abs();
                let folded = if magnitude <= 1.0 {
                    magnitude
                } else {
                    (2.0 - magnitude).max(-1.0)
                };
                folded.copysign(x) * if folded < 0.0 { -1.0 } else { 1.0 }
            }
            Self::Algebraic => x / (1.0 + x * x).sqrt(),
            Self::SoftKnee if x >= 0.0 => DIODE_POS * fast_tanh(x * (1.0 / DIODE_POS)),
            Self::SoftKnee => DIODE_NEG * fast_tanh(x * (1.0 / DIODE_NEG)),
        }
    }

    #[inline(always)]
    fn integral(self, x: f32) -> f32 {
        match self {
            Self::Tanh => tanh_integral(x),
            Self::Tube if x >= 0.0 => tanh_integral(x),
            Self::Tube => TUBE_FLOOR * TUBE_FLOOR * tanh_integral(x * (1.0 / TUBE_FLOOR)),
            Self::Arctangent => {
                let scaled = 1.5 * x;
                std::f32::consts::FRAC_2_PI
                    * (x * scaled.atan() - (scaled * scaled).ln_1p() * (1.0 / 3.0))
            }
            Self::HardClip => {
                let magnitude = x.abs();
                if magnitude <= 1.0 {
                    0.5 * x * x
                } else {
                    magnitude - 0.5
                }
            }
            Self::Fold => {
                let magnitude = x.abs();
                if magnitude <= 1.0 {
                    0.5 * x * x
                } else if magnitude <= 3.0 {
                    2.0 * magnitude - 0.5 * x * x - 1.0
                } else {
                    3.5 - magnitude
                }
            }
            Self::Algebraic => (1.0 + x * x).sqrt(),
            Self::SoftKnee if x >= 0.0 => {
                DIODE_POS * DIODE_POS * tanh_integral(x * (1.0 / DIODE_POS))
            }
            Self::SoftKnee => DIODE_NEG * DIODE_NEG * tanh_integral(x * (1.0 / DIODE_NEG)),
        }
    }

    /// Mean of the curve over the straight line from `a` to `b`. `at_a` caches
    /// the integral at `a` between calls; `NAN` means it is not known.
    #[inline(always)]
    fn average(self, a: f32, b: f32, at_a: &mut f32) -> f32 {
        if self == Self::Algebraic {
            return (a + b) / ((1.0 + a * a).sqrt() + (1.0 + b * b).sqrt());
        }
        let step = b - a;
        let quadrature_limit = match self {
            Self::HardClip | Self::Fold => 0.01,
            _ => SMALL_STEP,
        };
        if step.abs() < quadrature_limit {
            *at_a = f32::NAN;
            let centre = 0.5 * (a + b);
            let reach = step * 0.288_675_13;
            return 0.5 * (self.value(centre - reach) + self.value(centre + reach));
        }
        let from = if at_a.is_nan() {
            self.integral(a)
        } else {
            *at_a
        };
        let to = self.integral(b);
        *at_a = to;
        (to - from) / step
    }
}

/// High shelf that undoes the top-octave droop of the averaging.
#[derive(Clone, Copy, Debug, Default)]
pub struct Emphasis {
    y: f32,
}

impl Emphasis {
    const LIFT: f32 = 0.3;

    #[inline(always)]
    pub fn process(&mut self, x: f32) -> f32 {
        self.y = (1.0 + Self::LIFT) * x - Self::LIFT * self.y;
        self.y
    }

    #[inline(always)]
    pub fn level(&self) -> f32 {
        self.y.abs()
    }
}

/// Two-ramp 2nd-order ADAA state (`f64` antiderivatives) for piecewise-linear
/// curves with sharp slope discontinuities (`Curve::Fold`).
///
/// Computes the exact continuous-time convolution with a 2-sample triangular
/// kernel `h2(t)` as the sum of two independent 1-sample half-ramps (Parker,
/// Zavalishin & Le Bivic, DAFx-16, eq. 24), avoiding any `1 / (x[n] - x[n-2])`
/// peak-reversal singularity.
#[derive(Clone, Copy, Debug)]
struct FoldAdaa2 {
    x1: f64,
    f1_1: f64,
    f2_1: f64,
    d1_prev: f64,
    dx_prev: f64,
    primed: bool,
}

impl FoldAdaa2 {
    const EPS: f64 = 1.0e-4;

    #[inline(always)]
    fn value_f64(x: f64) -> f64 {
        let m = x.abs();
        let folded = if m <= 1.0 { m } else { (2.0 - m).max(-1.0) };
        if x >= 0.0 { folded } else { -folded }
    }

    #[inline(always)]
    fn f1(x: f64) -> f64 {
        let m = x.abs();
        if m <= 1.0 {
            0.5 * m * m
        } else if m <= 3.0 {
            2.0 * m - 0.5 * m * m - 1.0
        } else {
            3.5 - m
        }
    }

    #[inline(always)]
    fn f2(x: f64) -> f64 {
        let m = x.abs();
        let v = if m <= 1.0 {
            m * m * m * (1.0 / 6.0)
        } else if m <= 3.0 {
            m * m - m * m * m * (1.0 / 6.0) - m + (1.0 / 3.0)
        } else {
            3.5 * m - 0.5 * m * m - (25.0 / 6.0)
        };
        if x >= 0.0 { v } else { -v }
    }

    fn new() -> Self {
        Self {
            x1: 0.0,
            f1_1: 0.0,
            f2_1: 0.0,
            d1_prev: 0.0,
            dx_prev: 0.0,
            primed: false,
        }
    }

    fn settle_at(&mut self, driven: f32) {
        let x = f64::from(driven);
        let f1 = Self::f1(x);
        self.x1 = x;
        self.f1_1 = f1;
        self.f2_1 = Self::f2(x);
        self.d1_prev = f1;
        self.dx_prev = 0.0;
        self.primed = true;
    }

    /// Two-point Gauss-Legendre quadrature for `int_0^1 u * f(x0 + u * dx) du`.
    #[inline(always)]
    fn left_ramp_small(x0: f64, dx: f64) -> f64 {
        const U1: f64 = 0.5 - 0.288_675_134_594_812_9;
        const U2: f64 = 0.5 + 0.288_675_134_594_812_9;
        0.5 * (U1 * Self::value_f64(x0 + U1 * dx) + U2 * Self::value_f64(x0 + U2 * dx))
    }

    /// Two-point Gauss-Legendre quadrature for `int_0^1 (1 - u) * f(x1 + u * dx) du`.
    #[inline(always)]
    fn right_ramp_small(x1: f64, dx: f64) -> f64 {
        const U1: f64 = 0.5 - 0.288_675_134_594_812_9;
        const U2: f64 = 0.5 + 0.288_675_134_594_812_9;
        0.5 * ((1.0 - U1) * Self::value_f64(x1 + U1 * dx)
            + (1.0 - U2) * Self::value_f64(x1 + U2 * dx))
    }

    #[inline(always)]
    fn process(&mut self, driven: f32) -> f32 {
        let x2 = f64::from(driven);
        let f1_2 = Self::f1(x2);
        let f2_2 = Self::f2(x2);
        if !self.primed {
            self.x1 = x2;
            self.f1_1 = f1_2;
            self.f2_1 = f2_2;
            self.d1_prev = f1_2;
            self.dx_prev = 0.0;
            self.primed = true;
            return Self::value_f64(x2) as f32;
        }
        let dx_curr = x2 - self.x1;
        let (d1_curr, right_ramp) = if dx_curr.abs() >= Self::EPS {
            let d1 = (f2_2 - self.f2_1) / dx_curr;
            (d1, (d1 - self.f1_1) / dx_curr)
        } else {
            let mid = 0.5 * (self.x1 + x2);
            (Self::f1(mid), Self::right_ramp_small(self.x1, dx_curr))
        };
        let left_ramp = if self.dx_prev.abs() >= Self::EPS {
            (self.f1_1 - self.d1_prev) / self.dx_prev
        } else {
            let x0 = self.x1 - self.dx_prev;
            Self::left_ramp_small(x0, self.dx_prev)
        };
        let out = left_ramp + right_ramp;
        self.x1 = x2;
        self.f1_1 = f1_2;
        self.f2_1 = f2_2;
        self.d1_prev = d1_curr;
        self.dx_prev = dx_curr;
        out as f32
    }
}

/// One channel of anti-aliased waveshaping.
#[derive(Clone, Copy, Debug)]
pub struct Shaper {
    emphasis: Emphasis,
    previous: f32,
    integral: f32,
    fold_adaa2: FoldAdaa2,
    curve: Curve,
}

impl Shaper {
    pub fn new() -> Self {
        Self {
            emphasis: Emphasis::default(),
            previous: 0.0,
            integral: f32::NAN,
            fold_adaa2: FoldAdaa2::new(),
            curve: Curve::Tanh,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Rest at a constant input, so a biased shaper starts without a step.
    pub fn settle_at(&mut self, driven: f32) {
        self.emphasis = Emphasis::default();
        self.previous = driven;
        self.integral = f32::NAN;
        self.fold_adaa2.settle_at(driven);
    }

    /// Shape `signal * gain + offset`.
    #[inline(always)]
    pub fn process(&mut self, curve: Curve, signal: f32, gain: f32, offset: f32) -> f32 {
        if curve != self.curve {
            self.curve = curve;
            self.integral = f32::NAN;
            if curve == Curve::Fold {
                self.fold_adaa2.settle_at(self.previous);
            }
        }
        let driven = self.emphasis.process(signal) * gain + offset;
        let shaped = if curve == Curve::Fold {
            self.fold_adaa2.process(driven)
        } else {
            curve.average(self.previous, driven, &mut self.integral)
        };
        self.previous = driven;
        shaped
    }

    #[inline(always)]
    pub fn level(&self) -> f32 {
        self.emphasis.level()
    }
}

impl Default for Shaper {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CURVES: [Curve; 7] = [
        Curve::Tanh,
        Curve::Tube,
        Curve::Arctangent,
        Curve::HardClip,
        Curve::Fold,
        Curve::Algebraic,
        Curve::SoftKnee,
    ];

    #[test]
    fn averages_match_brute_force_integration() {
        for curve in CURVES {
            for (a, b) in [
                (-0.1, 0.1),
                (0.3, 0.9),
                (-1.4, 2.2),
                (2.9, 3.4),
                (-40.0, 37.0),
                (0.7, 0.7),
                (-5.0, -4.9),
            ] {
                let steps = 20_000;
                let mean = (0..steps)
                    .map(|i| {
                        let t = (i as f32 + 0.5) / steps as f32;
                        f64::from(curve.value(a + (b - a) * t))
                    })
                    .sum::<f64>()
                    / f64::from(steps);
                let got = curve.average(a, b, &mut f32::NAN.clone());
                assert!(
                    (f64::from(got) - mean).abs() < 2e-3,
                    "{curve:?} over {a}..{b}: {got} vs {mean}"
                );
            }
        }
    }

    /// Audible fold-back: energy below 10 kHz that is not on the harmonic
    /// series, relative to the whole series, in dB.
    fn alias_db(signal: &[f32], cycles: usize) -> f64 {
        let n = signal.len();
        let ceiling = n * 10 / 48;
        let power = |bin: usize| {
            let w = std::f64::consts::TAU * bin as f64 / n as f64;
            let (mut s, mut c) = (0.0, 0.0);
            for (i, &x) in signal.iter().enumerate() {
                let (sin, cos) = (w * i as f64).sin_cos();
                s += f64::from(x) * sin;
                c += f64::from(x) * cos;
            }
            s * s + c * c
        };
        let (mut harmonic, mut folded) = (0.0, 1e-12);
        for bin in 1..ceiling {
            if bin % cycles == 0 {
                harmonic += power(bin);
            } else {
                folded += power(bin);
            }
        }
        10.0 * (folded / harmonic).log10()
    }

    #[test]
    fn every_curve_folds_back_less_than_the_plain_shaper() {
        let n = 4096;
        let cycles = 107; // 1254 Hz at 48 kHz
        let sine = |i: usize| (std::f64::consts::TAU * (cycles * i) as f64 / n as f64).sin() as f32;
        for curve in CURVES {
            let mut shaper = Shaper::new();
            let smooth: Vec<f32> = (0..2 * n)
                .map(|i| shaper.process(curve, sine(i % n), 8.0, 0.0))
                .skip(n)
                .collect();
            let plain: Vec<f32> = (0..n).map(|i| curve.value(8.0 * sine(i))).collect();
            let (before, after) = (alias_db(&plain, cycles), alias_db(&smooth, cycles));
            assert!(
                after < before - 12.0,
                "{curve:?}: {before:.1} dB plain, {after:.1} dB anti-aliased"
            );
        }
    }

    #[test]
    fn fold_adaa2_handles_singularities_and_crushes_hf_aliasing() {
        // Constant, near-zero, and peak-reversal sequences must stay finite with zero DC drift.
        let mut adaa = FoldAdaa2::new();
        adaa.settle_at(0.4);
        for _ in 0..64 {
            let y = adaa.process(0.4);
            assert!(y.is_finite());
            assert!((y - Curve::Fold.value(0.4)).abs() < 1e-6);
        }
        for &x in &[
            0.0f32, 2.5, 0.0, 2.5, 0.000_01, 0.0, -10.0, 10.0, -10.0, 1.0, 1.000_001, 1.0,
        ] {
            let y = adaa.process(x);
            assert!(y.is_finite() && y.abs() <= 1.001, "x={x} -> y={y}");
        }

        // Compare 1x naive Fold vs ADAA1 vs ADAA2 on 5 kHz and 7.5 kHz sines at +20 dB (gain=10).
        let n = 4096;
        for (cycles, label) in [(427usize, "5.0 kHz"), (641usize, "7.5 kHz")] {
            let sine =
                |i: usize| (std::f64::consts::TAU * (cycles * i) as f64 / n as f64).sin() as f32;
            let plain: Vec<f32> = (0..n).map(|i| Curve::Fold.value(10.0 * sine(i))).collect();
            let mut adaa1_prev = 0.0f32;
            let mut adaa1_int = f32::NAN;
            let adaa1: Vec<f32> = (0..2 * n)
                .map(|i| {
                    let d = 10.0 * sine(i % n);
                    let y = Curve::Fold.average(adaa1_prev, d, &mut adaa1_int);
                    adaa1_prev = d;
                    y
                })
                .skip(n)
                .collect();
            let mut adaa2 = FoldAdaa2::new();
            let adaa2_out: Vec<f32> = (0..2 * n)
                .map(|i| adaa2.process(10.0 * sine(i % n)))
                .skip(n)
                .collect();
            let db_plain = alias_db(&plain, cycles);
            let db_adaa1 = alias_db(&adaa1, cycles);
            let db_adaa2 = alias_db(&adaa2_out, cycles);
            assert!(
                db_adaa2 < db_plain - 20.0,
                "Fold {label}: plain={db_plain:.2} dB, adaa1={db_adaa1:.2} dB, adaa2={db_adaa2:.2} dB"
            );
            assert!(
                db_adaa2 < db_adaa1 - 7.0,
                "Fold {label} ADAA2 must beat ADAA1 by >=7 dB: adaa1={db_adaa1:.2} dB, adaa2={db_adaa2:.2} dB"
            );
        }
    }
}
