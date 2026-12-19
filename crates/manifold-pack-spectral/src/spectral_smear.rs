//! Dual-character pre-chain vocal and harmonic audio smear (`manifold/spectral-smear`).
//!
//! Continuously morphs (`morph: 0..1`) between two click-free smear engines:
//! - **0.0 — Pitch-Locked Micro-Loop (*I Wish* style):** captures stereo input
//!   anchored to the rising zero-crossing preceding the local positive peak
//!   (`detectedHz` pitch-synced or `loopMs` fallback) and crossfades dual Hann
//!   loop heads so even a short drum transient stretches cleanly into a pitched tone.
//! - **1.0 — Phase-Coherent STFT Spectral Time-Smear:** 512-point, 4x Hann COLA
//!   (`hop = 128`) stereo STFT with per-bin exponential magnitude persistence and
//!   instantaneous-frequency phase advancement for silky, liquid, zero-click pads.
//!
//! Zero heap allocations in `process()`.

use std::f32::consts::{PI, TAU};

/// Default parameters: `[smear, morph, loop_ms, decay, mix, freeze]`.
pub const DEFAULTS: [f32; 6] = [0.0, 0.0, 45.0, 0.85, 1.0, 0.0];

const FFT_SIZE: usize = 512;
const HOP_SIZE: usize = 128; // 4x Hann COLA (sum of squared Hann = 1.5, Hann sum = 2.0)
const BINS: usize = FFT_SIZE / 2 + 1;
const RING_CAP: usize = 32_768;
const RING_MASK: usize = RING_CAP - 1;
const HOLD_CAP: usize = 12_288;

struct MicroHold {
    l: Vec<f32>,
    r: Vec<f32>,
    len_f: f64,
    copy_len: usize,
    phase: f64,
    active: bool,
}

impl MicroHold {
    fn new() -> Self {
        Self {
            l: vec![0.0; HOLD_CAP],
            r: vec![0.0; HOLD_CAP],
            len_f: 512.0,
            copy_len: 514,
            phase: 0.0,
            active: false,
        }
    }

    fn reset(&mut self) {
        self.l.fill(0.0);
        self.r.fill(0.0);
        self.len_f = 512.0;
        self.copy_len = 514;
        self.phase = 0.0;
        self.active = false;
    }

    #[inline]
    fn sample_linear(&self, pos: f64) -> (f32, f32) {
        let wrapped = pos.rem_euclid(self.len_f);
        let i0 = (wrapped.floor() as usize).min(self.copy_len.saturating_sub(2));
        let i1 = i0 + 1;
        let frac = (wrapped - wrapped.floor()) as f32;
        let l = self.l[i0] + (self.l[i1] - self.l[i0]) * frac;
        let r = self.r[i0] + (self.r[i1] - self.r[i0]) * frac;
        (l, r)
    }

    #[inline]
    fn tick(&mut self) -> (f32, f32) {
        if !self.active || self.len_f < 32.0 {
            return (0.0, 0.0);
        }
        let len = self.len_f;
        self.phase = (self.phase + 1.0) % len;
        let p1 = self.phase;
        let p2 = (p1 + 0.5 * len) % len;
        let w1 = (0.5 - 0.5 * (2.0 * std::f64::consts::PI * (p1 / len)).cos()) as f32;
        let w2 = 1.0 - w1;
        let (a1l, a1r) = self.sample_linear(p1);
        let (a2l, a2r) = self.sample_linear(p2);
        (a1l * w1 + a2l * w2, a1r * w1 + a2r * w2)
    }
}

fn principal(phase: f32) -> f32 {
    phase - TAU * (phase / TAU + 0.5).floor()
}

fn fft<const INVERSE: bool>(
    real: &mut [f32],
    imag: &mut [f32],
    twiddle: &[(f32, f32)],
    bit_reversed: &[usize],
) {
    let size = real.len();
    for (index, &reversed) in bit_reversed.iter().enumerate().take(size) {
        if reversed > index {
            real.swap(index, reversed);
            imag.swap(index, reversed);
        }
    }
    let mut width = 2;
    while width <= size {
        let half = width / 2;
        let stride = size / width;
        for base in (0..size).step_by(width) {
            for offset in 0..half {
                let (cos, neg_sin) = twiddle[offset * stride];
                let sin = if INVERSE { -neg_sin } else { neg_sin };
                let other = base + offset + half;
                let even = base + offset;
                let re = real[other] * cos - imag[other] * sin;
                let im = real[other] * sin + imag[other] * cos;
                real[other] = real[even] - re;
                imag[other] = imag[even] - im;
                real[even] += re;
                imag[even] += im;
            }
        }
        width *= 2;
    }
    if INVERSE {
        let scale = 1.0 / size as f32;
        for index in 0..size {
            real[index] *= scale;
            imag[index] *= scale;
        }
    }
}

struct StftChannel {
    in_ring: [f32; FFT_SIZE],
    out_ring: [f32; FFT_SIZE * 2],
    smear_mag: [f32; BINS],
    prev_phase: [f32; BINS],
    synth_phase: [f32; BINS],
    freq_step: [f32; BINS],
}

impl StftChannel {
    fn new() -> Self {
        Self {
            in_ring: [0.0; FFT_SIZE],
            out_ring: [0.0; FFT_SIZE * 2],
            smear_mag: [0.0; BINS],
            prev_phase: [0.0; BINS],
            synth_phase: [0.0; BINS],
            freq_step: [0.0; BINS],
        }
    }

    fn reset(&mut self) {
        self.in_ring.fill(0.0);
        self.out_ring.fill(0.0);
        self.smear_mag.fill(0.0);
        self.prev_phase.fill(0.0);
        self.synth_phase.fill(0.0);
        self.freq_step.fill(0.0);
    }
}

pub struct SpectralSmear {
    sample_rate: f32,
    smear: f32,
    morph: f32,
    loop_ms: f32,
    decay: f32,
    mix: f32,
    freeze: f32,

    cur_smear: f32,
    cur_morph: f32,
    cur_decay: f32,
    cur_mix: f32,
    param_smooth: f32,

    // Branch A: Pitch-locked rising-zero-crossing micro-loop capture + ping-pong hold
    ring_l: Vec<f32>,
    ring_r: Vec<f32>,
    write_abs: u64,
    holds: [MicroHold; 2],
    active_hold: usize,
    hold_xfade: f32,
    hold_env: f32,
    capture_delay: usize,
    capture_armed: bool,
    since_capture: usize,
    env_peak: f32,

    // Branch B: 512-pt 4x Hann COLA STFT spectral time-smear
    window: Vec<f32>,
    twiddle: Vec<(f32, f32)>,
    bit_reversed: Vec<usize>,
    real: Vec<f32>,
    imag: Vec<f32>,
    channels: [StftChannel; 2],
    in_pos: usize,
    out_read: usize,
    out_write: usize,
    hop_counter: usize,
}

impl SpectralSmear {
    pub fn new(sample_rate: f32, params: [f32; 6]) -> Self {
        let sr = sample_rate.max(8_000.0);
        let mut window = vec![0.0f32; FFT_SIZE];
        for (i, w) in window.iter_mut().enumerate() {
            *w = 0.5 - 0.5 * (TAU * i as f32 / FFT_SIZE as f32).cos();
        }
        let mut twiddle = Vec::with_capacity(FFT_SIZE / 2);
        for k in 0..(FFT_SIZE / 2) {
            let angle = -TAU * k as f32 / FFT_SIZE as f32;
            twiddle.push((angle.cos(), angle.sin()));
        }
        let bits = FFT_SIZE.trailing_zeros();
        let mut bit_reversed = vec![0usize; FFT_SIZE];
        for (i, slot) in bit_reversed.iter_mut().enumerate() {
            *slot = i.reverse_bits() >> (usize::BITS - bits);
        }

        let mut s = Self {
            sample_rate: sr,
            smear: DEFAULTS[0],
            morph: DEFAULTS[1],
            loop_ms: DEFAULTS[2],
            decay: DEFAULTS[3],
            mix: DEFAULTS[4],
            freeze: DEFAULTS[5],
            cur_smear: DEFAULTS[0],
            cur_morph: DEFAULTS[1],
            cur_decay: DEFAULTS[3],
            cur_mix: DEFAULTS[4],
            param_smooth: 1.0 - (-1.0 / (0.003 * sr)).exp(),
            ring_l: vec![0.0; RING_CAP],
            ring_r: vec![0.0; RING_CAP],
            write_abs: 0,
            holds: [MicroHold::new(), MicroHold::new()],
            active_hold: 0,
            hold_xfade: 1.0,
            hold_env: 0.0,
            capture_delay: 0,
            capture_armed: false,
            since_capture: 0,
            env_peak: 0.0,
            window,
            twiddle,
            bit_reversed,
            real: vec![0.0; FFT_SIZE],
            imag: vec![0.0; FFT_SIZE],
            channels: [StftChannel::new(), StftChannel::new()],
            in_pos: 0,
            out_read: 0,
            out_write: FFT_SIZE,
            hop_counter: 0,
        };
        for (id, &v) in params.iter().enumerate() {
            s.set_parameter(id as u32, v);
        }
        s.cur_smear = s.smear;
        s.cur_morph = s.morph;
        s.cur_decay = s.decay;
        s.cur_mix = s.mix;
        s
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.smear = value.clamp(0.0, 1.0),
            1 => self.morph = value.clamp(0.0, 1.0),
            2 => self.loop_ms = value.clamp(8.0, 250.0),
            3 => self.decay = value.clamp(0.05, 0.99),
            4 => self.mix = value.clamp(0.0, 1.0),
            5 => self.freeze = value.clamp(0.0, 1.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.smear),
            1 => Some(self.morph),
            2 => Some(self.loop_ms),
            3 => Some(self.decay),
            4 => Some(self.mix),
            5 => Some(self.freeze),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        self.ring_l.fill(0.0);
        self.ring_r.fill(0.0);
        self.write_abs = 0;
        for h in &mut self.holds {
            h.reset();
        }
        self.active_hold = 0;
        self.hold_xfade = 1.0;
        self.hold_env = 0.0;
        self.capture_delay = 0;
        self.capture_armed = false;
        self.since_capture = 0;
        self.env_peak = 0.0;
        self.cur_smear = self.smear;
        self.cur_morph = self.morph;
        self.cur_decay = self.decay;
        self.cur_mix = self.mix;
        for ch in &mut self.channels {
            ch.reset();
        }
        self.in_pos = 0;
        self.out_read = 0;
        self.out_write = FFT_SIZE;
        self.hop_counter = 0;
    }

    pub fn latency_samples(&self) -> usize {
        0
    }

    #[inline]
    fn find_rising_peak_epoch(&self, center_pos: isize, period: usize) -> f64 {
        let half = (period / 2).clamp(16, 512) as isize;
        let sample_at = |p: isize| -> f32 {
            let idx = p.rem_euclid(RING_CAP as isize) as usize;
            0.5 * (self.ring_l[idx] + self.ring_r[idx])
        };
        let mut peak_off = 0isize;
        let mut best = f32::NEG_INFINITY;
        for off in -half..=half {
            let v = sample_at(center_pos + off);
            if v > best {
                best = v;
                peak_off = off;
            }
        }
        let peak_pos = center_pos + peak_off;
        let max_back = (period / 2).clamp(8, 256) as isize;
        let mut prev = sample_at(peak_pos);
        for back in 1..=max_back {
            let cur = sample_at(peak_pos - back);
            if cur <= 0.0 && prev > 0.0 {
                let frac = (-cur) / (prev - cur).max(1e-9);
                return (peak_pos - back) as f64 + f64::from(frac);
            }
            prev = cur;
        }
        peak_pos as f64
    }

    #[inline]
    fn read_ring_linear(&self, abs_pos: f64) -> (f32, f32) {
        let wrapped = abs_pos.rem_euclid(RING_CAP as f64);
        let i0 = wrapped.floor() as usize & RING_MASK;
        let i1 = (i0 + 1) & RING_MASK;
        let frac = (wrapped - wrapped.floor()) as f32;
        let l = self.ring_l[i0] + (self.ring_l[i1] - self.ring_l[i0]) * frac;
        let r = self.ring_r[i0] + (self.ring_r[i1] - self.ring_r[i0]) * frac;
        (l, r)
    }

    fn process_stft_hop(&mut self, smear: f32, decay: f32, frozen: bool) {
        let out_mask = FFT_SIZE * 2 - 1;
        // Only hold STFT magnitudes once at least one audible frame has been captured;
        // if freeze is engaged on an empty/cold buffer, charge from the incoming frame first.
        let mut held_peak = 0.0f32;
        for ch in &self.channels {
            for &m in &ch.smear_mag {
                if m > held_peak {
                    held_peak = m;
                }
            }
        }
        let hold_stft = frozen && held_peak > 1e-3;
        let (release_persist, attack_alpha) = if hold_stft {
            (1.0f32, 0.0f32)
        } else {
            let release_tau = 0.03 + 3.2 * (smear * decay).powi(2);
            let rp = (-((HOP_SIZE as f32) / (release_tau * self.sample_rate)))
                .exp()
                .clamp(0.0, 0.9992);
            let aa = if frozen {
                1.0
            } else {
                (1.0 - smear * 0.45).clamp(0.45, 0.95)
            };
            (rp, aa)
        };
        let expected_step_base = TAU * HOP_SIZE as f32 / FFT_SIZE as f32;
        // 4x overlap of Hann^2 has sum = 1.5 -> scale by 1 / 1.5 for unity gain
        let ola_gain = 1.0 / 1.5;

        for ch_idx in 0..2 {
            let ch = &mut self.channels[ch_idx];
            // Read chronologically into FFT frame and apply analysis Hann window
            for i in 0..FFT_SIZE {
                let idx = (self.in_pos + i) & (FFT_SIZE - 1);
                self.real[i] = ch.in_ring[idx] * self.window[i];
                self.imag[i] = 0.0;
            }
            fft::<false>(
                &mut self.real,
                &mut self.imag,
                &self.twiddle,
                &self.bit_reversed,
            );

            for k in 0..BINS {
                let re = self.real[k];
                let im = self.imag[k];
                let mag = re.hypot(im);
                let phase = im.atan2(re);
                let expected = expected_step_base * k as f32;
                let delta = principal(phase - ch.prev_phase[k] - expected) + expected;
                ch.prev_phase[k] = phase;

                // Track instantaneous frequency smoothly when input energy is present
                if !hold_stft && mag > ch.smear_mag[k] * 0.25 {
                    ch.freq_step[k] = ch.freq_step[k] * 0.6 + delta * 0.4;
                }
                if !hold_stft {
                    if mag > ch.smear_mag[k] {
                        ch.smear_mag[k] += (mag - ch.smear_mag[k]) * attack_alpha;
                    } else {
                        ch.smear_mag[k] =
                            ch.smear_mag[k] * release_persist + mag * (1.0 - release_persist);
                    }
                }
                ch.synth_phase[k] = principal(ch.synth_phase[k] + ch.freq_step[k]);

                let m = ch.smear_mag[k];
                let (s, c) = ch.synth_phase[k].sin_cos();
                self.real[k] = m * c;
                self.imag[k] = m * s;
            }
            // Mirror Hermitian symmetry for real IFFT output
            for k in 1..(FFT_SIZE / 2) {
                self.real[FFT_SIZE - k] = self.real[k];
                self.imag[FFT_SIZE - k] = -self.imag[k];
            }
            self.imag[0] = 0.0;
            self.imag[FFT_SIZE / 2] = 0.0;

            fft::<true>(
                &mut self.real,
                &mut self.imag,
                &self.twiddle,
                &self.bit_reversed,
            );

            for i in 0..FFT_SIZE {
                let dst = (self.out_write + i) & out_mask;
                ch.out_ring[dst] += self.real[i] * self.window[i] * ola_gain;
            }
        }
        self.out_write = (self.out_write + HOP_SIZE) & out_mask;
    }

    fn capture_micro_loop(&mut self, desired_len_f: f64, period_f: Option<f64>, max_span: usize) {
        let max_len_f = (HOLD_CAP - 4) as f64;
        let avail_f = (self.write_abs as f64).max(128.0);
        let cap_f = (max_span.max(128) as f64).min(max_len_f).min(avail_f);
        // When pitch is known, lock loop length to an EVEN integer multiple of the exact
        // fractional pitch period (2, 4, 6, 8...) so the 180-degree offset dual-head
        // Hann crossfade (`p1` and `p1 + 0.5*len`) sums with 0.00-degree phase error!
        let (len_f, period_i) = if let Some(p) = period_f {
            let max_pairs = ((cap_f / (2.0 * p)).floor() as usize).max(1);
            let target_pairs = ((desired_len_f / (2.0 * p)).round() as usize).clamp(1, max_pairs);
            let even_len = (target_pairs as f64 * 2.0 * p).clamp(64.0, max_len_f);
            (even_len, p.round() as usize)
        } else {
            (desired_len_f.clamp(128.0, cap_f), 256)
        };
        let copy_len = (len_f.ceil() as usize + 2).min(HOLD_CAP);
        // Anchor at the rising zero-crossing preceding the local peak inside the freshly arrived window.
        let center = self.write_abs as isize - copy_len as isize
            + (period_i as isize / 2).min((copy_len / 2) as isize);
        let raw_anchor = self.find_rising_peak_epoch(center, period_i);
        let max_anchor = (self.write_abs as f64 - copy_len as f64).max(0.0);
        let anchor = raw_anchor.min(max_anchor);
        let next_idx = 1 - self.active_hold;
        let was_active = self.holds[self.active_hold].active;
        let mut energy = 0.0f32;
        for k in 0..copy_len {
            let (l, r) = self.read_ring_linear(anchor + k as f64);
            self.holds[next_idx].l[k] = l;
            self.holds[next_idx].r[k] = r;
            energy += l * l + r * r;
        }
        if energy < 1e-7 {
            return;
        }
        self.holds[next_idx].len_f = len_f;
        self.holds[next_idx].copy_len = copy_len;
        self.holds[next_idx].phase = 0.0;
        self.holds[next_idx].active = true;
        self.active_hold = next_idx;
        self.hold_xfade = if was_active { 0.0 } else { 1.0 };
        self.hold_env = 1.0;
        self.since_capture = 0;
    }

    pub fn process_planar(
        &mut self,
        input: &[&[f32]],
        detected_hz_cv: Option<&[f32]>,
        smear_cv: Option<&[f32]>,
        morph_cv: Option<&[f32]>,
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

        let frozen = self.freeze >= 0.5;
        // Fast bypass when smear == 0 and not frozen (skips 512-pt FFT/IFFT and micro-loop)
        if !frozen && self.smear <= 1e-4 && self.cur_smear <= 1e-4 {
            let cv_active = smear_cv
                .map(|b| b.iter().take(frames).any(|&v| v > 1e-4))
                .unwrap_or(false);
            if !cv_active {
                for i in 0..frames {
                    let xl = in_l[i];
                    let xr = in_r[i];
                    self.write_abs = self.write_abs.wrapping_add(1);
                    let w_idx = (self.write_abs as usize) & RING_MASK;
                    self.ring_l[w_idx] = xl;
                    self.ring_r[w_idx] = xr;
                    self.channels[0].in_ring[self.in_pos] = xl;
                    self.channels[1].in_ring[self.in_pos] = xr;
                    self.in_pos = (self.in_pos + 1) & (FFT_SIZE - 1);
                    out_l[i] = xl;
                    if let Some(ref mut r) = out_r {
                        r[i] = xr;
                    }
                }
                self.capture_armed = false;
                self.hold_env = 0.0;
                return;
            }
        }

        let ps = self.param_smooth;
        let out_mask = FFT_SIZE * 2 - 1;

        for i in 0..frames {
            let xl = in_l[i];
            let xr = in_r[i];

            let tgt_smear = if frozen {
                1.0
            } else {
                (self.smear + smear_cv.map_or(0.0, |b| b[i])).clamp(0.0, 1.0)
            };
            let tgt_morph = (self.morph + morph_cv.map_or(0.0, |b| b[i])).clamp(0.0, 1.0);
            self.cur_smear += (tgt_smear - self.cur_smear) * ps;
            self.cur_morph += (tgt_morph - self.cur_morph) * ps;
            self.cur_decay += (self.decay - self.cur_decay) * ps;
            self.cur_mix += (self.mix - self.cur_mix) * ps;

            let smear = self.cur_smear;
            let morph = self.cur_morph;
            let mix = self.cur_mix;

            // Always feed capture ring & STFT ring so engaging smear is instant and click-free
            self.write_abs = self.write_abs.wrapping_add(1);
            let w_idx = (self.write_abs as usize) & RING_MASK;
            self.ring_l[w_idx] = xl;
            self.ring_r[w_idx] = xr;

            self.channels[0].in_ring[self.in_pos] = xl;
            self.channels[1].in_ring[self.in_pos] = xr;
            self.in_pos = (self.in_pos + 1) & (FFT_SIZE - 1);

            let run_stft = morph > 0.005;
            self.hop_counter += 1;
            if self.hop_counter >= HOP_SIZE {
                self.hop_counter = 0;
                if run_stft {
                    self.process_stft_hop(smear, self.cur_decay, frozen);
                }
            }
            let stft_l = if run_stft {
                self.channels[0].out_ring[self.out_read]
            } else {
                0.0
            };
            let stft_r = if run_stft {
                self.channels[1].out_ring[self.out_read]
            } else {
                0.0
            };
            self.channels[0].out_ring[self.out_read] = 0.0;
            self.channels[1].out_ring[self.out_read] = 0.0;
            self.out_read = (self.out_read + 1) & out_mask;

            // Branch A: Pitch-locked rising-zero-crossing micro-loop hold (*I Wish* style)
            let amp = xl.abs().max(xr.abs());
            let prev_env = self.env_peak;
            self.env_peak = if amp > self.env_peak {
                amp
            } else {
                self.env_peak * 0.9992
            };

            let src_hz = detected_hz_cv.map_or(0.0, |b| b[i]);
            let period_f = if src_hz > 40.0 && src_hz < 1800.0 {
                Some(f64::from(self.sample_rate / src_hz))
            } else {
                None
            };
            let target_samps = f64::from(self.loop_ms * 0.001 * self.sample_rate);
            let desired_len_f = if let Some(p) = period_f {
                let pairs = (target_samps / (2.0 * p)).round().clamp(1.0, 6.0);
                (pairs * 2.0 * p).clamp(128.0, (HOLD_CAP - 4) as f64)
            } else {
                target_samps.clamp(128.0, (HOLD_CAP - 4) as f64)
            };
            let desired_len_i = desired_len_f.round() as usize;

            self.since_capture = self.since_capture.saturating_add(1);
            if frozen {
                // Infinite freeze: if no micro-loop is held yet, wait until enough real
                // audio has filled the capture ring and then snapshot + lock forever.
                if !self.holds[self.active_hold].active
                    && self.write_abs >= (desired_len_i.min(512) as u64)
                    && self.env_peak > 0.01
                {
                    self.capture_micro_loop(desired_len_f, period_f, desired_len_i);
                }
                self.capture_armed = false;
                if self.holds[self.active_hold].active {
                    self.hold_env = 1.0;
                }
            } else if smear <= 0.005 {
                self.capture_armed = false;
                self.hold_env *= 0.995;
            } else {
                let fresh_transient = amp > 0.025 && amp > prev_env * 1.35;
                let has_active = self.holds[self.active_hold].active && self.hold_env > 0.02;
                if (!has_active && amp > 0.015 && !self.capture_armed)
                    || (fresh_transient && !self.capture_armed && smear < 0.98)
                {
                    // Arm capture so the full transient body fills the ring before latching
                    self.capture_armed = true;
                    self.capture_delay = desired_len_i.min(768);
                }
                if self.capture_armed {
                    if self.capture_delay == 0 {
                        self.capture_armed = false;
                        self.capture_micro_loop(desired_len_f, period_f, desired_len_i.min(960));
                    } else {
                        self.capture_delay -= 1;
                    }
                } else if amp > 0.025 && smear < 0.95 {
                    // Periodic gentle re-latch on sustained material so melody/vowels track
                    let refresh_interval =
                        ((desired_len_i as f32) * (1.0 + smear * 5.0)).round() as usize;
                    if self.since_capture >= refresh_interval.max(256) {
                        self.capture_micro_loop(desired_len_f, period_f, desired_len_i);
                    }
                }
                let decay_tau = 0.08 + 4.5 * (smear * self.cur_decay).powi(2);
                let env_decay = (-1.0 / (decay_tau * self.sample_rate)).exp();
                self.hold_env *= env_decay;
            }

            let cur_idx = self.active_hold;
            let prev_idx = 1 - cur_idx;
            let (cur_l, cur_r) = self.holds[cur_idx].tick();
            let (micro_l, micro_r) = if self.hold_xfade < 1.0 {
                let (pl, pr) = self.holds[prev_idx].tick();
                let xf = 0.5 - 0.5 * (PI * self.hold_xfade).cos();
                self.hold_xfade = (self.hold_xfade + 1.0 / 96.0).min(1.0);
                (
                    (pl * (1.0 - xf) + cur_l * xf) * self.hold_env,
                    (pr * (1.0 - xf) + cur_r * xf) * self.hold_env,
                )
            } else {
                (cur_l * self.hold_env, cur_r * self.hold_env)
            };

            // Morph seamlessly between Branch A (micro-loop) and Branch B (silky STFT smear)
            let m_angle = morph * (PI * 0.5);
            let g_micro = m_angle.cos();
            let g_stft = m_angle.sin();
            let smear_l = micro_l * g_micro + stft_l * g_stft;
            let smear_r = micro_r * g_micro + stft_r * g_stft;

            // Wet crossfade controlled smoothly by smear * mix (0 at smear=0 -> pure dry)
            let wet = (smear.powf(0.65) * mix).clamp(0.0, 1.0);
            let dry = 1.0 - wet;
            out_l[i] = dry * xl + wet * smear_l;
            if let Some(ref mut r) = out_r {
                r[i] = dry * xr + wet * smear_r;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spectral_smear_morphs_cleanly_from_micro_loop_to_silky_stft_without_clicks() {
        let sr = 48_000.0;
        // 40_000 frames spans past the 32_768 ring wrap boundary
        let frames = 40_000;
        // Short 20 ms kick-like sine burst followed by silence
        let mut input = vec![0.0f32; frames];
        for (i, slot) in input.iter_mut().enumerate().take(960) {
            let env = 1.0 - (i as f32 / 960.0);
            *slot = (TAU * 110.0 * i as f32 / sr).sin() * env * 0.8;
        }
        let det = vec![110.0f32; frames];

        for morph in [0.0f32, 0.5, 1.0] {
            let mut sm = SpectralSmear::new(sr, [0.85, morph, 40.0, 0.92, 1.0, 0.0]);
            let mut out_l = vec![0.0f32; frames];
            let mut out_r = vec![0.0f32; frames];
            {
                let mut outs = [&mut out_l[..], &mut out_r[..]];
                sm.process_planar(&[&input, &input], Some(&det), None, None, &mut outs);
            }
            assert!(out_l.iter().all(|v| v.is_finite()));
            // Tail after burst (samples 4000..12000) should sustain audibly
            let tail_rms = (out_l[4000..12000].iter().map(|v| v * v).sum::<f32>() / 8000.0).sqrt();
            assert!(
                tail_rms > 0.01,
                "morph={morph} should sustain smeared tail (rms={tail_rms})"
            );
            // Smoothness check across entire tail including ring wrap boundary
            let max_d2 = out_l[4000..]
                .windows(3)
                .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
                .fold(0.0f32, f32::max);
            assert!(
                max_d2 < 0.06,
                "morph={morph} should be click-free across ring wrap (max_d2={max_d2})"
            );
        }
    }

    #[test]
    fn spectral_smear_loop_mode_preserves_vocal_harmonics_in_phase() {
        let sr = 48_000.0;
        let frames = 24_000;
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
                    s += amp * (2.0 * std::f64::consts::PI * 220.0 * k * t).sin();
                }
                s as f32
            })
            .collect();
        let det = vec![220.0f32; frames];
        let mut sm = SpectralSmear::new(sr, [0.75, 0.0, 42.0, 0.90, 1.0, 0.0]);
        let mut out_l = vec![0.0f32; frames];
        let mut out_r = vec![0.0f32; frames];
        {
            let mut outs = [&mut out_l[..], &mut out_r[..]];
            sm.process_planar(&[&input, &input], Some(&det), None, None, &mut outs);
        }
        // Check harmonic energy ratio at 220 Hz on steady LOOP segment
        let seg = &out_l[8192..16384];
        let n = seg.len();
        let mut total_e = 0.0f64;
        let mut w_sum = 0.0f64;
        let mut win = vec![0.0f64; n];
        for (i, &s) in seg.iter().enumerate() {
            let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos();
            win[i] = f64::from(s) * w;
            total_e += win[i] * win[i];
            w_sum += w * w;
        }
        let mut harm_e = 0.0f64;
        for k in 1..=8 {
            let omega = 2.0 * std::f64::consts::PI * 220.0 * k as f64 / f64::from(sr);
            let mut re = 0.0f64;
            let mut im = 0.0f64;
            for (i, &v) in win.iter().enumerate() {
                let a = omega * i as f64;
                re += v * a.cos();
                im += v * a.sin();
            }
            harm_e += 2.0 * (re * re + im * im) / w_sum.max(1e-9);
        }
        let hnr = 10.0 * (harm_e / (total_e - harm_e).max(total_e * 1e-6)).log10();
        assert!(
            hnr > 18.0,
            "spectralSmear LOOP mode HNR collapsed to {hnr:.2} dB (expected > 18 dB)"
        );
    }
}
