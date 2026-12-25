//! Occurrence fidelity at the event wire, transforms, voice allocation and renderer.
use manifold_core::{
    custom_node::{EventNegotiation, NodeCapabilities},
    events::{EventKind, TimedEvent, note_expression},
    graph::{Connection, GraphDescription, NodeKind, NodeSpec},
    midi_note_router::{MAX_OUTPUT_EVENTS, MidiNoteRouter},
    node_abi::{decode_event, encode_event},
    voice_allocator::VoiceAllocator,
};

const HIGH_ID: i32 = 16_777_217;

fn attack(id: i32, velocity: f32) -> EventKind {
    EventKind::NoteOnId {
        channel: 2,
        note: 60,
        note_id: id,
        velocity,
    }
}

fn release(id: i32) -> EventKind {
    EventKind::NoteOffId {
        channel: 2,
        note: 60,
        note_id: id,
    }
}

fn gesture(id: i32, expression_id: u32, value: f64) -> EventKind {
    EventKind::NoteExpressionId {
        channel: 255,
        note: 255,
        note_id: id,
        expression_id,
        value,
    }
}

#[test]
fn scoped_codec_has_an_independent_capability_and_integer_id() {
    let target = gesture(HIGH_ID, note_expression::TUNING, 7.5);
    let (kind, a, b, c, v) = encode_event(target);
    assert_eq!((kind, a, b, c, v), (12, 65535, 2, HIGH_ID as u32, 7.5));
    assert_eq!(decode_event(kind, a, b, c, v), Some(target));
    assert!(decode_event(kind, a, b, c, f32::NAN).is_none());
    assert!(decode_event(kind, 16, b, c, v).is_none());
    assert!(decode_event(kind, 0x10002, b, c, v).is_none());
    assert!(decode_event(kind, 0x8002, b, c, v).is_none());
    assert!(decode_event(kind, a, b, u32::MAX, v).is_none());
    assert_eq!(target.into_legacy_midi(), target);

    let older_node = NodeCapabilities {
        supports_note_occurrence_id: true,
        supports_note_expression: true,
        ..NodeCapabilities::NONE
    };
    let scoped = NodeCapabilities {
        supports_note_expression_id: true,
        ..older_node
    };
    assert_eq!(
        NodeCapabilities::from_json(&scoped.to_json()).unwrap(),
        scoped
    );
    assert_eq!(scoped.negotiate_event(target), EventNegotiation::Native);
    assert_eq!(
        scoped
            .intersect_event_capabilities(older_node)
            .negotiate_event(target),
        EventNegotiation::Unsupported
    );
}

#[test]
fn transformed_unisons_keep_gestures_and_releases_separate() {
    let mut router = MidiNoteRouter::new();
    let mut voices = VoiceAllocator::new(2);
    let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
    for input in [
        attack(HIGH_ID, 0.0),
        attack(HIGH_ID - 1, 0.375),
        gesture(HIGH_ID, note_expression::TUNING, 12.0),
        gesture(HIGH_ID, note_expression::PRESSURE, 0.625),
        gesture(HIGH_ID - 1, note_expression::BRIGHTNESS, 0.375),
    ] {
        let count = router.handle(input, |key| Some(key + 9), &mut out);
        assert_eq!(count, 1);
        voices.event(out[0]);
    }
    assert_eq!(voices.outputs(0), [1.0, 69.0, 880.0, 0.0]);
    assert_eq!(voices.outputs(1), [1.0, 69.0, 440.0, 0.375]);
    let a = voices.lane(0).unwrap();
    let b = voices.lane(1).unwrap();
    assert_eq!(
        (a.note_pressure, a.note_slide, b.note_pressure, b.note_slide),
        (0.625, 0.0, 0.0, 0.375)
    );

    // A mismatched selector must never broaden to all instances of the pitch.
    let wrong = EventKind::NoteExpressionId {
        channel: 2,
        note: 61,
        note_id: HIGH_ID,
        expression_id: note_expression::TUNING,
        value: 1.0,
    };
    assert_eq!(router.handle(wrong, Some, &mut out), 0);
    // The mapper has changed. Off must target the key that actually sounded.
    assert_eq!(router.handle(release(HIGH_ID), Some, &mut out), 1);
    voices.event(out[0]);
    assert_eq!((voices.outputs(0)[0], voices.outputs(1)[0]), (0., 1.));
    assert_eq!(
        router.handle(
            gesture(HIGH_ID, note_expression::PRESSURE, 0.0),
            Some,
            &mut out
        ),
        0
    );
    assert_eq!(router.handle(release(HIGH_ID - 1), Some, &mut out), 1);
    voices.event(out[0]);
    assert_eq!(voices.outputs(1)[0], 0.);
}

#[test]
fn stolen_and_filtered_owners_never_retarget_anonymous_replacements() {
    let mut alloc = VoiceAllocator::new(1);
    alloc.event(attack(1, 1.));
    alloc.event(EventKind::NoteOn {
        channel: 2,
        note: 60,
        velocity: 127,
    });
    alloc.event(gesture(1, note_expression::TUNING, 12.));
    alloc.event(release(1));
    let current = alloc.lane(0).unwrap();
    assert!(current.gate);
    assert_eq!(current.note_tuning_semitones, 0.0);
    assert_eq!(current.note_id, None);

    let mut router = MidiNoteRouter::new();
    let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
    assert_eq!(router.handle(attack(0, 0.4), |_| None, &mut out), 0);
    assert_eq!(
        router.handle(gesture(0, note_expression::BRIGHTNESS, 0.9), Some, &mut out),
        0
    );
    for id in 1..=9 {
        router.handle(attack(id, 0.5), Some, &mut out);
    }
    assert_eq!(out[0], release(1));
    assert_eq!(
        router.handle(gesture(1, note_expression::TUNING, 1.), Some, &mut out),
        0
    );
    assert_eq!(router.handle(release(1), Some, &mut out), 0);
    assert_eq!(router.handle(EventKind::Panic, Some, &mut out), 1);
    assert_eq!(
        router.handle(gesture(9, note_expression::PRESSURE, 0.5), Some, &mut out),
        0
    );
}

fn render(block: usize) -> Vec<f32> {
    let mut graph = GraphDescription::default();
    for (i, kind) in [
        NodeKind::MidiInput,
        NodeKind::MidiTranspose { semitones: 9. },
        NodeKind::VoiceSynth,
        NodeKind::Output,
    ]
    .into_iter()
    .enumerate()
    {
        if let Some(previous) = graph.nodes.last() {
            let output_port = (0..previous.kind.output_port_count())
                .find(|&port| previous.kind.output_port_label(port).as_deref() == Some("out"))
                .unwrap();
            let signal = previous.kind.output_port_signal(output_port);
            let input_port = (0..kind.input_port_count())
                .find(|&port| {
                    kind.input_port_signal(port) == signal
                        && matches!(kind.input_port_name(port).as_deref(), Some("midi" | "in"))
                })
                .unwrap();
            graph.connections.push(Connection {
                from: previous.id,
                output_port,
                to: i as u64 + 1,
                input_port,
            });
        }
        graph.nodes.push(NodeSpec {
            id: i as u64 + 1,
            kind,
        });
    }
    let mut plan = graph.compile(48000., block).unwrap();
    assert!(plan.set_parameter(3, 1, 0.001));
    assert!(plan.set_parameter(3, 3, 1.0));
    assert!(plan.set_parameter(3, 4, 0.001));
    let bend = gesture(HIGH_ID, note_expression::TUNING, 12.);
    assert_eq!(
        plan.negotiate_event_route(1, bend),
        Some(EventNegotiation::Native)
    );
    let timeline = [
        (13, attack(HIGH_ID, 0.75)),
        (13, attack(HIGH_ID - 1, 0.75)),
        (29, bend),
        (2427, release(HIGH_ID)),
        (2482, gesture(HIGH_ID, note_expression::VOLUME, 0.)),
        (4923, release(HIGH_ID - 1)),
    ];
    let mut rendered = vec![0.0; 5100];
    for (i, left) in rendered.chunks_mut(block).enumerate() {
        let start = i * block;
        let zero = vec![0.; left.len()];
        let mut right = zero.clone();
        let events = timeline
            .iter()
            .filter(|(time, _)| (start..start + left.len()).contains(time))
            .map(|&(time, kind)| TimedEvent {
                node: 1,
                offset: time - start,
                kind,
            })
            .collect::<Vec<_>>();
        plan.process_with_events([&zero, &zero], [left, &mut right], &events)
            .unwrap();
    }
    rendered
}

#[test]
fn overlapping_notes_through_a_real_graph_hold_two_pitches_until_one_release() {
    let reference = render(128);
    let magnitude = |start, frequency: f64| {
        let mut sin = 0.;
        let mut cos = 0.;
        for (i, &sample) in reference[start..start + 1200].iter().enumerate() {
            let phase = i as f64 * frequency * std::f64::consts::TAU / 48000.;
            sin += f64::from(sample) * phase.sin();
            cos += f64::from(sample) * phase.cos();
        }
        sin.hypot(cos)
    };
    assert!(reference[..13].iter().all(|&x| x == 0.));
    assert!(magnitude(600, 440.) > 30.);
    assert!(magnitude(600, 880.) > 30.);
    assert!(magnitude(3000, 440.) > 50.);
    assert!(magnitude(3000, 880.) < 0.1);
    assert!(reference[5000..].iter().all(|&x| x == 0.));
    for size in [1, 17, 63, 256] {
        let actual = render(size);
        let peak = actual
            .iter()
            .zip(&reference)
            .map(|(&a, &b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(peak < 1e-5, "{size} frames, peak residual {peak}");
    }
}

#[test]
fn remapping_a_held_note_restores_gestures_even_if_intermediately_filtered() {
    let mut router = MidiNoteRouter::new();
    let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
    let mut restored =
        [EventKind::AllNotesOff; manifold_core::midi_note_router::EXPRESSION_DIMENSIONS];
    let mut voices = VoiceAllocator::new(2);
    for input in [
        attack(20, 0.5),
        attack(21, 0.625),
        gesture(20, note_expression::TUNING, 12.),
        gesture(21, note_expression::BRIGHTNESS, 0.25),
    ] {
        assert_eq!(router.handle(input, Some, &mut out), 1);
        voices.event(out[0]);
    }
    assert_eq!(router.remap(|_| None, &mut out), 2);
    for &event in &out[..2] {
        voices.event(event);
    }
    assert_eq!(
        router.handle(gesture(20, note_expression::PRESSURE, 0.75), Some, &mut out),
        0
    );
    assert_eq!(router.remap(|_| Some(69), &mut out), 2);
    for &event in &out[..2] {
        voices.event(event);
        let count = router.restore_expression(event, &mut restored);
        for &expression in &restored[..count] {
            voices.event(expression);
        }
    }
    assert_eq!(voices.outputs(0)[2], 880.);
    assert_eq!(voices.outputs(1)[2], 440.);
    assert_eq!(voices.lane(0).unwrap().note_pressure, 0.75);
    assert_eq!(voices.lane(1).unwrap().note_slide, 0.25);

    // A new attack receiving an ID after its previous use has ended
    // must start with clean gestures.
    assert_eq!(router.handle(release(20), Some, &mut out), 1);
    assert_eq!(router.handle(attack(20, 0.75), Some, &mut out), 1);
    assert_eq!(router.restore_expression(out[0], &mut restored), 0);
}

#[test]
fn pedal_up_releases_only_the_sustained_occurrence() {
    let mut voices = VoiceAllocator::new(2);
    let pedal = |value| EventKind::ControlChange {
        channel: 2,
        controller: 64,
        value,
    };
    voices.event(attack(201, 0.5));
    voices.event(attack(202, 0.5));
    voices.event(pedal(127));
    voices.event(release(201));
    assert!(voices.lane(0).unwrap().sustained);
    assert!(!voices.lane(1).unwrap().sustained);
    voices.event(pedal(0));
    assert_eq!(voices.outputs(0)[0], 0.);
    assert_eq!(voices.outputs(1)[0], 1.);
    voices.event(gesture(201, note_expression::PRESSURE, 0.6));
    assert_eq!(voices.lane(1).unwrap().note_pressure, 0.);
    voices.event(EventKind::Panic);
    assert_eq!(voices.outputs(1)[0], 0.);
}

#[test]
fn splitters_route_same_key_ids_and_swallow_stale_releases_after_reroute() {
    use manifold_core::midi_channel_split::{MATCH_PORT, MidiChannelSplit, OTHER_PORT};
    use manifold_core::midi_note_split::{HIGH_PORT, LOW_PORT, MidiNoteSplit, PARAM_SPLIT_NOTE};
    use manifold_core::midi_split::SplitEvents;
    let mut notes = MidiNoteSplit::default();
    let mut channels = MidiChannelSplit::new(2);
    let mut out = SplitEvents::new();
    for id in [HIGH_ID, HIGH_ID - 1] {
        let on = attack(id, 0.7);
        notes.handle(on, &mut out);
        assert_eq!(out.port(HIGH_PORT), &[on]);
        channels.handle(on, &mut out);
        assert_eq!(out.port(MATCH_PORT), &[on]);
    }
    assert_eq!(notes.held_notes(HIGH_PORT), 2);
    notes.handle(release(HIGH_ID), &mut out);
    assert_eq!(out.port(HIGH_PORT), &[release(HIGH_ID)]);
    assert_eq!(notes.held_notes(HIGH_PORT), 1);
    notes.handle(gesture(HIGH_ID, note_expression::TUNING, 12.), &mut out);
    assert!(out.is_empty());
    notes.handle(gesture(HIGH_ID - 1, note_expression::TUNING, 12.), &mut out);
    assert_eq!(
        out.port(HIGH_PORT),
        &[EventKind::NoteExpressionId {
            channel: 2,
            note: 60,
            note_id: HIGH_ID - 1,
            expression_id: note_expression::TUNING,
            value: 12.,
        }]
    );
    assert!(out.port(LOW_PORT).is_empty());
    assert!(notes.set_parameter(PARAM_SPLIT_NOTE, 62., &mut out));
    assert_eq!(out.port(HIGH_PORT), &[release(HIGH_ID - 1)]);
    notes.handle(release(HIGH_ID - 1), &mut out);
    assert!(out.is_empty());
    channels.handle(gesture(HIGH_ID, note_expression::PRESSURE, 0.5), &mut out);
    assert!(out.port(OTHER_PORT).is_empty());
    assert_eq!(out.port(MATCH_PORT).len(), 1);
    for id in [HIGH_ID, HIGH_ID - 1] {
        channels.handle(release(id), &mut out);
        assert_eq!(out.port(MATCH_PORT), &[release(id)]);
    }
    assert_eq!(channels.held_notes(MATCH_PORT), 0);
}

#[test]
fn scoped_split_capacity_steals_with_an_off_and_keeps_anonymous_keys() {
    use manifold_core::midi_note_split::{HIGH_PORT, LOW_PORT, MidiNoteSplit};
    use manifold_core::midi_split::{SCOPED_SPLIT_CAPACITY, SplitEvents};
    let mut notes = MidiNoteSplit::default();
    let mut out = SplitEvents::new();
    let raw = EventKind::NoteOn {
        channel: 2,
        note: 48,
        velocity: 64,
    };
    notes.handle(raw, &mut out);
    assert_eq!(out.port(LOW_PORT), &[raw]);
    let maximum = SCOPED_SPLIT_CAPACITY as i32;
    for id in 0..=maximum {
        notes.handle(attack(id, 0.5), &mut out);
    }
    assert_eq!(out.port(HIGH_PORT), &[release(0), attack(maximum, 0.5)]);
    notes.handle(release(0), &mut out);
    assert!(out.is_empty());
    assert_eq!(notes.held_notes(HIGH_PORT), SCOPED_SPLIT_CAPACITY);
    for id in 1..=maximum {
        notes.handle(release(id), &mut out);
        assert_eq!(out.port(HIGH_PORT), &[release(id)]);
    }
    assert_eq!(notes.held_notes(HIGH_PORT), 0);
    assert_eq!(notes.held_notes(LOW_PORT), 1);
    let raw_off = EventKind::NoteOff {
        channel: 2,
        note: 48,
    };
    notes.handle(raw_off, &mut out);
    assert_eq!(out.port(LOW_PORT), &[raw_off]);
}
