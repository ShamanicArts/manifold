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
  return clean;
}

// The author cell is the author's code inside an async function. PsychoScript names every
// session cell `<program>` and reports the innermost stack frame, which for a Manifold error
// is inside the bundled library. So the author's code starts AUTHOR_LINE_OFFSET lines down,
// below the line count of any library cell: a frame past that line is the author's, at
// line - AUTHOR_LINE_OFFSET, and the columns are the author's own.
const AUTHOR_PREFIX = 'return __manifoldRun(async (__manifoldExports) => {';
const AUTHOR_SUFFIX = '\n});';
// Runs inside the VM after the bundle: calls the author function, lowers the Device and
// reports Manifold's own error details (GraphContractError code and suggestions) to the host,
// since PsychoScript's diagnostic keeps only the error's name, message and stack.
const FINISH_CELL = `
function __manifoldDescribe(error) {
  const suggestions = error && error.details && Array.isArray(error.details.suggestions)
    ? error.details.suggestions.map(String)
    : [];
  return {
    name: error && error.name ? String(error.name) : 'Error',
    code: error && error.code ? String(error.code) : null,
    suggestions,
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
    __manifoldReport({ name: 'NoDevice', code: null, suggestions: [] });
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

async function startDeviceSession(ps, options, report) {
  const runtime = ps.Runtime.make({
    limits: runtimeLimits(options),
    globals: () => ({
      __manifoldReport: ps.Host.fn(([details]) => {
        report(details);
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
  return { session };
}

/**
 * Run untrusted Device source (verbatim `.js`, or erasable `.ts` when `typescript` is true)
 * inside PsychoScript and lower it to project JSON. Never throws.
 */
export async function runConfinedDevice(source, options = {}) {
  const { typescript = true } = options;
  let ps;
  try {
    ps = await loadPsychoscript();
  } catch (error) {
    return failure({ kind: 'MissingDependency', message: error.message });
  }

  const prepared = prepareAuthorSource(source, { parseProgram: ps.parseProgram, typescript });
  if (!prepared.ok) return failure(prepared.error);

  let reported = null;
  try {
    const started = await startDeviceSession(ps, options, (details) => {
      reported = details;
    });
    if (started.error) return failure(started.error);

    const cell = AUTHOR_PREFIX + '\n'.repeat(AUTHOR_LINE_OFFSET) + prepared.code + AUTHOR_SUFFIX;
    const result = await withDeadline(options, (signal) =>
      started.session.eval(cell, { typescript, signal }),
    );
    const logs = result.logs ?? [];
    if (!result.ok) {
      const error = locateInAuthor(result.error);
      if (reported?.code) error.code = reported.code;
      if (reported?.suggestions?.length) error.suggestions = reported.suggestions;
      if (reported?.name && error.kind === 'ExecutionFailure') error.kind = reported.name;
      return failure(error, logs);
    }
    const value = result.value;
    if (!value.valid) {
      return failure({ kind: 'InvalidDevice', message: String(value.error) }, logs);
    }
    return {
      ok: true,
      valid: true,
      identity: value.identity,
      project: value.project,
      view: value.view,
      presets: value.presets,
      warnings: value.warnings,
      logs,
    };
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
