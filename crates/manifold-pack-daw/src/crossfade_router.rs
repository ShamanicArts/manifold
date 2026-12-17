//! 4-stereo-input equal-power A/B/C/D stem & DAW monitor controller.
//!
//! Smoothly crossfades across 4 stereo sources (`position` 0..3) with studio
//! monitor section utilities: Dim (-20 dB), Mono Sum check, Solo-Side check,
//! master output gain, and click-free mute.

use std::f32::consts::FRAC_PI_2;

pub const PARAM_POSITION: u32 = 0; // 0..3 (A=0, B=1, C=2, D=3)
pub const PARAM_DIM: u32 = 1; // 0/1 (-20 dB)
pub const PARAM_MONO: u32 = 2; // 0/1 (L+R mono compatibility check)
pub const PARAM_SOLO_SIDE: u32 = 3; // 0/1 (L-R side-only check)
pub const PARAM_GAIN_DB: u32 = 4; // -24..+12 dB
pub const PARAM_MUTE: u32 = 5; // 0/1

pub struct CrossfadeRouter {
    position: f32,
    dim: bool,
    mono: bool,
    solo_side: bool,
    gain_db: f32,
    mute: bool,

    cur_pos: f32,
    cur_gain: f32,
    smooth: f32,
}

impl CrossfadeRouter {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        Self {
            position: 0.0,
            dim: false,
            mono: false,
            solo_side: false,
            gain_db: 0.0,
            mute: false,
            cur_pos: 0.0,
            cur_gain: 1.0,
            smooth: 1.0 - (-1.0 / (0.006 * sr)).exp(),
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_POSITION => self.position = value.clamp(0.0, 3.0),
            PARAM_DIM => self.dim = value >= 0.5,
            PARAM_MONO => self.mono = value >= 0.5,
            PARAM_SOLO_SIDE => self.solo_side = value >= 0.5,
            PARAM_GAIN_DB => self.gain_db = value.clamp(-24.0, 12.0),
            PARAM_MUTE => self.mute = value >= 0.5,
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_POSITION => self.position,
            PARAM_DIM => f32::from(self.dim),
            PARAM_MONO => f32::from(self.mono),
            PARAM_SOLO_SIDE => f32::from(self.solo_side),
            PARAM_GAIN_DB => self.gain_db,
            PARAM_MUTE => f32::from(self.mute),
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        self.cur_pos = self.position;
        self.cur_gain = self.target_gain();
    }

    #[inline]
    fn target_gain(&self) -> f32 {
        if self.mute {
            return 0.0;
        }
        let dim_db = if self.dim { -20.0 } else { 0.0 };
        10.0_f32.powf((self.gain_db + dim_db) / 20.0)
    }

    pub fn process_planar(&mut self, inputs: [Option<[&[f32]; 2]>; 4], output: [&mut [f32]; 2]) {
        let frames = output[0].len();
        let [out_l, out_r] = output;
        let tg = self.target_gain();
        let c = self.smooth;

        for i in 0..frames {
            self.cur_pos += (self.position - self.cur_pos) * c;
            self.cur_gain += (tg - self.cur_gain) * c;

            let p = self.cur_pos.clamp(0.0, 3.0);
            let idx = (p.floor() as usize).min(2);
            let frac = p - idx as f32;
            let ga = (frac * FRAC_PI_2).cos();
            let gb = (frac * FRAC_PI_2).sin();

            let (al, ar) = inputs[idx].map_or((0.0, 0.0), |[l, r]| (l[i], r[i]));
            let (bl, br) = inputs[idx + 1].map_or((0.0, 0.0), |[l, r]| (l[i], r[i]));
            let mut l = al * ga + bl * gb;
            let mut r = ar * ga + br * gb;

            if self.solo_side {
                let side = 0.5 * (l - r);
                l = side;
                r = -side;
            } else if self.mono {
                let mid = 0.5 * (l + r);
                l = mid;
                r = mid;
            }

            out_l[i] = l * self.cur_gain;
            out_r[i] = r * self.cur_gain;
        }
    }
}
