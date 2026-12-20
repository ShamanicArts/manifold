//! Eight-band stereo EQ port of the legacy EQ8Node scalar path.

use std::f32::consts::PI;

pub const BAND_COUNT: usize = 8;
pub const PARAM_COUNT: usize = BAND_COUNT * 5 + 2;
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
}
impl Band {
    fn new(index: usize) -> Self {
        Self {
            enabled: false,
            kind: TYPES[index],
            freq: FREQUENCIES[index],
            gain: 0.0,
            q: 1.0,
        }
    }
    fn close_to(&self, other: &Self) -> bool {
        self.enabled == other.enabled
            && self.kind == other.kind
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
    coeffs: [Coeffs; BAND_COUNT],
    state: [[State; BAND_COUNT]; 2],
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
        self.state = previous.state;
        self.output_db = previous.output_db;
        self.mix = previous.mix;
        true
    }

    /// Authored controls, including disabled bands. Read on the audio thread
    /// when producing a coherent Main session header.
    pub fn control_snapshot(&self) -> [f32; PARAM_COUNT] {
        let mut controls = [0.0; PARAM_COUNT];
        for (index, band) in self.target.iter().enumerate() {
            let offset = index * 5;
            controls[offset] = f32::from(band.enabled);
            controls[offset + 1] = band.kind as f32;
            controls[offset + 2] = band.freq;
            controls[offset + 3] = band.gain;
            controls[offset + 4] = band.q;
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
            coeffs: [Coeffs::IDENTITY; BAND_COUNT],
            state: [[State::default(); BAND_COUNT]; 2],
            output_target: 0.0,
            output_db: 0.0,
            mix_target: 1.0,
            mix: 1.0,
            quiet: 0,
        };
        for (id, value) in params.into_iter().enumerate() {
            eq.set_parameter(id as u32, value);
        }
        eq.current = eq.target;
        eq.output_db = eq.output_target;
        eq.mix = eq.mix_target;
        eq.cached = std::array::from_fn(Band::new);
        for band in 0..BAND_COUNT {
            eq.coeffs[band] = eq.coefficients(eq.current[band]);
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
                    1 => band.kind = value.round().clamp(0.0, 6.0) as u8,
                    2 => band.freq = value.clamp(20.0, 20000.0),
                    3 => band.gain = value.clamp(-24.0, 24.0),
                    _ => band.q = value.clamp(0.1, 24.0),
                }
            }
            40 => self.output_target = value.clamp(-24.0, 24.0),
            41 => self.mix_target = value.clamp(0.0, 1.0),
            _ => return false,
        }
        true
    }

    pub fn reset(&mut self) {
        self.current = self.target;
        self.cached = self.target;
        for band in 0..BAND_COUNT {
            self.coeffs[band] = self.coefficients(self.target[band]);
        }
        self.state = [[State::default(); BAND_COUNT]; 2];
        self.quiet = 0;
        self.output_db = self.output_target;
        self.mix = self.mix_target;
    }

    /// Current effective stereo response; coefficients are shared by both channels.
    pub fn response_db_at(&self, frequency: f32) -> Option<f32> {
        if !frequency.is_finite() || frequency <= 0.0 || frequency >= self.sample_rate * 0.5 {
            return None;
        }
        let angle = 2.0 * std::f64::consts::PI * frequency as f64 / self.sample_rate as f64;
        let (cos1, sin1) = (angle.cos(), angle.sin());
        let (cos2, sin2) = ((2.0 * angle).cos(), (2.0 * angle).sin());
        let (mut real, mut imag) = (1.0f64, 0.0f64);
        for band in 0..BAND_COUNT {
            if !self.current[band].enabled {
                continue;
            }
            let c = self.coeffs[band];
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
            (real, imag) = (real * br - imag * bi, real * bi + imag * br);
        }
        let gain = 10.0f64.powf(self.output_db as f64 / 20.0);
        real = (1.0 - self.mix as f64) + self.mix as f64 * gain * real;
        imag *= self.mix as f64 * gain;
        Some((20.0 * (real * real + imag * imag).sqrt().max(1e-6).log10()) as f32)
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
            self.state = [[State::default(); BAND_COUNT]; 2];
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
        let close = |a: f32, b: f32, step: f32| (a - b).abs() <= step * scale;
        let settled = self.current.iter().zip(&self.target).all(|(c, t)| {
            c.enabled == t.enabled
                && c.kind == t.kind
                && close(c.freq, t.freq, t.freq * 1e-4)
                && close(c.gain, t.gain, 1e-3)
                && close(c.q, t.q, 1e-3)
        }) && close(self.output_db, self.output_target, 1e-3)
            && close(self.mix, self.mix_target, 1e-4);
        if !settled && scale.is_finite() {
            return false;
        }
        for band in 0..BAND_COUNT {
            let target = self.target[band];
            let cached = self.cached[band];
            if [cached.freq, cached.gain, cached.q] != [target.freq, target.gain, target.q]
                || cached.kind != target.kind
            {
                self.coeffs[band] = self.coefficients(target);
                self.cached[band] = target;
            }
        }
        self.current = self.target;
        self.output_db = self.output_target;
        self.mix = self.mix_target;
        true
    }

    /// No control is moving: run whole blocks through the enabled bands only.
    fn process_settled(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let wet = 10.0f32.powf(self.output_db / 20.0) * self.mix;
        let dry = 1.0 - self.mix;
        for (channel, (input, output)) in input.into_iter().zip(output).enumerate() {
            output.copy_from_slice(input);
            for band in 0..BAND_COUNT {
                if self.current[band].enabled {
                    let coeffs = self.coeffs[band];
                    let mut state = self.state[channel][band];
                    for sample in output.iter_mut() {
                        *sample = state.process(*sample, coeffs);
                    }
                    self.state[channel][band] = state;
                }
            }
            for (sample, &input) in output.iter_mut().zip(input) {
                *sample = input * dry + *sample * wet;
            }
        }
    }

    fn process_gliding(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        for i in 0..in_l.len() {
            for band in 0..BAND_COUNT {
                let t = self.target[band];
                let c = &mut self.current[band];
                c.enabled = t.enabled;
                c.kind = t.kind;
                c.freq += (t.freq - c.freq) * self.smooth;
                c.gain += (t.gain - c.gain) * self.smooth;
                c.q += (t.q - c.q) * self.smooth;
                let current = *c;
                if !current.close_to(&self.cached[band]) {
                    self.coeffs[band] = self.coefficients(current);
                    self.cached[band] = current;
                }
            }
            self.output_db += (self.output_target - self.output_db) * self.smooth;
            self.mix += (self.mix_target - self.mix) * self.smooth;
            let gain = 10.0f32.powf(self.output_db / 20.0);
            for (channel, (dry, out)) in [(in_l[i], &mut out_l[i]), (in_r[i], &mut out_r[i])]
                .into_iter()
                .enumerate()
            {
                let mut x = dry;
                for band in 0..BAND_COUNT {
                    if self.current[band].enabled {
                        x = self.state[channel][band].process(x, self.coeffs[band]);
                    }
                }
                *out = dry * (1.0 - self.mix) + x * gain * self.mix;
            }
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
}
