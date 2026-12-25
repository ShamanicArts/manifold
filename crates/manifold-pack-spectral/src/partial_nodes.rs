//! Partial sets as a graph signal. Main built its additive voices from one
//! authored wave recipe, one analysed sample spectrum, a morph between them and
//! a temporal table swept by the sample playhead, all inside one kernel. These
//! are the same operations as separate nodes over a `partials` port: a set is
//! published once per block, copied (never allocated) downstream, and ends in
//! a `sine-bank` whose `partials` input replaces its own authored set.

use crate::sine_bank::{MAX_PARTIALS, PartialSet};
use crate::spectral_targets::{
    MorphRecipe, SpectralShape, clamp_for_bank, driven_sample, morph_ratio, normalize_ratio,
    shape_partials,
};
use crate::temporal_partials::{MAX_TEMPORAL_FRAMES, TemporalFrame, interpolate_temporal_frames};

fn single_sine() -> PartialSet {
    let mut set = PartialSet {
        count: 1,
        ..PartialSet::default()
    };
    set.partials[0] = crate::sine_bank::Partial {
        frequency: 440.0,
        amplitude: 1.0,
        phase: 0.0,
        decay_rate: 0.0,
    };
    set
}

/// An authored partial set as a source node (target 0 holds the set).
pub struct PartialSource {
    set: PartialSet,
}

impl Default for PartialSource {
    fn default() -> Self {
        Self::new()
    }
}

impl PartialSource {
    pub fn new() -> Self {
        Self { set: single_sine() }
    }

    pub fn load(&mut self, set: PartialSet) -> bool {
        if !set.validate() {
            return false;
        }
        self.set = set;
        true
    }

    pub fn output(&self) -> PartialSet {
        self.set
    }
}

pub const SHAPE_DEFAULTS: [f32; 3] = [0.0, 0.0, 0.0];

/// Spectral stretch and tilt, with optional ratio normalisation, from Main's Add recipe.
pub struct PartialShape {
    stretch: f32,
    tilt: u8,
    normalize: bool,
}

impl PartialShape {
    pub fn new(params: [f32; 3]) -> Self {
        let mut node = Self {
            stretch: 0.0,
            tilt: 0,
            normalize: false,
        };
        for (id, value) in params.into_iter().enumerate() {
            node.set_parameter(id as u32, value);
        }
        node
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.stretch),
            1 => Some(f32::from(self.tilt)),
            2 => Some(if self.normalize { 1.0 } else { 0.0 }),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.stretch = value.clamp(0.0, 1.0),
            1 => self.tilt = value.clamp(0.0, 2.0) as u8,
            2 => self.normalize = value >= 0.5,
            _ => return false,
        }
        true
    }

    pub fn process(&self, input: Option<&PartialSet>) -> PartialSet {
        let Some(input) = input else {
            return PartialSet::default();
        };
        let shaped = shape_partials(
            input,
            SpectralShape {
                stretch: self.stretch,
                tilt_mode: self.tilt,
            },
        );
        clamp_for_bank(if self.normalize {
            normalize_ratio(&shaped)
        } else {
            shaped
        })
    }
}

pub const DRIVE_DEFAULTS: [f32; 2] = [1.0, 0.5];

/// Re-weight the first eight partials by a classic waveform's harmonic series.
pub struct PartialDrive {
    waveform: u8,
    pulse_width: f32,
}

impl PartialDrive {
    pub fn new(params: [f32; 2]) -> Self {
        let mut node = Self {
            waveform: 1,
            pulse_width: 0.5,
        };
        for (id, value) in params.into_iter().enumerate() {
            node.set_parameter(id as u32, value);
        }
        node
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(f32::from(self.waveform)),
            1 => Some(self.pulse_width),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.waveform = value.clamp(0.0, 7.0) as u8,
            1 => self.pulse_width = value.clamp(0.0, 1.0),
            _ => return false,
        }
        true
    }

    pub fn process(&self, input: Option<&PartialSet>) -> PartialSet {
        let Some(input) = input else {
            return PartialSet::default();
        };
        clamp_for_bank(driven_sample(input, self.waveform, self.pulse_width))
    }
}

pub const MORPH_DEFAULTS: [f32; 3] = [0.0, 1.0, 0.0];

/// Main's wave-to-sample morph between any two partial sets.
pub struct PartialMorph {
    recipe: MorphRecipe,
}

impl PartialMorph {
    pub fn new(params: [f32; 3]) -> Self {
        let mut node = Self {
            recipe: MorphRecipe {
                position: 0.0,
                depth: 1.0,
                curve: 0,
            },
        };
        for (id, value) in params.into_iter().enumerate() {
            node.set_parameter(id as u32, value);
        }
        node
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.recipe.position),
            1 => Some(self.recipe.depth),
            2 => Some(f32::from(self.recipe.curve)),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.recipe.position = value.clamp(0.0, 1.0),
            1 => self.recipe.depth = value.clamp(0.0, 1.0),
            2 => self.recipe.curve = value.clamp(0.0, 2.0) as u8,
            _ => return false,
        }
        true
    }

    /// An unplugged side is empty, so the morph passes the other side through.
    /// With both sides plugged the reference fundamental glides on the same
    /// log scale as the partial frequencies, so absolute sets stay in tune.
    pub fn process(&self, a: Option<&PartialSet>, b: Option<&PartialSet>) -> PartialSet {
        let empty = PartialSet {
            fundamental: 1.0,
            ..PartialSet::default()
        };
        let (a, b) = (a.unwrap_or(&empty), b.unwrap_or(&empty));
        let mut out = morph_ratio(a, b, self.recipe);
        if a.count > 0 && b.count > 0 {
            let t = self.recipe.position.clamp(0.0, 1.0) * self.recipe.depth.clamp(0.0, 1.0);
            out.fundamental =
                (a.fundamental.ln() + (b.fundamental.ln() - a.fundamental.ln()) * t).exp();
        }
        clamp_for_bank(out)
    }
}

pub const TEMPORAL_DEFAULTS: [f32; 3] = [0.5, 1.0, 1.0];

/// A table of partial frames swept by a position input: Main's temporal
/// resynthesis with the sample playhead unplugged from the kernel. Frames are
/// loaded between blocks as targets 0..N; positions are evenly spaced.
pub struct TemporalResynth {
    frames: Box<[TemporalFrame; MAX_TEMPORAL_FRAMES]>,
    count: usize,
    smooth: f32,
    contrast: f32,
    speed: f32,
}

impl TemporalResynth {
    pub fn new(params: [f32; 3]) -> Self {
        let mut node = Self {
            frames: Box::new(std::array::from_fn(|_| TemporalFrame::default())),
            count: 0,
            smooth: 0.5,
            contrast: 1.0,
            speed: 1.0,
        };
        for (id, value) in params.into_iter().enumerate() {
            node.set_parameter(id as u32, value);
        }
        node
    }

    pub fn frames(&self) -> usize {
        self.count
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.smooth),
            1 => Some(self.contrast),
            2 => Some(self.speed),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.smooth = value.clamp(0.0, 1.0),
            1 => self.contrast = value.clamp(0.0, 2.0),
            2 => self.speed = value.clamp(0.0, 64.0),
            _ => return false,
        }
        true
    }

    /// Install frame `index`. Frames past the current count extend the table;
    /// positions are re-spaced so the first frame is 0 and the last is 1.
    pub fn load_frame(&mut self, index: usize, set: PartialSet) -> bool {
        if index >= MAX_TEMPORAL_FRAMES || !set.validate() || set.count == 0 {
            return false;
        }
        self.frames[index].partials = set;
        self.count = self.count.max(index + 1);
        self.respace();
        true
    }

    pub fn clear(&mut self) {
        self.count = 0;
    }

    fn respace(&mut self) {
        let last = self.count.saturating_sub(1).max(1) as f32;
        for (index, frame) in self.frames[..self.count].iter_mut().enumerate() {
            frame.position = index as f32 / last;
        }
    }

    pub fn process(&self, position: f32) -> PartialSet {
        if self.count == 0 {
            return PartialSet::default();
        }
        let position = if !position.is_finite() {
            0.0
        } else if self.speed > 0.001 {
            let clamped = position.clamp(0.0, 1.0);
            let scaled = clamped * self.speed;
            if scaled <= 1.0 {
                scaled
            } else {
                let wrapped = scaled.fract();
                if clamped >= 1.0 && wrapped <= 1e-6 {
                    1.0
                } else {
                    wrapped
                }
            }
        } else {
            position.clamp(0.0, 1.0)
        };
        interpolate_temporal_frames(
            &self.frames[..self.count],
            position,
            self.smooth,
            self.contrast,
        )
    }
}

/// Fixed-size proof that a published set stays within the bank's bounds.
pub fn partial_set_in_bounds(set: &PartialSet) -> bool {
    set.count <= MAX_PARTIALS && set.validate()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sine_bank::Partial;

    fn set(fundamental: f32, rows: &[(f32, f32)]) -> PartialSet {
        let mut set = PartialSet {
            fundamental,
            count: rows.len(),
            ..PartialSet::default()
        };
        for (index, (frequency, amplitude)) in rows.iter().enumerate() {
            set.partials[index] = Partial {
                frequency: *frequency,
                amplitude: *amplitude,
                phase: 0.0,
                decay_rate: 0.0,
            };
        }
        set
    }

    #[test]
    fn shape_tilts_and_normalizes_without_changing_count() {
        let source = set(220.0, &[(220.0, 1.0), (440.0, 1.0), (660.0, 1.0)]);
        let brighter = PartialShape::new([0.0, 1.0, 0.0]).process(Some(&source));
        assert_eq!(brighter.count, 3);
        assert!(brighter.partials[2].amplitude > brighter.partials[0].amplitude);
        let darker = PartialShape::new([0.0, 2.0, 1.0]).process(Some(&source));
        assert!(darker.partials[2].amplitude < darker.partials[0].amplitude);
        assert!(partial_set_in_bounds(&darker));
        assert_eq!(PartialShape::new(SHAPE_DEFAULTS).process(None).count, 0);
    }

    #[test]
    fn drive_reweights_by_the_chosen_waveform() {
        let flat = set(
            100.0,
            &[(100.0, 1.0), (200.0, 1.0), (300.0, 1.0), (400.0, 1.0)],
        );
        let square = PartialDrive::new([2.0, 0.5]).process(Some(&flat));
        // Odd harmonics only, 1/h weights.
        assert_eq!(square.count, 2);
        assert!((square.partials[0].amplitude - 1.0).abs() < 1e-6);
        assert!((square.partials[1].amplitude - 1.0 / 3.0).abs() < 1e-6);
        assert_eq!(square.partials[1].frequency, 300.0);
    }

    #[test]
    fn morph_passes_the_plugged_side_and_blends_in_between() {
        let a = set(220.0, &[(220.0, 1.0)]);
        let b = set(220.0, &[(660.0, 1.0)]);
        let morph = PartialMorph::new([0.0, 1.0, 0.0]);
        assert_eq!(morph.process(Some(&a), None).partials[0].frequency, 220.0);
        assert_eq!(morph.process(None, Some(&b)).partials[0].frequency, 660.0);
        let mut moved = PartialMorph::new([1.0, 1.0, 0.0]);
        let at_b = moved.process(Some(&a), Some(&b));
        let loudest = at_b.partials[..at_b.count]
            .iter()
            .max_by(|x, y| x.amplitude.total_cmp(&y.amplitude))
            .unwrap();
        assert!(
            (loudest.frequency - 660.0).abs() < 1e-2,
            "{:?}",
            at_b.partials[..at_b.count]
                .iter()
                .map(|p| (p.frequency, p.amplitude))
                .collect::<Vec<_>>()
        );
        assert!(moved.set_parameter(0, 0.5));
        // Partials morph index by index: one partial glides on a log scale.
        let middle = moved.process(Some(&a), Some(&b));
        assert_eq!(middle.count, 1);
        assert!(
            (middle.partials[0].frequency - (220.0f32 * 660.0).sqrt()).abs() < 0.5,
            "{}",
            middle.partials[0].frequency
        );
    }

    #[test]
    fn temporal_table_follows_position_and_respaces_frames() {
        let mut node = TemporalResynth::new([0.0, 1.0, 1.0]);
        assert_eq!(node.process(0.5).count, 0, "no frames yet");
        assert!(node.load_frame(0, set(220.0, &[(220.0, 1.0)])));
        assert!(node.load_frame(1, set(220.0, &[(330.0, 1.0)])));
        assert!(node.load_frame(2, set(220.0, &[(440.0, 1.0)])));
        assert_eq!(node.frames(), 3);
        let near =
            |value: f32, target: f32| assert!((value - target).abs() < 0.05, "{value} vs {target}");
        near(node.process(0.0).partials[0].frequency, 220.0);
        near(node.process(0.5).partials[0].frequency, 330.0);
        near(node.process(0.99).partials[0].frequency, 440.0);
        // Speed 2 sweeps the table twice over one position pass.
        assert!(node.set_parameter(2, 2.0));
        near(node.process(0.25).partials[0].frequency, 330.0);
        near(node.process(0.75).partials[0].frequency, 330.0);
        assert!(!node.load_frame(MAX_TEMPORAL_FRAMES, set(220.0, &[(220.0, 1.0)])));
        node.clear();
        assert_eq!(node.frames(), 0);
    }

    #[test]
    fn temporal_endpoint_position_one_addresses_final_frame() {
        for speed in [0.0_f32, 1.0_f32] {
            let mut node = TemporalResynth::new([0.0, 1.0, speed]);
            assert!(node.load_frame(0, set(440.0, &[(440.0, 1.0)])));
            assert!(node.load_frame(1, set(880.0, &[(880.0, 1.0)])));
            let start = node.process(0.0);
            let end = node.process(1.0);
            assert!(
                (start.partials[0].frequency - 440.0).abs() < 0.05,
                "speed={speed}: pos=0.0 expected 440 Hz, got {}",
                start.partials[0].frequency
            );
            assert!(
                (end.partials[0].frequency - 880.0).abs() < 0.05,
                "speed={speed}: pos=1.0 expected 880 Hz, got {}",
                end.partials[0].frequency
            );
        }
    }
}
