use manifold_io::presentation::{ClockError, PresentationClock};
use manifold_node::TransportState;

const EPOCH: u64 = 1_798_000_000_000_000_000;
const RATE: u32 = 48_000;

fn capture(position: f64) -> TransportState {
    TransportState {
        ppq_position: position,
        bar_start_ppq: (position / 4.0).floor() * 4.0,
        valid: true,
        playing: true,
        ..TransportState::inactive()
    }
}

#[test]
fn delayed_captures_and_device_drift_stay_below_one_frame_over_a_minute() {
    // S4. The host sees asynchronous arrivals and gates them at 250 ms.
    // Each accepted observation sets the next block's initial transport.
    // Free-run from there using just the corrected slope, through the next
    // accepted observation. Compare the end of each span with ground truth.
    for ppm in [0.0, 100.0, -100.0] {
        let effective_hz = f64::from(RATE) / (1.0 + ppm * 1e-6);
        let timestamp = |frame: u64| EPOCH + (frame as f64 * 1e9 / effective_hz).round() as u64;
        let beat = |frame: u64| frame as f64 * 2.0 / effective_hz;
        for known in [true, false] {
            for delay in 0..4 {
                let mut clock =
                    PresentationClock::new(6, RATE, known.then_some(effective_hz)).unwrap();
                let mut last = None;
                let mut peak = 0.0_f64;
                let mut accepted = 0;
                for i in 0..1200 {
                    let frame = i * 2400;
                    clock.observe(6, frame, timestamp(frame)).unwrap();
                    assert_eq!(clock.fit().is_some(), known || i >= 1);
                    let late = match delay {
                        0 => 0,
                        1 => 240,
                        2 if i % 2 == 1 => 816,
                        3 if i >= 600 => 1200,
                        _ => 240,
                    };
                    let arrival = frame + late;
                    if clock.fit().is_none() || last.is_some_and(|prev| arrival < prev + 12000) {
                        continue;
                    }
                    let target = arrival + 384;
                    last = Some(arrival);
                    accepted += 1;
                    let projected = clock
                        .project(6, timestamp(frame), capture(beat(frame)), target)
                        .unwrap();
                    assert_eq!(projected.session_tempo_bpm, 120.0);
                    for len in (480..=14400).step_by(480) {
                        let span = projected.transport.to_span(len, f64::from(RATE));
                        assert!(span.valid);
                        let error = (span.end_ppq - beat(target + len as u64)) * effective_hz / 2.0;
                        peak = peak.max(error.abs());
                    }
                }
                let fit = clock.fit().unwrap();
                eprintln!(
                    "ppm={ppm}, known={known}, delay={delay}, accepted={accepted}, peak={peak:.8}, rms={:.8}",
                    fit.rms_error_frames
                );
                assert!((200..=240).contains(&accepted));
                assert_eq!(fit.observations, 16);
                assert!(fit.rms_error_frames < 0.001);
                assert!(peak < 1.0);
            }
        }
    }
}

#[test]
fn high_epochs_preserve_single_frame_offsets_and_fractional_bar_origin() {
    let mut clock = PresentationClock::new(8, RATE, Some(48000.0)).unwrap();
    let frame = u64::MAX - 48000;
    clock.observe(8, frame, EPOCH).unwrap();
    let mut input = TransportState {
        time_sig_num: 7,
        time_sig_den: 8,
        bar_start_ppq: -0.25,
        ..capture(3.25 - 0.5 / 24000.0)
    };
    let p = clock.project(8, EPOCH, input, frame + 1).unwrap();
    assert_eq!(p.transport.bar_start_ppq, 3.25);
    assert!((p.transport.ppq_position - 3.25 - 0.5 / 24000.0).abs() < 1e-12);
    input.playing = false;
    let p = clock.project(8, EPOCH, input, frame + 47000).unwrap();
    assert_eq!(p.transport.bar_start_ppq, -0.25);
    assert_eq!(
        p.transport.to_span(2048, 48000.0).end_ppq,
        input.ppq_position
    );
}

#[test]
fn outlier_rejection_is_atomic_and_generation_changes_force_reacquisition() {
    let mut clock = PresentationClock::new(0, RATE, None).unwrap();
    for i in 0..20 {
        clock.observe(0, i * 2400, EPOCH + i * 50_000_000).unwrap();
    }
    let fit = clock.fit();
    assert_eq!(
        clock.observe(0, 48000, EPOCH + 1_005_000_000),
        Err(ClockError::Outlier)
    );
    assert_eq!(
        clock.observe(0, 45600, EPOCH + 1_000_000_000),
        Err(ClockError::OutOfOrder)
    );
    assert_eq!(clock.fit(), fit);
    clock.observe(0, 48000, EPOCH + 1_000_000_000).unwrap();
    assert_eq!(
        clock.restart(0, 44100, None),
        Err(ClockError::StaleGeneration)
    );
    clock.restart(1, 44100, None).unwrap();
    assert!(clock.fit().is_none());
    assert_eq!(clock.observe(0, 0, EPOCH), Err(ClockError::StaleGeneration));
    assert_eq!(
        clock.project(0, EPOCH, capture(0.0), 0).unwrap_err(),
        ClockError::StaleGeneration
    );
    clock.observe(1, 0, EPOCH).unwrap();
    assert_eq!(
        clock.project(1, EPOCH, capture(0.0), 0).unwrap_err(),
        ClockError::NotCalibrated
    );
    clock.observe(1, 44100, EPOCH + 1_000_000_000).unwrap();
    assert!((clock.fit().unwrap().effective_hz - 44100.0).abs() < 1e-7);
}

#[test]
fn invalid_or_partial_snapshots_are_rejected() {
    for invalid in [f64::NAN, f64::INFINITY, 0.0, 44000.0] {
        assert!(PresentationClock::new(1, RATE, Some(invalid)).is_err());
    }
    let mut clock = PresentationClock::new(1, RATE, Some(48000.0)).unwrap();
    clock.observe(1, 0, EPOCH).unwrap();
    for transport in [
        TransportState::inactive(),
        capture(f64::NAN),
        TransportState {
            tempo_bpm: 0.0,
            ..capture(1.0)
        },
        TransportState {
            bar_start_ppq: f64::INFINITY,
            ..capture(1.0)
        },
        TransportState {
            time_sig_den: 0,
            ..capture(1.0)
        },
    ] {
        assert_eq!(
            clock.project(1, EPOCH, transport, 2400).unwrap_err(),
            ClockError::InvalidTransport
        );
    }
}

#[test]
fn fit_tracks_a_rate_change_and_reports_timestamp_jitter() {
    let mut clock = PresentationClock::new(1, RATE, None).unwrap();
    for i in 0..16 {
        clock.observe(1, i * 2400, EPOCH + i * 50_000_000).unwrap();
    }
    // +100 ppm and symmetric +/- 5 us timestamp noise (0.24 frames).
    let mut time = EPOCH + 15 * 50_000_000;
    for i in 16..32 {
        time += 50_005_000;
        let observed = if i % 2 == 0 {
            time - 5_000
        } else {
            time + 5_000
        };
        clock.observe(1, i * 2400, observed).unwrap();
    }
    let fit = clock.fit().unwrap();
    let actual = 48000.0 / 1.0001;
    assert!((fit.effective_hz / actual - 1.0).abs() < 3e-6);
    assert!((0.23..0.25).contains(&fit.rms_error_frames));
    let p = clock
        .project(1, time, capture(4.0), 31 * 2400 + 12000)
        .unwrap();
    let error = (p.transport.ppq_position - (4.0 + 24000.0 / actual)) * actual / 2.0;
    assert!(error.abs() < 0.1, "{error}");
}
