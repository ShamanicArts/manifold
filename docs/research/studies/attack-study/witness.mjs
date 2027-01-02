// Compare the measured baseline with the same fixtures after the EOF change.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const json = (name) => JSON.parse(readFileSync(new URL(name, import.meta.url), 'utf8'));
const before = json('before.json');
const after = json('results.json');
const first = before.edge.stretch;
const last = after.edge.stretch;
assert.ok(first.firstTail >= 0 && first.last512Rms > 0.1);
assert.equal(last.firstTail, -1);
assert.ok(last.afterStartupPeak < 1e-6);
assert.equal(last.first512Rms, first.first512Rms);
for (const mode of ['locked', 'narrow', 'mapped'])
  assert.ok(after.edge[mode].afterStartupPeak < 1e-6);
for (const report of ['attacks', 'onsets', 'bodyOffsets', 'stereo'])
  assert.deepEqual(after[report], before[report]);
assert.equal(after.attacks.mix.split.doubled + after.attacks.mix.split.missed, 0);
console.log('Last-hop RMS error', first.last512Rms, '→', last.last512Rms);
console.log('Attack, onset, and stereo scores matched across both runs.');
