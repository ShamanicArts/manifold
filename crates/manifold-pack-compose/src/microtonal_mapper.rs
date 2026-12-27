//! Scala & non-Western microtonal pitch engine (`manifold/microtonal-mapper`).
//!
//! Converts incoming MIDI notes into exact microtonal frequencies (`freqHz` CV)
//! AND MPE-ready per-note channel-rotated MIDI (`PitchBend` + `NoteOn`) so ANY
//! Manifold synthesizer (monophonic or polyphonic) becomes microtonal!
//!
//! Built-in tunings (`tuning = 0..7`):
//! - 0: 12-TET (standard equal temperament)
//! - 1: 5-Limit Just Intonation (pure harmonic ratios)
//! - 2: Pythagorean (3-limit pure fifths)
//! - 3: 19-TET (19 equal divisions of the octave)
//! - 4: 24-TET (Arabic Maqam quarter-tone tuning)
//! - 5: 31-TET (quarter-comma meantone perfection)
//! - 6: Bohlen-Pierce (13 equal divisions of the tritave 3:1!)
//! - 7: Slendro (5-tone Javanese Gamelan equidistant pentatonic)
//!
//! Custom Scala cent tables can also be uploaded via `apply_command(1, [cents..., period_cents])`.

use manifold_node::EventKind;

pub const PARAM_TUNING: u32 = 0; // 0..7
pub const PARAM_REF_NOTE: u32 = 1; // 0..127 (default 69 = A4)
pub const PARAM_REF_HZ: u32 = 2; // 392..466 Hz (default 440 Hz)
pub const PARAM_BEND_RANGE: u32 = 3; // 1..48 semitones (default 48 for MPE, 2 for standard)
pub const PARAM_MPE_ROTATE: u32 = 4; // 0=single ch, 1=rotate MPE member channels 1..15

pub const CMD_SET_CENTS: u32 = 1;
const MAX_SCALE_DEGREES: usize = 64;

const JUST_5_CENTS: &[f32] = &[
    0.0, 111.731, 203.910, 315.641, 386.314, 498.045, 590.224, 701.955, 813.686, 884.359, 996.090,
    1088.269,
];
const PYTHAGOREAN_CENTS: &[f32] = &[
    0.0, 90.225, 203.910, 294.135, 407.820, 498.045, 611.730, 701.955, 792.180, 905.865, 996.090,
    1109.775,
];
const SLENDRO_CENTS: &[f32] = &[0.0, 240.0, 480.0, 720.0, 960.0];

pub struct MicrotonalMapper {
    tuning: u32,
    ref_note: i32,
    ref_hz: f32,
    bend_range: f32,
    mpe_rotate: bool,

    custom_cents: [f32; MAX_SCALE_DEGREES],
    custom_len: usize,
    custom_period: f32,

    next_mpe_ch: u8,
    note_channel: [u8; 128],
    note_mapped: [u8; 128],
    note_active: [bool; 128],
    cur_freq_hz: f32,
    cur_gate: f32,
    queue: [EventKind; 32],
    q_len: usize,
}

impl Default for MicrotonalMapper {
    fn default() -> Self {
        Self::new()
    }
}

impl MicrotonalMapper {
    pub fn new() -> Self {
        Self {
            tuning: 1, // 5-Limit Just Intonation
            ref_note: 69,
            ref_hz: 440.0,
            bend_range: 48.0,
            mpe_rotate: true,
            custom_cents: [0.0; MAX_SCALE_DEGREES],
            custom_len: 0,
            custom_period: 1200.0,
            next_mpe_ch: 1,
            note_channel: [0; 128],
            note_mapped: [0; 128],
            note_active: [false; 128],
            cur_freq_hz: 440.0,
            cur_gate: 0.0,
            queue: [EventKind::AllNotesOff; 32],
            q_len: 0,
        }
    }

    #[inline]
    fn push(&mut self, ev: EventKind) {
        if self.q_len < self.queue.len() {
            self.queue[self.q_len] = ev;
            self.q_len += 1;
        }
    }

    /// Compute exact frequency in Hz for a MIDI note under the active tuning!
    pub fn note_to_hz(&self, note: u8) -> f32 {
        let delta = note as i32 - self.ref_note;
        if self.custom_len > 0 {
            let n = self.custom_len as i32;
            let oct = delta.div_euclid(n) as f32;
            let idx = delta.rem_euclid(n) as usize;
            let cents = oct * self.custom_period + self.custom_cents[idx];
            return self.ref_hz * 2.0_f32.powf(cents / 1200.0);
        }
        let cents = match self.tuning {
            0 => delta as f32 * 100.0, // 12-TET
            1 => {
                let oct = delta.div_euclid(12) as f32;
                let idx = delta.rem_euclid(12) as usize;
                oct * 1200.0 + JUST_5_CENTS[idx]
            }
            2 => {
                let oct = delta.div_euclid(12) as f32;
                let idx = delta.rem_euclid(12) as usize;
                oct * 1200.0 + PYTHAGOREAN_CENTS[idx]
            }
            3 => delta as f32 * (1200.0 / 19.0),   // 19-TET
            4 => delta as f32 * 50.0,              // 24-TET quarter-tone
            5 => delta as f32 * (1200.0 / 31.0),   // 31-TET meantone
            6 => delta as f32 * (1901.955 / 13.0), // Bohlen-Pierce (tritave 3:1 / 13)
            _ => {
                let oct = delta.div_euclid(5) as f32;
                let idx = delta.rem_euclid(5) as usize;
                oct * 1200.0 + SLENDRO_CENTS[idx]
            }
        };
        (self.ref_hz * 2.0_f32.powf(cents / 1200.0)).clamp(16.0, 20_000.0)
    }

    pub fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        if opcode != CMD_SET_CENTS || args.len() < 2 {
            return false;
        }
        let period = *args.last().unwrap();
        if !period.is_finite() || period <= 10.0 {
            return false;
        }
        let degrees = (args.len() - 1).min(MAX_SCALE_DEGREES);
        for (dst, &c) in self.custom_cents.iter_mut().zip(args).take(degrees) {
            *dst = if c.is_finite() { c } else { 0.0 };
        }
        self.custom_len = degrees;
        self.custom_period = period;
        true
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_TUNING => {
                self.tuning = value.round().clamp(0.0, 7.0) as u32;
                self.custom_len = 0;
            }
            PARAM_REF_NOTE => self.ref_note = value.round().clamp(0.0, 127.0) as i32,
            PARAM_REF_HZ => self.ref_hz = value.clamp(392.0, 466.0),
            PARAM_BEND_RANGE => self.bend_range = value.clamp(1.0, 48.0),
            PARAM_MPE_ROTATE => self.mpe_rotate = value >= 0.5,
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_TUNING => self.tuning as f32,
            PARAM_REF_NOTE => self.ref_note as f32,
            PARAM_REF_HZ => self.ref_hz,
            PARAM_BEND_RANGE => self.bend_range,
            PARAM_MPE_ROTATE => f32::from(self.mpe_rotate),
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        self.note_active = [false; 128];
        self.cur_gate = 0.0;
        self.next_mpe_ch = 1;
        self.push(EventKind::AllNotesOff);
    }

    fn release_note(&mut self, note: u8) {
        let idx = (note & 0x7F) as usize;
        let ch = self.note_channel[idx];
        let out_note = if self.note_active[idx] {
            self.note_mapped[idx]
        } else {
            let hz = self.note_to_hz(note);
            (69.0 + 12.0 * (hz / 440.0).log2())
                .round()
                .clamp(0.0, 127.0) as u8
        };
        self.note_active[idx] = false;
        self.cur_gate = if self.note_active.iter().any(|&a| a) {
            1.0
        } else {
            0.0
        };
        self.push(EventKind::NoteOff {
            channel: ch,
            note: out_note,
        });
    }

    pub fn send_event(&mut self, event: EventKind) {
        match event {
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } => {
                if velocity == 0 {
                    self.release_note(note);
                    return;
                }
                let idx = (note & 0x7F) as usize;
                if self.note_active[idx] {
                    self.release_note(note);
                }
                let hz = self.note_to_hz(note);
                self.cur_freq_hz = hz;
                self.cur_gate = 1.0;

                // Convert target Hz to nearest 12-TET MIDI note + exact 14-bit PitchBend!
                let midi_exact = 69.0 + 12.0 * (hz / 440.0).log2();
                let base_note = midi_exact.round().clamp(0.0, 127.0) as u8;
                let bend_semi = midi_exact - base_note as f32;
                let bend_norm = (bend_semi / self.bend_range.max(1.0)).clamp(-1.0, 1.0);
                let bend_u14 = (8192.0 + bend_norm * 8191.0).round().clamp(0.0, 16383.0) as u16;

                let out_ch = if self.mpe_rotate {
                    let ch = self.next_mpe_ch;
                    self.next_mpe_ch = if ch >= 15 { 1 } else { ch + 1 };
                    ch
                } else {
                    channel
                };
                self.note_channel[idx] = out_ch;
                self.note_mapped[idx] = base_note;
                self.note_active[idx] = true;

                self.push(EventKind::PitchBend {
                    channel: out_ch,
                    value: bend_u14,
                });
                self.push(EventKind::NoteOn {
                    channel: out_ch,
                    note: base_note,
                    velocity,
                });
            }
            EventKind::NoteOff { note, .. } => {
                self.release_note(note);
            }
            EventKind::AllNotesOff => self.reset(),
            EventKind::Panic => {
                self.reset();
                self.push(EventKind::Panic);
            }
            other => self.push(other),
        }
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

    pub fn process_cv(
        &self,
        frames: usize,
        freq_out: Option<&mut [f32]>,
        gate_out: Option<&mut [f32]>,
    ) {
        if let Some(f) = freq_out {
            f[..frames].fill(self.cur_freq_hz);
        }
        if let Some(g) = gate_out {
            g[..frames].fill(self.cur_gate);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn just_intonation_major_third_is_exact_5_over_4_and_bohlen_pierce_tritave_is_3_over_1() {
        let mut m = MicrotonalMapper::new();
        m.set_parameter(PARAM_TUNING, 1.0); // 5-Limit Just
        m.set_parameter(PARAM_REF_NOTE, 60.0);
        m.set_parameter(PARAM_REF_HZ, 440.0);
        // Major third (+4 semitones) = exact 5/4 = 550.0 Hz (vs 12-TET 554.37 Hz!)
        assert!((m.note_to_hz(64) - 550.0).abs() < 0.05);
        // Pure fifth (+7 semitones) = exact 3/2 = 660.0 Hz
        assert!((m.note_to_hz(67) - 660.0).abs() < 0.05);

        // Bohlen-Pierce: +13 steps = exact 3:1 tritave = 1320.0 Hz!
        m.set_parameter(PARAM_TUNING, 6.0);
        assert!((m.note_to_hz(73) - 1320.0).abs() < 0.2);
    }

    #[test]
    fn edo_24_velocity_zero_note_on_releases_mapped_note_identically_to_note_off() {
        let mut m = MicrotonalMapper::new();
        m.set_parameter(PARAM_TUNING, 4.0); // 24-EDO
        m.send_event(EventKind::NoteOn {
            channel: 0,
            note: 81,
            velocity: 100,
        });
        let mut buf = [(0usize, EventKind::AllNotesOff); 16];
        let n = m.drain_midi_output(&mut buf);
        let (on_ch, on_note) = buf[..n]
            .iter()
            .find_map(|&(_, ev)| match ev {
                EventKind::NoteOn { channel, note, .. } => Some((channel, note)),
                _ => None,
            })
            .expect("mapped NoteOn must be emitted");
        assert_eq!(on_note, 75);

        // Velocity-0 NoteOn must release the mapped note 75 on the exact same channel.
        m.send_event(EventKind::NoteOn {
            channel: 0,
            note: 81,
            velocity: 0,
        });
        let n_off = m.drain_midi_output(&mut buf);
        assert_eq!(n_off, 1);
        assert_eq!(
            buf[0].1,
            EventKind::NoteOff {
                channel: on_ch,
                note: 75,
            }
        );

        // Explicit NoteOff produces the exact same mapped release.
        m.send_event(EventKind::NoteOn {
            channel: 0,
            note: 81,
            velocity: 100,
        });
        let n2 = m.drain_midi_output(&mut buf);
        let on_ch2 = buf[..n2]
            .iter()
            .find_map(|&(_, ev)| match ev {
                EventKind::NoteOn {
                    channel, note: 75, ..
                } => Some(channel),
                _ => None,
            })
            .expect("second mapped NoteOn");
        m.send_event(EventKind::NoteOff {
            channel: 0,
            note: 81,
        });
        let n_off2 = m.drain_midi_output(&mut buf);
        assert_eq!(n_off2, 1);
        assert_eq!(
            buf[0].1,
            EventKind::NoteOff {
                channel: on_ch2,
                note: 75,
            }
        );
    }
}
