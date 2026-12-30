//! Atomic stereo Quadrature Sine/Cosine Oscillator (`manifold/quadrature-osc`).
//!
//! Outputs an exact 90-degree sine + cosine stereo audio pair with double-precision
//! phase accumulation and signed frequency (`-20000..20000` Hz, including `0 Hz`
//! static phase hold) so authors can declaratively compose SSB frequency shifters,
//! barberpole phasers, and complex ring modulators alongside `hilbert-transform`.
//!
//! Zero heap allocations in `process()`.

use std::f64::consts::TAU;

pub const PARAM_FREQ_HZ: u32 = 0;
pub const PARAM_PHASE: u32 = 1;
pub const PARAM_LEVEL: u32 = 2;

pub const PARAM_COUNT: usize = 3;
pub const DEFAULTS: [f32; PARAM_COUNT] = [5.0, 0.0, 1.0];

#[derive(Clone)]
pub struct QuadratureOsc {
    sample_rate: f64,
    phase: f64,
    target: [f32; PARAM_COUNT],
    smooth: [f32; PARAM_COUNT],
    smooth_alpha: f32,
}

impl QuadratureOsc {
    pub fn new(sample_rate: f32) -> Self {
        let sr = f64::from(sample_rate.max(1000.0));
        let smooth_alpha = (1.0 - (-1.0 / (0.005 * sr)).exp()) as f32;
        Self {
            sample_rate: sr,
            phase: 0.0,
            target: DEFAULTS,
            smooth: DEFAULTS,
            smooth_alpha: smooth_alpha.clamp(1e-5, 1.0),
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_FREQ_HZ => {
                self.target[0] = value.clamp(-20_000.0, 20_000.0);
                true
            }
            PARAM_PHASE => {
                self.target[1] = value.clamp(0.0, 1.0);
                true
            }
            PARAM_LEVEL => {
                self.target[2] = value.clamp(0.0, 2.0);
                true
            }
            _ => false,
        }
    }

    pub fn parameter_target(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.smooth = self.target;
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if (self.sample_rate - previous.sample_rate).abs() > 1.0 {
            return false;
        }
        self.phase = previous.phase;
        self.smooth = previous.smooth;
        true
    }

    pub fn process_planar(&mut self, sin_out: [&mut [f32]; 2], cos_out: [&mut [f32]; 2]) {
        let frames = sin_out[0]
            .len()
            .min(sin_out[1].len())
            .min(cos_out[0].len())
            .min(cos_out[1].len());
        if frames == 0 {
            return;
        }
        let inv_sr = 1.0 / self.sample_rate;
        let alpha = self.smooth_alpha;
        let settled = (self.smooth[0] - self.target[0]).abs() <= self.target[0].abs() * 1e-5 + 1e-4
            && (self.smooth[1] - self.target[1]).abs() <= 1e-5
            && (self.smooth[2] - self.target[2]).abs() <= 1e-5;

        if settled {
            self.smooth = self.target;
            let inc = f64::from(self.smooth[0]) * inv_sr;
            let phase_off = f64::from(self.smooth[1]);
            let level = f64::from(self.smooth[2]);
            let mut ph = self.phase;
            for i in 0..frames {
                let rad = (ph + phase_off) * TAU;
                let (s, c) = rad.sin_cos();
                let sv = (s * level) as f32;
                let cv = (c * level) as f32;
                sin_out[0][i] = sv;
                sin_out[1][i] = sv;
                cos_out[0][i] = cv;
                cos_out[1][i] = cv;
                ph = (ph + inc).rem_euclid(1.0);
            }
            self.phase = ph;
            return;
        }

        let mut ph = self.phase;
        for i in 0..frames {
            for k in 0..3 {
                let cur = self.smooth[k];
                let tgt = self.target[k];
                let next = cur + (tgt - cur) * alpha;
                self.smooth[k] = if next == cur { tgt } else { next };
            }
            let rad = (ph + f64::from(self.smooth[1])) * TAU;
            let (s, c) = rad.sin_cos();
            let level = f64::from(self.smooth[2]);
            let sv = (s * level) as f32;
            let cv = (c * level) as f32;
            sin_out[0][i] = sv;
            sin_out[1][i] = sv;
            cos_out[0][i] = cv;
            cos_out[1][i] = cv;
            ph = (ph + f64::from(self.smooth[0]) * inv_sr).rem_euclid(1.0);
        }
        self.phase = ph;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_circle_signed_frequency_and_zero_hz_hold_work() {
        let mut osc = QuadratureOsc::new(48_000.0);
        osc.set_parameter(PARAM_FREQ_HZ, -100.0);
        osc.set_parameter(PARAM_LEVEL, 1.0);
        osc.reset();
        let (mut sl, mut sr, mut cl, mut cr) = ([0.0; 512], [0.0; 512], [0.0; 512], [0.0; 512]);
        osc.process_planar([&mut sl, &mut sr], [&mut cl, &mut cr]);
        for (&s, &c) in sl.iter().zip(&cl) {
            assert!((s * s + c * c - 1.0).abs() < 1e-5);
        }
        // Negative frequency moves sin negative on sample 1.
        assert!(sl[1] < 0.0);

        // 0 Hz static hold at phase = 0.25 => sin = 1, cos = 0.
        osc.set_parameter(PARAM_FREQ_HZ, 0.0);
        osc.set_parameter(PARAM_PHASE, 0.25);
        osc.reset();
        osc.process_planar([&mut sl, &mut sr], [&mut cl, &mut cr]);
        assert!((sl[0] - 1.0).abs() < 1e-5);
        assert!(cl[0].abs() < 1e-5);
    }
}
