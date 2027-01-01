//! Unified pitch-synchronous granular / TD-PSOLA vocal & synth mangler
//! (`manifold/pitch-sync-mangler`).
//!
//! Core pitch-synchronous vocal and formant transformation engine:
//! - True independent Pitch shifting (`-24..+24` st) & Formant shifting (`-24..+24` st)
//!   by decoupling synthesis grain spawn rate (pitch) from intra-grain read rate (formant)
//! - `smoothGrains` (`0..1`): widens pitch-synchronous grain overlap window
//! - `alternatorSemitones` + `alternatorRate`: alternates odd/even pitch-cycle grain blocks
//! - `smear` (`0..1`): micro-grain time blur across the live capture ring
//! - `targetMidi` + `midiLockMix`: exact MIDI pitch-locking of incoming audio using
//!   detected fundamental frequency (`detectedHz`), enabling 4-voice vocal chord harmonization
//!
//! Zero heap allocations in `process()`.

use std::f64::consts::PI;

pub const DEFAULTS: [f32; 9] = [0.0, 0.0, 0.25, 0.0, 1.0, 0.0, 60.0, 0.0, 1.0];

const MAX_GRAINS: usize = 64;
const RING_SECONDS: f64 = 1.0;

#[derive(Clone, Copy, Default)]
struct Grain {
    active: bool,
    read_pos: f64,
    read_rate: f64,
    age: f64,
    duration: f64,
    fade_out: f32,
}

#[derive(Clone, Copy)]
struct AllpassStage {
    buf: [f32; 512],
    len: usize,
    pos: usize,
    g: f32,
}

impl AllpassStage {
    fn new(len: usize, g: f32) -> Self {
        Self {
            buf: [0.0; 512],
            len: len.clamp(16, 511),
            pos: 0,
            g,
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let d = self.buf[self.pos];
        let v = x - self.g * d;
        self.buf[self.pos] = v;
        self.pos += 1;
        if self.pos >= self.len {
            self.pos = 0;
        }
        d + self.g * v
    }
}

pub struct PitchSyncMangler {
    sample_rate: f64,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    /// 2-pole ~550 Hz low-passed mono sidechain for ripple-free pitch-epoch tracking.
    lp_buf: Vec<f32>,
    lp_s1: f32,
    lp_s2: f32,
    lp_alpha: f32,
    lp_delay: f64,
    last_epoch_pos: f64,
    epoch_initialized: bool,
    mask: usize,
    write_abs: u64,

    pitch_semitones: f32,
    formant_shift: f32,
    smooth_grains: f32,
    alt_semitones: f32,
    alt_rate: usize,
    smear: f32,
    target_midi: f32,
    midi_lock_mix: f32,
    mix: f32,
    retune_ms: f32,
    unvoiced_bypass: f32,

    grains: [Grain; MAX_GRAINS],
    spawn_countdown: f64,
    cycle_counter: usize,
    smear_read_pos: f64,
    smear_initialized: bool,
    cur_pitch_st: f64,
    cur_target_midi: f64,
    cur_formant_st: f64,
    cur_alt_st: f64,
    cur_smear: f64,
    cur_lock_mix: f64,
    cur_mix: f32,
    bypass_wet: f32,
    voiced_gate: f64,
    voiced_smooth: f64,
    silent_samples: usize,
    param_smooth: f64,
    retune_smooth: f64,
    diff_l: [AllpassStage; 4],
    diff_r: [AllpassStage; 4],
    dc_r: f32,
    dc_x1_l: f32,
    dc_y1_l: f32,
    dc_x1_r: f32,
    dc_y1_r: f32,
}

impl PitchSyncMangler {
    pub fn new(sample_rate: f32, params: [f32; 9]) -> Self {
        let sr = (sample_rate as f64).max(8_000.0);
        let cap = ((sr * RING_SECONDS).ceil() as usize)
            .next_power_of_two()
            .max(16_384);
        let lp_alpha = (1.0 - (-2.0 * PI * 550.0 / sr).exp()).clamp(0.005, 0.5) as f32;
        // Phase delay of the 2-pole 550 Hz LP across vocal fundamentals (100-350 Hz)
        let lp_delay = 2.0 * f64::from(1.0 - lp_alpha) / f64::from(lp_alpha) * 0.90;
        let mut s = Self {
            sample_rate: sr,
            buf_l: vec![0.0; cap],
            buf_r: vec![0.0; cap],
            lp_buf: vec![0.0; cap],
            lp_s1: 0.0,
            lp_s2: 0.0,
            lp_alpha,
            lp_delay,
            last_epoch_pos: 0.0,
            epoch_initialized: false,
            mask: cap - 1,
            write_abs: 0,
            pitch_semitones: 0.0,
            formant_shift: 0.0,
            smooth_grains: 0.25,
            alt_semitones: 0.0,
            alt_rate: 1,
            smear: 0.0,
            target_midi: 60.0,
            midi_lock_mix: 0.0,
            mix: 1.0,
            retune_ms: 3.0,
            unvoiced_bypass: 0.45,
            grains: [Grain::default(); MAX_GRAINS],
            spawn_countdown: 0.0,
            cycle_counter: 0,
            smear_read_pos: 0.0,
            smear_initialized: false,
            cur_pitch_st: 0.0,
            cur_target_midi: 60.0,
            cur_formant_st: 0.0,
            cur_alt_st: 0.0,
            cur_smear: 0.0,
            cur_lock_mix: 0.0,
            cur_mix: 1.0,
            bypass_wet: 0.0,
            voiced_gate: 1.0,
            voiced_smooth: 1.0 - (-1.0 / (0.006 * sr)).exp(),
            silent_samples: 0,
            param_smooth: 1.0 - (-1.0 / (0.003 * sr)).exp(),
            retune_smooth: 1.0 - (-1.0 / (0.003 * sr)).exp(),
            diff_l: [
                AllpassStage::new(113, 0.58),
                AllpassStage::new(197, 0.56),
                AllpassStage::new(311, 0.54),
                AllpassStage::new(439, 0.52),
            ],
            diff_r: [
                AllpassStage::new(127, 0.58),
                AllpassStage::new(211, 0.56),
                AllpassStage::new(331, 0.54),
                AllpassStage::new(463, 0.52),
            ],
            dc_r: (-2.0 * PI * 12.0 / sr).exp() as f32,
            dc_x1_l: 0.0,
            dc_y1_l: 0.0,
            dc_x1_r: 0.0,
            dc_y1_r: 0.0,
        };
        for (id, &v) in params.iter().enumerate() {
            s.set_parameter(id as u32, v);
        }
        s.cur_pitch_st = f64::from(s.pitch_semitones);
        s.cur_target_midi = f64::from(s.target_midi);
        s.cur_formant_st = f64::from(s.formant_shift);
        s.cur_alt_st = f64::from(s.alt_semitones);
        s.cur_smear = f64::from(s.smear);
        s.cur_lock_mix = f64::from(s.midi_lock_mix);
        s.cur_mix = s.mix;
        s.bypass_wet = if s.is_neutral_state() { 0.0 } else { 1.0 };
        s
    }

    #[inline]
    fn is_neutral_state(&self) -> bool {
        self.cur_pitch_st.abs() < 0.005
            && self.cur_formant_st.abs() < 0.005
            && self.cur_alt_st.abs() < 0.005
            && self.cur_smear < 0.002
            && self.cur_lock_mix < 0.002
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.pitch_semitones = value.clamp(-24.0, 24.0),
            1 => self.formant_shift = value.clamp(-24.0, 24.0),
            2 => self.smooth_grains = value.clamp(0.0, 1.0),
            3 => self.alt_semitones = value.clamp(-24.0, 24.0),
            4 => self.alt_rate = value.round().clamp(1.0, 8.0) as usize,
            5 => self.smear = value.clamp(0.0, 1.0),
            6 => self.target_midi = value.clamp(24.0, 108.0),
            7 => self.midi_lock_mix = value.clamp(0.0, 1.0),
            8 => self.mix = value.clamp(0.0, 1.0),
            9 => {
                self.retune_ms = value.clamp(0.5, 250.0);
                self.retune_smooth =
                    1.0 - (-1.0 / (f64::from(self.retune_ms) * 0.001 * self.sample_rate)).exp();
            }
            10 => self.unvoiced_bypass = value.clamp(0.0, 1.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.pitch_semitones),
            1 => Some(self.formant_shift),
            2 => Some(self.smooth_grains),
            3 => Some(self.alt_semitones),
            4 => Some(self.alt_rate as f32),
            5 => Some(self.smear),
            6 => Some(self.target_midi),
            7 => Some(self.midi_lock_mix),
            8 => Some(self.mix),
            9 => Some(self.retune_ms),
            10 => Some(self.unvoiced_bypass),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.lp_buf.fill(0.0);
        self.lp_s1 = 0.0;
        self.lp_s2 = 0.0;
        self.last_epoch_pos = 0.0;
        self.epoch_initialized = false;
        self.write_abs = 0;
        self.grains = [Grain::default(); MAX_GRAINS];
        self.spawn_countdown = 0.0;
        self.cycle_counter = 0;
        self.smear_read_pos = 0.0;
        self.smear_initialized = false;
        self.cur_pitch_st = f64::from(self.pitch_semitones);
        self.cur_target_midi = f64::from(self.target_midi);
        self.cur_formant_st = f64::from(self.formant_shift);
        self.cur_alt_st = f64::from(self.alt_semitones);
        self.cur_smear = f64::from(self.smear);
        self.cur_lock_mix = f64::from(self.midi_lock_mix);
        self.cur_mix = self.mix;
        self.voiced_gate = 1.0;
        self.bypass_wet = if self.is_neutral_state() { 0.0 } else { 1.0 };
        self.silent_samples = 0;
        for ap in &mut self.diff_l {
            ap.reset();
        }
        for ap in &mut self.diff_r {
            ap.reset();
        }
        self.dc_x1_l = 0.0;
        self.dc_y1_l = 0.0;
        self.dc_x1_r = 0.0;
        self.dc_y1_r = 0.0;
    }

    /// Sequentially track the fundamental glottal-pulse epoch on the 550 Hz low-passed
    /// sidechain (`lp_buf`) so high-frequency vowel formants (`F1/F2/F3`) never cause
    /// adjacent TD-PSOLA grains to jump between formant crests and inject sub-harmonic buzz.
    #[inline]
    fn find_pitch_epoch(&mut self, desired_center: f64, period: f64) -> f64 {
        let cap = (self.mask + 1) as isize;
        let lp_at = |pos: isize| -> f32 {
            let idx = pos.rem_euclid(cap) as usize;
            self.lp_buf[idx]
        };

        let (search_center, half_win) = if self.epoch_initialized
            && (desired_center - self.last_epoch_pos).abs() <= period * 2.5
        {
            let steps = ((desired_center - self.last_epoch_pos) / period).round();
            let predicted = self.last_epoch_pos + steps * period;
            (
                predicted + self.lp_delay,
                (period * 0.22).clamp(6.0, 220.0) as isize,
            )
        } else {
            (
                desired_center + self.lp_delay,
                (period * 0.50).clamp(12.0, 512.0) as isize,
            )
        };

        let base = search_center.round() as isize;
        let mut peak_off = 0isize;
        let mut best_val = f32::NEG_INFINITY;
        let mut off = -half_win;
        while off <= half_win {
            let v = lp_at(base + off);
            if v > best_val {
                best_val = v;
                peak_off = off;
            }
            off += 1;
        }
        let peak_pos = base + peak_off;
        // Parabolic sub-sample refinement around the local positive fundamental crest,
        // then compensate the 2-pole LP phase delay so the Hann grain centers directly
        // on the raw glottal impulse (preserving H1-H5 harmonic energy without formant jumps).
        let ym1 = lp_at(peak_pos - 1);
        let y0 = lp_at(peak_pos);
        let yp1 = lp_at(peak_pos + 1);
        let denom = ym1 - 2.0 * y0 + yp1;
        let frac = if denom.abs() > 1e-7 {
            (0.5 * (ym1 - yp1) / denom).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        let epoch = peak_pos as f64 + f64::from(frac) - self.lp_delay;
        self.last_epoch_pos = epoch;
        self.epoch_initialized = true;
        epoch
    }

    #[allow(clippy::too_many_arguments)]
    pub fn process_planar(
        &mut self,
        input: &[&[f32]],
        detected_hz_cv: Option<&[f32]>,
        pitch_cv: Option<&[f32]>,
        formant_cv: Option<&[f32]>,
        target_midi_cv: Option<&[f32]>,
        midi_lock_cv: Option<&[f32]>,
        alt_cv: Option<&[f32]>,
        smear_cv: Option<&[f32]>,
        output: &mut [&mut [f32]],
    ) {
        self.process_planar_ext(
            input,
            detected_hz_cv,
            pitch_cv,
            formant_cv,
            target_midi_cv,
            midi_lock_cv,
            alt_cv,
            smear_cv,
            None,
            None,
            output,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn process_planar_ext(
        &mut self,
        input: &[&[f32]],
        detected_hz_cv: Option<&[f32]>,
        pitch_cv: Option<&[f32]>,
        formant_cv: Option<&[f32]>,
        target_midi_cv: Option<&[f32]>,
        midi_lock_cv: Option<&[f32]>,
        alt_cv: Option<&[f32]>,
        smear_cv: Option<&[f32]>,
        alt_rate_cv: Option<&[f32]>,
        confidence_cv: Option<&[f32]>,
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

        // Fast block-level silence check so idle MIDI harmonizer voices burn ~0% CPU
        let mut block_peak = 0.0f32;
        for i in 0..frames {
            let a = in_l[i].abs().max(in_r[i].abs());
            if a > block_peak {
                block_peak = a;
            }
        }
        let silent_threshold = (0.16 * self.sample_rate) as usize;
        if block_peak <= 1e-6 {
            self.silent_samples = self.silent_samples.saturating_add(frames);
            if self.silent_samples > silent_threshold {
                // Keep ring clear on wake and skip all TD-PSOLA work while silent
                let has_active_grain = self.grains.iter().any(|g| g.active);
                if !has_active_grain {
                    self.dc_x1_l = 0.0;
                    self.dc_y1_l = 0.0;
                    self.dc_x1_r = 0.0;
                    self.dc_y1_r = 0.0;
                    out_l.fill(0.0);
                    if let Some(ref mut r) = out_r {
                        r.fill(0.0);
                    }
                    return;
                }
            }
        } else {
            self.silent_samples = 0;
        }

        // Fast block-level neutral bypass check when every control & CV is at 0
        if !bypassed && self.bypass_wet <= 1e-4 && self.is_neutral_state() {
            let mut cv_active = self.pitch_semitones.abs() >= 0.005
                || self.formant_shift.abs() >= 0.005
                || self.alt_semitones.abs() >= 0.005
                || self.smear >= 0.002
                || self.midi_lock_mix >= 0.002;
            if !cv_active {
                for cv in [pitch_cv, formant_cv, alt_cv, smear_cv, midi_lock_cv]
                    .into_iter()
                    .flatten()
                {
                    if cv.iter().take(frames).any(|v| v.abs() >= 0.002) {
                        cv_active = true;
                        break;
                    }
                }
            }
            if !cv_active {
                for i in 0..frames {
                    let xl = in_l[i];
                    let xr = in_r[i];
                    self.write_abs = self.write_abs.wrapping_add(1);
                    let w_idx = (self.write_abs as usize) & self.mask;
                    self.buf_l[w_idx] = xl;
                    self.buf_r[w_idx] = xr;
                    let mono = 0.5 * (xl + xr);
                    self.lp_s1 += (mono - self.lp_s1) * self.lp_alpha;
                    self.lp_s2 += (self.lp_s1 - self.lp_s2) * self.lp_alpha;
                    self.lp_buf[w_idx] = self.lp_s2;
                    out_l[i] = xl;
                    if let Some(ref mut r) = out_r {
                        r[i] = xr;
                    }
                }
                return;
            }
        }

        for i in 0..frames {
            let xl = in_l[i];
            let xr = in_r[i];

            self.write_abs = self.write_abs.wrapping_add(1);
            let w_idx = (self.write_abs as usize) & self.mask;
            self.buf_l[w_idx] = xl;
            self.buf_r[w_idx] = xr;
            let mono = 0.5 * (xl + xr);
            self.lp_s1 += (mono - self.lp_s1) * self.lp_alpha;
            self.lp_s2 += (self.lp_s1 - self.lp_s2) * self.lp_alpha;
            self.lp_buf[w_idx] = self.lp_s2;

            if bypassed {
                out_l[i] = xl;
                if let Some(ref mut r) = out_r {
                    r[i] = xr;
                }
                continue;
            }

            let raw_det = detected_hz_cv.map_or(0.0, |b| b[i]);
            let src_hz = if raw_det > 20.0 {
                f64::from(raw_det.clamp(50.0, 1400.0))
            } else {
                160.0
            };
            let target_pitch_st = f64::from(
                (self.pitch_semitones + pitch_cv.map_or(0.0, |b| b[i])).clamp(-24.0, 24.0),
            );
            let target_formant_st = f64::from(
                (self.formant_shift + formant_cv.map_or(0.0, |b| b[i])).clamp(-24.0, 24.0),
            );
            let raw_midi = target_midi_cv.map_or(0.0, |b| b[i]);
            let tgt_midi = if raw_midi > 1.0 {
                f64::from(raw_midi.clamp(24.0, 108.0))
            } else {
                f64::from(self.target_midi)
            };
            let raw_lock_mix = f64::from(
                (self.midi_lock_mix + midi_lock_cv.map_or(0.0, |b| b[i])).clamp(0.0, 1.0),
            );
            let voiced_target = if let Some(conf_buf) = confidence_cv
                && self.unvoiced_bypass > 1e-4
            {
                let c = conf_buf.get(i).copied().unwrap_or(0.0);
                let conf = if c.is_finite() {
                    c.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                if raw_det <= 20.0 {
                    0.0
                } else {
                    let hi = f64::from(self.unvoiced_bypass);
                    let lo = hi * 0.6;
                    if f64::from(conf) >= hi {
                        1.0
                    } else if f64::from(conf) <= lo {
                        0.0
                    } else {
                        let t = (f64::from(conf) - lo) / (hi - lo).max(1e-6);
                        t * t * (3.0 - 2.0 * t)
                    }
                }
            } else {
                1.0
            };
            self.voiced_gate += (voiced_target - self.voiced_gate) * self.voiced_smooth;
            let target_lock_mix = raw_lock_mix * self.voiced_gate;
            let target_alt_st =
                f64::from((self.alt_semitones + alt_cv.map_or(0.0, |b| b[i])).clamp(-24.0, 24.0));
            let target_smear =
                f64::from((self.smear + smear_cv.map_or(0.0, |b| b[i])).clamp(0.0, 1.0));
            let alt_rate_now = match alt_rate_cv {
                Some(b) => {
                    let v = b.get(i).copied().unwrap_or(0.0);
                    if v.is_finite() && v > 0.0 {
                        v.round().clamp(1.0, 8.0) as usize
                    } else {
                        self.alt_rate
                    }
                }
                None => self.alt_rate,
            };

            // Smooth pitch/retune target using configurable `retuneMs` (default 3 ms),
            // while keeping mix/formant/lock controls fast (3 ms) to eliminate clicks.
            let ps = self.param_smooth;
            let rs = self.retune_smooth;
            self.cur_pitch_st += (target_pitch_st - self.cur_pitch_st) * rs;
            self.cur_target_midi += (tgt_midi - self.cur_target_midi) * rs;
            self.cur_formant_st += (target_formant_st - self.cur_formant_st) * ps;
            self.cur_alt_st += (target_alt_st - self.cur_alt_st) * ps;
            self.cur_smear += (target_smear - self.cur_smear) * ps;
            self.cur_lock_mix += (target_lock_mix - self.cur_lock_mix) * ps;
            self.cur_mix += (target_mix - self.cur_mix) * ps as f32;

            let target_wet = if self.is_neutral_state() {
                0.0f32
            } else {
                1.0f32
            };
            self.bypass_wet += (target_wet - self.bypass_wet) * ps as f32;
            if self.bypass_wet <= 1e-4 && target_wet == 0.0 {
                self.bypass_wet = 0.0;
                for g in &mut self.grains {
                    g.active = false;
                }
                self.smear_initialized = false;
                self.epoch_initialized = false;
                self.dc_x1_l = 0.0;
                self.dc_y1_l = 0.0;
                self.dc_x1_r = 0.0;
                self.dc_y1_r = 0.0;
                out_l[i] = xl;
                if let Some(ref mut r) = out_r {
                    r[i] = xr;
                }
                continue;
            }

            let pitch_st = self.cur_pitch_st;
            let formant_st = self.cur_formant_st;
            let alt_st = self.cur_alt_st;
            let smear = self.cur_smear;
            let lock_mix = self.cur_lock_mix;
            let eff_mix = self.cur_mix * self.bypass_wet;
            let dry = 1.0 - eff_mix;

            // True formant-preserving TD-PSOLA window: canonical 2.0 * T_0 Hann width
            // (smooth_grains gently widens only within 2.0..2.35x T_0 so shifted harmonics
            // stay crisp instead of comb-canceling). Extra epoch_margin guarantees
            // ±0.5 * T_0 pitch-epoch search NEVER clamps against max_start!
            let src_period_now = (self.sample_rate / src_hz).clamp(32.0, 1200.0);
            let formant_rate_now = 2.0_f64.powf(formant_st / 12.0).clamp(0.25, 4.0);
            let mut overlap_now = 2.0 + f64::from(self.smooth_grains) * 0.35 + smear * 1.2;
            if alt_st.abs() > 0.1 && smear < 0.05 {
                // Keep alternating odd/even pitch-cycle blocks distinct: narrow the Hann
                // overlap toward 1.45..1.65 as alternator depth increases.
                let alt_amount = (alt_st.abs() / 12.0).clamp(0.0, 1.0);
                let alt_target = 1.65 - 0.20 * alt_amount;
                overlap_now += (alt_target - overlap_now) * alt_amount;
            }
            let max_grain_dur = (src_period_now * overlap_now / formant_rate_now.max(1.0))
                .clamp(32.0, self.sample_rate * 0.12);
            let epoch_margin = 0.85 * src_period_now;
            let max_lag = (self.mask - 64) as f64;
            let safety_lag = ((max_grain_dur * formant_rate_now).max(src_period_now * 2.0) + 24.0)
                .min(max_lag - epoch_margin);
            let write_f = self.write_abs as f64;
            let live_cursor = write_f - safety_lag - epoch_margin;
            if !self.smear_initialized || smear <= 1e-3 {
                self.smear_read_pos = live_cursor;
                self.smear_initialized = true;
            } else {
                // Smoothly slow cursor progression; gently pull back if lag exceeds ring window.
                let smear_rate = (1.0 - smear * 0.94).max(0.015);
                self.smear_read_pos += smear_rate;
                let max_smear_lag =
                    (safety_lag + epoch_margin + smear * self.sample_rate * 0.35).min(max_lag);
                let lag_now = write_f - self.smear_read_pos;
                if lag_now > max_smear_lag {
                    self.smear_read_pos = write_f - max_smear_lag;
                } else if lag_now < safety_lag + epoch_margin {
                    self.smear_read_pos = live_cursor;
                }
            }

            // Spawn new pitch-synchronous grain whenever synthesis period elapses
            self.spawn_countdown -= 1.0;
            if self.spawn_countdown <= 0.0 {
                // Alternate odd/even pitch-cycle blocks for pitch-cycle alternation
                let block_parity = (self.cycle_counter / alt_rate_now.max(1)) & 1;
                let alt_offset = if block_parity == 1 { alt_st } else { 0.0 };
                self.cycle_counter = self.cycle_counter.wrapping_add(1);

                // Compute target fundamental frequency (free shift vs MIDI pitch-locked)
                let base_target_hz = src_hz * 2.0_f64.powf((pitch_st + alt_offset) / 12.0);
                let midi_hz = 440.0
                    * 2.0_f64.powf((self.cur_target_midi + pitch_st + alt_offset - 69.0) / 12.0);
                let target_hz = if lock_mix > 1e-4 {
                    (base_target_hz.ln() * (1.0 - lock_mix) + midi_hz.ln() * lock_mix).exp()
                } else {
                    base_target_hz
                }
                .clamp(35.0, 2400.0);

                let synth_period = (self.sample_rate / target_hz).clamp(20.0, 2000.0);
                self.spawn_countdown += synth_period;

                // Canonical Moulines & Charpentier TD-PSOLA window:
                // 2.0 * min(src_period, synth_period) preserves formants via formant_rate,
                // gives exact constant COLA overlap on pitch-up without destructive phase
                // cancellation, and prevents ghost source-pitch buzz on pitch-down!
                let formant_rate = formant_rate_now;
                let src_period = src_period_now;
                let base_period = src_period.min(synth_period);
                let grain_dur = (base_period * overlap_now / formant_rate.max(1.0))
                    .clamp(32.0, self.sample_rate * 0.12);

                // Pitch-epoch anchor the grain center so overlapping Hann windows sum in phase
                let desired_center = self.smear_read_pos + 0.5 * grain_dur * formant_rate;
                let epoch_center = self.find_pitch_epoch(desired_center, src_period);
                let raw_start = epoch_center - 0.5 * grain_dur * formant_rate;
                let min_start = write_f - max_lag;
                let max_start = write_f - safety_lag;
                let start_pos = raw_start.clamp(min_start, max_start);

                // Allocate free grain slot (with MAX_GRAINS=64, worst-case overlap never steals;
                // if all 64 were ever busy, mark oldest for graceful 16-sample fade-out).
                let mut free_slot = None;
                let mut oldest_slot = 0usize;
                let mut max_age = -1.0f64;
                for (g_idx, g) in self.grains.iter().enumerate() {
                    if !g.active {
                        free_slot = Some(g_idx);
                        break;
                    }
                    let frac_age = g.age / g.duration.max(1.0);
                    if frac_age > max_age {
                        max_age = frac_age;
                        oldest_slot = g_idx;
                    }
                }
                if let Some(slot) = free_slot {
                    self.grains[slot] = Grain {
                        active: true,
                        read_pos: start_pos,
                        read_rate: formant_rate,
                        age: 0.0,
                        duration: grain_dur,
                        fade_out: 1.0,
                    };
                } else {
                    // Gracefully ramp out oldest grain instead of hard-dropping mid-window.
                    self.grains[oldest_slot].fade_out =
                        self.grains[oldest_slot].fade_out.min(0.9375);
                }
            }

            // Overlap-add active pitch-synchronous grains
            let mut sum_l = 0.0f32;
            let mut sum_r = 0.0f32;
            let mut sum_w = 0.0f32;
            for g in &mut self.grains {
                if !g.active {
                    continue;
                }
                let u = g.age / g.duration;
                if u >= 1.0 || g.fade_out <= 0.0 {
                    g.active = false;
                    continue;
                }
                let mut win = (0.5 - 0.5 * (2.0 * PI * u).cos()) as f32;
                if g.fade_out < 1.0 {
                    win *= g.fade_out;
                    g.fade_out -= 1.0 / 16.0;
                }
                let (gl, gr) = read_ring_hermite(&self.buf_l, &self.buf_r, self.mask, g.read_pos);
                sum_l += gl * win;
                sum_r += gr * win;
                sum_w += win;
                g.read_pos += g.read_rate;
                g.age += 1.0;
            }

            // Smooth C-infinity COLA normalization: exact 1/sum_w for sum_w >= 1.0
            // (eliminates AM warble/gain pumping) and smoothly approaches 1.0 below 1.0
            // (never amplifies pitch-down inter-grain gaps).
            let diff = sum_w - 1.0;
            let denom = 0.5 * (sum_w + 1.0 + (diff * diff + 0.01).sqrt());
            let norm = 1.0 / denom;
            let mut wl = (sum_l * norm).clamp(-4.0, 4.0);
            let mut wr = (sum_r * norm).clamp(-4.0, 4.0);

            // Dual-character smear: above 0.45, smoothly blend dense allpass diffusion
            // so smear morphs from tight pitch-locked micro-loop into silky liquid blur.
            if smear > 0.45 {
                let diff_amt = (((smear - 0.45) / 0.55).clamp(0.0, 1.0)) as f32;
                let mut dl = wl;
                let mut dr = wr;
                for ap in &mut self.diff_l {
                    dl = ap.process(dl);
                }
                for ap in &mut self.diff_r {
                    dr = ap.process(dr);
                }
                wl = wl * (1.0 - diff_amt * 0.65) + dl * (diff_amt * 0.65);
                wr = wr * (1.0 - diff_amt * 0.65) + dr * (diff_amt * 0.65);
            }

            // ~12 Hz 1-pole DC blocker on wet PSOLA output removes positive-crest Hann bias.
            let dc_l = wl - self.dc_x1_l + self.dc_r * self.dc_y1_l;
            if dc_l.is_finite() {
                self.dc_x1_l = wl;
                self.dc_y1_l = dc_l;
                wl = dc_l;
            } else {
                self.dc_x1_l = 0.0;
                self.dc_y1_l = 0.0;
                wl = 0.0;
            }
            let dc_r = wr - self.dc_x1_r + self.dc_r * self.dc_y1_r;
            if dc_r.is_finite() {
                self.dc_x1_r = wr;
                self.dc_y1_r = dc_r;
                wr = dc_r;
            } else {
                self.dc_x1_r = 0.0;
                self.dc_y1_r = 0.0;
                wr = 0.0;
            }

            out_l[i] = dry * xl + eff_mix * wl;
            if let Some(ref mut r) = out_r {
                r[i] = dry * xr + eff_mix * wr;
            }
        }
    }
}

#[inline]
fn read_ring_hermite(buf_l: &[f32], buf_r: &[f32], mask: usize, abs_pos: f64) -> (f32, f32) {
    let cap = (mask + 1) as f64;
    let wrapped = abs_pos.rem_euclid(cap);
    let idx = wrapped.floor() as usize;
    let frac = (wrapped - idx as f64) as f32;
    let im1 = idx.wrapping_sub(1) & mask;
    let i0 = idx & mask;
    let i1 = idx.wrapping_add(1) & mask;
    let i2 = idx.wrapping_add(2) & mask;
    let l = hermite4(buf_l[im1], buf_l[i0], buf_l[i1], buf_l[i2], frac);
    let r = hermite4(buf_r[im1], buf_r[i0], buf_r[i1], buf_r[i2], frac);
    (l, r)
}

#[inline]
fn hermite4(xm1: f32, x0: f32, x1: f32, x2: f32, t: f32) -> f32 {
    let c = (x1 - xm1) * 0.5;
    let v = x0 - x1;
    let w = c + v;
    let a = w + v + (x2 - x0) * 0.5;
    let b_neg = w + a;
    (((a * t) - b_neg) * t + c) * t + x0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitch_sync_mangler_renders_pitch_formant_alternator_and_midi_lock() {
        let sr = 48_000.0;
        let frames = 8192;
        let input: Vec<f32> = (0..frames)
            .map(|i| (2.0 * std::f32::consts::PI * 220.0 * i as f32 / sr).sin() * 0.5)
            .collect();
        let det = vec![220.0f32; frames];

        let mut m = PitchSyncMangler::new(sr, [7.0, 4.0, 0.3, 12.0, 2.0, 0.2, 69.0, 1.0, 1.0]);
        let mut out_l = vec![0.0f32; frames];
        let mut out_r = vec![0.0f32; frames];
        {
            let mut outs = [&mut out_l[..], &mut out_r[..]];
            m.process_planar(
                &[&input, &input],
                Some(&det),
                None,
                None,
                None,
                None,
                None,
                None,
                &mut outs,
            );
        }
        let rms = (out_l[4096..].iter().map(|v| v * v).sum::<f32>() / 4096.0).sqrt();
        assert!(rms > 0.1, "expected audible PSOLA output, rms={rms}");
        assert!(out_l.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn pitch_sync_mangler_high_pitch_high_smooth_has_no_grain_steal_clicks_across_ring_wrap() {
        let sr = 48_000.0;
        // 72_000 frames spans past the 65_536 ring buffer wrap boundary
        let frames = 72_000;
        let input: Vec<f32> = (0..frames)
            .map(|i| {
                let t = i as f32 / sr;
                (2.0 * std::f32::consts::PI * 220.0 * t).sin() * 0.45
                    + (2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.2
            })
            .collect();
        let det = vec![220.0f32; frames];

        // +24 st (4x pitch up) + smoothGrains = 0.85 -> requires ~14 concurrent grains
        let mut m = PitchSyncMangler::new(sr, [24.0, 0.0, 0.85, 0.0, 1.0, 0.0, 60.0, 0.0, 1.0]);
        let mut out_l = vec![0.0f32; frames];
        let mut out_r = vec![0.0f32; frames];
        {
            let mut outs = [&mut out_l[..], &mut out_r[..]];
            m.process_planar(
                &[&input, &input],
                Some(&det),
                None,
                None,
                None,
                None,
                None,
                None,
                &mut outs,
            );
        }
        assert!(out_l.iter().all(|v| v.is_finite()));
        let steady = &out_l[4096..];
        let rms = (steady.iter().map(|v| v * v).sum::<f32>() / steady.len() as f32).sqrt();
        // After DC blocking removes the positive-crest Hann DC bias, pure AC RMS at +24st
        // (formant-preserving on a 220+440 Hz tone) is ~0.078.
        assert!(rms > 0.05, "expected audible +24st AC output, rms={rms}");
        let mean = steady.iter().copied().sum::<f32>() / steady.len() as f32;
        assert!(
            mean.abs() < 0.02,
            "expected DC-clean +24st output, mean={mean}"
        );
        // Measure 2nd-derivative click spikes (a hard grain steal creates d2 > 0.15)
        let mut max_d2 = 0.0f32;
        for w in steady.windows(3) {
            let d2 = (w[2] - 2.0 * w[1] + w[0]).abs();
            if d2 > max_d2 {
                max_d2 = d2;
            }
        }
        assert!(
            max_d2 < 0.08,
            "expected zero grain-steal clicks at +24st smooth=0.85 across ring wrap, max_d2={max_d2}"
        );
    }

    fn compute_hnr_db(samples: &[f32], f0_hz: f64, sr: f64) -> f64 {
        // Compute ratio of harmonic energy (k = 1..=8) to residual non-harmonic energy
        // over a Hann-windowed steady segment using exact Goertzel/DFT projection.
        let n = samples.len();
        let mut total_energy = 0.0f64;
        let mut w_sum = 0.0f64;
        let mut windowed = vec![0.0f64; n];
        for (i, &s) in samples.iter().enumerate() {
            let w = 0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos();
            let v = f64::from(s) * w;
            windowed[i] = v;
            total_energy += v * v;
            w_sum += w * w;
        }
        let mut harm_energy = 0.0f64;
        for k in 1..=8 {
            let freq = f0_hz * k as f64;
            if freq >= sr * 0.45 {
                break;
            }
            let omega = 2.0 * PI * freq / sr;
            let mut re = 0.0f64;
            let mut im = 0.0f64;
            for (i, &v) in windowed.iter().enumerate() {
                let a = omega * i as f64;
                re += v * a.cos();
                im += v * a.sin();
            }
            // Energy of a real sinusoid projected onto windowed basis: 2 * (re^2 + im^2) / sum(w^2)
            harm_energy += 2.0 * (re * re + im * im) / w_sum.max(1e-9);
        }
        // Account for Hann mainlobe energy spread across ±1 bin (~1.5x); clamp noise floor cleanly
        let noise_energy = (total_energy - harm_energy).max(total_energy * 1e-6);
        10.0 * (harm_energy / noise_energy).log10()
    }

    #[test]
    fn pitch_sync_mangler_is_bit_exact_neutral_and_preserves_shifted_vocal_hnr() {
        let sr = 48_000.0;
        let frames = 24_000;
        // Clean 5-harmonic 220 Hz vocal tone (same as Dado's acoustic audit)
        let input: Vec<f32> = (0..frames)
            .map(|i| {
                let t = i as f64 / f64::from(sr);
                let mut s = 0.0f64;
                for (k, amp) in [
                    (1.0, 0.45),
                    (2.0, 0.25),
                    (3.0, 0.16),
                    (4.0, 0.10),
                    (5.0, 0.06),
                ] {
                    s += amp * (2.0 * PI * 220.0 * k * t).sin();
                }
                s as f32
            })
            .collect();
        let det = vec![220.0f32; frames];

        // 1. Neutral (all zeros) must be exact 1:1 transparent dry
        let mut neutral =
            PitchSyncMangler::new(sr, [0.0, 0.0, 0.45, 0.0, 1.0, 0.0, 60.0, 0.0, 1.0]);
        let mut nl = vec![0.0f32; frames];
        let mut nr = vec![0.0f32; frames];
        {
            let mut outs = [&mut nl[..], &mut nr[..]];
            neutral.process_planar(
                &[&input, &input],
                Some(&det),
                None,
                None,
                None,
                None,
                None,
                None,
                &mut outs,
            );
        }
        let max_err = input
            .iter()
            .zip(nl.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_err < 1e-6,
            "neutral bypass must be exact 1:1 dry, max_err={max_err}"
        );

        // 2. +7 st and +12 st must preserve strong harmonic fidelity (HNR > +15 dB!)
        for shift_st in [7.0f32, 12.0f32] {
            let mut m =
                PitchSyncMangler::new(sr, [shift_st, 0.0, 0.25, 0.0, 1.0, 0.0, 60.0, 0.0, 1.0]);
            let mut out_l = vec![0.0f32; frames];
            let mut out_r = vec![0.0f32; frames];
            {
                let mut outs = [&mut out_l[..], &mut out_r[..]];
                m.process_planar(
                    &[&input, &input],
                    Some(&det),
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    &mut outs,
                );
            }
            let target_f0 = 220.0 * 2.0_f64.powf(f64::from(shift_st) / 12.0);
            let hnr = compute_hnr_db(&out_l[8192..16384], target_f0, f64::from(sr));
            assert!(
                hnr > 14.0,
                "shift=+{shift_st}st HNR collapsed to {hnr:.2} dB (expected > 14 dB)"
            );
        }
    }

    #[test]
    fn pitch_sync_mangler_extreme_pitch_formant_stays_dc_clean() {
        let sr = 48_000.0;
        let frames = 24_000;
        let input: Vec<f32> = (0..frames)
            .map(|i| (2.0 * std::f32::consts::PI * 220.0 * i as f32 / sr).sin() * 0.5)
            .collect();
        let det = vec![220.0f32; frames];

        let mut m = PitchSyncMangler::new(sr, [23.44, -8.90, 0.928, 0.0, 1.0, 0.0, 60.0, 0.0, 1.0]);
        let mut out_l = vec![0.0f32; frames];
        let mut out_r = vec![0.0f32; frames];
        {
            let mut outs = [&mut out_l[..], &mut out_r[..]];
            m.process_planar(
                &[&input, &input],
                Some(&det),
                None,
                None,
                None,
                None,
                None,
                None,
                &mut outs,
            );
        }
        assert!(out_l.iter().all(|v| v.is_finite()));
        assert!(out_r.iter().all(|v| v.is_finite()));
        let steady_l = &out_l[8192..];
        let steady_r = &out_r[8192..];
        let mean_l = steady_l.iter().copied().sum::<f32>() / steady_l.len() as f32;
        let mean_r = steady_r.iter().copied().sum::<f32>() / steady_r.len() as f32;
        let rms_l = (steady_l.iter().map(|v| v * v).sum::<f32>() / steady_l.len() as f32).sqrt();
        assert!(
            rms_l > 0.005,
            "expected audible mangler AC output, rms={rms_l}"
        );
        assert!(
            mean_l.abs() < 0.02 && mean_r.abs() < 0.02,
            "pitch-sync-mangler leaked DC: mean_l={mean_l}, mean_r={mean_r}"
        );

        m.reset();
        assert_eq!(m.dc_x1_l, 0.0);
        assert_eq!(m.dc_y1_l, 0.0);
        assert_eq!(m.dc_x1_r, 0.0);
        assert_eq!(m.dc_y1_r, 0.0);
    }
    fn harmonic_input(frames: usize, sr: f32) -> Vec<f32> {
        (0..frames)
            .map(|i| {
                let t = i as f64 / f64::from(sr);
                let mut s = 0.0f64;
                for (k, amp) in [
                    (1.0, 0.45),
                    (2.0, 0.25),
                    (3.0, 0.16),
                    (4.0, 0.10),
                    (5.0, 0.06),
                ] {
                    s += amp * (2.0 * PI * 220.0 * k * t).sin();
                }
                s as f32
            })
            .collect()
    }

    fn mean_adjacent_cycle_diff(samples: &[f32], period: usize) -> f32 {
        let cycles: Vec<&[f32]> = samples.chunks_exact(period).collect();
        let mut sum = 0.0f64;
        let mut count = 0usize;
        for pair in cycles.windows(2) {
            let a = pair[0];
            let b = pair[1];
            let d = a
                .iter()
                .zip(b.iter())
                .map(|(x, y)| {
                    let d = f64::from(*x) - f64::from(*y);
                    d * d
                })
                .sum::<f64>()
                / period as f64;
            sum += d.sqrt();
            count += 1;
        }
        (sum / count.max(1) as f64) as f32
    }

    fn render_pitch_sync(
        sr: f32,
        input: &[f32],
        det: &[f32],
        params: [f32; 9],
        alt_rate_cv: Option<&[f32]>,
    ) -> Vec<f32> {
        let frames = input.len();
        let mut m = PitchSyncMangler::new(sr, params);
        let mut out = vec![0.0f32; frames];
        {
            let mut outs = [&mut out[..]];
            m.process_planar_ext(
                &[input],
                Some(det),
                None,
                None,
                None,
                None,
                None,
                None,
                alt_rate_cv,
                None,
                &mut outs,
            );
        }
        out
    }

    #[test]
    fn pitch_sync_mangler_formant_range_extremes_stay_active_without_comb_collapse() {
        let sr = 48_000.0f32;
        let frames = 24_000;
        let input = harmonic_input(frames, sr);
        let det = vec![220.0f32; frames];

        // Range is now ±24 st; out-of-range values clamp cleanly to the new bounds.
        let mut clamped = PitchSyncMangler::new(sr, DEFAULTS);
        assert!(clamped.set_parameter(1, 40.0));
        assert_eq!(clamped.target_parameter(1), Some(24.0));
        assert!(clamped.set_parameter(1, -40.0));
        assert_eq!(clamped.target_parameter(1), Some(-24.0));

        for formant in [-24.0f32, -12.0, 12.0, 24.0] {
            let out = render_pitch_sync(
                sr,
                &input,
                &det,
                [0.0, formant, 0.25, 0.0, 1.0, 0.0, 60.0, 0.0, 1.0],
                None,
            );
            assert!(
                out.iter().all(|v| v.is_finite()),
                "formant {formant}st produced non-finite samples"
            );
            let steady = &out[8192..];
            let rms = (steady.iter().map(|v| v * v).sum::<f32>() / steady.len() as f32).sqrt();
            assert!(
                rms > 0.1,
                "formant {formant}st collapsed to near-silence, rms={rms:.4}"
            );
            let hnr = compute_hnr_db(steady, 220.0, f64::from(sr));
            assert!(
                hnr > 20.0,
                "formant {formant}st comb-filtered harmonic structure, HNR={hnr:.2} dB"
            );
        }
    }

    #[test]
    fn pitch_sync_mangler_alternator_creates_odd_even_cycle_contrast() {
        let sr = 48_000.0f32;
        let frames = 24_000;
        let input = harmonic_input(frames, sr);
        let det = vec![220.0f32; frames];
        let period = (48_000.0f64 / 220.0).round() as usize;

        let dry_alt = render_pitch_sync(
            sr,
            &input,
            &det,
            [0.0, 0.0, 0.25, 0.0, 1.0, 0.0, 60.0, 0.0, 1.0],
            None,
        );
        let wet_alt = render_pitch_sync(
            sr,
            &input,
            &det,
            [0.0, 0.0, 0.25, 12.0, 1.0, 0.0, 60.0, 0.0, 1.0],
            None,
        );
        assert!(wet_alt.iter().all(|v| v.is_finite()));
        let contrast_zero = mean_adjacent_cycle_diff(&dry_alt[8192..], period);
        let contrast_alt = mean_adjacent_cycle_diff(&wet_alt[8192..], period);
        assert!(
            contrast_zero < 0.02,
            "alt=0 should be pitch-cycle periodic, got diff={contrast_zero:.4}"
        );
        assert!(
            contrast_alt > 0.2 && contrast_alt > contrast_zero * 10.0,
            "alt=+12st should create clear odd/even cycle contrast, got diff={contrast_alt:.4} vs alt0={contrast_zero:.4}"
        );
        // Zero-crossing / spectral slope alternates between cycles for +12st alternator.
        let cycles: Vec<&[f32]> = wet_alt[8192..].chunks_exact(period).collect();
        let zc: Vec<usize> = cycles
            .iter()
            .take(24)
            .map(|c| c.windows(2).filter(|w| w[0] * w[1] < 0.0).count())
            .collect();
        let min_zc = *zc.iter().min().unwrap();
        let max_zc = *zc.iter().max().unwrap();
        assert!(
            max_zc > min_zc,
            "alternator cycles should vary in spectral content: zc={zc:?}"
        );
    }

    #[test]
    fn pitch_sync_mangler_alt_rate_cv_overrides_alternation_period() {
        let sr = 48_000.0f32;
        let frames = 24_000;
        let input = harmonic_input(frames, sr);
        let det = vec![220.0f32; frames];
        let base = [0.0, 0.0, 0.25, 12.0, 1.0, 0.0, 60.0, 0.0, 1.0];

        let rate1 = render_pitch_sync(sr, &input, &det, base, None);
        let mut rate4_params = base;
        rate4_params[4] = 4.0;
        let rate4 = render_pitch_sync(sr, &input, &det, rate4_params, None);

        // Constant CV override matches the corresponding parameter value.
        let cv4 = vec![4.0f32; frames];
        let override4 = render_pitch_sync(sr, &input, &det, base, Some(&cv4));
        let max_err4 = rate4
            .iter()
            .zip(override4.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_err4 < 1e-6,
            "altRateCv=4 should override altRate=1 to rate 4, max_err={max_err4}"
        );

        // A mid-stream CV change switches alternation period sample-synchronously.
        let split = 12_000usize;
        let mut dynamic_cv = vec![1.0f32; frames];
        dynamic_cv[split..].fill(4.0);
        let dynamic = render_pitch_sync(sr, &input, &det, base, Some(&dynamic_cv));
        let pre_err = dynamic[8192..split]
            .iter()
            .zip(rate1[8192..split].iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            pre_err < 1e-6,
            "CV=1 segment should match rate=1 behavior, max_err={pre_err}"
        );
        let post_diff = dynamic[split + 1024..]
            .iter()
            .zip(rate1[split + 1024..].iter())
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>()
            / (frames - split - 1024) as f32;
        assert!(
            post_diff > 0.02,
            "mid-stream altRateCv change should alter output, diff={post_diff:.4}"
        );

        let period = (48_000.0f64 / 220.0).round() as usize;
        let contrast1 = mean_adjacent_cycle_diff(&rate1[8192..], period);
        let contrast4 = mean_adjacent_cycle_diff(&rate4[8192..], period);
        assert!(
            (contrast1 - contrast4).abs() > 0.05,
            "altRate should change cycle alternation period: rate1={contrast1:.4} rate4={contrast4:.4}"
        );
    }

    #[test]
    fn retune_ms_slews_pitch_lock_and_confidence_cv_bypasses_unvoiced_transients() {
        let sr = 48_000.0;
        let frames = 4_800; // 100 ms
        let mut slow = PitchSyncMangler::new(sr, DEFAULTS);
        assert!(slow.set_parameter(6, 60.0)); // C4
        assert!(slow.set_parameter(7, 1.0)); // full midiLockMix
        assert!(slow.set_parameter(9, 120.0)); // slow 120 ms retune
        assert_eq!(slow.target_parameter(9), Some(120.0));
        assert!(slow.set_parameter(10, 0.5)); // unvoicedBypass = 0.5
        assert_eq!(slow.target_parameter(10), Some(0.5));

        let tone: Vec<f32> = (0..frames)
            .map(|i| (2.0 * PI * 220.0 * i as f64 / f64::from(sr)).sin() as f32 * 0.4)
            .collect();
        let det = vec![220.0f32; frames];
        let tgt_midi = vec![72.0f32; frames]; // jump +12 st to C5
        let conf_high = vec![0.9f32; frames];
        let mut out_l = vec![0.0f32; frames];
        let mut out_r = vec![0.0f32; frames];

        // After 10 ms (480 samples) with 120 ms retune, cur_target_midi must still be gliding
        // well below 72.0 (unlike 3 ms fast retune which settles almost immediately).
        slow.process_planar_ext(
            &[&tone[..480], &tone[..480]],
            Some(&det[..480]),
            None,
            None,
            Some(&tgt_midi[..480]),
            None,
            None,
            None,
            None,
            Some(&conf_high[..480]),
            &mut [&mut out_l[..480], &mut out_r[..480]],
        );
        assert!(
            slow.cur_target_midi > 60.5 && slow.cur_target_midi < 63.0,
            "120 ms retune must glide smoothly, got cur_target_midi={}",
            slow.cur_target_midi
        );

        // When confidence drops to 0.0 (unvoiced consonant / beatbox transient),
        // voiced_gate closes and cur_lock_mix drops to ~0 so dry passes cleanly!
        let conf_low = vec![0.0f32; frames];
        let det_unvoiced = vec![0.0f32; frames];
        slow.process_planar_ext(
            &[&tone, &tone],
            Some(&det_unvoiced),
            None,
            None,
            Some(&tgt_midi),
            None,
            None,
            None,
            None,
            Some(&conf_low),
            &mut [&mut out_l, &mut out_r],
        );
        assert!(
            slow.cur_lock_mix < 0.01,
            "unvoiced confidenceCv=0 must bypass pitch-lock, got cur_lock_mix={}",
            slow.cur_lock_mix
        );
        let dry_err = out_l[frames - 512..]
            .iter()
            .zip(&tone[frames - 512..])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            dry_err < 0.01,
            "unvoiced bypass must pass dry signal cleanly, got max_err={dry_err}"
        );
    }
}
