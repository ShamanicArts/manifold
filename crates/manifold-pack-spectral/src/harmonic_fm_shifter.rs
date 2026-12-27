//! $F_0$-locked Harmonic Ratio Shifter & Pitch-Tracked FM Mangler
//! (`manifold/harmonic-fm-shifter`).
//!
//! Uses a 12-pole phase-difference Hilbert allpass network (`I/Q` analytic pair)
//! locked to the detected fundamental pitch (`detectedHz`) to perform:
//! - Musical harmonic overtone shifting (`harmonics` in semitones + `ratio` harmonic multiple)
//! - Pitch-tracked phase/frequency modulation (`fmDepth` driven at `detectedHz * ratio`)
//!   that turns incoming vocals/synths into aggressive harmonic FM lead timbres
//!   while staying locked to the melody's pitch. Zero allocations in `process()`.

use std::f64::consts::TAU;

pub const DEFAULTS: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

/// Classic Olli Niemitalo 6+6-section Hilbert allpass coefficients (90-deg I/Q pair).
const COEFF_A: [f64; 4] = [0.6923878, 0.9360654322959, 0.9882295226860, 0.9987488452737];
const COEFF_B: [f64; 4] = [
    0.4021921162426,
    0.8561710882420,
    0.9722909545651,
    0.9952884791278,
];

#[derive(Clone, Copy, Default)]
struct Allpass2 {
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Allpass2 {
    #[inline]
    fn tick(&mut self, x: f64, a2: f64) -> f64 {
        let y = a2 * (x + self.y2) - self.x2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = if y.abs() < 1e-24 { 0.0 } else { y };
        self.y1
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

#[derive(Clone, Copy, Default)]
struct HilbertChannel {
    a: [Allpass2; 4],
    b: [Allpass2; 4],
    prev_a: f64,
}

impl HilbertChannel {
    #[inline]
    fn tick(&mut self, x: f64) -> (f64, f64) {
        let mut ya = x;
        for (ap, &c) in self.a.iter_mut().zip(&COEFF_A) {
            ya = ap.tick(ya, c * c);
        }
        let mut yb = x;
        for (ap, &c) in self.b.iter_mut().zip(&COEFF_B) {
            yb = ap.tick(yb, c * c);
        }
        // Branch A carries the 1-sample delay (Niemitalo 2001): `prev_a` lags `yb`
        // by 90 deg, so returning `(i = yb, q = prev_a)` makes `i*cos - q*sin`
        // select the upper sideband for positive `shift_hz` with >50 dB rejection.
        let q = self.prev_a;
        self.prev_a = ya;
        (yb, q)
    }

    fn reset(&mut self) {
        for ap in &mut self.a {
            ap.reset();
        }
        for ap in &mut self.b {
            ap.reset();
        }
        self.prev_a = 0.0;
    }
}

pub struct HarmonicFmShifter {
    sample_rate: f64,
    harmonics: f32, // -12..+12 semitones of harmonic shift
    ratio: f32,     // 0.25..4.0 harmonic FM / overtone ratio
    fm_depth: f32,  // 0..1 pitch-tracked phase/FM index
    mix: f32,       // 0..1
    /// 0 = legacy semitone formula, 1 = linear harmonic-multiple shift.
    shift_mode: f32,

    hilbert: [HilbertChannel; 2],
    shift_phase: f64,
    fm_phase: f64,
    cur_harm: f64,
    cur_fm: f64,
    cur_mix: f32,
    param_smooth: f64,
}

impl HarmonicFmShifter {
    pub fn new(sample_rate: f32, params: [f32; 4]) -> Self {
        let sr = (sample_rate as f64).max(8_000.0);
        let mut s = Self {
            sample_rate: sr,
            harmonics: 0.0,
            ratio: 1.0,
            fm_depth: 0.0,
            mix: 1.0,
            shift_mode: 0.0,
            hilbert: [HilbertChannel::default(); 2],
            shift_phase: 0.0,
            fm_phase: 0.0,
            cur_harm: 0.0,
            cur_fm: 0.0,
            cur_mix: 1.0,
            param_smooth: 1.0 - (-1.0 / (0.003 * sr)).exp(),
        };
        for (id, &v) in params.iter().enumerate() {
            s.set_parameter(id as u32, v);
        }
        s.cur_harm = f64::from(s.harmonics);
        s.cur_fm = f64::from(s.fm_depth);
        s.cur_mix = s.mix;
        s
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.harmonics = value.clamp(-12.0, 12.0),
            1 => self.ratio = value.clamp(0.25, 4.0),
            2 => self.fm_depth = value.clamp(0.0, 1.0),
            3 => self.mix = value.clamp(0.0, 1.0),
            4 => self.shift_mode = value.round().clamp(0.0, 1.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.harmonics),
            1 => Some(self.ratio),
            2 => Some(self.fm_depth),
            3 => Some(self.mix),
            4 => Some(self.shift_mode),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        for h in &mut self.hilbert {
            h.reset();
        }
        self.shift_phase = 0.0;
        self.fm_phase = 0.0;
        self.cur_harm = f64::from(self.harmonics);
        self.cur_fm = f64::from(self.fm_depth);
        self.cur_mix = self.mix;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn process_planar(
        &mut self,
        input: &[&[f32]],
        detected_hz_cv: Option<&[f32]>,
        harmonics_cv: Option<&[f32]>,
        ratio_cv: Option<&[f32]>,
        fm_cv: Option<&[f32]>,
        output: &mut [&mut [f32]],
    ) {
        let frames = output.first().map_or(0, |c| c.len());
        if frames == 0 || input.is_empty() {
            return;
        }
        let in_l = input[0];
        let in_r = if input.len() > 1 { input[1] } else { input[0] };
        let stereo_out = output.len() > 1;
        let (out_l, mut out_r) = if stereo_out {
            let (first, rest) = output.split_at_mut(1);
            (&mut first[0][..frames], Some(&mut rest[0][..frames]))
        } else {
            (&mut output[0][..frames], None)
        };

        let target_mix = self.mix;
        let bypassed = target_mix <= 1e-5 && self.cur_mix <= 1e-5;

        // Fast neutral bypass when harmonics == 0 and fm_depth == 0 (skips Hilbert + sin_cos)
        if !bypassed
            && self.harmonics.abs() < 1e-4
            && self.fm_depth < 1e-4
            && self.cur_harm.abs() < 1e-4
            && self.cur_fm < 1e-4
        {
            let harm_cv_active = harmonics_cv
                .map(|b| b.iter().take(frames).any(|v| v.abs() >= 1e-4))
                .unwrap_or(false);
            let fm_cv_active = fm_cv
                .map(|b| b.iter().take(frames).any(|&v| v >= 1e-4))
                .unwrap_or(false);
            if !harm_cv_active && !fm_cv_active {
                out_l.copy_from_slice(&in_l[..frames]);
                if let Some(ref mut r) = out_r {
                    r.copy_from_slice(&in_r[..frames]);
                }
                return;
            }
        }

        let ps = self.param_smooth;
        let harmonic_mode = self.shift_mode >= 0.5;
        for i in 0..frames {
            let xl = in_l[i];
            let xr = in_r[i];
            if bypassed {
                out_l[i] = xl;
                if let Some(ref mut r) = out_r {
                    r[i] = xr;
                }
                continue;
            }

            let raw_det = detected_hz_cv.map_or(0.0, |b| b[i]);
            let f0 = if raw_det > 20.0 {
                f64::from(raw_det.clamp(45.0, 1600.0))
            } else {
                160.0
            };
            let tgt_harm =
                f64::from((self.harmonics + harmonics_cv.map_or(0.0, |b| b[i])).clamp(-12.0, 12.0));
            let raw_ratio = ratio_cv.map_or(0.0, |b| b[i]);
            let ratio = if raw_ratio > 0.01 {
                f64::from(raw_ratio.clamp(0.25, 4.0))
            } else {
                f64::from(self.ratio)
            };
            let tgt_fm = f64::from((self.fm_depth + fm_cv.map_or(0.0, |b| b[i])).clamp(0.0, 1.0));

            self.cur_harm += (tgt_harm - self.cur_harm) * ps;
            self.cur_fm += (tgt_fm - self.cur_fm) * ps;
            self.cur_mix += (target_mix - self.cur_mix) * ps as f32;

            let harm_st = self.cur_harm;
            let fm_depth = self.cur_fm;
            let mix = self.cur_mix;
            let dry = 1.0 - mix;

            if harm_st.abs() < 1e-4 && fm_depth < 1e-4 {
                out_l[i] = xl;
                if let Some(ref mut r) = out_r {
                    r[i] = xr;
                }
                continue;
            }

            // Pitch-locked SSB harmonic shift.
            // Legacy (mode 0): deltaHz = f0 * (2^(harm_st/12) - 1) * ratio
            // Harmonic (mode 1): deltaHz = f0 * harm_st * ratio (exact integer multiples)
            let shift_hz = if harmonic_mode {
                f0 * harm_st * ratio
            } else {
                f0 * (2.0_f64.powf(harm_st / 12.0) - 1.0) * ratio
            };
            let fm_hz = (f0 * ratio).clamp(20.0, self.sample_rate * 0.42);

            self.shift_phase =
                (self.shift_phase + TAU * shift_hz / self.sample_rate).rem_euclid(TAU);
            self.fm_phase = (self.fm_phase + TAU * fm_hz / self.sample_rate).rem_euclid(TAU);

            // Pitch-tracked phase modulation of the analytic signal!
            let mod_angle = self.shift_phase + fm_depth * 3.2 * self.fm_phase.sin();
            let (s_osc, c_osc) = mod_angle.sin_cos();

            let (il, ql) = self.hilbert[0].tick(f64::from(xl));
            let wl = (il * c_osc - ql * s_osc) as f32;

            out_l[i] = dry * xl + mix * wl;
            if let Some(ref mut r) = out_r {
                let (ir, qr) = self.hilbert[1].tick(f64::from(xr));
                let wr = (ir * c_osc - qr * s_osc) as f32;
                r[i] = dry * xr + mix * wr;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harmonic_fm_shifter_modulates_signal_audibly() {
        let sr = 48_000.0;
        let frames = 4096;
        let input: Vec<f32> = (0..frames)
            .map(|i| (2.0 * std::f32::consts::PI * 220.0 * i as f32 / sr).sin() * 0.5)
            .collect();
        let det = vec![220.0f32; frames];
        let mut s = HarmonicFmShifter::new(sr, [7.0, 2.0, 0.65, 1.0]);
        let mut out_l = vec![0.0f32; frames];
        let mut outs = [&mut out_l[..]];
        s.process_planar(&[&input], Some(&det), None, None, None, &mut outs);
        let diff_rms = (out_l[1024..]
            .iter()
            .zip(&input[1024..])
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f32>()
            / 3072.0)
            .sqrt();
        assert!(
            diff_rms > 0.2,
            "expected strong pitch-locked harmonic/FM shift, diff={diff_rms}"
        );
    }

    #[test]
    fn hilbert_quadrature_suppresses_unwanted_sideband() {
        let sr = 48_000.0;
        let frames = 48_000;
        let f0 = 440.0f64;
        // Shift up by +12 st (ratio 1.0 -> +f0 -> 880 Hz), zero FM.
        let input: Vec<f32> = (0..frames)
            .map(|i| (TAU * f0 * i as f64 / sr as f64).sin() as f32)
            .collect();
        let det = vec![f0 as f32; frames];
        let mut s = HarmonicFmShifter::new(sr, [12.0, 1.0, 0.0, 1.0]);
        let mut out_l = vec![0.0f32; frames];
        let mut outs = [&mut out_l[..]];
        s.process_planar(&[&input], Some(&det), None, None, None, &mut outs);

        let steady = &out_l[12_000..];
        let amp = |hz: f64| -> f64 {
            let (mut re, mut im) = (0.0, 0.0);
            for (n, &x) in steady.iter().enumerate() {
                let (sn, cs) = (TAU * hz * n as f64 / sr as f64).sin_cos();
                re += f64::from(x) * cs;
                im += f64::from(x) * sn;
            }
            2.0 * re.hypot(im) / steady.len() as f64
        };
        let wanted = amp(880.0);
        // Unwanted lower sideband at 440 - 440 = DC (or check 220 Hz +12 st -> 440 vs DC, use +7 st!)
        assert!(wanted > 0.95, "wanted shifted tone too weak: {wanted}");

        // Check +7 st shift (440 -> ~659.25 Hz, unwanted image at ~220.75 Hz).
        let mut s2 = HarmonicFmShifter::new(sr, [7.0, 1.0, 0.0, 1.0]);
        let mut out2 = vec![0.0f32; frames];
        let mut outs2 = [&mut out2[..]];
        s2.process_planar(&[&input], Some(&det), None, None, None, &mut outs2);
        let steady2 = &out2[12_000..];
        let amp2 = |hz: f64| -> f64 {
            let (mut re, mut im) = (0.0, 0.0);
            for (n, &x) in steady2.iter().enumerate() {
                let (sn, cs) = (TAU * hz * n as f64 / sr as f64).sin_cos();
                re += f64::from(x) * cs;
                im += f64::from(x) * sn;
            }
            2.0 * re.hypot(im) / steady2.len() as f64
        };
        let shift_hz = f0 * (2.0_f64.powf(7.0 / 12.0) - 1.0);
        let upper = amp2(f0 + shift_hz);
        let lower = amp2(f0 - shift_hz);
        assert!(upper > 0.95, "expected upper sideband ~1.0, got {upper}");
        assert!(
            lower < 0.01,
            "unwanted lower sideband leaked (Hilbert quadrature broken): {lower}"
        );
    }
    fn dominant_peak_hz(samples: &[f32], sr: f64, lo_hz: f64, hi_hz: f64) -> (f64, f64) {
        let mut best_hz = lo_hz;
        let mut best_amp = -1.0f64;
        let mut hz = lo_hz;
        while hz <= hi_hz {
            let w = TAU * hz / sr;
            let (sin_w, cos_w) = w.sin_cos();
            let (mut c, mut s) = (1.0f64, 0.0f64);
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for &x in samples {
                re += f64::from(x) * c;
                im += f64::from(x) * s;
                let nc = c * cos_w - s * sin_w;
                let ns = s * cos_w + c * sin_w;
                c = nc;
                s = ns;
            }
            let amp = 2.0 * re.hypot(im) / samples.len() as f64;
            if amp > best_amp {
                best_amp = amp;
                best_hz = hz;
            }
            hz += 0.5;
        }
        (best_hz, best_amp)
    }

    #[test]
    fn harmonic_shift_mode_produces_exact_harmonic_multiple() {
        let sr = 48_000.0;
        let frames = 24_000;
        let f0 = 220.0f64;
        let input: Vec<f32> = (0..frames)
            .map(|i| (TAU * f0 * i as f64 / sr as f64).sin() as f32 * 0.5)
            .collect();
        let det = vec![f0 as f32; frames];

        // Harmonic mode: harmonics=2 -> +2*f0 -> 3*f0 = 660 Hz.
        let mut harmonic = HarmonicFmShifter::new(sr, [2.0, 1.0, 0.0, 1.0]);
        assert!(harmonic.set_parameter(4, 1.0));
        assert_eq!(harmonic.target_parameter(4), Some(1.0));
        let mut out_h = vec![0.0f32; frames];
        {
            let mut outs = [&mut out_h[..]];
            harmonic.process_planar(&[&input], Some(&det), None, None, None, &mut outs);
        }
        assert!(out_h.iter().all(|v| v.is_finite()));
        let steady = &out_h[8192..];
        let (peak_hz, peak_amp) = dominant_peak_hz(steady, f64::from(sr), 100.0, 1200.0);
        assert!(
            (peak_hz - 660.0).abs() < 5.0,
            "harmonic mode peak drifted from 660 Hz: {peak_hz:.2} Hz (amp {peak_amp:.3})"
        );
        assert!(
            peak_amp > 0.35,
            "harmonic mode expected strong 660 Hz energy, amp={peak_amp:.3}"
        );

        // Legacy default mode (shiftMode=0) keeps the semitone formula:
        // 220 * 2^(2/12) = 246.94 Hz, not 660 Hz.
        let mut legacy = HarmonicFmShifter::new(sr, [2.0, 1.0, 0.0, 1.0]);
        assert_eq!(legacy.target_parameter(4), Some(0.0));
        let mut out_l = vec![0.0f32; frames];
        {
            let mut outs = [&mut out_l[..]];
            legacy.process_planar(&[&input], Some(&det), None, None, None, &mut outs);
        }
        let steady_l = &out_l[8192..];
        let (legacy_hz, legacy_amp) = dominant_peak_hz(steady_l, f64::from(sr), 100.0, 1200.0);
        let expected_legacy = f0 * 2.0_f64.powf(2.0 / 12.0);
        assert!(
            (legacy_hz - expected_legacy).abs() < 5.0,
            "legacy mode peak drifted from {expected_legacy:.2} Hz: {legacy_hz:.2} Hz"
        );
        assert!(
            legacy_amp > 0.35,
            "legacy mode tone too weak: {legacy_amp:.3}"
        );
    }
}
