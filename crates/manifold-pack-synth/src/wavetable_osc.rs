//! Bandlimited octave-mipmapped 2D morphing wavetable oscillator (`WavetableOsc`).
//!
//! Features:
//! - 8 curated built-in 2D wavetables (8 frames x 8 octave mipmaps x 256 samples,
//!   shared lazily once via `OnceLock`):
//!   `0: BasicShapes`, `1: AcidPWM`, `2: FormantVowel`, `3: HarmonicOrgan`,
//!   `4: MetallicFM`, `5: HyperSaw`, `6: HollowGlass`, `7: SubGrowl`
//! - `8: Custom` wavetable populated via `manifold-node-v1` `receive_resource`
//!   (`resource::WAVETABLE`, `meta = [frameCount, frameSize]`, flat frame PCM),
//!   automatically FFT-bandlimited into 8 octave mipmaps off the audio thread.
//! - 7 phase warp modes (`None`, `Bend`, `Sync`, `PWM`,
//!   `Flip`, `Fold`, `Quantize`) with continuous `warp` (`-1..1`).
//! - Up to 8-voice stereo unison (`unison`, `detuneCents`, `spread`, `phaseRand`).
//! - Audio-rate linear phase modulation (`pm` input port 0, `pmIndex`).
//! - Zero heap allocations in `process`.

use manifold_node::oversample::{Decimator2x, Decimator4x};
use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

pub const PARAM_COUNT: usize = 11;
pub const TABLE_SIZE: usize = 1024;
pub const TABLE_MASK: usize = TABLE_SIZE - 1;
pub const NUM_MIPS: usize = 10;
pub const BUILTIN_FRAMES: usize = 8;
pub const BUILTIN_TABLES: usize = 8;
pub const CUSTOM_TABLE_INDEX: usize = 8;
pub const NUM_TABLES: usize = 9;
pub const NUM_WARP_MODES: usize = 7;
pub const MAX_UNISON: usize = 8;
pub const MAX_CUSTOM_FRAMES: usize = 32;

pub const DEFAULTS: [f32; PARAM_COUNT] = [
    0.0,   // 0: table (0..7 built-ins, 8=Custom)
    220.0, // 1: freqHz (15..20000)
    0.0,   // 2: tablePos (0..1 continuous morph across frames)
    0.0,   // 3: warpMode (0=None, 1=Bend, 2=Sync, 3=PWM, 4=Flip, 5=Fold, 6=Quantize)
    0.0,   // 4: warp (-1..1)
    1.0,   // 5: unison (1..8 voices)
    15.0,  // 6: detuneCents (0..100)
    0.75,  // 7: spread (0..1 stereo pan spread)
    0.25,  // 8: phaseRand (0..1 initial phase scatter)
    0.0,   // 9: pmIndex (0..8 rad audio-rate PM)
    0.8,   // 10: level (0..2)
];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let idx = id as usize;
    if idx >= PARAM_COUNT {
        return false;
    }
    params[idx] = match id {
        0 => value.round().clamp(0.0, (NUM_TABLES - 1) as f32),
        1 => value.clamp(15.0, 20_000.0),
        2 | 7 | 8 => value.clamp(0.0, 1.0),
        3 => value.round().clamp(0.0, (NUM_WARP_MODES - 1) as f32),
        4 => value.clamp(-1.0, 1.0),
        5 => value.round().clamp(1.0, MAX_UNISON as f32),
        6 => value.clamp(0.0, 100.0),
        9 => value.clamp(0.0, 8.0),
        10 => value.clamp(0.0, 2.0),
        _ => return false,
    };
    true
}

/// In-place radix-2 Cooley-Tukey FFT/IFFT for `TABLE_SIZE` (256) complex samples.
fn fft_256(re: &mut [f32; TABLE_SIZE], im: &mut [f32; TABLE_SIZE], inverse: bool) {
    // Bit-reversal permutation
    let mut j = 0usize;
    for i in 1..TABLE_SIZE {
        let mut bit = TABLE_SIZE >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let sign = if inverse { 1.0f32 } else { -1.0f32 };
    let mut len = 2usize;
    while len <= TABLE_SIZE {
        let half = len >> 1;
        let ang = sign * TAU / len as f32;
        let wlen_re = ang.cos();
        let wlen_im = ang.sin();
        let mut start = 0usize;
        while start < TABLE_SIZE {
            let (mut w_re, mut w_im) = (1.0f32, 0.0f32);
            for k in 0..half {
                let u_re = re[start + k];
                let u_im = im[start + k];
                let v_re = re[start + k + half] * w_re - im[start + k + half] * w_im;
                let v_im = re[start + k + half] * w_im + im[start + k + half] * w_re;
                re[start + k] = u_re + v_re;
                im[start + k] = u_im + v_im;
                re[start + k + half] = u_re - v_re;
                im[start + k + half] = u_im - v_im;
                let next_re = w_re * wlen_re - w_im * wlen_im;
                let next_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
                w_im = next_im;
            }
            start += len;
        }
        len <<= 1;
    }
    if inverse {
        let scale = 1.0 / TABLE_SIZE as f32;
        for i in 0..TABLE_SIZE {
            re[i] *= scale;
            im[i] *= scale;
        }
    }
}

/// One wavetable frame stored as 8 bandlimited octave mipmaps.
#[derive(Clone)]
struct MipFrame {
    mips: [[f32; TABLE_SIZE]; NUM_MIPS],
}

impl MipFrame {
    /// Build 8 bandlimited octave mipmaps from positive-frequency harmonic spectra
    /// `spec_re[1..128]`, `spec_im[1..128]` (where `k` is harmonic number, DC omitted).
    fn from_harmonics(harm_re: &[f32; TABLE_SIZE / 2], harm_im: &[f32; TABLE_SIZE / 2]) -> Self {
        let mut mips = [[0.0f32; TABLE_SIZE]; NUM_MIPS];
        // First synthesize mip 0 to measure its peak so every mip shares consistent loudness
        let mut norm_peak = 1.0f32;
        for (mip, dst) in mips.iter_mut().enumerate() {
            let max_h = (TABLE_SIZE / 2) >> mip; // 128, 64, 32, 16, 8, 4, 2, 1
            let mut re = [0.0f32; TABLE_SIZE];
            let mut im = [0.0f32; TABLE_SIZE];
            let limit = max_h.clamp(1, TABLE_SIZE / 2 - 1);
            let taper_start = (limit * 3) / 4;
            for k in 1..=limit {
                // Gentle Gibbs-suppressing Lanczos taper on the top 25% of each mip band.
                let sigma = if limit > 4 && k > taper_start {
                    let t = (k - taper_start) as f32 / (limit - taper_start) as f32;
                    0.5 * (1.0 + (PI * t).cos())
                } else {
                    1.0
                };
                let hr = harm_re[k] * sigma;
                let hi = harm_im[k] * sigma;
                // Hermitian symmetry for real-valued IFFT
                re[k] = hr;
                im[k] = hi;
                re[TABLE_SIZE - k] = hr;
                im[TABLE_SIZE - k] = -hi;
            }
            fft_256(&mut re, &mut im, true);
            if mip == 0 {
                norm_peak = re.iter().fold(0.0f32, |acc, &v| acc.max(v.abs())).max(1e-5);
            }
            let inv_peak = 1.0 / norm_peak;
            for i in 0..TABLE_SIZE {
                dst[i] = (re[i] * inv_peak).clamp(-1.5, 1.5);
            }
        }
        Self { mips }
    }

    /// Build 8 bandlimited octave mipmaps from an arbitrary single-cycle PCM slice.
    fn from_pcm(samples: &[f32]) -> Self {
        let mut re = [0.0f32; TABLE_SIZE];
        let mut im = [0.0f32; TABLE_SIZE];
        let src_len = samples.len();
        for (i, dst) in re.iter_mut().enumerate() {
            let pos = (i as f32) * (src_len as f32) / (TABLE_SIZE as f32);
            let idx = (pos.floor() as usize) % src_len;
            let next = (idx + 1) % src_len;
            let frac = pos - pos.floor();
            let a = samples[idx];
            let b = samples[next];
            *dst = if a.is_finite() && b.is_finite() {
                a + (b - a) * frac
            } else {
                0.0
            };
        }
        fft_256(&mut re, &mut im, false);
        let mut harm_re = [0.0f32; TABLE_SIZE / 2];
        let mut harm_im = [0.0f32; TABLE_SIZE / 2];
        harm_re[1..(TABLE_SIZE / 2)].copy_from_slice(&re[1..(TABLE_SIZE / 2)]);
        harm_im[1..(TABLE_SIZE / 2)].copy_from_slice(&im[1..(TABLE_SIZE / 2)]);
        Self::from_harmonics(&harm_re, &harm_im)
    }

    #[inline(always)]
    fn sample_mip_linear(&self, mip: usize, phase: f32) -> f32 {
        let p = phase * TABLE_SIZE as f32;
        let idx = p as usize;
        let frac = p - (idx as f32);
        let i0 = idx & TABLE_MASK;
        let t = &self.mips[mip];
        let y0 = t[i0];
        let y1 = t[(i0 + 1) & TABLE_MASK];
        y0 + (y1 - y0) * frac
    }

    #[inline(always)]
    fn sample_precomputed(&self, phase: f32, m0: usize, m1: usize, mfrac: f32) -> f32 {
        let s0 = self.sample_mip_linear(m0, phase);
        if m0 == m1 {
            s0
        } else {
            let s1 = self.sample_mip_linear(m1, phase);
            s0 + (s1 - s0) * mfrac
        }
    }
}

struct Wavetable {
    frames: Vec<MipFrame>,
}

impl Wavetable {
    #[inline(always)]
    fn sample_precomputed(
        &self,
        phase: f32,
        frames: (usize, usize, f32),
        mips: (usize, usize, f32),
    ) -> f32 {
        let (f0, f1, ffrac) = frames;
        let (m0, m1, mfrac) = mips;
        let s0 = self.frames[f0].sample_precomputed(phase, m0, m1, mfrac);
        if f0 == f1 {
            s0
        } else {
            let s1 = self.frames[f1].sample_precomputed(phase, m0, m1, mfrac);
            s0 + (s1 - s0) * ffrac
        }
    }
}

struct BuiltInBank {
    tables: Vec<Wavetable>,
}

fn synth_frame_from_spec(mut fill: impl FnMut(usize) -> (f32, f32)) -> MipFrame {
    let mut hr = [0.0f32; TABLE_SIZE / 2];
    let mut hi = [0.0f32; TABLE_SIZE / 2];
    for k in 1..(TABLE_SIZE / 2) {
        let (re, im) = fill(k);
        hr[k] = re;
        hi[k] = im;
    }
    MipFrame::from_harmonics(&hr, &hi)
}

fn build_builtin_bank() -> BuiltInBank {
    let mut tables = Vec::with_capacity(BUILTIN_TABLES);

    // 0: BasicShapes — Sine -> Triangle -> Saw -> Square -> Narrow Pulse
    let mut t0 = Vec::with_capacity(BUILTIN_FRAMES);
    for f in 0..BUILTIN_FRAMES {
        let u = f as f32 / (BUILTIN_FRAMES - 1) as f32;
        t0.push(synth_frame_from_spec(|k| {
            let kf = k as f32;
            let sine = if k == 1 { 1.0 } else { 0.0 };
            let tri = if (k & 1) == 1 {
                let s = if ((k - 1) / 2).is_multiple_of(2) {
                    1.0
                } else {
                    -1.0
                };
                s / (kf * kf)
            } else {
                0.0
            };
            let saw = 1.0 / kf;
            let sq = if (k & 1) == 1 { 1.0 / kf } else { 0.0 };
            let pw = (PI * kf * 0.16).sin() / kf;
            let amp = if u < 0.25 {
                let t = u * 4.0;
                sine * (1.0 - t) + tri * t
            } else if u < 0.5 {
                let t = (u - 0.25) * 4.0;
                tri * (1.0 - t) + saw * t
            } else if u < 0.75 {
                let t = (u - 0.5) * 4.0;
                saw * (1.0 - t) + sq * t
            } else {
                let t = (u - 0.75) * 4.0;
                sq * (1.0 - t) + pw * t
            };
            (0.0, -amp)
        }));
    }
    tables.push(Wavetable { frames: t0 });

    // 1: AcidPWM — fat resonant saw morphing into narrow 303 pulse
    let mut t1 = Vec::with_capacity(BUILTIN_FRAMES);
    for f in 0..BUILTIN_FRAMES {
        let u = f as f32 / (BUILTIN_FRAMES - 1) as f32;
        let duty = 0.5 - 0.42 * u;
        let res_center = 3.0 + u * 9.0;
        t1.push(synth_frame_from_spec(|k| {
            let kf = k as f32;
            let pulse = (PI * kf * duty).sin() / kf;
            let bump = 1.0 + 1.4 * (-0.18 * (kf - res_center).powi(2)).exp();
            let amp = (pulse * (0.45 + 0.55 * u) + (1.0 / kf) * (1.0 - u) * 0.65) * bump;
            (0.0, -amp)
        }));
    }
    tables.push(Wavetable { frames: t1 });

    // 2: FormantVowel — vocal formant morph OO -> OH -> AH -> EH -> EE
    const VOWELS: [(f32, f32, f32); 5] = [
        (2.0, 5.0, 14.0),  // OO
        (3.0, 6.5, 16.0),  // OH
        (4.5, 8.5, 18.0),  // AH
        (3.5, 12.0, 20.0), // EH
        (2.0, 15.0, 24.0), // EE
    ];
    let mut t2 = Vec::with_capacity(BUILTIN_FRAMES);
    for f in 0..BUILTIN_FRAMES {
        let u = f as f32 / (BUILTIN_FRAMES - 1) as f32 * 4.0;
        let i0 = (u.floor() as usize).min(3);
        let frac = u - i0 as f32;
        let f1 = VOWELS[i0].0 + (VOWELS[i0 + 1].0 - VOWELS[i0].0) * frac;
        let f2 = VOWELS[i0].1 + (VOWELS[i0 + 1].1 - VOWELS[i0].1) * frac;
        let f3 = VOWELS[i0].2 + (VOWELS[i0 + 1].2 - VOWELS[i0].2) * frac;
        t2.push(synth_frame_from_spec(|k| {
            let kf = k as f32;
            let g1 = (-((kf - f1) / 1.4).powi(2)).exp();
            let g2 = 0.75 * (-((kf - f2) / 2.2).powi(2)).exp();
            let g3 = 0.45 * (-((kf - f3) / 3.0).powi(2)).exp();
            let base = if k == 1 { 0.45 } else { 0.0 };
            let amp = (base + g1 + g2 + g3) / kf.powf(0.35);
            (0.0, -amp)
        }));
    }
    tables.push(Wavetable { frames: t2 });

    // 3: HarmonicOrgan — Hammond-style drawbar additive morph
    const DRAWBAR_H: [usize; 9] = [1, 2, 3, 4, 6, 8, 10, 12, 16];
    let mut t3 = Vec::with_capacity(BUILTIN_FRAMES);
    for f in 0..BUILTIN_FRAMES {
        let u = f as f32 / (BUILTIN_FRAMES - 1) as f32;
        t3.push(synth_frame_from_spec(|k| {
            let mut amp = 0.0f32;
            for (idx, &h) in DRAWBAR_H.iter().enumerate() {
                if k == h {
                    let threshold = idx as f32 / DRAWBAR_H.len() as f32;
                    let w = ((u - threshold * 0.75) * 3.0 + 0.35).clamp(0.0, 1.0);
                    amp = w / (1.0 + 0.12 * idx as f32);
                }
            }
            (0.0, -amp)
        }));
    }
    tables.push(Wavetable { frames: t3 });

    // 4: MetallicFM — clangorous FM sideband clusters sweeping index
    let mut t4 = Vec::with_capacity(BUILTIN_FRAMES);
    for f in 0..BUILTIN_FRAMES {
        let u = f as f32 / (BUILTIN_FRAMES - 1) as f32;
        let idx = 0.4 + u * 6.5;
        let mut pcm = [0.0f32; TABLE_SIZE];
        for (i, slot) in pcm.iter_mut().enumerate() {
            let p = i as f32 / TABLE_SIZE as f32;
            let mod1 = (TAU * 3.0 * p).sin();
            let mod2 = (TAU * 7.0 * p).sin() * u;
            *slot = (TAU * p + idx * mod1 + idx * 0.45 * mod2).sin();
        }
        t4.push(MipFrame::from_pcm(&pcm));
    }
    tables.push(Wavetable { frames: t4 });

    // 5: HyperSaw — phase-dispersed supersaw harmonic clusters
    let mut t5 = Vec::with_capacity(BUILTIN_FRAMES);
    for f in 0..BUILTIN_FRAMES {
        let u = f as f32 / (BUILTIN_FRAMES - 1) as f32;
        t5.push(synth_frame_from_spec(|k| {
            let kf = k as f32;
            let amp = (1.0 / kf.powf(0.85 - 0.15 * u)) * (1.0 + 0.35 * (kf * u * 1.7).sin());
            let phase = (kf * kf * 0.23 * u) % TAU;
            (amp * phase.cos(), -amp * phase.sin())
        }));
    }
    tables.push(Wavetable { frames: t5 });

    // 6: HollowGlass — PPG-style odd-dominant glassy shimmer
    let mut t6 = Vec::with_capacity(BUILTIN_FRAMES);
    for f in 0..BUILTIN_FRAMES {
        let u = f as f32 / (BUILTIN_FRAMES - 1) as f32;
        t6.push(synth_frame_from_spec(|k| {
            let kf = k as f32;
            let odd = if (k & 1) == 1 { 1.0 } else { 0.15 * u };
            let shimmer = (-((kf - (5.0 + 16.0 * u)) / 3.5).powi(2)).exp();
            let amp = (odd / kf.powf(1.25)) + 0.55 * shimmer * u / kf.powf(0.5);
            let ph = kf * 0.7 * u;
            (amp * ph.sin(), -amp * ph.cos())
        }));
    }
    tables.push(Wavetable { frames: t6 });

    // 7: SubGrowl — solid sub fundamental + rising Reese/neuro mid harmonics
    let mut t7 = Vec::with_capacity(BUILTIN_FRAMES);
    for f in 0..BUILTIN_FRAMES {
        let u = f as f32 / (BUILTIN_FRAMES - 1) as f32;
        t7.push(synth_frame_from_spec(|k| {
            let kf = k as f32;
            let sub = if k == 1 { 1.0 } else { 0.0 };
            let growl_band = (-((kf - (3.0 + 10.0 * u)) / (1.8 + 2.5 * u)).powi(2)).exp();
            let grit = if (2..=24).contains(&k) {
                0.35 * u * (kf * 1.37).cos().abs() / kf.powf(0.6)
            } else {
                0.0
            };
            let amp = sub + (0.9 * growl_band * u + grit);
            (0.0, -amp)
        }));
    }
    tables.push(Wavetable { frames: t7 });

    BuiltInBank { tables }
}

fn builtin_bank() -> &'static BuiltInBank {
    static BANK: OnceLock<Box<BuiltInBank>> = OnceLock::new();
    BANK.get_or_init(|| Box::new(build_builtin_bank()))
}

/// Apply one of the 7 wavetable synth phase warp functions to phase `p` in `[0, 1)`.
/// `dt` is the normalized per-sample phase increment at the evaluation sample rate
/// (used so hard-sync cycle-wrap crossfades stay anti-aliased even at high notes).
/// Returns `(warped_phase, amplitude_window)`.
#[inline]
fn apply_warp(mode: usize, p: f32, warp: f32, dt: f32) -> (f32, f32) {
    let w = warp.clamp(-1.0, 1.0);
    if mode == 0 || w.abs() < 1e-4 {
        return (p, 1.0);
    }
    match mode {
        // 1: Bend — asymmetric phase bend (compresses / stretches halves)
        1 => {
            let pivot = (0.5 + 0.44 * w).clamp(0.06, 0.94);
            let wp = if p < pivot {
                0.5 * (p / pivot)
            } else {
                0.5 + 0.5 * ((p - pivot) / (1.0 - pivot))
            };
            (wp, 1.0)
        }
        // 2: Sync — hard oscillator sync ratio 1x..7x with symmetric bandlimited raised-cosine wrap
        2 => {
            let ratio = 1.0 + w.abs() * 6.0;
            let wp = (p * ratio).fract();
            let win_w = 0.06_f32.max(10.0 * dt).min(0.45);
            let win = if p > 1.0 - win_w {
                let u = ((1.0 - p) / win_w).clamp(0.0, 1.0);
                0.5 - 0.5 * (PI * u).cos()
            } else if p < win_w {
                let u = (p / win_w).clamp(0.0, 1.0);
                0.5 - 0.5 * (PI * u).cos()
            } else {
                1.0
            };
            (wp, win)
        }
        // 3: PWM — phase squash/stretch into half-cycle pulse width
        3 => {
            let scale = 1.0 + w.abs() * 5.0;
            let wp = if w >= 0.0 {
                (p * scale).min(1.0)
            } else {
                (1.0 - (1.0 - p) * scale).max(0.0)
            };
            (wp, 1.0)
        }
        // 4: Flip — full-cycle bipolar mirror (traverses 0..1 forward on [0, pivot)
        // and 1..0 backward on [pivot, 1): C0 continuous and zero-DC for every
        // zero-mean wavetable, eliminating full-wave rectification DC rail lock).
        4 => {
            let pivot = (0.5 + 0.42 * w).clamp(0.08, 0.92);
            let wp = if p < pivot {
                p / pivot
            } else {
                ((1.0 - p) / (1.0 - pivot)).clamp(0.0, 1.0)
            };
            (wp, 1.0)
        }
        // 5: Fold — C-infinity periodic integer-harmonic phase fold (zero cycle-wrap discontinuity)
        5 => {
            let depth = 1.0 + w.abs() * 2.5;
            let n0 = depth.floor();
            let frac = depth - n0;
            let s0 = (TAU * p * n0 - std::f32::consts::FRAC_PI_2).sin();
            let s1 = (TAU * p * (n0 + 1.0) - std::f32::consts::FRAC_PI_2).sin();
            let wp = 0.5 + 0.5 * (s0 + (s1 - s0) * frac);
            (wp, 1.0)
        }
        // 6: Quantize — PPG / C64 phase stairstep quantization
        _ => {
            let steps = (32.0 - 28.0 * w.abs()).clamp(4.0, 32.0);
            let wp = (p * steps).floor() / steps;
            (wp, 1.0)
        }
    }
}

pub struct WavetableOsc {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    freq_hz: f32,
    table_pos: f32,
    warp: f32,
    detune_cents: f32,
    spread: f32,
    pm_index: f32,
    level: f32,
    smooth: f32,
    phases: [f64; MAX_UNISON],
    custom_table: Option<Wavetable>,
    decimator2: Decimator2x,
    decimator4: Decimator4x,
    prev_pm: f32,
    last_os_factor: u8,
    dc_r: f32,
    dc_x: [f32; 2],
    dc_y: [f32; 2],
}

impl WavetableOsc {
    pub fn new(sample_rate: f32, initial: [f32; PARAM_COUNT]) -> Self {
        // Ensure shared built-in bank is ready off the audio thread during prepare()
        let _ = builtin_bank();
        let sr = sample_rate.max(1.0);
        let smooth = (1.0 - (-1.0 / (0.005 * sr)).exp()).clamp(1e-5, 1.0);
        // ~10 Hz 1-pole DC blocker for asymmetric warp/PM modes (prevents DC rail-locking downstream filters)
        let dc_r = (1.0 - TAU * 10.0 / sr).clamp(0.95, 0.9999);
        let mut target = DEFAULTS;
        for (i, &v) in initial.iter().enumerate() {
            let _ = set_value(&mut target, i as u32, v);
        }
        let mut osc = Self {
            sample_rate: sr,
            target,
            freq_hz: target[1],
            table_pos: target[2],
            warp: target[4],
            detune_cents: target[6],
            spread: target[7],
            pm_index: target[9],
            level: target[10],
            smooth,
            phases: [0.0; MAX_UNISON],
            custom_table: None,
            decimator2: Decimator2x::new(),
            decimator4: Decimator4x::new(),
            prev_pm: 0.0,
            last_os_factor: 1,
            dc_r,
            dc_x: [0.0; 2],
            dc_y: [0.0; 2],
        };
        osc.seed_phases();
        osc
    }

    fn seed_phases(&mut self) {
        let rand_amt = f64::from(self.target[8].clamp(0.0, 1.0));
        // Deterministic golden-ratio phase scatter so unison voices never flam together
        const PHI: f64 = 0.618_033_988_749_894_9;
        for (v, phase) in self.phases.iter_mut().enumerate() {
            *phase = if v == 0 {
                0.0
            } else {
                ((v as f64 * PHI) % 1.0) * rand_amt
            };
        }
    }

    /// Populate `table = 8` (`Custom`) from user-supplied single-cycle PCM frames.
    /// `meta`: optional `[frame_count, frame_size]`. If omitted, assumes 256-sample frames.
    /// Runs off the audio thread inside `receive_resource`.
    pub fn set_custom_wavetable(&mut self, meta: &[f32], data: &[f32]) -> bool {
        if data.len() < 8 {
            return false;
        }
        let (frame_count, frame_size) = if meta.len() >= 2 {
            let fc = (meta[0].round() as usize).clamp(1, MAX_CUSTOM_FRAMES);
            let fs = (meta[1].round() as usize).max(8);
            (fc, fs)
        } else {
            let fs = TABLE_SIZE.min(data.len());
            let fc = (data.len() / fs).clamp(1, MAX_CUSTOM_FRAMES);
            (fc, fs)
        };
        if data.len() < frame_count * frame_size {
            return false;
        }
        let mut frames = Vec::with_capacity(frame_count);
        for f in 0..frame_count {
            let start = f * frame_size;
            frames.push(MipFrame::from_pcm(&data[start..start + frame_size]));
        }
        self.custom_table = Some(Wavetable { frames });
        true
    }

    /// Export mip-0 single-cycle waveforms for the selected table (`slot == 0`)
    /// or explicit table index (`slot = 1..=9` -> table `0..=8`).
    /// `meta = [frame_count, TABLE_SIZE, table_index]`, zero heap allocation.
    pub fn export_wavetable(
        &self,
        slot: u32,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        let table_idx = if slot == 0 {
            (self.target[0].round() as usize).min(NUM_TABLES - 1)
        } else if (slot as usize) <= NUM_TABLES {
            (slot as usize) - 1
        } else {
            return None;
        };
        let bank = builtin_bank();
        let wt: &Wavetable = if table_idx == CUSTOM_TABLE_INDEX {
            self.custom_table.as_ref().unwrap_or(&bank.tables[0])
        } else {
            &bank.tables[table_idx.min(BUILTIN_TABLES - 1)]
        };
        let frame_count = wt.frames.len();
        let total = frame_count * TABLE_SIZE;
        if meta_out.is_empty() && data_out.is_empty() {
            return Some((3, total));
        }
        let meta = [frame_count as f32, TABLE_SIZE as f32, table_idx as f32];
        let meta_written = meta.len().min(meta_out.len());
        meta_out[..meta_written].copy_from_slice(&meta[..meta_written]);

        let start = offset as usize;
        if start >= total || data_out.is_empty() {
            return Some((meta_written, 0));
        }
        let count = (total - start).min(data_out.len());
        let mut written = 0usize;
        while written < count {
            let pos = start + written;
            let f_idx = pos / TABLE_SIZE;
            let s_idx = pos % TABLE_SIZE;
            let chunk = (TABLE_SIZE - s_idx).min(count - written);
            data_out[written..written + chunk]
                .copy_from_slice(&wt.frames[f_idx].mips[0][s_idx..s_idx + chunk]);
            written += chunk;
        }
        Some((meta_written, written))
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.freq_hz = self.target[1];
        self.table_pos = self.target[2];
        self.warp = self.target[4];
        self.detune_cents = self.target[6];
        self.spread = self.target[7];
        self.pm_index = self.target[9];
        self.level = self.target[10];
        self.decimator2.reset();
        self.decimator4.reset();
        self.prev_pm = 0.0;
        self.last_os_factor = 1;
        self.dc_x = [0.0; 2];
        self.dc_y = [0.0; 2];
        self.seed_phases();
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if (self.sample_rate - previous.sample_rate).abs() > 1.0 {
            return false;
        }
        self.phases = previous.phases;
        true
    }

    pub fn process_planar(&mut self, pm: Option<[&[f32]; 2]>, output: [&mut [f32]; 2]) {
        let frames = output[0].len().min(output[1].len());
        let [out_l, out_r] = output;

        let table_idx = (self.target[0].round() as usize).min(NUM_TABLES - 1);
        let warp_mode = (self.target[3].round() as usize).min(NUM_WARP_MODES - 1);
        let unison = (self.target[5].round() as usize).clamp(1, MAX_UNISON);

        let bank = builtin_bank();
        let wt: &Wavetable = if table_idx == CUSTOM_TABLE_INDEX {
            self.custom_table.as_ref().unwrap_or(&bank.tables[0])
        } else {
            &bank.tables[table_idx.min(BUILTIN_TABLES - 1)]
        };

        let inv_sr = 1.0 / f64::from(self.sample_rate);
        let inv_tau = 1.0 / TAU;
        let voice_norm = 1.0 / (unison as f32).sqrt();

        // Precompute per-voice detune ratios and stereo pan gains ONCE per block
        // (eliminating powf/cos/sin/log2 from the inner per-sample loop).
        let mut voice_ratio = [1.0f32; MAX_UNISON];
        let mut voice_pan_l = [1.0f32; MAX_UNISON];
        let mut voice_pan_r = [1.0f32; MAX_UNISON];
        let block_smooth = (1.0 - (1.0 - self.smooth).powi(frames.min(128) as i32)).min(1.0);
        self.detune_cents += (self.target[6] - self.detune_cents) * block_smooth;
        self.spread += (self.target[7] - self.spread) * block_smooth;
        let det = self.detune_cents;
        let spr = self.spread;
        if unison > 1 {
            let denom = (unison - 1) as f32;
            for v in 0..unison {
                let norm_v = (2.0 * v as f32 / denom) - 1.0;
                voice_ratio[v] = if det < 1e-4 {
                    1.0
                } else {
                    2.0f32.powf((norm_v * det) / 1200.0)
                };
                let pan = norm_v * spr;
                let ang = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
                voice_pan_l[v] = ang.cos() * std::f32::consts::SQRT_2;
                voice_pan_r[v] = ang.sin() * std::f32::consts::SQRT_2;
            }
        }

        let max_vf = self.sample_rate * 0.45;
        // Zero-cost silent oscillator fast path: when muted (`level == 0`), skip
        // 4x oversampling and mipmap interpolation while keeping smoothers and
        // phases advancing coherently so unmuting stays click-free.
        if self.level <= 1e-6 && self.target[10] <= 1e-6 {
            self.level = 0.0;
            self.freq_hz += (self.target[1] - self.freq_hz) * block_smooth;
            self.table_pos += (self.target[2] - self.table_pos) * block_smooth;
            self.warp += (self.target[4] - self.warp) * block_smooth;
            self.pm_index += (self.target[9] - self.pm_index) * block_smooth;
            let base_f = self.freq_hz;
            let dt_block = frames as f64 * inv_sr;
            for (phase, &ratio) in self.phases.iter_mut().zip(voice_ratio.iter()).take(unison) {
                let vf = (base_f * ratio).clamp(10.0, max_vf);
                *phase = manifold_node::dsp_math::wrap_unit_f64(*phase + f64::from(vf) * dt_block);
            }
            if self.last_os_factor != 1 {
                self.decimator2.reset();
                self.decimator4.reset();
                self.last_os_factor = 1;
                self.dc_x = [0.0; 2];
                self.dc_y = [0.0; 2];
            }
            self.prev_pm = 0.0;
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            return;
        }
        let warp_active = warp_mode != 0 && (self.warp.abs() > 1e-4 || self.target[4].abs() > 1e-4);
        let pm_active = pm.is_some() && (self.pm_index > 1e-4 || self.target[9] > 1e-4);
        // Reserve 4x OS for discontinuous warps (Sync, Quantize) and strong audio-rate PM;
        // smooth continuous warps (Bend, PWM, Flip, Fold) and mild PM run cleanly at 2x OS
        // (half the inner-loop cost and single-stage half-band decimation).
        let os_factor: u8 = if (warp_active && matches!(warp_mode, 2 | 6))
            || (pm_active && (self.pm_index > 0.25 || self.target[9] > 0.25))
        {
            4
        } else if warp_active || pm_active {
            2
        } else {
            1
        };
        if os_factor != self.last_os_factor {
            self.decimator2.reset();
            self.decimator4.reset();
            self.dc_x = [0.0; 2];
            self.dc_y = [0.0; 2];
            self.last_os_factor = os_factor;
        }
        let eval_sr = self.sample_rate * f32::from(os_factor);
        let inv_eval_sr = inv_sr / f64::from(os_factor);
        let table_over_sr = TABLE_SIZE as f32 / eval_sr;
        let frame_count = wt.frames.len();
        let mut voice_m0 = [0usize; MAX_UNISON];
        let mut voice_m1 = [0usize; MAX_UNISON];
        let mut voice_mfrac = [0.0f32; MAX_UNISON];
        let mut voice_inc = [0.0f64; MAX_UNISON];
        let mut voice_dt = [0.0f32; MAX_UNISON];
        let mut last_mip_key = -1.0f32;
        let mut last_freq_key = -1.0f32;

        for i in 0..frames {
            self.freq_hz += (self.target[1] - self.freq_hz) * self.smooth;
            self.table_pos += (self.target[2] - self.table_pos) * self.smooth;
            self.warp += (self.target[4] - self.warp) * self.smooth;
            self.pm_index += (self.target[9] - self.pm_index) * self.smooth;
            self.level += (self.target[10] - self.level) * self.smooth;

            let base_f = self.freq_hz;
            // Recompute per-voice phase increments only when frequency moves meaningfully.
            if (base_f - last_freq_key).abs() > base_f * 1e-5 {
                last_freq_key = base_f;
                for v in 0..unison {
                    let vf = (base_f * voice_ratio[v]).clamp(10.0, max_vf);
                    let inc = f64::from(vf) * inv_eval_sr;
                    voice_inc[v] = inc;
                    voice_dt[v] = inc as f32;
                }
            }

            // Account for phase-warp peak slope so warped partials select bandlimited mipmaps
            // below the evaluation Nyquist (decimator strips above passband by ~110 dB).
            let warp_stretch = match warp_mode {
                1 => 1.0 / (1.0 - 0.88 * self.warp.abs()).max(0.12),
                2 => 1.45 * (1.0 + self.warp.abs() * 6.0),
                3 => 1.0 + self.warp.abs() * 5.0,
                4 => {
                    let pivot = (0.5 + 0.42 * self.warp).clamp(0.08, 0.92);
                    1.0 / pivot.min(1.0 - pivot)
                }
                5 => PI * ((1.0 + self.warp.abs() * 2.5).floor() + 1.0),
                _ => 1.0,
            };
            let mip_key = base_f * warp_stretch;
            if (mip_key - last_mip_key).abs() > mip_key * 0.01 {
                last_mip_key = mip_key;
                for v in 0..unison {
                    let vf = (base_f * voice_ratio[v]).clamp(10.0, max_vf);
                    let cycles_per_table = (vf * warp_stretch) * table_over_sr;
                    let mip_f = (cycles_per_table * 2.0)
                        .max(1.0)
                        .log2()
                        .clamp(0.0, (NUM_MIPS - 1) as f32);
                    let m0 = (mip_f.floor() as usize).min(NUM_MIPS - 1);
                    let mfrac = (mip_f - m0 as f32).clamp(0.0, 1.0);
                    let m1 = if mfrac < 0.02 {
                        m0
                    } else {
                        (m0 + 1).min(NUM_MIPS - 1)
                    };
                    voice_m0[v] = m0;
                    voice_m1[v] = m1;
                    voice_mfrac[v] = mfrac;
                }
            }

            // Hoist wavetable frame indices once per sample (outside unison & oversample loops).
            let (f0, f1, ffrac) = if frame_count <= 1 {
                (0, 0, 0.0)
            } else {
                let pos = self.table_pos.clamp(0.0, 1.0) * (frame_count - 1) as f32;
                let a = (pos.floor() as usize).min(frame_count - 1);
                let frac = pos - a as f32;
                let b = if frac < 0.005 {
                    a
                } else {
                    (a + 1).min(frame_count - 1)
                };
                (a, b, frac)
            };

            let (pm_l, pm_r) = match pm {
                Some([a, b]) => (
                    a.get(i).copied().unwrap_or(0.0),
                    b.get(i).copied().unwrap_or(0.0),
                ),
                None => (0.0, 0.0),
            };
            let pm_mono = 0.5 * (pm_l + pm_r) * self.pm_index * inv_tau;
            let gain = voice_norm * self.level;

            match os_factor {
                1 => {
                    let mut acc_l = 0.0f32;
                    let mut acc_r = 0.0f32;
                    if frame_count == 0 {
                        for v in 0..unison {
                            let sample = (TAU * self.phases[v] as f32).sin();
                            acc_l += sample * voice_pan_l[v];
                            acc_r += sample * voice_pan_r[v];
                            let mut ph = self.phases[v] + voice_inc[v];
                            if ph >= 1.0 {
                                ph -= 1.0;
                            }
                            self.phases[v] = ph;
                        }
                    } else {
                        for v in 0..unison {
                            let sample = wt.sample_precomputed(
                                self.phases[v] as f32,
                                (f0, f1, ffrac),
                                (voice_m0[v], voice_m1[v], voice_mfrac[v]),
                            );
                            acc_l += sample * voice_pan_l[v];
                            acc_r += sample * voice_pan_r[v];
                            let mut ph = self.phases[v] + voice_inc[v];
                            if ph >= 1.0 {
                                ph -= 1.0;
                            }
                            self.phases[v] = ph;
                        }
                    }
                    self.prev_pm = pm_mono;
                    out_l[i] = acc_l * gain;
                    out_r[i] = acc_r * gain;
                }
                2 => {
                    let pm_start = self.prev_pm;
                    let pm_delta = pm_mono - pm_start;
                    self.prev_pm = pm_mono;
                    let mut sub = [[0.0f32; 2]; 2];
                    for (step, slot) in sub.iter_mut().enumerate() {
                        let pm_sub = pm_start + pm_delta * ((step + 1) as f32 * 0.5);
                        let mut acc_l = 0.0f32;
                        let mut acc_r = 0.0f32;
                        for v in 0..unison {
                            let raw_p = if pm_active {
                                manifold_node::dsp_math::wrap_unit_f32(
                                    self.phases[v] as f32 + pm_sub,
                                )
                            } else {
                                self.phases[v] as f32
                            };
                            let (wp, win) = apply_warp(warp_mode, raw_p, self.warp, voice_dt[v]);
                            let sample = wt.sample_precomputed(
                                wp,
                                (f0, f1, ffrac),
                                (voice_m0[v], voice_m1[v], voice_mfrac[v]),
                            ) * win;
                            acc_l += sample * voice_pan_l[v];
                            acc_r += sample * voice_pan_r[v];
                            let mut ph = self.phases[v] + voice_inc[v];
                            if ph >= 1.0 {
                                ph -= 1.0;
                            }
                            self.phases[v] = ph;
                        }
                        *slot = [acc_l * gain, acc_r * gain];
                    }
                    let [dl, dr] = self.decimator2.process(sub);
                    let yl = dl - self.dc_x[0] + self.dc_r * self.dc_y[0];
                    let yr = dr - self.dc_x[1] + self.dc_r * self.dc_y[1];
                    self.dc_x = [dl, dr];
                    self.dc_y = [yl, yr];
                    out_l[i] = yl;
                    out_r[i] = yr;
                }
                _ => {
                    let pm_start = self.prev_pm;
                    let pm_delta = pm_mono - pm_start;
                    self.prev_pm = pm_mono;
                    let mut sub = [[0.0f32; 2]; 4];
                    for (step, slot) in sub.iter_mut().enumerate() {
                        let pm_sub = pm_start + pm_delta * ((step + 1) as f32 * 0.25);
                        let mut acc_l = 0.0f32;
                        let mut acc_r = 0.0f32;
                        for v in 0..unison {
                            let raw_p = if pm_active {
                                manifold_node::dsp_math::wrap_unit_f32(
                                    self.phases[v] as f32 + pm_sub,
                                )
                            } else {
                                self.phases[v] as f32
                            };
                            let (wp, win) = apply_warp(warp_mode, raw_p, self.warp, voice_dt[v]);
                            let sample = wt.sample_precomputed(
                                wp,
                                (f0, f1, ffrac),
                                (voice_m0[v], voice_m1[v], voice_mfrac[v]),
                            ) * win;
                            acc_l += sample * voice_pan_l[v];
                            acc_r += sample * voice_pan_r[v];
                            let mut ph = self.phases[v] + voice_inc[v];
                            if ph >= 1.0 {
                                ph -= 1.0;
                            }
                            self.phases[v] = ph;
                        }
                        *slot = [acc_l * gain, acc_r * gain];
                    }
                    let [dl, dr] = self.decimator4.process(sub);
                    let yl = dl - self.dc_x[0] + self.dc_r * self.dc_y[0];
                    let yr = dr - self.dc_x[1] + self.dc_r * self.dc_y[1];
                    self.dc_x = [dl, dr];
                    self.dc_y = [yl, yr];
                    out_l[i] = yl;
                    out_r[i] = yr;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dft_mag(buf: &[f32], freq_hz: f32, sr: f32) -> f32 {
        let n = buf.len();
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (k, &s) in buf.iter().enumerate() {
            let w = 0.5 * (1.0 - (2.0 * std::f64::consts::PI * k as f64 / n as f64).cos());
            let ang = 2.0 * std::f64::consts::PI * f64::from(freq_hz) * k as f64 / f64::from(sr);
            re += f64::from(s) * w * ang.cos();
            im -= f64::from(s) * w * ang.sin();
        }
        (re * re + im * im).sqrt() as f32
    }

    #[test]
    fn octave_mipmaps_prevent_aliasing_at_high_pitch_and_morph_cleanly() {
        let sr = 48_000.0;
        let n = 4096;
        // Sawtooth position (tablePos = 0.5 in BasicShapes) at 4186 Hz (C8!)
        let mut init = DEFAULTS;
        init[0] = 0.0; // BasicShapes
        init[1] = 4186.0;
        init[2] = 0.5; // Saw
        init[10] = 1.0;
        let mut osc = WavetableOsc::new(sr, init);
        let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
        osc.process_planar(None, [&mut l, &mut r]);
        let slice = &l[1024..];
        let fund = dft_mag(slice, 4186.0, sr);
        // An un-bandlimited saw at 4186 Hz folds its 6th harmonic (25116 Hz) to 22884 Hz
        // and its 7th harmonic (29302 Hz) to 18698 Hz. Mipmapping must keep those tiny.
        let alias_7th = dft_mag(slice, 18_698.0, sr);
        let alias_db = 20.0 * (alias_7th.max(1e-9) / fund.max(1e-9)).log10();
        assert!(
            alias_db < -60.0,
            "Octave-mipmapped C8 saw must have <-60 dB alias at 18.7 kHz: got {alias_db:.1} dB"
        );
    }

    #[test]
    fn custom_wavetable_upload_unison_and_warp_modes_work() {
        let sr = 48_000.0;
        let n = 2048;
        // Build a 2-frame custom wavetable: frame 0 = pure fundamental, frame 1 = 3rd harmonic
        let mut data = Vec::with_capacity(512);
        for i in 0..256 {
            let p = i as f32 / 256.0;
            data.push((TAU * p).sin());
        }
        for i in 0..256 {
            let p = i as f32 / 256.0;
            data.push((TAU * 3.0 * p).sin());
        }

        let mut init = DEFAULTS;
        init[0] = CUSTOM_TABLE_INDEX as f32;
        init[1] = 220.0;
        init[2] = 1.0; // frame 1 (660 Hz 3rd harmonic)
        init[10] = 1.0;
        let mut osc = WavetableOsc::new(sr, init);
        assert!(osc.set_custom_wavetable(&[2.0, 256.0], &data));
        let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
        osc.process_planar(None, [&mut l, &mut r]);
        let h1 = dft_mag(&l[512..], 220.0, sr);
        let h3 = dft_mag(&l[512..], 660.0, sr);
        assert!(
            h3 > h1 * 20.0,
            "Custom wavetable frame 1 must emit 660 Hz 3rd harmonic: h1={h1}, h3={h3}"
        );

        // Stereo unison creates distinct L/R width
        let mut uni_init = DEFAULTS;
        uni_init[0] = 5.0; // HyperSaw
        uni_init[2] = 0.6;
        uni_init[5] = 5.0; // 5-voice unison
        uni_init[6] = 28.0; // 28 cents detune
        uni_init[7] = 1.0; // full spread
        let mut uni = WavetableOsc::new(sr, uni_init);
        let (mut ul, mut ur) = (vec![0.0f32; n], vec![0.0f32; n]);
        uni.process_planar(None, [&mut ul, &mut ur]);
        let diff_rms = (ul
            .iter()
            .zip(ur.iter())
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f32>()
            / n as f32)
            .sqrt();
        assert!(
            diff_rms > 0.15,
            "5-voice stereo unison must create wide L/R field: diff_rms={diff_rms}"
        );

        // All 7 warp modes stay finite, audible, and DC-free across HollowGlass & BasicShapes
        for table in [0.0f32, 6.0f32] {
            for mode in 0..NUM_WARP_MODES {
                let mut wi = DEFAULTS;
                wi[0] = table;
                wi[2] = 0.5;
                wi[3] = mode as f32;
                wi[4] = 0.4;
                let mut wosc = WavetableOsc::new(sr, wi);
                let (mut wl, mut wr) = (vec![0.0f32; 8192], vec![0.0f32; 8192]);
                wosc.process_planar(None, [&mut wl, &mut wr]);
                let tail = &wl[4096..];
                let mean = tail.iter().copied().sum::<f32>() / tail.len() as f32;
                let rms = (tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32).sqrt();
                assert!(
                    rms > 0.1 && wl.iter().all(|s| s.is_finite()),
                    "Table {table} warp mode {mode} failed: rms={rms}"
                );
                assert!(
                    mean.abs() < 0.02,
                    "Table {table} warp mode {mode} leaked DC: mean={mean}"
                );
            }
        }

        // Built-in & custom wavetable export_wavetable readback works chunked
        let (ml, dl) = uni.export_wavetable(0, 0, &mut [], &mut []).unwrap();
        assert_eq!(ml, 3);
        assert_eq!(dl, BUILTIN_FRAMES * TABLE_SIZE);
        let mut meta = [0.0f32; 3];
        let mut chunk = vec![0.0f32; TABLE_SIZE];
        let (mw, dw) = uni.export_wavetable(0, 0, &mut meta, &mut chunk).unwrap();
        assert_eq!((mw, dw), (3, TABLE_SIZE));
        assert_eq!(meta[0] as usize, BUILTIN_FRAMES);
        assert_eq!(meta[1] as usize, TABLE_SIZE);
        assert!(chunk.iter().any(|&v| v.abs() > 0.5));
        let (cml, cdl) = osc.export_wavetable(0, 0, &mut [], &mut []).unwrap();
        assert_eq!((cml, cdl), (3, 2 * TABLE_SIZE));

        // Silent level fast path outputs exact zeros and advances phase
        let mut muted_init = DEFAULTS;
        muted_init[3] = 2.0; // Sync warp
        muted_init[4] = 0.8;
        muted_init[5] = 8.0; // 8-voice unison
        muted_init[10] = 0.0; // Muted
        let mut muted = WavetableOsc::new(sr, muted_init);
        let p0 = muted.phases[0];
        let (mut ml_buf, mut mr_buf) = (vec![1.0f32; 256], vec![1.0f32; 256]);
        muted.process_planar(None, [&mut ml_buf, &mut mr_buf]);
        assert!(ml_buf.iter().all(|&s| s == 0.0) && mr_buf.iter().all(|&s| s == 0.0));
        assert!((muted.phases[0] - p0).abs() > 1e-3);
    }
}
