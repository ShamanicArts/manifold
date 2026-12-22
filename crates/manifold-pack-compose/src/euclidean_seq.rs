//! Bjorklund Euclidean rhythm generator (`manifold/euclidean-seq`).
//!
//! Computes exact maximally even Euclidean hit patterns `E(pulses, steps)` with
//! rotation, probabilistic hit gating, downbeat accent, swing, and host-PPQ sync.
//! Emits both MIDI notes (`drain_midi_output`) and Gate/Velocity CV outputs!

use manifold_node::{EventKind, TransportState};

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

pub const MAX_STEPS: usize = 32;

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

/// Clockwise screen-space angle in radians (Y-down, `-PI/2` = 12 o'clock) for
/// zero-based `step` on an `steps`-step Euclidean ring (`phase = (step % n) / n` in `[0, 1)`).
pub fn euclidean_step_angle_rad(step: usize, steps: usize) -> f32 {
    let n = steps.clamp(1, MAX_STEPS);
    let phase = (step % n) as f32 / n as f32;
    -std::f32::consts::FRAC_PI_2 + phase * std::f32::consts::TAU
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
    gate_remaining_beats: f64,
    cur_vel_cv: f32,
    queue: [EventKind; 16],
    q_len: usize,
    rng: u32,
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
            gate_remaining_beats: 0.0,
            cur_vel_cv: 0.0,
            queue: [EventKind::AllNotesOff; 16],
            q_len: 0,
            rng: 0x517C_C1B7,
        };
        s.rebuild_pattern();
        s
    }

    fn rebuild_pattern(&mut self) {
        compute_euclidean(self.steps, self.pulses, self.rotation, &mut self.pattern);
    }

    #[inline]
    fn push(&mut self, ev: EventKind) {
        if self.q_len < self.queue.len() {
            self.queue[self.q_len] = ev;
            self.q_len += 1;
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
        self.gate_remaining_beats = 0.0;
        self.cur_vel_cv = 0.0;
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
            if self.gate_remaining_beats <= 0.0
                && let Some(n) = self.sounding_note.take()
            {
                self.push(EventKind::NoteOff {
                    channel: 0,
                    note: n,
                });
            }
        }

        // Apply swing delay on odd steps
        let raw_step = (cur_beat / step_beats).floor() as i64;
        let step_frac = (cur_beat / step_beats) - raw_step as f64;
        let effective_step = if (raw_step & 1) != 0 && step_frac < (self.swing as f64) * 0.45 {
            raw_step - 1
        } else {
            raw_step
        };

        if effective_step != self.last_step && effective_step >= 0 {
            self.last_step = effective_step;
            let idx = (effective_step as usize) % self.steps;
            if self.pattern[idx] && (self.probability >= 0.999 || self.rand01() <= self.probability)
            {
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
