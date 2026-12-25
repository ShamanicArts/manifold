//! Broadcast ITU-R BS.1770-4 / EBU R128 loudness & true-peak meter.
//!
//! Zero-latency transparent stereo passthrough measuring:
//! - Band 0: Momentary LUFS (400 ms K-weighted window)
//! - Band 1: Short-Term LUFS (3.0 s K-weighted window)
//! - Band 2: Integrated LUFS (BS.1770 gated running average)
//! - Band 3: True Peak dBTP (4x Catmull-Rom inter-sample oversampling)
//! - Band 4: Stereo Phase Correlation (-1..+1)
//! - Band 5: Left Peak (linear)
//! - Band 6: Right Peak (linear)
//! - Band 7: Crest Factor (dB)

use std::f32::consts::PI;

pub const PARAM_RESET_INTEGRATED: u32 = 0;
pub const PARAM_TARGET_LUFS: u32 = 1;

const RING_100MS_SLOTS: usize = 30; // 30 * 100ms = 3.0 s Short-Term, 4 slots = 400ms Momentary
const HIST_BINS: usize = 1024;
const HIST_MIN_LUFS: f64 = -70.0;
const HIST_STEP_LU: f64 = 0.1;

#[derive(Clone, Copy)]
struct Biquad2 {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: [f64; 2],
    z2: [f64; 2],
}

impl Biquad2 {
    fn k_pre_shelf(sr: f64) -> Self {
        // ITU-R BS.1770-4 Stage 1 acoustic head-effect high shelf (+4 dB @ 1681.97 Hz)
        let sr = sr.max(1.0);
        let db = 3.999_843_853_973_347_f64;
        let f0 = 1_681.974_450_955_533_f64.min(sr * 0.45);
        let q = 0.707_175_236_955_419_6_f64;
        let k = (std::f64::consts::PI * f0 / sr).tan();
        let vh = 10.0_f64.powf(db / 20.0);
        let vb = vh.powf(0.499_666_774_154_541_6);
        let a0 = 1.0 + k / q + k * k;
        Self {
            b0: (vh + vb * k / q + k * k) / a0,
            b1: 2.0 * (k * k - vh) / a0,
            b2: (vh - vb * k / q + k * k) / a0,
            a1: 2.0 * (k * k - 1.0) / a0,
            a2: (1.0 - k / q + k * k) / a0,
            z1: [0.0; 2],
            z2: [0.0; 2],
        }
    }

    fn k_rlb_hpf(sr: f64) -> Self {
        // ITU-R BS.1770-4 Stage 2 RLB highpass (~38.135 Hz)
        let sr = sr.max(1.0);
        let f0 = 38.135_470_876_024_44_f64.min(sr * 0.45);
        let q = 0.500_327_037_323_877_3_f64;
        let k = (std::f64::consts::PI * f0 / sr).tan();
        let a0 = 1.0 + k / q + k * k;
        Self {
            b0: 1.0 / a0,
            b1: -2.0 / a0,
            b2: 1.0 / a0,
            a1: 2.0 * (k * k - 1.0) / a0,
            a2: (1.0 - k / q + k * k) / a0,
            z1: [0.0; 2],
            z2: [0.0; 2],
        }
    }

    fn reset(&mut self) {
        self.z1 = [0.0; 2];
        self.z2 = [0.0; 2];
    }

    #[inline]
    fn process(&mut self, ch: usize, x: f64) -> f64 {
        let y = self.b0 * x + self.z1[ch];
        self.z1[ch] = self.b1 * x - self.a1 * y + self.z2[ch];
        self.z2[ch] = self.b2 * x - self.a2 * y;
        y
    }
}

pub struct LoudnessMeter {
    sample_rate: f32,
    target_lufs: f32,
    last_reset_trigger: f32,

    stage1: Biquad2,
    stage2: Biquad2,

    slot_samples: usize,
    slot_accum: f64,
    slot_count: usize,
    slots: [f64; RING_100MS_SLOTS],
    slot_idx: usize,
    slots_filled: usize,

    // Two-stage BS.1770-4 integrated loudness histogram (0.1 LU bins from -70.0 to +32.4 LUFS)
    hist_counts: [u32; HIST_BINS],
    hist_energy: [f64; HIST_BINS],
    abs_energy_sum: f64,
    abs_block_count: u64,

    // 4-sample history per channel for 4x cubic true-peak interpolation
    tp_hist: [[f32; 4]; 2],
    max_true_peak: f32,

    // Smoothed stereo correlation
    corr_ll: f32,
    corr_rr: f32,
    corr_lr: f32,
    corr_alpha: f32,

    // Published meters
    momentary_lufs: f32,
    short_term_lufs: f32,
    integrated_lufs: f32,
    true_peak_dbtp: f32,
    correlation: f32,
    peak_l: f32,
    peak_r: f32,
    crest_db: f32,
}

impl LoudnessMeter {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let slot_samples = ((sr * 0.1).round() as usize).max(64);
        let corr_alpha = 1.0 - (-2.0 * PI * 4.0 / sr).exp();
        Self {
            sample_rate: sr,
            target_lufs: -14.0,
            last_reset_trigger: 0.0,
            stage1: Biquad2::k_pre_shelf(sr as f64),
            stage2: Biquad2::k_rlb_hpf(sr as f64),
            slot_samples,
            slot_accum: 0.0,
            slot_count: 0,
            slots: [0.0; RING_100MS_SLOTS],
            slot_idx: 0,
            slots_filled: 0,
            hist_counts: [0; HIST_BINS],
            hist_energy: [0.0; HIST_BINS],
            abs_energy_sum: 0.0,
            abs_block_count: 0,
            tp_hist: [[0.0; 4]; 2],
            max_true_peak: 0.0,
            corr_ll: 1e-9,
            corr_rr: 1e-9,
            corr_lr: 0.0,
            corr_alpha,
            momentary_lufs: -70.0,
            short_term_lufs: -70.0,
            integrated_lufs: -70.0,
            true_peak_dbtp: -120.0,
            correlation: 1.0,
            peak_l: 0.0,
            peak_r: 0.0,
            crest_db: 0.0,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_RESET_INTEGRATED => {
                if value >= 0.5 && self.last_reset_trigger < 0.5 {
                    self.hist_counts = [0; HIST_BINS];
                    self.hist_energy = [0.0; HIST_BINS];
                    self.abs_energy_sum = 0.0;
                    self.abs_block_count = 0;
                    self.integrated_lufs = -70.0;
                    self.max_true_peak = 0.0;
                    self.true_peak_dbtp = -120.0;
                }
                self.last_reset_trigger = value;
            }
            PARAM_TARGET_LUFS => self.target_lufs = value.clamp(-24.0, -6.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_RESET_INTEGRATED => self.last_reset_trigger,
            PARAM_TARGET_LUFS => self.target_lufs,
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        self.stage1.reset();
        self.stage2.reset();
        self.slot_accum = 0.0;
        self.slot_count = 0;
        self.slots = [0.0; RING_100MS_SLOTS];
        self.slot_idx = 0;
        self.slots_filled = 0;
        self.hist_counts = [0; HIST_BINS];
        self.hist_energy = [0.0; HIST_BINS];
        self.abs_energy_sum = 0.0;
        self.abs_block_count = 0;
        self.tp_hist = [[0.0; 4]; 2];
        self.max_true_peak = 0.0;
        self.corr_ll = 1e-9;
        self.corr_rr = 1e-9;
        self.corr_lr = 0.0;
        self.momentary_lufs = -70.0;
        self.short_term_lufs = -70.0;
        self.integrated_lufs = -70.0;
        self.true_peak_dbtp = -120.0;
        self.correlation = 1.0;
        self.peak_l = 0.0;
        self.peak_r = 0.0;
        self.crest_db = 0.0;
    }

    pub fn meter(&self, band: usize) -> Option<f32> {
        Some(match band {
            0 => self.momentary_lufs,
            1 => self.short_term_lufs,
            2 => self.integrated_lufs,
            3 => self.true_peak_dbtp,
            4 => self.correlation,
            5 => self.peak_l,
            6 => self.peak_r,
            7 => self.crest_db,
            _ => return None,
        })
    }

    #[inline]
    fn energy_to_lufs(mean_sq: f64) -> f32 {
        if mean_sq <= 1e-12 {
            -70.0
        } else {
            (-0.691 + 10.0 * mean_sq.log10()).max(-70.0) as f32
        }
    }

    #[inline]
    fn cubic_peak_4x(h: [f32; 4]) -> f32 {
        let [y0, y1, y2, y3] = h;
        let c0 = y1;
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        let mut pk = y1.abs().max(y2.abs());
        for q in [0.25_f32, 0.5, 0.75] {
            let v = ((c3 * q + c2) * q + c1) * q + c0;
            pk = pk.max(v.abs());
        }
        pk
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let frames = input[0].len();
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        // Transparent zero-latency passthrough
        out_l.copy_from_slice(in_l);
        out_r.copy_from_slice(in_r);

        let mut pk_l = 0.0f32;
        let mut pk_r = 0.0f32;
        let mut sq_sum = 0.0f32;
        let ca = self.corr_alpha;
        let _ = self.sample_rate;

        for i in 0..frames {
            let l = in_l[i];
            let r = in_r[i];

            pk_l = pk_l.max(l.abs());
            pk_r = pk_r.max(r.abs());
            sq_sum += 0.5 * (l * l + r * r);

            // 4x cubic inter-sample True Peak
            for (ch, s) in [(0usize, l), (1usize, r)] {
                let h = &mut self.tp_hist[ch];
                h[0] = h[1];
                h[1] = h[2];
                h[2] = h[3];
                h[3] = s;
                let tp = Self::cubic_peak_4x(*h);
                if tp > self.max_true_peak {
                    self.max_true_peak = tp;
                }
            }

            // Stereo correlation
            self.corr_ll += (l * l - self.corr_ll) * ca;
            self.corr_rr += (r * r - self.corr_rr) * ca;
            self.corr_lr += (l * r - self.corr_lr) * ca;

            // K-weighted energy accumulation (100ms hop slots)
            let kl = self.stage2.process(0, self.stage1.process(0, l as f64));
            let kr = self.stage2.process(1, self.stage1.process(1, r as f64));
            self.slot_accum += kl * kl + kr * kr;
            self.slot_count += 1;

            if self.slot_count >= self.slot_samples {
                let mean_sq = self.slot_accum / (self.slot_count as f64);
                self.slots[self.slot_idx] = mean_sq;
                self.slot_idx = (self.slot_idx + 1) % RING_100MS_SLOTS;
                self.slots_filled = (self.slots_filled + 1).min(RING_100MS_SLOTS);
                self.slot_accum = 0.0;
                self.slot_count = 0;

                // Momentary = last 4 slots (400 ms)
                let m_n = self.slots_filled.min(4);
                let mut m_sum = 0.0;
                for k in 0..m_n {
                    let idx = (self.slot_idx + RING_100MS_SLOTS - 1 - k) % RING_100MS_SLOTS;
                    m_sum += self.slots[idx];
                }
                let m_mean = m_sum / (m_n.max(1) as f64);
                self.momentary_lufs = Self::energy_to_lufs(m_mean);

                // Short-Term = last 30 slots (3.0 s)
                let st_n = self.slots_filled;
                let mut st_sum = 0.0;
                for k in 0..st_n {
                    let idx = (self.slot_idx + RING_100MS_SLOTS - 1 - k) % RING_100MS_SLOTS;
                    st_sum += self.slots[idx];
                }
                self.short_term_lufs = Self::energy_to_lufs(st_sum / (st_n.max(1) as f64));

                // Two-stage BS.1770-4 / EBU R128 integrated gating:
                // Stage 1: absolute gate (-70 LUFS) accumulated into a fixed 0.1 LU histogram.
                // Stage 2: re-gate all prior bins against -10 LU below the ungated mean.
                if self.slots_filled >= 4 && m_mean > 1e-12 {
                    let block_lufs = -0.691 + 10.0 * m_mean.log10();
                    if block_lufs > HIST_MIN_LUFS {
                        let bin = (((block_lufs - HIST_MIN_LUFS) / HIST_STEP_LU).floor() as isize)
                            .clamp(0, (HIST_BINS - 1) as isize)
                            as usize;
                        self.hist_counts[bin] = self.hist_counts[bin].saturating_add(1);
                        self.hist_energy[bin] += m_mean;
                        self.abs_energy_sum += m_mean;
                        self.abs_block_count += 1;

                        let ungated_mean = self.abs_energy_sum / (self.abs_block_count as f64);
                        // -10 LU in linear mean-square energy is exactly 10^(-10/10) = 0.1.
                        let rel_energy_thresh = ungated_mean * 0.1;
                        let mut gated_energy = 0.0f64;
                        let mut gated_count = 0u64;
                        // Indexed loop required: manifold-blood lowers this kernel without `.iter().zip()`.
                        #[allow(clippy::needless_range_loop)]
                        for b in 0..HIST_BINS {
                            let count = self.hist_counts[b];
                            let energy = self.hist_energy[b];
                            if count > 0 && energy > rel_energy_thresh * (count as f64) {
                                gated_energy += energy;
                                gated_count += count as u64;
                            }
                        }
                        if gated_count > 0 {
                            self.integrated_lufs =
                                Self::energy_to_lufs(gated_energy / (gated_count as f64));
                        } else {
                            self.integrated_lufs = -70.0;
                        }
                    }
                }
            }
        }

        self.peak_l = pk_l;
        self.peak_r = pk_r;
        let pk_max = pk_l.max(pk_r);
        let rms = (sq_sum / (frames.max(1) as f32)).sqrt();
        self.crest_db = if rms > 1e-6 && pk_max > 1e-6 {
            (20.0 * (pk_max / rms).log10()).clamp(0.0, 48.0)
        } else {
            0.0
        };
        let denom = (self.corr_ll * self.corr_rr).sqrt();
        self.correlation = if denom > 1e-9 {
            (self.corr_lr / denom).clamp(-1.0, 1.0)
        } else {
            1.0
        };
        self.true_peak_dbtp = if self.max_true_peak > 1e-6 {
            20.0 * self.max_true_peak.log10()
        } else {
            -120.0
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calibrated_1khz_0dbfs_stereo_sine_reads_near_minus_0_7_lufs_and_0_dbtp() {
        let mut meter = LoudnessMeter::new(48_000.0);
        let n = 48_000usize; // 1 second
        let mut s = vec![0.0f32; n];
        for (i, v) in s.iter_mut().enumerate() {
            *v = (2.0 * PI * 997.0 * i as f32 / 48_000.0).sin();
        }
        let mut ol = vec![0.0f32; n];
        let mut or = vec![0.0f32; n];
        meter.process_planar([&s, &s], [&mut ol, &mut or]);
        let mom = meter.meter(0).unwrap();
        let tp = meter.meter(3).unwrap();
        let corr = meter.meter(4).unwrap();
        // Two 0 dBFS 1 kHz sines: mean_sq = 0.5 + 0.5 = 1.0 -> -0.691 + K-weight(~+0.6dB) ≈ -0.1 LUFS
        assert!(
            mom > -1.5 && mom < 1.0,
            "expected calibrated 1 kHz stereo sine near -0.1 LUFS, got {mom}"
        );
        assert!(tp > -0.3 && tp < 0.3, "expected 0 dBTP true peak, got {tp}");
        assert!(
            (corr - 1.0).abs() < 0.02,
            "mono correlation should be +1.0, got {corr}"
        );
    }

    #[test]
    fn two_stage_integrated_gating_is_order_independent_for_quiet_then_loud() {
        let sr = 48_000.0_f32;
        let seg_len = 48_000usize * 10; // 10 seconds per passage
        let amp_m40 = 10.0_f32.powf(-40.0 / 20.0);
        let amp_m10 = 10.0_f32.powf(-10.0 / 20.0);
        let sine_m40: Vec<f32> = (0..seg_len)
            .map(|i| amp_m40 * (2.0 * PI * 1_000.0 * i as f32 / sr).sin())
            .collect();
        let sine_m10: Vec<f32> = (0..seg_len)
            .map(|i| amp_m10 * (2.0 * PI * 1_000.0 * i as f32 / sr).sin())
            .collect();
        let mut ol = vec![0.0f32; 4096];
        let mut or = vec![0.0f32; 4096];

        let run_seq = |first: &[f32], second: &[f32], ol: &mut [f32], or: &mut [f32]| -> f32 {
            let mut meter = LoudnessMeter::new(sr);
            for seg in [first, second] {
                for chunk in seg.chunks(4096) {
                    let n = chunk.len();
                    meter.process_planar([chunk, chunk], [&mut ol[..n], &mut or[..n]]);
                }
            }
            meter.meter(2).unwrap()
        };

        let quiet_then_loud = run_seq(&sine_m40, &sine_m10, &mut ol, &mut or);
        let loud_then_quiet = run_seq(&sine_m10, &sine_m40, &mut ol, &mut or);
        assert!(
            (quiet_then_loud - loud_then_quiet).abs() < 0.05,
            "two-stage gating must match regardless of passage order: quiet->loud={quiet_then_loud:.4} LUFS vs loud->quiet={loud_then_quiet:.4} LUFS"
        );
        assert!(
            (quiet_then_loud - (-10.10)).abs() < 0.25,
            "expected integrated loudness near -10.10 LUFS, got {quiet_then_loud:.4}"
        );
    }
}
