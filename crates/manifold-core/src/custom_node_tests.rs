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

    #[test]
    fn non_sync_custom_node_runs_without_locks_or_unsafe() {
        use std::cell::Cell;

        struct NonSyncGain {
            gain: Cell<f32>,
        }
        impl CustomNode for NonSyncGain {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let g = self.gain.get();
                let frames = ctx.frames();
                let (in_l, in_r) = ctx
                    .input_audio(0)
                    .map(|[l, r]| (l.to_vec(), r.to_vec()))
                    .unwrap_or_else(|| (vec![0.0; frames], vec![0.0; frames]));
                if let Some([out_l, out_r]) = ctx.output_audio(0) {
                    for i in 0..frames {
                        out_l[i] = in_l[i] * g;
                        out_r[i] = in_r[i] * g;
                    }
                }
            }
            fn set_parameter(&mut self, id: u32, value: f32) -> bool {
                if id == 0 {
                    self.gain.set(value);
                    true
                } else {
                    false
                }
            }
            fn parameter_target(&self, id: u32) -> Option<f32> {
                (id == 0).then(|| self.gain.get())
            }
        }
        struct NonSyncFactory {
            spec: CustomNodeSpec,
        }
        impl CustomNodeFactory for NonSyncFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.spec
            }
            fn prepare(
                &self,
                _config: &CustomNodeConfig,
                _sr: f32,
                _max_frames: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(NonSyncGain {
                    gain: Cell::new(0.5),
                }))
            }
        }

        let spec = Arc::new(CustomNodeSpec {
            type_id: "test/non-sync-gain".into(),
            display_name: "NonSync Gain".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec::float(0, "gain", "Gain", 0.0, 2.0, 0.5, "")],
        });
        let mut registry = NodeRegistry::new();
        registry
            .register(NonSyncFactory {
                spec: (*spec).clone(),
            })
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
            .compile_with_registry(48_000.0, 32, false, None, &registry)
            .unwrap();
        let inp = [0.8f32; 32];
        let mut out_l = [0.0f32; 32];
        let mut out_r = [0.0f32; 32];
        plan.process([&inp, &inp], [&mut out_l, &mut out_r]);
        assert!((out_l[0] - 0.4).abs() < 1e-6);
        assert!((out_r[31] - 0.4).abs() < 1e-6);
    }

    #[test]
    fn ambisonics_parallel_branch_pdc_aligns_all_four_foa_planes() {
        const LATENCY: usize = 5;

        struct FoaSource;
        impl CustomNode for FoaSource {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let frames = ctx.frames();
                let mut src = [0.0f32; 64];
                if let Some([in_l, _]) = ctx.input_audio(0) {
                    src[..frames].copy_from_slice(&in_l[..frames]);
                }
                if let Some([w, y, z, x]) = ctx.output_ambisonics(0) {
                    for i in 0..frames {
                        w[i] = src[i] * 1.0;
                        y[i] = src[i] * 2.0;
                        z[i] = src[i] * 3.0;
                        x[i] = src[i] * 4.0;
                    }
                }
            }
            fn set_parameter(&mut self, _: u32, _: f32) -> bool {
                false
            }
            fn parameter_target(&self, _: u32) -> Option<f32> {
                None
            }
        }
        struct FoaSourceFactory(CustomNodeSpec);
        impl CustomNodeFactory for FoaSourceFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(FoaSource))
            }
        }

        struct FoaDelay {
            ring: [[f32; LATENCY + 1]; 4],
            write: usize,
        }
        impl CustomNode for FoaDelay {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let frames = ctx.frames();
                let mut tmp = [[0.0f32; 64]; 4];
                if let Some(planes) = ctx.input_ambisonics(0) {
                    for ch in 0..4 {
                        tmp[ch][..frames].copy_from_slice(&planes[ch][..frames]);
                    }
                }
                let cap = LATENCY + 1;
                if let Some(out) = ctx.output_ambisonics(0) {
                    for i in 0..frames {
                        let read = (self.write + cap - LATENCY) % cap;
                        for ch in 0..4 {
                            out[ch][i] = self.ring[ch][read];
                            self.ring[ch][self.write] = tmp[ch][i];
                        }
                        self.write = (self.write + 1) % cap;
                    }
                }
            }
            fn set_parameter(&mut self, _: u32, _: f32) -> bool {
                false
            }
            fn parameter_target(&self, _: u32) -> Option<f32> {
                None
            }
            fn latency_samples(&self) -> usize {
                LATENCY
            }
        }
        struct FoaDelayFactory(CustomNodeSpec);
        impl CustomNodeFactory for FoaDelayFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(FoaDelay {
                    ring: [[0.0; LATENCY + 1]; 4],
                    write: 0,
                }))
            }
        }

        // Compares two parallel FOA branches: L = sum of all 4 planes from both branches,
        // R = max abs error across all 4 planes (must be 0.0 when PDC aligns FOA!).
        struct FoaComparator;
        impl CustomNode for FoaComparator {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let frames = ctx.frames();
                let mut a = [[0.0f32; 64]; 4];
                let mut b = [[0.0f32; 64]; 4];
                if let Some(planes) = ctx.input_ambisonics(0) {
                    for ch in 0..4 {
                        a[ch][..frames].copy_from_slice(&planes[ch][..frames]);
                    }
                }
                if let Some(planes) = ctx.input_ambisonics(1) {
                    for ch in 0..4 {
                        b[ch][..frames].copy_from_slice(&planes[ch][..frames]);
                    }
                }
                if let Some([out_l, out_r]) = ctx.output_audio(0) {
                    for i in 0..frames {
                        let mut sum = 0.0f32;
                        let mut err = 0.0f32;
                        for ch in 0..4 {
                            sum += a[ch][i] + b[ch][i];
                            err = err.max((a[ch][i] - b[ch][i]).abs());
                        }
                        out_l[i] = sum;
                        out_r[i] = err;
                    }
                }
            }
            fn set_parameter(&mut self, _: u32, _: f32) -> bool {
                false
            }
            fn parameter_target(&self, _: u32) -> Option<f32> {
                None
            }
        }
        struct FoaComparatorFactory(CustomNodeSpec);
        impl CustomNodeFactory for FoaComparatorFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(FoaComparator))
            }
        }

        let src_spec = Arc::new(CustomNodeSpec {
            type_id: "test/foa-src".into(),
            display_name: "FOA Src".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::ambisonics("foa")],
            parameters: vec![],
        });
        let delay_spec = Arc::new(CustomNodeSpec {
            type_id: "test/foa-delay".into(),
            display_name: "FOA Delay".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::ambisonics("in")],
            outputs: vec![CustomPortSpec::ambisonics("out")],
            parameters: vec![],
        });
        let cmp_spec = Arc::new(CustomNodeSpec {
            type_id: "test/foa-cmp".into(),
            display_name: "FOA Cmp".into(),
            version: "1.0.0".into(),
            inputs: vec![
                CustomPortSpec::ambisonics("a"),
                CustomPortSpec::ambisonics("b"),
            ],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        });

        let mut registry = NodeRegistry::new();
        registry
            .register(FoaSourceFactory((*src_spec).clone()))
            .unwrap();
        registry
            .register(FoaDelayFactory((*delay_spec).clone()))
            .unwrap();
        registry
            .register(FoaComparatorFactory((*cmp_spec).clone()))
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
                        spec: src_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Custom {
                        spec: delay_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Custom {
                        spec: cmp_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 5,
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
                // Slow FOA branch (latency = 5)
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
                // Direct 0-latency FOA sibling branch (must get 4-channel PDC aligner!)
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 4,
                    input_port: 1,
                },
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
            ],
        };

        let mut plan = graph
            .compile_with_registry(48_000.0, 32, false, None, &registry)
            .unwrap();
        assert_eq!(plan.latency_samples(), LATENCY);
        assert!(plan.pdc_buffer_bytes() > 0);

        let mut inp = [0.0f32; 32];
        inp[0] = 1.0;
        inp[3] = -0.5;
        let mut out_l = [0.0f32; 32];
        let mut out_r = [0.0f32; 32];
        plan.process([&inp, &inp], [&mut out_l, &mut out_r]);

        // Both branches must arrive identically on every plane (err == 0 everywhere).
        for (i, &err) in out_r.iter().enumerate() {
            assert!(err < 1e-6, "FOA PDC mismatch at sample {i}: err={err}");
        }
        // Impulse sums 2 * (1 + 2 + 3 + 4) = 20.0 at sample LATENCY, and -10.0 at LATENCY + 3.
        assert!((out_l[LATENCY] - 20.0).abs() < 1e-5);
        assert!((out_l[LATENCY + 3] - (-10.0)).abs() < 1e-5);
    }

    #[test]
    fn pdc_delay_aligner_preserves_history_across_live_swap_and_enforces_budget() {
        use crate::graph::CompileLimits;

        struct AudioLatency {
            latency: usize,
            ring_l: Vec<f32>,
            ring_r: Vec<f32>,
            write: usize,
        }
        impl CustomNode for AudioLatency {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let frames = ctx.frames();
                let mut in_l = [0.0f32; 64];
                let mut in_r = [0.0f32; 64];
                if let Some([l, r]) = ctx.input_audio(0) {
                    in_l[..frames].copy_from_slice(&l[..frames]);
                    in_r[..frames].copy_from_slice(&r[..frames]);
                }
                let cap = self.ring_l.len();
                if let Some([out_l, out_r]) = ctx.output_audio(0) {
                    for i in 0..frames {
                        let read = (self.write + cap - self.latency) % cap;
                        out_l[i] = self.ring_l[read];
                        out_r[i] = self.ring_r[read];
                        self.ring_l[self.write] = in_l[i];
                        self.ring_r[self.write] = in_r[i];
                        self.write = (self.write + 1) % cap;
                    }
                }
            }
            fn set_parameter(&mut self, _: u32, _: f32) -> bool {
                false
            }
            fn parameter_target(&self, _: u32) -> Option<f32> {
                None
            }
            fn latency_samples(&self) -> usize {
                self.latency
            }
            fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
                Some(self)
            }
            fn transfer_state_from(
                &mut self,
                previous: &mut dyn CustomNode,
                _meta: &[f32],
            ) -> bool {
                let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>())
                else {
                    return false;
                };
                if prev.latency != self.latency {
                    return false;
                }
                std::mem::swap(&mut self.ring_l, &mut prev.ring_l);
                std::mem::swap(&mut self.ring_r, &mut prev.ring_r);
                self.write = prev.write;
                true
            }
        }
        struct AudioLatencyFactory {
            spec: CustomNodeSpec,
            latency: usize,
        }
        impl CustomNodeFactory for AudioLatencyFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.spec
            }
            fn capabilities(&self) -> manifold_node::custom_node::NodeCapabilities {
                manifold_node::custom_node::NodeCapabilities {
                    transfers_live_state: true,
                    ..manifold_node::custom_node::NodeCapabilities::NONE
                }
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                let cap = self.latency + 1;
                Ok(Box::new(AudioLatency {
                    latency: self.latency,
                    ring_l: vec![0.0; cap],
                    ring_r: vec![0.0; cap],
                    write: 0,
                }))
            }
        }

        let spec = Arc::new(CustomNodeSpec {
            type_id: "test/audio-latency".into(),
            display_name: "Audio Latency".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        });
        let mut registry = NodeRegistry::new();
        registry
            .register(AudioLatencyFactory {
                spec: (*spec).clone(),
                latency: 4,
            })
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
                        spec: spec.clone(),
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Mixer {
                        inputs: 2,
                        gains: vec![1.0, 1.0],
                        pans: vec![0.0, 0.0],
                        master: 1.0,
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
                // Parallel dry branch receives a 4-sample PDC aligner.
                Connection {
                    from: 1,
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

        // Tiny budget must reject compile cleanly with PdcBudgetExceeded.
        let err = graph
            .compile_with_limits(
                48_000.0,
                16,
                false,
                None,
                &registry,
                CompileLimits {
                    max_pdc_bytes: Some(16),
                },
            )
            .err();
        assert!(matches!(err, Some(GraphError::PdcBudgetExceeded { .. })));

        // Continuous reference vs live hot-swap mid-stream must match bit-for-bit.
        let mut reference = graph
            .compile_with_registry(48_000.0, 16, false, None, &registry)
            .unwrap();
        let mut plan_a = graph
            .compile_with_registry(48_000.0, 16, false, None, &registry)
            .unwrap();
        let mut plan_b = graph
            .compile_with_registry(48_000.0, 16, false, None, &registry)
            .unwrap();

        let block1: [f32; 8] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
        let block2: [f32; 8] = [9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0];

        let mut ref_l = [0.0f32; 8];
        let mut ref_r = [0.0f32; 8];
        let mut a_l = [0.0f32; 8];
        let mut a_r = [0.0f32; 8];
        reference.process([&block1, &block1], [&mut ref_l, &mut ref_r]);
        plan_a.process([&block1, &block1], [&mut a_l, &mut a_r]);
        assert_eq!(ref_l, a_l);

        // Live swap to plan_b — both the custom node ring AND the dry PDC aligner must carry over.
        plan_b.transfer_live_state_from(&mut plan_a);

        let mut ref2_l = [0.0f32; 8];
        let mut ref2_r = [0.0f32; 8];
        let mut b2_l = [0.0f32; 8];
        let mut b2_r = [0.0f32; 8];
        reference.process([&block2, &block2], [&mut ref2_l, &mut ref2_r]);
        plan_b.process([&block2, &block2], [&mut b2_l, &mut b2_r]);

        for i in 0..8 {
            assert!(
                (ref2_l[i] - b2_l[i]).abs() < 1e-6,
                "PDC aligner continuity broken at swap sample {i}: expected {}, got {}",
                ref2_l[i],
                b2_l[i]
            );
        }
    }

    #[test]
    fn pdc_zero_delay_is_identity_and_route_growth_rejects_cleanly() {
        use crate::graph::DelayAligner;

        // 1. Direct stereo & 4-channel FOA DelayAligner transition 257 -> 0 must
        // output identity immediately (never 258-sample-old ring data).
        for channels in [2usize, 4usize] {
            let mut aligner = DelayAligner::new(channels, 257, 64);
            let mut prime = vec![0.0f32; channels * 64];
            for ch in 0..channels {
                prime[ch * 64] = (ch + 1) as f32 * 10.0;
            }
            // Prime 5 blocks (320 samples) so ring holds non-zero values at every slot.
            for _ in 0..5 {
                aligner.process_planar(&prime, 64, 64, 64);
            }
            // Transition 257 -> 0: next sample must equal current input bit-for-bit.
            assert!(aligner.set_delay(0));
            assert!(!aligner.set_delay(258)); // growth beyond capacity rejected!
            let mut probe = vec![0.0f32; channels * 16];
            for ch in 0..channels {
                for i in 0..16 {
                    probe[ch * 16 + i] = (ch + 1) as f32 + (i as f32) * 0.01;
                }
            }
            aligner.process_planar(&probe, 16, 16, 16);
            let out = aligner.output_packed(16);
            for ch in 0..channels {
                for i in 0..16 {
                    let expected = probe[ch * 16 + i];
                    let got = out[ch * 16 + i];
                    assert!(
                        (got - expected).abs() < 1e-6,
                        "ch={ch} i={i} 257->0 identity failed: expected {expected}, got {got}"
                    );
                }
            }
        }

        // 2. Patchable live route enabling a 257-sample latency node in parallel with
        // an unaligned 0-latency branch must reject with RouteChangeUnavailable
        // instead of silently misaligning, and leave latency/tail untouched.
        struct LatentNode(usize);
        impl CustomNode for LatentNode {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let f = ctx.frames();
                let inp = ctx.input_audio(0);
                if let (Some([il, ir]), Some([ol, or])) = (inp, ctx.output_audio(0)) {
                    ol[..f].copy_from_slice(&il[..f]);
                    or[..f].copy_from_slice(&ir[..f]);
                }
            }
            fn set_parameter(&mut self, _: u32, _: f32) -> bool {
                false
            }
            fn parameter_target(&self, _: u32) -> Option<f32> {
                None
            }
            fn latency_samples(&self) -> usize {
                self.0
            }
        }
        struct LatentFactory(CustomNodeSpec, usize);
        impl CustomNodeFactory for LatentFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(LatentNode(self.1)))
            }
        }

        let spec = Arc::new(CustomNodeSpec {
            type_id: "test/lat257".into(),
            display_name: "Lat257".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        });
        let mut reg = NodeRegistry::new();
        reg.register(LatentFactory((*spec).clone(), 257)).unwrap();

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
                    kind: NodeKind::Sum2 {
                        gain_a: 1.0,
                        gain_b: 1.0,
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
                // Initially both Sum2 inputs come from dry InputRaw (0 latency, no aligner).
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
                Connection {
                    from: 1,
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
            .compile_with_registry(48_000.0, 64, true, None, &reg)
            .unwrap();
        assert_eq!(plan.latency_samples(), 0);
        // Connecting latent node 2 into port 0 requires a 257-sample aligner on port 1
        // that was never preallocated -> must fail cleanly and roll back!
        assert_eq!(
            plan.set_route(3, 0, Some(2)),
            Err(GraphError::RouteChangeUnavailable)
        );
        assert_eq!(plan.latency_samples(), 0);
    }

    #[test]
    fn refusing_source_does_not_leak_stale_pdc_aligner_history() {
        struct RefusingPass {
            refuse: bool,
        }
        impl CustomNode for RefusingPass {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let f = ctx.frames();
                let inp = ctx.input_audio(0);
                if let (Some([il, ir]), Some([ol, or])) = (inp, ctx.output_audio(0)) {
                    ol[..f].copy_from_slice(&il[..f]);
                    or[..f].copy_from_slice(&ir[..f]);
                }
            }
            fn set_parameter(&mut self, _: u32, _: f32) -> bool {
                false
            }
            fn parameter_target(&self, _: u32) -> Option<f32> {
                None
            }
            fn transfer_state_from(&mut self, _: &mut dyn CustomNode, _: &[f32]) -> bool {
                !self.refuse
            }
        }
        struct RefusingFactory(CustomNodeSpec, bool);
        impl CustomNodeFactory for RefusingFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn capabilities(&self) -> manifold_node::custom_node::NodeCapabilities {
                manifold_node::custom_node::NodeCapabilities {
                    transfers_live_state: true,
                    ..manifold_node::custom_node::NodeCapabilities::NONE
                }
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(RefusingPass { refuse: self.1 }))
            }
        }
        struct Lat4;
        impl CustomNode for Lat4 {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let f = ctx.frames();
                if let Some([ol, or]) = ctx.output_audio(0) {
                    ol[..f].fill(0.0);
                    or[..f].fill(0.0);
                }
            }
            fn set_parameter(&mut self, _: u32, _: f32) -> bool {
                false
            }
            fn parameter_target(&self, _: u32) -> Option<f32> {
                None
            }
            fn latency_samples(&self) -> usize {
                4
            }
        }
        struct Lat4Factory(CustomNodeSpec);
        impl CustomNodeFactory for Lat4Factory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(Lat4))
            }
        }

        let src_spec = Arc::new(CustomNodeSpec {
            type_id: "test/refusing-src".into(),
            display_name: "Refusing Src".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        });
        let lat_spec = Arc::new(CustomNodeSpec {
            type_id: "test/lat4".into(),
            display_name: "Lat4".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        });
        let mut reg_old = NodeRegistry::new();
        reg_old
            .register(RefusingFactory((*src_spec).clone(), false))
            .unwrap();
        reg_old.register(Lat4Factory((*lat_spec).clone())).unwrap();

        let mut reg_new = NodeRegistry::new();
        reg_new
            .register(RefusingFactory((*src_spec).clone(), true))
            .unwrap();
        reg_new.register(Lat4Factory((*lat_spec).clone())).unwrap();

        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: src_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Custom {
                        spec: lat_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Sum2 {
                        gain_a: 1.0,
                        gain_b: 1.0,
                    },
                },
                NodeSpec {
                    id: 5,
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
                    from: 1,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 4,
                    input_port: 0,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 4,
                    input_port: 1,
                },
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
            ],
        };

        let mut old_plan = graph
            .compile_with_registry(48_000.0, 16, false, None, &reg_old)
            .unwrap();
        let mut new_plan = graph
            .compile_with_registry(48_000.0, 16, false, None, &reg_new)
            .unwrap();

        // Prime old_plan's aligner on port 0 of Sum2 with 1.0.
        let ones = [1.0f32; 8];
        let mut ol = [0.0f32; 8];
        let mut or = [0.0f32; 8];
        old_plan.process([&ones, &ones], [&mut ol, &mut or]);

        // Transfer into new_plan where node 2 refuses transfer -> Sum2's port 0 aligner
        // MUST stay zeroed rather than inheriting stale 1.0 samples from old_plan!
        new_plan.transfer_live_state_from(&mut old_plan);
        let zeros = [0.0f32; 4];
        let mut nl = [0.0f32; 4];
        let mut nr = [0.0f32; 4];
        new_plan.process([&zeros, &zeros], [&mut nl, &mut nr]);
        assert_eq!(nl, [0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn disconnected_pdc_inputs_output_silence_and_reconnect_resets_stale_ring() {
        struct Lat4Stereo;
        impl CustomNode for Lat4Stereo {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let f = ctx.frames();
                if let Some([ol, or]) = ctx.output_audio(0) {
                    ol[..f].fill(0.0);
                    or[..f].fill(0.0);
                }
            }
            fn set_parameter(&mut self, _: u32, _: f32) -> bool {
                false
            }
            fn parameter_target(&self, _: u32) -> Option<f32> {
                None
            }
            fn latency_samples(&self) -> usize {
                4
            }
        }
        struct Lat4StereoFactory(CustomNodeSpec);
        impl CustomNodeFactory for Lat4StereoFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(Lat4Stereo))
            }
        }

        // FOA generator (fills all 4 planes with constant val) + FOA latency node + FOA mixer -> stereo out.
        struct FoaConst(f32);
        impl CustomNode for FoaConst {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let f = ctx.frames();
                if let Some([w, y, z, x]) = ctx.output_ambisonics(0) {
                    w[..f].fill(self.0);
                    y[..f].fill(self.0 * 0.5);
                    z[..f].fill(self.0 * 0.25);
                    x[..f].fill(self.0 * 0.125);
                }
            }
            fn set_parameter(&mut self, id: u32, value: f32) -> bool {
                if id == 0 && value.is_finite() {
                    self.0 = value;
                    true
                } else {
                    false
                }
            }
            fn parameter_target(&self, id: u32) -> Option<f32> {
                (id == 0).then_some(self.0)
            }
        }
        struct FoaConstFactory(CustomNodeSpec, f32);
        impl CustomNodeFactory for FoaConstFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(FoaConst(self.1)))
            }
        }

        struct FoaLat4;
        impl CustomNode for FoaLat4 {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let f = ctx.frames();
                if let Some([w, y, z, x]) = ctx.output_ambisonics(0) {
                    w[..f].fill(0.0);
                    y[..f].fill(0.0);
                    z[..f].fill(0.0);
                    x[..f].fill(0.0);
                }
            }
            fn set_parameter(&mut self, _: u32, _: f32) -> bool {
                false
            }
            fn parameter_target(&self, _: u32) -> Option<f32> {
                None
            }
            fn latency_samples(&self) -> usize {
                4
            }
        }
        struct FoaLat4Factory(CustomNodeSpec);
        impl CustomNodeFactory for FoaLat4Factory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(FoaLat4))
            }
        }

        struct FoaSumToStereo;
        impl CustomNode for FoaSumToStereo {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let f = ctx.frames();
                let a = ctx.input_ambisonics(0);
                let b = ctx.input_ambisonics(1);
                if let Some([ol, or]) = ctx.output_audio(0) {
                    for i in 0..f {
                        let aw = a.map_or(0.0, |[w, y, z, x]| w[i] + y[i] + z[i] + x[i]);
                        let bw = b.map_or(0.0, |[w, y, z, x]| w[i] + y[i] + z[i] + x[i]);
                        ol[i] = aw + bw;
                        or[i] = aw + bw;
                    }
                }
            }
            fn set_parameter(&mut self, _: u32, _: f32) -> bool {
                false
            }
            fn parameter_target(&self, _: u32) -> Option<f32> {
                None
            }
        }
        struct FoaSumFactory(CustomNodeSpec);
        impl CustomNodeFactory for FoaSumFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(FoaSumToStereo))
            }
        }

        // 1. Stereo PDC branch: prime with 1.0, disconnect -> immediate silence, reconnect to 0.0 -> zero stale ring!
        let lat_spec = Arc::new(CustomNodeSpec {
            type_id: "test/lat4-st".into(),
            display_name: "Lat4 Stereo".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        });
        let mut reg = NodeRegistry::new();
        reg.register(Lat4StereoFactory((*lat_spec).clone()))
            .unwrap();
        let stereo_graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Gain { gain: 0.0 },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Custom {
                        spec: lat_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Sum2 {
                        gain_a: 1.0,
                        gain_b: 1.0,
                    },
                },
                NodeSpec {
                    id: 5,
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
                    from: 1,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 4,
                    input_port: 0,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 4,
                    input_port: 1,
                },
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
            ],
        };
        let mut plan = stereo_graph
            .compile_with_registry(48_000.0, 8, true, None, &reg)
            .unwrap();
        let ones = [1.0f32; 8];
        let (mut l, mut r) = ([0.0f32; 8], [0.0f32; 8]);
        plan.process([&ones, &ones], [&mut l, &mut r]);
        assert!(l[4..].iter().all(|&s| (s - 1.0).abs() < 1e-6));

        // Disconnect port 0 of Sum2 -> must immediately return silence (no stale aligner replay!).
        plan.set_route_from(4, 0, None).unwrap();
        plan.process([&ones, &ones], [&mut l, &mut r]);
        assert_eq!(l, [0.0; 8]);

        // Reconnect port 0 of Sum2 to silent Gain(0.0) node 2 -> aligner ring must have been reset!
        plan.set_route_from(4, 0, Some((2, 0))).unwrap();
        plan.process([&ones, &ones], [&mut l, &mut r]);
        assert_eq!(l, [0.0; 8]);

        // 2. FOA Ambisonics PDC branch: same disconnect + reconnect invariant.
        let foa_one_spec = Arc::new(CustomNodeSpec {
            type_id: "test/foa-one".into(),
            display_name: "FOA One".into(),
            version: "1.0.0".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::ambisonics("out")],
            parameters: vec![],
        });
        let foa_zero_spec = Arc::new(CustomNodeSpec {
            type_id: "test/foa-zero".into(),
            display_name: "FOA Zero".into(),
            version: "1.0.0".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::ambisonics("out")],
            parameters: vec![],
        });
        let foa_lat_spec = Arc::new(CustomNodeSpec {
            type_id: "test/foa-lat4".into(),
            display_name: "FOA Lat4".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::ambisonics("in")],
            outputs: vec![CustomPortSpec::ambisonics("out")],
            parameters: vec![],
        });
        let foa_sum_spec = Arc::new(CustomNodeSpec {
            type_id: "test/foa-sum".into(),
            display_name: "FOA Sum".into(),
            version: "1.0.0".into(),
            inputs: vec![
                CustomPortSpec::ambisonics("a"),
                CustomPortSpec::ambisonics("b"),
            ],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        });
        let mut foa_reg = NodeRegistry::new();
        foa_reg
            .register(FoaConstFactory((*foa_one_spec).clone(), 1.0))
            .unwrap();
        foa_reg
            .register(FoaConstFactory((*foa_zero_spec).clone(), 0.0))
            .unwrap();
        foa_reg
            .register(FoaLat4Factory((*foa_lat_spec).clone()))
            .unwrap();
        foa_reg
            .register(FoaSumFactory((*foa_sum_spec).clone()))
            .unwrap();
        let foa_graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::Custom {
                        spec: foa_one_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: foa_zero_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Custom {
                        spec: foa_lat_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Custom {
                        spec: foa_sum_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 5,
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
                    from: 1,
                    output_port: 0,
                    to: 4,
                    input_port: 0,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 4,
                    input_port: 1,
                },
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
            ],
        };
        let mut foa_plan = foa_graph
            .compile_with_registry(48_000.0, 8, true, None, &foa_reg)
            .unwrap();
        let zeros = [0.0f32; 8];
        foa_plan.process([&zeros, &zeros], [&mut l, &mut r]);
        assert!(l[4..].iter().all(|&s| (s - 1.875).abs() < 1e-6));

        foa_plan.set_route_from(4, 0, None).unwrap();
        foa_plan.process([&zeros, &zeros], [&mut l, &mut r]);
        assert_eq!(l, [0.0; 8]);

        foa_plan.set_route_from(4, 0, Some((2, 0))).unwrap();
        foa_plan.process([&zeros, &zeros], [&mut l, &mut r]);
        assert_eq!(l, [0.0; 8]);
    }

    #[test]
    fn pdc_history_does_not_survive_incompatible_pcm_asset_replacement() {
        // Custom node with accepts_pcm_asset: true and transfers_live_state: false (like Granulator).
        struct PcmSourceNode(f32);
        impl CustomNode for PcmSourceNode {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let f = ctx.frames();
                if let Some([ol, or]) = ctx.output_audio(0) {
                    ol[..f].fill(self.0);
                    or[..f].fill(self.0);
                }
            }
            fn set_parameter(&mut self, _: u32, _: f32) -> bool {
                false
            }
            fn parameter_target(&self, _: u32) -> Option<f32> {
                None
            }
            fn receive_resource(
                &mut self,
                slot: u32,
                kind: u32,
                _meta: &[f32],
                data: &[f32],
            ) -> bool {
                if slot == 0 && kind == manifold_node::resource::STEREO_PCM && !data.is_empty() {
                    self.0 = data[0];
                    true
                } else {
                    false
                }
            }
            fn transfer_state_from(
                &mut self,
                _previous: &mut dyn CustomNode,
                _meta: &[f32],
            ) -> bool {
                true
            }
        }
        struct PcmSourceFactory(CustomNodeSpec);
        impl CustomNodeFactory for PcmSourceFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn capabilities(&self) -> manifold_node::custom_node::NodeCapabilities {
                manifold_node::custom_node::NodeCapabilities {
                    accepts_pcm_asset: true,
                    transfers_state: true,
                    ..manifold_node::custom_node::NodeCapabilities::NONE
                }
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(PcmSourceNode(0.0)))
            }
        }
        struct Lat4;
        impl CustomNode for Lat4 {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let f = ctx.frames();
                if let Some([ol, or]) = ctx.output_audio(0) {
                    ol[..f].fill(0.0);
                    or[..f].fill(0.0);
                }
            }
            fn set_parameter(&mut self, _: u32, _: f32) -> bool {
                false
            }
            fn parameter_target(&self, _: u32) -> Option<f32> {
                None
            }
            fn latency_samples(&self) -> usize {
                4
            }
        }
        struct Lat4Factory(CustomNodeSpec);
        impl CustomNodeFactory for Lat4Factory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(Lat4))
            }
        }

        let src_spec = Arc::new(CustomNodeSpec {
            type_id: "test/pcm-src".into(),
            display_name: "PCM Src".into(),
            version: "1.0.0".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        });
        let lat_spec = Arc::new(CustomNodeSpec {
            type_id: "test/pcm-lat4".into(),
            display_name: "PCM Lat4".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        });
        let mut reg = NodeRegistry::new();
        reg.register(PcmSourceFactory((*src_spec).clone())).unwrap();
        reg.register(Lat4Factory((*lat_spec).clone())).unwrap();

        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: src_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Custom {
                        spec: lat_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Sum2 {
                        gain_a: 1.0,
                        gain_b: 1.0,
                    },
                },
                NodeSpec {
                    id: 5,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 4,
                    input_port: 0,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 4,
                    input_port: 1,
                },
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
            ],
        };

        let mut old_plan = graph
            .compile_with_registry(48_000.0, 8, false, None, &reg)
            .unwrap();
        assert!(old_plan.load_sample_stereo(2, vec![1.0; 16], 48_000.0));
        let zeros = [0.0f32; 8];
        let (mut l, mut r) = ([0.0f32; 8], [0.0f32; 8]);
        old_plan.process([&zeros, &zeros], [&mut l, &mut r]);
        assert!(l[4..].iter().all(|&s| (s - 1.0).abs() < 1e-6));

        // Same ID, same type, REPLACED incompatible PCM asset (0.0) -> not listed in resource_history.
        let mut replaced_plan = graph
            .compile_with_registry(48_000.0, 8, false, None, &reg)
            .unwrap();
        assert!(replaced_plan.load_sample_stereo(2, vec![0.0; 16], 48_000.0));
        assert_eq!(
            replaced_plan.transfer_owned_resource_history_by_resolver(&mut old_plan, &[], Some,),
            0
        );
        replaced_plan.transfer_live_state_from(&mut old_plan);
        let (mut nl, mut nr) = ([0.0f32; 4], [0.0f32; 4]);
        replaced_plan.process([&zeros[..4], &zeros[..4]], [&mut nl, &mut nr]);
        assert_eq!(
            nl,
            [0.0, 0.0, 0.0, 0.0],
            "downstream PDC aligner must not inherit stale audio from replaced PCM asset"
        );
    }

    #[test]
    fn disconnecting_nonzero_latency_compensated_branch_does_not_panic() {
        // Sibling branches with latency 4 and latency 8 -> port 0 aligner capacity is 8 - 4 = 4.
        // Disconnecting port 0 must set its aligner delay to 0 rather than trying to set 8 (which would exceed capacity 4 and panic).
        struct FixedLatPass {
            latency: usize,
            gain: f32,
        }
        impl CustomNode for FixedLatPass {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let f = ctx.frames();
                if let (Some([il, ir]), Some([ol, or])) = (ctx.input_audio(0), ctx.output_audio(0))
                {
                    for i in 0..f {
                        ol[i] = il[i] * self.gain;
                        or[i] = ir[i] * self.gain;
                    }
                }
            }
            fn set_parameter(&mut self, _: u32, _: f32) -> bool {
                false
            }
            fn parameter_target(&self, _: u32) -> Option<f32> {
                None
            }
            fn latency_samples(&self) -> usize {
                self.latency
            }
        }
        struct FixedLatFactory(CustomNodeSpec, usize, f32);
        impl CustomNodeFactory for FixedLatFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(FixedLatPass {
                    latency: self.1,
                    gain: self.2,
                }))
            }
        }

        let lat4_spec = Arc::new(CustomNodeSpec {
            type_id: "test/lat4-nonzero".into(),
            display_name: "Lat4 Nonzero".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        });
        let lat8_spec = Arc::new(CustomNodeSpec {
            type_id: "test/lat8-nonzero".into(),
            display_name: "Lat8 Nonzero".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        });
        let mut reg = NodeRegistry::new();
        reg.register(FixedLatFactory((*lat4_spec).clone(), 4, 1.0))
            .unwrap();
        reg.register(FixedLatFactory((*lat8_spec).clone(), 8, 0.5))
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
                        spec: lat4_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Custom {
                        spec: lat8_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Sum2 {
                        gain_a: 1.0,
                        gain_b: 1.0,
                    },
                },
                NodeSpec {
                    id: 5,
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
                    from: 1,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 4,
                    input_port: 0,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 4,
                    input_port: 1,
                },
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
            ],
        };
        let mut plan = graph
            .compile_with_registry(48_000.0, 8, true, None, &reg)
            .unwrap();
        assert_eq!(plan.latency_samples(), 8);

        let ones = [1.0f32; 8];
        let (mut l, mut r) = ([0.0f32; 8], [0.0f32; 8]);
        plan.process([&ones, &ones], [&mut l, &mut r]);
        // After 4-sample aligner fills on port 0, output is 1.0 (port 0) + 0.5 (port 1) = 1.5.
        assert!(l[4..].iter().all(|&s| (s - 1.5).abs() < 1e-6));

        // Disconnect the latency-4 compensated branch: must NOT panic and must leave latency-8 sibling outputting 0.5!
        plan.set_route_from(4, 0, None).unwrap();
        assert_eq!(plan.latency_samples(), 8);
        plan.process([&ones, &ones], [&mut l, &mut r]);
        assert!(l.iter().all(|&s| (s - 0.5).abs() < 1e-6));

        // Reconnect the latency-4 branch: aligns cleanly again with zero stale tail!
        plan.set_route_from(4, 0, Some((2, 0))).unwrap();
        plan.process([&ones, &ones], [&mut l, &mut r]);
        assert!(l[..4].iter().all(|&s| (s - 0.5).abs() < 1e-6));
        assert!(l[4..].iter().all(|&s| (s - 1.5).abs() < 1e-6));
    }

    struct ScriptedMidiSource {
        note: u8,
        on_process: bool,
        reverse_retrigger: bool,
        held: bool,
        queue: Vec<(usize, EventKind)>,
    }

    impl CustomNode for ScriptedMidiSource {
        fn process(&mut self, _ctx: &mut CustomProcessCtx<'_>) {
            if !self.on_process {
                return;
            }
            if self.held {
                let off = EventKind::NoteOff {
                    channel: 0,
                    note: self.note,
                };
                let on = EventKind::NoteOn {
                    channel: 0,
                    note: self.note,
                    velocity: 110,
                };
                if self.reverse_retrigger {
                    self.queue.push((0, on));
                    self.queue.push((0, off));
                } else {
                    self.queue.push((0, off));
                    self.queue.push((0, on));
                }
            } else {
                self.held = true;
                self.queue.push((
                    0,
                    EventKind::NoteOn {
                        channel: 0,
                        note: self.note,
                        velocity: 100,
                    },
                ));
            }
        }

        fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
            false
        }

        fn parameter_target(&self, _id: u32) -> Option<f32> {
            None
        }

        fn send_event(&mut self, event: EventKind) {
            if self.on_process {
                return;
            }
            match event {
                EventKind::NoteOn { velocity, .. } if velocity > 0 => {
                    if self.held {
                        self.queue.push((
                            0,
                            EventKind::NoteOff {
                                channel: 0,
                                note: self.note,
                            },
                        ));
                    }
                    self.held = true;
                    self.queue.push((
                        0,
                        EventKind::NoteOn {
                            channel: 0,
                            note: self.note,
                            velocity: 105,
                        },
                    ));
                }
                EventKind::ControlChange { .. } => {
                    // Tag forwarded CC with this source's note as value so ordering is observable.
                    self.queue.push((
                        0,
                        EventKind::ControlChange {
                            channel: 0,
                            controller: 64,
                            value: self.note,
                        },
                    ));
                }
                _ => {}
            }
        }

        fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
            let n = self.queue.len().min(out.len());
            out[..n].copy_from_slice(&self.queue[..n]);
            self.queue.drain(..n);
            n
        }

        fn reset(&mut self) {
            self.held = false;
            self.queue.clear();
        }
    }

    struct ScriptedMidiSourceFactory {
        spec: CustomNodeSpec,
    }

    impl ScriptedMidiSourceFactory {
        fn new(type_id: &str, with_midi_input: bool) -> Self {
            Self {
                spec: CustomNodeSpec {
                    type_id: type_id.into(),
                    display_name: "Scripted MIDI Source".into(),
                    version: "0.1.0".into(),
                    inputs: if with_midi_input {
                        vec![CustomPortSpec::midi("midi")]
                    } else {
                        vec![]
                    },
                    outputs: vec![CustomPortSpec::midi("midi")],
                    parameters: vec![],
                },
            }
        }
    }

    impl CustomNodeFactory for ScriptedMidiSourceFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.spec
        }

        fn prepare(
            &self,
            config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            let note = config.get_f32("note").unwrap_or(60.0) as u8;
            let on_process = config.get_f32("on_process").unwrap_or(0.0) >= 0.5;
            let reverse_retrigger = config.get_f32("reverse_retrigger").unwrap_or(0.0) >= 0.5;
            Ok(Box::new(ScriptedMidiSource {
                note,
                on_process,
                reverse_retrigger,
                held: false,
                queue: Vec::new(),
            }))
        }
    }

    #[test]
    fn custom_midi_sibling_fan_out_order_preserves_pending_events_and_documents_stack_clear_safety()
    {
        // Why `self.midi_stack.clear()` in `execute.rs` (block-level custom MIDI dispatch)
        // cannot discard pending sibling work:
        // 1. Every `drain_midi_stack` call loops until `self.midi_stack.pop()` returns `None`
        //    (so `midi_stack` is guaranteed empty whenever control returns to the top-level
        //    node loop).
        // 2. Inside `drain_midi_stack` (event-driven `Kernel::Custom` dispatch), sibling work
        //    CAN be pending on `midi_stack` — and that site intentionally does NOT call
        //    `midi_stack.clear()`; it pushes `.iter().rev()` on top so the current custom node's
        //    burst drains FIFO before the pending sibling pops next.
        let mut reg = NodeRegistry::new();
        reg.register(ScriptedMidiSourceFactory::new("test/midi-responder", true))
            .unwrap();
        reg.register(ScriptedMidiSourceFactory::new("test/midi-generator", false))
            .unwrap();

        let resp_spec = Arc::new(reg.get("test/midi-responder").unwrap().spec().clone());
        let gen_spec = Arc::new(reg.get("test/midi-generator").unwrap().spec().clone());

        // --- Part 1: Event-driven sibling fan-out INSIDE `drain_midi_stack` ---
        // MidiInput (1) -> sibling resp_a (2, note=60) & sibling resp_b (3, note=64)
        //               -> MidiMerge (4, ports 0 & 1) -> MidiOutput (5).
        let cfg_a = CustomNodeConfig::new().with("note", 60.0);
        let cfg_b = CustomNodeConfig::new().with("note", 64.0);

        let g1 = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::MidiInput,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: resp_spec.clone(),
                        config: cfg_a,
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Custom {
                        spec: resp_spec,
                        config: cfg_b,
                    },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::MidiMerge,
                },
                NodeSpec {
                    id: 5,
                    kind: NodeKind::MidiOutput,
                },
                NodeSpec {
                    id: 6,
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
                    from: 1,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 4,
                    input_port: 0,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 4,
                    input_port: 1,
                },
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
            ],
        };
        let mut plan1 = g1
            .compile_with_registry(48_000.0, 64, true, None, &reg)
            .unwrap();
        let zeros = [0.0f32; 64];
        let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);

        // Block 0: initial trigger at offset 0 -> both siblings emit NoteOn in order 60, 64.
        plan1
            .process_with_events(
                [&zeros, &zeros],
                [&mut l, &mut r],
                &[TimedEvent {
                    offset: 0,
                    node: 1,
                    kind: EventKind::NoteOn {
                        channel: 0,
                        note: 36,
                        velocity: 100,
                    },
                }],
            )
            .unwrap();
        let b0: Vec<(usize, EventKind)> = plan1
            .midi_output_events()
            .iter()
            .map(|e| (e.offset, e.kind))
            .collect();
        assert_eq!(
            b0,
            vec![
                (
                    0,
                    EventKind::NoteOn {
                        channel: 0,
                        note: 60,
                        velocity: 105
                    }
                ),
                (
                    0,
                    EventKind::NoteOn {
                        channel: 0,
                        note: 64,
                        velocity: 105
                    }
                ),
            ]
        );

        // Block 1: retrigger + pending CC at the SAME mid-block offset 16.
        // While resp_a drains [NoteOff(60), NoteOn(60)], resp_b is STILL pending on midi_stack.
        // Both siblings must preserve strict NoteOff-before-NoteOn order AND the pending CC
        // must fan out to both siblings in order afterward.
        plan1
            .process_with_events(
                [&zeros, &zeros],
                [&mut l, &mut r],
                &[
                    TimedEvent {
                        offset: 16,
                        node: 1,
                        kind: EventKind::NoteOn {
                            channel: 0,
                            note: 36,
                            velocity: 100,
                        },
                    },
                    TimedEvent {
                        offset: 16,
                        node: 1,
                        kind: EventKind::ControlChange {
                            channel: 0,
                            controller: 64,
                            value: 127,
                        },
                    },
                ],
            )
            .unwrap();
        let b1: Vec<(usize, EventKind)> = plan1
            .midi_output_events()
            .iter()
            .map(|e| (e.offset, e.kind))
            .collect();
        assert_eq!(
            b1,
            vec![
                (
                    16,
                    EventKind::NoteOff {
                        channel: 0,
                        note: 60
                    }
                ),
                (
                    16,
                    EventKind::NoteOn {
                        channel: 0,
                        note: 60,
                        velocity: 105
                    }
                ),
                (
                    16,
                    EventKind::NoteOff {
                        channel: 0,
                        note: 64
                    }
                ),
                (
                    16,
                    EventKind::NoteOn {
                        channel: 0,
                        note: 64,
                        velocity: 105
                    }
                ),
                (
                    16,
                    EventKind::ControlChange {
                        channel: 0,
                        controller: 64,
                        value: 60
                    }
                ),
                (
                    16,
                    EventKind::ControlChange {
                        channel: 0,
                        controller: 64,
                        value: 64
                    }
                ),
            ],
            "sibling fan-out inside drain_midi_stack must preserve pending sibling work and FIFO bursts"
        );

        // --- Part 2: Two block-level custom MIDI generators + pending MidiInput events ---
        // MidiInput (1) + gen_a (2, note=48) + gen_b (3, note=52) -> MidiMerge (4) -> MidiOutput (5).
        let gcfg_a = CustomNodeConfig::new()
            .with("note", 48.0)
            .with("on_process", 1.0);
        let gcfg_b = CustomNodeConfig::new()
            .with("note", 52.0)
            .with("on_process", 1.0);

        let g2 = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::MidiInput,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: gen_spec.clone(),
                        config: gcfg_a,
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Custom {
                        spec: gen_spec.clone(),
                        config: gcfg_b,
                    },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::MidiMerge,
                },
                NodeSpec {
                    id: 5,
                    kind: NodeKind::MidiOutput,
                },
                NodeSpec {
                    id: 6,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 4,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 4,
                    input_port: 1,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 4,
                    input_port: 2,
                },
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
            ],
        };
        let mut plan2 = g2
            .compile_with_registry(48_000.0, 64, true, None, &reg)
            .unwrap();

        // Block 0: MidiInput offset 0 + gen_a(48) + gen_b(52).
        plan2
            .process_with_events(
                [&zeros, &zeros],
                [&mut l, &mut r],
                &[TimedEvent {
                    offset: 0,
                    node: 1,
                    kind: EventKind::NoteOn {
                        channel: 0,
                        note: 72,
                        velocity: 90,
                    },
                }],
            )
            .unwrap();
        // Block 1: MidiInput offset 0 release + pending CC, followed by gen_a retrigger
        //          [Off(48), On(48)] and gen_b retrigger [Off(52), On(52)] during process().
        // Note: all events stay at monotonic offset 0 (avoiding mid-block split where
        // `render_audio_span`'s hardcoded `drain_midi_stack(0)` is tracked for separate core fix).
        plan2
            .process_with_events(
                [&zeros, &zeros],
                [&mut l, &mut r],
                &[
                    TimedEvent {
                        offset: 0,
                        node: 1,
                        kind: EventKind::NoteOff {
                            channel: 0,
                            note: 72,
                        },
                    },
                    TimedEvent {
                        offset: 0,
                        node: 1,
                        kind: EventKind::ControlChange {
                            channel: 0,
                            controller: 1,
                            value: 99,
                        },
                    },
                ],
            )
            .unwrap();
        let p2_b1: Vec<(usize, EventKind)> = plan2
            .midi_output_events()
            .iter()
            .map(|e| (e.offset, e.kind))
            .collect();
        assert!(
            p2_b1.windows(2).all(|w| w[0].0 <= w[1].0),
            "MIDI output timestamps must stay monotonically non-decreasing"
        );
        // MidiInput offset-0 events finish draining `midi_stack` to empty before node processing;
        // then gen_a and gen_b each call `midi_stack.clear()` + `.iter().rev()` + `drain_midi_stack(0)`
        // strictly outside `drain_midi_stack`, preserving all events in exact FIFO sibling order.
        assert_eq!(
            p2_b1,
            vec![
                (
                    0,
                    EventKind::NoteOff {
                        channel: 0,
                        note: 72
                    }
                ),
                (
                    0,
                    EventKind::ControlChange {
                        channel: 0,
                        controller: 1,
                        value: 99
                    }
                ),
                (
                    0,
                    EventKind::NoteOff {
                        channel: 0,
                        note: 48
                    }
                ),
                (
                    0,
                    EventKind::NoteOn {
                        channel: 0,
                        note: 48,
                        velocity: 110
                    }
                ),
                (
                    0,
                    EventKind::NoteOff {
                        channel: 0,
                        note: 52
                    }
                ),
                (
                    0,
                    EventKind::NoteOn {
                        channel: 0,
                        note: 52,
                        velocity: 110
                    }
                ),
            ],
            "block-level custom MIDI sources and pending offset-0 events must all survive in exact order"
        );

        // --- Part 3: Negative control reproducing the original pre-fix red case ---
        // When a source emits reversed [NoteOn(48), NoteOff(48)] while note 48 is already held
        // (matching the pre-fix LIFO reversal bug), MidiMerge suppresses the stacked NoteOn and
        // emits only NoteOff(48), dropping the retrigger!
        let bad_cfg = CustomNodeConfig::new()
            .with("note", 48.0)
            .with("on_process", 1.0)
            .with("reverse_retrigger", 1.0);
        let g_neg = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::Custom {
                        spec: gen_spec,
                        config: bad_cfg,
                    },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::MidiMerge,
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::MidiOutput,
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
            ],
        };
        let mut plan_neg = g_neg
            .compile_with_registry(48_000.0, 64, true, None, &reg)
            .unwrap();
        plan_neg.process([&[0.0; 64], &[0.0; 64]], [&mut l, &mut r]);
        plan_neg.process([&[0.0; 64], &[0.0; 64]], [&mut l, &mut r]);
        let neg_b1: Vec<EventKind> = plan_neg
            .midi_output_events()
            .iter()
            .map(|e| e.kind)
            .collect();
        assert_eq!(
            neg_b1,
            vec![EventKind::NoteOff {
                channel: 0,
                note: 48
            }],
            "reversed [NoteOn, NoteOff] on held note reproduces the exact pre-fix dropped-retrigger failure"
        );
    }
}
