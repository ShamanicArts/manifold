import { createExternalNodeBridge } from '../../packages/manifold/wasm-bridge.js';
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { PORT_CATALOG } from 'manifold/catalog';
import { evaluateProjectSource } from 'manifold/live-project';

const wasm = readFileSync(new URL('../../packages/manifold/runtime/manifold.wasm', import.meta.url));
const example = readFileSync(new URL('../../packages/manifold/examples/arbitrary-io.js', import.meta.url), 'utf8');
// The flat graph the native, VST3 and CLAP bus tests run.
const fixture = JSON.parse(readFileSync(new URL('../../projects/graph-workspace/arbitrary-io-project.json', import.meta.url)));
const lower = (source) => evaluateProjectSource(source).project;
const device = (body, imports = 'gain') => `import { createDevice, audio, ${imports} } from 'manifold';
const device = createDevice({ id: 'buses', name: 'Buses' });
${body}
export default device;
`;

// One block of constant channels in, every declared output channel out.
async function render(project, inputs) {
  const { instance: { exports: engine } } = await WebAssembly.instantiate(wasm, createExternalNodeBridge().imports);
  const { signal } = project;
  assert.equal(engine.manifold_graph_begin(signal.nodes.length, signal.connections.length), 1);
  for (const node of signal.nodes)
    assert.equal(engine.manifold_graph_node(node.id, PORT_CATALOG[node.type].code, node.a ?? 0, node.b ?? 0), 1);
  for (const edge of signal.connections)
    assert.equal(engine.manifold_graph_edge_ports(edge.from, edge.outputPort ?? 0, edge.to, edge.inputPort), 1);
  const deferred = signal.initialParameters.filter((p) => !engine.manifold_graph_initial_parameter(p.nodeId, p.id, p.value));
  const io = new TextEncoder().encode(JSON.stringify(signal.io));
  assert.equal(engine.manifold_graph_io_begin(io.length), 1);
  new Uint8Array(engine.memory.buffer, engine.manifold_graph_io_ptr(), io.length).set(io);
  assert.equal(engine.manifold_graph_io_commit(), 1);
  assert.equal(engine.manifold_prepare(48_000, 128), 1);
  for (const p of deferred) assert.equal(engine.manifold_set_node_parameter(p.nodeId, p.id, p.value), 1);
  const input = new Float32Array(engine.memory.buffer, engine.manifold_input_ptr(), inputs.length * 128);
  inputs.forEach((value, channel) => input.fill(value, channel * 128, channel * 128 + 128));
  assert.equal(engine.manifold_process(128), 1);
  const total = signal.io.outputs.reduce((n, bus) => n + bus.channels, 0);
  const output = new Float32Array(engine.memory.buffer, engine.manifold_output_ptr(), total * 128);
  return Array.from({ length: total }, (_, channel) => output[channel * 128 + 64]);
}

test('a Device declares buses of any width, optional inputs and names, in declared order', () => {
  const { io } = lower(example).signal;
  assert.deepEqual(io.inputs, [
    { id: 'main', name: 'Three-channel input', channels: 3, optional: false },
    { id: 'aux', name: 'Optional mono input', channels: 1, optional: true },
  ]);
  assert.deepEqual(io.outputs, [
    { id: 'stems', name: 'Independent channels', channels: 4, optional: false },
    { id: 'mono', name: 'Mono send', channels: 1, optional: false },
  ]);
});

test('the arbitrary I/O Device sounds exactly like the flat graph the plug-in hosts run', async () => {
  const inputs = [0.125, -0.25, 0.375, -0.5];
  const [authored, flat] = await Promise.all([render(lower(example), inputs), render(fixture, inputs)]);
  assert.deepEqual(authored, [0.125, -0.25, 0.375, -0.5, 0.0625]);
  assert.deepEqual(authored, flat);
});

test('channel routes are explicit: reorder, duplicate, extract and leave silent', async () => {
  const project = lower(device(`
const main = device.input('main', audio.stereo);
const solo = device.input('solo', audio.mono);
const out = device.output('out', audio.channels(5));
const level = device.add('level', gain);
level.configure({ level: 1 });
device.connect(solo.select(0, 0), level.inputs.audio);
device.connect(main.select(1, 0), out.select(0, 1));
device.connect(level.outputs.out.select(1), out.select(2));
device.connect(main, out.select(3, 4));
`));
  // Channel 2 is the right side of the duplicated mono input, through unity gain.
  assert.deepEqual(await render(project, [0.25, -0.5, 0.75]), [-0.5, 0.25, 0.75, 0.25, -0.5]);
  const silent = lower(device(`
const main = device.input('main', audio.stereo);
const out = device.output('out', audio.channels(3));
device.connect(main, out.select(0, 2));
`, 'gain'));
  assert.deepEqual(await render(silent, [0.25, -0.5]), [0.25, 0, -0.5]);
});

test('bus routes that do not fit are refused with what to do instead', () => {
  const refused = (body, pattern) => assert.throws(() => lower(device(body)), pattern);
  refused(`const solo = device.input('solo', audio.mono);
const level = device.add('level', gain);
device.connect(solo, level.inputs.audio);`, /Connect 1 channel to 2; select or join/);
  refused(`const main = device.input('main', audio.channels(3));
main.select(3);`, /Select channels 0 to 2 of main/);
  refused(`const main = device.input('main', audio.stereo);
const out = device.output('out', audio.stereo);
device.connect(main, out);
device.connect(main.select(0), out.select(1));`, /already connected/);
  refused(`const main = device.input('main', audio.stereo);
const level = device.add('level', gain);
device.connect(main.select(1), level.inputs.audio.select(0));`, /Select channels of Device outputs/);
  refused(`const main = device.input('main', audio.mono);
const level = device.add('level', gain);
const other = device.add('other', gain);
device.connect(audio.join(main, other.outputs.out.select(0)), level.inputs.audio);`, /Device inputs or one processor output, not both/);
  refused(`device.input('main', audio.channels(0));`, /at least one/);
  refused(`device.output('out', audio.stereo, { optional: true });`, /Bus options are name/);
  refused(`const inner = createDevice({ id: 'inner', name: 'Inner' });
inner.input('main', audio.mono);
device.add('inner', inner);`, /stereo audio boundaries/);
});

test('Device bus widths and counts are not quotas', () => {
  const buses = Array.from({ length: 41 }, (_, i) => `const in${i} = device.input('in-${i}', audio.channels(${i === 0 ? 300 : 9}));
const out${i} = device.output('out-${i}', audio.channels(${i === 0 ? 300 : 9}));
device.connect(in${i}, out${i});`).join('\n');
  const { signal } = lower(device(buses + `
const level = device.add('level', gain);
device.connect(audio.join(in40.select(8), in0.select(299)), level.inputs.audio);`));
  assert.equal(signal.inputs, 660);
  assert.equal(signal.outputs, 660);
  assert.ok(signal.io.inputBindings.some((b) => JSON.stringify(b.channels) === JSON.stringify([{ bus: 40, channel: 8 }, { bus: 0, channel: 299 }])));
});

test('Studio draws every channel route and names selected input channels', async () => {
  const { LiveProjectRuntime } = await import('manifold/live-project');
  const { audioNodes, audioEdges } = new LiveProjectRuntime({ ready: false }, example).snapshot();
  const label = (id) => audioNodes.find((node) => node.id === id).label;
  assert.deepEqual(audioEdges.map((e) => `${label(e.from)} → ${label(e.to)} ${e.inputPort}`).sort(), [
    'Input · main 1, main 2 → Output · Independent channels 0',
    'Input · main 1, main 2 → Output · Independent channels 1',
    'Input · main 1, main 2 → level 0',
    'Input · main 3, aux 1 → Output · Independent channels 2',
    'Input · main 3, aux 1 → Output · Independent channels 3',
    'level → Output · Mono send 0',
  ]);
});
