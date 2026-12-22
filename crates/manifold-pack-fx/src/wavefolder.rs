//! West-Coast multi-stage wavefolder (`Wavefolder`).
//!
//! 4 classic wavefolding topologies with pre-fold `symmetry` DC bias (sweeping
//! cleanly between odd-only and even+odd harmonics), 5 Hz post-fold DC blocker,
//! TPT post-fold tone damping, and optional 2x/4x oversampling in `pack.rs`:
//! - `0: Buchla` — smooth sinusoidal folding stages (Buchla 259 liquid timbre)
//! - `1: Serge` — sharp triangle/Lockhart folding stages (aggressive metallic bite)
//! - `2: Chebyshev` — continuous harmonic polynomial sculpting (`T1..T5`)
//! - `3: Asymmetric` — full-wave rectified octave-doubling fold
//!
//! Zero heap allocations in `process`.

use std::f32::consts::{PI, TAU};

pub const PARAM_COUNT: usize = 5;
pub const NUM_TOPOLOGIES: usize = 4;

pub const DEFAULTS: [f32; PARAM_COUNT] = [
    0.0,     // 0: topology (0=Buchla, 1=Serge, 2=Chebyshev, 3=Asymmetric)
    2.5,     // 1: folds (1..8 continuous folding drive)
    0.0,     // 2: symmetry (-1..1 pre-fold DC offset for even/odd harmonic tilt)
    14000.0, // 3: dampHz (1000..20000 post-fold tone tame)
    1.0,     // 4: mix (0..1)
];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let idx = id as usize;
    if idx >= PARAM_COUNT {
        return false;
    }
    params[idx] = match id {
        0 => value.round().clamp(0.0, (NUM_TOPOLOGIES - 1) as f32),
        1 => value.clamp(1.0, 8.0),
        2 => value.clamp(-1.0, 1.0),
        3 => value.clamp(1000.0, 20_000.0),
        4 => value.clamp(0.0, 1.0),
        _ => return false,
    };
    true
}

use crate::adaa::Emphasis;
use manifold_node::dsp_math::{fast_sin_unit, fast_tanh};

/// `sin(x * PI / 2)`: one quarter turn per unit, the natural scale of a folder.
#[inline(always)]
fn quarter_sine(x: f32) -> f32 {
    fast_sin_unit(x * 0.25)
}

#[inline(always)]
fn triangle_fold(x: f32) -> f32 {
    // Periodic triangle wavefolding into [-1, 1] with smooth corner rounding.
    let turns = (x + 1.0) * 0.25;
    let m = (turns - turns.floor()) * 4.0;
    let tri = 1.0 - (m - 2.0).abs();
    // Slight sinusoidal rounding keeps Serge folds musical without harsh digital edges
    fast_tanh(tri * 1.15) * (1.0 / 0.817_754_1)
}

#[inline]
fn fold_raw(topology: usize, x: f32, folds: f32, symmetry: f32) -> f32 {
    let biased = x * folds + symmetry * 0.85;
    match topology {
        1 => {
            // Serge: sharp multi-pass triangle fold
            triangle_fold(biased)
        }
        2 => {
            // Chebyshev harmonic polynomial mix driven continuously by `folds` (1..8)
            let u = (x + symmetry * 0.45).clamp(-1.5, 1.5);
            let u_clamped = fast_tanh(u);
            let t1 = u_clamped;
            let t2 = 2.0 * u_clamped * u_clamped - 1.0;
            let t3 = 4.0 * u_clamped * u_clamped * u_clamped - 3.0 * u_clamped;
            let t4 = 2.0 * t2 * t2 - 1.0;
            let t5 = 2.0 * u_clamped * t4 - t3;
            let k = ((folds - 1.0) / 7.0).clamp(0.0, 1.0);
            let even = symmetry.abs();
            let out = t1 * (1.0 - 0.55 * k)
                + t3 * (0.65 * k)
                + t5 * (0.55 * k * k)
                + (t2 * 0.45 + t4 * 0.35 * k) * even;
            fast_tanh(out)
        }
        3 => {
            // Asymmetric octave-doubling rectifier + sinusoidal fold
            let rect = (2.0 * biased.abs() - 1.0).clamp(-6.0, 6.0);
            quarter_sine(rect * 0.85)
        }
        _ => {
            // Buchla 259: smooth cascaded sinusoidal folding
            let s1 = quarter_sine(biased);
            let extra = ((folds - 1.0) * 0.12).clamp(0.0, 0.85);
            let s2 = quarter_sine(s1 * (1.0 + extra * 1.6));
            s1 * (1.0 - extra * 0.5) + s2 * (extra * 0.5)
        }
    }
}

/// Evaluate the pure memoryless **static transfer** wavefolding curve (`fold_raw`)
/// for input sample `x`.
///
/// # Scope & Non-Equivalence
/// This is an analytical **static transfer** query for visualization only. It
/// intentionally ignores drive history, parameter smoothing, ADAA / antiderivative
/// integration, oversampling, the 5 Hz DC blocker, and post-fold TPT tone damping,
/// and makes no claim of sample-accurate equivalence to [`Wavefolder::process_planar`].
///
/// # Domain & Guards
/// - `topology`: `0 = Buchla`, `1 = Serge`, `2 = Chebyshev`, `3 = Asymmetric`;
///   values `>= NUM_TOPOLOGIES` clamp to `NUM_TOPOLOGIES - 1` (`3`), matching
///   [`Wavefolder::process_planar`] and [`set_value`].
/// - `x`: any finite input sample (standard transfer plot domain is `[-1.0, 1.0]`).
/// - `folds`: clamped to `[1.0, 8.0]`.
/// - `symmetry`: clamped to `[-1.0, 1.0]`.
/// - Any non-finite input (`x`, `folds`, `symmetry`) or non-finite result returns `0.0`.
#[inline]
pub fn eval_static_transfer(topology: usize, x: f32, folds: f32, symmetry: f32) -> f32 {
    if !x.is_finite() || !folds.is_finite() || !symmetry.is_finite() {
        return 0.0;
    }
    let topo = topology.min(NUM_TOPOLOGIES - 1);
    let f = folds.clamp(1.0, 8.0);
    let s = symmetry.clamp(-1.0, 1.0);
    let y = fold_raw(topo, x, f, s);
    if y.is_finite() { y } else { 0.0 }
}

/// Evaluate the zero-centered pure memoryless **static transfer** wavefolding curve
/// `eval_static_transfer(topology, x, folds, symmetry) - eval_static_transfer(topology, 0.0, folds, symmetry)`.
///
/// Matches the zero-rest DC-offset subtraction (`zero_offset = fold_raw(topology, 0.0, ...)`)
/// applied before the stateful DC blocker and damping stages in [`Wavefolder::process_planar`],
/// guaranteeing `x = 0.0 -> 0.0` for all topologies and symmetries. Ignores ADAA, smoothing,
/// oversampling, DC blocker history, and damping. Any non-finite input or result returns `0.0`.
#[inline]
pub fn eval_static_transfer_zero_centered(
    topology: usize,
    x: f32,
    folds: f32,
    symmetry: f32,
) -> f32 {
    if !x.is_finite() || !folds.is_finite() || !symmetry.is_finite() {
        return 0.0;
    }
    let topo = topology.min(NUM_TOPOLOGIES - 1);
    let f = folds.clamp(1.0, 8.0);
    let s = symmetry.clamp(-1.0, 1.0);
    let y = fold_raw(topo, x, f, s) - fold_raw(topo, 0.0, f, s);
    if y.is_finite() { y } else { 0.0 }
}

/// Sample the mixed **static transfer** curve into a caller-owned slice `out` with
/// **zero allocation** and zero processor state mutation.
///
/// For `N = out.len()`:
/// - `N == 0`: no-op.
/// - `N == 1`: evaluates center `x = 0.0` (`out[0] = 0.0` for finite parameters).
/// - `N >= 2`: evaluates uniformly spaced `x_i = -1.0 + 2.0 * i / (N - 1)` across `[-1.0, 1.0]`,
///   writing `x_i * (1.0 - mix) + eval_static_transfer_zero_centered(topo, x_i, folds, symmetry) * mix`.
///
/// Parameters clamp to factory bounds (`topology` to `0..=3`, `folds` to `1..=8`,
/// `symmetry` to `-1..=1`, `mix` to `0..=1`). If `folds`, `symmetry`, or `mix` is non-finite,
/// fills `out` with `0.0`. Strictly a static transfer curve — ignores drive history, smoothing,
/// ADAA, oversampling, DC blocker, and post-fold tone damping.
pub fn sample_static_transfer_curve(
    topology: usize,
    folds: f32,
    symmetry: f32,
    mix: f32,
    out: &mut [f32],
) {
    let n = out.len();
    if n == 0 {
        return;
    }
    if !folds.is_finite() || !symmetry.is_finite() || !mix.is_finite() {
        out.fill(0.0);
        return;
    }
    let topo = topology.min(NUM_TOPOLOGIES - 1);
    let f = folds.clamp(1.0, 8.0);
    let s = symmetry.clamp(-1.0, 1.0);
    let m = mix.clamp(0.0, 1.0);
    let dry = 1.0 - m;
    let zero_offset = fold_raw(topo, 0.0, f, s);
    if !zero_offset.is_finite() {
        out.fill(0.0);
        return;
    }
    if n == 1 {
        let wet = fold_raw(topo, 0.0, f, s) - zero_offset;
        let y = wet * m;
        out[0] = if y.is_finite() { y } else { 0.0 };
        return;
    }
    let inv_last = 1.0 / (n - 1) as f32;
    for (i, slot) in out.iter_mut().enumerate() {
        let x = -1.0 + 2.0 * (i as f32) * inv_last;
        let wet = fold_raw(topo, x, f, s) - zero_offset;
        let y = x * dry + wet * m;
        *slot = if y.is_finite() { y } else { 0.0 };
    }
}

/// Most folder evaluations one output sample may cost.
const MAX_POINTS: usize = 8;

/// Mean of the folder over the straight line between two inputs. Deep folds turn
/// one input step into several periods of the curve, so a single evaluation per
/// sample aliases heavily; steep passages get more points, quiet ones stay cheap.
#[inline(always)]
fn fold_between(topology: usize, from: f32, to: f32, folds: f32, symmetry: f32) -> f32 {
    let step = to - from;
    let points = ((step.abs() * folds * 3.0) as usize + 1).min(MAX_POINTS);
    if points == 1 {
        return fold_raw(topology, 0.5 * (from + to), folds, symmetry);
    }
    let stride = step / points as f32;
    let mut sum = 0.0;
    for point in 0..points {
        sum += fold_raw(
            topology,
            from + stride * (point as f32 + 0.5),
            folds,
            symmetry,
        );
    }
    sum / points as f32
}

/// Closed-form 2nd-order antiderivative anti-aliasing (Parker, Zavalishin & Le Bivic,
/// DAFx-16) for `f(u) = sin(u * PI / 2)` (Buchla 259 sinusoidal folder).
///
/// Uses `f64` antiderivatives `F1(u) = -cos(w*u)/w` and `F2(u) = -sin(w*u)/w^2` so
/// second-order finite differences stay numerically exact down to `|du| < 1e-5` with
/// zero extra latency beyond 1 sample and no brute-force quadrature loop.
#[derive(Clone, Copy, Default)]
struct QuarterSineAdaa2 {
    x1: f64,
    x2: f64,
    f2_1: f64,
    d1_prev: f64,
    primed: bool,
}

impl QuarterSineAdaa2 {
    const W: f64 = std::f64::consts::FRAC_PI_2;
    const INV_W: f64 = std::f64::consts::FRAC_2_PI;
    const INV_W2: f64 = Self::INV_W * Self::INV_W;

    #[inline(always)]
    fn process(&mut self, u: f32) -> f32 {
        let x0 = f64::from(u);
        let (s0, c0) = (Self::W * x0).sin_cos();
        let f2_0 = -s0 * Self::INV_W2;
        if !self.primed {
            self.primed = true;
            self.x1 = x0;
            self.x2 = x0;
            self.f2_1 = f2_0;
            self.d1_prev = -c0 * Self::INV_W;
            return s0 as f32;
        }
        let dx1 = x0 - self.x1;
        let d1_0 = if dx1.abs() > 1e-5 {
            (f2_0 - self.f2_1) / dx1
        } else {
            let mid = 0.5 * (x0 + self.x1);
            -(Self::W * mid).cos() * Self::INV_W
        };
        let dx2 = x0 - self.x2;
        let out = if dx2.abs() > 1e-5 {
            2.0 * (d1_0 - self.d1_prev) / dx2
        } else if dx1.abs() > 1e-5 {
            let f1_1 = -(Self::W * self.x1).cos() * Self::INV_W;
            2.0 * (f2_0 - self.f2_1 - dx1 * f1_1) / (dx1 * dx1)
        } else {
            (Self::W * self.x1).sin()
        };
        self.x2 = self.x1;
        self.x1 = x0;
        self.f2_1 = f2_0;
        self.d1_prev = d1_0;
        out as f32
    }
}

/// Two-stage cascaded Buchla 259 sinusoidal folder with closed-form ADAA2 on both stages
/// and 1-sample phase alignment between stage 1 and stage 2.
#[derive(Clone, Copy, Default)]
struct BuchlaAdaa2 {
    stage1: QuarterSineAdaa2,
    stage2: QuarterSineAdaa2,
    s1_prev: f32,
    primed: bool,
}

impl BuchlaAdaa2 {
    #[inline(always)]
    fn process(&mut self, x: f32, folds: f32, symmetry: f32) -> f32 {
        let biased = x * folds + symmetry * 0.85;
        let s1 = self.stage1.process(biased);
        let extra = ((folds - 1.0) * 0.12).clamp(0.0, 0.85);
        let s2 = self.stage2.process(s1 * (1.0 + extra * 1.6));
        let s1_aligned = if self.primed { self.s1_prev } else { s1 };
        self.s1_prev = s1;
        self.primed = true;
        s1_aligned * (1.0 - extra * 0.5) + s2 * (extra * 0.5)
    }
}

pub struct Wavefolder {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    folds: f32,
    symmetry: f32,
    mix: f32,
    smooth: f32,
    emphasis: [Emphasis; 2],
    previous: [f32; 2],
    buchla: [BuchlaAdaa2; 2],
    dc_x: [f32; 2],
    dc_y: [f32; 2],
    dc_r: f32,
    lp: [f32; 2],
    cached_damp_hz: f32,
    lp_k: f32,
}

impl Wavefolder {
    pub fn new(sample_rate: f32, initial: [f32; PARAM_COUNT]) -> Self {
        let sr = sample_rate.max(1.0);
        let smooth = (1.0 - (-1.0 / (0.010 * sr)).exp()).clamp(1e-5, 1.0);
        let dc_r = (1.0 - (TAU * 5.0 / sr)).clamp(0.9, 0.9999);
        let mut target = DEFAULTS;
        for (i, &v) in initial.iter().enumerate() {
            let _ = set_value(&mut target, i as u32, v);
        }
        let lp_k = Self::lp_coeff(target[3], sr);
        Self {
            sample_rate: sr,
            target,
            folds: target[1],
            symmetry: target[2],
            mix: target[4],
            smooth,
            emphasis: [Emphasis::default(); 2],
            previous: [0.0; 2],
            buchla: [BuchlaAdaa2::default(); 2],
            dc_x: [0.0; 2],
            dc_y: [0.0; 2],
            dc_r,
            lp: [0.0; 2],
            cached_damp_hz: target[3],
            lp_k,
        }
    }

    #[inline]
    fn lp_coeff(hz: f32, sr: f32) -> f32 {
        let g = (PI * hz.min(sr * 0.45) / sr).tan();
        g / (1.0 + g)
    }

    pub fn is_bypassed(&self) -> bool {
        self.mix <= 1e-5 && self.target[4] <= 1e-5
    }

    pub fn is_state_silent(&self) -> bool {
        self.previous.iter().all(|v| v.abs() < 1e-7)
            && self.buchla.iter().all(|b| b.s1_prev.abs() < 1e-7)
            && self.dc_x.iter().all(|v| v.abs() < 1e-7)
            && self.dc_y.iter().all(|v| v.abs() < 1e-7)
            && self.lp.iter().all(|v| v.abs() < 1e-7)
    }

    pub fn snap_idle(&mut self) {
        self.folds = self.target[1];
        self.symmetry = self.target[2];
        self.mix = self.target[4];
        self.emphasis = [Emphasis::default(); 2];
        self.previous = [0.0; 2];
        self.buchla = [BuchlaAdaa2::default(); 2];
        self.dc_x = [0.0; 2];
        self.dc_y = [0.0; 2];
        self.lp = [0.0; 2];
    }

    #[inline]
    fn flush_states(&mut self) {
        for ch in 0..2 {
            if self.emphasis[ch].level() < 1e-20 {
                self.emphasis[ch] = Emphasis::default();
            }
            self.dc_x[ch] = manifold_node::dsp_math::flush_denormal(self.dc_x[ch]);
            self.dc_y[ch] = manifold_node::dsp_math::flush_denormal(self.dc_y[ch]);
            self.lp[ch] = manifold_node::dsp_math::flush_denormal(self.lp[ch]);
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.emphasis = [Emphasis::default(); 2];
        self.previous = [0.0; 2];
        self.buchla = [BuchlaAdaa2::default(); 2];
        self.dc_x = [0.0; 2];
        self.dc_y = [0.0; 2];
        self.lp = [0.0; 2];
        self.folds = self.target[1];
        self.symmetry = self.target[2];
        self.mix = self.target[4];
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if (self.sample_rate - previous.sample_rate).abs() > 1.0 {
            return false;
        }
        self.emphasis = previous.emphasis;
        self.previous = previous.previous;
        self.buchla = previous.buchla;
        self.dc_x = previous.dc_x;
        self.dc_y = previous.dc_y;
        self.lp = previous.lp;
        true
    }

    /// Anti-aliased fold of one channel's next sample, resting at zero.
    #[inline(always)]
    fn fold(&mut self, channel: usize, x: f32, topology: usize, rest_level: f32) -> f32 {
        if topology == 0 {
            return self.buchla[channel].process(x, self.folds, self.symmetry) - rest_level;
        }
        let to = self.emphasis[channel].process(x);
        let from = std::mem::replace(&mut self.previous[channel], to);
        fold_between(topology, from, to, self.folds, self.symmetry) - rest_level
    }

    #[inline]
    pub fn process_frame(&mut self, in_l: f32, in_r: f32) -> (f32, f32) {
        if (self.target[3] - self.cached_damp_hz).abs() > 1.0 {
            self.cached_damp_hz = self.target[3];
            self.lp_k = Self::lp_coeff(self.cached_damp_hz, self.sample_rate);
        }
        self.folds += (self.target[1] - self.folds) * self.smooth;
        self.symmetry += (self.target[2] - self.symmetry) * self.smooth;
        self.mix += (self.target[4] - self.mix) * self.smooth;

        let topology = (self.target[0].round() as usize).min(NUM_TOPOLOGIES - 1);
        // Subtract the DC image of 0.0 so nonzero `symmetry` never injects a startup/silence thump.
        let zero_offset = fold_raw(topology, 0.0, self.folds, self.symmetry);
        let inputs = [in_l, in_r];
        let mut outs = [0.0f32; 2];
        for ch in 0..2 {
            let folded = self.fold(ch, inputs[ch], topology, zero_offset);
            // 5 Hz DC blocker removes asymmetry DC offset cleanly
            let dc = folded - self.dc_x[ch] + self.dc_r * self.dc_y[ch];
            self.dc_x[ch] = folded;
            self.dc_y[ch] = dc;
            // Post-fold TPT tone damping
            let v = (dc - self.lp[ch]) * self.lp_k;
            let damped = v + self.lp[ch];
            self.lp[ch] = damped + v;
            outs[ch] = inputs[ch] * (1.0 - self.mix) + damped * self.mix;
        }
        (outs[0], outs[1])
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let frames = output[0]
            .len()
            .min(output[1].len())
            .min(input[0].len())
            .min(input[1].len());
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        if self.is_bypassed() {
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
            self.snap_idle();
            return;
        }
        if self.is_state_silent() {
            let mut in_peak = 0.0f32;
            for i in 0..frames {
                let a = in_l[i].abs().max(in_r[i].abs());
                if a > in_peak {
                    in_peak = a;
                }
            }
            if in_peak <= 1e-7 {
                out_l[..frames].fill(0.0);
                out_r[..frames].fill(0.0);
                self.snap_idle();
                return;
            }
        }
        if (self.target[3] - self.cached_damp_hz).abs() > 1.0 {
            self.cached_damp_hz = self.target[3];
            self.lp_k = Self::lp_coeff(self.cached_damp_hz, self.sample_rate);
        }
        let smooth_needed = (self.target[1] - self.folds).abs() > 1e-5
            || (self.target[2] - self.symmetry).abs() > 1e-5
            || (self.target[4] - self.mix).abs() > 1e-5;
        if !smooth_needed {
            let topology = (self.target[0].round() as usize).min(NUM_TOPOLOGIES - 1);
            let folds = self.folds;
            let sym = self.symmetry;
            let mix = self.mix;
            let dry = 1.0 - mix;
            let dc_r = self.dc_r;
            let lp_k = self.lp_k;
            let zero_offset = fold_raw(topology, 0.0, folds, sym);
            for i in 0..frames {
                let xl = in_l[i];
                let xr = in_r[i];
                let fl = self.fold(0, xl, topology, zero_offset);
                let dcl = fl - self.dc_x[0] + dc_r * self.dc_y[0];
                self.dc_x[0] = fl;
                self.dc_y[0] = dcl;
                let vl = (dcl - self.lp[0]) * lp_k;
                let dl = vl + self.lp[0];
                self.lp[0] = dl + vl;
                out_l[i] = xl * dry + dl * mix;

                let fr = self.fold(1, xr, topology, zero_offset);
                let dcr = fr - self.dc_x[1] + dc_r * self.dc_y[1];
                self.dc_x[1] = fr;
                self.dc_y[1] = dcr;
                let vr = (dcr - self.lp[1]) * lp_k;
                let dr = vr + self.lp[1];
                self.lp[1] = dr + vr;
                out_r[i] = xr * dry + dr * mix;
            }
            self.flush_states();
            return;
        }
        for i in 0..frames {
            let (ol, or) = self.process_frame(in_l[i], in_r[i]);
            out_l[i] = ol;
            out_r[i] = or;
        }
        self.flush_states();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dft_mag(samples: &[f32], sr: f32, freq: f32) -> f32 {
        let m = samples.len();
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (k, &s) in samples.iter().enumerate() {
            let w = 0.5 * (1.0 - (std::f64::consts::TAU * k as f64 / m as f64).cos());
            let a = std::f64::consts::TAU * f64::from(freq) * k as f64 / f64::from(sr);
            re += f64::from(s) * w * a.cos();
            im -= f64::from(s) * w * a.sin();
        }
        (re * re + im * im).sqrt() as f32
    }

    #[test]
    fn buchla_symmetry_controls_even_vs_odd_harmonics() {
        let sr = 48_000.0;
        let n = 8192;
        let f0 = 220.0f32;
        let sine: Vec<f32> = (0..n)
            .map(|i| 0.75 * (TAU * f0 * i as f32 / sr).sin())
            .collect();

        // Symmetry = 0 -> pure odd harmonics (strong 3rd, suppressed 2nd)
        let mut init_sym0 = DEFAULTS;
        init_sym0[1] = 3.5;
        init_sym0[2] = 0.0;
        let mut wf0 = Wavefolder::new(sr, init_sym0);
        let (mut l0, mut r0) = (vec![0.0; n], vec![0.0; n]);
        wf0.process_planar([&sine, &sine], [&mut l0, &mut r0]);

        let h2_sym0 = dft_mag(&l0[4096..], sr, f0 * 2.0);
        let h3_sym0 = dft_mag(&l0[4096..], sr, f0 * 3.0);
        assert!(
            h3_sym0 > h2_sym0 * 20.0,
            "symmetry=0 should yield pure odd harmonics: h2={h2_sym0}, h3={h3_sym0}"
        );

        // Symmetry = 0.5 -> strong 2nd harmonic enters
        let mut init_sym1 = init_sym0;
        init_sym1[2] = 0.5;
        let mut wf1 = Wavefolder::new(sr, init_sym1);
        let (mut l1, mut r1) = (vec![0.0; n], vec![0.0; n]);
        wf1.process_planar([&sine, &sine], [&mut l1, &mut r1]);
        let h2_sym1 = dft_mag(&l1[4096..], sr, f0 * 2.0);
        assert!(
            h2_sym1 > h2_sym0 * 20.0,
            "symmetry=0.5 must inject strong even 2nd harmonic: sym0={h2_sym0}, sym0.5={h2_sym1}"
        );
    }

    #[test]
    fn symmetry_on_silence_emits_zero_thump_across_all_topologies() {
        let sr = 48_000.0;
        let silence = vec![0.0f32; 1024];
        let mut ol = vec![0.0f32; 1024];
        let mut or = vec![0.0f32; 1024];
        for topo in 0..NUM_TOPOLOGIES {
            let mut wf = Wavefolder::new(sr, [topo as f32, 4.0, 0.45, 14_000.0, 1.0]);
            wf.process_planar([&silence, &silence], [&mut ol, &mut or]);
            let peak = ol
                .iter()
                .chain(or.iter())
                .fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(
                peak < 1e-6,
                "topology {topo} emitted silence thump with nonzero symmetry: peak={peak}"
            );
        }
    }

    #[test]
    fn static_transfer_helpers_match_private_fold_raw_and_enforce_bounds_and_guards() {
        // Exact parity with private `fold_raw`, exact zero-centering, and topology clamping
        for topo in 0..NUM_TOPOLOGIES {
            for &sym in &[-0.65_f32, 0.0, 0.5] {
                for &folds in &[1.0_f32, 2.5, 6.0] {
                    let z0 = fold_raw(topo, 0.0, folds, sym);
                    assert_eq!(
                        eval_static_transfer_zero_centered(topo, 0.0, folds, sym),
                        0.0
                    );
                    for step in -4..=4 {
                        let x = step as f32 * 0.25;
                        let raw = fold_raw(topo, x, folds, sym);
                        assert_eq!(eval_static_transfer(topo, x, folds, sym), raw);
                        assert_eq!(
                            eval_static_transfer_zero_centered(topo, x, folds, sym),
                            raw - z0
                        );
                    }
                }
            }
        }

        // Clamping: topology >= 4 -> 3, folds -> [1,8], symmetry -> [-1,1], mix -> [0,1]
        assert_eq!(
            eval_static_transfer(99, 0.5, 20.0, -5.0),
            eval_static_transfer(NUM_TOPOLOGIES - 1, 0.5, 8.0, -1.0)
        );
        assert_eq!(
            eval_static_transfer(0, 0.5, -2.0, 5.0),
            eval_static_transfer(0, 0.5, 1.0, 1.0)
        );

        // Mix endpoints (0.0 -> linear x, 1.0 -> zero-centered) + N=0 no-op + N=1 center
        let mut empty: [f32; 0] = [];
        sample_static_transfer_curve(0, 2.5, 0.5, 1.0, &mut empty);

        let mut single = [99.0_f32; 1];
        sample_static_transfer_curve(3, 4.0, 0.5, 1.0, &mut single);
        assert_eq!(single[0], 0.0);

        let mut dry = [0.0_f32; 65];
        let mut wet = [0.0_f32; 65];
        let mut clamped_mix = [0.0_f32; 65];
        sample_static_transfer_curve(1, 3.0, 0.4, 0.0, &mut dry);
        sample_static_transfer_curve(1, 3.0, 0.4, 1.0, &mut wet);
        sample_static_transfer_curve(1, 3.0, 0.4, 5.0, &mut clamped_mix);
        assert_eq!(wet, clamped_mix);
        for i in 0..65 {
            let x = -1.0 + 2.0 * (i as f32) / 64.0;
            assert!((dry[i] - x).abs() < 1e-6);
            assert_eq!(wet[i], eval_static_transfer_zero_centered(1, x, 3.0, 0.4));
        }
        assert_eq!(wet[32], 0.0);

        // Non-finite input guards return 0.0
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(eval_static_transfer(0, bad, 2.5, 0.0), 0.0);
            assert_eq!(eval_static_transfer(0, 0.5, bad, 0.0), 0.0);
            assert_eq!(eval_static_transfer(0, 0.5, 2.5, bad), 0.0);
            assert_eq!(eval_static_transfer_zero_centered(0, bad, 2.5, 0.0), 0.0);
            assert_eq!(eval_static_transfer_zero_centered(0, 0.5, bad, 0.0), 0.0);
            assert_eq!(eval_static_transfer_zero_centered(0, 0.5, 2.5, bad), 0.0);

            let mut buf = [1.0_f32; 9];
            sample_static_transfer_curve(0, bad, 0.0, 1.0, &mut buf);
            assert!(buf.iter().all(|&v| v == 0.0));
            buf.fill(1.0);
            sample_static_transfer_curve(0, 2.5, bad, 1.0, &mut buf);
            assert!(buf.iter().all(|&v| v == 0.0));
            buf.fill(1.0);
            sample_static_transfer_curve(0, 2.5, 0.0, bad, &mut buf);
            assert!(buf.iter().all(|&v| v == 0.0));
        }
    }
}
