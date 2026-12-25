import { createGraphWorkspace, GraphWorkspace } from 'manifold/graph';
import assert from 'node:assert/strict';
import test from 'node:test';
import { createInstrument, midiClip, voiceSynth } from '@shamanicarts/manifold';
import { renderDevice } from '@shamanicarts/manifold/headless';
import { compileTracker, trackerBank, trackerSlot } from '@shamanicarts/manifold/tracker';

function phrase(note, length) {
  const rows = Array.from({ length }, () => []);
  rows[0] = [{ id: 'first', kind: 'attack', instrument: 'voice', note }];
  return compileTracker({ instruments: ['voice'], rows });
}
const a = phrase(55, 5),
  b = phrase(79, 7);
const options = { instrument: 'voice', quantum: 1 };

test('prepared banks reject oversized or missing resources before changing a device', () => {
  assert.throws(() => trackerBank(a, b, { ...options, quantum: 0 }), /quantum/);
  assert.throws(() => trackerBank(a, b, { ...options, instrument: 'missing' }), /instrument/);
  assert.throws(() => trackerBank(phrase(60, 1), b, options), /beats/);
  const long = compileTracker({
    instruments: ['voice'],
    rows: Array.from({ length: 513 }, (_, i) => [
      { id: String(i), instrument: 'voice', kind: 'attack', note: 64 },
    ]),
  });
  assert.throws(() => trackerBank(a, long, options), /512/);
  assert.deepEqual(trackerSlot(b, { instrument: 'voice', slot: 'B' }).data, b.midiNotes('voice'));
  assert.throws(() => trackerSlot(a, { instrument: 'voice', slot: 'C' }), /slot/);
});

// 24,000 lands halfway through a 128-frame callback. 24,576 is aligned.
for (const [tempo, grid] of [
  [120, 24000],
  [117.1875, 24576],
]) {
  test(`a prepared MIDI Clip changes on the exact launch grid at frame ${grid}`, async () => {
    const d = createInstrument({ id: 'launch-test', name: 'Launch' });
    const clip = d.add('clip', midiClip, { preset: 'Custom', tempo });
    clip.resource(trackerBank(a, b, options));
    const v = d.add('voice', voiceSynth, {
      waveform: 'sine',
      attack: 0.002,
      decay: 0.03,
      sustain: 1,
      release: 0.01,
    });
    d.connect(clip.outputs.midi, v.inputs.midi);
    d.connect(v, d.outputs.audio);
    d.expose({ launch: clip.parameters.patternSlot });
    const project = JSON.parse(d.toProjectJson());
    const run = async (automation) =>
      (await renderDevice(project, { seconds: 0.81, notes: [], automation })).outputs[0];
    const steady = await run([]);
    const request = { time: 0.256, control: 'launch', value: 'B' };
    const switched = await run([request]);
    const cancelled = await run([request, { time: 0.48, control: 'launch', value: 'A' }]);
    assert.ok(steady.some((x) => Math.abs(x) > 0.01));
    assert.deepEqual(switched.slice(0, grid), steady.slice(0, grid));
    const firstDifference = switched.findIndex((sample, i) => sample !== steady[i]);
    assert.ok(
      firstDifference >= grid && firstDifference <= grid + 1,
      `first change at ${firstDifference}`,
    );
    assert.deepEqual(cancelled, steady);
    const crossings = (x) =>
      x.slice(28800, 33600).reduce((n, s, i, samples) => n + (s > 0 && samples[i - 1] <= 0), 0);
    assert.ok(Math.abs(crossings(steady) - 20) <= 1);
    assert.ok(Math.abs(crossings(switched) - 78) <= 1);
  });
}

test('persistent slot refreshes keep the full bank when reopened', async () => {
  const d = createInstrument({ id: 'bank-restore', name: 'Bank restore' });
  const clip = d.add('clip', midiClip, { preset: 'Custom' });
  clip.resource(trackerBank(a, b, options));
  clip.resource(trackerSlot(phrase(69, 5), { instrument: 'voice', slot: 'A' }));
  clip.resource(trackerSlot(phrase(81, 7), { instrument: 'voice', slot: 'B' }));
  const v = d.add('voice', voiceSynth, { waveform: 'sine', attack: 0.002 });
  d.connect(clip.outputs.midi, v.inputs.midi);
  d.connect(v, d.outputs.audio);
  d.expose({ launch: clip.parameters.patternSlot });
  const project = JSON.parse(d.toProjectJson());
  assert.deepEqual(
    project.nodeResources.map((r) => r.slot),
    [0, 1, 2],
  );
  for (const [launch, hz] of [
    ['A', 440],
    ['B', 880],
  ]) {
    const take = await renderDevice(project, { seconds: 0.3, notes: [], controls: { launch } });
    const count = take.outputs[0]
      .slice(4800, 9600)
      .reduce((n, x, i, a) => n + (x > 0 && a[i - 1] <= 0), 0);
    assert.ok(Math.abs(count - hz / 10) <= 1);
  }
});

for (const [kind, added] of [['midi-clip', 8]]) {
  test(kind + ' reopens projects saved before the pattern selector', () => {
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
