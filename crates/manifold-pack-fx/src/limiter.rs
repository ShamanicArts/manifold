//! Scalar stereo port of the legacy LimiterNode, including its block-averaged
//! gain-reduction meter. All processing state is owned by the prepared graph.

use crate::tail::soft_ceiling;

pub const PARAM_COUNT: usize = 5;

pub fn defaults() -> [f32; PARAM_COUNT] {
    [-1.0, 60.0, 0.0, 0.2, 1.0]
}

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let Some(target) = params.get_mut(id as usize) else {
        return false;
    };
    *target = match id {
        0 => value.clamp(-24.0, 0.0),
        1 => value.clamp(1.0, 500.0),
        2 => value.clamp(0.0, 18.0),
        3 | 4 => value.clamp(0.0, 1.0),
        _ => unreachable!(),
    };
    true
}

/// Maximum lookahead window in milliseconds (0 = legacy zero-latency mode).
pub const MAX_LOOKAHEAD_MS: f32 = 10.0;

/// 4-phase, 12-tap-per-phase windowed-sinc polyphase true-peak interpolator
/// (6-sample center-tap group delay) for ITU-R BS.1770-style inter-sample peak detection.
const TP_TAPS: usize = 12;
const TP_DELAY: usize = 6;

fn build_true_peak_phases() -> [[f32; TP_TAPS]; 3] {
    // Sub-sample fractional offsets t = 0.25, 0.50, 0.75 relative to center tap (index 6).
    let fracs = [0.25_f64, 0.50_f64, 0.75_f64];
    let mut table = [[0.0_f32; TP_TAPS]; 3];
    for (p, &frac) in fracs.iter().enumerate() {
        let mut sum = 0.0_f64;
        let mut raw = [0.0_f64; TP_TAPS];
        for (k, slot) in raw.iter_mut().enumerate() {
            // Distance from interpolation point (center = TP_DELAY - frac).
            let x = (k as f64) - (TP_DELAY as f64 - frac);
            let sinc = if x.abs() < 1e-9 {
                1.0
            } else {
                let px = std::f64::consts::PI * x;
                px.sin() / px
            };
            // Blackman window over 12 taps for clean stopband and <0.02 dB passband ripple.
            let u = k as f64 / (TP_TAPS - 1) as f64;
            let w = 0.42 - 0.5 * (std::f64::consts::TAU * u).cos()
                + 0.08 * (2.0 * std::f64::consts::TAU * u).cos();
            let v = sinc * w;
            *slot = v;
            sum += v;
        }
        for (dst, &src) in table[p].iter_mut().zip(&raw) {
            *dst = (src / sum) as f32;
        }
    }
    table
}

pub struct Limiter {
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smooth: f32,
    sample_rate: f32,
    gain: f32,
    reduction_db: f32,
    lookahead_samples: usize,
    attack_coeff: f32,
    cached_threshold_db: f32,
    cached_threshold_lin: f32,
    cached_makeup_db: f32,
    cached_makeup_lin: f32,
    cached_release_ms: f32,
    cached_release_coeff: f32,
    true_peak: bool,
    tp_phases: [[f32; TP_TAPS]; 3],
    tp_hist_l: [f32; TP_TAPS],
    tp_hist_r: [f32; TP_TAPS],
    tp_write: usize,
    delay_l: Vec<f32>,
    delay_r: Vec<f32>,
    peak_ring: Vec<f32>,
    ring_write: usize,
    // Fixed-capacity O(1) monotonic sliding-window max deque (never allocates in process)
    deque_idx: Vec<u64>,
    deque_val: Vec<f32>,
    deque_head: usize,
    deque_len: usize,
    sample_counter: u64,
    active: bool,
    silent_samples: usize,
}

impl Limiter {
    pub fn new(sample_rate: f32, values: [f32; PARAM_COUNT]) -> Self {
        Self::with_options(sample_rate, values, 0.0, false)
    }

    pub fn with_lookahead_ms(
        sample_rate: f32,
        values: [f32; PARAM_COUNT],
        lookahead_ms: f32,
    ) -> Self {
        Self::with_options(sample_rate, values, lookahead_ms, false)
    }

    pub fn with_options(
        sample_rate: f32,
        values: [f32; PARAM_COUNT],
        lookahead_ms: f32,
        true_peak: bool,
    ) -> Self {
        let mut target = defaults();
        for (id, value) in values.into_iter().enumerate() {
            assert!(set_value(&mut target, id as u32, value));
        }
        let sr = if sample_rate.is_finite() && sample_rate > 1.0 {
            sample_rate
        } else {
            48_000.0
        };
        let la_ms = if lookahead_ms.is_finite() {
            lookahead_ms.clamp(0.0, MAX_LOOKAHEAD_MS)
        } else {
            0.0
        };
        let lookahead_samples = (la_ms * 0.001 * sr).round() as usize;
        let cap = lookahead_samples.max(1);
        let attack_coeff = if lookahead_samples > 0 {
            (-4.0 / lookahead_samples as f32).exp()
        } else {
            0.0
        };
        let threshold_db = target[0];
        let release_ms = target[1];
        let makeup_db = target[2];
        Self {
            target,
            current: target,
            smooth: (1.0 - (-1.0 / (0.01 * sr as f64)).exp() as f32).clamp(0.0001, 1.0),
            sample_rate: sr,
            gain: 1.0,
            reduction_db: 0.0,
            lookahead_samples,
            attack_coeff,
            cached_threshold_db: threshold_db,
            cached_threshold_lin: 10.0_f32.powf(threshold_db / 20.0),
            cached_makeup_db: makeup_db,
            cached_makeup_lin: 10.0_f32.powf(makeup_db / 20.0),
            cached_release_ms: release_ms,
            cached_release_coeff: (-1.0 / ((release_ms * 0.001).max(0.0001) * sr)).exp(),
            true_peak,
            tp_phases: if true_peak {
                build_true_peak_phases()
            } else {
                [[0.0; TP_TAPS]; 3]
            },
            tp_hist_l: [0.0; TP_TAPS],
            tp_hist_r: [0.0; TP_TAPS],
            tp_write: 0,
            delay_l: if lookahead_samples > 0 {
                vec![0.0; cap]
            } else {
                Vec::new()
            },
            delay_r: if lookahead_samples > 0 {
                vec![0.0; cap]
            } else {
                Vec::new()
            },
            peak_ring: if lookahead_samples > 0 {
                vec![0.0; cap]
            } else {
                Vec::new()
            },
            ring_write: 0,
            deque_idx: if lookahead_samples > 0 {
                vec![0; cap]
            } else {
                Vec::new()
            },
            deque_val: if lookahead_samples > 0 {
                vec![0.0; cap]
            } else {
                Vec::new()
            },
            deque_head: 0,
            deque_len: 0,
            sample_counter: 0,
            active: false,
            silent_samples: 0,
        }
    }

    pub fn latency_samples(&self) -> usize {
        self.lookahead_samples + if self.true_peak { TP_DELAY } else { 0 }
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn reset(&mut self) {
        self.current = self.target;
        self.gain = 1.0;
        self.reduction_db = 0.0;
        self.tp_hist_l.fill(0.0);
        self.tp_hist_r.fill(0.0);
        self.tp_write = 0;
        self.delay_l.fill(0.0);
        self.delay_r.fill(0.0);
        self.peak_ring.fill(0.0);
        self.ring_write = 0;
        self.deque_head = 0;
        self.deque_len = 0;
        self.sample_counter = 0;
        self.active = false;
        self.silent_samples = 0;
    }

    #[inline]
    fn detect_true_peak(&mut self, input: [f32; 2]) -> ([f32; 2], f32) {
        let w = self.tp_write;
        self.tp_hist_l[w] = input[0];
        self.tp_hist_r[w] = input[1];
        // Center sample at delay TP_DELAY relative to newest sample at `w`.
        let center_idx = (w + TP_TAPS - TP_DELAY) % TP_TAPS;
        let aligned = [self.tp_hist_l[center_idx], self.tp_hist_r[center_idx]];
        let mut peak = aligned[0].abs().max(aligned[1].abs());
        for phase in &self.tp_phases {
            let mut acc_l = 0.0_f32;
            let mut acc_r = 0.0_f32;
            for (k, &coeff) in phase.iter().enumerate() {
                let idx = (w + TP_TAPS - k) % TP_TAPS;
                acc_l += self.tp_hist_l[idx] * coeff;
                acc_r += self.tp_hist_r[idx] * coeff;
            }
            peak = peak.max(acc_l.abs()).max(acc_r.abs());
        }
        self.tp_write = if w + 1 == TP_TAPS { 0 } else { w + 1 };
        (aligned, peak)
    }

    pub fn process_sample(&mut self, input: [f32; 2]) -> [f32; 2] {
        for id in 0..PARAM_COUNT {
            self.current[id] += (self.target[id] - self.current[id]) * self.smooth;
        }
        let [threshold_db, release_ms, makeup_db, soft_clip, mix] = self.current;
        if (threshold_db - self.cached_threshold_db).abs() > 1e-6 {
            self.cached_threshold_db = threshold_db;
            self.cached_threshold_lin = 10.0_f32.powf(threshold_db / 20.0);
        }
        if (makeup_db - self.cached_makeup_db).abs() > 1e-6 {
            self.cached_makeup_db = makeup_db;
            self.cached_makeup_lin = 10.0_f32.powf(makeup_db / 20.0);
        }
        if (release_ms - self.cached_release_ms).abs() > 1e-6 {
            self.cached_release_ms = release_ms;
            self.cached_release_coeff =
                (-1.0 / ((release_ms * 0.001).max(0.0001) * self.sample_rate)).exp();
        }
        let threshold = self.cached_threshold_lin;
        let makeup = self.cached_makeup_lin;
        let release = self.cached_release_coeff;
        let (stage_in, in_peak) = if self.true_peak {
            self.detect_true_peak(input)
        } else {
            (input, input[0].abs().max(input[1].abs()))
        };
        let (dry, dry_peak, peak) = if self.lookahead_samples > 0 {
            let cap = self.lookahead_samples;
            let idx = self.ring_write;
            let delayed = [self.delay_l[idx], self.delay_r[idx]];
            let outgoing_peak = self.peak_ring[idx];
            self.delay_l[idx] = stage_in[0];
            self.delay_r[idx] = stage_in[1];
            self.peak_ring[idx] = in_peak;
            self.ring_write = if idx + 1 == cap { 0 } else { idx + 1 };

            // O(1) amortized sliding-window maximum over the last `cap` peaks.
            let now = self.sample_counter;
            self.sample_counter = now.wrapping_add(1);
            let window_start = now.saturating_sub(cap as u64 - 1);
            while self.deque_len > 0 && self.deque_idx[self.deque_head] < window_start {
                self.deque_head = if self.deque_head + 1 == cap {
                    0
                } else {
                    self.deque_head + 1
                };
                self.deque_len -= 1;
            }
            while self.deque_len > 0 {
                let mut tail = self.deque_head + self.deque_len - 1;
                if tail >= cap {
                    tail -= cap;
                }
                if self.deque_val[tail] <= in_peak {
                    self.deque_len -= 1;
                } else {
                    break;
                }
            }
            let mut push_pos = self.deque_head + self.deque_len;
            if push_pos >= cap {
                push_pos -= cap;
            }
            self.deque_idx[push_pos] = now;
            self.deque_val[push_pos] = in_peak;
            self.deque_len += 1;
            let window_peak = self.deque_val[self.deque_head];
            (
                delayed,
                outgoing_peak.max(delayed[0].abs().max(delayed[1].abs())),
                window_peak,
            )
        } else {
            (stage_in, in_peak, in_peak)
        };
        let target_gain = if peak > threshold && peak > 0.0 {
            threshold / peak
        } else {
            1.0
        };
        if self.lookahead_samples > 0 {
            let next_gain = if target_gain < self.gain {
                let attack = self.attack_coeff;
                attack * self.gain + (1.0 - attack) * target_gain
            } else {
                release * self.gain + (1.0 - release) * target_gain
            };
            let hard_cap = if dry_peak > threshold && dry_peak > 0.0 {
                threshold / dry_peak
            } else {
                1.0
            };
            self.gain = next_gain.min(hard_cap);
        } else if target_gain < self.gain {
            self.gain = target_gain;
        } else {
            self.gain = release * self.gain + (1.0 - release) * target_gain;
        }
        let mut wet = [dry[0] * self.gain * makeup, dry[1] * self.gain * makeup];
        if soft_clip > 0.0001 {
            // Round off the last stretch below the ceiling the limiter already
            // enforces. Everything under the knee passes at unity, so the control
            // changes peak texture, not loudness.
            let ceiling = threshold * makeup;
            let knee = ceiling * (1.0 - 0.75 * soft_clip);
            wet = wet.map(|sample| soft_ceiling(sample, knee, ceiling));
        }
        [
            dry[0] * (1.0 - mix) + wet[0] * mix,
            dry[1] * (1.0 - mix) + wet[1] * mix,
        ]
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [left, right] = input;
        let [out_left, out_right] = output;
        let frames = left
            .len()
            .min(right.len())
            .min(out_left.len())
            .min(out_right.len());

        let mut in_peak = 0.0_f32;
        for i in 0..frames {
            let p = left[i].abs().max(right[i].abs());
            if p > in_peak {
                in_peak = p;
            }
        }
        if in_peak > 1e-7 {
            self.active = true;
            self.silent_samples = 0;
        }
        if !self.active {
            // Settle parameter targets cleanly while sleeping on silent input.
            self.current = self.target;
            out_left[..frames].fill(0.0);
            out_right[..frames].fill(0.0);
            self.reduction_db = 0.0;
            return;
        }

        let mut gain_sum = 0.0f32;
        for frame in 0..frames {
            let value = self.process_sample([left[frame], right[frame]]);
            out_left[frame] = value[0];
            out_right[frame] = value[1];
            gain_sum += self.gain;
        }
        self.reduction_db = if frames == 0 {
            0.0
        } else {
            let avg_gain = (gain_sum / frames as f32).max(0.000_001);
            -20.0 * avg_gain.log10()
        };

        if in_peak <= 1e-7 && self.gain >= 0.999_99 {
            self.silent_samples += frames;
            let flush_len = self.lookahead_samples + if self.true_peak { TP_TAPS } else { 0 } + 4;
            if self.silent_samples > flush_len {
                self.tp_hist_l.fill(0.0);
                self.tp_hist_r.fill(0.0);
                self.delay_l.fill(0.0);
                self.delay_r.fill(0.0);
                self.peak_ring.fill(0.0);
                self.deque_head = 0;
                self.deque_len = 0;
                self.gain = 1.0;
                self.reduction_db = 0.0;
                self.active = false;
            }
        }
    }

    pub fn gain_reduction_db(&self) -> f32 {
        self.reduction_db
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_stereo_peak_and_reports_block_average_reduction() {
        let mut limiter = Limiter::new(48_000.0, [-6.0, 60.0, 0.0, 0.0, 1.0]);
        let left = [0.9; 128];
        let right = [0.3; 128];
        let mut out_left = [0.0; 128];
        let mut out_right = [0.0; 128];
        limiter.process_planar([&left, &right], [&mut out_left, &mut out_right]);
        assert!(
            out_left
                .iter()
                .all(|sample| *sample <= 10.0_f32.powf(-6.0 / 20.0) + 1e-6)
        );
        assert!(limiter.gain_reduction_db() > 0.0);
        assert!(!limiter.set_parameter(0, f32::NAN));
    }

    #[test]
    fn lookahead_reports_exact_pdc_and_pre_attenuates_sudden_transients() {
        let mut limiter = Limiter::with_lookahead_ms(48_000.0, [-6.0, 60.0, 0.0, 0.0, 1.0], 5.0);
        assert_eq!(limiter.latency_samples(), 240);
        let threshold = 10.0_f32.powf(-6.0 / 20.0);
        let mut left = vec![0.1f32; 1024];
        for s in &mut left[300..500] {
            *s = 2.0; // sudden +12 dB brick transient
        }
        let right = left.clone();
        let mut out_l = vec![0.0f32; 1024];
        let mut out_r = vec![0.0f32; 1024];
        limiter.process_planar([&left, &right], [&mut out_l, &mut out_r]);
        // Output never exceeds ceiling.
        let max_out = out_l.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
        assert!(
            max_out <= threshold + 1e-4,
            "lookahead limiter overshot ceiling: {max_out} > {threshold}"
        );
        // Transient arrives at output index 300 + 240 = 540, and pre-attenuation
        // already reduced the quiet 0.1 floor smoothly BEFORE sample 540.
        assert!(
            out_l[500] < 0.09,
            "lookahead must pre-attenuate smoothly before transient arrives (got {})",
            out_l[500]
        );
    }

    #[test]
    fn true_peak_catches_3db_intersample_overshoot_at_quarter_sample_rate() {
        // Worst-case fs/4 (12 kHz @ 48 kHz) sine at phase pi/4:
        // discrete samples are +/-0.7071 (-3.01 dBFS), true inter-sample peak is 1.0000 (0.00 dBTP).
        let threshold_db = -3.01_f32;
        let ceiling = 10.0_f32.powf(threshold_db / 20.0);
        let n = 1024usize;
        let input: Vec<f32> = (0..n)
            .map(|i| {
                (std::f64::consts::FRAC_PI_2 * i as f64 + std::f64::consts::FRAC_PI_4).sin() as f32
            })
            .collect();

        let mut sp =
            Limiter::with_options(48_000.0, [threshold_db, 60.0, 0.0, 0.0, 1.0], 2.0, false);
        let mut tp =
            Limiter::with_options(48_000.0, [threshold_db, 60.0, 0.0, 0.0, 1.0], 2.0, true);
        assert_eq!(sp.latency_samples(), 96);
        assert_eq!(tp.latency_samples(), 96 + TP_DELAY);

        let mut sp_l = vec![0.0f32; n];
        let mut sp_r = vec![0.0f32; n];
        let mut tp_l = vec![0.0f32; n];
        let mut tp_r = vec![0.0f32; n];
        sp.process_planar([&input, &input], [&mut sp_l, &mut sp_r]);
        tp.process_planar([&input, &input], [&mut tp_l, &mut tp_r]);

        // Measure reconstructed 4x inter-sample peak in steady state (samples 400..900).
        let phases = build_true_peak_phases();
        let measure_isp = |buf: &[f32]| -> f32 {
            let mut max_p = 0.0f32;
            for i in 400..900 {
                max_p = max_p.max(buf[i].abs());
                for phase in &phases {
                    let mut acc = 0.0f32;
                    for (k, &c) in phase.iter().enumerate() {
                        acc += buf[i + TP_DELAY - k] * c;
                    }
                    max_p = max_p.max(acc.abs());
                }
            }
            max_p
        };
        let sp_isp = measure_isp(&sp_l);
        let tp_isp = measure_isp(&tp_l);
        assert!(
            sp_isp > 0.95,
            "sample-peak limiter should let 12 kHz ISP overshoot near 1.0, got {sp_isp:.4}"
        );
        assert!(
            tp_isp <= ceiling + 0.015,
            "true-peak limiter must hold 4x ISP <= ceiling ({ceiling:.4}), got {tp_isp:.4}"
        );
    }

    #[test]
    fn soft_clip_keeps_quiet_audio_untouched_and_loud_audio_near_the_ceiling() {
        let render = |level: f32| {
            let mut limiter = Limiter::new(48_000.0, [-1.0, 60.0, 0.0, 0.2, 1.0]);
            (0..9600)
                .map(|i| limiter.process_sample([level * (i as f32 * 0.05).sin(); 2])[0])
                .skip(4800)
                .fold(0.0f32, |peak, sample| peak.max(sample.abs()))
        };
        assert!((render(0.25) / 0.25 - 1.0).abs() < 0.01);
        let ceiling = 10f32.powf(-1.0 / 20.0);
        let loud = render(1.5);
        assert!(
            loud <= ceiling && loud > 0.9 * ceiling,
            "{loud} against {ceiling}"
        );
    }
}
