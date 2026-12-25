// @ts-self-types="./pack-manifest.d.ts"
/**
 * Official modular `.wasm` node packs loaded on demand by BrowserGraphHost
 * and headless renderDevice through the `manifold-node-v1` dynamic module ABI.
 */

const FX_TYPES = Object.freeze([
  'allpass',
  'analog-filter',
  'biquad',
  'bit-crusher',
  'chorus',
  'comb',
  'compressor',
  'convolver',
  'delay-tap',
  'diffuser',
  'distortion',
  'early-reflections',
  'fdn-tank',
  'formant-filter',
  'frequency-shift',
  'gain-computer',
  'stereo-detector',
  'hilbert-transform',
  'limiter',
  'micro-looper',
  'mid-side',
  'mod-delay',
  'modal-bank',
  'multiband-dynamics',
  'multiband-split',
  'multitap-delay',
  'noise-gate',
  'phaser',
  'pitch-shifter',
  'resonator',
  'reverb',
  'reverse-delay',
  'shimmer',
  'stereo-delay',
  'stereo-widener',
  'stutter',
  'time-shaper',
  'transient-shaper',
  'wave-shaper',
  'wavefolder',
]);

// Modern synthesis generators served by `packs/manifold-synth.wasm` over `manifold-node-v1`.
const SYNTH_TYPES = Object.freeze([
  'bowed-string',
  'chaos-osc',
  'cv-quantizer',
  'fm-operator',
  'hammer-bank',
  'membrane-drum',
  'mod-matrix',
  'mseg',
  'plucked-string',
  'quadrature-osc',
  'schmitt-trigger',
  'through-zero-osc',
  'vented-reed',
  'wavetable-osc',
]);

// Spatial & First-Order Ambisonics (ACN/SN3D) nodes served by `packs/manifold-spatial.wasm`.
const SPATIAL_TYPES = Object.freeze([
  'foa-binaural',
  'foa-decoder',
  'foa-encoder',
  'foa-mixer',
  'foa-reverb',
  'foa-rotator',
  'spatial-panner',
]);

// DAW, timeline, mixing & R128 metering nodes served by `packs/manifold-daw.wasm`.
const DAW_TYPES = Object.freeze([
  'automation-lane',
  'bus-mixer',
  'channel-strip',
  'clip-player',
  'crossfade-router',
  'loudness-meter',
  'midi-clip',
]);

// Algorithmic, generative, harmonic & microtonal composition nodes (`packs/manifold-compose.wasm`).
const COMPOSE_TYPES = Object.freeze([
  'chord-engine',
  'euclidean-seq',
  'markov-melody',
  'microtonal-mapper',
  'step-sequencer',
  'step-sequencer-v2',
  'event-counter',
  'turing-machine',
]);

// Spectral, phase-vocoder, granular, and additive/partial nodes served by
// `packs/manifold-spectral.wasm` over `manifold-node-v1` (incl. `SignalKind::Partials`).
const SPECTRAL_TYPES = Object.freeze([
  'eq8',
  'fft-spectrum',
  'granulator',
  'harmonic-fm-shifter',
  'partial-drive',
  'partial-morph',
  'partial-set',
  'partial-shape',
  'phase-vocoder',
  'pitch-detector',
  'pitch-sync-mangler',
  'scanned-bank',
  'sine-bank',
  'spectral-features',
  'spectral-freeze',
  'spectral-mask',
  'spectral-smear',
  'spectrum-analyzer',
  'temporal-resynth',
  'three-band-eq',
  'vocoder',
]);

// Main polyphonic voice bank (`manifold/main-voice-bank`) served by
// `packs/manifold-main.wasm` over `manifold-node-v1` resource/command ports.
const MAIN_TYPES = Object.freeze(['main-voice-bank']);

// Sampler nodes (`manifold/sample-region`, `manifold/sample-instrument`, `manifold/sample-slicer`)
// served by `packs/manifold-sampler.wasm` over `manifold-node-v1` resource/command ports.
const SAMPLER_TYPES = Object.freeze([
  'sample-instrument',
  'sample-region',
  'sample-slicer',
  'region-selector',
]);

// Looper & retrospective-capture nodes served by `packs/manifold-looper.wasm`
// over `manifold-node-v1` resource/command/meter/transfer ports.
const LOOPER_TYPES = Object.freeze([
  'forward-commit-scheduler',
  'loop-capture',
  'loop-layer',
  'musical-quantizer',
  'playback-gate',
  'record-mode-policy',
  'record-state',
  'retrospective-capture',
  'tempo-inference',
  'transport-state',
]);

/**
 * Graph constructor arguments (`node.a`, `node.b`) that a built-in node takes
 * positionally but a pack node reads from its named config.
 */
export const PACK_CONSTRUCTOR_ARGS = Object.freeze({
  allpass: Object.freeze(['maxDelayMs']),
  'analog-filter': Object.freeze(['oversample']),
  comb: Object.freeze(['maxDelayMs']),
  'delay-tap': Object.freeze(['maxDelayMs']),
  distortion: Object.freeze(['oversample']),
  granulator: Object.freeze(['resetSeed', 'immediateFirstGrain']),
  limiter: Object.freeze(['lookaheadMs', 'truePeak']),
  'loop-capture': Object.freeze(['capacitySeconds', 'mix']),
  'loop-layer': Object.freeze(['capacitySeconds']),
  'wave-shaper': Object.freeze(['oversample']),
  wavefolder: Object.freeze(['oversample']),
  'main-voice-bank': Object.freeze(['fftOrder']),
  'retrospective-capture': Object.freeze(['capacitySeconds']),
  'mid-side': Object.freeze(['mode', 'width']),
  'mod-delay': Object.freeze(['maxDelayMs']),
  'spectrum-analyzer': Object.freeze(['sensitivity', 'smoothing']),
  'fft-spectrum': Object.freeze(['smoothing', 'floorDb']),
});

const packTypes = (types) =>
  Object.freeze(Object.fromEntries(types.map((t) => [t, `manifold/${t}`])));

export const PACK_MANIFEST = Object.freeze({
  'manifold-fx': Object.freeze({
    id: 'manifold-fx',
    url: new URL('./runtime/packs/manifold-fx.wasm', import.meta.url),
    types: packTypes(FX_TYPES),
  }),
  'manifold-synth': Object.freeze({
    id: 'manifold-synth',
    url: new URL('./runtime/packs/manifold-synth.wasm', import.meta.url),
    types: packTypes(SYNTH_TYPES),
  }),
  'manifold-spatial': Object.freeze({
    id: 'manifold-spatial',
    url: new URL('./runtime/packs/manifold-spatial.wasm', import.meta.url),
    types: packTypes(SPATIAL_TYPES),
  }),
  'manifold-daw': Object.freeze({
    id: 'manifold-daw',
    url: new URL('./runtime/packs/manifold-daw.wasm', import.meta.url),
    types: packTypes(DAW_TYPES),
  }),
  'manifold-compose': Object.freeze({
    id: 'manifold-compose',
    url: new URL('./runtime/packs/manifold-compose.wasm', import.meta.url),
    types: packTypes(COMPOSE_TYPES),
  }),
  'manifold-spectral': Object.freeze({
    id: 'manifold-spectral',
    url: new URL('./runtime/packs/manifold-spectral.wasm', import.meta.url),
    types: packTypes(SPECTRAL_TYPES),
  }),
  'manifold-main': Object.freeze({
    id: 'manifold-main',
    url: new URL('./runtime/packs/manifold-main.wasm', import.meta.url),
    types: packTypes(MAIN_TYPES),
  }),
  'manifold-sampler': Object.freeze({
    id: 'manifold-sampler',
    url: new URL('./runtime/packs/manifold-sampler.wasm', import.meta.url),
    types: packTypes(SAMPLER_TYPES),
  }),
  'manifold-looper': Object.freeze({
    id: 'manifold-looper',
    url: new URL('./runtime/packs/manifold-looper.wasm', import.meta.url),
    types: packTypes(LOOPER_TYPES),
  }),
  // Standalone M-201 TapeDeck: `manifold/tape-deck` node over manifold-node-v1.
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

/** Named pack config for a graph node: authored `config` plus mapped constructor args & prepare-only params. */
export function packNodeConfig(node, initialParameters = null) {
  const config = { ...(node?.config ?? {}) };
  const names = PACK_CONSTRUCTOR_ARGS[node?.type];
  if (names) {
    const args = [node.a, node.b];
    names.forEach((name, i) => {
      if (Number.isFinite(args[i]) && !(name in config)) config[name] = args[i];
    });
  }
  if (
    node?.type === 'phase-vocoder' &&
    !('fftOrder' in config) &&
    Array.isArray(initialParameters)
  ) {
    const order = initialParameters.find((p) => p.nodeId === node.id && p.id === 4);
    if (order && Number.isFinite(order.value)) config.fftOrder = order.value;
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

/**
 * Official pack ids (`manifold-fx`, …) a graph needs, or `null` when a node
 * names a `manifold/*` type no catalog entry maps (link every pack then).
 * Native exports turn these into `pack-*` Cargo features.
 */
export function resolveRequiredPackIds(graph) {
  const ids = new Set();
  for (const node of graph?.nodes ?? []) {
    const entry = TYPE_TO_PACK.get(node.type);
    if (entry) {
      ids.add(entry.pack.id);
      continue;
    }
    const external = [node.type, node.typeId].find(
      (value) => typeof value === 'string' && value.startsWith('manifold/'),
    );
    if (!external) continue;
    const owner = [...TYPE_TO_PACK.values()].find((e) => e.externalTypeId === external);
    if (!owner) return null;
    ids.add(owner.pack.id);
  }
  return [...ids].sort();
}
