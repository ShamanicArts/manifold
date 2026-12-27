//! 3-band Linkwitz-Riley 4th-order (LR4, 24 dB/oct) multiband upward & downward
//! dynamics processor (OTT sound-design compression + mastering multiband).
//!
//! Phase-coherent LR4 crossovers split stereo input into Low, Mid, and High bands
//! whose linear sum reconstructs flat magnitude (`0 dB` ripple). Each band runs an
//! independent RMS/peak detector with simultaneous downward compression and OTT
//! upward expansion, per-band makeup gain, and parallel wet/dry mix.

use std::f32::consts::{PI, SQRT_2};

pub const PARAM_LOW_XOVER_HZ: u32 = 0;
pub const PARAM_HIGH_XOVER_HZ: u32 = 1;
pub const PARAM_THRESHOLD_DB: u32 = 2;
pub const PARAM_DOWN_RATIO: u32 = 3;
pub const PARAM_UP_DEPTH: u32 = 4; // 0..1 OTT upward compression depth
pub const PARAM_ATTACK_MS: u32 = 5;
pub const PARAM_RELEASE_MS: u32 = 6;
pub const PARAM_LOW_GAIN_DB: u32 = 7;
pub const PARAM_MID_GAIN_DB: u32 = 8;
pub const PARAM_HIGH_GAIN_DB: u32 = 9;
pub const PARAM_MIX: u32 = 10;

/// Pure read-only query returning the effective LR4 crossover cutoff (Hz) applied by
/// [`MultibandDynamics`] at `sample_rate_hz` (clamped internally to `[25.0, 0.45 * sr]`
/// with `sr = sample_rate_hz.max(8_000.0)`), without mutating or writing back the
/// authoritative descriptor target parameter. Returns `None` on non-finite or `<= 0` inputs.
pub fn effective_crossover_hz(requested_hz: f32, sample_rate_hz: f32) -> Option<f32> {
    if !requested_hz.is_finite()
        || !sample_rate_hz.is_finite()
        || requested_hz <= 0.0
        || sample_rate_hz <= 0.0
    {
        return None;
    }
    let sr = sample_rate_hz.max(8_000.0);
    Some(requested_hz.clamp(25.0, sr * 0.45))
}

#[derive(Clone, Copy)]
struct Biquad2 {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: [f32; 2],
    z2: [f32; 2],
}

impl Biquad2 {
    fn new() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: [0.0; 2],
            z2: [0.0; 2],
        }
    }

    fn reset(&mut self) {
        self.z1 = [0.0; 2];
        self.z2 = [0.0; 2];
    }

    #[inline]
    fn flush_denormals(&mut self) {
        for ch in 0..2 {
            self.z1[ch] = manifold_node::dsp_math::flush_denormal(self.z1[ch]);
            self.z2[ch] = manifold_node::dsp_math::flush_denormal(self.z2[ch]);
        }
    }

    #[inline]
    fn is_silent(&self) -> bool {
        self.z1[0].abs() < 1e-7
            && self.z1[1].abs() < 1e-7
            && self.z2[0].abs() < 1e-7
            && self.z2[1].abs() < 1e-7
    }

    fn set_butterworth_lp(&mut self, sr: f32, freq: f32) {
        let w0 = 2.0 * PI * freq.clamp(25.0, sr * 0.45) / sr;
        let (s, c) = w0.sin_cos();
        let alpha = s / SQRT_2;
        let inv = 1.0 / (1.0 + alpha);
        self.b0 = ((1.0 - c) * 0.5) * inv;
        self.b1 = (1.0 - c) * inv;
        self.b2 = self.b0;
        self.a1 = (-2.0 * c) * inv;
        self.a2 = (1.0 - alpha) * inv;
    }

    fn set_butterworth_hp(&mut self, sr: f32, freq: f32) {
        let w0 = 2.0 * PI * freq.clamp(25.0, sr * 0.45) / sr;
        let (s, c) = w0.sin_cos();
        let alpha = s / SQRT_2;
        let inv = 1.0 / (1.0 + alpha);
        self.b0 = ((1.0 + c) * 0.5) * inv;
        self.b1 = -(1.0 + c) * inv;
        self.b2 = self.b0;
        self.a1 = (-2.0 * c) * inv;
        self.a2 = (1.0 - alpha) * inv;
    }

    /// All-pass with the phase of an LR4 crossover's summed outputs.
    fn set_crossover_phase(&mut self, sr: f32, freq: f32) {
        self.set_butterworth_lp(sr, freq);
        self.b0 = self.a2;
        self.b1 = self.a1;
        self.b2 = 1.0;
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let yl = self.b0 * l + self.z1[0];
        self.z1[0] = self.b1 * l - self.a1 * yl + self.z2[0];
        self.z2[0] = self.b2 * l - self.a2 * yl;
        let yr = self.b0 * r + self.z1[1];
        self.z1[1] = self.b1 * r - self.a1 * yr + self.z2[1];
        self.z2[1] = self.b2 * r - self.a2 * yr;
        (yl, yr)
    }
}

/// Cascaded 2x Butterworth = Linkwitz-Riley 4th-order (in-phase at crossover!)
struct Lr4Split {
    lp1: Biquad2,
    lp2: Biquad2,
    hp1: Biquad2,
    hp2: Biquad2,
}

impl Lr4Split {
    fn new(sr: f32, freq: f32) -> Self {
        let mut s = Self {
            lp1: Biquad2::new(),
            lp2: Biquad2::new(),
            hp1: Biquad2::new(),
            hp2: Biquad2::new(),
        };
        s.set_freq(sr, freq);
        s
    }

    fn set_freq(&mut self, sr: f32, freq: f32) {
        self.lp1.set_butterworth_lp(sr, freq);
        self.lp2.set_butterworth_lp(sr, freq);
        self.hp1.set_butterworth_hp(sr, freq);
        self.hp2.set_butterworth_hp(sr, freq);
    }

    fn reset(&mut self) {
        self.lp1.reset();
        self.lp2.reset();
        self.hp1.reset();
        self.hp2.reset();
    }

    #[inline]
    fn flush_denormals(&mut self) {
        self.lp1.flush_denormals();
        self.lp2.flush_denormals();
        self.hp1.flush_denormals();
        self.hp2.flush_denormals();
    }

    #[inline]
    fn is_silent(&self) -> bool {
        self.lp1.is_silent() && self.lp2.is_silent() && self.hp1.is_silent() && self.hp2.is_silent()
    }

    #[inline]
    fn split(&mut self, l: f32, r: f32) -> ((f32, f32), (f32, f32)) {
        let (ll1, lr1) = self.lp1.process(l, r);
        let lo = self.lp2.process(ll1, lr1);
        let (hl1, hr1) = self.hp1.process(l, r);
        let hi = self.hp2.process(hl1, hr1);
        (lo, hi)
    }
}

pub struct MultibandDynamics {
    sample_rate: f32,
    low_xover_hz: f32,
    high_xover_hz: f32,
    threshold_db: f32,
    down_ratio: f32,
    up_depth: f32,
    attack_ms: f32,
    release_ms: f32,
    band_gains_db: [f32; 3],
    mix: f32,

    xover_lo: Lr4Split,
    xover_hi: Lr4Split,
    /// Gives the low band the phase the upper crossover gives the other two, so
    /// the three sum flat wherever the crossovers sit.
    low_phase: Biquad2,
    env: [f32; 3],
    gr_db: [f32; 3],
    atk_coeff: f32,
    rel_coeff: f32,
    band_lin: [f32; 3],
    // Smoothed parameter state to eliminate block-edge clicks on threshold/band-gain/mix moves
    cur_threshold_db: f32,
    cur_down_ratio: f32,
    cur_up_depth: f32,
    cur_band_lin: [f32; 3],
    cur_mix: f32,
    param_smooth: f32,
    primed: bool,
    quality_tier: u8,
    eco_gain: [f32; 3],
}

impl MultibandDynamics {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let atk_coeff = 1.0 - (-1.0 / ((8.0 * 0.001) * sr).max(1.0)).exp();
        let rel_coeff = 1.0 - (-1.0 / ((90.0 * 0.001) * sr).max(1.0)).exp();
        let param_smooth = 1.0 - (-1.0 / ((6.0 * 0.001) * sr).max(1.0)).exp();
        let mut low_phase = Biquad2::new();
        low_phase.set_crossover_phase(sr, 2_500.0);
        Self {
            sample_rate: sr,
            low_xover_hz: 160.0,
            high_xover_hz: 2_500.0,
            threshold_db: -18.0,
            down_ratio: 4.0,
            up_depth: 0.35,
            attack_ms: 8.0,
            release_ms: 90.0,
            band_gains_db: [0.0; 3],
            mix: 1.0,
            xover_lo: Lr4Split::new(sr, 160.0),
            xover_hi: Lr4Split::new(sr, 2_500.0),
            low_phase,
            env: [1e-5; 3],
            gr_db: [0.0; 3],
            atk_coeff,
            rel_coeff,
            band_lin: [1.0; 3],
            cur_threshold_db: -18.0,
            cur_down_ratio: 4.0,
            cur_up_depth: 0.35,
            cur_band_lin: [1.0; 3],
            cur_mix: 1.0,
            param_smooth,
            primed: false,
            quality_tier: 0,
            eco_gain: [1.0; 3],
        }
    }

    /// Set the active per-block quality tier (`0` = Studio, `1` = Live, `2` = Eco).
    /// Zero-PDC-jump: LR4 crossovers stay identical across all tiers; Eco evaluates
    /// log/exp dynamics gain once per 8-sample control sub-block with linear gain ramping.
    #[inline]
    pub fn set_quality_tier(&mut self, tier: u8) {
        self.quality_tier = tier;
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_LOW_XOVER_HZ => {
                self.low_xover_hz = value.clamp(60.0, 600.0);
                self.xover_lo.set_freq(self.sample_rate, self.low_xover_hz);
            }
            PARAM_HIGH_XOVER_HZ => {
                self.high_xover_hz = value.clamp(900.0, 9_000.0);
                self.xover_hi.set_freq(self.sample_rate, self.high_xover_hz);
                self.low_phase
                    .set_crossover_phase(self.sample_rate, self.high_xover_hz);
            }
            PARAM_THRESHOLD_DB => self.threshold_db = value.clamp(-48.0, 0.0),
            PARAM_DOWN_RATIO => self.down_ratio = value.clamp(1.0, 20.0),
            PARAM_UP_DEPTH => self.up_depth = value.clamp(0.0, 1.0),
            PARAM_ATTACK_MS => {
                self.attack_ms = value.clamp(0.5, 100.0);
                self.atk_coeff =
                    1.0 - (-1.0 / ((self.attack_ms * 0.001) * self.sample_rate).max(1.0)).exp();
            }
            PARAM_RELEASE_MS => {
                self.release_ms = value.clamp(10.0, 800.0);
                self.rel_coeff =
                    1.0 - (-1.0 / ((self.release_ms * 0.001) * self.sample_rate).max(1.0)).exp();
            }
            PARAM_LOW_GAIN_DB => {
                self.band_gains_db[0] = value.clamp(-18.0, 18.0);
                self.band_lin[0] = 10.0_f32.powf(self.band_gains_db[0] / 20.0);
            }
            PARAM_MID_GAIN_DB => {
                self.band_gains_db[1] = value.clamp(-18.0, 18.0);
                self.band_lin[1] = 10.0_f32.powf(self.band_gains_db[1] / 20.0);
            }
            PARAM_HIGH_GAIN_DB => {
                self.band_gains_db[2] = value.clamp(-18.0, 18.0);
                self.band_lin[2] = 10.0_f32.powf(self.band_gains_db[2] / 20.0);
            }
            PARAM_MIX => self.mix = value.clamp(0.0, 1.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_LOW_XOVER_HZ => self.low_xover_hz,
            PARAM_HIGH_XOVER_HZ => self.high_xover_hz,
            PARAM_THRESHOLD_DB => self.threshold_db,
            PARAM_DOWN_RATIO => self.down_ratio,
            PARAM_UP_DEPTH => self.up_depth,
            PARAM_ATTACK_MS => self.attack_ms,
            PARAM_RELEASE_MS => self.release_ms,
            PARAM_LOW_GAIN_DB => self.band_gains_db[0],
            PARAM_MID_GAIN_DB => self.band_gains_db[1],
            PARAM_HIGH_GAIN_DB => self.band_gains_db[2],
            PARAM_MIX => self.mix,
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        self.xover_lo.reset();
        self.xover_hi.reset();
        self.low_phase.reset();
        self.env = [1e-5; 3];
        self.gr_db = [0.0; 3];
        self.cur_threshold_db = self.threshold_db;
        self.cur_down_ratio = self.down_ratio;
        self.cur_up_depth = self.up_depth;
        self.cur_band_lin = self.band_lin;
        self.cur_mix = self.mix;
        self.primed = false;
        self.eco_gain = [1.0; 3];
    }

    pub fn meter(&self, band: usize) -> Option<f32> {
        self.gr_db.get(band).copied()
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let frames = input[0]
            .len()
            .min(input[1].len())
            .min(output[0].len())
            .min(output[1].len());
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;

        // Snap smoothed state on the very first block after new()/reset() so
        // pre-playback parameter configuration starts cleanly with zero startup ramp.
        if !self.primed {
            self.cur_threshold_db = self.threshold_db;
            self.cur_down_ratio = self.down_ratio;
            self.cur_up_depth = self.up_depth;
            self.cur_band_lin = self.band_lin;
            self.cur_mix = self.mix;
            self.primed = true;
        }

        // Fast dry bypass when wet mix is 0 (and smoothed mix has settled).
        if self.mix <= 1e-5 && self.cur_mix <= 1e-5 {
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
            self.gr_db = [0.0; 3];
            self.cur_threshold_db = self.threshold_db;
            self.cur_down_ratio = self.down_ratio;
            self.cur_up_depth = self.up_depth;
            self.cur_band_lin = self.band_lin;
            self.cur_mix = 0.0;
            self.eco_gain = [1.0; 3];
            return;
        }

        // Silent-sleep when input and LR4 crossover states are quiet.
        if self.xover_lo.is_silent()
            && self.xover_hi.is_silent()
            && self.low_phase.is_silent()
            && self.env.iter().all(|e| *e <= 2e-5)
        {
            let mut in_peak = 0.0f32;
            for i in 0..frames {
                let a = in_l[i].abs().max(in_r[i].abs());
                if a > in_peak {
                    in_peak = a;
                }
            }
            if in_peak <= 1e-7 {
                out_l[..frames].fill(0.0);
                out_r[..frames].fill(0.0);
                self.gr_db = [0.0; 3];
                self.cur_threshold_db = self.threshold_db;
                self.cur_down_ratio = self.down_ratio;
                self.cur_up_depth = self.up_depth;
                self.cur_band_lin = self.band_lin;
                self.cur_mix = self.mix;
                self.eco_gain = [1.0; 3];
                return;
            }
        }

        let atk = self.atk_coeff;
        let rel = self.rel_coeff;
        let ps = self.param_smooth;
        let tgt_thresh = self.threshold_db;
        let tgt_ratio = self.down_ratio;
        let tgt_up = self.up_depth;
        let tgt_band_lin = self.band_lin;
        let tgt_mix = self.mix;
        let mut gliding = (tgt_thresh - self.cur_threshold_db).abs() > 1e-4
            || (tgt_ratio - self.cur_down_ratio).abs() > 1e-4
            || (tgt_up - self.cur_up_depth).abs() > 1e-5
            || (tgt_mix - self.cur_mix).abs() > 1e-5
            || (tgt_band_lin[0] - self.cur_band_lin[0]).abs() > 1e-5
            || (tgt_band_lin[1] - self.cur_band_lin[1]).abs() > 1e-5
            || (tgt_band_lin[2] - self.cur_band_lin[2]).abs() > 1e-5;
        if !gliding {
            self.cur_threshold_db = tgt_thresh;
            self.cur_down_ratio = tgt_ratio;
            self.cur_up_depth = tgt_up;
            self.cur_band_lin = tgt_band_lin;
            self.cur_mix = tgt_mix;
        }

        if self.quality_tier >= 2 {
            // Eco (tier 2): keep LR4 crossovers 100% phase-coherent and zero-latency,
            // but evaluate per-band log/exp gain reduction once per 8-sample sub-block
            // (~0.17 ms at 48 kHz) and linearly ramp each band's linear gain across the chunk.
            let atk_full = 1.0 - (1.0 - atk).powi(8);
            let rel_full = 1.0 - (1.0 - rel).powi(8);
            let ps_full = 1.0 - (1.0 - ps).powi(8);
            let mut start = 0usize;
            while start < frames {
                let chunk_len = (frames - start).min(8);
                let mut lo_l = [0.0f32; 8];
                let mut lo_r = [0.0f32; 8];
                let mut mid_l = [0.0f32; 8];
                let mut mid_r = [0.0f32; 8];
                let mut hi_l = [0.0f32; 8];
                let mut hi_r = [0.0f32; 8];
                let mut peak = [0.0f32; 3];

                for j in 0..chunk_len {
                    let il = in_l[start + j];
                    let ir = in_r[start + j];
                    let (low_raw, rest) = self.xover_lo.split(il, ir);
                    let (mid, high) = self.xover_hi.split(rest.0, rest.1);
                    let low = self.low_phase.process(low_raw.0, low_raw.1);
                    lo_l[j] = low.0;
                    lo_r[j] = low.1;
                    mid_l[j] = mid.0;
                    mid_r[j] = mid.1;
                    hi_l[j] = high.0;
                    hi_r[j] = high.1;
                    peak[0] = peak[0].max(low.0.abs().max(low.1.abs()));
                    peak[1] = peak[1].max(mid.0.abs().max(mid.1.abs()));
                    peak[2] = peak[2].max(high.0.abs().max(high.1.abs()));
                }

                let (atk_c, rel_c, ps_c) = if chunk_len == 8 {
                    (atk_full, rel_full, ps_full)
                } else {
                    let k = chunk_len as i32;
                    (
                        1.0 - (1.0 - atk).powi(k),
                        1.0 - (1.0 - rel).powi(k),
                        1.0 - (1.0 - ps).powi(k),
                    )
                };
                if gliding {
                    self.cur_threshold_db += (tgt_thresh - self.cur_threshold_db) * ps_c;
                    self.cur_down_ratio += (tgt_ratio - self.cur_down_ratio) * ps_c;
                    self.cur_up_depth += (tgt_up - self.cur_up_depth) * ps_c;
                    self.cur_mix += (tgt_mix - self.cur_mix) * ps_c;
                    #[allow(clippy::needless_range_loop)]
                    for b in 0..3 {
                        self.cur_band_lin[b] += (tgt_band_lin[b] - self.cur_band_lin[b]) * ps_c;
                    }
                }
                let thresh = self.cur_threshold_db;
                let up_thresh = thresh - 14.0;
                let slope_down = 1.0 - 1.0 / self.cur_down_ratio.max(1.0);
                let up_slope = 0.65 * self.cur_up_depth;
                let wet = self.cur_mix;
                let dry = 1.0 - wet;

                let inv_n = 1.0 / chunk_len as f32;
                let mut g_cur = self.eco_gain;
                let mut g_step = [0.0f32; 3];
                #[allow(clippy::needless_range_loop)] // Blood-lowered 3-band dynamics loop
                for b in 0..3 {
                    let det = peak[b];
                    let coeff = if det > self.env[b] { atk_c } else { rel_c };
                    self.env[b] += (det - self.env[b]) * coeff;
                    let lvl_db = manifold_node::dsp_math::fast_lin_to_db(self.env[b].max(1e-5));
                    let gr = if lvl_db > thresh {
                        -(lvl_db - thresh) * slope_down
                    } else if lvl_db < up_thresh && up_slope > 1e-4 {
                        let t = ((lvl_db + 68.0) / 12.0).clamp(0.0, 1.0);
                        let floor_scale = t * t * (3.0 - 2.0 * t);
                        ((up_thresh - lvl_db) * up_slope).min(18.0) * floor_scale
                    } else {
                        0.0
                    };
                    self.gr_db[b] = gr;
                    let target_g = dry
                        + wet * manifold_node::dsp_math::fast_db_to_lin(gr) * self.cur_band_lin[b];
                    g_step[b] = (target_g - g_cur[b]) * inv_n;
                    self.eco_gain[b] = target_g;
                }

                for j in 0..chunk_len {
                    g_cur[0] += g_step[0];
                    g_cur[1] += g_step[1];
                    g_cur[2] += g_step[2];
                    out_l[start + j] =
                        lo_l[j] * g_cur[0] + mid_l[j] * g_cur[1] + hi_l[j] * g_cur[2];
                    out_r[start + j] =
                        lo_r[j] * g_cur[0] + mid_r[j] * g_cur[1] + hi_r[j] * g_cur[2];
                }
                start += chunk_len;
            }
        } else {
            for i in 0..frames {
                if gliding {
                    self.cur_threshold_db += (tgt_thresh - self.cur_threshold_db) * ps;
                    self.cur_down_ratio += (tgt_ratio - self.cur_down_ratio) * ps;
                    self.cur_up_depth += (tgt_up - self.cur_up_depth) * ps;
                    self.cur_mix += (tgt_mix - self.cur_mix) * ps;
                    #[allow(clippy::needless_range_loop)]
                    for b in 0..3 {
                        self.cur_band_lin[b] += (tgt_band_lin[b] - self.cur_band_lin[b]) * ps;
                    }
                    if (tgt_thresh - self.cur_threshold_db).abs() <= 1e-4
                        && (tgt_ratio - self.cur_down_ratio).abs() <= 1e-4
                        && (tgt_up - self.cur_up_depth).abs() <= 1e-5
                        && (tgt_mix - self.cur_mix).abs() <= 1e-5
                        && (tgt_band_lin[0] - self.cur_band_lin[0]).abs() <= 1e-5
                        && (tgt_band_lin[1] - self.cur_band_lin[1]).abs() <= 1e-5
                        && (tgt_band_lin[2] - self.cur_band_lin[2]).abs() <= 1e-5
                    {
                        self.cur_threshold_db = tgt_thresh;
                        self.cur_down_ratio = tgt_ratio;
                        self.cur_up_depth = tgt_up;
                        self.cur_band_lin = tgt_band_lin;
                        self.cur_mix = tgt_mix;
                        gliding = false;
                    }
                }
                let thresh = self.cur_threshold_db;
                let up_thresh = thresh - 14.0;
                let slope_down = 1.0 - 1.0 / self.cur_down_ratio.max(1.0);
                let up_slope = 0.65 * self.cur_up_depth;
                let wet = self.cur_mix;
                let dry = 1.0 - wet;

                let il = in_l[i];
                let ir = in_r[i];

                let (low, rest) = self.xover_lo.split(il, ir);
                let (mid, high) = self.xover_hi.split(rest.0, rest.1);
                let low = self.low_phase.process(low.0, low.1);
                let bands = [low, mid, high];

                let mut sum_l = 0.0f32;
                let mut sum_r = 0.0f32;
                for (b, &(bl, br)) in bands.iter().enumerate() {
                    let det = bl.abs().max(br.abs());
                    let coeff = if det > self.env[b] { atk } else { rel };
                    self.env[b] += (det - self.env[b]) * coeff;
                    let lvl_db = manifold_node::dsp_math::fast_lin_to_db(self.env[b].max(1e-5));

                    let gr = if lvl_db > thresh {
                        -(lvl_db - thresh) * slope_down
                    } else if lvl_db < up_thresh && up_slope > 1e-4 {
                        let t = ((lvl_db + 68.0) / 12.0).clamp(0.0, 1.0);
                        let floor_scale = t * t * (3.0 - 2.0 * t);
                        ((up_thresh - lvl_db) * up_slope).min(18.0) * floor_scale
                    } else {
                        0.0
                    };
                    self.gr_db[b] = gr;
                    // Blend per band, not against the raw input: the crossovers turn the
                    // phase, and a raw dry path would notch around each one.
                    let g = dry
                        + wet * manifold_node::dsp_math::fast_db_to_lin(gr) * self.cur_band_lin[b];
                    sum_l += bl * g;
                    sum_r += br * g;
                }

                out_l[i] = sum_l;
                out_r[i] = sum_r;
            }
            let wet = self.cur_mix;
            let dry = 1.0 - wet;
            #[allow(clippy::needless_range_loop)] // Blood-lowered 3-band Eco gain sync
            for b in 0..3 {
                self.eco_gain[b] = dry
                    + wet
                        * manifold_node::dsp_math::fast_db_to_lin(self.gr_db[b])
                        * self.cur_band_lin[b];
            }
        }
        self.xover_lo.flush_denormals();
        self.xover_hi.flush_denormals();
        self.low_phase.flush_denormals();
        for e in &mut self.env {
            *e = e.max(1e-5);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ott_upward_boosts_quiet_band_and_downward_clamps_loud_band() {
        let mut mb = MultibandDynamics::new(48_000.0);
        mb.set_parameter(PARAM_THRESHOLD_DB, -16.0);
        mb.set_parameter(PARAM_DOWN_RATIO, 8.0);
        mb.set_parameter(PARAM_UP_DEPTH, 0.85);
        let n = 4096usize;
        let quiet: Vec<f32> = (0..n)
            .map(|i| 0.008 * (2.0 * PI * 1_000.0 * i as f32 / 48_000.0).sin())
            .collect();
        let loud: Vec<f32> = (0..n)
            .map(|i| 0.75 * (2.0 * PI * 1_000.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut ol = vec![0.0; n];
        let mut or = vec![0.0; n];
        mb.process_planar([&quiet, &quiet], [&mut ol, &mut or]);
        let quiet_out_rms: f32 = (ol[2048..].iter().map(|v| v * v).sum::<f32>() / 2048.0).sqrt();
        let quiet_in_rms: f32 = (quiet[2048..].iter().map(|v| v * v).sum::<f32>() / 2048.0).sqrt();
        assert!(
            quiet_out_rms > quiet_in_rms * 2.0,
            "OTT upward should lift quiet mid band"
        );

        mb.reset();
        mb.process_planar([&loud, &loud], [&mut ol, &mut or]);
        let loud_out_rms: f32 = (ol[2048..].iter().map(|v| v * v).sum::<f32>() / 2048.0).sqrt();
        let loud_in_rms: f32 = (loud[2048..].iter().map(|v| v * v).sum::<f32>() / 2048.0).sqrt();
        assert!(
            loud_out_rms < loud_in_rms * 0.5,
            "downward should clamp loud mid band"
        );
    }

    #[test]
    fn idle_bands_sum_flat_at_any_mix() {
        for mix in [0.3, 0.5, 1.0] {
            let mut node = MultibandDynamics::new(48_000.0);
            for (id, value) in [
                (PARAM_LOW_XOVER_HZ, 600.0),
                (PARAM_HIGH_XOVER_HZ, 900.0),
                (PARAM_THRESHOLD_DB, 0.0),
                (PARAM_UP_DEPTH, 0.0),
                (PARAM_MIX, mix),
            ] {
                assert!(node.set_parameter(id, value));
            }
            for hz in [300.0f32, 600.0, 735.0, 900.0, 1_500.0] {
                node.reset();
                let dry: Vec<f32> = (0..9_600)
                    .map(|i| 0.25 * (2.0 * PI * hz * i as f32 / 48_000.0).sin())
                    .collect();
                let (mut left, mut right) = (vec![0.0; 9_600], vec![0.0; 9_600]);
                node.process_planar([&dry, &dry], [&mut left, &mut right]);
                let energy = |x: &[f32]| x[4_800..].iter().map(|v| v * v).sum::<f32>();
                let gain_db = 10.0 * (energy(&left) / energy(&dry)).log10();
                assert!(gain_db.abs() < 0.1, "{hz} Hz at mix {mix}: {gain_db} dB");
            }
        }
    }
}
