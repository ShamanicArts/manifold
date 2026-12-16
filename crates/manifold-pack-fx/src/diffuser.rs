//! Multi-stage modulated 4-channel Hadamard scattering diffuser (`Diffuser`).
//!
//! Inspired by Signalsmith Reverb / Valhalla Supermassive diffusion networks:
//! each stage runs 4 mutually-prime fractional delay lines (cubic Hermite) with
//! quadrature LFO modulation + organic random-walk `drift`, polarity flips,
//! continuously-warped delay spacing (`warp`), and a strictly orthonormal
//! parameterized 4x4 Hadamard butterfly (`M^T M = I_4` at every `diffusion`).
//!
//! Pre-allocated delay buffers: zero heap allocations in `process`.

use std::f64::consts::TAU;

pub const PARAM_COUNT: usize = 9;
pub const MAX_STAGES: usize = 8;
const WARP_PIVOT_MS: f64 = 18.0;

/// Mutually prime / exponentially spread base tap lengths (in ms) per stage across 4 channels.
const BASE_STAGE_MS: [[f32; 4]; MAX_STAGES] = [
    [3.13, 4.71, 6.29, 7.87],
    [5.41, 8.17, 10.93, 13.61],
    [8.83, 12.79, 16.97, 21.13],
    [13.27, 18.71, 24.47, 30.19],
    [19.33, 26.83, 34.61, 42.19],
    [27.49, 36.71, 46.37, 56.23],
    [37.97, 49.51, 61.13, 73.07],
    [51.19, 64.91, 79.01, 93.43],
];

/// Fixed polarity signs per stage for rapid echo decorrelation.
const STAGE_SIGNS: [[f32; 4]; MAX_STAGES] = [
    [1.0, -1.0, 1.0, -1.0],
    [1.0, 1.0, -1.0, -1.0],
    [-1.0, 1.0, 1.0, -1.0],
    [1.0, -1.0, -1.0, 1.0],
    [-1.0, -1.0, 1.0, 1.0],
    [1.0, -1.0, 1.0, 1.0],
    [-1.0, 1.0, -1.0, 1.0],
    [1.0, 1.0, -1.0, 1.0],
];

pub const DEFAULTS: [f32; PARAM_COUNT] = [
    1.0,  // 0: size (0.1..2.5)
    0.85, // 1: diffusion (0..1)
    4.0,  // 2: stages (2..8 discrete)
    0.45, // 3: modRateHz (0.05..5.0)
    0.35, // 4: modDepth (0..1)
    1.0,  // 5: width (0..1)
    1.0,  // 6: mix (0..1)
    0.0,  // 7: warp (-1..1: tight smear..stretched rhythmic cluster)
    0.15, // 8: drift (0..1: organic per-stage random-walk chaos)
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
        0 => value.clamp(0.1, 2.5),
        1 | 4 | 5 | 6 | 8 => value.clamp(0.0, 1.0),
        2 => value.round().clamp(2.0, MAX_STAGES as f32),
        3 => value.clamp(0.05, 5.0),
        7 => value.clamp(-1.0, 1.0),
        _ => return false,
    };
    true
}

#[inline]
fn warped_stage_ms(base_ms: f32, size: f64, warp: f64) -> f64 {
    let ratio = f64::from(base_ms) / WARP_PIVOT_MS;
    let exp = 1.0 + 0.55 * warp.clamp(-1.0, 1.0);
    WARP_PIVOT_MS * ratio.powf(exp) * size
}

#[inline]
fn read_cubic(buf: &[f32], mask: usize, pos: f64) -> f32 {
    let cap = buf.len() as f64;
    let wrapped = pos.rem_euclid(cap);
    let i0 = wrapped.floor() as usize & mask;
    let t = (wrapped - wrapped.floor()) as f32;
    let im1 = i0.wrapping_sub(1) & mask;
    let i1 = (i0 + 1) & mask;
    let i2 = (i0 + 2) & mask;
    let ym1 = buf[im1];
    let y0 = buf[i0];
    let y1 = buf[i1];
    let y2 = buf[i2];
    let c0 = y0;
    let c1 = 0.5 * (y1 - ym1);
    let c2 = ym1 - 2.5 * y0 + 2.0 * y1 - 0.5 * y2;
    let c3 = 0.5 * (y2 - ym1) + 1.5 * (y0 - y1);
    ((c3 * t + c2) * t + c1) * t + c0
}

#[inline]
fn next_bipolar_noise(state: &mut u32) -> f32 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = x;
    (x as f32) * (2.0 / u32::MAX as f32) - 1.0
}

/// Continuously parameterized orthonormal 4x4 butterfly (`M^T M = I_4` for every `theta`):
/// - `theta = 0`: exact identity `I_4` (zero diffusion)
/// - `theta = PI/4`: exact orthonormal 4x4 Hadamard scattering matrix
#[inline]
fn hadamard4_angle(x: [f32; 4], theta: f32) -> [f32; 4] {
    let c = theta.cos();
    let s = theta.sin();
    let a0 = c * x[0] + s * x[1];
    let a1 = -s * x[0] + c * x[1];
    let a2 = c * x[2] + s * x[3];
    let a3 = -s * x[2] + c * x[3];
    [
        c * a0 + s * a2,
        c * a1 + s * a3,
        -s * a0 + c * a2,
        -s * a1 + c * a3,
    ]
}

struct DiffusionStage {
    rings: [Vec<f32>; 4],
    mask: usize,
    write: usize,
    base_ms: [f32; 4],
    signs: [f32; 4],
    rng: u32,
    wander1: f32,
    wander2: f32,
}

impl DiffusionStage {
    fn new(stage_idx: usize, sample_rate: f32) -> Self {
        let base_ms = BASE_STAGE_MS[stage_idx];
        let max_ms =
            warped_stage_ms(base_ms[3], 2.5, 1.0).max(warped_stage_ms(base_ms[3], 2.5, -1.0)) + 8.0;
        let min_cap = ((max_ms * 0.001 * f64::from(sample_rate)).ceil() as usize) + 16;
        let cap = min_cap.next_power_of_two().max(64);
        Self {
            rings: [
                vec![0.0; cap],
                vec![0.0; cap],
                vec![0.0; cap],
                vec![0.0; cap],
            ],
            mask: cap - 1,
            write: 0,
            base_ms,
            signs: STAGE_SIGNS[stage_idx],
            rng: 0x2468_1357u32.wrapping_add((stage_idx as u32 + 1).wrapping_mul(0x9E37_79B9)),
            wander1: 0.0,
            wander2: 0.0,
        }
    }

    fn reset(&mut self) {
        for r in &mut self.rings {
            r.fill(0.0);
        }
        self.write = 0;
        self.wander1 = 0.0;
        self.wander2 = 0.0;
    }

    fn copy_state_from(&mut self, other: &Self) -> bool {
        if self.rings[0].len() != other.rings[0].len() {
            return false;
        }
        for ch in 0..4 {
            self.rings[ch].copy_from_slice(&other.rings[ch]);
        }
        self.write = other.write;
        self.rng = other.rng;
        self.wander1 = other.wander1;
        self.wander2 = other.wander2;
        true
    }
}

pub struct Diffuser {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    size: f32,
    warp: f32,
    diffusion: f32,
    mod_depth: f32,
    drift: f32,
    width: f32,
    mix: f32,
    smooth: f32,
    lfo_phase: f64,
    wander_k: f32,
    stages: Vec<DiffusionStage>,
}

impl Diffuser {
    pub fn new(sample_rate: f32, values: [f32; PARAM_COUNT]) -> Self {
        let sr = if sample_rate.is_finite() && sample_rate > 1.0 {
            sample_rate
        } else {
            48_000.0
        };
        let mut target = DEFAULTS;
        for (id, &value) in values.iter().enumerate() {
            let _ = set_value(&mut target, id as u32, value);
        }
        let stages = (0..MAX_STAGES)
            .map(|idx| DiffusionStage::new(idx, sr))
            .collect();
        let wander_k = (TAU * 0.7 / f64::from(sr)).min(0.05) as f32;
        Self {
            sample_rate: sr,
            size: target[0],
            warp: target[7],
            diffusion: target[1],
            mod_depth: target[4],
            drift: target[8],
            width: target[5],
            mix: target[6],
            smooth: (1.0 - (-1.0 / (0.020 * f64::from(sr))).exp() as f32).clamp(1e-5, 1.0),
            lfo_phase: 0.0,
            wander_k,
            stages,
            target,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        for s in &mut self.stages {
            s.reset();
        }
        self.lfo_phase = 0.0;
        self.size = self.target[0];
        self.warp = self.target[7];
        self.diffusion = self.target[1];
        self.mod_depth = self.target[4];
        self.drift = self.target[8];
        self.width = self.target[5];
        self.mix = self.target[6];
    }

    pub fn transfer_processing_state_from(&mut self, previous: &Self) -> bool {
        if self.sample_rate != previous.sample_rate {
            return false;
        }
        for (dst, src) in self.stages.iter_mut().zip(&previous.stages) {
            if !dst.copy_state_from(src) {
                return false;
            }
        }
        self.lfo_phase = previous.lfo_phase;
        self.size = previous.size;
        self.warp = previous.warp;
        self.diffusion = previous.diffusion;
        self.mod_depth = previous.mod_depth;
        self.drift = previous.drift;
        self.width = previous.width;
        self.mix = previous.mix;
        true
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
        let stage_count = (self.target[2].round() as usize).clamp(2, MAX_STAGES);
        let sr_ms = f64::from(self.sample_rate) * 0.001;
        let lfo_inc = TAU * f64::from(self.target[3]) / f64::from(self.sample_rate);
        let wk = self.wander_k;

        for i in 0..frames {
            self.size += (self.target[0] - self.size) * self.smooth;
            self.warp += (self.target[7] - self.warp) * self.smooth;
            self.diffusion += (self.target[1] - self.diffusion) * self.smooth;
            self.mod_depth += (self.target[4] - self.mod_depth) * self.smooth;
            self.drift += (self.target[8] - self.drift) * self.smooth;
            self.width += (self.target[5] - self.width) * self.smooth;
            self.mix += (self.target[6] - self.mix) * self.smooth;

            let in_l = input[0][i];
            let in_r = input[1][i];
            let mut bus = [in_l, in_r, 0.0, 0.0];

            let phase = self.lfo_phase;
            self.lfo_phase += lfo_inc;
            if self.lfo_phase >= TAU {
                self.lfo_phase -= TAU;
            }
            let mod_ms = f64::from(self.mod_depth) * 1.4;
            let drift_f = f64::from(self.drift);
            let theta = self.diffusion * std::f32::consts::FRAC_PI_4;
            let sz_f = f64::from(self.size);
            let wp_f = f64::from(self.warp);

            for (s_idx, stage) in self.stages[..stage_count].iter_mut().enumerate() {
                let w = stage.write;
                let w_f = w as f64;
                let max_s = (stage.rings[0].len() - 6) as f64;
                let wander = if drift_f > 1e-4 {
                    let n = next_bipolar_noise(&mut stage.rng);
                    stage.wander1 += (n - stage.wander1) * wk;
                    stage.wander2 += (stage.wander1 - stage.wander2) * wk;
                    f64::from((stage.wander2 * 18.0).clamp(-1.0, 1.0))
                } else {
                    0.0
                };
                let mut delayed = [0.0f32; 4];
                for ch in 0..4 {
                    stage.rings[ch][w] = bus[ch];
                    let sine = (phase
                        + (s_idx as f64 * 0.91 + ch as f64 * std::f64::consts::FRAC_PI_2))
                        .sin();
                    let mod_val =
                        (sine * (1.0 - 0.5 * drift_f) + wander * drift_f).clamp(-1.0, 1.0);
                    let base = warped_stage_ms(stage.base_ms[ch], sz_f, wp_f);
                    let d_samples = ((base + mod_val * mod_ms) * sr_ms).clamp(2.0, max_s);
                    delayed[ch] = read_cubic(&stage.rings[ch], stage.mask, w_f - d_samples);
                }
                stage.write = (w + 1) & stage.mask;

                let signed = [
                    delayed[0] * stage.signs[0],
                    delayed[1] * stage.signs[1],
                    delayed[2] * stage.signs[2],
                    delayed[3] * stage.signs[3],
                ];
                bus = hadamard4_angle(signed, theta);
            }

            let raw_l = bus[0] + bus[2];
            let raw_r = bus[1] + bus[3];
            let out_mid = 0.5 * (raw_l + raw_r);
            let out_side = 0.5 * (raw_l - raw_r) * self.width;
            let wet_l = out_mid + out_side;
            let wet_r = out_mid - out_side;

            let m = self.mix;
            output[0][i] = in_l * (1.0 - m) + wet_l * m;
            output[1][i] = in_r * (1.0 - m) + wet_r * m;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diffuser_preserves_energy_and_scatters_impulse_into_dense_cloud() {
        let mut diff = Diffuser::new(48_000.0, DEFAULTS);
        let n = 16384;
        let mut in_l = vec![0.0f32; n];
        let mut in_r = vec![0.0f32; n];
        for i in 0..256 {
            let win = 0.5 * (1.0 - (TAU * i as f64 / 256.0).cos()) as f32;
            let s = win * (TAU * 1000.0 * i as f64 / 48_000.0).sin() as f32;
            in_l[i] = s;
            in_r[i] = s;
        }
        let energy_in: f64 = in_l
            .iter()
            .zip(&in_r)
            .map(|(&l, &r)| f64::from(l * l + r * r))
            .sum();
        let mut out_l = vec![0.0f32; n];
        let mut out_r = vec![0.0f32; n];
        diff.process_planar([&in_l, &in_r], [&mut out_l, &mut out_r]);

        let energy_out: f64 = out_l
            .iter()
            .zip(&out_r)
            .map(|(&l, &r)| f64::from(l * l + r * r))
            .sum();
        assert!(
            (0.85..=1.15).contains(&(energy_out / energy_in)),
            "expected near-unity bandlimited energy ratio, got {}",
            energy_out / energy_in
        );

        diff.reset();
        in_l.fill(0.0);
        in_r.fill(0.0);
        in_l[0] = 1.0;
        in_r[0] = 1.0;
        out_l.fill(0.0);
        out_r.fill(0.0);
        diff.process_planar([&in_l, &in_r], [&mut out_l, &mut out_r]);
        let active_samples = out_l.iter().filter(|&&x| x.abs() > 1e-4).count();
        let peak = out_l.iter().map(|x| x.abs()).fold(0.0f32, f32::max);
        assert!(
            active_samples > 100 && peak < 0.75,
            "impulse must smear across many samples with lower peak: active={active_samples}, peak={peak}"
        );

        // Positive warp stretches the impulse envelope longer than negative warp
        let mut tight = Diffuser::new(48_000.0, DEFAULTS);
        tight.set_parameter(7, -1.0);
        let mut wide = Diffuser::new(48_000.0, DEFAULTS);
        wide.set_parameter(7, 1.0);
        let mut tl = vec![0.0f32; n];
        let mut tr = vec![0.0f32; n];
        let mut wl = vec![0.0f32; n];
        let mut wr = vec![0.0f32; n];
        tight.process_planar([&in_l, &in_r], [&mut tl, &mut tr]);
        wide.process_planar([&in_l, &in_r], [&mut wl, &mut wr]);
        let last_tight = tl.iter().rposition(|&s| s.abs() > 1e-3).unwrap_or(0);
        let last_wide = wl.iter().rposition(|&s| s.abs() > 1e-3).unwrap_or(0);
        assert!(
            last_wide > last_tight + 500,
            "warp=+1 ({last_wide}) must stretch reflection cloud beyond warp=-1 ({last_tight})"
        );
    }
}
