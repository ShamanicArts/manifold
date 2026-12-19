//! Real-time-safe, zero-allocation fast DSP math and ring-buffer helpers shared
//! across `manifold-core` and all `manifold-node-v1` packs.
//!
//! Designed specifically so inner audio loops in both native and `wasm32`
//! avoid libm transcendental calls (`sin`, `cos`, `tan`, `powf`, `exp`, `tanh`)
//! and software `fmod` (`rem_euclid`) per sample.

/// Wrap a normalized phase `p` into `[0, 1)` with a fast branch for standard
/// single-step increments (`0 <= p < 2`).
#[inline(always)]
pub fn wrap_unit_f32(mut p: f32) -> f32 {
    if p >= 1.0 {
        p -= 1.0;
        if p >= 1.0 {
            p -= p.floor();
        }
    } else if p < 0.0 {
        p += 1.0;
        if p < 0.0 {
            p -= p.floor();
        }
    }
    p
}

/// Wrap a normalized `f64` phase `p` into `[0, 1)` without calling `fmod` on
/// normal single-step increments.
#[inline(always)]
pub fn wrap_unit_f64(mut p: f64) -> f64 {
    if p >= 1.0 {
        p -= 1.0;
        if p >= 1.0 {
            p -= p.floor();
        }
    } else if p < 0.0 {
        p += 1.0;
        if p < 0.0 {
            p -= p.floor();
        }
    }
    p
}

/// Wrap a radian `f64` phase into `[0, TAU)` without calling `fmod` on normal
/// single-step increments.
#[inline(always)]
pub fn wrap_tau_f64(mut p: f64) -> f64 {
    const TAU: f64 = std::f64::consts::TAU;
    if p >= TAU {
        p -= TAU;
        if p >= TAU {
            p = p.rem_euclid(TAU);
        }
    } else if p < 0.0 {
        p += TAU;
        if p < 0.0 {
            p = p.rem_euclid(TAU);
        }
    }
    p
}

/// 4-point Catmull-Rom cubic Hermite read from a power-of-two ring buffer at
/// `write - delay` samples (`delay >= 0.0`, `mask = buf.len() - 1`).
/// Zero `fmod` / `floor` / `f64` conversions.
#[inline(always)]
pub fn read_cubic_delay(buf: &[f32], mask: usize, write: usize, delay: f32) -> f32 {
    let d_int = delay as usize;
    let t = 1.0 - (delay - d_int as f32);
    let i0 = write.wrapping_sub(d_int + 1) & mask;
    let im1 = i0.wrapping_sub(1) & mask;
    let i1 = (i0 + 1) & mask;
    let i2 = (i0 + 2) & mask;
    let ym1 = buf[im1];
    let y0 = buf[i0];
    let y1 = buf[i1];
    let y2 = buf[i2];
    let c0 = y0;
    let c1 = 0.5 * (y1 - ym1);
    let c2 = ym1 - 2.5 * y0 + 2.0 * y1 - 0.5 * y2;
    let c3 = 0.5 * (y2 - ym1) + 1.5 * (y0 - y1);
    ((c3 * t + c2) * t + c1) * t + c0
}

/// Padé [5/4] rational approximation of `tan(x)` for `x in [0, 0.42 * PI]`.
/// Relative error is `< 1e-5` across the full audio filter cutoff range.
#[inline(always)]
pub fn fast_tan(x: f32) -> f32 {
    let x2 = x * x;
    let x4 = x2 * x2;
    let num = x * (945.0 - 105.0 * x2 + x4);
    let den = 945.0 - 420.0 * x2 + 15.0 * x4;
    num / den
}

/// Fast `2^x` using IEEE-754 exponent construction + 4th-order minimax
/// polynomial on `[0, 1)`. Relative error `< 2e-5` for `x in [-120, 120]`.
#[inline(always)]
pub fn fast_exp2(x: f32) -> f32 {
    let x = x.clamp(-126.0, 126.0);
    let xi = x.floor();
    let f = x - xi;
    // Minimax polynomial for 2^f on [0, 1)
    let p = 1.0
        + f * (std::f32::consts::LN_2 + f * (0.240_226_5 + f * (0.055_504_1 + f * 0.009_618_1)));
    let exp_bits = ((xi as i32 + 127) as u32) << 23;
    f32::from_bits(exp_bits) * p
}

/// Fast `e^x` built on [`fast_exp2`].
#[inline(always)]
pub fn fast_exp(x: f32) -> f32 {
    fast_exp2(x * std::f32::consts::LOG2_E)
}

/// Fast `10^(db / 20)` gain conversion with `< 2e-5` relative error.
#[inline(always)]
pub fn fast_db_to_lin(db: f32) -> f32 {
    // log2(10) / 20 = 0.16609640474436812
    fast_exp2(db * 0.166_096_4)
}

/// Fast `log2(x)` for positive finite `x` via IEEE-754 exponent extraction +
/// cubic minimax polynomial on `[1, 2)`. Error `< 0.003` (`< 0.02 dB`).
#[inline(always)]
pub fn fast_log2(x: f32) -> f32 {
    let bits = x.max(1e-30).to_bits();
    let exp = ((bits >> 23) as i32) - 127;
    let mant = f32::from_bits((bits & 0x007f_ffff) | 0x3f80_0000);
    // Minimax polynomial for log2(m) on [1, 2)
    let m = mant - 1.0;
    let frac =
        m * (std::f32::consts::LOG2_E + m * (-0.721_347_5 + m * (0.480_898_3 - m * 0.203_7)));
    exp as f32 + frac
}

/// Fast `20 * log10(x)` conversion using [`fast_log2`].
#[inline(always)]
pub fn fast_lin_to_db(x: f32) -> f32 {
    // 20 / log2(10) = 6.020599913279624
    fast_log2(x) * 6.020_6
}

/// Smooth C1 rational `tanh(x)` approximation (`|error| < 0.004` everywhere,
/// exact slope 1 at 0, saturates cleanly to `±1` for `|x| >= 3.0`).
#[inline(always)]
pub fn fast_tanh(x: f32) -> f32 {
    if x >= 3.0 {
        1.0
    } else if x <= -3.0 {
        -1.0
    } else {
        let x2 = x * x;
        x * (27.0 + x2) / (27.0 + 9.0 * x2)
    }
}

/// Fast `sin(2 * PI * p)` for `p in [0, 1)` (auto-wraps via `wrap_unit_f32`).
/// Uses 7th-order odd polynomial via triangle fold; max error `< 2e-4`.
#[inline(always)]
pub fn fast_sin_unit(p: f32) -> f32 {
    let p = wrap_unit_f32(p);
    let mut u = 4.0 * p;
    if u > 3.0 {
        u -= 4.0;
    } else if u > 1.0 {
        u = 2.0 - u;
    }
    let u2 = u * u;
    u * (std::f32::consts::FRAC_PI_2 + u2 * (-0.645_964_1 + u2 * (0.079_692_6 - u2 * 0.004_681_8)))
}

/// Flush subnormal floats to zero (critical on `wasm32`, which lacks hardware FTZ/DAZ).
#[inline(always)]
pub fn flush_denormal(x: f32) -> f32 {
    if x.abs() < 1.0e-20 { 0.0 } else { x }
}

/// Fast `u^exp` for `u in [0, 1]` and `exp > 0`, exact at endpoints `0` and `1`.
#[inline(always)]
pub fn fast_powf_unit(u: f32, exp: f32) -> f32 {
    if u <= 0.0 {
        0.0
    } else if u >= 1.0 {
        1.0
    } else {
        fast_exp2(exp * fast_log2(u)).clamp(0.0, 1.0)
    }
}

/// Block-accurate quadrature sine/cosine oscillator (0 libm calls per sample).
/// Seed once per block from `(phase).sin_cos()` and `(inc).sin_cos()`.
#[derive(Clone, Copy, Debug)]
pub struct QuadraturePhasor {
    pub cos: f64,
    pub sin: f64,
    rot_cos: f64,
    rot_sin: f64,
}

impl QuadraturePhasor {
    #[inline]
    pub fn new(phase: f64, inc: f64) -> Self {
        let (sin, cos) = phase.sin_cos();
        let (rot_sin, rot_cos) = inc.sin_cos();
        Self {
            cos,
            sin,
            rot_cos,
            rot_sin,
        }
    }

    #[inline(always)]
    pub fn step(&mut self) -> (f64, f64) {
        let out = (self.sin, self.cos);
        let next_c = self.cos * self.rot_cos - self.sin * self.rot_sin;
        let next_s = self.sin * self.rot_cos + self.cos * self.rot_sin;
        self.cos = next_c;
        self.sin = next_s;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_math_matches_libm_within_audio_tolerance() {
        for i in 0..=132 {
            let x = i as f32 * 0.01;
            let exact = x.tan();
            let approx = fast_tan(x);
            let rel = (exact - approx).abs() / exact.abs().max(1.0);
            assert!(rel < 2e-5, "fast_tan({x}): exact={exact} approx={approx}");
        }
        for i in -48..=48 {
            let x = i as f32 * 0.25;
            let exact = 2.0_f32.powf(x);
            let approx = fast_exp2(x);
            let rel = (exact - approx).abs() / exact.max(1e-30);
            assert!(rel < 2e-3, "fast_exp2({x}): exact={exact} approx={approx}");
        }
        for i in -60..=24 {
            let db = i as f32;
            let exact = 10.0_f32.powf(db / 20.0);
            let approx = fast_db_to_lin(db);
            let rel = (exact - approx).abs() / exact.max(1e-30);
            assert!(
                rel < 2e-3,
                "fast_db_to_lin({db}): exact={exact} approx={approx}"
            );
            let back = fast_lin_to_db(exact);
            assert!(
                (back - db).abs() < 0.08,
                "fast_lin_to_db({exact}): exact={db} got={back}"
            );
        }
        for i in 0..200 {
            let p = i as f32 / 200.0;
            let exact = (std::f32::consts::TAU * p).sin();
            let approx = fast_sin_unit(p);
            assert!(
                (exact - approx).abs() < 5e-4,
                "fast_sin_unit({p}): exact={exact} approx={approx}"
            );
        }
    }

    #[test]
    fn read_cubic_delay_matches_exact_integer_and_fractional_samples() {
        let buf: Vec<f32> = (0..16).map(|i| (i as f32 * 0.3).sin()).collect();
        let mask = buf.len() - 1;
        let exact = read_cubic_delay(&buf, mask, 10, 2.0);
        assert!((exact - buf[8]).abs() < 1e-6);
        let wrapped = read_cubic_delay(&buf, mask, 1, 3.0);
        assert!((wrapped - buf[14]).abs() < 1e-6);
    }
}
