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
