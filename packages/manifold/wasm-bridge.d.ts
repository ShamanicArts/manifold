/**
 * Low-level `manifold.wasm` and `manifold-node-v1` dynamic module bridge for meters, events, resources, and commands.
 * @module
 */

import type { CustomNodeManifest } from './custom-nodes.js';

/** Type definition for Manifold wasm module source. */
export type WasmModuleSource = WebAssembly.Module | ArrayBuffer | Uint8Array;

/** Type definition for Manifold external node bridge. */
export interface ExternalNodeBridge {
  readonly imports: WebAssembly.Imports;
  bindCore(coreExports: WebAssembly.Exports): void;
  loadModule(wasmBytesOrModule: WasmModuleSource): Promise<CustomNodeManifest>;
  hasExternalType(typeId: string): boolean;
  addCustomNode(nodeId: number, typeId: string, config?: Record<string, number>): boolean;
  destroyAll(): void;
}

/** Create a new External Node Bridge instance. */
export function createExternalNodeBridge(): ExternalNodeBridge;

/** Manifold helper function `instantiateManifoldEngine` (instantiate manifold engine). */
export function instantiateManifoldEngine(
  wasmBytesOrModule: WasmModuleSource,
  moduleSources?: readonly WasmModuleSource[],
): Promise<{
  readonly engine: any;
  readonly instance: WebAssembly.Instance;
  readonly bridge: ExternalNodeBridge;
  readonly manifests: readonly CustomNodeManifest[];
}>;

/** Constant `NODE_RESOURCE` defining node resource for Manifold. */
export const NODE_RESOURCE: Readonly<{
  /** Interleaved stereo PCM `[L0, R0, L1, R1, ...]`; meta `[sourceRate, ...node-specific]`. */
  STEREO_PCM: 1;
  PARTIAL_SET: 2;
  TEMPORAL_FRAMES: 3;
  TEMPORAL_RAW_FRAMES: 4;
  PEAKS: 5;
  TAP_TABLE: 6;
  WAVETABLE: 7;
  MODAL_TABLE: 8;
  MSEG_POINTS: 9;
  OPAQUE_STATE: 10;
  MOD_TELEMETRY: 11;
  VOICE_TELEMETRY: 12;
  MORPH_BANK: 13;
  MORPH_TELEMETRY: 14;
}>;

/** Graph-level command opcodes addressed to `nodeId = 0`. */
export const GRAPH_CMD: Readonly<{
  MOD_REGISTER_SOURCE: 1;
  MOD_SET_ROUTE: 2;
  MOD_REMOVE_ROUTE: 3;
  MOD_CLEAR_ROUTES: 4;
  MOD_CLEAR_SOURCES: 5;
  MOD_SET_TELEMETRY_ACTIVE: 6;
  MORPH_BIND_AXES: 10;
  MORPH_MOVE_SITE: 11;
  MORPH_SET_LOCK: 12;
  MORPH_CLEAR_LOCKS: 13;
  MORPH_SET_QUALITY_TIER: 14;
  MORPH_SET_SMOOTHING: 15;
  MORPH_CLEAR: 16;
  TRANSFER_STEREO_PCM_SLICE: 20;
}>;

/** Canonical `manifold-pack-fx` opcode for click-free ~3 ms wet fade + O(1) tail clear. */
export const CMD_CLEAR_TAIL: 1;

/** Canonical `manifold-pack-fx` node command opcodes (`crates/manifold-pack-fx/src/tail.rs`). */
export const FX_CMD: Readonly<{
  CLEAR_TAIL: 1;
}>;

export const MORPH_MODE: Readonly<{
  '1d': 0;
  oned: 0;
  '2d': 1;
  twod: 1;
  voronoi: 2;
}>;

export const MORPH_PARAM_FLAG: Readonly<{
  DISCRETE: 1;
  LOCKED: 2;
  PROTECTED: 4;
  PREWARM_AUTO: 0;
  PREWARM_NONE: 8;
  PREWARM_GAIN: 16;
  PREWARM_LINEAR_BLEND: 24;
  LOG: 32;
  GATE_SHIFT: 6;
  GATE_MASK: number;
}>;

export function encodeMorphBankPayload(spec: Record<string, any>): {
  readonly meta: Float32Array;
  readonly data: Float32Array;
};

export function decodeMorphMeters(
  meters: ArrayLike<number>,
  siteIds?: readonly string[],
): {
  readonly active: boolean;
  readonly siteCount: number;
  readonly activeMask: number;
  readonly prunedMask: number;
  readonly x: number;
  readonly y: number;
  readonly weights: Float32Array;
  readonly siteIds: readonly string[];
};

export const MOD_FLAG: Readonly<{
  ACTIVE: 1;
  BYPASS: 2;
  BIPOLAR: 4;
  STEREO: 8;
  HAS_AUX: 16;
}>;

export const MOD_REDUCTION: Readonly<Record<string, number>>;
export const MOD_SCALE: Readonly<{ linear: 0; log: 1 }>;
export function encodeModSourceCommand(
  source: Record<string, any>,
  fallbackSlot?: number,
): number[];
export function encodeModRouteCommand(route: Record<string, any>, fallbackSlot?: number): number[];
export function applyProjectModulation(
  engine: any,
  modulation: Record<string, any> | null | undefined,
): void;

/** Type definition for Manifold node resource. */
export interface NodeResource {
  readonly slot?: number;
  readonly kind: number;
  readonly meta?: ArrayLike<number>;
  readonly data: ArrayLike<number>;
}

/** Type definition for Manifold node resource export query. */
export interface NodeResourceExportQuery {
  readonly slot?: number;
  readonly kind: number;
  readonly offset?: number;
  readonly maxMeta?: number;
  readonly maxData?: number;
}

/** Type definition for Manifold node resource export. */
export interface NodeResourceExport {
  readonly meta: Float32Array;
  readonly data: Float32Array;
  readonly metaLen: number;
  readonly dataLen: number;
}

/** Manifold helper function `uploadNodeResource` (upload node resource). */
export function uploadNodeResource(engine: any, nodeId: number, resource: NodeResource): boolean;
/** Manifold helper function `sendNodeCommand` (send node command). */
export function sendNodeCommand(
  engine: any,
  nodeId: number,
  opcode: number,
  args?: ArrayLike<number>,
): boolean;
/** Manifold helper function `exportNodeResource` (export node resource). */
export function exportNodeResource(
  engine: any,
  nodeId: number,
  query: NodeResourceExportQuery,
): NodeResourceExport | null;
