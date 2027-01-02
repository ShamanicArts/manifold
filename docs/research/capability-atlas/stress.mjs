// Offline finite-output sweep of the packaged modules. Do not route these amplitudes to a device.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
const pkg = pathToFileURL(resolve(process.env.ATLAS_ROOT || '.', 'packages/manifold') + '/');
const { PACK_MANIFEST, packNodeConfig } = await import(new URL('pack-manifest.js', pkg));
const { PORT_CATALOG } = await import(new URL('catalog.generated.js', pkg));
const enc = new TextEncoder(),
  dec = new TextDecoder();
const rows = [];
const rates = [22050, 32000, 44100, 48000, 96000, 192000];
const channels = (s) => (s === 'audio' ? 2 : 1);
const width = (s) => (s === 'ambisonics' ? 4 : 1);
const inspect = (s) => ['control', 'audio', 'ambisonics'].includes(s);
for (const sr of rates) {
  const frames = 128;
  for (const pack of Object.values(PACK_MANIFEST)) {
    const {
      instance: { exports: m },
    } = await WebAssembly.instantiate(readFileSync(pack.url), {});
    if (!m.manifold_node_manifest_len) continue;
    const n = m.manifold_node_manifest_len(),
      ptr = m.manifold_node_buffer(n);
    if (m.manifold_node_manifest_copy(ptr, n) !== n) throw Error(pack.id);
    for (const spec of JSON.parse(dec.decode(new Uint8Array(m.memory.buffer, ptr, n))).nodes) {
      if (!spec.outputs.some((p) => inspect(p.signal))) continue;
      const type = Object.keys(pack.types).find((t) => pack.types[t] === spec.typeId);
      const entry = PORT_CATALOG[type];
      const name = enc.encode(spec.typeId),
        config = enc.encode(JSON.stringify(entry ? packNodeConfig({ type, ...entry.args }) : {}));
      const p = m.manifold_node_buffer(name.length + config.length);
      const b = new Uint8Array(m.memory.buffer, p, name.length + config.length);
      b.set(name);
      b.set(config, name.length);
      const h = m.manifold_node_create(p, name.length, p + name.length, config.length, sr, frames);
      const row = {
        sr,
        node: spec.typeId,
        blocks: 0,
        peak: 0,
        outputSamples: 0,
        skipped: [],
        nonfinite: null,
      };
      rows.push(row);
      if (!h) {
        row.creation = false;
        continue;
      }
      let random = 17;
      const inputs = [],
        outputs = [];
      for (const [ports, list, fn] of [
        [spec.inputs, inputs, m.manifold_node_input_ptr],
        [spec.outputs, outputs, m.manifold_node_output_ptr],
      ]) {
        ports.forEach(({ signal }, i) => {
          if (!inspect(signal)) return;
          for (let c = 0; c < channels(signal); c++) {
            const address = fn(h, i, c);
            if (!address) throw Error(spec.typeId + ' missing port ' + i);
            list.push({ address, signal, i, c, len: width(signal) * frames });
          }
        });
      }
      const view = (port) => new Float32Array(m.memory.buffer, port.address, port.len);
      function run(label, count) {
        for (let j = 0; j < count; j++) {
          for (const port of inputs) {
            const data = view(port);
            for (let i = 0; i < data.length; i++) {
              const t = frames * row.blocks + (i % frames);
              random = (Math.imul(1664525, random) + 1013904223) >>> 0;
              data[i] =
                port.signal === 'control'
                  ? 0.25
                  : 0.1 * Math.sin((2 * Math.PI * (port.c ? 613 : 347) * t) / sr) +
                    0.02 * (random / 2147483648 - 1);
            }
          }
          if (m.manifold_node_process(h, frames) !== 1)
            throw Error(spec.typeId + ' failed process');
          row.blocks++;
          for (const port of outputs) {
            const data = view(port);
            for (let i = 0; i < data.length; i++) {
              const a = data[i];
              row.outputSamples++;
              if (!Number.isFinite(a)) {
                row.nonfinite = {
                  label,
                  block: row.blocks - 1,
                  offset: i,
                  port: port.i,
                  channel: port.c,
                  signal: port.signal,
                };
                return false;
              }
              if (port.signal === 'audio' && Math.abs(a) > row.peak) {
                row.peak = Math.abs(a);
                row.peakStage = label;
              }
            }
          }
        }
        return true;
      }
      try {
        if (!run('initial', 32)) continue;
        outer: for (const q of spec.parameters) {
          for (const k of ['min', 'max', 'default']) {
            const label = q.name + '/' + k;
            if (!m.manifold_node_set_parameter(h, q.id, q[k])) {
              row.skipped.push(label);
              continue;
            }
            if (!run(label, 12)) break outer;
          }
        }
      } finally {
        m.manifold_node_destroy(h);
      }
    }
  }
}
console.log(JSON.stringify(rows, null, 2));
