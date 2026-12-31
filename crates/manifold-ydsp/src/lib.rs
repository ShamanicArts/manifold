//! Live YDSP compilation through Manifold's standard custom node port.
#[cfg(feature = "native-jit")]
pub mod native_jit;
pub mod node;
pub mod port;
pub mod worker;

#[cfg(feature = "native-jit")]
pub use native_jit::YupYdspBackend;
pub use node::{
    MAX_YDSP_CHANNELS, OfficialYdspFactory, YdspLiveNode, YdspNodeConfig, YdspNodeFactory,
    official_ydsp_spec,
};
pub use port::*;
pub use worker::{MAX_YDSP_SOURCE_BYTES, YdspLiveHandle};

/// Register the official multi-instance `manifold/ydsp` custom node backed by
/// YUP's native AsmJit + SLEEF live-JIT compiler.
#[cfg(feature = "native-jit")]
pub fn register_official(
    registry: &mut manifold_node::custom_node::NodeRegistry,
) -> Result<(), manifold_node::GraphError> {
    if registry.contains(OFFICIAL_YDSP_TYPE_ID) {
        return Ok(());
    }
    let backend = std::sync::Arc::new(
        YupYdspBackend::new().map_err(|_| manifold_node::GraphError::InvalidPreparation)?,
    );
    let factory = OfficialYdspFactory::new(backend, DEFAULT_PASSTHROUGH_YDSP)
        .map_err(|_| manifold_node::GraphError::InvalidPreparation)?;
    registry.register(factory)
}

#[cfg(test)]
mod tests {
    use super::*;
    use manifold_core::{
        events::TimedEvent,
        graph::{Connection, ExecutionPlan, GraphDescription, NodeKind, NodeSpec},
    };
    use manifold_node::{
        custom_node::{CustomNodeConfig, CustomNodeFactory, NodeRegistry},
        events::EventKind,
    };
    use std::{
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::{Duration, Instant},
    };

    struct MockYdspBackend(Arc<AtomicUsize>);

    struct Oscillator {
        metadata: YdspGraphMetadata,
        values: Vec<f32>,
        rate: f32,
        phase: f32,
        velocity: f32,
        drops: Arc<AtomicUsize>,
    }

    impl Drop for Oscillator {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::Relaxed);
        }
    }

    impl YdspCompilerBackend for MockYdspBackend {
        fn backend_name(&self) -> &'static str {
            "mock"
        }
        fn compile(
            &self,
            source: &str,
            options: &YdspCompileOptions,
        ) -> Result<Box<dyn CompiledYdspGraph>, YdspError> {
            let mut metadata = YdspGraphMetadata {
                num_audio_outputs: 1,
                num_event_inputs: 1,
                meters: vec![YdspMeterMeta {
                    index: 0,
                    name: "velocity".into(),
                }],
                ..Default::default()
            };
            let mut values = Vec::new();
            for (index, token) in source.split_whitespace().enumerate() {
                let Some((name, text)) = token.split_once('=') else {
                    return Err(YdspError::with_diagnostics(
                        "syntax error",
                        vec![YdspDiagnostic {
                            line: Some(1),
                            column: Some(1),
                            message: "expected assignment".into(),
                        }],
                    ));
                };
                let default = text.parse().map_err(|_| YdspError::new("invalid number"))?;
                values.push(default);
                metadata.parameters.push(YdspParamMeta {
                    index,
                    name: name.into(),
                    display_name: name.into(),
                    unit: String::new(),
                    min: 0.,
                    max: if name == "freq" { 24000. } else { 1. },
                    default,
                    step: 0.,
                    discrete_labels: Vec::new(),
                    bipolar: false,
                });
            }
            Ok(Box::new(Oscillator {
                metadata,
                values,
                phase: 0.,
                velocity: 1.,
                rate: options.sample_rate as f32,
                drops: self.0.clone(),
            }))
        }
    }

    impl CompiledYdspGraph for Oscillator {
        fn metadata(&self) -> &YdspGraphMetadata {
            &self.metadata
        }
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
        fn set_parameter(&mut self, index: usize, value: f32) {
            self.values[index] = value;
        }
        fn parameter_value(&self, index: usize) -> Option<f32> {
            self.values.get(index).copied()
        }
        fn meter(&self, index: usize) -> Option<f32> {
            (index == 0).then_some(self.velocity)
        }
        fn push_midi(&mut self, offset: u32, event: EventKind) {
            if let EventKind::NoteOn { velocity, .. } = event {
                assert_eq!(offset, 0);
                self.velocity = f32::from(velocity) / 127.;
            }
        }
        fn transfer_persistent_state_from(&mut self, previous: &dyn CompiledYdspGraph) -> bool {
            let old = previous.as_any().downcast_ref::<Self>().unwrap();
            self.phase = old.phase;
            self.velocity = old.velocity;
            true
        }
        fn reset(&mut self) {
            self.phase = 0.;
        }
        fn process(&mut self, _inputs: &[&[f32]], outputs: &mut [&mut [f32]], n: usize) {
            let read = |name: &str| {
                self.values[self
                    .metadata
                    .parameters
                    .iter()
                    .position(|p| p.name == name)
                    .unwrap()]
            };
            let step = read("freq") / self.rate;
            let gain = read("gain") * self.velocity;
            for sample in &mut outputs[0][..n] {
                *sample = self.phase * gain;
                self.phase = (self.phase + step).fract();
            }
        }
    }

    const SYNTH: manifold_node::NodeId = 2;
    fn synth() -> (ExecutionPlan, YdspLiveHandle, Arc<AtomicUsize>) {
        let drops = Arc::new(AtomicUsize::new(0));
        let (factory, handle) = YdspNodeFactory::new(
            Arc::new(MockYdspBackend(drops.clone())),
            YdspNodeConfig {
                initial_source: "freq=6000 gain=0.5".into(),
                audio_inputs: 0,
                audio_outputs: 1,
                compile_options: YdspCompileOptions {
                    max_block_size: 2,
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
        let spec = Arc::new(factory.spec().clone());
        let midi = spec.inputs.iter().position(|p| p.name == "midi").unwrap();
        let audio = spec.outputs.iter().position(|p| p.name == "audio").unwrap();
        let mut registry = NodeRegistry::new();
        registry.register(factory).unwrap();
        let description = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::MidiInput,
                },
                NodeSpec {
                    id: SYNTH,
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
                    to: SYNTH,
                    input_port: midi,
                },
                Connection {
                    from: SYNTH,
                    output_port: audio,
                    to: 3,
                    input_port: 0,
                },
            ],
        };
        (
            description
                .compile_with_registry(48000., 64, false, None, &registry)
                .unwrap(),
            handle,
            drops,
        )
    }

    fn render(plan: &mut ExecutionPlan) -> [f32; 4] {
        let mut left = [0.; 4];
        let mut right = [0.; 4];
        plan.process([&[0.; 4]; 2], [&mut left, &mut right]);
        assert_eq!(left, right);
        left
    }

    #[test]
    fn plan_chunks_and_mirrors_mono() {
        let (mut plan, _, _) = synth();
        assert_eq!(render(&mut plan), [0., 0.0625, 0.125, 0.1875]);
    }

    #[test]
    fn newest_edit_keeps_phase_and_defers_both_drops() {
        let (mut plan, handle, drops) = synth();
        render(&mut plan);
        handle.compile_source("freq=440 gain=0.5").unwrap();
        handle.compile_source("freq=12000 gain=1").unwrap();
        assert_eq!(render(&mut plan), [0.5, 0.75, 0., 0.25]);
        assert_eq!(handle.active_generation(), 2);
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        handle.compile_source("freq=440 gain=1").unwrap();
        assert_eq!(drops.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn failure_preserves_audio_and_reports_location() {
        let (mut plan, handle, _) = synth();
        render(&mut plan);
        let error = handle.compile_source("syntax_error").unwrap_err();
        assert_eq!(error.diagnostics[0].line, Some(1));
        assert_eq!(handle.status().last_error, Some(error));
        assert_eq!(render(&mut plan), [0.25, 0.3125, 0.375, 0.4375]);
    }

    #[test]
    fn edited_gain_follows_name_across_insertion_and_reordering() {
        let (mut plan, handle, _) = synth();
        assert!(plan.set_parameter(SYNTH, 1, 0.25));
        handle.compile_source("gain=1 extra=0 freq=12000").unwrap();
        assert_eq!(render(&mut plan), [0., 0.0625, 0.125, 0.1875]);
        assert!(plan.set_parameter(SYNTH, 1, 1.));
        assert_eq!(render(&mut plan), [0., 0.25, 0.5, 0.75]);
    }

    #[test]
    fn midi_reaches_replacement_and_meter() {
        let (mut plan, handle, _) = synth();
        handle.compile_source("freq=6000 gain=1").unwrap();
        let event = TimedEvent {
            node: 1,
            offset: 0,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 69,
                velocity: 64,
            },
        };
        let mut left = [0.; 4];
        plan.process_with_events([&[0.; 4]; 2], [&mut left, &mut [0.; 4]], &[event])
            .unwrap();
        assert_eq!(plan.node_meter(SYNTH, 0), Some(64. / 127.));
        assert_eq!(left[1], 0.125 * 64. / 127.);
    }

    #[test]
    fn resource_reloads_on_worker() {
        let (mut plan, handle, _) = synth();
        let data: Vec<_> = "freq=12000 gain=1".bytes().map(f32::from).collect();
        assert!(!plan.load_node_resource(SYNTH, 0, RESOURCE_YDSP_SOURCE, &[], &[256.]));
        assert!(plan.load_node_resource(SYNTH, 0, RESOURCE_YDSP_SOURCE, &[], &data));
        let deadline = Instant::now() + Duration::from_secs(5);
        while handle.status().compile_attempts == 0 {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert_eq!(render(&mut plan), [0., 0.25, 0.5, 0.75]);
    }

    #[test]
    fn official_factory_supports_multi_instance_dynamic_params_and_status_export() {
        let drops = Arc::new(AtomicUsize::new(0));
        let backend: Arc<dyn YdspCompilerBackend> = Arc::new(MockYdspBackend(drops));
        let factory = OfficialYdspFactory::new(backend, "freq=6000 gain=0.5").unwrap();
        let spec = Arc::new(factory.spec().clone());
        let mut registry = NodeRegistry::new();
        registry.register(factory).unwrap();

        let description = GraphDescription {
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
                    kind: NodeKind::Custom {
                        spec,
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
        let mut plan = description
            .compile_with_registry(48000., 64, false, None, &registry)
            .unwrap();

        // Reload ONLY node 2 with a 3-param script; node 3 stays isolated on its own handle!
        let new_src: Vec<f32> = "freq=12000 gain=0.8 extra=0.25"
            .bytes()
            .map(f32::from)
            .collect();
        assert!(plan.load_node_resource(2, 0, RESOURCE_YDSP_SOURCE, &[], &new_src));

        let deadline = Instant::now() + Duration::from_secs(5);
        let parsed = loop {
            let mut l = [0.0f32; 4];
            let mut r = [0.0f32; 4];
            plan.process([&[0.0; 4]; 2], [&mut l, &mut r]);
            let mut meta = [0.0f32; 4];
            let mut data = vec![0.0f32; 4096];
            if let Some((_, written)) =
                plan.export_node_resource(2, 0, RESOURCE_YDSP_STATUS, 0, &mut meta, &mut data)
            {
                let bytes: Vec<u8> = data[..written].iter().map(|&v| v as u8).collect();
                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes)
                    && v["generation"].as_u64() == Some(1)
                {
                    break v;
                }
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for status export"
            );
            std::thread::yield_now();
        };
        assert_eq!(parsed["params"].as_array().unwrap().len(), 3);
        assert_eq!(parsed["params"][2]["name"], "extra");
        // Set newly added 3rd parameter on dynamic slot p2!
        assert!(plan.set_parameter(2, 2, 0.75));
        assert_eq!(plan.parameter_target(2, 2), Some(0.75));

        // Node 3 remained at generation 0 with its own 2 initial params (isolated!)
        let mut meta3 = [0.0f32; 4];
        let mut data3 = vec![0.0f32; 4096];
        let (_, w3) = plan
            .export_node_resource(3, 0, RESOURCE_YDSP_STATUS, 0, &mut meta3, &mut data3)
            .unwrap();
        let bytes3: Vec<u8> = data3[..w3].iter().map(|&v| v as u8).collect();
        let parsed3: serde_json::Value = serde_json::from_slice(&bytes3).unwrap();
        assert_eq!(parsed3["generation"], 0);
        assert_eq!(parsed3["params"].as_array().unwrap().len(), 2);
    }
}
