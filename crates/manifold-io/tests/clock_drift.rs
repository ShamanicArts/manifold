use manifold_core::events::{EventKind, TimedEvent};
use manifold_io::{
    ClockObservation as Status, ClockOffsetEstimator, MidiBlockAligner, MidiInputQueue,
    RawMidiPacket,
};

const EPOCH: u64 = 1_798_000_000_000_000_000;
const OFFSET: u64 = 123_456_789;

fn hardware(host_delta: u64, ppm: i64) -> u64 {
    (EPOCH as i128 + host_delta as i128 + (host_delta as i128 * ppm as i128) / 1_000_000) as u64
}

#[test]
fn both_signs_converge_and_predict_between_sparse_anchors() {
    for cadence in [10_000_000u64, 100_000_000, 1_000_000_000] {
        for ppm in [-100, 100] {
            let mut legacy = ClockOffsetEstimator::new(0);
            let mut c = legacy.with_drift_tracking();
            for i in 0..=100 {
                let host = EPOCH + OFFSET + i * cadence;
                let hw = hardware(i * cadence, ppm);
                c.observe(hw, host);
                legacy.observe(hw, host);
            }
            let elapsed = cadence * 100;
            let target = EPOCH + OFFSET + elapsed;
            let hw = hardware(elapsed, ppm);
            let residual = legacy.offset_at_ns(hw) + hw as i128 - target as i128;
            assert_eq!(residual, 3 * cadence as i128 * ppm as i128 / 1_000_000);
            assert_eq!(legacy.rate_correction_ppm(), None);
            let expected = -(ppm as f64) / (1. + ppm as f64 / 1e6);
            assert!((c.rate_correction_ppm().unwrap() - expected).abs() < 0.001);
            for dt in [0, cadence / 2, cadence - 1] {
                let packet = hardware(elapsed + dt, ppm);
                assert!(
                    (c.offset_at_ns(packet) + packet as i128 - (target + dt) as i128).abs() <= 1
                );
            }
        }
    }
}

#[test]
fn prediction_is_bounded_and_outliers_do_not_move_the_mapping() {
    let mut c = ClockOffsetEstimator::new(-3).with_drift_tracking();
    assert_eq!(c.offset_at_ns(0), -3);
    for i in 0..=50 {
        c.observe(
            hardware(i * 100_000_000, 100),
            EPOCH + OFFSET + i * 100_000_000,
        );
    }
    let packet = hardware(5_100_000_000, 100);
    let host = EPOCH + OFFSET + 5_100_000_000;
    let before = c.offset_at_ns(packet);
    assert_eq!(
        c.observe_checked(packet, host + 12_000_000),
        Status::Rejected
    );
    assert_eq!(c.offset_at_ns(packet), before);
    assert_eq!(c.anchors(), 51);
    assert_eq!(c.observe_checked(packet, host), Status::Updated);
    assert_eq!(c.observe_checked(packet, host), Status::Rejected);
    assert_eq!(
        c.offset_at_ns(u64::MAX),
        c.offset_at_ns(packet + 2_000_000_000)
    );
    assert_eq!(c.offset_at_ns(0), c.offset_at_ns(packet - 2_000_000_000));
    c.set_offset_ns(-9);
    assert_eq!(c.anchors(), 0);
    assert_eq!(c.offset_at_ns(packet), -9);
    assert_eq!(c.rate_correction_ppm(), None);
    assert_eq!(c.observe_checked(u64::MAX - 1, 4), Status::Locked);
    assert_eq!(c.offset_at_ns(u64::MAX), 4 - (u64::MAX - 1) as i128);
}

#[test]
fn reset_or_long_gap_reacquires_and_slew_limits_bad_anchors() {
    let mut c = ClockOffsetEstimator::new(0).with_drift_tracking();
    assert_eq!(c.observe_checked(EPOCH, EPOCH + OFFSET), Status::Locked);
    assert_eq!(
        c.observe_checked(EPOCH + 10_000_000, EPOCH + OFFSET + 10_450_000),
        Status::Updated
    );
    assert_eq!(c.offset_ns(), OFFSET as i64 + 5_000);
    assert_eq!(c.rate_correction_ppm(), Some(500.));
    assert_eq!(
        c.observe_checked(0, EPOCH + OFFSET + 20_000_000),
        Status::Rejected
    );
    assert_eq!(
        c.observe_checked(10_000_000, EPOCH + OFFSET + 30_000_000),
        Status::Reacquired
    );
    assert_eq!(c.anchors(), 1);
    assert_eq!(c.rate_correction_ppm(), None);
    assert_eq!(
        c.observe_checked(4_010_000_000, EPOCH + OFFSET + 4_030_000_000),
        Status::Reacquired
    );
    assert_eq!(c.offset_ns_i128(), (EPOCH + OFFSET + 20_000_000) as i128);
}

#[test]
fn sign_change_with_cadence_jitter_and_noisy_measurements() {
    let mut c = ClockOffsetEstimator::new(0).with_drift_tracking();
    let mut elapsed = 0;
    let mut hw = EPOCH;
    let mut max_residual = 0;
    for i in 0..220 {
        let dt = 100_000_000 + 1_000_000 * (i % 7);
        elapsed += dt;
        hw += if i < 110 {
            dt + dt / 10_000
        } else {
            dt - dt / 10_000
        };
        let host = EPOCH + OFFSET + elapsed;
        let noise = ((i * 173) % 17) * 320;
        c.observe(hw, host + noise - 2560);
        let residual = (c.offset_at_ns(hw) + hw as i128 - host as i128).abs();
        max_residual = max_residual.max(residual);
        assert!(c.rate_correction_ppm().unwrap_or(0.).abs() <= 500.);
    }
    assert!(max_residual < 50_000, "{max_residual}");
    assert!((c.rate_correction_ppm().unwrap() - 100.).abs() < 12.);
}

#[test]
fn future_packet_stays_queued_then_hits_its_predicted_sample() {
    let mut a = MidiBlockAligner::new(48_000, 42).with_clock_drift_tracking();
    for i in 0..=100 {
        let t = i * 1_000_000_000;
        a.calibrate_clock(hardware(t, 100), EPOCH + OFFSET + t);
    }
    let t = 100_500_000_000;
    let (mut tx, mut rx) = MidiInputQueue::new(8);
    for offset in [0, 37, 127, 128] {
        let hw = hardware(t + offset * 1_000_000_000 / 48_000, 100);
        tx.try_push(RawMidiPacket::from_bytes(hw, &[0x90, 60, 79]))
            .unwrap();
    }
    let mut events = [TimedEvent {
        offset: 0,
        node: 0,
        kind: EventKind::AllNotesOff,
    }; 4];
    let first = EPOCH + OFFSET + t;
    assert_eq!(a.drain_into_block(&mut rx, first, 128, &mut events), 3);
    assert_eq!(
        events[..3].iter().map(|e| e.offset).collect::<Vec<_>>(),
        [0, 37, 127]
    );
    assert_eq!(
        a.drain_into_block(
            &mut rx,
            first + 128 * 1_000_000_000 / 48_000,
            128,
            &mut events
        ),
        1
    );
    assert_eq!(events[0].offset, 0);
}
