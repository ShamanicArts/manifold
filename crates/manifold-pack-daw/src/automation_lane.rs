//! Host-PPQ synced breakpoint automation lane outputting smooth `SignalKind::Control`.
//!
//! Runtime editing via `apply_command(opcode = 1, args)`:
//! `args` is a packed slice of 3-float tuples `[beat, norm_value_0_to_1, curve_kind, ...]`
//! (up to 4096 points, where `curve_kind`: `0=linear, 1=exp, 2=S-curve, 3=step`).
//! Built-in presets (`preset = 1..5`) work immediately with zero setup.

use manifold_node::{TransportSpan, TransportState};

pub const PARAM_LENGTH_BEATS: u32 = 0;
pub const PARAM_MIN_OUT: u32 = 1;
pub const PARAM_MAX_OUT: u32 = 2;
pub const PARAM_TEMPO: u32 = 3;
pub const PARAM_SMOOTH_MS: u32 = 4;
pub const PARAM_LOOP: u32 = 5;
pub const PARAM_PRESET: u32 = 6; // 0=Custom, 1=Rise, 2=Fall, 3=FilterPump, 4=SidechainDuck, 5=Staircase

pub const CMD_SET_POINTS: u32 = 1;
const MAX_POINTS: usize = 4096;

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

    pub fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        if opcode != CMD_SET_POINTS || !args.len().is_multiple_of(3) || args.is_empty() {
            return false;
        }
        let count = args.len() / 3;
        if count > MAX_POINTS {
            return false;
        }
        // Validate the complete incoming payload (including non-decreasing beat
        // order so the audio thread stays strictly O(n) with zero O(n^2) sort)
        // before touching the live lane.
        let mut prev_beat = 0.0_f32;
        // Plain indexed loop stays directly lowerable by the Blood DSP lowerer.
        #[allow(clippy::needless_range_loop)]
        for i in 0..count {
            let base = i * 3;
            let raw_beat = args[base];
            let raw_value = args[base + 1];
            let raw_curve = args[base + 2];
            if !raw_beat.is_finite() || !raw_value.is_finite() || !raw_curve.is_finite() {
                return false;
            }
            let beat = raw_beat.max(0.0);
            if beat < prev_beat {
                return false;
            }
            prev_beat = beat;
        }
        // Plain indexed loop stays directly lowerable by the Blood DSP lowerer.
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
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        self.beat_phase = 0.0;
        self.cur_val = self.eval_at(0.0);
        self.prev_trigger = 0.0;
    }

    fn eval_norm(&self, beat: f32) -> f32 {
        if self.count == 0 {
            return 0.0;
        }
        if self.count == 1 || beat < self.points[0].beat {
            return self.points[0].value;
        }
        let last = self.count - 1;
        if beat >= self.points[last].beat {
            return self.points[last].value;
        }
        for i in 0..last {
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

    #[inline]
    fn eval_at(&self, beat: f32) -> f32 {
        let norm = self.eval_norm(beat);
        self.min_out + (self.max_out - self.min_out) * norm
    }

    pub fn process_control(&mut self, transport: TransportState, out: &mut [f32]) {
        let frames = out.len();
        let len = (self.length_beats as f64).max(0.5);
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
            if self.loop_enabled {
                transport.ppq_position.rem_euclid(len)
            } else {
                transport.ppq_position.clamp(0.0, len)
            }
        } else {
            self.beat_phase
        };
        let c = self.smooth_coeff;

        for (i, sample) in out.iter_mut().enumerate().take(frames) {
            let raw_b = start_beat + beats_per_sample * i as f64;
            let b = if self.loop_enabled {
                raw_b.rem_euclid(len)
            } else {
                raw_b.clamp(0.0, len)
            };
            let target = self.eval_at(b as f32);
            self.cur_val += (target - self.cur_val) * c;
            *sample = self.cur_val;
        }
        let end_b = start_beat + beats_per_sample * frames as f64;
        self.beat_phase = if self.loop_enabled {
            end_b.rem_euclid(len)
        } else {
            end_b.clamp(0.0, len)
        };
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
        let len = (self.length_beats as f64).max(0.5);
        let c = self.smooth_coeff;

        if span.valid && span.start_ppq.is_finite() && span.end_ppq.is_finite() {
            for (i, sample) in out.iter_mut().enumerate().take(frames) {
                let ppq = span.ppq_at_frame(i, frames);
                let raw_b = if ppq.is_finite() { ppq } else { span.start_ppq };
                let b = if self.loop_enabled {
                    raw_b.rem_euclid(len)
                } else {
                    raw_b.clamp(0.0, len)
                };
                let target = self.eval_at(b as f32);
                let target = if target.is_finite() { target } else { 0.0 };
                self.cur_val += (target - self.cur_val) * c;
                if !self.cur_val.is_finite() {
                    self.cur_val = 0.0;
                }
                *sample = self.cur_val;
            }
            let end_ppq = if span.end_ppq.is_finite() {
                span.end_ppq
            } else {
                0.0
            };
            self.beat_phase = if self.loop_enabled {
                end_ppq.rem_euclid(len)
            } else {
                end_ppq.clamp(0.0, len)
            };
            return;
        }

        let bpm = self.tempo_bpm as f64;
        let beats_per_sample = (bpm / 60.0) / (self.sample_rate as f64);
        let start_beat = self.beat_phase;
        for (i, sample) in out.iter_mut().enumerate().take(frames) {
            let raw_b = start_beat + beats_per_sample * i as f64;
            let b = if self.loop_enabled {
                raw_b.rem_euclid(len)
            } else {
                raw_b.clamp(0.0, len)
            };
            let target = self.eval_at(b as f32);
            let target = if target.is_finite() { target } else { 0.0 };
            self.cur_val += (target - self.cur_val) * c;
            if !self.cur_val.is_finite() {
                self.cur_val = 0.0;
            }
            *sample = self.cur_val;
        }
        let end_b = start_beat + beats_per_sample * frames as f64;
        self.beat_phase = if self.loop_enabled {
            end_b.rem_euclid(len)
        } else {
            end_b.clamp(0.0, len)
        };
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
}
