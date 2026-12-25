//! Prepared A/B patterns share the existing MIDI clip's fixed store, event
//! queue and note owners. Only this resource path reserves half per slot.
use super::{ClipNote, MAX_NOTES, MidiClip};

pub(super) const SLOT_CAPACITY: usize = MAX_NOTES / 2;

fn valid(length: f32, words: &[f32]) -> bool {
    (0.5..=1024.0).contains(&length)
        && words.len().is_multiple_of(5)
        && words.len() <= SLOT_CAPACITY * 5
        && words.as_chunks::<5>().0.iter().all(|row| {
            (0.0..length).contains(&row[0])
                && (0.02..=256.0).contains(&row[1])
                && (0.0..=127.0).contains(&row[2])
                && row[2].fract() == 0.0
                && (1.0..=127.0).contains(&row[3])
                && row[3].fract() == 0.0
                && (0.0..=1.0).contains(&row[4])
        })
}

impl MidiClip {
    fn store_pattern(&mut self, slot: usize, length: f32, words: &[f32]) {
        let start = slot * SLOT_CAPACITY;
        for (i, row) in words.as_chunks::<5>().0.iter().enumerate() {
            self.notes[start + i] = ClipNote {
                beat: row[0],
                duration: row[1],
                note: row[2] as u8,
                velocity: row[3] as u8,
                prob: row[4],
            };
        }
        self.pattern_lengths[slot] = f64::from(length);
        self.pattern_counts[slot] = words.len() / 5;
    }

    /// Install both slots before playback, or refresh only the inactive slot
    /// between blocks. Validate every word before replacing any notes.
    pub fn receive_patterns(&mut self, meta: &[f32], data: &[f32]) -> bool {
        match *meta {
            [1.0, quantum, length_a, length_b, count_a] => {
                if self.was_playing
                    || !(0.125..=1024.0).contains(&quantum)
                    || !(0.0..=SLOT_CAPACITY as f32).contains(&count_a)
                    || count_a.fract() != 0.0
                {
                    return false;
                }
                let split = count_a as usize * 5;
                if split > data.len() {
                    return false;
                }
                let (a, b) = data.split_at(split);
                if !valid(length_a, a) || !valid(length_b, b) {
                    return false;
                }
                self.store_pattern(0, length_a, a);
                self.store_pattern(1, length_b, b);
                self.quantum = f64::from(quantum);
                self.origin = 0.0;
                self.active_pattern = 0;
                self.preset = 0;
                self.note_count = 0;
                true
            }
            [2.0, slot, length] if self.quantum > 0.0 && (slot == 0.0 || slot == 1.0) => {
                let index = slot as usize;
                if (self.was_playing && index == self.active_pattern) || !valid(length, data) {
                    return false;
                }
                self.store_pattern(index, length, data);
                true
            }
            _ => false,
        }
    }

    /// Playing slot and pending-change flag. The parameter reports the request.
    pub fn pattern_status(&self) -> Option<(usize, bool)> {
        (self.quantum > 0.0).then_some((
            self.active_pattern,
            self.active_pattern != self.requested_pattern,
        ))
    }
}
