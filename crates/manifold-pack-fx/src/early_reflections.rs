//! Geometric multi-tap stereo Early Reflections generator (`EarlyReflections`).
//!
//! Features:
//! - 6 built-in room reflection geometries (`Studio`, `Room`, `Chamber`, `Hall`,
//!   `Plate`, `Cathedral`) PLUS room `6: Custom` populated via `manifold-node-v1`
//!   `receive_resource` (`resource::TAP_TABLE`, packed `[left_ms, right_ms, gain, ...]`).
//! - Click-free 25 ms dual-pattern crossfade on room changes.
//! - Continuous `shape` (`-1..+1`) envelope tilt: front-loaded dry room (`-1`) ->
//!   natural acoustic decay (`0`) -> gated 80s room (`+0.5`) -> reverse bloom (`+1`).
//! - 16 stereo cubic-Hermite taps, pre-delay, TPT wall damping & mud low-cut,
//!   stereo width, dry/wet mix.
//! - Settled taps keep their interpolation weights, so 32 cubic reads per
//!   sample become 32 short vector loops per chunk.

use crate::ring::{Clock, FixedTap, Ring};
use crate::tail::{SleepGate, TailFlusher, block_peak, glide_coefficient};
use crate::tank::{CHUNK, Row};

pub const PARAM_COUNT: usize = 8;
pub const BUILTIN_ROOMS: usize = 6;
pub const CUSTOM_ROOM_INDEX: usize = 6;
pub const NUM_ROOMS: usize = 7;
pub const NUM_TAPS: usize = 16;
const MAX_PRE_DELAY_MS: f32 = 250.0;
const MAX_CUSTOM_TAP_MS: f32 = 250.0;
const MAX_SIZE: f32 = 2.5;

pub const DEFAULTS: [f32; PARAM_COUNT] = [
    3.0,    // 0: room (0=Studio..5=Cathedral, 6=Custom)
    1.0,    // 1: size (0.25..2.5)
    10.0,   // 2: preDelayMs (0..250)
    6500.0, // 3: dampHz (800..18000)
    90.0,   // 4: lowCutHz (20..1000)
    1.0,    // 5: width (0..1)
    0.35,   // 6: mix (0..1)
    0.0,    // 7: shape (-1..+1: dry slap -> natural -> gated -> reverse bloom)
];

#[derive(Clone, Copy)]
struct TapPattern {
    left_ms: [f32; NUM_TAPS],
    right_ms: [f32; NUM_TAPS],
    gains: [f32; NUM_TAPS],
    count: usize,
}

const ROOM_PATTERNS: [TapPattern; BUILTIN_ROOMS] = [
    // 0: Studio — tight, dry tracking room (3.6..25.8 ms)
    TapPattern {
        left_ms: [
            3.61, 5.17, 6.83, 8.29, 9.71, 11.23, 12.67, 14.09, 15.53, 16.97, 18.43, 19.87, 21.31,
            22.73, 24.19, 25.61,
        ],
        right_ms: [
            4.13, 5.69, 7.19, 8.77, 10.19, 11.63, 13.07, 14.51, 15.97, 17.41, 18.89, 20.29, 21.79,
            23.11, 24.67, 25.93,
        ],
        gains: [
            0.95, -0.84, 0.78, -0.71, 0.66, -0.60, 0.55, -0.50, 0.46, -0.42, 0.38, -0.34, 0.31,
            -0.28, 0.25, -0.22,
        ],
        count: NUM_TAPS,
    },
    // 1: Room — warm live room (6.8..41.9 ms)
    TapPattern {
        left_ms: [
            6.83, 9.19, 11.63, 13.81, 16.27, 18.73, 21.11, 23.47, 25.93, 28.33, 30.67, 32.99,
            35.29, 37.61, 39.89, 41.77,
        ],
        right_ms: [
            7.43, 9.97, 12.29, 14.71, 17.09, 19.51, 21.79, 24.23, 26.63, 29.03, 31.37, 33.71,
            36.07, 38.33, 40.51, 42.19,
        ],
        gains: [
            0.92, -0.85, 0.80, -0.74, 0.69, -0.63, 0.58, -0.53, 0.48, -0.44, 0.40, -0.36, 0.33,
            -0.29, 0.26, -0.23,
        ],
        count: NUM_TAPS,
    },
    // 2: Chamber — reflective studio echo chamber (9.8..56.4 ms)
    TapPattern {
        left_ms: [
            9.83, 12.91, 15.97, 19.13, 22.07, 25.31, 28.43, 31.67, 34.69, 37.93, 41.11, 44.21,
            47.29, 50.39, 53.47, 56.23,
        ],
        right_ms: [
            10.61, 13.73, 16.93, 19.99, 23.09, 26.21, 29.27, 32.51, 35.57, 38.77, 41.77, 44.93,
            48.13, 51.19, 54.17, 56.83,
        ],
        gains: [
            0.88, -0.86, 0.82, -0.78, 0.73, -0.68, 0.64, -0.59, 0.55, -0.50, 0.46, -0.42, 0.38,
            -0.34, 0.30, -0.27,
        ],
        count: NUM_TAPS,
    },
    // 3: Hall — lateral-rich concert hall (14.2..86.3 ms)
    TapPattern {
        left_ms: [
            14.23, 18.89, 23.71, 28.57, 33.43, 38.21, 43.37, 48.17, 53.03, 57.83, 62.71, 67.61,
            72.43, 77.17, 81.91, 86.29,
        ],
        right_ms: [
            15.97, 20.63, 25.49, 30.23, 35.11, 39.89, 44.81, 49.73, 54.49, 59.39, 64.27, 69.07,
            73.93, 78.73, 83.53, 87.83,
        ],
        gains: [
            0.86, -0.82, 0.85, -0.79, 0.75, -0.71, 0.66, -0.62, 0.57, -0.52, 0.48, -0.43, 0.39,
            -0.35, 0.31, -0.27,
        ],
        count: NUM_TAPS,
    },
    // 4: Plate — tight bright mechanical plate scatter (2.9..34.1 ms)
    TapPattern {
        left_ms: [
            2.93, 4.49, 6.13, 7.97, 9.83, 11.87, 13.99, 16.07, 18.23, 20.53, 22.81, 25.03, 27.29,
            29.57, 31.81, 34.07,
        ],
        right_ms: [
            3.31, 4.91, 6.59, 8.39, 10.31, 12.37, 14.47, 16.63, 18.79, 21.11, 23.39, 25.57, 27.89,
            30.11, 32.51, 34.61,
        ],
        gains: [
            0.90, -0.88, 0.84, -0.82, 0.78, -0.75, 0.71, -0.68, 0.64, -0.60, 0.56, -0.52, 0.48,
            -0.44, 0.40, -0.36,
        ],
        count: NUM_TAPS,
    },
    // 5: Cathedral — vaulted stone nave early reflections (22.1..127.9 ms)
    TapPattern {
        left_ms: [
            22.13, 29.09, 36.23, 43.39, 50.59, 57.79, 64.91, 72.13, 79.33, 86.47, 93.71, 100.91,
            108.07, 115.27, 121.63, 127.91,
        ],
        right_ms: [
            24.77, 31.87, 38.89, 46.03, 53.23, 60.43, 67.63, 74.77, 81.91, 89.23, 96.31, 103.43,
            110.57, 117.77, 124.21, 130.07,
        ],
        gains: [
            0.85, -0.80, 0.82, -0.77, 0.74, -0.70, 0.66, -0.63, 0.58, -0.54, 0.50, -0.46, 0.42,
            -0.38, 0.34, -0.30,
        ],
        count: NUM_TAPS,
    },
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
        0 => value.round().clamp(0.0, (NUM_ROOMS - 1) as f32),
        1 => value.clamp(0.25, MAX_SIZE),
        2 => value.clamp(0.0, MAX_PRE_DELAY_MS),
        3 => value.clamp(800.0, 18_000.0),
        4 => value.clamp(20.0, 1000.0),
        5 | 6 => value.clamp(0.0, 1.0),
        7 => value.clamp(-1.0, 1.0),
        _ => return false,
    };
    true
}

#[inline]
fn compute_shaped_gains(pat: &TapPattern, shape: f32) -> ([f32; NUM_TAPS], f32) {
    let mut out = [0.0f32; NUM_TAPS];
    let count = pat.count.clamp(1, NUM_TAPS);
    let denom = (count.saturating_sub(1)).max(1) as f32;
    let mut sum_sq = 0.0f32;
    let mut base_sq = 0.0f32;

    for (t, dst) in out.iter_mut().enumerate().take(count) {
        let g = pat.gains[t];
        let sign = if g < 0.0 { -1.0 } else { 1.0 };
        let mag = g.abs();
        base_sq += mag * mag;
        let u = t as f32 / denom;
        let shaped = if shape < 0.0 {
            let k = -shape;
            mag * (1.0 - 0.85 * u).powf(k * 2.2)
        } else if shape <= 0.5 {
            // 0 -> natural decay, 0.5 -> flat gated 80s reflection cluster
            let t_blend = shape * 2.0;
            mag * (1.0 - t_blend) + 0.72 * t_blend
        } else {
            // 0.5 -> flat gated, 1.0 -> rising reverse-bloom reflections
            let t_blend = (shape - 0.5) * 2.0;
            let rev = 0.15 + 0.85 * u * u;
            0.72 * (1.0 - t_blend) + rev * t_blend
        };
        *dst = sign * shaped;
        sum_sq += shaped * shaped;
    }

    // Preserve consistent RMS loudness across any shape setting or custom tap count
    let target_rms = base_sq.sqrt().max(0.25);
    let current_rms = sum_sq.sqrt().max(1e-5);
    let norm = (0.36 * (target_rms / current_rms)).clamp(0.1, 1.2);
    (out, norm)
}

/// Controls that glide, refreshed once per chunk.
#[derive(Clone, Copy, PartialEq)]
struct Glides {
    size: f32,
    pre_delay_ms: f32,
    width: f32,
    mix: f32,
    shape: f32,
}

impl Glides {
    fn landed(target: &[f32; PARAM_COUNT]) -> Self {
        Self {
            size: target[1],
            pre_delay_ms: target[2],
            width: target[5],
            mix: target[6],
            shape: target[7],
        }
    }

    fn approach(&mut self, goal: &Self, amount: f32) {
        let step = |current: &mut f32, goal: f32, snap: f32| {
            let distance = goal - *current;
            if distance.abs() < snap {
                *current = goal;
            } else {
                *current += distance * amount;
            }
        };
        step(&mut self.size, goal.size, 1e-5);
        step(&mut self.pre_delay_ms, goal.pre_delay_ms, 1e-3);
        step(&mut self.width, goal.width, 1e-5);
        step(&mut self.mix, goal.mix, 1e-5);
        step(&mut self.shape, goal.shape, 1e-5);
    }
}

/// A room whose taps are not moving: weights resolved once, reused every chunk.
struct SettledRoom {
    left: [FixedTap; NUM_TAPS],
    right: [FixedTap; NUM_TAPS],
    gains: [f32; NUM_TAPS],
    count: usize,
}

/// One-pole damping and low-cut memories for one channel.
#[derive(Clone, Copy, Default)]
struct Tone {
    damp: f32,
    cut: f32,
}

impl Tone {
    #[inline(always)]
    fn process(&mut self, x: f32, damp_k: f32, cut_k: f32) -> f32 {
        let v = (x - self.damp) * damp_k;
        let damped = v + self.damp;
        self.damp = damped + v;
        let v = (damped - self.cut) * cut_k;
        let low = v + self.cut;
        self.cut = low + v;
        damped - low
    }
}

pub struct EarlyReflections {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    glides: Glides,
    smooth: f32,
    // Click-free room crossfade state
    active_room: usize,
    prev_room: usize,
    room_xfade: f32,
    room_xfade_step: f32,
    // Custom room pattern populated via `receive_resource(TAP_TABLE)`
    custom_pattern: TapPattern,
    settled: Option<SettledRoom>,
    rings: [Ring; 2],
    clock: Clock,
    tone: [Tone; 2],
    gate: SleepGate,
    flusher: TailFlusher,
}

impl EarlyReflections {
    pub fn new(sample_rate: f32, initial: [f32; PARAM_COUNT]) -> Self {
        let sr = sample_rate.max(1.0);
        let longest_ms = MAX_PRE_DELAY_MS + MAX_CUSTOM_TAP_MS * MAX_SIZE + 1.0;
        let reach = (longest_ms * 0.001 * sr).ceil() as usize;
        let mut target = DEFAULTS;
        for (i, &v) in initial.iter().enumerate() {
            let _ = set_value(&mut target, i as u32, v);
        }
        let room = target[0] as usize;
        Self {
            sample_rate: sr,
            target,
            glides: Glides::landed(&target),
            smooth: glide_coefficient(sr, 0.015),
            active_room: room,
            prev_room: room,
            room_xfade: 1.0,
            room_xfade_step: 1.0 / (0.025 * sr).max(1.0),
            custom_pattern: ROOM_PATTERNS[3],
            settled: None,
            rings: [Ring::new(reach), Ring::new(reach)],
            clock: Clock::default(),
            tone: [Tone::default(); 2],
            gate: SleepGate::new(),
            flusher: TailFlusher::new(),
        }
    }

    /// Arm a click-free ~3 ms wet fade-out followed by an atomic O(1) ring/tone clear.
    pub fn trigger_clear_tail(&mut self) {
        self.flusher.arm(self.sample_rate);
    }

    /// Installs a custom user tap table (`[left_ms, right_ms, gain, ...]`, 1..=16 taps)
    /// into room slot `6` (`Custom`) without allocation.
    pub fn set_custom_taps(&mut self, packed: &[f32]) -> bool {
        if packed.len() < 3 || !packed.len().is_multiple_of(3) {
            return false;
        }
        let count = (packed.len() / 3).min(NUM_TAPS);
        if count == 0 || packed.iter().any(|v| !v.is_finite()) {
            return false;
        }
        let mut pat = TapPattern {
            left_ms: [0.0; NUM_TAPS],
            right_ms: [0.0; NUM_TAPS],
            gains: [0.0; NUM_TAPS],
            count,
        };
        for t in 0..count {
            pat.left_ms[t] = packed[t * 3].clamp(0.1, MAX_CUSTOM_TAP_MS);
            pat.right_ms[t] = packed[t * 3 + 1].clamp(0.1, MAX_CUSTOM_TAP_MS);
            pat.gains[t] = packed[t * 3 + 2].clamp(-2.0, 2.0);
        }
        self.custom_pattern = pat;
        self.settled = None;
        true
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
        self.flusher.reset();
    }

    /// Empty the reflection memory in O(1).
    fn clear_history(&mut self) {
        self.clock.clear();
        for ring in &mut self.rings {
            ring.seal(self.clock);
        }
        self.tone = [Tone::default(); 2];
        self.gate.reset();
    }

    fn land_controls(&mut self) {
        let goal = Glides::landed(&self.target);
        let room = self.target[0] as usize;
        if self.glides != goal || self.active_room != room || self.room_xfade < 1.0 {
            self.settled = None;
        }
        self.glides = goal;
        self.active_room = room;
        self.prev_room = room;
        self.room_xfade = 1.0;
    }

    /// Take over the retiring node's reflections. Buffers are swapped, not copied.
    pub fn transfer_state_from(&mut self, previous: &mut Self) -> bool {
        if self.sample_rate != previous.sample_rate {
            return false;
        }
        std::mem::swap(&mut self.rings, &mut previous.rings);
        self.clock = previous.clock;
        self.tone = previous.tone;
        self.glides = previous.glides;
        self.custom_pattern = previous.custom_pattern;
        self.active_room = previous.active_room;
        self.prev_room = previous.prev_room;
        self.room_xfade = previous.room_xfade;
        self.settled = None;
        self.gate = previous.gate;
        self.flusher = previous.flusher;
        true
    }

    #[inline]
    fn pattern(&self, idx: usize) -> &TapPattern {
        if idx >= BUILTIN_ROOMS {
            &self.custom_pattern
        } else {
            &ROOM_PATTERNS[idx]
        }
    }

    /// Tap delays in samples for one side of a pattern.
    fn tap_delays(&self, times_ms: &[f32; NUM_TAPS], glides: &Glides) -> [f32; NUM_TAPS] {
        let ms = 0.001 * self.sample_rate;
        let longest = self.rings[0].max_delay();
        times_ms.map(|time| ((glides.pre_delay_ms + time * glides.size) * ms).clamp(2.0, longest))
    }

    fn settle_room(&self) -> SettledRoom {
        let pattern = self.pattern(self.active_room);
        let (gains, norm) = compute_shaped_gains(pattern, self.glides.shape);
        SettledRoom {
            left: self
                .tap_delays(&pattern.left_ms, &self.glides)
                .map(FixedTap::new),
            right: self
                .tap_delays(&pattern.right_ms, &self.glides)
                .map(FixedTap::new),
            gains: gains.map(|gain| gain * norm),
            count: pattern.count,
        }
    }

    /// Reflections while a control or the room itself is moving.
    fn moving_room(&self, room: usize, before: &Glides, frames: usize, gain: f32) -> [Row; 2] {
        let pattern = self.pattern(room);
        let (gains, norm) = compute_shaped_gains(pattern, self.glides.shape);
        let per_frame = 1.0 / frames as f32;
        let mut sums = [[0.0; CHUNK]; 2];
        for (side, times) in [&pattern.left_ms, &pattern.right_ms]
            .into_iter()
            .enumerate()
        {
            let from = self.tap_delays(times, before);
            let to = self.tap_delays(times, &self.glides);
            for tap in 0..pattern.count {
                let mut row = [0.0; CHUNK];
                let step = (to[tap] - from[tap]) * per_frame;
                let source = &self.rings[side ^ (tap & 1)];
                source.read_glide(self.clock, from[tap], step, &mut row[..frames]);
                for (sum, sample) in sums[side].iter_mut().zip(row) {
                    *sum += sample * gains[tap] * norm * gain;
                }
            }
        }
        sums
    }

    /// Raw reflections for the chunk just written to the rings.
    #[inline]
    fn reflect(&mut self, before: &Glides, frames: usize) -> [Row; 2] {
        if self.room_xfade < 1.0 {
            // The blend steps once per chunk, about 40 times over the crossfade.
            let blend = (self.room_xfade + self.room_xfade_step * frames as f32).min(1.0);
            self.room_xfade = blend;
            self.settled = None;
            let mut sums = self.moving_room(self.active_room, before, frames, blend);
            let old = self.moving_room(self.prev_room, before, frames, 1.0 - blend);
            for (sum, old) in sums.iter_mut().flatten().zip(old.iter().flatten()) {
                *sum += old;
            }
            return sums;
        }
        let moved = before.size != self.glides.size
            || before.pre_delay_ms != self.glides.pre_delay_ms
            || before.shape != self.glides.shape;
        if moved {
            self.settled = None;
            return self.moving_room(self.active_room, before, frames, 1.0);
        }
        if self.settled.is_none() {
            self.settled = Some(self.settle_room());
        }
        let mut sums = [[0.0; CHUNK]; 2];
        if let Some(room) = &self.settled {
            for tap in 0..room.count {
                // Odd taps cross over, bouncing energy between the walls.
                let near = &self.rings[tap & 1];
                let far = &self.rings[1 - (tap & 1)];
                let gain = room.gains[tap];
                near.accumulate_tap(self.clock, &room.left[tap], gain, &mut sums[0][..frames]);
                far.accumulate_tap(self.clock, &room.right[tap], gain, &mut sums[1][..frames]);
            }
        }
        sums
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [out_l, out_r] = output;
        let frames = input[0]
            .len()
            .min(input[1].len())
            .min(out_l.len())
            .min(out_r.len());
        let input = [&input[0][..frames], &input[1][..frames]];
        let input_peak = block_peak(input);
        if !self.flusher.is_active() && self.gate.skip(input_peak) {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            self.land_controls();
            return;
        }
        let desired_room = self.target[0] as usize;
        if desired_room != self.active_room && self.room_xfade >= 1.0 {
            self.prev_room = self.active_room;
            self.active_room = desired_room;
            self.room_xfade = 0.0;
        }
        let one_pole = |hz: f32| {
            let hz = hz.min(0.45 * self.sample_rate);
            let g = (std::f32::consts::PI * hz / self.sample_rate).tan();
            g / (1.0 + g)
        };
        let (damp_k, cut_k) = (one_pole(self.target[3]), one_pole(self.target[4]));
        let goal = Glides::landed(&self.target);

        let mut activity = input_peak;
        let mut start = 0;
        while start < frames {
            let end = (start + CHUNK).min(frames);
            let count = end - start;
            let before = self.glides;
            if before != goal {
                let amount = 1.0 - (1.0 - self.smooth).powi(count as i32);
                self.glides.approach(&goal, amount);
            }
            for (ring, channel) in self.rings.iter_mut().zip(input) {
                ring.put_block(self.clock, &channel[start..end]);
            }
            let mut sums = self.reflect(&before, count);
            self.clock.advance(count);

            let per_frame = 1.0 / count as f32;
            let mix_step = (self.glides.mix - before.mix) * per_frame;
            let width_step = (self.glides.width - before.width) * per_frame;
            let (mut mix, mut width) = (before.mix, before.width);
            for i in 0..count {
                mix += mix_step;
                width += width_step;
                let (flush_scale, flush_done) = self.flusher.step();
                let left = self.tone[0].process(sums[0][i], damp_k, cut_k) * flush_scale;
                let right = self.tone[1].process(sums[1][i], damp_k, cut_k) * flush_scale;
                let mid = 0.5 * (left + right);
                let side = 0.5 * (left - right) * width;
                out_l[start + i] = input[0][start + i] * (1.0 - mix) + (mid + side) * mix;
                out_r[start + i] = input[1][start + i] * (1.0 - mix) + (mid - side) * mix;
                activity = activity.max(left.abs()).max(right.abs());
                if flush_done {
                    self.clear_history();
                    for k in (i + 1)..count {
                        sums[0][k] = 0.0;
                        sums[1][k] = 0.0;
                    }
                }
            }
            start = end;
        }
        let memory = (self.glides.pre_delay_ms + MAX_CUSTOM_TAP_MS * self.glides.size)
            * 0.001
            * self.sample_rate;
        if !self.flusher.is_active() && self.gate.settle(activity, frames, memory as usize + 64) {
            self.clear_history();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first_peak_sample(room: f32, pre_delay_ms: f32) -> usize {
        let sr = 48_000.0;
        let mut init = DEFAULTS;
        init[0] = room;
        init[2] = pre_delay_ms;
        init[6] = 1.0;
        let mut er = EarlyReflections::new(sr, init);
        let n = 12_000;
        let mut imp = vec![0.0f32; n];
        imp[0] = 1.0;
        let mut out_l = vec![0.0f32; n];
        let mut out_r = vec![0.0f32; n];
        er.process_planar([&imp, &imp], [&mut out_l, &mut out_r]);
        out_l
            .iter()
            .position(|&s| s.abs() > 0.05)
            .expect("must emit early reflections")
    }

    #[test]
    fn early_reflections_rooms_and_pre_delay_behave_accurately() {
        let studio_onset = first_peak_sample(0.0, 0.0);
        let cathedral_onset = first_peak_sample(5.0, 0.0);
        let studio_predelay = first_peak_sample(0.0, 20.0);

        assert!(
            studio_onset < 250 && cathedral_onset > 950,
            "Studio ({studio_onset}) should arrive much earlier than Cathedral ({cathedral_onset})"
        );
        let shift = studio_predelay as isize - studio_onset as isize;
        assert!(
            (shift - 960).abs() <= 4,
            "20 ms pre-delay should shift onset by ~960 samples, got {shift}"
        );
    }

    #[test]
    fn early_reflections_shape_bloom_and_custom_tap_table_work() {
        let sr = 48_000.0;
        // 1) Reverse bloom shape = +1.0 puts more energy in late taps than early taps
        let mut init = DEFAULTS;
        init[0] = 3.0; // Hall (14..86 ms)
        init[2] = 0.0;
        init[3] = 18_000.0; // bright so damping doesn't skew
        init[6] = 1.0;
        init[7] = 1.0; // full reverse bloom
        let mut er = EarlyReflections::new(sr, init);
        let n = 8_000;
        let mut imp = vec![0.0f32; n];
        imp[0] = 1.0;
        let mut out_l = vec![0.0f32; n];
        let mut out_r = vec![0.0f32; n];
        er.process_planar([&imp, &imp], [&mut out_l, &mut out_r]);
        let early_e: f32 = out_l[500..2200].iter().map(|s| s * s).sum();
        let late_e: f32 = out_l[2500..4500].iter().map(|s| s * s).sum();
        assert!(
            late_e > early_e * 2.0,
            "shape=+1.0 reverse bloom must concentrate energy in later taps: early={early_e}, late={late_e}"
        );

        // 2) Custom TAP_TABLE geometry lands taps at exact user-supplied times
        let mut custom_init = DEFAULTS;
        custom_init[0] = CUSTOM_ROOM_INDEX as f32;
        custom_init[2] = 0.0;
        custom_init[3] = 18_000.0;
        custom_init[6] = 1.0;
        let mut cer = EarlyReflections::new(sr, custom_init);
        // 2 taps: L=10ms (480) / R=15ms (720) gain 1.0, and L=30ms (1440) / R=35ms (1680) gain 0.8
        assert!(cer.set_custom_taps(&[10.0, 15.0, 1.0, 30.0, 35.0, 0.8]));
        out_l.fill(0.0);
        out_r.fill(0.0);
        cer.process_planar([&imp, &imp], [&mut out_l, &mut out_r]);
        let peak_l = out_l[400..600]
            .iter()
            .map(|s| s.abs())
            .fold(0.0f32, f32::max);
        let peak_r = out_r[650..800]
            .iter()
            .map(|s| s.abs())
            .fold(0.0f32, f32::max);
        let quiet_before = out_l[0..400].iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(
            peak_l > 0.15 && peak_r > 0.15 && quiet_before < 1e-4,
            "custom tap table must hit exact L=10ms / R=15ms taps: peak_l={peak_l}, peak_r={peak_r}, before={quiet_before}"
        );
    }

    #[test]
    fn clear_tail_fades_and_flushes_reflections() {
        let sr = 48_000.0;
        let mut init = DEFAULTS;
        init[0] = 5.0; // Cathedral
        init[1] = 2.0; // large size (~250+ ms reflections)
        init[2] = 40.0; // pre-delay
        init[6] = 1.0; // full wet
        let mut er = EarlyReflections::new(sr, init);
        let hot: [f32; 256] =
            std::array::from_fn(|i| 0.7 * (std::f32::consts::TAU * 220.0 * i as f32 / sr).sin());
        let quiet = [0.0f32; 256];
        let (mut l, mut r) = ([0.0f32; 256], [0.0f32; 256]);
        for _ in 0..40 {
            er.process_planar([&hot, &hot], [&mut l, &mut r]);
        }
        er.process_planar([&quiet, &quiet], [&mut l, &mut r]);
        let pre_peak = l.iter().chain(&r).fold(0.0f32, |m, &x| m.max(x.abs()));
        assert!(
            pre_peak > 0.05,
            "expected loud early-reflections tail before flush, got {pre_peak}"
        );

        er.trigger_clear_tail();
        er.process_planar([&quiet, &quiet], [&mut l, &mut r]);
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
        er.process_planar([&quiet, &quiet], [&mut l, &mut r]);
        let post_peak = l.iter().chain(&r).fold(0.0f32, |m, &x| m.max(x.abs()));
        assert!(
            post_peak <= 1e-6,
            "expected cleared early-reflections tail <= 1e-6, got {post_peak}"
        );
    }
}
