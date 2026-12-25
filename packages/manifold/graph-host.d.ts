import type { GraphWorkspaceProject, PreparedRoute, ParameterEdit } from './graph-workspace.js';

/** Real-time AudioWorklet CPU, rolling average, and overload hysteresis telemetry snapshot. */
export type CpuTelemetry = Readonly<{
  lastBlockUs: number;
  peakBlockUs: number;
  overrunCount: number;
  quantumUs: number;
  cpuLoad: number;
  avgBlockUs: number;
  avgCpuLoad: number;
  overloadLevel: 0 | 1 | 2;
  overloadEvents: number;
}>;

/** Type definition for Manifold prepared graph diagnostics. */
export type PreparedGraphDiagnostics = Readonly<{
  execution: 'prepared';
  audioBlocks: number;
  rustProcessedBlocks: number;
  publications: number;
  rustProcessingFailures: number;
  rustCallbackAllocations: number;
  rustCallbackDeallocations: number;
  lastTransferredNodes: number;
  lastPublicationContextFrame: number;
  outputLatencyBlocks: 0;
  memoryBytes: number;
  lastPreparationMs: number | null;
  lastPublicationMs: number | null;
  compilerFailed: boolean;
  processorFailed: boolean;
  eventsAdmitted: number;
  eventsConsumed: number;
  eventsCancelled: number;
  eventsRejected: number;
  eventsPending: number;
  lastEventContextFrame: number;
  renderQuantum: number;
  lastBlockUs: number;
  peakBlockUs: number;
  overrunCount: number;
  quantumUs: number;
  cpuLoad: number;
  avgBlockUs: number;
  avgCpuLoad: number;
  overloadLevel: 0 | 1 | 2;
  overloadEvents: number;
}>;

/** Type definition for Manifold transport patch. */
export type TransportPatch = Readonly<{
  playing?: boolean;
  tempoBpm?: number;
  ppq?: number;
  timeSigNum?: number;
  timeSigDen?: number;
  loopStart?: number;
  loopEnd?: number;
  loopEnabled?: boolean;
  valid?: boolean;
}>;

/** State snapshot representing Transport. */
export type TransportSnapshot = Readonly<{
  playing: boolean;
  tempoBpm: number;
  ppq: number;
  barStartPpq: number;
  timeSigNum: number;
  timeSigDen: number;
  loopStart: number;
  loopEnd: number;
  loopEnabled: boolean;
  valid: boolean;
}>;

/** Typed protocol payload for graph event. */
export type GraphEvent = Readonly<{
  nodeId: number;
  kind: 0 | 1 | 2 | 3 | 4 | 5 | 9 | 10 | 12;
  value?: number;
  /** Raw ABI lanes. Prefer BrowserDeviceHost.sendMidi for scoped notes. */
  channel?: number;
  note?: number;
  velocity?: number;
  offset?: number;
}>;
/** Type definition for Manifold event admission. */
export type EventAdmission = Readonly<{
  requestId: number;
  admittedEvents: number;
  pendingEvents: number;
  publicationId: number;
}>;
/** Type definition for Manifold midi trace. */
export type MidiTrace = Readonly<{
  requestId: number;
  publicationId: number;
  entries: readonly Readonly<{
    sequence: number;
    nodeId: number;
    offset: number;
    /** Traces summarize typed attacks and releases as 0/1. For 8/12, velocity
     * carries the expression selector. Traces omit occurrence IDs and expression values. */
    kind: 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 12;
    channel: number;
    note: number;
    velocity: number;
    emitted: boolean;
  }>[];
}>;

/** The signal graph as the worklet builds it, each built-in node carrying its catalog kind code. */
export function workletGraph<S extends { readonly nodes: readonly { readonly type: string }[] }>(
  signal: S,
): S;
/** Non-fatal browser lifecycle diagnostic emitted by `startInstrument`, `startEffect`, `createAudioSession`, `BrowserDeviceHost`, or `BrowserGraphHost`. */
export interface BrowserLifecycleDiagnostic {
  readonly phase:
    | 'audio-session'
    | 'resume-timeout'
    | 'resume-error'
    | 'resume-late-error'
    | 'gesture-resume'
    | 'state-listener'
    | 'startup-cleanup'
    | 'close-context';
  readonly message: string;
  readonly error: unknown;
  readonly time: number;
}

/** Opt into iOS/Safari playback audio session when supported; optional platform failures are reported, never fatal. */
export function configurePlaybackAudioSession(
  onDiagnostic?: (diagnostic: BrowserLifecycleDiagnostic) => void,
): boolean;

/** Manifold runtime class `BrowserGraphHost` (browser graph host). */
export class BrowserGraphHost {
  readonly ioLayout: import('./graph-workspace.js').IoLayout | null;
  connectInput(busId: string, source: AudioNode | null, sourceOutput?: number): this;
  connectOutput(busId: string, destination: AudioNode, destinationInput?: number): this;
  constructor(
    context: AudioContext,
    options?: {
      workletUrl?: string | URL;
      wasmUrl?: string | URL;
      modules?: readonly (string | URL | ArrayBuffer | Uint8Array)[];
      execution?: 'worklet' | 'prepared';
      preparedWasmUrl?: string | URL;
      preparedWorkletUrl?: string | URL;
      preparedCompilerUrl?: string | URL;
      onDiagnostic?: (diagnostic: BrowserLifecycleDiagnostic) => void;
    },
  );
  readonly ready: boolean;
  readonly diagnostics: PreparedGraphDiagnostics | null;
  readCpuTelemetry(options?: { readonly resetPeak?: boolean }): CpuTelemetry | null;
  resetCpuTelemetry(): void;
  readonly sharedControlRing: import('./sab-ring.js').SharedControlRingWriter | null;
  prepare(project: GraphWorkspaceProject, options?: { patchable?: boolean }): Promise<this>;
  connect(
    source: AudioNode | null,
    destination?: AudioNode,
    sidechainSource?: AudioNode | null,
  ): this;
  readPublishedParameters(): ParameterEdit[];
  setRoute(route: PreparedRoute): Promise<void>;
  setParameter(edit: ParameterEdit): Promise<void>;
  setParameterBatch(edits: readonly ParameterEdit[]): Promise<void>;
  replaceGraph(project: GraphWorkspaceProject): Promise<void>;
  encodePcmBase64(samples: Float32Array | readonly number[]): string;
  readNodeMeters(nodeId: number, count?: number): Promise<Float32Array>;
  readNodeMetersBatch(
    entries: readonly Readonly<{ nodeId: number; count?: number }>[],
  ): Promise<Float32Array[]>;
  sendNodeCommand(nodeId: number, opcode: number, args?: ArrayLike<number>): Promise<boolean>;
  uploadNodeResource(
    nodeId: number,
    resource: Readonly<{
      slot?: number;
      kind: number;
      meta?: ArrayLike<number>;
      data: ArrayLike<number>;
    }>,
  ): Promise<boolean>;
  exportNodeResource(
    nodeId: number,
    query: Readonly<{
      slot?: number;
      kind: number;
      offset?: number;
      maxMeta?: number;
      maxData?: number;
    }>,
  ): Promise<{
    readonly ok: boolean;
    readonly meta: Float32Array;
    readonly data: Float32Array;
    readonly metaLen?: number;
    readonly dataLen?: number;
  } | null>;
  captureWindow(
    captureId: number,
    window?:
      | number
      | Readonly<{
          windowSeconds?: number;
          windowBars?: number;
          tempoBpm?: number;
          freeStop?: boolean;
          meterNumerator?: number;
          meterDenominator?: number;
          manualStartOffsetFrames?: number;
        }>,
  ): Promise<{
    sourceRate: number;
    stereo: Float32Array;
  }>;
  snapshotLoop(captureId: number): Promise<{ sourceRate: number; stereo: Float32Array }>;
  armFreeCapture(captureId: number): Promise<{ startOffset: number; capacity: number }>;
  captureCursor(captureId: number): Promise<{ startOffset: number; capacity: number }>;
  cancelFreeCapture(): void;
  replaceSample(
    nodeId: number,
    sourceRate: number,
    stereo: Float32Array,
    bindingTargets?: readonly number[],
  ): Promise<void>;
  sendEvent(event: GraphEvent): void | Promise<EventAdmission>;
  sendEventBatch(events: readonly GraphEvent[]): Promise<EventAdmission>;
  readMidiTrace(): Promise<MidiTrace>;
  readModTelemetry(reuse?: ModTelemetryScratch | null): ModTelemetrySnapshot | null;
  exportModTelemetry(): Promise<ModTelemetrySnapshot | null>;
  setTransport(patch?: TransportPatch): Promise<TransportSnapshot>;
  getTransport(): TransportSnapshot;
  setIdleSleep(enabled: boolean): Promise<void>;
  close(): void | Promise<void>;
}

/** Reusable scratch buffers for zero-allocation SAB modulation telemetry reads. */
export interface ModTelemetryScratch {
  readonly sourceValues?: Float32Array;
  readonly targetData?: Float32Array;
}

/** Raw flat modulation telemetry snapshot (`[sourceValues...]` + `[nodeId, paramId, effL, effR, ...]`). */
export interface ModTelemetrySnapshot {
  readonly version: number;
  readonly sourceCount: number;
  readonly targetCount: number;
  readonly activeRouteCount: number;
  readonly sourceValues: Float32Array;
  readonly targetData: Float32Array;
}
