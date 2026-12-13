import type { AuthorPrimitive } from './graph-workspace.js';
export { GraphContractError } from './graph-workspace.js';
import type { PrimitiveType } from './catalog.generated.js';
import type { CustomNodeDefinition } from './custom-nodes.js';

export type DescribedPrimitive<T extends PrimitiveType = PrimitiveType> =
  (AuthorPrimitive<T> | CustomNodeDefinition) & { readonly exportName: string };

/** Inspect any built-in or registered custom primitive's ports, parameters, ranges, and defaults. */
export function describePrimitive<T extends PrimitiveType>(
  typeOrDefinition: T | AuthorPrimitive<T> | CustomNodeDefinition | string,
): DescribedPrimitive<T>;
/** List all user-addable DSP primitives with their export names, ports, parameters, and ranges. */
export function listPrimitives(): readonly DescribedPrimitive[];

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
export type {
  Device,
  DeviceIdentity,
  DeviceProcessor,
  CustomDeviceProcessor,
  DeviceInstance,
  DeviceParameter,
  DevicePort,
  DeviceControl,
  DeviceControlOptions,
} from './device.js';
export * from './primitives.js';

export { imageFrames, selectImageFrame, transformImage, imageLayer } from './visual-primitives.js';

export { defineCustomNode, registerCustomNode, getCustomNode, listCustomNodes, registerCustomManifest } from './custom-nodes.js';
export type { CustomNodeSpec, CustomPortSpec, CustomParamSpec, CustomNodeDefinition, CustomNodeManifest, CustomNodeConfig } from './custom-nodes.js';
