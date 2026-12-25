import test from 'node:test';
import { workletGraph } from '../../packages/manifold/graph-host.js';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import {
  createEffect, chorus, reverb, lowPassFilter, limiter, shimmer, gain, threeBandEq, granulator, eq8, fftSpectrum,
} from '../../packages/manifold/index.js';
import { renderDevice, compareAudio } from '../../packages/manifold/headless.js';
import { resolveRequiredPackUrls, packNodeConfig, PACK_MANIFEST } from '../../packages/manifold/pack-manifest.js';
import {
  instantiateManifoldEngine, uploadNodeResource, sendNodeCommand, NODE_RESOURCE,
} from '../../packages/manifold/wasm-bridge.js';
import { lowerDevice } from '../../packages/manifold/device.js';
import { PORT_CATALOG } from '../../packages/manifold/catalog.generated.js';

const KIND_CODES = Object.fromEntries(Object.entries(PORT_CATALOG).map(([k, v]) => [k, v.code]));

test('core-only devices require zero packs; FX devices auto-resolve manifold-fx.wasm', () => {
  const coreOnly = createEffect({ id: 'core-only', name: 'Core Only' });
  const filt = coreOnly.add('filt', lowPassFilter);
  const out = coreOnly.add('out', gain);
  coreOnly.connect(coreOnly.inputs.audio, filt.inputs.audio);
  coreOnly.connect(filt.outputs.out, out.inputs.audio);
  coreOnly.connect(out.outputs.out, coreOnly.outputs.audio);
  assert.deepEqual(resolveRequiredPackUrls(lowerDevice(coreOnly).project.signal), []);

  const withFx = createEffect({ id: 'with-fx', name: 'With FX' });
  const ch = withFx.add('ch', chorus);
  const rev = withFx.add('rev', reverb);
  const lim = withFx.add('lim', limiter);
  withFx.connect(withFx.inputs.audio, ch.inputs.audio);
  withFx.connect(ch.outputs.out, rev.inputs.audio);
  withFx.connect(rev.outputs.out, lim.inputs.audio);
  withFx.connect(lim.outputs.out, withFx.outputs.audio);
  const urls = resolveRequiredPackUrls(lowerDevice(withFx).project.signal);
  assert.equal(urls.length, 1);
  assert.equal(urls[0].href, PACK_MANIFEST['manifold-fx'].url.href);
});

test('headless render auto-loads manifold-fx.wasm dynamically and responds to control changes', async () => {
  const fx = createEffect({ id: 'dyn-fx', name: 'Dynamic FX' });
  const ch = fx.add('chorus', chorus);
  const sh = fx.add('shimmer', shimmer);
  const lim = fx.add('limiter', limiter);
  fx.connect(fx.inputs.audio, ch.inputs.audio);
  fx.connect(ch.outputs.out, sh.inputs.audio);
  fx.connect(sh.outputs.out, lim.inputs.audio);
  fx.connect(lim.outputs.out, fx.outputs.audio);
  fx.control('shimmerMix', sh.parameters.mix, { label: 'Shimmer Mix' });
  fx.control('chorusDepth', ch.parameters.depth, { label: 'Chorus Depth' });

  const dry = await renderDevice(fx, { seconds: 0.4, input: 'chord', controls: { shimmerMix: 0 } });
  const wet = await renderDevice(fx, { seconds: 0.4, input: 'chord', controls: { shimmerMix: 0.85 } });
  assert.equal(dry.stats.nanCount, 0);
  assert.equal(wet.stats.nanCount, 0);
  assert.equal(wet.stats.silent, false);
  const cmp = compareAudio(dry.outputs, wet.outputs, 48000);
  assert.equal(cmp.audibleDifference, true, 'dynamic manifold-fx.wasm shimmer should audibly alter stereo output');
});

test('AudioWorkletProcessor executes dynamic manifold-fx.wasm pack nodes and live parameter updates', async () => {
  const registered = new Map();
  globalThis.sampleRate = 48000;
  globalThis.currentFrame = 0;
  globalThis.AudioWorkletProcessor = class {
    constructor() {
      this.port = {
        messages: [],
        onmessage: null,
        postMessage(msg) { this.messages.push(msg); },
      };
    }
  };
  globalThis.registerProcessor = (name, Ctor) => registered.set(name, Ctor);

  await import(`../../packages/manifold/runtime/worklet-processor.js?dyn=${Date.now()}`);
  const Processor = registered.get('manifold-project');
  assert.ok(Processor);

  const fx = createEffect({ id: 'worklet-dyn-fx', name: 'Worklet Dynamic FX' });
  const rev = fx.add('rev', reverb);
  fx.connect(fx.inputs.audio, rev.inputs.audio);
  fx.connect(rev.outputs.out, fx.outputs.audio);
  fx.control('wet', rev.parameters.wet, { label: 'Wet' });
  const { project } = lowerDevice(fx);

  const worklet = new Processor();
  const coreWasm = readFileSync(new URL('../../packages/manifold/runtime/manifold.wasm', import.meta.url));
  const fxWasm = readFileSync(PACK_MANIFEST['manifold-fx'].url);
  const ioBytes = new TextEncoder().encode(JSON.stringify(project.signal.io));

  await worklet.port.onmessage({
    data: {
      type: 'init',
      wasmBytes: coreWasm.buffer.slice(coreWasm.byteOffset, coreWasm.byteOffset + coreWasm.byteLength),
      nodeModules: [fxWasm.buffer.slice(fxWasm.byteOffset, fxWasm.byteOffset + fxWasm.byteLength)],
      graph: workletGraph({ ...project.signal, patchable: true }),
      ioBytes,
      samples: [],
      sampleBindings: [],
      partials: [],
    },
  });
  assert.ok(worklet.port.messages.some((m) => m.type === 'ready'), 'worklet should become ready with dynamic pack');

  const inL = new Float32Array(128).fill(0);
  const inR = new Float32Array(128).fill(0);
  inL[0] = 0.8;
  inR[0] = 0.8;
  const outL = new Float32Array(128);
  const outR = new Float32Array(128);

  // Feed impulse, then 32 silent blocks (~85 ms) so Freeverb's comb delay lines ring out
  worklet.process([[inL, inR]], [[outL, outR]]);
  globalThis.currentFrame += 128;
  let tailEnergy = 0;
  const zeros = [new Float32Array(128), new Float32Array(128)];
  for (let b = 0; b < 32; b++) {
    worklet.process([zeros], [[outL, outR]]);
    globalThis.currentFrame += 128;
    for (let i = 0; i < 128; i++) tailEnergy += outL[i] * outL[i] + outR[i] * outR[i];
  }
  assert.ok(tailEnergy > 1e-4, `expected reverb tail energy from dynamic manifold-fx.wasm, got ${tailEnergy}`);

  // Live parameter edit over worklet message port reaches dynamic node
  const revNode = project.signal.nodes.find((n) => n.type === 'reverb');
  worklet.port.messages.length = 0;
  await worklet.port.onmessage({
    data: { type: 'parameter-request', requestId: 42, nodeId: revNode.id, id: 4, value: 0.25 },
  });
  const reply = worklet.port.messages.find((m) => m.type === 'parameter-applied' && m.requestId === 42);
  assert.equal(reply?.accepted, true, 'dynamic pack node should accept live worklet parameter updates');
});

const coreWasmBytes = () => readFileSync(new URL('../../packages/manifold/runtime/manifold.wasm', import.meta.url));
const arrayBufferOf = (bytes) => bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);

function loadWorkletProcessor(tag) {
  const registered = new Map();
  globalThis.sampleRate = 48000;
  globalThis.currentFrame = 0;
  globalThis.AudioWorkletProcessor = class {
    constructor() {
      this.port = { messages: [], onmessage: null, postMessage(msg) { this.messages.push(msg); } };
    }
  };
  globalThis.registerProcessor = (name, Ctor) => registered.set(name, Ctor);
  return import(`../../packages/manifold/runtime/worklet-processor.js?${tag}=${Date.now()}`)
    .then(() => registered.get('manifold-project'));
}

test('lean core omits spectral nodes; spectral devices auto-resolve manifold-spectral.wasm and render', async () => {
  const fx = createEffect({ id: 'spectral-fx', name: 'Spectral FX' });
  const tone = fx.add('tone', threeBandEq);
  const eq = fx.add('eq', eq8);
  const fft = fx.add('fft', fftSpectrum);
  fx.connect(fx.inputs.audio, tone.inputs.audio);
  fx.connect(tone.outputs.out, eq.inputs.audio);
  fx.connect(eq.outputs.out, fft.inputs.audio);
  fx.connect(fft.outputs.out, fx.outputs.audio);
  fx.control('highGain', tone.parameters.highGainDb, { label: 'High Gain' });
  const urls = resolveRequiredPackUrls(lowerDevice(fx).project.signal).map((url) => url.href);
  assert.deepEqual(urls, [PACK_MANIFEST['manifold-spectral'].url.href]);

  const dark = await renderDevice(fx, { seconds: 0.3, input: 'chord', controls: { highGain: -18 } });
  const open = await renderDevice(fx, { seconds: 0.3, input: 'chord', controls: { highGain: 12 } });
  assert.equal(open.stats.nanCount, 0);
  assert.equal(open.stats.silent, false);
  assert.equal(compareAudio(dark.outputs, open.outputs, 48000).audibleDifference, true,
    'three-band-eq served by manifold-spectral.wasm should follow its highGain control');

  // Positional constructor args reach pack nodes as named config.
  assert.deepEqual(packNodeConfig({ type: 'spectrum-analyzer', a: 2, b: 0.5 }), { sensitivity: 2, smoothing: 0.5 });
  assert.deepEqual(packNodeConfig({ type: 'allpass', a: 40, config: { maxDelayMs: 10 } }), { maxDelayMs: 10 });
});

test('worklet sample upload reaches a pack-served granulator through the typed resource port', async () => {
  const Processor = await loadWorkletProcessor('granulator');
  const fx = createEffect({ id: 'worklet-granulator', name: 'Worklet Granulator' });
  const grains = fx.add('grains', granulator);
  fx.connect(fx.inputs.audio, grains.inputs.audio);
  fx.connect(grains.outputs.out, fx.outputs.audio);
  const { project } = lowerDevice(fx);
  const grainNode = project.signal.nodes.find((n) => n.type === 'granulator');

  const frames = 9600;
  const stereo = new Float32Array(frames * 2);
  for (let i = 0; i < frames; i++) stereo[i] = stereo[frames + i] = Math.sin(i * 0.05) * 0.5;

  const init = (samples) => ({
    type: 'init',
    wasmBytes: arrayBufferOf(coreWasmBytes()),
    nodeModules: [arrayBufferOf(readFileSync(PACK_MANIFEST['manifold-spectral'].url))],
    graph: workletGraph({ ...project.signal, patchable: true }),
    ioBytes: new TextEncoder().encode(JSON.stringify(project.signal.io)),
    samples,
    sampleBindings: [],
    partials: [],
  });
  const render = (worklet) => {
    const zeros = [new Float32Array(128), new Float32Array(128)];
    const out = [new Float32Array(128), new Float32Array(128)];
    let energy = 0;
    for (let b = 0; b < 40; b++) {
      worklet.process([zeros], [out]);
      globalThis.currentFrame += 128;
      for (let i = 0; i < 128; i++) energy += out[0][i] * out[0][i] + out[1][i] * out[1][i];
    }
    return energy;
  };

  const silent = new Processor();
  await silent.port.onmessage({ data: init([]) });
  assert.ok(silent.port.messages.some((m) => m.type === 'ready'));
  assert.equal(render(silent), 0, 'granulator without a source should be silent');

  const loaded = new Processor();
  await loaded.port.onmessage({ data: init([{ nodeId: grainNode.id, sourceRate: 48000, stereo }]) });
  assert.ok(loaded.port.messages.some((m) => m.type === 'ready'),
    `worklet should accept PCM for the pack granulator: ${JSON.stringify(loaded.port.messages)}`);
  assert.ok(render(loaded) > 1e-3, 'granulator should play PCM delivered through the resource port');
});

test('tape deck lives only in manifold-tape.wasm and runs as a resource/command-driven graph node', async () => {
  const coreExports = WebAssembly.Module.exports(new WebAssembly.Module(coreWasmBytes())).map((e) => e.name);
  assert.deepEqual(coreExports.filter((name) => name.startsWith('manifold_tape_')), []);
  const tapeBytes = readFileSync(PACK_MANIFEST['manifold-tape'].url);
  const tapeExports = WebAssembly.Module.exports(new WebAssembly.Module(tapeBytes)).map((e) => e.name);
  assert.deepEqual(tapeExports.filter((name) => name.startsWith('manifold_tape_')), []);
  assert.ok(tapeExports.includes('manifold_node_receive_resource'));

  const { engine, bridge } = await instantiateManifoldEngine(coreWasmBytes(), [tapeBytes]);
  assert.equal(engine.manifold_graph_begin(3, 2), 1);
  assert.equal(engine.manifold_graph_node(1, KIND_CODES['input.raw'] ?? 0, 0, 0), 1);
  assert.equal(bridge.addCustomNode(2, 'manifold/tape-deck', { tracks: 2 }), true);
  assert.equal(engine.manifold_graph_node(3, KIND_CODES.output ?? 7, 0, 0), 1);
  assert.equal(engine.manifold_graph_edge_ports(1, 0, 2, 0), 1);
  assert.equal(engine.manifold_graph_edge_ports(2, 0, 3, 0), 1);
  assert.equal(engine.manifold_prepare(48000, 128), 1);

  const frames = 96000; // one bar at 120 bpm
  const data = new Float32Array(frames * 2);
  for (let i = 0; i < frames; i++) data[i] = data[frames + i] = Math.sin((i * 2 * Math.PI * 220) / 48000) * 0.5;
  assert.equal(uploadNodeResource(engine, 2, { slot: 1, kind: NODE_RESOURCE.STEREO_PCM, meta: [48000, 1, 1], data }), true);
  assert.equal(uploadNodeResource(engine, 2, { slot: 5, kind: NODE_RESOURCE.STEREO_PCM, meta: [48000, 1, 1], data }), false,
    'out-of-range track slot is rejected');
  assert.equal(sendNodeCommand(engine, 2, 3, [120, 1]), true, 'FINISH_REEL with autoplay');
  assert.equal(engine.manifold_get_node_meter(2, 2), 1, 'transport playing');

  let energy = 0;
  for (let b = 0; b < 40; b++) {
    assert.equal(engine.manifold_process(128), 1);
    const out = new Float32Array(engine.memory.buffer, engine.manifold_output_ptr(), 256);
    for (const v of out) energy += v * v;
  }
  assert.ok(energy > 1, `tape deck reel should play through core manifold.wasm (energy ${energy})`);
  assert.ok(engine.manifold_get_node_meter(2, 4) > 0.9);
  assert.equal(engine.manifold_graph_reset_processing(), 1);
  assert.equal(engine.manifold_get_node_meter(2, 4), 0, 'reset removes flywheel history');
  assert.equal(engine.manifold_get_node_meter(2, 7), 1, 'loaded reel remains available');
  assert.equal(engine.manifold_process(128), 1);
  const expected = 1 - (1 - 0.0045) ** 128 + 0.0022 * Math.sin(2 * Math.PI * 0.52 * 128 / 48000);
  assert.ok(Math.abs(engine.manifold_get_node_meter(2, 4) - expected) < 1e-6,
    'the first live block starts with zero wow phase');
  assert.equal(sendNodeCommand(engine, 2, 2), true, 'PAUSE');
  assert.equal(engine.manifold_get_node_meter(2, 2), 0);
  assert.equal(sendNodeCommand(engine, 2, 999), false, 'unknown opcode is rejected');
});
