//! Sample-accurate transport, attack pulses and swung subdivisions.

use super::{MAX_STEPS, StepSequencer, division_beats, midi_to_cv_1voct};
use manifold_node::{TransportSpan, TransportState};

impl StepSequencer {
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
        pitch_cv: Option<&mut [f32]>,
        gate_cv: Option<&mut [f32]>,
    ) {
        if !span.valid {
            // Preserve the block-clock behaviour of legacy patches.
            self.process_block(frames, TransportState::inactive(), pitch_cv, gate_cv);
            return;
        }
        self.render_timed(frames, span, pitch_cv, gate_cv, None, false);
    }

    /// V2. The one-sample attack track follows accepted notes even if adjacent
    /// gates touch. With no transport, follow the internal clock at sample rate.
    /// A valid stopped transport does not free-run. Drain the bounded 64-event
    /// MIDI queue after each block when consuming MIDI as well as CV.
    pub fn process_block_with_triggers(
        &mut self,
        frames: usize,
        span: TransportSpan,
        pitch_cv: Option<&mut [f32]>,
        gate_cv: Option<&mut [f32]>,
        trigger_cv: Option<&mut [f32]>,
    ) {
        self.render_timed(frames, span, pitch_cv, gate_cv, trigger_cv, true);
    }

    fn render_timed(
        &mut self,
        frames: usize,
        span: TransportSpan,
        mut pitch_cv: Option<&mut [f32]>,
        mut gate_cv: Option<&mut [f32]>,
        mut trigger_cv: Option<&mut [f32]>,
        v2: bool,
    ) {
        if frames == 0 {
            return;
        }
        if let Some(t) = trigger_cv.as_deref_mut() {
            let n = frames.min(t.len());
            t[..n].fill(0.0);
        }
        let free = !span.valid;
        if !free {
            self.free_frames = 0;
        } else if self.free_frames == 0 {
            self.free_origin = self.beat_phase;
        }
        let beats_per_sample = self.tempo_bpm as f64 / (60.0 * self.sample_rate as f64);
        if !self.play || (!free && !Self::span_is_playing(span)) {
            if let Some(n) = self.sounding_note.take() {
                self.midi_release(0, n);
            }
            self.gate_rem = 0.0;
            self.next_ratchet = 4;
            self.span_has_last = false;
            if self.play && span.start_ppq.is_finite() {
                self.beat_phase = span.start_ppq;
            }
            if let Some(p) = pitch_cv {
                let n = frames.min(p.len());
                p[..n].fill(self.cur_pitch_cv);
            }
            if let Some(g) = gate_cv {
                let n = frames.min(g.len());
                g[..n].fill(0.0);
            }
            return;
        }

        let step_beats = division_beats(self.division).max(1e-9);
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
        if has_prev && start_ppq + 1e-9 < prev_ppq {
            if let Some(n) = self.sounding_note.take() {
                self.midi_release(0, n);
            }
            self.last_tick = i64::MIN;
            self.next_ratchet = 4;
            self.gate_rem = 0.0;
            has_prev = false;
            prev_ppq = start_ppq;
        }

        let mut gate = crate::AttackGate::from_held(self.sounding_note.is_some());
        for i in 0..frames {
            let is_wrap = wrap != usize::MAX && i == wrap;
            let ppq = if free {
                self.free_origin + self.free_frames as f64 * beats_per_sample
            } else {
                span.ppq_at_frame(i, frames)
            };
            if free {
                self.free_frames += 1;
            }
            let ppq = if ppq.is_finite() { ppq } else { prev_ppq };
            let dppq;
            if is_wrap {
                if let Some(n) = self.sounding_note.take() {
                    self.midi_release(i, n);
                }
                self.last_tick = i64::MIN;
                self.next_ratchet = 4;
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
                    self.midi_release(i, n);
                }
            }

            if self.sounding_note.is_none() {
                gate.release();
            }
            // At an exact grid or swing crossing, interpolation of equivalent
            // host spans may lie a few ulps below it. Use one boundary rule
            // for both comparisons, with a tolerance in fractions of a step.
            let position = ppq / step_beats + if v2 { 1e-10 } else { 0.0 };
            let raw_step = position.floor() as i64;
            let step_frac = position - raw_step as f64;
            let swing = self.swing as f64 * 0.45;
            let tick = if (raw_step & 1) != 0 && step_frac < swing {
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
                // One selection and probability decision per row. A live row
                // edit or transpose cannot change the rest of this strike.
                let mut st = self.steps[idx];
                st.note = (st.note as i32 + self.transpose).clamp(0, 127) as u8;
                let roll = self.next_u32() as f32 / u32::MAX as f32;
                if !v2 {
                    st.ratchets = 1;
                }
                st.active &= st.prob >= 0.999 || roll <= st.prob;
                self.scheduled = st;
                self.next_ratchet = 0;
            }

            let st = self.scheduled;
            if st.active && self.next_ratchet < st.ratchets {
                // Preserve long single gates so a tied pair can stay high.
                // A ratchet divides the actual swung cell, including the
                // shorter odd cell. Compute in beat space so tempo changes
                // need no timer rescheduling. On seek, skip elapsed strikes.
                let (sub, width) = if st.ratchets == 1 {
                    (0, 1.0)
                } else {
                    let (shift, cell_width) = if tick & 1 == 0 {
                        (0.0, 1.0 + swing)
                    } else {
                        (swing, 1.0 - swing)
                    };
                    let width = cell_width / f64::from(st.ratchets);
                    let phase = position - tick as f64 - shift;
                    let sub = (phase / width).floor() as u8;
                    (sub.min(st.ratchets - 1), width)
                };
                if sub >= self.next_ratchet {
                    self.next_ratchet = sub + 1;
                    if let Some(prev) = self.sounding_note.take() {
                        self.midi_release(i, prev);
                    }
                    self.cur_pitch_cv = midi_to_cv_1voct(st.note);
                    self.sounding_note = Some(st.note);
                    gate.attack();
                    self.gate_rem = step_beats * width * f64::from(st.gate);
                    self.midi_attack(i, st.note, st.velocity);
                }
            }

            let (trigger, held) = gate.tick();
            if trigger && let Some(t) = trigger_cv.as_deref_mut().and_then(|t| t.get_mut(i)) {
                *t = 1.0;
            }
            if let Some(p) = pitch_cv.as_deref_mut()
                && i < p.len()
            {
                p[i] = self.cur_pitch_cv;
            }
            if let Some(gv) = gate_cv.as_deref_mut()
                && i < gv.len()
            {
                gv[i] = f32::from(held);
            }
            prev_ppq = ppq;
        }
        self.beat_phase = if free {
            self.free_origin + self.free_frames as f64 * beats_per_sample
        } else if span.end_ppq.is_finite() {
            span.end_ppq
        } else {
            prev_ppq
        };
        self.span_last_ppq = prev_ppq;
        self.span_has_last = true;
    }

    fn next_step_index(&mut self, tick: usize, len: usize, select: Option<f32>) -> usize {
        if let Some(sel) = select
            && sel.is_finite()
        {
            return (sel.clamp(0.0, 0.999_999) * len as f32).floor() as usize;
        }
        match self.direction {
            0 => tick % len,
            1 => (len - 1) - (tick % len),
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
        }
    }

    /// Composable block processor supporting optional external `trigger`,
    /// `reset`, and `select` CV inputs plus `trigger_out`, `phase`, and `step` CV outputs.
    #[allow(clippy::too_many_arguments)]
    pub fn process_block_ext(
        &mut self,
        frames: usize,
        span: TransportSpan,
        trigger_in: Option<&[f32]>,
        reset_in: Option<&[f32]>,
        select_in: Option<&[f32]>,
        mut pitch_cv: Option<&mut [f32]>,
        mut gate_cv: Option<&mut [f32]>,
        mut trigger_cv: Option<&mut [f32]>,
        mut phase_cv: Option<&mut [f32]>,
        mut step_cv: Option<&mut [f32]>,
        v2: bool,
    ) {
        let use_external = match self.clock_source {
            1 => false,
            2 => true,
            _ => trigger_in.is_some(),
        };
        if !use_external
            && reset_in.is_none()
            && select_in.is_none()
            && phase_cv.is_none()
            && step_cv.is_none()
        {
            if v2 {
                self.process_block_with_triggers(frames, span, pitch_cv, gate_cv, trigger_cv);
            } else {
                self.process_block_with_span(frames, span, pitch_cv, gate_cv);
            }
            return;
        }
        if frames == 0 {
            return;
        }
        if let Some(t) = trigger_cv.as_deref_mut() {
            let n = frames.min(t.len());
            t[..n].fill(0.0);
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
                self.midi_release(0, n);
            }
            self.gate_rem = 0.0;
            self.next_ratchet = 4;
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

        let len = self.length.clamp(1, MAX_STEPS);
        if use_external {
            self.span_has_last = false;
            let mut gate = crate::AttackGate::from_held(self.sounding_note.is_some());
            for i in 0..frames {
                if let Some(rst) = reset_in
                    && i < rst.len()
                {
                    let r = rst[i];
                    if r.is_finite() && r > 0.5 && self.prev_reset <= 0.5 {
                        if let Some(n) = self.sounding_note.take() {
                            self.midi_release(i, n);
                        }
                        self.gate_rem = 0.0;
                        self.ext_step_index = 0;
                        self.pendulum_idx = 0;
                        self.pendulum_dir = 1;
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
                        self.midi_release(i, n);
                    }
                }
                if self.sounding_note.is_none() {
                    gate.release();
                }
                if let Some(trig) = trigger_in
                    && i < trig.len()
                {
                    let t = trig[i];
                    if t.is_finite() && t > 0.5 && self.prev_trigger <= 0.5 {
                        let sel_val = select_in.and_then(|s| s.get(i).copied());
                        let tick = self.ext_step_index;
                        self.ext_step_index = self.ext_step_index.wrapping_add(1);
                        self.ext_phase_beats = 0.0;
                        let idx = self.next_step_index(tick, len, sel_val);
                        self.cur_step_norm = idx as f32 / len as f32;
                        let mut st = self.steps[idx];
                        st.note = (st.note as i32 + self.transpose).clamp(0, 127) as u8;
                        let roll = self.next_u32() as f32 / u32::MAX as f32;
                        if st.active && (st.prob >= 0.999 || roll <= st.prob) {
                            if let Some(prev) = self.sounding_note.take() {
                                self.midi_release(i, prev);
                            }
                            self.cur_pitch_cv = midi_to_cv_1voct(st.note);
                            self.sounding_note = Some(st.note);
                            gate.attack();
                            self.gate_rem = step_beats * f64::from(st.gate);
                            self.midi_attack(i, st.note, st.velocity);
                        }
                    }
                    self.prev_trigger = if t.is_finite() { t } else { 0.0 };
                }
                let (trg, held) = gate.tick();
                if trg && let Some(t) = trigger_cv.as_deref_mut().and_then(|t| t.get_mut(i)) {
                    *t = 1.0;
                }
                if let Some(p) = pitch_cv.as_deref_mut()
                    && i < p.len()
                {
                    p[i] = self.cur_pitch_cv;
                }
                if let Some(gv) = gate_cv.as_deref_mut()
                    && i < gv.len()
                {
                    gv[i] = f32::from(held);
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

        // Internal / host-PPQ clock with optional reset / select / phase / step CV.
        let free = !span.valid;
        if !free {
            self.free_frames = 0;
        } else if self.free_frames == 0 {
            self.free_origin = self.beat_phase;
        }
        if !free && !Self::span_is_playing(span) {
            if let Some(n) = self.sounding_note.take() {
                self.midi_release(0, n);
            }
            self.gate_rem = 0.0;
            self.next_ratchet = 4;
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
                self.midi_release(0, n);
            }
            self.last_tick = i64::MIN;
            self.next_ratchet = 4;
            self.gate_rem = 0.0;
            has_prev = false;
            prev_ppq = start_ppq;
        }
        let mut gate = crate::AttackGate::from_held(self.sounding_note.is_some());
        for i in 0..frames {
            let is_wrap = wrap != usize::MAX && i == wrap;
            let ppq = if free {
                self.free_origin + self.free_frames as f64 * beats_per_sample
            } else {
                let v = span.ppq_at_frame(i, frames);
                if v.is_finite() { v } else { prev_ppq }
            };
            if free {
                self.free_frames += 1;
            }
            let dppq = if is_wrap {
                if let Some(n) = self.sounding_note.take() {
                    self.midi_release(i, n);
                }
                self.last_tick = i64::MIN;
                self.next_ratchet = 4;
                self.gate_rem = 0.0;
                has_prev = true;
                0.0
            } else if !has_prev {
                has_prev = true;
                0.0
            } else {
                (ppq - prev_ppq).max(0.0)
            };

            let position = ppq / step_beats + if v2 { 1e-10 } else { 0.0 };
            let raw_step = position.floor() as i64;
            let step_frac = position - raw_step as f64;
            let swing = self.swing as f64 * 0.45;
            let tick = if (raw_step & 1) != 0 && step_frac < swing {
                raw_step - 1
            } else {
                raw_step
            };

            if let Some(rst) = reset_in
                && i < rst.len()
            {
                let r = rst[i];
                if r.is_finite() && r > 0.5 && self.prev_reset <= 0.5 {
                    if let Some(n) = self.sounding_note.take() {
                        self.midi_release(i, n);
                    }
                    self.gate_rem = 0.0;
                    self.pendulum_idx = 0;
                    self.pendulum_dir = 1;
                    self.step_offset = tick;
                    self.last_tick = i64::MIN;
                    self.next_ratchet = 4;
                    self.cur_step_norm = 0.0;
                }
                self.prev_reset = if r.is_finite() { r } else { 0.0 };
            }

            if dppq > 0.0 && self.sounding_note.is_some() {
                self.gate_rem -= dppq;
                if self.gate_rem <= 0.0
                    && let Some(n) = self.sounding_note.take()
                {
                    self.midi_release(i, n);
                }
            }
            if self.sounding_note.is_none() {
                gate.release();
            }

            if tick != self.last_tick && tick >= 0 {
                self.last_tick = tick;
                let rel_tick = (tick - self.step_offset).max(0) as usize;
                let sel_val = select_in.and_then(|s| s.get(i).copied());
                let idx = self.next_step_index(rel_tick, len, sel_val);
                self.cur_step_norm = idx as f32 / len as f32;
                let mut st = self.steps[idx];
                st.note = (st.note as i32 + self.transpose).clamp(0, 127) as u8;
                let roll = self.next_u32() as f32 / u32::MAX as f32;
                if !v2 {
                    st.ratchets = 1;
                }
                st.active &= st.prob >= 0.999 || roll <= st.prob;
                self.scheduled = st;
                self.next_ratchet = 0;
            }

            let st = self.scheduled;
            if st.active && self.next_ratchet < st.ratchets {
                let (sub, width) = if st.ratchets == 1 {
                    (0, 1.0)
                } else {
                    let (shift, cell_width) = if tick & 1 == 0 {
                        (0.0, 1.0 + swing)
                    } else {
                        (swing, 1.0 - swing)
                    };
                    let width = cell_width / f64::from(st.ratchets);
                    let phase = position - tick as f64 - shift;
                    let sub = (phase / width).floor() as u8;
                    (sub.min(st.ratchets - 1), width)
                };
                if sub >= self.next_ratchet {
                    self.next_ratchet = sub + 1;
                    if let Some(prev) = self.sounding_note.take() {
                        self.midi_release(i, prev);
                    }
                    self.cur_pitch_cv = midi_to_cv_1voct(st.note);
                    self.sounding_note = Some(st.note);
                    gate.attack();
                    self.gate_rem = step_beats * width * f64::from(st.gate);
                    self.midi_attack(i, st.note, st.velocity);
                }
            }

            let (trg, held) = gate.tick();
            if trg && let Some(t) = trigger_cv.as_deref_mut().and_then(|t| t.get_mut(i)) {
                *t = 1.0;
            }
            if let Some(p) = pitch_cv.as_deref_mut()
                && i < p.len()
            {
                p[i] = self.cur_pitch_cv;
            }
            if let Some(gv) = gate_cv.as_deref_mut()
                && i < gv.len()
            {
                gv[i] = f32::from(held);
            }
            if let Some(ph) = phase_cv.as_deref_mut()
                && i < ph.len()
            {
                ph[i] = position.rem_euclid(1.0) as f32;
            }
            if let Some(s) = step_cv.as_deref_mut()
                && i < s.len()
            {
                s[i] = self.cur_step_norm;
            }
            prev_ppq = ppq;
        }
        self.beat_phase = if free {
            self.free_origin + self.free_frames as f64 * beats_per_sample
        } else if span.end_ppq.is_finite() {
            span.end_ppq
        } else {
            prev_ppq
        };
        self.span_last_ppq = prev_ppq;
        self.span_has_last = true;
    }
}
