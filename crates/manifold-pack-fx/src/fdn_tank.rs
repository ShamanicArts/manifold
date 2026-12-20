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
//! - Blockwise processing on the shared [`crate::tank`] kernel; no heap
//!   allocation and no buffer clearing in `process`.

use crate::ring::{Clock, Ring};
use crate::tail::{DcBlocker, SleepGate, block_peak, glide_coefficient, soft_ceiling};
use crate::tank::{
    BlockAllpass, CHUNK, DelayBank, LEFT_SIGNS, LINES, MIN_DELAY, RIGHT_SIGNS, Row, Rows,
    SILENT_ROWS, Wander, collect, scatter_hadamard, scatter_householder, scatter_plate,
};
use std::f64::consts::TAU;

pub const PARAM_COUNT: usize = 18;
pub const NUM_CHANNELS: usize = LINES;
pub const NUM_TOPOLOGIES: usize = 3;
const MAX_SIZE: f32 = 3.0;
const MAX_PRE_DELAY_MS: f32 = 250.0;
const MAX_MOD_MS: f64 = 2.4;
const WARP_PIVOT_MS: f64 = 55.0;

/// Mutually prime / exponentially spread base tank lengths in milliseconds (`size = 1.0, warp = 0.0`).
const BASE_DELAY_MS: [f64; NUM_CHANNELS] = [21.13, 27.97, 35.19, 43.47, 52.69, 62.87, 73.91, 86.27];

/// Mutually prime internal structural allpass lengths (ms) per channel for `tankDiffuse`.
const TANK_AP_MS: [f64; NUM_CHANNELS] = [2.71, 3.53, 4.39, 5.23, 6.31, 7.43, 8.59, 9.77];

/// 4-stage stereo input pre-diffuser allpass lengths (ms) applied after pre-delay so early
/// percussion transients bloom into a smooth Gaussian diffuse field (`t_mix < 60 ms`) without
/// perturbing the tank's Jot RT60 loop lengths.
const INPUT_DIFF_MS: [[f32; 4]; 2] = [[2.31, 4.97, 8.17, 13.43], [2.71, 4.57, 8.83, 12.61]];
const INPUT_DIFF_GAINS: [f32; 4] = [0.68, 0.66, 0.62, 0.56];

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

/// Controls that glide, refreshed once per chunk.
#[derive(Clone, Copy, PartialEq)]
struct Glides {
    size: f32,
    warp: f32,
    tank_diffuse: f32,
    pre_delay_ms: f32,
    mod_depth: f32,
    drift: f32,
    width: f32,
    ducking: f32,
    insert_mix: f32,
    freeze: f32,
    mix: f32,
}

impl Glides {
    fn landed(target: &[f32; PARAM_COUNT]) -> Self {
        Self {
            size: target[2],
            warp: target[13],
            tank_diffuse: target[14],
            pre_delay_ms: target[9],
            mod_depth: target[8],
            drift: target[15],
            width: target[16],
            ducking: target[17],
            insert_mix: target[10],
            freeze: target[11],
            mix: target[12],
        }
    }

    fn approach(&mut self, goal: &Self, amount: f32) {
        let step = |current: &mut f32, goal: f32| {
            let distance = goal - *current;
            if distance.abs() < 1e-5 {
                *current = goal;
            } else {
                *current += distance * amount;
            }
        };
        step(&mut self.size, goal.size);
        step(&mut self.warp, goal.warp);
        step(&mut self.tank_diffuse, goal.tank_diffuse);
        step(&mut self.pre_delay_ms, goal.pre_delay_ms);
        step(&mut self.mod_depth, goal.mod_depth);
        step(&mut self.drift, goal.drift);
        step(&mut self.width, goal.width);
        step(&mut self.ducking, goal.ducking);
        step(&mut self.insert_mix, goal.insert_mix);
        step(&mut self.freeze, goal.freeze);
        step(&mut self.mix, goal.mix);
    }
}

/// Per-line decay gains derived from the decay controls and line lengths.
#[derive(Clone, Copy, Default)]
struct Decay {
    /// `[size, warp, decay, high multiplier, bass multiplier, high Hz, low Hz]`.
    key: [f32; 7],
    length_ms: [f32; LINES],
    mid: [f32; LINES],
    high: [f32; LINES],
    low: [f32; LINES],
    high_coefficient: f32,
    low_coefficient: f32,
}

impl Decay {
    fn resolve(&mut self, key: [f32; 7], sample_rate: f32) {
        if key
            .iter()
            .zip(self.key)
            .all(|(new, old)| (new - old).abs() <= 1e-4)
        {
            return;
        }
        self.key = key;
        let [size, warp, decay, high_mult, bass_mult, high_hz, low_hz] = key.map(f64::from);
        let sr = f64::from(sample_rate);
        self.high_coefficient = (1.0 - (-TAU * high_hz / sr).exp()) as f32;
        self.low_coefficient = (1.0 - (-TAU * low_hz / sr).exp()) as f32;
        for line in 0..LINES {
            let ms = warped_delay_ms(line, size, warp);
            let gain = |seconds: f64| 10.0f64.powf(-3.0 * ms * 0.001 / seconds);
            let mid = gain(decay).min(0.9995);
            self.length_ms[line] = ms as f32;
            self.mid[line] = mid as f32;
            self.high[line] = gain(decay * high_mult).min(mid) as f32;
            self.low[line] = gain(decay * bass_mult).min(0.9995) as f32;
        }
    }
}

pub struct FdnTank {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    glides: Glides,
    smooth: f32,
    pre: [Ring; 2],
    pre_clock: Clock,
    pre_delay: f32,
    input_diff: [[BlockAllpass; 4]; 2],
    lines: DelayBank,
    /// Lossless structural allpasses inside the loop (`tankDiffuse`).
    diffusers: [BlockAllpass; LINES],
    chunk: usize,
    high_state: [f32; LINES],
    low_state: [f32; LINES],
    dc: [DcBlocker; LINES],
    decay: Decay,
    lfo_phase: f64,
    wander: [Wander; LINES],
    wander_rate: f32,
    duck_envelope: f32,
    duck_attack: f32,
    duck_release: f32,
    gate: SleepGate,
}

impl FdnTank {
    pub fn new(sample_rate: f32, initial: [f32; PARAM_COUNT]) -> Self {
        let sr = sample_rate.max(1.0);
        let ms = 0.001 * sr;
        let mut target = DEFAULTS;
        for (id, &value) in initial.iter().enumerate() {
            let _ = set_value(&mut target, id as u32, value);
        }
        let longest = std::array::from_fn(|line| {
            let size = f64::from(MAX_SIZE);
            let reach = warped_delay_ms(line, size, 1.0).max(warped_delay_ms(line, size, -1.0));
            (reach + MAX_MOD_MS) as f32 * ms
        });
        let pre_reach = (MAX_PRE_DELAY_MS * ms) as usize + 8;
        let diffusers =
            TANK_AP_MS.map(|length| BlockAllpass::new((length as f32 * ms).round() as usize));
        let input_diff = INPUT_DIFF_MS
            .map(|side| side.map(|length| BlockAllpass::new((length * ms).round() as usize)));
        let chunk = diffusers
            .iter()
            .chain(input_diff.iter().flatten())
            .map(BlockAllpass::len)
            .fold(CHUNK, usize::min);
        Self {
            sample_rate: sr,
            target,
            glides: Glides::landed(&target),
            smooth: glide_coefficient(sr, 0.020),
            pre: [Ring::new(pre_reach), Ring::new(pre_reach)],
            pre_clock: Clock::default(),
            pre_delay: target[9] * ms,
            input_diff,
            lines: DelayBank::new(longest),
            diffusers,
            chunk,
            high_state: [0.0; LINES],
            low_state: [0.0; LINES],
            dc: [DcBlocker::new(sr, 5.0); LINES],
            decay: Decay::default(),
            lfo_phase: 0.0,
            wander: std::array::from_fn(|line| {
                Wander::new(0x1357_9BDFu32.wrapping_mul(2 * line as u32 + 1))
            }),
            wander_rate: (TAU * 0.65 / f64::from(sr)).min(0.05) as f32,
            duck_envelope: 0.0,
            duck_attack: glide_coefficient(sr, 0.008),
            duck_release: glide_coefficient(sr, 0.220),
            gate: SleepGate::new(),
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.clear_history();
        self.land_controls();
        self.lfo_phase = 0.0;
        self.wander.iter_mut().for_each(Wander::reset);
    }

    /// Empty the tank in O(1).
    fn clear_history(&mut self) {
        self.pre_clock.clear();
        for ring in &mut self.pre {
            ring.seal(self.pre_clock);
        }
        self.lines.clear();
        self.input_diff
            .iter_mut()
            .flatten()
            .for_each(BlockAllpass::clear);
        self.diffusers.iter_mut().for_each(BlockAllpass::clear);
        self.high_state = [0.0; LINES];
        self.low_state = [0.0; LINES];
        self.dc.iter_mut().for_each(DcBlocker::reset);
        self.duck_envelope = 0.0;
        self.gate.reset();
    }

    fn land_controls(&mut self) {
        self.glides = Glides::landed(&self.target);
        self.pre_delay = self.glides.pre_delay_ms * 0.001 * self.sample_rate;
    }

    /// Take over the retiring node's tail. Buffers are swapped, not copied.
    pub fn transfer_state_from(&mut self, previous: &mut Self) -> bool {
        if self.sample_rate != previous.sample_rate || !self.lines.same_shape(&previous.lines) {
            return false;
        }
        std::mem::swap(&mut self.pre, &mut previous.pre);
        std::mem::swap(&mut self.input_diff, &mut previous.input_diff);
        std::mem::swap(&mut self.lines, &mut previous.lines);
        std::mem::swap(&mut self.diffusers, &mut previous.diffusers);
        self.pre_clock = previous.pre_clock;
        self.pre_delay = previous.pre_delay;
        self.glides = previous.glides;
        self.high_state = previous.high_state;
        self.low_state = previous.low_state;
        self.dc = previous.dc;
        self.lfo_phase = previous.lfo_phase;
        self.wander = previous.wander;
        self.duck_envelope = previous.duck_envelope;
        self.gate = previous.gate;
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
        let [out_l, out_r] = output;
        let frames = out_l
            .len()
            .min(out_r.len())
            .min(input[0].len())
            .min(input[1].len());
        let input = [&input[0][..frames], &input[1][..frames]];
        let insert = insert.filter(|insert| insert.iter().all(|side| side.len() >= frames));
        let goal = Glides::landed(&self.target);
        let frozen = goal.freeze >= 0.5 || self.glides.freeze > 1e-4;
        let inserting = goal.insert_mix > 1e-5 || self.glides.insert_mix > 1e-5;
        let phase_step = TAU * f64::from(self.target[7]) / f64::from(self.sample_rate);

        let bypassed = goal.mix <= 1e-5 && self.glides.mix <= 1e-5 && !frozen && !inserting;
        let mut input_peak = block_peak(input);
        if inserting && let Some(insert) = insert {
            input_peak = input_peak.max(block_peak([&insert[0][..frames], &insert[1][..frames]]));
        }
        if bypassed || self.gate.skip(if frozen { 1.0 } else { input_peak }) {
            if bypassed {
                self.clear_history();
                out_l[..frames].copy_from_slice(input[0]);
                out_r[..frames].copy_from_slice(input[1]);
            } else {
                out_l[..frames].fill(0.0);
                out_r[..frames].fill(0.0);
            }
            if let Some(send) = &mut send {
                send.iter_mut().for_each(|side| side.fill(0.0));
            }
            self.land_controls();
            self.lfo_phase = (self.lfo_phase + phase_step * frames as f64) % TAU;
            return;
        }

        let mut activity = input_peak;
        let mut start = 0;
        while start < frames {
            let end = (start + self.chunk).min(frames);
            let dry = [&input[0][start..end], &input[1][start..end]];
            let insert = insert.map(|insert| [&insert[0][start..end], &insert[1][start..end]]);
            let before = self.glides;
            if before != goal {
                let amount = 1.0 - (1.0 - self.smooth).powi((end - start) as i32);
                self.glides.approach(&goal, amount);
            }
            let wet = self.process_chunk(dry, insert, before, phase_step);
            if let Some(send) = &mut send {
                for (side, wet) in send.iter_mut().zip(&wet) {
                    if let Some(side) = side.get_mut(start..end) {
                        side.copy_from_slice(&wet[..end - start]);
                    }
                }
            }
            let outs = [&mut out_l[start..end], &mut out_r[start..end]];
            activity = activity.max(self.mix_chunk(dry, wet, outs, before));
            start = end;
        }

        if !frozen {
            let hidden = self
                .high_state
                .iter()
                .chain(&self.low_state)
                .fold(activity, |peak, state| peak.max(state.abs()));
            let longest = self.decay.length_ms.iter().copied().fold(0.0, f32::max);
            let memory = (longest + self.glides.pre_delay_ms + 20.0) * 0.001 * self.sample_rate;
            if self.gate.settle(hidden, frames, memory as usize) {
                self.clear_history();
            }
        }
    }

    /// Run the tank for one chunk and return its fully wet stereo output.
    #[inline]
    fn process_chunk(
        &mut self,
        dry: [&[f32]; 2],
        insert: Option<[&[f32]; 2]>,
        before: Glides,
        phase_step: f64,
    ) -> [Row; 2] {
        let frames = dry[0].len();
        let ms = 0.001 * self.sample_rate;
        let mut injected = self.pre_delay_chunk(dry);
        for side in 0..2 {
            let row = &mut injected[side][..frames];
            for (allpass, gain) in self.input_diff[side].iter_mut().zip(INPUT_DIFF_GAINS) {
                allpass.process(row, gain, 0.0);
            }
        }

        let nyquist = 0.45 * self.sample_rate;
        self.decay.resolve(
            [
                self.glides.size,
                self.glides.warp,
                self.target[1],
                self.target[4],
                self.target[6],
                self.target[3].min(nyquist),
                self.target[5].min(nyquist),
            ],
            self.sample_rate,
        );
        self.lfo_phase = (self.lfo_phase + phase_step * frames as f64) % TAU;
        let delays = self.modulated_delays(ms, frames);
        let mut rows = SILENT_ROWS;
        self.lines.read(delays, frames, &mut rows);

        let (g0, g1) = (before.tank_diffuse * 0.65, self.glides.tank_diffuse * 0.65);
        if g0 > 1e-4 || g1 > 1e-4 {
            let step = (g1 - g0) / frames as f32;
            for (allpass, row) in self.diffusers.iter_mut().zip(&mut rows) {
                allpass.process(&mut row[..frames], g0, step);
            }
        }
        let mut wet = collect(&rows);
        // Subtle diffused early cloud bridges the gap before the first tank return.
        if self.glides.freeze < 0.5 {
            let early_scale = 0.22 * (1.0 - self.glides.freeze);
            for side in 0..2 {
                for i in 0..frames {
                    wet[side][i] += early_scale * injected[side][i];
                }
            }
        }

        match self.target[0] as usize {
            1 => scatter_householder(&mut rows),
            2 => scatter_plate(&mut rows),
            _ => scatter_hadamard(&mut rows),
        }
        let amount = self.glides.insert_mix;
        if amount > 1e-5
            && let Some(insert) = insert
        {
            for pair in 0..4 {
                for (side, signs) in [LEFT_SIGNS, RIGHT_SIGNS].iter().enumerate() {
                    let gain = amount * signs[pair];
                    for (sample, &x) in rows[2 * pair + side].iter_mut().zip(insert[side]) {
                        *sample = (1.0 - amount) * *sample + gain * x;
                    }
                }
            }
        }
        self.damp_and_inject(&mut rows, &injected, frames);
        self.lines.write(&rows, frames);
        wet
    }

    #[inline]
    fn pre_delay_chunk(&mut self, dry: [&[f32]; 2]) -> [Row; 2] {
        let frames = dry[0].len();
        let goal = self.glides.pre_delay_ms * 0.001 * self.sample_rate;
        let step = (goal - self.pre_delay) / frames as f32;
        let mut injected = [[0.0; CHUNK]; 2];
        for ((ring, row), dry) in self.pre.iter_mut().zip(&mut injected).zip(dry) {
            ring.put_block(self.pre_clock, dry);
            if goal < 2.0 && self.pre_delay < 2.0 {
                row[..frames].copy_from_slice(dry);
            } else {
                ring.read_glide(self.pre_clock, self.pre_delay, step, &mut row[..frames]);
            }
        }
        self.pre_clock.advance(frames);
        self.pre_delay = goal;
        injected
    }

    /// Line lengths plus eight evenly spaced LFO phases and the random drift.
    #[inline]
    fn modulated_delays(&mut self, ms: f32, frames: usize) -> [f32; LINES] {
        let (sin, cos) = self.lfo_phase.sin_cos();
        let (sin, cos) = (sin as f32, cos as f32);
        let up = (sin + cos) * std::f32::consts::FRAC_1_SQRT_2;
        let down = (cos - sin) * std::f32::consts::FRAC_1_SQRT_2;
        let phases = [sin, up, cos, down, -sin, -up, -cos, -down];
        let drift = self.glides.drift;
        let sway = self.glides.mod_depth * MAX_MOD_MS as f32 * ms;
        std::array::from_fn(|line| {
            let mut modulation = phases[line];
            if drift > 1e-4 {
                let wander = self.wander[line].advance(self.wander_rate, frames);
                modulation = modulation * (1.0 - 0.5 * drift) + wander * drift;
            }
            (self.decay.length_ms[line] * ms + modulation.clamp(-1.0, 1.0) * sway).max(MIN_DELAY)
        })
    }

    /// Three-band decay, freeze, DC blocking and input injection for each line.
    #[inline]
    fn damp_and_inject(&mut self, rows: &mut Rows, injected: &[Row; 2], frames: usize) {
        let freeze = self.glides.freeze;
        let live = 1.0 - freeze;
        let (high_k, low_k) = (self.decay.high_coefficient, self.decay.low_coefficient);
        for (line, row) in rows.iter_mut().enumerate() {
            let side = line & 1;
            let sign = [LEFT_SIGNS, RIGHT_SIGNS][side][line / 2];
            let inject = 0.5 * live * sign;
            // Band gains folded into weights on the input and the two low-passes.
            let direct = self.decay.high[line] * live + freeze;
            let high_weight = (self.decay.mid[line] - self.decay.high[line]) * live;
            let low_weight = (self.decay.low[line] - self.decay.mid[line]) * live;
            let mut high = self.high_state[line];
            let mut low = self.low_state[line];
            let mut dc = self.dc[line];
            for (sample, &x) in row[..frames].iter_mut().zip(&injected[side]) {
                let s = *sample;
                high += (s - high) * high_k;
                low += (s - low) * low_k;
                let decayed = direct * s + high_weight * high + low_weight * low;
                *sample = soft_ceiling(dc.process(decayed) + inject * x, 2.5, 4.0);
            }
            self.high_state[line] = high;
            self.low_state[line] = low;
            self.dc[line] = dc;
        }
    }

    /// Width, ducking and dry/wet blend. Returns the chunk's wet peak.
    #[inline]
    fn mix_chunk(
        &mut self,
        dry: [&[f32]; 2],
        wet: [Row; 2],
        out: [&mut [f32]; 2],
        before: Glides,
    ) -> f32 {
        let frames = dry[0].len();
        let per_frame = 1.0 / frames as f32;
        let mix_step = (self.glides.mix - before.mix) * per_frame;
        let width_step = (self.glides.width - before.width) * per_frame;
        let duck_step = (self.glides.ducking - before.ducking) * per_frame;
        let (mut mix, mut width, mut ducking) = (before.mix, before.width, before.ducking);
        let ducks = before.ducking > 1e-4 || self.glides.ducking > 1e-4;
        let mut peak = 0.0f32;
        let [out_l, out_r] = out;
        for i in 0..frames {
            mix += mix_step;
            width += width_step;
            let (xl, xr) = (dry[0][i], dry[1][i]);
            let mid = 0.5 * (wet[0][i] + wet[1][i]);
            let side = 0.5 * (wet[0][i] - wet[1][i]) * width;
            let mut gain = mix;
            if ducks {
                ducking += duck_step;
                let level = xl.abs().max(xr.abs());
                let rate = if level > self.duck_envelope {
                    self.duck_attack
                } else {
                    self.duck_release
                };
                self.duck_envelope += (level - self.duck_envelope) * rate;
                gain /= 1.0 + ducking * 14.0 * self.duck_envelope;
            }
            out_l[i] = xl * (1.0 - mix) + (mid + side) * gain;
            out_r[i] = xr * (1.0 - mix) + (mid - side) * gain;
            peak = peak.max(wet[0][i].abs()).max(wet[1][i].abs());
        }
        peak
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

    #[test]
    fn a_decayed_tank_sleeps_and_wakes_empty() {
        let mut init = DEFAULTS;
        init[1] = 0.3;
        init[12] = 1.0;
        let mut tank = FdnTank::new(48_000.0, init);
        let loud = [0.5f32; 128];
        let quiet = [0.0f32; 128];
        let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
        for block in 0..1200 {
            let input = if block < 100 { &loud } else { &quiet };
            tank.process_planar([input, input], None, [&mut l, &mut r], None);
        }
        assert!(
            tank.gate.skip(0.0),
            "tail of a 0.3 s room still running after 3 s"
        );
        let mut click = quiet;
        click[0] = 1e-4;
        for block in 0..200 {
            let input = if block == 0 { &click } else { &quiet };
            tank.process_planar([input, input], None, [&mut l, &mut r], None);
            assert!(l.iter().all(|s| s.abs() < 1e-3), "stale tail at {block}");
        }
    }
}
