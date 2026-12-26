// Run with Node 24 from a pinned checkout. Detect pulses numerically only.
import { pathToFileURL } from 'node:url';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';
const m = await import(pathToFileURL('packages/manifold/index.js'));
const { renderDevice } = await import(pathToFileURL('packages/manifold/headless.js'));
const binary = readFileSync('packages/manifold/runtime/manifold.wasm');
console.log(process.version, createHash('sha256').update(binary).digest('hex'));
for (const ms of [1, 1.00390625, 1.0078125, 1.015625, 10, 10.00390625]) {
  const d = m.createInstrument({ id: 'pulse-test', name: 'Pulse test' });
  const ramp = d.add('ramp', m.ramp).configure({ durationMs: ms, mode: 2 });
  const dc = d.add('dc', m.constant).configure({ value: 1 });
  const read = d.add('read', m.modulatedGain).configure({ base: 0, depth: 1 });
  d.connect(dc.outputs.out, read.inputs.audio);
  d.connect(ramp.outputs.done, read.inputs.cv);
  d.connect(read.outputs.out, d.outputs.audio);
  const period = ms * 48;
  const target = period * 10000;
  const {
    outputs: [y],
  } = await renderDevice(JSON.parse(d.toProjectJson()), {
    input: 'silence',
    notes: [],
    sampleRate: 48000,
    seconds: (target + 2048) / 48000,
  });
  let count = 0,
    early = 0,
    late = 0,
    final;
  for (let i = 0; i < y.length; i++) {
    if (y[i] > 0.5) {
      ++count;
      const residual = i + 1 - count * period;
      early = Math.min(early, residual);
      late = Math.max(late, residual);
      if (count === 10000) {
        final = i + 1;
        break;
      }
    }
  }
  assert.equal(count, 10000);
  console.log('period', period, 'total', final, 'delta', final - target, 'min', early, 'max', late);
}
