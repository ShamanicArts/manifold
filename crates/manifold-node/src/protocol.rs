//! Shared wire-format types, command opcodes, and pure timing math spoken
//! across the `manifold-node-v1` port by hosts (`manifold-native`) and official
//! packs (`looper`, `spectral`, `main`).
//!
//! Keeping these plain-data types in `manifold-node` ensures hosts never need
//! to link pack crates just to parse projects, serialize resources, or compute
//! capture bar timing — every official pack remains 100% optional.

/// Shared protocol for looper / capture-ring nodes (`manifold/loop-capture`,
/// `manifold/retrospective-capture`, `manifold/loop-layer`).
pub mod looper {
    use crate::custom_node::CustomNodeConfig;

    pub const CMD_RESERVE_STAGING: u32 = 1;
    pub const CMD_BEGIN_STAGING: u32 = 2;
    pub const CMD_ADVANCE_STAGING: u32 = 3;
    pub const CMD_CANCEL_STAGING: u32 = 4;
    /// Control-thread only: may allocate staging storage (never from `process`).
    pub const CMD_BEGIN_STAGING_GROW: u32 = 5;

    pub fn ring_storage(type_id: &str, config: &CustomNodeConfig) -> Option<(f32, usize)> {
        let (default_seconds, rings) = match type_id {
            "manifold/loop-capture" => (2.0, 1),
            "manifold/retrospective-capture" => (30.0, 1),
            "manifold/loop-layer" => (30.0, 3),
            _ => return None,
        };
        Some((
            config.get_f32("capacitySeconds").unwrap_or(default_seconds),
            rings,
        ))
    }

    /// Prefer host `samplesPerBar`, otherwise assume 4/4 at the supplied tempo.
    pub fn samples_per_bar(
        host_value: Option<f64>,
        sample_rate: f64,
        tempo_bpm: f64,
    ) -> Option<f64> {
        if let Some(value) = host_value.filter(|value| value.is_finite() && *value > 0.0) {
            return Some(value);
        }
        if !sample_rate.is_finite() || !tempo_bpm.is_finite() {
            return None;
        }
        let rate = if sample_rate > 0.0 {
            sample_rate
        } else {
            44_100.0
        };
        let tempo = if tempo_bpm > 0.0 { tempo_bpm } else { 120.0 };
        Some(rate * 240.0 / tempo)
    }

    /// Derive bar length from an explicit meter (tempo in quarter notes/min).
    pub fn samples_per_bar_at_meter(
        sample_rate: f64,
        tempo_bpm: f64,
        numerator: u32,
        denominator: u32,
    ) -> Option<f64> {
        if !sample_rate.is_finite()
            || sample_rate <= 0.0
            || !tempo_bpm.is_finite()
            || tempo_bpm <= 0.0
            || numerator == 0
            || denominator == 0
        {
            return None;
        }
        let value =
            sample_rate * 60.0 / tempo_bpm * f64::from(numerator) * 4.0 / f64::from(denominator);
        (value.is_finite() && value > 0.0).then_some(value)
    }

    /// Round retrospective bar count to the nearest frame (minimum 1).
    pub fn retrospective_frames(samples_per_bar: f64, bars: f64) -> Option<u32> {
        if !samples_per_bar.is_finite()
            || samples_per_bar <= 0.0
            || !bars.is_finite()
            || bars <= 0.0
        {
            return None;
        }
        let frames = (samples_per_bar * bars + 0.5).floor().max(1.0);
        (frames <= u32::MAX as f64).then_some(frames as u32)
    }

    /// Measure one span between circular ring offsets (equal offsets => 1).
    pub fn free_frames_from_offsets(start: i64, end: i64, capacity: u32) -> Option<u32> {
        if capacity == 0 {
            return None;
        }
        let mut duration = end.max(0).saturating_sub(start.max(0));
        if duration < 0 {
            duration = duration.saturating_add(i64::from(capacity));
        }
        u32::try_from(duration.max(1)).ok()
    }

    /// Negative manual start offset means "this many frames back"; zero arms free capture.
    pub fn manual_negative_offset_frames(offset: i64) -> Option<u32> {
        (offset < 0)
            .then(|| u32::try_from(offset.unsigned_abs()).ok())
            .flatten()
    }
}

/// Shared wire types for harmonic partial sets and temporal resynthesis frames.
pub mod partials {
    pub const MAX_PARTIALS: usize = 32;
    pub const MAX_TEMPORAL_FRAMES: usize = 128;
    pub const CMD_SET_TEMPORAL_SPEED: u32 = 2;

    #[repr(C)]
    #[derive(Clone, Copy, Default, Debug, PartialEq)]
    pub struct Partial {
        pub frequency: f32,
        pub amplitude: f32,
        pub phase: f32,
        pub decay_rate: f32,
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct PartialSet {
        pub fundamental: f32,
        pub count: usize,
        pub partials: [Partial; MAX_PARTIALS],
    }

    impl Default for PartialSet {
        fn default() -> Self {
            Self {
                fundamental: 440.0,
                count: 0,
                partials: [Partial::default(); MAX_PARTIALS],
            }
        }
    }

    impl PartialSet {
        pub fn validate(&self) -> bool {
            self.count <= MAX_PARTIALS
                && self.fundamental.is_finite()
                && self.fundamental > 0.0
                && self.partials[..self.count].iter().all(|partial| {
                    partial.frequency.is_finite()
                        && (0.0..=24_000.0).contains(&partial.frequency)
                        && partial.amplitude.is_finite()
                        && partial.amplitude >= 0.0
                        && partial.phase.is_finite()
                        && partial.decay_rate.is_finite()
                        && partial.decay_rate >= 0.0
                })
        }
    }

    #[derive(Clone, Copy, Default)]
    pub struct TemporalFrame {
        pub position: f32,
        pub source_start: usize,
        pub rms: f32,
        pub brightness: f32,
        pub partials: PartialSet,
    }

    #[derive(Clone, Copy, Debug, Default)]
    pub struct SpectralShape {
        pub stretch: f32,
        /// 0 = neutral, 1 = brighter, 2 = darker.
        pub tilt_mode: u8,
    }

    #[derive(Clone, Copy, Debug)]
    pub enum AddFlavor {
        SelfResynthesis,
        Driven { waveform: u8, pulse_width: f32 },
    }

    #[derive(Clone, Copy, Debug)]
    pub struct MorphRecipe {
        pub position: f32,
        pub depth: f32,
        /// 0 = linear, 1 = eased, 2 = equal power.
        pub curve: u8,
    }

    #[derive(Clone, Copy, Debug)]
    pub struct MainTemporalRecipe {
        pub smooth: f32,
        pub contrast: f32,
        pub shape: SpectralShape,
        pub add_flavor: AddFlavor,
        pub morph: MorphRecipe,
    }

    pub fn encode_temporal_frames_resource(
        frames: &[TemporalFrame],
        recipe: &MainTemporalRecipe,
    ) -> (Vec<f32>, Vec<f32>) {
        let (driven, waveform, pulse_width) = match recipe.add_flavor {
            AddFlavor::SelfResynthesis => (0.0, 0.0, 0.5),
            AddFlavor::Driven {
                waveform,
                pulse_width,
            } => (1.0, waveform as f32, pulse_width),
        };
        let meta = vec![
            frames.len() as f32,
            recipe.smooth,
            recipe.contrast,
            recipe.shape.stretch,
            recipe.shape.tilt_mode as f32,
            driven,
            waveform,
            pulse_width,
            recipe.morph.position,
            recipe.morph.depth,
            recipe.morph.curve as f32,
        ];
        let stride = 3 + MAX_PARTIALS * 4;
        let mut data = vec![0.0f32; 1 + frames.len() * stride];
        data[0] = frames.len() as f32;
        for (idx, frame) in frames.iter().enumerate() {
            let base = 1 + idx * stride;
            data[base] = frame.position;
            data[base + 1] = frame.partials.fundamental;
            data[base + 2] = frame.partials.count as f32;
            let partial_count = frame.partials.count.min(MAX_PARTIALS);
            for (p, part) in frame
                .partials
                .partials
                .iter()
                .enumerate()
                .take(partial_count)
            {
                let pbase = base + 3 + p * 4;
                data[pbase] = part.frequency;
                data[pbase + 1] = part.amplitude;
                data[pbase + 2] = part.phase;
                data[pbase + 3] = part.decay_rate;
            }
        }
        (meta, data)
    }
}
