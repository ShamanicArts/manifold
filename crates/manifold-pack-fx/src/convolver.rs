//! Zero-latency stereo impulse-response convolver.
//!
//! The first 256 taps run as a direct FIR, the rest as 256-sample FFT partitions
//! (up to 64 in total, ~340 ms at 48 kHz). A partition only needs input that has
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

use crate::tail::{SleepGate, block_peak};

pub const PARAM_PRESET: u32 = 0; // 0=Custom, 1=ConcertHall, 2=StudioPlate, 3=SpringTank, 4=GuitarCab4x12
pub const PARAM_HIGH_CUT_HZ: u32 = 1;
pub const PARAM_WIDTH: u32 = 2;
pub const PARAM_GAIN_DB: u32 = 3;
pub const PARAM_MIX: u32 = 4;

const BLOCK_SIZE: usize = 256;
const FFT_SIZE: usize = BLOCK_SIZE * 2;
const BINS: usize = BLOCK_SIZE + 1;
const MAX_PARTITIONS: usize = 64;
const PRESETS: usize = 4;
/// Longest run convolved in one go, so inputs and taps stay in cache.
const CHUNK: usize = 32;
/// Samples the wet path takes to duck out and back around an IR change.
const SWAP_FADE: f32 = 240.0;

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

    fn accumulate(&mut self, input: &Self, response: &Self) {
        for channel in 0..2 {
            let (xr, xi) = (&input.re[channel], &input.im[channel]);
            let (hr, hi) = (&response.re[channel], &response.im[channel]);
            let (yr, yi) = (&mut self.re[channel], &mut self.im[channel]);
            for k in 0..BINS {
                yr[k] += xr[k] * hr[k] - xi[k] * hi[k];
                yi[k] += xr[k] * hi[k] + xi[k] * hr[k];
            }
        }
    }
}

/// An impulse response ready to convolve with.
struct Response {
    head: [[f32; BLOCK_SIZE]; 2],
    tail: Vec<Spectrum>,
    partitions: usize,
}

impl Response {
    fn empty() -> Self {
        Self {
            head: [[0.0; BLOCK_SIZE]; 2],
            tail: Vec::new(),
            partitions: 1,
        }
    }

    fn load(&mut self, fft: &Fft, left: &[f32], right: &[f32]) {
        let frames = left.len().min(right.len()).min(BLOCK_SIZE * MAX_PARTITIONS);
        self.partitions = frames.div_ceil(BLOCK_SIZE).max(1);
        self.head = [[0.0; BLOCK_SIZE]; 2];
        let first = frames.min(BLOCK_SIZE);
        self.head[0][..first].copy_from_slice(&left[..first]);
        self.head[1][..first].copy_from_slice(&right[..first]);
        self.tail.clear();
        self.tail.resize(self.partitions - 1, Spectrum::ZERO);
        // The inverse transform is unscaled, so its 1/N lives here.
        let scale = 1.0 / FFT_SIZE as f32;
        for (p, spectrum) in self.tail.iter_mut().enumerate() {
            let start = (p + 1) * BLOCK_SIZE;
            let end = (start + BLOCK_SIZE).min(frames);
            spectrum.analyse(fft, [&left[start..end], &right[start..end]], scale);
        }
    }

    fn samples(&self) -> usize {
        self.partitions * BLOCK_SIZE
    }
}

/// Author one built-in impulse response.
fn builtin_response(preset: u32, sample_rate: f32) -> [Vec<f32>; 2] {
    let sr = sample_rate;
    let len = match preset {
        4 => ((sr * 0.045) as usize).clamp(256, 4096), // 45ms tight 4x12 guitar cab
        _ => ((sr * 0.32) as usize).clamp(1024, BLOCK_SIZE * MAX_PARTITIONS),
    };
    let mut ir_l = vec![0.0f32; len];
    let mut ir_r = vec![0.0f32; len];
    let mut seed_l = 0x1357_9BDFu32;
    let mut seed_r = 0x2468_ACE1u32;
    let next_noise = |seed: &mut u32| -> f32 {
        let mut x = *seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        *seed = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    };

    match preset {
        // 1: ConcertHall — warm diffuse stereo hall
        1 => {
            let mut lp_l = 0.0f32;
            let mut lp_r = 0.0f32;
            for i in 0..len {
                let t = i as f32 / sr;
                let env = (-t * 14.0).exp() * (1.0 - (-t * 120.0).exp());
                let nl = next_noise(&mut seed_l) * env;
                let nr = next_noise(&mut seed_r) * env;
                lp_l += (nl - lp_l) * 0.35;
                lp_r += (nr - lp_r) * 0.35;
                ir_l[i] = lp_l;
                ir_r[i] = lp_r;
            }
            ir_l[0] += 0.35;
            ir_r[0] += 0.35;
        }
        // 2: StudioPlate — dense bright plate
        2 => {
            for i in 0..len {
                let t = i as f32 / sr;
                let env = (-t * 11.0).exp();
                ir_l[i] = next_noise(&mut seed_l) * env * 0.7;
                ir_r[i] = next_noise(&mut seed_r) * env * 0.7;
            }
        }
        // 3: SpringTank — dispersive chirped spring resonance
        3 => {
            for i in 0..len {
                let t = i as f32 / sr;
                let env = (-t * 13.0).exp();
                let chirp = (2.0 * PI * (420.0 * t + 1400.0 * t * t)).sin();
                ir_l[i] = (chirp * 0.45 + next_noise(&mut seed_l) * 0.35) * env;
                ir_r[i] = ((2.0 * PI * (435.0 * t + 1350.0 * t * t)).sin() * 0.45
                    + next_noise(&mut seed_r) * 0.35)
                    * env;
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
                let air = next_noise(&mut seed_l) * (-t * 300.0).exp() * 0.12;
                ir_l[i] = body + air;
                ir_r[i] = body + next_noise(&mut seed_r) * (-t * 300.0).exp() * 0.12;
            }
            ir_l[0] += 0.2;
            ir_r[0] += 0.2;
        }
        _ => {
            ir_l[0] = 1.0;
            ir_r[0] = 1.0;
        }
    }

    // The longer responses run out of room while still ringing at -30 to -40 dB:
    // close them with a fade so the tail does not stop dead.
    let fade = len / 3;
    for i in 0..fade {
        let gain = 0.5 - 0.5 * (PI * i as f32 / fade as f32).cos();
        ir_l[len - 1 - i] *= gain;
        ir_r[len - 1 - i] *= gain;
    }

    // Normalize total IR energy to ~unity RMS
    let energy: f32 = ir_l
        .iter()
        .zip(&ir_r)
        .map(|(a, b)| 0.5 * (a * a + b * b))
        .sum::<f32>()
        .sqrt()
        .max(1e-4);
    let scale = 0.85 / energy;
    for sample in ir_l.iter_mut().chain(&mut ir_r) {
        *sample *= scale;
    }
    [ir_l, ir_r]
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
    fade: f32,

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
            let [left, right] = builtin_response(preset, sample_rate);
            let mut response = Response::empty();
            response.load(&fft, &left, &right);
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
            fade: 1.0,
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
    pub fn load_stereo_interleaved(&mut self, data: &[f32]) -> bool {
        if data.len() < 2 || !data.len().is_multiple_of(2) {
            return false;
        }
        let finite = |value: f32| if value.is_finite() { value } else { 0.0 };
        let (mut left, mut right): (Vec<f32>, Vec<f32>) = data
            .as_chunks::<2>()
            .0
            .iter()
            .take(BLOCK_SIZE * MAX_PARTITIONS)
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
        if self.preset == 0
            && self.responses[0].tail.is_empty()
            && self.responses[0].head[0] == [0.0; BLOCK_SIZE]
        {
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
        self.fade = 1.0;
        self.current = self.targets();
    }

    pub fn latency_samples(&self) -> usize {
        0
    }

    pub fn tail_samples(&self) -> u32 {
        self.responses[self.active].samples() as u32
    }

    /// Direct convolution with the head, for `frames` inputs already in `input`.
    fn head(&self, channel: usize, wet: &mut [f32]) {
        let start = BLOCK_SIZE + self.position;
        let input = &self.input[channel];
        for (group, taps) in self.responses[self.active].head[channel]
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
        {
            let newest = start - group * 4;
            let frames = wet.len();
            let x0 = &input[newest..newest + frames];
            let x1 = &input[newest - 1..newest - 1 + frames];
            let x2 = &input[newest - 2..newest - 2 + frames];
            let x3 = &input[newest - 3..newest - 3 + frames];
            for i in 0..frames {
                wet[i] += taps[0] * x0[i] + taps[1] * x1[i] + taps[2] * x2[i] + taps[3] * x3[i];
            }
        }
    }

    /// Bring `pending` up to `count` of the partitions that only need past blocks.
    fn accumulate_until(&mut self, count: usize) {
        let tail = &self.responses[self.active].tail;
        // Partition 1 needs the block still being filled; it waits for the boundary.
        let available = tail.len().saturating_sub(1);
        while self.accumulated < count.min(available) {
            let age = self.accumulated;
            let slot = (self.newest + MAX_PARTITIONS - age) % MAX_PARTITIONS;
            self.pending.accumulate(&self.history[slot], &tail[age + 1]);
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
        if let Some(first) = self.responses[self.active].tail.first() {
            self.pending.accumulate(&self.history[self.newest], first);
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
        if wanted != self.active && self.fade <= 0.0 {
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
            self.fade = 1.0;
            self.current = self.targets();
            return;
        }

        let targets = self.targets();
        let mut activity = 0.0f32;
        let mut start = 0;
        while start < frames {
            let run = (frames - start).min(CHUNK).min(BLOCK_SIZE - self.position);
            let at = BLOCK_SIZE + self.position;
            let mut wet = [[0.0f32; CHUNK]; 2];
            for channel in 0..2 {
                for i in 0..run {
                    let sample = input[channel][start + i];
                    self.input[channel][at + i] = if sample.is_finite() { sample } else { 0.0 };
                }
                let tail = &self.block_out[channel][self.position..self.position + run];
                wet[channel][..run].copy_from_slice(tail);
                self.head(channel, &mut wet[channel][..run]);
            }
            activity = activity.max(block_peak([&wet[0][..run], &wet[1][..run]]));

            let ducking = self.wanted() != self.active;
            let fade_step = if ducking {
                -1.0 / SWAP_FADE
            } else {
                1.0 / SWAP_FADE
            };
            for i in 0..run {
                for (current, target) in self.current.iter_mut().zip(targets) {
                    *current += (target - *current) * 0.004;
                }
                self.fade = (self.fade + fade_step).clamp(0.0, 1.0);
                let [mix, gain, width] = self.current;
                let gain = gain * self.fade;
                for channel in 0..2 {
                    let rest = wet[channel][i] * gain - self.low_pass[channel];
                    self.low_pass[channel] += rest * self.high_cut;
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
}
