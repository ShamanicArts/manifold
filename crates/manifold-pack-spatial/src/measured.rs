//! Reference projection of measured head-related impulse responses to FOA.
//!
//! An offline importer owns dataset rights, SOFA parsing, receiver ordering,
//! coordinate conversion, rate conversion and choice of measurement weights.
//! Here the left ear is at positive Y, forward is +X and up is +Z. Each
//! measurement supplies one already oriented stereo pair. The fit minimizes
//! weighted time-domain squared error in the four ACN/SN3D components.
//! This first-order baseline can lose interaural delay and high-frequency
//! detail. Evaluate it on held-out directions before choosing a decoder.
//!
//! The reference FIR below is deliberately direct. Use the prepared filters
//! with a partitioned engine for long responses or many listeners. This
//! helper does not change the built-in analytic headphone node.

/// Maximum number of filter taps after applying per-ear delays.
pub const MAX_TAPS: usize = 2048;

#[derive(Clone, Copy, Debug)]
pub struct Measurement<'a> {
    /// Degrees, positive towards the left. Accepts either ±180 or 0..360.
    pub azimuth_deg: f32,
    /// Degrees above the horizontal, within ±90.
    pub elevation_deg: f32,
    /// A single measurement shell in metres.
    pub distance_m: f32,
    /// Native rate of this pair after any offline resampling.
    pub rate_hz: u32,
    /// Positive sample weight, e.g. area represented on the sphere.
    pub weight: f32,
    /// Left and right, conserving original gain and timing.
    pub ears: [&'a [f32]; 2],
    /// Additional left/right delays in **samples**, zero when baked in.
    /// Fractional samples use two-tap linear interpolation before fitting.
    pub delay_frames: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FitError {
    SampleRate,
    InvalidDirection,
    Distance,
    Weight,
    Delay,
    Length,
    NonFinite,
    SilentEar,
    InsufficientCoverage,
}

/// One tap of the stereo FIR. Each row multiplies W, Y, Z and X.
pub type StereoTap = [[f32; 4]; 2];

/// Immutable decoder coefficients, independent of listener history.
pub struct MeasuredFoa {
    rate_hz: u32,
    taps: Vec<StereoTap>,
}

impl Measurement<'_> {
    fn basis(self) -> [f64; 4] {
        let (sa, ca) = f64::from(self.azimuth_deg).to_radians().sin_cos();
        let (se, ce) = f64::from(self.elevation_deg).to_radians().sin_cos();
        [1.0, sa * ce, se, ca * ce]
    }

    fn validate(self, rate_hz: u32, reference_m: f32) -> Result<usize, FitError> {
        if self.rate_hz != rate_hz {
            return Err(FitError::SampleRate);
        }
        if !(-180.0..=360.0).contains(&self.azimuth_deg)
            || !(-90.0..=90.0).contains(&self.elevation_deg)
        {
            return Err(FitError::InvalidDirection);
        }
        if !self.distance_m.is_finite()
            || self.distance_m <= 0.
            || (self.distance_m - reference_m).abs() > 1e-4 * reference_m
        {
            return Err(FitError::Distance);
        }
        if !self.weight.is_finite() || self.weight <= 0. {
            return Err(FitError::Weight);
        }
        let n = self.ears[0].len();
        if n == 0 || n > MAX_TAPS || self.ears[1].len() != n {
            return Err(FitError::Length);
        }
        let mut taps = n;
        for delay in self.delay_frames {
            if !(0.0..=MAX_TAPS as f32).contains(&delay) {
                return Err(FitError::Delay);
            }
            taps = taps.max(n + delay.ceil() as usize);
        }
        if taps > MAX_TAPS {
            return Err(FitError::Length);
        }
        Ok(taps)
    }
}

impl MeasuredFoa {
    /// Fit offline at the target sample rate. Reject mixed rates, mixed
    /// distances, missing ears and rank-deficient or ill-conditioned scans.
    /// Measurements may differ in duration. Short responses imply zero tails.
    pub fn fit(rate_hz: u32, directions: &[Measurement<'_>]) -> Result<Self, FitError> {
        if rate_hz == 0 {
            return Err(FitError::SampleRate);
        }
        if directions.len() < 4 {
            return Err(FitError::InsufficientCoverage);
        }
        let mut n = 0;
        for d in directions {
            n = n.max(d.validate(rate_hz, directions[0].distance_m)?);
        }
        let mut gram = [[0.; 4]; 4];
        let mut rhs = vec![[[0.; 4]; 2]; n];
        let mut heard = [false; 2];
        for d in directions {
            let b = d.basis();
            let w = f64::from(d.weight);
            for (row, &x) in gram.iter_mut().zip(&b) {
                for (cell, &y) in row.iter_mut().zip(&b) {
                    *cell += w * x * y;
                }
            }
            for (ear, &samples) in d.ears.iter().enumerate() {
                let delay = d.delay_frames[ear];
                let a = f64::from(delay.fract());
                for (t, &v) in samples.iter().enumerate() {
                    if !v.is_finite() {
                        return Err(FitError::NonFinite);
                    }
                    heard[ear] |= v != 0.;
                    let i = t + delay as usize;
                    let scaled = w * f64::from(v);
                    for (ch, &x) in b.iter().enumerate() {
                        rhs[i][ear][ch] += scaled * x * (1. - a);
                        if a > 0. {
                            rhs[i + 1][ear][ch] += scaled * x * a;
                        }
                    }
                }
            }
        }
        if !heard[0] || !heard[1] {
            return Err(FitError::SilentEar);
        }
        let l = cholesky(gram)?;
        let mut taps = Vec::with_capacity(n);
        for stereo in rhs {
            let tap = stereo.map(|b| solve(l, b).map(|x| x as f32));
            if !tap.iter().flatten().all(|v| v.is_finite()) {
                return Err(FitError::NonFinite);
            }
            taps.push(tap);
        }
        Ok(Self { rate_hz, taps })
    }

    pub fn rate_hz(&self) -> u32 {
        self.rate_hz
    }

    /// Preserve calibration. No per-ear normalization, gain or limiter.
    pub fn taps(&self) -> &[StereoTap] {
        &self.taps
    }

    /// Allocate independent history off the audio thread.
    pub fn decoder(&self, rate_hz: u32) -> Result<Decoder<'_>, FitError> {
        if self.rate_hz != rate_hz {
            return Err(FitError::SampleRate);
        }
        Ok(Decoder {
            taps: &self.taps,
            history: vec![[0.; 4]; self.taps.len()],
            head: 0,
        })
    }
}

type Matrix = [[f64; 4]; 4];

// Four columns, factored once for all ears and taps.
fn cholesky(gram: Matrix) -> Result<Matrix, FitError> {
    let mut l = [[0.; 4]; 4];
    for i in 0..4 {
        for j in 0..=i {
            let sum = gram[i][j] - dot(&l[i][..j], &l[j][..j]);
            l[i][j] = if i == j {
                if sum <= gram[0][0] * 1e-8 {
                    return Err(FitError::InsufficientCoverage);
                }
                sum.sqrt()
            } else {
                sum / l[j][j]
            };
        }
    }
    Ok(l)
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn solve(l: Matrix, mut b: [f64; 4]) -> [f64; 4] {
    for i in 0..4 {
        b[i] = (b[i] - dot(&l[i][..i], &b[..i])) / l[i][i];
    }
    for i in (0..4).rev() {
        for k in (i + 1)..4 {
            b[i] -= l[k][i] * b[k];
        }
        b[i] /= l[i][i];
    }
    b
}

/// Allocation-free reference FIR for one listener. History persists between
/// callbacks. Cost is eight multiply-accumulates per tap per frame.
pub struct Decoder<'a> {
    taps: &'a [StereoTap],
    history: Vec<[f32; 4]>,
    head: usize,
}

impl Decoder<'_> {
    pub fn reset(&mut self) {
        self.history.fill([0.; 4]);
        self.head = 0;
    }

    /// Input ACN/SN3D W, Y, Z, X. Return left and right samples.
    pub fn render_frame(&mut self, field: [f32; 4]) -> [f32; 2] {
        self.head = if self.head == 0 {
            self.history.len() - 1
        } else {
            self.head - 1
        };
        self.history[self.head] = field;
        let (older, newer) = self.history.split_at(self.head);
        let mut result = [0.; 2];
        for (sample, tap) in newer.iter().chain(older).zip(self.taps) {
            for (out, ear) in result.iter_mut().zip(tap) {
                *out += sample[0] * ear[0]
                    + sample[1] * ear[1]
                    + sample[2] * ear[2]
                    + sample[3] * ear[3];
            }
        }
        result
    }
}
