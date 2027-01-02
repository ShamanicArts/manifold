// Run with Node 24 and the path to a built manifold-synth.wasm.
// Rows give tail metadata in frames, the attack and one-second release peaks, and a digest of the rendered channel blocks.
import { createHash } from 'node:crypto';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const api = (await WebAssembly.instantiate(readFileSync(process.argv[2]), {})).instance.exports;
const id = new TextEncoder().encode('manifold/bowed-string');
function check(sr, note, position, brightness, body, level, depth, velocity = 115, force = 3.2) {
  const hash = createHash('sha256');
  const ptr = api.manifold_node_buffer(id.length);
  new Uint8Array(api.memory.buffer, ptr, id.length).set(id);
  const h = api.manifold_node_create(ptr, id.length, 0, 0, sr, 256);
  assert(h > 0);
  const factory = api.manifold_node_tail(h) >>> 0;
  for (const [p, x] of [
    [0, 41.203445],
    [1, force],
    [2, 0.55],
    [3, position],
    [4, brightness],
    [5, body],
    [6, 4.1],
    [7, depth],
    [8, level],
  ])
    assert.equal(api.manifold_node_set_parameter(h, p, x), 1);
  const tail = api.manifold_node_tail(h) >>> 0;
  api.manifold_node_reset(h);
  function go(n, both) {
    let peak = 0;
    for (let i = 0; i < n; ) {
      const len = Math.min(128, n - i);
      assert.equal(api.manifold_node_process(h, len), 1);
      for (let ch = 0; ch < 2; ch++) {
        const x = new Float32Array(api.memory.buffer, api.manifold_node_output_ptr(h, 0, ch), len);
        hash.update(x);
        for (let j = 0; j < x.length; j++) peak = Math.max(peak, Math.abs(x[j]));
      }
      i += len;
    }
    assert(Number.isFinite(peak));
    return peak;
  }
  const blocks = (k) => go(Math.round((k * 128 * sr) / 48000));
  api.manifold_node_send_event(h, 0, 3, note, velocity, 0);
  const active = blocks(614);
  api.manifold_node_set_parameter(h, 2, 0.55 + (0.24 * 115) / 127);
  blocks(356);
  api.manifold_node_set_parameter(h, 2, 0.55);
  blocks(473);
  api.manifold_node_send_event(h, 1, 3, note, 0, 0);
  let secs = [];
  for (let i = 0; i < 14; i++) secs.push(go(sr));
  console.log(
    [
      sr,
      note,
      position,
      brightness,
      body,
      level,
      depth,
      velocity,
      force,
      factory,
      tail,
      active,
      ...secs,
      hash.digest('hex'),
    ].join(' '),
  );
  api.manifold_node_destroy(h);
}
console.log(
  'sr note pos bright body level depth velocity force compile tail active ' +
    Array.from({ length: 14 }, (_, i) => 's' + (i + 1)).join(' ') +
    ' sha256',
);
for (const sr of [8000, 48000, 96000]) {
  for (const n of [24, 28, 36, 69]) {
    check(sr, n, 0.14, 0.65, 0, 0.55, 0);
    check(sr, n, 0.05, 1, 1, 1.5, 0, 127);
    check(sr, n, 0.45, 1, 1, 1.5, 0, 127);
    check(sr, n, 0.14, 0.65, 0.55, 0.5, 0.18);
  }
}
