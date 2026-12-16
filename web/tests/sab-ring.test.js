import test from 'node:test';
import assert from 'node:assert/strict';
import {
  SAB_CMD,
  attachSharedControlRing,
  createSharedControlRing,
} from '../../packages/manifold/sab-ring.js';

test('SharedArrayBuffer SPSC ring delivers 50k zero-alloc param, MIDI, and meter updates cleanly', () => {
  const ring = createSharedControlRing(512);
  assert.ok(ring && ring.buffer instanceof SharedArrayBuffer);
  const reader = attachSharedControlRing(ring.buffer);

  let paramsSeen = 0;
  let notesSeen = 0;
  let lastParamVal = 0;
  const totalBatches = 200;
  const perBatch = 250; // 50,000 messages total

  for (let b = 0; b < totalBatches; b++) {
    for (let i = 0; i < perBatch; i++) {
      if (i % 5 === 0) {
        assert.equal(ring.noteOn(4, 1, 60 + (i % 12), 110), true);
      } else {
        assert.equal(ring.setParameter(6, 1, (b * perBatch + i) * 0.001), true);
      }
    }
    const drained = reader.drain((cmd, _node, _a1, a2) => {
      if (cmd === SAB_CMD.SET_PARAM) {
        paramsSeen++;
        lastParamVal = a2;
      } else if (cmd === SAB_CMD.NOTE_ON) {
        notesSeen++;
      }
    });
    assert.equal(drained, perBatch);
  }

  reader.writeMeters(0.25, 0.75, 276);
  const meters = ring.readMeters();
  assert.equal(paramsSeen + notesSeen, totalBatches * perBatch);
  assert.equal(meters.processedCount, totalBatches * perBatch);
  assert.equal(meters.droppedCount, 0);
  assert.ok(Math.abs(lastParamVal - 49.999) < 1e-3);
  assert.ok(Math.abs(meters.rms - 0.25) < 1e-6);
  assert.ok(Math.abs(meters.peak - 0.75) < 1e-6);
  assert.equal(meters.latencySamples, 276);
});
