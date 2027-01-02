import type {
  ControlScale,
  Device,
  DeviceControl,
  DevicePreset,
  ModReduction,
  ModScale,
  ModSourceDescriptor,
} from './device.js';
import type { ParameterInput } from './graph-workspace.js';
import type {
  BrowserGraphHost,
  EventAdmission,
  ModTelemetryScratch,
  ModTelemetrySnapshot,
  TransportPatch,
  TransportSnapshot,
} from './graph-host.js';
import type {
  QualityModeInput,
  QualityModeName,
  QualityReport,
  QualityTierLevel,
} from './prepared-runtime.js';
import type {
  PresetV2,
  PresetV2Input,
  ResourceEntryInput,
  ResourcePool,
  SerializedResourcePool,
} from './preset-v2.js';

export type { QualityModeInput, QualityModeName, QualityReport, QualityTierLevel };

/** Configuration options for Browser Device. */
export type BrowserDeviceOptions = Pick<
  NonNullable<ConstructorParameters<typeof BrowserGraphHost>[1]>,
  | 'execution'
  | 'workletUrl'
  | 'wasmUrl'
  | 'modules'
  | 'preparedWasmUrl'
  | 'preparedWorkletUrl'
  | 'preparedCompilerUrl'
  | 'onDiagnostic'
> & {
  /** Optional upper bound on active concrete modulation route slots (1..=256). */
  maxModRoutes?: number;
  /** Optional base URL for the `manifold preview` opt-in local OSC/OSCQuery/Remote Touch bridge (default relative `""`). */
  bridgeUrl?: string;
  /**
   * @experimental Remote Full Plugin UI wire mode — subject to refinement before v1 lock.
   * Run as a thin zero-audio remote UI client piped over the Remote Touch WebSocket (auto-enabled when `globalThis.__MANIFOLD_REMOTE_CLIENT__` is present).
   */
  remoteClient?: boolean;
  /**
   * @experimental Remote Full Plugin UI wire mode — subject to refinement before v1 lock.
   * Optional explicit WebSocket URL override for `remoteClient` mode (defaults to `location` + `/__manifold/ws?role=remote`).
   */
  remoteWsUrl?: string;
};

/** Configuration payload for the opt-in `manifold preview` local network control & MCP bridge. */
export interface PreviewNetworkConfig {
  readonly active?: boolean;
  readonly oscEnabled?: boolean;
  readonly oscPort?: number;
  readonly oscBindAddr?: string;
  readonly oscQueryEnabled?: boolean;
  readonly oscQueryPort?: number;
  readonly oscQueryBindAddr?: string;
  readonly oscFeedbackTarget?: string | null;
  readonly remoteUiEnabled?: boolean;
  readonly remoteUiPort?: number;
  readonly remoteBindAddr?: string;
  /** @experimental Opt-in per-plugin Streamable HTTP MCP server (`POST /mcp`). */
  readonly mcpEnabled?: boolean;
  /** @experimental Explicit TCP port for the per-plugin MCP server (`0` = auto). */
  readonly mcpPort?: number;
  /** @experimental Bind address for the per-plugin MCP server (defaults to `127.0.0.1`). */
  readonly mcpBindAddr?: string;
  /** @experimental Optional sticky bearer token when binding MCP on non-loopback interfaces. */
  readonly mcpToken?: string | null;
  readonly bridgeUrl?: string;
  readonly name?: string;
  readonly controls?: readonly Record<string, unknown>[] | Readonly<Record<string, unknown>>;
}

/** Live status snapshot returned by the `manifold preview` local network & MCP bridge. */
export interface PreviewNetworkStatus {
  readonly active: boolean;
  readonly oscEnabled: boolean;
  readonly oscPort: number;
  readonly oscBindAddr?: string;
  readonly oscQueryEnabled: boolean;
  readonly oscQueryUrl: string | null;
  readonly oscQueryBindAddr?: string;
  readonly oscFeedbackTarget?: string | null;
  readonly remoteUiEnabled: boolean;
  readonly remoteUiPort?: number;
  readonly remoteBindAddr?: string;
  readonly remoteUiUrl: string | null;
  /** @experimental Full Plugin UI remote URL when an authored plugin face is served. */
  readonly remoteFullUiUrl?: string | null;
  readonly remoteWsUrl?: string | null;
  readonly reachableUrls?: readonly string[];
  readonly hasFullUi?: boolean;
  readonly hostConnected?: boolean;
  readonly remoteClients: number;
  /** @experimental Whether the opt-in per-plugin MCP HTTP server is active. */
  readonly mcpEnabled?: boolean;
  /** @experimental Bound TCP port for the per-plugin MCP server (`0` when disabled). */
  readonly mcpPort?: number;
  /** @experimental Bound IP address for the per-plugin MCP server. */
  readonly mcpBindAddr?: string;
  /** @experimental Reachable `POST /mcp` endpoint URL when MCP is enabled. */
  readonly mcpUrl?: string | null;
  /** @experimental Bearer token required for non-loopback MCP binds (`null` on loopback). */
  readonly mcpToken?: string | null;
  /** @experimental Stable instance ID registered for `manifold mcp list` / `proxy`. */
  readonly mcpInstanceId?: string | null;
  readonly paramCount: number;
  readonly error: string | null;
}

/**
 * @experimental Remote CPU & quality telemetry snapshot pushed from Host to Remote Client.
 */
export interface RemoteCpuTelemetrySnapshot {
  readonly lastBlockUs: number;
  readonly peakBlockUs: number;
  readonly overrunCount: number;
  readonly quantumUs: number;
  readonly cpuLoad: number;
  readonly avgBlockUs: number;
  readonly avgCpuLoad: number;
  readonly overloadLevel: 0 | 1 | 2;
  readonly overloadEvents: number;
  readonly mode?: string;
  readonly effectiveTier?: 0 | 1 | 2;
  readonly offline?: boolean;
}

/**
 * @experimental Live Host output VU + CPU telemetry snapshot cached on Remote Client.
 */
export interface RemoteMetersSnapshot {
  readonly rms: number;
  readonly peak: number;
  readonly nodeMeters: unknown;
  readonly cpu: RemoteCpuTelemetrySnapshot | null;
}

/** Runs a Device in Web Audio. Uses prepared off-thread execution when cross-origin isolated,
 *  and automatically falls back to AudioWorklet execution in non-isolated pages/iframes. */
export class BrowserDeviceHost {
  constructor(context: AudioContext | null, options?: BrowserDeviceOptions);
  readonly ready: boolean;
  readonly diagnostics: BrowserGraphHost['diagnostics'];
  /** Prepare once; the caller controls its own sources and output routing. In `remoteClient` mode, `device` may be omitted to hydrate directly from the host WebSocket `snapshot`. */
  prepare(device?: Device | null): Promise<this>;
  /**
   * @experimental Zero-lowering Remote UI client wire protocol — subject to refinement before v1 lock.
   * Prepare as an ultra-thin zero-lowering Remote UI client hydrated directly from the host WebSocket `snapshot` (no DSP graph lowering, no AudioContext/Wasm).
   */
  prepareRemote(options?: {
    readonly remoteWsUrl?: string;
    readonly name?: string;
    readonly controls?: readonly Record<string, unknown>[];
    readonly values?: Readonly<Record<string, number>>;
    readonly presets?: readonly Record<string, unknown>[];
    readonly modSources?: readonly Record<string, unknown>[];
    readonly waitForSnapshot?: boolean;
    readonly timeoutMs?: number;
  }): Promise<this>;
  /** Portable project with accepted controls. Await pending edits first. */
  toProjectJson(): string;
  toPresentation(): ReturnType<Device['toPresentation']>;
  /** Compile another Device with the same I/O layout off the audio thread and swap
   *  atomically at the next audio block boundary without stopping audio (prepared mode). */
  replaceDevice(device: Device): Promise<this>;
  connectInput(name: string, source: AudioNode | null, sourceOutput?: number): this;
  connectOutput(name: string, destination: AudioNode, destinationInput?: number): this;
  sendMidi(
    input: string,
    event: (
      | { type: 'noteOnId'; noteId: number; note: number; velocity: number }
      | { type: 'noteOffId'; noteId: number; note: number }
      | {
          type: 'noteExpressionId';
          noteId: number;
          note: number;
          expression: 'tuning' | 'pressure' | 'brightness';
          value: number;
        }
      | {
          type: 'noteOn' | 'noteOff' | 'allNotesOff' | 'pitchBend' | 'controlChange' | 'control';
          controller?: number;
          index?: number;
          value?: number;
          note?: number;
          velocity?: number;
        }
    ) & {
      channel?: number;
      offset?: number;
    },
  ): Promise<EventAdmission | void>;
  /** Accepted control values by name. The object keeps its identity until a value changes. */
  readonly values: Readonly<Record<string, number>>;
  /** Declared control metadata by name (nested Device controls are named 'voice/cutoff'). */
  readonly controls: Readonly<Record<string, DeviceControlInfo>>;
  /** Declared factory presets. */
  readonly presets: readonly DevicePreset[];
  /** Deduplicated content-addressed resource pool adopted from this Device. */
  readonly resourcePool: ResourcePool;
  /** Declared modulation sources (logical list; polyphonic sources include `voiceSlots`). */
  readonly modSources: readonly LiveModSourceInfo[];
  /** Active additive modulation routes (identity-stable frozen snapshot). */
  readonly modRoutes: readonly LiveModRouteInfo[];
  /** Await the runtime's acceptance. Returns the accepted value. Accepts a control reference,
   *  name ('cutoff') or path ('/cutoff'); choice names and true/false for discrete controls. */
  setControl(control: ControlSelector, value: ParameterInput): Promise<number>;
  /** Apply several controls as one acknowledged group. Returns the updated values snapshot. */
  setControls(
    values: Readonly<Record<string, ParameterInput>>,
  ): Promise<Readonly<Record<string, number>>>;
  /** Apply a declared preset by name or a PresetV2 record (restoring values, switches, modRoutes, and pooled resources). */
  loadPreset(
    nameOrV2: string | PresetV2 | PresetV2Input | DevicePreset,
    options?: { readonly pool?: ResourcePool | SerializedResourcePool | null },
  ): Promise<Readonly<Record<string, number>>>;
  /**
   * @experimental Unstable internal prototype — not a supported cross-runtime preset contract.
   * Snapshot current controls, switches, modRoutes, and uploaded resources as a PresetV2 record.
   */
  exportPresetV2(
    name: string,
    options?: {
      readonly category?: string;
      readonly tags?: readonly string[];
      readonly pool?: ResourcePool | null;
      readonly resources?: Readonly<Record<string, ResourceEntryInput | string>>;
      readonly splitSwitches?: boolean;
      readonly includeModRoutes?: boolean;
      readonly includeResources?: boolean;
    },
  ): PresetV2;
  /** The current accepted value. */
  getControl(control: ControlSelector): number;
  /** Called after each accepted change. Returns an unsubscribe function. */
  onControl(listener: (change: ControlChange) => void): () => void;
  /** Subscribe to live modulation route additions/updates/removals. */
  onModulation(listener: (routes: readonly LiveModRouteInfo[]) => void): () => void;
  /** Add or update a live additive modulation route (auto-expands across poly() voices). */
  setModRoute(route: LiveModRouteInput): Promise<LiveModRouteInfo>;
  /** Stage a temporary hover-audition modulation route (call `revertModPreview()` to undo). */
  previewModRoute(route: LiveModRouteInput): Promise<LiveModRouteInfo>;
  /** Revert the active hover-audition modulation preview, if any. */
  revertModPreview(): Promise<boolean>;
  /** Remove a modulation route by id, restoring unmodulated base values. */
  removeModRoute(id: string): Promise<boolean>;
  /** Clear all active modulation routes, restoring unmodulated base values. */
  clearModRoutes(): Promise<boolean>;
  /** Keep registered modulation sources awake for UI telemetry even with zero routes. */
  setModTelemetryActive(active: boolean): Promise<boolean>;
  /** Lock-free SAB flat modulation telemetry snapshot (prepared mode). */
  readModTelemetry(reuse?: ModTelemetryScratch | null): DeviceModTelemetrySnapshot | null;
  /** Async flat modulation telemetry snapshot (works in both prepared and worklet modes). */
  exportModTelemetry(): Promise<DeviceModTelemetrySnapshot | null>;
  /** Take one coherent allocator and active target snapshot, e.g. voices/allocator. */
  exportVoiceTelemetry(
    allocator: string | number | { readonly name: string },
  ): Promise<VoiceTelemetrySnapshot | null>;
  /** Read bounded DSP meter bands for a processor (by ref, key, path, or numeric node ID). */
  readMeters(
    processorOrKey: string | number | { readonly name: string },
    count?: number,
  ): Promise<Float32Array>;
  /** Read bounded DSP meters for many processors in one batched call (lock-free SAB in prepared mode; single MessagePort round-trip fallback). */
  readMetersBatch(
    entries: readonly (
      | string
      | number
      | { readonly name: string }
      | readonly [string | number | { readonly name: string }, number?]
      | Readonly<{ processor: string | number | { readonly name: string }; count?: number }>
    )[],
  ): Promise<Float32Array[]>;
  readMetersBatch<K extends string>(
    entries: Readonly<
      Record<
        K,
        | number
        | string
        | { readonly name: string }
        | readonly [string | number | { readonly name: string }, number?]
        | Readonly<{ processor: string | number | { readonly name: string }; count?: number }>
      >
    >,
  ): Promise<Record<K, Float32Array>>;
  /** Apply a node-defined command (`CustomNode::apply_command`) between audio blocks. */
  sendCommand(
    processorOrKey:
      | string
      | number
      | { readonly name: string }
      | readonly (string | number | { readonly name: string })[],
    opcode: number,
    args?: readonly number[] | Float32Array,
  ): Promise<boolean>;
  /** Upload a generic `manifold-node-v1` resource (`CustomNode::receive_resource`) into a running processor without rebuilding the graph. */
  uploadResource(
    processorOrKey:
      | string
      | number
      | { readonly name: string }
      | readonly (string | number | { readonly name: string })[],
    options: {
      slot?: number;
      kind: number;
      meta?: readonly number[] | Float32Array;
      data?: readonly number[] | Float32Array;
    },
  ): Promise<boolean>;
  /** Hot-swap stereo interleaved Float32 PCM into a running sampler/slicer processor (`slot = 1`, `STEREO_PCM`) with zero graph rebuild. */
  replaceSample(
    processorOrKey: string | number | { readonly name: string },
    pcm: readonly number[] | Float32Array,
    sourceRate?: number,
  ): Promise<boolean>;
  /** Purely compile a high-level `MorphBank` spec against this host's controls and live slot owners without mutating state. */
  compileMorphBank(spec: RtMorphBankSpec): import('./morph-compiler.js').CompiledMorphBank;
  /** Concrete modulation route slots currently reserved by the active RT `MorphBank`. */
  readonly morphBankSlots: readonly number[];
  /** Opaque off-audio editor metadata persisted alongside the active `MorphBank`, if any. */
  getMorphEditorMeta(): unknown;
  /** Subscribe to MorphBank metadata / slot changes (local installs/clears and inbound Remote Touch `snapshot` / `morph-state`). */
  onMorphState(listener: (state: MorphStateEvent) => void): () => void;
  /**
   * @experimental Remote app-sync WebSocket protocol — subject to refinement before v1 lock.
   * Send an opaque JSON-serializable app-sync message over the Remote Touch WebSocket (Host <-> Remotes).
   */
  sendRemoteMessage(payload: unknown): boolean;
  /**
   * @experimental Remote app-sync WebSocket protocol — subject to refinement before v1 lock.
   * Subscribe to inbound opaque `app-message` payloads relayed over the Remote Touch WebSocket.
   */
  onRemoteMessage(
    listener: (payload: unknown, envelope: Readonly<Record<string, unknown>>) => void,
  ): () => void;
  /**
   * @experimental Remote app-sync WebSocket protocol — subject to refinement before v1 lock.
   * Publish the plugin's opaque cached app state (cached for newly joining Remotes and broadcast live).
   */
  setRemoteAppState<T = unknown>(state: T | null): T | null;
  /**
   * @experimental Remote app-sync WebSocket protocol — subject to refinement before v1 lock.
   * Read the latest cached opaque Remote app state.
   */
  getRemoteAppState<T = unknown>(): T | null;
  /** Read bounded non-audio editor UI state (active tab, zoom, drawer layout) persisted across reopen. */
  getEditorState(): Record<string, unknown>;
  /** Merge (or replace) bounded non-audio editor UI state (max 64 KiB JSON). */
  setEditorState(
    patch: Record<string, unknown>,
    options?: { readonly replace?: boolean },
  ): Record<string, unknown>;
  /**
   * @experimental Remote app-sync WebSocket protocol — subject to refinement before v1 lock.
   * Subscribe to cached opaque `app-state` updates (fires on `snapshot` and live `app-state` pushes).
   */
  onRemoteAppState<T = unknown>(listener: (state: T | null) => void): () => void;
  /**
   * @experimental Remote telemetry primitive — subject to refinement before v1 lock.
   * Read the latest Host RMS, peak, nodeMeters, and CPU telemetry cached in Remote Client mode.
   */
  getRemoteMeters(): RemoteMetersSnapshot;
  /**
   * @experimental Remote telemetry primitive — subject to refinement before v1 lock.
   * Subscribe to live Host RMS, peak, nodeMeters, and CPU telemetry pushed over the Remote WebSocket.
   */
  onRemoteMeters(listener: (meters: RemoteMetersSnapshot) => void): () => void;
  /**
   * @experimental Preview MCP / Remote Touch meter telemetry bridge — subject to refinement before v1 lock.
   * Publish live RMS / peak / CPU / custom node meter telemetry to the local preview MCP & Remote Touch bridge.
   */
  publishNetworkMeters(meters: {
    readonly rms?: number;
    readonly peak?: number;
    readonly nodeMeters?: unknown;
    readonly cpu?: Partial<RemoteCpuTelemetrySnapshot> | null;
  }): boolean;
  /** Compile and install a low-level RT `MorphBank` on `NodeId(0)` for audio-thread Voronoi/1D/2D morphing. */
  setMorphBank(spec: RtMorphBankSpec, options?: { readonly slot?: number }): Promise<boolean>;
  /** Move an existing Voronoi morph site `(x, y)` in place on the audio thread (zero alloc). */
  moveMorphSite(idOrIndex: string | number, x: number, y: number, slot?: number): Promise<boolean>;
  /** Update per-parameter morph lock/protect flags live on the audio thread. */
  setMorphLocks(options?: RtMorphLockOptions & { readonly slot?: number }): Promise<boolean>;
  /** Override Voronoi quality pruning tier (`'auto' | null` = follow engine, `'studio' | 'live' | 'eco'`). */
  setMorphQualityTier(
    tier: 'auto' | 'studio' | 'live' | 'eco' | 0 | 1 | 2 | null,
    slot?: number,
  ): Promise<boolean>;
  /** Update RT morph smoothing time constant (ms) and optional silent pre-warm toggle. */
  setMorphSmoothing(ms: number, prewarm?: boolean, slot?: number): Promise<boolean>;
  /** Clear an active RT morph bank and axis binding (`slot = 0..7`, or `-1` for all slots). */
  clearMorphBank(slot?: number): Promise<boolean>;
  /** Transfer a stereo PCM slice directly between two nodes in Rust/Wasm memory (zero JS copy). */
  transferStereoPcmSlice(
    srcNode: string | number | { readonly name: string },
    dstNode: string | number | { readonly name: string },
    options?: {
      readonly framesAgo?: number;
      readonly lengthFrames?: number;
      readonly autoSliceCount?: number;
      readonly sensitivity?: number;
    },
  ): Promise<boolean>;
  /** Read solved RT Voronoi/morph weights, active/pruned bitmasks, and smoothed `(x, y)` cursor. */
  readMorphWeights(slot?: number): Promise<RtMorphWeightsSnapshot>;
  /** Export a generic `manifold-node-v1` resource slice (`CustomNode::export_resource`) from a processor. */
  exportResource(
    processorOrKey: string | number | { readonly name: string },
    options: {
      slot?: number;
      kind: number;
      offset?: number;
      maxMeta?: number;
      maxData?: number;
    },
  ): Promise<{ readonly ok: boolean; readonly meta: Float32Array; readonly data: Float32Array }>;
  /** Copy a stopped `loopCapture` / `loopLayer` stereo PCM take through the bounded chunked snapshot path. */
  snapshotLoop(
    processorOrKey: string | number | { readonly name: string },
  ): Promise<{ readonly sourceRate: number; readonly stereo: Float32Array }>;
  /** Capture a rolling time window (seconds) from a `retrospectiveCapture` node through the bounded staging path. */
  captureWindow(
    processorOrKey: string | number | { readonly name: string },
    window?: number | { readonly windowSeconds: number },
  ): Promise<{ readonly sourceRate: number; readonly stereo: Float32Array }>;
  /** Read the latest chronological stereo PCM window + stereo RMS/peak/correlation from an `audioTap` probe node. */
  readTap(
    processorOrKey: string | number | { readonly name: string },
    frames?: number,
  ): Promise<AudioTapSnapshot>;
  /** Update the sample-accurate audio-thread host transport clock (`midiClip`, `clipPlayer`, `automationLane`, etc.). */
  setTransport(patch?: TransportPatch): Promise<TransportSnapshot>;
  /** Read the live audio-thread host transport state (exact 64-bit PPQ when SAB is active). */
  getTransport(): TransportSnapshot;
  /** Enable or disable universal opt-in zero-CPU idle sleep for bypassed/silent FX branches. */
  setIdleSleep(enabled: boolean): Promise<void>;
  /** Lock-free SAB snapshot of AudioWorklet block time (`lastBlockUs`, `peakBlockUs`, `overrunCount`, `quantumUs`, `cpuLoad`, `avgBlockUs`, `avgCpuLoad`, `overloadLevel`, `overloadEvents`). */
  readCpuTelemetry(options?: {
    readonly resetPeak?: boolean;
  }): import('./graph-host.js').CpuTelemetry | null;
  /** Reset rolling CPU telemetry, peak/overrun counters, and overload hysteresis state. */
  resetCpuTelemetry(): void;
  /** Set adaptive/pinned DSP quality mode (`'auto' | 'studio' | 'live' | 'eco' | 0 | 1 | 2 | 3`). */
  setQualityMode(mode: QualityModeInput): Promise<QualityReport>;
  /** Snapshot active quality mode, effective quality tier, offline state, and CPU overload telemetry. */
  getQualityReport(): QualityReport;
  /** Configure the opt-in `manifold preview` local OSC/OSCQuery/Remote Touch bridge and WebSocket sync. Fails gracefully when no bridge server is present. */
  configureNetwork(config?: PreviewNetworkConfig): Promise<PreviewNetworkStatus>;
  /** Query the current status of the `manifold preview` local network bridge. Fails gracefully when no bridge server is present. */
  getNetworkStatus(options?: { readonly bridgeUrl?: string }): Promise<PreviewNetworkStatus>;
  /** Alias for `close()`. */
  dispose(): Promise<void>;
  /** Disconnect owned routes and dispose the runtime; leave the caller's context open. */
  close(): Promise<void>;
}

/** State snapshot representing Audio Tap. */
export interface AudioTapSnapshot {
  readonly sampleRate: number;
  readonly left: Float32Array;
  readonly right: Float32Array;
  readonly rmsL: number;
  readonly rmsR: number;
  readonly peakL: number;
  readonly peakR: number;
  readonly correlation: number;
}

/** A control by reference, name ('cutoff', 'voice/cutoff') or path ('/cutoff'). */
export type ControlSelector = DeviceControl | string;
/** Type definition for Manifold device control info. */
export interface DeviceControlInfo {
  readonly id: string;
  readonly path: string;
  readonly label: string;
  readonly min: number;
  readonly max: number;
  readonly default: number;
  readonly unit?: string;
  readonly group?: string;
  readonly scale?: ControlScale;
  readonly discrete: boolean;
  readonly choices?: readonly string[];
  readonly choiceValues?: readonly number[];
}
/** Type definition for Manifold control change. */
export interface ControlChange {
  readonly name: string;
  readonly path: string;
  /** The authored reference for root controls; the metadata otherwise. */
  readonly control: DeviceControl | DeviceControlInfo;
  readonly value: number;
  readonly values: Readonly<Record<string, number>>;
}

/** Live modulation source metadata exposed on `BrowserDeviceHost.modSources`. */
export interface LiveModSourceInfo {
  readonly key: string;
  readonly slot: number;
  readonly label: string;
  readonly bipolar: boolean;
  readonly reduction: ModReduction;
  readonly colour?: string;
  readonly voiceScope?: string;
  readonly voiceSlots?: readonly number[];
}

/** Input descriptor for `setModRoute` / `previewModRoute`. */
export interface LiveModRouteInput {
  readonly id?: string;
  readonly src: string | ModSourceDescriptor | LiveModSourceInfo;
  readonly dst: ControlSelector;
  readonly amount: number;
  readonly bipolar?: boolean;
  readonly stereo?: boolean;
  readonly bypass?: boolean;
  readonly power?: number;
  readonly scale?: ModScale;
  readonly min?: number;
  readonly max?: number;
  readonly aux?: string | ModSourceDescriptor | LiveModSourceInfo | null;
  readonly auxAmount?: number;
}

/** Frozen snapshot entry in `BrowserDeviceHost.modRoutes`. */
export interface LiveModRouteInfo {
  readonly id: string;
  readonly src: string;
  readonly dst: string;
  readonly amount: number;
  readonly bipolar: boolean;
  readonly stereo: boolean;
  readonly bypass: boolean;
  readonly power: number;
  readonly scale: ModScale;
  readonly min: number;
  readonly max: number;
  readonly aux: string | null;
  readonly auxAmount: number;
}

/** Decorated flat modulation telemetry snapshot with by-key / by-control lookups. */
export interface DeviceModTelemetrySnapshot extends ModTelemetrySnapshot {
  sourceValue(key: string, voiceIdx?: number): number;
  targetEffective(controlNameOrPath: string, voiceIdx?: number): readonly [number, number] | null;
}

/** Stable for one allocation, even across level changes and zero crossings. */
export interface VoiceFocus {
  readonly allocator: number;
  readonly epoch: number;
  readonly index: number;
  readonly generation: string;
  readonly note: number;
  readonly channel: number;
  readonly noteId: number | null;
  readonly gate: boolean;
  readonly sustained: boolean;
  readonly velocity: number;
}

export type VoiceSelector =
  | 'newest'
  | VoiceFocus
  | { noteId: number }
  | { note: number; channel?: number };
export interface VoiceTelemetrySnapshot {
  /** Sounding voices sorted by descending onset generation. */
  readonly voices: readonly VoiceFocus[];
  focus(selector?: VoiceSelector): VoiceFocus | null;
  targetVoices(
    nameOrPath: string,
  ): readonly { readonly voice: VoiceFocus; readonly value: readonly [number, number] }[];
  targetEffective(nameOrPath: string, selector?: VoiceSelector): readonly [number, number] | null;
  targetRange(nameOrPath: string): {
    readonly count: number;
    readonly min: readonly [number, number];
    readonly max: readonly [number, number];
  } | null;
}

export interface RtMorphSiteSpec {
  readonly id?: string;
  readonly x?: number;
  readonly y?: number;
  readonly values?: Readonly<Record<string, ParameterInput>>;
  readonly switches?: Readonly<Record<string, ParameterInput>>;
  readonly modRoutes?: readonly LiveModRouteInput[];
  readonly preset?: {
    readonly values?: Readonly<Record<string, ParameterInput>>;
    readonly switches?: Readonly<Record<string, ParameterInput>>;
    readonly modRoutes?: readonly LiveModRouteInput[];
  };
}

export interface RtMorphAxisRef {
  readonly nodeId: number;
  readonly paramId: number;
  readonly min: number;
  readonly max: number;
}

export interface RtMorphBankSpec {
  readonly mode?: '1d' | '2d' | 'voronoi' | 0 | 1 | 2;
  readonly sites: readonly RtMorphSiteSpec[];
  readonly axes?: {
    readonly x: ControlSelector | RtMorphAxisRef;
    readonly y?: ControlSelector | RtMorphAxisRef | null;
  } | null;
  readonly smoothingMs?: number;
  readonly prewarm?: boolean;
  readonly locked?: readonly ControlSelector[];
  readonly protected?: readonly ControlSelector[];
  readonly gateMap?: Readonly<Record<string, ControlSelector>>;
  /** Optional opaque off-audio editor metadata round-tripped alongside the persisted bank. */
  readonly editorMeta?: unknown;
  readonly params?: readonly {
    readonly nodeId: number;
    readonly paramId: number;
    readonly discrete?: boolean;
    readonly log?: boolean;
    readonly locked?: boolean;
    readonly protected?: boolean;
    readonly gateControl?: ControlSelector;
    readonly gateParamIndex?: number;
    readonly prewarm?: 'auto' | 'none' | 'gain' | 'linearBlend' | false;
    readonly min: number;
    readonly max: number;
    readonly initial?: number;
    readonly siteValues: readonly number[];
  }[];
  readonly modRoutes?: readonly {
    readonly slot?: number;
    readonly baseCmd?: readonly number[];
    readonly siteDepths: readonly number[];
  }[];
}

export interface RtMorphLockOptions {
  readonly clear?: boolean;
  readonly clearLocked?: boolean;
  readonly clearProtected?: boolean;
  readonly entries?: readonly (
    | { readonly control: ControlSelector; readonly locked?: boolean; readonly protected?: boolean }
    | {
        readonly nodeId: number;
        readonly paramId: number;
        readonly locked?: boolean;
        readonly protected?: boolean;
      }
  )[];
}

export interface MorphStateEvent {
  readonly morphEditorMeta: unknown;
  readonly morphBankSlots: readonly number[];
}

export interface RtMorphWeightsSnapshot {
  readonly active: boolean;
  readonly siteCount: number;
  readonly activeMask: number;
  readonly prunedMask: number;
  readonly x: number;
  readonly y: number;
  readonly weights: Float32Array;
  readonly siteIds: readonly string[];
  readonly editorMeta?: unknown;
}
