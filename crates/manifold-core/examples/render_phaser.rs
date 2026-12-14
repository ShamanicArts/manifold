#[path = "support/packs.rs"]
mod packs;

use manifold_core::graph::{Connection, GraphDescription, NodeKind, NodeSpec};
use std::io::Write;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 17 {
        return Err(
            "usage: render_phaser INPUT OUTPUT RATE BLOCK STEP FRAMES BEFORE[5] AFTER[5]".into(),
        );
    }
    let sample_rate: f32 = args[3].parse()?;
    let block: usize = args[4].parse()?;
    let step: usize = args[5].parse()?;
    let frames: usize = args[6].parse()?;
    let before: [f32; 5] = args[7..12]
        .iter()
        .map(|value| value.parse())
        .collect::<Result<Vec<_>, _>>()?
        .try_into()
        .unwrap();
    let after: [f32; 5] = args[12..17]
        .iter()
        .map(|value| value.parse())
        .collect::<Result<Vec<_>, _>>()?
        .try_into()
        .unwrap();
    let raw = std::fs::read(&args[1])?;
    if raw.len() != frames * 8 || block == 0 || !step.is_multiple_of(block) {
        return Err("invalid stereo input or block size".into());
    }
    let input: Vec<f32> = raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect();
    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::InputRaw,
            },
            NodeSpec {
                id: 2,
                kind: packs::node("phaser"),
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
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
    let mut plan = packs::compile(&graph, sample_rate, block)?;
    packs::settle(
        &mut plan,
        2,
        &before
            .iter()
            .enumerate()
            .map(|(id, v)| (id as u32, *v))
            .collect::<Vec<_>>(),
    );
    let mut result = Vec::with_capacity(raw.len());
    for offset in (0..frames).step_by(block) {
        if offset == step {
            for (id, value) in after.into_iter().enumerate() {
                assert!(plan.set_parameter(2, id as u32, value));
            }
        }
        let count = block.min(frames - offset);
        let left: Vec<_> = (0..count)
            .map(|frame| input[(offset + frame) * 2])
            .collect();
        let right: Vec<_> = (0..count)
            .map(|frame| input[(offset + frame) * 2 + 1])
            .collect();
        let mut out_left = vec![0.0; count];
        let mut out_right = vec![0.0; count];
        plan.process([&left, &right], [&mut out_left, &mut out_right]);
        for (&left, &right) in out_left.iter().zip(&out_right) {
            result.extend_from_slice(&left.to_le_bytes());
            result.extend_from_slice(&right.to_le_bytes());
        }
    }
    std::fs::File::create(&args[2])?.write_all(&result)?;
    Ok(())
}
