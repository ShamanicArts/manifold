//! Real-time-safe duplex round-trip latency calibration.
//!
//! [`DuplexLatencyPing`] emits a deterministic maximal-length-sequence (MLS)
//! probe once during calibration, captures the duplex return path into a
//! preallocated buffer, and analyzes normalized cross-correlation off the
//! audio thread. A 256-sample MLS probe keeps zero-allocation audio callbacks
//! and a sharp correlation peak even through attenuated, noisy, or
//! polarity-inverted analog loopbacks.

/// Length of the deterministic LFSR MLS probe.
pub const PROBE_LEN: usize = 256;

const MIN_PEAK_CORRELATION: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PingResult {
    pub round_trip_frames: usize,
    pub peak_correlation: f32,
    pub polarity_inverted: bool,
    pub snr_db: f32,
}

fn build_mls_probe() -> Box<[f32]> {
    let mut probe = vec![0.0f32; PROBE_LEN];
    let mut state: u8 = 0xFF;
    for slot in &mut probe {
        let bit = state & 1;
        *slot = if bit != 0 { 1.0 } else { -1.0 };
        // Primitive degree-8 polynomial x^8 + x^4 + x^3 + x^2 + 1 (period 255).
        let feedback = (state ^ (state >> 2) ^ (state >> 3) ^ (state >> 4)) & 1;
        state = (state >> 1) | (feedback << 7);
    }
    probe.into_boxed_slice()
}

/// Duplex latency probe generator + capture + off-thread correlation analyzer.
pub struct DuplexLatencyPing {
    max_search_frames: usize,
    probe: Box<[f32]>,
    capture: Box<[f32]>,
    capture_filled: usize,
    output_frame: usize,
    input_frame: usize,
    pipeline_shift: Option<usize>,
}

impl DuplexLatencyPing {
    /// Allocate the MLS probe and capture buffer for delays up to
    /// `max_search_frames`. The duplex callback's block scheduling alignment is
    /// the length of the first `process_block` call; `round_trip_frames` reports
    /// latency beyond that inherent one-block pipeline alignment.
    pub fn new(max_search_frames: usize) -> Self {
        let capture_len = max_search_frames + PROBE_LEN;
        Self {
            max_search_frames,
            probe: build_mls_probe(),
            capture: vec![0.0; capture_len].into_boxed_slice(),
            capture_filled: 0,
            output_frame: 0,
            input_frame: 0,
            pipeline_shift: None,
        }
    }

    pub fn max_search_frames(&self) -> usize {
        self.max_search_frames
    }

    pub fn probe(&self) -> &[f32] {
        &self.probe
    }

    pub fn capture_filled_frames(&self) -> usize {
        self.capture_filled
    }

    /// Filled portion of the captured duplex return buffer (`0..capture_filled`).
    pub fn capture_samples(&self) -> &[f32] {
        &self.capture[..self.capture_filled]
    }

    pub fn is_capture_complete(&self) -> bool {
        self.capture_filled >= self.capture.len()
    }

    /// Reset calibration state and buffers without allocating.
    pub fn reset(&mut self) {
        self.capture.fill(0.0);
        self.capture_filled = 0;
        self.output_frame = 0;
        self.input_frame = 0;
        self.pipeline_shift = None;
    }

    /// Audio-thread callback path: mix the MLS probe into `output` once and
    /// copy the duplex `input` into the preallocated capture buffer.
    /// Strictly zero-allocation, zero-lock, and panic-free.
    pub fn process_block(&mut self, input: &[f32], output: &mut [f32]) {
        if self.pipeline_shift.is_none() && !output.is_empty() {
            self.pipeline_shift = Some(self.input_frame.saturating_add(input.len()));
        }
        for (index, sample) in output.iter_mut().enumerate() {
            let global = self.output_frame.saturating_add(index);
            if global < PROBE_LEN {
                *sample += self.probe[global];
            }
        }
        if let Some(shift) = self.pipeline_shift {
            let capture_len = self.capture.len();
            for (index, &sample) in input.iter().enumerate() {
                let Some(global) = self.input_frame.checked_add(index) else {
                    break;
                };
                if let Some(position) = global.checked_sub(shift)
                    && position < capture_len
                {
                    self.capture[position] = sample;
                    let end = position + 1;
                    if end > self.capture_filled {
                        self.capture_filled = end;
                    }
                }
            }
        }
        self.output_frame = self.output_frame.saturating_add(output.len());
        self.input_frame = self.input_frame.saturating_add(input.len());
    }

    /// Off-audio normalized cross-correlation over `0..=max_search_frames`.
    /// Returns `None` for silence or uncorrelated noise below the peak threshold.
    pub fn analyze(&self) -> Option<PingResult> {
        if self.capture_filled < PROBE_LEN {
            return None;
        }
        let probe = &self.probe;
        let probe_energy: f64 = probe
            .iter()
            .map(|sample| {
                let value = *sample as f64;
                value * value
            })
            .sum();
        if probe_energy <= 0.0 {
            return None;
        }
        let max_lag = self
            .max_search_frames
            .min(self.capture.len().saturating_sub(PROBE_LEN));
        let mut best_abs = 0.0f64;
        let mut best_dot = 0.0f64;
        let mut best_energy = 0.0f64;
        let mut best_lag = 0usize;
        for lag in 0..=max_lag {
            let window_end = lag + PROBE_LEN;
            if window_end > self.capture.len() || window_end > self.capture_filled {
                break;
            }
            let window = &self.capture[lag..window_end];
            let mut dot = 0.0f64;
            let mut energy = 0.0f64;
            let mut finite = true;
            for (template, captured) in probe.iter().zip(window.iter()) {
                if !captured.is_finite() {
                    finite = false;
                    break;
                }
                let template = *template as f64;
                let captured = *captured as f64;
                dot += template * captured;
                energy += captured * captured;
            }
            if !finite || energy <= 1e-20 {
                continue;
            }
            let correlation = dot / (probe_energy * energy).sqrt();
            let magnitude = correlation.abs();
            if magnitude > best_abs {
                best_abs = magnitude;
                best_dot = dot;
                best_energy = energy;
                best_lag = lag;
            }
        }
        if best_abs < MIN_PEAK_CORRELATION as f64 || best_energy <= 1e-20 {
            return None;
        }
        let gain = best_dot / probe_energy;
        let signal_energy = gain * gain * probe_energy;
        let noise_energy = (best_energy - signal_energy).max(0.0);
        let snr_db = if noise_energy <= best_energy * 1e-12 {
            120.0
        } else {
            (10.0 * (signal_energy / noise_energy).max(1e-12).log10()).clamp(-120.0, 120.0)
        };
        Some(PingResult {
            round_trip_frames: best_lag,
            peak_correlation: best_abs.min(1.0) as f32,
            polarity_inverted: best_dot < 0.0,
            snr_db: snr_db as f32,
        })
    }

    /// Compute the signed normalized cross-correlation curve at every lag
    /// `0..=max_lag` (clamped to `out.len()` and captured length) without
    /// heap allocation. Uses the exact same normalized inner product as
    /// [`Self::analyze`]. Returns the number of lag samples written into `out`.
    pub fn correlation_curve(&self, max_lag: usize, out: &mut [f32]) -> usize {
        if self.capture_filled < PROBE_LEN || out.is_empty() {
            return 0;
        }
        let probe = &self.probe;
        let probe_energy: f64 = probe
            .iter()
            .map(|sample| {
                let value = *sample as f64;
                value * value
            })
            .sum();
        if probe_energy <= 0.0 {
            return 0;
        }
        let available_lags = self
            .capture_filled
            .min(self.capture.len())
            .saturating_sub(PROBE_LEN)
            .min(self.max_search_frames)
            .min(max_lag);
        let count = (available_lags + 1).min(out.len());
        for (lag, dst) in out[..count].iter_mut().enumerate() {
            let window = &self.capture[lag..lag + PROBE_LEN];
            let mut dot = 0.0f64;
            let mut energy = 0.0f64;
            let mut finite = true;
            for (template, captured) in probe.iter().zip(window.iter()) {
                if !captured.is_finite() {
                    finite = false;
                    break;
                }
                let t = *template as f64;
                let c = *captured as f64;
                dot += t * c;
                energy += c * c;
            }
            *dst = if !finite || energy <= 1e-20 {
                0.0
            } else {
                (dot / (probe_energy * energy).sqrt()).clamp(-1.0, 1.0) as f32
            };
        }
        count
    }
}

/// Converts measured duplex latency into recording alignment and hardware-insert
/// compensation values for host recording and `ExecutionPlan` PDC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordingOffsetCompensator {
    pub measured_round_trip_frames: usize,
    pub driver_input_latency_frames: u32,
    pub driver_output_latency_frames: u32,
    pub graph_pdc_frames: usize,
}

impl RecordingOffsetCompensator {
    pub fn new(
        measured_round_trip_frames: usize,
        driver_input_latency_frames: u32,
        driver_output_latency_frames: u32,
        graph_pdc_frames: usize,
    ) -> Self {
        Self {
            measured_round_trip_frames,
            driver_input_latency_frames,
            driver_output_latency_frames,
            graph_pdc_frames,
        }
    }

    pub fn from_ping(
        result: &PingResult,
        driver_input_latency_frames: u32,
        driver_output_latency_frames: u32,
        graph_pdc_frames: usize,
    ) -> Self {
        Self::new(
            result.round_trip_frames,
            driver_input_latency_frames,
            driver_output_latency_frames,
            graph_pdc_frames,
        )
    }

    pub fn known_driver_latency_frames(&self) -> usize {
        (self.driver_input_latency_frames as usize)
            .saturating_add(self.driver_output_latency_frames as usize)
    }

    pub fn known_latency_frames(&self) -> usize {
        self.known_driver_latency_frames()
            .saturating_add(self.graph_pdc_frames)
    }

    /// Signed recording alignment offset: measured round trip minus known
    /// driver latency and graph PDC. Positive means the recording must be
    /// advanced; negative means it was already delayed past the measured loop.
    pub fn recording_alignment_offset_frames(&self) -> i64 {
        let measured = self.measured_round_trip_frames as i128;
        let known = self.known_latency_frames() as i128;
        (measured - known).clamp(i64::MIN as i128, i64::MAX as i128) as i64
    }

    /// Non-negative recording advance in frames.
    pub fn recording_alignment_frames(&self) -> usize {
        self.recording_alignment_offset_frames().max(0) as usize
    }

    /// Residual hardware-insert delay that must be compensated in the graph.
    pub fn hardware_insert_pdc_frames(&self) -> usize {
        self.recording_alignment_frames()
    }

    /// Total PDC frames to publish to `ExecutionPlan` for the hardware insert.
    pub fn execution_plan_pdc_frames(&self) -> usize {
        self.graph_pdc_frames
            .saturating_add(self.hardware_insert_pdc_frames())
    }
}
