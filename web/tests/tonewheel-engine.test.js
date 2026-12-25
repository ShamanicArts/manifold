import assert from 'node:assert/strict';
import test from 'node:test';

import { createTonewheelEngine, prepareTonewheelMap } from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';

test('61-key foldback retains duplicate paths on independent drawbars', () => {
  const { keys, wheels, stops } = prepareTonewheelMap();
  assert.equal(keys.length, 61);
  assert.equal(stops.length, 9);
  assert.equal(wheels.length, 79);
  assert.deepEqual(keys[0].terminals, [36, 43, 36, 48, 55, 60, 64, 67, 72]);
  assert.deepEqual(keys.at(-1).terminals, [84, 103, 96, 108, 103, 108, 112, 103, 108]);
  let folded = 0;
  let duplicatePaths = 0;
  const uses = new Map();
  for (const { note, terminals } of keys) {
    duplicatePaths += terminals.length - new Set(terminals).size;
    terminals.forEach((terminal, i) => {
      if (terminal !== note + stops[i].semitones) folded++;
      uses.set(terminal, 1 + (uses.get(terminal) ?? 0));
    });
  }
  assert.equal(folded, 60);
  assert.equal(duplicatePaths, 50);
  assert.equal(Math.max(...uses.values()), 14);
});

test('map rejects impossible fold bounds, reversed manuals and invalid stops', () => {
  assert.throws(() => prepareTonewheelMap({ lowWheel: 30, highWheel: 40 }), /highWheel/);
  assert.throws(() => prepareTonewheelMap({ highNote: 35 }), /highNote/);
  assert.throws(() => prepareTonewheelMap({ stops: [] }), /stops/);
  assert.throws(() => prepareTonewheelMap({ stops: [{ semitones: 2.5 }] }), /semitones/);
  assert.throws(() => prepareTonewheelMap({ stops: [{ semitones: 0, gain: NaN }] }), /gain/);
  assert.throws(() => createTonewheelEngine({ attack: -1 }), /attack/);
});

// Project an integer number of cycles against absolute time to check both
// magnitude and phase in the presence of the 220 and 880 Hz neighbours.
function component(x, sampleRate, at) {
  const first = Math.round(at * sampleRate);
  const length = sampleRate / 10;
  let re = 0;
  let im = 0;
  for (let i = first; i < first + length; i++) {
    const phase = (2 * Math.PI * 440 * i) / sampleRate;
    re += x[i] * Math.cos(phase);
    im += x[i] * Math.sin(phase);
  }
  return { re: (2 * re) / length, im: (2 * im) / length };
}

test('4′ and 8′ contacts double the shared wheel and keep phase through lift, re-strike and silence', async () => {
  const dev = createTonewheelEngine({
    lowNote: 57,
    highNote: 69,
    stops: [{ semitones: 0 }, { semitones: 12 }],
  });
  const saved = JSON.parse(dev.toProjectJson());
  assert.equal(saved.signal.nodes.filter((n) => n.type === 'oscillator').length, 25);
  const notes = [
    { note: 57, velocity: 108, start: 0.02, duration: 0.8 },
    // Deliberately strike the second key half a cycle late.
    { note: 69, velocity: 88, start: 0.22 + 0.5 / 440, duration: 0.18 },
    { note: 69, velocity: 127, start: 0.62, duration: 0.4 },
    { note: 57, velocity: 90, start: 1.234, duration: 0.15 },
  ];
  for (const sampleRate of [44100, 48000, 96000]) {
    const {
      outputs: [x],
    } = await renderDevice(saved, { sampleRate, seconds: 1.5, notes });
    const reference = component(x, sampleRate, 0.06);
    const magnitude = Math.hypot(reference.re, reference.im);
    assert.ok(magnitude > 0.01);
    for (const [at, multiple] of [
      [0.26, 2],
      [0.46, 1],
      [0.66, 2],
      [0.86, 1],
      [1.08, 0],
      [1.26, 1],
    ]) {
      const actual = component(x, sampleRate, at);
      const error = Math.hypot(
        actual.re - multiple * reference.re,
        actual.im - multiple * reference.im,
      );
      assert.ok(error < magnitude * 0.002, `${sampleRate} Hz at ${at}s error=${error / magnitude}`);
    }
  }
});

test('two stops folded onto the same key tap add separately and can be muted', async () => {
  const dev = createTonewheelEngine({
    lowNote: 36,
    highNote: 36,
    stops: [
      { semitones: -12, gain: 0 },
      { semitones: 0, gain: 0 },
    ],
  });
  const notes = [
    { note: 35, velocity: 127, start: 0, duration: 0.4 },
    { note: 36, velocity: 100, start: 0.1, duration: 0.2 },
  ];
  const render = async (a, b) =>
    (
      await renderDevice(dev, {
        sampleRate: 48000,
        seconds: 0.4,
        notes,
        controls: { drawbar1: a, drawbar2: b },
      })
    ).outputs[0];
  const single = await render(1, 0);
  const other = await render(0, 1);
  const both = await render(1, 1);
  const off = await render(0, 0);
  assert.ok(single.subarray(0, 4700).every((x) => x === 0));
  assert.ok(single.some((x) => x > 0.01));
  assert.ok(off.every((x) => x === 0));
  for (let i = 0; i < single.length; i++) {
    assert.equal(single[i], other[i]);
    assert.ok(Math.abs(both[i] - 2 * single[i]) < 1e-6);
  }
});
