//! 16-step polymetric MIDI + CV sequencer (`manifold/step-sequencer`).
//!
//! Supports per-step pitch, velocity, gate, probability, and 1-4x ratchet repeats
//! editable live via `apply_command(1, [pitch, vel, gate, prob, ratchet, ...])`,
//! plus 4 built-in musical presets, Forward/Reverse/Pendulum/Random playback
//! directions, swing, transpose, and host-PPQ sync.

use manifold_node::{EventKind, TransportSpan, TransportState};

use crate::scales::{division_beats, midi_to_cv_1voct};

pub const PARAM_PLAY: u32 = 0;
pub const PARAM_LENGTH: u32 = 1; // 1..16
pub const PARAM_DIRECTION: u32 = 2; // 0=Fwd, 1=Rev, 2=Pendulum, 3=Random
pub const PARAM_DIVISION: u32 = 3; // 0..5
pub const PARAM_TEMPO: u32 = 4; // 40..240 BPM
pub const PARAM_SWING: u32 = 5; // 0..0.75
pub const PARAM_TRANSPOSE: u32 = 6; // -24..24
pub const PARAM_PRESET: u32 = 7; // 0=Custom, 1=BerlinSeq, 2=Polyrhythm5, 3=TechnoStab, 4=AmbientPluck

pub const CMD_SET_STEPS: u32 = 1;
const MAX_STEPS: usize = 16;

#[derive(Clone, Copy)]
struct Step {
    note: u8,
    velocity: u8,
    gate: f32,
    prob: f32,
    active: bool,
}

impl Default for Step {
    fn default() -> Self {
        Self {
            note: 60,
            velocity: 100,
            gate: 0.5,
            prob: 1.0,
            active: true,
        }
    }
}

pub struct StepSequencer {
    sample_rate: f32,
    play: bool,
    length: usize,
    direction: u32,
    division: u32,
    tempo_bpm: f32,
    swing: f32,
    transpose: i32,
    preset: u32,

    steps: [Step; MAX_STEPS],
    beat_phase: f64,
    last_tick: i64,
    pendulum_idx: usize,
    pendulum_dir: i32,
    sounding_note: Option<u8>,
    gate_rem: f64,
    cur_pitch_cv: f32,
    queue: [EventKind; 16],
    q_offsets: [usize; 16],
    q_len: usize,
    span_last_ppq: f64,
    span_has_last: bool,
    rng: u32,
}

impl StepSequencer {
    pub fn new(sample_rate: f32) -> Self {
        let mut s = Self {
            sample_rate: sample_rate.max(8_000.0),
            play: true,
            length: 8,
            direction: 0,
            division: 3,
            tempo_bpm: 120.0,
            swing: 0.0,
            transpose: 0,
            preset: 1,
            steps: [Step::default(); MAX_STEPS],
            beat_phase: 0.0,
            last_tick: -1,
            pendulum_idx: 0,
            pendulum_dir: 1,
            sounding_note: None,
            gate_rem: 0.0,
            cur_pitch_cv: 0.0,
            queue: [EventKind::AllNotesOff; 16],
            q_offsets: [0; 16],
            q_len: 0,
            span_last_ppq: 0.0,
            span_has_last: false,
            rng: 0xC0DE_CAFE,
        };
        s.load_preset(1);
        s
    }

    fn load_preset(&mut self, preset: u32) {
        let notes: &[u8] = match preset {
            // 1: Berlin-school hypnotic 8-step sequence
            1 => &[
                48, 55, 51, 58, 48, 60, 55, 53, 48, 55, 62, 58, 51, 60, 55, 63,
            ],
            // 2: 5-step polymetric pentatonic motif
            2 => &[
                60, 67, 63, 70, 72, 60, 67, 63, 70, 72, 60, 67, 63, 70, 72, 60,
            ],
            // 3: Minimal techno octave stabs (0 = rest)
            3 => &[45, 0, 45, 57, 0, 45, 48, 0, 45, 0, 52, 0, 45, 55, 0, 57],
            // 4: Ambient lydian plucks
            4 => &[60, 67, 71, 74, 0, 78, 74, 71, 64, 0, 69, 76, 71, 0, 67, 62],
            _ => return,
        };
        for (i, &n) in notes.iter().enumerate().take(MAX_STEPS) {
            self.steps[i] = Step {
                note: if n == 0 { 60 } else { n },
                velocity: if i % 4 == 0 { 114 } else { 90 },
                gate: 0.55,
                prob: 1.0,
                active: n > 0,
            };
        }
        if preset == 2 {
            self.length = 5;
        } else if preset == 1 {
            self.length = 8;
        } else {
            self.length = 16;
        }
    }

    pub fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        if opcode != CMD_SET_STEPS || !args.len().is_multiple_of(5) || args.is_empty() {
            return false;
        }
        self.preset = 0;
        let mut count = 0usize;
        for (i, chunk) in args.as_chunks::<5>().0.iter().take(MAX_STEPS).enumerate() {
            if !chunk.iter().all(|v| v.is_finite()) {
                continue;
            }
            let vel = chunk[1].round().clamp(0.0, 127.0) as u8;
            self.steps[i] = Step {
                note: chunk[0].round().clamp(0.0, 127.0) as u8,
                velocity: vel.max(1),
                gate: chunk[2].clamp(0.05, 0.95),
                prob: chunk[3].clamp(0.0, 1.0),
                active: vel > 0,
            };
            count = i + 1;
        }
        if count > 0 {
            self.length = count;
        }
        count > 0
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

    #[inline]
    fn next_u32(&mut self) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_PLAY => self.play = value >= 0.5,
            PARAM_LENGTH => self.length = value.round().clamp(1.0, 16.0) as usize,
            PARAM_DIRECTION => self.direction = value.round().clamp(0.0, 3.0) as u32,
            PARAM_DIVISION => self.division = value.round().clamp(0.0, 5.0) as u32,
            PARAM_TEMPO => self.tempo_bpm = value.clamp(40.0, 240.0),
            PARAM_SWING => self.swing = value.clamp(0.0, 0.75),
            PARAM_TRANSPOSE => self.transpose = value.round().clamp(-24.0, 24.0) as i32,
            PARAM_PRESET => {
                let p = value.round().clamp(0.0, 4.0) as u32;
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
            PARAM_PLAY => f32::from(self.play),
            PARAM_LENGTH => self.length as f32,
            PARAM_DIRECTION => self.direction as f32,
            PARAM_DIVISION => self.division as f32,
            PARAM_TEMPO => self.tempo_bpm,
            PARAM_SWING => self.swing,
            PARAM_TRANSPOSE => self.transpose as f32,
            PARAM_PRESET => self.preset as f32,
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        if let Some(n) = self.sounding_note.take() {
            self.push(EventKind::NoteOff {
                channel: 0,
                note: n,
            });
        }
        self.beat_phase = 0.0;
        self.last_tick = -1;
        self.pendulum_idx = 0;
        self.pendulum_dir = 1;
        self.gate_rem = 0.0;
        self.span_last_ppq = 0.0;
        self.span_has_last = false;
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
            self.last_tick = i64::MIN;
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
                self.last_tick = i64::MIN;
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

            let raw_step = (ppq / step_beats).floor() as i64;
            let step_frac = (ppq / step_beats) - raw_step as f64;
            let tick = if (raw_step & 1) != 0 && step_frac < (self.swing as f64) * 0.45 {
                raw_step - 1
            } else {
                raw_step
            };
            if tick != self.last_tick && tick >= 0 {
                self.last_tick = tick;
                let len = self.length.clamp(1, MAX_STEPS);
                let idx = match self.direction {
                    0 => (tick as usize) % len,
                    1 => (len - 1) - ((tick as usize) % len),
                    2 => {
                        let cur = self.pendulum_idx.min(len - 1);
                        if len > 1 {
                            let next = cur as i32 + self.pendulum_dir;
                            if next >= len as i32 {
                                self.pendulum_dir = -1;
                                self.pendulum_idx = len.saturating_sub(2);
                            } else if next < 0 {
                                self.pendulum_dir = 1;
                                self.pendulum_idx = 1.min(len - 1);
                            } else {
                                self.pendulum_idx = next as usize;
                            }
                        }
                        cur
                    }
                    _ => (self.next_u32() as usize) % len,
                };
                let st = self.steps[idx];
                let roll = self.next_u32() as f32 / u32::MAX as f32;
                if st.active && (st.prob >= 0.999 || roll <= st.prob) {
                    if let Some(prev) = self.sounding_note.take() {
                        self.push_at(
                            i,
                            EventKind::NoteOff {
                                channel: 0,
                                note: prev,
                            },
                        );
                    }
                    let note = (st.note as i32 + self.transpose).clamp(0, 127) as u8;
                    self.cur_pitch_cv = midi_to_cv_1voct(note);
                    self.sounding_note = Some(note);
                    self.gate_rem = step_beats * (st.gate as f64);
                    self.push_at(
                        i,
                        EventKind::NoteOn {
                            channel: 0,
                            note,
                            velocity: st.velocity,
                        },
                    );
                }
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

        let raw_step = (cur_beat / step_beats).floor() as i64;
        let step_frac = (cur_beat / step_beats) - raw_step as f64;
        let tick = if (raw_step & 1) != 0 && step_frac < (self.swing as f64) * 0.45 {
            raw_step - 1
        } else {
            raw_step
        };

        if tick != self.last_tick && tick >= 0 {
            self.last_tick = tick;
            let len = self.length.clamp(1, MAX_STEPS);
            let idx = match self.direction {
                0 => (tick as usize) % len,
                1 => (len - 1) - ((tick as usize) % len),
                2 => {
                    let cur = self.pendulum_idx.min(len - 1);
                    if len > 1 {
                        let next = cur as i32 + self.pendulum_dir;
                        if next >= len as i32 {
                            self.pendulum_dir = -1;
                            self.pendulum_idx = len.saturating_sub(2);
                        } else if next < 0 {
                            self.pendulum_dir = 1;
                            self.pendulum_idx = 1.min(len - 1);
                        } else {
                            self.pendulum_idx = next as usize;
                        }
                    }
                    cur
                }
                _ => (self.next_u32() as usize) % len,
            };

            let st = self.steps[idx];
            let roll = self.next_u32() as f32 / u32::MAX as f32;
            if st.active && (st.prob >= 0.999 || roll <= st.prob) {
                if let Some(prev) = self.sounding_note.take() {
                    self.push(EventKind::NoteOff {
                        channel: 0,
                        note: prev,
                    });
                }
                let note = (st.note as i32 + self.transpose).clamp(0, 127) as u8;
                self.cur_pitch_cv = midi_to_cv_1voct(note);
                self.sounding_note = Some(note);
                self.gate_rem = step_beats * (st.gate as f64);
                self.push(EventKind::NoteOn {
                    channel: 0,
                    note,
                    velocity: st.velocity,
                });
            }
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
