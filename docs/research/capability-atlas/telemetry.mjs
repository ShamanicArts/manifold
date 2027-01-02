// Probe real slot claim/read functions and the actual worklet publisher.
// Supply deterministic data in place of Wasm. No browser or audio output.
import assert from 'node:assert/strict';
import * as bankApi from '../../../packages/manifold/sab-telemetry.js';

globalThis.AudioWorkletProcessor = class {};
let worklet;
globalThis.registerProcessor = (name, constructor) => {
  if (name === 'manifold-prepared-graph') worklet = constructor.prototype;
};
await import('../../../packages/manifold/prepared-processor.js');
const bank = bankApi.createTelemetryBank();
const taps = [];
const processor = Object.assign(Object.create(worklet), {
  telemetryI32: bank.i32,
  telemetryF32: bank.f32,
  wasm: {
    manifold_prepared_node_meter: (_, id) => id,
    manifold_prepared_resource_export: (_, id) => {
      taps.push(id);
      return id === 900 ? 1 : 0;
    },
    manifold_prepared_resource_export_ptr: () => 0,
    manifold_prepared_resource_export_meta_len: () => 1,
    manifold_prepared_resource_export_data_len: () => 32,
  },
  syncMem: () => Float32Array.of(48000, ...Array(32).fill(0.125)),
});
function exercise(base) {
  const ids = Array.from({ length: bankApi.METER_SLOT_COUNT }, (_, i) => base + i);
  const read = (id) => bankApi.readMeterSlot(bank, id, 1, 4)?.[0];
  const tap = () => bankApi.readTapSlot(bank, 900, 16, 4);
  ids.forEach((id) => assert.equal(read(id), undefined));
  assert.equal(tap(), null);
  taps.length = 0;
  processor.publishTelemetry({ handle: 1 }, 4);
  const correct = ids.filter((id) => read(id) === id).length;
  const tapReady = Boolean(tap());
  console.log({ base, correct, requested: ids.length, exportedNodeIds: [...taps], tapReady });
  if (process.argv.includes('--strict')) {
    assert.equal(correct, ids.length);
    assert.deepEqual(taps, [900]);
    assert.ok(tapReady);
  }
}
exercise(100);
bankApi.resetTelemetryBank(bank);
exercise(200);
