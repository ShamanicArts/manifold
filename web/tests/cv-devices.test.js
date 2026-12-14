import { createExternalNodeBridge } from '../../packages/manifold/wasm-bridge.js';
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { PORT_CATALOG } from 'manifold/catalog';
import { evaluateProjectSource } from 'manifold/live-project';
import { programs } from '../../packages/manifold/examples/primitive-library.mjs';

const wasm = readFileSync(new URL('../../packages/manifold/runtime/manifold.wasm', import.meta.url));
const fixture = (name) => JSON.parse(readFileSync(new URL(`../../projects/graph-workspace/${name}.json`, import.meta.url)));
const invertedLfo = `import { createDevice, audio, oscillator, lfo, modulatedGain } from 'manifold';

const device = createDevice({ id: 'inverted-lfo', name: 'Inverted LFO' });
device.output('audio', audio.stereo);

const tone = device.add('tone', oscillator);
const modulator = device.add('modulator', lfo);
const gain = device.add('gain', modulatedGain);

device.connect(tone.outputs.out, gain.inputs.audio);
device.connect(modulator.outputs.inv, gain.inputs.cv);
device.connect(gain.outputs.out, device.outputs.audio);

export default device;
`;
const sourceOf = (id) => id === 'inverted-lfo' ? invertedLfo : programs.find((program) => program.id === id).source;

// Native, VST3 and CLAP tests run these flat graphs. They are what the
// library's CV Devices lower to, with node numbers in authoring order.
const cases = [
  ['inverted-lfo', 'authored-inverted-lfo', ['tone', 'modulator', 'gain']],
  ['cv-chain', 'authored-cv-utilities', ['tone', 'modulator', 'amount', 'slew', 'hold', 'mix', 'gain']],
  ['cv-decisions', 'authored-cv-decisions', ['tone', 'modulator', 'compare', 'range', 'mix', 'gain']],
];

async function render(source, blocks = 192) {
  const { instance: { exports: engine } } = await WebAssembly.instantiate(wasm, createExternalNodeBridge().imports);
  const { signal } = evaluateProjectSource(source).project;
  assert.equal(engine.manifold_graph_begin(signal.nodes.length, signal.connections.length), 1);
  for (const node of signal.nodes)
    assert.equal(engine.manifold_graph_node(node.id, PORT_CATALOG[node.type].code, node.a ?? 0, node.b ?? 0), 1);
  for (const edge of signal.connections)
    assert.equal(engine.manifold_graph_edge_ports(edge.from, edge.outputPort ?? 0, edge.to, edge.inputPort), 1);
  // Some processors take their initial values only once prepared.
  const deferred = signal.initialParameters.filter((p) => !engine.manifold_graph_initial_parameter(p.nodeId, p.id, p.value));
  const io = new TextEncoder().encode(JSON.stringify(signal.io));
  assert.equal(engine.manifold_graph_io_begin(io.length), 1);
  new Uint8Array(engine.memory.buffer, engine.manifold_graph_io_ptr(), io.length).set(io);
  assert.equal(engine.manifold_graph_io_commit(), 1);
  assert.equal(engine.manifold_prepare(48_000, 128), 1);
  for (const p of deferred) assert.equal(engine.manifold_set_node_parameter(p.nodeId, p.id, p.value), 1);
  const output = new Float32Array(128 * blocks);
  for (let block = 0; block < blocks; block++) {
    assert.equal(engine.manifold_process(128), 1);
    output.set(new Float32Array(engine.memory.buffer, engine.manifold_output_ptr(), 128), block * 128);
  }
  return output;
}

for (const [id, file, order] of cases) {
  test(`the ${id} Device lowers to the ${file} graph the plug-in hosts run`, () => {
    const lowered = evaluateProjectSource(sourceOf(id)).project;
    const flat = fixture(file);
    const toFixture = new Map(lowered.instances.map(({ path, nodeId }) => [nodeId, order.indexOf(path.split('/').pop()) + 4]));
    const nodes = (signal, map) => signal.nodes.filter(({ id }) => id > 3)
      .map(({ id, ...node }) => ({ id: map(id), ...node })).sort((x, y) => x.id - y.id);
    assert.deepEqual(nodes(lowered.signal, (id) => toFixture.get(id)), nodes(flat.signal, (id) => id));
    const parameters = (list, map) => list.map((entry) => ({ ...entry, nodeId: map(entry.nodeId) }))
      .sort((x, y) => x.nodeId - y.nodeId || x.id - y.id);
    assert.deepEqual(parameters(lowered.signal.initialParameters, (id) => toFixture.get(id)),
      parameters(flat.signal.initialParameters, (id) => id));
    const edges = (list, map) => list.map((edge) => ({ ...edge, from: map(edge.from), to: map(edge.to) }))
      .sort((x, y) => x.to - y.to || x.inputPort - y.inputPort);
    const [toOutput] = flat.signal.connections.filter((edge) => edge.to === 3);
    assert.deepEqual(edges(lowered.signal.connections, (id) => toFixture.get(id)),
      edges(flat.signal.connections.filter((edge) => edge !== toOutput), (id) => id));
    // The Device's audio output is bound where the flat graph wires its output node.
    for (const binding of lowered.signal.io.outputBindings)
      assert.equal(toFixture.get(binding.nodeId), toOutput.from);
  });
}

test('the CV chain is audible and its shaping changes the sound', async () => {
  const source = sourceOf('cv-chain');
  const direct = source.replace('device.connect(mix.outputs.out, gain.inputs.cv);', 'device.connect(modulator.outputs.uni, gain.inputs.cv);');
  assert.notEqual(direct, source);
  const [chained, unchained] = await Promise.all([render(source), render(direct)]);
  assert.ok(chained.every(Number.isFinite));
  assert.ok(chained.some((sample) => Math.abs(sample) > 0.01), 'the tone sounds');
  assert.ok(chained.some((sample, index) => Math.abs(sample - unchained[index]) > 0.001));
});

test('the comparator trigger and gate are distinct routes that sound different', async () => {
  const source = sourceOf('cv-decisions');
  const gateOnly = source.replace('device.connect(compare.outputs.trig, mix.inputs["in-2"]);', 'device.connect(compare.outputs.gate, mix.inputs["in-2"]);');
  assert.notEqual(gateOnly, source);
  const [pulses, gates] = await Promise.all([render(source), render(gateOnly)]);
  assert.ok(pulses.every(Number.isFinite));
  assert.ok(pulses.some((sample) => Math.abs(sample) > 0.01), 'the tone sounds');
  assert.ok(pulses.some((sample, index) => Math.abs(sample - gates[index]) > 0.001));
});
