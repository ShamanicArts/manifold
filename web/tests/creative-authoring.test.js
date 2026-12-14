import test from 'node:test';
import assert from 'node:assert/strict';
import { oscillator } from 'manifold';
import { lowerDevice } from 'manifold/graph';
import networkInstrument from '../../packages/manifold/examples/network-instrument.js';
import { LiveProjectRuntime, evaluateProjectSource } from 'manifold/live-project';
import { source } from '../../packages/manifold/examples/network-services.mjs';

const parameterValue = (project, path) => {
  const endpoint = project.endpoints.find((e) => e.path === path);
  return project.signal.initialParameters.find((p) => p.nodeId === endpoint.nodeId && p.id === endpoint.id).value;
};

test('the imported Device module and its live source define the same graph, controls, view and network', async () => {
  const imported = lowerDevice(networkInstrument);
  const live = evaluateProjectSource(source);
  assert.deepEqual(imported.project, live.project);
  assert.deepEqual(imported.view, live.view);
  assert.deepEqual(imported.network, live.network);
  assert.equal(typeof live.onNetwork, 'function');
  assert.deepEqual(oscillator.parameters.map((p) => p.name), ['waveform', 'frequency', 'level']);
  const catalog = await new LiveProjectRuntime(null, source).request({ operation: 'catalog.list' });
  assert.equal(catalog.oscillator.parameters.find((p) => p.id === 1).name, 'frequency');
  assert.equal(catalog.oscillator.parameters.find((p) => p.id === 1).label, 'Frequency');
});

test('controls reject unknown parameters and out-of-range defaults before anything is published', () => {
  const device = `import { createDevice, audio, oscillator } from 'manifold';
const device = createDevice({ id: 'tone', name: 'Tone' });
device.output('audio', audio.stereo);
const voice = device.add('voice', oscillator);
device.control('pitch', voice.parameters.PARAMETER, { label: 'Pitch', min: 40, max: 2000, default: DEFAULT });
device.connect(voice.outputs.out, device.outputs.audio);
export default device;`;
  const make = (parameter, value) => device.replace('PARAMETER', parameter).replace('DEFAULT', value);
  assert.equal(parameterValue(evaluateProjectSource(make('frequency', 220)).project, '/pitch'), 220);
  assert.throws(() => evaluateProjectSource(make('frequency', 3000)));
  assert.throws(() => evaluateProjectSource(make('pitch', 220)), /belong to this device/);
});

test('imports may be aliased or namespaced; strings that look like imports stay strings', () => {
  const aliased = `import { createDevice as make, audio, oscillator as tone } from 'manifold';
export const text = "import { unavailable } from 'elsewhere';";
const device = make({ id: 'aliased', name: 'Aliased' });
device.output('audio', audio.stereo);
device.connect(device.add('voice', tone).outputs.out, device.outputs.audio);
export default device;`;
  assert.ok(evaluateProjectSource(aliased).project.signal.nodes.some((n) => n.type === 'oscillator'));
  const namespaced = `import * as manifold from 'manifold';
const effect = manifold.createEffect({ id: 'level', name: 'Level' });
const level = effect.add('level', manifold.gain);
effect.connect(effect.inputs.audio, level.inputs.audio);
effect.connect(level.outputs.out, effect.outputs.audio);
export default effect;`;
  assert.ok(evaluateProjectSource(namespaced).project.signal.nodes.some((n) => n.type === 'gain'));
});

test('a source edit that cannot be loaded leaves the accepted source and live values untouched', async () => {
  const runtime = new LiveProjectRuntime(null, source);
  await runtime.request({ operation: 'parameter.set', path: '/tone', value: 440 });
  const before = runtime.save();
  for (const bad of [
    source.replace(/from '(?:@shamanicarts\/)?manifold'/, "from 'unknown/module'"),
    source.replace('createDevice, audio', 'missingExport, audio'),
    source.replace('export default device;', 'export default 42;'),
    source.replace("const device = createDevice(", "import('unknown/module'); const device = createDevice("),
  ]) {
    assert.notEqual(bad, source);
    await assert.rejects(runtime.request({ operation: 'source.apply', source: bad }));
    assert.deepEqual(runtime.save(), before);
  }
  await runtime.request({ operation: 'source.apply', source: '// edited\n' + source });
  assert.equal(parameterValue(runtime.project, '/tone'), 440);
  const saved = runtime.save();
  assert.equal(parameterValue(new LiveProjectRuntime(null, runtime.source, saved).project, '/tone'), 440);
});
