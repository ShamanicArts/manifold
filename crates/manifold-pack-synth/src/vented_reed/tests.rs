use super::*;

fn take(reed: &mut VentedReed, n: usize, pitch: f32, vent: f32) -> Vec<f32> {
    (0..n).map(|_| reed.tick(pitch, 1.0, 0.0, vent)).collect()
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
}

fn magnitude(values: &[f32], rate: f32, frequency: f32) -> f32 {
    let mut s = 0.0;
    let mut c = 0.0;
    for (i, &x) in values.iter().enumerate() {
        let a = TAU * frequency * i as f32 / rate;
        s += x * a.sin();
        c += x * a.cos();
    }
    2.0 * s.hypot(c) / values.len() as f32
}

#[test]
fn reed_equation_matches_the_signed_flow_law_through_closure() {
    let mut error = 0.0_f32;
    for aperture in [0.0, 1e-6, 0.05, 0.25, 0.49, 0.62, 0.78] {
        for i in -40_000..=55_000 {
            let p = i as f32 * 0.0001;
            let d = pressure_drop(p, aperture);
            let u = aperture * (1.0 - d).max(0.0) * d.signum() * d.abs().sqrt();
            if p >= 1.0 {
                assert_eq!(d, p);
            }
            error = error.max((d + u - p).abs());
        }
    }
    assert!(error < 2e-6, "peak pressure residual {error}");
}

#[test]
fn passive_vent_absorbs_the_predicted_power() {
    for vent in [0.0, 0.01, 0.47, 1.0] {
        for a in [-1.0, 0.02, 0.7] {
            for b in [-0.8, 0.0, 1.0] {
                let (l, r) = junction(a, b, vent);
                let pressure = a + l;
                assert!((pressure - b - r).abs() < 1e-6);
                let lost = a * a + b * b - l * l - r * r;
                assert!((lost - vent * pressure * pressure).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn opening_the_vent_at_fixed_pitch_selects_the_third_partial() {
    for rate in [44_100.0, 48_000.0, 96_000.0] {
        let mut reed = VentedReed::new(rate);
        for pitch in [110.0, 185.0, 220.0] {
            reed.reset();
            let end = rate as usize / 2;
            let first = take(&mut reed, end, pitch, 0.0);
            let x = &first[end - rate as usize / 5..];
            let f1 = magnitude(x, rate, pitch);
            let f3 = magnitude(x, rate, pitch * 3.0);
            assert!(
                f1 > 0.1 && f1 > 2.0 * f3,
                "{rate} Hz at {pitch}: {f1}, {f3}"
            );
            let second = take(&mut reed, end, pitch, 0.6);
            let y = &second[end - rate as usize / 5..];
            let f1 = magnitude(y, rate, pitch);
            let f3 = magnitude(y, rate, pitch * 3.0);
            assert!(
                f3 > 0.09 && f3 > 10.0 * f1,
                "{rate} Hz at {pitch}: {f1}, {f3}"
            );
        }
    }
}

#[test]
fn disjoint_host_blocks_reset_and_compatible_handoff_preserve_the_voice() {
    let n = 24000;
    let mut reed = VentedReed::new(48_000.0);
    let mut next = VentedReed::new(48_000.0);
    let pitch = vec![187.0; n];
    let gate = vec![1.0; n];
    let input = vec![0.01; n];
    let vent: Vec<_> = (0..n).map(|i| i as f32 / n as f32).collect();
    let mut left = vec![0.0; n];
    let mut right = vec![0.0; n];
    let mut reference = vec![0.0; n];
    let mut render = |node: &mut VentedReed, from, to| {
        let cv = [&pitch, &gate, &input, &vent].map(|x| Some(&x[from..to]));
        node.process(cv, [&mut left[from..to], &mut right[from..to]]);
    };
    let cv = [&pitch, &gate, &input, &vent].map(|x| Some(x.as_slice()));
    reed.process(cv, [&mut reference, &mut vec![0.0; n]]);
    reed.reset();
    for i in (0..12309).step_by(127) {
        render(&mut reed, i, (i + 127).min(12309));
    }
    assert!(next.transfer_state_from(&reed));
    assert!(!VentedReed::new(44_100.0).transfer_state_from(&reed));
    render(&mut next, 12309, n);
    assert!(rms(&reference) > 0.05);
    assert_eq!(left, reference);
    assert_eq!(right, reference);
    assert!(next.set_parameter(1, 0.62));
    assert!(next.transfer_state_from(&reed));
    assert_eq!(next.parameter_target(1), Some(0.62));
}

#[test]
fn pressure_controls_onset_closure_and_recovery() {
    let mut reed = VentedReed::new(48_000.0);
    reed.set_parameter(5, 0.0);
    // Closure depends on differential pressure. While ringing, a return wave
    // can reopen the reed even when blowing pressure alone exceeds one.
    for (pressure, aperture, active) in [
        (0.15, 0.56, false),
        (0.54, 0.56, true),
        (1.38, 0.0, false),
        (1.38, 0.56, false),
        (0.48, 0.56, true),
    ] {
        reed.set_parameter(1, pressure);
        reed.set_parameter(2, aperture);
        let x = take(&mut reed, 48000, 185.0, 0.0);
        let level = rms(&x[43200..]);
        if active {
            assert!(level > 0.08, "pressure {pressure} rms {level}");
        } else {
            assert!(level < 0.001, "pressure {pressure} rms {level}");
        }
    }
}

#[test]
fn invalid_controls_abrupt_retuning_and_rapid_vent_motion_are_bounded() {
    for rate in [8_000.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0] {
        let mut reed = VentedReed::new(rate);
        assert!(!reed.set_parameter(1, f32::NAN));
        assert!(!reed.set_parameter(2, f32::INFINITY));
        assert!(!reed.set_parameter(u32::MAX, 1.0));
        let mut x = [0.0; 127];
        let mut y = x;
        let mut pitch = [0.0; 127];
        let gate = [1.0; 127];
        let mut register = pitch;
        let mut blow = pitch;
        let mut seed = 507u32;
        let mut random = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed as f32 / u32::MAX as f32
        };
        reed.set_parameter(8, 1.0);
        assert_eq!(reed.tail_samples(), None);
        for block in 0..384 {
            for i in 0..pitch.len() {
                pitch[i] = if i % 3 == 0 {
                    f32::NAN
                } else {
                    random() * 2200.0
                };
                register[i] = if i % 7 == 0 {
                    f32::INFINITY
                } else {
                    2.0 * random() - 1.0
                };
                blow[i] = 2.0 * random() - 0.5;
            }
            for (id, &(_, min, max, _)) in PARAMETERS[..8].iter().enumerate() {
                let value = if block % 2 == 0 {
                    max
                } else {
                    min + (max - min) * random()
                };
                assert!(reed.set_parameter(id as u32, value));
            }
            reed.process(
                [Some(&pitch), Some(&gate), Some(&blow), Some(&register)],
                [&mut x, &mut y],
            );
            assert_eq!(x, y);
            assert!(x.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        }
        assert!(
            reed.paths
                .iter()
                .flatten()
                .all(|v| v.is_finite() && v.abs() <= 2.0)
        );
        reed.set_parameter(8, 0.0);
        for _ in 0..reed.tail_samples().unwrap() {
            reed.tick(0.0, 0.0, 0.0, 0.0);
        }
        assert!(!reed.state.active);
        assert_eq!(reed.tick(0.0, 0.0, 0.0, 0.0), 0.0);
    }
}
