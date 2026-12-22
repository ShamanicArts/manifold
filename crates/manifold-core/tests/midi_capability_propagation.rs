use std::sync::Arc;

use manifold_core::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, EventNegotiation, NodeCapabilities, NodeRegistry,
};
use manifold_core::events::{EventKind, note_expression};
use manifold_core::graph::{Connection, GraphDescription, GraphError, NodeKind, NodeSpec};

struct SinkNode;

impl CustomNode for SinkNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        if let Some([l, r]) = ctx.output_audio(0) {
            l[..frames].fill(0.0);
            r[..frames].fill(0.0);
        }
    }

    fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
        false
    }

    fn parameter_target(&self, _id: u32) -> Option<f32> {
        None
    }
}

struct SinkFactory {
    spec: CustomNodeSpec,
    caps: NodeCapabilities,
}

impl SinkFactory {
    fn new(type_id: &str, caps: NodeCapabilities) -> Self {
        Self {
            spec: CustomNodeSpec {
                type_id: type_id.into(),
                display_name: type_id.into(),
                version: "1.0.0".into(),
                inputs: vec![CustomPortSpec::midi("midi")],
                outputs: vec![CustomPortSpec::audio("out")],
                parameters: vec![],
            },
            caps,
        }
    }
}

impl CustomNodeFactory for SinkFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn capabilities(&self) -> NodeCapabilities {
        self.caps
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(SinkNode))
    }
}

fn build_registry() -> (
    NodeRegistry,
    Arc<CustomNodeSpec>,
    Arc<CustomNodeSpec>,
    Arc<CustomNodeSpec>,
) {
    let mut reg = NodeRegistry::new();

    let legacy = SinkFactory::new("test/legacy-sink", NodeCapabilities::NONE);
    let legacy_spec = Arc::new(legacy.spec.clone());
    reg.register(legacy).unwrap();

    let occ_only = SinkFactory::new(
        "test/occurrence-only-sink",
        NodeCapabilities {
            supports_note_occurrence_id: true,
            supports_panic: true,
            supports_note_expression: false,
            supports_poly_pressure: false,
            ..NodeCapabilities::NONE
        },
    );
    let occ_spec = Arc::new(occ_only.spec.clone());
    reg.register(occ_only).unwrap();

    let expr_only = SinkFactory::new(
        "test/expression-only-sink",
        NodeCapabilities {
            supports_note_occurrence_id: false,
            supports_panic: false,
            supports_note_expression: true,
            supports_poly_pressure: true,
            ..NodeCapabilities::NONE
        },
    );
    let expr_spec = Arc::new(expr_only.spec.clone());
    reg.register(expr_only).unwrap();

    (reg, legacy_spec, occ_spec, expr_spec)
}

#[test]
fn two_native_midi_routers_into_legacy_sink_never_claim_native() {
    let (reg, legacy_spec, occ_spec, _expr_spec) = build_registry();

    // Chain: MidiTranspose (10) -> MidiNoteFilter (20) -> LegacySink (30) -> Output (99)
    let desc = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 10,
                kind: NodeKind::MidiTranspose { semitones: 5.0 },
            },
            NodeSpec {
                id: 20,
                kind: NodeKind::MidiNoteFilter {
                    low: 24.0,
                    high: 96.0,
                    mode: 0,
                },
            },
            NodeSpec {
                id: 30,
                kind: NodeKind::Custom {
                    spec: Arc::clone(&legacy_spec),
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 99,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![
            Connection {
                from: 10,
                output_port: 0,
                to: 20,
                input_port: 0,
            },
            Connection {
                from: 20,
                output_port: 0,
                to: 30,
                input_port: 0,
            },
            Connection {
                from: 30,
                output_port: 0,
                to: 99,
                input_port: 0,
            },
        ],
    };

    let plan = desc
        .compile_with_registry(48_000.0, 256, false, None, &reg)
        .unwrap();
    let note_on = EventKind::NoteOnId {
        channel: 0,
        note: 60,
        note_id: 101,
        velocity: 0.75,
    };
    let note_off = EventKind::NoteOffId {
        channel: 0,
        note: 60,
        note_id: 101,
    };

    // Both upstream routers preserve note_id and Panic locally, yet the
    // downstream legacy sink forces LegacyDowngradeRequired across the path.
    for router_id in [10u64, 20u64] {
        let eff = plan.effective_midi_capabilities(router_id).unwrap();
        assert!(!eff.supports_note_occurrence_id);
        assert!(!eff.supports_panic);
        assert!(!eff.supports_note_expression);
        assert!(!eff.supports_poly_pressure);
        assert_eq!(
            plan.negotiate_event_route(router_id, note_on),
            Some(EventNegotiation::LegacyDowngradeRequired)
        );
        assert_eq!(
            plan.negotiate_event_route(router_id, note_off),
            Some(EventNegotiation::LegacyDowngradeRequired)
        );
        assert_eq!(
            plan.negotiate_event_route(router_id, EventKind::Panic),
            Some(EventNegotiation::LegacyDowngradeRequired)
        );
    }

    // Heterogeneous fan-out: Router1 (10) -> Router2 (20) -> {OccurrenceSink (31), LegacySink (30)}.
    // Adding a native sink in parallel MUST NOT hide the legacy sink.
    let fanout_desc = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 10,
                kind: NodeKind::MidiTranspose { semitones: 5.0 },
            },
            NodeSpec {
                id: 20,
                kind: NodeKind::MidiNoteFilter {
                    low: 24.0,
                    high: 96.0,
                    mode: 0,
                },
            },
            NodeSpec {
                id: 30,
                kind: NodeKind::Custom {
                    spec: Arc::clone(&legacy_spec),
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 31,
                kind: NodeKind::Custom {
                    spec: Arc::clone(&occ_spec),
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 40,
                kind: NodeKind::Sum2 {
                    gain_a: 1.0,
                    gain_b: 1.0,
                },
            },
            NodeSpec {
                id: 99,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![
            Connection {
                from: 10,
                output_port: 0,
                to: 20,
                input_port: 0,
            },
            Connection {
                from: 20,
                output_port: 0,
                to: 30,
                input_port: 0,
            },
            Connection {
                from: 20,
                output_port: 0,
                to: 31,
                input_port: 0,
            },
            Connection {
                from: 30,
                output_port: 0,
                to: 40,
                input_port: 0,
            },
            Connection {
                from: 31,
                output_port: 0,
                to: 40,
                input_port: 1,
            },
            Connection {
                from: 40,
                output_port: 0,
                to: 99,
                input_port: 0,
            },
        ],
    };
    let fanout_plan = fanout_desc
        .compile_with_registry(48_000.0, 256, false, None, &reg)
        .unwrap();
    assert_eq!(
        fanout_plan.negotiate_event_route(10, note_on),
        Some(EventNegotiation::LegacyDowngradeRequired)
    );
    assert_eq!(
        fanout_plan.negotiate_event_route(10, EventKind::Panic),
        Some(EventNegotiation::LegacyDowngradeRequired)
    );
    // Direct addressing of the native sink itself remains Native.
    assert_eq!(
        fanout_plan.negotiate_event_route(31, note_on),
        Some(EventNegotiation::Native)
    );
    assert_eq!(
        fanout_plan.negotiate_event_route(31, EventKind::Panic),
        Some(EventNegotiation::Native)
    );

    // Pure native path: Router1 (10) -> Router2 (20) -> OccurrenceSink (31) reports Native
    // for NoteOnId/Panic, while per-note expression stays explicitly Unsupported.
    let native_desc = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 10,
                kind: NodeKind::MidiTranspose { semitones: 5.0 },
            },
            NodeSpec {
                id: 20,
                kind: NodeKind::MidiNoteFilter {
                    low: 24.0,
                    high: 96.0,
                    mode: 0,
                },
            },
            NodeSpec {
                id: 31,
                kind: NodeKind::Custom {
                    spec: occ_spec,
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 99,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![
            Connection {
                from: 10,
                output_port: 0,
                to: 20,
                input_port: 0,
            },
            Connection {
                from: 20,
                output_port: 0,
                to: 31,
                input_port: 0,
            },
            Connection {
                from: 31,
                output_port: 0,
                to: 99,
                input_port: 0,
            },
        ],
    };
    let native_plan = native_desc
        .compile_with_registry(48_000.0, 256, false, None, &reg)
        .unwrap();
    assert_eq!(
        native_plan.negotiate_event_route(10, note_on),
        Some(EventNegotiation::Native)
    );
    assert_eq!(
        native_plan.negotiate_event_route(10, EventKind::Panic),
        Some(EventNegotiation::Native)
    );
    assert_eq!(
        native_plan.negotiate_event_route(
            10,
            EventKind::NoteExpression {
                channel: 0,
                note: 60,
                expression_id: note_expression::BRIGHTNESS,
                value: 0.7,
            }
        ),
        Some(EventNegotiation::Unsupported)
    );
}

#[test]
fn expression_capabilities_stay_separate_from_occurrence_ownership_with_no_silent_broadcast() {
    let (reg, _legacy_spec, occ_spec, expr_spec) = build_registry();
    let note_on = EventKind::NoteOnId {
        channel: 0,
        note: 64,
        note_id: 7,
        velocity: 0.8,
    };
    let expr = EventKind::NoteExpression {
        channel: 0,
        note: 64,
        expression_id: note_expression::TUNING,
        value: 0.5,
    };
    let poly = EventKind::PolyPressure {
        channel: 0,
        note: 64,
        pressure: 88,
    };

    // into_legacy_midi must NEVER silently downgrade NoteExpression or PolyPressure
    // into channel-wide pressure or CC.
    assert_eq!(expr.into_legacy_midi(), expr);
    assert_eq!(poly.into_legacy_midi(), poly);

    // 1. VelocityMapper (pitch-preserving) -> ExpressionOnlySink:
    //    Expression/PolyPressure = Native, Occurrence/Panic = LegacyDowngradeRequired.
    let desc_expr = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 10,
                kind: NodeKind::MidiVelocityMapper {
                    amount: 1.0,
                    curve: 0.0,
                    offset: 0.0,
                },
            },
            NodeSpec {
                id: 20,
                kind: NodeKind::Custom {
                    spec: Arc::clone(&expr_spec),
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 99,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![
            Connection {
                from: 10,
                output_port: 0,
                to: 20,
                input_port: 0,
            },
            Connection {
                from: 20,
                output_port: 0,
                to: 99,
                input_port: 0,
            },
        ],
    };
    let plan_expr = desc_expr
        .compile_with_registry(48_000.0, 256, false, None, &reg)
        .unwrap();
    assert_eq!(
        plan_expr.negotiate_event_route(10, expr),
        Some(EventNegotiation::Native)
    );
    assert_eq!(
        plan_expr.negotiate_event_route(10, poly),
        Some(EventNegotiation::Native)
    );
    assert_eq!(
        plan_expr.negotiate_event_route(10, note_on),
        Some(EventNegotiation::LegacyDowngradeRequired)
    );
    assert_eq!(
        plan_expr.negotiate_event_route(10, EventKind::Panic),
        Some(EventNegotiation::LegacyDowngradeRequired)
    );

    // 2. Pitch-remapping MidiTranspose -> ExpressionOnlySink:
    //    MidiTranspose does not remap pitch-addressed expression, so route reports Unsupported.
    let desc_pitch = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 10,
                kind: NodeKind::MidiTranspose { semitones: 7.0 },
            },
            NodeSpec {
                id: 20,
                kind: NodeKind::Custom {
                    spec: Arc::clone(&expr_spec),
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 99,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![
            Connection {
                from: 10,
                output_port: 0,
                to: 20,
                input_port: 0,
            },
            Connection {
                from: 20,
                output_port: 0,
                to: 99,
                input_port: 0,
            },
        ],
    };
    let plan_pitch = desc_pitch
        .compile_with_registry(48_000.0, 256, false, None, &reg)
        .unwrap();
    assert_eq!(
        plan_pitch.negotiate_event_route(10, expr),
        Some(EventNegotiation::Unsupported)
    );
    assert_eq!(
        plan_pitch.negotiate_event_route(10, poly),
        Some(EventNegotiation::Unsupported)
    );

    // 3. Heterogeneous fan-out: VelocityMapper -> {ExpressionOnlySink, OccurrenceOnlySink}:
    //    Neither expression nor occurrence can be claimed Native on the shared bus.
    let desc_mixed = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 10,
                kind: NodeKind::MidiVelocityMapper {
                    amount: 1.0,
                    curve: 0.0,
                    offset: 0.0,
                },
            },
            NodeSpec {
                id: 20,
                kind: NodeKind::Custom {
                    spec: expr_spec,
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 21,
                kind: NodeKind::Custom {
                    spec: occ_spec,
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 30,
                kind: NodeKind::Sum2 {
                    gain_a: 1.0,
                    gain_b: 1.0,
                },
            },
            NodeSpec {
                id: 99,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![
            Connection {
                from: 10,
                output_port: 0,
                to: 20,
                input_port: 0,
            },
            Connection {
                from: 10,
                output_port: 0,
                to: 21,
                input_port: 0,
            },
            Connection {
                from: 20,
                output_port: 0,
                to: 30,
                input_port: 0,
            },
            Connection {
                from: 21,
                output_port: 0,
                to: 30,
                input_port: 1,
            },
            Connection {
                from: 30,
                output_port: 0,
                to: 99,
                input_port: 0,
            },
        ],
    };
    let plan_mixed = desc_mixed
        .compile_with_registry(48_000.0, 256, false, None, &reg)
        .unwrap();
    assert_eq!(
        plan_mixed.negotiate_event_route(10, expr),
        Some(EventNegotiation::Unsupported)
    );
    assert_eq!(
        plan_mixed.negotiate_event_route(10, poly),
        Some(EventNegotiation::Unsupported)
    );
    assert_eq!(
        plan_mixed.negotiate_event_route(10, note_on),
        Some(EventNegotiation::LegacyDowngradeRequired)
    );
    assert_eq!(
        plan_mixed.negotiate_event_route(10, EventKind::Panic),
        Some(EventNegotiation::LegacyDowngradeRequired)
    );
}

#[test]
fn inactive_branches_do_not_poison_negotiation_and_panic_mixed_fanout_downgrades() {
    use std::sync::Mutex;

    struct RecordingSink {
        log: Arc<Mutex<Vec<EventKind>>>,
    }
    impl CustomNode for RecordingSink {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            let frames = ctx.frames();
            if let Some([l, r]) = ctx.output_audio(0) {
                l[..frames].fill(0.0);
                r[..frames].fill(0.0);
            }
        }
        fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
            false
        }
        fn parameter_target(&self, _id: u32) -> Option<f32> {
            None
        }
        fn send_event(&mut self, event: EventKind) {
            self.log.lock().unwrap().push(event);
        }
    }
    struct RecordingFactory {
        spec: CustomNodeSpec,
        caps: NodeCapabilities,
        log: Arc<Mutex<Vec<EventKind>>>,
    }
    impl RecordingFactory {
        fn new(type_id: &str, caps: NodeCapabilities) -> (Self, Arc<Mutex<Vec<EventKind>>>) {
            let log = Arc::new(Mutex::new(Vec::new()));
            let factory = Self {
                spec: CustomNodeSpec {
                    type_id: type_id.into(),
                    display_name: type_id.into(),
                    version: "1.0.0".into(),
                    inputs: vec![CustomPortSpec::midi("midi")],
                    outputs: vec![CustomPortSpec::audio("out")],
                    parameters: vec![],
                },
                caps,
                log: Arc::clone(&log),
            };
            (factory, log)
        }
    }
    impl CustomNodeFactory for RecordingFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.spec
        }
        fn capabilities(&self) -> NodeCapabilities {
            self.caps
        }
        fn prepare(
            &self,
            _config: &CustomNodeConfig,
            _sr: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(RecordingSink {
                log: Arc::clone(&self.log),
            }))
        }
    }

    let mut reg = NodeRegistry::new();
    let (panic_occ_f, panic_occ_log) = RecordingFactory::new(
        "test/rec-panic-occ",
        NodeCapabilities {
            supports_note_occurrence_id: true,
            supports_panic: true,
            ..NodeCapabilities::NONE
        },
    );
    let panic_occ_spec = Arc::new(panic_occ_f.spec.clone());
    reg.register(panic_occ_f).unwrap();

    let (occ_no_panic_f, occ_no_panic_log) = RecordingFactory::new(
        "test/rec-occ-no-panic",
        NodeCapabilities {
            supports_note_occurrence_id: true,
            supports_panic: false,
            ..NodeCapabilities::NONE
        },
    );
    let occ_no_panic_spec = Arc::new(occ_no_panic_f.spec.clone());
    reg.register(occ_no_panic_f).unwrap();

    let (inactive_legacy_f, inactive_legacy_log) =
        RecordingFactory::new("test/rec-inactive-legacy", NodeCapabilities::NONE);
    let inactive_legacy_spec = Arc::new(inactive_legacy_f.spec.clone());
    reg.register(inactive_legacy_f).unwrap();

    let note_on = EventKind::NoteOnId {
        channel: 0,
        note: 60,
        note_id: 42,
        velocity: 0.75,
    };

    // 1. Inactive legacy branch (30, NOT connected to Output) beside an active native
    //    sink (31 -> Output): negotiation ignores the inactive branch and runtime dispatch
    //    delivers zero events to it while delivering native NoteOnId + Panic to (31).
    let inactive_branch_desc = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 10,
                kind: NodeKind::MidiTranspose { semitones: 2.0 },
            },
            NodeSpec {
                id: 30,
                kind: NodeKind::Custom {
                    spec: Arc::clone(&inactive_legacy_spec),
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 31,
                kind: NodeKind::Custom {
                    spec: Arc::clone(&panic_occ_spec),
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 99,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![
            Connection {
                from: 10,
                output_port: 0,
                to: 30,
                input_port: 0,
            },
            Connection {
                from: 10,
                output_port: 0,
                to: 31,
                input_port: 0,
            },
            Connection {
                from: 31,
                output_port: 0,
                to: 99,
                input_port: 0,
            },
        ],
    };
    let mut inactive_plan = inactive_branch_desc
        .compile_with_registry(48_000.0, 64, false, None, &reg)
        .unwrap();
    assert_eq!(
        inactive_plan.negotiate_event_route(10, note_on),
        Some(EventNegotiation::Native)
    );
    assert_eq!(
        inactive_plan.negotiate_event_route(10, EventKind::Panic),
        Some(EventNegotiation::Native)
    );

    let silence = [0.0f32; 64];
    let mut out_l = [0.0f32; 64];
    let mut out_r = [0.0f32; 64];
    inactive_plan
        .process_with_events(
            [&silence, &silence],
            [&mut out_l, &mut out_r],
            &[
                manifold_core::events::TimedEvent {
                    offset: 0,
                    node: 10,
                    kind: note_on,
                },
                manifold_core::events::TimedEvent {
                    offset: 16,
                    node: 10,
                    kind: EventKind::Panic,
                },
            ],
        )
        .unwrap();
    assert!(
        inactive_legacy_log.lock().unwrap().is_empty(),
        "inactive branch must receive zero MIDI events"
    );
    assert_eq!(
        *panic_occ_log.lock().unwrap(),
        vec![
            EventKind::NoteOnId {
                channel: 0,
                note: 62,
                note_id: 42,
                velocity: 0.75,
            },
            EventKind::Panic,
        ]
    );
    panic_occ_log.lock().unwrap().clear();

    // 2. Mixed Panic fan-out: both active sinks support NoteOnId, but only (31) supports
    //    Panic while (32) lacks Panic. Route MUST negotiate NoteOnId as Native and Panic
    //    as LegacyDowngradeRequired, while direct addressing of (31) keeps Panic Native.
    let mixed_panic_desc = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 10,
                kind: NodeKind::MidiTranspose { semitones: 0.0 },
            },
            NodeSpec {
                id: 31,
                kind: NodeKind::Custom {
                    spec: panic_occ_spec,
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 32,
                kind: NodeKind::Custom {
                    spec: occ_no_panic_spec,
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 40,
                kind: NodeKind::Sum2 {
                    gain_a: 1.0,
                    gain_b: 1.0,
                },
            },
            NodeSpec {
                id: 99,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![
            Connection {
                from: 10,
                output_port: 0,
                to: 31,
                input_port: 0,
            },
            Connection {
                from: 10,
                output_port: 0,
                to: 32,
                input_port: 0,
            },
            Connection {
                from: 31,
                output_port: 0,
                to: 40,
                input_port: 0,
            },
            Connection {
                from: 32,
                output_port: 0,
                to: 40,
                input_port: 1,
            },
            Connection {
                from: 40,
                output_port: 0,
                to: 99,
                input_port: 0,
            },
        ],
    };
    let mut mixed_panic_plan = mixed_panic_desc
        .compile_with_registry(48_000.0, 64, false, None, &reg)
        .unwrap();
    assert_eq!(
        mixed_panic_plan.negotiate_event_route(10, note_on),
        Some(EventNegotiation::Native)
    );
    assert_eq!(
        mixed_panic_plan.negotiate_event_route(10, EventKind::Panic),
        Some(EventNegotiation::LegacyDowngradeRequired)
    );
    assert_eq!(
        mixed_panic_plan.negotiate_event_route(31, EventKind::Panic),
        Some(EventNegotiation::Native)
    );
    assert_eq!(
        mixed_panic_plan.negotiate_event_route(32, EventKind::Panic),
        Some(EventNegotiation::LegacyDowngradeRequired)
    );

    // Host honoring LegacyDowngradeRequired converts Panic -> legacy CC 120 (All Sound Off)
    // and both active fan-out sinks receive it cleanly.
    let downgraded = EventKind::Panic.into_legacy_midi();
    assert_eq!(
        downgraded,
        EventKind::ControlChange {
            channel: 0,
            controller: 120,
            value: 0,
        }
    );
    mixed_panic_plan
        .process_with_events(
            [&silence, &silence],
            [&mut out_l, &mut out_r],
            &[manifold_core::events::TimedEvent {
                offset: 0,
                node: 10,
                kind: downgraded,
            }],
        )
        .unwrap();
    assert_eq!(*panic_occ_log.lock().unwrap(), vec![downgraded]);
    assert_eq!(*occ_no_panic_log.lock().unwrap(), vec![downgraded]);
}
