import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createEffect, chorus, reverb, lowPassFilter, limiter, shimmer, gain } from '../../packages/manifold/index.js';
import { renderDevice, compareAudio } from '../../packages/manifold/headless.js';
import { resolveRequiredPackUrls, PACK_MANIFEST } from '../../packages/manifold/pack-manifest.js';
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
      graph: { ...project.signal, patchable: true },
      ioBytes,
      kindCodes: KIND_CODES,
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
