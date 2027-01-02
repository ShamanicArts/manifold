#!/bin/sh
# Run from a checkout root containing the pinned commit and packages/manifold/node_modules.
# See sync.md for interpretation. No live device, socket or package installation.
set -eu
revision=a1fb05911a9045396d9eed15ac13f086281a6d28
deps="$(cd packages/manifold/node_modules && pwd)"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
git archive "$revision" Cargo.toml Cargo.lock crates 'packages/manifold/*.js' packages/manifold/package.json web/src/audio/midi-timing.js web/package.json > "$tmp/source.tar"
cd "$tmp"
tar -xf source.tar
ln -s "$deps" packages/manifold/node_modules
mkdir -p crates/manifold-io/examples
node --input-type=module <<'JS'
import { LiveProjectRuntime } from './packages/manifold/live-project.js';
import assert from 'node:assert/strict';
const source = `
import { createDevice, audio, gain, linkClock, controlInput } from '@shamanicarts/manifold';
const dev=createDevice({id:'phase',name:'Phase'});
dev.input('audio',audio.stereo);
dev.output('audio',audio.stereo);
const grid=dev.add('grid',linkClock);
const level=dev.add('level',controlInput);
const a=dev.add('a',gain);
const b=dev.add('b',gain);
dev.chain(dev.inputs.audio,a,b,dev.outputs.audio);
dev.connect(grid.outputs.gate,a.inputs.level);
dev.connect(level.outputs.out,b.inputs.level);
dev.network({link:{enabled:false,tempo:120,quantum:3.5}});
export default dev;
`;
let nowMs=0;
Object.defineProperty(performance,'now',{value:()=>nowMs});
let attempts=[];
const host={ready:true,sendEvent(e){attempts.push([nowMs,e.note,e.value,e.offset]);return true;}};
const runtime=new LiveProjectRuntime(host,source);
const snapshot=(r,t,updates={})=>{
  nowMs=t;
  const state={tempo:120,playing:true,beat:t/500+Math.max(t-400,0)/20000,phase:t/500+Math.max(t-400,0)/20000,quantum:3.5,clockMicros:t*1000,tempoSync:false,startStopSync:false,...updates};
  return r.request({operation:'network.receive',event:{type:'link',state}});
};
for(let t=0;t<=550;t+=50) await snapshot(runtime,t,t>=400?{tempo:123}:{});
console.log('S1 [ms,index,value,offset]',JSON.stringify(attempts));
assert.deepEqual(attempts.map(a=>a[0]),[0,0,0,0,250,400,500]);
const path=runtime.project.instances.find(n=>n.path.endsWith('/processors/level')).path;
attempts=[];
const osc=await runtime.request({operation:'network.receive',event:{type:'osc',path,args:[0.25,0.75]}});
console.log('S1 OSC',osc.networkRouted,JSON.stringify(attempts));
attempts=[];
const rejects=new LiveProjectRuntime({...host,sendEvent(e){attempts.push(e.note);return false;}},source);
const failed=await snapshot(rejects,0);
const retry=await snapshot(rejects,50);
const later=await snapshot(rejects,250);
console.log('S1 host returns false, routed',failed.networkRouted??0,retry.networkRouted??0,later.networkRouted??0,'attempts',JSON.stringify(attempts));
for (const base of [0,1024,65536,1048576]) {
  attempts=[];
  const r=new LiveProjectRuntime(host,source);
  await snapshot(r,0,{beat:base+0.011,clockMicros:8123456789,phase:0.011,quantum:4});
  const beat=attempts.find(a=>a[1]===1)[2];
  console.log('S1 projected single-event precision at',base,'beats:',((beat-base-0.011)*24000).toFixed(3),'samples');
}
import {midiFrame} from './web/src/audio/midi-timing.js';
for (const [lag,lead] of [[0,0],[3,1],[8,4],[15,8],[1001,0]]) {
  const ctx={sampleRate:48000,currentTime:10+(lag+lead)/1000,
    getOutputTimestamp:()=>({performanceTime:10000,contextTime:10})};
  const frame=midiFrame(ctx,10000,10000+lag);
  console.log('S8 lag/lead ms',lag,lead,'samples relative to event timestamp',frame-480000);
}
JS
cat >crates/manifold-io/examples/atlas_sync.rs <<'RS'
use manifold_core::{
    TransportState,
    control_math::Clock,
    events::{EventKind, TimedEvent},
    graph::{Connection, GraphDescription, NodeKind, NodeSpec},
    remote_control::*,
};
use manifold_io::midi::{MidiBlockAligner, MidiInputQueue, RawMidiPacket};
fn graph(n: usize, split: bool, map: bool) {
    let nodes = vec![
        NodeSpec { id: 3, kind: NodeKind::Output },
        NodeSpec { id: 4, kind: NodeKind::LinkClock { params: [4.] } },
        NodeSpec { id: 10, kind: NodeKind::Constant { value: 1. } },
        NodeSpec { id: 20, kind: NodeKind::ModulatedGain { base: 0., depth: 1. } },
    ];
    let connect = |from, source: &str, to, target: &str| {
        let a = &nodes.iter().find(|node| node.id == from).unwrap().kind;
        let b = &nodes.iter().find(|node| node.id == to).unwrap().kind;
        let output_port = (0..a.output_port_count())
            .find(|p| a.output_port_label(*p).as_deref() == Some(source))
            .unwrap();
        let input_port = (0..b.input_port_count())
            .find(|p| b.input_port_name(*p).as_deref() == Some(target))
            .unwrap();
        Connection { from, output_port, to, input_port }
    };
    let connections = vec![
        connect(4, "beat", 20, "cv"),
        connect(10, "out", 20, "audio"),
        connect(20, "out", 3, "in"),
    ];
    let graph = GraphDescription { nodes, connections };
    let mut plan = graph.compile(48000., n).unwrap();
    if map {
        plan.set_tempo_map(Some(manifold_core::TempoMap::constant(120., 4, 4).unwrap()));
    }
    let mut starts = vec![];
    let event = [TimedEvent {
        offset: n / 2,
        node: 4,
        kind: EventKind::Control {
            index: LINK_PLAYING,
            value: 1.,
        },
    }];
    let silence = vec![0.; n];
    let (mut l, mut r) = (silence.clone(), silence.clone());
    for i in (0..BEAT * 8 + 10).step_by(n) {
        plan.set_transport(tr(i, 4, true));
        plan.process_with_events(
            [&silence, &silence],
            [&mut l, &mut r],
            if split { &event } else { &[] },
        )
        .unwrap();
        for (j, x) in l.iter().enumerate() {
            if *x > 0.5 {
                starts.push(i + j + 1);
            }
        }
    }
    println!("S7 compiled block {n} split {split} map {map} end ticks {starts:?}");
}
const BEAT: usize = 24000;
fn tr(n: usize, d: u16, play: bool) -> TransportState {
    let meter = if d == 8 { 7 } else { 4 };
    let beat = n as f64 / BEAT as f64;
    let q = 4. * meter as f64 / d as f64;
    TransportState {
        valid: true,
        playing: play,
        tempo_bpm: 120.,
        ppq_position: beat,
        bar_start_ppq: (beat / q).floor() * q,
        time_sig_num: meter,
        time_sig_den: d,
    }
}
fn set(clock: &mut LinkClock, index: u8, value: f32) {
    clock.event(EventKind::Control { index, value });
}
fn grids() {
    for block in [1, 32, 64, 113, 127, 128, 256, 512] {
        let mut c = LinkClock::new(48000., [4.]);
        let mut local = Clock::new(48000., 120., 2);
        assert!(local.set_parameter(5, 1.));
        let (mut ticks, mut cycles, mut bars) = (vec![], vec![], vec![]);
        for i in 0..BEAT * 8 + 10 {
            if i % block == 0 {
                c.apply_host_transport(tr(i, 4, true));
                local.apply_host_transport(tr(i, 4, true));
            }
            let f = c.process_sample();
            if f.beat > 0. {
                ticks.push(i + 1);
            }
            if f.bar > 0. {
                bars.push(i + 1);
            }
            if local.process_sample(0., 0.).tick > 0. {
                cycles.push(i);
            }
        }
        println!(
            "S2 block {block}: Link end ticks {ticks:?}, bars {bars:?}, clock start ticks {cycles:?}"
        );
    }
    for q in [0.25f32, 3.5, 4., 32., 64.] {
        let mut c = LinkClock::new(48000., [4.]);
        set(&mut c, LINK_QUANTUM, q);
        println!("S3 quantum {q} stored {:?}", c.target_parameter(0));
    }
    let mut c = LinkClock::new(48000., [4.]);
    c.apply_host_transport(tr(0, 8, true));
    let bars: Vec<_> = (1..=BEAT * 8)
        .filter(|_| c.process_sample().bar > 0.)
        .collect();
    println!(
        "S3 host 7/8, expected 84000 and 168000, observed {bars:?} stored {:?}",
        c.target_parameter(0)
    );
    let mut c = LinkClock::new(48000., [4.]);
    set(&mut c, LINK_TEMPO, 123.);
    set(&mut c, LINK_BEAT, 0.);
    set(&mut c, LINK_PLAYING, 0.);
    let beats = (0..BEAT * 8)
        .filter(|_| c.process_sample().beat > 0.)
        .count();
    println!(
        "S3 playing false at 123 BPM, 4 s: beats {beats} playing {}",
        c.last().playing
    );
    c.reset();
    c.apply_host_transport(tr(0, 4, true));
    println!(
        "S3 after reset and host 120 BPM playing: {:?}",
        c.process_sample()
    );
}
fn jitter(label: &str, ppm: f64, delay: fn(usize) -> usize, project: bool) {
    let mut c = LinkClock::new(48000., [4.]);
    if label == "rate-fit" {
        set(&mut c, LINK_TEMPO, (120. * (1. + ppm * 1e-6)) as f32);
    }
    let mut k = 0;
    let mut ready = 0;
    let (mut count, mut sum, mut sq, mut peak, mut observations) = (0, 0.0, 0.0, 0f64, 0usize);
    let mut ticks = Vec::new();
    let rate = (1. + ppm * 1e-6) / BEAT as f64;
    for i in 0..48000 * 60 {
        let at = k * 2400;
        if i == at + delay(k) {
            if i >= ready {
                set(
                    &mut c,
                    LINK_BEAT,
                    ((if project { i } else { at }) as f64 * rate) as f32,
                );
                ready = i + 12000;
                count += 1;
            }
            k += 1;
        }
        let f = c.process_sample();
        if f.beat > 0. && i > BEAT * 2 && i < BEAT * 119 - BEAT / 2 {
            ticks.push(i + 1);
        }
        if i >= 48000 && i % 480 == 0 {
            let truth = (i + 1) as f64 * rate;
            let err = ((4. * f.phase as f64 - truth + 2.).rem_euclid(4.) - 2.) / rate;
            sum += err;
            sq += err * err;
            peak = peak.max(err.abs());
            observations += 1;
        }
    }
    let n = observations as f64;
    let spacings = ticks.windows(2).map(|ab| ab[1] - ab[0]).collect::<Vec<_>>();
    println!(
        "S4 {label} projected={project} ppm={ppm} anchors={count} mean={:.2} RMS={:.2} peak={peak:.2} samples, adjacent interval min/max {:?}/{:?}",
        sum / n,
        (sq / n).sqrt(),
        spacings.iter().min(),
        spacings.iter().max()
    );
}
fn crossings() {
    for (at, value) in [(0, 0.), (23990, 1.02), (24010, 0.98)] {
        let mut c = LinkClock::new(48000., [4.]);
        set(&mut c, LINK_BEAT, 0.);
        let mut ticks = vec![];
        for i in 0..30000 {
            if at == i {
                set(&mut c, LINK_BEAT, value);
            }
            if c.process_sample().beat > 0. {
                ticks.push(i + 1);
            }
        }
        println!("S5 update at {at} to {value}, end ticks {ticks:?}");
    }
}
fn hardware() {
    let (mut tx, mut rx) = MidiInputQueue::new(64);
    let mut align = MidiBlockAligner::new(48000, 55);
    let mut buf = [TimedEvent {
        node: 0,
        offset: 0,
        kind: EventKind::Panic,
    }; 64];
    let mut frames = vec![];
    for e in [&[0xF2, 4, 0][..], &[0xFA][..]] {
        tx.try_push(RawMidiPacket::from_bytes(0, e)).unwrap();
    }
    for j in 0u64..24 {
        tx.try_push(RawMidiPacket::from_bytes(j * 1000000000 / 48, &[0xf8]))
            .unwrap();
    }
    for e in [&[0xFC][..], &[0xFB][..], &[0x90, 60, 80][..]] {
        tx.try_push(RawMidiPacket::from_bytes(500000000, e))
            .unwrap();
    }
    for i in (0..25000u64).step_by(128) {
        let n = align.drain_into_block(&mut rx, i * 1000000000 / 48000, 128, &mut buf);
        for x in &buf[..n] {
            frames.push((i + x.offset as u64, x.kind));
        }
    }
    println!(
        "S6 quarter with SPP, start, 24 pulses, stop, continue and note: {frames:?}, queue empty={}",
        rx.try_peek().is_none()
    );
    for first in [1u64, 5, 6] {
        let (mut tx, mut rx) = MidiInputQueue::new(8);
        tx.try_push(RawMidiPacket::from_bytes(first * 1000000000, &[0xf8]))
            .unwrap();
        tx.try_push(RawMidiPacket::from_bytes(1000000, &[0x90, 60, 80]))
            .unwrap();
        let n = align.drain_into_block(&mut rx, 0, 128, &mut buf);
        let m = align.drain_into_block(&mut rx, first * 1000000000, 128, &mut buf[n..]);
        let onsets = buf[..n + m].iter().map(|e| e.offset).collect::<Vec<_>>();
        println!(
            "S6 synthetic out-of-order head +{first}s clock, note +1ms, initial/later counts {n}/{m} offsets {onsets:?}"
        );
    }
}
fn main() {
    grids();
    for block in [32, 113, 128, 256] {
        for split in [false, true] {
            for map in [false, true] {
                graph(block, split, map);
            }
        }
    }
    for project in [false, true] {
        jitter("ideal", 0., |_| 0, project);
        jitter("fixed-5ms", 0., |_| 240, project);
        jitter(
            "alternating-5-17ms",
            0.,
            |k| if k % 2 == 0 { 240 } else { 816 },
            project,
        );
        jitter(
            "step-5-25ms",
            0.,
            |k| if k < 600 { 240 } else { 1200 },
            project,
        );
        jitter("skew", 100., |_| 0, project);
        jitter("rate-fit", 100., |_| 0, project);
    }
    crossings();
    hardware();
}
RS
export CARGO_TARGET_DIR="$tmp/target"
cargo run --quiet --offline --locked -p manifold-io --example atlas_sync --release
