import assert from 'node:assert/strict';
import test from 'node:test';
import { createDynamicEqEngine } from '../../packages/manifold/creative.js';
import { renderDevice } from '../../packages/manifold/headless.js';

const band = {
  freqHz: 2000,
  q: 6,
  thresholdDb: -27,
  ratio: 10,
  kneeDb: 0,
  rangeDb: 18,
  attackMs: 1,
  releaseMs: 20,
};
const tone = (rate, hz, gain) =>
  Float32Array.from({ length: rate / 2 }, (_, i) => gain * Math.sin((2 * Math.PI * hz * i) / rate));
const rms = (a) => Math.sqrt(a.reduce((s, v) => s + v * v, 0) / a.length);
const run = async (d, rate, input, controls = {}) => {
  const x = await renderDevice(d, { input, sampleRate: rate, seconds: 0.5, controls });
  assert.equal(x.stats.nanCount + x.stats.infCount + x.stats.clippingSamples, 0);
  return x.outputs[0];
};
test('dynamic EQ frequency changes retune both the peak and the detector', async () => {
  const a = createDynamicEqEngine({ bands: [{ ...band, freqHz: 200 }] });
  const b = createDynamicEqEngine({ bands: [band] });
  assert.deepEqual(Object.keys(b.inputs), ['audio']);
  const x = tone(48000, 2000, 0.35);
  const moved = await run(a, 48000, [x, x], { band1FreqHz: 2000 });
  const ref = await run(b, 48000, [x, x]);
  assert(rms(ref.slice(-4096)) < 0.08);
  assert(rms(ref.map((v, i) => v - moved[i]).slice(-4096)) < 1e-4);
});
test('external stereo key controls reduction but never reaches the programme bus', async () => {
  for (const rate of [32000, 44100, 48000, 96000]) {
    const eq = createDynamicEqEngine({ externalKey: true, bands: [band] });
    assert.deepEqual(Object.keys(eq.inputs), ['audio', 'key']);
    const x = tone(rate, 2000, 0.2),
      key = tone(rate, 2000, 0.7),
      z = new Float32Array(x.length);
    const muted = await run(eq, rate, [x, x, z, z]);
    const right = await run(eq, rate, [x, x, z, key]);
    const off = tone(rate, 250, 0.2);
    const dry = await run(eq, rate, [off, off, key, key]);
    const empty = await run(eq, rate, [z, z, key, key]);
    const window = (a) => rms(a.slice(-rate / 10));
    assert.equal(rms(empty), 0);
    assert(Math.abs(window(muted) / window(x) - 1) < 0.01);
    assert(window(right) / window(x) < 0.3);
    assert(Math.abs(window(dry) / window(off) - 1) < 0.02);
    // The detector keeps following its key while the programme is silent.
    x.fill(0, 0, rate / 4);
    const resume = await run(eq, rate, [x, x, key, key]);
    assert.equal(rms(resume.slice(0, rate / 4)), 0);
    assert(rms(resume.slice(rate / 4 + 0.005 * rate, rate / 4 + 0.02 * rate)) < 0.045);
  }
});
test('the detector can stay fixed while the bell moves', async () => {
  const opts = { externalKey: true, bands: [{ ...band, detectorHz: 200 }] };
  const x = tone(48000, 2000, 0.2),
    key = tone(48000, 200, 0.6);
  const y = await run(createDynamicEqEngine(opts), 48000, [x, x, key, key]);
  assert(rms(y.slice(-4096)) < 0.045);
  assert.throws(() => createDynamicEqEngine({ externalKey: 'yes' }));
});
