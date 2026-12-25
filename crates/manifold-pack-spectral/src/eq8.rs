//! Eight-band stereo EQ port of the legacy EQ8Node scalar path.

use manifold_node::simd::Simd4;
use std::f32::consts::{FRAC_1_SQRT_2, PI};

pub const BAND_COUNT: usize = 8;
pub const MAX_STAGES: usize = 4;
pub const PARAM_COUNT: usize = BAND_COUNT * 5 + 2 + BAND_COUNT * 2;
pub fn defaults() -> [f32; PARAM_COUNT] {
    let mut values = [0.0; PARAM_COUNT];
    let mut band = 0;
    while band < BAND_COUNT {
        values[band * 5 + 1] = TYPES[band] as f32;
        values[band * 5 + 2] = FREQUENCIES[band];
        values[band * 5 + 4] = 1.0;
        band += 1;
    }
    values[41] = 1.0;
    values
}
const FREQUENCIES: [f32; BAND_COUNT] = [60.0, 120.0, 250.0, 500.0, 1000.0, 2500.0, 6000.0, 12000.0];
const TYPES: [u8; BAND_COUNT] = [1, 0, 0, 0, 0, 0, 0, 2];

#[derive(Clone, Copy, Default)]
struct Coeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}
impl Coeffs {
    const IDENTITY: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };
    fn normalized(b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) -> Self {
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }
}

/// Output level below which a filter's history no longer matters.
const SILENCE: f32 = 1.0e-7;

#[derive(Clone, Copy, Default)]
struct State {
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}
impl State {
    fn process(&mut self, x: f32, c: Coeffs) -> f32 {
        let y = c.b0 * x + c.b1 * self.x1 + c.b2 * self.x2 - c.a1 * self.y1 - c.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

#[derive(Clone, Copy)]
struct Band {
    enabled: bool,
    kind: u8,
    freq: f32,
    gain: f32,
    q: f32,
    placement: u8,
    slope: u8,
}
impl Band {
    fn new(index: usize) -> Self {
        Self {
            enabled: false,
            kind: TYPES[index],
            freq: FREQUENCIES[index],
            gain: 0.0,
            q: 1.0,
            placement: 0,
            slope: 0,
        }
    }
    fn close_to(&self, other: &Self) -> bool {
        self.enabled == other.enabled
            && self.kind == other.kind
            && self.placement == other.placement
            && self.slope == other.slope
            && (self.freq - other.freq).abs() <= 0.5
            && (self.gain - other.gain).abs() <= 0.02
            && (self.q - other.q).abs() <= 0.01
    }
}

pub struct Eq8 {
    sample_rate: f32,
    smooth: f32,
    target: [Band; BAND_COUNT],
    current: [Band; BAND_COUNT],
    cached: [Band; BAND_COUNT],
    coeffs: [[Coeffs; MAX_STAGES]; BAND_COUNT],
    stage_count: [usize; BAND_COUNT],
    state: [[[State; MAX_STAGES]; BAND_COUNT]; 2],
    output_target: f32,
    output_db: f32,
    mix_target: f32,
    mix: f32,
    /// Consecutive silent output samples.
    quiet: usize,
}
impl Eq8 {
    /// Copy bounded filter and smoothing history while retaining newly prepared targets.
    pub fn transfer_processing_state_from(&mut self, previous: &Self) -> bool {
        if self.sample_rate != previous.sample_rate {
            return false;
        }
        self.current = previous.current;
        self.cached = previous.cached;
        self.coeffs = previous.coeffs;
        self.stage_count = previous.stage_count;
        self.state = previous.state;
        self.output_db = previous.output_db;
        self.mix = previous.mix;
        true
    }

    /// Authored controls, including disabled bands. Read on the audio thread
    /// when producing a coherent Main session header.
    pub fn control_snapshot(&self) -> [f32; PARAM_COUNT] {
        let mut controls = [0.0; PARAM_COUNT];
        for index in 0..BAND_COUNT {
            let band = self.target[index];
            let offset = index * 5;
            controls[offset] = f32::from(band.enabled);
            controls[offset + 1] = band.kind as f32;
            controls[offset + 2] = band.freq;
            controls[offset + 3] = band.gain;
            controls[offset + 4] = band.q;
            controls[42 + index] = band.placement as f32;
            controls[50 + index] = band.slope as f32;
        }
        controls[40] = self.output_target;
        controls[41] = self.mix_target;
        controls
    }

    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let bands = std::array::from_fn(Band::new);
        let mut eq = Self {
            sample_rate,
            smooth: ((1.0 - (-1.0 / (0.01 * sample_rate as f64)).exp()) as f32).clamp(0.0001, 1.0),
            target: bands,
            current: bands,
            cached: bands,
            coeffs: [[Coeffs::IDENTITY; MAX_STAGES]; BAND_COUNT],
            stage_count: [1; BAND_COUNT],
            state: [[[State::default(); MAX_STAGES]; BAND_COUNT]; 2],
            output_target: 0.0,
            output_db: 0.0,
            mix_target: 1.0,
            mix: 1.0,
            quiet: 0,
        };
        let mut id = 0;
        while id < PARAM_COUNT {
            eq.set_parameter(id as u32, params[id]);
            id += 1;
        }
        eq.current = eq.target;
        eq.output_db = eq.output_target;
        eq.mix = eq.mix_target;
        eq.cached = std::array::from_fn(Band::new);
        for band in 0..BAND_COUNT {
            eq.update_band_coeffs(band, eq.current[band]);
            eq.cached[band] = eq.current[band];
        }
        eq
    }
    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id as usize {
            0..40 => {
                let band = &mut self.target[id as usize / 5];
                match id % 5 {
                    0 => band.enabled = value >= 0.5,
                    1 => band.kind = value.round().clamp(0.0, 7.0) as u8,
                    2 => band.freq = value.clamp(20.0, 20000.0),
                    3 => band.gain = value.clamp(-24.0, 24.0),
                    _ => band.q = value.clamp(0.1, 24.0),
                }
            }
            40 => self.output_target = value.clamp(-24.0, 24.0),
            41 => self.mix_target = value.clamp(0.0, 1.0),
            42..50 => {
                let band = &mut self.target[id as usize - 42];
                band.placement = value.round().clamp(0.0, 4.0) as u8;
            }
            50..58 => {
                let band = &mut self.target[id as usize - 50];
                band.slope = value.round().clamp(0.0, 2.0) as u8;
            }
            _ => return false,
        }
        true
    }

    pub fn reset(&mut self) {
        self.current = self.target;
        self.cached = self.target;
        for band in 0..BAND_COUNT {
            self.update_band_coeffs(band, self.target[band]);
        }
        self.state = [[[State::default(); MAX_STAGES]; BAND_COUNT]; 2];
        self.quiet = 0;
        self.output_db = self.output_target;
        self.mix = self.mix_target;
    }

    /// Current effective response; multiplies the complex transfer function across
    /// all active stages of every enabled band.
    pub fn response_db_at(&self, frequency: f32) -> Option<f32> {
        if !frequency.is_finite() || frequency <= 0.0 || frequency >= self.sample_rate * 0.5 {
            return None;
        }
        let angle = 2.0 * std::f64::consts::PI * frequency as f64 / self.sample_rate as f64;
        let cos1 = angle.cos();
        let sin1 = angle.sin();
        let cos2 = (2.0 * angle).cos();
        let sin2 = (2.0 * angle).sin();
        let mut real = 1.0f64;
        let mut imag = 0.0f64;
        for band in 0..BAND_COUNT {
            if !self.current[band].enabled {
                continue;
            }
            let stages = self.stage_count[band];
            // Indexed loop kept for manifold-blood AST subset (no iterator combinators).
            #[allow(clippy::needless_range_loop)]
            for stage in 0..stages {
                let c = self.coeffs[band][stage];
                let nr = c.b0 as f64 + c.b1 as f64 * cos1 + c.b2 as f64 * cos2;
                let ni = -(c.b1 as f64 * sin1 + c.b2 as f64 * sin2);
                let dr = 1.0 + c.a1 as f64 * cos1 + c.a2 as f64 * cos2;
                let di = -(c.a1 as f64 * sin1 + c.a2 as f64 * sin2);
                let denom = dr * dr + di * di;
                if denom <= 1e-24 {
                    return None;
                }
                let br = (nr * dr + ni * di) / denom;
                let bi = (ni * dr - nr * di) / denom;
                let next_real = real * br - imag * bi;
                let next_imag = real * bi + imag * br;
                real = next_real;
                imag = next_imag;
            }
        }
        let gain = 10.0f64.powf(self.output_db as f64 / 20.0);
        real = (1.0 - self.mix as f64) + self.mix as f64 * gain * real;
        imag *= self.mix as f64 * gain;
        Some((20.0 * (real * real + imag * imag).sqrt().max(1e-6).log10()) as f32)
    }

    fn lp_hp_stage(cos: f32, sin: f32, q: f32, is_hp: bool) -> Coeffs {
        let alpha = sin / (2.0 * q);
        if is_hp {
            let c = (1.0 + cos) * 0.5;
            Coeffs::normalized(c, -(1.0 + cos), c, 1.0 + alpha, -2.0 * cos, 1.0 - alpha)
        } else {
            let c = (1.0 - cos) * 0.5;
            Coeffs::normalized(c, 1.0 - cos, c, 1.0 + alpha, -2.0 * cos, 1.0 - alpha)
        }
    }

    fn shelf_stage(cos: f32, sin: f32, gain_db: f32, q_shelf: f32, is_high: bool) -> Coeffs {
        if gain_db.abs() < 1e-4 {
            return Coeffs::IDENTITY;
        }
        let a = 10.0f32.powf(gain_db / 40.0);
        let k = sin * a.sqrt() / q_shelf;
        if is_high {
            Coeffs::normalized(
                a * ((a + 1.0) + (a - 1.0) * cos + k),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                a * ((a + 1.0) + (a - 1.0) * cos - k),
                (a + 1.0) - (a - 1.0) * cos + k,
                2.0 * ((a - 1.0) - (a + 1.0) * cos),
                (a + 1.0) - (a - 1.0) * cos - k,
            )
        } else {
            Coeffs::normalized(
                a * ((a + 1.0) - (a - 1.0) * cos + k),
                2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                a * ((a + 1.0) - (a - 1.0) * cos - k),
                (a + 1.0) + (a - 1.0) * cos + k,
                -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                (a + 1.0) + (a - 1.0) * cos - k,
            )
        }
    }

    fn update_band_coeffs(&mut self, band_idx: usize, band: Band) {
        let old_stages = self.stage_count[band_idx];
        let f = band
            .freq
            .clamp(20.0, (self.sample_rate * 0.45).clamp(40.0, 20000.0));
        let w0 = 2.0 * PI * f / self.sample_rate;
        let cos = w0.cos();
        let sin = w0.sin();
        let q = band.q.clamp(0.1, 24.0);

        if band.kind == 7 {
            // Symmetrical +/-gain/2 dB tilt around freqHz (positive = bright, negative = warm).
            let half_gain = band.gain * 0.5;
            let q_shelf = (q * FRAC_1_SQRT_2).clamp(0.1, 24.0);
            self.coeffs[band_idx][0] = Self::shelf_stage(cos, sin, -half_gain, q_shelf, false);
            self.coeffs[band_idx][1] = Self::shelf_stage(cos, sin, half_gain, q_shelf, true);
            self.coeffs[band_idx][2] = Coeffs::IDENTITY;
            self.coeffs[band_idx][3] = Coeffs::IDENTITY;
            self.stage_count[band_idx] = 2;
        } else if (band.kind == 3 || band.kind == 4) && band.slope == 1 {
            // 24 dB/oct (4th-order Butterworth cascade with resonant final stage).
            let is_hp = band.kind == 4;
            let q_final = (1.306563 * (q / FRAC_1_SQRT_2)).clamp(0.1, 24.0);
            self.coeffs[band_idx][0] = Self::lp_hp_stage(cos, sin, 0.5411961, is_hp);
            self.coeffs[band_idx][1] = Self::lp_hp_stage(cos, sin, q_final, is_hp);
            self.coeffs[band_idx][2] = Coeffs::IDENTITY;
            self.coeffs[band_idx][3] = Coeffs::IDENTITY;
            self.stage_count[band_idx] = 2;
        } else if (band.kind == 3 || band.kind == 4) && band.slope == 2 {
            // 48 dB/oct (8th-order Butterworth cascade with resonant final stage).
            let is_hp = band.kind == 4;
            let q_final = (2.5629154 * (q / FRAC_1_SQRT_2)).clamp(0.1, 24.0);
            self.coeffs[band_idx][0] = Self::lp_hp_stage(cos, sin, 0.5097956, is_hp);
            self.coeffs[band_idx][1] = Self::lp_hp_stage(cos, sin, 0.6013449, is_hp);
            self.coeffs[band_idx][2] = Self::lp_hp_stage(cos, sin, 0.8999762, is_hp);
            self.coeffs[band_idx][3] = Self::lp_hp_stage(cos, sin, q_final, is_hp);
            self.stage_count[band_idx] = 4;
        } else {
            self.coeffs[band_idx][0] = self.coefficients(band);
            self.coeffs[band_idx][1] = Coeffs::IDENTITY;
            self.coeffs[band_idx][2] = Coeffs::IDENTITY;
            self.coeffs[band_idx][3] = Coeffs::IDENTITY;
            self.stage_count[band_idx] = 1;
        }

        let new_stages = self.stage_count[band_idx];
        if new_stages > old_stages {
            for s in old_stages..new_stages {
                self.state[0][band_idx][s] = State::default();
                self.state[1][band_idx][s] = State::default();
            }
        }
    }
    fn coefficients(&self, band: Band) -> Coeffs {
        let f = band
            .freq
            .clamp(20.0, (self.sample_rate * 0.45).clamp(40.0, 20000.0));
        let w0 = 2.0 * PI * f / self.sample_rate;
        let cos = w0.cos();
        let sin = w0.sin();
        let q = band.q.clamp(0.1, 24.0);
        let a = 10.0f32.powf(band.gain / 40.0);
        match band.kind {
            0 => {
                // Vicanek (2016) Matched Second-Order Peaking EQ ("Matched One-Pole and
                // Two-Pole Digital Filters") — eliminates bilinear Nyquist cramping at
                // 10–14 kHz with zero extra CPU or latency, and uses exact pole/zero
                // inversion for symmetrical boost/cut behavior.
                if band.gain.abs() < 1e-4 {
                    return Coeffs::normalized(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);
                }
                let is_cut = band.gain < 0.0;
                let g_lin = 10.0f64.powf(f64::from(band.gain.abs()) / 20.0);
                let w0 = 2.0 * std::f64::consts::PI * f64::from(f) / f64::from(self.sample_rate);
                let q64 = f64::from(q);
                let q_d = q64 * g_lin.sqrt();
                let inv_2qd = 1.0 / (2.0 * q_d);
                let r = (-w0 * inv_2qd).exp();
                let a1 = if inv_2qd <= 1.0 {
                    -2.0 * r * (w0 * (1.0 - inv_2qd * inv_2qd).sqrt()).cos()
                } else {
                    -2.0 * r * (w0 * (inv_2qd * inv_2qd - 1.0).sqrt()).cosh()
                };
                let a2 = r * r;

                let s_half = (0.5 * w0).sin();
                let phi1 = s_half * s_half;
                let phi0 = 1.0 - phi1;
                let phi2 = 4.0 * phi0 * phi1;

                let cap_a0 = (1.0 + a1 + a2).powi(2);
                let cap_a1 = (1.0 - a1 + a2).powi(2);
                let cap_a2 = -4.0 * a2;

                // Match exact analog prototype magnitude at Nyquist as well as DC and w0.
                let f_ratio = (0.5 * f64::from(self.sample_rate)) / f64::from(f);
                let term = (1.0 - f_ratio * f_ratio).powi(2);
                let q_sq = q64 * q64;
                let g_nyq_sq = (term + (g_lin * f_ratio * f_ratio) / q_sq)
                    / (term + (f_ratio * f_ratio) / (q_sq * g_lin));

                let cap_b0 = cap_a0;
                let cap_b1 = cap_a1 * g_nyq_sq;
                let r1 = g_lin * g_lin * (cap_a0 * phi0 + cap_a1 * phi1 + cap_a2 * phi2);
                let cap_b2 = (r1 - cap_b0 * phi0 - cap_b1 * phi1) / phi2.max(1e-12);

                let s0 = cap_b0.max(0.0).sqrt();
                let s1 = cap_b1.max(0.0).sqrt();
                let w_sum = 0.5 * (s0 + s1);
                let disc = (w_sum * w_sum + cap_b2).max(0.0);
                let b0 = 0.5 * (w_sum + disc.sqrt());
                let b1 = 0.5 * (s0 - s1);
                let b2 = w_sum - b0;

                if is_cut {
                    Coeffs::normalized(1.0, a1 as f32, a2 as f32, b0 as f32, b1 as f32, b2 as f32)
                } else {
                    Coeffs::normalized(b0 as f32, b1 as f32, b2 as f32, 1.0, a1 as f32, a2 as f32)
                }
            }
            1 => {
                let alpha = sin / 2.0 * a.sqrt();
                Coeffs::normalized(
                    a * ((a + 1.0) - (a - 1.0) * cos + 2.0 * alpha),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - 2.0 * alpha),
                    (a + 1.0) + (a - 1.0) * cos + 2.0 * alpha,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - 2.0 * alpha,
                )
            }
            2 => {
                let alpha = sin / 2.0 * a.sqrt();
                Coeffs::normalized(
                    a * ((a + 1.0) + (a - 1.0) * cos + 2.0 * alpha),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - 2.0 * alpha),
                    (a + 1.0) - (a - 1.0) * cos + 2.0 * alpha,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - 2.0 * alpha,
                )
            }
            kind => {
                let alpha = sin / (2.0 * q);
                let (b0, b1, b2) = match kind {
                    3 => ((1.0 - cos) * 0.5, 1.0 - cos, (1.0 - cos) * 0.5),
                    4 => ((1.0 + cos) * 0.5, -(1.0 + cos), (1.0 + cos) * 0.5),
                    5 => (1.0, -2.0 * cos, 1.0),
                    _ => (alpha, 0.0, -alpha),
                };
                Coeffs::normalized(b0, b1, b2, 1.0 + alpha, -2.0 * cos, 1.0 - alpha)
            }
        }
    }
    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        if self.mix_target <= 1e-4 && self.mix <= 1e-4 {
            out_l.copy_from_slice(in_l);
            out_r.copy_from_slice(in_r);
            return;
        }
        let in_peak = in_l
            .iter()
            .chain(in_r)
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        if in_peak > SILENCE || in_peak.is_nan() {
            self.quiet = 0;
        } else if self.quiet as f32 > self.sample_rate * 0.1 {
            // Two zero crossings of the lowest band have passed without output.
            out_l.fill(0.0);
            out_r.fill(0.0);
            self.state = [[[State::default(); MAX_STAGES]; BAND_COUNT]; 2];
            self.settle(f32::INFINITY);
            return;
        }
        if self.settle(1.0) {
            self.process_settled([in_l, in_r], [&mut *out_l, &mut *out_r]);
        } else {
            self.process_gliding([in_l, in_r], [&mut *out_l, &mut *out_r]);
        }
        let out_peak = out_l
            .iter()
            .chain(out_r.iter())
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        if in_peak <= SILENCE && out_peak <= SILENCE {
            self.quiet = self.quiet.saturating_add(in_l.len());
        } else {
            self.quiet = 0;
        }
    }

    /// Land on the targets once every control is within `scale` inaudible steps.
    fn settle(&mut self, scale: f32) -> bool {
        let mut settled = (self.output_db - self.output_target).abs() <= 1e-3 * scale
            && (self.mix - self.mix_target).abs() <= 1e-4 * scale;
        if settled {
            for band in 0..BAND_COUNT {
                let c = self.current[band];
                let t = self.target[band];
                if c.enabled != t.enabled
                    || c.kind != t.kind
                    || c.placement != t.placement
                    || c.slope != t.slope
                    || (c.freq - t.freq).abs() > t.freq * 1e-4 * scale
                    || (c.gain - t.gain).abs() > 1e-3 * scale
                    || (c.q - t.q).abs() > 1e-3 * scale
                {
                    settled = false;
                    break;
                }
            }
        }
        if !settled && scale.is_finite() {
            return false;
        }
        for band in 0..BAND_COUNT {
            let target = self.target[band];
            let cached = self.cached[band];
            if self.current[band].placement != target.placement {
                for s in 0..MAX_STAGES {
                    self.state[0][band][s] = State::default();
                    self.state[1][band][s] = State::default();
                }
            }
            if [cached.freq, cached.gain, cached.q] != [target.freq, target.gain, target.q]
                || cached.kind != target.kind
                || cached.slope != target.slope
            {
                self.update_band_coeffs(band, target);
                self.cached[band] = target;
            }
        }
        self.current = self.target;
        self.output_db = self.output_target;
        self.mix = self.mix_target;
        true
    }

    /// No control is moving: run whole blocks through the enabled bands only.
    /// Consecutive single-stage stereo bands execute 2 bands x 2 stereo channels
    /// simultaneously in a 4-lane `Simd4` pipelined cascade (`[L_b0, R_b0, L_b1, R_b1]`),
    /// matching scalar `State::process` to machine precision.
    fn process_settled(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len();
        out_l.copy_from_slice(in_l);
        out_r.copy_from_slice(in_r);

        let mut active = [0usize; BAND_COUNT];
        let mut active_count = 0usize;
        // Indexed loop required by manifold-blood AST subset (no iterator/enumerate lowering).
        #[allow(clippy::needless_range_loop)]
        for band in 0..BAND_COUNT {
            if self.current[band].enabled {
                active[active_count] = band;
                active_count += 1;
            }
        }

        let mut idx = 0usize;
        while idx < active_count {
            let b0 = active[idx];
            let can_pair = idx + 1 < active_count
                && frames >= 2
                && self.current[b0].placement == 0
                && self.stage_count[b0] == 1
                && self.current[active[idx + 1]].placement == 0
                && self.stage_count[active[idx + 1]] == 1;

            if can_pair {
                let b1 = active[idx + 1];
                let c0 = self.coeffs[b0][0];
                let c1 = self.coeffs[b1][0];

                // Preamble: sample 0 through band 0 only so lanes [2, 3] receive band 0's output.
                let mut prev_l = self.state[0][b0][0].process(out_l[0], c0);
                let mut prev_r = self.state[1][b0][0].process(out_r[0], c0);

                let vb0 = Simd4::load(&[c0.b0, c0.b0, c1.b0, c1.b0]);
                let vb1 = Simd4::load(&[c0.b1, c0.b1, c1.b1, c1.b1]);
                let vb2 = Simd4::load(&[c0.b2, c0.b2, c1.b2, c1.b2]);
                let va1 = Simd4::load(&[c0.a1, c0.a1, c1.a1, c1.a1]);
                let va2 = Simd4::load(&[c0.a2, c0.a2, c1.a2, c1.a2]);

                let mut x1 = Simd4::load(&[
                    self.state[0][b0][0].x1,
                    self.state[1][b0][0].x1,
                    self.state[0][b1][0].x1,
                    self.state[1][b1][0].x1,
                ]);
                let mut x2 = Simd4::load(&[
                    self.state[0][b0][0].x2,
                    self.state[1][b0][0].x2,
                    self.state[0][b1][0].x2,
                    self.state[1][b1][0].x2,
                ]);
                let mut y1 = Simd4::load(&[
                    self.state[0][b0][0].y1,
                    self.state[1][b0][0].y1,
                    self.state[0][b1][0].y1,
                    self.state[1][b1][0].y1,
                ]);
                let mut y2 = Simd4::load(&[
                    self.state[0][b0][0].y2,
                    self.state[1][b0][0].y2,
                    self.state[0][b1][0].y2,
                    self.state[1][b1][0].y2,
                ]);

                for i in 1..frames {
                    let x = Simd4::new(out_l[i], out_r[i], prev_l, prev_r);
                    let y = vb0 * x + vb1 * x1 + vb2 * x2 - va1 * y1 - va2 * y2;
                    x2 = x1;
                    x1 = x;
                    y2 = y1;
                    y1 = y;
                    let ya = y.to_array();
                    prev_l = ya[0];
                    prev_r = ya[1];
                    out_l[i - 1] = ya[2];
                    out_r[i - 1] = ya[3];
                }

                let x1a = x1.to_array();
                let x2a = x2.to_array();
                let y1a = y1.to_array();
                let y2a = y2.to_array();
                self.state[0][b0][0] = State {
                    x1: x1a[0],
                    x2: x2a[0],
                    y1: y1a[0],
                    y2: y2a[0],
                };
                self.state[1][b0][0] = State {
                    x1: x1a[1],
                    x2: x2a[1],
                    y1: y1a[1],
                    y2: y2a[1],
                };
                self.state[0][b1][0] = State {
                    x1: x1a[2],
                    x2: x2a[2],
                    y1: y1a[2],
                    y2: y2a[2],
                };
                self.state[1][b1][0] = State {
                    x1: x1a[3],
                    x2: x2a[3],
                    y1: y1a[3],
                    y2: y2a[3],
                };

                // Epilogue: final sample through band 1 only.
                out_l[frames - 1] = self.state[0][b1][0].process(prev_l, c1);
                out_r[frames - 1] = self.state[1][b1][0].process(prev_r, c1);
                idx += 2;
                continue;
            }

            let stages = self.stage_count[b0];
            let placement = self.current[b0].placement;
            if placement == 0 {
                for s in 0..stages {
                    let coeffs = self.coeffs[b0][s];
                    let mut st_l = self.state[0][b0][s];
                    let mut st_r = self.state[1][b0][s];
                    for i in 0..frames {
                        out_l[i] = st_l.process(out_l[i], coeffs);
                        out_r[i] = st_r.process(out_r[i], coeffs);
                    }
                    self.state[0][b0][s] = st_l;
                    self.state[1][b0][s] = st_r;
                }
            } else if placement == 1 {
                for s in 0..stages {
                    let coeffs = self.coeffs[b0][s];
                    let mut st_l = self.state[0][b0][s];
                    let mut i = 0;
                    while i < frames {
                        out_l[i] = st_l.process(out_l[i], coeffs);
                        i += 1;
                    }
                    self.state[0][b0][s] = st_l;
                }
            } else if placement == 2 {
                for s in 0..stages {
                    let coeffs = self.coeffs[b0][s];
                    let mut st_r = self.state[1][b0][s];
                    let mut i = 0;
                    while i < frames {
                        out_r[i] = st_r.process(out_r[i], coeffs);
                        i += 1;
                    }
                    self.state[1][b0][s] = st_r;
                }
            } else if placement == 3 {
                for i in 0..frames {
                    let mut m = 0.5 * (out_l[i] + out_r[i]);
                    let sd = 0.5 * (out_l[i] - out_r[i]);
                    for s in 0..stages {
                        m = self.state[0][b0][s].process(m, self.coeffs[b0][s]);
                    }
                    out_l[i] = m + sd;
                    out_r[i] = m - sd;
                }
            } else {
                for i in 0..frames {
                    let m = 0.5 * (out_l[i] + out_r[i]);
                    let mut sd = 0.5 * (out_l[i] - out_r[i]);
                    for s in 0..stages {
                        sd = self.state[1][b0][s].process(sd, self.coeffs[b0][s]);
                    }
                    out_l[i] = m + sd;
                    out_r[i] = m - sd;
                }
            }
            idx += 1;
        }

        let wet = 10.0f32.powf(self.output_db / 20.0) * self.mix;
        let dry = 1.0 - self.mix;
        let wv = Simd4::splat(wet);
        let dv = Simd4::splat(dry);
        for (inp, out) in [(in_l, &mut *out_l), (in_r, &mut *out_r)] {
            let (o_chunks, o_rem) = out.as_chunks_mut::<4>();
            let (i_chunks, i_rem) = inp.as_chunks::<4>();
            for (o, x) in o_chunks.iter_mut().zip(i_chunks.iter()) {
                wv.mul_add(Simd4::load(o), Simd4::load(x) * dv).store(o);
            }
            for (sample, &x) in o_rem.iter_mut().zip(i_rem.iter()) {
                *sample = x * dry + *sample * wet;
            }
        }
    }

    fn process_gliding(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        for i in 0..in_l.len() {
            for band in 0..BAND_COUNT {
                let t = self.target[band];
                let placement_changed = self.current[band].placement != t.placement;
                let c = &mut self.current[band];
                c.enabled = t.enabled;
                c.kind = t.kind;
                c.placement = t.placement;
                c.slope = t.slope;
                c.freq += (t.freq - c.freq) * self.smooth;
                c.gain += (t.gain - c.gain) * self.smooth;
                c.q += (t.q - c.q) * self.smooth;
                let current = *c;
                if placement_changed {
                    for s in 0..MAX_STAGES {
                        self.state[0][band][s] = State::default();
                        self.state[1][band][s] = State::default();
                    }
                }
                if !current.close_to(&self.cached[band]) {
                    self.update_band_coeffs(band, current);
                    self.cached[band] = current;
                }
            }
            self.output_db += (self.output_target - self.output_db) * self.smooth;
            self.mix += (self.mix_target - self.mix) * self.smooth;
            let gain = 10.0f32.powf(self.output_db / 20.0);
            let dry_l = in_l[i];
            let dry_r = in_r[i];
            let mut l = dry_l;
            let mut r = dry_r;
            for band in 0..BAND_COUNT {
                if self.current[band].enabled {
                    let stages = self.stage_count[band];
                    let placement = self.current[band].placement;
                    if placement == 0 {
                        for s in 0..stages {
                            let c = self.coeffs[band][s];
                            l = self.state[0][band][s].process(l, c);
                            r = self.state[1][band][s].process(r, c);
                        }
                    } else if placement == 1 {
                        for s in 0..stages {
                            l = self.state[0][band][s].process(l, self.coeffs[band][s]);
                        }
                    } else if placement == 2 {
                        for s in 0..stages {
                            r = self.state[1][band][s].process(r, self.coeffs[band][s]);
                        }
                    } else if placement == 3 {
                        let mut m = 0.5 * (l + r);
                        let sd = 0.5 * (l - r);
                        for s in 0..stages {
                            m = self.state[0][band][s].process(m, self.coeffs[band][s]);
                        }
                        l = m + sd;
                        r = m - sd;
                    } else {
                        let m = 0.5 * (l + r);
                        let mut sd = 0.5 * (l - r);
                        for s in 0..stages {
                            sd = self.state[1][band][s].process(sd, self.coeffs[band][s]);
                        }
                        l = m + sd;
                        r = m - sd;
                    }
                }
            }
            out_l[i] = dry_l * (1.0 - self.mix) + l * gain * self.mix;
            out_r[i] = dry_r * (1.0 - self.mix) + r * gain * self.mix;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_clears_filter_history_at_current_controls() {
        let mut eq = Eq8::new(48_000.0, defaults());
        assert!(eq.set_parameter(0, 1.0));
        assert!(eq.set_parameter(2, 600.0));
        assert!(eq.set_parameter(3, 9.0));
        let impulse = [1.0; 256];
        eq.process_planar([&impulse, &impulse], [&mut [0.0; 256], &mut [0.0; 256]]);
        eq.reset();
        let mut params = defaults();
        params[0] = 1.0;
        params[2] = 600.0;
        params[3] = 9.0;
        let mut fresh = Eq8::new(48_000.0, params);
        let mut reset_left = [0.0; 256];
        let mut reset_right = [0.0; 256];
        let mut fresh_left = [0.0; 256];
        let mut fresh_right = [0.0; 256];
        eq.process_planar([&impulse, &impulse], [&mut reset_left, &mut reset_right]);
        fresh.process_planar([&impulse, &impulse], [&mut fresh_left, &mut fresh_right]);
        assert_eq!(reset_left, fresh_left);
        assert_eq!(reset_right, fresh_right);
    }
    #[test]
    fn disabled_bands_pass_stereo_and_enabled_band_changes_one_frequency() {
        let mut eq = Eq8::new(48000.0, defaults());
        let mut l = [0.0; 512];
        let mut r = [0.0; 512];
        l[0] = 1.0;
        r[1] = 0.5;
        let mut ol = [0.0; 512];
        let mut or = [0.0; 512];
        eq.process_planar([&l, &r], [&mut ol, &mut or]);
        assert_eq!(ol, l);
        assert_eq!(or, r);
        eq.set_parameter(0, 1.0);
        eq.set_parameter(1, 3.0);
        eq.set_parameter(2, 2000.0);
        eq.process_planar([&l, &r], [&mut ol, &mut or]);
        assert_ne!(ol, l);
        assert_ne!(or, r);
        assert!(ol.iter().chain(or.iter()).all(|x| x.is_finite()));
    }

    #[test]
    fn response_query_tracks_enabled_low_shelf_and_mix() {
        let mut eq = Eq8::new(48_000.0, defaults());
        assert!(eq.response_db_at(100.0).unwrap().abs() < 1e-5);
        eq.set_parameter(0, 1.0);
        eq.set_parameter(2, 150.0);
        eq.set_parameter(3, 12.0);
        let zero = [0.0; 1024];
        let mut left = [0.0; 1024];
        let mut right = [0.0; 1024];
        eq.process_planar([&zero, &zero], [&mut left, &mut right]);
        assert!(eq.response_db_at(40.0).unwrap() > eq.response_db_at(8000.0).unwrap() + 5.0);
        eq.set_parameter(41, 0.0);
        for _ in 0..8 {
            eq.process_planar([&zero, &zero], [&mut left, &mut right]);
        }
        assert!(eq.response_db_at(40.0).unwrap().abs() < 0.01);
        assert_eq!(eq.response_db_at(30_000.0), None);
    }

    #[test]
    fn simd_pipelined_settled_cascade_matches_scalar_reference() {
        for enabled_bands in [1usize, 2, 3, 5, 8] {
            let mut params = defaults();
            for b in 0..enabled_bands {
                params[b * 5] = 1.0;
                params[b * 5 + 3] = if b % 2 == 0 { 6.0 } else { -5.0 };
                params[b * 5 + 4] = 1.5 + 0.3 * b as f32;
            }
            params[40] = -1.5;
            params[41] = 0.85;

            let mut eq = Eq8::new(48_000.0, params);
            let n = 515; // non-multiple of 4 to cover scalar tail too
            let in_l: Vec<f32> = (0..n).map(|i| (i as f32 * 0.17).sin() * 0.6).collect();
            let in_r: Vec<f32> = (0..n).map(|i| (i as f32 * 0.29).cos() * 0.5).collect();

            // Scalar reference computed directly from Eq8's own coefficients
            let mut ref_l = in_l.clone();
            let mut ref_r = in_r.clone();
            for stages in eq.coeffs.iter().take(enabled_bands) {
                let c = stages[0];
                let mut sl = State::default();
                let mut sr = State::default();
                for i in 0..n {
                    ref_l[i] = sl.process(ref_l[i], c);
                    ref_r[i] = sr.process(ref_r[i], c);
                }
            }
            let wet = 10.0f32.powf(-1.5 / 20.0) * 0.85;
            let dry = 1.0 - 0.85;
            for i in 0..n {
                ref_l[i] = in_l[i] * dry + ref_l[i] * wet;
                ref_r[i] = in_r[i] * dry + ref_r[i] * wet;
            }

            // Run Eq8 in two consecutive blocks to verify inter-block state continuity too
            let mut got_l = vec![0.0; n];
            let mut got_r = vec![0.0; n];
            eq.process_planar(
                [&in_l[..128], &in_r[..128]],
                [&mut got_l[..128], &mut got_r[..128]],
            );
            eq.process_planar(
                [&in_l[128..], &in_r[128..]],
                [&mut got_l[128..], &mut got_r[128..]],
            );

            let max_err = ref_l
                .iter()
                .chain(&ref_r)
                .zip(got_l.iter().chain(&got_r))
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(
                max_err < 1e-6,
                "enabled_bands={enabled_bands}: Simd4 vs scalar max_err={max_err:.2e}"
            );
        }
    }

    fn measure_sine_gain_db(eq: &mut Eq8, freq: f32, sr: f32) -> f32 {
        eq.reset();
        let total = 4096usize;
        let settle = 2048usize;
        let mut in_l = vec![0.0f32; total];
        let mut in_r = vec![0.0f32; total];
        for i in 0..total {
            let phase = 2.0 * PI * freq * i as f32 / sr;
            let sample = phase.sin();
            in_l[i] = sample;
            in_r[i] = sample;
        }
        let mut out_l = vec![0.0f32; total];
        let mut out_r = vec![0.0f32; total];
        eq.process_planar([&in_l, &in_r], [&mut out_l, &mut out_r]);
        let mut in_sq = 0.0f64;
        let mut out_sq = 0.0f64;
        for i in settle..total {
            in_sq += (in_l[i] as f64) * (in_l[i] as f64);
            out_sq += (out_l[i] as f64) * (out_l[i] as f64);
        }
        let ratio = (out_sq / in_sq.max(1e-24)).sqrt().max(1e-6);
        (20.0 * ratio.log10()) as f32
    }

    #[test]
    fn tilt_shelf_tilts_symmetrically_and_matches_response_and_identity() {
        let sr = 48_000.0;
        let mut params = defaults();
        params[20] = 1.0; // band5Enabled
        params[21] = 7.0; // TiltShelf
        params[22] = 1000.0; // pivot 1 kHz
        params[23] = 6.0; // +6 dB bright tilt
        params[24] = 1.0; // Q = 1.0 -> Butterworth shelf

        let mut eq = Eq8::new(sr, params);
        let resp_250 = eq.response_db_at(250.0).unwrap();
        let resp_1k = eq.response_db_at(1000.0).unwrap();
        let resp_4k = eq.response_db_at(4000.0).unwrap();
        assert!(resp_1k.abs() < 0.05, "pivot expected ~0 dB, got {resp_1k}");
        assert!(resp_4k > 2.0 && resp_4k < 3.5, "4 kHz boost got {resp_4k}");
        assert!(
            resp_250 < -2.0 && resp_250 > -3.5,
            "250 Hz cut got {resp_250}"
        );

        let audio_250 = measure_sine_gain_db(&mut eq, 250.0, sr);
        let audio_1k = measure_sine_gain_db(&mut eq, 1000.0, sr);
        let audio_4k = measure_sine_gain_db(&mut eq, 4000.0, sr);
        assert!(
            (audio_250 - resp_250).abs() < 0.15,
            "250 Hz audio={audio_250} resp={resp_250}"
        );
        assert!(
            (audio_1k - resp_1k).abs() < 0.15,
            "1 kHz audio={audio_1k} resp={resp_1k}"
        );
        assert!(
            (audio_4k - resp_4k).abs() < 0.15,
            "4 kHz audio={audio_4k} resp={resp_4k}"
        );

        // Negative gain tilts warm.
        eq.set_parameter(23, -6.0);
        eq.reset();
        assert!(eq.response_db_at(250.0).unwrap() > 2.0);
        assert!(eq.response_db_at(1000.0).unwrap().abs() < 0.05);
        assert!(eq.response_db_at(4000.0).unwrap() < -2.0);

        // Zero gain is exact identity.
        eq.set_parameter(23, 0.0);
        eq.reset();
        let in_l = [0.25, -0.5, 0.75, -0.125, 0.5, -0.25, 0.1, -0.9];
        let in_r = [-0.4, 0.8, -0.2, 0.6, -0.7, 0.3, -0.5, 0.1];
        let mut out_l = [0.0; 8];
        let mut out_r = [0.0; 8];
        eq.process_planar([&in_l, &in_r], [&mut out_l, &mut out_r]);
        assert_eq!(out_l, in_l);
        assert_eq!(out_r, in_r);
    }

    #[test]
    fn placement_isolates_left_right_mid_and_side() {
        let sr = 48_000.0;
        let n = 1024usize;
        let sine: Vec<f32> = (0..n)
            .map(|i| (2.0 * PI * 1000.0 * i as f32 / sr).sin() * 0.5)
            .collect();
        let neg_sine: Vec<f32> = sine.iter().map(|&x| -x).collect();

        let make_eq = |placement: f32| {
            let mut p = defaults();
            p[20] = 1.0; // band5Enabled
            p[21] = 0.0; // Bell
            p[22] = 1000.0;
            p[23] = 12.0;
            p[24] = 1.0;
            p[46] = placement; // band5Placement
            Eq8::new(sr, p)
        };

        // Left only: R untouched, L boosted.
        let mut eq_l = make_eq(1.0);
        let mut ol = vec![0.0; n];
        let mut or = vec![0.0; n];
        eq_l.process_planar([&sine, &neg_sine], [&mut ol, &mut or]);
        assert_eq!(or, neg_sine);
        assert_ne!(ol, sine);

        // Right only: L untouched, R boosted.
        let mut eq_r = make_eq(2.0);
        eq_r.process_planar([&sine, &neg_sine], [&mut ol, &mut or]);
        assert_eq!(ol, sine);
        assert_ne!(or, neg_sine);

        // Mid only: affects mono (L=R), leaves pure side (L=-R) untouched.
        let mut eq_m = make_eq(3.0);
        eq_m.process_planar([&sine, &neg_sine], [&mut ol, &mut or]);
        let max_side_err = ol
            .iter()
            .zip(&sine)
            .chain(or.iter().zip(&neg_sine))
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_side_err < 1e-6,
            "Mid placement altered pure side: {max_side_err}"
        );

        eq_m.reset();
        eq_m.process_planar([&sine, &sine], [&mut ol, &mut or]);
        let mono_peak = ol[512..].iter().map(|x| x.abs()).fold(0.0f32, f32::max);
        assert!(
            mono_peak > 1.5,
            "Mid placement failed to boost mono: {mono_peak}"
        );

        // Side only: affects pure side (L=-R), leaves mono (L=R) untouched.
        let mut eq_s = make_eq(4.0);
        eq_s.process_planar([&sine, &sine], [&mut ol, &mut or]);
        let max_mono_err = ol
            .iter()
            .zip(&sine)
            .chain(or.iter().zip(&sine))
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_mono_err < 1e-6,
            "Side placement altered mono: {max_mono_err}"
        );

        eq_s.reset();
        eq_s.process_planar([&sine, &neg_sine], [&mut ol, &mut or]);
        let side_peak = ol[512..].iter().map(|x| x.abs()).fold(0.0f32, f32::max);
        assert!(
            side_peak > 1.5,
            "Side placement failed to boost side: {side_peak}"
        );

        // Snapshot round-trips placement & slope.
        let snap = eq_s.control_snapshot();
        assert_eq!(snap[46], 4.0);
        assert_eq!(snap[54], 0.0);
    }

    #[test]
    fn slope_24_and_48_steepen_lp_and_hp_and_match_response() {
        let sr = 48_000.0;
        let q_bw = std::f32::consts::FRAC_1_SQRT_2;

        let mut lp_resp_4k = [0.0f32; 3];
        for (slope, resp_slot) in lp_resp_4k.iter_mut().enumerate() {
            let mut p = defaults();
            p[20] = 1.0; // band5Enabled
            p[21] = 3.0; // Lowpass
            p[22] = 1000.0;
            p[24] = q_bw;
            p[54] = slope as f32; // band5Slope
            let mut eq = Eq8::new(sr, p);
            let snap = eq.control_snapshot();
            assert_eq!(snap[54], slope as f32);

            // Cutoff should be near -3 dB for flat Butterworth alignment.
            let at_cutoff = eq.response_db_at(1000.0).unwrap();
            assert!(
                (at_cutoff + 3.01).abs() < 0.15,
                "LP slope={slope} cutoff expected ~-3 dB, got {at_cutoff}"
            );

            *resp_slot = eq.response_db_at(4000.0).unwrap();
            let resp_2k = eq.response_db_at(2000.0).unwrap();
            let audio_2k = measure_sine_gain_db(&mut eq, 2000.0, sr);
            assert!(
                (audio_2k - resp_2k).abs() < 0.2,
                "LP slope={slope} @ 2 kHz audio={audio_2k} resp={resp_2k}"
            );
        }
        assert!(
            lp_resp_4k[1] < lp_resp_4k[0] - 20.0,
            "LP 24 dB/oct not steeper than 12 dB/oct: {:?}",
            lp_resp_4k
        );
        assert!(
            lp_resp_4k[2] < lp_resp_4k[1] - 40.0,
            "LP 48 dB/oct not steeper than 24 dB/oct: {:?}",
            lp_resp_4k
        );

        let mut hp_resp_500 = [0.0f32; 3];
        for (slope, resp_slot) in hp_resp_500.iter_mut().enumerate() {
            let mut p = defaults();
            p[20] = 1.0; // band5Enabled
            p[21] = 4.0; // Highpass
            p[22] = 1000.0;
            p[24] = q_bw;
            p[54] = slope as f32; // band5Slope
            let mut eq = Eq8::new(sr, p);
            let resp_500 = eq.response_db_at(500.0).unwrap();
            *resp_slot = resp_500;
            let audio_500 = measure_sine_gain_db(&mut eq, 500.0, sr);
            assert!(
                (audio_500 - resp_500).abs() < 0.2,
                "HP slope={slope} @ 500 Hz audio={audio_500} resp={resp_500}"
            );
        }
        assert!(
            hp_resp_500[1] < hp_resp_500[0] - 10.0,
            "HP 24 dB/oct not steeper than 12 dB/oct: {:?}",
            hp_resp_500
        );
        assert!(
            hp_resp_500[2] < hp_resp_500[1] - 20.0,
            "HP 48 dB/oct not steeper than 24 dB/oct: {:?}",
            hp_resp_500
        );
    }
}
