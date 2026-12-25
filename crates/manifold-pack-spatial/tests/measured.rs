use manifold_pack_spatial::measured::{FitError, MAX_TAPS, MeasuredFoa, Measurement};

fn scan() -> [Measurement<'static>; 6] {
    // A synthetic FOA-exact ear pair measured along six cardinal axes.
    // W=(1,.75), Y=(.4,-.4), Z=(.05,.2), X=(.1,-.1).
    let pair = |azimuth_deg, elevation_deg, l: &'static [f32], r: &'static [f32]| Measurement {
        azimuth_deg,
        elevation_deg,
        distance_m: 1.4,
        rate_hz: 44100,
        weight: 1.,
        ears: [l, r],
        delay_frames: [0., 0.],
    };
    [
        pair(0., 0., &[1.1], &[0.65]),
        pair(180., 0., &[0.9], &[0.85]),
        pair(90., 0., &[1.4], &[0.35]),
        pair(270., 0., &[0.6], &[1.15]),
        pair(0., 90., &[1.05], &[0.95]),
        pair(0., -90., &[0.95], &[0.55]),
    ]
}

fn close(a: [f32; 2], b: [f32; 2]) {
    for i in 0..2 {
        assert!((a[i] - b[i]).abs() < 2e-6, "{a:?} != {b:?}");
    }
}

#[test]
fn weighted_fit_recovers_an_unseen_direction_and_ear_order() {
    let mut scan = scan();
    scan[3].weight = 7.5;
    let fit = MeasuredFoa::fit(44100, &scan).unwrap();
    assert_eq!(fit.rate_hz(), 44100);
    assert_eq!(fit.taps().len(), 1);
    let mut decoder = fit.decoder(44100).unwrap();
    let d = 0.5_f32.sqrt();
    close(
        decoder.render_frame([1., d, 0., d]),
        [1. + 0.5 * d, 0.75 - 0.5 * d],
    );
    close(decoder.render_frame([0., 0., 1., 0.]), [0.05, 0.2]);
    close(decoder.render_frame([0., 0., 0., 1.]), [0.1, -0.1]);
    close(decoder.render_frame([1., 0., 0., 0.]), [1., 0.75]);
    assert!(matches!(fit.decoder(48000), Err(FitError::SampleRate)));
}

#[test]
fn independent_per_ear_fractional_delays_wrap_and_reset() {
    let scan = scan().map(|s| Measurement {
        delay_frames: [0.25, 2.0],
        ..s
    });
    let fit = MeasuredFoa::fit(44100, &scan).unwrap();
    let mut a = fit.decoder(44100).unwrap();
    let mut b = fit.decoder(44100).unwrap();
    assert_eq!(fit.taps().len(), 3);
    for _ in 0..5 {
        close(a.render_frame([1., 0., 0., 0.]), [0.75, 0.]);
        close(a.render_frame([0.; 4]), [0.25, 0.]);
        close(a.render_frame([0.; 4]), [0., 0.75]);
        close(a.render_frame([0.; 4]), [0.; 2]);
    }
    a.render_frame([1.; 4]);
    a.reset();
    for _ in 0..4 {
        assert_eq!(a.render_frame([0.; 4]), [0.; 2]);
        assert_eq!(b.render_frame([0.; 4]), [0.; 2]);
    }
}

#[test]
fn delay_can_differ_by_direction_and_both_ears_must_be_present() {
    let mut s = scan();
    s[2].delay_frames = [1., 0.];
    let fit = MeasuredFoa::fit(44100, &s).unwrap();
    let mut d = fit.decoder(44100).unwrap();
    close(d.render_frame([0., 1., 0., 0.]), [-0.3, -0.4]);
    close(d.render_frame([0.; 4]), [0.7, 0.]);
    for m in &mut s {
        m.ears[1] = &[0.];
    }
    assert!(matches!(
        MeasuredFoa::fit(44100, &s),
        Err(FitError::SilentEar)
    ));
}

#[test]
fn reject_missing_coverage_and_malformed_measures_without_truncating() {
    let s = scan();
    for sub in [&s[..3], &s[..4]] {
        assert!(matches!(
            MeasuredFoa::fit(44100, sub),
            Err(FitError::InsufficientCoverage)
        ));
    }
    let m = s[0];
    for (extra, error) in [
        (
            Measurement {
                rate_hz: 48000,
                ..m
            },
            FitError::SampleRate,
        ),
        (
            Measurement {
                azimuth_deg: f32::NAN,
                ..m
            },
            FitError::InvalidDirection,
        ),
        (
            Measurement {
                elevation_deg: 90.1,
                ..m
            },
            FitError::InvalidDirection,
        ),
        (
            Measurement {
                distance_m: 1.3,
                ..m
            },
            FitError::Distance,
        ),
        (
            Measurement {
                distance_m: f32::INFINITY,
                ..m
            },
            FitError::Distance,
        ),
        (
            Measurement {
                delay_frames: [0., -0.1],
                ..m
            },
            FitError::Delay,
        ),
        (
            Measurement {
                delay_frames: [f32::NAN, 0.],
                ..m
            },
            FitError::Delay,
        ),
        (Measurement { weight: 0., ..m }, FitError::Weight),
        (
            Measurement {
                ears: [&[], &[]],
                ..m
            },
            FitError::Length,
        ),
        (
            Measurement {
                ears: [&[1.], &[1., 0.]],
                ..m
            },
            FitError::Length,
        ),
        (
            Measurement {
                ears: [&[f32::NAN], &[1.]],
                ..m
            },
            FitError::NonFinite,
        ),
        (
            Measurement {
                delay_frames: [0., MAX_TAPS as f32 - 0.5],
                ..m
            },
            FitError::Length,
        ),
    ] {
        let mut copy = s;
        copy[2] = extra;
        assert_eq!(MeasuredFoa::fit(44100, &copy).err(), Some(error));
    }
}

#[test]
fn maximum_delay_comes_out_at_the_last_legal_frame() {
    let s = scan().map(|m| Measurement {
        delay_frames: [MAX_TAPS as f32 - 1.; 2],
        ..m
    });
    let fit = MeasuredFoa::fit(44100, &s).unwrap();
    assert_eq!(fit.taps().len(), MAX_TAPS);
    let mut d = fit.decoder(44100).unwrap();
    close(d.render_frame([1., 0., 0., 0.]), [0.; 2]);
    for _ in 1..MAX_TAPS - 1 {
        close(d.render_frame([0.; 4]), [0.; 2]);
    }
    close(d.render_frame([0.; 4]), [1., 0.75]);
    close(d.render_frame([0.; 4]), [0.; 2]);
}
