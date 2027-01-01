/**
 * Headless dual-host player primitive unifying Browser audio host and
 * zero-lowering Remote Client mode (`remoteClient: true` / `prepareRemote()`).
 * @module
 */

import type { Device } from './device.js';
import type {
  BrowserDeviceHost,
  PreviewNetworkConfig,
  PreviewNetworkStatus,
  RemoteCpuTelemetrySnapshot,
  RemoteMetersSnapshot,
} from './device-browser.js';
import type { BrowserLifecycleDiagnostic } from './graph-host.js';
import type { StartedDevice, StartedInstrument } from './browser.js';

export type DualHostState = 'idle' | 'starting' | 'ready' | 'running' | 'closed';

/** Normalized meters + CPU telemetry returned uniformly in Browser Host and Remote Client modes. */
export interface NormalizedDualHostTelemetry {
  readonly rms: number;
  readonly peak: number;
  readonly nodeMeters: Readonly<Record<string, readonly number[]>>;
  readonly cpu: RemoteCpuTelemetrySnapshot;
  readonly quality: Readonly<Record<string, unknown>>;
  readonly updatedAt: number;
}

/** Options for `createDualHostPlayer`. */
export interface DualHostPlayerOptions {
  /** Pre-built Device instance (required in Browser host mode unless `createDevice` or `hostFactory` is provided). */
  readonly device?: Device | null;
  /** Lazy Device factory invoked only when booting as a Browser audio host (skipped in zero-lowering Remote Client mode). */
  readonly createDevice?: (() => Device | Promise<Device>) | null;
  /** `'instrument'` (default) or `'effect'`. */
  readonly kind?: 'instrument' | 'effect';
  /** Single audio input source for `kind: 'effect'`. */
  readonly input?: AudioNode;
  /** Named audio input sources for `kind: 'effect'`. */
  readonly inputs?: Readonly<Record<string, AudioNode>>;
  /** Override Remote Client detection (defaults to `Boolean(globalThis.__MANIFOLD_REMOTE_CLIENT__)`). */
  readonly remoteClient?: boolean;
  /** Auto-start the Browser audio host in suspended mode on desktop so network/OSC/Remote attach immediately (default `true`). */
  readonly autoStartDesktop?: boolean;
  /** Automatically unlock a suspended `AudioContext` on the first user gesture (default `true`). */
  readonly unlockOnGesture?: boolean;
  /** Automatically tear down on `window` `pagehide` (default `true`). */
  readonly closeOnPageHide?: boolean;
  /** Enable engine idle-sleep after startup in Browser host mode (default `true`). */
  readonly idleSleep?: boolean;
  /** Passed to `startInstrument`/`startEffect` (defaults to `false` for non-blocking desktop attach). */
  readonly waitForResume?: boolean;
  /** Custom DOM gesture events that trigger `ensureRunning()` (default `['pointerdown', 'click', 'touchend', 'keydown']`). */
  readonly gestureEvents?: readonly string[];
  /** Optional custom host factory for testing or custom player wrappers. */
  readonly hostFactory?:
    | ((ctx: {
        readonly isRemoteClient: boolean;
        readonly resolveDevice: () => Promise<Device | null>;
        readonly waitForResume: boolean;
        readonly hostOptions: Record<string, unknown>;
      }) => StartedDevice | StartedInstrument | Promise<StartedDevice | StartedInstrument>)
    | null;
  readonly onReady?: ((player: StartedDevice | StartedInstrument) => void | Promise<void>) | null;
  readonly onError?: ((error: unknown) => void) | null;
  readonly onDiagnostic?: ((entry: BrowserLifecycleDiagnostic) => void) | null;
  readonly [key: string]: unknown;
}

/** Headless dual-host player surface returned by `createDualHostPlayer`. */
export interface DualHostPlayer {
  readonly isRemoteClient: boolean;
  readonly state: DualHostState;
  readonly ready: boolean;
  readonly player: StartedDevice | StartedInstrument | null;
  readonly context: AudioContext | null;
  readonly values: BrowserDeviceHost['values'];
  readonly controls: BrowserDeviceHost['controls'];
  readonly presets: BrowserDeviceHost['presets'];
  readonly modSources: BrowserDeviceHost['modSources'];
  readonly modRoutes: BrowserDeviceHost['modRoutes'];
  readonly morphBankSlots: BrowserDeviceHost['morphBankSlots'];
  start(): Promise<StartedDevice | StartedInstrument>;
  ensureRunning(): Promise<StartedDevice | StartedInstrument>;
  onStateChange(
    listener: (state: DualHostState, player: StartedDevice | StartedInstrument | null) => void,
  ): () => void;
  onControl(listener: Parameters<BrowserDeviceHost['onControl']>[0]): () => void;
  onModulation(listener: Parameters<BrowserDeviceHost['onModulation']>[0]): () => void;
  onMorphState(listener: Parameters<BrowserDeviceHost['onMorphState']>[0]): () => void;
  onRemoteMessage(listener: Parameters<BrowserDeviceHost['onRemoteMessage']>[0]): () => void;
  onRemoteAppState(listener: Parameters<BrowserDeviceHost['onRemoteAppState']>[0]): () => void;
  onRemoteMeters(listener: (snapshot: RemoteMetersSnapshot) => void): () => void;
  getControl(control: string): number | undefined;
  setControl(control: string, value: number | string | boolean): Promise<unknown>;
  setControls(values: Record<string, number | string | boolean>): Promise<unknown>;
  loadPreset(
    nameOrV2: string | Record<string, unknown>,
    options?: Record<string, unknown>,
  ): Promise<unknown>;
  noteOn(note: number, velocity?: number, channel?: number): Promise<unknown>;
  noteOff(note: number, channel?: number): Promise<unknown>;
  allNotesOff(channel?: number): Promise<unknown>;
  controlChange(controller: number, value: number, channel?: number): Promise<unknown>;
  pitchBend(value: number, channel?: number): Promise<unknown>;
  setModRoute(route: Parameters<BrowserDeviceHost['setModRoute']>[0]): Promise<unknown>;
  previewModRoute(route: Parameters<BrowserDeviceHost['previewModRoute']>[0]): Promise<unknown>;
  revertModPreview(): Promise<unknown>;
  removeModRoute(id: string): Promise<unknown>;
  clearModRoutes(): Promise<unknown>;
  setMorphBank(
    spec: Parameters<BrowserDeviceHost['setMorphBank']>[0],
    options?: Parameters<BrowserDeviceHost['setMorphBank']>[1],
  ): Promise<unknown>;
  moveMorphSite(idOrIndex: string | number, x: number, y: number, slot?: number): Promise<unknown>;
  setMorphLocks(options: Parameters<BrowserDeviceHost['setMorphLocks']>[0]): Promise<unknown>;
  setMorphQualityTier(
    tier: 'auto' | 'studio' | 'live' | 'eco' | 0 | 1 | 2 | null,
    slot?: number,
  ): Promise<unknown>;
  setMorphSmoothing(ms: number, prewarm?: boolean, slot?: number): Promise<unknown>;
  clearMorphBank(slot?: number): Promise<unknown>;
  readMorphWeights(slot?: number): ReturnType<BrowserDeviceHost['readMorphWeights']> | null;
  getMorphEditorMeta(): ReturnType<BrowserDeviceHost['getMorphEditorMeta']> | null;
  setQualityMode(mode: Parameters<BrowserDeviceHost['setQualityMode']>[0]): Promise<unknown>;
  getQualityReport(): Readonly<Record<string, unknown>>;
  readCpuTelemetry(options?: { readonly reset?: boolean }): RemoteCpuTelemetrySnapshot;
  getRemoteMeters(): NormalizedDualHostTelemetry;
  getTelemetry(): NormalizedDualHostTelemetry;
  publishNetworkMeters(meters: {
    readonly rms?: number;
    readonly peak?: number;
    readonly nodeMeters?: Record<string, readonly number[]>;
  }): void;
  sendRemoteMessage(payload: unknown): boolean;
  setRemoteAppState(state: unknown): boolean;
  getRemoteAppState(): unknown;
  configureNetwork(config: PreviewNetworkConfig): Promise<PreviewNetworkStatus | undefined>;
  getNetworkStatus(options?: { readonly refresh?: boolean }): Promise<PreviewNetworkStatus | null>;
  readMeters(processorOrKey: unknown, count?: number): Promise<Float32Array | null>;
  readMetersBatch(entries: readonly unknown[]): Promise<readonly unknown[]>;
  readTap(processorOrKey: unknown, frames?: number): Promise<Float32Array | null>;
  sendCommand(processorOrKey: unknown, opcode: number, args?: readonly number[]): Promise<unknown>;
  uploadResource(processorOrKey: unknown, options: Record<string, unknown>): Promise<unknown>;
  transferStereoPcmSlice(
    srcNode: Parameters<BrowserDeviceHost['transferStereoPcmSlice']>[0],
    dstNode: Parameters<BrowserDeviceHost['transferStereoPcmSlice']>[1],
    options?: Parameters<BrowserDeviceHost['transferStereoPcmSlice']>[2],
  ): Promise<unknown>;
  replaceDevice(next: Device): Promise<unknown>;
  dispose(): Promise<void>;
  close(): Promise<void>;
}

/** Create a headless dual-host player unifying Browser host and zero-lowering Remote Client mode. */
export function createDualHostPlayer(options?: DualHostPlayerOptions): DualHostPlayer;
