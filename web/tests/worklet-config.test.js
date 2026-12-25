import assert from 'node:assert/strict';
import test from 'node:test';
import { createEffect, delayTap } from '../../packages/manifold/index.js';
import { startEffect } from '../../packages/manifold/browser.js';
import { workletGraph } from '../../packages/manifold/graph-host.js';
import { renderDevice } from '../../packages/manifold/headless.js';
import { PACK_CONSTRUCTOR_ARGS } from '../../packages/manifold/pack-manifest.js';
import { withIframeAudioWorklet } from './support/iframe-worklet.js';

test('every dynamic constructor reaches the worklet as named configuration', () => {
  for (const [type, fields] of Object.entries(PACK_CONSTRUCTOR_ARGS)) {
    const node = Object.freeze({ type, id: 4, a: 4, b: 0 });
    const [prepared] = workletGraph({ nodes: [node] }).nodes;
    const expected = Object.fromEntries(fields.map((field, i) => [field, [4, 0][i]]));
    assert.deepEqual(prepared.config, expected, type);
    assert.equal(node.config, undefined);
  }
  const custom = { type: 'vendor/filter', customSpec: {}, config: { drive: 1 } };
  const signal = {
    nodes: [
      { id: 4, type: 'delay-tap', a: 50, config: { maxDelayMs: 100 } },
      { id: 5, type: 'phase-vocoder' },
      custom,
    ],
    initialParameters: [{ nodeId: 5, id: 4, value: 12 }],
  };
  const [tap, vocoder, unchanged] = workletGraph(signal).nodes;
  assert.deepEqual(tap.config, { maxDelayMs: 100 });
  assert.deepEqual(vocoder.config, { fftOrder: 12 });
  assert.equal(unchanged, custom);
});

test('non-isolated delay taps use the authored ring size at both short and long capacities', async () => {
  const sampleRate = 48000;
  const seconds = 4;
  const impulse = 9600;
  const pcm = new Float32Array(sampleRate * seconds);
  pcm[impulse] = 0.5;
  const peakFrame = (out) => {
    let peak = 0;
    for (let i = 1; i < out.length; i++) if (Math.abs(out[i]) > Math.abs(out[peak])) peak = i;
    assert.ok(out[peak] > 0.4, 'impulse must be audible');
    return peak - impulse;
  };
  // The factory default is 2 s. A larger ring must preserve a 3.5 s tap.
  // A legacy request over a short ring must clamp exactly as it does headlessly.
  for (const [maxDelayMs, delayMs] of [
    [4000, 3500],
    [300, 2000],
  ]) {
    const fx = createEffect({ id: 'delay-config', name: 'Configured delay' });
    const tap = fx.add('tap', delayTap, { config: { maxDelayMs }, delayMs, smoothMs: 0.1, mix: 1 });
    fx.chain(fx.inputs.audio, tap, fx.outputs.audio);
    const reference = await renderDevice(fx, { input: [pcm, pcm], sampleRate, seconds });
    const expected = peakFrame(reference.outputs[0]);
    if (delayMs <= maxDelayMs) assert.equal(expected, delayMs * 48);
    else assert.ok(expected > 0 && expected < delayMs * 48);
    await withIframeAudioWorklet(async ({ ctx, makeSource, renderBlocks }) => {
      const player = await startEffect(fx, { input: makeSource(), output: ctx.destination });
      try {
        const { outL, outR } = renderBlocks(pcm.length / 128, (left, right, at) => {
          left.set(pcm.subarray(at, at + 128));
          right.set(left);
        });
        assert.equal(peakFrame(outL), expected);
        assert.equal(peakFrame(outR), expected);
      } finally {
        await player.close();
      }
    });
  }
});
