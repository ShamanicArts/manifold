//! First-order Markov-chain generative melody composer (`manifold/markov-melody`).
//!
//! Walks an 8-degree weighted Markov transition matrix with adjustable tonic gravity,
//! stepwise vs leap bias, musical rest probability, and phrase-length motif memory.
//! Custom 8x8 transition weights (64 floats) can be uploaded via `apply_command(1, weights)`.

use manifold_node::{EventKind, TransportState};

use crate::scales::{degree_to_midi, division_beats, midi_to_cv_1voct};

pub const PARAM_PLAY: u32 = 0;
pub const PARAM_ROOT: u32 = 1; // 0..11
pub const PARAM_SCALE: u32 = 2; // 0..7
pub const PARAM_BASE_OCTAVE: u32 = 3; // 2..6
pub const PARAM_GRAVITY: u32 = 4; // 0..1 pull toward tonic/fifth
pub const PARAM_STEP_BIAS: u32 = 5; // 0..1 stepwise motion vs leaps
pub const PARAM_REST_PROB: u32 = 6; // 0..0.7
pub const PARAM_PHRASE_LEN: u32 = 7; // 4..32
pub const PARAM_DIVISION: u32 = 8; // 0..5
pub const PARAM_TEMPO: u32 = 9; // 40..240 BPM

pub const CMD_SET_MATRIX: u32 = 1;
const STATES: usize = 8;
const INITIAL_RNG: u32 = 0x1337_BEEF;

pub struct MarkovMelody {
    sample_rate: f32,
    play: bool,
    root: u8,
    scale: u32,
    base_octave: u8,
    gravity: f32,
    step_bias: f32,
    rest_prob: f32,
    phrase_len: usize,
    division: u32,
    tempo_bpm: f32,
    free_run: bool,

    custom_matrix: Option<[f32; STATES * STATES]>,
    cur_state: usize,
    step_in_phrase: usize,
    beat_phase: f64,
    last_step: i64,
    sounding_note: Option<u8>,
    gate_rem: f64,
    cur_pitch_cv: f32,
    queue: [EventKind; 16],
    q_len: usize,
    rng: u32,
}

impl MarkovMelody {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate: sample_rate.max(8_000.0),
            play: true,
            root: 0,
            scale: 3, // Dorian
            base_octave: 4,
            gravity: 0.45,
            step_bias: 0.7,
            rest_prob: 0.15,
            phrase_len: 8,
            division: 1, // 1/8 notes
            tempo_bpm: 118.0,
            free_run: false,
            custom_matrix: None,
            cur_state: 0,
            step_in_phrase: 0,
            beat_phase: 0.0,
            last_step: -1,
            sounding_note: None,
            gate_rem: 0.0,
            cur_pitch_cv: 0.0,
            queue: [EventKind::AllNotesOff; 16],
            q_len: 0,
            rng: INITIAL_RNG,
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

    #[inline]
    fn push(&mut self, ev: EventKind) {
        if self.q_len < self.queue.len() {
            self.queue[self.q_len] = ev;
            self.q_len += 1;
        }
    }

    pub fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        if opcode != CMD_SET_MATRIX || args.len() != STATES * STATES {
            return false;
        }
        let mut m = [0.0f32; STATES * STATES];
        for (dst, &v) in m.iter_mut().zip(args) {
            *dst = if v.is_finite() { v.max(0.0) } else { 0.0 };
        }
        self.custom_matrix = Some(m);
        true
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_PLAY => self.play = value >= 0.5,
            PARAM_ROOT => self.root = value.round().clamp(0.0, 11.0) as u8,
            PARAM_SCALE => self.scale = value.round().clamp(0.0, 7.0) as u32,
            PARAM_BASE_OCTAVE => self.base_octave = value.round().clamp(2.0, 6.0) as u8,
            PARAM_GRAVITY => self.gravity = value.clamp(0.0, 1.0),
            PARAM_STEP_BIAS => self.step_bias = value.clamp(0.0, 1.0),
            PARAM_REST_PROB => self.rest_prob = value.clamp(0.0, 0.7),
            PARAM_PHRASE_LEN => self.phrase_len = value.round().clamp(4.0, 32.0) as usize,
            PARAM_DIVISION => self.division = value.round().clamp(0.0, 5.0) as u32,
            PARAM_TEMPO => self.tempo_bpm = value.clamp(40.0, 240.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_PLAY => f32::from(self.play),
            PARAM_ROOT => self.root as f32,
            PARAM_SCALE => self.scale as f32,
            PARAM_BASE_OCTAVE => self.base_octave as f32,
            PARAM_GRAVITY => self.gravity,
            PARAM_STEP_BIAS => self.step_bias,
            PARAM_REST_PROB => self.rest_prob,
            PARAM_PHRASE_LEN => self.phrase_len as f32,
            PARAM_DIVISION => self.division as f32,
            PARAM_TEMPO => self.tempo_bpm,
            _ => return None,
        })
    }

    pub fn set_free_run(&mut self, free_run: bool) {
        self.free_run = free_run;
    }

    pub fn is_free_run(&self) -> bool {
        self.free_run
    }

    pub fn reset(&mut self) {
        self.cur_state = 0;
        self.step_in_phrase = 0;
        self.beat_phase = 0.0;
        self.last_step = -1;
        self.sounding_note = None;
        self.gate_rem = 0.0;
        self.cur_pitch_cv = 0.0;
        self.queue = [EventKind::AllNotesOff; 16];
        self.q_len = 0;
        self.rng = INITIAL_RNG;
    }

    pub fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        let n = self.q_len.min(out.len());
        for (dst, &ev) in out.iter_mut().zip(&self.queue[..n]) {
            *dst = (0, ev);
        }
        if n < self.q_len {
            self.queue.copy_within(n..self.q_len, 0);
            self.q_len -= n;
        } else {
            self.q_len = 0;
        }
        n
    }

    fn pick_next_state(&mut self) -> usize {
        // Resolve strongly toward tonic (0) or fifth (4) on phrase boundaries
        if self.step_in_phrase == 0 && self.rand01() < self.gravity {
            return 0;
        }
        let mut weights = [0.0f32; STATES];
        if let Some(ref mat) = self.custom_matrix {
            let row = self.cur_state * STATES;
            weights.copy_from_slice(&mat[row..row + STATES]);
        } else {
            for (next, w) in weights.iter_mut().enumerate() {
                let dist = (next as i32 - self.cur_state as i32).abs();
                let step_w = match dist {
                    0 => 0.15,
                    1 => 1.0 + 2.5 * self.step_bias,
                    2 => 0.65 + 0.6 * self.step_bias,
                    _ => (1.0 - 0.8 * self.step_bias).max(0.08),
                };
                let tonal_w = match next {
                    0 | 7 => 1.0 + self.gravity * 1.4,
                    4 => 1.0 + self.gravity * 0.9,
                    2 => 1.0 + self.gravity * 0.4,
                    _ => 1.0,
                };
                *w = step_w * tonal_w;
            }
        }
        let total: f32 = weights.iter().sum();
        if total <= 1e-6 {
            return 0;
        }
        let mut r = self.rand01() * total;
        for (idx, &w) in weights.iter().enumerate() {
            r -= w;
            if r <= 0.0 {
                return idx;
            }
        }
        STATES - 1
    }

    pub fn process_block(
        &mut self,
        frames: usize,
        transport: TransportState,
        mut pitch_cv: Option<&mut [f32]>,
        mut gate_cv: Option<&mut [f32]>,
    ) {
        let host_follow_stopped = !self.free_run && transport.valid && !transport.playing;
        if !self.play || host_follow_stopped {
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

        let follow_host = !self.free_run && transport.valid && transport.playing;
        let bpm = if follow_host && transport.tempo_bpm > 1.0 {
            transport.tempo_bpm
        } else {
            self.tempo_bpm as f64
        };
        let step_beats = division_beats(self.division);
        let block_beats = (bpm / 60.0) * (frames as f64 / self.sample_rate as f64);
        let cur_beat = if follow_host {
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
            self.step_in_phrase = (step as usize) % self.phrase_len.max(1);
            if self.rand01() >= self.rest_prob {
                self.cur_state = self.pick_next_state();
                let note = degree_to_midi(
                    self.root,
                    self.scale,
                    self.base_octave,
                    self.cur_state as i32,
                );
                let vel = if self.step_in_phrase == 0 {
                    112
                } else {
                    88 + (self.rand01() * 20.0) as u8
                };
                if let Some(prev) = self.sounding_note.take() {
                    self.push(EventKind::NoteOff {
                        channel: 0,
                        note: prev,
                    });
                }
                self.cur_pitch_cv = midi_to_cv_1voct(note);
                self.sounding_note = Some(note);
                self.gate_rem = step_beats * 0.65;
                self.push(EventKind::NoteOn {
                    channel: 0,
                    note,
                    velocity: vel.min(127),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_restores_rng_state_and_clears_queue_deterministically() {
        let sr = 48_000.0f32;
        let run = |mm: &mut MarkovMelody| -> (Vec<EventKind>, Vec<f32>, Vec<f32>) {
            let mut events = Vec::new();
            let mut pitch_all = Vec::new();
            let mut gate_all = Vec::new();
            let mut buf = [(0usize, EventKind::AllNotesOff); 16];
            for _ in 0..64 {
                let mut p = [0.0f32; 256];
                let mut g = [0.0f32; 256];
                mm.process_block(256, TransportState::inactive(), Some(&mut p), Some(&mut g));
                let n = mm.drain_midi_output(&mut buf);
                for &(_, ev) in &buf[..n] {
                    events.push(ev);
                }
                pitch_all.extend_from_slice(&p);
                gate_all.extend_from_slice(&g);
            }
            (events, pitch_all, gate_all)
        };

        let mut mm = MarkovMelody::new(sr);
        let first = run(&mut mm);
        assert!(!first.0.is_empty());

        // Leave undrained queue items and active sounding state before reset.
        mm.process_block(256, TransportState::inactive(), None, None);
        mm.reset();
        let mut leftover = [(0usize, EventKind::AllNotesOff); 16];
        assert_eq!(mm.drain_midi_output(&mut leftover), 0);

        let second = run(&mut mm);
        assert_eq!(first.0, second.0);
        assert_eq!(first.1, second.1);
        assert_eq!(first.2, second.2);
    }

    #[test]
    fn stopped_host_emits_zero_events_in_follow_mode_but_runs_in_free_run() {
        let sr = 48_000.0f32;
        let stopped_host = TransportState {
            playing: false,
            tempo_bpm: 120.0,
            ppq_position: 0.0,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
            valid: true,
        };

        // Host-follow mode (default): valid stopped host must emit zero events.
        let mut follow = MarkovMelody::new(sr);
        assert!(follow.set_parameter(PARAM_REST_PROB, 0.0));
        let mut buf = [(0usize, EventKind::AllNotesOff); 16];
        for _ in 0..16 {
            let mut p = [0.0f32; 128];
            let mut g = [0.0f32; 128];
            follow.process_block(128, stopped_host, Some(&mut p), Some(&mut g));
            assert_eq!(
                follow.drain_midi_output(&mut buf),
                0,
                "stopped host in follow mode must emit zero MIDI events"
            );
            assert!(g.iter().all(|&v| v == 0.0));
        }

        // Free-run mode explicitly ignores host stop and emits notes on internal clock.
        let mut free = MarkovMelody::new(sr);
        assert!(free.set_parameter(PARAM_REST_PROB, 0.0));
        free.set_free_run(true);
        let mut p = [0.0f32; 128];
        let mut g = [0.0f32; 128];
        free.process_block(128, stopped_host, Some(&mut p), Some(&mut g));
        let n = free.drain_midi_output(&mut buf);
        assert!(
            buf[..n]
                .iter()
                .any(|&(_, ev)| matches!(ev, EventKind::NoteOn { .. })),
            "free-run mode must still emit attacks when host is stopped"
        );
    }
}
