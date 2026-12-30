//! Atomic 2nd-order RBJ biquad filter (`manifold/biquad`).
//!
//! Exposes a single stereo biquad section (Lowpass, Highpass, Bandpass, Notch,
//! Peak, LowShelf, HighShelf, Allpass) in `f64` Transposed Direct Form II so
//! authors can compose custom EQs, sidechain filters, and crossover topologies
//! directly without paying for a monolithic multi-band EQ node.
//!
//! Zero heap allocations in `process()`.

use std::f64::consts::PI;

#[inline]
fn flush_denormal_f64(x: f64) -> f64 {
    if x.abs() < 1e-30 { 0.0 } else { x }
}

pub const PARAM_MODE: u32 = 0;
pub const PARAM_FREQ_HZ: u32 = 1;
pub const PARAM_Q: u32 = 2;
pub const PARAM_GAIN_DB: u32 = 3;
pub const PARAM_MIX: u32 = 4;

pub const PARAM_COUNT: usize = 5;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.0, 1000.0, 0.707, 0.0, 1.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum BiquadMode {
    Lowpass = 0,
    Highpass = 1,
    Bandpass = 2,
    Notch = 3,
    Peak = 4,
    LowShelf = 5,
    HighShelf = 6,
    Allpass = 7,
}

impl BiquadMode {
    #[inline]
    pub fn from_f32(v: f32) -> Self {
        match v.round().clamp(0.0, 7.0) as u8 {
            1 => Self::Highpass,
            2 => Self::Bandpass,
            3 => Self::Notch,
            4 => Self::Peak,
            5 => Self::LowShelf,
            6 => Self::HighShelf,
            7 => Self::Allpass,
            _ => Self::Lowpass,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Coeffs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl Default for Coeffs {
    fn default() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        }
    }
}

impl Coeffs {
    fn compute(mode: BiquadMode, freq_hz: f32, q: f32, gain_db: f32, sr: f64) -> Self {
        let nyquist_safe = (sr * 0.49).clamp(20.0, 20_000.0);
        let freq = f64::from(freq_hz).clamp(20.0, nyquist_safe);
        let q = f64::from(q).clamp(0.1, 24.0);
        let gain_db = f64::from(gain_db).clamp(-24.0, 24.0);

        let w0 = 2.0 * PI * freq / sr;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q);

        let (b0, b1, b2, a0, a1, a2) = match mode {
            BiquadMode::Lowpass => {
                let b1 = 1.0 - cos_w0;
                let b0 = 0.5 * b1;
                (b0, b1, b0, 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha)
            }
            BiquadMode::Highpass => {
                let b1 = -(1.0 + cos_w0);
                let b0 = -0.5 * b1;
                (b0, b1, b0, 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha)
            }
            BiquadMode::Bandpass => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha),
            BiquadMode::Notch => (
                1.0,
                -2.0 * cos_w0,
                1.0,
                1.0 + alpha,
                -2.0 * cos_w0,
                1.0 - alpha,
            ),
            BiquadMode::Peak => {
                let a = 10.0_f64.powf(gain_db / 40.0);
                let b0 = 1.0 + alpha * a;
                let b1 = -2.0 * cos_w0;
                let b2 = 1.0 - alpha * a;
                let a0 = 1.0 + alpha / a;
                let a1 = -2.0 * cos_w0;
                let a2 = 1.0 - alpha / a;
                (b0, b1, b2, a0, a1, a2)
            }
            BiquadMode::LowShelf => {
                let a = 10.0_f64.powf(gain_db / 40.0);
                let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
                let b0 = a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
                let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0);
                let b2 = a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
                let a0 = (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
                let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0);
                let a2 = (a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha;
                (b0, b1, b2, a0, a1, a2)
            }
            BiquadMode::HighShelf => {
                let a = 10.0_f64.powf(gain_db / 40.0);
                let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
                let b0 = a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
                let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0);
                let b2 = a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
                let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
                let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cos_w0);
                let a2 = (a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha;
                (b0, b1, b2, a0, a1, a2)
            }
            BiquadMode::Allpass => (
                1.0 - alpha,
                -2.0 * cos_w0,
                1.0 + alpha,
                1.0 + alpha,
                -2.0 * cos_w0,
                1.0 - alpha,
            ),
        };

        if !a0.is_finite() || a0.abs() < 1e-12 {
            return Self::default();
        }
        let inv_a0 = 1.0 / a0;
        let out = Self {
            b0: b0 * inv_a0,
            b1: b1 * inv_a0,
            b2: b2 * inv_a0,
            a1: a1 * inv_a0,
            a2: a2 * inv_a0,
        };
        if out.b0.is_finite()
            && out.b1.is_finite()
            && out.b2.is_finite()
            && out.a1.is_finite()
            && out.a2.is_finite()
        {
            out
        } else {
            Self::default()
        }
    }
}

#[derive(Clone, Copy, Default)]
struct ChannelState {
    z1: f64,
    z2: f64,
}

impl ChannelState {
    #[inline]
    fn process(&mut self, x: f64, c: &Coeffs) -> f64 {
        let x = if x.is_finite() { x } else { 0.0 };
        let y = c.b0 * x + self.z1;
        let z1 = c.b1 * x - c.a1 * y + self.z2;
        let z2 = c.b2 * x - c.a2 * y;
        if y.is_finite() && z1.is_finite() && z2.is_finite() {
            self.z1 = flush_denormal_f64(z1);
            self.z2 = flush_denormal_f64(z2);
            y
        } else {
            self.z1 = 0.0;
            self.z2 = 0.0;
            0.0
        }
    }
}

#[derive(Clone)]
pub struct BiquadFilter {
    sample_rate: f64,
    target: [f32; PARAM_COUNT],
    smooth: [f32; PARAM_COUNT],
    coeff: Coeffs,
    last_mode: BiquadMode,
    state: [ChannelState; 2],
    smooth_alpha: f32,
}

impl BiquadFilter {
    pub fn new(sample_rate: f32) -> Self {
        let sr = f64::from(sample_rate.max(1000.0));
        let smooth_alpha = (1.0 - (-1.0 / (0.008 * sr)).exp()) as f32;
        let mut s = Self {
            sample_rate: sr,
            target: DEFAULTS,
            smooth: DEFAULTS,
            coeff: Coeffs::default(),
            last_mode: BiquadMode::Lowpass,
            state: [ChannelState::default(); 2],
            smooth_alpha: smooth_alpha.clamp(1e-5, 1.0),
        };
        s.recompute();
        s
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate as f32
    }

    fn recompute(&mut self) {
        let mode = BiquadMode::from_f32(self.target[PARAM_MODE as usize]);
        self.last_mode = mode;
        self.coeff = Coeffs::compute(
            mode,
            self.smooth[PARAM_FREQ_HZ as usize],
            self.smooth[PARAM_Q as usize],
            self.smooth[PARAM_GAIN_DB as usize],
            self.sample_rate,
        );
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_MODE => {
                self.target[0] = value.round().clamp(0.0, 7.0);
                self.smooth[0] = self.target[0];
                self.recompute();
                true
            }
            PARAM_FREQ_HZ => {
                self.target[1] = value.clamp(20.0, 20_000.0);
                true
            }
            PARAM_Q => {
                self.target[2] = value.clamp(0.1, 24.0);
                true
            }
            PARAM_GAIN_DB => {
                self.target[3] = value.clamp(-24.0, 24.0);
                true
            }
            PARAM_MIX => {
                self.target[4] = value.clamp(0.0, 1.0);
                true
            }
            _ => false,
        }
    }

    pub fn parameter_target(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.state = [ChannelState::default(); 2];
        self.smooth = self.target;
        self.recompute();
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if (self.sample_rate - previous.sample_rate).abs() > 1.0 {
            return false;
        }
        self.state = previous.state;
        self.smooth = previous.smooth;
        self.coeff = previous.coeff;
        self.last_mode = previous.last_mode;
        true
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let frames = input[0]
            .len()
            .min(input[1].len())
            .min(output[0].len())
            .min(output[1].len());
        if frames == 0 {
            return;
        }
        let settled = (self.smooth[1] - self.target[1]).abs() <= self.target[1].abs() * 1e-5 + 1e-3
            && (self.smooth[2] - self.target[2]).abs() <= self.target[2].abs() * 1e-5 + 1e-4
            && (self.smooth[3] - self.target[3]).abs() <= self.target[3].abs() * 1e-5 + 1e-4
            && (self.smooth[4] - self.target[4]).abs() <= 1e-5;

        let [out_l, out_r] = output;
        if settled {
            self.smooth = self.target;
            self.recompute();
            let mix = f64::from(self.smooth[4]);
            let dry_g = 1.0 - mix;
            let c = self.coeff;
            for ((&xl, &xr), (yl, yr)) in input[0][..frames]
                .iter()
                .zip(&input[1][..frames])
                .zip(out_l[..frames].iter_mut().zip(&mut out_r[..frames]))
            {
                let fl = f64::from(xl);
                let fr = f64::from(xr);
                let wl = self.state[0].process(fl, &c);
                let wr = self.state[1].process(fr, &c);
                *yl = (fl * dry_g + wl * mix) as f32;
                *yr = (fr * dry_g + wr * mix) as f32;
            }
            return;
        }

        let alpha = self.smooth_alpha;
        let mode = BiquadMode::from_f32(self.target[0]);
        for (i, ((&xl, &xr), (yl, yr))) in input[0][..frames]
            .iter()
            .zip(&input[1][..frames])
            .zip(out_l[..frames].iter_mut().zip(&mut out_r[..frames]))
            .enumerate()
        {
            for k in 1..5 {
                let cur = self.smooth[k];
                let tgt = self.target[k];
                let next = cur + (tgt - cur) * alpha;
                self.smooth[k] = if next == cur { tgt } else { next };
            }
            if (i & 7) == 0 {
                self.coeff = Coeffs::compute(
                    mode,
                    self.smooth[1],
                    self.smooth[2],
                    self.smooth[3],
                    self.sample_rate,
                );
            }
            let c = self.coeff;
            let mix = f64::from(self.smooth[4]);
            let dry_g = 1.0 - mix;
            let fl = f64::from(xl);
            let fr = f64::from(xr);
            let wl = self.state[0].process(fl, &c);
            let wr = self.state[1].process(fr, &c);
            *yl = (fl * dry_g + wl * mix) as f32;
            *yr = (fr * dry_g + wr * mix) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    fn sine_rms_after(mode: BiquadMode, freq_hz: f32, q: f32, gain_db: f32, tone_hz: f32) -> f32 {
        let sr = 48_000.0;
        let mut f = BiquadFilter::new(sr);
        f.set_parameter(PARAM_MODE, mode as u8 as f32);
        f.set_parameter(PARAM_FREQ_HZ, freq_hz);
        f.set_parameter(PARAM_Q, q);
        f.set_parameter(PARAM_GAIN_DB, gain_db);
        f.reset();
        let n = 4096;
        let inp: Vec<f32> = (0..n)
            .map(|i| (TAU * tone_hz * i as f32 / sr).sin())
            .collect();
        let mut ol = vec![0.0; n];
        let mut or = vec![0.0; n];
        f.process_planar([&inp, &inp], [&mut ol, &mut or]);
        let tail = &ol[n / 2..];
        (tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt()
    }

    #[test]
    fn all_eight_modes_behave_and_stay_finite_near_nyquist() {
        let lp_low = sine_rms_after(BiquadMode::Lowpass, 500.0, 0.707, 0.0, 100.0);
        let lp_high = sine_rms_after(BiquadMode::Lowpass, 500.0, 0.707, 0.0, 6000.0);
        assert!(lp_low > lp_high * 10.0, "LP must attenuate highs");

        let hp_low = sine_rms_after(BiquadMode::Highpass, 2000.0, 0.707, 0.0, 100.0);
        let hp_high = sine_rms_after(BiquadMode::Highpass, 2000.0, 0.707, 0.0, 6000.0);
        assert!(hp_high > hp_low * 10.0, "HP must attenuate lows");

        let notch_at = sine_rms_after(BiquadMode::Notch, 1000.0, 4.0, 0.0, 1000.0);
        let notch_off = sine_rms_after(BiquadMode::Notch, 1000.0, 4.0, 0.0, 300.0);
        assert!(notch_at < notch_off * 0.05, "Notch must null center freq");

        let peak_boost = sine_rms_after(BiquadMode::Peak, 1000.0, 2.0, 12.0, 1000.0);
        assert!(peak_boost > 2.5, "Peak +12dB must boost center tone");

        let ap = sine_rms_after(BiquadMode::Allpass, 1000.0, 1.0, 0.0, 1000.0);
        assert!(
            (ap - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.05,
            "Allpass must preserve unity magnitude"
        );

        // Low sample rate + 20 kHz cutoff must clamp cleanly with zero NaN.
        for sr in [22_050.0, 32_000.0, 192_000.0] {
            let mut f = BiquadFilter::new(sr);
            for m in 0..=7 {
                f.set_parameter(PARAM_MODE, m as f32);
                f.set_parameter(PARAM_FREQ_HZ, 20_000.0);
                f.set_parameter(PARAM_Q, 12.0);
                f.set_parameter(PARAM_GAIN_DB, -12.0);
                let inp = [0.25f32; 128];
                let mut ol = [0.0f32; 128];
                let mut or = [0.0f32; 128];
                f.process_planar([&inp, &inp], [&mut ol, &mut or]);
                assert!(ol.iter().all(|v| v.is_finite()));
                assert!(or.iter().all(|v| v.is_finite()));
            }
        }
    }
}
