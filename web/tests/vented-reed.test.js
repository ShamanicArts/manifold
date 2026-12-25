import test from 'node:test';
import assert from 'node:assert/strict';
import { createInstrument, ventedReed } from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';

const sampleRate = 48000;
function magnitude(x, at, frequency) {
  let c = 0,
    s = 0;
  const count = sampleRate / 5;
  for (let i = 0; i < count; i++) {
    const phase = (2 * Math.PI * frequency * i) / sampleRate;
    c += x[i + at] * Math.cos(phase);
    s += x[i + at] * Math.sin(phase);
  }
  return (2 * Math.hypot(c, s)) / count;
}

test('ventedReed changes register on an unbroken breath and holds no infinite note by default', async () => {
  const d = createInstrument({ id: 'vented', name: 'Vented' });
  const reed = d.add('reed', ventedReed);
  d.connect(reed, d.outputs.audio);
  d.expose('Reed', { vent: reed.parameters.vent, hold: reed.parameters.hold });
  const quiet = await renderDevice(d, { notes: [], seconds: 0.1, sampleRate });
  assert.equal(quiet.stats.peak, 0);
  const { outputs, stats } = await renderDevice(d, {
    sampleRate,
    seconds: 1.6,
    notes: [],
    controls: { hold: 1 },
    automation: [
      { time: 0.5, control: 'vent', value: 0.6 },
      { time: 1, control: 'hold', value: 0 },
    ],
  });
  assert.equal(stats.nanCount + stats.infCount + stats.clippingSamples, 0);
  const x = outputs[0];
  assert.ok(magnitude(x, 14400, 185) > 0.1);
  assert.ok(magnitude(x, 38400, 185) < 0.01);
  assert.ok(magnitude(x, 38400, 555) > 0.1);
  assert.ok(x.subarray(72000).every((v) => v === 0));
});

test('ventedReed follows two independent pitch and gate lanes from a saved voice graph', async () => {
  const d = createInstrument({ id: 'reed-pair', name: 'Reed pair' });
  const voices = d.poly('voices', 2, (v) => {
    const reed = v.add('reed', ventedReed, { level: 0.14 });
    v.connect(v.inputs.gate, reed.inputs.gate);
    v.connect(v.inputs.pitch, reed.inputs.pitchHz);
    v.connect(reed, v.outputs.audio);
  });
  d.chain(d.inputs.midi, voices, d.outputs.audio);
  const notes = [57, 60].map((note) => ({ note, velocity: 115, start: 0.02, duration: 0.55 }));
  const run = (device) => renderDevice(device, { sampleRate, seconds: 1.15, notes });
  const {
    outputs: [left],
  } = await run(d);
  const {
    outputs: [restored],
  } = await run(JSON.parse(d.toProjectJson()));
  assert.ok(magnitude(left, 14400, 220) > 0.025);
  assert.ok(magnitude(left, 14400, 261.626) > 0.025);
  assert.ok(left.subarray(52000).every((v) => v === 0));
  assert.deepEqual(left, restored);
});
