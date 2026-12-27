// @ts-self-types="./prepared-runtime.d.ts"
import { validEventPayload } from './midi-event.js';
import { registerCustomManifest } from './custom-nodes.js';
import { GraphWorkspace } from './graph-workspace.js';
import { nodeCapabilities } from './workspace-validation.js';
import { WORKSPACE_TYPES, configuredWorkspaceType } from './workspace-types.js';
import { resourceTransfers } from './resource-history.js';
import { resolveRequiredPackUrls } from './pack-manifest.js';
import { createSharedControlRing } from './sab-ring.js';
import {
  createTelemetryBank,
  readMeterSlot,
  readModTelemetrySlot,
  readTapSlot,
  resetTelemetryBank,
} from './sab-telemetry.js';
// The caller owns its source and may already have disconnected this exact route.
function disconnectOwnedRoute(source, destination, ...ports) {
  try {
    source.disconnect(destination, ...ports);
  } catch (error) {
    if (error.name !== 'InvalidAccessError') throw error;
  }
}
// Every catalog kind compiles through the same Rust contract; prepared
// execution refuses only the host-internal variants that are not authored.
const LIVE_KINDS = new Set(Object.keys(WORKSPACE_TYPES).filter((kind) => kind !== 'input.monitor'));
const modules = new WeakMap();
const wasmBytesCache = new Map();
const wasmModuleCache = new Map();
let wasmModuleCloneSupported = null;

function canCloneWasmModule(mod) {
  if (wasmModuleCloneSupported !== null) return wasmModuleCloneSupported;
  try {
    const ch = new MessageChannel();
    ch.port1.postMessage(mod);
    ch.port1.close();
    ch.port2.close();
    wasmModuleCloneSupported = true;
  } catch {
    wasmModuleCloneSupported = false;
  }
  return wasmModuleCloneSupported;
}

function allocateSharedWasmMemory() {
  return new WebAssembly.Memory({ initial: 256, maximum: 8192, shared: true });
}

/** Fetch a Wasm binary once per resolved URL across hosts and restarts. */
export function loadCachedWasmBytes(url) {
  const key = String(url);
  let pending = wasmBytesCache.get(key);
  if (!pending) {
    pending = (async () => {
      const response = await fetch(url);
      if (!response.ok) throw new Error(`Wasm fetch failed (${key}): HTTP ${response.status}`);
      return response.arrayBuffer();
    })().catch((error) => {
      wasmBytesCache.delete(key);
      throw error;
    });
    wasmBytesCache.set(key, pending);
  }
  return pending;
}

/** Fetch and compile a Wasm module once per resolved URL across hosts and restarts. */
export function loadCachedWasm(url) {
  const key = String(url);
  let pending = wasmModuleCache.get(key);
  if (!pending) {
    pending = (async () => {
      const bytes = await loadCachedWasmBytes(url);
      const module = await WebAssembly.compile(bytes);
      return { module, bytes };
    })().catch((error) => {
      wasmModuleCache.delete(key);
      throw error;
    });
    wasmModuleCache.set(key, pending);
  }
  return pending;
}

const pause = () => new Promise((resolve) => setTimeout(resolve, 2));
const ioShape = (project) =>
  project.signal.io
    ? JSON.stringify([
        'declared',
        project.signal.io.inputs.map((b) => [b.id, b.channels, b.optional]),
        project.signal.io.outputs.map((b) => [b.id, b.channels, b.optional]),
      ])
    : 'legacy';
function identities(previous, next) {
  if (!previous) return [];
  const namedOld = new Map((previous.instances ?? []).map((entry) => [entry.path, entry.nodeId]));
  const namedOldIds = new Set(namedOld.values());
  const namedNext = new Map((next.instances ?? []).map((entry) => [entry.nodeId, entry.path]));
  const oldKinds = new Map(previous.signal.nodes.map((node) => [node.id, node.type]));
  return next.signal.nodes.flatMap((node) => {
    const previousId = namedNext.has(node.id)
      ? namedOld.get(namedNext.get(node.id))
      : !namedOldIds.has(node.id)
        ? node.id
        : undefined;
    return previousId !== undefined && oldKinds.get(previousId) === node.type
      ? [{ nextId: node.id, previousId }]
      : [];
  });
}
function inheritance(previous, next, identity) {
  if (!previous) return [];
  const old = new Map(
    previous.signal.initialParameters.map((p) => [`${p.nodeId}:${p.id}`, p.value]),
  );
  const nodes = new Map(identity.map((pair) => [pair.nextId, pair.previousId]));
  const bounds = (project) => {
    const ranges = new Map();
    for (const node of project.signal.nodes) {
      // Parameter-less kinds (output, midi-input, cv-feedback…) have no array.
      for (const parameter of configuredWorkspaceType(node).parameters ?? []) {
        ranges.set(`${node.id}:${parameter.id}`, [parameter.min, parameter.max]);
      }
    }
    for (const endpoint of project.endpoints ?? []) {
      ranges.set(`${endpoint.nodeId}:${endpoint.id}`, [endpoint.min, endpoint.max]);
    }
    return ranges;
  };
  const oldBounds = bounds(previous);
  const newBounds = bounds(next);
  return next.signal.initialParameters.flatMap((parameter) => {
    const previousId = nodes.get(parameter.nodeId);
    const key = `${previousId}:${parameter.id}`;
    const oldRange = oldBounds.get(key);
    const newRange = newBounds.get(`${parameter.nodeId}:${parameter.id}`);
    return previousId !== undefined &&
      old.has(key) &&
      Math.fround(old.get(key)) === Math.fround(parameter.value) &&
      oldRange &&
      newRange &&
      oldRange[0] === newRange[0] &&
      oldRange[1] === newRange[1]
      ? [{ nextId: parameter.nodeId, id: parameter.id, previousId }]
      : [];
  });
}
function loopTransfers(previous, next, identity, inherited, sampleRate) {
  const oldAssets = new Map((previous?.assets ?? []).map((asset) => [asset.nodeId, asset]));
  const newAssets = new Map((next.assets ?? []).map((asset) => [asset.nodeId, asset]));
  return identity.flatMap((pair) => {
    const node = next.signal.nodes.find((node) => node.id === pair.nextId);
    const caps = nodeCapabilities(node);
    if (!caps.captureRing && !caps.loopLayer) return [];
    const previousNode = previous.signal.nodes.find((node) => node.id === pair.previousId);
    const frames = (node) => Math.round(Math.fround(Math.fround(sampleRate) * Math.fround(node.a)));
    if (frames(node) !== frames(previousNode)) return [];
    const old = oldAssets.get(pair.previousId);
    const asset = newAssets.get(pair.nextId);
    // A changed decoded take is an explicit resource replacement. Labels and
    // numeric IDs are presentation/identity metadata, not PCM differences.
    if (
      Boolean(old) !== Boolean(asset) ||
      (asset &&
        (old.sourceRate !== asset.sourceRate ||
          old.frames !== asset.frames ||
          old.pcmF32Base64 !== asset.pcmF32Base64))
    )
      return [];
    return [
      {
        ...pair,
        parameters: next.signal.initialParameters
          .filter((p) => p.nodeId === pair.nextId)
          .map((parameter) => ({
            ...parameter,
            inherit: inherited.some((p) => p.nextId === pair.nextId && p.id === parameter.id),
          })),
      },
    ];
  });
}

function buildParamLookup(project) {
  const names = new Map((project.instances ?? []).map((entry) => [entry.nodeId, entry.path]));
  const endpoints = new Map((project.endpoints ?? []).map((ep) => [`${ep.nodeId}:${ep.id}`, ep]));
  const lookup = new Map();
  for (const node of project.signal.nodes) {
    const path = names.get(node.id) ?? null;
    for (const spec of configuredWorkspaceType(node).parameters ?? []) {
      const key = `${node.id}:${spec.id}`;
      lookup.set(key, {
        kind: node.type,
        path,
        spec,
        endpoint: endpoints.get(key) ?? null,
      });
    }
  }
  return lookup;
}

export function buildEventLookup(project) {
  const names = new Map((project.instances ?? []).map((entry) => [entry.nodeId, entry.path]));
  const lookup = new Map();
  for (const node of project.signal.nodes) {
    const acceptsMidi =
      PREPARED_EVENT_TARGETS.has(node.type) ||
      Boolean(
        configuredWorkspaceType(node).customSpec?.inputs?.some((port) => port.signal === 'midi'),
      );
    if (acceptsMidi) {
      lookup.set(node.id, {
        nodeId: node.id,
        targetType: node.type,
        path: names.get(node.id) ?? null,
      });
    }
  }
  return lookup;
}

function snapEndpointRange(value, low, high) {
  const lowTol = Math.max(1e-6, Math.abs(low) * 1e-6);
  const highTol = Math.max(1e-6, Math.abs(high) * 1e-6);
  if (value < low && low - value <= lowTol) return low;
  if (value > high && value - high <= highTol) return high;
  return value;
}

function validateParamEdit(entry, nodeId, id, value) {
  if (!entry) throw new Error(`Invalid node parameter ${nodeId}:${id}`);
  const { spec, endpoint } = entry;
  const snappedSpec =
    !spec.discrete && !spec.choices && Number.isFinite(value)
      ? snapEndpointRange(value, spec.min, spec.max)
      : value;
  if (
    !Number.isFinite(snappedSpec) ||
    (spec.discrete && !Number.isInteger(snappedSpec)) ||
    (spec.choices
      ? !Number.isInteger(snappedSpec) ||
        !(spec.choiceValues ?? spec.choices.map((_, index) => index)).includes(snappedSpec)
      : snappedSpec < spec.min || snappedSpec > spec.max)
  ) {
    throw new Error(`Invalid ${entry.kind} parameter ${id}`);
  }
  const snapped =
    endpoint && !spec.discrete && !spec.choices
      ? snapEndpointRange(snappedSpec, endpoint.min, endpoint.max)
      : snappedSpec;
  if (endpoint && (snapped < endpoint.min || snapped > endpoint.max)) {
    throw new Error(`Value exceeds published range for ${endpoint.path}`);
  }
  return snapped;
}

/** Internal device/scheduling adapter used by the public BrowserGraphHost. */
const PREPARED_EVENT_TARGETS = new Set([
  'midi-input',
  'midi-transpose',
  'voice-synth',
  'sample-region',
  'sample-instrument',
  'sample-slicer',
  'control-input',
  'link-clock',
]);

export const QUALITY_MODES = Object.freeze(['auto', 'studio', 'live', 'eco']);

export function normalizeQualityMode(mode) {
  if (typeof mode === 'number') {
    if (Number.isInteger(mode) && mode >= 0 && mode < QUALITY_MODES.length) {
      return { mode, name: QUALITY_MODES[mode] };
    }
    throw new RangeError(`Invalid quality mode: ${mode}`);
  }
  if (typeof mode === 'string') {
    const idx = QUALITY_MODES.indexOf(mode.trim().toLowerCase());
    if (idx >= 0) return { mode: idx, name: QUALITY_MODES[idx] };
  }
  throw new RangeError(`Invalid quality mode: ${mode}`);
}

let activeRuntimeObserver = null;

/** Capture a PreparedGraphRuntime created synchronously inside `fn`. */
export function observePreparedRuntimeCreation(fn) {
  let created = null;
  const prev = activeRuntimeObserver;
  activeRuntimeObserver = (rt) => {
    created = rt;
    prev?.(rt);
  };
  try {
    const value = fn();
    return { value, runtime: created };
  } finally {
    activeRuntimeObserver = prev;
  }
}

export class PreparedGraphRuntime {
  constructor(
    context,
    {
      wasmUrl,
      workletUrl = new URL('./prepared-processor.js', import.meta.url),
      compilerUrl = null,
      modules = [],
    } = {},
  ) {
    this.context = context;
    this.wasmUrl = wasmUrl;
    this.workletUrl = workletUrl;
    this.compilerUrl = compilerUrl;
    // manifold-node-v1 modules: caller `modules` plus packs resolved per graph.
    // Each is compiled once here, then instantiated by the compiler Worker
    // (shadow, for preparation) and by the AudioWorklet (audio owner).
    this.userModules = Array.isArray(modules) ? [...modules] : [];
    this.nodeModules = [];
    this.nodeModuleKeys = new Map();
    this.externalTypes = new Set();
    this.requests = new Map();
    this.nextRequest = 1;
    this.busy = false;
    this.routePending = false;
    this.closed = false;
    this.ready = false;
    this.current = null;
    this.pendingPublication = null;
    this.commandTail = Promise.resolve();
    // Control SAB (36 Int32 words): 0..17 graph/event counters, 18..23 transport seqlock,
    // 24..27 instantaneous CPU/overrun telemetry, 28..31 rolling avg CPU & overload state,
    // 32..33 QualityMode (0..3) & effective QualityTier (0..2), 34..35 reserved.
    this.control = new Int32Array(new SharedArrayBuffer(36 * 4));
    this.qualityMode = 0;
    this.transportScratchF64 = new Float64Array(1);
    this.transportScratchI32 = new Int32Array(this.transportScratchF64.buffer);
    this.transportState = {
      playing: false,
      tempoBpm: 120,
      ppq: 0,
      timeSigNum: 4,
      timeSigDen: 4,
      loopStart: 0,
      loopEnd: 16,
      loopEnabled: false,
      valid: false,
    };
    this.controlRing = createSharedControlRing(1024);
    this.portParamOpsInFlight = 0;
    this.telemetry = createTelemetryBank();
    this.closePromise = null;
    this.compilerFailed = false;
    this.processorFailed = false;
    this.busSources = new Map();
    this.ioShape = null;
    this.rollbackPool = new Map();
    activeRuntimeObserver?.(this);
  }
  get diagnostics() {
    return {
      execution: 'prepared',
      audioBlocks: Atomics.load(this.control, 0),
      rustProcessedBlocks: Atomics.load(this.control, 8),
      publications: Atomics.load(this.control, 10),
      rustProcessingFailures: Atomics.load(this.control, 3),
      rustCallbackAllocations: Atomics.load(this.control, 5),
      rustCallbackDeallocations: Atomics.load(this.control, 6),
      lastTransferredNodes: Atomics.load(this.control, 4),
      lastPublicationContextFrame: Atomics.load(this.control, 9),
      outputLatencyBlocks: 0,
      memoryBytes: this.memory?.buffer.byteLength ?? 0,
      lastPreparationMs: this.lastEdit?.preparationMs ?? null,
      lastPublicationMs: this.lastEdit?.totalMs ?? null,
      compilerFailed: this.compilerFailed,
      processorFailed: this.processorFailed,
      eventsAdmitted: Atomics.load(this.control, 11),
      eventsConsumed: Atomics.load(this.control, 12),
      eventsCancelled: Atomics.load(this.control, 13),
      eventsRejected: Atomics.load(this.control, 14),
      eventsPending: Atomics.load(this.control, 15),
      lastEventContextFrame: Atomics.load(this.control, 16),
      renderQuantum: Atomics.load(this.control, 17) || 128,
      ...this.readCpuTelemetry(),
    };
  }
  readCpuTelemetry({ resetPeak = false } = {}) {
    const fallbackQuantumUs = Math.max(
      1,
      Math.round(
        ((this.control && this.control.length > 17 ? Atomics.load(this.control, 17) || 128 : 128) /
          (this.context?.sampleRate || 48000)) *
          1_000_000,
      ),
    );
    if (!this.control || this.control.length < 28) {
      return {
        lastBlockUs: 0,
        peakBlockUs: 0,
        overrunCount: 0,
        quantumUs: fallbackQuantumUs,
        cpuLoad: 0,
        avgBlockUs: 0,
        avgCpuLoad: 0,
        overloadLevel: 0,
        overloadEvents: 0,
      };
    }
    const lastBlockUs = Atomics.load(this.control, 24);
    const peakBlockUs = resetPeak
      ? Atomics.exchange(this.control, 25, lastBlockUs)
      : Atomics.load(this.control, 25);
    const overrunCount = Atomics.load(this.control, 26);
    const quantumUs = Atomics.load(this.control, 27) || fallbackQuantumUs;
    const cpuLoad = quantumUs > 0 ? lastBlockUs / quantumUs : 0;
    const hasRolling = this.control.length >= 32;
    const avgBlockUs = hasRolling ? Atomics.load(this.control, 28) : 0;
    const avgCpuLoad = hasRolling ? Atomics.load(this.control, 29) / 10000 : 0;
    const rawLevel = hasRolling ? Atomics.load(this.control, 30) : 0;
    const overloadLevel = rawLevel === 1 ? 1 : rawLevel >= 2 ? 2 : 0;
    const overloadEvents = hasRolling ? Atomics.load(this.control, 31) : 0;
    return {
      lastBlockUs,
      peakBlockUs,
      overrunCount,
      quantumUs,
      cpuLoad,
      avgBlockUs,
      avgCpuLoad,
      overloadLevel,
      overloadEvents,
    };
  }
  /** Reset rolling CPU telemetry, peak/overrun counters, and hysteresis overload state. */
  resetCpuTelemetry() {
    if (this.control && this.control.length >= 28) {
      Atomics.store(this.control, 24, 0);
      Atomics.store(this.control, 25, 0);
      Atomics.store(this.control, 26, 0);
      if (this.control.length >= 32) {
        Atomics.store(this.control, 28, 0);
        Atomics.store(this.control, 29, 0);
        Atomics.store(this.control, 30, 0);
        Atomics.store(this.control, 31, 0);
      }
    }
    if (this.node && !this.closed && !this.processorFailed) {
      this.node.port.postMessage({ type: 'reset-cpu-telemetry' });
    }
  }
  /** Set adaptive/pinned QualityMode ('auto' | 'studio' | 'live' | 'eco' | 0 | 1 | 2 | 3). */
  async setQualityMode(mode) {
    const { mode: modeNum } = normalizeQualityMode(mode);
    this.qualityMode = modeNum;
    const cpu = this.readCpuTelemetry();
    const fallbackTier = modeNum === 0 ? cpu.overloadLevel : modeNum - 1;
    if (this.control && this.control.length >= 34) {
      Atomics.store(this.control, 32, modeNum);
      Atomics.store(this.control, 33, fallbackTier);
    }
    if (this.node && !this.closed && !this.processorFailed) {
      await this.send(this.node.port, { type: 'set-quality-mode', mode: modeNum });
    }
    return this.getQualityReport();
  }
  /** Lock-free snapshot of active QualityMode, effective tier, offline flag, and CPU overload telemetry. */
  getQualityReport() {
    const cpu = this.readCpuTelemetry();
    const hasQualitySab = Boolean(this.control && this.control.length >= 34);
    const rawMode = hasQualitySab ? Atomics.load(this.control, 32) : this.qualityMode;
    const modeNum = rawMode >= 0 && rawMode <= 3 ? rawMode : this.qualityMode;
    const rawTier = hasQualitySab
      ? Atomics.load(this.control, 33)
      : modeNum === 0
        ? cpu.overloadLevel
        : modeNum - 1;
    const effectiveTier =
      modeNum === 1
        ? 0
        : modeNum === 2
          ? 1
          : modeNum === 3
            ? 2
            : rawTier <= 0
              ? 0
              : rawTier >= 2
                ? 2
                : 1;
    const offline =
      typeof OfflineAudioContext !== 'undefined' && this.context instanceof OfflineAudioContext;
    return {
      mode: QUALITY_MODES[modeNum] ?? 'auto',
      effectiveTier,
      offline,
      overloadLevel: cpu.overloadLevel,
      overloadEvents: cpu.overloadEvents,
      avgCpuLoad: cpu.avgCpuLoad,
    };
  }
  receive(data) {
    const key = data.requestId ?? data.type;
    const request = this.requests.get(key);
    if (!request) return;
    this.requests.delete(key);
    clearTimeout(request.timeout);
    if (data.type === 'error') {
      request.reject(new Error(data.message));
    } else {
      request.resolve(data);
    }
  }
  failRequests(error) {
    for (const request of this.requests.values()) {
      clearTimeout(request.timeout);
      request.reject(error);
    }
    this.requests.clear();
  }
  wait(id) {
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => {
        this.requests.delete(id);
        reject(new Error(`Prepared graph request ${id} timed out`));
      }, 30_000);
      this.requests.set(id, { resolve, reject, timeout });
    });
  }
  send(target, message, transfer = []) {
    const requestId = this.nextRequest++;
    const done = this.wait(requestId);
    try {
      if (transfer.length) target.postMessage({ ...message, requestId }, transfer);
      else target.postMessage({ ...message, requestId });
    } catch (error) {
      this.receive({ type: 'error', requestId, message: error.message });
    }
    return done;
  }
  sendWhileClosing(target, message, timeoutMs = 250) {
    const requestId = this.nextRequest++;
    return new Promise((resolve) => {
      let settled = false;
      let timer;
      const finish = (acked) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        this.requests.delete(requestId);
        resolve(acked);
      };
      timer = setTimeout(() => finish(false), timeoutMs);
      this.requests.set(requestId, {
        resolve: () => finish(true),
        reject: () => finish(false),
        timeout: timer,
      });
      try {
        target.postMessage({ ...message, requestId });
      } catch {
        finish(false);
      }
    });
  }
  validate(project) {
    GraphWorkspace.fromProject(project).captureRingBytes(this.context.sampleRate);
    if (
      project.signal.io &&
      [...project.signal.io.inputs, ...project.signal.io.outputs].some((b) => b.channels > 32)
    ) {
      throw new Error('This browser host admits at most 32 channels per bus');
    }
    if (this.ioShape !== null && this.ioShape !== ioShape(project)) {
      throw new Error(
        'Changing host bus IDs/counts/requirements requires a new browser host; active graph retained',
      );
    }
    // Custom nodes take PCM through their own receive_resource port.
    const assetNode = (asset) => project.signal.nodes.find((node) => node.id === asset.nodeId);
    if (
      (project.assets ?? []).some((asset) => {
        const node = assetNode(asset);
        return !node?.customSpec && !nodeCapabilities(node).acceptsPcmAsset;
      }) ||
      project.signal.nodes.some(
        (node) =>
          !node.customSpec &&
          !LIVE_KINDS.has(node.type) &&
          !this.externalTypes.has(node.type) &&
          !(this.userModules.length && !this.nodeModules.length),
      )
    )
      throw new Error('Prepared execution does not yet support this graph state/resource kind');
  }
  /** Fetch/compile any newly required node modules in parallel (cached per URL). */
  async resolvePendingNodeModules(project) {
    const sources = [
      ...this.userModules.map((source, index) => [`user:${index}`, source]),
      ...resolveRequiredPackUrls(project.signal).map((url) => [String(url), url]),
    ];
    const missing = sources.filter(([key]) => !this.nodeModuleKeys.has(key));
    if (!missing.length) return [];
    return Promise.all(
      missing.map(async ([key, source]) => {
        let module;
        let bytes = null;
        if (source instanceof WebAssembly.Module) {
          module = source;
        } else if (source instanceof ArrayBuffer) {
          bytes = source.slice(0);
          module = await WebAssembly.compile(bytes);
        } else if (ArrayBuffer.isView(source)) {
          bytes = source.buffer.slice(source.byteOffset, source.byteOffset + source.byteLength);
          module = await WebAssembly.compile(bytes);
        } else {
          ({ module, bytes } = await loadCachedWasm(source));
        }
        return { key, module, bytes, user: key.startsWith('user:') };
      }),
    );
  }
  /** Load newly required node modules into both compiler Worker and AudioWorklet in parallel. */
  async ensureNodeModules(project, preloaded = null) {
    const resolved = preloaded ?? (await this.resolvePendingNodeModules(project));
    const added = [];
    for (const entry of resolved) {
      if (this.nodeModuleKeys.has(entry.key)) continue;
      const index = this.nodeModules.length;
      this.nodeModules.push(entry.module);
      this.nodeModuleKeys.set(entry.key, index);
      added.push({ index, module: entry.module, bytes: entry.bytes, user: entry.user });
    }
    if (!added.length) return;
    const cloneMod = this.module ? canCloneWasmModule(this.module) : false;
    const compilerModules = added.map(({ index, module, bytes }) =>
      cloneMod || !bytes ? { index, module } : { index, bytes: bytes.slice(0) },
    );
    // Send raw Wasm bytes to AudioWorklet MessagePort when available: Safari/WebKit and some
    // Chromium/Electron builds refuse structured-cloning WebAssembly.Module across MessagePorts.
    const audioModules = added.map(({ index, module, bytes }) =>
      bytes ? { index, bytes: bytes.slice(0) } : { index, module },
    );
    const [{ manifests }] = await Promise.all([
      this.send(this.compiler, { type: 'load-modules', modules: compilerModules }),
      this.send(this.node.port, { type: 'load-modules', modules: audioModules }),
    ]);
    for (const { index, manifest } of manifests) {
      for (const spec of manifest.nodes ?? []) this.externalTypes.add(spec.typeId);
      // User nodes join the authoring registry; official packs stay catalog types.
      if (added.find((entry) => entry.index === index)?.user) registerCustomManifest(manifest);
    }
  }
  async retire(handle) {
    const { releasedNodes } = await this.send(this.compiler, { type: 'retire', handle });
    if (releasedNodes?.length && this.node && !this.processorFailed)
      await this.send(this.node.port, { type: 'release-nodes', handles: releasedNodes });
  }
  async prepare(project) {
    if (this.node || this.closed) throw new Error('Prepared runtime already initialized or closed');
    this.validate(project);
    if (!globalThis.crossOriginIsolated || typeof SharedArrayBuffer === 'undefined')
      throw new Error('Prepared execution requires an isolated document and compiler Worker');
    try {
      let urls = modules.get(this.context);
      if (!urls) {
        urls = new Map();
        modules.set(this.context, urls);
      }
      const url = String(this.workletUrl);
      if (!urls.has(url))
        urls.set(
          url,
          this.context.audioWorklet.addModule(this.workletUrl).catch((error) => {
            urls.delete(url);
            throw error;
          }),
        );

      // Wave 1: spawn compiler Worker, register AudioWorklet module, fetch+compile
      // core prepared.wasm AND all required pack modules simultaneously.
      this.compiler = this.compilerUrl
        ? new Worker(this.compilerUrl, { type: 'module' })
        : new Worker(new URL('./prepared-compiler.js', import.meta.url), { type: 'module' });
      this.compiler.onmessage = ({ data }) => this.receive(data);
      this.compiler.onmessageerror = () => {
        this.compilerFailed = true;
        this.failRequests(new Error('Prepared graph compiler message deserialization failed'));
      };
      this.compiler.onerror = (event) => {
        event.preventDefault();
        this.compilerFailed = true;
        this.failRequests(new Error(`Prepared graph compiler failed: ${event.message}`));
      };

      const [{ module: coreModule, bytes: coreBytes }, , preloadedPacks] = await Promise.all([
        loadCachedWasm(this.wasmUrl),
        urls.get(url),
        this.resolvePendingNodeModules(project),
      ]);
      if (this.closed) throw new Error('Prepared graph host closed');
      this.module = coreModule;
      const cloneMod = canCloneWasmModule(coreModule);
      this.memory = allocateSharedWasmMemory();

      // Wave 2: initialize AudioWorklet and compiler Worker simultaneously.
      if (this.closed || !this.compiler) throw new Error('Prepared graph host closed');
      const audioReady = this.wait('audio-init');
      const compilerReady = this.wait('compiler-init');
      const io = project.signal.io;
      this.ioShape = ioShape(project);
      this.node = new AudioWorkletNode(this.context, 'manifold-prepared-graph', {
        numberOfInputs: io ? io.inputs.length : 2,
        numberOfOutputs: io ? io.outputs.length : 1,
        ...(io?.outputs.length === 0
          ? {}
          : { outputChannelCount: io ? io.outputs.map((b) => b.channels) : [2] }),
        ...(io ? { channelCountMode: 'max', channelInterpretation: 'discrete' } : {}),
        processorOptions: {
          ...(cloneMod ? { module: this.module } : { bytes: coreBytes.slice(0) }),
          memory: this.memory,
          control: this.control.buffer,
          controlRing: this.controlRing?.buffer ?? null,
          telemetry: this.telemetry?.buffer ?? null,
        },
      });
      this.node.port.onmessage = ({ data }) => {
        if (data.type === 'initialized' && !data.requestId) {
          this.receive({ ...data, requestId: 'audio-init' });
        } else if (
          data.type === 'error' &&
          (!data.requestId || data.requestId === 'initialized') &&
          this.requests.has('audio-init')
        ) {
          this.receive({ ...data, requestId: 'audio-init' });
        } else {
          this.receive(data);
        }
      };
      this.node.port.onmessageerror = () => {
        this.processorFailed = true;
        this.ready = false;
        this.failRequests(new Error('Prepared graph AudioWorklet message deserialization failed'));
      };
      this.node.onprocessorerror = () => {
        this.processorFailed = true;
        this.ready = false;
        this.failRequests(new Error('Prepared graph AudioWorklet failed'));
      };
      if (!io) this.node.connect(this.context.destination);

      this.compiler.onmessage = ({ data }) => {
        if (data.type === 'initialized' && !data.requestId) {
          this.receive({ ...data, requestId: 'compiler-init' });
        } else if (
          data.type === 'error' &&
          (!data.requestId || data.requestId === 'initialized') &&
          this.requests.has('compiler-init')
        ) {
          this.receive({ ...data, requestId: 'compiler-init' });
        } else {
          this.receive(data);
        }
      };
      this.compiler.postMessage({
        type: 'init',
        ...(cloneMod ? { module: this.module } : { bytes: coreBytes.slice(0) }),
        memory: this.memory,
      });

      const [, { customManifest }] = await Promise.all([audioReady, compilerReady]);
      if (this.closed || !this.node || !this.compiler) {
        throw new Error('Prepared graph host closed');
      }
      if (customManifest) registerCustomManifest(customManifest);
      if (this.qualityMode !== 0) {
        await this.send(this.node.port, { type: 'set-quality-mode', mode: this.qualityMode });
      }
      await this.replaceGraph(project, { preloadedPacks, validated: true });
      this.ready = true;
      return this;
    } catch (error) {
      await this.close().catch(() => {});
      throw error;
    }
  }
  adoptPublished() {
    const published = Atomics.load(this.control, 1);
    if (this.pendingPublication?.requestId === published) {
      this.current = this.pendingPublication;
      this.pendingPublication = null;
      resetTelemetryBank(this.telemetry);
    }
    return this.current;
  }
  readPublishedParameters() {
    if (!this.ready || this.closed) throw new Error('Prepared graph host is not ready');
    for (let attempt = 0; attempt < 16; attempt++) {
      const current = this.adoptPublished();
      if (!current) throw new Error('Prepared graph has not published');
      const version = Atomics.load(current.parameterControl, 0) >>> 0;
      const base = (version % 2) * current.parameters.length;
      const result = current.parameters.map((parameter, index) => ({
        ...parameter,
        value: current.parameterValues[base + index],
      }));
      if (
        Atomics.load(current.parameterControl, 0) >>> 0 === version &&
        Atomics.load(this.control, 1) === current.requestId
      ) {
        for (let index = 0; index < result.length; index++)
          current.project.signal.initialParameters[index].value = result[index].value;
        return result;
      }
    }
    throw new Error('Prepared parameter snapshot changed during readback');
  }
  async replaceGraph(project, { preloadedPacks = null, validated = false } = {}) {
    if (this.busy || this.routePending || this.closed || this.compilerFailed)
      throw new Error('Prepared graph replacement unavailable');
    this.busy = true;
    const started = performance.now();
    let candidate = null;
    let claimed = false;
    try {
      await this.ensureNodeModules(project, preloadedPacks);
      if (!validated) this.validate(project);
      // Capture the accepted authoring baseline; later scalar automation is
      // read from Rust at publication, never from this frozen snapshot.
      if (this.ready) this.readPublishedParameters();
      const baseline = this.current?.project;
      const identity = identities(baseline, project);
      let inherited = inheritance(baseline, project, identity);
      const loops = loopTransfers(baseline, project, identity, inherited, this.context.sampleRate);
      // Resource replacement takes candidate transport intent. Otherwise a
      // recording command arriving during preparation could erase the new clip.
      const mappedLoops = new Set(loops.map((loop) => loop.nextId));
      const loopNodes = new Set(
        project.signal.nodes
          .filter((node) => {
            const caps = nodeCapabilities(node);
            return caps.captureRing && caps.acceptsPcmAsset;
          })
          .map((node) => node.id),
      );
      inherited = inherited.filter(
        (parameter) => !loopNodes.has(parameter.nextId) || mappedLoops.has(parameter.nextId),
      );
      const resources = resourceTransfers(baseline, project, identity);
      const mappedSamples = new Set(resources.map((pair) => pair.nextId));
      const sampleNodes = new Set(
        project.signal.nodes
          .filter((node) => {
            const caps = nodeCapabilities(node);
            return caps.acceptsPcmAsset && !caps.captureRing && !caps.loopLayer;
          })
          .map((node) => node.id),
      );
      inherited = inherited.filter(
        (parameter) => !sampleNodes.has(parameter.nextId) || mappedSamples.has(parameter.nextId),
      );
      resources.push(...loops.map(({ nextId, previousId }) => ({ nextId, previousId })));
      const parameterBank = new SharedArrayBuffer(4 + project.signal.initialParameters.length * 8);
      candidate = await this.send(this.compiler, {
        type: 'prepare',
        project,
        sampleRate: this.context.sampleRate,
        identity,
        inheritance: inherited,
        loops,
        resources,
        parameterBank,
      });
      if (this.closed) throw new Error('Graph host closed during preparation');
      const parameters = project.signal.initialParameters.map(({ nodeId, id }) => ({ nodeId, id }));
      const names = new Map((project.instances ?? []).map((entry) => [entry.nodeId, entry.path]));
      const nodes = project.signal.nodes.map((node) => ({
        id: node.id,
        type: node.type,
        path: names.get(node.id) ?? null,
      }));
      this.pendingPublication = {
        ...candidate,
        project: structuredClone(project),
        parameters,
        paramLookup: buildParamLookup(project),
        eventLookup: buildEventLookup(project),
        parameterControl: new Int32Array(parameterBank, 0, 1),
        parameterValues: new Float32Array(parameterBank, 4),
      };
      this.node.port.postMessage({
        ...candidate,
        type: 'publish',
        parameterBank,
        parameters,
        nodes,
        io: project.signal.io ?? null,
        endpoints: project.endpoints ?? [],
        allowIdle: !this.ready || this.context.state !== 'running',
      });
      const deadline = performance.now() + 25_000;
      while (Atomics.load(this.control, 1) !== candidate.requestId) {
        if (this.closed || this.processorFailed)
          throw new Error('Graph host stopped during publication');
        if (performance.now() > deadline) {
          const result = await this.send(this.node.port, {
            type: 'cancel-publication',
            publicationId: candidate.requestId,
          });
          if (!result.published) throw new Error('Graph publication timed out and was cancelled');
        }
        await pause();
      }
      claimed = true;
      this.adoptPublished();
      if (this.closed) throw new Error('Graph host closed during publication');
      const retired = Atomics.load(this.control, 2);
      if (retired) await this.retire(retired);
      this.lastEdit = {
        preparationMs: candidate.preparationMs,
        totalMs: performance.now() - started,
      };
      // Initial publication is also an accepted snapshot, even before ready.
      const current = this.current;
      const version = Atomics.load(current.parameterControl, 0) >>> 0;
      for (let index = 0; index < parameters.length; index++)
        current.project.signal.initialParameters[index].value =
          current.parameterValues[(version % 2) * parameters.length + index];
    } catch (error) {
      // An unclaimed handle is released only after the Worklet confirms it
      // cannot become audible. If stopped, close owns all handle retirement.
      if (candidate && !claimed && !this.closed && !this.processorFailed) {
        const result = await this.send(this.node.port, {
          type: 'cancel-publication',
          publicationId: candidate.requestId,
        }).catch(() => null);
        if (result?.cancelled || (result && !result.published)) {
          this.pendingPublication = null;
          await this.retire(candidate.handle).catch(() => {});
        } else if (result?.published) {
          this.adoptPublished();
        }
      }
      throw error;
    } finally {
      this.busy = false;
    }
  }
  setParameterBatch(updates) {
    const submitted = updates.map((update) => ({ ...update }));
    this.readPublishedParameters();
    const current = this.current;
    if (
      !submitted.length ||
      new Set(submitted.map((p) => `${p.nodeId}:${p.id}`)).size !== submitted.length
    )
      throw new Error('Invalid or duplicate parameter batch');
    const resolved = submitted.map((update) => {
      const entry = current.paramLookup.get(`${update.nodeId}:${update.id}`);
      const value = validateParamEdit(entry, update.nodeId, update.id, update.value);
      return { ...update, value, kind: entry.kind, path: entry.path };
    });
    const ring = this.controlRing;
    if (
      ring &&
      !this.busy &&
      !this.closed &&
      this.portParamOpsInFlight === 0 &&
      this.context?.state === 'running' &&
      Atomics.load(this.control, 0) > 0 &&
      ring.freeSlots() >= resolved.length &&
      ring.setParameters(resolved)
    ) {
      return Promise.resolve();
    }
    this.portParamOpsInFlight++;
    const operation = this.commandTail.then(async () => {
      try {
        if (this.closed) throw new Error('Graph host closed before parameter command');
        let rollback = this.rollbackPool.get(resolved.length);
        if (!rollback) {
          rollback = new SharedArrayBuffer(resolved.length * Float32Array.BYTES_PER_ELEMENT);
          this.rollbackPool.set(resolved.length, rollback);
        }
        await this.send(this.node.port, {
          type: 'parameter-batch',
          updates: resolved,
          rollback,
        });
        this.readPublishedParameters();
      } finally {
        this.portParamOpsInFlight = Math.max(0, this.portParamOpsInFlight - 1);
      }
    });
    this.commandTail = operation.catch(() => {});
    return operation;
  }
  setParameter(edit) {
    return this.setParameterBatch([edit]);
  }
  sendEventFast({ nodeId, kind, channel = 0, note = 0, velocity = 0, offset = 0, value = 0 }) {
    if (!this.ready || this.closed) throw new Error('Prepared graph host is not ready');
    const current = this.adoptPublished();
    if (!current) throw new Error('Prepared graph has not published');
    const quantum = this.diagnostics.renderQuantum;
    if (
      ![nodeId, kind, channel, note, velocity, offset].every(Number.isInteger) ||
      !Number.isFinite(value) ||
      nodeId < 1 ||
      !validEventPayload(kind, channel, note, velocity, value) ||
      offset < 0 ||
      offset >= quantum
    )
      throw new RangeError('Invalid next-block event');
    const target = current.eventLookup.get(nodeId);
    if (!target) throw new RangeError('Graph node does not accept prepared events');

    const ring = this.controlRing;
    if (ring && offset === 0 && kind >= 0 && kind <= 4 && !this.busy) {
      let pushed = false;
      if (kind === 0) pushed = ring.noteOn(nodeId, channel, note, velocity);
      else if (kind === 1) pushed = ring.noteOff(nodeId, channel, note);
      else if (kind === 2) pushed = ring.allNotesOff(nodeId);
      else if (kind === 3)
        pushed = ring.pitchBend(nodeId, channel, ((velocity & 0x7f) << 7) | (note & 0x7f));
      else if (kind === 4) pushed = ring.controlChange(nodeId, channel, note, velocity);
      if (pushed) {
        return Promise.resolve({
          type: 'events-admitted',
          admittedEvents: 1,
          pendingEvents: 1,
          publicationId: current.requestId,
        });
      }
    }
    return this.sendEventBatch([{ nodeId, kind, channel, note, velocity, offset, value }]);
  }
  sendEventBatch(events) {
    if (!Array.isArray(events) || !events.length || events.length > 256)
      throw new RangeError('Event batch requires 1–256 events');
    if (!this.ready || this.closed) throw new Error('Prepared graph host is not ready');
    const current = this.adoptPublished();
    if (!current) throw new Error('Prepared graph has not published');
    const quantum = this.diagnostics.renderQuantum;
    const submitted = events.map(
      ({ nodeId, kind, channel = 0, note = 0, velocity = 0, offset = 0, value = 0 }) => {
        if (
          ![nodeId, kind, channel, note, velocity, offset].every(Number.isInteger) ||
          !Number.isFinite(value) ||
          nodeId < 1 ||
          !validEventPayload(kind, channel, note, velocity, value) ||
          offset < 0 ||
          offset >= quantum
        )
          throw new RangeError('Invalid next-block event');
        const target = current.eventLookup.get(nodeId);
        if (!target) throw new RangeError('Graph node does not accept prepared events');
        return {
          nodeId,
          kind,
          channel,
          note,
          velocity,
          offset,
          value,
          targetType: target.targetType,
          path: target.path,
        };
      },
    );
    const operation = this.commandTail.then(() => {
      if (this.closed) throw new Error('Graph host closed before event admission');
      return this.send(this.node.port, { type: 'events', events: submitted });
    });
    this.commandTail = operation.catch(() => {});
    return operation;
  }
  readMidiTrace() {
    if (!this.ready || this.closed) throw new Error('Prepared graph host is not ready');
    return this.send(this.node.port, { type: 'midi-trace' });
  }
  /// Presentation meters of one node after the latest block (NaN where a band
  /// does not exist); the meaning of each band belongs to the node kind.
  async readNodeMeters(nodeId, count = 8) {
    if (!this.ready || this.closed || !Number.isInteger(nodeId))
      throw new Error('Prepared graph host is not ready');
    if (this.telemetry) {
      const fast = readMeterSlot(this.telemetry, nodeId, count, Atomics.load(this.control, 0));
      if (fast) return fast;
    }
    const res = await this.send(this.node.port, { type: 'node-meters', nodeId, count });
    return Float32Array.from(res?.values ?? []);
  }
  async readNodeMetersBatch(entries) {
    if (!this.ready || this.closed) throw new Error('Prepared graph host is not ready');
    if (!Array.isArray(entries)) throw new TypeError('Expected an array of meter requests');
    if (entries.length === 0) return [];
    const results = new Array(entries.length);
    const missing = [];
    const missingIdx = [];
    const block = this.telemetry ? Atomics.load(this.control, 0) : 0;
    for (let i = 0; i < entries.length; i++) {
      const entry = entries[i];
      const nodeId = entry?.nodeId;
      const count = entry?.count ?? 8;
      if (!Number.isInteger(nodeId))
        throw new TypeError('Meter batch entry requires integer nodeId');
      if (this.telemetry) {
        const fast = readMeterSlot(this.telemetry, nodeId, count, block);
        if (fast) {
          results[i] = fast;
          continue;
        }
      }
      missing.push({ nodeId, count });
      missingIdx.push(i);
    }
    if (missing.length === 0) return results;
    const res = await this.send(this.node.port, { type: 'node-meters-batch', entries: missing });
    const packed = res?.packed instanceof Float32Array ? res.packed : new Float32Array(0);
    const counts = res?.counts ?? [];
    let offset = 0;
    for (let i = 0; i < missingIdx.length; i++) {
      const count = counts[i] ?? 0;
      results[missingIdx[i]] = packed.slice(offset, offset + count);
      offset += count;
    }
    return results;
  }
  readAudioTap(nodeId, frames = 512) {
    if (!this.ready || this.closed || !Number.isInteger(nodeId) || !this.telemetry) return null;
    return readTapSlot(
      this.telemetry,
      nodeId,
      frames,
      Atomics.load(this.control, 0),
      this.context?.sampleRate || 48000,
    );
  }
  readModTelemetry(reuse = null) {
    if (!this.ready || this.closed || !this.telemetry) return null;
    return readModTelemetrySlot(this.telemetry, Atomics.load(this.control, 0), reuse);
  }
  async exportNodeResource(nodeId, { slot = 0, kind, offset = 0, maxMeta = 0, maxData = 0 }) {
    if (!this.ready || this.closed || !Number.isInteger(nodeId))
      throw new Error('Prepared graph host is not ready');
    const res = await this.send(this.node.port, {
      type: 'node-resource-export',
      nodeId,
      slot,
      kind,
      offset,
      maxMeta,
      maxData,
    });
    return {
      ok: Boolean(res?.ok),
      meta: res?.meta instanceof Float32Array ? res.meta : new Float32Array(0),
      data: res?.data instanceof Float32Array ? res.data : new Float32Array(0),
    };
  }
  async sendNodeCommand(nodeId, opcode, args = []) {
    if (!this.ready || this.closed || !Number.isInteger(nodeId))
      throw new Error('Prepared graph host is not ready');
    const res = await this.send(this.node.port, {
      type: 'node-command',
      nodeId,
      opcode: opcode | 0,
      args: Array.from(args, Number),
    });
    return Boolean(res?.accepted);
  }
  async uploadNodeResource(nodeId, { slot = 0, kind, meta = [], data = [] }) {
    if (!this.ready || this.closed || !Number.isInteger(nodeId))
      throw new Error('Prepared graph host is not ready');
    const metaArr = meta instanceof Float32Array ? new Float32Array(meta) : Float32Array.from(meta);
    const dataArr = data instanceof Float32Array ? new Float32Array(data) : Float32Array.from(data);
    const res = await this.send(
      this.node.port,
      {
        type: 'node-resource-upload',
        nodeId,
        slot: slot | 0,
        kind: kind | 0,
        meta: metaArr,
        data: dataArr,
      },
      [metaArr.buffer, dataArr.buffer],
    );
    return Boolean(res?.accepted);
  }
  async snapshotLoop(nodeId) {
    if (!this.ready || this.closed || !Number.isInteger(nodeId))
      throw new Error('Prepare a loop graph before snapshotting');
    const graph = GraphWorkspace.fromProject(this.adoptPublished().project);
    const loopCaps = nodeCapabilities(graph.find(nodeId));
    if (!loopCaps.acceptsPcmAsset || (!loopCaps.captureRing && !loopCaps.loopLayer))
      throw new Error('Snapshot target is not a loop');
    const snapshot = await this.send(this.node.port, { type: 'loop-info', nodeId });
    const stereo = new Float32Array(snapshot.frames * 2);
    for (let offset = 0; offset < snapshot.frames; offset += 2048) {
      const result = await this.send(this.node.port, {
        type: 'loop-copy',
        nodeId,
        offset,
        frames: Math.min(2048, snapshot.frames - offset),
        publicationId: snapshot.publicationId,
        revision: snapshot.revision,
      });
      stereo.set(result.stereo, offset * 2);
    }
    // Revalidate even an empty take and the final chunk against a concurrent
    // record/overdub/publication before returning a portable asset.
    const final = await this.send(this.node.port, { type: 'loop-info', nodeId });
    if (
      final.publicationId !== snapshot.publicationId ||
      final.revision !== snapshot.revision ||
      final.frames !== snapshot.frames
    )
      throw new Error('Loop changed during snapshot');
    return { sourceRate: this.context.sampleRate, stereo };
  }
  async captureWindow(nodeId, window = 1) {
    const timing = typeof window === 'number' ? { windowSeconds: window } : window;
    const isBars = timing && typeof timing === 'object' && 'windowBars' in timing;
    let windowSeconds = Number.NaN;
    if (isBars) {
      const allowedKeys = new Set(['windowBars', 'tempoBpm', 'beatsPerBar']);
      const beatsPerBar = timing.beatsPerBar ?? 4;
      if (
        !Object.keys(timing).some((key) => !allowedKeys.has(key)) &&
        Number.isFinite(timing.windowBars) &&
        timing.windowBars > 0 &&
        Number.isFinite(timing.tempoBpm) &&
        timing.tempoBpm >= 20 &&
        timing.tempoBpm <= 300 &&
        Number.isFinite(beatsPerBar) &&
        beatsPerBar > 0
      ) {
        windowSeconds = (timing.windowBars * beatsPerBar * 60) / timing.tempoBpm;
      }
    } else if (
      timing &&
      typeof timing === 'object' &&
      !Object.keys(timing).some((key) => key !== 'windowSeconds') &&
      Number.isFinite(timing.windowSeconds) &&
      timing.windowSeconds > 0
    ) {
      windowSeconds = timing.windowSeconds;
    }
    if (!this.ready || this.closed || !Number.isInteger(nodeId) || !(windowSeconds > 0)) {
      throw new Error('Prepared capture requires a valid seconds or bar-synced window');
    }
    if (this.capturePending) throw new Error('A capture window is already being exported');
    const graph = GraphWorkspace.fromProject(this.adoptPublished().project);
    const captureCaps = nodeCapabilities(graph.find(nodeId));
    if (!captureCaps.captureRing || captureCaps.acceptsPcmAsset)
      throw new Error('Target is not a retrospective capture');
    const frames = Math.max(1, Math.round(windowSeconds * this.context.sampleRate));
    this.capturePending = true;
    let snapshot;
    try {
      snapshot = await this.send(this.node.port, { type: 'capture-start', nodeId, frames });
      let progress;
      do {
        progress = await this.send(this.node.port, {
          type: 'capture-step',
          nodeId,
          publicationId: snapshot.publicationId,
        });
      } while (!progress.ready);
      if (progress.frames !== frames) throw new Error('Capture window length changed');
      const stereo = new Float32Array(frames * 2);
      for (let offset = 0; offset < frames; offset += 2048) {
        const chunk = await this.send(this.node.port, {
          type: 'capture-copy',
          nodeId,
          frames: Math.min(2048, frames - offset),
          offset,
          publicationId: snapshot.publicationId,
        });
        stereo.set(chunk.stereo, offset * 2);
      }
      return { sourceRate: this.context.sampleRate, stereo };
    } finally {
      try {
        if (snapshot && !this.closed)
          await this.send(this.node.port, {
            type: 'capture-cancel',
            nodeId,
            publicationId: snapshot.publicationId,
          });
      } finally {
        this.capturePending = false;
      }
    }
  }

  async captureCursor(nodeId) {
    if (!this.ready || this.closed || !Number.isInteger(nodeId))
      throw new Error('Prepare a capture graph before reading its cursor');
    const { startOffset, capacity } = await this.send(this.node.port, {
      type: 'capture-cursor',
      nodeId,
    });
    return { startOffset, capacity };
  }
  /** Update the audio-thread host transport clock (zero allocation in process()). */
  async setTransport(patch = {}) {
    if (!this.ready || this.closed || !this.node)
      throw new Error('Prepare the graph before setting transport');
    const t = this.transportState;
    if (typeof patch.playing === 'boolean') t.playing = patch.playing;
    if (Number.isFinite(patch.tempoBpm) && patch.tempoBpm > 0) t.tempoBpm = patch.tempoBpm;
    if (Number.isFinite(patch.ppq)) t.ppq = Math.max(0, patch.ppq);
    if (Number.isInteger(patch.timeSigNum) && patch.timeSigNum >= 1)
      t.timeSigNum = patch.timeSigNum;
    if (Number.isInteger(patch.timeSigDen) && patch.timeSigDen >= 1)
      t.timeSigDen = patch.timeSigDen;
    if (Number.isFinite(patch.loopStart)) t.loopStart = Math.max(0, patch.loopStart);
    if (Number.isFinite(patch.loopEnd)) t.loopEnd = Math.max(0, patch.loopEnd);
    if (typeof patch.loopEnabled === 'boolean') t.loopEnabled = patch.loopEnabled;
    t.valid = patch.valid === undefined ? true : Boolean(patch.valid);
    await this.send(this.node.port, { type: 'set-transport', ...patch, valid: t.valid });
    return this.getTransport();
  }

  /** Enable or disable universal opt-in zero-CPU idle sleep for bypassed/silent FX branches. */
  async setIdleSleep(enabled) {
    if (!this.ready || this.closed || !this.node)
      throw new Error('Prepare the graph before setting idle sleep');
    await this.send(this.node.port, { type: 'set-idle-sleep', enabled: Boolean(enabled) });
  }

  /** Lock-free audio-thread transport snapshot (exact 64-bit PPQ via SAB seqlock). */
  getTransport() {
    const t = this.transportState;
    let ppq = t.ppq;
    let playing = t.playing;
    let valid = t.valid;
    if (this.control && this.control.length >= 24) {
      for (let attempt = 0; attempt < 8; attempt++) {
        const s1 = Atomics.load(this.control, 20);
        if (s1 & 1) continue;
        const lo = Atomics.load(this.control, 18);
        const hi = Atomics.load(this.control, 19);
        const pl = Atomics.load(this.control, 21) !== 0;
        const vd = Atomics.load(this.control, 23) !== 0;
        const s2 = Atomics.load(this.control, 20);
        if (s1 === s2 && s1 > 0) {
          this.transportScratchI32[0] = lo;
          this.transportScratchI32[1] = hi;
          ppq = this.transportScratchF64[0];
          playing = pl;
          valid = vd;
          break;
        }
      }
    }
    const beatsPerBar = Math.max(1, t.timeSigNum * (4 / Math.max(1, t.timeSigDen)));
    const barStartPpq = Math.floor(ppq / beatsPerBar) * beatsPerBar;
    return {
      playing,
      tempoBpm: t.tempoBpm,
      ppq,
      barStartPpq,
      timeSigNum: t.timeSigNum,
      timeSigDen: t.timeSigDen,
      loopStart: t.loopStart,
      loopEnd: t.loopEnd,
      loopEnabled: t.loopEnabled,
      valid,
    };
  }

  async setRoute({ to, inputPort, from = null, outputPort = 0 }) {
    if (this.busy) throw new Error('Structural graph preparation is pending');
    if (this.routePending) throw new Error('A route edit is already pending');
    this.readPublishedParameters();
    const current = this.current;
    const graph = GraphWorkspace.fromProject(current.project);
    const target = graph.find(to);
    const input = target.input(graph.describeNode(target).inputs[inputPort]?.name);
    graph.disconnect(input);
    if (from !== null) {
      const source = graph.find(from);
      graph.connect(source.output(graph.describeNode(source).outputs[outputPort]?.name), input);
    }
    // MIDI routing changes the original-key ownership domain. Use preparation
    // and the core's chain compatibility check to reset affected histories.
    if (input.signal === 'midi') return this.replaceGraph(graph.toProject());
    this.routePending = true;
    try {
      await this.send(this.node.port, {
        type: 'route',
        revision: current.requestId,
        to,
        inputPort,
        from,
        outputPort,
      });
      current.project.signal.connections = graph.toProject().signal.connections;
    } finally {
      this.routePending = false;
    }
  }
  connect(source, destination = this.context.destination, sidechain = null) {
    if (!this.ready || this.closed) throw new Error('Prepare the graph before connecting audio');
    if (this.current?.project.signal.io)
      throw new Error('Use connectInput/connectOutput with declared bus IDs');
    if (this.source) this.source.disconnect(this.node);
    if (this.sidechain) this.sidechain.disconnect(this.node);
    this.source = source;
    this.sidechain = sidechain;
    this.node.disconnect();
    source?.connect(this.node, 0, 0);
    sidechain?.connect(this.node, 0, 1);
    this.node.connect(destination);
  }
  connectInput(busId, source, sourceOutput = 0) {
    if (!this.ready || this.closed) throw new Error('Prepare the graph before connecting audio');
    const index = this.current?.project.signal.io?.inputs.findIndex((b) => b.id === busId) ?? -1;
    if (index < 0 || !Number.isInteger(sourceOutput) || sourceOutput < 0)
      throw new Error('Unknown input bus or source output');
    const previous = this.busSources.get(busId);
    // Connect first so rejection preserves an existing source connection.
    if (source) source.connect(this.node, sourceOutput, index);
    if (previous && (previous.source !== source || previous.output !== sourceOutput))
      disconnectOwnedRoute(previous.source, this.node, previous.output, index);
    if (source) this.busSources.set(busId, { source, output: sourceOutput, index });
    else this.busSources.delete(busId);
  }
  connectOutput(busId, destination, destinationInput = 0) {
    if (!this.ready || this.closed) throw new Error('Prepare the graph before connecting audio');
    const index = this.current?.project.signal.io?.outputs.findIndex((b) => b.id === busId) ?? -1;
    if (index < 0 || !Number.isInteger(destinationInput) || destinationInput < 0)
      throw new Error('Unknown output bus or destination input');
    this.node.connect(destination, index, destinationInput);
  }
  close() {
    if (this.closePromise) return this.closePromise;
    this.closed = true;
    this.ready = false;
    this.closePromise = (async () => {
      const node = this.node;
      const compiler = this.compiler;
      const contextClosed = this.context?.state === 'closed';
      try {
        if (!contextClosed) {
          for (const { source, output, index } of this.busSources.values())
            disconnectOwnedRoute(source, node, output, index);
          this.busSources.clear();
          if (this.source) disconnectOwnedRoute(this.source, node);
          if (this.sidechain) disconnectOwnedRoute(this.sidechain, node);
          let audioRelinquished = !node || this.processorFailed;
          if (node && !this.processorFailed) {
            audioRelinquished = await this.sendWhileClosing(node.port, { type: 'close' });
          }
          try {
            node?.disconnect?.();
          } catch {}
          // Only tell the compiler worker to free shared Wasm handles after the
          // AudioWorklet has confirmed it relinquished them; otherwise just
          // terminate the compiler without risking a UAF on a stalled worklet.
          if (audioRelinquished && compiler && !this.compilerFailed) {
            await this.sendWhileClosing(compiler, { type: 'close' });
          }
        }
      } finally {
        this.failRequests(new Error('Prepared graph host closed'));
        this.current = null;
        this.pendingPublication = null;
        node?.port?.close?.();
        compiler?.terminate?.();
        this.node = null;
        this.compiler = null;
        this.memory = null;
        this.module = null;
      }
    })();
    return this.closePromise;
  }
}
