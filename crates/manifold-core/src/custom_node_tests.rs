#[cfg(test)]
mod tests {
    use crate::custom_node::*;
    use crate::events::{EventKind, TimedEvent};
    use crate::graph::{
        Connection, ExecutionPlan, GraphDescription, GraphError, NodeKind, NodeSpec,
    };
    use crate::{MeterPoint, TempoCurve, TempoMap, TempoPoint, TransportSpan, TransportState};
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

    struct BurstMidiNode {
        burst_count: usize,
        on_process: bool,
        phase: usize,
        queue: Vec<(usize, EventKind)>,
    }

    impl BurstMidiNode {
        fn enqueue_phase(&mut self) {
            match self.phase {
                0 => {
                    for n in 48u8..65 {
                        self.queue.push((
                            0,
                            EventKind::NoteOn {
                                channel: 0,
                                note: n,
                                velocity: 100,
                            },
                        ));
                    }
                    self.phase = 1;
                }
                1 => {
                    let pairs = self.burst_count / 2;
                    for i in 0..pairs {
                        let note = 48 + i as u8;
                        self.queue
                            .push((0, EventKind::NoteOff { channel: 0, note }));
                        self.queue.push((
                            0,
                            EventKind::NoteOn {
                                channel: 0,
                                note,
                                velocity: 108,
                            },
                        ));
                    }
                    if self.burst_count % 2 == 1 {
                        self.queue.push((
                            0,
                            EventKind::NoteOff {
                                channel: 0,
                                note: 48 + pairs as u8,
                            },
                        ));
                    }
                    self.phase = 2;
                }
                _ => {}
            }
        }
    }

    impl CustomNode for BurstMidiNode {
        fn process(&mut self, _ctx: &mut CustomProcessCtx<'_>) {
            if self.on_process {
                self.enqueue_phase();
            }
        }

        fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
            false
        }

        fn parameter_target(&self, _id: u32) -> Option<f32> {
            None
        }

        fn send_event(&mut self, event: EventKind) {
            if !self.on_process
                && matches!(event, EventKind::NoteOn { velocity, .. } if velocity > 0)
            {
                self.enqueue_phase();
            }
        }

        fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
            let n = self.queue.len().min(out.len());
            out[..n].copy_from_slice(&self.queue[..n]);
            self.queue.drain(..n);
            n
        }

        fn reset(&mut self) {
            self.phase = 0;
            self.queue.clear();
        }
    }

    struct BurstMidiFactory {
        spec: CustomNodeSpec,
    }

    impl BurstMidiFactory {
        fn new(type_id: &str, with_midi_input: bool) -> Self {
            Self {
                spec: CustomNodeSpec {
                    type_id: type_id.into(),
                    display_name: "Burst MIDI Node".into(),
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

    impl CustomNodeFactory for BurstMidiFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.spec
        }

        fn prepare(
            &self,
            config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(BurstMidiNode {
                burst_count: config.get_f32("burst_count").unwrap_or(2.0) as usize,
                on_process: config.get_f32("on_process").unwrap_or(1.0) >= 0.5,
                phase: 0,
                queue: Vec::new(),
            }))
        }
    }

    #[test]
    fn custom_midi_drain_preserves_fifo_order_and_monotonic_split_block_offsets() {
        let mut reg = NodeRegistry::new();
        reg.register(BurstMidiFactory::new("test/burst-gen", false))
            .unwrap();
        reg.register(BurstMidiFactory::new("test/burst-resp", true))
            .unwrap();
        let gen_spec = Arc::new(reg.get("test/burst-gen").unwrap().spec().clone());
        let resp_spec = Arc::new(reg.get("test/burst-resp").unwrap().spec().clone());
        let zeros = [0.0f32; 64];
        let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);

        // 1. Mid-block split on a block-level custom MIDI source:
        //    MidiInput fires at offset 0 and offset 24; post-split `render_audio_span` MUST emit
        //    custom MIDI bursts at offset 24 (NOT backward to 0!), and every retrigger must keep
        //    strict NoteOff-before-NoteOn FIFO order through MidiMerge.
        let g_split = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::MidiInput,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: gen_spec.clone(),
                        config: CustomNodeConfig::new()
                            .with("burst_count", 2.0)
                            .with("on_process", 1.0),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::MidiMerge,
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::MidiOutput,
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
        let mut plan_split = g_split
            .compile_with_registry(48_000.0, 64, true, None, &reg)
            .unwrap();
        // Block 0 splits at offset 24: segment 0..24 runs phase 0 (17 NoteOns at offset 0),
        // then MidiInput NoteOff(72) fires at offset 24, then segment 24..64 runs phase 1
        // ([NoteOff(48), NoteOn(48)] at offset 24 — strictly monotonic!).
        plan_split
            .process_with_events(
                [&zeros, &zeros],
                [&mut l, &mut r],
                &[
                    TimedEvent {
                        offset: 0,
                        node: 1,
                        kind: EventKind::NoteOn {
                            channel: 0,
                            note: 72,
                            velocity: 90,
                        },
                    },
                    TimedEvent {
                        offset: 24,
                        node: 1,
                        kind: EventKind::NoteOff {
                            channel: 0,
                            note: 72,
                        },
                    },
                ],
            )
            .unwrap();
        let split_evs: Vec<(usize, EventKind)> = plan_split
            .midi_output_events()
            .iter()
            .map(|e| (e.offset, e.kind))
            .collect();
        assert!(
            split_evs.windows(2).all(|w| w[0].0 <= w[1].0),
            "split-block MIDI output timestamps must never go backwards: {split_evs:?}"
        );
        // Last 3 events must be at offset 24: NoteOff(72), NoteOff(48), NoteOn(48).
        assert_eq!(
            &split_evs[split_evs.len() - 3..],
            &[
                (
                    24,
                    EventKind::NoteOff {
                        channel: 0,
                        note: 72
                    }
                ),
                (
                    24,
                    EventKind::NoteOff {
                        channel: 0,
                        note: 48
                    }
                ),
                (
                    24,
                    EventKind::NoteOn {
                        channel: 0,
                        note: 48,
                        velocity: 108
                    }
                ),
            ]
        );

        // 2. Event-driven 33-event overflow at mid-block offset 16:
        //    first 32 events drain via `custom_buf[32]` at offset 16, and the 33rd event spills
        //    into post-`process()` `custom_midi[32]` ALSO at offset 16 (monotonic, zero missing
        //    or duplicated releases!).
        let g_resp = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::MidiInput,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: resp_spec,
                        config: CustomNodeConfig::new()
                            .with("burst_count", 33.0)
                            .with("on_process", 0.0),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::MidiMerge,
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::MidiOutput,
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
        let mut plan_resp = g_resp
            .compile_with_registry(48_000.0, 64, true, None, &reg)
            .unwrap();
        let trig = [TimedEvent {
            offset: 16,
            node: 1,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 36,
                velocity: 100,
            },
        }];
        plan_resp
            .process_with_events([&zeros, &zeros], [&mut l, &mut r], &trig)
            .unwrap();
        assert_eq!(plan_resp.midi_output_events().len(), 17);

        plan_resp
            .process_with_events([&zeros, &zeros], [&mut l, &mut r], &trig)
            .unwrap();
        let resp_evs: Vec<(usize, EventKind)> = plan_resp
            .midi_output_events()
            .iter()
            .map(|e| (e.offset, e.kind))
            .collect();
        assert_eq!(resp_evs.len(), 33);
        assert!(
            resp_evs.iter().all(|&(off, _)| off == 16),
            "all 33 events (32 custom_buf + 1 post-process spillover) must keep monotonic offset 16"
        );
        assert_eq!(
            resp_evs[32].1,
            EventKind::NoteOff {
                channel: 0,
                note: 64
            }
        );

        // Next block must emit zero duplicated releases.
        plan_resp
            .process_with_events([&zeros, &zeros], [&mut l, &mut r], &trig)
            .unwrap();
        assert!(plan_resp.midi_output_events().is_empty());
    }

    #[test]
    fn issue7_pdc_rejection_after_reorder_preserves_order_and_output() {
        // Reproducer from Issue #7:
        // X (1) -> A1 (2) -> A2 (3) -> A3 (4) -> T (5, Sum2 port 0)
        // X (1) -> T (5, Sum2 port 1)
        // T (5) -> B (6, custom node reporting 4-sample latency)
        // T (5) -> Output (7)
        // All active branches start latency-matched (0 samples), so T gets no preallocated aligners.
        struct Lat4Node;
        impl CustomNode for Lat4Node {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let f = ctx.frames();
                let inp = ctx.input_audio(0);
                if let Some([ol, or]) = ctx.output_audio(0) {
                    if let Some([il, ir]) = inp {
                        ol[..f].copy_from_slice(&il[..f]);
                        or[..f].copy_from_slice(&ir[..f]);
                    } else {
                        ol[..f].fill(0.0);
                        or[..f].fill(0.0);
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
                Ok(Box::new(Lat4Node))
            }
        }

        let b_spec = Arc::new(CustomNodeSpec {
            type_id: "test/issue7-lat4".into(),
            display_name: "Issue7 Lat4".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        });
        let mut reg = NodeRegistry::new();
        reg.register(Lat4Factory((*b_spec).clone())).unwrap();

        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Gain { gain: 0.5 },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Gain { gain: 0.5 },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Gain { gain: 0.5 },
                },
                NodeSpec {
                    id: 5,
                    kind: NodeKind::Sum2 {
                        gain_a: 1.0,
                        gain_b: 1.0,
                    },
                },
                NodeSpec {
                    id: 6,
                    kind: NodeKind::Custom {
                        spec: b_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 7,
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
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 5,
                    input_port: 1,
                },
                Connection {
                    from: 5,
                    output_port: 0,
                    to: 6,
                    input_port: 0,
                },
                Connection {
                    from: 5,
                    output_port: 0,
                    to: 7,
                    input_port: 0,
                },
            ],
        };

        let mut plan = graph
            .compile_with_registry(48_000.0, 32, true, None, &reg)
            .unwrap();
        let mut baseline = graph
            .compile_with_registry(48_000.0, 32, true, None, &reg)
            .unwrap();

        let input: Vec<f32> = (0..32).map(|i| (i as f32 * 0.13).sin() * 0.5).collect();
        let (mut bl, mut br) = ([0.0f32; 32], [0.0f32; 32]);
        let (mut l, mut r) = ([0.0f32; 32], [0.0f32; 32]);

        baseline.process([&input, &input], [&mut bl, &mut br]);
        plan.process([&input, &input], [&mut l, &mut r]);
        assert_eq!(l, bl);

        // Disconnect B's input: B is now an independent parked node after T.
        plan.set_route_from(6, 0, None).unwrap();
        plan.assert_scheduling_invariants();
        assert_eq!(plan.node_active(6), Some(false));

        // Attempt to replace T's port 0 (A3 -> T) with B (4-sample latency).
        // This demands a topological reorder (B before T) AND requires a PDC aligner
        // on T's port 1 (X -> T) that was never preallocated.
        let err = plan.set_route_from(5, 0, Some((6, 0)));
        assert_eq!(err, Err(GraphError::RouteChangeUnavailable));

        // Scheduling invariants and observable audio output must be completely preserved!
        plan.assert_scheduling_invariants();
        assert_eq!(plan.latency_samples(), 0);
        assert_eq!(plan.node_active(6), Some(false));
        assert_eq!(plan.node_active(4), Some(true));

        baseline.process([&input, &input], [&mut bl, &mut br]);
        plan.process([&input, &input], [&mut l, &mut r]);
        assert_eq!(l, bl);
        assert_eq!(r, br);

        // Also verify rejected edit preserves idle-sleep state, and a valid cycle rejection
        // leaves state untouched while a subsequent valid reorder still works cleanly.
        plan.set_idle_sleep(true);
        let silence = [0.0f32; 32];
        plan.process([&silence, &silence], [&mut l, &mut r]);
        let sleeping_before = plan.sleeping_node_count();
        assert_eq!(
            plan.set_route_from(5, 0, Some((6, 0))),
            Err(GraphError::RouteChangeUnavailable)
        );
        assert_eq!(
            plan.sleeping_node_count(),
            sleeping_before,
            "rejected PDC edit must not clobber idle-sleep state"
        );
        assert_eq!(
            plan.set_route_from(2, 0, Some((4, 0))),
            Err(GraphError::Cycle)
        );
        plan.assert_scheduling_invariants();
        assert_eq!(plan.sleeping_node_count(), sleeping_before);
    }

    #[test]
    fn issue7_profile_large_graph_live_route_reorder() {
        // Measure worst-case block-boundary live route reorder cost on a 256-node
        // patchable graph (parallel chains + parked tail node reordered to front).
        let n_chain = 250u64;
        let mut nodes = vec![NodeSpec {
            id: 1,
            kind: NodeKind::InputRaw,
        }];
        let mut connections = Vec::new();
        for i in 2..=n_chain {
            nodes.push(NodeSpec {
                id: i,
                kind: NodeKind::Gain { gain: 1.0 },
            });
            connections.push(Connection {
                from: i - 1,
                output_port: 0,
                to: i,
                input_port: 0,
            });
        }
        // Add a Sum2 hub and parked node at the end.
        let sum_id = n_chain + 1;
        let parked_id = n_chain + 2;
        let out_id = n_chain + 3;
        nodes.push(NodeSpec {
            id: sum_id,
            kind: NodeKind::Sum2 {
                gain_a: 1.0,
                gain_b: 1.0,
            },
        });
        nodes.push(NodeSpec {
            id: parked_id,
            kind: NodeKind::Gain { gain: 1.0 },
        });
        nodes.push(NodeSpec {
            id: out_id,
            kind: NodeKind::Output,
        });
        connections.push(Connection {
            from: n_chain,
            output_port: 0,
            to: sum_id,
            input_port: 0,
        });
        connections.push(Connection {
            from: sum_id,
            output_port: 0,
            to: out_id,
            input_port: 0,
        });

        let graph = GraphDescription { nodes, connections };
        let mut plan = graph.compile_patchable(48_000.0, 128).unwrap();

        let iters = 200u32;
        let start = std::time::Instant::now();
        for _ in 0..iters {
            // Reorder parked_id ahead of sum_id, disconnect, then reorder parked_id after sum_id.
            plan.set_route_from(sum_id, 1, Some((parked_id, 0)))
                .unwrap();
            plan.set_route_from(sum_id, 1, None).unwrap();
            plan.set_route_from(parked_id, 0, Some((sum_id, 0)))
                .unwrap();
            plan.set_route_from(parked_id, 0, None).unwrap();
        }
        let elapsed = start.elapsed();
        let per_reorder_us = elapsed.as_secs_f64() * 1e6 / f64::from(iters * 2);
        eprintln!(
            "[issue7-profile] 253-node live reorder: {:.2} us/reorder ({} reorders in {:?})",
            per_reorder_us,
            iters * 2,
            elapsed
        );
        plan.assert_scheduling_invariants();
    }

    type SpanLog = Arc<std::sync::Mutex<Vec<(usize, TransportSpan)>>>;

    struct TransportProbeNode {
        spans: SpanLog,
    }

    impl CustomNode for TransportProbeNode {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            let frames = ctx.frames();
            let span = ctx.transport_span();
            if let Ok(mut log) = self.spans.lock() {
                log.push((frames, span));
            }
            if let Some([out_l, out_r]) = ctx.output_audio(0) {
                for i in 0..frames {
                    let value = span.ppq_at_frame(i, frames) as f32;
                    out_l[i] = value;
                    out_r[i] = value;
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

    struct TransportProbeFactory {
        spec: CustomNodeSpec,
        spans: SpanLog,
    }

    impl TransportProbeFactory {
        fn new(with_midi: bool) -> (Self, SpanLog) {
            let spans = Arc::new(std::sync::Mutex::new(Vec::new()));
            let inputs = if with_midi {
                vec![CustomPortSpec::midi("midi")]
            } else {
                vec![]
            };
            let factory = Self {
                spec: CustomNodeSpec {
                    type_id: if with_midi {
                        "test/transport-probe-midi".into()
                    } else {
                        "test/transport-probe".into()
                    },
                    display_name: "Transport Probe".into(),
                    version: "1.0.0".into(),
                    inputs,
                    outputs: vec![CustomPortSpec::audio("out")],
                    parameters: vec![],
                },
                spans: spans.clone(),
            };
            (factory, spans)
        }
    }

    impl CustomNodeFactory for TransportProbeFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.spec
        }

        fn prepare(
            &self,
            _config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(TransportProbeNode {
                spans: self.spans.clone(),
            }))
        }
    }

    fn transport_probe_plan(with_midi: bool, max_frames: usize) -> (ExecutionPlan, SpanLog) {
        let (factory, spans) = TransportProbeFactory::new(with_midi);
        let spec = Arc::new(factory.spec().clone());
        let mut registry = NodeRegistry::new();
        registry.register(factory).unwrap();
        let graph = if with_midi {
            GraphDescription {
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
            }
        } else {
            GraphDescription {
                nodes: vec![
                    NodeSpec {
                        id: 1,
                        kind: NodeKind::Custom {
                            spec,
                            config: CustomNodeConfig::new(),
                        },
                    },
                    NodeSpec {
                        id: 2,
                        kind: NodeKind::Output,
                    },
                ],
                connections: vec![Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                }],
            }
        };
        let plan = graph
            .compile_with_registry(48_000.0, max_frames, false, None, &registry)
            .unwrap();
        (plan, spans)
    }

    fn multi_segment_map() -> TempoMap {
        TempoMap::new(
            vec![
                TempoPoint {
                    ppq: 0.0,
                    bpm: 100.0,
                    curve: TempoCurve::Step,
                },
                TempoPoint {
                    ppq: 4.0,
                    bpm: 100.0,
                    curve: TempoCurve::Linear,
                },
                TempoPoint {
                    ppq: 8.0,
                    bpm: 160.0,
                    curve: TempoCurve::Exponential,
                },
                TempoPoint {
                    ppq: 16.0,
                    bpm: 80.0,
                    curve: TempoCurve::Step,
                },
            ],
            vec![
                MeterPoint {
                    ppq: 0.0,
                    numerator: 4,
                    denominator: 4,
                },
                MeterPoint {
                    ppq: 4.0,
                    numerator: 7,
                    denominator: 8,
                },
            ],
        )
        .unwrap()
    }

    fn playing_transport() -> TransportState {
        TransportState {
            playing: true,
            tempo_bpm: 120.0,
            ppq_position: 0.0,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
            valid: true,
        }
    }

    fn configure_map_plan(
        plan: &mut ExecutionPlan,
        map: &TempoMap,
        loop_ppq: Option<(f64, f64)>,
        start_sample: u64,
    ) {
        plan.set_transport(playing_transport());
        plan.set_tempo_map(Some(map.clone()));
        plan.set_transport_loop_ppq(loop_ppq);
        plan.set_transport_sample(start_sample);
    }

    fn run_probe_partition(
        map: &TempoMap,
        loop_ppq: Option<(f64, f64)>,
        start_sample: u64,
        partition: &[usize],
        with_events: bool,
    ) -> (Vec<f32>, Vec<(usize, TransportSpan)>, ExecutionPlan) {
        let (mut plan, spans) = transport_probe_plan(with_events, 512);
        configure_map_plan(&mut plan, map, loop_ppq, start_sample);
        let mut output = Vec::new();
        for &frames in partition {
            let zeros = vec![0.0f32; frames];
            let mut left = vec![0.0f32; frames];
            let mut right = vec![0.0f32; frames];
            if with_events {
                let events: Vec<TimedEvent> = if frames == 512 {
                    [100usize, 300, 500]
                        .into_iter()
                        .map(|offset| TimedEvent {
                            offset,
                            node: 1,
                            kind: EventKind::NoteOn {
                                channel: 0,
                                note: 60,
                                velocity: 64,
                            },
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                plan.process_with_events([&zeros, &zeros], [&mut left, &mut right], &events)
                    .unwrap();
            } else {
                plan.process([&zeros, &zeros], [&mut left, &mut right]);
            }
            assert_eq!(left, right);
            output.extend_from_slice(&left);
        }
        let logged = spans.lock().unwrap().clone();
        (output, logged, plan)
    }

    fn assert_close_f64(actual: f64, expected: f64, tolerance: f64, label: &str) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "{label}: actual={actual:.12} expected={expected:.12}"
        );
    }

    #[test]
    fn transport_span_tracks_piecewise_tempo_meter_and_mid_block_loop_wrap() {
        let map = multi_segment_map();
        let sample_rate = 48_000.0;
        let loop_ppq = Some((4.0, 12.0));
        let frames = 512usize;

        // Step segment at 100 BPM in 4/4.
        let (out, log, plan) = run_probe_partition(&map, loop_ppq, 0, &[frames], false);
        assert_eq!(log.len(), 1);
        let step_span = log[0].1;
        assert_eq!(
            step_span,
            map.span_for_block(0, frames, sample_rate, loop_ppq)
        );
        assert!(step_span.valid);
        assert_eq!((step_span.time_sig_num, step_span.time_sig_den), (4, 4));
        assert_close_f64(step_span.start_ppq, 0.0, 1e-12, "step start");
        assert_close_f64(
            step_span.end_ppq,
            frames as f64 / sample_rate * (100.0 / 60.0),
            1e-9,
            "step end",
        );
        assert_close_f64(step_span.start_bpm, 100.0, 1e-12, "step bpm start");
        assert_close_f64(step_span.end_bpm, 100.0, 1e-12, "step bpm end");
        assert_eq!(step_span.loop_wrap_sample, -1);
        assert_eq!(step_span.loop_start_ppq, 4.0);
        assert_eq!(step_span.loop_end_ppq, 12.0);
        assert_eq!(plan.transport_span(), step_span);
        for (i, &sample) in out.iter().enumerate() {
            let expected = map.sample_to_ppq(i as u64, sample_rate) as f32;
            assert!((sample - expected).abs() <= 1e-6, "step frame {i}");
        }

        // Linear ramp (4..8 PPQ, 100 -> 160 BPM) now in 7/8 meter.
        let linear_start = map.ppq_to_sample(5.0, sample_rate).round() as u64;
        let (out, log, _plan) = run_probe_partition(&map, loop_ppq, linear_start, &[frames], false);
        assert_eq!(log.len(), 1);
        let linear_span = log[0].1;
        assert_eq!(
            linear_span,
            map.span_for_block(linear_start, frames, sample_rate, loop_ppq)
        );
        assert!(linear_span.valid);
        assert_eq!((linear_span.time_sig_num, linear_span.time_sig_den), (7, 8));
        assert!(linear_span.end_bpm > linear_span.start_bpm);
        assert_eq!(linear_span.loop_wrap_sample, -1);
        assert_eq!(
            linear_span.bar_start_ppq,
            map.bar_beat_at_ppq(linear_span.start_ppq).bar_start_ppq
        );
        for frame in [0usize, 127, 255, 383, 511] {
            let expected = map.seconds_to_ppq((linear_start + frame as u64) as f64 / sample_rate);
            assert_close_f64(
                linear_span.ppq_at_frame(frame, frames),
                expected,
                1e-7,
                &format!("linear frame {frame}"),
            );
        }
        assert_eq!(out.len(), frames);

        // Exponential ramp (8..16 PPQ, 160 -> 80 BPM) in 7/8 meter.
        let exp_start = map.ppq_to_sample(9.5, sample_rate).round() as u64;
        let (_out, log, _plan) = run_probe_partition(&map, loop_ppq, exp_start, &[frames], false);
        assert_eq!(log.len(), 1);
        let exp_span = log[0].1;
        assert_eq!(
            exp_span,
            map.span_for_block(exp_start, frames, sample_rate, loop_ppq)
        );
        assert!(exp_span.valid);
        assert_eq!((exp_span.time_sig_num, exp_span.time_sig_den), (7, 8));
        assert!(exp_span.end_bpm < exp_span.start_bpm);
        assert_eq!(exp_span.loop_wrap_sample, -1);
        for frame in [0usize, 127, 255, 383, 511] {
            let expected = map.seconds_to_ppq((exp_start + frame as u64) as f64 / sample_rate);
            assert_close_f64(
                exp_span.ppq_at_frame(frame, frames),
                expected,
                1e-6,
                &format!("exponential frame {frame}"),
            );
        }

        // Mid-block loop wrap across loop_end_ppq = 12.
        let loop_end_sample = (map.ppq_to_seconds(12.0) * sample_rate).floor() as u64;
        let wrap_start = loop_end_sample - 256;
        let (_out, log, plan) = run_probe_partition(&map, loop_ppq, wrap_start, &[frames], false);
        assert_eq!(log.len(), 1);
        let wrap_span = log[0].1;
        assert_eq!(
            wrap_span,
            map.span_for_block(wrap_start, frames, sample_rate, loop_ppq)
        );
        assert!(wrap_span.valid);
        assert_eq!(wrap_span.loop_wrap_sample, 256);
        assert_eq!(wrap_span.loop_start_ppq, 4.0);
        assert_eq!(wrap_span.loop_end_ppq, 12.0);
        assert_eq!((wrap_span.time_sig_num, wrap_span.time_sig_den), (7, 8));
        assert!(wrap_span.start_ppq < 12.0 && wrap_span.start_ppq > 11.9);
        assert!(wrap_span.end_ppq > 4.0 && wrap_span.end_ppq < 4.2);
        assert!(wrap_span.start_bpm > 80.0 && wrap_span.start_bpm < 160.0);
        assert!(wrap_span.end_bpm > 100.0 && wrap_span.end_bpm < 160.0);
        assert!(wrap_span.ppq_at_frame(255, frames) < wrap_span.loop_end_ppq);
        assert_close_f64(
            wrap_span.ppq_at_frame(256, frames),
            wrap_span.loop_start_ppq,
            1e-12,
            "wrap frame lands on loop start",
        );
        assert!(wrap_span.ppq_at_frame(257, frames) > wrap_span.loop_start_ppq);
        assert_eq!(wrap_span.ppq_at_frame(frames, frames), wrap_span.end_ppq);
        assert_eq!(plan.transport_sample(), wrap_start + frames as u64);
        assert_eq!(plan.transport_span(), wrap_span);
        assert_close_f64(
            plan.transport().ppq_position,
            wrap_span.end_ppq,
            1e-12,
            "post-block transport ppq",
        );
        assert_close_f64(
            plan.transport().tempo_bpm,
            wrap_span.end_bpm,
            1e-12,
            "post-block transport bpm",
        );
        assert_eq!(
            (plan.transport().time_sig_num, plan.transport().time_sig_den),
            (7, 8)
        );
    }

    #[test]
    fn tempo_map_span_is_partition_invariant_across_irregular_blocks_and_midi_splits() {
        let map = multi_segment_map();
        let sample_rate = 48_000.0;
        let loop_ppq = Some((4.0, 12.0));
        let loop_end_sample = (map.ppq_to_seconds(12.0) * sample_rate).floor() as u64;
        let start_sample = loop_end_sample - 256;
        let total_frames = 512usize;

        let (baseline_out, baseline_log, baseline_plan) =
            run_probe_partition(&map, loop_ppq, start_sample, &[total_frames], false);
        assert_eq!(baseline_log.len(), 1);
        assert_eq!(baseline_log[0].0, total_frames);
        assert_eq!(baseline_log[0].1.loop_wrap_sample, 256);
        assert_eq!(baseline_plan.transport_sample(), start_sample + 512);

        let irregular = [17usize, 64, 113, 29, 128, 161];
        assert_eq!(irregular.iter().sum::<usize>(), total_frames);
        let (irregular_out, irregular_log, _plan) =
            run_probe_partition(&map, loop_ppq, start_sample, &irregular, false);
        assert_eq!(
            irregular_log.iter().map(|&(f, _)| f).collect::<Vec<_>>(),
            irregular.to_vec()
        );
        let mut offset = start_sample;
        for &(frames, span) in &irregular_log {
            assert_eq!(
                span,
                map.span_for_block(offset, frames, sample_rate, loop_ppq)
            );
            offset += frames as u64;
        }

        let single = vec![1usize; total_frames];
        let (single_out, single_log, _plan) =
            run_probe_partition(&map, loop_ppq, start_sample, &single, false);
        assert_eq!(single_log.len(), total_frames);
        for (index, &(frames, span)) in single_log.iter().enumerate() {
            let offset = start_sample + index as u64;
            assert_eq!(frames, 1);
            assert_eq!(span, map.span_for_block(offset, 1, sample_rate, loop_ppq));
            assert!(span.valid);
            assert!(span.end_ppq > span.start_ppq || span.loop_wrap_sample >= 0);
        }

        let (event_out, event_log, _plan) =
            run_probe_partition(&map, loop_ppq, start_sample, &[total_frames], true);
        assert_eq!(
            event_log.iter().map(|&(f, _)| f).collect::<Vec<_>>(),
            vec![100, 200, 200, 12]
        );
        let mut offset = start_sample;
        for &(frames, span) in &event_log {
            assert_eq!(
                span,
                map.span_for_block(offset, frames, sample_rate, loop_ppq)
            );
            offset += frames as u64;
        }

        // Partition-invariant to within sub-sample loop-wrap quantization.
        let tolerance = 2e-4_f32;
        for ((i, &baseline), &irregular_sample) in
            baseline_out.iter().enumerate().zip(&irregular_out)
        {
            assert!(
                (baseline - irregular_sample).abs() <= tolerance,
                "irregular partition drift at frame {i}: {baseline} vs {irregular_sample}"
            );
        }
        for ((i, &baseline), &single_sample) in baseline_out.iter().enumerate().zip(&single_out) {
            assert!(
                (baseline - single_sample).abs() <= tolerance,
                "single-sample partition drift at frame {i}: {baseline} vs {single_sample}"
            );
        }
        for ((i, &baseline), &event_sample) in baseline_out.iter().enumerate().zip(&event_out) {
            assert!(
                (baseline - event_sample).abs() <= tolerance,
                "event-split drift at frame {i}: {baseline} vs {event_sample}"
            );
        }
    }

    #[test]
    fn paused_tempo_map_span_is_stationary_and_seek_refreshes_transport() {
        let map = multi_segment_map();
        let sample_rate = 48_000.0;
        let (mut plan, spans) = transport_probe_plan(false, 128);
        plan.set_transport(TransportState {
            playing: false,
            tempo_bpm: 120.0,
            ppq_position: 0.0,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
            valid: true,
        });
        plan.set_tempo_map(Some(map.clone()));
        // Invalid loop bounds normalize to no loop.
        plan.set_transport_loop_ppq(Some((4.0, 4.0)));
        plan.set_transport_loop_ppq(Some((f64::NAN, 12.0)));

        let seek_sample = map.ppq_to_sample(10.0, sample_rate).round() as u64;
        plan.set_transport_sample(seek_sample);
        let expected_ppq = map.sample_to_ppq(seek_sample, sample_rate);
        let expected_bar = map.bar_beat_at_ppq(expected_ppq);
        let expected_bpm = map.tempo_at_ppq(expected_ppq);
        assert_eq!(plan.transport_sample(), seek_sample);
        assert_close_f64(
            plan.transport().ppq_position,
            expected_ppq,
            1e-9,
            "seek transport ppq",
        );
        assert_close_f64(
            plan.transport().tempo_bpm,
            expected_bpm,
            1e-9,
            "seek transport bpm",
        );
        assert_close_f64(
            plan.transport().bar_start_ppq,
            expected_bar.bar_start_ppq,
            1e-9,
            "seek transport bar start",
        );
        assert_eq!(
            (plan.transport().time_sig_num, plan.transport().time_sig_den),
            (expected_bar.numerator, expected_bar.denominator)
        );
        assert_eq!(
            (plan.transport().time_sig_num, plan.transport().time_sig_den),
            (7, 8)
        );

        let zeros = [0.0f32; 128];
        let mut left = [0.0f32; 128];
        let mut right = [0.0f32; 128];
        plan.process([&zeros, &zeros], [&mut left, &mut right]);
        assert_eq!(left, right);
        let logged = spans.lock().unwrap().clone();
        assert_eq!(logged.len(), 1);
        let span = logged[0].1;
        assert!(span.valid);
        assert_eq!(span.start_ppq, span.end_ppq);
        assert_close_f64(span.start_ppq, expected_ppq, 1e-9, "paused ppq");
        assert_close_f64(span.start_bpm, expected_bpm, 1e-9, "paused bpm");
        assert_eq!(span.start_bpm, span.end_bpm);
        assert_eq!(span.loop_wrap_sample, -1);
        assert_eq!(span.loop_start_ppq, 0.0);
        assert_eq!(span.loop_end_ppq, 0.0);
        assert_close_f64(
            span.bar_start_ppq,
            expected_bar.bar_start_ppq,
            1e-9,
            "paused bar start",
        );
        assert_eq!(
            (span.time_sig_num, span.time_sig_den),
            (expected_bar.numerator, expected_bar.denominator)
        );
        assert_eq!(span.ppq_at_frame(0, 128), span.start_ppq);
        assert_eq!(span.ppq_at_frame(127, 128), span.start_ppq);
        assert_eq!(plan.transport_sample(), seek_sample);
        let expected_f32 = span.start_ppq as f32;
        assert!(left.iter().all(|&sample| sample == expected_f32));

        // Seeking into the 4/4 region refreshes meter and bar fields.
        let early_sample = map.ppq_to_sample(2.0, sample_rate).round() as u64;
        plan.set_transport_sample(early_sample);
        let early_ppq = map.sample_to_ppq(early_sample, sample_rate);
        assert_eq!(plan.transport_sample(), early_sample);
        assert_close_f64(
            plan.transport().ppq_position,
            early_ppq,
            1e-9,
            "early seek ppq",
        );
        assert_eq!(
            (plan.transport().time_sig_num, plan.transport().time_sig_den),
            (4, 4)
        );
        assert_close_f64(plan.transport().bar_start_ppq, 0.0, 1e-9, "early bar");
        plan.process([&zeros, &zeros], [&mut left, &mut right]);
        let logged = spans.lock().unwrap().clone();
        let early_span = logged.last().unwrap().1;
        assert_eq!(early_span.start_ppq, early_span.end_ppq);
        assert_eq!((early_span.time_sig_num, early_span.time_sig_den), (4, 4));
        assert_eq!(plan.transport_sample(), early_sample);
    }

    #[test]
    fn legacy_transport_state_without_tempo_map_fills_constant_bpm_span() {
        let (mut plan, spans) = transport_probe_plan(false, 512);
        let transport = TransportState {
            playing: true,
            tempo_bpm: 120.0,
            ppq_position: 1.5,
            bar_start_ppq: 1.0,
            time_sig_num: 3,
            time_sig_den: 4,
            valid: true,
        };
        plan.set_transport(transport);
        let frames = 480usize;
        let zeros = [0.0f32; 480];
        let mut left = [0.0f32; 480];
        let mut right = [0.0f32; 480];
        plan.process([&zeros, &zeros], [&mut left, &mut right]);
        assert_eq!(left, right);
        let logged = spans.lock().unwrap().clone();
        assert_eq!(logged.len(), 1);
        let span = logged[0].1;
        let delta_ppq = frames as f64 / 48_000.0 * (120.0 / 60.0);
        assert!(span.valid);
        assert_close_f64(span.start_ppq, 1.5, 1e-12, "legacy start");
        assert_close_f64(span.end_ppq, 1.5 + delta_ppq, 1e-12, "legacy end");
        assert_close_f64(span.start_bpm, 120.0, 1e-12, "legacy bpm start");
        assert_close_f64(span.end_bpm, 120.0, 1e-12, "legacy bpm end");
        assert_close_f64(span.bar_start_ppq, 1.0, 1e-12, "legacy bar");
        assert_eq!((span.time_sig_num, span.time_sig_den), (3, 4));
        assert_eq!(span.loop_start_ppq, 0.0);
        assert_eq!(span.loop_end_ppq, 0.0);
        assert_eq!(span.loop_wrap_sample, -1);
        assert_eq!(span, transport.to_span(frames, 48_000.0));
        for (i, &sample) in left.iter().enumerate() {
            let expected = (1.5 + delta_ppq * i as f64 / frames as f64) as f32;
            assert!((sample - expected).abs() <= 1e-5, "legacy frame {i}");
        }
        assert_close_f64(
            plan.transport().ppq_position,
            1.5 + delta_ppq,
            1e-12,
            "legacy post-block ppq",
        );
        assert_eq!(plan.transport_sample(), 0);

        // Paused legacy transport stays stationary.
        plan.set_transport(TransportState {
            playing: false,
            tempo_bpm: 90.0,
            ppq_position: 3.25,
            bar_start_ppq: 3.0,
            time_sig_num: 4,
            time_sig_den: 4,
            valid: true,
        });
        let short = [0.0f32; 64];
        let mut out_l = [0.0f32; 64];
        let mut out_r = [0.0f32; 64];
        plan.process([&short, &short], [&mut out_l, &mut out_r]);
        let logged = spans.lock().unwrap().clone();
        let paused_span = logged.last().unwrap().1;
        assert!(paused_span.valid);
        assert_eq!(paused_span.start_ppq, 3.25);
        assert_eq!(paused_span.end_ppq, 3.25);
        assert_eq!(paused_span.start_bpm, 90.0);
        assert_eq!(paused_span.end_bpm, 90.0);
        assert_close_f64(
            plan.transport().ppq_position,
            3.25,
            1e-12,
            "legacy paused ppq",
        );

        // Invalid transport yields an inactive span, and a non-positive BPM does too.
        plan.set_transport(TransportState::inactive());
        plan.process([&short, &short], [&mut out_l, &mut out_r]);
        let logged = spans.lock().unwrap().clone();
        assert!(!logged.last().unwrap().1.valid);
        let bad_tempo = TransportState {
            playing: true,
            tempo_bpm: 0.0,
            ppq_position: 2.0,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
            valid: true,
        };
        assert!(!bad_tempo.to_span(64, 48_000.0).valid);
        assert!(!bad_tempo.to_span(64, 0.0).valid);
    }

    #[test]
    fn set_transport_and_loop_setters_refresh_map_cursor_in_any_order() {
        let map = multi_segment_map();
        let sample_rate = 48_000.0;
        let (mut plan, _spans) = transport_probe_plan(false, 128);
        let seek_sample = map.ppq_to_sample(10.0, sample_rate).round() as u64;
        plan.set_tempo_map(Some(map.clone()));
        plan.set_transport_sample(seek_sample);

        // Transport is not yet valid, so the seek above cannot refresh it.
        assert!(!plan.transport().valid);
        // Stale host-provided fields must be replaced from the map immediately.
        plan.set_transport(TransportState {
            playing: true,
            tempo_bpm: 999.0,
            ppq_position: 1234.0,
            bar_start_ppq: 1230.0,
            time_sig_num: 3,
            time_sig_den: 4,
            valid: true,
        });
        let expected_ppq = map.sample_to_ppq(seek_sample, sample_rate);
        let expected_bpm = map.tempo_at_ppq(expected_ppq);
        let expected_bar = map.bar_beat_at_ppq(expected_ppq);
        assert_close_f64(
            plan.transport().ppq_position,
            expected_ppq,
            1e-9,
            "set_transport refresh ppq",
        );
        assert_close_f64(
            plan.transport().tempo_bpm,
            expected_bpm,
            1e-9,
            "set_transport refresh bpm",
        );
        assert_close_f64(
            plan.transport().bar_start_ppq,
            expected_bar.bar_start_ppq,
            1e-9,
            "set_transport refresh bar start",
        );
        assert_eq!(
            (plan.transport().time_sig_num, plan.transport().time_sig_den),
            (expected_bar.numerator, expected_bar.denominator)
        );
        assert_eq!(
            (plan.transport().time_sig_num, plan.transport().time_sig_den),
            (7, 8)
        );

        let zeros = [0.0f32; 128];
        let mut left = [0.0f32; 128];
        let mut right = [0.0f32; 128];
        plan.process([&zeros, &zeros], [&mut left, &mut right]);
        assert!(plan.transport_span().valid);
        plan.set_transport(TransportState::inactive());
        assert!(!plan.transport_span().valid);
        assert_eq!(plan.transport_span(), TransportSpan::inactive());

        // Changing the loop refreshes the cursor from the map as well.
        let outside_sample = map.ppq_to_sample(13.0, sample_rate).round() as u64;
        plan.set_transport(playing_transport());
        plan.set_transport_sample(outside_sample);
        let unfolded_ppq = map.sample_to_ppq(outside_sample, sample_rate);
        assert_close_f64(
            plan.transport().ppq_position,
            unfolded_ppq,
            1e-9,
            "unlooped cursor ppq",
        );
        plan.set_transport_loop_ppq(Some((4.0, 12.0)));
        let folded = map
            .span_for_block(outside_sample, 0, sample_rate, Some((4.0, 12.0)))
            .start_ppq;
        assert!(folded < 12.0);
        assert_close_f64(
            plan.transport().ppq_position,
            folded,
            1e-9,
            "looped setter refresh ppq",
        );
    }

    #[test]
    fn reset_and_live_state_transfer_carry_transport_cursor_without_touching_tempo_map() {
        let map = multi_segment_map();
        let sample_rate = 48_000.0;
        let loop_ppq = Some((4.0, 12.0));
        let start_sample = map.ppq_to_sample(5.0, sample_rate).round() as u64 - 30;
        let (mut previous, _previous_spans) = transport_probe_plan(false, 128);
        configure_map_plan(&mut previous, &map, loop_ppq, start_sample);
        let block = 64usize;
        let zeros = vec![0.0f32; block];
        let mut left = vec![0.0f32; block];
        let mut right = vec![0.0f32; block];
        previous.process([&zeros, &zeros], [&mut left, &mut right]);
        assert_eq!(previous.transport_sample(), start_sample + block as u64);
        let previous_span = previous.transport_span();
        let previous_transport = previous.transport();
        assert!(previous_span.valid);

        let (mut next, next_spans) = transport_probe_plan(false, 128);
        next.set_tempo_map(Some(map.clone()));
        assert!(!next.transport().valid);
        let _ = next.transfer_live_state_from(&mut previous);
        assert_eq!(next.transport_sample(), previous.transport_sample());
        assert_eq!(next.transport_span(), previous_span);
        assert_eq!(next.transport().valid, previous_transport.valid);
        assert_eq!(next.transport().playing, previous_transport.playing);
        assert_close_f64(
            next.transport().ppq_position,
            previous_transport.ppq_position,
            1e-9,
            "transferred transport ppq",
        );
        assert_close_f64(
            next.transport().tempo_bpm,
            previous_transport.tempo_bpm,
            1e-9,
            "transferred transport bpm",
        );
        assert_eq!(
            (next.transport().time_sig_num, next.transport().time_sig_den),
            (
                previous_transport.time_sig_num,
                previous_transport.time_sig_den
            )
        );
        // The new plan's own tempo map is retained untouched.
        assert_eq!(next.tempo_map(), Some(&map));

        // The carried loop bounds apply to the next plan's subsequent block.
        let continue_block = 32usize;
        let zeros32 = vec![0.0f32; continue_block];
        let mut l32 = vec![0.0f32; continue_block];
        let mut r32 = vec![0.0f32; continue_block];
        next.process([&zeros32, &zeros32], [&mut l32, &mut r32]);
        let logged = next_spans.lock().unwrap().clone();
        assert_eq!(logged.len(), 1);
        assert_eq!(
            logged[0].1,
            map.span_for_block(
                start_sample + block as u64,
                continue_block,
                sample_rate,
                loop_ppq
            )
        );
        assert_eq!(
            next.transport_sample(),
            start_sample + (block + continue_block) as u64
        );

        // reset_processing clears the rendered span but keeps the cursor.
        let cursor_before_reset = previous.transport_sample();
        previous.reset_processing();
        assert!(!previous.transport_span().valid);
        assert_eq!(previous.transport_span(), TransportSpan::inactive());
        assert_eq!(previous.transport_sample(), cursor_before_reset);
        assert_eq!(previous.tempo_map(), Some(&map));
    }

    /// Custom sequencer emitting sample-accurate timed MIDI via `drain_midi_output_timed`
    /// plus a per-sample gate CV output, driven strictly by `ctx.transport_span()`.
    struct TimedSeqNode {
        events: [(usize, EventKind); 16],
        event_count: usize,
        last_step: i64,
        active_note: Option<u8>,
    }

    impl CustomNode for TimedSeqNode {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            let frames = ctx.frames();
            let span = ctx.transport_span();
            self.event_count = 0;
            let mut gate = [0.0f32; 512];
            if span.valid && frames > 0 {
                for (frame, gate_slot) in gate.iter_mut().enumerate().take(frames) {
                    let ppq = span.ppq_at_frame(frame, frames);
                    let step = (ppq * 4.0).floor() as i64;
                    let phase = (ppq * 4.0) - step as f64;
                    if step != self.last_step {
                        if let Some(prev) = self.active_note.take()
                            && self.event_count < self.events.len()
                        {
                            self.events[self.event_count] = (
                                frame,
                                EventKind::NoteOff {
                                    channel: 0,
                                    note: prev,
                                },
                            );
                            self.event_count += 1;
                        }
                        let note = 60 + (step.rem_euclid(5) as u8) * 2;
                        if self.event_count < self.events.len() {
                            self.events[self.event_count] = (
                                frame,
                                EventKind::NoteOn {
                                    channel: 0,
                                    note,
                                    velocity: 108,
                                },
                            );
                            self.event_count += 1;
                        }
                        self.active_note = Some(note);
                        self.last_step = step;
                    } else if phase >= 0.5
                        && let Some(prev) = self.active_note.take()
                        && self.event_count < self.events.len()
                    {
                        self.events[self.event_count] = (
                            frame,
                            EventKind::NoteOff {
                                channel: 0,
                                note: prev,
                            },
                        );
                        self.event_count += 1;
                    }
                    *gate_slot = if self.active_note.is_some() { 1.0 } else { 0.0 };
                }
            }
            if let Some(out) = ctx.output_control(1) {
                out.copy_from_slice(&gate[..frames]);
            }
        }
        fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
            false
        }
        fn parameter_target(&self, _id: u32) -> Option<f32> {
            None
        }
        fn drain_midi_output_timed(&mut self, out: &mut [(usize, usize, EventKind)]) -> usize {
            let n = self.event_count.min(out.len());
            for (dst, &(off, ev)) in out[..n].iter_mut().zip(&self.events[..n]) {
                *dst = (0, off, ev);
            }
            self.event_count = 0;
            n
        }
    }

    struct TimedSeqFactory(CustomNodeSpec);
    impl TimedSeqFactory {
        fn new() -> Self {
            Self(CustomNodeSpec {
                type_id: "test/timed-seq".into(),
                display_name: "Timed Seq".into(),
                version: "1.0.0".into(),
                inputs: vec![],
                outputs: vec![
                    CustomPortSpec::midi("midi"),
                    CustomPortSpec::control("gate"),
                ],
                parameters: vec![],
            })
        }
    }
    impl CustomNodeFactory for TimedSeqFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.0
        }
        fn prepare(
            &self,
            _config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(TimedSeqNode {
                events: [(0, EventKind::AllNotesOff); 16],
                event_count: 0,
                last_step: i64::MIN,
                active_note: None,
            }))
        }
    }

    #[test]
    fn custom_timed_midi_output_is_bit_exact_across_irregular_block_partitions() {
        let map = TempoMap::new(
            vec![
                TempoPoint {
                    ppq: 0.0,
                    bpm: 120.0,
                    curve: TempoCurve::Linear,
                },
                TempoPoint {
                    ppq: 4.0,
                    bpm: 180.0,
                    curve: TempoCurve::Step,
                },
            ],
            Vec::new(),
        )
        .unwrap();

        let render_with_blocks =
            |blocks: &[usize]| -> (Vec<f32>, Vec<f32>, Vec<(usize, EventKind)>) {
                let factory = TimedSeqFactory::new();
                let spec = Arc::new(factory.spec().clone());
                let mut registry = NodeRegistry::new();
                registry.register(factory).unwrap();
                let graph = GraphDescription {
                    nodes: vec![
                        NodeSpec {
                            id: 1,
                            kind: NodeKind::Custom {
                                spec,
                                config: CustomNodeConfig::new(),
                            },
                        },
                        NodeSpec {
                            id: 2,
                            kind: NodeKind::VoiceSynth,
                        },
                        NodeSpec {
                            id: 3,
                            kind: NodeKind::Output,
                        },
                        NodeSpec {
                            id: 4,
                            kind: NodeKind::MidiOutput,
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
                            to: 4,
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
                    .compile_with_registry(48_000.0, 512, false, None, &registry)
                    .unwrap();
                plan.set_tempo_map(Some(map.clone()));
                plan.set_transport_sample(0);
                plan.set_transport(TransportState {
                    playing: true,
                    tempo_bpm: 120.0,
                    ppq_position: 0.0,
                    bar_start_ppq: 0.0,
                    time_sig_num: 4,
                    time_sig_den: 4,
                    valid: true,
                });
                let total: usize = blocks.iter().sum();
                let mut out_l = Vec::with_capacity(total);
                let mut out_r = Vec::with_capacity(total);
                let mut midi_log = Vec::new();
                let mut cursor = 0usize;
                for &b in blocks {
                    let zeros = vec![0.0f32; b];
                    let mut l = vec![0.0f32; b];
                    let mut r = vec![0.0f32; b];
                    plan.process([&zeros, &zeros], [&mut l, &mut r]);
                    for ev in plan.midi_output_events() {
                        midi_log.push((cursor + ev.offset, ev.kind));
                    }
                    out_l.extend_from_slice(&l);
                    out_r.extend_from_slice(&r);
                    cursor += b;
                }
                (out_l, out_r, midi_log)
            };

        let total = 24_000usize;
        let uniform: Vec<usize> = std::iter::repeat_n(512, total / 512)
            .chain(std::iter::once(total % 512).filter(|&r| r > 0))
            .collect();
        let pattern = [17usize, 64, 113, 29, 128, 161];
        let mut irregular = Vec::new();
        let mut rem = total;
        let mut idx = 0;
        while rem > 0 {
            let chunk = pattern[idx % pattern.len()].min(rem);
            irregular.push(chunk);
            rem -= chunk;
            idx += 1;
        }

        let (ul, ur, umidi) = render_with_blocks(&uniform);
        let (il, ir, imidi) = render_with_blocks(&irregular);
        assert!(
            umidi.len() >= 8,
            "expected multiple NoteOn/NoteOff events across 0.5s, got {}",
            umidi.len()
        );
        assert_eq!(
            umidi, imidi,
            "timed MIDI events must match sample-for-sample"
        );
        let max_diff = ul
            .iter()
            .zip(&il)
            .chain(ur.iter().zip(&ir))
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert_eq!(
            max_diff, 0.0,
            "custom timed MIDI -> VoiceSynth must be 0.000e0 bit-exact across irregular blocks (got {max_diff})"
        );
        let peak = ul.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
        assert!(
            peak > 0.05,
            "expected audible synth output, got peak={peak}"
        );
    }

    #[test]
    fn timed_midi_split_with_feedback_send_overwrites_ring_instead_of_accumulating_stale_samples() {
        // Regression for Grug Round 75 P0 #1: a timed custom MIDI node splitting a block
        // upstream of FeedbackSend -> FeedbackReturn must NOT cause sub-span 2+ to accumulate
        // onto stale ring samples from a full ring period earlier.
        struct MidBlockMidiGen {
            sample: usize,
            pending: Vec<(usize, EventKind)>,
        }
        impl CustomNode for MidBlockMidiGen {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                self.pending.clear();
                let frames = ctx.frames();
                for i in 0..frames {
                    let s = self.sample + i;
                    if s % 128 == 64 {
                        self.pending.push((
                            i,
                            EventKind::NoteOn {
                                channel: 0,
                                note: 60,
                                velocity: 120,
                            },
                        ));
                    } else if s % 256 == 220 {
                        self.pending.push((
                            i,
                            EventKind::NoteOff {
                                channel: 0,
                                note: 60,
                            },
                        ));
                    }
                }
                self.sample += frames;
            }
            fn drain_midi_output_timed(&mut self, out: &mut [(usize, usize, EventKind)]) -> usize {
                let n = self.pending.len().min(out.len());
                for (dst, &(off, ev)) in out[..n].iter_mut().zip(&self.pending[..n]) {
                    *dst = (0, off, ev);
                }
                self.pending.clear();
                n
            }
            fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
                false
            }
            fn parameter_target(&self, _id: u32) -> Option<f32> {
                None
            }
            fn reset(&mut self) {
                self.sample = 0;
                self.pending.clear();
            }
        }
        struct MidBlockMidiGenFactory {
            spec: CustomNodeSpec,
        }
        impl CustomNodeFactory for MidBlockMidiGenFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.spec
            }
            fn prepare(
                &self,
                _config: &CustomNodeConfig,
                _sample_rate: f32,
                _max_frames: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(MidBlockMidiGen {
                    sample: 0,
                    pending: Vec::new(),
                }))
            }
        }

        let spec = Arc::new(CustomNodeSpec {
            type_id: "test/mid-block-midi-fb".into(),
            display_name: "MidBlockMidiFb".into(),
            version: "1.0.0".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::midi("midi")],
            parameters: vec![],
        });
        let mut registry = NodeRegistry::new();
        registry
            .register(MidBlockMidiGenFactory {
                spec: (*spec).clone(),
            })
            .unwrap();

        let render = |block_size: usize, total_frames: usize| -> Vec<f32> {
            let graph = GraphDescription {
                nodes: vec![
                    NodeSpec {
                        id: 1,
                        kind: NodeKind::Custom {
                            spec: spec.clone(),
                            config: CustomNodeConfig::new(),
                        },
                    },
                    NodeSpec {
                        id: 2,
                        kind: NodeKind::VoiceSynth,
                    },
                    NodeSpec {
                        id: 3,
                        kind: NodeKind::FeedbackReturn {
                            bus_id: 0,
                            max_delay_ms: 10.0,
                        },
                    },
                    NodeSpec {
                        id: 4,
                        kind: NodeKind::Sum2 {
                            gain_a: 0.7,
                            gain_b: 0.35,
                        },
                    },
                    NodeSpec {
                        id: 5,
                        kind: NodeKind::FeedbackSend {
                            bus_id: 0,
                            max_delay_ms: 10.0,
                        },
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
                    Connection {
                        from: 5,
                        output_port: 0,
                        to: 6,
                        input_port: 0,
                    },
                ],
            };
            let mut plan = graph
                .compile_with_registry(48_000.0, 256, false, None, &registry)
                .unwrap();
            assert!(plan.set_parameter(2, 1, 0.001)); // fast VoiceSynth attack
            assert!(plan.set_parameter(2, 5, 0.5)); // VoiceSynth level
            assert!(plan.set_parameter(3, 0, 4.0)); // FeedbackReturn delay_ms
            assert!(plan.set_parameter(5, 0, 0.6)); // FeedbackSend gain
            let mut out = Vec::with_capacity(total_frames);
            let mut done = 0;
            while done < total_frames {
                let b = block_size.min(total_frames - done);
                let z = vec![0.0f32; b];
                let mut l = vec![0.0f32; b];
                let mut r = vec![0.0f32; b];
                plan.process([&z, &z], [&mut l, &mut r]);
                out.extend_from_slice(&l);
                done += b;
            }
            out
        };

        // Run past multiple feedback-ring wraps (8 ms @ 48 kHz = 384 samples -> power-of-two ring 1024).
        let total = 4096usize;
        let split_128 = render(128, total);
        let unsplit_16 = render(16, total);
        assert!(
            split_128.iter().any(|v| v.abs() > 0.05),
            "expected audible synth+feedback output"
        );
        let max_diff = split_128
            .iter()
            .zip(&unsplit_16)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert_eq!(
            max_diff, 0.0,
            "FeedbackSend must match bit-for-bit across timed custom-MIDI sub-span splits (got {max_diff})"
        );
    }

    #[test]
    fn timed_midi_split_preserves_unaligned_ambisonics_channels_and_offsets() {
        // Regression for Grug Round 75 P0 #2: an Ambisonics producer running before a timed
        // custom MIDI node renders a full block (`src_stride = 128`), while a downstream
        // Ambisonics consumer runs on split sub-spans (`[0..48]`, `[48..96]`, `[96..128]`).
        // All 4 FOA planes `[W, Y, Z, X]` must stay stride-aligned and offset-accurate.
        struct FoaRampProducer {
            cursor: usize,
        }
        impl CustomNode for FoaRampProducer {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let frames = ctx.frames();
                if let Some([w, y, z, x]) = ctx.output_ambisonics(0) {
                    for i in 0..frames {
                        let s = (self.cursor + i) as f32;
                        w[i] = 1000.0 + s;
                        y[i] = 2000.0 + s;
                        z[i] = 3000.0 + s;
                        x[i] = 4000.0 + s;
                    }
                }
                self.cursor += frames;
            }
            fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
                false
            }
            fn parameter_target(&self, _id: u32) -> Option<f32> {
                None
            }
            fn reset(&mut self) {
                self.cursor = 0;
            }
        }
        struct FoaRampProducerFactory {
            spec: CustomNodeSpec,
        }
        impl CustomNodeFactory for FoaRampProducerFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.spec
            }
            fn prepare(
                &self,
                _cfg: &CustomNodeConfig,
                _sr: f32,
                _max: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(FoaRampProducer { cursor: 0 }))
            }
        }

        struct FoaSplitVerifier {
            observed: Arc<std::sync::Mutex<Vec<[f32; 4]>>>,
        }
        impl CustomNode for FoaSplitVerifier {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let frames = ctx.frames();
                let [w, y, z, x] = ctx.input_ambisonics(0).expect("foa input");
                let mut log = self.observed.lock().unwrap();
                for i in 0..frames {
                    log.push([w[i], y[i], z[i], x[i]]);
                }
                let [out_l, out_r] = ctx.output_audio(0).expect("stereo out");
                for i in 0..frames {
                    out_l[i] = w[i] * 0.0001;
                    out_r[i] = x[i] * 0.0001;
                }
            }
            fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
                false
            }
            fn parameter_target(&self, _id: u32) -> Option<f32> {
                None
            }
            fn reset(&mut self) {}
        }
        struct FoaSplitVerifierFactory {
            spec: CustomNodeSpec,
            observed: Arc<std::sync::Mutex<Vec<[f32; 4]>>>,
        }
        impl CustomNodeFactory for FoaSplitVerifierFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.spec
            }
            fn prepare(
                &self,
                _cfg: &CustomNodeConfig,
                _sr: f32,
                _max: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(FoaSplitVerifier {
                    observed: self.observed.clone(),
                }))
            }
        }

        struct SplitTriggerMidi;
        impl CustomNode for SplitTriggerMidi {
            fn process(&mut self, _ctx: &mut CustomProcessCtx<'_>) {}
            fn drain_midi_output_timed(&mut self, out: &mut [(usize, usize, EventKind)]) -> usize {
                out[0] = (
                    0,
                    48,
                    EventKind::NoteOn {
                        channel: 0,
                        note: 60,
                        velocity: 100,
                    },
                );
                out[1] = (
                    0,
                    96,
                    EventKind::NoteOff {
                        channel: 0,
                        note: 60,
                    },
                );
                2
            }
            fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
                false
            }
            fn parameter_target(&self, _id: u32) -> Option<f32> {
                None
            }
            fn reset(&mut self) {}
        }
        struct SplitTriggerMidiFactory {
            spec: CustomNodeSpec,
        }
        impl CustomNodeFactory for SplitTriggerMidiFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.spec
            }
            fn prepare(
                &self,
                _cfg: &CustomNodeConfig,
                _sr: f32,
                _max: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(SplitTriggerMidi))
            }
        }

        let prod_spec = Arc::new(CustomNodeSpec {
            type_id: "test/foa-ramp-prod".into(),
            display_name: "FoaRampProd".into(),
            version: "1.0.0".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::ambisonics("foa")],
            parameters: vec![],
        });
        let midi_spec = Arc::new(CustomNodeSpec {
            type_id: "test/foa-split-midi".into(),
            display_name: "FoaSplitMidi".into(),
            version: "1.0.0".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::midi("midi")],
            parameters: vec![],
        });
        let cons_spec = Arc::new(CustomNodeSpec {
            type_id: "test/foa-split-cons".into(),
            display_name: "FoaSplitCons".into(),
            version: "1.0.0".into(),
            inputs: vec![
                CustomPortSpec::ambisonics("foa"),
                CustomPortSpec::midi("midi"),
            ],
            outputs: vec![CustomPortSpec::audio("audio")],
            parameters: vec![],
        });
        let observed = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut registry = NodeRegistry::new();
        registry
            .register(FoaRampProducerFactory {
                spec: (*prod_spec).clone(),
            })
            .unwrap();
        registry
            .register(SplitTriggerMidiFactory {
                spec: (*midi_spec).clone(),
            })
            .unwrap();
        registry
            .register(FoaSplitVerifierFactory {
                spec: (*cons_spec).clone(),
                observed: observed.clone(),
            })
            .unwrap();

        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::Custom {
                        spec: prod_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: midi_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Custom {
                        spec: cons_spec,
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
            .compile_with_registry(48_000.0, 128, false, None, &registry)
            .unwrap();
        let zeros = [0.0f32; 128];
        let mut out_l = [0.0f32; 128];
        let mut out_r = [0.0f32; 128];
        plan.process([&zeros, &zeros], [&mut out_l, &mut out_r]);

        let log = observed.lock().unwrap();
        assert_eq!(log.len(), 128);
        for (i, &frame) in log.iter().enumerate() {
            let s = i as f32;
            assert_eq!(
                frame,
                [1000.0 + s, 2000.0 + s, 3000.0 + s, 4000.0 + s],
                "FOA channel mismatch at sample {i}"
            );
        }
    }

    #[test]
    fn oversized_custom_midi_drain_count_is_clamped_without_panicking() {
        // Regression for Grug Round 75 P1 #5: a custom node returning a count > out.len()
        // from either `drain_midi_output` or `drain_midi_output_timed` must clamp safely.
        struct OversizedLegacyMidi;
        impl CustomNode for OversizedLegacyMidi {
            fn process(&mut self, _ctx: &mut CustomProcessCtx<'_>) {}
            fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
                if let Some(first) = out.first_mut() {
                    *first = (
                        0,
                        EventKind::NoteOn {
                            channel: 0,
                            note: 60,
                            velocity: 100,
                        },
                    );
                }
                usize::MAX
            }
            fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
                false
            }
            fn parameter_target(&self, _id: u32) -> Option<f32> {
                None
            }
            fn reset(&mut self) {}
        }
        struct OversizedTimedMidi;
        impl CustomNode for OversizedTimedMidi {
            fn process(&mut self, _ctx: &mut CustomProcessCtx<'_>) {}
            fn drain_midi_output_timed(&mut self, out: &mut [(usize, usize, EventKind)]) -> usize {
                if let Some(first) = out.first_mut() {
                    *first = (
                        0,
                        16,
                        EventKind::NoteOn {
                            channel: 0,
                            note: 64,
                            velocity: 90,
                        },
                    );
                }
                usize::MAX
            }
            fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
                false
            }
            fn parameter_target(&self, _id: u32) -> Option<f32> {
                None
            }
            fn reset(&mut self) {}
        }
        struct Factory<F: Fn() -> Box<dyn CustomNode> + Send + Sync + 'static> {
            spec: CustomNodeSpec,
            make: F,
        }
        impl<F: Fn() -> Box<dyn CustomNode> + Send + Sync + 'static> CustomNodeFactory for Factory<F> {
            fn spec(&self) -> &CustomNodeSpec {
                &self.spec
            }
            fn prepare(
                &self,
                _cfg: &CustomNodeConfig,
                _sr: f32,
                _max: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok((self.make)())
            }
        }

        let legacy_spec = Arc::new(CustomNodeSpec {
            type_id: "test/oversized-legacy-midi".into(),
            display_name: "OversizedLegacy".into(),
            version: "1.0.0".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::midi("midi")],
            parameters: vec![],
        });
        let timed_spec = Arc::new(CustomNodeSpec {
            type_id: "test/oversized-timed-midi".into(),
            display_name: "OversizedTimed".into(),
            version: "1.0.0".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::midi("midi")],
            parameters: vec![],
        });
        let mut registry = NodeRegistry::new();
        registry
            .register(Factory {
                spec: (*legacy_spec).clone(),
                make: || Box::new(OversizedLegacyMidi),
            })
            .unwrap();
        registry
            .register(Factory {
                spec: (*timed_spec).clone(),
                make: || Box::new(OversizedTimedMidi),
            })
            .unwrap();

        for spec in [legacy_spec, timed_spec] {
            let graph = GraphDescription {
                nodes: vec![
                    NodeSpec {
                        id: 1,
                        kind: NodeKind::Custom {
                            spec,
                            config: CustomNodeConfig::new(),
                        },
                    },
                    NodeSpec {
                        id: 2,
                        kind: NodeKind::MidiOutput,
                    },
                    NodeSpec {
                        id: 3,
                        kind: NodeKind::Output,
                    },
                ],
                connections: vec![Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                }],
            };
            let mut plan = graph
                .compile_with_registry(48_000.0, 64, false, None, &registry)
                .unwrap();
            let zeros = [0.0f32; 64];
            let mut out_l = [0.0f32; 64];
            let mut out_r = [0.0f32; 64];
            plan.process([&zeros, &zeros], [&mut out_l, &mut out_r]);
            assert!(!plan.midi_output_events().is_empty());
        }
    }
}
