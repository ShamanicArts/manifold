use manifold_core::graph::{AudioWorkerPool, Connection, GraphDescription, NodeKind, NodeSpec};

fn node(id: u64, kind: NodeKind) -> NodeSpec {
    NodeSpec { id, kind }
}

fn connect(from: u64, from_port: usize, to: u64, to_port: usize) -> Connection {
    Connection {
        from,
        output_port: from_port,
        to,
        input_port: to_port,
    }
}

fn wide_four_lane_graph() -> GraphDescription {
    let mut graph = GraphDescription::default();
    for i in 1..=4u64 {
        let osc = i * 10;
        let gain = osc + 1;
        graph.nodes.push(node(
            osc,
            NodeKind::Oscillator {
                frequency: 110.0 * i as f32,
                amplitude: 0.8,
                waveform: 1,
            },
        ));
        graph.nodes.push(node(
            gain,
            NodeKind::ModulatedGain {
                base: 0.25,
                depth: 0.2,
            },
        ));
        graph.connections.push(connect(osc, 0, gain, 0));
        graph
            .connections
            .push(connect(gain, 0, 100, (i - 1) as usize));
    }
    graph.nodes.push(node(
        100,
        NodeKind::Mixer {
            inputs: 4,
            gains: vec![1.0; 4],
            pans: vec![0.0; 4],
            master: 1.0,
        },
    ));
    graph.nodes.push(node(101, NodeKind::Output));
    graph.connections.push(connect(100, 0, 101, 0));
    graph
}

#[test]
fn wave5_parallel_dispatch_skips_tiny_32_frame_spans_and_stays_bit_exact() {
    let graph = wide_four_lane_graph();
    let mut seq = graph.compile(48_000.0, 256).unwrap();
    let mut par = graph.compile(48_000.0, 256).unwrap();
    let pool = AudioWorkerPool::new(2);

    assert!(
        !par.should_dispatch_parallel(pool.worker_count(), 32),
        "32-frame sub-block on a 4-lane primitive graph should run inline without waking worker threads"
    );
    assert!(
        par.should_dispatch_parallel(pool.worker_count(), 128),
        "128-frame block on a 4-lane graph should still dispatch to the worker pool"
    );

    let silence = [0.0_f32; 128];
    for frames in [32usize, 128usize] {
        let mut sl = vec![0.0_f32; frames];
        let mut sr = vec![0.0_f32; frames];
        let mut pl = vec![0.0_f32; frames];
        let mut pr = vec![0.0_f32; frames];
        seq.process([&silence[..frames], &silence[..frames]], [&mut sl, &mut sr]);
        par.process_parallel(
            &pool,
            [&silence[..frames], &silence[..frames]],
            [&mut pl, &mut pr],
            frames,
        );
        assert_eq!(sl, pl, "left mismatch at frames={frames}");
        assert_eq!(sr, pr, "right mismatch at frames={frames}");
    }
}

#[test]
fn wave5_wide_modulated_graph_still_dispatches_parallel_at_32_frame_sub_blocks() {
    let mut graph = GraphDescription::default();
    // 8 parallel voice lanes with LFO control wire into gain (triggers CONTROL_SUB_BLOCK = 32)
    graph.nodes.push(node(
        1,
        NodeKind::Lfo {
            rate: 3.0,
            waveform: 0,
        },
    ));
    for i in 1..=8u64 {
        let osc = i * 10;
        let gain = osc + 1;
        graph.nodes.push(node(
            osc,
            NodeKind::Oscillator {
                frequency: 110.0 * i as f32,
                amplitude: 0.5,
                waveform: 1,
            },
        ));
        graph.nodes.push(node(
            gain,
            NodeKind::ModulatedGain {
                base: 0.25,
                depth: 0.2,
            },
        ));
        graph.connections.push(connect(osc, 0, gain, 0));
        graph.connections.push(connect(1, 0, gain, 1));
        graph
            .connections
            .push(connect(gain, 0, 200, (i - 1) as usize));
    }
    graph.nodes.push(node(
        200,
        NodeKind::Mixer {
            inputs: 8,
            gains: vec![0.25; 8],
            pans: vec![0.0; 8],
            master: 1.0,
        },
    ));
    graph.nodes.push(node(201, NodeKind::Output));
    graph.connections.push(connect(200, 0, 201, 0));

    let mut seq = graph.compile(48_000.0, 256).unwrap();
    let mut par = graph.compile(48_000.0, 256).unwrap();
    let pool = AudioWorkerPool::new(2);

    assert!(
        par.should_dispatch_parallel(pool.worker_count(), 32),
        "wide 8-lane modulated graph split to 32-frame CONTROL_SUB_BLOCK must still use worker pool"
    );

    let silence = [0.0_f32; 256];
    let mut sl = vec![0.0_f32; 256];
    let mut sr = vec![0.0_f32; 256];
    let mut pl = vec![0.0_f32; 256];
    let mut pr = vec![0.0_f32; 256];
    seq.process([&silence, &silence], [&mut sl, &mut sr]);
    par.process_parallel(&pool, [&silence, &silence], [&mut pl, &mut pr], 256);
    assert_eq!(sl, pl);
    assert_eq!(sr, pr);
}
