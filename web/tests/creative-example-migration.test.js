import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { LiveProjectRuntime, evaluateProjectSource } from 'manifold/live-project';
import { programs } from 'manifold/examples/primitive-library';
import { source as filter } from 'manifold/examples/standalone-filter';
import { source as oscillator } from 'manifold/examples/standalone-oscillator';
import { source as main } from 'manifold/examples/main-wave-creator';
import { parameterValue } from 'manifold/graph';
import * as manifold from 'manifold/graph';

const previous = JSON.parse(await readFile(new URL('./fixtures/creative-examples-before.json', import.meta.url)));
const current = [...programs, { id: 'standalone-filter', source: filter },
  { id: 'standalone-oscillator', source: oscillator }, { id: 'main-wave', source: main }];

test('the public namespace works in ordinary modules and shared live source', () => {
  assert.equal(manifold.gain.type, 'gain');
  assert.equal(typeof manifold.defineNetwork, 'function');
  const source = `import * as manifold from 'manifold/graph';
export default function createProject() {
  const graph = manifold.createGraphWorkspace();
  const level = graph.add(manifold.gain.type, {id:4});
  graph.connect(graph.input.output('out'),level.input('audio'));
  graph.connect(level.output('out'),graph.output.input('in'));
  const network = manifold.defineNetwork({udp:'127.0.0.1:0'});
  network.onEvent(() => null);
  return {graph, network};
}`;
  assert.equal(evaluateProjectSource(source).project.signal.nodes.find(n => n.id === 4).type, 'gain');
});

// Hand-written examples with custom faces, controllers or networking handlers;
// they move to the Device form with the presenter and controller declarations.
const pendingDevice = new Set(['default', 'fx-slots', 'standalone-oscillator', 'main-wave']);

test('every library program is Device source that states what it is', () => {
  for (const {id, source} of current) {
    if (pendingDevice.has(id)) continue;
    assert.match(source, /from '(?:@shamanicarts\/)?manifold';$/m, id);
    assert.doesNotMatch(source, /@manifold\/author|createGraphWorkspace|registerInstance|studioGraph/, id);
    assert.match(source, /^export default (effect|instrument|device);$/m, id);
  }
});

// What sounds: processor types, constructor configuration, initial values,
// wiring and the processor feeding the output. Node numbers and endpoint paths
// are allocation details and deliberately not compared.
function sounding(project) {
  const {signal} = project, type = new Map(signal.nodes.map(n => [n.id, n.type]));
  const boundary = t => ['input.raw', 'output', 'midi-input'].includes(t);
  const out = signal.io
    ? signal.io.outputBindings.filter(Boolean).map(b => `${type.get(b.nodeId)}:${b.outputPort}`)
    : signal.connections.filter(c => type.get(c.to) === 'output').map(c => `${type.get(c.from)}:${c.outputPort}`);
  return {
    nodes: signal.nodes.filter(n => !boundary(n.type)).map(n => JSON.stringify([n.type, n.config ?? {}])).sort(),
    values: (signal.initialParameters ?? []).filter(p => !boundary(type.get(p.nodeId)))
      .map(p => JSON.stringify([type.get(p.nodeId), p.id, p.value])).sort(),
    wires: signal.connections.filter(c => type.get(c.to) !== 'output')
      .map(c => JSON.stringify([type.get(c.from), c.outputPort, type.get(c.to), c.inputPort])).sort(),
    output: [...new Set(out)],
    controls: (project.endpoints ?? []).map(e => JSON.stringify([type.get(e.nodeId), e.id, e.min, e.max, e.default])).sort(),
  };
}

test('Device programs sound the same as the graphs delivered before them', () => {
  for (const old of previous) {
    if (pendingDevice.has(old.id)) continue;
    const sketch = current.find(p => p.id === old.id);
    assert.ok(sketch, old.id);
    const expected = sounding(old.project);
    // Gain's public range was deliberately expanded after this historical snapshot.
    if (old.id === 'gain') expected.controls = expected.controls.map(c => c.replace(',0,2,', ',0,8,'));
    assert.deepEqual(sounding(evaluateProjectSource(sketch.source).project), expected, old.id);
  }
});

test('widening an unchanged parameter keeps its live value; narrower ranges and changed defaults take effect', async () => {
  const source = (max, value = 1) => `import { createGraphWorkspace } from 'manifold/graph';
export default function createProject() {
  const graph = createGraphWorkspace();
  const level = graph.add('gain', {id:4});
  graph.connect(graph.input.output('out'), level.input('audio'));
  graph.connect(level.output('out'), graph.output.input('in'));
  level.parameter('level').expose({path:'/level', min:0, max:${max}, default:${value}});
  return {graph};
}`;
  const runtime = new LiveProjectRuntime(null, source(2));
  await runtime.request({operation:'parameter.set', path:'/level', value:1.5});
  await runtime.request({operation:'source.apply', source:source(8)});
  assert.equal(parameterValue(runtime.project, '/level'), 1.5);
  await runtime.request({operation:'source.apply', source:source(1)});
  assert.equal(parameterValue(runtime.project, '/level'), 1);
  await runtime.request({operation:'source.apply', source:source(8, 0.5)});
  assert.equal(parameterValue(runtime.project, '/level'), 0.5);
});
