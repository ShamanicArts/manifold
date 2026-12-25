//! Studio 20-band stereo channel vocoder (`manifold/vocoder`).
//!
//! Splits the modulator (voice / drums / rhythm) and carrier (synth / chords)
//! across 20 logarithmically spaced 4th-order (cascaded 2x2-pole, 24 dB/oct
//! skirt) constant-peak bandpass filters (90 Hz..10 kHz), tracks each modulator
//! band envelope, remaps envelopes across bands via smoothed continuous
//! `formantShift` (-12..+12 st), blends 2nd-order highpass unvoiced
//! `sibilance`, applies bandwidth-compensated gain staging, and imparts the
//! vocal/rhythmic spectral shape onto the carrier with zero latency.

use std::f32::consts::PI;

use manifold_node::dsp_math::flush_denormal;

pub const PARAM_FORMANT_SHIFT: u32 = 0; // -12..+12 semitones
pub const PARAM_ATTACK_MS: u32 = 1; // 1..80 ms
pub const PARAM_RELEASE_MS: u32 = 2; // 5..400 ms
pub const PARAM_BANDWIDTH: u32 = 3; // 0.3..2.5 Q scale
pub const PARAM_SIBILANCE: u32 = 4; // 0..1 unvoiced consonant bypass
pub const PARAM_LEVEL: u32 = 5; // 0..4 makeup gain
pub const PARAM_MIX: u32 = 6; // 0..1

const NUM_BANDS: usize = 20;

#[derive(Clone, Copy)]
struct BandpassCoeffs {
    b0: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl BandpassCoeffs {
    fn compute(sr: f32, freq: f32, q: f32) -> Self {
        let w0 = 2.0 * PI * freq.clamp(40.0, sr * 0.44) / sr;
        let (s, c) = w0.sin_cos();
        let alpha = s / (2.0 * q.max(0.5));
        let inv = 1.0 / (1.0 + alpha);
        // Constant 0 dB peak gain bandpass (RBJ cookbook)
        Self {
            b0: alpha * inv,
            b2: -alpha * inv,
            a1: (-2.0 * c) * inv,
            a2: (1.0 - alpha) * inv,
        }
    }
}

/// 4th-order (two cascaded 2nd-order) constant-peak bandpass for crisp band isolation.
#[derive(Clone, Copy)]
struct Bandpass4 {
    c: BandpassCoeffs,
    z1a: f32,
    z2a: f32,
    z1b: f32,
    z2b: f32,
}

impl Bandpass4 {
    fn new() -> Self {
        Self {
            c: BandpassCoeffs {
                b0: 0.0,
                b2: 0.0,
                a1: 0.0,
                a2: 0.0,
            },
            z1a: 0.0,
            z2a: 0.0,
            z1b: 0.0,
            z2b: 0.0,
        }
    }

    fn reset(&mut self) {
        self.z1a = 0.0;
        self.z2a = 0.0;
        self.z1b = 0.0;
        self.z2b = 0.0;
    }

    #[inline]
    fn flush_denormals(&mut self) {
        self.z1a = flush_denormal(self.z1a);
        self.z2a = flush_denormal(self.z2a);
        self.z1b = flush_denormal(self.z1b);
        self.z2b = flush_denormal(self.z2b);
    }

    fn set(&mut self, c: BandpassCoeffs) {
        self.c = c;
    }

    #[inline(always)]
    fn process(&mut self, x: f32) -> f32 {
        let y1 = self.c.b0 * x + self.z1a;
        self.z1a = -self.c.a1 * y1 + self.z2a;
        self.z2a = self.c.b2 * x - self.c.a2 * y1;

        let y2 = self.c.b0 * y1 + self.z1b;
        self.z1b = -self.c.a1 * y2 + self.z2b;
        self.z2b = self.c.b2 * y1 - self.c.a2 * y2;
        y2
    }
}

/// 2nd-order Butterworth highpass for crisp unvoiced sibilance extraction (~5 kHz).
#[derive(Clone, Copy)]
struct SibilanceHp {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl SibilanceHp {
    fn new(sr: f32, freq: f32) -> Self {
        let w0 = 2.0 * PI * freq.clamp(1_500.0, sr * 0.42) / sr;
        let (s, c) = w0.sin_cos();
        let alpha = s / std::f32::consts::SQRT_2;
        let inv = 1.0 / (1.0 + alpha);
        Self {
            b0: ((1.0 + c) * 0.5) * inv,
            b1: -(1.0 + c) * inv,
            b2: ((1.0 + c) * 0.5) * inv,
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

    fn flush_denormals(&mut self) {
        self.z1 = flush_denormal(self.z1);
        self.z2 = flush_denormal(self.z2);
    }

    #[inline(always)]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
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

    cur_formant_shift: f32,
    cur_bandwidth: f32,
    cur_sibilance: f32,
    cur_level: f32,
    cur_mix: f32,
    cached_formant_shift: f32,
    cached_bandwidth: f32,
    bw_makeup: f32,
    param_smooth: f32,

    mod_bp: [Bandpass4; NUM_BANDS],
    car_bp_l: [Bandpass4; NUM_BANDS],
    car_bp_r: [Bandpass4; NUM_BANDS],
    env: [f32; NUM_BANDS],
    sib_hp: SibilanceHp,
    atk_coeff: f32,
    rel_coeff: f32,
}

impl Vocoder {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let atk_coeff = 1.0 - (-1.0 / ((8.0 * 0.001) * sr).max(1.0)).exp();
        let rel_coeff = 1.0 - (-1.0 / ((45.0 * 0.001) * sr).max(1.0)).exp();
        let param_smooth = (1.0 - (-1.0 / (0.012 * sr)).exp()).clamp(1e-5, 1.0);
        let mut s = Self {
            sample_rate: sr,
            formant_shift: 0.0,
            attack_ms: 8.0,
            release_ms: 45.0,
            bandwidth: 1.0,
            sibilance: 0.25,
            level: 2.2,
            mix: 1.0,
            cur_formant_shift: 0.0,
            cur_bandwidth: 1.0,
            cur_sibilance: 0.25,
            cur_level: 2.2,
            cur_mix: 1.0,
            cached_formant_shift: f32::NAN,
            cached_bandwidth: f32::NAN,
            bw_makeup: 1.0,
            param_smooth,
            mod_bp: [Bandpass4::new(); NUM_BANDS],
            car_bp_l: [Bandpass4::new(); NUM_BANDS],
            car_bp_r: [Bandpass4::new(); NUM_BANDS],
            env: [0.0; NUM_BANDS],
            sib_hp: SibilanceHp::new(sr, 5_000.0),
            atk_coeff,
            rel_coeff,
        };
        s.update_bands(0.0, 1.0);
        s
    }

    fn update_bands(&mut self, formant_shift: f32, bandwidth: f32) {
        self.cached_formant_shift = formant_shift;
        self.cached_bandwidth = bandwidth;
        let f_min = 90.0_f32;
        let f_max = (10_000.0_f32).min(self.sample_rate * 0.42);
        let ratio = (f_max / f_min).powf(1.0 / (NUM_BANDS as f32 - 1.0));
        let bw = bandwidth.clamp(0.3, 2.5);
        // Slightly lower per-stage Q for 4th-order cascade so overall -3 dB width matches
        // classic 20-band channel vocoder while delivering 24 dB/oct adjacent-band rejection.
        let q = (4.6 / bw).clamp(1.2, 18.0);
        // Compensate for the narrower equivalent noise bandwidth of the 4th-order
        // cascade relative to a 2nd-order filterbank so nominal loudness matches.
        self.bw_makeup = (2.8 / bw.sqrt()).clamp(1.8, 4.8);
        let shift_mul = 2.0_f32.powf(formant_shift / 12.0);
        for k in 0..NUM_BANDS {
            let f = f_min * ratio.powi(k as i32);
            self.mod_bp[k].set(BandpassCoeffs::compute(self.sample_rate, f, q));
            let f_car = (f * shift_mul).clamp(50.0, self.sample_rate * 0.44);
            let car_c = BandpassCoeffs::compute(self.sample_rate, f_car, q);
            self.car_bp_l[k].set(car_c);
            self.car_bp_r[k].set(car_c);
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_FORMANT_SHIFT => self.formant_shift = value.clamp(-12.0, 12.0),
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
            PARAM_BANDWIDTH => self.bandwidth = value.clamp(0.3, 2.5),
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
        self.sib_hp.reset();
        self.cur_formant_shift = self.formant_shift;
        self.cur_bandwidth = self.bandwidth;
        self.cur_sibilance = self.sibilance;
        self.cur_level = self.level;
        self.cur_mix = self.mix;
        self.update_bands(self.cur_formant_shift, self.cur_bandwidth);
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
        if frames == 0 {
            return;
        }
        let [cl, cr] = carrier;
        let [ol, or] = output;

        if self.mix <= 1e-5 && self.cur_mix <= 1e-5 {
            self.cur_mix = 0.0;
            self.cur_level = self.level;
            self.cur_sibilance = self.sibilance;
            self.cur_formant_shift = self.formant_shift;
            self.cur_bandwidth = self.bandwidth;
            for k in 0..NUM_BANDS {
                self.mod_bp[k].reset();
                self.car_bp_l[k].reset();
                self.car_bp_r[k].reset();
                self.env[k] = 0.0;
            }
            self.sib_hp.reset();
            ol[..frames].copy_from_slice(&cl[..frames]);
            or[..frames].copy_from_slice(&cr[..frames]);
            return;
        }

        // Fast path when modulator is silent and all band envelopes have decayed.
        let env_silent = self.env.iter().all(|e| *e < 1e-6)
            && self.sib_hp.z1.abs() < 1e-6
            && self.sib_hp.z2.abs() < 1e-6;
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
                self.cur_mix = self.mix;
                self.cur_level = self.level;
                self.cur_sibilance = self.sibilance;
                self.cur_formant_shift = self.formant_shift;
                self.cur_bandwidth = self.bandwidth;
                let dry = 1.0 - self.cur_mix;
                if dry <= 1e-5 {
                    ol[..frames].fill(0.0);
                    or[..frames].fill(0.0);
                } else {
                    for i in 0..frames {
                        ol[i] = cl[i] * dry;
                        or[i] = cr[i] * dry;
                    }
                }
                for k in 0..NUM_BANDS {
                    self.mod_bp[k].reset();
                    self.car_bp_l[k].reset();
                    self.car_bp_r[k].reset();
                    self.env[k] = 0.0;
                }
                self.sib_hp.reset();
                return;
            }
        }

        let atk = self.atk_coeff;
        let rel = self.rel_coeff;
        let ps = self.param_smooth;

        for start in (0..frames).step_by(32) {
            let end = (start + 32).min(frames);
            let sub_smooth = (1.0 - (1.0 - ps).powi((end - start) as i32)).min(1.0);
            self.cur_formant_shift += (self.formant_shift - self.cur_formant_shift) * sub_smooth;
            self.cur_bandwidth += (self.bandwidth - self.cur_bandwidth) * sub_smooth;
            if (self.cur_formant_shift - self.cached_formant_shift).abs() > 1e-3
                || (self.cur_bandwidth - self.cached_bandwidth).abs() > 1e-3
            {
                self.update_bands(self.cur_formant_shift, self.cur_bandwidth);
            }
            let bw_gain = self.bw_makeup;

            for i in start..end {
                self.cur_mix += (self.mix - self.cur_mix) * ps;
                self.cur_level += (self.level - self.cur_level) * ps;
                self.cur_sibilance += (self.sibilance - self.cur_sibilance) * ps;

                let wet = self.cur_mix;
                let dry = 1.0 - wet;
                let lvl = self.cur_level * bw_gain;
                let sib_gain = self.cur_sibilance * self.cur_level * 0.45;

                let car_l = cl[i];
                let car_r = cr[i];
                let mod_mono =
                    modulator.map_or(0.5 * (car_l + car_r), |[ml, mr]| 0.5 * (ml[i] + mr[i]));

                // 2nd-order 5 kHz Butterworth highpass for crisp unvoiced sibilants
                let hp = self.sib_hp.process(mod_mono);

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
                let wl = manifold_node::dsp_math::fast_tanh(sum_l * lvl + hp * sib_gain);
                let wr = manifold_node::dsp_math::fast_tanh(sum_r * lvl + hp * sib_gain);
                ol[i] = car_l * dry + wl * wet;
                or[i] = car_r * dry + wr * wet;
            }
        }
        self.sib_hp.flush_denormals();
        for k in 0..NUM_BANDS {
            self.mod_bp[k].flush_denormals();
            self.car_bp_l[k].flush_denormals();
            self.car_bp_r[k].flush_denormals();
            self.env[k] = flush_denormal(self.env[k]);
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

    #[test]
    fn fourth_order_filterbank_rejects_out_of_band_carrier_cleanly() {
        let sr = 48_000.0;
        let n = 8192usize;
        // Modulator excites ~400 Hz; carrier has only 3500 Hz -> 4th-order skirts must reject it.
        let mod_400: Vec<f32> = (0..n)
            .map(|i| 0.6 * (2.0 * PI * 400.0 * i as f32 / sr).sin())
            .collect();
        let car_400: Vec<f32> = (0..n)
            .map(|i| 0.6 * (2.0 * PI * 400.0 * i as f32 / sr).sin())
            .collect();
        let car_3500: Vec<f32> = (0..n)
            .map(|i| 0.6 * (2.0 * PI * 3_500.0 * i as f32 / sr).sin())
            .collect();
        let mut voc = Vocoder::new(sr);
        voc.set_parameter(PARAM_SIBILANCE, 0.0);
        let (mut ol, mut or) = (vec![0.0; n], vec![0.0; n]);
        voc.process_planar(
            [&car_400, &car_400],
            Some([&mod_400, &mod_400]),
            [&mut ol, &mut or],
        );
        let in_band = (ol[4096..].iter().map(|v| v * v).sum::<f32>() / 4096.0).sqrt();

        voc.reset();
        voc.process_planar(
            [&car_3500, &car_3500],
            Some([&mod_400, &mod_400]),
            [&mut ol, &mut or],
        );
        let out_of_band = (ol[4096..].iter().map(|v| v * v).sum::<f32>() / 4096.0).sqrt();
        let rej_db = 20.0 * (out_of_band.max(1e-9) / in_band.max(1e-9)).log10();
        assert!(
            rej_db < -35.0,
            "4th-order vocoder band isolation too weak: {rej_db:.1} dB"
        );
    }

    #[test]
    fn dry_bypass_clears_stale_envelope_before_silent_wet_reopen() {
        let sr = 48_000.0;
        let n = 4096usize;
        let car: Vec<f32> = (0..n).map(|i| ((i % 100) as f32 / 50.0) - 1.0).collect();
        let mod_sig: Vec<f32> = (0..n)
            .map(|i| 0.8 * (2.0 * PI * 400.0 * i as f32 / sr).sin())
            .collect();
        let silence = vec![0.0_f32; n];
        let mut ol = vec![0.0_f32; n];
        let mut or = vec![0.0_f32; n];

        let mut voc = Vocoder::new(sr);
        voc.process_planar([&car, &car], Some([&mod_sig, &mod_sig]), [&mut ol, &mut or]);

        // Switch fully dry (mix = 0) and run with silent modulator.
        assert!(voc.set_parameter(PARAM_MIX, 0.0));
        for _ in 0..8 {
            voc.process_planar([&car, &car], Some([&silence, &silence]), [&mut ol, &mut or]);
        }

        // Reopen wet (mix = 1) with silent modulator: must stay silent (no stale burst).
        assert!(voc.set_parameter(PARAM_MIX, 1.0));
        voc.process_planar(
            [&silence, &silence],
            Some([&silence, &silence]),
            [&mut ol, &mut or],
        );
        let rms = (ol.iter().map(|v| v * v).sum::<f32>() / n as f32).sqrt();
        assert!(
            rms < 1e-4,
            "dry bypass leaked stale vocoder energy on reopen: rms={rms}"
        );
    }

    #[test]
    fn zero_level_silences_unvoiced_sibilance_feed() {
        let sr = 48_000.0;
        let n = 4096usize;
        let car: Vec<f32> = (0..n).map(|i| ((i % 64) as f32 / 32.0) - 1.0).collect();
        // High-frequency 8 kHz modulator excites the 5 kHz sibilance highpass strongly.
        let mod_sib: Vec<f32> = (0..n)
            .map(|i| 0.8 * (2.0 * PI * 8_000.0 * i as f32 / sr).sin())
            .collect();
        let mut ol = vec![0.0_f32; n];
        let mut or = vec![0.0_f32; n];

        let mut voc = Vocoder::new(sr);
        assert!(voc.set_parameter(PARAM_LEVEL, 0.0));
        assert!(voc.set_parameter(PARAM_SIBILANCE, 1.0));
        assert!(voc.set_parameter(PARAM_MIX, 1.0));
        voc.reset();
        voc.process_planar([&car, &car], Some([&mod_sib, &mod_sib]), [&mut ol, &mut or]);
        let peak = ol
            .iter()
            .chain(or.iter())
            .fold(0.0_f32, |m, &v| m.max(v.abs()));
        assert_eq!(
            peak, 0.0,
            "level=0.0 with sibilance=1.0 and mix=1.0 must output exact silence, got peak={peak}"
        );
    }
}
