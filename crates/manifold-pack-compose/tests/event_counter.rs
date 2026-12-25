//! Clock partition, reset priority and live state transfer.

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomProcessCtx, MAX_CUSTOM_PORTS, SignalKind,
};
use manifold_pack_compose::{EventCounter, pack};

const RATE: f32 = 48_000.0;

fn counter_block(node: &mut dyn CustomNode, clock: &[f32], reset: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let n = clock.len();
    let mut inputs = [&[][..]; MAX_CUSTOM_PORTS];
    inputs[0] = clock;
    inputs[1] = reset;
    let signals = [SignalKind::Control; MAX_CUSTOM_PORTS];
    let mut indices = vec![f32::NAN; n];
    let mut extra = [vec![f32::NAN; n]];
    let mut ctx = CustomProcessCtx::new(
        n,
        RATE,
        n,
        2,
        signals,
        inputs,
        inputs,
        2,
        signals,
        &mut indices,
        &mut [],
        &mut extra,
    );
    node.process(&mut ctx);
    let [wraps] = extra;
    (indices, wraps)
}

#[test]
fn counter_clock_is_independent_of_render_partitions() {
    let attacks = [
        0, 3, 46, 49, 63, 66, 96, 113, 126, 128, 133, 144, 164, 191, 235, 238,
    ];
    let mut signal = [0.0; 256];
    for i in attacks {
        signal[i] = 0.5;
    }
    // A high gate spanning a slice boundary contributes a single edge.
    signal[64] = 1.0;
    let mut expected = [0.0; 256];
    for (ordinal, &i) in attacks.iter().enumerate() {
        if ordinal % 2 == 1 {
            expected[i] = 1.0;
        }
    }
    for size in [1, 47, 64, 97, 128] {
        let mut node = pack::event_counter_factory()
            .prepare(&CustomNodeConfig::new(), RATE, size)
            .unwrap();
        assert!(node.set_parameter(0, 2.0));
        let mut wraps = vec![];
        let mut indices = vec![];
        for clock in signal.chunks(size) {
            let (index, wrap) = counter_block(node.as_mut(), clock, &[0.0; 128][..clock.len()]);
            indices.extend(index);
            wraps.extend(wrap);
        }
        assert_eq!(wraps, expected, "slice {size}");
        for (i, &index) in indices.iter().enumerate() {
            assert_eq!(index, (attacks.partition_point(|&at| at <= i) % 2) as f32);
        }
    }
}

#[test]
fn counter_resets_win_ties_without_retriggering_the_held_clock() {
    let mut c = EventCounter::new(2);
    let (indices, wraps) = counter_block(
        &mut c,
        &[1.0, 0.0, 1.0, 1.0, 0.0, 1.0, f32::NAN, 0.5],
        &[0.0, 0.0, 0.5, 1.0, 1.0, 1.0, f32::INFINITY, -1.0],
    );
    assert_eq!(indices, [1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0]);
    assert_eq!(wraps, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
    assert!(!c.set_parameter(0, f32::NAN));
    assert!(!c.set_parameter(2, 3.0));
    assert_eq!(c.length(), 2);
    assert!(c.set_parameter(1, f32::MAX));
    assert_eq!(c.step(), EventCounter::LIMIT);
    c.set_length(0);
    assert_eq!(c.advance(), (0, true));
    c.set_length(u32::MAX);
    assert_eq!(c.length(), EventCounter::LIMIT);
    c.set_step(7);
    assert_eq!(c.advance(), (7, false));
    c.set_length(3);
    assert_eq!(c.tick(false, false), (1, false));
    assert_eq!(c.advance(), (2, true));
}

#[test]
fn hot_swap_keeps_edge_history_and_adopts_new_parameters() {
    let factory = pack::event_counter_factory();
    assert!(factory.capabilities().transfers_live_state);
    let make = || {
        factory
            .prepare(&CustomNodeConfig::new(), RATE, 128)
            .unwrap()
    };
    let mut old = make();
    let mut next = make();
    counter_block(old.as_mut(), &[1.0, 0.0, 1.0, 0.0, 1.0], &[0.0; 5]);
    assert!(next.set_parameter(0, 2.0));
    assert!(next.transfer_state_from(old.as_mut(), &[]));
    assert_eq!(next.parameter_target(0), Some(2.0));
    let (indices, wraps) = counter_block(next.as_mut(), &[1.0, 0.0, 1.0], &[0.0; 3]);
    assert_eq!(indices, [1.0, 1.0, 0.0]);
    assert_eq!(wraps, [0.0, 0.0, 1.0]);
    next.reset();
    assert_eq!(counter_block(next.as_mut(), &[1.0], &[0.0]).0, [1.0]);
}

#[test]
fn discrete_attacks_and_sampled_edges_agree() {
    let mut direct = EventCounter::new(5);
    let mut level = EventCounter::new(5);
    for stride in [1, 3, 5, 12, EventCounter::LIMIT] {
        direct.set_step(stride);
        level.set_step(stride);
        for _ in 0..7 {
            let event = direct.advance();
            assert_eq!(level.tick(true, false), event);
            assert_eq!(level.tick(true, false), (event.0, false));
            assert_eq!(level.tick(false, false), (event.0, false));
        }
    }
}
