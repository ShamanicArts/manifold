//! West-Coast Turing Machine probabilistic 16-bit shift-register melody loop (`manifold/turing-machine`).
//!
//! Rotates a 16-bit shift register on every clock step. At `lock = 1.0` the loop
//! repeats identically forever; at `lock = 0.0` bits mutate freely; values in between
//! evolve melodies organically. Quantizes register values into any musical scale and
//! emits MIDI notes + 1V/oct Pitch CV + Gate CV.

use manifold_node::{EventKind, TransportState};

use crate::scales::{degree_to_midi, division_beats, midi_to_cv_1voct, scale_degrees};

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

pub struct TuringMachine {
    sample_rate: f32,
    play: bool,
    lock: f32,
    length: usize,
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
    q_len: usize,
    rng: u32,
}

impl TuringMachine {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate: sample_rate.max(8_000.0),
            play: true,
            lock: 0.85,
            length: 8,
            root: 0,
            scale: 5, // Pentatonic Minor
            base_octave: 3,
            range_oct: 2,
            division: 3,
            tempo_bpm: 120.0,
            gate: 0.55,
            reg: 0b1011_0100_1101_0010,
            beat_phase: 0.0,
            last_step: -1,
            sounding_note: None,
            gate_rem: 0.0,
            cur_pitch_cv: 0.0,
            queue: [EventKind::AllNotesOff; 16],
            q_len: 0,
            rng: 0xFACE_B00C,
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
        self.last_step = -1;
        self.gate_rem = 0.0;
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
            let len = self.length.clamp(2, 16);
            let mut lsb = (self.reg >> (len - 1)) & 1;
            let flip_prob = (1.0 - self.lock) * 0.5;
            if flip_prob > 1e-4 && self.rand01() < flip_prob {
                lsb ^= 1;
            }
            let mask = if len == 16 { 0xFFFF } else { (1u16 << len) - 1 };
            self.reg = ((self.reg << 1) | lsb) & mask;

            // Map low 8 bits of register to quantized scale degree across range_oct
            let deg_count = (scale_degrees(self.scale).len() * self.range_oct as usize).max(1);
            let deg = ((self.reg & 0xFF) as usize * deg_count) / 256;
            let note = degree_to_midi(self.root, self.scale, self.base_octave, deg as i32);
            let vel = 76 + ((self.reg >> 3) & 0x1F) as u8;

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
