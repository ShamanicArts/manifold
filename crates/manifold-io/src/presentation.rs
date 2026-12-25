//! Control-thread conversion between a monotonic host clock and output frames.
//!
//! Observe pairs at the *device presentation* boundary. A callback timestamp
//! paired with its render cursor omits output lead and biases every estimate.
//! Capture transport in the same monotonic time domain. At delivery, project
//! that snapshot to the first frame being scheduled. No wall clock is read.
//! Restart on suspension, device replacement or sample-rate changes.

use manifold_node::TransportState;

const HISTORY: usize = 16;
const NS_PER_SECOND: f64 = 1e9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockError {
    InvalidRate,
    InvalidTransport,
    StaleGeneration,
    OutOfOrder,
    Outlier,
    NotCalibrated,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockFit {
    pub observations: usize,
    pub effective_hz: f64,
    pub rms_error_frames: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct ProjectedTransport {
    pub generation: u64,
    pub presentation_frame: u64,
    pub captured_ns: u64,
    /// Musical tempo for display and transmission to other participants.
    pub session_tempo_bpm: f64,
    /// Render with TransportState::to_span at the nominal sample rate.
    /// Its tempo includes the device rate correction, exactly once.
    pub transport: TransportState,
    pub fit: ClockFit,
}

#[derive(Clone, Copy, Default)]
struct Pair {
    frame: u64,
    host_ns: u64,
}

#[derive(Clone, Copy)]
struct Model {
    fit: ClockFit,
    ns_per_frame: f64,
    offset_ns: f64,
}

/// Subtract before conversion so large clock epochs do not erase small deltas.
fn delta(a: u64, b: u64) -> f64 {
    (i128::from(a) - i128::from(b)) as f64
}

pub struct PresentationClock {
    generation: u64,
    nominal_hz: u32,
    known_hz: Option<f64>,
    pairs: [Pair; HISTORY],
    count: usize,
    model: Option<Model>,
}

impl PresentationClock {
    /// Supply an independently measured device rate for one-pair acquisition.
    /// Otherwise two or more pairs determine the slope by least squares.
    /// The capture clock and presentation clock must share a monotonic epoch.
    pub fn new(
        generation: u64,
        nominal_hz: u32,
        known_hz: Option<f64>,
    ) -> Result<Self, ClockError> {
        if nominal_hz == 0 || known_hz.is_some_and(|hz| !plausible_rate(nominal_hz, hz)) {
            return Err(ClockError::InvalidRate);
        }
        Ok(Self {
            generation,
            nominal_hz,
            known_hz,
            pairs: [Pair::default(); HISTORY],
            count: 0,
            model: None,
        })
    }

    /// Drop all observations. Older events cannot reactivate a retired stream.
    pub fn restart(
        &mut self,
        generation: u64,
        nominal_hz: u32,
        known_hz: Option<f64>,
    ) -> Result<(), ClockError> {
        if generation <= self.generation {
            return Err(ClockError::StaleGeneration);
        }
        *self = Self::new(generation, nominal_hz, known_hz)?;
        Ok(())
    }

    pub fn fit(&self) -> Option<ClockFit> {
        self.model.map(|m| m.fit)
    }

    /// Fit at most 16 recent pairs. Reject rates outside ±2% of nominal and
    /// individual residuals over 64 frames without modifying the previous fit.
    pub fn observe(&mut self, generation: u64, frame: u64, host_ns: u64) -> Result<(), ClockError> {
        if generation != self.generation {
            return Err(ClockError::StaleGeneration);
        }
        let prev = self.pairs[0];
        if self.count > 0 && (frame <= prev.frame || host_ns <= prev.host_ns) {
            return Err(ClockError::OutOfOrder);
        }
        let mut pairs = self.pairs;
        pairs.rotate_right(1);
        pairs[0] = Pair { frame, host_ns };
        let count = (self.count + 1).min(HISTORY);
        let model = if count >= 2 || self.known_hz.is_some() {
            Some(self.estimate(&pairs[..count])?)
        } else {
            None
        };
        self.pairs = pairs;
        self.count = count;
        self.model = model;
        Ok(())
    }

    fn estimate(&self, pairs: &[Pair]) -> Result<Model, ClockError> {
        let n = pairs.len() as f64;
        let latest = pairs[0];
        let points = pairs.iter().map(|p| {
            (
                delta(p.frame, latest.frame),
                delta(p.host_ns, latest.host_ns),
            )
        });
        let (sx, sy) = points
            .clone()
            .fold((0.0, 0.0), |(a, b), (x, y)| (a + x, b + y));
        let (mx, my) = (sx / n, sy / n);
        let ns_per_frame = match self.known_hz {
            Some(rate) => NS_PER_SECOND / rate,
            None => {
                let (xx, xy) = points.clone().fold((0.0, 0.0), |(xx, xy), (x, y)| {
                    (xx + (x - mx).powi(2), xy + (x - mx) * (y - my))
                });
                xy / xx
            }
        };
        let effective_hz = NS_PER_SECOND / ns_per_frame;
        if !plausible_rate(self.nominal_hz, effective_hz) {
            return Err(ClockError::Outlier);
        }
        let offset_ns = my - mx * ns_per_frame;
        let mut squared = 0.0;
        for (x, y) in points {
            let error = (y - (offset_ns + x * ns_per_frame)) / ns_per_frame;
            if error.abs() > 64.0 {
                return Err(ClockError::Outlier);
            }
            squared += error * error;
        }
        Ok(Model {
            fit: ClockFit {
                observations: pairs.len(),
                effective_hz,
                rms_error_frames: (squared / n).sqrt(),
            },
            ns_per_frame,
            offset_ns,
        })
    }

    /// Project a constant-tempo capture to a chosen presentation frame. The
    /// host splits at intervening tempo changes, seeks and loops, then supplies
    /// a new capture. Stopped positions stay fixed, including their bar origin.
    pub fn project(
        &self,
        generation: u64,
        captured_ns: u64,
        mut transport: TransportState,
        presentation_frame: u64,
    ) -> Result<ProjectedTransport, ClockError> {
        if generation != self.generation {
            return Err(ClockError::StaleGeneration);
        }
        let model = self.model.ok_or(ClockError::NotCalibrated)?;
        let session_tempo_bpm = transport.tempo_bpm;
        if !transport.valid
            || !session_tempo_bpm.is_finite()
            || session_tempo_bpm <= 0.0
            || !transport.ppq_position.is_finite()
            || !transport.bar_start_ppq.is_finite()
            || transport.time_sig_num == 0
            || transport.time_sig_den == 0
        {
            return Err(ClockError::InvalidTransport);
        }
        if transport.playing {
            let latest = self.pairs[0];
            let elapsed_ns = delta(latest.host_ns, captured_ns)
                + model.offset_ns
                + delta(presentation_frame, latest.frame) * model.ns_per_frame;
            transport.ppq_position += elapsed_ns * (session_tempo_bpm / (60.0 * NS_PER_SECOND));
            let bar = f64::from(transport.time_sig_num) * 4.0 / f64::from(transport.time_sig_den);
            let bars = ((transport.ppq_position - transport.bar_start_ppq) / bar).floor();
            transport.bar_start_ppq += bars * bar;
        }
        transport.tempo_bpm *= f64::from(self.nominal_hz) / model.fit.effective_hz;
        if !transport.ppq_position.is_finite()
            || !transport.bar_start_ppq.is_finite()
            || !transport.tempo_bpm.is_finite()
            || transport.tempo_bpm <= 0.0
        {
            return Err(ClockError::InvalidTransport);
        }
        Ok(ProjectedTransport {
            generation,
            presentation_frame,
            captured_ns,
            session_tempo_bpm,
            transport,
            fit: model.fit,
        })
    }
}

fn plausible_rate(nominal_hz: u32, hz: f64) -> bool {
    hz.is_finite() && (hz / f64::from(nominal_hz) - 1.0).abs() <= 0.02
}
