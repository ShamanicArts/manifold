use std::sync::{Arc, Mutex};

use manifold_io::{
    AudioIoBackend, AudioStreamConfig, DuplexLatencyPing, LoopbackAudioBackend, PingResult,
    RecordingOffsetCompensator,
};

struct ProbePath {
    ping: DuplexLatencyPing,
    gain: f32,
    noise_amplitude: f32,
    noise_state: u32,
    scratch: Vec<f32>,
}

impl ProbePath {
    fn new(
        max_search_frames: usize,
        buffer_frames: usize,
        gain: f32,
        noise_amplitude: f32,
    ) -> Self {
        Self {
            ping: DuplexLatencyPing::new(max_search_frames),
            gain,
            noise_amplitude,
            noise_state: 0x9E37_79B9,
            scratch: vec![0.0; buffer_frames],
        }
    }

    fn step(&mut self, input: &[f32], output: &mut [f32]) {
        let Self {
            ping,
            gain,
            noise_amplitude,
            noise_state,
            scratch,
        } = self;
        for (slot, &sample) in scratch.iter_mut().zip(input.iter()) {
            let noise = if *noise_amplitude > 0.0 {
                *noise_state ^= *noise_state << 13;
                *noise_state ^= *noise_state >> 17;
                *noise_state ^= *noise_state << 5;
                let unit = (*noise_state as f32 / u32::MAX as f32) * 2.0 - 1.0;
                unit * *noise_amplitude
            } else {
                0.0
            };
            *slot = *gain * sample + noise;
        }
        let frames = input.len().min(output.len());
        ping.process_block(&scratch[..frames], &mut output[..frames]);
    }
}

fn run_ping(delay: usize, gain: f32, noise_amplitude: f32) -> Option<PingResult> {
    let max_search = 2048usize;
    let buffer_frames = 128usize;
    let path = Arc::new(Mutex::new(ProbePath::new(
        max_search,
        buffer_frames,
        gain,
        noise_amplitude,
    )));
    let callback_path = path.clone();
    let config = AudioStreamConfig {
        device_id: "loopback-duplex".to_string(),
        sample_rate: 48_000,
        buffer_frames,
        input_channels: 1,
        output_channels: 1,
    };
    let mut backend = LoopbackAudioBackend::new(delay);
    let mut handle = backend
        .open_duplex(
            config,
            Box::new(move |inputs, outputs, frames| {
                let mut guard = callback_path.lock().unwrap();
                let input = &inputs[0][..frames];
                let output = &mut outputs[0][..frames];
                guard.step(input, output);
            }),
        )
        .unwrap();
    handle.start().unwrap();
    backend.pump_blocks(22).unwrap();
    let guard = path.lock().unwrap();
    assert!(guard.ping.is_capture_complete());
    guard.ping.analyze()
}

#[test]
fn duplex_latency_ping_is_exact_at_all_synthetic_delays() {
    for delay in [0usize, 128, 317, 512, 1024, 2048] {
        let attenuated = run_ping(delay, 0.25, 0.004)
            .unwrap_or_else(|| panic!("attenuated probe did not correlate at delay {delay}"));
        assert_eq!(
            attenuated.round_trip_frames, delay,
            "attenuated delay mismatch: {attenuated:?}"
        );
        assert!(!attenuated.polarity_inverted);
        assert!(
            attenuated.peak_correlation >= 0.9,
            "attenuated correlation too low at {delay}: {attenuated:?}"
        );
        assert!(
            attenuated.snr_db > 15.0,
            "attenuated SNR too low at {delay}: {attenuated:?}"
        );

        let inverted = run_ping(delay, -0.5, 0.002)
            .unwrap_or_else(|| panic!("inverted probe did not correlate at delay {delay}"));
        assert_eq!(
            inverted.round_trip_frames, delay,
            "inverted delay mismatch: {inverted:?}"
        );
        assert!(
            inverted.polarity_inverted,
            "polarity not detected at {delay}"
        );
        assert!(
            inverted.peak_correlation >= 0.95,
            "inverted correlation too low at {delay}: {inverted:?}"
        );
    }
}

#[test]
fn duplex_latency_ping_rejects_silence_and_uncorrelated_noise() {
    assert_eq!(run_ping(0, 0.0, 0.0), None);
    assert_eq!(run_ping(317, 0.0, 0.25), None);
}

fn run_ping_with_fixed_input(delay: usize, fill: f32) -> Option<PingResult> {
    let max_search = 2048usize;
    let buffer_frames = 128usize;
    let ping = Arc::new(Mutex::new(DuplexLatencyPing::new(max_search)));
    let callback_ping = ping.clone();
    let fill_input = vec![fill; buffer_frames];
    let config = AudioStreamConfig {
        device_id: "loopback-duplex".to_string(),
        sample_rate: 48_000,
        buffer_frames,
        input_channels: 1,
        output_channels: 1,
    };
    let mut backend = LoopbackAudioBackend::new(delay);
    let mut handle = backend
        .open_duplex(
            config,
            Box::new(move |_inputs, outputs, frames| {
                let mut guard = callback_ping.lock().unwrap();
                guard.process_block(&fill_input[..frames], &mut outputs[0][..frames]);
            }),
        )
        .unwrap();
    handle.start().unwrap();
    backend.pump_blocks(22).unwrap();
    let guard = ping.lock().unwrap();
    assert!(guard.is_capture_complete());
    guard.analyze()
}

#[test]
fn duplex_latency_ping_rejects_non_finite_and_handles_huge_finite_signals() {
    for fill in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1.0e20] {
        assert_eq!(
            run_ping_with_fixed_input(0, fill),
            None,
            "fixed input {fill} must not yield a correlation"
        );
    }
    let huge_echo = run_ping(317, 1.0e20, 0.0).expect("huge finite echo should correlate");
    assert_eq!(huge_echo.round_trip_frames, 317);
    assert!(huge_echo.peak_correlation.is_finite());
    assert!(huge_echo.snr_db.is_finite());
    assert!(huge_echo.peak_correlation >= 0.99);
}

#[test]
fn ping_can_be_reset_and_recalibrated_without_allocating() {
    let path = Arc::new(Mutex::new(ProbePath::new(64, 128, 0.25, 0.0)));
    let callback_path = path.clone();
    let config = AudioStreamConfig {
        device_id: "loopback-duplex".to_string(),
        sample_rate: 48_000,
        buffer_frames: 128,
        input_channels: 1,
        output_channels: 1,
    };
    let mut backend = LoopbackAudioBackend::new(0);
    let mut handle = backend
        .open_duplex(
            config,
            Box::new(move |inputs, outputs, frames| {
                let mut guard = callback_path.lock().unwrap();
                guard.step(&inputs[0][..frames], &mut outputs[0][..frames]);
            }),
        )
        .unwrap();
    handle.start().unwrap();
    backend.pump_blocks(6).unwrap();
    {
        let guard = path.lock().unwrap();
        assert_eq!(guard.ping.probe().len(), manifold_io::PROBE_LEN);
        let first = guard
            .ping
            .analyze()
            .expect("first calibration should correlate");
        assert_eq!(first.round_trip_frames, 0);
    }
    {
        let mut guard = path.lock().unwrap();
        guard.ping.reset();
        assert_eq!(guard.ping.capture_filled_frames(), 0);
        assert!(!guard.ping.is_capture_complete());
        assert_eq!(guard.ping.analyze(), None);
    }
    backend.pump_blocks(6).unwrap();
    {
        let guard = path.lock().unwrap();
        let second = guard
            .ping
            .analyze()
            .expect("second calibration should correlate");
        assert_eq!(second.round_trip_frames, 0);
        assert!(!second.polarity_inverted);
    }
}

#[test]
fn recording_offset_compensator_computes_alignment_and_plan_pdc() {
    let ping = PingResult {
        round_trip_frames: 317,
        peak_correlation: 0.98,
        polarity_inverted: false,
        snr_db: 42.0,
    };
    let compensator = RecordingOffsetCompensator::from_ping(&ping, 32, 48, 64);
    assert_eq!(compensator.known_driver_latency_frames(), 80);
    assert_eq!(compensator.known_latency_frames(), 144);
    assert_eq!(compensator.recording_alignment_offset_frames(), 173);
    assert_eq!(compensator.recording_alignment_frames(), 173);
    assert_eq!(compensator.hardware_insert_pdc_frames(), 173);
    assert_eq!(compensator.execution_plan_pdc_frames(), 237);

    let over_compensated = RecordingOffsetCompensator::new(50, 32, 48, 64);
    assert_eq!(over_compensated.recording_alignment_offset_frames(), -94);
    assert_eq!(over_compensated.recording_alignment_frames(), 0);
    assert_eq!(over_compensated.hardware_insert_pdc_frames(), 0);
    assert_eq!(over_compensated.execution_plan_pdc_frames(), 64);

    let saturated = RecordingOffsetCompensator::new(0, u32::MAX, u32::MAX, usize::MAX);
    assert_eq!(saturated.known_latency_frames(), usize::MAX);
    assert_eq!(saturated.recording_alignment_offset_frames(), i64::MIN);
    assert_eq!(saturated.recording_alignment_frames(), 0);
    assert_eq!(saturated.hardware_insert_pdc_frames(), 0);
    assert_eq!(saturated.execution_plan_pdc_frames(), usize::MAX);

    let huge_measured = RecordingOffsetCompensator::new(usize::MAX, 0, 0, 0);
    assert_eq!(huge_measured.recording_alignment_offset_frames(), i64::MAX);
}

#[test]
fn correlation_curve_matches_analyze_peak_and_polarity() {
    let target_delay = 317usize;
    let max_search = 600usize;
    let mut ping = DuplexLatencyPing::new(max_search);
    let mut delay_line = vec![0.0f32; target_delay + 256];
    let mut write_idx = 0usize;
    let block = 128usize;
    let mut out = vec![0.0f32; block];
    let mut inp = vec![0.0f32; block];
    for _ in 0..12 {
        out.fill(0.0);
        ping.process_block(&inp, &mut out);
        for i in 0..block {
            let read_idx = (write_idx + delay_line.len() - target_delay) % delay_line.len();
            inp[i] = delay_line[read_idx] * -0.75;
            delay_line[write_idx] = out[i];
            write_idx = (write_idx + 1) % delay_line.len();
        }
    }
    assert!(ping.is_capture_complete());
    assert!(!ping.capture_samples().is_empty());

    let result = ping.analyze().expect("analyze inverted loopback");
    assert_eq!(result.round_trip_frames, target_delay);
    assert!(result.polarity_inverted);
    assert!(result.peak_correlation > 0.99);

    let mut curve = vec![0.0f32; max_search + 1];
    let written = ping.correlation_curve(max_search, &mut curve);
    assert_eq!(written, max_search + 1);
    let (peak_lag, &peak_val) = curve
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .unwrap();
    assert_eq!(peak_lag, target_delay);
    assert!(
        peak_val < -0.99,
        "expected negative correlation peak, got {peak_val}"
    );
    let max_sidelobe = curve
        .iter()
        .enumerate()
        .filter(|&(lag, _)| lag != target_delay)
        .map(|(_, v)| v.abs())
        .fold(0.0f32, f32::max);
    assert!(
        max_sidelobe < 0.2,
        "expected sharp MLS autocorrelation peak, max sidelobe={max_sidelobe}"
    );
}

#[test]
fn empty_output_initial_callback_does_not_bias_round_trip_latency() {
    let mut ping = DuplexLatencyPing::new(512);
    // First callback delivers 64 input frames with an empty output slice.
    let pre_input = vec![0.25f32; 64];
    let mut empty_out: Vec<f32> = Vec::new();
    ping.process_block(&pre_input, &mut empty_out);
    assert_eq!(ping.capture_filled_frames(), 0);

    // Subsequent 128-frame zero-latency duplex loopback: each block's output
    // becomes the next block's input.
    let block = 128usize;
    let mut prev_out = vec![0.0f32; block];
    let mut cur_out = vec![0.0f32; block];
    for _ in 0..8 {
        cur_out.fill(0.0);
        ping.process_block(&prev_out, &mut cur_out);
        std::mem::swap(&mut prev_out, &mut cur_out);
    }
    assert!(ping.is_capture_complete());
    let result = ping
        .analyze()
        .expect("zero-latency loopback after empty-output callback should correlate");
    assert_eq!(result.round_trip_frames, 0);
    assert!(!result.polarity_inverted);
    assert!(result.peak_correlation > 0.99);
}
