//! Multi-stage modulated 4-channel Hadamard scattering diffuser (`Diffuser`).
//!
//! Multi-stage allpass diffusion network:
//! each stage runs 4 mutually-prime fractional delay lines (cubic Hermite) with
//! quadrature LFO modulation + organic random-walk `drift`, polarity flips,
//! continuously-warped delay spacing (`warp`), and a strictly orthonormal
//! parameterized 4x4 Hadamard butterfly (`M^T M = I_4` at every `diffusion`).
//!
//! Stages run a chunk at a time: modulation, warp and rotation are resolved once
//! per chunk and the samples themselves go through straight vector loops.

use crate::ring::{Clock, Ring};
use crate::tail::{SleepGate, block_peak, glide_coefficient};
use crate::tank::{CHUNK, Row, Wander};
use std::f64::consts::TAU;

pub const PARAM_COUNT: usize = 9;
pub const MAX_STAGES: usize = 8;
const WARP_PIVOT_MS: f64 = 18.0;

/// Mutually prime / exponentially spread base tap lengths (in ms) per stage across 4 channels.
const BASE_STAGE_MS: [[f32; 4]; MAX_STAGES] = [
    [3.13, 4.71, 6.29, 7.87],
    [5.41, 8.17, 10.93, 13.61],
    [8.83, 12.79, 16.97, 21.13],
    [13.27, 18.71, 24.47, 30.19],
    [19.33, 26.83, 34.61, 42.19],
    [27.49, 36.71, 46.37, 56.23],
    [37.97, 49.51, 61.13, 73.07],
    [51.19, 64.91, 79.01, 93.43],
];

/// Fixed polarity signs per stage for rapid echo decorrelation.
const STAGE_SIGNS: [[f32; 4]; MAX_STAGES] = [
    [1.0, -1.0, 1.0, -1.0],
    [1.0, 1.0, -1.0, -1.0],
    [-1.0, 1.0, 1.0, -1.0],
    [1.0, -1.0, -1.0, 1.0],
    [-1.0, -1.0, 1.0, 1.0],
    [1.0, -1.0, 1.0, 1.0],
    [-1.0, 1.0, -1.0, 1.0],
    [1.0, 1.0, -1.0, 1.0],
];

pub const DEFAULTS: [f32; PARAM_COUNT] = [
    1.0,  // 0: size (0.1..2.5)
    0.85, // 1: diffusion (0..1)
    4.0,  // 2: stages (2..8 discrete)
    0.45, // 3: modRateHz (0.05..5.0)
    0.35, // 4: modDepth (0..1)
    1.0,  // 5: width (0..1)
    1.0,  // 6: mix (0..1)
    0.0,  // 7: warp (-1..1: tight smear..stretched rhythmic cluster)
    0.15, // 8: drift (0..1: organic per-stage random-walk chaos)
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
        0 => value.clamp(0.1, 2.5),
        1 | 4 | 5 | 6 | 8 => value.clamp(0.0, 1.0),
        2 => value.round().clamp(2.0, MAX_STAGES as f32),
        3 => value.clamp(0.05, 5.0),
        7 => value.clamp(-1.0, 1.0),
        _ => return false,
    };
    true
}

/// Tap length at unit `size`.
fn warped_stage_ms(base_ms: f32, warp: f32) -> f32 {
    let ratio = f64::from(base_ms) / WARP_PIVOT_MS;
    let exp = 1.0 + 0.55 * f64::from(warp.clamp(-1.0, 1.0));
    (WARP_PIVOT_MS * ratio.powf(exp)) as f32
}

/// Peak modulation excursion in milliseconds.
const MAX_MOD_MS: f32 = 1.4;
const MAX_SIZE: f32 = 2.5;

type Bus = [Row; 4];

/// Continuously parameterized orthonormal 4x4 butterfly (`M^T M = I_4`):
/// no rotation is the identity, 45 degrees the full Hadamard matrix. The
/// rotation glides from `from` to `to`, each a `[cos, sin]` pair.
#[inline]
fn rotate(bus: &mut Bus, from: [f32; 2], to: [f32; 2], frames: usize) {
    let per_frame = 1.0 / frames as f32;
    let steps = [(to[0] - from[0]) * per_frame, (to[1] - from[1]) * per_frame];
    let mut c: Row = [0.0; CHUNK];
    let mut s: Row = [0.0; CHUNK];
    for i in 0..CHUNK {
        c[i] = from[0] + steps[0] * i as f32;
        s[i] = from[1] + steps[1] * i as f32;
    }
    for (a, b) in [(0, 1), (2, 3), (0, 2), (1, 3)] {
        let [first, second] = bus.get_disjoint_mut([a, b]).unwrap();
        for i in 0..CHUNK {
            let (x, y) = (first[i], second[i]);
            first[i] = c[i] * x + s[i] * y;
            second[i] = c[i] * y - s[i] * x;
        }
    }
}

struct DiffusionStage {
    rings: [Ring; 4],
    clock: Clock,
    /// Tap lengths in samples at unit size for the current warp.
    lengths: [f32; 4],
    delays: [f32; 4],
    base_ms: [f32; 4],
    signs: [f32; 4],
    /// Fixed LFO offset of this stage as `[cos, sin]`.
    offset: [f32; 2],
    wander: Wander,
}

impl DiffusionStage {
    fn new(index: usize, ms: f32, warp: f32) -> Self {
        let base_ms = BASE_STAGE_MS[index];
        let longest = warped_stage_ms(base_ms[3], 1.0).max(warped_stage_ms(base_ms[3], -1.0));
        let reach = ((longest * MAX_SIZE + MAX_MOD_MS) * ms).ceil() as usize + 4;
        let (sin, cos) = (index as f64 * 0.91).sin_cos();
        let mut stage = Self {
            rings: std::array::from_fn(|_| Ring::new(reach)),
            clock: Clock::default(),
            lengths: [0.0; 4],
            delays: [f32::NAN; 4],
            base_ms,
            signs: STAGE_SIGNS[index],
            offset: [cos as f32, sin as f32],
            wander: Wander::new(0x2468_1357u32.wrapping_mul(2 * index as u32 + 1)),
        };
        stage.retune(ms, warp);
        stage
    }

    fn retune(&mut self, ms: f32, warp: f32) {
        self.lengths = self.base_ms.map(|base| warped_stage_ms(base, warp) * ms);
    }

    /// Forget all audio in O(1).
    fn clear(&mut self) {
        self.clock.clear();
        for ring in &mut self.rings {
            ring.seal(self.clock);
        }
        self.delays = [f32::NAN; 4];
        self.wander.reset();
    }
}

/// Controls that glide, refreshed once per chunk.
#[derive(Clone, Copy, PartialEq)]
struct Glides {
    size: f32,
    diffusion: f32,
    mod_depth: f32,
    width: f32,
    mix: f32,
    warp: f32,
    drift: f32,
}

impl Glides {
    fn landed(target: &[f32; PARAM_COUNT]) -> Self {
        Self {
            size: target[0],
            diffusion: target[1],
            mod_depth: target[4],
            width: target[5],
            mix: target[6],
            warp: target[7],
            drift: target[8],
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
        step(&mut self.diffusion, goal.diffusion);
        step(&mut self.mod_depth, goal.mod_depth);
        step(&mut self.width, goal.width);
        step(&mut self.mix, goal.mix);
        step(&mut self.warp, goal.warp);
        step(&mut self.drift, goal.drift);
    }
}

pub struct Diffuser {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    glides: Glides,
    smooth: f32,
    lfo_phase: f64,
    wander_rate: f32,
    stages: Vec<DiffusionStage>,
    running_stages: usize,
    tuned_warp: f32,
    /// `[cos, sin]` of the scattering angle at the end of the last chunk.
    rotation: [f32; 2],
    gate: SleepGate,
}

impl Diffuser {
    pub fn new(sample_rate: f32, values: [f32; PARAM_COUNT]) -> Self {
        let sr = if sample_rate.is_finite() && sample_rate > 1.0 {
            sample_rate
        } else {
            48_000.0
        };
        let mut target = DEFAULTS;
        for (id, &value) in values.iter().enumerate() {
            let _ = set_value(&mut target, id as u32, value);
        }
        Self {
            sample_rate: sr,
            glides: Glides::landed(&target),
            smooth: glide_coefficient(sr, 0.020),
            lfo_phase: 0.0,
            wander_rate: (TAU * 0.7 / f64::from(sr)).min(0.05) as f32,
            stages: (0..MAX_STAGES)
                .map(|index| DiffusionStage::new(index, 0.001 * sr, target[7]))
                .collect(),
            running_stages: target[2] as usize,
            tuned_warp: target[7],
            rotation: rotation(target[1]),
            target,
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
    }

    /// Empty every stage in O(1).
    fn clear_history(&mut self) {
        self.stages.iter_mut().for_each(DiffusionStage::clear);
        self.gate.reset();
    }

    fn land_controls(&mut self) {
        self.glides = Glides::landed(&self.target);
        self.rotation = rotation(self.glides.diffusion);
    }

    /// Take over the retiring node's tail. Buffers are swapped, not copied.
    pub fn transfer_processing_state_from(&mut self, previous: &mut Self) -> bool {
        if self.sample_rate != previous.sample_rate {
            return false;
        }
        std::mem::swap(&mut self.stages, &mut previous.stages);
        self.running_stages = previous.running_stages;
        self.lfo_phase = previous.lfo_phase;
        self.glides = previous.glides;
        self.tuned_warp = previous.tuned_warp;
        self.rotation = previous.rotation;
        self.gate = previous.gate;
        true
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [out_l, out_r] = output;
        let frames = input[0]
            .len()
            .min(input[1].len())
            .min(out_l.len())
            .min(out_r.len());
        let input = [&input[0][..frames], &input[1][..frames]];
        let phase_step = TAU * f64::from(self.target[3]) / f64::from(self.sample_rate);
        let input_peak = block_peak(input);
        let mut start = self.gate.wake_offset(input, input_peak);
        if self.gate.skip(input_peak) {
            start = frames;
        }
        if start > 0 {
            out_l[..start].fill(0.0);
            out_r[..start].fill(0.0);
            self.land_controls();
            self.lfo_phase = (self.lfo_phase + phase_step * start as f64) % TAU;
            if start == frames {
                return;
            }
        }
        let mut activity = input_peak;
        let goal = Glides::landed(&self.target);
        while start < frames {
            let end = (start + CHUNK).min(frames);
            let count = end - start;
            let before = self.glides;
            if before != goal {
                let amount = 1.0 - (1.0 - self.smooth).powi(count as i32);
                self.glides.approach(&goal, amount);
            }
            let dry = [&input[0][start..end], &input[1][start..end]];
            let bus = self.scatter(dry, phase_step);
            let per_frame = 1.0 / count as f32;
            let mix_step = (self.glides.mix - before.mix) * per_frame;
            let width_step = (self.glides.width - before.width) * per_frame;
            let (mut mix, mut width) = (before.mix, before.width);
            for i in 0..count {
                mix += mix_step;
                width += width_step;
                let left = bus[0][i] + bus[2][i];
                let right = bus[1][i] + bus[3][i];
                let mid = 0.5 * (left + right);
                let side = 0.5 * (left - right) * width;
                out_l[start + i] = dry[0][i] * (1.0 - mix) + (mid + side) * mix;
                out_r[start + i] = dry[1][i] * (1.0 - mix) + (mid - side) * mix;
                activity = activity.max(left.abs()).max(right.abs());
            }
            start = end;
        }
        let stages = &self.stages[..self.stage_count()];
        let memory: f32 = stages.iter().map(|stage| stage.delays[3]).sum();
        if self.gate.settle(activity, frames, memory as usize + 1024) {
            self.clear_history();
        }
    }

    fn stage_count(&self) -> usize {
        (self.target[2] as usize).clamp(2, MAX_STAGES)
    }

    /// Run one chunk through every active stage.
    #[inline]
    fn scatter(&mut self, dry: [&[f32]; 2], phase_step: f64) -> Bus {
        let frames = dry[0].len();
        let ms = 0.001 * self.sample_rate;
        let per_frame = 1.0 / frames as f32;
        let Glides {
            size,
            diffusion,
            mod_depth,
            warp,
            drift,
            ..
        } = self.glides;
        if (warp - self.tuned_warp).abs() > 1e-5 {
            self.tuned_warp = warp;
            for stage in &mut self.stages {
                stage.retune(ms, warp);
            }
        }
        self.lfo_phase = (self.lfo_phase + phase_step * frames as f64) % TAU;
        let (sin, cos) = self.lfo_phase.sin_cos();
        let (sin, cos) = (sin as f32, cos as f32);
        let sway = mod_depth * MAX_MOD_MS * ms;
        let from = self.rotation;
        let to = rotation(diffusion);
        self.rotation = to;

        let mut bus: Bus = [[0.0; CHUNK]; 4];
        bus[0][..frames].copy_from_slice(dry[0]);
        bus[1][..frames].copy_from_slice(dry[1]);
        let count = self.stage_count();
        // A stage that sat idle still holds whatever it last heard.
        for stage in self.stages[..count].iter_mut().skip(self.running_stages) {
            stage.clear();
        }
        self.running_stages = count;
        for stage in &mut self.stages[..count] {
            let s = sin * stage.offset[0] + cos * stage.offset[1];
            let c = cos * stage.offset[0] - sin * stage.offset[1];
            let phases = [s, c, -s, -c];
            let wander = if drift > 1e-4 {
                stage.wander.advance(self.wander_rate, frames)
            } else {
                0.0
            };
            for channel in 0..4 {
                let ring = &mut stage.rings[channel];
                ring.put_block(stage.clock, &bus[channel][..frames]);
                let modulation = phases[channel] * (1.0 - 0.5 * drift) + wander * drift;
                let goal = (stage.lengths[channel] * size + modulation.clamp(-1.0, 1.0) * sway)
                    .clamp(2.0, ring.max_delay());
                let start = if stage.delays[channel].is_nan() {
                    goal
                } else {
                    stage.delays[channel]
                };
                stage.delays[channel] = goal;
                let row = &mut bus[channel];
                ring.read_glide(
                    stage.clock,
                    start,
                    (goal - start) * per_frame,
                    &mut row[..frames],
                );
                for sample in row.iter_mut() {
                    *sample *= stage.signs[channel];
                }
            }
            stage.clock.advance(frames);
            rotate(&mut bus, from, to, frames);
        }
        bus
    }
}

fn rotation(diffusion: f32) -> [f32; 2] {
    let (sin, cos) = (diffusion * std::f32::consts::FRAC_PI_4).sin_cos();
    [cos, sin]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diffuser_preserves_energy_and_scatters_impulse_into_dense_cloud() {
        let mut diff = Diffuser::new(48_000.0, DEFAULTS);
        let n = 16384;
        let mut in_l = vec![0.0f32; n];
        let mut in_r = vec![0.0f32; n];
        for i in 0..256 {
            let win = 0.5 * (1.0 - (TAU * i as f64 / 256.0).cos()) as f32;
            let s = win * (TAU * 1000.0 * i as f64 / 48_000.0).sin() as f32;
            in_l[i] = s;
            in_r[i] = s;
        }
        let energy_in: f64 = in_l
            .iter()
            .zip(&in_r)
            .map(|(&l, &r)| f64::from(l * l + r * r))
            .sum();
        let mut out_l = vec![0.0f32; n];
        let mut out_r = vec![0.0f32; n];
        diff.process_planar([&in_l, &in_r], [&mut out_l, &mut out_r]);

        let energy_out: f64 = out_l
            .iter()
            .zip(&out_r)
            .map(|(&l, &r)| f64::from(l * l + r * r))
            .sum();
        assert!(
            (0.85..=1.15).contains(&(energy_out / energy_in)),
            "expected near-unity bandlimited energy ratio, got {}",
            energy_out / energy_in
        );

        diff.reset();
        in_l.fill(0.0);
        in_r.fill(0.0);
        in_l[0] = 1.0;
        in_r[0] = 1.0;
        out_l.fill(0.0);
        out_r.fill(0.0);
        diff.process_planar([&in_l, &in_r], [&mut out_l, &mut out_r]);
        let active_samples = out_l.iter().filter(|&&x| x.abs() > 1e-4).count();
        let peak = out_l.iter().map(|x| x.abs()).fold(0.0f32, f32::max);
        assert!(
            active_samples > 100 && peak < 0.75,
            "impulse must smear across many samples with lower peak: active={active_samples}, peak={peak}"
        );

        // Positive warp stretches the impulse envelope longer than negative warp
        let mut tight = Diffuser::new(48_000.0, DEFAULTS);
        tight.set_parameter(7, -1.0);
        let mut wide = Diffuser::new(48_000.0, DEFAULTS);
        wide.set_parameter(7, 1.0);
        let mut tl = vec![0.0f32; n];
        let mut tr = vec![0.0f32; n];
        let mut wl = vec![0.0f32; n];
        let mut wr = vec![0.0f32; n];
        tight.process_planar([&in_l, &in_r], [&mut tl, &mut tr]);
        wide.process_planar([&in_l, &in_r], [&mut wl, &mut wr]);
        let last_tight = tl.iter().rposition(|&s| s.abs() > 1e-3).unwrap_or(0);
        let last_wide = wl.iter().rposition(|&s| s.abs() > 1e-3).unwrap_or(0);
        assert!(
            last_wide > last_tight + 500,
            "warp=+1 ({last_wide}) must stretch reflection cloud beyond warp=-1 ({last_tight})"
        );
    }

    #[test]
    fn re_enabled_stages_start_empty_and_a_drained_diffuser_sleeps() {
        let mut node = Diffuser::new(48_000.0, DEFAULTS);
        node.set_parameter(2, 8.0);
        let loud = [0.5f32; 128];
        let quiet = [0.0f32; 128];
        let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
        for _ in 0..100 {
            node.process_planar([&loud, &loud], [&mut l, &mut r]);
        }
        node.set_parameter(2, 2.0);
        for _ in 0..60 {
            node.process_planar([&quiet, &quiet], [&mut l, &mut r]);
        }
        node.set_parameter(2, 8.0);
        for block in 0..400 {
            node.process_planar([&quiet, &quiet], [&mut l, &mut r]);
            assert!(l.iter().all(|s| s.abs() < 1e-2), "stale audio at {block}");
        }
        assert!(node.gate.skip(0.0), "drained diffuser must sleep");
    }
}
