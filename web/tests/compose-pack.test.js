import { createGraphWorkspace, GraphWorkspace } from 'manifold/graph';
import assert from 'node:assert/strict';
import test from 'node:test';
import {
  chordEngine,
  createInstrument,
  euclideanSeq,
  markovMelody,
  membraneDrum,
  microtonalMapper,
  oscillator,
  stepSequencer,
  turingMachine,
  voiceSynth,
} from '@shamanicarts/manifold';
import { renderDevice } from '@shamanicarts/manifold/headless';
import { resolveRequiredPackIds } from '../../packages/manifold/pack-manifest.js';

function rms(buf, start = 0, end = buf.length) {
  let sum = 0;
  for (let i = start; i < end; i++) sum += buf[i] * buf[i];
  return Math.sqrt(sum / Math.max(1, end - start));
}

function dftMag(samples, freqHz, sr = 48000) {
  let re = 0;
  let im = 0;
  const n = samples.length;
  for (let k = 0; k < n; k++) {
    const w = 0.5 * (1 - Math.cos((2 * Math.PI * k) / n));
    const a = (2 * Math.PI * freqHz * k) / sr;
    re += samples[k] * w * Math.cos(a);
    im -= samples[k] * w * Math.sin(a);
  }
  return Math.hypot(re, im);
}

test('euclideanSeq, stepSequencer -> chordEngine, turingMachine, and markovMelody generate autonomous music in Wasm', async () => {
  // 1. Euclidean rhythm -> Membrane Drum
  const eucDev = createInstrument({ id: 'euc-test', name: 'Euclidean Drum' });
  const euc = eucDev.add('euc', euclideanSeq, {
    play: 'Play',
    steps: 8,
    pulses: 5,
    tempo: 130,
    division: '1/16',
    note: 42,
  });
  const drum = eucDev.add('drum', membraneDrum, { decayS: 0.25, level: 0.7 });
  eucDev.connect(euc.outputs.midi, drum.inputs.midi);
  eucDev.connect(drum, eucDev.outputs.audio);
  const proj = JSON.parse(eucDev.toProjectJson());
  assert.deepEqual(resolveRequiredPackIds(proj.signal), ['manifold-compose', 'manifold-synth']);

  const eucRes = await renderDevice(eucDev, { seconds: 0.8, notes: [] });
  assert.equal(eucRes.stats.nanCount, 0);
  assert.ok(rms(eucRes.outputs[0], 0) > 0.02, 'euclideanSeq must drive membraneDrum autonomously');

  // 2. Step Sequencer -> Chord Engine (Voice-Led 7th chords) -> Voice Synth
  const chordDev = createInstrument({ id: 'step-chord-test', name: 'Step Chord' });
  const seq = chordDev.add('seq', stepSequencer, {
    play: 'Play',
    preset: 'BerlinSeq',
    direction: 'Pendulum',
    tempo: 126,
  });
  const chords = chordDev.add('chords', chordEngine, {
    root: 'C',
    scale: 'Minor',
    voicing: 'Seventh',
    voiceLead: 'On',
  });
  const synth = chordDev.add('synth', voiceSynth, { waveform: 'triangle', level: 0.25 });
  chordDev.connect(seq.outputs.midi, chords.inputs.midi);
  chordDev.connect(chords.outputs.midi, synth.inputs.midi);
  chordDev.connect(synth, chordDev.outputs.audio);
  const chordRes = await renderDevice(chordDev, { seconds: 0.8, notes: [] });
  assert.equal(chordRes.stats.nanCount, 0);
  assert.ok(rms(chordRes.outputs[0], 1024) > 0.015, 'stepSequencer -> chordEngine must sound');

  // 3. Turing Machine & Markov Melody
  for (const [label, gen] of [
    ['turing', turingMachine],
    ['markov', markovMelody],
  ]) {
    const d = createInstrument({ id: `${label}-test`, name: label });
    const g = d.add('g', gen, { play: 'Play', tempo: 140 });
    const v = d.add('v', voiceSynth, { waveform: 'sine', level: 0.3 });
    d.connect(g.outputs.midi, v.inputs.midi);
    d.connect(v, d.outputs.audio);
    const r = await renderDevice(d, { seconds: 0.7, notes: [] });
    assert.equal(r.stats.nanCount, 0);
    assert.ok(rms(r.outputs[0], 1024) > 0.01, `${label} should generate audible melody`);
  }
});

test('microtonalMapper drives exact 5-Limit Just Intonation (550.0 Hz) and Bohlen-Pierce tritave (1320 Hz) in Wasm', async () => {
  const dev = createInstrument({ id: 'micro-test', name: 'Microtonal Test' });
  const map = dev.add('map', microtonalMapper, {
    tuning: 'JustIntonation',
    refNote: 60,
    refHz: 440.0,
  });
  const osc = dev.add('osc', oscillator, { waveform: 'sine', frequency: 440, level: 0.5 });
  dev.connect(dev.inputs.midi, map.inputs.midi);
  dev.connect(map.outputs.freqHz, osc.inputs.frequency);
  dev.connect(osc, dev.outputs.audio);
  dev.expose('Tuning', { tuning: map.parameters.tuning });

  // Note 64 (+4 from refNote 60 @ 440Hz) in 5-Limit Just = exact 5/4 = 550.0 Hz!
  const ji = await renderDevice(dev, {
    seconds: 0.25,
    controls: { tuning: 'JustIntonation' },
    notes: [{ time: 0.0, duration: 0.24, note: 64, velocity: 100 }],
  });
  const tail = ji.outputs[0].subarray(2048, 10240);
  const mag550 = dftMag(tail, 550.0);
  const mag554 = dftMag(tail, 554.37); // 12-TET major third
  assert.ok(
    mag550 > mag554 * 1.4,
    `expected pure 5/4 Just third at 550 Hz (${mag550.toFixed(1)}) > 12-TET 554.37 Hz (${mag554.toFixed(1)})`,
  );

  // Note 73 (+13 from refNote 60 @ 440Hz) in Bohlen-Pierce = exact 3:1 tritave = 1320.0 Hz!
  const bp = await renderDevice(dev, {
    seconds: 0.25,
    controls: { tuning: 'BohlenPierce' },
    notes: [{ time: 0.0, duration: 0.24, note: 73, velocity: 100 }],
  });
  const bpTail = bp.outputs[0].subarray(2048, 10240);
  assert.ok(
    dftMag(bpTail, 1320.0) > dftMag(bpTail, 880.0) * 10.0,
    'expected Bohlen-Pierce +13 steps to resonate at exact 3:1 tritave (1320 Hz)',
  );
});

test('Euclidean chance seeds survive Device lowering and select distinct repeatable Wasm rhythms', async () => {
  const d = createInstrument({ id: 'chance-test', name: 'Chance' });
  const lane = d.add('lane', euclideanSeq, {
    steps: 8,
    pulses: 8,
    probability: 0.5,
    division: '1/32',
    gate: 0.4,
    seed: 27,
  });
  const voice = d.add('voice', voiceSynth, { waveform: 'sine', release: 0.01 });
  d.connect(lane.outputs.midi, voice.inputs.midi);
  d.connect(voice, d.outputs.audio);
  d.expose({ seed: lane.parameters.seed });
  const run = async (seed) => {
    const result = await renderDevice(d, { seconds: 1.2, notes: [], controls: { seed } });
    assert.equal(result.stats.silent, false);
    return result.outputs[0];
  };
  const a = await run(27);
  assert.deepEqual(a, await run(27));
  assert.notDeepEqual(a, await run(28));
});

test('the two-bit Turing loop keeps its legacy pitch or expands through either pitch tap in Wasm', async () => {
  const device = createInstrument({ id: 'tap-test', name: 'Tap' });
  const lane = device.add('lane', turingMachine, {
    length: 2,
    lock: 1,
    division: '1/4',
    gate: 0.9,
  });
  const voice = device.add('voice', voiceSynth, { waveform: 'sine', attack: 0.002, release: 0.01 });
  device.connect(lane.outputs.midi, voice.inputs.midi);
  device.connect(voice, device.outputs.audio);
  device.expose({ tap: lane.parameters.pitchTap });
  const frequencies = [48, 53, 55].map((note) => 440 * 2 ** ((note - 69) / 12));
  for (const [i, tap] of ['Fixed byte', 'Active width', 'Endpoints'].entries()) {
    const render = await renderDevice(device, { seconds: 0.4, notes: [], controls: { tap } });
    const samples = render.outputs[0].subarray(4096, 16800);
    const magnitudes = frequencies.map((hz) => dftMag(samples, hz));
    assert.ok(
      magnitudes[i] > 5 * Math.max(...magnitudes.filter((_, j) => i !== j)),
      tap + ' spectrum ' + magnitudes,
    );
  }
});

for (const [kind, added] of [
  ['euclidean-seq', 12],
  ['turing-machine', 10],
]) {
  test(kind + ' reopens projects saved before sequence replay controls', () => {
    const graph = createGraphWorkspace();
    graph.add(kind, { id: 4 });
    graph.connect(graph.input.output('out'), graph.output.input('in'));
    const project = structuredClone(graph.toProject());
    const isAdded = (p) => p.nodeId === 4 && p.id === added;
    assert.ok(project.signal.initialParameters.some(isAdded));
    project.signal.initialParameters = project.signal.initialParameters.filter((p) => !isAdded(p));
    const restored = GraphWorkspace.fromProject(project);
    assert.deepEqual(restored.toProject(), project);
    const handle = restored.find(4);
    const field = restored.describeNode(handle).parameters.find((p) => p.id === added);
    handle.parameter(field.name).set(field.max);
    assert.equal(restored.toProject().signal.initialParameters.find(isAdded).value, field.max);
    project.signal.initialParameters = project.signal.initialParameters.filter(
      (p) => p.nodeId !== 4 || p.id !== 0,
    );
    assert.throws(() => GraphWorkspace.fromProject(project), /every initial parameter/);
  });
}
