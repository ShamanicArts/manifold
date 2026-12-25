import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import {
  audio,
  createDevice,
  createEffect,
  linearBlend,
  spectralMask,
} from '@shamanicarts/manifold';
import { startEffect } from '@shamanicarts/manifold/browser';
import { renderDevice } from '@shamanicarts/manifold/headless';
import { WORKSPACE_TYPES } from '../../packages/manifold/graph.js';
import { resolveRequiredPackIds } from '../../packages/manifold/pack-manifest.js';
import { withIframeAudioWorklet } from './support/iframe-worklet.js';

const n = 12288;
const silence = new Float32Array(n);
const wave = (bin) =>
  Float32Array.from(
    { length: n },
    (_, i) => 0.2 * Math.sin((2 * Math.PI * ((i * bin) % 2048)) / 2048),
  );
const rms = (a) => Math.sqrt(a.reduce((s, x) => s + x * x, 0) / a.length);
const probe = (y, bin) => {
  const x = wave(bin);
  let dot = 0;
  for (let i = 4096; i < y.length; i++) dot += y[i] * x[i];
  return dot / ((n - 4096) * 0.02);
};

function keyed(params = {}) {
  const d = createDevice({ id: 'spectral-check', name: 'Spectral mask' });
  d.input('audio', audio.stereo);
  d.input('key', audio.stereo);
  d.output('audio', audio.stereo);
  const mask = d.add('mask', spectralMask, params);
  d.connect(d.inputs.audio, mask.inputs.audio);
  d.connect(d.inputs.key, mask.inputs.key);
  d.connect(mask.outputs.out, d.outputs.audio);
  return d;
}

async function play(d, input, sampleRate = 48000) {
  const { outputs, stats } = await renderDevice(d, { sampleRate, seconds: n / sampleRate, input });
  assert.equal(stats.infCount + stats.nanCount + stats.clippingSamples, 0);
  return outputs;
}

test('a stereo key selects the overlapping member of two nearby tones without bleeding into the programme', async () => {
  const a = wave(40),
    b = wave(48);
  const both = a.map((v, i) => v + b[i]);
  const anti = both.map((v) => -v);
  const d = keyed();
  const saved = JSON.parse(d.toProjectJson());
  assert.equal(WORKSPACE_TYPES['spectral-mask'].code, 195);
  assert.deepEqual(resolveRequiredPackIds(saved.signal), ['manifold-spectral']);
  for (const [key, cut, keep] of [
    [a, 40, 48],
    [b, 48, 40],
  ]) {
    const input = [both, anti, key, key.map((v) => -v)];
    const [left, right] = await play(d, input);
    assert.deepEqual([left, right], await play(saved, input));
    assert(Math.abs(probe(left, cut) - 1 / 32) < 0.001);
    assert(Math.abs(probe(left, keep) - 1) < 0.001);
    assert(rms(left.map((x, i) => x + right[i])) < 1e-6);
    const [oneEar] = await play(saved, [both, anti, silence, key]);
    assert(Math.abs(probe(oneEar, cut) - 1 / 16.5) < 0.001);
  }
  const [empty] = await play(saved, [silence, silence, a, b]);
  assert.equal(rms(empty), 0);
  const [floor] = await play(keyed({ floorDb: -6 }), [both, anti, a, a]);
  assert(Math.abs(probe(floor, 40) - 10 ** (-6 / 20)) < 0.001);
  const [mixed] = await play(keyed({ amount: 0.5, strength: 3 }), [both, anti, a, a]);
  assert(Math.abs(probe(mixed, 40) - 0.625) < 0.001);
});

test('unkeyed and neutral masks null against delayed dry at different sample rates', async () => {
  const x = wave(20);
  x[0] = 0.75;
  const delayed = new Float32Array(n);
  delayed.set(x.subarray(0, n - 2048), 2048);
  for (const rate of [44100, 48000, 96000]) {
    for (const [params, key] of [
      [{}, silence],
      [{ amount: 0 }, x],
      [{ strength: 0 }, x],
      [{ floorDb: 0 }, x],
    ]) {
      const [y] = await play(keyed(params), [x, x, key, key], rate);
      assert.equal(
        y.findIndex((v) => Math.abs(v) > 0.3),
        2048,
      );
      assert(rms(y.map((v, i) => v - delayed[i])) < 1e-6);
    }
  }
});

test('iframe and offline graph delay compensation align dry and masked paths at the module latency', async () => {
  const fx = createEffect({ id: 'mask-latency', name: 'Mask latency' });
  const mask = fx.add('mask', spectralMask);
  const blend = fx.add('blend', linearBlend, { mix: 0.5 });
  fx.connect(fx.inputs.audio, mask.inputs.audio);
  fx.connect(fx.inputs.audio, blend.inputs.a);
  fx.connect(mask.outputs.out, blend.inputs.b);
  fx.connect(blend.outputs.out, fx.outputs.audio);
  const x = new Float32Array(n);
  x[4099] = 0.75;
  const check = (y) => {
    assert(Math.abs(y[4099 + 2048] - 0.75) < 1e-5);
    assert(y.every((v, i) => i === 4099 + 2048 || Math.abs(v) < 1e-5));
  };
  check((await play(fx, [x, x]))[0]);
  await withIframeAudioWorklet(async ({ ctx, makeSource, renderBlocks }) => {
    const player = await startEffect(fx, { input: makeSource(), output: ctx.destination });
    try {
      const { outL } = renderBlocks(n / 128, (left, right, i) => {
        left.set(x.subarray(i, i + 128));
        right.set(left);
      });
      check(outL);
    } finally {
      await player.close();
    }
  });
});

test('the published spectral module reports its actual latency and conservative drain time', async () => {
  const bytes = await readFile(
    new URL('../../packages/manifold/runtime/packs/manifold-spectral.wasm', import.meta.url),
  );
  const {
    instance: { exports: e },
  } = await WebAssembly.instantiate(bytes);
  const name = Buffer.from('manifold/spectral-mask');
  const ptr = e.manifold_node_buffer(name.length);
  new Uint8Array(e.memory.buffer, ptr, name.length).set(name);
  const handle = e.manifold_node_create(ptr, name.length, 0, 0, 48000, 127);
  assert(handle);
  assert.equal(e.manifold_node_latency(handle), 2048);
  assert.equal(e.manifold_node_tail(handle), 4096);
  assert.equal(e.manifold_node_set_parameter(handle, 0, 0), 1);
  assert.equal(e.manifold_node_latency(handle), 2048);
});
