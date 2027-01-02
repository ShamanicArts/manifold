//! Modulated plate/room reverb behind the everyday `reverb` node.
//!
//! Replaces a FreeVerb (eight static combs into four allpasses per side, mono
//! input) while keeping its controls, their ranges, the decay time each
//! `roomSize` gives, and the wet and dry levels. What changes is the sound:
//!
//! - each input channel runs through four allpasses, so the tail is dense from
//!   the first reflections instead of fluttering;
//! - eight mutually prime lines scatter into each other through an orthonormal
//!   matrix, which keeps left/right placement and multiplies echo density;
//! - every line drifts slowly, so no resonance stays put long enough to ring;
//! - damping is applied per second rather than per loop, so long and short lines
//!   darken together.

use crate::tail::{DcBlocker, SleepGate, TailFlusher, block_peak, glide_coefficient};
use crate::tank::{
    BlockAllpass, CHUNK, DelayBank, LEFT_SIGNS, LINES, RIGHT_SIGNS, Row, Rows, SILENT_ROWS, Wander,
    collect, scatter_hadamard,
};

pub const PARAM_COUNT: usize = 5;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.5, 0.5, 0.33, 0.4, 1.0];

/// Line lengths at full size, in milliseconds.
const LINE_MS: [f32; LINES] = [31.71, 37.11, 44.89, 53.17, 62.83, 72.91, 85.39, 98.57];
/// Input allpass lengths in milliseconds, left then right.
const DIFFUSER_MS: [[f32; 4]; 2] = [[2.31, 4.97, 8.17, 13.43], [2.71, 4.57, 8.83, 12.61]];
const DIFFUSER_GAINS: [f32; 4] = [0.72, 0.70, 0.64, 0.58];

/// Peak line modulation in milliseconds, and its two incommensurate rates in Hz.
const SWAY_MS: f32 = 0.42;
const SWAY_HZ: [f32; 2] = [0.37, 0.61];

/// The FreeVerb this node replaces: mean comb length in seconds.
const REFERENCE_LOOP: f32 = 0.03125;
/// Level of the diffused input heard before the tank's first echoes.
const EARLY_LEVEL: f32 = 0.3;
/// Matches the replaced node's wet loudness.
const WET_CALIBRATION: f32 = 0.78;
/// Share of each input side that enters on its own and on the opposite side:
/// placement survives, but a hard-panned source still fills the room.
const SIDE_FEED: [f32; 2] = [0.85, 0.526_8];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() || id as usize >= PARAM_COUNT {
        return false;
    }
    params[id as usize] = value.clamp(0.0, 1.0);
    true
}

/// Per-line gain and damping derived from room size and damping.
#[derive(Clone, Copy, Default)]
struct Room {
    delays: [f32; LINES],
    gains: [f32; LINES],
    damping: [f32; LINES],
}

impl Room {
    fn new(room_size: f32, damping: f32, sample_rate: f32) -> Self {
        // The comb feedback the same setting used to give, as a decay per second.
        let comb_feedback = 0.7 + 0.28 * room_size;
        let decay_rate = comb_feedback.ln() / REFERENCE_LOOP;
        // Likewise the treble loss per comb pass, less what interpolation absorbs.
        let comb_damping = (0.4 * damping - 0.04).max(0.0);
        let treble_rate = ((1.0 - comb_damping) / (1.0 + comb_damping)).ln() / REFERENCE_LOOP;
        let scale = 0.62 + 0.38 * room_size;
        let mut room = Self::default();
        for (line, &ms) in LINE_MS.iter().enumerate() {
            let seconds = ms * scale * 0.001;
            let treble = (treble_rate * seconds).exp();
            room.delays[line] = seconds * sample_rate;
            room.gains[line] = (decay_rate * seconds).exp();
            room.damping[line] = (1.0 - treble) / (1.0 + treble);
        }
        room
    }
}

pub struct Reverb {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smooth: f32,
    /// Room size moves real delay lines, so it glides more slowly than the rest.
    size_smooth: f32,
    room: Room,
    input_dc: [DcBlocker; 2],
    diffusers: [[BlockAllpass; 4]; 2],
    lines: DelayBank,
    chunk: usize,
    damped: [f32; LINES],
    sway_phase: [f64; 2],
    wander: [Wander; LINES],
    wander_rate: f32,
    gate: SleepGate,
    quality_tier: u8,
    eco_mix: f32,
    eco_smooth: f32,
    freeze: bool,
    flusher: TailFlusher,
}

impl Reverb {
    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let sr = sample_rate.max(1.0);
        let ms = 0.001 * sr;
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
        Self {
            sample_rate: sr,
            target,
            current: target,
            smooth: glide_coefficient(sr, 0.02),
            size_smooth: glide_coefficient(sr, 0.12),
            room: Room::new(target[0], target[1], sr),
            input_dc: [DcBlocker::new(sr, 45.0); 2],
            diffusers,
            lines: DelayBank::new(LINE_MS.map(|length| (length + SWAY_MS) * ms)),
            chunk,
            damped: [0.0; LINES],
            sway_phase: [0.0; 2],
            wander: std::array::from_fn(|line| {
                Wander::new(0x5EED_4B1Du32.wrapping_mul(2 * line as u32 + 1))
            }),
            wander_rate: (std::f32::consts::TAU * 0.5 / sr).min(0.05),
            gate: SleepGate::new(),
            quality_tier: 0,
            eco_mix: 0.0,
            eco_smooth: glide_coefficient(sr, 0.01),
            freeze: false,
            flusher: TailFlusher::new(),
        }
    }

    /// Arm a click-free ~3 ms raised-cosine wet fade-out followed by O(1) tank clear.
    pub fn trigger_clear_tail(&mut self) {
        self.flusher.arm(self.sample_rate);
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        if id == 5 {
            return Some(f32::from(self.freeze));
        }
        self.target.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        if id == 5 {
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

    pub fn reset(&mut self) {
        self.reset_to(self.target);
    }

    pub fn reset_to(&mut self, params: [f32; PARAM_COUNT]) {
        self.target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut self.target, id as u32, value);
        }
        self.sway_phase = [0.0; 2];
        self.wander.iter_mut().for_each(Wander::reset);
        self.clear_history();
        self.flusher.reset();
        self.land_controls();
    }

    /// Empty the tail in O(1).
    fn clear_history(&mut self) {
        self.lines.clear();
        self.diffusers
            .iter_mut()
            .flatten()
            .for_each(BlockAllpass::clear);
        self.input_dc.iter_mut().for_each(DcBlocker::reset);
        self.damped = [0.0; LINES];
        self.gate.reset();
    }

    fn land_controls(&mut self) {
        if self.current[..2] != self.target[..2] {
            self.room = Room::new(self.target[0], self.target[1], self.sample_rate);
        }
        self.current = self.target;
        self.eco_mix = if self.quality_tier >= 2 { 1.0 } else { 0.0 };
    }

    /// Take over the retiring node's tail. Buffers are swapped, not copied.
    pub fn transfer_state_from(&mut self, previous: &mut Self) -> bool {
        if self.sample_rate != previous.sample_rate {
            return false;
        }
        std::mem::swap(&mut self.lines, &mut previous.lines);
        std::mem::swap(&mut self.diffusers, &mut previous.diffusers);
        self.current = previous.current;
        self.room = previous.room;
        self.input_dc = previous.input_dc;
        self.damped = previous.damped;
        self.sway_phase = previous.sway_phase;
        self.wander = previous.wander;
        self.gate = previous.gate;
        self.quality_tier = previous.quality_tier;
        self.eco_mix = previous.eco_mix;
        self.freeze = previous.freeze;
        self.flusher = previous.flusher;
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
        let input_peak = block_peak(input);
        let flushing = self.flusher.is_active();
        let mut start = if self.freeze || flushing {
            0
        } else {
            self.gate.wake_offset(input, input_peak)
        };
        if !self.freeze && !flushing && self.gate.skip(input_peak) {
            start = frames;
        }
        if start > 0 {
            out_l[..start].fill(0.0);
            out_r[..start].fill(0.0);
            self.land_controls();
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
            let dry = [&input[0][start..end], &input[1][start..end]];
            let before = self.current;
            self.approach_targets(n);
            let mut wet = self.process_tank(dry);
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
            let out = [&mut out_l[start..end], &mut out_r[start..end]];
            activity = activity.max(self.mix(dry, &wet, out, before));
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
            let memory = 0.15 * self.sample_rate;
            if self.gate.settle(hidden, frames, memory as usize) {
                self.clear_history();
            }
        }
    }

    fn approach_targets(&mut self, frames: usize) {
        if self.current == self.target {
            return;
        }
        for id in 0..PARAM_COUNT {
            let rate = if id == 0 {
                self.size_smooth
            } else {
                self.smooth
            };
            let distance = self.target[id] - self.current[id];
            if distance.abs() < 1e-5 {
                self.current[id] = self.target[id];
            } else {
                self.current[id] += distance * (1.0 - (1.0 - rate).powi(frames as i32));
            }
        }
        self.room = Room::new(self.current[0], self.current[1], self.sample_rate);
    }

    /// Diffuse the input, circulate it, and return the fully wet chunk.
    #[inline]
    fn process_tank(&mut self, dry: [&[f32]; 2]) -> [Row; 2] {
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

        let mut diffused = [[0.0; CHUNK]; 2];
        let [own, other] = SIDE_FEED;
        for side in 0..2 {
            let row = &mut diffused[side][..frames];
            for (sample, (&near, &far)) in row.iter_mut().zip(dry[side].iter().zip(dry[1 - side])) {
                *sample = self.input_dc[side].process(own * near + other * far);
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

        let delays = self.swaying_delays(frames);
        let mut rows = SILENT_ROWS;
        self.lines.read(delays, frames, &mut rows);
        if !self.freeze {
            self.damp(&mut rows, frames);
        }
        let mut wet = collect(&rows);
        scatter_hadamard(&mut rows);
        if !self.freeze {
            for pair in 0..4 {
                for i in 0..CHUNK {
                    rows[2 * pair][i] += 0.5 * LEFT_SIGNS[pair] * diffused[0][i];
                    rows[2 * pair + 1][i] += 0.5 * RIGHT_SIGNS[pair] * diffused[1][i];
                }
            }
        }
        self.lines.write(&rows, frames);
        if !self.freeze {
            for (wet, early) in wet.iter_mut().flatten().zip(diffused.iter().flatten()) {
                *wet += EARLY_LEVEL * early;
            }
        }
        wet
    }

    #[inline]
    fn swaying_delays(&mut self, frames: usize) -> [f32; LINES] {
        use manifold_node::dsp_math::{fast_sin_unit, wrap_unit_f64};
        for (phase, hz) in self.sway_phase.iter_mut().zip(SWAY_HZ) {
            *phase =
                wrap_unit_f64(*phase + f64::from(hz) * frames as f64 / f64::from(self.sample_rate));
        }
        let reach = SWAY_MS * 0.001 * self.sample_rate;
        std::array::from_fn(|line| {
            let turn = self.sway_phase[line & 1] as f32 + line as f32 * 0.125;
            let wander = self.wander[line].advance(self.wander_rate, frames);
            self.room.delays[line] + reach * (0.65 * fast_sin_unit(turn) + 0.35 * wander)
        })
    }

    /// Decay and treble absorption on the way out of every line.
    #[inline]
    fn damp(&mut self, rows: &mut Rows, frames: usize) {
        for (line, row) in rows.iter_mut().enumerate() {
            let keep = self.room.damping[line];
            let direct = (1.0 - keep) * self.room.gains[line];
            let mut state = self.damped[line];
            for sample in &mut row[..frames] {
                state = direct * *sample + keep * state;
                *sample = state;
            }
            self.damped[line] = state;
        }
    }

    /// Width, wet and dry. Returns the chunk's wet peak.
    #[inline]
    fn mix(
        &self,
        dry: [&[f32]; 2],
        wet: &[Row; 2],
        out: [&mut [f32]; 2],
        before: [f32; PARAM_COUNT],
    ) -> f32 {
        // Wet runs to three times and dry to twice unity, as these controls always have.
        let levels = |controls: [f32; PARAM_COUNT]| {
            let [_, _, wet, dry, width] = controls;
            let wet = 1.5 * wet * WET_CALIBRATION;
            [wet * (1.0 + width), wet * (1.0 - width), 2.0 * dry]
        };
        let [mut near, mut far, mut through] = levels(before);
        let goal = levels(self.current);
        let per_frame = 1.0 / dry[0].len() as f32;
        let near_step = (goal[0] - near) * per_frame;
        let far_step = (goal[1] - far) * per_frame;
        let through_step = (goal[2] - through) * per_frame;
        let mut peak = 0.0f32;
        let [out_l, out_r] = out;
        for i in 0..dry[0].len() {
            near += near_step;
            far += far_step;
            through += through_step;
            let (left, right) = (wet[0][i], wet[1][i]);
            out_l[i] = left * near + right * far + dry[0][i] * through;
            out_r[i] = right * near + left * far + dry[1][i] * through;
            peak = peak.max(left.abs()).max(right.abs());
        }
        peak
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn impulse_response(params: [f32; PARAM_COUNT], seconds: f32) -> [Vec<f32>; 2] {
        let n = (seconds * 48_000.0) as usize;
        let mut reverb = Reverb::new(48_000.0, params);
        let mut impulse = vec![0.0; n];
        impulse[0] = 1.0;
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        reverb.process_planar([&impulse, &impulse], [&mut l, &mut r]);
        [l, r]
    }

    /// Reverberation time from the -5..-25 dB span of the energy decay curve.
    fn decay_seconds(response: &[f32]) -> f32 {
        let mut energy = 0.0f64;
        let mut curve: Vec<f64> = response
            .iter()
            .rev()
            .map(|&x| {
                energy += f64::from(x * x);
                energy
            })
            .collect();
        curve.reverse();
        let reach = |db: f64| {
            let level = curve[0] * 10f64.powf(db / 10.0);
            curve.iter().position(|&e| e < level).unwrap()
        };
        3.0 * (reach(-25.0) - reach(-5.0)) as f32 / 48_000.0
    }

    #[test]
    fn preallocated_tail_survives_blocks_and_reset_clears_it() {
        let mut reverb = Reverb::new(48000.0, [0.8, 0.4, 1.0, 0.0, 1.0]);
        let mut impulse = [0.0; 4096];
        impulse[0] = 1.0;
        let silence = [0.0; 4096];
        let mut l = [0.0; 4096];
        let mut r = [0.0; 4096];
        reverb.process_planar([&impulse, &silence], [&mut l, &mut r]);
        assert!(l.iter().chain(r.iter()).any(|value| value.abs() > 1e-6));
        reverb.reset_to([0.8, 0.4, 1.0, 0.0, 1.0]);
        reverb.process_planar([&silence, &silence], [&mut l, &mut r]);
        assert!(l.iter().chain(r.iter()).all(|value| value.abs() < 1e-6));
    }

    #[test]
    fn room_size_keeps_the_decay_times_presets_were_tuned_to() {
        for room in [0.0, 0.5, 0.9] {
            let feedback: f32 = 0.7 + 0.28 * room;
            let wanted = 3.0 * REFERENCE_LOOP / -feedback.log10();
            let [l, _] = impulse_response([room, 0.0, 1.0, 0.0, 1.0], 3.0 * wanted + 0.5);
            let got = decay_seconds(&l);
            assert!(
                (got / wanted - 1.0).abs() < 0.25,
                "room {room}: {got:.2} s instead of {wanted:.2} s"
            );
        }
    }

    #[test]
    fn the_tail_is_dense_wide_and_free_of_ringing() {
        let [l, r] = impulse_response([0.8, 0.3, 1.0, 0.0, 1.0], 2.0);
        // A dense diffuse tail is Gaussian: kurtosis 3. Sparse echoes sit far above.
        let early = &l[4800..9600];
        let moment = |power: i32| {
            early.iter().map(|x| f64::from(*x).powi(power)).sum::<f64>() / early.len() as f64
        };
        let kurtosis = moment(4) / moment(2).powi(2);
        assert!(kurtosis < 4.5, "sparse tail: kurtosis {kurtosis:.1}");

        let product = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>();
        let (l, r) = (&l[4800..], &r[4800..]);
        let correlation = product(l, r) / (product(l, l) * product(r, r)).sqrt();
        assert!(correlation.abs() < 0.25, "narrow tail: {correlation:.2}");

        // No resonance may outlive its neighbours: compare the strongest late
        // partial with the average across a fine frequency grid.
        let late = &l[43_200..60_000];
        let powers: Vec<f64> = (0..600)
            .map(|step| {
                let w = std::f64::consts::TAU * (200.0 + 4.0 * f64::from(step)) / 48_000.0;
                let (mut s, mut c) = (0.0, 0.0);
                for (i, &x) in late.iter().enumerate() {
                    let window = (std::f64::consts::PI * i as f64 / late.len() as f64).sin();
                    let (sin, cos) = (w * i as f64).sin_cos();
                    s += f64::from(x) * window * sin;
                    c += f64::from(x) * window * cos;
                }
                s * s + c * c
            })
            .collect();
        let mean = powers.iter().sum::<f64>() / powers.len() as f64;
        let loudest = powers.iter().fold(0.0f64, |a, &b| a.max(b));
        let ratio = 10.0 * (loudest / mean).log10();
        assert!(ratio < 12.0, "a partial rings {ratio:.1} dB above the tail");
    }

    #[test]
    fn offset_input_leaves_no_dc_and_silence_puts_it_to_sleep() {
        let mut reverb = Reverb::new(48_000.0, [0.2, 0.5, 1.0, 0.0, 1.0]);
        let offset = [0.5f32; 128];
        let quiet = [0.0f32; 128];
        let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
        for _ in 0..1500 {
            reverb.process_planar([&offset, &offset], [&mut l, &mut r]);
        }
        assert!(l.iter().chain(&r).all(|s| s.abs() < 1e-3), "dc {}", l[0]);
        for _ in 0..1500 {
            reverb.process_planar([&quiet, &quiet], [&mut l, &mut r]);
        }
        assert!(reverb.gate.skip(0.0), "0.8 s room still running after 4 s");
    }

    #[test]
    fn freeze_holds_tail_and_clear_tail_flushes_even_while_frozen() {
        let mut reverb = Reverb::new(48_000.0, [0.95, 0.2, 1.0, 0.0, 1.0]);
        let burst: Vec<f32> = (0..4800)
            .map(|i| 0.5 * (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin())
            .collect();
        let (mut l, mut r) = (vec![0.0_f32; 4800], vec![0.0_f32; 4800]);
        reverb.process_planar([&burst, &burst], [&mut l, &mut r]);

        // Engage freeze (param 5) and feed 1 second of silence: energy must sustain!
        assert!(reverb.set_parameter(5, 1.0));
        let quiet = vec![0.0_f32; 4800];
        for _ in 0..10 {
            reverb.process_planar([&quiet, &quiet], [&mut l, &mut r]);
        }
        let frozen_rms = (l.iter().map(|s| s * s).sum::<f32>() / l.len() as f32).sqrt();
        assert!(
            frozen_rms > 0.02,
            "frozen reverb must hold energy indefinitely: rms={frozen_rms}"
        );

        // Trigger clear_tail while STILL frozen: must fade smoothly & hit exact 0.0 within 4 ms.
        reverb.trigger_clear_tail();
        let silence = [0.0_f32; 512];
        let (mut fl, mut fr) = ([0.0_f32; 512], [0.0_f32; 512]);
        reverb.process_planar([&silence, &silence], [&mut fl, &mut fr]);
        let after_4ms = fl[192..]
            .iter()
            .chain(&fr[192..])
            .fold(0.0_f32, |m, &s| m.max(s.abs()));
        assert!(
            after_4ms < 1e-6,
            "CMD_CLEAR_TAIL must flush frozen reverb within 4 ms, got {after_4ms}"
        );
    }
}
