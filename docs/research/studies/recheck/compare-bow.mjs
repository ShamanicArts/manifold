// Run from repository root: node compare-bow.mjs /path/to/old-pack.wasm [new-pack.wasm]
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
async function pack(path) {
  const bytes = readFileSync(path);
  console.log('synth', createHash('sha256').update(bytes).digest('hex'));
  return (await WebAssembly.instantiate(bytes, {})).instance.exports;
}
const oldPack = await pack(process.argv[2]);
const newPack = await pack(
  process.argv[3] || 'packages/manifold/runtime/packs/manifold-synth.wasm',
);
function render(api, sr, note, velocity, vib = 0) {
  const id = new TextEncoder().encode('manifold/bowed-string');
  const ptr = api.manifold_node_buffer(id.length);
  new Uint8Array(api.memory.buffer, ptr, id.length).set(id);
  const h = api.manifold_node_create(ptr, id.length, 0, 0, sr, 256);
  assert(h > 0);
  for (const [id, v] of [
    [5, 0.55],
    [7, vib],
  ])
    assert.equal(api.manifold_node_set_parameter(h, id, v), 1);
  api.manifold_node_reset(h);
  api.manifold_node_send_event(h, 0, 0, note, velocity, 0);
  const output = [new Float32Array(sr), new Float32Array(sr)];
  const sizes = [1, 31, 128, 255, 127, 256];
  for (let i = 0, k = 0; i < sr; ) {
    const len = Math.min(sr - i, sizes[k++ % sizes.length]);
    assert.equal(api.manifold_node_process(h, len), 1);
    for (const channel of [0, 1]) {
      const ptr = api.manifold_node_output_ptr(h, 0, channel);
      output[channel].set(new Float32Array(api.memory.buffer, ptr, len), i);
    }
    i += len;
  }
  api.manifold_node_destroy(h);
  for (const ch of output) assert(ch.every(Number.isFinite));
  return output;
}
function measure(x, sr, target) {
  const period = sr / target;
  const stride = Math.floor(sr / 12000);
  const start = Math.floor(sr * 0.5),
    end = Math.floor(sr * 0.9);
  function normalizedCorrelation(lag) {
    let a = 0,
      b = 0,
      c = 0;
    for (let i = start; i < end; i += stride) {
      const u = x[i],
        v = x[i + lag];
      a += u * u;
      b += v * v;
      c += u * v;
    }
    return c / Math.sqrt(a * b);
  }
  let q = -2,
    lag = 0;
  for (let k = Math.floor(0.92 * period); k <= Math.ceil(1.08 * period); k++) {
    const r = normalizedCorrelation(k);
    if (r > q) {
      lag = k;
      q = r;
    }
  }
  const l = normalizedCorrelation(lag - 1),
    r = normalizedCorrelation(lag + 1);
  lag += (0.5 * (l - r)) / (l + r - 2 * q);
  return { q, cents: 1200 * Math.log2(period / lag) };
}
let count = 0,
  unchanged = 0;
for (const sr of [44100, 48000, 96000, 192000]) {
  for (const note of [24, 27, 32, 36, 48, 69, 81]) {
    for (const velocity of [64, 110]) {
      const target = 440 * 2 ** ((note - 69) / 12);
      const old = render(oldPack, sr, note, velocity),
        current = render(newPack, sr, note, velocity);
      const a = measure(old[0], sr, target),
        b = measure(current[0], sr, target);
      assert(a.q > 0.96 && b.q > 0.96);
      if (note <= 36) {
        assert(a.cents > 15);
        assert(Math.abs(b.cents) < 2);
      }
      if (note >= 69) {
        assert.deepEqual(old, current);
        unchanged++;
      }
      count++;
      console.log(sr, note, velocity, a.cents.toFixed(3), b.cents.toFixed(3), b.q.toFixed(4));
    }
  }
  for (const n of [69, 81]) {
    const old = render(oldPack, sr, n, 110, 0.18),
      current = render(newPack, sr, n, 110, 0.18);
    assert.deepEqual(old, current);
    unchanged++;
    count++;
  }
}
console.log({ count, unchanged });
