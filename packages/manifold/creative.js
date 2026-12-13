// The creative front door. Expert graph operations have a separate entry point.
import { GraphContractError, getPrimitive, listPrimitives as listAllPrimitives } from './graph-workspace.js';

export { GraphContractError };

const BOUNDARY_TYPES = new Set(['input.raw', 'input.sidechain', 'midi-input', 'output']);
const toExportName = (type) => type.replace(/[.-]([a-z])/g, (_, letter) => letter.toUpperCase());

/** Inspect any built-in or registered custom primitive's ports, parameters, ranges, and defaults. */
export function describePrimitive(typeOrDefinition) {
  if (typeOrDefinition && typeof typeOrDefinition === 'object' && typeof typeOrDefinition.type === 'string') {
    const spec = getPrimitive(typeOrDefinition.type);
    return Object.freeze({ ...spec, exportName: toExportName(spec.type) });
  }
  if (typeof typeOrDefinition === 'string') {
    const all = listAllPrimitives();
    const match = all.find((p) => p.type === typeOrDefinition || toExportName(p.type) === typeOrDefinition);
    if (match) return Object.freeze({ ...match, exportName: toExportName(match.type) });
    const spec = getPrimitive(typeOrDefinition);
    return Object.freeze({ ...spec, exportName: toExportName(spec.type) });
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
export * from './primitives.js';

export { imageFrames, selectImageFrame, transformImage, imageLayer } from './visual-primitives.js';

export { defineCustomNode, registerCustomNode, getCustomNode, listCustomNodes, registerCustomManifest } from './custom-nodes.js';
