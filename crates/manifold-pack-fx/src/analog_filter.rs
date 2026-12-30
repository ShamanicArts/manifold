//! Multi-topology Zero-Delay Feedback (ZDF) nonlinear analog & creative voice filter (`AnalogFilter`).
//!
//! 8 voice filter topologies sharing the same 8 parameters and audio-rate `fm` input,
//! with optional 2x/4x/8x oversampling via `pack/filters.rs`:
//! - `0: Ladder24` — Moog 4-pole 24 dB/oct transistor ladder with `bassComp` and
//!   smooth self-oscillation + 24/12 dB `morph`
//! - `1: Diode303` — Acid 303/EMS coupled 4-pole diode ladder with asymmetric squelch
//! - `2: SallenKey` — Korg MS-20 12 dB LP/HP with screaming diode feedback clipping
//! - `3: SemMorph` — Oberheim SEM 12 dB continuous `LP -> Notch -> HP -> BP` morph
//! - `4: CombPlus` — pitch-tuned positive feedback comb with damping LP & saturated feedback
//! - `5: CombMinus` — hollow inverted-polarity comb with damping LP & saturated feedback
//! - `6: Formant` — 3-band parallel vocal formant filter (`A -> E -> I -> O -> U` via `morph`)
//! - `7: RingMod` — audio-rate carrier ring-modulator / AM with resonant sideband sculpt
//!
//! Zero heap allocations in `process`.

use crate::tail::DcBlocker;
use manifold_node::dsp_math::{fast_exp2, fast_sin_unit, fast_tan};
use std::f32::consts::{PI, TAU};

pub const PARAM_COUNT: usize = 8;
pub const NUM_TOPOLOGIES: usize = 8;
const DRY_DELAY_CAP: usize = 64;
const DRY_DELAY_MASK: usize = DRY_DELAY_CAP - 1;
const FM_DELAY_CAP: usize = 32;
const FM_DELAY_MASK: usize = FM_DELAY_CAP - 1;

/// Standard vocal vowel formants (F1, F2, F3 in Hz) for A, E, I, O, U.
const FORMANT_FREQS: [[f32; 3]; 5] = [
    [800.0, 1150.0, 2900.0],
    [400.0, 1700.0, 2600.0],
    [350.0, 1900.0, 2800.0],
    [450.0, 800.0, 2830.0],
    [325.0, 700.0, 2700.0],
];

/// Relative band weights (F1, F2, F3) for A, E, I, O, U.
const FORMANT_GAINS: [[f32; 3]; 5] = [
    [1.00, 0.80, 0.55],
    [1.00, 0.85, 0.55],
    [1.00, 0.75, 0.60],
    [1.00, 0.80, 0.45],
    [1.00, 0.70, 0.40],
];

pub const DEFAULTS: [f32; PARAM_COUNT] = [
    0.0, // 0: topology (0..=7: Ladder24, Diode303, SallenKey, SemMorph, Comb+, Comb-, Formant, RingMod)
    1200.0, // 1: cutoffHz (20..20000)
    0.35, // 2: resonance (0..1.05, self-oscillates >= ~0.95)
    0.0, // 3: driveDb (0..24)
    0.35, // 4: bassComp (0..1)
    0.0, // 5: morph (0..1)
    0.0, // 6: fmDepth (-1..1, +-4 octaves audio-rate FM or external RingMod carrier blend)
    1.0, // 7: mix (0..1)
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
        1 => value.clamp(20.0, 20_000.0),
        2 => value.clamp(0.0, 1.05),
        3 => value.clamp(0.0, 24.0),
        4 | 5 | 7 => value.clamp(0.0, 1.0),
        6 => value.clamp(-1.0, 1.0),
        _ => return false,
    };
    true
}

#[inline]
fn fast_tanh(x: f32) -> f32 {
    // Rational Padé [3/2] tanh approximation: slope 1 at 0, C1-clamped at +-3 -> +-1.
    // ~10x faster than libm tanhf in Wasm with identical warm transistor saturation knee.
    let c = x.clamp(-3.0, 3.0);
    let c2 = c * c;
    c * (27.0 + c2) / (27.0 + 9.0 * c2)
}

/// Division-free C1 cubic soft-clipper (`slope 1` at `0`, exact `±1` for `|x| >= 1.5`).
/// Used only in `Eco (tier 2)` to remove per-stage floating-point divisions while
/// keeping unity small-signal gain and bounded self-oscillation headroom.
#[inline(always)]
fn eco_tanh(x: f32) -> f32 {
    let c = x.clamp(-1.5, 1.5);
    c * (1.0 - 0.148_148_15 * c * c)
}

/// Secant gain `tanh(x) / x` in `(0, 1]` for Mystran's cheap nonlinear ZDF solve.
/// Exact `1.0` at `x = 0` so small-signal cutoff and resonance stay bit-accurate,
/// smoothly compressing each stage's transconductance under hot drive.
#[inline(always)]
fn fast_tanh_gain(x: f32) -> f32 {
    let a = x.abs();
    if a < 1e-4 {
        1.0
    } else if a >= 3.0 {
        1.0 / a
    } else {
        let a2 = a * a;
        (27.0 + a2) / (27.0 + 9.0 * a2)
    }
}

#[derive(Clone, Copy, Default)]
struct ChannelState {
    s: [f32; 4],
    formant_s: [f32; 6],
    comb_damp: f32,
    ring_phase: f32,
    ring_s: [f32; 2],
    ring_fm_act: f32,
}

pub struct AnalogFilter {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    target_drive_gain: f32,
    cutoff_hz: f32,
    resonance: f32,
    drive_gain: f32,
    bass_comp: f32,
    morph: f32,
    fm_depth: f32,
    mix: f32,
    smooth: f32,
    cached_fc: f32,
    cached_g: f32,
    channels: [ChannelState; 2],
    comb_l: Vec<f32>,
    comb_r: Vec<f32>,
    comb_mask: usize,
    comb_write: usize,
    comb_live: usize,
    comb_quiet: usize,
    dc: [DcBlocker; 2],
    // Preallocated zero-alloc delay rings for oversampled dry-path alignment (F01)
    // and upsampled FM side-input phase alignment (F02).
    dry_delay_l: [f32; DRY_DELAY_CAP],
    dry_delay_r: [f32; DRY_DELAY_CAP],
    dry_delay_pos: usize,
    dry_latency: usize,
    fm_delay_l: [f32; FM_DELAY_CAP],
    fm_delay_r: [f32; FM_DELAY_CAP],
    fm_delay_pos: usize,
    quality_tier: u8,
}

impl AnalogFilter {
    pub fn new(sample_rate: f32, initial: [f32; PARAM_COUNT]) -> Self {
        let sr = sample_rate.max(1.0);
        let smooth = (1.0 - (-1.0 / (0.008 * sr)).exp()).clamp(1e-5, 1.0);
        let mut target = DEFAULTS;
        for (i, &v) in initial.iter().enumerate() {
            let _ = set_value(&mut target, i as u32, v);
        }
        let target_drive_gain = 10.0f32.powf(target[3] / 20.0);
        let fc = target[1].clamp(18.0, sr * 0.45);
        let g = (PI * fc / sr).tan();
        let comb_cap = ((sr / 20.0).ceil() as usize + 8)
            .next_power_of_two()
            .clamp(64, 131_072);
        Self {
            sample_rate: sr,
            target,
            target_drive_gain,
            cutoff_hz: target[1],
            resonance: target[2],
            drive_gain: target_drive_gain,
            bass_comp: target[4],
            morph: target[5],
            fm_depth: target[6],
            mix: target[7],
            smooth,
            cached_fc: fc,
            cached_g: g,
            channels: [ChannelState::default(); 2],
            comb_l: vec![0.0; comb_cap],
            comb_r: vec![0.0; comb_cap],
            comb_mask: comb_cap - 1,
            comb_write: 0,
            comb_live: 0,
            comb_quiet: 0,
            dc: [DcBlocker::new(sr, 15.0); 2],
            dry_delay_l: [0.0; DRY_DELAY_CAP],
            dry_delay_r: [0.0; DRY_DELAY_CAP],
            dry_delay_pos: 0,
            dry_latency: 0,
            fm_delay_l: [0.0; FM_DELAY_CAP],
            fm_delay_r: [0.0; FM_DELAY_CAP],
            fm_delay_pos: 0,
            quality_tier: 0,
        }
    }

    /// Set the active per-block quality tier (`0` = Studio, `1` = Live, `2` = Eco).
    /// Zero-PDC-jump: never changes oversampling factor or delay alignment.
    #[inline]
    pub fn set_quality_tier(&mut self, tier: u8) {
        self.quality_tier = tier;
    }

    /// Configure the host-rate dry delay (in samples) matching an enclosing oversampler's
    /// round-trip latency (0 for 1x, 29 for 2x, 36 for 4x, 38 for 8x). Zero allocation.
    pub fn set_dry_latency(&mut self, samples: usize) {
        self.dry_latency = samples.min(DRY_DELAY_CAP - 1);
    }

    /// Push one base-rate stereo dry frame and read the latency-aligned dry frame.
    #[inline]
    pub fn push_read_dry_delay(&mut self, in_l: f32, in_r: f32) -> (f32, f32) {
        if self.dry_latency == 0 {
            return (in_l, in_r);
        }
        let w = self.dry_delay_pos;
        self.dry_delay_l[w] = in_l;
        self.dry_delay_r[w] = in_r;
        let r = (w + DRY_DELAY_CAP - self.dry_latency) & DRY_DELAY_MASK;
        let out = (self.dry_delay_l[r], self.dry_delay_r[r]);
        self.dry_delay_pos = (w + 1) & DRY_DELAY_MASK;
        out
    }

    /// Push one base-rate stereo FM side-input frame into the alignment ring.
    #[inline]
    pub fn push_fm(&mut self, fm_l: f32, fm_r: f32) {
        let w = self.fm_delay_pos;
        self.fm_delay_l[w] = fm_l;
        self.fm_delay_r[w] = fm_r;
        self.fm_delay_pos = (w + 1) & FM_DELAY_MASK;
    }

    /// Read the FM side-input aligned to oversampled substep `sub_idx` (`0..os_factor`)
    /// entering the nonlinear filter stage (matches `Oversampler2x/4x/8x` upsample group delay).
    #[inline]
    pub fn read_fm_aligned(&self, os_factor: usize, sub_idx: usize) -> (f32, f32) {
        let delay_base = match os_factor {
            // Oversampler2x: up centre = 29 at 2x -> substep k sees time n - (29 - k) / 2.
            2 => (29usize.saturating_sub(sub_idx)) as f32 * 0.5,
            // Oversampler4x: 2*29 + 2(align) + 13 = 73 at 4x -> time n - (73 - k) / 4.
            4 => (73usize.saturating_sub(sub_idx)) as f32 * 0.25,
            // Oversampler8x: 4*29 + 2*13 + 2(align4) + 9 = 153 at 8x -> time n - (153 - k) / 8.
            8 => (153usize.saturating_sub(sub_idx)) as f32 * 0.125,
            _ => 0.0,
        };
        let d0 = (delay_base.floor() as usize).min(FM_DELAY_CAP - 2);
        let frac = delay_base - d0 as f32;
        let newest = (self.fm_delay_pos + FM_DELAY_CAP - 1) & FM_DELAY_MASK;
        let i0 = (newest + FM_DELAY_CAP - d0) & FM_DELAY_MASK;
        let i1 = (newest + FM_DELAY_CAP - (d0 + 1)) & FM_DELAY_MASK;
        let fl = self.fm_delay_l[i0] + (self.fm_delay_l[i1] - self.fm_delay_l[i0]) * frac;
        let fr = self.fm_delay_r[i0] + (self.fm_delay_r[i1] - self.fm_delay_r[i0]) * frac;
        (fl, fr)
    }

    #[inline]
    pub fn current_mix(&self) -> f32 {
        self.mix
    }

    fn clear_states(&mut self) {
        self.channels = [ChannelState::default(); 2];
        self.dc[0].reset();
        self.dc[1].reset();
        if self.comb_live > 0 {
            self.comb_l.fill(0.0);
            self.comb_r.fill(0.0);
            self.comb_write = 0;
            self.comb_live = 0;
            self.comb_quiet = 0;
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let prev_topology = self.target[0];
        if !set_value(&mut self.target, id, value) {
            return false;
        }
        if id == 0 && (self.target[0] - prev_topology).abs() > 0.5 {
            self.clear_states();
        }
        if id == 3 {
            self.target_drive_gain = 10.0f32.powf(self.target[3] / 20.0);
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.clear_states();
        self.dry_delay_l.fill(0.0);
        self.dry_delay_r.fill(0.0);
        self.dry_delay_pos = 0;
        self.fm_delay_l.fill(0.0);
        self.fm_delay_r.fill(0.0);
        self.fm_delay_pos = 0;
        self.cutoff_hz = self.target[1];
        self.resonance = self.target[2];
        self.target_drive_gain = 10.0f32.powf(self.target[3] / 20.0);
        self.drive_gain = self.target_drive_gain;
        self.bass_comp = self.target[4];
        self.morph = self.target[5];
        self.fm_depth = self.target[6];
        self.mix = self.target[7];
        let fc = self.cutoff_hz.clamp(18.0, self.sample_rate * 0.45);
        self.cached_fc = fc;
        self.cached_g = (PI * fc / self.sample_rate).tan();
    }

    pub fn is_bypassed(&self) -> bool {
        self.mix <= 1e-6 && self.target[7] <= 1e-6
    }

    /// Whether audio input port 1 (`fm`) currently affects filter output.
    #[inline]
    pub fn uses_fm_input(&self) -> bool {
        !self.is_bypassed() && (self.fm_depth.abs() > 1e-5 || self.target[6].abs() > 1e-5)
    }

    pub fn snap_bypassed(&mut self) {
        self.cutoff_hz = self.target[1];
        self.resonance = self.target[2];
        self.drive_gain = self.target_drive_gain;
        self.bass_comp = self.target[4];
        self.morph = self.target[5];
        self.fm_depth = self.target[6];
        self.mix = self.target[7];
        self.clear_states();
    }

    #[inline]
    fn flush_channel_state(ch: &mut ChannelState) {
        for s in &mut ch.s {
            *s = manifold_node::dsp_math::flush_denormal(*s);
        }
        for s in &mut ch.formant_s {
            *s = manifold_node::dsp_math::flush_denormal(*s);
        }
        ch.comb_damp = manifold_node::dsp_math::flush_denormal(ch.comb_damp);
        ch.ring_s[0] = manifold_node::dsp_math::flush_denormal(ch.ring_s[0]);
        ch.ring_s[1] = manifold_node::dsp_math::flush_denormal(ch.ring_s[1]);
        ch.ring_fm_act = manifold_node::dsp_math::flush_denormal(ch.ring_fm_act);
    }

    #[inline]
    fn flush_states(&mut self) {
        for ch in &mut self.channels {
            Self::flush_channel_state(ch);
        }
    }

    #[inline]
    fn channel_state_silent(&self, ch: usize) -> bool {
        if self.comb_live > 0 && self.comb_quiet <= self.comb_mask {
            return false;
        }
        if self.dc[ch].level() >= 1e-7 {
            return false;
        }
        let st = &self.channels[ch];
        st.s.iter().all(|s| s.abs() < 1e-7)
            && st.formant_s.iter().all(|s| s.abs() < 1e-7)
            && st.comb_damp.abs() < 1e-7
            && st.ring_s[0].abs() < 1e-7
            && st.ring_s[1].abs() < 1e-7
    }

    #[inline]
    fn states_silent(&self) -> bool {
        if self.comb_live > 0 && self.comb_quiet <= self.comb_mask {
            return false;
        }
        if self.dc[0].level() >= 1e-7 || self.dc[1].level() >= 1e-7 {
            return false;
        }
        self.channels.iter().all(|ch| {
            ch.s.iter().all(|s| s.abs() < 1e-7)
                && ch.formant_s.iter().all(|s| s.abs() < 1e-7)
                && ch.comb_damp.abs() < 1e-7
                && ch.ring_s[0].abs() < 1e-7
                && ch.ring_s[1].abs() < 1e-7
        })
    }

    /// Adopt only right-channel DSP state from `other` when reconverging from
    /// single-channel stereo-split mode back to the single-instance stereo path.
    pub fn sync_right_channel_from(&mut self, other: &Self) {
        if (self.sample_rate - other.sample_rate).abs() > 1.0 {
            return;
        }
        self.channels[1] = other.channels[1];
        self.dc[1] = other.dc[1];
        if self.comb_r.len() == other.comb_r.len() {
            if self.comb_live == 0 && other.comb_live > 0 {
                self.comb_write = other.comb_write;
            }
            self.comb_r.copy_from_slice(&other.comb_r[..]);
            if other.comb_live > 0 {
                self.comb_live = self.comb_live.max(other.comb_live);
                self.comb_quiet = self.comb_quiet.min(other.comb_quiet);
            }
        }
        if self.dry_latency == other.dry_latency {
            self.dry_delay_r = other.dry_delay_r;
            self.fm_delay_r = other.fm_delay_r;
        }
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if (self.sample_rate - previous.sample_rate).abs() > 1.0
            || self.comb_l.len() != previous.comb_l.len()
            || self.comb_r.len() != previous.comb_r.len()
        {
            return false;
        }
        if (self.target[0] - previous.target[0]).abs() <= 0.5 {
            self.channels = previous.channels;
            self.dc = previous.dc;
            self.comb_l.copy_from_slice(&previous.comb_l[..]);
            self.comb_r.copy_from_slice(&previous.comb_r[..]);
            self.comb_write = previous.comb_write;
            self.comb_live = previous.comb_live;
            self.comb_quiet = previous.comb_quiet;
        }
        self.cutoff_hz = previous.cutoff_hz;
        self.resonance = previous.resonance;
        self.drive_gain = previous.drive_gain;
        self.bass_comp = previous.bass_comp;
        self.morph = previous.morph;
        self.fm_depth = previous.fm_depth;
        self.mix = previous.mix;
        self.cached_fc = previous.cached_fc;
        self.cached_g = previous.cached_g;
        self.quality_tier = previous.quality_tier;
        if self.dry_latency == previous.dry_latency {
            self.dry_delay_l = previous.dry_delay_l;
            self.dry_delay_r = previous.dry_delay_r;
            self.dry_delay_pos = previous.dry_delay_pos;
            self.fm_delay_l = previous.fm_delay_l;
            self.fm_delay_r = previous.fm_delay_r;
            self.fm_delay_pos = previous.fm_delay_pos;
        }
        true
    }

    #[inline]
    fn process_ladder24(
        st: &mut ChannelState,
        x: f32,
        g: f32,
        res: f32,
        bass_comp: f32,
        morph: f32,
    ) -> f32 {
        // Mystran cheap-nonlinear ZDF 4-pole transistor ladder (Huovilainen/Zavalishin §5.3):
        // linearizes each stage's transistor `tanh` around its instantaneous secant gain
        // `t_i = tanh(s_i * S) / (s_i * S)` and solves the implicit zero-delay feedback
        // loop in closed form. Bit-exact ZDF at small signal, authentic per-stage harmonic
        // bloom and smooth dynamic self-oscillation ceiling when driven.
        const INV_HEADROOM: f32 = 0.45;
        let t0 = fast_tanh_gain(st.s[0] * INV_HEADROOM);
        let t1 = fast_tanh_gain(st.s[1] * INV_HEADROOM);
        let t2 = fast_tanh_gain(st.s[2] * INV_HEADROOM);
        let t3 = fast_tanh_gain(st.s[3] * INV_HEADROOM);

        let d0 = 1.0 / (1.0 + g * t0);
        let g0 = g * d0;
        let s0 = st.s[0] * d0;

        let d1 = 1.0 / (1.0 + g * t1);
        let g1 = g * d1;
        let s1 = st.s[1] * d1;

        let d2 = 1.0 / (1.0 + g * t2);
        let g2 = g * d2;
        let s2 = st.s[2] * d2;

        let d3 = 1.0 / (1.0 + g * t3);
        let g3 = g * d3;
        let s3 = st.s[3] * d3;

        let g1_t0 = g1 * t0;
        let g2_t1 = g2 * t1;
        let g3_t2 = g3 * t2;
        let cascade_g = g0 * g1_t0 * g2_t1 * g3_t2;
        let s_sum = g3_t2 * (g2_t1 * (g1_t0 * s0 + s1) + s2) + s3;

        let k = res * 4.15;
        let comp = 1.0 + k * bass_comp;
        // One-step secant estimate of input differential-pair saturation `t_in`.
        let u_est = (x * comp - k * s_sum) / (1.0 + k * cascade_g);
        let t_in = fast_tanh_gain(u_est * INV_HEADROOM);
        let u = (x * comp - k * s_sum) / (1.0 + k * cascade_g * t_in);

        let y0 = g0 * (t_in * u) + s0;
        let y1 = g1_t0 * y0 + s1;
        let y2 = g2_t1 * y1 + s2;
        let y3 = g3_t2 * y2 + s3;

        st.s[0] = 2.0 * y0 - st.s[0];
        st.s[1] = 2.0 * y1 - st.s[1];
        st.s[2] = 2.0 * y2 - st.s[2];
        st.s[3] = 2.0 * y3 - st.s[3];

        // Morph smoothly between 24 dB (4-pole) and 12 dB (2-pole)
        y3 * (1.0 - morph) + y1 * morph
    }

    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    fn process_ladder24_eco_precomputed(
        st: &mut ChannelState,
        x: f32,
        d: f32,
        cap_g: f32,
        cap_g2: f32,
        cap_g3: f32,
        k: f32,
        comp: f32,
        inv_fb: f32,
        morph: f32,
    ) -> f32 {
        // Eco (tier 2) ZDF 4-pole ladder: linearized per-stage TPT cascade with
        // division-free input differential-pair soft-clipper (`eco_tanh`).
        // Identical TPT states `st.s[0..4]`, cutoff, resonance, and bassComp to Studio.
        const INV_HEADROOM: f32 = 0.45;
        const HEADROOM: f32 = 1.0 / INV_HEADROOM;
        let s0 = st.s[0] * d;
        let s1 = st.s[1] * d;
        let s2 = st.s[2] * d;
        let s3 = st.s[3] * d;
        let s_sum = cap_g3 * s0 + cap_g2 * s1 + cap_g * s2 + s3;
        let u = (x * comp - k * s_sum) * inv_fb;
        let u_sat = eco_tanh(u * INV_HEADROOM) * HEADROOM;

        let y0 = cap_g * u_sat + s0;
        let y1 = cap_g * y0 + s1;
        let y2 = cap_g * y1 + s2;
        let y3 = cap_g * y2 + s3;

        st.s[0] = 2.0 * y0 - st.s[0];
        st.s[1] = 2.0 * y1 - st.s[1];
        st.s[2] = 2.0 * y2 - st.s[2];
        st.s[3] = 2.0 * y3 - st.s[3];

        y3 * (1.0 - morph) + y1 * morph
    }

    #[inline]
    fn process_ladder24_eco(
        st: &mut ChannelState,
        x: f32,
        g: f32,
        res: f32,
        bass_comp: f32,
        morph: f32,
    ) -> f32 {
        let d = 1.0 / (1.0 + g);
        let cap_g = g * d;
        let cap_g2 = cap_g * cap_g;
        let cap_g3 = cap_g2 * cap_g;
        let cap_g4 = cap_g2 * cap_g2;
        let k = res * 4.15;
        let comp = 1.0 + k * bass_comp;
        let inv_fb = 1.0 / (1.0 + k * cap_g4);
        Self::process_ladder24_eco_precomputed(
            st, x, d, cap_g, cap_g2, cap_g3, k, comp, inv_fb, morph,
        )
    }

    #[inline]
    fn process_diode303(st: &mut ChannelState, x: f32, g: f32, res: f32, bass_comp: f32) -> f32 {
        // Exact Zavalishin §5.4 coupled 4-stage TPT diode ladder (open-top TB-303/EMS topology,
        // unity DC passband, critical resonance k = 17) with Mystran per-stage diode secant
        // saturation. Scaling g by 1.52 balances resonant peak tuning (+37 ct at 4x OS) and
        // -3 dB cutoff cleanly across 1x and 4x OS.
        const DIODE_CUTOFF_SCALE: f32 = 1.52;
        const DIODE_INV_HEADROOM: f32 = 0.35;
        let gd = (g * DIODE_CUTOFF_SCALE).min(24.0);
        let h1 = 0.5 * gd * fast_tanh_gain(st.s[0] * DIODE_INV_HEADROOM);
        let h2 = 0.5 * gd * fast_tanh_gain(st.s[1] * DIODE_INV_HEADROOM);
        let h3 = 0.5 * gd * fast_tanh_gain(st.s[2] * DIODE_INV_HEADROOM);
        let h4 = 0.5 * gd * fast_tanh_gain(st.s[3] * DIODE_INV_HEADROOM);

        let g4 = h4 / (1.0 + h4);
        let s4 = st.s[3] / (1.0 + h4);

        let d3 = 1.0 / (1.0 + 2.0 * h3 - h3 * g4);
        let g3 = h3 * d3;
        let s3 = (st.s[2] + h3 * s4) * d3;

        let d2 = 1.0 / (1.0 + 2.0 * h2 - h2 * g3);
        let g2 = h2 * d2;
        let s2 = (st.s[1] + h2 * s3) * d2;

        let d1 = 1.0 / (1.0 + 3.0 * h1 - h1 * g2);
        let g1 = (2.0 * h1) * d1;
        let s1 = (st.s[0] + h1 * s2) * d1;

        let big_g = g1 * g2 * g3 * g4;
        let big_s = g4 * (g3 * (g2 * s1 + s2) + s3) + s4;

        let k = res * 17.5;
        let comp = 1.0 + k * bass_comp;
        let u = (x * comp - k * big_s) / (1.0 + k * big_g);
        // Zero-DC asymmetric acid-303 diode saturation (unity small-signal slope).
        const ASYM_DC_OFFSET: f32 = 0.079_957_36; // 2.0 * fast_tanh(0.04)
        let u_sat = fast_tanh((u + 0.08) * 0.5) * 2.0 - ASYM_DC_OFFSET;

        // Exact coupled forward solve matching the tridiagonal backward elimination above.
        let y1 = g1 * u_sat + s1;
        let y2 = g2 * y1 + s2;
        let y3 = g3 * y2 + s3;
        let y4 = g4 * y3 + s4;

        st.s[0] = 2.0 * y1 - st.s[0];
        st.s[1] = 2.0 * y2 - st.s[1];
        st.s[2] = 2.0 * y3 - st.s[2];
        st.s[3] = 2.0 * y4 - st.s[3];

        y4
    }

    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    fn process_diode303_eco_precomputed(
        st: &mut ChannelState,
        x: f32,
        h: f32,
        d1: f32,
        d2: f32,
        d3: f32,
        d4: f32,
        g1: f32,
        g2: f32,
        g3: f32,
        g4: f32,
        k: f32,
        comp: f32,
        inv_fb: f32,
    ) -> f32 {
        let s4 = st.s[3] * d4;
        let s3 = (st.s[2] + h * s4) * d3;
        let s2 = (st.s[1] + h * s3) * d2;
        let s1 = (st.s[0] + h * s2) * d1;
        let big_s = g4 * (g3 * (g2 * s1 + s2) + s3) + s4;

        let u = (x * comp - k * big_s) * inv_fb;
        const ASYM_DC_OFFSET_ECO: f32 = 0.079_981_04; // 2.0 * eco_tanh(0.04)
        let u_sat = eco_tanh((u + 0.08) * 0.5) * 2.0 - ASYM_DC_OFFSET_ECO;

        let y1 = g1 * u_sat + s1;
        let y2 = g2 * y1 + s2;
        let y3 = g3 * y2 + s3;
        let y4 = g4 * y3 + s4;

        st.s[0] = 2.0 * y1 - st.s[0];
        st.s[1] = 2.0 * y2 - st.s[1];
        st.s[2] = 2.0 * y3 - st.s[2];
        st.s[3] = 2.0 * y4 - st.s[3];

        y4
    }

    #[inline]
    fn process_diode303_eco(
        st: &mut ChannelState,
        x: f32,
        g: f32,
        res: f32,
        bass_comp: f32,
    ) -> f32 {
        const DIODE_CUTOFF_SCALE: f32 = 1.52;
        let gd = (g * DIODE_CUTOFF_SCALE).min(24.0);
        let h = 0.5 * gd;
        let d4 = 1.0 / (1.0 + h);
        let g4 = h * d4;
        let d3 = 1.0 / (1.0 + 2.0 * h - h * g4);
        let g3 = h * d3;
        let d2 = 1.0 / (1.0 + 2.0 * h - h * g3);
        let g2 = h * d2;
        let d1 = 1.0 / (1.0 + 3.0 * h - h * g2);
        let g1 = (2.0 * h) * d1;
        let big_g = g1 * g2 * g3 * g4;
        let k = res * 17.5;
        let comp = 1.0 + k * bass_comp;
        let inv_fb = 1.0 / (1.0 + k * big_g);
        Self::process_diode303_eco_precomputed(
            st, x, h, d1, d2, d3, d4, g1, g2, g3, g4, k, comp, inv_fb,
        )
    }

    #[inline]
    fn process_sallen_key(st: &mut ChannelState, x: f32, g: f32, res: f32, morph: f32) -> f32 {
        // Exact Zavalishin §5.5 implicit ZDF Korg MS-20 Sallen-Key LP/HP with asymmetric
        // diode resonance feedback clipping (`1 - k*G*(1-G)` positive feedback denominator).
        let cap_g = g / (1.0 + g);
        let one_minus_g = 1.0 - cap_g;
        let k = res * 2.02;

        let s1 = one_minus_g * st.s[0];
        let s2 = one_minus_g * st.s[1];

        let denom = (1.0 - k * cap_g * one_minus_g).max(0.15);
        let y1_lin = (cap_g * x + s1 - k * cap_g * s2) / denom;
        let y_bp_lin = one_minus_g * y1_lin - s2;
        // Zero-DC asymmetric MS-20 diode clipper in feedback (unity small-signal slope, warm H2 snarl).
        const INV_CLIP_SCALE: f32 = 1.0 / 0.65;
        const ASYM_SK_BIAS: f32 = 0.06;
        const ASYM_SK_OFFSET: f32 = 0.038_980_24; // fast_tanh(0.06 * 0.65)
        let fb =
            k * (fast_tanh((y_bp_lin + ASYM_SK_BIAS) * 0.65) - ASYM_SK_OFFSET) * INV_CLIP_SCALE;

        let y1 = cap_g * (x + fb) + s1;
        let y2 = cap_g * y1 + s2;
        st.s[0] = 2.0 * y1 - st.s[0];
        st.s[1] = 2.0 * y2 - st.s[1];

        if morph <= 1e-5 {
            y2
        } else {
            let y_bp = y1 - y2;
            let damping = (2.0 - k).max(0.0);
            let hp = x - damping * y_bp - y2;
            y2 * (1.0 - morph) + hp * morph
        }
    }

    #[inline]
    fn process_sallen_key_eco(st: &mut ChannelState, x: f32, g: f32, res: f32, morph: f32) -> f32 {
        let cap_g = g / (1.0 + g);
        let one_minus_g = 1.0 - cap_g;
        let k = res * 2.02;

        let s1 = one_minus_g * st.s[0];
        let s2 = one_minus_g * st.s[1];

        let denom = (1.0 - k * cap_g * one_minus_g).max(0.15);
        let y1_lin = (cap_g * x + s1 - k * cap_g * s2) / denom;
        let y_bp_lin = one_minus_g * y1_lin - s2;
        const INV_CLIP_SCALE: f32 = 1.0 / 0.65;
        const ASYM_SK_BIAS: f32 = 0.06;
        const ASYM_SK_OFFSET_ECO: f32 = 0.038_991_21; // eco_tanh(0.06 * 0.65)
        let fb =
            k * (eco_tanh((y_bp_lin + ASYM_SK_BIAS) * 0.65) - ASYM_SK_OFFSET_ECO) * INV_CLIP_SCALE;

        let y1 = cap_g * (x + fb) + s1;
        let y2 = cap_g * y1 + s2;
        st.s[0] = 2.0 * y1 - st.s[0];
        st.s[1] = 2.0 * y2 - st.s[1];

        if morph <= 1e-5 {
            y2
        } else {
            let y_bp = y1 - y2;
            let damping = (2.0 - k).max(0.0);
            let hp = x - damping * y_bp - y2;
            y2 * (1.0 - morph) + hp * morph
        }
    }

    #[inline]
    fn process_sem_morph(st: &mut ChannelState, x: f32, g: f32, res: f32, morph: f32) -> f32 {
        // Oberheim SEM 12 dB ZDF State-Variable Filter with OTA saturation & continuous morph:
        // morph 0.00 = LP, 0.33 = Notch, 0.67 = HP, 1.00 = BP.
        let r = (2.0 - 1.98 * res.min(0.995)).max(0.02);
        let d = 1.0 / (1.0 + g * (g + r));
        let hp = (x - r * st.s[0] - g * st.s[0] - st.s[1]) * d;
        let v1 = g * hp;
        let bp = fast_tanh(v1 + st.s[0]);
        st.s[0] = bp + v1;
        let v2 = g * bp;
        let lp = v2 + st.s[1];
        st.s[1] = lp + v2;
        let notch = lp + hp;

        if morph < 0.333_333_34 {
            let t = morph * 3.0;
            lp * (1.0 - t) + notch * t
        } else if morph < 0.666_666_7 {
            let t = (morph - 0.333_333_34) * 3.0;
            notch * (1.0 - t) + hp * t
        } else {
            let t = (morph - 0.666_666_7) * 3.0;
            hp * (1.0 - t) + bp * t
        }
    }

    #[inline]
    fn process_sem_morph_eco(st: &mut ChannelState, x: f32, g: f32, res: f32, morph: f32) -> f32 {
        let r = (2.0 - 1.98 * res.min(0.995)).max(0.02);
        let d = 1.0 / (1.0 + g * (g + r));
        let hp = (x - r * st.s[0] - g * st.s[0] - st.s[1]) * d;
        let v1 = g * hp;
        let bp = eco_tanh(v1 + st.s[0]);
        st.s[0] = bp + v1;
        let v2 = g * bp;
        let lp = v2 + st.s[1];
        st.s[1] = lp + v2;
        let notch = lp + hp;

        if morph < 0.333_333_34 {
            let t = morph * 3.0;
            lp * (1.0 - t) + notch * t
        } else if morph < 0.666_666_7 {
            let t = (morph - 0.333_333_34) * 3.0;
            notch * (1.0 - t) + hp * t
        } else {
            let t = (morph - 0.666_666_7) * 3.0;
            hp * (1.0 - t) + bp * t
        }
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn process_comb_channel(
        &mut self,
        ch: usize,
        x: f32,
        fc: f32,
        res: f32,
        drive: f32,
        morph: f32,
        is_minus: bool,
    ) -> f32 {
        let max_delay = (self.comb_mask - 3) as f32;
        let delay =
            (self.sample_rate / fc.clamp(20.0, self.sample_rate * 0.45)).clamp(2.0, max_delay);
        let whole = delay as usize;
        let frac = delay - whole as f32;
        let w = self.comb_write;
        let mask = self.comb_mask;
        let eco = self.quality_tier >= 2;
        let delayed = if eco {
            let i1 = w.wrapping_sub(whole) & mask;
            let i2 = w.wrapping_sub(whole + 1) & mask;
            let y1 = if ch == 0 {
                self.comb_l[i1]
            } else {
                self.comb_r[i1]
            };
            let y2 = if ch == 0 {
                self.comb_l[i2]
            } else {
                self.comb_r[i2]
            };
            y1 + (y2 - y1) * frac
        } else {
            let i0 = w.wrapping_sub(whole - 1) & mask;
            let i1 = w.wrapping_sub(whole) & mask;
            let i2 = w.wrapping_sub(whole + 1) & mask;
            let i3 = w.wrapping_sub(whole + 2) & mask;
            let y0 = if ch == 0 {
                self.comb_l[i0]
            } else {
                self.comb_r[i0]
            };
            let y1 = if ch == 0 {
                self.comb_l[i1]
            } else {
                self.comb_r[i1]
            };
            let y2 = if ch == 0 {
                self.comb_l[i2]
            } else {
                self.comb_r[i2]
            };
            let y3 = if ch == 0 {
                self.comb_l[i3]
            } else {
                self.comb_r[i3]
            };
            // 4-point cubic Hermite (Catmull-Rom) interpolation across [y0, y1, y2, y3].
            let c0 = y1;
            let c1 = 0.5 * (y2 - y0);
            let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
            let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
            ((c3 * frac + c2) * frac + c1) * frac + c0
        };

        // Feedback-loop damping LP controlled by morph (0 = bright, 1 = dark damped).
        let alpha = if morph <= 1e-4 {
            1.0
        } else {
            let damp_hz =
                (18_000.0 * fast_exp2(-5.906_890_6 * morph)).clamp(200.0, self.sample_rate * 0.45);
            let base_a = if eco {
                (1.0 - fast_exp2((-TAU * std::f32::consts::LOG2_E) * damp_hz / self.sample_rate))
                    .clamp(0.005, 1.0)
            } else {
                (1.0 - (-TAU * damp_hz / self.sample_rate).exp()).clamp(0.005, 1.0)
            };
            let inv_m = 1.0 - morph;
            let inv_m2 = inv_m * inv_m;
            base_a + (1.0 - base_a) * (inv_m2 * inv_m2)
        };
        let st_damp = self.channels[ch].comb_damp + (delayed - self.channels[ch].comb_damp) * alpha;
        self.channels[ch].comb_damp = st_damp;

        // Soft saturation + DC blocker inside the feedback loop and output (unconditionally BIBO stable).
        let fb_mag = res.clamp(0.0, 0.97);
        let fb = if is_minus { -fb_mag } else { fb_mag };
        let pre = x * drive + fb * st_damp;
        let sat = if eco {
            eco_tanh(pre * 0.6) * (1.0 / 0.6)
        } else {
            fast_tanh(pre * 0.6) * (1.0 / 0.6)
        };
        let y = self.dc[ch].process(sat);

        let w_idx = w & mask;
        if ch == 0 {
            self.comb_l[w_idx] = y;
        } else {
            self.comb_r[w_idx] = y;
        }
        y
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn process_formant(
        st: &mut ChannelState,
        x: f32,
        fc: f32,
        res: f32,
        drive: f32,
        morph: f32,
        sr: f32,
        eco: bool,
    ) -> f32 {
        let v_pos = (morph * 4.0).clamp(0.0, 4.0);
        let v0 = (v_pos as usize).min(3);
        let v1 = v0 + 1;
        let vfrac = (v_pos - v0 as f32).clamp(0.0, 1.0);
        let shift = (fc / 1000.0).clamp(0.25, 4.0);
        let max_f = sr * 0.45;
        let r = res.clamp(0.0, 1.05);
        let q = 2.0 + r * (6.0 + 10.0 * r);
        let damp = 1.0 / q;
        let driven = if eco {
            eco_tanh(x * drive * 0.7) * (1.0 / 0.7)
        } else {
            fast_tanh(x * drive * 0.7) * (1.0 / 0.7)
        };
        let mut sum = 0.0f32;
        #[allow(clippy::needless_range_loop)] // Blood-lowered fixed 3-band formant loop
        for b in 0..3 {
            let f0 = FORMANT_FREQS[v0][b];
            let f1 = FORMANT_FREQS[v1][b];
            let f_hz = ((f0 + vfrac * (f1 - f0)) * shift).clamp(40.0, max_f);
            let g0 = FORMANT_GAINS[v0][b];
            let g1 = FORMANT_GAINS[v1][b];
            let band_gain = g0 + vfrac * (g1 - g0);
            let g = fast_tan(PI * f_hz / sr);
            let a1 = 1.0 / (1.0 + g * (g + damp));
            let a2 = g * a1;
            let a3 = g * a2;
            let s0 = st.formant_s[b * 2];
            let s1 = st.formant_s[b * 2 + 1];
            let v3 = driven - s1;
            let v1_svf = a1 * s0 + a2 * v3;
            let v2_svf = s1 + a2 * s0 + a3 * v3;
            st.formant_s[b * 2] = 2.0 * v1_svf - s0;
            st.formant_s[b * 2 + 1] = 2.0 * v2_svf - s1;
            sum += (v1_svf * damp) * band_gain;
        }
        if eco {
            eco_tanh(sum * 0.85) * (1.0 / 0.85)
        } else {
            fast_tanh(sum * 0.85) * (1.0 / 0.85)
        }
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn process_ring_mod(
        st: &mut ChannelState,
        dc: &mut DcBlocker,
        x: f32,
        fm_val: f32,
        cutoff_hz: f32,
        res: f32,
        drive: f32,
        morph: f32,
        fm_depth: f32,
        sr: f32,
        eco: bool,
    ) -> f32 {
        let max_fc = sr * 0.45;
        let fm_clamped = fm_val.clamp(-2.0, 2.0);
        let carrier_fc = if fm_depth < -1e-5 {
            (cutoff_hz * fast_exp2(fm_clamped * (fm_depth * 4.0))).clamp(20.0, max_fc)
        } else {
            cutoff_hz.clamp(20.0, max_fc)
        };
        st.ring_phase += carrier_fc / sr;
        if st.ring_phase >= 1.0 {
            st.ring_phase -= 1.0;
        }
        let osc = fast_sin_unit(st.ring_phase);
        if fm_val.abs() > 1e-6 {
            st.ring_fm_act = 1.0;
        } else {
            st.ring_fm_act *= 0.999;
        }
        let ext_blend = if fm_depth > 1e-5 {
            fm_depth.clamp(0.0, 1.0) * st.ring_fm_act
        } else {
            0.0
        };
        let carrier = osc * (1.0 - ext_blend) + fm_clamped * ext_blend;
        let driven = if eco {
            eco_tanh(x * drive * 0.7) * (1.0 / 0.7)
        } else {
            fast_tanh(x * drive * 0.7) * (1.0 / 0.7)
        };
        let rm = driven * carrier;
        let am = driven * (0.5 + 0.5 * carrier);
        let mod_sig = rm * (1.0 - morph) + am * morph;

        // Resonant sideband sculpt + gentle LP tilt via Cytomic TPT SVF.
        let sculpt_fc = (carrier_fc * 1.5).clamp(60.0, max_fc);
        let g = fast_tan(PI * sculpt_fc / sr);
        let r_damp = (2.0 - 1.85 * res.clamp(0.0, 1.0)).max(0.15);
        let a1 = 1.0 / (1.0 + g * (g + r_damp));
        let a2 = g * a1;
        let a3 = g * a2;
        let s0 = st.ring_s[0];
        let s1 = st.ring_s[1];
        let v3 = mod_sig - s1;
        let v1 = a1 * s0 + a2 * v3;
        let v2 = s1 + a2 * s0 + a3 * v3;
        st.ring_s[0] = 2.0 * v1 - s0;
        st.ring_s[1] = 2.0 * v2 - s1;
        let hp = mod_sig - r_damp * v1 - v2;
        let tilted = v2 + r_damp * v1 + (1.0 - 0.55 * morph) * hp;
        let sculpted = tilted + (res.clamp(0.0, 1.05) * 1.5) * (v1 * r_damp);
        let sat = if eco {
            eco_tanh(sculpted * 0.8) * (1.0 / 0.8)
        } else {
            fast_tanh(sculpted * 0.8) * (1.0 / 0.8)
        };
        dc.process(sat)
    }

    #[inline(always)]
    fn smooth_param(cur: &mut f32, target: f32, alpha: f32) {
        let next = *cur + (target - *cur) * alpha;
        *cur = if next == *cur { target } else { next };
    }

    #[inline(always)]
    fn is_smoothing(&self) -> bool {
        (self.target[1] - self.cutoff_hz).abs() > self.target[1].abs() * 1e-5 + 0.05
            || (self.target[2] - self.resonance).abs() > 1e-5
            || (self.target_drive_gain - self.drive_gain).abs()
                > self.target_drive_gain.abs() * 1e-5 + 1e-5
            || (self.target[4] - self.bass_comp).abs() > 1e-5
            || (self.target[5] - self.morph).abs() > 1e-5
            || (self.target[6] - self.fm_depth).abs() > 1e-5
            || (self.target[7] - self.mix).abs() > 1e-5
    }

    #[inline]
    pub fn process_frame_wet(&mut self, in_l: f32, in_r: f32, fm_l: f32, fm_r: f32) -> (f32, f32) {
        Self::smooth_param(&mut self.cutoff_hz, self.target[1], self.smooth);
        Self::smooth_param(&mut self.resonance, self.target[2], self.smooth);
        Self::smooth_param(&mut self.drive_gain, self.target_drive_gain, self.smooth);
        Self::smooth_param(&mut self.bass_comp, self.target[4], self.smooth);
        Self::smooth_param(&mut self.morph, self.target[5], self.smooth);
        Self::smooth_param(&mut self.fm_depth, self.target[6], self.smooth);
        Self::smooth_param(&mut self.mix, self.target[7], self.smooth);

        let topology = (self.target[0].round() as usize).min(NUM_TOPOLOGIES - 1);
        let sr = self.sample_rate;
        let max_fc = sr * 0.45;
        let res = self.resonance;
        let drive = self.drive_gain;
        let bc = self.bass_comp;
        let morph = self.morph;
        let fm_depth = self.fm_depth;
        let fm_amt = fm_depth * 4.0; // +-4 octaves exponential FM
        let has_fm = fm_amt.abs() > 1e-5;

        let shared_g = if topology <= 3 && !has_fm {
            let fc = self.cutoff_hz.clamp(18.0, max_fc);
            if (fc - self.cached_fc).abs() > 0.05 {
                self.cached_fc = fc;
                self.cached_g = fast_tan(PI * fc / sr);
            }
            self.cached_g
        } else {
            0.0
        };

        let inputs = [in_l, in_r];
        let fms = [fm_l, fm_r];
        let mut outs = [0.0f32; 2];
        let eco = self.quality_tier >= 2;

        for ch in 0..2 {
            let x = inputs[ch];
            let fm_val = fms[ch];
            outs[ch] = if topology <= 3 {
                let g = if has_fm {
                    let fc = (self.cutoff_hz * fast_exp2(fm_val.clamp(-2.0, 2.0) * fm_amt))
                        .clamp(18.0, max_fc);
                    fast_tan(PI * fc / sr)
                } else {
                    shared_g
                };
                let driven = x * drive;
                if eco {
                    match topology {
                        1 => Self::process_diode303_eco(&mut self.channels[ch], driven, g, res, bc),
                        2 => Self::process_sallen_key_eco(
                            &mut self.channels[ch],
                            driven,
                            g,
                            res,
                            morph,
                        ),
                        3 => Self::process_sem_morph_eco(
                            &mut self.channels[ch],
                            driven,
                            g,
                            res,
                            morph,
                        ),
                        _ => Self::process_ladder24_eco(
                            &mut self.channels[ch],
                            driven,
                            g,
                            res,
                            bc,
                            morph,
                        ),
                    }
                } else {
                    match topology {
                        1 => Self::process_diode303(&mut self.channels[ch], driven, g, res, bc),
                        2 => {
                            Self::process_sallen_key(&mut self.channels[ch], driven, g, res, morph)
                        }
                        3 => Self::process_sem_morph(&mut self.channels[ch], driven, g, res, morph),
                        _ => Self::process_ladder24(
                            &mut self.channels[ch],
                            driven,
                            g,
                            res,
                            bc,
                            morph,
                        ),
                    }
                }
            } else if topology == 4 || topology == 5 {
                let fc = if has_fm {
                    (self.cutoff_hz * fast_exp2(fm_val.clamp(-2.0, 2.0) * fm_amt))
                        .clamp(20.0, max_fc)
                } else {
                    self.cutoff_hz.clamp(20.0, max_fc)
                };
                self.process_comb_channel(ch, x, fc, res, drive, morph, topology == 5)
            } else if topology == 6 {
                let fc = if has_fm {
                    (self.cutoff_hz * fast_exp2(fm_val.clamp(-2.0, 2.0) * fm_amt))
                        .clamp(20.0, max_fc)
                } else {
                    self.cutoff_hz.clamp(20.0, max_fc)
                };
                Self::process_formant(&mut self.channels[ch], x, fc, res, drive, morph, sr, eco)
            } else {
                Self::process_ring_mod(
                    &mut self.channels[ch],
                    &mut self.dc[ch],
                    x,
                    fm_val,
                    self.cutoff_hz,
                    res,
                    drive,
                    morph,
                    fm_depth,
                    sr,
                    eco,
                )
            };
        }
        if topology == 4 || topology == 5 {
            self.comb_write = self.comb_write.wrapping_add(1);
            self.comb_live = self.comb_live.saturating_add(1);
        }
        (outs[0], outs[1])
    }

    #[inline]
    pub fn process_frame(&mut self, in_l: f32, in_r: f32, fm_l: f32, fm_r: f32) -> (f32, f32) {
        let (wl, wr) = self.process_frame_wet(in_l, in_r, fm_l, fm_r);
        let mix = self.mix;
        let dry_mix = 1.0 - mix;
        (in_l * dry_mix + wl * mix, in_r * dry_mix + wr * mix)
    }

    /// Evaluate ONLY channel `ch` (`0` = L, `1` = R) wet output while advancing
    /// parameter smoothers identically to [`process_frame_wet`].
    #[inline]
    pub fn process_mono_channel_wet(&mut self, ch: usize, x: f32, fm: f32) -> f32 {
        let ch = ch & 1;
        Self::smooth_param(&mut self.cutoff_hz, self.target[1], self.smooth);
        Self::smooth_param(&mut self.resonance, self.target[2], self.smooth);
        Self::smooth_param(&mut self.drive_gain, self.target_drive_gain, self.smooth);
        Self::smooth_param(&mut self.bass_comp, self.target[4], self.smooth);
        Self::smooth_param(&mut self.morph, self.target[5], self.smooth);
        Self::smooth_param(&mut self.fm_depth, self.target[6], self.smooth);
        Self::smooth_param(&mut self.mix, self.target[7], self.smooth);

        let topology = (self.target[0].round() as usize).min(NUM_TOPOLOGIES - 1);
        let sr = self.sample_rate;
        let max_fc = sr * 0.45;
        let res = self.resonance;
        let drive = self.drive_gain;
        let bc = self.bass_comp;
        let morph = self.morph;
        let fm_depth = self.fm_depth;
        let fm_amt = fm_depth * 4.0;
        let has_fm = fm_amt.abs() > 1e-5;
        let eco = self.quality_tier >= 2;

        if topology <= 3 {
            let g = if has_fm {
                let fc =
                    (self.cutoff_hz * fast_exp2(fm.clamp(-2.0, 2.0) * fm_amt)).clamp(18.0, max_fc);
                fast_tan(PI * fc / sr)
            } else {
                let fc = self.cutoff_hz.clamp(18.0, max_fc);
                if (fc - self.cached_fc).abs() > 0.05 {
                    self.cached_fc = fc;
                    self.cached_g = fast_tan(PI * fc / sr);
                }
                self.cached_g
            };
            let driven = x * drive;
            if eco {
                match topology {
                    1 => Self::process_diode303_eco(&mut self.channels[ch], driven, g, res, bc),
                    2 => {
                        Self::process_sallen_key_eco(&mut self.channels[ch], driven, g, res, morph)
                    }
                    3 => Self::process_sem_morph_eco(&mut self.channels[ch], driven, g, res, morph),
                    _ => Self::process_ladder24_eco(
                        &mut self.channels[ch],
                        driven,
                        g,
                        res,
                        bc,
                        morph,
                    ),
                }
            } else {
                match topology {
                    1 => Self::process_diode303(&mut self.channels[ch], driven, g, res, bc),
                    2 => Self::process_sallen_key(&mut self.channels[ch], driven, g, res, morph),
                    3 => Self::process_sem_morph(&mut self.channels[ch], driven, g, res, morph),
                    _ => Self::process_ladder24(&mut self.channels[ch], driven, g, res, bc, morph),
                }
            }
        } else if topology == 4 || topology == 5 {
            let fc = if has_fm {
                (self.cutoff_hz * fast_exp2(fm.clamp(-2.0, 2.0) * fm_amt)).clamp(20.0, max_fc)
            } else {
                self.cutoff_hz.clamp(20.0, max_fc)
            };
            let y = self.process_comb_channel(ch, x, fc, res, drive, morph, topology == 5);
            self.comb_write = self.comb_write.wrapping_add(1);
            self.comb_live = self.comb_live.saturating_add(1);
            y
        } else if topology == 6 {
            let fc = if has_fm {
                (self.cutoff_hz * fast_exp2(fm.clamp(-2.0, 2.0) * fm_amt)).clamp(20.0, max_fc)
            } else {
                self.cutoff_hz.clamp(20.0, max_fc)
            };
            Self::process_formant(&mut self.channels[ch], x, fc, res, drive, morph, sr, eco)
        } else {
            Self::process_ring_mod(
                &mut self.channels[ch],
                &mut self.dc[ch],
                x,
                fm,
                self.cutoff_hz,
                res,
                drive,
                morph,
                fm_depth,
                sr,
                eco,
            )
        }
    }

    /// Evaluate ONLY channel `ch` (`0` = L, `1` = R) dry+wet output.
    #[inline]
    pub fn process_mono_channel(&mut self, ch: usize, x: f32, fm: f32) -> f32 {
        let wet = self.process_mono_channel_wet(ch, x, fm);
        let mix = self.mix;
        x * (1.0 - mix) + wet * mix
    }

    /// Evaluate a full block for ONLY channel `ch` (`0` = L, `1` = R), preserving
    /// the settled Ladder/Diode/SallenKey/SemMorph and Formant block fast paths.
    pub fn process_mono_channel_planar(
        &mut self,
        ch: usize,
        input: &[f32],
        fm: &[f32],
        output: &mut [f32],
    ) {
        let ch = ch & 1;
        let frames = input.len().min(output.len());
        if frames == 0 {
            return;
        }
        if self.is_bypassed() {
            output[..frames].copy_from_slice(&input[..frames]);
            self.snap_bypassed();
            return;
        }

        let topology = (self.target[0].round() as usize).min(NUM_TOPOLOGIES - 1);

        if self.resonance < 0.90 && self.target[2] < 0.90 && self.channel_state_silent(ch) {
            let mut in_peak = 0.0f32;
            for &s in &input[..frames] {
                let a = s.abs();
                if a > in_peak {
                    in_peak = a;
                }
            }
            if in_peak <= 1e-7 {
                output[..frames].fill(0.0);
                self.snap_bypassed();
                return;
            }
        }

        let smooth_needed = self.is_smoothing();

        let has_fm = !fm.is_empty() && (self.fm_depth.abs() > 1e-5 || self.target[6].abs() > 1e-5);

        if !smooth_needed && !has_fm && topology <= 3 {
            let max_fc = self.sample_rate * 0.45;
            let fc = self.cutoff_hz.clamp(18.0, max_fc);
            if (fc - self.cached_fc).abs() > 0.05 {
                self.cached_fc = fc;
                self.cached_g = (PI * fc / self.sample_rate).tan();
            }
            let g = self.cached_g;
            let res = self.resonance;
            let drive = self.drive_gain;
            let bc = self.bass_comp;
            let morph = self.morph;
            let mix = self.mix;
            let dry_mix = 1.0 - mix;
            let eco = self.quality_tier >= 2;

            let mut st = self.channels[ch];
            if topology == 0 {
                let full_wet = mix >= 0.999_99;
                if eco {
                    let d = 1.0 / (1.0 + g);
                    let cap_g = g * d;
                    let cap_g2 = cap_g * cap_g;
                    let cap_g3 = cap_g2 * cap_g;
                    let cap_g4 = cap_g2 * cap_g2;
                    let k = res * 4.15;
                    let comp = 1.0 + k * bc;
                    let inv_fb = 1.0 / (1.0 + k * cap_g4);
                    for i in 0..frames {
                        let x = input[i];
                        let w = Self::process_ladder24_eco_precomputed(
                            &mut st,
                            x * drive,
                            d,
                            cap_g,
                            cap_g2,
                            cap_g3,
                            k,
                            comp,
                            inv_fb,
                            morph,
                        );
                        output[i] = if full_wet { w } else { x * dry_mix + w * mix };
                    }
                } else {
                    for i in 0..frames {
                        let x = input[i];
                        let w = Self::process_ladder24(&mut st, x * drive, g, res, bc, morph);
                        output[i] = if full_wet { w } else { x * dry_mix + w * mix };
                    }
                }
            } else if eco && topology == 1 {
                let gd = (g * 1.52).min(24.0);
                let h = 0.5 * gd;
                let d4 = 1.0 / (1.0 + h);
                let g4 = h * d4;
                let d3 = 1.0 / (1.0 + 2.0 * h - h * g4);
                let g3 = h * d3;
                let d2 = 1.0 / (1.0 + 2.0 * h - h * g3);
                let g2 = h * d2;
                let d1 = 1.0 / (1.0 + 3.0 * h - h * g2);
                let g1 = (2.0 * h) * d1;
                let big_g = g1 * g2 * g3 * g4;
                let k = res * 17.5;
                let comp = 1.0 + k * bc;
                let inv_fb = 1.0 / (1.0 + k * big_g);
                for i in 0..frames {
                    let x = input[i];
                    let w = Self::process_diode303_eco_precomputed(
                        &mut st,
                        x * drive,
                        h,
                        d1,
                        d2,
                        d3,
                        d4,
                        g1,
                        g2,
                        g3,
                        g4,
                        k,
                        comp,
                        inv_fb,
                    );
                    output[i] = x * dry_mix + w * mix;
                }
            } else if eco {
                for i in 0..frames {
                    let x = input[i];
                    let w = if topology == 2 {
                        Self::process_sallen_key_eco(&mut st, x * drive, g, res, morph)
                    } else {
                        Self::process_sem_morph_eco(&mut st, x * drive, g, res, morph)
                    };
                    output[i] = x * dry_mix + w * mix;
                }
            } else {
                for i in 0..frames {
                    let x = input[i];
                    let w = match topology {
                        1 => Self::process_diode303(&mut st, x * drive, g, res, bc),
                        2 => Self::process_sallen_key(&mut st, x * drive, g, res, morph),
                        _ => Self::process_sem_morph(&mut st, x * drive, g, res, morph),
                    };
                    output[i] = x * dry_mix + w * mix;
                }
            }
            Self::flush_channel_state(&mut st);
            self.channels[ch] = st;
            return;
        }

        if !smooth_needed && !has_fm && topology == 6 {
            let sr = self.sample_rate;
            let max_f = sr * 0.45;
            let v_pos = (self.morph * 4.0).clamp(0.0, 4.0);
            let v0 = (v_pos as usize).min(3);
            let v1 = v0 + 1;
            let vfrac = (v_pos - v0 as f32).clamp(0.0, 1.0);
            let shift = (self.cutoff_hz.clamp(20.0, max_f) / 1000.0).clamp(0.25, 4.0);
            let r = self.resonance.clamp(0.0, 1.05);
            let q = 2.0 + r * (6.0 + 10.0 * r);
            let damp = 1.0 / q;
            let drive = self.drive_gain;
            let mix = self.mix;
            let dry_mix = 1.0 - mix;

            let mut a1s = [0.0f32; 3];
            let mut a2s = [0.0f32; 3];
            let mut a3s = [0.0f32; 3];
            let mut gains = [0.0f32; 3];
            #[allow(clippy::needless_range_loop)] // Fixed 3-band formant coefficient prep
            for b in 0..3 {
                let f_hz = ((FORMANT_FREQS[v0][b]
                    + vfrac * (FORMANT_FREQS[v1][b] - FORMANT_FREQS[v0][b]))
                    * shift)
                    .clamp(40.0, max_f);
                let g = fast_tan(PI * f_hz / sr);
                let a1 = 1.0 / (1.0 + g * (g + damp));
                a1s[b] = a1;
                a2s[b] = g * a1;
                a3s[b] = g * g * a1;
                gains[b] = (FORMANT_GAINS[v0][b]
                    + vfrac * (FORMANT_GAINS[v1][b] - FORMANT_GAINS[v0][b]))
                    * damp;
            }
            let mut st = self.channels[ch];
            let eco = self.quality_tier >= 2;
            for i in 0..frames {
                let x = input[i];
                let driven = if eco {
                    eco_tanh(x * drive * 0.7) * (1.0 / 0.7)
                } else {
                    fast_tanh(x * drive * 0.7) * (1.0 / 0.7)
                };
                let mut sum = 0.0f32;
                #[allow(clippy::needless_range_loop)] // Fixed 3-band formant loop
                for b in 0..3 {
                    let s0 = st.formant_s[b * 2];
                    let s1 = st.formant_s[b * 2 + 1];
                    let v3 = driven - s1;
                    let v1_s = a1s[b] * s0 + a2s[b] * v3;
                    let v2_s = s1 + a2s[b] * s0 + a3s[b] * v3;
                    st.formant_s[b * 2] = 2.0 * v1_s - s0;
                    st.formant_s[b * 2 + 1] = 2.0 * v2_s - s1;
                    sum += v1_s * gains[b];
                }
                let w = if eco {
                    eco_tanh(sum * 0.85) * (1.0 / 0.85)
                } else {
                    fast_tanh(sum * 0.85) * (1.0 / 0.85)
                };
                output[i] = x * dry_mix + w * mix;
            }
            Self::flush_channel_state(&mut st);
            self.channels[ch] = st;
            return;
        }

        for i in 0..frames {
            let x = input[i];
            let fm_s = if i < fm.len() { fm[i] } else { 0.0 };
            output[i] = self.process_mono_channel(ch, x, fm_s);
        }
        if topology == 4 || topology == 5 {
            let mut blk_peak = 0.0f32;
            for i in 0..frames {
                let a = input[i].abs().max(output[i].abs());
                if a > blk_peak {
                    blk_peak = a;
                }
            }
            if blk_peak <= 1e-7 {
                self.comb_quiet = self.comb_quiet.saturating_add(frames);
            } else {
                self.comb_quiet = 0;
            }
        }
        Self::flush_channel_state(&mut self.channels[ch]);
    }

    pub fn process_planar(
        &mut self,
        input: [&[f32]; 2],
        fm: Option<[&[f32]; 2]>,
        output: [&mut [f32]; 2],
    ) {
        let frames = output[0]
            .len()
            .min(output[1].len())
            .min(input[0].len())
            .min(input[1].len());
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;

        // Fast dry bypass whenever wet mix is settled at 0 — even if cutoff/reso are CV-modulated.
        if self.is_bypassed() {
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
            self.snap_bypassed();
            return;
        }

        let topology = (self.target[0].round() as usize).min(NUM_TOPOLOGIES - 1);

        // Silent-sleep when input is quiet, filter states have settled, and resonance is below self-oscillation.
        if self.resonance < 0.90 && self.target[2] < 0.90 && self.states_silent() {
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
                self.snap_bypassed();
                return;
            }
        }

        let smooth_needed = self.is_smoothing();

        let has_fm = fm.is_some() && (self.fm_depth.abs() > 1e-5 || self.target[6].abs() > 1e-5);

        if !smooth_needed && !has_fm && topology <= 3 {
            let max_fc = self.sample_rate * 0.45;
            let fc = self.cutoff_hz.clamp(18.0, max_fc);
            if (fc - self.cached_fc).abs() > 0.05 {
                self.cached_fc = fc;
                self.cached_g = (PI * fc / self.sample_rate).tan();
            }
            let g = self.cached_g;
            let res = self.resonance;
            let drive = self.drive_gain;
            let bc = self.bass_comp;
            let morph = self.morph;
            let mix = self.mix;
            let dry_mix = 1.0 - mix;
            let eco = self.quality_tier >= 2;

            // Settled block fast path (no parameter smoothing, no audio-rate FM):
            // compute `g` once per block and dispatch straight into the active topology.
            if topology == 0 {
                let full_wet = mix >= 0.999_99;
                let mut ch0 = self.channels[0];
                let mut ch1 = self.channels[1];
                if eco {
                    let d = 1.0 / (1.0 + g);
                    let cap_g = g * d;
                    let cap_g2 = cap_g * cap_g;
                    let cap_g3 = cap_g2 * cap_g;
                    let cap_g4 = cap_g2 * cap_g2;
                    let k = res * 4.15;
                    let comp = 1.0 + k * bc;
                    let inv_fb = 1.0 / (1.0 + k * cap_g4);
                    for i in 0..frames {
                        let xl = in_l[i];
                        let wl = Self::process_ladder24_eco_precomputed(
                            &mut ch0,
                            xl * drive,
                            d,
                            cap_g,
                            cap_g2,
                            cap_g3,
                            k,
                            comp,
                            inv_fb,
                            morph,
                        );
                        out_l[i] = if full_wet {
                            wl
                        } else {
                            xl * dry_mix + wl * mix
                        };

                        let xr = in_r[i];
                        let wr = Self::process_ladder24_eco_precomputed(
                            &mut ch1,
                            xr * drive,
                            d,
                            cap_g,
                            cap_g2,
                            cap_g3,
                            k,
                            comp,
                            inv_fb,
                            morph,
                        );
                        out_r[i] = if full_wet {
                            wr
                        } else {
                            xr * dry_mix + wr * mix
                        };
                    }
                } else {
                    for i in 0..frames {
                        let xl = in_l[i];
                        let wl = Self::process_ladder24(&mut ch0, xl * drive, g, res, bc, morph);
                        out_l[i] = if full_wet {
                            wl
                        } else {
                            xl * dry_mix + wl * mix
                        };

                        let xr = in_r[i];
                        let wr = Self::process_ladder24(&mut ch1, xr * drive, g, res, bc, morph);
                        out_r[i] = if full_wet {
                            wr
                        } else {
                            xr * dry_mix + wr * mix
                        };
                    }
                }
                self.channels[0] = ch0;
                self.channels[1] = ch1;
                self.flush_states();
                return;
            }

            if eco && topology == 1 {
                let gd = (g * 1.52).min(24.0);
                let h = 0.5 * gd;
                let d4 = 1.0 / (1.0 + h);
                let g4 = h * d4;
                let d3 = 1.0 / (1.0 + 2.0 * h - h * g4);
                let g3 = h * d3;
                let d2 = 1.0 / (1.0 + 2.0 * h - h * g3);
                let g2 = h * d2;
                let d1 = 1.0 / (1.0 + 3.0 * h - h * g2);
                let g1 = (2.0 * h) * d1;
                let big_g = g1 * g2 * g3 * g4;
                let k = res * 17.5;
                let comp = 1.0 + k * bc;
                let inv_fb = 1.0 / (1.0 + k * big_g);
                let mut ch0 = self.channels[0];
                let mut ch1 = self.channels[1];
                for i in 0..frames {
                    let xl = in_l[i];
                    let xr = in_r[i];
                    let wl = Self::process_diode303_eco_precomputed(
                        &mut ch0,
                        xl * drive,
                        h,
                        d1,
                        d2,
                        d3,
                        d4,
                        g1,
                        g2,
                        g3,
                        g4,
                        k,
                        comp,
                        inv_fb,
                    );
                    let wr = Self::process_diode303_eco_precomputed(
                        &mut ch1,
                        xr * drive,
                        h,
                        d1,
                        d2,
                        d3,
                        d4,
                        g1,
                        g2,
                        g3,
                        g4,
                        k,
                        comp,
                        inv_fb,
                    );
                    out_l[i] = xl * dry_mix + wl * mix;
                    out_r[i] = xr * dry_mix + wr * mix;
                }
                self.channels[0] = ch0;
                self.channels[1] = ch1;
                self.flush_states();
                return;
            }

            if eco {
                for i in 0..frames {
                    let xl = in_l[i];
                    let xr = in_r[i];
                    let wl = if topology == 2 {
                        Self::process_sallen_key_eco(
                            &mut self.channels[0],
                            xl * drive,
                            g,
                            res,
                            morph,
                        )
                    } else {
                        Self::process_sem_morph_eco(
                            &mut self.channels[0],
                            xl * drive,
                            g,
                            res,
                            morph,
                        )
                    };
                    let wr = if topology == 2 {
                        Self::process_sallen_key_eco(
                            &mut self.channels[1],
                            xr * drive,
                            g,
                            res,
                            morph,
                        )
                    } else {
                        Self::process_sem_morph_eco(
                            &mut self.channels[1],
                            xr * drive,
                            g,
                            res,
                            morph,
                        )
                    };
                    out_l[i] = xl * dry_mix + wl * mix;
                    out_r[i] = xr * dry_mix + wr * mix;
                }
                self.flush_states();
                return;
            }

            for i in 0..frames {
                let xl = in_l[i];
                let xr = in_r[i];
                let wl = match topology {
                    1 => Self::process_diode303(&mut self.channels[0], xl * drive, g, res, bc),
                    2 => Self::process_sallen_key(&mut self.channels[0], xl * drive, g, res, morph),
                    _ => Self::process_sem_morph(&mut self.channels[0], xl * drive, g, res, morph),
                };
                let wr = match topology {
                    1 => Self::process_diode303(&mut self.channels[1], xr * drive, g, res, bc),
                    2 => Self::process_sallen_key(&mut self.channels[1], xr * drive, g, res, morph),
                    _ => Self::process_sem_morph(&mut self.channels[1], xr * drive, g, res, morph),
                };
                out_l[i] = xl * dry_mix + wl * mix;
                out_r[i] = xr * dry_mix + wr * mix;
            }
            self.flush_states();
            return;
        }

        if !smooth_needed && !has_fm && topology == 6 {
            // Settled Formant block fast path: compute the 3 SVF resonator coefficients once per block.
            let sr = self.sample_rate;
            let max_f = sr * 0.45;
            let v_pos = (self.morph * 4.0).clamp(0.0, 4.0);
            let v0 = (v_pos as usize).min(3);
            let v1 = v0 + 1;
            let vfrac = (v_pos - v0 as f32).clamp(0.0, 1.0);
            let shift = (self.cutoff_hz.clamp(20.0, max_f) / 1000.0).clamp(0.25, 4.0);
            let r = self.resonance.clamp(0.0, 1.05);
            let q = 2.0 + r * (6.0 + 10.0 * r);
            let damp = 1.0 / q;
            let drive = self.drive_gain;
            let mix = self.mix;
            let dry_mix = 1.0 - mix;
            let eco = self.quality_tier >= 2;

            let mut a1s = [0.0f32; 3];
            let mut a2s = [0.0f32; 3];
            let mut a3s = [0.0f32; 3];
            let mut gains = [0.0f32; 3];
            #[allow(clippy::needless_range_loop)] // Blood-lowered fixed 3-band coefficient prep
            for b in 0..3 {
                let f_hz = ((FORMANT_FREQS[v0][b]
                    + vfrac * (FORMANT_FREQS[v1][b] - FORMANT_FREQS[v0][b]))
                    * shift)
                    .clamp(40.0, max_f);
                let g = fast_tan(PI * f_hz / sr);
                let a1 = 1.0 / (1.0 + g * (g + damp));
                a1s[b] = a1;
                a2s[b] = g * a1;
                a3s[b] = g * g * a1;
                gains[b] = (FORMANT_GAINS[v0][b]
                    + vfrac * (FORMANT_GAINS[v1][b] - FORMANT_GAINS[v0][b]))
                    * damp;
            }
            let mut ch0 = self.channels[0];
            let mut ch1 = self.channels[1];
            for i in 0..frames {
                let xl = in_l[i];
                let driven_l = if eco {
                    eco_tanh(xl * drive * 0.7) * (1.0 / 0.7)
                } else {
                    fast_tanh(xl * drive * 0.7) * (1.0 / 0.7)
                };
                let mut sum_l = 0.0f32;
                #[allow(clippy::needless_range_loop)] // Blood-lowered 3-band loop
                for b in 0..3 {
                    let s0 = ch0.formant_s[b * 2];
                    let s1 = ch0.formant_s[b * 2 + 1];
                    let v3 = driven_l - s1;
                    let v1_s = a1s[b] * s0 + a2s[b] * v3;
                    let v2_s = s1 + a2s[b] * s0 + a3s[b] * v3;
                    ch0.formant_s[b * 2] = 2.0 * v1_s - s0;
                    ch0.formant_s[b * 2 + 1] = 2.0 * v2_s - s1;
                    sum_l += v1_s * gains[b];
                }
                let wl = if eco {
                    eco_tanh(sum_l * 0.85) * (1.0 / 0.85)
                } else {
                    fast_tanh(sum_l * 0.85) * (1.0 / 0.85)
                };
                out_l[i] = xl * dry_mix + wl * mix;

                let xr = in_r[i];
                let driven_r = if eco {
                    eco_tanh(xr * drive * 0.7) * (1.0 / 0.7)
                } else {
                    fast_tanh(xr * drive * 0.7) * (1.0 / 0.7)
                };
                let mut sum_r = 0.0f32;
                #[allow(clippy::needless_range_loop)] // Blood-lowered 3-band loop
                for b in 0..3 {
                    let s0 = ch1.formant_s[b * 2];
                    let s1 = ch1.formant_s[b * 2 + 1];
                    let v3 = driven_r - s1;
                    let v1_s = a1s[b] * s0 + a2s[b] * v3;
                    let v2_s = s1 + a2s[b] * s0 + a3s[b] * v3;
                    ch1.formant_s[b * 2] = 2.0 * v1_s - s0;
                    ch1.formant_s[b * 2 + 1] = 2.0 * v2_s - s1;
                    sum_r += v1_s * gains[b];
                }
                let wr = if eco {
                    eco_tanh(sum_r * 0.85) * (1.0 / 0.85)
                } else {
                    fast_tanh(sum_r * 0.85) * (1.0 / 0.85)
                };
                out_r[i] = xr * dry_mix + wr * mix;
            }
            self.channels[0] = ch0;
            self.channels[1] = ch1;
            self.flush_states();
            return;
        }

        for i in 0..frames {
            let xl = in_l.get(i).copied().unwrap_or(0.0);
            let xr = in_r.get(i).copied().unwrap_or(0.0);
            let (fl, fr) = match fm {
                Some([a, b]) => (
                    a.get(i).copied().unwrap_or(0.0),
                    b.get(i).copied().unwrap_or(0.0),
                ),
                None => (0.0, 0.0),
            };
            let (ol, or) = self.process_frame(xl, xr, fl, fr);
            out_l[i] = ol;
            out_r[i] = or;
        }
        if topology == 4 || topology == 5 {
            let mut blk_peak = 0.0f32;
            for i in 0..frames {
                let a = in_l[i]
                    .abs()
                    .max(in_r[i].abs())
                    .max(out_l[i].abs())
                    .max(out_r[i].abs());
                if a > blk_peak {
                    blk_peak = a;
                }
            }
            if blk_peak <= 1e-7 {
                self.comb_quiet = self.comb_quiet.saturating_add(frames);
            } else {
                self.comb_quiet = 0;
            }
        }
        self.flush_states();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ladder24_self_oscillates_and_bass_comp_preserves_low_end() {
        let sr = 48_000.0;
        // 1) Self-oscillation at resonance = 1.03 with tiny seed impulse
        let mut init = DEFAULTS;
        init[0] = 0.0; // Ladder24
        init[1] = 880.0;
        init[2] = 1.03;
        let mut f = AnalogFilter::new(sr, init);
        let n = 12_000;
        let mut imp = vec![0.0f32; n];
        imp[0] = 1e-3;
        let mut out_l = vec![0.0f32; n];
        let mut out_r = vec![0.0f32; n];
        f.process_planar([&imp, &imp], None, [&mut out_l, &mut out_r]);
        let tail_rms = (out_l[6_000..].iter().map(|s| s * s).sum::<f32>() / 6_000.0).sqrt();
        assert!(
            tail_rms > 0.15 && out_l.iter().all(|s| s.is_finite() && s.abs() < 2.0),
            "Ladder24 must self-oscillate cleanly and stay bounded: rms={tail_rms}"
        );

        // 2) bassComp recovers low-frequency passband amplitude at high resonance
        let mut low_no_comp = DEFAULTS;
        low_no_comp[1] = 2000.0;
        low_no_comp[2] = 0.85;
        low_no_comp[4] = 0.0;
        let mut low_comp = low_no_comp;
        low_comp[4] = 1.0;
        let mut f0 = AnalogFilter::new(sr, low_no_comp);
        let mut f1 = AnalogFilter::new(sr, low_comp);
        let sine: Vec<f32> = (0..4096)
            .map(|i| 0.3 * (std::f32::consts::TAU * 100.0 * i as f32 / sr).sin())
            .collect();
        let (mut l0, mut r0) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        let (mut l1, mut r1) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        f0.process_planar([&sine, &sine], None, [&mut l0, &mut r0]);
        f1.process_planar([&sine, &sine], None, [&mut l1, &mut r1]);
        let rms0 = (l0[2048..].iter().map(|s| s * s).sum::<f32>() / 2048.0).sqrt();
        let rms1 = (l1[2048..].iter().map(|s| s * s).sum::<f32>() / 2048.0).sqrt();
        assert!(
            rms1 > rms0 * 1.8,
            "bassComp=1 must boost low-end passband at high resonance: no_comp={rms0}, comp={rms1}"
        );
    }

    #[test]
    fn sem_morph_diode303_sallen_key_and_audio_rate_fm_work() {
        let sr = 48_000.0;
        let n = 4096;
        let low_tone: Vec<f32> = (0..n)
            .map(|i| 0.4 * (std::f32::consts::TAU * 120.0 * i as f32 / sr).sin())
            .collect();
        let high_tone: Vec<f32> = (0..n)
            .map(|i| 0.4 * (std::f32::consts::TAU * 6000.0 * i as f32 / sr).sin())
            .collect();

        // SEM Morph LP (0.0) passes 120 Hz and blocks 6 kHz; HP (0.67) blocks 120 Hz and passes 6 kHz
        let mut lp_init = DEFAULTS;
        lp_init[0] = 3.0; // SemMorph
        lp_init[1] = 1000.0;
        lp_init[2] = 0.2;
        lp_init[5] = 0.0;
        let mut hp_init = lp_init;
        hp_init[5] = 0.67;

        let mut flp = AnalogFilter::new(sr, lp_init);
        let mut fhp = AnalogFilter::new(sr, hp_init);
        let (mut ol, mut or) = (vec![0.0; n], vec![0.0; n]);
        flp.process_planar([&low_tone, &low_tone], None, [&mut ol, &mut or]);
        let lp_low = (ol[2048..].iter().map(|s| s * s).sum::<f32>() / 2048.0).sqrt();
        flp.reset();
        flp.process_planar([&high_tone, &high_tone], None, [&mut ol, &mut or]);
        let lp_high = (ol[2048..].iter().map(|s| s * s).sum::<f32>() / 2048.0).sqrt();

        fhp.process_planar([&low_tone, &low_tone], None, [&mut ol, &mut or]);
        let hp_low = (ol[2048..].iter().map(|s| s * s).sum::<f32>() / 2048.0).sqrt();
        fhp.reset();
        fhp.process_planar([&high_tone, &high_tone], None, [&mut ol, &mut or]);
        let hp_high = (ol[2048..].iter().map(|s| s * s).sum::<f32>() / 2048.0).sqrt();

        assert!(
            lp_low > lp_high * 5.0 && hp_high > hp_low * 5.0,
            "SemMorph LP/HP separation failed: lp=({lp_low},{lp_high}), hp=({hp_low},{hp_high})"
        );

        // Diode303 and SallenKey stay finite and musical under hot drive + high res + audio FM
        let fm_sig: Vec<f32> = (0..n)
            .map(|i| (std::f32::consts::TAU * 300.0 * i as f32 / sr).sin())
            .collect();
        for topo in [1.0f32, 2.0f32] {
            let mut init = DEFAULTS;
            init[0] = topo;
            init[1] = 900.0;
            init[2] = 0.85;
            init[3] = 12.0;
            init[6] = 0.5;
            let mut f = AnalogFilter::new(sr, init);
            f.process_planar(
                [&low_tone, &low_tone],
                Some([&fm_sig, &fm_sig]),
                [&mut ol, &mut or],
            );
            assert!(ol.iter().all(|s| s.is_finite() && s.abs() < 3.0));
            let rms = (ol[1024..].iter().map(|s| s * s).sum::<f32>() / 3072.0).sqrt();
            assert!(
                rms > 0.05,
                "topology {topo} must output audible signal: {rms}"
            );
        }
    }

    #[test]
    fn topology_switch_clears_stale_filter_state() {
        let sr = 48_000.0;
        let mut init = DEFAULTS;
        init[0] = 0.0; // Ladder24
        init[1] = 800.0;
        init[2] = 0.2;
        init[7] = 1.0;
        let mut f = AnalogFilter::new(sr, init);

        // Charge all 4 Ladder24 poles with DC = 0.5
        let dc = vec![0.5f32; 4096];
        let (mut ol, mut or) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        f.process_planar([&dc, &dc], None, [&mut ol, &mut or]);
        assert!(ol[4095] > 0.3);

        // Switch to 2-pole SemMorph and process 1s of silence
        assert!(f.set_parameter(0, 3.0));
        let silence_1s = vec![0.0f32; 48_000];
        let (mut sl, mut sr_buf) = (vec![0.0f32; 48_000], vec![0.0f32; 48_000]);
        f.process_planar([&silence_1s, &silence_1s], None, [&mut sl, &mut sr_buf]);

        // Switch back to Ladder24 in silence: must NOT bleed stale s[2]/s[3] state
        assert!(f.set_parameter(0, 0.0));
        let silence = vec![0.0f32; 512];
        let (mut bl, mut br) = (vec![0.0f32; 512], vec![0.0f32; 512]);
        f.process_planar([&silence, &silence], None, [&mut bl, &mut br]);
        let peak = bl
            .iter()
            .chain(br.iter())
            .fold(0.0f32, |m, &v| m.max(v.abs()));
        assert!(
            peak < 1e-6,
            "Switching Ladder -> SEM -> Ladder bled stale state: peak={peak}"
        );
    }

    fn dft_mag(samples: &[f32], sr: f32, freq: f32) -> f32 {
        let m = samples.len();
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (k, &s) in samples.iter().enumerate() {
            let w = 0.5 * (1.0 - (std::f64::consts::TAU * k as f64 / m as f64).cos());
            let a = std::f64::consts::TAU * f64::from(freq) * k as f64 / f64::from(sr);
            re += f64::from(s) * w * a.cos();
            im -= f64::from(s) * w * a.sin();
        }
        (re * re + im * im).sqrt() as f32
    }

    #[test]
    fn comb_plus_and_comb_minus_have_opposite_polarity_spectral_peaks_and_damping() {
        let sr = 48_000.0;
        let fc = 400.0; // exact 120-sample period at 48 kHz
        let n = 4096;
        let mut imp = vec![0.0f32; n];
        imp[0] = 0.5;

        let mut cp_init = DEFAULTS;
        cp_init[0] = 4.0; // CombPlus
        cp_init[1] = fc;
        cp_init[2] = 0.85;
        cp_init[5] = 0.0; // bright
        let mut cm_init = cp_init;
        cm_init[0] = 5.0; // CombMinus

        let mut cp = AnalogFilter::new(sr, cp_init);
        let mut cm = AnalogFilter::new(sr, cm_init);
        let (mut pl, mut pr) = (vec![0.0f32; n], vec![0.0f32; n]);
        let (mut ml, mut mr) = (vec![0.0f32; n], vec![0.0f32; n]);
        cp.process_planar([&imp, &imp], None, [&mut pl, &mut pr]);
        cm.process_planar([&imp, &imp], None, [&mut ml, &mut mr]);

        // Echo polarity at period 120: CombPlus is positive, CombMinus is negative.
        assert!(
            pl[120] > 0.25 && ml[120] < -0.25,
            "Comb+/Comb- echo polarity mismatch: plus={}, minus={}",
            pl[120],
            ml[120]
        );
        // Spectral response: CombPlus peaks at 400 Hz; CombMinus peaks at 200 Hz (hollow).
        let cp_400 = dft_mag(&pl, sr, 400.0);
        let cp_200 = dft_mag(&pl, sr, 200.0);
        let cm_400 = dft_mag(&ml, sr, 400.0);
        let cm_200 = dft_mag(&ml, sr, 200.0);
        assert!(
            cp_400 > cp_200 * 4.0 && cm_200 > cm_400 * 4.0,
            "Comb+/Comb- spectral contrast failed: plus=(200:{cp_200}, 400:{cp_400}), minus=(200:{cm_200}, 400:{cm_400})"
        );

        // Damping (morph = 1.0) attenuates high harmonics (4000 Hz) relative to bright (morph = 0.0).
        let mut dark_init = cp_init;
        dark_init[5] = 1.0;
        let mut cp_dark = AnalogFilter::new(sr, dark_init);
        let (mut dl, mut dr) = (vec![0.0f32; n], vec![0.0f32; n]);
        cp_dark.process_planar([&imp, &imp], None, [&mut dl, &mut dr]);
        let bright_hf = dft_mag(&pl[240..], sr, 4000.0);
        let dark_hf = dft_mag(&dl[240..], sr, 4000.0);
        assert!(
            bright_hf > dark_hf * 3.0,
            "Comb morph damping did not roll off HF: bright={bright_hf}, dark={dark_hf}"
        );

        // Tail persists across silent blocks (silent-sleep must not cut off comb ring).
        let silence = vec![0.0f32; 256];
        let (mut tl, mut tr) = (vec![0.0f32; 256], vec![0.0f32; 256]);
        let mut imp_short = vec![0.0f32; 256];
        imp_short[0] = 0.6;
        let mut cp_tail = AnalogFilter::new(sr, cp_init);
        cp_tail.process_planar([&imp_short, &imp_short], None, [&mut tl, &mut tr]);
        cp_tail.process_planar([&silence, &silence], None, [&mut tl, &mut tr]);
        let tail_peak = tl.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
        assert!(
            tail_peak > 0.1,
            "Comb tail was cut off prematurely in silent block: peak={tail_peak}"
        );
    }

    #[test]
    fn formant_topology_morphs_vowels_and_shifts_with_cutoff_and_fm() {
        let sr = 48_000.0;
        let n = 8192;
        // Broadband saw exciter at 100 Hz
        let saw: Vec<f32> = (0..n)
            .map(|i| {
                let p = (100.0 * i as f32 / sr).fract();
                0.35 * (2.0 * p - 1.0)
            })
            .collect();

        // Vowel A (morph=0.0: F1=800, F2=1150) vs Vowel I (morph=0.5: F1=350, F2=1900)
        let mut init_a = DEFAULTS;
        init_a[0] = 6.0;
        init_a[1] = 1000.0; // shift = 1.0
        init_a[2] = 0.7;
        init_a[5] = 0.0; // A
        let mut init_i = init_a;
        init_i[5] = 0.5; // I

        let mut fa = AnalogFilter::new(sr, init_a);
        let mut fi = AnalogFilter::new(sr, init_i);
        let (mut al, mut ar) = (vec![0.0f32; n], vec![0.0f32; n]);
        let (mut il, mut ir) = (vec![0.0f32; n], vec![0.0f32; n]);
        fa.process_planar([&saw, &saw], None, [&mut al, &mut ar]);
        fi.process_planar([&saw, &saw], None, [&mut il, &mut ir]);

        let a_800 = dft_mag(&al[2048..], sr, 800.0);
        let a_1900 = dft_mag(&al[2048..], sr, 1900.0);
        let i_800 = dft_mag(&il[2048..], sr, 800.0);
        let i_1900 = dft_mag(&il[2048..], sr, 1900.0);
        assert!(
            a_800 > i_800 * 1.8 && i_1900 > a_1900 * 1.8,
            "Formant A vs I spectral separation failed: A=(800:{a_800}, 1900:{a_1900}), I=(800:{i_800}, 1900:{i_1900})"
        );

        // Cutoff shift: 2000 Hz shifts Vowel A's F1 from 800 Hz to 1600 Hz.
        let mut init_hi = init_a;
        init_hi[1] = 2000.0;
        let mut fhi = AnalogFilter::new(sr, init_hi);
        let (mut hl, mut hr) = (vec![0.0f32; n], vec![0.0f32; n]);
        fhi.process_planar([&saw, &saw], None, [&mut hl, &mut hr]);
        let hi_1600 = dft_mag(&hl[2048..], sr, 1600.0);
        let lo_1600 = dft_mag(&al[2048..], sr, 1600.0);
        assert!(
            hi_1600 > lo_1600 * 2.0,
            "Formant cutoffHz=2000 should shift F1 up to 1600 Hz: hi={hi_1600}, base={lo_1600}"
        );
    }

    #[test]
    fn ring_mod_topology_produces_sidebands_am_morph_and_external_fm_carrier() {
        let sr = 48_000.0;
        let n = 8192;
        let sig: Vec<f32> = (0..n)
            .map(|i| 0.5 * (TAU * 500.0 * i as f32 / sr).sin())
            .collect();

        // 1) Bipolar Ring Mod (morph=0.0) with 200 Hz internal carrier -> 300 Hz & 700 Hz sidebands, suppressed 500 Hz
        let mut rm_init = DEFAULTS;
        rm_init[0] = 7.0;
        rm_init[1] = 200.0;
        rm_init[2] = 0.0;
        rm_init[5] = 0.0;
        let mut rm = AnalogFilter::new(sr, rm_init);
        let (mut rl, mut rr) = (vec![0.0f32; n], vec![0.0f32; n]);
        rm.process_planar([&sig, &sig], None, [&mut rl, &mut rr]);
        let rm_300 = dft_mag(&rl[2048..], sr, 300.0);
        let rm_500 = dft_mag(&rl[2048..], sr, 500.0);
        let rm_700 = dft_mag(&rl[2048..], sr, 700.0);
        assert!(
            rm_300 > rm_500 * 5.0 && rm_700 > rm_500 * 5.0,
            "RingMod morph=0 must produce 300/700 Hz sidebands with suppressed 500 Hz: 300={rm_300}, 500={rm_500}, 700={rm_700}"
        );

        // 2) Unipolar AM (morph=1.0) preserves 500 Hz original tone alongside sidebands
        let mut am_init = rm_init;
        am_init[5] = 1.0;
        let mut am = AnalogFilter::new(sr, am_init);
        let (mut al, mut ar) = (vec![0.0f32; n], vec![0.0f32; n]);
        am.process_planar([&sig, &sig], None, [&mut al, &mut ar]);
        let am_500 = dft_mag(&al[2048..], sr, 500.0);
        let am_300 = dft_mag(&al[2048..], sr, 300.0);
        assert!(
            am_500 > rm_500 * 5.0 && am_300 > 1.0,
            "RingMod morph=1 (AM) must preserve 500 Hz carrier + sidebands: am_500={am_500}, am_300={am_300}"
        );

        // 3) External FM carrier (150 Hz OSC B, fmDepth=1.0) shifts sidebands to 350 Hz & 650 Hz
        let ext_fm: Vec<f32> = (0..n)
            .map(|i| (TAU * 150.0 * i as f32 / sr).sin())
            .collect();
        let mut ext_init = rm_init;
        ext_init[1] = 1200.0; // far from 150 Hz so internal carrier is clearly distinct
        ext_init[6] = 1.0;
        let mut ext = AnalogFilter::new(sr, ext_init);
        let (mut el, mut er) = (vec![0.0f32; n], vec![0.0f32; n]);
        ext.process_planar([&sig, &sig], Some([&ext_fm, &ext_fm]), [&mut el, &mut er]);
        let ext_350 = dft_mag(&el[2048..], sr, 350.0);
        let ext_650 = dft_mag(&el[2048..], sr, 650.0);
        let ext_700 = dft_mag(&el[2048..], sr, 700.0);
        assert!(
            ext_350 > ext_700 * 5.0 && ext_650 > ext_700 * 5.0,
            "RingMod external FM carrier must produce 350/650 Hz sidebands: 350={ext_350}, 650={ext_650}, 700={ext_700}"
        );
    }

    #[test]
    fn creative_topologies_are_finite_dc_clean_and_switch_clean_across_sample_rates() {
        for sr in [22_050.0_f32, 44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            // 0.5 s window so the second half (0.25 s) spans >= 5 full cycles even at 20 Hz.
            let n = (sr * 0.5) as usize;
            let ac: Vec<f32> = (0..n)
                .map(|i| 0.45 * (TAU * 220.0 * i as f32 / sr).sin())
                .collect();
            let fm: Vec<f32> = (0..n)
                .map(|i| 0.5 * (TAU * 130.0 * i as f32 / sr).sin())
                .collect();
            let (mut ol, mut or) = (vec![0.0f32; n], vec![0.0f32; n]);

            for topo in 4..NUM_TOPOLOGIES {
                let mut init = DEFAULTS;
                init[0] = topo as f32;
                init[1] = 20.0; // stress minimum 20 Hz ring bound at every sample rate
                init[2] = 1.05; // max resonance
                init[3] = 24.0; // max drive
                init[5] = 0.5;
                init[6] = 0.75;
                let mut f = AnalogFilter::new(sr, init);
                f.process_planar([&ac, &ac], Some([&fm, &fm]), [&mut ol, &mut or]);
                assert!(
                    ol.iter()
                        .chain(or.iter())
                        .all(|s| s.is_finite() && s.abs() < 4.0),
                    "topology {topo} at sr={sr} produced non-finite or unbounded output"
                );
                let tail = &ol[n / 2..];
                let mean = tail.iter().sum::<f32>() / tail.len() as f32;
                assert!(
                    mean.abs() < 0.02,
                    "topology {topo} at sr={sr} accumulated DC: mean={mean}"
                );

                // Topology switch clears all stale state (including comb ring buffers).
                assert!(f.set_parameter(0, 0.0));
                assert!(f.set_parameter(0, topo as f32));
                let silence = vec![0.0f32; 512];
                let (mut sl, mut sr_buf) = (vec![0.0f32; 512], vec![0.0f32; 512]);
                f.process_planar([&silence, &silence], None, [&mut sl, &mut sr_buf]);
                let bleed = sl
                    .iter()
                    .chain(sr_buf.iter())
                    .fold(0.0f32, |m, &v| m.max(v.abs()));
                assert!(
                    bleed < 1e-6,
                    "topology {topo} at sr={sr} bled stale state after switch: peak={bleed}"
                );
            }
        }
    }

    #[test]
    fn creative_topologies_transfer_state_cleanly_across_live_handoff() {
        let sr = 48_000.0;
        let tone: Vec<f32> = (0..512)
            .map(|i| 0.4 * (TAU * 330.0 * i as f32 / sr).sin())
            .collect();
        for topo in [4.0_f32, 5.0, 6.0, 7.0] {
            let mut init = DEFAULTS;
            init[0] = topo;
            init[1] = 440.0;
            init[2] = 0.85;
            init[5] = 0.35;
            let mut a = AnalogFilter::new(sr, init);
            let mut b = AnalogFilter::new(sr, init);
            let (mut al, mut ar) = (vec![0.0f32; 512], vec![0.0f32; 512]);
            let (mut bl, mut br) = (vec![0.0f32; 512], vec![0.0f32; 512]);
            a.process_planar([&tone, &tone], None, [&mut al, &mut ar]);
            assert!(b.transfer_state_from(&a));
            a.process_planar([&tone, &tone], None, [&mut al, &mut ar]);
            b.process_planar([&tone, &tone], None, [&mut bl, &mut br]);
            let max_diff = al
                .iter()
                .zip(&bl)
                .chain(ar.iter().zip(&br))
                .map(|(x, y)| (x - y).abs())
                .fold(0.0f32, f32::max);
            assert!(
                max_diff < 1e-6,
                "topology {topo} transfer_state_from diverged: max_diff={max_diff}"
            );
        }
    }

    #[test]
    fn high_cutoff_smoother_converges_without_f32_ulp_stall() {
        let sr = 48_000.0;
        let mut init = DEFAULTS;
        init[0] = 0.0; // Ladder24
        init[1] = 200.0;
        init[3] = 0.0; // 0 dB drive
        let mut f = AnalogFilter::new(sr, init);
        assert!(f.set_parameter(1, 18_000.0));
        assert!(f.set_parameter(3, 18.0));
        assert!(f.is_smoothing());

        let tone: Vec<f32> = (0..256)
            .map(|i| 0.25 * (TAU * 220.0 * i as f32 / sr).sin())
            .collect();
        let (mut ol, mut or) = (vec![0.0f32; 256], vec![0.0f32; 256]);
        // ~200 ms at 48 kHz (38 blocks of 256 samples); previously stalled forever at 17,999.66 Hz.
        for _ in 0..40 {
            f.process_planar([&tone, &tone], None, [&mut ol, &mut or]);
        }
        assert!(
            !f.is_smoothing(),
            "AnalogFilter stalled in f32 ULP smoothing: cutoff={} target={} drive={} target_drive={}",
            f.cutoff_hz,
            f.target[1],
            f.drive_gain,
            f.target_drive_gain
        );
    }
}
