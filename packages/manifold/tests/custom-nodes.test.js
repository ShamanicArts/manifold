import test from 'node:test';
import assert from 'node:assert/strict';
import {
  createEffect,
  createInstrument,
  defineCustomNode,
  getCustomNode,
  listCustomNodes,
  registerCustomManifest,
  registerCustomNode,
  voiceSynth,
} from '@shamanicarts/manifold';
import {
  GraphWorkspace,
  getPrimitive,
  listPrimitives,
  lowerDevice,
  parameterValue,
} from '@shamanicarts/manifold/graph';
import { LiveProjectRuntime } from '@shamanicarts/manifold/live-project';

const audio = { name: 'audio', signal: 'audio' };
const drive = {
  id: 42,
  name: 'drive',
  label: 'Drive',
  unit: 'x',
  min: 0.5,
  max: 12,
  default: 2,
  discrete: false,
};
const spec = {
  schemaVersion: 1,
  typeId: 'example/tape',
  displayName: 'Tape',
  version: '0.1.0',
  inputs: [audio],
  outputs: [{ name: 'out', signal: 'audio' }],
  parameters: [drive],
};

test('an effect exposes a custom control and renders its accepted value after save and reload', () => {
  const tape = defineCustomNode(spec);
  const fx = createEffect({ id: 'effect', name: 'Effect' });
  const sat = fx.add('sat', tape, { config: { warmth: 0.65 } }).configure({ drive: 2.8 });
  fx.connect(fx.inputs.audio, sat.inputs.audio);
  fx.connect(sat.outputs.out, fx.outputs.audio);
  const control = fx.control('drive', sat.parameters.drive);
  fx.present((ui, live) => ui.control(control, { label: 'Drive ' + live.value(control) }));
  const { project, paint } = lowerDevice(fx);
  const saved = JSON.parse(fx.toProjectJson());
  assert.deepEqual(saved, project);
  const node = saved.signal.nodes.find((n) => n.type === spec.typeId);
  assert.deepEqual(node, {
    id: node.id,
    type: spec.typeId,
    config: { drive: 2.8, warmth: 0.65 },
    customSpec: spec,
  });
  assert.deepEqual(saved.signal.initialParameters, [{ nodeId: node.id, id: drive.id, value: 2.8 }]);
  assert.equal(saved.signal.io.outputBindings[0].nodeId, node.id);
  const graph = GraphWorkspace.fromProject(saved);
  assert.deepEqual(graph.toProject(), saved);
  graph.find(node.id).parameter('drive').set(3);
  const updated = graph.toProject();
  assert.equal(parameterValue(updated, '/drive'), 3);
  assert.deepEqual(updated.hostBindings, saved.hostBindings);
  const drawn = [];
  paint({ parameter: (path, options) => drawn.push([path, options.label]) }, { graph: updated });
  assert.deepEqual(drawn, [['/drive', 'Drive 3']]);
  node.customSpec.parameters[0].id++;
  assert.throws(() => GraphWorkspace.fromProject(saved), /conflicting spec/);
});

test('a manifest registers named inputs, modulation ports and outputs alongside built-ins', () => {
  const [tape] = registerCustomManifest({ schemaVersion: 1, nodes: [spec] });
  assert.equal(registerCustomNode(structuredClone(spec)), tape);
  assert.equal(getCustomNode(spec.typeId), tape);
  assert.equal(listCustomNodes().filter((d) => d.type === spec.typeId).length, 1);
  assert.ok(listPrimitives().some((d) => d.type === tape.type && d.label === spec.displayName));
  assert.deepEqual(getPrimitive(tape.type).parameters, [drive]);
  const synth = createInstrument({ id: 'synth', name: 'Synth' });
  const voice = synth.add('voice', voiceSynth);
  const sat = synth.add('sat', tape);
  synth.connect(synth.inputs.midi, voice.inputs.midi);
  synth.connect(voice.outputs.out, sat.inputs.audio);
  synth.connect(sat.outputs.out, synth.outputs.audio);
  const graph = GraphWorkspace.fromProject(JSON.parse(synth.toProjectJson()));
  const handle = graph.findInstance('/device/synth/processors/sat');
  const mod = graph.add('lfo', { id: 90 });
  graph.connect(mod.output('out'), handle.input('drive'));
  assert.equal(graph.toProject().signal.connections.find((c) => c.from === mod.id).inputPort, 1);
  assert.throws(() => graph.connect(graph.input.output('out'), handle.input('drive')), {
    code: 'signal-mismatch',
  });
});

test('live Device source discovers new definitions after module initialization', async () => {
  const source = `
    import { defineCustomNode, createEffect } from 'manifold';
    const tape = defineCustomNode(${JSON.stringify({ ...spec, typeId: 'example/live' })});
    const fx = createEffect({ id: 'clip', name: 'Clip' });
    const sat = fx.add('sat', tape);
    const drive = fx.control('drive', sat.parameters.drive);
    fx.present(ui => ui.control(drive));
    fx.connect(fx.inputs.audio, sat.inputs.audio);
    fx.connect(sat.outputs.out, fx.outputs.audio);
    export default fx;
  `;
  const runtime = new LiveProjectRuntime(null, source);
  const catalog = await runtime.request({ operation: 'catalog.list' });
  assert.deepEqual(catalog['example/live'].parameters, [drive]);
  assert.equal(runtime.presentation().parameters.find((p) => p.path === '/drive').default, 2);
});

test('invalid specs, incompatible definitions and malformed manifests cannot replace a node', () => {
  const tape = registerCustomNode(spec);
  for (const patch of [
    { schemaVersion: 2 },
    { typeId: 'gain' },
    { typeId: 'a//b' },
    { inputs: [audio, audio] },
    { outputs: [{ name: 'out', signal: 'video' }] },
    { parameters: [{ ...drive, default: 15 }] },
    { parameters: [drive, { ...drive, name: 'mix' }] },
    { parameters: [{ ...drive, id: -1 }] },
    { parameters: [{ ...drive, min: -Infinity }] },
    { version: '2' },
  ])
    assert.throws(() => defineCustomNode({ ...spec, ...patch }), /Invalid custom node/);
  assert.throws(() =>
    registerCustomManifest({
      schemaVersion: 1,
      nodes: [
        { ...spec, typeId: 'example/other' },
        { ...spec, version: '2' },
      ],
    }),
  );
  assert.equal(getCustomNode('example/other'), undefined);
  assert.equal(getCustomNode(spec.typeId), tape);
  const graph = new GraphWorkspace();
  assert.throws(() => graph.add(tape.type, { id: 5, config: { drive: NaN } }), /config/);
  const node = graph.add(tape.type, { id: 5 });
  assert.throws(() => node.parameter('drive').set(42), /Invalid/);
});

test('an embedded spec can be inspected without registering project data as a factory', () => {
  const fx = createEffect({ id: 'portable', name: 'Portable' });
  const sat = fx.add('sat', defineCustomNode(spec));
  fx.connect(fx.inputs.audio, sat.inputs.audio);
  fx.connect(sat.outputs.out, fx.outputs.audio);
  const project = JSON.parse(fx.toProjectJson());
  const node = project.signal.nodes.find((n) => n.customSpec);
  node.type = node.customSpec.typeId = 'third-party/offline';
  const graph = GraphWorkspace.fromProject(project);
  assert.equal(getCustomNode(node.type), undefined);
  assert.deepEqual(graph.toProject(), project);
  assert.equal(graph.find(node.id).parameter('drive').description.id, drive.id);
});
