// @ts-self-types="./dual-host.d.ts"
/**
 * Headless dual-host player primitive unifying Browser audio host and
 * zero-lowering Remote Client mode (`remoteClient: true` / `prepareRemote()`).
 *
 * Zero DOM/modal/panel UI: manages lifecycle, deferred listeners across lazy
 * audio boot, desktop `waitForResume: false` auto-attach, user-gesture unlock,
 * `pagehide` teardown, and normalized meters/CPU telemetry.
 */
import { BrowserDeviceHost } from './device-browser.js';
import { startEffect, startInstrument } from './browser.js';

const EMPTY_OBJECT = Object.freeze({});
const EMPTY_ARRAY = Object.freeze([]);
const DEFAULT_GESTURE_EVENTS = Object.freeze(['pointerdown', 'click', 'touchend', 'keydown']);

function normalizeTelemetry(player, isRemote) {
  if (!player) {
    return {
      rms: 0,
      peak: 0,
      nodeMeters: EMPTY_OBJECT,
      cpu: {
        avgCpuLoad: 0,
        avgBlockUs: 0,
        peakBlockUs: 0,
        quantumUs: 0,
        overloadLevel: 0,
        overloadEvents: 0,
        blockCount: 0,
        effectiveTier: 'studio',
        mode: 'auto',
      },
      quality: {
        mode: 'auto',
        effectiveTier: 'studio',
        avgCpuLoad: 0,
        overloadLevel: 0,
        overloadEvents: 0,
      },
      updatedAt: 0,
    };
  }
  const remoteMeters =
    typeof player.getRemoteMeters === 'function' ? player.getRemoteMeters() : null;
  const cpu =
    (typeof player.readCpuTelemetry === 'function' ? player.readCpuTelemetry() : null) ??
    remoteMeters?.cpu ??
    null;
  const quality = typeof player.getQualityReport === 'function' ? player.getQualityReport() : null;
  return {
    rms: Number.isFinite(remoteMeters?.rms) ? remoteMeters.rms : 0,
    peak: Number.isFinite(remoteMeters?.peak) ? remoteMeters.peak : 0,
    nodeMeters: remoteMeters?.nodeMeters ?? EMPTY_OBJECT,
    cpu: {
      avgCpuLoad: Number.isFinite(cpu?.avgCpuLoad) ? cpu.avgCpuLoad : 0,
      avgBlockUs: Number.isFinite(cpu?.avgBlockUs) ? cpu.avgBlockUs : 0,
      peakBlockUs: Number.isFinite(cpu?.peakBlockUs) ? cpu.peakBlockUs : 0,
      quantumUs: Number.isFinite(cpu?.quantumUs) ? cpu.quantumUs : 0,
      overloadLevel: Number.isFinite(cpu?.overloadLevel) ? cpu.overloadLevel : 0,
      overloadEvents: Number.isFinite(cpu?.overloadEvents) ? cpu.overloadEvents : 0,
      blockCount: Number.isFinite(cpu?.blockCount) ? cpu.blockCount : 0,
      effectiveTier: quality?.effectiveTier ?? cpu?.effectiveTier ?? 'studio',
      mode: quality?.mode ?? cpu?.mode ?? 'auto',
    },
    quality: quality ?? {
      mode: cpu?.mode ?? 'auto',
      effectiveTier: cpu?.effectiveTier ?? 'studio',
      avgCpuLoad: Number.isFinite(cpu?.avgCpuLoad) ? cpu.avgCpuLoad : 0,
      overloadLevel: Number.isFinite(cpu?.overloadLevel) ? cpu.overloadLevel : 0,
      overloadEvents: Number.isFinite(cpu?.overloadEvents) ? cpu.overloadEvents : 0,
    },
    updatedAt: Number.isFinite(remoteMeters?.updatedAt)
      ? remoteMeters.updatedAt
      : isRemote
        ? 0
        : Date.now(),
  };
}

function wrapRemoteHostAsPlayer(host) {
  const sendMidi = (event) => host.sendMidi('midi', event);
  const close = () => host.close();
  return Object.freeze({
    context: null,
    get values() {
      return host.values;
    },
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
    get morphBankSlots() {
      return host.morphBankSlots;
    },
    toProjectJson: () => host.toProjectJson(),
    toPresentation: () => host.toPresentation(),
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
    noteOn: (note, velocity, channel = 0) => sendMidi({ type: 'noteOn', note, velocity, channel }),
    noteOff: (note, channel = 0) => sendMidi({ type: 'noteOff', note, channel }),
    allNotesOff: (channel = 0) => sendMidi({ type: 'allNotesOff', channel }),
    controlChange: (controller, value, channel = 0) =>
      sendMidi({ type: 'controlChange', controller, value, channel }),
    pitchBend: (value, channel = 0) => sendMidi({ type: 'pitchBend', value, channel }),
    dispose: close,
    close,
  });
}

/**
 * Create a headless dual-host controller that transparently runs either as:
 * - A live Browser AudioWorklet/SAB host (`startInstrument` / `startEffect`), or
 * - A zero-lowering Remote Client (`BrowserDeviceHost` + `prepareRemote()`) when
 *   `remoteClient` or `globalThis.__MANIFOLD_REMOTE_CLIENT__` is active.
 */
export function createDualHostPlayer({
  device = null,
  createDevice = null,
  kind = 'instrument',
  input = undefined,
  inputs = undefined,
  remoteClient = undefined,
  autoStartDesktop = true,
  unlockOnGesture = true,
  closeOnPageHide = true,
  idleSleep = true,
  waitForResume = false,
  gestureEvents = DEFAULT_GESTURE_EVENTS,
  hostFactory = null,
  onReady = null,
  onError = null,
  onDiagnostic = null,
  ...hostOptions
} = {}) {
  const isRemoteClient = Boolean(remoteClient ?? globalThis.__MANIFOLD_REMOTE_CLIENT__);
  let state = 'idle';
  let livePlayer = null;
  let bootPromise = null;
  let closed = false;
  let gestureArmed = false;
  let pageHideArmed = false;
  let contextStateListener = null;

  const stateListeners = new Set();
  const controlListeners = new Set();
  const modulationListeners = new Set();
  const morphListeners = new Set();
  const remoteMessageListeners = new Set();
  const remoteAppStateListeners = new Set();
  const remoteMetersListeners = new Set();
  const activeUnsubs = [];

  function setState(next) {
    if (state === next) return;
    state = next;
    for (const fn of [...stateListeners]) {
      try {
        fn(state, livePlayer);
      } catch {}
    }
  }

  function clearActiveSubscriptions() {
    while (activeUnsubs.length > 0) {
      const unsub = activeUnsubs.pop();
      try {
        unsub?.();
      } catch {}
    }
    if (contextStateListener && livePlayer?.context?.removeEventListener) {
      try {
        livePlayer.context.removeEventListener('statechange', contextStateListener);
      } catch {}
    }
    contextStateListener = null;
  }

  function bindDeferredListeners(p) {
    clearActiveSubscriptions();
    const bind = (method, set) => {
      if (typeof p?.[method] !== 'function') return;
      const unsub = p[method]((...args) => {
        for (const fn of [...set]) {
          try {
            fn(...args);
          } catch {}
        }
      });
      if (typeof unsub === 'function') activeUnsubs.push(unsub);
    };
    bind('onControl', controlListeners);
    bind('onModulation', modulationListeners);
    bind('onMorphState', morphListeners);
    bind('onRemoteMessage', remoteMessageListeners);
    bind('onRemoteAppState', remoteAppStateListeners);
    bind('onRemoteMeters', remoteMetersListeners);

    if (p?.context && typeof p.context.addEventListener === 'function') {
      contextStateListener = () => {
        if (closed) return;
        if (p.context.state === 'running') {
          disarmGestureUnlock();
          setState('running');
        } else if (p.context.state !== 'closed') {
          setState('ready');
          armGestureUnlock();
        }
      };
      p.context.addEventListener('statechange', contextStateListener);
    }
  }

  function disarmGestureUnlock() {
    if (!gestureArmed || typeof globalThis.document === 'undefined') return;
    gestureArmed = false;
    for (const ev of gestureEvents) {
      globalThis.document.removeEventListener(ev, onGesture, true);
    }
  }

  function onGesture() {
    if (closed) {
      disarmGestureUnlock();
      return;
    }
    void ensureRunning().catch((err) => {
      if (typeof onError === 'function') {
        try {
          onError(err);
        } catch {}
      }
    });
  }

  function armGestureUnlock() {
    if (
      gestureArmed ||
      closed ||
      isRemoteClient ||
      !unlockOnGesture ||
      typeof globalThis.document === 'undefined'
    ) {
      return;
    }
    gestureArmed = true;
    for (const ev of gestureEvents) {
      globalThis.document.addEventListener(ev, onGesture, { capture: true, passive: true });
    }
  }

  function disarmPageHide() {
    if (!pageHideArmed || typeof globalThis.window === 'undefined') return;
    pageHideArmed = false;
    globalThis.window.removeEventListener('pagehide', onPageHide);
  }

  function onPageHide() {
    void close();
  }

  function armPageHide() {
    if (pageHideArmed || closed || !closeOnPageHide || typeof globalThis.window === 'undefined') {
      return;
    }
    pageHideArmed = true;
    globalThis.window.addEventListener('pagehide', onPageHide);
  }

  async function resolveDevice() {
    if (device) return device;
    if (typeof createDevice === 'function') {
      device = await createDevice();
      return device;
    }
    return null;
  }

  async function start() {
    if (closed) throw new Error('DualHostPlayer is closed');
    if (livePlayer) return livePlayer;
    if (bootPromise) return bootPromise;

    setState('starting');
    armPageHide();

    bootPromise = (async () => {
      try {
        let created;
        if (typeof hostFactory === 'function') {
          created = await hostFactory({
            isRemoteClient,
            resolveDevice,
            waitForResume,
            hostOptions,
          });
        } else if (isRemoteClient) {
          const host = new BrowserDeviceHost(null, {
            ...hostOptions,
            remoteClient: true,
            onDiagnostic,
            configureAudioSession: false,
          });
          await host.prepareRemote();
          created = wrapRemoteHostAsPlayer(host);
        } else {
          const resolvedDevice = await resolveDevice();
          if (!resolvedDevice) {
            throw new TypeError(
              'createDualHostPlayer requires `device` or `createDevice` in Browser host mode',
            );
          }
          const startOpts = {
            ...hostOptions,
            waitForResume,
            onDiagnostic,
          };
          if (kind === 'effect') {
            created = await startEffect(resolvedDevice, {
              ...startOpts,
              ...(input !== undefined ? { input } : {}),
              ...(inputs !== undefined ? { inputs } : {}),
            });
          } else {
            created = await startInstrument(resolvedDevice, startOpts);
          }
          if (idleSleep && typeof created.setIdleSleep === 'function') {
            try {
              await created.setIdleSleep(true);
            } catch {}
          }
        }

        if (closed) {
          try {
            await created.close?.();
          } catch {}
          throw new Error('DualHostPlayer closed during startup');
        }

        livePlayer = created;
        bindDeferredListeners(livePlayer);

        const running = isRemoteClient || livePlayer.context?.state === 'running';
        setState(running ? 'running' : 'ready');
        if (!running) armGestureUnlock();

        if (typeof onReady === 'function') {
          try {
            await onReady(livePlayer);
          } catch {}
        }
        return livePlayer;
      } catch (err) {
        bootPromise = null;
        if (!closed) setState('idle');
        if (typeof onError === 'function') {
          try {
            onError(err);
          } catch {}
        }
        throw err;
      }
    })();

    return bootPromise;
  }

  async function ensureRunning() {
    const p = await start();
    if (isRemoteClient) return p;
    if (p.context && p.context.state !== 'running' && p.context.state !== 'closed') {
      try {
        await p.context.resume();
      } catch {}
    }
    if (p.context?.state === 'running') {
      disarmGestureUnlock();
      setState('running');
    }
    return p;
  }

  async function close() {
    if (closed) return;
    closed = true;
    disarmGestureUnlock();
    disarmPageHide();
    clearActiveSubscriptions();
    const target = livePlayer;
    livePlayer = null;
    bootPromise = null;
    setState('closed');
    stateListeners.clear();
    controlListeners.clear();
    modulationListeners.clear();
    morphListeners.clear();
    remoteMessageListeners.clear();
    remoteAppStateListeners.clear();
    remoteMetersListeners.clear();
    if (target && typeof target.close === 'function') {
      await target.close();
    }
  }

  function subscribe(set) {
    return (listener) => {
      if (typeof listener !== 'function') return () => {};
      set.add(listener);
      return () => set.delete(listener);
    };
  }

  const callWhenReady =
    (method, { requireRunning = false } = {}) =>
    async (...args) => {
      const p = requireRunning ? await ensureRunning() : await start();
      if (typeof p?.[method] !== 'function') return undefined;
      return p[method](...args);
    };

  if (isRemoteClient) {
    void start().catch(() => {});
  } else if (autoStartDesktop) {
    armGestureUnlock();
    void start().catch(() => {});
  } else {
    armGestureUnlock();
  }

  return Object.freeze({
    get isRemoteClient() {
      return isRemoteClient;
    },
    get state() {
      return state;
    },
    get ready() {
      return Boolean(livePlayer?.ready);
    },
    get player() {
      return livePlayer;
    },
    get context() {
      return livePlayer?.context ?? null;
    },
    get values() {
      return livePlayer?.values ?? EMPTY_OBJECT;
    },
    get controls() {
      return livePlayer?.controls ?? EMPTY_OBJECT;
    },
    get presets() {
      return livePlayer?.presets ?? EMPTY_ARRAY;
    },
    get modSources() {
      return livePlayer?.modSources ?? EMPTY_ARRAY;
    },
    get modRoutes() {
      return livePlayer?.modRoutes ?? EMPTY_ARRAY;
    },
    get morphBankSlots() {
      return livePlayer?.morphBankSlots ?? EMPTY_ARRAY;
    },
    start,
    ensureRunning,
    onStateChange: subscribe(stateListeners),
    onControl: subscribe(controlListeners),
    onModulation: subscribe(modulationListeners),
    onMorphState: subscribe(morphListeners),
    onRemoteMessage: subscribe(remoteMessageListeners),
    onRemoteAppState: subscribe(remoteAppStateListeners),
    onRemoteMeters: subscribe(remoteMetersListeners),
    getControl: (control) => livePlayer?.getControl?.(control),
    setControl: callWhenReady('setControl'),
    setControls: callWhenReady('setControls'),
    loadPreset: callWhenReady('loadPreset'),
    noteOn: callWhenReady('noteOn', { requireRunning: true }),
    noteOff: callWhenReady('noteOff'),
    allNotesOff: callWhenReady('allNotesOff'),
    controlChange: callWhenReady('controlChange'),
    pitchBend: callWhenReady('pitchBend'),
    setModRoute: callWhenReady('setModRoute'),
    previewModRoute: callWhenReady('previewModRoute'),
    revertModPreview: callWhenReady('revertModPreview'),
    removeModRoute: callWhenReady('removeModRoute'),
    clearModRoutes: callWhenReady('clearModRoutes'),
    setMorphBank: callWhenReady('setMorphBank'),
    moveMorphSite: callWhenReady('moveMorphSite'),
    setMorphLocks: callWhenReady('setMorphLocks'),
    setMorphQualityTier: callWhenReady('setMorphQualityTier'),
    setMorphSmoothing: callWhenReady('setMorphSmoothing'),
    clearMorphBank: callWhenReady('clearMorphBank'),
    readMorphWeights: (slot) => livePlayer?.readMorphWeights?.(slot) ?? null,
    getMorphEditorMeta: () => livePlayer?.getMorphEditorMeta?.() ?? null,
    setQualityMode: callWhenReady('setQualityMode'),
    getQualityReport: () => normalizeTelemetry(livePlayer, isRemoteClient).quality,
    readCpuTelemetry: (opts) =>
      livePlayer?.readCpuTelemetry?.(opts) ?? normalizeTelemetry(livePlayer, isRemoteClient).cpu,
    getRemoteMeters: () => normalizeTelemetry(livePlayer, isRemoteClient),
    getTelemetry: () => normalizeTelemetry(livePlayer, isRemoteClient),
    publishNetworkMeters: (meters) => livePlayer?.publishNetworkMeters?.(meters),
    sendRemoteMessage: (payload) => livePlayer?.sendRemoteMessage?.(payload) ?? false,
    setRemoteAppState: (nextState) => livePlayer?.setRemoteAppState?.(nextState) ?? false,
    getRemoteAppState: () => livePlayer?.getRemoteAppState?.() ?? null,
    configureNetwork: callWhenReady('configureNetwork'),
    getNetworkStatus: (opts) =>
      livePlayer?.getNetworkStatus ? livePlayer.getNetworkStatus(opts) : Promise.resolve(null),
    readMeters: (processorOrKey, count) =>
      livePlayer?.readMeters ? livePlayer.readMeters(processorOrKey, count) : Promise.resolve(null),
    readMetersBatch: (entries) =>
      livePlayer?.readMetersBatch ? livePlayer.readMetersBatch(entries) : Promise.resolve([]),
    readTap: (processorOrKey, frames) =>
      livePlayer?.readTap ? livePlayer.readTap(processorOrKey, frames) : Promise.resolve(null),
    sendCommand: callWhenReady('sendCommand'),
    uploadResource: callWhenReady('uploadResource'),
    transferStereoPcmSlice: callWhenReady('transferStereoPcmSlice'),
    replaceDevice: callWhenReady('replaceDevice'),
    dispose: close,
    close,
  });
}
