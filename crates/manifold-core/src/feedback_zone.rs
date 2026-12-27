//! True single-sample feedback loop primitives (`FeedbackZone` and `UnitDelay1`).
//!
//! While the outer Manifold graph runs as a fast block-scheduled DAG (avoiding
//! per-sample dispatch overhead across dozens of nodes), `FeedbackZone` steps
//! its enclosed feedback loop sample-by-sample (`for frame in 0..frames`) with a
//! genuine 1-sample (`z^-1`) state register — unlocking exact geometric IIR
//! feedback, zero-delay-feedback (ZDF) damping, Karplus-Strong waveguides, and
//! self-oscillating resonators directly inside the graph.

use manifold_node::dsp_math::flush_denormal;
use std::f32::consts::PI;

/// Maximum fractional feedback delay in samples (supports ~20 Hz waveguides at 48 kHz).
pub const MAX_FEEDBACK_DELAY_SAMPLES: usize = 4096;

/// Single-sample (`z^-1`) stereo delay register for building sample-stepped loops.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnitDelay1 {
    prev_l: f32,
    prev_r: f32,
}

impl UnitDelay1 {
    pub const fn new() -> Self {
        Self {
            prev_l: 0.0,
            prev_r: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.prev_l = 0.0;
        self.prev_r = 0.0;
    }

    #[inline]
    pub fn read(&self) -> (f32, f32) {
        (self.prev_l, self.prev_r)
    }

    #[inline]
    pub fn write(&mut self, l: f32, r: f32) {
        self.prev_l = l;
        self.prev_r = r;
    }

    #[inline]
    pub fn step(&mut self, in_l: f32, in_r: f32) -> (f32, f32) {
        let out = (self.prev_l, self.prev_r);
        self.prev_l = in_l;
        self.prev_r = in_r;
        out
    }
}

/// Real-time-safe single-sample-capable stereo feedback zone.
///
/// Signal flow per sample `n`:
/// 1. Read delayed feedback sample `fb[n]` from fractional delay line (`delay_samples >= 1.0`,
///    with `delay_samples == 1.0` reading the exact previous sample `y[n - 1]`).
/// 2. Apply TPT 1-pole low-pass damping filter inside the feedback path (bypassed when
///    `damping_hz >= 0.49 * sample_rate`).
/// 3. Apply optional soft saturation (`tanh` when `drive > 0`) for bounded self-oscillation.
/// 4. Sum `loop_out = input[n] + fb_gain * fb_shaped`, write `loop_out` to the delay ring,
///    and output `dry * input[n] + wet * loop_out`.
pub struct FeedbackZone {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    // Parameters
    delay_samples: f32,
    feedback: f32,
    damping_hz: f32,
    drive: f32,
    mix: f32,
    invert: bool,
    // TPT 1-pole damping state (per channel)
    lp_state: [f32; 2],
    // DC blocker state inside loop to prevent runaway offset under high drive/feedback
    dc_x: [f32; 2],
    dc_y: [f32; 2],
}

impl FeedbackZone {
    pub fn new(sample_rate: f32, max_delay_samples: usize) -> Self {
        let sr = if sample_rate.is_finite() && sample_rate > 1.0 {
            sample_rate
        } else {
            48_000.0
        };
        let cap = max_delay_samples
            .clamp(2, MAX_FEEDBACK_DELAY_SAMPLES)
            .next_power_of_two()
            .max(4);
        Self {
            sample_rate: sr,
            buf_l: vec![0.0; cap],
            buf_r: vec![0.0; cap],
            write: 0,
            delay_samples: 1.0,
            feedback: 0.5,
            damping_hz: sr * 0.5, // full-band (no damping) by default
            drive: 0.0,
            mix: 1.0,
            invert: false,
            lp_state: [0.0; 2],
            dc_x: [0.0; 2],
            dc_y: [0.0; 2],
        }
    }

    pub fn max_delay_samples(&self) -> usize {
        self.buf_l.len().saturating_sub(2)
    }

    /// Zero-allocation transfer of delay ring & filter state on live graph swap.
    pub fn transfer_processing_state_from(&mut self, previous: &Self) -> bool {
        if self.sample_rate != previous.sample_rate || self.buf_l.len() != previous.buf_l.len() {
            return false;
        }
        self.buf_l.copy_from_slice(&previous.buf_l);
        self.buf_r.copy_from_slice(&previous.buf_r);
        self.write = previous.write;
        self.lp_state = previous.lp_state;
        self.dc_x = previous.dc_x;
        self.dc_y = previous.dc_y;
        true
    }

    pub fn reset(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.write = 0;
        self.lp_state = [0.0; 2];
        self.dc_x = [0.0; 2];
        self.dc_y = [0.0; 2];
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.delay_samples),
            1 => Some(self.feedback),
            2 => Some(self.damping_hz),
            3 => Some(self.drive),
            4 => Some(self.mix),
            5 => Some(if self.invert { 1.0 } else { 0.0 }),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        let max_d = self.max_delay_samples() as f32;
        match id {
            0 => self.delay_samples = value.clamp(1.0, max_d),
            1 => self.feedback = value.clamp(-0.9995, 0.9995),
            2 => self.damping_hz = value.clamp(40.0, self.sample_rate * 0.5),
            3 => self.drive = value.clamp(0.0, 1.0),
            4 => self.mix = value.clamp(0.0, 1.0),
            5 => self.invert = value >= 0.5,
            _ => return false,
        }
        true
    }

    /// Process planar stereo audio sample-by-sample with optional CV modulation
    /// on delay (in samples, overrides when > 0) and feedback (-0.9995..0.9995).
    /// Strictly zero heap allocations.
    pub fn process_stereo(
        &mut self,
        in_l: &[f32],
        in_r: &[f32],
        delay_cv: Option<&[f32]>,
        fb_cv: Option<&[f32]>,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) {
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let mask = self.buf_l.len() - 1;
        let max_d = self.max_delay_samples() as f32;
        let damp_active = self.damping_hz < self.sample_rate * 0.48;
        let g = if damp_active {
            let wd = (PI * (self.damping_hz / self.sample_rate).clamp(0.0005, 0.48)).tan();
            wd / (1.0 + wd)
        } else {
            1.0
        };
        let drive_gain = 1.0 + self.drive * 7.0;
        let drive_norm = if self.drive > 1e-4 {
            1.0 / drive_gain.tanh()
        } else {
            1.0
        };
        let dc_r = 1.0 - (2.0 * PI * 10.0 / self.sample_rate).min(0.05);
        let polarity = if self.invert { -1.0 } else { 1.0 };
        let wet = self.mix;
        let dry = 1.0 - wet;

        for i in 0..frames {
            let d = match delay_cv {
                Some(cv) if cv[i].is_finite() && cv[i] >= 1.0 => cv[i].clamp(1.0, max_d),
                _ => self.delay_samples,
            };
            let fb = match fb_cv {
                Some(cv) if cv[i].is_finite() => {
                    (self.feedback + cv[i]).clamp(-0.9995, 0.9995) * polarity
                }
                _ => self.feedback * polarity,
            };

            let d_int = d.floor() as usize;
            let frac = d - d_int as f32;
            let idx0 = self.write.wrapping_sub(d_int) & mask;
            let idx1 = idx0.wrapping_sub(1) & mask;

            let mut fb_l = self.buf_l[idx0] + (self.buf_l[idx1] - self.buf_l[idx0]) * frac;
            let mut fb_r = self.buf_r[idx0] + (self.buf_r[idx1] - self.buf_r[idx0]) * frac;

            if damp_active {
                // TPT (zero-delay-feedback) 1-pole lowpass inside the feedback loop.
                let vl = (fb_l - self.lp_state[0]) * g;
                let yl = vl + self.lp_state[0];
                self.lp_state[0] = flush_denormal(yl + vl);
                fb_l = flush_denormal(yl);

                let vr = (fb_r - self.lp_state[1]) * g;
                let yr = vr + self.lp_state[1];
                self.lp_state[1] = flush_denormal(yr + vr);
                fb_r = flush_denormal(yr);
            }

            if self.drive > 1e-4 {
                fb_l = (fb_l * drive_gain).tanh() * drive_norm;
                fb_r = (fb_r * drive_gain).tanh() * drive_norm;
                // Keep saturated self-oscillation centered at 0 DC.
                let y0 = fb_l - self.dc_x[0] + dc_r * self.dc_y[0];
                self.dc_x[0] = flush_denormal(fb_l);
                self.dc_y[0] = flush_denormal(y0);
                fb_l = flush_denormal(y0);

                let y1 = fb_r - self.dc_x[1] + dc_r * self.dc_y[1];
                self.dc_x[1] = flush_denormal(fb_r);
                self.dc_y[1] = flush_denormal(y1);
                fb_r = flush_denormal(y1);
            }

            let y_l = flush_denormal(in_l[i] + fb * fb_l);
            let y_r = flush_denormal(in_r[i] + fb * fb_r);

            self.buf_l[self.write] = y_l;
            self.buf_r[self.write] = y_r;
            self.write = (self.write + 1) & mask;

            out_l[i] = in_l[i] * dry + y_l * wet;
            out_r[i] = in_r[i] * dry + y_r * wet;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_single_sample_geometric_impulse_response() {
        let mut zone = FeedbackZone::new(48_000.0, 256);
        assert!(zone.set_parameter(0, 1.0)); // 1-sample feedback!
        assert!(zone.set_parameter(1, 0.5)); // feedback = 0.5
        assert!(zone.set_parameter(3, 0.0)); // drive = 0 (linear)
        assert!(zone.set_parameter(4, 1.0)); // 100% wet

        let mut impulse = [0.0_f32; 16];
        impulse[0] = 1.0;
        let mut out_l = [0.0_f32; 16];
        let mut out_r = [0.0_f32; 16];
        zone.process_stereo(&impulse, &impulse, None, None, &mut out_l, &mut out_r);

        // Exact y[n] = 0.5^n at sample 0, 1, 2, 3, ... (impossible with 1-block feedback).
        for (n, &sample) in out_l.iter().enumerate() {
            let expected = 0.5_f32.powi(n as i32);
            assert!(
                (sample - expected).abs() < 1e-6,
                "sample {n}: expected {expected}, got {sample}"
            );
        }
    }

    #[test]
    fn karplus_strong_waveguide_produces_accurate_220hz_pitch() {
        let sr = 48_000.0_f32;
        let target_hz = 220.0_f32;
        let period = sr / target_hz; // 218.1818 samples
        let mut zone = FeedbackZone::new(sr, 2048);
        assert!(zone.set_parameter(0, period));
        assert!(zone.set_parameter(1, 0.996));
        assert!(zone.set_parameter(2, 6000.0)); // natural string damping
        assert!(zone.set_parameter(3, 0.0));
        assert!(zone.set_parameter(4, 1.0));

        // Deterministic short pluck burst (220 samples of pseudo-noise).
        let total = 8192;
        let mut input = vec![0.0_f32; total];
        let mut state: u32 = 0x1234_5678;
        for sample in input.iter_mut().take(220) {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            *sample = ((state >> 9) as f32 / ((1u32 << 23) as f32)) * 2.0 - 1.0;
        }
        let mut out_l = vec![0.0_f32; total];
        let mut out_r = vec![0.0_f32; total];
        zone.process_stereo(&input, &input, None, None, &mut out_l, &mut out_r);

        // Measure pitch via autocorrelation in the sustained tail (samples 2048..6144).
        let tail = &out_l[2048..6144];
        let mut best_lag = 0usize;
        let mut best_corr = f32::NEG_INFINITY;
        for lag in 150..300 {
            let corr: f32 = tail[..2048]
                .iter()
                .zip(&tail[lag..lag + 2048])
                .map(|(a, b)| a * b)
                .sum();
            if corr > best_corr {
                best_corr = corr;
                best_lag = lag;
            }
        }
        let measured_hz = sr / best_lag as f32;
        assert!(
            (measured_hz - target_hz).abs() < 3.0,
            "expected ~{target_hz} Hz Karplus-Strong pitch, measured {measured_hz:.2} Hz (lag={best_lag})"
        );
    }

    #[test]
    fn high_drive_feedback_stays_bounded_and_finite() {
        let mut zone = FeedbackZone::new(48_000.0, 256);
        assert!(zone.set_parameter(0, 1.0));
        assert!(zone.set_parameter(1, 0.999));
        assert!(zone.set_parameter(3, 0.9));
        let input = vec![0.5_f32; 4096];
        let mut out_l = vec![0.0_f32; 4096];
        let mut out_r = vec![0.0_f32; 4096];
        zone.process_stereo(&input, &input, None, None, &mut out_l, &mut out_r);
        assert!(out_l.iter().all(|s| s.is_finite() && s.abs() < 4.0));
    }
}
