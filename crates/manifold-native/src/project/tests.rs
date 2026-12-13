
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use manifold_core::graph::NodeKind;
    use manifold_core::sine_bank::Partial;
    use super::*;
    use manifold_core::node_catalog::WORKSPACE_TYPES;

    #[test]
    fn project_visual_assets_load_natively_and_reject_bad_file_data() {
        let baseline =
            include_bytes!("../../../../projects/graph-workspace/authored-dsp-live-scripting.json");
        let mut project: Value = serde_json::from_slice(baseline).unwrap();
        project["liveAuthoring"] = serde_json::json!({
            "format": "manifold.live-project",
            "version": 1,
            "source": "export default {};\n",
            "view": [],
            "files": [{
                "path": "/assets/crest.svg",
                "mediaType": "image/svg+xml",
                "encoding": "utf8",
                "content": "<svg xmlns=\"http://www.w3.org/2000/svg\"/>"
            }]
        });
        NativeProject::parse(&serde_json::to_vec(&project).unwrap()).unwrap();
        assert_eq!(project["liveAuthoring"]["files"][0]["path"], "/assets/crest.svg");

        project["liveAuthoring"]["files"][0]["path"] = "/assets/../crest.svg".into();
        assert!(NativeProject::parse(&serde_json::to_vec(&project).unwrap()).is_err());
        project["liveAuthoring"]["files"][0]["path"] = "/assets/crest.svg".into();
        project["liveAuthoring"]["files"].as_array_mut().unwrap().push(serde_json::json!({
            "path": "/assets/noise.png", "mediaType": "image/png", "encoding": "base64", "content": "invalid!"
        }));
        assert!(NativeProject::parse(&serde_json::to_vec(&project).unwrap()).is_err());
    }

    #[test]
    fn structural_edit_inherits_latest_unchanged_targets_by_path_and_keeps_explicit_edits() {
        let baseline =
            include_bytes!("../../../../projects/graph-workspace/authored-dsp-live-scripting.json");
        let mut active = NativeProject::parse(baseline)
            .unwrap()
            .prepare_with_state(48_000., 128)
            .unwrap();
        let mut candidate: Value = serde_json::from_slice(baseline).unwrap();
        for node in candidate["signal"]["nodes"].as_array_mut().unwrap() {
            if node["id"] == 4 {
                node["id"] = 14.into();
            }
        }
        for edge in candidate["signal"]["connections"].as_array_mut().unwrap() {
            for key in ["from", "to"] {
                if edge[key] == 4 {
                    edge[key] = 14.into();
                }
            }
        }
        for parameter in candidate["signal"]["initialParameters"]
            .as_array_mut()
            .unwrap()
        {
            if parameter["nodeId"] == 4 {
                parameter["nodeId"] = 14.into();
            }
            if parameter["nodeId"] == 5 && parameter["id"] == 0 {
                parameter["value"] = 0.8.into();
            }
        }
        for key in ["instances", "endpoints", "hostBindings"] {
            for entry in candidate[key].as_array_mut().unwrap() {
                if entry["nodeId"] == 4 {
                    entry["nodeId"] = 14.into();
                }
            }
        }
        let mut next = NativeProject::parse(&serde_json::to_vec(&candidate).unwrap())
            .unwrap()
            .prepare_with_state(48_000., 128)
            .unwrap();
        next.plan_parameter_inheritance(baseline).unwrap();
        assert!(active.processor.set_parameter(4_u32.into(), 0, 0.625));
        assert!(active.processor.set_parameter(5_u32.into(), 0, 0.33));
        next.inherit_live_parameters_from(&active);
        let saved: Value = serde_json::from_slice(&next.save_state().unwrap()).unwrap();
        let value = |node| {
            saved["signal"]["initialParameters"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["nodeId"] == node && p["id"] == 0)
                .unwrap()["value"]
                .as_f64()
                .unwrap()
        };
        assert_eq!(value(14), 0.625);
        assert!((value(5) - 0.8).abs() < 1e-6);
    }

    #[test]
    fn route_loop_state_merge_rejects_a_different_node_table() {
        let fixture =
            include_bytes!("../../../../projects/graph-workspace/authored-live-loop-route.json");
        let staged =
            NativeProject::stage_live_route(fixture, 4, "b", Some((2, "out")), 48_000., 128)
                .unwrap();
        let mut different: Value = serde_json::from_slice(fixture).unwrap();
        different["signal"]["nodes"][1]["id"] = Value::from(8);
        let different = serde_json::to_vec(&different).unwrap();
        assert_eq!(
            NativeProject::merge_route_loop_state(&staged.document, &different),
            Err(ProjectError::Invalid("route node table changed"))
        );
    }
    use manifold_core::parameter_catalog::workspace_parameters;

    #[test]
    fn prepared_host_import_carries_named_widener_history_across_node_renumbering() {
        let source =
            include_bytes!("../../../../projects/graph-workspace/authored-dsp-live-scripting.json");
        let mut document: Value = serde_json::from_slice(source).unwrap();
        for node in document["signal"]["nodes"].as_array_mut().unwrap() {
            if node["id"] == 5 {
                node["id"] = 15.into();
            }
        }
        for edge in document["signal"]["connections"].as_array_mut().unwrap() {
            if edge["from"] == 5 {
                edge["from"] = 15.into();
            }
            if edge["to"] == 5 {
                edge["to"] = 15.into();
            }
        }
        for field in ["initialParameters"] {
            for entry in document["signal"][field].as_array_mut().unwrap() {
                if entry["nodeId"] == 5 {
                    entry["nodeId"] = 15.into();
                }
            }
        }
        for field in ["endpoints", "hostBindings", "instances"] {
            for entry in document[field].as_array_mut().unwrap() {
                if entry["nodeId"] == 5 {
                    entry["nodeId"] = 15.into();
                }
            }
        }
        let remapped = serde_json::to_vec(&document).unwrap();
        let prepare = |bytes: &[u8]| {
            NativeProject::parse(bytes)
                .unwrap()
                .prepare_with_state(48_000.0, 128)
                .unwrap()
        };
        let mut current = prepare(source);
        let mut expected = prepare(source);
        let mut next = prepare(&remapped);
        let left: [f32; 128] = std::array::from_fn(|i| ((i % 17) as f32 - 8.0) / 8.0);
        let right: [f32; 128] = std::array::from_fn(|i| ((i % 11) as f32 - 5.0) / 5.0);
        let process = |runtime: &mut PreparedNativeProject| {
            let mut out = ([0.0_f32; 128], [0.0_f32; 128]);
            runtime
                .processor
                .process(crate::AudioBlock {
                    main: Some([&left, &right]),
                    sidechain: None,
                    output: [&mut out.0, &mut out.1],
                    events: &[],
                })
                .unwrap();
            out
        };
        for _ in 0..24 {
            assert_eq!(process(&mut current), process(&mut expected));
        }
        assert_eq!(next.transfer_live_graph_history_from(&current), 2);
        assert_eq!(process(&mut next), process(&mut expected));
    }

    #[test]
    fn staged_named_route_retains_the_portable_project_and_prepared_order() {
        let source = include_bytes!("../../../../projects/graph-workspace/authored-inverted-lfo.json");
        let staged =
            NativeProject::stage_live_route(source, 6, "cv", Some((5, "uni")), 48_000., 128)
                .unwrap();
        assert_eq!(
            (staged.to, staged.input_port, staged.source),
            (6, 1, Some((5, 2)))
        );
        let document: Value = serde_json::from_slice(&staged.document).unwrap();
        assert_eq!(
            document["signal"]["connections"]
                .as_array()
                .unwrap()
                .iter()
                .find(|edge| edge["from"] == 5)
                .unwrap()["outputPort"],
            2
        );
        assert!(NativeProject::parse(&staged.document).is_ok());
        assert!(
            NativeProject::stage_live_route(source, 6, "audio", Some((5, "uni")), 48_000., 128,)
                .is_err()
        );
        assert!(
            NativeProject::stage_live_route(source, 6, "cv", Some((6, "out")), 48_000., 128,)
                .is_err()
        );
    }

    #[test]
    fn native_reader_accepts_every_shared_workspace_type_and_legacy_fixed_gain() {
        for spec in WORKSPACE_TYPES {
            if matches!(spec.id, "input.raw" | "output") {
                continue;
            }
            if spec.id == "main-voice-bank" {
                let fixture = include_bytes!("../../../../projects/graph-workspace/main-bank.json");
                assert!(NativeProject::parse(fixture).is_ok());
                let document: Value = serde_json::from_slice(fixture).unwrap();
                let bank = document["signal"]["nodes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|node| node["type"] == spec.id)
                    .unwrap();
                assert_eq!(bank["a"].as_f64(), Some(spec.a));
                continue;
            }
            let mut node = json!({ "id": 4, "type": spec.id });
            if spec.arg_count >= 1 {
                node["a"] = json!(spec.a);
            }
            if spec.arg_count >= 2 {
                node["b"] = json!(spec.b);
            }
            let parameters: Vec<_> = workspace_parameters(spec.id)
                .iter()
                .map(|parameter| {
                    json!({ "nodeId": 4, "id": parameter.id, "value": parameter.default })
                })
                .collect();
            let mut document = json!({
                "format": "manifold.project", "schemaVersion": 1,
                "projectId": "manifold.graph-workspace",
                "signal": { "inputs": 2, "outputs": 2, "inputSource": "none",
                    "nodes": [
                        { "id": 1, "type": "input.raw" },
                        { "id": 3, "type": "output" },
                        node,
                    ],
                    "connections": [], "initialParameters": parameters },
            });
            let parsed = NativeProject::parse(&serde_json::to_vec(&document).unwrap());
            assert!(parsed.is_ok(), "{}: {:?}", spec.id, parsed.err());
            if spec.id == "fixed-gain" {
                document["signal"]["nodes"][2]["a"] = json!(2.5);
                assert!(NativeProject::parse(&serde_json::to_vec(&document).unwrap()).is_ok());
                document["signal"]["nodes"][2]["a"] = json!(5.0);
                assert!(NativeProject::parse(&serde_json::to_vec(&document).unwrap()).is_err());
            }
        }
    }
    use crate::parameters::{AutomationError, HOST_SLOT_BASE, TimedAutomation};
    use crate::{AudioBlock, NativeError};
    use manifold_core::events::{EventKind, TimedEvent};
    use serde_json::json;

    fn fixture() -> Value {
        serde_json::from_slice(include_bytes!(
            "../../../../projects/graph-workspace/sidechain-sampler.json"
        ))
        .unwrap()
    }

    #[test]
    fn authored_main_cv_cable_roundtrips_through_native_state() {
        let bundle = include_bytes!("../../../../projects/main-looper/lfo-filter-rack-graph.json");
        let mut prepared = NativeProject::parse(bundle)
            .unwrap()
            .prepare_with_state(48_000., 128)
            .unwrap();
        let saved = prepared.save_state().unwrap();
        let restored: Value = serde_json::from_slice(&saved).unwrap();
        assert!(
            restored["signal"]["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|node| node["id"] == 6 && node["type"] == "modulated-svf")
        );
        assert!(
            restored["signal"]["connections"]
                .as_array()
                .unwrap()
                .iter()
                .any(|edge| edge["from"] == 11 && edge["to"] == 6 && edge["inputPort"] == 1)
        );
        NativeProject::parse(&saved)
            .unwrap()
            .prepare(48_000., 128)
            .unwrap();
    }

    #[test]
    fn authored_main_rack_audio_edges_compile_and_change_note_output() {
        fn note_energy(bundle: &[u8]) -> f32 {
            let mut processor = NativeProject::parse(bundle)
                .unwrap()
                .prepare(48_000., 128)
                .unwrap();
            let mut left = [0.; 128];
            let mut right = [0.; 128];
            let mut energy = 0.;
            let note = TimedEvent {
                offset: 0,
                node: 4,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 96,
                    velocity: 120,
                },
            };
            for block in 0..90 {
                let events: &[TimedEvent] = if block == 0 {
                    std::slice::from_ref(&note)
                } else {
                    &[]
                };
                processor
                    .process(AudioBlock {
                        main: None,
                        sidechain: None,
                        output: [&mut left, &mut right],
                        events,
                    })
                    .unwrap();
                if block >= 40 {
                    energy += left.iter().map(|sample| sample.abs()).sum::<f32>();
                }
            }
            energy
        }
        let mut rack: Value = serde_json::from_slice(include_bytes!(
            "../../../../projects/main-looper/default-rack-graph.json"
        ))
        .unwrap();
        let cutoff = rack["signal"]["initialParameters"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|parameter| parameter["nodeId"] == 6 && parameter["id"] == 1)
            .unwrap();
        cutoff["value"] = json!(80.0);
        let filtered = note_energy(&serde_json::to_vec(&rack).unwrap());
        let edge = rack["signal"]["connections"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|edge| edge["to"] == 7)
            .unwrap();
        edge["from"] = json!(5);
        let bypassed = note_energy(&serde_json::to_vec(&rack).unwrap());
        assert!(
            bypassed > filtered * 3.,
            "filter {filtered}, bypass {bypassed}"
        );
        let mut parked = NativeProject::parse(&serde_json::to_vec(&rack).unwrap())
            .unwrap()
            .prepare_with_state(48_000., 128)
            .unwrap();
        let mut reopened: Value = serde_json::from_slice(&parked.save_state().unwrap()).unwrap();
        assert_eq!(
            reopened["signal"]["initialParameters"]
                .as_array()
                .unwrap()
                .iter()
                .find(|parameter| parameter["nodeId"] == 6 && parameter["id"] == 1)
                .unwrap()["value"],
            json!(80.0)
        );
        reopened["signal"]["connections"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|edge| edge["to"] == 7)
            .unwrap()["from"] = json!(6);
        let restored = note_energy(&serde_json::to_vec(&reopened).unwrap());
        assert!((restored - filtered).abs() < filtered * 0.001);

        // Unplugging the only output parks the voice bank and its partials.
        // Save must keep them for the later cable reconnection.
        let mut silent = reopened;
        silent["signal"]["connections"]
            .as_array_mut()
            .unwrap()
            .retain(|edge| edge["to"] != 3);
        let mut parked = NativeProject::parse(&serde_json::to_vec(&silent).unwrap())
            .unwrap()
            .prepare_with_state(48_000., 128)
            .unwrap();
        let mut reopened: Value = serde_json::from_slice(&parked.save_state().unwrap()).unwrap();
        assert_eq!(reopened["targets"].as_array().unwrap().len(), 2);
        reopened["signal"]["connections"]
            .as_array_mut()
            .unwrap()
            .push(json!({"from": 9, "to": 3, "inputPort": 0}));
        assert!(
            (note_energy(&serde_json::to_vec(&reopened).unwrap()) - filtered).abs()
                < filtered * 0.001
        );
    }

    #[test]
    fn standalone_fx_module_loads_the_authored_project_and_roundtrips_host_state() {
        use crate::host_buffers::{HostBuffers, RawHostBlock};

        let authored = include_bytes!("../../../../projects/standalone-fx-module/project.json");
        let project = NativeProject::parse_fx_module(authored).unwrap();
        assert_eq!(project.host_parameters().len(), 7);
        assert_eq!(project.host_bindings()[0].slot, 0);
        let mut prepared = project.prepare_with_state(48_000., 128).unwrap();
        let mut buffers = HostBuffers::prepare(128);
        let left = [0.3; 128];
        let right = [-0.2; 128];
        let mut output_left = [0.; 128];
        let mut output_right = [0.; 128];
        let automation = [
            TimedAutomation {
                offset: 0,
                id: u64::from(HOST_SLOT_BASE + 1),
                normalized: 0.8,
            },
            TimedAutomation {
                offset: 64,
                id: u64::from(HOST_SLOT_BASE),
                normalized: 8. / 20.,
            },
        ];
        // SAFETY: Each pointer refers to a live 128-frame array, with no aliasing.
        unsafe {
            buffers
                .render(
                    &mut prepared.processor,
                    RawHostBlock {
                        frames: 128,
                        main: [left.as_ptr(), right.as_ptr()],
                        sidechain: [std::ptr::null(); 2],
                        output: [output_left.as_mut_ptr(), output_right.as_mut_ptr()],
                        events: &[],
                        automation: &automation,
                    },
                )
                .unwrap();
        }
        assert!(output_left.iter().all(|sample| sample.is_finite()));
        assert!(output_right.iter().all(|sample| sample.is_finite()));
        assert!(output_left.iter().any(|sample| sample.abs() > 0.01));
        let saved = prepared.save_state().unwrap();
        let document: Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(document["id"], "manifold.standalone-fx-module");
        assert_eq!(
            document["signal"]["initialParameters"]
                .as_array()
                .unwrap()
                .len(),
            7
        );
        let reopened = NativeProject::parse_fx_module(&saved).unwrap();
        let processor = reopened.prepare(48_000., 128).unwrap();
        let values = processor.current_parameter_values();
        let parameters = processor.host_parameters();
        let type_index = parameters
            .iter()
            .position(|parameter| parameter.local_id == 0)
            .unwrap();
        let mix_index = parameters
            .iter()
            .position(|parameter| parameter.local_id == 1)
            .unwrap();
        assert_eq!(values[type_index], 8.);
        assert!((values[mix_index] - 0.8).abs() < 1e-6);
    }

    #[test]
    fn fx_type_switch_restores_per_effect_controls_to_public_state() {
        let authored = include_bytes!("../../../../projects/standalone-fx-module/project.json");
        let mut prepared = NativeProject::parse_fx_module(authored)
            .unwrap()
            .prepare_with_state(48_000., 64)
            .unwrap();
        let node = 2_u32.into();
        assert!(prepared.processor.set_parameter(node, 2, 0.87));
        assert!(prepared.processor.set_parameter(node, 0, 7.));
        let value = |prepared: &PreparedNativeProject, id| {
            let index = prepared
                .processor
                .host_parameters()
                .iter()
                .position(|parameter| parameter.local_id == id)
                .unwrap();
            prepared.processor.current_parameter_values()[index]
        };
        assert_eq!(value(&prepared, 2), 0.5); // Reverb's remembered first control.
        assert!(prepared.processor.set_parameter(node, 2, 0.13));
        let mut left = [0.; 64];
        let mut right = [0.; 64];
        prepared
            .processor
            .process_host_automated(
                crate::AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                },
                &[TimedAutomation {
                    offset: 32,
                    id: u64::from(HOST_SLOT_BASE),
                    normalized: 0.,
                }],
            )
            .unwrap();
        assert_eq!(value(&prepared, 0), 0.);
        assert_eq!(value(&prepared, 2), 0.87);
        let saved = prepared.save_state().unwrap();
        let mut reopened = NativeProject::parse_fx_module(&saved)
            .unwrap()
            .prepare_with_state(48_000., 64)
            .unwrap();
        assert_eq!(value(&reopened, 2), 0.87);
        assert!(reopened.processor.set_parameter(node, 0, 7.));
        assert_eq!(value(&reopened, 2), 0.13);
    }

    #[test]
    fn fx_host_reset_clears_reverb_tail_and_keeps_controls() {
        let authored = include_bytes!("../../../../projects/standalone-fx-module/project.json");
        let mut processor = NativeProject::parse_fx_module(authored)
            .unwrap()
            .prepare(48_000., 1024)
            .unwrap();
        let node = 2_u32.into();
        assert!(processor.set_parameter(node, 0, 7.));
        assert!(processor.set_parameter(node, 1, 1.));
        let silence = [0.; 1024];
        let mut impulse = [0.; 1024];
        impulse[0] = 1.;
        let mut left = [0.; 1024];
        let mut right = [0.; 1024];
        let mut tail_peak = 0.0_f32;
        for block in 0..8 {
            let input = if block == 0 { &impulse } else { &silence };
            processor
                .process(crate::AudioBlock {
                    main: Some([input, input]),
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                })
                .unwrap();
            if block > 0 {
                tail_peak =
                    tail_peak.max(left.iter().map(|sample| sample.abs()).fold(0., f32::max));
            }
        }
        assert!(
            tail_peak > 1e-5,
            "reverb must have produced a tail before reset"
        );
        assert!(processor.reset_effect_slot(node));
        processor
            .process(crate::AudioBlock {
                main: Some([&silence, &silence]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        assert!(left.iter().all(|sample| sample.abs() < 1e-7));
        assert!(right.iter().all(|sample| sample.abs() < 1e-7));
        let values = processor.current_parameter_values();
        let types = processor.host_parameters();
        assert_eq!(
            values[types.iter().position(|entry| entry.local_id == 0).unwrap()],
            7.
        );
        assert_eq!(
            values[types.iter().position(|entry| entry.local_id == 1).unwrap()],
            1.
        );
    }

    fn parse(value: &Value) -> Result<NativeProject, ProjectError> {
        NativeProject::parse(&serde_json::to_vec(value).unwrap())
    }

    #[test]
    fn browser_sidechain_template_restores_its_main_level() {
        let mut processor = parse(&fixture()).unwrap().prepare(48_000.0, 128).unwrap();
        let main = [0.8; 128];
        let side = [-0.6; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        processor
            .process(AudioBlock {
                main: Some([&main, &main]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        assert!(left.iter().all(|v| (*v - 0.2).abs() < 0.0001));
        assert_eq!(left, right);
        processor
            .process(AudioBlock {
                main: Some([&main, &main]),
                sidechain: Some([&side, &side]),
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        assert!(left.iter().any(|v| (*v - 0.2).abs() > 0.1));
    }

    #[test]
    fn browser_live_sampler_template_is_accepted() {
        for json in [
            include_bytes!("../../../../projects/graph-workspace/live-sampler.json").as_slice(),
            include_bytes!("../../../../projects/graph-workspace/retrospective-sampler.json")
                .as_slice(),
            include_bytes!("../../../../projects/graph-workspace/retrospective-multisource.json")
                .as_slice(),
        ] {
            NativeProject::parse(json)
                .unwrap()
                .prepare(48_000.0, 128)
                .unwrap();
        }
    }

    #[test]
    fn standalone_sample_browser_take_reopens_in_native_graph() {
        let bytes = include_bytes!("../../../../web/public/standalone-sample-browser-project.json");
        let original: Value = serde_json::from_slice(bytes).unwrap();
        assert_eq!(original["signal"]["selectedCaptureSourceId"], 1);
        assert_eq!(original["signal"]["selectedCaptureNodeId"], 10);
        assert_eq!(original["assets"][0]["frames"], 24_000);
        let mut prepared = NativeProject::parse(bytes)
            .unwrap()
            .prepare_with_state(48_000.0, 128)
            .unwrap();
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        prepared
            .processor
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[TimedEvent {
                    offset: 24,
                    node: 4_u32.into(),
                    kind: EventKind::NoteOn {
                        channel: 0,
                        note: 60,
                        velocity: 127,
                    },
                }],
            })
            .unwrap();
        assert_eq!(left[..24], [0.0; 24]);
        assert!(left[40..].iter().any(|sample| sample.abs() > 0.001));
        assert!(right[40..].iter().any(|sample| sample.abs() > 0.001));
        let saved: Value = serde_json::from_slice(&prepared.save_state().unwrap()).unwrap();
        assert_eq!(saved["signal"]["selectedCaptureSourceId"], 1);
        assert_eq!(
            saved["assets"][0]["pcmF32Base64"],
            original["assets"][0]["pcmF32Base64"]
        );
    }

    #[test]
    fn capture_source_registry_requires_unique_ids_and_matching_selection() {
        let mut document: Value = serde_json::from_slice(include_bytes!(
            "../../../../projects/graph-workspace/retrospective-multisource.json"
        ))
        .unwrap();
        assert!(parse(&document).is_ok());
        document["signal"]["selectedCaptureSourceId"] = serde_json::json!(1);
        assert!(parse(&document).is_err());
        document["signal"]["selectedCaptureNodeId"] = serde_json::json!(10);
        assert!(parse(&document).is_ok());
        document["signal"]["captureSources"][1]["id"] = serde_json::json!(0);
        assert!(parse(&document).is_err());
        document["signal"]["captureSources"][1]["id"] = serde_json::json!(1);
        document["signal"]["captureSources"][1]["nodeId"] = serde_json::json!(9);
        assert!(parse(&document).is_err());
    }

    #[test]
    fn four_authored_rack_layer_sources_capture_distinct_audio_in_native_graph() {
        let bytes = include_bytes!(
            "../../../../projects/graph-workspace/authored-rack-sample-layer-capture.json"
        );
        let document: Value = serde_json::from_slice(bytes).unwrap();
        assert_eq!(document["signal"]["selectedCaptureSourceId"], 5);
        let mut prepared = NativeProject::parse(bytes)
            .unwrap()
            .prepare_with_state(48_000.0, 128)
            .unwrap();
        let main_left = [0.4; 128];
        let main_right = [-0.4; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        for _ in 0..16 {
            prepared
                .processor
                .process(AudioBlock {
                    main: Some([&main_left, &main_right]),
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                })
                .unwrap();
        }
        for layer in 1..=4 {
            let capture = (72 + layer * 2) as u32;
            assert!(
                prepared
                    .processor
                    .begin_prepared_capture_staging(capture.into(), 128)
            );
            prepared
                .processor
                .process(AudioBlock {
                    main: Some([&main_left, &main_right]),
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                })
                .unwrap();
            assert_eq!(
                prepared.processor.capture_staging_status(capture.into()),
                Some(true)
            );
            let mut captured = [0.0; 256];
            assert_eq!(
                prepared.processor.copy_capture_staged_interleaved(
                    capture.into(),
                    0,
                    &mut captured,
                ),
                128
            );
            let expected = layer as f32 * 0.1;
            assert!(
                captured
                    .chunks_exact(2)
                    .all(|frame| (frame[0] - expected).abs() < 0.001
                        && (frame[1] + expected).abs() < 0.001)
            );
        }
        let saved: Value = serde_json::from_slice(&prepared.save_state().unwrap()).unwrap();
        assert_eq!(saved["signal"]["selectedCaptureSourceId"], 5);
        assert_eq!(
            saved["signal"]["captureSources"],
            document["signal"]["captureSources"]
        );
    }

    #[test]
    fn authored_four_layer_loop_records_then_feeds_rack_capture_in_native_graph() {
        let bytes =
            include_bytes!("../../../../projects/graph-workspace/authored-rack-four-layer-loops.json");
        let mut prepared = NativeProject::parse(bytes)
            .unwrap()
            .prepare_with_state(48_000.0, 128)
            .unwrap();
        let main_left = [0.2; 128];
        let main_right = [-0.3; 128];
        let zero = [0.0; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        assert!(prepared.processor.set_parameter(70_u32.into(), 0, 1.0));
        for _ in 0..4 {
            prepared
                .processor
                .process(AudioBlock {
                    main: Some([&main_left, &main_right]),
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                })
                .unwrap();
        }
        assert!(prepared.processor.set_parameter(70_u32.into(), 0, 0.0));
        assert!(prepared.processor.set_parameter(70_u32.into(), 1, 1.0));
        prepared
            .processor
            .process(AudioBlock {
                main: Some([&zero, &zero]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        assert!(
            prepared
                .processor
                .begin_prepared_capture_staging(74_u32.into(), 128)
        );
        prepared
            .processor
            .process(AudioBlock {
                main: Some([&zero, &zero]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        let mut captured = [0.0; 256];
        assert_eq!(
            prepared
                .processor
                .copy_capture_staged_interleaved(74_u32.into(), 0, &mut captured),
            128
        );
        assert!(
            captured
                .chunks_exact(2)
                .all(|frame| (frame[0] - 0.2).abs() < 1.0e-6 && (frame[1] + 0.3).abs() < 1.0e-6)
        );
        assert!(
            prepared
                .processor
                .begin_prepared_capture_staging(76_u32.into(), 128)
        );
        prepared
            .processor
            .process(AudioBlock {
                main: Some([&zero, &zero]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        assert_eq!(
            prepared
                .processor
                .copy_capture_staged_interleaved(76_u32.into(), 0, &mut captured),
            128
        );
        assert!(captured.iter().all(|sample| *sample == 0.0));
        let saved = prepared.save_state().unwrap();
        let document: Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(
            document["assets"]
                .as_array()
                .unwrap()
                .iter()
                .find(|asset| asset["nodeId"] == 70)
                .unwrap()["frames"],
            512
        );
        let mut reopened = NativeProject::parse(&saved)
            .unwrap()
            .prepare_with_state(48_000.0, 128)
            .unwrap();
        reopened
            .processor
            .process(AudioBlock {
                main: Some([&zero, &zero]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        assert!(
            reopened
                .processor
                .begin_prepared_capture_staging(74_u32.into(), 128)
        );
        reopened
            .processor
            .process(AudioBlock {
                main: Some([&zero, &zero]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        assert_eq!(
            reopened
                .processor
                .copy_capture_staged_interleaved(74_u32.into(), 0, &mut captured),
            128
        );
        assert!(
            captured
                .chunks_exact(2)
                .all(|frame| (frame[0] - 0.2).abs() < 1e-6 && (frame[1] + 0.3).abs() < 1e-6)
        );
    }

    #[test]
    fn authored_loop_asset_reopens_playing_and_feeds_rack_capture() {
        let mut document: Value = serde_json::from_slice(include_bytes!(
            "../../../../projects/graph-workspace/authored-rack-four-layer-loops.json"
        ))
        .unwrap();
        let mut pcm = Vec::new();
        for _ in 0..128 {
            pcm.extend_from_slice(&0.2_f32.to_le_bytes());
            pcm.extend_from_slice(&(-0.3_f32).to_le_bytes());
        }
        document["assets"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "nodeId": 70, "sourceRate": 48000, "frames": 128,
                "label": "Layer 1 take", "pcmF32Base64": STANDARD.encode(pcm),
            }));
        for parameter in document["signal"]["initialParameters"]
            .as_array_mut()
            .unwrap()
        {
            if parameter["nodeId"] == 70 && parameter["id"] == 1 {
                parameter["value"] = serde_json::json!(1);
            }
        }
        let mut prepared = NativeProject::parse(&serde_json::to_vec(&document).unwrap())
            .unwrap()
            .prepare_with_state(48_000.0, 128)
            .unwrap();
        assert_eq!(
            prepared.processor.plan.capture_length(70_u32.into()),
            Some(128)
        );
        let zero = [0.0; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        prepared
            .processor
            .process(AudioBlock {
                main: Some([&zero, &zero]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        assert!(
            prepared
                .processor
                .begin_prepared_capture_staging(74_u32.into(), 128)
        );
        prepared
            .processor
            .process(AudioBlock {
                main: Some([&zero, &zero]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        let mut captured = [0.0; 256];
        assert_eq!(
            prepared
                .processor
                .copy_capture_staged_interleaved(74_u32.into(), 0, &mut captured),
            128
        );
        assert!(
            captured
                .chunks_exact(2)
                .all(|frame| (frame[0] - 0.2).abs() < 1e-6 && (frame[1] + 0.3).abs() < 1e-6)
        );
    }

    #[test]
    fn retrospective_bar_timing_requires_a_bounded_complete_recipe() {
        let mut document: Value = serde_json::from_slice(include_bytes!(
            "../../../../projects/graph-workspace/retrospective-multisource.json"
        ))
        .unwrap();
        document["signal"]["captureWindowBars"] = serde_json::json!(0);
        assert!(parse(&document).is_err());
        document["signal"]["captureWindowBars"] = serde_json::json!(1);
        document["signal"]["captureTempoBpm"] = Value::Null;
        assert!(parse(&document).is_err());
        document["signal"]["captureTempoBpm"] = serde_json::json!(120);
        assert!(parse(&document).is_ok());
    }

    #[test]
    fn browser_free_capture_accepts_one_frame_and_rejects_zero_duration() {
        let mut document: Value = serde_json::from_slice(include_bytes!(
            "../../../../projects/graph-workspace/retrospective-multisource.json"
        ))
        .unwrap();
        document["signal"]["captureWindowMode"] = serde_json::json!("free");
        document["signal"]["captureWindowSeconds"] = serde_json::json!(1.0 / 48_000.0);
        parse(&document).unwrap().prepare(48_000.0, 128).unwrap();
        document["signal"]["captureWindowSeconds"] = serde_json::json!(0.0);
        assert!(parse(&document).is_err());
    }

    #[test]
    fn native_sidechain_ring_stages_to_portable_sample_and_reopens() {
        use manifold_core::capture_timing::{retrospective_frames, samples_per_bar};

        let project = NativeProject::parse(include_bytes!(
            "../../../../projects/graph-workspace/retrospective-multisource.json"
        ))
        .unwrap();
        let mut prepared = project.prepare_with_state(48_000.0, 128).unwrap();
        assert!(
            prepared
                .prepare_staged_capture_replacement(10, 5, "Sidechain take", 48_000.0, 128)
                .is_err()
        );
        let main = [0.25; 128];
        let side = [-0.5; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        let mut render = |prepared: &mut PreparedNativeProject| {
            prepared
                .processor
                .process(AudioBlock {
                    main: Some([&main, &main]),
                    sidechain: Some([&side, &side]),
                    output: [&mut left, &mut right],
                    events: &[],
                })
                .unwrap();
            assert_eq!(left, [0.0; 128], "capture roots stay silent");
            assert_eq!(right, [0.0; 128]);
        };
        for _ in 0..75 {
            render(&mut prepared);
        }
        let spb = samples_per_bar(Some(96_000.0), 48_000.0, 120.0).unwrap();
        let frames = retrospective_frames(spb, 0.1).unwrap();
        assert_eq!(frames, 9_600);
        assert!(
            prepared
                .processor
                .begin_prepared_capture_staging(10_u32.into(), frames as usize)
        );
        for _ in 0..16 {
            if prepared.processor.capture_staging_status(10_u32.into()) == Some(true) {
                break;
            }
            render(&mut prepared);
        }
        assert_eq!(
            prepared.processor.capture_staging_status(10_u32.into()),
            Some(true)
        );
        let mut replacement = prepared
            .prepare_staged_capture_replacement(10, 5, "Sidechain take", 48_000.0, 128)
            .unwrap();
        let saved = replacement.save_state().unwrap();
        let document: Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(document["signal"]["selectedCaptureNodeId"], 10);
        assert_eq!(document["signal"]["selectedCaptureSourceId"], 1);
        assert_eq!(document["signal"]["captureWindowMode"], "bars");
        assert_eq!(document["assets"][0]["frames"], 9_600);
        let encoded = document["assets"][0]["pcmF32Base64"].as_str().unwrap();
        let pcm = STANDARD.decode(encoded).unwrap();
        assert_eq!(f32::from_le_bytes(pcm[..4].try_into().unwrap()), -2.0);

        let mut reopened = NativeProject::parse(&saved)
            .unwrap()
            .prepare_with_state(48_000.0, 128)
            .unwrap();
        let note = [TimedEvent {
            offset: 0,
            node: 4_u32.into(),
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            },
        }];
        let play = |prepared: &mut PreparedNativeProject| {
            let mut l = [0.0; 128];
            let mut r = [0.0; 128];
            prepared
                .processor
                .process(AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut l, &mut r],
                    events: &note,
                })
                .unwrap();
            [l, r]
        };
        let first = play(&mut replacement);
        let second = play(&mut reopened);
        assert_eq!(first, second);
        assert!(first[0].iter().any(|sample| *sample < -0.01));
    }

    #[test]
    fn browser_region_and_granular_projects_prepare_natively() {
        for project in [
            include_bytes!("../../../../projects/graph-workspace/region-voice.json").as_slice(),
            include_bytes!("../../../../projects/graph-workspace/granular-source.json").as_slice(),
        ] {
            NativeProject::parse(project)
                .unwrap()
                .prepare(48_000.0, 128)
                .unwrap();
        }
    }

    #[test]
    fn browser_note_voice_and_sample_voice_prepare_natively() {
        for project in [
            include_bytes!("../../../../projects/graph-workspace/note-voice.json").as_slice(),
            include_bytes!("../../../../projects/graph-workspace/sample-voice.json").as_slice(),
        ] {
            NativeProject::parse(project)
                .unwrap()
                .prepare(48_000.0, 128)
                .unwrap();
        }
        let project = include_bytes!("../../../../projects/graph-workspace/note-voice.json");
        let mut processor = NativeProject::parse(project)
            .unwrap()
            .prepare(48_000.0, 128)
            .unwrap();
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        let note = TimedEvent {
            offset: 24,
            node: 4,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            },
        };
        processor
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[note],
            })
            .unwrap();
        assert_eq!(left[..24], [0.0; 24]);
        assert!(left[40..].iter().any(|sample| sample.abs() > 0.0001));
        assert_eq!(left, right);
    }

    #[test]
    fn browser_tone_texture_cv_graph_renders_natively() {
        let project = include_bytes!("../../../../projects/graph-workspace/tone-texture.json");
        let mut processor = NativeProject::parse(project)
            .unwrap()
            .prepare(48_000.0, 128)
            .unwrap();
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        processor
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        assert!(left.iter().any(|sample| sample.abs() > 0.0001));
        assert!(left.iter().all(|sample| sample.is_finite()));
        assert!(right.iter().all(|sample| sample.is_finite()));
    }

    #[test]
    fn browser_authored_lfo_output_port_survives_native_load_and_changes_audio() {
        let fixture: Value = serde_json::from_slice(include_bytes!(
            "../../../../projects/graph-workspace/tone-texture.json"
        ))
        .unwrap();
        let inverted_bytes =
            include_bytes!("../../../../projects/graph-workspace/tone-texture-inverted.json");
        let parsed = NativeProject::parse(inverted_bytes).unwrap();
        assert_eq!(parsed.graph.connections[4].output_port, 1);
        let mut normal = NativeProject::parse(&serde_json::to_vec(&fixture).unwrap())
            .unwrap()
            .prepare(48_000.0, 128)
            .unwrap();
        let mut inverted = parsed.prepare(48_000.0, 128).unwrap();
        let mut normal_left = [0.0; 128];
        let mut normal_right = [0.0; 128];
        let mut inverted_left = [0.0; 128];
        let mut inverted_right = [0.0; 128];
        for _ in 0..8 {
            normal
                .process(AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut normal_left, &mut normal_right],
                    events: &[],
                })
                .unwrap();
            inverted
                .process(AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut inverted_left, &mut inverted_right],
                    events: &[],
                })
                .unwrap();
        }
        assert!(
            normal_left
                .iter()
                .zip(inverted_left.iter())
                .any(|(a, b)| (a - b).abs() > 0.001)
        );
        assert!(inverted_left.iter().all(|sample| sample.is_finite()));
    }

    #[test]
    fn javascript_authored_graph_renders_and_roundtrips_in_native_processor() {
        let bytes = include_bytes!("../../../../projects/graph-workspace/authored-inverted-lfo.json");
        let project = NativeProject::parse(bytes).unwrap();
        assert_eq!(project.graph.connections[2].output_port, 1);
        let mut prepared = project.prepare_with_state(48_000.0, 128).unwrap();
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        prepared
            .processor
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        assert!(left.iter().any(|sample| sample.abs() > 0.001));
        assert_eq!(left, right);
        let saved = prepared.save_state().unwrap();
        let reopened = NativeProject::parse(&saved).unwrap();
        assert_eq!(reopened.graph.connections[2].output_port, 1);
    }

    #[test]
    fn authored_phase_vocoder_fft_order_is_prepared_before_native_audio() {
        let bytes =
            include_bytes!("../../../../projects/graph-workspace/authored-phase-vocoder-chain.json");
        let project = NativeProject::parse(bytes).unwrap();
        let vocoder = project
            .graph
            .nodes
            .iter()
            .find(|node| node.id == 5)
            .unwrap();
        assert!(matches!(&vocoder.kind, NodeKind::PhaseVocoder { params } if params[4] == 9.0));
        let mut prepared = project.prepare_with_state(48_000., 128).unwrap();
        let mut left = [0.; 128];
        let mut right = [0.; 128];
        for _ in 0..64 {
            prepared
                .processor
                .process(AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                })
                .unwrap();
        }
        assert!(left.iter().any(|sample| sample.abs() > 0.01));
        assert!(left.iter().all(|sample| sample.is_finite()));
        let saved = prepared.save_state().unwrap();
        let reopened = NativeProject::parse(&saved).unwrap();
        let vocoder = reopened
            .graph
            .nodes
            .iter()
            .find(|node| node.id == 5)
            .unwrap();
        assert!(matches!(&vocoder.kind, NodeKind::PhaseVocoder { params } if params[4] == 9.0));
    }

    #[test]
    fn authored_sample_voice_asset_and_event_render_in_native_graph() {
        let bytes =
            include_bytes!("../../../../projects/graph-workspace/authored-sample-voice-chain.json");
        let project = NativeProject::parse(bytes).unwrap();
        let mut prepared = project.prepare_with_state(48_000., 128).unwrap();
        assert!(prepared.processor.set_parameter(6, 0, 0.6));
        let mut left = [0.; 128];
        let mut right = [0.; 128];
        let event = manifold_core::events::TimedEvent {
            offset: 0,
            node: 4,
            kind: manifold_core::events::EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        };
        let mut peak = 0.0_f32;
        for block in 0..4 {
            let first_block_events = [event];
            prepared
                .processor
                .process(AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: if block == 0 { &first_block_events } else { &[] },
                })
                .unwrap();
            peak = peak.max(left.iter().copied().map(f32::abs).fold(0.0, f32::max));
            assert_eq!(left, right);
        }
        assert!(peak > 0.01);
    }

    #[test]
    fn one_asset_feeds_eight_authored_sample_voices_in_native_graph() {
        let bytes = include_bytes!(
            "../../../../projects/graph-workspace/authored-rack-sample-eight-voice.json"
        );
        let project = NativeProject::parse(bytes).unwrap();
        let mut prepared = project.prepare_with_state(48_000., 128).unwrap();
        let mut left = [0.; 128];
        let mut right = [0.; 128];
        let mut peak = 0.0_f32;
        for node in [4, 25] {
            let gain = node + 2;
            assert!(prepared.processor.set_parameter(gain, 0, 0.7));
            let event = manifold_core::events::TimedEvent {
                offset: 0,
                node,
                kind: manifold_core::events::EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 100,
                },
            };
            let events = [event];
            prepared
                .processor
                .process(AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &events,
                })
                .unwrap();
            peak = peak.max(left.iter().copied().map(f32::abs).fold(0.0, f32::max));
            assert_eq!(left, right);
        }
        assert!(peak > 0.01);
    }

    #[test]
    fn authored_rack_selection_two_plays_eighth_sample_voice() {
        let bytes = include_bytes!(
            "../../../../projects/graph-workspace/authored-rack-module-host-sample.json"
        );
        let project = NativeProject::parse(bytes).unwrap();
        let mut prepared = project.prepare_with_state(48_000., 128).unwrap();
        assert!(prepared.processor.set_parameter(62, 0, 0.7));
        let event = manifold_core::events::TimedEvent {
            offset: 0,
            node: 60,
            kind: manifold_core::events::EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        };
        let events = [event];
        let mut left = [0.; 128];
        let mut right = [0.; 128];
        prepared
            .processor
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut left, &mut right],
                events: &events,
            })
            .unwrap();
        assert!(left.iter().any(|sample| sample.abs() > 0.003));
        assert_eq!(left, right);
    }

    #[test]
    fn authored_rack_graph_above_64_nodes_prepares_and_renders_natively() {
        let mut document: Value = serde_json::from_slice(include_bytes!(
            "../../../../projects/graph-workspace/authored-rack-module-host-sample.json"
        ))
        .unwrap();
        let signal = document["signal"].as_object_mut().unwrap();
        signal["connections"]
            .as_array_mut()
            .unwrap()
            .retain(|edge| edge["to"] != 3);
        for id in 70..=73_u32 {
            signal["nodes"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({"id": id, "type": "gain", "a": 0.7}));
            signal["initialParameters"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({"nodeId": id, "id": 0, "value": 1.0}));
            signal["connections"].as_array_mut().unwrap().push(
                serde_json::json!({"from": if id == 70 { 64 } else { id - 1 }, "outputPort": 0,
                    "to": id, "inputPort": 0}),
            );
        }
        signal["connections"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"from": 73, "outputPort": 0,
                "to": 3, "inputPort": 0}));
        assert_eq!(signal["nodes"].as_array().unwrap().len(), 72);
        for id in 70..=73_u32 {
            document["instances"].as_array_mut().unwrap().push(
                serde_json::json!({"path": format!("/rack_host/nodes/post_{id}"),
                    "nodeId": id}),
            );
        }
        assert_eq!(document["instances"].as_array().unwrap().len(), 70);
        let bytes = serde_json::to_vec(&document).unwrap();
        let mut prepared = NativeProject::parse(&bytes)
            .unwrap()
            .prepare_with_state(48_000., 128)
            .unwrap();
        assert!(prepared.processor.set_parameter(41, 0, 0.7));
        let events = [TimedEvent {
            offset: 0,
            node: 39_u32.into(),
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        }];
        let mut left = [0.; 128];
        let mut right = [0.; 128];
        prepared
            .processor
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut left, &mut right],
                events: &events,
            })
            .unwrap();
        assert!(left.iter().any(|sample| sample.abs() > 0.003));
        assert_eq!(left, right);
    }

    #[test]
    fn replacing_rack_sample_source_rebinds_all_eight_prepared_voices() {
        let bytes = include_bytes!(
            "../../../../projects/graph-workspace/authored-rack-module-host-sample.json"
        );
        let mut original = NativeProject::parse(bytes)
            .unwrap()
            .prepare_with_state(48_000., 128)
            .unwrap();
        assert!(original.processor.set_parameter(62, 0, 0.7));
        let events = [TimedEvent {
            offset: 0,
            node: 60_u32.into(),
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        }];
        let mut left = [0.; 128];
        let mut right = [0.; 128];
        original
            .processor
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut left, &mut right],
                events: &events,
            })
            .unwrap();
        assert!(left.iter().any(|sample| sample.abs() > 0.003));

        let replacement = vec![0.0; 4_800 * 2];
        let mut updated = original
            .prepare_sample_replacement(
                39,
                &replacement,
                48_000,
                "replacement silence",
                48_000.,
                128,
            )
            .unwrap();
        assert!(updated.processor.set_parameter(62, 0, 0.7));
        updated
            .processor
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut left, &mut right],
                events: &events,
            })
            .unwrap();
        assert!(left.iter().all(|sample| *sample == 0.0));
        assert_eq!(left, right);
        let saved: Value = serde_json::from_slice(&updated.save_state().unwrap()).unwrap();
        assert_eq!(saved["assets"].as_array().unwrap().len(), 1);
        assert_eq!(saved["sampleBindings"].as_array().unwrap().len(), 7);
        assert_eq!(saved["assets"][0]["label"], "replacement silence");
    }

    #[test]
    fn authored_rack_sample_capture_source_records_host_input_natively() {
        let bytes = include_bytes!(
            "../../../../projects/graph-workspace/authored-rack-module-host-sample.json"
        );
        let mut prepared = NativeProject::parse(bytes)
            .unwrap()
            .prepare_with_state(48_000., 128)
            .unwrap();
        let main_left = [0.25; 128];
        let main_right = [-0.25; 128];
        let side_left = [0.125; 128];
        let side_right = [-0.5; 128];
        let mut left = [0.; 128];
        let mut right = [0.; 128];
        for _ in 0..2 {
            prepared
                .processor
                .process(AudioBlock {
                    main: Some([&main_left, &main_right]),
                    sidechain: Some([&side_left, &side_right]),
                    output: [&mut left, &mut right],
                    events: &[],
                })
                .unwrap();
        }
        assert_eq!(
            prepared
                .processor
                .retrospective_cursor(65_u32.into())
                .unwrap()
                .0,
            256
        );
        assert!(
            prepared
                .processor
                .begin_prepared_capture_staging(65_u32.into(), 128)
        );
        assert_eq!(
            prepared
                .processor
                .retrospective_cursor(68_u32.into())
                .unwrap()
                .0,
            256
        );
        assert!(
            prepared
                .processor
                .begin_prepared_capture_staging(68_u32.into(), 128)
        );
        prepared
            .processor
            .process(AudioBlock {
                main: Some([&main_left, &main_right]),
                sidechain: Some([&side_left, &side_right]),
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        assert_eq!(
            prepared.processor.capture_staging_status(65_u32.into()),
            Some(true)
        );
        let mut captured = [0.; 256];
        assert_eq!(
            prepared
                .processor
                .copy_capture_staged_interleaved(65_u32.into(), 0, &mut captured,),
            128
        );
        assert!(captured.chunks_exact(2).all(|frame| frame == [0.25, -0.25]));
        assert_eq!(
            prepared.processor.capture_staging_status(68_u32.into()),
            Some(true)
        );
        assert_eq!(
            prepared
                .processor
                .copy_capture_staged_interleaved(68_u32.into(), 0, &mut captured),
            128
        );
        assert!(captured.chunks_exact(2).all(|frame| frame == [0.125, -0.5]));
        assert!(left.iter().all(|sample| *sample == 0.));
        assert!(right.iter().all(|sample| *sample == 0.));
    }

    #[test]
    fn authored_rack_capture_publishes_one_source_to_eight_native_voices() {
        let bytes = include_bytes!(
            "../../../../projects/graph-workspace/authored-rack-module-host-sample.json"
        );
        let mut recording = NativeProject::parse(bytes)
            .unwrap()
            .prepare_with_state(48_000., 128)
            .unwrap();
        let main_left = [0.3; 128];
        let main_right = [-0.2; 128];
        let mut left = [0.; 128];
        let mut right = [0.; 128];
        for _ in 0..2 {
            recording
                .processor
                .process(AudioBlock {
                    main: Some([&main_left, &main_right]),
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                })
                .unwrap();
        }
        assert!(
            recording
                .processor
                .begin_prepared_capture_staging(65_u32.into(), 128)
        );
        recording
            .processor
            .process(AudioBlock {
                main: Some([&main_left, &main_right]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        assert_eq!(
            recording.processor.capture_staging_status(65_u32.into()),
            Some(true)
        );
        let mut captured = recording
            .prepare_staged_capture_replacement(65, 39, "Rack input take", 48_000., 128)
            .unwrap();
        assert!(captured.processor.set_parameter(62, 0, 0.7));
        let events = [TimedEvent {
            offset: 0,
            node: 60_u32.into(),
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        }];
        captured
            .processor
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut left, &mut right],
                events: &events,
            })
            .unwrap();
        assert!(left.iter().any(|sample| sample.abs() > 0.003));
        assert!(right.iter().any(|sample| sample.abs() > 0.003));
        let saved: Value = serde_json::from_slice(&captured.save_state().unwrap()).unwrap();
        assert_eq!(saved["signal"]["selectedCaptureNodeId"], 65);
        assert_eq!(saved["signal"]["selectedCaptureSourceId"], 0);
        assert_eq!(saved["assets"].as_array().unwrap().len(), 1);
        assert_eq!(saved["assets"][0]["frames"], 128);
        assert_eq!(saved["assets"][0]["label"], "Rack input take");
        assert_eq!(saved["sampleBindings"].as_array().unwrap().len(), 7);
    }

    #[test]
    fn javascript_forked_graph_changes_native_audio_and_preserves_port_on_save() {
        let original =
            include_bytes!("../../../../projects/graph-workspace/tone-texture-inverted.json");
        let fork = include_bytes!("../../../../projects/graph-workspace/forked-tone-texture.json");
        let render = |bytes: &[u8]| {
            let mut prepared = NativeProject::parse(bytes)
                .unwrap()
                .prepare_with_state(48_000., 128)
                .unwrap();
            let mut left = [0.; 128];
            let mut right = [0.; 128];
            prepared
                .processor
                .process(AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                })
                .unwrap();
            (left, prepared)
        };
        let (old_audio, _) = render(original);
        let (new_audio, mut prepared) = render(fork);
        assert!(new_audio.iter().all(|sample| sample.is_finite()));
        assert!(
            old_audio
                .iter()
                .zip(new_audio.iter())
                .any(|(old, new)| (old - new).abs() > 0.001)
        );
        let saved = prepared.save_state().unwrap();
        let saved: Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(
            saved["signal"]["connections"]
                .as_array()
                .unwrap()
                .iter()
                .find(|edge| edge["from"] == 9)
                .unwrap()["outputPort"],
            2
        );
    }

    #[test]
    fn javascript_authored_distortion_renders_and_saves_in_native() {
        let bytes = include_bytes!("../../../../projects/graph-workspace/authored-distortion.json");
        let mut dry: Value = serde_json::from_slice(bytes).unwrap();
        dry["signal"]["nodes"]
            .as_array_mut()
            .unwrap()
            .retain(|node| node["id"] != 5);
        dry["signal"]["initialParameters"]
            .as_array_mut()
            .unwrap()
            .retain(|parameter| parameter["nodeId"] != 5);
        dry["signal"]["connections"] = json!([
            { "from": 4, "outputPort": 0, "to": 3, "inputPort": 0 }
        ]);
        let render = |project: &[u8]| {
            let mut prepared = NativeProject::parse(project)
                .unwrap()
                .prepare_with_state(48_000., 128)
                .unwrap();
            let mut left = [0.; 128];
            let mut right = [0.; 128];
            prepared
                .processor
                .process(AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                })
                .unwrap();
            (left, prepared)
        };
        let (dry_audio, _) = render(&serde_json::to_vec(&dry).unwrap());
        let (wet_audio, mut prepared) = render(bytes);
        assert!(wet_audio.iter().all(|sample| sample.is_finite()));
        assert!(
            wet_audio
                .iter()
                .zip(dry_audio.iter())
                .any(|(wet, dry)| (wet - dry).abs() > 0.001)
        );
        let saved = prepared.save_state().unwrap();
        let saved: Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(saved["signal"]["nodes"][3]["type"], "distortion");
    }

    #[test]
    fn authored_graphs_reset_to_fresh_audio_without_losing_controls() {
        let note_project = include_bytes!("../../../../projects/graph-workspace/note-voice.json");
        let mut note = NativeProject::parse(note_project)
            .unwrap()
            .prepare(48_000.0, 128)
            .unwrap();
        let mut fresh_note = NativeProject::parse(note_project)
            .unwrap()
            .prepare(48_000.0, 128)
            .unwrap();
        let on = TimedEvent {
            offset: 0,
            node: 4,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            },
        };
        let render = |processor: &mut NativeProcessor, events: &[TimedEvent]| {
            let mut left = [0.0; 128];
            let mut right = [0.0; 128];
            processor
                .process(AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events,
                })
                .unwrap();
            (left, right)
        };
        for _ in 0..8 {
            assert!(
                render(&mut note, &[on])
                    .0
                    .iter()
                    .any(|value| value.abs() > 0.0)
            );
        }
        let controls = note.current_parameter_values().to_vec();
        note.reset_processing();
        assert_eq!(note.current_parameter_values(), controls);
        assert_eq!(render(&mut note, &[]), ([0.0; 128], [0.0; 128]));
        assert_eq!(render(&mut note, &[on]), render(&mut fresh_note, &[on]));
        note.reset_processing();
        fresh_note.reset_processing();
        assert_eq!(render(&mut note, &[on]), render(&mut fresh_note, &[on]));

        let tone_project = include_bytes!("../../../../projects/graph-workspace/tone-texture.json");
        let mut tone = NativeProject::parse(tone_project)
            .unwrap()
            .prepare(48_000.0, 128)
            .unwrap();
        let mut fresh_tone = NativeProject::parse(tone_project)
            .unwrap()
            .prepare(48_000.0, 128)
            .unwrap();
        for _ in 0..8 {
            render(&mut tone, &[]);
        }
        let controls = tone.current_parameter_values().to_vec();
        tone.reset_processing();
        assert_eq!(tone.current_parameter_values(), controls);
        assert_eq!(render(&mut tone, &[]), render(&mut fresh_tone, &[]));

        let sample_project = include_bytes!("../../../../projects/graph-workspace/sample-voice.json");
        let mut sample = NativeProject::parse(sample_project)
            .unwrap()
            .prepare(48_000.0, 128)
            .unwrap();
        let mut fresh_sample = NativeProject::parse(sample_project)
            .unwrap()
            .prepare(48_000.0, 128)
            .unwrap();
        let pcm: Vec<f32> = (0..4096)
            .map(|index| ((index / 2) as f32 * 0.01).sin() * 0.5)
            .collect();
        assert!(sample.load_sample_stereo(5, pcm.clone(), 48_000.0));
        assert!(fresh_sample.load_sample_stereo(5, pcm, 48_000.0));
        for _ in 0..8 {
            render(&mut sample, &[on]);
        }
        sample.reset_processing();
        assert_eq!(render(&mut sample, &[]), ([0.0; 128], [0.0; 128]));
        assert_eq!(render(&mut sample, &[on]), render(&mut fresh_sample, &[on]));

        let main_project = include_bytes!("../../../../projects/graph-workspace/main-bank.json");
        let mut main = NativeProject::parse(main_project)
            .unwrap()
            .prepare(48_000.0, 128)
            .unwrap();
        let mut fresh_main = NativeProject::parse(main_project)
            .unwrap()
            .prepare(48_000.0, 128)
            .unwrap();
        for _ in 0..8 {
            render(&mut main, &[on]);
        }
        main.reset_processing();
        assert_eq!(render(&mut main, &[]), ([0.0; 128], [0.0; 128]));
        assert_eq!(render(&mut main, &[on]), render(&mut fresh_main, &[on]));
    }

    #[test]
    fn browser_main_bank_restores_both_partial_targets_and_renders_note() {
        let project = include_bytes!("../../../../projects/graph-workspace/main-bank.json");
        let mut processor = NativeProject::parse(project)
            .unwrap()
            .prepare(48_000.0, 128)
            .unwrap();
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        let note = TimedEvent {
            offset: 24,
            node: 4,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            },
        };
        let note_event = [note];
        let mut audible = false;
        for block in 0..16 {
            processor
                .process(AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: if block == 0 { &note_event } else { &[] },
                })
                .unwrap();
            if block == 0 {
                assert_eq!(left[..24], [0.0; 24]);
            }
            audible |= left.iter().any(|sample| sample.abs() > 0.0001);
            assert!(left.iter().all(|sample| sample.is_finite()));
            assert!(right.iter().all(|sample| sample.is_finite()));
        }
        assert!(audible);
    }

    #[test]
    fn main_bank_rejects_missing_or_invalid_spectral_state() {
        let source = include_bytes!("../../../../projects/graph-workspace/main-bank.json");
        let mut bundle: Value = serde_json::from_slice(source).unwrap();
        bundle["targets"].as_array_mut().unwrap().pop();
        assert!(matches!(
            parse(&bundle),
            Err(ProjectError::Invalid("missing Main targets"))
        ));
        let mut bundle: Value = serde_json::from_slice(source).unwrap();
        bundle["targets"][0]["values"][0] = json!(25_000);
        assert!(matches!(
            parse(&bundle),
            Err(ProjectError::Invalid("number range"))
        ));
        let mut bundle: Value = serde_json::from_slice(source).unwrap();
        bundle["temporal"] = json!([{}]);
        assert!(matches!(parse(&bundle), Err(ProjectError::Invalid(_))));
    }

    #[test]
    fn main_bank_embedded_sample_restores_sample_voice_route() {
        let source = include_bytes!("../../../../projects/graph-workspace/main-bank.json");
        let mut bundle: Value = serde_json::from_slice(source).unwrap();
        let pcm: Vec<f32> = (0..4800)
            .flat_map(|i| {
                let sample = (i as f32 * std::f32::consts::TAU * 330.0 / 48_000.0).sin() * 0.8;
                [sample, sample]
            })
            .collect();
        let bytes: Vec<u8> = pcm.iter().flat_map(|sample| sample.to_le_bytes()).collect();
        bundle["assets"] = json!([{ "nodeId": 5, "sourceRate": 48000, "frames": 4800,
            "label": "Main source", "pcmF32Base64": STANDARD.encode(bytes) }]);
        bundle["signal"]["initialParameters"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|entry| entry["nodeId"] == 5 && entry["id"] == 1)
            .unwrap()["value"] = json!(1);
        let mut processor = parse(&bundle).unwrap().prepare(48_000.0, 128).unwrap();
        let note = TimedEvent {
            offset: 0,
            node: 4,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            },
        };
        let mut audible = false;
        for block in 0..32 {
            let mut left = [0.0; 128];
            let mut right = [0.0; 128];
            let events: &[TimedEvent] = if block == 0 {
                std::slice::from_ref(&note)
            } else {
                &[]
            };
            processor
                .process(AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events,
                })
                .unwrap();
            audible |= left.iter().any(|sample| sample.abs() > 0.0001);
            assert!(left.iter().all(|sample| sample.is_finite()));
        }
        assert!(audible);
    }

    #[test]
    fn main_bank_temporal_recipe_analyzes_embedded_pcm_before_prepare() {
        let source = include_bytes!("../../../../projects/graph-workspace/main-bank.json");
        let mut bundle: Value = serde_json::from_slice(source).unwrap();
        let pcm: Vec<f32> = (0..8192)
            .flat_map(|i| {
                let sample = (i as f32 * std::f32::consts::TAU * 330.0 / 48_000.0).sin() * 0.8;
                [sample, sample]
            })
            .collect();
        let bytes: Vec<u8> = pcm.iter().flat_map(|sample| sample.to_le_bytes()).collect();
        bundle["assets"] = json!([{ "nodeId": 5, "sourceRate": 48000, "frames": 8192,
            "label": "moving Main source", "pcmF32Base64": STANDARD.encode(bytes) }]);
        bundle["temporal"] = json!([{ "nodeId": 5, "mode": 1, "speed": 1,
            "smooth": 0, "contrast": 1,
            "recipe": [0, 8, 0, 0, 0.5, 0, 0, 0.7, 2, 0, 0] }]);
        let mut processor = parse(&bundle).unwrap().prepare(48_000.0, 128).unwrap();
        let note = TimedEvent {
            offset: 16,
            node: 4,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            },
        };
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        processor
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[note],
            })
            .unwrap();
        assert_eq!(left[..16], [0.0; 16]);
        assert!(left[32..].iter().any(|sample| sample.abs() > 0.0001));
        let mut invalid = bundle;
        invalid["temporal"][0]["recipe"][1] = json!(7);
        assert!(matches!(
            parse(&invalid),
            Err(ProjectError::Invalid("temporal recipe values"))
        ));
        invalid["temporal"][0]["recipe"][1] = json!(8);
        invalid.as_object_mut().unwrap().remove("assets");
        assert!(matches!(
            parse(&invalid),
            Err(ProjectError::Invalid("temporal node"))
        ));
    }

    #[test]
    fn saved_host_state_reopens_edited_controls_and_keeps_project_content() {
        let mut bundle = fixture();
        bundle["hostBindings"] = json!([{ "slot": 77, "nodeId": 9, "id": 0 }]);
        let mut prepared = parse(&bundle)
            .unwrap()
            .prepare_with_state(48_000.0, 128)
            .unwrap();
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        let main = [1.0; 128];
        let slot = HOST_SLOT_BASE + 77;
        prepared
            .processor
            .process_host_automated(
                AudioBlock {
                    main: Some([&main, &main]),
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                },
                &[TimedAutomation {
                    offset: 40,
                    id: u64::from(slot),
                    normalized: 0.5,
                }],
            )
            .unwrap();
        assert!((left[39] - 0.25).abs() < 0.001);
        assert!(left[127] > left[39]);
        assert!(!prepared.processor.set_parameter(9, 0, 9.0));
        let saved = prepared.save_state().unwrap();
        let saved_value: Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(saved_value["hostBindings"][0]["slot"], 77);
        assert_eq!(saved_value["signal"]["sidechainSource"], "oscillator");
        assert_eq!(
            saved_value["signal"]["initialParameters"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["nodeId"] == 9 && entry["id"] == 0)
                .unwrap()["value"],
            4.0
        );
        let mut reopened = NativeProject::parse(&saved)
            .unwrap()
            .prepare_with_state(48_000.0, 128)
            .unwrap();
        assert_eq!(reopened.processor.bound_graph_parameter(77), Some(crate::parameters::graph_parameter_id(9, 0)));
        reopened
            .processor
            .process(AudioBlock {
                main: Some([&main, &main]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        assert!((left[127] - 4.0).abs() < 0.001);
    }

    #[test]
    fn saved_main_state_retains_source_targets_and_temporal_recipe() {
        let mut bundle: Value = serde_json::from_slice(include_bytes!(
            "../../../../projects/graph-workspace/main-bank.json"
        ))
        .unwrap();
        let pcm: Vec<f32> = (0..8192)
            .flat_map(|i| {
                let sample = (i as f32 * std::f32::consts::TAU * 330.0 / 48_000.0).sin() * 0.8;
                [sample, sample]
            })
            .collect();
        let bytes: Vec<u8> = pcm.iter().flat_map(|sample| sample.to_le_bytes()).collect();
        bundle["assets"] = json!([{ "nodeId": 5, "sourceRate": 48000, "frames": 8192,
            "label": "Main source", "pcmF32Base64": STANDARD.encode(bytes) }]);
        bundle["temporal"] = json!([{ "nodeId": 5, "mode": 1, "speed": 2,
            "smooth": 0, "contrast": 1,
            "recipe": [0, 8, 0, 0, 0.5, 0, 0, 0.7, 2, 0, 0] }]);
        let mut prepared = parse(&bundle)
            .unwrap()
            .prepare_with_state(48_000.0, 128)
            .unwrap();
        assert!(prepared.processor.set_parameter(5, 1, 0.6));
        let saved = prepared.save_state().unwrap();
        let saved_value: Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(saved_value["assets"], bundle["assets"]);
        assert_eq!(saved_value["targets"], bundle["targets"]);
        assert_eq!(saved_value["temporal"], bundle["temporal"]);
        let saved_level = saved_value["signal"]["initialParameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["nodeId"] == 5 && entry["id"] == 1)
            .unwrap()["value"]
            .as_f64()
            .unwrap();
        assert!((saved_level - 0.6).abs() < 1e-6);
        NativeProject::parse(&saved)
            .unwrap()
            .prepare(48_000.0, 128)
            .unwrap();
        let replacement: Vec<f32> = (0..8192)
            .flat_map(|i| {
                let sample = (i as f32 * std::f32::consts::TAU * 660.0 / 48_000.0).sin() * 0.8;
                [sample, sample]
            })
            .collect();
        let next = prepared
            .prepare_sample_replacement(5, &replacement, 48_000, "new Main source", 48_000.0, 128)
            .unwrap();
        let _old = prepared.publish_replacement(next);
        let updated: Value = serde_json::from_slice(&prepared.save_state().unwrap()).unwrap();
        assert_eq!(updated["assets"][0]["label"], "new Main source");
        assert_ne!(
            updated["assets"][0]["pcmF32Base64"],
            bundle["assets"][0]["pcmF32Base64"]
        );
        assert_eq!(updated["temporal"], bundle["temporal"]);
        let recipe = [0.0, 8.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.7, 2.0, 0.0, 0.0];
        let mut invalid = recipe;
        invalid[1] = 7.0;
        assert!(matches!(
            prepared.prepare_temporal_replacement(5, 1, 1.0, 0.2, 1.0, invalid, 48_000.0, 128),
            Err(ProjectError::Invalid("temporal recipe values"))
        ));
        let next = prepared
            .prepare_temporal_replacement(5, 1, 1.0, 0.2, 1.0, recipe, 48_000.0, 128)
            .unwrap();
        let _old = prepared.publish_replacement(next);
        let saved: Value = serde_json::from_slice(&prepared.save_state().unwrap()).unwrap();
        assert_eq!(saved["temporal"][0]["speed"], 1.0);
        assert_eq!(saved["assets"][0]["label"], "new Main source");
    }

    #[test]
    fn prepared_sample_replacement_publishes_only_after_validation() {
        let source = include_bytes!("../../../../projects/graph-workspace/sample-voice.json");
        let mut active = NativeProject::parse(source)
            .unwrap()
            .prepare_with_state(48_000.0, 128)
            .unwrap();
        assert!(matches!(
            active.prepare_sample_replacement(5, &[f32::NAN, 0.0], 48_000, "bad", 48_000.0, 128),
            Err(ProjectError::Invalid("replacement sample"))
        ));
        let pcm: Vec<f32> = (0..4096)
            .flat_map(|i| {
                let value = (i as f32 * std::f32::consts::TAU * 220.0 / 48_000.0).sin() * 0.5;
                [value, value]
            })
            .collect();
        let next = active
            .prepare_sample_replacement(5, &pcm, 48_000, "new source", 48_000.0, 128)
            .unwrap();
        let old = active.publish_replacement(next);
        assert!(old.document.get("assets").is_none());
        let saved: Value = serde_json::from_slice(&active.save_state().unwrap()).unwrap();
        assert_eq!(saved["assets"][0]["label"], "new source");
        assert_eq!(saved["assets"][0]["frames"], 4096);
        let note = [TimedEvent {
            offset: 16,
            node: 4,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            },
        }];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        active
            .processor
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut left, &mut right],
                events: &note,
            })
            .unwrap();
        assert!(left[16..].iter().any(|sample| sample.abs() > 0.0001));
        NativeProject::parse(&serde_json::to_vec(&saved).unwrap())
            .unwrap()
            .prepare(48_000.0, 128)
            .unwrap();
    }

    #[test]
    fn prepared_main_target_replacement_changes_audio_and_saved_state() {
        let mut bundle: Value = serde_json::from_slice(include_bytes!(
            "../../../../projects/graph-workspace/main-bank.json"
        ))
        .unwrap();
        bundle["signal"]["initialParameters"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|entry| entry["nodeId"] == 5 && entry["id"] == 6)
            .unwrap()["value"] = json!(4);
        bundle["signal"]["initialParameters"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|entry| entry["nodeId"] == 5 && entry["id"] == 19)
            .unwrap()["value"] = json!(0);
        let mut active = parse(&bundle)
            .unwrap()
            .prepare_with_state(48_000.0, 128)
            .unwrap();
        let mut target = PartialSet {
            fundamental: 1.0,
            count: 1,
            ..PartialSet::default()
        };
        target.partials[0] = Partial {
            frequency: 1.0,
            amplitude: 0.03,
            phase: 0.0,
            decay_rate: 0.0,
        };
        let next = active
            .prepare_target_replacement(5, 0, &target, 48_000.0, 128)
            .unwrap();
        let mut old = active.publish_replacement(next);
        let saved: Value = serde_json::from_slice(&active.save_state().unwrap()).unwrap();
        assert_eq!(saved["targets"][0]["values"].as_array().unwrap().len(), 4);
        assert!((saved["targets"][0]["values"][1].as_f64().unwrap() - 0.03).abs() < 1e-6);
        NativeProject::parse(&serde_json::to_vec(&saved).unwrap())
            .unwrap()
            .prepare(48_000.0, 128)
            .unwrap();
        let note = [TimedEvent {
            offset: 16,
            node: 4,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            },
        }];
        let mut difference: f32 = 0.0;
        for block in 0..16 {
            let mut previous = [0.0; 128];
            let mut previous_right = [0.0; 128];
            let mut current = [0.0; 128];
            let mut current_right = [0.0; 128];
            let events: &[TimedEvent] = if block == 0 { &note } else { &[] };
            old.processor
                .process(AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut previous, &mut previous_right],
                    events,
                })
                .unwrap();
            active
                .processor
                .process(AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut current, &mut current_right],
                    events,
                })
                .unwrap();
            for (before, after) in previous.iter().zip(current.iter()) {
                difference = difference.max((before - after).abs());
            }
        }
        assert!(
            difference > 0.001,
            "target replacement should change Main audio"
        );
    }

    #[test]
    fn restored_region_and_granular_assets_render_audio() {
        let pcm: Vec<f32> = (0..4800)
            .flat_map(|i| {
                let sample = (i as f32 * std::f32::consts::TAU * 330.0 / 48_000.0).sin() * 0.7;
                [sample, sample]
            })
            .collect();
        let bytes: Vec<u8> = pcm.iter().flat_map(|sample| sample.to_le_bytes()).collect();
        for (document, note) in [
            (
                include_bytes!("../../../../projects/graph-workspace/region-voice.json").as_slice(),
                true,
            ),
            (
                include_bytes!("../../../../projects/graph-workspace/granular-source.json").as_slice(),
                false,
            ),
        ] {
            let mut bundle: Value = serde_json::from_slice(document).unwrap();
            bundle["assets"] = json!([{ "nodeId": 5, "sourceRate": 48000, "frames": 4800,
                "label": "restored sine", "pcmF32Base64": STANDARD.encode(&bytes) }]);
            let mut processor = parse(&bundle).unwrap().prepare(48_000.0, 128).unwrap();
            let event = TimedEvent {
                offset: 24,
                node: 4,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 127,
                },
            };
            let note_event = [event];
            let mut audible = false;
            for block in 0..32 {
                let mut left = [0.0; 128];
                let mut right = [0.0; 128];
                processor
                    .process(AudioBlock {
                        main: None,
                        sidechain: None,
                        output: [&mut left, &mut right],
                        events: if note && block == 0 { &note_event } else { &[] },
                    })
                    .unwrap();
                audible |= left.iter().any(|sample| sample.abs() > 0.0001);
                assert!(left.iter().all(|sample| sample.is_finite()));
                assert_eq!(left, right);
            }
            assert!(audible, "restored source should sound");
        }
    }

    #[test]
    fn host_ids_and_normalization_are_stable_across_parameter_order() {
        let bundle = fixture();
        let project = parse(&bundle).unwrap();
        let gain = project
            .host_parameters()
            .iter()
            .find(|p| p.node == 9)
            .unwrap();
        assert_eq!(gain.id, crate::parameters::graph_parameter_id(9, 0));
        assert_eq!(gain.initial, 0.25);
        assert_eq!(gain.from_normalized(0.5), Some(4.0));
        assert_eq!(gain.to_normalized(4.0), Some(0.5));
        assert_eq!(gain.to_normalized(1.0), Some(0.125));
        let mut shuffled = bundle;
        shuffled["signal"]["initialParameters"]
            .as_array_mut()
            .unwrap()
            .reverse();
        let other = parse(&shuffled).unwrap();
        assert!(
            other
                .host_parameters()
                .iter()
                .any(|p| p.id == gain.id && p.node == gain.node)
        );
        let slot = project
            .host_bindings()
            .iter()
            .find(|binding| binding.graph_parameter == gain.id)
            .unwrap()
            .slot;
        let other_slot = other
            .host_bindings()
            .iter()
            .find(|binding| binding.graph_parameter == gain.id)
            .unwrap()
            .slot;
        assert_eq!(slot, other_slot);
    }

    #[test]
    fn explicit_fixed_slot_drives_graph_gain_and_rejects_duplicates() {
        let mut bundle = fixture();
        bundle["hostBindings"] = json!([{ "slot": 7, "nodeId": 9, "id": 0 }]);
        let mut processor = parse(&bundle).unwrap().prepare(48_000.0, 128).unwrap();
        assert_eq!(processor.bound_graph_parameter(7), Some(crate::parameters::graph_parameter_id(9, 0)));
        assert_eq!(processor.bound_graph_parameter(127), None);
        let main = [1.0; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        processor
            .process_host_automated(
                AudioBlock {
                    main: Some([&main, &main]),
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                },
                &[TimedAutomation {
                    offset: 64,
                    id: u64::from(HOST_SLOT_BASE + 7),
                    normalized: 0.5,
                }],
            )
            .unwrap();
        assert!(
            left[..64]
                .iter()
                .all(|value| (*value - 0.25).abs() < 0.0001)
        );
        assert!(left[127] > left[64]);
        let mut invalid = bundle;
        invalid["hostBindings"] = json!([{ "slot": 7, "nodeId": 9, "id": 0 },
            { "slot": 7, "nodeId": 5, "id": 0 }]);
        assert!(matches!(
            parse(&invalid),
            Err(ProjectError::Invalid("host binding target"))
        ));
    }

    #[test]
    fn automation_changes_gain_after_exact_offset_and_rejects_bad_queues() {
        let mut processor = parse(&fixture()).unwrap().prepare(48_000.0, 128).unwrap();
        let main = [1.0; 128];
        let mut left = [9.0; 128];
        let mut right = [9.0; 128];
        let point = TimedAutomation {
            offset: 64,
            id: crate::parameters::graph_parameter_id(9, 0),
            normalized: 0.5,
        };
        processor
            .process_automated(
                AudioBlock {
                    main: Some([&main, &main]),
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[],
                },
                &[point],
            )
            .unwrap();
        assert!(left[..64].iter().all(|v| (*v - 0.25).abs() < 0.0001));
        assert!(left[64] > 0.25 && left[127] > left[64]);
        assert_eq!(left, right);
        left.fill(9.0);
        let bad = TimedEvent {
            offset: 100,
            node: 999,
            kind: EventKind::AllNotesOff,
        };
        assert_eq!(
            processor.process_automated(
                AudioBlock {
                    main: Some([&main, &main]),
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[bad]
                },
                &[point]
            ),
            Err(NativeError::Event(
                manifold_core::events::EventError::UnknownTarget
            ))
        );
        assert_eq!(left, [9.0; 128]);
        let mut empty_left = [];
        let mut empty_right = [];
        processor
            .process_automated(
                AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut empty_left, &mut empty_right],
                    events: &[],
                },
                &[TimedAutomation {
                    offset: 0,
                    id: crate::parameters::graph_parameter_id(9, 0),
                    normalized: 0.0,
                }],
            )
            .unwrap();
        processor
            .process(AudioBlock {
                main: Some([&main, &main]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        assert!(left[127] < left[0]);
        left.fill(9.0);
        let unknown = TimedAutomation { id: 999, ..point };
        assert_eq!(
            processor.process_automated(
                AudioBlock {
                    main: Some([&main, &main]),
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[]
                },
                &[unknown]
            ),
            Err(NativeError::Automation(AutomationError::UnknownParameter))
        );
        assert_eq!(left, [9.0; 128]);
    }

    #[test]
    fn browser_pcm_asset_restores_and_plays_through_midi() {
        let mut bundle = fixture();
        let pcm: Vec<f32> = (0..4800)
            .flat_map(|i| {
                let sample = (i as f32 * std::f32::consts::TAU * 440.0 / 48_000.0).sin() * 0.8;
                [sample, sample]
            })
            .collect();
        let bytes: Vec<u8> = pcm.iter().flat_map(|v| v.to_le_bytes()).collect();
        bundle["assets"] = json!([{ "nodeId": 5, "sourceRate": 48000, "frames": 4800,
            "label": "native restore test", "pcmF32Base64": STANDARD.encode(bytes) }]);
        let mut processor = parse(&bundle).unwrap().prepare(48_000.0, 128).unwrap();
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        let note = TimedEvent {
            offset: 24,
            node: 4,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            },
        };
        processor
            .process_automated(
                AudioBlock {
                    main: None,
                    sidechain: None,
                    output: [&mut left, &mut right],
                    events: &[note],
                },
                &[TimedAutomation {
                    offset: 12,
                    id: crate::parameters::graph_parameter_id(9, 0),
                    normalized: 0.5,
                }],
            )
            .unwrap();
        assert!(left[..24].iter().all(|v| *v == 0.0));
        assert!(left[30..].iter().any(|v| v.abs() > 0.01));
        assert_eq!(left, right);
    }

    #[test]
    fn malformed_or_unrestorable_state_is_rejected() {
        let mut bundle = fixture();
        bundle["schemaVersion"] = json!(2);
        assert!(matches!(
            parse(&bundle),
            Err(ProjectError::Invalid("project version"))
        ));
        let mut bundle = fixture();
        bundle["targets"] = json!([{}]);
        assert!(matches!(parse(&bundle), Err(ProjectError::Invalid(_))));
        let mut bundle = fixture();
        bundle["signal"]["nodes"][3]["type"] = json!("unavailable-node");
        assert!(matches!(
            parse(&bundle),
            Err(ProjectError::UnsupportedNode(_))
        ));
        let mut bundle = fixture();
        bundle["signal"]["initialParameters"][0]["value"] = json!(999);
        assert!(matches!(
            parse(&bundle),
            Err(ProjectError::Invalid("number range"))
        ));
        let mut bundle = fixture();
        bundle["signal"]["initialParameters"]
            .as_array_mut()
            .unwrap()
            .pop();
        assert!(matches!(
            parse(&bundle),
            Err(ProjectError::Invalid("missing parameter"))
        ));
        let mut bundle = fixture();
        bundle["assets"] = json!([{ "nodeId": 5, "sourceRate": 48000, "frames": 1,
            "label": "bad", "pcmF32Base64": STANDARD.encode([0xff; 8]) }]);
        assert!(matches!(
            parse(&bundle),
            Err(ProjectError::Invalid("PCM sample"))
        ));
    }
