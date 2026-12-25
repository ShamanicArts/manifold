import test from 'node:test';
import assert from 'node:assert/strict';
import {
  createInstrument,
  scannedBank,
  controlValue,
  lfo,
  cvMix,
} from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';

async function probe(position) {
  const d = createInstrument({ id: 'scan', name: 'Moving partial' });
  const bank = d.add('bank', scannedBank, { frequency: 220, smooth: 0, contrast: 1 });
  for (const [target, hz] of [220, 880].entries())
    bank.partials({ target, fundamental: 220, values: [hz, 0.8, 0, 0] });
  if (position === null) {
    const wave = d.add('sweep', lfo, { rate: 2, waveform: 'Sine' });
    const move = d.add('move', cvMix, { input1: 0.5, offset: 0.5 });
    d.connect(wave.outputs.out, move.inputs['in-1']);
    d.connect(move.outputs.out, bank.inputs.position);
  } else {
    const knob = d.add('pos', controlValue, { value: position });
    d.connect(knob.outputs.out, bank.inputs.position);
  }
  d.connect(bank, d.outputs.audio);
  const rendered = await renderDevice(JSON.parse(d.toProjectJson()), {
    sampleRate: 48000,
    seconds: 1,
  });
  assert.equal(rendered.stats.infCount + rendered.stats.nanCount, 0);
  const pcm = rendered.outputs[0];
  return Array.from({ length: 10 }, (_, i) => {
    const span = pcm.subarray(i * 4800, (i + 1) * 4800);
    return span.reduce((n, x, j) => n + Number(j > 0 && x >= 0 && span[j - 1] < 0), 0);
  });
}
test('scannedBank holds, scans and reloads multiple targets through Wasm', async () => {
  for (const [position, crossings] of [
    [0, 22],
    [1, 88],
  ]) {
    const held = await probe(position);
    assert.ok(
      held.slice(1).every((count) => Math.abs(count - crossings) <= 1),
      held.join(','),
    );
  }
  const swept = await probe(null);
  assert.ok(Math.max(...swept) - Math.min(...swept) > 36, swept.join(','));
});
