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

use std::f32::consts::{FRAC_PI_2, PI, TAU};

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

#[inline]
fn fast_tanh(x: f32) -> f32 {
    let c = x.clamp(-3.0, 3.0);
    let c2 = c * c;
    c * (27.0 + c2) / (27.0 + 9.0 * c2)
}

#[inline]
fn triangle_fold(x: f32) -> f32 {
    // Periodic triangle wavefolding into [-1, 1] with smooth corner rounding.
    let m = (x + 1.0).rem_euclid(4.0);
    let tri = 1.0 - (m - 2.0).abs();
    // Slight sinusoidal rounding keeps Serge folds musical without harsh digital edges
    fast_tanh(tri * 1.15) * (1.0 / 0.817_754_1)
}

#[inline]
fn fold_sample(topology: usize, x: f32, folds: f32, symmetry: f32) -> f32 {
    let biased = x * folds + symmetry * 0.85;
    match topology {
        1 => {
            // Serge: sharp multi-pass triangle fold
            triangle_fold(biased)
        }
        2 => {
            // Chebyshev harmonic polynomial mix driven continuously by `folds` (1..8)
            let u = (x + symmetry * 0.45).clamp(-1.5, 1.5);
            let u_clamped = u.tanh();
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
            out.tanh()
        }
        3 => {
            // Asymmetric octave-doubling rectifier + sinusoidal fold
            let rect = (2.0 * biased.abs() - 1.0).clamp(-6.0, 6.0);
            (rect * FRAC_PI_2 * 0.85).sin()
        }
        _ => {
            // Buchla 259: smooth cascaded sinusoidal folding
            let s1 = (biased * FRAC_PI_2).sin();
            let extra = ((folds - 1.0) * 0.12).clamp(0.0, 0.85);
            let s2 = (s1 * (1.0 + extra * 1.6) * FRAC_PI_2).sin();
            s1 * (1.0 - extra * 0.5) + s2 * (extra * 0.5)
        }
    }
}

pub struct Wavefolder {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    folds: f32,
    symmetry: f32,
    mix: f32,
    smooth: f32,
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

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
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
        self.dc_x = previous.dc_x;
        self.dc_y = previous.dc_y;
        self.lp = previous.lp;
        true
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
        let inputs = [in_l, in_r];
        let mut outs = [0.0f32; 2];
        for ch in 0..2 {
            let folded = fold_sample(topology, inputs[ch], self.folds, self.symmetry);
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
        let frames = output[0].len().min(output[1].len());
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        for i in 0..frames {
            let (ol, or) = self.process_frame(
                in_l.get(i).copied().unwrap_or(0.0),
                in_r.get(i).copied().unwrap_or(0.0),
            );
            out_l[i] = ol;
            out_r[i] = or;
        }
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
}
