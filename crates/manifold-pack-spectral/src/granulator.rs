//! GranulatorNode capture-ring and preloaded stereo source paths.

use std::sync::Arc;

pub const PARAM_COUNT: usize = 11;
/// Maximum simultaneous overlapping grains per [`Granulator`] kernel.
pub const MAX_GRAINS: usize = 64;
pub const DEFAULTS: [f32; PARAM_COUNT] = [80.0, 20.0, 0.5, 0.0, 0.2, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0];

/// Read-only snapshot of one active grain for native UI visualization.
///
/// `normalized_position` is defined over the **entire buffer supplied to the
/// kernel** (`frame i -> i / N` for source frames `[0, N)`), not relative to
/// the inner crop window. Hosts map that back to native source coordinates via
/// their saved half-open region.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GrainSnapshot {
    /// Read position in `[0.0, 1.0)` over the entire kernel buffer (`i / N`).
    pub normalized_position: f32,
    /// Normalized grain age in `[0.0, 1.0]` (`age / length`).
    pub normalized_age: f32,
    /// Instantaneous grain window amplitude in `[0.0, 1.0]`.
    pub envelope: f32,
}
/// Default bounded frame ceiling for shared preloaded stereo sources
/// (120 seconds at 48 kHz = ~44 MiB single shared `Arc<[f32]>`).
pub const DEFAULT_MAX_SOURCE_FRAMES: usize = 48_000 * 120;

/// Explicit validation failure when preparing or installing a [`SharedStereoSource`].
#[derive(Clone, Debug, PartialEq)]
pub enum GranularSourceError {
    TooShort { frames: usize },
    OddInterleavedLength { samples: usize },
    ChannelLengthMismatch { left: usize, right: usize },
    InvalidSampleRate { rate: f32 },
    NonFiniteSample { frame: usize, channel: usize },
    ExceedsMaxFrames { frames: usize, max_frames: usize },
    TargetRateMismatch { source_rate: f32, target_rate: f32 },
}

/// Immutable, rate-matched interleaved stereo PCM shared across any number of
/// source-only [`Granulator`] voices via `Arc<[f32]>` with zero per-voice copies.
///
/// Construct and resample off the audio thread; pass clones into voices and
/// retire replaced handles off the audio thread via
/// [`Granulator::install_shared_source`] / [`Granulator::take_shared_source`]
/// so the final `Arc` drop never executes on an audio callback.
#[derive(Clone, Debug)]
pub struct SharedStereoSource {
    samples: Arc<[f32]>,
    sample_rate: f32,
    frames: usize,
}

impl SharedStereoSource {
    /// Validate and (if needed) resample interleaved stereo PCM (`[L0, R0, ...]`)
    /// off-thread into a bounded immutable shared source at `target_rate`.
    pub fn from_interleaved(
        interleaved: &[f32],
        source_rate: f32,
        target_rate: f32,
        max_frames: usize,
    ) -> Result<Self, GranularSourceError> {
        if !source_rate.is_finite() || source_rate <= 1.0 {
            return Err(GranularSourceError::InvalidSampleRate { rate: source_rate });
        }
        if !target_rate.is_finite() || target_rate <= 1.0 {
            return Err(GranularSourceError::InvalidSampleRate { rate: target_rate });
        }
        if !interleaved.len().is_multiple_of(2) {
            return Err(GranularSourceError::OddInterleavedLength {
                samples: interleaved.len(),
            });
        }
        let input_frames = interleaved.len() / 2;
        if input_frames < 2 {
            return Err(GranularSourceError::TooShort {
                frames: input_frames,
            });
        }
        if input_frames > max_frames {
            return Err(GranularSourceError::ExceedsMaxFrames {
                frames: input_frames,
                max_frames,
            });
        }
        validate_finite_interleaved(interleaved)?;

        if (source_rate - target_rate).abs() < 0.01 {
            return Ok(Self {
                samples: Arc::from(interleaved),
                sample_rate: target_rate,
                frames: input_frames,
            });
        }

        let output_frames =
            ((input_frames as f64 * target_rate as f64 / source_rate as f64).round() as usize)
                .max(2);
        if output_frames > max_frames {
            return Err(GranularSourceError::ExceedsMaxFrames {
                frames: output_frames,
                max_frames,
            });
        }
        let converted = if target_rate < source_rate {
            resample_down_sinc(
                input_frames,
                output_frames,
                f64::from(source_rate),
                f64::from(target_rate),
                |idx| {
                    (
                        f64::from(interleaved[idx * 2]),
                        f64::from(interleaved[idx * 2 + 1]),
                    )
                },
            )
        } else {
            let mut out = vec![0.0f32; output_frames * 2];
            for frame in 0..output_frames {
                let position = frame as f64 * source_rate as f64 / target_rate as f64;
                let first = (position as usize).min(input_frames - 1);
                let second = (first + 1).min(input_frames - 1);
                let fraction = (position - first as f64).clamp(0.0, 1.0) as f32;
                for ch in 0..2 {
                    let a = interleaved[first * 2 + ch];
                    out[frame * 2 + ch] = a + (interleaved[second * 2 + ch] - a) * fraction;
                }
            }
            out
        };
        Ok(Self {
            samples: Arc::from(converted),
            sample_rate: target_rate,
            frames: output_frames,
        })
    }

    /// Validate and (if needed) resample planar stereo PCM off-thread into a
    /// bounded immutable shared source at `target_rate`.
    pub fn from_planar(
        left: &[f32],
        right: &[f32],
        source_rate: f32,
        target_rate: f32,
        max_frames: usize,
    ) -> Result<Self, GranularSourceError> {
        if left.len() != right.len() {
            return Err(GranularSourceError::ChannelLengthMismatch {
                left: left.len(),
                right: right.len(),
            });
        }
        let input_frames = left.len();
        if input_frames < 2 {
            return Err(GranularSourceError::TooShort {
                frames: input_frames,
            });
        }
        if input_frames > max_frames {
            return Err(GranularSourceError::ExceedsMaxFrames {
                frames: input_frames,
                max_frames,
            });
        }
        if !source_rate.is_finite() || source_rate <= 1.0 {
            return Err(GranularSourceError::InvalidSampleRate { rate: source_rate });
        }
        if !target_rate.is_finite() || target_rate <= 1.0 {
            return Err(GranularSourceError::InvalidSampleRate { rate: target_rate });
        }
        for frame in 0..input_frames {
            if !left[frame].is_finite() {
                return Err(GranularSourceError::NonFiniteSample { frame, channel: 0 });
            }
            if !right[frame].is_finite() {
                return Err(GranularSourceError::NonFiniteSample { frame, channel: 1 });
            }
        }
        if (source_rate - target_rate).abs() < 0.01 {
            let mut interleaved = vec![0.0f32; input_frames * 2];
            for frame in 0..input_frames {
                interleaved[frame * 2] = left[frame];
                interleaved[frame * 2 + 1] = right[frame];
            }
            return Ok(Self {
                samples: Arc::from(interleaved),
                sample_rate: target_rate,
                frames: input_frames,
            });
        }
        let output_frames =
            ((input_frames as f64 * target_rate as f64 / source_rate as f64).round() as usize)
                .max(2);
        if output_frames > max_frames {
            return Err(GranularSourceError::ExceedsMaxFrames {
                frames: output_frames,
                max_frames,
            });
        }
        let converted = if target_rate < source_rate {
            resample_down_sinc(
                input_frames,
                output_frames,
                f64::from(source_rate),
                f64::from(target_rate),
                |idx| (f64::from(left[idx]), f64::from(right[idx])),
            )
        } else {
            let mut out = vec![0.0f32; output_frames * 2];
            for frame in 0..output_frames {
                let position = frame as f64 * source_rate as f64 / target_rate as f64;
                let first = (position as usize).min(input_frames - 1);
                let second = (first + 1).min(input_frames - 1);
                let fraction = (position - first as f64).clamp(0.0, 1.0) as f32;
                let al = left[first];
                let ar = right[first];
                out[frame * 2] = al + (left[second] - al) * fraction;
                out[frame * 2 + 1] = ar + (right[second] - ar) * fraction;
            }
            out
        };
        Ok(Self {
            samples: Arc::from(converted),
            sample_rate: target_rate,
            frames: output_frames,
        })
    }

    /// Zero-copy wrap of an existing interleaved stereo `Arc<[f32]>` already
    /// resampled to `sample_rate`.
    pub fn from_arc_at_rate(
        interleaved: Arc<[f32]>,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Self, GranularSourceError> {
        if !sample_rate.is_finite() || sample_rate <= 1.0 {
            return Err(GranularSourceError::InvalidSampleRate { rate: sample_rate });
        }
        if !interleaved.len().is_multiple_of(2) {
            return Err(GranularSourceError::OddInterleavedLength {
                samples: interleaved.len(),
            });
        }
        let frames = interleaved.len() / 2;
        if frames < 2 {
            return Err(GranularSourceError::TooShort { frames });
        }
        if frames > max_frames {
            return Err(GranularSourceError::ExceedsMaxFrames { frames, max_frames });
        }
        validate_finite_interleaved(&interleaved)?;
        Ok(Self {
            samples: interleaved,
            sample_rate,
            frames,
        })
    }

    pub fn frames(&self) -> usize {
        self.frames
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn byte_len(&self) -> usize {
        self.samples.len() * std::mem::size_of::<f32>()
    }

    pub fn strong_count(&self) -> usize {
        Arc::strong_count(&self.samples)
    }

    pub fn as_interleaved(&self) -> &[f32] {
        &self.samples
    }

    pub fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.samples, &other.samples)
    }
}

/// 4-term Blackman-Harris window over `u in [0, 1]` (~92 dB sidelobe rejection).
#[inline]
fn blackman_harris_4(u: f64) -> f64 {
    let a = std::f64::consts::TAU * u;
    0.35875 - 0.48829 * a.cos() + 0.14128 * (2.0 * a).cos() - 0.01168 * (3.0 * a).cos()
}

/// Bandlimited windowed-sinc downsampler (`target_rate < source_rate`), executed
/// off the audio thread during preload so ultrasonic content does not alias back
/// into the audible passband.
fn resample_down_sinc<F>(
    input_frames: usize,
    output_frames: usize,
    source_rate: f64,
    target_rate: f64,
    read_frame: F,
) -> Vec<f32>
where
    F: Fn(usize) -> (f64, f64),
{
    let ratio = target_rate / source_rate;
    let cutoff = 0.45 * ratio;
    let half_width = (32.0 / ratio).ceil().clamp(32.0, 256.0) as isize;
    let inv_span = 1.0 / (2 * half_width) as f64;
    let step = source_rate / target_rate;
    let last_in = (input_frames - 1) as isize;
    let mut converted = vec![0.0f32; output_frames * 2];
    for frame in 0..output_frames {
        let center = frame as f64 * step;
        let base = center.floor() as isize;
        let mut acc_l = 0.0f64;
        let mut acc_r = 0.0f64;
        let mut w_sum = 0.0f64;
        for tap in -half_width..=half_width {
            let src_i = base + tap;
            let dx = src_i as f64 - center;
            let u = (dx + half_width as f64) * inv_span;
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let x = 2.0 * cutoff * dx;
            let sinc = if x.abs() < 1e-12 {
                1.0
            } else {
                let px = std::f64::consts::PI * x;
                px.sin() / px
            };
            let w = sinc * blackman_harris_4(u);
            let clamped = src_i.clamp(0, last_in) as usize;
            let (l, r) = read_frame(clamped);
            acc_l += l * w;
            acc_r += r * w;
            w_sum += w;
        }
        let inv_w = if w_sum.abs() > 1e-12 {
            1.0 / w_sum
        } else {
            0.0
        };
        converted[frame * 2] = (acc_l * inv_w) as f32;
        converted[frame * 2 + 1] = (acc_r * inv_w) as f32;
    }
    converted
}

fn validate_finite_interleaved(samples: &[f32]) -> Result<(), GranularSourceError> {
    for (idx, &sample) in samples.iter().enumerate() {
        if !sample.is_finite() {
            return Err(GranularSourceError::NonFiniteSample {
                frame: idx / 2,
                channel: idx % 2,
            });
        }
    }
    Ok(())
}
const LIMITS: [(f32, f32); PARAM_COUNT] = [
    (1.0, 500.0),
    (1.0, 100.0),
    (0.0, 1.0),
    (-24.0, 24.0),
    (0.0, 1.0),
    (0.0, 1.0),
    (0.0, 1.0),
    (0.0, 4.0),
    (0.0, 1.0),
    (0.0, 1.0),
    (0.0, 1.0),
];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    let Some(&(low, high)) = LIMITS.get(id as usize) else {
        return false;
    };
    if !value.is_finite() {
        return false;
    }
    params[id as usize] = if id == 7 {
        value.round().clamp(low, high)
    } else {
        value.clamp(low, high)
    };
    true
}

#[derive(Clone, Copy)]
struct Grain {
    active: bool,
    read_pos: f64,
    increment: f64,
    age: i32,
    length: i32,
}

impl Default for Grain {
    fn default() -> Self {
        Self {
            active: false,
            read_pos: 0.0,
            increment: 1.0,
            age: 0,
            length: 1,
        }
    }
}

const HANN_LUT_SIZE: usize = 256;

fn build_hann_lut() -> [f32; HANN_LUT_SIZE + 1] {
    let mut lut = [0.0f32; HANN_LUT_SIZE + 1];
    for (i, slot) in lut.iter_mut().enumerate() {
        let t = i as f32 / HANN_LUT_SIZE as f32;
        *slot = 0.5 - 0.5 * (std::f32::consts::TAU * t).cos();
    }
    lut
}

/// Opt-in behavioral switches for deterministic instrument voice playback.
///
/// [`Default`] preserves legacy FX behavior (`reset_seed: None` continues the
/// RNG stream across reset; `immediate_first_grain: false` waits one density
/// interval before spawning the first grain).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GranulatorBehavior {
    /// When `Some(seed)`, [`Granulator::reset`] and [`Granulator::reset_to`]
    /// restore this deterministic 48-bit PRNG seed instead of continuing the
    /// prior random stream.
    pub reset_seed: Option<u64>,
    /// When `true`, the first grain after construction or reset spawns on
    /// sample 0 instead of waiting one `sample_rate / density` interval.
    pub immediate_first_grain: bool,
}

const DEFAULT_RANDOM_SEED: u64 = 12345;
const LCG_SEED_MASK: u64 = 0xffff_ffff_ffff;

pub struct Granulator {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    current: [f32; 6],
    smooth: f32,
    source_only: bool,
    behavior: GranulatorBehavior,
    pending_immediate_grain: bool,
    ring: [Vec<f32>; 2],
    ring_mask: usize,
    source: Option<SharedStereoSource>,
    stamps: Vec<u64>,
    generation: u64,
    write_index: usize,
    captured_frames: usize,
    silent_frames: usize,
    grains: [Grain; MAX_GRAINS],
    spawn_counter: i32,
    random_seed: u64,
    hann_lut: [f32; HANN_LUT_SIZE + 1],
    /// Grain scheduling mode: `0 = Auto` (external trigger if wired, else density),
    /// `1 = Density`, `2 = External`, `3 = Both`.
    trigger_mode: u8,
    prev_trigger: f32,
}

/// Four-point cubic weights for the samples around a fractional position.
#[inline(always)]
fn cubic_weights(t: f32) -> [f32; 4] {
    [
        t * (-0.5 + t * (1.0 - 0.5 * t)),
        1.0 + t * t * (1.5 * t - 2.5),
        t * (0.5 + t * (2.0 - 1.5 * t)),
        t * t * (0.5 * t - 0.5),
    ]
}

/// Grains sounding at once before their sum is turned down.
const FREE_OVERLAP: f32 = 2.0;

impl Granulator {
    pub fn new(sample_rate: f32, max_frames: usize, params: [f32; PARAM_COUNT]) -> Self {
        let rate = if sample_rate > 1.0 {
            sample_rate
        } else {
            44_100.0
        };
        let min_size = (rate * 4.0) as usize + max_frames.max(16);
        let size = min_size.next_power_of_two();
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        Self {
            sample_rate: rate,
            target,
            current: target[..6].try_into().unwrap(),
            smooth: (1.0 - (-1.0 / (0.01 * rate as f64)).exp()) as f32,
            source_only: false,
            behavior: GranulatorBehavior::default(),
            pending_immediate_grain: false,
            ring: [vec![0.0; size], vec![0.0; size]],
            ring_mask: size - 1,
            source: None,
            stamps: vec![0; size],
            generation: 1,
            write_index: 0,
            captured_frames: 0,
            silent_frames: size,
            grains: [Grain::default(); MAX_GRAINS],
            spawn_counter: 0,
            random_seed: DEFAULT_RANDOM_SEED,
            hann_lut: build_hann_lut(),
            trigger_mode: 0,
            prev_trigger: 0.0,
        }
    }

    /// Construct a preloaded-source-only granulator voice with **zero**
    /// capture-ring or stamp-table allocation and zero per-voice PCM copy.
    ///
    /// Multiple polyphonic voices can share the same [`SharedStereoSource`]
    /// via `Arc` cloning while keeping per-voice heap allocation at 0 bytes.
    pub fn new_source_only(
        sample_rate: f32,
        params: [f32; PARAM_COUNT],
        source: SharedStereoSource,
    ) -> Result<Self, GranularSourceError> {
        let mut gran = Self::new_source_only_unloaded(sample_rate, params);
        let _ = gran.install_shared_source(source)?;
        Ok(gran)
    }

    /// Construct a preloaded-source-only granulator with **zero** capture ring
    /// and no source loaded yet (outputs dry passthrough / silence when wet=1
    /// until [`Self::install_shared_source`] supplies PCM).
    pub fn new_source_only_unloaded(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let rate = if sample_rate > 1.0 {
            sample_rate
        } else {
            44_100.0
        };
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        Self {
            sample_rate: rate,
            target,
            current: target[..6].try_into().unwrap(),
            smooth: (1.0 - (-1.0 / (0.01 * rate as f64)).exp()) as f32,
            source_only: true,
            behavior: GranulatorBehavior::default(),
            pending_immediate_grain: false,
            ring: [Vec::new(), Vec::new()],
            ring_mask: 0,
            source: None,
            stamps: Vec::new(),
            generation: 1,
            write_index: 0,
            captured_frames: 0,
            silent_frames: 0,
            grains: [Grain::default(); MAX_GRAINS],
            spawn_counter: 0,
            random_seed: DEFAULT_RANDOM_SEED,
            hann_lut: build_hann_lut(),
            trigger_mode: 0,
            prev_trigger: 0.0,
        }
    }

    /// Builder configuring opt-in deterministic reset seed and immediate first
    /// grain behavior. Applies `reset_seed` and arms `immediate_first_grain`
    /// immediately on a fresh instance.
    pub fn with_behavior(mut self, behavior: GranulatorBehavior) -> Self {
        self.behavior = behavior;
        if let Some(seed) = behavior.reset_seed {
            self.random_seed = seed & LCG_SEED_MASK;
        }
        if behavior.immediate_first_grain && self.grains.iter().all(|g| !g.active) {
            self.pending_immediate_grain = true;
        }
        self
    }

    /// Update opt-in behavior switches for subsequent resets (does not disturb
    /// already-sounding grains).
    pub fn set_behavior(&mut self, behavior: GranulatorBehavior) {
        self.behavior = behavior;
    }

    pub fn behavior(&self) -> GranulatorBehavior {
        self.behavior
    }

    /// Reset granulator state deterministically with an explicit PRNG seed
    /// (ideal for polyphonic voice note-on / offline replay). Honors
    /// `behavior.immediate_first_grain`.
    pub fn reset_with_seed(&mut self, seed: u64) {
        let targets = self.target;
        self.reset_to(targets);
        self.random_seed = seed & LCG_SEED_MASK;
    }

    /// Heap bytes allocated for live capture ring + generation stamps (`0` in
    /// source-only mode).
    pub fn capture_ring_bytes(&self) -> usize {
        (self.ring[0].capacity() + self.ring[1].capacity()) * std::mem::size_of::<f32>()
            + self.stamps.capacity() * std::mem::size_of::<u64>()
    }

    /// Returns `true` when constructed in source-only mode (no live capture ring).
    pub fn is_source_only(&self) -> bool {
        self.source_only
    }

    /// Currently installed shared preloaded PCM source, if any.
    pub fn shared_source(&self) -> Option<&SharedStereoSource> {
        self.source.as_ref()
    }

    /// Install a rate-matched [`SharedStereoSource`] on a **worker / off-audio
    /// thread** and return any displaced previous source handle for off-thread
    /// retirement.
    ///
    /// Note: if validation fails (`TargetRateMismatch`), the incoming `source`
    /// is dropped inside this call; use [`Self::try_install_shared_source`] if
    /// you also need rejected ownership returned without dropping.
    pub fn install_shared_source(
        &mut self,
        source: SharedStereoSource,
    ) -> Result<Option<SharedStereoSource>, GranularSourceError> {
        self.try_install_shared_source(source)
            .map_err(|(err, _)| err)
    }

    /// Install a rate-matched [`SharedStereoSource`] without ever dropping the
    /// incoming or displaced `Arc` inside this method: returns `Ok(previous)`
    /// on success or `Err((error, rejected_source))` on rate mismatch.
    pub fn try_install_shared_source(
        &mut self,
        source: SharedStereoSource,
    ) -> Result<Option<SharedStereoSource>, (GranularSourceError, SharedStereoSource)> {
        if (source.sample_rate - self.sample_rate).abs() >= 0.01 {
            return Err((
                GranularSourceError::TargetRateMismatch {
                    source_rate: source.sample_rate,
                    target_rate: self.sample_rate,
                },
                source,
            ));
        }
        let previous = self.source.replace(source);
        let targets = self.target;
        self.reset_to(targets);
        Ok(previous)
    }

    /// Number of grains currently active in this kernel (`0..=MAX_GRAINS`).
    pub fn active_grain_count(&self) -> usize {
        if self.target[8] < 0.5 {
            return 0;
        }
        if self.source.is_some() && self.source_region_bounds().is_none() {
            return 0;
        }
        self.grains.iter().filter(|g| g.active).count()
    }

    /// Copy active grain snapshots into a caller-owned slice with **zero
    /// allocation**, returning the count written (`<= out.len().min(MAX_GRAINS)`).
    ///
    /// - Call **only from the render owner**; hosts handle decimation and UI
    ///   exchange off the audio thread.
    /// - Safe for empty slices (`out.is_empty()` returns `0`) and slices
    ///   shorter than [`MAX_GRAINS`].
    /// - `normalized_position` is `frame / N` over the **entire buffer supplied
    ///   to the kernel** (`[0, N)`), never re-normalized to the changing inner
    ///   crop window.
    pub fn snapshot_active_grains(&self, out: &mut [GrainSnapshot]) -> usize {
        if out.is_empty() || self.target[8] < 0.5 {
            return 0;
        }
        let env_mode = self.target[7] as u32;
        let (has_source, total_frames, region) = if let Some(src) = &self.source {
            let Some(bounds) = self.source_region_bounds() else {
                return 0;
            };
            (true, src.frames(), Some(bounds))
        } else {
            if self.stamps.is_empty() {
                return 0;
            }
            (false, self.stamps.len(), None)
        };
        if total_frames == 0 {
            return 0;
        }
        let inv_total = 1.0 / total_frames as f64;
        let mut written = 0usize;
        for grain in &self.grains {
            if !grain.active {
                continue;
            }
            if written >= out.len() {
                break;
            }
            let frame_pos = if has_source {
                let (start, end) = region.expect("checked above");
                let region_len = (end - start) as f64;
                if region_len <= 1.0 {
                    start as f64
                } else {
                    start as f64 + (grain.read_pos - start as f64).rem_euclid(region_len)
                }
            } else {
                grain.read_pos.rem_euclid(total_frames as f64)
            };
            let normalized_position =
                ((frame_pos * inv_total) as f32).clamp(0.0, 1.0 - f32::EPSILON);
            let normalized_age = (grain.age as f32 / grain.length.max(1) as f32).clamp(0.0, 1.0);
            let envelope = self.envelope(grain, env_mode).clamp(0.0, 1.0);
            out[written] = GrainSnapshot {
                normalized_position,
                normalized_age,
                envelope,
            };
            written += 1;
        }
        written
    }

    /// Remove and return the installed [`SharedStereoSource`] for explicit
    /// off-thread retirement, clearing active grains without dropping the `Arc`
    /// inside this method.
    pub fn take_shared_source(&mut self) -> Option<SharedStereoSource> {
        self.clear_grains();
        self.source.take()
    }

    pub fn reset(&mut self) {
        self.reset_to(self.target);
    }

    pub fn reset_to(&mut self, params: [f32; PARAM_COUNT]) {
        self.target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut self.target, id as u32, value);
        }
        self.current.copy_from_slice(&self.target[..6]);
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            self.stamps.fill(0);
            self.generation = 1;
        }
        self.write_index = 0;
        self.captured_frames = 0;
        self.silent_frames = self.stamps.len();
        self.clear_grains();
        self.prev_trigger = 0.0;
        if let Some(seed) = self.behavior.reset_seed {
            self.random_seed = seed & LCG_SEED_MASK;
        }
        // When `behavior.reset_seed` is `None`, the seed deliberately continues
        // through reset, preserving legacy FX behavior.
    }

    fn clear_grains(&mut self) {
        self.grains.fill(Grain::default());
        self.spawn_counter = 0;
        self.pending_immediate_grain = self.behavior.immediate_first_grain;
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id == 11 {
            if !value.is_finite() {
                return false;
            }
            self.trigger_mode = value.round().clamp(0.0, 3.0) as u8;
            return true;
        }
        let was_enabled = self.target[8] >= 0.5;
        if !set_value(&mut self.target, id, value) {
            return false;
        }
        if id == 8 && was_enabled && self.target[8] < 0.5 {
            self.clear_grains();
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        if id == 11 {
            return Some(f32::from(self.trigger_mode));
        }
        self.target.get(id as usize).copied()
    }

    /// Move the capture history at graph publication without copying four
    /// seconds of audio on the real-time thread. New authored targets stay put.
    pub fn transfer_owned_history(&mut self, previous: &mut Self) -> bool {
        if self.sample_rate != previous.sample_rate
            || self.source_only
            || previous.source_only
            || self.ring[0].len() != previous.ring[0].len()
            || self.source.is_some()
            || previous.source.is_some()
        {
            return false;
        }
        std::mem::swap(&mut self.ring, &mut previous.ring);
        std::mem::swap(&mut self.stamps, &mut previous.stamps);
        self.generation = previous.generation;
        self.write_index = previous.write_index;
        self.captured_frames = previous.captured_frames;
        self.silent_frames = previous.silent_frames;
        self.grains = previous.grains;
        self.spawn_counter = previous.spawn_counter;
        self.random_seed = previous.random_seed;
        self.current = previous.current;
        true
    }

    /// Install decoded interleaved stereo outside the process callback.
    pub fn load_stereo(&mut self, stereo: Vec<f32>, source_rate: f32) -> bool {
        let Ok(shared) = SharedStereoSource::from_interleaved(
            &stereo,
            source_rate,
            self.sample_rate,
            DEFAULT_MAX_SOURCE_FRAMES,
        ) else {
            return false;
        };
        self.install_shared_source(shared).is_ok()
    }

    fn source_length(&self) -> usize {
        self.source.as_ref().map_or(0, SharedStereoSource::frames)
    }

    /// Active half-open frame crop `[start, end)` within the preloaded source.
    ///
    /// Returns `None` when no source is installed or when `regionStart >= regionEnd`
    /// (empty or reversed range) or the mapped crop rounds to 0 frames — silencing
    /// output cleanly rather than exposing adjacent samples outside the crop.
    ///
    /// Stale-grain containment: if the crop shrinks while grains are already
    /// sounding, both [`Self::read_source_stereo`] and the per-sample read-head
    /// advance wrap strictly inside the live `[start, end)` (or silence when
    /// `None`), so an already-active grain never reads outside the current crop.
    pub fn source_region_bounds(&self) -> Option<(usize, usize)> {
        let source_len = self.source_length();
        if source_len == 0 {
            return None;
        }
        let r0 = self.target[9];
        let r1 = self.target[10];
        if !r0.is_finite() || !r1.is_finite() || r0 >= r1 {
            return None;
        }
        let start = ((r0 * source_len as f32).round() as usize).min(source_len);
        let end = ((r1 * source_len as f32).round() as usize).min(source_len);
        if end <= start {
            return None;
        }
        Some((start, end))
    }

    fn next_float(&mut self) -> f32 {
        self.random_seed =
            self.random_seed.wrapping_mul(0x5deece66d).wrapping_add(11) & 0xffffffffffff;
        let raw = (self.random_seed >> 16) as u32;
        (raw as f32 / 4_294_967_296.0_f32).min(1.0 - f32::EPSILON)
    }

    fn spawn_grain(&mut self) {
        let Some(index) = self.grains.iter().position(|grain| !grain.active) else {
            return;
        };
        let length = (self.current[0] * 0.001 * self.sample_rate) as i32;
        let length = length.max(4);
        let has_source = self.source.is_some();
        let (base, max_offset, region_start, region_len) = if has_source {
            let Some((start, end)) = self.source_region_bounds() else {
                return;
            };
            let region_len = end - start;
            let max_offset = region_len.saturating_sub(1) as f64;
            (
                f64::from(self.current[2]) * max_offset,
                max_offset,
                start as f64,
                region_len,
            )
        } else {
            // In live Capture mode, scale `position` across the actually-captured
            // history behind the write head so `position = 0.5` produces live grains
            // immediately instead of reading unwritten zeros for 2 seconds.
            let max_cap = self.captured_frames.min(self.stamps.len()) as i32;
            let max_offset = (max_cap - length - 1).max(0) as f64;
            let lag = if max_offset > 0.0 {
                (f64::from(self.current[2]) * max_offset).clamp(0.0, max_offset)
            } else {
                // Before a full grain has filled, anchor near the start of captured history.
                (max_cap.saturating_sub(1) as f64 * f64::from(self.current[2])).max(0.0)
            };
            (lag, max_offset.max(1.0), 0.0, 0)
        };
        let spray_range = f64::from(self.current[4]) * 0.2 * max_offset;
        let spray = (f64::from(self.next_float()) * 2.0 - 1.0) * spray_range;
        let start = region_start + (base + spray).clamp(0.0, max_offset);
        self.grains[index] = Grain {
            active: true,
            read_pos: if has_source {
                if region_len <= 1 {
                    region_start
                } else {
                    region_start + (start - region_start).rem_euclid(region_len as f64)
                }
            } else {
                // Offset at least `length` behind write head when possible so a forward
                // grain at pitch=0 reads valid captured samples rather than overtaking write_index.
                let min_lag = (length as f64).min(self.captured_frames.saturating_sub(1) as f64);
                self.write_index as f64 - start.max(min_lag)
            },
            increment: 2.0_f64.powf(f64::from(self.current[3]) / 12.0),
            age: 0,
            length,
        };
    }

    #[inline(always)]
    fn read_ring_stereo(&self, pos: f64) -> (f32, f32) {
        let size = self.stamps.len();
        let mask = self.ring_mask;
        let size_f = size as f64;
        let mut wrapped = pos;
        if wrapped < 0.0 {
            wrapped += size_f;
            if wrapped < 0.0 {
                wrapped = wrapped.rem_euclid(size_f);
            }
        } else if wrapped >= size_f {
            wrapped -= size_f;
            if wrapped >= size_f {
                wrapped = wrapped.rem_euclid(size_f);
            }
        }
        let base = wrapped as usize;
        let weights = cubic_weights((wrapped - base as f64) as f32);
        let mut out = (0.0, 0.0);
        for (offset, weight) in weights.into_iter().enumerate() {
            let index = (base + mask + offset) & mask;
            // Slots from before the last reset still hold old audio.
            if self.stamps[index] == self.generation {
                out.0 += self.ring[0][index] * weight;
                out.1 += self.ring[1][index] * weight;
            }
        }
        out
    }

    #[inline(always)]
    fn read_source_stereo(&self, pos: f64, start: usize, end: usize) -> (f32, f32) {
        let Some(source) = &self.source else {
            return (0.0, 0.0);
        };
        let region_len = end.saturating_sub(start);
        if region_len == 0 {
            return (0.0, 0.0);
        }
        let samples = source.as_interleaved();
        if region_len == 1 {
            return (samples[start * 2], samples[start * 2 + 1]);
        }
        let rel = (pos - start as f64).rem_euclid(region_len as f64);
        let base = (rel as usize).min(region_len - 1);
        let weights = cubic_weights(((rel - base as f64) as f32).clamp(0.0, 1.0));
        let mut out = (0.0, 0.0);
        for (offset, weight) in weights.into_iter().enumerate() {
            let rel_idx = (base + region_len + offset - 1) % region_len;
            let index = start + rel_idx;
            out.0 += samples[index * 2] * weight;
            out.1 += samples[index * 2 + 1] * weight;
        }
        out
    }

    #[inline(always)]
    fn envelope(&self, grain: &Grain, env_mode: u32) -> f32 {
        let t = grain.age as f32 / grain.length.max(1) as f32;
        let pi = std::f32::consts::PI;
        match env_mode {
            1 => 1.0 - (2.0 * t - 1.0).abs(),
            2 => 0.42 - 0.5 * (2.0 * pi * t).cos() + 0.08 * (4.0 * pi * t).cos(),
            3 if t < 0.25 => {
                let idx =
                    ((t * 2.0) * HANN_LUT_SIZE as f32).clamp(0.0, HANN_LUT_SIZE as f32) as usize;
                self.hann_lut[idx]
            }
            3 if t > 0.75 => {
                let idx = (((1.0 - t) * 2.0) * HANN_LUT_SIZE as f32)
                    .clamp(0.0, HANN_LUT_SIZE as f32) as usize;
                self.hann_lut[idx]
            }
            3 | 4 => 1.0,
            _ => {
                let fidx = (t * HANN_LUT_SIZE as f32).clamp(0.0, HANN_LUT_SIZE as f32);
                let i0 = fidx as usize;
                let i1 = (i0 + 1).min(HANN_LUT_SIZE);
                let frac = fidx - i0 as f32;
                self.hann_lut[i0] + (self.hann_lut[i1] - self.hann_lut[i0]) * frac
            }
        }
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        self.process_planar_with_trigger(input, None, output, None);
    }

    pub fn process_planar_with_trigger(
        &mut self,
        input: [&[f32]; 2],
        trigger: Option<&[f32]>,
        output: [&mut [f32]; 2],
        mut cloud_activity: Option<&mut [f32]>,
    ) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        if self.target[8] < 0.5 {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            if let Some(act) = cloud_activity.as_deref_mut() {
                let n = frames.min(act.len());
                act[..n].fill(0.0);
            }
            self.clear_grains();
            return;
        }

        let frozen = self.target[6] >= 0.5;
        let has_source = self.source.is_some();
        let ring_len = self.stamps.len();
        let ring_mask = self.ring_mask;

        // Source-only voice with no source installed yet: never touch empty
        // capture rings/stamps, output dry passthrough (silence when wetMix=1).
        if self.source_only && !has_source {
            for i in 0..frames {
                for id in 0..6 {
                    let diff = self.target[id] - self.current[id];
                    if diff != 0.0 {
                        self.current[id] += diff * self.smooth;
                    }
                }
                let dry = 1.0 - self.current[5];
                out_l[i] = in_l[i] * dry;
                out_r[i] = in_r[i] * dry;
            }
            if let Some(act) = cloud_activity.as_deref_mut() {
                let n = frames.min(act.len());
                act[..n].fill(0.0);
            }
            self.clear_grains();
            return;
        }

        // Fast dry bypass when wetMix has settled at 0: still keep live capture ring warm so
        // ramping wetMix or engaging Freeze later sounds seamless, but skip all 64 grains!
        // In preloaded source mode, only bypass once wetMix has reached exact 0.0 so mid-ramp
        // transitions stay strictly invariant across arbitrary block partitions.
        let fast_dry_bypass = if has_source {
            self.target[5] == 0.0 && self.current[5] == 0.0
        } else {
            self.target[5] <= 1e-5 && self.current[5] <= 1e-5
        };
        if fast_dry_bypass {
            if !frozen && !has_source {
                let mut peak = 0.0f32;
                for i in 0..frames {
                    let l = in_l[i];
                    let r = in_r[i];
                    peak = peak.max(l.abs().max(r.abs()));
                    let w = self.write_index;
                    self.ring[0][w] = l;
                    self.ring[1][w] = r;
                    self.stamps[w] = self.generation;
                    self.write_index = (w + 1) & ring_mask;
                }
                self.captured_frames = self.captured_frames.saturating_add(frames).min(ring_len);
                if peak > 1e-7 {
                    self.silent_frames = 0;
                } else {
                    self.silent_frames = self.silent_frames.saturating_add(frames).min(ring_len);
                }
            }
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
            if let Some(act) = cloud_activity.as_deref_mut() {
                let n = frames.min(act.len());
                act[..n].fill(0.0);
            }
            self.current.copy_from_slice(&self.target[..6]);
            self.clear_grains();
            return;
        }

        // Silent-sleep in live Capture mode when ring is completely silent and not frozen.
        let mut in_peak = 0.0f32;
        if !has_source {
            for i in 0..frames {
                let a = in_l[i].abs().max(in_r[i].abs());
                if a > in_peak {
                    in_peak = a;
                }
            }
            if in_peak <= 1e-7 && !frozen && self.silent_frames >= ring_len {
                out_l[..frames].fill(0.0);
                out_r[..frames].fill(0.0);
                if let Some(act) = cloud_activity.as_deref_mut() {
                    let n = frames.min(act.len());
                    act[..n].fill(0.0);
                }
                self.current.copy_from_slice(&self.target[..6]);
                self.clear_grains();
                return;
            }
        }

        let use_density = match self.trigger_mode {
            0 => trigger.is_none(),
            1 => true,
            2 => false,
            _ => true,
        };
        let use_trigger = match self.trigger_mode {
            0 => trigger.is_some(),
            1 => false,
            _ => trigger.is_some(),
        };

        let env_mode = self.target[7] as u32;
        let active_region = if has_source {
            self.source_region_bounds()
        } else {
            None
        };
        for i in 0..frames {
            for id in 0..6 {
                let diff = self.target[id] - self.current[id];
                if diff != 0.0 {
                    self.current[id] += diff * self.smooth;
                }
            }
            if !frozen && !has_source {
                let w = self.write_index;
                self.ring[0][w] = in_l[i];
                self.ring[1][w] = in_r[i];
                self.stamps[w] = self.generation;
                self.write_index = (w + 1) & ring_mask;
                if self.captured_frames < ring_len {
                    self.captured_frames += 1;
                }
            }
            if use_trigger
                && let Some(trig) = trigger
                && i < trig.len()
            {
                let t = if trig[i].is_finite() { trig[i] } else { 0.0 };
                if t > 0.5 && self.prev_trigger <= 0.5 {
                    self.spawn_grain();
                }
                self.prev_trigger = t;
            }
            if use_density {
                if self.pending_immediate_grain {
                    self.pending_immediate_grain = false;
                    self.spawn_counter = 0;
                    self.spawn_grain();
                } else {
                    let interval = (self.sample_rate / self.current[1].max(1.0)) as i32;
                    self.spawn_counter += 1;
                    if self.spawn_counter >= interval.max(1) {
                        self.spawn_counter = 0;
                        self.spawn_grain();
                    }
                }
            }
            let mut wet_l = 0.0f32;
            let mut wet_r = 0.0f32;
            let mut sum_w = 0.0f32;
            let mut active_count = 0usize;
            for index in 0..self.grains.len() {
                let grain = self.grains[index];
                if !grain.active {
                    continue;
                }
                active_count += 1;
                let env = self.envelope(&grain, env_mode);
                let (gl, gr) = if has_source {
                    if let Some((start, end)) = active_region {
                        self.read_source_stereo(grain.read_pos, start, end)
                    } else {
                        (0.0, 0.0)
                    }
                } else {
                    self.read_ring_stereo(grain.read_pos)
                };
                wet_l += gl * env;
                wet_r += gr * env;
                sum_w += env;
                let grain = &mut self.grains[index];
                if let Some((start, end)) = active_region {
                    let region_len = (end - start) as f64;
                    grain.read_pos = if region_len <= 1.0 {
                        start as f64
                    } else {
                        start as f64
                            + (grain.read_pos + grain.increment - start as f64)
                                .rem_euclid(region_len)
                    };
                } else {
                    grain.read_pos += grain.increment;
                }
                grain.age += 1;
                if grain.age >= grain.length {
                    grain.active = false;
                }
            }
            if let Some(act) = cloud_activity.as_deref_mut()
                && i < act.len()
            {
                act[i] = active_count as f32 / MAX_GRAINS as f32;
            }
            // In live neutral pass-through (pitch=0, position=0, spray=0, !frozen), all
            // active grains read phase-coherently; exact window normalization removes the
            // Hann overlap-add ripple. Smoothly crossfade to constant-power cloud scaling
            // as pitch, spray, or position scatter the grains.
            let overlap = self.current[0] * 0.001 * self.current[1];
            let cloud_gain = if overlap > FREE_OVERLAP {
                (FREE_OVERLAP / overlap).sqrt()
            } else {
                1.0
            };
            let coherent = if !has_source && !frozen {
                let dev = (self.current[3].abs() * 2.0).max(self.current[4] * 10.0);
                (1.0 - dev).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let coherent_gain = if sum_w > 1e-4 {
                (1.0 / sum_w).min(4.0)
            } else {
                0.0
            };
            let gain = cloud_gain * (1.0 - coherent) + coherent_gain * coherent;
            wet_l *= gain;
            wet_r *= gain;
            let wet_mix = self.current[5];
            let dry = 1.0 - wet_mix;
            out_l[i] = in_l[i] * dry + wet_l * wet_mix;
            out_r[i] = in_r[i] * dry + wet_r * wet_mix;
        }
        if !has_source {
            if in_peak > 1e-7 || frozen {
                self.silent_frames = 0;
            } else {
                self.silent_frames = self.silent_frames.saturating_add(frames).min(ring_len);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_clears_grains_and_output() {
        let mut node = Granulator::new(
            48_000.0,
            128,
            [50.0, 100.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0],
        );
        let one = [1.0; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        for _ in 0..8 {
            node.process_planar([&one, &one], [&mut left, &mut right]);
        }
        assert!(node.grains.iter().any(|grain| grain.active));
        node.set_parameter(8, 0.0);
        node.process_planar([&one, &one], [&mut left, &mut right]);
        assert!(left.iter().all(|sample| *sample == 0.0));
        assert!(node.grains.iter().all(|grain| !grain.active));
    }

    #[test]
    fn preloaded_source_generates_grains_without_live_capture() {
        let mut node = Granulator::new(
            48_000.0,
            128,
            [50.0, 100.0, 0.0, 0.0, 0.0, 1.0, 0.0, 4.0, 1.0, 0.0, 1.0],
        );
        assert!(node.load_stereo(vec![0.4, -0.2, 0.4, -0.2, 0.4, -0.2], 48_000.0));
        let zero = [0.0; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        for _ in 0..8 {
            node.process_planar([&zero, &zero], [&mut left, &mut right]);
        }
        assert!(left.iter().any(|sample| *sample > 0.3));
        assert!(right.iter().any(|sample| *sample < -0.1));
        assert_eq!(node.write_index, 0);
    }

    #[test]
    fn preloaded_source_resamples_to_graph_rate_before_processing() {
        let mut node = Granulator::new(48_000.0, 128, DEFAULTS);
        assert!(node.load_stereo(vec![0.0, 0.0, 1.0, -1.0, 0.0, 0.0], 24_000.0));
        assert_eq!(node.source_length(), 6);
        let source = node.source.as_ref().unwrap().as_interleaved();
        assert!((source[2] - 0.5).abs() < 1.0e-6);
        assert!((source[3] + 0.5).abs() < 1.0e-6);
    }

    #[test]
    fn transfers_frozen_capture_without_losing_new_targets() {
        let settings = [60.0, 100.0, 0.02, 0.0, 0.0, 1.0, 0.0, 4.0, 1.0, 0.0, 1.0];
        let mut old = Granulator::new(48_000.0, 128, settings);
        let input = [0.6; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        for _ in 0..96 {
            old.process_planar([&input, &input], [&mut left, &mut right]);
        }
        let old_write = old.write_index;
        let mut next_settings = settings;
        next_settings[6] = 1.0; // Hold the capture after publication.
        next_settings[5] = 0.8;
        let mut next = Granulator::new(48_000.0, 128, next_settings);
        assert!(next.transfer_owned_history(&mut old));
        assert_eq!(next.write_index, old_write);
        assert_eq!(next.target_parameter(6), Some(1.0));
        assert_eq!(next.target_parameter(5), Some(0.8));
        let silence = [0.0; 128];
        next.process_planar([&silence, &silence], [&mut left, &mut right]);
        assert_eq!(next.write_index, old_write);
        assert!(left.iter().any(|sample| *sample > 0.01));
    }

    #[test]
    fn frozen_capture_keeps_sounding_after_input_stops() {
        let mut node = Granulator::new(
            48_000.0,
            128,
            [85.0, 32.0, 0.04, 0.0, 0.28, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0],
        );
        let input = [0.3; 128];
        let silence = [0.0; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        for _ in 0..1600 {
            node.process_planar([&input, &input], [&mut left, &mut right]);
        }
        node.set_parameter(6, 1.0);
        let mut last_peak = 0.0_f32;
        for block in 0..750 {
            node.process_planar([&silence, &silence], [&mut left, &mut right]);
            if block >= 740 {
                last_peak = last_peak.max(left.iter().copied().fold(0.0_f32, f32::max));
            }
        }
        assert!(
            last_peak > 0.01,
            "frozen ring fell silent: peak {last_peak}"
        );
    }

    #[test]
    fn capture_mode_default_position_sounds_immediately() {
        let mut node = Granulator::new(48_000.0, 128, DEFAULTS);
        let input = [0.5f32; 128];
        let mut left = [0.0f32; 128];
        let mut right = [0.0f32; 128];
        let mut peak = 0.0f32;
        // 0.25 seconds = ~94 blocks of 128 @ 48 kHz
        for _ in 0..96 {
            node.process_planar([&input, &input], [&mut left, &mut right]);
            peak = peak.max(left.iter().fold(0.0f32, |m, v| m.max(v.abs())));
        }
        assert!(
            peak > 0.1,
            "live capture at default position=0.5 must sound within 0.25s, got peak={peak}"
        );
    }

    #[test]
    fn granulator_high_frame_index_at_minus_24_semitones_does_not_freeze() {
        // Above 2^22 = 4,194,304 frames, f32 ULP is 0.5 > 0.25 (the -24 st increment).
        // With f64 phase accumulation, playback past frame 4,500,000 advances cleanly.
        let total_frames = 4_504_096usize;
        let region_start = 4_500_000usize;
        let mut interleaved = vec![0.0f32; total_frames * 2];
        for frame in region_start..total_frames {
            let phase = (frame - region_start) as f32 * 0.05;
            let sample = phase.sin();
            interleaved[frame * 2] = sample;
            interleaved[frame * 2 + 1] = sample;
        }
        let shared =
            SharedStereoSource::from_interleaved(&interleaved, 48_000.0, 48_000.0, total_frames)
                .unwrap();

        let r0 = region_start as f32 / total_frames as f32;
        let mut node = Granulator::new_source_only(
            48_000.0,
            [
                200.0, // grain_ms
                5.0,   // density
                0.0,   // position (start of cropped region)
                -24.0, // pitch = -24 st -> increment = 0.25
                0.0,   // spray
                1.0,   // wet_mix
                0.0,   // freeze
                4.0,   // rectangular window so waveform directly tracks read_pos
                1.0,   // enabled
                r0,    // regionStart >= 4,500,000
                1.0,   // regionEnd
            ],
            shared,
        )
        .unwrap()
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(1),
            immediate_first_grain: true,
        });
        node.reset();

        let silence = [0.0f32; 128];
        let mut left = [0.0f32; 128];
        let mut right = [0.0f32; 128];
        node.process_planar([&silence, &silence], [&mut left, &mut right]);

        let active = node.grains.iter().find(|g| g.active).expect("active grain");
        assert!(
            active.read_pos >= region_start as f64 + 31.0,
            "grain phase froze instead of advancing by 128 * 0.25 = 32 frames: read_pos={}",
            active.read_pos
        );
        let min_s = left.iter().copied().fold(f32::INFINITY, f32::min);
        let max_s = left.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(
            max_s - min_s > 0.5,
            "rendered audio froze at constant sample: min={min_s} max={max_s}"
        );
    }

    #[test]
    fn preloaded_downconversion_rejects_ultrasonic_aliasing_and_preserves_passband() {
        let src_rate = 96_000.0f32;
        let dst_rate = 48_000.0f32;
        let src_frames = 9_600usize;
        // 30 kHz ultrasonic tone on left, silence on right -> would fold to 18 kHz without LPF.
        let mut interleaved = vec![0.0f32; src_frames * 2];
        let mut left_planar = vec![0.0f32; src_frames];
        let right_planar = vec![0.0f32; src_frames];
        for i in 0..src_frames {
            let v =
                (std::f64::consts::TAU * 30_000.0 * i as f64 / f64::from(src_rate)).sin() as f32;
            interleaved[i * 2] = v;
            left_planar[i] = v;
        }

        let tone_amp = |samples: &[f32], freq_hz: f64, sr: f64| -> (f64, f64) {
            let n = samples.len() / 2;
            let (mut re, mut im) = (0.0f64, 0.0f64);
            let mut right_peak = 0.0f64;
            for i in 0..n {
                let phase = std::f64::consts::TAU * freq_hz * i as f64 / sr;
                let l = f64::from(samples[i * 2]);
                re += l * phase.cos();
                im += l * phase.sin();
                right_peak = right_peak.max(f64::from(samples[i * 2 + 1].abs()));
            }
            (2.0 * re.hypot(im) / n as f64, right_peak)
        };

        let shared_interleaved = SharedStereoSource::from_interleaved(
            &interleaved,
            src_rate,
            dst_rate,
            DEFAULT_MAX_SOURCE_FRAMES,
        )
        .unwrap();
        let (folded_amp, right_peak) = tone_amp(
            shared_interleaved.as_interleaved(),
            18_000.0,
            f64::from(dst_rate),
        );
        assert!(
            folded_amp < 1e-4,
            "30 kHz -> 18 kHz folded alias must be < -80 dBFS (1e-4), got {folded_amp:.6}"
        );
        assert!(
            right_peak < 1e-7,
            "silent right channel leaked: {right_peak}"
        );

        let shared_planar = SharedStereoSource::from_planar(
            &left_planar,
            &right_planar,
            src_rate,
            dst_rate,
            DEFAULT_MAX_SOURCE_FRAMES,
        )
        .unwrap();
        let (planar_folded, _) = tone_amp(
            shared_planar.as_interleaved(),
            18_000.0,
            f64::from(dst_rate),
        );
        assert!(
            planar_folded < 1e-4,
            "planar 30 kHz -> 18 kHz folded alias must be < -80 dBFS, got {planar_folded:.6}"
        );

        // Passband 16 kHz tone at 96 kHz must survive 96 -> 48 kHz within 0.1 dB.
        let mut passband = vec![0.0f32; src_frames * 2];
        for i in 0..src_frames {
            let v =
                (std::f64::consts::TAU * 16_000.0 * i as f64 / f64::from(src_rate)).sin() as f32;
            passband[i * 2] = v;
            passband[i * 2 + 1] = v;
        }
        let shared_pass = SharedStereoSource::from_interleaved(
            &passband,
            src_rate,
            dst_rate,
            DEFAULT_MAX_SOURCE_FRAMES,
        )
        .unwrap();
        let (pass_amp, _) = tone_amp(shared_pass.as_interleaved(), 16_000.0, f64::from(dst_rate));
        let pass_err_db = (20.0 * pass_amp.log10()).abs();
        assert!(
            pass_err_db < 0.1,
            "16 kHz passband gain error must be < 0.1 dB, got {pass_err_db:.4} dB (amp={pass_amp:.5})"
        );
    }
}
