import type { CustomNodeDefinition, CustomNodeSpec } from './custom-nodes.js';

export declare const YDSP_TYPE_ID: 'manifold/ydsp';
export declare const YDSP_PARAM_SLOTS: 16;
export declare const MAX_YDSP_SOURCE_BYTES: 262144;
export declare const RESOURCE_YDSP_SOURCE: 0x5944;
export declare const RESOURCE_YDSP_STATUS: 0x5945;

export declare const YDSP_CMD: Readonly<{
  readonly RESET: 1;
  readonly SET_FAST_MATH: 2;
}>;

export interface YdspParamDescriptor {
  readonly id: number;
  readonly index: number;
  readonly name: string;
  readonly displayName: string;
  readonly unit: string;
  readonly min: number;
  readonly max: number;
  readonly default: number;
  readonly step: number;
  readonly discrete: boolean;
  readonly discreteLabels: readonly string[];
  readonly bipolar: boolean;
}

export interface YdspMeterDescriptor {
  readonly index: number;
  readonly name: string;
}

export interface YdspDiagnostic {
  readonly line: number | null;
  readonly column: number | null;
  readonly message: string;
}

export interface YdspStatusReport {
  readonly schemaVersion: 1;
  readonly backend: string;
  readonly generation: number;
  readonly compileAttempts: number;
  readonly audioInputs: number;
  readonly audioOutputs: number;
  readonly eventInputs: number;
  readonly latencySamples: number;
  readonly params: readonly YdspParamDescriptor[];
  readonly meters: readonly YdspMeterDescriptor[];
  readonly lastError:
    | string
    | {
        readonly summary: string;
        readonly diagnostics: readonly YdspDiagnostic[];
      }
    | null;
}

export type YdspNodeTarget = string | number | { readonly id: number } | { readonly key: string };

export interface YdspHostLike {
  uploadResource?: (
    processorOrKey: YdspNodeTarget,
    resource: {
      readonly slot?: number;
      readonly kind: number;
      readonly meta?: readonly number[] | Float32Array;
      readonly data?: Float32Array | readonly number[];
    },
  ) => Promise<unknown> | unknown;
  uploadNodeResource?: (
    nodeId: number,
    resource: {
      readonly slot?: number;
      readonly kind: number;
      readonly meta?: readonly number[] | Float32Array;
      readonly data?: Float32Array | readonly number[];
    },
  ) => Promise<unknown> | unknown;
  exportResource?: (
    processorOrKey: YdspNodeTarget,
    options: {
      readonly slot?: number;
      readonly kind: number;
      readonly offset?: number;
      readonly maxMeta?: number;
      readonly maxData?: number;
    },
  ) => Promise<unknown> | unknown;
  exportNodeResource?: (
    nodeId: number,
    options: {
      readonly slot?: number;
      readonly kind: number;
      readonly offset?: number;
      readonly maxMeta?: number;
      readonly maxData?: number;
    },
  ) => Promise<unknown> | unknown;
  sendCommand?: (
    processorOrKey: YdspNodeTarget,
    opcode: number,
    args?: readonly number[],
  ) => Promise<unknown> | unknown;
  sendNodeCommand?: (
    nodeId: number,
    opcode: number,
    args?: readonly number[],
  ) => Promise<unknown> | unknown;
  request?: (command: Record<string, unknown>) => Promise<unknown> | unknown;
}

export declare function ydspNodeSpec(): CustomNodeSpec;
export declare const ydsp: CustomNodeDefinition;
export declare function encodeYdspSource(source: string): Float32Array;
export declare function decodeYdspStatus(
  data: ArrayLike<number> | null | undefined,
): YdspStatusReport | null;
export declare function compileYdsp(
  host: YdspHostLike,
  nodeOrKey: YdspNodeTarget,
  source: string,
  options?: { readonly slot?: number },
): Promise<unknown>;
export declare function readYdspStatus(
  host: YdspHostLike,
  nodeOrKey: YdspNodeTarget,
  options?: { readonly slot?: number },
): Promise<YdspStatusReport | null>;
export declare function resetYdsp(host: YdspHostLike, nodeOrKey: YdspNodeTarget): Promise<unknown>;
export declare function setYdspFastMath(
  host: YdspHostLike,
  nodeOrKey: YdspNodeTarget,
  enabled: boolean,
): Promise<unknown>;

export interface YdspWasmUrlOptions {
  readonly releaseTag?: string;
  readonly repo?: string;
}

export declare function ydspWasmUrl(options?: YdspWasmUrlOptions): URL;
