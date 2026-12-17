//! Diatonic, modal & extended harmonic chord & voice-leading engine (`manifold/chord-engine`).
//!
//! Converts incoming single MIDI notes into rich voiced chords (Triad, 7th, 9th,
//! Sus2/4, Quartal, Drop-2, Power/Octave) in any root + scale, with optional
//! smooth voice-leading (minimal pitch-center jump from the previous chord),
//! inversions, and zero stuck notes on release!

use manifold_node::EventKind;

use crate::scales::scale_degrees;

pub const PARAM_ROOT: u32 = 0; // 0..11
pub const PARAM_SCALE: u32 = 1; // 0..7
pub const PARAM_VOICING: u32 = 2; // 0=Triad, 1=Seventh, 2=Ninth, 3=Sus4, 4=Quartal, 5=Drop2, 6=PowerOct
pub const PARAM_INVERSION: u32 = 3; // 0..3
pub const PARAM_VOICE_LEAD: u32 = 4; // 0/1
pub const PARAM_SPREAD_OCT: u32 = 5; // 0..2
pub const PARAM_VEL_SPREAD: u32 = 6; // 0..1

const MAX_CHORD_VOICES: usize = 5;
const MAX_HELD_KEYS: usize = 16;

#[derive(Clone, Copy, Default)]
struct HeldChord {
    active: bool,
    trigger_note: u8,
    channel: u8,
    notes: [u8; MAX_CHORD_VOICES],
    count: usize,
}

pub struct ChordEngine {
    root: u8,
    scale: u32,
    voicing: u32,
    inversion: u32,
    voice_lead: bool,
    spread_oct: u32,
    vel_spread: f32,

    last_center: f32,
    held: [HeldChord; MAX_HELD_KEYS],
    queue: [EventKind; 32],
    q_len: usize,
}

impl Default for ChordEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl ChordEngine {
    pub fn new() -> Self {
        Self {
            root: 0,
            scale: 2,   // Natural Minor
            voicing: 1, // Seventh
            inversion: 0,
            voice_lead: true,
            spread_oct: 0,
            vel_spread: 0.18,
            last_center: 64.0,
            held: [HeldChord::default(); MAX_HELD_KEYS],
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

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_ROOT => self.root = value.round().clamp(0.0, 11.0) as u8,
            PARAM_SCALE => self.scale = value.round().clamp(0.0, 7.0) as u32,
            PARAM_VOICING => self.voicing = value.round().clamp(0.0, 6.0) as u32,
            PARAM_INVERSION => self.inversion = value.round().clamp(0.0, 3.0) as u32,
            PARAM_VOICE_LEAD => self.voice_lead = value >= 0.5,
            PARAM_SPREAD_OCT => self.spread_oct = value.round().clamp(0.0, 2.0) as u32,
            PARAM_VEL_SPREAD => self.vel_spread = value.clamp(0.0, 1.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_ROOT => self.root as f32,
            PARAM_SCALE => self.scale as f32,
            PARAM_VOICING => self.voicing as f32,
            PARAM_INVERSION => self.inversion as f32,
            PARAM_VOICE_LEAD => f32::from(self.voice_lead),
            PARAM_SPREAD_OCT => self.spread_oct as f32,
            PARAM_VEL_SPREAD => self.vel_spread,
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        for slot in &mut self.held {
            if slot.active {
                for &n in &slot.notes[..slot.count] {
                    if self.q_len < self.queue.len() {
                        self.queue[self.q_len] = EventKind::NoteOff {
                            channel: slot.channel,
                            note: n,
                        };
                        self.q_len += 1;
                    }
                }
                slot.active = false;
            }
        }
    }

    fn build_chord(&mut self, trigger_note: u8) -> ([u8; MAX_CHORD_VOICES], usize) {
        let degs = scale_degrees(self.scale);
        let dlen = degs.len();
        let rel = (trigger_note as i32 - self.root as i32).rem_euclid(12) as u8;
        let oct_base = trigger_note as i32 - rel as i32;

        // Snap trigger pitch to nearest scale degree
        let mut best_deg = 0usize;
        let mut best_dist = 99i32;
        for (i, &d) in degs.iter().enumerate() {
            let dist = (d as i32 - rel as i32).abs();
            if dist < best_dist {
                best_dist = dist;
                best_deg = i;
            }
        }

        // Stack scale-degree offsets for the requested voicing
        let offsets: &[usize] = match self.voicing {
            0 => &[0, 2, 4],       // Triad
            1 => &[0, 2, 4, 6],    // Seventh
            2 => &[0, 2, 4, 6, 8], // Ninth
            3 => &[0, 3, 4],       // Sus4
            4 => &[0, 3, 6, 9],    // Quartal
            5 => &[0, 2, 4, 6],    // Drop-2 (applied below)
            _ => &[0, 4, 7],       // Power + Octave
        };

        let mut notes = [0i32; MAX_CHORD_VOICES];
        let count = offsets.len().min(MAX_CHORD_VOICES);
        for (k, &off) in offsets.iter().take(count).enumerate() {
            let deg_idx = best_deg + off;
            let extra_oct = (deg_idx / dlen) as i32;
            let semi = degs[deg_idx % dlen] as i32;
            notes[k] = oct_base + extra_oct * 12 + semi;
        }

        // Apply inversion
        for _ in 0..(self.inversion as usize).min(count) {
            notes[0] += 12;
            notes[..count].sort_unstable();
        }

        // Drop-2: drop second-highest voice down an octave
        if self.voicing == 5 && count >= 4 {
            notes[count - 2] -= 12;
            notes[..count].sort_unstable();
        }

        // Optional voice leading: fold upper voices into octave nearest `last_center`
        if self.voice_lead && count >= 3 {
            let target = self.last_center;
            for n in notes[1..count].iter_mut() {
                while (*n as f32) - target > 6.5 {
                    *n -= 12;
                }
                while target - (*n as f32) > 6.5 {
                    *n += 12;
                }
            }
            notes[..count].sort_unstable();
        }

        // Optional spread: lift alternating voices
        if self.spread_oct > 0 && count >= 3 {
            for (k, n) in notes[..count].iter_mut().enumerate() {
                if k % 2 == 1 {
                    *n += 12 * (self.spread_oct as i32);
                }
            }
        }

        let mut out = [60u8; MAX_CHORD_VOICES];
        let mut center_sum = 0.0f32;
        for (k, &n) in notes[..count].iter().enumerate() {
            let clamped = n.clamp(0, 127) as u8;
            out[k] = clamped;
            center_sum += clamped as f32;
        }
        if count > 0 {
            self.last_center = center_sum / (count as f32);
        }
        (out, count)
    }

    pub fn send_event(&mut self, event: EventKind) {
        match event {
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } => {
                if velocity == 0 {
                    self.release_trigger(channel, note);
                    return;
                }
                self.release_trigger(channel, note);
                let (chord, count) = self.build_chord(note);
                for (k, &cn) in chord[..count].iter().enumerate() {
                    let v_scale = 1.0 - (k as f32 / count.max(1) as f32) * self.vel_spread * 0.35;
                    let vel = ((velocity as f32) * v_scale).round().clamp(1.0, 127.0) as u8;
                    self.push(EventKind::NoteOn {
                        channel,
                        note: cn,
                        velocity: vel,
                    });
                }
                if let Some(slot) = self.held.iter_mut().find(|s| !s.active) {
                    *slot = HeldChord {
                        active: true,
                        trigger_note: note,
                        channel,
                        notes: chord,
                        count,
                    };
                }
            }
            EventKind::NoteOff { channel, note } => {
                self.release_trigger(channel, note);
            }
            EventKind::AllNotesOff => {
                self.reset();
                self.push(EventKind::AllNotesOff);
            }
            other => self.push(other),
        }
    }

    fn release_trigger(&mut self, channel: u8, note: u8) {
        for slot in &mut self.held {
            if slot.active && slot.trigger_note == note && slot.channel == channel {
                for &cn in &slot.notes[..slot.count] {
                    if self.q_len < self.queue.len() {
                        self.queue[self.q_len] = EventKind::NoteOff { channel, note: cn };
                        self.q_len += 1;
                    }
                }
                slot.active = false;
            }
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
}
