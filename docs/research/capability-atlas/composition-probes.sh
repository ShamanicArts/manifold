#!/bin/sh
# Run with sh from a Manifold checkout containing the pinned revision.
# Requires git, tar, Cargo, Node.js and the workspace toolchain / registry.
# Only the temporary archive receives additional integration test targets.
set -eu
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
revision=a4fb43f8a12717906d6989b78d689845373996e7
git archive "$revision" Cargo.toml Cargo.lock crates projects 'packages/manifold/*.js' packages/manifold/package.json packages/manifold/runtime/manifold.wasm packages/manifold/runtime/packs/manifold-daw.wasm > "$tmp/tree.tar"
cd "$tmp"
tar -xf tree.tar
unset MANIFOLD_EXPORT_CONFIG
export CARGO_TARGET_DIR="$tmp/target"
case "${1:-}" in
  '') set -- ;;
  --ignore-rust-version) set -- --ignore-rust-version ;;
  *) echo "Only optional argument: --ignore-rust-version" >&2; exit 2 ;;
esac
node --input-type=module <<'JS'
import { createDevice, lowerDevice, midi } from './packages/manifold/device.js';
import * as P from './packages/manifold/primitives.js';
import { writeFileSync } from 'node:fs';
function add(tag,primitive,params,transform) {
  const d=createDevice({id:'pulse',name:'Pulse'});
  d.output('events',midi.events);
  let lane=d.add('lane',P[primitive],params);
  if(transform){
    const transformNode=d.add('transform',P[transform]);
    d.connect(lane.outputs.midi,transformNode.inputs.midi);
    lane=transformNode;
  }
  d.connect(lane.outputs.midi,d.outputs.events);
  const {project}=lowerDevice(d);
  const id=project.instances.find(x=>x.path.endsWith('/processors/lane')).nodeId;
  writeFileSync(tag+'.json', JSON.stringify({project,id}));
}
for(const rotation of [0,1])add('e'+rotation,'euclideanSeq',{steps:8,pulses:3,rotation,accent:1,velocity:80,swing:0,division:3});
add('chord','euclideanSeq',{steps:8,pulses:3,rotation:1,accent:1,velocity:80,swing:0,division:3},'chordEngine');
add('chance','euclideanSeq',{steps:8,pulses:8,rotation:0,probability:0.5,swing:0,division:3});
for(const length of [2,3,4,5,6,7,8,12,16])add('t'+length,'turingMachine',{length,lock:0,scale:5,rangeOct:2,division:3});
add('step','stepSequencer',{division:3,direction:2,swing:0});
add('swing','stepSequencer',{division:3,direction:0,swing:.5});
add('clip','midiClip',{swing:0});
add('shuffle','midiClip',{swing:.5});
for(const gravity of [0,1])add('m'+gravity,'markovMelody',{gravity,restProb:0,division:3,phraseLen:4});

JS
node --input-type=module <<'JS'
import {createExternalNodeBridge,sendNodeCommand} from './packages/manifold/wasm-bridge.js';
import {readFileSync} from 'node:fs';
const bridge=createExternalNodeBridge();
const read=file=>readFileSync('./packages/manifold/runtime/'+file+'.wasm');
const {instance:{exports:w}}=await WebAssembly.instantiate(read("manifold"),bridge.imports);
bridge.bindCore(w);
await bridge.loadModule(read("packs/manifold-daw"));
import {PORT_CATALOG} from './packages/manifold/catalog.generated.js';
import {strict as check} from 'node:assert';
const {project:{signal:s},id}=JSON.parse(readFileSync('./clip.json','utf8'));
check.equal(w.manifold_graph_begin(s.nodes.length,s.connections.length),1);
import {packNodeConfig} from './packages/manifold/pack-manifest.js';
for(const node of s.nodes) {
    if(node.id===id) check.ok(bridge.addCustomNode(node.id,'manifold/midi-clip',packNodeConfig(node,s.initialParameters)));
    else check.equal(w.manifold_graph_node(node.id,PORT_CATALOG[node.type].code,0,0),1);
}
for(const e of s.connections) check.equal(w.manifold_graph_edge_ports(e.from,e.outputPort,e.to,e.inputPort),1);
const bytes=new TextEncoder().encode(JSON.stringify(s.io));
check.equal(w.manifold_graph_io_begin(bytes.length),1);
new Uint8Array(w.memory.buffer,w.manifold_graph_io_ptr(),bytes.length).set(bytes);
check.equal(w.manifold_graph_io_commit(),1);
check.equal(w.manifold_prepare(48000,256),1);
for (const n of [128,129,204,205,1024]) {
  const rows=Array.from({length:n},(_,i)=>[i,0.1,60,80,1]).flat();
  console.log('C11 Wasm core/DAW',n,!!w.manifold_command_args(rows.length),sendNodeCommand(w,id,1,rows));
}
bridge.destroyAll();
JS
cat >crates/manifold-native/tests/composition_probe.rs <<'RS'
use manifold_core::{TempoMap, events::EventKind};
use manifold_native::{NativeProcessor, project::NativeProject};
use std::collections::BTreeSet;
const TICK: usize = 6000;
fn prepare(tag: &str) -> (NativeProcessor, u64) {
    let path = format!("{}/../../{tag}.json", env!("CARGO_MANIFEST_DIR"));
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let pr = NativeProject::parse(&serde_json::to_vec(&data["project"]).unwrap()).unwrap();
    let mut p = pr.prepare(48000., 256).unwrap();
    p.set_tempo_map(Some(TempoMap::constant(120., 4, 4).unwrap()));
    p.set_transport_sample(0);
    p.set_transport(manifold_core::TransportState {
        valid: true,
        playing: true,
        tempo_bpm: 120.,
        ..Default::default()
    });
    (p, data["id"].as_u64().unwrap())
}
type Hit = (usize, u8, u8);
fn render(p: &mut NativeProcessor, steps: usize, block: usize) -> Vec<Hit> {
    let mut hits = vec![];
    for start in (0..steps * TICK).step_by(block) {
        let n = block.min(steps * TICK - start);
        p.process_io(&[], &mut [], n, &[]).unwrap();
        for ev in p.midi_output_events() {
            if let EventKind::NoteOn { note, velocity, .. } = ev.kind {
                hits.push((start + ev.offset, note, velocity));
            }
        }
    }
    hits
}
fn offsets(hits: &[Hit]) -> Vec<usize> {
    hits.iter().map(|a| a.0).collect()
}

#[test]
fn composition() {
    use manifold_pack_compose::euclidean_seq::{compute_euclidean, compute_euclidean_downbeat};
    let mut checked = 0;
    for n in 1..=32 {
        for k in 0..=n {
            for r in 0..n {
                let mut x = [false; 32];
                let mut y = [false; 32];
                compute_euclidean(n, k, (r + 1) % n, &mut x);
                compute_euclidean_downbeat(n, k, r, &mut y);
                assert_eq!(x, y);
                checked += 1;
            }
        }
    }
    println!("C1 orientation {checked} matching configurations");
    let mut free = prepare("e0").0;
    free.set_transport(manifold_core::TransportState::inactive());
    println!(
        "C1 inactive transport {:?}",
        offsets(&render(&mut free, 8, 128))
    );
    for tag in ["e0", "e1", "chord"] {
        let hits = render(&mut prepare(tag).0, 8, 128);
        println!(
            "C1 {tag} offsets & velocities {:?}",
            hits.iter().map(|h| (h.0, h.2)).collect::<Vec<_>>()
        );
    }
    for length in [2, 3, 4, 5, 6, 7, 8, 12, 16] {
        let hits = render(&mut prepare(&format!("t{length}")).0, 128, 256);
        let n = hits.iter().map(|h| h.1).collect::<BTreeSet<_>>().len();
        let v = hits.iter().map(|h| h.2).collect::<BTreeSet<_>>().len();
        println!(
            "C2 length {length} attacks {} distinct pitches {n}, velocities {v}",
            hits.len()
        );
    }
    let mut p = prepare("chance").0;
    let a = render(&mut p, 64, 128);
    let b = render(&mut prepare("chance").0, 64, 113);
    p.reset_processing();
    p.set_transport_sample(0);
    p.set_transport(manifold_core::TransportState {
        valid: true,
        playing: true,
        tempo_bpm: 120.,
        ..Default::default()
    });
    let c = render(&mut p, 64, 128);
    let same = offsets(&a)
        .into_iter()
        .filter(|t| offsets(&c).contains(t))
        .count();
    let ticks = |hits: &[Hit]| {
        hits.iter()
            .map(|h| (h.0 + TICK / 2) / TICK)
            .collect::<Vec<_>>()
    };
    let a2 = render(&mut prepare("chance").0, 64, 128);
    println!(
        "C3 independent same block exact {}, cross partition same ticks {}, reset same ticks {}",
        a == a2,
        ticks(&a) == ticks(&b),
        ticks(&a) == ticks(&c)
    );
    println!(
        "C3 chance: initial {}, independent {} same offsets {}, reset {} same offsets {}, shared {same}",
        a.len(),
        b.len(),
        offsets(&a) == offsets(&b),
        c.len(),
        offsets(&a) == offsets(&c)
    );
    for gravity in [0, 1] {
        let (mut p, id) = prepare(&format!("m{gravity}"));
        let mut matrix = [0f32; 64];
        for row in matrix.chunks_exact_mut(8) {
            row[4] = 1.;
        }
        assert!(p.plan_mut().apply_node_command(id, 1, &matrix));
        let a = render(&mut p, 16, 128);
        let special: Vec<_> = a
            .iter()
            .enumerate()
            .filter(|(_, h)| h.1 != 67)
            .map(|x| x.0)
            .collect();
        println!(
            "C4 gravity {gravity}: attacks {} departures from sole transition {special:?} offsets {:?}",
            a.len(),
            offsets(&a)
        );
    }
    for tag in ["clip", "shuffle"] {
        let (mut p, id) = prepare(tag);
        assert!(p.plan_mut().apply_node_command(
            id,
            1,
            &[
                0., 0.1, 60., 0., 1., 0.25, 0.1, 60., 80., 1., 0.5, 0.1, 60., 80., 1., 0.75, 0.1,
                60., 80., 1.
            ]
        ));
        let a = render(&mut p, 4, 128);
        println!(
            "C5 {tag}: offsets and velocities {:?}",
            a.iter().map(|h| (h.0, h.2)).collect::<Vec<_>>()
        );
    }
    for tag in ["step", "swing"] {
        let (mut p, id) = prepare(tag);
        let args: Vec<_> = (1..=4)
            .flat_map(|i| [60., 20. * i as f32, 0.5, 1., 1.])
            .collect();
        assert!(p.plan_mut().apply_node_command(id, 1, &args));
        let a = render(&mut p, 9, 128);
        println!(
            "C5 {tag}: offsets and velocities {:?}",
            a.iter().map(|h| (h.0, h.2)).collect::<Vec<_>>()
        );
    }

    use manifold_pack_daw::midi_clip::MidiClip;
    let map = TempoMap::constant(120., 4, 4).unwrap();
    let mut duplicates = vec![];
    let mut missed = vec![];
    for block in 1..=256 {
        let mut clip = MidiClip::new(48000.);
        assert!(clip.apply_command(1, &[0.25, 0.1, 60., 80., 1.]));
        let mut output = [(0, EventKind::Panic); 8];
        let mut hits = vec![];
        let begin = (TICK / block).saturating_sub(1) * block;
        for start in (begin..=TICK + 1).step_by(block) {
            clip.process_block_with_span(
                block,
                map.span_for_block(start as u64, block, 48000., None),
                None,
            );
            let n = clip.drain_midi_output_with_offsets(&mut output);
            for &(offset, ev) in &output[..n] {
                if matches!(ev, EventKind::NoteOn { .. }) {
                    hits.push(start + offset);
                }
            }
        }
        if hits.is_empty() {
            missed.push(block);
        }
        if hits.len() > 1 {
            duplicates.push(block);
        }
        if block == 128 {
            let ppq = map
                .span_for_block(5888, 128, 48000., None)
                .ppq_at_frame(112, 128);
            println!("C6 128 direct {hits:?}, PPQ at sample 6000 {ppq:.20}");
        }
    }
    println!(
        "C6 {} duplicates of 256 partitions {duplicates:?}, misses {missed:?}",
        duplicates.len()
    );
    let (mut p, id) = prepare("shuffle");
    assert!(p.plan_mut().apply_node_command(
        id,
        1,
        &[0.549, 0.02, 60., 20., 1., 0.551, 0.02, 60., 80., 1.]
    ));
    println!(
        "C7 near swing cutoff offsets and velocities {:?}",
        render(&mut p, 4, 128)
            .iter()
            .map(|a| (a.0, a.2))
            .collect::<Vec<_>>()
    );

    {
        use manifold_pack_compose::chord_engine::*;
        for (trigger, scale, voicing, lead) in [(71, 6., 0., 0.), (60, 1., 6., 1.)] {
            let mut ch = ChordEngine::new();
            assert!(ch.set_parameter(PARAM_SCALE, scale));
            assert!(ch.set_parameter(PARAM_VOICING, voicing));
            assert!(ch.set_parameter(PARAM_VOICE_LEAD, lead));
            ch.send_event(EventKind::NoteOn {
                channel: 0,
                note: trigger,
                velocity: 80,
            });
            let mut sink = [(0, EventKind::Panic); 8];
            let n = ch.drain_midi_output(&mut sink);
            println!(
                "C8 trigger {trigger}, distinct pitches {} of {n}, first {:?}",
                sink[..n]
                    .iter()
                    .filter_map(|i| if let EventKind::NoteOn { note, .. } = i.1 {
                        Some(note)
                    } else {
                        None
                    })
                    .collect::<BTreeSet<_>>()
                    .len(),
                sink[0]
            );
        }
    }
    {
        use manifold_pack_compose::step_sequencer::*;
        for swing in [0., 0.75] {
            let mut s = StepSequencer::new(48000.);
            assert!(s.set_parameter(PARAM_DIVISION, 3.));
            assert!(s.set_parameter(PARAM_SWING, swing));
            assert!(s.apply_command(1, &[60., 80., 0.95, 1., 1.]));
            let (mut edges, mut ons, mut prev) = (0, 0, 0.);
            for start in (0..16 * TICK).step_by(128) {
                let mut g = [0.; 128];
                s.process_block_with_span(
                    128,
                    map.span_for_block(start as u64, 128, 48000., None),
                    None,
                    Some(&mut g),
                );
                let mut sink = [(0, EventKind::Panic); 8];
                let n = s.drain_midi_output_with_offsets(&mut sink);
                ons += sink[..n]
                    .iter()
                    .filter(|i| matches!(i.1, EventKind::NoteOn { .. }))
                    .count();
                for v in g {
                    if v > 0.5 && prev <= 0.5 {
                        edges += 1;
                    }
                    prev = v;
                }
            }
            println!("C9 swing {swing}, gates {edges}, MIDI attacks {ons}");
        }
    }
    {
        use manifold_pack_daw::clip_player::*;
        for warm in [false, true] {
            let mut clip = ClipPlayer::new(48000.);
            assert!(clip.load_stereo_interleaved(&[0.25; 512], 48000.));
            assert!(clip.set_parameter(PARAM_PLAY, 0.));
            assert!(clip.set_parameter(PARAM_QUANTIZE, 2.));
            assert!(clip.set_parameter(PARAM_FADE_MS, 0.));
            let (mut a, mut b) = ([0.; 128], [0.; 128]);
            if warm {
                clip.process_planar_with_span(
                    None,
                    map.span_for_block(35872, 128, 48000., None),
                    [&mut a, &mut b],
                );
            }
            assert!(clip.set_parameter(PARAM_PLAY, 1.));
            let mut first = None;
            for start in (36000..=96128).step_by(128) {
                clip.process_planar_with_span(
                    None,
                    map.span_for_block(start, 128, 48000., None),
                    [&mut a, &mut b],
                );
                if let Some(i) = a.iter().position(|x| *x != 0.) {
                    first = Some(start + i as u64);
                    break;
                }
            }
            println!("C10 primed {warm}, request at 36000, first nonzero sample {first:?}");
        }
    }
    for count in [128, 129, 204, 205, 1024, 1025] {
        let (mut p, id) = prepare("clip");
        let mut rows: Vec<f32> = (0..count).flat_map(|_| [3., 0.1, 60., 80., 1.]).collect();
        rows[(count - 1) * 5] = 0.;
        let ok = p.apply_command(id, 1, &rows);
        let early = render(&mut p, 1, 128).len();
        println!("C11 native {count} accepted {ok}, final row attacks {early}");
    }
}
RS
cargo test --locked "$@" -p manifold-native --no-default-features --features pack-compose,pack-daw --test composition_probe -- --nocapture
