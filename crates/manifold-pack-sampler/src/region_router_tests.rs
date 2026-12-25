use super::*;
use crate::pack::register_all;
use crate::pack::sample_region_factory;
use manifold_node::{NodeRegistry, SignalKind};

fn prepare() -> Box<dyn CustomNode> {
    let mut registry = NodeRegistry::new();
    register_all(&mut registry).unwrap();
    let factory = registry.get("manifold/region-selector").unwrap();
    let spec = factory.spec();
    assert!(spec.valid());
    assert_eq!(spec.outputs.len(), 8);
    for (index, port) in spec.outputs.iter().enumerate() {
        assert_eq!(port.signal, SignalKind::Midi);
        assert_eq!(port.name, format!("region{}", index + 1));
    }
    let node = factory
        .prepare(&CustomNodeConfig::default(), 48_000.0, 128)
        .unwrap();
    for param in &spec.parameters {
        assert_eq!(node.parameter_target(param.id), Some(param.default));
    }
    node
}

fn set(node: &mut dyn CustomNode, name: &str, value: f32) {
    let factory = region_selector_factory();
    let param = factory
        .spec()
        .parameters
        .iter()
        .find(|p| p.name == name)
        .unwrap();
    assert!(node.set_parameter(param.id, value));
}

fn on(note_id: i32, velocity: f32) -> EventKind {
    EventKind::NoteOnId {
        channel: 2,
        note: 54,
        note_id,
        velocity,
    }
}

fn off(note_id: i32) -> EventKind {
    EventKind::NoteOffId {
        channel: 2,
        note: 54,
        note_id,
    }
}

fn pressure(note_id: i32) -> EventKind {
    EventKind::NoteExpressionId {
        channel: 255,
        note: 255,
        note_id,
        expression_id: 6,
        value: 0.71,
    }
}

fn send(node: &mut dyn CustomNode, event: EventKind) -> Vec<(usize, EventKind)> {
    node.send_event(event);
    let mut buf = [(0, EventKind::AllNotesOff); manifold_node::node_abi::MAX_MIDI_OUT_EVENTS];
    let n = node.drain_midi_output(&mut buf);
    let events = buf[..n].to_vec();
    assert_eq!(node.drain_midi_output(&mut buf), 0);
    events
}

#[test]
fn linked_midi_layers_preserve_owner_and_held_release_across_edit() {
    let mut router = prepare();
    let node = router.as_mut();
    for (name, value) in [
        ("keyMin1", 54.0),
        ("keyMax1", 54.0),
        ("velMin1", 64.0),
        ("trigger2", 1.0),
        ("articulation2", 4.0),
        ("gain2", 0.25),
        ("trigger8", 2.0),
        ("articulation8", 4.0),
        ("gain8", 0.75),
        ("articulation", 4.0),
    ] {
        set(node, name, value);
    }
    assert_eq!(
        send(node, on(20, 0.5)),
        [(0, on(20, 0.5)), (1, on(20, 0.125))]
    );
    set(node, "articulation", 0.0);
    assert_eq!(send(node, on(21, 0.75)), [(0, on(21, 0.75))]);
    assert_eq!(
        send(node, pressure(20)),
        [(0, pressure(20)), (1, pressure(20))]
    );
    assert_eq!(send(node, pressure(21)), [(0, pressure(21))]);
    assert!(send(node, pressure(22)).is_empty());
    assert!(
        send(
            node,
            EventKind::NoteOffId {
                channel: 3,
                note: 54,
                note_id: 20
            }
        )
        .is_empty()
    );
    let mut next = prepare();
    assert!(next.transfer_state_from(node, &[]));
    let next = next.as_mut();
    assert_eq!(send(next, off(21)), [(0, off(21))]);
    assert!(send(next, pressure(21)).is_empty());
    let events = send(next, off(20));
    assert_eq!(
        events,
        [(0, off(20)), (1, off(20)), (7, on(20, 0.375)), (7, off(20))]
    );
    assert!(send(next, off(20)).is_empty());
    assert_eq!(next.meter(0), Some(0.0));

    // A same-frame release pair launches actual PCM. The default region
    // player loops, so explicitly request oneShot on mechanical tails.
    let render = |one_shot: bool| {
        let factory = sample_region_factory();
        let spec = factory.spec();
        let mut player = factory
            .prepare(&CustomNodeConfig::default(), 48_000.0, 128)
            .unwrap();
        assert!(player.receive_resource(
            0,
            manifold_node::resource::STEREO_PCM,
            &[48_000.0],
            &[0.5; 128]
        ));
        let param = spec
            .parameters
            .iter()
            .find(|p| p.name == "oneShot")
            .unwrap();
        if one_shot {
            assert!(player.set_parameter(param.id, 1.0));
        }
        for &(port, event) in &events {
            if port == 7 {
                player.send_event(event);
            }
        }
        let silence = [0.0; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        let mut extra = vec![vec![0.0; 256]; spec.outputs.len() - 1];
        let signals = |ports: &[CustomPortSpec]| {
            std::array::from_fn(|i| ports.get(i).map_or(SignalKind::Audio, |p| p.signal))
        };
        let inputs = [silence.as_slice(); manifold_node::MAX_CUSTOM_PORTS];
        let mut ctx = CustomProcessCtx::new(
            128,
            48_000.0,
            128,
            spec.inputs.len(),
            signals(&spec.inputs),
            inputs,
            inputs,
            spec.outputs.len(),
            signals(&spec.outputs),
            &mut left,
            &mut right,
            &mut extra,
        );
        player.process(&mut ctx);
        left
    };
    let one_shot = render(true);
    assert!(one_shot[..64].iter().all(|&x| x > 0.1));
    assert!(one_shot[64..].iter().all(|&x| x == 0.0));
    assert!(render(false)[64..].iter().all(|&x| x > 0.1));
}

#[test]
fn typed_zero_is_attack_legacy_zero_releases_and_invalid_edit_does_nothing() {
    let mut router = prepare();
    let node = router.as_mut();
    let raw = |velocity| EventKind::NoteOn {
        channel: 2,
        note: 54,
        velocity,
    };
    let end = EventKind::NoteOff {
        channel: 2,
        note: 54,
    };
    assert!(!node.set_parameter(1, f32::NAN));
    assert!(!node.set_parameter(1, 3.0));
    assert!(!node.set_parameter(57, 0.0));
    assert_eq!(send(node, on(1, 0.0)), [(0, on(1, 0.0))]);
    assert!(send(node, on(1, 0.4)).is_empty());
    assert_eq!(node.meter(1), Some(1.0));
    assert_eq!(send(node, raw(64)), [(0, raw(64))]);
    assert_eq!(send(node, raw(40)), [(0, end), (0, raw(40))]);
    assert_eq!(send(node, raw(0)), [(0, end)]);
    assert_eq!(send(node, off(1)), [(0, off(1))]);
    assert_eq!(node.meter(0), Some(0.0));
}

#[test]
fn full_ownership_and_group_off_are_bounded() {
    let mut router = prepare();
    let node = router.as_mut();
    for i in 2..=8 {
        set(node, &format!("trigger{i}"), 1.0);
    }
    for id in 0..MAX_HELD as i32 {
        assert_eq!(send(node, on(id, 0.8)).len(), 8);
    }
    assert!(send(node, on(99, 0.8)).is_empty());
    assert!(send(node, off(99)).is_empty());
    assert_eq!(node.meter(1), Some(1.0));
    assert_eq!(node.meter(0), Some(MAX_HELD as f32));
    let group = send(node, off(-1));
    assert_eq!(group.len(), 8);
    for (port, pair) in group.iter().enumerate() {
        assert_eq!(*pair, (port, off(-1)));
    }
    assert_eq!(node.meter(0), Some(0.0));
    assert_eq!(send(node, on(100, 0.8)).len(), 8);
    let panic = send(node, EventKind::Panic);
    assert_eq!(panic.len(), 8);
    assert!(panic.iter().all(|&(_, e)| e == EventKind::Panic));
    assert!(send(node, off(100)).is_empty());
}

#[test]
fn short_drains_and_queue_exhaustion_never_strand_a_layer() {
    let mut router = prepare();
    let node = router.as_mut();
    set(node, "trigger2", 2.0);
    node.send_event(on(900, 0.5));
    node.send_event(off(900));
    let mut one = [(0, EventKind::AllNotesOff); 1];
    for expected in [
        (0, on(900, 0.5)),
        (0, off(900)),
        (1, on(900, 0.5)),
        (1, off(900)),
    ] {
        assert_eq!(node.drain_midi_output(&mut one), 1);
        assert_eq!(one[0], expected);
    }
    assert_eq!(node.drain_midi_output(&mut one), 0);
    // Simulate a host that stops draining after one successful attack.
    assert_eq!(send(node, on(101, 1.0)), [(0, on(101, 1.0))]);
    for _ in 0..QUEUE {
        node.send_event(EventKind::PitchBend {
            channel: 2,
            value: 8192,
        });
        if node.meter(2) == Some(1.0) {
            break;
        }
    }
    assert_eq!(node.meter(2), Some(1.0));
    assert_eq!(node.meter(0), Some(0.0));
    for port in 0..PORTS {
        assert_eq!(node.drain_midi_output(&mut one), 1);
        assert_eq!(one[0], (port, EventKind::Panic));
    }
    node.reset();
    assert!(send(node, off(101)).is_empty());
    assert_eq!(node.meter(2), Some(0.0));
}
