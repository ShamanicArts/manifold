import type { CustomNodeManifest } from './custom-nodes.js';

export type WasmModuleSource = WebAssembly.Module | ArrayBuffer | Uint8Array;

export interface ExternalNodeBridge {
  readonly imports: WebAssembly.Imports;
  bindCore(coreExports: WebAssembly.Exports): void;
  loadModule(wasmBytesOrModule: WasmModuleSource): Promise<CustomNodeManifest>;
  hasExternalType(typeId: string): boolean;
  addCustomNode(nodeId: number, typeId: string, config?: Record<string, number>): boolean;
  destroyAll(): void;
}

export function createExternalNodeBridge(): ExternalNodeBridge;

export function instantiateManifoldEngine(
  wasmBytesOrModule: WasmModuleSource,
  moduleSources?: readonly WasmModuleSource[],
): Promise<{
  readonly engine: any;
  readonly instance: WebAssembly.Instance;
  readonly bridge: ExternalNodeBridge;
  readonly manifests: readonly CustomNodeManifest[];
}>;

export const NODE_RESOURCE: Readonly<{
  STEREO_PCM: 1;
  PARTIAL_SET: 2;
  TEMPORAL_FRAMES: 3;
  TEMPORAL_RAW_FRAMES: 4;
  PEAKS: 5;
  TAP_TABLE: 6;
  WAVETABLE: 7;
  MODAL_TABLE: 8;
}>;

export interface NodeResource {
  readonly slot?: number;
  readonly kind: number;
  readonly meta?: ArrayLike<number>;
  readonly data: ArrayLike<number>;
}

export interface NodeResourceExportQuery {
  readonly slot?: number;
  readonly kind: number;
  readonly offset?: number;
  readonly maxMeta?: number;
  readonly maxData?: number;
}

export interface NodeResourceExport {
  readonly meta: Float32Array;
  readonly data: Float32Array;
  readonly metaLen: number;
  readonly dataLen: number;
}

export function uploadNodeResource(engine: any, nodeId: number, resource: NodeResource): boolean;
export function sendNodeCommand(
  engine: any,
  nodeId: number,
  opcode: number,
  args?: ArrayLike<number>,
): boolean;
export function exportNodeResource(
  engine: any,
  nodeId: number,
  query: NodeResourceExportQuery,
): NodeResourceExport | null;
