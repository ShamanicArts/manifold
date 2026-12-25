import assert from 'node:assert/strict';
import test from 'node:test';
import {
  createInstrument,
  prepareWavetableMorph,
  wavetableOsc,
} from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';

const tau = 2 * Math.PI;
const cycle = (f, n = 64) => Float32Array.from({ length: n }, (_, i) => f((tau * i) / n));
const sine = cycle(Math.sin);
const inverted = sine.map((v) => -v);
function close(actual, expected) {
  assert.equal(actual.length, expected.length);
  for (let i = 0; i < actual.length; i++) {
    assert.ok(Math.abs(actual[i] - expected[i]) < 1e-5, 'sample ' + i);
  }
}

test('opposing cycles rotate or cancel according to the author’s interpolation choice', () => {
  const original = sine.slice();
  const frames = prepareWavetableMorph(sine, inverted);
  const reverse = prepareWavetableMorph(sine, inverted, { halfTurn: 'negative' });
  const linear = prepareWavetableMorph(sine, inverted, { mode: 'linear', frameCount: 33 });
  assert.equal(frames.length, 33);
  assert.deepEqual(frames[0], original);
  assert.deepEqual(frames.at(-1), inverted);
  close(frames[16], cycle(Math.cos));
  close(
    reverse[16],
    cycle((p) => -Math.cos(p)),
  );
  close(linear[16], new Float32Array(64));
  frames[0][0] = 5;
  assert.deepEqual(sine, original);
});

test('phase wraps along the short arc, retains DC and borrows the audible phase at a birth', () => {
  const first = cycle((p) => 0.2 + Math.cos(p + 0.9 * Math.PI));
  const last = cycle((p) => 0.4 + Math.cos(p - 0.9 * Math.PI) + 0.4 * Math.sin(4 * p - 1));
  const midpoint = prepareWavetableMorph(first, last, { frameCount: 3 })[1];
  close(
    midpoint,
    cycle((p) => 0.3 - Math.cos(p) + 0.2 * Math.sin(4 * p - 1)),
  );
});

test('invalid cycles and ambiguous frame requests fail before authoring', () => {
  assert.throws(() => prepareWavetableMorph(sine, sine.slice(1)), /equal/);
  assert.throws(
    () =>
      prepareWavetableMorph(
        sine,
        sine.map(() => Infinity),
      ),
    /finite/,
  );
  assert.throws(() => prepareWavetableMorph(sine, sine, { frameCount: 257 }), /frameCount/);
  assert.throws(() => prepareWavetableMorph(sine, sine, { mode: 'cubic' }), /mode/);
  assert.throws(() => prepareWavetableMorph(sine, sine, { halfTurn: 'random' }), /halfTurn/);
});

async function play(frames, tablePos) {
  const d = createInstrument({ id: 'morph', name: 'Wavetable morph' });
  const osc = d.add('osc', wavetableOsc, { table: 'Custom', freqHz: 250, tablePos, level: 0.5 });
  osc.wavetable(frames);
  d.connect(osc, d.outputs.audio);
  const saved = JSON.parse(d.toProjectJson());
  const { outputs, stats } = await renderDevice(saved, { seconds: 0.24, sampleRate: 48000 });
  assert.equal(stats.nanCount + stats.infCount, 0);
  return outputs[0].subarray(-4800);
}
function magnitude(x, hz) {
  let re = 0;
  let im = 0;
  for (let i = 0; i < x.length; i++) {
    re += x[i] * Math.cos((tau * hz * i) / 48000);
    im += x[i] * Math.sin((tau * hz * i) / 48000);
  }
  return (2 * Math.hypot(re, im)) / x.length;
}

test('Wasm playback distinguishes phase and waveform midpoints after save/load', async () => {
  const phase = await play(prepareWavetableMorph(sine, inverted), 0.5);
  const endpoints = prepareWavetableMorph(sine, inverted, { mode: 'linear' });
  assert.equal(endpoints.length, 2);
  const linear = await play(endpoints, 0.5);
  const full = await play(endpoints, 0);
  const half = await play(endpoints, 0.25);
  assert.ok(Math.abs(magnitude(half, 250) / magnitude(full, 250) - 0.5) < 0.001);
  assert.ok(magnitude(phase, 250) > 0.2);
  assert.ok(magnitude(linear, 250) < 1e-4);
});

test('custom wavetable reaches the 256th frame and rejects the 257th', async () => {
  const frames = Array.from({ length: 255 }, () => sine);
  frames.push(cycle((p) => Math.sin(3 * p)));
  const last = await play(frames, 1);
  assert.ok(magnitude(last, 750) > 0.2);
  assert.ok(magnitude(last, 250) < 0.001);
  await assert.rejects(play([...frames, sine], 1), /256/);
});
