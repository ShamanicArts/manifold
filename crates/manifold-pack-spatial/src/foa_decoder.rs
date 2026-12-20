//! First-Order Ambisonics (ACN/SN3D) multi-layout speaker & virtual-mic decoder.
//!
//! Supports dual-band basic (lows) + max-rE (highs) decoding across:
//! - 0: Stereo Cardioid (virtual ±45° cardioids)
//! - 1: Stereo Blumlein (crossed figure-8s at ±45°)
//! - 2: Stereo Mid-Side (`W ± Y`)
//! - 3: Quad (Front L/R at ±45° on `audio`, Rear Ls/Rs at ±135° on `rear`)
//! - 4: 5.1 Surround (Front L/R at ±30° on `audio`, Surround Ls/Rs at ±110° on `rear`)

use std::f32::consts::{FRAC_1_SQRT_2, PI};

pub const PARAM_LAYOUT: u32 = 0;
pub const PARAM_WIDTH: u32 = 1;
pub const PARAM_MAX_RE: u32 = 2;
pub const PARAM_GAIN_DB: u32 = 3;

const MAX_RE_FOA: f32 = 0.577_350_26; // 1 / sqrt(3)

#[inline]
fn flush_denormal(x: f32) -> f32 {
    if x.abs() < 1e-24 { 0.0 } else { x }
}

pub struct FoaDecoder {
    layout: u32,
    width: f32,
    max_re: f32,
    gain_db: f32,

    cur_width: f32,
    cur_max_re: f32,
    cur_gain: f32,
    smooth: f32,

    // 400 Hz one-pole low/high crossover per FOA channel for dual-band max-rE
    xover_alpha: f32,
    lp: [f32; 4],
}

impl FoaDecoder {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        Self {
            layout: 0,
            width: 1.0,
            max_re: 0.75,
            gain_db: 0.0,
            cur_width: 1.0,
            cur_max_re: 0.75,
            cur_gain: 1.0,
            smooth: 1.0 - (-1.0 / (0.008 * sr)).exp(),
            xover_alpha: (1.0 - (-2.0 * PI * 400.0 / sr).exp()).clamp(0.001, 0.99),
            lp: [0.0; 4],
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_LAYOUT => self.layout = value.round().clamp(0.0, 4.0) as u32,
            PARAM_WIDTH => self.width = value.clamp(0.0, 2.0),
            PARAM_MAX_RE => self.max_re = value.clamp(0.0, 1.0),
            PARAM_GAIN_DB => self.gain_db = value.clamp(-24.0, 12.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_LAYOUT => self.layout as f32,
            PARAM_WIDTH => self.width,
            PARAM_MAX_RE => self.max_re,
            PARAM_GAIN_DB => self.gain_db,
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        self.lp = [0.0; 4];
        self.cur_width = self.width;
        self.cur_max_re = self.max_re;
        self.cur_gain = 10.0_f32.powf(self.gain_db / 20.0);
    }

    pub fn process_planar(
        &mut self,
        input: [&[f32]; 4],
        front: [&mut [f32]; 2],
        mut rear: Option<[&mut [f32]; 2]>,
    ) {
        let frames = input[0].len();
        let target_gain = 10.0_f32.powf(self.gain_db / 20.0);
        let c = self.smooth;
        let alpha = self.xover_alpha;
        let layout = self.layout;
        let [iw, iy, iz, ix] = input;
        let [fl, fr] = front;

        for i in 0..frames {
            self.cur_width += (self.width - self.cur_width) * c;
            self.cur_max_re += (self.max_re - self.cur_max_re) * c;
            self.cur_gain += (target_gain - self.cur_gain) * c;

            // Dual-band max-rE: low band uses basic gain 1.0, high band blends toward 1/sqrt(3)
            let raw = [iw[i], iy[i], iz[i], ix[i]];
            let hi_dir_scale = 1.0 + (MAX_RE_FOA - 1.0) * self.cur_max_re;
            let mut ch = [0.0f32; 4];
            for k in 0..4 {
                self.lp[k] = flush_denormal(self.lp[k] + (raw[k] - self.lp[k]) * alpha);
                let lo = self.lp[k];
                let hi = raw[k] - lo;
                ch[k] = if k == 0 {
                    raw[k]
                } else {
                    lo + hi * hi_dir_scale
                };
            }

            let w = ch[0];
            let y = ch[1] * self.cur_width;
            let x = ch[3];
            let g = self.cur_gain;

            let (l, r, rl, rr) = match layout {
                // Stereo Cardioid (±45°)
                0 => {
                    let l = 0.5 * (w + FRAC_1_SQRT_2 * (x + y));
                    let r = 0.5 * (w + FRAC_1_SQRT_2 * (x - y));
                    (l, r, 0.0, 0.0)
                }
                // Stereo Blumlein (crossed figure-8s at ±45°)
                1 => {
                    let l = FRAC_1_SQRT_2 * (x + y);
                    let r = FRAC_1_SQRT_2 * (x - y);
                    (l, r, 0.0, 0.0)
                }
                // Stereo Mid-Side (W ± Y)
                2 => {
                    let mid = FRAC_1_SQRT_2 * w + (1.0 - FRAC_1_SQRT_2) * x;
                    let side = y * FRAC_1_SQRT_2;
                    (mid + side, mid - side, 0.0, 0.0)
                }
                // Quad (±45° front, ±135° rear)
                3 => {
                    let l = 0.3536 * (w + FRAC_1_SQRT_2 * (x + y));
                    let r = 0.3536 * (w + FRAC_1_SQRT_2 * (x - y));
                    let ls = 0.3536 * (w + FRAC_1_SQRT_2 * (-x + y));
                    let rs = 0.3536 * (w + FRAC_1_SQRT_2 * (-x - y));
                    (l, r, ls, rs)
                }
                // 5.1 Surround (±30° front, ±110° surround)
                _ => {
                    let c30 = 0.866_025_4;
                    let s30 = 0.5;
                    let c110 = -0.342_020_14;
                    let s110 = 0.939_692_6;
                    let l = 0.3536 * (w + c30 * x + s30 * y);
                    let r = 0.3536 * (w + c30 * x - s30 * y);
                    let ls = 0.3536 * (w + c110 * x + s110 * y);
                    let rs = 0.3536 * (w + c110 * x - s110 * y);
                    (l, r, ls, rs)
                }
            };

            fl[i] = l * g;
            fr[i] = r * g;
            if let Some([ref mut out_rl, ref mut out_rr]) = rear {
                out_rl[i] = rl * g;
                out_rr[i] = rr * g;
            }
        }
    }
}
