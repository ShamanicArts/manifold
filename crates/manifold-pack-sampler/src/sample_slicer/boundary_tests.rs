use super::*;

fn setup(frames: usize, rate: f32, count: usize) -> SampleSlicer {
    let mut s = SampleSlicer::new(48_000.0);
    let pcm = (0..frames)
        .flat_map(|i| [i as f32 / frames as f32; 2])
        .collect();
    assert!(s.load_stereo(pcm, rate));
    assert!(s.set_equal_slices(count));
    s
}

fn trace(s: &mut SampleSlicer, n: usize) -> Vec<(usize, [u32; 4])> {
    let mut events = vec![];
    for i in 0..n {
        let (audio, b) = s.process_sample_with_boundaries(None);
        assert!(audio.iter().all(|x| x.is_finite()));
        if b != SliceBoundaries::default() {
            events.push((i, b.lanes().map(|v| v as u32)));
        }
    }
    events
}

#[test]
fn natural_end_uses_half_open_frames_in_both_directions() {
    for (rate, frames) in [(48000.0, 4800), (44100.0, 4410), (96000.0, 9600)] {
        for reverse in [false, true] {
            for (speed, expected) in [(0.5, 9600), (1.0, 4800), (1.5, 3200), (2.0, 2400)] {
                let mut s = setup(frames * 10, rate, 10);
                assert!(s.set_parameter(PARAM_SPEED, speed));
                assert!(s.trigger_slice(3, 1.0, reverse));
                let lane = if reverse { [0, 1, 0, 0] } else { [1, 0, 0, 0] };
                assert_eq!(
                    trace(&mut s, expected + 720),
                    vec![(expected, lane)],
                    "rate={rate}, reverse={reverse}, speed={speed}"
                );
            }
        }
    }
}

#[test]
fn fractional_wrap_carries_remainder_and_multiple_laps_survive_one_sample() {
    for reverse in [false, true] {
        let mut s = setup(10, 48000.0, 2);
        assert!(s.set_parameter(PARAM_LOOP_SLICE, 1.0));
        assert!(s.set_parameter(PARAM_SPEED, 1.5));
        assert!(s.trigger_slice(0, 1.0, reverse));
        let lane = if reverse { [0, 0, 0, 1] } else { [0, 0, 1, 0] };
        assert_eq!(
            trace(&mut s, 15),
            vec![(4, lane), (7, lane), (10, lane), (14, lane)]
        );
        assert!(s.set_parameter(PARAM_SPEED, 4.0));
        assert!(s.set_parameter(PARAM_PITCH, 24.0));
        s.reset();
        assert!(s.trigger_slice(1, 1.0, reverse));
        let lane = if reverse { [0, 0, 0, 3] } else { [0, 0, 3, 0] };
        assert_eq!(trace(&mut s, 4), vec![(1, lane), (2, lane), (3, lane)]);
    }
}

#[test]
fn exact_wrap_reads_each_sample_once_including_both_endpoints() {
    let mut s = setup(12, 48000.0, 3);
    assert!(s.set_parameter(PARAM_LOOP_SLICE, 1.0));
    for reverse in [false, true] {
        s.reset();
        assert!(s.trigger_slice(1, 1.0, reverse));
        let slot = s.last_triggered_voice.unwrap();
        for i in 0..24 {
            let expected = if reverse { 7 - i % 4 } else { 4 + i % 4 };
            assert_eq!(s.voices[slot].position, expected as f64);
            let (_, due) = s.process_sample_with_boundaries(None);
            assert_eq!(due != SliceBoundaries::default(), i > 0 && i % 4 == 0);
        }
    }
}

#[test]
fn simultaneous_finishes_are_counts_and_a_voice_steal_never_finishes_early() {
    let mut s = setup(1024, 48000.0, 8);
    assert!(s.set_parameter(PARAM_CHOKE, 0.0));
    for i in 0..8 {
        let mut slice = s.slice(i).unwrap();
        slice.choke_group = 0;
        assert!(s.set_slice(i, slice));
        assert!(s.trigger_slice(i, 1.0, i >= 5));
    }
    assert!(trace(&mut s, 17).is_empty());
    // The ninth strike steals one forward voice.
    assert!(s.trigger_slice(0, 1.0, false));
    assert_eq!(
        trace(&mut s, 256),
        vec![(111, [4, 3, 0, 0]), (128, [1, 0, 0, 0])]
    );
}

#[test]
fn release_choke_scratch_and_source_replacement_do_not_make_clocks() {
    let mut s = setup(2048, 48000.0, 8);
    assert!(s.set_parameter(PARAM_ONE_SHOT, 0.0));
    assert!(s.trigger_slice(0, 1.0, false));
    assert!(trace(&mut s, 246).is_empty());
    s.event(EventKind::NoteOff {
        channel: 0,
        note: 60,
    });
    assert!(trace(&mut s, 32).is_empty());
    assert!(s.trigger_slice(1, 1.0, false));
    assert!(trace(&mut s, 242).is_empty());
    assert!(s.trigger_slice(2, 1.0, true));
    assert!(trace(&mut s, 32).is_empty());
    assert!(s.set_parameter(PARAM_SCRATCH_ENGAGE, 1.0));
    assert!(trace(&mut s, 3800).is_empty());
    s.reset();
    assert!(s.set_parameter(PARAM_SCRATCH_ENGAGE, 0.0));
    assert!(s.trigger_slice(1, 1.0, false));
    assert!(trace(&mut s, 256).is_empty());
    assert!(s.load_stereo(vec![0.0; 8192], 48000.0));
    assert!(trace(&mut s, 20).is_empty());
}

#[test]
fn crossing_survives_a_state_transfer_on_the_exact_block_boundary() {
    let mut a = setup(512, 48000.0, 4);
    assert!(a.trigger_slice(1, 1.0, true));
    assert!(trace(&mut a, 128).is_empty());
    let mut b = SampleSlicer::new(48000.0);
    assert!(b.transfer_owned_history(&mut a));
    assert_eq!(trace(&mut b, 1024), vec![(0, [0, 1, 0, 0])]);
    assert!(b.trigger_slice(2, 1.0, false));
    assert!(trace(&mut b, 128).is_empty());
    b.reset();
    assert!(trace(&mut b, 64).is_empty());
}

#[test]
fn speed_cv_and_stretch_move_the_owner_clock_without_polling_meters() {
    let mut s = setup(2048, 48000.0, 2);
    assert!(s.set_parameter(PARAM_STRETCH, 0.5));
    assert!(s.set_parameter(PARAM_STRETCH_MODE, STRETCH_MODE_TAPE as f32));
    assert!(s.set_parameter(PARAM_PLAY_START, 0.25));
    assert!(s.trigger_slice(0, 1.0, true));
    for _ in 0..768 {
        let (_, events) = s.process_sample_with_boundaries(Some(2.0));
        assert_eq!(events, SliceBoundaries::default());
    }
    assert_eq!(trace(&mut s, 512), vec![(0, [0, 1, 0, 0])]);
}
