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
//! - 11 phase & amplitude warp modes (`None`, `Bend`, `Sync`, `PWM`,
//!   `Flip`, `Fold`, `Quantize`, `Asym`, `Mirror`, `AM`, `Squeeze`) with continuous `warp` (`-1..1`).
//! - 12 real-time block-rate spectral morphing modes (`None`, `Vocode`, `FormantScale`,
//!   `HarmonicStretch`, `InharmonicStretch`, `Smear`, `RandomAmp`, `LowPass`, `HighPass`,
//!   `PhaseDisperse`, `Shepard`, `TimeSkew`) with stereo-modulatable `spectralAmount` (`-1..1`).
//! - Up to 16-voice stereo unison (`unison`, `detuneCents`, `spread`, `phaseRand`,
//!   `unisonBlend`, `unisonStack`: `Linear`, `Super`, `Exp`, `Octave`, `Fifth`, `Inv`, `Random`),
//!   plus deterministic initial `phaseOffset` (`0..1`).
//! - Audio-rate linear phase modulation (`pm` input port 0, `pmIndex`) or audio-rate
//!   AM/ring modulation when `warpMode == AM`.
//! - Zero heap allocations in `process`.

use manifold_node::simd::Simd4;
use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

pub const PARAM_COUNT: usize = 16;
pub const TABLE_SIZE: usize = 1024;
pub const TABLE_MASK: usize = TABLE_SIZE - 1;
pub const NUM_MIPS: usize = 10;
pub const BUILTIN_FRAMES: usize = 8;
pub const BUILTIN_TABLES: usize = 8;
pub const CUSTOM_TABLE_INDEX: usize = 8;
pub const NUM_TABLES: usize = 9;
pub const NUM_WARP_MODES: usize = 11;
pub const NUM_SPECTRAL_MODES: usize = 12;
pub const NUM_UNISON_STACK_MODES: usize = 7;
pub const MAX_UNISON: usize = 16;
pub const MAX_CUSTOM_FRAMES: usize = 256;
const WARP_MODE_AM: usize = 9;

pub const DEFAULTS: [f32; PARAM_COUNT] = [
    0.0,   // 0: table (0..7 built-ins, 8=Custom)
    220.0, // 1: freqHz (15..20000)
    0.0,   // 2: tablePos (0..1 continuous morph across frames)
    0.0, // 3: warpMode (0=None, 1=Bend, 2=Sync, 3=PWM, 4=Flip, 5=Fold, 6=Quantize, 7=Asym, 8=Mirror, 9=AM, 10=Squeeze)
    0.0, // 4: warp (-1..1)
    1.0, // 5: unison (1..16 voices)
    15.0, // 6: detuneCents (0..100)
    0.75, // 7: spread (0..1 stereo pan spread)
    0.25, // 8: phaseRand (0..1 initial phase scatter)
    0.0, // 9: pmIndex (0..8 rad audio-rate PM)
    0.8, // 10: level (0..2)
    0.75, // 11: unisonBlend (0..1 center vs outer voice gain balance)
    0.0, // 12: unisonStack (0=Linear, 1=Super, 2=Exp, 3=Octave, 4=Fifth, 5=Inv, 6=Random)
    0.0, // 13: phaseOffset (0..1 deterministic initial cycle phase offset)
    0.0, // 14: spectralMode (0=None, 1..=11 spectral frame morphing modes)
    0.0, // 15: spectralAmount (-1..1 stereo-modulatable spectral morph amount)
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
        2 | 7 | 8 | 11 | 13 => value.clamp(0.0, 1.0),
        3 => value.round().clamp(0.0, (NUM_WARP_MODES - 1) as f32),
        4 | 15 => value.clamp(-1.0, 1.0),
        5 => value.round().clamp(1.0, MAX_UNISON as f32),
        6 => value.clamp(0.0, 100.0),
        9 => value.clamp(0.0, 8.0),
        10 => value.clamp(0.0, 2.0),
        12 => value
            .round()
            .clamp(0.0, (NUM_UNISON_STACK_MODES - 1) as f32),
        14 => value.round().clamp(0.0, (NUM_SPECTRAL_MODES - 1) as f32),
        _ => return false,
    };
    true
}

/// In-place radix-2 Cooley-Tukey FFT/IFFT for any power-of-two complex buffer.
fn fft_radix2(re: &mut [f32], im: &mut [f32], inverse: bool) {
    let n = re.len();
    debug_assert_eq!(n, im.len());
    debug_assert!(n >= 2 && n.is_power_of_two());
    // Bit-reversal permutation
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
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
    while len <= n {
        let half = len >> 1;
        let ang = sign * TAU / len as f32;
        let wlen_re = ang.cos();
        let wlen_im = ang.sin();
        let mut start = 0usize;
        while start < n {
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
        let scale = 1.0 / n as f32;
        for i in 0..n {
            re[i] *= scale;
            im[i] *= scale;
        }
    }
}

/// Precomputed tables for a packed `TABLE_SIZE / 2`-point complex IFFT that
/// synthesizes a `TABLE_SIZE`-sample real waveform directly from its positive-
/// frequency spectrum with zero runtime `sin`/`cos` calls and zero allocations.
struct RealIfftPlan {
    bitrev: [u16; TABLE_SIZE / 2],
    tw_re: [f32; TABLE_SIZE / 2],
    tw_im: [f32; TABLE_SIZE / 2],
    unpack_cos: [f32; TABLE_SIZE / 2],
    unpack_sin: [f32; TABLE_SIZE / 2],
}

fn real_ifft_plan() -> &'static RealIfftPlan {
    static PLAN: OnceLock<RealIfftPlan> = OnceLock::new();
    PLAN.get_or_init(|| {
        const HALF: usize = TABLE_SIZE / 2;
        let bits = HALF.trailing_zeros();
        let mut bitrev = [0u16; HALF];
        for (i, slot) in bitrev.iter_mut().enumerate() {
            *slot = (i.reverse_bits() >> (usize::BITS - bits)) as u16;
        }
        let mut tw_re = [0.0f32; HALF];
        let mut tw_im = [0.0f32; HALF];
        let mut half_stage = 1usize;
        while half_stage < HALF {
            let len = half_stage << 1;
            let step = std::f64::consts::TAU / len as f64;
            for k in 0..half_stage {
                let ang = step * k as f64;
                tw_re[half_stage + k] = ang.cos() as f32;
                tw_im[half_stage + k] = ang.sin() as f32;
            }
            half_stage <<= 1;
        }
        let mut unpack_cos = [0.0f32; HALF];
        let mut unpack_sin = [0.0f32; HALF];
        let n_step = std::f64::consts::TAU / TABLE_SIZE as f64;
        for k in 0..HALF {
            let ang = n_step * k as f64;
            unpack_cos[k] = ang.cos() as f32;
            unpack_sin[k] = ang.sin() as f32;
        }
        RealIfftPlan {
            bitrev,
            tw_re,
            tw_im,
            unpack_cos,
            unpack_sin,
        }
    })
}

/// Synthesize a real `TABLE_SIZE`-sample waveform from Hermitian-symmetric
/// positive-frequency bins `spec_re[1..TABLE_SIZE/2]`, `spec_im[1..TABLE_SIZE/2]`
/// (DC = 0, Nyquist = 0) using a packed `TABLE_SIZE / 2`-pt complex IFFT.
/// Returns the peak absolute value of `out`. Zero heap allocations.
fn real_ifft_1024(
    spec_re: &[f32; TABLE_SIZE / 2],
    spec_im: &[f32; TABLE_SIZE / 2],
    z_re: &mut [f32; TABLE_SIZE / 2],
    z_im: &mut [f32; TABLE_SIZE / 2],
    out: &mut [f32],
) -> f32 {
    debug_assert!(out.len() >= TABLE_SIZE);
    const HALF: usize = TABLE_SIZE / 2;
    let plan = real_ifft_plan();
    z_re[0] = 0.0;
    z_im[0] = 0.0;
    for k in 1..HALF {
        let ar = spec_re[k];
        let ai = spec_im[k];
        let br = spec_re[HALF - k];
        let bi = -spec_im[HALF - k];
        let er = 0.5 * (ar + br);
        let ei = 0.5 * (ai + bi);
        let dr = 0.5 * (ar - br);
        let di = 0.5 * (ai - bi);
        let c = plan.unpack_cos[k];
        let s = plan.unpack_sin[k];
        let or = dr * c - di * s;
        let oi = dr * s + di * c;
        let j = plan.bitrev[k] as usize;
        z_re[j] = er - oi;
        z_im[j] = ei + or;
    }

    let mut half_stage = 1usize;
    while half_stage < HALF {
        let len = half_stage << 1;
        let tw_r = &plan.tw_re[half_stage..len];
        let tw_i = &plan.tw_im[half_stage..len];
        let mut start = 0usize;
        while start < HALF {
            for k in 0..half_stage {
                let w_re = tw_r[k];
                let w_im = tw_i[k];
                let a = start + k;
                let b = a + half_stage;
                let u_re = z_re[a];
                let u_im = z_im[a];
                let b_re = z_re[b];
                let b_im = z_im[b];
                let v_re = b_re * w_re - b_im * w_im;
                let v_im = b_re * w_im + b_im * w_re;
                z_re[a] = u_re + v_re;
                z_im[a] = u_im + v_im;
                z_re[b] = u_re - v_re;
                z_im[b] = u_im - v_im;
            }
            start += len;
        }
        half_stage = len;
    }

    let inv_half = 1.0 / HALF as f32;
    let mut peak = 0.0f32;
    for m in 0..HALF {
        let e = z_re[m] * inv_half;
        let o = z_im[m] * inv_half;
        out[2 * m] = e;
        out[2 * m + 1] = o;
        peak = peak.max(e.abs().max(o.abs()));
    }
    peak
}

/// Exact group delay (in base-rate samples) of the active oversampling decimator.
#[inline]
fn os_delay_base(os_factor: u8) -> f64 {
    match os_factor {
        1 => 0.0,
        // Decimator2x: STAGE1_SIDE = 15 -> centre = 29 samples at 2x = 14.5 base samples.
        2 => 14.5,
        // Decimator4x: down2 centre = 13 at 4x + down1 centre = 29 at 2x (58 at 4x) = 71 / 4.
        _ => 17.75,
    }
}

const DECIM_STAGE1_SIDE: usize = 15;
const DECIM_STAGE1_ECO_SIDE: usize = 8;
const DECIM_STAGE2_SIDE: usize = 7;
const DECIM_ATTENUATION_DB: f64 = 110.0;
const DECIM_ECO_ATTENUATION_DB: f64 = 72.0;
/// Exact integer host-rate latency of `OscDecimator2x` (`29 / 2 = 14.5` -> 15 samples).
const DECIM2_LATENCY: usize = DECIM_STAGE1_SIDE;
/// Exact integer host-rate latency of `OscDecimator4x` (`(58 + 13) / 4 = 17.75` -> 18 samples).
const DECIM4_LATENCY: usize =
    (2 * (2 * DECIM_STAGE1_SIDE - 1) + (2 * DECIM_STAGE2_SIDE - 1)).div_ceil(4);
/// Crossfade duration (in host-rate samples) when effective unison voice count changes mid-note.
const UNISON_XFADE_SAMPLES: usize = 96;

fn decim_bessel_i0(x: f64) -> f64 {
    let quarter_x_squared = 0.25 * x * x;
    let mut term = 1.0;
    let mut sum = 1.0;
    for k in 1..64 {
        term *= quarter_x_squared / (k * k) as f64;
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

fn design_halfband_taps<const SIDE: usize>(attenuation_db: f64) -> [f32; SIDE] {
    let centre = (2 * SIDE - 1) as f64;
    let beta = 0.1102 * (attenuation_db - 8.7);
    let window_norm = decim_bessel_i0(beta);
    let mut raw = [0.0f64; SIDE];
    for (j, tap) in raw.iter_mut().enumerate() {
        let offset = (2 * j + 1) as f64;
        let sign = if j % 2 == 0 { 1.0 } else { -1.0 };
        let ideal = sign / (std::f64::consts::PI * offset);
        let ratio = offset / centre;
        let window = decim_bessel_i0(beta * (1.0 - ratio * ratio).max(0.0).sqrt()) / window_norm;
        *tap = ideal * window;
    }
    let side_sum: f64 = raw.iter().sum();
    let scale = 0.25 / side_sum;
    let mut taps = [0.0f32; SIDE];
    for (out, value) in taps.iter_mut().zip(raw.iter()) {
        *out = (value * scale) as f32;
    }
    taps
}

struct DecimTaps {
    stage1: [f32; DECIM_STAGE1_SIDE],
    stage1_eco: [f32; DECIM_STAGE1_ECO_SIDE],
    stage2: [f32; DECIM_STAGE2_SIDE],
}

fn decim_taps() -> &'static DecimTaps {
    static TAPS: OnceLock<DecimTaps> = OnceLock::new();
    TAPS.get_or_init(|| DecimTaps {
        stage1: design_halfband_taps::<DECIM_STAGE1_SIDE>(DECIM_ATTENUATION_DB),
        stage1_eco: design_halfband_taps::<DECIM_STAGE1_ECO_SIDE>(DECIM_ECO_ATTENUATION_DB),
        stage2: design_halfband_taps::<DECIM_STAGE2_SIDE>(DECIM_ATTENUATION_DB),
    })
}

/// Fixed-length newest-first ring stored twice so every window is a contiguous slice.
#[derive(Clone, Copy)]
struct FixedHistory<const LEN: usize, const DOUBLE: usize> {
    pos: usize,
    samples: [f32; DOUBLE],
}

impl<const LEN: usize, const DOUBLE: usize> FixedHistory<LEN, DOUBLE> {
    const fn new() -> Self {
        Self {
            pos: 0,
            samples: [0.0; DOUBLE],
        }
    }

    fn reset(&mut self) {
        self.pos = 0;
        self.samples = [0.0; DOUBLE];
    }

    #[inline(always)]
    fn push(&mut self, value: f32) {
        self.pos = if self.pos == 0 { LEN - 1 } else { self.pos - 1 };
        self.samples[self.pos] = value;
        self.samples[self.pos + LEN] = value;
    }

    #[inline(always)]
    fn window(&self) -> &[f32] {
        &self.samples[self.pos..self.pos + LEN]
    }
}

/// Fully unrolled 15-tap symmetric half-band dot product (3× Simd4 + 3 scalar tail).
#[inline(always)]
fn symmetric_sum_15(taps: &[f32; DECIM_STAGE1_SIDE], h: &[f32]) -> f32 {
    let t0 = Simd4::load_slice(&taps[0..]);
    let t1 = Simd4::load_slice(&taps[4..]);
    let t2 = Simd4::load_slice(&taps[8..]);
    let l0 = Simd4::load_slice_rev(&h[11..]);
    let r0 = Simd4::load_slice(&h[15..]);
    let l1 = Simd4::load_slice_rev(&h[7..]);
    let r1 = Simd4::load_slice(&h[19..]);
    let l2 = Simd4::load_slice_rev(&h[3..]);
    let r2 = Simd4::load_slice(&h[23..]);
    let acc = t2.mul_add(l2 + r2, t1.mul_add(l1 + r1, t0 * (l0 + r0)));
    acc.hsum() + taps[12] * (h[2] + h[27]) + taps[13] * (h[1] + h[28]) + taps[14] * (h[0] + h[29])
}

/// Fully unrolled 8-tap symmetric half-band dot product (2× Simd4, zero scalar tail)
/// centered on the exact same `h[14], h[15]` pair as [`symmetric_sum_15`] so group delay
/// (`14.5` base samples) and PDC latency (`15` at 2×, `18` at 4×) remain 100% invariant in Eco.
#[inline(always)]
fn symmetric_sum_8(taps: &[f32; DECIM_STAGE1_ECO_SIDE], h: &[f32]) -> f32 {
    let t0 = Simd4::load_slice(&taps[0..]);
    let t1 = Simd4::load_slice(&taps[4..]);
    let l0 = Simd4::load_slice_rev(&h[11..]);
    let r0 = Simd4::load_slice(&h[15..]);
    let l1 = Simd4::load_slice_rev(&h[7..]);
    let r1 = Simd4::load_slice(&h[19..]);
    t1.mul_add(l1 + r1, t0 * (l0 + r0)).hsum()
}

/// Fully unrolled 7-tap symmetric half-band dot product (1× Simd4 + 3 scalar tail).
#[inline(always)]
fn symmetric_sum_7(taps: &[f32; DECIM_STAGE2_SIDE], h: &[f32]) -> f32 {
    let t0 = Simd4::load_slice(&taps[0..]);
    let l0 = Simd4::load_slice_rev(&h[3..]);
    let r0 = Simd4::load_slice(&h[7..]);
    (t0 * (l0 + r0)).hsum()
        + taps[4] * (h[2] + h[11])
        + taps[5] * (h[1] + h[12])
        + taps[6] * (h[0] + h[13])
}

/// Single-stage 59-tap Kaiser half-band 2x decimator supporting both stereo
/// and true single-channel evaluation (zero wasted FIR work in stereo-split mode).
#[derive(Clone)]
struct OscDecimator2x {
    even: [FixedHistory<30, 60>; 2],
    odd: [FixedHistory<15, 30>; 2],
}

impl OscDecimator2x {
    const fn latency_samples() -> usize {
        DECIM2_LATENCY
    }

    fn new() -> Self {
        let _ = decim_taps();
        Self {
            even: [FixedHistory::new(); 2],
            odd: [FixedHistory::new(); 2],
        }
    }

    fn reset(&mut self) {
        self.even[0].reset();
        self.even[1].reset();
        self.odd[0].reset();
        self.odd[1].reset();
    }

    fn copy_channel_from(&mut self, ch: usize, other: &Self) {
        let ch = ch & 1;
        self.even[ch] = other.even[ch];
        self.odd[ch] = other.odd[ch];
    }

    #[inline(always)]
    fn process_channel(&mut self, ch: usize, s0: f32, s1: f32) -> f32 {
        let taps = &decim_taps().stage1;
        let ch = ch & 1;
        self.even[ch].push(s0);
        let centre = self.odd[ch].window()[DECIM_STAGE1_SIDE - 1];
        let out = 0.5 * centre + symmetric_sum_15(taps, self.even[ch].window());
        self.odd[ch].push(s1);
        out
    }

    #[inline(always)]
    fn process(&mut self, samples: [[f32; 2]; 2]) -> [f32; 2] {
        let taps = &decim_taps().stage1;
        self.even[0].push(samples[0][0]);
        let c0 = self.odd[0].window()[DECIM_STAGE1_SIDE - 1];
        let o0 = 0.5 * c0 + symmetric_sum_15(taps, self.even[0].window());
        self.odd[0].push(samples[1][0]);

        self.even[1].push(samples[0][1]);
        let c1 = self.odd[1].window()[DECIM_STAGE1_SIDE - 1];
        let o1 = 0.5 * c1 + symmetric_sum_15(taps, self.even[1].window());
        self.odd[1].push(samples[1][1]);
        [o0, o1]
    }

    #[inline(always)]
    fn process_channel_eco(&mut self, ch: usize, s0: f32, s1: f32) -> f32 {
        let taps = &decim_taps().stage1_eco;
        let ch = ch & 1;
        self.even[ch].push(s0);
        let centre = self.odd[ch].window()[DECIM_STAGE1_SIDE - 1];
        let out = 0.5 * centre + symmetric_sum_8(taps, self.even[ch].window());
        self.odd[ch].push(s1);
        out
    }

    #[inline(always)]
    fn process_eco(&mut self, samples: [[f32; 2]; 2]) -> [f32; 2] {
        let taps = &decim_taps().stage1_eco;
        self.even[0].push(samples[0][0]);
        let c0 = self.odd[0].window()[DECIM_STAGE1_SIDE - 1];
        let o0 = 0.5 * c0 + symmetric_sum_8(taps, self.even[0].window());
        self.odd[0].push(samples[1][0]);

        self.even[1].push(samples[0][1]);
        let c1 = self.odd[1].window()[DECIM_STAGE1_SIDE - 1];
        let o1 = 0.5 * c1 + symmetric_sum_8(taps, self.even[1].window());
        self.odd[1].push(samples[1][1]);
        [o0, o1]
    }
}

/// Two-stage 4x-to-1x Kaiser half-band decimator supporting both stereo
/// and true single-channel evaluation.
#[derive(Clone)]
struct OscDecimator4x {
    down2_even: [FixedHistory<14, 28>; 2],
    down2_odd: [FixedHistory<7, 14>; 2],
    down1: OscDecimator2x,
}

impl OscDecimator4x {
    const fn latency_samples() -> usize {
        DECIM4_LATENCY
    }

    fn new() -> Self {
        let _ = decim_taps();
        Self {
            down2_even: [FixedHistory::new(); 2],
            down2_odd: [FixedHistory::new(); 2],
            down1: OscDecimator2x::new(),
        }
    }

    fn reset(&mut self) {
        self.down2_even[0].reset();
        self.down2_even[1].reset();
        self.down2_odd[0].reset();
        self.down2_odd[1].reset();
        self.down1.reset();
    }

    fn copy_channel_from(&mut self, ch: usize, other: &Self) {
        let ch = ch & 1;
        self.down2_even[ch] = other.down2_even[ch];
        self.down2_odd[ch] = other.down2_odd[ch];
        self.down1.copy_channel_from(ch, &other.down1);
    }

    #[inline(always)]
    fn stage2_channel(&mut self, ch: usize, s0: f32, s1: f32) -> f32 {
        let taps = &decim_taps().stage2;
        self.down2_even[ch].push(s0);
        let centre = self.down2_odd[ch].window()[DECIM_STAGE2_SIDE - 1];
        let out = 0.5 * centre + symmetric_sum_7(taps, self.down2_even[ch].window());
        self.down2_odd[ch].push(s1);
        out
    }

    #[inline(always)]
    fn process_channel(&mut self, ch: usize, s: [f32; 4]) -> f32 {
        let ch = ch & 1;
        let m0 = self.stage2_channel(ch, s[0], s[1]);
        let m1 = self.stage2_channel(ch, s[2], s[3]);
        self.down1.process_channel(ch, m0, m1)
    }

    #[inline(always)]
    fn process(&mut self, samples: [[f32; 2]; 4]) -> [f32; 2] {
        let m0_l = self.stage2_channel(0, samples[0][0], samples[1][0]);
        let m1_l = self.stage2_channel(0, samples[2][0], samples[3][0]);
        let m0_r = self.stage2_channel(1, samples[0][1], samples[1][1]);
        let m1_r = self.stage2_channel(1, samples[2][1], samples[3][1]);
        self.down1.process([[m0_l, m0_r], [m1_l, m1_r]])
    }

    #[inline(always)]
    fn process_channel_eco(&mut self, ch: usize, s: [f32; 4]) -> f32 {
        let ch = ch & 1;
        let m0 = self.stage2_channel(ch, s[0], s[1]);
        let m1 = self.stage2_channel(ch, s[2], s[3]);
        self.down1.process_channel_eco(ch, m0, m1)
    }

    #[inline(always)]
    fn process_eco(&mut self, samples: [[f32; 2]; 4]) -> [f32; 2] {
        let m0_l = self.stage2_channel(0, samples[0][0], samples[1][0]);
        let m1_l = self.stage2_channel(0, samples[2][0], samples[3][0]);
        let m0_r = self.stage2_channel(1, samples[0][1], samples[1][1]);
        let m1_r = self.stage2_channel(1, samples[2][1], samples[3][1]);
        self.down1.process_eco([[m0_l, m0_r], [m1_l, m1_r]])
    }
}

/// One wavetable frame stored as 8 bandlimited octave mipmaps plus its
/// normalized positive-frequency mip-0 spectrum (cached off-audio so real-time
/// spectral morphing needs zero forward FFTs in `process`).
#[derive(Clone)]
struct MipFrame {
    mips: [[f32; TABLE_SIZE + 1]; NUM_MIPS],
    spec_re: [f32; TABLE_SIZE / 2],
    spec_im: [f32; TABLE_SIZE / 2],
    mip0_peak: f32,
}

impl MipFrame {
    /// Build 8 bandlimited octave mipmaps from positive-frequency harmonic spectra
    /// `spec_re[1..512]`, `spec_im[1..512]` (where `k` is harmonic number, DC omitted).
    fn from_harmonics(harm_re: &[f32; TABLE_SIZE / 2], harm_im: &[f32; TABLE_SIZE / 2]) -> Self {
        let mut mips = [[0.0f32; TABLE_SIZE + 1]; NUM_MIPS];
        let mut spec_re = [0.0f32; TABLE_SIZE / 2];
        let mut spec_im = [0.0f32; TABLE_SIZE / 2];
        // First synthesize mip 0 to measure its peak so every mip shares consistent loudness
        let mut norm_peak = 1.0f32;
        let mut mip0_peak = 0.0f32;
        for (mip, dst) in mips.iter_mut().enumerate() {
            let max_h = (TABLE_SIZE / 2) >> mip; // 512, 256, 128, 64, 32, 16, 8, 4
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
                if mip == 0 {
                    spec_re[k] = hr;
                    spec_im[k] = hi;
                }
                // Hermitian symmetry for real-valued IFFT
                re[k] = hr;
                im[k] = hi;
                re[TABLE_SIZE - k] = hr;
                im[TABLE_SIZE - k] = -hi;
            }
            fft_radix2(&mut re, &mut im, true);
            if mip == 0 {
                norm_peak = re.iter().fold(0.0f32, |acc, &v| acc.max(v.abs())).max(1e-5);
            }
            let inv_peak = 1.0 / norm_peak;
            if mip == 0 {
                for k in 1..=limit {
                    spec_re[k] *= inv_peak;
                    spec_im[k] *= inv_peak;
                }
            }
            for i in 0..TABLE_SIZE {
                let s = (re[i] * inv_peak).clamp(-1.5, 1.5);
                dst[i] = s;
                if mip == 0 {
                    mip0_peak = mip0_peak.max(s.abs());
                }
            }
            dst[TABLE_SIZE] = dst[0];
        }
        Self {
            mips,
            spec_re,
            spec_im,
            mip0_peak,
        }
    }

    /// Build bandlimited octave mipmaps from an arbitrary single-cycle PCM slice.
    /// Runs spectral analysis at the source frame resolution BEFORE downsizing so
    /// harmonics above target Nyquist (`TABLE_SIZE / 2`) are rejected cleanly
    /// instead of folding back into lower bins.
    fn from_pcm(samples: &[f32]) -> Self {
        let src_len = samples.len();
        if src_len < 2 {
            return Self {
                mips: [[0.0f32; TABLE_SIZE + 1]; NUM_MIPS],
                spec_re: [0.0f32; TABLE_SIZE / 2],
                spec_im: [0.0f32; TABLE_SIZE / 2],
                mip0_peak: 0.0,
            };
        }
        let src_peak = samples
            .iter()
            .filter(|v| v.is_finite())
            .fold(0.0f32, |acc, &v| acc.max(v.abs()));
        if src_peak <= 0.0 {
            return Self {
                mips: [[0.0f32; TABLE_SIZE + 1]; NUM_MIPS],
                spec_re: [0.0f32; TABLE_SIZE / 2],
                spec_im: [0.0f32; TABLE_SIZE / 2],
                mip0_peak: 0.0,
            };
        }

        let max_harm = (TABLE_SIZE / 2 - 1).min(src_len.saturating_sub(1) / 2);
        let mut harm_re = [0.0f32; TABLE_SIZE / 2];
        let mut harm_im = [0.0f32; TABLE_SIZE / 2];

        if src_len.is_power_of_two() {
            let mut re = vec![0.0f32; src_len];
            let mut im = vec![0.0f32; src_len];
            for (dst, &s) in re.iter_mut().zip(samples.iter()) {
                *dst = if s.is_finite() { s } else { 0.0 };
            }
            fft_radix2(&mut re, &mut im, false);
            let scale = TABLE_SIZE as f32 / src_len as f32;
            for k in 1..=max_harm {
                harm_re[k] = re[k] * scale;
                harm_im[k] = im[k] * scale;
            }
        } else {
            let scale = TABLE_SIZE as f64 / src_len as f64;
            let inv_len = std::f64::consts::TAU / src_len as f64;
            for k in 1..=max_harm {
                let w = inv_len * k as f64;
                let (step_sin, step_cos) = w.sin_cos();
                let (mut c, mut s) = (1.0f64, 0.0f64);
                let (mut sum_re, mut sum_im) = (0.0f64, 0.0f64);
                for &raw in samples {
                    let x = if raw.is_finite() { f64::from(raw) } else { 0.0 };
                    sum_re += x * c;
                    sum_im -= x * s;
                    let nc = c * step_cos - s * step_sin;
                    let ns = s * step_cos + c * step_sin;
                    c = nc;
                    s = ns;
                }
                harm_re[k] = (sum_re * scale) as f32;
                harm_im[k] = (sum_im * scale) as f32;
            }
        }

        let mut max_bin = 0.0f32;
        for k in 1..=max_harm {
            max_bin = max_bin.max(harm_re[k].hypot(harm_im[k]));
        }
        // If all energy lived at DC or >= target Nyquist, stay silent instead of
        // amplifying floating-point FFT roundoff dust up to unity.
        if max_bin < src_peak * (TABLE_SIZE as f32) * 1e-4 {
            return Self {
                mips: [[0.0f32; TABLE_SIZE + 1]; NUM_MIPS],
                spec_re: [0.0f32; TABLE_SIZE / 2],
                spec_im: [0.0f32; TABLE_SIZE / 2],
                mip0_peak: 0.0,
            };
        }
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
        let y1 = t[i0 + 1];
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

    /// 4-wide SIMD linear mipmap lookup + optional per-voice dual-mip crossfade.
    #[inline(always)]
    fn sample_precomputed_x4(
        &self,
        idx: [usize; 4],
        frac: Simd4,
        m0: &[usize],
        m1: &[usize],
        mfrac: &[f32],
    ) -> Simd4 {
        let t0 = &self.mips[m0[0]];
        let t1 = &self.mips[m0[1]];
        let t2 = &self.mips[m0[2]];
        let t3 = &self.mips[m0[3]];
        let y0_a = Simd4::new(t0[idx[0]], t1[idx[1]], t2[idx[2]], t3[idx[3]]);
        let y1_a = Simd4::new(
            t0[idx[0] + 1],
            t1[idx[1] + 1],
            t2[idx[2] + 1],
            t3[idx[3] + 1],
        );
        let s0 = (y1_a - y0_a).mul_add(frac, y0_a);
        if m0[0] == m1[0] && m0[1] == m1[1] && m0[2] == m1[2] && m0[3] == m1[3] {
            return s0;
        }
        let u0 = &self.mips[m1[0]];
        let u1 = &self.mips[m1[1]];
        let u2 = &self.mips[m1[2]];
        let u3 = &self.mips[m1[3]];
        let y0_b = Simd4::new(u0[idx[0]], u1[idx[1]], u2[idx[2]], u3[idx[3]]);
        let y1_b = Simd4::new(
            u0[idx[0] + 1],
            u1[idx[1] + 1],
            u2[idx[2] + 1],
            u3[idx[3] + 1],
        );
        let s1 = (y1_b - y0_b).mul_add(frac, y0_b);
        (s1 - s0).mul_add(Simd4::load_slice(mfrac), s0)
    }
}

struct Wavetable {
    frames: Vec<MipFrame>,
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

/// Apply one of the phase warp functions (`0..=8`, `10`) across all `unison` voices
/// with `warp_mode` and warp constants hoisted outside the voice loop.
/// Returns `true` iff `win[..unison]` was populated (only `warp_mode == 2` / Sync).
#[inline(always)]
fn apply_warp_voices(
    mode: usize,
    warp: f32,
    unison: usize,
    voice_dt: &[f32; MAX_UNISON],
    eco: bool,
    wp: &mut [f32; MAX_UNISON],
    win: &mut [f32; MAX_UNISON],
) -> bool {
    let w = warp.clamp(-1.0, 1.0);
    if mode == 0 || mode == WARP_MODE_AM || w.abs() < 1e-4 {
        return false;
    }
    match mode {
        // 1: Bend — asymmetric phase bend (compresses / stretches halves)
        1 => {
            let pivot = (0.5 + 0.44 * w).clamp(0.06, 0.94);
            let inv_p = 0.5 / pivot;
            let inv_r = 0.5 / (1.0 - pivot);
            for p in &mut wp[..unison] {
                let x = *p;
                *p = if x < pivot {
                    x * inv_p
                } else {
                    0.5 + (x - pivot) * inv_r
                };
            }
            false
        }
        // 2: Sync — hard oscillator sync ratio 1x..7x with symmetric bandlimited raised-cosine wrap
        2 => {
            let ratio = 1.0 + w.abs() * 6.0;
            if eco {
                for v in 0..unison {
                    let p = wp[v];
                    wp[v] = (p * ratio).fract();
                    let win_w = 0.06_f32.max(10.0 * voice_dt[v]).min(0.45);
                    win[v] = if p > 1.0 - win_w {
                        let u = ((1.0 - p) / win_w).clamp(0.0, 1.0);
                        u * u * (3.0 - 2.0 * u)
                    } else if p < win_w {
                        let u = (p / win_w).clamp(0.0, 1.0);
                        u * u * (3.0 - 2.0 * u)
                    } else {
                        1.0
                    };
                }
            } else {
                for v in 0..unison {
                    let p = wp[v];
                    wp[v] = (p * ratio).fract();
                    let win_w = 0.06_f32.max(10.0 * voice_dt[v]).min(0.45);
                    win[v] = if p > 1.0 - win_w {
                        let u = ((1.0 - p) / win_w).clamp(0.0, 1.0);
                        0.5 - 0.5 * (PI * u).cos()
                    } else if p < win_w {
                        let u = (p / win_w).clamp(0.0, 1.0);
                        0.5 - 0.5 * (PI * u).cos()
                    } else {
                        1.0
                    };
                }
            }
            true
        }
        // 3: PWM — phase squash/stretch into half-cycle pulse width
        3 => {
            let scale = 1.0 + w.abs() * 5.0;
            if w >= 0.0 {
                for p in &mut wp[..unison] {
                    *p = (*p * scale).min(1.0);
                }
            } else {
                for p in &mut wp[..unison] {
                    *p = (1.0 - (1.0 - *p) * scale).max(0.0);
                }
            }
            false
        }
        // 4: Flip — full-cycle bipolar mirror (C0 continuous, zero-DC)
        4 => {
            let pivot = (0.5 + 0.42 * w).clamp(0.08, 0.92);
            let inv_p = 1.0 / pivot;
            let inv_r = 1.0 / (1.0 - pivot);
            for p in &mut wp[..unison] {
                let x = *p;
                *p = if x < pivot {
                    x * inv_p
                } else {
                    ((1.0 - x) * inv_r).clamp(0.0, 1.0)
                };
            }
            false
        }
        // 5: Fold — C-infinity periodic integer-harmonic phase fold
        5 => {
            let depth = 1.0 + w.abs() * 2.5;
            let n0 = depth.floor();
            let frac = depth - n0;
            if eco {
                let n1 = n0 + 1.0;
                for p in &mut wp[..unison] {
                    let x = *p;
                    let s0 = manifold_node::dsp_math::fast_sin_unit(n0 * x - 0.25);
                    let s1 = manifold_node::dsp_math::fast_sin_unit(n1 * x - 0.25);
                    *p = 0.5 + 0.5 * (s0 + (s1 - s0) * frac);
                }
            } else {
                let tau_n0 = TAU * n0;
                let tau_n1 = TAU * (n0 + 1.0);
                for p in &mut wp[..unison] {
                    let x = *p;
                    let s0 = (tau_n0 * x - std::f32::consts::FRAC_PI_2).sin();
                    let s1 = (tau_n1 * x - std::f32::consts::FRAC_PI_2).sin();
                    *p = 0.5 + 0.5 * (s0 + (s1 - s0) * frac);
                }
            }
            false
        }
        // 6: Quantize — PPG / C64 phase stairstep quantization
        6 => {
            let steps = (32.0 - 28.0 * w.abs()).clamp(4.0, 32.0);
            let inv_steps = 1.0 / steps;
            for p in &mut wp[..unison] {
                *p = (*p * steps).floor() * inv_steps;
            }
            false
        }
        // 7: Asym — smooth rational (Mobius) asymmetric phase bend
        7 => {
            let alpha = 0.82 * w;
            let one_minus_alpha = 1.0 - alpha;
            for p in &mut wp[..unison] {
                let x = *p;
                let denom = (1.0 + alpha * (1.0 - 2.0 * x)).max(1e-4);
                *p = ((one_minus_alpha * x) / denom).clamp(0.0, 1.0);
            }
            false
        }
        // 8: Mirror — center-symmetric phase mirror fold (odd symmetry preserves zero DC)
        8 => {
            let m4 = 3.0 * w;
            let one_p = 1.0 + m4;
            let one_m = 1.0 - m4;
            for p in &mut wp[..unison] {
                let x = *p;
                let raw = if x < 0.25 {
                    x * one_p
                } else if x < 0.75 {
                    0.5 + (x - 0.5) * one_m
                } else {
                    1.0 + (x - 1.0) * one_p
                };
                *p = manifold_node::dsp_math::wrap_unit_f32(raw);
            }
            false
        }
        // 10: Squeeze — smooth rational phase compression / expansion around center 0.5
        10 => {
            let k = 3.5 * w.abs();
            if w > 0.0 {
                let one_p_k = 1.0 + k;
                for p in &mut wp[..unison] {
                    let u = 2.0 * *p - 1.0;
                    let u_warped = u * one_p_k / (1.0 + k * u.abs());
                    *p = (0.5 + 0.5 * u_warped).clamp(0.0, 0.999_999_94);
                }
            } else {
                for p in &mut wp[..unison] {
                    let u = 2.0 * *p - 1.0;
                    let u_warped = u / (1.0 + k * (1.0 - u.abs()));
                    *p = (0.5 + 0.5 * u_warped).clamp(0.0, 0.999_999_94);
                }
            }
            false
        }
        _ => false,
    }
}

/// Peak phase-slope factor for bandlimited mipmap selection under phase warp.
#[inline]
fn warp_slope_stretch(warp_mode: usize, warp: f32) -> f32 {
    let aw = warp.abs().min(1.0);
    if aw < 1e-4 {
        return 1.0;
    }
    match warp_mode {
        1 => 1.0 / (1.0 - 0.88 * aw).max(0.12),
        2 => 1.45 * (1.0 + aw * 6.0),
        3 => 1.0 + aw * 5.0,
        4 => {
            let pivot = (0.5 + 0.42 * warp.clamp(-1.0, 1.0)).clamp(0.08, 0.92);
            1.0 / pivot.min(1.0 - pivot)
        }
        5 => PI * ((1.0 + aw * 2.5).floor() + 1.0),
        7 => {
            let alpha = 0.82 * aw;
            (1.0 + alpha) / (1.0 - alpha).max(0.1)
        }
        8 => 1.0 + 3.0 * aw,
        10 => 1.0 + 3.5 * aw,
        _ => 1.0,
    }
}

/// Audio-rate amplitude / ring modulation gain for `warpMode == 9` (`AM`).
/// Identity (`1.0`) at `warp == 0`; positive `warp` blends dry -> AM -> full bipolar ring mod;
/// negative `warp` blends dry -> unipolar AM (`0.5 + 0.5 * mod_sample`) without phase inversion.
#[inline]
fn am_mod_gain(warp: f32, mod_sample: f32) -> f32 {
    let w = warp.clamp(-1.0, 1.0);
    if w.abs() < 1e-4 {
        1.0
    } else if w > 0.0 {
        (1.0 - w) + w * mod_sample
    } else {
        let d = -w;
        (1.0 - 0.5 * d) + 0.5 * d * mod_sample
    }
}

#[inline]
fn sanitize_am_sample(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-4.0, 4.0)
    } else {
        0.0
    }
}

/// Deterministic seeded magnitude in `[0.1, 1.0]` for `unisonStack == 6` (`Random`).
/// Keyed by symmetric pair index so mirrored L/R voices share exact opposite detune
/// with zero net pitch drift and zero RNG state.
#[inline]
fn deterministic_unison_random(pair_idx: usize, unison: usize) -> f32 {
    let mut x = ((unison as u32).wrapping_mul(0x9E37_79B9))
        ^ ((pair_idx as u32).wrapping_add(1).wrapping_mul(0x85EB_CA6B));
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    0.1 + 0.9 * ((x & 0x00FF_FFFF) as f32 / 16_777_215.0)
}

/// Precompute per-voice frequency ratios and RMS-normalized stereo pan/blend gains
/// once per block (zero heap allocations, zero transcendentals inside sample loops).
#[inline]
fn compute_unison_voices(
    unison: usize,
    detune_cents: f32,
    spread: f32,
    unison_blend: f32,
    unison_stack: usize,
) -> ([f32; MAX_UNISON], [f32; MAX_UNISON], [f32; MAX_UNISON]) {
    let mut voice_ratio = [1.0f32; MAX_UNISON];
    let mut voice_gain_l = [0.0f32; MAX_UNISON];
    let mut voice_gain_r = [0.0f32; MAX_UNISON];
    if unison <= 1 {
        voice_gain_l[0] = 1.0;
        voice_gain_r[0] = 1.0;
        return (voice_ratio, voice_gain_l, voice_gain_r);
    }

    let denom = (unison - 1) as f32;
    let center_lo = (unison - 1) / 2;
    let center_hi = unison / 2;
    let blend = unison_blend.clamp(0.0, 1.0);

    let mut weights = [1.0f32; MAX_UNISON];
    let mut weight_sq_sum = 0.0f32;
    for (v, slot) in weights.iter_mut().enumerate().take(unison) {
        let is_center = v == center_lo || v == center_hi;
        let w = if is_center { 1.0 } else { blend };
        *slot = w;
        weight_sq_sum += w * w;
    }
    let voice_norm = 1.0 / weight_sq_sum.max(1e-6).sqrt();

    const EXP_K: f32 = 3.5;
    let inv_exp_span = 1.0 / (EXP_K.exp() - 1.0);

    for v in 0..unison {
        let norm_v = (2.0 * v as f32 / denom) - 1.0;
        let cents = match unison_stack {
            // 0: Linear — bit-exact default linear detune distribution
            0 => norm_v * detune_cents,
            // 1: Super — supersaw concave detune curve (signed |t|^1.5)
            1 => {
                let a = norm_v.abs();
                norm_v.signum() * a * a.sqrt() * detune_cents
            }
            // 2: Exp — exponential detune spacing (tight core, steeper outer spread)
            2 => {
                let a = norm_v.abs();
                let curved = ((EXP_K * a).exp() - 1.0) * inv_exp_span;
                norm_v.signum() * curved * detune_cents
            }
            // 3: Octave — center stays root, alternating outer voice pairs lift +12 st
            3 => {
                let semi = if unison == 2 {
                    if v == 1 { 12.0 } else { 0.0 }
                } else if v < center_lo {
                    if !(center_lo - v).is_multiple_of(2) {
                        12.0
                    } else {
                        0.0
                    }
                } else if v > center_hi {
                    if !(v - center_hi).is_multiple_of(2) {
                        12.0
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };
                semi * 100.0 + norm_v * detune_cents
            }
            // 4: Fifth — alternating outer voices at +7 st (perfect fifth) and +12 st (octave)
            4 => {
                let semi = if unison == 2 {
                    if v == 1 { 7.0 } else { 0.0 }
                } else if unison <= 4 {
                    if v < center_lo {
                        7.0
                    } else if v > center_hi {
                        12.0
                    } else {
                        0.0
                    }
                } else if v < center_lo {
                    if !(center_lo - v).is_multiple_of(2) {
                        7.0
                    } else {
                        12.0
                    }
                } else if v > center_hi {
                    if !(v - center_hi).is_multiple_of(2) {
                        7.0
                    } else {
                        12.0
                    }
                } else {
                    0.0
                };
                semi * 100.0 + norm_v * detune_cents
            }
            // 5: Inv — inverse-exponential outer clustering (voices crowd near outer detune extremes)
            5 => {
                let a = norm_v.abs();
                if a <= 1e-6 {
                    0.0
                } else {
                    let curved = 1.0 - ((EXP_K * (1.0 - a)).exp() - 1.0) * inv_exp_span;
                    norm_v.signum() * curved * detune_cents
                }
            }
            // 6: Random — seeded deterministic irregular detune spacing with symmetric L/R pairs
            6 => {
                if norm_v.abs() <= 1e-6 {
                    0.0
                } else {
                    let pair_idx = v.min(unison - 1 - v);
                    let mag = deterministic_unison_random(pair_idx, unison);
                    norm_v.signum() * mag * detune_cents
                }
            }
            _ => norm_v * detune_cents,
        };
        voice_ratio[v] = if cents.abs() < 1e-4 {
            1.0
        } else {
            2.0f32.powf(cents / 1200.0)
        };
        let pan = norm_v * spread;
        let ang = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
        let wg = weights[v] * voice_norm;
        voice_gain_l[v] = ang.cos() * std::f32::consts::SQRT_2 * wg;
        voice_gain_r[v] = ang.sin() * std::f32::consts::SQRT_2 * wg;
    }

    (voice_ratio, voice_gain_l, voice_gain_r)
}

/// Deterministic seeded value in `[0.0, 1.0]` keyed by harmonic bin index for `RandomAmp`.
#[inline]
fn deterministic_bin_hash(k: usize) -> f32 {
    let mut x = (k as u32).wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x & 0x00FF_FFFF) as f32 / 16_777_215.0
}

/// Advance 4 `f64` voice phases in-place with branchless `[0, 1)` wrap (using
/// 2× `f64x2` SIMD on `x86_64` SSE2 and `wasm32 +simd128`) and return the
/// pre-advance 4 phases demoted to `Simd4` (`f32x4`).
#[inline(always)]
fn advance_phases_4(phases: &mut [f64], inc: &[f64]) -> Simd4 {
    debug_assert!(phases.len() >= 4 && inc.len() >= 4);
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    {
        use core::arch::wasm32::{
            f32x4_demote_f64x2_zero, f64x2_add, f64x2_ge, f64x2_splat, f64x2_sub, i32x4_shuffle,
            v128, v128_and, v128_load, v128_store,
        };
        let mut out = [0.0f32; 4];
        unsafe {
            let p01 = v128_load(phases.as_ptr().cast::<v128>());
            let p23 = v128_load(phases.as_ptr().add(2).cast::<v128>());
            let i01 = v128_load(inc.as_ptr().cast::<v128>());
            let i23 = v128_load(inc.as_ptr().add(2).cast::<v128>());
            let f01 = f32x4_demote_f64x2_zero(p01);
            let f23 = f32x4_demote_f64x2_zero(p23);
            let pf = i32x4_shuffle::<0, 1, 4, 5>(f01, f23);
            v128_store(out.as_mut_ptr().cast::<v128>(), pf);
            let one = f64x2_splat(1.0);
            let n01 = f64x2_add(p01, i01);
            let n23 = f64x2_add(p23, i23);
            let w01 = f64x2_sub(n01, v128_and(f64x2_ge(n01, one), one));
            let w23 = f64x2_sub(n23, v128_and(f64x2_ge(n23, one), one));
            v128_store(phases.as_mut_ptr().cast::<v128>(), w01);
            v128_store(phases.as_mut_ptr().add(2).cast::<v128>(), w23);
        }
        Simd4::load(&out)
    }
    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    {
        use core::arch::x86_64::{
            _mm_add_pd, _mm_and_pd, _mm_cmpge_pd, _mm_cvtpd_ps, _mm_loadu_pd, _mm_movelh_ps,
            _mm_set1_pd, _mm_storeu_pd, _mm_storeu_ps, _mm_sub_pd,
        };
        let mut out = [0.0f32; 4];
        unsafe {
            let p01 = _mm_loadu_pd(phases.as_ptr());
            let p23 = _mm_loadu_pd(phases.as_ptr().add(2));
            let i01 = _mm_loadu_pd(inc.as_ptr());
            let i23 = _mm_loadu_pd(inc.as_ptr().add(2));
            let f01 = _mm_cvtpd_ps(p01);
            let f23 = _mm_cvtpd_ps(p23);
            let pf = _mm_movelh_ps(f01, f23);
            _mm_storeu_ps(out.as_mut_ptr(), pf);
            let one = _mm_set1_pd(1.0);
            let n01 = _mm_add_pd(p01, i01);
            let n23 = _mm_add_pd(p23, i23);
            let w01 = _mm_sub_pd(n01, _mm_and_pd(_mm_cmpge_pd(n01, one), one));
            let w23 = _mm_sub_pd(n23, _mm_and_pd(_mm_cmpge_pd(n23, one), one));
            _mm_storeu_pd(phases.as_mut_ptr(), w01);
            _mm_storeu_pd(phases.as_mut_ptr().add(2), w23);
        }
        Simd4::load(&out)
    }
    #[cfg(not(any(
        all(target_arch = "wasm32", target_feature = "simd128"),
        all(target_arch = "x86_64", target_feature = "sse2"),
    )))]
    {
        let p0 = phases[0];
        let p1 = phases[1];
        let p2 = phases[2];
        let p3 = phases[3];
        let n0 = p0 + inc[0];
        let n1 = p1 + inc[1];
        let n2 = p2 + inc[2];
        let n3 = p3 + inc[3];
        phases[0] = if n0 >= 1.0 { n0 - 1.0 } else { n0 };
        phases[1] = if n1 >= 1.0 { n1 - 1.0 } else { n1 };
        phases[2] = if n2 >= 1.0 { n2 - 1.0 } else { n2 };
        phases[3] = if n3 >= 1.0 { n3 - 1.0 } else { n3 };
        Simd4::new(p0 as f32, p1 as f32, p2 as f32, p3 as f32)
    }
}

/// Branchless 4-lane phase wrap into `[0, 1)`: `p - floor(p)` via `Simd4`.
#[inline(always)]
fn simd4_wrap_unit(p: Simd4) -> Simd4 {
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    {
        use core::arch::wasm32::{f32x4_floor, f32x4_sub, v128, v128_load, v128_store};
        let mut buf = p.to_array();
        unsafe {
            let v = v128_load(buf.as_ptr().cast::<v128>());
            let wrapped = f32x4_sub(v, f32x4_floor(v));
            v128_store(buf.as_mut_ptr().cast::<v128>(), wrapped);
        }
        Simd4::load(&buf)
    }
    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    {
        use core::arch::x86_64::{
            _mm_and_ps, _mm_cmplt_ps, _mm_cvtepi32_ps, _mm_cvttps_epi32, _mm_loadu_ps, _mm_set1_ps,
            _mm_storeu_ps, _mm_sub_ps,
        };
        let mut buf = p.to_array();
        unsafe {
            let v = _mm_loadu_ps(buf.as_ptr());
            let trunc = _mm_cvtepi32_ps(_mm_cvttps_epi32(v));
            let lt = _mm_cmplt_ps(v, trunc);
            let flr = _mm_sub_ps(trunc, _mm_and_ps(lt, _mm_set1_ps(1.0)));
            let wrapped = _mm_sub_ps(v, flr);
            _mm_storeu_ps(buf.as_mut_ptr(), wrapped);
        }
        Simd4::load(&buf)
    }
    #[cfg(not(any(
        all(target_arch = "wasm32", target_feature = "simd128"),
        all(target_arch = "x86_64", target_feature = "sse2"),
    )))]
    {
        let a = p.to_array();
        Simd4::new(
            a[0] - a[0].floor(),
            a[1] - a[1].floor(),
            a[2] - a[2].floor(),
            a[3] - a[3].floor(),
        )
    }
}

/// Convert 4 non-negative unit phases into `(masked_indices, frac)` in 4-wide SIMD.
#[inline(always)]
fn table_idx_frac_4(phases: Simd4) -> ([usize; 4], Simd4) {
    let scaled = (phases * Simd4::splat(TABLE_SIZE as f32)).max(Simd4::zero());
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    {
        use core::arch::wasm32::{
            f32x4_convert_i32x4, f32x4_sub, i32x4_extract_lane, i32x4_splat, i32x4_trunc_sat_f32x4,
            v128, v128_and, v128_load, v128_store,
        };
        let mut buf = scaled.to_array();
        let idx = unsafe {
            let v = v128_load(buf.as_ptr().cast::<v128>());
            let iv = i32x4_trunc_sat_f32x4(v);
            let frac = f32x4_sub(v, f32x4_convert_i32x4(iv));
            v128_store(buf.as_mut_ptr().cast::<v128>(), frac);
            let m = v128_and(iv, i32x4_splat(TABLE_MASK as i32));
            [
                i32x4_extract_lane::<0>(m) as usize,
                i32x4_extract_lane::<1>(m) as usize,
                i32x4_extract_lane::<2>(m) as usize,
                i32x4_extract_lane::<3>(m) as usize,
            ]
        };
        (idx, Simd4::load(&buf))
    }
    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    {
        use core::arch::x86_64::{
            __m128i, _mm_and_si128, _mm_cvtepi32_ps, _mm_cvttps_epi32, _mm_loadu_ps,
            _mm_set1_epi32, _mm_storeu_ps, _mm_storeu_si128, _mm_sub_ps,
        };
        let mut buf = scaled.to_array();
        let mut raw_idx = [0u32; 4];
        unsafe {
            let v = _mm_loadu_ps(buf.as_ptr());
            let iv = _mm_cvttps_epi32(v);
            let frac = _mm_sub_ps(v, _mm_cvtepi32_ps(iv));
            _mm_storeu_ps(buf.as_mut_ptr(), frac);
            let m = _mm_and_si128(iv, _mm_set1_epi32(TABLE_MASK as i32));
            _mm_storeu_si128(raw_idx.as_mut_ptr().cast::<__m128i>(), m);
        }
        (
            [
                raw_idx[0] as usize,
                raw_idx[1] as usize,
                raw_idx[2] as usize,
                raw_idx[3] as usize,
            ],
            Simd4::load(&buf),
        )
    }
    #[cfg(not(any(
        all(target_arch = "wasm32", target_feature = "simd128"),
        all(target_arch = "x86_64", target_feature = "sse2"),
    )))]
    {
        let a = scaled.to_array();
        let u0 = a[0] as usize;
        let u1 = a[1] as usize;
        let u2 = a[2] as usize;
        let u3 = a[3] as usize;
        let frac = scaled - Simd4::new(u0 as f32, u1 as f32, u2 as f32, u3 as f32);
        (
            [
                u0 & TABLE_MASK,
                u1 & TABLE_MASK,
                u2 & TABLE_MASK,
                u3 & TABLE_MASK,
            ],
            frac,
        )
    }
}

#[inline(always)]
fn sample_table_linear(table: &[f32; TABLE_SIZE + 1], phase: f32) -> f32 {
    let p = phase * TABLE_SIZE as f32;
    let idx = p as usize;
    let frac = p - (idx as f32);
    let i0 = idx & TABLE_MASK;
    let y0 = table[i0];
    let y1 = table[i0 + 1];
    y0 + (y1 - y0) * frac
}

#[inline(always)]
fn sample_table_linear_x4(table: &[f32; TABLE_SIZE + 1], idx: [usize; 4], frac: Simd4) -> Simd4 {
    let y0 = Simd4::new(table[idx[0]], table[idx[1]], table[idx[2]], table[idx[3]]);
    let y1 = Simd4::new(
        table[idx[0] + 1],
        table[idx[1] + 1],
        table[idx[2] + 1],
        table[idx[3] + 1],
    );
    (y1 - y0).mul_add(frac, y0)
}

/// Apply one of the 11 active spectral frame morphing modes (`1..=11`) from
/// positive-frequency input bins `in_re`/`in_im` (`1..TABLE_SIZE/2`) into
/// `out_re`/`out_im` (`1..=max_harm`). Zero heap allocations.
fn apply_spectral_morph(
    mode: usize,
    amount: f32,
    max_harm: usize,
    in_re: &[f32; TABLE_SIZE / 2],
    in_im: &[f32; TABLE_SIZE / 2],
    out_re: &mut [f32; TABLE_SIZE / 2],
    out_im: &mut [f32; TABLE_SIZE / 2],
) {
    let half = TABLE_SIZE / 2;
    let limit = max_harm.clamp(1, half - 1);
    let amt = amount.clamp(-1.0, 1.0);
    let abs_amt = amt.abs();
    out_re.fill(0.0);
    out_im.fill(0.0);

    match mode {
        // 1: Vocode — formant/bandpass spectral comb envelope shifted by spectralAmount
        1 => {
            let shift = amt * 3.0;
            for k in 1..=limit {
                let x = (k as f32).ln() * 2.5 - shift * PI;
                let comb = 0.5 + 0.5 * x.cos();
                let env = (1.0 - abs_amt) + abs_amt * (0.08 + 1.6 * comb * comb * comb);
                out_re[k] = in_re[k] * env;
                out_im[k] = in_im[k] * env;
            }
        }
        // 2: FormantScale — scale harmonic bin frequencies by 2^(amount * 2) with
        // linear spectral interpolation & zero-pad/clamp at Nyquist
        2 => {
            let scale = 2.0_f32.powf(amt * 2.0);
            let max_src = (half - 1) as f32;
            for k in 1..=limit {
                let src = k as f32 / scale;
                if src >= 1.0 && src < max_src {
                    let s0 = src.floor() as usize;
                    let frac = src - s0 as f32;
                    let m0 = in_re[s0].hypot(in_im[s0]);
                    let m1 = in_re[s0 + 1].hypot(in_im[s0 + 1]);
                    let mag = m0 + (m1 - m0) * frac;
                    let cur_mag = in_re[k].hypot(in_im[k]);
                    let (cos_p, sin_p) = if cur_mag > 1e-7 {
                        (in_re[k] / cur_mag, in_im[k] / cur_mag)
                    } else if m0 > 1e-7 {
                        (in_re[s0] / m0, in_im[s0] / m0)
                    } else {
                        (0.0, -1.0)
                    };
                    out_re[k] = mag * cos_p;
                    out_im[k] = mag * sin_p;
                }
            }
        }
        // 3: HarmonicStretch — shift harmonic bin indices proportionally
        // k' = k * (1 + amount * 0.5)
        3 => {
            let ratio = (1.0 + amt * 0.5).max(0.25);
            for k in 1..half {
                let r = in_re[k];
                let im = in_im[k];
                if r == 0.0 && im == 0.0 {
                    continue;
                }
                let dst = k as f32 * ratio;
                let d0 = dst.floor() as usize;
                let frac = dst - d0 as f32;
                if d0 >= 1 && d0 <= limit {
                    let w0 = 1.0 - frac;
                    out_re[d0] += r * w0;
                    out_im[d0] += im * w0;
                }
                if d0 < limit {
                    out_re[d0 + 1] += r * frac;
                    out_im[d0 + 1] += im * frac;
                }
            }
        }
        // 4: InharmonicStretch — stretch upper partials quadratically
        // k' = k * (1 + amount * 0.002 * k) for metallic/bell inharmonicity
        4 => {
            for k in 1..half {
                let r = in_re[k];
                let im = in_im[k];
                if r == 0.0 && im == 0.0 {
                    continue;
                }
                let kf = k as f32;
                let dst = kf * (1.0 + amt * 0.002 * kf).max(0.25);
                let d0 = dst.floor() as usize;
                let frac = dst - d0 as f32;
                if d0 >= 1 && d0 <= limit {
                    let w0 = 1.0 - frac;
                    out_re[d0] += r * w0;
                    out_im[d0] += im * w0;
                }
                if d0 < limit {
                    out_re[d0 + 1] += r * frac;
                    out_im[d0 + 1] += im * frac;
                }
            }
        }
        // 5: Smear — blur/diffuse spectral magnitudes across neighboring bins
        // while preserving phase continuity
        5 => {
            let radius = ((abs_amt * 12.0).round() as usize).max(usize::from(abs_amt > 1e-4));
            if radius == 0 {
                out_re[1..=limit].copy_from_slice(&in_re[1..=limit]);
                out_im[1..=limit].copy_from_slice(&in_im[1..=limit]);
            } else {
                let inv_r = 1.0 / (radius as f32 + 1.0);
                for k in 1..=limit {
                    let lo = k.saturating_sub(radius).max(1);
                    let hi = (k + radius).min(limit);
                    let mut sum_mag = 0.0f32;
                    let mut sum_w = 0.0f32;
                    for j in lo..=hi {
                        let dist = j.abs_diff(k) as f32;
                        let w = 1.0 - dist * inv_r;
                        sum_mag += in_re[j].hypot(in_im[j]) * w;
                        sum_w += w;
                    }
                    let orig_mag = in_re[k].hypot(in_im[k]);
                    let blurred = sum_mag / sum_w.max(1e-6);
                    let mag = orig_mag + (blurred - orig_mag) * abs_amt;
                    let (cos_p, sin_p) = if orig_mag > 1e-7 {
                        (in_re[k] / orig_mag, in_im[k] / orig_mag)
                    } else {
                        (0.0, -1.0)
                    };
                    out_re[k] = mag * cos_p;
                    out_im[k] = mag * sin_p;
                }
            }
        }
        // 6: RandomAmp — deterministic seeded per-bin amplitude comb (zero block jitter)
        6 => {
            for k in 1..=limit {
                let seed = deterministic_bin_hash(k);
                let phase = seed * TAU + amt * PI * 3.0;
                let c = 0.5 + 0.5 * phase.cos();
                let g = (1.0 - abs_amt) + abs_amt * (c * c * 1.8);
                out_re[k] = in_re[k] * g;
                out_im[k] = in_im[k] * g;
            }
        }
        // 7: LowPass — steep spectral lowpass sweep across harmonics
        7 => {
            let cut_norm = (1.0 - abs_amt).clamp(0.0, 1.0);
            let cutoff = 1.0 + ((limit as f32).powf(cut_norm) - 1.0).max(0.0);
            let res_width = (cutoff * 0.2).max(1.0);
            for k in 1..=limit {
                let g = if abs_amt < 1e-4 {
                    1.0
                } else {
                    let r = k as f32 / cutoff.max(1.0);
                    let r2 = r * r;
                    let r6 = r2 * r2 * r2;
                    let lp = 1.0 / (1.0 + r6 * r6);
                    let res = if amt < 0.0 {
                        0.75 * abs_amt * (-((k as f32 - cutoff) / res_width).powi(2)).exp()
                    } else {
                        0.0
                    };
                    lp + res
                };
                out_re[k] = in_re[k] * g;
                out_im[k] = in_im[k] * g;
            }
        }
        // 8: HighPass — steep spectral highpass sweep suppressing low harmonics
        8 => {
            let hi_limit = (limit as f32 * 0.5).max(2.0);
            let cutoff = if abs_amt < 1e-4 {
                0.0
            } else {
                hi_limit.powf(abs_amt)
            };
            let res_width = (cutoff * 0.2).max(1.0);
            for k in 1..=limit {
                let g = if cutoff <= 0.5 {
                    1.0
                } else {
                    let r = k as f32 / cutoff;
                    let r2 = r * r;
                    let r6 = r2 * r2 * r2;
                    let r12 = r6 * r6;
                    let hp = r12 / (1.0 + r12);
                    let res = if amt < 0.0 {
                        0.75 * abs_amt * (-((k as f32 - cutoff) / res_width).powi(2)).exp()
                    } else {
                        0.0
                    };
                    hp + res
                };
                out_re[k] = in_re[k] * g;
                out_im[k] = in_im[k] * g;
            }
        }
        // 9: PhaseDisperse — quadratic allpass harmonic phase dispersion
        // preserves magnitude spectrum identically while altering waveform crest factor
        9 => {
            let coeff = amt * PI / 32.0;
            for k in 1..=limit {
                let kf = k as f32;
                let (s, c) = (coeff * kf * kf).sin_cos();
                out_re[k] = in_re[k] * c - in_im[k] * s;
                out_im[k] = in_re[k] * s + in_im[k] * c;
            }
        }
        // 10: Shepard — octave-doubling / Shepard harmonic weighting
        10 => {
            let shift = amt * 4.0;
            let env_center = 2.5 + amt * 2.0;
            for k in 1..=limit {
                let oct = (k as f32).log2();
                let oct_comb = 0.5 + 0.5 * (TAU * (oct - shift)).cos();
                let shepard_env = (-0.18 * (oct - env_center).powi(2)).exp();
                let g = (1.0 - abs_amt)
                    + abs_amt * (0.1 + 1.8 * oct_comb * oct_comb * (0.35 + 0.65 * shepard_env));
                out_re[k] = in_re[k] * g;
                out_im[k] = in_im[k] * g;
            }
        }
        // 11: TimeSkew — frequency-dependent logarithmic group-delay phase skew
        11 => {
            let coeff = amt * PI / 12.0;
            for k in 1..=limit {
                let kf = k as f32;
                let (s, c) = (coeff * kf * kf.ln()).sin_cos();
                out_re[k] = in_re[k] * c - in_im[k] * s;
                out_im[k] = in_re[k] * s + in_im[k] * c;
            }
        }
        _ => {
            out_re[1..=limit].copy_from_slice(&in_re[1..=limit]);
            out_im[1..=limit].copy_from_slice(&in_im[1..=limit]);
        }
    }
}

/// Pre-allocated ping-pong spectral morph buffers (zero heap allocation in `process`).
struct SpectralState {
    tables: [[f32; TABLE_SIZE + 1]; 2],
    active_buf: usize,
    xfade_rem: usize,
    xfade_total: usize,
    src_re: [f32; TABLE_SIZE / 2],
    src_im: [f32; TABLE_SIZE / 2],
    z_re: [f32; TABLE_SIZE / 2],
    z_im: [f32; TABLE_SIZE / 2],
    out_re: [f32; TABLE_SIZE / 2],
    out_im: [f32; TABLE_SIZE / 2],
    valid: bool,
    samples_since_rebuild: usize,
    last_table_idx: usize,
    last_table_pos: f32,
    last_mode: usize,
    last_amount: f32,
    last_max_harm: usize,
    last_custom_gen: u64,
}

impl SpectralState {
    fn new() -> Box<Self> {
        Box::new(Self {
            tables: [[0.0; TABLE_SIZE + 1]; 2],
            active_buf: 0,
            xfade_rem: 0,
            xfade_total: 0,
            src_re: [0.0; TABLE_SIZE / 2],
            src_im: [0.0; TABLE_SIZE / 2],
            z_re: [0.0; TABLE_SIZE / 2],
            z_im: [0.0; TABLE_SIZE / 2],
            out_re: [0.0; TABLE_SIZE / 2],
            out_im: [0.0; TABLE_SIZE / 2],
            valid: false,
            samples_since_rebuild: usize::MAX,
            last_table_idx: usize::MAX,
            last_table_pos: -1.0,
            last_mode: 0,
            last_amount: 0.0,
            last_max_harm: 0,
            last_custom_gen: 0,
        })
    }

    fn reset(&mut self) {
        self.active_buf = 0;
        self.xfade_rem = 0;
        self.xfade_total = 0;
        self.valid = false;
        self.samples_since_rebuild = usize::MAX;
        self.last_table_idx = usize::MAX;
        self.last_table_pos = -1.0;
        self.last_mode = 0;
        self.last_amount = 0.0;
        self.last_max_harm = 0;
    }

    /// In-place state copy with zero heap allocations.
    fn copy_from(&mut self, other: &Self) {
        self.tables = other.tables;
        self.active_buf = other.active_buf;
        self.xfade_rem = other.xfade_rem;
        self.xfade_total = other.xfade_total;
        self.valid = other.valid;
        self.samples_since_rebuild = other.samples_since_rebuild;
        self.last_table_idx = other.last_table_idx;
        self.last_table_pos = other.last_table_pos;
        self.last_mode = other.last_mode;
        self.last_amount = other.last_amount;
        self.last_max_harm = other.last_max_harm;
        self.last_custom_gen = other.last_custom_gen;
    }
}

struct CustomSource {
    frame_count: usize,
    frame_size: usize,
    data: Vec<f32>,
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
    unison_blend: f32,
    spectral_amount: f32,
    smooth: f32,
    phases: [f64; MAX_UNISON],
    custom_table: Option<Wavetable>,
    custom_source: Option<CustomSource>,
    custom_gen: u64,
    spectral: Box<SpectralState>,
    decimator2: OscDecimator2x,
    decimator4: OscDecimator4x,
    prev_pm: f32,
    prev_am: [f32; 2],
    last_os_factor: u8,
    dc_r: f32,
    dc_x: [f32; 2],
    dc_y: [f32; 2],
    quality_tier: u8,
    pm_seen: bool,
    min_os_factor: u8,
    // Click-free unison voice-count ramp state (zero overhead in steady state, ramp_rem == 0).
    ramp_rem: usize,
    ramp_active_unison: usize,
    ramp_gain_l: [f32; MAX_UNISON],
    ramp_gain_r: [f32; MAX_UNISON],
    ramp_step_l: [f32; MAX_UNISON],
    ramp_step_r: [f32; MAX_UNISON],
    // Persistent block-rate unison & mipmap caches (PC-060a):
    // retained across 32-sample sub-blocks and recomputed only on parameter change.
    unison_cache_valid: bool,
    cached_unison: usize,
    cached_unison_stack: usize,
    cached_detune_cents: f32,
    cached_spread: f32,
    cached_unison_blend: f32,
    voice_ratio: [f32; MAX_UNISON],
    voice_gain_l: [f32; MAX_UNISON],
    voice_gain_r: [f32; MAX_UNISON],
    cached_os_factor: u8,
    last_freq_key: f32,
    last_mip_key: f32,
    voice_inc: [f64; MAX_UNISON],
    voice_dt: [f32; MAX_UNISON],
    voice_m0: [usize; MAX_UNISON],
    voice_m1: [usize; MAX_UNISON],
    voice_mfrac: [f32; MAX_UNISON],
    uniform_mip: bool,
    cached_eco: bool,
}

trait PhaseSource {
    fn quad(&mut self, v: usize) -> Simd4;
    fn scalar(&mut self, v: usize) -> f32;
}

struct AdvancePhases<'a> {
    phases: &'a mut [f64; MAX_UNISON],
    inc: &'a [f64; MAX_UNISON],
}

impl PhaseSource for AdvancePhases<'_> {
    #[inline(always)]
    fn quad(&mut self, v: usize) -> Simd4 {
        advance_phases_4(&mut self.phases[v..], &self.inc[v..])
    }

    #[inline(always)]
    fn scalar(&mut self, v: usize) -> f32 {
        let ph = self.phases[v];
        let next = ph + self.inc[v];
        self.phases[v] = if next >= 1.0 { next - 1.0 } else { next };
        ph as f32
    }
}

struct AdvancePhasesPm<'a> {
    phases: &'a mut [f64; MAX_UNISON],
    inc: &'a [f64; MAX_UNISON],
    pm_sub: f32,
    pm_v: Simd4,
}

impl PhaseSource for AdvancePhasesPm<'_> {
    #[inline(always)]
    fn quad(&mut self, v: usize) -> Simd4 {
        simd4_wrap_unit(advance_phases_4(&mut self.phases[v..], &self.inc[v..]) + self.pm_v)
    }

    #[inline(always)]
    fn scalar(&mut self, v: usize) -> f32 {
        let ph = self.phases[v];
        let next = ph + self.inc[v];
        self.phases[v] = if next >= 1.0 { next - 1.0 } else { next };
        manifold_node::dsp_math::wrap_unit_f32(ph as f32 + self.pm_sub)
    }
}

struct SlicePhases<'a>(&'a [f32; MAX_UNISON]);

impl PhaseSource for SlicePhases<'_> {
    #[inline(always)]
    fn quad(&mut self, v: usize) -> Simd4 {
        Simd4::load_slice(&self.0[v..])
    }

    #[inline(always)]
    fn scalar(&mut self, v: usize) -> f32 {
        self.0[v]
    }
}

/// Accumulate `unison` voices in 4-wide `Simd4` quads (plus clean `unison % 4`
/// scalar tail) directly into stereo `(sum_l, sum_r)` (or mono `(sum, 0.0)` when
/// `SINGLE_CH` is true) with zero intermediate `samples` staging array.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn accum_voices_from_phases<const SINGLE_CH: bool, P: PhaseSource>(
    wt: &Wavetable,
    spectral: &SpectralState,
    use_spectral: bool,
    spectral_mix: f32,
    frame_count: usize,
    frames_idx: (usize, usize, f32),
    unison: usize,
    voice_m0: &[usize; MAX_UNISON],
    voice_m1: &[usize; MAX_UNISON],
    voice_mfrac: &[f32; MAX_UNISON],
    uniform_mip: bool,
    gain_l: &[f32; MAX_UNISON],
    gain_r: &[f32; MAX_UNISON],
    win: Option<&[f32; MAX_UNISON]>,
    mut phase_src: P,
) -> (f32, f32) {
    macro_rules! run_unison {
        ($eval4:expr, $eval1:expr) => {{
            let mut v = 0usize;
            let mut sum_l = 0.0f32;
            let mut sum_r = 0.0f32;
            if unison >= 4 {
                let mut acc_l = Simd4::zero();
                let mut acc_r = Simd4::zero();
                while v + 4 <= unison {
                    let pf = phase_src.quad(v);
                    let mut s: Simd4 = ($eval4)(v, pf);
                    if let Some(w) = win {
                        s = s * Simd4::load_slice(&w[v..]);
                    }
                    acc_l = s.mul_add(Simd4::load_slice(&gain_l[v..]), acc_l);
                    if !SINGLE_CH {
                        acc_r = s.mul_add(Simd4::load_slice(&gain_r[v..]), acc_r);
                    }
                    v += 4;
                }
                sum_l = acc_l.hsum();
                if !SINGLE_CH {
                    sum_r = acc_r.hsum();
                }
            }
            while v < unison {
                let pf = phase_src.scalar(v);
                let mut s: f32 = ($eval1)(v, pf);
                if let Some(w) = win {
                    s *= w[v];
                }
                sum_l += s * gain_l[v];
                if !SINGLE_CH {
                    sum_r += s * gain_r[v];
                }
                v += 1;
            }
            (sum_l, sum_r)
        }};
    }

    if use_spectral {
        let cur = &spectral.tables[spectral.active_buf];
        if spectral_mix >= 1.0 {
            run_unison!(
                |_v, pf| {
                    let (idx, frac) = table_idx_frac_4(pf);
                    sample_table_linear_x4(cur, idx, frac)
                },
                |_v, pf| sample_table_linear(cur, pf)
            )
        } else {
            let prev = &spectral.tables[1 - spectral.active_buf];
            let mix_v = Simd4::splat(spectral_mix);
            run_unison!(
                |_v, pf| {
                    let (idx, frac) = table_idx_frac_4(pf);
                    let s_cur = sample_table_linear_x4(cur, idx, frac);
                    let s_prev = sample_table_linear_x4(prev, idx, frac);
                    (s_cur - s_prev).mul_add(mix_v, s_prev)
                },
                |_v, pf| {
                    let s_cur = sample_table_linear(cur, pf);
                    let s_prev = sample_table_linear(prev, pf);
                    s_prev + (s_cur - s_prev) * spectral_mix
                }
            )
        }
    } else if frame_count == 0 {
        run_unison!(
            |_v, pf: Simd4| {
                let a = pf.to_array();
                Simd4::new(
                    (TAU * a[0]).sin(),
                    (TAU * a[1]).sin(),
                    (TAU * a[2]).sin(),
                    (TAU * a[3]).sin(),
                )
            },
            |_v, pf: f32| (TAU * pf).sin()
        )
    } else {
        let (f0, f1, ffrac) = frames_idx;
        if f0 == f1 {
            let frame0 = &wt.frames[f0];
            if uniform_mip {
                let tbl = &frame0.mips[voice_m0[0]];
                run_unison!(
                    |_v, pf| {
                        let (idx, frac) = table_idx_frac_4(pf);
                        sample_table_linear_x4(tbl, idx, frac)
                    },
                    |_v, pf| sample_table_linear(tbl, pf)
                )
            } else {
                run_unison!(
                    |v, pf| {
                        let (idx, frac) = table_idx_frac_4(pf);
                        frame0.sample_precomputed_x4(
                            idx,
                            frac,
                            &voice_m0[v..],
                            &voice_m1[v..],
                            &voice_mfrac[v..],
                        )
                    },
                    |v, pf| frame0.sample_precomputed(pf, voice_m0[v], voice_m1[v], voice_mfrac[v])
                )
            }
        } else {
            let frame0 = &wt.frames[f0];
            let frame1 = &wt.frames[f1];
            let ffrac_v = Simd4::splat(ffrac);
            if uniform_mip {
                let m0 = voice_m0[0];
                let tbl0 = &frame0.mips[m0];
                let tbl1 = &frame1.mips[m0];
                run_unison!(
                    |_v, pf| {
                        let (idx, frac) = table_idx_frac_4(pf);
                        let s0 = sample_table_linear_x4(tbl0, idx, frac);
                        let s1 = sample_table_linear_x4(tbl1, idx, frac);
                        (s1 - s0).mul_add(ffrac_v, s0)
                    },
                    |_v, pf| {
                        let s0 = sample_table_linear(tbl0, pf);
                        let s1 = sample_table_linear(tbl1, pf);
                        s0 + (s1 - s0) * ffrac
                    }
                )
            } else {
                run_unison!(
                    |v, pf| {
                        let (idx, frac) = table_idx_frac_4(pf);
                        let m0 = &voice_m0[v..];
                        let m1 = &voice_m1[v..];
                        let mf = &voice_mfrac[v..];
                        let s0 = frame0.sample_precomputed_x4(idx, frac, m0, m1, mf);
                        let s1 = frame1.sample_precomputed_x4(idx, frac, m0, m1, mf);
                        (s1 - s0).mul_add(ffrac_v, s0)
                    },
                    |v, pf| {
                        let m0 = voice_m0[v];
                        let m1 = voice_m1[v];
                        let mf = voice_mfrac[v];
                        let s0 = frame0.sample_precomputed(pf, m0, m1, mf);
                        let s1 = frame1.sample_precomputed(pf, m0, m1, mf);
                        s0 + (s1 - s0) * ffrac
                    }
                )
            }
        }
    }
}

/// Evaluate and stereo/mono-accumulate all `unison` voices for one (possibly oversampled)
/// substep using 4-wide `Simd4` across phase advance/wrap, table interpolation, dual-mip /
/// dual-frame crossfade, windowing, and pan accumulation.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn eval_substep_accum<const SINGLE_CH: bool>(
    wt: &Wavetable,
    spectral: &SpectralState,
    use_spectral: bool,
    spectral_mix: f32,
    frame_count: usize,
    frames_idx: (usize, usize, f32),
    unison: usize,
    warp_mode: usize,
    warp: f32,
    pm_active: bool,
    pm_sub: f32,
    eco: bool,
    phases: &mut [f64; MAX_UNISON],
    voice_inc: &[f64; MAX_UNISON],
    voice_dt: &[f32; MAX_UNISON],
    voice_m0: &[usize; MAX_UNISON],
    voice_m1: &[usize; MAX_UNISON],
    voice_mfrac: &[f32; MAX_UNISON],
    uniform_mip: bool,
    gain_l: &[f32; MAX_UNISON],
    gain_r: &[f32; MAX_UNISON],
) -> (f32, f32) {
    let warp_active = warp_mode != 0 && warp_mode != WARP_MODE_AM && warp.abs() >= 1e-4;
    if !warp_active {
        if pm_active {
            let phase_src = AdvancePhasesPm {
                phases,
                inc: voice_inc,
                pm_sub,
                pm_v: Simd4::splat(pm_sub),
            };
            accum_voices_from_phases::<SINGLE_CH, _>(
                wt,
                spectral,
                use_spectral,
                spectral_mix,
                frame_count,
                frames_idx,
                unison,
                voice_m0,
                voice_m1,
                voice_mfrac,
                uniform_mip,
                gain_l,
                gain_r,
                None,
                phase_src,
            )
        } else {
            let phase_src = AdvancePhases {
                phases,
                inc: voice_inc,
            };
            accum_voices_from_phases::<SINGLE_CH, _>(
                wt,
                spectral,
                use_spectral,
                spectral_mix,
                frame_count,
                frames_idx,
                unison,
                voice_m0,
                voice_m1,
                voice_mfrac,
                uniform_mip,
                gain_l,
                gain_r,
                None,
                phase_src,
            )
        }
    } else {
        let mut wp = [0.0f32; MAX_UNISON];
        let mut v = 0usize;
        if pm_active {
            let pm_v = Simd4::splat(pm_sub);
            while v + 4 <= unison {
                let pf =
                    simd4_wrap_unit(advance_phases_4(&mut phases[v..], &voice_inc[v..]) + pm_v);
                pf.store_slice(&mut wp[v..]);
                v += 4;
            }
            while v < unison {
                let ph = phases[v];
                wp[v] = manifold_node::dsp_math::wrap_unit_f32(ph as f32 + pm_sub);
                let next = ph + voice_inc[v];
                phases[v] = if next >= 1.0 { next - 1.0 } else { next };
                v += 1;
            }
        } else {
            while v + 4 <= unison {
                let pf = advance_phases_4(&mut phases[v..], &voice_inc[v..]);
                pf.store_slice(&mut wp[v..]);
                v += 4;
            }
            while v < unison {
                let ph = phases[v];
                wp[v] = ph as f32;
                let next = ph + voice_inc[v];
                phases[v] = if next >= 1.0 { next - 1.0 } else { next };
                v += 1;
            }
        }

        let mut win = [1.0f32; MAX_UNISON];
        let has_win = apply_warp_voices(warp_mode, warp, unison, voice_dt, eco, &mut wp, &mut win);
        let win_opt = has_win.then_some(&win);
        accum_voices_from_phases::<SINGLE_CH, _>(
            wt,
            spectral,
            use_spectral,
            spectral_mix,
            frame_count,
            frames_idx,
            unison,
            voice_m0,
            voice_m1,
            voice_mfrac,
            uniform_mip,
            gain_l,
            gain_r,
            win_opt,
            SlicePhases(&wp),
        )
    }
}

#[inline(always)]
fn resolve_frame_indices(frame_count: usize, table_pos: f32) -> (usize, usize, f32) {
    if frame_count <= 1 {
        (0, 0, 0.0)
    } else {
        let pos = table_pos.clamp(0.0, 1.0) * (frame_count - 1) as f32;
        let a = (pos.floor() as usize).min(frame_count - 1);
        let frac = pos - a as f32;
        let b = if frac < 0.005 {
            a
        } else {
            (a + 1).min(frame_count - 1)
        };
        (a, b, frac)
    }
}

impl WavetableOsc {
    pub fn new(sample_rate: f32, initial: [f32; PARAM_COUNT]) -> Self {
        // Ensure shared built-in bank and half-band taps are ready off the audio thread.
        let _ = builtin_bank();
        let _ = decim_taps();
        let sr = sample_rate.max(1.0);
        let smooth = (1.0 - (-1.0 / (0.005 * sr)).exp()).clamp(1e-5, 1.0);
        // ~10 Hz 1-pole DC blocker for asymmetric warp/PM/AM modes (prevents DC rail-locking downstream filters)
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
            unison_blend: target[11],
            spectral_amount: target[15],
            smooth,
            phases: [0.0; MAX_UNISON],
            custom_table: None,
            custom_source: None,
            custom_gen: 0,
            spectral: SpectralState::new(),
            decimator2: OscDecimator2x::new(),
            decimator4: OscDecimator4x::new(),
            prev_pm: 0.0,
            prev_am: [0.0; 2],
            last_os_factor: 1,
            dc_r,
            dc_x: [0.0; 2],
            dc_y: [0.0; 2],
            quality_tier: 0,
            pm_seen: false,
            min_os_factor: 1,
            ramp_rem: 0,
            ramp_active_unison: 0,
            ramp_gain_l: [0.0; MAX_UNISON],
            ramp_gain_r: [0.0; MAX_UNISON],
            ramp_step_l: [0.0; MAX_UNISON],
            ramp_step_r: [0.0; MAX_UNISON],
            unison_cache_valid: false,
            cached_unison: 0,
            cached_unison_stack: 0,
            cached_detune_cents: -1.0,
            cached_spread: -1.0,
            cached_unison_blend: -1.0,
            voice_ratio: [1.0; MAX_UNISON],
            voice_gain_l: [0.0; MAX_UNISON],
            voice_gain_r: [0.0; MAX_UNISON],
            cached_os_factor: 0,
            last_freq_key: -1.0,
            last_mip_key: -1.0,
            voice_inc: [0.0; MAX_UNISON],
            voice_dt: [0.0; MAX_UNISON],
            voice_m0: [0; MAX_UNISON],
            voice_m1: [0; MAX_UNISON],
            voice_mfrac: [0.0; MAX_UNISON],
            uniform_mip: false,
            cached_eco: false,
        };
        osc.seed_phases();
        osc
    }

    #[inline]
    fn invalidate_caches(&mut self) {
        self.unison_cache_valid = false;
        self.cached_os_factor = 0;
        self.last_freq_key = -1.0;
        self.last_mip_key = -1.0;
    }

    fn seed_phases(&mut self) {
        let rand_amt = f64::from(self.target[8].clamp(0.0, 1.0));
        let offset = f64::from(self.target[13].clamp(0.0, 1.0));
        // Deterministic golden-ratio phase scatter so unison voices never flam together
        const PHI: f64 = 0.618_033_988_749_894_9;
        for (v, phase) in self.phases.iter_mut().enumerate() {
            let scatter = if v == 0 {
                0.0
            } else {
                ((v as f64 * PHI) % 1.0) * rand_amt
            };
            *phase = manifold_node::dsp_math::wrap_unit_f64(offset + scatter);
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
        let Some(total) = frame_count.checked_mul(frame_size) else {
            return false;
        };
        if data.len() < total {
            return false;
        }
        let mut frames = Vec::with_capacity(frame_count);
        for f in 0..frame_count {
            let start = f * frame_size;
            frames.push(MipFrame::from_pcm(&data[start..start + frame_size]));
        }
        self.custom_table = Some(Wavetable { frames });
        self.custom_source = Some(CustomSource {
            frame_count,
            frame_size,
            data: data[..total].to_vec(),
        });
        self.custom_gen = self.custom_gen.wrapping_add(1);
        self.invalidate_caches();
        true
    }

    /// Export single-cycle waveforms for the selected table (`slot == 0`) or
    /// explicit table index (`slot = 1..=9` -> table `0..=8`).
    /// For the custom table (`8`), returns the exact imported source frames
    /// losslessly (`meta = [frame_count, frame_size, table_index]`); for built-in
    /// tables, returns mip 0 (`meta = [frame_count, TABLE_SIZE, table_index]`).
    /// Zero heap allocation.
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
        if table_idx == CUSTOM_TABLE_INDEX
            && let Some(src) = &self.custom_source
        {
            let total = src.data.len();
            if meta_out.is_empty() && data_out.is_empty() {
                return Some((3, total));
            }
            let meta = [
                src.frame_count as f32,
                src.frame_size as f32,
                table_idx as f32,
            ];
            let meta_written = meta.len().min(meta_out.len());
            meta_out[..meta_written].copy_from_slice(&meta[..meta_written]);

            let start = offset as usize;
            if start >= total || data_out.is_empty() {
                return Some((meta_written, 0));
            }
            let count = (total - start).min(data_out.len());
            data_out[..count].copy_from_slice(&src.data[start..start + count]);
            return Some((meta_written, count));
        }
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

    /// Set the active per-block quality tier (`0` = Studio, `1` = Live, `2` = Eco).
    /// Affects only zero-PDC-jump levers (unison cap & spectral hop cadence); never alters latency.
    #[inline]
    pub fn set_quality_tier(&mut self, tier: u8) {
        self.quality_tier = tier;
    }

    /// Enforce a minimum oversampling factor (`1`, `2`, or `4`) so stereo-split L/R
    /// instances stay identically phase- and latency-aligned.
    #[inline]
    pub fn set_min_os_factor(&mut self, factor: u8) {
        self.min_os_factor = match factor {
            4.. => 4,
            2 | 3 => 2,
            _ => 1,
        };
    }

    /// Whether audio input port 0 (`pm`) currently affects output (either via
    /// phase modulation `pmIndex > 0` or AM warp mode `warpMode == AM && |warp| > 0`).
    #[inline]
    pub fn uses_pm_input(&self) -> bool {
        let warp_mode = (self.target[3].round() as usize).min(NUM_WARP_MODES - 1);
        if warp_mode == WARP_MODE_AM {
            self.warp.abs() > 1e-4 || self.target[4].abs() > 1e-4
        } else {
            self.pm_index > 1e-4 || self.target[9] > 1e-4
        }
    }

    /// Resolve the active oversampling factor (`1`, `2`, or `4`) for the current parameters
    /// and PM connection state, completely invariant across `QualityTier`.
    #[inline]
    pub fn resolve_os_factor(&self, has_pm: bool) -> u8 {
        let warp_mode = (self.target[3].round() as usize).min(NUM_WARP_MODES - 1);
        let is_am_mode = warp_mode == WARP_MODE_AM;
        let phase_warp_active = warp_mode != 0
            && !is_am_mode
            && (self.warp.abs() > 1e-4 || self.target[4].abs() > 1e-4);
        let am_active =
            is_am_mode && has_pm && (self.warp.abs() > 1e-4 || self.target[4].abs() > 1e-4);
        let pm_active = !is_am_mode && has_pm && (self.pm_index > 1e-4 || self.target[9] > 1e-4);
        let natural: u8 = if (phase_warp_active && matches!(warp_mode, 2 | 6))
            || (pm_active && (self.pm_index > 0.25 || self.target[9] > 0.25))
        {
            4
        } else if phase_warp_active || am_active || pm_active {
            2
        } else {
            1
        };
        natural.max(self.min_os_factor)
    }

    /// Exact integer host-rate PDC latency in samples for the active oversampling decimator
    /// (`0` at 1×, `15` at 2×, `18` at 4×). Always invariant across `QualityTier`.
    #[inline]
    pub fn latency_samples(&self) -> usize {
        match self.resolve_os_factor(self.pm_seen) {
            1 => 0,
            2 => OscDecimator2x::latency_samples(),
            _ => OscDecimator4x::latency_samples(),
        }
    }

    pub fn reset(&mut self) {
        self.freq_hz = self.target[1];
        self.table_pos = self.target[2];
        self.warp = self.target[4];
        self.detune_cents = self.target[6];
        self.spread = self.target[7];
        self.pm_index = self.target[9];
        self.level = self.target[10];
        self.unison_blend = self.target[11];
        self.spectral_amount = self.target[15];
        self.spectral.reset();
        self.decimator2.reset();
        self.decimator4.reset();
        self.prev_pm = 0.0;
        self.prev_am = [0.0; 2];
        self.last_os_factor = 1;
        self.dc_x = [0.0; 2];
        self.dc_y = [0.0; 2];
        self.pm_seen = false;
        self.min_os_factor = 1;
        self.ramp_rem = 0;
        self.ramp_active_unison = 0;
        self.ramp_gain_l = [0.0; MAX_UNISON];
        self.ramp_gain_r = [0.0; MAX_UNISON];
        self.ramp_step_l = [0.0; MAX_UNISON];
        self.ramp_step_r = [0.0; MAX_UNISON];
        self.invalidate_caches();
        self.seed_phases();
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if (self.sample_rate - previous.sample_rate).abs() > 1.0 {
            return false;
        }
        self.phases = previous.phases;
        self.freq_hz = previous.freq_hz;
        self.table_pos = previous.table_pos;
        self.warp = previous.warp;
        self.detune_cents = previous.detune_cents;
        self.spread = previous.spread;
        self.pm_index = previous.pm_index;
        self.level = previous.level;
        self.unison_blend = previous.unison_blend;
        self.spectral_amount = previous.spectral_amount;
        self.spectral.copy_from(&previous.spectral);
        self.decimator2 = previous.decimator2.clone();
        self.decimator4 = previous.decimator4.clone();
        self.prev_pm = previous.prev_pm;
        self.prev_am = previous.prev_am;
        self.last_os_factor = previous.last_os_factor;
        self.dc_x = previous.dc_x;
        self.dc_y = previous.dc_y;
        self.quality_tier = previous.quality_tier;
        self.pm_seen = previous.pm_seen;
        self.min_os_factor = previous.min_os_factor;
        self.ramp_rem = previous.ramp_rem;
        self.ramp_active_unison = previous.ramp_active_unison;
        self.ramp_gain_l = previous.ramp_gain_l;
        self.ramp_gain_r = previous.ramp_gain_r;
        self.ramp_step_l = previous.ramp_step_l;
        self.ramp_step_r = previous.ramp_step_r;
        self.invalidate_caches();
        true
    }

    /// Adopt only right-channel decimator and DC-blocker history when reconverging
    /// from single-channel stereo-split mode back to the single-instance stereo path.
    pub fn sync_right_channel_from(&mut self, other: &Self) {
        if (self.sample_rate - other.sample_rate).abs() > 1.0 {
            return;
        }
        self.decimator2.copy_channel_from(1, &other.decimator2);
        self.decimator4.copy_channel_from(1, &other.decimator4);
        self.dc_x[1] = other.dc_x[1];
        self.dc_y[1] = other.dc_y[1];
        self.prev_am[1] = other.prev_am[1];
    }

    /// Recompute the ping-pong spectral frame buffer when dirty, throttled to a
    /// minimum hop cadence (~5.3 ms / 256 samples @ 48 kHz) for smooth continuous
    /// modulation while rebuilding immediately on structural changes (mode/table/reset).
    /// Zero forward FFTs, zero heap allocations, zero locks.
    #[allow(clippy::too_many_arguments)]
    fn prepare_spectral_block(
        &mut self,
        table_idx: usize,
        spectral_mode: usize,
        warp_mode: usize,
        os_factor: u8,
        voice_ratio: &[f32; MAX_UNISON],
        unison: usize,
        frames: usize,
    ) {
        // Skip resynthesis completely when the oscillator is silent.
        if self.level <= 1e-6 && self.target[10] <= 1e-6 {
            return;
        }

        let max_ratio = voice_ratio[..unison].iter().copied().fold(1.0f32, f32::max);
        let warp_stretch = warp_slope_stretch(warp_mode, self.warp);
        let eval_sr = self.sample_rate * f32::from(os_factor);
        let max_freq = (self.freq_hz * max_ratio * warp_stretch).clamp(15.0, eval_sr * 0.45);
        let max_harm =
            (((eval_sr * 0.45) / max_freq).floor() as usize).clamp(1, TABLE_SIZE / 2 - 1);

        let structural_dirty = !self.spectral.valid
            || self.spectral.last_table_idx != table_idx
            || self.spectral.last_mode != spectral_mode
            || self.spectral.last_custom_gen != self.custom_gen;
        let mod_dirty = self.spectral.last_max_harm != max_harm
            || (self.spectral.last_table_pos - self.table_pos).abs() > 1e-4
            || (self.spectral.last_amount - self.spectral_amount).abs() > 1e-4;

        let hop_floor = match self.quality_tier {
            1 => 384,
            2.. => 512,
            _ => 256,
        };
        let min_hop = ((self.sample_rate * (hop_floor as f32 / 48_000.0)).round() as usize)
            .clamp(hop_floor, 2048);
        if !structural_dirty
            && (!mod_dirty
                || self.spectral.xfade_rem > 0
                || self.spectral.samples_since_rebuild < min_hop)
        {
            self.spectral.samples_since_rebuild =
                self.spectral.samples_since_rebuild.saturating_add(frames);
            return;
        }

        let bank = builtin_bank();
        let wt: &Wavetable = if table_idx == CUSTOM_TABLE_INDEX {
            self.custom_table.as_ref().unwrap_or(&bank.tables[0])
        } else {
            &bank.tables[table_idx.min(BUILTIN_TABLES - 1)]
        };
        let frame_count = wt.frames.len();
        if frame_count == 0 {
            return;
        }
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

        let sp = &mut *self.spectral;
        let frame0 = &wt.frames[f0];
        let src_peak = if f0 == f1 {
            apply_spectral_morph(
                spectral_mode,
                self.spectral_amount,
                max_harm,
                &frame0.spec_re,
                &frame0.spec_im,
                &mut sp.out_re,
                &mut sp.out_im,
            );
            frame0.mip0_peak
        } else {
            let frame1 = &wt.frames[f1];
            let inv = 1.0 - ffrac;
            for k in 1..TABLE_SIZE / 2 {
                sp.src_re[k] = frame0.spec_re[k] * inv + frame1.spec_re[k] * ffrac;
                sp.src_im[k] = frame0.spec_im[k] * inv + frame1.spec_im[k] * ffrac;
            }
            apply_spectral_morph(
                spectral_mode,
                self.spectral_amount,
                max_harm,
                &sp.src_re,
                &sp.src_im,
                &mut sp.out_re,
                &mut sp.out_im,
            );
            frame0.mip0_peak * inv + frame1.mip0_peak * ffrac
        };

        // Apply Gibbs-suppressing upper-band taper and zero bins above max_harm.
        sp.out_re[0] = 0.0;
        sp.out_im[0] = 0.0;
        let taper_start = (max_harm * 3) / 4;
        if max_harm < TABLE_SIZE / 2 - 1 && max_harm > 4 {
            let inv_span = PI / (max_harm - taper_start) as f32;
            for k in (taper_start + 1)..=max_harm {
                let sigma = 0.5 * (1.0 + ((k - taper_start) as f32 * inv_span).cos());
                sp.out_re[k] *= sigma;
                sp.out_im[k] *= sigma;
            }
        }
        if max_harm + 1 < TABLE_SIZE / 2 {
            sp.out_re[max_harm + 1..].fill(0.0);
            sp.out_im[max_harm + 1..].fill(0.0);
        }

        let next_buf = if sp.valid { 1 - sp.active_buf } else { 0 };
        let peak = real_ifft_1024(
            &sp.out_re,
            &sp.out_im,
            &mut sp.z_re,
            &mut sp.z_im,
            &mut sp.tables[next_buf],
        );

        let scale = if peak < 1e-5 {
            0.0
        } else if matches!(spectral_mode, 9 | 11) {
            // Phase-only modes preserve exact harmonic magnitudes (only guard extreme spikes).
            if peak > 2.5 { 2.5 / peak } else { 1.0 }
        } else if matches!(spectral_mode, 7 | 8) {
            // Spectral filters preserve natural passband gain (only guard resonant peaks).
            if peak > 1.25 { 1.25 / peak } else { 1.0 }
        } else {
            // Energy-reshaping modes stay safely normalized near source peak.
            let target_peak = src_peak.clamp(0.5, 1.0);
            (target_peak / peak).min(4.0)
        };

        let dst = &mut sp.tables[next_buf];
        for slot in &mut dst[..TABLE_SIZE] {
            *slot = (*slot * scale).clamp(-2.5, 2.5);
        }
        dst[TABLE_SIZE] = dst[0];

        if sp.valid {
            sp.active_buf = next_buf;
            sp.xfade_total = frames.clamp(32, 128).min(min_hop);
            sp.xfade_rem = sp.xfade_total;
        } else {
            sp.active_buf = 0;
            sp.xfade_total = 0;
            sp.xfade_rem = 0;
        }

        sp.valid = true;
        sp.samples_since_rebuild = 0;
        sp.last_table_idx = table_idx;
        sp.last_table_pos = self.table_pos;
        sp.last_mode = spectral_mode;
        sp.last_amount = self.spectral_amount;
        sp.last_max_harm = max_harm;
        sp.last_custom_gen = self.custom_gen;
    }

    #[allow(clippy::too_many_arguments)]
    fn transition_oversample(
        &mut self,
        table_idx: usize,
        spectral_mode: usize,
        old_os: u8,
        new_os: u8,
        unison: usize,
        warp_mode: usize,
        pm_active: bool,
        am_active: bool,
    ) {
        let bank = builtin_bank();
        let wt: &Wavetable = if table_idx == CUSTOM_TABLE_INDEX {
            self.custom_table.as_ref().unwrap_or(&bank.tables[0])
        } else {
            &bank.tables[table_idx.min(BUILTIN_TABLES - 1)]
        };
        let inv_sr = 1.0 / f64::from(self.sample_rate);
        let max_vf = self.sample_rate * 0.45;
        let base_f = self.freq_hz;
        let old_delay = os_delay_base(old_os);

        // Recover exact output-aligned phase at the transition boundary.
        let mut out_phases = self.phases;
        for (v, dst) in out_phases.iter_mut().enumerate().take(unison) {
            let vf = (base_f * self.voice_ratio[v]).clamp(10.0, max_vf);
            let inc_1x = f64::from(vf) * inv_sr;
            *dst = manifold_node::dsp_math::wrap_unit_f64(self.phases[v] - old_delay * inc_1x);
        }

        self.last_os_factor = new_os;
        if new_os == 1 {
            self.phases = out_phases;
            return;
        }

        let eval_sr = self.sample_rate * f32::from(new_os);
        let inv_eval_sr = inv_sr / f64::from(new_os);
        let table_over_sr = TABLE_SIZE as f32 / eval_sr;
        let warp_stretch = warp_slope_stretch(warp_mode, self.warp);
        let eco = self.quality_tier >= 2;
        let mut voice_inc = [0.0f64; MAX_UNISON];
        let mut voice_dt = [0.0f32; MAX_UNISON];
        let mut voice_m0 = [0usize; MAX_UNISON];
        let mut voice_m1 = [0usize; MAX_UNISON];
        let mut voice_mfrac = [0.0f32; MAX_UNISON];
        let mut uniform_mip = true;
        for v in 0..unison {
            let vf = (base_f * self.voice_ratio[v]).clamp(10.0, max_vf);
            let inc = f64::from(vf) * inv_eval_sr;
            voice_inc[v] = inc;
            voice_dt[v] = inc as f32;
            let cycles_per_table = (vf * warp_stretch) * table_over_sr;
            let mip_f = (cycles_per_table * 2.0)
                .max(1.0)
                .log2()
                .clamp(0.0, (NUM_MIPS - 1) as f32);
            let (m0, m1, mfrac) = if eco {
                let m = (mip_f.round() as usize).min(NUM_MIPS - 1);
                (m, m, 0.0)
            } else {
                let m0 = (mip_f.floor() as usize).min(NUM_MIPS - 1);
                let mfrac = (mip_f - m0 as f32).clamp(0.0, 1.0);
                let m1 = if mfrac < 0.02 {
                    m0
                } else {
                    (m0 + 1).min(NUM_MIPS - 1)
                };
                (m0, m1, mfrac)
            };
            voice_m0[v] = m0;
            voice_m1[v] = m1;
            voice_mfrac[v] = mfrac;
            if m0 != m1 || m0 != voice_m0[0] {
                uniform_mip = false;
            }
        }
        let frame_count = wt.frames.len();
        let frames_idx = resolve_frame_indices(frame_count, self.table_pos);
        let use_spectral = spectral_mode != 0 && self.spectral.valid;
        let gain = self.level;
        let pm_hold = self.prev_pm;
        let am_l_gain = if am_active {
            am_mod_gain(self.warp, self.prev_am[0])
        } else {
            1.0
        };
        let am_r_gain = if am_active {
            am_mod_gain(self.warp, self.prev_am[1])
        } else {
            1.0
        };
        if new_os == 2 {
            // OscDecimator2x: 30 priming calls (60 2x-substeps) starting 31 substeps back
            // fill the full 59-tap half-band FIR and land phase at output_phase + 29*inc_2x
            // so the very next real call outputs exact `output_phase`.
            self.decimator2.reset();
            for v in 0..unison {
                self.phases[v] =
                    manifold_node::dsp_math::wrap_unit_f64(out_phases[v] - 31.0 * voice_inc[v]);
            }
            for _ in 0..30 {
                let mut sub = [[0.0f32; 2]; 2];
                for slot in &mut sub {
                    let (acc_l, acc_r) = eval_substep_accum::<false>(
                        wt,
                        &self.spectral,
                        use_spectral,
                        1.0,
                        frame_count,
                        frames_idx,
                        unison,
                        warp_mode,
                        self.warp,
                        pm_active,
                        pm_hold,
                        eco,
                        &mut self.phases,
                        &voice_inc,
                        &voice_dt,
                        &voice_m0,
                        &voice_m1,
                        &voice_mfrac,
                        uniform_mip,
                        &self.voice_gain_l,
                        &self.voice_gain_r,
                    );
                    *slot = [acc_l * gain * am_l_gain, acc_r * gain * am_r_gain];
                }
                let _ = self.decimator2.process(sub);
            }
        } else {
            // OscDecimator4x: 37 priming calls (148 4x-substeps) starting 77 substeps back
            // fill both cascaded stages and land phase at output_phase + 71*inc_4x
            // so the very next real call outputs exact `output_phase`.
            self.decimator4.reset();
            for v in 0..unison {
                self.phases[v] =
                    manifold_node::dsp_math::wrap_unit_f64(out_phases[v] - 77.0 * voice_inc[v]);
            }
            for _ in 0..37 {
                let mut sub = [[0.0f32; 2]; 4];
                for slot in &mut sub {
                    let (acc_l, acc_r) = eval_substep_accum::<false>(
                        wt,
                        &self.spectral,
                        use_spectral,
                        1.0,
                        frame_count,
                        frames_idx,
                        unison,
                        warp_mode,
                        self.warp,
                        pm_active,
                        pm_hold,
                        eco,
                        &mut self.phases,
                        &voice_inc,
                        &voice_dt,
                        &voice_m0,
                        &voice_m1,
                        &voice_mfrac,
                        uniform_mip,
                        &self.voice_gain_l,
                        &self.voice_gain_r,
                    );
                    *slot = [acc_l * gain * am_l_gain, acc_r * gain * am_r_gain];
                }
                let _ = self.decimator4.process(sub);
            }
        }
    }

    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    fn refresh_freq_and_mip_cache(
        &mut self,
        base_f: f32,
        warp_stretch: f32,
        unison: usize,
        max_vf: f32,
        inv_eval_sr: f64,
        table_over_sr: f32,
        eco: bool,
    ) {
        if (base_f - self.last_freq_key).abs() > base_f * 1e-5 {
            self.last_freq_key = base_f;
            for v in 0..unison {
                let vf = (base_f * self.voice_ratio[v]).clamp(10.0, max_vf);
                let inc = f64::from(vf) * inv_eval_sr;
                self.voice_inc[v] = inc;
                self.voice_dt[v] = inc as f32;
            }
        }
        let mip_key = base_f * warp_stretch;
        if eco != self.cached_eco || (mip_key - self.last_mip_key).abs() > mip_key * 0.01 {
            self.cached_eco = eco;
            self.last_mip_key = mip_key;
            let mut uniform = true;
            for v in 0..unison {
                let vf = (base_f * self.voice_ratio[v]).clamp(10.0, max_vf);
                let cycles_per_table = (vf * warp_stretch) * table_over_sr;
                let mip_f = (cycles_per_table * 2.0)
                    .max(1.0)
                    .log2()
                    .clamp(0.0, (NUM_MIPS - 1) as f32);
                let (m0, m1, mfrac) = if eco {
                    let m = (mip_f.round() as usize).min(NUM_MIPS - 1);
                    (m, m, 0.0)
                } else {
                    let m0 = (mip_f.floor() as usize).min(NUM_MIPS - 1);
                    let mfrac = (mip_f - m0 as f32).clamp(0.0, 1.0);
                    let m1 = if mfrac < 0.02 {
                        m0
                    } else {
                        (m0 + 1).min(NUM_MIPS - 1)
                    };
                    (m0, m1, mfrac)
                };
                self.voice_m0[v] = m0;
                self.voice_m1[v] = m1;
                self.voice_mfrac[v] = mfrac;
                if m0 != m1 || m0 != self.voice_m0[0] {
                    uniform = false;
                }
            }
            self.uniform_mip = uniform;
        }
    }

    pub fn process_planar(&mut self, pm: Option<[&[f32]; 2]>, output: [&mut [f32]; 2]) {
        let [out_l, out_r] = output;
        self.process_impl::<false>(0, pm, out_l, out_r);
    }

    /// Evaluate ONLY channel `ch` (`0` = L, `1` = R) into `output`, computing a single
    /// unison gain dot product, single half-band decimator channel, and single DC blocker.
    pub fn process_channel(&mut self, ch: usize, pm: Option<[&[f32]; 2]>, output: &mut [f32]) {
        let mut empty = [];
        self.process_impl::<true>(ch & 1, pm, output, &mut empty);
    }

    fn process_impl<const SINGLE_CH: bool>(
        &mut self,
        ch: usize,
        pm: Option<[&[f32]; 2]>,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) {
        let frames = if SINGLE_CH {
            out_l.len()
        } else {
            out_l.len().min(out_r.len())
        };
        if frames == 0 {
            return;
        }

        let table_idx = (self.target[0].round() as usize).min(NUM_TABLES - 1);
        let warp_mode = (self.target[3].round() as usize).min(NUM_WARP_MODES - 1);
        let authored_unison = (self.target[5].round() as usize).clamp(1, MAX_UNISON);
        let eff_unison = match self.quality_tier {
            1 => authored_unison.min(8),
            2.. => authored_unison.min(4),
            _ => authored_unison,
        };
        let unison_stack = (self.target[12].round() as usize).min(NUM_UNISON_STACK_MODES - 1);
        let spectral_mode = (self.target[14].round() as usize).min(NUM_SPECTRAL_MODES - 1);
        self.pm_seen = pm.is_some();

        let inv_sr = 1.0 / f64::from(self.sample_rate);
        let inv_tau = 1.0 / TAU;

        // Block-rate smoothing (skipped completely when settled so held notes never touch powi).
        let need_block_smooth = (self.target[6] - self.detune_cents).abs() > 1e-6
            || (self.target[7] - self.spread).abs() > 1e-6
            || (self.target[11] - self.unison_blend).abs() > 1e-6
            || (self.target[15] - self.spectral_amount).abs() > 1e-6;
        let block_smooth = if need_block_smooth {
            let bs = (1.0 - (1.0 - self.smooth).powi(frames.min(128) as i32)).min(1.0);
            self.detune_cents += (self.target[6] - self.detune_cents) * bs;
            self.spread += (self.target[7] - self.spread) * bs;
            self.unison_blend += (self.target[11] - self.unison_blend) * bs;
            self.spectral_amount += (self.target[15] - self.spectral_amount) * bs;
            if (self.target[6] - self.detune_cents).abs() <= 1e-6 {
                self.detune_cents = self.target[6];
            }
            if (self.target[7] - self.spread).abs() <= 1e-6 {
                self.spread = self.target[7];
            }
            if (self.target[11] - self.unison_blend).abs() <= 1e-6 {
                self.unison_blend = self.target[11];
            }
            if (self.target[15] - self.spectral_amount).abs() <= 1e-6 {
                self.spectral_amount = self.target[15];
            }
            bs
        } else {
            0.0
        };

        // Recompute unison ratios & L/R gains ONLY when unison inputs actually change (PC-060a).
        let unison_dirty = !self.unison_cache_valid
            || self.cached_unison != eff_unison
            || self.cached_unison_stack != unison_stack
            || (self.cached_detune_cents - self.detune_cents).abs() > 1e-4
            || (self.cached_spread - self.spread).abs() > 1e-5
            || (self.cached_unison_blend - self.unison_blend).abs() > 1e-5;
        if unison_dirty {
            let prev_active = if self.ramp_rem > 0 {
                self.ramp_active_unison
            } else if self.unison_cache_valid {
                self.cached_unison
            } else {
                0
            };
            let unison_count_changed = self.unison_cache_valid && self.cached_unison != eff_unison;
            let old_ratios = self.voice_ratio;
            if unison_count_changed && self.ramp_rem == 0 {
                self.ramp_gain_l = self.voice_gain_l;
                self.ramp_gain_r = self.voice_gain_r;
            }
            let (mut ratios, gains_l, gains_r) = compute_unison_voices(
                eff_unison,
                self.detune_cents,
                self.spread,
                self.unison_blend,
                unison_stack,
            );
            if unison_count_changed && prev_active > eff_unison {
                // Keep fading-out voices on their previous pitch ratios while they fade to 0.
                ratios[eff_unison..prev_active]
                    .copy_from_slice(&old_ratios[eff_unison..prev_active]);
            }
            self.voice_ratio = ratios;
            self.voice_gain_l = gains_l;
            self.voice_gain_r = gains_r;
            self.cached_unison = eff_unison;
            self.cached_unison_stack = unison_stack;
            self.cached_detune_cents = self.detune_cents;
            self.cached_spread = self.spread;
            self.cached_unison_blend = self.unison_blend;
            self.unison_cache_valid = true;
            self.last_freq_key = -1.0;
            self.last_mip_key = -1.0;
            if unison_count_changed {
                let active = prev_active.max(eff_unison);
                let inv_n = 1.0 / UNISON_XFADE_SAMPLES as f32;
                for v in 0..active {
                    self.ramp_step_l[v] = (self.voice_gain_l[v] - self.ramp_gain_l[v]) * inv_n;
                    self.ramp_step_r[v] = (self.voice_gain_r[v] - self.ramp_gain_r[v]) * inv_n;
                }
                for v in active..MAX_UNISON {
                    self.ramp_gain_l[v] = 0.0;
                    self.ramp_gain_r[v] = 0.0;
                    self.ramp_step_l[v] = 0.0;
                    self.ramp_step_r[v] = 0.0;
                }
                self.ramp_active_unison = active;
                self.ramp_rem = UNISON_XFADE_SAMPLES;
            } else if self.ramp_rem > 0 {
                let active = self.ramp_active_unison.max(eff_unison);
                let inv_n = 1.0 / self.ramp_rem as f32;
                for v in 0..active {
                    self.ramp_step_l[v] = (self.voice_gain_l[v] - self.ramp_gain_l[v]) * inv_n;
                    self.ramp_step_r[v] = (self.voice_gain_r[v] - self.ramp_gain_r[v]) * inv_n;
                }
                self.ramp_active_unison = active;
            }
        }
        let eval_unison = if self.ramp_rem > 0 {
            self.ramp_active_unison.max(eff_unison)
        } else {
            eff_unison
        };

        let max_vf = self.sample_rate * 0.45;
        // Zero-cost silent oscillator fast path: when muted (`level == 0`), skip
        // oversampling and mipmap interpolation while keeping smoothers and
        // phases advancing coherently so unmuting stays click-free.
        if self.level <= 1e-6 && self.target[10] <= 1e-6 {
            let bs = if need_block_smooth {
                block_smooth
            } else {
                (1.0 - (1.0 - self.smooth).powi(frames.min(128) as i32)).min(1.0)
            };
            self.level = 0.0;
            self.freq_hz += (self.target[1] - self.freq_hz) * bs;
            self.table_pos += (self.target[2] - self.table_pos) * bs;
            self.warp += (self.target[4] - self.warp) * bs;
            self.pm_index += (self.target[9] - self.pm_index) * bs;
            self.ramp_rem = 0;
            self.ramp_active_unison = eff_unison;
            let base_f = self.freq_hz;
            let dt_block = frames as f64 * inv_sr;
            for (phase, &ratio) in self
                .phases
                .iter_mut()
                .zip(self.voice_ratio.iter())
                .take(eff_unison)
            {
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
            self.prev_am = [0.0; 2];
            out_l[..frames].fill(0.0);
            if !SINGLE_CH {
                out_r[..frames].fill(0.0);
            }
            return;
        }

        let is_am_mode = warp_mode == WARP_MODE_AM;
        let am_active =
            is_am_mode && pm.is_some() && (self.warp.abs() > 1e-4 || self.target[4].abs() > 1e-4);
        let pm_active =
            !is_am_mode && pm.is_some() && (self.pm_index > 1e-4 || self.target[9] > 1e-4);
        let os_factor = self.resolve_os_factor(pm.is_some());
        if spectral_mode == 0 {
            self.spectral.valid = false;
            self.spectral.xfade_rem = 0;
        } else {
            let ratios = self.voice_ratio;
            self.prepare_spectral_block(
                table_idx,
                spectral_mode,
                warp_mode,
                os_factor,
                &ratios,
                eval_unison,
                frames,
            );
        }
        let use_spectral = spectral_mode != 0 && self.spectral.valid;
        if os_factor != self.last_os_factor {
            let old_os = self.last_os_factor;
            self.transition_oversample(
                table_idx,
                spectral_mode,
                old_os,
                os_factor,
                eval_unison,
                warp_mode,
                pm_active,
                am_active,
            );
        }
        if self.cached_os_factor != os_factor {
            self.cached_os_factor = os_factor;
            self.last_freq_key = -1.0;
            self.last_mip_key = -1.0;
        }

        let eval_sr = self.sample_rate * f32::from(os_factor);
        let inv_eval_sr = inv_sr / f64::from(os_factor);
        let table_over_sr = TABLE_SIZE as f32 / eval_sr;
        let eco = self.quality_tier >= 2;

        let sample_smooth_needed = (self.target[1] - self.freq_hz).abs()
            > self.target[1].abs() * 1e-5 + 1e-5
            || (self.target[2] - self.table_pos).abs() > 1e-5
            || (self.target[4] - self.warp).abs() > 1e-5
            || (self.target[9] - self.pm_index).abs() > 1e-5
            || (self.target[10] - self.level).abs() > 1e-5;

        if !sample_smooth_needed {
            self.freq_hz = self.target[1];
            self.table_pos = self.target[2];
            self.warp = self.target[4];
            self.pm_index = self.target[9];
            self.level = self.target[10];
            let warp_stretch = warp_slope_stretch(warp_mode, self.warp);
            self.refresh_freq_and_mip_cache(
                self.freq_hz,
                warp_stretch,
                eval_unison,
                max_vf,
                inv_eval_sr,
                table_over_sr,
                eco,
            );
        }

        let bank = builtin_bank();
        let wt: &Wavetable = if table_idx == CUSTOM_TABLE_INDEX {
            self.custom_table.as_ref().unwrap_or(&bank.tables[0])
        } else {
            &bank.tables[table_idx.min(BUILTIN_TABLES - 1)]
        };
        let frame_count = wt.frames.len();
        let mut frames_idx = resolve_frame_indices(frame_count, self.table_pos);
        let dc_r = self.dc_r;

        // Hoisted 1x steady-state 4-wide SIMD fast path (applies to Studio, Live, and Eco):
        // skips per-sample smoother/PM/AM/warp/spectral/ramp branches, eliminates staging
        // arrays, and runs 4-wide Simd4 phase advance + table interp + dual-mip/frame xfade
        // + stereo/mono pan accumulation directly into registers.
        if os_factor == 1
            && !sample_smooth_needed
            && !use_spectral
            && self.ramp_rem == 0
            && frame_count > 0
        {
            self.prev_pm = 0.0;
            self.prev_am = [0.0, 0.0];
            let (f0, f1, ffrac) = frames_idx;
            let gain = self.level;
            let unison = eff_unison;
            let gains_ch = if SINGLE_CH && ch == 1 {
                &self.voice_gain_r
            } else {
                &self.voice_gain_l
            };

            if self.uniform_mip {
                let m0 = self.voice_m0[0];
                if f0 == f1 {
                    let tbl = &wt.frames[f0].mips[m0];
                    if SINGLE_CH {
                        let mut dc_x = self.dc_x[ch];
                        let mut dc_y = self.dc_y[ch];
                        if unison == 1 {
                            let mut ph = self.phases[0];
                            let inc = self.voice_inc[0];
                            let g = gains_ch[0] * gain;
                            for slot in &mut out_l[..frames] {
                                let d = sample_table_linear(tbl, ph as f32) * g;
                                let next = ph + inc;
                                ph = if next >= 1.0 { next - 1.0 } else { next };
                                let y = d - dc_x + dc_r * dc_y;
                                dc_x = d;
                                dc_y = y;
                                *slot = y;
                            }
                            self.phases[0] = ph;
                        } else if unison == 4 {
                            let gv = Simd4::load_slice(&gains_ch[0..]);
                            for slot in &mut out_l[..frames] {
                                let pf =
                                    advance_phases_4(&mut self.phases[0..4], &self.voice_inc[0..4]);
                                let (idx, frac) = table_idx_frac_4(pf);
                                let s = sample_table_linear_x4(tbl, idx, frac);
                                let d = (s * gv).hsum() * gain;
                                let y = d - dc_x + dc_r * dc_y;
                                dc_x = d;
                                dc_y = y;
                                *slot = y;
                            }
                        } else {
                            for slot in &mut out_l[..frames] {
                                let mut v = 0usize;
                                let mut acc = 0.0f32;
                                if unison >= 4 {
                                    let mut acc_v = Simd4::zero();
                                    while v + 4 <= unison {
                                        let pf = advance_phases_4(
                                            &mut self.phases[v..],
                                            &self.voice_inc[v..],
                                        );
                                        let (idx, frac) = table_idx_frac_4(pf);
                                        let s = sample_table_linear_x4(tbl, idx, frac);
                                        acc_v = s.mul_add(Simd4::load_slice(&gains_ch[v..]), acc_v);
                                        v += 4;
                                    }
                                    acc = acc_v.hsum();
                                }
                                while v < unison {
                                    let ph = self.phases[v];
                                    let s = sample_table_linear(tbl, ph as f32);
                                    let next = ph + self.voice_inc[v];
                                    self.phases[v] = if next >= 1.0 { next - 1.0 } else { next };
                                    acc += s * gains_ch[v];
                                    v += 1;
                                }
                                let d = acc * gain;
                                let y = d - dc_x + dc_r * dc_y;
                                dc_x = d;
                                dc_y = y;
                                *slot = y;
                            }
                        }
                        self.dc_x[ch] = dc_x;
                        self.dc_y[ch] = manifold_node::dsp_math::flush_denormal(dc_y);
                    } else {
                        let mut dc_xl = self.dc_x[0];
                        let mut dc_xr = self.dc_x[1];
                        let mut dc_yl = self.dc_y[0];
                        let mut dc_yr = self.dc_y[1];
                        if unison == 1
                            && (self.voice_gain_l[0] - self.voice_gain_r[0]).abs() <= 1e-7
                        {
                            let mut ph = self.phases[0];
                            let inc = self.voice_inc[0];
                            let g = self.voice_gain_l[0] * gain;
                            for i in 0..frames {
                                let d = sample_table_linear(tbl, ph as f32) * g;
                                let next = ph + inc;
                                ph = if next >= 1.0 { next - 1.0 } else { next };
                                let y = d - dc_xl + dc_r * dc_yl;
                                dc_xl = d;
                                dc_yl = y;
                                out_l[i] = y;
                                out_r[i] = y;
                            }
                            self.phases[0] = ph;
                            dc_xr = dc_xl;
                            dc_yr = dc_yl;
                        } else if unison == 4 {
                            let gl = Simd4::load_slice(&self.voice_gain_l[0..]);
                            let gr = Simd4::load_slice(&self.voice_gain_r[0..]);
                            for i in 0..frames {
                                let pf =
                                    advance_phases_4(&mut self.phases[0..4], &self.voice_inc[0..4]);
                                let (idx, frac) = table_idx_frac_4(pf);
                                let s = sample_table_linear_x4(tbl, idx, frac);
                                let dl = (s * gl).hsum() * gain;
                                let dr = (s * gr).hsum() * gain;
                                let yl = dl - dc_xl + dc_r * dc_yl;
                                let yr = dr - dc_xr + dc_r * dc_yr;
                                dc_xl = dl;
                                dc_xr = dr;
                                dc_yl = yl;
                                dc_yr = yr;
                                out_l[i] = yl;
                                out_r[i] = yr;
                            }
                        } else {
                            for i in 0..frames {
                                let mut v = 0usize;
                                let mut acc_l = 0.0f32;
                                let mut acc_r = 0.0f32;
                                if unison >= 4 {
                                    let mut vl = Simd4::zero();
                                    let mut vr = Simd4::zero();
                                    while v + 4 <= unison {
                                        let pf = advance_phases_4(
                                            &mut self.phases[v..],
                                            &self.voice_inc[v..],
                                        );
                                        let (idx, frac) = table_idx_frac_4(pf);
                                        let s = sample_table_linear_x4(tbl, idx, frac);
                                        vl = s.mul_add(
                                            Simd4::load_slice(&self.voice_gain_l[v..]),
                                            vl,
                                        );
                                        vr = s.mul_add(
                                            Simd4::load_slice(&self.voice_gain_r[v..]),
                                            vr,
                                        );
                                        v += 4;
                                    }
                                    acc_l = vl.hsum();
                                    acc_r = vr.hsum();
                                }
                                while v < unison {
                                    let ph = self.phases[v];
                                    let s = sample_table_linear(tbl, ph as f32);
                                    let next = ph + self.voice_inc[v];
                                    self.phases[v] = if next >= 1.0 { next - 1.0 } else { next };
                                    acc_l += s * self.voice_gain_l[v];
                                    acc_r += s * self.voice_gain_r[v];
                                    v += 1;
                                }
                                let dl = acc_l * gain;
                                let dr = acc_r * gain;
                                let yl = dl - dc_xl + dc_r * dc_yl;
                                let yr = dr - dc_xr + dc_r * dc_yr;
                                dc_xl = dl;
                                dc_xr = dr;
                                dc_yl = yl;
                                dc_yr = yr;
                                out_l[i] = yl;
                                out_r[i] = yr;
                            }
                        }
                        self.dc_x = [dc_xl, dc_xr];
                        self.dc_y = [
                            manifold_node::dsp_math::flush_denormal(dc_yl),
                            manifold_node::dsp_math::flush_denormal(dc_yr),
                        ];
                    }
                } else {
                    let tbl0 = &wt.frames[f0].mips[m0];
                    let tbl1 = &wt.frames[f1].mips[m0];
                    let ffrac_v = Simd4::splat(ffrac);
                    if SINGLE_CH {
                        let mut dc_x = self.dc_x[ch];
                        let mut dc_y = self.dc_y[ch];
                        if unison == 1 {
                            let mut ph = self.phases[0];
                            let inc = self.voice_inc[0];
                            let g = gains_ch[0] * gain;
                            for slot in &mut out_l[..frames] {
                                let pf = ph as f32;
                                let s0 = sample_table_linear(tbl0, pf);
                                let s1 = sample_table_linear(tbl1, pf);
                                let d = (s0 + (s1 - s0) * ffrac) * g;
                                let next = ph + inc;
                                ph = if next >= 1.0 { next - 1.0 } else { next };
                                let y = d - dc_x + dc_r * dc_y;
                                dc_x = d;
                                dc_y = y;
                                *slot = y;
                            }
                            self.phases[0] = ph;
                        } else if unison == 4 {
                            let gv = Simd4::load_slice(&gains_ch[0..]);
                            for slot in &mut out_l[..frames] {
                                let pf =
                                    advance_phases_4(&mut self.phases[0..4], &self.voice_inc[0..4]);
                                let (idx, frac) = table_idx_frac_4(pf);
                                let s0 = sample_table_linear_x4(tbl0, idx, frac);
                                let s1 = sample_table_linear_x4(tbl1, idx, frac);
                                let s = (s1 - s0).mul_add(ffrac_v, s0);
                                let d = (s * gv).hsum() * gain;
                                let y = d - dc_x + dc_r * dc_y;
                                dc_x = d;
                                dc_y = y;
                                *slot = y;
                            }
                        } else {
                            for slot in &mut out_l[..frames] {
                                let mut v = 0usize;
                                let mut acc = 0.0f32;
                                if unison >= 4 {
                                    let mut acc_v = Simd4::zero();
                                    while v + 4 <= unison {
                                        let pf = advance_phases_4(
                                            &mut self.phases[v..],
                                            &self.voice_inc[v..],
                                        );
                                        let (idx, frac) = table_idx_frac_4(pf);
                                        let s0 = sample_table_linear_x4(tbl0, idx, frac);
                                        let s1 = sample_table_linear_x4(tbl1, idx, frac);
                                        let s = (s1 - s0).mul_add(ffrac_v, s0);
                                        acc_v = s.mul_add(Simd4::load_slice(&gains_ch[v..]), acc_v);
                                        v += 4;
                                    }
                                    acc = acc_v.hsum();
                                }
                                while v < unison {
                                    let ph = self.phases[v];
                                    let pf = ph as f32;
                                    let s0 = sample_table_linear(tbl0, pf);
                                    let s1 = sample_table_linear(tbl1, pf);
                                    let s = s0 + (s1 - s0) * ffrac;
                                    let next = ph + self.voice_inc[v];
                                    self.phases[v] = if next >= 1.0 { next - 1.0 } else { next };
                                    acc += s * gains_ch[v];
                                    v += 1;
                                }
                                let d = acc * gain;
                                let y = d - dc_x + dc_r * dc_y;
                                dc_x = d;
                                dc_y = y;
                                *slot = y;
                            }
                        }
                        self.dc_x[ch] = dc_x;
                        self.dc_y[ch] = manifold_node::dsp_math::flush_denormal(dc_y);
                    } else {
                        let mut dc_xl = self.dc_x[0];
                        let mut dc_xr = self.dc_x[1];
                        let mut dc_yl = self.dc_y[0];
                        let mut dc_yr = self.dc_y[1];
                        if unison == 1
                            && (self.voice_gain_l[0] - self.voice_gain_r[0]).abs() <= 1e-7
                        {
                            let mut ph = self.phases[0];
                            let inc = self.voice_inc[0];
                            let g = self.voice_gain_l[0] * gain;
                            for i in 0..frames {
                                let pf = ph as f32;
                                let s0 = sample_table_linear(tbl0, pf);
                                let s1 = sample_table_linear(tbl1, pf);
                                let d = (s0 + (s1 - s0) * ffrac) * g;
                                let next = ph + inc;
                                ph = if next >= 1.0 { next - 1.0 } else { next };
                                let y = d - dc_xl + dc_r * dc_yl;
                                dc_xl = d;
                                dc_yl = y;
                                out_l[i] = y;
                                out_r[i] = y;
                            }
                            self.phases[0] = ph;
                            dc_xr = dc_xl;
                            dc_yr = dc_yl;
                        } else if unison == 4 {
                            let gl = Simd4::load_slice(&self.voice_gain_l[0..]);
                            let gr = Simd4::load_slice(&self.voice_gain_r[0..]);
                            for i in 0..frames {
                                let pf =
                                    advance_phases_4(&mut self.phases[0..4], &self.voice_inc[0..4]);
                                let (idx, frac) = table_idx_frac_4(pf);
                                let s0 = sample_table_linear_x4(tbl0, idx, frac);
                                let s1 = sample_table_linear_x4(tbl1, idx, frac);
                                let s = (s1 - s0).mul_add(ffrac_v, s0);
                                let dl = (s * gl).hsum() * gain;
                                let dr = (s * gr).hsum() * gain;
                                let yl = dl - dc_xl + dc_r * dc_yl;
                                let yr = dr - dc_xr + dc_r * dc_yr;
                                dc_xl = dl;
                                dc_xr = dr;
                                dc_yl = yl;
                                dc_yr = yr;
                                out_l[i] = yl;
                                out_r[i] = yr;
                            }
                        } else {
                            for i in 0..frames {
                                let mut v = 0usize;
                                let mut acc_l = 0.0f32;
                                let mut acc_r = 0.0f32;
                                if unison >= 4 {
                                    let mut vl = Simd4::zero();
                                    let mut vr = Simd4::zero();
                                    while v + 4 <= unison {
                                        let pf = advance_phases_4(
                                            &mut self.phases[v..],
                                            &self.voice_inc[v..],
                                        );
                                        let (idx, frac) = table_idx_frac_4(pf);
                                        let s0 = sample_table_linear_x4(tbl0, idx, frac);
                                        let s1 = sample_table_linear_x4(tbl1, idx, frac);
                                        let s = (s1 - s0).mul_add(ffrac_v, s0);
                                        vl = s.mul_add(
                                            Simd4::load_slice(&self.voice_gain_l[v..]),
                                            vl,
                                        );
                                        vr = s.mul_add(
                                            Simd4::load_slice(&self.voice_gain_r[v..]),
                                            vr,
                                        );
                                        v += 4;
                                    }
                                    acc_l = vl.hsum();
                                    acc_r = vr.hsum();
                                }
                                while v < unison {
                                    let ph = self.phases[v];
                                    let pf = ph as f32;
                                    let s0 = sample_table_linear(tbl0, pf);
                                    let s1 = sample_table_linear(tbl1, pf);
                                    let s = s0 + (s1 - s0) * ffrac;
                                    let next = ph + self.voice_inc[v];
                                    self.phases[v] = if next >= 1.0 { next - 1.0 } else { next };
                                    acc_l += s * self.voice_gain_l[v];
                                    acc_r += s * self.voice_gain_r[v];
                                    v += 1;
                                }
                                let dl = acc_l * gain;
                                let dr = acc_r * gain;
                                let yl = dl - dc_xl + dc_r * dc_yl;
                                let yr = dr - dc_xr + dc_r * dc_yr;
                                dc_xl = dl;
                                dc_xr = dr;
                                dc_yl = yl;
                                dc_yr = yr;
                                out_l[i] = yl;
                                out_r[i] = yr;
                            }
                        }
                        self.dc_x = [dc_xl, dc_xr];
                        self.dc_y = [
                            manifold_node::dsp_math::flush_denormal(dc_yl),
                            manifold_node::dsp_math::flush_denormal(dc_yr),
                        ];
                    }
                }
            } else {
                // Non-uniform dual-mip 1x steady-state hoisted SIMD path (Studio/Live).
                let frame0 = &wt.frames[f0];
                let frame1 = &wt.frames[f1];
                let ffrac_v = Simd4::splat(ffrac);
                if SINGLE_CH {
                    let mut dc_x = self.dc_x[ch];
                    let mut dc_y = self.dc_y[ch];
                    for slot in &mut out_l[..frames] {
                        let mut v = 0usize;
                        let mut acc = 0.0f32;
                        if unison >= 4 {
                            let mut acc_v = Simd4::zero();
                            while v + 4 <= unison {
                                let pf =
                                    advance_phases_4(&mut self.phases[v..], &self.voice_inc[v..]);
                                let (idx, frac) = table_idx_frac_4(pf);
                                let m0 = &self.voice_m0[v..];
                                let m1 = &self.voice_m1[v..];
                                let mf = &self.voice_mfrac[v..];
                                let s = if f0 == f1 {
                                    frame0.sample_precomputed_x4(idx, frac, m0, m1, mf)
                                } else {
                                    let s0 = frame0.sample_precomputed_x4(idx, frac, m0, m1, mf);
                                    let s1 = frame1.sample_precomputed_x4(idx, frac, m0, m1, mf);
                                    (s1 - s0).mul_add(ffrac_v, s0)
                                };
                                acc_v = s.mul_add(Simd4::load_slice(&gains_ch[v..]), acc_v);
                                v += 4;
                            }
                            acc = acc_v.hsum();
                        }
                        while v < unison {
                            let ph = self.phases[v];
                            let pf = ph as f32;
                            let m0 = self.voice_m0[v];
                            let m1 = self.voice_m1[v];
                            let mf = self.voice_mfrac[v];
                            let s = if f0 == f1 {
                                frame0.sample_precomputed(pf, m0, m1, mf)
                            } else {
                                let s0 = frame0.sample_precomputed(pf, m0, m1, mf);
                                let s1 = frame1.sample_precomputed(pf, m0, m1, mf);
                                s0 + (s1 - s0) * ffrac
                            };
                            let next = ph + self.voice_inc[v];
                            self.phases[v] = if next >= 1.0 { next - 1.0 } else { next };
                            acc += s * gains_ch[v];
                            v += 1;
                        }
                        let d = acc * gain;
                        let y = d - dc_x + dc_r * dc_y;
                        dc_x = d;
                        dc_y = y;
                        *slot = y;
                    }
                    self.dc_x[ch] = dc_x;
                    self.dc_y[ch] = manifold_node::dsp_math::flush_denormal(dc_y);
                } else {
                    let mut dc_xl = self.dc_x[0];
                    let mut dc_xr = self.dc_x[1];
                    let mut dc_yl = self.dc_y[0];
                    let mut dc_yr = self.dc_y[1];
                    for i in 0..frames {
                        let mut v = 0usize;
                        let mut acc_l = 0.0f32;
                        let mut acc_r = 0.0f32;
                        if unison >= 4 {
                            let mut vl = Simd4::zero();
                            let mut vr = Simd4::zero();
                            while v + 4 <= unison {
                                let pf =
                                    advance_phases_4(&mut self.phases[v..], &self.voice_inc[v..]);
                                let (idx, frac) = table_idx_frac_4(pf);
                                let m0 = &self.voice_m0[v..];
                                let m1 = &self.voice_m1[v..];
                                let mf = &self.voice_mfrac[v..];
                                let s = if f0 == f1 {
                                    frame0.sample_precomputed_x4(idx, frac, m0, m1, mf)
                                } else {
                                    let s0 = frame0.sample_precomputed_x4(idx, frac, m0, m1, mf);
                                    let s1 = frame1.sample_precomputed_x4(idx, frac, m0, m1, mf);
                                    (s1 - s0).mul_add(ffrac_v, s0)
                                };
                                vl = s.mul_add(Simd4::load_slice(&self.voice_gain_l[v..]), vl);
                                vr = s.mul_add(Simd4::load_slice(&self.voice_gain_r[v..]), vr);
                                v += 4;
                            }
                            acc_l = vl.hsum();
                            acc_r = vr.hsum();
                        }
                        while v < unison {
                            let ph = self.phases[v];
                            let pf = ph as f32;
                            let m0 = self.voice_m0[v];
                            let m1 = self.voice_m1[v];
                            let mf = self.voice_mfrac[v];
                            let s = if f0 == f1 {
                                frame0.sample_precomputed(pf, m0, m1, mf)
                            } else {
                                let s0 = frame0.sample_precomputed(pf, m0, m1, mf);
                                let s1 = frame1.sample_precomputed(pf, m0, m1, mf);
                                s0 + (s1 - s0) * ffrac
                            };
                            let next = ph + self.voice_inc[v];
                            self.phases[v] = if next >= 1.0 { next - 1.0 } else { next };
                            acc_l += s * self.voice_gain_l[v];
                            acc_r += s * self.voice_gain_r[v];
                            v += 1;
                        }
                        let dl = acc_l * gain;
                        let dr = acc_r * gain;
                        let yl = dl - dc_xl + dc_r * dc_yl;
                        let yr = dr - dc_xr + dc_r * dc_yr;
                        dc_xl = dl;
                        dc_xr = dr;
                        dc_yl = yl;
                        dc_yr = yr;
                        out_l[i] = yl;
                        out_r[i] = yr;
                    }
                    self.dc_x = [dc_xl, dc_xr];
                    self.dc_y = [
                        manifold_node::dsp_math::flush_denormal(dc_yl),
                        manifold_node::dsp_math::flush_denormal(dc_yr),
                    ];
                }
            }
            return;
        }

        for i in 0..frames {
            if sample_smooth_needed {
                self.freq_hz = smooth_step_f32(self.freq_hz, self.target[1], self.smooth);
                self.table_pos = smooth_step_f32(self.table_pos, self.target[2], self.smooth);
                self.warp = smooth_step_f32(self.warp, self.target[4], self.smooth);
                self.pm_index = smooth_step_f32(self.pm_index, self.target[9], self.smooth);
                self.level = smooth_step_f32(self.level, self.target[10], self.smooth);
                let warp_stretch = warp_slope_stretch(warp_mode, self.warp);
                let base_f = self.freq_hz;
                if (base_f - self.last_freq_key).abs() > base_f * 1e-5 {
                    self.last_freq_key = base_f;
                    for v in 0..eval_unison {
                        let vf = (base_f * self.voice_ratio[v]).clamp(10.0, max_vf);
                        let inc = f64::from(vf) * inv_eval_sr;
                        self.voice_inc[v] = inc;
                        self.voice_dt[v] = inc as f32;
                    }
                }
                let mip_key = base_f * warp_stretch;
                if eco != self.cached_eco || (mip_key - self.last_mip_key).abs() > mip_key * 0.01 {
                    self.cached_eco = eco;
                    self.last_mip_key = mip_key;
                    let mut uniform = true;
                    for v in 0..eval_unison {
                        let vf = (base_f * self.voice_ratio[v]).clamp(10.0, max_vf);
                        let cycles_per_table = (vf * warp_stretch) * table_over_sr;
                        let mip_f = (cycles_per_table * 2.0)
                            .max(1.0)
                            .log2()
                            .clamp(0.0, (NUM_MIPS - 1) as f32);
                        let (m0, m1, mfrac) = if eco {
                            let m = (mip_f.round() as usize).min(NUM_MIPS - 1);
                            (m, m, 0.0)
                        } else {
                            let m0 = (mip_f.floor() as usize).min(NUM_MIPS - 1);
                            let mfrac = (mip_f - m0 as f32).clamp(0.0, 1.0);
                            let m1 = if mfrac < 0.02 {
                                m0
                            } else {
                                (m0 + 1).min(NUM_MIPS - 1)
                            };
                            (m0, m1, mfrac)
                        };
                        self.voice_m0[v] = m0;
                        self.voice_m1[v] = m1;
                        self.voice_mfrac[v] = mfrac;
                        if m0 != m1 || m0 != self.voice_m0[0] {
                            uniform = false;
                        }
                    }
                    self.uniform_mip = uniform;
                }
                frames_idx = resolve_frame_indices(frame_count, self.table_pos);
            }

            let (step_unison, active_gain_l, active_gain_r) = if self.ramp_rem > 0 {
                let n = self.ramp_active_unison;
                for v in 0..n {
                    self.ramp_gain_l[v] += self.ramp_step_l[v];
                    self.ramp_gain_r[v] += self.ramp_step_r[v];
                }
                self.ramp_rem -= 1;
                if self.ramp_rem == 0 {
                    self.ramp_gain_l = self.voice_gain_l;
                    self.ramp_gain_r = self.voice_gain_r;
                    self.ramp_active_unison = eff_unison;
                }
                (n, &self.ramp_gain_l, &self.ramp_gain_r)
            } else {
                (eff_unison, &self.voice_gain_l, &self.voice_gain_r)
            };

            let (pm_l, pm_r) = if pm_active || am_active {
                match pm {
                    Some([a, b]) => (
                        a.get(i).copied().unwrap_or(0.0),
                        b.get(i).copied().unwrap_or(0.0),
                    ),
                    None => (0.0, 0.0),
                }
            } else {
                (0.0, 0.0)
            };
            let pm_mono = if pm_active {
                0.5 * (pm_l + pm_r) * self.pm_index * inv_tau
            } else {
                0.0
            };
            let am_cur = if am_active {
                [sanitize_am_sample(pm_l), sanitize_am_sample(pm_r)]
            } else {
                [0.0, 0.0]
            };
            let gain = self.level;
            let spectral_mix = if use_spectral && self.spectral.xfade_rem > 0 {
                let done = self.spectral.xfade_total - self.spectral.xfade_rem + 1;
                self.spectral.xfade_rem -= 1;
                done as f32 / self.spectral.xfade_total as f32
            } else {
                1.0
            };

            match os_factor {
                1 => {
                    self.prev_pm = pm_mono;
                    self.prev_am = am_cur;
                    if SINGLE_CH {
                        let gains = if ch == 0 {
                            active_gain_l
                        } else {
                            active_gain_r
                        };
                        let (acc, _) = eval_substep_accum::<true>(
                            wt,
                            &self.spectral,
                            use_spectral,
                            spectral_mix,
                            frame_count,
                            frames_idx,
                            step_unison,
                            0,
                            0.0,
                            false,
                            0.0,
                            eco,
                            &mut self.phases,
                            &self.voice_inc,
                            &self.voice_dt,
                            &self.voice_m0,
                            &self.voice_m1,
                            &self.voice_mfrac,
                            self.uniform_mip,
                            gains,
                            gains,
                        );
                        let d = acc * gain;
                        let y = d - self.dc_x[ch] + dc_r * self.dc_y[ch];
                        self.dc_x[ch] = d;
                        self.dc_y[ch] = y;
                        out_l[i] = y;
                    } else {
                        let (acc_l, acc_r) = eval_substep_accum::<false>(
                            wt,
                            &self.spectral,
                            use_spectral,
                            spectral_mix,
                            frame_count,
                            frames_idx,
                            step_unison,
                            0,
                            0.0,
                            false,
                            0.0,
                            eco,
                            &mut self.phases,
                            &self.voice_inc,
                            &self.voice_dt,
                            &self.voice_m0,
                            &self.voice_m1,
                            &self.voice_mfrac,
                            self.uniform_mip,
                            active_gain_l,
                            active_gain_r,
                        );
                        let dl = acc_l * gain;
                        let dr = acc_r * gain;
                        let yl = dl - self.dc_x[0] + dc_r * self.dc_y[0];
                        let yr = dr - self.dc_x[1] + dc_r * self.dc_y[1];
                        self.dc_x = [dl, dr];
                        self.dc_y = [yl, yr];
                        out_l[i] = yl;
                        out_r[i] = yr;
                    }
                }
                2 => {
                    let pm_start = self.prev_pm;
                    let pm_delta = pm_mono - pm_start;
                    self.prev_pm = pm_mono;
                    let am_start = self.prev_am;
                    let am_delta = [am_cur[0] - am_start[0], am_cur[1] - am_start[1]];
                    self.prev_am = am_cur;
                    if SINGLE_CH {
                        let gains = if ch == 0 {
                            active_gain_l
                        } else {
                            active_gain_r
                        };
                        let mut sub = [0.0f32; 2];
                        if am_active {
                            for (step, slot) in sub.iter_mut().enumerate() {
                                let frac = (step + 1) as f32 * 0.5;
                                let pm_sub = pm_start + pm_delta * frac;
                                let (acc, _) = eval_substep_accum::<true>(
                                    wt,
                                    &self.spectral,
                                    use_spectral,
                                    spectral_mix,
                                    frame_count,
                                    frames_idx,
                                    step_unison,
                                    warp_mode,
                                    self.warp,
                                    pm_active,
                                    pm_sub,
                                    eco,
                                    &mut self.phases,
                                    &self.voice_inc,
                                    &self.voice_dt,
                                    &self.voice_m0,
                                    &self.voice_m1,
                                    &self.voice_mfrac,
                                    self.uniform_mip,
                                    gains,
                                    gains,
                                );
                                let m = am_mod_gain(self.warp, am_start[ch] + am_delta[ch] * frac);
                                *slot = acc * gain * m;
                            }
                        } else {
                            for (step, slot) in sub.iter_mut().enumerate() {
                                let pm_sub = pm_start + pm_delta * ((step + 1) as f32 * 0.5);
                                let (acc, _) = eval_substep_accum::<true>(
                                    wt,
                                    &self.spectral,
                                    use_spectral,
                                    spectral_mix,
                                    frame_count,
                                    frames_idx,
                                    step_unison,
                                    warp_mode,
                                    self.warp,
                                    pm_active,
                                    pm_sub,
                                    eco,
                                    &mut self.phases,
                                    &self.voice_inc,
                                    &self.voice_dt,
                                    &self.voice_m0,
                                    &self.voice_m1,
                                    &self.voice_mfrac,
                                    self.uniform_mip,
                                    gains,
                                    gains,
                                );
                                *slot = acc * gain;
                            }
                        }
                        let d = if eco {
                            self.decimator2.process_channel_eco(ch, sub[0], sub[1])
                        } else {
                            self.decimator2.process_channel(ch, sub[0], sub[1])
                        };
                        let y = d - self.dc_x[ch] + dc_r * self.dc_y[ch];
                        self.dc_x[ch] = d;
                        self.dc_y[ch] = y;
                        out_l[i] = y;
                    } else {
                        let mut sub = [[0.0f32; 2]; 2];
                        if am_active {
                            for (step, slot) in sub.iter_mut().enumerate() {
                                let frac = (step + 1) as f32 * 0.5;
                                let pm_sub = pm_start + pm_delta * frac;
                                let (acc_l, acc_r) = eval_substep_accum::<false>(
                                    wt,
                                    &self.spectral,
                                    use_spectral,
                                    spectral_mix,
                                    frame_count,
                                    frames_idx,
                                    step_unison,
                                    warp_mode,
                                    self.warp,
                                    pm_active,
                                    pm_sub,
                                    eco,
                                    &mut self.phases,
                                    &self.voice_inc,
                                    &self.voice_dt,
                                    &self.voice_m0,
                                    &self.voice_m1,
                                    &self.voice_mfrac,
                                    self.uniform_mip,
                                    active_gain_l,
                                    active_gain_r,
                                );
                                let ml = am_mod_gain(self.warp, am_start[0] + am_delta[0] * frac);
                                let mr = am_mod_gain(self.warp, am_start[1] + am_delta[1] * frac);
                                *slot = [acc_l * gain * ml, acc_r * gain * mr];
                            }
                        } else {
                            for (step, slot) in sub.iter_mut().enumerate() {
                                let pm_sub = pm_start + pm_delta * ((step + 1) as f32 * 0.5);
                                let (acc_l, acc_r) = eval_substep_accum::<false>(
                                    wt,
                                    &self.spectral,
                                    use_spectral,
                                    spectral_mix,
                                    frame_count,
                                    frames_idx,
                                    step_unison,
                                    warp_mode,
                                    self.warp,
                                    pm_active,
                                    pm_sub,
                                    eco,
                                    &mut self.phases,
                                    &self.voice_inc,
                                    &self.voice_dt,
                                    &self.voice_m0,
                                    &self.voice_m1,
                                    &self.voice_mfrac,
                                    self.uniform_mip,
                                    active_gain_l,
                                    active_gain_r,
                                );
                                *slot = [acc_l * gain, acc_r * gain];
                            }
                        }
                        let [dl, dr] = if eco {
                            self.decimator2.process_eco(sub)
                        } else {
                            self.decimator2.process(sub)
                        };
                        let yl = dl - self.dc_x[0] + dc_r * self.dc_y[0];
                        let yr = dr - self.dc_x[1] + dc_r * self.dc_y[1];
                        self.dc_x = [dl, dr];
                        self.dc_y = [yl, yr];
                        out_l[i] = yl;
                        out_r[i] = yr;
                    }
                }
                _ => {
                    let pm_start = self.prev_pm;
                    let pm_delta = pm_mono - pm_start;
                    self.prev_pm = pm_mono;
                    let am_start = self.prev_am;
                    let am_delta = [am_cur[0] - am_start[0], am_cur[1] - am_start[1]];
                    self.prev_am = am_cur;
                    if SINGLE_CH {
                        let gains = if ch == 0 {
                            active_gain_l
                        } else {
                            active_gain_r
                        };
                        let mut sub = [0.0f32; 4];
                        if am_active {
                            for (step, slot) in sub.iter_mut().enumerate() {
                                let frac = (step + 1) as f32 * 0.25;
                                let pm_sub = pm_start + pm_delta * frac;
                                let (acc, _) = eval_substep_accum::<true>(
                                    wt,
                                    &self.spectral,
                                    use_spectral,
                                    spectral_mix,
                                    frame_count,
                                    frames_idx,
                                    step_unison,
                                    warp_mode,
                                    self.warp,
                                    pm_active,
                                    pm_sub,
                                    eco,
                                    &mut self.phases,
                                    &self.voice_inc,
                                    &self.voice_dt,
                                    &self.voice_m0,
                                    &self.voice_m1,
                                    &self.voice_mfrac,
                                    self.uniform_mip,
                                    gains,
                                    gains,
                                );
                                let m = am_mod_gain(self.warp, am_start[ch] + am_delta[ch] * frac);
                                *slot = acc * gain * m;
                            }
                        } else {
                            for (step, slot) in sub.iter_mut().enumerate() {
                                let pm_sub = pm_start + pm_delta * ((step + 1) as f32 * 0.25);
                                let (acc, _) = eval_substep_accum::<true>(
                                    wt,
                                    &self.spectral,
                                    use_spectral,
                                    spectral_mix,
                                    frame_count,
                                    frames_idx,
                                    step_unison,
                                    warp_mode,
                                    self.warp,
                                    pm_active,
                                    pm_sub,
                                    eco,
                                    &mut self.phases,
                                    &self.voice_inc,
                                    &self.voice_dt,
                                    &self.voice_m0,
                                    &self.voice_m1,
                                    &self.voice_mfrac,
                                    self.uniform_mip,
                                    gains,
                                    gains,
                                );
                                *slot = acc * gain;
                            }
                        }
                        let d = if eco {
                            self.decimator4.process_channel_eco(ch, sub)
                        } else {
                            self.decimator4.process_channel(ch, sub)
                        };
                        let y = d - self.dc_x[ch] + dc_r * self.dc_y[ch];
                        self.dc_x[ch] = d;
                        self.dc_y[ch] = y;
                        out_l[i] = y;
                    } else {
                        let mut sub = [[0.0f32; 2]; 4];
                        if am_active {
                            for (step, slot) in sub.iter_mut().enumerate() {
                                let frac = (step + 1) as f32 * 0.25;
                                let pm_sub = pm_start + pm_delta * frac;
                                let (acc_l, acc_r) = eval_substep_accum::<false>(
                                    wt,
                                    &self.spectral,
                                    use_spectral,
                                    spectral_mix,
                                    frame_count,
                                    frames_idx,
                                    step_unison,
                                    warp_mode,
                                    self.warp,
                                    pm_active,
                                    pm_sub,
                                    eco,
                                    &mut self.phases,
                                    &self.voice_inc,
                                    &self.voice_dt,
                                    &self.voice_m0,
                                    &self.voice_m1,
                                    &self.voice_mfrac,
                                    self.uniform_mip,
                                    active_gain_l,
                                    active_gain_r,
                                );
                                let ml = am_mod_gain(self.warp, am_start[0] + am_delta[0] * frac);
                                let mr = am_mod_gain(self.warp, am_start[1] + am_delta[1] * frac);
                                *slot = [acc_l * gain * ml, acc_r * gain * mr];
                            }
                        } else {
                            for (step, slot) in sub.iter_mut().enumerate() {
                                let pm_sub = pm_start + pm_delta * ((step + 1) as f32 * 0.25);
                                let (acc_l, acc_r) = eval_substep_accum::<false>(
                                    wt,
                                    &self.spectral,
                                    use_spectral,
                                    spectral_mix,
                                    frame_count,
                                    frames_idx,
                                    step_unison,
                                    warp_mode,
                                    self.warp,
                                    pm_active,
                                    pm_sub,
                                    eco,
                                    &mut self.phases,
                                    &self.voice_inc,
                                    &self.voice_dt,
                                    &self.voice_m0,
                                    &self.voice_m1,
                                    &self.voice_mfrac,
                                    self.uniform_mip,
                                    active_gain_l,
                                    active_gain_r,
                                );
                                *slot = [acc_l * gain, acc_r * gain];
                            }
                        }
                        let [dl, dr] = if eco {
                            self.decimator4.process_eco(sub)
                        } else {
                            self.decimator4.process(sub)
                        };
                        let yl = dl - self.dc_x[0] + dc_r * self.dc_y[0];
                        let yr = dr - self.dc_x[1] + dc_r * self.dc_y[1];
                        self.dc_x = [dl, dr];
                        self.dc_y = [yl, yr];
                        out_l[i] = yl;
                        out_r[i] = yr;
                    }
                }
            }
        }
        if SINGLE_CH {
            self.dc_y[ch] = manifold_node::dsp_math::flush_denormal(self.dc_y[ch]);
        } else {
            self.dc_y[0] = manifold_node::dsp_math::flush_denormal(self.dc_y[0]);
            self.dc_y[1] = manifold_node::dsp_math::flush_denormal(self.dc_y[1]);
        }
    }
}

#[inline]
fn smooth_step_f32(cur: f32, target: f32, coeff: f32) -> f32 {
    let next = cur + (target - cur) * coeff;
    if next == cur { target } else { next }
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

        // All 10 warp modes stay finite, audible, and DC-free across HollowGlass & BasicShapes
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
        assert_eq!((cml, cdl), (3, 2 * 256));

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

    #[test]
    fn import_2048_bin_wavetable_rejects_above_nyquist_and_exports_losslessly() {
        let sr = 48_000.0;
        let frame_size = 2048usize;
        let mut src = Vec::with_capacity(2 * frame_size);
        // Frame 0: harmonic 1 + supersonic harmonic 1000 (would alias to bin 24 if downsampled pre-FFT).
        for i in 0..frame_size {
            let p = i as f32 / frame_size as f32;
            src.push(0.5 * (TAU * p).sin() + 0.5 * (TAU * 1000.0 * p).sin());
        }
        // Frame 1: pure harmonic 1000 (entirely above TABLE_SIZE/2 Nyquist).
        for i in 0..frame_size {
            let p = i as f32 / frame_size as f32;
            src.push((TAU * 1000.0 * p).sin());
        }

        let mut init = DEFAULTS;
        init[0] = CUSTOM_TABLE_INDEX as f32;
        init[1] = 220.0;
        init[2] = 0.0;
        init[10] = 1.0;
        let mut osc = WavetableOsc::new(sr, init);
        assert!(osc.set_custom_wavetable(&[2.0, frame_size as f32], &src));

        // Frame 0 must preserve fundamental (220 Hz) and reject folded bin 24 (5280 Hz).
        let (mut l, mut r) = (vec![0.0f32; 8192], vec![0.0f32; 8192]);
        osc.process_planar(None, [&mut l, &mut r]);
        let h1 = dft_mag(&l[2048..], 220.0, sr);
        let folded_24 = dft_mag(&l[2048..], 220.0 * 24.0, sr);
        let folded_db = 20.0 * (folded_24.max(1e-9) / h1.max(1e-9)).log10();
        assert!(
            h1 > 500.0 && folded_db < -60.0,
            "2048-bin import folded harmonic 1000 into bin 24: h1={h1}, folded_24={folded_24} ({folded_db:.1} dB)"
        );

        // Frame 1 (pure harmonic 1000) must stay silent rather than folding or boosting FFT noise.
        osc.set_parameter(2, 1.0);
        osc.reset();
        let (mut l1, mut r1) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        osc.process_planar(None, [&mut l1, &mut r1]);
        let peak1 = l1.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
        assert!(
            peak1 < 1e-4,
            "Pure above-Nyquist harmonic 1000 must stay silent, got peak={peak1}"
        );

        // Lossless export must return exact [2, 2048, 8] metadata and bit-identical source samples.
        let (ml, dl) = osc.export_wavetable(0, 0, &mut [], &mut []).unwrap();
        assert_eq!((ml, dl), (3, 2 * frame_size));
        let mut meta = [0.0f32; 3];
        let mut exported = vec![0.0f32; 2 * frame_size];
        let (mw, dw) = osc
            .export_wavetable(0, 0, &mut meta, &mut exported)
            .unwrap();
        assert_eq!((mw, dw), (3, 2 * frame_size));
        assert_eq!(meta, [2.0, frame_size as f32, CUSTOM_TABLE_INDEX as f32]);
        assert_eq!(exported, src);
    }

    #[test]
    fn adaptive_oversampling_transition_is_glitch_free() {
        let sr = 48_000.0;
        let mut init = DEFAULTS;
        init[0] = 0.0; // BasicShapes sine
        init[1] = 220.0;
        init[2] = 0.0;
        init[9] = 0.0; // pmIndex = 0 -> 1x
        init[10] = 0.8;
        let mut osc = WavetableOsc::new(sr, init);

        let silent_pm = vec![0.0f32; 1024];
        let mut out_l = Vec::with_capacity(1024);
        let mut out_r = Vec::with_capacity(1024);

        let mut run = |osc: &mut WavetableOsc, n: usize| {
            let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
            osc.process_planar(Some([&silent_pm[..n], &silent_pm[..n]]), [&mut l, &mut r]);
            out_l.extend_from_slice(&l);
            out_r.extend_from_slice(&r);
        };

        // 1x -> 2x at frame 204 (exact repro), then 2x -> 4x at 460, then 4x -> 1x at 716.
        run(&mut osc, 204);
        osc.set_parameter(9, 0.01);
        run(&mut osc, 256);
        osc.set_parameter(9, 0.5);
        run(&mut osc, 256);
        osc.set_parameter(9, 0.0);
        // Let smoother settle back below 1e-4 to trigger 4x -> 1x as well.
        run(&mut osc, 256);
        run(&mut osc, 512);

        // Max step of 0.8 * sin(2*pi*220*t) at 48 kHz is ~0.023 per sample; check no jump > 0.06.
        let mut max_step = 0.0f32;
        let mut worst_idx = 0usize;
        for (idx, w) in out_l.windows(2).enumerate() {
            let d = (w[1] - w[0]).abs();
            if d > max_step {
                max_step = d;
                worst_idx = idx + 1;
            }
        }
        assert!(
            max_step < 0.06,
            "Oversampling transition caused click at frame {worst_idx}: step={max_step} ({} -> {})",
            out_l[worst_idx - 1],
            out_l[worst_idx]
        );
    }

    fn stereo_rms(l: &[f32], r: &[f32]) -> f32 {
        let energy: f32 = l
            .iter()
            .zip(r.iter())
            .map(|(a, b)| 0.5 * (a * a + b * b))
            .sum();
        (energy / l.len().max(1) as f32).sqrt()
    }

    fn stereo_diff_rms(l: &[f32], r: &[f32]) -> f32 {
        let energy: f32 = l.iter().zip(r.iter()).map(|(a, b)| (a - b) * (a - b)).sum();
        (energy / l.len().max(1) as f32).sqrt()
    }

    #[test]
    fn unison_blend_shifts_width_and_preserves_rms_normalization() {
        let sr = 48_000.0;
        // 1.0 s at 440 Hz with 35-cent detune spans >= 3 full beat cycles even at unison=8,
        // avoiding short-window constructive-phase flam bias when measuring steady-state RMS.
        let n = 48_000;

        // Exact analytical power-normalization check across all unison counts, spreads, and blends:
        // per-channel uncorrelated power sum must equal 1.0 identically.
        for unison in 1..=MAX_UNISON {
            for spread in [0.0f32, 0.5, 1.0] {
                for blend in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
                    let (_, gl, gr) = compute_unison_voices(unison, 35.0, spread, blend, 0);
                    let pow_l: f32 = gl.iter().take(unison).map(|g| g * g).sum();
                    let pow_r: f32 = gr.iter().take(unison).map(|g| g * g).sum();
                    assert!(
                        (pow_l - 1.0).abs() < 1e-5 && (pow_r - 1.0).abs() < 1e-5,
                        "unison={unison} spread={spread} blend={blend} power norm mismatch: L={pow_l}, R={pow_r}"
                    );
                }
            }
        }

        // Odd unison (5 voices): blend=0 is pure mono center, 0.75 is medium-wide, 1.0 is widest,
        // while rendered RMS stays tightly normalized (< 1.5 dB drift).
        let mut widths = [0.0f32; 3];
        let mut rms_vals = [0.0f32; 3];
        for (idx, blend) in [0.0f32, 0.75, 1.0].into_iter().enumerate() {
            let mut init = DEFAULTS;
            init[0] = 0.0; // BasicShapes
            init[1] = 440.0;
            init[2] = 0.5; // Saw
            init[5] = 5.0; // 5-voice odd unison
            init[6] = 35.0; // 35 cents detune
            init[7] = 1.0; // full spread
            init[8] = 1.0; // full phase scatter
            init[10] = 1.0;
            init[11] = blend;
            let mut osc = WavetableOsc::new(sr, init);
            let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
            osc.process_planar(None, [&mut l, &mut r]);
            let sl = &l[2048..];
            let sr_buf = &r[2048..];
            widths[idx] = stereo_diff_rms(sl, sr_buf);
            rms_vals[idx] = stereo_rms(sl, sr_buf);
        }
        assert!(
            widths[0] < 1e-4,
            "5-voice unisonBlend=0.0 must collapse to pure mono center: diff_rms={}",
            widths[0]
        );
        assert!(
            widths[0] < widths[1] && widths[1] < widths[2],
            "unisonBlend must increase stereo width monotonically: {:?}",
            widths
        );
        let max_rms = rms_vals.iter().copied().fold(0.0f32, f32::max);
        let min_rms = rms_vals.iter().copied().fold(f32::MAX, f32::min);
        let drift_db = 20.0 * (max_rms / min_rms.max(1e-6)).log10();
        assert!(
            drift_db < 1.5,
            "5-voice unisonBlend RMS drift exceeded 1.5 dB: {drift_db:.2} dB ({rms_vals:?})"
        );

        // Even and odd unison counts 1..=8 stay within < 1.5 dB RMS drift across blends,
        // and unison >= 3 widens noticeably from blend=0.0 to blend=1.0.
        for unison in 1..=MAX_UNISON {
            let mut u_min = f32::MAX;
            let mut u_max = 0.0f32;
            let mut diff_lo = 0.0f32;
            let mut diff_hi = 0.0f32;
            for blend in [0.0f32, 0.5, 0.75, 1.0] {
                let mut init = DEFAULTS;
                init[0] = 0.0;
                init[1] = 440.0;
                init[2] = 0.5;
                init[5] = unison as f32;
                init[6] = 35.0;
                init[7] = 1.0;
                init[8] = 1.0;
                init[10] = 1.0;
                init[11] = blend;
                let mut osc = WavetableOsc::new(sr, init);
                let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
                osc.process_planar(None, [&mut l, &mut r]);
                let sl = &l[2048..];
                let sr_buf = &r[2048..];
                let rms = stereo_rms(sl, sr_buf);
                u_min = u_min.min(rms);
                u_max = u_max.max(rms);
                if blend == 0.0 {
                    diff_lo = stereo_diff_rms(sl, sr_buf);
                } else if blend == 1.0 {
                    diff_hi = stereo_diff_rms(sl, sr_buf);
                }
            }
            let drift = 20.0 * (u_max / u_min.max(1e-6)).log10();
            assert!(
                drift < 1.5,
                "unison={unison} blend RMS drift exceeded 1.5 dB: {drift:.2} dB (min={u_min:.4}, max={u_max:.4})"
            );
            if unison >= 3 {
                assert!(
                    diff_hi > diff_lo * 1.15,
                    "unison={unison} blend=1.0 must be wider than blend=0.0: lo={diff_lo:.4}, hi={diff_hi:.4}"
                );
            }
        }
    }

    #[test]
    fn unison_stack_modes_produce_expected_pitch_distributions() {
        let sr = 48_000.0;
        let n = 8192;

        // Verify concave detune curve progression on 7-voice unison:
        // Exp clusters inner voices tighter than Super, which clusters tighter than Linear.
        let (r_lin, _, _) = compute_unison_voices(7, 50.0, 1.0, 0.75, 0);
        let (r_sup, _, _) = compute_unison_voices(7, 50.0, 1.0, 0.75, 1);
        let (r_exp, _, _) = compute_unison_voices(7, 50.0, 1.0, 0.75, 2);
        // Center voice (index 3) is exact unity for all three
        assert!((r_lin[3] - 1.0).abs() < 1e-6);
        assert!((r_sup[3] - 1.0).abs() < 1e-6);
        assert!((r_exp[3] - 1.0).abs() < 1e-6);
        // Outermost voices (index 0 and 6) hit the same +-detune extremes
        assert!((r_lin[0] - r_sup[0]).abs() < 1e-5 && (r_lin[0] - r_exp[0]).abs() < 1e-5);
        assert!((r_lin[6] - r_sup[6]).abs() < 1e-5 && (r_lin[6] - r_exp[6]).abs() < 1e-5);
        // Inner pair (index 4, +1/3): Exp < Super < Linear distance from unity
        let d_lin = (r_lin[4] - 1.0).abs();
        let d_sup = (r_sup[4] - 1.0).abs();
        let d_exp = (r_exp[4] - 1.0).abs();
        assert!(
            d_exp < d_sup && d_sup < d_lin,
            "Expected Exp < Super < Linear inner detune: exp={d_exp}, super={d_sup}, lin={d_lin}"
        );

        // Render pure sine (BasicShapes frame 0) through all 5 stack modes to verify harmonic peaks.
        let base_f = 220.0f32;
        let fifth_f = base_f * 2.0f32.powf(7.0 / 12.0);
        let oct_f = base_f * 2.0;

        let render_stack = |unison: f32, stack: f32, detune: f32| -> (Vec<f32>, Vec<f32>) {
            let mut init = DEFAULTS;
            init[0] = 0.0; // BasicShapes
            init[1] = base_f;
            init[2] = 0.0; // Pure sine
            init[5] = unison;
            init[6] = detune;
            init[7] = 0.8;
            init[10] = 1.0;
            init[11] = 0.8;
            init[12] = stack;
            let mut osc = WavetableOsc::new(sr, init);
            let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
            osc.process_planar(None, [&mut l, &mut r]);
            assert!(l.iter().all(|s| s.is_finite()) && r.iter().all(|s| s.is_finite()));
            (l, r)
        };

        // Linear (0) has no fifth or octave energy on a pure sine
        let (ll, lr) = render_stack(5.0, 0.0, 0.0);
        let mono_lin: Vec<f32> = ll[2048..]
            .iter()
            .zip(lr[2048..].iter())
            .map(|(a, b)| 0.5 * (a + b))
            .collect();
        let lin_root = dft_mag(&mono_lin, base_f, sr);
        let lin_oct = dft_mag(&mono_lin, oct_f, sr);
        assert!(
            lin_oct < lin_root * 0.02,
            "Linear sine should not have octave energy: root={lin_root}, oct={lin_oct}"
        );

        // Octave (3) adds strong +12 st energy on both unison=2 and unison=5
        for uni_cnt in [2.0f32, 5.0] {
            let (ol, or_buf) = render_stack(uni_cnt, 3.0, 0.0);
            let mono_oct: Vec<f32> = ol[2048..]
                .iter()
                .zip(or_buf[2048..].iter())
                .map(|(a, b)| 0.5 * (a + b))
                .collect();
            let root_e = dft_mag(&mono_oct, base_f, sr);
            let oct_e = dft_mag(&mono_oct, oct_f, sr);
            assert!(
                root_e > 100.0 && oct_e > root_e * 0.35,
                "Octave stack (unison={uni_cnt}) must emit root + +12 st energy: root={root_e}, oct={oct_e}"
            );
        }

        // Fifth (4) adds strong +7 st and +12 st energy on unison=3 and unison=5
        for uni_cnt in [3.0f32, 5.0] {
            let (fl, fr) = render_stack(uni_cnt, 4.0, 0.0);
            let mono_fifth: Vec<f32> = fl[2048..]
                .iter()
                .zip(fr[2048..].iter())
                .map(|(a, b)| 0.5 * (a + b))
                .collect();
            let root_e = dft_mag(&mono_fifth, base_f, sr);
            let fifth_e = dft_mag(&mono_fifth, fifth_f, sr);
            let oct_e = dft_mag(&mono_fifth, oct_f, sr);
            assert!(
                root_e > 100.0 && fifth_e > root_e * 0.25 && oct_e > root_e * 0.25,
                "Fifth stack (unison={uni_cnt}) must emit root + +7 st + +12 st: root={root_e}, fifth={fifth_e}, oct={oct_e}"
            );
        }

        // Super (1) and Exp (2) produce finite, distinct waveforms when detuned
        let (sl, _) = render_stack(7.0, 1.0, 45.0);
        let (el, _) = render_stack(7.0, 2.0, 45.0);
        let (nl, _) = render_stack(7.0, 0.0, 45.0);
        let diff_sup_lin = stereo_diff_rms(&sl[2048..], &nl[2048..]);
        let diff_exp_sup = stereo_diff_rms(&el[2048..], &sl[2048..]);
        assert!(
            diff_sup_lin > 0.05 && diff_exp_sup > 0.05,
            "Linear/Super/Exp stack outputs must be distinct: sup-lin={diff_sup_lin}, exp-sup={diff_exp_sup}"
        );
    }

    #[test]
    fn new_warp_modes_asym_mirror_am_identity_spectra_dc_and_sample_rates() {
        let sr = 48_000.0;
        let n = 8192;
        let carrier_hz = 440.0f32;
        let mod_hz = 110.0f32;

        // Build audio-rate sine modulator for AM tests
        let pm_mod: Vec<f32> = (0..n)
            .map(|i| (TAU * mod_hz * i as f32 / sr).sin())
            .collect();

        // Reference dry output (warpMode = 0, warp = 0)
        let mut ref_init = DEFAULTS;
        ref_init[0] = 0.0;
        ref_init[1] = carrier_hz;
        ref_init[2] = 0.0; // pure sine
        ref_init[10] = 1.0;
        let mut ref_osc = WavetableOsc::new(sr, ref_init);
        let (mut ref_l, mut ref_r) = (vec![0.0f32; n], vec![0.0f32; n]);
        ref_osc.process_planar(Some([&pm_mod, &pm_mod]), [&mut ref_l, &mut ref_r]);

        // 1. Identity at warp == 0 for Asym (7), Mirror (8), and AM (9) even with live pm input
        for mode in [7usize, 8, 9] {
            let mut init = ref_init;
            init[3] = mode as f32;
            init[4] = 0.0;
            let mut osc = WavetableOsc::new(sr, init);
            let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
            osc.process_planar(Some([&pm_mod, &pm_mod]), [&mut l, &mut r]);
            let max_diff = l
                .iter()
                .zip(ref_l.iter())
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(
                max_diff < 1e-6,
                "Warp mode {mode} must be exact identity at warp == 0: max_diff={max_diff}"
            );
        }

        // 2. Asym (7) creates strong 2nd harmonic and differs from Bend (1)
        let run_mode = |mode: usize, warp: f32, with_pm: bool| -> Vec<f32> {
            let mut init = ref_init;
            init[3] = mode as f32;
            init[4] = warp;
            let mut osc = WavetableOsc::new(sr, init);
            let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
            if with_pm {
                osc.process_planar(Some([&pm_mod, &pm_mod]), [&mut l, &mut r]);
            } else {
                osc.process_planar(None, [&mut l, &mut r]);
            }
            l
        };

        let bend_l = run_mode(1, 0.65, false);
        let asym_l = run_mode(7, 0.65, false);
        let asym_h1 = dft_mag(&asym_l[2048..], carrier_hz, sr);
        let asym_h2 = dft_mag(&asym_l[2048..], carrier_hz * 2.0, sr);
        assert!(
            asym_h2 > asym_h1 * 0.2,
            "Asym warp must generate strong 2nd harmonic: h1={asym_h1}, h2={asym_h2}"
        );
        let asym_vs_bend = stereo_diff_rms(&asym_l[2048..], &bend_l[2048..]);
        assert!(
            asym_vs_bend > 0.05,
            "Asym (7) must be spectrally distinct from Bend (1): diff={asym_vs_bend}"
        );

        // 3. Mirror (8) creates strong odd harmonics and differs from Flip (4)
        let flip_l = run_mode(4, 0.65, false);
        let mirror_l = run_mode(8, 0.65, false);
        let mirror_h1 = dft_mag(&mirror_l[2048..], carrier_hz, sr);
        let mirror_h3 = dft_mag(&mirror_l[2048..], carrier_hz * 3.0, sr);
        assert!(
            mirror_h3 > mirror_h1 * 0.15,
            "Mirror warp must generate strong 3rd harmonic: h1={mirror_h1}, h3={mirror_h3}"
        );
        let mirror_vs_flip = stereo_diff_rms(&mirror_l[2048..], &flip_l[2048..]);
        assert!(
            mirror_vs_flip > 0.1,
            "Mirror (8) must be distinct from Flip (4): diff={mirror_vs_flip}"
        );

        // 4. AM (9) with audio-rate pm creates sum & difference sidebands (f_c +- f_m)
        let am_ring = run_mode(9, 1.0, true);
        let am_lo = dft_mag(&am_ring[2048..], carrier_hz - mod_hz, sr);
        let am_hi = dft_mag(&am_ring[2048..], carrier_hz + mod_hz, sr);
        let am_carrier = dft_mag(&am_ring[2048..], carrier_hz, sr);
        assert!(
            am_lo > 500.0 && am_hi > 500.0 && am_carrier < am_lo * 0.05,
            "AM at warp=+1.0 must produce ring-mod sidebands (330/550 Hz) with suppressed carrier: lo={am_lo}, hi={am_hi}, carrier={am_carrier}"
        );

        // Unipolar AM (warp = -1.0) preserves carrier AND creates sidebands
        let am_uni = run_mode(9, -1.0, true);
        let uni_lo = dft_mag(&am_uni[2048..], carrier_hz - mod_hz, sr);
        let uni_carrier = dft_mag(&am_uni[2048..], carrier_hz, sr);
        assert!(
            uni_carrier > 500.0 && uni_lo > uni_carrier * 0.35,
            "AM at warp=-1.0 must preserve carrier + sidebands: carrier={uni_carrier}, lo={uni_lo}"
        );

        // Same-frequency AM (f_m == f_c) produces raw DC before DC blocker; output must stay DC-clean
        let pm_same: Vec<f32> = (0..n)
            .map(|i| (TAU * carrier_hz * i as f32 / sr).sin())
            .collect();
        let mut same_init = ref_init;
        same_init[3] = 9.0;
        same_init[4] = 1.0;
        let mut same_osc = WavetableOsc::new(sr, same_init);
        let (mut sl, mut sr_buf) = (vec![0.0f32; n], vec![0.0f32; n]);
        same_osc.process_planar(Some([&pm_same, &pm_same]), [&mut sl, &mut sr_buf]);
        let same_tail = &sl[4096..];
        let same_mean = same_tail.iter().copied().sum::<f32>() / same_tail.len() as f32;
        assert!(
            same_mean.abs() < 0.02,
            "Same-frequency AM leaked DC: mean={same_mean}"
        );

        // 5. All 3 new warp modes stay finite and DC-clean across 22.05..192 kHz and both polarities
        for test_sr in [22_050.0f32, 44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            let frames = ((test_sr * 0.25) as usize).max(4096);
            let pm_sr: Vec<f32> = (0..frames)
                .map(|i| (TAU * 137.0 * i as f32 / test_sr).sin())
                .collect();
            for mode in [7usize, 8, 9] {
                for warp in [-0.75f32, 0.75] {
                    let mut init = DEFAULTS;
                    init[0] = 6.0; // HollowGlass
                    init[1] = 261.63;
                    init[2] = 0.5;
                    init[3] = mode as f32;
                    init[4] = warp;
                    init[10] = 0.9;
                    let mut osc = WavetableOsc::new(test_sr, init);
                    let (mut l, mut r) = (vec![0.0f32; frames], vec![0.0f32; frames]);
                    osc.process_planar(Some([&pm_sr, &pm_sr]), [&mut l, &mut r]);
                    let tail = &l[frames / 2..];
                    let mean = tail.iter().copied().sum::<f32>() / tail.len() as f32;
                    let rms = (tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32).sqrt();
                    assert!(
                        l.iter().all(|s| s.is_finite()) && r.iter().all(|s| s.is_finite()),
                        "Non-finite sample at sr={test_sr}, mode={mode}, warp={warp}"
                    );
                    assert!(
                        rms > 0.05 && mean.abs() < 0.02,
                        "Failed DC/level at sr={test_sr}, mode={mode}, warp={warp}: rms={rms}, mean={mean}"
                    );
                }
            }
        }
    }

    #[test]
    fn unison_16_voices_rms_normalization_and_finite_output() {
        let sr = 48_000.0;
        let n = 16_384;
        for stack in 0..NUM_UNISON_STACK_MODES {
            for blend in [0.0f32, 0.5, 0.75, 1.0] {
                let (ratios, gl, gr) = compute_unison_voices(MAX_UNISON, 35.0, 1.0, blend, stack);
                let pow_l: f32 = gl.iter().take(MAX_UNISON).map(|g| g * g).sum();
                let pow_r: f32 = gr.iter().take(MAX_UNISON).map(|g| g * g).sum();
                assert!(
                    (pow_l - 1.0).abs() < 1e-5 && (pow_r - 1.0).abs() < 1e-5,
                    "16-voice stack={stack} blend={blend} power norm mismatch: L={pow_l}, R={pow_r}"
                );
                assert!(ratios.iter().all(|r| r.is_finite() && *r > 0.0));
                // Panning must be strictly symmetric across mirrored voice pairs
                for v in 0..(MAX_UNISON / 2) {
                    let mirror = MAX_UNISON - 1 - v;
                    assert!(
                        (gl[v] - gr[mirror]).abs() < 1e-5 && (gr[v] - gl[mirror]).abs() < 1e-5,
                        "16-voice panning symmetry broken at v={v} (mirror={mirror})"
                    );
                }
            }

            let mut init = DEFAULTS;
            init[0] = 5.0; // HyperSaw
            init[1] = 220.0;
            init[2] = 0.5;
            init[5] = MAX_UNISON as f32;
            init[6] = 30.0;
            init[7] = 1.0;
            init[8] = 1.0;
            init[10] = 1.0;
            init[11] = 0.8;
            init[12] = stack as f32;
            let mut osc = WavetableOsc::new(sr, init);
            let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
            osc.process_planar(None, [&mut l, &mut r]);
            assert!(l.iter().all(|s| s.is_finite()) && r.iter().all(|s| s.is_finite()));
            let rms = stereo_rms(&l[2048..], &r[2048..]);
            let width = stereo_diff_rms(&l[2048..], &r[2048..]);
            assert!(
                rms > 0.15 && rms < 1.2 && width > 0.15,
                "16-voice stack={stack} audio out of range: rms={rms}, width={width}"
            );
        }
    }

    #[test]
    fn custom_wavetable_256_frames_mipmap_and_lossless_export_round_trip() {
        let sr = 48_000.0;
        let frame_count = MAX_CUSTOM_FRAMES;
        let frame_size = 256usize;
        assert_eq!(frame_count, 256);

        // Frame 0 = fundamental (1st harmonic), Frame 128 = 2nd harmonic, Frame 255 = 3rd harmonic;
        // intermediate frames morph smoothly in harmonic blend.
        let mut src = Vec::with_capacity(frame_count * frame_size);
        for f in 0..frame_count {
            let u = f as f32 / (frame_count - 1) as f32;
            for i in 0..frame_size {
                let p = i as f32 / frame_size as f32;
                let s = if f == 0 {
                    (TAU * p).sin()
                } else if f == frame_count - 1 {
                    (TAU * 3.0 * p).sin()
                } else {
                    (1.0 - u) * (TAU * p).sin() + u * (TAU * 2.0 * p).sin()
                };
                src.push(s);
            }
        }

        let mut init = DEFAULTS;
        init[0] = CUSTOM_TABLE_INDEX as f32;
        init[1] = 220.0;
        init[2] = 0.0; // Frame 0
        init[10] = 1.0;
        let mut osc = WavetableOsc::new(sr, init);
        assert!(osc.set_custom_wavetable(&[frame_count as f32, frame_size as f32], &src));

        // Frame 0 emits pure 220 Hz fundamental
        let (mut l0, mut r0) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        osc.process_planar(None, [&mut l0, &mut r0]);
        let h1_f0 = dft_mag(&l0[1024..], 220.0, sr);
        let h3_f0 = dft_mag(&l0[1024..], 660.0, sr);
        assert!(
            h1_f0 > h3_f0 * 20.0 && l0.iter().all(|s| s.is_finite()),
            "256-frame custom table frame 0 must emit fundamental: h1={h1_f0}, h3={h3_f0}"
        );

        // Frame 255 emits pure 660 Hz 3rd harmonic
        assert!(osc.set_parameter(2, 1.0));
        osc.reset();
        let (mut l255, mut r255) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        osc.process_planar(None, [&mut l255, &mut r255]);
        let h1_f255 = dft_mag(&l255[1024..], 220.0, sr);
        let h3_f255 = dft_mag(&l255[1024..], 660.0, sr);
        assert!(
            h3_f255 > h1_f255 * 20.0 && l255.iter().all(|s| s.is_finite()),
            "256-frame custom table frame 255 must emit 3rd harmonic: h1={h1_f255}, h3={h3_f255}"
        );

        // Chunked lossless export_wavetable must return all 256 frames bit-identically
        let (ml, dl) = osc.export_wavetable(0, 0, &mut [], &mut []).unwrap();
        assert_eq!((ml, dl), (3, frame_count * frame_size));
        let mut meta = [0.0f32; 3];
        let mut exported = vec![0.0f32; dl];
        let chunk_len = 4096usize;
        let mut offset = 0usize;
        while offset < dl {
            let end = (offset + chunk_len).min(dl);
            let (mw, dw) = osc
                .export_wavetable(
                    0,
                    offset as u32,
                    if offset == 0 { &mut meta } else { &mut [] },
                    &mut exported[offset..end],
                )
                .unwrap();
            if offset == 0 {
                assert_eq!(mw, 3);
            }
            assert_eq!(dw, end - offset);
            offset = end;
        }
        assert_eq!(
            meta,
            [
                frame_count as f32,
                frame_size as f32,
                CUSTOM_TABLE_INDEX as f32
            ]
        );
        assert_eq!(exported, src);
    }

    #[test]
    fn phase_offset_deterministically_shifts_initial_cycle_phase() {
        let sr = 48_000.0;
        let mut init = DEFAULTS;
        init[0] = 0.0; // BasicShapes
        init[1] = 220.0;
        init[2] = 0.0; // Pure sine
        init[5] = 1.0; // Single voice
        init[8] = 0.0; // No phase scatter
        init[10] = 1.0; // Unity gain

        // phaseOffset = 0.0 -> sine starts at 0.0
        init[13] = 0.0;
        let mut osc0 = WavetableOsc::new(sr, init);
        let (mut l0, mut r0) = (vec![0.0f32; 64], vec![0.0f32; 64]);
        osc0.process_planar(None, [&mut l0, &mut r0]);
        assert!(
            l0[0].abs() < 1e-4,
            "phaseOffset=0.0 sine must start at 0.0, got {}",
            l0[0]
        );

        // phaseOffset = 0.25 -> sine starts at peak +1.0
        init[13] = 0.25;
        let mut osc_q = WavetableOsc::new(sr, init);
        let (mut lq, mut rq) = (vec![0.0f32; 64], vec![0.0f32; 64]);
        osc_q.process_planar(None, [&mut lq, &mut rq]);
        assert!(
            (lq[0] - 1.0).abs() < 1e-3,
            "phaseOffset=0.25 sine must start at +1.0, got {}",
            lq[0]
        );

        // phaseOffset = 0.75 via set_parameter + reset -> sine starts at trough -1.0
        assert!(osc_q.set_parameter(13, 0.75));
        osc_q.reset();
        let (mut l3q, mut r3q) = (vec![0.0f32; 64], vec![0.0f32; 64]);
        osc_q.process_planar(None, [&mut l3q, &mut r3q]);
        assert!(
            (l3q[0] + 1.0).abs() < 1e-3,
            "phaseOffset=0.75 sine must start at -1.0, got {}",
            l3q[0]
        );

        // Determinism across repeated resets with unison + phaseRand + phaseOffset
        let mut uni_init = init;
        uni_init[5] = 6.0;
        uni_init[8] = 0.5;
        uni_init[13] = 0.37;
        let mut uosc = WavetableOsc::new(sr, uni_init);
        let (mut a_l, mut a_r) = (vec![0.0f32; 128], vec![0.0f32; 128]);
        let (mut b_l, mut b_r) = (vec![0.0f32; 128], vec![0.0f32; 128]);
        uosc.process_planar(None, [&mut a_l, &mut a_r]);
        uosc.reset();
        uosc.process_planar(None, [&mut b_l, &mut b_r]);
        assert_eq!(a_l, b_l);
        assert_eq!(a_r, b_r);
    }

    #[test]
    fn unison_stack_inv_and_random_distributions() {
        let sr = 48_000.0;
        let n = 8192;

        // 1. Inv (5) clusters inner voices toward the outer detune extremes (inverse of Exp)
        let (r_lin, _, _) = compute_unison_voices(7, 50.0, 1.0, 0.75, 0);
        let (r_exp, _, _) = compute_unison_voices(7, 50.0, 1.0, 0.75, 2);
        let (r_inv, gl_inv, gr_inv) = compute_unison_voices(7, 50.0, 1.0, 0.75, 5);
        // Center voice stays unity; outer extremes match Linear
        assert!((r_inv[3] - 1.0).abs() < 1e-6);
        assert!((r_inv[0] - r_lin[0]).abs() < 1e-5);
        assert!((r_inv[6] - r_lin[6]).abs() < 1e-5);
        // Inner pair (v=4, +1/3) is pushed further out than Linear (opposite of Exp)
        let d_exp = (r_exp[4] - 1.0).abs();
        let d_lin = (r_lin[4] - 1.0).abs();
        let d_inv = (r_inv[4] - 1.0).abs();
        assert!(
            d_exp < d_lin && d_lin < d_inv,
            "Expected Exp < Linear < Inv inner detune: exp={d_exp}, lin={d_lin}, inv={d_inv}"
        );
        // Symmetric pitch ratios & panning
        for v in 0..3 {
            let mirror = 6 - v;
            assert!((r_inv[v] * r_inv[mirror] - 1.0).abs() < 1e-5);
            assert!((gl_inv[v] - gr_inv[mirror]).abs() < 1e-5);
        }

        // 2. Random (6) is strictly deterministic, symmetric, bounded, and irregular
        for unison in [2usize, 7, 16] {
            let (r_a, gl_a, gr_a) = compute_unison_voices(unison, 50.0, 1.0, 0.75, 6);
            let (r_b, gl_b, gr_b) = compute_unison_voices(unison, 50.0, 1.0, 0.75, 6);
            assert_eq!(r_a, r_b);
            assert_eq!(gl_a, gl_b);
            assert_eq!(gr_a, gr_b);
            let max_ratio = 2.0f32.powf(50.0 / 1200.0) + 1e-5;
            let min_ratio = 2.0f32.powf(-50.0 / 1200.0) - 1e-5;
            if unison % 2 == 1 {
                assert!((r_a[unison / 2] - 1.0).abs() < 1e-6);
            }
            for v in 0..(unison / 2) {
                let mirror = unison - 1 - v;
                assert!(
                    r_a[v] >= min_ratio && r_a[v] <= max_ratio,
                    "Random ratio out of bounds at unison={unison}, v={v}: {}",
                    r_a[v]
                );
                assert!(
                    (r_a[v] * r_a[mirror] - 1.0).abs() < 1e-5,
                    "Random stack must preserve symmetric pitch pairs: {} * {}",
                    r_a[v],
                    r_a[mirror]
                );
                assert!((gl_a[v] - gr_a[mirror]).abs() < 1e-5);
            }
        }
        // Random (6) must differ from Linear (0) on 7-voice unison
        let (r_rnd7, _, _) = compute_unison_voices(7, 50.0, 1.0, 0.75, 6);
        let diff_rnd_lin: f32 = r_rnd7
            .iter()
            .zip(r_lin.iter())
            .take(7)
            .map(|(a, b)| (a - b).abs())
            .sum();
        assert!(
            diff_rnd_lin > 1e-3,
            "Random stack must differ from Linear: diff={diff_rnd_lin}"
        );

        // 3. Rendered audio for Inv (5) and Random (6) is finite and distinct from Linear (0)
        let render = |stack: f32| -> Vec<f32> {
            let mut init = DEFAULTS;
            init[0] = 0.0;
            init[1] = 220.0;
            init[2] = 0.5; // Saw
            init[5] = 7.0;
            init[6] = 45.0;
            init[7] = 1.0;
            init[10] = 1.0;
            init[11] = 0.8;
            init[12] = stack;
            let mut osc = WavetableOsc::new(sr, init);
            let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
            osc.process_planar(None, [&mut l, &mut r]);
            assert!(l.iter().all(|s| s.is_finite()) && r.iter().all(|s| s.is_finite()));
            l
        };
        let lin_l = render(0.0);
        let inv_l = render(5.0);
        let rnd_l = render(6.0);
        assert!(stereo_diff_rms(&inv_l[2048..], &lin_l[2048..]) > 0.05);
        assert!(stereo_diff_rms(&rnd_l[2048..], &lin_l[2048..]) > 0.05);
        assert!(stereo_diff_rms(&inv_l[2048..], &rnd_l[2048..]) > 0.05);
    }

    #[test]
    fn squeeze_warp_mode_10_identity_and_harmonic_balance() {
        let sr = 48_000.0;
        let n = 8192;
        let freq = 220.0f32;

        let mut base_init = DEFAULTS;
        base_init[0] = 0.0; // BasicShapes
        base_init[1] = freq;
        base_init[2] = 0.0; // Pure sine
        base_init[10] = 1.0;

        let mut ref_osc = WavetableOsc::new(sr, base_init);
        let (mut ref_l, mut ref_r) = (vec![0.0f32; n], vec![0.0f32; n]);
        ref_osc.process_planar(None, [&mut ref_l, &mut ref_r]);

        // Identity at warp == 0.0
        let mut id_init = base_init;
        id_init[3] = 10.0; // Squeeze
        id_init[4] = 0.0;
        let mut id_osc = WavetableOsc::new(sr, id_init);
        let (mut id_l, mut id_r) = (vec![0.0f32; n], vec![0.0f32; n]);
        id_osc.process_planar(None, [&mut id_l, &mut id_r]);
        let max_diff = id_l
            .iter()
            .zip(ref_l.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_diff < 1e-6,
            "Squeeze (10) must be exact identity at warp == 0: max_diff={max_diff}"
        );

        // Positive (compress toward 0.5) & negative (expand away from 0.5) alter harmonics & stay DC-clean
        let render_sq = |w: f32| -> Vec<f32> {
            let mut init = base_init;
            init[3] = 10.0;
            init[4] = w;
            let mut osc = WavetableOsc::new(sr, init);
            let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
            osc.process_planar(None, [&mut l, &mut r]);
            assert!(l.iter().all(|s| s.is_finite()) && r.iter().all(|s| s.is_finite()));
            l
        };
        let pos_l = render_sq(0.75);
        let neg_l = render_sq(-0.75);
        let pos_h1 = dft_mag(&pos_l[2048..], freq, sr);
        let pos_h3 = dft_mag(&pos_l[2048..], freq * 3.0, sr);
        let neg_h1 = dft_mag(&neg_l[2048..], freq, sr);
        let neg_h3 = dft_mag(&neg_l[2048..], freq * 3.0, sr);
        assert!(
            pos_h3 > pos_h1 * 0.12 && neg_h3 > neg_h1 * 0.12,
            "Squeeze warp must generate strong 3rd harmonic on sine: pos=({pos_h1},{pos_h3}), neg=({neg_h1},{neg_h3})"
        );
        assert!(
            stereo_diff_rms(&pos_l[2048..], &neg_l[2048..]) > 0.15,
            "Positive and negative Squeeze must produce distinct waveforms"
        );
        for (label, buf) in [("pos", &pos_l), ("neg", &neg_l)] {
            let tail = &buf[4096..];
            let mean = tail.iter().copied().sum::<f32>() / tail.len() as f32;
            assert!(mean.abs() < 0.02, "Squeeze {label} leaked DC: mean={mean}");
        }
    }

    #[test]
    fn spectral_mode_zero_is_bit_identical_and_all_11_modes_are_valid_and_distinct() {
        let sr = 48_000.0;
        let n = 8192;
        let freq = 220.0f32;

        // 1. spectralMode == 0 is bit-identical fast path regardless of spectralAmount
        let mut dry_init = DEFAULTS;
        dry_init[0] = 0.0; // BasicShapes
        dry_init[1] = freq;
        dry_init[2] = 0.5; // Sawtooth
        dry_init[10] = 1.0;
        dry_init[14] = 0.0; // None
        dry_init[15] = 0.0;
        let mut dry_osc = WavetableOsc::new(sr, dry_init);
        let (mut dry_l, mut dry_r) = (vec![0.0f32; n], vec![0.0f32; n]);
        dry_osc.process_planar(None, [&mut dry_l, &mut dry_r]);

        let mut dry_amt_init = dry_init;
        dry_amt_init[15] = 0.85;
        let mut dry_amt_osc = WavetableOsc::new(sr, dry_amt_init);
        let (mut da_l, mut da_r) = (vec![0.0f32; n], vec![0.0f32; n]);
        dry_amt_osc.process_planar(None, [&mut da_l, &mut da_r]);
        assert_eq!(dry_l, da_l, "spectralMode=0 must be bit-identical");
        assert_eq!(dry_r, da_r, "spectralMode=0 must be bit-identical");

        // 2. All 11 active modes (1..=11) produce finite, non-silent, DC-clean, distinct outputs
        let mut outputs: Vec<Vec<f32>> = Vec::with_capacity(NUM_SPECTRAL_MODES);
        outputs.push(dry_l.clone());
        for mode in 1..NUM_SPECTRAL_MODES {
            let mut init = dry_init;
            init[14] = mode as f32;
            init[15] = 0.65;
            let mut osc = WavetableOsc::new(sr, init);
            let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
            osc.process_planar(None, [&mut l, &mut r]);
            assert!(
                l.iter().all(|s| s.is_finite()) && r.iter().all(|s| s.is_finite()),
                "Spectral mode {mode} produced non-finite output"
            );
            let tail = &l[2048..];
            let rms = (tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32).sqrt();
            let mean = tail.iter().copied().sum::<f32>() / tail.len() as f32;
            assert!(
                rms > 0.03,
                "Spectral mode {mode} was silent or too quiet: rms={rms}"
            );
            assert!(
                mean.abs() < 0.02,
                "Spectral mode {mode} leaked DC: mean={mean}"
            );
            let diff = stereo_diff_rms(tail, &dry_l[2048..]);
            assert!(
                diff > 0.02,
                "Spectral mode {mode} must differ from dry sawtooth: diff={diff}"
            );
            outputs.push(l);
        }

        // 3. LowPass (7) strongly attenuates high harmonics while preserving fundamental
        let dry_h1 = dft_mag(&dry_l[2048..], freq, sr);
        let dry_h16 = dft_mag(&dry_l[2048..], freq * 16.0, sr);
        let lp_h1 = dft_mag(&outputs[7][2048..], freq, sr);
        let lp_h16 = dft_mag(&outputs[7][2048..], freq * 16.0, sr);
        assert!(
            lp_h1 > dry_h1 * 0.6 && lp_h16 < dry_h16 * 0.15,
            "LowPass must preserve fundamental and attenuate 16th harmonic: dry=({dry_h1},{dry_h16}), lp=({lp_h1},{lp_h16})"
        );

        // 4. HighPass (8) strongly attenuates fundamental while preserving upper harmonics
        let hp_h1 = dft_mag(&outputs[8][2048..], freq, sr);
        let hp_h24 = dft_mag(&outputs[8][2048..], freq * 24.0, sr);
        assert!(
            hp_h1 < dry_h1 * 0.05 && hp_h24 > hp_h1 * 4.0,
            "HighPass must suppress fundamental and pass upper harmonics: hp_h1={hp_h1}, hp_h24={hp_h24}, dry_h1={dry_h1}"
        );

        // 5. PhaseDisperse (9) preserves harmonic magnitude spectrum while changing crest factor
        let pd_tail = &outputs[9][2048..];
        let dry_tail = &dry_l[2048..];
        for h in 1..=6 {
            let m_dry = dft_mag(dry_tail, freq * h as f32, sr);
            let m_pd = dft_mag(pd_tail, freq * h as f32, sr);
            let rel_err = (m_pd - m_dry).abs() / m_dry.max(1e-5);
            assert!(
                rel_err < 0.03,
                "PhaseDisperse altered harmonic {h} magnitude: dry={m_dry}, pd={m_pd} (err={rel_err})"
            );
        }
        let crest = |buf: &[f32]| -> f32 {
            let peak = buf.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
            let rms = (buf.iter().map(|s| s * s).sum::<f32>() / buf.len() as f32).sqrt();
            peak / rms.max(1e-6)
        };
        let dry_crest = crest(dry_tail);
        let pd_crest = crest(pd_tail);
        assert!(
            (pd_crest - dry_crest).abs() > 0.1,
            "PhaseDisperse must alter waveform crest factor: dry={dry_crest}, pd={pd_crest}"
        );

        // 6. TimeSkew (11) differs from PhaseDisperse (9)
        assert!(
            stereo_diff_rms(&outputs[11][2048..], &outputs[9][2048..]) > 0.05,
            "TimeSkew (11) must differ from PhaseDisperse (9)"
        );

        // 7. Sweeping spectralAmount across small blocks stays smooth and click-free
        // (test on sine-triangle blend frame 1 where natural sample-to-sample slope is < 0.03)
        let mut sweep_init = dry_init;
        sweep_init[2] = 1.0 / 7.0; // Frame 1 (pure sine/triangle, no saw edge)
        sweep_init[14] = 9.0; // PhaseDisperse
        sweep_init[15] = 0.0;
        let mut sweep_osc = WavetableOsc::new(sr, sweep_init);
        let mut rendered = Vec::with_capacity(32 * 64);
        for blk in 0..32 {
            let target_amt = (blk as f32 / 31.0) * 0.9;
            assert!(sweep_osc.set_parameter(15, target_amt));
            let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
            sweep_osc.process_planar(None, [&mut l, &mut r]);
            rendered.extend_from_slice(&l);
        }
        assert!(rendered.iter().all(|s| s.is_finite()));
        let max_jump = rendered
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_jump < 0.06,
            "Sweeping spectralAmount caused excessive discontinuity: max_jump={max_jump}"
        );
    }

    #[test]
    fn packed_real_ifft_matches_radix2_complex_ifft_to_1e5() {
        let mut spec_re = [0.0f32; TABLE_SIZE / 2];
        let mut spec_im = [0.0f32; TABLE_SIZE / 2];
        for k in 1..TABLE_SIZE / 2 {
            let kf = k as f32;
            spec_re[k] = (kf * 0.37).sin() / (1.0 + 0.05 * kf);
            spec_im[k] = (kf * 0.71).cos() / (1.0 + 0.04 * kf);
        }

        // Reference: full TABLE_SIZE-pt Hermitian complex IFFT.
        let mut ref_re = [0.0f32; TABLE_SIZE];
        let mut ref_im = [0.0f32; TABLE_SIZE];
        for k in 1..TABLE_SIZE / 2 {
            ref_re[k] = spec_re[k];
            ref_im[k] = spec_im[k];
            ref_re[TABLE_SIZE - k] = spec_re[k];
            ref_im[TABLE_SIZE - k] = -spec_im[k];
        }
        fft_radix2(&mut ref_re, &mut ref_im, true);

        // Packed HALF-pt real IFFT with precomputed twiddles.
        let mut z_re = [0.0f32; TABLE_SIZE / 2];
        let mut z_im = [0.0f32; TABLE_SIZE / 2];
        let mut out = [0.0f32; TABLE_SIZE];
        let peak = real_ifft_1024(&spec_re, &spec_im, &mut z_re, &mut z_im, &mut out);
        assert!(peak > 0.01);

        let max_err = out
            .iter()
            .zip(ref_re.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_err < 1e-5,
            "packed real_ifft_1024 diverged from reference fft_radix2: max_err={max_err}"
        );
    }

    #[test]
    fn spectral_hop_throttle_skips_silent_level_and_tracks_continuous_modulation() {
        let sr = 48_000.0;
        let mut init = DEFAULTS;
        init[0] = 0.0; // BasicShapes
        init[1] = 220.0;
        init[2] = 0.5;
        init[10] = 0.0; // level = 0 (silent)
        init[14] = 2.0; // FormantScale
        init[15] = 0.4;
        let mut osc = WavetableOsc::new(sr, init);
        let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
        osc.process_planar(None, [&mut l, &mut r]);
        // Silent oscillator must skip spectral table build completely.
        assert!(
            !osc.spectral.valid,
            "silent oscillator must skip spectral FFT"
        );

        // Raise level: structural build runs immediately on first active block.
        assert!(osc.set_parameter(10, 0.8));
        osc.process_planar(None, [&mut l, &mut r]);
        assert!(osc.spectral.valid);
        let first_amt = osc.spectral.last_amount;

        // Modulating spectralAmount within a 64-sample block (< 256-sample hop) defers rebuild.
        assert!(osc.set_parameter(15, 0.9));
        osc.process_planar(None, [&mut l, &mut r]);
        assert_eq!(osc.spectral.last_amount, first_amt);

        // Once 256 samples have elapsed across 64-sample blocks, spectral buffer rebuilds & crossfades.
        for _ in 0..4 {
            osc.process_planar(None, [&mut l, &mut r]);
        }
        assert!(
            (osc.spectral.last_amount - first_amt).abs() > 0.01,
            "spectral buffer must rebuild after >=256-sample hop"
        );
        assert!(l.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn pc060_block_size_invariance_32_vs_128_across_unison_and_warp_modes() {
        let sr = 48_000.0;
        let total = 2048usize;
        let pm_l: Vec<f32> = (0..total)
            .map(|i| 0.5 * (TAU * 330.0 * i as f32 / sr).sin())
            .collect();
        let pm_r: Vec<f32> = (0..total)
            .map(|i| 0.5 * (TAU * 415.0 * i as f32 / sr).cos())
            .collect();

        // (label, warp_mode, warp, pm_idx, spectral_mode, spectral_amt, use_pm)
        let configs: [(&str, f32, f32, f32, f32, f32, bool); 7] = [
            ("plain_1x", 0.0, 0.0, 0.0, 0.0, 0.0, false),
            ("bend_2x", 1.0, 0.65, 0.0, 0.0, 0.0, false),
            ("am_2x", 9.0, 0.7, 0.0, 0.0, 0.0, true),
            ("sync_4x", 2.0, 0.55, 0.0, 0.0, 0.0, false),
            ("quantize_4x", 6.0, 0.5, 0.0, 0.0, 0.0, false),
            ("pm_2x", 0.0, 0.0, 0.2, 0.0, 0.0, true),
            ("spectral_lowpass", 1.0, 0.4, 0.0, 7.0, 0.45, false),
        ];

        for unison in [1.0_f32, 5.0, 16.0] {
            for (label, wm, warp, pm_idx, sm, sa, use_pm) in configs {
                let mut init = DEFAULTS;
                init[0] = 0.0;
                init[1] = 220.0;
                init[2] = 0.42; // interpolated frame (f0 != f1)
                init[3] = wm;
                init[4] = warp;
                init[5] = unison;
                init[6] = 28.0;
                init[7] = 0.8;
                init[9] = pm_idx;
                init[10] = 0.9;
                init[11] = 0.75;
                init[12] = 1.0; // Super stack
                init[14] = sm;
                init[15] = sa;

                let mut osc_32 = WavetableOsc::new(sr, init);
                let mut osc_128 = WavetableOsc::new(sr, init);
                let (mut l32, mut r32) = (vec![0.0f32; total], vec![0.0f32; total]);
                let (mut l128, mut r128) = (vec![0.0f32; total], vec![0.0f32; total]);

                let mut pos = 0;
                while pos < total {
                    if pos == 1024 {
                        // Mid-stream frequency glide + morph move to test moving cache parity.
                        let _ = osc_32.set_parameter(1, 330.0);
                        let _ = osc_32.set_parameter(2, 0.78);
                    }
                    let pm_slice = use_pm.then(|| [&pm_l[pos..pos + 32], &pm_r[pos..pos + 32]]);
                    osc_32.process_planar(
                        pm_slice,
                        [&mut l32[pos..pos + 32], &mut r32[pos..pos + 32]],
                    );
                    pos += 32;
                }

                let mut pos = 0;
                while pos < total {
                    if pos == 1024 {
                        let _ = osc_128.set_parameter(1, 330.0);
                        let _ = osc_128.set_parameter(2, 0.78);
                    }
                    let pm_slice = use_pm.then(|| [&pm_l[pos..pos + 128], &pm_r[pos..pos + 128]]);
                    osc_128.process_planar(
                        pm_slice,
                        [&mut l128[pos..pos + 128], &mut r128[pos..pos + 128]],
                    );
                    pos += 128;
                }

                let mut held_max_diff = 0.0f32;
                let mut glide_max_diff = 0.0f32;
                for i in 0..total {
                    assert!(
                        l32[i].is_finite()
                            && r32[i].is_finite()
                            && l128[i].is_finite()
                            && r128[i].is_finite(),
                        "non-finite sample for {label} unison={unison}"
                    );
                    let d = (l32[i] - l128[i]).abs().max((r32[i] - r128[i]).abs());
                    if i < 1024 {
                        held_max_diff = held_max_diff.max(d);
                    } else {
                        glide_max_diff = glide_max_diff.max(d);
                    }
                }
                assert!(
                    held_max_diff < 1e-5,
                    "PC-060 held-note block-size invariance failed for {label} unison={unison}: held_max_diff={held_max_diff}"
                );
                if sm == 0.0 {
                    assert!(
                        glide_max_diff < 1e-5,
                        "PC-060 gliding block-size invariance failed for {label} unison={unison}: glide_max_diff={glide_max_diff}"
                    );
                }
            }
        }
    }

    #[test]
    fn pc060_unison_and_mip_caches_persist_across_subblocks_and_invalidate_on_edits() {
        let sr = 48_000.0;
        let mut init = DEFAULTS;
        init[1] = 220.0;
        init[2] = 0.5;
        init[3] = 1.0; // Bend (2x OS)
        init[4] = 0.5;
        init[5] = 16.0;
        init[6] = 35.0;
        init[10] = 1.0;

        let mut osc = WavetableOsc::new(sr, init);
        assert!(!osc.unison_cache_valid);
        let (mut l, mut r) = ([0.0f32; 32], [0.0f32; 32]);
        osc.process_planar(None, [&mut l, &mut r]);
        assert!(osc.unison_cache_valid);
        assert_eq!(osc.cached_unison, 16);
        assert_eq!(osc.cached_os_factor, 2);
        assert!((osc.last_freq_key - 220.0).abs() < 1e-3);
        let first_ratios = osc.voice_ratio;
        let first_inc = osc.voice_inc;

        // Second 32-sample sub-block on held note keeps caches valid with identical values.
        osc.process_planar(None, [&mut l, &mut r]);
        assert!(osc.unison_cache_valid);
        assert_eq!(osc.voice_ratio, first_ratios);
        assert_eq!(osc.voice_inc, first_inc);

        // Changing detune updates the cached voice_ratio & voice_inc cleanly.
        assert!(osc.set_parameter(6, 70.0));
        for _ in 0..8 {
            osc.process_planar(None, [&mut l, &mut r]);
        }
        assert!((osc.voice_ratio[0] - first_ratios[0]).abs() > 1e-3);

        // reset() and set_custom_wavetable() invalidate caches cleanly.
        osc.reset();
        assert!(!osc.unison_cache_valid);
        assert!(osc.last_freq_key < 0.0);
        assert!(osc.last_mip_key < 0.0);
        osc.process_planar(None, [&mut l, &mut r]);
        assert!(osc.unison_cache_valid);

        let custom: Vec<f32> = (0..256).map(|i| (TAU * i as f32 / 256.0).sin()).collect();
        assert!(osc.set_custom_wavetable(&[1.0, 256.0], &custom));
        assert!(!osc.unison_cache_valid);
        assert!(osc.last_freq_key < 0.0);
    }

    #[test]
    fn pc059b_wavetable_process_channel_matches_stereo_bit_for_bit() {
        let sr = 48_000.0;
        let frames = 256usize;
        let pm_l: Vec<f32> = (0..frames)
            .map(|i| 0.4 * (TAU * 190.0 * i as f32 / sr).sin())
            .collect();
        let pm_r: Vec<f32> = (0..frames)
            .map(|i| 0.4 * (TAU * 270.0 * i as f32 / sr).cos())
            .collect();

        for (wm, warp, pm_idx, unison, sm, sa) in [
            (0.0, 0.0, 0.0, 5.0, 0.0, 0.0),  // 1x plain
            (1.0, 0.6, 0.0, 16.0, 0.0, 0.0), // 2x Bend 16-voice
            (9.0, 0.7, 0.0, 5.0, 0.0, 0.0),  // 2x AM
            (2.0, 0.5, 0.0, 5.0, 0.0, 0.0),  // 4x Sync
            (0.0, 0.0, 0.8, 5.0, 0.0, 0.0),  // 4x PM
            (1.0, 0.4, 0.0, 5.0, 7.0, 0.55), // 2x Spectral + Bend
        ] {
            let mut init = DEFAULTS;
            init[0] = 0.0;
            init[1] = 240.0;
            init[2] = 0.35;
            init[3] = wm;
            init[4] = warp;
            init[5] = unison;
            init[6] = 30.0;
            init[7] = 0.85;
            init[9] = pm_idx;
            init[10] = 0.9;
            init[14] = sm;
            init[15] = sa;

            let mut osc_stereo = WavetableOsc::new(sr, init);
            let mut osc_l = WavetableOsc::new(sr, init);
            let mut osc_r = WavetableOsc::new(sr, init);

            let (mut sl, mut sr_out) = (vec![0.0f32; frames], vec![0.0f32; frames]);
            let mut mono_l = vec![0.0f32; frames];
            let mut mono_r = vec![0.0f32; frames];

            let pm_opt = Some([pm_l.as_slice(), pm_r.as_slice()]);
            osc_stereo.process_planar(pm_opt, [&mut sl, &mut sr_out]);
            osc_l.process_channel(0, pm_opt, &mut mono_l);
            osc_r.process_channel(1, pm_opt, &mut mono_r);

            let diff_l = sl
                .iter()
                .zip(mono_l.iter())
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            let diff_r = sr_out
                .iter()
                .zip(mono_r.iter())
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(
                diff_l < 1e-6 && diff_r < 1e-6,
                "PC-059b process_channel mismatch (wm={wm}, unison={unison}, sm={sm}): diff_l={diff_l}, diff_r={diff_r}"
            );
        }
    }

    #[test]
    fn pc063d_decimator_impulse_delay_matches_reported_latency() {
        // Measure exact host-rate impulse peak through OscDecimator2x and OscDecimator4x.
        let mut d2 = OscDecimator2x::new();
        let mut peak2_idx = 0usize;
        let mut peak2_val = 0.0f32;
        for n in 0..40 {
            let s = if n == 0 { 1.0 } else { 0.0 };
            let [y, _] = d2.process([[s, s], [s, s]]);
            if y.abs() > peak2_val {
                peak2_val = y.abs();
                peak2_idx = n;
            }
        }
        assert_eq!(peak2_idx, OscDecimator2x::latency_samples());
        assert_eq!(OscDecimator2x::latency_samples(), 15);

        let mut d4 = OscDecimator4x::new();
        let mut peak4_idx = 0usize;
        let mut peak4_val = 0.0f32;
        for n in 0..48 {
            let s = if n == 0 { 1.0 } else { 0.0 };
            let [y, _] = d4.process([[s, s], [s, s], [s, s], [s, s]]);
            if y.abs() > peak4_val {
                peak4_val = y.abs();
                peak4_idx = n;
            }
        }
        assert_eq!(peak4_idx, OscDecimator4x::latency_samples());
        assert_eq!(OscDecimator4x::latency_samples(), 18);

        let mut osc = WavetableOsc::new(48_000.0, DEFAULTS);
        assert_eq!(osc.latency_samples(), 0); // 1x plain
        assert!(osc.set_parameter(3, 1.0)); // Bend
        assert!(osc.set_parameter(4, 0.5));
        assert_eq!(osc.latency_samples(), 15); // 2x
        assert!(osc.set_parameter(3, 2.0)); // Sync
        assert_eq!(osc.latency_samples(), 18); // 4x
    }

    #[test]
    fn pc064_wavetable_quality_tier_unison_cap_gain_match_spectral_hop_and_click_free_switch() {
        let sr = 48_000.0;
        let mut init = DEFAULTS;
        init[0] = 0.0;
        init[1] = 440.0;
        init[2] = 0.5; // Saw
        init[5] = 16.0; // 16-voice unison
        init[6] = 50.0; // 50 cents detune so all 16 voices beat through full cycles in 1 s
        init[7] = 0.85; // wide stereo spread
        init[8] = 1.0; // full phase scatter so steady-state unison voices are uncorrelated
        init[10] = 0.8;

        // 1. Studio (0) is bit-identical to default; Live (1) caps to 8; Eco (2) caps to 4;
        //    equal-power gain norm stays unit-power, RMS loudness matches, and stereo width survives.
        let mut osc_default = WavetableOsc::new(sr, init);
        let mut osc_studio = WavetableOsc::new(sr, init);
        let mut osc_live = WavetableOsc::new(sr, init);
        let mut osc_eco = WavetableOsc::new(sr, init);
        osc_studio.set_quality_tier(0);
        osc_live.set_quality_tier(1);
        osc_eco.set_quality_tier(2);

        let n = 48_000usize;
        let (mut dl, mut dr) = (vec![0.0f32; n], vec![0.0f32; n]);
        let (mut sl, mut sr_b) = (vec![0.0f32; n], vec![0.0f32; n]);
        let (mut ll, mut lr) = (vec![0.0f32; n], vec![0.0f32; n]);
        let (mut el, mut er) = (vec![0.0f32; n], vec![0.0f32; n]);
        osc_default.process_planar(None, [&mut dl, &mut dr]);
        osc_studio.process_planar(None, [&mut sl, &mut sr_b]);
        osc_live.process_planar(None, [&mut ll, &mut lr]);
        osc_eco.process_planar(None, [&mut el, &mut er]);

        assert_eq!(dl, sl, "Studio tier must be bit-identical to default L");
        assert_eq!(dr, sr_b, "Studio tier must be bit-identical to default R");
        assert_eq!(osc_studio.cached_unison, 16);
        assert_eq!(osc_live.cached_unison, 8);
        assert_eq!(osc_eco.cached_unison, 4);
        assert_eq!(osc_eco.target_parameter(5), Some(16.0));
        for (label, osc) in [
            ("studio", &osc_studio),
            ("live", &osc_live),
            ("eco", &osc_eco),
        ] {
            let pow_l: f32 = osc
                .voice_gain_l
                .iter()
                .take(osc.cached_unison)
                .map(|g| g * g)
                .sum();
            let pow_r: f32 = osc
                .voice_gain_r
                .iter()
                .take(osc.cached_unison)
                .map(|g| g * g)
                .sum();
            assert!(
                (pow_l - 1.0).abs() < 1e-5 && (pow_r - 1.0).abs() < 1e-5,
                "{label}: unison power norm mismatch (L={pow_l}, R={pow_r})"
            );
        }

        let rms_s = stereo_rms(&sl[2048..], &sr_b[2048..]);
        let rms_l = stereo_rms(&ll[2048..], &lr[2048..]);
        let rms_e = stereo_rms(&el[2048..], &er[2048..]);
        assert!(
            (rms_l / rms_s - 1.0).abs() < 0.2 && (rms_e / rms_s - 1.0).abs() < 0.2,
            "RMS mismatch across quality tiers: studio={rms_s:.4}, live={rms_l:.4}, eco={rms_e:.4}"
        );
        assert!(
            stereo_diff_rms(&ll[2048..], &lr[2048..]) > 0.05
                && stereo_diff_rms(&el[2048..], &er[2048..]) > 0.05,
            "Stereo spread lost in Live/Eco"
        );

        // 2. Spectral hop cadence floor: Live >= 384, Eco >= 512.
        let mut spec_init = DEFAULTS;
        spec_init[1] = 220.0;
        spec_init[10] = 0.8;
        spec_init[14] = 7.0; // LowPass spectral mode
        spec_init[15] = 0.2;
        for (tier, expected_floor) in [(1u8, 384usize), (2u8, 512usize)] {
            let mut osc = WavetableOsc::new(sr, spec_init);
            osc.set_quality_tier(tier);
            let (mut bl, mut br) = ([0.0f32; 64], [0.0f32; 64]);
            osc.process_planar(None, [&mut bl, &mut br]);
            // Advance less than expected_floor while modulating spectralAmount: no rebuild yet.
            let mut rebuilt_early = false;
            for step in 1..(expected_floor / 64) {
                let _ = osc.set_parameter(15, 0.2 + step as f32 * 0.08);
                let prev_buf = osc.spectral.active_buf;
                osc.process_planar(None, [&mut bl, &mut br]);
                if osc.spectral.active_buf != prev_buf {
                    rebuilt_early = true;
                }
            }
            assert!(
                !rebuilt_early,
                "tier {tier} rebuilt spectral frame before {expected_floor}-sample hop floor"
            );
            // Cross the hop floor -> must rebuild cleanly.
            let prev_buf = osc.spectral.active_buf;
            let _ = osc.set_parameter(15, 0.9);
            for _ in 0..4 {
                osc.process_planar(None, [&mut bl, &mut br]);
            }
            assert_ne!(
                osc.spectral.active_buf, prev_buf,
                "tier {tier} failed to rebuild spectral frame after hop floor"
            );
        }

        // 3. Mid-note tier switches (Studio -> Live -> Eco -> Live -> Studio) across 1x, 2x, 4x:
        //    zero NaNs, constant latency, smooth click-free transitions.
        for (wm, warp, expected_lat) in [(0.0f32, 0.0f32, 0usize), (1.0, 0.5, 15), (2.0, 0.5, 18)] {
            let mut sw_init = init;
            sw_init[3] = wm;
            sw_init[4] = warp;
            let mut osc = WavetableOsc::new(sr, sw_init);
            let mut prev_l = 0.0f32;
            let mut prev_r = 0.0f32;
            let mut baseline_step = 0.0f32;
            let mut switch_step = 0.0f32;
            let tiers = [0u8, 0, 1, 1, 2, 2, 1, 1, 0, 0];
            let (mut bl, mut br) = ([0.0f32; 128], [0.0f32; 128]);
            for (idx, &tier) in tiers.iter().enumerate() {
                osc.set_quality_tier(tier);
                assert_eq!(osc.latency_samples(), expected_lat);
                osc.process_planar(None, [&mut bl, &mut br]);
                assert_eq!(osc.latency_samples(), expected_lat);
                for i in 0..128 {
                    assert!(bl[i].is_finite() && br[i].is_finite());
                    if idx == 1 {
                        baseline_step = baseline_step
                            .max((bl[i] - prev_l).abs())
                            .max((br[i] - prev_r).abs());
                    } else if idx > 1 && i < 4 {
                        switch_step = switch_step
                            .max((bl[i] - prev_l).abs())
                            .max((br[i] - prev_r).abs());
                    }
                    prev_l = bl[i];
                    prev_r = br[i];
                }
            }
            assert!(
                switch_step <= (baseline_step * 2.2).max(0.25),
                "wm={wm}: click on mid-note quality tier switch (switch_step={switch_step:.4}, baseline={baseline_step:.4})"
            );
        }
    }

    #[test]
    fn pc064b_wavetable_eco_single_mip_fast_path_decimator_and_click_free_switch() {
        let sr = 48_000.0;

        // 1. Eco single-mip activates `uniform_mip` on fractional mip frequencies while
        //    staying bandlimited at high pitch (C8 sawtooth @ 4186 Hz).
        let mut hi_init = DEFAULTS;
        hi_init[0] = 0.0; // BasicShapes
        hi_init[1] = 4186.0;
        hi_init[2] = 0.5; // Saw
        hi_init[10] = 1.0;
        let mut osc_hi_studio = WavetableOsc::new(sr, hi_init);
        let mut osc_hi_eco = WavetableOsc::new(sr, hi_init);
        osc_hi_eco.set_quality_tier(2);
        let (mut sl, mut sr_b) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        let (mut el, mut er) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        osc_hi_studio.process_planar(None, [&mut sl, &mut sr_b]);
        osc_hi_eco.process_planar(None, [&mut el, &mut er]);
        assert!(
            osc_hi_eco.uniform_mip && osc_hi_eco.voice_m0[0] == osc_hi_eco.voice_m1[0],
            "Eco must select a single bandlimited mip and enable uniform_mip"
        );
        let fund = dft_mag(&el[1024..], 4186.0, sr);
        let alias = dft_mag(&el[1024..], 18_698.0, sr);
        let alias_db = 20.0 * (alias.max(1e-9) / fund.max(1e-9)).log10();
        assert!(
            alias_db < -55.0,
            "Eco single-mip C8 saw must stay bandlimited (<-55 dB): got {alias_db:.1} dB"
        );

        // 2. Across 1x (plain & frame-morph), 2x (Bend & Fold), and 4x (Sync):
        //    - Studio (0) and Live (1) are bit-identical when unison <= 8
        //    - latency_samples() is strictly invariant across Studio/Live/Eco
        //    - Studio -> Eco -> Studio mid-note is finite, gain-matched, and click-free.
        let cases: &[(f32, f32, f32, usize, &str)] = &[
            (0.0, 0.0, 0.5, 0, "1x-single-frame"),
            (0.0, 0.0, 0.37, 0, "1x-morph-frame"),
            (1.0, 0.55, 0.5, 15, "2x-bend"),
            (5.0, 0.6, 0.25, 15, "2x-fold"),
            (2.0, 0.5, 0.5, 18, "4x-sync"),
        ];
        for &(wm, warp, tpos, expected_lat, label) in cases {
            let mut init = DEFAULTS;
            init[0] = 0.0;
            init[1] = 330.0;
            init[2] = tpos;
            init[3] = wm;
            init[4] = warp;
            init[5] = 4.0;
            init[6] = 20.0;
            init[7] = 0.8;
            init[10] = 0.8;

            let mut osc_s = WavetableOsc::new(sr, init);
            let mut osc_l = WavetableOsc::new(sr, init);
            let mut osc_e = WavetableOsc::new(sr, init);
            osc_s.set_quality_tier(0);
            osc_l.set_quality_tier(1);
            osc_e.set_quality_tier(2);
            assert_eq!(osc_s.latency_samples(), expected_lat, "{label}: Studio lat");
            assert_eq!(osc_l.latency_samples(), expected_lat, "{label}: Live lat");
            assert_eq!(osc_e.latency_samples(), expected_lat, "{label}: Eco lat");

            let (mut al, mut ar) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
            let (mut bl, mut br) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
            let (mut cl, mut cr) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
            osc_s.process_planar(None, [&mut al, &mut ar]);
            osc_l.process_planar(None, [&mut bl, &mut br]);
            osc_e.process_planar(None, [&mut cl, &mut cr]);
            assert_eq!(al, bl, "{label}: Live diverged from Studio L");
            assert_eq!(ar, br, "{label}: Live diverged from Studio R");
            let rms_s = stereo_rms(&al[1024..], &ar[1024..]);
            let rms_e = stereo_rms(&cl[1024..], &cr[1024..]);
            assert!(
                (rms_e / rms_s - 1.0).abs() < 0.12,
                "{label}: RMS mismatch Studio={rms_s:.4} vs Eco={rms_e:.4}"
            );

            // Mid-note switch Studio -> Eco -> Studio
            let mut osc = WavetableOsc::new(sr, init);
            let mut prev_l = 0.0f32;
            let mut prev_r = 0.0f32;
            let mut baseline_step = 0.0f32;
            let mut switch_step = 0.0f32;
            let (mut wl, mut wr) = ([0.0f32; 128], [0.0f32; 128]);
            for (blk, &tier) in [0u8, 0, 2, 2, 2, 0, 0].iter().enumerate() {
                osc.set_quality_tier(tier);
                assert_eq!(
                    osc.latency_samples(),
                    expected_lat,
                    "{label}: lat before blk {blk}"
                );
                osc.process_planar(None, [&mut wl, &mut wr]);
                assert_eq!(
                    osc.latency_samples(),
                    expected_lat,
                    "{label}: lat after blk {blk}"
                );
                for i in 0..128 {
                    assert!(
                        wl[i].is_finite() && wr[i].is_finite(),
                        "{label}: non-finite"
                    );
                    if blk == 1 {
                        baseline_step = baseline_step
                            .max((wl[i] - prev_l).abs())
                            .max((wr[i] - prev_r).abs());
                    } else if (blk == 2 || blk == 5) && i < 8 {
                        switch_step = switch_step
                            .max((wl[i] - prev_l).abs())
                            .max((wr[i] - prev_r).abs());
                    }
                    prev_l = wl[i];
                    prev_r = wr[i];
                }
            }
            assert!(
                switch_step <= (baseline_step * 2.2).max(0.25),
                "{label}: click on Studio<->Eco switch (switch={switch_step:.4}, baseline={baseline_step:.4})"
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn scalar_reference_substep(
        wt: &Wavetable,
        frames_idx: (usize, usize, f32),
        unison: usize,
        warp_mode: usize,
        warp: f32,
        pm_active: bool,
        pm_sub: f32,
        eco: bool,
        phases: &mut [f64; MAX_UNISON],
        voice_inc: &[f64; MAX_UNISON],
        voice_dt: &[f32; MAX_UNISON],
        voice_m0: &[usize; MAX_UNISON],
        voice_m1: &[usize; MAX_UNISON],
        voice_mfrac: &[f32; MAX_UNISON],
        gain_l: &[f32; MAX_UNISON],
        gain_r: &[f32; MAX_UNISON],
    ) -> (f32, f32) {
        let mut wp = [0.0f32; MAX_UNISON];
        for v in 0..unison {
            let ph = phases[v];
            wp[v] = if pm_active {
                manifold_node::dsp_math::wrap_unit_f32(ph as f32 + pm_sub)
            } else {
                ph as f32
            };
            let next = ph + voice_inc[v];
            phases[v] = if next >= 1.0 { next - 1.0 } else { next };
        }
        let mut win = [1.0f32; MAX_UNISON];
        let has_win = if warp_mode != 0 && warp_mode != WARP_MODE_AM && warp.abs() >= 1e-4 {
            apply_warp_voices(warp_mode, warp, unison, voice_dt, eco, &mut wp, &mut win)
        } else {
            false
        };
        let (f0, f1, ffrac) = frames_idx;
        let frame0 = &wt.frames[f0];
        let frame1 = &wt.frames[f1];
        let mut sum_l = 0.0f32;
        let mut sum_r = 0.0f32;
        for v in 0..unison {
            let mut s = if f0 == f1 {
                frame0.sample_precomputed(wp[v], voice_m0[v], voice_m1[v], voice_mfrac[v])
            } else {
                let s0 = frame0.sample_precomputed(wp[v], voice_m0[v], voice_m1[v], voice_mfrac[v]);
                let s1 = frame1.sample_precomputed(wp[v], voice_m0[v], voice_m1[v], voice_mfrac[v]);
                s0 + (s1 - s0) * ffrac
            };
            if has_win {
                s *= win[v];
            }
            sum_l += s * gain_l[v];
            sum_r += s * gain_r[v];
        }
        (sum_l, sum_r)
    }

    #[test]
    fn pc068_simd4_unison_parity_and_throughput() {
        // 1. Branchless Simd4 wrap_unit matches scalar wrap_unit_f32 across negative & multi-wrap inputs.
        for vals in [
            [0.0f32, 0.25, 0.9999, 1.0],
            [-0.25, -1.75, 1.35, 3.85],
            [-3.0, -0.001, 2.5, 0.5],
        ] {
            let got = simd4_wrap_unit(Simd4::load(&vals)).to_array();
            for k in 0..4 {
                let exp = manifold_node::dsp_math::wrap_unit_f32(vals[k]);
                assert!(
                    (got[k] - exp).abs() < 1e-6,
                    "simd4_wrap_unit({}) got {} expected {}",
                    vals[k],
                    got[k],
                    exp
                );
            }
        }

        // 2. Exact scalar-vs-SIMD parity (< 1e-5) across 1, 3, 4, 7, 8, 12, 16 voices,
        //    all 7 stack modes, all 11 warp modes, 1x/2x/4x OS, and Studio/Live/Eco.
        let sr = 48_000.0f32;
        let bank = builtin_bank();
        let wt = &bank.tables[0];
        let spectral = SpectralState::new();
        let frames = 128usize;

        for &unison in &[1usize, 3, 4, 7, 8, 12, 16] {
            for stack in 0..NUM_UNISON_STACK_MODES {
                for &tier in &[0u8, 1, 2] {
                    let eff_u = match tier {
                        1 => unison.min(8),
                        2.. => unison.min(4),
                        _ => unison,
                    };
                    let eco = tier >= 2;
                    for &tpos in &[0.5f32, 0.37] {
                        for &(warp_mode, warp, pm_idx) in &[
                            (0usize, 0.0f32, 0.0f32),
                            (1, 0.55, 0.0),
                            (2, 0.5, 0.0),
                            (3, 0.6, 0.0),
                            (4, -0.45, 0.0),
                            (5, 0.5, 0.0),
                            (6, 0.5, 0.0),
                            (7, 0.65, 0.0),
                            (8, -0.5, 0.0),
                            (9, 0.7, 0.0),
                            (10, 0.6, 0.0),
                            (0, 0.0, 0.6),
                        ] {
                            let mut init = DEFAULTS;
                            init[0] = 0.0;
                            init[1] = 330.0;
                            init[2] = tpos;
                            init[3] = warp_mode as f32;
                            init[4] = warp;
                            init[5] = unison as f32;
                            init[6] = 32.0;
                            init[7] = 0.85;
                            init[8] = 0.6;
                            init[9] = pm_idx;
                            init[10] = 0.85;
                            init[11] = 0.75;
                            init[12] = stack as f32;

                            let mut osc = WavetableOsc::new(sr, init);
                            osc.set_quality_tier(tier);
                            let expected_lat = match (warp_mode, warp.abs() > 1e-4, pm_idx > 0.25) {
                                (2 | 6, true, _) | (_, _, true) => 18,
                                (1 | 3 | 4 | 5 | 7 | 8 | 10, true, _) => 15,
                                _ => 0,
                            };

                            // Run 1 block of WavetableOsc to populate caches & verify latency invariance.
                            let pm_in = [0.25f32; 128];
                            let pm_opt = (pm_idx > 0.0 || warp_mode == WARP_MODE_AM)
                                .then_some([&pm_in[..], &pm_in[..]]);
                            let (mut out_l, mut out_r) = ([0.0f32; 128], [0.0f32; 128]);
                            osc.process_planar(pm_opt, [&mut out_l, &mut out_r]);
                            if warp_mode != WARP_MODE_AM {
                                assert_eq!(osc.latency_samples(), expected_lat);
                            }
                            assert!(out_l.iter().all(|x| x.is_finite()));
                            assert!(out_r.iter().all(|x| x.is_finite()));

                            // Compare scalar reference vs 4-wide SIMD substep & hoisted 1x path.
                            let frames_idx = resolve_frame_indices(wt.frames.len(), tpos);
                            let mut ph_scalar = osc.phases;
                            let mut ph_simd = osc.phases;
                            let mut max_diff = 0.0f32;
                            let pm_active = pm_idx > 0.0 && warp_mode != WARP_MODE_AM;

                            for s_idx in 0..frames {
                                let pm_sub = if pm_active {
                                    0.15 * (s_idx as f32 * 0.09).sin()
                                } else {
                                    0.0
                                };
                                let (sl, sr_v) = scalar_reference_substep(
                                    wt,
                                    frames_idx,
                                    eff_u,
                                    warp_mode,
                                    warp,
                                    pm_active,
                                    pm_sub,
                                    eco,
                                    &mut ph_scalar,
                                    &osc.voice_inc,
                                    &osc.voice_dt,
                                    &osc.voice_m0,
                                    &osc.voice_m1,
                                    &osc.voice_mfrac,
                                    &osc.voice_gain_l,
                                    &osc.voice_gain_r,
                                );
                                let (vl, vr) = eval_substep_accum::<false>(
                                    wt,
                                    &spectral,
                                    false,
                                    1.0,
                                    wt.frames.len(),
                                    frames_idx,
                                    eff_u,
                                    warp_mode,
                                    warp,
                                    pm_active,
                                    pm_sub,
                                    eco,
                                    &mut ph_simd,
                                    &osc.voice_inc,
                                    &osc.voice_dt,
                                    &osc.voice_m0,
                                    &osc.voice_m1,
                                    &osc.voice_mfrac,
                                    osc.uniform_mip,
                                    &osc.voice_gain_l,
                                    &osc.voice_gain_r,
                                );
                                max_diff = max_diff.max((sl - vl).abs()).max((sr_v - vr).abs());
                            }
                            assert!(
                                max_diff < 1e-5,
                                "SIMD vs scalar mismatch (unison={unison}, stack={stack}, tier={tier}, tpos={tpos}, wm={warp_mode}, pm={pm_idx}): max_diff={max_diff}"
                            );
                        }
                    }
                }
            }
        }

        // 3. Verify hoisted 1x fast path (Studio & Eco, uniform & non-uniform mip) matches scalar < 1e-5.
        for &(tier, unison, tpos, freq) in &[
            (0u8, 16usize, 0.37f32, 330.0f32),
            (0, 7, 0.5, 440.0),
            (1, 8, 0.37, 220.0),
            (2, 4, 0.5, 330.0),
            (2, 4, 0.37, 330.0),
            (2, 3, 0.37, 330.0),
        ] {
            let mut init = DEFAULTS;
            init[1] = freq;
            init[2] = tpos;
            init[5] = unison as f32;
            init[6] = 35.0;
            init[7] = 0.85;
            init[8] = 0.5;
            init[10] = 0.9;
            let mut osc = WavetableOsc::new(sr, init);
            osc.set_quality_tier(tier);
            // Warm 1 sample so caches populate, then snapshot state and compare 256 frames.
            let (mut w_l, mut w_r) = ([0.0f32; 1], [0.0f32; 1]);
            osc.process_planar(None, [&mut w_l, &mut w_r]);

            let mut ref_phases = osc.phases;
            let mut ref_dc_x = osc.dc_x;
            let mut ref_dc_y = osc.dc_y;
            let dc_r = osc.dc_r;
            let gain = osc.level;
            let eff_u = osc.cached_unison;
            let frames_idx = resolve_frame_indices(wt.frames.len(), tpos);
            let mut ref_l = [0.0f32; 256];
            let mut ref_r = [0.0f32; 256];
            for i in 0..256 {
                let (al, ar) = scalar_reference_substep(
                    wt,
                    frames_idx,
                    eff_u,
                    0,
                    0.0,
                    false,
                    0.0,
                    tier >= 2,
                    &mut ref_phases,
                    &osc.voice_inc,
                    &osc.voice_dt,
                    &osc.voice_m0,
                    &osc.voice_m1,
                    &osc.voice_mfrac,
                    &osc.voice_gain_l,
                    &osc.voice_gain_r,
                );
                let dl = al * gain;
                let dr = ar * gain;
                let yl = dl - ref_dc_x[0] + dc_r * ref_dc_y[0];
                let yr = dr - ref_dc_x[1] + dc_r * ref_dc_y[1];
                ref_dc_x = [dl, dr];
                ref_dc_y = [yl, yr];
                ref_l[i] = yl;
                ref_r[i] = yr;
            }
            let (mut got_l, mut got_r) = ([0.0f32; 256], [0.0f32; 256]);
            osc.process_planar(None, [&mut got_l, &mut got_r]);
            let max_diff = ref_l
                .iter()
                .zip(got_l.iter())
                .chain(ref_r.iter().zip(got_r.iter()))
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(
                max_diff < 1e-5,
                "Hoisted 1x path mismatch (tier={tier}, unison={unison}, tpos={tpos}): max_diff={max_diff}"
            );
        }

        // 4. Measure and report scalar vs 4-wide SIMD ns/sample throughput for 16-voice Studio.
        let mut init16 = DEFAULTS;
        init16[1] = 220.0;
        init16[2] = 0.37;
        init16[5] = 16.0;
        init16[6] = 30.0;
        init16[7] = 0.85;
        init16[10] = 0.9;
        let mut osc_bench = WavetableOsc::new(sr, init16);
        let (mut bl, mut br) = ([0.0f32; 128], [0.0f32; 128]);
        osc_bench.process_planar(None, [&mut bl, &mut br]);
        let frames_idx = resolve_frame_indices(wt.frames.len(), 0.37);
        let iters = 32_768usize;

        let mut ph_s = osc_bench.phases;
        let t0 = std::time::Instant::now();
        let mut sink_s = 0.0f32;
        for _ in 0..iters {
            let (l, r) = scalar_reference_substep(
                wt,
                frames_idx,
                16,
                0,
                0.0,
                false,
                0.0,
                false,
                &mut ph_s,
                &osc_bench.voice_inc,
                &osc_bench.voice_dt,
                &osc_bench.voice_m0,
                &osc_bench.voice_m1,
                &osc_bench.voice_mfrac,
                &osc_bench.voice_gain_l,
                &osc_bench.voice_gain_r,
            );
            sink_s += l + r;
        }
        let scalar_ns = t0.elapsed().as_nanos() as f64 / iters as f64;
        std::hint::black_box(sink_s);

        let mut ph_v = osc_bench.phases;
        let t1 = std::time::Instant::now();
        let mut sink_v = 0.0f32;
        for _ in 0..iters {
            let (l, r) = eval_substep_accum::<false>(
                wt,
                &spectral,
                false,
                1.0,
                wt.frames.len(),
                frames_idx,
                16,
                0,
                0.0,
                false,
                0.0,
                false,
                &mut ph_v,
                &osc_bench.voice_inc,
                &osc_bench.voice_dt,
                &osc_bench.voice_m0,
                &osc_bench.voice_m1,
                &osc_bench.voice_mfrac,
                osc_bench.uniform_mip,
                &osc_bench.voice_gain_l,
                &osc_bench.voice_gain_r,
            );
            sink_v += l + r;
        }
        let simd_ns = t1.elapsed().as_nanos() as f64 / iters as f64;
        std::hint::black_box(sink_v);

        let t2 = std::time::Instant::now();
        for _ in 0..(iters / 128) {
            osc_bench.process_planar(None, [&mut bl, &mut br]);
            std::hint::black_box(&bl);
        }
        let hoisted_ns = t2.elapsed().as_nanos() as f64 / iters as f64;
        eprintln!(
            "PC-068 wavetableOsc 16-voice dual-frame throughput: scalar={scalar_ns:.2} ns/sample, simd4_substep={simd_ns:.2} ns/sample, simd4_hoisted_1x={hoisted_ns:.2} ns/sample (speedup={:.2}x)",
            scalar_ns / hoisted_ns.max(1e-9)
        );
    }

    #[test]
    fn held_note_converges_without_f32_ulp_stall_into_fast_path() {
        let mut osc = WavetableOsc::new(48_000.0, DEFAULTS);
        // Jump from default 440 Hz to C5 (523.25116 Hz), tablePos=0.5, level=0.8.
        assert!(osc.set_parameter(1, 523.251_16));
        assert!(osc.set_parameter(2, 0.5));
        assert!(osc.set_parameter(10, 0.8));
        let mut l = [0.0f32; 128];
        let mut r = [0.0f32; 128];
        // ~60 ms of 48 kHz audio (24 blocks): every smoother must converge cleanly
        // without stalling in f32 ULP so the 1x steady-state fast path activates.
        for _ in 0..24 {
            osc.process_planar(None, [&mut l, &mut r]);
        }
        assert!(
            (osc.target[1] - osc.freq_hz).abs() <= osc.target[1].abs() * 1e-5 + 1e-5,
            "freq_hz stalled in f32 ULP: cur={} target={}",
            osc.freq_hz,
            osc.target[1]
        );
        assert!(
            (osc.target[2] - osc.table_pos).abs() <= 1e-5,
            "table_pos stalled: cur={} target={}",
            osc.table_pos,
            osc.target[2]
        );
        assert!(
            (osc.target[10] - osc.level).abs() <= 1e-5,
            "level stalled: cur={} target={}",
            osc.level,
            osc.target[10]
        );
    }
}
