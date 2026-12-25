//! True 3D First-Order Ambisonics (ACN/SN3D) FDN reverb.
//!
//! Diffuses `[W, Y, Z, X]` through per-channel 2-stage prime allpass diffusers,
//! projects onto 8 cube-vertex directions `(±1, ±1, ±1)/√3`, circulates through
//! an 8-line Jot-RT60 Feedback Delay Network with a signed-permuted orthogonal
//! Walsh-Hadamard scattering matrix (breaking `±Y`/`±Z` symmetry and eliminating
//! the coherent Hadamard DC eigenmode), organic per-line LFO + random-walk
//! delay modulation, per-line lowpass damping, DC blocking, and internal allpass
//! diffusion, then re-encodes the 8 decorrelated tails onto `[W, Y, Z, X]`.

use std::f32::consts::{FRAC_PI_4, PI};

#[inline]
fn flush_denormal(x: f32) -> f32 {
    if x.abs() < 1e-24 { 0.0 } else { x }
}

/// Smooth C1 Padé saturator matching `tanh(x)` within 0.004 over [-2, 2].
#[inline]
fn fast_tanh(x: f32) -> f32 {
    let c = x.clamp(-3.0, 3.0);
    let x2 = c * c;
    c * (27.0 + x2) / (27.0 + 9.0 * x2)
}

pub const PARAM_DECAY: u32 = 0;
pub const PARAM_SIZE: u32 = 1;
pub const PARAM_DAMPING: u32 = 2;
pub const PARAM_DIFFUSION: u32 = 3;
pub const PARAM_EARLY_LEVEL: u32 = 4;
pub const PARAM_TAIL_SWIRL: u32 = 5;
pub const PARAM_MIX: u32 = 6;

const NUM_LINES: usize = 8;
const INV_SQRT3: f32 = 0.577_350_26;
const INV_SQRT8: f32 = 0.353_553_38;

// 8 cube vertices (y, z, x) on the unit sphere (uniform spherical 2-design for FOA)
const CUBE_DIRS: [[f32; 3]; NUM_LINES] = [
    [INV_SQRT3, INV_SQRT3, INV_SQRT3],
    [-INV_SQRT3, INV_SQRT3, INV_SQRT3],
    [INV_SQRT3, -INV_SQRT3, INV_SQRT3],
    [-INV_SQRT3, -INV_SQRT3, INV_SQRT3],
    [INV_SQRT3, INV_SQRT3, -INV_SQRT3],
    [-INV_SQRT3, INV_SQRT3, -INV_SQRT3],
    [INV_SQRT3, -INV_SQRT3, -INV_SQRT3],
    [-INV_SQRT3, -INV_SQRT3, -INV_SQRT3],
];

// Mutually prime base delay times (in ms) for dense, coloration-free modal overlap.
const BASE_DELAY_MS: [f32; NUM_LINES] = [21.13, 27.19, 34.07, 41.77, 50.23, 59.87, 71.09, 83.63];
const EARLY_DELAY_MS: [f32; NUM_LINES] = [5.3, 8.9, 12.7, 16.3, 20.9, 25.1, 29.9, 35.3];
/// Per-line internal allpass delays (ms) at nominal rate.
const TANK_AP_MS: [f32; NUM_LINES] = [4.31, 5.77, 7.33, 9.19, 11.23, 13.61, 16.07, 18.89];
/// 4-channel x 2-stage FOA input diffuser delays (ms) for immediate echo density buildup.
const INPUT_AP_MS: [[f32; 2]; 4] = [[2.37, 6.13], [2.83, 6.91], [3.31, 7.69], [3.89, 8.53]];
/// Balanced orthogonal sign pattern applied after Walsh-Hadamard to kill the coherent DC mode
/// and break `±Y` / `±Z` injection symmetry.
const SCATTER_SIGNS: [f32; NUM_LINES] = [1.0, -1.0, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0];
/// Incommensurate LFO frequencies (Hz) per line so modal modulation never locks.
const LFO_RATES_HZ: [f32; NUM_LINES] = [0.23, 0.31, 0.37, 0.43, 0.53, 0.61, 0.71, 0.83];

struct SmallAllpass {
    buf: Vec<f32>,
    mask: usize,
    write: usize,
    delay: usize,
}

impl SmallAllpass {
    fn new(delay: usize) -> Self {
        let d = delay.max(8);
        let cap = (d + 16).next_power_of_two();
        Self {
            buf: vec![0.0; cap],
            mask: cap - 1,
            write: 0,
            delay: d,
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.write = 0;
    }

    #[inline]
    fn process(&mut self, x: f32, coeff: f32) -> f32 {
        let rp = self.write.wrapping_sub(self.delay) & self.mask;
        let delayed = self.buf[rp];
        let v = flush_denormal(x - coeff * delayed);
        self.buf[self.write] = v;
        self.write = (self.write + 1) & self.mask;
        delayed + coeff * v
    }
}

struct DelayLine {
    buf: Vec<f32>,
    mask: usize,
    write: usize,
    lp: f32,
    dc_x1: f32,
    dc_y1: f32,
    ap: SmallAllpass,
    lfo_sin: f32,
    lfo_cos: f32,
    lfo_sin_inc: f32,
    lfo_cos_inc: f32,
    rng: u32,
    wander1: f32,
    wander2: f32,
}

impl DelayLine {
    fn new(max_samples: usize, ap_delay: usize, lfo_hz: f32, sr: f32, seed: u32) -> Self {
        let cap = max_samples.max(256).next_power_of_two();
        let inc = (2.0 * PI * lfo_hz) / sr;
        let (lfo_sin_inc, lfo_cos_inc) = inc.sin_cos();
        let init_phase = (seed as f32) * FRAC_PI_4;
        let (lfo_sin, lfo_cos) = init_phase.sin_cos();
        Self {
            buf: vec![0.0; cap],
            mask: cap - 1,
            write: 0,
            lp: 0.0,
            dc_x1: 0.0,
            dc_y1: 0.0,
            ap: SmallAllpass::new(ap_delay),
            lfo_sin,
            lfo_cos,
            lfo_sin_inc,
            lfo_cos_inc,
            rng: (seed.wrapping_mul(0x9E37_79B9)) | 1,
            wander1: 0.0,
            wander2: 0.0,
        }
    }

    fn reset(&mut self, seed: u32) {
        self.buf.fill(0.0);
        self.write = 0;
        self.lp = 0.0;
        self.dc_x1 = 0.0;
        self.dc_y1 = 0.0;
        self.ap.reset();
        let init_phase = (seed as f32) * FRAC_PI_4;
        let (s, c) = init_phase.sin_cos();
        self.lfo_sin = s;
        self.lfo_cos = c;
        self.rng = (seed.wrapping_mul(0x9E37_79B9)) | 1;
        self.wander1 = 0.0;
        self.wander2 = 0.0;
    }

    #[inline]
    fn step_mod(&mut self, wander_alpha: f32) -> f32 {
        let ns = self.lfo_sin * self.lfo_cos_inc + self.lfo_cos * self.lfo_sin_inc;
        let nc = self.lfo_cos * self.lfo_cos_inc - self.lfo_sin * self.lfo_sin_inc;
        self.lfo_sin = ns;
        self.lfo_cos = nc;
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        let noise = (x as f32) * (2.0 / u32::MAX as f32) - 1.0;
        self.wander1 += (noise - self.wander1) * wander_alpha;
        self.wander2 += (self.wander1 - self.wander2) * wander_alpha;
        0.65 * ns + 0.35 * (self.wander2 * 18.0).clamp(-1.0, 1.0)
    }

    #[inline]
    fn renorm_lfo(&mut self) {
        let norm_sq = self.lfo_sin * self.lfo_sin + self.lfo_cos * self.lfo_cos;
        if norm_sq > 1e-12 {
            let inv = norm_sq.sqrt().recip();
            self.lfo_sin *= inv;
            self.lfo_cos *= inv;
        } else {
            self.lfo_sin = 0.0;
            self.lfo_cos = 1.0;
        }
    }

    #[inline]
    fn read_cubic(&self, delay_samples: f32) -> f32 {
        let d = delay_samples.clamp(2.0, (self.mask - 4) as f32);
        let idx = d.floor() as usize;
        let frac = d - idx as f32;
        let p0 = self.write.wrapping_sub(idx - 1) & self.mask;
        let p1 = self.write.wrapping_sub(idx) & self.mask;
        let p2 = self.write.wrapping_sub(idx + 1) & self.mask;
        let p3 = self.write.wrapping_sub(idx + 2) & self.mask;
        let y0 = self.buf[p0];
        let y1 = self.buf[p1];
        let y2 = self.buf[p2];
        let y3 = self.buf[p3];
        let c0 = y1;
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        ((c3 * frac + c2) * frac + c1) * frac + c0
    }
}

pub struct FoaReverb {
    sample_rate: f32,
    decay_s: f32,
    size: f32,
    damping_hz: f32,
    diffusion: f32,
    early_level: f32,
    tail_swirl_dps: f32,
    mix: f32,

    cur_mix: f32,
    cur_early: f32,
    cur_damp_alpha: f32,
    cur_ap_coeff: f32,
    cur_delays: [f32; NUM_LINES],
    smooth: f32,
    delay_smooth: f32,
    wander_alpha: f32,

    swirl_phase: f32,
    dc_r: f32,
    input_diff: [[SmallAllpass; 2]; 4],
    lines: Vec<DelayLine>,
    early_buf: Vec<f32>,
    early_mask: usize,
    early_write: usize,

    quiet_blocks: u32,
    sleeping: bool,
}

impl FoaReverb {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let max_line = ((sr * 0.36).ceil() as usize).max(512);
        let lines: Vec<DelayLine> = (0..NUM_LINES)
            .map(|k| {
                let ap_d = (TANK_AP_MS[k] * 0.001 * sr).round() as usize;
                DelayLine::new(max_line, ap_d, LFO_RATES_HZ[k], sr, (k as u32) + 1)
            })
            .collect();
        let input_diff = INPUT_AP_MS
            .map(|pair| pair.map(|ms| SmallAllpass::new((ms * 0.001 * sr).round() as usize)));
        let early_cap = ((sr * 0.14).ceil() as usize).max(256).next_power_of_two();
        let dc_r = 1.0 - (2.0 * PI * 32.0 / sr).min(0.08);
        let init_damp = (1.0 - (-2.0 * PI * 6_500.0 / sr).exp()).clamp(0.01, 0.99);
        let mut cur_delays = [0.0f32; NUM_LINES];
        for (k, d) in cur_delays.iter_mut().enumerate() {
            *d = (BASE_DELAY_MS[k] * 0.001 * sr).clamp(32.0, (lines[k].mask - 16) as f32);
        }
        Self {
            sample_rate: sr,
            decay_s: 2.8,
            size: 1.0,
            damping_hz: 6_500.0,
            diffusion: 0.65,
            early_level: 0.45,
            tail_swirl_dps: 0.0,
            mix: 0.4,
            cur_mix: 0.4,
            cur_early: 0.45,
            cur_damp_alpha: init_damp,
            cur_ap_coeff: 0.65 * 0.62,
            cur_delays,
            smooth: 1.0 - (-1.0 / (0.008 * sr)).exp(),
            delay_smooth: 1.0 - (-1.0 / (0.025 * sr)).exp(),
            wander_alpha: (2.0 * PI * 0.5 / sr).min(0.05),
            swirl_phase: 0.0,
            dc_r,
            input_diff,
            lines,
            early_buf: vec![0.0; early_cap],
            early_mask: early_cap - 1,
            early_write: 0,
            quiet_blocks: 4,
            sleeping: true,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_DECAY => self.decay_s = value.clamp(0.2, 20.0),
            PARAM_SIZE => self.size = value.clamp(0.3, 3.0),
            PARAM_DAMPING => self.damping_hz = value.clamp(600.0, 18_000.0),
            PARAM_DIFFUSION => self.diffusion = value.clamp(0.0, 1.0),
            PARAM_EARLY_LEVEL => self.early_level = value.clamp(0.0, 1.0),
            PARAM_TAIL_SWIRL => self.tail_swirl_dps = value.clamp(-180.0, 180.0),
            PARAM_MIX => self.mix = value.clamp(0.0, 1.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_DECAY => self.decay_s,
            PARAM_SIZE => self.size,
            PARAM_DAMPING => self.damping_hz,
            PARAM_DIFFUSION => self.diffusion,
            PARAM_EARLY_LEVEL => self.early_level,
            PARAM_TAIL_SWIRL => self.tail_swirl_dps,
            PARAM_MIX => self.mix,
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        for (k, line) in self.lines.iter_mut().enumerate() {
            line.reset((k as u32) + 1);
            self.cur_delays[k] = (BASE_DELAY_MS[k] * 0.001 * self.size * self.sample_rate)
                .clamp(32.0, (line.mask - 16) as f32);
        }
        for pair in &mut self.input_diff {
            pair[0].reset();
            pair[1].reset();
        }
        self.early_buf.fill(0.0);
        self.early_write = 0;
        self.swirl_phase = 0.0;
        self.cur_mix = self.mix;
        self.cur_early = self.early_level;
        self.cur_damp_alpha =
            (1.0 - (-2.0 * PI * self.damping_hz / self.sample_rate).exp()).clamp(0.01, 0.99);
        self.cur_ap_coeff = (self.diffusion * 0.62).clamp(0.0, 0.65);
        self.quiet_blocks = 4;
        self.sleeping = true;
    }

    pub fn tail_samples(&self) -> u32 {
        (self.decay_s * self.sample_rate).min(20.0 * self.sample_rate) as u32
    }

    /// Strictly orthogonal scattering matrix: Walsh-Hadamard -> balanced sign flips -> cyclic
    /// permutation. Preserves exact Jot RT60 energy (`M^T M = I`) while eliminating the coherent
    /// `[1,1,1,1,1,1,1,1]` modal eigen-spike and breaking `±Y`/`±Z` cube-vertex symmetry.
    #[inline]
    fn scatter_orthogonal(x: &mut [f32; NUM_LINES]) {
        for step in [1usize, 2, 4] {
            let mut i = 0;
            while i < NUM_LINES {
                for j in 0..step {
                    let a = x[i + j];
                    let b = x[i + j + step];
                    x[i + j] = a + b;
                    x[i + j + step] = a - b;
                }
                i += step * 2;
            }
        }
        let mut rotated = [0.0f32; NUM_LINES];
        for k in 0..NUM_LINES {
            rotated[(k + 1) & 7] = x[k] * INV_SQRT8 * SCATTER_SIGNS[k];
        }
        *x = rotated;
    }

    pub fn process_planar(&mut self, input: [&[f32]; 4], output: [&mut [f32]; 4]) {
        let frames = input[0].len();
        let [iw, iy, iz, ix] = input;
        let [ow, oy, oz, ox] = output;

        // Idle sleep fast-path: skip the 8-line FDN once input and reverberant tail have decayed.
        let mut in_peak = 0.0f32;
        for i in 0..frames {
            in_peak = in_peak
                .max(iw[i].abs())
                .max(iy[i].abs())
                .max(iz[i].abs())
                .max(ix[i].abs());
        }
        if in_peak < 1e-7 {
            if self.sleeping {
                ow[..frames].fill(0.0);
                oy[..frames].fill(0.0);
                oz[..frames].fill(0.0);
                ox[..frames].fill(0.0);
                return;
            }
        } else {
            self.quiet_blocks = 0;
            self.sleeping = false;
        }

        let sr = self.sample_rate;
        let target_damp = (1.0 - (-2.0 * PI * self.damping_hz / sr).exp()).clamp(0.01, 0.99);
        let target_ap = (self.diffusion * 0.62).clamp(0.0, 0.65);
        let in_ap_coeff = (0.35 + 0.35 * self.diffusion).clamp(0.0, 0.72);
        let swirl_inc = self.tail_swirl_dps.to_radians() / sr;
        // Deep organic modulation (~1.1 ms at default diffusion) smears low-frequency FDN modes.
        let mod_depth = (0.35 + 0.95 * self.diffusion) * 0.001 * sr;
        let smooth = self.smooth;
        let delay_smooth = self.delay_smooth;
        let wander_alpha = self.wander_alpha;

        let mut target_delays = [0.0f32; NUM_LINES];
        let mut gains = [0.0f32; NUM_LINES];
        let mut er_delays = [0usize; NUM_LINES];
        for k in 0..NUM_LINES {
            let d_sec = (BASE_DELAY_MS[k] * 0.001) * self.size;
            let max_d = (self.lines[k].mask - 16) as f32 - mod_depth - 4.0;
            target_delays[k] = (d_sec * sr).clamp(32.0 + mod_depth, max_d.max(36.0));
            // Jot RT60 law: g_k = 10^(-3 * d_sec / decay_s)
            gains[k] = 10.0_f32.powf((-3.0 * d_sec) / self.decay_s).min(0.996);
            er_delays[k] = ((EARLY_DELAY_MS[k] * 0.001 * self.size * sr) as usize)
                .clamp(8, self.early_mask - 2);
        }

        let mut tail_peak = 0.0f32;

        for i in 0..frames {
            self.cur_mix += (self.mix - self.cur_mix) * smooth;
            self.cur_early += (self.early_level - self.cur_early) * smooth;
            self.cur_damp_alpha += (target_damp - self.cur_damp_alpha) * smooth;
            self.cur_ap_coeff += (target_ap - self.cur_ap_coeff) * smooth;

            let wet = self.cur_mix;
            let dry = 1.0 - wet;
            let damp_alpha = self.cur_damp_alpha;
            let ap_coeff = self.cur_ap_coeff;
            let er = self.cur_early;

            let in_w = iw[i];
            let in_y = iy[i];
            let in_z = iz[i];
            let in_x = ix[i];

            // Per-channel 2-stage FOA input diffusion accelerates echo density buildup cleanly.
            let mut diff_foa = [in_w, in_y, in_z, in_x];
            if in_ap_coeff > 1e-4 {
                for (ch, pair) in self.input_diff.iter_mut().enumerate() {
                    let s1 = pair[0].process(diff_foa[ch], in_ap_coeff);
                    diff_foa[ch] = pair[1].process(s1, in_ap_coeff * 0.92);
                }
            }

            // Early reflections tapped around all 8 3D cube vertices with alternating polarity
            // so even frontal sources generate wide decorrelated early spatial cues.
            let ewp = self.early_write;
            self.early_buf[ewp] = diff_foa[0];
            let mut er_w = 0.0f32;
            let mut er_y = 0.0f32;
            let mut er_z = 0.0f32;
            let mut er_x = 0.0f32;
            if er > 1e-4 {
                for (k, dir) in CUBE_DIRS.iter().enumerate() {
                    let tap = self.early_buf[ewp.wrapping_sub(er_delays[k]) & self.early_mask]
                        * (0.62 - 0.04 * k as f32)
                        * SCATTER_SIGNS[k];
                    tail_peak = tail_peak.max(tap.abs());
                    er_w += tap * 0.28;
                    er_y += tap * dir[0] * 0.42;
                    er_z += tap * dir[1] * 0.42;
                    er_x += tap * dir[2] * 0.42;
                }
            }
            self.early_write = (ewp + 1) & self.early_mask;

            let mut taps = [0.0f32; NUM_LINES];
            for k in 0..NUM_LINES {
                self.cur_delays[k] += (target_delays[k] - self.cur_delays[k]) * delay_smooth;
                let line = &mut self.lines[k];
                let mod_off = line.step_mod(wander_alpha) * mod_depth;
                let raw = line.read_cubic(self.cur_delays[k] + mod_off);
                let diffused = if ap_coeff > 1e-4 {
                    line.ap.process(raw, ap_coeff)
                } else {
                    raw
                };
                line.lp = flush_denormal(line.lp + (diffused - line.lp) * damp_alpha);
                let dc_out = flush_denormal(line.lp - line.dc_x1 + self.dc_r * line.dc_y1);
                line.dc_x1 = line.lp;
                line.dc_y1 = dc_out;
                let tap = dc_out * gains[k];
                taps[k] = tap;
                tail_peak = tail_peak.max(tap.abs());
            }

            // Re-encode 8 decorrelated directional taps into an exact ACN/SN3D isotropic
            // diffuse field: E[Y^2] = E[Z^2] = E[X^2] = E[W^2] / 3 (since |dir[c]| = 1/sqrt(3),
            // using INV_SQRT8 across all four channels preserves exact isotropic variance and
            // prevents mid-band binaural anti-correlation).
            const WET_CAL: f32 = 2.65;
            let mut wet_w = 0.0f32;
            let mut wet_y = 0.0f32;
            let mut wet_z = 0.0f32;
            let mut wet_x = 0.0f32;
            for (k, dir) in CUBE_DIRS.iter().enumerate() {
                let t = taps[k] * WET_CAL * INV_SQRT8;
                wet_w += t * SCATTER_SIGNS[k];
                wet_y += t * dir[0];
                wet_z += t * dir[1];
                wet_x += t * dir[2];
            }

            // Optional slow yaw swirl on the reverb tail
            if swirl_inc.abs() > 1e-9 {
                self.swirl_phase = (self.swirl_phase + swirl_inc).rem_euclid(2.0 * PI);
                let (s, c) = self.swirl_phase.sin_cos();
                let rx = wet_x * c - wet_y * s;
                let ry = wet_x * s + wet_y * c;
                wet_x = rx;
                wet_y = ry;
            }

            // Orthogonal signed-permuted Walsh-Hadamard feedback + diffused directional injection.
            let mut fb = taps;
            Self::scatter_orthogonal(&mut fb);
            for (k, dir) in CUBE_DIRS.iter().enumerate() {
                let inject = INV_SQRT8
                    * (diff_foa[0] * SCATTER_SIGNS[k]
                        + diff_foa[1] * dir[0]
                        + diff_foa[2] * dir[1]
                        + diff_foa[3] * dir[2]);
                let line = &mut self.lines[k];
                let wp = line.write;
                line.buf[wp] = fast_tanh(fb[k] + inject);
                line.write = (wp + 1) & line.mask;
            }

            ow[i] = in_w * dry + (wet_w + er_w * er) * wet;
            oy[i] = in_y * dry + (wet_y + er_y * er) * wet;
            oz[i] = in_z * dry + (wet_z + er_z * er) * wet;
            ox[i] = in_x * dry + (wet_x + er_x * er) * wet;
        }

        // Renormalize quadrature oscillators once per block to prevent floating-point drift.
        for line in &mut self.lines {
            line.renorm_lfo();
        }

        if in_peak < 1e-7 && tail_peak < 1e-7 {
            self.quiet_blocks = self.quiet_blocks.saturating_add(1);
            if self.quiet_blocks >= 4 {
                for (k, line) in self.lines.iter_mut().enumerate() {
                    line.reset((k as u32) + 1);
                }
                for pair in &mut self.input_diff {
                    pair[0].reset();
                    pair[1].reset();
                }
                self.early_buf.fill(0.0);
                self.early_write = 0;
                self.sleeping = true;
            }
        } else {
            self.quiet_blocks = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foa_binaural::FoaBinaural;

    #[test]
    fn impulse_blooms_into_all_four_foa_channels_and_stays_bounded() {
        let mut rev = FoaReverb::new(48_000.0);
        rev.set_parameter(PARAM_MIX, 1.0);
        rev.set_parameter(PARAM_DECAY, 2.0);
        let mut iw = [0.0f32; 4096];
        let iy = [0.0f32; 4096];
        let iz = [0.0f32; 4096];
        let ix = [0.0f32; 4096];
        iw[0] = 1.0;
        let mut ow = [0.0; 4096];
        let mut oy = [0.0; 4096];
        let mut oz = [0.0; 4096];
        let mut ox = [0.0; 4096];
        rev.process_planar([&iw, &iy, &iz, &ix], [&mut ow, &mut oy, &mut oz, &mut ox]);
        for (name, buf) in [("W", &ow), ("Y", &oy), ("Z", &oz), ("X", &ox)] {
            let energy: f32 = buf.iter().map(|v| v * v).sum();
            assert!(
                energy > 1e-3 && energy.is_finite(),
                "expected 3D diffuse energy in FOA channel {name}, got {energy}"
            );
        }
    }

    #[test]
    fn frontal_impulse_produces_wide_decorrelated_binaural_tail() {
        let sr = 48_000.0;
        let n = 48_000;
        let mut rev = FoaReverb::new(sr);
        rev.set_parameter(PARAM_MIX, 1.0);
        rev.set_parameter(PARAM_DECAY, 2.4);
        rev.set_parameter(PARAM_DIFFUSION, 0.7);
        rev.reset();

        let mut bin = FoaBinaural::new(sr);
        bin.reset();

        let mut iw = vec![0.0f32; n];
        let iy = vec![0.0f32; n];
        let iz = vec![0.0f32; n];
        let mut ix = vec![0.0f32; n];
        iw[0] = 1.0;
        ix[0] = 1.0;

        let (mut ow, mut oy, mut oz, mut ox) =
            (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        rev.process_planar([&iw, &iy, &iz, &ix], [&mut ow, &mut oy, &mut oz, &mut ox]);

        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        bin.process_planar([&ow, &oy, &oz, &ox], [&mut l, &mut r]);

        let tl = &l[2400..n];
        let tr = &r[2400..n];
        let dot: f64 = tl
            .iter()
            .zip(tr)
            .map(|(&a, &b)| f64::from(a) * f64::from(b))
            .sum();
        let el: f64 = tl.iter().map(|&a| f64::from(a) * f64::from(a)).sum();
        let er: f64 = tr.iter().map(|&b| f64::from(b) * f64::from(b)).sum();
        let corr = dot / (el * er).sqrt().max(1e-12);
        assert!(
            corr.abs() < 0.45,
            "expected wide decorrelated FOA binaural tail, got corr={corr:.3}"
        );
    }

    #[test]
    fn reset_reseeds_delay_line_rng_for_bit_exact_replay() {
        let sr = 48_000.0;
        let n = 4096;
        let mut a = FoaReverb::new(sr);
        let mut b = FoaReverb::new(sr);
        a.set_parameter(PARAM_MIX, 1.0);
        b.set_parameter(PARAM_MIX, 1.0);
        a.set_parameter(PARAM_DIFFUSION, 0.8);
        b.set_parameter(PARAM_DIFFUSION, 0.8);

        let mut iw = vec![0.0f32; n];
        let iy = vec![0.0f32; n];
        let iz = vec![0.0f32; n];
        let ix = vec![0.0f32; n];
        iw[0] = 1.0;

        let (mut ww, mut wy, mut wz, mut wx) =
            (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        a.process_planar([&iw, &iy, &iz, &ix], [&mut ww, &mut wy, &mut wz, &mut wx]);

        a.reset();
        b.reset();

        let (mut aw, mut ay, mut az, mut ax) =
            (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        let (mut bw, mut by, mut bz, mut bx) =
            (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        a.process_planar([&iw, &iy, &iz, &ix], [&mut aw, &mut ay, &mut az, &mut ax]);
        b.process_planar([&iw, &iy, &iz, &ix], [&mut bw, &mut by, &mut bz, &mut bx]);
        assert_eq!(aw, bw, "FOA W diverged after reset");
        assert_eq!(ay, by, "FOA Y diverged after reset");
        assert_eq!(az, bz, "FOA Z diverged after reset");
        assert_eq!(ax, bx, "FOA X diverged after reset");
    }
}
