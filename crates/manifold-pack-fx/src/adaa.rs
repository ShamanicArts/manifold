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

/// One channel of anti-aliased waveshaping.
#[derive(Clone, Copy, Debug)]
pub struct Shaper {
    emphasis: Emphasis,
    previous: f32,
    integral: f32,
    curve: Curve,
}

impl Shaper {
    pub fn new() -> Self {
        Self {
            emphasis: Emphasis::default(),
            previous: 0.0,
            integral: f32::NAN,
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
    }

    /// Shape `signal * gain + offset`.
    #[inline(always)]
    pub fn process(&mut self, curve: Curve, signal: f32, gain: f32, offset: f32) -> f32 {
        if curve != self.curve {
            self.curve = curve;
            self.integral = f32::NAN;
        }
        let driven = self.emphasis.process(signal) * gain + offset;
        let shaped = curve.average(self.previous, driven, &mut self.integral);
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
}
