//! Proves `ExecutionPlan::process_parallel` performs zero heap allocations and
//! zero heap deallocations on the caller and all worker threads across 200
//! consecutive blocks of a 64-track graph after construction and warm-up.

#[path = "support/parallel_counter.rs"]
mod parallel_counter;

use manifold_core::graph::{Connection, GraphDescription, NodeKind, NodeSpec};

fn connect(from: u64, to: u64, to_port: usize) -> Connection {
    Connection {
        from,
        output_port: 0,
        to,
        input_port: to_port,
    }
}

fn build_64_track_graph() -> GraphDescription {
    const TRACKS: usize = 64;
    let mut graph = GraphDescription::default();
    for track in 0..TRACKS {
        let base = 1000 + track as u64 * 4;
        graph.nodes.push(NodeSpec {
            id: base,
            kind: NodeKind::Oscillator {
                frequency: 55.0 + track as f32 * 6.1,
                amplitude: 0.8,
                waveform: (track % 4) as u32,
            },
        });
        graph.nodes.push(NodeSpec {
            id: base + 1,
            kind: NodeKind::Svf,
        });
        graph.nodes.push(NodeSpec {
            id: base + 2,
            kind: NodeKind::Delay { max_delay_ms: 60.0 },
        });
        graph.nodes.push(NodeSpec {
            id: base + 3,
            kind: NodeKind::FixedGain { gain: 0.3 },
        });
        graph.connections.push(connect(base, base + 1, 0));
        graph.connections.push(connect(base + 1, base + 2, 0));
        graph.connections.push(connect(base + 2, base + 3, 0));
    }
    let mixer = 5000;
    graph.nodes.push(NodeSpec {
        id: mixer,
        kind: NodeKind::Mixer {
            inputs: TRACKS,
            gains: vec![0.03; TRACKS],
            pans: (0..TRACKS)
                .map(|track| ((track as f32 / TRACKS as f32) * 2.0 - 1.0) * 0.8)
                .collect(),
            master: 1.0,
        },
    });
    for track in 0..TRACKS {
        let base = 1000 + track as u64 * 4;
        graph.connections.push(connect(base + 3, mixer, track));
    }
    graph.nodes.push(NodeSpec {
        id: 6000,
        kind: NodeKind::Output,
    });
    graph.connections.push(connect(mixer, 6000, 0));
    graph
}

#[test]
fn process_parallel_is_zero_alloc_and_zero_dealloc() {
    const FRAMES: usize = 256;
    const BLOCKS: usize = 200;
    let graph = build_64_track_graph();
    let mut plan = graph.compile(48_000.0, FRAMES).unwrap();
    for track in 0..64u64 {
        let delay = 1000 + track * 4 + 2;
        assert!(plan.set_parameter(delay, 0, 2.0));
    }
    let mut patch_plan = graph.compile_patchable(48_000.0, FRAMES).unwrap();
    for track in 0..64u64 {
        let delay = 1000 + track * 4 + 2;
        assert!(patch_plan.set_parameter(delay, 0, 2.0));
    }
    let pool = parallel_counter::measured_pool(4);
    let input = vec![0.0f32; FRAMES];
    let mut out_l = vec![0.0f32; FRAMES];
    let mut out_r = vec![0.0f32; FRAMES];
    // Warm worker wakeups and any one-time lazy state before arming counters.
    for _ in 0..16 {
        plan.process_parallel(&pool, [&input, &input], [&mut out_l, &mut out_r], FRAMES);
    }
    parallel_counter::start();
    for _ in 0..BLOCKS {
        plan.process_parallel(&pool, [&input, &input], [&mut out_l, &mut out_r], FRAMES);
    }
    // Live route edit on a patchable plan rebuilds the ParallelDag in place.
    let route_result = patch_plan.set_route_from(1003, 0, Some((1004, 0)));
    let (allocations, deallocations) = parallel_counter::stop();

    assert!(
        route_result.is_ok(),
        "live set_route_from must succeed: {route_result:?}"
    );
    let peak = out_l
        .iter()
        .chain(&out_r)
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    assert_eq!(
        allocations, 0,
        "process_parallel allocated on the caller or a worker thread"
    );
    assert_eq!(
        deallocations, 0,
        "process_parallel deallocated on the caller or a worker thread"
    );
    assert!(
        peak > 0.01,
        "warmed graph should be audible, got peak {peak}"
    );
}
