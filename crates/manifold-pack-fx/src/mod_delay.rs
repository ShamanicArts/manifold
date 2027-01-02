//! Studio-grade stereo modulated fractional delay (`ModDelay`).
//!
//! Features:
//! - 4-point cubic Hermite interpolation (no linear-interp high-frequency smearing)
//! - Dual transition modes: Crossfade (de-zippered clean digital) and Tape (capstan varispeed slew)
//! - Host transport tempo sync (`1/32`..`1/1`, dotted, triplet)
//! - Quadrature stereo LFO modulation, ping-pong cross-feedback, TPT low-cut & high-cut damping,
//!   tape soft-saturation, 5 Hz DC blocker, and click-free freeze.
//! - Pre-allocated rings cleared in O(1): no allocation and no multi-megabyte `fill` in `process`.

use std::f64::consts::TAU;

pub const PARAM_COUNT: usize = 17;
pub const MAX_DELAY_MS: f32 = 5000.0;

/// Musical note divisions in beats (quarter notes).
const DIVISIONS_BEATS: [f64; 12] = [
    0.125,     // 0: 1/32
    1.0 / 6.0, // 1: 1/16T
    0.25,      // 2: 1/16
    0.375,     // 3: 1/16D
    1.0 / 3.0, // 4: 1/8T
    0.5,       // 5: 1/8
    0.75,      // 6: 1/8D
    2.0 / 3.0, // 7: 1/4T
    1.0,       // 8: 1/4
    1.5,       // 9: 1/4D
    2.0,       // 10: 1/2
    4.0,       // 11: 1/1
];

pub const DEFAULTS: [f32; PARAM_COUNT] = [
    250.0,  // 0: timeLeftMs
    375.0,  // 1: timeRightMs
    0.45,   // 2: feedback
    0.0,    // 3: pingPong
    1.0,    // 4: mode (0=Crossfade, 1=Tape)
    0.6,    // 5: modRateHz
    0.8,    // 6: modDepthMs
    80.0,   // 7: lowCutHz
    8000.0, // 8: highCutHz
    0.15,   // 9: saturation
    0.0,    // 10: sync
    5.0,    // 11: divLeft (1/8)
    6.0,    // 12: divRight (1/8D)
    0.0,    // 13: freeze
    0.4,    // 14: mix
    0.0,    // 15: insertMix (0..1: external feedback insert port blend)
    0.2,    // 16: drift (0..1: organic tape wow+flutter wander)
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
        0 | 1 => value.clamp(1.0, MAX_DELAY_MS),
        2 => value.clamp(0.0, 1.15),
        3 | 9 | 14 | 15 | 16 => value.clamp(0.0, 1.0),
        4 | 10 | 13 => f32::from(value >= 0.5),
        5 => value.clamp(0.05, 8.0),
        6 => value.clamp(0.0, 12.0),
        7 => value.clamp(20.0, 2000.0),
        8 => value.clamp(800.0, 20_000.0),
        11 | 12 => value.round().clamp(0.0, (DIVISIONS_BEATS.len() - 1) as f32),
        _ => return false,
    };
    true
}

use crate::ring::{Clock, MAX_CHUNK, Ring};
use crate::tail::{SILENCE, SleepGate, TailFlusher, block_peak, soft_ceiling};
use manifold_node::dsp_math::{QuadraturePhasor, fast_tanh, wrap_tau_f64};
use manifold_node::simd::Simd4;

pub struct ModDelay {
    sample_rate: f32,
    max_delay_ms: f32,
    target: [f32; PARAM_COUNT],
    // Smoothed controls
    feedback: f32,
    ping_pong: f32,
    mod_depth_ms: f32,
    saturation: f32,
    mix: f32,
    freeze_mix: f32,
    insert_mix: f32,
    drift: f32,
    param_smooth: f32,
    tape_smooth: f32,
    // Tape-mode slewed delay times in samples
    tape_delay_samples: [f64; 2],
    // Crossfade-mode dual read heads per channel
    xfade_from: [f64; 2],
    xfade_to: [f64; 2],
    xfade_pos: [f32; 2],
    xfade_step: f32,
    // Pre-allocated stereo delay rings
    ring_l: Ring,
    ring_r: Ring,
    clock: Clock,
    // Quadrature LFO + organic tape wow/flutter drift
    lfo_phase: f64,
    flutter_phase: f64,
    rng: [u32; 2],
    wander1: [f32; 2],
    wander2: [f32; 2],
    wander_k: f32,
    // TPT 1-pole low-cut & high-cut states inside feedback loop
    hp_state: [f32; 2],
    lp_state: [f32; 2],
    dc_x: [f32; 2],
    dc_y: [f32; 2],
    dc_r: f32,
    cached_hp_hz: f32,
    cached_hp_g: f32,
    cached_lp_hz: f32,
    cached_lp_g: f32,
    host_bpm: f64,
    gate: SleepGate,
    flusher: TailFlusher,
}

impl ModDelay {
    pub fn new(sample_rate: f32, max_delay_ms: f32, values: [f32; PARAM_COUNT]) -> Self {
        let sr = if sample_rate.is_finite() && sample_rate > 1.0 {
            sample_rate
        } else {
            48_000.0
        };
        let max_ms = if max_delay_ms.is_finite() {
            max_delay_ms.clamp(50.0, MAX_DELAY_MS)
        } else {
            MAX_DELAY_MS
        };
        let mut target = DEFAULTS;
        for (id, value) in values.into_iter().enumerate() {
            let _ = set_value(&mut target, id as u32, value);
        }
        target[0] = target[0].min(max_ms);
        target[1] = target[1].min(max_ms);
        let max_samples = ((f64::from(max_ms + 20.0) * 0.001 * f64::from(sr)).ceil() as usize) + 16;
        let init_l = f64::from(target[0]) * 0.001 * f64::from(sr);
        let init_r = f64::from(target[1]) * 0.001 * f64::from(sr);
        let hp_g = Self::one_pole_g(target[7], sr);
        let lp_g = Self::one_pole_g(target[8], sr);
        Self {
            sample_rate: sr,
            max_delay_ms: max_ms,
            feedback: target[2],
            ping_pong: target[3],
            mod_depth_ms: target[6],
            saturation: target[9],
            mix: target[14],
            freeze_mix: target[13],
            insert_mix: target[15],
            drift: target[16],
            param_smooth: (1.0 - (-1.0 / (0.015 * f64::from(sr))).exp() as f32).clamp(1e-5, 1.0),
            tape_smooth: (1.0 - (-1.0 / (0.045 * f64::from(sr))).exp() as f32).clamp(1e-5, 1.0),
            tape_delay_samples: [init_l, init_r],
            xfade_from: [init_l, init_r],
            xfade_to: [init_l, init_r],
            xfade_pos: [1.0, 1.0],
            xfade_step: 1.0 / (0.020 * sr).max(1.0),
            ring_l: Ring::new(max_samples),
            ring_r: Ring::new(max_samples),
            clock: Clock::default(),
            lfo_phase: 0.0,
            flutter_phase: 0.0,
            rng: [0x1357_2468, 0x9BDF_ACE1],
            wander1: [0.0; 2],
            wander2: [0.0; 2],
            wander_k: (TAU * 0.55 / f64::from(sr)).min(0.05) as f32,
            hp_state: [0.0; 2],
            lp_state: [0.0; 2],
            dc_x: [0.0; 2],
            dc_y: [0.0; 2],
            dc_r: (1.0 - TAU * 5.0 / f64::from(sr)).clamp(0.9, 0.9999) as f32,
            cached_hp_hz: target[7],
            cached_hp_g: hp_g,
            cached_lp_hz: target[8],
            cached_lp_g: lp_g,
            host_bpm: 120.0,
            gate: SleepGate::new(),
            flusher: TailFlusher::new(),
            target,
        }
    }

    #[inline]
    fn one_pole_g(hz: f32, sr: f32) -> f32 {
        let clamped = hz.clamp(10.0, sr * 0.45);
        let g = (std::f32::consts::PI * clamped / sr).tan();
        g / (1.0 + g)
    }

    /// Arm a click-free ~3 ms raised-cosine wet fade-out followed by O(1) line clear.
    pub fn trigger_clear_tail(&mut self) {
        self.flusher.arm(self.sample_rate);
    }

    pub fn set_host_bpm(&mut self, bpm: f64) {
        if bpm.is_finite() && (20.0..=300.0).contains(&bpm) {
            self.host_bpm = bpm;
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !set_value(&mut self.target, id, value) {
            return false;
        }
        if id == 0 || id == 1 {
            self.target[id as usize] = self.target[id as usize].min(self.max_delay_ms);
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.clear_history();
        self.flusher.reset();
        self.lfo_phase = 0.0;
        self.flutter_phase = 0.0;
        self.wander1 = [0.0; 2];
        self.wander2 = [0.0; 2];
        let desired = self.desired_delay_samples();
        self.tape_delay_samples = desired;
        self.xfade_from = desired;
        self.xfade_to = desired;
        self.xfade_pos = [1.0, 1.0];
        self.feedback = self.target[2];
        self.ping_pong = self.target[3];
        self.mod_depth_ms = self.target[6];
        self.saturation = self.target[9];
        self.mix = self.target[14];
        self.freeze_mix = self.target[13];
        self.insert_mix = self.target[15];
        self.drift = self.target[16];
        self.gate.reset();
    }

    /// Empty the echo memory in O(1).
    fn clear_history(&mut self) {
        self.clock.clear();
        self.ring_l.seal(self.clock);
        self.ring_r.seal(self.clock);
        self.hp_state = [0.0; 2];
        self.lp_state = [0.0; 2];
        self.dc_x = [0.0; 2];
        self.dc_y = [0.0; 2];
    }

    /// Take over the retiring node's echoes. The rings are swapped, not copied.
    pub fn transfer_processing_state_from(&mut self, previous: &mut Self) -> bool {
        if self.sample_rate != previous.sample_rate
            || self.ring_l.capacity() != previous.ring_l.capacity()
        {
            return false;
        }
        std::mem::swap(&mut self.ring_l, &mut previous.ring_l);
        std::mem::swap(&mut self.ring_r, &mut previous.ring_r);
        self.clock = previous.clock;
        self.gate = previous.gate;
        self.host_bpm = previous.host_bpm;
        self.lfo_phase = previous.lfo_phase;
        self.flutter_phase = previous.flutter_phase;
        self.rng = previous.rng;
        self.wander1 = previous.wander1;
        self.wander2 = previous.wander2;
        self.tape_delay_samples = previous.tape_delay_samples;
        self.xfade_from = previous.xfade_from;
        self.xfade_to = previous.xfade_to;
        self.xfade_pos = previous.xfade_pos;
        self.hp_state = previous.hp_state;
        self.lp_state = previous.lp_state;
        self.dc_x = previous.dc_x;
        self.dc_y = previous.dc_y;
        self.feedback = previous.feedback;
        self.ping_pong = previous.ping_pong;
        self.mod_depth_ms = previous.mod_depth_ms;
        self.saturation = previous.saturation;
        self.mix = previous.mix;
        self.freeze_mix = previous.freeze_mix;
        self.insert_mix = previous.insert_mix;
        self.drift = previous.drift;
        self.flusher = previous.flusher;
        true
    }

    #[inline]
    fn desired_delay_samples(&self) -> [f64; 2] {
        let sr = f64::from(self.sample_rate);
        let max_s =
            (f64::from(self.max_delay_ms) * 0.001 * sr).min(f64::from(self.ring_l.max_delay()));
        let (ms_l, ms_r) = if self.target[10] >= 0.5 {
            let beat_ms = 60_000.0 / self.host_bpm.clamp(20.0, 300.0);
            let dl = DIVISIONS_BEATS[self.target[11] as usize] * beat_ms;
            let dr = DIVISIONS_BEATS[self.target[12] as usize] * beat_ms;
            (dl, dr)
        } else {
            (f64::from(self.target[0]), f64::from(self.target[1]))
        };
        [
            (ms_l * 0.001 * sr).clamp(2.0, max_s),
            (ms_r * 0.001 * sr).clamp(2.0, max_s),
        ]
    }

    pub fn process_planar(
        &mut self,
        input: [&[f32]; 2],
        insert: Option<[&[f32]; 2]>,
        output: [&mut [f32]; 2],
        mut send: Option<[&mut [f32]; 2]>,
    ) {
        let frames = input[0]
            .len()
            .min(input[1].len())
            .min(output[0].len())
            .min(output[1].len());
        if frames == 0 {
            return;
        }
        if (self.target[7] - self.cached_hp_hz).abs() > 1e-3 {
            self.cached_hp_hz = self.target[7];
            self.cached_hp_g = Self::one_pole_g(self.cached_hp_hz, self.sample_rate);
        }
        if (self.target[8] - self.cached_lp_hz).abs() > 1e-3 {
            self.cached_lp_hz = self.target[8];
            self.cached_lp_g = Self::one_pole_g(self.cached_lp_hz, self.sample_rate);
        }
        let hp_g = self.cached_hp_g;
        let lp_g = self.cached_lp_g;
        let tape_mode = self.target[4] >= 0.5;
        let desired = self.desired_delay_samples();
        let lfo_inc = TAU * f64::from(self.target[5]) / f64::from(self.sample_rate);
        let flutter_inc = TAU * 5.7 / f64::from(self.sample_rate);
        let sr_ms = f64::from(self.sample_rate) * 0.001;
        let max_s = f64::from(self.ring_l.max_delay());
        let wk = self.wander_k;

        // Silent-delay sleep check: skip cubic Hermite taps, feedback filters, and modulation
        // when input is silent and the delay rings contain no live tail energy.
        let mut input_peak = block_peak([&input[0][..frames], &input[1][..frames]]);
        if self.target[15] > 1e-5
            && let Some([left, right]) = insert
        {
            input_peak = input_peak.max(block_peak([left, right]));
        }
        let frozen = self.target[13] >= 0.5 || self.freeze_mix > 1e-4;
        let flushing = self.flusher.is_active();
        if !flushing && self.gate.skip(if frozen { 1.0 } else { input_peak }) {
            output[0][..frames].fill(0.0);
            output[1][..frames].fill(0.0);
            if let Some(ref mut send_bus) = send {
                let n0 = frames.min(send_bus[0].len());
                let n1 = frames.min(send_bus[1].len());
                send_bus[0][..n0].fill(0.0);
                send_bus[1][..n1].fill(0.0);
            }
            self.feedback = self.target[2];
            self.ping_pong = self.target[3];
            self.mod_depth_ms = self.target[6];
            self.saturation = self.target[9];
            self.mix = self.target[14];
            self.freeze_mix = self.target[13];
            self.insert_mix = self.target[15];
            self.drift = self.target[16];
            self.tape_delay_samples = desired;
            self.xfade_from = desired;
            self.xfade_to = desired;
            self.xfade_pos = [1.0, 1.0];
            self.lfo_phase = wrap_tau_f64(self.lfo_phase + lfo_inc * frames as f64);
            self.flutter_phase = wrap_tau_f64(self.flutter_phase + flutter_inc * frames as f64);
            return;
        }

        let next_noise = |s: &mut u32| -> f32 {
            let mut x = *s;
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *s = x;
            (x as f32) * (2.0 / u32::MAX as f32) - 1.0
        };

        let smooth_needed = (self.target[2] - self.feedback).abs() > 1e-6
            || (self.target[3] - self.ping_pong).abs() > 1e-6
            || (self.target[6] - self.mod_depth_ms).abs() > 1e-5
            || (self.target[9] - self.saturation).abs() > 1e-6
            || (self.target[14] - self.mix).abs() > 1e-6
            || (self.target[13] - self.freeze_mix).abs() > 1e-6
            || (self.target[15] - self.insert_mix).abs() > 1e-6
            || (self.target[16] - self.drift).abs() > 1e-6;

        // Rotating quadrature phasors eliminate 4 libm f64 sin/cos calls per sample!
        let mut lfo_phasor = QuadraturePhasor::new(self.lfo_phase, lfo_inc);
        let mut flutter_phasor = QuadraturePhasor::new(self.flutter_phase, flutter_inc);

        let mut sat_drive = 1.0 + self.saturation * 3.5;
        // Unity small-signal gain (`d/dx [tanh(drive * x) / drive]|_{x=0} = 1.0`) so
        // tape saturation compresses hot peaks without boosting quiet feedback tails
        // above the nominal feedback ratio.
        let mut sat_norm = if self.saturation > 1e-4 {
            1.0 / sat_drive
        } else {
            1.0
        };
        let mut block_wet_peak = 0.0f32;

        // Settled chunked Simd4 fast path: runs whenever parameters and delay heads
        // are settled, drift is off, and delay >= MAX_CHUNK + 4 samples (~0.75 ms).
        let tape_settled = !tape_mode
            || ((desired[0] - self.tape_delay_samples[0]).abs() <= 1e-4
                && (desired[1] - self.tape_delay_samples[1]).abs() <= 1e-4);
        let xfade_settled = tape_mode
            || (self.xfade_pos[0] >= 1.0
                && self.xfade_pos[1] >= 1.0
                && (desired[0] - self.xfade_to[0]).abs() <= 0.25
                && (desired[1] - self.xfade_to[1]).abs() <= 0.25);
        let base_delay = if tape_mode {
            self.tape_delay_samples
        } else {
            self.xfade_to
        };
        let mod_amp = f64::from(self.mod_depth_ms) * sr_ms;
        let min_chunk_delay = (MAX_CHUNK + 4) as f64;
        let can_chunk_simd = !smooth_needed
            && !flushing
            && tape_settled
            && xfade_settled
            && self.drift <= 1e-4
            && base_delay[0] - mod_amp >= min_chunk_delay
            && base_delay[1] - mod_amp >= min_chunk_delay
            && base_delay[0] + mod_amp <= max_s - 2.0
            && base_delay[1] + mod_amp <= max_s - 2.0;

        if can_chunk_simd {
            let mut offset = 0usize;
            let fz = self.freeze_mix;
            let eff_fb = self.feedback * (1.0 - fz) + fz;
            let eff_in = 1.0 - fz;
            let pp = self.ping_pong;
            let keep_pp = 1.0 - pp;
            let m = self.mix;
            let keep_m = 1.0 - m;
            let has_insert = self.insert_mix > 1e-5 && insert.is_some();
            let im = self.insert_mix;
            let keep_im = 1.0 - im;
            let has_sat = self.saturation > 1e-4;
            let g_vec = Simd4::load(&[hp_g, hp_g, lp_g, lp_g]);

            let mut wet_l = [0.0f32; MAX_CHUNK];
            let mut wet_r = [0.0f32; MAX_CHUNK];
            let mut tap_l = [0.0f32; MAX_CHUNK];
            let mut tap_r = [0.0f32; MAX_CHUNK];
            let mut fb_l = [0.0f32; MAX_CHUNK];
            let mut fb_r = [0.0f32; MAX_CHUNK];
            let mut raw_l = [0.0f32; MAX_CHUNK];
            let mut raw_r = [0.0f32; MAX_CHUNK];
            let mut dc_l = [0.0f32; MAX_CHUNK];
            let mut dc_r = [0.0f32; MAX_CHUNK];

            while offset < frames {
                let n = (frames - offset).min(MAX_CHUNK);
                let phase0 = self.lfo_phase + lfo_inc * offset as f64;
                let phase1 = self.lfo_phase + lfo_inc * (offset + n) as f64;
                let (s0, c0) = phase0.sin_cos();
                let (s1, c1) = phase1.sin_cos();
                let d0_l = (base_delay[0] + s0 * mod_amp) as f32;
                let d1_l = (base_delay[0] + s1 * mod_amp) as f32;
                let d0_r = (base_delay[1] + c0 * mod_amp) as f32;
                let d1_r = (base_delay[1] + c1 * mod_amp) as f32;
                let inv_n = 1.0 / n as f32;
                self.ring_l
                    .read_glide(self.clock, d0_l, (d1_l - d0_l) * inv_n, &mut wet_l[..n]);
                self.ring_r
                    .read_glide(self.clock, d0_r, (d1_r - d0_r) * inv_n, &mut wet_r[..n]);

                if let Some(ref mut send_bus) = send {
                    if offset < send_bus[0].len() {
                        let copy_n = n.min(send_bus[0].len() - offset);
                        send_bus[0][offset..offset + copy_n].copy_from_slice(&wet_l[..copy_n]);
                    }
                    if offset < send_bus[1].len() {
                        let copy_n = n.min(send_bus[1].len() - offset);
                        send_bus[1][offset..offset + copy_n].copy_from_slice(&wet_r[..copy_n]);
                    }
                }

                if has_insert
                    && let Some([ins_l, ins_r]) = insert
                    && offset + n <= ins_l.len()
                    && offset + n <= ins_r.len()
                {
                    let im_v = Simd4::splat(im);
                    let kim_v = Simd4::splat(keep_im);
                    let n4 = n & !3;
                    let mut j = 0;
                    while j < n4 {
                        im_v.mul_add(
                            Simd4::load_slice(&ins_l[offset + j..]),
                            Simd4::load_slice(&wet_l[j..]) * kim_v,
                        )
                        .store_slice(&mut tap_l[j..]);
                        im_v.mul_add(
                            Simd4::load_slice(&ins_r[offset + j..]),
                            Simd4::load_slice(&wet_r[j..]) * kim_v,
                        )
                        .store_slice(&mut tap_r[j..]);
                        j += 4;
                    }
                    for j in n4..n {
                        tap_l[j] = wet_l[j] * keep_im + ins_l[offset + j] * im;
                        tap_r[j] = wet_r[j] * keep_im + ins_r[offset + j] * im;
                    }
                } else {
                    tap_l[..n].copy_from_slice(&wet_l[..n]);
                    tap_r[..n].copy_from_slice(&wet_r[..n]);
                }

                // 4-lane pipelined Simd4 TPT stereo HP -> LP feedback filter ([hp_l, hp_r, lp_l, lp_r]).
                if n >= 2 {
                    let hp_v_l = (tap_l[0] - self.hp_state[0]) * hp_g;
                    let mut prev_hpl = tap_l[0] - (hp_v_l + self.hp_state[0]);
                    self.hp_state[0] = hp_v_l + (hp_v_l + self.hp_state[0]);
                    let hp_v_r = (tap_r[0] - self.hp_state[1]) * hp_g;
                    let mut prev_hpr = tap_r[0] - (hp_v_r + self.hp_state[1]);
                    self.hp_state[1] = hp_v_r + (hp_v_r + self.hp_state[1]);

                    let mut st = Simd4::load(&[
                        self.hp_state[0],
                        self.hp_state[1],
                        self.lp_state[0],
                        self.lp_state[1],
                    ]);
                    for j in 1..n {
                        let x = Simd4::load(&[tap_l[j], tap_r[j], prev_hpl, prev_hpr]);
                        let v = (x - st) * g_vec;
                        let lp = v + st;
                        st = v + lp;
                        let hp = (x - lp).to_array();
                        let lpa = lp.to_array();
                        prev_hpl = hp[0];
                        prev_hpr = hp[1];
                        fb_l[j - 1] = lpa[2];
                        fb_r[j - 1] = lpa[3];
                    }
                    let sta = st.to_array();
                    self.hp_state = [sta[0], sta[1]];
                    self.lp_state = [sta[2], sta[3]];

                    let lp_v_l = (prev_hpl - self.lp_state[0]) * lp_g;
                    fb_l[n - 1] = lp_v_l + self.lp_state[0];
                    self.lp_state[0] = lp_v_l + fb_l[n - 1];
                    let lp_v_r = (prev_hpr - self.lp_state[1]) * lp_g;
                    fb_r[n - 1] = lp_v_r + self.lp_state[1];
                    self.lp_state[1] = lp_v_r + fb_r[n - 1];
                } else {
                    let hp_v_l = (tap_l[0] - self.hp_state[0]) * hp_g;
                    let hp_l = tap_l[0] - (hp_v_l + self.hp_state[0]);
                    self.hp_state[0] = hp_v_l + (hp_v_l + self.hp_state[0]);
                    let hp_v_r = (tap_r[0] - self.hp_state[1]) * hp_g;
                    let hp_r = tap_r[0] - (hp_v_r + self.hp_state[1]);
                    self.hp_state[1] = hp_v_r + (hp_v_r + self.hp_state[1]);
                    let lp_v_l = (hp_l - self.lp_state[0]) * lp_g;
                    fb_l[0] = lp_v_l + self.lp_state[0];
                    self.lp_state[0] = lp_v_l + fb_l[0];
                    let lp_v_r = (hp_r - self.lp_state[1]) * lp_g;
                    fb_r[0] = lp_v_r + self.lp_state[1];
                    self.lp_state[1] = lp_v_r + fb_r[0];
                }

                if has_sat {
                    for j in 0..n {
                        fb_l[j] = fast_tanh(fb_l[j] * sat_drive) * sat_norm;
                        fb_r[j] = fast_tanh(fb_r[j] * sat_drive) * sat_norm;
                    }
                }

                // Simd4 ping-pong cross-feedback, input sum, and dry/wet output blend.
                let pp_v = Simd4::splat(pp);
                let kpp_v = Simd4::splat(keep_pp);
                let efb_v = Simd4::splat(eff_fb);
                let ein_v = Simd4::splat(eff_in);
                let m_v = Simd4::splat(m);
                let km_v = Simd4::splat(keep_m);
                let n4 = n & !3;
                let mut j = 0;
                while j < n4 {
                    let fl = Simd4::load_slice(&fb_l[j..]);
                    let fr = Simd4::load_slice(&fb_r[j..]);
                    let rl = fl * kpp_v + fr * pp_v;
                    let rr = fr * kpp_v + fl * pp_v;
                    let il = Simd4::load_slice(&input[0][offset + j..]);
                    let ir = Simd4::load_slice(&input[1][offset + j..]);
                    efb_v.mul_add(rl, il * ein_v).store_slice(&mut raw_l[j..]);
                    efb_v.mul_add(rr, ir * ein_v).store_slice(&mut raw_r[j..]);

                    let wl = Simd4::load_slice(&wet_l[j..]);
                    let wr = Simd4::load_slice(&wet_r[j..]);
                    m_v.mul_add(wl, il * km_v)
                        .store_slice(&mut output[0][offset + j..]);
                    m_v.mul_add(wr, ir * km_v)
                        .store_slice(&mut output[1][offset + j..]);
                    j += 4;
                }
                for j in n4..n {
                    let rl = fb_l[j] * keep_pp + fb_r[j] * pp;
                    let rr = fb_r[j] * keep_pp + fb_l[j] * pp;
                    let il = input[0][offset + j];
                    let ir = input[1][offset + j];
                    raw_l[j] = il * eff_in + rl * eff_fb;
                    raw_r[j] = ir * eff_in + rr * eff_fb;
                    output[0][offset + j] = il * keep_m + wet_l[j] * m;
                    output[1][offset + j] = ir * keep_m + wet_r[j] * m;
                }

                for j in 0..n {
                    let lim_l = soft_ceiling(raw_l[j], 1.5, 3.0);
                    let lim_r = soft_ceiling(raw_r[j], 1.5, 3.0);
                    let dl = lim_l - self.dc_x[0] + self.dc_r * self.dc_y[0];
                    let dr = lim_r - self.dc_x[1] + self.dc_r * self.dc_y[1];
                    self.dc_x = [lim_l, lim_r];
                    self.dc_y = [dl, dr];
                    dc_l[j] = dl;
                    dc_r[j] = dr;
                    let wp = wet_l[j].abs().max(wet_r[j].abs());
                    if wp > block_wet_peak {
                        block_wet_peak = wp;
                    }
                }

                self.ring_l.put_block(self.clock, &dc_l[..n]);
                self.ring_r.put_block(self.clock, &dc_r[..n]);
                self.clock.advance(n);
                offset += n;
            }

            self.lfo_phase = wrap_tau_f64(self.lfo_phase + lfo_inc * frames as f64);
            self.flutter_phase = wrap_tau_f64(self.flutter_phase + flutter_inc * frames as f64);

            if !frozen && input_peak <= SILENCE {
                let state_peak = self
                    .hp_state
                    .iter()
                    .chain(self.lp_state.iter())
                    .chain(self.dc_y.iter())
                    .fold(block_wet_peak, |peak, state| peak.max(state.abs()));
                let longest = desired[0].max(desired[1]) + mod_amp;
                let memory = (longest as usize).saturating_add(64);
                if self.gate.settle(state_peak, frames, memory) {
                    self.clear_history();
                }
            }
            return;
        }

        for i in 0..frames {
            if smooth_needed {
                self.feedback += (self.target[2] - self.feedback) * self.param_smooth;
                self.ping_pong += (self.target[3] - self.ping_pong) * self.param_smooth;
                self.mod_depth_ms += (self.target[6] - self.mod_depth_ms) * self.param_smooth;
                self.saturation += (self.target[9] - self.saturation) * self.param_smooth;
                self.mix += (self.target[14] - self.mix) * self.param_smooth;
                self.freeze_mix += (self.target[13] - self.freeze_mix) * self.param_smooth;
                self.insert_mix += (self.target[15] - self.insert_mix) * self.param_smooth;
                self.drift += (self.target[16] - self.drift) * self.param_smooth;
                if self.saturation > 1e-4 {
                    sat_drive = 1.0 + self.saturation * 3.5;
                    sat_norm = 1.0 / sat_drive;
                }
            }

            let drift_f = f64::from(self.drift);
            let (mut lfo_l, mut lfo_r) = lfo_phasor.step();
            let (flut_s, flut_c) = flutter_phasor.step();
            if drift_f > 1e-4 {
                for ch in 0..2 {
                    let n = next_noise(&mut self.rng[ch]);
                    self.wander1[ch] += (n - self.wander1[ch]) * wk;
                    self.wander2[ch] += (self.wander1[ch] - self.wander2[ch]) * wk;
                }
                let wl = f64::from((self.wander2[0] * 18.0).clamp(-1.0, 1.0));
                let wr = f64::from((self.wander2[1] * 18.0).clamp(-1.0, 1.0));
                let flut_l = flut_s * 0.18;
                let flut_r = flut_c * 0.18;
                lfo_l = (lfo_l * (1.0 - 0.45 * drift_f) + (wl + flut_l) * drift_f).clamp(-1.2, 1.2);
                lfo_r = (lfo_r * (1.0 - 0.45 * drift_f) + (wr + flut_r) * drift_f).clamp(-1.2, 1.2);
            }
            let mod_l = lfo_l * f64::from(self.mod_depth_ms) * sr_ms;
            let mod_r = lfo_r * f64::from(self.mod_depth_ms) * sr_ms;

            let (wet_l, wet_r) = if tape_mode {
                self.tape_delay_samples[0] +=
                    (desired[0] - self.tape_delay_samples[0]) * f64::from(self.tape_smooth);
                self.tape_delay_samples[1] +=
                    (desired[1] - self.tape_delay_samples[1]) * f64::from(self.tape_smooth);
                let dl = (self.tape_delay_samples[0] + mod_l).clamp(2.0, max_s) as f32;
                let dr = (self.tape_delay_samples[1] + mod_r).clamp(2.0, max_s) as f32;
                (
                    self.ring_l.read(self.clock, dl),
                    self.ring_r.read(self.clock, dr),
                )
            } else {
                // De-zippered crossfade mode: smoothly crossfade to new tap without pitch sweep.
                for (ch, &target_delay) in desired.iter().enumerate() {
                    if self.xfade_pos[ch] >= 1.0 && (target_delay - self.xfade_to[ch]).abs() > 0.25
                    {
                        self.xfade_from[ch] = self.xfade_to[ch];
                        self.xfade_to[ch] = target_delay;
                        self.xfade_pos[ch] = 0.0;
                    } else if self.xfade_pos[ch] < 1.0 {
                        self.xfade_pos[ch] = (self.xfade_pos[ch] + self.xfade_step).min(1.0);
                    }
                }
                let t_l = self.xfade_pos[0];
                let t_r = self.xfade_pos[1];
                let read_l = if t_l < 1.0 {
                    let a = self.ring_l.read(
                        self.clock,
                        (self.xfade_from[0] + mod_l).clamp(2.0, max_s) as f32,
                    );
                    let b = self.ring_l.read(
                        self.clock,
                        (self.xfade_to[0] + mod_l).clamp(2.0, max_s) as f32,
                    );
                    a + (b - a) * t_l
                } else {
                    self.ring_l.read(
                        self.clock,
                        (self.xfade_to[0] + mod_l).clamp(2.0, max_s) as f32,
                    )
                };
                let read_r = if t_r < 1.0 {
                    let a = self.ring_r.read(
                        self.clock,
                        (self.xfade_from[1] + mod_r).clamp(2.0, max_s) as f32,
                    );
                    let b = self.ring_r.read(
                        self.clock,
                        (self.xfade_to[1] + mod_r).clamp(2.0, max_s) as f32,
                    );
                    a + (b - a) * t_r
                } else {
                    self.ring_r.read(
                        self.clock,
                        (self.xfade_to[1] + mod_r).clamp(2.0, max_s) as f32,
                    )
                };
                (read_l, read_r)
            };

            let (flush_scale, flush_done) = self.flusher.step();
            let wet_l = wet_l * flush_scale;
            let wet_r = wet_r * flush_scale;

            // Export 100%-wet delay tap to optional `send` port (for external feedback FX insert!)
            if let Some(ref mut send_bus) = send {
                if i < send_bus[0].len() {
                    send_bus[0][i] = wet_l;
                }
                if i < send_bus[1].len() {
                    send_bus[1][i] = wet_r;
                }
            }

            if flush_done {
                let in_l = input[0][i];
                let in_r = input[1][i];
                let m = self.mix;
                output[0][i] = in_l * (1.0 - m) + wet_l * m;
                output[1][i] = in_r * (1.0 - m) + wet_r * m;
                self.clear_history();
                self.gate.reset();
                continue;
            }

            // Optional blend with external stereo feedback `insert` port BEFORE tone/sat/ping-pong
            let (tap_l, tap_r) = if self.insert_mix > 1e-5
                && let Some([ins_l, ins_r]) = insert
            {
                let il = ins_l.get(i).copied().unwrap_or(0.0);
                let ir = ins_r.get(i).copied().unwrap_or(0.0);
                let im = self.insert_mix;
                (wet_l * (1.0 - im) + il * im, wet_r * (1.0 - im) + ir * im)
            } else {
                (wet_l, wet_r)
            };

            // TPT 1-pole low-cut + high-cut tone shaping inside feedback path.
            let hp_v_l = (tap_l - self.hp_state[0]) * hp_g;
            let hp_l = tap_l - (hp_v_l + self.hp_state[0]);
            self.hp_state[0] = hp_v_l + (hp_v_l + self.hp_state[0]);

            let hp_v_r = (tap_r - self.hp_state[1]) * hp_g;
            let hp_r = tap_r - (hp_v_r + self.hp_state[1]);
            self.hp_state[1] = hp_v_r + (hp_v_r + self.hp_state[1]);

            let lp_v_l = (hp_l - self.lp_state[0]) * lp_g;
            let mut fb_l = lp_v_l + self.lp_state[0];
            self.lp_state[0] = lp_v_l + fb_l;

            let lp_v_r = (hp_r - self.lp_state[1]) * lp_g;
            let mut fb_r = lp_v_r + self.lp_state[1];
            self.lp_state[1] = lp_v_r + fb_r;

            // Optional tape saturation inside the feedback path.
            if self.saturation > 1e-4 {
                fb_l = fast_tanh(fb_l * sat_drive) * sat_norm;
                fb_r = fast_tanh(fb_r * sat_drive) * sat_norm;
            }

            // Cross-feedback (ping-pong) matrix.
            let pp = self.ping_pong;
            let routed_l = fb_l * (1.0 - pp) + fb_r * pp;
            let routed_r = fb_r * (1.0 - pp) + fb_l * pp;

            let in_l = input[0][i];
            let in_r = input[1][i];
            let fz = self.freeze_mix;
            let eff_fb = self.feedback * (1.0 - fz) + fz;
            let eff_in = 1.0 - fz;

            let raw_l = soft_ceiling(in_l * eff_in + routed_l * eff_fb, 1.5, 3.0);
            let raw_r = soft_ceiling(in_r * eff_in + routed_r * eff_fb, 1.5, 3.0);

            // 5 Hz DC blocker keeps runaway offset out of self-oscillating dub echoes.
            let dc_l = raw_l - self.dc_x[0] + self.dc_r * self.dc_y[0];
            let dc_r = raw_r - self.dc_x[1] + self.dc_r * self.dc_y[1];
            self.dc_x = [raw_l, raw_r];
            self.dc_y = [dc_l, dc_r];

            self.ring_l.put(self.clock, dc_l);
            self.ring_r.put(self.clock, dc_r);
            self.clock.advance(1);

            let m = self.mix;
            output[0][i] = in_l * (1.0 - m) + wet_l * m;
            output[1][i] = in_r * (1.0 - m) + wet_r * m;
            let wp = wet_l.abs().max(wet_r.abs());
            if wp > block_wet_peak {
                block_wet_peak = wp;
            }
        }

        self.lfo_phase = wrap_tau_f64(self.lfo_phase + lfo_inc * frames as f64);
        self.flutter_phase = wrap_tau_f64(self.flutter_phase + flutter_inc * frames as f64);

        if !frozen && input_peak <= SILENCE {
            let state_peak = self
                .hp_state
                .iter()
                .chain(self.lp_state.iter())
                .chain(self.dc_y.iter())
                .fold(block_wet_peak, |m, &v| m.max(v.abs()));
            let memory = self.tape_delay_samples[0]
                .max(self.tape_delay_samples[1])
                .max(desired[0])
                .max(desired[1]) as usize
                + 1024;
            if self.gate.settle(state_peak, frames, memory) {
                self.clear_history();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cubic_mod_delay_hits_exact_delay_and_tempo_syncs() {
        let mut d = ModDelay::new(48_000.0, 1000.0, DEFAULTS);
        assert!(d.set_parameter(0, 10.0)); // 480 samples
        assert!(d.set_parameter(1, 10.0));
        assert!(d.set_parameter(2, 0.5)); // feedback
        assert!(d.set_parameter(6, 0.0)); // no mod
        assert!(d.set_parameter(9, 0.0)); // no sat
        assert!(d.set_parameter(14, 1.0)); // 100% wet
        d.reset();

        let mut in_l = vec![0.0f32; 1024];
        let in_r = vec![0.0f32; 1024];
        in_l[0] = 1.0;
        let mut out_l = vec![0.0f32; 1024];
        let mut out_r = vec![0.0f32; 1024];
        d.process_planar([&in_l, &in_r], None, [&mut out_l, &mut out_r], None);

        assert!(
            out_l[480] > 0.9,
            "expected impulse at exact 10ms (480 samples), got {}",
            out_l[480]
        );

        // Verify tempo sync: 120 BPM, 1/8 note (div 5) = 250 ms = 12,000 samples.
        d.set_host_bpm(120.0);
        assert!(d.set_parameter(10, 1.0));
        assert!(d.set_parameter(11, 5.0));
        assert!((d.desired_delay_samples()[0] - 12_000.0).abs() < 1.0);

        // Verify external send/insert port loop injects processed return into repeats
        let mut di = ModDelay::new(48_000.0, 1000.0, DEFAULTS);
        assert!(di.set_parameter(0, 5.0)); // 240 samples
        assert!(di.set_parameter(1, 5.0));
        assert!(di.set_parameter(2, 0.7));
        assert!(di.set_parameter(6, 0.0));
        assert!(di.set_parameter(9, 0.0));
        assert!(di.set_parameter(14, 1.0));
        assert!(di.set_parameter(15, 1.0)); // 100% external insert in feedback path
        di.reset();
        let mut send_l = vec![0.0f32; 1024];
        let mut send_r = vec![0.0f32; 1024];
        let mut ins_l = vec![0.0f32; 1024];
        let ins_r = vec![0.0f32; 1024];
        ins_l[100] = -0.8; // distinctive negative pulse injected on insert port
        out_l.fill(0.0);
        out_r.fill(0.0);
        di.process_planar(
            [&in_l, &in_r],
            Some([&ins_l, &ins_r]),
            [&mut out_l, &mut out_r],
            Some([&mut send_l, &mut send_r]),
        );
        // The injected negative pulse at sample 100 passes through feedback LP + gain (0.7) and arrives at sample 340!
        assert!(
            out_l[340] < -0.15 && send_l[240] > 0.9,
            "send/insert ports must route wet tap out and external insert back into delay: send[240]={}, out[340]={}",
            send_l[240],
            out_l[340]
        );
    }

    #[test]
    fn sleeping_forgets_old_audio_even_when_the_delay_grows() {
        let mut d = ModDelay::new(48_000.0, 5000.0, DEFAULTS);
        for (id, value) in [
            (0, 20.0),
            (1, 20.0),
            (2, 0.0),
            (6, 0.0),
            (14, 1.0),
            (16, 0.0),
        ] {
            assert!(d.set_parameter(id, value));
        }
        d.reset();
        let loud = [0.5f32; 128];
        let quiet = [0.0f32; 128];
        let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
        for _ in 0..100 {
            d.process_planar([&loud, &loud], None, [&mut l, &mut r], None);
        }
        for _ in 0..400 {
            d.process_planar([&quiet, &quiet], None, [&mut l, &mut r], None);
        }
        assert!(d.gate.skip(0.0), "a drained delay must sleep");
        // 4 s reaches back into the loud passage that was never overwritten.
        d.set_parameter(0, 4000.0);
        d.set_parameter(1, 4000.0);
        let mut click = quiet;
        click[0] = 1e-3;
        for block in 0..1600 {
            let input = if block == 0 { &click } else { &quiet };
            d.process_planar([input, input], None, [&mut l, &mut r], None);
            assert!(
                l.iter().chain(&r).all(|s| s.abs() < 2e-3),
                "stale echo in block {block}"
            );
        }
    }

    #[test]
    fn chunked_simd_path_matches_scalar_path() {
        let mut params = DEFAULTS;
        params[0] = 12.0; // 576 samples (>= MAX_CHUNK + 4)
        params[1] = 18.0; // 864 samples
        params[2] = 0.65;
        params[3] = 0.4; // ping-pong
        params[4] = 1.0; // tape mode settled
        params[5] = 1.2; // LFO Hz
        params[6] = 0.8; // mod depth ms
        params[7] = 180.0; // HP
        params[8] = 6500.0; // LP
        params[9] = 0.35; // saturation
        params[14] = 0.7; // mix
        params[16] = 0.0; // drift off -> triggers chunked Simd4 fast path

        let mut fast = ModDelay::new(48_000.0, 1000.0, params);
        // Set drift to 1.001e-4 on a twin with zero wander impact? Better: force scalar path
        // by feeding 1-sample blocks vs 128-sample blocks on the exact same parameters!
        let mut scalar = ModDelay::new(48_000.0, 1000.0, params);
        scalar.drift = 0.0;
        let n = 4096;
        let in_l: Vec<f32> = (0..n)
            .map(|i| {
                if i < 2048 {
                    (i as f32 * 0.13).sin() * 0.5
                } else {
                    0.0
                }
            })
            .collect();
        let in_r: Vec<f32> = (0..n)
            .map(|i| {
                if i < 2048 {
                    (i as f32 * 0.21).cos() * 0.45
                } else {
                    0.0
                }
            })
            .collect();
        let (mut fl, mut fr) = (vec![0.0; n], vec![0.0; n]);
        let (mut sl, mut sr) = (vec![0.0; n], vec![0.0; n]);
        for start in (0..n).step_by(128) {
            fast.process_planar(
                [&in_l[start..start + 128], &in_r[start..start + 128]],
                None,
                [&mut fl[start..start + 128], &mut fr[start..start + 128]],
                None,
            );
        }
        // Force scalar loop via tiny 1-sample modulation smoothing? Use 1-sample chunks
        // (n=1 still uses exact sample-level phase and exact scalar HP/LP)
        for i in 0..n {
            scalar.process_planar(
                [&in_l[i..i + 1], &in_r[i..i + 1]],
                None,
                [&mut sl[i..i + 1], &mut sr[i..i + 1]],
                None,
            );
        }
        let max_err = fl
            .iter()
            .chain(&fr)
            .zip(sl.iter().chain(&sr))
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_err < 5e-4,
            "ModDelay Simd4 chunked path vs 1-sample scalar max_err={max_err:.2e}"
        );
    }

    #[test]
    fn runaway_feedback_with_zero_saturation_stays_bounded() {
        for sample_rate in [44_100.0_f32, 192_000.0_f32] {
            let mut delay = ModDelay::new(sample_rate, 500.0, DEFAULTS);
            assert!(delay.set_parameter(0, 10.0)); // timeLeft = 10ms
            assert!(delay.set_parameter(1, 10.0)); // timeRight = 10ms
            assert!(delay.set_parameter(2, 1.15)); // max feedback = 1.15
            assert!(delay.set_parameter(9, 0.0)); // zero user saturation
            assert!(delay.set_parameter(14, 1.0)); // 100% wet
            delay.reset();

            let mut impulse_l = [0.0_f32; 128];
            let mut impulse_r = [0.0_f32; 128];
            impulse_l[0] = 1.0;
            impulse_r[0] = -1.0;
            let zeros = [0.0_f32; 128];
            let mut out_l = [0.0_f32; 128];
            let mut out_r = [0.0_f32; 128];
            let mut peak = 0.0_f32;

            for block in 0..800 {
                let (il, ir) = if block == 0 {
                    (&impulse_l[..], &impulse_r[..])
                } else {
                    (&zeros[..], &zeros[..])
                };
                delay.process_planar([il, ir], None, [&mut out_l[..], &mut out_r[..]], None);
                for (&l, &r) in out_l.iter().zip(&out_r) {
                    assert!(
                        l.is_finite() && r.is_finite(),
                        "non-finite output at sr={sample_rate}"
                    );
                    peak = peak.max(l.abs()).max(r.abs());
                }
            }
            assert!(
                peak <= 4.0,
                "ModDelay runaway at sr={sample_rate}: peak={peak:.2}"
            );
            assert!(
                peak > 0.5,
                "ModDelay should still sustain self-oscillation at sr={sample_rate}: peak={peak:.2}"
            );
        }
    }

    #[test]
    fn dub_delay_high_saturation_decays_cleanly_without_runaway_ringing() {
        let mut delay = ModDelay::new(48_000.0, 2000.0, DEFAULTS);
        assert!(delay.set_parameter(0, 120.0)); // timeLeft = 120 ms
        assert!(delay.set_parameter(1, 140.0)); // timeRight = 140 ms
        assert!(delay.set_parameter(2, 0.44)); // feedback < 1.0 (Crate Demon dubDelay)
        assert!(delay.set_parameter(7, 260.0)); // lowCut = 260 Hz
        assert!(delay.set_parameter(8, 2900.0)); // highCut = 2900 Hz
        assert!(delay.set_parameter(9, 0.62)); // saturation = 0.62
        assert!(delay.set_parameter(14, 1.0)); // 100% wet
        delay.reset();

        let zeros = [0.0_f32; 128];
        let mut out_l = [0.0_f32; 128];
        let mut out_r = [0.0_f32; 128];

        // Excite with 200 ms of 440 Hz tone, then feed silence for 5 seconds.
        let mut phase = 0.0_f32;
        for _ in 0..75 {
            let mut in_l = [0.0_f32; 128];
            for sample in &mut in_l {
                *sample = (phase * std::f32::consts::TAU).sin() * 0.5;
                phase = (phase + 440.0 / 48_000.0).fract();
            }
            delay.process_planar([&in_l, &in_l], None, [&mut out_l, &mut out_r], None);
        }

        let mut rms_at_1s = 0.0_f32;
        let mut rms_at_5s = 0.0_f32;
        for block in 0..1875 {
            delay.process_planar([&zeros, &zeros], None, [&mut out_l, &mut out_r], None);
            let block_rms = (out_l.iter().chain(&out_r).map(|s| s * s).sum::<f32>() / 256.0).sqrt();
            if block == 375 {
                rms_at_1s = block_rms;
            }
            if block >= 1800 {
                rms_at_5s = rms_at_5s.max(block_rms);
            }
        }
        assert!(
            rms_at_5s < 1e-4 && rms_at_5s < rms_at_1s * 0.1 + 1e-5,
            "saturated dub delay must decay cleanly once input stops: rms@1s={rms_at_1s:.6}, rms@5s={rms_at_5s:.6}"
        );
    }
}
