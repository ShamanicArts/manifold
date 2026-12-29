//! Multi-Segment Envelope & Host-Synced Custom Curve LFO (`manifold/mseg`).
//!
//! Up to 16 breakpoints `(time, value, curve)` with analytical curve shaping,
//! sustain hold, loop region, host-transport PPQ phase locking in LFO mode,
//! click-free output smoothing, and runtime breakpoint uploads via
//! `receive_resource(slot=0, MSEG_POINTS)`. Zero allocations in `process()`.

use manifold_node::TransportState;

pub const MAX_POINTS: usize = 16;
pub const DEFAULTS: [f32; 8] = [0.0, 1.0, 0.0, 4.0, 120.0, 0.0, 0.0, 1.5];

/// Beats per cycle for tempo-synced MSEG divisions:
/// 0: 4/1, 1: 2/1, 2: 1/1, 3: 1/2, 4: 1/4, 5: 1/8, 6: 1/8d, 7: 1/16, 8: 1/16t.
const DIVISION_BEATS: [f64; 9] = [16.0, 8.0, 4.0, 2.0, 1.0, 0.5, 0.75, 0.25, 1.0 / 6.0];

#[derive(Clone, Copy, Debug, Default)]
pub struct MsegPoint {
    pub time: f32,  // normalized 0..=1
    pub value: f32, // normalized 0..=1
    pub curve: f32, // -1..=1 (0 = linear, >0 = concave/exp, <0 = convex/log)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Idle,
    Running,
    Sustaining,
    Releasing,
}

pub struct Mseg {
    sample_rate: f64,
    mode: u8, // 0 = Envelope, 1 = Loop Envelope, 2 = Free/Host-Synced LFO
    rate_hz: f64,
    sync: bool,
    division: usize,
    tempo: f64,
    preset: u8,
    bipolar: bool,
    smooth_ms: f64,

    points: [MsegPoint; MAX_POINTS],
    point_count: usize,
    sustain_idx: usize,
    loop_start_idx: usize,
    loop_end_idx: usize,
    custom_points: bool,

    stage: Stage,
    phase: f64,
    release_start_val: f64,
    prev_gate: f32,
    smoothed: f64,
}

impl Mseg {
    pub fn new(sample_rate: f32, params: [f32; 8]) -> Self {
        let mut m = Self {
            sample_rate: (sample_rate as f64).max(8_000.0),
            mode: 0,
            rate_hz: 1.0,
            sync: false,
            division: 4,
            tempo: 120.0,
            preset: 0,
            bipolar: false,
            smooth_ms: 1.5,
            points: [MsegPoint::default(); MAX_POINTS],
            point_count: 0,
            sustain_idx: 2,
            loop_start_idx: 1,
            loop_end_idx: 2,
            custom_points: false,
            stage: Stage::Idle,
            phase: 0.0,
            release_start_val: 0.0,
            prev_gate: 0.0,
            smoothed: 0.0,
        };
        m.load_preset(0);
        for (id, &val) in params.iter().enumerate() {
            m.set_parameter(id as u32, val);
        }
        m
    }

    fn load_preset(&mut self, idx: u8) {
        self.custom_points = false;
        let pts: &[(f32, f32, f32)] = match idx {
            1 => &[
                // Trance Gate 8-step
                (0.0, 1.0, 0.0),
                (0.11, 1.0, 0.0),
                (0.125, 0.0, 0.0),
                (0.24, 0.0, 0.0),
                (0.25, 0.9, 0.0),
                (0.37, 0.1, 0.35),
                (0.5, 1.0, 0.0),
                (0.62, 0.0, 0.2),
                (0.75, 0.85, 0.0),
                (0.87, 0.15, 0.4),
                (1.0, 0.0, 0.0),
            ],
            2 => &[
                // Swell Rise
                (0.0, 0.0, 0.55),
                (0.7, 1.0, -0.3),
                (0.85, 0.85, 0.0),
                (1.0, 0.0, 0.45),
            ],
            3 => &[
                // Bounce Decay
                (0.0, 1.0, 0.55),
                (0.28, 0.15, -0.45),
                (0.45, 0.65, 0.5),
                (0.66, 0.1, -0.4),
                (0.8, 0.35, 0.45),
                (1.0, 0.0, 0.0),
            ],
            4 => &[
                // Wub Pump (sidechain / dubstep ramp)
                (0.0, 0.0, -0.5),
                (0.45, 1.0, 0.45),
                (0.95, 0.05, 0.0),
                (1.0, 0.0, 0.0),
            ],
            _ => &[
                // Pluck / ADSR
                (0.0, 0.0, -0.35),
                (0.06, 1.0, 0.45),
                (0.38, 0.55, 0.0),
                (0.72, 0.55, 0.4),
                (1.0, 0.0, 0.0),
            ],
        };
        self.point_count = pts.len().min(MAX_POINTS);
        for (i, &(t, v, c)) in pts.iter().take(MAX_POINTS).enumerate() {
            self.points[i] = MsegPoint {
                time: t,
                value: v,
                curve: c,
            };
        }
        self.sustain_idx = if self.point_count >= 4 {
            self.point_count - 2
        } else {
            self.point_count.saturating_sub(1)
        };
        self.loop_start_idx = 1.min(self.sustain_idx);
        self.loop_end_idx = self.sustain_idx;
    }

    pub fn set_custom_points(&mut self, meta: &[f32], data: &[f32]) -> bool {
        let count = (data.len() / 3).min(MAX_POINTS);
        if count < 2 {
            return false;
        }
        let mut prev_t = -1.0f32;
        for i in 0..count {
            let t = data[i * 3];
            let v = data[i * 3 + 1];
            let c = data[i * 3 + 2];
            if !t.is_finite() || !v.is_finite() || !c.is_finite() {
                return false;
            }
            let clamped_t = t.clamp(0.0, 1.0).max(prev_t.max(0.0));
            prev_t = clamped_t;
            self.points[i] = MsegPoint {
                time: clamped_t,
                value: v.clamp(0.0, 1.0),
                curve: c.clamp(-1.0, 1.0),
            };
        }
        self.point_count = count;
        self.sustain_idx = meta
            .first()
            .copied()
            .filter(|v| v.is_finite())
            .map(|v| (v.round() as usize).min(count - 1))
            .unwrap_or(count.saturating_sub(2));
        self.loop_start_idx = meta
            .get(1)
            .copied()
            .filter(|v| v.is_finite())
            .map(|v| (v.round() as usize).min(count - 1))
            .unwrap_or(0);
        self.loop_end_idx = meta
            .get(2)
            .copied()
            .filter(|v| v.is_finite())
            .map(|v| (v.round() as usize).clamp(self.loop_start_idx, count - 1))
            .unwrap_or(self.sustain_idx);
        self.custom_points = true;
        true
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.mode = value.round().clamp(0.0, 3.0) as u8,
            1 => self.rate_hz = (value as f64).clamp(0.05, 20.0),
            2 => self.sync = value >= 0.5,
            3 => self.division = value.round().clamp(0.0, 8.0) as usize,
            4 => self.tempo = (value as f64).clamp(20.0, 300.0),
            5 => {
                let p = value.round().clamp(0.0, 4.0) as u8;
                if p != self.preset || !self.custom_points {
                    self.preset = p;
                    if !self.custom_points {
                        self.load_preset(p);
                    }
                }
            }
            6 => self.bipolar = value >= 0.5,
            7 => self.smooth_ms = (value as f64).clamp(0.0, 50.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(f32::from(self.mode)),
            1 => Some(self.rate_hz as f32),
            2 => Some(if self.sync { 1.0 } else { 0.0 }),
            3 => Some(self.division as f32),
            4 => Some(self.tempo as f32),
            5 => Some(f32::from(self.preset)),
            6 => Some(if self.bipolar { 1.0 } else { 0.0 }),
            7 => Some(self.smooth_ms as f32),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        self.stage = Stage::Idle;
        self.phase = 0.0;
        self.release_start_val = 0.0;
        self.prev_gate = 0.0;
        self.smoothed = 0.0;
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if (self.sample_rate - previous.sample_rate).abs() > 1.0 {
            return false;
        }
        self.points = previous.points;
        self.point_count = previous.point_count;
        self.sustain_idx = previous.sustain_idx;
        self.loop_start_idx = previous.loop_start_idx;
        self.loop_end_idx = previous.loop_end_idx;
        self.custom_points = previous.custom_points;
        self.stage = previous.stage;
        self.phase = previous.phase;
        self.release_start_val = previous.release_start_val;
        self.prev_gate = previous.prev_gate;
        self.smoothed = previous.smoothed;
        true
    }

    pub fn apply_host_transport(&mut self, transport: TransportState) {
        if !self.sync || !transport.valid {
            return;
        }
        if transport.tempo_bpm.is_finite() && transport.tempo_bpm > 0.0 {
            self.tempo = transport.tempo_bpm.clamp(20.0, 300.0);
        }
        if self.mode == 2 && transport.playing && transport.ppq_position.is_finite() {
            let beats = DIVISION_BEATS[self.division];
            self.phase = (transport.ppq_position / beats).rem_euclid(1.0);
        }
    }

    #[inline]
    fn effective_rate(&self) -> f64 {
        if self.sync {
            (self.tempo / 60.0) / DIVISION_BEATS[self.division]
        } else {
            self.rate_hz
        }
    }

    #[inline]
    fn find_segment(&self, t: f32) -> usize {
        let last = self.point_count.saturating_sub(1);
        for i in 0..last {
            if t <= self.points[i + 1].time {
                return i;
            }
        }
        last.saturating_sub(1)
    }

    #[inline]
    fn eval_curve_at_seg(&self, t: f32, seg: usize) -> f64 {
        let a = self.points[seg];
        let b = self.points[seg + 1];
        let span = (b.time - a.time) as f64;
        if span <= 1e-6 {
            return b.value as f64;
        }
        let u = ((t - a.time) as f64 / span).clamp(0.0, 1.0);
        let shaped = shape_segment(u, a.curve as f64);
        a.value as f64 + (b.value as f64 - a.value as f64) * shaped
    }

    #[inline]
    fn eval_curve(&self, phase: f64) -> f64 {
        if self.point_count == 0 {
            return 0.0;
        }
        let t = phase.clamp(0.0, 1.0) as f32;
        if t <= self.points[0].time {
            return self.points[0].value as f64;
        }
        let last = self.point_count - 1;
        if t >= self.points[last].time {
            return self.points[last].value as f64;
        }
        let seg = self.find_segment(t);
        self.eval_curve_at_seg(t, seg)
    }

    pub fn meter_band(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.phase as f32),
            1 => Some(if self.bipolar {
                (self.smoothed * 2.0 - 1.0) as f32
            } else {
                self.smoothed as f32
            }),
            _ => None,
        }
    }

    pub fn process_block(&mut self, gate: Option<&[f32]>, out: &mut [f32]) {
        self.process_block_with_phase(gate, None, out);
    }

    pub fn process_block_with_phase(
        &mut self,
        gate: Option<&[f32]>,
        phase_cv: Option<&[f32]>,
        out: &mut [f32],
    ) {
        if out.is_empty() {
            return;
        }
        let inc = self.effective_rate() / self.sample_rate;
        let smooth_coeff = if self.smooth_ms <= 0.05 {
            1.0
        } else {
            1.0 - (-1.0 / (self.smooth_ms * 0.001 * self.sample_rate)).exp()
        };
        let sustain_t =
            self.points[self.sustain_idx.min(self.point_count.saturating_sub(1))].time as f64;
        let sustain_val = self.eval_curve(sustain_t);
        let loop_start_t =
            self.points[self.loop_start_idx.min(self.point_count.saturating_sub(1))].time as f64;
        let loop_end_t =
            self.points[self.loop_end_idx.min(self.point_count.saturating_sub(1))].time as f64;

        // Check whether gate stays constant across the entire block (true for >99% of blocks).
        // Written with plain index loops (no Range slice expressions) so `manifold-blood`
        // lowers `Mseg` directly into the Blood DSP subset.
        let n = out.len();
        let gate_steady = match gate {
            None => self.prev_gate <= 0.5,
            Some(buf) => {
                let want_high = self.prev_gate > 0.5;
                let mut steady = true;
                let mut k = 0usize;
                while k < n {
                    if (buf[k] > 0.5) != want_high {
                        steady = false;
                        break;
                    }
                    k += 1;
                }
                steady
            }
        };

        if gate_steady {
            if let Some(buf) = gate {
                self.prev_gate = buf[n - 1];
            }
            if self.mode < 2 {
                if self.stage == Stage::Idle && self.smoothed.abs() <= 1e-7 {
                    self.smoothed = 0.0;
                    let v = if self.bipolar { -1.0f32 } else { 0.0f32 };
                    let mut k = 0usize;
                    while k < n {
                        out[k] = v;
                        k += 1;
                    }
                    return;
                }
                if self.stage == Stage::Sustaining && (self.smoothed - sustain_val).abs() <= 1e-7 {
                    self.smoothed = sustain_val;
                    let v = if self.bipolar {
                        (sustain_val * 2.0 - 1.0) as f32
                    } else {
                        sustain_val as f32
                    };
                    let mut k = 0usize;
                    while k < n {
                        out[k] = v;
                        k += 1;
                    }
                    return;
                }
            }
            // Fast 8-sample piecewise-chord evaluation for steady looping LFOs (mode 2)
            // when phase stays inside one monotonic interval without wrapping.
            if self.mode == 2
                && self.point_count >= 2
                && inc >= 0.0
                && self.phase >= 0.0
                && self.phase + inc * (n as f64) < 1.0
            {
                let mut i = 0usize;
                let last_pt = self.point_count - 1;
                let first_t = self.points[0].time as f64;
                let last_t = self.points[last_pt].time as f64;
                while i < n {
                    let rem = n - i;
                    let p0 = self.phase;
                    if p0 >= first_t && p0 < last_t {
                        let seg = self.find_segment(p0 as f32);
                        let seg_end = self.points[seg + 1].time as f64;
                        let max_in_seg = if inc > 1e-12 {
                            (((seg_end - p0) / inc).floor() as usize).max(1)
                        } else {
                            rem
                        };
                        let chunk = rem.min(max_in_seg).min(8);
                        if chunk >= 2 && p0 + inc * (chunk as f64) <= seg_end {
                            let v0 = self.eval_curve_at_seg(p0 as f32, seg);
                            let p_end = p0 + inc * (chunk as f64);
                            let v1 = self.eval_curve_at_seg(p_end as f32, seg);
                            let dv = (v1 - v0) / (chunk as f64);
                            let mut raw = v0;
                            if smooth_coeff >= 1.0 {
                                if self.bipolar {
                                    let mut k = 0usize;
                                    while k < chunk {
                                        out[i + k] = (raw * 2.0 - 1.0) as f32;
                                        raw += dv;
                                        k += 1;
                                    }
                                } else {
                                    let mut k = 0usize;
                                    while k < chunk {
                                        out[i + k] = raw as f32;
                                        raw += dv;
                                        k += 1;
                                    }
                                }
                                self.smoothed = v0 + dv * ((chunk - 1) as f64);
                            } else {
                                let mut k = 0usize;
                                while k < chunk {
                                    self.smoothed += smooth_coeff * (raw - self.smoothed);
                                    out[i + k] = if self.bipolar {
                                        (self.smoothed * 2.0 - 1.0) as f32
                                    } else {
                                        self.smoothed as f32
                                    };
                                    raw += dv;
                                    k += 1;
                                }
                            }
                            self.phase = p_end;
                            i += chunk;
                            continue;
                        }
                    }
                    let raw = self.eval_curve(p0);
                    self.phase += inc;
                    if self.phase >= 1.0 {
                        self.phase -= self.phase.floor();
                    }
                    self.smoothed += smooth_coeff * (raw - self.smoothed);
                    out[i] = if self.bipolar {
                        (self.smoothed * 2.0 - 1.0) as f32
                    } else {
                        self.smoothed as f32
                    };
                    i += 1;
                }
                return;
            }
        }

        for (i, sample) in out.iter_mut().enumerate() {
            let g = gate.map_or(0.0, |b| b[i]);
            let rising = g > 0.5 && self.prev_gate <= 0.5;
            let falling = g <= 0.5 && self.prev_gate > 0.5;
            self.prev_gate = g;

            let raw = match self.mode {
                3 => {
                    // CV-indexed Lookup Curve mode (e.g. multi-lane macro performance choreography)
                    let p = phase_cv.map_or(0.0, |b| f64::from(b[i].clamp(0.0, 1.0)));
                    self.phase = p;
                    self.eval_curve(p)
                }
                2 => {
                    // Free / Host-synced looping curve LFO
                    if rising {
                        self.phase = 0.0;
                    }
                    let v = self.eval_curve(self.phase);
                    self.phase += inc;
                    if self.phase >= 1.0 {
                        self.phase -= self.phase.floor();
                    }
                    v
                }
                _ => {
                    // Envelope (0 = sustain hold, 1 = sustain loop)
                    if rising {
                        self.stage = Stage::Running;
                        self.phase = 0.0;
                    } else if falling && matches!(self.stage, Stage::Running | Stage::Sustaining) {
                        self.release_start_val = self.eval_curve(self.phase);
                        self.phase = sustain_t;
                        self.stage = Stage::Releasing;
                    }
                    match self.stage {
                        Stage::Idle => 0.0,
                        Stage::Running => {
                            let v = self.eval_curve(self.phase);
                            self.phase += inc;
                            if self.mode == 1 && loop_end_t > loop_start_t + 1e-4 {
                                if self.phase >= loop_end_t {
                                    let loop_len = loop_end_t - loop_start_t;
                                    self.phase =
                                        loop_start_t + (self.phase - loop_end_t) % loop_len;
                                }
                            } else if self.phase >= sustain_t {
                                self.phase = sustain_t;
                                self.stage = Stage::Sustaining;
                            }
                            v
                        }
                        Stage::Sustaining => sustain_val,
                        Stage::Releasing => {
                            let v = if 1.0 - sustain_t > 1e-5 {
                                let base = self.eval_curve(self.phase);
                                if sustain_val > 1e-4 {
                                    (base / sustain_val) * self.release_start_val
                                } else {
                                    base
                                }
                            } else {
                                0.0
                            };
                            self.phase += inc;
                            if self.phase >= 1.0 {
                                self.phase = 1.0;
                                self.stage = Stage::Idle;
                            }
                            v.clamp(0.0, 1.0)
                        }
                    }
                }
            };

            self.smoothed += smooth_coeff * (raw - self.smoothed);
            *sample = if self.bipolar {
                (self.smoothed * 2.0 - 1.0) as f32
            } else {
                self.smoothed as f32
            };
        }
    }
}

#[inline]
fn shape_segment(u: f64, curve: f64) -> f64 {
    if curve.abs() < 1e-4 {
        u
    } else if curve > 0.0 {
        let exp = (1.0 + curve * 4.0) as f32;
        manifold_node::dsp_math::fast_powf_unit(u as f32, exp) as f64
    } else {
        let exp = (1.0 + (-curve) * 4.0) as f32;
        1.0 - manifold_node::dsp_math::fast_powf_unit((1.0 - u) as f32, exp) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mseg_envelope_attacks_sustains_and_releases_cleanly() {
        let mut m = Mseg::new(8_000.0, DEFAULTS);
        assert!(m.set_parameter(7, 0.0)); // zero smoothing for exact check
        let mut gate = vec![1.0f32; 6_400]; // 800ms held
        gate.extend(vec![0.0f32; 4_000]); // 500ms release
        let mut out = vec![0.0f32; gate.len()];
        m.process_block(Some(&gate), &mut out);

        // Peak at ~60ms (t=0.06 => sample 480 at 8 kHz), sustain at ~0.55 while held, decays to 0
        assert!(out[480] > 0.9, "expected peak near 60ms, got {}", out[480]);
        assert!(
            (out[6_000] - 0.55).abs() < 0.05,
            "expected sustain hold at 0.55, got {}",
            out[6_000]
        );
        assert!(
            out[10_399] < 0.01,
            "expected release to settle at 0, got {}",
            out[10_399]
        );
    }

    #[test]
    fn mseg_custom_points_and_host_transport_ppq_lock_in_lfo_mode() {
        let mut m = Mseg::new(48_000.0, DEFAULTS);
        assert!(m.set_parameter(0, 2.0)); // LFO mode
        assert!(m.set_parameter(2, 1.0)); // host sync on
        assert!(m.set_parameter(3, 4.0)); // 1/4 note = 1 beat
        assert!(m.set_parameter(7, 0.0)); // zero smoothing
        // Linear triangle: 0 -> 1 at 0.5 -> 0 at 1.0
        assert!(m.set_custom_points(
            &[1.0, 0.0, 2.0],
            &[0.0, 0.0, 0.0, 0.5, 1.0, 0.0, 1.0, 0.0, 0.0]
        ));

        m.apply_host_transport(TransportState {
            valid: true,
            playing: true,
            tempo_bpm: 120.0,
            ppq_position: 5.5, // phase = 0.5 => exact peak 1.0
            bar_start_ppq: 4.0,
            time_sig_num: 4,
            time_sig_den: 4,
        });
        let mut out = [0.0f32; 1];
        m.process_block(None, &mut out);
        assert!(
            (out[0] - 1.0).abs() < 1e-4,
            "expected 1.0 at ppq 5.5, got {}",
            out[0]
        );
    }
}
