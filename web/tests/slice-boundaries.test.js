import test from 'node:test';
import assert from 'node:assert/strict';
import {
  createInstrument,
  sampleSlicer,
  modulatedGain,
  constant,
} from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';

const rate = 48000;
async function stamps(
  lane,
  {
    frames = 4800,
    note = 60,
    speed = 1,
    loopSlice = 0,
    start = 0,
    duration = 0.5,
    seconds = 0.2,
  } = {},
) {
  const d = createInstrument({ id: 'slice-boundaries', name: 'Slice clocks' });
  const slicer = d
    .add('tape', sampleSlicer, { sliceCount: 1, baseNote: 60, speed, loopSlice, oneShot: 0 })
    .sample(new Float32Array(frames * 2), { rate, label: 'silence' });
  const source = d.add('dc', constant, { value: 0.125 });
  const probe = d.add('probe', modulatedGain, { base: 0, depth: 1 });
  d.connect(d.inputs.midi, slicer.inputs.midi);
  d.connect(slicer.outputs[lane], probe.inputs.cv);
  d.chain(source, probe, d.outputs.audio);
  const { outputs, stats } = await renderDevice(JSON.parse(d.toProjectJson()), {
    sampleRate: rate,
    seconds,
    notes: [{ note, start, duration }],
  });
  assert.equal(stats.infCount + stats.nanCount + stats.clippingSamples, 0);
  const hits = [];
  for (let i = 0; i < outputs[0].length; i++)
    if (outputs[0][i] !== 0) hits.push([i, outputs[0][i] * 8]);
  return hits;
}

test('slicer ends arrive on the first sample after each complete region', async () => {
  assert.deepEqual(await stamps('end-forward'), [[4800, 1]]);
  assert.deepEqual(await stamps('end-reverse', { note: 61, speed: 2, start: 21 / rate }), [
    [2421, 1],
  ]);
  assert.deepEqual(await stamps('end-forward', { note: 61 }), []);
  assert.deepEqual(await stamps('wrap-forward'), []);
  assert.deepEqual(await stamps('end-forward', { duration: 0.03 }), []);
});

test('short loops preserve direction, fractional overshoot and exact block boundaries', async () => {
  const seconds = 520 / rate;
  const reverse = { frames: 192, note: 61, speed: 1.5, loopSlice: 1, seconds };
  assert.deepEqual(await stamps('wrap-reverse', reverse), [
    [128, 1],
    [256, 1],
    [384, 1],
    [512, 1],
  ]);
  assert.deepEqual(await stamps('end-reverse', reverse), []);
  assert.deepEqual(await stamps('wrap-forward', reverse), []);
  assert.deepEqual(
    await stamps('wrap-forward', { frames: 100, speed: 1.5, loopSlice: 1, seconds: 220 / rate }),
    [
      [67, 1],
      [134, 1],
      [200, 1],
    ],
  );
});
