//! Atomic stereo Hilbert Transform / Phase Rotator (`manifold/hilbert-transform`).
//!
//! Uses a sample-rate-adaptive 12-section elliptic half-band all-pass network
//! (Valenzuela & Constantinides, 6+6 cascaded 2nd-order `f64` sections with
//! matched 1-sample branch delay) to split a stereo audio input into a wideband
//! 90-degree analytic pair (`inPhase` and `quadrature`), holding >60 dB image
//! rejection from 20 Hz to near Nyquist across any sample rate, plus optional
//! continuous phase rotation (`phaseDeg` in `[-180, 180]`).
//!
//! Enables declarative composition of SSB frequency shifters, quadrature ring
//! modulators, continuous phase rotators, and barberpole phasers without locking
//! users inside a monolithic shifter node. Zero heap allocations in `process()`.

use std::f64::consts::PI;

#[inline]
fn flush_denormal_f64(x: f64) -> f64 {
    if x.abs() < 1e-30 { 0.0 } else { x }
}

pub const PARAM_PHASE_DEG: u32 = 0;
pub const PARAM_COUNT: usize = 1;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.0];

const SECTIONS: usize = 6;
const LOWEST_HZ: f64 = 20.0;

/// Elliptic half-band all-pass coefficients (Valenzuela & Constantinides),
/// smallest first; they alternate between the two quadrature branches.
fn quadrature_coefficients(sample_rate: f64) -> [[f64; 2]; SECTIONS] {
    const COUNT: usize = SECTIONS * 2;
    let transition = (LOWEST_HZ / sample_rate).clamp(1e-5, 0.1);
    let k = ((1.0 - transition * 2.0) * PI / 4.0).tan().powi(2);
    let root = (1.0 - k * k).powf(0.25);
    let e = 0.5 * (1.0 - root) / (1.0 + root);
    let e4 = e.powi(4);
    let q = e * (1.0 + e4 * (2.0 + e4 * (15.0 + 150.0 * e4)));
    let order = (COUNT * 2 + 1) as f64;
    let sign = |j: i32| if j % 2 == 0 { 1.0 } else { -1.0 };

    let mut sections = [[0.0; 2]; SECTIONS];
    for index in 0..COUNT {
        let angle = (index + 1) as f64 * PI / order;
        let above: f64 = (0..10)
            .map(|j| sign(j) * q.powi(j * (j + 1)) * (f64::from(2 * j + 1) * angle).sin())
            .sum();
        let below: f64 = (1..10)
            .map(|j| sign(j) * q.powi(j * j) * (f64::from(2 * j) * angle).cos())
            .sum();
        let w = (above * q.powf(0.25) / (0.5 + below)).powi(2);
        let x = ((1.0 - w * k) * (1.0 - w / k)).sqrt() / (1.0 + w);
        sections[index / 2][index % 2] = (1.0 - x) / (1.0 + x);
    }
    sections
}

#[derive(Clone, Copy)]
struct HilbertChannel {
    coefficients: [[f64; 2]; SECTIONS],
    states: [[[f64; 2]; SECTIONS + 1]; 2],
    parity: usize,
    previous: f64,
}

impl HilbertChannel {
    fn new(coefficients: [[f64; 2]; SECTIONS]) -> Self {
        Self {
            coefficients,
            states: [[[0.0; 2]; SECTIONS + 1]; 2],
            parity: 0,
            previous: 0.0,
        }
    }

    fn reset(&mut self) {
        self.states = [[[0.0; 2]; SECTIONS + 1]; 2];
        self.parity = 0;
        self.previous = 0.0;
    }

    #[inline]
    fn process(&mut self, input: f64) -> (f64, f64) {
        let input = if input.is_finite() { input } else { 0.0 };
        let older = &mut self.states[self.parity];
        self.parity ^= 1;
        let mut x = [input, self.previous];
        self.previous = input;
        for (section, coefficient) in self.coefficients.iter().enumerate() {
            let y0 = flush_denormal_f64(
                coefficient[0] * (x[0] + older[section + 1][0]) - older[section][0],
            );
            let y1 = flush_denormal_f64(
                coefficient[1] * (x[1] + older[section + 1][1]) - older[section][1],
            );
            older[section] = x;
            x = [y0, y1];
        }
        older[SECTIONS] = x;
        (x[1], -x[0])
    }
}

#[derive(Clone)]
pub struct HilbertTransform {
    sample_rate: f64,
    target_phase_deg: f32,
    smooth_phase_deg: f32,
    smooth_alpha: f32,
    channels: [HilbertChannel; 2],
}

impl HilbertTransform {
    pub fn new(sample_rate: f32) -> Self {
        let sr = f64::from(sample_rate.max(1000.0));
        let smooth_alpha = (1.0 - (-1.0 / (0.008 * sr)).exp()) as f32;
        let coeffs = quadrature_coefficients(sr);
        Self {
            sample_rate: sr,
            target_phase_deg: 0.0,
            smooth_phase_deg: 0.0,
            smooth_alpha: smooth_alpha.clamp(1e-5, 1.0),
            channels: [HilbertChannel::new(coeffs), HilbertChannel::new(coeffs)],
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_PHASE_DEG => {
                self.target_phase_deg = value.clamp(-180.0, 180.0);
                true
            }
            _ => false,
        }
    }

    pub fn parameter_target(&self, id: u32) -> Option<f32> {
        (id == PARAM_PHASE_DEG).then_some(self.target_phase_deg)
    }

    pub fn reset(&mut self) {
        for ch in &mut self.channels {
            ch.reset();
        }
        self.smooth_phase_deg = self.target_phase_deg;
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if (self.sample_rate - previous.sample_rate).abs() > 1.0 {
            return false;
        }
        self.channels = previous.channels;
        self.smooth_phase_deg = previous.smooth_phase_deg;
        true
    }

    pub fn process_planar(
        &mut self,
        input: [&[f32]; 2],
        in_phase_out: [&mut [f32]; 2],
        quadrature_out: [&mut [f32]; 2],
    ) {
        let frames = input[0]
            .len()
            .min(input[1].len())
            .min(in_phase_out[0].len())
            .min(in_phase_out[1].len())
            .min(quadrature_out[0].len())
            .min(quadrature_out[1].len());
        if frames == 0 {
            return;
        }
        let settled = (self.smooth_phase_deg - self.target_phase_deg).abs() < 1e-4;
        if settled {
            self.smooth_phase_deg = self.target_phase_deg;
            let rad = f64::from(self.smooth_phase_deg) * (PI / 180.0);
            let (sin_p, cos_p) = rad.sin_cos();
            let rotate = self.smooth_phase_deg.abs() > 1e-4;
            for (i, (&xl, &xr)) in input[0][..frames]
                .iter()
                .zip(&input[1][..frames])
                .enumerate()
            {
                let (il, ql) = self.channels[0].process(f64::from(xl));
                let (ir, qr) = self.channels[1].process(f64::from(xr));
                if rotate {
                    in_phase_out[0][i] = (il * cos_p - ql * sin_p) as f32;
                    quadrature_out[0][i] = (il * sin_p + ql * cos_p) as f32;
                    in_phase_out[1][i] = (ir * cos_p - qr * sin_p) as f32;
                    quadrature_out[1][i] = (ir * sin_p + qr * cos_p) as f32;
                } else {
                    in_phase_out[0][i] = il as f32;
                    quadrature_out[0][i] = ql as f32;
                    in_phase_out[1][i] = ir as f32;
                    quadrature_out[1][i] = qr as f32;
                }
            }
            return;
        }

        let alpha = self.smooth_alpha;
        for (i, (&xl, &xr)) in input[0][..frames]
            .iter()
            .zip(&input[1][..frames])
            .enumerate()
        {
            self.smooth_phase_deg += (self.target_phase_deg - self.smooth_phase_deg) * alpha;
            let rad = f64::from(self.smooth_phase_deg) * (PI / 180.0);
            let (sin_p, cos_p) = rad.sin_cos();
            let (il, ql) = self.channels[0].process(f64::from(xl));
            let (ir, qr) = self.channels[1].process(f64::from(xr));
            in_phase_out[0][i] = (il * cos_p - ql * sin_p) as f32;
            quadrature_out[0][i] = (il * sin_p + ql * cos_p) as f32;
            in_phase_out[1][i] = (ir * cos_p - qr * sin_p) as f32;
            quadrature_out[1][i] = (ir * sin_p + qr * cos_p) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    #[test]
    fn analytic_pair_is_orthogonal_unity_magnitude_and_rotates_cleanly() {
        let sr = 48_000.0;
        let n = 4096;
        for tone_hz in [120.0_f32, 1000.0, 5000.0] {
            let mut h = HilbertTransform::new(sr);
            let inp: Vec<f32> = (0..n)
                .map(|i| (TAU * tone_hz * i as f32 / sr).sin())
                .collect();
            let mut il = vec![0.0; n];
            let mut ir = vec![0.0; n];
            let mut ql = vec![0.0; n];
            let mut qr = vec![0.0; n];
            h.process_planar([&inp, &inp], [&mut il, &mut ir], [&mut ql, &mut qr]);

            let tail = n / 2..n;
            let mut dot = 0.0_f64;
            let mut e_i = 0.0_f64;
            let mut e_q = 0.0_f64;
            for k in tail {
                let a = f64::from(il[k]);
                let b = f64::from(ql[k]);
                dot += a * b;
                e_i += a * a;
                e_q += b * b;
            }
            let corr = (dot / (e_i.sqrt() * e_q.sqrt())).abs();
            assert!(
                corr < 0.02,
                "I and Q must be ~90 deg orthogonal at {tone_hz} Hz (corr={corr})"
            );
            let ratio = (e_i / e_q).sqrt();
            assert!(
                (ratio - 1.0).abs() < 0.02,
                "I and Q must have matched magnitude at {tone_hz} Hz (ratio={ratio})"
            );
        }

        // 180-degree rotation must invert inPhase relative to 0-degree reference.
        let mut h0 = HilbertTransform::new(sr);
        let mut h180 = HilbertTransform::new(sr);
        h180.set_parameter(PARAM_PHASE_DEG, 180.0);
        h180.reset();
        let inp: Vec<f32> = (0..n)
            .map(|i| (TAU * 440.0 * i as f32 / sr).sin())
            .collect();
        let (mut i0l, mut i0r, mut q0l, mut q0r) =
            (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        let (mut i1l, mut i1r, mut q1l, mut q1r) =
            (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        h0.process_planar([&inp, &inp], [&mut i0l, &mut i0r], [&mut q0l, &mut q0r]);
        h180.process_planar([&inp, &inp], [&mut i1l, &mut i1r], [&mut q1l, &mut q1r]);
        let max_sum = i0l[n / 2..]
            .iter()
            .zip(&i1l[n / 2..])
            .fold(0.0_f32, |m, (&a, &b)| m.max((a + b).abs()));
        assert!(
            max_sum < 1e-4,
            "180 deg phase rotation must invert output (max sum={max_sum})"
        );
    }
}
