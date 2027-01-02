//! Shimmer: a dense 8-line Jot FDN reverb with waveform-aligned pitch bloom.
//!
//! Input stereo passes through a 4-stage allpass diffuser into an 8-line
//! modulated Walsh-Hadamard FDN tank (`crate::tank`), giving immediate Gaussian
//! echo density (`t_mix < 60 ms`) with zero metallic comb ringing. A stereo
//! [`Splicer`] + [`BandLimiter`] runs in parallel on the tank return with a
//! short (~48 ms) alignment ring and feeds pitched harmonics back into the
//! scattering network so chords bloom smoothly upward (or downward) without
//! slapback gaps.

use crate::ring::{Clock, Ring};
use crate::splicer::{BandLimiter, Splicer};
use crate::tail::{DcBlocker, SleepGate, TailFlusher, block_peak, glide_coefficient, soft_ceiling};
use crate::tank::{
    BlockAllpass, CHUNK, DelayBank, LEFT_SIGNS, LINES, MIN_DELAY, RIGHT_SIGNS, Row, SILENT_ROWS,
    Wander, collect, scatter_hadamard,
};
use manifold_node::dsp_math::{fast_sin_unit, wrap_unit_f64};

pub const PARAM_COUNT: usize = 6;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.6, 12.0, 0.65, 0.45, 0.25, 6000.0];
const LIMITS: [(f32, f32); PARAM_COUNT] = [
    (0.0, 1.0),
    (-12.0, 12.0),
    (0.0, 0.99),
    (0.0, 1.0),
    (0.0, 1.0),
    (100.0, 12000.0),
];

/// Mutually prime FDN tank lengths (ms) at nominal `size = 0.5`.
const LINE_MS: [f32; LINES] = [23.11, 28.37, 34.13, 41.27, 49.03, 57.41, 66.89, 77.17];
/// 4-stage stereo input allpass diffuser lengths (ms) for immediate diffuse buildup.
const DIFFUSER_MS: [[f32; 4]; 2] = [[2.31, 4.97, 8.17, 13.43], [2.71, 4.57, 8.83, 12.61]];
const DIFFUSER_GAINS: [f32; 4] = [0.72, 0.70, 0.64, 0.58];
/// Short pitch-shifter alignment window and base latency (no 1-second slapback gap).
const WINDOW_SECONDS: f32 = 0.075;
const PITCH_BASE_SECONDS: f32 = 0.048;
/// Peak tank line modulation in ms at full `modulation`, driven by two incommensurate LFOs + wander.
const MAX_MOD_MS: f32 = 1.4;
const SWAY_HZ: [f32; 2] = [0.31, 0.53];
/// Share of each input channel injected on its own and opposite tank side.
const SIDE_FEED: [f32; 2] = [0.85, 0.526_8];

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

#[derive(Clone, Copy, Default)]
struct TankParams {
    delays: [f32; LINES],
    gains: [f32; LINES],
    damp_alpha: f32,
}

impl TankParams {
    fn compute(size: f32, feedback: f32, cutoff_hz: f32, sample_rate: f32) -> Self {
        let scale = 0.55 + 0.95 * size;
        let damp_alpha =
            (1.0 - (-std::f32::consts::TAU * cutoff_hz / sample_rate).exp()).clamp(0.002, 0.998);
        let decay_sec = if feedback <= 1e-4 {
            0.0
        } else {
            0.30 + 13.5 * feedback * feedback * (0.65 + 0.70 * size)
        };
        let mut out = Self {
            delays: [0.0; LINES],
            gains: [0.0; LINES],
            damp_alpha,
        };
        for (line, &ms) in LINE_MS.iter().enumerate() {
            let seconds = ms * scale * 0.001;
            out.delays[line] = (seconds * sample_rate).max(MIN_DELAY);
            out.gains[line] = if decay_sec <= 0.0 {
                0.0
            } else {
                10.0_f32.powf(-3.0 * seconds / decay_sec).min(0.996)
            };
        }
        out
    }
}

pub struct Shimmer {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smooth: f32,
    size_smooth: f32,
    tank: TankParams,
    input_dc: [DcBlocker; 2],
    diffusers: [[BlockAllpass; 4]; 2],
    lines: DelayBank,
    chunk: usize,
    damped: [f32; LINES],
    line_dc: [DcBlocker; LINES],
    sway_phase: [f64; 2],
    wander: [Wander; LINES],
    wander_rate: f32,
    pitch_rings: [Ring; 2],
    pitch_clock: Clock,
    splicer: Splicer,
    band_limit: BandLimiter,
    pitch_dc: [DcBlocker; 2],
    gate: SleepGate,
    quality_tier: u8,
    eco_mix: f32,
    eco_smooth: f32,
    freeze: bool,
    flusher: TailFlusher,
}

impl Shimmer {
    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let rate = if sample_rate >= 1_000.0 {
            sample_rate
        } else {
            44_100.0
        };
        let ms = 0.001 * rate;
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        let diffusers = DIFFUSER_MS
            .map(|side| side.map(|length| BlockAllpass::new((length * ms).round() as usize)));
        let chunk = diffusers
            .iter()
            .flatten()
            .map(BlockAllpass::len)
            .fold(CHUNK, usize::min);
        let longest =
            LINE_MS.map(|length| ((length * 1.5 + MAX_MOD_MS + 2.0) * ms).max(MIN_DELAY + 8.0));
        let pitch_reach =
            Splicer::headroom(rate, WINDOW_SECONDS * rate, 2.0, PITCH_BASE_SECONDS * rate).max(512);
        Self {
            sample_rate: rate,
            target,
            current: target,
            smooth: glide_coefficient(rate, 0.015),
            size_smooth: glide_coefficient(rate, 0.08),
            tank: TankParams::compute(target[0], target[2], target[5], rate),
            input_dc: [DcBlocker::new(rate, 25.0); 2],
            diffusers,
            lines: DelayBank::new(longest),
            chunk,
            damped: [0.0; LINES],
            line_dc: [DcBlocker::new(rate, 18.0); LINES],
            sway_phase: [0.0; 2],
            wander: std::array::from_fn(|line| {
                Wander::new(0x51A7_E93Du32.wrapping_mul(2 * line as u32 + 1))
            }),
            wander_rate: (std::f32::consts::TAU * 0.45 / rate).min(0.05),
            pitch_rings: [Ring::new(pitch_reach), Ring::new(pitch_reach)],
            pitch_clock: Clock::default(),
            splicer: Splicer::new(rate, pitch_reach),
            band_limit: BandLimiter::new(rate),
            pitch_dc: [DcBlocker::new(rate, 20.0); 2],
            gate: SleepGate::new(),
            quality_tier: 0,
            eco_mix: 0.0,
            eco_smooth: glide_coefficient(rate, 0.01),
            freeze: false,
            flusher: TailFlusher::new(),
        }
    }

    /// Arm a click-free ~3 ms raised-cosine wet fade-out followed by O(1) tank clear.
    pub fn trigger_clear_tail(&mut self) {
        self.flusher.arm(self.sample_rate);
    }

    fn clear_history(&mut self) {
        self.lines.clear();
        self.diffusers
            .iter_mut()
            .flatten()
            .for_each(BlockAllpass::clear);
        self.input_dc.iter_mut().for_each(DcBlocker::reset);
        self.line_dc.iter_mut().for_each(DcBlocker::reset);
        self.pitch_dc.iter_mut().for_each(DcBlocker::reset);
        self.damped = [0.0; LINES];
        self.wander.iter_mut().for_each(Wander::reset);
        self.pitch_clock.clear();
        for ring in &mut self.pitch_rings {
            ring.seal(self.pitch_clock);
        }
        self.splicer.reset();
        self.band_limit.reset();
        self.gate.reset();
    }

    pub fn reset(&mut self) {
        self.reset_to(self.target);
    }

    pub fn reset_to(&mut self, params: [f32; PARAM_COUNT]) {
        self.target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut self.target, id as u32, value);
        }
        self.current = self.target;
        self.sway_phase = [0.0; 2];
        self.tank = TankParams::compute(
            self.current[0],
            self.current[2],
            self.current[5],
            self.sample_rate,
        );
        self.eco_mix = if self.quality_tier >= 2 { 1.0 } else { 0.0 };
        self.clear_history();
        self.flusher.reset();
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        if id == 6 {
            return Some(f32::from(self.freeze));
        }
        self.target.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        if id == 6 {
            self.freeze = value >= 0.5;
            return true;
        }
        set_value(&mut self.target, id, value)
    }

    /// Set the active per-block quality tier (`0` = Studio, `1` = Live, `2` = Eco).
    /// Zero-PDC-jump: Studio/Live run full 4-stage diffusion; Eco crossfades cleanly to 2 stages.
    #[inline]
    pub fn set_quality_tier(&mut self, tier: u8) {
        self.quality_tier = tier;
    }

    /// Copy live tank, diffuser, splicer, and filter state from another instance at the same
    /// sample rate with zero allocation (used on first stereo parameter split).
    pub fn transfer_state_from(&mut self, previous: &Self) {
        if self.sample_rate != previous.sample_rate {
            return;
        }
        self.target = previous.target;
        self.current = previous.current;
        self.tank = previous.tank;
        self.input_dc = previous.input_dc;
        for (dst_side, src_side) in self.diffusers.iter_mut().zip(&previous.diffusers) {
            for (dst_ap, src_ap) in dst_side.iter_mut().zip(src_side) {
                dst_ap.copy_state_from(src_ap);
            }
        }
        self.lines.copy_state_from(&previous.lines);
        self.damped = previous.damped;
        self.line_dc = previous.line_dc;
        self.sway_phase = previous.sway_phase;
        self.wander = previous.wander;
        self.pitch_rings[0].copy_state_from(&previous.pitch_rings[0]);
        self.pitch_rings[1].copy_state_from(&previous.pitch_rings[1]);
        self.pitch_clock = previous.pitch_clock;
        self.splicer.copy_state_from(&previous.splicer);
        self.band_limit.copy_state_from(&previous.band_limit);
        self.pitch_dc = previous.pitch_dc;
        self.gate = previous.gate;
        self.quality_tier = previous.quality_tier;
        self.eco_mix = previous.eco_mix;
        self.freeze = previous.freeze;
        self.flusher = previous.flusher;
    }

    fn approach_targets(&mut self, frames: usize) {
        if self.current == self.target {
            return;
        }
        let n = frames as i32;
        for id in 0..PARAM_COUNT {
            let rate = if id == 0 {
                self.size_smooth
            } else {
                self.smooth
            };
            let dist = self.target[id] - self.current[id];
            if dist.abs() < 1e-5 {
                self.current[id] = self.target[id];
            } else {
                self.current[id] += dist * (1.0 - (1.0 - rate).powi(n));
            }
        }
        self.tank = TankParams::compute(
            self.current[0],
            self.current[2],
            self.current[5],
            self.sample_rate,
        );
    }

    #[inline]
    fn swaying_delays(&mut self, frames: usize, modulation: f32) -> [f32; LINES] {
        for (phase, hz) in self.sway_phase.iter_mut().zip(SWAY_HZ) {
            *phase =
                wrap_unit_f64(*phase + f64::from(hz) * frames as f64 / f64::from(self.sample_rate));
        }
        let reach = (0.18 + 0.82 * modulation) * MAX_MOD_MS * 0.001 * self.sample_rate;
        std::array::from_fn(|line| {
            let turn = self.sway_phase[line & 1] as f32 + line as f32 * 0.125;
            let wander = self.wander[line].advance(self.wander_rate, frames);
            (self.tank.delays[line] + reach * (0.65 * fast_sin_unit(turn) + 0.35 * wander))
                .max(MIN_DELAY)
        })
    }

    #[inline]
    fn process_chunk(&mut self, dry: [&[f32]; 2]) -> [Row; 2] {
        let frames = dry[0].len();
        let eco_target = if self.quality_tier >= 2 { 1.0 } else { 0.0 };
        let eco_before = self.eco_mix;
        if (eco_target - self.eco_mix).abs() < 1e-4 {
            self.eco_mix = eco_target;
        } else {
            let step_k = 1.0 - (1.0 - self.eco_smooth).powi(frames as i32);
            self.eco_mix += (eco_target - self.eco_mix) * step_k;
            if (eco_target - self.eco_mix).abs() < 1e-4 {
                self.eco_mix = eco_target;
            }
        }
        let eco_after = self.eco_mix;

        let mut diffused = [[0.0f32; CHUNK]; 2];
        let [own, other] = SIDE_FEED;
        for side in 0..2 {
            let row = &mut diffused[side][..frames];
            for (dst, (&near, &far)) in row.iter_mut().zip(dry[side].iter().zip(dry[1 - side])) {
                *dst = self.input_dc[side].process(own * near + other * far);
            }
            if eco_before == 0.0 && eco_after == 0.0 {
                for (allpass, gain) in self.diffusers[side].iter_mut().zip(DIFFUSER_GAINS) {
                    allpass.process(row, gain, 0.0);
                }
            } else if eco_before == 1.0 && eco_after == 1.0 {
                self.diffusers[side][0].process(row, DIFFUSER_GAINS[0], 0.0);
                self.diffusers[side][1].process(row, DIFFUSER_GAINS[1], 0.0);
            } else {
                self.diffusers[side][0].process(row, DIFFUSER_GAINS[0], 0.0);
                self.diffusers[side][1].process(row, DIFFUSER_GAINS[1], 0.0);
                let eco_row = diffused[side];
                let row = &mut diffused[side][..frames];
                self.diffusers[side][2].process(row, DIFFUSER_GAINS[2], 0.0);
                self.diffusers[side][3].process(row, DIFFUSER_GAINS[3], 0.0);
                let eco_step = (eco_after - eco_before) / frames as f32;
                let mut m = eco_before;
                for i in 0..frames {
                    m += eco_step;
                    row[i] += (eco_row[i] - row[i]) * m;
                }
                if eco_after >= 1.0 {
                    self.diffusers[side][2].clear();
                    self.diffusers[side][3].clear();
                }
            }
        }

        let modulation = self.current[4];
        let delays = self.swaying_delays(frames, modulation);
        let mut rows = SILENT_ROWS;
        self.lines.read(delays, frames, &mut rows);

        let alpha = self.tank.damp_alpha;
        if !self.freeze {
            for (line, row) in rows.iter_mut().enumerate() {
                let gain = self.tank.gains[line];
                let mut lp = self.damped[line];
                let dc = &mut self.line_dc[line];
                for sample in &mut row[..frames] {
                    lp += (gain * *sample - lp) * alpha;
                    if lp.abs() < 1e-24 {
                        lp = 0.0;
                    }
                    *sample = dc.process(lp);
                }
                self.damped[line] = lp;
            }
        }

        let tank_wet = collect(&rows);
        scatter_hadamard(&mut rows);

        let pitch_st = self.current[1];
        let pitch_active = !self.freeze && pitch_st.abs() > 0.01 && self.current[2] > 1e-4;
        let mut pitched = [[0.0f32; CHUNK]; 2];

        if pitch_active {
            let ratio = 2.0_f32.powf(pitch_st * (1.0 / 12.0));
            self.band_limit.set_ratio(ratio);
            let window = WINDOW_SECONDS * self.sample_rate;
            let base_delay = PITCH_BASE_SECONDS * self.sample_rate;

            for i in 0..frames {
                // Feed tank + diffused input so pitched harmonics bloom within ~50 ms.
                let feed_l = soft_ceiling(tank_wet[0][i] + 0.35 * diffused[0][i], 1.2, 2.2);
                let feed_r = soft_ceiling(tank_wet[1][i] + 0.35 * diffused[1][i], 1.2, 2.2);
                let lim_l = self.band_limit.process(0, feed_l);
                let lim_r = self.band_limit.process(1, feed_r);
                self.pitch_rings[0].put(self.pitch_clock, lim_l);
                self.pitch_rings[1].put(self.pitch_clock, lim_r);
                self.splicer.feed(lim_l + lim_r);
                let shifted = self.splicer.read(
                    &self.pitch_rings,
                    self.pitch_clock,
                    ratio,
                    window,
                    base_delay,
                );
                self.pitch_clock.advance(1);
                // Rotate L/R slightly on each shimmer bloom pass for wide stereo halo.
                let rot_l = self.pitch_dc[0].process(0.8 * shifted[0] + 0.6 * shifted[1]);
                let rot_r = self.pitch_dc[1].process(0.8 * shifted[1] - 0.6 * shifted[0]);
                pitched[0][i] = rot_l;
                pitched[1][i] = rot_r;
            }

            // Energy-preserving passive feedback blend: 0.72 unshifted FDN + 0.56 pitched bloom
            // (sqrt(0.72^2 + 0.56^2) = 0.912 < 1.0 for uncorrelated signals -> unconditionally stable).
            let shimmer_fb = 0.56 * self.current[2].min(0.95);
            for pair in 0..4 {
                let ls = 0.5 * LEFT_SIGNS[pair];
                let rs = 0.5 * RIGHT_SIGNS[pair];
                for i in 0..frames {
                    let in_l = ls * (diffused[0][i] + shimmer_fb * pitched[0][i]);
                    let in_r = rs * (diffused[1][i] + shimmer_fb * pitched[1][i]);
                    rows[2 * pair][i] = soft_ceiling(0.72 * rows[2 * pair][i] + in_l, 1.2, 2.2);
                    rows[2 * pair + 1][i] =
                        soft_ceiling(0.72 * rows[2 * pair + 1][i] + in_r, 1.2, 2.2);
                }
            }
        } else if !self.freeze {
            for pair in 0..4 {
                let ls = 0.5 * LEFT_SIGNS[pair];
                let rs = 0.5 * RIGHT_SIGNS[pair];
                for i in 0..frames {
                    rows[2 * pair][i] =
                        soft_ceiling(rows[2 * pair][i] + ls * diffused[0][i], 1.2, 2.2);
                    rows[2 * pair + 1][i] =
                        soft_ceiling(rows[2 * pair + 1][i] + rs * diffused[1][i], 1.2, 2.2);
                }
            }
        }

        self.lines.write(&rows, frames);

        let mut wet = [[0.0f32; CHUNK]; 2];
        if pitch_active {
            for side in 0..2 {
                for i in 0..frames {
                    wet[side][i] = 0.68 * tank_wet[side][i]
                        + 0.48 * pitched[side][i]
                        + 0.22 * diffused[side][i];
                }
            }
        } else if self.freeze {
            for side in 0..2 {
                wet[side][..frames].copy_from_slice(&tank_wet[side][..frames]);
            }
        } else {
            for side in 0..2 {
                for i in 0..frames {
                    wet[side][i] = 0.88 * tank_wet[side][i] + 0.24 * diffused[side][i];
                }
            }
        }
        wet
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let input_peak = block_peak([&in_l[..frames], &in_r[..frames]]);
        let flushing = self.flusher.is_active();
        let mut start = if self.freeze || flushing {
            0
        } else {
            self.gate
                .wake_offset([&in_l[..frames], &in_r[..frames]], input_peak)
        };
        if !self.freeze && !flushing && self.gate.skip(input_peak) {
            start = frames;
        }
        if start > 0 {
            out_l[..start].fill(0.0);
            out_r[..start].fill(0.0);
            self.current = self.target;
            self.tank = TankParams::compute(
                self.current[0],
                self.current[2],
                self.current[5],
                self.sample_rate,
            );
            self.eco_mix = if self.quality_tier >= 2 { 1.0 } else { 0.0 };
            if start == frames {
                return;
            }
        }
        let mut activity = input_peak;
        while start < frames {
            let chunk_limit = if self.flusher.is_active() {
                self.chunk.min(self.flusher.remaining())
            } else {
                self.chunk
            };
            let end = (start + chunk_limit).min(frames);
            let n = end - start;
            let mix_before = self.current[3];
            self.approach_targets(n);
            let mix_after = self.current[3];
            let mix_step = (mix_after - mix_before) / n as f32;
            let dry = [&in_l[start..end], &in_r[start..end]];
            let mut wet = self.process_chunk(dry);
            let mut flush_done = false;
            if self.flusher.is_active() {
                for i in 0..n {
                    let (scale, done) = self.flusher.step();
                    wet[0][i] *= scale;
                    wet[1][i] *= scale;
                    if done {
                        flush_done = true;
                    }
                }
            }
            let mut mix = mix_before;
            for i in 0..n {
                mix += mix_step;
                let wl = wet[0][i];
                let wr = wet[1][i];
                out_l[start + i] = dry[0][i] + (wl - dry[0][i]) * mix;
                out_r[start + i] = dry[1][i] + (wr - dry[1][i]) * mix;
                activity = activity.max(wl.abs()).max(wr.abs());
            }
            if flush_done {
                self.clear_history();
            }
            start = end;
        }

        if !self.freeze {
            let hidden = self
                .damped
                .iter()
                .fold(activity, |peak, state| peak.max(state.abs()));
            let memory = (0.35 * self.sample_rate) as usize;
            if self.gate.settle(hidden, frames, memory) {
                self.clear_history();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_discards_old_delay_contents() {
        let mut node = Shimmer::new(48_000.0, [0.0, 0.0, 0.0, 1.0, 0.0, 6000.0]);
        let one = [1.0; 128];
        let zero = [0.0; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        node.process_planar([&one, &one], [&mut left, &mut right]);
        node.reset_to([0.0, 0.0, 0.0, 1.0, 0.0, 6000.0]);
        node.process_planar([&zero, &zero], [&mut left, &mut right]);
        assert_eq!(left, zero);
        assert_eq!(right, zero);
    }

    #[test]
    fn high_feedback_loop_stays_bounded_and_blocks_dc() {
        let mut node = Shimmer::new(48_000.0, [0.25, 12.0, 0.98, 1.0, 0.2, 8000.0]);
        let hot = [0.85f32; 256];
        let mut left = [0.0f32; 256];
        let mut right = [0.0f32; 256];
        let mut peak = 0.0f32;
        for _ in 0..400 {
            node.process_planar([&hot, &hot], [&mut left, &mut right]);
            for &s in left.iter().chain(right.iter()) {
                assert!(s.is_finite());
                peak = peak.max(s.abs());
            }
        }
        assert!(
            peak <= 4.0,
            "shimmer feedback should stay softly bounded, got {peak}"
        );
    }

    #[test]
    fn a_mono_ping_becomes_a_wide_diffuse_tail_and_then_sleeps() {
        let mut node = Shimmer::new(48_000.0, [0.6, 12.0, 0.65, 1.0, 0.3, 8000.0]);
        let n = 96_000;
        let input: Vec<f32> = (0..n)
            .map(|i| {
                if i < 2400 {
                    (i as f32 * 0.07).sin() * 0.5
                } else {
                    0.0
                }
            })
            .collect();
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        node.process_planar([&input, &input], [&mut l, &mut r]);

        // Must have immediate diffuse bloom (no 1-second silent gap).
        let early_energy: f32 = l[2400..14_400].iter().map(|v| v * v).sum();
        assert!(
            early_energy > 1e-2,
            "shimmer must bloom immediately without a slapback gap: early_energy={early_energy}"
        );

        let tail = 24_000..60_000;
        let energy = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(a, b)| a * b).sum::<f32>();
        let (tl, tr) = (&l[tail.clone()], &r[tail]);
        let (ll, rr) = (energy(tl, tl), energy(tr, tr));
        assert!(ll > 1e-3 && rr > 1e-3, "no tail: {ll} {rr}");
        let correlation = energy(tl, tr) / (ll * rr).sqrt();
        assert!(
            correlation.abs() < 0.35,
            "tail is too narrow: {correlation}"
        );

        let quiet = [0.0; 512];
        let (mut l, mut r) = ([0.0; 512], [0.0; 512]);
        for _ in 0..3000 {
            node.process_planar([&quiet, &quiet], [&mut l, &mut r]);
        }
        assert!(node.gate.skip(0.0));
    }

    #[test]
    fn freeze_holds_and_clear_tail_flushes_shimmer_cleanly() {
        let mut node = Shimmer::new(48_000.0, [0.7, 12.0, 0.95, 1.0, 0.2, 8000.0]);
        let burst: Vec<f32> = (0..4800)
            .map(|i| 0.5 * (std::f32::consts::TAU * 330.0 * i as f32 / 48_000.0).sin())
            .collect();
        let (mut l, mut r) = (vec![0.0_f32; 4800], vec![0.0_f32; 4800]);
        node.process_planar([&burst, &burst], [&mut l, &mut r]);

        assert!(node.set_parameter(6, 1.0)); // freeze = On
        let quiet = vec![0.0_f32; 4800];
        for _ in 0..10 {
            node.process_planar([&quiet, &quiet], [&mut l, &mut r]);
        }
        let frozen_rms = (l.iter().map(|s| s * s).sum::<f32>() / l.len() as f32).sqrt();
        assert!(
            frozen_rms > 0.01,
            "frozen shimmer must sustain energy: rms={frozen_rms}"
        );

        node.trigger_clear_tail();
        let silence = [0.0_f32; 512];
        let (mut fl, mut fr) = ([0.0_f32; 512], [0.0_f32; 512]);
        node.process_planar([&silence, &silence], [&mut fl, &mut fr]);
        let after_4ms = fl[192..]
            .iter()
            .chain(&fr[192..])
            .fold(0.0_f32, |m, &s| m.max(s.abs()));
        assert!(
            after_4ms < 1e-6,
            "CMD_CLEAR_TAIL must flush frozen shimmer within 4 ms, got {after_4ms}"
        );
    }
}
