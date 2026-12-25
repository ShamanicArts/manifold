//! Zero-allocation piecewise tempo and meter map for real-time transport math.
//!
//! Construction and validation happen off the audio thread. Every query method
//! runs in `O(log N)` using binary search and closed-form math over immutable
//! slices: no locks, no heap allocations, no panics.
//!
//! PPQ is measured in quarter notes: one PPQ unit is one quarter note, so a
//! `7/8` bar is `7 * 4 / 8 = 3.5` PPQ long. Tempo points are authored in PPQ;
//! each point's [`TempoCurve`] governs the ramp from that point to the next one:
//!
//! - [`TempoCurve::Step`]: hold `bpm` constant until the next point, then jump.
//! - [`TempoCurve::Linear`]: linear-in-time BPM ramp from `bpm0` to `bpm1`.
//! - [`TempoCurve::Exponential`]: geometric-in-time BPM ramp
//!   `bpm(u) = bpm0 * (bpm1 / bpm0)^(u / dur)`.
//!
//! For a linear-in-time ramp the average BPM is `0.5 * (bpm0 + bpm1)`, giving
//! segment duration `Δppq * 60 / (0.5 * (bpm0 + bpm1))`. For an exponential
//! ramp `r = bpm1 / bpm0`, `Δppq = bpm0 * dur * (r - 1) / (60 * ln(r))`, giving
//! `dur = Δppq * 60 * ln(r) / (bpm0 * (r - 1))`, falling back to a linear ramp
//! when `|r - 1| < 1e-9`.

use std::fmt;

/// Tempo interpolation shape between a tempo point and the following point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TempoCurve {
    /// Hold `bpm` constant until the next point.
    Step,
    /// Linear-in-time BPM ramp from this point's BPM to the next point's BPM.
    Linear,
    /// Exponential-in-time BPM ramp from this point's BPM to the next point's BPM.
    Exponential,
}

/// A tempo automation point authored in quarter-note PPQ.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoPoint {
    pub ppq: f64,
    pub bpm: f64,
    pub curve: TempoCurve,
}

/// A time-signature change point authored in quarter-note PPQ.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeterPoint {
    pub ppq: f64,
    pub numerator: u16,
    pub denominator: u16,
}

/// Validation error returned when constructing a [`TempoMap`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TempoMapError {
    /// BPM is finite but outside `1.0..=999.0`.
    InvalidBpm,
    /// Time signature is invalid (numerator outside `1..=64`, or denominator
    /// not a power of two in `1..=32`).
    InvalidMeter,
    /// Points are not strictly increasing, a tempo point does not start at
    /// `ppq == 0.0`, or a point has negative PPQ.
    UnsortedPoints,
    /// Two tempo points or two meter points share the same PPQ.
    DuplicatePpq,
    /// A point coordinate or BPM is `NaN` or infinite.
    NonFinite,
    /// At least one tempo point is required.
    EmptyTempoPoints,
    /// A sample-rate-dependent operation received a non-positive or non-finite
    /// sample rate.
    InvalidSampleRate,
}

impl fmt::Display for TempoMapError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidBpm => write!(formatter, "tempo BPM must be finite and in 1..=999"),
            Self::InvalidMeter => write!(formatter, "invalid time signature"),
            Self::UnsortedPoints => write!(formatter, "tempo or meter points are unsorted"),
            Self::DuplicatePpq => write!(formatter, "duplicate PPQ point"),
            Self::NonFinite => write!(formatter, "non-finite tempo map value"),
            Self::EmptyTempoPoints => write!(formatter, "tempo map requires at least one point"),
            Self::InvalidSampleRate => write!(formatter, "sample rate must be finite and positive"),
        }
    }
}

impl std::error::Error for TempoMapError {}

/// Position of a PPQ coordinate within the meter map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarBeatPosition {
    /// Zero-based bar index.
    pub bar: u64,
    /// Quarter-note beats elapsed since `bar_start_ppq`.
    pub beat: f64,
    /// PPQ at which the containing bar starts.
    pub bar_start_ppq: f64,
    /// Length of the containing bar in quarter-note beats.
    pub beats_per_bar: f64,
    pub numerator: u16,
    pub denominator: u16,
}

/// Maximum number of piecewise tempo segments captured inline in one [`TransportSpan`].
pub const MAX_SPAN_TEMPO_SEGMENTS: usize = 8;

/// One piecewise tempo segment within a [`TransportSpan`] in normalized block time `[0.0, 1.0]`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpanTempoSegment {
    pub start_frac: f64,
    pub end_frac: f64,
    pub start_ppq: f64,
    pub end_ppq: f64,
    pub start_bpm: f64,
    pub end_bpm: f64,
    /// `0` = Step, `1` = Linear, `2` = Exponential.
    pub curve: u8,
}

impl SpanTempoSegment {
    pub const fn zeroed() -> Self {
        Self {
            start_frac: 0.0,
            end_frac: 0.0,
            start_ppq: 0.0,
            end_ppq: 0.0,
            start_bpm: 120.0,
            end_bpm: 120.0,
            curve: 0,
        }
    }

    #[inline]
    fn ppq_at_frac(&self, s: f64) -> f64 {
        let span_frac = self.end_frac - self.start_frac;
        if !span_frac.is_finite() || span_frac <= 0.0 {
            return self.start_ppq;
        }
        let local_s = ((s - self.start_frac) / span_frac).clamp(0.0, 1.0);
        let delta = self.end_ppq - self.start_ppq;
        match self.curve {
            1 => {
                let v0 = self.start_bpm;
                let v1 = self.end_bpm;
                let mean = 0.5 * (v0 + v1);
                if v0.is_finite() && v1.is_finite() && v0 > 0.0 && v1 > 0.0 && mean > 0.0 {
                    let shape = (v0 * local_s + 0.5 * (v1 - v0) * local_s * local_s) / mean;
                    let ppq = self.start_ppq + delta * shape;
                    if ppq.is_finite() {
                        return ppq;
                    }
                }
                self.start_ppq + delta * local_s
            }
            2 => {
                let v0 = self.start_bpm;
                let v1 = self.end_bpm;
                if v0.is_finite() && v1.is_finite() && v0 > 0.0 && v1 > 0.0 {
                    let ratio = v1 / v0;
                    if (ratio - 1.0).abs() > 1e-9 {
                        let shape = (ratio.ln() * local_s).exp_m1() / (ratio - 1.0);
                        let ppq = self.start_ppq + delta * shape;
                        if ppq.is_finite() {
                            return ppq;
                        }
                    }
                }
                self.start_ppq + delta * local_s
            }
            _ => self.start_ppq + delta * local_s,
        }
    }
}

/// Flat, `#[repr(C)]` transport summary for one audio block.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransportSpan {
    pub start_ppq: f64,
    pub end_ppq: f64,
    pub start_bpm: f64,
    pub end_bpm: f64,
    pub bar_start_ppq: f64,
    /// Loop start PPQ when a loop is active for this block, else `0.0`.
    pub loop_start_ppq: f64,
    /// Loop end PPQ when a loop is active for this block, else `0.0`.
    pub loop_end_ppq: f64,
    pub time_sig_num: u16,
    pub time_sig_den: u16,
    /// `-1` if no loop wrap occurs inside this block, otherwise the sample
    /// offset in `0..frames` where the transport wrapped to the loop start.
    pub loop_wrap_sample: i32,
    pub valid: bool,
    /// Inline piecewise tempo segments covering `[0.0, 1.0]` for non-wrapping blocks.
    pub tempo_segments: [SpanTempoSegment; MAX_SPAN_TEMPO_SEGMENTS],
    /// Number of valid entries in `tempo_segments` (`0` uses endpoint fallback).
    pub tempo_segment_count: u8,
}

impl TransportSpan {
    /// Evaluate the sub-block PPQ at `frame`.
    ///
    /// When piecewise tempo segments are present (`tempo_segment_count > 0`)
    /// each segment is integrated exactly according to its curve (`Step`,
    /// `Linear`, or `Exponential`) so mid-block tempo jumps never smear beat
    /// crossings. When `tempo_segment_count == 0`, continuous spans fall back
    /// to the linear-in-time BPM ramp between `start_bpm` and `end_bpm`. When
    /// `loop_wrap_sample >= 0` the span is split at the wrap sample: frames
    /// before the wrap advance monotonically from `start_ppq` to `loop_end_ppq`,
    /// and frames from the wrap onward advance monotonically from
    /// `loop_start_ppq` to `end_ppq`.
    #[inline]
    pub fn ppq_at_frame(&self, frame: usize, frames: usize) -> f64 {
        if frames == 0 {
            return self.start_ppq;
        }
        if frame >= frames {
            return self.end_ppq;
        }
        if self.loop_wrap_sample >= 0 {
            let wrap = (self.loop_wrap_sample as usize).min(frames);
            if frame >= wrap {
                let post_frames = frames - wrap;
                if post_frames == 0 {
                    return self.end_ppq;
                }
                let s = (frame - wrap) as f64 / post_frames as f64;
                return self.loop_start_ppq + (self.end_ppq - self.loop_start_ppq) * s;
            }
            // frame < wrap: wrap > 0 here, advance toward loop_end_ppq.
            let s = frame as f64 / wrap as f64;
            return self.start_ppq + (self.loop_end_ppq - self.start_ppq) * s;
        }
        if frame == 0 {
            return self.start_ppq;
        }
        let s = frame as f64 / frames as f64;
        if self.tempo_segment_count > 0 {
            let seg_count = (self.tempo_segment_count as usize).min(MAX_SPAN_TEMPO_SEGMENTS);
            let segments = &self.tempo_segments[..seg_count];
            let mut chosen = segments[seg_count - 1];
            for seg in segments {
                if s < seg.end_frac {
                    chosen = *seg;
                    break;
                }
            }
            return chosen.ppq_at_frac(s);
        }
        let delta = self.end_ppq - self.start_ppq;
        let v0 = self.start_bpm;
        let v1 = self.end_bpm;
        let mean = 0.5 * (v0 + v1);
        if v0.is_finite() && v1.is_finite() && v0 > 0.0 && v1 > 0.0 && mean > 0.0 {
            let shape = (v0 * s + 0.5 * (v1 - v0) * s * s) / mean;
            let ppq = self.start_ppq + delta * shape;
            if ppq.is_finite() {
                return ppq;
            }
        }
        self.start_ppq + delta * s
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum SegmentKind {
    Step,
    Linear { slope_per_sec: f64 },
    Exponential { ln_ratio: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct TempoSegment {
    start_ppq: f64,
    end_ppq: f64,
    start_sec: f64,
    dur_sec: f64,
    start_bpm: f64,
    end_bpm: f64,
    kind: SegmentKind,
}

impl TempoSegment {
    /// BPM as a function of elapsed segment time `u` in seconds.
    #[inline]
    fn bpm_at_u(&self, u: f64) -> f64 {
        let u = u.clamp(0.0, self.dur_sec);
        match self.kind {
            SegmentKind::Step => self.start_bpm,
            SegmentKind::Linear { slope_per_sec } => self.start_bpm + slope_per_sec * u,
            SegmentKind::Exponential { ln_ratio } => {
                if u <= 0.0 {
                    self.start_bpm
                } else if u >= self.dur_sec {
                    self.end_bpm
                } else {
                    self.start_bpm * (ln_ratio * (u / self.dur_sec)).exp()
                }
            }
        }
    }

    /// Elapsed segment time `u` in seconds for a PPQ inside this segment.
    #[inline]
    fn u_from_ppq(&self, ppq: f64) -> f64 {
        let span_ppq = (self.end_ppq - self.start_ppq).max(0.0);
        let delta = (ppq - self.start_ppq).clamp(0.0, span_ppq);
        let u = match self.kind {
            SegmentKind::Step => delta * 60.0 / self.start_bpm,
            SegmentKind::Linear { slope_per_sec } => {
                // Solve 0.5 * slope * u^2 + bpm0 * u = 60 * delta using the
                // numerically stable conjugate form (no cancellation as slope
                // approaches zero).
                let disc =
                    (self.start_bpm * self.start_bpm + 120.0 * slope_per_sec * delta).max(0.0);
                let denom = self.start_bpm + disc.sqrt();
                if denom > 0.0 {
                    120.0 * delta / denom
                } else {
                    delta * 60.0 / self.start_bpm
                }
            }
            SegmentKind::Exponential { ln_ratio } => {
                if self.dur_sec <= 0.0 || ln_ratio == 0.0 {
                    delta * 60.0 / self.start_bpm
                } else {
                    let rate = ln_ratio / self.dur_sec;
                    let arg = 60.0 * rate * delta / self.start_bpm;
                    if arg <= -1.0 {
                        self.dur_sec
                    } else {
                        arg.ln_1p() / rate
                    }
                }
            }
        };
        u.clamp(0.0, self.dur_sec)
    }

    /// PPQ coordinate for elapsed segment time `u` in seconds.
    #[inline]
    fn ppq_at_u(&self, u: f64) -> f64 {
        let u = u.clamp(0.0, self.dur_sec);
        let delta = match self.kind {
            SegmentKind::Step => self.start_bpm * u / 60.0,
            SegmentKind::Linear { slope_per_sec } => {
                (self.start_bpm * u + 0.5 * slope_per_sec * u * u) / 60.0
            }
            SegmentKind::Exponential { ln_ratio } => {
                if self.dur_sec <= 0.0 || ln_ratio == 0.0 {
                    self.start_bpm * u / 60.0
                } else {
                    let rate = ln_ratio / self.dur_sec;
                    self.start_bpm * (rate * u).exp_m1() / (60.0 * rate)
                }
            }
        };
        let span_ppq = (self.end_ppq - self.start_ppq).max(0.0);
        self.start_ppq + delta.clamp(0.0, span_ppq)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct MeterSegment {
    start_ppq: f64,
    bars_before: u64,
    beats_per_bar: f64,
    numerator: u16,
    denominator: u16,
}

/// Precomputed piecewise tempo and meter map.
///
/// All cumulative times and bar counts are resolved at construction so every
/// query is a binary search plus closed-form arithmetic.
#[derive(Clone, Debug, PartialEq)]
pub struct TempoMap {
    segments: Vec<TempoSegment>,
    meter_segments: Vec<MeterSegment>,
    first_bpm: f64,
    last_bpm: f64,
    last_ppq: f64,
    last_sec: f64,
    first_meter: (u16, u16),
}

impl TempoMap {
    /// Build a constant-tempo, constant-meter map at `ppq = 0`.
    pub fn constant(bpm: f64, num: u16, den: u16) -> Result<Self, TempoMapError> {
        Self::new(
            vec![TempoPoint {
                ppq: 0.0,
                bpm,
                curve: TempoCurve::Step,
            }],
            vec![MeterPoint {
                ppq: 0.0,
                numerator: num,
                denominator: den,
            }],
        )
    }

    /// Validate and precompute a tempo/meter map.
    ///
    /// At least one tempo point is required and the first must sit at
    /// `ppq == 0.0`. An empty meter list defaults to `4/4` at `ppq == 0.0`;
    /// a first meter point above zero is preceded by an implicit `4/4` bar map.
    pub fn new(tempos: Vec<TempoPoint>, meters: Vec<MeterPoint>) -> Result<Self, TempoMapError> {
        if tempos.is_empty() {
            return Err(TempoMapError::EmptyTempoPoints);
        }

        // Validate tempo points.
        let mut prev_ppq: Option<f64> = None;
        for (index, point) in tempos.iter().enumerate() {
            if !point.ppq.is_finite() || !point.bpm.is_finite() {
                return Err(TempoMapError::NonFinite);
            }
            if !(1.0..=999.0).contains(&point.bpm) {
                return Err(TempoMapError::InvalidBpm);
            }
            if point.ppq < 0.0 {
                return Err(TempoMapError::UnsortedPoints);
            }
            if index == 0 {
                if point.ppq != 0.0 {
                    return Err(TempoMapError::UnsortedPoints);
                }
            } else if let Some(previous) = prev_ppq {
                if point.ppq < previous {
                    return Err(TempoMapError::UnsortedPoints);
                }
                if point.ppq == previous {
                    return Err(TempoMapError::DuplicatePpq);
                }
            }
            prev_ppq = Some(point.ppq);
        }

        // Validate meter points.
        let mut prev_meter_ppq: Option<f64> = None;
        for point in &meters {
            if !point.ppq.is_finite() {
                return Err(TempoMapError::NonFinite);
            }
            if point.ppq < 0.0 {
                return Err(TempoMapError::UnsortedPoints);
            }
            if !(1..=64).contains(&point.numerator)
                || !matches!(point.denominator, 1 | 2 | 4 | 8 | 16 | 32)
            {
                return Err(TempoMapError::InvalidMeter);
            }
            if let Some(previous) = prev_meter_ppq {
                if point.ppq < previous {
                    return Err(TempoMapError::UnsortedPoints);
                }
                if point.ppq == previous {
                    return Err(TempoMapError::DuplicatePpq);
                }
            }
            prev_meter_ppq = Some(point.ppq);
        }

        // Normalize meter list: implicit 4/4 at ppq 0 when needed.
        let mut normalized_meters: Vec<MeterPoint> = Vec::with_capacity(meters.len() + 1);
        match meters.first() {
            None => normalized_meters.push(MeterPoint {
                ppq: 0.0,
                numerator: 4,
                denominator: 4,
            }),
            Some(first) => {
                if first.ppq > 0.0 {
                    normalized_meters.push(MeterPoint {
                        ppq: 0.0,
                        numerator: 4,
                        denominator: 4,
                    });
                }
                normalized_meters.extend_from_slice(&meters);
            }
        }

        // Precompute meter segments and exact cumulative bar counts.
        let mut meter_segments = Vec::with_capacity(normalized_meters.len());
        let mut bars_acc = 0.0_f64;
        let mut previous_meter_ppq = 0.0_f64;
        let mut previous_beats_per_bar = 4.0_f64;
        for (index, point) in normalized_meters.iter().enumerate() {
            if index > 0 {
                let span_ppq = point.ppq - previous_meter_ppq;
                let raw_bars = bars_acc + span_ppq / previous_beats_per_bar;
                let nearest = raw_bars.round();
                let tolerance = 1e-9 * nearest.abs().max(1.0);
                bars_acc = if (raw_bars - nearest).abs() <= tolerance {
                    nearest
                } else {
                    raw_bars.ceil()
                };
                previous_meter_ppq = point.ppq;
            }
            if !bars_acc.is_finite() || bars_acc < 0.0 || bars_acc > u64::MAX as f64 {
                return Err(TempoMapError::NonFinite);
            }
            let beats_per_bar = f64::from(point.numerator) * 4.0 / f64::from(point.denominator);
            meter_segments.push(MeterSegment {
                start_ppq: point.ppq,
                bars_before: bars_acc as u64,
                beats_per_bar,
                numerator: point.numerator,
                denominator: point.denominator,
            });
            previous_beats_per_bar = beats_per_bar;
        }
        let first_meter = normalized_meters
            .first()
            .map(|point| (point.numerator, point.denominator))
            .unwrap_or((4, 4));

        // Precompute tempo segments with exact cumulative start times.
        let mut segments = Vec::with_capacity(tempos.len().saturating_sub(1));
        let mut elapsed_sec = 0.0_f64;
        for pair in tempos.windows(2) {
            let start = pair[0];
            let next = pair[1];
            let span_ppq = next.ppq - start.ppq;
            let bpm0 = start.bpm;
            let bpm1 = next.bpm;
            if !span_ppq.is_finite() || span_ppq <= 0.0 {
                return Err(TempoMapError::NonFinite);
            }
            let (dur_sec, kind) = match start.curve {
                TempoCurve::Step => (span_ppq * 60.0 / bpm0, SegmentKind::Step),
                TempoCurve::Linear => {
                    let mean_bpm = 0.5 * (bpm0 + bpm1);
                    let dur = span_ppq * 60.0 / mean_bpm;
                    let slope_per_sec = (bpm1 - bpm0) / dur;
                    (dur, SegmentKind::Linear { slope_per_sec })
                }
                TempoCurve::Exponential => {
                    let ratio_minus_one = (bpm1 - bpm0) / bpm0;
                    if ratio_minus_one.abs() < 1e-9 {
                        // Near-equal BPMs: fall back cleanly to a linear ramp.
                        let mean_bpm = 0.5 * (bpm0 + bpm1);
                        let dur = span_ppq * 60.0 / mean_bpm;
                        let slope_per_sec = (bpm1 - bpm0) / dur;
                        (dur, SegmentKind::Linear { slope_per_sec })
                    } else {
                        let ln_ratio = ratio_minus_one.ln_1p();
                        let dur = span_ppq * 60.0 * ln_ratio / (bpm0 * ratio_minus_one);
                        (dur, SegmentKind::Exponential { ln_ratio })
                    }
                }
            };
            if !dur_sec.is_finite() || dur_sec <= 0.0 {
                return Err(TempoMapError::NonFinite);
            }
            match kind {
                SegmentKind::Step => {}
                SegmentKind::Linear { slope_per_sec } => {
                    if !slope_per_sec.is_finite() {
                        return Err(TempoMapError::NonFinite);
                    }
                }
                SegmentKind::Exponential { ln_ratio } => {
                    let rate = ln_ratio / dur_sec;
                    if !rate.is_finite() || rate == 0.0 {
                        return Err(TempoMapError::NonFinite);
                    }
                }
            }
            let start_sec = elapsed_sec;
            let end_sec = start_sec + dur_sec;
            if !end_sec.is_finite() {
                return Err(TempoMapError::NonFinite);
            }
            segments.push(TempoSegment {
                start_ppq: start.ppq,
                end_ppq: next.ppq,
                start_sec,
                dur_sec,
                start_bpm: bpm0,
                end_bpm: bpm1,
                kind,
            });
            elapsed_sec = end_sec;
        }

        let first_bpm = tempos.first().map(|point| point.bpm).unwrap_or(120.0);
        let last_bpm = tempos.last().map(|point| point.bpm).unwrap_or(first_bpm);
        let last_ppq = tempos.last().map(|point| point.ppq).unwrap_or(0.0);

        Ok(Self {
            segments,
            meter_segments,
            first_bpm,
            last_bpm,
            last_ppq,
            last_sec: elapsed_sec,
            first_meter,
        })
    }

    #[inline]
    fn checked_sample_rate(sample_rate: f64) -> Result<f64, TempoMapError> {
        if sample_rate.is_finite() && sample_rate > 0.0 {
            Ok(sample_rate)
        } else {
            Err(TempoMapError::InvalidSampleRate)
        }
    }

    #[inline]
    fn sanitize_non_negative(value: f64) -> f64 {
        if value.is_finite() && value > 0.0 {
            value
        } else {
            0.0
        }
    }

    /// Convert timeline seconds to quarter-note PPQ.
    ///
    /// Negative and non-finite inputs clamp safely to `0.0`. Times beyond the
    /// last tempo point extrapolate at the final BPM.
    pub fn seconds_to_ppq(&self, seconds: f64) -> f64 {
        let seconds = Self::sanitize_non_negative(seconds);
        if seconds == 0.0 {
            return 0.0;
        }
        if self.segments.is_empty() || seconds >= self.last_sec {
            let extra = (seconds - self.last_sec).max(0.0);
            return clamp_finite(self.last_ppq + extra * (self.last_bpm / 60.0));
        }
        let count = self
            .segments
            .partition_point(|segment| segment.start_sec <= seconds);
        let index = count.saturating_sub(1);
        match self.segments.get(index) {
            Some(segment) => clamp_finite(segment.ppq_at_u(seconds - segment.start_sec)),
            None => 0.0,
        }
    }

    /// Convert quarter-note PPQ to timeline seconds.
    ///
    /// Negative and non-finite inputs clamp safely to `0.0`. PPQ beyond the
    /// last tempo point extrapolates at the final BPM.
    pub fn ppq_to_seconds(&self, ppq: f64) -> f64 {
        let ppq = Self::sanitize_non_negative(ppq);
        if ppq == 0.0 {
            return 0.0;
        }
        if self.segments.is_empty() || ppq >= self.last_ppq {
            let extra = (ppq - self.last_ppq).max(0.0);
            return clamp_finite(self.last_sec + extra * (60.0 / self.last_bpm));
        }
        let index = self
            .segments
            .partition_point(|segment| segment.end_ppq <= ppq);
        match self.segments.get(index) {
            Some(segment) => clamp_finite(segment.start_sec + segment.u_from_ppq(ppq)),
            None => self.last_sec,
        }
    }

    /// Convert an absolute sample index to PPQ at `sample_rate` Hz.
    ///
    /// Invalid sample rates return `0.0`.
    pub fn sample_to_ppq(&self, sample: u64, sample_rate: f64) -> f64 {
        let Ok(sample_rate) = Self::checked_sample_rate(sample_rate) else {
            return 0.0;
        };
        let seconds = sample as f64 / sample_rate;
        if !seconds.is_finite() {
            return if seconds > 0.0 { f64::MAX } else { 0.0 };
        }
        clamp_finite(self.seconds_to_ppq(seconds))
    }

    /// Convert PPQ to a fractional absolute sample position at `sample_rate` Hz.
    ///
    /// Invalid sample rates return `0.0`.
    pub fn ppq_to_sample(&self, ppq: f64, sample_rate: f64) -> f64 {
        let Ok(sample_rate) = Self::checked_sample_rate(sample_rate) else {
            return 0.0;
        };
        clamp_finite(self.ppq_to_seconds(ppq) * sample_rate)
    }

    /// BPM at a quarter-note PPQ coordinate.
    pub fn tempo_at_ppq(&self, ppq: f64) -> f64 {
        if !ppq.is_finite() || ppq <= 0.0 {
            return self.first_bpm;
        }
        if ppq >= self.last_ppq {
            return self.last_bpm;
        }
        let index = self
            .segments
            .partition_point(|segment| segment.end_ppq <= ppq);
        match self.segments.get(index) {
            Some(segment) => segment.bpm_at_u(segment.u_from_ppq(ppq)),
            None => self.last_bpm,
        }
    }

    /// BPM at a timeline position in seconds.
    pub fn tempo_at_seconds(&self, seconds: f64) -> f64 {
        if !seconds.is_finite() || seconds <= 0.0 {
            return self.first_bpm;
        }
        if self.segments.is_empty() || seconds >= self.last_sec {
            return self.last_bpm;
        }
        let count = self
            .segments
            .partition_point(|segment| segment.start_sec <= seconds);
        let index = count.saturating_sub(1);
        match self.segments.get(index) {
            Some(segment) => segment.bpm_at_u(seconds - segment.start_sec),
            None => self.last_bpm,
        }
    }

    /// Active time signature `(numerator, denominator)` at `ppq`.
    pub fn meter_at_ppq(&self, ppq: f64) -> (u16, u16) {
        let ppq = Self::sanitize_non_negative(ppq);
        let count = self
            .meter_segments
            .partition_point(|segment| segment.start_ppq <= ppq);
        let index = count.saturating_sub(1);
        match self.meter_segments.get(index) {
            Some(segment) => (segment.numerator, segment.denominator),
            None => self.first_meter,
        }
    }

    /// Bar/beat position and active meter at `ppq`.
    ///
    /// Bars are zero-based and `beat` is measured in quarter-note beats since
    /// `bar_start_ppq`.
    pub fn bar_beat_at_ppq(&self, ppq: f64) -> BarBeatPosition {
        let ppq = Self::sanitize_non_negative(ppq);
        let count = self
            .meter_segments
            .partition_point(|segment| segment.start_ppq <= ppq);
        let index = count.saturating_sub(1);
        let Some(segment) = self.meter_segments.get(index) else {
            return BarBeatPosition {
                bar: 0,
                beat: 0.0,
                bar_start_ppq: 0.0,
                beats_per_bar: 4.0,
                numerator: self.first_meter.0,
                denominator: self.first_meter.1,
            };
        };
        let bar_len = segment.beats_per_bar.max(f64::MIN_POSITIVE);
        let relative = (ppq - segment.start_ppq).max(0.0);
        let local_bars_raw = relative / bar_len;
        let nearest = local_bars_raw.round();
        let tolerance = 1e-12 * nearest.abs().max(1.0);
        let local_bars = if (local_bars_raw - nearest).abs() <= tolerance {
            nearest.max(0.0)
        } else {
            local_bars_raw.floor()
        };
        let mut bar = segment.bars_before.saturating_add(local_bars as u64);
        let mut bar_start_ppq = segment.start_ppq + local_bars * bar_len;
        let mut beat = (ppq - bar_start_ppq).max(0.0);
        if beat >= bar_len {
            let extra = (beat / bar_len).floor().max(0.0);
            bar_start_ppq += extra * bar_len;
            beat = (ppq - bar_start_ppq).max(0.0);
            bar = bar.saturating_add(extra as u64);
        }
        BarBeatPosition {
            bar,
            beat,
            bar_start_ppq,
            beats_per_bar: segment.beats_per_bar,
            numerator: segment.numerator,
            denominator: segment.denominator,
        }
    }

    /// Compute the transport summary for one audio block.
    ///
    /// The block covers samples `[start_sample, start_sample + frames)`. If
    /// `loop_ppq` is `Some((loop_start_ppq, loop_end_ppq))` with finite,
    /// increasing bounds, the transport folds at `loop_end_ppq` back to
    /// `loop_start_ppq` using the tempo map anchored at `loop_start_ppq`.
    /// `loop_wrap_sample` reports the earliest wrap offset inside the block, or
    /// `-1` when the block does not wrap. Invalid sample rates produce an
    /// inactive span with `valid == false`.
    pub fn span_for_block(
        &self,
        start_sample: u64,
        frames: usize,
        sample_rate: f64,
        loop_ppq: Option<(f64, f64)>,
    ) -> TransportSpan {
        let Ok(sample_rate) = Self::checked_sample_rate(sample_rate) else {
            return TransportSpan {
                start_ppq: 0.0,
                end_ppq: 0.0,
                start_bpm: self.first_bpm,
                end_bpm: self.first_bpm,
                bar_start_ppq: 0.0,
                loop_start_ppq: 0.0,
                loop_end_ppq: 0.0,
                time_sig_num: self.first_meter.0,
                time_sig_den: self.first_meter.1,
                loop_wrap_sample: -1,
                valid: false,
                tempo_segments: [SpanTempoSegment::zeroed(); MAX_SPAN_TEMPO_SEGMENTS],
                tempo_segment_count: 0,
            };
        };

        let start_time = start_sample as f64 / sample_rate;
        let end_time = start_sample.saturating_add(frames as u64) as f64 / sample_rate;

        let loop_bounds = loop_ppq.and_then(|(loop_start_ppq, loop_end_ppq)| {
            if loop_start_ppq.is_finite()
                && loop_end_ppq.is_finite()
                && loop_start_ppq >= 0.0
                && loop_end_ppq > loop_start_ppq
            {
                let loop_start_sec = self.ppq_to_seconds(loop_start_ppq);
                let loop_end_sec = self.ppq_to_seconds(loop_end_ppq);
                let cycle_sec = loop_end_sec - loop_start_sec;
                if loop_start_sec.is_finite() && loop_end_sec.is_finite() && cycle_sec > 0.0 {
                    return Some((loop_start_ppq, loop_end_ppq, loop_start_sec, cycle_sec));
                }
            }
            None
        });

        let (start_ppq, end_ppq, loop_wrap_sample, loop_start_ppq, loop_end_ppq) = match loop_bounds
        {
            Some((loop_start_ppq, loop_end_ppq, loop_start_sec, cycle_sec)) => {
                let start_pos = self.looped_start_position(start_time, loop_start_sec, cycle_sec);
                let end_pos = self.looped_end_position(end_time, loop_start_sec, cycle_sec);
                let wrap_sample = if frames == 0 {
                    -1
                } else {
                    let start_cycle_left = cycle_index_left(start_time, loop_start_sec, cycle_sec);
                    let end_cycle_left = cycle_index_left(end_time, loop_start_sec, cycle_sec);
                    if end_cycle_left > start_cycle_left {
                        let wrap_time = loop_start_sec + (start_cycle_left + 1.0) * cycle_sec;
                        // Compute the absolute frame before subtracting the block
                        // origin. Subtracting seconds first can turn an exact
                        // one-frame lead into 0.99999999999989 and fire early.
                        let offset_f = wrap_time * sample_rate - start_sample as f64;
                        if offset_f.is_finite() {
                            let max_offset = ((frames - 1) as f64).min(f64::from(i32::MAX));
                            offset_f.clamp(0.0, max_offset).floor() as i32
                        } else {
                            0
                        }
                    } else {
                        -1
                    }
                };
                (
                    start_pos,
                    end_pos,
                    wrap_sample,
                    loop_start_ppq,
                    loop_end_ppq,
                )
            }
            None => {
                let start_pos = self.seconds_to_ppq(start_time);
                let end_pos = self.seconds_to_ppq(end_time);
                (start_pos, end_pos, -1, 0.0, 0.0)
            }
        };

        let bar = self.bar_beat_at_ppq(start_ppq);
        let (tempo_segments, tempo_segment_count, end_bpm) =
            if frames > 0 && loop_wrap_sample < 0 && end_time > start_time {
                let (seg_start_sec, seg_end_sec) = match loop_bounds {
                    Some((_, _, loop_start_sec, cycle_sec)) if start_time >= loop_start_sec => {
                        let cycle = cycle_index_right(start_time, loop_start_sec, cycle_sec);
                        let mut phase = start_time - (loop_start_sec + cycle * cycle_sec);
                        if !phase.is_finite() || phase < 0.0 || phase >= cycle_sec {
                            phase = 0.0;
                        }
                        let s0 = loop_start_sec + phase;
                        (s0, s0 + (end_time - start_time))
                    }
                    _ => (start_time, end_time),
                };
                self.collect_span_segments(seg_start_sec, seg_end_sec, end_ppq)
            } else {
                (
                    [SpanTempoSegment::zeroed(); MAX_SPAN_TEMPO_SEGMENTS],
                    0u8,
                    self.tempo_at_ppq(end_ppq),
                )
            };

        TransportSpan {
            start_ppq,
            end_ppq,
            start_bpm: self.tempo_at_ppq(start_ppq),
            end_bpm,
            bar_start_ppq: bar.bar_start_ppq,
            loop_start_ppq,
            loop_end_ppq,
            time_sig_num: bar.numerator,
            time_sig_den: bar.denominator,
            loop_wrap_sample,
            valid: true,
            tempo_segments,
            tempo_segment_count,
        }
    }

    fn collect_span_segments(
        &self,
        seg_start_sec: f64,
        seg_end_sec: f64,
        end_ppq: f64,
    ) -> ([SpanTempoSegment; MAX_SPAN_TEMPO_SEGMENTS], u8, f64) {
        let mut out = [SpanTempoSegment::zeroed(); MAX_SPAN_TEMPO_SEGMENTS];
        let dur = seg_end_sec - seg_start_sec;
        if !dur.is_finite() || dur <= 0.0 {
            return (out, 0, self.tempo_at_ppq(end_ppq));
        }
        let mut count = 0usize;
        let mut idx = self
            .segments
            .partition_point(|s| s.start_sec + s.dur_sec <= seg_start_sec);

        while idx < self.segments.len() && count < MAX_SPAN_TEMPO_SEGMENTS {
            let seg = self.segments[idx];
            if seg.start_sec >= seg_end_sec {
                break;
            }
            let t0 = seg_start_sec.max(seg.start_sec);
            let seg_end = seg.start_sec + seg.dur_sec;
            let t1 = seg_end_sec.min(seg_end);
            if t1 > t0 {
                let u0 = t0 - seg.start_sec;
                let u1 = t1 - seg.start_sec;
                let p0 = seg.ppq_at_u(u0);
                let p1 = seg.ppq_at_u(u1);
                let b0 = seg.bpm_at_u(u0);
                let b1 = match seg.kind {
                    SegmentKind::Step => seg.start_bpm,
                    _ => seg.bpm_at_u(u1),
                };
                let curve = match seg.kind {
                    SegmentKind::Step => 0,
                    SegmentKind::Linear { .. } => 1,
                    SegmentKind::Exponential { .. } => 2,
                };
                out[count] = SpanTempoSegment {
                    start_frac: ((t0 - seg_start_sec) / dur).clamp(0.0, 1.0),
                    end_frac: ((t1 - seg_start_sec) / dur).clamp(0.0, 1.0),
                    start_ppq: p0,
                    end_ppq: p1,
                    start_bpm: b0,
                    end_bpm: b1,
                    curve,
                };
                count += 1;
            }
            idx += 1;
        }

        if seg_end_sec > self.last_sec && count < MAX_SPAN_TEMPO_SEGMENTS {
            let t0 = seg_start_sec.max(self.last_sec);
            let t1 = seg_end_sec;
            if t1 > t0 {
                let p0 = self.last_ppq + (t0 - self.last_sec) * self.last_bpm / 60.0;
                let p1 = self.last_ppq + (t1 - self.last_sec) * self.last_bpm / 60.0;
                out[count] = SpanTempoSegment {
                    start_frac: ((t0 - seg_start_sec) / dur).clamp(0.0, 1.0),
                    end_frac: 1.0,
                    start_ppq: p0,
                    end_ppq: p1,
                    start_bpm: self.last_bpm,
                    end_bpm: self.last_bpm,
                    curve: 0,
                };
                count += 1;
            }
        }

        if count == 0 {
            return (out, 0, self.tempo_at_ppq(end_ppq));
        }
        if out[count - 1].end_frac < 1.0 {
            out[count - 1].end_frac = 1.0;
            out[count - 1].end_ppq = end_ppq;
        }
        let closing_bpm = out[count - 1].end_bpm;
        (out, count as u8, closing_bpm)
    }

    #[inline]
    fn looped_start_position(&self, time: f64, loop_start_sec: f64, cycle_sec: f64) -> f64 {
        if time < loop_start_sec {
            return self.seconds_to_ppq(time);
        }
        let cycle = cycle_index_right(time, loop_start_sec, cycle_sec);
        let mut phase = time - (loop_start_sec + cycle * cycle_sec);
        if !phase.is_finite() || phase < 0.0 || phase >= cycle_sec {
            phase = 0.0;
        }
        self.seconds_to_ppq(loop_start_sec + phase)
    }

    #[inline]
    fn looped_end_position(&self, time: f64, loop_start_sec: f64, cycle_sec: f64) -> f64 {
        if time < loop_start_sec {
            return self.seconds_to_ppq(time);
        }
        let cycle = cycle_index_left(time, loop_start_sec, cycle_sec);
        let mut phase = time - (loop_start_sec + cycle * cycle_sec);
        if !phase.is_finite() || phase < 0.0 {
            phase = 0.0;
        }
        if phase > cycle_sec {
            phase = cycle_sec;
        }
        self.seconds_to_ppq(loop_start_sec + phase)
    }
}

/// Whether a clamped positive result should be returned unchanged, or clamped
/// to `f64::MAX` / `0.0` to keep queries finite on huge finite inputs.
#[inline]
fn clamp_finite(value: f64) -> f64 {
    if value.is_finite() {
        value
    } else if value > 0.0 || value.is_nan() {
        f64::MAX
    } else {
        0.0
    }
}

/// Cycle index for `time` treating a boundary instant as belonging to the
/// cycle that starts at that boundary (right-continuous).
#[inline]
fn cycle_index_right(time: f64, loop_start_sec: f64, cycle_sec: f64) -> f64 {
    if !cycle_sec.is_finite() || cycle_sec <= 0.0 || time < loop_start_sec {
        return 0.0;
    }
    let mut index = ((time - loop_start_sec) / cycle_sec).floor();
    if !index.is_finite() || index < 0.0 {
        return 0.0;
    }
    let boundary = loop_start_sec + index * cycle_sec;
    if boundary > time && index > 0.0 {
        index -= 1.0;
    } else if loop_start_sec + (index + 1.0) * cycle_sec <= time {
        index += 1.0;
    }
    index
}

/// Cycle index for `time` treating a boundary instant as the end of the
/// previous cycle (left-continuous). This is the single source of truth for
/// wrap counting and end-of-block position evaluation.
#[inline]
fn cycle_index_left(time: f64, loop_start_sec: f64, cycle_sec: f64) -> f64 {
    if !cycle_sec.is_finite() || cycle_sec <= 0.0 || time <= loop_start_sec {
        return 0.0;
    }
    let index = cycle_index_right(time, loop_start_sec, cycle_sec);
    if index > 0.0 && loop_start_sec + index * cycle_sec == time {
        index - 1.0
    } else {
        index
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: f64, expected: f64, tolerance: f64, context: &str) {
        let error = (actual - expected).abs();
        assert!(
            error <= tolerance,
            "{context}: actual={actual:.17}, expected={expected:.17}, error={error:.3e} > {tolerance:.3e}"
        );
    }

    fn complex_map() -> TempoMap {
        let tempos = vec![
            TempoPoint {
                ppq: 0.0,
                bpm: 100.0,
                curve: TempoCurve::Step,
            },
            TempoPoint {
                ppq: 8.0,
                bpm: 120.0,
                curve: TempoCurve::Linear,
            },
            TempoPoint {
                ppq: 24.0,
                bpm: 180.0,
                curve: TempoCurve::Exponential,
            },
            TempoPoint {
                ppq: 44.0,
                bpm: 90.0,
                curve: TempoCurve::Linear,
            },
            TempoPoint {
                ppq: 64.0,
                bpm: 84.0,
                curve: TempoCurve::Exponential,
            },
            TempoPoint {
                ppq: 80.0,
                bpm: 126.0,
                curve: TempoCurve::Linear,
            },
            TempoPoint {
                ppq: 92.0,
                bpm: 126.000_000_1,
                curve: TempoCurve::Exponential,
            },
            TempoPoint {
                ppq: 110.0,
                bpm: 126.000_02,
                curve: TempoCurve::Step,
            },
        ];
        TempoMap::new(tempos, Vec::new()).expect("complex map is valid")
    }

    #[test]
    fn closed_form_segment_durations_and_endpoint_identity() {
        let tempos = vec![
            TempoPoint {
                ppq: 0.0,
                bpm: 100.0,
                curve: TempoCurve::Step,
            },
            TempoPoint {
                ppq: 8.0,
                bpm: 120.0,
                curve: TempoCurve::Linear,
            },
            TempoPoint {
                ppq: 24.0,
                bpm: 180.0,
                curve: TempoCurve::Exponential,
            },
            TempoPoint {
                ppq: 44.0,
                bpm: 90.0,
                curve: TempoCurve::Linear,
            },
            TempoPoint {
                ppq: 64.0,
                bpm: 84.0,
                curve: TempoCurve::Exponential,
            },
        ];
        let map = TempoMap::new(tempos.clone(), Vec::new()).unwrap();

        let mut expected_sec = 0.0;
        for (i, pair) in tempos.windows(2).enumerate() {
            let start = pair[0];
            let next = pair[1];
            let span_ppq = next.ppq - start.ppq;
            let dur = match start.curve {
                TempoCurve::Step => span_ppq * 60.0 / start.bpm,
                TempoCurve::Linear => span_ppq * 60.0 / (0.5 * (start.bpm + next.bpm)),
                TempoCurve::Exponential => {
                    let ratio = next.bpm / start.bpm;
                    span_ppq * 60.0 * ratio.ln() / (start.bpm * (ratio - 1.0))
                }
            };
            expected_sec += dur;
            let actual_sec = map.ppq_to_seconds(next.ppq);
            assert_close(actual_sec, expected_sec, 1e-9, &format!("point {i} time"));
            // seconds_to_ppq at the exact segment endpoint recovers the point.
            let recovered = map.seconds_to_ppq(expected_sec);
            assert_close(recovered, next.ppq, 1e-9, &format!("point {i} ppq"));
        }
    }

    #[test]
    fn round_trip_accuracy_across_all_curve_types_and_sample_rates() {
        let map = complex_map();

        // Time <-> PPQ round trips across all segment boundaries and interiors.
        let mut max_time_error = 0.0_f64;
        let mut max_ppq_error = 0.0_f64;
        let mut probe_ppqs = vec![0.0, 8.0, 24.0, 44.0, 64.0, 80.0, 92.0, 110.0, 130.0];
        for segment_start in [0.0, 8.0, 24.0, 44.0, 64.0, 80.0, 92.0, 110.0] {
            probe_ppqs.push(segment_start + 0.001);
            probe_ppqs.push(segment_start + 0.25);
            probe_ppqs.push(segment_start + 1.3);
            probe_ppqs.push(segment_start + 0.000_000_1);
        }
        for &ppq in &probe_ppqs {
            let seconds = map.ppq_to_seconds(ppq);
            let back = map.seconds_to_ppq(seconds);
            max_ppq_error = max_ppq_error.max((back - ppq).abs());
            assert_close(back, ppq, 1e-9, &format!("ppq round trip at {ppq}"));
        }
        let total_sec = map.ppq_to_seconds(120.0);
        for step in 0..=600 {
            let t = total_sec * f64::from(step) / 600.0;
            let ppq = map.seconds_to_ppq(t);
            let back = map.ppq_to_seconds(ppq);
            max_time_error = max_time_error.max((back - t).abs());
            assert_close(back, t, 1e-9, &format!("time round trip at {t}"));
        }
        // Also sample a grid over the exact segment spans so short segments are covered.
        for &(start_ppq, end_ppq) in &[
            (0.0, 8.0),
            (8.0, 24.0),
            (24.0, 44.0),
            (44.0, 64.0),
            (64.0, 80.0),
            (80.0, 92.0),
            (92.0, 110.0),
        ] {
            let t0 = map.ppq_to_seconds(start_ppq);
            let t1 = map.ppq_to_seconds(end_ppq);
            for step in 0..=64 {
                let t = t0 + (t1 - t0) * f64::from(step) / 64.0;
                let ppq = map.seconds_to_ppq(t);
                let back_ppq = map.ppq_to_seconds(ppq);
                max_time_error = max_time_error.max((back_ppq - t).abs());
                assert_close(
                    back_ppq,
                    t,
                    1e-9,
                    &format!("segment time round trip at {t}"),
                );
                let back = map.seconds_to_ppq(map.ppq_to_seconds(ppq));
                max_ppq_error = max_ppq_error.max((back - ppq).abs());
                assert_close(back, ppq, 1e-9, &format!("segment ppq round trip at {ppq}"));
            }
        }

        // Sample <-> PPQ round trips at 44.1, 48 and 96 kHz.
        let mut max_sample_error = 0.0_f64;
        for sample_rate in [44_100.0, 48_000.0, 96_000.0] {
            let total_samples = (total_sec * sample_rate).ceil() as u64;
            for step in 0..=512_u64 {
                let sample = total_samples * step / 512;
                let ppq = map.sample_to_ppq(sample, sample_rate);
                let back_sample = map.ppq_to_sample(ppq, sample_rate);
                let back_ppq = map.seconds_to_ppq(back_sample / sample_rate);
                let error_samples = (back_sample - sample as f64).abs();
                max_sample_error = max_sample_error.max(error_samples);
                assert_close(
                    back_ppq,
                    ppq,
                    1e-9,
                    &format!("sample round trip at {sample_rate} Hz sample {sample}"),
                );
                // In time units the sample round trip stays within 1e-9 seconds.
                assert_close(
                    back_sample / sample_rate,
                    sample as f64 / sample_rate,
                    1e-9,
                    &format!("sample time round trip at {sample_rate} Hz sample {sample}"),
                );
            }
        }
        eprintln!(
            "[tempo_map precision] max |ppq error|={max_ppq_error:.3e} max |time sec error|={max_time_error:.3e} max |sample error|={max_sample_error:.3e}"
        );
        assert!(max_ppq_error <= 1e-9);
        assert!(max_time_error <= 1e-9);
    }

    #[test]
    fn tempo_queries_follow_step_linear_and_exponential_curves() {
        let map = complex_map();

        // Step holds bpm0 until the next point, then jumps to bpm1.
        assert_close(map.tempo_at_ppq(0.0), 100.0, 0.0, "step start");
        assert_close(map.tempo_at_ppq(7.999), 100.0, 0.0, "step interior");
        assert_close(map.tempo_at_ppq(8.0), 120.0, 0.0, "step boundary");
        assert_close(map.tempo_at_seconds(0.0), 100.0, 0.0, "step seconds start");
        let step_end_sec = map.ppq_to_seconds(8.0);
        assert_close(
            map.tempo_at_seconds(step_end_sec - 1e-6),
            100.0,
            1e-6,
            "step seconds before",
        );
        assert_close(
            map.tempo_at_seconds(step_end_sec),
            120.0,
            0.0,
            "step seconds boundary",
        );

        // Linear 120 -> 180 over ppq 8..24: BPM linear in time.
        let t8 = map.ppq_to_seconds(8.0);
        let lin_dur = map.ppq_to_seconds(24.0) - t8;
        let mid_sec = t8 + 0.5 * lin_dur;
        assert_close(
            map.tempo_at_seconds(mid_sec),
            150.0,
            1e-9,
            "linear midpoint",
        );
        let ppq_at_mid = map.seconds_to_ppq(mid_sec);
        assert_close(
            map.tempo_at_ppq(ppq_at_mid),
            150.0,
            1e-9,
            "linear midpoint by ppq",
        );
        let quarter_time = map.ppq_to_seconds(map.seconds_to_ppq(t8 + 0.25 * lin_dur));
        let quarter_tempo = map.tempo_at_seconds(quarter_time);
        assert_close(quarter_tempo, 135.0, 1e-9, "linear quarter");

        // Exponential 180 -> 90 over ppq 24..44: geometric in time.
        let t24 = map.ppq_to_seconds(24.0);
        let exp_dur = map.ppq_to_seconds(44.0) - t24;
        let exp_mid = map.tempo_at_seconds(t24 + 0.5 * exp_dur);
        assert_close(
            exp_mid,
            180.0 * 0.5_f64.sqrt(),
            1e-9,
            "exponential midpoint",
        );
        let exp_quarter = map.tempo_at_seconds(t24 + 0.25 * exp_dur);
        assert_close(
            exp_quarter,
            180.0 * 0.5_f64.powf(0.25),
            1e-9,
            "exponential quarter",
        );

        // Near-equal BPMs stay accurate and finite in both Linear and Exponential.
        for ppq in [80.0, 83.0, 88.5, 91.9, 92.0, 95.0, 100.0, 109.9] {
            let bpm = map.tempo_at_ppq(ppq);
            assert!(bpm.is_finite() && bpm > 120.0 && bpm < 127.0, "bpm={bpm}");
        }
        assert_close(
            map.tempo_at_ppq(92.0),
            126.000_000_1,
            1e-9,
            "near-equal exponential start",
        );
        assert_close(
            map.tempo_at_ppq(110.0),
            126.000_02,
            1e-9,
            "near-equal exponential end",
        );
    }

    #[test]
    fn meter_changes_produce_exact_bars_beats_and_bar_starts() {
        let meters = vec![
            MeterPoint {
                ppq: 0.0,
                numerator: 4,
                denominator: 4,
            },
            MeterPoint {
                ppq: 8.0,
                numerator: 3,
                denominator: 4,
            },
            MeterPoint {
                ppq: 14.0,
                numerator: 7,
                denominator: 8,
            },
            MeterPoint {
                ppq: 21.0,
                numerator: 5,
                denominator: 4,
            },
        ];
        let map = TempoMap::new(
            vec![TempoPoint {
                ppq: 0.0,
                bpm: 120.0,
                curve: TempoCurve::Step,
            }],
            meters,
        )
        .unwrap();

        // 4/4 bars: ppq 0..8 -> bars 0 and 1.
        let pos = map.bar_beat_at_ppq(0.0);
        assert_eq!(pos.bar, 0);
        assert_close(pos.beat, 0.0, 0.0, "bar0 beat");
        assert_close(pos.bar_start_ppq, 0.0, 0.0, "bar0 start");
        assert_close(pos.beats_per_bar, 4.0, 0.0, "4/4 len");
        assert_eq!((pos.numerator, pos.denominator), (4, 4));

        let pos = map.bar_beat_at_ppq(4.0);
        assert_eq!(pos.bar, 1);
        assert_close(pos.beat, 0.0, 0.0, "bar1 beat");
        assert_close(pos.bar_start_ppq, 4.0, 0.0, "bar1 start");

        let pos = map.bar_beat_at_ppq(6.5);
        assert_eq!(pos.bar, 1);
        assert_close(pos.beat, 2.5, 1e-12, "bar1 mid beat");
        assert_close(pos.bar_start_ppq, 4.0, 0.0, "bar1 mid start");

        // 3/4 from ppq 8..14 -> bars 2 and 3.
        let pos = map.bar_beat_at_ppq(8.0);
        assert_eq!(pos.bar, 2);
        assert_close(pos.beat, 0.0, 0.0, "bar2 beat");
        assert_close(pos.bar_start_ppq, 8.0, 0.0, "bar2 start");
        assert_close(pos.beats_per_bar, 3.0, 0.0, "3/4 len");
        assert_eq!((pos.numerator, pos.denominator), (3, 4));

        let pos = map.bar_beat_at_ppq(10.5);
        assert_eq!(pos.bar, 2);
        assert_close(pos.beat, 2.5, 1e-12, "3/4 mid beat");

        let pos = map.bar_beat_at_ppq(11.0);
        assert_eq!(pos.bar, 3);
        assert_close(pos.beat, 0.0, 0.0, "bar3 beat");
        assert_close(pos.bar_start_ppq, 11.0, 0.0, "bar3 start");

        // 7/8 from ppq 14..21 -> bars 4 and 5, each 3.5 quarter-note beats.
        let pos = map.bar_beat_at_ppq(14.0);
        assert_eq!(pos.bar, 4);
        assert_close(pos.beat, 0.0, 0.0, "bar4 beat");
        assert_close(pos.bar_start_ppq, 14.0, 0.0, "bar4 start");
        assert_close(pos.beats_per_bar, 3.5, 0.0, "7/8 len");
        assert_eq!((pos.numerator, pos.denominator), (7, 8));

        let pos = map.bar_beat_at_ppq(15.75);
        assert_eq!(pos.bar, 4);
        assert_close(pos.beat, 1.75, 1e-12, "7/8 half beat");
        assert_close(pos.beats_per_bar, 3.5, 0.0, "7/8 mid len");

        let pos = map.bar_beat_at_ppq(17.5);
        assert_eq!(pos.bar, 5);
        assert_close(pos.beat, 0.0, 0.0, "bar5 beat");
        assert_close(pos.bar_start_ppq, 17.5, 0.0, "bar5 start");

        let pos = map.bar_beat_at_ppq(20.25);
        assert_eq!(pos.bar, 5);
        assert_close(pos.beat, 2.75, 1e-12, "7/8 late beat");

        // 5/4 from ppq 21 -> bars 6 and 7.
        let pos = map.bar_beat_at_ppq(21.0);
        assert_eq!(pos.bar, 6);
        assert_close(pos.beat, 0.0, 0.0, "bar6 beat");
        assert_close(pos.bar_start_ppq, 21.0, 0.0, "bar6 start");
        assert_close(pos.beats_per_bar, 5.0, 0.0, "5/4 len");
        assert_eq!((pos.numerator, pos.denominator), (5, 4));

        let pos = map.bar_beat_at_ppq(23.25);
        assert_eq!(pos.bar, 6);
        assert_close(pos.beat, 2.25, 1e-12, "5/4 beat");

        let pos = map.bar_beat_at_ppq(26.0);
        assert_eq!(pos.bar, 7);
        assert_close(pos.beat, 0.0, 0.0, "bar7 beat");
        assert_close(pos.bar_start_ppq, 26.0, 0.0, "bar7 start");

        assert_eq!(map.meter_at_ppq(0.0), (4, 4));
        assert_eq!(map.meter_at_ppq(7.999), (4, 4));
        assert_eq!(map.meter_at_ppq(8.0), (3, 4));
        assert_eq!(map.meter_at_ppq(13.999), (3, 4));
        assert_eq!(map.meter_at_ppq(14.0), (7, 8));
        assert_eq!(map.meter_at_ppq(20.999), (7, 8));
        assert_eq!(map.meter_at_ppq(21.0), (5, 4));

        // Default 4/4 when no meter points are supplied.
        let default_map = TempoMap::constant(120.0, 4, 4).unwrap();
        let pos = default_map.bar_beat_at_ppq(6.0);
        assert_eq!((pos.numerator, pos.denominator), (4, 4));
        assert_eq!(pos.bar, 1);
        assert_close(pos.beat, 2.0, 0.0, "default 4/4 beat");
        assert_close(pos.beats_per_bar, 4.0, 0.0, "default 4/4 len");

        // A first meter point above zero is preceded by implicit 4/4.
        let delayed = TempoMap::new(
            vec![TempoPoint {
                ppq: 0.0,
                bpm: 120.0,
                curve: TempoCurve::Step,
            }],
            vec![MeterPoint {
                ppq: 4.0,
                numerator: 3,
                denominator: 4,
            }],
        )
        .unwrap();
        assert_eq!(delayed.meter_at_ppq(3.5), (4, 4));
        assert_eq!(delayed.meter_at_ppq(4.0), (3, 4));
        let pos = delayed.bar_beat_at_ppq(4.0);
        assert_eq!(pos.bar, 1);
        assert_close(pos.bar_start_ppq, 4.0, 0.0, "delayed meter bar start");
        assert_close(pos.beats_per_bar, 3.0, 0.0, "delayed meter beats");
    }

    #[test]
    fn span_for_block_without_wrap_is_continuous_and_monotonic() {
        let map = TempoMap::constant(120.0, 4, 4).unwrap();
        let sample_rate = 48_000.0;
        let frames = 512;
        let mut previous_end = 0.0;
        for block in 0..8_u64 {
            let start_sample = block * frames as u64;
            let span = map.span_for_block(start_sample, frames, sample_rate, None);
            assert!(span.valid);
            assert_eq!(span.loop_wrap_sample, -1);
            assert_close(span.start_bpm, 120.0, 1e-12, "constant start bpm");
            assert_close(span.end_bpm, 120.0, 1e-12, "constant end bpm");
            assert_close(span.bar_start_ppq, 0.0, 0.0, "block 0 bar start");
            assert_eq!((span.time_sig_num, span.time_sig_den), (4, 4));
            assert!(span.end_ppq > span.start_ppq);
            if block > 0 {
                assert_close(span.start_ppq, previous_end, 1e-12, "block chaining");
            }
            previous_end = span.end_ppq;
            // Sub-block PPQ is exact monotonic linear interpolation at constant tempo.
            let mut last = span.start_ppq;
            for frame in 1..=frames {
                let ppq = span.ppq_at_frame(frame, frames);
                assert!(ppq > last, "frame {frame} ppq {ppq} <= {last}");
                last = ppq;
                let expected =
                    map.seconds_to_ppq((start_sample + frame as u64) as f64 / sample_rate);
                assert_close(ppq, expected, 1e-12, &format!("constant frame {frame}"));
            }
        }
    }

    #[test]
    fn span_ppq_at_frame_matches_exact_linear_ramp_integral() {
        let map = TempoMap::new(
            vec![
                TempoPoint {
                    ppq: 0.0,
                    bpm: 96.0,
                    curve: TempoCurve::Linear,
                },
                TempoPoint {
                    ppq: 64.0,
                    bpm: 192.0,
                    curve: TempoCurve::Step,
                },
            ],
            Vec::new(),
        )
        .unwrap();
        let sample_rate = 48_000.0;
        let frames = 512;
        let start_sample = 12_000;
        let span = map.span_for_block(start_sample, frames, sample_rate, None);
        assert!(span.end_bpm > span.start_bpm);
        for frame in 0..=frames {
            let actual = span.ppq_at_frame(frame, frames);
            let expected = map.seconds_to_ppq((start_sample + frame as u64) as f64 / sample_rate);
            assert_close(actual, expected, 1e-12, &format!("linear frame {frame}"));
        }
    }

    #[test]
    fn span_for_block_handles_mid_block_loop_wrap_exactly() {
        let map = TempoMap::constant(120.0, 4, 4).unwrap();
        let sample_rate = 48_000.0;
        let frames = 512_usize;
        // At 120 BPM, 1 quarter note = 0.5 s = 24_000 samples, so a 4 PPQ loop
        // ends at sample 96_000.
        let loop_region = Some((0.0, 4.0));

        // Block crossing loop_end mid-block: wrap at frame 256.
        let pre_start = 96_000 - 256;
        let span = map.span_for_block(pre_start, frames, sample_rate, loop_region);
        assert!(span.valid);
        assert_eq!(span.loop_wrap_sample, 256);
        assert_close(span.loop_start_ppq, 0.0, 0.0, "wrapped span loop start");
        assert_close(span.loop_end_ppq, 4.0, 0.0, "wrapped span loop end");
        assert_close(
            span.start_ppq,
            pre_start as f64 * 120.0 / (60.0 * sample_rate),
            1e-12,
            "wrapped span start",
        );
        let post_frames = frames - 256;
        assert_close(
            span.end_ppq,
            post_frames as f64 * 120.0 / (60.0 * sample_rate),
            1e-12,
            "wrapped span end",
        );
        assert_close(span.start_bpm, 120.0, 1e-12, "wrapped start bpm");
        assert_close(span.end_bpm, 120.0, 1e-12, "wrapped end bpm");
        assert_close(span.bar_start_ppq, 0.0, 0.0, "wrapped bar start");
        assert_eq!((span.time_sig_num, span.time_sig_den), (4, 4));

        // Block fully after the wrap continues seamlessly from the wrapped end.
        let next_start = pre_start + frames as u64;
        let next = map.span_for_block(next_start, frames, sample_rate, loop_region);
        assert_eq!(next.loop_wrap_sample, -1);
        assert_close(next.start_ppq, span.end_ppq, 1e-12, "post-wrap chaining");
        assert!(next.end_ppq > next.start_ppq);
        assert_close(
            next.end_ppq,
            (post_frames + frames) as f64 * 120.0 / (60.0 * sample_rate),
            1e-12,
            "post-wrap end",
        );

        // Block starting exactly on loop_end wraps at sample offset 0.
        let boundary = map.span_for_block(96_000, frames, sample_rate, loop_region);
        assert_eq!(boundary.loop_wrap_sample, 0);
        assert_close(boundary.start_ppq, 0.0, 1e-12, "boundary start");
        assert_close(
            boundary.end_ppq,
            frames as f64 * 120.0 / (60.0 * sample_rate),
            1e-12,
            "boundary end",
        );

        // Multi-bar sequence without loop wraps remains strictly monotonic.
        let mut previous = 0.0;
        for n in 0..4_u64 {
            let s = map.span_for_block(n * frames as u64, frames, sample_rate, None);
            assert_eq!(s.loop_wrap_sample, -1);
            assert!(s.start_ppq >= previous);
            assert!(s.end_ppq > s.start_ppq);
            previous = s.end_ppq;
        }
    }

    #[test]
    fn ppq_at_frame_handles_mid_block_loop_wrap_piecewise() {
        let map = TempoMap::constant(120.0, 4, 4).unwrap();
        let sample_rate = 48_000.0;
        let frames = 512_usize;
        let loop_region = Some((0.0, 4.0));

        // 4 PPQ loop ends at sample 96_000; start 256 frames before it.
        let pre_start = 96_000 - 256;
        let span = map.span_for_block(pre_start, frames, sample_rate, loop_region);
        assert_eq!(span.loop_wrap_sample, 256);
        assert_close(span.loop_start_ppq, 0.0, 0.0, "loop start field");
        assert_close(span.loop_end_ppq, 4.0, 0.0, "loop end field");

        // Frames 0..wrap advance strictly forward toward loop_end_ppq.
        let mut previous = span.ppq_at_frame(0, frames);
        assert_close(previous, span.start_ppq, 1e-12, "frame 0");
        for frame in 1..256 {
            let current = span.ppq_at_frame(frame, frames);
            assert!(
                current > previous,
                "pre-wrap frame {frame}: {current} <= {previous}"
            );
            assert!(current < span.loop_end_ppq);
            previous = current;
        }
        assert!(span.ppq_at_frame(255, frames) < span.loop_end_ppq);

        // At the wrap sample the position lands cleanly on loop_start_ppq.
        let wrapped = span.ppq_at_frame(256, frames);
        assert_close(wrapped, span.loop_start_ppq, 1e-12, "wrap frame");
        assert!(wrapped < previous);

        // Frames wrap..frames advance strictly forward from loop_start to end_ppq.
        previous = wrapped;
        for frame in 257..=frames {
            let current = span.ppq_at_frame(frame, frames);
            assert!(
                current > previous,
                "post-wrap frame {frame}: {current} <= {previous}"
            );
            previous = current;
        }
        assert_close(
            span.ppq_at_frame(frames, frames),
            span.end_ppq,
            0.0,
            "end frame",
        );

        // wrap == 0: a block starting exactly on loop_end_ppq.
        let boundary = map.span_for_block(96_000, frames, sample_rate, loop_region);
        assert_eq!(boundary.loop_wrap_sample, 0);
        assert_close(
            boundary.ppq_at_frame(0, frames),
            boundary.loop_start_ppq,
            1e-12,
            "wrap 0 frame 0",
        );
        previous = boundary.ppq_at_frame(0, frames);
        for frame in 1..=frames {
            let current = boundary.ppq_at_frame(frame, frames);
            assert!(
                current > previous,
                "wrap 0 frame {frame}: {current} <= {previous}"
            );
            previous = current;
        }
        assert_close(
            boundary.ppq_at_frame(frames, frames),
            boundary.end_ppq,
            0.0,
            "wrap 0 end frame",
        );

        // Loop fields are populated when looping and zero when not looping.
        let looping_no_wrap = map.span_for_block(0, frames, sample_rate, loop_region);
        assert_eq!(looping_no_wrap.loop_wrap_sample, -1);
        assert_close(looping_no_wrap.loop_start_ppq, 0.0, 0.0, "loop start");
        assert_close(looping_no_wrap.loop_end_ppq, 4.0, 0.0, "loop end");
        let no_loop = map.span_for_block(0, frames, sample_rate, None);
        assert_eq!(no_loop.loop_wrap_sample, -1);
        assert_close(no_loop.loop_start_ppq, 0.0, 0.0, "no loop start");
        assert_close(no_loop.loop_end_ppq, 0.0, 0.0, "no loop end");
    }

    #[test]
    fn integer_loop_wrap_keeps_its_absolute_frame_across_block_partitions() {
        let map = TempoMap::constant(120.0, 4, 4).unwrap();
        for rate in [8_000, 44_100, 48_000, 96_000] {
            for cycle in [1, 17, 999] {
                let boundary: u64 = rate * cycle / 2;
                for lead in [0, 1, 2, 7, 63, 113, 127, 255, 511] {
                    let span =
                        map.span_for_block(boundary - lead, 512, rate as f64, Some((0.0, 1.0)));
                    assert_eq!(
                        span.loop_wrap_sample, lead as i32,
                        "rate={rate}, cycle={cycle}, lead={lead}"
                    );
                    assert_eq!(span.ppq_at_frame(lead as usize, 512), 0.0);
                }
            }
        }
    }

    #[test]
    fn genuinely_fractional_loop_wrap_still_uses_the_containing_frame() {
        let map = TempoMap::constant(120.0, 4, 4).unwrap();
        for delta in [-0.25, -1e-8, 1e-8, 0.25] {
            let loop_end = (4000.0 + delta) / 4000.0;
            let span = map.span_for_block(3999, 16, 8_000.0, Some((0.0, loop_end)));
            assert_eq!(
                span.loop_wrap_sample,
                if delta < 0.0 { 0 } else { 1 },
                "delta={delta}"
            );
        }
    }

    #[test]
    fn non_integer_sample_and_multi_cycle_loop_wraps_are_reported_once() {
        // Targeted regression: wrap at sample 511.75 of a 512-frame block must
        // map to frame 511 (in range 0..512), never disappear.
        let sample_rate = 48_000.0;
        let frames = 512_usize;
        let wrap_sample_pos = 511.75_f64;
        let loop_end_ppq = wrap_sample_pos / sample_rate * 2.0; // 120 BPM = 2 PPQ/s
        let non_integer_map = TempoMap::constant(120.0, 4, 4).unwrap();
        let span =
            non_integer_map.span_for_block(0, frames, sample_rate, Some((0.0, loop_end_ppq)));
        assert_eq!(span.loop_wrap_sample, 511);
        assert!(span.loop_wrap_sample >= 0 && (span.loop_wrap_sample as usize) < frames);

        // Multi-bar loop sweep at 44_100 Hz / 127 BPM.
        let map = TempoMap::constant(127.0, 4, 4).unwrap();
        let loop_ppq = (0.0, 16.0); // four 4/4 bars
        let loop_start_ppq = loop_ppq.0;
        let loop_end_ppq = loop_ppq.1;
        let cycle_sec = map.ppq_to_seconds(loop_end_ppq) - map.ppq_to_seconds(loop_start_ppq);
        let cycle_samples = cycle_sec * sample_rate;
        let blocks = ((3.5 * cycle_samples) / frames as f64).ceil() as u64 + 2;
        let mut reported: Vec<u64> = Vec::new();
        for block in 0..blocks {
            let start_sample = block * frames as u64;
            let span = map.span_for_block(start_sample, frames, sample_rate, Some(loop_ppq));
            assert!(span.valid);
            assert_close(span.loop_start_ppq, loop_start_ppq, 0.0, "sweep start");
            assert_close(span.loop_end_ppq, loop_end_ppq, 0.0, "sweep end");
            if span.end_ppq < span.start_ppq {
                assert!(
                    span.loop_wrap_sample >= 0,
                    "block {block}: end_ppq < start_ppq without loop_wrap_sample"
                );
            }
            if span.loop_wrap_sample >= 0 {
                assert!((span.loop_wrap_sample as usize) < frames);
                assert!(
                    span.ppq_at_frame(span.loop_wrap_sample as usize, frames)
                        == span.loop_start_ppq
                );
                reported.push(start_sample + span.loop_wrap_sample as u64);
            }
        }
        let sweep_end_time = (blocks * frames as u64) as f64 / sample_rate;
        let mut expected_wraps = 0_usize;
        let mut wrap_index = 1_u64;
        loop {
            let wrap_time = map.ppq_to_seconds(loop_start_ppq) + wrap_index as f64 * cycle_sec;
            if wrap_time >= sweep_end_time {
                break;
            }
            expected_wraps += 1;
            wrap_index += 1;
        }
        assert_eq!(
            reported.len(),
            expected_wraps,
            "every wrap must be reported by exactly one block"
        );
        assert!(reported.len() >= 3);
        let first_expected = (map.ppq_to_seconds(loop_start_ppq) + cycle_sec) * sample_rate;
        assert!(
            (reported[0] as f64 - first_expected).abs() <= 1.0,
            "first wrap sample {} vs expected {first_expected}",
            reported[0]
        );
        for pair in reported.windows(2) {
            let spacing = pair[1] as f64 - pair[0] as f64;
            assert!(
                (spacing - cycle_samples).abs() <= 2.0,
                "wrap spacing {spacing} vs cycle {cycle_samples}"
            );
        }

        // Sweep across a tempo ramp (Linear + Exponential segments).
        let ramp_map = TempoMap::new(
            vec![
                TempoPoint {
                    ppq: 0.0,
                    bpm: 90.0,
                    curve: TempoCurve::Linear,
                },
                TempoPoint {
                    ppq: 32.0,
                    bpm: 140.0,
                    curve: TempoCurve::Exponential,
                },
                TempoPoint {
                    ppq: 64.0,
                    bpm: 110.0,
                    curve: TempoCurve::Step,
                },
            ],
            Vec::new(),
        )
        .unwrap();
        let ramp_loop = (4.0, 28.0);
        let ramp_start_sec = ramp_map.ppq_to_seconds(ramp_loop.0);
        let ramp_cycle_sec = ramp_map.ppq_to_seconds(ramp_loop.1) - ramp_start_sec;
        let ramp_cycle_samples = ramp_cycle_sec * sample_rate;
        let ramp_blocks = ((3.5 * ramp_cycle_samples) / frames as f64).ceil() as u64 + 2;
        let mut ramp_reported: Vec<u64> = Vec::new();
        for block in 0..ramp_blocks {
            let start_sample = block * frames as u64;
            let span = ramp_map.span_for_block(start_sample, frames, sample_rate, Some(ramp_loop));
            assert!(span.valid);
            assert_close(span.loop_start_ppq, ramp_loop.0, 0.0, "ramp loop start");
            assert_close(span.loop_end_ppq, ramp_loop.1, 0.0, "ramp loop end");
            if span.end_ppq < span.start_ppq {
                assert!(
                    span.loop_wrap_sample >= 0,
                    "ramp block {block}: end_ppq < start_ppq without wrap"
                );
            }
            if span.loop_wrap_sample >= 0 {
                let wrap = span.loop_wrap_sample as usize;
                assert!(wrap < frames);
                assert_close(
                    span.ppq_at_frame(wrap, frames),
                    span.loop_start_ppq,
                    1e-12,
                    "ramp wrap frame",
                );
                let mut previous = span.ppq_at_frame(0, frames);
                for frame in 1..=frames {
                    let current = span.ppq_at_frame(frame, frames);
                    if frame == wrap {
                        assert_close(current, span.loop_start_ppq, 1e-12, "ramp wrap jump");
                    } else {
                        assert!(
                            current >= previous,
                            "ramp frame {frame}: {current} < {previous}"
                        );
                    }
                    previous = current;
                }
                ramp_reported.push(start_sample + span.loop_wrap_sample as u64);
            }
        }
        let ramp_end_time = (ramp_blocks * frames as u64) as f64 / sample_rate;
        let mut ramp_expected = 0_usize;
        let mut ramp_index = 1_u64;
        loop {
            let wrap_time = ramp_start_sec + ramp_index as f64 * ramp_cycle_sec;
            if wrap_time >= ramp_end_time {
                break;
            }
            ramp_expected += 1;
            ramp_index += 1;
        }
        assert_eq!(ramp_reported.len(), ramp_expected);
        assert!(ramp_reported.len() >= 3);
        for pair in ramp_reported.windows(2) {
            let spacing = pair[1] as f64 - pair[0] as f64;
            assert!(
                (spacing - ramp_cycle_samples).abs() <= 2.0,
                "ramp wrap spacing {spacing} vs cycle {ramp_cycle_samples}"
            );
        }
    }

    #[test]
    fn subnormal_spans_and_huge_meter_ppq_are_rejected() {
        let tiny_ppq = f64::from_bits(2); // smallest span keeping dur > 0
        assert_eq!(
            TempoMap::new(
                vec![
                    TempoPoint {
                        ppq: 0.0,
                        bpm: 120.0,
                        curve: TempoCurve::Linear,
                    },
                    TempoPoint {
                        ppq: tiny_ppq,
                        bpm: 240.0,
                        curve: TempoCurve::Step,
                    },
                ],
                Vec::new()
            )
            .unwrap_err(),
            TempoMapError::NonFinite
        );
        assert_eq!(
            TempoMap::new(
                vec![
                    TempoPoint {
                        ppq: 0.0,
                        bpm: 120.0,
                        curve: TempoCurve::Exponential,
                    },
                    TempoPoint {
                        ppq: tiny_ppq,
                        bpm: 240.0,
                        curve: TempoCurve::Step,
                    },
                ],
                Vec::new()
            )
            .unwrap_err(),
            TempoMapError::NonFinite
        );

        let base_tempo = || {
            vec![TempoPoint {
                ppq: 0.0,
                bpm: 120.0,
                curve: TempoCurve::Step,
            }]
        };
        assert_eq!(
            TempoMap::new(
                base_tempo(),
                vec![
                    MeterPoint {
                        ppq: 0.0,
                        numerator: 4,
                        denominator: 4,
                    },
                    MeterPoint {
                        ppq: 1e300,
                        numerator: 3,
                        denominator: 4,
                    },
                ]
            )
            .unwrap_err(),
            TempoMapError::NonFinite
        );
        assert_eq!(
            TempoMap::new(
                base_tempo(),
                vec![MeterPoint {
                    ppq: 1e300,
                    numerator: 3,
                    denominator: 4,
                }]
            )
            .unwrap_err(),
            TempoMapError::NonFinite
        );
    }

    #[test]
    fn huge_finite_inputs_clamp_to_finite_outputs() {
        let slow = TempoMap::constant(1.0, 4, 4).unwrap();
        for ppq in [f64::MAX, 1e305] {
            let seconds = slow.ppq_to_seconds(ppq);
            assert!(seconds.is_finite(), "ppq_to_seconds({ppq}) = {seconds}");
            assert!(
                slow.ppq_to_sample(ppq, 44_100.0).is_finite(),
                "ppq_to_sample({ppq}) not finite"
            );
        }
        assert_eq!(slow.ppq_to_seconds(f64::MAX), f64::MAX);

        let fast = TempoMap::constant(120.0, 4, 4).unwrap();
        for seconds in [f64::MAX, 1e305] {
            let ppq = fast.seconds_to_ppq(seconds);
            assert!(ppq.is_finite(), "seconds_to_ppq({seconds}) = {ppq}");
            assert!(
                fast.ppq_to_sample(ppq, 48_000.0).is_finite(),
                "ppq_to_sample({ppq}) not finite"
            );
        }
        assert_eq!(fast.seconds_to_ppq(f64::MAX), f64::MAX);
        assert_eq!(fast.ppq_to_sample(f64::MAX, 48_000.0), f64::MAX);
        assert!(fast.sample_to_ppq(u64::MAX, 44_100.0).is_finite());
    }

    #[test]
    fn invalid_inputs_are_rejected_with_specific_errors() {
        let valid_tempo = TempoPoint {
            ppq: 0.0,
            bpm: 120.0,
            curve: TempoCurve::Step,
        };

        // Empty tempo list.
        assert_eq!(
            TempoMap::new(Vec::new(), Vec::new()).unwrap_err(),
            TempoMapError::EmptyTempoPoints
        );

        // BPM validation: NaN/Inf -> NonFinite; <=0 or >999 -> InvalidBpm.
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                TempoMap::new(
                    vec![TempoPoint {
                        ppq: 0.0,
                        bpm: bad,
                        curve: TempoCurve::Step
                    }],
                    Vec::new()
                )
                .unwrap_err(),
                TempoMapError::NonFinite
            );
            assert_eq!(
                TempoMap::constant(bad, 4, 4).unwrap_err(),
                TempoMapError::NonFinite
            );
        }
        for bad in [0.0, -0.001, -120.0, 0.5, 999.001, 1_500.0] {
            assert_eq!(
                TempoMap::new(
                    vec![TempoPoint {
                        ppq: 0.0,
                        bpm: bad,
                        curve: TempoCurve::Step
                    }],
                    Vec::new()
                )
                .unwrap_err(),
                TempoMapError::InvalidBpm
            );
            assert_eq!(
                TempoMap::constant(bad, 4, 4).unwrap_err(),
                TempoMapError::InvalidBpm
            );
        }

        // Non-finite PPQ.
        assert_eq!(
            TempoMap::new(
                vec![TempoPoint {
                    ppq: f64::NAN,
                    bpm: 120.0,
                    curve: TempoCurve::Step
                }],
                Vec::new()
            )
            .unwrap_err(),
            TempoMapError::NonFinite
        );
        assert_eq!(
            TempoMap::new(
                vec![
                    valid_tempo,
                    TempoPoint {
                        ppq: f64::INFINITY,
                        bpm: 120.0,
                        curve: TempoCurve::Step
                    }
                ],
                Vec::new()
            )
            .unwrap_err(),
            TempoMapError::NonFinite
        );

        // First tempo point must be at ppq == 0.0.
        assert_eq!(
            TempoMap::new(
                vec![TempoPoint {
                    ppq: 1.0,
                    bpm: 120.0,
                    curve: TempoCurve::Step
                }],
                Vec::new()
            )
            .unwrap_err(),
            TempoMapError::UnsortedPoints
        );
        assert_eq!(
            TempoMap::new(
                vec![TempoPoint {
                    ppq: -1.0,
                    bpm: 120.0,
                    curve: TempoCurve::Step
                }],
                Vec::new()
            )
            .unwrap_err(),
            TempoMapError::UnsortedPoints
        );

        // Unsorted and duplicate tempo PPQs.
        assert_eq!(
            TempoMap::new(
                vec![
                    valid_tempo,
                    TempoPoint {
                        ppq: 4.0,
                        bpm: 130.0,
                        curve: TempoCurve::Step
                    },
                    TempoPoint {
                        ppq: 2.0,
                        bpm: 140.0,
                        curve: TempoCurve::Step
                    }
                ],
                Vec::new()
            )
            .unwrap_err(),
            TempoMapError::UnsortedPoints
        );
        assert_eq!(
            TempoMap::new(
                vec![
                    valid_tempo,
                    TempoPoint {
                        ppq: 4.0,
                        bpm: 130.0,
                        curve: TempoCurve::Step
                    },
                    TempoPoint {
                        ppq: 4.0,
                        bpm: 140.0,
                        curve: TempoCurve::Step
                    }
                ],
                Vec::new()
            )
            .unwrap_err(),
            TempoMapError::DuplicatePpq
        );

        // Meter validation.
        for (num, den) in [(0, 4), (65, 4), (4, 0), (4, 3), (4, 6), (4, 12), (4, 64)] {
            assert_eq!(
                TempoMap::constant(120.0, num, den).unwrap_err(),
                TempoMapError::InvalidMeter,
                "meter {num}/{den}"
            );
        }
        // Valid edge meters.
        assert!(TempoMap::constant(120.0, 1, 1).is_ok());
        assert!(TempoMap::constant(120.0, 64, 32).is_ok());
        assert_eq!(
            TempoMap::new(
                vec![valid_tempo],
                vec![
                    MeterPoint {
                        ppq: 0.0,
                        numerator: 4,
                        denominator: 4
                    },
                    MeterPoint {
                        ppq: 4.0,
                        numerator: 3,
                        denominator: 4
                    },
                    MeterPoint {
                        ppq: 2.0,
                        numerator: 5,
                        denominator: 4
                    }
                ]
            )
            .unwrap_err(),
            TempoMapError::UnsortedPoints
        );
        assert_eq!(
            TempoMap::new(
                vec![valid_tempo],
                vec![
                    MeterPoint {
                        ppq: 0.0,
                        numerator: 4,
                        denominator: 4
                    },
                    MeterPoint {
                        ppq: 4.0,
                        numerator: 3,
                        denominator: 4
                    },
                    MeterPoint {
                        ppq: 4.0,
                        numerator: 5,
                        denominator: 4
                    }
                ]
            )
            .unwrap_err(),
            TempoMapError::DuplicatePpq
        );
        assert_eq!(
            TempoMap::new(
                vec![valid_tempo],
                vec![MeterPoint {
                    ppq: f64::NAN,
                    numerator: 4,
                    denominator: 4
                }]
            )
            .unwrap_err(),
            TempoMapError::NonFinite
        );
    }

    #[test]
    fn queries_clamp_safely_and_reject_invalid_sample_rates() {
        let map = complex_map();
        assert_eq!(map.seconds_to_ppq(-5.0), 0.0);
        assert_eq!(map.seconds_to_ppq(f64::NAN), 0.0);
        assert_eq!(map.seconds_to_ppq(f64::INFINITY), 0.0);
        assert_eq!(map.ppq_to_seconds(-5.0), 0.0);
        assert_eq!(map.ppq_to_seconds(f64::NAN), 0.0);
        assert_eq!(map.tempo_at_ppq(f64::NAN), map.tempo_at_ppq(0.0));
        assert_eq!(map.meter_at_ppq(-1.0), (4, 4));

        for bad_sr in [0.0, -48_000.0, f64::NAN, f64::INFINITY] {
            assert_eq!(map.sample_to_ppq(100, bad_sr), 0.0);
            assert_eq!(map.ppq_to_sample(10.0, bad_sr), 0.0);
            let span = map.span_for_block(100, 512, bad_sr, Some((0.0, 4.0)));
            assert!(!span.valid);
            assert_eq!(span.loop_wrap_sample, -1);
            assert_close(span.start_ppq, 0.0, 0.0, "invalid span start");
            assert_close(span.end_ppq, 0.0, 0.0, "invalid span end");
            assert_eq!((span.time_sig_num, span.time_sig_den), (4, 4));
        }
    }

    #[test]
    fn mid_block_step_tempo_jump_integrates_piecewise_segments_across_block_sizes() {
        let sr = 48_000.0;
        // 60 BPM from PPQ 0..1 (1.0 second = 48_000 samples), then step jump to 180 BPM.
        let map = TempoMap::new(
            vec![
                TempoPoint {
                    ppq: 0.0,
                    bpm: 60.0,
                    curve: TempoCurve::Step,
                },
                TempoPoint {
                    ppq: 1.0,
                    bpm: 180.0,
                    curve: TempoCurve::Step,
                },
            ],
            Vec::new(),
        )
        .unwrap();

        let jump_sample = 48_000u64;
        for &frames in &[32usize, 128usize, 512usize] {
            let half = frames / 2;
            let start_sample = jump_sample - half as u64;
            let span = map.span_for_block(start_sample, frames, sr, None);
            assert_eq!(span.tempo_segment_count, 2);
            assert_close(span.start_bpm, 60.0, 1e-12, "start bpm");
            assert_close(span.end_bpm, 180.0, 1e-12, "end bpm");

            // Exact beat 1.0 crossing must occur at frame == frames / 2.
            let mid_ppq = span.ppq_at_frame(half, frames);
            assert_close(mid_ppq, 1.0, 1e-12, "mid-block step crossing");

            // Every sample in the span must match exact map.sample_to_ppq within 1e-12.
            for i in 0..frames {
                let expected = map.sample_to_ppq(start_sample + i as u64, sr);
                let actual = span.ppq_at_frame(i, frames);
                assert_close(actual, expected, 1e-12, "per-sample piecewise ppq");
            }
        }

        // Closing boundary case: a span ending *exactly* on the step at PPQ 1.0
        // must preserve the left-hand 60 BPM slope throughout the block.
        let closing = map.span_for_block(jump_sample - 128, 128, sr, None);
        assert_close(closing.start_bpm, 60.0, 1e-12, "closing start bpm");
        assert_close(closing.end_bpm, 60.0, 1e-12, "closing left-hand end bpm");
        assert_close(
            closing.ppq_at_frame(64, 128),
            map.sample_to_ppq(jump_sample - 64, sr),
            1e-12,
            "closing midpoint ppq",
        );
    }
}
