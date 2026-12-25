//! First-Order Ambisonics (ACN/SN3D) multi-layout speaker & virtual-mic decoder.
//!
//! Supports dual-band basic (lows) + max-rE (highs) decoding across:
//! - 0: Stereo Cardioid (virtual ±45° cardioids)
//! - 1: Stereo Blumlein (crossed figure-8s at ±45°)
//! - 2: Stereo Mid-Side (`W ± Y`)
//! - 3: Quad (Front L/R at ±45° on `audio`, Rear Ls/Rs at ±135° on `rear`)
//! - 4: 5.1 Surround (Front L/R at ±30° on `audio`, Surround Ls/Rs at ±110° on `rear`,
//!   discrete Center C at 0° + 120 Hz 4th-order Butterworth LFE on `centerLfe`)

use std::f32::consts::{FRAC_1_SQRT_2, PI};

pub const PARAM_LAYOUT: u32 = 0;
pub const PARAM_WIDTH: u32 = 1;
pub const PARAM_MAX_RE: u32 = 2;
pub const PARAM_GAIN_DB: u32 = 3;

const MAX_RE_FOA: f32 = 0.577_350_26; // 1 / sqrt(3)
const LFE_CUTOFF_HZ: f32 = 120.0;
// 4th-order Butterworth stage Q values: 1 / (2 cos(3*pi/8)) and 1 / (2 cos(pi/8))
const BUTTERWORTH4_Q1: f32 = 0.541_196_1;
const BUTTERWORTH4_Q2: f32 = 1.306_563;

#[inline]
fn flush_denormal(x: f32) -> f32 {
    if x.abs() < 1e-24 { 0.0 } else { x }
}

#[derive(Clone, Copy)]
struct LowpassBiquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl LowpassBiquad {
    fn new(sr: f32, freq: f32, q: f32) -> Self {
        let w0 = 2.0 * PI * freq.clamp(20.0, sr * 0.42) / sr;
        let (s, c) = w0.sin_cos();
        let alpha = s / (2.0 * q);
        let inv = 1.0 / (1.0 + alpha);
        let b1 = (1.0 - c) * inv;
        let b0 = b1 * 0.5;
        Self {
            b0,
            b1,
            b2: b0,
            a1: (-2.0 * c) * inv,
            a2: (1.0 - alpha) * inv,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    #[inline(always)]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = flush_denormal(self.b1 * x - self.a1 * y + self.z2);
        self.z2 = flush_denormal(self.b2 * x - self.a2 * y);
        y
    }
}

/// 4th-order Butterworth lowpass for dedicated 120 Hz 5.1 LFE bass management.
#[derive(Clone, Copy)]
struct LfeLowpass4 {
    s1: LowpassBiquad,
    s2: LowpassBiquad,
}

impl LfeLowpass4 {
    fn new(sr: f32) -> Self {
        Self {
            s1: LowpassBiquad::new(sr, LFE_CUTOFF_HZ, BUTTERWORTH4_Q1),
            s2: LowpassBiquad::new(sr, LFE_CUTOFF_HZ, BUTTERWORTH4_Q2),
        }
    }

    fn reset(&mut self) {
        self.s1.reset();
        self.s2.reset();
    }

    #[inline(always)]
    fn process(&mut self, x: f32) -> f32 {
        self.s2.process(self.s1.process(x))
    }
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

    // 120 Hz 4th-order Butterworth lowpass for 5.1 LFE feed
    lfe_lp: LfeLowpass4,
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
            lfe_lp: LfeLowpass4::new(sr),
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
        self.lfe_lp.reset();
        self.cur_width = self.width;
        self.cur_max_re = self.max_re;
        self.cur_gain = 10.0_f32.powf(self.gain_db / 20.0);
    }

    pub fn process_planar(
        &mut self,
        input: [&[f32]; 4],
        front: [&mut [f32]; 2],
        rear: Option<[&mut [f32]; 2]>,
    ) {
        self.process_planar_51(input, front, rear, None);
    }

    pub fn process_planar_51(
        &mut self,
        input: [&[f32]; 4],
        front: [&mut [f32]; 2],
        mut rear: Option<[&mut [f32]; 2]>,
        mut center_lfe: Option<[&mut [f32]; 2]>,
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
            let lfe_sample = self.lfe_lp.process(w * 0.5);

            let (l, r, rl, rr, center, lfe) = match layout {
                // Stereo Cardioid (±45°)
                0 => {
                    let l = 0.5 * (w + FRAC_1_SQRT_2 * (x + y));
                    let r = 0.5 * (w + FRAC_1_SQRT_2 * (x - y));
                    (l, r, 0.0, 0.0, 0.0, 0.0)
                }
                // Stereo Blumlein (crossed figure-8s at ±45°)
                1 => {
                    let l = FRAC_1_SQRT_2 * (x + y);
                    let r = FRAC_1_SQRT_2 * (x - y);
                    (l, r, 0.0, 0.0, 0.0, 0.0)
                }
                // Stereo Mid-Side (W ± Y)
                2 => {
                    let mid = FRAC_1_SQRT_2 * w + (1.0 - FRAC_1_SQRT_2) * x;
                    let side = y * FRAC_1_SQRT_2;
                    (mid + side, mid - side, 0.0, 0.0, 0.0, 0.0)
                }
                // Quad (±45° front, ±135° rear)
                3 => {
                    let l = 0.3536 * (w + FRAC_1_SQRT_2 * (x + y));
                    let r = 0.3536 * (w + FRAC_1_SQRT_2 * (x - y));
                    let ls = 0.3536 * (w + FRAC_1_SQRT_2 * (-x + y));
                    let rs = 0.3536 * (w + FRAC_1_SQRT_2 * (-x - y));
                    (l, r, ls, rs, 0.0, 0.0)
                }
                // 5.1 Surround (ITU-R BS.775: ±30° front, 0° center, ±110° surround, 120 Hz LFE)
                _ => {
                    let c30 = 0.866_025_4;
                    let s30 = 0.5;
                    let c110 = -0.342_020_14;
                    let s110 = 0.939_692_6;
                    let l = 0.3536 * (w + c30 * x + s30 * y);
                    let r = 0.3536 * (w + c30 * x - s30 * y);
                    let ls = 0.3536 * (w + c110 * x + s110 * y);
                    let rs = 0.3536 * (w + c110 * x - s110 * y);
                    let ctr = 0.3536 * (w + x);
                    (l, r, ls, rs, ctr, lfe_sample)
                }
            };

            fl[i] = l * g;
            fr[i] = r * g;
            if let Some([ref mut out_rl, ref mut out_rr]) = rear {
                out_rl[i] = rl * g;
                out_rr[i] = rr * g;
            }
            if let Some([ref mut out_c, ref mut out_lfe]) = center_lfe {
                out_c[i] = center * g;
                out_lfe[i] = lfe * g;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_direction(az_deg: f32, sig: &[f32]) -> (Vec<f32>, Vec<f32>, Vec<f32>, Vec<f32>) {
        let az = az_deg.to_radians();
        let (s, c) = az.sin_cos();
        let w = sig.to_vec();
        let y = sig.iter().map(|&v| v * s).collect();
        let z = vec![0.0_f32; sig.len()];
        let x = sig.iter().map(|&v| v * c).collect();
        (w, y, z, x)
    }

    fn rms(buf: &[f32]) -> f32 {
        (buf.iter().map(|v| v * v).sum::<f32>() / buf.len() as f32).sqrt()
    }

    #[test]
    fn w04_layout_51_localizes_all_five_speakers_and_filters_lfe() {
        let sr = 48_000.0_f32;
        let n = 4096usize;
        let tone_1k: Vec<f32> = (0..n)
            .map(|i| 0.8 * (2.0 * PI * 1_000.0 * i as f32 / sr).sin())
            .collect();

        // Expected dominant speaker index: 0=L(+30), 1=R(-30), 2=C(0), 3=Ls(+110), 4=Rs(-110)
        let directions = [
            (30.0_f32, 0usize, "L"),
            (-30.0_f32, 1usize, "R"),
            (0.0_f32, 2usize, "C"),
            (110.0_f32, 3usize, "Ls"),
            (-110.0_f32, 4usize, "Rs"),
        ];

        for &(az, expected_idx, label) in &directions {
            let mut dec = FoaDecoder::new(sr);
            assert!(dec.set_parameter(PARAM_LAYOUT, 4.0));
            dec.reset();

            let (w, y, z, x) = encode_direction(az, &tone_1k);
            let mut fl = vec![0.0_f32; n];
            let mut fr = vec![0.0_f32; n];
            let mut rl = vec![0.0_f32; n];
            let mut rr = vec![0.0_f32; n];
            let mut c = vec![0.0_f32; n];
            let mut lfe = vec![0.0_f32; n];

            dec.process_planar_51(
                [&w, &y, &z, &x],
                [&mut fl, &mut fr],
                Some([&mut rl, &mut rr]),
                Some([&mut c, &mut lfe]),
            );

            for buf in [&fl, &fr, &rl, &rr, &c, &lfe] {
                assert!(buf.iter().all(|v| v.is_finite()));
            }

            let energies = [
                rms(&fl[1024..]),
                rms(&fr[1024..]),
                rms(&c[1024..]),
                rms(&rl[1024..]),
                rms(&rr[1024..]),
            ];
            let dominant = energies[expected_idx];
            assert!(
                dominant > 0.25,
                "{label} ({az} deg) expected strong output, got {dominant}"
            );
            for (idx, &e) in energies.iter().enumerate() {
                if idx != expected_idx {
                    assert!(
                        dominant > e,
                        "{label} ({az} deg) expected channel {expected_idx} ({dominant}) > channel {idx} ({e})"
                    );
                }
            }
            // 1 kHz tone should be strongly attenuated in the 120 Hz LFE channel.
            let lfe_1k = rms(&lfe[1024..]);
            assert!(
                lfe_1k < 1e-3,
                "1 kHz leaked into 120 Hz LFE channel: {lfe_1k}"
            );
        }

        // Low-frequency 60 Hz omnidirectional sub tone must pass cleanly through LFE.
        let sub_60: Vec<f32> = (0..n)
            .map(|i| 0.8 * (2.0 * PI * 60.0 * i as f32 / sr).sin())
            .collect();
        let zeros = vec![0.0_f32; n];
        let mut dec = FoaDecoder::new(sr);
        assert!(dec.set_parameter(PARAM_LAYOUT, 4.0));
        dec.reset();
        let mut fl = vec![0.0_f32; n];
        let mut fr = vec![0.0_f32; n];
        let mut rl = vec![0.0_f32; n];
        let mut rr = vec![0.0_f32; n];
        let mut c = vec![0.0_f32; n];
        let mut lfe = vec![0.0_f32; n];
        dec.process_planar_51(
            [&sub_60, &zeros, &zeros, &zeros],
            [&mut fl, &mut fr],
            Some([&mut rl, &mut rr]),
            Some([&mut c, &mut lfe]),
        );
        let lfe_60 = rms(&lfe[1024..]);
        assert!(
            lfe_60 > 0.20,
            "60 Hz omnidirectional sub tone missing from LFE: rms={lfe_60}"
        );
    }

    #[test]
    fn w04_center_lfe_is_silent_for_non_51_layouts() {
        let sr = 48_000.0_f32;
        let n = 512usize;
        let sub_60: Vec<f32> = (0..n)
            .map(|i| 0.8 * (2.0 * PI * 60.0 * i as f32 / sr).sin())
            .collect();
        let (w, y, z, x) = encode_direction(0.0, &sub_60);

        for layout in 0..=3 {
            let mut dec = FoaDecoder::new(sr);
            assert!(dec.set_parameter(PARAM_LAYOUT, layout as f32));
            dec.reset();
            let mut fl = vec![0.0_f32; n];
            let mut fr = vec![0.0_f32; n];
            let mut rl = vec![0.0_f32; n];
            let mut rr = vec![0.0_f32; n];
            let mut c = vec![1.0_f32; n];
            let mut lfe = vec![1.0_f32; n];
            dec.process_planar_51(
                [&w, &y, &z, &x],
                [&mut fl, &mut fr],
                Some([&mut rl, &mut rr]),
                Some([&mut c, &mut lfe]),
            );
            assert!(
                c.iter().all(|&v| v == 0.0) && lfe.iter().all(|&v| v == 0.0),
                "layout {layout} must output exact silence on centerLfe"
            );
        }
    }
}
