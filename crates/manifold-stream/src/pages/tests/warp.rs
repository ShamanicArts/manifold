use super::*;
use crate::{PagedWarp, WarpEngine, WarpError, WarpMap, WarpMarker, WarpMode, WarpRead};
use manifold_node::{MeterPoint, TempoCurve, TempoMap, TempoPoint};

fn markers() -> WarpMap {
    WarpMap::new(
        [
            (0., 0.),
            (1., 18000.),
            (2., 54000.),
            (4., 96000.),
            (5., 97000.),
        ]
        .into_iter()
        .map(|(beat, source_frame)| WarpMarker { beat, source_frame })
        .collect(),
        97000,
    )
    .unwrap()
}

#[test]
fn paged_impulses_land_on_warp_markers_across_unequal_blocks() {
    let map = markers();
    let tempo = TempoMap::constant(120.0, 4, 4).unwrap();
    let impulses = |frame| match frame {
        0 => 0.25,
        18000 => -0.5,
        54000 => 0.75,
        96000 => -1.0,
        _ => 0.0,
    };
    let (mut job, mut player) = prepare(
        Probe {
            sample: impulses,
            ..source(97000)
        },
        257,
        6,
        0,
    );
    let mut warp = PagedWarp::new(2, 48000., 511).unwrap();
    let mut l = vec![0.; 96001];
    let mut r = l.clone();
    let mut first = 0;
    for block in [1, 17, 32, 63, 128, 511].into_iter().cycle() {
        if first == l.len() {
            break;
        }
        let frames = block.min(l.len() - first);
        let span = tempo.span_for_block(first as u64, frames, 48000., None);
        let mode = WarpMode::Varispeed;
        warp.prefetch(&mut player, frames, &span, &map, mode)
            .unwrap();
        fill(&mut job);
        let report = warp
            .process_block(
                &mut player,
                &mut [&mut l[first..], &mut r[first..]],
                frames,
                &span,
                &map,
                mode,
            )
            .unwrap();
        assert_eq!(report, WarpRead::default());
        first += frames;
    }
    for (output, input) in [(0, 0), (24000, 18000), (48000, 54000), (96000, 96000)] {
        assert_eq!(l[output], impulses(input));
        assert_eq!(r[output], -impulses(input));
        if output > 0 {
            assert!(l[output - 1].abs() < l[output].abs());
        }
        if output + 1 < l.len() {
            assert!(l[output + 1].abs() < l[output].abs());
        }
    }
}

#[test]
fn tempo_ramp_long_jump_and_loop_match_resident_render_in_both_modes() {
    let ramp = TempoMap::new(
        vec![
            TempoPoint {
                ppq: 0.,
                bpm: 90.,
                curve: TempoCurve::Linear,
            },
            TempoPoint {
                ppq: 4.,
                bpm: 150.,
                curve: TempoCurve::Step,
            },
        ],
        vec![MeterPoint {
            ppq: 0.,
            numerator: 4,
            denominator: 4,
        }],
    )
    .unwrap();
    let tempo = TempoMap::constant(120., 4, 4).unwrap();
    let map = markers();
    let tone = |i: u64| ((i as f64 * 0.042).sin() * 0.45 + (i as f64 * 0.013).cos() * 0.25) as f32;
    let source_l: Vec<_> = (0..97000).map(tone).collect();
    let source_r: Vec<_> = source_l.iter().map(|x| -x).collect();
    let (mut job, mut player) = prepare(
        Probe {
            sample: tone,
            ..source(97000)
        },
        257,
        14,
        0,
    );
    let mut warp = PagedWarp::new(2, 48000., 1024).unwrap();
    let mut resident = WarpEngine::new(2, 48000., 1024).unwrap();
    let wrap = tempo.span_for_block(95897, 1024, 48000., Some((0., 4.)));
    assert!(wrap.loop_wrap_sample > 0 && wrap.loop_wrap_sample < 1024);
    for mode in [WarpMode::Varispeed, WarpMode::Wsola, WarpMode::Varispeed] {
        for (n, span) in [
            (511, ramp.span_for_block(19500, 511, 48000., None)),
            (71, ramp.span_for_block(20011, 71, 48000., None)),
            (1024, wrap),
            (353, tempo.span_for_block(921, 353, 48000., None)),
            (37, ramp.span_for_block(80170, 37, 48000., None)),
        ] {
            warp.prefetch(&mut player, n, &span, &map, mode).unwrap();
            fill(&mut job);
            assert!(warp.prefetch(&mut player, n, &span, &map, mode).unwrap());
            let mut a = vec![0.; n];
            let mut b = a.clone();
            let mut expected_l = a.clone();
            let mut expected_r = a.clone();
            resident
                .process_block(
                    &[&source_l, &source_r],
                    &mut [&mut expected_l, &mut expected_r],
                    n,
                    &span,
                    &map,
                    mode,
                )
                .unwrap();
            let report = warp
                .process_block(&mut player, &mut [&mut a, &mut b], n, &span, &map, mode)
                .unwrap();
            assert_eq!(report, WarpRead::default());
            for i in 0..n {
                assert_eq!(
                    a[i], expected_l[i],
                    "{mode:?} left frame {i}, start {}",
                    span.start_ppq
                );
                assert_eq!(b[i], expected_r[i], "{mode:?} right frame {i}");
            }
        }
    }
}

#[test]
fn delayed_grains_skip_without_moving_anchors_or_replaying_stale_content() {
    let tempo = TempoMap::constant(120., 4, 4).unwrap();
    let map = WarpMap::from_bpm(120., 48000., 4096).unwrap();
    let (mut job, mut player) = prepare(source(4096), 512, 6, 0);
    let mut warp = PagedWarp::new(2, 48000., 512).unwrap();
    let mut l = [0.; 512];
    let mut r = l;
    let span = tempo.span_for_block(0, 512, 48000., None);
    let wrong = WarpMap::from_bpm(120., 48000., 4095).unwrap();
    assert_eq!(
        warp.prefetch(&mut player, 512, &span, &wrong, WarpMode::Varispeed),
        Err(WarpError::OutOfBounds)
    );
    for mode in [WarpMode::Varispeed, WarpMode::Wsola] {
        warp.reset();
        let missed = warp
            .process_block(&mut player, &mut [&mut l, &mut r], 512, &span, &map, mode)
            .unwrap();
        match mode {
            WarpMode::Varispeed => assert_eq!(missed.starved_frames, 512),
            WarpMode::Wsola => assert_eq!(missed.missed_grains, 1),
        }
        assert_eq!(l, [0.; 512]);
        assert_eq!(r, [0.; 512]);
    }
    let span = tempo.span_for_block(512, 512, 48000., None);
    let mode = WarpMode::Wsola;
    warp.prefetch(&mut player, 512, &span, &map, mode).unwrap();
    fill(&mut job);
    let report = warp
        .process_block(&mut player, &mut [&mut l, &mut r], 512, &span, &map, mode)
        .unwrap();
    assert_eq!(report, WarpRead::default());
    assert!(l[511] > 1022. && l[511] < 1025.);
}

#[test]
fn source_rate_belongs_to_the_map_and_wsola_refuses_unconverted_pcm() {
    let tempo = TempoMap::constant(120., 4, 4).unwrap();
    let map = WarpMap::from_bpm(120., 44100., 48000).unwrap();
    let span = tempo.span_for_block(23984, 32, 48000., None);
    let (mut job, mut player) = prepare(
        Probe {
            sample_rate: 44100,
            sample: |i| if i == 22050 { 1. } else { 0. },
            ..source(48000)
        },
        64,
        2,
        0,
    );
    let mut warp = PagedWarp::new(2, 48000., 32).unwrap();
    let mut l = [0.; 32];
    let mut r = l;
    let mode = WarpMode::Varispeed;
    warp.prefetch(&mut player, 32, &span, &map, mode).unwrap();
    fill(&mut job);
    assert_eq!(
        warp.process_block(&mut player, &mut [&mut l, &mut r], 32, &span, &map, mode)
            .unwrap(),
        WarpRead::default()
    );
    assert_eq!(l[16], 1.);
    assert_eq!(r[16], -1.);
    assert_eq!(
        warp.process_block(
            &mut player,
            &mut [&mut l, &mut r],
            32,
            &span,
            &map,
            WarpMode::Wsola
        ),
        Err(WarpError::InvalidSampleRate)
    );
    assert_eq!(l[16], 1.);
}

#[test]
fn marked_attacks_use_mapped_taps_but_leave_unmarked_audio_and_grain_phase_alone() {
    let map = WarpMap::new(
        vec![
            WarpMarker {
                beat: 0.,
                source_frame: 0.,
            },
            WarpMarker {
                beat: 0.25,
                source_frame: 3000.,
            },
            WarpMarker {
                beat: 0.5,
                source_frame: 9000.,
            },
            WarpMarker {
                beat: 1.,
                source_frame: 16000.,
            },
        ],
        16000,
    )
    .unwrap();
    // Deliberately leave the final warp marker and a weak click at 6200
    // unprotected. Tempo anchors and transient selections are independent.
    let sample = |frame| match frame {
        3000 => 0.75,
        9000 => -0.5,
        6200 => 0.25,
        _ => (frame as f64 * 0.06).sin() as f32 * 0.015,
    };
    let tempo = TempoMap::constant(180., 4, 4).unwrap();
    let render = |mode, protected, pattern: &[usize]| {
        let (mut job, mut player) = prepare(
            Probe {
                sample,
                ..source(16000)
            },
            257,
            12,
            0,
        );
        let mut warp = PagedWarp::new(2, 48000., 511).unwrap();
        if protected {
            warp = warp.with_transients(vec![3000, 9000], 1100, 256).unwrap();
        }
        let mut l = vec![0.; 10000];
        let mut r = l.clone();
        let mut first = 0;
        for &block in pattern.iter().cycle() {
            if first == l.len() {
                break;
            }
            let frames = block.min(l.len() - first);
            let span = tempo.span_for_block(first as u64, frames, 48000., None);
            warp.prefetch(&mut player, frames, &span, &map, mode)
                .unwrap();
            fill(&mut job);
            let report = warp
                .process_block(
                    &mut player,
                    &mut [&mut l[first..], &mut r[first..]],
                    frames,
                    &span,
                    &map,
                    mode,
                )
                .unwrap();
            assert_eq!(report, WarpRead::default());
            first += frames;
        }
        for (x, y) in l.iter().zip(r) {
            assert_eq!(*x, -y);
        }
        l
    };
    let blocks = [1, 17, 63, 128, 511];
    let plain = render(WarpMode::Wsola, false, &blocks);
    let locked = render(WarpMode::Wsola, true, &blocks);
    let fixed = render(WarpMode::Wsola, true, &[128]);
    let mapped = render(WarpMode::Varispeed, false, &blocks);
    for i in 0..locked.len() {
        let pos = map.beat_to_source_frame(i as f64 / 16000.);
        let distance = (pos - 3000.).abs().min((pos - 9000.).abs());
        if distance < 1100. {
            assert_eq!(locked[i], mapped[i]);
        }
        if distance > 1356. {
            assert_eq!(locked[i], plain[i]);
        }
        assert!((locked[i] - fixed[i]).abs() < 1e-6);
    }
    assert!(plain[4000].abs() < 0.1);
    assert_eq!(locked[4000], 0.75);
    assert_eq!(locked[8000], -0.5);
    for anchor in [4000, 8000] {
        let peaks = locked[anchor - 950..anchor + 950]
            .iter()
            .filter(|x| x.abs() > 0.35)
            .count();
        assert_eq!(peaks, 1);
    }
}

#[test]
fn transient_metadata_is_prepared_and_validated_before_use() {
    let make = || PagedWarp::new(2, 48000., 128).unwrap();
    assert!(matches!(
        make().with_transients(vec![1, 1], 128, 64),
        Err(WarpError::NonMonotonicSource)
    ));
    assert!(matches!(
        make().with_transients(vec![2, 1], 128, 64),
        Err(WarpError::NonMonotonicSource)
    ));
    assert!(matches!(
        make().with_transients(vec![1], 128, 0),
        Err(WarpError::InvalidFrames)
    ));
    let warp = make().with_transients(vec![0, 4096], 128, 64).unwrap();
    assert_eq!(warp.memory_bytes(), make().memory_bytes() + 16);
    let (_, mut player) = prepare(source(4096), 512, 4, 0);
    let map = WarpMap::from_bpm(120., 48000., 4096).unwrap();
    let span = TempoMap::constant(120., 4, 4)
        .unwrap()
        .span_for_block(0, 128, 48000., None);
    assert_eq!(
        warp.prefetch(&mut player, 128, &span, &map, WarpMode::Wsola),
        Err(WarpError::OutOfBounds)
    );
}

#[test]
fn missing_transient_taps_retain_the_scheduled_overlap_on_both_channels() {
    let map = WarpMap::from_bpm(120., 48000., 8192).unwrap();
    let tempo = TempoMap::constant(120., 4, 4).unwrap();
    let mut plain = PagedWarp::new(2, 48000., 128).unwrap();
    let mut protected = PagedWarp::new(2, 48000., 128)
        .unwrap()
        .with_transients(vec![4200], 256, 64)
        .unwrap();
    let (mut job, mut player) = prepare(source(8192), 512, 6, 0);
    let mode = WarpMode::Wsola;
    let start = tempo.span_for_block(0, 128, 48000., None);
    plain
        .prefetch(&mut player, 128, &start, &map, mode)
        .unwrap();
    fill(&mut job);
    for (source_start, misses) in [(0, 0), (4200, 128)] {
        let span = tempo.span_for_block(source_start, 128, 48000., None);
        let mut a = [0.; 128];
        let mut b = a;
        let mut x = a;
        let mut y = a;
        plain
            .process_block(&mut player, &mut [&mut a, &mut b], 128, &span, &map, mode)
            .unwrap();
        let report = protected
            .process_block(&mut player, &mut [&mut x, &mut y], 128, &span, &map, mode)
            .unwrap();
        assert_eq!(report.starved_frames, misses);
        assert_eq!(report.missed_grains, 0);
        assert!(a[127] > 0.);
        assert_eq!(a, x);
        assert_eq!(b, y);
    }
}
