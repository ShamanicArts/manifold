//! Shared musical scale tables and beat-division helpers for `manifold-pack-compose`.

pub const SCALE_CHROMATIC: &[u8] = &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
pub const SCALE_MAJOR: &[u8] = &[0, 2, 4, 5, 7, 9, 11];
pub const SCALE_MINOR: &[u8] = &[0, 2, 3, 5, 7, 8, 10];
pub const SCALE_DORIAN: &[u8] = &[0, 2, 3, 5, 7, 9, 10];
pub const SCALE_PHRYGIAN: &[u8] = &[0, 1, 3, 5, 7, 8, 10];
pub const SCALE_PENTATONIC_MINOR: &[u8] = &[0, 3, 5, 7, 10];
pub const SCALE_HIRAJOSHI: &[u8] = &[0, 2, 3, 7, 8];
pub const SCALE_WHOLE_TONE: &[u8] = &[0, 2, 4, 6, 8, 10];

pub fn scale_degrees(scale_idx: u32) -> &'static [u8] {
    match scale_idx {
        0 => SCALE_CHROMATIC,
        1 => SCALE_MAJOR,
        2 => SCALE_MINOR,
        3 => SCALE_DORIAN,
        4 => SCALE_PHRYGIAN,
        5 => SCALE_PENTATONIC_MINOR,
        6 => SCALE_HIRAJOSHI,
        _ => SCALE_WHOLE_TONE,
    }
}

/// Fill `out` with pitch-class intervals (`0..12`) from either a custom 12-bit
/// `scale_mask` (when low 12 bits are non-zero) or the named `scale_idx` preset.
/// Returns the number of valid intervals written (`1..=12`). Zero allocations.
pub fn scale_degrees_or_mask(scale_idx: u32, scale_mask: u16, out: &mut [u8; 12]) -> usize {
    let mask = scale_mask & 0x0FFF;
    if mask != 0 {
        let mut count = 0usize;
        for pc in 0..12u8 {
            if (mask & (1u16 << pc)) != 0 {
                out[count] = pc;
                count += 1;
            }
        }
        return count;
    }
    let degs = scale_degrees(scale_idx);
    let len = degs.len().min(12);
    #[allow(clippy::manual_memcpy)]
    for i in 0..len {
        out[i] = degs[i];
    }
    len
}

/// Map a scale degree index (0..) into a MIDI note number given `root` (0..11) and `base_octave` (1..7).
pub fn degree_to_midi(root: u8, scale_idx: u32, base_octave: u8, degree: i32) -> u8 {
    degree_to_midi_with_mask(root, scale_idx, 0, base_octave, degree)
}

/// Map a scale degree index into a MIDI note number using either a custom 12-bit
/// `scale_mask` (when non-zero) or the named `scale_idx` preset.
pub fn degree_to_midi_with_mask(
    root: u8,
    scale_idx: u32,
    scale_mask: u16,
    base_octave: u8,
    degree: i32,
) -> u8 {
    let mut buf = [0u8; 12];
    let len = scale_degrees_or_mask(scale_idx, scale_mask, &mut buf) as i32;
    let oct_offset = degree.div_euclid(len);
    let idx = degree.rem_euclid(len) as usize;
    let base = (base_octave as i32 + 1) * 12 + (root as i32);
    (base + oct_offset * 12 + buf[idx] as i32).clamp(0, 127) as u8
}

/// Beats per step for discrete musical divisions:
/// `0=1/4, 1=1/8, 2=1/8T, 3=1/16, 4=1/16T, 5=1/32`
pub fn division_beats(div: u32) -> f64 {
    match div {
        0 => 1.0,
        1 => 0.5,
        2 => 1.0 / 3.0,
        3 => 0.25,
        4 => 1.0 / 6.0,
        _ => 0.125,
    }
}

#[inline]
pub fn midi_to_cv_1voct(note: u8) -> f32 {
    (note as f32 - 60.0) / 12.0
}
