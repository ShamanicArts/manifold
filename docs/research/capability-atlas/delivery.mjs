// Run in repository root or with ATLAS_ROOT set to a comparison checkout.
// Headless JS/Wasm effects and raw installed synth pack. All stimuli synthetic.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
const pkg = pathToFileURL(resolve(process.env.ATLAS_ROOT || '.', 'packages/manifold') + '/');
const { createEffect, foaEncoder, foaBinaural, compressor, noiseGate } = await import(
  new URL('index.js', pkg)
);
const { renderDevice } = await import(new URL('headless.js', pkg));
function fixture() {
  return createEffect({ id: 'check', name: 'Check' });
}
async function render(fx, x, sampleRate) {
  const { outputs } = await renderDevice(fx, {
    input: [x, x],
    seconds: x.length / sampleRate,
    sampleRate,
  });
  assert.ok(
    outputs.length === 2 && outputs.every((a) => a.length === x.length && a.every(Number.isFinite)),
  );
  return outputs;
}
const energy = (x) => x.reduce((a, b) => a + b * b, 0);
for (const sr of [48000, 96000]) {
  const ear = async (az, el) => {
    const fx = fixture();
    const a = fx.add('enc', foaEncoder, {
      azimuth: az,
      elevation: el,
      spread: 0,
      airAbsorption: 0,
      doppler: 0,
    });
    const b = fx.add('ears', foaBinaural);
    fx.connect(fx.inputs.audio, a.inputs.audio);
    fx.connect(a.outputs.foa, b.inputs.foa);
    fx.connect(b.outputs.audio, fx.outputs.audio);
    const x = new Float32Array(sr);
    x[sr / 2] = 0.01;
    const [l, r] = await render(fx, x, sr);
    return Float32Array.from([...l, ...r]);
  };
  for (const [label, [az, el], [az2, el2]] of [
    ['front/rear', [0, 0], [180, 0]],
    ['up/down', [0, 90], [0, -90]],
    ['left/right', [90, 0], [-90, 0]],
  ]) {
    const a = await ear(az, el),
      b = await ear(az2, el2);
    assert.ok(energy(a) > 0 && energy(b) > 0);
    console.log(
      'headless FOA',
      sr,
      label,
      (10 * Math.log10(energy(a.map((x, i) => x - b[i])) / energy(a))).toFixed(4),
      'dB',
    );
  }
  for (const gate of [false, true]) {
    const fx = fixture();
    const a = fx.add(
      'dut',
      gate ? noiseGate : compressor,
      gate
        ? { attackMs: 0.1, releaseMs: 1000, holdMs: 0, thresholdDb: -20, rangeDb: -60, mix: 1 }
        : { attackMs: 0.01, releaseMs: 1000, thresholdDb: -12, ratio: 4, makeupDb: 0, mix: 1 },
    );
    fx.chain(fx.inputs.audio, a, fx.outputs.audio);
    const x = new Float32Array(sr * 2).fill(0.01);
    const split = sr / 4;
    x.fill(1, 0, split);
    const [l] = await render(fx, x, sr);
    const delta = (g) => (gate ? g - 0.001 : -20 * Math.log10(g));
    const start = delta(l[split - 1]);
    assert.ok(start > 0.1);
    const pos = l.subarray(split).findIndex((v, i) => delta(v / x[split + i]) <= start / Math.E);
    assert.ok(pos >= 0);
    console.log(
      'headless',
      gate ? 'gate' : 'compressor',
      sr,
      'start',
      start.toFixed(5),
      'tau ms',
      (((pos + 1) * 1000) / sr).toFixed(3),
    );
  }
}
const {
  instance: { exports: m },
} = await WebAssembly.instantiate(
  readFileSync(new URL('runtime/packs/manifold-synth.wasm', pkg)),
  {},
);
for (const harmonic of [24, 1000]) {
  const name = new TextEncoder().encode('manifold/wavetable-osc');
  const p = m.manifold_node_buffer(name.length);
  new Uint8Array(m.memory.buffer, p, name.length).set(name);
  const h = m.manifold_node_create(p, name.length, 0, 0, 48000, 128);
  assert.ok(h > 0);
  const n = 2048;
  const ptr = m.manifold_node_resource_buffer(2 + n);
  const table = new Float32Array(m.memory.buffer, ptr, 2 + n);
  table.set([1, n]);
  for (let i = 0; i < n; i++) {
    const a = (2 * Math.PI * i) / n;
    table[i + 2] = 0.5 * Math.sin(a) + 0.5 * Math.sin(a * harmonic);
  }
  assert.equal(m.manifold_node_receive_resource(h, 0, 7, 2, n), 1);
  for (const [i, value] of [
    [0, 8],
    [1, 125],
    [2, 0],
    [5, 1],
    [8, 0],
    [10, 1],
  ])
    assert.equal(m.manifold_node_set_parameter(h, i, value), 1);
  m.manifold_node_reset(h);
  const a = new Float32Array(48000);
  for (let i = 0; i < a.length; i += 128) {
    assert.equal(m.manifold_node_process(h, 128), 1);
    const ptr = m.manifold_node_output_ptr(h, 0, 0);
    assert.ok(ptr);
    a.set(new Float32Array(m.memory.buffer, ptr, 128), i);
  }
  // 125 Hz over .5 s is 62.5 cycles. Use a coherent 0.4 s (50 cycles) instead.
  const mag = (k) => {
    let c = 0,
      s = 0;
    for (let i = 28800; i < a.length; i++) {
      const p = (2 * Math.PI * k * i) / 48000;
      c += Math.cos(p) * a[i];
      s += Math.sin(p) * a[i];
    }
    return Math.hypot(c, s) / 9600;
  };
  const main = mag(125),
    fold = mag(3000);
  assert.ok(main > 0.01);
  console.log(
    'pack authored H' + harmonic,
    'H1',
    main.toFixed(5),
    'H24',
    fold.toFixed(7),
    'relative dB',
    (20 * Math.log10(fold / main)).toFixed(3),
  );
  m.manifold_node_destroy(h);
}
