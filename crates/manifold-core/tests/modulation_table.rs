use manifold_core::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, NodeCapabilities, NodeRegistry,
};
use manifold_core::graph::{
    AudioWorkerPool, Connection, GraphDescription, GraphError, MOD_FLAG_ACTIVE, MOD_FLAG_STEREO,
    ModReduction, ModRouteSpec, ModScale, ModSourceSpec, ModulationConfig, NodeKind, NodeSpec,
};
use manifold_node::{graph_cmd, resource};

struct StereoGainNode {
    gain_l: f32,
    gain_r: f32,
}

impl CustomNode for StereoGainNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let [in_l, in_r] = ctx.input_audio(0).unwrap();
        let [out_l, out_r] = ctx.output_audio(0).unwrap();
        for i in 0..frames {
            out_l[i] = in_l[i] * self.gain_l;
            out_r[i] = in_r[i] * self.gain_r;
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id == 0 && value.is_finite() {
            let v = value.clamp(0.0, 2.0);
            self.gain_l = v;
            self.gain_r = v;
            true
        } else {
            false
        }
    }
    fn set_parameter_stereo(&mut self, id: u32, left: f32, right: f32) -> bool {
        if id == 0 && left.is_finite() && right.is_finite() {
            self.gain_l = left.clamp(0.0, 2.0);
            self.gain_r = right.clamp(0.0, 2.0);
            true
        } else {
            false
        }
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        (id == 0).then_some(0.5 * (self.gain_l + self.gain_r))
    }
}

struct StereoGainFactory {
    spec: CustomNodeSpec,
    stereo: bool,
}

impl CustomNodeFactory for StereoGainFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }
    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            supports_stereo_params: self.stereo,
            ..NodeCapabilities::NONE
        }
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(StereoGainNode {
            gain_l: 0.5,
            gain_r: 0.5,
        }))
    }
}

fn gain_factory(type_id: &str, stereo: bool) -> StereoGainFactory {
    StereoGainFactory {
        spec: CustomNodeSpec {
            type_id: type_id.into(),
            display_name: "Test Gain".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec::float(
                0, "gain", "Gain", 0.0, 2.0, 0.5, "x",
            )],
        },
        stereo,
    }
}

#[test]
fn additive_routes_sum_onto_base_preserve_readback_and_restore_on_remove() {
    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::InputRaw,
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Gain { gain: 0.25 },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
            NodeSpec {
                id: 10,
                kind: NodeKind::Constant { value: 0.5 },
            },
            NodeSpec {
                id: 11,
                kind: NodeKind::Constant { value: 1.0 },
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

    let modulation = ModulationConfig {
        sources: vec![
            ModSourceSpec {
                slot: 0,
                reduction: ModReduction::First,
                bipolar: false,
                lanes: vec![(10, 0)],
            },
            ModSourceSpec {
                slot: 1,
                reduction: ModReduction::First,
                bipolar: false,
                lanes: vec![(11, 0)],
            },
        ],
        routes: vec![
            ModRouteSpec {
                slot: 0,
                active: true,
                bypass: false,
                bipolar: false,
                stereo: false,
                src_slot: 0,
                dst_node: 2,
                dst_param: 0,
                amount: 0.2, // 0.5 * 0.2 * (2.0 - 0.0) = +0.2
                power: 0.0,
                scale: ModScale::Linear,
                min: 0.0,
                max: 2.0,
                aux_src_slot: None,
                aux_amount: 1.0,
            },
            ModRouteSpec {
                slot: 1,
                active: true,
                bypass: false,
                bipolar: false,
                stereo: false,
                src_slot: 1,
                dst_node: 2,
                dst_param: 0,
                amount: 0.15, // 1.0 * 0.15 * (2.0 - 0.0) = +0.3
                power: 0.0,
                scale: ModScale::Linear,
                min: 0.0,
                max: 2.0,
                aux_src_slot: None,
                aux_amount: 1.0,
            },
        ],
        telemetry_active: true,
    };

    let mut plan = graph
        .compile_with_modulation(
            48_000.0,
            128,
            false,
            None,
            &NodeRegistry::new(),
            &modulation,
        )
        .unwrap();

    // Unconnected mod sources must survive compilation.
    assert_eq!(plan.node_active(10), Some(true));
    assert_eq!(plan.node_active(11), Some(true));

    let ones = [1.0_f32; 128];
    let mut out_l = [0.0_f32; 128];
    let mut out_r = [0.0_f32; 128];
    // Run enough blocks for 10 ms Gain smoother to settle at base(0.25) + 0.20 + 0.30 = 0.75.
    for _ in 0..30 {
        plan.process([&ones, &ones], [&mut out_l, &mut out_r]);
    }
    assert!(
        (out_l[127] - 0.75).abs() < 1e-3,
        "expected 0.75, got {}",
        out_l[127]
    );
    // Host readback still returns authored unmodulated base (0.25), not modulated 0.75.
    assert_eq!(plan.parameter_target(2, 0), Some(0.25));
    assert_eq!(plan.mod_target_effective(2, 0), Some((0.75, 0.75)));

    // Live knob drag changes base 0.25 -> 0.50; effective becomes 0.50 + 0.50 = 1.00.
    assert!(plan.set_parameter(2, 0, 0.5));
    for _ in 0..30 {
        plan.process([&ones, &ones], [&mut out_l, &mut out_r]);
    }
    assert!((out_l[127] - 1.0).abs() < 1e-3, "got {}", out_l[127]);
    assert_eq!(plan.parameter_target(2, 0), Some(0.5));

    // Removing both routes restores exact base value 0.50.
    assert!(plan.remove_mod_route(0));
    assert!(plan.remove_mod_route(1));
    assert_eq!(plan.active_mod_route_count(), 0);
    for _ in 0..30 {
        plan.process([&ones, &ones], [&mut out_l, &mut out_r]);
    }
    assert!((out_l[127] - 0.5).abs() < 1e-3, "got {}", out_l[127]);
}

#[test]
fn stereo_param_modulation_splits_lr_on_opt_in_nodes_and_averages_on_mono_nodes() {
    let mut reg = NodeRegistry::new();
    let stereo_f = gain_factory("test/stereo-gain", true);
    let mono_f = gain_factory("test/mono-gain", false);
    let stereo_spec = stereo_f.spec().clone();
    let mono_spec = mono_f.spec().clone();
    reg.register(stereo_f).unwrap();
    reg.register(mono_f).unwrap();

    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::InputRaw,
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Custom {
                    spec: std::sync::Arc::new(stereo_spec),
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Custom {
                    spec: std::sync::Arc::new(mono_spec),
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 4,
                kind: NodeKind::Output,
            },
            NodeSpec {
                id: 10,
                kind: NodeKind::Constant { value: 1.0 },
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

    let modulation = ModulationConfig {
        sources: vec![ModSourceSpec {
            slot: 0,
            reduction: ModReduction::First,
            bipolar: false,
            lanes: vec![(10, 0)],
        }],
        routes: vec![],
        telemetry_active: false,
    };

    let mut plan = graph
        .compile_with_modulation(48_000.0, 128, false, None, &reg, &modulation)
        .unwrap();

    // Install stereo route on stereo-capable node 2 via generic graph_cmd(0, MOD_SET_ROUTE):
    // base 0.5 +/- (1.0 * 0.15 * 2.0) => L = 0.8, R = 0.2.
    assert!(plan.apply_node_command(
        0,
        graph_cmd::MOD_SET_ROUTE,
        &[
            0.0,
            (MOD_FLAG_ACTIVE | MOD_FLAG_STEREO) as f32,
            0.0,
            2.0,
            0.0,
            0.15,
            0.0,
            0.0,
            0.0,
            2.0,
        ],
    ));
    // Also attach a stereo route onto mono-only node 3: base 0.5 +/- 0.3 => average 0.5 on both channels.
    assert!(plan.apply_node_command(
        0,
        graph_cmd::MOD_SET_ROUTE,
        &[
            1.0,
            (MOD_FLAG_ACTIVE | MOD_FLAG_STEREO) as f32,
            0.0,
            3.0,
            0.0,
            0.15,
            0.0,
            0.0,
            0.0,
            2.0,
        ],
    ));

    let ones = [1.0_f32; 128];
    let mut out_l = [0.0_f32; 128];
    let mut out_r = [0.0_f32; 128];
    plan.process([&ones, &ones], [&mut out_l, &mut out_r]);
    // After 1st sub-block (32 samples) cv_latch_prev receives 1.0 from Constant(10).
    // Node 2 scales L*0.8, R*0.2; Node 3 (mono-only) scales both by 0.5 => L=0.4, R=0.1.
    assert!((out_l[127] - 0.4).abs() < 1e-4, "L={}", out_l[127]);
    assert!((out_r[127] - 0.1).abs() < 1e-4, "R={}", out_r[127]);

    // Verify flat MOD_TELEMETRY export through generic export_node_resource(0, 0, MOD_TELEMETRY).
    let (meta_len, data_len) = plan
        .export_node_resource(0, 0, resource::MOD_TELEMETRY, 0, &mut [], &mut [])
        .unwrap();
    assert_eq!(meta_len, 4);
    assert_eq!(data_len, 1 + 2 * 4);
    let mut meta = [0.0_f32; 4];
    let mut data = vec![0.0_f32; data_len];
    let (mw, dw) = plan
        .export_node_resource(0, 0, resource::MOD_TELEMETRY, 0, &mut meta, &mut data)
        .unwrap();
    assert_eq!((mw, dw), (4, data_len));
    assert_eq!(meta, [1.0, 1.0, 2.0, 2.0]);
    assert!((data[0] - 1.0).abs() < 1e-6); // source 0 value
    assert_eq!(data[1], 2.0); // dst_node 2
    assert!((data[3] - 0.8).abs() < 1e-5); // eff_l
    assert!((data[4] - 0.2).abs() < 1e-5); // eff_r
}

#[test]
fn log_scale_aux_power_cycle_free_feedback_and_parallel_dag_parity() {
    // Two LFOs mutually modulating each other's rate (would be a hard cycle with static wires!)
    // plus Log-scaled SVF cutoff modulated with an aux source.
    let make_plan = || {
        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Svf,
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Output,
                },
                NodeSpec {
                    id: 10,
                    kind: NodeKind::Lfo {
                        waveform: 0,
                        rate: 2.0,
                    },
                },
                NodeSpec {
                    id: 11,
                    kind: NodeKind::Lfo {
                        waveform: 0,
                        rate: 3.5,
                    },
                },
                NodeSpec {
                    id: 12,
                    kind: NodeKind::Constant { value: 0.5 },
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
        let modulation = ModulationConfig {
            sources: vec![
                ModSourceSpec {
                    slot: 0,
                    reduction: ModReduction::First,
                    bipolar: true,
                    lanes: vec![(10, 0)],
                },
                ModSourceSpec {
                    slot: 1,
                    reduction: ModReduction::First,
                    bipolar: true,
                    lanes: vec![(11, 0)],
                },
                ModSourceSpec {
                    slot: 2,
                    reduction: ModReduction::First,
                    bipolar: false,
                    lanes: vec![(12, 0)],
                },
            ],
            routes: vec![
                // LFO 1 <-> LFO 2 cross-modulation (cycle-free via ping-pong CV latch)
                ModRouteSpec {
                    slot: 0,
                    active: true,
                    bypass: false,
                    bipolar: true,
                    stereo: false,
                    src_slot: 0,
                    dst_node: 11,
                    dst_param: 1,
                    amount: 0.25,
                    power: 0.0,
                    scale: ModScale::Linear,
                    min: 0.05,
                    max: 20.0,
                    aux_src_slot: None,
                    aux_amount: 1.0,
                },
                ModRouteSpec {
                    slot: 1,
                    active: true,
                    bypass: false,
                    bipolar: true,
                    stereo: false,
                    src_slot: 1,
                    dst_node: 10,
                    dst_param: 1,
                    amount: 0.2,
                    power: 0.0,
                    scale: ModScale::Linear,
                    min: 0.05,
                    max: 20.0,
                    aux_src_slot: None,
                    aux_amount: 1.0,
                },
                // Log-scaled stereo SVF cutoff with aux + power shaping
                ModRouteSpec {
                    slot: 2,
                    active: true,
                    bypass: false,
                    bipolar: true,
                    stereo: true,
                    src_slot: 0,
                    dst_node: 2,
                    dst_param: 1,
                    amount: 0.4,
                    power: 1.0,
                    scale: ModScale::Log,
                    min: 20.0,
                    max: 20_000.0,
                    aux_src_slot: Some(2),
                    aux_amount: 1.0,
                },
            ],
            telemetry_active: true,
        };
        let mut plan = graph
            .compile_with_modulation(
                48_000.0,
                256,
                false,
                None,
                &NodeRegistry::new(),
                &modulation,
            )
            .unwrap();
        plan.set_parameter(2, 1, 1000.0);
        plan
    };

    let mut seq = make_plan();
    let mut par = make_plan();
    let pool = AudioWorkerPool::new(4);

    let mut in_buf = [0.0_f32; 256];
    for (i, s) in in_buf.iter_mut().enumerate() {
        *s = ((i as f32 * 0.13).sin() * 0.5) + ((i as f32 * 0.37).cos() * 0.3);
    }
    let mut seq_l = [0.0_f32; 256];
    let mut seq_r = [0.0_f32; 256];
    let mut par_l = [0.0_f32; 256];
    let mut par_r = [0.0_f32; 256];

    for _ in 0..16 {
        seq.process([&in_buf, &in_buf], [&mut seq_l, &mut seq_r]);
        par.process_parallel(&pool, [&in_buf, &in_buf], [&mut par_l, &mut par_r], 256);
        for i in 0..256 {
            assert_eq!(seq_l[i].to_bits(), par_l[i].to_bits(), "L mismatch at {i}");
            assert_eq!(seq_r[i].to_bits(), par_r[i].to_bits(), "R mismatch at {i}");
        }
    }
    // Stereo SVF cutoff modulation must diverge L vs R cleanly on identical stereo input.
    let lr_diff: f32 = seq_l
        .iter()
        .zip(&seq_r)
        .map(|(l, r)| (l - r).abs())
        .fold(0.0, f32::max);
    assert!(
        lr_diff > 1e-3,
        "expected stereo SVF L/R divergence, got {lr_diff}"
    );
}

#[test]
fn voice_to_fx_reduction_and_idle_sleep_waking() {
    let graph = GraphDescription {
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
                kind: NodeKind::Output,
            },
            NodeSpec {
                id: 20,
                kind: NodeKind::Constant { value: 0.2 },
            },
            NodeSpec {
                id: 21,
                kind: NodeKind::Constant { value: 0.8 },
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
    let modulation = ModulationConfig {
        sources: vec![ModSourceSpec {
            slot: 0,
            reduction: ModReduction::MaxAbs,
            bipolar: false,
            lanes: vec![(20, 0), (21, 0)],
        }],
        routes: vec![ModRouteSpec {
            slot: 0,
            active: true,
            bypass: false,
            bipolar: false,
            stereo: false,
            src_slot: 0,
            dst_node: 2,
            dst_param: 0,
            amount: 1.0,
            power: 0.0,
            scale: ModScale::Linear,
            min: 0.0,
            max: 1.0,
            aux_src_slot: None,
            aux_amount: 1.0,
        }],
        telemetry_active: false,
    };
    let mut plan = graph
        .compile_with_modulation(
            48_000.0,
            128,
            false,
            None,
            &NodeRegistry::new(),
            &modulation,
        )
        .unwrap();
    // Enable idle_sleep: Gain base is 0.0, but it IS modulated by ModulationTable,
    // so Gain AND both Constant voice lanes (20, 21) must stay awake!
    plan.set_idle_sleep(true);
    let ones = [1.0_f32; 128];
    let mut out_l = [0.0_f32; 128];
    let mut out_r = [0.0_f32; 128];
    for _ in 0..30 {
        plan.process([&ones, &ones], [&mut out_l, &mut out_r]);
    }
    assert!(
        (out_l[127] - 0.8).abs() < 1e-3,
        "MaxAbs reduction should wake Gain from 0.0 to 0.8 under idle_sleep, got {}",
        out_l[127]
    );
}

#[test]
fn multi_route_distinct_domains_are_strictly_commutative() {
    let make_plan = |first_max: f32, second_max: f32| {
        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::Constant { value: 0.125 },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Gain { gain: 1.0 },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Output,
                },
                NodeSpec {
                    id: 10,
                    kind: NodeKind::Constant { value: 1.0 },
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
        let modulation = ModulationConfig {
            sources: vec![ModSourceSpec {
                slot: 0,
                reduction: ModReduction::First,
                bipolar: false,
                lanes: vec![(10, 0)],
            }],
            routes: vec![
                ModRouteSpec {
                    slot: 0,
                    active: true,
                    bypass: false,
                    bipolar: false,
                    stereo: false,
                    src_slot: 0,
                    dst_node: 2,
                    dst_param: 0,
                    amount: 0.125,
                    power: 0.0,
                    scale: ModScale::Linear,
                    min: 0.0,
                    max: first_max,
                    aux_src_slot: None,
                    aux_amount: 1.0,
                },
                ModRouteSpec {
                    slot: 1,
                    active: true,
                    bypass: false,
                    bipolar: false,
                    stereo: false,
                    src_slot: 0,
                    dst_node: 2,
                    dst_param: 0,
                    amount: 0.125,
                    power: 0.0,
                    scale: ModScale::Linear,
                    min: 0.0,
                    max: second_max,
                    aux_src_slot: None,
                    aux_amount: 1.0,
                },
            ],
            telemetry_active: false,
        };
        graph
            .compile_with_modulation(
                48_000.0,
                128,
                false,
                None,
                &NodeRegistry::new(),
                &modulation,
            )
            .unwrap()
    };

    let mut plan_ab = make_plan(2.0, 8.0);
    let mut plan_ba = make_plan(8.0, 2.0);
    let zeros = [0.0_f32; 128];
    let mut l_ab = [0.0_f32; 128];
    let mut r_ab = [0.0_f32; 128];
    let mut l_ba = [0.0_f32; 128];
    let mut r_ba = [0.0_f32; 128];
    for _ in 0..30 {
        plan_ab.process([&zeros, &zeros], [&mut l_ab, &mut r_ab]);
        plan_ba.process([&zeros, &zeros], [&mut l_ba, &mut r_ba]);
    }
    // Base 1.0 + 0.125*(2-0) + 0.125*(8-0) = 2.25 regardless of route order (clamped to Gain max 4.0).
    assert_eq!(plan_ab.mod_target_effective(2, 0), Some((2.25, 2.25)));
    assert_eq!(plan_ba.mod_target_effective(2, 0), Some((2.25, 2.25)));
    for i in 0..128 {
        assert_eq!(
            l_ab[i].to_bits(),
            l_ba[i].to_bits(),
            "route order mismatch at sample {i}: {} vs {}",
            l_ab[i],
            l_ba[i]
        );
    }
}

#[test]
fn cv_latch_cadence_is_block_partition_and_mid_block_noop_invariant() {
    let make_plan = || {
        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::Constant { value: 0.25 },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Gain { gain: 1.0 },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Gain { gain: 1.0 },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Output,
                },
                NodeSpec {
                    id: 10,
                    kind: NodeKind::Lfo {
                        waveform: 0,
                        rate: 19.0,
                    },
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
        let modulation = ModulationConfig {
            sources: vec![ModSourceSpec {
                slot: 0,
                reduction: ModReduction::First,
                bipolar: true,
                lanes: vec![(10, 0)],
            }],
            routes: vec![ModRouteSpec {
                slot: 0,
                active: true,
                bypass: false,
                bipolar: true,
                stereo: false,
                src_slot: 0,
                dst_node: 2,
                dst_param: 0,
                amount: 0.25,
                power: 0.0,
                scale: ModScale::Linear,
                min: 0.0,
                max: 2.0,
                aux_src_slot: None,
                aux_amount: 1.0,
            }],
            telemetry_active: false,
        };
        graph
            .compile_with_modulation(
                48_000.0,
                256,
                false,
                None,
                &NodeRegistry::new(),
                &modulation,
            )
            .unwrap()
    };

    let total = 256;
    let zeros = vec![0.0_f32; total];
    let mut ref_l = vec![0.0_f32; total];
    let mut ref_r = vec![0.0_f32; total];
    let mut plan_ref = make_plan();
    plan_ref.process([&zeros, &zeros], [&mut ref_l, &mut ref_r]);

    // Split at frame 31 with an unrelated no-op gain=1.0 edit, plus irregular partitions.
    let mut split_l = vec![0.0_f32; total];
    let mut split_r = vec![0.0_f32; total];
    let mut plan_split = make_plan();
    let chunks = [31usize, 1, 17, 15, 63, 1, 128];
    let mut pos = 0;
    for (idx, &len) in chunks.iter().enumerate() {
        plan_split.process(
            [&zeros[pos..pos + len], &zeros[pos..pos + len]],
            [&mut split_l[pos..pos + len], &mut split_r[pos..pos + len]],
        );
        if idx == 0 {
            // Unrelated no-op edit at frame 31 must not shift the 32-sample CV latch grid.
            assert!(plan_split.set_parameter(3, 0, 1.0));
        }
        pos += len;
    }
    assert_eq!(pos, total);

    for i in 0..total {
        assert_eq!(
            ref_l[i].to_bits(),
            split_l[i].to_bits(),
            "partition/mid-block no-op mismatch at sample {i}: {} vs {}",
            ref_l[i],
            split_l[i]
        );
        assert_eq!(
            ref_r[i].to_bits(),
            split_r[i].to_bits(),
            "partition/mid-block no-op mismatch R at sample {i}"
        );
    }
}

#[test]
fn direct_control_wire_updates_mod_target_effective_telemetry() {
    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::Constant { value: 1.0 },
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Gain { gain: 1.0 },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
            NodeSpec {
                id: 4,
                kind: NodeKind::ControlValue { value: 0.25 },
            },
            NodeSpec {
                id: 10,
                kind: NodeKind::Constant { value: 1.0 },
            },
        ],
        connections: vec![
            Connection {
                from: 1,
                output_port: 0,
                to: 2,
                input_port: 0,
            },
            // Direct control wire overrides Gain.level (parameter port 1 on Gain) to 0.25.
            Connection {
                from: 4,
                output_port: 0,
                to: 2,
                input_port: 1,
            },
            Connection {
                from: 2,
                output_port: 0,
                to: 3,
                input_port: 0,
            },
        ],
    };
    let modulation = ModulationConfig {
        sources: vec![ModSourceSpec {
            slot: 0,
            reduction: ModReduction::First,
            bipolar: false,
            lanes: vec![(10, 0)],
        }],
        routes: vec![ModRouteSpec {
            slot: 0,
            active: true,
            bypass: false,
            bipolar: false,
            stereo: false,
            src_slot: 0,
            dst_node: 2,
            dst_param: 0,
            amount: 0.25, // 1.0 * 0.25 * (4.0 - 0.0) = +1.0
            power: 0.0,
            scale: ModScale::Linear,
            min: 0.0,
            max: 4.0,
            aux_src_slot: None,
            aux_amount: 1.0,
        }],
        telemetry_active: true,
    };
    let mut plan = graph
        .compile_with_modulation(
            48_000.0,
            128,
            false,
            None,
            &NodeRegistry::new(),
            &modulation,
        )
        .unwrap();
    let zeros = [0.0_f32; 128];
    let mut out_l = [0.0_f32; 128];
    let mut out_r = [0.0_f32; 128];
    for _ in 0..30 {
        plan.process([&zeros, &zeros], [&mut out_l, &mut out_r]);
    }
    // Actual audio and MOD_TELEMETRY effective must both report wired 0.25 + 1.0 = 1.25 (not cached base 2.0).
    assert!((out_l[127] - 1.25).abs() < 1e-3, "audio got {}", out_l[127]);
    assert_eq!(plan.mod_target_effective(2, 0), Some((1.25, 1.25)));
}

#[test]
fn cascaded_finite_tail_nodes_sum_along_dag_paths() {
    struct FirEchoNode {
        tail: u32,
    }
    impl CustomNode for FirEchoNode {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            let frames = ctx.frames();
            let [in_l, in_r] = ctx.input_audio(0).unwrap();
            let [out_l, out_r] = ctx.output_audio(0).unwrap();
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
        }
        fn set_parameter(&mut self, _: u32, _: f32) -> bool {
            false
        }
        fn parameter_target(&self, _: u32) -> Option<f32> {
            None
        }
        fn tail_samples(&self) -> Option<u32> {
            Some(self.tail)
        }
    }
    struct FirEchoFactory(CustomNodeSpec, u32);
    impl CustomNodeFactory for FirEchoFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.0
        }
        fn prepare(
            &self,
            _: &CustomNodeConfig,
            _: f32,
            _: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(FirEchoNode { tail: self.1 }))
        }
    }
    let spec = CustomNodeSpec {
        type_id: "test/fir-echo-64".into(),
        display_name: "FIR Echo 64".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![],
    };
    let mut reg = NodeRegistry::new();
    reg.register(FirEchoFactory(spec.clone(), 64)).unwrap();

    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::InputRaw,
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Custom {
                    spec: std::sync::Arc::new(spec.clone()),
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Custom {
                    spec: std::sync::Arc::new(spec),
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

    let plan = graph
        .compile_with_registry(48_000.0, 128, false, None, &reg)
        .unwrap();
    assert_eq!(plan.tail_samples(), Some(128));

    // Patchable plan recomputed after live reroute must also sum to 128 in series, 64 in parallel.
    let mut patchable = graph
        .compile_with_registry(48_000.0, 128, true, None, &reg)
        .unwrap();
    assert_eq!(patchable.tail_samples(), Some(128));
    // Re-route node 3 directly from input 1 (parallel) -> tail drops from 128 to 64.
    assert!(patchable.set_route_from(3, 0, Some((1, 0))).is_ok());
    assert_eq!(patchable.tail_samples(), Some(64));
}
