//! Host-PPQ synced breakpoint automation lane outputting smooth `SignalKind::Control`.
//!
//! Runtime editing via `apply_command`:
//! - `CMD_SET_POINTS` (`opcode = 1`): packed slice of 3-float tuples
//!   `[beat, norm_value_0_to_1, curve_kind, ...]` (up to 4096 points, where
//!   `curve_kind`: `0=linear, 1=exp, 2=S-curve, 3=step`).
//! - `CMD_ARM_BAR_DEADLINE` (`opcode = 2`): one-shot sample-accurate arrival on a bar/PPQ
//!   deadline: `[deadline_mode, deadline_value, target_norm, curve_mode, (opt) beats_per_bar]`
//!   where `deadline_mode`: `0=nextBar + N bars`, `1=absolute bar index`, `2=absolute PPQ beat`,
//!   and `curve_mode`: `0=linear glide, 1=exp glide, 2=S-curve glide, 3=atStart step, 4=atEnd step`.
//! - `CMD_CANCEL_BAR_DEADLINE` (`opcode = 3`): cancels any active/held bar-deadline arrival.
//!
//! Prepared A/B quantized pattern banks via `receive_resource(slot, OPAQUE_STATE, meta, data)`
//! (mirroring `MidiClip`):
//! - `slot = 0`, `meta = [1.0, quantum, length_a, length_b, count_a]`, `data = [beat, val, curve, ...]`
//! - `slot = 1` / `2`, `meta = [2.0, slot_idx, length]`, `data = [beat, val, curve, ...]` (inactive bank)
//!
//! Built-in presets (`preset = 1..5`) work immediately with zero setup.

use manifold_node::{TransportSpan, TransportState};

pub const PARAM_LENGTH_BEATS: u32 = 0;
pub const PARAM_MIN_OUT: u32 = 1;
pub const PARAM_MAX_OUT: u32 = 2;
pub const PARAM_TEMPO: u32 = 3;
pub const PARAM_SMOOTH_MS: u32 = 4;
pub const PARAM_LOOP: u32 = 5;
pub const PARAM_PRESET: u32 = 6; // 0=Custom, 1=Rise, 2=Fall, 3=FilterPump, 4=SidechainDuck, 5=Staircase
/// A/B request for a prepared automation bank. Switches cleanly on the next quantum boundary.
pub const PARAM_PATTERN_SLOT: u32 = 7;

pub const CMD_SET_POINTS: u32 = 1;
pub const CMD_ARM_BAR_DEADLINE: u32 = 2;
pub const CMD_CANCEL_BAR_DEADLINE: u32 = 3;

pub const DEADLINE_MODE_RELATIVE_BARS: u8 = 0;
pub const DEADLINE_MODE_ABSOLUTE_BAR: u8 = 1;
pub const DEADLINE_MODE_ABSOLUTE_PPQ: u8 = 2;

pub const EDGE_GLIDE_LINEAR: u8 = 0;
pub const EDGE_GLIDE_EXP: u8 = 1;
pub const EDGE_GLIDE_SCURVE: u8 = 2;
pub const EDGE_AT_START: u8 = 3;
pub const EDGE_AT_END: u8 = 4;

const MAX_POINTS: usize = 4096;
pub const SLOT_CAPACITY: usize = MAX_POINTS / 2;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Point {
    beat: f32,
    value: f32,
    curve: u8, // 0=linear, 1=exp, 2=scurve, 3=step
}

pub struct AutomationLane {
    sample_rate: f32,
    length_beats: f32,
    min_out: f32,
    max_out: f32,
    tempo_bpm: f32,
    smooth_ms: f32,
    loop_enabled: bool,
    preset: u32,

    points: [Point; MAX_POINTS],
    count: usize,

    // Prepared A/B quantized bank state (quantum == 0.0 selects single-lane mode).
    quantum: f64,
    pattern_lengths: [f64; 2],
    pattern_counts: [usize; 2],
    active_pattern: usize,
    requested_pattern: usize,
    bank_origin: f64,
    bank_last_ppq: f64,
    bank_has_last: bool,

    // One-shot sample-accurate bar-deadline arrival state.
    deadline_state: u8, // 0=idle, 1=armed (awaiting first sample), 2=running, 3=arrived/held
    deadline_mode: u8,
    deadline_curve: u8,
    deadline_value: f64,
    deadline_beats_per_bar: f64,
    deadline_target_norm: f32,
    deadline_start_ppq: f64,
    deadline_end_ppq: f64,
    deadline_start_val: f32,
    deadline_end_val: f32,
    deadline_progress: f32,

    beat_phase: f64,
    cur_val: f32,
    smooth_coeff: f32,
    prev_trigger: f32,
}

impl AutomationLane {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let mut s = Self {
            sample_rate: sr,
            length_beats: 4.0,
            min_out: 0.0,
            max_out: 1.0,
            tempo_bpm: 120.0,
            smooth_ms: 4.0,
            loop_enabled: true,
            preset: 3,
            points: [Point::default(); MAX_POINTS],
            count: 0,
            quantum: 0.0,
            pattern_lengths: [4.0, 4.0],
            pattern_counts: [0, 0],
            active_pattern: 0,
            requested_pattern: 0,
            bank_origin: 0.0,
            bank_last_ppq: 0.0,
            bank_has_last: false,
            deadline_state: 0,
            deadline_mode: 0,
            deadline_curve: 0,
            deadline_value: 0.0,
            deadline_beats_per_bar: 4.0,
            deadline_target_norm: 0.0,
            deadline_start_ppq: 0.0,
            deadline_end_ppq: 0.0,
            deadline_start_val: 0.0,
            deadline_end_val: 0.0,
            deadline_progress: 0.0,
            beat_phase: 0.0,
            cur_val: 0.0,
            smooth_coeff: 1.0,
            prev_trigger: 0.0,
        };
        s.update_smoothing();
        s.load_preset(3);
        s
    }

    fn update_smoothing(&mut self) {
        if self.smooth_ms <= 0.05 {
            self.smooth_coeff = 1.0;
        } else {
            let tau = (self.smooth_ms * 0.001) * self.sample_rate;
            self.smooth_coeff = 1.0 - (-1.0 / tau.max(1.0)).exp();
        }
    }

    pub fn load_preset(&mut self, preset: u32) {
        self.quantum = 0.0;
        self.bank_origin = 0.0;
        self.bank_has_last = false;
        self.count = 0;
        let pts: &[(f32, f32, u8)] = match preset {
            // 1: Smooth build-up rise (S-curve)
            1 => &[(0.0, 0.0, 2), (4.0, 1.0, 0)],
            // 2: Exponential decay fall
            2 => &[(0.0, 1.0, 1), (4.0, 0.0, 0)],
            // 3: Classic filter swell & drop across 4 beats
            3 => &[
                (0.0, 0.15, 2),
                (1.5, 0.95, 1),
                (2.5, 0.3, 2),
                (3.5, 1.0, 1),
                (4.0, 0.15, 0),
            ],
            // 4: Quarter-note sidechain pump (ducks every beat)
            4 => &[
                (0.0, 0.05, 1),
                (0.85, 1.0, 0),
                (1.0, 0.05, 1),
                (1.85, 1.0, 0),
                (2.0, 0.05, 1),
                (2.85, 1.0, 0),
                (3.0, 0.05, 1),
                (3.85, 1.0, 0),
                (4.0, 0.05, 0),
            ],
            // 5: 4-step quantized staircase
            5 => &[
                (0.0, 0.2, 3),
                (1.0, 0.5, 3),
                (2.0, 0.85, 3),
                (3.0, 0.4, 3),
                (4.0, 0.2, 3),
            ],
            _ => &[(0.0, 0.5, 0), (4.0, 0.5, 0)],
        };
        for &(beat, value, curve) in pts.iter().take(MAX_POINTS) {
            self.points[self.count] = Point { beat, value, curve };
            self.count += 1;
        }
    }

    fn validate_point_slice(
        args: &[f32],
        offset: usize,
        len: usize,
        max_count: usize,
        max_beat: f32,
    ) -> bool {
        if !len.is_multiple_of(3) || offset + len > args.len() {
            return false;
        }
        let count = len / 3;
        if count > max_count {
            return false;
        }
        let mut prev_beat = 0.0_f32;
        #[allow(clippy::needless_range_loop)]
        for i in 0..count {
            let base = offset + i * 3;
            let raw_beat = args[base];
            let raw_value = args[base + 1];
            let raw_curve = args[base + 2];
            if !raw_beat.is_finite() || !raw_value.is_finite() || !raw_curve.is_finite() {
                return false;
            }
            if raw_beat < 0.0 || (max_beat > 0.0 && raw_beat > max_beat) {
                return false;
            }
            if raw_beat < prev_beat {
                return false;
            }
            prev_beat = raw_beat;
        }
        true
    }

    fn store_bank_points(
        &mut self,
        slot: usize,
        length: f32,
        args: &[f32],
        offset: usize,
        len: usize,
    ) {
        let start = slot * SLOT_CAPACITY;
        let count = len / 3;
        #[allow(clippy::needless_range_loop)]
        for i in 0..count {
            let base = offset + i * 3;
            self.points[start + i] = Point {
                beat: args[base].max(0.0),
                value: args[base + 1].clamp(0.0, 1.0),
                curve: args[base + 2].round().clamp(0.0, 3.0) as u8,
            };
        }
        self.pattern_lengths[slot] = f64::from(length);
        self.pattern_counts[slot] = count;
    }

    /// Install prepared A/B banks (`meta = [1.0, quantum, length_a, length_b, count_a]`)
    /// or refresh the inactive bank between blocks (`meta = [2.0, slot, length]`).
    /// Validates every word atomically before mutating live state.
    pub fn receive_patterns(&mut self, meta: &[f32], data: &[f32]) -> bool {
        if meta.len() == 5 && meta[0] == 1.0 {
            let quantum = meta[1];
            let length_a = meta[2];
            let length_b = meta[3];
            let count_a = meta[4];
            if !quantum.is_finite()
                || quantum < 0.125
                || quantum > 1024.0
                || !length_a.is_finite()
                || length_a < 0.5
                || length_a > 1024.0
                || !length_b.is_finite()
                || length_b < 0.5
                || length_b > 1024.0
                || !count_a.is_finite()
                || count_a < 0.0
                || count_a > SLOT_CAPACITY as f32
                || count_a.fract() != 0.0
            {
                return false;
            }
            let split = (count_a as usize) * 3;
            if split > data.len() {
                return false;
            }
            let len_b = data.len() - split;
            if !Self::validate_point_slice(data, 0, split, SLOT_CAPACITY, length_a)
                || !Self::validate_point_slice(data, split, len_b, SLOT_CAPACITY, length_b)
            {
                return false;
            }
            self.store_bank_points(0, length_a, data, 0, split);
            self.store_bank_points(1, length_b, data, split, len_b);
            self.quantum = f64::from(quantum);
            self.active_pattern = 0;
            self.bank_origin = 0.0;
            self.bank_has_last = false;
            self.preset = 0;
            self.count = 0;
            return true;
        }
        if meta.len() == 3 && meta[0] == 2.0 && self.quantum > 0.0 {
            let slot_f = meta[1];
            let length = meta[2];
            if (slot_f != 0.0 && slot_f != 1.0)
                || !length.is_finite()
                || length < 0.5
                || length > 1024.0
            {
                return false;
            }
            let slot = slot_f as usize;
            if slot == self.active_pattern {
                return false;
            }
            if !Self::validate_point_slice(data, 0, data.len(), SLOT_CAPACITY, length) {
                return false;
            }
            self.store_bank_points(slot, length, data, 0, data.len());
            return true;
        }
        false
    }

    /// True when prepared A/B banks are installed.
    pub fn has_pattern_bank(&self) -> bool {
        self.quantum > 0.0
    }

    /// Currently playing A/B bank index (`0` or `1`).
    pub fn active_pattern_slot(&self) -> usize {
        self.active_pattern
    }

    /// True when a quantized A/B bank swap is queued for the next quantum boundary.
    pub fn pattern_swap_pending(&self) -> bool {
        self.quantum > 0.0 && self.active_pattern != self.requested_pattern
    }

    /// True when a bar-deadline arrival is armed, running, or holding its target.
    pub fn deadline_active(&self) -> bool {
        self.deadline_state != 0
    }

    /// Normalized progress `0..1` of the current bar-deadline arrival.
    pub fn deadline_progress(&self) -> f32 {
        self.deadline_progress
    }

    pub fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        if opcode == CMD_CANCEL_BAR_DEADLINE {
            if !args.is_empty() {
                return false;
            }
            self.deadline_state = 0;
            self.deadline_progress = 0.0;
            return true;
        }
        if opcode == CMD_ARM_BAR_DEADLINE {
            if args.len() != 4 && args.len() != 5 {
                return false;
            }
            let raw_mode = args[0];
            let raw_deadline = args[1];
            let raw_target = args[2];
            let raw_curve = args[3];
            let raw_bpb = if args.len() == 5 { args[4] } else { 4.0 };
            if !raw_mode.is_finite()
                || !raw_deadline.is_finite()
                || !raw_target.is_finite()
                || !raw_curve.is_finite()
                || !raw_bpb.is_finite()
                || raw_bpb < 0.25
                || raw_bpb > 64.0
            {
                return false;
            }
            let mode = raw_mode.round();
            if mode < 0.0 || mode > 2.0 {
                return false;
            }
            let curve = raw_curve.round();
            if curve < 0.0 || curve > 4.0 {
                return false;
            }
            if raw_deadline < 0.0 {
                return false;
            }
            self.deadline_mode = mode as u8;
            self.deadline_value = f64::from(raw_deadline);
            self.deadline_target_norm = raw_target.clamp(0.0, 1.0);
            self.deadline_curve = curve as u8;
            self.deadline_beats_per_bar = f64::from(raw_bpb);
            self.deadline_state = 1;
            self.deadline_progress = 0.0;
            return true;
        }
        if opcode != CMD_SET_POINTS || !args.len().is_multiple_of(3) || args.is_empty() {
            return false;
        }
        if !Self::validate_point_slice(args, 0, args.len(), MAX_POINTS, 0.0) {
            return false;
        }
        let count = args.len() / 3;
        #[allow(clippy::needless_range_loop)]
        for i in 0..count {
            let base = i * 3;
            self.points[i] = Point {
                beat: args[base].max(0.0),
                value: args[base + 1].clamp(0.0, 1.0),
                curve: args[base + 2].round().clamp(0.0, 3.0) as u8,
            };
        }
        self.count = count;
        self.quantum = 0.0;
        self.bank_origin = 0.0;
        self.bank_has_last = false;
        self.preset = 0;
        true
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_LENGTH_BEATS => self.length_beats = value.clamp(0.5, 1024.0),
            PARAM_MIN_OUT => self.min_out = value.clamp(-20_000.0, 20_000.0),
            PARAM_MAX_OUT => self.max_out = value.clamp(-20_000.0, 20_000.0),
            PARAM_TEMPO => self.tempo_bpm = value.clamp(40.0, 240.0),
            PARAM_SMOOTH_MS => {
                self.smooth_ms = value.clamp(0.0, 100.0);
                self.update_smoothing();
            }
            PARAM_LOOP => self.loop_enabled = value >= 0.5,
            PARAM_PRESET => {
                let p = value.round().clamp(0.0, 5.0) as u32;
                if p != self.preset {
                    self.preset = p;
                    if p > 0 {
                        self.load_preset(p);
                    }
                }
            }
            PARAM_PATTERN_SLOT => {
                self.requested_pattern = if value >= 0.5 { 1 } else { 0 };
            }
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_LENGTH_BEATS => self.length_beats,
            PARAM_MIN_OUT => self.min_out,
            PARAM_MAX_OUT => self.max_out,
            PARAM_TEMPO => self.tempo_bpm,
            PARAM_SMOOTH_MS => self.smooth_ms,
            PARAM_LOOP => f32::from(self.loop_enabled),
            PARAM_PRESET => self.preset as f32,
            PARAM_PATTERN_SLOT => self.requested_pattern as f32,
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        self.beat_phase = 0.0;
        self.bank_origin = 0.0;
        self.bank_has_last = false;
        self.deadline_state = 0;
        self.deadline_progress = 0.0;
        self.cur_val = self.eval_at(0.0);
        self.prev_trigger = 0.0;
    }

    fn eval_norm_range(&self, start: usize, count: usize, beat: f32) -> f32 {
        if count == 0 {
            return 0.0;
        }
        if count == 1 || beat < self.points[start].beat {
            return self.points[start].value;
        }
        let last = start + count - 1;
        if beat >= self.points[last].beat {
            return self.points[last].value;
        }
        for i in start..last {
            let a = self.points[i];
            let b = self.points[i + 1];
            if beat >= a.beat && beat < b.beat {
                let span = (b.beat - a.beat).max(1e-6);
                let t = ((beat - a.beat) / span).clamp(0.0, 1.0);
                let shaped = match a.curve {
                    1 => t * t,                   // exp ease-in
                    2 => t * t * (3.0 - 2.0 * t), // smoothstep S-curve
                    3 => 0.0,                     // step hold
                    _ => t,                       // linear
                };
                return a.value + (b.value - a.value) * shaped;
            }
        }
        self.points[last].value
    }

    fn eval_norm(&self, beat: f32) -> f32 {
        if self.quantum > 0.0 {
            let slot = self.active_pattern;
            self.eval_norm_range(slot * SLOT_CAPACITY, self.pattern_counts[slot], beat)
        } else {
            self.eval_norm_range(0, self.count, beat)
        }
    }

    #[inline]
    fn eval_at(&self, beat: f32) -> f32 {
        let norm = self.eval_norm(beat);
        self.min_out + (self.max_out - self.min_out) * norm
    }

    #[inline]
    fn active_length_beats(&self) -> f64 {
        if self.quantum > 0.0 {
            self.pattern_lengths[self.active_pattern].max(0.5)
        } else {
            (self.length_beats as f64).max(0.5)
        }
    }

    /// Advance A/B quantized bank switch on quantum boundaries and return the
    /// active-bank local beat position for `ppq`.
    fn advance_bank_beat(&mut self, ppq: f64) -> f64 {
        let q = self.quantum;
        if q > 0.0 {
            if self.requested_pattern != self.active_pattern {
                if !self.bank_has_last {
                    self.active_pattern = self.requested_pattern;
                    self.bank_origin = ppq;
                } else if ppq < self.bank_last_ppq {
                    // Transport rewound/looped backwards — honor pending bank switch cleanly.
                    self.active_pattern = self.requested_pattern;
                    self.bank_origin = ppq;
                } else {
                    let prev_q = (self.bank_last_ppq / q).floor();
                    let cur_q = (ppq / q).floor();
                    if cur_q > prev_q {
                        self.active_pattern = self.requested_pattern;
                        self.bank_origin = cur_q * q;
                    }
                }
            }
            self.bank_last_ppq = ppq;
            self.bank_has_last = true;
            let len = self.pattern_lengths[self.active_pattern].max(0.5);
            let rel = (ppq - self.bank_origin).max(0.0);
            return if self.loop_enabled {
                rel.rem_euclid(len)
            } else {
                rel.clamp(0.0, len)
            };
        }
        let len = (self.length_beats as f64).max(0.5);
        if self.loop_enabled {
            ppq.rem_euclid(len)
        } else {
            ppq.clamp(0.0, len)
        }
    }

    /// Step one sample of the optional bar-deadline arrival engine.
    /// Returns `true` if handled (with the output written to `self.cur_val`).
    fn step_deadline_sample(&mut self, ppq: f64, c: f32) -> bool {
        if self.deadline_state == 0 {
            return false;
        }
        if self.deadline_state == 1 {
            let bpb = self.deadline_beats_per_bar.max(0.25);
            let end_ppq = if self.deadline_mode == DEADLINE_MODE_RELATIVE_BARS {
                let next_bar = ((ppq / bpb).floor() + 1.0) * bpb;
                next_bar + self.deadline_value * bpb
            } else if self.deadline_mode == DEADLINE_MODE_ABSOLUTE_BAR {
                self.deadline_value * bpb
            } else {
                self.deadline_value
            };
            self.deadline_start_ppq = ppq;
            self.deadline_end_ppq = end_ppq;
            self.deadline_start_val = self.cur_val;
            self.deadline_end_val =
                self.min_out + (self.max_out - self.min_out) * self.deadline_target_norm;
            self.deadline_state = 2;
        }
        if self.deadline_state == 3 {
            self.deadline_progress = 1.0;
            self.cur_val = self.deadline_end_val;
            return true;
        }
        // State 2: running toward deadline_end_ppq
        let span = self.deadline_end_ppq - self.deadline_start_ppq;
        let reached = span <= 1e-9 || ppq >= self.deadline_end_ppq - 1e-9;
        if self.deadline_curve == EDGE_AT_START {
            self.cur_val = self.deadline_end_val;
            self.deadline_progress = if reached {
                self.deadline_state = 3;
                1.0
            } else {
                ((ppq - self.deadline_start_ppq) / span).clamp(0.0, 1.0) as f32
            };
            return true;
        }
        if self.deadline_curve == EDGE_AT_END {
            if reached {
                self.cur_val = self.deadline_end_val;
                self.deadline_progress = 1.0;
                self.deadline_state = 3;
            } else {
                self.cur_val = self.deadline_start_val;
                self.deadline_progress =
                    ((ppq - self.deadline_start_ppq) / span).clamp(0.0, 1.0) as f32;
            }
            return true;
        }
        if reached {
            self.cur_val = self.deadline_end_val;
            self.deadline_progress = 1.0;
            self.deadline_state = 3;
            return true;
        }
        let t = ((ppq - self.deadline_start_ppq) / span).clamp(0.0, 1.0) as f32;
        self.deadline_progress = t;
        let shaped = if self.deadline_curve == EDGE_GLIDE_EXP {
            t * t
        } else if self.deadline_curve == EDGE_GLIDE_SCURVE {
            t * t * (3.0 - 2.0 * t)
        } else {
            t
        };
        let target =
            self.deadline_start_val + (self.deadline_end_val - self.deadline_start_val) * shaped;
        let target = if target.is_finite() { target } else { 0.0 };
        self.cur_val += (target - self.cur_val) * c;
        if !self.cur_val.is_finite() {
            self.cur_val = 0.0;
        }
        true
    }

    pub fn process_control(&mut self, transport: TransportState, out: &mut [f32]) {
        let frames = out.len();
        let bpm = if transport.valid && transport.tempo_bpm > 1.0 {
            transport.tempo_bpm
        } else {
            self.tempo_bpm as f64
        };
        let beats_per_sample = if transport.valid && !transport.playing {
            0.0
        } else {
            (bpm / 60.0) / (self.sample_rate as f64)
        };
        let start_beat = if transport.valid {
            transport.ppq_position
        } else {
            self.beat_phase
        };
        let c = self.smooth_coeff;

        for (i, sample) in out.iter_mut().enumerate().take(frames) {
            let raw_b = start_beat + beats_per_sample * i as f64;
            if self.step_deadline_sample(raw_b, c) {
                let _ = self.advance_bank_beat(raw_b);
                *sample = self.cur_val;
            } else {
                let b = self.advance_bank_beat(raw_b);
                let target = self.eval_at(b as f32);
                self.cur_val += (target - self.cur_val) * c;
                *sample = self.cur_val;
            }
        }
        let end_b = start_beat + beats_per_sample * frames as f64;
        if self.quantum > 0.0 || self.deadline_state != 0 {
            self.beat_phase = end_b;
        } else {
            let len = self.active_length_beats();
            self.beat_phase = if self.loop_enabled {
                end_b.rem_euclid(len)
            } else {
                end_b.clamp(0.0, len)
            };
        }
    }

    /// Span-driven control output: evaluates `span.ppq_at_frame(i)` at every
    /// sample so piecewise tempo ramps and mid-block transport loop wraps are
    /// followed sample-accurately and independently of block partitioning.
    ///
    /// Falls back to the legacy free-running tempo when `span.valid == false`.
    pub fn process_control_with_span(&mut self, span: TransportSpan, out: &mut [f32]) {
        let frames = out.len();
        if frames == 0 {
            return;
        }
        let c = self.smooth_coeff;

        if span.valid && span.start_ppq.is_finite() && span.end_ppq.is_finite() {
            for (i, sample) in out.iter_mut().enumerate().take(frames) {
                let ppq = span.ppq_at_frame(i, frames);
                let raw_b = if ppq.is_finite() { ppq } else { span.start_ppq };
                if self.step_deadline_sample(raw_b, c) {
                    let _ = self.advance_bank_beat(raw_b);
                    *sample = self.cur_val;
                } else {
                    let b = self.advance_bank_beat(raw_b);
                    let target = self.eval_at(b as f32);
                    let target = if target.is_finite() { target } else { 0.0 };
                    self.cur_val += (target - self.cur_val) * c;
                    if !self.cur_val.is_finite() {
                        self.cur_val = 0.0;
                    }
                    *sample = self.cur_val;
                }
            }
            let end_ppq = if span.end_ppq.is_finite() {
                span.end_ppq
            } else {
                0.0
            };
            if self.quantum > 0.0 || self.deadline_state != 0 {
                self.beat_phase = end_ppq;
            } else {
                let len = self.active_length_beats();
                self.beat_phase = if self.loop_enabled {
                    end_ppq.rem_euclid(len)
                } else {
                    end_ppq.clamp(0.0, len)
                };
            }
            return;
        }

        let bpm = self.tempo_bpm as f64;
        let beats_per_sample = (bpm / 60.0) / (self.sample_rate as f64);
        let start_beat = self.beat_phase;
        for (i, sample) in out.iter_mut().enumerate().take(frames) {
            let raw_b = start_beat + beats_per_sample * i as f64;
            if self.step_deadline_sample(raw_b, c) {
                let _ = self.advance_bank_beat(raw_b);
                *sample = self.cur_val;
            } else {
                let b = self.advance_bank_beat(raw_b);
                let target = self.eval_at(b as f32);
                let target = if target.is_finite() { target } else { 0.0 };
                self.cur_val += (target - self.cur_val) * c;
                if !self.cur_val.is_finite() {
                    self.cur_val = 0.0;
                }
                *sample = self.cur_val;
            }
        }
        let end_b = start_beat + beats_per_sample * frames as f64;
        if self.quantum > 0.0 || self.deadline_state != 0 {
            self.beat_phase = end_b;
        } else {
            let len = self.active_length_beats();
            self.beat_phase = if self.loop_enabled {
                end_b.rem_euclid(len)
            } else {
                end_b.clamp(0.0, len)
            };
        }
    }

    /// Composable block processor supporting optional external `phase` scrub
    /// (`0..1`) and `trigger` reset CV inputs.
    pub fn process_control_ext(
        &mut self,
        span: TransportSpan,
        phase_in: Option<&[f32]>,
        trigger_in: Option<&[f32]>,
        out: &mut [f32],
    ) {
        if phase_in.is_none() && trigger_in.is_none() {
            self.process_control_with_span(span, out);
            return;
        }
        let frames = out.len();
        if frames == 0 {
            return;
        }
        let len = (self.length_beats as f64).max(0.5);
        let c = self.smooth_coeff;
        if let Some(ph) = phase_in {
            for (i, sample) in out.iter_mut().enumerate().take(frames) {
                let raw = ph.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0);
                let norm = if self.loop_enabled {
                    raw.rem_euclid(1.0)
                } else {
                    raw.clamp(0.0, 1.0)
                };
                let b = (f64::from(norm) * len) as f32;
                let target = self.eval_at(b);
                let target = if target.is_finite() { target } else { 0.0 };
                self.cur_val += (target - self.cur_val) * c;
                if !self.cur_val.is_finite() {
                    self.cur_val = 0.0;
                }
                *sample = self.cur_val;
            }
            if let Some(&last) = ph.get(frames - 1)
                && last.is_finite()
            {
                let norm = if self.loop_enabled {
                    last.rem_euclid(1.0)
                } else {
                    last.clamp(0.0, 1.0)
                };
                self.beat_phase = f64::from(norm) * len;
            }
            return;
        }

        // Trigger-resettable free/span playback
        let bpm = if span.valid && span.start_bpm.is_finite() && span.start_bpm > 1.0 {
            span.start_bpm
        } else {
            f64::from(self.tempo_bpm)
        };
        let beats_per_sample = (bpm / 60.0) / f64::from(self.sample_rate);
        let mut prev_t = self.prev_trigger;
        for (i, sample) in out.iter_mut().enumerate().take(frames) {
            if let Some(trig) = trigger_in
                && i < trig.len()
            {
                let t = if trig[i].is_finite() { trig[i] } else { 0.0 };
                if t > 0.5 && prev_t <= 0.5 {
                    self.beat_phase = 0.0;
                }
                prev_t = t;
            }
            let b = if self.loop_enabled {
                self.beat_phase.rem_euclid(len)
            } else {
                self.beat_phase.clamp(0.0, len)
            };
            let target = self.eval_at(b as f32);
            let target = if target.is_finite() { target } else { 0.0 };
            self.cur_val += (target - self.cur_val) * c;
            if !self.cur_val.is_finite() {
                self.cur_val = 0.0;
            }
            *sample = self.cur_val;
            self.beat_phase += beats_per_sample;
        }
        self.prev_trigger = prev_t;
        self.beat_phase = if self.loop_enabled {
            self.beat_phase.rem_euclid(len)
        } else {
            self.beat_phase.clamp(0.0, len)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use manifold_node::TempoMap;

    #[test]
    fn step_curve_transitions_on_exact_step_sample_for_interior_and_final_edges() {
        let sr = 48_000.0;
        let map = TempoMap::constant(120.0, 4, 4).unwrap();
        let mut lane = AutomationLane::new(sr as f32);
        assert!(lane.set_parameter(PARAM_SMOOTH_MS, 0.0));
        assert!(lane.set_parameter(PARAM_LOOP, 0.0));
        assert!(lane.set_parameter(PARAM_LENGTH_BEATS, 4.0));
        assert!(lane.set_parameter(PARAM_MIN_OUT, 0.0));
        assert!(lane.set_parameter(PARAM_MAX_OUT, 1.0));
        // Step lane: 0 at PPQ 0, 1 at PPQ 1 (sample 24_000), 0 at PPQ 2 (sample 48_000).
        assert!(lane.apply_command(
            CMD_SET_POINTS,
            &[
                0.0, 0.0, 3.0, //
                1.0, 1.0, 3.0, //
                2.0, 0.0, 3.0, //
            ]
        ));

        let total = 48_128usize;
        let mut out = vec![0.0f32; total];
        let mut pos = 0usize;
        while pos < total {
            let n = 128.min(total - pos);
            let span = map.span_for_block(pos as u64, n, sr, None);
            lane.process_control_with_span(span, &mut out[pos..pos + n]);
            pos += n;
        }

        // Interior step at beat 1.0 (sample 24_000): [step - 1, step, step + 1] == [0, 1, 1]
        assert_eq!(
            [out[23_999], out[24_000], out[24_001]],
            [0.0, 1.0, 1.0],
            "interior step must transition at the exact step sample"
        );
        // Final step at beat 2.0 (sample 48_000): [step - 1, step, step + 1] == [1, 0, 0]
        assert_eq!(
            [out[47_999], out[48_000], out[48_001]],
            [1.0, 0.0, 0.0],
            "final step must follow the same right-continuous rule as interior steps"
        );
    }

    #[test]
    fn apply_command_invalid_payload_preserves_existing_points() {
        let mut lane = AutomationLane::new(48_000.0);
        assert!(lane.apply_command(CMD_SET_POINTS, &[0.0, 0.2, 0.0, 2.0, 0.8, 0.0]));
        let saved_count = lane.count;
        let saved_points: Vec<Point> = lane.points[..lane.count].to_vec();
        let saved_preset = lane.preset;

        // Non-finite payload is rejected atomically.
        assert!(!lane.apply_command(CMD_SET_POINTS, &[0.0, f32::NAN, 0.0, 1.0, 0.5, 0.0]));
        assert_eq!(lane.count, saved_count);
        assert_eq!(&lane.points[..lane.count], &saved_points[..]);
        assert_eq!(lane.preset, saved_preset);

        // Malformed tuple length is rejected atomically.
        assert!(!lane.apply_command(CMD_SET_POINTS, &[0.0, 0.5]));
        assert_eq!(lane.count, saved_count);
        assert_eq!(&lane.points[..lane.count], &saved_points[..]);
        assert_eq!(lane.preset, saved_preset);

        // Oversized payload is rejected atomically rather than truncating.
        let oversized = vec![0.5f32; (MAX_POINTS + 1) * 3];
        assert!(!lane.apply_command(CMD_SET_POINTS, &oversized));
        assert_eq!(lane.count, saved_count);
        assert_eq!(&lane.points[..lane.count], &saved_points[..]);
        assert_eq!(lane.preset, saved_preset);

        // Unsorted beat timestamps are rejected atomically (no O(n^2) sort on audio thread).
        assert!(!lane.apply_command(CMD_SET_POINTS, &[2.0, 0.2, 0.0, 1.0, 0.8, 0.0]));
        assert_eq!(lane.count, saved_count);
        assert_eq!(&lane.points[..lane.count], &saved_points[..]);
        assert_eq!(lane.preset, saved_preset);
    }

    #[test]
    fn apply_command_accepts_more_than_the_old_256_point_cap() {
        let mut lane = AutomationLane::new(48_000.0);
        let mut args = Vec::with_capacity(300 * 3);
        for index in 0..300 {
            args.extend_from_slice(&[index as f32 * 0.01, index as f32 / 300.0, 0.0]);
        }
        assert!(lane.apply_command(CMD_SET_POINTS, &args));
        assert_eq!(lane.count, 300);
        assert_eq!(lane.points[299].beat, 299.0 * 0.01);
    }

    #[test]
    fn ab_bank_switches_quantized_on_exact_quantum_boundary_and_refreshes_inactive_slot() {
        let sr = 48_000.0;
        let map = TempoMap::constant(120.0, 4, 4).unwrap(); // 24_000 samples / beat
        let mut lane = AutomationLane::new(sr as f32);
        assert!(lane.set_parameter(PARAM_SMOOTH_MS, 0.0));
        assert!(lane.set_parameter(PARAM_MIN_OUT, 0.0));
        assert!(lane.set_parameter(PARAM_MAX_OUT, 1.0));

        // Quantum = 4.0 beats (1 bar), Bank A = constant 0.25, Bank B = constant 0.75
        let meta = [1.0, 4.0, 4.0, 4.0, 2.0];
        let data = [
            0.0, 0.25, 3.0, 4.0, 0.25, 3.0, // Bank A
            0.0, 0.75, 3.0, 4.0, 0.75, 3.0, // Bank B
        ];
        assert!(lane.receive_patterns(&meta, &data));
        assert!(lane.has_pattern_bank());
        assert_eq!(lane.active_pattern_slot(), 0);
        assert!(!lane.pattern_swap_pending());

        // Cannot overwrite active slot 0; CAN overwrite inactive slot 1.
        assert!(!lane.receive_patterns(&[2.0, 0.0, 4.0], &[0.0, 0.1, 3.0]));
        assert!(lane.receive_patterns(&[2.0, 1.0, 4.0], &[0.0, 0.85, 3.0, 4.0, 0.85, 3.0]));

        // Run first 2 beats (48_000 samples) on Bank A, then request Bank B mid-bar.
        let mut out = vec![0.0f32; 120_000]; // 5 beats
        let mut pos = 0usize;
        while pos < 48_000 {
            let n = 128.min(48_000 - pos);
            let span = map.span_for_block(pos as u64, n, sr, None);
            lane.process_control_with_span(span, &mut out[pos..pos + n]);
            pos += n;
        }
        assert!(lane.set_parameter(PARAM_PATTERN_SLOT, 1.0));
        assert_eq!(lane.active_pattern_slot(), 0);
        assert!(lane.pattern_swap_pending());

        while pos < out.len() {
            let n = 128.min(out.len() - pos);
            let span = map.span_for_block(pos as u64, n, sr, None);
            lane.process_control_with_span(span, &mut out[pos..pos + n]);
            pos += n;
        }
        assert_eq!(lane.active_pattern_slot(), 1);
        assert!(!lane.pattern_swap_pending());
        // Exact beat 4.0 is sample 96_000.
        assert!(
            (out[95_999] - 0.25).abs() < 1e-6,
            "pre-boundary stayed on Bank A"
        );
        assert!(
            (out[96_000] - 0.85).abs() < 1e-6,
            "exact Beat 1 flipped to refreshed Bank B"
        );
    }

    #[test]
    fn bar_deadline_mid_bar_glide_and_crisp_at_start_at_end_land_sample_accurately() {
        let sr = 48_000.0;
        let map = TempoMap::constant(120.0, 4, 4).unwrap(); // 24_000 samples / beat, 96_000 / bar
        let mut lane = AutomationLane::new(sr as f32);
        assert!(lane.set_parameter(PARAM_SMOOTH_MS, 0.0));
        assert!(lane.set_parameter(PARAM_MIN_OUT, 0.0));
        assert!(lane.set_parameter(PARAM_MAX_OUT, 1.0));
        assert!(lane.apply_command(CMD_SET_POINTS, &[0.0, 0.2, 3.0, 4.0, 0.2, 3.0]));

        // Advance to beat 1.5 (sample 36_000).
        let mut buf = vec![0.0f32; 96_512];
        let mut pos = 0usize;
        while pos < 36_000 {
            let n = 128.min(36_000 - pos);
            let span = map.span_for_block(pos as u64, n, sr, None);
            lane.process_control_with_span(span, &mut buf[pos..pos + n]);
            pos += n;
        }
        assert!((buf[35_999] - 0.2).abs() < 1e-6);

        // Arm relative nextBar (mode=0, +0 bars -> lands on beat 4.0 = sample 96_000), target=1.0, linear glide=0
        assert!(lane.apply_command(CMD_ARM_BAR_DEADLINE, &[0.0, 0.0, 1.0, 0.0, 4.0]));
        while pos < buf.len() {
            let n = 128.min(buf.len() - pos);
            let span = map.span_for_block(pos as u64, n, sr, None);
            lane.process_control_with_span(span, &mut buf[pos..pos + n]);
            pos += n;
        }
        // Midpoint between beat 1.5 (36_000) and beat 4.0 (96_000) is sample 66_000 -> 0.6
        assert!(
            (buf[66_000] - 0.6).abs() < 1e-4,
            "mid-ramp got {}",
            buf[66_000]
        );
        assert!((buf[95_999] - 1.0).abs() < 1e-3);
        assert_eq!(buf[96_000], 1.0, "must arrive exact on Beat 1");
        assert_eq!(buf[96_500], 1.0, "holds target after arrival");

        // Now test crisp atEnd step (curve=4) with smoothing ON (20ms) — must NOT smear before Beat 1!
        let mut step_lane = AutomationLane::new(sr as f32);
        assert!(step_lane.set_parameter(PARAM_SMOOTH_MS, 20.0));
        assert!(step_lane.apply_command(CMD_SET_POINTS, &[0.0, 0.0, 3.0, 4.0, 0.0, 3.0]));
        let mut out_end = vec![0.0f32; 96_256];
        let mut p = 0usize;
        while p < 24_000 {
            let n = 128.min(24_000 - p);
            let span = map.span_for_block(p as u64, n, sr, None);
            step_lane.process_control_with_span(span, &mut out_end[p..p + n]);
            p += n;
        }
        assert!(step_lane.apply_command(CMD_ARM_BAR_DEADLINE, &[1.0, 1.0, 1.0, 4.0, 4.0])); // abs bar 1 = beat 4.0
        while p < out_end.len() {
            let n = 128.min(out_end.len() - p);
            let span = map.span_for_block(p as u64, n, sr, None);
            step_lane.process_control_with_span(span, &mut out_end[p..p + n]);
            p += n;
        }
        assert_eq!(out_end[95_999], 0.0, "atEnd must hold pre-edge value");
        assert_eq!(
            out_end[96_000], 1.0,
            "atEnd must snap on exact Beat 1 sample"
        );

        // Cancel returns control to the lane cleanly.
        assert!(step_lane.apply_command(CMD_CANCEL_BAR_DEADLINE, &[]));
        assert!(!step_lane.deadline_active());
    }
}
