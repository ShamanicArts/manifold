//! Wave 1 `w1-pack-sync` behavioral tests for DAW pack nodes driven by
//! sub-block `TransportSpan`s.

use manifold_node::{
    EventKind, MeterPoint, TempoCurve, TempoMap, TempoPoint, TransportSpan, TransportState,
};
use manifold_pack_daw::automation_lane::{
    AutomationLane, PARAM_LOOP, PARAM_PRESET, PARAM_SMOOTH_MS,
};
use manifold_pack_daw::clip_player::{
    ClipPlayer, PARAM_CLIP_BPM, PARAM_FADE_MS, PARAM_LOOP_MODE, PARAM_PLAY, PARAM_QUANTIZE,
    PARAM_REGION_LENGTH_BEATS, PARAM_REGION_START_BEAT, PARAM_SPEED,
};
use manifold_pack_daw::midi_clip::{
    CMD_SET_NOTES, MidiClip, PARAM_GATE_SCALE, PARAM_LENGTH_BEATS, PARAM_PLAY as MIDI_PLAY,
    PARAM_SWING, PARAM_TRANSPOSE,
};

const SR: f64 = 48_000.0;

fn ramp_map() -> TempoMap {
    TempoMap::new(
        vec![
            TempoPoint {
                ppq: 0.0,
                bpm: 100.0,
                curve: TempoCurve::Linear,
            },
            TempoPoint {
                ppq: 4.0,
                bpm: 140.0,
                curve: TempoCurve::Step,
            },
            TempoPoint {
                ppq: 8.0,
                bpm: 140.0,
                curve: TempoCurve::Exponential,
            },
            TempoPoint {
                ppq: 12.0,
                bpm: 90.0,
                curve: TempoCurve::Step,
            },
        ],
        vec![],
    )
    .unwrap()
}

fn temp_ramp_map() -> TempoMap {
    TempoMap::new(
        vec![
            TempoPoint {
                ppq: 0.0,
                bpm: 100.0,
                curve: TempoCurve::Linear,
            },
            TempoPoint {
                ppq: 4.0,
                bpm: 160.0,
                curve: TempoCurve::Step,
            },
        ],
        vec![],
    )
    .unwrap()
}

fn irregular() -> [usize; 6] {
    [17, 64, 113, 29, 128, 161]
}

fn max_abs_diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(&x, &y)| (x - y).abs())
        .fold(0.0, f32::max)
}

fn run_automation(
    map: &TempoMap,
    loop_bounds: Option<(f64, f64)>,
    start_sample: u64,
    partition: &[usize],
) -> Vec<f32> {
    let mut lane = AutomationLane::new(SR as f32);
    lane.set_parameter(PARAM_LOOP, 1.0);
    lane.set_parameter(PARAM_SMOOTH_MS, 4.0);
    lane.set_parameter(PARAM_PRESET, 1.0);
    let mut output = Vec::with_capacity(partition.iter().sum());
    let mut offset = start_sample;
    for &frames in partition {
        let span = map.span_for_block(offset, frames, SR, loop_bounds);
        let mut block = vec![0.0f32; frames];
        lane.process_control_with_span(span, &mut block);
        output.extend_from_slice(&block);
        offset += frames as u64;
    }
    output
}

#[test]
fn automation_lane_linear_exponential_and_loop_wrap_are_partition_invariant() {
    let map = ramp_map();
    let linear_base = (map.ppq_to_seconds(4.0) * SR).floor() as u64;
    let linear_end = map.seconds_to_ppq((linear_base as f64 + 0.001) / SR);
    let exp_base = (map.ppq_to_seconds(12.0) * SR).floor() as u64;
    let exp_end = map.seconds_to_ppq((exp_base as f64 + 0.001) / SR);
    let cases = [
        (
            "linear loop wrap",
            Some((0.0, linear_end)),
            linear_base.saturating_sub(200),
        ),
        (
            "exponential loop wrap",
            Some((8.0, exp_end)),
            exp_base.saturating_sub(200),
        ),
    ];
    let single = [1usize; 512];

    for (label, loop_bounds, start_sample) in cases {
        let baseline = run_automation(&map, loop_bounds, start_sample, &[512]);
        assert!(baseline.iter().all(|v| v.is_finite()), "{label}");
        let partitions: [&[usize]; 2] = [&irregular(), &single];
        for partition in partitions {
            let actual = run_automation(&map, loop_bounds, start_sample, partition);
            assert_eq!(actual.len(), baseline.len());
            let diff = max_abs_diff(&baseline, &actual);
            assert!(
                diff < 1e-6,
                "{label} partition {partition:?} drift {diff:e}"
            );
        }

        // Verify the span driven path actually sees the mid-block wrap.
        let span = map.span_for_block(start_sample, 512, SR, loop_bounds);
        assert!(
            span.loop_wrap_sample >= 0,
            "{label} expected mid-block wrap"
        );
    }

    // Legacy transport snapshot API remains callable and finite.
    let mut legacy = AutomationLane::new(SR as f32);
    let mut out = vec![0.0f32; 64];
    let transport = TransportState {
        playing: true,
        tempo_bpm: 120.0,
        ppq_position: 1.0,
        bar_start_ppq: 0.0,
        time_sig_num: 4,
        time_sig_den: 4,
        valid: true,
    };
    legacy.process_control(transport, &mut out);
    assert!(out.iter().all(|v| v.is_finite()));
}

fn test_pcm() -> Vec<f32> {
    let frames = 6_000usize;
    let mut data = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let x = i as f32 / frames as f32;
        let left = 0.2 + 0.01 * (x * std::f32::consts::TAU).sin();
        let right = 0.1 + 0.01 * x;
        data.push(left);
        data.push(right);
    }
    data
}

fn run_clip_region(
    map: &TempoMap,
    loop_bounds: Option<(f64, f64)>,
    start_sample: u64,
    partition: &[usize],
) -> (Vec<f32>, Vec<f32>) {
    let mut player = ClipPlayer::new(SR as f32);
    assert!(player.load_stereo_interleaved(&test_pcm(), SR as f32));
    assert!(player.set_parameter(PARAM_PLAY, 0.0));
    assert!(player.set_parameter(PARAM_QUANTIZE, 0.0));
    assert!(player.set_parameter(PARAM_LOOP_MODE, 0.0));
    assert!(player.set_parameter(PARAM_SPEED, 1.0));
    assert!(player.set_parameter(PARAM_CLIP_BPM, 120.0));
    assert!(player.set_parameter(PARAM_FADE_MS, 0.0));
    assert!(player.set_parameter(PARAM_REGION_START_BEAT, 8.0));
    assert!(player.set_parameter(PARAM_REGION_LENGTH_BEATS, 4.0));
    assert!(player.set_parameter(PARAM_PLAY, 1.0));

    let mut left = Vec::with_capacity(partition.iter().sum());
    let mut right = Vec::with_capacity(partition.iter().sum());
    let mut offset = start_sample;
    for &frames in partition {
        let span = map.span_for_block(offset, frames, SR, loop_bounds);
        let mut l = vec![0.0f32; frames];
        let mut r = vec![0.0f32; frames];
        player.process_planar_with_span(None, span, [&mut l, &mut r]);
        left.extend_from_slice(&l);
        right.extend_from_slice(&r);
        offset += frames as u64;
    }
    (left, right)
}

#[test]
fn clip_player_arrangement_region_is_partition_invariant_under_exp_ramp_and_wrap() {
    let map = ramp_map();
    let wrap_base = (map.ppq_to_seconds(12.0) * SR).floor() as u64;
    let loop_end = map.seconds_to_ppq((wrap_base as f64 + 0.001) / SR);
    let loop_bounds = Some((8.0, loop_end));
    let start_sample = wrap_base.saturating_sub(200);
    let span = map.span_for_block(start_sample, 512, SR, loop_bounds);
    assert!(span.loop_wrap_sample >= 0);

    let (base_l, base_r) = run_clip_region(&map, loop_bounds, start_sample, &[512]);
    assert!(base_l.iter().any(|&v| v.abs() > 1e-4));
    assert!(base_r.iter().any(|&v| v.abs() > 1e-4));

    let irregular_partition = irregular();
    let single = [1usize; 512];
    for partition in [&irregular_partition[..], &single[..]] {
        let (l, r) = run_clip_region(&map, loop_bounds, start_sample, partition);
        let dl = max_abs_diff(&base_l, &l);
        let dr = max_abs_diff(&base_r, &r);
        assert!(dl < 1e-6, "left PCM drift {dl:e} for {partition:?}");
        assert!(dr < 1e-6, "right PCM drift {dr:e} for {partition:?}");
    }
}

fn clip_with_pcm() -> ClipPlayer {
    let mut player = ClipPlayer::new(SR as f32);
    let mut data = vec![0.0f32; 2 * 512];
    for i in 0..512 {
        data[i * 2] = 0.5;
        data[i * 2 + 1] = 0.25;
    }
    assert!(player.load_stereo_interleaved(&data, SR as f32));
    assert!(player.set_parameter(PARAM_QUANTIZE, 2.0));
    assert!(player.set_parameter(PARAM_LOOP_MODE, 1.0));
    assert!(player.set_parameter(PARAM_FADE_MS, 0.0));
    assert!(player.set_parameter(PARAM_SPEED, 1.0));
    assert!(player.set_parameter(PARAM_CLIP_BPM, 0.0));
    player
}

#[test]
fn clip_player_quantized_bar_launch_follows_waits_for_meter_change_boundaries() {
    let map = TempoMap::new(
        vec![TempoPoint {
            ppq: 0.0,
            bpm: 120.0,
            curve: TempoCurve::Step,
        }],
        vec![
            MeterPoint {
                ppq: 0.0,
                numerator: 4,
                denominator: 4,
            },
            MeterPoint {
                ppq: 8.0,
                numerator: 7,
                denominator: 8,
            },
        ],
    )
    .unwrap();
    let loop_bounds: Option<(f64, f64)> = None;
    let mut player = clip_with_pcm();

    // Prime quantized launch state on an unarmed 4/4 block just before ppq 8.
    let boundary_44 = (map.ppq_to_sample(8.0, SR)).round() as u64;
    assert_eq!(boundary_44, 192_000);
    let prime_start = boundary_44 - 300;
    {
        let span = map.span_for_block(prime_start, 128, SR, loop_bounds);
        let mut l = vec![0.0f32; 128];
        let mut r = vec![0.0f32; 128];
        player.process_planar_with_span(None, span, [&mut l, &mut r]);
        assert!(l.iter().all(|&v| v == 0.0));
    }

    // Arm a bar-quantized launch; meter changes 4/4 -> 7/8 at ppq 8.
    assert!(player.set_parameter(PARAM_PLAY, 1.0));
    let armed_start = prime_start + 128;
    let frames = 512usize;
    let span = map.span_for_block(armed_start, frames, SR, loop_bounds);
    let mut l = vec![0.0f32; frames];
    let mut r = vec![0.0f32; frames];
    player.process_planar_with_span(None, span, [&mut l, &mut r]);
    let first_nonzero = l
        .iter()
        .position(|&v| v.abs() > 1e-6)
        .expect("launch should fire at the bar boundary");
    let trigger_abs = armed_start + first_nonzero as u64;
    assert_eq!(trigger_abs, boundary_44);
    assert!(l[..first_nonzero].iter().all(|&v| v == 0.0));
    assert!((l[first_nonzero] - 0.5).abs() < 1e-6);

    // Stop, prime state in the new 7/8 bar, then arm for the next bar boundary
    // (ppq 11.5, since 7/8 bars are 3.5 quarter-note beats long).
    assert!(player.set_parameter(PARAM_PLAY, 0.0));
    let boundary_78 = (map.ppq_to_sample(11.5, SR)).round() as u64;
    assert_eq!(boundary_78, 276_000);
    let prime_start_78 = boundary_78 - 200;
    {
        let span = map.span_for_block(prime_start_78, 128, SR, loop_bounds);
        assert_eq!((span.time_sig_num, span.time_sig_den), (7, 8));
        let mut l = vec![0.0f32; 128];
        let mut r = vec![0.0f32; 128];
        player.process_planar_with_span(None, span, [&mut l, &mut r]);
        assert!(l.iter().all(|&v| v == 0.0));
    }
    assert!(player.set_parameter(PARAM_PLAY, 1.0));
    let armed_start_78 = prime_start_78 + 128;
    let span = map.span_for_block(armed_start_78, frames, SR, loop_bounds);
    let mut l = vec![0.0f32; frames];
    let mut r = vec![0.0f32; frames];
    player.process_planar_with_span(None, span, [&mut l, &mut r]);
    let first_nonzero = l
        .iter()
        .position(|&v| v.abs() > 1e-6)
        .expect("launch should fire at the 7/8 bar boundary");
    assert_eq!(armed_start_78 + first_nonzero as u64, boundary_78);
}

fn configure_midi_clip(notes: &[(f32, f32, u8, u8)]) -> MidiClip {
    let mut clip = MidiClip::new(SR as f32);
    clip.set_parameter(MIDI_PLAY, 1.0);
    clip.set_parameter(PARAM_LENGTH_BEATS, 4.0);
    clip.set_parameter(PARAM_SWING, 0.0);
    clip.set_parameter(PARAM_TRANSPOSE, 0.0);
    clip.set_parameter(PARAM_GATE_SCALE, 0.1);
    let mut args = Vec::new();
    for &(beat, duration, note, velocity) in notes {
        args.extend_from_slice(&[beat, duration, note as f32, velocity as f32, 1.0]);
    }
    assert!(clip.apply_command(CMD_SET_NOTES, &args));
    clip
}

fn run_midi_clip(
    map: &TempoMap,
    loop_bounds: Option<(f64, f64)>,
    start_sample: u64,
    total_frames: usize,
    partition: &[usize],
    notes: &[(f32, f32, u8, u8)],
) -> Vec<(usize, EventKind)> {
    let mut clip = configure_midi_clip(notes);
    let mut events = Vec::new();
    let mut offset = start_sample;
    let mut remaining = total_frames;
    let mut p_index = 0usize;
    while remaining > 0 {
        let frames = partition[p_index % partition.len()].min(remaining);
        let span = map.span_for_block(offset, frames, SR, loop_bounds);
        let mut phase = vec![0.0f32; frames];
        clip.process_block_with_span(frames, span, Some(&mut phase));
        let mut buf = [(0usize, EventKind::AllNotesOff); 64];
        loop {
            let n = clip.drain_midi_output_with_offsets(&mut buf);
            if n == 0 {
                break;
            }
            for &(event_offset, event) in &buf[..n] {
                events.push((offset as usize + event_offset, event));
            }
            if n < buf.len() {
                break;
            }
        }
        offset += frames as u64;
        remaining -= frames;
        p_index += 1;
    }
    events
}

fn assert_no_stuck_notes(events: &[(usize, EventKind)]) {
    let ons = events
        .iter()
        .filter(|(_, ev)| matches!(ev, EventKind::NoteOn { .. }))
        .count();
    let offs = events
        .iter()
        .filter(|(_, ev)| matches!(ev, EventKind::NoteOff { .. }))
        .count();
    assert!(ons > 0, "expected at least one note");
    assert_eq!(ons, offs, "note_on != note_off: {events:?}");
}

#[test]
fn midi_clip_tempo_ramp_event_offsets_match_single_sample_ground_truth() {
    let map = temp_ramp_map();
    let notes = [(3.9f32, 0.02f32, 60u8, 100u8), (3.901, 0.02, 64, 100)];
    let start_sample = map.ppq_to_sample(3.895, SR).round() as u64;
    let baseline = run_midi_clip(&map, None, start_sample, 512, &[1; 512], &notes);
    assert_no_stuck_notes(&baseline);
    assert!(
        baseline
            .iter()
            .any(|(offset, ev)| *offset > 0 && matches!(ev, EventKind::NoteOn { .. }))
    );

    for partition in [&[512usize][..], &irregular()[..]] {
        let actual = run_midi_clip(&map, None, start_sample, 512, partition, &notes);
        assert_eq!(actual, baseline, "partition {partition:?}");
        assert_no_stuck_notes(&actual);
    }
}

#[test]
fn midi_clip_mid_block_loop_wrap_fires_loop_start_note_at_wrap_offset() {
    let map = TempoMap::constant(120.0, 4, 4).unwrap();
    let loop_bounds = Some((0.0, 4.0));
    let start_sample = 96_000 - 73;
    let span = map.span_for_block(start_sample, 128, SR, loop_bounds);
    assert_eq!(span.loop_wrap_sample, 73);

    let mut clip = configure_midi_clip(&[(0.0, 0.02, 60, 100)]);
    let mut phase = vec![0.0f32; 128];
    clip.process_block_with_span(128, span, Some(&mut phase));
    let mut buf = [(0usize, EventKind::AllNotesOff); 64];
    let n = clip.drain_midi_output_with_offsets(&mut buf);
    let first: Vec<_> = buf[..n].to_vec();
    assert!(
        first.contains(&(
            73,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100
            }
        )),
        "expected loop-start NoteOn at offset 73, got {first:?}"
    );
    assert_eq!(
        first
            .iter()
            .filter(|(_, ev)| matches!(ev, EventKind::NoteOn { .. }))
            .count(),
        1,
        "no pre-wrap duplicate trigger: {first:?}"
    );

    // Continue past the wrap and close the note so no stuck note remains.
    let mut events = first
        .into_iter()
        .map(|(offset, ev)| (start_sample as usize + offset, ev))
        .collect::<Vec<_>>();
    let mut offset = start_sample + 128;
    for _ in 0..4 {
        let tail_span = map.span_for_block(offset, 512, SR, loop_bounds);
        let mut phase = vec![0.0f32; 512];
        clip.process_block_with_span(512, tail_span, Some(&mut phase));
        let n = clip.drain_midi_output_with_offsets(&mut buf);
        for &(event_offset, event) in &buf[..n] {
            events.push((offset as usize + event_offset, event));
        }
        offset += 512;
    }
    assert_no_stuck_notes(&events);
    assert_eq!(
        events
            .iter()
            .filter(|(_, ev)| matches!(ev, EventKind::NoteOn { .. }))
            .count(),
        1,
        "loop start note should fire once before next loop cycle: {events:?}"
    );
}

#[test]
fn legacy_midi_clip_process_block_remains_callable() {
    let mut clip = configure_midi_clip(&[(0.0, 0.1, 60, 100)]);
    let mut phase = vec![0.0f32; 64];
    let transport = TransportState {
        playing: true,
        tempo_bpm: 120.0,
        ppq_position: 0.0,
        bar_start_ppq: 0.0,
        time_sig_num: 4,
        time_sig_den: 4,
        valid: true,
    };
    clip.process_block(64, transport, Some(&mut phase));
    let mut buf = [(0usize, EventKind::AllNotesOff); 64];
    assert!(clip.drain_midi_output(&mut buf) > 0);
}

#[test]
fn span_ppq_at_frame_works_when_constructed_directly() {
    let span = TransportSpan {
        start_ppq: 0.5,
        end_ppq: 0.75,
        start_bpm: 120.0,
        end_bpm: 120.0,
        bar_start_ppq: 0.0,
        loop_start_ppq: 0.0,
        loop_end_ppq: 0.0,
        time_sig_num: 4,
        time_sig_den: 4,
        loop_wrap_sample: -1,
        valid: true,
        ..TransportSpan::inactive()
    };
    let mut lane = AutomationLane::new(SR as f32);
    let mut out = vec![0.0f32; 32];
    lane.process_control_with_span(span, &mut out);
    assert!(out.iter().all(|v| v.is_finite()));
}

#[test]
fn midi_clip_inclusive_start_boundary_does_not_double_trigger_before_onset() {
    let mut clip = configure_midi_clip(&[(0.5, 0.02, 60, 100)]);
    let start_ppq = 0.5 - 5e-7;
    let span = TransportSpan {
        start_ppq,
        end_ppq: start_ppq + 0.002,
        start_bpm: 120.0,
        end_bpm: 120.0,
        bar_start_ppq: 0.0,
        loop_start_ppq: 0.0,
        loop_end_ppq: 0.0,
        time_sig_num: 4,
        time_sig_den: 4,
        loop_wrap_sample: -1,
        valid: true,
        ..TransportSpan::inactive()
    };
    let frames = 64usize;
    let mut phase = vec![0.0f32; frames];
    clip.process_block_with_span(frames, span, Some(&mut phase));
    let mut buf = [(0usize, EventKind::AllNotesOff); 64];
    let n = clip.drain_midi_output_with_offsets(&mut buf);
    let note_ons: Vec<_> = buf[..n]
        .iter()
        .filter(|(_, ev)| matches!(ev, EventKind::NoteOn { .. }))
        .collect();
    assert_eq!(
        note_ons.len(),
        1,
        "expected exactly one onset trigger near boundary: {:?}",
        &buf[..n]
    );
    assert_eq!(note_ons[0].0, 1);
}

#[test]
fn midi_clip_49_note_burst_balances_note_on_and_note_off() {
    let notes: Vec<(f32, f32, u8, u8)> = (0..49u8)
        .map(|idx| (0.0f32, 0.25f32, 36 + idx, 100u8))
        .collect();
    let map = TempoMap::constant(120.0, 4, 4).unwrap();

    // Span-driven path: onset at sample 0, expiry well before 24_000 samples (1 beat).
    let events = run_midi_clip(&map, None, 0, 24_000, &[256], &notes);
    let mut balance = [0i32; 128];
    let mut ons = 0usize;
    let mut offs = 0usize;
    for &(_, ev) in &events {
        match ev {
            EventKind::NoteOn { note, .. } => {
                ons += 1;
                balance[note as usize] += 1;
            }
            EventKind::NoteOff { note, .. } => {
                offs += 1;
                balance[note as usize] -= 1;
            }
            _ => {}
        }
    }
    assert_eq!(ons, 49, "all 49 burst NoteOns must fire");
    assert_eq!(offs, 49, "all 49 burst NoteOffs must fire");
    assert!(
        balance.iter().all(|&b| b == 0),
        "unbalanced note counts: {balance:?}"
    );

    // Legacy TransportState path must also balance all 49 notes without loss.
    let mut legacy = configure_midi_clip(&notes);
    let mut legacy_ons = 0usize;
    let mut legacy_offs = 0usize;
    let mut buf = [(0usize, EventKind::AllNotesOff); 64];
    for blk in 0..100usize {
        let mut phase = vec![0.0f32; 256];
        let tr = TransportState {
            playing: true,
            tempo_bpm: 120.0,
            ppq_position: (blk * 256) as f64 * (120.0 / 60.0) / SR,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
            valid: true,
        };
        legacy.process_block(256, tr, Some(&mut phase));
        loop {
            let n = legacy.drain_midi_output(&mut buf);
            if n == 0 {
                break;
            }
            for &(_, ev) in &buf[..n] {
                match ev {
                    EventKind::NoteOn { .. } => legacy_ons += 1,
                    EventKind::NoteOff { .. } => legacy_offs += 1,
                    _ => {}
                }
            }
            if n < buf.len() {
                break;
            }
        }
    }
    assert_eq!(legacy_ons, 49);
    assert_eq!(legacy_offs, 49);
}

#[test]
fn midi_clip_exact_beat_0_25_at_48khz_120bpm_fires_once_across_block_sizes() {
    let map = TempoMap::constant(120.0, 4, 4).unwrap();
    let notes = [(0.25f32, 0.25f32, 60u8, 100u8)];
    // Beat 0.25 at 48 kHz / 120 BPM is exact sample 6000; run through sample 12_000 (0.5 beat).
    for block_size in [1usize, 36, 256] {
        let events = run_midi_clip(&map, None, 0, 12_000, &[block_size], &notes);
        let ons: Vec<usize> = events
            .iter()
            .filter_map(|&(sample, ev)| {
                matches!(ev, EventKind::NoteOn { note: 60, .. }).then_some(sample)
            })
            .collect();
        let offs: Vec<usize> = events
            .iter()
            .filter_map(|&(sample, ev)| {
                matches!(ev, EventKind::NoteOff { note: 60, .. }).then_some(sample)
            })
            .collect();
        assert_eq!(
            ons,
            vec![6_000],
            "block_size={block_size}: expected single onset at sample 6000, got {events:?}"
        );
        assert_eq!(
            offs.len(),
            1,
            "block_size={block_size}: expected single expiry, got {events:?}"
        );
        assert!(offs[0] > 6_000);
    }
}

#[test]
fn local_clip_clock_places_attacks_and_releases_across_block_boundaries() {
    for block in [1, 17, 96, 113, 128, 256, 511] {
        let mut clip = configure_midi_clip(&[(1.0, 0.125, 64, 100)]);
        clip.set_parameter(PARAM_GATE_SCALE, 1.0);
        let mut events = Vec::new();
        let mut at = 0usize;
        let mut scratch = [(0usize, EventKind::AllNotesOff); 16];
        while at < 28_000 {
            clip.process_block_with_span(block, TransportSpan::inactive(), None);
            let n = clip.drain_midi_output_with_offsets(&mut scratch);
            for &(offset, event) in &scratch[..n] {
                assert!(offset < block);
                events.push((at + offset, matches!(event, EventKind::NoteOn { .. })));
            }
            at += block;
        }
        assert_eq!(
            events,
            vec![(24_000, true), (27_000, false)],
            "block {block}"
        );
    }
}
