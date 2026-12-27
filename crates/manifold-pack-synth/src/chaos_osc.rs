//! Nonlinear chaotic attractor oscillator & West-Coast CV generator (`manifold/chaos-osc`).
//!
//! Runs RK2-integrated dynamical systems at audio or LFO rates:
//! - 0: Lorenz attractor (classic double-scroll butterfly)
//! - 1: Rössler attractor (folded smooth spiral)
//! - 2: Chua circuit (piecewise-linear double-scroll diode chaos)
//! - 3: Rungler (Rob Hordijk Benjolin stepped chaotic shift-register)
//!
//! Outputs stereo audio (`X` on L, `Y` on R) AND a dedicated `cv` port (`Z` axis)
//! so one node can serve as a wild chaotic synth voice OR an organic West-Coast modulator!

use std::f32::consts::PI;

pub const PARAM_MODE: u32 = 0; // 0=Lorenz, 1=Rossler, 2=Chua, 3=Rungler
pub const PARAM_RATE_HZ: u32 = 1; // 0.05..4000 Hz
pub const PARAM_CHAOS: u32 = 2; // 0..1 bifurcation / chaos parameter
pub const PARAM_STEREO_SPREAD: u32 = 3; // 0..1
pub const PARAM_LEVEL: u32 = 4; // 0..1.5

pub struct ChaosOsc {
    sample_rate: f32,
    mode: u32,
    rate_hz: f32,
    chaos: f32,
    stereo_spread: f32,
    level: f32,

    x: f32,
    y: f32,
    z: f32,
    // Rungler state
    phase_a: f32,
    phase_b: f32,
    shift_reg: u8,
    rungler_cv: f32,
    // Audio-rate DC blocker (only applied when rate_hz >= 20 Hz; never on cv_out)
    dc_r: f32,
    dc_x1: [f32; 2],
    dc_y1: [f32; 2],
    prev_sync: f32,
}

#[inline]
fn poly_blep(t: f32, dt: f32) -> f32 {
    if dt <= 1e-6 {
        return 0.0;
    }
    if t < dt {
        let u = t / dt;
        u + u - u * u - 1.0
    } else if t > 1.0 - dt {
        let u = (t - 1.0) / dt;
        u * u + u + u + 1.0
    } else {
        0.0
    }
}

impl ChaosOsc {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        Self {
            sample_rate: sr,
            mode: 0,
            rate_hz: 110.0,
            chaos: 0.65,
            stereo_spread: 0.85,
            level: 0.45,
            x: 0.1,
            y: 0.0,
            z: 0.0,
            phase_a: 0.0,
            phase_b: 0.0,
            shift_reg: 0b1010_1101,
            rungler_cv: 0.0,
            dc_r: (-2.0 * PI * 8.0 / sr).exp(),
            dc_x1: [0.0; 2],
            dc_y1: [0.0; 2],
            prev_sync: 0.0,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_MODE => {
                let m = value.round().clamp(0.0, 3.0) as u32;
                if m != self.mode {
                    self.mode = m;
                    self.reset();
                }
            }
            PARAM_RATE_HZ => self.rate_hz = value.clamp(0.05, 4_000.0),
            PARAM_CHAOS => self.chaos = value.clamp(0.0, 1.0),
            PARAM_STEREO_SPREAD => self.stereo_spread = value.clamp(0.0, 1.0),
            PARAM_LEVEL => self.level = value.clamp(0.0, 1.5),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_MODE => self.mode as f32,
            PARAM_RATE_HZ => self.rate_hz,
            PARAM_CHAOS => self.chaos,
            PARAM_STEREO_SPREAD => self.stereo_spread,
            PARAM_LEVEL => self.level,
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        match self.mode {
            0 => {
                self.x = 0.1;
                self.y = 0.0;
                self.z = 0.0;
            }
            1 => {
                self.x = 1.0;
                self.y = 0.0;
                self.z = 0.0;
            }
            2 => {
                self.x = 0.7;
                self.y = 0.0;
                self.z = 0.0;
            }
            _ => {
                self.phase_a = 0.0;
                self.phase_b = 0.0;
                self.shift_reg = 0b1010_1101;
                self.rungler_cv = 0.0;
            }
        }
        self.dc_x1 = [0.0; 2];
        self.dc_y1 = [0.0; 2];
        self.prev_sync = 0.0;
    }

    #[inline]
    fn step_attractor(&mut self, sr: f32) -> (f32, f32, f32) {
        match self.mode {
            // 0: Lorenz attractor (sigma=10, rho=18..34, beta=8/3)
            // Characteristic orbital period is ~0.75 dimensionless units; subdivide dt into
            // stable RK2 sub-steps (<= 0.006 each) so rateHz tracks cleanly into the kHz range.
            0 => {
                let sigma = 10.0;
                let rho = 18.0 + self.chaos * 16.0;
                let beta = 8.0 / 3.0;
                let dt_total = (self.rate_hz * 0.75 / sr).clamp(1e-5, 0.14);
                let steps = ((dt_total / 0.006).ceil() as usize).clamp(1, 24);
                let dt = dt_total / steps as f32;
                for _ in 0..steps {
                    let dx1 = sigma * (self.y - self.x);
                    let dy1 = self.x * (rho - self.z) - self.y;
                    let dz1 = self.x * self.y - beta * self.z;
                    let xm = self.x + 0.5 * dt * dx1;
                    let ym = self.y + 0.5 * dt * dy1;
                    let zm = self.z + 0.5 * dt * dz1;
                    self.x += dt * sigma * (ym - xm);
                    self.y += dt * (xm * (rho - zm) - ym);
                    self.z += dt * (xm * ym - beta * zm);
                    if !self.x.is_finite() || self.x.abs() > 100.0 {
                        self.reset();
                        break;
                    }
                }
                (
                    manifold_node::dsp_math::fast_tanh(self.x / 22.0),
                    manifold_node::dsp_math::fast_tanh(self.y / 28.0),
                    ((self.z - 25.0) / 20.0).clamp(-1.0, 1.0),
                )
            }
            // 1: Rössler attractor
            1 => {
                let a = 0.2;
                let b = 0.2;
                let c = 2.5 + self.chaos * 4.5;
                let dt = (self.rate_hz * 0.45 / sr).clamp(1e-5, 0.04);
                let dx1 = -self.y - self.z;
                let dy1 = self.x + a * self.y;
                let dz1 = b + self.z * (self.x - c);
                let xm = self.x + 0.5 * dt * dx1;
                let ym = self.y + 0.5 * dt * dy1;
                let zm = self.z + 0.5 * dt * dz1;
                self.x += dt * (-ym - zm);
                self.y += dt * (xm + a * ym);
                self.z += dt * (b + zm * (xm - c));
                if !self.x.is_finite() || self.x.abs() > 80.0 {
                    self.reset();
                }
                (
                    manifold_node::dsp_math::fast_tanh(self.x / 12.0),
                    manifold_node::dsp_math::fast_tanh(self.y / 12.0),
                    ((self.z - 4.0) / 10.0).clamp(-1.0, 1.0),
                )
            }
            // 2: Chua double-scroll circuit
            2 => {
                let alpha = 9.0 + self.chaos * 7.5;
                let beta = 28.0;
                let m0 = -1.143;
                let m1 = -0.714;
                let chua_h =
                    |x: f32| m1 * x + 0.5 * (m0 - m1) * ((x + 1.0).abs() - (x - 1.0).abs());
                let dt = (self.rate_hz * 0.14 / sr).clamp(1e-5, 0.012);
                let dx1 = alpha * (self.y - self.x - chua_h(self.x));
                let dy1 = self.x - self.y + self.z;
                let dz1 = -beta * self.y;
                let xm = self.x + 0.5 * dt * dx1;
                let ym = self.y + 0.5 * dt * dy1;
                let zm = self.z + 0.5 * dt * dz1;
                self.x += dt * alpha * (ym - xm - chua_h(xm));
                self.y += dt * (xm - ym + zm);
                self.z += dt * (-beta * ym);
                if !self.x.is_finite() || self.x.abs() > 30.0 {
                    self.reset();
                }
                (
                    manifold_node::dsp_math::fast_tanh(self.x / 2.4),
                    manifold_node::dsp_math::fast_tanh(self.y * 2.2),
                    (self.z / 4.0).clamp(-1.0, 1.0),
                )
            }
            // 3: Rungler (Benjolin cross-modulated shift register)
            _ => {
                let f_a = self.rate_hz * (1.0 + self.rungler_cv * self.chaos * 1.8).max(0.1);
                let f_b = self.rate_hz * (0.37 + 0.9 * self.chaos);
                let dt_b = (f_b / sr).clamp(0.0, 0.45);
                let prev_b = self.phase_b;
                self.phase_a = (self.phase_a + f_a / sr).fract();
                self.phase_b = (self.phase_b + dt_b).fract();
                if self.phase_b < prev_b {
                    // Clock shift register with XOR feedback + oscillator A comparator
                    let data_bit = u8::from(self.phase_a >= 0.5);
                    let fb = ((self.shift_reg >> 7) ^ (self.shift_reg >> 5)) & 1;
                    let next_bit = if self.chaos > 0.5 {
                        data_bit ^ fb
                    } else {
                        data_bit
                    };
                    self.shift_reg = (self.shift_reg << 1) | next_bit;
                    let dac = (self.shift_reg & 0x07) as f32 / 3.5 - 1.0;
                    self.rungler_cv = dac;
                }
                let osc_a = (2.0 * PI * self.phase_a).sin();
                // PolyBLEP square suppresses audio-rate aliasing while preserving Benjolin grit.
                let mut osc_b = if self.phase_b < 0.5 { 1.0 } else { -1.0 };
                osc_b += poly_blep(self.phase_b, dt_b);
                let shifted_b = (self.phase_b + 0.5).fract();
                osc_b -= poly_blep(shifted_b, dt_b);
                let mix_l = osc_a * 0.65 + self.rungler_cv * 0.35;
                let mix_r = osc_b * 0.45 + self.rungler_cv * 0.55;
                (mix_l, mix_r, self.rungler_cv)
            }
        }
    }

    pub fn process_planar(&mut self, output: [&mut [f32]; 2], cv_out: Option<&mut [f32]>) {
        self.process_planar_ext(None, None, output, cv_out);
    }

    pub fn process_planar_ext(
        &mut self,
        sync_cv: Option<&[f32]>,
        excite_cv: Option<&[f32]>,
        output: [&mut [f32]; 2],
        mut cv_out: Option<&mut [f32]>,
    ) {
        let frames = output[0]
            .len()
            .min(output[1].len())
            .min(cv_out.as_ref().map_or(usize::MAX, |cv| cv.len()));
        let [ol, or] = output;
        let sr = self.sample_rate;
        let spread = self.stereo_spread;
        let lvl = self.level;
        let block_dc = self.rate_hz >= 20.0;
        let dc_r = self.dc_r;

        for i in 0..frames {
            if let Some(sync) = sync_cv
                && i < sync.len()
            {
                let s = if sync[i].is_finite() { sync[i] } else { 0.0 };
                if s > 0.5 && self.prev_sync <= 0.5 {
                    self.reset();
                }
                self.prev_sync = s;
            }
            if let Some(exc) = excite_cv
                && i < exc.len()
                && exc[i].is_finite()
            {
                let e = exc[i].clamp(-1.0, 1.0);
                if self.mode < 3 {
                    self.x = (self.x + e * 0.05).clamp(-60.0, 60.0);
                } else {
                    self.phase_a = (self.phase_a + e * 0.002).rem_euclid(1.0);
                }
            }
            let (sx, sy, sz) = self.step_attractor(sr);
            let mono = 0.5 * (sx + sy);
            let mut l = (mono + (sx - mono) * spread) * lvl;
            let mut r = (mono + (sy - mono) * spread) * lvl;
            if block_dc {
                let yl = l - self.dc_x1[0] + dc_r * self.dc_y1[0];
                self.dc_x1[0] = l;
                self.dc_y1[0] = yl;
                let yr = r - self.dc_x1[1] + dc_r * self.dc_y1[1];
                self.dc_x1[1] = r;
                self.dc_y1[1] = yr;
                l = yl;
                r = yr;
            }
            ol[i] = l;
            or[i] = r;
            if let Some(ref mut cv) = cv_out {
                cv[i] = sz;
            }
        }
        self.dc_y1[0] = manifold_node::dsp_math::flush_denormal(self.dc_y1[0]);
        self.dc_y1[1] = manifold_node::dsp_math::flush_denormal(self.dc_y1[1]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_four_chaos_modes_stay_finite_and_active() {
        for mode in 0..4u32 {
            let mut osc = ChaosOsc::new(48_000.0);
            osc.set_parameter(PARAM_MODE, mode as f32);
            osc.set_parameter(PARAM_RATE_HZ, 220.0);
            osc.set_parameter(PARAM_CHAOS, 0.75);
            let mut ol = vec![0.0f32; 4096];
            let mut or = vec![0.0f32; 4096];
            let mut cv = vec![0.0f32; 4096];
            osc.process_planar([&mut ol, &mut or], Some(&mut cv));
            assert!(
                ol.iter().all(|v| v.is_finite()),
                "mode {mode} produced NaN/Inf"
            );
            let rms: f32 = (ol.iter().map(|v| v * v).sum::<f32>() / 4096.0).sqrt();
            assert!(rms > 0.01, "mode {mode} silent, rms={rms}");
            let dc = (ol[2048..].iter().sum::<f32>() / 2048.0).abs();
            assert!(dc < 0.06, "mode {mode} audio-rate DC offset too high: {dc}");
        }
    }

    #[test]
    fn reset_matches_fresh_instance_bit_for_bit_across_all_modes() {
        for mode in 0..4u32 {
            let mut a = ChaosOsc::new(48_000.0);
            let mut b = ChaosOsc::new(48_000.0);
            a.set_parameter(PARAM_MODE, mode as f32);
            b.set_parameter(PARAM_MODE, mode as f32);

            let (mut warm_l, mut warm_r, mut warm_cv) =
                (vec![0.0f32; 2048], vec![0.0f32; 2048], vec![0.0f32; 2048]);
            a.process_planar([&mut warm_l, &mut warm_r], Some(&mut warm_cv));
            a.reset();

            let (mut al, mut ar, mut acv) =
                (vec![0.0f32; 2048], vec![0.0f32; 2048], vec![0.0f32; 2048]);
            let (mut bl, mut br, mut bcv) =
                (vec![0.0f32; 2048], vec![0.0f32; 2048], vec![0.0f32; 2048]);
            a.process_planar([&mut al, &mut ar], Some(&mut acv));
            b.process_planar([&mut bl, &mut br], Some(&mut bcv));
            assert_eq!(al, bl, "mode {mode} left channel diverged after reset");
            assert_eq!(ar, br, "mode {mode} right channel diverged after reset");
            assert_eq!(acv, bcv, "mode {mode} cv channel diverged after reset");
        }
    }
}
