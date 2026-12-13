/**
 * Official modular `.wasm` node packs loaded on demand by BrowserGraphHost
 * and headless renderDevice through the `manifold-node-v1` dynamic module ABI.
 */

const FX_TYPES = Object.freeze([
  'allpass',
  'bit-crusher',
  'chorus',
  'comb',
  'compressor',
  'distortion',
  'formant-filter',
  'frequency-shift',
  'limiter',
  'mid-side',
  'multitap-delay',
  'phaser',
  'pitch-shifter',
  'resonator',
  'reverb',
  'reverse-delay',
  'shimmer',
  'stereo-delay',
  'stereo-widener',
  'stutter',
  'transient-shaper',
  'wave-shaper',
]);

export const PACK_MANIFEST = Object.freeze({
  'manifold-fx': Object.freeze({
    id: 'manifold-fx',
    url: new URL('./runtime/packs/manifold-fx.wasm', import.meta.url),
    types: Object.freeze(Object.fromEntries(FX_TYPES.map((t) => [t, `manifold/${t}`]))),
  }),
});

const TYPE_TO_PACK = new Map();
for (const pack of Object.values(PACK_MANIFEST)) {
  for (const [catalogType, externalTypeId] of Object.entries(pack.types)) {
    TYPE_TO_PACK.set(catalogType, { pack, externalTypeId });
  }
}

/** Map a built-in catalog type (e.g. 'shimmer') to its dynamic pack typeId ('manifold/shimmer'), or null. */
export function resolvePackTypeId(nodeType) {
  return TYPE_TO_PACK.get(nodeType)?.externalTypeId ?? null;
}

/** Return the unique pack `.wasm` URLs needed to execute `graph.nodes` (empty if core-only). */
export function resolveRequiredPackUrls(graph) {
  const seen = new Set();
  const urls = [];
  for (const node of graph?.nodes ?? []) {
    const entry = TYPE_TO_PACK.get(node.type);
    if (entry && !seen.has(entry.pack.id)) {
      seen.add(entry.pack.id);
      urls.push(entry.pack.url);
    }
  }
  return urls;
}
