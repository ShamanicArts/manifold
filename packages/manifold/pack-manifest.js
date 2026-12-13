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

// Pure spectral audio nodes that are omitted from the lean core manifold.wasm.
// Phase vocoder, sine bank and partial/temporal nodes stay in core: the voice
// bank and the partial/temporal upload ABIs are built on them.
const SPECTRAL_TYPES = Object.freeze([
  'eq8',
  'fft-spectrum',
  'granulator',
  'legacy-filter',
  'spectrum-analyzer',
  'three-band-eq',
]);

/**
 * Graph constructor arguments (`node.a`, `node.b`) that a built-in node takes
 * positionally but a pack node reads from its named config.
 */
export const PACK_CONSTRUCTOR_ARGS = Object.freeze({
  allpass: Object.freeze(['maxDelayMs']),
  comb: Object.freeze(['maxDelayMs']),
  'spectrum-analyzer': Object.freeze(['sensitivity', 'smoothing']),
  'fft-spectrum': Object.freeze(['smoothing', 'floorDb']),
});

const packTypes = (types) => Object.freeze(Object.fromEntries(types.map((t) => [t, `manifold/${t}`])));

export const PACK_MANIFEST = Object.freeze({
  'manifold-fx': Object.freeze({
    id: 'manifold-fx',
    url: new URL('./runtime/packs/manifold-fx.wasm', import.meta.url),
    types: packTypes(FX_TYPES),
  }),
  'manifold-spectral': Object.freeze({
    id: 'manifold-spectral',
    url: new URL('./runtime/packs/manifold-spectral.wasm', import.meta.url),
    types: packTypes(SPECTRAL_TYPES),
  }),
  // Standalone M-201 TapeDeck: `manifold/tape-deck` node plus the manifold_tape_* ABI.
  // No built-in catalog type maps here; load it explicitly by URL.
  'manifold-tape': Object.freeze({
    id: 'manifold-tape',
    url: new URL('./runtime/packs/manifold-tape.wasm', import.meta.url),
    types: Object.freeze({}),
  }),
  // Standalone off-thread PCM/pitch/temporal-partial analysis worker module.
  'manifold-analysis': Object.freeze({
    id: 'manifold-analysis',
    url: new URL('./runtime/packs/manifold-analysis.wasm', import.meta.url),
    types: Object.freeze({}),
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

/** Named pack config for a graph node: authored `config` plus mapped constructor args. */
export function packNodeConfig(node) {
  const config = { ...(node?.config ?? {}) };
  const names = PACK_CONSTRUCTOR_ARGS[node?.type];
  if (names) {
    const args = [node.a, node.b];
    names.forEach((name, i) => {
      if (Number.isFinite(args[i]) && !(name in config)) config[name] = args[i];
    });
  }
  return config;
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
