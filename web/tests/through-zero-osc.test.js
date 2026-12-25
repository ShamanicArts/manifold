import assert from 'node:assert/strict';
import test from 'node:test';
import { createEffect, throughZeroOsc } from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';

const rate = 48000;
const frames = 4800;
const constant = (value) => new Float32Array(frames).fill(value);

async function probe(port, left, right, options) {
  const d = createEffect({ id: 'through-zero-test', name: 'Through zero' });
  const carrier = d.add('carrier', throughZeroOsc, { level: 0.75, ...options });
  d.connect(d.inputs.audio, carrier.inputs[port]);
  d.connect(carrier, d.outputs.audio);
  const saved = JSON.parse(d.toProjectJson());
  const { stats, outputs } = await renderDevice(saved, {
    sampleRate: rate,
    input: [left, right],
    seconds: frames / rate,
  });
  assert.equal(stats.infCount + stats.nanCount, 0);
  return outputs;
}

test('audio FM reverses one channel while positive-only mode holds it', async () => {
  const params = { freqHz: 750, deviationHz: 1500 };
  const [negative, positive] = await probe('fm', constant(-1), constant(0), {
    ...params,
    direction: 'Signed',
  });
  assert.ok(positive[18 + 64 + 16] > 0.74);
  for (let i = 0; i < frames; i++) assert.ok(Math.abs(negative[i] + positive[i]) < 1e-5);
  const [held, other] = await probe('fm', constant(-1), constant(0), {
    ...params,
    direction: 'Forward',
  });
  assert.ok(held.every((v) => v === 0));
  assert.deepEqual(positive, other);
});

test('right PM inversion leaves left untouched in Independent mode and cancels in Mid', async () => {
  const pm = Float32Array.from({ length: frames }, (_, i) => Math.sin(i * 0.173));
  const anti = pm.map((x) => -x);
  const params = { freqHz: 0, pmIndex: Math.PI / 2 };
  const [sameL, sameR] = await probe('pm', pm, pm, params);
  const [antiL, antiR] = await probe('pm', pm, anti, { ...params, pmMode: 'Independent' });
  const [midL, midR] = await probe('pm', pm, anti, { ...params, pmMode: 'Mid' });
  assert.ok(sameL.some((s) => s > 0.7));
  assert.deepEqual(sameL, sameR);
  assert.deepEqual(sameL, antiL);
  assert.ok(antiL.every((v, i) => Math.abs(v + antiR[i]) < 1e-5));
  assert.ok(midL.every((v) => v === 0));
  assert.deepEqual(midL, midR);
});

test('AM and hard sync act on their own samples and channels', async () => {
  const am = constant(-1);
  am.fill(0, 623, 817);
  const [cut, carrier] = await probe('am', am, constant(0), { freqHz: 750, amDepth: 1 });
  assert.ok(cut.subarray(0, 600).every((v) => v === 0));
  assert.deepEqual(cut.subarray(670, 790), carrier.subarray(670, 790));
  assert.ok(cut.subarray(900).every((v) => v === 0));
  const edge = constant(0);
  edge.fill(1, 16);
  const [synced, untouched] = await probe('sync', edge, constant(0), { freqHz: 750 });
  assert.deepEqual(untouched, carrier);
  assert.ok(synced[18 + 64 + 32] > 0.74);
  assert.ok(Math.abs(untouched[18 + 64 + 32]) < 0.001);
});
