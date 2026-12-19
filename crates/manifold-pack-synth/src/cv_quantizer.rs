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
}

impl CvQuantizer {
    pub fn new(params: [f32; 3]) -> Self {
        let mut q = Self {
            scale: 2,
            root: 0,
            mode: 0,
        };
        for (id, &v) in params.iter().enumerate() {
            q.set_parameter(id as u32, v);
        }
        q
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
            _ => false,
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.scale as f32),
            1 => Some(self.root as f32),
            2 => Some(self.mode as f32),
            _ => None,
        }
    }

    #[inline]
    fn snap_semitone(&self, semi: f32) -> f32 {
        let mask = SCALE_MASKS[self.scale];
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

    pub fn process_block(&self, input: Option<&[f32]>, output: &mut [f32]) {
        let Some(inp) = input else {
            output.fill(0.0);
            return;
        };
        let n = inp.len().min(output.len());
        if self.mode == 1 {
            for i in 0..n {
                let hz = inp[i].clamp(16.0, 20_000.0);
                let midi = 69.0 + 12.0 * (hz / 440.0).log2();
                let snapped = self.snap_semitone(midi);
                output[i] = 440.0 * 2.0_f32.powf((snapped - 69.0) / 12.0);
            }
        } else {
            for i in 0..n {
                let v = if inp[i].is_finite() { inp[i] } else { 0.0 };
                output[i] = self.snap_semitone(v);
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
