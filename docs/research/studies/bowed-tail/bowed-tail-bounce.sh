#!/bin/sh
# Run from a Manifold source checkout. The only sound is a calibration note in
# two temporary Float32 bounces. Both files are removed after measurement.
set -eu
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cargo build --locked -p manifold-native --no-default-features --features pack-synth --target-dir "$work/target"
cat >"$work/witness.rs" <<'RUST'
use manifold_core::{
    events::EventKind,
    graph::{Connection, GraphDescription, NodeKind, NodeSpec},
};
use manifold_native::offline_bounce::{
    OfflineBounceConfig, OfflineRenderer, TailPolicy, read_wav_interleaved,
};
use manifold_node::{CustomNodeConfig, CustomNodeFactory, NodeRegistry};
use std::sync::Arc;
fn main() {
    let mut registry = NodeRegistry::new();
    let f = manifold_pack_synth::pack::bowed_string_factory();
    let spec = Arc::new(f.spec().clone());
    registry.register(f).unwrap();
    let mut graph = GraphDescription::default();
    let kinds = [
        NodeKind::MidiInput,
        NodeKind::MidiCc {
            params: [1., 16., 26.],
        },
        NodeKind::AttenuverterBias {
            amount: 0.24,
            bias: 0.55,
        },
        NodeKind::Custom {
            spec,
            config: CustomNodeConfig::new(),
        },
        NodeKind::Output,
    ];
    for (i, kind) in kinds.into_iter().enumerate() {
        graph.nodes.push(NodeSpec {
            id: i as u64 + 1,
            kind,
        })
    }
    for (from, to, port) in [
        (1, 2, "midi"),
        (1, 4, "midi"),
        (2, 3, "cv"),
        (3, 4, "parameter:2"),
        (4, 5, "in"),
    ] {
        let src = &graph.nodes[from - 1].kind;
        let dst = &graph.nodes[to - 1].kind;
        let input_port = (0..dst.input_port_count())
            .find(|&i| dst.input_port_name(i).as_deref() == Some(port))
            .unwrap_or_else(|| {
                panic!(
                    "input {to} {port} names {:?}",
                    (0..dst.input_port_count())
                        .map(|i| dst.input_port_name(i))
                        .collect::<Vec<_>>()
                )
            });
        let output_port = (0..src.output_port_count())
            .find(|&i| src.output_port_signal(i) == dst.input_port_signal(input_port))
            .unwrap();
        graph.connections.push(Connection {
            from: from as u64,
            to: to as u64,
            input_port,
            output_port,
        });
    }
    let end = (614 + 356 + 473) * 128 + 7;
    let events = [
        (
            7,
            EventKind::NoteOn {
                channel: 3,
                note: 28,
                velocity: 115,
            },
        ),
        (
            614 * 128 + 7,
            EventKind::ControlChange {
                channel: 3,
                controller: 1,
                value: 115,
            },
        ),
        (
            (614 + 356) * 128 + 7,
            EventKind::ControlChange {
                channel: 3,
                controller: 1,
                value: 0,
            },
        ),
        (
            end,
            EventKind::NoteOff {
                channel: 3,
                note: 28,
            },
        ),
    ];
    let path = std::path::Path::new(&std::env::args().nth(1).unwrap()).to_path_buf();
    let mut fixed = Vec::new();
    for tail_policy in [
        TailPolicy::FixedFrames(12 * 48000),
        TailPolicy::PlanTailOrSilence {
            max_tail_frames: 12 * 48000,
            silence_threshold_db: -100.,
            consecutive_silent_frames: 4800,
        },
    ] {
        let mut plan = graph
            .compile_with_registry(48000., 128, false, None, &registry)
            .unwrap();
        for (parameter, value) in [
            (0, 41.203445),
            (1, 3.2),
            (2, 0.55),
            (3, 0.14),
            (4, 0.65),
            (5, 0.),
            (6, 4.1),
            (7, 0.),
            (8, 0.55),
        ] {
            assert!(plan.set_parameter(4, parameter, value));
        }
        let config = OfflineBounceConfig {
            block_frames: 128,
            duration_frames: end + 1,
            tail_policy,
            ..Default::default()
        };
        let report =
            OfflineRenderer::bounce_stereo_to_wav(&mut plan, &config, &events, &path, None)
                .unwrap();
        let (_, _, samples) = read_wav_interleaved(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(samples.iter().all(|x| x.is_finite()));
        let peak = |s: &[f32]| s.iter().map(|x| x.abs()).fold(0.0, f32::max);
        let post = &samples[2 * end as usize..];
        println!(
            "plan={:?} written={} tail={}s last10ms={:.9}",
            plan.tail_samples(),
            report.frames_written,
            report.tail_frames_written as f64 / 48000.,
            peak(&post[post.len() - 960..])
        );
        if fixed.is_empty() {
            for t in [1., 1.58, 1.855, 2., 3., 5., 7., 9., 10., 12.] {
                let j = (t * 96000.) as usize;
                println!("at {t}s last 200ms peak={:.9}", peak(&post[j - 19200..j]));
            }
            fixed = samples;
        } else {
            assert_eq!(samples, fixed[..samples.len()]);
            println!("peak discarded={:.9}", peak(&fixed[samples.len()..]));
        }
    }
}
RUST
deps="$work/target/debug/deps"
rustc --edition 2024 "$work/witness.rs" -L dependency="$deps" \
  --extern manifold_native="$work/target/debug/libmanifold_native.rlib" \
  --extern manifold_node="$(echo "$deps"/libmanifold_node-*.rlib)" \
  --extern manifold_core="$(echo "$deps"/libmanifold_core-*.rlib)" \
  --extern manifold_pack_synth="$deps/libmanifold_pack_synth.rlib" -o "$work/witness"
"$work/witness" "$work/reference.wav"
