import type { GraphWorkspaceProject, ParameterEdit, PreparedRoute } from './graph-workspace.js';
import type {
  CpuTelemetry,
  EventAdmission,
  GraphEvent,
  MidiTrace,
  ModTelemetryScratch,
  ModTelemetrySnapshot,
  PreparedGraphDiagnostics,
  TransportPatch,
  TransportSnapshot,
} from './graph-host.js';

/** Canonical string names for adaptive/pinned DSP quality mode (`PC-064`). */
export type QualityModeName = 'auto' | 'studio' | 'live' | 'eco';

/** Accepted inputs for `setQualityMode` (`0`=auto, `1`=studio, `2`=live, `3`=eco). */
export type QualityModeInput = QualityModeName | 0 | 1 | 2 | 3;

/** Active per-block DSP quality tier (`0`=studio, `1`=live, `2`=eco). */
export type QualityTierLevel = 0 | 1 | 2;

/** Snapshot returned by `getQualityReport()` (`PC-064`, backwards-compatible with `readCpuTelemetry()`). */
export type QualityReport = Readonly<{
  mode: QualityModeName;
  effectiveTier: QualityTierLevel;
  offline: boolean;
  overloadLevel: 0 | 1 | 2;
  overloadEvents: number;
  avgCpuLoad: number;
}>;

export const QUALITY_MODES: readonly ['auto', 'studio', 'live', 'eco'];

export function normalizeQualityMode(mode: QualityModeInput): {
  mode: 0 | 1 | 2 | 3;
  name: QualityModeName;
};

export function loadCachedWasmBytes(url: string | URL): Promise<ArrayBuffer>;

export function loadCachedWasm(url: string | URL): Promise<{
  module: WebAssembly.Module;
  bytes: ArrayBuffer;
}>;

export function buildEventLookup(
  project: GraphWorkspaceProject,
): Map<number, { nodeId: number; targetType: string; path: string | null }>;

export function observePreparedRuntimeCreation<T>(fn: () => T): {
  value: T;
  runtime: PreparedGraphRuntime | null;
};

export class PreparedGraphRuntime {
  context: AudioContext;
  control: Int32Array;
  ready: boolean;
  closed: boolean;
  constructor(
    context: AudioContext,
    options?: {
      wasmUrl?: string | URL;
      workletUrl?: string | URL;
      compilerUrl?: string | URL | null;
      modules?: readonly (string | URL | ArrayBuffer | Uint8Array | WebAssembly.Module)[];
    },
  );
  readonly diagnostics: PreparedGraphDiagnostics;
  readCpuTelemetry(options?: { readonly resetPeak?: boolean }): CpuTelemetry;
  resetCpuTelemetry(): void;
  setQualityMode(mode: QualityModeInput): Promise<QualityReport>;
  getQualityReport(): QualityReport;
  prepare(project: GraphWorkspaceProject): Promise<this>;
  replaceGraph(
    project: GraphWorkspaceProject,
    options?: { preloadedPacks?: unknown[] | null; validated?: boolean },
  ): Promise<void>;
  readPublishedParameters(): ParameterEdit[];
  setParameter(edit: ParameterEdit): Promise<void>;
  setParameterBatch(updates: readonly ParameterEdit[]): Promise<void>;
  sendEventFast(event: GraphEvent): Promise<EventAdmission>;
  sendEventBatch(events: readonly GraphEvent[]): Promise<EventAdmission>;
  readMidiTrace(): Promise<MidiTrace>;
  readNodeMeters(nodeId: number, count?: number): Promise<Float32Array>;
  readNodeMetersBatch(
    entries: readonly Readonly<{ nodeId: number; count?: number }>[],
  ): Promise<Float32Array[]>;
  readAudioTap(
    nodeId: number,
    frames?: number,
  ): {
    sampleRate: number;
    left: Float32Array;
    right: Float32Array;
    rmsL: number;
    rmsR: number;
    peakL: number;
    peakR: number;
    correlation: number;
  } | null;
  readModTelemetry(reuse?: ModTelemetryScratch | null): ModTelemetrySnapshot | null;
  exportNodeResource(
    nodeId: number,
    query: Readonly<{
      slot?: number;
      kind: number;
      offset?: number;
      maxMeta?: number;
      maxData?: number;
    }>,
  ): Promise<{ ok: boolean; meta: Float32Array; data: Float32Array }>;
  sendNodeCommand(nodeId: number, opcode: number, args?: ArrayLike<number>): Promise<boolean>;
  uploadNodeResource(
    nodeId: number,
    resource: Readonly<{
      slot?: number;
      kind: number;
      meta?: ArrayLike<number>;
      data?: ArrayLike<number>;
    }>,
  ): Promise<boolean>;
  snapshotLoop(nodeId: number): Promise<{ sourceRate: number; stereo: Float32Array }>;
  captureWindow(
    nodeId: number,
    window?:
      | number
      | Readonly<{
          windowSeconds?: number;
          windowBars?: number;
          tempoBpm?: number;
          beatsPerBar?: number;
        }>,
  ): Promise<{ sourceRate: number; stereo: Float32Array }>;
  captureCursor(nodeId: number): Promise<{ startOffset: number; capacity: number }>;
  setTransport(patch?: TransportPatch): Promise<TransportSnapshot>;
  getTransport(): TransportSnapshot;
  setIdleSleep(enabled: boolean): Promise<void>;
  setRoute(route: PreparedRoute): Promise<void>;
  connect(source: AudioNode | null, destination?: AudioNode, sidechain?: AudioNode | null): void;
  connectInput(busId: string, source: AudioNode | null, sourceOutput?: number): void;
  connectOutput(busId: string, destination: AudioNode, destinationInput?: number): void;
  close(): Promise<void>;
}
