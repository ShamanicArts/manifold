//! Per-node signal analysis as control outputs: RMS level, peak level with
//! release, and a pitch estimate with its clarity. The pitch estimator is a
//! normalized square difference (McLeod) over a fixed window; its lag scan is
//! spread across blocks so the audio callback never spikes. All buffers are
//! allocated at construction.

pub const PARAM_COUNT: usize = 4;
/// RMS window ms, peak release ms, minimum pitch Hz, maximum pitch Hz.
pub const DEFAULTS: [f32; PARAM_COUNT] = [50.0, 300.0, 60.0, 2000.0];
const WINDOW: usize = 1024;
const HISTORY: usize = WINDOW * 2;
const LAGS_PER_FRAME: usize = 2;
const CLARITY_THRESHOLD: f32 = 0.7;
const LEVEL_FLOOR: f32 = 1e-4;

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let bounded = match id {
        0 => value.clamp(1.0, 2000.0),
        1 => value.clamp(1.0, 5000.0),
        2 => value.clamp(20.0, 5000.0),
        3 => value.clamp(20.0, 8000.0),
        _ => return false,
    };
    params[id as usize] = bounded;
    true
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AnalysisOutput {
    pub rms: f32,
    pub peak: f32,
    pub pitch: f32,
    pub clarity: f32,
}

pub struct SignalAnalysis {
    sample_rate: f32,
    params: [f32; PARAM_COUNT],
    mean_square: f32,
    peak: f32,
    history: Vec<f32>,
    write: usize,
    snapshot: Vec<f32>,
    nsdf: Vec<f32>,
    scan_lag: usize,
    scan_min: usize,
    scan_max: usize,
    since_snapshot: usize,
    pitch: f32,
    clarity: f32,
    last: AnalysisOutput,
}

impl SignalAnalysis {
    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let rate = if sample_rate > 1.0 {
            sample_rate
        } else {
            44_100.0
        };
        let mut bounded = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut bounded, id as u32, value);
        }
        let mut node = Self {
            sample_rate: rate,
            params: bounded,
            mean_square: 0.0,
            peak: 0.0,
            history: vec![0.0; HISTORY],
            write: 0,
            snapshot: vec![0.0; HISTORY],
            nsdf: vec![0.0; WINDOW + 1],
            scan_lag: 0,
            scan_min: 0,
            scan_max: 0,
            since_snapshot: 0,
            pitch: 0.0,
            clarity: 0.0,
            last: AnalysisOutput::default(),
        };
        node.start_scan();
        node
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.params.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.params, id, value)
    }

    pub fn reset(&mut self) {
        self.mean_square = 0.0;
        self.peak = 0.0;
        self.history.fill(0.0);
        self.write = 0;
        self.pitch = 0.0;
        self.clarity = 0.0;
        self.last = AnalysisOutput::default();
        self.start_scan();
    }

    fn lag_range(&self) -> (usize, usize) {
        let low = self.params[2].min(self.params[3]).max(1.0);
        let high = self.params[2].max(self.params[3]).max(low);
        let max_allowed = WINDOW.saturating_sub(1);
        let min_lag =
            ((self.sample_rate / high).floor() as usize).clamp(2, max_allowed.saturating_sub(1));
        let max_lag = ((self.sample_rate / low).ceil() as usize).clamp(min_lag + 1, max_allowed);
        (min_lag, max_lag)
    }

    fn start_scan(&mut self) {
        // Freeze the most recent 2·WINDOW samples in chronological order.
        for i in 0..HISTORY {
            self.snapshot[i] = self.history[(self.write + i) % HISTORY];
        }
        let (min_lag, max_lag) = self.lag_range();
        self.scan_min = min_lag;
        self.scan_max = max_lag;
        self.scan_lag = min_lag;
        self.since_snapshot = 0;
        self.nsdf.fill(0.0);
    }

    fn scan(&mut self, budget: usize) {
        let base = HISTORY - WINDOW - self.scan_max;
        for _ in 0..budget {
            if self.scan_lag > self.scan_max {
                self.finish_scan();
                self.start_scan();
                return;
            }
            let lag = self.scan_lag;
            let mut cross = 0.0f32;
            let mut energy = 0.0f32;
            let window = &self.snapshot[base..base + WINDOW + self.scan_max];
            for i in 0..WINDOW {
                let a = window[i];
                let b = window[i + lag];
                cross += a * b;
                energy += a * a + b * b;
            }
            self.nsdf[lag] = if energy > 1e-12 {
                2.0 * cross / energy
            } else {
                0.0
            };
            self.scan_lag += 1;
        }
    }

    fn finish_scan(&mut self) {
        // McLeod key-maximum pick: the first local maximum above a fraction of
        // the highest maximum, refined by parabolic interpolation.
        let (min_lag, max_lag) = (self.scan_min, self.scan_max);
        let mut best_value = 0.0f32;
        let mut candidate: Option<(usize, f32)> = None;
        let mut lag = min_lag + 1;
        while lag < max_lag {
            let value = self.nsdf[lag];
            if value > self.nsdf[lag - 1] && value >= self.nsdf[lag + 1] && value > 0.0 {
                best_value = best_value.max(value);
                if candidate.is_none() && value >= 0.9 * best_value.max(CLARITY_THRESHOLD) {
                    candidate = Some((lag, value));
                }
                if let Some((_, taken)) = candidate
                    && value > taken
                    && value >= 0.9 * best_value
                    && candidate.map(|c| c.1) < Some(0.9 * value)
                {
                    candidate = Some((lag, value));
                }
            }
            lag += 1;
        }
        match candidate {
            Some((lag, value))
                if value >= CLARITY_THRESHOLD && self.mean_square > LEVEL_FLOOR * LEVEL_FLOOR =>
            {
                let left = self.nsdf[lag - 1];
                let right = self.nsdf[lag + 1];
                let denominator = left - 2.0 * value + right;
                let offset = if denominator.abs() > 1e-9 {
                    (0.5 * (left - right) / denominator).clamp(-1.0, 1.0)
                } else {
                    0.0
                };
                self.pitch = self.sample_rate / (lag as f32 + offset);
                self.clarity = value.clamp(0.0, 1.0);
            }
            _ => {
                self.pitch = 0.0;
                self.clarity = 0.0;
            }
        }
    }

    pub fn process_sample(&mut self, input: [f32; 2]) -> AnalysisOutput {
        let l = if input[0].is_finite() { input[0] } else { 0.0 };
        let r = if input[1].is_finite() { input[1] } else { 0.0 };
        let mono = 0.5 * (l + r);
        self.history[self.write] = mono;
        self.write = (self.write + 1) % HISTORY;
        let rms_coefficient = 1.0 - (-1.0 / (self.params[0] * 0.001 * self.sample_rate)).exp();
        self.mean_square += (0.5 * (l * l + r * r) - self.mean_square) * rms_coefficient;
        let instantaneous = l.abs().max(r.abs());
        if instantaneous >= self.peak {
            self.peak = instantaneous;
        } else {
            let release = (-1.0 / (self.params[1] * 0.001 * self.sample_rate)).exp();
            self.peak *= release;
        }
        self.since_snapshot += 1;
        self.scan(LAGS_PER_FRAME);
        self.last = AnalysisOutput {
            rms: self.mean_square.max(0.0).sqrt(),
            peak: self.peak,
            pitch: self.pitch,
            clarity: self.clarity,
        };
        self.last
    }

    pub fn last(&self) -> AnalysisOutput {
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn run(frequency: f64, amplitude: f32, frames: usize) -> AnalysisOutput {
        let rate = 48_000.0;
        let mut analysis = SignalAnalysis::new(rate, DEFAULTS);
        let mut out = AnalysisOutput::default();
        for n in 0..frames {
            let x = amplitude * (TAU * frequency * n as f64 / rate as f64).sin() as f32;
            out = analysis.process_sample([x, x]);
        }
        out
    }

    #[test]
    fn measures_rms_peak_and_pitch_of_a_sine() {
        let out = run(220.0, 0.5, 48_000);
        assert!(
            (out.rms - 0.5 / 2f32.sqrt()).abs() < 0.02,
            "rms {}",
            out.rms
        );
        assert!((out.peak - 0.5).abs() < 0.02, "peak {}", out.peak);
        assert!((out.pitch - 220.0).abs() < 1.0, "pitch {}", out.pitch);
        assert!(out.clarity > 0.9, "clarity {}", out.clarity);
    }

    #[test]
    fn higher_pitch_is_tracked_and_silence_is_unvoiced() {
        let out = run(1000.0, 0.3, 48_000);
        assert!((out.pitch - 1000.0).abs() < 5.0, "pitch {}", out.pitch);
        let silent = run(440.0, 0.0, 48_000);
        assert_eq!(silent.pitch, 0.0);
        assert_eq!(silent.clarity, 0.0);
        assert!(silent.rms < 1e-6);
    }

    #[test]
    fn peak_releases_after_the_signal_stops() {
        let mut analysis = SignalAnalysis::new(48_000.0, [50.0, 100.0, 60.0, 2000.0]);
        for _ in 0..100 {
            analysis.process_sample([1.0, -1.0]);
        }
        assert!((analysis.last().peak - 1.0).abs() < 1e-6);
        for _ in 0..48_000 {
            analysis.process_sample([0.0, 0.0]);
        }
        assert!(analysis.last().peak < 1e-3);
    }

    #[test]
    fn low_max_pitch_at_high_sample_rate_never_underflows() {
        for sr in [22_050.0, 48_000.0, 96_000.0, 192_000.0] {
            let mut analysis = SignalAnalysis::new(sr, [20.0, 100.0, 20.0, 100.0]);
            for n in 0..4096 {
                let x = 0.4 * (TAU * 60.0 * n as f64 / sr as f64).sin() as f32;
                let out = analysis.process_sample([x, x]);
                assert!(out.rms.is_finite());
                assert!(out.peak.is_finite());
                assert!(out.pitch.is_finite());
                assert!(out.clarity.is_finite());
            }
        }
    }
}
