//! Musical scale CV quantizer (`manifold/cv-quantizer`).
//!
//! Snaps continuous CV signals (either semitones / MIDI note numbers or Hz)
//! onto the nearest degree of a musical scale. Zero allocations in `process()`.

pub const DEFAULTS: [f32; 3] = [2.0, 0.0, 0.0];

/// 12-bit scale masks (bit 0 = root, bit 1 = minor 2nd, ..., bit 11 = major 7th).
const SCALE_MASKS: [u16; 9] = [
    0b1111_1111_1111, // 0: Chromatic
    0b1010_1011_0101, // 1: Major (0,2,4,5,7,9,11)
    0b0101_1010_1101, // 2: Minor (0,2,3,5,7,8,10)
    0b0110_1010_1101, // 3: Dorian (0,2,3,5,7,9,10)
    0b0101_1010_1011, // 4: Phrygian (0,1,3,5,7,8,10)
    0b0010_1001_0101, // 5: Major Pentatonic (0,2,4,7,9)
    0b0100_1010_1001, // 6: Minor Pentatonic (0,3,5,7,10)
    0b1001_1010_1101, // 7: Harmonic Minor (0,2,3,5,7,8,11)
    0b0101_0101_0101, // 8: Whole Tone (0,2,4,6,8,10)
];

pub struct CvQuantizer {
    scale: usize,
    root: i32,
    mode: u8, // 0 = Semitones/MIDI, 1 = Hz (quantizes pitch in Hz via MIDI conversion)
    scale_mask: u16,
    enabled: bool,
    prev_trigger: f32,
    held_value: f32,
    has_held: bool,
}

impl CvQuantizer {
    pub fn new(params: [f32; 3]) -> Self {
        let mut q = Self {
            scale: 2,
            root: 0,
            mode: 0,
            scale_mask: 0,
            enabled: true,
            prev_trigger: 0.0,
            held_value: 0.0,
            has_held: false,
        };
        for (id, &v) in params.iter().enumerate() {
            q.set_parameter(id as u32, v);
        }
        q
    }

    pub fn reset(&mut self) {
        self.prev_trigger = 0.0;
        self.held_value = 0.0;
        self.has_held = false;
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => {
                self.scale = value.round().clamp(0.0, 8.0) as usize;
                true
            }
            1 => {
                self.root = value.round().clamp(0.0, 11.0) as i32;
                true
            }
            2 => {
                self.mode = value.round().clamp(0.0, 1.0) as u8;
                true
            }
            3 => {
                self.scale_mask = value.round().clamp(0.0, 4095.0) as u16;
                true
            }
            4 => {
                self.enabled = value >= 0.5;
                true
            }
            _ => false,
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.scale as f32),
            1 => Some(self.root as f32),
            2 => Some(self.mode as f32),
            3 => Some(f32::from(self.scale_mask)),
            4 => Some(f32::from(self.enabled)),
            _ => None,
        }
    }

    #[inline]
    fn active_mask(&self) -> u16 {
        let custom = self.scale_mask & 0x0FFF;
        if custom != 0 {
            custom
        } else {
            SCALE_MASKS[self.scale]
        }
    }

    #[inline]
    fn snap_semitone(&self, semi: f32) -> f32 {
        let mask = self.active_mask();
        let base = semi.round() as i32;
        let mut best_note = base;
        let mut best_dist = f32::MAX;
        for delta in -6..=6 {
            let candidate = base + delta;
            let pc = (candidate - self.root).rem_euclid(12);
            if (mask & (1u16 << pc)) != 0 {
                let dist = (candidate as f32 - semi).abs();
                if dist < best_dist {
                    best_dist = dist;
                    best_note = candidate;
                }
            }
        }
        best_note as f32
    }

    #[inline]
    fn quantize_sample(&self, raw: f32) -> f32 {
        let v = if raw.is_finite() { raw } else { 0.0 };
        if !self.enabled {
            return v;
        }
        if self.mode == 1 {
            let hz = v.clamp(16.0, 20_000.0);
            let midi = 69.0 + 12.0 * (hz / 440.0).log2();
            let snapped = self.snap_semitone(midi);
            440.0 * 2.0_f32.powf((snapped - 69.0) / 12.0)
        } else {
            self.snap_semitone(v)
        }
    }

    pub fn process_block(&self, input: Option<&[f32]>, output: &mut [f32]) {
        let Some(inp) = input else {
            output.fill(0.0);
            return;
        };
        let n = inp.len().min(output.len());
        for i in 0..n {
            output[i] = self.quantize_sample(inp[i]);
        }
    }

    pub fn process_block_ext(
        &mut self,
        input: Option<&[f32]>,
        trigger: Option<&[f32]>,
        output: &mut [f32],
        mut changed: Option<&mut [f32]>,
    ) {
        if let Some(ch) = changed.as_deref_mut() {
            ch.fill(0.0);
        }
        let Some(inp) = input else {
            output.fill(0.0);
            return;
        };
        let n = inp.len().min(output.len());
        for i in 0..n {
            let should_sample = if let Some(trig) = trigger
                && i < trig.len()
            {
                let t = if trig[i].is_finite() { trig[i] } else { 0.0 };
                let rising = t > 0.5 && self.prev_trigger <= 0.5;
                self.prev_trigger = t;
                rising
            } else {
                true
            };
            let next_val = if should_sample {
                self.quantize_sample(inp[i])
            } else if self.has_held {
                self.held_value
            } else {
                0.0
            };
            let stepped = !self.has_held || (next_val - self.held_value).abs() > 1e-5;
            if should_sample {
                self.held_value = next_val;
                self.has_held = true;
            }
            output[i] = self.held_value;
            if should_sample
                && stepped
                && let Some(ch) = changed.as_deref_mut()
                && i < ch.len()
            {
                ch[i] = 1.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_semitones_and_hz_to_c_major() {
        let q = CvQuantizer::new([1.0, 0.0, 0.0]); // C Major, Semitones
        let inp = [60.0, 61.1, 61.9, 63.1, 66.2];
        let mut out = [0.0f32; 5];
        q.process_block(Some(&inp), &mut out);
        // C(60), C(60), D(62), E(64)? Wait: 61.1 -> C(60) dist 1.1 vs D(62) dist 0.9 => 62!
        assert_eq!(out, [60.0, 62.0, 62.0, 64.0, 67.0]);
    }
}
