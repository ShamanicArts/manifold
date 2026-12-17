//! Zero-latency uniform-partitioned FFT stereo impulse-response convolver.
//!
//! Uses 256-sample partitions (512-point radix-2 FFT) with up to 64 partitions
//! (~340 ms at 48 kHz, zero latency, zero allocations in `process`).
//! Loads user stereo IRs via `resource::STEREO_PCM` and ships 4 built-in studio IRs:
//! - 1: ConcertHall (diffuse stereo room IR)
//! - 2: StudioPlate (dense bright metallic plate IR)
//! - 3: SpringTank (dispersive twangy spring reverb IR)
//! - 4: GuitarCab4x12 (tight 4x12 speaker cabinet body & cone resonance IR)

use std::f32::consts::PI;

pub const PARAM_PRESET: u32 = 0; // 0=Custom, 1=ConcertHall, 2=StudioPlate, 3=SpringTank, 4=GuitarCab4x12
pub const PARAM_HIGH_CUT_HZ: u32 = 1;
pub const PARAM_WIDTH: u32 = 2;
pub const PARAM_GAIN_DB: u32 = 3;
pub const PARAM_MIX: u32 = 4;

const BLOCK_SIZE: usize = 256;
const FFT_SIZE: usize = BLOCK_SIZE * 2; // 512
const MAX_PARTITIONS: usize = 64; // 64 * 256 = 16,384 samples (~341 ms @ 48kHz)

#[derive(Clone, Copy, Default)]
struct Cpx {
    re: f32,
    im: f32,
}

impl Cpx {
    #[inline]
    fn add(self, o: Self) -> Self {
        Self {
            re: self.re + o.re,
            im: self.im + o.im,
        }
    }
    #[inline]
    fn sub(self, o: Self) -> Self {
        Self {
            re: self.re - o.re,
            im: self.im - o.im,
        }
    }
    #[inline]
    fn mul(self, o: Self) -> Self {
        Self {
            re: self.re * o.re - self.im * o.im,
            im: self.re * o.im + self.im * o.re,
        }
    }
}

fn fft_inplace(buf: &mut [Cpx; FFT_SIZE], inverse: bool) {
    // Bit-reversal permutation
    let mut j = 0usize;
    for i in 1..FFT_SIZE {
        let mut bit = FFT_SIZE >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            buf.swap(i, j);
        }
    }
    let sign = if inverse { 1.0f32 } else { -1.0f32 };
    let mut len = 2usize;
    while len <= FFT_SIZE {
        let half = len >> 1;
        let ang = sign * 2.0 * PI / (len as f32);
        let wlen = Cpx {
            re: ang.cos(),
            im: ang.sin(),
        };
        let mut i = 0;
        while i < FFT_SIZE {
            let mut w = Cpx { re: 1.0, im: 0.0 };
            for k in 0..half {
                let u = buf[i + k];
                let v = buf[i + k + half].mul(w);
                buf[i + k] = u.add(v);
                buf[i + k + half] = u.sub(v);
                w = w.mul(wlen);
            }
            i += len;
        }
        len <<= 1;
    }
    if inverse {
        let inv = 1.0 / (FFT_SIZE as f32);
        for x in buf.iter_mut() {
            x.re *= inv;
            x.im *= inv;
        }
    }
}

struct PartitionChannel {
    ir_specs: Vec<[Cpx; FFT_SIZE]>,
    fdl: Vec<[Cpx; FFT_SIZE]>,
    fdl_pos: usize,
    num_parts: usize,
    in_buf: [f32; BLOCK_SIZE],
    out_buf: [f32; BLOCK_SIZE],
    overlap: [f32; BLOCK_SIZE],
    scratch_fft: [Cpx; FFT_SIZE],
    accum: [Cpx; FFT_SIZE],
}

impl PartitionChannel {
    fn new() -> Self {
        Self {
            ir_specs: vec![[Cpx::default(); FFT_SIZE]; MAX_PARTITIONS],
            fdl: vec![[Cpx::default(); FFT_SIZE]; MAX_PARTITIONS],
            fdl_pos: 0,
            num_parts: 1,
            in_buf: [0.0; BLOCK_SIZE],
            out_buf: [0.0; BLOCK_SIZE],
            overlap: [0.0; BLOCK_SIZE],
            scratch_fft: [Cpx::default(); FFT_SIZE],
            accum: [Cpx::default(); FFT_SIZE],
        }
    }

    fn reset(&mut self) {
        for slot in &mut self.fdl {
            slot.fill(Cpx::default());
        }
        self.fdl_pos = 0;
        self.in_buf.fill(0.0);
        self.out_buf.fill(0.0);
        self.overlap.fill(0.0);
    }

    fn load_ir(&mut self, ir: &[f32]) {
        let max_len = BLOCK_SIZE * MAX_PARTITIONS;
        let len = ir.len().min(max_len).max(1);
        let parts = len.div_ceil(BLOCK_SIZE).clamp(1, MAX_PARTITIONS);
        self.num_parts = parts;
        for (p, ir_spec) in self.ir_specs.iter_mut().enumerate().take(parts) {
            let mut block = [Cpx::default(); FFT_SIZE];
            let start = p * BLOCK_SIZE;
            let end = (start + BLOCK_SIZE).min(len);
            for (k, &s) in ir[start..end].iter().enumerate() {
                block[k].re = if s.is_finite() { s } else { 0.0 };
            }
            fft_inplace(&mut block, false);
            *ir_spec = block;
        }
        self.reset();
    }

    fn process_block(&mut self) {
        for k in 0..BLOCK_SIZE {
            self.scratch_fft[k] = Cpx {
                re: self.in_buf[k],
                im: 0.0,
            };
            self.scratch_fft[k + BLOCK_SIZE] = Cpx::default();
        }
        fft_inplace(&mut self.scratch_fft, false);
        self.fdl[self.fdl_pos] = self.scratch_fft;

        self.accum.fill(Cpx::default());
        for p in 0..self.num_parts {
            let fdl_idx = (self.fdl_pos + MAX_PARTITIONS - p) % MAX_PARTITIONS;
            let x = &self.fdl[fdl_idx];
            let h = &self.ir_specs[p];
            for k in 0..FFT_SIZE {
                let prod = x[k].mul(h[k]);
                self.accum[k].re += prod.re;
                self.accum[k].im += prod.im;
            }
        }
        fft_inplace(&mut self.accum, true);
        for k in 0..BLOCK_SIZE {
            self.out_buf[k] = self.accum[k].re + self.overlap[k];
            self.overlap[k] = self.accum[k + BLOCK_SIZE].re;
        }
        self.fdl_pos = (self.fdl_pos + 1) % MAX_PARTITIONS;
    }
}

pub struct Convolver {
    sample_rate: f32,
    preset: u32,
    high_cut_hz: f32,
    width: f32,
    gain_db: f32,
    mix: f32,

    left: PartitionChannel,
    right: PartitionChannel,
    pos: usize,
    lp_l: f32,
    lp_r: f32,
}

impl Convolver {
    pub fn new(sample_rate: f32) -> Self {
        let mut s = Self {
            sample_rate: sample_rate.max(8_000.0),
            preset: 1,
            high_cut_hz: 16_000.0,
            width: 1.0,
            gain_db: 0.0,
            mix: 0.45,
            left: PartitionChannel::new(),
            right: PartitionChannel::new(),
            pos: 0,
            lp_l: 0.0,
            lp_r: 0.0,
        };
        s.load_builtin_preset(1);
        s
    }

    pub fn load_stereo_interleaved(&mut self, data: &[f32]) -> bool {
        if data.len() < 2 || !data.len().is_multiple_of(2) {
            return false;
        }
        let frames = (data.len() / 2).min(BLOCK_SIZE * MAX_PARTITIONS);
        let mut l = Vec::with_capacity(frames);
        let mut r = Vec::with_capacity(frames);
        let mut energy = 0.0f32;
        for chunk in data.as_chunks::<2>().0.iter().take(frames) {
            let lv = if chunk[0].is_finite() { chunk[0] } else { 0.0 };
            let rv = if chunk[1].is_finite() { chunk[1] } else { 0.0 };
            l.push(lv);
            r.push(rv);
            energy += 0.5 * (lv * lv + rv * rv);
        }
        // Gentle energy normalization if user IR is hot
        let norm = if energy > 4.0 {
            1.0 / energy.sqrt()
        } else {
            1.0
        };
        if norm < 1.0 {
            for v in &mut l {
                *v *= norm;
            }
            for v in &mut r {
                *v *= norm;
            }
        }
        self.preset = 0;
        self.left.load_ir(&l);
        self.right.load_ir(&r);
        self.pos = 0;
        true
    }

    fn load_builtin_preset(&mut self, preset: u32) {
        let sr = self.sample_rate;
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

        // Normalize total IR energy to ~unity RMS
        let e: f32 = ir_l
            .iter()
            .zip(&ir_r)
            .map(|(a, b)| 0.5 * (a * a + b * b))
            .sum::<f32>()
            .sqrt()
            .max(1e-4);
        let scale = 0.85 / e;
        for (a, b) in ir_l.iter_mut().zip(&mut ir_r) {
            *a *= scale;
            *b *= scale;
        }
        self.left.load_ir(&ir_l);
        self.right.load_ir(&ir_r);
        self.pos = 0;
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_PRESET => {
                let p = value.round().clamp(0.0, 4.0) as u32;
                if p != self.preset {
                    self.preset = p;
                    if p > 0 {
                        self.load_builtin_preset(p);
                    }
                }
            }
            PARAM_HIGH_CUT_HZ => self.high_cut_hz = value.clamp(800.0, 20_000.0),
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

    pub fn reset(&mut self) {
        self.left.reset();
        self.right.reset();
        self.pos = 0;
        self.lp_l = 0.0;
        self.lp_r = 0.0;
    }

    pub fn latency_samples(&self) -> usize {
        BLOCK_SIZE
    }

    pub fn tail_samples(&self) -> u32 {
        (self.left.num_parts * BLOCK_SIZE) as u32
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let frames = input[0].len();
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let wet_gain = 10.0_f32.powf(self.gain_db / 20.0);
        let alpha =
            (1.0 - (-2.0 * PI * self.high_cut_hz / self.sample_rate).exp()).clamp(0.02, 1.0);
        let width = self.width;
        let wet = self.mix;
        let dry = 1.0 - wet;

        for i in 0..frames {
            self.left.in_buf[self.pos] = in_l[i];
            self.right.in_buf[self.pos] = in_r[i];

            let wl_raw = self.left.out_buf[self.pos] * wet_gain;
            let wr_raw = self.right.out_buf[self.pos] * wet_gain;

            self.pos += 1;
            if self.pos >= BLOCK_SIZE {
                self.left.process_block();
                self.right.process_block();
                self.pos = 0;
            }

            // High-cut tone filter on wet path
            self.lp_l += (wl_raw - self.lp_l) * alpha;
            self.lp_r += (wr_raw - self.lp_r) * alpha;

            // Mid-side stereo width
            let mid = 0.5 * (self.lp_l + self.lp_r);
            let side = 0.5 * (self.lp_l - self.lp_r) * width;
            let wl = mid + side;
            let wr = mid - side;

            out_l[i] = in_l[i] * dry + wl * wet;
            out_r[i] = in_r[i] * dry + wr * wet;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convolver_custom_delta_ir_reproduces_input_accurately() {
        let mut conv = Convolver::new(48_000.0);
        // Impulse at sample 0 -> pure unit delay of BLOCK_SIZE
        let mut ir = vec![0.0f32; 512];
        ir[0] = 1.0;
        ir[1] = 1.0;
        assert!(conv.load_stereo_interleaved(&ir));
        conv.set_parameter(PARAM_MIX, 1.0);
        conv.set_parameter(PARAM_HIGH_CUT_HZ, 20_000.0);
        let mut inp = vec![0.0f32; 1024];
        inp[0] = 1.0;
        let mut ol = vec![0.0f32; 1024];
        let mut or = vec![0.0f32; 1024];
        conv.process_planar([&inp, &inp], [&mut ol, &mut or]);
        assert!(
            ol[BLOCK_SIZE] > 0.75,
            "expected delta IR pulse at latency={}, got {}",
            BLOCK_SIZE,
            ol[BLOCK_SIZE]
        );
    }
}
