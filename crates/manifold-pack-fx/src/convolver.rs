//! Zero-latency stereo impulse-response convolver.
//!
//! The first 256 taps run as a direct FIR, the rest as 256-sample FFT partitions
//! (up to 256 in total, 1.365 s at 48 kHz). A partition only needs input that has
//! already arrived by the time its output is due, so its work is spread evenly
//! over the block before. `process` and preset changes never allocate.
//!
//! Loads user stereo IRs via `resource::STEREO_PCM` and ships 4 built-in IRs:
//! - 1: ConcertHall (diffuse stereo room IR)
//! - 2: StudioPlate (dense bright metallic plate IR)
//! - 3: SpringTank (dispersive twangy spring reverb IR)
//! - 4: GuitarCab4x12 (tight 4x12 speaker cabinet body & cone resonance IR)

use std::f32::consts::PI;

use manifold_node::dsp_math::flush_denormal;
use manifold_node::simd::Simd4;

use crate::tail::{SleepGate, block_peak};

pub const PARAM_PRESET: u32 = 0; // 0=Custom, 1=ConcertHall, 2=StudioPlate, 3=SpringTank, 4=GuitarCab4x12
pub const PARAM_HIGH_CUT_HZ: u32 = 1;
pub const PARAM_WIDTH: u32 = 2;
pub const PARAM_GAIN_DB: u32 = 3;
pub const PARAM_MIX: u32 = 4;

const BLOCK_SIZE: usize = 256;
const FFT_SIZE: usize = BLOCK_SIZE * 2;
const BINS: usize = BLOCK_SIZE + 1;
const MAX_PARTITIONS: usize = 256;
pub const MAX_IR_FRAMES: usize = BLOCK_SIZE * MAX_PARTITIONS;
const PRESETS: usize = 4;
/// Longest run convolved in one go, so inputs and taps stay in cache.
const CHUNK: usize = 32;
/// Samples the wet path takes to duck out and back around an IR change.
const SWAP_FADE: usize = 240;

/// Radix-2 FFT with its twiddles and bit reversal worked out once.
struct Fft {
    cos: Vec<f32>,
    sin: Vec<f32>,
    reversed: Vec<u16>,
}

impl Fft {
    fn new() -> Self {
        // One contiguous run per stage: 1, 2, 4 ... 256 factors.
        let angles: Vec<f64> = (0..FFT_SIZE.trailing_zeros())
            .map(|stage| 1usize << stage)
            .flat_map(|half| (0..half).map(move |k| -std::f64::consts::PI * k as f64 / half as f64))
            .collect();
        let bits = FFT_SIZE.trailing_zeros();
        Self {
            cos: angles.iter().map(|angle| angle.cos() as f32).collect(),
            sin: angles.iter().map(|angle| angle.sin() as f32).collect(),
            reversed: (0..FFT_SIZE as u32)
                .map(|i| (i.reverse_bits() >> (32 - bits)) as u16)
                .collect(),
        }
    }

    /// Forward transform in place. Swap `re` and `im` for the unscaled inverse.
    fn run(&self, re: &mut [f32; FFT_SIZE], im: &mut [f32; FFT_SIZE]) {
        for (i, &j) in self.reversed.iter().enumerate() {
            let j = j as usize;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut half = 1;
        while half < FFT_SIZE {
            let cos = &self.cos[half - 1..half * 2 - 1];
            let sin = &self.sin[half - 1..half * 2 - 1];
            for (re, im) in re
                .chunks_exact_mut(half * 2)
                .zip(im.chunks_exact_mut(half * 2))
            {
                let (re_a, re_b) = re.split_at_mut(half);
                let (im_a, im_b) = im.split_at_mut(half);
                for k in 0..half {
                    let (c, s) = (cos[k], sin[k]);
                    let r = re_b[k] * c - im_b[k] * s;
                    let i = re_b[k] * s + im_b[k] * c;
                    re_b[k] = re_a[k] - r;
                    im_b[k] = im_a[k] - i;
                    re_a[k] += r;
                    im_a[k] += i;
                }
            }
            half *= 2;
        }
    }
}

/// Both channels' half spectra of one block.
#[derive(Clone)]
struct Spectrum {
    re: [[f32; BINS]; 2],
    im: [[f32; BINS]; 2],
}

impl Spectrum {
    const ZERO: Self = Self {
        re: [[0.0; BINS]; 2],
        im: [[0.0; BINS]; 2],
    };

    /// Transform two real blocks at once by packing them as one complex signal.
    fn analyse(&mut self, fft: &Fft, blocks: [&[f32]; 2], scale: f32) {
        let mut re = [0.0; FFT_SIZE];
        let mut im = [0.0; FFT_SIZE];
        re[..blocks[0].len()].copy_from_slice(blocks[0]);
        im[..blocks[1].len()].copy_from_slice(blocks[1]);
        fft.run(&mut re, &mut im);
        let half = 0.5 * scale;
        for k in 0..BINS {
            let mirror = (FFT_SIZE - k) % FFT_SIZE;
            self.re[0][k] = half * (re[k] + re[mirror]);
            self.im[0][k] = half * (im[k] - im[mirror]);
            self.re[1][k] = half * (im[k] + im[mirror]);
            self.im[1][k] = half * (re[mirror] - re[k]);
        }
    }

    /// Back to two real blocks, undoing the packing in [`Self::analyse`].
    fn synthesise(&self, fft: &Fft, re: &mut [f32; FFT_SIZE], im: &mut [f32; FFT_SIZE]) {
        for k in 0..BINS {
            re[k] = self.re[0][k] - self.im[1][k];
            im[k] = self.im[0][k] + self.re[1][k];
        }
        for k in 1..BLOCK_SIZE {
            re[FFT_SIZE - k] = self.re[0][k] + self.im[1][k];
            im[FFT_SIZE - k] = self.re[1][k] - self.im[0][k];
        }
        fft.run(im, re);
    }

    #[inline]
    fn accumulate_channel(
        yr: &mut [f32; BINS],
        yi: &mut [f32; BINS],
        xr: &[f32; BINS],
        xi: &[f32; BINS],
        hr: &[f32; BINS],
        hi: &[f32; BINS],
    ) {
        let ((yr_c, yr_rem), (yi_c, yi_rem)) = (yr.as_chunks_mut::<4>(), yi.as_chunks_mut::<4>());
        let ((xr_c, xr_rem), (xi_c, xi_rem)) = (xr.as_chunks::<4>(), xi.as_chunks::<4>());
        let ((hr_c, hr_rem), (hi_c, hi_rem)) = (hr.as_chunks::<4>(), hi.as_chunks::<4>());
        for i in 0..yr_c.len() {
            let vxr = Simd4::load(&xr_c[i]);
            let vxi = Simd4::load(&xi_c[i]);
            let vhr = Simd4::load(&hr_c[i]);
            let vhi = Simd4::load(&hi_c[i]);
            let vyr = Simd4::load(&yr_c[i]);
            let vyi = Simd4::load(&yi_c[i]);
            (vyr + (vxr * vhr - vxi * vhi)).store(&mut yr_c[i]);
            (vyi + (vxr * vhi + vxi * vhr)).store(&mut yi_c[i]);
        }
        for i in 0..yr_rem.len() {
            yr_rem[i] += xr_rem[i] * hr_rem[i] - xi_rem[i] * hi_rem[i];
            yi_rem[i] += xr_rem[i] * hi_rem[i] + xi_rem[i] * hr_rem[i];
        }
    }

    fn accumulate(&mut self, input: &Self, response: &Self) {
        for channel in 0..2 {
            Self::accumulate_channel(
                &mut self.re[channel],
                &mut self.im[channel],
                &input.re[channel],
                &input.im[channel],
                &response.re[channel],
                &response.im[channel],
            );
        }
    }

    /// True-stereo cross-feed accumulation:
    /// `out_L += in_R * cross[0]` (`RL`) and `out_R += in_L * cross[1]` (`LR`).
    fn accumulate_cross(&mut self, input: &Self, cross: &Self) {
        Self::accumulate_channel(
            &mut self.re[0],
            &mut self.im[0],
            &input.re[1],
            &input.im[1],
            &cross.re[0],
            &cross.im[0],
        );
        Self::accumulate_channel(
            &mut self.re[1],
            &mut self.im[1],
            &input.re[0],
            &input.im[0],
            &cross.re[1],
            &cross.im[1],
        );
    }
}

/// An impulse response ready to convolve with (2-channel stereo or 4-channel true-stereo).
struct Response {
    /// Direct paths `[LL, RR]`.
    head: [[f32; BLOCK_SIZE]; 2],
    tail: Vec<Spectrum>,
    /// Optional true-stereo cross paths `[RL (inR->outL), LR (inL->outR)]`.
    cross_head: Option<[[f32; BLOCK_SIZE]; 2]>,
    cross_tail: Vec<Spectrum>,
    partitions: usize,
    frames: usize,
}

impl Response {
    fn empty() -> Self {
        Self {
            head: [[0.0; BLOCK_SIZE]; 2],
            tail: Vec::new(),
            cross_head: None,
            cross_tail: Vec::new(),
            partitions: 1,
            frames: 0,
        }
    }

    fn load(&mut self, fft: &Fft, left: &[f32], right: &[f32]) {
        let frames = left.len().min(right.len()).min(MAX_IR_FRAMES);
        self.frames = frames;
        self.partitions = frames.div_ceil(BLOCK_SIZE).max(1);
        self.head = [[0.0; BLOCK_SIZE]; 2];
        let first = frames.min(BLOCK_SIZE);
        self.head[0][..first].copy_from_slice(&left[..first]);
        self.head[1][..first].copy_from_slice(&right[..first]);
        self.tail.clear();
        self.tail.resize(self.partitions - 1, Spectrum::ZERO);
        self.cross_head = None;
        self.cross_tail.clear();
        // The inverse transform is unscaled, so its 1/N lives here.
        let scale = 1.0 / FFT_SIZE as f32;
        for (p, spectrum) in self.tail.iter_mut().enumerate() {
            let start = (p + 1) * BLOCK_SIZE;
            let end = (start + BLOCK_SIZE).min(frames);
            spectrum.analyse(fft, [&left[start..end], &right[start..end]], scale);
        }
    }

    /// Load a 4-channel true-stereo impulse response:
    /// `ll` (inL->outL), `rr` (inR->outR), `rl` (inR->outL), `lr` (inL->outR).
    fn load_true_stereo(&mut self, fft: &Fft, ll: &[f32], rr: &[f32], rl: &[f32], lr: &[f32]) {
        let frames = ll
            .len()
            .min(rr.len())
            .min(rl.len())
            .min(lr.len())
            .min(MAX_IR_FRAMES);
        self.frames = frames;
        self.partitions = frames.div_ceil(BLOCK_SIZE).max(1);
        self.head = [[0.0; BLOCK_SIZE]; 2];
        let mut cross_head = [[0.0; BLOCK_SIZE]; 2];
        let first = frames.min(BLOCK_SIZE);
        self.head[0][..first].copy_from_slice(&ll[..first]);
        self.head[1][..first].copy_from_slice(&rr[..first]);
        cross_head[0][..first].copy_from_slice(&rl[..first]);
        cross_head[1][..first].copy_from_slice(&lr[..first]);
        self.cross_head = Some(cross_head);
        self.tail.clear();
        self.tail.resize(self.partitions - 1, Spectrum::ZERO);
        self.cross_tail.clear();
        self.cross_tail.resize(self.partitions - 1, Spectrum::ZERO);
        let scale = 1.0 / FFT_SIZE as f32;
        for p in 0..self.tail.len() {
            let start = (p + 1) * BLOCK_SIZE;
            let end = (start + BLOCK_SIZE).min(frames);
            self.tail[p].analyse(fft, [&ll[start..end], &rr[start..end]], scale);
            self.cross_tail[p].analyse(fft, [&rl[start..end], &lr[start..end]], scale);
        }
    }

    fn samples(&self) -> usize {
        self.partitions * BLOCK_SIZE
    }
}

/// Author one built-in impulse response: direct `[LL, RR]` plus optional true-stereo
/// cross-room reflections `[RL (inR->outL), LR (inL->outR)]`.
fn builtin_response(preset: u32, sample_rate: f32) -> ([Vec<f32>; 2], Option<[Vec<f32>; 2]>) {
    let sr = sample_rate;
    let len = match preset {
        1 => ((sr * 1.25) as usize).clamp(4096, BLOCK_SIZE * MAX_PARTITIONS), // 1.25s true-stereo hall
        2 => ((sr * 1.10) as usize).clamp(4096, BLOCK_SIZE * MAX_PARTITIONS), // 1.10s true-stereo plate
        3 => ((sr * 0.85) as usize).clamp(2048, BLOCK_SIZE * MAX_PARTITIONS), // 0.85s spring tank
        4 => ((sr * 0.045) as usize).clamp(256, 4096), // 45ms tight 4x12 guitar cab
        _ => ((sr * 0.32) as usize).clamp(1024, BLOCK_SIZE * MAX_PARTITIONS),
    };
    let mut ir_ll = vec![0.0f32; len];
    let mut ir_rr = vec![0.0f32; len];
    let mut ir_rl = vec![0.0f32; len];
    let mut ir_lr = vec![0.0f32; len];
    let mut has_cross = false;
    let mut seed_ll = 0x1357_9BDFu32;
    let mut seed_rr = 0x2468_ACE1u32;
    let mut seed_rl = 0x5A3C_96E5u32;
    let mut seed_lr = 0xA5C3_691Bu32;
    let next_noise = |seed: &mut u32| -> f32 {
        let mut x = *seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        *seed = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    };

    match preset {
        // 1: ConcertHall — warm diffuse true-stereo hall (1.25s tail, 12ms cross-wall delay)
        1 => {
            has_cross = true;
            let cross_delay = ((sr * 0.012) as usize).min(len / 4);
            let mut lp_ll = 0.0f32;
            let mut lp_rr = 0.0f32;
            let mut lp_rl = 0.0f32;
            let mut lp_lr = 0.0f32;
            for i in 0..len {
                let t = i as f32 / sr;
                let env = (-t * 5.2).exp() * (1.0 - (-t * 95.0).exp());
                let nll = next_noise(&mut seed_ll) * env;
                let nrr = next_noise(&mut seed_rr) * env;
                lp_ll += (nll - lp_ll) * 0.35;
                lp_rr += (nrr - lp_rr) * 0.35;
                ir_ll[i] = lp_ll;
                ir_rr[i] = lp_rr;
                if i >= cross_delay {
                    let tc = (i - cross_delay) as f32 / sr;
                    let c_env = (-tc * 5.0).exp() * (1.0 - (-tc * 70.0).exp()) * 0.58;
                    let nrl = next_noise(&mut seed_rl) * c_env;
                    let nlr = next_noise(&mut seed_lr) * c_env;
                    lp_rl += (nrl - lp_rl) * 0.28;
                    lp_lr += (nlr - lp_lr) * 0.28;
                    ir_rl[i] = lp_rl;
                    ir_lr[i] = lp_lr;
                }
            }
            ir_ll[0] += 0.35;
            ir_rr[0] += 0.35;
        }
        // 2: StudioPlate — dense bright true-stereo EMT plate (1.10s tail, 4ms plate transit)
        2 => {
            has_cross = true;
            let cross_delay = ((sr * 0.004) as usize).min(len / 8);
            let mut lp_rl = 0.0f32;
            let mut lp_lr = 0.0f32;
            for i in 0..len {
                let t = i as f32 / sr;
                let env = (-t * 5.8).exp();
                ir_ll[i] = next_noise(&mut seed_ll) * env * 0.7;
                ir_rr[i] = next_noise(&mut seed_rr) * env * 0.7;
                if i >= cross_delay {
                    let tc = (i - cross_delay) as f32 / sr;
                    let c_env = (-tc * 5.8).exp() * 0.52;
                    let nrl = next_noise(&mut seed_rl) * c_env;
                    let nlr = next_noise(&mut seed_lr) * c_env;
                    lp_rl += (nrl - lp_rl) * 0.65;
                    lp_lr += (nlr - lp_lr) * 0.65;
                    ir_rl[i] = lp_rl;
                    ir_lr[i] = lp_lr;
                }
            }
        }
        // 3: SpringTank — dispersive chirped spring tank with mechanical cross-coupling
        3 => {
            has_cross = true;
            let cross_delay = ((sr * 0.005) as usize).min(len / 8);
            for i in 0..len {
                let t = i as f32 / sr;
                let env = (-t * 7.2).exp();
                let chirp = (2.0 * PI * (420.0 * t + 1400.0 * t * t)).sin();
                ir_ll[i] = (chirp * 0.45 + next_noise(&mut seed_ll) * 0.35) * env;
                ir_rr[i] = ((2.0 * PI * (435.0 * t + 1350.0 * t * t)).sin() * 0.45
                    + next_noise(&mut seed_rr) * 0.35)
                    * env;
                if i >= cross_delay {
                    let tc = (i - cross_delay) as f32 / sr;
                    let c_env = (-tc * 7.5).exp() * 0.40;
                    let c_rl = (2.0 * PI * (448.0 * tc + 1310.0 * tc * tc)).sin();
                    let c_lr = (2.0 * PI * (412.0 * tc + 1460.0 * tc * tc)).sin();
                    ir_rl[i] = (c_rl * 0.40 + next_noise(&mut seed_rl) * 0.35) * c_env;
                    ir_lr[i] = (c_lr * 0.40 + next_noise(&mut seed_lr) * 0.35) * c_env;
                }
            }
        }
        // 4: GuitarCab4x12 — resonant woody cone & cabinet modes (120Hz, 420Hz, 1.8kHz, 3.6kHz)
        4 => {
            for i in 0..len {
                let t = i as f32 / sr;
                let body = 0.55 * (-t * 90.0).exp() * (2.0 * PI * 125.0 * t).sin()
                    + 0.35 * (-t * 140.0).exp() * (2.0 * PI * 430.0 * t).sin()
                    + 0.40 * (-t * 260.0).exp() * (2.0 * PI * 1_850.0 * t).sin()
                    + 0.25 * (-t * 420.0).exp() * (2.0 * PI * 3_550.0 * t).sin();
                let air = next_noise(&mut seed_ll) * (-t * 300.0).exp() * 0.12;
                ir_ll[i] = body + air;
                ir_rr[i] = body + next_noise(&mut seed_rr) * (-t * 300.0).exp() * 0.12;
            }
            ir_ll[0] += 0.2;
            ir_rr[0] += 0.2;
        }
        _ => {
            ir_ll[0] = 1.0;
            ir_rr[0] = 1.0;
        }
    }

    // The longer responses run out of room while still ringing at -30 to -40 dB:
    // close them with a fade so the tail does not stop dead.
    let fade = len / 3;
    for i in 0..fade {
        let gain = 0.5 - 0.5 * (PI * i as f32 / fade as f32).cos();
        ir_ll[len - 1 - i] *= gain;
        ir_rr[len - 1 - i] *= gain;
        if has_cross {
            ir_rl[len - 1 - i] *= gain;
            ir_lr[len - 1 - i] *= gain;
        }
    }

    // Normalize total stereo IR energy to ~unity RMS
    let mut energy = 0.0f32;
    for i in 0..len {
        let direct = ir_ll[i] * ir_ll[i] + ir_rr[i] * ir_rr[i];
        let cross = if has_cross {
            ir_rl[i] * ir_rl[i] + ir_lr[i] * ir_lr[i]
        } else {
            0.0
        };
        energy += 0.5 * (direct + cross);
    }
    let scale = 0.85 / energy.sqrt().max(1e-4);
    for sample in ir_ll.iter_mut().chain(&mut ir_rr) {
        *sample *= scale;
    }
    if has_cross {
        for sample in ir_rl.iter_mut().chain(&mut ir_lr) {
            *sample *= scale;
        }
        ([ir_ll, ir_rr], Some([ir_rl, ir_lr]))
    } else {
        ([ir_ll, ir_rr], None)
    }
}

pub struct Convolver {
    sample_rate: f32,
    preset: u32,
    high_cut_hz: f32,
    width: f32,
    gain_db: f32,
    mix: f32,
    /// Smoothed `[mix, gain, width]`.
    current: [f32; 3],
    high_cut: f32,

    fft: Fft,
    /// Index 0 holds the user response, 1..=4 the built-in ones.
    responses: Vec<Response>,
    /// The response being heard; `preset` may be ahead of it during a fade.
    active: usize,
    fade: usize,

    /// Input history, newest block last: two blocks plus room to append into.
    input: [[f32; BLOCK_SIZE * 2]; 2],
    history: Vec<Spectrum>,
    newest: usize,
    pending: Spectrum,
    accumulated: usize,
    block_out: [[f32; BLOCK_SIZE]; 2],
    overlap: [[f32; BLOCK_SIZE]; 2],
    position: usize,
    low_pass: [f32; 2],
    sleep: SleepGate,
}

impl Convolver {
    pub fn new(sample_rate: f32) -> Self {
        let sample_rate = sample_rate.max(8_000.0);
        let fft = Fft::new();
        let mut responses = vec![Response::empty()];
        for preset in 1..=PRESETS as u32 {
            let ([ll, rr], cross) = builtin_response(preset, sample_rate);
            let mut response = Response::empty();
            if let Some([rl, lr]) = cross {
                response.load_true_stereo(&fft, &ll, &rr, &rl, &lr);
            } else {
                response.load(&fft, &ll, &rr);
            }
            responses.push(response);
        }
        let mut node = Self {
            sample_rate,
            preset: 1,
            high_cut_hz: 16_000.0,
            width: 1.0,
            gain_db: 0.0,
            mix: 0.45,
            current: [0.45, 1.0, 1.0],
            high_cut: 0.0,
            fft,
            responses,
            active: 1,
            fade: SWAP_FADE,
            input: [[0.0; BLOCK_SIZE * 2]; 2],
            history: vec![Spectrum::ZERO; MAX_PARTITIONS],
            newest: 0,
            pending: Spectrum::ZERO,
            accumulated: 0,
            block_out: [[0.0; BLOCK_SIZE]; 2],
            overlap: [[0.0; BLOCK_SIZE]; 2],
            position: 0,
            low_pass: [0.0; 2],
            sleep: SleepGate::new(),
        };
        node.update_high_cut();
        node
    }

    fn update_high_cut(&mut self) {
        self.high_cut =
            (1.0 - (-2.0 * PI * self.high_cut_hz / self.sample_rate).exp()).clamp(0.02, 1.0);
    }

    /// Install a user response. Runs in the host's resource delivery, not `process`.
    /// Rejects IRs longer than [`MAX_IR_FRAMES`] unless `allow_crop` is explicitly set.
    pub fn load_stereo_interleaved(&mut self, data: &[f32]) -> bool {
        self.load_stereo_interleaved_with_crop(data, false)
    }

    /// Install a user response with explicit control over truncation past [`MAX_IR_FRAMES`].
    pub fn load_stereo_interleaved_with_crop(&mut self, data: &[f32], allow_crop: bool) -> bool {
        if data.len() < 2 || !data.len().is_multiple_of(2) {
            return false;
        }
        let total_frames = data.len() / 2;
        if total_frames > MAX_IR_FRAMES && !allow_crop {
            return false;
        }
        let finite = |value: f32| if value.is_finite() { value } else { 0.0 };
        let (mut left, mut right): (Vec<f32>, Vec<f32>) = data
            .as_chunks::<2>()
            .0
            .iter()
            .take(MAX_IR_FRAMES)
            .map(|pair| (finite(pair[0]), finite(pair[1])))
            .unzip();
        let energy: f32 = left
            .iter()
            .zip(&right)
            .map(|(l, r)| 0.5 * (l * l + r * r))
            .sum();
        // Gentle energy normalization if user IR is hot
        if energy > 4.0 {
            let gain = 1.0 / energy.sqrt();
            for sample in left.iter_mut().chain(&mut right) {
                *sample *= gain;
            }
        }
        self.responses[0].load(&self.fft, &left, &right);
        self.preset = 0;
        self.active = 0;
        self.clear_signal();
        true
    }

    /// Install a 4-channel true-stereo user response packed as `[LL, LR, RL, RR, ...]`.
    /// Runs in the host's resource delivery, not `process`.
    /// Rejects IRs longer than [`MAX_IR_FRAMES`] unless `allow_crop` is explicitly set.
    pub fn load_true_stereo_interleaved(&mut self, data: &[f32]) -> bool {
        self.load_true_stereo_interleaved_with_crop(data, false)
    }

    /// Install a 4-channel true-stereo user response with explicit truncation control.
    pub fn load_true_stereo_interleaved_with_crop(
        &mut self,
        data: &[f32],
        allow_crop: bool,
    ) -> bool {
        if data.len() < 4 || !data.len().is_multiple_of(4) {
            return false;
        }
        let total_frames = data.len() / 4;
        if total_frames > MAX_IR_FRAMES && !allow_crop {
            return false;
        }
        let finite = |value: f32| if value.is_finite() { value } else { 0.0 };
        let frames = total_frames.min(MAX_IR_FRAMES);
        let mut ll = Vec::with_capacity(frames);
        let mut lr = Vec::with_capacity(frames);
        let mut rl = Vec::with_capacity(frames);
        let mut rr = Vec::with_capacity(frames);
        let mut energy = 0.0f32;
        for quad in data.as_chunks::<4>().0.iter().take(frames) {
            let (a, b, c, d) = (
                finite(quad[0]),
                finite(quad[1]),
                finite(quad[2]),
                finite(quad[3]),
            );
            ll.push(a);
            lr.push(b);
            rl.push(c);
            rr.push(d);
            energy += 0.5 * (a * a + b * b + c * c + d * d);
        }
        if energy > 4.0 {
            let gain = 1.0 / energy.sqrt();
            for sample in ll.iter_mut().chain(&mut lr).chain(&mut rl).chain(&mut rr) {
                *sample *= gain;
            }
        }
        self.responses[0].load_true_stereo(&self.fft, &ll, &rr, &rl, &lr);
        self.preset = 0;
        self.active = 0;
        self.clear_signal();
        true
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_PRESET => self.preset = value.round().clamp(0.0, PRESETS as f32) as u32,
            PARAM_HIGH_CUT_HZ => {
                self.high_cut_hz = value.clamp(800.0, 20_000.0);
                self.update_high_cut();
            }
            PARAM_WIDTH => self.width = value.clamp(0.0, 2.0),
            PARAM_GAIN_DB => self.gain_db = value.clamp(-24.0, 12.0),
            PARAM_MIX => self.mix = value.clamp(0.0, 1.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_PRESET => self.preset as f32,
            PARAM_HIGH_CUT_HZ => self.high_cut_hz,
            PARAM_WIDTH => self.width,
            PARAM_GAIN_DB => self.gain_db,
            PARAM_MIX => self.mix,
            _ => return None,
        })
    }

    fn targets(&self) -> [f32; 3] {
        [self.mix, 10.0_f32.powf(self.gain_db / 20.0), self.width]
    }

    fn wanted(&self) -> usize {
        // Custom with nothing loaded keeps whatever was playing.
        // Silent and cross-only kernels are valid, even without an FFT tail.
        if self.preset == 0 && self.responses[0].frames == 0 {
            self.active
        } else {
            self.preset as usize
        }
    }

    fn clear_signal(&mut self) {
        self.input = [[0.0; BLOCK_SIZE * 2]; 2];
        self.history.fill(Spectrum::ZERO);
        self.pending = Spectrum::ZERO;
        self.accumulated = 0;
        self.block_out = [[0.0; BLOCK_SIZE]; 2];
        self.overlap = [[0.0; BLOCK_SIZE]; 2];
        self.position = 0;
        self.low_pass = [0.0; 2];
        self.sleep.reset();
    }

    pub fn reset(&mut self) {
        self.clear_signal();
        self.active = self.wanted();
        self.fade = SWAP_FADE;
        self.current = self.targets();
    }

    pub fn latency_samples(&self) -> usize {
        0
    }

    pub fn tail_samples(&self) -> u32 {
        self.responses[self.active].samples() as u32
    }

    /// Exact retained frame count of the currently active impulse response.
    pub fn active_ir_frames(&self) -> usize {
        self.responses[self.active].frames
    }

    #[inline]
    fn head_convolve(
        input: &[f32; BLOCK_SIZE * 2],
        head: &[f32; BLOCK_SIZE],
        start: usize,
        wet: &mut [f32],
    ) {
        let frames = wet.len();
        for (group, taps) in head.as_chunks::<4>().0.iter().enumerate() {
            let newest = start - group * 4;
            let x0 = &input[newest..newest + frames];
            let x1 = &input[newest - 1..newest - 1 + frames];
            let x2 = &input[newest - 2..newest - 2 + frames];
            let x3 = &input[newest - 3..newest - 3 + frames];
            let t0 = Simd4::splat(taps[0]);
            let t1 = Simd4::splat(taps[1]);
            let t2 = Simd4::splat(taps[2]);
            let t3 = Simd4::splat(taps[3]);
            let (wet_chunks, wet_rem) = wet.as_chunks_mut::<4>();
            for (ci, dst) in wet_chunks.iter_mut().enumerate() {
                let off = ci * 4;
                let acc = Simd4::load(dst);
                let s0 = t0.mul_add(Simd4::load_slice(&x0[off..]), acc);
                let s1 = t1.mul_add(Simd4::load_slice(&x1[off..]), s0);
                let s2 = t2.mul_add(Simd4::load_slice(&x2[off..]), s1);
                t3.mul_add(Simd4::load_slice(&x3[off..]), s2).store(dst);
            }
            let base = wet_chunks.len() * 4;
            for (ri, dst) in wet_rem.iter_mut().enumerate() {
                let i = base + ri;
                *dst += taps[0] * x0[i] + taps[1] * x1[i] + taps[2] * x2[i] + taps[3] * x3[i];
            }
        }
    }

    /// Direct convolution with the head (and optional true-stereo cross-head),
    /// for `frames` inputs already in `input`.
    fn head(&self, channel: usize, wet: &mut [f32]) {
        let start = BLOCK_SIZE + self.position;
        let response = &self.responses[self.active];
        Self::head_convolve(&self.input[channel], &response.head[channel], start, wet);
        if let Some(cross_head) = &response.cross_head {
            Self::head_convolve(&self.input[1 - channel], &cross_head[channel], start, wet);
        }
    }

    /// Bring `pending` up to `count` of the partitions that only need past blocks.
    fn accumulate_until(&mut self, count: usize) {
        let response = &self.responses[self.active];
        let tail = &response.tail;
        let cross_tail = &response.cross_tail;
        // Partition 1 needs the block still being filled; it waits for the boundary.
        let available = tail.len().saturating_sub(1);
        while self.accumulated < count.min(available) {
            let age = self.accumulated;
            let slot = (self.newest + MAX_PARTITIONS - age) % MAX_PARTITIONS;
            self.pending.accumulate(&self.history[slot], &tail[age + 1]);
            if let Some(cross) = cross_tail.get(age + 1) {
                self.pending.accumulate_cross(&self.history[slot], cross);
            }
            self.accumulated += 1;
        }
    }

    fn finish_block(&mut self) {
        self.accumulate_until(MAX_PARTITIONS);
        self.newest = (self.newest + 1) % MAX_PARTITIONS;
        let [left, right] = &self.input;
        self.history[self.newest].analyse(
            &self.fft,
            [&left[BLOCK_SIZE..], &right[BLOCK_SIZE..]],
            1.0,
        );
        let response = &self.responses[self.active];
        if let Some(first) = response.tail.first() {
            self.pending.accumulate(&self.history[self.newest], first);
        }
        if let Some(first_cross) = response.cross_tail.first() {
            self.pending
                .accumulate_cross(&self.history[self.newest], first_cross);
        }
        let mut re = [0.0; FFT_SIZE];
        let mut im = [0.0; FFT_SIZE];
        self.pending.synthesise(&self.fft, &mut re, &mut im);
        for (channel, block) in [&re, &im].into_iter().enumerate() {
            for k in 0..BLOCK_SIZE {
                self.block_out[channel][k] = block[k] + self.overlap[channel][k];
                self.overlap[channel][k] = block[k + BLOCK_SIZE];
            }
        }
        self.pending = Spectrum::ZERO;
        self.accumulated = 0;
        self.position = 0;
        for channel in &mut self.input {
            channel.copy_within(BLOCK_SIZE.., 0);
        }
    }

    /// Change response once the wet path has ducked, keeping the input history so
    /// the new room answers what is already playing.
    fn follow_preset(&mut self) {
        let wanted = self.wanted();
        if wanted != self.active && self.fade == 0 {
            self.active = wanted;
            self.pending = Spectrum::ZERO;
            self.accumulated = 0;
            self.block_out = [[0.0; BLOCK_SIZE]; 2];
            self.overlap = [[0.0; BLOCK_SIZE]; 2];
        }
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let frames = input[0]
            .len()
            .min(input[1].len())
            .min(output[0].len())
            .min(output[1].len());
        let [out_l, out_r] = output;
        if self.sleep.skip(block_peak(input)) {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            self.active = self.wanted();
            self.fade = SWAP_FADE;
            self.current = self.targets();
            return;
        }

        let targets = self.targets();
        let mut activity = 0.0f32;
        let mut start = 0;
        while start < frames {
            // A new request can arrive at exactly zero gain after a previous
            // transition. Resolve it before bounding the next nonempty run.
            if self.fade == 0 {
                self.follow_preset();
            }
            let ducking = self.wanted() != self.active;
            let mut run = (frames - start).min(CHUNK).min(BLOCK_SIZE - self.position);
            if ducking {
                // Commit at the exact zero-gain sample irrespective of where
                // the host callback or a direct-head chunk happens to end.
                run = run.min(self.fade);
            }
            let at = BLOCK_SIZE + self.position;
            let mut wet = [[0.0f32; CHUNK]; 2];
            for (in_ch, dst_ch) in input.iter().zip(self.input.iter_mut()) {
                for (src, dst) in in_ch[start..start + run]
                    .iter()
                    .zip(&mut dst_ch[at..at + run])
                {
                    *dst = if src.is_finite() { *src } else { 0.0 };
                }
            }
            for (channel, wet_ch) in wet.iter_mut().enumerate() {
                let tail = &self.block_out[channel][self.position..self.position + run];
                wet_ch[..run].copy_from_slice(tail);
                self.head(channel, &mut wet_ch[..run]);
            }
            activity = activity.max(block_peak([&wet[0][..run], &wet[1][..run]]));

            for i in 0..run {
                for (current, target) in self.current.iter_mut().zip(targets) {
                    *current += (target - *current) * 0.004;
                }
                self.fade = if ducking {
                    self.fade - 1
                } else {
                    (self.fade + 1).min(SWAP_FADE)
                };
                let [mix, gain, width] = self.current;
                let gain = gain * (self.fade as f32 / SWAP_FADE as f32);
                for (wet_ch, lp) in wet.iter().zip(self.low_pass.iter_mut()) {
                    let rest = wet_ch[i] * gain - *lp;
                    *lp += rest * self.high_cut;
                }
                let mid = 0.5 * (self.low_pass[0] + self.low_pass[1]);
                let side = 0.5 * (self.low_pass[0] - self.low_pass[1]) * width;
                let dry = 1.0 - mix;
                out_l[start + i] = self.input[0][at + i] * dry + (mid + side) * mix;
                out_r[start + i] = self.input[1][at + i] * dry + (mid - side) * mix;
            }

            self.position += run;
            start += run;
            self.follow_preset();
            if self.position == BLOCK_SIZE {
                self.finish_block();
            } else {
                // Round up so every partition is done before the block closes.
                let due = self.responses[self.active].partitions * self.position;
                self.accumulate_until(due.div_ceil(BLOCK_SIZE));
            }
        }
        self.low_pass = self.low_pass.map(flush_denormal);
        let memory = self.responses[self.active].samples() + BLOCK_SIZE;
        if self.sleep.settle(activity, frames, memory) {
            self.low_pass = [0.0; 2];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 8) as f32 / 8_388_608.0 - 1.0
    }

    #[test]
    fn custom_recall_uses_loaded_frames_including_silent_or_cross_only_heads() {
        let mut node = Convolver::new(48_000.);
        let mut l = [0.; 1024];
        let mut r = [0.; 1024];
        let left = [0.5; 1024];
        let right = [0.25; 1024];
        node.set_parameter(PARAM_MIX, 1.);
        node.set_parameter(PARAM_PRESET, 0.);
        node.reset();
        assert_eq!(node.active, 1, "no file yet");
        for (ir, expected) in [
            (&[0., 1.][..], [0., 0.25]),
            (&[0., 1., 0., 0.][..], [0., 0.5]),
            (&[0., 0., 1., 0.][..], [0.25, 0.]),
            (&[0., 0.][..], [0., 0.]),
        ] {
            if ir.len() == 2 {
                assert!(node.load_stereo_interleaved(ir));
            } else {
                assert!(node.load_true_stereo_interleaved(ir));
            }
            node.set_parameter(PARAM_PRESET, 4.);
            node.reset();
            assert_eq!(node.active, 4);
            node.set_parameter(PARAM_PRESET, 0.);
            node.process_planar([&left, &right], [&mut l, &mut r]);
            assert_eq!(node.active_ir_frames(), 1);
            assert!((l[1023] - expected[0]).abs() < 1e-5);
            assert!((r[1023] - expected[1]).abs() < 1e-5);
        }
    }

    #[test]
    fn preset_duck_timing_is_independent_of_callback_size() {
        let render = |block: usize| {
            let mut node = Convolver::new(48_000.);
            node.set_parameter(PARAM_MIX, 1.);
            assert!(node.load_stereo_interleaved(&[1., 1.]));
            node.set_parameter(PARAM_PRESET, 4.);
            node.reset();
            let input = [0.5; 1024];
            let mut out = [0.; 1024];
            let mut right = [0.; 1024];
            node.process_planar([&input[..512]; 2], [&mut out[..512], &mut right[..512]]);
            node.set_parameter(PARAM_PRESET, 0.);
            for pos in (512..1024).step_by(block) {
                let end = (pos + block).min(1024);
                node.process_planar(
                    [&input[pos..end]; 2],
                    [&mut out[pos..end], &mut right[pos..end]],
                );
            }
            out
        };
        let fixed = render(128);
        for block in [1, 17, 127, 257] {
            let other = render(block);
            let peak = fixed
                .iter()
                .zip(other)
                .map(|(a, b)| (a - b).abs())
                .fold(0f32, f32::max);
            // Single-frame runs and vectorized FIR chunks can round differently.
            assert!(peak < 1e-5, "block {block} difference {peak}");
        }
    }

    #[test]
    fn request_on_the_last_duck_sample_starts_the_latest_response() {
        let mut node = Convolver::new(48_000.);
        let mut l = [0.; SWAP_FADE];
        let mut r = l;
        let input = [0.5; SWAP_FADE];
        node.set_parameter(PARAM_PRESET, 4.);
        node.process_planar([&input[..SWAP_FADE - 1]; 2], [&mut l, &mut r]);
        assert_eq!(node.active, 1);
        node.process_planar([&input[..1]; 2], [&mut l, &mut r]);
        assert_eq!(node.active, 4);
        assert_eq!(node.fade, 0);
        node.set_parameter(PARAM_PRESET, 3.);
        node.process_planar([&input[..1]; 2], [&mut l, &mut r]);
        assert_eq!(node.active, 3);
        assert_eq!(node.fade, 1);
    }

    #[test]
    fn matches_direct_convolution_without_latency_at_any_block_size() {
        let mut seed = 7;
        let frames = 1_500;
        let ir: Vec<f32> = (0..frames * 2)
            .map(|i| 0.02 * noise(&mut seed) * (-(i as f32) / 900.0).exp())
            .collect();
        let dry: Vec<Vec<f32>> = (0..2)
            .map(|_| (0..4_000).map(|_| 0.5 * noise(&mut seed)).collect())
            .collect();
        for block in [37, 128, 512] {
            let mut node = Convolver::new(48_000.0);
            assert!(node.load_stereo_interleaved(&ir));
            node.set_parameter(PARAM_MIX, 1.0);
            node.set_parameter(PARAM_HIGH_CUT_HZ, 20_000.0);
            node.high_cut = 1.0;
            node.reset();
            let mut out = [vec![0.0; 4_000], vec![0.0; 4_000]];
            let mut at = 0;
            while at < 4_000 {
                let end = (at + block).min(4_000);
                let [left, right] = &mut out;
                node.process_planar(
                    [&dry[0][at..end], &dry[1][at..end]],
                    [&mut left[at..end], &mut right[at..end]],
                );
                at = end;
            }
            for channel in 0..2 {
                for n in (0..4_000).step_by(61) {
                    let expected: f32 = (0..frames.min(n + 1))
                        .map(|k| ir[k * 2 + channel] * dry[channel][n - k])
                        .sum();
                    assert!(
                        (out[channel][n] - expected).abs() < 2e-4,
                        "block {block} channel {channel} sample {n}: {} against {expected}",
                        out[channel][n]
                    );
                }
            }
        }
    }

    #[test]
    fn preset_changes_stay_smooth_and_the_tail_falls_asleep() {
        let mut node = Convolver::new(48_000.0);
        node.set_parameter(PARAM_MIX, 1.0);
        node.reset();
        let (mut left, mut right) = ([0.0; 128], [0.0; 128]);
        let mut previous = 0.0f32;
        let mut steps = [0.0f32; 2];
        for block in 0..400 {
            if block == 200 {
                assert!(node.set_parameter(PARAM_PRESET, 4.0));
            }
            let dry: [f32; 128] =
                std::array::from_fn(|i| 0.4 * ((block * 128 + i) as f32 * 0.02).sin());
            node.process_planar([&dry, &dry], [&mut left, &mut right]);
            for &sample in &left {
                let step = (sample - previous).abs();
                previous = sample;
                if block > 150 {
                    let slot = usize::from((200..210).contains(&block));
                    steps[slot] = steps[slot].max(step);
                }
            }
        }
        assert!(
            steps[1] < 2.0 * steps[0],
            "click of {} over {}",
            steps[1],
            steps[0]
        );

        let silence = [0.0; 128];
        for _ in 0..200 {
            node.process_planar([&silence, &silence], [&mut left, &mut right]);
        }
        assert_eq!(left, silence);
        assert!(node.sleep.skip(0.0));
    }

    #[test]
    fn true_stereo_cross_feeds_left_impulse_into_right_channel_and_matches_direct() {
        // 1) Built-in ConcertHall must bloom a hard-left impulse into the right channel.
        let mut hall = Convolver::new(48_000.0);
        hall.set_parameter(PARAM_PRESET, 1.0);
        hall.set_parameter(PARAM_MIX, 1.0);
        hall.reset();
        let mut dry_l = vec![0.0f32; 4_096];
        let dry_r = vec![0.0f32; 4_096];
        dry_l[0] = 1.0;
        let mut out_l = vec![0.0f32; 4_096];
        let mut out_r = vec![0.0f32; 4_096];
        hall.process_planar([&dry_l, &dry_r], [&mut out_l, &mut out_r]);
        let energy_l: f32 = out_l.iter().map(|v| v * v).sum();
        let energy_r: f32 = out_r.iter().map(|v| v * v).sum();
        assert!(
            energy_l > 0.1,
            "expected direct left hall energy, got {energy_l}"
        );
        assert!(
            energy_r > 0.01 * energy_l,
            "expected true-stereo cross-feed into right channel, got {energy_r} vs {energy_l}"
        );

        // 2) Custom 4-channel true-stereo IR [LL, LR, RL, RR] matches exact direct convolution.
        let mut seed = 19;
        let frames = 700;
        let ir4: Vec<f32> = (0..frames * 4)
            .map(|i| 0.015 * noise(&mut seed) * (-(i as f32) / 1_200.0).exp())
            .collect();
        let in_l: Vec<f32> = (0..1_600).map(|_| 0.4 * noise(&mut seed)).collect();
        let in_r: Vec<f32> = (0..1_600).map(|_| 0.4 * noise(&mut seed)).collect();
        let mut node = Convolver::new(48_000.0);
        assert!(node.load_true_stereo_interleaved(&ir4));
        node.set_parameter(PARAM_MIX, 1.0);
        node.set_parameter(PARAM_HIGH_CUT_HZ, 20_000.0);
        node.high_cut = 1.0;
        node.reset();
        let mut y_l = vec![0.0; 1_600];
        let mut y_r = vec![0.0; 1_600];
        for start in (0..1_600).step_by(97) {
            let end = (start + 97).min(1_600);
            node.process_planar(
                [&in_l[start..end], &in_r[start..end]],
                [&mut y_l[start..end], &mut y_r[start..end]],
            );
        }
        for n in (0..1_600).step_by(53) {
            let mut exp_l = 0.0f32;
            let mut exp_r = 0.0f32;
            for k in 0..frames.min(n + 1) {
                let (ll, lr, rl, rr) = (ir4[k * 4], ir4[k * 4 + 1], ir4[k * 4 + 2], ir4[k * 4 + 3]);
                exp_l += ll * in_l[n - k] + rl * in_r[n - k];
                exp_r += lr * in_l[n - k] + rr * in_r[n - k];
            }
            assert!(
                (y_l[n] - exp_l).abs() < 2e-4 && (y_r[n] - exp_r).abs() < 2e-4,
                "sample {n}: got ({}, {}), expected ({exp_l}, {exp_r})",
                y_l[n],
                y_r[n]
            );
        }
    }

    #[test]
    fn oversized_ir_is_rejected_by_default_without_corrupting_existing_ir() {
        let mut node = Convolver::new(48_000.0);
        // Install a valid 16-frame custom impulse with a known reflection at tap 4.
        let mut valid_ir = vec![0.0_f32; 16 * 2];
        valid_ir[4 * 2] = 0.75;
        valid_ir[4 * 2 + 1] = 0.75;
        assert!(node.load_stereo_interleaved(&valid_ir));
        assert_eq!(node.active_ir_frames(), 16);

        // An IR of MAX_IR_FRAMES + 1 frames with energy at frame MAX_IR_FRAMES must fail by default.
        let mut oversized = vec![0.0_f32; (MAX_IR_FRAMES + 1) * 2];
        oversized[MAX_IR_FRAMES * 2] = 0.9;
        oversized[MAX_IR_FRAMES * 2 + 1] = 0.9;
        assert!(
            !node.load_stereo_interleaved(&oversized),
            "oversized IR must be rejected by default rather than silently dropping frame {MAX_IR_FRAMES}"
        );
        assert_eq!(
            node.active_ir_frames(),
            16,
            "rejected oversized IR must preserve prior IR untouched"
        );

        // Verify prior 16-frame IR still convolves cleanly at tap 4.
        node.set_parameter(PARAM_MIX, 1.0);
        node.set_parameter(PARAM_HIGH_CUT_HZ, 20_000.0);
        node.high_cut = 1.0;
        node.reset();
        let mut dry = vec![0.0_f32; 32];
        dry[0] = 1.0;
        let mut out_l = vec![0.0_f32; 32];
        let mut out_r = vec![0.0_f32; 32];
        node.process_planar([&dry, &dry], [&mut out_l, &mut out_r]);
        assert!(
            (out_l[4] - 0.75).abs() < 1e-4,
            "prior IR was corrupted after rejected upload: tap 4 = {}",
            out_l[4]
        );

        // Explicit crop succeeds and retains MAX_IR_FRAMES.
        assert!(node.load_stereo_interleaved_with_crop(&oversized, true));
        assert_eq!(node.active_ir_frames(), MAX_IR_FRAMES);

        // Exact boundary MAX_IR_FRAMES succeeds without crop flag.
        let exact = vec![0.0_f32; MAX_IR_FRAMES * 2];
        assert!(node.load_stereo_interleaved(&exact));
        assert_eq!(node.active_ir_frames(), MAX_IR_FRAMES);
    }
}
