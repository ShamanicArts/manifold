//! Atomic phase-coherent STFT Spectral Freeze & Bin-Persistence Smear
//! (`manifold/spectral-freeze`).
//!
//! Decomposes the STFT spectral smear/freeze engine out of monolithic hybrid
//! effects into a clean reusable building block:
//! - 512-point 4× Hann COLA stereo STFT (`hop = 128`, `latency = 512` samples)
//!   with latency-matched dry delay line so `mix = 0.5` aligns cleanly without
//!   double-transient artifacts.
//! - `freeze` (`0 | 1`): locks per-bin magnitudes and advances phases smoothly
//!   at each bin's tracked instantaneous frequency for silky, artifact-free pads.
//! - `decay` (`0..0.995`): per-hop exponential bin magnitude persistence (smear).
//! - `tiltDb` (`-12..12`): linear log-frequency spectral brightness tilt across
//!   bins so frozen textures can gently darken or shimmer.
//!
//! Zero heap allocations in `process()`.

use std::f32::consts::{PI, TAU};

use crate::stereo_fft::{StereoFft, StereoSpectrum};

pub const PARAM_FREEZE: u32 = 0;
pub const PARAM_DECAY: u32 = 1;
pub const PARAM_TILT_DB: u32 = 2;
pub const PARAM_MIX: u32 = 3;

pub const PARAM_COUNT: usize = 4;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.0, 0.85, 0.0, 1.0];

pub const FFT_SIZE: usize = 512;
pub const HOP_SIZE: usize = 128;
const BINS: usize = FFT_SIZE / 2 + 1;
// Exact COLA gain for 4× Hann analysis + Hann synthesis: sum(w^2) = 1.5 -> scale = 1 / 1.5.
const COLA_SCALE: f32 = 1.0 / 1.5;

#[inline]
fn wrap_pi(mut x: f32) -> f32 {
    while x > PI {
        x -= TAU;
    }
    while x < -PI {
        x += TAU;
    }
    x
}

pub struct SpectralFreeze {
    sample_rate: f32,
    fft: StereoFft,
    window: [f32; FFT_SIZE],
    expected_dphi: [f32; BINS],

    in_fifo: [[f32; FFT_SIZE]; 2],
    out_fifo: [[f32; FFT_SIZE]; 2],
    ola: [[f32; FFT_SIZE]; 2],
    dry_delay: [[f32; FFT_SIZE]; 2],
    dry_write: usize,
    hop_pos: usize,

    work_l: [f32; FFT_SIZE],
    work_r: [f32; FFT_SIZE],
    spectrum: StereoSpectrum,

    held_mag: [[f32; BINS]; 2],
    prev_in_phase: [[f32; BINS]; 2],
    inst_freq: [[f32; BINS]; 2],
    synth_phase: [[f32; BINS]; 2],

    target: [f32; PARAM_COUNT],
    cur_mix: f32,
    mix_alpha: f32,
}

impl SpectralFreeze {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(1000.0);
        let mut window = [0.0_f32; FFT_SIZE];
        for (i, w) in window.iter_mut().enumerate() {
            *w = 0.5 * (1.0 - (TAU * i as f32 / FFT_SIZE as f32).cos());
        }
        let mut expected_dphi = [0.0_f32; BINS];
        for (k, dphi) in expected_dphi.iter_mut().enumerate() {
            *dphi = TAU * HOP_SIZE as f32 * k as f32 / FFT_SIZE as f32;
        }
        let mix_alpha = (1.0 - (-1.0 / (0.005 * sr)).exp()).clamp(1e-5, 1.0);
        Self {
            sample_rate: sr,
            fft: StereoFft::new(FFT_SIZE),
            window,
            expected_dphi,
            in_fifo: [[0.0; FFT_SIZE]; 2],
            out_fifo: [[0.0; FFT_SIZE]; 2],
            ola: [[0.0; FFT_SIZE]; 2],
            dry_delay: [[0.0; FFT_SIZE]; 2],
            dry_write: 0,
            hop_pos: 0,
            work_l: [0.0; FFT_SIZE],
            work_r: [0.0; FFT_SIZE],
            spectrum: StereoSpectrum::new(FFT_SIZE),
            held_mag: [[0.0; BINS]; 2],
            prev_in_phase: [[0.0; BINS]; 2],
            inst_freq: [[0.0; BINS]; 2],
            synth_phase: [[0.0; BINS]; 2],
            target: DEFAULTS,
            cur_mix: DEFAULTS[3],
            mix_alpha,
        }
    }

    pub fn latency_samples(&self) -> usize {
        FFT_SIZE
    }

    pub fn tail_samples(&self) -> u32 {
        if self.target[0] >= 0.5 {
            (self.sample_rate * 4.0) as u32
        } else {
            let decay = self.target[1].clamp(0.0, 0.995);
            if decay <= 1e-4 {
                FFT_SIZE as u32
            } else {
                let hops = (-6.907_755_4 / decay.ln()).ceil().clamp(1.0, 2000.0) as u32;
                (hops * HOP_SIZE as u32 + FFT_SIZE as u32).min((self.sample_rate * 8.0) as u32)
            }
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_FREEZE => {
                self.target[0] = if value >= 0.5 { 1.0 } else { 0.0 };
                true
            }
            PARAM_DECAY => {
                self.target[1] = value.clamp(0.0, 0.995);
                true
            }
            PARAM_TILT_DB => {
                self.target[2] = value.clamp(-12.0, 12.0);
                true
            }
            PARAM_MIX => {
                self.target[3] = value.clamp(0.0, 1.0);
                true
            }
            _ => false,
        }
    }

    pub fn parameter_target(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.in_fifo = [[0.0; FFT_SIZE]; 2];
        self.out_fifo = [[0.0; FFT_SIZE]; 2];
        self.ola = [[0.0; FFT_SIZE]; 2];
        self.dry_delay = [[0.0; FFT_SIZE]; 2];
        self.dry_write = 0;
        self.hop_pos = 0;
        self.held_mag = [[0.0; BINS]; 2];
        self.prev_in_phase = [[0.0; BINS]; 2];
        self.inst_freq = [[0.0; BINS]; 2];
        self.synth_phase = [[0.0; BINS]; 2];
        self.cur_mix = self.target[3];
    }

    fn process_hop(&mut self) {
        for i in 0..FFT_SIZE {
            let w = self.window[i];
            self.work_l[i] = self.in_fifo[0][i] * w;
            self.work_r[i] = self.in_fifo[1][i] * w;
        }
        self.fft
            .forward(&mut self.work_l, &mut self.work_r, &mut self.spectrum);

        let frozen = self.target[0] >= 0.5;
        let decay = self.target[1].clamp(0.0, 0.995);
        let tilt_db = self.target[2];
        let inv_bins = 1.0 / (BINS - 1) as f32;

        for ch in 0..2 {
            for k in 0..BINS {
                let re = self.spectrum.re[ch][k];
                let im = self.spectrum.im[ch][k];
                let mag = re.hypot(im);
                let phase = im.atan2(re);

                if !frozen {
                    let delta = wrap_pi(phase - self.prev_in_phase[ch][k] - self.expected_dphi[k]);
                    self.inst_freq[ch][k] = self.expected_dphi[k] + delta;
                    self.prev_in_phase[ch][k] = phase;

                    if decay <= 1e-4 {
                        self.held_mag[ch][k] = mag;
                        self.synth_phase[ch][k] = phase;
                    } else {
                        let decayed = self.held_mag[ch][k] * decay;
                        if mag >= decayed {
                            self.held_mag[ch][k] = mag;
                            self.synth_phase[ch][k] = phase;
                        } else {
                            self.held_mag[ch][k] = decayed;
                            self.synth_phase[ch][k] =
                                wrap_pi(self.synth_phase[ch][k] + self.inst_freq[ch][k]);
                        }
                    }
                } else {
                    self.synth_phase[ch][k] =
                        wrap_pi(self.synth_phase[ch][k] + self.inst_freq[ch][k]);
                }

                let norm_k = k as f32 * inv_bins;
                let tilt_gain = if tilt_db.abs() > 1e-4 {
                    10.0_f32.powf((tilt_db * (norm_k - 0.5)) / 20.0)
                } else {
                    1.0
                };
                let out_mag = self.held_mag[ch][k] * tilt_gain;
                let (s, c) = self.synth_phase[ch][k].sin_cos();
                self.spectrum.re[ch][k] = out_mag * c;
                self.spectrum.im[ch][k] = out_mag * s;
            }
        }

        self.fft
            .inverse(&self.spectrum, &mut self.work_l, &mut self.work_r);

        for i in 0..FFT_SIZE {
            let w = self.window[i] * COLA_SCALE;
            self.ola[0][i] += self.work_l[i] * w;
            self.ola[1][i] += self.work_r[i] * w;
        }

        for ch in 0..2 {
            self.out_fifo[ch][..HOP_SIZE].copy_from_slice(&self.ola[ch][..HOP_SIZE]);
            self.ola[ch].copy_within(HOP_SIZE..FFT_SIZE, 0);
            self.ola[ch][FFT_SIZE - HOP_SIZE..].fill(0.0);
        }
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
        let target_mix = self.target[3];
        let mix_alpha = self.mix_alpha;

        let [out_l, out_r] = output;
        for ((&xl, &xr), (ol, or)) in input[0][..frames]
            .iter()
            .zip(&input[1][..frames])
            .zip(out_l[..frames].iter_mut().zip(&mut out_r[..frames]))
        {
            let in_l = if xl.is_finite() { xl } else { 0.0 };
            let in_r = if xr.is_finite() { xr } else { 0.0 };

            // Dry latency delay matches STFT analysis+synthesis latency exactly.
            let dry_l = self.dry_delay[0][self.dry_write];
            let dry_r = self.dry_delay[1][self.dry_write];
            self.dry_delay[0][self.dry_write] = in_l;
            self.dry_delay[1][self.dry_write] = in_r;
            self.dry_write = (self.dry_write + 1) & (FFT_SIZE - 1);

            let write_idx = (FFT_SIZE - HOP_SIZE) + self.hop_pos;
            self.in_fifo[0][write_idx] = in_l;
            self.in_fifo[1][write_idx] = in_r;

            let wet_l = self.out_fifo[0][self.hop_pos];
            let wet_r = self.out_fifo[1][self.hop_pos];

            self.hop_pos += 1;
            if self.hop_pos >= HOP_SIZE {
                self.hop_pos = 0;
                self.process_hop();
                self.in_fifo[0].copy_within(HOP_SIZE..FFT_SIZE, 0);
                self.in_fifo[1].copy_within(HOP_SIZE..FFT_SIZE, 0);
            }

            self.cur_mix += (target_mix - self.cur_mix) * mix_alpha;
            let dry_g = 1.0 - self.cur_mix;
            *ol = dry_l * dry_g + wet_l * self.cur_mix;
            *or = dry_r * dry_g + wet_r * self.cur_mix;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spectral_freeze_sustains_frozen_spectrum_and_aligns_neutral_mix() {
        let sr = 48_000.0;
        let mut sf = SpectralFreeze::new(sr);
        sf.set_parameter(PARAM_DECAY, 0.0);
        sf.set_parameter(PARAM_MIX, 1.0);
        sf.reset();

        // Feed 440 Hz tone, then freeze and feed silence -> frozen pad must sustain!
        let n = 4096;
        let tone: Vec<f32> = (0..n)
            .map(|i| (TAU * 440.0 * i as f32 / sr).sin())
            .collect();
        let (mut ol, mut or) = (vec![0.0_f32; n], vec![0.0_f32; n]);
        sf.process_planar([&tone, &tone], [&mut ol, &mut or]);

        sf.set_parameter(PARAM_FREEZE, 1.0);
        let silence = vec![0.0_f32; n];
        let (mut fl, mut fr) = (vec![0.0_f32; n], vec![0.0_f32; n]);
        sf.process_planar([&silence, &silence], [&mut fl, &mut fr]);

        let tail_rms = (fl[n / 2..].iter().map(|&v| v * v).sum::<f32>() / (n / 2) as f32).sqrt();
        assert!(
            tail_rms > 0.3,
            "frozen spectrum must sustain during silence (rms={tail_rms})"
        );
        assert!(fl.iter().all(|v| v.is_finite()));

        // Neutral mix = 0.5 impulse test: dry and wet must align at latency_samples() without double spike!
        sf.set_parameter(PARAM_FREEZE, 0.0);
        sf.set_parameter(PARAM_DECAY, 0.0);
        sf.set_parameter(PARAM_MIX, 0.5);
        sf.reset();
        let mut imp = vec![0.0_f32; 2048];
        imp[100] = 1.0;
        let (mut il, mut ir) = (vec![0.0_f32; 2048], vec![0.0_f32; 2048]);
        sf.process_planar([&imp, &imp], [&mut il, &mut ir]);
        let peak_idx = il
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .map(|(i, _)| i)
            .unwrap();
        assert_eq!(
            peak_idx,
            100 + FFT_SIZE,
            "neutral 50% mix dry and wet impulses must align at latency"
        );
        assert!(
            (il[peak_idx] - 1.0).abs() < 0.05,
            "aligned dry+wet impulse must sum near 1.0 (got {})",
            il[peak_idx]
        );
    }
}
