import test from 'node:test';
import assert from 'node:assert/strict';
import { analyzeLandmarks, slicerCuts } from '../../packages/manifold/analysis.js';
const options = { sourceId: 'piano', revision: 'take-2' };
const left = new Float32Array(25600);
left[5456] = 0.8;
left[18612] = 0.55;
const pcm = [left, left.map((x) => -x)];
const edits = [
  { ...options, id: 'fix', kind: 'slice', originalFrame: 5456, frame: 5311 },
  { ...options, id: 'rim', kind: 'reject', frame: 18612 },
  { ...options, id: 'pulse', kind: 'downbeat', frame: 5290 },
];

test('opposed channels keep the original source frames and become sampler cuts', () => {
  const track = analyzeLandmarks(pcm, 48000, options);
  assert.deepEqual(track.slices, [0, 5456, 18612]);
  assert.equal(track.candidates.length, 2);
  for (const c of track.candidates) {
    assert.ok(c.frame >= c.windowStart && c.frame < c.windowEnd && c.peak > 0.5 && c.scoreDb > 9);
  }
  assert.deepEqual(slicerCuts(track), [
    0,
    Math.fround(5456 / 25600),
    Math.fround(18612 / 25600),
    1,
  ]);
  assert.deepEqual(
    analyzeLandmarks([new Float32Array(25600), left], 48000, options).candidates.map(
      (c) => c.channel,
    ),
    [1, 1],
  );
});
test('move, veto and beat anchor survive JSON, different hops and silent detection', () => {
  const first = analyzeLandmarks(pcm, 48000, { ...options, edits });
  assert.equal(first.candidates.length, 2);
  const saved = JSON.parse(JSON.stringify(first.edits));
  for (const extra of [{}, { hopMs: 3 }, { thresholdDb: 0 }]) {
    const fresh = analyzeLandmarks(pcm, 48000, { ...options, edits: saved, ...extra });
    assert.deepEqual(fresh.slices, [0, 5311]);
    assert.deepEqual(fresh.downbeats, [5290]);
    assert.deepEqual(fresh.edits, saved);
    if (extra.thresholdDb === 0) assert.equal(fresh.candidates.length, 0);
  }
});
test('edits are scoped to one version, with unique identities and real frames', () => {
  for (const invalid of [
    { id: '' },
    { kind: 'beat' },
    { revision: 'take-3' },
    { sourceId: 'drum' },
    { frame: 3.1 },
    { frame: 25600 },
    { originalFrame: -1 },
  ]) {
    assert.throws(() =>
      analyzeLandmarks(pcm, 48000, { ...options, edits: [{ ...edits[0], ...invalid }] }),
    );
  }
  assert.throws(() => analyzeLandmarks(pcm, 48000, { ...options, edits: [edits[0], edits[0]] }));
  assert.throws(() => analyzeLandmarks([Float32Array.of(NaN)], 48000, options));
  assert.throws(() => analyzeLandmarks(pcm, 48000, { ...options, hopMs: 0 }));
});
test('sampler conversion rejects overflow, invalid order and colliding cuts', () => {
  const cuts = (slices, frames = 1000) => slicerCuts({ slices, frames });
  assert.equal(cuts(Array.from({ length: 32 }, (_, i) => i * 10)).length, 33);
  assert.throws(() => cuts(Array.from({ length: 33 }, (_, i) => i)));
  for (const bad of [[3], [0, 1, 1], [0, 1000], [0, 6, 5], [0, -1], []])
    assert.throws(() => cuts(bad));
  assert.throws(() => cuts([0, 999999], 1e6));
});
