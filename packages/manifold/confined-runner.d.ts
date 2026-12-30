/**
 * Confined PsychoScript sandbox runner for executing untrusted or AI-generated Manifold Device scripts safely.
 * @module
 */

import type { GraphWorkspaceProject, ParameterEdit, PreparedRoute } from './graph-workspace.js';
import type { GraphEvent } from './graph-host.js';
import type { DevicePreset, DeviceValidationWarning, lowerDevice } from './device.js';

/** Budgets for one confined run. */
export interface ConfinedLimits {
  /** Wall-clock milliseconds the author's code may run (default 2000). */
  readonly timeoutMs?: number;
  /** UTF-8 bytes kept from the result and logs (default 16 MiB). */
  readonly maxOutputBytes?: number;
  /** Deepest nesting a value may have crossing the sandbox boundary (default 64). */
  readonly maxValueDepth?: number;
}

/** A structured, never-thrown confined failure, carrying PsychoScript's and Manifold's diagnostics. */
export interface ConfinedError {
  /**
   * `ParseError`, `UnsupportedSyntax`, `UnsupportedImport`, `ReferenceError`, `TypeError`,
   * `TimeoutExceeded`, `GraphContractError`, `InvalidDevice`, `NoDevice`, `ExecutionFailure`, `AbortError`, `MissingDependency`, ...
   */
  readonly kind: string;
  /** Node-style message; syntax errors include the source line with a `^` caret. */
  readonly message: string;
  /** Manifold's contract error code, when the failure came from the Device API. */
  readonly code?: string;
  /** 1-based line and column in the author's own source. */
  readonly location?: { readonly line: number; readonly column: number };
  /** Fuzzy "did you mean" suggestions (misspelled parameters, primitives, imports). */
  readonly suggestions?: readonly string[];
  /** Structured contract details preserved from GraphContractError (`node`, `port`, `parameter`, `bounds`, `expectedSignal`, `actualSignal`, `occupiedBy`, `validMembers`, ...). */
  readonly details?: Readonly<Record<string, unknown>>;
}

/** Type definition for Manifold confined failure. */
export interface ConfinedFailure {
  readonly ok: false;
  readonly valid: false;
  readonly error: ConfinedError;
  readonly logs: readonly string[];
}

/** Type definition for Manifold confined device success. */
export interface ConfinedDeviceSuccess {
  readonly ok: true;
  readonly valid: true;
  readonly identity: { readonly id: string; readonly name: string };
  /** The lowered project JSON, identical to `lowerDevice(device).project` in native ESM. */
  readonly project: GraphWorkspaceProject;
  readonly view: ReturnType<typeof lowerDevice>['view'];
  readonly presets: readonly DevicePreset[];
  readonly warnings: readonly DeviceValidationWarning[];
  readonly logs: readonly string[];
}

/** Structured output returned by Confined Device. */
export type ConfinedDeviceResult = ConfinedDeviceSuccess | ConfinedFailure;

/** Configuration options for Run Confined Device. */
export interface RunConfinedDeviceOptions {
  /** Accept erasable TypeScript (annotations, `interface`, `type`, `as`, ...). Default true. */
  readonly typescript?: boolean;
  /** Shorthand for `limits.timeoutMs`. Default 2000. */
  readonly timeoutMs?: number;
  readonly limits?: ConfinedLimits;
  /** Abort the run; the result is then an `AbortError` failure. */
  readonly signal?: AbortSignal;
  /**
   * Reuse a warm intrinsic-frozen PsychoScript session across calls (default `true`).
   * Pass `false` for a guaranteed cold single-use VM.
   */
  readonly reuseSession?: boolean;
}

/** A warm, reusable confined Device runner backed by one pre-loaded PsychoScript session. */
export interface ConfinedDeviceRunner {
  /** Pre-load the confined bundle into the warm VM ahead of the first `run()`. */
  warmup(): Promise<{ readonly ok: true } | ConfinedFailure>;
  /** Execute untrusted Device source inside the warm VM (never throws). */
  run(source: string, options?: RunConfinedDeviceOptions): Promise<ConfinedDeviceResult>;
  /** Discard the current warm VM so the next `run()` starts fresh. */
  reset(): void;
  /** Dispose the runner and release its VM. */
  dispose(): void;
}

/** Create an explicit warm, reusable confined Device runner. */
export function createConfinedDeviceRunner(
  options?: Omit<RunConfinedDeviceOptions, 'signal' | 'reuseSession'>,
): ConfinedDeviceRunner;

/**
 * Run untrusted Device source — written exactly as a normal `@shamanicarts/manifold` module,
 * with `export default device` or a top-level `return device` — inside PsychoScript with no
 * ambient I/O, and lower it to project JSON. Never throws.
 */
export function runConfinedDevice(
  source: string,
  options?: RunConfinedDeviceOptions,
): Promise<ConfinedDeviceResult>;

/** The host a confined controller reaches as `host` in `createProject(host)` / `restoreProject(host, saved)`. */
export interface ConfinedControllerHost {
  setParameter?(edit: ParameterEdit): unknown;
  setParameterBatch?(edits: readonly ParameterEdit[]): unknown;
  sendEvent?(event: GraphEvent): unknown;
  setRoute?(route: PreparedRoute): unknown;
  replaceGraph?(project: GraphWorkspaceProject): unknown;
  updateMetadata?(project: GraphWorkspaceProject): unknown;
  encodePcmBase64?(samples: Float32Array | readonly number[]): string;
}

/** Type definition for Manifold recording controller host. */
export interface RecordingControllerHost extends Required<ConfinedControllerHost> {
  readonly commands: { readonly method: string; readonly payload: unknown }[];
}

/** A host that accepts and records every command (the default for controller sessions). */
export function createRecordingControllerHost(): RecordingControllerHost;

/** Structured output returned by Confined Call. */
export interface ConfinedCallResult<T = unknown> {
  readonly ok: boolean;
  readonly value?: T;
  readonly error?: ConfinedError;
  readonly logs: readonly string[];
}

/** Type definition for Manifold confined controller session. */
export interface ConfinedControllerSession {
  readonly host: ConfinedControllerHost;
  /** Call a controller method with JSON arguments; the result crosses back as JSON. */
  call<T = unknown>(method: string, ...args: unknown[]): Promise<ConfinedCallResult<T>>;
  toProject(): Promise<ConfinedCallResult<GraphWorkspaceProject>>;
  /** Snapshot the idle session, live closures included, to bytes for `restoreConfinedControllerSession`. */
  save(options?: { readonly maxBytes?: number }): Promise<Uint8Array>;
}

/** Configuration options for Confined Controller. */
export interface ConfinedControllerOptions {
  /** Restore with `ManifoldProject.restoreProject(host, savedProject)` instead of `createProject(host)`. */
  readonly savedProject?: GraphWorkspaceProject | null;
  /** Accept erasable TypeScript in the bundle. Default true. */
  readonly typescript?: boolean;
  readonly timeoutMs?: number;
  readonly limits?: ConfinedLimits;
  /** Where controller commands go. Default: `createRecordingControllerHost()`. */
  readonly host?: ConfinedControllerHost;
}

/** Type definition for Manifold confined controller start. */
export type ConfinedControllerStart =
  | { readonly ok: true; readonly session: ConfinedControllerSession }
  | ConfinedFailure;

/** Start a stateful controller from a `var ManifoldProject = ...` bundle (the manifold.package shape). */
export function createConfinedControllerSession(
  bundleSource: string,
  options?: ConfinedControllerOptions,
): Promise<ConfinedControllerStart>;

/** Resume a controller saved with `session.save()` in a fresh runtime, re-bound to `options.host`. */
export function restoreConfinedControllerSession(
  snapshotBytes: Uint8Array,
  options?: Omit<ConfinedControllerOptions, 'savedProject'>,
): Promise<ConfinedControllerStart>;
