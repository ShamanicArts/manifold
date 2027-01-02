// Exercise the shipped spatial pack without a browser, DAW or graph host.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
const {
  instance: { exports: m },
} = await WebAssembly.instantiate(readFileSync(process.argv[2]));
const prefix = "manifold/foa-decoder";
const bytes = new TextEncoder().encode(prefix + "{}");
function render(layout, block) {
  const ptr = m.manifold_node_buffer(bytes.length);
  new Uint8Array(m.memory.buffer, ptr, bytes.length).set(bytes);
  const h = m.manifold_node_create(
    ptr,
    prefix.length,
    ptr + prefix.length,
    2,
    48000,
    4096,
  );
  assert.ok(h);
  assert.equal(m.manifold_node_set_parameter(h, 0, layout), 1);
  m.manifold_node_reset(h);
  const out = Array.from({ length: 6 }, () => new Float32Array(8194));
  for (let s = 0; s < 8194; s += block) {
    const n = Math.min(block, 8194 - s);
    const input = new Float32Array(
      m.memory.buffer,
      m.manifold_node_input_ptr(h, 0, 0),
      n * 4,
    );
    input.fill(0);
    for (let i = 0; i < n; i++) {
      input[i] = Math.sin((2 * Math.PI * 60 * (i + s)) / 48000);
      input[n + i] = input[i] * 0.6;
      input[3 * n + i] = input[i] * 0.8;
    }
    assert.equal(m.manifold_node_process(h, n), 1);
    for (let i = 0; i < 6; i++) {
      const p = m.manifold_node_output_ptr(h, i >> 1, i & 1);
      assert.ok(p);
      out[i].set(new Float32Array(m.memory.buffer, p, n), s);
    }
  }
  m.manifold_node_destroy(h);
  return out;
}
for (const layout of [3, 4]) {
  const baseline = render(layout, 128);
  for (const block of [2048, 2049, 4096]) {
    const out = render(layout, block);
    const maxima = out.map((x, i) =>
      Math.max(...x.map((v, j) => Math.abs(v - baseline[i][j]))),
    );
    const energy = out.map((x) => x.reduce((e, v) => e + v * v, 0));
    console.log(JSON.stringify({ layout, block, maxima, energy }));
    for (let i = 0; i < 6; i++) {
      const live = i < 4 || layout === 4;
      const dropped =
        process.argv.includes("--baseline") && live && i >= 2 && block > 2048;
      if (dropped) assert.ok(maxima[i] > 0.01);
      else assert.equal(maxima[i], 0);
    }
  }
}
