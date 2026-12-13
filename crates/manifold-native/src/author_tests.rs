
    use super::*;
    use crate::AudioBlock;
    use manifold_core::graph::GraphError;

    #[test]
    fn named_legacy_instances_survive_native_state_and_author_reopen() {
        let source =
            include_bytes!("../../../projects/graph-workspace/authored-dsp-live-scripting.json");
        let mut graph = GraphWorkspace::from_project_json(source).unwrap();
        assert_eq!(graph.find_instance("/dsp/live/nodes/width"), Some(5));
        assert_eq!(
            graph.register_instance("/dsp/live/nodes/alias", 5),
            Err(AuthorError::InvalidInstance)
        );
        let bytes = graph.to_project_json().unwrap();
        let native = NativeProject::parse(&bytes).unwrap();
        assert_eq!(native.instance("/dsp/live/nodes/width").unwrap().node, 5);
        let mut prepared = native.prepare_with_state(48_000.0, 128).unwrap();
        let saved = prepared.save_state().unwrap();
        let mut reopened = GraphWorkspace::from_project_json(&saved).unwrap();
        assert_eq!(
            reopened.find_instance("/dsp/live/nodes/input_trim"),
            Some(4)
        );
        assert_eq!(reopened.find_instance("/dsp/live/nodes/width"), Some(5));
        let mut bad: Value = serde_json::from_slice(&saved).unwrap();
        bad["instances"][1]["nodeId"] = json!(99);
        assert!(NativeProject::parse(&serde_json::to_vec(&bad).unwrap()).is_err());
        reopened.remove(5).unwrap();
        assert_eq!(reopened.find_instance("/dsp/live/nodes/width"), None);
        assert_eq!(
            reopened.find_instance("/dsp/live/nodes/input_trim"),
            Some(4)
        );
    }

    #[test]
    fn native_live_session_switches_an_authored_output_and_commits_only_on_acceptance() {
        let mut graph = GraphWorkspace::new();
        graph.add(4, "oscillator").unwrap();
        graph.add(5, "lfo").unwrap();
        graph.add(6, "modulated-gain").unwrap();
        graph.connect(4, "out", 6, "audio").unwrap();
        graph.connect(5, "inv", 6, "cv").unwrap();
        graph.connect(6, "out", 3, "in").unwrap();
        let bytes = graph.to_project_json().unwrap();
        let mut changed = NativeProject::parse(&bytes)
            .unwrap()
            .prepare_patchable(48_000., 128)
            .unwrap();
        let mut reference = NativeProject::parse(&bytes)
            .unwrap()
            .prepare_patchable(48_000., 128)
            .unwrap();
        let mut fixed = NativeProject::parse(&bytes)
            .unwrap()
            .prepare(48_000., 128)
            .unwrap();
        let mut session = LiveGraphSession::new(graph).unwrap();
        let before = session.to_project().unwrap();
        let render = |processor: &mut NativeProcessor| {
            let mut left = [0.; 128];
            let mut right = [0.; 128];
            processor
                .process(AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                })
                .unwrap();
            assert_eq!(left, right);
            left
        };
        assert_eq!(render(&mut changed), render(&mut reference));
        assert!(matches!(
            session.route(&mut fixed, 6, "cv", Some((5, "uni"))),
            Err(AuthorError::Host(NativeError::Graph(
                GraphError::RouteChangeUnavailable
            )))
        ));
        assert_eq!(session.to_project().unwrap(), before);
        assert_eq!(session.revision(), 0);
        let after = session
            .route(&mut changed, 6, "cv", Some((5, "uni")))
            .unwrap();
        assert_eq!(
            after["signal"]["connections"]
                .as_array()
                .unwrap()
                .iter()
                .find(|edge| edge["from"] == 5)
                .unwrap()["outputPort"],
            2
        );
        assert_eq!(session.revision(), 1);
        let changed_audio = render(&mut changed);
        let reference_audio = render(&mut reference);
        assert!(
            changed_audio
                .iter()
                .zip(reference_audio)
                .any(|(left, right)| (left - right).abs() > 0.001)
        );
        assert_eq!(
            session.route(&mut changed, 6, "cv", Some((4, "out"))),
            Err(AuthorError::SignalMismatch)
        );
        assert_eq!(session.to_project().unwrap(), after);
        assert_eq!(session.revision(), 1);
    }

    #[test]
    fn rust_route_control_commits_selection_with_the_accepted_audio_edge() {
        let mut graph = GraphWorkspace::new();
        graph.add(4, "oscillator").unwrap();
        graph.add(5, "gain").unwrap();
        graph.set_parameter(5, 0, 0.3).unwrap();
        graph.connect(4, "out", 5, "audio").unwrap();
        graph.connect(5, "out", 3, "in").unwrap();
        graph
            .register_control("/rack/selected", 0.0, 1.0, 0.0, true)
            .unwrap();
        let bytes = graph.to_project_json().unwrap();
        let mut active = NativeProject::parse(&bytes)
            .unwrap()
            .prepare_patchable(48_000.0, 128)
            .unwrap();
        let mut reference = NativeProject::parse(&bytes)
            .unwrap()
            .prepare_patchable(48_000.0, 128)
            .unwrap();
        let mut fixed = NativeProject::parse(&bytes)
            .unwrap()
            .prepare(48_000.0, 128)
            .unwrap();
        let mut session = LiveGraphSession::new(graph).unwrap();
        let original = session.to_project().unwrap();
        assert_eq!(
            session.route_control(
                &mut active,
                "/rack/selected",
                0.5,
                3,
                "in",
                Some((4, "out"))
            ),
            Err(AuthorError::InvalidControl)
        );
        assert!(matches!(
            session.route_control(&mut fixed, "/rack/selected", 1.0, 3, "in", Some((4, "out"))),
            Err(AuthorError::Host(NativeError::Graph(
                GraphError::RouteChangeUnavailable
            )))
        ));
        assert_eq!(session.to_project().unwrap(), original);
        let selected = session
            .route_control(
                &mut active,
                "/rack/selected",
                1.0,
                3,
                "in",
                Some((4, "out")),
            )
            .unwrap();
        assert_eq!(selected["controls"][0]["value"], 1);
        assert_eq!(selected["signal"]["connections"][0]["from"], 4);
        assert_eq!(session.revision(), 1);
        let render = |processor: &mut NativeProcessor| {
            let mut left = [0.0_f32; 128];
            let mut right = [0.0_f32; 128];
            processor
                .process(AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                })
                .unwrap();
            left
        };
        for _ in 0..12 {
            render(&mut active);
            render(&mut reference);
        }
        let changed = render(&mut active);
        let unchanged = render(&mut reference);
        assert!(
            changed
                .iter()
                .zip(unchanged)
                .any(|(a, b)| (a - b).abs() > 0.05)
        );
    }

    #[test]
    fn rust_and_js_author_the_rack_filter_fx_eq_blend_selection_through_public_primitives() {
        let mut graph = GraphWorkspace::new();
        graph.set_input_source(InputSource::External);
        graph.add(4, "oscillator").unwrap();
        graph.add(5, "svf").unwrap();
        graph.add(6, "eq8").unwrap();
        graph.add(7, "effect-slot-legacy").unwrap();
        graph.add(8, "gain").unwrap();
        graph.add(9, "noise").unwrap();
        graph.add(10, "gain").unwrap();
        graph.add(11, "pulse-oscillator").unwrap();
        graph.add(12, "oscillator").unwrap();
        graph.add(13, "gain").unwrap();
        graph.add(14, "noise").unwrap();
        graph.add(15, "gain").unwrap();
        graph.add(16, "pulse-oscillator").unwrap();
        graph.add(17, "crossfader").unwrap();
        graph.add(18, "gain").unwrap();
        graph.add(19, "ring-modulator").unwrap();
        graph.add(20, "ring-modulator").unwrap();
        graph.add(21, "crossfader").unwrap();
        for (id, kind) in [
            (22, "audio-fm"),
            (23, "audio-fm"),
            (24, "crossfader"),
            (25, "audio-sync"),
            (26, "audio-sync"),
            (27, "crossfader"),
        ] {
            graph.add(id, kind).unwrap();
        }
        for (path, node) in [
            ("/rack_host/input_a/nodes/oscillator", 4),
            ("/rack_host/input_a/nodes/bus", 8),
            ("/rack_host/input_a/nodes/noise", 9),
            ("/rack_host/input_a/nodes/external", 10),
            ("/rack_host/input_a/nodes/pulse", 11),
            ("/rack_host/input_b/nodes/oscillator", 12),
            ("/rack_host/input_b/nodes/bus", 13),
            ("/rack_host/input_b/nodes/noise", 14),
            ("/rack_host/input_b/nodes/external", 15),
            ("/rack_host/input_b/nodes/pulse", 16),
            ("/rack_host/modules/blend_simple/nodes/crossfader", 17),
            ("/rack_host/modules/blend_simple/nodes/output", 18),
            ("/rack_host/modules/blend_simple/nodes/ring_a_to_b", 19),
            ("/rack_host/modules/blend_simple/nodes/ring_b_to_a", 20),
            ("/rack_host/modules/blend_simple/nodes/ring_crossfader", 21),
            ("/rack_host/modules/blend_simple/nodes/fm_a_to_b", 22),
            ("/rack_host/modules/blend_simple/nodes/fm_b_to_a", 23),
            ("/rack_host/modules/blend_simple/nodes/fm_crossfader", 24),
            ("/rack_host/modules/blend_simple/nodes/sync_a_to_b", 25),
            ("/rack_host/modules/blend_simple/nodes/sync_b_to_a", 26),
            ("/rack_host/modules/blend_simple/nodes/sync_crossfader", 27),
            ("/rack_host/modules/filter/nodes/processor", 5),
            ("/rack_host/modules/fx/nodes/processor", 7),
            ("/rack_host/modules/eq/nodes/processor", 6),
        ] {
            graph.register_instance(path, node).unwrap();
        }
        graph.set_parameter(4, 0, 0.0).unwrap();
        graph.set_parameter(4, 1, 261.6255653005986).unwrap();
        graph.set_parameter(4, 2, 1.0).unwrap();
        graph.set_parameter(8, 0, 0.65).unwrap();
        graph.set_parameter(9, 0, 1.0).unwrap();
        graph.set_parameter(9, 1, 0.1).unwrap();
        graph.set_parameter(10, 0, 1.0).unwrap();
        graph.set_parameter(11, 1, 261.6255653005986).unwrap();
        graph.set_parameter(11, 2, 1.0).unwrap();
        graph.set_parameter(11, 4, 0.25).unwrap();
        graph.set_parameter(12, 0, 1.0).unwrap();
        graph
            .set_parameter(12, 1, 440.0 * 2.0_f64.powf((67.0 - 69.0) / 12.0))
            .unwrap();
        graph.set_parameter(12, 2, 1.0).unwrap();
        graph.set_parameter(13, 0, 0.5).unwrap();
        graph.set_parameter(14, 0, 1.0).unwrap();
        graph.set_parameter(14, 1, 0.1).unwrap();
        graph.set_parameter(15, 0, 1.0).unwrap();
        graph
            .set_parameter(16, 1, 440.0 * 2.0_f64.powf((67.0 - 69.0) / 12.0))
            .unwrap();
        graph.set_parameter(16, 2, 1.0).unwrap();
        graph.set_parameter(16, 4, 0.25).unwrap();
        graph.set_parameter(17, 0, 0.0).unwrap();
        graph.set_parameter(17, 1, 1.0).unwrap();
        graph.set_parameter(17, 2, 1.0).unwrap();
        graph.set_parameter(18, 0, 1.0).unwrap();
        for ring in [19, 20] {
            for (id, value) in [(0, 120.0), (1, 0.5), (2, 1.0), (3, 0.0), (4, 1.0)] {
                graph.set_parameter(ring, id, value).unwrap();
            }
        }
        graph.set_parameter(21, 0, 0.0).unwrap();
        graph.set_parameter(21, 1, 1.0).unwrap();
        graph.set_parameter(21, 2, 1.0).unwrap();
        for node in [22, 23, 25, 26] {
            graph.set_parameter(node, 0, 0.5).unwrap();
            graph.set_parameter(node, 1, 1.0).unwrap();
        }
        for node in [24, 27] {
            graph.set_parameter(node, 0, 0.0).unwrap();
            graph.set_parameter(node, 1, 1.0).unwrap();
            graph.set_parameter(node, 2, 1.0).unwrap();
        }
        graph.set_parameter(6, 4, 0.8).unwrap();
        graph.set_parameter(6, 39, 0.8).unwrap();
        for (index, value) in [0.5, 0.5, 0.2, 0.6, 0.4].into_iter().enumerate() {
            graph.set_parameter(7, index as u32 + 2, value).unwrap();
        }
        graph.connect(1, "out", 10, "audio").unwrap();
        graph.connect(1, "out", 15, "audio").unwrap();
        graph.connect(4, "out", 8, "audio").unwrap();
        graph.connect(12, "out", 13, "audio").unwrap();
        graph.connect(8, "out", 5, "audio").unwrap();
        graph.connect(8, "out", 7, "audio").unwrap();
        graph.connect(8, "out", 6, "audio").unwrap();
        graph.connect(8, "out", 17, "a").unwrap();
        graph.connect(13, "out", 17, "b").unwrap();
        graph.connect(8, "out", 19, "carrier").unwrap();
        graph.connect(13, "out", 19, "modulator").unwrap();
        graph.connect(13, "out", 20, "carrier").unwrap();
        graph.connect(8, "out", 20, "modulator").unwrap();
        graph.connect(19, "out", 21, "a").unwrap();
        graph.connect(20, "out", 21, "b").unwrap();
        for (forward, backward, crossfade) in [(22, 23, 24), (25, 26, 27)] {
            graph.connect(8, "out", forward, "carrier").unwrap();
            graph.connect(13, "out", forward, "modulator").unwrap();
            graph.connect(13, "out", backward, "carrier").unwrap();
            graph.connect(8, "out", backward, "modulator").unwrap();
            graph.connect(forward, "out", crossfade, "a").unwrap();
            graph.connect(backward, "out", crossfade, "b").unwrap();
        }
        graph.connect(17, "out", 18, "audio").unwrap();
        graph.connect(5, "out", 3, "in").unwrap();
        graph
            .register_control("/rack_host/module/index", 1.0, 19.0, 4.0, true)
            .unwrap();
        graph
            .register_control("/rack_host/input_a/mode", 1.0, 7.0, 3.0, true)
            .unwrap();
        graph
            .register_control("/rack_host/input_a/pitch", 24.0, 84.0, 60.0, true)
            .unwrap();
        graph
            .register_control("/rack_host/input_b/mode", 1.0, 7.0, 4.0, true)
            .unwrap();
        graph
            .register_control("/rack_host/input_b/pitch", 24.0, 84.0, 67.0, true)
            .unwrap();
        graph
            .register_control("/midi/synth/rack/blend_simple/1/mode", 0.0, 3.0, 0.0, true)
            .unwrap();
        graph
            .register_control(
                "/midi/synth/rack/blend_simple/1/blendAmount",
                0.0,
                1.0,
                0.5,
                false,
            )
            .unwrap();
        graph
            .register_control(
                "/midi/synth/rack/blend_simple/1/blendModAmount",
                0.0,
                1.0,
                0.5,
                false,
            )
            .unwrap();
        for (path, node, id, min, max, default, slot) in [
            ("/midi/synth/rack/filter/1/type", 5, 0, 0.0, 3.0, 0.0, 0),
            (
                "/midi/synth/rack/filter/1/cutoff",
                5,
                1,
                20.0,
                20_000.0,
                3200.0,
                1,
            ),
            (
                "/midi/synth/rack/filter/1/resonance",
                5,
                2,
                0.1,
                1.0,
                0.75,
                2,
            ),
            ("/midi/synth/rack/eq/1/output", 6, 40, -24.0, 24.0, 0.0, 3),
            ("/midi/synth/rack/eq/1/mix", 6, 41, 0.0, 1.0, 1.0, 4),
            ("/midi/synth/rack/fx/1/type", 7, 0, 0.0, 20.0, 0.0, 5),
            ("/midi/synth/rack/fx/1/mix", 7, 1, 0.0, 1.0, 0.0, 6),
            ("/rack_host/input_a/level", 8, 0, 0.0, 1.0, 0.65, 12),
            ("/rack_host/input_b/level", 13, 0, 0.0, 1.0, 0.5, 13),
            (
                "/midi/synth/rack/blend_simple/1/output",
                18,
                0,
                0.0,
                1.0,
                1.0,
                14,
            ),
        ] {
            graph
                .register_parameter(path, node, id, min, max, default)
                .unwrap();
            graph.bind_host_slot(slot, node, id).unwrap();
        }
        for (index, default) in [0.5, 0.5, 0.2, 0.6, 0.4].into_iter().enumerate() {
            graph
                .register_parameter(
                    &format!("/midi/synth/rack/fx/1/p/{index}"),
                    7,
                    index as u32 + 2,
                    0.0,
                    1.0,
                    default,
                )
                .unwrap();
            graph
                .bind_host_slot(index as u32 + 7, 7, index as u32 + 2)
                .unwrap();
        }
        let filter_fixture: Value = serde_json::from_slice(include_bytes!(
            "../../../projects/graph-workspace/authored-rack-filter.json"
        ))
        .unwrap();
        let eq_fixture: Value = serde_json::from_slice(include_bytes!(
            "../../../projects/graph-workspace/authored-rack-eq.json"
        ))
        .unwrap();
        let fx_fixture: Value = serde_json::from_slice(include_bytes!(
            "../../../projects/graph-workspace/authored-rack-fx.json"
        ))
        .unwrap();
        assert_eq!(graph.to_project().unwrap(), filter_fixture);
        let mut processor = NativeProject::parse(&graph.to_project_json().unwrap())
            .unwrap()
            .prepare_patchable(48_000.0, 128)
            .unwrap();
        let mut session = LiveGraphSession::new(graph).unwrap();
        let render = |processor: &mut NativeProcessor| {
            let mut left = [0.0_f32; 128];
            let mut right = [0.0_f32; 128];
            processor
                .process(AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                })
                .unwrap();
            left
        };
        let filtered = render(&mut processor);
        let selected_fx = session
            .route_control(
                &mut processor,
                "/rack_host/module/index",
                5.0,
                3,
                "in",
                Some((7, "out")),
            )
            .unwrap();
        assert_eq!(selected_fx, fx_fixture);
        let _effect_dry = render(&mut processor);
        let selected = session
            .route_control(
                &mut processor,
                "/rack_host/module/index",
                6.0,
                3,
                "in",
                Some((6, "out")),
            )
            .unwrap();
        assert_eq!(selected, eq_fixture);
        let equalized = render(&mut processor);
        let blend_fixture: Value = serde_json::from_slice(include_bytes!(
            "../../../projects/graph-workspace/authored-rack-blend.json"
        ))
        .unwrap();
        let selected_blend = session
            .route_control(
                &mut processor,
                "/rack_host/module/index",
                3.0,
                3,
                "in",
                Some((18, "out")),
            )
            .unwrap();
        assert_eq!(selected_blend, blend_fixture);
        let blended = render(&mut processor);
        assert!(
            blended
                .iter()
                .zip(equalized.iter())
                .any(|(a, b)| (a - b).abs() > 0.01)
        );
        let ring_fixture: Value = serde_json::from_slice(include_bytes!(
            "../../../projects/graph-workspace/authored-rack-blend-ring.json"
        ))
        .unwrap();
        let mut ring_processor = NativeProject::parse(&serde_json::to_vec(&blend_fixture).unwrap())
            .unwrap()
            .prepare_patchable(48_000.0, 128)
            .unwrap();
        let mut ring_session =
            LiveGraphSession::new(GraphWorkspace::from_project(&blend_fixture).unwrap()).unwrap();
        assert_eq!(
            ring_session
                .route_control(
                    &mut ring_processor,
                    "/midi/synth/rack/blend_simple/1/mode",
                    1.0,
                    18,
                    "audio",
                    Some((21, "out"))
                )
                .unwrap(),
            ring_fixture
        );
        let ring_audio = render(&mut ring_processor);
        let mut crossfade_processor =
            NativeProject::parse(&serde_json::to_vec(&blend_fixture).unwrap())
                .unwrap()
                .prepare_patchable(48_000.0, 128)
                .unwrap();
        let crossfade_audio = render(&mut crossfade_processor);
        assert!(
            ring_audio
                .iter()
                .zip(crossfade_audio.iter())
                .any(|(a, b)| (a - b).abs() > 0.01)
        );
        for (mode, branch, fixture) in [
            (
                2.0,
                24,
                include_bytes!("../../../projects/graph-workspace/authored-rack-blend-fm.json")
                    .as_slice(),
            ),
            (
                3.0,
                27,
                include_bytes!("../../../projects/graph-workspace/authored-rack-blend-sync.json")
                    .as_slice(),
            ),
        ] {
            let fixture: Value = serde_json::from_slice(fixture).unwrap();
            let mut mode_processor =
                NativeProject::parse(&serde_json::to_vec(&blend_fixture).unwrap())
                    .unwrap()
                    .prepare_patchable(48_000.0, 128)
                    .unwrap();
            let mut mode_session =
                LiveGraphSession::new(GraphWorkspace::from_project(&blend_fixture).unwrap())
                    .unwrap();
            assert_eq!(
                mode_session
                    .route_control(
                        &mut mode_processor,
                        "/midi/synth/rack/blend_simple/1/mode",
                        mode,
                        18,
                        "audio",
                        Some((branch, "out"))
                    )
                    .unwrap(),
                fixture
            );
            let audio = render(&mut mode_processor);
            assert!(audio.iter().all(|sample| sample.is_finite()));
            assert!(
                audio
                    .iter()
                    .zip(crossfade_audio.iter())
                    .any(|(a, b)| (a - b).abs() > 0.01)
            );
        }
        assert!(
            filtered
                .iter()
                .zip(equalized)
                .any(|(a, b)| (a - b).abs() > 0.01)
        );
        assert_eq!(
            session.parameter_control(
                &mut processor,
                "/rack_host/input_a/pitch",
                60.5,
                4,
                1,
                270.0,
            ),
            Err(AuthorError::InvalidControl)
        );
        assert_eq!(session.to_project().unwrap(), blend_fixture);
        let pitched = session
            .parameter_control(
                &mut processor,
                "/rack_host/input_a/pitch",
                69.0,
                4,
                1,
                440.0,
            )
            .unwrap();
        assert_eq!(
            pitched["controls"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["path"] == "/rack_host/input_a/pitch")
                .unwrap()["value"],
            69
        );
        assert_eq!(
            pitched["signal"]["initialParameters"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["nodeId"] == 4 && entry["id"] == 1)
                .unwrap()["value"],
            440.0
        );
        let reopened = GraphWorkspace::from_project(&selected).unwrap();
        assert_eq!(
            reopened.find_instance("/rack_host/modules/eq/nodes/processor"),
            Some(6)
        );
        let noise_fixture: Value = serde_json::from_slice(include_bytes!(
            "../../../projects/graph-workspace/authored-rack-noise.json"
        ))
        .unwrap();
        let external_fixture: Value = serde_json::from_slice(include_bytes!(
            "../../../projects/graph-workspace/authored-rack-external.json"
        ))
        .unwrap();
        let pulse_fixture: Value = serde_json::from_slice(include_bytes!(
            "../../../projects/graph-workspace/authored-rack-pulse.json"
        ))
        .unwrap();
        let mut source_processor = NativeProject::parse(&serde_json::to_vec(&eq_fixture).unwrap())
            .unwrap()
            .prepare_patchable(48_000.0, 128)
            .unwrap();
        let mut source_session =
            LiveGraphSession::new(GraphWorkspace::from_project(&eq_fixture).unwrap()).unwrap();
        assert_eq!(
            source_session
                .route_control(
                    &mut source_processor,
                    "/rack_host/input_a/mode",
                    7.0,
                    8,
                    "audio",
                    Some((9, "out")),
                )
                .unwrap(),
            noise_fixture
        );
        assert!(
            render(&mut source_processor)
                .iter()
                .any(|sample| sample.abs() > 0.01)
        );
        let mut blend_processor =
            NativeProject::parse(&serde_json::to_vec(&blend_fixture).unwrap())
                .unwrap()
                .prepare_patchable(48_000.0, 128)
                .unwrap();
        let mut blend_session =
            LiveGraphSession::new(GraphWorkspace::from_project(&blend_fixture).unwrap()).unwrap();
        for (mode, branch) in [
            (7.0, Some(14)),
            (1.0, Some(15)),
            (6.0, Some(16)),
            (2.0, None),
            (4.0, Some(12)),
        ] {
            let saved = blend_session
                .route_control(
                    &mut blend_processor,
                    "/rack_host/input_b/mode",
                    mode,
                    13,
                    "audio",
                    branch.map(|node| (node, "out")),
                )
                .unwrap();
            assert_eq!(
                saved["controls"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|entry| entry["path"] == "/rack_host/input_b/mode")
                    .unwrap()["value"],
                mode
            );
            assert_eq!(
                saved["signal"]["connections"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|edge| edge["to"] == 13)
                    .map(|edge| edge["from"].as_u64().unwrap()),
                branch.map(u64::from)
            );
            let audio = render(&mut blend_processor);
            assert!(audio.iter().all(|sample| sample.is_finite()));
        }
        assert_eq!(
            source_session
                .route_control(
                    &mut source_processor,
                    "/rack_host/input_a/mode",
                    1.0,
                    8,
                    "audio",
                    Some((10, "out")),
                )
                .unwrap(),
            external_fixture
        );
        assert_eq!(
            source_session
                .route_control(
                    &mut source_processor,
                    "/rack_host/input_a/mode",
                    6.0,
                    8,
                    "audio",
                    Some((11, "out")),
                )
                .unwrap(),
            pulse_fixture
        );
        assert!(
            render(&mut source_processor)
                .iter()
                .any(|sample| sample.abs() > 0.01)
        );
    }

    #[test]
    fn rust_and_javascript_authoring_export_the_same_graph_and_audio() {
        let mut graph = GraphWorkspace::new();
        graph.add(4, "oscillator").unwrap();
        graph.add(5, "lfo").unwrap();
        graph.add(6, "modulated-gain").unwrap();
        graph.connect(4, "out", 6, "audio").unwrap();
        graph.connect(5, "inv", 6, "cv").unwrap();
        graph.connect(6, "out", 3, "in").unwrap();
        let js: Value = serde_json::from_slice(include_bytes!(
            "../../../projects/graph-workspace/authored-inverted-lfo.json"
        ))
        .unwrap();
        assert_eq!(graph.to_project().unwrap(), js);
        let bytes = graph.to_project_json().unwrap();
        let mut processor = NativeProject::parse(&bytes)
            .unwrap()
            .prepare(48_000., 128)
            .unwrap();
        let mut left = [0.; 128];
        let mut right = [0.; 128];
        processor
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        assert!(left.iter().any(|sample| sample.abs() > 0.001));
        assert_eq!(left, right);
    }

    #[test]
    fn rust_and_javascript_author_the_same_cv_utility_chain() {
        let mut graph = GraphWorkspace::new();
        for (id, kind) in [
            (4, "oscillator"),
            (5, "lfo"),
            (6, "attenuverter-bias"),
            (7, "slew-control"),
            (8, "sample-hold"),
            (9, "cv-mix"),
            (10, "modulated-gain"),
        ] {
            graph.add(id, kind).unwrap();
        }
        for (node, id, value) in [
            (5, 1, 5.0),
            (6, 0, -0.8),
            (6, 1, 0.2),
            (7, 0, 24.0),
            (7, 1, 80.0),
            (9, 1, 0.3),
        ] {
            graph.set_parameter(node, id, value).unwrap();
        }
        for (from, output, to, input) in [
            (5, "out", 6, "cv"),
            (6, "out", 7, "cv"),
            (7, "out", 8, "cv"),
            (5, "uni", 8, "trigger"),
            (8, "out", 9, "in-1"),
            (5, "inv", 9, "in-2"),
            (9, "out", 10, "cv"),
            (4, "out", 10, "audio"),
            (10, "out", 3, "in"),
        ] {
            graph.connect(from, output, to, input).unwrap();
        }
        let js: Value = serde_json::from_slice(include_bytes!(
            "../../../projects/graph-workspace/authored-cv-utilities.json"
        ))
        .unwrap();
        assert_eq!(graph.to_project().unwrap(), js);
    }

    #[test]
    fn rust_and_javascript_author_the_same_cv_decision_chain() {
        let mut graph = GraphWorkspace::new();
        for (id, kind) in [
            (4, "oscillator"),
            (5, "lfo"),
            (6, "cv-compare"),
            (7, "cv-range"),
            (8, "cv-mix"),
            (9, "modulated-gain"),
        ] {
            graph.add(id, kind).unwrap();
        }
        for (node, id, value) in [
            (5, 1, 20.0),
            (6, 0, 2.0),
            (6, 1, 0.2),
            (7, 0, 0.1),
            (7, 1, 0.8),
            (7, 2, 1.0),
            (8, 0, 0.5),
            (8, 1, 0.5),
        ] {
            graph.set_parameter(node, id, value).unwrap();
        }
        for (from, output, to, input) in [
            (5, "out", 6, "cv"),
            (6, "gate", 7, "cv"),
            (7, "out", 8, "in-1"),
            (6, "trig", 8, "in-2"),
            (8, "out", 9, "cv"),
            (4, "out", 9, "audio"),
            (9, "out", 3, "in"),
        ] {
            graph.connect(from, output, to, input).unwrap();
        }
        let js: Value = serde_json::from_slice(include_bytes!(
            "../../../projects/graph-workspace/authored-cv-decisions.json"
        ))
        .unwrap();
        assert_eq!(graph.to_project().unwrap(), js);
    }

    #[test]
    fn rust_and_javascript_author_the_legacy_live_script_graph() {
        let mut graph = GraphWorkspace::new();
        graph.set_input_source(InputSource::External);
        graph.add(4, "gain").unwrap();
        graph.add(5, "stereo-widener").unwrap();
        graph
            .register_instance("/dsp/live/nodes/input_trim", 4)
            .unwrap();
        graph.register_instance("/dsp/live/nodes/width", 5).unwrap();
        graph.set_parameter(4, 0, 1.0).unwrap();
        graph.set_parameter(5, 0, 0.25).unwrap();
        graph
            .register_parameter("/dsp/live/input_gain", 4, 0, 0.0, 2.0, 1.0)
            .unwrap();
        graph
            .register_parameter("/dsp/live/width", 5, 0, 0.0, 1.0, 0.25)
            .unwrap();
        graph.bind_host_slot(0, 4, 0).unwrap();
        graph.bind_host_slot(1, 5, 0).unwrap();
        graph.connect(1, "out", 4, "audio").unwrap();
        graph.connect(4, "out", 5, "audio").unwrap();
        graph.connect(5, "out", 3, "in").unwrap();
        let js: Value = serde_json::from_slice(include_bytes!(
            "../../../projects/graph-workspace/authored-dsp-live-scripting.json"
        ))
        .unwrap();
        assert_eq!(graph.to_project().unwrap(), js);
        assert_eq!(graph.find_parameter("/dsp/live/width").unwrap().max, 1.0);
        assert_eq!(
            graph.set_parameter_path("/dsp/live/width", 1.5),
            Err(AuthorError::InvalidParameter)
        );
        let parsed = NativeProject::parse(&graph.to_project_json().unwrap()).unwrap();
        assert_eq!(parsed.parameter_endpoints().len(), 2);
        assert_eq!(parsed.endpoint("/dsp/live/input_gain").unwrap().node, 4);
        assert_eq!(
            parsed
                .host_parameters()
                .iter()
                .find(|entry| entry.node == 5)
                .unwrap()
                .max,
            1.0
        );
        assert_eq!(
            graph.set_parameter(5, 0, 1.5),
            Err(AuthorError::InvalidParameter)
        );
        assert_eq!(parsed.endpoint_host_slot("/dsp/live/width"), Some(1));
        assert_eq!(graph.host_slot_for_path("/dsp/live/input_gain"), Some(0));
        let mut inserted = graph.clone();
        inserted.add(2, "gain").unwrap();
        inserted
            .register_parameter("/new/level", 2, 0, 0.0, 2.0, 1.0)
            .unwrap();
        assert_eq!(inserted.host_slot_for_path("/new/level"), None);
        inserted.bind_host_slot(2, 2, 0).unwrap();
        let inserted_native = NativeProject::parse(&inserted.to_project_json().unwrap()).unwrap();
        assert_eq!(
            inserted_native.endpoint_host_slot("/dsp/live/input_gain"),
            Some(0)
        );
        assert_eq!(
            inserted_native.endpoint_host_slot("/dsp/live/width"),
            Some(1)
        );
        assert_eq!(inserted_native.endpoint_host_slot("/new/level"), Some(2));
        assert!(parsed.endpoint("/unknown").is_none());
        let mut processor = NativeProject::parse(&graph.to_project_json().unwrap())
            .unwrap()
            .prepare(48_000., 128)
            .unwrap();
        assert!(!processor.set_parameter(5_u32.into(), 0, 1.5));
        let left: [f32; 128] = std::array::from_fn(|frame| ((frame % 16) as f32 - 8.0) / 8.0);
        let right: [f32; 128] =
            std::array::from_fn(|frame| (((frame * 3) % 16) as f32 - 8.0) / 8.0);
        let mut out_left = [0.; 128];
        let mut out_right = [0.; 128];
        processor
            .process(AudioBlock {
                main: Some([&left, &right]),
                sidechain: None,
                output: [&mut out_left, &mut out_right],
                events: &[],
            })
            .unwrap();
        assert!(out_left.iter().any(|value| value.abs() > 0.01));
        assert_ne!(out_left, out_right);
        let mut session = LiveGraphSession::new(graph).unwrap();
        let changed = session
            .parameter_path(&mut processor, "/dsp/live/width", 0.8)
            .unwrap();
        assert_eq!(changed["signal"]["initialParameters"][1]["value"], 0.8);
        assert_eq!(session.revision(), 1);
        let mut reopened = NativeProject::parse(&serde_json::to_vec(&changed).unwrap())
            .unwrap()
            .prepare_with_state(48_000., 128)
            .unwrap();
        let saved: Value = serde_json::from_slice(&reopened.save_state().unwrap()).unwrap();
        assert_eq!(saved["endpoints"], changed["endpoints"]);
        let mut invalid = changed.clone();
        invalid["endpoints"][1]["max"] = json!(3);
        assert!(NativeProject::parse(&serde_json::to_vec(&invalid).unwrap()).is_err());
    }

    #[test]
    fn rust_and_javascript_author_the_lazy_fx_swap_graph_and_saved_controls() {
        let mut graph = GraphWorkspace::new();
        graph.set_input_source(InputSource::External);
        graph.add(4, "gain").unwrap();
        graph
            .register_instance("/test/fxslot/nodes/input_trim", 4)
            .unwrap();
        graph.set_parameter(4, 0, 1.0).unwrap();
        graph
            .register_parameter("/test/fxslot/input_gain", 4, 0, 0.0, 2.0, 1.0)
            .unwrap();
        graph.bind_host_slot(0, 4, 0).unwrap();
        graph.connect(1, "out", 4, "audio").unwrap();
        for (name, source, gain, gate, mix) in [("slotA", 4, 6, 7, 8), ("slotB", 8, 10, 11, 12)] {
            graph.add(gain, "gain").unwrap();
            graph.add(gate, "gain").unwrap();
            graph.add(mix, "sum2").unwrap();
            for (role, id) in [("gain", gain), ("gain_gate", gate), ("mix", mix)] {
                graph
                    .register_instance(&format!("/test/fxslot/{name}/nodes/{role}"), id)
                    .unwrap();
            }
            graph.set_parameter(gain, 0, 0.8).unwrap();
            graph.set_parameter(gate, 0, 1.0).unwrap();
            graph.connect(source, "out", gain, "audio").unwrap();
            graph.connect(gain, "out", gate, "audio").unwrap();
            graph.connect(gate, "out", mix, "a").unwrap();
            graph
                .register_control(&format!("/test/fxslot/{name}/select"), 0.0, 1.0, 0.0, true)
                .unwrap();
            graph
                .register_control(
                    &format!("/test/fxslot/{name}/gain/amount"),
                    0.0,
                    2.0,
                    0.8,
                    false,
                )
                .unwrap();
            graph
                .register_control(
                    &format!("/test/fxslot/{name}/width/amount"),
                    0.0,
                    2.0,
                    1.6,
                    false,
                )
                .unwrap();
        }
        graph.add(13, "gain").unwrap();
        graph
            .register_instance("/test/fxslot/nodes/master", 13)
            .unwrap();
        graph.set_parameter(13, 0, 1.0).unwrap();
        graph.connect(12, "out", 13, "audio").unwrap();
        graph.connect(13, "out", 3, "in").unwrap();
        let js: Value = serde_json::from_slice(include_bytes!(
            "../../../projects/graph-workspace/authored-fx-slot-swap.json"
        ))
        .unwrap();
        assert_eq!(graph.to_project().unwrap(), js);
        let default_graph = graph.clone();
        assert_eq!(
            js["signal"]["initialParameters"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["nodeId"] == 4)
                .unwrap()["value"],
            1
        );
        assert_eq!(
            js["signal"]["initialParameters"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["nodeId"] == 13)
                .unwrap()["value"],
            1
        );
        graph
            .set_control("/test/fxslot/slotA/width/amount", 1.9)
            .unwrap();
        graph.set_control("/test/fxslot/slotA/select", 1.0).unwrap();
        graph.add(14, "stereo-widener").unwrap();
        graph.add(15, "gain").unwrap();
        graph
            .register_instance("/test/fxslot/slotA/nodes/width", 14)
            .unwrap();
        graph
            .register_instance("/test/fxslot/slotA/nodes/width_gate", 15)
            .unwrap();
        graph.set_parameter(14, 0, 1.9).unwrap();
        graph.set_parameter(14, 1, 160.0).unwrap();
        graph.set_parameter(14, 2, 1.0).unwrap();
        graph.set_parameter(15, 0, 1.0).unwrap();
        graph.connect(4, "out", 14, "audio").unwrap();
        graph.connect(14, "out", 15, "audio").unwrap();
        graph.connect(15, "out", 8, "b").unwrap();
        graph.set_parameter(7, 0, 0.0).unwrap();
        let js_width: Value = serde_json::from_slice(include_bytes!(
            "../../../projects/graph-workspace/authored-fx-slot-swap-width.json"
        ))
        .unwrap();
        assert_eq!(graph.to_project().unwrap(), js_width);
        assert_eq!(
            graph
                .find_control("/test/fxslot/slotA/select")
                .unwrap()
                .value,
            1.0
        );
        assert_eq!(
            graph.set_control("/test/fxslot/slotA/select", 0.5),
            Err(AuthorError::InvalidControl)
        );
        let project = NativeProject::parse(&graph.to_project_json().unwrap()).unwrap();
        assert_eq!(project.controls().len(), 6);
        assert_eq!(
            project
                .control("/test/fxslot/slotA/width/amount")
                .unwrap()
                .value,
            1.9
        );
        let mut prepared = project.prepare_with_state(48_000., 128).unwrap();
        let saved: Value = serde_json::from_slice(&prepared.save_state().unwrap()).unwrap();
        assert_eq!(saved["controls"], js_width["controls"]);
        assert!(NativeProject::parse(&serde_json::to_vec(&saved).unwrap()).is_ok());
        let mut restored =
            GraphWorkspace::from_project_json(&serde_json::to_vec(&saved).unwrap()).unwrap();
        let reopened_document = restored.to_project().unwrap();
        assert_eq!(reopened_document["controls"], saved["controls"]);
        assert_eq!(reopened_document["endpoints"], saved["endpoints"]);
        assert_eq!(
            reopened_document["signal"]["nodes"],
            saved["signal"]["nodes"]
        );
        assert_eq!(
            reopened_document["signal"]["connections"],
            saved["signal"]["connections"]
        );
        for (author, host) in reopened_document["signal"]["initialParameters"]
            .as_array()
            .unwrap()
            .iter()
            .zip(saved["signal"]["initialParameters"].as_array().unwrap())
        {
            assert_eq!(author["nodeId"], host["nodeId"]);
            assert_eq!(author["id"], host["id"]);
            assert!(
                (author["value"].as_f64().unwrap() - host["value"].as_f64().unwrap()).abs() < 1e-6
            );
        }
        restored
            .set_control("/test/fxslot/slotA/select", 0.0)
            .unwrap();
        restored.set_parameter(7, 0, 1.0).unwrap();
        restored.set_parameter(15, 0, 0.0).unwrap();
        let reopened = NativeProject::parse(&restored.to_project_json().unwrap()).unwrap();
        assert_eq!(
            reopened.control("/test/fxslot/slotA/select").unwrap().value,
            0.0
        );
        let mut empty_assets = saved.clone();
        empty_assets["assets"] = json!([]);
        assert!(GraphWorkspace::from_project(&empty_assets).is_ok());
        let mut invalid = saved.clone();
        invalid["controls"][1]["value"] = json!(1.5);
        assert!(NativeProject::parse(&serde_json::to_vec(&invalid).unwrap()).is_err());
        let mut initial = NativeProject::parse(&serde_json::to_vec(&js).unwrap())
            .unwrap()
            .prepare(48_000., 128)
            .unwrap();
        let input_left: [f32; 128] = std::array::from_fn(|i| ((i % 16) as f32 - 8.) / 8.);
        let input_right: [f32; 128] = std::array::from_fn(|i| (((i * 3) % 16) as f32 - 8.) / 8.);
        let render = |processor: &mut NativeProcessor| {
            let mut left = [0.; 128];
            let mut right = [0.; 128];
            for _ in 0..12 {
                processor
                    .process(AudioBlock {
                        main: Some([&input_left, &input_right]),
                        sidechain: None,
                        output: [&mut left, &mut right],
                        events: &[],
                    })
                    .unwrap();
            }
            (left, right)
        };
        let gain = render(&mut initial);
        let width = render(&mut prepared.processor);
        assert!(
            gain.0
                .iter()
                .zip(width.0)
                .any(|(a, b)| (a - b).abs() > 0.03)
        );
        let mut active = NativeProject::parse(&serde_json::to_vec(&js).unwrap())
            .unwrap()
            .prepare_with_state(48_000., 128)
            .unwrap();
        let mut session = LiveGraphSession::new(default_graph).unwrap();
        let staged = session
            .prepare_transaction(48_000., 128, |next| {
                next.set_control("/test/fxslot/slotA/width/amount", 1.9)?;
                next.set_control("/test/fxslot/slotA/select", 1.0)?;
                next.add(14, "stereo-widener")?;
                next.add(15, "gain")?;
                next.register_instance("/test/fxslot/slotA/nodes/width", 14)?;
                next.register_instance("/test/fxslot/slotA/nodes/width_gate", 15)?;
                next.set_parameter(14, 0, 1.9)?;
                next.set_parameter(14, 1, 160.0)?;
                next.set_parameter(14, 2, 1.0)?;
                next.set_parameter(15, 0, 1.0)?;
                next.connect(4, "out", 14, "audio")?;
                next.connect(14, "out", 15, "audio")?;
                next.connect(15, "out", 8, "b")?;
                next.set_parameter(7, 0, 0.0)
            })
            .unwrap();
        assert_eq!(staged.to_project().unwrap(), js_width);
        assert_eq!(render(&mut active.processor), gain);
        let retired = session.publish_transaction(&mut active, staged).unwrap();
        assert_eq!(session.revision(), 1);
        let entering = render(&mut active.processor);
        assert_ne!(entering, gain);
        let mut settled = entering;
        for _ in 0..4 {
            settled = render(&mut active.processor);
        }
        let max_difference = settled
            .0
            .iter()
            .zip(width.0)
            .chain(settled.1.iter().zip(width.1))
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(max_difference < 3e-5, "settled difference {max_difference}");
        drop(retired);
    }

    #[test]
    fn native_structural_transaction_adds_and_removes_a_legacy_primitive_between_blocks() {
        let mut graph = GraphWorkspace::new();
        graph.set_input_source(InputSource::External);
        graph.add(4, "gain").unwrap();
        graph.set_parameter(4, 0, 1.0).unwrap();
        graph.connect(1, "out", 4, "audio").unwrap();
        graph.connect(4, "out", 3, "in").unwrap();
        let mut active = NativeProject::parse(&graph.to_project_json().unwrap())
            .unwrap()
            .prepare_with_state(48_000., 128)
            .unwrap();
        let mut session = LiveGraphSession::new(graph).unwrap();
        let before = session.to_project().unwrap();
        assert!(matches!(
            session.prepare_transaction(48_000., 128, |next| {
                next.disconnect(3, "in")?;
                Ok(())
            }),
            Err(AuthorError::UnconnectedOutput)
        ));
        assert_eq!(session.to_project().unwrap(), before);
        let stale = session
            .prepare_transaction(48_000., 128, |next| next.set_parameter(4, 0, 0.5))
            .unwrap();
        let adding = session
            .prepare_transaction(48_000., 128, |next| {
                next.add(5, "stereo-widener")?;
                next.set_parameter(5, 0, 1.8)?;
                next.disconnect(3, "in")?;
                next.connect(4, "out", 5, "audio")?;
                next.connect(5, "out", 3, "in")
            })
            .unwrap();
        assert_eq!(
            adding.to_project().unwrap()["signal"]["nodes"]
                .as_array()
                .unwrap()
                .len(),
            4
        );
        assert_eq!(session.to_project().unwrap(), before);
        let left: [f32; 128] = std::array::from_fn(|i| ((i % 16) as f32 - 8.) / 8.);
        let right: [f32; 128] = std::array::from_fn(|i| (((i * 3) % 16) as f32 - 8.) / 8.);
        let render = |project: &mut PreparedNativeProject| {
            let mut out_left = [0.; 128];
            let mut out_right = [0.; 128];
            project
                .processor
                .process(AudioBlock {
                    main: Some([&left, &right]),
                    sidechain: None,
                    output: [&mut out_left, &mut out_right],
                    events: &[],
                })
                .unwrap();
            (out_left, out_right)
        };
        let dry = render(&mut active);
        let mut retired = session.publish_transaction(&mut active, adding).unwrap();
        assert_eq!(session.revision(), 1);
        assert_eq!(
            session.to_project().unwrap()["signal"]["nodes"]
                .as_array()
                .unwrap()
                .len(),
            4
        );
        let rejected = session
            .publish_transaction(&mut active, stale)
            .err()
            .unwrap();
        assert_eq!(rejected.reason, AuthorError::StaleTransaction);
        drop(rejected);
        assert_eq!(render(&mut retired.runtime), dry);
        let wet = render(&mut active);
        assert!(wet.0.iter().zip(dry.0).any(|(a, b)| (a - b).abs() > 0.05));
        let removing = session
            .prepare_transaction(48_000., 128, |next| {
                next.remove(5)?;
                next.connect(4, "out", 3, "in")
            })
            .unwrap();
        let _retired = session.publish_transaction(&mut active, removing).unwrap();
        assert_eq!(session.revision(), 2);
        assert_eq!(session.to_project().unwrap(), before);
        assert_eq!(render(&mut active), dry);
    }

    #[test]
    fn named_widener_keeps_its_filter_history_when_numeric_id_changes() {
        let source =
            include_bytes!("../../../projects/graph-workspace/authored-dsp-live-scripting.json");
        let graph = GraphWorkspace::from_project_json(source).unwrap();
        let mut session = LiveGraphSession::new(graph).unwrap();
        let mut active = NativeProject::parse(source)
            .unwrap()
            .prepare_with_state(48_000.0, 128)
            .unwrap();
        let mut reference = NativeProject::parse(source)
            .unwrap()
            .prepare_with_state(48_000.0, 128)
            .unwrap();
        let left: [f32; 128] = std::array::from_fn(|i| ((i % 17) as f32 - 8.0) / 8.0);
        let right: [f32; 128] = std::array::from_fn(|i| ((i % 11) as f32 - 5.0) / 5.0);
        let process = |runtime: &mut PreparedNativeProject| {
            let mut out = ([0.0_f32; 128], [0.0_f32; 128]);
            runtime
                .processor
                .process(AudioBlock {
                    main: Some([&left, &right]),
                    sidechain: None,
                    output: [&mut out.0, &mut out.1],
                    events: &[],
                })
                .unwrap();
            out
        };
        for _ in 0..24 {
            assert_eq!(process(&mut active), process(&mut reference));
        }
        let next = session
            .prepare_transaction(48_000.0, 128, |graph| {
                graph.remove(5)?;
                graph.add(15, "stereo-widener")?;
                graph.register_instance("/dsp/live/nodes/width", 15)?;
                graph.set_parameter(15, 0, 0.25)?;
                graph.set_parameter(15, 1, 120.0)?;
                graph.set_parameter(15, 2, 1.0)?;
                graph.connect(4, "out", 15, "audio")?;
                graph.connect(15, "out", 3, "in")?;
                graph.register_parameter("/dsp/live/width", 15, 0, 0.0, 1.0, 0.25)?;
                graph.bind_host_slot(1, 15, 0)
            })
            .unwrap();
        assert_eq!(process(&mut active), process(&mut reference));
        let retired = session.publish_transaction(&mut active, next).unwrap();
        assert!(retired.continuity_links().contains(&(15, 5)));
        assert_eq!(process(&mut active), process(&mut reference));
        drop(retired);
        let saved = active.save_state().unwrap();
        let reopened = GraphWorkspace::from_project_json(&saved).unwrap();
        assert_eq!(reopened.find_instance("/dsp/live/nodes/width"), Some(15));
    }

    #[test]
    fn changing_a_name_prevents_history_transfer_even_when_id_is_reused() {
        let source =
            include_bytes!("../../../projects/graph-workspace/authored-dsp-live-scripting.json");
        let graph = GraphWorkspace::from_project_json(source).unwrap();
        let mut session = LiveGraphSession::new(graph).unwrap();
        let mut active = NativeProject::parse(source)
            .unwrap()
            .prepare_with_state(48_000.0, 128)
            .unwrap();
        let left = [0.7_f32; 128];
        let right = [-0.3_f32; 128];
        let process = |runtime: &mut PreparedNativeProject| {
            let mut out = ([0.0_f32; 128], [0.0_f32; 128]);
            runtime
                .processor
                .process(AudioBlock {
                    main: Some([&left, &right]),
                    sidechain: None,
                    output: [&mut out.0, &mut out.1],
                    events: &[],
                })
                .unwrap();
            out
        };
        for _ in 0..12 {
            process(&mut active);
        }
        let next = session
            .prepare_transaction(48_000.0, 128, |graph| {
                graph.unregister_instance("/dsp/live/nodes/width");
                graph.register_instance("/dsp/live/nodes/replacement", 5)
            })
            .unwrap();
        let bytes = serde_json::to_vec(&next.to_project().unwrap()).unwrap();
        let mut fresh = NativeProject::parse(&bytes)
            .unwrap()
            .prepare_with_state(48_000.0, 128)
            .unwrap();
        let retired = session.publish_transaction(&mut active, next).unwrap();
        assert!(!retired.continuity_links().iter().any(|(new, _)| *new == 5));
        assert_eq!(process(&mut active), process(&mut fresh));
        drop(retired);
    }

    #[test]
    fn named_ports_and_parameters_reject_invalid_edits() {
        let mut graph = GraphWorkspace::new();
        graph.add(4, "oscillator").unwrap();
        graph.add(5, "lfo").unwrap();
        graph.add(6, "modulated-gain").unwrap();
        assert_eq!(
            graph.connect(5, "inv", 6, "audio"),
            Err(AuthorError::SignalMismatch)
        );
        graph.connect(4, "out", 6, "audio").unwrap();
        assert_eq!(
            graph.connect(4, "out", 6, "audio"),
            Err(AuthorError::OccupiedInput)
        );
        graph.connect(6, "out", 3, "in").unwrap();
        assert_eq!(
            graph.set_parameter(5, 1, 200.),
            Err(AuthorError::InvalidParameter)
        );
        assert!(graph.to_project().is_ok());
        graph.add(7, "gain").unwrap();
        graph.connect(6, "out", 7, "audio").unwrap();
        graph.disconnect(6, "audio").unwrap();
        assert_eq!(graph.connect(7, "out", 6, "audio"), Err(AuthorError::Cycle));
        graph.remove(7).unwrap();
        assert_eq!(graph.find(7), None);
        assert_eq!(graph.remove(3), Err(AuthorError::InvalidId));
    }
