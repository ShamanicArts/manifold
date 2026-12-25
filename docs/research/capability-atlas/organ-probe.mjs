// Run with node organ-probe.mjs [path-to-Manifold-root]. No audio files or playback.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = process.argv[2] || fileURLToPath(new URL('../../../', import.meta.url));
const tau = 2 * Math.PI;
const load = async name => {
  const wasm = readFileSync(resolve(root, 'packages/manifold/runtime/packs', 'manifold-' + name + '.wasm'));
  const { instance: { exports: m } } = await WebAssembly.instantiate(wasm, {});
  const n = m.manifold_node_manifest_len(), p = m.manifold_node_buffer(n);
  assert.equal(m.manifold_node_manifest_copy(p, n), n);
  const { nodes } = JSON.parse(new TextDecoder().decode(new Uint8Array(m.memory.buffer, p, n)));
  return (id, sr, init) => {
    const spec = nodes.find(x => x.typeId === 'manifold/' + id);
    assert.ok(spec);
    const t = new TextEncoder().encode(spec.typeId);
    const a = m.manifold_node_buffer(t.length);
    new Uint8Array(m.memory.buffer, a, t.length).set(t);
    const h = m.manifold_node_create(a, t.length, 0, 0, sr, 128);
    assert.ok(h);
    const port = (ports, name, signal) => {
      const i = ports.findIndex(x => x.name === name && x.signal === signal);
      assert.ok(i >= 0);
      return i;
    };
    const out = port(spec.outputs, 'out', 'audio');
    function set(name, value) {
      const q = spec.parameters.find(x => x.name === name);
      assert.ok(q);
      assert.equal(m.manifold_node_set_parameter(h, q.id, value), 1);
    }
    for (const [name, x] of Object.entries(init)) set(name, x);
    m.manifold_node_reset(h);
    return {
      set,
      stereo(name, left, right) {
        const q = spec.parameters.find(x => x.name === name);
        assert.ok(q);
        assert.equal(m.manifold_node_set_parameter_stereo(h, q.id, left, right), 1);
      },
      partials(rev, second, wire) {
        // Two persistent slots. The 125 Hz component is never edited.
        const values = [125, 1, 0, 0, 250, second, 0, 0];
        if (wire) {
          const i = port(spec.inputs, 'partials', 'partials');
          const p = m.manifold_node_input_ptr(h, i, 0);
          assert.ok(p);
          new Float32Array(m.memory.buffer, p, 131).set([rev, 2, 125, ...values]);
        } else {
          const p = m.manifold_node_resource_buffer(9);
          assert.ok(p);
          new Float32Array(m.memory.buffer, p, 9).set([125, ...values]);
          assert.equal(m.manifold_node_receive_resource(h, 0, 2, 1, 8), 1);
        }
      },
      run(n, block, input = null) {
        const y = [new Float32Array(n), new Float32Array(n)];
        for (let offset = 0; offset < n; offset += block) {
          const frames = Math.min(n - offset, block);
          if (input) {
            const i = port(spec.inputs, 'audio', 'audio');
            for (let ch = 0; ch < 2; ch++) {
              const p = m.manifold_node_input_ptr(h, i, ch);
              assert.ok(p);
              const x = new Float32Array(m.memory.buffer, p, frames);
              if (typeof input === 'number') x.fill(input);
              else {
                assert.equal(input, 'impulse');
                x.fill(0);
                if (!offset) x[0] = 0.125;
              }
            }
          }
          assert.equal(m.manifold_node_process(h, frames), 1);
          for (let ch = 0; ch < 2; ch++) {
            const p = m.manifold_node_output_ptr(h, out, ch);
            assert.ok(p);
            y[ch].set(new Float32Array(m.memory.buffer, p, frames), offset);
          }
        }
        for (const v of y) assert.ok(v.every(Number.isFinite));
        return y;
      },
      destroy() { m.manifold_node_destroy(h); },
    };
  };
};

const [synth, spectral, fx] = await Promise.all(['synth', 'spectral', 'fx'].map(load));
const f = n => n.toFixed(6);
function mag(x, hz, sr) {
  let c = 0, s = 0;
  for (let i = 0; i < x.length; i++) {
    const a = tau * hz * i / sr;
    c += x[i] * Math.cos(a);
    s += x[i] * Math.sin(a);
  }
  return 2 * Math.hypot(c, s) / x.length;
}

for (const tablePos of [0, 0.5, 1]) {
  const wt = synth('wavetable-osc', 48000, {table: 3, freqHz: 125, tablePos, unison: 1, phaseRand: 0, level: 1});
  const x = wt.run(48000, 128)[0].subarray(28800); // 50 whole periods.
  const harmonics = [1, 2, 3, 4, 6, 8, 10, 12, 16];
  console.log('HarmonicOrgan position', tablePos, harmonics.map(k => 'H' + k + '=' + f(mag(x, 125 * k, 48000))).join(' '));
  wt.destroy();
}

function edit(sr, block, wire, second) {
  const bank = spectral('sine-bank', sr, {frequency: 125, amplitude: 1, enabled: 1, drive: 0, unison: 1});
  bank.partials(1, 0, wire);
  const warm = bank.run(sr / 4, block)[0]; // Edit at the crest of the 125 Hz sine.
  bank.partials(2, second, wire);
  const x = bank.run(sr / 2, block)[0];
  const tail = x.subarray(sr / 10); // 0.4 s
  const result = [warm.at(-1), x[0], x[0] - warm.at(-1), mag(tail, 125, sr), mag(tail, 250, sr)];
  bank.destroy();
  return result;
}
console.log('edit: sr block input addedGain last first step settled125 settled250');
for (const sr of [48000, 96000]) for (const block of [16, 127, 128]) {
  for (const wire of [true, false]) for (const second of [0, 1]) {
    console.log(sr, block, wire ? 'wire' : 'resource', second, ...edit(sr, block, wire, second).map(f));
  }
}

for (const gap of [0, 96, 192, 384]) {
  const bank = spectral('sine-bank', 48000, {frequency: 125, amplitude: 1, enabled: 1, drive: 0, unison: 1});
  bank.partials(1, 0, true);
  bank.run(12000, 128);
  bank.set('enabled', 0);
  const silent = bank.run(gap, 128)[0];
  assert.ok(silent.every(x => x === 0));
  bank.set('enabled', 1);
  const resume = bank.run(128, 128)[0][0];
  console.log('sine-bank disabled frames', gap, 'first', f(resume), 'uninterrupted ideal', f(Math.cos(tau * gap / 384) / Math.SQRT2));
  bank.destroy();
}

for (const depth of [0, 1]) for (const spread of [0, 1]) {
  const chorus = fx('chorus', 48000, {rateHz: 0.05, depth, voices: 1, spread, feedback: 0, waveform: 0, mix: 1});
  const [l, r] = chorus.run(3072, 128, 'impulse');
  const peakAt = a => a.reduce((p, v, i) => Math.abs(v) > Math.abs(a[p]) ? i : p, 0);
  const d = l.reduce((p, v, i) => Math.max(p, Math.abs(v-r[i])), 0);
  console.log('chorus depth', depth, 'spread', spread, 'L/R peak frames', peakAt(l), peakAt(r), 'max L-R', f(d));
  chorus.destroy();
}

// At depth zero, only delay history should matter. Rate is inaudible.
for (const block of [16, 127, 128]) for (const split of ['never', 'before', 'after']) {
  const c = fx('chorus', 48000, {rateHz: 0.5, depth: 0, voices: 1, spread: 0, feedback: 0, waveform: 0, mix: 1});
  if (split === 'before') c.stereo('rateHz', 0.5, 0.9);
  const pre = c.run(4096, block, 0.2);
  assert.ok(Math.abs(pre[0].at(-1) - pre[1].at(-1)) < 1e-6);
  assert.ok(pre[0].at(-1) > 0.15);
  c.stereo('rateHz', 0.5, split === 'never' ? 0.5 : 0.9);
  const [l,r] = c.run(1536, block, 0.2);
  const err = l.reduce((p,v,i) => Math.max(p, Math.abs(v-r[i])), 0);
  const first = r.findIndex(x => Math.abs(x) > 1e-6);
  console.log('chorus split', split, 'block', block, 'first L/R', f(l[0]), f(r[0]), 'R awake at', first, 'max L-R', f(err));
  c.destroy();
}

// Independent count for the illustrative 61-key map in organ.md.
// These are engineering checks, outside the Manifold renderers above.
const terminals = new Map();
let folded = 0, duplicatePaths = 0, keysWithDuplicates = 0;
for (let key = 0; key < 61; key++) {
  const contacts = [-12, 7, 0, 12, 19, 24, 28, 31, 36].map(offset => {
    let t = key + 13 + offset;
    const nominal = t;
    while (t < 13) t += 12;
    while (t > 91) t -= 12;
    if (t !== nominal) folded++;
    terminals.set(t, (terminals.get(t) || 0) + 1);
    return t;
  });
  if (key === 0 || key === 60) console.log('map key', key, contacts.join(','));
  const extras = 9 - new Set(contacts).size;
  duplicatePaths += extras;
  if (extras) keysWithDuplicates++;
}
console.log('map terminals', terminals.size, 'folded', folded, 'duplicate paths', duplicatePaths,
            'keys with duplicates', keysWithDuplicates, 'max fan-in', Math.max(...terminals.values()));
assert.equal([...terminals.values()].reduce((a,b) => a+b), 61*9);
