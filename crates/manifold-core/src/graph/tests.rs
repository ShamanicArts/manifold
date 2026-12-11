
    use super::*;

    #[test]
    fn live_midi_chain_retains_original_note_ownership_and_resets_rewired_voices() {
        let description = |offset: NodeId, bypass: bool| GraphDescription {
            nodes: vec![
                node(3, NodeKind::Output),
                node(4 + offset, NodeKind::MidiInput),
                node(5 + offset, NodeKind::MidiTranspose { semitones: 7.0 }),
                node(6 + offset, NodeKind::VoiceSynth),
            ],
            connections: vec![
                edge(4 + offset, 5 + offset, 0),
                edge(if bypass { 4 + offset } else { 5 + offset }, 6 + offset, 0),
                edge(6 + offset, 3, 0),
            ],
        };
        let input = [0.0; 128];
        let render = |plan: &mut ExecutionPlan, events: &[TimedEvent]| {
            let mut left = [0.0; 128];
            let mut right = [0.0; 128];
            plan.process_with_events([&input, &input], [&mut left, &mut right], events)
                .unwrap();
            [left, right]
        };
        let mut old = description(0, false)
            .compile_patchable(48_000.0, 128)
            .unwrap();
        let on = EventKind::NoteOn {
            channel: 2,
            note: 60,
            velocity: 100,
        };
        render(
            &mut old,
            &[
                TimedEvent {
                    node: 4,
                    offset: 32,
                    kind: on,
                },
                TimedEvent {
                    node: 4,
                    offset: 97,
                    kind: EventKind::PitchBend {
                        channel: 2,
                        value: 10000,
                    },
                },
            ],
        );
        for _ in 0..4 {
            render(&mut old, &[]);
        }
        let identity = [(3, 3), (14, 4), (15, 5), (16, 6)];
        let mut next = description(10, false)
            .compile_patchable(48_000.0, 128)
            .unwrap();
        assert_eq!(next.transfer_live_state_by_ids(&old, &identity), 2);
        for _ in 0..4 {
            assert_eq!(render(&mut next, &[]), render(&mut old, &[]));
        }
        // Explicit candidate transposition keeps held original keys and emits
        // the same off/on remap as editing the sounding reference at this point.
        let mut changed = description(20, false)
            .compile_patchable(48_000.0, 128)
            .unwrap();
        assert!(changed.set_parameter(25, 0, -12.0));
        assert_eq!(
            changed.transfer_live_state_by_ids(&next, &[(3, 3), (24, 14), (25, 15), (26, 16)]),
            2
        );
        assert!(next.set_parameter(15, 0, -12.0));
        for _ in 0..4 {
            assert_eq!(render(&mut changed, &[]), render(&mut next, &[]));
        }
        let off = EventKind::NoteOff {
            channel: 2,
            note: 60,
        };
        assert_eq!(
            render(
                &mut changed,
                &[TimedEvent {
                    node: 24,
                    offset: 73,
                    kind: off
                }]
            ),
            render(
                &mut next,
                &[TimedEvent {
                    node: 14,
                    offset: 73,
                    kind: off
                }]
            )
        );
        for _ in 0..100 {
            assert_eq!(render(&mut changed, &[]), render(&mut next, &[]));
        }
        assert!(
            render(&mut changed, &[])
                .iter()
                .flatten()
                .all(|value| *value == 0.0)
        );

        render(
            &mut old,
            &[TimedEvent {
                node: 4,
                offset: 0,
                kind: on,
            }],
        );
        let mut rewired = description(10, true)
            .compile_patchable(48_000.0, 128)
            .unwrap();
        assert_eq!(rewired.transfer_live_state_by_ids(&old, &identity), 1);
        assert!(
            render(&mut rewired, &[])
                .iter()
                .flatten()
                .all(|value| *value == 0.0)
        );
        let attack = render(
            &mut rewired,
            &[TimedEvent {
                node: 14,
                offset: 127,
                kind: on,
            }],
        );
        assert!(attack[0][..127].iter().all(|value| *value == 0.0));
        assert!(
            render(&mut rewired, &[])
                .iter()
                .flatten()
                .any(|value| *value != 0.0)
        );
        render(
            &mut rewired,
            &[TimedEvent {
                node: 14,
                offset: 0,
                kind: off,
            }],
        );
        for _ in 0..100 {
            render(&mut rewired, &[]);
        }
        assert!(
            render(&mut rewired, &[])
                .iter()
                .flatten()
                .all(|value| *value == 0.0)
        );
    }

    #[test]
    fn live_identity_transfer_continues_oscillator_lfo_mixer_and_distortion() {
        let description = |offset: NodeId, waveform: u32| GraphDescription {
            nodes: vec![
                node(3, NodeKind::Output),
                node(
                    4 + offset,
                    NodeKind::ExtendedOscillator {
                        frequency: 223.0,
                        amplitude: 0.4,
                        waveform,
                    },
                ),
                node(
                    5 + offset,
                    NodeKind::Lfo {
                        rate: 3.7,
                        waveform: 0,
                    },
                ),
                node(
                    6 + offset,
                    NodeKind::ModulatedGain {
                        base: 0.7,
                        depth: 0.2,
                    },
                ),
                node(
                    7 + offset,
                    NodeKind::Mixer {
                        inputs: 9,
                        gains: vec![1.0; 9],
                        pans: vec![0.0; 9],
                        master: 0.8,
                    },
                ),
                node(
                    8 + offset,
                    NodeKind::Distortion {
                        drive: 2.0,
                        mix: 0.3,
                        output: 1.0,
                    },
                ),
            ],
            connections: vec![
                edge(4 + offset, 6 + offset, 0),
                edge(5 + offset, 6 + offset, 1),
                edge(6 + offset, 7 + offset, 0),
                edge(7 + offset, 8 + offset, 0),
                edge(8 + offset, 3, 0),
            ],
        };
        let input = [0.0; 128];
        // Exercise each waveform (including RNG), all unison history, and
        // additive transitions while smoothing remains in flight.
        for waveform in 0..=7 {
            let mut old = description(0, waveform).compile(48_000.0, 128).unwrap();
            let controls = [
                (10, 8.0),
                (11, 61.0),
                (12, 0.8),
                (13, 1.0),
                (15, 0.2),
                (16, 0.3),
            ];
            for (id, value) in controls {
                assert!(old.set_parameter(4, id, value));
            }
            for _ in 0..7 {
                process(&mut old, &input, &input);
            }
            let mut next = description(10, waveform).compile(48_000.0, 128).unwrap();
            for (id, value) in controls {
                assert!(next.set_parameter(14, id, value));
            }
            // Candidate controls remain authoritative while sounding history
            // continues. Compare to making those same edits on the old plan.
            for (node, id, value) in [
                (4, 1, 391.0),
                (4, 2, 0.2),
                (4, 10, 3.0),
                (4, 13, 0.0),
                (5, 1, 5.3),
                (6, 0, 0.4),
                (7, 0, 0.5),
                (7, 33, 0.5),
                (8, 0, 6.0),
            ] {
                assert!(old.set_parameter(node, id, value));
                assert!(next.set_parameter(node + 10, id, value));
                assert_eq!(
                    next.parameter_target(node + 10, id),
                    old.parameter_target(node, id)
                );
            }
            let identity = [(14, 4), (15, 5), (16, 6), (17, 7), (18, 8)];
            assert_eq!(next.transfer_live_state_by_ids(&old, &identity), 5);
            let mut reset = description(10, waveform).compile(48_000.0, 128).unwrap();
            assert_eq!(reset.transfer_live_state_by_ids(&old, &[]), 0);
            let fresh = process(&mut reset, &input, &input);
            let continued = process(&mut old, &input, &input);
            assert_eq!(
                process(&mut next, &input, &input),
                continued,
                "waveform {waveform}"
            );
            assert_ne!(fresh, continued, "negative control waveform {waveform}");
            for _ in 0..4 {
                assert_eq!(
                    process(&mut next, &input, &input),
                    process(&mut old, &input, &input)
                );
            }
            let mut wrong_rate = description(10, waveform).compile(44_100.0, 128).unwrap();
            assert_eq!(wrong_rate.transfer_live_state_by_ids(&old, &identity), 0);
        }
    }

    #[test]
    fn scalar_live_records_continue_renamed_gain_and_widener() {
        assert_eq!(std::mem::size_of::<LiveStateRecord>(), 48);
        let description = |gain_id, width_id, gain, width| GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(3, NodeKind::Output),
                node(gain_id, NodeKind::Gain { gain }),
                node(
                    width_id,
                    NodeKind::StereoWidener {
                        params: [width, 120.0, 1.0],
                    },
                ),
            ],
            connections: vec![
                edge(1, gain_id, 0),
                edge(gain_id, width_id, 0),
                edge(width_id, 3, 0),
            ],
        };
        let mut old = description(5, 6, 0.7, 1.0).compile(48_000.0, 128).unwrap();
        assert!(old.set_parameter(5, 0, 0.2));
        assert!(old.set_parameter(6, 0, 1.8));
        let input_left = [0.4; 128];
        let input_right = [-0.1; 128];
        for _ in 0..6 {
            let mut left = [0.0; 128];
            let mut right = [0.0; 128];
            old.process([&input_left, &input_right], [&mut left, &mut right]);
        }
        let mut records = [LiveStateRecord::default(); 128];
        let count = old.export_live_state_records(&mut records);
        assert_eq!(count, 2);
        for record in &mut records[..count] {
            record.node_id = match record.node_id {
                5 => 15,
                6 => 16,
                _ => unreachable!(),
            };
        }
        let mut next = description(15, 16, 0.2, 1.8)
            .compile(48_000.0, 128)
            .unwrap();
        assert_eq!(next.import_live_state_records(&records[..count]), 2);
        let mut old_left = [0.0; 128];
        let mut old_right = [0.0; 128];
        let mut next_left = [0.0; 128];
        let mut next_right = [0.0; 128];
        old.process([&input_left, &input_right], [&mut old_left, &mut old_right]);
        next.process(
            [&input_left, &input_right],
            [&mut next_left, &mut next_right],
        );
        assert_eq!(old_left, next_left);
        assert_eq!(old_right, next_right);
        let mut wrong_rate = description(15, 16, 0.2, 1.8)
            .compile(44_100.0, 128)
            .unwrap();
        assert_eq!(wrong_rate.import_live_state_records(&records[..count]), 0);
    }

    #[test]
    fn stopped_loop_take_publishes_to_running_instrument() {
        let description = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(3, NodeKind::Output),
                node(4, NodeKind::MidiInput),
                node(5, NodeKind::SampleInstrument),
                node(
                    6,
                    NodeKind::LoopCapture {
                        capacity_seconds: 0.05,
                        mix: 1.0,
                    },
                ),
                node(
                    7,
                    NodeKind::Sum2 {
                        gain_a: 1.0,
                        gain_b: 1.0,
                    },
                ),
            ],
            connections: vec![
                edge(1, 6, 0),
                edge(4, 5, 0),
                edge(6, 7, 0),
                edge(5, 7, 1),
                edge(7, 3, 0),
            ],
        };
        let mut plan = description.compile(8_000.0, 16).unwrap();
        assert!(plan.load_sample_stereo(5, vec![1.0; 32], 8_000.0));
        assert!(plan.set_parameter(5, 2, 1.0));
        assert!(plan.set_parameter(5, 10, 0.0));
        assert!(!plan.publish_capture_to_instrument(6, 5));
        assert!(plan.set_parameter(6, 0, 1.0));
        let input = [0.25; 16];
        process(&mut plan, &input, &input);
        assert!(!plan.publish_capture_to_instrument(6, 5));
        assert!(plan.set_parameter(6, 0, 0.0));
        assert_eq!(plan.capture_length(6), Some(16));
        assert!(!plan.publish_capture_to_instrument(6, 3));
        assert!(plan.publish_capture_to_instrument(6, 5));
        let on = TimedEvent {
            offset: 0,
            node: 4,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            },
        };
        let silence = [0.0; 16];
        let mut left = [0.0; 16];
        let mut right = [0.0; 16];
        plan.process_with_events([&silence, &silence], [&mut left, &mut right], &[on])
            .unwrap();
        assert!(left.iter().all(|value| (value - 0.25).abs() < 1e-6));
        assert_eq!(right, left);
    }

    #[test]
    fn sidechain_capture_reads_only_the_second_stereo_bus() {
        let description = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(2, NodeKind::InputSidechain),
                node(3, NodeKind::Output),
                node(
                    6,
                    NodeKind::LoopCapture {
                        capacity_seconds: 0.05,
                        mix: 1.0,
                    },
                ),
            ],
            connections: vec![edge(2, 6, 0), edge(6, 3, 0)],
        };
        let mut plan = description.compile(8_000.0, 16).unwrap();
        let main = [0.25; 16];
        let side_left = [0.75; 16];
        let side_right = [-0.5; 16];
        assert!(plan.set_parameter(6, 0, 1.0));
        let mut left = [0.0; 16];
        let mut right = [0.0; 16];
        plan.process_with_sidechain(
            [&main, &main],
            [&side_left, &side_right],
            [&mut left, &mut right],
        );
        assert_eq!(left, side_left);
        assert_eq!(right, side_right);
        assert!(plan.set_parameter(6, 0, 0.0));
        let mut copied = [0.0; 32];
        assert_eq!(plan.copy_capture_interleaved(6, 0, &mut copied), 16);
        assert_eq!(&copied[..4], &[0.75, -0.5, 0.75, -0.5]);
        let silent = process(&mut plan, &main, &main);
        assert_eq!(silent[0], vec![0.0; 16]);
    }

    fn node(id: NodeId, kind: NodeKind) -> NodeSpec {
        NodeSpec { id, kind }
    }

    fn edge(from: NodeId, to: NodeId, input_port: usize) -> Connection {
        Connection {
            from,
            to,
            input_port,
            output_port: 0,
        }
    }

    #[test]
    fn lfo_output_ports_render_distinct_cv_and_reject_invalid_routes() {
        let description = |output_port| GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(
                    2,
                    NodeKind::Lfo {
                        waveform: 0,
                        rate: 5.0,
                    },
                ),
                node(
                    3,
                    NodeKind::ModulatedGain {
                        base: 0.5,
                        depth: 0.5,
                    },
                ),
                node(4, NodeKind::Output),
            ],
            connections: vec![
                edge(1, 3, 0),
                Connection {
                    from: 2,
                    output_port,
                    to: 3,
                    input_port: 1,
                },
                edge(3, 4, 0),
            ],
        };
        assert_eq!(
            NodeKind::Lfo {
                waveform: 0,
                rate: 5.0
            }
            .output_port_count(),
            3
        );
        assert_eq!(
            NodeKind::Lfo {
                waveform: 0,
                rate: 5.0
            }
            .output_port_signal(2),
            Some(SignalKind::Control)
        );
        assert_eq!(
            description(3).compile(1_000.0, 16).err(),
            Some(GraphError::InvalidOutputPort(2, 3))
        );

        let input = [1.0; 16];
        let mut normal = description(0).compile(1_000.0, 16).unwrap();
        let mut inverted = description(1).compile(1_000.0, 16).unwrap();
        let mut unipolar = description(2).compile(1_000.0, 16).unwrap();
        let a = process(&mut normal, &input, &input)[0].clone();
        let b = process(&mut inverted, &input, &input)[0].clone();
        let c = process(&mut unipolar, &input, &input)[0].clone();
        assert_eq!(a[0], 0.5);
        assert_eq!(b[0], 0.5);
        assert_eq!(c[0], 0.75);
        assert!(a[1] > a[0] && b[1] < b[0] && c[1] > c[0]);
        assert!((a[1] + b[1] - 1.0).abs() < 1e-6);

        let mut patchable = description(0).compile_patchable(1_000.0, 16).unwrap();
        assert_eq!(
            patchable.set_route_from(3, 1, Some((2, 3))),
            Err(GraphError::InvalidOutputPort(2, 3))
        );
        assert!(patchable.set_route_from(3, 1, Some((2, 1))).is_ok());
        assert_eq!(process(&mut patchable, &input, &input)[0], b);
    }

    fn process(plan: &mut ExecutionPlan, left: &[f32], right: &[f32]) -> [Vec<f32>; 2] {
        let mut out_left = vec![0.0; left.len()];
        let mut out_right = vec![0.0; right.len()];
        plan.process([left, right], [&mut out_left, &mut out_right]);
        [out_left, out_right]
    }

    #[test]
    fn host_input_has_no_implicit_output_route() {
        let description = GraphDescription {
            nodes: vec![node(1, NodeKind::InputRaw), node(2, NodeKind::Output)],
            connections: vec![],
        };
        let mut plan = description.compile(48_000.0, 8).unwrap();
        assert_eq!(plan.node_count(), 1); // input is unreachable and pruned
        assert_eq!(
            process(&mut plan, &[1.0; 8], &[0.5; 8]),
            [vec![0.0; 8], vec![0.0; 8]]
        );
    }

    #[test]
    fn disconnected_retrospective_root_records_without_audible_input() {
        let graph = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(3, NodeKind::Output),
                node(
                    6,
                    NodeKind::RetrospectiveCapture {
                        capacity_seconds: 1.0,
                    },
                ),
            ],
            connections: vec![edge(1, 6, 0)],
        };
        let mut plan = graph.compile(100.0, 8).unwrap();
        assert_eq!(plan.node_count(), 3);
        assert_eq!(
            process(&mut plan, &[1., 2., 3.], &[4., 5., 6.]),
            [vec![0.; 3], vec![0.; 3]]
        );
        assert!(plan.begin_capture_staging(6, 5));
        assert_eq!(
            process(&mut plan, &[7.; 3], &[8.; 3]),
            [vec![0.; 3], vec![0.; 3]]
        );
        let mut stereo = [0.; 10];
        assert_eq!(plan.copy_capture_staged_interleaved(6, 0, &mut stereo), 5);
        assert_eq!(stereo, [0., 0., 0., 0., 1., 4., 2., 5., 3., 6.]);
    }

    #[test]
    fn monitor_input_is_an_explicit_gain_controlled_route() {
        let description = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(2, NodeKind::InputMonitor { gain: 0.0 }),
                node(3, NodeKind::Output),
            ],
            connections: vec![edge(2, 3, 0)],
        };
        let mut plan = description.compile(48_000.0, 4).unwrap();
        assert_eq!(plan.node_count(), 2); // raw input is not part of the audible path
        assert_eq!(
            process(&mut plan, &[0.5; 4], &[1.0; 4]),
            [vec![0.0; 4], vec![0.0; 4]]
        );
        assert!(plan.set_parameter(2, 0, 0.25));
        assert_eq!(
            process(&mut plan, &[0.5; 4], &[1.0; 4]),
            [vec![0.125; 4], vec![0.25; 4]]
        );
    }

    #[test]
    fn main_directional_updates_sample_cursor_and_sync_retrigger_before_each_block() {
        let description = GraphDescription {
            nodes: vec![
                node(2, NodeKind::SampleRegion),
                node(
                    11,
                    NodeKind::Oscillator {
                        frequency: 220.0,
                        amplitude: 0.5,
                        waveform: 1,
                    },
                ),
                node(
                    12,
                    NodeKind::Sum2 {
                        gain_a: 1.0,
                        gain_b: 0.1,
                    },
                ),
                node(5, NodeKind::Output),
            ],
            connections: vec![
                edge(2, 11, 0),
                edge(2, 12, 0),
                edge(11, 12, 1),
                edge(12, 5, 0),
            ],
        };
        let mut plan = description.compile(48_000.0, 128).unwrap();
        assert!(!plan.configure_main_directional(99, 2));
        assert!(plan.configure_main_directional(11, 2));
        assert!(plan.load_sample_stereo(2, vec![0.25; 48_000 * 2], 48_000.0));
        assert!(plan.set_parameter(2, 6, 1.0));
        for (id, value) in [(0, 2.0), (1, 220.0), (2, 1.0), (3, 1.0), (4, 1.0), (5, 1.0)] {
            assert!(plan.set_main_directional_parameter(id, value));
        }
        let silence = [0.0; 128];
        let _ = process(&mut plan, &silence, &silence);
        let fm_position = plan.node_meter(2, 0).unwrap();
        assert!(fm_position > 0.001 && fm_position < 110.0 / 47_999.0);

        for (id, value) in [(0, 3.0), (1, 1000.0), (6, 1.0), (7, -0.5)] {
            assert!(plan.set_main_directional_parameter(id, value));
        }
        let _ = process(&mut plan, &silence, &silence);
        let first_cycle = plan.node_meter(2, 0).unwrap();
        let _ = process(&mut plan, &silence, &silence);
        let second_cycle = plan.node_meter(2, 0).unwrap();
        assert!(
            (first_cycle - second_cycle).abs() < 1e-6,
            "retrigger restarts each block"
        );
        assert!(plan.set_main_directional_parameter(6, 0.0));
        let _ = process(&mut plan, &silence, &silence);
        assert!(
            plan.node_meter(2, 0).unwrap() > second_cycle * 1.9,
            "play resumes without resetting"
        );
        assert!(plan.set_parameter(11, 3, 1.0));
        assert!(plan.set_main_directional_parameter(7, 0.5));
        let _ = process(&mut plan, &silence, &silence);
        assert_eq!(
            plan.node_meter(11, 2),
            Some(0.0),
            "sample-facing Sync suppresses hard sync"
        );
        assert!(plan.set_main_directional_parameter(0, 0.0));
        let _ = process(&mut plan, &silence, &silence);
        assert_eq!(
            plan.node_meter(11, 2),
            Some(1.0),
            "normal mode restores manual hard sync"
        );
    }

    #[test]
    fn main_pitch_binding_routes_note_to_wave_sample_and_vocoder_then_restores_manual_targets() {
        let description = GraphDescription {
            nodes: vec![
                node(2, NodeKind::SampleRegion),
                node(
                    6,
                    NodeKind::PhaseVocoder {
                        params: [0.0, 0.0, 1.0, 0.0, 11.0],
                    },
                ),
                node(
                    11,
                    NodeKind::Oscillator {
                        frequency: 330.0,
                        amplitude: 0.5,
                        waveform: 1,
                    },
                ),
                node(
                    12,
                    NodeKind::Sum2 {
                        gain_a: 1.0,
                        gain_b: 1.0,
                    },
                ),
                node(5, NodeKind::Output),
            ],
            connections: vec![
                edge(2, 6, 0),
                edge(6, 12, 0),
                edge(11, 12, 1),
                edge(12, 5, 0),
            ],
        };
        let mut plan = description.compile(48_000.0, 128).unwrap();
        assert!(!plan.configure_main_pitch(6));
        assert!(plan.configure_main_directional(11, 2));
        assert!(!plan.configure_main_pitch(11));
        assert!(plan.configure_main_pitch(6));
        assert!(!plan.set_main_pitch_parameter(2, -1.0));
        assert!(plan.load_sample_stereo(2, vec![0.25; 48_000 * 2], 48_000.0));
        assert!(plan.set_parameter(2, 6, 1.0));
        assert!(plan.set_parameter(2, 0, 0.5));
        assert!(plan.set_main_directional_parameter(1, 330.0));
        assert!(plan.set_main_directional_parameter(2, 0.5));
        for (id, value) in [(0, 1.0), (1, 69.0), (2, 2.0), (3, 12.0), (4, 2.0)] {
            assert!(plan.set_main_pitch_parameter(id, value));
        }
        let silence = [0.0; 128];
        let _ = process(&mut plan, &silence, &silence);
        assert_eq!(plan.node_meter(11, 0), Some(660.0));
        assert_eq!(plan.node_meter(6, 0), Some(1.0));
        assert!((plan.node_meter(6, 1).unwrap() - 7.01955).abs() < 0.001);
        assert_eq!(plan.node_meter(6, 3), Some(1.0));
        let mapped_position = plan.node_meter(2, 0).unwrap();
        assert!((mapped_position - 128.0 / 47_999.0).abs() < 1e-6);

        assert!(plan.set_parameter(6, 1, 7.0));
        assert!(plan.set_parameter(6, 3, 0.25));
        assert!(plan.set_main_pitch_parameter(0, 0.0));
        let _ = process(&mut plan, &silence, &silence);
        assert_eq!(plan.node_meter(11, 0), Some(330.0));
        assert_eq!(plan.node_meter(6, 1), Some(7.0));
        assert_eq!(plan.node_meter(6, 3), Some(0.25));
        let manual_delta = plan.node_meter(2, 0).unwrap() - mapped_position;
        assert!((manual_delta - 64.0 / 47_999.0).abs() < 1e-6);
    }

    #[test]
    fn gain_filter_chain_matches_standalone_filter() {
        let description = GraphDescription {
            nodes: vec![
                node(9, NodeKind::Output),
                node(3, NodeKind::Svf),
                node(2, NodeKind::Gain { gain: 0.5 }),
                node(1, NodeKind::InputRaw),
            ],
            connections: vec![edge(1, 2, 0), edge(2, 3, 0), edge(3, 9, 0)],
        };
        let mut plan = description.compile(48_000.0, 256).unwrap();
        assert_eq!(plan.node_count(), 4);
        assert!(plan.set_parameter(3, 0, 2.0));
        assert!(plan.set_parameter(3, 1, 1500.0));
        assert!(!plan.set_parameter(999, 0, 1.0));
        let left: Vec<_> = (0..256).map(|i| (i as f32 * 0.21).sin()).collect();
        let right: Vec<_> = (0..256).map(|i| (i as f32 * 0.09).cos()).collect();
        let actual = process(&mut plan, &left, &right);
        let scaled_left: Vec<_> = left.iter().map(|value| value * 0.5).collect();
        let scaled_right: Vec<_> = right.iter().map(|value| value * 0.5).collect();
        let mut expected_left = vec![0.0; 256];
        let mut expected_right = vec![0.0; 256];
        let mut filter = Filter::new(48_000.0);
        filter.set_parameter(0, 2.0);
        filter.set_parameter(1, 1500.0);
        filter.process_planar(
            [&scaled_left, &scaled_right],
            [&mut expected_left, &mut expected_right],
        );
        assert_eq!(actual, [expected_left, expected_right]);
    }

    #[test]
    fn gain_smooths_parameter_and_mute_changes() {
        let description = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(2, NodeKind::Gain { gain: 1.0 }),
                node(3, NodeKind::Output),
            ],
            connections: vec![edge(1, 2, 0), edge(2, 3, 0)],
        };
        let mut plan = description.compile(48_000.0, 128).unwrap();
        assert!(plan.set_parameter(2, 0, -1.0)); // legacy Gain clamps to zero
        let [left, right] = process(&mut plan, &[1.0; 128], &[0.5; 128]);
        assert!(left[0] < 1.0 && left[0] > left[127] && left[127] > 0.0);
        assert_eq!(right[0], left[0] * 0.5);
        assert!(plan.set_parameter(2, 0, 1.0));
        let [recovered, _] = process(&mut plan, &[1.0; 128], &[1.0; 128]);
        assert!(recovered[0] > left[127] && recovered[127] > recovered[0]);
        assert!(plan.set_parameter(2, 1, 1.0));
        let [muted, _] = process(&mut plan, &[1.0; 128], &[1.0; 128]);
        assert!(muted[127] < muted[0]);
    }

    #[test]
    fn gain_smoothing_reaches_the_requested_value_instead_of_stalling() {
        let description = GraphDescription {
            nodes: vec![node(1, NodeKind::InputRaw), node(2, NodeKind::Gain { gain: 1.0 }), node(3, NodeKind::Output)],
            connections: vec![edge(1,2,0), edge(2,3,0)],
        };
        let mut plan = description.compile(48_000.,128).unwrap();
        let target = 0.5_f32.powf(1.0 / 580.0);
        assert!(plan.set_parameter(2, 0, target));
        let mut settled = 1.0;
        for _ in 0..400 { settled = process(&mut plan, &[1.0;128], &[1.0;128])[0][127]; }
        assert_eq!(settled, target);
    }

    #[test]
    fn branch_sum_and_linear_blend_route_explicit_sources() {
        let description = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(2, NodeKind::Gain { gain: 0.5 }),
                node(3, NodeKind::Constant { value: 0.25 }),
                node(
                    4,
                    NodeKind::Sum2 {
                        gain_a: 1.0,
                        gain_b: 1.0,
                    },
                ),
                node(5, NodeKind::LinearBlend { mix: 0.5 }),
                node(6, NodeKind::Output),
            ],
            connections: vec![
                edge(1, 2, 0),
                edge(2, 4, 0),
                edge(3, 4, 1),
                edge(4, 5, 0),
                edge(1, 5, 1),
                edge(5, 6, 0),
            ],
        };
        let mut plan = description.compile(48_000.0, 4).unwrap();
        assert_eq!(
            process(&mut plan, &[1.0; 4], &[0.0; 4]),
            [vec![0.875; 4], vec![0.125; 4]]
        );
        assert!(plan.set_parameter(5, 0, 1.0));
        assert_eq!(
            process(&mut plan, &[1.0; 4], &[0.0; 4]),
            [vec![1.0; 4], vec![0.0; 4]]
        );
    }

    #[test]
    fn prepared_graph_reset_discards_reverb_tail_and_preserves_route() {
        let description = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(
                    2,
                    NodeKind::Reverb {
                        params: reverb::DEFAULTS,
                    },
                ),
                node(3, NodeKind::Output),
            ],
            connections: vec![edge(1, 2, 0), edge(2, 3, 0)],
        };
        let mut plan = description.compile(8_000.0, 128).unwrap();
        let mut fresh = description.compile(8_000.0, 128).unwrap();
        let mut impulse = [0.0; 128];
        impulse[0] = 1.0;
        process(&mut plan, &impulse, &impulse);
        let silence = [0.0; 128];
        let mut tail = false;
        for _ in 0..30 {
            let [left, _] = process(&mut plan, &silence, &silence);
            tail |= left.iter().any(|sample| sample.abs() > 0.000001);
        }
        assert!(tail);
        plan.reset_processing();
        assert_eq!(
            process(&mut plan, &silence, &silence),
            process(&mut fresh, &silence, &silence)
        );
        assert_eq!(
            process(&mut plan, &impulse, &impulse),
            process(&mut fresh, &impulse, &impulse)
        );
    }

    #[test]
    fn crossfader_uses_stereo_sources_and_smooths_position() {
        let description = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(2, NodeKind::Constant { value: 0.25 }),
                node(
                    3,
                    NodeKind::Crossfader {
                        position: -1.0,
                        curve: 0.0,
                        mix: 1.0,
                    },
                ),
                node(4, NodeKind::Output),
            ],
            connections: vec![edge(1, 3, 0), edge(2, 3, 1), edge(3, 4, 0)],
        };
        let mut plan = description.compile(48_000.0, 128).unwrap();
        assert_eq!(
            process(&mut plan, &[1.0; 128], &[0.5; 128]),
            [vec![1.0; 128], vec![0.5; 128]]
        );
        assert!(plan.set_parameter(3, 0, 1.0));
        let [left, right] = process(&mut plan, &[1.0; 128], &[0.5; 128]);
        assert!(left[0] > left[127] && left[127] > 0.25);
        assert!(right[0] > right[127] && right[127] > 0.25);
        assert!(!plan.set_parameter(3, 3, 0.5));
    }

    #[test]
    fn mixer_routes_first_and_last_of_thirty_two_stereo_busses() {
        let mut gains = vec![0.0; 32];
        gains[0] = 1.0;
        gains[31] = 1.0;
        let mut pans = vec![0.0; 32];
        pans[0] = -1.0;
        pans[31] = 1.0;
        let description = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(2, NodeKind::Constant { value: 0.25 }),
                node(
                    3,
                    NodeKind::Mixer {
                        inputs: 32,
                        gains,
                        pans,
                        master: 1.0,
                    },
                ),
                node(4, NodeKind::Output),
            ],
            connections: vec![edge(1, 3, 0), edge(2, 3, 31), edge(3, 4, 0)],
        };
        let mut plan = description.compile(48_000.0, 4).unwrap();
        let [left, right] = process(&mut plan, &[1.0; 4], &[0.5; 4]);
        assert!(left.iter().all(|value| (value - 1.0).abs() < 1e-6));
        assert!(right.iter().all(|value| (value - 0.25).abs() < 1e-6));
        assert!(plan.set_parameter(3, 64, 0.0));
        assert!(!plan.set_parameter(3, 65, 0.0)); // linked depth requires exactly two buses

        // Port 32 is the master-gain parameter port of a 32-input mixer; the
        // first port past every signal and parameter port is invalid.
        let mut invalid = description;
        let beyond = invalid.nodes[2].kind.input_count();
        invalid.connections.push(edge(1, 3, beyond));
        assert!(matches!(
            invalid.compile(48_000.0, 4),
            Err(GraphError::InvalidPort(3, port)) if port == beyond
        ));
    }

    #[test]
    fn two_bus_mixer_links_depth_and_restores_independent_gains() {
        let description = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(2, NodeKind::Constant { value: 0.25 }),
                node(
                    3,
                    NodeKind::Mixer {
                        inputs: 2,
                        gains: vec![0.25, 0.75],
                        pans: vec![0.0, 0.0],
                        master: 1.0,
                    },
                ),
                node(4, NodeKind::Output),
            ],
            connections: vec![edge(1, 3, 0), edge(2, 3, 1), edge(3, 4, 0)],
        };
        let mut plan = description.compile(48_000.0, 128).unwrap();
        let input = [1.0; 128];
        let settle = |plan: &mut ExecutionPlan| {
            let mut output = [Vec::new(), Vec::new()];
            for _ in 0..128 {
                output = process(plan, &input, &input);
            }
            output[0][127]
        };
        let independent = settle(&mut plan);
        assert!(
            (independent - (0.25 + 0.75 * 0.25) * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5
        );
        assert!(plan.set_parameter(3, 65, 0.0));
        assert!(plan.set_parameter(3, 66, 1.0));
        let base = settle(&mut plan);
        assert!(
            (base - std::f32::consts::FRAC_1_SQRT_2).abs() < 5e-5,
            "base {base}"
        );
        assert!(plan.set_parameter(3, 65, 1.0));
        let additive = settle(&mut plan);
        assert!((additive - 0.25 * std::f32::consts::FRAC_1_SQRT_2).abs() < 5e-5);
        assert!(plan.set_parameter(3, 1, 0.4));
        assert!(plan.set_parameter(3, 2, 0.6));
        assert!((settle(&mut plan) - additive).abs() < 5e-5);
        assert!(plan.set_parameter(3, 66, 0.0));
        assert!(
            (settle(&mut plan) - (0.4 + 0.6 * 0.25) * std::f32::consts::FRAC_1_SQRT_2).abs() < 5e-5
        );
        assert!(!plan.set_parameter(3, 67, 0.5));
    }

    #[test]
    fn main_voice_bank_renders_timed_chord_and_releases_one_note() {
        let description = GraphDescription {
            nodes: vec![
                node(1, NodeKind::MainVoiceBank { fft_order: 9 }),
                node(2, NodeKind::Output),
            ],
            connections: vec![edge(1, 2, 0)],
        };
        let mut plan = description.compile(8_000.0, 128).unwrap();
        assert!(plan.load_sample_stereo(1, vec![0.5; 8_000 * 2], 8_000.0));
        assert!(plan.set_parameter(1, 1, 1.0));
        assert!(plan.set_parameter(1, 11, 0.001));
        assert!(plan.set_parameter(1, 14, 0.001));
        let silence = [0.0; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        let events = [
            TimedEvent {
                offset: 10,
                node: 1,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 100,
                },
            },
            TimedEvent {
                offset: 32,
                node: 1,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 67,
                    velocity: 100,
                },
            },
            TimedEvent {
                offset: 64,
                node: 1,
                kind: EventKind::NoteOff {
                    channel: 0,
                    note: 60,
                },
            },
        ];
        plan.process_with_events([&silence, &silence], [&mut left, &mut right], &events)
            .unwrap();
        assert!(left[..10].iter().all(|value| *value == 0.0));
        assert!(left[18..32].iter().any(|value| *value > 0.01));
        assert!(left[40] > left[25]);
        assert_eq!(plan.node_meter(1, 0), Some(1.0));
        assert!(left[100] > 0.01);
        assert_eq!(left, right);
    }

    #[test]
    fn note_events_take_effect_at_sample_offsets() {
        let description = GraphDescription {
            nodes: vec![node(1, NodeKind::VoiceSynth), node(2, NodeKind::Output)],
            connections: vec![edge(1, 2, 0)],
        };
        let mut plan = description.compile(48_000.0, 128).unwrap();
        plan.set_parameter(1, 1, 0.001);
        plan.set_parameter(1, 4, 0.001);
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        let input = [0.0; 128];
        let events = [
            TimedEvent {
                offset: 10,
                node: 1,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 69,
                    velocity: 127,
                },
            },
            TimedEvent {
                offset: 40,
                node: 1,
                kind: EventKind::NoteOff {
                    channel: 0,
                    note: 69,
                },
            },
        ];
        plan.process_with_events([&input, &input], [&mut left, &mut right], &events)
            .unwrap();
        assert!(left[..10].iter().all(|value| *value == 0.0));
        assert_eq!(left[10], 0.0); // phase and envelope both start at zero
        assert!(left[12..40].iter().any(|value| value.abs() > 0.001));
        assert!(left[90..].iter().all(|value| *value == 0.0));
        assert_eq!(left, right);

        let invalid = [TimedEvent {
            offset: 128,
            node: 1,
            kind: EventKind::AllNotesOff,
        }];
        assert_eq!(
            plan.process_with_events([&input, &input], [&mut left, &mut right], &invalid),
            Err(EventError::OffsetOutOfRange)
        );
    }

    #[test]
    fn typed_midi_chain_matches_direct_timed_voice_events_and_held_remap() {
        let routed = GraphDescription {
            nodes: vec![
                node(1, NodeKind::MidiInput),
                node(2, NodeKind::MidiTranspose { semitones: 7.0 }),
                node(3, NodeKind::VoiceSynth),
                node(4, NodeKind::Output),
            ],
            connections: vec![edge(1, 2, 0), edge(2, 3, 0), edge(3, 4, 0)],
        };
        let direct = GraphDescription {
            nodes: vec![node(3, NodeKind::VoiceSynth), node(4, NodeKind::Output)],
            connections: vec![edge(3, 4, 0)],
        };
        let mut routed = routed.compile(48_000.0, 128).unwrap();
        let mut direct = direct.compile(48_000.0, 128).unwrap();
        let silence = [0.0; 128];
        let mut routed_audio = [0.0; 128];
        let mut routed_right = [0.0; 128];
        let mut direct_audio = [0.0; 128];
        let mut direct_right = [0.0; 128];
        for (plan, target, note, left, right) in [
            (&mut routed, 1, 60, &mut routed_audio, &mut routed_right),
            (&mut direct, 3, 67, &mut direct_audio, &mut direct_right),
        ] {
            plan.process_with_events(
                [&silence, &silence],
                [left, right],
                &[TimedEvent {
                    offset: 10,
                    node: target,
                    kind: EventKind::NoteOn {
                        channel: 0,
                        note,
                        velocity: 100,
                    },
                }],
            )
            .unwrap();
        }
        assert_eq!(routed_audio, direct_audio);
        assert_eq!(routed_right, direct_right);

        assert!(routed.set_parameter(2, 0, 12.0));
        let remap = [
            TimedEvent {
                offset: 0,
                node: 3,
                kind: EventKind::NoteOff {
                    channel: 0,
                    note: 67,
                },
            },
            TimedEvent {
                offset: 0,
                node: 3,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 72,
                    velocity: 100,
                },
            },
        ];
        direct
            .process_with_events(
                [&silence, &silence],
                [&mut direct_audio, &mut direct_right],
                &remap,
            )
            .unwrap();
        routed.process([&silence, &silence], [&mut routed_audio, &mut routed_right]);
        assert_eq!(routed_audio, direct_audio);

        let wrong_type = GraphDescription {
            nodes: vec![node(1, NodeKind::MidiInput), node(2, NodeKind::Output)],
            connections: vec![edge(1, 2, 0)],
        };
        assert!(matches!(
            wrong_type.compile(48_000.0, 128),
            Err(GraphError::SignalTypeMismatch(1, 2, 0))
        ));
    }

    #[test]
    fn arpeggiator_deadlines_and_audio_do_not_depend_on_block_size() {
        fn run(block: usize) -> (Vec<f32>, Vec<(usize, EventKind)>) {
            let graph = GraphDescription {
                nodes: vec![
                    node(1, NodeKind::MidiInput),
                    node(
                        2,
                        NodeKind::MidiArpeggiator {
                            rate: 8.0,
                            mode: 0.0,
                        },
                    ),
                    node(3, NodeKind::VoiceSynth),
                    node(4, NodeKind::Output),
                ],
                connections: vec![edge(1, 2, 0), edge(2, 3, 0), edge(3, 4, 0)],
            };
            let mut plan = graph.compile(48_000.0, block).unwrap();
            let silence = vec![0.0; block];
            let mut audio = Vec::with_capacity(12_288);
            let mut trace = Vec::new();
            let mut last_sequence = 0;
            for start in (0..12_288).step_by(block) {
                let mut events = Vec::new();
                for (frame, kind) in [
                    (
                        0,
                        EventKind::NoteOn {
                            channel: 0,
                            note: 60,
                            velocity: 90,
                        },
                    ),
                    (
                        480,
                        EventKind::NoteOn {
                            channel: 0,
                            note: 64,
                            velocity: 100,
                        },
                    ),
                    (9500, EventKind::AllNotesOff),
                ] {
                    if (start..start + block).contains(&frame) {
                        events.push(TimedEvent {
                            offset: frame - start,
                            node: 1,
                            kind,
                        });
                    }
                }
                let mut left = vec![0.0; block];
                let mut right = vec![0.0; block];
                plan.process_with_events([&silence, &silence], [&mut left, &mut right], &events)
                    .unwrap();
                audio.extend_from_slice(&left);
                for index in 0..plan.midi_trace_count() {
                    let entry = plan.midi_trace_entry(index).unwrap();
                    if entry.sequence > last_sequence {
                        assert!(
                            entry.offset < block,
                            "trace offset must belong to this block"
                        );
                        trace.push((start + entry.offset, entry.kind));
                        last_sequence = entry.sequence;
                    }
                }
            }
            (audio, trace)
        }
        let expected = vec![
            (
                1440,
                EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 90,
                },
            ),
            (
                5040,
                EventKind::NoteOff {
                    channel: 0,
                    note: 60,
                },
            ),
            (
                7440,
                EventKind::NoteOn {
                    channel: 0,
                    note: 64,
                    velocity: 100,
                },
            ),
            (
                9500,
                EventKind::NoteOff {
                    channel: 0,
                    note: 64,
                },
            ),
        ];
        let (audio, trace) = run(64);
        assert_eq!(trace, expected);
        assert!(audio[1500..4500].iter().any(|sample| sample.abs() > 0.001));
        for block in [128, 256] {
            let (other_audio, other_trace) = run(block);
            assert_eq!(other_trace, expected);
            assert_eq!(other_audio, audio);
        }
    }

    #[test]
    fn midi_trace_distinguishes_suppressed_and_emitted_notes_at_their_offsets() {
        let graph = GraphDescription {
            nodes: vec![
                node(1, NodeKind::MidiInput),
                node(
                    2,
                    NodeKind::MidiNoteFilter {
                        low: 36.0,
                        high: 96.0,
                        mode: 0,
                    },
                ),
                node(3, NodeKind::VoiceSynth),
                node(4, NodeKind::Output),
            ],
            connections: vec![edge(1, 2, 0), edge(2, 3, 0), edge(3, 4, 0)],
        };
        let mut plan = graph.compile(48_000.0, 128).unwrap();
        let silence = [0.0; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        let events = [
            TimedEvent {
                offset: 7,
                node: 1,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 20,
                    velocity: 90,
                },
            },
            TimedEvent {
                offset: 9,
                node: 1,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 100,
                },
            },
        ];
        plan.process_with_events([&silence, &silence], [&mut left, &mut right], &events)
            .unwrap();
        assert_eq!(plan.midi_trace_count(), 2);
        assert_eq!(
            plan.midi_trace_entry(0),
            Some(MidiTraceEntry {
                sequence: 1,
                node: 2,
                offset: 7,
                kind: events[0].kind,
                emitted: false,
            })
        );
        assert_eq!(
            plan.midi_trace_entry(1),
            Some(MidiTraceEntry {
                sequence: 2,
                node: 2,
                offset: 9,
                kind: events[1].kind,
                emitted: true,
            })
        );
        assert!(plan.set_parameter(2, 2, 1.0));
        assert_eq!(
            plan.midi_trace_entry(2).unwrap().kind,
            EventKind::NoteOff {
                channel: 0,
                note: 60
            }
        );
        assert_eq!(
            plan.midi_trace_entry(3).unwrap().kind,
            EventKind::NoteOn {
                channel: 0,
                note: 20,
                velocity: 90
            }
        );
        assert_eq!(plan.midi_trace_entry(4), None);
        for mode in (0..20).map(|index| (index % 2) as f32) {
            assert!(plan.set_parameter(2, 2, mode));
        }
        assert_eq!(plan.midi_trace_count(), MIDI_TRACE_CAPACITY);
        assert_eq!(plan.midi_trace_entry(0).unwrap().sequence, 13);
        assert_eq!(
            plan.midi_trace_entry(MIDI_TRACE_CAPACITY - 1)
                .unwrap()
                .sequence,
            44
        );
    }

    #[test]
    fn oscillator_phase_continues_across_block_boundaries() {
        let description = GraphDescription {
            nodes: vec![
                node(
                    1,
                    NodeKind::Oscillator {
                        frequency: 440.0,
                        amplitude: 0.5,
                        waveform: 0,
                    },
                ),
                node(2, NodeKind::Output),
            ],
            connections: vec![edge(1, 2, 0)],
        };
        let mut whole = description.compile(48_000.0, 128).unwrap();
        let mut split = description.compile(48_000.0, 128).unwrap();
        let silence = [0.0; 128];
        let [expected, _] = process(&mut whole, &silence, &silence);
        let [first, _] = process(&mut split, &silence[..64], &silence[..64]);
        let [second, _] = process(&mut split, &silence[..64], &silence[..64]);
        assert_eq!(expected, [first, second].concat());
    }

    #[test]
    fn control_ports_are_typed_and_modulate_audio_per_sample() {
        let nodes = vec![
            node(1, NodeKind::Constant { value: 1.0 }),
            node(
                2,
                NodeKind::Lfo {
                    waveform: 0,
                    rate: 10.0,
                },
            ),
            node(
                3,
                NodeKind::ModulatedGain {
                    base: 0.5,
                    depth: 0.4,
                },
            ),
            node(4, NodeKind::Output),
        ];
        let wrong = GraphDescription {
            nodes: nodes.clone(),
            connections: vec![edge(2, 4, 0)],
        };
        assert!(matches!(
            wrong.compile(1_000.0, 100),
            Err(GraphError::SignalTypeMismatch(2, 4, 0))
        ));
        let graph = GraphDescription {
            nodes,
            connections: vec![edge(1, 3, 0), edge(2, 3, 1), edge(3, 4, 0)],
        };
        let mut plan = graph.compile(1_000.0, 100).unwrap();
        let input = [0.0; 100];
        let [left, right] = process(&mut plan, &input, &input);
        assert_eq!(left, right);
        assert!((left[0] - 0.5).abs() < 1e-6);
        assert!((left[25] - 0.9).abs() < 1e-5);
        assert!((left[75] - 0.1).abs() < 1e-5);
    }

    #[test]
    fn slew_control_preserves_cv_type_and_changes_modulation_shape() {
        let make_graph = |up, down| GraphDescription {
            nodes: vec![
                node(1, NodeKind::Constant { value: 0.5 }),
                node(
                    2,
                    NodeKind::Lfo {
                        waveform: 2,
                        rate: 20.0,
                    },
                ),
                node(3, NodeKind::SlewControl { up, down }),
                node(
                    4,
                    NodeKind::ModulatedGain {
                        base: 0.5,
                        depth: 0.5,
                    },
                ),
                node(5, NodeKind::Output),
            ],
            connections: vec![edge(1, 4, 0), edge(2, 3, 0), edge(3, 4, 1), edge(4, 5, 0)],
        };
        let mut direct = make_graph(1.0, 1.0).compile(1_000.0, 100).unwrap();
        let mut smoothed = make_graph(12.0, 40.0).compile(1_000.0, 100).unwrap();
        let silence = [0.0; 100];
        let [dry, _] = process(&mut direct, &silence, &silence);
        let [slewed, _] = process(&mut smoothed, &silence, &silence);
        assert!(
            dry.iter()
                .zip(slewed.iter())
                .any(|(a, b)| (a - b).abs() > 0.02)
        );
        let mut invalid = make_graph(12.0, 40.0);
        invalid.connections[1] = edge(1, 3, 0);
        assert!(matches!(
            invalid.compile(1_000.0, 100),
            Err(GraphError::SignalTypeMismatch(1, 3, 0))
        ));
    }

    #[test]
    fn scalar_cv_chain_routes_hold_transform_and_four_input_mix() {
        let graph = GraphDescription {
            nodes: vec![
                node(1, NodeKind::Constant { value: 0.5 }),
                node(
                    2,
                    NodeKind::Lfo {
                        waveform: 1,
                        rate: 5.0,
                    },
                ),
                node(
                    3,
                    NodeKind::Lfo {
                        waveform: 2,
                        rate: 10.0,
                    },
                ),
                node(4, NodeKind::SampleHold { mode: 0 }),
                node(
                    5,
                    NodeKind::AttenuverterBias {
                        amount: -0.5,
                        bias: 0.2,
                    },
                ),
                node(
                    6,
                    NodeKind::CvMix {
                        levels: [0.8, 0.2, 0.0, 0.0],
                        offset: 0.1,
                    },
                ),
                node(
                    7,
                    NodeKind::ModulatedGain {
                        base: 0.5,
                        depth: 0.5,
                    },
                ),
                node(8, NodeKind::Output),
            ],
            connections: vec![
                edge(1, 7, 0),
                edge(2, 4, 0),
                edge(3, 4, 1),
                edge(4, 5, 0),
                edge(5, 6, 0),
                edge(2, 6, 1),
                edge(6, 7, 1),
                edge(7, 8, 0),
            ],
        };
        let mut plan = graph.clone().compile(1_000.0, 100).unwrap();
        let silence = [0.0; 100];
        let [left, right] = process(&mut plan, &silence, &silence);
        assert_eq!(left, right);
        assert!(left.iter().all(|sample| sample.is_finite()));
        assert!(plan.node_meter(4, 0).unwrap().abs() <= 1.0);
        assert!(plan.node_meter(5, 0).unwrap().abs() <= 1.0);
        assert!(plan.node_meter(6, 0).unwrap().abs() <= 1.0);
        assert!((0.0..=2.0).contains(&plan.node_meter(7, 0).unwrap()));
        let mut invalid = graph;
        invalid.connections[3] = edge(1, 5, 0);
        assert!(matches!(
            invalid.compile(1_000.0, 100),
            Err(GraphError::SignalTypeMismatch(1, 5, 0))
        ));
    }

    #[test]
    fn compare_and_range_use_control_block_ticks_and_distinct_trigger_port() {
        let graph = |output_port| GraphDescription {
            nodes: vec![
                node(1, NodeKind::Constant { value: 1.0 }),
                node(
                    2,
                    NodeKind::Lfo {
                        waveform: 0,
                        rate: 1.0,
                    },
                ),
                node(3, NodeKind::CvCompare),
                node(4, NodeKind::CvRange),
                node(
                    5,
                    NodeKind::ModulatedGain {
                        base: 0.0,
                        depth: 1.0,
                    },
                ),
                node(6, NodeKind::Output),
            ],
            connections: vec![
                edge(2, 3, 0),
                Connection {
                    from: 3,
                    output_port,
                    to: 4,
                    input_port: 0,
                },
                edge(4, 5, 1),
                edge(1, 5, 0),
                edge(5, 6, 0),
            ],
        };
        let mut gate = graph(0).compile(1_000.0, 10).unwrap();
        let mut trigger = graph(1).compile(1_000.0, 10).unwrap();
        for plan in [&mut gate, &mut trigger] {
            assert!(plan.set_parameter(4, 0, 0.2));
            assert!(plan.set_parameter(4, 1, 0.7));
            assert!(plan.set_parameter(4, 2, 1.0));
        }
        let silence = [0.0; 10];
        for pulse in [1.0, 1.0, 0.0] {
            let [gate_audio, _] = process(&mut gate, &silence, &silence);
            let [trigger_audio, _] = process(&mut trigger, &silence, &silence);
            assert_eq!(gate.node_meter(3, 0), Some(1.0));
            assert_eq!(trigger.node_meter(3, 1), Some(pulse));
            assert_eq!(gate.node_meter(4, 0), Some(0.7));
            assert_eq!(
                trigger.node_meter(4, 0),
                Some(if pulse > 0.0 { 0.7 } else { 0.2 })
            );
            assert!(gate_audio.last().unwrap() > trigger_audio.last().unwrap() || pulse > 0.0);
        }
        assert!(matches!(
            GraphDescription {
                connections: vec![edge(1, 3, 0)],
                ..graph(0)
            }
            .compile(1_000.0, 10),
            Err(GraphError::SignalTypeMismatch(1, 3, 0))
        ));
    }

    #[test]
    fn patchable_routes_preserve_kernels_and_recompute_reachability() {
        let graph = GraphDescription {
            nodes: vec![
                node(1, NodeKind::Constant { value: 0.5 }),
                node(
                    2,
                    NodeKind::Lfo {
                        waveform: 0,
                        rate: 2.0,
                    },
                ),
                node(
                    3,
                    NodeKind::AttenuverterBias {
                        amount: 1.0,
                        bias: 0.0,
                    },
                ),
                node(
                    4,
                    NodeKind::ModulatedGain {
                        base: 0.5,
                        depth: 0.5,
                    },
                ),
                node(5, NodeKind::Output),
                node(
                    6,
                    NodeKind::Lfo {
                        waveform: 1,
                        rate: 3.0,
                    },
                ),
            ],
            connections: vec![edge(1, 4, 0), edge(2, 3, 0), edge(3, 4, 1), edge(4, 5, 0)],
        };
        let mut plan = graph.compile_patchable(1_000.0, 100).unwrap();
        assert_eq!(plan.node_count(), 6);
        assert!(!plan.nodes.iter().find(|node| node.id == 6).unwrap().active);
        let silence = [0.0; 100];
        process(&mut plan, &silence, &silence);
        let scaled = plan.node_meter(3, 0).unwrap();
        assert!(plan.set_route(4, 1, None).is_ok());
        assert!(!plan.nodes.iter().find(|node| node.id == 3).unwrap().active);
        assert_eq!(plan.node_meter(3, 0), Some(scaled));
        assert!(plan.set_route(4, 1, Some(6)).is_ok());
        assert!(plan.nodes.iter().find(|node| node.id == 6).unwrap().active);
        assert!(!plan.nodes.iter().find(|node| node.id == 3).unwrap().active);
        assert_eq!(
            plan.set_route(4, 1, Some(1)),
            Err(GraphError::SignalTypeMismatch(1, 4, 1))
        );
        assert_eq!(
            plan.set_route(4, 0, Some(2)),
            Err(GraphError::SignalTypeMismatch(2, 4, 0))
        );
        assert_eq!(plan.set_route(3, 0, Some(3)), Err(GraphError::Cycle));
        let [left, right] = process(&mut plan, &silence, &silence);
        assert_eq!(left, right);
        assert!(left.iter().all(|value| value.is_finite()));
        assert_eq!(plan.node_meter(3, 0), Some(scaled));
        assert_eq!(plan.node_active(3), Some(false));
        assert!(plan.set_route(4, 1, Some(3)).is_ok());
        process(&mut plan, &silence, &silence);
        assert_ne!(plan.node_meter(3, 0), Some(scaled));
        assert_eq!(plan.node_active(3), Some(true));
        let mut fixed = graph.compile(1_000.0, 100).unwrap();
        assert_eq!(
            fixed.set_route(4, 1, Some(2)),
            Err(GraphError::RouteChangeUnavailable)
        );
    }

    #[test]
    fn patchable_route_reorders_later_source_and_rejects_a_real_cycle() {
        let graph = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(2, NodeKind::Gain { gain: 0.5 }),
                node(3, NodeKind::Output),
                node(4, NodeKind::Gain { gain: 0.8 }),
                node(5, NodeKind::Gain { gain: 0.5 }),
            ],
            connections: vec![edge(1, 2, 0), edge(2, 3, 0), edge(1, 4, 0), edge(4, 5, 0)],
        };
        let mut plan = graph.compile_patchable(48_000.0, 128).unwrap();
        let target = plan.nodes.iter().position(|node| node.id == 2).unwrap();
        let source = plan.nodes.iter().position(|node| node.id == 5).unwrap();
        assert!(source > target);
        let input = [1.0; 128];
        let before = process(&mut plan, &input, &input);
        assert!((before[0][127] - 0.5).abs() < 1e-6);
        plan.set_route(2, 0, Some(5)).unwrap();
        let after = process(&mut plan, &input, &input);
        assert!((after[0][127] - 0.2).abs() < 1e-6);
        assert_eq!(plan.nodes[plan.output_index.unwrap()].id, 3);
        assert_eq!(plan.nodes.last().unwrap().id, 3);
        assert_eq!(plan.set_route(5, 0, Some(2)), Err(GraphError::Cycle));
        assert_eq!(process(&mut plan, &input, &input), after);
    }

    #[test]
    fn route_reorder_keeps_oscillator_phase_when_reactivated() {
        let graph = GraphDescription {
            nodes: vec![
                node(
                    1,
                    NodeKind::Oscillator {
                        frequency: 440.0,
                        amplitude: 1.0,
                        waveform: 0,
                    },
                ),
                node(2, NodeKind::Gain { gain: 1.0 }),
                node(3, NodeKind::Output),
                node(
                    4,
                    NodeKind::Oscillator {
                        frequency: 220.0,
                        amplitude: 1.0,
                        waveform: 0,
                    },
                ),
                node(5, NodeKind::Gain { gain: 1.0 }),
            ],
            connections: vec![edge(1, 2, 0), edge(2, 3, 0), edge(4, 5, 0)],
        };
        let mut switched = graph.compile_patchable(48_000.0, 128).unwrap();
        let mut reference = graph.compile_patchable(48_000.0, 128).unwrap();
        let silence = [0.0; 128];
        assert_eq!(
            process(&mut switched, &silence, &silence),
            process(&mut reference, &silence, &silence)
        );
        let source = switched.nodes.iter().position(|node| node.id == 5).unwrap();
        let target = switched.nodes.iter().position(|node| node.id == 2).unwrap();
        assert!(source > target);
        switched.set_route(2, 0, Some(5)).unwrap();
        process(&mut switched, &silence, &silence);
        switched.set_route(2, 0, Some(1)).unwrap();
        assert_eq!(
            process(&mut switched, &silence, &silence),
            process(&mut reference, &silence, &silence)
        );
    }

    #[test]
    fn patchable_ring_audio_route_switches_modulator_and_resumes_phase() {
        let graph = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(
                    2,
                    NodeKind::RingModulator {
                        params: [180.0, 1.0, 1.0, 0.0, 1.0],
                    },
                ),
                node(3, NodeKind::Output),
                node(
                    4,
                    NodeKind::Lfo {
                        waveform: 0,
                        rate: 2.0,
                    },
                ),
            ],
            connections: vec![edge(1, 2, 0), edge(2, 3, 0)],
        };
        let mut switched = graph.clone().compile_patchable(48_000.0, 128).unwrap();
        let mut internal = graph.compile_patchable(48_000.0, 128).unwrap();
        let carrier = [0.5; 128];
        let first = process(&mut switched, &carrier, &carrier);
        assert_eq!(first, process(&mut internal, &carrier, &carrier));
        assert!(switched.set_route(2, 1, Some(1)).is_ok());
        assert_eq!(
            switched.set_route(2, 1, Some(4)),
            Err(GraphError::SignalTypeMismatch(4, 2, 1))
        );
        assert_eq!(switched.set_route(2, 1, Some(2)), Err(GraphError::Cycle));
        let [left, right] = process(&mut switched, &carrier, &carrier);
        assert!(
            left.iter()
                .chain(right.iter())
                .all(|sample| (*sample - 0.25).abs() < 1e-6)
        );
        assert!(switched.set_route(2, 1, None).is_ok());
        assert_eq!(
            process(&mut switched, &carrier, &carrier),
            process(&mut internal, &carrier, &carrier)
        );
    }

    #[test]
    fn envelope_control_routes_audio_detector_to_cv_without_host_messages() {
        let nodes = vec![
            node(1, NodeKind::InputRaw),
            node(
                2,
                NodeKind::EnvelopeControl {
                    attack_ms: 0.1,
                    release_ms: 20.0,
                    sensitivity: 1.0,
                    highpass_hz: 5.0,
                    mode: 0,
                },
            ),
            node(
                3,
                NodeKind::ModulatedGain {
                    base: 1.0,
                    depth: -1.0,
                },
            ),
            node(4, NodeKind::Output),
        ];
        let description = GraphDescription {
            nodes: nodes.clone(),
            connections: vec![edge(1, 2, 0), edge(1, 3, 0), edge(2, 3, 1), edge(3, 4, 0)],
        };
        let mut plan = description.compile(48_000.0, 256).unwrap();
        let [left, right] = process(&mut plan, &[0.6; 256], &[0.4; 256]);
        assert!(left[255] < left[0]);
        assert!(right[255] < right[0]);
        assert!(plan.node_meter(2, 0).unwrap() > 0.0);
        let bad = GraphDescription {
            nodes,
            connections: vec![edge(1, 2, 0), edge(2, 4, 0)],
        };
        assert_eq!(
            bad.compile(48_000.0, 256).err(),
            Some(GraphError::SignalTypeMismatch(2, 4, 0))
        );
    }

    #[test]
    fn rejects_cycles_and_duplicate_input_ports() {
        let nodes = vec![
            node(1, NodeKind::Gain { gain: 1.0 }),
            node(2, NodeKind::Gain { gain: 1.0 }),
            node(3, NodeKind::Output),
        ];
        let cyclic = GraphDescription {
            nodes: nodes.clone(),
            connections: vec![edge(1, 2, 0), edge(2, 1, 0), edge(2, 3, 0)],
        };
        assert!(matches!(
            cyclic.compile(48_000.0, 128),
            Err(GraphError::Cycle)
        ));
        let double = GraphDescription {
            nodes,
            connections: vec![edge(1, 3, 0), edge(2, 3, 0)],
        };
        assert!(matches!(
            double.compile(48_000.0, 128),
            Err(GraphError::OccupiedPort(3, 0))
        ));
        let invalid_output = GraphDescription {
            nodes: vec![
                node(1, NodeKind::Output),
                node(2, NodeKind::Gain { gain: 1.0 }),
            ],
            connections: vec![edge(1, 2, 0)],
        };
        assert!(matches!(
            invalid_output.compile(48_000.0, 128),
            Err(GraphError::OutputAsSource(1))
        ));
    }

    #[test]
    fn quantized_looper_composes_from_record_state_quantizer_and_loop_layer() {
        // input -> loop-layer -> output; record-state take -> quantizer -> commit.
        // 1 kHz, 120 bpm: 2,000 frames per bar. A 1,120-frame take snaps to
        // the 1/16-bar grid (125 frames): 1,125 frames.
        let port = |from, output_port, to, input_port| Connection {
            from,
            output_port,
            to,
            input_port,
        };
        let graph = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(
                    2,
                    NodeKind::LoopLayer {
                        capacity_seconds: 4.0,
                    },
                ),
                node(3, NodeKind::Output),
                node(4, NodeKind::ControlValue { value: 0.0 }),
                node(5, NodeKind::RecordState),
                node(6, NodeKind::MusicalQuantizer),
            ],
            connections: vec![
                edge(1, 2, 0),
                edge(2, 3, 0),
                edge(4, 5, 0),
                port(5, 2, 6, 0),
                port(6, 1, 2, 1),
            ],
        };
        let mut plan = graph.compile(1_000.0, 100).unwrap();
        assert_eq!(plan.node_meter(2, 1), Some(0.0));
        // Arm recording through the control value feeding record-state.
        assert!(plan.set_parameter(4, 0, 1.0));
        let signal = [0.5; 100];
        process(&mut plan, &signal, &signal);
        assert_eq!(plan.node_meter(5, 0), Some(1.0));
        for _ in 0..10 {
            process(&mut plan, &signal, &signal);
        }
        // 1,100 frames recorded; drop the arm and re-raise to end the take,
        // which happens 20 frames into the next block.
        assert!(plan.set_parameter(4, 0, 0.0));
        let silence = [0.0; 20];
        process(&mut plan, &silence, &silence);
        assert!(plan.set_parameter(4, 0, 1.0));
        let [left, _] = process(&mut plan, &silence, &silence);
        assert_eq!(plan.node_meter(5, 0), Some(0.0), "take finished");
        assert_eq!(plan.node_meter(6, 0), Some(1_125.0), "quantized to the 1/16 grid");
        // The loop layer commits on the same block and begins playback next block.
        assert!(left.iter().all(|sample| *sample == 0.0), "nothing audible yet");
        let [left, _] = process(&mut plan, &silence, &silence);
        assert_eq!(plan.node_meter(2, 3), Some(1_125.0));
        assert_eq!(plan.node_meter(2, 1), Some(0.5625));
        assert_eq!(plan.node_meter(2, 2), Some(1.0), "commit starts playback");
        // The take ran 1,121 frames and quantized to 1,125, so the loop holds a
        // few frames of pre-roll before the recorded signal.
        let recorded = left.iter().filter(|sample| (**sample - 0.5).abs() < 1e-6).count();
        assert!(recorded >= 15 && recorded + 5 >= left.len(), "{left:?}");
        assert!(plan.node_meter(2, 0).unwrap() > 0.0);
    }

    #[test]
    fn looper_control_kinds_declare_control_ports_and_reject_audio_sources() {
        let kinds = [
            NodeKind::TransportState,
            NodeKind::RecordState,
            NodeKind::RecordModePolicy,
            NodeKind::MusicalQuantizer,
            NodeKind::TempoInference,
            NodeKind::ForwardCommitScheduler,
        ];
        for kind in kinds {
            for port in 0..kind.input_count() {
                assert_eq!(kind.input_signal(port), SignalKind::Control, "{kind:?} in {port}");
                assert!(kind.input_port_name(port).is_some());
            }
            for port in 0..kind.output_port_count() {
                assert_eq!(kind.output_port_signal(port), Some(SignalKind::Control));
                assert!(kind.output_port_name(port).is_some());
            }
        }
        let layer = NodeKind::LoopLayer {
            capacity_seconds: 1.0,
        };
        assert_eq!(layer.input_signal(0), SignalKind::Audio);
        assert!((1..5).all(|port| layer.input_signal(port) == SignalKind::Control));
        assert_eq!(layer.output_port_signal(0), Some(SignalKind::Audio));
        assert!((1..4).all(|port| layer.output_port_signal(port) == Some(SignalKind::Control)));
        let gate = NodeKind::PlaybackGate;
        assert_eq!(gate.input_signal(0), SignalKind::Audio);
        assert_eq!(gate.input_signal(1), SignalKind::Control);
        let invalid = GraphDescription {
            nodes: vec![node(1, NodeKind::InputRaw), node(2, NodeKind::RecordState), node(3, NodeKind::Output)],
            connections: vec![edge(1, 2, 0), edge(2, 3, 0)],
        };
        assert!(matches!(
            invalid.compile(1_000.0, 16),
            Err(GraphError::SignalTypeMismatch(1, 2, 0))
        ));
    }

    #[test]
    fn every_catalog_parameter_reads_back_its_target() {
        // Prepared hosts read every initial parameter back after preparation;
        // a kind without readback cannot start in Studio.
        for spec in crate::node_catalog::WORKSPACE_TYPES.iter() {
            let Some(kind) = NodeKind::from_abi_code(spec.code, spec.a as f32, spec.b as f32) else {
                continue;
            };
            if matches!(kind, NodeKind::Output | NodeKind::InputRaw | NodeKind::InputSidechain | NodeKind::MidiInput) {
                continue;
            }
            let graph = GraphDescription {
                nodes: vec![node(1, NodeKind::InputRaw), node(2, kind.clone()), node(3, NodeKind::Output)],
                connections: if kind.input_count() > 0 && kind.input_signal(0) == SignalKind::Audio && kind.output_port_signal(0) == Some(SignalKind::Audio) {
                    vec![edge(1, 2, 0), edge(2, 3, 0)]
                } else if kind.output_port_signal(0) == Some(SignalKind::Audio) {
                    vec![edge(2, 3, 0)]
                } else {
                    vec![edge(1, 3, 0)]
                },
            };
            let plan = match graph.compile(48_000.0, 64) {
                Ok(plan) => plan,
                Err(error) => panic!("{} failed to compile: {error:?}", spec.id),
            };
            if !plan.nodes.iter().any(|entry| entry.id == 2) {
                continue; // pruned: not on an audible path and not a root
            }
            for parameter in crate::parameter_catalog::workspace_parameters(spec.id) {
                assert!(
                    plan.parameter_target(2, parameter.id).is_some_and(f32::is_finite),
                    "{} parameter {} has no target readback",
                    spec.id,
                    parameter.id
                );
            }
        }
    }

    #[test]
    fn utility_kinds_declare_their_ports() {
        let control = [
            NodeKind::CvMath { operation: 0, constant: 0.0 },
            NodeKind::CvCurve { shape: 0, amount: 1.0 },
            NodeKind::CvSelect { index: 0 },
            NodeKind::CvConvert { mode: 0 },
            NodeKind::Clock { tempo: 120.0, division: 2 },
            NodeKind::Ramp { duration_ms: 100.0, mode: 0 },
            NodeKind::EdgeDetector { threshold: 0.5, hold_ms: 0.0 },
        ];
        for kind in control {
            for port in 0..kind.input_count() {
                assert_eq!(kind.input_signal(port), SignalKind::Control, "{kind:?} in {port}");
                assert!(kind.input_port_name(port).is_some());
            }
            for port in 0..kind.output_port_count() {
                assert_eq!(kind.output_port_signal(port), Some(SignalKind::Control));
                assert!(kind.output_port_name(port).is_some());
            }
        }
        let audio = [
            NodeKind::MidSide { mode: 0, width: 1.0 },
            NodeKind::Comb { max_delay_ms: 50.0, params: comb::DEFAULTS },
            NodeKind::Allpass { max_delay_ms: 10.0, params: allpass::DEFAULTS },
            NodeKind::FrequencyShift { params: frequency_shift::DEFAULTS },
        ];
        for kind in audio {
            assert_eq!(kind.signal_input_count(), 1);
            assert_eq!(kind.input_signal(0), SignalKind::Audio);
            assert_eq!(kind.output_port_signal(0), Some(SignalKind::Audio));
        }
        let select = NodeKind::CvSelect { index: 0 };
        assert_eq!(select.signal_input_count(), 5);
        assert_eq!(select.input_port_name(4).as_deref(), Some("select"));
        let switch = NodeKind::AudioSwitch { select: 0 };
        assert_eq!(switch.input_signal(0), SignalKind::Audio);
        assert_eq!(switch.input_signal(1), SignalKind::Audio);
        assert_eq!(switch.input_signal(2), SignalKind::Control);
        let analysis = NodeKind::SignalAnalysis { params: signal_analysis::DEFAULTS };
        assert_eq!(analysis.input_signal(0), SignalKind::Audio);
        assert_eq!(analysis.output_port_count(), 4);
        assert!((0..4).all(|port| analysis.output_port_signal(port) == Some(SignalKind::Control)));
        assert_eq!(analysis.output_port_name(2), Some("pitch"));
    }

    #[test]
    fn partial_sets_flow_through_a_morph_and_a_temporal_table_into_sine_banks() {
        use crate::partial_nodes::{MORPH_DEFAULTS, TEMPORAL_DEFAULTS};
        use crate::sine_bank::Partial;
        let port = |from, output_port, to, input_port| Connection { from, output_port, to, input_port };
        let single = |frequency: f32| {
            let mut set = PartialSet { fundamental: 220.0, count: 1, ..PartialSet::default() };
            set.partials[0] = Partial { frequency, amplitude: 1.0, phase: 0.0, decay_rate: 0.0 };
            set
        };
        let mut bank_params = sine_bank::DEFAULTS;
        bank_params[0] = 220.0; // play the sets at their reference fundamental
        bank_params[1] = 0.5; // the bank's default amplitude is silent
        let bank = NodeKind::SineBank { params: bank_params };
        assert_eq!(bank.input_port_name(1).as_deref(), Some("partials"));
        assert_eq!(bank.input_signal(1), SignalKind::Partials);
        assert_eq!(NodeKind::PartialMorph { params: MORPH_DEFAULTS }.output_port_signal(0), Some(SignalKind::Partials));
        // A partials output cannot feed an audio input.
        let bad = GraphDescription {
            nodes: vec![node(3, NodeKind::Output), node(10, NodeKind::PartialSet)],
            connections: vec![edge(10, 3, 0)],
        };
        assert!(matches!(bad.compile(8_000.0, 200), Err(GraphError::SignalTypeMismatch(10, 3, 0))));
        // set A -> morph.a, set B -> morph.b, morph -> bank.partials -> output.
        let graph = GraphDescription {
            nodes: vec![
                node(3, NodeKind::Output),
                node(10, NodeKind::PartialSet),
                node(11, NodeKind::PartialSet),
                node(12, NodeKind::PartialMorph { params: MORPH_DEFAULTS }),
                node(13, bank.clone()),
            ],
            connections: vec![port(10, 0, 12, 0), port(11, 0, 12, 1), port(12, 0, 13, 1), edge(13, 3, 0)],
        };
        let mut plan = graph.compile(8_000.0, 200).unwrap();
        assert!(plan.load_partials_target(10, 0, single(220.0)));
        assert!(plan.load_partials_target(11, 0, single(660.0)));
        assert!(!plan.load_partials_target(10, 1, single(220.0)), "a set source has one target");
        let silence = [0.0; 200];
        let crossings = |buffer: &[f32]| buffer.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        let mut out = [vec![0.0; 200], vec![0.0; 200]];
        for _ in 0..8 {
            let [l, r] = &mut out;
            plan.process_with_events([&silence, &silence], [l, r], &[]).unwrap();
        }
        assert!((5..=6).contains(&crossings(&out[0])), "morph at A plays 220 Hz: {}", crossings(&out[0]));
        assert!(plan.set_parameter(12, 0, 1.0), "morph position to B");
        for _ in 0..12 {
            let [l, r] = &mut out;
            plan.process_with_events([&silence, &silence], [l, r], &[]).unwrap();
        }
        assert!((16..=17).contains(&crossings(&out[0])), "morph at B plays 660 Hz: {}", crossings(&out[0]));
        // A temporal table swept by a constant position through cv-math.
        let temporal = GraphDescription {
            nodes: vec![
                node(3, NodeKind::Output),
                node(20, NodeKind::CvMath { operation: 0, constant: 0.0 }),
                node(21, NodeKind::TemporalResynth { params: TEMPORAL_DEFAULTS }),
                node(22, bank),
            ],
            connections: vec![port(20, 0, 21, 0), port(21, 0, 22, 1), edge(22, 3, 0)],
        };
        let mut plan = temporal.compile(8_000.0, 200).unwrap();
        for (index, frequency) in [220.0, 440.0, 880.0].into_iter().enumerate() {
            assert!(plan.load_partials_target(21, index as u32, single(frequency)));
        }
        assert!(plan.set_parameter(21, 0, 0.0), "no smoothing: frames step");
        for _ in 0..8 {
            let [l, r] = &mut out;
            plan.process_with_events([&silence, &silence], [l, r], &[]).unwrap();
        }
        assert!((5..=6).contains(&crossings(&out[0])), "position 0 plays frame 0: {}", crossings(&out[0]));
        assert!(plan.set_parameter(20, 1, 0.5), "cv-math constant moves the position to the middle frame");
        for _ in 0..12 {
            let [l, r] = &mut out;
            plan.process_with_events([&silence, &silence], [l, r], &[]).unwrap();
        }
        assert!((10..=12).contains(&crossings(&out[0])), "position 0.5 plays frame 1: {}", crossings(&out[0]));
    }

    #[test]
    fn keytrack_ratio_and_motion_retrigger_drive_a_sample_region_through_ports() {
        use crate::events::{EventKind, TimedEvent};
        use crate::pitch_nodes::{KEYTRACK_DEFAULTS, MOTION_DEFAULTS};
        // midi -> allocator(1) -> keytrack(sample mode, root 69) -> ratio -> region speed port;
        // midi -> region; region -> output. A 400-frame 8 kHz ramp sample.
        let port = |from, output_port, to, input_port| Connection { from, output_port, to, input_port };
        let region = NodeKind::SampleRegion;
        let speed_port = region.signal_input_count() + region.parameter_port_ids().iter().position(|id| *id == 0).unwrap();
        assert_eq!(region.input_port_name(1).as_deref(), Some("trigger"));
        assert_eq!(region.input_signal(1), SignalKind::Control);
        let keytrack = NodeKind::Keytrack { params: [69.0, 0.0, 1.0] };
        assert_eq!(keytrack.output_port_name(1), Some("ratio"));
        let graph = GraphDescription {
            nodes: vec![
                node(2, NodeKind::MidiInput),
                node(3, NodeKind::Output),
                node(4, NodeKind::VoiceAllocator { voices: 1 }),
                node(5, keytrack),
                node(6, region.clone()),
            ],
            connections: vec![
                edge(2, 4, 0),
                port(4, 2, 5, 0), // pitch-1 -> keytrack.pitch
                port(5, 1, 6, speed_port),
                edge(2, 6, 0),
                edge(6, 3, 0),
            ],
        };
        let mut plan = graph.compile(8_000.0, 100).unwrap();
        // One cycle of a 20 Hz sine over 400 frames: at speed 1 it lasts four blocks.
        let sample: Vec<f32> = (0..400).flat_map(|n| { let v = (n as f32 / 400.0 * std::f32::consts::TAU).sin(); [v, v] }).collect();
        assert!(plan.load_sample_stereo(6, sample.clone(), 8_000.0));
        assert!(plan.set_parameter(6, 2, 1.0), "one-shot");
        let silence = [0.0; 100];
        let on = |note| TimedEvent { node: 2, offset: 0, kind: EventKind::NoteOn { channel: 0, note, velocity: 100 } };
        let off = |note| TimedEvent { node: 2, offset: 0, kind: EventKind::NoteOff { channel: 0, note } };
        let play = |plan: &mut ExecutionPlan, events: &[TimedEvent]| {
            let mut out = [vec![0.0; 100], vec![0.0; 100]];
            let [l, r] = &mut out;
            plan.process_with_events([&silence, &silence], [l, r], events).unwrap();
            out[0].iter().map(|v| v * v).sum::<f32>()
        };
        // A4 is the root: speed 1, the sample is still sounding in its fourth block.
        play(&mut plan, &[on(69)]);
        play(&mut plan, &[]);
        play(&mut plan, &[]);
        assert!(play(&mut plan, &[]) > 1e-3, "speed 1: four blocks long");
        assert!(play(&mut plan, &[]) < 1e-9, "then finished");
        // A5 doubles the speed: the one-shot is over after two blocks.
        play(&mut plan, &[off(69), on(81)]);
        assert!(play(&mut plan, &[]) > 1e-3, "speed 2: second block sounds");
        assert!(play(&mut plan, &[]) < 1e-9, "speed 2: third block silent");
        // Sync motion retriggers the region at the voice frequency through the trigger input.
        let motion = GraphDescription {
            nodes: vec![
                node(3, NodeKind::Output),
                node(7, NodeKind::ControlValue { value: 80.0 }),
                node(8, NodeKind::PitchMotion { params: MOTION_DEFAULTS }),
                node(9, region),
            ],
            connections: vec![port(7, 0, 8, 0), port(8, 3, 9, 1), edge(9, 3, 0)],
        };
        let mut plan = motion.compile(8_000.0, 100).unwrap();
        assert!(plan.load_sample_stereo(9, sample, 8_000.0));
        assert!(plan.set_parameter(9, 2, 1.0), "one-shot");
        assert!(plan.set_parameter(8, 0, 2.0), "sync mode");
        // 80 Hz retriggers every 100 frames: the region never finishes.
        let mut energy = 0.0;
        for _ in 0..20 {
            energy += play(&mut plan, &[]);
        }
        assert!(energy > 1e-2, "retriggered sample keeps sounding: {energy}");
        assert!(plan.set_parameter(8, 0, 0.0), "motion off");
        for _ in 0..6 {
            play(&mut plan, &[]);
        }
        assert!(play(&mut plan, &[]) < 1e-9, "without retriggers the one-shot ends");
        let _ = KEYTRACK_DEFAULTS;
    }

    #[test]
    fn link_clock_gate_pulses_at_the_session_tempo_and_follows_control_events() {
        use crate::events::{EventKind, TimedEvent};
        // link-clock.gate -> modulated-gain cv on a constant -> output.
        let port = |from, output_port, to, input_port| Connection { from, output_port, to, input_port };
        assert_eq!(NodeKind::LinkClock { params: [4.0] }.output_port_name(3), Some("gate"));
        let graph = GraphDescription {
            nodes: vec![
                node(3, NodeKind::Output),
                node(4, NodeKind::LinkClock { params: [4.0] }),
                node(10, NodeKind::Constant { value: 1.0 }),
                node(20, NodeKind::ModulatedGain { base: 0.0, depth: 1.0 }),
            ],
            connections: vec![port(4, 3, 20, 1), edge(10, 20, 0), edge(20, 3, 0)],
        };
        let mut plan = graph.compile(8_000.0, 100).unwrap();
        let silence = [0.0; 100];
        let rising = |plan: &mut ExecutionPlan, blocks: usize| {
            let (mut edges, mut high) = (0, false);
            for _ in 0..blocks {
                let [left, _] = process(plan, &silence, &silence);
                for value in left {
                    if !high && value > 0.5 { high = true; edges += 1; } else if high && value < 0.5 { high = false; }
                }
            }
            edges
        };
        // Default 120 BPM: 10 s of 100-frame blocks at 8 kHz hold 20 beats
        // (plus the gate already high at beat 0).
        let edges = rising(&mut plan, 800);
        assert!((20..=21).contains(&edges), "120 BPM: {edges} beats in 10 s");
        let tempo = TimedEvent { node: 4, offset: 0, kind: EventKind::Control { index: 0, value: 60.0 } };
        let mut out = [vec![0.0; 100], vec![0.0; 100]];
        let [l, r] = &mut out;
        plan.process_with_events([&silence, &silence], [l, r], &[tempo]).unwrap();
        let edges = rising(&mut plan, 800);
        assert!((9..=11).contains(&edges), "60 BPM after a tempo event: {edges} beats in 10 s");
    }

    #[test]
    fn sample_region_playhead_outputs_drive_level_and_gate_downstream() {
        use crate::events::{EventKind, TimedEvent};
        // midi -> region (one-shot); region.position -> osc level port;
        // region.playing -> modulated-gain cv; osc -> gain -> output.
        let osc = NodeKind::Oscillator { frequency: 400.0, amplitude: 1.0, waveform: 0 };
        let level_port = osc.signal_input_count() + osc.parameter_port_ids().iter().position(|id| *id == 2).unwrap();
        let port = |from, output_port, to, input_port| Connection { from, output_port, to, input_port };
        assert_eq!(NodeKind::SampleRegion.output_port_name(1), Some("position"));
        assert_eq!(NodeKind::SampleRegion.output_port_name(2), Some("playing"));
        assert_eq!(NodeKind::SampleRegion.output_port_signal(1), Some(SignalKind::Control));
        assert_eq!(NodeKind::SampleRegion.output_port_signal(0), Some(SignalKind::Audio));
        let graph = GraphDescription {
            nodes: vec![
                node(2, NodeKind::MidiInput),
                node(3, NodeKind::Output),
                node(5, NodeKind::SampleRegion),
                node(10, osc),
                node(20, NodeKind::ModulatedGain { base: 0.0, depth: 1.0 }),
            ],
            connections: vec![
                edge(2, 5, 0),
                port(5, 1, 10, level_port),
                port(5, 2, 20, 1),
                edge(10, 20, 0),
                edge(20, 3, 0),
            ],
        };
        let mut plan = graph.compile(8_000.0, 100).unwrap();
        // A 400-frame silent sample: the playhead is what matters here.
        assert!(plan.load_sample_stereo(5, vec![0.0; 800], 8_000.0));
        assert!(plan.set_parameter(5, 2, 1.0), "one-shot");
        let silence = [0.0; 100];
        let energy = |buffer: &[f32]| buffer.iter().map(|v| v * v).sum::<f32>() / buffer.len() as f32;
        let [before, _] = process(&mut plan, &silence, &silence);
        assert!(energy(&before) < 1e-9, "gate closed before a trigger");
        let on = TimedEvent { node: 2, offset: 0, kind: EventKind::NoteOn { channel: 0, note: 60, velocity: 100 } };
        let mut out = [vec![0.0; 100], vec![0.0; 100]];
        let [l, r] = &mut out;
        plan.process_with_events([&silence, &silence], [l, r], &[on]).unwrap();
        let mut levels = vec![energy(&out[0])];
        for _ in 0..3 {
            let [l, r] = &mut out;
            plan.process_with_events([&silence, &silence], [l, r], &[]).unwrap();
            levels.push(energy(&out[0]));
        }
        // Level follows the playhead from 0 towards 1 across the four blocks.
        assert!(levels.windows(2).all(|w| w[1] > w[0] * 1.2), "rising: {levels:?}");
        assert!(levels[3] > 0.05, "near full level at the end: {levels:?}");
        // The one-shot ends: playing drops and the gate closes again.
        for _ in 0..2 {
            let [l, r] = &mut out;
            plan.process_with_events([&silence, &silence], [l, r], &[]).unwrap();
        }
        assert!(energy(&out[0]) < 1e-9, "gate closed after the one-shot");
    }

    #[test]
    fn voice_lanes_drive_oscillator_pitch_and_envelope_gates_through_parameter_ports() {
        use crate::events::{EventKind, TimedEvent};
        // midi -> allocator(2); lane k: pitch -> osc frequency port, gate -> adsr gate port,
        // osc -> adsr -> mixer -> output; adsr level -> allocator level-k.
        let allocator = NodeKind::VoiceAllocator { voices: 2 };
        let osc = NodeKind::Oscillator { frequency: 100.0, amplitude: 0.5, waveform: 0 };
        let port = |from, output_port, to, input_port| Connection { from, output_port, to, input_port };
        let frequency_port = osc.signal_input_count() + osc.parameter_port_ids().iter().position(|id| *id == 1).unwrap();
        let gate_port = NodeKind::AdsrEnvelope.signal_input_count()
            + NodeKind::AdsrEnvelope.parameter_port_ids().iter().position(|id| *id == 4).unwrap();
        assert_eq!(osc.input_port_name(frequency_port).as_deref(), Some("parameter:1"));
        assert_eq!(allocator.input_port_name(2).as_deref(), Some("level-2"));
        assert_eq!(allocator.output_port_name(6), Some("pitch"));
        let graph = GraphDescription {
            nodes: vec![
                node(2, NodeKind::MidiInput),
                node(3, NodeKind::Output),
                node(4, allocator),
                node(10, osc.clone()),
                node(11, osc.clone()),
                node(20, NodeKind::AdsrEnvelope),
                node(21, NodeKind::AdsrEnvelope),
                node(30, NodeKind::Mixer { inputs: 2, gains: vec![1.0; 2], pans: vec![0.0; 2], master: 1.0 }),
                node(40, NodeKind::CvFeedback),
                node(41, NodeKind::CvFeedback),
            ],
            connections: vec![
                edge(2, 4, 0),
                port(4, 2, 10, frequency_port), // pitch-1
                port(4, 6, 11, frequency_port), // pitch-2
                port(4, 0, 20, gate_port),      // gate-1
                port(4, 4, 21, gate_port),      // gate-2
                edge(10, 20, 0),
                edge(11, 21, 0),
                // Envelope levels feed back one block late through cv-feedback.
                port(20, 1, 40, 0),
                port(21, 1, 41, 0),
                port(40, 0, 4, 1), // level-1
                port(41, 0, 4, 2), // level-2
                port(20, 0, 30, 0),
                port(21, 0, 30, 1),
                edge(30, 3, 0),
            ],
        };
        let mut plan = graph.compile(8_000.0, 200).unwrap();
        // Readback reports the authored value, not the modulated one.
        assert_eq!(plan.parameter_target(10, 1), Some(100.0));
        let silence = [0.0; 200];
        let [quiet, _] = process(&mut plan, &silence, &silence);
        assert!(quiet.iter().all(|v| v.abs() < 1e-6), "gates closed: silent");
        let on = |note| TimedEvent { node: 2, offset: 0, kind: EventKind::NoteOn { channel: 0, note, velocity: 100 } };
        let mut out = [vec![0.0; 200], vec![0.0; 200]];
        let [l, r] = &mut out;
        plan.process_with_events([&silence, &silence], [l, r], &[on(69)]).unwrap();
        for _ in 0..3 {
            let [l, r] = &mut out;
            plan.process_with_events([&silence, &silence], [l, r], &[]).unwrap();
        }
        // Lane 1 holds A4: the oscillator was retuned from 100 Hz to 440 Hz.
        let zero_crossings = out[0].windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        assert!((10..=12).contains(&zero_crossings), "440 Hz over 200 frames at 8 kHz: {zero_crossings}");
        assert_eq!(plan.parameter_target(10, 1), Some(100.0), "authored value survives modulation");
        let energy = |buffer: &[f32]| buffer.iter().map(|v| v * v).sum::<f32>() / buffer.len() as f32;
        let one_voice = energy(&out[0]);
        // A second note lands on lane 2 and sounds alongside the first.
        let [l, r] = &mut out;
        plan.process_with_events([&silence, &silence], [l, r], &[on(57)]).unwrap();
        for _ in 0..3 {
            let [l, r] = &mut out;
            plan.process_with_events([&silence, &silence], [l, r], &[]).unwrap();
        }
        let two_voices = energy(&out[0]);
        assert!(two_voices > one_voice * 1.5, "two voices carry more energy: {one_voice} -> {two_voices}");
        // Without the feedback node the same loop is a cycle.
        let mut direct = graph.clone();
        direct.connections.retain(|c| c.to != 40 && c.from != 40);
        direct.connections.push(port(20, 1, 4, 1));
        assert!(matches!(direct.compile(8_000.0, 200), Err(GraphError::Cycle)));
        // Unplugging the level feedback is a live route change on a patchable plan.
        let mut patchable = graph.compile_patchable(8_000.0, 200).unwrap();
        assert!(patchable.set_route_from(4, 1, None).is_ok());
        assert!(patchable.set_route_from(40, 0, Some((21, 1))).is_ok(), "feedback can take any source");
        assert!(patchable.set_route_from(10, frequency_port, None).is_ok());
        assert!(matches!(
            patchable.set_route_from(10, frequency_port, Some((10, 0))),
            Err(GraphError::SignalTypeMismatch(..))
        ), "audio cannot drive a parameter port");
    }

    #[test]
    fn loop_layer_take_survives_save_and_reload() {
        // Commit a take, copy it out as a host would on save, load it into a
        // fresh plan and hear the same loop play back from the start.
        let port = |from, output_port, to, input_port| Connection { from, output_port, to, input_port };
        let graph = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(2, NodeKind::LoopLayer { capacity_seconds: 2.0 }),
                node(3, NodeKind::Output),
                node(4, NodeKind::ControlValue { value: 0.0 }),
                node(5, NodeKind::ControlValue { value: 0.0 }),
            ],
            connections: vec![edge(1, 2, 0), edge(2, 3, 0), port(4, 0, 2, 1), port(5, 0, 2, 2)],
        };
        let mut plan = graph.compile(1_000.0, 100).unwrap();
        // Ten blocks of a ramp, then commit one bar (2,000 frames at 120 bpm
        // is more than captured; commit 0.5 bar = 1,000 frames).
        for block in 0..10 {
            let signal: Vec<f32> = (0..100).map(|n| ((block * 100 + n) % 250) as f32 / 250.0).collect();
            process(&mut plan, &signal, &signal);
        }
        assert!(plan.set_parameter(4, 0, 0.5));
        let silence = [0.0; 100];
        process(&mut plan, &silence, &silence);
        assert!(plan.set_parameter(4, 0, 0.0));
        process(&mut plan, &silence, &silence);
        let frames = plan.stable_capture_length(2).expect("committed loop is stable");
        assert_eq!(frames, 1_000);
        let revision = plan.capture_revision(2).unwrap();
        let mut saved = vec![0.0; frames * 2];
        assert_eq!(plan.copy_capture_interleaved(2, 0, &mut saved), frames);
        assert_eq!(plan.capture_revision(2), Some(revision));
        assert!(saved.iter().any(|v| v.abs() > 0.1), "saved take carries audio");

        let mut reopened = graph.compile(1_000.0, 100).unwrap();
        assert!(reopened.load_sample_stereo(2, saved.clone(), 1_000.0));
        assert_eq!(reopened.stable_capture_length(2), Some(frames));
        assert_eq!(reopened.node_meter(2, 2), Some(0.0), "reopened transport is stopped");
        assert!(reopened.set_parameter(5, 0, 1.0)); // play gate
        let [left, _] = process(&mut reopened, &silence, &silence);
        let expected: Vec<f32> = saved.iter().step_by(2).take(100).copied().collect();
        // The first block of playback is the start of the saved take.
        for (frame, (got, want)) in left.iter().zip(&expected).enumerate().skip(1) {
            assert!((got - want).abs() < 1e-4, "frame {frame}: {got} vs {want}");
        }
        // A resampled load lands within capacity and keeps its duration.
        let mut other_rate = graph.compile(2_000.0, 100).unwrap();
        assert!(other_rate.load_sample_stereo(2, saved, 1_000.0));
        assert_eq!(other_rate.stable_capture_length(2), Some(2_000));
    }

    #[test]
    fn signal_analysis_runs_with_nothing_downstream() {
        let graph = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(3, NodeKind::Output),
                node(4, NodeKind::SignalAnalysis { params: signal_analysis::DEFAULTS }),
            ],
            connections: vec![edge(1, 4, 0), edge(1, 3, 0)],
        };
        let mut plan = graph.compile(48_000.0, 480).unwrap();
        for block in 0..100 {
            let signal: Vec<f32> = (0..480)
                .map(|n| {
                    let t = (block * 480 + n) as f64 / 48_000.0;
                    0.5 * (std::f64::consts::TAU * 440.0 * t).sin() as f32
                })
                .collect();
            process(&mut plan, &signal, &signal);
        }
        let rms = plan.node_meter(4, 0).unwrap();
        let pitch = plan.node_meter(4, 2).unwrap();
        assert!((rms - 0.5 / 2f32.sqrt()).abs() < 0.02, "rms {rms}");
        assert!((pitch - 440.0).abs() < 2.0, "pitch {pitch}");
    }

    #[test]
    fn clock_edge_and_ramp_compose_into_a_tempo_synced_sweep() {
        // clock tick -> edge-detector rise -> ramp trigger; the ramp restarts
        // every quarter note. 1 kHz, 120 bpm: 500-frame cycles, 200 ms ramp.
        let port = |from, output_port, to, input_port| Connection {
            from,
            output_port,
            to,
            input_port,
        };
        let graph = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(3, NodeKind::Output),
                node(4, NodeKind::Clock { tempo: 120.0, division: 2 }),
                node(5, NodeKind::EdgeDetector { threshold: 0.5, hold_ms: 0.0 }),
                node(6, NodeKind::Ramp { duration_ms: 200.0, mode: 0 }),
                node(7, NodeKind::MidSide { mode: 0, width: 1.0 }),
                node(8, NodeKind::ModulatedGain { base: 0.0, depth: 1.0 }),
            ],
            connections: vec![
                port(4, 1, 5, 0),
                port(5, 0, 6, 0),
                port(6, 0, 8, 1),
                edge(1, 8, 0),
                edge(8, 7, 0),
                edge(7, 3, 0),
            ],
        };
        let mut plan = graph.compile(1_000.0, 100).unwrap();
        let signal = [0.5; 100];
        let mut ramps = Vec::new();
        for _ in 0..12 {
            process(&mut plan, &signal, &signal);
            ramps.push(plan.node_meter(6, 0).unwrap());
        }
        // Blocks 0..2 climb to 1 and hold; block 5 restarts after the second tick.
        assert!(ramps[0] > 0.0 && ramps[0] < 1.0, "{ramps:?}");
        assert_eq!(ramps[2], 1.0, "{ramps:?}");
        assert_eq!(ramps[4], 1.0, "{ramps:?}");
        assert!(ramps[5] < 1.0 && ramps[5] > 0.0, "{ramps:?}");
        assert_eq!(ramps[7], 1.0, "{ramps:?}");
        // The ramp drives the gain and the mid/side encoder sits on the audio
        // path: with the ramp held at 1, equal channels give a mid of 0.5·√2
        // and no side.
        let [left, right] = process(&mut plan, &signal, &signal);
        assert!((left[50] - 0.5 * std::f32::consts::SQRT_2).abs() < 1e-3, "{}", left[50]);
        assert!(right[50].abs() < 1e-5);
    }
