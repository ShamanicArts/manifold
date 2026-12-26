//! Native modulation-route test. See stereo.md for the disposable Cargo project.
use manifold_core::graph::{
    Connection, GraphDescription, ModReduction, ModRouteSpec, ModScale, ModSourceSpec,
    ModulationConfig, NodeKind, NodeSpec,
};
use manifold_node::{CustomNodeConfig, CustomNodeFactory, NodeRegistry};
use manifold_pack_fx::pack::analog_filter_factory;
use std::sync::Arc;

const N: usize = 128;
const SR: f32 = 48_000.0;

fn trial(factor: usize, stereo: bool, hz: f32) -> f32 {
    let mut registry = NodeRegistry::new();
    manifold_pack_fx::register_all(&mut registry).unwrap();
    let filter = NodeKind::Custom {
        spec: Arc::new(analog_filter_factory().spec().clone()),
        config: CustomNodeConfig::new().with("oversample", factor as f64),
    };
    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::InputRaw,
            },
            NodeSpec {
                id: 2,
                kind: filter,
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
            NodeSpec {
                id: 4,
                kind: NodeKind::Constant { value: 1.0 },
            },
        ],
        connections: vec![
            Connection {
                from: 1,
                to: 2,
                input_port: 0,
                output_port: 0,
            },
            Connection {
                from: 2,
                to: 3,
                input_port: 0,
                output_port: 0,
            },
        ],
    };
    let modulation = ModulationConfig {
        sources: vec![ModSourceSpec {
            slot: 0,
            reduction: ModReduction::First,
            bipolar: false,
            lanes: vec![(4, 0)],
        }],
        routes: vec![],
        telemetry_active: false,
    };
    let mut p = graph
        .compile_with_modulation(SR, N, false, None, &registry, &modulation)
        .unwrap();
    assert!(p.set_parameter(2, 1, 250.0)); // cutoffHz
    assert!(p.set_parameter(2, 2, 0.0)); // resonance
    p.reset_processing();
    let route = ModRouteSpec {
        slot: 0,
        active: true,
        bypass: false,
        bipolar: false,
        stereo,
        src_slot: 0,
        dst_node: 2,
        dst_param: 6, // fmDepth, no signal on FM port
        amount: 0.05,
        power: 0.0,
        scale: ModScale::Linear,
        min: -1.0,
        max: 1.0,
        aux_src_slot: None,
        aux_amount: 1.0,
    };
    let (mut l, mut r) = ([0.0; N], [0.0; N]);
    let mut peak = 0.0_f32;
    for b in 0..33 {
        if b == 16 {
            assert!(p.set_mod_route(&route));
        }
        if b == 32 {
            let (a, z) = p.mod_target_effective(2, 6).unwrap();
            assert!((a - 0.1).abs() < 1e-6);
            assert!((z - if stereo { -0.1 } else { 0.1 }).abs() < 1e-6);
            assert!(p.remove_mod_route(0));
            assert_eq!(p.active_mod_route_count(), 0);
        }
        let x: [f32; N] = std::array::from_fn(|i| {
            0.2 * (std::f32::consts::TAU * hz * (b * N + i) as f32 / SR).cos()
        });
        p.process([&x, &x], [&mut l, &mut r]);
        assert!(l.iter().chain(&r).all(|s| s.is_finite()));
        peak = l
            .iter()
            .zip(&r)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        if b < 32 || !stereo {
            assert!(peak < 1e-6, "unexpected side signal in block {b}: {peak}");
        }
    }
    println!(
        "{factor}x hz={hz:3} stereo={stereo:5} first_L={:.6} first_R={:.6} peak_diff={peak:.6}",
        l[0], r[0]
    );
    peak
}

fn main() {
    let mut worst = 0.0_f32;
    for factor in [1, 2, 4, 8] {
        for hz in [0.0, 100.0] {
            trial(factor, false, hz);
            worst = worst.max(trial(factor, true, hz));
        }
    }
    if std::env::args().any(|a| a == "--check") {
        assert!(
            worst < 1e-6,
            "stereo route removal changed a channel by {worst}"
        );
    }
}
