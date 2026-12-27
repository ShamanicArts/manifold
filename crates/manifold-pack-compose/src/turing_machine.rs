//! West-Coast Turing Machine probabilistic 16-bit shift-register melody loop (`manifold/turing-machine`).
//!
//! Rotates a 16-bit shift register on every clock step. At `lock = 1.0` the loop
//! repeats identically forever; at `lock = 0.0` bits mutate freely; values in between
//! evolve melodies organically. Quantizes register values into any musical scale and
//! emits MIDI notes + 1V/oct Pitch CV + Gate CV.

use manifold_node::{EventKind, TransportSpan, TransportState};

use crate::scales::{
    degree_to_midi_with_mask, division_beats, midi_to_cv_1voct, scale_degrees_or_mask,
};

pub const PARAM_PLAY: u32 = 0;
pub const PARAM_LOCK: u32 = 1; // 0=random .. 1=locked loop
pub const PARAM_LENGTH: u32 = 2; // 2..16 steps
pub const PARAM_ROOT: u32 = 3; // 0..11
pub const PARAM_SCALE: u32 = 4; // 0..7
pub const PARAM_BASE_OCTAVE: u32 = 5; // 2..6
pub const PARAM_RANGE_OCT: u32 = 6; // 1..3
pub const PARAM_DIVISION: u32 = 7; // 0..5
pub const PARAM_TEMPO: u32 = 8; // 40..240 BPM
pub const PARAM_GATE: u32 = 9; // 0.1..0.95
pub const PARAM_PITCH_TAP: u32 = 10; // 0=fixed byte, 1=active width, 2=endpoints
pub const PARAM_CLOCK_SOURCE: u32 = 11; // 0=Auto, 1=Internal, 2=External
pub const PARAM_SCALE_MASK: u32 = 12; // 0=use named scale, 1..4095=12-bit custom scale mask

const INITIAL_REG: u16 = 0b1011_0100_1101_0010;
const INITIAL_RNG: u32 = 0xFACE_B00C;

#[derive(Clone, Copy)]
enum PitchTap {
    FixedByte,
    ActiveWidth,
    Endpoints,
}

// Keep the velocity tap and the mutation process independent of pitch scaling.
fn pitch_degree(tap: PitchTap, register: u16, length: usize, count: usize) -> usize {
    let width = match tap {
        PitchTap::FixedByte => 8,
        PitchTap::ActiveWidth | PitchTap::Endpoints => length.min(8),
    };
    let states = 1usize << width;
    let value = register as usize & (states - 1);
    match tap {
        PitchTap::FixedByte | PitchTap::ActiveWidth => value * count / states,
        // Round to nearest so both extremes are reachable even with two bits.
        PitchTap::Endpoints => (value * (count - 1) + (states - 1) / 2) / (states - 1),
    }
}

pub struct TuringMachine {
    sample_rate: f32,
    play: bool,
    lock: f32,
    length: usize,
    pitch_tap: PitchTap,
    root: u8,
    scale: u32,
    base_octave: u8,
    range_oct: u8,
    division: u32,
    tempo_bpm: f32,
    gate: f32,

    reg: u16,
    beat_phase: f64,
    last_step: i64,
    sounding_note: Option<u8>,
    gate_rem: f64,
    cur_pitch_cv: f32,
    queue: [EventKind; 16],
    q_offsets: [usize; 16],
    q_len: usize,
    span_last_ppq: f64,
    span_has_last: bool,
    rng: u32,
    clock_source: u8,
    scale_mask: u16,
    prev_trigger: f32,
    prev_reset: f32,
    ext_phase_beats: f64,
    step_counter: usize,
    cur_step_norm: f32,
}

impl TuringMachine {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate: sample_rate.max(8_000.0),
            play: true,
            lock: 0.85,
            length: 8,
            pitch_tap: PitchTap::FixedByte,
            root: 0,
            scale: 5, // Pentatonic Minor
            base_octave: 3,
            range_oct: 2,
            division: 3,
            tempo_bpm: 120.0,
            gate: 0.55,
            reg: INITIAL_REG,
            beat_phase: 0.0,
            last_step: -1,
            sounding_note: None,
            gate_rem: 0.0,
            cur_pitch_cv: 0.0,
            queue: [EventKind::AllNotesOff; 16],
            q_offsets: [0; 16],
            q_len: 0,
            span_last_ppq: 0.0,
            span_has_last: false,
            rng: INITIAL_RNG,
            clock_source: 0,
            scale_mask: 0,
            prev_trigger: 0.0,
            prev_reset: 0.0,
            ext_phase_beats: 0.0,
            step_counter: 0,
            cur_step_norm: 0.0,
        }
    }

    #[inline]
    fn rand01(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x as f32 / u32::MAX as f32
    }

    fn advance_register(&mut self) -> (u8, u8) {
        self.advance_register_with_select(None)
    }

    fn advance_register_with_select(&mut self, select: Option<f32>) -> (u8, u8) {
        let len = self.length.clamp(2, 16);
        let mut lsb = (self.reg >> (len - 1)) & 1;
        let flip_prob = (1.0 - self.lock) * 0.5;
        if flip_prob > 1e-4 && self.rand01() < flip_prob {
            lsb ^= 1;
        }
        let mask = if len == 16 { 0xFFFF } else { (1u16 << len) - 1 };
        self.reg = ((self.reg << 1) | lsb) & mask;

        let active_reg = if let Some(sel) = select {
            if sel.is_finite() {
                let shift = (sel.clamp(0.0, 0.999_999) * len as f32).floor() as u32;
                let s = shift % (len as u32);
                ((self.reg >> s) | (self.reg << ((len as u32 - s) % (len as u32)))) & mask
            } else {
                self.reg
            }
        } else {
            self.reg
        };

        let mut scale_buf = [0u8; 12];
        let scale_len = scale_degrees_or_mask(self.scale, self.scale_mask, &mut scale_buf);
        let deg_count = (scale_len * self.range_oct as usize).max(1);
        let deg = pitch_degree(self.pitch_tap, active_reg, len, deg_count);
        let note = degree_to_midi_with_mask(
            self.root,
            self.scale,
            self.scale_mask,
            self.base_octave,
            deg as i32,
        );
        let vel = 76 + ((active_reg >> 3) & 0x1F) as u8;

        (note, vel)
    }

    #[inline]
    fn push_at(&mut self, offset: usize, ev: EventKind) {
        if self.q_len < self.queue.len() {
            self.queue[self.q_len] = ev;
            self.q_offsets[self.q_len] = offset;
            self.q_len += 1;
        }
    }

    #[inline]
    fn push(&mut self, ev: EventKind) {
        self.push_at(0, ev);
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_PLAY => self.play = value >= 0.5,
            PARAM_LOCK => self.lock = value.clamp(0.0, 1.0),
            PARAM_LENGTH => self.length = value.round().clamp(2.0, 16.0) as usize,
            PARAM_ROOT => self.root = value.round().clamp(0.0, 11.0) as u8,
            PARAM_SCALE => self.scale = value.round().clamp(0.0, 7.0) as u32,
            PARAM_BASE_OCTAVE => self.base_octave = value.round().clamp(2.0, 6.0) as u8,
            PARAM_RANGE_OCT => self.range_oct = value.round().clamp(1.0, 3.0) as u8,
            PARAM_DIVISION => self.division = value.round().clamp(0.0, 5.0) as u32,
            PARAM_TEMPO => self.tempo_bpm = value.clamp(40.0, 240.0),
            PARAM_GATE => self.gate = value.clamp(0.1, 0.95),
            PARAM_PITCH_TAP => {
                self.pitch_tap = match value.round().clamp(0.0, 2.0) as u8 {
                    0 => PitchTap::FixedByte,
                    1 => PitchTap::ActiveWidth,
                    _ => PitchTap::Endpoints,
                }
            }
            PARAM_CLOCK_SOURCE => self.clock_source = value.round().clamp(0.0, 2.0) as u8,
            PARAM_SCALE_MASK => self.scale_mask = value.round().clamp(0.0, 4095.0) as u16,
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_PLAY => f32::from(self.play),
            PARAM_LOCK => self.lock,
            PARAM_LENGTH => self.length as f32,
            PARAM_ROOT => self.root as f32,
            PARAM_SCALE => self.scale as f32,
            PARAM_BASE_OCTAVE => self.base_octave as f32,
            PARAM_RANGE_OCT => self.range_oct as f32,
            PARAM_DIVISION => self.division as f32,
            PARAM_TEMPO => self.tempo_bpm,
            PARAM_GATE => self.gate,
            PARAM_PITCH_TAP => self.pitch_tap as u8 as f32,
            PARAM_CLOCK_SOURCE => f32::from(self.clock_source),
            PARAM_SCALE_MASK => f32::from(self.scale_mask),
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        self.reg = INITIAL_REG;
        self.beat_phase = 0.0;
        self.last_step = -1;
        self.sounding_note = None;
        self.gate_rem = 0.0;
        self.cur_pitch_cv = 0.0;
        self.queue = [EventKind::AllNotesOff; 16];
        self.q_offsets = [0; 16];
        self.q_len = 0;
        self.span_last_ppq = 0.0;
        self.span_has_last = false;
        self.rng = INITIAL_RNG;
        self.prev_trigger = 0.0;
        self.prev_reset = 0.0;
        self.ext_phase_beats = 0.0;
        self.step_counter = 0;
        self.cur_step_norm = 0.0;
    }

    pub fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        let n = self.q_len.min(out.len());
        for (dst, &ev) in out.iter_mut().zip(&self.queue[..n]) {
            *dst = (0, ev);
        }
        if n < self.q_len {
            self.queue.copy_within(n..self.q_len, 0);
            self.q_offsets.copy_within(n..self.q_len, 0);
            self.q_len -= n;
        } else {
            self.q_len = 0;
        }
        n
    }

    /// Drain queued MIDI events as `(sample_offset, event)` pairs.
    pub fn drain_midi_output_with_offsets(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        let n = self.q_len.min(out.len());
        for (dst, (&ev, &offset)) in out
            .iter_mut()
            .zip(self.queue[..n].iter().zip(&self.q_offsets[..n]))
        {
            *dst = (offset, ev);
        }
        if n < self.q_len {
            self.queue.copy_within(n..self.q_len, 0);
            self.q_offsets.copy_within(n..self.q_len, 0);
            self.q_len -= n;
        } else {
            self.q_len = 0;
        }
        n
    }

    #[inline]
    fn span_is_playing(span: TransportSpan) -> bool {
        span.valid
            && span.start_ppq.is_finite()
            && span.end_ppq.is_finite()
            && (span.end_ppq > span.start_ppq || span.loop_wrap_sample >= 0)
    }

    /// Span-driven block processing with sample-accurate in-block MIDI offsets
    /// and per-sample pitch/gate CV across tempo ramps and loop wraps.
    pub fn process_block_with_span(
        &mut self,
        frames: usize,
        span: TransportSpan,
        mut pitch_cv: Option<&mut [f32]>,
        mut gate_cv: Option<&mut [f32]>,
    ) {
        if !span.valid {
            self.process_block(frames, TransportState::inactive(), pitch_cv, gate_cv);
            return;
        }
        if frames == 0 {
            return;
        }
        if !self.play {
            if let Some(n) = self.sounding_note.take() {
                self.push_at(
                    0,
                    EventKind::NoteOff {
                        channel: 0,
                        note: n,
                    },
                );
            }
            if let Some(p) = pitch_cv.as_deref_mut() {
                {
                    let n = frames.min(p.len());
                    p[..n].fill(self.cur_pitch_cv);
                }
            }
            if let Some(g) = gate_cv.as_deref_mut() {
                {
                    let n = frames.min(g.len());
                    g[..n].fill(0.0);
                }
            }
            self.span_has_last = false;
            return;
        }
        if !Self::span_is_playing(span) {
            if let Some(n) = self.sounding_note.take() {
                self.push_at(
                    0,
                    EventKind::NoteOff {
                        channel: 0,
                        note: n,
                    },
                );
            }
            self.gate_rem = 0.0;
            self.span_has_last = false;
            self.beat_phase = if span.start_ppq.is_finite() {
                span.start_ppq
            } else {
                self.beat_phase
            };
            if let Some(p) = pitch_cv.as_deref_mut() {
                {
                    let n = frames.min(p.len());
                    p[..n].fill(self.cur_pitch_cv);
                }
            }
            if let Some(g) = gate_cv.as_deref_mut() {
                {
                    let n = frames.min(g.len());
                    g[..n].fill(0.0);
                }
            }
            return;
        }

        let step_beats = division_beats(self.division).max(1e-9);
        let wrap = if span.loop_wrap_sample >= 0 {
            (span.loop_wrap_sample as usize).min(frames)
        } else {
            usize::MAX
        };
        let start_ppq = if span.start_ppq.is_finite() {
            span.start_ppq
        } else {
            0.0
        };
        let mut has_prev = self.span_has_last;
        let mut prev_ppq = if has_prev {
            self.span_last_ppq
        } else {
            start_ppq
        };
        if has_prev && start_ppq + 1e-9 < prev_ppq {
            if let Some(n) = self.sounding_note.take() {
                self.push_at(
                    0,
                    EventKind::NoteOff {
                        channel: 0,
                        note: n,
                    },
                );
            }
            self.last_step = i64::MIN;
            self.gate_rem = 0.0;
            has_prev = false;
            prev_ppq = start_ppq;
        }

        for i in 0..frames {
            let is_wrap = wrap != usize::MAX && i == wrap;
            let ppq = span.ppq_at_frame(i, frames);
            let ppq = if ppq.is_finite() { ppq } else { prev_ppq };
            let dppq;
            if is_wrap {
                if let Some(n) = self.sounding_note.take() {
                    self.push_at(
                        i,
                        EventKind::NoteOff {
                            channel: 0,
                            note: n,
                        },
                    );
                }
                self.last_step = i64::MIN;
                self.gate_rem = 0.0;
                has_prev = true;
                dppq = 0.0;
            } else if !has_prev {
                has_prev = true;
                dppq = 0.0;
            } else {
                dppq = (ppq - prev_ppq).max(0.0);
            }

            if dppq > 0.0 && self.sounding_note.is_some() {
                self.gate_rem -= dppq;
                if self.gate_rem <= 0.0
                    && let Some(n) = self.sounding_note.take()
                {
                    self.push_at(
                        i,
                        EventKind::NoteOff {
                            channel: 0,
                            note: n,
                        },
                    );
                }
            }

            let step = (ppq / step_beats).floor() as i64;
            if step != self.last_step && step >= 0 {
                self.last_step = step;
                let (note, vel) = self.advance_register();

                if let Some(prev) = self.sounding_note.take() {
                    self.push_at(
                        i,
                        EventKind::NoteOff {
                            channel: 0,
                            note: prev,
                        },
                    );
                }
                self.cur_pitch_cv = midi_to_cv_1voct(note);
                self.sounding_note = Some(note);
                self.gate_rem = step_beats * (self.gate as f64);
                self.push_at(
                    i,
                    EventKind::NoteOn {
                        channel: 0,
                        note,
                        velocity: vel.min(127),
                    },
                );
            }

            let g = if self.sounding_note.is_some() {
                1.0
            } else {
                0.0
            };
            if let Some(p) = pitch_cv.as_deref_mut()
                && i < p.len()
            {
                p[i] = self.cur_pitch_cv;
            }
            if let Some(gv) = gate_cv.as_deref_mut()
                && i < gv.len()
            {
                gv[i] = g;
            }
            prev_ppq = ppq;
        }
        self.beat_phase = if span.end_ppq.is_finite() {
            span.end_ppq
        } else {
            prev_ppq
        };
        self.span_last_ppq = prev_ppq;
        self.span_has_last = true;
    }

    /// Composable block processor supporting optional external `trigger`,
    /// `reset`, and `select` CV inputs plus `phase` and `step` CV outputs.
    #[allow(clippy::too_many_arguments)]
    pub fn process_block_ext(
        &mut self,
        frames: usize,
        span: TransportSpan,
        trigger: Option<&[f32]>,
        reset: Option<&[f32]>,
        select: Option<&[f32]>,
        mut pitch_cv: Option<&mut [f32]>,
        mut gate_cv: Option<&mut [f32]>,
        mut phase_cv: Option<&mut [f32]>,
        mut step_cv: Option<&mut [f32]>,
    ) {
        let use_external = match self.clock_source {
            1 => false,
            2 => true,
            _ => trigger.is_some(),
        };
        if !use_external
            && reset.is_none()
            && select.is_none()
            && phase_cv.is_none()
            && step_cv.is_none()
        {
            self.process_block_with_span(frames, span, pitch_cv, gate_cv);
            return;
        }
        if frames == 0 {
            return;
        }
        let step_beats = division_beats(self.division).max(1e-9);
        let bpm = if span.valid && span.start_bpm.is_finite() && span.start_bpm > 1.0 {
            span.start_bpm
        } else {
            f64::from(self.tempo_bpm)
        };
        let beats_per_sample = bpm / (60.0 * f64::from(self.sample_rate));

        if !self.play {
            if let Some(n) = self.sounding_note.take() {
                self.push_at(
                    0,
                    EventKind::NoteOff {
                        channel: 0,
                        note: n,
                    },
                );
            }
            self.gate_rem = 0.0;
            self.span_has_last = false;
            if let Some(p) = pitch_cv.as_deref_mut() {
                let n = frames.min(p.len());
                p[..n].fill(self.cur_pitch_cv);
            }
            if let Some(g) = gate_cv.as_deref_mut() {
                let n = frames.min(g.len());
                g[..n].fill(0.0);
            }
            if let Some(ph) = phase_cv.as_deref_mut() {
                let n = frames.min(ph.len());
                ph[..n].fill(0.0);
            }
            if let Some(s) = step_cv.as_deref_mut() {
                let n = frames.min(s.len());
                s[..n].fill(self.cur_step_norm);
            }
            return;
        }

        let len = self.length.clamp(2, 16);
        if use_external {
            self.span_has_last = false;
            for i in 0..frames {
                if let Some(rst) = reset
                    && i < rst.len()
                {
                    let r = rst[i];
                    if r.is_finite() && r > 0.5 && self.prev_reset <= 0.5 {
                        if let Some(n) = self.sounding_note.take() {
                            self.push_at(
                                i,
                                EventKind::NoteOff {
                                    channel: 0,
                                    note: n,
                                },
                            );
                        }
                        self.reg = INITIAL_REG;
                        self.gate_rem = 0.0;
                        self.step_counter = 0;
                        self.ext_phase_beats = 0.0;
                        self.cur_step_norm = 0.0;
                    }
                    self.prev_reset = if r.is_finite() { r } else { 0.0 };
                }
                if self.sounding_note.is_some() {
                    self.gate_rem -= beats_per_sample;
                    if self.gate_rem <= 0.0
                        && let Some(n) = self.sounding_note.take()
                    {
                        self.push_at(
                            i,
                            EventKind::NoteOff {
                                channel: 0,
                                note: n,
                            },
                        );
                    }
                }
                if let Some(trig) = trigger
                    && i < trig.len()
                {
                    let t = trig[i];
                    if t.is_finite() && t > 0.5 && self.prev_trigger <= 0.5 {
                        let sel_val = select.and_then(|s| s.get(i).copied());
                        let (note, vel) = self.advance_register_with_select(sel_val);
                        if let Some(prev) = self.sounding_note.take() {
                            self.push_at(
                                i,
                                EventKind::NoteOff {
                                    channel: 0,
                                    note: prev,
                                },
                            );
                        }
                        self.cur_step_norm = (self.step_counter % len) as f32 / len as f32;
                        self.step_counter = self.step_counter.wrapping_add(1);
                        self.ext_phase_beats = 0.0;
                        self.cur_pitch_cv = midi_to_cv_1voct(note);
                        self.sounding_note = Some(note);
                        self.gate_rem = step_beats * f64::from(self.gate);
                        self.push_at(
                            i,
                            EventKind::NoteOn {
                                channel: 0,
                                note,
                                velocity: vel.min(127),
                            },
                        );
                    }
                    self.prev_trigger = if t.is_finite() { t } else { 0.0 };
                }
                let g = if self.sounding_note.is_some() {
                    1.0
                } else {
                    0.0
                };
                if let Some(p) = pitch_cv.as_deref_mut()
                    && i < p.len()
                {
                    p[i] = self.cur_pitch_cv;
                }
                if let Some(gv) = gate_cv.as_deref_mut()
                    && i < gv.len()
                {
                    gv[i] = g;
                }
                if let Some(ph) = phase_cv.as_deref_mut()
                    && i < ph.len()
                {
                    ph[i] = (self.ext_phase_beats / step_beats).clamp(0.0, 0.999_999) as f32;
                }
                if let Some(s) = step_cv.as_deref_mut()
                    && i < s.len()
                {
                    s[i] = self.cur_step_norm;
                }
                self.ext_phase_beats += beats_per_sample;
            }
            return;
        }

        let free = !span.valid;
        if !free && !Self::span_is_playing(span) {
            if let Some(n) = self.sounding_note.take() {
                self.push_at(
                    0,
                    EventKind::NoteOff {
                        channel: 0,
                        note: n,
                    },
                );
            }
            self.gate_rem = 0.0;
            self.span_has_last = false;
            if span.start_ppq.is_finite() {
                self.beat_phase = span.start_ppq;
            }
            if let Some(p) = pitch_cv.as_deref_mut() {
                let n = frames.min(p.len());
                p[..n].fill(self.cur_pitch_cv);
            }
            if let Some(g) = gate_cv.as_deref_mut() {
                let n = frames.min(g.len());
                g[..n].fill(0.0);
            }
            if let Some(ph) = phase_cv.as_deref_mut() {
                let n = frames.min(ph.len());
                ph[..n].fill(0.0);
            }
            if let Some(s) = step_cv.as_deref_mut() {
                let n = frames.min(s.len());
                s[..n].fill(self.cur_step_norm);
            }
            return;
        }

        let wrap = if !free && span.loop_wrap_sample >= 0 {
            (span.loop_wrap_sample as usize).min(frames)
        } else {
            usize::MAX
        };
        let start_ppq = if free {
            self.beat_phase
        } else if span.start_ppq.is_finite() {
            span.start_ppq
        } else {
            0.0
        };
        let mut has_prev = self.span_has_last;
        let mut prev_ppq = if has_prev {
            self.span_last_ppq
        } else {
            start_ppq
        };
        if !free && has_prev && start_ppq + 1e-9 < prev_ppq {
            if let Some(n) = self.sounding_note.take() {
                self.push_at(
                    0,
                    EventKind::NoteOff {
                        channel: 0,
                        note: n,
                    },
                );
            }
            self.last_step = i64::MIN;
            self.gate_rem = 0.0;
            has_prev = false;
            prev_ppq = start_ppq;
        }
        for i in 0..frames {
            let is_wrap = wrap != usize::MAX && i == wrap;
            let ppq = if free {
                self.beat_phase + i as f64 * beats_per_sample
            } else {
                let v = span.ppq_at_frame(i, frames);
                if v.is_finite() { v } else { prev_ppq }
            };
            let dppq = if is_wrap {
                if let Some(n) = self.sounding_note.take() {
                    self.push_at(
                        i,
                        EventKind::NoteOff {
                            channel: 0,
                            note: n,
                        },
                    );
                }
                self.last_step = i64::MIN;
                self.gate_rem = 0.0;
                has_prev = true;
                0.0
            } else if !has_prev {
                has_prev = true;
                0.0
            } else {
                (ppq - prev_ppq).max(0.0)
            };

            if let Some(rst) = reset
                && i < rst.len()
            {
                let r = rst[i];
                if r.is_finite() && r > 0.5 && self.prev_reset <= 0.5 {
                    if let Some(n) = self.sounding_note.take() {
                        self.push_at(
                            i,
                            EventKind::NoteOff {
                                channel: 0,
                                note: n,
                            },
                        );
                    }
                    self.reg = INITIAL_REG;
                    self.gate_rem = 0.0;
                    self.step_counter = 0;
                    self.last_step = i64::MIN;
                    self.cur_step_norm = 0.0;
                }
                self.prev_reset = if r.is_finite() { r } else { 0.0 };
            }

            if dppq > 0.0 && self.sounding_note.is_some() {
                self.gate_rem -= dppq;
                if self.gate_rem <= 0.0
                    && let Some(n) = self.sounding_note.take()
                {
                    self.push_at(
                        i,
                        EventKind::NoteOff {
                            channel: 0,
                            note: n,
                        },
                    );
                }
            }

            let pos = ppq / step_beats;
            let step = pos.floor() as i64;
            if step != self.last_step && step >= 0 {
                self.last_step = step;
                let sel_val = select.and_then(|s| s.get(i).copied());
                let (note, vel) = self.advance_register_with_select(sel_val);
                if let Some(prev) = self.sounding_note.take() {
                    self.push_at(
                        i,
                        EventKind::NoteOff {
                            channel: 0,
                            note: prev,
                        },
                    );
                }
                self.cur_step_norm = (self.step_counter % len) as f32 / len as f32;
                self.step_counter = self.step_counter.wrapping_add(1);
                self.cur_pitch_cv = midi_to_cv_1voct(note);
                self.sounding_note = Some(note);
                self.gate_rem = step_beats * f64::from(self.gate);
                self.push_at(
                    i,
                    EventKind::NoteOn {
                        channel: 0,
                        note,
                        velocity: vel.min(127),
                    },
                );
            }

            let g = if self.sounding_note.is_some() {
                1.0
            } else {
                0.0
            };
            if let Some(p) = pitch_cv.as_deref_mut()
                && i < p.len()
            {
                p[i] = self.cur_pitch_cv;
            }
            if let Some(gv) = gate_cv.as_deref_mut()
                && i < gv.len()
            {
                gv[i] = g;
            }
            if let Some(ph) = phase_cv.as_deref_mut()
                && i < ph.len()
            {
                ph[i] = pos.rem_euclid(1.0) as f32;
            }
            if let Some(s) = step_cv.as_deref_mut()
                && i < s.len()
            {
                s[i] = self.cur_step_norm;
            }
            prev_ppq = ppq;
        }
        self.beat_phase = if free {
            self.beat_phase + frames as f64 * beats_per_sample
        } else if span.end_ppq.is_finite() {
            span.end_ppq
        } else {
            prev_ppq
        };
        self.span_last_ppq = prev_ppq;
        self.span_has_last = !free;
    }

    pub fn process_block(
        &mut self,
        frames: usize,
        transport: TransportState,
        mut pitch_cv: Option<&mut [f32]>,
        mut gate_cv: Option<&mut [f32]>,
    ) {
        if !self.play {
            if let Some(n) = self.sounding_note.take() {
                self.push(EventKind::NoteOff {
                    channel: 0,
                    note: n,
                });
            }
            if let Some(p) = pitch_cv {
                p[..frames].fill(self.cur_pitch_cv);
            }
            if let Some(g) = gate_cv {
                g[..frames].fill(0.0);
            }
            return;
        }

        let bpm = if transport.valid && transport.tempo_bpm > 1.0 {
            transport.tempo_bpm
        } else {
            self.tempo_bpm as f64
        };
        let step_beats = division_beats(self.division);
        let block_beats = (bpm / 60.0) * (frames as f64 / self.sample_rate as f64);
        let cur_beat = if transport.valid && transport.playing {
            transport.ppq_position
        } else {
            self.beat_phase
        };

        if self.sounding_note.is_some() {
            self.gate_rem -= block_beats;
            if self.gate_rem <= 0.0
                && let Some(n) = self.sounding_note.take()
            {
                self.push(EventKind::NoteOff {
                    channel: 0,
                    note: n,
                });
            }
        }

        let step = (cur_beat / step_beats).floor() as i64;
        if step != self.last_step && step >= 0 {
            self.last_step = step;
            let (note, vel) = self.advance_register();

            if let Some(prev) = self.sounding_note.take() {
                self.push(EventKind::NoteOff {
                    channel: 0,
                    note: prev,
                });
            }
            self.cur_pitch_cv = midi_to_cv_1voct(note);
            self.sounding_note = Some(note);
            self.gate_rem = step_beats * (self.gate as f64);
            self.push(EventKind::NoteOn {
                channel: 0,
                note,
                velocity: vel.min(127),
            });
        }

        self.beat_phase = cur_beat + block_beats;
        let g = if self.sounding_note.is_some() {
            1.0
        } else {
            0.0
        };
        if let Some(ref mut p) = pitch_cv {
            p[..frames].fill(self.cur_pitch_cv);
        }
        if let Some(ref mut gv) = gate_cv {
            gv[..frames].fill(g);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scales::scale_degrees;
    use manifold_node::TempoMap;

    #[test]
    fn taps_cover_their_declared_degree_ranges_for_every_length_scale_and_range() {
        for length in 2..=16 {
            let states = 1usize << length.min(8);
            for scale in 0..8 {
                for octaves in 1..=3 {
                    let count = scale_degrees(scale).len() * octaves;
                    let mut bins = vec![0usize; count];
                    let mut previous = 0;
                    for value in 0..states {
                        let reg = value as u16;
                        let fixed = pitch_degree(PitchTap::FixedByte, reg, length, count);
                        let scaled = pitch_degree(PitchTap::ActiveWidth, reg, length, count);
                        let ends = pitch_degree(PitchTap::Endpoints, reg, length, count);
                        assert_eq!(fixed, value * count / 256);
                        if length >= 8 {
                            assert_eq!(scaled, fixed);
                        }
                        bins[scaled] += 1;
                        assert!((previous..count).contains(&ends));
                        if value == 0 {
                            assert_eq!(ends, 0);
                        }
                        previous = ends;
                    }
                    assert_eq!(previous, count - 1);
                    assert_eq!(bins.iter().filter(|&&n| n > 0).count(), states.min(count));
                    assert!(bins.iter().max().unwrap() - bins.iter().min().unwrap() <= 1);
                }
            }
        }
    }

    #[test]
    fn changing_the_tap_changes_only_pitch_on_both_clock_paths() {
        let map = TempoMap::constant(120.0, 4, 4).unwrap();
        let run = |mode: f32, use_span: bool| {
            let mut tm = TuringMachine::new(8_000.0);
            tm.set_parameter(PARAM_LOCK, 0.0);
            tm.set_parameter(PARAM_LENGTH, 2.0);
            tm.set_parameter(PARAM_PITCH_TAP, mode);
            tm.reset();
            assert_eq!(tm.target_parameter(PARAM_PITCH_TAP), Some(mode));
            let mut played = Vec::new();
            let mut history = Vec::new();
            for step in 0..128 {
                let mut pitch = [0.0; 1000];
                let mut gate = [0.0; 1000];
                if use_span {
                    let span = map.span_for_block(step * 1000, 1000, 8_000.0, None);
                    tm.process_block_with_span(1000, span, Some(&mut pitch), Some(&mut gate));
                } else {
                    tm.process_block(
                        1000,
                        TransportState::inactive(),
                        Some(&mut pitch),
                        Some(&mut gate),
                    );
                }
                let mut events = [(0, EventKind::AllNotesOff); 4];
                let n = tm.drain_midi_output_with_offsets(&mut events);
                for &(offset, event) in &events[..n] {
                    if let EventKind::NoteOn { note, velocity, .. } = event {
                        assert_eq!(pitch[offset], midi_to_cv_1voct(note));
                        assert_eq!(gate[offset], 1.0);
                        played.push(note);
                        history.push((tm.reg, tm.rng, velocity));
                    }
                }
            }
            assert_eq!(played.len(), 128);
            played.sort_unstable();
            played.dedup();
            (played, history)
        };
        let (legacy, history) = run(0.0, false);
        assert_eq!(legacy, [48]);
        for use_span in [false, true] {
            let (width, progress) = run(1.0, use_span);
            assert_eq!(width, [48, 53, 60, 65]); // degrees 0, 2, 5, 7
            assert_eq!(history, progress);
            let (endpoints, progress) = run(2.0, use_span);
            assert_eq!(endpoints, [48, 55, 63, 70]); // degrees 0, 3, 6, 9
            assert_eq!(history, progress);
        }
    }

    #[test]
    fn reset_restores_register_rng_and_clears_queue_deterministically() {
        let sr = 48_000.0f32;
        let run = |tm: &mut TuringMachine| -> (Vec<EventKind>, Vec<f32>, Vec<f32>) {
            let mut events = Vec::new();
            let mut pitch_all = Vec::new();
            let mut gate_all = Vec::new();
            let mut buf = [(0usize, EventKind::AllNotesOff); 16];
            for _ in 0..64 {
                let mut p = [0.0f32; 256];
                let mut g = [0.0f32; 256];
                tm.process_block(256, TransportState::inactive(), Some(&mut p), Some(&mut g));
                let n = tm.drain_midi_output(&mut buf);
                for &(_, ev) in &buf[..n] {
                    events.push(ev);
                }
                pitch_all.extend_from_slice(&p);
                gate_all.extend_from_slice(&g);
            }
            (events, pitch_all, gate_all)
        };

        let mut tm = TuringMachine::new(sr);
        tm.set_parameter(PARAM_LOCK, 0.35);
        let first = run(&mut tm);
        assert!(!first.0.is_empty());

        // Leave undrained events and a sounding note before resetting.
        tm.process_block(256, TransportState::inactive(), None, None);
        tm.reset();
        let mut leftover = [(0usize, EventKind::AllNotesOff); 16];
        assert_eq!(tm.drain_midi_output(&mut leftover), 0);

        let second = run(&mut tm);
        assert_eq!(first.0, second.0);
        assert_eq!(first.1, second.1);
        assert_eq!(first.2, second.2);

        // Also verify span-driven replay determinism after reset.
        let map = TempoMap::constant(120.0, 4, 4).unwrap();
        let run_span = |tm: &mut TuringMachine| -> Vec<(usize, EventKind)> {
            let mut out = Vec::new();
            let mut buf = [(0usize, EventKind::AllNotesOff); 16];
            for blk in 0..32u64 {
                let span = map.span_for_block(blk * 256, 256, f64::from(sr), None);
                tm.process_block_with_span(256, span, None, None);
                let n = tm.drain_midi_output_with_offsets(&mut buf);
                out.extend_from_slice(&buf[..n]);
            }
            out
        };
        tm.reset();
        let span_first = run_span(&mut tm);
        assert!(!span_first.is_empty());
        tm.reset();
        let span_second = run_span(&mut tm);
        assert_eq!(span_first, span_second);
    }
}
