use super::*;
use std::f32::consts::{FRAC_PI_2, TAU};

fn oscillator(freq: f32) -> ThroughZeroOsc {
    let mut osc = ThroughZeroOsc::new(48_000.0);
    assert!(osc.set_parameter(0, freq));
    assert!(osc.set_parameter(1, 1_500.0));
    assert!(osc.set_parameter(2, FRAC_PI_2));
    assert!(osc.set_parameter(4, 1.0));
    osc
}

#[test]
fn signed_increment_stops_and_reverses_without_resetting_phase() {
    let mut osc = oscillator(750.0);
    let mut left = [0.0; 256];
    let mut right = [0.0; 256];
    let mut fm = [0.0; 256];
    fm[16..144].fill(-0.5);
    fm[144..].fill(-1.0);
    osc.process_planar(Some([&fm, &fm]), None, None, None, [&mut left, &mut right]);
    assert_eq!(left, right);
    for &sample in &left[64..128] {
        assert!((sample - 1.0).abs() < 0.001);
    }
    // After 16 forward frames and 16 reversed frames we cross zero going down.
    assert!(left[160 + LATENCY].abs() < 0.002);
    assert!(left[176 + LATENCY] < -0.999);
    assert!((osc.phase[0] - 0.5).abs() < 1e-10);

    osc.reset();
    assert!(osc.set_parameter(6, 1.0));
    osc.process_planar(Some([&fm, &fm]), None, None, None, [&mut left, &mut right]);
    assert!((osc.phase[0] - 0.25).abs() < 1e-10);
    assert!(left[176 + LATENCY] > 0.999);
}

#[test]
fn phase_offset_and_linear_gain_do_not_move_the_accumulator() {
    let mut osc = oscillator(0.0);
    let pm = [1.0; 128];
    let am = [-1.0; 128];
    let mut l = [0.0; 128];
    let mut r = [0.0; 128];
    osc.process_planar(
        None,
        Some([&pm, &am]),
        None,
        Some([&am, &pm]),
        [&mut l, &mut r],
    );
    assert_eq!(osc.phase, [0.0; 2]);
    assert_eq!(l, [0.0; 128]);
    assert!((r[127] + 2.0).abs() < 0.002);
    osc.set_parameter(5, 1.0);
    osc.process_planar(None, Some([&pm, &am]), None, None, [&mut l, &mut r]);
    assert_eq!(l[127], 0.0);
    assert_eq!(r[127], 0.0);
}

#[test]
fn measured_phase_matches_declared_decimator_latency() {
    let mut osc = oscillator(750.0);
    let mut l = [0.0; 512];
    let mut r = [0.0; 512];
    osc.process_planar(None, None, None, None, [&mut l, &mut r]);
    for (n, &sample) in l.iter().enumerate().skip(64) {
        let expected = (TAU * (n - LATENCY) as f32 / 64.0).sin();
        assert!(
            (sample - expected).abs() < 0.0005,
            "frame {n}: {sample} vs {expected}"
        );
    }
}

#[test]
fn sync_is_per_channel_and_only_on_a_rising_edge() {
    let mut osc = oscillator(750.0);
    let mut sync = [0.0; 144];
    sync[17..].fill(1.0);
    let mut l = [0.0; 144];
    let mut r = [0.0; 144];
    osc.process_planar(None, None, Some([&sync, &[]]), None, [&mut l, &mut r]);
    assert!((osc.phase[0] - 63.0 / 64.0).abs() < 1e-10);
    assert!((osc.phase[1] - 0.25).abs() < 1e-10);
    assert!(l[17 + 64 + 16 + LATENCY] > 0.999);
    assert!(r[64 + 16 + LATENCY] > 0.999);
}

#[test]
fn partition_transfer_and_reset_preserve_phase_edges_and_fir_history() {
    let render = |block: usize, transfer: bool| {
        let mut osc = oscillator(750.0);
        let n = 2137;
        let mut left = vec![0.0; n];
        let mut right = vec![0.0; n];
        let wave: Vec<_> = (0..n).map(|i| (i as f32 * 0.031).sin()).collect();
        let reset: Vec<_> = (0..n).map(|i| f32::from(i % 137 > 19)).collect();
        for start in (0..n).step_by(block) {
            let end = (start + block).min(n);
            let x = &wave[start..end];
            let y = &reset[start..end];
            if transfer && start > 0 {
                let mut replacement = oscillator(750.0);
                assert!(replacement.transfer_state_from(&osc));
                osc = replacement;
            }
            osc.process_planar(
                Some([x, y]),
                Some([y, x]),
                Some([y, y]),
                Some([x, x]),
                [&mut left[start..end], &mut right[start..end]],
            );
        }
        assert!(!ThroughZeroOsc::new(96_000.0).transfer_state_from(&osc));
        osc.reset();
        let mut a = [0.0; 200];
        let mut b = [0.0; 200];
        osc.process_planar(None, None, None, None, [&mut a, &mut b]);
        (left, right, a, b)
    };
    let reference = render(2137, false);
    for n in [1, 16, 127, 128, 257] {
        assert_eq!(reference, render(n, n == 127));
    }
}

#[test]
fn malformed_modulation_is_silenced_without_poisoning_history() {
    let mut osc = oscillator(750.0);
    assert!(!osc.set_parameter(0, f32::NAN));
    assert!(!osc.set_parameter(7, 0.0));
    assert_eq!(osc.parameter_target(0), Some(750.0));
    let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
    let inputs: Stereo<'_> = Some([&bad, &[]]);
    let mut left = [f32::NAN; 128];
    let mut right = [f32::NAN; 128];
    osc.process_planar(inputs, inputs, inputs, inputs, [&mut left, &mut right]);
    assert!(left.iter().all(|v| v.is_finite()));
    assert_eq!(left, right);
    assert!(left.iter().any(|v| v.abs() > 0.95));
}
