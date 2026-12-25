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

#[inline]
fn flush_denormal(x: f32) -> f32 {
    if x.abs() < 1e-24 { 0.0 } else { x }
}

pub struct SpatialPanner {
    sample_rate: f32,
    encoder: FoaEncoder,
    binaural: FoaBinaural,
    occlusion: f32,
    cur_occlusion: f32,
    occ_smooth: f32,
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
        let sr = sample_rate.max(8_000.0);
        let cap = max_frames.max(64);
        Self {
            sample_rate: sr,
            encoder: FoaEncoder::new(sr),
            binaural: FoaBinaural::new(sr),
            occlusion: 0.0,
            cur_occlusion: 0.0,
            occ_smooth: 1.0 - (-1.0 / (0.008 * sr)).exp(),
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
        self.cur_occlusion = self.occlusion;
        self.occ_lp_l = 0.0;
        self.occ_lp_r = 0.0;
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let frames = input[0].len().min(self.foa_w.len());
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;

        // Smoothed acoustic occlusion (LPF 18 kHz -> 350 Hz + level attenuation up to -12 dB)
        let target_occ = self.occlusion;
        let moving = (target_occ - self.cur_occlusion).abs() > 1e-5;
        if !moving && target_occ <= 1e-4 {
            self.cur_occlusion = 0.0;
            self.occ_l[..frames].copy_from_slice(&in_l[..frames]);
            self.occ_r[..frames].copy_from_slice(&in_r[..frames]);
            if frames > 0 {
                self.occ_lp_l = in_l[frames - 1];
                self.occ_lp_r = in_r[frames - 1];
            }
        } else if !moving {
            self.cur_occlusion = target_occ;
            let cutoff =
                (18_000.0 * (350.0 / 18_000.0_f32).powf(target_occ)).clamp(250.0, 18_000.0);
            let alpha = (1.0 - (-2.0 * PI * cutoff / self.sample_rate).exp()).clamp(0.01, 1.0);
            let gain = 10.0_f32.powf((-12.0 * target_occ) / 20.0);
            for i in 0..frames {
                self.occ_lp_l = flush_denormal(self.occ_lp_l + (in_l[i] - self.occ_lp_l) * alpha);
                self.occ_lp_r = flush_denormal(self.occ_lp_r + (in_r[i] - self.occ_lp_r) * alpha);
                self.occ_l[i] = self.occ_lp_l * gain;
                self.occ_r[i] = self.occ_lp_r * gain;
            }
        } else {
            // Sub-block coefficient update during smooth occlusion transitions.
            let smooth = self.occ_smooth;
            let mut i = 0;
            while i < frames {
                let end = (i + 16).min(frames);
                let occ = self.cur_occlusion;
                let cutoff = (18_000.0 * (350.0 / 18_000.0_f32).powf(occ)).clamp(250.0, 18_000.0);
                let alpha = (1.0 - (-2.0 * PI * cutoff / self.sample_rate).exp()).clamp(0.01, 1.0);
                for j in i..end {
                    self.cur_occlusion += (target_occ - self.cur_occlusion) * smooth;
                    let gain = 10.0_f32.powf((-12.0 * self.cur_occlusion) / 20.0);
                    self.occ_lp_l =
                        flush_denormal(self.occ_lp_l + (in_l[j] - self.occ_lp_l) * alpha);
                    self.occ_lp_r =
                        flush_denormal(self.occ_lp_r + (in_r[j] - self.occ_lp_r) * alpha);
                    self.occ_l[j] = self.occ_lp_l * gain;
                    self.occ_r[j] = self.occ_lp_r * gain;
                }
                i = end;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outer_distance_decouples_attenuation_and_air_absorption_beyond_50m() {
        let sr = 48_000.0;
        let frames = 2048;
        // High-frequency tone (8 kHz) exercises both inverse-distance attenuation and air absorption.
        let inp: Vec<f32> = (0..frames)
            .map(|i| 0.5 * (2.0 * PI * 8_000.0 * i as f32 / sr).sin())
            .collect();

        let render_at = |dist_m: f32, doppler: f32| -> (f32, f32) {
            let mut panner = SpatialPanner::new(sr, frames);
            assert!(panner.set_parameter(PARAM_SP_DISTANCE, dist_m));
            assert!(panner.set_parameter(PARAM_SP_ROLLOFF, 1.0));
            assert!(panner.set_parameter(PARAM_SP_AIR, 0.5));
            assert!(panner.set_parameter(PARAM_SP_DOPPLER, doppler));
            assert!(panner.set_parameter(PARAM_SP_BINAURAL, 0.0));
            panner.reset();
            assert!((panner.target_parameter(PARAM_SP_DISTANCE).unwrap() - dist_m).abs() < 1e-4);

            let mut out_l = vec![0.0; frames];
            let mut out_r = vec![0.0; frames];
            panner.process_planar([&inp, &inp], [&mut out_l, &mut out_r]);
            let rms = (out_l[frames / 2..].iter().map(|s| s * s).sum::<f32>()
                / (frames / 2) as f32)
                .sqrt();
            (rms, panner.target_parameter(PARAM_SP_DISTANCE).unwrap())
        };

        let (rms_50, d50) = render_at(50.0, 0.0);
        let (rms_80, d80) = render_at(80.0, 0.0);
        let (rms_300, d300) = render_at(300.0, 0.0);

        assert!((d50 - 50.0).abs() < 1e-4);
        assert!((d80 - 80.0).abs() < 1e-4);
        assert!((d300 - 300.0).abs() < 1e-4);
        assert!(
            rms_80 < rms_50 * 0.7,
            "80 m ({rms_80}) must attenuate cleanly below 50 m ({rms_50})"
        );
        assert!(
            rms_300 < rms_80 * 0.35,
            "300 m ({rms_300}) must attenuate cleanly below 80 m ({rms_80})"
        );

        // With Doppler enabled at 80 m vs 50 m, delay stays cleanly bounded (no double-delay/wrap)
        // while outer attenuation still differentiates 80 m from 50 m.
        let impulse_len = 10_000;
        let mut imp = vec![0.0f32; impulse_len];
        imp[0] = 1.0;

        let peak_index_and_gain = |dist_m: f32| -> (usize, f32) {
            let mut enc = FoaEncoder::new(sr);
            enc.set_parameter(PARAM_DISTANCE, dist_m);
            enc.set_parameter(PARAM_ROLLOFF, 1.0);
            enc.set_parameter(PARAM_AIR_ABSORPTION, 0.0);
            enc.set_parameter(PARAM_DOPPLER, 1.0);
            enc.reset();
            let mut w = vec![0.0; impulse_len];
            let mut y = vec![0.0; impulse_len];
            let mut z = vec![0.0; impulse_len];
            let mut x = vec![0.0; impulse_len];
            enc.process_planar([&imp, &imp], [&mut w, &mut y, &mut z, &mut x]);
            let (idx, _) = w
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .unwrap();
            let dc_sum: f32 = w.iter().sum();
            (idx, dc_sum)
        };

        let (idx_50, gain_50) = peak_index_and_gain(50.0);
        let (idx_80, gain_80) = peak_index_and_gain(80.0);
        assert_eq!(
            idx_50, idx_80,
            "Doppler delay should stay cleanly bounded at 50 m ceiling"
        );
        assert!(
            (gain_50 - 0.02).abs() < 1e-4,
            "expected 50 m gain 0.02, got {gain_50}"
        );
        assert!(
            (gain_80 - 0.0125).abs() < 1e-4,
            "expected 80 m gain 0.0125, got {gain_80}"
        );
    }
}
