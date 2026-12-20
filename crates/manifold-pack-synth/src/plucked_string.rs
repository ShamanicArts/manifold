//! Physical-modeling digital waveguide plucked & bowed string (`manifold/plucked-string`).
//!
//! Real-time safe (zero heap allocations in `process()`), fixed ring buffer,
//! 4-point cubic Hermite fractional delay, analytical T60 loop gain, one-pole
//! brightness damping, pick-position comb excitation, first-order allpass
//! stiffness dispersion, and optional stick-slip continuous bow excitation.

const DELAY_SIZE: usize = 4096;
const DELAY_MASK: usize = DELAY_SIZE - 1;
const PICK_BUF_SIZE: usize = 512;
const PICK_BUF_MASK: usize = PICK_BUF_SIZE - 1;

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
            lp_state: 0.0,
            ap_x1: 0.0,
            ap_y1: 0.0,
            dc_x1: 0.0,
            dc_y1: 0.0,
            burst_remaining: 0,
            burst_total: 1,
            burst_vel: 1.0,
            rng: 0x517c_c1b7_2722_0a95,
            quiet_samples: DELAY_SIZE,
        };
        for (id, &val) in params.iter().enumerate() {
            s.set_parameter(id as u32, val);
        }
        s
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

    pub fn reset(&mut self) {
        self.delay.fill(0.0);
        self.pick_buf.fill(0.0);
        self.write_pos = 0;
        self.pick_write = 0;
        self.lp_state = 0.0;
        self.ap_x1 = 0.0;
        self.ap_y1 = 0.0;
        self.dc_x1 = 0.0;
        self.dc_y1 = 0.0;
        self.burst_remaining = 0;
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
        self.lp_state = previous.lp_state;
        self.ap_x1 = previous.ap_x1;
        self.ap_y1 = previous.ap_y1;
        self.dc_x1 = previous.dc_x1;
        self.dc_y1 = previous.dc_y1;
        self.burst_remaining = previous.burst_remaining;
        self.burst_total = previous.burst_total;
        self.burst_vel = previous.burst_vel;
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
            && self.bow_pressure <= 0.001
            && !gate_active
            && !exciter_active
            && self.quiet_samples >= DELAY_SIZE
        {
            if let Some(g) = gate
                && frames > 0
            {
                self.prev_gate_in = g[frames - 1];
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
        let ap_delay = if ap_c > 1e-4 && w0 > 1e-5 {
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

        let mut block_peak = 0.0f32;
        for i in 0..frames {
            if let Some(g_buf) = gate {
                let g = g_buf[i];
                if g > 0.5 && self.prev_gate_in <= 0.5 {
                    self.pluck(g.clamp(0.25, 1.0));
                }
                self.prev_gate_in = g;
            }

            // Internal pluck burst shaped by Hann envelope + pick-position comb notch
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
            }
            if let Some([el, er]) = exciter {
                excite += 0.5 * (el[i] as f64 + er[i] as f64);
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
            let damped = self.lp_state;

            // First-order allpass stiffness dispersion
            let dispersed = if ap_c > 1e-4 {
                let y = ap_c * damped + self.ap_x1 - ap_c * self.ap_y1;
                self.ap_x1 = damped;
                self.ap_y1 = y;
                y
            } else {
                damped
            };

            // Soft-bounded loop write (slow DC tracker `dc_y1` keeps bow AC-centered without loop loss)
            let fb = (dispersed * loop_gain + excite).tanh();
            self.dc_y1 += 0.0008 * (fb - self.dc_y1);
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
            block_peak = block_peak.max(l.abs()).max(r.abs());

            self.write_pos = (self.write_pos + 1) & DELAY_MASK;
        }
        if self.lp_state.abs() < 1e-24 {
            self.lp_state = 0.0;
        }
        if self.ap_x1.abs() < 1e-24 {
            self.ap_x1 = 0.0;
        }
        if self.ap_y1.abs() < 1e-24 {
            self.ap_y1 = 0.0;
        }
        if self.dc_y1.abs() < 1e-24 {
            self.dc_y1 = 0.0;
        }
        if self.burst_remaining == 0 && self.bow_pressure <= 0.001 && block_peak <= 1e-7 {
            self.quiet_samples = self.quiet_samples.saturating_add(frames);
            if self.quiet_samples >= DELAY_SIZE {
                self.delay.fill(0.0);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn dft_mag(samples: &[f32], freq_hz: f64, sr: f64) -> f64 {
        let mut re = 0.0;
        let mut im = 0.0;
        let n = samples.len();
        for (k, &s) in samples.iter().enumerate() {
            let w = 0.5 * (1.0 - (std::f64::consts::TAU * k as f64 / n as f64).cos());
            let a = std::f64::consts::TAU * freq_hz * k as f64 / sr;
            re += s as f64 * w * a.cos();
            im -= s as f64 * w * a.sin();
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
}
