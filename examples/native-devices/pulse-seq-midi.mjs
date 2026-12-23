// Deterministic generative MIDI device fixture (`#65`) built on Manifold's
// `manifold/step-sequencer` + `midi-merge` -> `midi-output` + preview voice.
// Produces host-capturable MIDI via `NativeProcessor::midi_output_events()`.

import { createHash } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

import {
  audio,
  bowedString,
  createDevice,
  gain,
  midi,
  midiMerge,
  stepSequencer,
} from '../../packages/manifold/creative.js';
import { createDevicePackage } from '../../packages/manifold/package.js';

export function createPulseSeqMidi() {
  const dev = createDevice({
    id: 'pulse-seq-midi',
    name: 'Pulse Step MIDI Generator',
  });
  dev.input('midi', midi.events);
  dev.output('midi', midi.events);
  dev.output('audio', audio.stereo);

  const seq = dev.add('seq', stepSequencer, {
    play: 1,
    length: 8,
    direction: 0,
    division: 3,
    tempo: 120,
    swing: 0,
    transpose: 0,
    preset: 1,
  });

  const merge = dev.add('merge', midiMerge);
  dev.connect(seq.outputs.midi, merge.inputs['in-1']);
  dev.connect(dev.inputs.midi, merge.inputs['in-2']);
  dev.connect(merge.outputs.out, dev.outputs.midi);

  // Lightweight preview voice driven by the same merged MIDI stream so the
  // device has a valid stereo audio bus and responds to Panic/AllNotesOff too.
  const preview = dev.add('preview', bowedString, {
    freqHz: 220,
    bowForce: 2.5,
    bowVelocity: 0.45,
    bowPosition: 0.2,
    brightness: 0.65,
    bodyResonance: 0.35,
    vibratoRate: 4.5,
    vibratoDepth: 0.08,
    level: 0.5,
  });
  const outGain = dev.add('outGain', gain, { level: 0.65 });
  dev.connect(merge.outputs.out, preview.inputs.midi);
  dev.chain(preview, outGain, dev.outputs.audio);

  dev.expose('Step Sequencer', {
    play: [seq.parameters.play, { label: 'Play' }],
    length: [seq.parameters.length, { label: 'Steps', min: 1, max: 16 }],
    direction: [seq.parameters.direction, { label: 'Direction' }],
    division: [seq.parameters.division, { label: 'Division' }],
    tempo: [seq.parameters.tempo, { label: 'Tempo', min: 40, max: 240, unit: 'BPM' }],
    swing: [seq.parameters.swing, { label: 'Swing', min: 0, max: 0.75 }],
    transpose: [seq.parameters.transpose, { label: 'Transpose', min: -24, max: 24, unit: 'st' }],
    preset: [seq.parameters.preset, { label: 'Pattern' }],
    outputLevel: [outGain.parameters.level, { label: 'Preview Level', min: 0, max: 1.5 }],
  });

  dev.preset('Eight-Step Minor', {
    play: 1,
    length: 8,
    direction: 0,
    division: 3,
    tempo: 120,
    swing: 0,
    transpose: 0,
    preset: 1,
    outputLevel: 0.65,
  });
  dev.preset('Pendulum Fifths', {
    play: 1,
    length: 6,
    direction: 2,
    division: 2,
    tempo: 132,
    swing: 0.15,
    transpose: 7,
    preset: 2,
    outputLevel: 0.65,
  });

  return dev;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const pkg = await createDevicePackage(createPulseSeqMidi(), {
    packageId: 'arts.shamanic.manifold.pulse-seq-midi',
    packageVersion: '1.0.0',
  });
  const text = `${JSON.stringify(pkg, null, 2)}\n`;
  const out = resolve('crates/manifold-project-js/tests/fixtures/pulse-seq-midi.manifold.json');
  writeFileSync(out, text, 'utf8');
  const sha = createHash('sha256').update(text).digest('hex');
  console.log('pulse-seq-midi.manifold.json sha256=', sha);

  // Versioned negative refusal fixture: out-of-range tempo (999 BPM > 240 max).
  const bad = structuredClone(pkg);
  bad.packageId = 'arts.shamanic.manifold.pulse-seq-midi-invalid-refusal';
  const seqNode = bad.state.signal.nodes.find((n) => n.type === 'step-sequencer');
  const tempoParam = bad.state.signal.initialParameters.find(
    (p) => p.nodeId === seqNode.id && p.id === 4,
  );
  tempoParam.value = 999.0;
  const badText = `${JSON.stringify(bad, null, 2)}\n`;
  const badOut = resolve(
    'crates/manifold-project-js/tests/fixtures/pulse-seq-midi-invalid-refusal.manifold.json',
  );
  writeFileSync(badOut, badText, 'utf8');
  const badSha = createHash('sha256').update(badText).digest('hex');
  console.log('pulse-seq-midi-invalid-refusal.manifold.json sha256=', badSha);
}

export default createPulseSeqMidi();
