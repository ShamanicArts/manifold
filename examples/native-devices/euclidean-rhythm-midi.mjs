// Deterministic Euclidean MIDI sequencer fixture (`#66`, follow-on to `#65`).
// Built on `manifold/euclidean-seq` -> `midi-merge` -> `midi-output` + preview voice.

import { createHash } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';

import {
  audio,
  bowedString,
  createDevice,
  euclideanSeq,
  gain,
  midi,
  midiMerge,
} from '../../packages/manifold/creative.js';
import { createDevicePackage } from '../../packages/manifold/package.js';

export function createEuclideanRhythmMidi() {
  const dev = createDevice({
    id: 'euclidean-rhythm-midi',
    name: 'Euclidean Rhythm MIDI Generator',
  });
  dev.input('midi', midi.events);
  dev.output('midi', midi.events);
  dev.output('audio', audio.stereo);

  const euc = dev.add('euc', euclideanSeq, {
    play: 1,
    steps: 16,
    pulses: 5,
    rotation: 0,
    note: 60,
    velocity: 108,
    accent: 0.25,
    gate: 0.45,
    probability: 1.0,
    swing: 0.0,
    division: 3, // 16th notes
    tempo: 120.0,
  });

  const merge = dev.add('merge', midiMerge);
  dev.connect(euc.outputs.midi, merge.inputs['in-1']);
  dev.connect(dev.inputs.midi, merge.inputs['in-2']);
  dev.connect(merge.outputs.out, dev.outputs.midi);

  const preview = dev.add('preview', bowedString, {
    freqHz: 261.63,
    bowForce: 2.4,
    bowVelocity: 0.45,
    bowPosition: 0.2,
    brightness: 0.65,
    bodyResonance: 0.35,
    vibratoRate: 4.0,
    vibratoDepth: 0.05,
    level: 0.45,
  });
  const outGain = dev.add('outGain', gain, { level: 0.65 });
  dev.connect(merge.outputs.out, preview.inputs.midi);
  dev.chain(preview, outGain, dev.outputs.audio);

  dev.expose('Euclidean Rhythm', {
    play: [euc.parameters.play, { label: 'Play' }],
    steps: [euc.parameters.steps, { label: 'Steps', min: 1, max: 32 }],
    pulses: [euc.parameters.pulses, { label: 'Pulses', min: 0, max: 32 }],
    rotation: [euc.parameters.rotation, { label: 'Rotation', min: 0, max: 31 }],
    note: [euc.parameters.note, { label: 'MIDI Note', min: 0, max: 127 }],
    velocity: [euc.parameters.velocity, { label: 'Velocity', min: 1, max: 127 }],
    accent: [euc.parameters.accent, { label: 'Downbeat Accent', min: 0, max: 1 }],
    gate: [euc.parameters.gate, { label: 'Gate', min: 0.05, max: 0.95 }],
    probability: [euc.parameters.probability, { label: 'Probability', min: 0, max: 1 }],
    division: [euc.parameters.division, { label: 'Division' }],
    tempo: [euc.parameters.tempo, { label: 'Tempo', min: 40, max: 240, unit: 'BPM' }],
    outputLevel: [outGain.parameters.level, { label: 'Preview Level', min: 0, max: 1.5 }],
  });

  dev.preset('Bossa E(5,16)', {
    play: 1,
    steps: 16,
    pulses: 5,
    rotation: 0,
    note: 60,
    velocity: 108,
    accent: 0.25,
    gate: 0.45,
    probability: 1.0,
    division: 3,
    tempo: 120.0,
    outputLevel: 0.65,
  });
  dev.preset('Tresillo E(3,8)', {
    play: 1,
    steps: 8,
    pulses: 3,
    rotation: 0,
    note: 64,
    velocity: 104,
    accent: 0.2,
    gate: 0.45,
    probability: 1.0,
    division: 3,
    tempo: 120.0,
    outputLevel: 0.65,
  });

  return dev;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const pkg = await createDevicePackage(createEuclideanRhythmMidi(), {
    packageId: 'arts.shamanic.manifold.euclidean-rhythm-midi',
    packageVersion: '1.0.0',
  });
  const text = `${JSON.stringify(pkg, null, 2)}\n`;
  const out = resolve(
    'crates/manifold-project-js/tests/fixtures/euclidean-rhythm-midi.manifold.json',
  );
  writeFileSync(out, text, 'utf8');
  console.log(
    'euclidean-rhythm-midi.manifold.json sha256=',
    createHash('sha256').update(text).digest('hex'),
  );

  // Versioned negative refusal fixture: out-of-range steps = 99 (max is 32).
  const bad = structuredClone(pkg);
  bad.packageId = 'arts.shamanic.manifold.euclidean-rhythm-invalid-refusal';
  const eucNode = bad.state.signal.nodes.find((n) => n.type === 'euclidean-seq');
  const stepsParam = bad.state.signal.initialParameters.find(
    (p) => p.nodeId === eucNode.id && p.id === 1,
  );
  stepsParam.value = 99.0;
  const badText = `${JSON.stringify(bad, null, 2)}\n`;
  const badOut = resolve(
    'crates/manifold-project-js/tests/fixtures/euclidean-rhythm-invalid-refusal.manifold.json',
  );
  writeFileSync(badOut, badText, 'utf8');
  console.log(
    'euclidean-rhythm-invalid-refusal.manifold.json sha256=',
    createHash('sha256').update(badText).digest('hex'),
  );
}

export default createEuclideanRhythmMidi();
