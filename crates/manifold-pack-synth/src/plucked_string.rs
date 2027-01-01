//! Physical-modeling digital waveguide plucked & bowed string (`manifold/plucked-string`).
//!
//! Real-time safe (zero heap allocations in `process()`), fixed ring buffer,
//! 4-point cubic Hermite fractional delay, analytical T60 loop gain, one-pole
//! brightness damping, pick-position comb excitation, first-order allpass
//! stiffness dispersion, and optional stick-slip continuous bow excitation.
//!
//! ## Supported Frequency & Sample-Rate Domain
//! - Parameter `0 freqHz` accepts `[20.0, 8000.0] Hz`.
//! - The fixed waveguide ring holds `DELAY_SIZE = 8192` samples (maximum loop
//!   delay `MAX_DELAY_SAMPLES = 8184` samples to leave cubic-Hermite guard
//!   samples), covering the full `[20.0, 8000.0] Hz` parameter range accurately
//!   at `44.1 kHz`, `48 kHz`, `88.2 kHz`, and `96 kHz` (requiring `4800`
//!   samples for `20 Hz` at `96 kHz`).
//! - At higher rates (e.g. `192 kHz`), fundamentals below
//!   `sample_rate / MAX_DELAY_SAMPLES` (`~23.46 Hz` at `192 kHz`) clamp to the
//!   maximum delay line length. Call [`PluckedString::supported_freq_range_hz`]
//!   to query the exact un-clamped fundamental frequency domain for any host
//!   sample rate.
//! - The pick-position exciter comb uses a fixed `PICK_BUF_SIZE = 512` sample
//!   buffer, clamping comb offset to `[1, 510]` samples on very low notes
//!   (affecting initial attack brightness only, never fundamental pitch).

pub const DELAY_SIZE: usize = 8192;
const DELAY_MASK: usize = DELAY_SIZE - 1;
pub const MAX_DELAY_SAMPLES: usize = DELAY_SIZE - 8;
const PICK_BUF_SIZE: usize = 512;
const PICK_BUF_MASK: usize = PICK_BUF_SIZE - 1;
const INITIAL_RNG_SEED: u64 = 0x517c_c1b7_2722_0a95;

pub const DEFAULTS: [f32; 9] = [220.0, 2.5, 0.72, 0.22, 0.12, 0.0, 0.35, 0.85, 0.0];

pub struct PluckedString {
    sample_rate: f64,
    freq_hz: f64,
    decay_sec: f64,
    brightness: f64,
    pick_position: f64,
    stiffness: f64,
    bow_pressure: f64,
    stereo_width: f64,
    level: f64,
    prev_trigger_param: f32,
    prev_gate_in: f32,

    delay: Box<[f32; DELAY_SIZE]>,
    write_pos: usize,
    pick_buf: [f32; PICK_BUF_SIZE],
    pick_write: usize,
    pick_drain_remaining: usize,

    lp_state: f64,
    ap_x1: f64,
    ap_y1: f64,
    dc_x1: f64,
    dc_y1: f64,
    burst_remaining: usize,
    burst_total: usize,
    burst_vel: f32,
    rng: u64,
    quiet_samples: usize,
}

impl PluckedString {
    pub fn new(sample_rate: f32, params: [f32; 9]) -> Self {
        let mut s = Self {
            sample_rate: (sample_rate as f64).max(8_000.0),
            freq_hz: 220.0,
            decay_sec: 2.5,
            brightness: 0.72,
            pick_position: 0.22,
            stiffness: 0.12,
            bow_pressure: 0.0,
            stereo_width: 0.35,
            level: 0.85,
            prev_trigger_param: 0.0,
            prev_gate_in: 0.0,
            delay: Box::new([0.0; DELAY_SIZE]),
            write_pos: 0,
            pick_buf: [0.0; PICK_BUF_SIZE],
            pick_write: 0,
            pick_drain_remaining: 0,
            lp_state: 0.0,
            ap_x1: 0.0,
            ap_y1: 0.0,
            dc_x1: 0.0,
            dc_y1: 0.0,
            burst_remaining: 0,
            burst_total: 1,
            burst_vel: 1.0,
            rng: INITIAL_RNG_SEED,
            quiet_samples: DELAY_SIZE,
        };
        for (id, &val) in params.iter().enumerate() {
            s.set_parameter(id as u32, val);
        }
        s
    }

    /// Exact un-clamped fundamental frequency range `(min_hz, max_hz)` supported
    /// by this waveguide at `sample_rate`, accounting for the declared
    /// `[20.0, 8000.0] Hz` parameter bounds, the `MAX_DELAY_SAMPLES` delay-line
    /// ceiling, and the `0.42 * sample_rate` upper stability ceiling.
    pub fn supported_freq_range_hz(sample_rate: f32) -> (f32, f32) {
        let sr = (sample_rate as f64).max(8_000.0);
        let min_hz = (sr / MAX_DELAY_SAMPLES as f64).clamp(20.0, 8000.0) as f32;
        let max_hz = (sr * 0.42).clamp(min_hz as f64, 8000.0) as f32;
        (min_hz, max_hz)
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.freq_hz = (value as f64).clamp(20.0, 8000.0),
            1 => self.decay_sec = (value as f64).clamp(0.05, 20.0),
            2 => self.brightness = (value as f64).clamp(0.0, 1.0),
            3 => self.pick_position = (value as f64).clamp(0.05, 0.95),
            4 => self.stiffness = (value as f64).clamp(0.0, 0.95),
            5 => self.bow_pressure = (value as f64).clamp(0.0, 1.0),
            6 => self.stereo_width = (value as f64).clamp(0.0, 1.0),
            7 => self.level = (value as f64).clamp(0.0, 2.0),
            8 => {
                if value >= 0.5 && self.prev_trigger_param < 0.5 {
                    self.pluck(1.0);
                }
                self.prev_trigger_param = if value >= 0.5 { 1.0 } else { 0.0 };
            }
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.freq_hz as f32),
            1 => Some(self.decay_sec as f32),
            2 => Some(self.brightness as f32),
            3 => Some(self.pick_position as f32),
            4 => Some(self.stiffness as f32),
            5 => Some(self.bow_pressure as f32),
            6 => Some(self.stereo_width as f32),
            7 => Some(self.level as f32),
            8 => Some(self.prev_trigger_param),
            _ => None,
        }
    }

    /// Bounded ringing tail estimate in samples for plan-driven bounces.
    pub fn tail_samples(&self) -> u32 {
        let tail_sec = self.decay_sec.clamp(0.1, 10.0);
        (tail_sec * self.sample_rate).round() as u32
    }

    pub fn reset(&mut self) {
        self.delay.fill(0.0);
        self.pick_buf.fill(0.0);
        self.write_pos = 0;
        self.pick_write = 0;
        self.pick_drain_remaining = 0;
        self.lp_state = 0.0;
        self.ap_x1 = 0.0;
        self.ap_y1 = 0.0;
        self.dc_x1 = 0.0;
        self.dc_y1 = 0.0;
        self.burst_remaining = 0;
        self.burst_total = 1;
        self.burst_vel = 1.0;
        self.rng = INITIAL_RNG_SEED;
        self.prev_gate_in = 0.0;
        self.prev_trigger_param = 0.0;
        self.quiet_samples = DELAY_SIZE;
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if (self.sample_rate - previous.sample_rate).abs() > 1.0 {
            return false;
        }
        self.delay.copy_from_slice(&previous.delay[..]);
        self.pick_buf = previous.pick_buf;
        self.write_pos = previous.write_pos;
        self.pick_write = previous.pick_write;
        self.pick_drain_remaining = previous.pick_drain_remaining;
        self.lp_state = previous.lp_state;
        self.ap_x1 = previous.ap_x1;
        self.ap_y1 = previous.ap_y1;
        self.dc_x1 = previous.dc_x1;
        self.dc_y1 = previous.dc_y1;
        self.burst_remaining = previous.burst_remaining;
        self.burst_total = previous.burst_total;
        self.burst_vel = previous.burst_vel;
        self.rng = previous.rng;
        self.prev_trigger_param = previous.prev_trigger_param;
        self.prev_gate_in = previous.prev_gate_in;
        self.quiet_samples = previous.quiet_samples;
        true
    }

    #[inline]
    pub fn pluck(&mut self, velocity: f32) {
        let period = (self.sample_rate / self.freq_hz).clamp(4.0, (DELAY_SIZE - 8) as f64);
        // Exciter burst lasts ~1 string period (capped for clean attacks)
        let len = (period.round() as usize).clamp(16, 384);
        self.burst_total = len;
        self.burst_remaining = len;
        self.burst_vel = velocity.clamp(0.05, 1.5);
        self.quiet_samples = 0;
    }

    #[inline]
    fn next_noise(&mut self) -> f32 {
        self.rng = self
            .rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let bits = ((self.rng >> 40) as u32) as f32 / (1u32 << 24) as f32;
        bits * 2.0 - 1.0
    }

    #[inline]
    fn read_cubic(&self, delay_samples: f64) -> f64 {
        let clamped = delay_samples.clamp(2.0, (DELAY_SIZE - 4) as f64);
        let int_delay = clamped.floor() as usize;
        let frac = clamped - int_delay as f64;
        let i0 = (self.write_pos + DELAY_SIZE - int_delay + 1) & DELAY_MASK;
        let i1 = (self.write_pos + DELAY_SIZE - int_delay) & DELAY_MASK;
        let i2 = (self.write_pos + DELAY_SIZE - int_delay - 1) & DELAY_MASK;
        let i3 = (self.write_pos + DELAY_SIZE - int_delay - 2) & DELAY_MASK;

        let y0 = self.delay[i0] as f64;
        let y1 = self.delay[i1] as f64;
        let y2 = self.delay[i2] as f64;
        let y3 = self.delay[i3] as f64;

        let c0 = y1;
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        ((c3 * frac + c2) * frac + c1) * frac + c0
    }

    /// Process `frames = output[0].len().min(output[1].len())` stereo samples.
    ///
    /// Optional `exciter` and `gate` slices normally match `frames`; if an
    /// optional input slice is shorter (including empty), missing trailing
    /// samples are treated deterministically as `0.0` so all `frames` output
    /// samples are always overwritten cleanly with no stale samples or panics.
    pub fn process_planar(
        &mut self,
        exciter: Option<[&[f32]; 2]>,
        gate: Option<&[f32]>,
        output: [&mut [f32]; 2],
    ) {
        let [out_l, out_r] = output;
        let frames = out_l.len().min(out_r.len());

        // Fast idle skip when no pluck, bow, exciter, or rising gate is present and
        // the waveguide has decayed silent for a full ring length.
        let gate_active = gate.is_some_and(|g| g.iter().take(frames).any(|&v| v > 0.5));
        let exciter_active = exciter.is_some_and(|[el, er]| {
            el.iter()
                .take(frames)
                .chain(er.iter().take(frames))
                .any(|&v| v.abs() > 1e-7)
        });
        if self.burst_remaining == 0
            && self.pick_drain_remaining == 0
            && self.bow_pressure <= 0.001
            && !gate_active
            && !exciter_active
            && self.quiet_samples >= DELAY_SIZE
        {
            if let Some(g) = gate
                && frames > 0
            {
                self.prev_gate_in = g.get(frames - 1).copied().unwrap_or(0.0);
            }
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            return;
        }

        let f0 = self.freq_hz.clamp(20.0, self.sample_rate * 0.42);
        let raw_period = self.sample_rate / f0;
        let w0 = std::f64::consts::TAU * f0 / self.sample_rate;

        // Analytical T60 feedback gain per round-trip at f0: g_f0^(f0 * T60) = 10^-3.
        let cycles_for_t60 = (f0 * self.decay_sec).max(1.0);
        let target_g_f0 = 10f64.powf(-3.0 / cycles_for_t60).clamp(0.5, 0.9997);

        // Frequency-compensated 1-pole loop lowpass (Karjalainen, Valimaki & Tolonen 1998):
        // guarantee |H_lp(w0)| >= sqrt(target_g_f0) so high notes (G6..C7) honor `decaySec`
        // while keeping the loop strictly passive (<= 1.0 at DC) and damping upper harmonics.
        let base_lp_a = 0.12 + 0.85 * self.brightness * self.brightness;
        let r_min = target_g_f0.sqrt();
        let c_w = 2.0 * (1.0 - w0.cos()).max(0.0);
        let q_r = (r_min * r_min) / (1.0 - r_min * r_min).max(1e-9);
        let qc = q_r * c_w;
        let a_min = if qc > 1e-12 {
            (0.5 * (-qc + (qc * qc + 4.0 * qc).sqrt())).clamp(0.05, 0.999)
        } else {
            0.05
        };
        let lp_a = base_lp_a.max(a_min).clamp(0.05, 0.999);
        let lp_b = 1.0 - lp_a;
        let lp_mag_f0 = (lp_a
            / (1.0 + lp_b * lp_b - 2.0 * lp_b * w0.cos())
                .max(1e-12)
                .sqrt())
        .clamp(0.01, 1.0);
        let loop_gain = (target_g_f0 / lp_mag_f0).clamp(0.5, 0.9997);

        // Exact phase delay of 1-pole LP and 1st-order stiffness allpass at f0.
        let lp_delay = if w0 > 1e-5 {
            ((lp_b * w0.sin()).atan2(1.0 - lp_b * w0.cos()) / w0).clamp(0.0, 6.0)
        } else {
            (lp_b / lp_a).clamp(0.0, 6.0)
        };
        let ap_c = (self.stiffness * 0.72).clamp(0.0, 0.72);
        let ap_delay = if w0 > 1e-5 {
            let phase_num = (-w0.sin()).atan2(ap_c + w0.cos());
            let phase_den = (-ap_c * w0.sin()).atan2(1.0 + ap_c * w0.cos());
            let mut dp = phase_den - phase_num;
            if dp < 0.0 {
                dp += std::f64::consts::TAU;
            }
            (dp / w0).clamp(0.0, 2.0)
        } else {
            (1.0 - ap_c) / (1.0 + ap_c)
        };

        let loop_delay = (raw_period - lp_delay - ap_delay).clamp(2.0, (DELAY_SIZE - 8) as f64);

        let pick_offset =
            ((raw_period * self.pick_position).round() as usize).clamp(1, PICK_BUF_SIZE - 2);
        let stereo_tap = (loop_delay * (0.18 + 0.3 * self.stereo_width)).clamp(2.0, loop_delay);

        for i in 0..frames {
            if let Some(g_buf) = gate {
                let g = g_buf.get(i).copied().unwrap_or(0.0);
                if g > 0.5 && self.prev_gate_in <= 0.5 {
                    self.pluck(g.clamp(0.25, 1.0));
                }
                self.prev_gate_in = g;
            }

            // Internal pluck burst shaped by Hann envelope + pick-position comb notch.
            // Continuously shift zeros through the comb history after the burst ends so
            // stale loud pluck history never colours a later quiet pluck after silence.
            let mut excite = 0.0f64;
            if self.burst_remaining > 0 {
                let pos = (self.burst_total - self.burst_remaining) as f64
                    / self.burst_total.max(1) as f64;
                let win = 0.5 - 0.5 * (std::f64::consts::TAU * pos).cos();
                let raw_noise = self.next_noise() as f64 * win * self.burst_vel as f64 * 1.35;
                self.pick_buf[self.pick_write] = raw_noise as f32;
                let delayed_pick = self.pick_buf
                    [(self.pick_write + PICK_BUF_SIZE - pick_offset) & PICK_BUF_MASK]
                    as f64;
                self.pick_write = (self.pick_write + 1) & PICK_BUF_MASK;
                excite += raw_noise - 0.85 * delayed_pick;
                self.burst_remaining -= 1;
                self.pick_drain_remaining = PICK_BUF_SIZE;
            } else if self.pick_drain_remaining > 0 {
                self.pick_buf[self.pick_write] = 0.0;
                self.pick_write = (self.pick_write + 1) & PICK_BUF_MASK;
                self.pick_drain_remaining -= 1;
            }
            if let Some([el, er]) = exciter {
                let l_in = el.get(i).copied().unwrap_or(0.0) as f64;
                let r_in = er.get(i).copied().unwrap_or(0.0) as f64;
                excite += 0.5 * (l_in + r_in);
            }

            // Read delayed waveguide sample
            let delayed = self.read_cubic(loop_delay);

            // Continuous stick-slip bow friction excitation: AC-coupled negative-resistance
            // energy injection + rosin micro-noise drives singing Helmholtz self-oscillation.
            if self.bow_pressure > 0.001 {
                let ac = delayed - self.dc_y1;
                let rosin = self.next_noise() as f64 * 0.018 * self.bow_pressure;
                let bow_gain = 1.0 + 0.55 * self.bow_pressure;
                let driven = (ac * bow_gain + rosin).tanh();
                excite += (driven - ac) * (0.45 + 0.55 * self.bow_pressure);
            }

            // One-pole lowpass damping
            self.lp_state += lp_a * (delayed - self.lp_state);
            if self.lp_state.abs() < 1e-24 {
                self.lp_state = 0.0;
            }
            let damped = self.lp_state;

            // First-order allpass stiffness dispersion (retained unconditionally at ap_c == 0
            // where it becomes an exact 1-sample unit delay matching `ap_delay`, preventing
            // any pitch step or state discontinuity when stiffness crosses zero).
            let y = ap_c * damped + self.ap_x1 - ap_c * self.ap_y1;
            self.ap_x1 = damped;
            self.ap_y1 = if y.abs() < 1e-24 { 0.0 } else { y };
            let dispersed = self.ap_y1;

            // Soft-bounded loop write (slow DC tracker `dc_y1` keeps bow AC-centered without loop loss)
            let fb = (dispersed * loop_gain + excite).tanh();
            self.dc_y1 += 0.0008 * (fb - self.dc_y1);
            if self.dc_y1.abs() < 1e-24 {
                self.dc_y1 = 0.0;
            }
            self.delay[self.write_pos] = fb as f32;

            // Stereo dual-pickup tap + output DC removal
            let tap_r = if self.stereo_width > 0.01 {
                let secondary = self.read_cubic(stereo_tap);
                fb * (1.0 - 0.5 * self.stereo_width) + secondary * (0.5 * self.stereo_width)
            } else {
                fb
            };

            let out_ac_l = fb - self.dc_y1;
            let out_ac_r = tap_r - self.dc_y1;
            let l = (out_ac_l * self.level) as f32;
            let r = (out_ac_r * self.level) as f32;
            out_l[i] = l;
            out_r[i] = r;

            self.write_pos = (self.write_pos + 1) & DELAY_MASK;

            // Track internal pre-level waveguide activity per sample so output mute (`level == 0`)
            // preserves ringing tails and idle entry is bit-identical across arbitrary block sizes.
            let waveguide_peak = fb.abs().max(out_ac_l.abs()).max(out_ac_r.abs());
            if self.burst_remaining == 0 && self.bow_pressure <= 0.001 && waveguide_peak <= 1e-7 {
                self.quiet_samples = self.quiet_samples.saturating_add(1);
                if self.quiet_samples == DELAY_SIZE {
                    self.delay.fill(0.0);
                    self.pick_buf.fill(0.0);
                    self.pick_write = 0;
                    self.pick_drain_remaining = 0;
                    self.lp_state = 0.0;
                    self.ap_x1 = 0.0;
                    self.ap_y1 = 0.0;
                    self.dc_x1 = 0.0;
                    self.dc_y1 = 0.0;
                }
            } else {
                self.quiet_samples = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dft_mag(samples: &[f32], freq_hz: f64, sr: f64) -> f64 {
        let n = samples.len();
        if n == 0 {
            return 0.0;
        }
        // Hann-windowed single-bin DFT using phasor recurrences (no trig calls
        // in the inner loop; mathematically equivalent to direct evaluation).
        let w_step = std::f64::consts::TAU / n as f64;
        let (w_sin, w_cos) = w_step.sin_cos();
        let mut wc = 1.0_f64;
        let mut ws = 0.0_f64;

        let a_step = std::f64::consts::TAU * freq_hz / sr;
        let (a_sin, a_cos) = a_step.sin_cos();
        let mut ac = 1.0_f64;
        let mut as_ = 0.0_f64;

        let mut re = 0.0_f64;
        let mut im = 0.0_f64;
        for &s in samples {
            let x = s as f64 * (0.5 * (1.0 - wc));
            re += x * ac;
            im -= x * as_;
            let next_wc = wc * w_cos - ws * w_sin;
            ws = ws * w_cos + wc * w_sin;
            wc = next_wc;
            let next_ac = ac * a_cos - as_ * a_sin;
            as_ = as_ * a_cos + ac * a_sin;
            ac = next_ac;
        }
        (re * re + im * im).sqrt()
    }

    #[test]
    fn plucked_string_resonates_accurately_at_440hz_and_decays_smoothly() {
        let sr = 48_000.0;
        let mut s = PluckedString::new(sr, DEFAULTS);
        assert!(s.set_parameter(0, 440.0));
        assert!(s.set_parameter(1, 1.5));
        assert!(s.set_parameter(2, 0.8));
        assert!(s.set_parameter(4, 0.0)); // pure harmonic tuning check
        s.pluck(1.0);

        let n = 16_384;
        let mut l = vec![0.0f32; n];
        let mut r = vec![0.0f32; n];
        s.process_planar(None, None, [&mut l, &mut r]);

        assert!(l.iter().all(|v| v.is_finite()));
        let steady = &l[2048..10240];
        let mag_440 = dft_mag(steady, 440.0, sr as f64);
        let mag_off = dft_mag(steady, 370.0, sr as f64);
        assert!(
            mag_440 > 20.0 && mag_440 > mag_off * 12.0,
            "expected strong 440 Hz peak (got {mag_440} vs off-bin {mag_off})"
        );
        // Energy should decay cleanly over time
        let early_rms: f32 = l[1000..3000].iter().map(|v| v * v).sum();
        let late_rms: f32 = l[13000..15000].iter().map(|v| v * v).sum();
        assert!(early_rms > late_rms * 1.2, "expected natural string decay");
    }

    #[test]
    fn bow_pressure_sustains_oscillation_without_pluck() {
        let sr = 48_000.0;
        let mut s = PluckedString::new(sr, DEFAULTS);
        assert!(s.set_parameter(0, 220.0));
        assert!(s.set_parameter(4, 0.0));
        assert!(s.set_parameter(5, 0.75)); // continuous bow
        let n = 24_000;
        let mut l = vec![0.0f32; n];
        let mut r = vec![0.0f32; n];
        s.process_planar(None, None, [&mut l, &mut r]);
        let tail = &l[16_000..];
        let tail_rms = (tail.iter().map(|v| v * v).sum::<f32>() / tail.len() as f32).sqrt();
        let mag_220 = dft_mag(tail, 220.0, sr as f64);
        let mag_off = dft_mag(tail, 175.0, sr as f64);
        assert!(
            tail_rms > 0.04 && mag_220 > mag_off * 8.0 && l.iter().all(|v| v.is_finite()),
            "expected sustained 220 Hz bowed string oscillation, got tail_rms={tail_rms}, mag_220={mag_220}, mag_off={mag_off}"
        );
    }

    #[test]
    fn reset_restores_rng_and_matches_fresh_instance_bit_identically() {
        let sr = 48_000.0;
        let params = [330.0, 1.8, 0.78, 0.27, 0.15, 0.0, 0.4, 0.9, 0.0];

        // Dirty a string with plucks, bowing, held trigger, and held gate, then reset.
        let mut dirty = PluckedString::new(sr, params);
        assert!(dirty.set_parameter(5, 0.6)); // bow
        assert!(dirty.set_parameter(8, 1.0)); // trigger high
        let gate_high = vec![1.0f32; 512];
        let mut tmp_l = vec![0.0f32; 512];
        let mut tmp_r = vec![0.0f32; 512];
        dirty.process_planar(None, Some(&gate_high), [&mut tmp_l, &mut tmp_r]);
        assert!(dirty.set_parameter(5, 0.0));
        dirty.reset();

        // 1. Direct pluck retrigger matches fresh instance bit-identically.
        let mut fresh = PluckedString::new(sr, params);
        dirty.pluck(0.85);
        fresh.pluck(0.85);
        let mut dl = vec![0.0f32; 2048];
        let mut dr = vec![0.0f32; 2048];
        let mut fl = vec![0.0f32; 2048];
        let mut fr = vec![0.0f32; 2048];
        dirty.process_planar(None, None, [&mut dl, &mut dr]);
        fresh.process_planar(None, None, [&mut fl, &mut fr]);
        assert_eq!(dl, fl);
        assert_eq!(dr, fr);
        assert!(dl.iter().any(|&v| v.abs() > 0.05));

        // 2. Parameter-8 trigger and rising gate after reset also match fresh bit-identically.
        dirty.reset();
        let mut fresh2 = PluckedString::new(sr, params);
        let gate_high_long = vec![1.0f32; 2048];
        assert!(dirty.set_parameter(8, 1.0));
        assert!(fresh2.set_parameter(8, 1.0));
        dirty.process_planar(None, Some(&gate_high_long), [&mut dl, &mut dr]);
        fresh2.process_planar(None, Some(&gate_high_long), [&mut fl, &mut fr]);
        assert_eq!(dl, fl);
        assert_eq!(dr, fr);
    }

    #[test]
    fn transfer_state_preserves_mid_excitation_ringing_tail_rng_edges_and_quiet_state() {
        let sr = 48_000.0;
        let params = [196.0, 2.2, 0.75, 0.25, 0.1, 0.0, 0.35, 0.85, 0.0];

        // Case A: transfer mid-excitation (while burst_remaining > 0) with gate held high.
        let mut a = PluckedString::new(sr, params);
        let gate_high = vec![1.0f32; 64];
        let gate_low = vec![0.0f32; 64];
        let mut al = vec![0.0f32; 64];
        let mut ar = vec![0.0f32; 64];
        a.process_planar(None, Some(&gate_high), [&mut al, &mut ar]);
        assert!(
            a.burst_remaining > 0,
            "expected active mid-burst excitation after 64 samples at 196 Hz"
        );

        let mut b = PluckedString::new(sr, params);
        assert!(b.transfer_state_from(&a));

        // Continue with gate STILL held high (must NOT falsely retrigger!) and then
        // let the burst finish and ring into the tail (must NOT falsely idle-skip!).
        let mut al2 = vec![0.0f32; 1024];
        let mut ar2 = vec![0.0f32; 1024];
        let mut bl2 = vec![0.0f32; 1024];
        let mut br2 = vec![0.0f32; 1024];
        let held_gate = vec![1.0f32; 1024];
        a.process_planar(None, Some(&held_gate), [&mut al2, &mut ar2]);
        b.process_planar(None, Some(&held_gate), [&mut bl2, &mut br2]);
        assert_eq!(al2, bl2);
        assert_eq!(ar2, br2);

        // Case B: transfer during ringing tail AFTER burst_remaining == 0 with no gate/exciter!
        // Previously, fresh `quiet_samples = DELAY_SIZE` caused the transferred instance to
        // immediately silence the ringing tail.
        assert_eq!(a.burst_remaining, 0);
        let mut c = PluckedString::new(sr, params);
        assert!(c.transfer_state_from(&a));
        let mut tail_a_l = vec![0.0f32; 1024];
        let mut tail_a_r = vec![0.0f32; 1024];
        let mut tail_c_l = vec![0.0f32; 1024];
        let mut tail_c_r = vec![0.0f32; 1024];
        a.process_planar(None, None, [&mut tail_a_l, &mut tail_a_r]);
        c.process_planar(None, None, [&mut tail_c_l, &mut tail_c_r]);
        assert_eq!(tail_a_l, tail_c_l);
        assert_eq!(tail_a_r, tail_c_r);
        assert!(
            tail_c_l.iter().any(|&v| v.abs() > 0.01),
            "transferred ringing tail must not be silenced by default quiet_samples"
        );

        // Case C: drop gate & retrigger via gate AND trigger param -> RNG and edge state match.
        let mut d = PluckedString::new(sr, params);
        assert!(d.set_parameter(8, 1.0));
        d.process_planar(None, Some(&gate_low), [&mut al, &mut ar]);
        let mut e = PluckedString::new(sr, params);
        assert!(e.transfer_state_from(&d));
        // Repeating trigger=1.0 after transfer must NOT double-pluck.
        assert!(d.set_parameter(8, 1.0));
        assert!(e.set_parameter(8, 1.0));
        d.process_planar(None, Some(&gate_low), [&mut al, &mut ar]);
        let mut el = vec![0.0f32; 64];
        let mut er = vec![0.0f32; 64];
        e.process_planar(None, Some(&gate_low), [&mut el, &mut er]);
        assert_eq!(al, el);
        assert_eq!(ar, er);

        // Now drop trigger to 0.0 and re-raise to 1.0 -> bit-identical retrigger (same RNG).
        assert!(d.set_parameter(8, 0.0));
        assert!(e.set_parameter(8, 0.0));
        assert!(d.set_parameter(8, 1.0));
        assert!(e.set_parameter(8, 1.0));
        d.process_planar(None, None, [&mut al2, &mut ar2]);
        e.process_planar(None, None, [&mut bl2, &mut br2]);
        assert_eq!(al2, bl2);
        assert_eq!(ar2, br2);
    }

    #[test]
    fn low_note_tuning_envelope_accurate_at_48khz_and_96khz_within_documented_domain() {
        assert_eq!(
            PluckedString::supported_freq_range_hz(48_000.0),
            (20.0, 8000.0)
        );
        assert_eq!(
            PluckedString::supported_freq_range_hz(96_000.0),
            (20.0, 8000.0)
        );
        let (min_192, max_192) = PluckedString::supported_freq_range_hz(192_000.0);
        assert!((min_192 - (192_000.0 / MAX_DELAY_SAMPLES as f32)).abs() < 0.05);
        assert_eq!(max_192, 8000.0);

        // Verify actual plucked fundamental accuracy at 20.0 Hz, 27.5 Hz (A0), and 41.2 Hz (E1)
        // at BOTH 48 kHz and 96 kHz (previously 20.0 Hz at 96 kHz clamped sharp to ~23.48 Hz).
        for sr in [48_000.0f32, 96_000.0f32] {
            for target_hz in [20.0f64, 27.5, 41.2034] {
                let mut s = PluckedString::new(sr, DEFAULTS);
                assert!(s.set_parameter(0, target_hz as f32));
                assert!(s.set_parameter(1, 4.0));
                assert!(s.set_parameter(2, 0.85));
                assert!(s.set_parameter(4, 0.0)); // pure harmonic tuning
                s.pluck(1.0);

                // Render 2.0 seconds for fine low-frequency DFT resolution (0.5 Hz).
                let total = (sr as usize) * 2;
                let mut l = vec![0.0f32; total];
                let mut r = vec![0.0f32; total];
                s.process_planar(None, None, [&mut l, &mut r]);
                assert!(l.iter().all(|v| v.is_finite()));

                // Locate the exact fundamental peak in `[target_hz * 0.85, target_hz * 1.25]`
                // and verify it locks tightly onto `target_hz` (< 15 cents error) rather than
                // clamping sharp to the legacy 4096-sample floor (~23.48 Hz at 96 kHz).
                let skip = (sr as usize) / 8;
                let steady = &l[skip..];
                let f_lo = target_hz * 0.85;
                let f_hi = target_hz * 1.25;
                let steps = 160usize;
                let mut peak_hz = f_lo;
                let mut peak_mag = 0.0f64;
                for k in 0..=steps {
                    let f = f_lo + (f_hi - f_lo) * (k as f64 / steps as f64);
                    let mag = dft_mag(steady, f, sr as f64);
                    if mag > peak_mag {
                        peak_mag = mag;
                        peak_hz = f;
                    }
                }
                let cents_err = (1200.0 * (peak_hz / target_hz).log2()).abs();
                assert!(
                    peak_mag > 10.0 && cents_err < 15.0,
                    "sr={sr} target={target_hz}Hz: expected fundamental peak within 15 cents (got peak_hz={peak_hz:.3}Hz, cents_err={cents_err:.2}, peak_mag={peak_mag:.2})"
                );
                if target_hz < 22.0 {
                    let mag_old_clamp = dft_mag(steady, 23.48, sr as f64);
                    assert!(
                        peak_mag > mag_old_clamp * 6.0,
                        "sr={sr} target={target_hz}Hz must not clamp sharp to 23.48 Hz (peak={peak_mag:.2}, clamp={mag_old_clamp:.2})"
                    );
                }
            }
        }
    }

    #[test]
    fn short_and_empty_optional_inputs_overwrite_full_sentinel_output_deterministically() {
        let sr = 48_000.0;
        let sentinel = 1234.5f32;
        let n = 256usize;

        // 1. Short gate (32 samples) + short exciter (16 samples) vs zero-padded full 256-sample inputs.
        let short_gate = vec![1.0f32; 32];
        let mut padded_gate = vec![0.0f32; n];
        padded_gate[..32].fill(1.0);
        let short_exc_l = vec![0.15f32; 16];
        let short_exc_r = vec![-0.05f32; 8];
        let mut padded_exc_l = vec![0.0f32; n];
        let mut padded_exc_r = vec![0.0f32; n];
        padded_exc_l[..16].fill(0.15);
        padded_exc_r[..8].fill(-0.05);

        let mut a = PluckedString::new(sr, DEFAULTS);
        let mut b = PluckedString::new(sr, DEFAULTS);
        let mut al = vec![sentinel; n];
        let mut ar = vec![sentinel; n];
        let mut bl = vec![sentinel; n];
        let mut br = vec![sentinel; n];
        a.process_planar(
            Some([&short_exc_l, &short_exc_r]),
            Some(&short_gate),
            [&mut al, &mut ar],
        );
        b.process_planar(
            Some([&padded_exc_l, &padded_exc_r]),
            Some(&padded_gate),
            [&mut bl, &mut br],
        );
        assert_eq!(al, bl);
        assert_eq!(ar, br);
        assert!(al.iter().all(|&v| v != sentinel && v.is_finite()));
        assert!(ar.iter().all(|&v| v != sentinel && v.is_finite()));
        assert_eq!(a.prev_gate_in, 0.0);

        // 2. Zero-length gate & exciter on an idle string overwrite sentinel outputs with exact silence.
        let mut idle = PluckedString::new(sr, DEFAULTS);
        let mut il = vec![sentinel; n];
        let mut ir = vec![sentinel; n];
        idle.process_planar(Some([&[], &[]]), Some(&[]), [&mut il, &mut ir]);
        assert!(il.iter().all(|&v| v == 0.0));
        assert!(ir.iter().all(|&v| v == 0.0));
    }

    #[test]
    fn long_tail_irregular_partitions_level_zero_restore_and_post_idle_retrigger_are_bit_identical()
    {
        let sr = 48_000.0;
        let params = [220.0, 0.85, 0.72, 0.25, 0.18, 0.0, 0.45, 0.85, 0.0];
        let irregular = [1usize, 2, 3, 5, 7, 11, 13, 19, 31, 61, 127, 251, 509];

        let run_phase = |inst: &mut PluckedString,
                         total: usize,
                         gate: Option<&[f32]>,
                         partitioned: bool,
                         cursor: &mut usize|
         -> (Vec<f32>, Vec<f32>) {
            let mut l = vec![0.0f32; total];
            let mut r = vec![0.0f32; total];
            if !partitioned {
                inst.process_planar(None, gate, [&mut l, &mut r]);
            } else {
                let mut pos = 0usize;
                while pos < total {
                    let step = irregular[*cursor % irregular.len()].min(total - pos);
                    *cursor += 1;
                    let g_slice = gate.map(|g| &g[pos..pos + step]);
                    inst.process_planar(
                        None,
                        g_slice,
                        [&mut l[pos..pos + step], &mut r[pos..pos + step]],
                    );
                    pos += step;
                }
            }
            (l, r)
        };

        let mut single = PluckedString::new(sr, params);
        let mut parted = PluckedString::new(sr, params);
        let mut cur = 0usize;

        // Phase 1: Initial pluck and active ring.
        single.pluck(1.0);
        parted.pluck(1.0);
        let (sl1, sr1) = run_phase(&mut single, 8_192, None, false, &mut cur);
        let (pl1, pr1) = run_phase(&mut parted, 8_192, None, true, &mut cur);
        assert_eq!(
            sl1.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            pl1.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
        assert_eq!(
            sr1.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            pr1.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );

        // Phase 2: Mute output (`level = 0.0`) for > 2 * DELAY_SIZE samples.
        // Output must be exact silence while the internal waveguide keeps ringing.
        assert!(single.set_parameter(7, 0.0));
        assert!(parted.set_parameter(7, 0.0));
        let mute_len = DELAY_SIZE * 2 + 137;
        let (sl2, sr2) = run_phase(&mut single, mute_len, None, false, &mut cur);
        let (pl2, pr2) = run_phase(&mut parted, mute_len, None, true, &mut cur);
        assert!(sl2.iter().chain(&sr2).all(|&v| v == 0.0));
        assert!(pl2.iter().chain(&pr2).all(|&v| v == 0.0));
        assert!(
            single.quiet_samples < DELAY_SIZE && parted.quiet_samples < DELAY_SIZE,
            "level=0 must not prematurely wipe a ringing waveguide"
        );

        // Phase 3: Restore output (`level = 0.85`); ringing tail must reappear identically.
        assert!(single.set_parameter(7, 0.85));
        assert!(parted.set_parameter(7, 0.85));
        let (sl3, sr3) = run_phase(&mut single, 8_192, None, false, &mut cur);
        let (pl3, pr3) = run_phase(&mut parted, 8_192, None, true, &mut cur);
        let restored_peak = sl3
            .iter()
            .chain(&sr3)
            .fold(0.0f32, |acc, &v| acc.max(v.abs()));
        assert!(
            restored_peak > 1e-3,
            "restored level must emit continuing waveguide tail (got peak={restored_peak})"
        );
        assert_eq!(
            sl3.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            pl3.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
        assert_eq!(
            sr3.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            pr3.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );

        // Phase 4: Decay all the way past idle threshold across irregular partitions.
        assert!(single.set_parameter(1, 0.12)); // short decay to reach true waveguide silence cleanly
        assert!(parted.set_parameter(1, 0.12));
        let decay_len = 48_000 * 2;
        let (sl4, sr4) = run_phase(&mut single, decay_len, None, false, &mut cur);
        let (pl4, pr4) = run_phase(&mut parted, decay_len, None, true, &mut cur);
        assert_eq!(
            sl4.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            pl4.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
        assert_eq!(
            sr4.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            pr4.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
        assert!(
            single.quiet_samples >= DELAY_SIZE && parted.quiet_samples >= DELAY_SIZE,
            "both instances must enter idle cleanly (single={}, parted={})",
            single.quiet_samples,
            parted.quiet_samples
        );
        assert!(sl4[decay_len - 512..].iter().all(|&v| v == 0.0));

        // Phase 5: Post-idle gate retrigger must wake cleanly and match bit-identically.
        assert!(single.set_parameter(1, 1.2));
        assert!(parted.set_parameter(1, 1.2));
        let mut retrigger_gate = vec![0.0f32; 4_096];
        retrigger_gate[37..96].fill(0.92);
        let (sl5, sr5) = run_phase(&mut single, 4_096, Some(&retrigger_gate), false, &mut cur);
        let (pl5, pr5) = run_phase(&mut parted, 4_096, Some(&retrigger_gate), true, &mut cur);
        let retrigger_peak = sl5
            .iter()
            .chain(&sr5)
            .fold(0.0f32, |acc, &v| acc.max(v.abs()));
        assert!(
            retrigger_peak > 0.05 && sl5[..37].iter().all(|&v| v == 0.0),
            "post-idle gate retrigger must wake at sample 37 (peak={retrigger_peak})"
        );
        assert_eq!(
            sl5.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            pl5.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
        assert_eq!(
            sr5.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            pr5.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn zero_stiffness_preserves_exact_fundamental_tuning_across_threshold() {
        const MIN_PEAK_MAG: f64 = 1e-5;
        fn measure_peak_hz(buf: &[f32], target_hz: f64, sr: f64) -> Result<(f64, f64), String> {
            if buf.is_empty() || !buf.iter().all(|v| v.is_finite()) {
                return Err("buffer is empty or contains non-finite samples".to_string());
            }
            let mut best: Option<(f64, f64)> = None;
            for step in -10..=60 {
                let f = target_hz + step as f64 * 0.5;
                let m = dft_mag(buf, f, sr);
                if m.is_finite() && best.is_none_or(|(_, bm)| m > bm) {
                    best = Some((f, m));
                }
            }
            let (center, _) = best.ok_or_else(|| "no finite DFT samples".to_string())?;
            let mut fine: Option<(f64, f64)> = None;
            for step in -20..=20 {
                let f = center + step as f64 * 0.025;
                let m = dft_mag(buf, f, sr);
                if m.is_finite() && fine.is_none_or(|(_, bm)| m > bm) {
                    fine = Some((f, m));
                }
            }
            let (best_f, best_mag) =
                fine.ok_or_else(|| "no finite fine DFT samples".to_string())?;
            if !best_mag.is_finite() || best_mag <= MIN_PEAK_MAG {
                return Err(format!(
                    "nontrivial peak energy required (got {best_mag:.3e} <= {MIN_PEAK_MAG:.1e})"
                ));
            }
            Ok((best_f, best_mag))
        }

        // Measurement controls: silence must refuse, 440 Hz reference must pass,
        // and a detuned 444 Hz control must exceed the 2-cent tolerance.
        let silent = vec![0.0_f32; 24_000];
        assert!(
            measure_peak_hz(&silent, 440.0, 48_000.0).is_err(),
            "all-zero silent window must be refused rather than reporting 0 cents"
        );
        let synth_sine = |hz: f64| -> Vec<f32> {
            (0..24_000)
                .map(|i| (0.002 * (std::f64::consts::TAU * hz * i as f64 / 48_000.0).sin()) as f32)
                .collect()
        };
        let (ref_hz, ref_mag) = measure_peak_hz(&synth_sine(440.0), 440.0, 48_000.0)
            .expect("440 Hz reference control must have nontrivial peak energy");
        assert!(ref_mag > MIN_PEAK_MAG);
        assert!((1200.0 * (ref_hz / 440.0).log2()).abs() < 2.0);
        let (detuned_hz, _) = measure_peak_hz(&synth_sine(444.0), 440.0, 48_000.0)
            .expect("444 Hz control must have nontrivial peak energy");
        assert!(
            (1200.0 * (detuned_hz / 440.0).log2()).abs() >= 2.0,
            "444 Hz detuned control must fail the 2-cent check (got {detuned_hz:.3} Hz)"
        );

        for &(sr, target_hz) in &[
            (44_100.0_f32, 440.0_f64),
            (48_000.0_f32, 440.0_f64),
            (96_000.0_f32, 440.0_f64),
            (48_000.0, 1000.0),
            (96_000.0, 1000.0),
        ] {
            for &stiffness in &[
                0.0_f32,
                0.0001,
                0.00013,
                0.00013888888_f32,
                0.00013888889_f32,
                0.00014,
                0.0002,
                0.12,
            ] {
                let mut s = PluckedString::new(sr, DEFAULTS);
                assert!(s.set_parameter(0, target_hz as f32));
                assert!(s.set_parameter(1, 10.0));
                assert!(s.set_parameter(2, 1.0));
                assert!(s.set_parameter(4, stiffness));
                assert!(s.set_parameter(6, 0.0));

                let n = sr as usize;
                let mut exc = vec![0.0_f32; n];
                exc[0] = 0.001;
                let mut l = vec![0.0_f32; n];
                let mut r = vec![0.0_f32; n];
                s.process_planar(Some([&exc, &exc]), None, [&mut l, &mut r]);

                let (best_f, best_mag) = measure_peak_hz(&l, target_hz, f64::from(sr))
                    .unwrap_or_else(|err| {
                        panic!("O11 regression measurement failed: sr={sr} target={target_hz}Hz stiffness={stiffness}: {err}")
                    });
                let cents_err = (1200.0 * (best_f / target_hz).log2()).abs();
                assert!(
                    cents_err < 2.0,
                    "O11 regression: sr={sr} target={target_hz}Hz stiffness={stiffness} tuned to {best_f:.3}Hz (mag={best_mag:.3e}, {cents_err:.2} cents off)"
                );
            }
        }

        // Held-note mid-stream transition across the former 1e-4 / 0.72 boundary
        // must preserve continuous pitch and finite non-stepping allpass state.
        let sr = 48_000.0_f32;
        let target_hz = 440.0_f64;
        let mut s = PluckedString::new(sr, DEFAULTS);
        assert!(s.set_parameter(0, target_hz as f32));
        assert!(s.set_parameter(1, 10.0));
        assert!(s.set_parameter(2, 1.0));
        assert!(s.set_parameter(4, 0.00014));
        assert!(s.set_parameter(6, 0.0));
        let mut exc = vec![0.0_f32; 4096];
        exc[0] = 0.002;
        let mut l0 = vec![0.0_f32; 4096];
        let mut r0 = vec![0.0_f32; 4096];
        s.process_planar(Some([&exc, &exc]), None, [&mut l0, &mut r0]);

        // Cross to exact 0.0 mid-ringout without re-plucking.
        assert!(s.set_parameter(4, 0.0));
        let zeros = vec![0.0_f32; 24_000];
        let mut l1 = vec![0.0_f32; 24_000];
        let mut r1 = vec![0.0_f32; 24_000];
        s.process_planar(Some([&zeros, &zeros]), None, [&mut l1, &mut r1]);
        let (best_f, best_mag) = measure_peak_hz(&l1, target_hz, f64::from(sr))
            .expect("O11 held-note ringout must retain nontrivial fundamental energy");
        let cents_err = (1200.0 * (best_f / target_hz).log2()).abs();
        assert!(
            cents_err < 2.0,
            "O11 held-note crossing 0.00014->0.0 tuned to {best_f:.3}Hz (mag={best_mag:.3e}, {cents_err:.2} cents off)"
        );
    }

    #[test]
    fn quiet_pluck_after_silence_is_uncoloured_by_prior_loud_pluck() {
        let sr = 48_000.0_f32;
        let silence_len = (sr as usize) * 2;
        let probe_len = 384usize;

        for &pick_pos in &[0.05_f32, 0.50, 0.95] {
            let mut params = DEFAULTS;
            params[0] = 110.0;
            params[1] = 0.1;
            params[3] = pick_pos;

            let mut after_quiet = PluckedString::new(sr, params);
            let mut after_loud = PluckedString::new(sr, params);
            after_quiet.pluck(0.05);
            after_loud.pluck(1.0);

            let (mut ql, mut qr) = (vec![0.0_f32; silence_len], vec![0.0_f32; silence_len]);
            let (mut ll, mut lr) = (vec![0.0_f32; silence_len], vec![0.0_f32; silence_len]);
            after_quiet.process_planar(None, None, [&mut ql, &mut qr]);
            after_loud.process_planar(None, None, [&mut ll, &mut lr]);
            assert!(
                ql[silence_len - 1000..].iter().all(|v| v.abs() < 1e-7)
                    && ll[silence_len - 1000..].iter().all(|v| v.abs() < 1e-7),
                "string must reach silence before second pluck"
            );

            after_quiet.pluck(0.05);
            after_loud.pluck(0.05);
            let (mut q2l, mut q2r) = (vec![0.0_f32; probe_len], vec![0.0_f32; probe_len]);
            let (mut l2l, mut l2r) = (vec![0.0_f32; probe_len], vec![0.0_f32; probe_len]);
            after_quiet.process_planar(None, None, [&mut q2l, &mut q2r]);
            after_loud.process_planar(None, None, [&mut l2l, &mut l2r]);

            let max_diff = q2l
                .iter()
                .zip(&l2l)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0_f32, f32::max);
            assert!(
                max_diff < 1e-6,
                "O12 regression: pick_pos={pick_pos} quiet pluck after loud differed by {max_diff}"
            );
        }
    }
}
