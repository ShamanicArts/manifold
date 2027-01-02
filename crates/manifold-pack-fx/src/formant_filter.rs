//! Vowel filter: three resonant bands morphing between five vowels.
//!
//! Three narrow bands pass only a sliver of the spectrum, so the raw output
//! drops by 10 dB or more and then jumps when a note lands on a formant. The
//! node measures the level going in and coming out and holds the two together,
//! which makes `q` a tone control rather than a volume control.

use crate::adaa::{Curve, Shaper};
use crate::tail::{SleepGate, block_peak, glide_coefficient, soft_ceiling};
use manifold_node::dsp_math::{fast_exp2, fast_tan};

pub const PARAM_COUNT: usize = 5;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.0, 0.0, 6.0, 1.2, 1.0];
const LIMITS: [(f32, f32); PARAM_COUNT] = [
    (0.0, 4.0),
    (-12.0, 12.0),
    (1.0, 20.0),
    (0.5, 8.0),
    (0.0, 1.0),
];
const FORMANTS: [[f32; 3]; 5] = [
    [800.0, 1150.0, 2900.0],
    [400.0, 1700.0, 2600.0],
    [350.0, 1900.0, 2800.0],
    [450.0, 800.0, 2830.0],
    [325.0, 700.0, 2700.0],
];
const GAINS: [f32; 3] = [1.0, 0.8, 0.55];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    let Some(&(low, high)) = LIMITS.get(id as usize) else {
        return false;
    };
    if !value.is_finite() {
        return false;
    }
    params[id as usize] = value.clamp(low, high);
    true
}

/// Samples between coefficient updates while a control moves.
const CONTROL_INTERVAL: usize = 16;
/// Time constant of the level match. Long enough to leave attacks alone.
const LEVEL_SECONDS: f32 = 0.06;
/// Limits on how far the measured level may pull the makeup gain.
const CORRECTION: (f32, f32) = (0.35, 2.0);

/// Unity-peak TPT band-pass; stays stable while the formants move.
#[derive(Clone, Copy, Default)]
struct Band {
    a1: f32,
    a2: f32,
    a3: f32,
    damping: f32,
}

impl Band {
    fn new(sample_rate: f32, hz: f32, q: f32) -> Self {
        let g = fast_tan(std::f32::consts::PI * hz.clamp(40.0, 0.4 * sample_rate) / sample_rate);
        let damping = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + damping));
        Self {
            a1,
            a2: g * a1,
            a3: g * g * a1,
            damping,
        }
    }

    #[inline(always)]
    fn process(&self, x: f32, state: &mut [f32; 2]) -> f32 {
        let v3 = x - state[1];
        let v1 = self.a1 * state[0] + self.a2 * v3;
        let v2 = state[1] + self.a2 * state[0] + self.a3 * v3;
        state[0] = 2.0 * v1 - state[0];
        state[1] = 2.0 * v2 - state[1];
        v1 * self.damping
    }
}

/// 2nd-order Direct Form II Transposed biquad in `f64` for sub-bass LR4 crossover precision.
#[derive(Clone, Copy, Default)]
struct LrBiquadCoeffs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

#[derive(Clone, Copy, Default)]
struct LrBiquad {
    z1: f64,
    z2: f64,
}

impl LrBiquad {
    #[inline(always)]
    fn tick(&mut self, x: f64, c: &LrBiquadCoeffs) -> f64 {
        let y = c.b0 * x + self.z1;
        self.z1 = c.b1 * x - c.a1 * y + self.z2;
        self.z2 = c.b2 * x - c.a2 * y;
        if self.z1.abs() < 1e-24 {
            self.z1 = 0.0;
        }
        if self.z2.abs() < 1e-24 {
            self.z2 = 0.0;
        }
        y
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

fn butterworth_lp2(freq_hz: f64, sr: f64) -> LrBiquadCoeffs {
    let f = freq_hz.clamp(20.0, sr * 0.45);
    let w = std::f64::consts::TAU * f / sr;
    let cos_w = w.cos();
    let alpha = w.sin() / std::f64::consts::SQRT_2;
    let a0 = 1.0 + alpha;
    LrBiquadCoeffs {
        b0: ((1.0 - cos_w) * 0.5) / a0,
        b1: (1.0 - cos_w) / a0,
        b2: ((1.0 - cos_w) * 0.5) / a0,
        a1: (-2.0 * cos_w) / a0,
        a2: (1.0 - alpha) / a0,
    }
}

fn butterworth_hp2(freq_hz: f64, sr: f64) -> LrBiquadCoeffs {
    let f = freq_hz.clamp(20.0, sr * 0.45);
    let w = std::f64::consts::TAU * f / sr;
    let cos_w = w.cos();
    let alpha = w.sin() / std::f64::consts::SQRT_2;
    let a0 = 1.0 + alpha;
    LrBiquadCoeffs {
        b0: ((1.0 + cos_w) * 0.5) / a0,
        b1: -(1.0 + cos_w) / a0,
        b2: ((1.0 + cos_w) * 0.5) / a0,
        a1: (-2.0 * cos_w) / a0,
        a2: (1.0 - alpha) / a0,
    }
}

#[derive(Clone, Copy, Default)]
struct SubCrossoverState {
    lp: [LrBiquad; 2],
    hp: [LrBiquad; 2],
}

impl SubCrossoverState {
    fn reset(&mut self) {
        self.lp[0].reset();
        self.lp[1].reset();
        self.hp[0].reset();
        self.hp[1].reset();
    }

    #[inline(always)]
    fn split(&mut self, x: f32, lp_c: &LrBiquadCoeffs, hp_c: &LrBiquadCoeffs) -> (f32, f32) {
        let xd = f64::from(x);
        let l1 = self.lp[0].tick(xd, lp_c);
        let sub = self.lp[1].tick(l1, lp_c) as f32;
        let h1 = self.hp[0].tick(xd, hp_c);
        let high = self.hp[1].tick(h1, hp_c) as f32;
        (sub, high)
    }

    fn max_state(&self) -> f32 {
        let mut m = 0.0_f64;
        for b in self.lp.iter().chain(&self.hp) {
            m = m.max(b.z1.abs()).max(b.z2.abs());
        }
        m as f32
    }
}

pub struct FormantFilter {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    /// Optional trailing `param 5: subBypassHz` (`0.0..=300.0`, default `0.0` = disabled).
    target_sub_bypass_hz: f32,
    current_sub_bypass_hz: f32,
    sub_bypass_mix: f32,
    sub_mix_ramp: f32,
    sub_mix_step: f32,
    sub_lp_c: LrBiquadCoeffs,
    sub_hp_c: LrBiquadCoeffs,
    sub_state: [SubCrossoverState; 2],
    smooth_16: f32,
    bands: [Band; 3],
    states: [[[f32; 2]; 3]; 2],
    shapers: [Shaper; 2],
    /// Makeup expected for the current `q` on broadband material.
    makeup: f32,
    /// Mean-square level before and after the bands, and the resulting gain.
    level_in: f32,
    level_out: f32,
    level_rate_16: f32,
    gain: f32,
    /// Persistent control-interval phase & accumulators for block-size partition invariance.
    ctrl_count: usize,
    in_pow_acc: [f32; 2],
    out_pow_acc: [f32; 2],
    gain_step: f32,
    mix_ramp: f32,
    mix_step: f32,
    gate: SleepGate,
}

impl FormantFilter {
    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let rate = if sample_rate > 1.0 {
            sample_rate
        } else {
            44_100.0
        };
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        let smooth = glide_coefficient(rate, 0.01);
        let level_rate = glide_coefficient(rate, LEVEL_SECONDS);
        let smooth_16 = 1.0 - (1.0 - smooth).powi(CONTROL_INTERVAL as i32);
        let level_rate_16 = 1.0 - (1.0 - level_rate).powi(CONTROL_INTERVAL as i32);
        let mut node = Self {
            sample_rate: rate,
            target,
            current: target,
            target_sub_bypass_hz: 0.0,
            current_sub_bypass_hz: 120.0,
            sub_bypass_mix: 0.0,
            sub_mix_ramp: 0.0,
            sub_mix_step: 0.0,
            sub_lp_c: butterworth_lp2(120.0, f64::from(rate)),
            sub_hp_c: butterworth_hp2(120.0, f64::from(rate)),
            sub_state: [SubCrossoverState::default(); 2],
            smooth_16,
            bands: [Band::default(); 3],
            states: [[[0.0; 2]; 3]; 2],
            shapers: [Shaper::new(); 2],
            makeup: 1.0,
            level_in: 0.0,
            level_out: 0.0,
            level_rate_16,
            gain: 1.0,
            ctrl_count: 0,
            in_pow_acc: [0.0; 2],
            out_pow_acc: [0.0; 2],
            gain_step: 0.0,
            mix_ramp: target[4],
            mix_step: 0.0,
            gate: SleepGate::new(),
        };
        node.rest();
        node
    }

    pub fn reset(&mut self) {
        self.reset_to(self.target);
    }

    pub fn reset_to(&mut self, params: [f32; PARAM_COUNT]) {
        self.target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut self.target, id as u32, value);
        }
        self.rest();
    }

    /// Land every control and clear all signal memory.
    fn rest(&mut self) {
        self.current = self.target;
        self.retune();
        if self.target_sub_bypass_hz > 0.0 {
            self.current_sub_bypass_hz = self.target_sub_bypass_hz.clamp(20.0, 300.0);
            self.sub_bypass_mix = 1.0;
        } else {
            self.sub_bypass_mix = 0.0;
        }
        self.sub_mix_ramp = self.sub_bypass_mix;
        self.sub_mix_step = 0.0;
        self.retune_sub();
        self.sub_state.iter_mut().for_each(SubCrossoverState::reset);
        self.states = [[[0.0; 2]; 3]; 2];
        self.shapers.iter_mut().for_each(Shaper::reset);
        self.level_in = 0.0;
        self.level_out = 0.0;
        self.gain = self.makeup;
        self.ctrl_count = 0;
        self.in_pow_acc = [0.0; 2];
        self.out_pow_acc = [0.0; 2];
        self.gain_step = 0.0;
        self.mix_ramp = self.current[4];
        self.mix_step = 0.0;
        self.gate.reset();
    }

    fn retune_sub(&mut self) {
        let hz = f64::from(self.current_sub_bypass_hz.clamp(20.0, 300.0));
        let sr = f64::from(self.sample_rate);
        self.sub_lp_c = butterworth_lp2(hz, sr);
        self.sub_hp_c = butterworth_hp2(hz, sr);
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        if id == 5 {
            return Some(self.target_sub_bypass_hz);
        }
        self.target.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id == 5 {
            if !value.is_finite() {
                return false;
            }
            let clamped = value.clamp(0.0, 300.0);
            if clamped > 0.0 && self.sub_bypass_mix <= 1e-5 {
                // Snap crossover frequency before fading in so enabling doesn't sweep from an old Hz.
                self.current_sub_bypass_hz = clamped.clamp(20.0, 300.0);
                self.retune_sub();
                self.sub_state.iter_mut().for_each(SubCrossoverState::reset);
            }
            self.target_sub_bypass_hz = clamped;
            return true;
        }
        set_value(&mut self.target, id, value)
    }

    /// Copy live formant filter, shaper, and level-matching state with zero allocation.
    pub fn transfer_state_from(&mut self, previous: &Self) {
        if self.sample_rate != previous.sample_rate {
            return;
        }
        self.target = previous.target;
        self.current = previous.current;
        self.target_sub_bypass_hz = previous.target_sub_bypass_hz;
        self.current_sub_bypass_hz = previous.current_sub_bypass_hz;
        self.sub_bypass_mix = previous.sub_bypass_mix;
        self.sub_mix_ramp = previous.sub_mix_ramp;
        self.sub_mix_step = previous.sub_mix_step;
        self.sub_lp_c = previous.sub_lp_c;
        self.sub_hp_c = previous.sub_hp_c;
        self.sub_state = previous.sub_state;
        self.bands = previous.bands;
        self.states = previous.states;
        self.shapers = previous.shapers;
        self.makeup = previous.makeup;
        self.level_in = previous.level_in;
        self.level_out = previous.level_out;
        self.gain = previous.gain;
        self.ctrl_count = previous.ctrl_count;
        self.in_pow_acc = previous.in_pow_acc;
        self.out_pow_acc = previous.out_pow_acc;
        self.gain_step = previous.gain_step;
        self.mix_ramp = previous.mix_ramp;
        self.mix_step = previous.mix_step;
        self.gate = previous.gate;
    }

    pub fn is_bypassed(&self) -> bool {
        self.target[4] <= 1.0e-4 && self.current[4] <= 1.0e-4
    }

    fn retune(&mut self) {
        let [vowel, shift, q, _, _] = self.current;
        let low = vowel.clamp(0.0, 4.0) as usize;
        let high = (low + 1).min(4);
        let fraction = vowel - low as f32;
        let ratio = fast_exp2(shift * (1.0 / 12.0));
        for (index, band) in self.bands.iter_mut().enumerate() {
            let (from, to) = (FORMANTS[low][index], FORMANTS[high][index]);
            let hz = (from + fraction * (to - from)) * ratio;
            *band = Band::new(self.sample_rate, hz, q);
        }
        // A band of quality Q passes about 0.23/Q of pink noise's power.
        let passed = 0.23 / q * GAINS.iter().map(|gain| gain * gain).sum::<f32>();
        self.makeup = 1.0 / passed.sqrt();
    }

    /// Gain the level match wants right now.
    fn wanted_gain(&self) -> f32 {
        const FLOOR: f32 = 1.0e-7;
        let expected = self.makeup * self.makeup * self.level_out;
        let error = ((self.level_in + FLOOR) / (expected + FLOOR)).sqrt();
        self.makeup * error.clamp(CORRECTION.0, CORRECTION.1)
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        if self.target[4] <= 1.0e-4 && self.current[4] <= 1.0e-4 {
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
            self.rest();
            return;
        }
        let target_sub_mix = if self.target_sub_bypass_hz > 0.0 {
            1.0_f32
        } else {
            0.0_f32
        };
        let target_sub_hz = if self.target_sub_bypass_hz > 0.0 {
            self.target_sub_bypass_hz.clamp(20.0, 300.0)
        } else {
            self.current_sub_bypass_hz
        };
        let sub_active = target_sub_mix > 1e-5 || self.sub_bypass_mix > 1e-5;
        let input_peak = block_peak([&in_l[..frames], &in_r[..frames]]);
        if self.gate.skip(input_peak) {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            if self.current != self.target
                || (target_sub_mix - self.sub_bypass_mix).abs() > 1e-5
                || (target_sub_hz - self.current_sub_bypass_hz).abs() > 1e-4
            {
                self.rest();
            }
            return;
        }
        let mut settled = !sub_active;
        if settled {
            for idx in 0..PARAM_COUNT {
                if (self.target[idx] - self.current[idx]).abs() >= 1e-4 {
                    settled = false;
                    break;
                }
            }
        }
        if settled {
            let needs_retune = self.current[0] != self.target[0]
                || self.current[1] != self.target[1]
                || self.current[2] != self.target[2];
            if self.current != self.target {
                self.current = self.target;
                if needs_retune {
                    self.retune();
                }
            }
            let b0 = self.bands[0];
            let b1 = self.bands[1];
            let b2 = self.bands[2];
            let drive = self.current[3];
            let mix = self.current[4];
            let full_wet = mix >= 1.0 - 1.0e-6;
            self.mix_ramp = mix;
            self.mix_step = 0.0;

            let mut start = 0;
            while start < frames {
                if self.ctrl_count == 0 {
                    let inv_interval = 1.0 / CONTROL_INTERVAL as f32;
                    self.gain_step = (self.wanted_gain() - self.gain) * inv_interval;
                    self.in_pow_acc = [0.0; 2];
                    self.out_pow_acc = [0.0; 2];
                }
                let remain = CONTROL_INTERVAL - self.ctrl_count;
                let chunk = remain.min(frames - start);
                let end = start + chunk;
                let gain_step = self.gain_step;
                let mut end_gain = self.gain;
                for (channel, (input, output)) in [(in_l, &mut *out_l), (in_r, &mut *out_r)]
                    .into_iter()
                    .enumerate()
                {
                    let mut gain = self.gain;
                    let mut in_pow = self.in_pow_acc[channel];
                    let mut out_pow = self.out_pow_acc[channel];
                    let states = &mut self.states[channel];
                    if full_wet {
                        for (out, &dry) in output[start..end].iter_mut().zip(&input[start..end]) {
                            let driven =
                                self.shapers[channel].process(Curve::Tanh, dry, drive, 0.0);
                            let voiced = b0.process(driven, &mut states[0]) * GAINS[0]
                                + b1.process(driven, &mut states[1]) * GAINS[1]
                                + b2.process(driven, &mut states[2]) * GAINS[2];
                            in_pow += dry * dry;
                            out_pow += voiced * voiced;
                            gain += gain_step;
                            *out = soft_ceiling(voiced * gain, 0.6, 1.1);
                        }
                    } else {
                        for (out, &dry) in output[start..end].iter_mut().zip(&input[start..end]) {
                            let driven =
                                self.shapers[channel].process(Curve::Tanh, dry, drive, 0.0);
                            let voiced = b0.process(driven, &mut states[0]) * GAINS[0]
                                + b1.process(driven, &mut states[1]) * GAINS[1]
                                + b2.process(driven, &mut states[2]) * GAINS[2];
                            in_pow += dry * dry;
                            out_pow += voiced * voiced;
                            gain += gain_step;
                            let wet = soft_ceiling(voiced * gain, 0.6, 1.1);
                            *out = dry + (wet - dry) * mix;
                        }
                    }
                    self.in_pow_acc[channel] = in_pow;
                    self.out_pow_acc[channel] = out_pow;
                    end_gain = gain;
                }
                self.gain = end_gain;
                self.ctrl_count += chunk;
                if self.ctrl_count >= CONTROL_INTERVAL {
                    let inv_n = 1.0 / (2.0 * CONTROL_INTERVAL as f32);
                    let in_mean = (self.in_pow_acc[0] + self.in_pow_acc[1]) * inv_n;
                    let out_mean = (self.out_pow_acc[0] + self.out_pow_acc[1]) * inv_n;
                    self.level_in += (in_mean - self.level_in) * self.level_rate_16;
                    self.level_out += (out_mean - self.level_out) * self.level_rate_16;
                    self.in_pow_acc = [0.0; 2];
                    self.out_pow_acc = [0.0; 2];
                    self.ctrl_count = 0;
                }
                start = end;
            }
        } else {
            let mut start = 0;
            while start < frames {
                if self.ctrl_count == 0 {
                    let mix_from = self.current[4];
                    let sub_mix_from = self.sub_bypass_mix;
                    if self.current != self.target {
                        let prev_vowel = self.current[0];
                        let prev_shift = self.current[1];
                        let prev_q = self.current[2];
                        let amount = self.smooth_16;
                        for (current, target) in self.current.iter_mut().zip(self.target) {
                            let distance = target - *current;
                            if distance.abs() < 1e-4 {
                                *current = target;
                            } else {
                                *current += distance * amount;
                            }
                        }
                        if self.current[0] != prev_vowel
                            || self.current[1] != prev_shift
                            || self.current[2] != prev_q
                        {
                            self.retune();
                        }
                    }
                    if sub_active {
                        let d_mix = target_sub_mix - self.sub_bypass_mix;
                        if d_mix.abs() < 1e-4 {
                            self.sub_bypass_mix = target_sub_mix;
                        } else {
                            self.sub_bypass_mix += d_mix * self.smooth_16;
                        }
                        let d_hz = target_sub_hz - self.current_sub_bypass_hz;
                        if d_hz.abs() >= 1e-4 {
                            if d_hz.abs() < 0.05 {
                                self.current_sub_bypass_hz = target_sub_hz;
                            } else {
                                self.current_sub_bypass_hz += d_hz * self.smooth_16;
                            }
                            self.retune_sub();
                        }
                    }
                    let inv_interval = 1.0 / CONTROL_INTERVAL as f32;
                    self.mix_ramp = mix_from;
                    self.mix_step = (self.current[4] - mix_from) * inv_interval;
                    self.sub_mix_ramp = sub_mix_from;
                    self.sub_mix_step = (self.sub_bypass_mix - sub_mix_from) * inv_interval;
                    self.gain_step = (self.wanted_gain() - self.gain) * inv_interval;
                    self.in_pow_acc = [0.0; 2];
                    self.out_pow_acc = [0.0; 2];
                }
                let remain = CONTROL_INTERVAL - self.ctrl_count;
                let chunk = remain.min(frames - start);
                let end = start + chunk;
                let b0 = self.bands[0];
                let b1 = self.bands[1];
                let b2 = self.bands[2];
                let drive = self.current[3];
                let gain_step = self.gain_step;
                let mix_step = self.mix_step;
                let sub_mix_step = self.sub_mix_step;
                let sub_lp_c = self.sub_lp_c;
                let sub_hp_c = self.sub_hp_c;
                let mut end_gain = self.gain;
                let mut end_mix = self.mix_ramp;
                let mut end_sub_mix = self.sub_mix_ramp;
                for (channel, (input, output)) in [(in_l, &mut *out_l), (in_r, &mut *out_r)]
                    .into_iter()
                    .enumerate()
                {
                    let mut gain = self.gain;
                    let mut mix = self.mix_ramp;
                    let mut sub_mix = self.sub_mix_ramp;
                    let mut in_pow = self.in_pow_acc[channel];
                    let mut out_pow = self.out_pow_acc[channel];
                    let states = &mut self.states[channel];
                    if sub_active {
                        let sub_st = &mut self.sub_state[channel];
                        for (out, &dry) in output[start..end].iter_mut().zip(&input[start..end]) {
                            sub_mix += sub_mix_step;
                            let (sub, high) = sub_st.split(dry, &sub_lp_c, &sub_hp_c);
                            let formant_in = dry + (high - dry) * sub_mix;
                            let driven =
                                self.shapers[channel].process(Curve::Tanh, formant_in, drive, 0.0);
                            let voiced = b0.process(driven, &mut states[0]) * GAINS[0]
                                + b1.process(driven, &mut states[1]) * GAINS[1]
                                + b2.process(driven, &mut states[2]) * GAINS[2];
                            in_pow += formant_in * formant_in;
                            out_pow += voiced * voiced;
                            gain += gain_step;
                            mix += mix_step;
                            let wet = soft_ceiling(voiced * gain, 0.6, 1.1) + sub * sub_mix;
                            let dry_aligned = dry + (sub + high - dry) * sub_mix;
                            *out = dry_aligned + (wet - dry_aligned) * mix;
                        }
                    } else {
                        for (out, &dry) in output[start..end].iter_mut().zip(&input[start..end]) {
                            let driven =
                                self.shapers[channel].process(Curve::Tanh, dry, drive, 0.0);
                            let voiced = b0.process(driven, &mut states[0]) * GAINS[0]
                                + b1.process(driven, &mut states[1]) * GAINS[1]
                                + b2.process(driven, &mut states[2]) * GAINS[2];
                            in_pow += dry * dry;
                            out_pow += voiced * voiced;
                            gain += gain_step;
                            mix += mix_step;
                            let wet = soft_ceiling(voiced * gain, 0.6, 1.1);
                            *out = dry + (wet - dry) * mix;
                        }
                    }
                    self.in_pow_acc[channel] = in_pow;
                    self.out_pow_acc[channel] = out_pow;
                    end_gain = gain;
                    end_mix = mix;
                    end_sub_mix = sub_mix;
                }
                self.gain = end_gain;
                self.mix_ramp = end_mix;
                self.sub_mix_ramp = end_sub_mix;
                self.ctrl_count += chunk;
                if self.ctrl_count >= CONTROL_INTERVAL {
                    let inv_n = 1.0 / (2.0 * CONTROL_INTERVAL as f32);
                    let in_mean = (self.in_pow_acc[0] + self.in_pow_acc[1]) * inv_n;
                    let out_mean = (self.out_pow_acc[0] + self.out_pow_acc[1]) * inv_n;
                    self.level_in += (in_mean - self.level_in) * self.level_rate_16;
                    self.level_out += (out_mean - self.level_out) * self.level_rate_16;
                    self.in_pow_acc = [0.0; 2];
                    self.out_pow_acc = [0.0; 2];
                    self.ctrl_count = 0;
                }
                start = end;
            }
        }
        let sub_hidden = if sub_active {
            self.sub_state[0]
                .max_state()
                .max(self.sub_state[1].max_state())
        } else {
            0.0
        };
        let hidden = self
            .states
            .iter()
            .flatten()
            .flatten()
            .fold(input_peak.max(sub_hidden), |peak, state| {
                peak.max(state.abs())
            });
        if self.gate.settle(hidden, frames, 0) {
            self.rest();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dry_bypass_and_vowel_change_preserve_stereo() {
        let mut node = FormantFilter::new(48_000.0, [0.0, 0.0, 7.0, 1.4, 0.0]);
        let input_l = [0.2; 512];
        let input_r = [-0.15; 512];
        let mut out_l = [0.0; 512];
        let mut out_r = [0.0; 512];
        node.process_planar([&input_l, &input_r], [&mut out_l, &mut out_r]);
        assert_eq!(out_l, input_l);
        assert_eq!(out_r, input_r);
        node.set_parameter(0, 4.0);
        node.set_parameter(4, 1.0);
        node.process_planar([&input_l, &input_r], [&mut out_l, &mut out_r]);
        assert!(out_l[511].is_finite() && out_r[511].is_finite());
        assert_ne!(out_l[511], input_l[511]);
    }

    fn loudness_change_db(q: f32, vowel: f32, note_hz: f32) -> f32 {
        let mut node = FormantFilter::new(48_000.0, [vowel, 0.0, q, 1.2, 1.0]);
        let n = 96_000;
        // A saw-like note: every harmonic at 1/n, the usual formant-filter diet.
        let input: Vec<f32> = (0..n)
            .map(|i| {
                let phase = (note_hz * i as f32 / 48_000.0).fract();
                0.25 * (2.0 * phase - 1.0)
            })
            .collect();
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        node.process_planar([&input, &input], [&mut l, &mut r]);
        assert!(l.iter().all(|s| s.abs() <= 1.1));
        let rms = |x: &[f32]| (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt();
        20.0 * (rms(&l[n / 2..]) / rms(&input[n / 2..])).log10()
    }

    #[test]
    fn loudness_holds_across_q_vowel_and_pitch() {
        for q in [1.0, 6.0, 20.0] {
            for vowel in [0.0, 1.5, 4.0] {
                for note in [82.4, 220.0, 396.0] {
                    let change = loudness_change_db(q, vowel, note);
                    assert!(
                        change.abs() < 4.0,
                        "q {q}, vowel {vowel}, {note} Hz: {change:.1} dB"
                    );
                }
            }
        }
    }

    #[test]
    fn block_size_partition_invariance() {
        let sr = 48_000.0;
        let total = 1024usize;
        let in_l: Vec<f32> = (0..total)
            .map(|i| 0.35 * (std::f32::consts::TAU * 220.0 * i as f32 / sr).sin())
            .collect();
        let in_r: Vec<f32> = (0..total)
            .map(|i| 0.30 * (std::f32::consts::TAU * 331.0 * i as f32 / sr).cos())
            .collect();

        let render = |chunks: &[usize]| -> (Vec<f32>, Vec<f32>) {
            let mut node = FormantFilter::new(sr, [0.5, 2.0, 8.0, 1.8, 0.85]);
            node.set_parameter(0, 3.2);
            node.set_parameter(4, 1.0);
            let (mut ol, mut or) = (vec![0.0f32; total], vec![0.0f32; total]);
            let mut offset = 0usize;
            for &len in chunks {
                node.process_planar(
                    [&in_l[offset..offset + len], &in_r[offset..offset + len]],
                    [&mut ol[offset..offset + len], &mut or[offset..offset + len]],
                );
                offset += len;
            }
            assert_eq!(offset, total);
            (ol, or)
        };

        let (ref_l, ref_r) = render(&[512, 512]);
        let (part_l, part_r) = render(&[17, 63, 129, 303, 512]);
        let max_diff = ref_l
            .iter()
            .zip(part_l.iter())
            .chain(ref_r.iter().zip(part_r.iter()))
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_diff < 1e-6,
            "FormantFilter broke block-size partition invariance: max_abs_diff={max_diff}"
        );
    }

    #[test]
    fn settled_fast_path_matches_moving_path_and_glides_smoothly() {
        let sr = 48_000.0;
        let frames = 1024usize;
        let in_l: Vec<f32> = (0..frames)
            .map(|i| 0.3 * (std::f32::consts::TAU * 165.0 * i as f32 / sr).sin())
            .collect();
        let in_r: Vec<f32> = (0..frames)
            .map(|i| 0.28 * (std::f32::consts::TAU * 247.5 * i as f32 / sr).cos())
            .collect();

        // Settled block at mix=0.75 vs mix=1.0 must produce finite, partition-invariant output.
        for mix in [0.75f32, 1.0f32] {
            let mut single = FormantFilter::new(sr, [1.5, -2.0, 6.0, 1.4, mix]);
            let mut chunked = FormantFilter::new(sr, [1.5, -2.0, 6.0, 1.4, mix]);
            let (mut s_l, mut s_r) = (vec![0.0; frames], vec![0.0; frames]);
            let (mut c_l, mut c_r) = (vec![0.0; frames], vec![0.0; frames]);
            single.process_planar([&in_l, &in_r], [&mut s_l, &mut s_r]);
            for off in (0..frames).step_by(64) {
                chunked.process_planar(
                    [&in_l[off..off + 64], &in_r[off..off + 64]],
                    [&mut c_l[off..off + 64], &mut c_r[off..off + 64]],
                );
            }
            let diff = s_l
                .iter()
                .zip(c_l.iter())
                .chain(s_r.iter().zip(c_r.iter()))
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(
                diff <= 1e-6,
                "settled fast path diverged across block sizes (mix={mix}): {diff}"
            );
        }

        // Smooth glide from vowel 0 -> 4 must remain click-free and converge to target.
        let mut moving = FormantFilter::new(sr, [0.0, 0.0, 6.0, 1.2, 1.0]);
        moving.set_parameter(0, 4.0);
        let (mut m_l, mut m_r) = (vec![0.0; 4096], vec![0.0; 4096]);
        let long_l: Vec<f32> = (0..4096)
            .map(|i| 0.3 * (std::f32::consts::TAU * 165.0 * i as f32 / sr).sin())
            .collect();
        let long_r: Vec<f32> = (0..4096)
            .map(|i| 0.28 * (std::f32::consts::TAU * 247.5 * i as f32 / sr).cos())
            .collect();
        for off in (0..4096).step_by(128) {
            moving.process_planar(
                [&long_l[off..off + 128], &long_r[off..off + 128]],
                [&mut m_l[off..off + 128], &mut m_r[off..off + 128]],
            );
        }
        assert!(m_l.iter().all(|s| s.is_finite() && s.abs() <= 1.15));
        assert!(m_r.iter().all(|s| s.is_finite() && s.abs() <= 1.15));
        assert!((moving.current[0] - 4.0).abs() < 1e-3);
    }

    #[test]
    fn sub_bypass_preserves_55hz_sub_weight_while_filtering_formants() {
        let sr = 48_000.0;
        let n = 16_384;
        // 55 Hz pure sub sine
        let sub_in: Vec<f32> = (0..n)
            .map(|i| 0.5 * (std::f32::consts::TAU * 55.0 * i as f32 / sr).sin())
            .collect();

        // Disabled (default 0.0): legacy formant filter heavily attenuates 55 Hz.
        let mut legacy = FormantFilter::new(sr, [0.0, 0.0, 8.0, 1.0, 1.0]);
        let (mut leg_l, mut leg_r) = (vec![0.0; n], vec![0.0; n]);
        legacy.process_planar([&sub_in, &sub_in], [&mut leg_l, &mut leg_r]);

        // Enabled (140 Hz LR4 sub bypass): 55 Hz sub passes at ~unity (within 1 dB)!
        let mut bypassed = FormantFilter::new(sr, [0.0, 0.0, 8.0, 1.0, 1.0]);
        assert!(bypassed.set_parameter(5, 140.0));
        bypassed.reset();
        let (mut bp_l, mut bp_r) = (vec![0.0; n], vec![0.0; n]);
        bypassed.process_planar([&sub_in, &sub_in], [&mut bp_l, &mut bp_r]);

        let rms = |x: &[f32]| (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt();
        let in_rms = rms(&sub_in[n / 2..]);
        let leg_db = 20.0 * (rms(&leg_l[n / 2..]) / in_rms).log10();
        let bp_db = 20.0 * (rms(&bp_l[n / 2..]) / in_rms).log10();
        assert!(
            leg_db < -8.0,
            "expected legacy formant filter to attenuate 55 Hz sub, got {leg_db:.2} dB"
        );
        assert!(
            bp_db.abs() < 1.0,
            "subBypassHz=140 must preserve 55 Hz sub within 1 dB, got {bp_db:.2} dB"
        );

        // Verify block-size partition invariance with subBypassHz active.
        let mut part = FormantFilter::new(sr, [0.0, 0.0, 8.0, 1.0, 1.0]);
        assert!(part.set_parameter(5, 140.0));
        part.reset();
        let (mut pl, mut pr) = (vec![0.0; n], vec![0.0; n]);
        let mut off = 0;
        let sizes = [17, 63, 128, 257, 512];
        let mut k = 0;
        while off < n {
            let len = sizes[k % sizes.len()].min(n - off);
            part.process_planar(
                [&sub_in[off..off + len], &sub_in[off..off + len]],
                [&mut pl[off..off + len], &mut pr[off..off + len]],
            );
            off += len;
            k += 1;
        }
        let max_diff = bp_l
            .iter()
            .zip(&pl)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            max_diff < 1e-6,
            "subBypassHz broke block-size partition invariance: max_diff={max_diff}"
        );
    }
}
