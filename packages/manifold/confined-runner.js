// @ts-self-types="./confined-runner.d.ts"
// @shamanicarts/manifold/confined: run untrusted Device scripts and project controllers inside
// PsychoScript, a confined, resumable JavaScript interpreter.
//
// A confined program has no ambient I/O: no window, document, fetch, fs, process, timers,
// eval, Function, Proxy or Reflect. The only things it can reach are the Manifold authoring
// surface (bundled into the VM, see scripts/generate-confined-bundle.mjs) and the host
// functions passed below. Results never throw: they are `{ ok: true, ... }` or
// `{ ok: false, error: { kind, message, location?, suggestions? } }`.
//
// `psychoscript` is an optional peer dependency, loaded on first use, so importing any other
// entry point of @shamanicarts/manifold never needs it.
import { CONFINED_BUNDLE_CELLS } from './confined-bundle.generated.js';
import { prepareAuthorSource } from './confined-source.js';
import { encodePcmBase64 } from './sample-assets.js';

const DEFAULT_TIMEOUT_MS = 2000;
const DEFAULT_MAX_OUTPUT_BYTES = 16 * 1024 * 1024;
const DEFAULT_MAX_VALUE_DEPTH = 64;

let psychoscriptModule = null;

async function loadPsychoscript() {
  if (psychoscriptModule) return psychoscriptModule;
  try {
    // Keep specifier dynamic so JSR / bundlers never pull optional peer `psychoscript` eagerly.
    const specifier = 'psychoscript';
    psychoscriptModule = await import(specifier);
  } catch (cause) {
    const error = new Error(
      '@shamanicarts/manifold/confined needs the optional peer dependency psychoscript@^0.20.0 ' +
        '(npm install psychoscript)',
    );
    error.cause = cause;
    throw error;
  }
  return psychoscriptModule;
}

// Time is enforced per author cell with an abort signal (see `withDeadline`), not with
// PsychoScript's runtime-wide `timeoutMs`, so the bundled library's own setup cells never
// count against an author's budget.
function runtimeLimits({ limits }) {
  const runtime = {
    maxOutputBytes: DEFAULT_MAX_OUTPUT_BYTES,
    maxValueDepth: DEFAULT_MAX_VALUE_DEPTH,
    ...limits,
  };
  delete runtime.timeoutMs;
  return runtime;
}

function authorTimeout({ timeoutMs, limits }) {
  return limits?.timeoutMs ?? timeoutMs ?? DEFAULT_TIMEOUT_MS;
}

// Runs `evaluate(signal)`; a deadline abort becomes PsychoScript's own TimeoutExceeded
// diagnostic, and a caller's abort stays an AbortError.
async function withDeadline(options, evaluate) {
  const ms = authorTimeout(options);
  const deadline = AbortSignal.timeout(ms);
  const signal = options.signal ? AbortSignal.any([options.signal, deadline]) : deadline;
  try {
    return await evaluate(signal);
  } catch (error) {
    if (error?.name === 'AbortError' && deadline.aborted && !options.signal?.aborted) {
      return {
        ok: false,
        error: { kind: 'TimeoutExceeded', message: `Execution timed out after ${ms}ms.` },
        logs: [],
      };
    }
    throw error;
  }
}

function failure(error, logs = []) {
  return { ok: false, valid: false, error: cleanError(error), logs };
}

function cleanDetails(value, depth = 0, seen = new Set()) {
  if (value === null || typeof value === 'string' || typeof value === 'boolean') return value;
  if (typeof value === 'number') return Number.isFinite(value) ? value : String(value);
  if (value === undefined || depth >= 6) return undefined;
  if (typeof value !== 'object') return undefined;
  if (seen.has(value)) return undefined;
  seen.add(value);
  try {
    if (Array.isArray(value)) {
      const out = [];
      const limit = Math.min(value.length, 128);
      for (let i = 0; i < limit; i++) {
        const item = cleanDetails(value[i], depth + 1, seen);
        if (item !== undefined) out.push(item);
      }
      return out;
    }
    const out = {};
    let count = 0;
    for (const [k, v] of Object.entries(value)) {
      if (count >= 64) break;
      const cleaned = cleanDetails(v, depth + 1, seen);
      if (cleaned !== undefined) {
        out[k] = cleaned;
        count++;
      }
    }
    return out;
  } finally {
    seen.delete(value);
  }
}

function cleanError(error) {
  const clean = {
    kind: String(error?.kind ?? error?.name ?? 'Error'),
    message: String(error?.message ?? error),
  };
  if (error?.code) clean.code = String(error.code);
  if (error?.location) clean.location = { ...error.location };
  if (Array.isArray(error?.suggestions) && error.suggestions.length) {
    clean.suggestions = error.suggestions.map(String);
  }
  if (error?.details && typeof error.details === 'object' && !Array.isArray(error.details)) {
    const details = cleanDetails(error.details);
    if (details && Object.keys(details).length > 0) {
      clean.details = details;
    }
  }
  return clean;
}

// The author cell is the author's code inside an async function. PsychoScript names every
// session cell `<program>` and reports the innermost stack frame, which for a Manifold error
// is inside the bundled library. So the author's code starts AUTHOR_LINE_OFFSET lines down,
// below the line count of any library cell: a frame past that line is the author's, at
// line - AUTHOR_LINE_OFFSET, and the columns are the author's own.
const AUTHOR_PREFIX = 'return __manifoldRun(async (__manifoldExports) => {"use strict";';
const AUTHOR_SUFFIX = '\n});';
// Runs inside the VM after the bundle: locks built-in intrinsics and Manifold's data tables
// so warm sessions can be safely reused across untrusted author scripts, then exposes
// __manifoldRun which lowers the Device and forwards full structured GraphContractError
// details back to the host.
const FINISH_CELL = `
function __manifoldSanitize(value, depth, seen) {
  if (value === null || typeof value === 'string' || typeof value === 'boolean') return value;
  if (typeof value === 'number') return Number.isFinite(value) ? value : String(value);
  if (value === undefined || depth >= 6 || typeof value !== 'object') return undefined;
  if (seen.has(value)) return undefined;
  seen.add(value);
  try {
    if (Array.isArray(value)) {
      const out = [];
      const limit = Math.min(value.length, 128);
      for (let i = 0; i < limit; i++) {
        const item = __manifoldSanitize(value[i], depth + 1, seen);
        if (item !== undefined) out.push(item);
      }
      return out;
    }
    const out = {};
    let count = 0;
    for (const key of Object.keys(value)) {
      if (count >= 64) break;
      const cleaned = __manifoldSanitize(value[key], depth + 1, seen);
      if (cleaned !== undefined) {
        out[key] = cleaned;
        count++;
      }
    }
    return out;
  } finally {
    seen.delete(value);
  }
}
function __manifoldCustomCount() {
  try {
    return typeof Manifold.listCustomNodes === 'function' ? Manifold.listCustomNodes().length : 0;
  } catch {
    return 0;
  }
}
const __manifoldPrototypes = [
  Object.prototype, Array.prototype, Function.prototype,
  String.prototype, Number.prototype, Boolean.prototype,
  Map.prototype, Set.prototype, WeakMap.prototype, WeakSet.prototype,
  RegExp.prototype, Date.prototype, Promise.prototype,
  Error.prototype, TypeError.prototype, RangeError.prototype, SyntaxError.prototype,
  ArrayBuffer.prototype, Uint8Array.prototype, Int16Array.prototype,
  Int32Array.prototype, Float32Array.prototype, Float64Array.prototype,
];
const __manifoldIntrinsicSnapshots = [];
(function __manifoldLockEnvironment() {
  const visited = new Set();
  const deepFreeze = (obj) => {
    if (!obj || typeof obj !== 'object' || visited.has(obj)) return;
    if (obj instanceof Map || obj instanceof Set || obj instanceof WeakMap || obj instanceof WeakSet) return;
    if (ArrayBuffer.isView(obj) || obj instanceof ArrayBuffer) return;
    visited.add(obj);
    try { Object.freeze(obj); } catch {}
    for (const key of Object.keys(obj)) {
      const val = obj[key];
      if (val && typeof val === 'object') deepFreeze(val);
    }
  };
  deepFreeze(Manifold);
  const frozenContainers = [
    Object, Array, Function, String, Number, Boolean,
    Math, JSON, Map, Set, WeakMap, WeakSet, RegExp, Date, Promise,
    Error, TypeError, RangeError, SyntaxError,
    ArrayBuffer, Uint8Array, Int16Array, Int32Array, Float32Array, Float64Array,
  ];
  for (const target of frozenContainers) {
    if (target) try { Object.freeze(target); } catch {}
  }
  for (let i = 0; i < __manifoldPrototypes.length; i++) {
    const proto = __manifoldPrototypes[i];
    if (!proto) continue;
    try { Object.preventExtensions(proto); } catch {}
    let names = [];
    try { names = Object.getOwnPropertyNames(proto); } catch { continue; }
    const snap = [];
    for (const name of names) {
      try {
        const desc = Object.getOwnPropertyDescriptor(proto, name);
        if (desc && 'value' in desc) snap.push([name, desc.value]);
      } catch {}
    }
    __manifoldIntrinsicSnapshots.push([i, names.length, snap]);
  }
})();
function __manifoldCheckIntegrity() {
  if (__manifoldCustomCount() > 0) return false;
  for (let i = 0; i < __manifoldIntrinsicSnapshots.length; i++) {
    const entry = __manifoldIntrinsicSnapshots[i];
    const proto = __manifoldPrototypes[entry[0]];
    try {
      if (Object.getOwnPropertyNames(proto).length !== entry[1]) return false;
    } catch {
      return false;
    }
    const snap = entry[2];
    for (let j = 0; j < snap.length; j++) {
      try {
        const desc = Object.getOwnPropertyDescriptor(proto, snap[j][0]);
        if (!desc || !('value' in desc) || !Object.is(desc.value, snap[j][1])) return false;
      } catch {
        return false;
      }
    }
  }
  return true;
}
function __manifoldDescribe(error) {
  const rawDetails = error && error.details && typeof error.details === 'object' ? error.details : null;
  const suggestions = rawDetails && Array.isArray(rawDetails.suggestions)
    ? rawDetails.suggestions.map(String)
    : [];
  const details = rawDetails ? __manifoldSanitize(rawDetails, 0, new Set()) : null;
  return {
    name: error && error.name ? String(error.name) : 'Error',
    code: error && error.code ? String(error.code) : null,
    suggestions,
    details: details && Object.keys(details).length ? details : null,
    integrityOk: __manifoldCheckIntegrity(),
  };
}
async function __manifoldRun(author) {
  let device;
  try {
    device = await author(Manifold);
  } catch (error) {
    __manifoldReport(__manifoldDescribe(error));
    throw error;
  }
  if (!Manifold.isDevice(device)) {
    __manifoldReport({ name: 'NoDevice', code: null, suggestions: [], details: null, integrityOk: __manifoldCheckIntegrity() });
    throw new TypeError(
      'A confined Device script must \`export default\` (or \`return\`) a Device made with createDevice, createEffect or createInstrument',
    );
  }
  try {
    const lowered = Manifold.lowerDevice(device);
    const validation = device.validate();
    return {
      project: lowered.project,
      view: lowered.view,
      identity: { id: lowered.identity.id, name: lowered.identity.name },
      presets: lowered.project.presets || [],
      warnings: validation.warnings || [],
      valid: validation.valid !== false,
      error: validation.error || null,
      integrityOk: __manifoldCheckIntegrity(),
    };
  } catch (error) {
    __manifoldReport(__manifoldDescribe(error));
    throw error;
  }
}
0`;

const lineCount = (text) => text.split('\n').length;
const AUTHOR_LINE_OFFSET =
  Math.max(...CONFINED_BUNDLE_CELLS.map(lineCount), lineCount(FINISH_CELL)) + 1;

const FRAME = /<program>:(\d+):(\d+)/g;

// Point the diagnostic at the innermost frame in the author's code, and renumber every
// author frame in the message; library frames are labelled `<manifold>`.
function locateInAuthor(error) {
  let location = null;
  const message = String(error.message ?? '').replace(FRAME, (_, rawLine, column) => {
    const line = Number(rawLine);
    if (line <= AUTHOR_LINE_OFFSET) return `<manifold>:${line}:${column}`;
    const authorLine = line - AUTHOR_LINE_OFFSET;
    location ??= { line: authorLine, column: Number(column) };
    return `<program>:${authorLine}:${column}`;
  });
  const located = { ...error, message };
  if (location) located.location = location;
  else delete located.location;
  return located;
}

async function startDeviceSession(ps, options) {
  let activeReporter = null;
  const runtime = ps.Runtime.make({
    limits: runtimeLimits(options),
    globals: () => ({
      __manifoldReport: ps.Host.fn(([details]) => {
        if (activeReporter) activeReporter(details);
        return true;
      }),
    }),
  });
  const session = runtime.experimental.session();
  for (const cell of [...CONFINED_BUNDLE_CELLS, FINISH_CELL]) {
    const result = await session.eval(cell);
    if (!result.ok) {
      return {
        error: {
          ...result.error,
          kind: 'ConfinedRuntimeSetup',
          message: `Manifold could not start inside the confined runtime: ${result.error.message}`,
        },
      };
    }
  }
  const baselineBindingCount = session.bindings().length;
  return {
    session,
    baselineBindingCount,
    setReporter(fn) {
      activeReporter = fn;
    },
  };
}

async function evaluateDeviceInSession(started, preparedCode, options) {
  const { typescript = true } = options;
  let reported = null;
  started.setReporter((details) => {
    reported = details;
  });
  let outcome;
  let dirty = false;
  try {
    const cell = AUTHOR_PREFIX + '\n'.repeat(AUTHOR_LINE_OFFSET) + preparedCode + AUTHOR_SUFFIX;
    const result = await withDeadline(options, (signal) =>
      started.session.eval(cell, { typescript, signal }),
    );
    const logs = result.logs ?? [];
    if (!result.ok) {
      if (result.error?.kind === 'TimeoutExceeded' || reported?.integrityOk !== true) {
        dirty = true;
      }
      const error = locateInAuthor(result.error);
      if (reported?.code) error.code = reported.code;
      if (reported?.suggestions?.length) error.suggestions = reported.suggestions;
      if (reported?.details) error.details = reported.details;
      if (reported?.name && error.kind === 'ExecutionFailure') error.kind = reported.name;
      outcome = failure(error, logs);
    } else {
      const value = result.value;
      if (value?.integrityOk !== true) {
        dirty = true;
      }
      if (!value.valid) {
        outcome = failure({ kind: 'InvalidDevice', message: String(value.error) }, logs);
      } else {
        outcome = {
          ok: true,
          valid: true,
          identity: value.identity,
          project: value.project,
          view: value.view,
          presets: value.presets,
          warnings: value.warnings,
          logs,
        };
      }
    }
  } catch (error) {
    dirty = true;
    outcome = failure({ kind: error?.name ?? 'Error', message: error?.message ?? String(error) });
  } finally {
    started.setReporter(null);
  }
  if (!dirty) {
    try {
      if (started.session.bindings().length !== started.baselineBindingCount) {
        dirty = true;
      }
    } catch {
      dirty = true;
    }
  }
  return { outcome, dirty };
}

/**
 * Create a warm, reusable confined Device runner backed by one pre-loaded, intrinsic-frozen
 * PsychoScript session. Sequential runs skip reloading `CONFINED_BUNDLE_CELLS` (~10ms vs ~600ms),
 * and any timeout, abort, custom-node mutation, or binding drift automatically recycles the VM.
 */
export function createConfinedDeviceRunner(baseOptions = {}) {
  let warm = null;
  let disposed = false;
  let busy = Promise.resolve();

  const serialize = (task) => {
    const run = busy.then(task, task);
    busy = run.then(
      () => {},
      () => {},
    );
    return run;
  };

  const ensureWarm = async (ps, options) => {
    if (warm) return warm;
    const started = await startDeviceSession(ps, options);
    if (started.error) return started;
    warm = started;
    return warm;
  };

  return {
    async warmup() {
      return serialize(async () => {
        if (disposed) throw new Error('Confined device runner has been disposed');
        const ps = await loadPsychoscript();
        const started = await ensureWarm(ps, baseOptions);
        if (started.error) return failure(started.error);
        return { ok: true };
      });
    },
    async run(source, runOptions = {}) {
      const effectiveTimeoutMs =
        runOptions.limits?.timeoutMs ??
        runOptions.timeoutMs ??
        baseOptions.limits?.timeoutMs ??
        baseOptions.timeoutMs;
      const mergedLimits = runtimeLimits({
        limits: { ...(baseOptions.limits ?? {}), ...(runOptions.limits ?? {}) },
      });
      const options = {
        ...baseOptions,
        ...runOptions,
        ...(effectiveTimeoutMs !== undefined ? { timeoutMs: effectiveTimeoutMs } : {}),
        limits: mergedLimits,
      };
      const { typescript = true } = options;
      let ps;
      try {
        ps = await loadPsychoscript();
      } catch (error) {
        return failure({ kind: 'MissingDependency', message: error.message });
      }
      const prepared = prepareAuthorSource(source, { parseProgram: ps.parseProgram, typescript });
      if (!prepared.ok) return failure(prepared.error);

      return serialize(async () => {
        if (disposed) {
          return failure({
            kind: 'RunnerDisposed',
            message: 'Confined device runner has been disposed',
          });
        }
        const started = await ensureWarm(ps, options);
        if (started.error) return failure(started.error);
        const { outcome, dirty } = await evaluateDeviceInSession(started, prepared.code, options);
        if (dirty) warm = null;
        return outcome;
      });
    },
    reset() {
      warm = null;
    },
    dispose() {
      disposed = true;
      warm = null;
    },
  };
}

const MAX_WARM_RUNNERS = 4;
const warmRunnersByLimits = new Map();

function limitsCacheKey(options) {
  const lim = runtimeLimits(options);
  return JSON.stringify(
    Object.keys(lim)
      .sort()
      .map((k) => [k, lim[k]]),
  );
}

function getSharedWarmRunner(options) {
  const key = limitsCacheKey(options);
  let runner = warmRunnersByLimits.get(key);
  if (runner) {
    warmRunnersByLimits.delete(key);
    warmRunnersByLimits.set(key, runner);
    return runner;
  }
  runner = createConfinedDeviceRunner({ limits: runtimeLimits(options) });
  warmRunnersByLimits.set(key, runner);
  while (warmRunnersByLimits.size > MAX_WARM_RUNNERS) {
    const oldestKey = warmRunnersByLimits.keys().next().value;
    warmRunnersByLimits.get(oldestKey)?.dispose();
    warmRunnersByLimits.delete(oldestKey);
  }
  return runner;
}

/**
 * Run untrusted Device source (verbatim `.js`, or erasable `.ts` when `typescript` is true)
 * inside PsychoScript and lower it to project JSON. Never throws.
 *
 * Reuses a warm intrinsic-frozen PsychoScript session by default (`reuseSession: true`);
 * pass `reuseSession: false` for a guaranteed cold single-use VM.
 */
export async function runConfinedDevice(source, options = {}) {
  if (options.reuseSession !== false) {
    const runner = getSharedWarmRunner(options);
    return runner.run(source, options);
  }
  const { typescript = true } = options;
  let ps;
  try {
    ps = await loadPsychoscript();
  } catch (error) {
    return failure({ kind: 'MissingDependency', message: error.message });
  }

  const prepared = prepareAuthorSource(source, { parseProgram: ps.parseProgram, typescript });
  if (!prepared.ok) return failure(prepared.error);

  try {
    const started = await startDeviceSession(ps, options);
    if (started.error) return failure(started.error);
    const { outcome } = await evaluateDeviceInSession(started, prepared.code, options);
    return outcome;
  } catch (error) {
    // AbortError from `signal`, or a PsychoScript defect: still a structured result.
    return failure({ kind: error?.name ?? 'Error', message: error?.message ?? String(error) });
  }
}

// ---------------------------------------------------------------------------------------
// Resumable controller sessions
// ---------------------------------------------------------------------------------------

const HOST_METHODS = [
  'setParameter',
  'setParameterBatch',
  'sendEvent',
  'setRoute',
  'replaceGraph',
  'updateMetadata',
];

/** A host that accepts every command and records it, for headless runs and tests. */
export function createRecordingControllerHost() {
  const commands = [];
  const host = { commands, encodePcmBase64 };
  for (const method of HOST_METHODS) {
    host[method] = (payload) => {
      commands.push({ method, payload });
      return true;
    };
  }
  return host;
}

function controllerRuntime(ps, options) {
  const host = options.host ?? createRecordingControllerHost();
  const hostFunctions = {
    encodePcmBase64: ps.Host.fn(([samples]) =>
      typeof host.encodePcmBase64 === 'function'
        ? host.encodePcmBase64(samples)
        : encodePcmBase64(samples),
    ),
  };
  for (const method of HOST_METHODS) {
    hostFunctions[method] = ps.Host.fn(
      async ([payload]) => {
        if (typeof host[method] !== 'function') return false;
        const accepted = await host[method](payload);
        return accepted === undefined ? true : Boolean(accepted);
      },
      { type: 'async' },
    );
  }
  const runtime = ps.Runtime.make({
    limits: runtimeLimits(options),
    typescript: options.typescript ?? true,
    globals: () => ({ __manifoldHost: hostFunctions }),
  });
  return { runtime, host };
}

const CONTROLLER_START_CELL = `
const __manifoldProject = __manifoldSaved !== null
  ? ManifoldProject.restoreProject(__manifoldHost, __manifoldSaved)
  : ManifoldProject.createProject(__manifoldHost);
0`;
const CONTROLLER_CALL_CELL = `
if (typeof __manifoldProject[__manifoldMethod] !== 'function') {
  throw new TypeError('Controller has no method ' + __manifoldMethod);
}
return await __manifoldProject[__manifoldMethod](...__manifoldArgs);`;

function controllerSession(ps, session, host, options) {
  let busy = null;
  const call = async (method, ...args) => {
    const previous = busy;
    let release;
    busy = new Promise((resolve) => (release = resolve));
    await previous;
    try {
      const result = await withDeadline(options, (signal) =>
        session.eval(CONTROLLER_CALL_CELL, {
          typescript: false,
          signal,
          bindings: { __manifoldMethod: String(method), __manifoldArgs: args },
        }),
      );
      return result.ok
        ? { ok: true, value: result.value, logs: result.logs ?? [] }
        : { ok: false, error: cleanError(result.error), logs: result.logs ?? [] };
    } catch (error) {
      return { ok: false, error: cleanError(error), logs: [] };
    } finally {
      release();
    }
  };
  return {
    host,
    call,
    toProject: () => call('toProject'),
    /** Snapshot the idle session (live closures included) to bytes. */
    async save(options) {
      await busy;
      return ps.toBytes(session.save(options));
    },
  };
}

/**
 * Start a stateful controller from a `var ManifoldProject = ...` bundle (the same IIFE shape a
 * manifold.package carries and native hosts run). `savedProject` restores via
 * `ManifoldProject.restoreProject(host, saved)`; otherwise `createProject(host)` is called.
 * Resolves to `{ ok: true, session }` or `{ ok: false, error }`.
 */
export async function createConfinedControllerSession(bundleSource, options = {}) {
  let ps;
  try {
    ps = await loadPsychoscript();
  } catch (error) {
    return failure({ kind: 'MissingDependency', message: error.message });
  }
  const { runtime, host } = controllerRuntime(ps, options);
  const session = runtime.experimental.session();
  try {
    const loaded = await withDeadline(options, (signal) =>
      session.eval(String(bundleSource) + '\n;0', {
        typescript: options.typescript ?? true,
        signal,
      }),
    );
    if (!loaded.ok) return failure(loaded.error, loaded.logs ?? []);
    const started = await withDeadline(options, (signal) =>
      session.eval(CONTROLLER_START_CELL, {
        typescript: false,
        signal,
        bindings: { __manifoldSaved: options.savedProject ?? null },
      }),
    );
    if (!started.ok) return failure(started.error, started.logs ?? []);
  } catch (error) {
    return failure(error);
  }
  return { ok: true, session: controllerSession(ps, session, host, options) };
}

/**
 * Restore a controller saved with `session.save()` into a fresh runtime. The host functions
 * are re-bound to `options.host`; the controller's JS state continues where it stopped.
 */
export async function restoreConfinedControllerSession(snapshotBytes, options = {}) {
  let ps;
  try {
    ps = await loadPsychoscript();
  } catch (error) {
    return failure({ kind: 'MissingDependency', message: error.message });
  }
  const { runtime, host } = controllerRuntime(ps, options);
  try {
    const session = await runtime.experimental.restore(ps.fromBytes(snapshotBytes));
    return { ok: true, session: controllerSession(ps, session, host, options) };
  } catch (error) {
    return failure({ kind: error?.name ?? 'SnapshotError', message: error?.message });
  }
}
