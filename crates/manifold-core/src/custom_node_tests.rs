#[cfg(test)]
mod tests {
    use crate::custom_node::*;
    use crate::events::{EventKind, TimedEvent};
    use crate::graph::{Connection, GraphDescription, GraphError, NodeKind, NodeSpec};
    use std::sync::Arc;

    struct SoftClipNode {
        drive: f32,
        last_peak: f32,
    }

    impl CustomNode for SoftClipNode {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            let frames = ctx.frames();
            let input = ctx.input_audio(0);
            let drive = self.drive;
            let mut peak = 0.0f32;
            if let (Some([in_l, in_r]), Some([out_l, out_r])) = (input, ctx.output_audio(0)) {
                for i in 0..frames {
                    let yl = (in_l[i] * drive).tanh();
                    let yr = (in_r[i] * drive).tanh();
                    out_l[i] = yl;
                    out_r[i] = yr;
                    peak = peak.max(yl.abs()).max(yr.abs());
                }
            }
            self.last_peak = peak;
        }

        fn set_parameter(&mut self, id: u32, value: f32) -> bool {
            if id == 0 && value.is_finite() {
                self.drive = value.clamp(0.5, 20.0);
                true
            } else {
                false
            }
        }

        fn parameter_target(&self, id: u32) -> Option<f32> {
            (id == 0).then_some(self.drive)
        }

        fn meter(&self, band: usize) -> Option<f32> {
            (band == 0).then_some(self.last_peak)
        }

        fn reset(&mut self) {
            self.last_peak = 0.0;
        }
    }

    struct SoftClipFactory {
        spec: CustomNodeSpec,
    }

    impl SoftClipFactory {
        fn new() -> Self {
            Self {
                spec: CustomNodeSpec {
                    type_id: "shamanic/soft-clip".into(),
                    display_name: "Soft Clip".into(),
                    version: "0.1.0".into(),
                    inputs: vec![CustomPortSpec::audio("audio")],
                    outputs: vec![CustomPortSpec::audio("out")],
                    parameters: vec![CustomParamSpec::float(
                        0, "drive", "Drive", 0.5, 20.0, 2.0, "x",
                    )],
                },
            }
        }
    }

    impl CustomNodeFactory for SoftClipFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.spec
        }

        fn prepare(
            &self,
            config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            let drive = config.get_f32("drive").unwrap_or(2.0).clamp(0.5, 20.0);
            Ok(Box::new(SoftClipNode {
                drive,
                last_peak: 0.0,
            }))
        }
    }

    struct MidiBlipNode {
        amp: f32,
    }

    impl CustomNode for MidiBlipNode {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            let amp = self.amp;
            if let Some([out_l, out_r]) = ctx.output_audio(0) {
                out_l.fill(amp);
                out_r.fill(amp);
            }
        }

        fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
            false
        }

        fn parameter_target(&self, _id: u32) -> Option<f32> {
            None
        }

        fn send_event(&mut self, event: EventKind) {
            match event {
                EventKind::NoteOn { velocity, .. } => self.amp = velocity as f32 / 127.0,
                EventKind::NoteOff { .. } | EventKind::AllNotesOff => self.amp = 0.0,
                _ => {}
            }
        }
    }

    struct MidiBlipFactory {
        spec: CustomNodeSpec,
    }

    impl MidiBlipFactory {
        fn new() -> Self {
            Self {
                spec: CustomNodeSpec {
                    type_id: "shamanic/midi-blip".into(),
                    display_name: "MIDI Blip".into(),
                    version: "0.1.0".into(),
                    inputs: vec![CustomPortSpec::midi("midi")],
                    outputs: vec![CustomPortSpec::audio("out")],
                    parameters: vec![],
                },
            }
        }
    }

    impl CustomNodeFactory for MidiBlipFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.spec
        }

        fn prepare(
            &self,
            _config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(MidiBlipNode { amp: 0.0 }))
        }
    }

    #[test]
    fn custom_audio_node_compiles_processes_meters_and_cv_modulates() {
        let factory = SoftClipFactory::new();
        let spec = Arc::new(factory.spec().clone());
        let mut registry = NodeRegistry::new();
        registry.register(factory).unwrap();

        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: spec.clone(),
                        config: CustomNodeConfig::new().with("drive", 4.0),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::ControlValue { value: 8.0 },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                },
                // Parameter port 1 = parameter id 0 ("drive") modulated by Constant(8.0)
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 2,
                    input_port: 1,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 4,
                    input_port: 0,
                },
            ],
        };

        let mut plan = graph
            .compile_with_registry(48_000.0, 64, true, None, &registry)
            .unwrap();
        assert_eq!(plan.parameter_target(2, 0), Some(4.0));

        let input = [0.25f32; 64];
        let mut out_l = [0.0f32; 64];
        let mut out_r = [0.0f32; 64];
        plan.process([&input, &input], [&mut out_l, &mut out_r]);

        // Constant(8.0) modulated drive via parameter port 1 -> tanh(0.25 * 8.0) = tanh(2.0)
        let expected = (0.25f32 * 8.0).tanh();
        assert!((out_l[0] - expected).abs() < 1e-5);
        assert!((out_r[63] - expected).abs() < 1e-5);
        assert!((plan.node_meter(2, 0).unwrap() - expected).abs() < 1e-5);

        // Unplug modulation -> restores authored parameter & accepts direct set_parameter
        plan.set_route_from(2, 1, None).unwrap();
        assert!(plan.set_parameter(2, 0, 1.0));
        plan.process([&input, &input], [&mut out_l, &mut out_r]);
        assert!((out_l[0] - 0.25f32.tanh()).abs() < 1e-5);

        // Spec JSON round-trip
        let round = CustomNodeSpec::from_json(&spec.to_json()).unwrap();
        assert_eq!(round, *spec);
        assert_eq!(
            registry.manifest_json()["nodes"].as_array().unwrap().len(),
            1
        );
    }

    #[test]
    fn custom_midi_node_receives_sample_offset_events() {
        let factory = MidiBlipFactory::new();
        let spec = Arc::new(factory.spec().clone());
        let mut registry = NodeRegistry::new();
        registry.register(factory).unwrap();

        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::MidiInput,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
            ],
        };

        let mut plan = graph
            .compile_with_registry(48_000.0, 64, false, None, &registry)
            .unwrap();
        assert!(plan.accepts_events(2));

        let silence = [0.0f32; 64];
        let mut out_l = [0.0f32; 64];
        let mut out_r = [0.0f32; 64];
        let events = [TimedEvent {
            offset: 20,
            node: 1,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            },
        }];
        plan.process_with_events([&silence, &silence], [&mut out_l, &mut out_r], &events)
            .unwrap();
        assert_eq!(out_l[19], 0.0);
        assert!((out_l[20] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn custom_node_receives_routed_midi_on_non_zero_input_port() {
        struct AudioPlusMidiFactory(CustomNodeSpec);
        impl CustomNodeFactory for AudioPlusMidiFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _config: &CustomNodeConfig,
                _sample_rate: f32,
                _max_frames: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(MidiBlipNode { amp: 0.0 }))
            }
        }

        let factory = AudioPlusMidiFactory(CustomNodeSpec {
            type_id: "shamanic/audio-plus-midi".into(),
            display_name: "Audio Plus MIDI".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("in"), CustomPortSpec::midi("midi")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        });
        let spec = Arc::new(factory.spec().clone());
        let mut registry = NodeRegistry::new();
        registry.register(factory).unwrap();

        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::MidiInput,
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Custom {
                        spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 3,
                    input_port: 1,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 4,
                    input_port: 0,
                },
            ],
        };

        let mut plan = graph
            .compile_with_registry(48_000.0, 64, false, None, &registry)
            .unwrap();
        let silence = [0.0f32; 64];
        let mut out_l = [0.0f32; 64];
        let mut out_r = [0.0f32; 64];
        let events = [TimedEvent {
            offset: 12,
            node: 2,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            },
        }];
        plan.process_with_events([&silence, &silence], [&mut out_l, &mut out_r], &events)
            .unwrap();
        assert_eq!(out_l[11], 0.0);
        assert!((out_l[12] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn missing_custom_node_returns_unknown_custom_node_error() {
        let spec = Arc::new(SoftClipFactory::new().spec().clone());
        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
            ],
        };
        let err = graph.compile(48_000.0, 64).err().unwrap();
        assert_eq!(
            err,
            GraphError::UnknownCustomNode("shamanic/soft-clip".into())
        );
    }

    #[test]
    fn ambisonics_four_channel_wire_carries_wyzx_and_rejects_audio_mismatch() {
        struct FoaEncode;
        impl CustomNode for FoaEncode {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let frames = ctx.frames();
                let Some([l, _]) = ctx.input_audio(0) else {
                    return;
                };
                let Some([w, y, z, x]) = ctx.output_ambisonics(0) else {
                    return;
                };
                for i in 0..frames {
                    w[i] = l[i] * 0.707;
                    y[i] = l[i] * 0.25;
                    z[i] = l[i] * -0.5;
                    x[i] = l[i] * 0.866;
                }
            }
            fn set_parameter(&mut self, _: u32, _: f32) -> bool {
                false
            }
            fn parameter_target(&self, _: u32) -> Option<f32> {
                None
            }
            fn reset(&mut self) {}
        }

        struct FoaEncodeFactory(CustomNodeSpec);
        impl CustomNodeFactory for FoaEncodeFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(FoaEncode))
            }
        }

        struct FoaDecode;
        impl CustomNode for FoaDecode {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let frames = ctx.frames();
                let Some([w, y, z, x]) = ctx.input_ambisonics(0) else {
                    return;
                };
                let Some([l, r]) = ctx.output_audio(0) else {
                    return;
                };
                for i in 0..frames {
                    l[i] = w[i] + y[i];
                    r[i] = z[i] + x[i];
                }
            }
            fn set_parameter(&mut self, _: u32, _: f32) -> bool {
                false
            }
            fn parameter_target(&self, _: u32) -> Option<f32> {
                None
            }
            fn reset(&mut self) {}
        }

        struct FoaDecodeFactory(CustomNodeSpec);
        impl CustomNodeFactory for FoaDecodeFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(FoaDecode))
            }
        }

        let enc_spec = Arc::new(CustomNodeSpec {
            type_id: "test/foa-enc".into(),
            display_name: "FOA Enc".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::ambisonics("foa")],
            parameters: vec![],
        });
        let dec_spec = Arc::new(CustomNodeSpec {
            type_id: "test/foa-dec".into(),
            display_name: "FOA Dec".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::ambisonics("foa")],
            outputs: vec![CustomPortSpec::audio("audio")],
            parameters: vec![],
        });

        let mut registry = NodeRegistry::new();
        registry
            .register(FoaEncodeFactory((*enc_spec).clone()))
            .unwrap();
        registry
            .register(FoaDecodeFactory((*dec_spec).clone()))
            .unwrap();

        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: enc_spec.clone(),
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Custom {
                        spec: dec_spec.clone(),
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 4,
                    input_port: 0,
                },
            ],
        };
        let mut plan = graph
            .compile_with_registry(48_000.0, 64, false, None, &registry)
            .unwrap();
        let inp = [1.0f32; 64];
        let mut out_l = [0.0f32; 64];
        let mut out_r = [0.0f32; 64];
        plan.process([&inp, &inp], [&mut out_l, &mut out_r]);
        assert!((out_l[31] - (0.707 + 0.25)).abs() < 1e-5);
        assert!((out_r[31] - (-0.5 + 0.866)).abs() < 1e-5);

        // Connecting Ambisonics output directly into stereo Output must fail type check.
        let bad = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: enc_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
            ],
        };
        assert!(
            bad.compile_with_registry(48_000.0, 64, false, None, &registry)
                .is_err()
        );
    }
}
