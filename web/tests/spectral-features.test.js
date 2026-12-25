import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import { constant, createEffect, modulatedGain, spectralFeatures } from '@shamanicarts/manifold';
import { startEffect } from '@shamanicarts/manifold/browser';
import { withIframeAudioWorklet } from './support/iframe-worklet.js';
import { renderDevice } from '@shamanicarts/manifold/headless';
import { WORKSPACE_TYPES } from '../../packages/manifold/graph.js';
import { resolveRequiredPackIds } from '../../packages/manifold/pack-manifest.js';

const wave = (bin, n) =>
  Float32Array.from(
    { length: n },
    (_, i) => 0.5 * Math.sin((2 * Math.PI * ((i * bin) % 2048)) / 2048),
  );
const offsets = (x) => Array.from(x.keys()).filter((i) => x[i] !== 0);

test('the spectral feature clock survives Device and project lowering, including silent ticks', async () => {
  const spec = WORKSPACE_TYPES['spectral-features'];
  assert.equal(spec.code, 194);
  assert.deepEqual(spec.analysis, {
    window: 'periodic-hann',
    windowFrames: 2048,
    hopFrames: 512,
    firstTickFrame: 2047,
    centerAgeFrames: 1023,
    channelPolicy: 'mean-stereo-power',
  });
  assert.deepEqual(spec.outputNames, [
    'centroidHz',
    'spreadHz',
    'rolloffHz',
    'flatness',
    'flux',
    'valid',
    'tick',
    'crest',
    'novelty',
  ]);
  const input = wave(16, 4800);
  const muted = new Float32Array(input.length);
  const run = async (output, source, minimumRms = 0.0001) => {
    const d = createEffect({ id: 'spectral-check', name: 'Spectral check' });
    const feature = d.add('listen', spectralFeatures, {
      minimumRms,
      rolloff: 0.85,
      fluxThreshold: 1,
    });
    d.connect(d.inputs.audio, feature.inputs.audio);
    const dc = d.add('dc', constant, { value: 0.5 });
    const gain = d.add('show', modulatedGain, { base: 0, depth: 1 });
    d.connect(feature.outputs[output], gain.inputs.cv);
    d.chain(dc, gain, d.outputs.audio);
    const saved = JSON.parse(d.toProjectJson());
    assert.deepEqual(resolveRequiredPackIds(saved.signal), ['manifold-spectral']);
    const opts = { sampleRate: 48000, seconds: 0.1, input: [source, source.map((x) => -x)] };
    const restored = await renderDevice(saved, opts);
    assert.deepEqual(restored.outputs, (await renderDevice(d, opts)).outputs);
    if (output === 'valid') {
      await withIframeAudioWorklet(async ({ ctx, makeSource, renderBlocks }) => {
        const player = await startEffect(d, { input: makeSource(), output: ctx.destination });
        try {
          const { outL } = renderBlocks(36, (left, right, i) => {
            left.set(opts.input[0].subarray(i, i + 128));
            right.set(opts.input[1].subarray(i, i + 128));
          });
          assert.deepEqual(outL, restored.outputs[0].subarray(0, outL.length));
        } finally {
          await player.close();
        }
      });
    }
    return restored.outputs[0];
  };
  const ticks = [2047, 2559, 3071, 3583, 4095, 4607];
  assert.deepEqual(offsets(await run('tick', muted)), ticks);
  assert.deepEqual(offsets(await run('tick', input)), ticks);
  const valid = await run('valid', input);
  assert.equal(
    valid.findIndex((x) => x !== 0),
    2047,
  );
  assert(valid.subarray(2047).every((x) => x === 0.5));
  assert.deepEqual(offsets(await run('valid', input, 0.4)), []);
  assert.deepEqual(offsets(await run('flatness', muted)), []);
});

test('the SIMD spectral module keeps history across arbitrary partitions, and reset starts a new frame', async () => {
  const bytes = await readFile(
    new URL('../../packages/manifold/runtime/packs/manifold-spectral.wasm', import.meta.url),
  );
  const {
    instance: { exports: e },
  } = await WebAssembly.instantiate(bytes);
  const name = Buffer.from('manifold/spectral-features');
  const ptr = e.manifold_node_buffer(name.length);
  new Uint8Array(e.memory.buffer, ptr, name.length).set(name);
  const handle = e.manifold_node_create(ptr, name.length, 0, 0, 48000, 1024);
  assert(handle);
  const size = e.memory.buffer.byteLength;
  const input = Float32Array.from([...wave(16, 4096), ...wave(128, 4096)]);
  const read = (ptr, n) => new Float32Array(e.memory.buffer, ptr, n);
  function run(block) {
    const tracks = Array.from({ length: 9 }, () => new Float32Array(input.length));
    for (let i = 0; i < input.length; i += block) {
      const n = Math.min(block, input.length - i);
      const left = input.subarray(i, i + n);
      read(e.manifold_node_input_ptr(handle, 0, 0), n).set(left);
      read(e.manifold_node_input_ptr(handle, 0, 1), n).set(left.map((v) => -v));
      assert.equal(e.manifold_node_process(handle, n), 1);
      for (const [lane, out] of tracks.entries())
        out.set(read(e.manifold_node_output_ptr(handle, lane, 0), n), i);
    }
    assert.equal(e.memory.buffer.byteLength, size);
    return tracks;
  }
  const ref = run(127);
  assert(Math.abs(ref[0][2047] - 375) < 0.01);
  assert(Math.abs(ref[0][8191] - 3000) < 0.01);
  assert.deepEqual(offsets(ref[8]), [4607]);
  assert(ref[4][4607] > 1);
  for (const n of [1, 64, 128, 257, 512, 1024]) {
    e.manifold_node_reset(handle);
    assert.deepEqual(run(n), ref);
  }
});
