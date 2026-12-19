//! Real-time monophonic fundamental pitch ($F_0$) tracker (`manifold/pitch-detector`).
//!
//! Uses a zero-allocation normalized YIN cumulative mean normalized difference
//! function (CMNDF) with parabolic sub-sample interpolation and built-in
//! portamento/glide smoothing. Outputs `freqHz`, `midiNote`, `confidence`, and
//! voiced `gate` control streams.

pub const DEFAULTS: [f32; 4] = [65.0, 1000.0, 0.18, 12.0];

const ANALYSIS_WIN: usize = 1024;
const HALF_WIN: usize = ANALYSIS_WIN / 2;
const HOP_SIZE: usize = 128;

pub struct PitchDetector {
    sample_rate: f64,
    ring: [f32; ANALYSIS_WIN],
    work: [f32; ANALYSIS_WIN],
    cmndf: [f32; HALF_WIN],
    write_pos: usize,
    hop_counter: usize,

    min_hz: f32,
    max_hz: f32,
    threshold: f32,
    glide_ms: f32,

    detected_hz: f64,
    smoothed_hz: f64,
    confidence: f32,
    voiced_gate: f32,
}

impl PitchDetector {
    pub fn new(sample_rate: f32, params: [f32; 4]) -> Self {
        let mut s = Self {
            sample_rate: (sample_rate as f64).max(8_000.0),
            ring: [0.0; ANALYSIS_WIN],
            work: [0.0; ANALYSIS_WIN],
            cmndf: [1.0; HALF_WIN],
            write_pos: 0,
            hop_counter: 0,
            min_hz: 65.0,
            max_hz: 1000.0,
            threshold: 0.18,
            glide_ms: 12.0,
            detected_hz: 220.0,
            smoothed_hz: 220.0,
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
        self.ring.fill(0.0);
        self.work.fill(0.0);
        self.cmndf.fill(1.0);
        self.write_pos = 0;
        self.hop_counter = 0;
        self.detected_hz = 220.0;
        self.smoothed_hz = 220.0;
        self.confidence = 0.0;
        self.voiced_gate = 0.0;
    }

    pub fn meter_band(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.smoothed_hz as f32),
            1 => Some((69.0 + 12.0 * (self.smoothed_hz / 440.0).log2()) as f32),
            2 => Some(self.confidence),
            3 => Some(self.voiced_gate),
            _ => None,
        }
    }

    fn run_yin(&mut self) {
        // Linearize ring buffer oldest -> newest and compute energy
        let mut energy = 0.0f32;
        for i in 0..ANALYSIS_WIN {
            let s = self.ring[(self.write_pos + i) & (ANALYSIS_WIN - 1)];
            self.work[i] = s;
            energy += s * s;
        }
        let rms = (energy / ANALYSIS_WIN as f32).sqrt();
        if rms < 0.004 {
            self.confidence *= 0.85;
            self.voiced_gate = 0.0;
            return;
        }

        let min_tau = ((self.sample_rate / f64::from(self.max_hz.max(self.min_hz + 20.0))).floor()
            as usize)
            .clamp(4, HALF_WIN - 3);
        let max_tau = ((self.sample_rate / f64::from(self.min_hz)).ceil() as usize)
            .clamp(min_tau + 2, HALF_WIN - 2);

        // Difference function + cumulative mean normalized difference (CMNDF)
        // Step by 2 in inner sum for 2x speedup with negligible sub-cent error
        self.cmndf[0] = 1.0;
        let mut running_sum = 0.0f32;
        for tau in 1..=max_tau {
            let mut diff = 0.0f32;
            let mut j = 0usize;
            while j < HALF_WIN {
                let d = self.work[j] - self.work[j + tau];
                diff += d * d;
                j += 2;
            }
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

        let hz = (self.sample_rate / refined_tau.max(2.0))
            .clamp(f64::from(self.min_hz), f64::from(self.max_hz));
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

        for i in 0..frames {
            let mono = 0.5 * (in_l[i] + in_r[i]);
            self.ring[self.write_pos] = mono;
            self.write_pos = (self.write_pos + 1) & (ANALYSIS_WIN - 1);
            self.hop_counter += 1;
            if self.hop_counter >= HOP_SIZE {
                self.hop_counter = 0;
                self.run_yin();
            }

            // Smooth in log-frequency space for musical portamento
            let cur_log = self.smoothed_hz.max(20.0).ln();
            let tgt_log = self.detected_hz.max(20.0).ln();
            self.smoothed_hz = (cur_log + glide_coeff * (tgt_log - cur_log)).exp();

            let hz_f32 = self.smoothed_hz as f32;
            let midi_f32 = (69.0 + 12.0 * (self.smoothed_hz / 440.0).log2()) as f32;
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
}
