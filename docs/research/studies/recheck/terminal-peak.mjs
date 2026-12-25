// Run from a Manifold checkout. Pass --baseline to record pre-fix failures.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const path = 'packages/manifold/runtime/packs/manifold-daw.wasm';
const { instance } = await WebAssembly.instantiate(readFileSync(path), {});
const m = instance.exports;
const id = new TextEncoder().encode('manifold/loudness-meter');
const view = (p, n) => {
  assert.ok(p > 0);
  return new Float32Array(m.memory.buffer, p, n);
};
let cases = 0, missed = 0, lowest = 0;
for (const rate of [44100, 48000, 96000, 192000]) {
  const ptr = m.manifold_node_buffer(id.length);
  new Uint8Array(m.memory.buffer, ptr, id.length).set(id);
  const h = m.manifold_node_create(ptr, id.length, 0, 0, rate, 256);
  assert.ok(h > 0);
  for (const n of [1, 2, 5, 6, 7, 31, 127, 128, 129, 255]) {
    for (const side of [0, 1]) {
      for (let back = 0; back < Math.min(n, 12); back++) {
        m.manifold_node_reset(h);
        for (const ch of [0, 1]) {
          const x = view(m.manifold_node_input_ptr(h, 0, ch), n);
          x.fill(0);
          if (ch === side) x[n - 1 - back] = -0.75;
        }
        assert.equal(m.manifold_node_process(h, n), 1);
        for (const ch of [0, 1]) {
          const y = view(m.manifold_node_output_ptr(h, 0, ch), n);
          for (let i = 0; i < n; i++)
            assert.equal(y[i], i === n - 1 - back && ch === side ? -0.75 : 0);
        }
        assert.equal(m.manifold_node_meter(h, 5 + side), 0.75);
        const db = m.manifold_node_meter(h, 3);
        assert.ok(Number.isFinite(db));
        if (Math.abs(db - 20 * Math.log10(0.75)) > 1e-5) missed++;
        lowest = Math.min(lowest, db);
        cases++;
      }
    }
  }
  m.manifold_node_destroy(h);
}
console.log({ cases, missed, lowest });
if (!process.argv.includes('--baseline')) assert.equal(missed, 0);
