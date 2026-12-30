// @ts-self-types="./creative.d.ts"
// The creative front door. Expert graph operations have a separate entry point.
import {
  GraphContractError,
  getPrimitive,
  listPrimitives as listAllPrimitives,
} from './graph-workspace.js';

export { GraphContractError };

const BOUNDARY_TYPES = new Set(['input.raw', 'input.sidechain', 'midi-input', 'output']);
const PRIMITIVE_ALIASES = Object.freeze({
  lowPassFilter: 'svf',
  sawOscillator: 'oscillator',
  sineOscillator: 'oscillator',
});
const toExportName = (type) => type.replace(/[.-]([a-z])/g, (_, letter) => letter.toUpperCase());

function editDistance(a, b) {
  const m = a.length;
  const n = b.length;
  const prev = Array.from({ length: n + 1 }, (_, j) => j);
  const curr = new Array(n + 1);
  for (let i = 1; i <= m; i++) {
    curr[0] = i;
    for (let j = 1; j <= n; j++) {
      const cost = a[i - 1] === b[j - 1] ? 0 : 1;
      curr[j] = Math.min(prev[j] + 1, curr[j - 1] + 1, prev[j - 1] + cost);
    }
    for (let j = 0; j <= n; j++) prev[j] = curr[j];
  }
  return prev[n];
}

function suggestPrimitives(query, all) {
  const q = query.toLowerCase();
  const scored = all
    .filter((p) => !BOUNDARY_TYPES.has(p.type))
    .map((p) => {
      const exp = toExportName(p.type);
      const d = Math.min(editDistance(q, exp.toLowerCase()), editDistance(q, p.type.toLowerCase()));
      const sub = exp.toLowerCase().includes(q) || p.type.toLowerCase().includes(q) ? -2 : 0;
      return { name: exp, score: d + sub };
    })
    .filter((entry) => entry.score <= Math.max(3, Math.floor(q.length * 0.4)))
    .sort((a, b) => a.score - b.score || a.name.localeCompare(b.name))
    .slice(0, 3)
    .map((entry) => entry.name);
  return scored;
}

/** Inspect any built-in or registered custom primitive's ports, parameters, ranges, and defaults. */
export function describePrimitive(typeOrDefinition) {
  if (
    typeOrDefinition &&
    typeof typeOrDefinition === 'object' &&
    typeof typeOrDefinition.type === 'string'
  ) {
    const spec = getPrimitive(typeOrDefinition.type);
    return Object.freeze({ ...spec, exportName: toExportName(spec.type) });
  }
  if (typeof typeOrDefinition === 'string') {
    const resolved = PRIMITIVE_ALIASES[typeOrDefinition] ?? typeOrDefinition;
    const all = listAllPrimitives();
    const match = all.find((p) => p.type === resolved || toExportName(p.type) === resolved);
    if (match) return Object.freeze({ ...match, exportName: toExportName(match.type) });
    const suggestions = suggestPrimitives(typeOrDefinition, all);
    const hint = suggestions.length ? ` Did you mean: ${suggestions.join(', ')}?` : '';
    throw new RangeError(
      `Unknown primitive: ${typeOrDefinition}.${hint} Run 'manifold describe list' to see all primitives.`,
    );
  }
  throw new TypeError('describePrimitive expects a primitive definition, type id, or export name');
}

/** List all user-addable DSP primitives with their export names, ports, parameters, and ranges. */
export function listPrimitives() {
  return Object.freeze(
    listAllPrimitives()
      .filter((spec) => !BOUNDARY_TYPES.has(spec.type))
      .map((spec) => Object.freeze({ ...spec, exportName: toExportName(spec.type) })),
  );
}

export {
  createDevice,
  createEffect,
  createInstrument,
  audio,
  midi,
  lowPassFilter,
  sawOscillator,
  sineOscillator,
} from './device.js';
// Low-level boundary nodes stay on their own entry point (@shamanicarts/manifold/graph).
export * from './device-primitives.js';
export { preparePartialTracks } from './partial-tracks.js';

export {
  defineCustomNode,
  registerCustomNode,
  getCustomNode,
  listCustomNodes,
  registerCustomManifest,
} from './custom-nodes.js';

export {
  createReverbEngine,
  createDelayEngine,
  createWavetableSynth,
  createFmSynth,
  createModalSynth,
  createDynamicsEngine,
  createMultibandDynamicsEngine,
  createChannelStripEngine,
  createFrequencyShifterEngine,
  createTransientShaperEngine,
  createDynamicEqEngine,
  createPhaserEngine,
  createChorusEngine,
  createRotaryCabinetEngine,
  createFlangerEngine,
  createTimeScrubEngine,
  createVocoderEngine,
  createFilterBankEngine,
  createVoicedShiftEngine,
  createHarmonicShifterEngine,
  createTonewheelEngine,
  prepareTonewheelMap,
  REVERB_PRESETS,
  DELAY_PRESETS,
  WAVETABLE_SYNTH_PRESETS,
  FM_SYNTH_PRESETS,
  MODAL_SYNTH_PRESETS,
  DYNAMICS_PRESETS,
  MULTIBAND_DYNAMICS_PRESETS,
  CHANNEL_STRIP_PRESETS,
  FREQUENCY_SHIFTER_PRESETS,
  TRANSIENT_SHAPER_PRESETS,
  DYNAMIC_EQ_PRESETS,
  PHASER_PRESETS,
  CHORUS_PRESETS,
  FLANGER_PRESETS,
  TIME_SCRUB_PRESETS,
  VOCODER_PRESETS,
  FILTER_BANK_PRESETS,
  HARMONIC_SHIFTER_PRESETS,
} from './engines.js';
export { createRack } from './rack.js';

export {
  REFLECTION_SCHEMA_VERSION,
  NODE_METERS,
  PRESENT_WIDGET_CONTRACTS,
  describeConfiguredPrimitive,
  getReflectionSnapshot,
} from './reflection.js';

export { prepareWavetableMorph } from './wavetable-morph.js';
