// Every factory in the release's loadable Wasm node manifests. Dependency-free.
import { readFileSync } from 'node:fs';
import { PACK_MANIFEST, packNodeConfig } from '../../../packages/manifold/pack-manifest.js';
import { PORT_CATALOG } from '../../../packages/manifold/catalog.generated.js';
const enc = new TextEncoder();
const dec = new TextDecoder();
const out = [];
const different = (x, y) => Math.abs(x - y) > 1e-5 * Math.max(1, Math.abs(x), Math.abs(y));
for (const pack of Object.values(PACK_MANIFEST)) {
  const {
    instance: { exports: m },
  } = await WebAssembly.instantiate(readFileSync(pack.url), {});
  if (!m.manifold_node_manifest_len) {
    out.push({ pack: pack.id, module: 'non-node' });
    continue;
  }
  const n = m.manifold_node_manifest_len(),
    p = m.manifold_node_buffer(n);
  if (!p || m.manifold_node_manifest_copy(p, n) !== n) throw Error(pack.id);
  const { nodes } = JSON.parse(dec.decode(new Uint8Array(m.memory.buffer, p, n)));
  for (const [name, type] of Object.entries(pack.types))
    if (!nodes.some((x) => x.typeId === type)) throw Error(name);
  for (const node of nodes) {
    const type = Object.keys(pack.types).find((k) => pack.types[k] === node.typeId);
    const entry = PORT_CATALOG[type];
    const config = entry ? packNodeConfig({ type, ...entry.args }) : {};
    const id = enc.encode(node.typeId),
      cfg = enc.encode(JSON.stringify(config));
    const row = {
      pack: pack.id,
      node: node.typeId,
      mapped: !!entry,
      created: false,
      params: node.parameters.length,
      issues: [],
      readbacks: 0,
      writes: 0,
      processed: 0,
    };
    out.push(row);
    if (entry) {
      for (const p of entry.parameters) {
        const q = node.parameters.find((x) => x.id === p.id);
        if (!q) row.issues.push(['notInBinary', p.id]);
        else
          for (const key of ['min', 'max', 'default', 'discrete'])
            if (key === 'discrete' ? !!p[key] !== !!q[key] : different(p[key], q[key]))
              row.issues.push(['metadata', p.id, key, p[key], q[key]]);
      }
      for (const q of node.parameters)
        if (!entry.parameters.some((x) => x.id === q.id)) row.issues.push(['binaryOnly', q.id]);
    }
    const ptr = m.manifold_node_buffer(id.length + cfg.length);
    const buf = new Uint8Array(m.memory.buffer, ptr, id.length + cfg.length);
    buf.set(id);
    buf.set(cfg, id.length);
    const h = m.manifold_node_create(ptr, id.length, ptr + id.length, cfg.length, 48000, 128);
    if (!h) {
      row.issues.push(['create']);
      continue;
    }
    row.created = true;
    try {
      for (const q of node.parameters) {
        for (const k of ['min', 'max', 'default']) {
          const x = q[k];
          if (m.manifold_node_set_parameter(h, q.id, x) !== 1) {
            row.issues.push(['rejected', q.id, q.name, k, x]);
            continue;
          }
          row.writes++;
          const v = m.manifold_node_parameter_target(h, q.id);
          if (!Number.isFinite(v)) continue;
          row.readbacks++;
          if (different(x, v)) row.issues.push(['different', q.id, q.name, k, x, v]);
        }
      }
      for (const frames of [1, 31, 32, 127, 128]) {
        if (m.manifold_node_process(h, frames) !== 1) {
          row.issues.push(['process', frames]);
          continue;
        }
        row.processed++;
        node.outputs.forEach(({ signal }, i) => {
          if (!['audio', 'control', 'ambisonics', 'partials'].includes(signal)) return;
          for (let ch = 0; ch < (signal === 'audio' ? 2 : 1); ch++) {
            const ptr = m.manifold_node_output_ptr(h, i, ch);
            const n = signal === 'ambisonics' ? 4 * frames : signal === 'partials' ? 131 : frames;
            if (!ptr || !new Float32Array(m.memory.buffer, ptr, n).every(Number.isFinite))
              row.issues.push(['output', i, ch, frames]);
          }
        });
      }
    } finally {
      m.manifold_node_destroy(h);
    }
  }
}
console.log(JSON.stringify(out, null, 2));
