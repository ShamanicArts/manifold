// Run from repo root with node <path-to-this-file>. No third-party packages.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { createHash } from 'node:crypto';

const payload = readFileSync('packages/manifold/runtime/packs/manifold-spectral.wasm');
const { instance } = await WebAssembly.instantiate(payload, {});
let m = instance.exports;
const rate = 48000;
const block = 128;
const floats = (ptr, count) => {
  assert.ok(ptr > 0);
  return new Float32Array(m.memory.buffer, ptr, count);
};
const create = (name) => {
  const id = new TextEncoder().encode('manifold/' + name);
  const ptr = m.manifold_node_buffer(id.length);
  new Uint8Array(m.memory.buffer, ptr, id.length).set(id);
  const handle = m.manifold_node_create(ptr, id.length, 0, 0, rate, block);
  assert.ok(handle > 0);
  return handle;
};
function load(handle, slot, kind, meta, data) {
  const buffer = floats(m.manifold_node_resource_buffer(1 + data.length), 1 + data.length);
  buffer[0] = meta;
  buffer.set(data, 1);
  assert.equal(m.manifold_node_receive_resource(handle, slot, kind, 1, data.length), 1);
}
const run = (h) => assert.equal(m.manifold_node_process(h, block), 1);
const set = (h, p, x) => assert.equal(m.manifold_node_set_parameter(h, p, x), 1);
const output = (h, n = block) => floats(m.manifold_node_output_ptr(h, 0, 0), n);

console.log(process.version, createHash('sha256').update(payload).digest('hex'));
const temporal = create('temporal-resynth');
const bank = create('sine-bank');
set(bank, 1, 0.8); // explicit amplitude for raw kernel
const partialSet = 2;
load(temporal, 0, partialSet, 440, [440, 1, 0, 0]);
load(temporal, 1, partialSet, 440, [880, 1, 0, 0]);
set(temporal, 0, 0); // hard frame selection
set(temporal, 2, 0); // absolute position, no wrapping
function frameAt(position) {
  floats(m.manifold_node_input_ptr(temporal, 0, 0), block).fill(position);
  run(temporal);
  return output(temporal, 131).slice();
}
function crossings(frame) {
  // ABI specifies partials on Sine Bank input 1. Count rising zero
  // crossings over the second half of 0.4 s after the partials settle.
  floats(m.manifold_node_input_ptr(bank, 1, 0), 131).set(frame);
  let previous = 0;
  let count = 0;
  for (let b = 0; b < 150; b++) {
    run(bank);
    for (const x of output(bank)) {
      assert.ok(Number.isFinite(x));
      if (b >= 75 && previous <= 0 && x > 0) count++;
      previous = x;
    }
  }
  return count * rate / (75 * block);
}
for (const position of [0, 0.99, 1]) {
  const frame = frameAt(position);
  console.log({ position, revision: frame[0], partialHz: frame[3], bankHz: crossings(frame) });
}
const changed = frameAt(0.99);
changed[0] += 1;
console.log({ revisedHz: crossings(changed) });

assert.equal(m.manifold_node_apply_command(temporal, 1, 0), 1); // clear
load(temporal, 1, partialSet, 440, [1320, 1, 0, 0]); // sparse load, omit slot 0
console.log({ firstAfterSparseReload: [...frameAt(0).slice(0, 5)] });

// Simulate revision counter restart across reset with an empty warm-up target.
const empty = new Float32Array(131);
empty[0] = 1;
empty[2] = 440;
console.log({ emptyHz: crossings(empty) });
m.manifold_node_reset(bank);
const newFrame = frameAt(0.99);
newFrame[0] = 1;
console.log({ afterResetSameRevisionHz: crossings(newFrame) });
newFrame[0] = 2;
console.log({ afterResetNewRevisionHz: crossings(newFrame) });

const gran = create('granulator');
const stereoPcm = 1;
const source = new Float32Array(2 * 9600);
for (let n = 0; n < source.length / 2; n++) {
  source[2 * n] = Math.sin(2 * Math.PI * 30000 * n / 96000);
}
load(gran, 0, stereoPcm, 96000, source);
assert.equal(m.manifold_node_export_resource(gran, 0, stereoPcm, 0, 1, 9600), 1);
assert.equal(m.manifold_node_export_data_len(), 9600);
const [exportRate, ...samples] = floats(m.manifold_node_export_ptr(), 9601);
assert.equal(exportRate, rate);
let sin = 0;
let cos = 0;
for (let i = 0; i < 4800; i++) {
  const theta = 2 * Math.PI * 18000 * i / rate;
  sin += samples[2 * i] * Math.sin(theta);
  cos += samples[2 * i] * Math.cos(theta);
  assert.equal(samples[2 * i + 1], 0);
}
console.log({ exportRate, aliasAmplitude: 2 * Math.hypot(sin, cos) / 4800 });

for (const mix of [0, 0.5, 1]) {
  const pv = create('phase-vocoder');
  set(pv, 3, mix);
  m.manifold_node_reset(pv);
  const input = floats(m.manifold_node_input_ptr(pv, 0, 0), block);
  const peaks = [];
  for (let b = 0; b < 80; b++) {
    input.fill(0);
    if (b === 32) input[0] = 1;
    run(pv);
    output(pv).forEach((v, i) => {
      if (Math.abs(v) > 0.1) peaks.push([(b - 32) * block + i, v]);
    });
  }
  console.log({ mix, declaredLatency: m.manifold_node_latency(pv), peaks });
  m.manifold_node_destroy(pv);
}
for (const h of [bank, temporal, gran]) m.manifold_node_destroy(h);

const sampler = readFileSync('packages/manifold/runtime/packs/manifold-sampler.wasm');
console.log(createHash('sha256').update(sampler).digest('hex'));
m = (await WebAssembly.instantiate(sampler, {})).instance.exports;
for (const reverse of [0, 1]) {
  const region = create('sample-region');
  // Five frames. Only the frame immediately beyond the inclusive loop end is nonzero.
  load(region, 0, stereoPcm, rate, [0, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
  set(region, 0, 0.5);
  set(region, 1, reverse);
  set(region, 5, 0.5);
  set(region, 7, 1);
  run(region);
  console.log({ reverse, samples: [...output(region, 12)] });
  m.manifold_node_destroy(region);
}

// Control experiment through the actual graph executor, including its revision publisher.
const { createInstrument, controlValue, temporalResynth, sineBank } =
  await import(pathToFileURL('packages/manifold/index.js'));
const { renderDevice } = await import(pathToFileURL('packages/manifold/headless.js'));
const instrument = createInstrument({ id: 'frame-check', name: 'Frame check' });
const cursor = instrument.add('cursor', controlValue);
const scan = instrument.add('scan', temporalResynth).configure({ smooth: 0, speed: 0 });
scan.partials({ target: 0, fundamental: 440, values: [440, 1, 0, 0] });
scan.partials({ target: 1, fundamental: 440, values: [880, 1, 0, 0] });
const voice = instrument.add('voice', sineBank).configure({ amplitude: 0.8, frequency: 440 });
instrument.connect(cursor.outputs.out, scan.inputs.position);
instrument.connect(scan.outputs.out, voice.inputs.partials);
instrument.connect(voice.outputs.out, instrument.outputs.audio);
instrument.control('cursorPos', cursor.parameters.value, { min: 0, max: 1 });
const { outputs } = await renderDevice(instrument, {
  input: 'silence',
  seconds: 2,
  automation: [
    { time: 0, control: 'cursorPos', value: 0 },
    { time: 0.5, control: 'cursorPos', value: 0.99 },
    { time: 1, control: 'cursorPos', value: 1 },
    { time: 1.5, control: 'cursorPos', value: 0 },
  ],
});
const y = outputs[0];
assert.ok(y.every(Number.isFinite));
console.log({ firstNonzero: y.findIndex(x => x !== 0) });
for (const end of [24000, 48000, 72000, 96000]) {
  let rises = 0;
  for (let i = end - 12000; i < end; i++) {
    if (y[i - 1] <= 0 && y[i] > 0) rises++;
  }
  console.log({ end, graphHz: rises * 4 });
}
