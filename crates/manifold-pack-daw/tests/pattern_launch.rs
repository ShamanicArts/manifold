use manifold_node::{EventKind, TempoMap, TransportSpan};
use manifold_pack_daw::midi_clip::{
    CMD_SET_NOTES, MidiClip, PARAM_PATTERN_SLOT, PARAM_PLAY, PARAM_TRANSPOSE,
};

const SR: f64 = 8000.0;
const BEAT: usize = 4000;

fn bank() -> MidiClip {
    let mut clip = MidiClip::new(SR as f32);
    // Five and seven sixteenths. The A note sustains through the launch point.
    assert!(clip.receive_patterns(
        &[1., 1., 1.25, 1.75, 1.],
        &[0., 2., 60., 100., 1., 0., 0.25, 67., 120., 1.,]
    ));
    clip
}

type Events = Vec<(usize, EventKind)>;
fn drain(clip: &mut MidiClip, start: usize) -> Events {
    let mut buf = [(0, EventKind::AllNotesOff); 16];
    let count = clip.drain_midi_output_with_offsets(&mut buf);
    buf[..count]
        .iter()
        .map(|&(i, ev)| (start + i, ev))
        .collect()
}

fn run(clip: &mut MidiClip, start: usize, stop: usize, block: usize, host: bool) -> Events {
    let map = TempoMap::constant(120., 4, 4).unwrap();
    let mut out = Vec::new();
    for index in (start..stop).step_by(block) {
        let n = block.min(stop - index);
        let span = if host {
            map.span_for_block(index as u64, n, SR, None)
        } else {
            TransportSpan::inactive()
        };
        clip.process_block_with_span(n, span, None);
        out.extend(drain(clip, index));
    }
    out
}

fn on(note: u8, velocity: u8) -> EventKind {
    EventKind::NoteOn {
        channel: 0,
        note,
        velocity,
    }
}
fn off(note: u8) -> EventKind {
    EventKind::NoteOff { channel: 0, note }
}

#[test]
fn sustained_owner_is_released_once_before_new_origin_across_partitions() {
    for host in [false, true] {
        for block in [1, 113, 128, 513] {
            for request in [BEAT - 1, BEAT] {
                let mut clip = bank();
                let mut events = run(&mut clip, 0, request, block, host);
                clip.set_parameter(PARAM_TRANSPOSE, 5.);
                clip.set_parameter(PARAM_PATTERN_SLOT, 1.);
                assert_eq!(clip.pattern_status(), Some((0, true)));
                events.extend(run(&mut clip, request, 3 * BEAT + 1, block, host));
                assert_eq!(clip.pattern_status(), Some((1, false)));
                assert_eq!(
                    events,
                    [
                        (0, on(60, 100)),
                        (BEAT, off(60)),
                        (BEAT, on(72, 120)),
                        (5000, off(72)),
                        (11000, on(72, 120)),
                        (12000, off(72))
                    ],
                    "host={host}, block={block}, request={request}"
                );
            }
        }
    }
}

#[test]
fn after_boundary_defers_and_selecting_the_playing_slot_cancels() {
    let mut clip = bank();
    assert_eq!(run(&mut clip, 0, 4001, 128, true), [(0, on(60, 100))]);
    clip.set_parameter(PARAM_PATTERN_SLOT, 1.);
    assert_eq!(
        run(&mut clip, 4001, 8000, 113, true),
        [(5000, off(60)), (5000, on(60, 100))]
    );
    clip.set_parameter(PARAM_PATTERN_SLOT, 0.);
    assert!(run(&mut clip, 8000, 8001, 1, true).is_empty());
    assert_eq!(clip.pattern_status(), Some((0, false)));
    clip.set_parameter(PARAM_PATTERN_SLOT, 1.);
    assert_eq!(
        run(&mut clip, 8001, 12001, 128, true),
        [
            (10000, off(60)),
            (10000, on(60, 100)),
            (12000, off(60)),
            (12000, on(67, 120))
        ]
    );
}

#[test]
fn wrap_commits_once_and_stop_releases_the_same_pitch_only_once() {
    let mut clip = bank();
    run(&mut clip, 0, 3999, 128, true);
    assert!(clip.receive_patterns(&[2., 1., 1.75], &[0., 1., 60., 92., 1.]));
    clip.set_parameter(PARAM_PATTERN_SLOT, 1.);
    // Specify the supplied boundary explicitly to isolate the clip from
    // the host's conversion of loop time to integer frames.
    let span = TransportSpan {
        start_ppq: 3999.0 / 4000.0,
        end_ppq: 15.0 / 4000.0,
        loop_start_ppq: 0.0,
        loop_end_ppq: 1.0,
        loop_wrap_sample: 1,
        valid: true,
        ..TransportSpan::inactive()
    };
    let mut phase = [-1.; 16];
    clip.process_block_with_span(16, span, Some(&mut phase));
    assert_eq!(drain(&mut clip, 0), [(1, off(60)), (1, on(60, 92))]);
    assert_eq!(phase[1], 0.);
    clip.set_parameter(PARAM_PLAY, 0.);
    clip.process_block_with_span(16, span, None);
    clip.process_block_with_span(16, span, None);
    assert_eq!(drain(&mut clip, 0), [(0, off(60))]);
}

#[test]
fn reject_bad_or_live_overwrites_atomically_and_keep_command_one_immediate() {
    let mut clip = bank();
    assert!(!clip.receive_patterns(
        &[1., 1., 4., 4., 1.],
        &[0., 0.5, 52., 110., 1., 0., 0.5, 88., f32::NAN, 1.]
    ));
    assert_eq!(run(&mut clip, 0, 1000, 128, true), [(0, on(60, 100))]);
    assert!(!clip.receive_patterns(&[1., 1., 4., 4., 0.], &[]));
    assert!(!clip.receive_patterns(&[2., 0., 4.], &[]));
    assert!(!clip.receive_patterns(&[2., 1., 4.], &[0.; 513 * 5]));
    assert!(!clip.receive_patterns(&[2., 1., 4.], &[4., 0.25, 64., 100., 1.]));
    clip.set_parameter(PARAM_PATTERN_SLOT, 1.);
    assert_eq!(
        run(&mut clip, 1000, 4001, 113, true),
        [(4000, off(60)), (4000, on(67, 120))]
    );
    assert!(clip.apply_command(CMD_SET_NOTES, &[1.5, 0.25, 48., 110., 1.]));
    assert_eq!(clip.pattern_status(), None);
    assert_eq!(
        run(&mut clip, 4001, 6001, 128, true),
        [(5000, off(67)), (6000, on(48, 110))]
    );
}

#[test]
fn fresh_mid_grid_request_waits_for_the_next_boundary() {
    let mut clip = bank();
    clip.set_parameter(PARAM_PATTERN_SLOT, 1.);
    assert_eq!(run(&mut clip, 1500, 4001, 128, true), [(4000, on(67, 120))]);
}

#[test]
fn a_missing_span_and_the_local_clock_share_launch_ownership_and_phase() {
    use manifold_node::TransportState;
    for direct in [false, true] {
        for capacity in [0, 3, 96] {
            let mut clip = bank();
            let start = BEAT - 24;
            assert_eq!(run(&mut clip, 0, start, 113, true), [(0, on(60, 100))]);
            clip.set_parameter(PARAM_PATTERN_SLOT, 1.);
            let mut phase = [-1.0; 96];
            let out = Some(&mut phase[..capacity]);
            if direct {
                clip.process_block(96, TransportState::inactive(), out);
            } else {
                // Invalid host fields must be ignored. Continue from the
                // last exact end, including quantum crossings inside a block.
                let missing = TransportSpan {
                    start_ppq: f64::NAN,
                    end_ppq: f64::INFINITY,
                    loop_wrap_sample: 1,
                    ..TransportSpan::inactive()
                };
                clip.process_block_with_span(96, missing, out);
            }
            assert_eq!(
                drain(&mut clip, start),
                [(BEAT, off(60)), (BEAT, on(67, 120))]
            );
            assert_eq!(clip.pattern_status(), Some((1, false)));
            if capacity == 96 {
                assert!((phase[23] - (3999. / 5000.)).abs() < 1e-6);
                assert!(phase[24].abs() < 1e-6);
                assert!((phase[25] - (1. / 7000.)).abs() < 1e-6);
            }
            assert_eq!(
                run(&mut clip, start + 96, 5001, 113, true),
                [(5000, off(67))]
            );
            assert!(clip.apply_command(CMD_SET_NOTES, &[1.5, 0.25, 48., 110., 1.]));
            assert_eq!(
                run(&mut clip, 5001, 7001, 113, false),
                [(6000, on(48, 110)), (7000, off(48))]
            );
        }
    }
}
