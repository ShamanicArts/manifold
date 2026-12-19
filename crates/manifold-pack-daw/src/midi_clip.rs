//! Multi-bar polyphonic MIDI pattern / arrangement clip synced to host PPQ.
//!
//! Emits sample-accurate MIDI `NoteOn` / `NoteOff` events via `drain_midi_output`
//! (zero allocations on the audio thread) and tracks all sounding notes so stopping,
//! wrapping, or transposing never leaves stuck notes.
//!
//! Runtime editing via `apply_command(opcode = 1, args)`:
//! `args` is a packed slice of 5-float note tuples `[beat, duration, note, velocity, prob, ...]`
//! (up to 128 notes). Built-in musical presets (`preset = 1..4`) work out of the box.

use manifold_node::{EventKind, TransportState};

pub const PARAM_PLAY: u32 = 0;
pub const PARAM_LENGTH_BEATS: u32 = 1;
pub const PARAM_TEMPO: u32 = 2;
pub const PARAM_SWING: u32 = 3;
pub const PARAM_TRANSPOSE: u32 = 4;
pub const PARAM_VEL_SCALE: u32 = 5;
pub const PARAM_GATE_SCALE: u32 = 6;
pub const PARAM_PRESET: u32 = 7; // 0=Custom, 1=BassGroove, 2=ChordStabs, 3=AcidArp, 4=PolyRhythm

pub const CMD_SET_NOTES: u32 = 1;
const MAX_NOTES: usize = 1024;
const MAX_ACTIVE: usize = 32;
const MAX_QUEUE: usize = 64;

#[derive(Clone, Copy, Default)]
pub struct ClipNote {
    pub beat: f32,
    pub duration: f32,
    pub note: u8,
    pub velocity: u8,
    pub prob: f32,
}

#[derive(Clone, Copy, Default)]
struct ActiveNote {
    active: bool,
    note: u8,
    remaining_beats: f64,
}

pub struct MidiClip {
    sample_rate: f32,
    play: bool,
    length_beats: f32,
    tempo_bpm: f32,
    swing: f32,
    transpose: i32,
    vel_scale: f32,
    gate_scale: f32,
    preset: u32,

    notes: [ClipNote; MAX_NOTES],
    note_count: usize,
    active: [ActiveNote; MAX_ACTIVE],
    out_queue: [EventKind; MAX_QUEUE],
    out_count: usize,

    beat_phase: f64,
    was_playing: bool,
    rng: u32,
}

impl MidiClip {
    pub fn new(sample_rate: f32) -> Self {
        let mut s = Self {
            sample_rate: sample_rate.max(8_000.0),
            play: true,
            length_beats: 4.0,
            tempo_bpm: 120.0,
            swing: 0.0,
            transpose: 0,
            vel_scale: 1.0,
            gate_scale: 1.0,
            preset: 1,
            notes: [ClipNote::default(); MAX_NOTES],
            note_count: 0,
            active: [ActiveNote::default(); MAX_ACTIVE],
            out_queue: [EventKind::AllNotesOff; MAX_QUEUE],
            out_count: 0,
            beat_phase: 0.0,
            was_playing: false,
            rng: 0x1234_5678,
        };
        s.load_preset(1);
        s
    }

    #[inline]
    fn next_rand(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x as f32) / (u32::MAX as f32)
    }

    #[inline]
    fn push_event(&mut self, ev: EventKind) {
        if self.out_count < MAX_QUEUE {
            self.out_queue[self.out_count] = ev;
            self.out_count += 1;
        }
    }

    fn release_all_active(&mut self) {
        for slot in &mut self.active {
            if slot.active {
                let n = slot.note;
                slot.active = false;
                if self.out_count < MAX_QUEUE {
                    self.out_queue[self.out_count] = EventKind::NoteOff {
                        channel: 0,
                        note: n,
                    };
                    self.out_count += 1;
                }
            }
        }
    }

    pub fn load_preset(&mut self, preset: u32) {
        self.note_count = 0;
        let pat: &[(f32, f32, u8, u8)] = match preset {
            // 1: Deep house / synthwave bass groove (4 beats)
            1 => &[
                (0.0, 0.35, 36, 112),
                (0.75, 0.22, 36, 94),
                (1.5, 0.35, 39, 108),
                (2.0, 0.30, 43, 102),
                (2.75, 0.22, 41, 92),
                (3.25, 0.25, 39, 98),
                (3.75, 0.20, 43, 106),
            ],
            // 2: Syncopated minor-9th chord stabs (4 beats)
            2 => &[
                (0.0, 0.45, 55, 96),
                (0.0, 0.45, 60, 100),
                (0.0, 0.45, 63, 98),
                (0.0, 0.45, 67, 94),
                (0.0, 0.45, 70, 90),
                (1.75, 0.35, 58, 92),
                (1.75, 0.35, 62, 95),
                (1.75, 0.35, 65, 94),
                (1.75, 0.35, 70, 92),
                (3.0, 0.55, 56, 98),
                (3.0, 0.55, 60, 102),
                (3.0, 0.55, 63, 100),
                (3.0, 0.55, 67, 96),
            ],
            // 3: 16th-note acid arpeggio (4 beats)
            3 => &[
                (0.0, 0.20, 48, 115),
                (0.25, 0.18, 60, 88),
                (0.5, 0.20, 51, 102),
                (0.75, 0.18, 55, 92),
                (1.0, 0.22, 58, 112),
                (1.25, 0.18, 60, 86),
                (1.5, 0.20, 55, 100),
                (1.75, 0.18, 51, 90),
                (2.0, 0.22, 48, 118),
                (2.25, 0.18, 63, 94),
                (2.5, 0.20, 62, 104),
                (2.75, 0.18, 60, 92),
                (3.0, 0.22, 55, 110),
                (3.25, 0.18, 58, 94),
                (3.5, 0.20, 60, 102),
                (3.75, 0.20, 67, 116),
            ],
            // 4: Melodic polyrhythm (4 beats)
            4 => &[
                (0.0, 0.6, 60, 104),
                (0.0, 0.6, 67, 92),
                (0.75, 0.4, 72, 96),
                (1.5, 0.5, 63, 100),
                (2.25, 0.45, 70, 94),
                (3.0, 0.7, 65, 106),
                (3.0, 0.7, 74, 90),
            ],
            _ => &[],
        };
        for &(beat, duration, note, velocity) in pat.iter().take(MAX_NOTES) {
            self.notes[self.note_count] = ClipNote {
                beat,
                duration,
                note,
                velocity,
                prob: 1.0,
            };
            self.note_count += 1;
        }
    }

    pub fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        if opcode != CMD_SET_NOTES || !args.len().is_multiple_of(5) {
            return false;
        }
        self.preset = 0;
        self.note_count = 0;
        for chunk in args.as_chunks::<5>().0.iter().take(MAX_NOTES) {
            if !chunk.iter().all(|v| v.is_finite()) {
                continue;
            }
            self.notes[self.note_count] = ClipNote {
                beat: chunk[0].max(0.0),
                duration: chunk[1].clamp(0.02, 256.0),
                note: chunk[2].round().clamp(0.0, 127.0) as u8,
                velocity: chunk[3].round().clamp(1.0, 127.0) as u8,
                prob: chunk[4].clamp(0.0, 1.0),
            };
            self.note_count += 1;
        }
        true
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_PLAY => self.play = value >= 0.5,
            PARAM_LENGTH_BEATS => self.length_beats = value.clamp(0.5, 1024.0),
            PARAM_TEMPO => self.tempo_bpm = value.clamp(40.0, 240.0),
            PARAM_SWING => self.swing = value.clamp(0.0, 0.75),
            PARAM_TRANSPOSE => self.transpose = value.round().clamp(-24.0, 24.0) as i32,
            PARAM_VEL_SCALE => self.vel_scale = value.clamp(0.0, 2.0),
            PARAM_GATE_SCALE => self.gate_scale = value.clamp(0.1, 2.0),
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
            PARAM_LENGTH_BEATS => self.length_beats,
            PARAM_TEMPO => self.tempo_bpm,
            PARAM_SWING => self.swing,
            PARAM_TRANSPOSE => self.transpose as f32,
            PARAM_VEL_SCALE => self.vel_scale,
            PARAM_GATE_SCALE => self.gate_scale,
            PARAM_PRESET => self.preset as f32,
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        self.release_all_active();
        self.beat_phase = 0.0;
        self.was_playing = false;
    }

    pub fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        let n = self.out_count.min(out.len());
        for (dst, &ev) in out.iter_mut().zip(&self.out_queue[..n]) {
            *dst = (0, ev);
        }
        if n < self.out_count {
            let rem = self.out_count - n;
            self.out_queue.copy_within(n..self.out_count, 0);
            self.out_count = rem;
        } else {
            self.out_count = 0;
        }
        n
    }

    #[inline]
    fn swung_beat(&self, beat: f32) -> f64 {
        // Apply classic 16th/8th offbeat swing
        let eighth = (beat * 2.0).floor();
        let frac = (beat * 2.0) - eighth;
        let is_off = (eighth as i32) & 1 != 0;
        let offset = if is_off && frac < 0.1 {
            (self.swing as f64) * 0.25
        } else {
            0.0
        };
        (beat as f64) + offset
    }

    pub fn process_block(
        &mut self,
        frames: usize,
        transport: TransportState,
        phase_out: Option<&mut [f32]>,
    ) {
        if !self.play || (transport.valid && !transport.playing) {
            if self.was_playing {
                self.release_all_active();
                self.was_playing = false;
            }
            if let Some(p) = phase_out {
                let len = (self.length_beats as f64).max(0.5);
                let held = if transport.valid {
                    (transport.ppq_position.rem_euclid(len) / len) as f32
                } else {
                    0.0
                };
                p.fill(held);
            }
            return;
        }

        let len = (self.length_beats as f64).max(0.5);
        let bpm = if transport.valid && transport.tempo_bpm > 1.0 {
            transport.tempo_bpm
        } else {
            self.tempo_bpm as f64
        };
        let beats_per_sample = (bpm / 60.0) / (self.sample_rate as f64);
        let block_beats = beats_per_sample * (frames as f64);

        let start_beat = if transport.valid && transport.playing {
            transport.ppq_position.rem_euclid(len)
        } else {
            self.beat_phase
        };
        let end_beat = start_beat + block_beats;
        let wrapped = end_beat >= len;

        // Tick down active notes and emit NoteOff when their gate expires
        for i in 0..MAX_ACTIVE {
            if self.active[i].active {
                self.active[i].remaining_beats -= block_beats;
                if self.active[i].remaining_beats <= 0.0 {
                    let note = self.active[i].note;
                    self.active[i].active = false;
                    self.push_event(EventKind::NoteOff { channel: 0, note });
                }
            }
        }

        // Fire notes whose swung onset lies in [start_beat, end_beat) (including beat 0 on start)
        let first_block = !self.was_playing;
        self.was_playing = true;
        let count = self.note_count;
        for idx in 0..count {
            let n = self.notes[idx];
            let pos = self.swung_beat(n.beat).rem_euclid(len);
            let hit = if first_block && start_beat < 1e-6 && pos < 1e-6 {
                true
            } else if !wrapped {
                pos >= start_beat && pos < end_beat
            } else {
                pos >= start_beat || pos < (end_beat - len)
            };
            if hit && (n.prob >= 0.999 || self.next_rand() <= n.prob) {
                let pitched = (n.note as i32 + self.transpose).clamp(0, 127) as u8;
                let vel = ((n.velocity as f32) * self.vel_scale)
                    .round()
                    .clamp(1.0, 127.0) as u8;
                let dur = (n.duration as f64) * (self.gate_scale as f64);
                // If same pitch is already active, release it cleanly first
                for slot in &mut self.active {
                    if slot.active && slot.note == pitched {
                        slot.active = false;
                        if self.out_count < MAX_QUEUE {
                            self.out_queue[self.out_count] = EventKind::NoteOff {
                                channel: 0,
                                note: pitched,
                            };
                            self.out_count += 1;
                        }
                    }
                }
                self.push_event(EventKind::NoteOn {
                    channel: 0,
                    note: pitched,
                    velocity: vel,
                });
                if let Some(slot) = self.active.iter_mut().find(|s| !s.active) {
                    *slot = ActiveNote {
                        active: true,
                        note: pitched,
                        remaining_beats: dur.max(0.02),
                    };
                }
            }
        }

        if let Some(p) = phase_out {
            for (i, sample) in p.iter_mut().enumerate().take(frames) {
                let b = (start_beat + beats_per_sample * i as f64).rem_euclid(len);
                *sample = (b / len) as f32;
            }
        }
        self.beat_phase = end_beat.rem_euclid(len);
    }
}
