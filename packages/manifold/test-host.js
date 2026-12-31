// @ts-self-types="./test-host.d.ts"
// Fast in-memory mock plugin host (`createMockPluginHost`) for testing
// Manifold UIs, controls, custom views, gestures, DAW automation suppression,
// presets, MIDI, editorState, and host context menus with zero AudioWorklet
// or Wasm boot cost.
import { isDevice, lowerDevice } from './device.js';

const MAX_EDITOR_STATE_BYTES = 64 * 1024;

function normalizePath(path) {
  if (typeof path !== 'string' || !path) return '';
  return path.startsWith('/') ? path : `/${path}`;
}

function cloneJsonObject(obj) {
  return JSON.parse(JSON.stringify(obj ?? {}));
}

function mergeEditorStateObject(current, patch, replace) {
  if (!patch || typeof patch !== 'object' || Array.isArray(patch)) {
    throw new TypeError('editorState patch must be a plain JSON object');
  }
  const next = replace ? {} : cloneJsonObject(current);
  for (const [k, v] of Object.entries(patch)) {
    if (v === undefined || v === null) {
      delete next[k];
    } else {
      next[k] = JSON.parse(JSON.stringify(v));
    }
  }
  const bytes = new TextEncoder().encode(JSON.stringify(next)).byteLength;
  if (bytes > MAX_EDITOR_STATE_BYTES) {
    throw new RangeError(
      `editorState exceeds ${MAX_EDITOR_STATE_BYTES} byte limit (${bytes} bytes)`,
    );
  }
  return next;
}

/**
 * Create a deterministic in-memory mock host implementing both the
 * `StartedDevice`/`StartedInstrument` player surface and the
 * `LiveProjectRuntime`/`CustomViewAPI` runtime surface.
 */
export function createMockPluginHost(deviceOrProject, options = {}) {
  const lowered = isDevice(deviceOrProject) ? lowerDevice(deviceOrProject) : null;
  const project = lowered ? lowered.project : (deviceOrProject ?? {});
  const endpoints = project?.endpoints ?? [];
  const initParams = new Map();
  for (const p of project?.signal?.initialParameters ?? []) {
    initParams.set(`${p.nodeId}:${p.id}`, p.value);
  }

  const byPath = new Map();
  const byName = new Map();
  const values = Object.create(null);

  for (let i = 0; i < endpoints.length; i++) {
    const ep = endpoints[i];
    const path = normalizePath(ep.path ?? ep.name ?? `param_${i}`);
    const name = ep.name ?? path.slice(1);
    const min = Number.isFinite(ep.min) ? ep.min : 0;
    const max = Number.isFinite(ep.max) ? ep.max : 1;
    const initial =
      options.initialValues?.[name] ??
      options.initialValues?.[path] ??
      initParams.get(`${ep.nodeId}:${ep.id}`) ??
      ep.default ??
      min;
    const meta = {
      id: 1000 + i,
      nodeId: ep.nodeId,
      parameterId: ep.id,
      name,
      path,
      min,
      max,
      discrete: Boolean(ep.discrete || ep.choices?.length),
      choices: Array.isArray(ep.choices) ? [...ep.choices] : undefined,
    };
    byPath.set(path, meta);
    byName.set(name, meta);
    values[name] = initial;
  }

  const presets = (project?.presets ?? options.presets ?? []).map((p) => ({
    name: p.name,
    values: { ...(p.values ?? {}) },
  }));

  const activeGestures = new Set();
  const controlListeners = new Set();
  const snapshotListeners = new Set();
  let editorState =
    options.editorState && typeof options.editorState === 'object'
      ? mergeEditorStateObject({}, options.editorState, true)
      : {};
  let latestAnalysis = options.analysis ?? { rms: 0, peak: 0, bands: new Float32Array(32) };
  let latestNodeMeters = { ...(options.nodeMeters ?? {}) };
  let latestNetwork = options.network ?? { enabled: false };
  let latestQuality = options.quality ?? { mode: 'auto', effectiveTier: 'studio', avgCpuLoad: 0 };

  const log = {
    gestures: [],
    parameterEdits: [],
    midiEvents: [],
    contextMenus: [],
    requests: [],
    editorStatePatches: [],
  };

  function resolveMeta(nameOrPath) {
    if (typeof nameOrPath !== 'string' || !nameOrPath) return null;
    return byName.get(nameOrPath) ?? byPath.get(normalizePath(nameOrPath)) ?? null;
  }

  function buildSnapshot() {
    const initialParameters = [];
    for (const meta of byPath.values()) {
      initialParameters.push({
        nodeId: meta.nodeId,
        id: meta.parameterId,
        value: values[meta.name],
      });
    }
    return {
      graph: {
        ...project,
        signal: {
          ...(project?.signal ?? {}),
          initialParameters,
        },
      },
      view: lowered?.view ?? [],
      presets,
      editorState: { ...editorState },
      network: latestNetwork,
      quality: latestQuality,
      nodeMeters: { ...latestNodeMeters },
    };
  }

  function emitSnapshot() {
    const snap = buildSnapshot();
    for (const fn of [...snapshotListeners]) fn(snap);
    return snap;
  }

  function commitValue(meta, rawValue, origin) {
    let val = Number(rawValue);
    if (!Number.isFinite(val)) return false;
    val = Math.max(meta.min, Math.min(meta.max, val));
    if (meta.discrete) val = Math.round(val);
    values[meta.name] = val;
    log.parameterEdits.push({ name: meta.name, path: meta.path, value: val, origin });
    const change = {
      name: meta.name,
      path: meta.path,
      value: val,
      normalized: meta.max > meta.min ? (val - meta.min) / (meta.max - meta.min) : 0,
      origin,
    };
    for (const fn of [...controlListeners]) fn(change);
    emitSnapshot();
    return true;
  }

  const host = {
    values,
    log,
    snapshot: buildSnapshot,
    subscribe(listener) {
      if (typeof listener !== 'function') return () => {};
      snapshotListeners.add(listener);
      return () => snapshotListeners.delete(listener);
    },
    onControl(listener) {
      if (typeof listener !== 'function') return () => {};
      controlListeners.add(listener);
      return () => controlListeners.delete(listener);
    },
    async setControl(nameOrPath, value) {
      const meta = resolveMeta(nameOrPath);
      if (!meta) throw new Error(`Unknown control "${nameOrPath}"`);
      return commitValue(meta, value, 'ui');
    },
    async setControls(batch) {
      const entries = Array.isArray(batch) ? batch : Object.entries(batch ?? {});
      for (const item of entries) {
        const [k, v] = Array.isArray(item) ? item : [item.path ?? item.name, item.value];
        const meta = resolveMeta(k);
        if (!meta) throw new Error(`Unknown control "${k}"`);
        commitValue(meta, v, 'ui');
      }
      return true;
    },
    beginGesture(path) {
      const meta = resolveMeta(path);
      if (!meta || activeGestures.has(meta.path)) return false;
      activeGestures.add(meta.path);
      log.gestures.push({ type: 'begin', path: meta.path, id: meta.id });
      return true;
    },
    endGesture(path) {
      const meta = resolveMeta(path);
      if (!meta || !activeGestures.has(meta.path)) return false;
      activeGestures.delete(meta.path);
      log.gestures.push({ type: 'end', path: meta.path, id: meta.id });
      return true;
    },
    isGestureActive(path) {
      const meta = resolveMeta(path);
      return meta ? activeGestures.has(meta.path) : false;
    },
    hasActiveGestures() {
      return activeGestures.size > 0;
    },
    openHostParameterMenu(path, coords = {}) {
      const meta = resolveMeta(path);
      if (!meta) return false;
      log.contextMenus.push({
        path: meta.path,
        id: meta.id,
        x: Math.round(Number(coords?.x ?? 0)),
        y: Math.round(Number(coords?.y ?? 0)),
      });
      return true;
    },
    /** Simulate inbound DAW automation (suppressed while user holds an active gesture). */
    simulateHostAutomation(nameOrPath, value) {
      const meta = resolveMeta(nameOrPath);
      if (!meta) return false;
      if (activeGestures.has(meta.path)) return false;
      return commitValue(meta, value, 'host');
    },
    simulateAnalysis(frame) {
      latestAnalysis = frame ?? null;
      return latestAnalysis;
    },
    simulateNodeMeters(meters) {
      latestNodeMeters = { ...(meters ?? {}) };
      emitSnapshot();
    },
    analysis: () => latestAnalysis,
    nodeMeters: () => ({ ...latestNodeMeters }),
    readMeter(nodeIdOrPath, slot = 0) {
      const v = latestNodeMeters[String(nodeIdOrPath)]?.[slot];
      return typeof v === 'number' && Number.isFinite(v) ? v : null;
    },
    noteOn(note, velocity = 100, channel = 0) {
      log.midiEvents.push({ type: 'noteOn', note, velocity, channel });
    },
    noteOff(note, channel = 0) {
      log.midiEvents.push({ type: 'noteOff', note, channel });
    },
    allNotesOff() {
      log.midiEvents.push({ type: 'allNotesOff' });
    },
    sendMidi(inputOrEvent, maybeEvent) {
      const ev = maybeEvent ?? inputOrEvent;
      log.midiEvents.push(ev);
    },
    async loadPreset(nameOrIndex) {
      const preset =
        typeof nameOrIndex === 'number'
          ? presets[nameOrIndex]
          : presets.find((p) => p.name === nameOrIndex);
      if (!preset) return false;
      for (const [k, v] of Object.entries(preset.values)) {
        const meta = resolveMeta(k);
        if (meta) commitValue(meta, v, 'preset');
      }
      return true;
    },
    getEditorState: () => cloneJsonObject(editorState),
    setEditorState(patch, opts = {}) {
      const replace = Boolean(opts?.replace);
      editorState = mergeEditorStateObject(editorState, patch, replace);
      log.editorStatePatches.push({ patch: cloneJsonObject(patch), replace });
      emitSnapshot();
      return cloneJsonObject(editorState);
    },
    network: () => latestNetwork,
    async configureNetwork(config) {
      latestNetwork = { ...latestNetwork, ...(config ?? {}) };
      emitSnapshot();
      return latestNetwork;
    },
    quality: () => latestQuality,
    async setQualityMode(mode) {
      latestQuality = { ...latestQuality, mode };
      emitSnapshot();
      return latestQuality;
    },
    async request(command) {
      log.requests.push(command);
      if (command?.operation === 'parameter.set') {
        return host.setControl(command.path, command.value);
      }
      if (command?.operation === 'parameter.batch') {
        return host.setControls(command.edits);
      }
      if (command?.operation === 'parameter.beginGesture') {
        return host.beginGesture(command.path);
      }
      if (command?.operation === 'parameter.endGesture') {
        return host.endGesture(command.path);
      }
      if (command?.operation === 'parameter.contextMenu') {
        return host.openHostParameterMenu(command.path, { x: command.x, y: command.y });
      }
      if (command?.operation === 'preset.apply') {
        return host.loadPreset(command.name ?? command.index);
      }
      if (command?.operation === 'editorState.set') {
        return host.setEditorState(command.state, { replace: command.replace });
      }
      return true;
    },
    close() {
      activeGestures.clear();
      controlListeners.clear();
      snapshotListeners.clear();
    },
  };

  return host;
}
