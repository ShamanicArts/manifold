#!/bin/sh
# Run from the root of Manifold v0.2.50. Leaves the checkout untouched.
set -eu
revision=a4fb43f8a12717906d6989b78d689845373996e7
if [ "$(git rev-parse HEAD)" != "$revision" ]; then
  echo "Reading the pinned $revision from local Git history." >&2
fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
for module in manifold-node/src/events manifold-node/src/tempo_map \
  manifold-core/src/voice_allocator manifold-pack-compose/src/microtonal_mapper \
  manifold-pack-compose/src/scales manifold-pack-compose/src/markov_melody \
  manifold-pack-looper/src/loop_capture manifold-pack-looper/src/loop_layer \
  manifold-native/src/automation_write manifold-native/src/automation_thin \
  manifold-pack-daw/src/automation_lane manifold-pack-compose/src/step_sequencer \
  manifold-pack-compose/src/chord_engine manifold-pack-daw/src/midi_clip
do
  git show "$revision:crates/$module.rs" > "$tmp/${module##*/}.rs"
done
git show "$revision:crates/manifold-node/src/lib.rs" > "$tmp/node.rs"
sed -n '137,230p' "$tmp/node.rs" > "$tmp/transport.rs"
cat > "$tmp/main.rs" <<'RUST'
#![allow(dead_code)]
extern crate self as manifold_node;
mod automation_lane;
mod automation_write;
mod automation_thin;
mod step_sequencer;
mod events;
mod chord_engine;
mod loop_capture;
mod loop_layer;
mod markov_melody;
mod microtonal_mapper;
mod midi_clip;
mod scales;
mod tempo_map;
mod voice_allocator;
pub use events::EventKind;
pub use tempo_map::*;
include!("transport.rs");

fn main() {
    use EventKind::*;
    let mut voices = voice_allocator::VoiceAllocator::new(2);
    for note_id in [101, 102] {
        voices.event(NoteOnId { channel: 1, note: 60, note_id, velocity: 0.5 });
    }
    voices.event(NoteOffId { channel: 1, note: 60, note_id: 101 });
    println!("Remaining gates = {:?}", [voices.outputs(0)[0], voices.outputs(1)[0]]);

    let mut out = [(0, Panic); 128];
    let mut chords = chord_engine::ChordEngine::new();
    let mut last_on = 0;
    for key in 40..=56 {
        chords.send_event(NoteOn { channel: 1, note: key, velocity: 100 });
        last_on = chords.drain_midi_output(&mut out);
    }
    chords.send_event(NoteOff { channel: 1, note: 56 });
    let last_off = chords.drain_midi_output(&mut out);
    println!("Trigger 17, generated on/off counts = {last_on}/{last_off}");

    let mut mapper = microtonal_mapper::MicrotonalMapper::new();
    assert!(mapper.set_parameter(microtonal_mapper::PARAM_TUNING, 4.0));
    for velocity in [100, 0] {
        mapper.send_event(NoteOn { channel: 0, note: 81, velocity });
    }
    let n = mapper.drain_midi_output(&mut out);
    println!("24-EDO = {:?}", &out[..n]);

    let mut clip = midi_clip::MidiClip::new(48000.0);
    let map = TempoMap::constant(120.0, 4, 4).unwrap();
    assert!(clip.apply_command(midi_clip::CMD_SET_NOTES, &[1.0, 0.25, 60.0, 80.0, 1.0]));
    for start in [0, 48000] {
        clip.process_block_with_span(32, map.span_for_block(start, 32, 48000.0, None), None);
        let n = clip.drain_midi_output_with_offsets(&mut out);
        println!("Clip at {start} = {:?}", &out[..n]);
    }

    for ratchet in [1.0, 4.0] {
        let mut steps = step_sequencer::StepSequencer::new(48000.0);
        assert!(steps.set_parameter(step_sequencer::PARAM_DIVISION, 0.0));
        assert!(steps.apply_command(step_sequencer::CMD_SET_STEPS, &[60.0, 80.0, 0.5, 1.0, ratchet]));
        let mut onsets = Vec::new();
        for start in (0..24000).step_by(32) {
            let span = map.span_for_block(start, 32, 48000.0, None);
            steps.process_block_with_span(32, span, None, None);
            let n = steps.drain_midi_output_with_offsets(&mut out);
            for &(offset, event) in &out[..n] {
                if matches!(event, NoteOn { .. }) {
                    onsets.push(start + offset as u64);
                }
            }
        }
        println!("Ratchet {ratchet} onset offsets = {onsets:?}");
    }

    let mut lane = automation_lane::AutomationLane::new(48000.0);
    assert!(lane.set_parameter(automation_lane::PARAM_SMOOTH_MS, 0.0));
    assert!(lane.apply_command(automation_lane::CMD_SET_POINTS,
        &[0.0, 0.0, 3.0, 1.0, 1.0, 3.0, 2.0, 0.0, 3.0]));
    let mut control = [0.0; 3];
    for start in [23999, 47999] {
        lane.process_control_with_span(map.span_for_block(start, 3, 48000.0, None), &mut control);
        println!("Step automation at {start} = {control:?}");
    }

    use automation_thin::{AutomationCurveKind::*, AutomationPoint as Pt};
    let old = vec![Pt::new(0.0, 0.0, SCurve), Pt::new(4.0, 1.0, Linear)];
    let pass = [Pt::new(2.0, 0.3, Linear), Pt::new(3.0, 0.7, Linear)];
    let merged = automation_thin::merge_pass_into_lane(&old, &pass);
    for (label, points) in [("original", old), ("punched", merged)] {
        let args = automation_thin::encode_automation_lane_command(&points, 256);
        assert!(lane.apply_command(automation_lane::CMD_SET_POINTS, &args));
        lane.process_control_with_span(map.span_for_block(24000, 3, 48000.0, None), &mut control);
        println!("Lane at PPQ 1 ({label}) = {}", control[0]);
    }

    let mut burst = midi_clip::MidiClip::new(48000.0);
    let data: Vec<f32> = (0..49).flat_map(|k| [0.0, 0.5, k as f32, 80.0, 1.0]).collect();
    assert!(burst.apply_command(midi_clip::CMD_SET_NOTES, &data));
    let mut held = std::collections::BTreeSet::new();
    for start in (0..12160).step_by(32) {
        burst.process_block_with_span(32, map.span_for_block(start, 32, 48000.0, None), None);
        let n = burst.drain_midi_output_with_offsets(&mut out);
        for &(_, event) in &out[..n] {
            match event {
                NoteOn { note, .. } => { held.insert(note); },
                NoteOff { note, .. } => { held.remove(&note); },
                Panic | AllNotesOff => held.clear(),
                _ => {}
            }
        }
    }
    println!("Unmatched downstream keys after 49-note burst = {held:?}");

    let mut markov = markov_melody::MarkovMelody::new(48000.0);
    assert!(markov.set_parameter(markov_melody::PARAM_REST_PROB, 0.0));
    let stopped = TransportState { valid: true, playing: false, ..Default::default() };
    markov.process_block(32, stopped, None, None);
    let n = markov.drain_midi_output(&mut out);
    println!("Stopped transport = {:?}", &out[..n]);

    let step = TempoMap::new(
        vec![
            TempoPoint { ppq: 0.0, bpm: 60.0, curve: TempoCurve::Step },
            TempoPoint { ppq: 1.0, bpm: 180.0, curve: TempoCurve::Step },
        ],
        vec![MeterPoint { ppq: 0.0, numerator: 4, denominator: 4 }],
    ).unwrap();
    for frames in [32, 128, 512] {
        let start = 48000 - frames as u64 / 2;
        let span = step.span_for_block(start, frames, 48000.0, None);
        let estimate = span.ppq_at_frame(frames / 2, frames);
        let exact = step.sample_to_ppq(48000, 48000.0);
        let crossing = (0..frames).find(|&i| span.ppq_at_frame(i, frames) >= exact).unwrap();
        println!("{frames} frames, midpoint PPQ {estimate:.9} vs {exact}, first crossing {crossing} vs {}", frames / 2);
    }

    let mut layer = loop_layer::LoopLayerNode::new(48000.0, 2.0).unwrap();
    assert_eq!(layer.capacity(), 96000);
    for _ in 0..layer.capacity() {
        layer.process_sample([0.25; 2], 0.0, 0.0, 0.0, 0.0);
    }
    layer.begin_block();
    for i in 0..32 {
        layer.process_sample([0.75; 2], if i == 0 { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0);
    }
    for _ in 0..24 {
        layer.begin_block();
        for _ in 0..32 {
            layer.process_sample([0.75; 2], 0.0, 0.0, 0.0, 0.0);
        }
    }
    let mut first = [0.0; 66];
    assert_eq!(layer.copy_interleaved(0, &mut first), 33);
    println!("Committed left 0/31/32 = {:?}", [first[0], first[62], first[64]]);
}
RUST
rustc --edition=2024 "$tmp/main.rs" -o "$tmp/probe"
"$tmp/probe"
