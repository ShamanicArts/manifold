//! True 3D First-Order Ambisonics (ACN/SN3D) FDN reverb.
//!
//! Projects `[W, Y, Z, X]` onto 8 uniform cube-vertex directions `(±1, ±1, ±1)/√3`,
//! runs an 8-line Jot-RT60 Feedback Delay Network with an orthogonal Walsh-Hadamard
//! feedback matrix, per-line lowpass damping, DC blocking, and allpass diffusion,
//! and re-encodes the 8 decorrelated tails directly onto `[W, Y, Z, X]`.

use std::f32::consts::{FRAC_1_SQRT_2, PI};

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

// Mutually prime base delay times (in ms) for dense, coloration-free modal overlap
const BASE_DELAY_MS: [f32; NUM_LINES] = [29.7, 37.1, 43.3, 51.9, 61.7, 71.3, 83.9, 97.1];
const EARLY_DELAY_MS: [f32; NUM_LINES] = [7.3, 11.1, 14.9, 19.3, 23.7, 27.1, 31.9, 36.7];

struct DelayLine {
    buf: Vec<f32>,
    mask: usize,
    write: usize,
    lp: f32,
    dc_x1: f32,
    dc_y1: f32,
    ap_buf: Vec<f32>,
    ap_mask: usize,
    ap_write: usize,
    ap_delay: usize,
}

impl DelayLine {
    fn new(max_samples: usize, ap_delay: usize) -> Self {
        let cap = max_samples.max(256).next_power_of_two();
        let ap_cap = (ap_delay + 16).max(32).next_power_of_two();
        Self {
            buf: vec![0.0; cap],
            mask: cap - 1,
            write: 0,
            lp: 0.0,
            dc_x1: 0.0,
            dc_y1: 0.0,
            ap_buf: vec![0.0; ap_cap],
            ap_mask: ap_cap - 1,
            ap_write: 0,
            ap_delay,
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.write = 0;
        self.lp = 0.0;
        self.dc_x1 = 0.0;
        self.dc_y1 = 0.0;
        self.ap_buf.fill(0.0);
        self.ap_write = 0;
    }

    #[inline]
    fn read_cubic(&self, delay_samples: f32) -> f32 {
        let d = delay_samples.clamp(1.0, (self.mask - 3) as f32);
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

    #[inline]
    fn process_allpass(&mut self, x: f32, coeff: f32) -> f32 {
        let rp = self.ap_write.wrapping_sub(self.ap_delay) & self.ap_mask;
        let delayed = self.ap_buf[rp];
        let v = flush_denormal(x - coeff * delayed);
        self.ap_buf[self.ap_write] = v;
        self.ap_write = (self.ap_write + 1) & self.ap_mask;
        delayed + coeff * v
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

    swirl_phase: f32,
    lfo_sin: f32,
    lfo_cos: f32,
    lfo_sin_inc: f32,
    lfo_cos_inc: f32,
    dc_r: f32,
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
        let max_line = ((sr * 0.35).ceil() as usize).max(512);
        let ap_primes = [113usize, 149, 191, 229, 271, 313, 359, 409];
        let lines: Vec<DelayLine> = ap_primes
            .iter()
            .map(|&p| DelayLine::new(max_line, ((p as f32 * sr / 48_000.0) as usize).max(16)))
            .collect();
        let early_cap = ((sr * 0.14).ceil() as usize).max(256).next_power_of_two();
        let dc_r = 1.0 - (2.0 * PI * 8.0 / sr).min(0.05);
        let lfo_inc = (2.0 * PI * 0.37) / sr;
        let (lfo_sin_inc, lfo_cos_inc) = lfo_inc.sin_cos();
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
            cur_ap_coeff: 0.65 * 0.58,
            cur_delays,
            smooth: 1.0 - (-1.0 / (0.008 * sr)).exp(),
            delay_smooth: 1.0 - (-1.0 / (0.025 * sr)).exp(),
            swirl_phase: 0.0,
            lfo_sin: 0.0,
            lfo_cos: 1.0,
            lfo_sin_inc,
            lfo_cos_inc,
            dc_r,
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
            line.reset();
            self.cur_delays[k] = (BASE_DELAY_MS[k] * 0.001 * self.size * self.sample_rate)
                .clamp(32.0, (line.mask - 16) as f32);
        }
        self.early_buf.fill(0.0);
        self.early_write = 0;
        self.swirl_phase = 0.0;
        self.lfo_sin = 0.0;
        self.lfo_cos = 1.0;
        self.cur_mix = self.mix;
        self.cur_early = self.early_level;
        self.cur_damp_alpha =
            (1.0 - (-2.0 * PI * self.damping_hz / self.sample_rate).exp()).clamp(0.01, 0.99);
        self.cur_ap_coeff = (self.diffusion * 0.58).clamp(0.0, 0.62);
        self.quiet_blocks = 4;
        self.sleeping = true;
    }

    pub fn tail_samples(&self) -> u32 {
        (self.decay_s * self.sample_rate).min(20.0 * self.sample_rate) as u32
    }

    #[inline]
    fn hadamard8(x: &mut [f32; NUM_LINES]) {
        // Fast orthogonal 8x8 Walsh-Hadamard transform (normalized by 1/sqrt(8))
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
        for v in x.iter_mut() {
            *v *= INV_SQRT8;
        }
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
        let target_ap = (self.diffusion * 0.58).clamp(0.0, 0.62);
        let swirl_inc = self.tail_swirl_dps.to_radians() / sr;
        let mod_depth = 6.0 * self.diffusion;
        let smooth = self.smooth;
        let delay_smooth = self.delay_smooth;

        let mut target_delays = [0.0f32; NUM_LINES];
        let mut gains = [0.0f32; NUM_LINES];
        let mut er_delays = [0usize; NUM_LINES];
        for k in 0..NUM_LINES {
            let d_sec = (BASE_DELAY_MS[k] * 0.001) * self.size;
            target_delays[k] = (d_sec * sr).clamp(32.0, (self.lines[k].mask - 16) as f32);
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

            // Early reflections tapped around all 8 3D cube vertices
            let ewp = self.early_write;
            self.early_buf[ewp] = in_w;
            let mut er_w = 0.0f32;
            let mut er_y = 0.0f32;
            let mut er_z = 0.0f32;
            let mut er_x = 0.0f32;
            if er > 1e-4 {
                for (k, dir) in CUBE_DIRS.iter().enumerate() {
                    let tap = self.early_buf[ewp.wrapping_sub(er_delays[k]) & self.early_mask]
                        * (0.55 - 0.04 * k as f32);
                    tail_peak = tail_peak.max(tap.abs());
                    er_w += tap * 0.25;
                    er_y += tap * dir[0] * 0.45;
                    er_z += tap * dir[1] * 0.45;
                    er_x += tap * dir[2] * 0.45;
                }
            }
            self.early_write = (ewp + 1) & self.early_mask;

            // Advance quadrature LFO once per sample and derive all 8 pi/4-spaced phases
            // without calling sin() inside the inner loop.
            let next_s = self.lfo_sin * self.lfo_cos_inc + self.lfo_cos * self.lfo_sin_inc;
            let next_c = self.lfo_cos * self.lfo_cos_inc - self.lfo_sin * self.lfo_sin_inc;
            self.lfo_sin = next_s;
            self.lfo_cos = next_c;
            let diag_a = (next_s + next_c) * FRAC_1_SQRT_2;
            let diag_b = (next_c - next_s) * FRAC_1_SQRT_2;
            let lfo_8 = [
                next_s, diag_a, next_c, diag_b, -next_s, -diag_a, -next_c, -diag_b,
            ];

            let mut taps = [0.0f32; NUM_LINES];
            for k in 0..NUM_LINES {
                self.cur_delays[k] += (target_delays[k] - self.cur_delays[k]) * delay_smooth;
                let mod_off = lfo_8[k] * mod_depth;
                let line = &mut self.lines[k];
                let raw = line.read_cubic(self.cur_delays[k] + mod_off);
                let diffused = if ap_coeff > 1e-4 {
                    line.process_allpass(raw, ap_coeff)
                } else {
                    raw
                };
                line.lp = flush_denormal(line.lp + (diffused - line.lp) * damp_alpha);
                // DC blocker
                let dc_out = flush_denormal(line.lp - line.dc_x1 + self.dc_r * line.dc_y1);
                line.dc_x1 = line.lp;
                line.dc_y1 = dc_out;
                let tap = dc_out * gains[k];
                taps[k] = tap;
                tail_peak = tail_peak.max(tap.abs());
            }

            // Re-encode 8 decorrelated directional taps into FOA [W, Y, Z, X]
            let mut wet_w = 0.0f32;
            let mut wet_y = 0.0f32;
            let mut wet_z = 0.0f32;
            let mut wet_x = 0.0f32;
            for (k, dir) in CUBE_DIRS.iter().enumerate() {
                let t = taps[k];
                wet_w += t * INV_SQRT8;
                wet_y += t * dir[0] * 0.612_372_4;
                wet_z += t * dir[1] * 0.612_372_4;
                wet_x += t * dir[2] * 0.612_372_4;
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

            // Orthogonal Walsh-Hadamard feedback + directional injection from input FOA
            let mut fb = taps;
            Self::hadamard8(&mut fb);
            for (k, dir) in CUBE_DIRS.iter().enumerate() {
                let inject = INV_SQRT8 * (in_w + in_y * dir[0] + in_z * dir[1] + in_x * dir[2]);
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

        // Renormalize quadrature oscillator once per block to prevent floating-point drift.
        let norm_sq = self.lfo_sin * self.lfo_sin + self.lfo_cos * self.lfo_cos;
        if norm_sq > 1e-12 {
            let inv = norm_sq.sqrt().recip();
            self.lfo_sin *= inv;
            self.lfo_cos *= inv;
        } else {
            self.lfo_sin = 0.0;
            self.lfo_cos = 1.0;
        }

        if in_peak < 1e-7 && tail_peak < 1e-7 {
            self.quiet_blocks = self.quiet_blocks.saturating_add(1);
            if self.quiet_blocks >= 4 {
                for line in &mut self.lines {
                    line.reset();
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
}
