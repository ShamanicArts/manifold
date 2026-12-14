import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createGraphWorkspace, createLiveGraphSession, GraphWorkspace } from 'manifold/graph';
import { decodeSampleAsset } from '../../packages/manifold/sample-assets.js';
import { PORT_CATALOG } from 'manifold/catalog';

globalThis.sampleRate = 48_000;
globalThis.currentFrame = 0;
let Worklet;
globalThis.AudioWorkletProcessor = class {
  constructor() { this.sent = []; this.port = { postMessage: message => this.sent.push(message) }; }
};
globalThis.registerProcessor = (_, processor) => { Worklet = processor; };
await import('../src/audio/worklet-processor.js');

test('direct Wasm loop loading restores authored overdub after loading PCM', async () => {
  const graph = createGraphWorkspace(), loop = graph.add('loop-capture', { id: 70 });
  graph.connect(graph.input.output('out'), loop.input('audio'));
  graph.connect(loop.output('out'), graph.output.input('in'));
  graph.setSampleAsset(loop, Float32Array.from({ length: 64 }, (_, index) => index % 2 ? -.3 : .2), 48000, 'overdub clip');
  graph.setParameter(loop, 1, 1); graph.setParameter(loop, 2, 1);
  const looperWasm = readFileSync(new URL('../../packages/manifold/runtime/packs/manifold-looper.wasm', import.meta.url));
  const project = graph.toProject(), worklet = new Worklet();
  await worklet.port.onmessage({ data: { type: 'init', wasmBytes: readFileSync(new URL('../../packages/manifold/runtime/manifold.wasm', import.meta.url)),
    nodeModules: [looperWasm],
    graph: { ...project.signal, patchable: true }, samples: project.assets.map(decodeSampleAsset),
    kindCodes: Object.fromEntries(Object.entries(PORT_CATALOG).map(([type, spec]) => [type, spec.code])) } });
  assert.equal(worklet.sent.at(-1).type, 'ready');
  const left = new Float32Array(128), right = new Float32Array(128);
  worklet.process([[new Float32Array(128).fill(.1), new Float32Array(128).fill(-.2)]], [[left, right]]);
  // Playback reads the old sample before adding this pass's overdub input.
  for (let pass = 0; pass < 4; pass++) {
    assert.ok(left.slice(pass * 32, (pass + 1) * 32).every(value => Math.abs(value - (.2 + pass * .05)) < 1e-6));
    assert.ok(right.slice(pass * 32, (pass + 1) * 32).every(value => Math.abs(value - (-.3 - pass * .1)) < 1e-6));
  }
});

test('public sample assets survive authoring and trigger real Wasm sample playback', async () => {
  const graph = createGraphWorkspace();
  const region = graph.add('sample-region', { id: 4 });
  graph.registerInstance('/sample/voice/region', region);
  graph.connect(region.output('out'), graph.output.input('in'));
  const pcm = Float32Array.from({ length: 4096 }, (_, index) =>
    Math.sin(2 * Math.PI * 440 * Math.floor(index / 2) / 48_000) * 0.4);
  graph.setSampleAsset(region, pcm, 48_000, 'authored sine');
  pcm.fill(0);
  const project = graph.toProject();
  assert.equal(project.assets[0].frames, 2048);
  assert.equal(decodeSampleAsset(project.assets[0]).stereo[2],
    Math.fround(Math.sin(2 * Math.PI * 440 / 48_000) * 0.4));
  assert.deepEqual(GraphWorkspace.fromProject(project).toProject(), project);
  assert.deepEqual(graph.fork().toProject(), project);
  const edited = createLiveGraphSession(graph, () => true, () => true);
  const next = await edited.parameter({ nodeId: 4, id: 0, value: 1.25 });
  assert.deepEqual(next.assets, project.assets);
  assert.equal(next.signal.initialParameters.find(entry => entry.nodeId === 4 && entry.id === 0).value, 1.25);
  assert.throws(() => GraphWorkspace.fromProject({ ...project, assets: [
    { ...project.assets[0], pcmF32Base64: project.assets[0].pcmF32Base64.slice(0, -1) + '!' },
  ] }), { code: 'invalid-asset' });

  const wasmBytes = readFileSync(new URL('../../packages/manifold/runtime/manifold.wasm', import.meta.url));
  const samplerWasm = readFileSync(new URL('../../packages/manifold/runtime/packs/manifold-sampler.wasm', import.meta.url));
  const worklet = new Worklet();
  await worklet.port.onmessage({ data: { type: 'init', wasmBytes, nodeModules: [samplerWasm],
    graph: { ...project.signal, patchable: true }, samples: project.assets.map(decodeSampleAsset) } });
  assert.equal(worklet.sent.at(-1).type, 'ready');
  const left = new Float32Array(128);
  const right = new Float32Array(128);
  worklet.process([[], []], [[left, right]]);
  assert.ok(left.every(sample => sample === 0));
  await worklet.port.onmessage({ data: { type: 'event', nodeId: 4,
    kind: 0, channel: 0, note: 60, velocity: 100, offset: 0 } });
  worklet.process([[], []], [[left, right]]);
  assert.ok(left.some(sample => Math.abs(sample) > 0.05));
  assert.deepEqual(left, right);
});

test('one portable PCM asset feeds independent public Sample Region voices in Wasm', async () => {
  const graph = createGraphWorkspace();
  const source = graph.add('sample-region', { id: 4 });
  const voice = graph.add('sample-region', { id: 5 });
  const mix = graph.add('sum2', { id: 6 });
  graph.connect(source.output('out'), mix.input('a'));
  graph.connect(voice.output('out'), mix.input('b'));
  graph.connect(mix.output('out'), graph.output.input('in'));
  const pcm = Float32Array.from({ length: 8192 }, (_, index) =>
    Math.sin(2 * Math.PI * 220 * Math.floor(index / 2) / 48_000) * 0.4);
  graph.setSampleAsset(source, pcm, 48_000, 'shared source');
  graph.bindSampleAsset(source, voice);
  const project = graph.toProject();
  assert.equal(project.assets.length, 1);
  assert.deepEqual(project.sampleBindings, [{ sourceNodeId: 4, nodeId: 5 }]);
  assert.deepEqual(GraphWorkspace.fromProject(project).toProject(), project);
  assert.throws(() => GraphWorkspace.fromProject({ ...project,
    sampleBindings: [{ sourceNodeId: 4, nodeId: 4 }] }),
  { code: 'invalid-sample-binding' });
  assert.throws(() => graph.setSampleAsset(voice, pcm, 48_000),
    { code: 'invalid-asset-node' });

  const wasmBytes = readFileSync(new URL('../../packages/manifold/runtime/manifold.wasm', import.meta.url));
  const samplerWasm = readFileSync(new URL('../../packages/manifold/runtime/packs/manifold-sampler.wasm', import.meta.url));
  const worklet = new Worklet();
  await worklet.port.onmessage({ data: { type: 'init', wasmBytes, nodeModules: [samplerWasm],
    graph: { ...project.signal, patchable: true }, samples: project.assets.map(decodeSampleAsset),
    sampleBindings: project.sampleBindings } });
  assert.equal(worklet.sent.at(-1).type, 'ready');
  const render = () => {
    const left = new Float32Array(128);
    const right = new Float32Array(128);
    worklet.process([[], []], [[left, right]]);
    assert.deepEqual(left, right);
    return left;
  };
  assert.ok(render().every(sample => sample === 0));
  await worklet.port.onmessage({ data: { type: 'event', nodeId: 5,
    kind: 0, channel: 0, note: 60, velocity: 100, offset: 0 } });
  assert.ok(render().some(sample => Math.abs(sample) > 0.01));
  await worklet.port.onmessage({ data: { type: 'event', nodeId: 5,
    kind: 2, channel: 0, note: 60, velocity: 0, offset: 0 } });
  assert.ok(render().every(sample => sample === 0));
  await worklet.port.onmessage({ data: { type: 'event', nodeId: 4,
    kind: 0, channel: 0, note: 60, velocity: 100, offset: 0 } });
  assert.ok(render().some(sample => Math.abs(sample) > 0.01));
  graph.removeSampleAsset(source);
  assert.equal(graph.listSampleAssets().length, 0);
  assert.equal(graph.listSampleBindings().length, 0);
});

test('public Sample Region unison, detune, and spread change running Wasm audio', async () => {
  const graph = createGraphWorkspace();
  const region = graph.add('sample-region', { id: 4 });
  graph.connect(region.output('out'), graph.output.input('in'));
  const pcm = Float32Array.from({ length: 4096 }, (_, index) =>
    Math.sin(0.12 * Math.floor(index / 2)));
  graph.setSampleAsset(region, pcm, 48_000, 'unison source');
  const project = graph.toProject();
  const wasmBytes = readFileSync(new URL('../../packages/manifold/runtime/manifold.wasm', import.meta.url));
  const samplerWasm = readFileSync(new URL('../../packages/manifold/runtime/packs/manifold-sampler.wasm', import.meta.url));
  const worklet = new Worklet();
  await worklet.port.onmessage({ data: { type: 'init', wasmBytes, nodeModules: [samplerWasm],
    graph: { ...project.signal, patchable: true }, samples: project.assets.map(decodeSampleAsset) } });
  assert.equal(worklet.sent.at(-1).type, 'ready', JSON.stringify(worklet.sent.at(-1)));
  const render = () => {
    const left = new Float32Array(128);
    const right = new Float32Array(128);
    worklet.process([[], []], [[left, right]]);
    return [left, right];
  };
  await worklet.port.onmessage({ data: { type: 'event', nodeId: 4,
    kind: 0, channel: 0, note: 60, velocity: 100, offset: 0 } });
  const baseline = render();
  assert.deepEqual(...baseline);
  for (const [requestId, id, value] of [[1, 9, 2], [2, 10, 100], [3, 11, 1]]) {
    await worklet.port.onmessage({ data: { type: 'parameter-request', requestId,
      nodeId: 4, id, value } });
    assert.equal(worklet.sent.at(-1).accepted, true);
  }
  await worklet.port.onmessage({ data: { type: 'event', nodeId: 4,
    kind: 0, channel: 0, note: 60, velocity: 100, offset: 0 } });
  const stacked = Array.from({ length: 2 }, render).at(-1);
  assert.ok(stacked[0].some((sample, index) => Math.abs(sample - stacked[1][index]) > 0.001));
  assert.ok(stacked[0].some((sample, index) => Math.abs(sample - baseline[0][index]) > 0.001));
});
