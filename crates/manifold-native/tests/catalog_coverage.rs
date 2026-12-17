use manifold_core::{
    events::{EventKind, TimedEvent},
    graph::SignalKind,
    node_catalog::workspace_type,
    parameter_catalog::workspace_parameters,
};
use manifold_native::project::NativeProject;
use serde_json::json;

// Exercise the authorable contract through the native document reader, prepared
// engine and live controls. In particular, parameter IDs need not be contiguous.
#[test]
fn expanded_catalog_prepares_wires_and_processes_real_audio_and_midi() {
    for id in [
        "compressor",
        "limiter",
        "stereo-delay",
        "phaser",
        "chorus",
        "reverb",
        "multitap-delay",
        "transient-shaper",
        "bit-crusher",
        "three-band-eq",
        "formant-filter",
        "resonator",
        "reverse-delay",
        "stutter",
        "pitch-shifter",
        "shimmer",
        "spectrum-analyzer",
        "fft-spectrum",
        "envelope-follower",
        "envelope-control",
        "midi-note-filter",
        "midi-scale-quantizer",
        "midi-velocity-mapper",
        "midi-arpeggiator",
        "constant",
        "linear-blend",
        "slew-audio",
        "phrase-gain",
    ] {
        let spec = workspace_type(id).unwrap();
        let kind = spec
            .node_kind(
                spec.a as f32,
                spec.b as f32,
                manifold_native::packs::official_registry(),
            )
            .unwrap();
        let mut authored = json!({"id":4,"type":id});
        if spec.arg_count > 0 {
            authored["a"] = json!(spec.a);
        }
        if spec.arg_count > 1 {
            authored["b"] = json!(spec.b);
        }
        let mut nodes = vec![
            json!({"id":1,"type":"input.raw"}),
            json!({"id":3,"type":"output"}),
            authored,
        ];
        let edge = |from, to, input| json!({"from":from,"to":to,"inputPort":input,"outputPort":0});
        let mut connections = vec![];
        let mut midi = false;
        // One shared LFO feeds every control input, including the parameter
        // ports that follow the signal ports; one MIDI input feeds MIDI ports.
        let mut lfo = false;
        let mut partials = false;
        let mut ambisonics = false;
        for port in 0..kind.input_port_count() {
            let from = match kind.input_port_signal(port).unwrap() {
                SignalKind::Audio => 1,
                SignalKind::Control => {
                    if !lfo {
                        nodes.push(json!({"id":10,"type":"lfo","a":2}));
                        lfo = true;
                    }
                    10
                }
                SignalKind::Midi => {
                    if !midi {
                        nodes.push(json!({"id":11,"type":"midi-input"}));
                    }
                    midi = true;
                    11
                }
                SignalKind::Partials => {
                    if !partials {
                        nodes.push(json!({"id":13,"type":"partial-set"}));
                        partials = true;
                    }
                    13
                }
                SignalKind::Ambisonics => {
                    if !ambisonics {
                        nodes.push(json!({"id":14,"type":"foa-encoder"}));
                        connections.push(edge(1, 14, 0));
                        ambisonics = true;
                    }
                    14
                }
            };
            connections.push(edge(from, 4, port));
        }
        match kind.output_port_signal(0).unwrap() {
            SignalKind::Audio => connections.push(edge(4, 3, 0)),
            SignalKind::Partials => {
                // A partial set is heard through a sine bank's partials input.
                nodes.push(json!({"id":12,"type":"sine-bank"}));
                connections.extend([edge(4, 12, 1), edge(12, 3, 0)]);
            }
            SignalKind::Control => {
                nodes.push(json!({"id":12,"type":"modulated-gain","a":0.5,"b":0.4}));
                connections.extend([edge(1, 12, 0), edge(4, 12, 1), edge(12, 3, 0)]);
            }
            SignalKind::Midi => {
                nodes.push(json!({"id":12,"type":"voice-synth"}));
                connections.extend([edge(4, 12, 0), edge(12, 3, 0)]);
            }
            SignalKind::Ambisonics => {
                nodes.push(json!({"id":12,"type":"foa-binaural"}));
                connections.extend([edge(4, 12, 0), edge(12, 3, 0)]);
            }
        }
        let node_params = |type_id: &str| -> Vec<(u32, f64, f64, f64)> {
            if let Some(factory) =
                manifold_native::packs::official_registry().get(&format!("manifold/{type_id}"))
            {
                factory
                    .spec()
                    .parameters
                    .iter()
                    .map(|p| {
                        (
                            p.id,
                            manifold_core::custom_node::decimal_f64(p.min),
                            manifold_core::custom_node::decimal_f64(p.max),
                            manifold_core::custom_node::decimal_f64(p.default),
                        )
                    })
                    .collect()
            } else {
                workspace_parameters(type_id)
                    .iter()
                    .map(|p| (p.id, p.min, p.max, p.default))
                    .collect()
            }
        };
        let parameters: Vec<_> = nodes
            .iter()
            .flat_map(|node| {
                let node_id = node["id"].clone();
                node_params(node["type"].as_str().unwrap())
                    .into_iter()
                    .map(move |(param_id, _, _, default)| {
                        json!({"nodeId": node_id, "id": param_id, "value": default})
                    })
            })
            .collect();
        let document = json!({"format":"manifold.project","schemaVersion":1,"projectId":"manifold.graph-workspace",
            "signal":{"inputs":2,"outputs":2,"inputSource":"external","nodes":nodes,
            "connections":connections,"initialParameters":parameters}});
        let project = NativeProject::parse(&serde_json::to_vec(&document).unwrap())
            .unwrap_or_else(|error| panic!("{id}: {error:?}"));
        let mut plan = project.prepare_patchable(48_000., 128).unwrap().into_plan();
        for (param_id, min, max, default) in node_params(id) {
            for value in [min, max, default] {
                assert!(
                    plan.set_parameter(4, param_id, value as f32),
                    "{id}:{param_id}"
                );
            }
        }
        if id == "constant" {
            assert!(plan.set_parameter(4, 0, 0.2));
        }
        let input = std::array::from_fn::<_, 128, _>(|i| (i as f32 * 0.1).sin() * 0.2);
        let mut left = [0.; 128];
        let mut right = [0.; 128];
        let note = TimedEvent {
            offset: 0,
            node: 11,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        };
        let mut energy = 0.;
        for block in 0..256 {
            let events = if midi && block == 0 {
                std::slice::from_ref(&note)
            } else {
                &[]
            };
            plan.process_with_events([&input, &input], [&mut left, &mut right], events)
                .unwrap();
            for sample in left.iter().chain(&right) {
                assert!(sample.is_finite(), "{id}");
                energy += sample * sample;
            }
        }
        assert!(energy > 0.0001, "{id} produced silence");
        if midi {
            let off = TimedEvent {
                kind: EventKind::AllNotesOff,
                ..note
            };
            plan.process_with_events([&input, &input], [&mut left, &mut right], &[off])
                .unwrap();
            for _ in 0..300 {
                plan.process([&input, &input], [&mut left, &mut right]);
            }
            assert!(
                left.iter().all(|sample| sample.abs() < 0.0001),
                "{id} left a held voice"
            );
        }
    }
}
