//! Real-time monophonic fundamental pitch ($F_0$) tracker (`manifold/pitch-detector`).
//!
//! Uses a zero-allocation normalized YIN cumulative mean normalized difference
//! function (CMNDF) with parabolic sub-sample interpolation and built-in
//! portamento/glide smoothing. Analysis runs near 24 kHz, which fits the longest
//! period `minHz` can ask for (40 Hz) in the window. Outputs `freqHz`, `midiNote`, `confidence`, and
//! voiced `gate` control streams.

pub const DEFAULTS: [f32; 4] = [65.0, 1000.0, 0.18, 12.0];

/// Longest period searched and number of samples compared, at the analysis rate.
const MAX_PERIOD: usize = 640;
const COMPARED: usize = 512;
const HISTORY: usize = MAX_PERIOD + COMPARED;
/// Analysis-rate hop size (~2.67 ms at 24 kHz analysis rate, constant in time across sample rates).
const ANALYSIS_HOP: usize = 64;
const REFERENCE_HZ: f64 = 440.0;

pub struct PitchDetector {
    sample_rate: f64,
    /// Input samples per analysis sample, and the filter that makes that safe.
    decimation: usize,
    skipped: usize,
    low_pass: [f32; 4],
    low_pass_gain: f32,
    history: [f32; HISTORY],
    cmndf: [f32; MAX_PERIOD + 1],
    /// Analysis samples gathered since the last hop.
    pending: [f32; ANALYSIS_HOP + 1],
    filled: usize,

    min_hz: f32,
    max_hz: f32,
    threshold: f32,
    glide_ms: f32,

    detected_hz: f64,
    /// Output pitch in octaves from 440 Hz: gliding is linear in pitch.
    octaves: f64,
    confidence: f32,
    voiced_gate: f32,
}

/// Sum of squared differences, in lanes the compiler can vectorise.
fn squared_difference(a: &[f32], b: &[f32]) -> f32 {
    let mut lanes = [0.0f32; 8];
    for (a, b) in a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0) {
        for lane in 0..8 {
            let difference = a[lane] - b[lane];
            lanes[lane] += difference * difference;
        }
    }
    lanes.iter().sum()
}

impl PitchDetector {
    pub fn new(sample_rate: f32, params: [f32; 4]) -> Self {
        let sample_rate = (sample_rate as f64).max(8_000.0);
        // Ceiling guarantees `analysis_rate = sample_rate / decimation <= 24 kHz`
        // for every sample rate (including 32..36, 44.1, 48, 88.2, 96, 176.4, 192 kHz),
        // so the full 40 Hz..2000 Hz range always fits inside `MAX_PERIOD = 640`.
        let decimation = ((sample_rate / 24_000.0).ceil() as usize).max(1);
        let analysis_rate = sample_rate / decimation as f64;
        let lpf_hz = (0.22 * analysis_rate).min(5_000.0);
        let mut s = Self {
            sample_rate,
            decimation,
            skipped: 0,
            low_pass: [0.0; 4],
            low_pass_gain: if decimation == 1 {
                1.0
            } else {
                // Four poles below analysis Nyquist: the fundamental and defining
                // partials pass while higher content is attenuated before decimation.
                (1.0 - (-std::f64::consts::TAU * lpf_hz / sample_rate).exp()) as f32
            },
            history: [0.0; HISTORY],
            cmndf: [1.0; MAX_PERIOD + 1],
            pending: [0.0; ANALYSIS_HOP + 1],
            filled: 0,
            min_hz: 65.0,
            max_hz: 1000.0,
            threshold: 0.18,
            glide_ms: 12.0,
            detected_hz: 220.0,
            octaves: -1.0,
            confidence: 0.0,
            voiced_gate: 0.0,
        };
        for (id, &v) in params.iter().enumerate() {
            s.set_parameter(id as u32, v);
        }
        s
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => {
                self.min_hz = value.clamp(40.0, 300.0);
                true
            }
            1 => {
                self.max_hz = value.clamp(200.0, 2000.0);
                true
            }
            2 => {
                self.threshold = value.clamp(0.05, 0.5);
                true
            }
            3 => {
                self.glide_ms = value.clamp(0.0, 500.0);
                true
            }
            _ => false,
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.min_hz),
            1 => Some(self.max_hz),
            2 => Some(self.threshold),
            3 => Some(self.glide_ms),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        self.history.fill(0.0);
        self.cmndf.fill(1.0);
        self.low_pass = [0.0; 4];
        self.skipped = 0;
        self.filled = 0;
        self.detected_hz = 220.0;
        self.octaves = -1.0;
        self.confidence = 0.0;
        self.voiced_gate = 0.0;
    }

    pub fn meter_band(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some((REFERENCE_HZ * self.octaves.exp2()) as f32),
            1 => Some((69.0 + 12.0 * self.octaves) as f32),
            2 => Some(self.confidence),
            3 => Some(self.voiced_gate),
            _ => None,
        }
    }

    /// Band-limit, thin out and queue one input sample for the next analysis.
    #[inline(always)]
    fn feed(&mut self, sample: f32) {
        let mut value = sample;
        for stage in &mut self.low_pass {
            *stage += (value - *stage) * self.low_pass_gain;
            value = *stage;
        }
        self.pending[self.filled] = value;
        self.skipped += 1;
        if self.skipped >= self.decimation {
            self.skipped = 0;
            self.filled += 1;
        }
    }

    fn run_yin(&mut self) {
        self.history.copy_within(self.filled.., 0);
        let end = HISTORY - self.filled;
        self.history[end..].copy_from_slice(&self.pending[..self.filled]);
        self.filled = 0;

        let (recent, delayed) = self.history.split_at(COMPARED);
        let energy: f32 = recent.iter().chain(delayed).map(|s| s * s).sum();
        let rms = (energy / HISTORY as f32).sqrt();
        if rms < 0.004 {
            self.confidence *= 0.85;
            self.voiced_gate = 0.0;
            return;
        }

        let lo = f64::from(self.min_hz.min(self.max_hz));
        let hi = f64::from(self.min_hz.max(self.max_hz));
        let rate = self.sample_rate / self.decimation as f64;
        let min_tau = ((rate / hi.max(lo + 20.0)).floor() as usize)
            // One lag of margin, so a pitch at the limit still gets interpolated.
            .saturating_sub(1)
            .clamp(4, MAX_PERIOD - 3);
        let max_tau = (((rate / lo).ceil() as usize) + 1).clamp(min_tau + 2, MAX_PERIOD - 1);

        // Difference function + cumulative mean normalized difference (CMNDF)
        self.cmndf[0] = 1.0;
        let mut running_sum = 0.0f32;
        for tau in 1..=max_tau {
            let diff = squared_difference(
                &self.history[..COMPARED],
                &self.history[tau..tau + COMPARED],
            );
            running_sum += diff;
            self.cmndf[tau] = if running_sum > 1e-12 {
                diff * (tau as f32) / running_sum
            } else {
                1.0
            };
        }

        // First local minimum below threshold (prevents octave errors)
        let mut best_tau = 0usize;
        let mut tau = min_tau;
        while tau <= max_tau {
            if self.cmndf[tau] < self.threshold {
                while tau < max_tau && self.cmndf[tau + 1] < self.cmndf[tau] {
                    tau += 1;
                }
                best_tau = tau;
                break;
            }
            tau += 1;
        }

        // Fallback: global minimum if above threshold
        if best_tau == 0 {
            let mut min_val = f32::MAX;
            for (t, &val) in self
                .cmndf
                .iter()
                .enumerate()
                .take(max_tau + 1)
                .skip(min_tau)
            {
                if val < min_val {
                    min_val = val;
                    best_tau = t;
                }
            }
            if min_val > 0.45 {
                self.confidence = (1.0 - min_val).clamp(0.0, 1.0);
                self.voiced_gate = 0.0;
                return;
            }
        }

        // Parabolic interpolation around best_tau
        let refined_tau = if best_tau > min_tau && best_tau < max_tau {
            let s0 = self.cmndf[best_tau - 1];
            let s1 = self.cmndf[best_tau];
            let s2 = self.cmndf[best_tau + 1];
            let denom = 2.0 * (2.0 * s1 - s2 - s0);
            if denom.abs() > 1e-9 {
                best_tau as f64 + f64::from((s2 - s0) / denom).clamp(-0.5, 0.5)
            } else {
                best_tau as f64
            }
        } else {
            best_tau as f64
        };

        let hz = (rate / refined_tau.max(2.0)).clamp(lo, hi);
        self.detected_hz = hz;
        self.confidence = (1.0 - self.cmndf[best_tau]).clamp(0.0, 1.0);
        self.voiced_gate = if self.confidence > 0.55 { 1.0 } else { 0.0 };
    }

    pub fn process_block(
        &mut self,
        input: &[&[f32]],
        mut freq_out: Option<&mut [f32]>,
        mut midi_out: Option<&mut [f32]>,
        mut conf_out: Option<&mut [f32]>,
        mut gate_out: Option<&mut [f32]>,
    ) {
        let frames = input.first().map_or(0, |c| c.len());
        if frames == 0 {
            return;
        }
        let in_l = input[0];
        let in_r = if input.len() > 1 { input[1] } else { input[0] };

        let glide_coeff = if self.glide_ms <= 0.1 {
            1.0
        } else {
            1.0 - (-1.0 / (f64::from(self.glide_ms) * 0.001 * self.sample_rate)).exp()
        };

        let mut target = (self.detected_hz / REFERENCE_HZ).log2();
        for i in 0..frames {
            let mono = 0.5 * (in_l[i] + in_r[i]);
            self.feed(if mono.is_finite() { mono } else { 0.0 });
            if self.filled >= ANALYSIS_HOP {
                self.run_yin();
                target = (self.detected_hz / REFERENCE_HZ).log2();
            }

            self.octaves += glide_coeff * (target - self.octaves);
            let hz_f32 =
                REFERENCE_HZ as f32 * manifold_node::dsp_math::fast_exp2(self.octaves as f32);
            let midi_f32 = (69.0 + 12.0 * self.octaves) as f32;
            if let Some(ref mut out) = freq_out
                && i < out.len()
            {
                out[i] = hz_f32;
            }
            if let Some(ref mut out) = midi_out
                && i < out.len()
            {
                out[i] = midi_f32;
            }
            if let Some(ref mut out) = conf_out
                && i < out.len()
            {
                out[i] = self.confidence;
            }
            if let Some(ref mut out) = gate_out
                && i < out.len()
            {
                out[i] = self.voiced_gate;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yin_tracks_220_and_440_hz_accurately() {
        let sr = 48_000.0;
        let mut pd = PitchDetector::new(sr, [65.0, 1000.0, 0.18, 2.0]);
        for &(target_hz, expect_midi) in &[(220.0f32, 57.0f32), (440.0f32, 69.0f32)] {
            pd.reset();
            let frames = 4096;
            let sig: Vec<f32> = (0..frames)
                .map(|i| (2.0 * std::f32::consts::PI * target_hz * i as f32 / sr).sin() * 0.5)
                .collect();
            let mut f_out = vec![0.0f32; frames];
            let mut m_out = vec![0.0f32; frames];
            let mut c_out = vec![0.0f32; frames];
            let mut g_out = vec![0.0f32; frames];
            pd.process_block(
                &[&sig],
                Some(&mut f_out),
                Some(&mut m_out),
                Some(&mut c_out),
                Some(&mut g_out),
            );
            let final_hz = f_out[frames - 1];
            let final_midi = m_out[frames - 1];
            assert!(
                (final_hz - target_hz).abs() < 4.0,
                "expected ~{target_hz} Hz, got {final_hz} Hz"
            );
            assert!(
                (final_midi - expect_midi).abs() < 0.25,
                "expected MIDI ~{expect_midi}, got {final_midi}"
            );
            assert!(g_out[frames - 1] > 0.5, "expected voiced gate high");
        }
    }

    #[test]
    fn tracks_every_register_within_five_cents() {
        for sample_rate in [44_100.0f32, 48_000.0, 96_000.0] {
            for hz in [41.2f32, 55.0, 82.4, 146.8, 440.0, 987.8] {
                let mut node = PitchDetector::new(sample_rate, [40.0, 1000.0, 0.18, 2.0]);
                // 120 ms (>2.5x the 48 ms YIN analysis window and 60x the 2 ms glide).
                let frames = (sample_rate * 0.12) as usize;
                let saw: Vec<f32> = (0..frames)
                    .map(|i| {
                        let phase = std::f32::consts::TAU * hz * i as f32 / sample_rate;
                        (1..=6)
                            .map(|k| (phase * k as f32).sin() / k as f32)
                            .sum::<f32>()
                            * 0.3
                    })
                    .collect();
                node.process_block(&[&saw], None, None, None, None);
                let found = node.meter_band(0).unwrap();
                let cents = 1200.0 * (found / hz).log2();
                assert!(
                    cents.abs() < 5.0,
                    "{hz} Hz at {sample_rate}: {found}, {cents} cents"
                );
                assert_eq!(node.meter_band(3), Some(1.0));
            }
        }
    }

    #[test]
    fn inverted_min_max_hz_does_not_panic_at_48k_and_192k() {
        for sample_rate in [48_000.0f32, 192_000.0] {
            for (min_hz, max_hz) in [(250.0f32, 200.0f32), (250.0, 250.0)] {
                let mut pd = PitchDetector::new(sample_rate, [min_hz, max_hz, 0.18, 2.0]);
                let frames = 8192;
                let sig: Vec<f32> = (0..frames)
                    .map(|i| (std::f32::consts::TAU * 220.0 * i as f32 / sample_rate).sin() * 0.5)
                    .collect();
                let mut f_out = vec![0.0f32; frames];
                let mut m_out = vec![0.0f32; frames];
                let mut c_out = vec![0.0f32; frames];
                let mut g_out = vec![0.0f32; frames];
                pd.process_block(
                    &[&sig],
                    Some(&mut f_out),
                    Some(&mut m_out),
                    Some(&mut c_out),
                    Some(&mut g_out),
                );
                assert!(f_out.iter().all(|v| v.is_finite()));
                assert!(m_out.iter().all(|v| v.is_finite()));
                assert!(c_out.iter().all(|v| v.is_finite()));
                assert!(g_out.iter().all(|v| v.is_finite()));
                let lo = min_hz.min(max_hz);
                let hi = min_hz.max(max_hz);
                assert!(
                    (lo - 1.0..=hi + 1.0).contains(&f_out[frames - 1]),
                    "sr={sample_rate}, range=({min_hz}, {max_hz}), got {}",
                    f_out[frames - 1]
                );
            }
        }
    }

    #[test]
    fn low_pitches_detect_accurately_across_44k_48k_96k_and_192k() {
        for sample_rate in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
            for target_hz in [40.0f32, 55.0, 82.4, 440.0] {
                let mut pd = PitchDetector::new(sample_rate, [40.0, 1000.0, 0.18, 0.0]);
                // 120 ms steady sinusoid at amplitude 0.5 (>2.5x the 48 ms YIN window).
                let frames = (sample_rate * 0.12) as usize;
                let sig: Vec<f32> = (0..frames)
                    .map(|i| {
                        (std::f32::consts::TAU * target_hz * i as f32 / sample_rate).sin() * 0.5
                    })
                    .collect();
                pd.process_block(&[&sig], None, None, None, None);
                let found = pd.meter_band(0).unwrap();
                let gate = pd.meter_band(3).unwrap();
                let cents = 1200.0 * (found / target_hz).log2();
                assert!(
                    cents.abs() < 5.0,
                    "sr={sample_rate}, target={target_hz} Hz: got {found:.3} Hz ({cents:+.2} cents)"
                );
                assert!(
                    gate > 0.5,
                    "sr={sample_rate}, target={target_hz} Hz: expected voiced gate high, got {gate}"
                );
            }
        }
    }
}
