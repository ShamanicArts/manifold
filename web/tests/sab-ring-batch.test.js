import test from 'node:test';
import assert from 'node:assert/strict';
import {
  SAB_CMD,
  attachSharedControlRing,
  createSharedControlRing,
} from '../../packages/manifold/sab-ring.js';

test('createSharedControlRing setParameters enqueues atomically and rejects partial overflow', () => {
  const ring = createSharedControlRing(16);
  assert.ok(ring);
  assert.equal(ring.capacity, 16);
  assert.equal(ring.freeSlots(), 16);

  const reader = attachSharedControlRing(ring.buffer);

  // Enqueue 10 parameter updates atomically.
  const batch = Array.from({ length: 10 }, (_, i) => ({
    nodeId: 100 + i,
    id: i % 4,
    value: i * 0.25 - 1.0,
  }));
  assert.equal(ring.setParameters(batch), true);
  assert.equal(ring.freeSlots(), 6);

  // Batch of 7 must fail cleanly without writing partial slots (only 6 free).
  const tooBig = Array.from({ length: 7 }, (_, i) => ({
    nodeId: 200 + i,
    id: 0,
    value: 0.5,
  }));
  assert.equal(ring.setParameters(tooBig), false);
  assert.equal(ring.freeSlots(), 6);

  // Drain and verify exact command, nodeId, paramId, and decoded f32 payload.
  const seen = [];
  const count = reader.drain((cmd, nodeId, arg1, arg2) => {
    seen.push({ cmd, nodeId, id: arg1, value: arg2 });
  });
  assert.equal(count, 10);
  assert.equal(ring.freeSlots(), 16);
  for (let i = 0; i < batch.length; i++) {
    assert.equal(seen[i].cmd, SAB_CMD.SET_PARAM);
    assert.equal(seen[i].nodeId, batch[i].nodeId);
    assert.equal(seen[i].id, batch[i].id);
    assert.ok(Math.abs(seen[i].value - batch[i].value) < 1e-6);
  }
});
