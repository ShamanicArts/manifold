//! 8-stereo-input DAW summing bus mixer with per-channel gain, constant-power pan,
//! click-free mute, solo-in-place, master dB fader, and master peak/RMS meters.

use std::f32::consts::{FRAC_PI_2, SQRT_2};

pub const NUM_BUSES: usize = 8;
pub const PARAM_MASTER_DB: u32 = 32;

pub struct BusMixer {
    gains: [f32; NUM_BUSES],
    pans: [f32; NUM_BUSES],
    mutes: [bool; NUM_BUSES],
    solos: [bool; NUM_BUSES],
    master_db: f32,

    cur_gains: [f32; NUM_BUSES],
    cur_pans: [f32; NUM_BUSES],
    cur_master: f32,
    smooth: f32,

    peak_l: f32,
    peak_r: f32,
    rms_l: f32,
    rms_r: f32,
}

impl BusMixer {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        Self {
            gains: [1.0; NUM_BUSES],
            pans: [0.0; NUM_BUSES],
            mutes: [false; NUM_BUSES],
            solos: [false; NUM_BUSES],
            master_db: 0.0,
            cur_gains: [1.0; NUM_BUSES],
            cur_pans: [0.0; NUM_BUSES],
            cur_master: 1.0,
            smooth: 1.0 - (-1.0 / (0.005 * sr)).exp(),
            peak_l: 0.0,
            peak_r: 0.0,
            rms_l: 0.0,
            rms_r: 0.0,
        }
    }

    /// Parameter layout:
    /// - `0..8`:   gain1..gain8 (0.0..2.0)
    /// - `8..16`:  pan1..pan8 (-1.0..1.0)
    /// - `16..24`: mute1..mute8 (0/1)
    /// - `24..32`: solo1..solo8 (0/1)
    /// - `32`:     masterDb (-60..+12 dB)
    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        let idx = id as usize;
        match idx {
            0..=7 => self.gains[idx] = value.clamp(0.0, 2.0),
            8..=15 => self.pans[idx - 8] = value.clamp(-1.0, 1.0),
            16..=23 => self.mutes[idx - 16] = value >= 0.5,
            24..=31 => self.solos[idx - 24] = value >= 0.5,
            32 => self.master_db = value.clamp(-60.0, 12.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        let idx = id as usize;
        Some(match idx {
            0..=7 => self.gains[idx],
            8..=15 => self.pans[idx - 8],
            16..=23 => f32::from(self.mutes[idx - 16]),
            24..=31 => f32::from(self.solos[idx - 24]),
            32 => self.master_db,
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        let any_solo = self.solos.iter().any(|&s| s);
        for k in 0..NUM_BUSES {
            let active = if any_solo {
                self.solos[k]
            } else {
                !self.mutes[k]
            };
            self.cur_gains[k] = if active { self.gains[k] } else { 0.0 };
            self.cur_pans[k] = self.pans[k];
        }
        self.cur_master = if self.master_db <= -59.5 {
            0.0
        } else {
            10.0_f32.powf(self.master_db / 20.0)
        };
        self.peak_l = 0.0;
        self.peak_r = 0.0;
        self.rms_l = 0.0;
        self.rms_r = 0.0;
    }

    pub fn meter(&self, band: usize) -> Option<f32> {
        Some(match band {
            0 => self.peak_l,
            1 => self.peak_r,
            2 => self.rms_l,
            3 => self.rms_r,
            _ => return None,
        })
    }

    pub fn process_planar(
        &mut self,
        inputs: [Option<[&[f32]; 2]>; NUM_BUSES],
        output: [&mut [f32]; 2],
    ) {
        let frames = output[0].len();
        let [out_l, out_r] = output;
        let any_solo = self.solos.iter().any(|&s| s);
        let target_master = if self.master_db <= -59.5 {
            0.0
        } else {
            10.0_f32.powf(self.master_db / 20.0)
        };
        let c = self.smooth;

        let mut target_eff = [0.0f32; NUM_BUSES];
        for (k, eff) in target_eff.iter_mut().enumerate() {
            let active = if any_solo {
                self.solos[k]
            } else {
                !self.mutes[k]
            };
            *eff = if active { self.gains[k] } else { 0.0 };
        }

        let mut pk_l = 0.0f32;
        let mut pk_r = 0.0f32;
        let mut sq_l = 0.0f32;
        let mut sq_r = 0.0f32;

        for i in 0..frames {
            self.cur_master += (target_master - self.cur_master) * c;
            let mut sum_l = 0.0f32;
            let mut sum_r = 0.0f32;
            for (k, bus) in inputs.iter().enumerate() {
                self.cur_gains[k] += (target_eff[k] - self.cur_gains[k]) * c;
                self.cur_pans[k] += (self.pans[k] - self.cur_pans[k]) * c;
                if let Some([bl, br]) = bus {
                    let g = self.cur_gains[k];
                    if g > 1e-6 {
                        let ang = (self.cur_pans[k] + 1.0) * 0.5 * FRAC_PI_2;
                        sum_l += bl[i] * g * ang.cos() * SQRT_2;
                        sum_r += br[i] * g * ang.sin() * SQRT_2;
                    }
                }
            }
            let ml = sum_l * self.cur_master;
            let mr = sum_r * self.cur_master;
            out_l[i] = ml;
            out_r[i] = mr;
            pk_l = pk_l.max(ml.abs());
            pk_r = pk_r.max(mr.abs());
            sq_l += ml * ml;
            sq_r += mr * mr;
        }

        // Flush decaying gain/pan smoothers at the block boundary for wasm32.
        for k in 0..NUM_BUSES {
            self.cur_gains[k] = manifold_node::dsp_math::flush_denormal(self.cur_gains[k]);
            self.cur_pans[k] = manifold_node::dsp_math::flush_denormal(self.cur_pans[k]);
        }
        self.cur_master = manifold_node::dsp_math::flush_denormal(self.cur_master);

        let inv_n = 1.0 / (frames.max(1) as f32);
        self.peak_l = pk_l;
        self.peak_r = pk_r;
        self.rms_l = (sq_l * inv_n).sqrt();
        self.rms_r = (sq_r * inv_n).sqrt();
    }
}
