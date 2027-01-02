// Requires the modulation implementation at 23f02f1. See runtime.md.
import { createEffect, controlValue, gain, lfo } from '../../../packages/manifold/index.js';
import { renderDevice } from '../../../packages/manifold/headless.js';
import assert from 'node:assert/strict';
const fs = 48000;
const n = fs / 2;
const input = [new Float32Array(n).fill(0.125), new Float32Array(n).fill(0.125)];
async function render(routes, split = false, moving = false) {
  const fx = createEffect({ id: 'domain-probe', name: 'Domain probe' });
  if (typeof fx.modRoute !== 'function') {
    throw Error('This probe needs PC-018. Run at 23f02f1 as described in runtime.md.');
  }
  const a = fx.add('a', gain, { level: 1 });
  const b = fx.add('b', gain, { level: 1 });
  fx.chain(fx.inputs.audio, a, b, fx.outputs.audio);
  fx.control('other', b.parameters.level);
  const source = moving
    ? fx.add('source', lfo, { waveform: 'sine', rate: 19 })
    : fx.add('source', controlValue, { value: 1 });
  fx.modSource('cv', source.outputs.out, { bipolar: moving });
  routes.forEach((route, i) =>
    fx.modRoute('cv', a.parameters.level, {
      id: 'r' + i,
      bipolar: moving,
      amount: 0.125,
      ...route,
    }),
  );
  const automation = split ? [{ time: 31 / fs, control: 'other', value: 1 }] : [];
  const result = await renderDevice(fx, { input, sampleRate: fs, seconds: n / fs, automation });
  if (routes[0]?.stereo) console.log('stereo R', result.outputs[1].at(-1) / input[1][0]);
  const out = result.outputs[0];
  assert.ok(out.length === n && out.every(Number.isFinite));
  return out;
}
const two = { min: 0, max: 2 };
const eight = { min: 0, max: 8 };
for (const routes of [
  [two, eight],
  [eight, two],
  [two, two],
  [eight, eight],
  [{ ...eight, stereo: true }],
]) {
  const channel = await render(routes);
  console.log(JSON.stringify(routes), 'settled gain', channel.at(-1) / input[0][0]);
}
for (const routes of [[], [eight]]) {
  const unsplit = await render(routes, false, true);
  const split = await render(routes, true, true);
  const diff = unsplit.map((v, i) => Math.abs(v - split[i]));
  console.log(
    'active routes',
    routes.length,
    'maximum difference',
    Math.max(...diff),
    'first difference',
    diff.findIndex((v) => v > 1e-7),
  );
}
