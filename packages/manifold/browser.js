// @ts-self-types="./browser.d.ts"
import { BrowserDeviceHost } from './device-browser.js';
import { configurePlaybackAudioSession } from './graph-host.js';
import { isDevice, lowerDevice } from './device.js';
import { loadCachedWasm } from './prepared-runtime.js';
import { resolveRequiredPackUrls } from './pack-manifest.js';

export * from './graph-host.js';
export * from './sab-ring.js';
export * from './kit-session.js';
export * from './dual-host.js';
export * from './remote-utils.js';
export { BrowserDeviceHost };

const DEFAULT_START_RESUME_TIMEOUT_MS = 2_500;
const DEFAULT_SESSION_RESUME_TIMEOUT_MS = 1_500;
const MAX_SESSION_DIAGNOSTICS = 32;

function emitDiagnostic(onDiagnostic, phase, error, message) {
  const entry = {
    phase,
    message: message ?? (error instanceof Error ? error.message : String(error ?? phase)),
    error: error ?? null,
    time: Date.now(),
  };
  if (typeof onDiagnostic === 'function') {
    try {
      onDiagnostic(entry);
    } catch {}
  }
  return entry;
}

/**
 * Race `audio.resume()` against a bounded timeout so autoplay blocks never hang
 * indefinitely. Always attaches a late-error handler to `resume()` so rejections
 * settling after timeout/teardown are observed instead of becoming unhandled.
 */
async function resumeContextSafely(
  audio,
  { timeoutMs, throwOnTimeout, timeoutMessage, onDiagnostic },
) {
  if (audio.state === 'running') return 'running';
  let settled = false;
  let timer;
  let resumePromise;
  try {
    resumePromise = Promise.resolve(audio.resume());
  } catch (error) {
    if (throwOnTimeout) throw error;
    emitDiagnostic(onDiagnostic, 'resume-error', error);
    return audio.state;
  }
  // Absorb late rejections once the race has already moved on (e.g. close() after timeout).
  const observedResume = resumePromise.then(
    () => {
      if (!settled) return 'resumed';
      return 'late-resumed';
    },
    (error) => {
      if (settled) {
        emitDiagnostic(onDiagnostic, 'resume-late-error', error);
        return 'late-error';
      }
      throw error;
    },
  );
  try {
    const outcome = await Promise.race([
      observedResume,
      new Promise((resolve, reject) => {
        timer = setTimeout(() => {
          settled = true;
          if (throwOnTimeout) {
            reject(new Error(timeoutMessage));
          } else {
            resolve('timeout');
          }
        }, timeoutMs);
      }),
    ]);
    settled = true;
    if (outcome === 'timeout') {
      emitDiagnostic(onDiagnostic, 'resume-timeout', null, timeoutMessage);
    }
    return outcome;
  } catch (error) {
    settled = true;
    if (throwOnTimeout) throw error;
    emitDiagnostic(onDiagnostic, 'resume-error', error);
    return audio.state;
  } finally {
    clearTimeout(timer);
  }
}

/**
 * Resume iOS Safari / mobile AudioContexts that transition to `interrupted` or `suspended`
 * (phone calls, Siri, backgrounding, route changes): attempts an immediate `audio.resume()`
 * on `interrupted` and arms one-shot `click`/`touchend`/`keydown` gesture recovery listeners
 * until the context returns to `running` or is closed. Never throws or leaves an unhandled
 * rejection. Returns a detach function that removes all listeners.
 */
export function attachAudioContextRecovery(audio, { onDiagnostic } = {}) {
  if (typeof audio?.addEventListener !== 'function') return () => {};
  let armed = false;
  let detached = false;

  const tryResume = () => {
    if (detached || audio.state === 'running' || audio.state === 'closed') return;
    try {
      Promise.resolve(audio.resume())
        .then(() => {
          if (audio.state === 'running') disarm();
        })
        .catch((error) => emitDiagnostic(onDiagnostic, 'resume-error', error));
    } catch (error) {
      emitDiagnostic(onDiagnostic, 'resume-error', error);
    }
  };

  const onGesture = () => {
    if (detached || audio.state === 'running' || audio.state === 'closed') {
      disarm();
      return;
    }
    tryResume();
  };

  const arm = () => {
    if (armed || detached || typeof globalThis.document === 'undefined') return;
    armed = true;
    for (const ev of ['click', 'touchend', 'keydown']) {
      globalThis.document.addEventListener(ev, onGesture, { capture: true, passive: true });
    }
  };

  const disarm = () => {
    if (!armed || typeof globalThis.document === 'undefined') return;
    armed = false;
    for (const ev of ['click', 'touchend', 'keydown']) {
      globalThis.document.removeEventListener(ev, onGesture, true);
    }
  };

  const listener = () => {
    if (audio.state === 'running' || audio.state === 'closed') {
      disarm();
      return;
    }
    arm();
    if (audio.state === 'interrupted') {
      tryResume();
    }
  };

  audio.addEventListener('statechange', listener);
  if (audio.state && audio.state !== 'running' && audio.state !== 'closed') {
    arm();
  }
  return () => {
    detached = true;
    disarm();
    if (typeof audio.removeEventListener === 'function') {
      audio.removeEventListener('statechange', listener);
    }
  };
}

// An AudioNode already identifies its context. Only a standalone instrument
// needs a new one, and only that instrument may close it.
async function start(
  device,
  {
    context,
    output,
    latencyHint = 'playback',
    sampleRate,
    resumeTimeoutMs = DEFAULT_START_RESUME_TIMEOUT_MS,
    waitForResume = true,
    configureAudioSession = true,
    onDiagnostic,
    ...options
  },
  inputs = [],
) {
  const shared = context ?? inputs[0]?.source.context ?? output?.context;
  if (
    inputs.some(({ source }) => source.context !== shared) ||
    (output && output.context !== shared)
  )
    throw new TypeError('Use the same AudioContext for the input, output and device');

  const isRemoteClient = Boolean(options.remoteClient ?? globalThis.__MANIFOLD_REMOTE_CLIENT__);
  if (isRemoteClient) {
    const audio = shared ?? null;
    let host, closing;
    const dispose = async () => {
      await host?.close();
    };
    const close = () => (closing ??= dispose());
    try {
      host = new BrowserDeviceHost(audio, {
        ...options,
        remoteClient: true,
        onDiagnostic,
        configureAudioSession: false,
      });
      await host.prepare(device);
      for (const { name, source } of inputs) host.connectInput(name, source);
      host.connectOutput('audio', output ?? audio?.destination ?? null);
      return { context: audio, host, close };
    } catch (error) {
      try {
        await close();
      } catch (cleanupError) {
        emitDiagnostic(onDiagnostic, 'startup-cleanup', cleanupError);
      }
      throw error;
    }
  }

  const contextOptions = {};
  if (latencyHint !== undefined) contextOptions.latencyHint = latencyHint;
  if (sampleRate !== undefined) contextOptions.sampleRate = sampleRate;
  if (configureAudioSession) {
    configurePlaybackAudioSession((entry) =>
      emitDiagnostic(onDiagnostic, entry.phase, entry.error, entry.message),
    );
  }
  const AudioCtx = globalThis.AudioContext || globalThis.webkitAudioContext;
  const audio = shared ?? new AudioCtx(contextOptions);
  const detachRecovery = attachAudioContextRecovery(audio, { onDiagnostic });
  let host, closing;
  async function dispose() {
    detachRecovery();
    let hostError = null;
    try {
      await host?.close();
    } catch (error) {
      hostError = error;
    }
    if (!shared && audio.state !== 'closed') {
      try {
        await audio.close();
      } catch (error) {
        if (hostError) {
          emitDiagnostic(onDiagnostic, 'close-context', error);
        } else {
          throw error;
        }
      }
    }
    if (hostError) throw hostError;
  }
  const close = () => (closing ??= dispose());

  try {
    host = new BrowserDeviceHost(audio, {
      ...options,
      onDiagnostic,
      configureAudioSession: false,
    });
    // Resume during the gesture, before fetching or compiling the device.
    // Guard against silent hangs when called outside a trusted user gesture (e.g. touch pointerdown on Android).
    if (waitForResume && audio.state !== 'running') {
      await resumeContextSafely(audio, {
        timeoutMs: resumeTimeoutMs,
        throwOnTimeout: true,
        timeoutMessage:
          'AudioContext.resume() did not complete; call startInstrument/startEffect inside a trusted click, touchend, or keydown gesture (avoid touch pointerdown)',
        onDiagnostic,
      });
    }
    await host.prepare(device);
    for (const { name, source } of inputs) host.connectInput(name, source);
    host.connectOutput('audio', output ?? audio.destination);
    return { context: audio, host, close };
  } catch (error) {
    // Preserve the original startup failure even if cleanup/teardown also throws.
    try {
      await close();
    } catch (cleanupError) {
      emitDiagnostic(onDiagnostic, 'startup-cleanup', cleanupError);
    }
    throw error;
  }
}

// The control surface both players share: framework-agnostic reads, writes and
// one subscription. `values` keeps its identity until a control changes, so it
// works directly as a useSyncExternalStore snapshot.
function player(context, host, close, extra = {}) {
  return Object.freeze({
    context,
    get values() {
      return host.values;
    },
    toProjectJson: () => host.toProjectJson(),
    toPresentation: () => host.toPresentation(),
    get ready() {
      return host.ready;
    },
    get controls() {
      return host.controls;
    },
    get presets() {
      return host.presets;
    },
    get modSources() {
      return host.modSources;
    },
    get modRoutes() {
      return host.modRoutes;
    },
    get diagnostics() {
      return host.diagnostics;
    },
    setControl: (control, value) => host.setControl(control, value),
    setControls: (values) => host.setControls(values),
    loadPreset: (nameOrV2, options) => host.loadPreset(nameOrV2, options),
    exportPresetV2: (name, options) => host.exportPresetV2(name, options),
    getControl: (control) => host.getControl(control),
    onControl: (listener) => host.onControl(listener),
    onModulation: (listener) => host.onModulation(listener),
    setModRoute: (route) => host.setModRoute(route),
    previewModRoute: (route) => host.previewModRoute(route),
    revertModPreview: () => host.revertModPreview(),
    removeModRoute: (id) => host.removeModRoute(id),
    clearModRoutes: () => host.clearModRoutes(),
    setModTelemetryActive: (active) => host.setModTelemetryActive(active),
    readModTelemetry: (reuse) => host.readModTelemetry(reuse),
    exportModTelemetry: () => host.exportModTelemetry(),
    exportVoiceTelemetry: (allocator) => host.exportVoiceTelemetry(allocator),
    readMeters: (processorOrKey, count) => host.readMeters(processorOrKey, count),
    readMetersBatch: (entries) => host.readMetersBatch(entries),
    sendCommand: (processorOrKey, opcode, args) => host.sendCommand(processorOrKey, opcode, args),
    uploadResource: (processorOrKey, options) => host.uploadResource(processorOrKey, options),
    replaceSample: (processorOrKey, pcm, sourceRate) =>
      host.replaceSample(processorOrKey, pcm, sourceRate),
    exportResource: (processorOrKey, options) => host.exportResource(processorOrKey, options),
    snapshotLoop: (processorOrKey) => host.snapshotLoop(processorOrKey),
    captureWindow: (processorOrKey, window) => host.captureWindow(processorOrKey, window),
    readTap: (processorOrKey, frames) => host.readTap(processorOrKey, frames),
    setTransport: (patch) => host.setTransport(patch),
    getTransport: () => host.getTransport(),
    setIdleSleep: (enabled) => host.setIdleSleep(enabled),
    readCpuTelemetry: (options) => host.readCpuTelemetry(options),
    resetCpuTelemetry: () => host.resetCpuTelemetry(),
    setQualityMode: (mode) => host.setQualityMode(mode),
    getQualityReport: () => host.getQualityReport(),
    get morphBankSlots() {
      return host.morphBankSlots;
    },
    getMorphEditorMeta: () => host.getMorphEditorMeta(),
    onMorphState: (listener) => host.onMorphState(listener),
    sendRemoteMessage: (payload) => host.sendRemoteMessage(payload),
    onRemoteMessage: (listener) => host.onRemoteMessage(listener),
    setRemoteAppState: (state) => host.setRemoteAppState(state),
    getRemoteAppState: () => host.getRemoteAppState(),
    onRemoteAppState: (listener) => host.onRemoteAppState(listener),
    getRemoteMeters: () => host.getRemoteMeters(),
    onRemoteMeters: (listener) => host.onRemoteMeters(listener),
    publishNetworkMeters: (meters) => host.publishNetworkMeters(meters),
    setMorphBank: (spec, options) => host.setMorphBank(spec, options),
    moveMorphSite: (idOrIndex, x, y, slot) => host.moveMorphSite(idOrIndex, x, y, slot),
    setMorphLocks: (options) => host.setMorphLocks(options),
    setMorphQualityTier: (tier, slot) => host.setMorphQualityTier(tier, slot),
    setMorphSmoothing: (ms, prewarm, slot) => host.setMorphSmoothing(ms, prewarm, slot),
    clearMorphBank: (slot) => host.clearMorphBank(slot),
    transferStereoPcmSlice: (src, dst, options) => host.transferStereoPcmSlice(src, dst, options),
    readMorphWeights: (slot) => host.readMorphWeights(slot),
    configureNetwork: (config) => host.configureNetwork(config),
    getNetworkStatus: (options) => host.getNetworkStatus(options),
    ...extra,
    dispose: close,
    close,
  });
}

export async function startInstrument(instrument, options = {}) {
  if (
    !isDevice(instrument) ||
    instrument.inputs.midi?.signal !== 'midi' ||
    instrument.outputs.audio?.signal !== 'audio'
  )
    throw new TypeError(
      'Expected an instrument with a MIDI input named "midi" and an output named "audio"',
    );
  const { context, host, close } = await start(instrument, options);
  const midi = (event) => host.sendMidi('midi', event);
  return player(context, host, close, {
    noteOn: (note, velocity, channel = 0) => midi({ type: 'noteOn', note, velocity, channel }),
    noteOff: (note, channel = 0) => midi({ type: 'noteOff', note, channel }),
    allNotesOff: (channel = 0) => midi({ type: 'allNotesOff', channel }),
    controlChange: (controller, value, channel = 0) =>
      midi({ type: 'controlChange', controller, value, channel }),
    pitchBend: (value, channel = 0) => midi({ type: 'pitchBend', value, channel }),
    replaceDevice: async (next) => {
      if (
        !isDevice(next) ||
        next.inputs.midi?.signal !== 'midi' ||
        next.outputs.audio?.signal !== 'audio'
      )
        throw new TypeError(
          'Expected an instrument with a MIDI input named "midi" and an output named "audio"',
        );
      await host.replaceDevice(next);
    },
  });
}

export async function startEffect(effect, { input, inputs, ...options } = {}) {
  if (inputs !== undefined && input !== undefined)
    throw new TypeError('Pass either input or named inputs to startEffect, not both');
  if (
    !isDevice(effect) ||
    effect.outputs.audio?.signal !== 'audio' ||
    (inputs === undefined && effect.inputs.audio?.signal !== 'audio')
  )
    throw new TypeError(
      'Expected an effect with an audio input and output named "audio", or pass named inputs',
    );
  if (inputs !== undefined && (!inputs || typeof inputs !== 'object' || Array.isArray(inputs)))
    throw new TypeError('Expected inputs to map bus names to Web Audio sources');
  const routes = Object.entries(inputs ?? { audio: input }).map(([name, source]) => ({
    name,
    source,
  }));
  if (!routes.length) throw new TypeError('Pass at least one Web Audio source to startEffect');
  const ports = effect.inputs;
  for (const { name, source } of routes) {
    if (ports[name]?.signal !== 'audio')
      throw new TypeError(`Unknown audio input "${name}" on ${effect.name}`);
    if (!source?.context || typeof source.connect !== 'function')
      throw new TypeError(`Pass a Web Audio source for input "${name}" to startEffect`);
  }
  const { context, host, close } = await start(effect, options, routes);
  const hasMidi = effect.inputs.midi?.signal === 'midi';
  const midiMethods = hasMidi
    ? {
        sendMidi: (event) => host.sendMidi('midi', event),
        noteOn: (note, velocity, channel = 0) =>
          host.sendMidi('midi', { type: 'noteOn', note, velocity, channel }),
        noteOff: (note, channel = 0) => host.sendMidi('midi', { type: 'noteOff', note, channel }),
        allNotesOff: (channel = 0) => host.sendMidi('midi', { type: 'allNotesOff', channel }),
        controlChange: (controller, value, channel = 0) =>
          host.sendMidi('midi', { type: 'controlChange', controller, value, channel }),
        pitchBend: (value, channel = 0) =>
          host.sendMidi('midi', { type: 'pitchBend', value, channel }),
      }
    : {};
  return player(context, host, close, {
    connectInput: (name, source) => host.connectInput(name, source),
    ...midiMethods,
    replaceDevice: async (next) => {
      if (
        !isDevice(next) ||
        next.outputs.audio?.signal !== 'audio' ||
        routes.some(({ name }) => next.inputs[name]?.signal !== 'audio')
      )
        throw new TypeError(
          'Expected an effect with matching audio inputs and an output named "audio"',
        );
      await host.replaceDevice(next);
    },
  });
}

/** Pre-fetch and compile core + required pack Wasm binaries for a Device before the user gesture. */
export async function preloadDevice(device, options = {}) {
  if (!isDevice(device)) throw new TypeError('Expected a Manifold Device');
  const execution =
    options.execution ??
    (globalThis.crossOriginIsolated && typeof SharedArrayBuffer !== 'undefined'
      ? 'prepared'
      : 'worklet');
  const coreUrl =
    execution === 'prepared'
      ? (options.preparedWasmUrl ?? new URL('./runtime/manifold-prepared.wasm', import.meta.url))
      : (options.wasmUrl ?? new URL('./runtime/manifold.wasm', import.meta.url));
  const { project } = lowerDevice(device);
  const packUrls = resolveRequiredPackUrls(project.signal);
  const userUrls = (options.modules ?? []).filter((m) => typeof m === 'string' || m instanceof URL);
  await Promise.all([
    loadCachedWasm(coreUrl),
    ...packUrls.map((url) => loadCachedWasm(url)),
    ...userUrls.map((url) => loadCachedWasm(url)),
  ]);
}

/** Mobile- & desktop-safe AudioContext lifecycle manager.
 *  Prevents Android touch pointerdown deadlocks, sets iOS playback audioSession,
 *  and automatically recovers from OS route-change / background suspensions. */
export function createAudioSession({
  latencyHint = 'playback',
  sampleRate,
  autoRecover = true,
  resumeTimeoutMs = DEFAULT_SESSION_RESUME_TIMEOUT_MS,
  onDiagnostic,
} = {}) {
  let ctx = null;
  let closed = false;
  let armedDoc = false;
  const listeners = new Set();
  const diagnostics = [];

  function recordDiagnostic(phase, error, message) {
    const entry = emitDiagnostic(onDiagnostic, phase, error, message);
    diagnostics.push(entry);
    if (diagnostics.length > MAX_SESSION_DIAGNOSTICS) {
      diagnostics.shift();
    }
    return entry;
  }

  function emitState() {
    const st = ctx ? ctx.state : closed ? 'closed' : 'idle';
    for (const fn of [...listeners]) {
      try {
        fn(st, ctx);
      } catch (error) {
        recordDiagnostic('state-listener', error);
      }
    }
  }

  function disarmGestureRecovery() {
    if (!armedDoc || typeof globalThis.document === 'undefined') return;
    armedDoc = false;
    for (const ev of ['click', 'touchend', 'keydown']) {
      globalThis.document.removeEventListener(ev, onGestureResume, true);
    }
  }

  function onGestureResume() {
    if (!ctx || closed) {
      disarmGestureRecovery();
      return;
    }
    if (ctx.state === 'running') {
      disarmGestureRecovery();
      return;
    }
    let resumed;
    try {
      resumed = Promise.resolve(ctx.resume());
    } catch (error) {
      recordDiagnostic('gesture-resume', error);
      return;
    }
    resumed
      .then(() => {
        if (ctx?.state === 'running') disarmGestureRecovery();
        emitState();
      })
      .catch((error) => {
        recordDiagnostic('gesture-resume', error);
      });
  }

  function armGestureRecovery() {
    if (armedDoc || closed || !autoRecover || typeof globalThis.document === 'undefined') return;
    armedDoc = true;
    for (const ev of ['click', 'touchend', 'keydown']) {
      globalThis.document.addEventListener(ev, onGestureResume, { capture: true, passive: true });
    }
  }

  function ensureContext() {
    if (closed) throw new Error('AudioSession is closed');
    if (!ctx || ctx.state === 'closed') {
      configurePlaybackAudioSession((entry) =>
        recordDiagnostic(entry.phase, entry.error, entry.message),
      );
      const opts = {};
      if (latencyHint !== undefined) opts.latencyHint = latencyHint;
      if (sampleRate !== undefined) opts.sampleRate = sampleRate;
      const AudioCtx = globalThis.AudioContext || globalThis.webkitAudioContext;
      ctx = new AudioCtx(opts);
      ctx.addEventListener?.('statechange', () => {
        if (ctx && ctx.state !== 'running' && ctx.state !== 'closed') {
          armGestureRecovery();
        } else if (ctx?.state === 'running') {
          disarmGestureRecovery();
        }
        emitState();
      });
      emitState();
    }
    return ctx;
  }

  async function unlock() {
    const audio = ensureContext();
    if (audio.state !== 'running') {
      await resumeContextSafely(audio, {
        timeoutMs: resumeTimeoutMs,
        throwOnTimeout: false,
        timeoutMessage:
          'AudioSession.unlock() timed out waiting for AudioContext.resume(); armed gesture recovery',
        onDiagnostic: (entry) => recordDiagnostic(entry.phase, entry.error, entry.message),
      });
      if (audio.state !== 'running') {
        armGestureRecovery();
      } else {
        disarmGestureRecovery();
      }
      emitState();
    }
    return audio;
  }

  return Object.freeze({
    get context() {
      return ctx;
    },
    get state() {
      return ctx ? ctx.state : closed ? 'closed' : 'idle';
    },
    get diagnostics() {
      return Object.freeze([...diagnostics]);
    },
    unlock,
    preload: (device, opts = {}) => preloadDevice(device, opts),
    startInstrument: async (instrument, opts = {}) => {
      const audio = await unlock();
      return startInstrument(instrument, {
        ...opts,
        context: audio,
        waitForResume: !autoRecover,
        configureAudioSession: false,
        onDiagnostic: (entry) => {
          recordDiagnostic(entry.phase, entry.error, entry.message);
          if (typeof opts.onDiagnostic === 'function') {
            try {
              opts.onDiagnostic(entry);
            } catch {}
          }
        },
      });
    },
    startEffect: async (effect, opts = {}) => {
      const audio = await unlock();
      return startEffect(effect, {
        ...opts,
        context: audio,
        waitForResume: !autoRecover,
        configureAudioSession: false,
        onDiagnostic: (entry) => {
          recordDiagnostic(entry.phase, entry.error, entry.message);
          if (typeof opts.onDiagnostic === 'function') {
            try {
              opts.onDiagnostic(entry);
            } catch {}
          }
        },
      });
    },
    onStateChange(fn) {
      if (typeof fn !== 'function') return () => {};
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    async close() {
      if (closed) return;
      closed = true;
      disarmGestureRecovery();
      const target = ctx;
      ctx = null;
      if (target && target.state !== 'closed') {
        try {
          await target.close();
        } catch (error) {
          recordDiagnostic('close-context', error);
        }
      }
      emitState();
      listeners.clear();
    },
  });
}

// Decode off the playback path so a sample can be prepared before the first gesture.
export async function loadSample(source, { rate = 48000, label = '' } = {}) {
  let bytes;
  if (source instanceof ArrayBuffer) {
    // decodeAudioData detaches its input. The caller may reuse the original bytes.
    bytes = source.slice(0);
  } else {
    const response = await fetch(source);
    if (!response.ok) throw new Error(`Cannot load sample ${source} (HTTP ${response.status})`);
    bytes = await response.arrayBuffer();
  }
  const decoder = new OfflineAudioContext(2, 1, rate);
  const buffer = await decoder.decodeAudioData(bytes);
  if (buffer.numberOfChannels > 2) throw new RangeError('Expected a mono or stereo sample');
  const left = buffer.getChannelData(0);
  const right = buffer.numberOfChannels === 1 ? left : buffer.getChannelData(1);
  const pcm = new Float32Array(buffer.length * 2);
  for (let i = 0; i < buffer.length; i++) {
    pcm[2 * i] = left[i];
    pcm[2 * i + 1] = right[i];
  }
  return { pcm, rate: buffer.sampleRate, label };
}
