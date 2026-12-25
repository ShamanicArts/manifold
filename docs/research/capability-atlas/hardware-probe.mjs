// Run node <path>/hardware-probe.mjs from the pinned checkout root.
// Unit probes only. The DC output is diagnostic data, never for monitoring.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { pathToFileURL } from 'node:url';
const { createInstrument, controlValue, sampleHold, cvMath, constant, modulatedGain } =
  await import(pathToFileURL('packages/manifold/index.js'));
const { renderDevice } = await import(pathToFileURL('packages/manifold/headless.js'));
console.log(process.version, createHash('sha256')
  .update(readFileSync('packages/manifold/runtime/manifold.wasm')).digest('hex'));
const sr = 48000, span = 263, count = 128;
// Same scaling as crates/manifold-pack-compose/src/scales.rs::midi_to_cv_1voct.
// Inject every value explicitly to decouple the test from sequence timing.
const automation = Array.from({ length: count }, (_, i) => [
  { time: i * span / sr, control: 'value', value: (i - 60) / 12 },
  { time: i * span / sr, control: 'trigger', value: 0 },
  { time: (i * span + 97) / sr, control: 'trigger', value: 1 },
]).flat();
for (const [mode, factor] of [[0, 1], [0, 6], [1, 6], [2, 1], [2, 6]]) {
  const dev = createInstrument({ id: 'hold-test', name: 'Hold test' });
  const x = dev.add('x', controlValue);
  const t = dev.add('t', controlValue);
  dev.control('value', x.parameters.value, { min: -6, max: 6 });
  dev.control('trigger', t.parameters.value, { min: 0, max: 1 });
  function times(key, port, k) {
    const mul = dev.add(key, cvMath).configure({ operation: 2, constant: k });
    dev.connect(port, mul.inputs.a);
    return mul.outputs.out;
  }
  const hold = dev.add('hold', sampleHold).configure({ mode });
  dev.connect(factor === 1 ? x.outputs.out : times('pack', x.outputs.out, 1 / factor), hold.inputs.cv);
  dev.connect(t.outputs.out, hold.inputs.trigger);
  const held = factor === 1 ? hold.outputs.out : times('unpack', hold.outputs.out, factor);
  const dc = dev.add('dc', constant).configure({ value: 1 });
  const read = dev.add('read', modulatedGain).configure({ base: 1, depth: 0.125 });
  dev.connect(dc.outputs.out, read.inputs.audio);
  dev.connect(held, read.inputs.cv);
  dev.connect(read.outputs.out, dev.outputs.audio);
  const { outputs: [y] } = await renderDevice(JSON.parse(dev.toProjectJson()), {
    seconds: span * count / sr, sampleRate: sr, automation, input: 'silence', notes: [],
  });
  const notes = Array.from({ length: count }, (_, i) => 60 + 96 * (y[i * span + 202] - 1));
  const errors = notes.map((n, i) => 100 * Math.abs(n - i));
  assert.ok(errors.every(Number.isFinite));
  console.log({ mode, factor, missed: errors.filter(v => v > 0.01).length,
    worstCents: Math.max(...errors), endpoints: [notes[0], notes[127]] });
  if (mode !== 2 && factor === 6) assert.ok(Math.max(...errors) < 0.01);
}
