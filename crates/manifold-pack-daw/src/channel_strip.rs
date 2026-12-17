//! DAW console channel strip: trim, phase invert, HPF, 3-band EQ, constant-power
//! pan, dB fader, click-free mute, pre/post Aux A & B sends, and peak/RMS/clip meters.

use std::f32::consts::{FRAC_PI_2, PI, SQRT_2};

pub const PARAM_TRIM_DB: u32 = 0;
pub const PARAM_PHASE_INVERT: u32 = 1;
pub const PARAM_HPF_HZ: u32 = 2;
pub const PARAM_LOW_GAIN_DB: u32 = 3;
pub const PARAM_MID_FREQ_HZ: u32 = 4;
pub const PARAM_MID_GAIN_DB: u32 = 5;
pub const PARAM_HIGH_GAIN_DB: u32 = 6;
pub const PARAM_PAN: u32 = 7;
pub const PARAM_FADER_DB: u32 = 8;
pub const PARAM_MUTE: u32 = 9;
pub const PARAM_AUX_A: u32 = 10;
pub const PARAM_AUX_B: u32 = 11;
pub const PARAM_AUX_PRE: u32 = 12;

#[derive(Clone, Copy)]
struct StereoBiquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    zl1: f32,
    zl2: f32,
    zr1: f32,
    zr2: f32,
}

impl StereoBiquad {
    fn bypass() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            zl1: 0.0,
            zl2: 0.0,
            zr1: 0.0,
            zr2: 0.0,
        }
    }

    fn reset(&mut self) {
        self.zl1 = 0.0;
        self.zl2 = 0.0;
        self.zr1 = 0.0;
        self.zr2 = 0.0;
    }

    fn set_hpf(&mut self, sr: f32, freq: f32) {
        if freq <= 21.0 {
            self.b0 = 1.0;
            self.b1 = 0.0;
            self.b2 = 0.0;
            self.a1 = 0.0;
            self.a2 = 0.0;
            return;
        }
        let w0 = 2.0 * PI * freq.clamp(20.0, sr * 0.45) / sr;
        let (s, c) = w0.sin_cos();
        let alpha = s / SQRT_2;
        let inv = 1.0 / (1.0 + alpha);
        self.b0 = ((1.0 + c) * 0.5) * inv;
        self.b1 = -(1.0 + c) * inv;
        self.b2 = ((1.0 + c) * 0.5) * inv;
        self.a1 = (-2.0 * c) * inv;
        self.a2 = (1.0 - alpha) * inv;
    }

    fn set_low_shelf(&mut self, sr: f32, freq: f32, gain_db: f32) {
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq.clamp(30.0, sr * 0.45) / sr;
        let (s, c) = w0.sin_cos();
        let alpha = s * 0.5 * SQRT_2;
        let tsa = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) + (a - 1.0) * c + tsa;
        let inv = 1.0 / a0;
        self.b0 = a * ((a + 1.0) - (a - 1.0) * c + tsa) * inv;
        self.b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * c) * inv;
        self.b2 = a * ((a + 1.0) - (a - 1.0) * c - tsa) * inv;
        self.a1 = -2.0 * ((a - 1.0) + (a + 1.0) * c) * inv;
        self.a2 = ((a + 1.0) + (a - 1.0) * c - tsa) * inv;
    }

    fn set_peaking(&mut self, sr: f32, freq: f32, q: f32, gain_db: f32) {
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq.clamp(40.0, sr * 0.45) / sr;
        let (s, c) = w0.sin_cos();
        let alpha = s / (2.0 * q.max(0.25));
        let a0 = 1.0 + alpha / a;
        let inv = 1.0 / a0;
        self.b0 = (1.0 + alpha * a) * inv;
        self.b1 = (-2.0 * c) * inv;
        self.b2 = (1.0 - alpha * a) * inv;
        self.a1 = (-2.0 * c) * inv;
        self.a2 = (1.0 - alpha / a) * inv;
    }

    fn set_high_shelf(&mut self, sr: f32, freq: f32, gain_db: f32) {
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq.clamp(500.0, sr * 0.45) / sr;
        let (s, c) = w0.sin_cos();
        let alpha = s * 0.5 * SQRT_2;
        let tsa = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) - (a - 1.0) * c + tsa;
        let inv = 1.0 / a0;
        self.b0 = a * ((a + 1.0) + (a - 1.0) * c + tsa) * inv;
        self.b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * c) * inv;
        self.b2 = a * ((a + 1.0) + (a - 1.0) * c - tsa) * inv;
        self.a1 = 2.0 * ((a - 1.0) - (a + 1.0) * c) * inv;
        self.a2 = ((a + 1.0) - (a - 1.0) * c - tsa) * inv;
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let yl = self.b0 * l + self.zl1;
        self.zl1 = self.b1 * l - self.a1 * yl + self.zl2;
        self.zl2 = self.b2 * l - self.a2 * yl;

        let yr = self.b0 * r + self.zr1;
        self.zr1 = self.b1 * r - self.a1 * yr + self.zr2;
        self.zr2 = self.b2 * r - self.a2 * yr;
        (yl, yr)
    }
}

pub struct ChannelStrip {
    sample_rate: f32,
    trim_db: f32,
    phase_invert: bool,
    hpf_hz: f32,
    low_gain_db: f32,
    mid_freq_hz: f32,
    mid_gain_db: f32,
    high_gain_db: f32,
    pan: f32,
    fader_db: f32,
    mute: bool,
    aux_a: f32,
    aux_b: f32,
    aux_pre: bool,

    hpf: StereoBiquad,
    low_eq: StereoBiquad,
    mid_eq: StereoBiquad,
    high_eq: StereoBiquad,

    cur_trim: f32,
    cur_fader: f32,
    cur_mute_gain: f32,
    cur_pan: f32,
    cur_aux_a: f32,
    cur_aux_b: f32,
    smooth: f32,

    meter_peak_l: f32,
    meter_peak_r: f32,
    meter_rms_l: f32,
    meter_rms_r: f32,
    meter_clipped: f32,
}

impl ChannelStrip {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let mut s = Self {
            sample_rate: sr,
            trim_db: 0.0,
            phase_invert: false,
            hpf_hz: 20.0,
            low_gain_db: 0.0,
            mid_freq_hz: 1_000.0,
            mid_gain_db: 0.0,
            high_gain_db: 0.0,
            pan: 0.0,
            fader_db: 0.0,
            mute: false,
            aux_a: 0.0,
            aux_b: 0.0,
            aux_pre: false,
            hpf: StereoBiquad::bypass(),
            low_eq: StereoBiquad::bypass(),
            mid_eq: StereoBiquad::bypass(),
            high_eq: StereoBiquad::bypass(),
            cur_trim: 1.0,
            cur_fader: 1.0,
            cur_mute_gain: 1.0,
            cur_pan: 0.0,
            cur_aux_a: 0.0,
            cur_aux_b: 0.0,
            smooth: 1.0 - (-1.0 / (0.005 * sr)).exp(),
            meter_peak_l: 0.0,
            meter_peak_r: 0.0,
            meter_rms_l: 0.0,
            meter_rms_r: 0.0,
            meter_clipped: 0.0,
        };
        s.update_filters();
        s
    }

    fn update_filters(&mut self) {
        self.hpf.set_hpf(self.sample_rate, self.hpf_hz);
        self.low_eq
            .set_low_shelf(self.sample_rate, 110.0, self.low_gain_db);
        self.mid_eq
            .set_peaking(self.sample_rate, self.mid_freq_hz, 1.1, self.mid_gain_db);
        self.high_eq
            .set_high_shelf(self.sample_rate, 7_500.0, self.high_gain_db);
    }

    #[inline]
    fn fader_linear(db: f32) -> f32 {
        if db <= -59.5 {
            0.0
        } else {
            10.0_f32.powf(db / 20.0)
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_TRIM_DB => self.trim_db = value.clamp(-24.0, 24.0),
            PARAM_PHASE_INVERT => self.phase_invert = value >= 0.5,
            PARAM_HPF_HZ => {
                self.hpf_hz = value.clamp(20.0, 500.0);
                self.hpf.set_hpf(self.sample_rate, self.hpf_hz);
            }
            PARAM_LOW_GAIN_DB => {
                self.low_gain_db = value.clamp(-15.0, 15.0);
                self.low_eq
                    .set_low_shelf(self.sample_rate, 110.0, self.low_gain_db);
            }
            PARAM_MID_FREQ_HZ => {
                self.mid_freq_hz = value.clamp(200.0, 6_000.0);
                self.mid_eq
                    .set_peaking(self.sample_rate, self.mid_freq_hz, 1.1, self.mid_gain_db);
            }
            PARAM_MID_GAIN_DB => {
                self.mid_gain_db = value.clamp(-15.0, 15.0);
                self.mid_eq
                    .set_peaking(self.sample_rate, self.mid_freq_hz, 1.1, self.mid_gain_db);
            }
            PARAM_HIGH_GAIN_DB => {
                self.high_gain_db = value.clamp(-15.0, 15.0);
                self.high_eq
                    .set_high_shelf(self.sample_rate, 7_500.0, self.high_gain_db);
            }
            PARAM_PAN => self.pan = value.clamp(-1.0, 1.0),
            PARAM_FADER_DB => self.fader_db = value.clamp(-60.0, 12.0),
            PARAM_MUTE => self.mute = value >= 0.5,
            PARAM_AUX_A => self.aux_a = value.clamp(0.0, 1.5),
            PARAM_AUX_B => self.aux_b = value.clamp(0.0, 1.5),
            PARAM_AUX_PRE => self.aux_pre = value >= 0.5,
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_TRIM_DB => self.trim_db,
            PARAM_PHASE_INVERT => f32::from(self.phase_invert),
            PARAM_HPF_HZ => self.hpf_hz,
            PARAM_LOW_GAIN_DB => self.low_gain_db,
            PARAM_MID_FREQ_HZ => self.mid_freq_hz,
            PARAM_MID_GAIN_DB => self.mid_gain_db,
            PARAM_HIGH_GAIN_DB => self.high_gain_db,
            PARAM_PAN => self.pan,
            PARAM_FADER_DB => self.fader_db,
            PARAM_MUTE => f32::from(self.mute),
            PARAM_AUX_A => self.aux_a,
            PARAM_AUX_B => self.aux_b,
            PARAM_AUX_PRE => f32::from(self.aux_pre),
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        self.hpf.reset();
        self.low_eq.reset();
        self.mid_eq.reset();
        self.high_eq.reset();
        self.cur_trim = 10.0_f32.powf(self.trim_db / 20.0);
        self.cur_fader = Self::fader_linear(self.fader_db);
        self.cur_mute_gain = if self.mute { 0.0 } else { 1.0 };
        self.cur_pan = self.pan;
        self.cur_aux_a = self.aux_a;
        self.cur_aux_b = self.aux_b;
        self.meter_peak_l = 0.0;
        self.meter_peak_r = 0.0;
        self.meter_rms_l = 0.0;
        self.meter_rms_r = 0.0;
        self.meter_clipped = 0.0;
    }

    pub fn meter(&self, band: usize) -> Option<f32> {
        Some(match band {
            0 => self.meter_peak_l,
            1 => self.meter_peak_r,
            2 => self.meter_rms_l,
            3 => self.meter_rms_r,
            4 => self.meter_clipped,
            _ => return None,
        })
    }

    pub fn process_planar(
        &mut self,
        input: [&[f32]; 2],
        main: [&mut [f32]; 2],
        mut aux_a: Option<[&mut [f32]; 2]>,
        mut aux_b: Option<[&mut [f32]; 2]>,
    ) {
        let frames = input[0].len();
        let target_trim = 10.0_f32.powf(self.trim_db / 20.0);
        let target_fader = Self::fader_linear(self.fader_db);
        let target_mute = if self.mute { 0.0 } else { 1.0 };
        let polarity = if self.phase_invert { -1.0 } else { 1.0 };
        let c = self.smooth;
        let pre = self.aux_pre;

        let [in_l, in_r] = input;
        let [out_l, out_r] = main;

        let mut pk_l = 0.0f32;
        let mut pk_r = 0.0f32;
        let mut sq_l = 0.0f32;
        let mut sq_r = 0.0f32;

        for i in 0..frames {
            self.cur_trim += (target_trim - self.cur_trim) * c;
            self.cur_fader += (target_fader - self.cur_fader) * c;
            self.cur_mute_gain += (target_mute - self.cur_mute_gain) * c;
            self.cur_pan += (self.pan - self.cur_pan) * c;
            self.cur_aux_a += (self.aux_a - self.cur_aux_a) * c;
            self.cur_aux_b += (self.aux_b - self.cur_aux_b) * c;

            let mut l = in_l[i] * self.cur_trim * polarity;
            let mut r = in_r[i] * self.cur_trim * polarity;

            (l, r) = self.hpf.process(l, r);
            (l, r) = self.low_eq.process(l, r);
            (l, r) = self.mid_eq.process(l, r);
            (l, r) = self.high_eq.process(l, r);

            let pre_l = l;
            let pre_r = r;

            // Constant-power pan (0.0 -> 0.7071 * sqrt(2) = 1.0 unity at center!)
            let angle = (self.cur_pan + 1.0) * 0.5 * FRAC_PI_2;
            let pan_l = angle.cos() * SQRT_2;
            let pan_r = angle.sin() * SQRT_2;
            let fader_g = self.cur_fader * self.cur_mute_gain;

            let post_l = l * pan_l * fader_g;
            let post_r = r * pan_r * fader_g;

            out_l[i] = post_l;
            out_r[i] = post_r;

            let (send_l, send_r) = if pre {
                (pre_l * self.cur_mute_gain, pre_r * self.cur_mute_gain)
            } else {
                (post_l, post_r)
            };
            if let Some([ref mut al, ref mut ar]) = aux_a {
                al[i] = send_l * self.cur_aux_a;
                ar[i] = send_r * self.cur_aux_a;
            }
            if let Some([ref mut bl, ref mut br]) = aux_b {
                bl[i] = send_l * self.cur_aux_b;
                br[i] = send_r * self.cur_aux_b;
            }

            pk_l = pk_l.max(post_l.abs());
            pk_r = pk_r.max(post_r.abs());
            sq_l += post_l * post_l;
            sq_r += post_r * post_r;
        }

        let inv_n = 1.0 / (frames.max(1) as f32);
        self.meter_peak_l = pk_l;
        self.meter_peak_r = pk_r;
        self.meter_rms_l = (sq_l * inv_n).sqrt();
        self.meter_rms_r = (sq_r * inv_n).sqrt();
        if pk_l > 1.0 || pk_r > 1.0 {
            self.meter_clipped = 1.0;
        }
    }
}
