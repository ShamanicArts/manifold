use manifold_node::{MeterPoint, TempoCurve, TempoMap, TempoPoint};
use manifold_stream::{WarpEngine, WarpError, WarpMap, WarpMarker, WarpMode};

const SAMPLE_RATE: u32 = 48_000;
const CHANNELS: usize = 2;

fn make_sine_stereo(frames: usize, frequency: f64, amplitude: f64) -> [Vec<f32>; 2] {
    let mut left = Vec::with_capacity(frames);
    let mut right = Vec::with_capacity(frames);
    for frame in 0..frames {
        let time = frame as f64 / f64::from(SAMPLE_RATE);
        let phase = 2.0 * std::f64::consts::PI * frequency * time;
        left.push((phase.sin() * amplitude) as f32);
        right.push(((phase + 0.7).sin() * amplitude * 0.8) as f32);
    }
    [left, right]
}

fn render_constant_speed(
    source: &[Vec<f32>; CHANNELS],
    total_frames: usize,
    speed: f64,
    block_pattern: &[usize],
) -> [Vec<f32>; 2] {
    let source_frames = source[0].len();
    let frames_per_beat = speed * f64::from(SAMPLE_RATE);
    let beat_end = source_frames as f64 / frames_per_beat;
    let map = WarpMap::new(
        vec![
            WarpMarker {
                beat: 0.0,
                source_frame: 0.0,
            },
            WarpMarker {
                beat: beat_end,
                source_frame: source_frames as f64,
            },
        ],
        source_frames as u64,
    )
    .unwrap();
    let tempo = TempoMap::constant(60.0, 4, 4).unwrap();
    let max_block = block_pattern.iter().copied().max().unwrap_or(512);
    let mut engine = WarpEngine::new(CHANNELS, f64::from(SAMPLE_RATE), max_block).unwrap();
    let mut left = Vec::with_capacity(total_frames);
    let mut right = Vec::with_capacity(total_frames);
    let mut block_index = 0usize;
    let mut rendered = 0usize;
    while rendered < total_frames {
        let block = block_pattern[block_index % block_pattern.len()]
            .min(total_frames - rendered)
            .min(max_block);
        block_index += 1;
        let span = tempo.span_for_block(rendered as u64, block, f64::from(SAMPLE_RATE), None);
        let mut out_l = vec![0.0f32; block];
        let mut out_r = vec![0.0f32; block];
        let source_views: [&[f32]; 2] = [&source[0], &source[1]];
        let mut out_views: [&mut [f32]; 2] = [&mut out_l, &mut out_r];
        engine
            .process_block(
                &source_views,
                &mut out_views,
                block,
                &span,
                &map,
                WarpMode::Wsola,
            )
            .unwrap();
        left.extend_from_slice(&out_l);
        right.extend_from_slice(&out_r);
        rendered += block;
    }
    [left, right]
}

fn rising_crossing_times(signal: &[f32]) -> Vec<f64> {
    let mut times = Vec::new();
    for index in 1..signal.len() {
        let previous = signal[index - 1];
        let current = signal[index];
        if previous <= 0.0 && current > 0.0 {
            let denominator = f64::from(current - previous);
            let fraction = if denominator.abs() > 1e-12 {
                -f64::from(previous) / denominator
            } else {
                0.0
            };
            times.push(index as f64 - 1.0 + fraction);
        }
    }
    times
}

fn measured_frequency(signal: &[f32]) -> f64 {
    let crossings = rising_crossing_times(signal);
    assert!(crossings.len() > 20, "too few zero crossings");
    let cycles = (crossings.len() - 1) as f64;
    let span = crossings[crossings.len() - 1] - crossings[0];
    cycles * f64::from(SAMPLE_RATE) / span
}

#[test]
fn warp_map_validates_and_round_trips() {
    let total = 96_000u64;
    let markers = vec![
        WarpMarker {
            beat: 0.0,
            source_frame: 0.0,
        },
        WarpMarker {
            beat: 4.0,
            source_frame: 12_000.0,
        },
        WarpMarker {
            beat: 8.5,
            source_frame: 40_000.0,
        },
        WarpMarker {
            beat: 16.0,
            source_frame: total as f64,
        },
    ];
    let map = WarpMap::new(markers.clone(), total).unwrap();
    assert_eq!(map.markers().len(), 4);
    assert_eq!(map.total_source_frames(), total);
    for marker in &markers {
        let frame = map.beat_to_source_frame(marker.beat);
        assert!((frame - marker.source_frame).abs() < 1e-9);
        let beat = map.source_frame_to_beat(marker.source_frame);
        assert!((beat - marker.beat).abs() < 1e-9);
    }
    for step in 0..=200 {
        let beat = f64::from(step) * 0.08;
        let frame = map.beat_to_source_frame(beat);
        let round_trip = map.source_frame_to_beat(frame);
        assert!(
            (round_trip - beat).abs() < 1e-9,
            "round trip mismatch at beat {beat}: got {round_trip}"
        );
    }
    assert!(map.source_frames_per_beat(2.0) > 0.0);
    assert_eq!(map.beat_to_source_frame(-5.0), 0.0);
    assert_eq!(map.beat_to_source_frame(100.0), total as f64);
    assert_eq!(map.source_frame_to_beat(1.0e9), 16.0);
    assert!(map.beat_to_source_frame(f64::NAN).is_finite());
    assert!(map.source_frame_to_beat(f64::INFINITY).is_finite());

    let from_bpm = WarpMap::from_bpm(120.0, 48_000.0, 48_000).unwrap();
    assert!((from_bpm.beat_to_source_frame(1.0) - 24_000.0).abs() < 1e-9);
    assert!((from_bpm.source_frames_per_beat(0.5) - 24_000.0).abs() < 1e-9);

    assert_eq!(
        WarpMap::new(
            vec![WarpMarker {
                beat: 0.0,
                source_frame: 0.0
            }],
            total
        )
        .unwrap_err(),
        WarpError::TooFewMarkers
    );
    assert_eq!(
        WarpMap::new(
            vec![
                WarpMarker {
                    beat: 0.0,
                    source_frame: 0.0,
                },
                WarpMarker {
                    beat: f64::NAN,
                    source_frame: 1.0,
                },
            ],
            total
        )
        .unwrap_err(),
        WarpError::NonFinite
    );
    assert_eq!(
        WarpMap::new(
            vec![
                WarpMarker {
                    beat: 2.0,
                    source_frame: 0.0,
                },
                WarpMarker {
                    beat: 1.0,
                    source_frame: 100.0,
                },
            ],
            total
        )
        .unwrap_err(),
        WarpError::NonMonotonicBeat
    );
    assert_eq!(
        WarpMap::new(
            vec![
                WarpMarker {
                    beat: 0.0,
                    source_frame: 0.0,
                },
                WarpMarker {
                    beat: 1.0,
                    source_frame: 100.0,
                },
                WarpMarker {
                    beat: 2.0,
                    source_frame: 50.0,
                },
            ],
            total
        )
        .unwrap_err(),
        WarpError::NonMonotonicSource
    );
    assert_eq!(
        WarpMap::new(
            vec![
                WarpMarker {
                    beat: 0.0,
                    source_frame: 0.0,
                },
                WarpMarker {
                    beat: 1.0,
                    source_frame: total as f64 + 1.0,
                },
            ],
            total
        )
        .unwrap_err(),
        WarpError::OutOfBounds
    );
    assert!(WarpMap::from_bpm(0.0, 48_000.0, total).is_err());
    assert!(WarpMap::from_bpm(120.0, f64::NAN, total).is_err());
}

#[test]
fn subnormal_beat_span_keeps_slope_queries_finite() {
    let subnormal = f64::from_bits(1);
    assert!(subnormal > 0.0);
    let total = 100u64;
    let map = WarpMap::new(
        vec![
            WarpMarker {
                beat: 0.0,
                source_frame: 0.0,
            },
            WarpMarker {
                beat: subnormal,
                source_frame: 1.0,
            },
        ],
        total,
    )
    .unwrap();
    let slope = map.source_frames_per_beat(0.0);
    assert!(slope.is_finite(), "subnormal beat span produced {slope}");
    assert_eq!(slope, 0.0);
    assert!(map.beat_to_source_frame(0.0).is_finite());
    assert!(map.source_frame_to_beat(0.5).is_finite());
}

#[test]
fn wsola_stretch_preserves_pitch_unity_and_is_click_free() {
    let source_frames = 72_000usize;
    let source = make_sine_stereo(source_frames, 440.0, 0.5);
    let output_frames = 24_000usize;

    for speed in [1.0f64, 0.75, 1.5] {
        let rendered = render_constant_speed(&source, output_frames, speed, &[512]);
        for channel in &rendered {
            assert!(
                channel.iter().all(|sample| sample.is_finite()),
                "non-finite WSOLA output at speed {speed}"
            );
        }
        let left = &rendered[0];
        let analysis = &left[4_000..20_000];
        let frequency = measured_frequency(analysis);
        assert!(
            (frequency - 440.0).abs() <= 440.0 * 0.03,
            "speed {speed}: pitch drift, measured {frequency:.2} Hz"
        );
        let rms = (analysis.iter().map(|s| s * s).sum::<f32>() / analysis.len() as f32).sqrt();
        if (speed - 1.0).abs() < 1e-9 {
            let expected_rms = 0.5 / 2.0f32.sqrt();
            assert!(
                (rms - expected_rms).abs() <= expected_rms * 0.1,
                "1.0x WSOLA RMS {rms} far from unity {expected_rms}"
            );
        } else {
            assert!(
                (0.2..0.6).contains(&rms),
                "speed {speed}: unexpected WSOLA RMS {rms}"
            );
        }
        let max_step = left
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_step < 0.12,
            "speed {speed}: WSOLA discontinuity {max_step} exceeded bound"
        );
    }

    // Silence and short/edge-clamped sources must stay strictly finite.
    let silence = [vec![0.0f32; 8_192], vec![0.0f32; 8_192]];
    let rendered_silence = render_constant_speed(&silence, 4_096, 1.0, &[512]);
    for channel in &rendered_silence {
        assert!(channel.iter().all(|s| s.is_finite()));
        assert!(channel.iter().all(|s| s.abs() < 1e-6));
    }
    let short = [vec![0.1f32; 64], vec![-0.1f32; 64]];
    let rendered_short = render_constant_speed(&short, 2_048, 1.5, &[128, 256]);
    for channel in &rendered_short {
        assert!(channel.iter().all(|s| s.is_finite()));
    }
}

#[test]
fn warp_engine_follows_tempo_map_ramp_across_partitions() {
    let total_source = 96_000u64;
    let source = make_sine_stereo(total_source as usize, 220.0, 0.3);
    let tempo = TempoMap::new(
        vec![
            TempoPoint {
                ppq: 0.0,
                bpm: 90.0,
                curve: TempoCurve::Linear,
            },
            TempoPoint {
                ppq: 8.0,
                bpm: 150.0,
                curve: TempoCurve::Step,
            },
        ],
        vec![MeterPoint {
            ppq: 0.0,
            numerator: 4,
            denominator: 4,
        }],
    )
    .unwrap();
    let warp = WarpMap::new(
        vec![
            WarpMarker {
                beat: 0.0,
                source_frame: 0.0,
            },
            WarpMarker {
                beat: 4.0,
                source_frame: 24_000.0,
            },
            WarpMarker {
                beat: 8.0,
                source_frame: 48_000.0,
            },
            WarpMarker {
                beat: 16.0,
                source_frame: total_source as f64,
            },
        ],
        total_source,
    )
    .unwrap();

    let total_frames = 1_024usize;
    let render = |pattern: &[usize], mode: WarpMode| -> [Vec<f32>; 2] {
        let max_block = pattern.iter().copied().max().unwrap_or(512);
        let mut engine = WarpEngine::new(CHANNELS, f64::from(SAMPLE_RATE), max_block).unwrap();
        let mut left = Vec::with_capacity(total_frames);
        let mut right = Vec::with_capacity(total_frames);
        let mut rendered = 0usize;
        let mut index = 0usize;
        while rendered < total_frames {
            let block = pattern[index % pattern.len()].min(total_frames - rendered);
            index += 1;
            let span = tempo.span_for_block(rendered as u64, block, f64::from(SAMPLE_RATE), None);
            assert!(span.valid);
            let mut out_l = vec![0.0f32; block];
            let mut out_r = vec![0.0f32; block];
            let source_views: [&[f32]; 2] = [&source[0], &source[1]];
            let mut out_views: [&mut [f32]; 2] = [&mut out_l, &mut out_r];
            engine
                .process_block(&source_views, &mut out_views, block, &span, &warp, mode)
                .unwrap();
            left.extend_from_slice(&out_l);
            right.extend_from_slice(&out_r);
            rendered += block;
        }
        [left, right]
    };

    let whole_partition = render(&[512], WarpMode::Varispeed);
    let split_pattern = [17usize, 64, 113, 29, 128, 161];
    let split_partition = render(&split_pattern, WarpMode::Varispeed);
    let mut max_diff = 0.0f32;
    for channel in 0..CHANNELS {
        assert!(
            whole_partition[channel]
                .iter()
                .all(|sample| sample.is_finite())
        );
        for (a, b) in whole_partition[channel]
            .iter()
            .zip(&split_partition[channel])
        {
            max_diff = max_diff.max((a - b).abs());
        }
    }
    assert!(
        max_diff < 1e-4,
        "varispeed partition mismatch max diff {max_diff}"
    );

    let wsola_whole = render(&[512], WarpMode::Wsola);
    let wsola_split = render(&split_pattern, WarpMode::Wsola);
    for channel in 0..CHANNELS {
        assert!(wsola_whole[channel].iter().all(|sample| sample.is_finite()));
        assert!(wsola_split[channel].iter().all(|sample| sample.is_finite()));
    }

    // Exact marker alignment through a mid-block loop wrap.
    let mut wrapped_span = tempo.span_for_block(0, 64, f64::from(SAMPLE_RATE), Some((0.0, 0.25)));
    wrapped_span.loop_wrap_sample = 32;
    let mut engine = WarpEngine::new(CHANNELS, f64::from(SAMPLE_RATE), 64).unwrap();
    let mut out_l = vec![0.0f32; 64];
    let mut out_r = vec![0.0f32; 64];
    let source_views: [&[f32]; 2] = [&source[0], &source[1]];
    let mut out_views: [&mut [f32]; 2] = [&mut out_l, &mut out_r];
    engine
        .process_block(
            &source_views,
            &mut out_views,
            64,
            &wrapped_span,
            &warp,
            WarpMode::Varispeed,
        )
        .unwrap();
    assert!(out_l.iter().all(|sample| sample.is_finite()));
    assert!(out_r.iter().all(|sample| sample.is_finite()));
}

#[test]
fn varispeed_loop_wrap_and_mode_switch_are_click_free() {
    // Non-integer-cycle tone so raw sample[end] != sample[0] by a large step (~0.5).
    let source_frames = 48_000usize;
    let source = make_sine_stereo(source_frames, 164.81, 0.5);
    let map = WarpMap::from_bpm(120.0, f64::from(SAMPLE_RATE), source_frames as u64).unwrap();
    let tempo = TempoMap::constant(96.0, 4, 4).unwrap();
    let mut engine = WarpEngine::new(CHANNELS, f64::from(SAMPLE_RATE), 256).unwrap();

    // Render across a full 2-beat loop wrap (1.25 s @ 96 BPM -> 60_000 frames) plus a live mode switch.
    let mut out_l = Vec::with_capacity(70_000);
    let mut rendered = 0usize;
    while rendered < 70_000 {
        let block = 256usize.min(70_000 - rendered);
        let span = tempo.span_for_block(
            rendered as u64,
            block,
            f64::from(SAMPLE_RATE),
            Some((0.0, 2.0)),
        );
        let mode = if rendered >= 65_000 {
            WarpMode::Wsola
        } else {
            WarpMode::Varispeed
        };
        let mut bl = vec![0.0f32; block];
        let mut br = vec![0.0f32; block];
        let src_views: [&[f32]; 2] = [&source[0], &source[1]];
        let mut out_views: [&mut [f32]; 2] = [&mut bl, &mut br];
        engine
            .process_block(&src_views, &mut out_views, block, &span, &map, mode)
            .unwrap();
        out_l.extend_from_slice(&bl);
        rendered += block;
    }

    assert!(out_l.iter().all(|s| s.is_finite()));
    // Natural peak derivative of 164.81 Hz amp 0.5 sine at 0.8x speed is ~0.0086/sample.
    // Without de-clicking, the loop wrap creates a >0.25 step cliff!
    let max_step = out_l
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    assert!(
        max_step < 0.03,
        "varispeed loop wrap or mode switch clicked with max_step={max_step:.5}"
    );
}

#[test]
fn varispeed_positioned_high_speed_plays_cleanly_and_crossfades_on_seek() {
    let source_frames = 32_000usize;
    let mut src_l = Vec::with_capacity(source_frames);
    let mut src_r = Vec::with_capacity(source_frames);
    for i in 0..source_frames {
        let phase = 2.0 * std::f64::consts::PI * 10.0 * (i as f64 / f64::from(SAMPLE_RATE));
        src_l.push((0.7 * phase.sin()) as f32);
        src_r.push((0.6 * phase.cos()) as f32);
    }

    let rate = 20.0f64;
    let block = 128usize;
    let mut engine = WarpEngine::new(CHANNELS, f64::from(SAMPLE_RATE), block).unwrap();
    let src_views: [&[f32]; 2] = [&src_l, &src_r];

    let mut cursor = 0.0f64;
    for blk in 0..4usize {
        let mut out_l = vec![0.0f32; block];
        let mut out_r = vec![0.0f32; block];
        let mut out_views: [&mut [f32]; 2] = [&mut out_l, &mut out_r];
        engine
            .process_block_positioned(
                &src_views,
                0.0,
                &mut out_views,
                block,
                cursor,
                rate,
                WarpMode::Varispeed,
            )
            .unwrap();
        for i in 0..block {
            let pos = (cursor + i as f64 * rate) as usize;
            let expected_l = src_l[pos];
            let expected_r = src_r[pos];
            assert!(
                (out_l[i] - expected_l).abs() < 1e-4,
                "block {blk} frame {i}: left got {}, expected {expected_l}",
                out_l[i]
            );
            assert!(
                (out_r[i] - expected_r).abs() < 1e-4,
                "block {blk} frame {i}: right got {}, expected {expected_r}",
                out_r[i]
            );
        }
        cursor += block as f64 * rate;
    }

    // Genuine seek jump at 20.0x must still trigger the de-click crossfader and
    // finish cleanly into the target waveform.
    let mut seek_l = vec![0.0f32; block];
    let mut seek_r = vec![0.0f32; block];
    let last_l = src_l[(cursor - rate) as usize];
    let jump_target = 25_000.0f64;
    let mut out_views: [&mut [f32]; 2] = [&mut seek_l, &mut seek_r];
    engine
        .process_block_positioned(
            &src_views,
            0.0,
            &mut out_views,
            block,
            jump_target,
            rate,
            WarpMode::Varispeed,
        )
        .unwrap();
    assert!(
        (seek_l[0] - last_l).abs() < (src_l[jump_target as usize] - last_l).abs() + 0.05,
        "expected crossfade smoothing on genuine seek at 20x"
    );
    // Continue for another block so the 4 ms crossfade completes and tracks target exactly.
    let next_cursor = jump_target + block as f64 * rate;
    let mut settle_l = vec![0.0f32; block];
    let mut settle_r = vec![0.0f32; block];
    let mut out_views: [&mut [f32]; 2] = [&mut settle_l, &mut settle_r];
    engine
        .process_block_positioned(
            &src_views,
            0.0,
            &mut out_views,
            block,
            next_cursor,
            rate,
            WarpMode::Varispeed,
        )
        .unwrap();
    let tail_pos = (next_cursor + (block - 1) as f64 * rate) as usize;
    assert!(
        (settle_l[block - 1] - src_l[tail_pos]).abs() < 1e-4,
        "crossfade after seek at 20x must complete cleanly"
    );
}

#[test]
fn wsola_preserves_the_last_partial_window_and_stays_silent_after_eof() {
    use manifold_stream::WSOLA_HOP_FRAMES as HOP;

    for len in [HOP - 3, HOP + 137, 2 * HOP, 24_000] {
        // Two distinct nonperiodic signals expose accidental reuse of any
        // earlier grain, even when the file is shorter than one window.
        let mut seed = 73u32;
        let source: [Vec<f32>; 2] = std::array::from_fn(|_| {
            (0..len)
                .map(|_| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    seed as f32 / 4294967296.0 - 0.5
                })
                .collect()
        });
        let output = render_constant_speed(&source, len + 3 * HOP, 1.0, &[1, 17, 32, 63, 128, 511]);
        for (input, rendered) in source.iter().zip(&output) {
            // Allow the existing first half-window fade-in.
            for i in HOP..len {
                assert!(
                    (rendered[i] - input[i]).abs() < 1e-6,
                    "unity playback diverged at sample {i} of {len}"
                );
            }
            assert!(
                rendered[len..].iter().all(|&x| x == 0.0),
                "replayed a grain at EOF in a {len}-frame file"
            );
        }
    }
}

#[test]
fn wsola_positioned_drains_the_overlap_when_the_read_cursor_passes_the_cache() {
    use manifold_stream::WSOLA_HOP_FRAMES as HOP;

    let mut engine = WarpEngine::new(1, 48_000.0, HOP).unwrap();
    let source = [0.25; 2 * HOP];
    let mut out = [0.0; HOP];
    let base = 12_345.0;
    for block in 0..4 {
        engine
            .process_block_positioned(
                &[&source],
                base,
                &mut [&mut out],
                HOP,
                base + (block * 2 * HOP) as f64,
                2.0,
                WarpMode::Wsola,
            )
            .unwrap();
        match block {
            0 => assert!(out[HOP - 1] > 0.24),
            1 => {
                assert!(out[0] > 0.24);
                assert!(out[HOP - 1] < 0.001);
            }
            _ => assert!(out.iter().all(|&sample| sample == 0.0)),
        }
    }
}
