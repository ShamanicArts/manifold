//! Studio-grade 8-channel Feedback Delay Network reverb tank (`FdnTank`).
//!
//! Designed as the acoustic heart of Manifold's composable reverb engine:
//! - 8 mutually-prime cubic-Hermite fractional delay lines with 8-phase
//!   quadrature LFO modulation + organic per-channel random-walk `drift`.
//! - 3 selectable strictly-orthonormal scattering topologies:
//!   - `0: Hadamard` (orthonormal 8x8 Walsh-Hadamard butterfly — lush halls/chambers)
//!   - `1: Householder` (smooth diagonal-dominant reflection matrix — warm rooms)
//!   - `2: Plate` (figure-8 coupled dual 4x4 Hadamard loop — dense EMT-style plate)
//! - Exact Jot RT60 decay law: `g_i = 10^(-3 * L_i(size, warp) / (T60 * sr))`,
//!   completely decoupling both room `size` and delay-distribution `warp` from `decaySec`.
//! - Lossless per-channel internal Schroeder allpass diffusion (`tankDiffuse`)
//!   for Lexicon/VintageVerb blooming density inside the tank itself.
//! - Unconditionally passive 3-band decay shaping per channel (`highDampHz` +
//!   `highMult`, `lowCrossHz` + `bassMult`).
//! - Built-in M/S stereo `width` (`0..2`) and input-triggered dynamic `ducking` (`0..1`).
//! - Open stereo feedback loop port (`send` output + `insert` input with
//!   energy-preserving `insertMix`), letting any Manifold FX run live inside the
//!   FDN feedback loop without breaking RT60 stability.
//! - Click-free infinite `freeze` with DC blocker and soft safety ceiling.
//! - Zero heap allocations in `process`.

use std::f64::consts::TAU;

pub const PARAM_COUNT: usize = 18;
pub const NUM_CHANNELS: usize = 8;
pub const NUM_TOPOLOGIES: usize = 3;
const MAX_SIZE: f32 = 3.0;
const MAX_PRE_DELAY_MS: f32 = 250.0;
const MAX_MOD_MS: f64 = 2.4;
const WARP_PIVOT_MS: f64 = 55.0;

/// Mutually prime / exponentially spread base tank lengths in milliseconds (`size = 1.0, warp = 0.0`).
const BASE_DELAY_MS: [f64; NUM_CHANNELS] = [31.13, 37.97, 45.19, 53.47, 62.69, 71.87, 81.91, 91.27];

/// Mutually prime internal structural allpass lengths (ms) per channel for `tankDiffuse`.
const TANK_AP_MS: [f64; NUM_CHANNELS] = [2.71, 3.53, 4.39, 5.23, 6.31, 7.43, 8.59, 9.77];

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
    0.0,    // 13: warp (-1..1: modal spacing compress..stretch)
    0.0,    // 14: tankDiffuse (0..1: internal lossless allpass diffusion per line)
    0.2,    // 15: drift (0..1: organic per-channel random-walk mod chaos)
    1.0,    // 16: width (0..2: M/S stereo width on wet tail)
    0.0,    // 17: ducking (0..1: input-triggered dynamic wet tail ducking)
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
        8 | 10 | 12 | 14 | 15 | 17 => value.clamp(0.0, 1.0),
        9 => value.clamp(0.0, MAX_PRE_DELAY_MS),
        11 => f32::from(value >= 0.5),
        13 => value.clamp(-1.0, 1.0),
        16 => value.clamp(0.0, 2.0),
        _ => return false,
    };
    true
}

#[inline]
fn warped_delay_ms(ch: usize, size: f64, warp: f64) -> f64 {
    let ratio = BASE_DELAY_MS[ch] / WARP_PIVOT_MS;
    let exp = 1.0 + 0.85 * warp.clamp(-1.0, 1.0);
    WARP_PIVOT_MS * ratio.powf(exp) * size
}

use manifold_node::dsp_math::read_cubic_delay;

#[inline]
fn next_bipolar_noise(state: &mut u32) -> f32 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = x;
    // Map u32 to [-1.0, 1.0]
    (x as f32) * (2.0 / u32::MAX as f32) - 1.0
}

/// Orthonormal 8x8 Walsh-Hadamard transform (`1/sqrt(8) * H_8`).
#[inline]
fn scatter_hadamard8(x: [f32; NUM_CHANNELS]) -> [f32; NUM_CHANNELS] {
    let a0 = x[0] + x[1];
    let a1 = x[0] - x[1];
    let a2 = x[2] + x[3];
    let a3 = x[2] - x[3];
    let a4 = x[4] + x[5];
    let a5 = x[4] - x[5];
    let a6 = x[6] + x[7];
    let a7 = x[6] - x[7];
    let b0 = a0 + a2;
    let b1 = a1 + a3;
    let b2 = a0 - a2;
    let b3 = a1 - a3;
    let b4 = a4 + a6;
    let b5 = a5 + a7;
    let b6 = a4 - a6;
    let b7 = a5 - a7;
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
/// with a strictly orthonormal 45-degree Givens rotation.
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
    let ax = x.abs();
    if ax <= 2.5 {
        x
    } else {
        let excess = (ax - 2.5) * 0.666_666_7;
        x.signum() * (2.5 + 1.5 * manifold_node::dsp_math::fast_tanh(excess))
    }
}

pub struct FdnTank {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    // Smoothed controls
    size: f32,
    warp: f32,
    tank_diffuse: f32,
    pre_delay_ms: f32,
    mod_depth: f32,
    drift: f32,
    width: f32,
    ducking: f32,
    insert_mix: f32,
    freeze_amt: f32,
    mix: f32,
    smooth: f32,
    // Pre-delay stereo ring
    pre_l: Vec<f32>,
    pre_r: Vec<f32>,
    pre_mask: usize,
    pre_write: usize,
    // 8 FDN delay rings (sized for max size + max positive warp)
    rings: [Vec<f32>; NUM_CHANNELS],
    masks: [usize; NUM_CHANNELS],
    writes: [usize; NUM_CHANNELS],
    // 8 lossless internal structural Schroeder allpass rings (`tankDiffuse`)
    ap_rings: [Vec<f32>; NUM_CHANNELS],
    ap_writes: [usize; NUM_CHANNELS],
    // Per-channel 3-band damping 1-pole states
    hi_lp: [f32; NUM_CHANNELS],
    lo_lp: [f32; NUM_CHANNELS],
    // Per-channel 5 Hz DC blocker state
    dc_x: [f32; NUM_CHANNELS],
    dc_y: [f32; NUM_CHANNELS],
    dc_r: f32,
    // 8-phase quadrature LFO + per-channel organic drift random walk
    lfo_phase: f64,
    rng: [u32; NUM_CHANNELS],
    wander_lp1: [f32; NUM_CHANNELS],
    wander_lp2: [f32; NUM_CHANNELS],
    wander_k: f32,
    // Input-triggered dynamic ducking envelope follower
    duck_env: f32,
    duck_atk: f32,
    duck_rel: f32,
    // Cached Jot decay gains and damping filter coeffs (recomputed only on param change)
    cache_size: f32,
    cache_warp: f32,
    cache_decay: f32,
    cache_hi_mult: f32,
    cache_lo_mult: f32,
    cache_hi_hz: f32,
    cache_lo_hz: f32,
    cache_len_ms: [f64; NUM_CHANNELS],
    cache_g_mid: [f32; NUM_CHANNELS],
    cache_g_hi: [f32; NUM_CHANNELS],
    cache_g_lo: [f32; NUM_CHANNELS],
    cache_hi_a: f32,
    cache_lo_a: f32,
    tank_active: bool,
    silent_samples: usize,
}

impl FdnTank {
    pub fn new(sample_rate: f32, initial: [f32; PARAM_COUNT]) -> Self {
        let sr = sample_rate.max(1.0);
        let pre_min = ((f64::from(MAX_PRE_DELAY_MS) * 0.001 * f64::from(sr)).ceil() as usize) + 16;
        let pre_cap = pre_min.next_power_of_two().max(64);

        let rings: [Vec<f32>; NUM_CHANNELS] = std::array::from_fn(|ch| {
            let max_ms = warped_delay_ms(ch, f64::from(MAX_SIZE), 1.0).max(warped_delay_ms(
                ch,
                f64::from(MAX_SIZE),
                -1.0,
            )) + MAX_MOD_MS
                + 6.0;
            let min_cap = ((max_ms * 0.001 * f64::from(sr)).ceil() as usize) + 16;
            let cap = min_cap.next_power_of_two().max(128);
            vec![0.0f32; cap]
        });
        let masks: [usize; NUM_CHANNELS] = std::array::from_fn(|ch| rings[ch].len() - 1);

        let ap_rings: [Vec<f32>; NUM_CHANNELS] = std::array::from_fn(|ch| {
            let len = ((TANK_AP_MS[ch] * 0.001 * f64::from(sr)).round() as usize).max(16);
            vec![0.0f32; len]
        });

        let smooth = 1.0 - (-1.0 / (0.020 * sr)).exp();
        let dc_r = 1.0 - (std::f32::consts::TAU * 5.0 / sr).min(0.1);
        let wander_k = (std::f64::consts::TAU * 0.65 / f64::from(sr)).min(0.05) as f32;
        let duck_atk = 1.0 - (-1.0 / (0.008 * sr)).exp();
        let duck_rel = 1.0 - (-1.0 / (0.220 * sr)).exp();

        let mut target = DEFAULTS;
        for (i, &v) in initial.iter().enumerate() {
            let _ = set_value(&mut target, i as u32, v);
        }

        Self {
            sample_rate: sr,
            target,
            size: target[2],
            warp: target[13],
            tank_diffuse: target[14],
            pre_delay_ms: target[9],
            mod_depth: target[8],
            drift: target[15],
            width: target[16],
            ducking: target[17],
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
            ap_rings,
            ap_writes: [0; NUM_CHANNELS],
            hi_lp: [0.0; NUM_CHANNELS],
            lo_lp: [0.0; NUM_CHANNELS],
            dc_x: [0.0; NUM_CHANNELS],
            dc_y: [0.0; NUM_CHANNELS],
            dc_r,
            lfo_phase: 0.0,
            rng: [
                0x1357_9BDF,
                0x2468_ACE1,
                0x369C_F258,
                0x48BF_159D,
                0x5AE3_7C11,
                0x6C05_9E23,
                0x7E27_B045,
                0x8049_D267,
            ],
            wander_lp1: [0.0; NUM_CHANNELS],
            wander_lp2: [0.0; NUM_CHANNELS],
            wander_k,
            duck_env: 0.0,
            duck_atk,
            duck_rel,
            cache_size: f32::NAN,
            cache_warp: f32::NAN,
            cache_decay: f32::NAN,
            cache_hi_mult: f32::NAN,
            cache_lo_mult: f32::NAN,
            cache_hi_hz: f32::NAN,
            cache_lo_hz: f32::NAN,
            cache_len_ms: [0.0; NUM_CHANNELS],
            cache_g_mid: [0.0; NUM_CHANNELS],
            cache_g_hi: [0.0; NUM_CHANNELS],
            cache_g_lo: [0.0; NUM_CHANNELS],
            cache_hi_a: 0.0,
            cache_lo_a: 0.0,
            tank_active: false,
            silent_samples: 0,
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
            self.ap_rings[ch].fill(0.0);
            self.ap_writes[ch] = 0;
            self.hi_lp[ch] = 0.0;
            self.lo_lp[ch] = 0.0;
            self.dc_x[ch] = 0.0;
            self.dc_y[ch] = 0.0;
            self.wander_lp1[ch] = 0.0;
            self.wander_lp2[ch] = 0.0;
        }
        self.lfo_phase = 0.0;
        self.duck_env = 0.0;
        self.size = self.target[2];
        self.warp = self.target[13];
        self.tank_diffuse = self.target[14];
        self.pre_delay_ms = self.target[9];
        self.mod_depth = self.target[8];
        self.drift = self.target[15];
        self.width = self.target[16];
        self.ducking = self.target[17];
        self.insert_mix = self.target[10];
        self.freeze_amt = self.target[11];
        self.mix = self.target[12];
        self.tank_active = false;
        self.silent_samples = 0;
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if self.pre_l.len() != previous.pre_l.len() {
            return false;
        }
        for ch in 0..NUM_CHANNELS {
            if self.rings[ch].len() != previous.rings[ch].len()
                || self.ap_rings[ch].len() != previous.ap_rings[ch].len()
            {
                return false;
            }
        }
        self.pre_l.copy_from_slice(&previous.pre_l);
        self.pre_r.copy_from_slice(&previous.pre_r);
        self.pre_write = previous.pre_write;
        for ch in 0..NUM_CHANNELS {
            self.rings[ch].copy_from_slice(&previous.rings[ch]);
            self.ap_rings[ch].copy_from_slice(&previous.ap_rings[ch]);
        }
        self.writes = previous.writes;
        self.ap_writes = previous.ap_writes;
        self.hi_lp = previous.hi_lp;
        self.lo_lp = previous.lo_lp;
        self.dc_x = previous.dc_x;
        self.dc_y = previous.dc_y;
        self.lfo_phase = previous.lfo_phase;
        self.rng = previous.rng;
        self.wander_lp1 = previous.wander_lp1;
        self.wander_lp2 = previous.wander_lp2;
        self.duck_env = previous.duck_env;
        self.tank_active = previous.tank_active;
        self.silent_samples = previous.silent_samples;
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
        let decay_sec_f32 = self.target[1].max(0.15);
        let decay_sec = f64::from(decay_sec_f32);
        let high_mult_f32 = self.target[4].clamp(0.1, 1.0);
        let high_mult = f64::from(high_mult_f32);
        let bass_mult_f32 = self.target[6].clamp(0.5, 2.0);
        let bass_mult = f64::from(bass_mult_f32);
        let hi_hz = self.target[3].min(self.sample_rate * 0.45);
        let lo_hz = self.target[5].min(self.sample_rate * 0.45);
        let mod_inc = TAU * f64::from(self.target[7]) / sr;

        if self.cache_hi_hz.is_nan() || (hi_hz - self.cache_hi_hz).abs() > 1e-4 {
            self.cache_hi_a = (-TAU * f64::from(hi_hz) / sr).exp() as f32;
            self.cache_hi_hz = hi_hz;
        }
        if self.cache_lo_hz.is_nan() || (lo_hz - self.cache_lo_hz).abs() > 1e-4 {
            self.cache_lo_a = (-TAU * f64::from(lo_hz) / sr).exp() as f32;
            self.cache_lo_hz = lo_hz;
        }
        let hi_a = self.cache_hi_a;
        let lo_a = self.cache_lo_a;
        let hi_b = 1.0 - hi_a;
        let lo_b = 1.0 - lo_a;

        let t_size = self.target[2];
        let t_warp = self.target[13];
        let t_tdiff = self.target[14];
        let t_pre = self.target[9];
        let t_mod = self.target[8];
        let t_drift = self.target[15];
        let t_width = self.target[16];
        let t_duck = self.target[17];
        let t_ins = self.target[10];
        let t_frz = self.target[11];
        let t_mix = self.target[12];

        let [in_l, in_r] = input;
        let [out_l, out_r] = output;

        // Silent-tank sleep check: skip the 8-channel FDN butterfly, cubic delay reads,
        // Schroeder allpasses, and drift generators when input is silent and the tank
        // has no live tail energy.
        let mut in_peak = 0.0f32;
        for i in 0..frames {
            let xl = in_l.get(i).copied().unwrap_or(0.0).abs();
            let xr = in_r.get(i).copied().unwrap_or(0.0).abs();
            let p = xl.max(xr);
            if p > in_peak {
                in_peak = p;
            }
        }
        let mut ins_peak = 0.0f32;
        if t_ins > 1e-5
            && let Some([il, ir]) = insert
        {
            for i in 0..frames {
                let p = il
                    .get(i)
                    .copied()
                    .unwrap_or(0.0)
                    .abs()
                    .max(ir.get(i).copied().unwrap_or(0.0).abs());
                if p > ins_peak {
                    ins_peak = p;
                }
            }
        }
        // Fast dry bypass when wet mix is settled at 0 and neither freeze nor external insert loop is active.
        if t_mix <= 1e-5
            && self.mix <= 1e-5
            && t_frz < 0.5
            && self.freeze_amt < 1e-4
            && t_ins <= 1e-5
            && self.insert_mix <= 1e-5
        {
            if self.tank_active {
                self.reset();
            }
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
            if let Some(ref mut send_bus) = send {
                let n0 = frames.min(send_bus[0].len());
                let n1 = frames.min(send_bus[1].len());
                send_bus[0][..n0].fill(0.0);
                send_bus[1][..n1].fill(0.0);
            }
            self.size = t_size;
            self.warp = t_warp;
            self.tank_diffuse = t_tdiff;
            self.pre_delay_ms = t_pre;
            self.mod_depth = t_mod;
            self.drift = t_drift;
            self.width = t_width;
            self.ducking = t_duck;
            self.insert_mix = t_ins;
            self.freeze_amt = t_frz;
            self.mix = t_mix;
            self.lfo_phase = (self.lfo_phase + mod_inc * frames as f64) % TAU;
            return;
        }
        if in_peak > 1e-7 || ins_peak > 1e-7 || t_frz >= 0.5 || self.freeze_amt > 1e-4 {
            self.tank_active = true;
            self.silent_samples = 0;
        }
        if !self.tank_active {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            if let Some(ref mut send_bus) = send {
                let n0 = frames.min(send_bus[0].len());
                let n1 = frames.min(send_bus[1].len());
                send_bus[0][..n0].fill(0.0);
                send_bus[1][..n1].fill(0.0);
            }
            self.size = t_size;
            self.warp = t_warp;
            self.tank_diffuse = t_tdiff;
            self.pre_delay_ms = t_pre;
            self.mod_depth = t_mod;
            self.drift = t_drift;
            self.width = t_width;
            self.ducking = t_duck;
            self.insert_mix = t_ins;
            self.freeze_amt = t_frz;
            self.mix = t_mix;
            self.duck_env = 0.0;
            self.lfo_phase = (self.lfo_phase + mod_inc * frames as f64) % TAU;
            return;
        }

        let refresh_gains = |sz: f64,
                             wp: f64,
                             len_ms: &mut [f64; NUM_CHANNELS],
                             g_mid: &mut [f32; NUM_CHANNELS],
                             g_hi: &mut [f32; NUM_CHANNELS],
                             g_lo: &mut [f32; NUM_CHANNELS]| {
            for ch in 0..NUM_CHANNELS {
                let ms = warped_delay_ms(ch, sz, wp);
                len_ms[ch] = ms;
                let len_sec = ms * 0.001;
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
        };

        if self.cache_size.is_nan()
            || (self.size - self.cache_size).abs() > 0.0005
            || (self.warp - self.cache_warp).abs() > 0.0005
            || (decay_sec_f32 - self.cache_decay).abs() > 1e-4
            || (high_mult_f32 - self.cache_hi_mult).abs() > 1e-4
            || (bass_mult_f32 - self.cache_lo_mult).abs() > 1e-4
        {
            self.cache_size = self.size;
            self.cache_warp = self.warp;
            self.cache_decay = decay_sec_f32;
            self.cache_hi_mult = high_mult_f32;
            self.cache_lo_mult = bass_mult_f32;
            refresh_gains(
                f64::from(self.cache_size),
                f64::from(self.cache_warp),
                &mut self.cache_len_ms,
                &mut self.cache_g_mid,
                &mut self.cache_g_hi,
                &mut self.cache_g_lo,
            );
        }

        let mut len_ms = self.cache_len_ms;
        let mut g_mid = self.cache_g_mid;
        let mut g_hi = self.cache_g_hi;
        let mut g_lo = self.cache_g_lo;

        let wk = self.wander_k;
        // Compensate 2-pole LP RMS attenuation on white noise so wander sits near +-0.9.
        let wander_gain = 18.0f32;

        // Single rotating quadrature phasor gives all 8 evenly-spaced (45°) LFO phases
        // with zero per-sample trig calls.
        let (mut lfo_s, mut lfo_c) = self.lfo_phase.sin_cos();
        let (rot_s, rot_c) = mod_inc.sin_cos();
        const INV_SQRT_2: f64 = std::f64::consts::FRAC_1_SQRT_2;

        let smooth_needed = (t_size - self.size).abs() > 1e-6
            || (t_warp - self.warp).abs() > 1e-6
            || (t_tdiff - self.tank_diffuse).abs() > 1e-6
            || (t_pre - self.pre_delay_ms).abs() > 1e-5
            || (t_mod - self.mod_depth).abs() > 1e-6
            || (t_drift - self.drift).abs() > 1e-6
            || (t_width - self.width).abs() > 1e-6
            || (t_duck - self.ducking).abs() > 1e-6
            || (t_ins - self.insert_mix).abs() > 1e-6
            || (t_frz - self.freeze_amt).abs() > 1e-6
            || (t_mix - self.mix).abs() > 1e-6;

        for i in 0..frames {
            if smooth_needed {
                self.size += (t_size - self.size) * self.smooth;
                self.warp += (t_warp - self.warp) * self.smooth;
                self.tank_diffuse += (t_tdiff - self.tank_diffuse) * self.smooth;
                self.pre_delay_ms += (t_pre - self.pre_delay_ms) * self.smooth;
                self.mod_depth += (t_mod - self.mod_depth) * self.smooth;
                self.drift += (t_drift - self.drift) * self.smooth;
                self.width += (t_width - self.width) * self.smooth;
                self.ducking += (t_duck - self.ducking) * self.smooth;
                self.insert_mix += (t_ins - self.insert_mix) * self.smooth;
                self.freeze_amt += (t_frz - self.freeze_amt) * self.smooth;
                self.mix += (t_mix - self.mix) * self.smooth;

                if (self.size - self.cache_size).abs() > 0.0005
                    || (self.warp - self.cache_warp).abs() > 0.0005
                {
                    self.cache_size = self.size;
                    self.cache_warp = self.warp;
                    refresh_gains(
                        f64::from(self.cache_size),
                        f64::from(self.cache_warp),
                        &mut len_ms,
                        &mut g_mid,
                        &mut g_hi,
                        &mut g_lo,
                    );
                }
            }

            let xl = in_l.get(i).copied().unwrap_or(0.0);
            let xr = in_r.get(i).copied().unwrap_or(0.0);

            // Input-triggered envelope follower for dynamic wet tail ducking
            let peak_in = xl.abs().max(xr.abs());
            let env_coeff = if peak_in > self.duck_env {
                self.duck_atk
            } else {
                self.duck_rel
            };
            self.duck_env += (peak_in - self.duck_env) * env_coeff;
            let duck_gain = if self.ducking > 1e-4 {
                1.0 / (1.0 + self.ducking * 14.0 * self.duck_env)
            } else {
                1.0
            };

            // Stereo pre-delay line
            self.pre_l[self.pre_write] = xl;
            self.pre_r[self.pre_write] = xr;
            let pre_samp = (self.pre_delay_ms * ms_to_samp as f32).clamp(0.0, pre_max as f32);
            let (inj_l, inj_r) = if pre_samp < 0.5 {
                (xl, xr)
            } else {
                (
                    read_cubic_delay(&self.pre_l, self.pre_mask, self.pre_write, pre_samp),
                    read_cubic_delay(&self.pre_r, self.pre_mask, self.pre_write, pre_samp),
                )
            };
            self.pre_write = (self.pre_write + 1) & self.pre_mask;

            // Read all 8 modulated cubic-Hermite delay lines (+ organic random-walk drift)
            let mod_samp = f64::from(self.mod_depth) * MAX_MOD_MS * ms_to_samp;
            let drift_f = f64::from(self.drift);
            let ap_g = self.tank_diffuse * 0.65;
            let d1 = (lfo_s + lfo_c) * INV_SQRT_2;
            let d2 = (lfo_c - lfo_s) * INV_SQRT_2;
            let lfo_vals = [lfo_s, d1, lfo_c, d2, -lfo_s, -d1, -lfo_c, -d2];
            let next_c = lfo_c * rot_c - lfo_s * rot_s;
            let next_s = lfo_s * rot_c + lfo_c * rot_s;
            lfo_c = next_c;
            lfo_s = next_s;
            let mut taps = [0.0f32; NUM_CHANNELS];
            for ch in 0..NUM_CHANNELS {
                let mut mod_val = lfo_vals[ch];
                if drift_f > 1e-4 {
                    let n = next_bipolar_noise(&mut self.rng[ch]);
                    self.wander_lp1[ch] += (n - self.wander_lp1[ch]) * wk;
                    self.wander_lp2[ch] += (self.wander_lp1[ch] - self.wander_lp2[ch]) * wk;
                    let w = f64::from((self.wander_lp2[ch] * wander_gain).clamp(-1.0, 1.0));
                    mod_val = (mod_val * (1.0 - 0.5 * drift_f) + w * drift_f).clamp(-1.0, 1.0);
                }
                let lfo = mod_val * mod_samp;
                let max_d = (self.rings[ch].len() - 4) as f32;
                let d = ((len_ms[ch] * ms_to_samp + lfo) as f32).clamp(2.0, max_d);
                let mut tap = read_cubic_delay(&self.rings[ch], self.masks[ch], self.writes[ch], d);

                // Optional lossless internal Schroeder allpass diffusion inside the tank loop
                if ap_g > 1e-4 {
                    let ap_w = self.ap_writes[ch];
                    let ap_d = self.ap_rings[ch][ap_w];
                    let v = tap - ap_g * ap_d;
                    let y = ap_g * v + ap_d;
                    self.ap_rings[ch][ap_w] = v;
                    self.ap_writes[ch] = if ap_w + 1 == self.ap_rings[ch].len() {
                        0
                    } else {
                        ap_w + 1
                    };
                    tap = y;
                }
                taps[ch] = tap;
            }

            // Orthonormal stereo tap extraction (norm = 1.0 per channel)
            let raw_l = 0.5
                * (taps[0] * INJECT_L_SIGNS[0]
                    + taps[2] * INJECT_L_SIGNS[1]
                    + taps[4] * INJECT_L_SIGNS[2]
                    + taps[6] * INJECT_L_SIGNS[3]);
            let raw_r = 0.5
                * (taps[1] * INJECT_R_SIGNS[0]
                    + taps[3] * INJECT_R_SIGNS[1]
                    + taps[5] * INJECT_R_SIGNS[2]
                    + taps[7] * INJECT_R_SIGNS[3]);

            if let Some(ref mut send_bus) = send {
                if i < send_bus[0].len() {
                    send_bus[0][i] = raw_l;
                }
                if i < send_bus[1].len() {
                    send_bus[1][i] = raw_r;
                }
            }

            // Apply M/S width + dynamic ducking on wet main output
            let mid = 0.5 * (raw_l + raw_r);
            let side = 0.5 * (raw_l - raw_r) * self.width;
            let wet_l = (mid + side) * duck_gain;
            let wet_r = (mid - side) * duck_gain;

            // Scatter through selected orthonormal matrix
            let mut fb = match topology {
                1 => scatter_householder8(taps),
                2 => scatter_plate_fig8(taps),
                _ => scatter_hadamard8(taps),
            };

            // Energy-preserving external feedback insert blend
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

            // Per-channel Jot 3-band decay + freeze + DC blocker + input injection
            let frz = self.freeze_amt;
            let live = 1.0 - frz;
            let in_scale = 0.5 * live;

            for ch in 0..NUM_CHANNELS {
                let s = fb[ch];
                let hi_state = hi_b * s + hi_a * self.hi_lp[ch];
                self.hi_lp[ch] = hi_state;
                let lo_state = lo_b * s + lo_a * self.lo_lp[ch];
                self.lo_lp[ch] = lo_state;

                let damped = g_hi[ch] * s
                    + (g_mid[ch] - g_hi[ch]) * hi_state
                    + (g_lo[ch] - g_mid[ch]) * lo_state;

                let rec = damped * live + s * frz;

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
        }
        self.cache_len_ms = len_ms;
        self.cache_g_mid = g_mid;
        self.cache_g_hi = g_hi;
        self.cache_g_lo = g_lo;
        self.lfo_phase = (self.lfo_phase + mod_inc * frames as f64) % TAU;

        if in_peak <= 1e-7 && ins_peak <= 1e-7 && t_frz < 0.5 && self.freeze_amt <= 1e-4 {
            let mut wet_peak = 0.0f32;
            for i in 0..frames {
                let p = out_l[i].abs().max(out_r[i].abs());
                if p > wet_peak {
                    wet_peak = p;
                }
            }
            let state_peak = self
                .hi_lp
                .iter()
                .chain(self.lo_lp.iter())
                .chain(self.dc_y.iter())
                .fold(0.0f32, |m, &v| m.max(v.abs()));
            if wet_peak < 1e-7 && state_peak < 1e-7 {
                self.silent_samples += frames;
                let max_ring_ms = len_ms.iter().copied().fold(0.0f64, f64::max)
                    + f64::from(self.pre_delay_ms)
                    + 20.0;
                let flush_samples = (max_ring_ms * 0.001 * sr) as usize + 128;
                if self.silent_samples > flush_samples {
                    self.pre_l.fill(0.0);
                    self.pre_r.fill(0.0);
                    for ch in 0..NUM_CHANNELS {
                        self.rings[ch].fill(0.0);
                        self.ap_rings[ch].fill(0.0);
                    }
                    self.hi_lp = [0.0; NUM_CHANNELS];
                    self.lo_lp = [0.0; NUM_CHANNELS];
                    self.dc_x = [0.0; NUM_CHANNELS];
                    self.dc_y = [0.0; NUM_CHANNELS];
                    self.duck_env = 0.0;
                    self.tank_active = false;
                }
            } else {
                self.silent_samples = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure_rt60_sec(decay_sec: f32, size: f32, topology: f32, warp: f32, tdiff: f32) -> f32 {
        let sr = 48_000.0;
        let mut init = DEFAULTS;
        init[0] = topology;
        init[1] = decay_sec;
        init[2] = size;
        init[4] = 1.0;
        init[6] = 1.0;
        init[8] = 0.0;
        init[12] = 1.0;
        init[13] = warp;
        init[14] = tdiff;
        init[15] = 0.0;
        let mut tank = FdnTank::new(sr, init);

        let total = (sr * (decay_sec * 1.4).max(2.0)) as usize;
        let mut imp = vec![0.0f32; total];
        imp[0] = 1.0;
        let mut out_l = vec![0.0f32; total];
        let mut out_r = vec![0.0f32; total];
        tank.process_planar([&imp, &imp], None, [&mut out_l, &mut out_r], None);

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
    fn fdn_tank_obeys_jot_rt60_law_across_size_warp_and_internal_diffusion() {
        let rt_small = measure_rt60_sec(2.0, 0.5, 0.0, 0.0, 0.0);
        let rt_large = measure_rt60_sec(2.0, 2.0, 0.0, 0.0, 0.0);
        let rt_warped = measure_rt60_sec(2.0, 1.0, 0.0, 0.9, 0.0);
        let rt_diffused = measure_rt60_sec(2.0, 1.0, 0.0, 0.0, 0.85);
        let rt_plate = measure_rt60_sec(1.5, 1.0, 2.0, 0.0, 0.5);

        assert!((rt_small - 2.0).abs() < 0.25, "size=0.5: {rt_small:.3}s");
        assert!((rt_large - 2.0).abs() < 0.25, "size=2.0: {rt_large:.3}s");
        assert!(
            (rt_warped - 2.0).abs() < 0.30,
            "warp=+0.9 must preserve Jot RT60: {rt_warped:.3}s"
        );
        assert!(
            (rt_diffused - 2.0).abs() < 0.30,
            "lossless tankDiffuse=0.85 must preserve Jot RT60: {rt_diffused:.3}s"
        );
        assert!((rt_plate - 1.5).abs() < 0.25, "plate: {rt_plate:.3}s");
    }

    #[test]
    fn fdn_tank_width_and_ducking_shape_wet_tail() {
        let sr = 48_000.0;
        // 1) Width = 0 collapses stereo tank to pure mono (L == R)
        let mut init = DEFAULTS;
        init[12] = 1.0;
        init[16] = 0.0; // mono width
        let mut mono_tank = FdnTank::new(sr, init);
        let n = 12_000;
        let mut in_l = vec![0.0f32; n];
        let in_r = vec![0.0f32; n];
        in_l[0] = 1.0; // asymmetric left-only impulse
        let mut out_l = vec![0.0f32; n];
        let mut out_r = vec![0.0f32; n];
        mono_tank.process_planar([&in_l, &in_r], None, [&mut out_l, &mut out_r], None);
        let max_side = out_l
            .iter()
            .zip(&out_r)
            .map(|(l, r)| (l - r).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_side < 1e-6,
            "width=0 must collapse wet tail to mono, got {max_side}"
        );

        // 2) Ducking = 1 attenuates wet tail during loud sustained input vs ducking = 0
        let mut init_no_duck = DEFAULTS;
        init_no_duck[12] = 1.0;
        init_no_duck[17] = 0.0;
        let mut init_duck = init_no_duck;
        init_duck[17] = 1.0;
        let mut t0 = FdnTank::new(sr, init_no_duck);
        let mut t1 = FdnTank::new(sr, init_duck);

        let m = 24_000;
        let tone: Vec<f32> = (0..m)
            .map(|i| 0.7 * (std::f32::consts::TAU * 220.0 * i as f32 / sr).sin())
            .collect();
        let mut l0 = vec![0.0f32; m];
        let mut r0 = vec![0.0f32; m];
        let mut l1 = vec![0.0f32; m];
        let mut r1 = vec![0.0f32; m];
        t0.process_planar([&tone, &tone], None, [&mut l0, &mut r0], None);
        t1.process_planar([&tone, &tone], None, [&mut l1, &mut r1], None);
        let rms0 = (l0[12_000..].iter().map(|s| s * s).sum::<f32>() / 12_000.0).sqrt();
        let rms1 = (l1[12_000..].iter().map(|s| s * s).sum::<f32>() / 12_000.0).sqrt();
        assert!(
            rms1 < rms0 * 0.25,
            "ducking=1.0 must strongly duck wet tail during loud input: unducked={rms0}, ducked={rms1}"
        );
    }

    #[test]
    fn fdn_tank_external_insert_and_freeze_stay_stable_and_audible() {
        let sr = 48_000.0;
        let mut init = DEFAULTS;
        init[1] = 4.0;
        init[10] = 0.5;
        init[12] = 1.0;
        let mut tank = FdnTank::new(sr, init);

        let n = 48_000;
        let mut burst = vec![0.0f32; n];
        for (i, s) in burst.iter_mut().take(480).enumerate() {
            let env = 1.0 - (i as f32 / 480.0);
            *s = 0.7 * env * (std::f32::consts::TAU * 440.0 * i as f32 / sr).sin();
        }
        let mut out_l = vec![0.0f32; n];
        let mut out_r = vec![0.0f32; n];
        let mut send_l = vec![0.0f32; n];
        let mut send_r = vec![0.0f32; n];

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
