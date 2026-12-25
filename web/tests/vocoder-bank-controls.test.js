import assert from 'node:assert/strict';
import test from 'node:test';
import { createVocoderEngine } from '../../packages/manifold/creative.js';
import { renderDevice } from '../../packages/manifold/headless.js';

const rate = 48000;
const frames = 16384;
const rms = (a) => Math.sqrt(a.reduce((s, v) => s + v * v, 0) / a.length);
const sine = (hz) =>
  Float32Array.from({ length: frames }, (_, i) => 0.25 * Math.sin((2 * Math.PI * hz * i) / rate));
const render = async (device, controls, modHz = 4000, carrierHz = 4000) => {
  const carrier = sine(carrierHz);
  const mod = sine(modHz);
  mod.fill(0, frames / 2);
  const a = await renderDevice(device, {
    sampleRate: rate,
    seconds: frames / rate,
    input: [carrier, carrier, mod, mod],
    controls,
  });
  assert.equal(a.stats.nanCount + a.stats.infCount + a.stats.clippingSamples, 0);
  return a.outputs[0];
};
const options = {
  bands: 4,
  lowHz: 125,
  highHz: 4000,
  mix: 1,
  sibilanceLevel: 0,
  attackMs: 1,
  releaseMs: 25,
  q: 4,
  sensitivity: 1,
};
test('vocoder controls reach the highest band with the sibilance return disabled', async () => {
  const dev = createVocoderEngine(options);
  const ref = await render(dev, {});
  const soft = await render(dev, { sensitivity: 0.1 });
  const slow = await render(dev, { attackMs: 320 });
  const tail = await render(dev, { releaseMs: 440 });
  const wide = await render(dev, { bandQ: 0.6 }, 3050, 3050);
  const narrow = await render(dev, { bandQ: 18 }, 3050, 3050);
  assert(rms(ref.slice(1024, 4096)) > 0.01);
  // Let the control-value interpolation settle before comparing the gain ratio.
  assert(
    Math.abs(rms(soft.slice(4096, 8192)) / rms(ref.slice(4096, 8192)) - 0.1) < 0.005,
    'sensitivity',
  );
  assert(rms(slow.slice(0, 1024)) < rms(ref.slice(0, 1024)) * 0.5, 'attack');
  assert(rms(tail.slice(-2048)) > rms(ref.slice(-2048)) * 3, 'release');
  assert(rms(wide) > rms(narrow) * 3, 'band Q');
});
test('vocoder bank controls agree with constructor values and retain ranges', async () => {
  const controls = { sensitivity: 1.5, attackMs: 9, releaseMs: 180, bandQ: 2 };
  for (const bands of [2, 8, 16]) {
    const init = { ...options, bands };
    const d = createVocoderEngine(init);
    const changed = await render(d, controls, 3800, 3400);
    const prepared = await render(
      createVocoderEngine({ ...init, ...controls, q: controls.bandQ }),
      {},
      3800,
      3400,
    );
    // During the attack the automated controls slew from the original defaults.
    // Compare the settled detector tail to within 0.1% of reference RMS.
    assert(
      rms(changed.map((x, i) => x - prepared[i]).slice(8192)) < 0.001 * rms(prepared.slice(8192)),
    );
    assert.deepEqual(
      Object.keys(controls).map((k) => [d.controls[k].min, d.controls[k].max]),
      [
        [0.01, 16],
        [0.01, 500],
        [0.1, 5000],
        [0.1, 24],
      ],
    );
  }
});
