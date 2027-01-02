//! Prepared multi-slot (`2..=16`) patterns share the existing MIDI clip's fixed
//! `MAX_NOTES` store, event queue, and note owners (`slot_capacity = MAX_NOTES / slots`).
use super::{ClipNote, MAX_PATTERN_SLOTS, MidiClip};

fn valid(length: f32, words: &[f32], slot_capacity: usize) -> bool {
    (0.5..=1024.0).contains(&length)
        && words.len().is_multiple_of(5)
        && words.len() <= slot_capacity * 5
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
    pub(super) fn store_pattern(&mut self, slot: usize, length: f32, words: &[f32]) {
        let start = slot * self.slot_capacity;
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

    /// Install an initial bank before playback (v1 A/B or v3 multi-slot), or refresh
    /// any inactive slot (`0..slot_count`) between blocks. Validate every word before
    /// replacing any notes.
    pub fn receive_patterns(&mut self, meta: &[f32], data: &[f32]) -> bool {
        let cap = self.slot_capacity;
        match *meta {
            [1.0, quantum, length_a, length_b, count_a] => {
                if self.was_playing
                    || !(0.125..=1024.0).contains(&quantum)
                    || !(0.0..=cap as f32).contains(&count_a)
                    || count_a.fract() != 0.0
                {
                    return false;
                }
                let split = count_a as usize * 5;
                if split > data.len() {
                    return false;
                }
                let (a, b) = data.split_at(split);
                if !valid(length_a, a, cap) || !valid(length_b, b, cap) {
                    return false;
                }
                self.store_pattern(0, length_a, a);
                self.store_pattern(1, length_b, b);
                let silent_len = f64::from(quantum).max(0.5);
                for i in 2..self.slot_count {
                    self.pattern_counts[i] = 0;
                    self.pattern_lengths[i] = silent_len;
                }
                self.quantum = f64::from(quantum);
                self.origin = 0.0;
                self.active_pattern = 0;
                if self.requested_pattern >= 2 {
                    self.requested_pattern = 0;
                }
                self.preset = 0;
                self.note_count = 0;
                true
            }
            [2.0, slot, length]
                if self.quantum > 0.0
                    && slot.is_finite()
                    && slot.fract() == 0.0
                    && slot >= 0.0
                    && (slot as usize) < self.slot_count =>
            {
                let index = slot as usize;
                if (self.was_playing && index == self.active_pattern) || !valid(length, data, cap) {
                    return false;
                }
                self.store_pattern(index, length, data);
                true
            }
            [3.0, quantum, count_f, ref rest @ ..] => {
                if self.was_playing
                    || !(0.125..=1024.0).contains(&quantum)
                    || !count_f.is_finite()
                    || count_f.fract() != 0.0
                {
                    return false;
                }
                let count = count_f as usize;
                if count < 2
                    || count > self.slot_count
                    || count > MAX_PATTERN_SLOTS
                    || rest.len() != count * 2
                {
                    return false;
                }
                let mut offset = 0usize;
                for i in 0..count {
                    let length = rest[i * 2];
                    let notes_f = rest[i * 2 + 1];
                    if !notes_f.is_finite()
                        || notes_f.fract() != 0.0
                        || !(0.0..=cap as f32).contains(&notes_f)
                    {
                        return false;
                    }
                    let words_len = notes_f as usize * 5;
                    if offset + words_len > data.len()
                        || !valid(length, &data[offset..offset + words_len], cap)
                    {
                        return false;
                    }
                    offset += words_len;
                }
                if offset != data.len() {
                    return false;
                }
                let mut write_off = 0usize;
                for i in 0..count {
                    let length = rest[i * 2];
                    let words_len = rest[i * 2 + 1] as usize * 5;
                    self.store_pattern(i, length, &data[write_off..write_off + words_len]);
                    write_off += words_len;
                }
                let silent_len = f64::from(quantum).max(0.5);
                for i in count..self.slot_count {
                    self.pattern_counts[i] = 0;
                    self.pattern_lengths[i] = silent_len;
                }
                self.quantum = f64::from(quantum);
                self.origin = 0.0;
                self.active_pattern = 0;
                if self.requested_pattern >= count {
                    self.requested_pattern = 0;
                }
                self.preset = 0;
                self.note_count = 0;
                true
            }
            _ => false,
        }
    }

    /// Load a single pattern slot via `CMD_LOAD_PATTERN_SLOT` (`[slot, length, quantum_or_0, ...notes]`).
    pub fn load_pattern_slot_command(&mut self, args: &[f32]) -> bool {
        if args.len() < 3 || !args[..3].iter().all(|v| v.is_finite()) {
            return false;
        }
        let slot_f = args[0];
        if slot_f.fract() != 0.0 || slot_f < 0.0 || (slot_f as usize) >= self.slot_count {
            return false;
        }
        let index = slot_f as usize;
        if self.was_playing && self.quantum > 0.0 && index == self.active_pattern {
            return false;
        }
        let length = args[1];
        let quantum_arg = args[2];
        let words = &args[3..];
        if !valid(length, words, self.slot_capacity) {
            return false;
        }
        if quantum_arg > 0.0 {
            if !(0.125..=1024.0).contains(&quantum_arg) {
                return false;
            }
            if self.quantum <= 0.0 {
                self.quantum = f64::from(quantum_arg);
                self.origin = 0.0;
                self.active_pattern = index;
                self.requested_pattern = index;
            }
        } else if self.quantum <= 0.0 {
            self.quantum = f64::from(length);
            self.origin = 0.0;
            self.active_pattern = index;
            self.requested_pattern = index;
        }
        self.store_pattern(index, length, words);
        self.preset = 0;
        self.note_count = 0;
        true
    }

    /// Playing slot and pending-change flag. The parameter reports the request.
    pub fn pattern_status(&self) -> Option<(usize, bool)> {
        (self.quantum > 0.0).then_some((
            self.active_pattern,
            self.active_pattern != self.requested_pattern,
        ))
    }

    /// Pending target slot when a quantized switch is queued, else `None`.
    pub fn pending_pattern_slot(&self) -> Option<usize> {
        (self.quantum > 0.0 && self.active_pattern != self.requested_pattern)
            .then_some(self.requested_pattern)
    }
}
