import test from 'node:test';
import assert from 'node:assert/strict';

import {
  attachTelemetryBank,
  createTelemetryBank,
  METER_BASE_WORD,
  METER_MAX_BANDS,
  METER_SLOT_HEADER_WORDS,
  readMeterSlot,
  readTapSlot,
  resetTelemetryBank,
  TAP_BASE_WORD,
  TAP_HALF_FLOATS,
  TAP_META_FLOATS,
  TAP_SLOT_HEADER_WORDS,
} from '../../packages/manifold/sab-telemetry.js';

test('SAB telemetry bank round-trips meter bands and audio-tap snapshots lock-free', () => {
  const main = createTelemetryBank();
  assert.ok(main, 'SharedArrayBuffer telemetry bank created');
  const worklet = attachTelemetryBank(main.buffer);

  // First read claims slot 0 for node 42 and returns null until worklet publishes
  assert.equal(readMeterSlot(main, 42, 4, 100), null);
  assert.equal(Atomics.load(worklet.i32, METER_BASE_WORD), 42);
  assert.equal(Atomics.load(worklet.i32, METER_BASE_WORD + 1), 4);
  assert.equal(Atomics.load(worklet.i32, METER_BASE_WORD + 2), 100);

  // Simulate AudioWorklet writing 4 bands into inactive half (seq = 1)
  const meterHalf = METER_BASE_WORD + METER_SLOT_HEADER_WORDS + (1 & 1) * METER_MAX_BANDS;
  worklet.f32[meterHalf + 0] = 0.25;
  worklet.f32[meterHalf + 1] = 0.5;
  worklet.f32[meterHalf + 2] = 0.75;
  worklet.f32[meterHalf + 3] = 0.9;
  Atomics.store(worklet.i32, METER_BASE_WORD + 3, 1);

  const meters = readMeterSlot(main, 42, 4, 108);
  assert.ok(meters instanceof Float32Array);
  assert.deepEqual([...meters], [0.25, 0.5, 0.75, Math.fround(0.9)]);
  assert.equal(Atomics.load(worklet.i32, METER_BASE_WORD + 2), 108);

  // First tap read claims tap slot 0 for node 21
  assert.equal(readTapSlot(main, 21, 64, 108, 48000), null);
  assert.equal(Atomics.load(worklet.i32, TAP_BASE_WORD), 21);
  assert.equal(Atomics.load(worklet.i32, TAP_BASE_WORD + 1), 64);

  // Simulate AudioWorklet publishing a 64-frame stereo tap + meters
  const tapHalf = TAP_BASE_WORD + TAP_SLOT_HEADER_WORDS + (1 & 1) * TAP_HALF_FLOATS;
  worklet.f32[tapHalf + 0] = 48000;
  worklet.f32[tapHalf + 1] = 0.31;
  worklet.f32[tapHalf + 2] = 0.29;
  worklet.f32[tapHalf + 3] = 0.82;
  worklet.f32[tapHalf + 4] = 0.79;
  worklet.f32[tapHalf + 5] = 0.95;
  worklet.f32[tapHalf + 6] = 64;
  for (let i = 0; i < 64; i++) {
    worklet.f32[tapHalf + TAP_META_FLOATS + i * 2] = i / 64;
    worklet.f32[tapHalf + TAP_META_FLOATS + i * 2 + 1] = -i / 64;
  }
  Atomics.store(worklet.i32, TAP_BASE_WORD + 3, 1);

  const tap = readTapSlot(main, 21, 64, 112, 48000);
  assert.ok(tap);
  assert.equal(tap.sampleRate, 48000);
  assert.equal(tap.left.length, 64);
  assert.equal(tap.right.length, 64);
  assert.ok(Math.abs(tap.rmsL - 0.31) < 1e-5);
  assert.ok(Math.abs(tap.peakR - 0.79) < 1e-5);
  assert.ok(Math.abs(tap.correlation - 0.95) < 1e-5);
  assert.ok(Math.abs(tap.left[32] - 0.5) < 1e-5);
  assert.ok(Math.abs(tap.right[32] + 0.5) < 1e-5);

  // Graph swap resets slots so stale node IDs cannot bleed across publications
  resetTelemetryBank(main);
  assert.equal(readMeterSlot(main, 42, 4, 120), null);
  assert.equal(readTapSlot(main, 21, 64, 120, 48000), null);
});
