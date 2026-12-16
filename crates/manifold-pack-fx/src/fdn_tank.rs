//! Studio-grade 8-channel Feedback Delay Network reverb tank (`FdnTank`).
//!
//! Designed as the acoustic heart of Manifold's composable reverb engine:
//! - 8 mutually-prime cubic-Hermite fractional delay lines with 8-phase
//!   quadrature LFO modulation (metallic-free modal density).
//! - 3 selectable scattering topologies:
//!   - `0: Hadamard` (orthonormal 8x8 Walsh-Hadamard butterfly — lush halls/chambers)
//!   - `1: Householder` (smooth diagonal-dominant reflection matrix — warm rooms)
//!   - `2: Plate` (figure-8 coupled dual 4x4 Hadamard loop — dense EMT-style plate)
//! - Exact Jot RT60 decay law: `g_i = 10^(-3 * L_i / (T60 * sr))`, completely
//!   decoupling room `size` from `decaySec` (0.15..60 s).
//! - Unconditionally passive 3-band decay shaping per channel (`highDampHz` +
//!   `highMult`, `lowCrossHz` + `bassMult`).
//! - Open stereo feedback loop port (`send` output + `insert` input with
//!   energy-preserving `insertMix`), letting any Manifold FX (`pitchShifter`,
//!   `frequencyShift`, `waveShaper`, `formantFilter`, `granulator`, custom Rust)
//!   run directly inside the FDN feedback loop without breaking RT60 stability.
//! - Click-free infinite `freeze` with DC blocker and soft safety ceiling.
//! - Zero heap allocations in `process`.

use std::f64::consts::TAU;

pub const PARAM_COUNT: usize = 13;
pub const NUM_CHANNELS: usize = 8;
pub const NUM_TOPOLOGIES: usize = 3;
const MAX_SIZE: f32 = 3.0;
const MAX_PRE_DELAY_MS: f32 = 250.0;
const MAX_MOD_MS: f64 = 2.4;

/// Mutually prime / exponentially spread base tank lengths in milliseconds (`size = 1.0`).
const BASE_DELAY_MS: [f64; NUM_CHANNELS] = [31.13, 37.97, 45.19, 53.47, 62.69, 71.87, 81.91, 91.27];

/// Equal-spread injection signs chosen so `H_4 * [+, +, +, -]` distributes
/// energy uniformly across all 8 channels with zero eigenvector collapse.
const INJECT_L_SIGNS: [f32; 4] = [1.0, 1.0, 1.0, -1.0];
const INJECT_R_SIGNS: [f32; 4] = [1.0, -1.0, 1.0, 1.0];

pub const DEFAULTS: [f32; PARAM_COUNT] = [
    0.0,    // 0: topology (0=Hadamard, 1=Householder, 2=Plate)
    2.8,    // 1: decaySec (0.15..60.0)
    1.0,    // 2: size (0.25..3.0)
    5500.0, // 3: highDampHz (500..18000)
    0.45,   // 4: highMult (0.1..1.0)
    200.0,  // 5: lowCrossHz (60..600)
    1.15,   // 6: bassMult (0.5..2.0)
    0.45,   // 7: modRateHz (0.05..4.0)
    0.35,   // 8: modDepth (0..1)
    0.0,    // 9: preDelayMs (0..250)
    0.0,    // 10: insertMix (0..1)
    0.0,    // 11: freeze (0/1)
    0.4,    // 12: mix (0..1)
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
        0 => value.round().clamp(0.0, (NUM_TOPOLOGIES - 1) as f32),
        1 => value.clamp(0.15, 60.0),
        2 => value.clamp(0.25, MAX_SIZE),
        3 => value.clamp(500.0, 18_000.0),
        4 => value.clamp(0.1, 1.0),
        5 => value.clamp(60.0, 600.0),
        6 => value.clamp(0.5, 2.0),
        7 => value.clamp(0.05, 4.0),
        8 | 10 | 12 => value.clamp(0.0, 1.0),
        9 => value.clamp(0.0, MAX_PRE_DELAY_MS),
        11 => f32::from(value >= 0.5),
        _ => return false,
    };
    true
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

/// Orthonormal 8x8 Walsh-Hadamard transform (`1/sqrt(8) * H_8`).
#[inline]
fn scatter_hadamard8(x: [f32; NUM_CHANNELS]) -> [f32; NUM_CHANNELS] {
    // Stage 1: pairs
    let a0 = x[0] + x[1];
    let a1 = x[0] - x[1];
    let a2 = x[2] + x[3];
    let a3 = x[2] - x[3];
    let a4 = x[4] + x[5];
    let a5 = x[4] - x[5];
    let a6 = x[6] + x[7];
    let a7 = x[6] - x[7];
    // Stage 2: quads
    let b0 = a0 + a2;
    let b1 = a1 + a3;
    let b2 = a0 - a2;
    let b3 = a1 - a3;
    let b4 = a4 + a6;
    let b5 = a5 + a7;
    let b6 = a4 - a6;
    let b7 = a5 - a7;
    // Stage 3: octet with 1/sqrt(8) = 0.35355339
    const INV_SQRT8: f32 = std::f32::consts::FRAC_1_SQRT_2 * 0.5;
    [
        (b0 + b4) * INV_SQRT8,
        (b1 + b5) * INV_SQRT8,
        (b2 + b6) * INV_SQRT8,
        (b3 + b7) * INV_SQRT8,
        (b0 - b4) * INV_SQRT8,
        (b1 - b5) * INV_SQRT8,
        (b2 - b6) * INV_SQRT8,
        (b3 - b7) * INV_SQRT8,
    ]
}

/// Orthonormal 8x8 Householder reflection (`I - (2/8) 1 1^T`, negated for warmth).
#[inline]
fn scatter_householder8(x: [f32; NUM_CHANNELS]) -> [f32; NUM_CHANNELS] {
    let sum = x[0] + x[1] + x[2] + x[3] + x[4] + x[5] + x[6] + x[7];
    let factor = 0.25 * sum;
    [
        factor - x[0],
        factor - x[1],
        factor - x[2],
        factor - x[3],
        factor - x[4],
        factor - x[5],
        factor - x[6],
        factor - x[7],
    ]
}

/// Orthonormal Figure-8 Plate topology: two 4x4 Hadamard tanks cross-coupled
/// with a 45-degree orthogonal Givens rotation + alternating polarity flips.
#[inline]
fn scatter_plate_fig8(x: [f32; NUM_CHANNELS]) -> [f32; NUM_CHANNELS] {
    let h4 = |a: f32, b: f32, c: f32, d: f32| -> [f32; 4] {
        let p = a + b;
        let q = a - b;
        let r = c + d;
        let s = c - d;
        [0.5 * (p + r), 0.5 * (q + s), 0.5 * (p - r), 0.5 * (q - s)]
    };
    let u = h4(x[0], x[2], x[4], x[6]);
    let v = h4(x[1], x[3], x[5], x[7]);
    // Strictly orthonormal 45-degree Givens coupling between the two rotated halves:
    // each (u[k], v[(k+1)%4]) pair is rotated once -> ||out||^2 == ||u||^2 + ||v||^2 == ||x||^2.
    const C: f32 = std::f32::consts::FRAC_1_SQRT_2;
    [
        (u[0] + v[1]) * C,
        (u[0] - v[1]) * C,
        (u[1] + v[2]) * C,
        (u[1] - v[2]) * C,
        (u[2] + v[3]) * C,
        (u[2] - v[3]) * C,
        (u[3] + v[0]) * C,
        (u[3] - v[0]) * C,
    ]
}

#[inline]
fn soft_ceiling(x: f32) -> f32 {
    // Transparent linear region up to +-2.5, smoothly saturates toward +-4.0 so
    // external high-gain inserts or infinite freeze can never diverge.
    let ax = x.abs();
    if ax <= 2.5 {
        x
    } else {
        let excess = (ax - 2.5) * 0.666_666_7;
        x.signum() * (2.5 + 1.5 * excess.tanh())
    }
}

pub struct FdnTank {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    // Smoothed controls
    size: f32,
    pre_delay_ms: f32,
    mod_depth: f32,
    insert_mix: f32,
    freeze_amt: f32,
    mix: f32,
    smooth: f32,
    // Pre-delay stereo ring
    pre_l: Vec<f32>,
    pre_r: Vec<f32>,
    pre_mask: usize,
    pre_write: usize,
    // 8 FDN delay rings
    rings: [Vec<f32>; NUM_CHANNELS],
    masks: [usize; NUM_CHANNELS],
    writes: [usize; NUM_CHANNELS],
    // Per-channel 3-band damping 1-pole states (high-damp LP & low-shelf LP)
    hi_lp: [f32; NUM_CHANNELS],
    lo_lp: [f32; NUM_CHANNELS],
    // Per-channel 5 Hz DC blocker state
    dc_x: [f32; NUM_CHANNELS],
    dc_y: [f32; NUM_CHANNELS],
    dc_r: f32,
    // 8-phase quadrature LFO master phase
    lfo_phase: f64,
}

impl FdnTank {
    pub fn new(sample_rate: f32, initial: [f32; PARAM_COUNT]) -> Self {
        let sr = sample_rate.max(1.0);
        let pre_min = ((f64::from(MAX_PRE_DELAY_MS) * 0.001 * f64::from(sr)).ceil() as usize) + 16;
        let pre_cap = pre_min.next_power_of_two().max(64);

        let rings: [Vec<f32>; NUM_CHANNELS] = std::array::from_fn(|ch| {
            let max_ms = BASE_DELAY_MS[ch] * f64::from(MAX_SIZE) + MAX_MOD_MS + 4.0;
            let min_cap = ((max_ms * 0.001 * f64::from(sr)).ceil() as usize) + 16;
            let cap = min_cap.next_power_of_two().max(128);
            vec![0.0f32; cap]
        });
        let masks: [usize; NUM_CHANNELS] = std::array::from_fn(|ch| rings[ch].len() - 1);

        let smooth = 1.0 - (-1.0 / (0.020 * sr)).exp();
        let dc_r = 1.0 - (std::f32::consts::TAU * 5.0 / sr).min(0.1);

        let mut target = DEFAULTS;
        for (i, &v) in initial.iter().enumerate() {
            let _ = set_value(&mut target, i as u32, v);
        }

        Self {
            sample_rate: sr,
            target,
            size: target[2],
            pre_delay_ms: target[9],
            mod_depth: target[8],
            insert_mix: target[10],
            freeze_amt: target[11],
            mix: target[12],
            smooth,
            pre_l: vec![0.0; pre_cap],
            pre_r: vec![0.0; pre_cap],
            pre_mask: pre_cap - 1,
            pre_write: 0,
            rings,
            masks,
            writes: [0; NUM_CHANNELS],
            hi_lp: [0.0; NUM_CHANNELS],
            lo_lp: [0.0; NUM_CHANNELS],
            dc_x: [0.0; NUM_CHANNELS],
            dc_y: [0.0; NUM_CHANNELS],
            dc_r,
            lfo_phase: 0.0,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.pre_l.fill(0.0);
        self.pre_r.fill(0.0);
        self.pre_write = 0;
        for ch in 0..NUM_CHANNELS {
            self.rings[ch].fill(0.0);
            self.writes[ch] = 0;
            self.hi_lp[ch] = 0.0;
            self.lo_lp[ch] = 0.0;
            self.dc_x[ch] = 0.0;
            self.dc_y[ch] = 0.0;
        }
        self.lfo_phase = 0.0;
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if self.pre_l.len() != previous.pre_l.len() {
            return false;
        }
        for ch in 0..NUM_CHANNELS {
            if self.rings[ch].len() != previous.rings[ch].len() {
                return false;
            }
        }
        self.pre_l.copy_from_slice(&previous.pre_l);
        self.pre_r.copy_from_slice(&previous.pre_r);
        self.pre_write = previous.pre_write;
        for ch in 0..NUM_CHANNELS {
            self.rings[ch].copy_from_slice(&previous.rings[ch]);
        }
        self.writes = previous.writes;
        self.hi_lp = previous.hi_lp;
        self.lo_lp = previous.lo_lp;
        self.dc_x = previous.dc_x;
        self.dc_y = previous.dc_y;
        self.lfo_phase = previous.lfo_phase;
        true
    }

    /// Processes stereo `input` plus optional stereo external feedback `insert`
    /// into main `output` (dry/wet blended) and optional 100%-wet `send` tap.
    pub fn process_planar(
        &mut self,
        input: [&[f32]; 2],
        insert: Option<[&[f32]; 2]>,
        output: [&mut [f32]; 2],
        mut send: Option<[&mut [f32]; 2]>,
    ) {
        let frames = output[0].len().min(output[1].len());
        let sr = f64::from(self.sample_rate);
        let ms_to_samp = sr * 0.001;
        let pre_max = (self.pre_l.len() - 4) as f64;

        let topology = (self.target[0].round() as usize).min(NUM_TOPOLOGIES - 1);
        let decay_sec = f64::from(self.target[1].max(0.15));
        let high_mult = f64::from(self.target[4].clamp(0.1, 1.0));
        let bass_mult = f64::from(self.target[6].clamp(0.5, 2.0));
        let mod_inc = TAU * f64::from(self.target[7]) / sr;

        // 1-pole LP coefficients for per-channel 3-band damping filters.
        let hi_a =
            (-TAU * f64::from(self.target[3].min(self.sample_rate * 0.45)) / sr).exp() as f32;
        let lo_a =
            (-TAU * f64::from(self.target[5].min(self.sample_rate * 0.45)) / sr).exp() as f32;
        let hi_b = 1.0 - hi_a;
        let lo_b = 1.0 - lo_a;

        let t_size = self.target[2];
        let t_pre = self.target[9];
        let t_mod = self.target[8];
        let t_ins = self.target[10];
        let t_frz = self.target[11];
        let t_mix = self.target[12];

        let [in_l, in_r] = input;
        let [out_l, out_r] = output;

        // Precompute Jot per-channel gains for the current block (recomputed if size changes significantly).
        let compute_gains = |sz: f64| -> (
            [f32; NUM_CHANNELS],
            [f32; NUM_CHANNELS],
            [f32; NUM_CHANNELS],
        ) {
            let mut g_mid = [0.0f32; NUM_CHANNELS];
            let mut g_hi = [0.0f32; NUM_CHANNELS];
            let mut g_lo = [0.0f32; NUM_CHANNELS];
            for ch in 0..NUM_CHANNELS {
                let len_sec = BASE_DELAY_MS[ch] * sz * 0.001;
                let gm = 10.0f64.powf(-3.0 * len_sec / decay_sec).min(0.9995);
                let gh = 10.0f64
                    .powf(-3.0 * len_sec / (decay_sec * high_mult))
                    .min(gm);
                let gl = 10.0f64
                    .powf(-3.0 * len_sec / (decay_sec * bass_mult))
                    .min(0.9995);
                g_mid[ch] = gm as f32;
                g_hi[ch] = gh as f32;
                g_lo[ch] = gl as f32;
            }
            (g_mid, g_hi, g_lo)
        };

        let mut cached_size = self.size;
        let (mut g_mid, mut g_hi, mut g_lo) = compute_gains(f64::from(cached_size));

        for i in 0..frames {
            self.size += (t_size - self.size) * self.smooth;
            self.pre_delay_ms += (t_pre - self.pre_delay_ms) * self.smooth;
            self.mod_depth += (t_mod - self.mod_depth) * self.smooth;
            self.insert_mix += (t_ins - self.insert_mix) * self.smooth;
            self.freeze_amt += (t_frz - self.freeze_amt) * self.smooth;
            self.mix += (t_mix - self.mix) * self.smooth;

            if (self.size - cached_size).abs() > 0.0005 {
                cached_size = self.size;
                (g_mid, g_hi, g_lo) = compute_gains(f64::from(cached_size));
            }

            let xl = in_l.get(i).copied().unwrap_or(0.0);
            let xr = in_r.get(i).copied().unwrap_or(0.0);

            // Stereo pre-delay line
            self.pre_l[self.pre_write] = xl;
            self.pre_r[self.pre_write] = xr;
            let pre_samp = (f64::from(self.pre_delay_ms) * ms_to_samp).clamp(0.0, pre_max);
            let (inj_l, inj_r) = if pre_samp < 0.5 {
                (xl, xr)
            } else {
                let pw = self.pre_write as f64;
                (
                    read_cubic(&self.pre_l, self.pre_mask, pw - pre_samp),
                    read_cubic(&self.pre_r, self.pre_mask, pw - pre_samp),
                )
            };
            self.pre_write = (self.pre_write + 1) & self.pre_mask;

            // Read all 8 modulated cubic-Hermite delay lines
            let mod_samp = f64::from(self.mod_depth) * MAX_MOD_MS * ms_to_samp;
            let size_f = f64::from(self.size);
            let mut taps = [0.0f32; NUM_CHANNELS];
            for ch in 0..NUM_CHANNELS {
                let phase = self.lfo_phase + (ch as f64) * (TAU / NUM_CHANNELS as f64);
                let lfo = phase.sin() * mod_samp;
                let max_d = (self.rings[ch].len() - 4) as f64;
                let d = (BASE_DELAY_MS[ch] * size_f * ms_to_samp + lfo).clamp(2.0, max_d);
                taps[ch] = read_cubic(&self.rings[ch], self.masks[ch], self.writes[ch] as f64 - d);
            }

            // Orthonormal stereo tap extraction (norm = 1.0 per channel)
            let wet_l = 0.5
                * (taps[0] * INJECT_L_SIGNS[0]
                    + taps[2] * INJECT_L_SIGNS[1]
                    + taps[4] * INJECT_L_SIGNS[2]
                    + taps[6] * INJECT_L_SIGNS[3]);
            let wet_r = 0.5
                * (taps[1] * INJECT_R_SIGNS[0]
                    + taps[3] * INJECT_R_SIGNS[1]
                    + taps[5] * INJECT_R_SIGNS[2]
                    + taps[7] * INJECT_R_SIGNS[3]);

            if let Some(ref mut send_bus) = send {
                if i < send_bus[0].len() {
                    send_bus[0][i] = wet_l;
                }
                if i < send_bus[1].len() {
                    send_bus[1][i] = wet_r;
                }
            }

            // Scatter through selected orthonormal matrix
            let mut fb = match topology {
                1 => scatter_householder8(taps),
                2 => scatter_plate_fig8(taps),
                _ => scatter_hadamard8(taps),
            };

            // Energy-preserving external feedback insert blend (e.g., pitchShifter -> Shimmer!)
            let ins_m = self.insert_mix;
            if ins_m > 1e-5
                && let Some([ins_l_buf, ins_r_buf]) = insert
            {
                let il = ins_l_buf.get(i).copied().unwrap_or(0.0);
                let ir = ins_r_buf.get(i).copied().unwrap_or(0.0);
                let keep = 1.0 - ins_m;
                for k in 0..4 {
                    fb[2 * k] = keep * fb[2 * k] + ins_m * il * INJECT_L_SIGNS[k];
                    fb[2 * k + 1] = keep * fb[2 * k + 1] + ins_m * ir * INJECT_R_SIGNS[k];
                }
            }

            // Apply per-channel Jot 3-band decay + freeze + DC blocker + input injection
            let frz = self.freeze_amt;
            let live = 1.0 - frz;
            // Scale dry input into 8 channels (`0.5` -> total injected norm matches stereo input)
            let in_scale = 0.5 * live;

            for ch in 0..NUM_CHANNELS {
                let s = fb[ch];
                // Passive 3-band Jot damping filter
                let hi_state = hi_b * s + hi_a * self.hi_lp[ch];
                self.hi_lp[ch] = hi_state;
                let lo_state = lo_b * s + lo_a * self.lo_lp[ch];
                self.lo_lp[ch] = lo_state;

                let damped = g_hi[ch] * s
                    + (g_mid[ch] - g_hi[ch]) * hi_state
                    + (g_lo[ch] - g_mid[ch]) * lo_state;

                // Smooth crossfade to lossless unity feedback during Freeze
                let rec = damped * live + s * frz;

                // 5 Hz DC blocker
                let dc = rec - self.dc_x[ch] + self.dc_r * self.dc_y[ch];
                self.dc_x[ch] = rec;
                self.dc_y[ch] = dc;

                let dry_inj = if (ch & 1) == 0 {
                    inj_l * INJECT_L_SIGNS[ch / 2] * in_scale
                } else {
                    inj_r * INJECT_R_SIGNS[ch / 2] * in_scale
                };

                self.rings[ch][self.writes[ch]] = soft_ceiling(dc + dry_inj);
                self.writes[ch] = (self.writes[ch] + 1) & self.masks[ch];
            }

            let dry_g = 1.0 - self.mix;
            out_l[i] = xl * dry_g + wet_l * self.mix;
            out_r[i] = xr * dry_g + wet_r * self.mix;

            self.lfo_phase += mod_inc;
            if self.lfo_phase >= TAU {
                self.lfo_phase -= TAU;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Measures acoustic RT60 (T30 extrapolated from -5 dB to -35 dB on the
    /// Schroeder backward-integrated energy decay curve).
    fn measure_rt60_sec(decay_sec: f32, size: f32, topology: f32) -> f32 {
        let sr = 48_000.0;
        let mut init = DEFAULTS;
        init[0] = topology;
        init[1] = decay_sec;
        init[2] = size;
        init[4] = 1.0; // flat HF for pure broadband RT60 check
        init[6] = 1.0; // flat LF for pure broadband RT60 check
        init[8] = 0.0; // deterministic modulation off
        init[12] = 1.0; // 100% wet
        let mut tank = FdnTank::new(sr, init);

        let total = (sr * (decay_sec * 1.4).max(2.0)) as usize;
        let mut imp = vec![0.0f32; total];
        imp[0] = 1.0;
        let mut out_l = vec![0.0f32; total];
        let mut out_r = vec![0.0f32; total];
        tank.process_planar([&imp, &imp], None, [&mut out_l, &mut out_r], None);

        // Schroeder backward integration of stereo energy
        let mut edc = vec![0.0f64; total];
        let mut acc = 0.0f64;
        for i in (0..total).rev() {
            acc += f64::from(out_l[i]).powi(2) + f64::from(out_r[i]).powi(2);
            edc[i] = acc;
        }
        let e0 = edc[0].max(1e-20);
        let idx_m5 = edc
            .iter()
            .position(|&e| 10.0 * (e / e0).log10() <= -5.0)
            .expect("must cross -5 dB");
        let idx_m35 = edc
            .iter()
            .position(|&e| 10.0 * (e / e0).log10() <= -35.0)
            .expect("must cross -35 dB");
        2.0 * (idx_m35 - idx_m5) as f32 / sr
    }

    #[test]
    fn fdn_tank_obeys_jot_rt60_law_and_decouples_size_from_decay() {
        let rt_small = measure_rt60_sec(2.0, 0.5, 0.0);
        let rt_large = measure_rt60_sec(2.0, 2.0, 0.0);
        let rt_plate = measure_rt60_sec(1.5, 1.0, 2.0);

        assert!(
            (rt_small - 2.0).abs() < 0.25,
            "Hadamard size=0.5 target 2.0s RT60: measured {rt_small:.3}s"
        );
        assert!(
            (rt_large - 2.0).abs() < 0.25,
            "Hadamard size=2.0 target 2.0s RT60: measured {rt_large:.3}s"
        );
        assert!(
            (rt_small - rt_large).abs() < 0.20,
            "Size must be decoupled from RT60: size=0.5->{rt_small:.3}s vs size=2.0->{rt_large:.3}s"
        );
        assert!(
            (rt_plate - 1.5).abs() < 0.25,
            "Plate Figure-8 target 1.5s RT60: measured {rt_plate:.3}s"
        );
    }

    #[test]
    fn fdn_tank_external_insert_and_freeze_stay_stable_and_audible() {
        let sr = 48_000.0;
        let mut init = DEFAULTS;
        init[1] = 4.0;
        init[10] = 0.5; // 50% external insert
        init[12] = 1.0;
        let mut tank = FdnTank::new(sr, init);

        let n = 48_000;
        let mut burst = vec![0.0f32; n];
        for (i, s) in burst.iter_mut().take(480).enumerate() {
            // 10 ms 440 Hz tone burst (realistic pluck/hit energy)
            let env = 1.0 - (i as f32 / 480.0);
            *s = 0.7 * env * (std::f32::consts::TAU * 440.0 * i as f32 / sr).sin();
        }
        let mut out_l = vec![0.0f32; n];
        let mut out_r = vec![0.0f32; n];
        let mut send_l = vec![0.0f32; n];
        let mut send_r = vec![0.0f32; n];

        // Feed a soft-saturated 1-block delayed external insert and verify finite lush sustain
        let mut prev_l = vec![0.0f32; 128];
        let mut prev_r = vec![0.0f32; 128];
        for start in (0..n).step_by(128) {
            let end = (start + 128).min(n);
            let len = end - start;
            tank.process_planar(
                [&burst[start..end], &burst[start..end]],
                Some([&prev_l[..len], &prev_r[..len]]),
                [&mut out_l[start..end], &mut out_r[start..end]],
                Some([&mut send_l[start..end], &mut send_r[start..end]]),
            );
            for k in 0..len {
                prev_l[k] = (send_l[start + k] * 1.2).tanh();
                prev_r[k] = (send_r[start + k] * 1.2).tanh();
            }
        }
        assert!(out_l.iter().all(|s| s.is_finite() && s.abs() < 4.5));
        let late_rms = (out_l[24_000..].iter().map(|s| s * s).sum::<f32>() / 24_000.0).sqrt();
        assert!(
            late_rms > 0.005,
            "expected lush sustained tail, got {late_rms}"
        );

        // Now freeze for 2 seconds and confirm energy sustains without drifting or exploding
        tank.set_parameter(11, 1.0);
        let zeros = vec![0.0f32; 48_000];
        let mut frz_l = vec![0.0f32; 48_000];
        let mut frz_r = vec![0.0f32; 48_000];
        tank.process_planar([&zeros, &zeros], None, [&mut frz_l, &mut frz_r], None);
        assert!(frz_l.iter().all(|s| s.is_finite() && s.abs() < 4.5));
        let frz_end_rms = (frz_l[36_000..].iter().map(|s| s * s).sum::<f32>() / 12_000.0).sqrt();
        assert!(
            frz_end_rms > 0.002,
            "freeze must sustain indefinitely, got {frz_end_rms}"
        );
    }
}
