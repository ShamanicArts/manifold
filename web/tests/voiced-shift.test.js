import assert from 'node:assert/strict';
import test from 'node:test';
import { createVoicedShiftEngine } from '../../packages/manifold/creative.js';
import { renderDevice } from '../../packages/manifold/headless.js';
const rms = (x) => Math.sqrt(x.reduce((s, v) => s + v * v, 0) / x.length);
function noise(n) {
  let seed = 101,
    prev = 0;
  return Float32Array.from({ length: n }, () => {
    seed = (Math.imul(1664525, seed) + 1013904223) >>> 0;
    const v = seed / 2147483648 - 1,
      d = v - prev;
    prev = v;
    return 0.11 * d;
  });
}
async function output(d, input, sampleRate) {
  const a = await renderDevice(d, {
    sampleRate,
    seconds: input.length / sampleRate,
    notes: [],
    input: [input, input],
  });
  assert.equal(a.stats.nanCount + a.stats.infCount + a.stats.clippingSamples, 0);
  return a.outputs[0];
}
test('unvoiced noise stays dry without a guessed fundamental', async () => {
  const d = createVoicedShiftEngine();
  for (const rate of [44100, 48000, 96000]) {
    const x = noise(rate / 2),
      y = await output(d, x, rate);
    assert.equal(rms(y.map((v, i) => v - x[i])), 0);
  }
});
test('a voiced middle segment shifts up an octave, then lets the fricative through', async () => {
  const d = createVoicedShiftEngine({ pitchSemitones: 12 });
  const rate = 48000;
  const x = noise(rate);
  for (let i = 9600; i < 33600; i++) x[i] = 0.22 * Math.sin((2 * Math.PI * i * 200) / rate);
  const y = await output(JSON.parse(d.toProjectJson()), x, rate);
  const a = y.slice(19200, 31200);
  function amplitude(hz) {
    let c = 0,
      s = 0;
    a.forEach((v, i) => {
      const p = (2 * Math.PI * i * hz) / rate;
      c += v * Math.cos(p);
      s += v * Math.sin(p);
    });
    return (2 * Math.hypot(c, s)) / a.length;
  }
  const tail = rms(y.map((v, i) => v - x[i]).slice(42000));
  assert(
    amplitude(400) > 0.07 && amplitude(400) > amplitude(200) * 3,
    JSON.stringify([amplitude(200), amplitude(400), tail]),
  );
  assert(tail < 1e-5, String(tail));
});

test('unrelated automation splits cannot retime the detector crossfade', async () => {
  const d = createVoicedShiftEngine();
  const rate = 48000,
    n = rate / 2;
  const x = Float32Array.from({ length: n }, (_, i) =>
    i < 16000 ? 0.25 * Math.sin((2 * Math.PI * 220 * i) / rate) : 0,
  );
  const pass = async (size) => {
    const automation = Array.from({ length: Math.floor(n / size) }, (_, i) => ({
      time: (i * size) / rate,
      control: 'threshold',
      value: 0.15,
    }));
    const result = await renderDevice(d, {
      sampleRate: rate,
      seconds: 0.5,
      input: [x, x],
      notes: [],
      automation,
    });
    return result.outputs[0];
  };
  const a = await pass(128),
    b = await pass(17);
  const peak = a.reduce((m, v, i) => Math.max(m, Math.abs(v - b[i])), 0);
  assert(peak < 1e-6, String(peak));
});
