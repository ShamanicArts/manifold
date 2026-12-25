#[path = "support/rt_counter.rs"]
mod rt_counter;
use manifold_core::graph::{Connection, GraphDescription, GraphError, NodeKind, NodeSpec};
use rt_counter::ALLOCATIONS;

fn edge(from: u64, to: u64) -> Connection {
    Connection {
        from,
        output_port: 0,
        to,
        input_port: 0,
    }
}

#[test]
fn backward_live_routes_and_audio_blocks_do_not_allocate() {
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
                kind: NodeKind::Output,
            },
            NodeSpec {
                id: 4,
                kind: NodeKind::Gain { gain: 0.8 },
            },
            NodeSpec {
                id: 5,
                kind: NodeKind::Gain { gain: 0.5 },
            },
        ],
        connections: vec![edge(1, 2), edge(2, 3), edge(1, 4), edge(4, 5)],
    };
    let mut plan = graph.compile_patchable(48_000.0, 128).unwrap();
    let input = [1.0; 128];
    let mut left = [0.0; 128];
    let mut right = [0.0; 128];
    // Initialize the counter and exercise one edit before measuring runtime work.
    ALLOCATIONS.with(|count| count.set(None));
    plan.set_route(2, 0, Some(5)).unwrap();
    plan.set_route(2, 0, Some(1)).unwrap();

    ALLOCATIONS.with(|count| count.set(Some(0)));
    for _ in 0..32 {
        plan.set_route(2, 0, Some(5)).unwrap();
        plan.process([&input, &input], [&mut left, &mut right]);
        assert!((left[127] - 0.2).abs() < 1e-6);
        assert_eq!(plan.set_route(5, 0, Some(2)), Err(GraphError::Cycle));
        plan.set_route(2, 0, Some(1)).unwrap();
        plan.process([&input, &input], [&mut left, &mut right]);
        assert!((left[127] - 0.5).abs() < 1e-6);
    }
    let allocations = ALLOCATIONS.with(|count| count.replace(None).unwrap());
    assert_eq!(allocations, 0, "audio block or backward route allocated");
}
