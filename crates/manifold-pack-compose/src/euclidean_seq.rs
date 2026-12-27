//! Bjorklund Euclidean rhythm generator (`manifold/euclidean-seq`).
//!
//! Computes exact maximally even Euclidean hit patterns `E(pulses, steps)` with
//! rotation, probabilistic hit gating, downbeat accent, swing, and host-PPQ sync.
//! Emits both MIDI notes (`drain_midi_output`) and Gate/Velocity CV outputs!

use manifold_node::{EventKind, TransportSpan, TransportState};

use crate::scales::division_beats;

pub const PARAM_PLAY: u32 = 0;
pub const PARAM_STEPS: u32 = 1; // 1..32
pub const PARAM_PULSES: u32 = 2; // 0..32
pub const PARAM_ROTATION: u32 = 3; // 0..31
pub const PARAM_NOTE: u32 = 4; // 0..127
pub const PARAM_VELOCITY: u32 = 5; // 1..127
pub const PARAM_ACCENT: u32 = 6; // 0..1 downbeat accent boost
pub const PARAM_GATE: u32 = 7; // 0.05..0.95
pub const PARAM_PROBABILITY: u32 = 8; // 0..1
pub const PARAM_SWING: u32 = 9; // 0..0.75
pub const PARAM_DIVISION: u32 = 10; // 0..5 (1/4 .. 1/32)
pub const PARAM_TEMPO: u32 = 11; // 40..240 BPM

/// Zero keeps the historical stream. Positive seeds select a roll by absolute grid step.
pub const PARAM_SEED: u32 = 12;
/// Clock source: `0 = Auto` (external trigger if connected, else internal/host PPQ),
/// `1 = Internal`, `2 = External`.
pub const PARAM_CLOCK_SOURCE: u32 = 13;

pub const MAX_STEPS: usize = 32;
const INITIAL_RNG: u32 = 0x517C_C1B7;

// Span interpolation can put an exact boundary a few ULPs below the grid.
// Keep the tolerance much smaller than one sample even at the slowest tempo.
const GRID_EPSILON: f64 = 1e-10;

/// Classic Bjorklund / Bresenham maximally-even Euclidean pattern `E(k, n)`
/// (legacy sequencer orientation: hit whenever `floor((i + 1) * k / n) > floor(i * k / n)`).
///
/// Preserved verbatim for existing `manifold/euclidean-seq` instances. For new
/// downbeat-anchored Pattern v1 consumers where step `0` is a hit whenever `pulses > 0`
/// and `rotation == 0`, use [`compute_euclidean_downbeat`].
pub fn compute_euclidean(
    steps: usize,
    pulses: usize,
    rotation: usize,
    out: &mut [bool; MAX_STEPS],
) {
    out.fill(false);
    let n = steps.clamp(1, MAX_STEPS);
    let k = pulses.min(n);
    if k == 0 {
        return;
    }
    let rot = rotation % n;
    for i in 0..n {
        // Exact maximally-even distribution: hit whenever floor((i+1)*k/n) > floor(i*k/n)
        let hit = ((i + 1) * k) / n > (i * k) / n;
        let dst = (i + rot) % n;
        out[dst] = hit;
    }
}

/// Downbeat-anchored maximally-even Euclidean pattern `E(k, n)` for Pattern v1.
///
/// Orientation & indexing contract:
/// - Zero-based step indices `0..n` (`n = steps.clamp(1, MAX_STEPS)`).
/// - Whenever `pulses > 0` and `rotation % n == 0`, step `0` (downbeat / 12 o'clock)
///   is always a hit: `hit(i) = (i == 0) || ((i * k) / n > ((i - 1) * k) / n)`.
/// - Positive `rotation` advances hits toward later step indices (`dst = (i + rotation) % n`),
///   matching clockwise progression around a 12-o'clock-anchored ring (`phase in [0, 1)`).
/// - Tail slots `out[n..MAX_STEPS]` are always cleared to `false` for safe short-cycle reuse.
pub fn compute_euclidean_downbeat(
    steps: usize,
    pulses: usize,
    rotation: usize,
    out: &mut [bool; MAX_STEPS],
) {
    out.fill(false);
    let n = steps.clamp(1, MAX_STEPS);
    let k = pulses.min(n);
    if k == 0 {
        return;
    }
    let rot = rotation % n;
    for i in 0..n {
        let hit = i == 0 || (i * k) / n > ((i - 1) * k) / n;
        let dst = (i + rot) % n;
        out[dst] = hit;
    }
}

pub struct EuclideanSeq {
    sample_rate: f32,
    play: bool,
    steps: usize,
    pulses: usize,
    rotation: usize,
    note: u8,
    velocity: u8,
    accent: f32,
    gate: f32,
    probability: f32,
    swing: f32,
    division: u32,
    tempo_bpm: f32,

    pattern: [bool; MAX_STEPS],
    beat_phase: f64,
    last_step: i64,
    sounding_note: Option<u8>,
    delivered_note: Option<u8>,
    gate_remaining_beats: f64,
    cur_vel_cv: f32,
    queue: [EventKind; 16],
    q_offsets: [usize; 16],
    q_len: usize,
    span_last_ppq: f64,
    span_has_last: bool,
    seed: u16,
    rng: u32,
    clock_source: u8,
    prev_trigger: f32,
    prev_reset: f32,
    ext_step_index: i64,
    ext_phase_beats: f64,
    step_offset: i64,
    cur_step_norm: f32,
}

impl EuclideanSeq {
    pub fn new(sample_rate: f32) -> Self {
        let mut s = Self {
            sample_rate: sample_rate.max(8_000.0),
            play: true,
            steps: 16,
            pulses: 5,
            rotation: 0,
            note: 60,
            velocity: 100,
            accent: 0.25,
            gate: 0.45,
            probability: 1.0,
            swing: 0.0,
            division: 3, // 1/16
            tempo_bpm: 120.0,
            pattern: [false; MAX_STEPS],
            beat_phase: 0.0,
            last_step: -1,
            sounding_note: None,
            delivered_note: None,
            gate_remaining_beats: 0.0,
            cur_vel_cv: 0.0,
            queue: [EventKind::AllNotesOff; 16],
            q_offsets: [0; 16],
            q_len: 0,
            span_last_ppq: 0.0,
            span_has_last: false,
            seed: 0,
            rng: INITIAL_RNG,
            clock_source: 0,
            prev_trigger: 0.0,
            prev_reset: 0.0,
            ext_step_index: 0,
            ext_phase_beats: 0.0,
            step_offset: 0,
            cur_step_norm: 0.0,
        };
        s.rebuild_pattern();
        s
    }

    fn rebuild_pattern(&mut self) {
        compute_euclidean(self.steps, self.pulses, self.rotation, &mut self.pattern);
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
    fn rand01(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x as f32 / u32::MAX as f32
    }

    fn effective_step(&self, position: f64) -> i64 {
        let grid = position + GRID_EPSILON;
        let step = grid.floor() as i64;
        if (step & 1) != 0 && grid - (step as f64) < f64::from(self.swing) * 0.45 {
            step - 1 // Only odd steps reach this branch, so i64::MIN is excluded.
        } else {
            step
        }
    }

    fn admit(&mut self, step: i64) -> bool {
        if self.seed == 0 {
            // Preserve the order of draws, including the near-certainty shortcut.
            return self.probability >= 0.999 || self.rand01() <= self.probability;
        }
        // SplitMix64 finalizer. The upper 24 bits give an exactly representable
        // f32 in [0, 1). Repeated grid positions make the same decision even
        // after seeks, loop wraps or edits to earlier pulses.
        let mut x = (step as u64)
            .wrapping_mul(0x9e37_79b9_7f4a_7c15)
            .wrapping_add(self.seed as u64);
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let roll = ((x ^ (x >> 31)) >> 40) as f32 / 16_777_216.0;
        roll < self.probability
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_PLAY => self.play = value >= 0.5,
            PARAM_STEPS => {
                self.steps = value.round().clamp(1.0, 32.0) as usize;
                self.rebuild_pattern();
            }
            PARAM_PULSES => {
                self.pulses = value.round().clamp(0.0, 32.0) as usize;
                self.rebuild_pattern();
            }
            PARAM_ROTATION => {
                self.rotation = value.round().clamp(0.0, 31.0) as usize;
                self.rebuild_pattern();
            }
            PARAM_NOTE => self.note = value.round().clamp(0.0, 127.0) as u8,
            PARAM_VELOCITY => self.velocity = value.round().clamp(1.0, 127.0) as u8,
            PARAM_ACCENT => self.accent = value.clamp(0.0, 1.0),
            PARAM_GATE => self.gate = value.clamp(0.05, 0.95),
            PARAM_PROBABILITY => self.probability = value.clamp(0.0, 1.0),
            PARAM_SWING => self.swing = value.clamp(0.0, 0.75),
            PARAM_DIVISION => self.division = value.round().clamp(0.0, 5.0) as u32,
            PARAM_TEMPO => self.tempo_bpm = value.clamp(40.0, 240.0),
            PARAM_SEED => self.seed = value.round().clamp(0.0, f32::from(u16::MAX)) as u16,
            PARAM_CLOCK_SOURCE => self.clock_source = value.round().clamp(0.0, 2.0) as u8,
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_PLAY => f32::from(self.play),
            PARAM_STEPS => self.steps as f32,
            PARAM_PULSES => self.pulses as f32,
            PARAM_ROTATION => self.rotation as f32,
            PARAM_NOTE => self.note as f32,
            PARAM_VELOCITY => self.velocity as f32,
            PARAM_ACCENT => self.accent,
            PARAM_GATE => self.gate,
            PARAM_PROBABILITY => self.probability,
            PARAM_SWING => self.swing,
            PARAM_DIVISION => self.division as f32,
            PARAM_TEMPO => self.tempo_bpm,
            PARAM_SEED => f32::from(self.seed),
            PARAM_CLOCK_SOURCE => f32::from(self.clock_source),
            _ => return None,
        })
    }

    /// Rewind the stream and discard undelivered events. Preserve a release
    /// for the note already sent to the receiver, even after a partial drain.
    pub fn reset(&mut self) {
        self.q_len = 0;
        if let Some(note) = self.delivered_note {
            self.push(EventKind::NoteOff { channel: 0, note });
        }
        self.sounding_note = None;
        self.rng = INITIAL_RNG;
        self.beat_phase = 0.0;
        self.last_step = -1;
        self.gate_remaining_beats = 0.0;
        self.cur_vel_cv = 0.0;
        self.span_last_ppq = 0.0;
        self.span_has_last = false;
        self.prev_trigger = 0.0;
        self.prev_reset = 0.0;
        self.ext_step_index = 0;
        self.ext_phase_beats = 0.0;
        self.step_offset = 0;
        self.cur_step_norm = 0.0;
    }

    fn consume_events(&mut self, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        // This lane is monophonic and emits only note-on / note-off pairs.
        self.delivered_note = match self.queue[n - 1] {
            EventKind::NoteOn { note, .. } => Some(note),
            _ => None,
        };
        self.queue.copy_within(n..self.q_len, 0);
        self.q_offsets.copy_within(n..self.q_len, 0);
        self.q_len -= n;
        n
    }

    pub fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        let n = self.q_len.min(out.len());
        for (dst, &ev) in out.iter_mut().zip(&self.queue[..n]) {
            *dst = (0, ev);
        }
        self.consume_events(n)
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
        self.consume_events(n)
    }

    #[inline]
    fn span_is_playing(span: TransportSpan) -> bool {
        span.valid
            && span.start_ppq.is_finite()
            && span.end_ppq.is_finite()
            && (span.end_ppq > span.start_ppq || span.loop_wrap_sample >= 0)
    }

    /// Span-driven block processing with sample-accurate in-block MIDI offsets
    /// and per-sample gate/velocity CV across tempo ramps and loop wraps.
    pub fn process_block_with_span(
        &mut self,
        frames: usize,
        span: TransportSpan,
        mut gate_cv: Option<&mut [f32]>,
        mut vel_cv: Option<&mut [f32]>,
    ) {
        if !span.valid {
            self.process_block(frames, TransportState::inactive(), gate_cv, vel_cv);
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
            if let Some(g) = gate_cv.as_deref_mut() {
                {
                    let n = frames.min(g.len());
                    g[..n].fill(0.0);
                }
            }
            if let Some(v) = vel_cv.as_deref_mut() {
                {
                    let n = frames.min(v.len());
                    v[..n].fill(0.0);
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
            self.gate_remaining_beats = 0.0;
            self.span_has_last = false;
            self.beat_phase = if span.start_ppq.is_finite() {
                span.start_ppq
            } else {
                self.beat_phase
            };
            if let Some(g) = gate_cv.as_deref_mut() {
                {
                    let n = frames.min(g.len());
                    g[..n].fill(0.0);
                }
            }
            if let Some(v) = vel_cv.as_deref_mut() {
                {
                    let n = frames.min(v.len());
                    v[..n].fill(0.0);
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
            self.gate_remaining_beats = 0.0;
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
                self.gate_remaining_beats = 0.0;
                has_prev = true;
                dppq = 0.0;
            } else if !has_prev {
                has_prev = true;
                dppq = 0.0;
            } else {
                dppq = (ppq - prev_ppq).max(0.0);
            }

            if dppq > 0.0 && self.sounding_note.is_some() {
                self.gate_remaining_beats -= dppq;
                if self.gate_remaining_beats <= GRID_EPSILON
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

            let effective_step = self.effective_step(ppq / step_beats);
            if effective_step != self.last_step && effective_step >= 0 {
                self.last_step = effective_step;
                let idx = (effective_step as usize) % self.steps;
                if self.pattern[idx] && self.admit(effective_step) {
                    if let Some(prev) = self.sounding_note.take() {
                        self.push_at(
                            i,
                            EventKind::NoteOff {
                                channel: 0,
                                note: prev,
                            },
                        );
                    }
                    let is_accent = idx == 0;
                    let base_v = self.velocity as f32;
                    let vel = if is_accent {
                        (base_v * (1.0 + self.accent * 0.35))
                            .round()
                            .clamp(1.0, 127.0) as u8
                    } else {
                        (base_v * (1.0 - self.accent * 0.25))
                            .round()
                            .clamp(1.0, 127.0) as u8
                    };
                    self.cur_vel_cv = vel as f32 / 127.0;
                    self.sounding_note = Some(self.note);
                    self.gate_remaining_beats = step_beats * (self.gate as f64);
                    self.push_at(
                        i,
                        EventKind::NoteOn {
                            channel: 0,
                            note: self.note,
                            velocity: vel,
                        },
                    );
                }
            }

            let g_val = if self.sounding_note.is_some() {
                1.0
            } else {
                0.0
            };
            if let Some(g) = gate_cv.as_deref_mut()
                && i < g.len()
            {
                g[i] = g_val;
            }
            if let Some(v) = vel_cv.as_deref_mut()
                && i < v.len()
            {
                v[i] = self.cur_vel_cv * g_val;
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

    fn fire_step_at(&mut self, offset: usize, idx: usize, step_id: i64, step_beats: f64) {
        let len = self.steps.clamp(1, MAX_STEPS);
        let idx = idx % len;
        self.cur_step_norm = idx as f32 / len as f32;
        if self.pattern[idx] && self.admit(step_id) {
            if let Some(prev) = self.sounding_note.take() {
                self.push_at(
                    offset,
                    EventKind::NoteOff {
                        channel: 0,
                        note: prev,
                    },
                );
            }
            let is_accent = idx == 0;
            let base_v = self.velocity as f32;
            let vel = if is_accent {
                (base_v * (1.0 + self.accent * 0.35))
                    .round()
                    .clamp(1.0, 127.0) as u8
            } else {
                (base_v * (1.0 - self.accent * 0.25))
                    .round()
                    .clamp(1.0, 127.0) as u8
            };
            self.cur_vel_cv = vel as f32 / 127.0;
            self.sounding_note = Some(self.note);
            self.gate_remaining_beats = step_beats * (self.gate as f64);
            self.push_at(
                offset,
                EventKind::NoteOn {
                    channel: 0,
                    note: self.note,
                    velocity: vel,
                },
            );
        }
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
        mut gate_cv: Option<&mut [f32]>,
        mut vel_cv: Option<&mut [f32]>,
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
            self.process_block_with_span(frames, span, gate_cv, vel_cv);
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
            self.gate_remaining_beats = 0.0;
            self.span_has_last = false;
            if let Some(g) = gate_cv.as_deref_mut() {
                let n = frames.min(g.len());
                g[..n].fill(0.0);
            }
            if let Some(v) = vel_cv.as_deref_mut() {
                let n = frames.min(v.len());
                v[..n].fill(0.0);
            }
            if let Some(p) = phase_cv.as_deref_mut() {
                let n = frames.min(p.len());
                p[..n].fill(0.0);
            }
            if let Some(s) = step_cv.as_deref_mut() {
                let n = frames.min(s.len());
                s[..n].fill(self.cur_step_norm);
            }
            return;
        }

        if use_external {
            self.span_has_last = false;
            let len = self.steps.clamp(1, MAX_STEPS);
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
                        self.gate_remaining_beats = 0.0;
                        self.ext_step_index = 0;
                        self.ext_phase_beats = 0.0;
                        self.cur_step_norm = 0.0;
                    }
                    self.prev_reset = if r.is_finite() { r } else { 0.0 };
                }
                if self.sounding_note.is_some() {
                    self.gate_remaining_beats -= beats_per_sample;
                    if self.gate_remaining_beats <= GRID_EPSILON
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
                        let step_id = self.ext_step_index;
                        let idx = if let Some(sel) = select
                            && i < sel.len()
                            && sel[i].is_finite()
                        {
                            (sel[i].clamp(0.0, 0.999_999) * len as f32).floor() as usize
                        } else {
                            (step_id as usize) % len
                        };
                        self.ext_step_index = self.ext_step_index.saturating_add(1);
                        self.ext_phase_beats = 0.0;
                        self.fire_step_at(i, idx, step_id, step_beats);
                    }
                    self.prev_trigger = if t.is_finite() { t } else { 0.0 };
                }
                let g_val = if self.sounding_note.is_some() {
                    1.0
                } else {
                    0.0
                };
                if let Some(g) = gate_cv.as_deref_mut()
                    && i < g.len()
                {
                    g[i] = g_val;
                }
                if let Some(v) = vel_cv.as_deref_mut()
                    && i < v.len()
                {
                    v[i] = self.cur_vel_cv * g_val;
                }
                if let Some(p) = phase_cv.as_deref_mut()
                    && i < p.len()
                {
                    p[i] = (self.ext_phase_beats / step_beats).clamp(0.0, 0.999_999) as f32;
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

        // Internal or host-PPQ clock with optional reset / select / phase / step CV.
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
            self.gate_remaining_beats = 0.0;
            self.span_has_last = false;
            if span.start_ppq.is_finite() {
                self.beat_phase = span.start_ppq;
            }
            if let Some(g) = gate_cv.as_deref_mut() {
                let n = frames.min(g.len());
                g[..n].fill(0.0);
            }
            if let Some(v) = vel_cv.as_deref_mut() {
                let n = frames.min(v.len());
                v[..n].fill(0.0);
            }
            if let Some(p) = phase_cv.as_deref_mut() {
                let n = frames.min(p.len());
                p[..n].fill(0.0);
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
            self.gate_remaining_beats = 0.0;
            has_prev = false;
            prev_ppq = start_ppq;
        }
        let len = self.steps.clamp(1, MAX_STEPS);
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
                self.gate_remaining_beats = 0.0;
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
                    self.gate_remaining_beats = 0.0;
                    self.step_offset = self.effective_step(ppq / step_beats);
                    self.last_step = i64::MIN;
                    self.cur_step_norm = 0.0;
                }
                self.prev_reset = if r.is_finite() { r } else { 0.0 };
            }

            if dppq > 0.0 && self.sounding_note.is_some() {
                self.gate_remaining_beats -= dppq;
                if self.gate_remaining_beats <= GRID_EPSILON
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
            let effective_step = self.effective_step(pos);
            if effective_step != self.last_step && effective_step >= 0 {
                self.last_step = effective_step;
                let rel_step = (effective_step - self.step_offset).max(0);
                let idx = if let Some(sel) = select
                    && i < sel.len()
                    && sel[i].is_finite()
                {
                    (sel[i].clamp(0.0, 0.999_999) * len as f32).floor() as usize
                } else {
                    (rel_step as usize) % len
                };
                self.fire_step_at(i, idx, effective_step, step_beats);
            }

            let g_val = if self.sounding_note.is_some() {
                1.0
            } else {
                0.0
            };
            if let Some(g) = gate_cv.as_deref_mut()
                && i < g.len()
            {
                g[i] = g_val;
            }
            if let Some(v) = vel_cv.as_deref_mut()
                && i < v.len()
            {
                v[i] = self.cur_vel_cv * g_val;
            }
            if let Some(p) = phase_cv.as_deref_mut()
                && i < p.len()
            {
                p[i] = pos.rem_euclid(1.0) as f32;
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
        mut gate_cv: Option<&mut [f32]>,
        mut vel_cv: Option<&mut [f32]>,
    ) {
        if !self.play {
            if let Some(n) = self.sounding_note.take() {
                self.push(EventKind::NoteOff {
                    channel: 0,
                    note: n,
                });
            }
            if let Some(g) = gate_cv {
                g.fill(0.0);
            }
            if let Some(v) = vel_cv {
                v.fill(0.0);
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

        // Tick gate expiration
        if self.sounding_note.is_some() {
            self.gate_remaining_beats -= block_beats;
            if self.gate_remaining_beats <= GRID_EPSILON
                && let Some(n) = self.sounding_note.take()
            {
                self.push(EventKind::NoteOff {
                    channel: 0,
                    note: n,
                });
            }
        }

        // Apply swing delay on odd steps
        let effective_step = self.effective_step(cur_beat / step_beats);
        if effective_step != self.last_step && effective_step >= 0 {
            self.last_step = effective_step;
            let idx = (effective_step as usize) % self.steps;
            if self.pattern[idx] && self.admit(effective_step) {
                if let Some(prev) = self.sounding_note.take() {
                    self.push(EventKind::NoteOff {
                        channel: 0,
                        note: prev,
                    });
                }
                let is_accent = idx == 0;
                let base_v = self.velocity as f32;
                let vel = if is_accent {
                    (base_v * (1.0 + self.accent * 0.35))
                        .round()
                        .clamp(1.0, 127.0) as u8
                } else {
                    (base_v * (1.0 - self.accent * 0.25))
                        .round()
                        .clamp(1.0, 127.0) as u8
                };
                self.cur_vel_cv = vel as f32 / 127.0;
                self.sounding_note = Some(self.note);
                self.gate_remaining_beats = step_beats * (self.gate as f64);
                self.push(EventKind::NoteOn {
                    channel: 0,
                    note: self.note,
                    velocity: vel,
                });
            }
        }

        self.beat_phase = cur_beat + block_beats;
        let g_val = if self.sounding_note.is_some() {
            1.0
        } else {
            0.0
        };
        if let Some(ref mut g) = gate_cv {
            g[..frames].fill(g_val);
        }
        if let Some(ref mut v) = vel_cv {
            v[..frames].fill(self.cur_vel_cv * g_val);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bjorklund_e5_8_produces_classic_cuban_cinquillo() {
        let mut pat = [false; MAX_STEPS];
        compute_euclidean(8, 5, 0, &mut pat);
        let hits: usize = pat[..8].iter().filter(|&&b| b).count();
        assert_eq!(hits, 5);
    }
}
