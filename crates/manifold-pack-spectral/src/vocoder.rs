//! Classic 20-band stereo channel vocoder (`manifold/vocoder`).
//!
//! Splits the modulator (voice / drums / rhythm) and carrier (synth / chords)
//! across 20 logarithmically spaced bandpass bands (90 Hz..10 kHz), tracks each
//! modulator band envelope, remaps envelopes across bands via continuous
//! `formantShift` (-12..+12 st), blends unvoiced high-frequency `sibilance`, and
//! imparts the vocal/rhythmic spectral shape onto the carrier with zero latency.

use std::f32::consts::PI;

pub const PARAM_FORMANT_SHIFT: u32 = 0; // -12..+12 semitones
pub const PARAM_ATTACK_MS: u32 = 1; // 1..80 ms
pub const PARAM_RELEASE_MS: u32 = 2; // 5..400 ms
pub const PARAM_BANDWIDTH: u32 = 3; // 0.3..2.5 Q scale
pub const PARAM_SIBILANCE: u32 = 4; // 0..1 unvoiced consonant bypass
pub const PARAM_LEVEL: u32 = 5; // 0..4 makeup gain
pub const PARAM_MIX: u32 = 6; // 0..1

const NUM_BANDS: usize = 20;

#[derive(Clone, Copy)]
struct Bandpass {
    b0: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Bandpass {
    fn new() -> Self {
        Self {
            b0: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    #[inline]
    fn flush_denormals(&mut self) {
        self.z1 = manifold_node::dsp_math::flush_denormal(self.z1);
        self.z2 = manifold_node::dsp_math::flush_denormal(self.z2);
    }

    fn set(&mut self, sr: f32, freq: f32, q: f32) {
        let w0 = 2.0 * PI * freq.clamp(40.0, sr * 0.44) / sr;
        let (s, c) = w0.sin_cos();
        let alpha = s / (2.0 * q.max(0.5));
        let inv = 1.0 / (1.0 + alpha);
        // Constant 0 dB peak gain bandpass
        self.b0 = alpha * inv;
        self.b2 = -alpha * inv;
        self.a1 = (-2.0 * c) * inv;
        self.a2 = (1.0 - alpha) * inv;
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = -self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

pub struct Vocoder {
    sample_rate: f32,
    formant_shift: f32,
    attack_ms: f32,
    release_ms: f32,
    bandwidth: f32,
    sibilance: f32,
    level: f32,
    mix: f32,

    mod_bp: [Bandpass; NUM_BANDS],
    car_bp_l: [Bandpass; NUM_BANDS],
    car_bp_r: [Bandpass; NUM_BANDS],
    env: [f32; NUM_BANDS],
    sib_hp: f32,
    sib_x1: f32,
    atk_coeff: f32,
    rel_coeff: f32,
    sib_r: f32,
}

impl Vocoder {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let atk_coeff = 1.0 - (-1.0 / ((8.0 * 0.001) * sr).max(1.0)).exp();
        let rel_coeff = 1.0 - (-1.0 / ((45.0 * 0.001) * sr).max(1.0)).exp();
        let sib_r = (-2.0 * PI * 4_500.0 / sr).exp();
        let mut s = Self {
            sample_rate: sr,
            formant_shift: 0.0,
            attack_ms: 8.0,
            release_ms: 45.0,
            bandwidth: 1.0,
            sibilance: 0.25,
            level: 2.2,
            mix: 1.0,
            mod_bp: [Bandpass::new(); NUM_BANDS],
            car_bp_l: [Bandpass::new(); NUM_BANDS],
            car_bp_r: [Bandpass::new(); NUM_BANDS],
            env: [0.0; NUM_BANDS],
            sib_hp: 0.0,
            sib_x1: 0.0,
            atk_coeff,
            rel_coeff,
            sib_r,
        };
        s.update_bands();
        s
    }

    fn update_bands(&mut self) {
        let f_min = 90.0_f32;
        let f_max = (10_000.0_f32).min(self.sample_rate * 0.42);
        let ratio = (f_max / f_min).powf(1.0 / (NUM_BANDS as f32 - 1.0));
        let q = (5.5 / self.bandwidth.clamp(0.3, 2.5)).clamp(1.5, 20.0);
        let shift_mul = 2.0_f32.powf(self.formant_shift / 12.0);
        for k in 0..NUM_BANDS {
            let f = f_min * ratio.powi(k as i32);
            self.mod_bp[k].set(self.sample_rate, f, q);
            let f_car = (f * shift_mul).clamp(50.0, self.sample_rate * 0.44);
            self.car_bp_l[k].set(self.sample_rate, f_car, q);
            self.car_bp_r[k].set(self.sample_rate, f_car, q);
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_FORMANT_SHIFT => {
                self.formant_shift = value.clamp(-12.0, 12.0);
                self.update_bands();
            }
            PARAM_ATTACK_MS => {
                self.attack_ms = value.clamp(1.0, 80.0);
                self.atk_coeff =
                    1.0 - (-1.0 / ((self.attack_ms * 0.001) * self.sample_rate).max(1.0)).exp();
            }
            PARAM_RELEASE_MS => {
                self.release_ms = value.clamp(5.0, 400.0);
                self.rel_coeff =
                    1.0 - (-1.0 / ((self.release_ms * 0.001) * self.sample_rate).max(1.0)).exp();
            }
            PARAM_BANDWIDTH => {
                self.bandwidth = value.clamp(0.3, 2.5);
                self.update_bands();
            }
            PARAM_SIBILANCE => self.sibilance = value.clamp(0.0, 1.0),
            PARAM_LEVEL => self.level = value.clamp(0.0, 4.0),
            PARAM_MIX => self.mix = value.clamp(0.0, 1.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_FORMANT_SHIFT => self.formant_shift,
            PARAM_ATTACK_MS => self.attack_ms,
            PARAM_RELEASE_MS => self.release_ms,
            PARAM_BANDWIDTH => self.bandwidth,
            PARAM_SIBILANCE => self.sibilance,
            PARAM_LEVEL => self.level,
            PARAM_MIX => self.mix,
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        for k in 0..NUM_BANDS {
            self.mod_bp[k].reset();
            self.car_bp_l[k].reset();
            self.car_bp_r[k].reset();
            self.env[k] = 0.0;
        }
        self.sib_hp = 0.0;
        self.sib_x1 = 0.0;
    }

    pub fn process_planar(
        &mut self,
        carrier: [&[f32]; 2],
        modulator: Option<[&[f32]; 2]>,
        output: [&mut [f32]; 2],
    ) {
        let frames = carrier[0]
            .len()
            .min(carrier[1].len())
            .min(output[0].len())
            .min(output[1].len());
        let [cl, cr] = carrier;
        let [ol, or] = output;
        let wet = self.mix;
        if wet <= 1e-5 {
            ol[..frames].copy_from_slice(&cl[..frames]);
            or[..frames].copy_from_slice(&cr[..frames]);
            return;
        }
        let dry = 1.0 - wet;

        // Fast path when modulator is silent and all band envelopes have decayed.
        let env_silent = self.env.iter().all(|e| *e < 1e-6)
            && self.sib_hp.abs() < 1e-6
            && self.sib_x1.abs() < 1e-6;
        if env_silent {
            let mut mod_peak = 0.0f32;
            match modulator {
                Some([ml, mr]) => {
                    for i in 0..frames {
                        mod_peak = mod_peak.max(ml[i].abs().max(mr[i].abs()));
                    }
                }
                None => {
                    for i in 0..frames {
                        mod_peak = mod_peak.max(cl[i].abs().max(cr[i].abs()));
                    }
                }
            }
            if mod_peak <= 1e-7 {
                if dry <= 1e-5 {
                    ol[..frames].fill(0.0);
                    or[..frames].fill(0.0);
                } else {
                    for i in 0..frames {
                        ol[i] = cl[i] * dry;
                        or[i] = cr[i] * dry;
                    }
                }
                return;
            }
        }

        let atk = self.atk_coeff;
        let rel = self.rel_coeff;
        let sib_r = self.sib_r;
        let lvl = self.level;
        let sib = self.sibilance;

        for i in 0..frames {
            let car_l = cl[i];
            let car_r = cr[i];
            let mod_mono =
                modulator.map_or(0.5 * (car_l + car_r), |[ml, mr]| 0.5 * (ml[i] + mr[i]));

            // High-pass modulator for crisp unvoiced sibilants
            let hp = sib_r * (self.sib_hp + mod_mono - self.sib_x1);
            self.sib_x1 = mod_mono;
            self.sib_hp = hp;

            let mut sum_l = 0.0f32;
            let mut sum_r = 0.0f32;
            for k in 0..NUM_BANDS {
                let m = self.mod_bp[k].process(mod_mono).abs();
                let c = if m > self.env[k] { atk } else { rel };
                self.env[k] += (m - self.env[k]) * c;
                let e = self.env[k];
                sum_l += self.car_bp_l[k].process(car_l) * e;
                sum_r += self.car_bp_r[k].process(car_r) * e;
            }
            let wl = manifold_node::dsp_math::fast_tanh(sum_l * lvl + hp * sib * 0.45);
            let wr = manifold_node::dsp_math::fast_tanh(sum_r * lvl + hp * sib * 0.45);
            ol[i] = car_l * dry + wl * wet;
            or[i] = car_r * dry + wr * wet;
        }
        self.sib_hp = manifold_node::dsp_math::flush_denormal(self.sib_hp);
        for k in 0..NUM_BANDS {
            self.mod_bp[k].flush_denormals();
            self.car_bp_l[k].flush_denormals();
            self.car_bp_r[k].flush_denormals();
            self.env[k] = manifold_node::dsp_math::flush_denormal(self.env[k]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vocoder_imprints_modulator_envelope_onto_carrier() {
        let mut voc = Vocoder::new(48_000.0);
        let n = 4096usize;
        // Bright saw-like carrier, silent modulator -> silent output
        let car: Vec<f32> = (0..n).map(|i| ((i % 100) as f32 / 50.0) - 1.0).collect();
        let silence = vec![0.0f32; n];
        let mod_sig: Vec<f32> = (0..n)
            .map(|i| 0.6 * (2.0 * PI * 750.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut ol = vec![0.0; n];
        let mut or = vec![0.0; n];
        voc.process_planar([&car, &car], Some([&silence, &silence]), [&mut ol, &mut or]);
        let rms_silent: f32 = (ol[1024..].iter().map(|v| v * v).sum::<f32>() / 3072.0).sqrt();
        assert!(
            rms_silent < 1e-4,
            "silent modulator must gate vocoder output"
        );

        voc.process_planar([&car, &car], Some([&mod_sig, &mod_sig]), [&mut ol, &mut or]);
        let rms_voiced: f32 = (ol[1024..].iter().map(|v| v * v).sum::<f32>() / 3072.0).sqrt();
        assert!(
            rms_voiced > 0.05,
            "voiced modulator must open vocoder carrier, got {rms_voiced}"
        );
    }
}
