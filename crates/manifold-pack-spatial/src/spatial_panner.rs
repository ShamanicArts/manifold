//! All-in-one 3D stereo/binaural object panner for game, VR, and interactive audio.
//!
//! Combines azimuth/elevation placement, inverse-distance attenuation, air absorption,
//! acoustic wall/helmet occlusion lowpass + cut, smooth Doppler delay, and a blend
//! between stereo constant-power panning and full HRTF ITD/ILD/pinna binaural output.

use std::f32::consts::PI;

use crate::foa_binaural::FoaBinaural;
use crate::foa_encoder::{
    FoaEncoder, PARAM_AIR_ABSORPTION, PARAM_AZIMUTH, PARAM_DISTANCE, PARAM_DOPPLER,
    PARAM_ELEVATION, PARAM_ROLLOFF,
};

pub const PARAM_SP_AZIMUTH: u32 = 0;
pub const PARAM_SP_ELEVATION: u32 = 1;
pub const PARAM_SP_DISTANCE: u32 = 2;
pub const PARAM_SP_ROLLOFF: u32 = 3;
pub const PARAM_SP_AIR: u32 = 4;
pub const PARAM_SP_OCCLUSION: u32 = 5;
pub const PARAM_SP_DOPPLER: u32 = 6;
pub const PARAM_SP_BINAURAL: u32 = 7;

pub struct SpatialPanner {
    sample_rate: f32,
    encoder: FoaEncoder,
    binaural: FoaBinaural,
    occlusion: f32,
    binaural_amt: f32,
    occ_lp_l: f32,
    occ_lp_r: f32,
    // Preallocated FOA scratch buffers (zero alloc in process)
    foa_w: Vec<f32>,
    foa_y: Vec<f32>,
    foa_z: Vec<f32>,
    foa_x: Vec<f32>,
    occ_l: Vec<f32>,
    occ_r: Vec<f32>,
}

impl SpatialPanner {
    pub fn new(sample_rate: f32, max_frames: usize) -> Self {
        let cap = max_frames.max(64);
        Self {
            sample_rate: sample_rate.max(8_000.0),
            encoder: FoaEncoder::new(sample_rate),
            binaural: FoaBinaural::new(sample_rate),
            occlusion: 0.0,
            binaural_amt: 1.0,
            occ_lp_l: 0.0,
            occ_lp_r: 0.0,
            foa_w: vec![0.0; cap],
            foa_y: vec![0.0; cap],
            foa_z: vec![0.0; cap],
            foa_x: vec![0.0; cap],
            occ_l: vec![0.0; cap],
            occ_r: vec![0.0; cap],
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_SP_AZIMUTH => self.encoder.set_parameter(PARAM_AZIMUTH, value),
            PARAM_SP_ELEVATION => self.encoder.set_parameter(PARAM_ELEVATION, value),
            PARAM_SP_DISTANCE => self.encoder.set_parameter(PARAM_DISTANCE, value),
            PARAM_SP_ROLLOFF => self.encoder.set_parameter(PARAM_ROLLOFF, value),
            PARAM_SP_AIR => self.encoder.set_parameter(PARAM_AIR_ABSORPTION, value),
            PARAM_SP_OCCLUSION => {
                self.occlusion = value.clamp(0.0, 1.0);
                true
            }
            PARAM_SP_DOPPLER => self.encoder.set_parameter(PARAM_DOPPLER, value),
            PARAM_SP_BINAURAL => {
                self.binaural_amt = value.clamp(0.0, 1.0);
                self.binaural
                    .set_parameter(crate::foa_binaural::PARAM_MIX, self.binaural_amt)
            }
            _ => false,
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            PARAM_SP_AZIMUTH => self.encoder.target_parameter(PARAM_AZIMUTH),
            PARAM_SP_ELEVATION => self.encoder.target_parameter(PARAM_ELEVATION),
            PARAM_SP_DISTANCE => self.encoder.target_parameter(PARAM_DISTANCE),
            PARAM_SP_ROLLOFF => self.encoder.target_parameter(PARAM_ROLLOFF),
            PARAM_SP_AIR => self.encoder.target_parameter(PARAM_AIR_ABSORPTION),
            PARAM_SP_OCCLUSION => Some(self.occlusion),
            PARAM_SP_DOPPLER => self.encoder.target_parameter(PARAM_DOPPLER),
            PARAM_SP_BINAURAL => Some(self.binaural_amt),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        self.encoder.reset();
        self.binaural.reset();
        self.occ_lp_l = 0.0;
        self.occ_lp_r = 0.0;
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let frames = input[0].len().min(self.foa_w.len());
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;

        // Apply acoustic occlusion (LPF 18 kHz -> 350 Hz + level attenuation up to -12 dB)
        let occ = self.occlusion;
        if occ > 1e-4 {
            let cutoff = (18_000.0 * (350.0 / 18_000.0_f32).powf(occ)).clamp(250.0, 18_000.0);
            let alpha = (1.0 - (-2.0 * PI * cutoff / self.sample_rate).exp()).clamp(0.01, 1.0);
            let gain = 10.0_f32.powf((-12.0 * occ) / 20.0);
            for i in 0..frames {
                self.occ_lp_l += (in_l[i] - self.occ_lp_l) * alpha;
                self.occ_lp_r += (in_r[i] - self.occ_lp_r) * alpha;
                self.occ_l[i] = self.occ_lp_l * gain;
                self.occ_r[i] = self.occ_lp_r * gain;
            }
        } else {
            self.occ_l[..frames].copy_from_slice(&in_l[..frames]);
            self.occ_r[..frames].copy_from_slice(&in_r[..frames]);
            if frames > 0 {
                self.occ_lp_l = in_l[frames - 1];
                self.occ_lp_r = in_r[frames - 1];
            }
        }

        self.encoder.process_planar(
            [&self.occ_l[..frames], &self.occ_r[..frames]],
            [
                &mut self.foa_w[..frames],
                &mut self.foa_y[..frames],
                &mut self.foa_z[..frames],
                &mut self.foa_x[..frames],
            ],
        );

        self.binaural.process_planar(
            [
                &self.foa_w[..frames],
                &self.foa_y[..frames],
                &self.foa_z[..frames],
                &self.foa_x[..frames],
            ],
            [&mut out_l[..frames], &mut out_r[..frames]],
        );
    }
}
