// Seeded Turing-style generative MIDI sequencer fixture (`#67`, follow-on to `#65`).
// Built on `manifold/turing-machine` -> `midi-merge` -> `midi-output` + preview voice.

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
  turingMachine,
} from '../../packages/manifold/creative.js';
import { createDevicePackage } from '../../packages/manifold/package.js';

export function createTuringMotifMidi() {
  const dev = createDevice({
    id: 'turing-motif-midi',
    name: 'Turing Motif MIDI Generator',
  });
  dev.input('midi', midi.events);
  dev.output('midi', midi.events);
  dev.output('audio', audio.stereo);

  const tm = dev.add('tm', turingMachine, {
    play: 1,
    lock: 0.5, // 50% lock = deterministic seeded bit evolution
    length: 8,
    root: 0, // C
    scale: 5, // Pentatonic Minor
    baseOctave: 3,
    rangeOct: 2,
    division: 3, // 16th notes
    tempo: 120.0,
    gate: 0.55,
  });

  const merge = dev.add('merge', midiMerge);
  dev.connect(tm.outputs.midi, merge.inputs['in-1']);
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

  dev.expose('Turing Motif', {
    play: [tm.parameters.play, { label: 'Play' }],
    lock: [tm.parameters.lock, { label: 'Lock', min: 0.0, max: 1.0 }],
    length: [tm.parameters.length, { label: 'Loop Length', min: 2, max: 16 }],
    root: [tm.parameters.root, { label: 'Root', min: 0, max: 11 }],
    scale: [tm.parameters.scale, { label: 'Scale', min: 0, max: 7 }],
    baseOctave: [tm.parameters.baseOctave, { label: 'Base Octave', min: 2, max: 6 }],
    rangeOct: [tm.parameters.rangeOct, { label: 'Octave Range', min: 1, max: 3, unit: 'oct' }],
    division: [tm.parameters.division, { label: 'Division' }],
    tempo: [tm.parameters.tempo, { label: 'Tempo', min: 40, max: 240, unit: 'BPM' }],
    gate: [tm.parameters.gate, { label: 'Gate', min: 0.1, max: 0.95 }],
    outputLevel: [outGain.parameters.level, { label: 'Preview Level', min: 0, max: 1.5 }],
  });

  dev.preset('Evolving Pentatonic', {
    play: 1,
    lock: 0.5,
    length: 8,
    root: 0,
    scale: 5,
    baseOctave: 3,
    rangeOct: 2,
    division: 3,
    tempo: 120.0,
    gate: 0.55,
    outputLevel: 0.65,
  });
  dev.preset('Locked 8-Step Loop', {
    play: 1,
    lock: 1.0,
    length: 8,
    root: 0,
    scale: 5,
    baseOctave: 3,
    rangeOct: 2,
    division: 3,
    tempo: 120.0,
    gate: 0.55,
    outputLevel: 0.65,
  });

  return dev;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const pkg = await createDevicePackage(createTuringMotifMidi(), {
    packageId: 'arts.shamanic.manifold.turing-motif-midi',
    packageVersion: '1.0.0',
  });
  const text = `${JSON.stringify(pkg, null, 2)}\n`;
  const out = resolve('crates/manifold-project-js/tests/fixtures/turing-motif-midi.manifold.json');
  writeFileSync(out, text, 'utf8');
  console.log(
    'turing-motif-midi.manifold.json sha256=',
    createHash('sha256').update(text).digest('hex'),
  );

  // Versioned negative refusal fixture: out-of-range lock = 5.0 (max is 1.0).
  const bad = structuredClone(pkg);
  bad.packageId = 'arts.shamanic.manifold.turing-motif-invalid-refusal';
  const tmNode = bad.state.signal.nodes.find((n) => n.type === 'turing-machine');
  const lockParam = bad.state.signal.initialParameters.find(
    (p) => p.nodeId === tmNode.id && p.id === 1,
  );
  lockParam.value = 5.0;
  const badText = `${JSON.stringify(bad, null, 2)}\n`;
  const badOut = resolve(
    'crates/manifold-project-js/tests/fixtures/turing-motif-invalid-refusal.manifold.json',
  );
  writeFileSync(badOut, badText, 'utf8');
  console.log(
    'turing-motif-invalid-refusal.manifold.json sha256=',
    createHash('sha256').update(badText).digest('hex'),
  );
}

export default createTuringMotifMidi();
