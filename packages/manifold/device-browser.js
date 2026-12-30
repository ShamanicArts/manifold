// @ts-self-types="./device-browser.d.ts"
import { encodeMidiEvent } from './midi-event.js';
import { BrowserAudioRouting } from './audio-routing.js';
import { BrowserGraphHost } from './graph-host.js';
import {
  QUALITY_MODES,
  normalizeQualityMode,
  observePreparedRuntimeCreation,
} from './prepared-runtime.js';
import {
  GRAPH_CMD,
  NODE_RESOURCE,
  decodeMorphMeters,
  encodeModRouteCommand,
} from './wasm-bridge.js';
import {
  GraphContractError,
  LiveGraphSession,
  parameterValue,
  resolveParameterValue,
} from './graph-workspace.js';
import { configuredWorkspaceType } from './workspace-types.js';
import { lowerDevice, deviceControlPath } from './device.js';
import {
  MAX_MOD_ROUTES,
  MORPH_BANK_SLOT_OWNER,
  buildModulationCatalog,
  preflightModRouteSlots,
} from './device-modulation.js';
import { compileMorphBank, resolveMorphSiteIndex } from './morph-compiler.js';
import {
  PRESET_SCHEMA_VERSION,
  createPresetV2,
  createResourcePool,
  isResourcePool,
  normalizeResourceEntry,
  parseResourceTargetKey,
} from './preset-v2.js';

let voiceEpoch = 0;

const fail = (message, details) => {
  throw new GraphContractError('invalid-control', message, details);
};

function normalizeBridgeBase(url) {
  if (typeof url !== 'string') return '';
  return url.trim().replace(/\/+$/, '');
}

function unavailableNetworkStatus(paramCount = 0) {
  return {
    active: false,
    oscEnabled: false,
    oscPort: 0,
    oscQueryEnabled: false,
    oscQueryUrl: null,
    oscFeedbackTarget: null,
    remoteUiEnabled: false,
    remoteUiPort: 0,
    remoteBindAddr: '127.0.0.1',
    remoteUiUrl: null,
    remoteWsUrl: null,
    remoteClients: 0,
    paramCount,
    error: 'Preview network bridge unavailable',
  };
}

function normalizeEffectiveTier(rawTier, fallback = 0) {
  if (typeof rawTier === 'number' && Number.isFinite(rawTier)) {
    return rawTier <= 0 ? 0 : rawTier >= 2 ? 2 : 1;
  }
  if (typeof rawTier === 'string') {
    const s = rawTier.trim().toLowerCase();
    if (s === 'studio') return 0;
    if (s === 'live') return 1;
    if (s === 'eco') return 2;
  }
  return fallback;
}

function normalizeRemoteCpuPayload(raw) {
  if (!raw || typeof raw !== 'object') return null;
  const num = (v, fb = 0) => (typeof v === 'number' && Number.isFinite(v) ? v : fb);
  const avgCpuLoad = Math.max(0, num(raw.avgCpuLoad, 0));
  const avgBlockUs = Math.max(0, Math.round(num(raw.avgBlockUs, 0)));
  const lastBlockUs = Math.max(0, Math.round(num(raw.lastBlockUs, avgBlockUs)));
  const peakBlockUs = Math.max(lastBlockUs, Math.round(num(raw.peakBlockUs, lastBlockUs)));
  const quantumUs = Math.max(1, Math.round(num(raw.quantumUs, 2667)));
  const cpuLoad = Math.max(
    0,
    num(raw.cpuLoad, quantumUs > 0 ? lastBlockUs / quantumUs : avgCpuLoad),
  );
  const overloadLevel = Math.min(2, Math.max(0, Math.round(num(raw.overloadLevel, 0))));
  const overloadEvents = Math.max(0, Math.round(num(raw.overloadEvents, 0)));
  const overrunCount = Math.max(0, Math.round(num(raw.overrunCount, 0)));
  const mode =
    typeof raw.mode === 'string' && raw.mode.trim()
      ? raw.mode.trim().toLowerCase()
      : typeof raw.mode === 'number'
        ? (QUALITY_MODES[raw.mode] ?? 'auto')
        : undefined;
  const effectiveTier =
    raw.effectiveTier !== undefined
      ? normalizeEffectiveTier(raw.effectiveTier, overloadLevel)
      : undefined;
  const offline = typeof raw.offline === 'boolean' ? raw.offline : undefined;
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
    ...(mode !== undefined ? { mode } : {}),
    ...(effectiveTier !== undefined ? { effectiveTier } : {}),
    ...(offline !== undefined ? { offline } : {}),
  };
}

function createRemoteGraphHostAdapter(sendRemoteWs, getRemoteMeters = null) {
  let ready = false;
  let qualityMode = 0;
  let transport = {
    playing: false,
    tempo: 120,
    samplePosition: 0,
    ppqPosition: 0,
    timeSigNum: 4,
    timeSigDen: 4,
  };
  return {
    get ready() {
      return ready;
    },
    get diagnostics() {
      return {
        execution: 'remote',
        prepared: ready,
        remoteClient: true,
      };
    },
    prepare(project) {
      ready = true;
      return Promise.resolve(project);
    },
    replaceGraph(project) {
      return Promise.resolve(project);
    },
    connectOutput() {},
    sendEvent() {
      return true;
    },
    setRoute() {
      return Promise.resolve(true);
    },
    setParameter(edit) {
      return Promise.resolve(edit?.value ?? 0);
    },
    setParameterBatch(edits) {
      return Promise.resolve((edits ?? []).map((e) => e?.value ?? 0));
    },
    readPublishedParameters() {
      return Promise.resolve([]);
    },
    sendNodeCommand() {
      return Promise.resolve(true);
    },
    uploadNodeResource() {
      return Promise.resolve(true);
    },
    exportNodeResource() {
      return Promise.resolve({
        ok: false,
        meta: new Float32Array(0),
        data: new Float32Array(0),
      });
    },
    readNodeMeters(_nodeId, count = 1) {
      return Promise.resolve(new Float32Array(Math.max(0, Number(count) || 0)));
    },
    readNodeMetersBatch(entries) {
      return Promise.resolve(
        (entries ?? []).map((e) => new Float32Array(Math.max(0, Number(e?.count) || 0))),
      );
    },
    readModTelemetry(reuse = null) {
      return {
        sourceCount: 0,
        targetCount: 0,
        activeRouteCount: 0,
        sourceValues: reuse?.sourceValues ?? new Float32Array(0),
        targetData: reuse?.targetData ?? new Float32Array(0),
      };
    },
    exportModTelemetry() {
      return Promise.resolve({
        sourceCount: 0,
        targetCount: 0,
        activeRouteCount: 0,
        sourceValues: new Float32Array(0),
        targetData: new Float32Array(0),
      });
    },
    readAudioTap(_nodeId, frames = 512) {
      const count = Math.max(0, Number(frames) || 0);
      const meters = typeof getRemoteMeters === 'function' ? getRemoteMeters() : null;
      const rms = typeof meters?.rms === 'number' && Number.isFinite(meters.rms) ? meters.rms : 0;
      const peak =
        typeof meters?.peak === 'number' && Number.isFinite(meters.peak) ? meters.peak : 0;
      return {
        sampleRate: 48000,
        left: new Float32Array(count),
        right: new Float32Array(count),
        rmsL: rms,
        rmsR: rms,
        peakL: peak,
        peakR: peak,
        correlation: 0,
      };
    },
    snapshotLoop() {
      return Promise.resolve(null);
    },
    captureWindow() {
      return Promise.resolve(null);
    },
    readCpuTelemetry() {
      const cpu = typeof getRemoteMeters === 'function' ? getRemoteMeters()?.cpu : null;
      if (cpu) {
        return {
          lastBlockUs: cpu.lastBlockUs,
          peakBlockUs: cpu.peakBlockUs,
          overrunCount: cpu.overrunCount,
          quantumUs: cpu.quantumUs,
          cpuLoad: cpu.cpuLoad,
          avgBlockUs: cpu.avgBlockUs,
          avgCpuLoad: cpu.avgCpuLoad,
          overloadLevel: cpu.overloadLevel,
          overloadEvents: cpu.overloadEvents,
        };
      }
      return {
        lastBlockUs: 0,
        peakBlockUs: 0,
        overrunCount: 0,
        quantumUs: 2667,
        cpuLoad: 0,
        avgBlockUs: 0,
        avgCpuLoad: 0,
        overloadLevel: 0,
        overloadEvents: 0,
      };
    },
    resetCpuTelemetry() {},
    setQualityMode(modeNum) {
      qualityMode = modeNum;
      sendRemoteWs({
        kind: 'quality.setMode',
        mode: QUALITY_MODES[modeNum] ?? 'auto',
      });
      return Promise.resolve(true);
    },
    getQualityReport() {
      const cpu = typeof getRemoteMeters === 'function' ? getRemoteMeters()?.cpu : null;
      const mode = cpu?.mode ?? QUALITY_MODES[qualityMode] ?? 'auto';
      const overloadLevel = cpu?.overloadLevel ?? 0;
      const effectiveTier =
        cpu?.effectiveTier !== undefined
          ? cpu.effectiveTier
          : qualityMode === 0
            ? overloadLevel
            : qualityMode - 1;
      return {
        mode,
        effectiveTier,
        offline: Boolean(cpu?.offline),
        overloadLevel,
        overloadEvents: cpu?.overloadEvents ?? 0,
        avgCpuLoad: cpu?.avgCpuLoad ?? 0,
        remote: true,
      };
    },
    setIdleSleep() {
      return Promise.resolve(true);
    },
    setTransport(patch = {}) {
      if (patch && typeof patch === 'object') {
        transport = { ...transport, ...patch };
      }
      return Promise.resolve({ ...transport });
    },
    getTransport() {
      return { ...transport };
    },
    close() {
      ready = false;
      return Promise.resolve();
    },
  };
}

function resolveBridgeWsUrl(base) {
  const clean = normalizeBridgeBase(base);
  if (clean) {
    try {
      const parsed = new URL(clean);
      const wsProto = parsed.protocol === 'https:' || parsed.protocol === 'wss:' ? 'wss:' : 'ws:';
      const basePath = parsed.pathname.replace(/\/+$/, '');
      return `${wsProto}//${parsed.host}${basePath}/__manifold/ws?role=host`;
    } catch {
      return null;
    }
  }
  const loc = globalThis.location;
  if (loc && typeof loc.host === 'string' && loc.host) {
    const wsProto = loc.protocol === 'https:' ? 'wss:' : 'ws:';
    return `${wsProto}//${loc.host}/__manifold/ws?role=host`;
  }
  return null;
}

function flattenViewParameters(view, out = [], seen = new Set()) {
  for (const component of view ?? []) {
    if (!component) continue;
    if (component.type === 'parameter' && component.path && !seen.has(component.path)) {
      seen.add(component.path);
      out.push(component);
    }
    if (Array.isArray(component.children)) {
      flattenViewParameters(component.children, out, seen);
    }
    if (Array.isArray(component.tabs)) {
      for (const tab of component.tabs) {
        if (Array.isArray(tab?.children)) flattenViewParameters(tab.children, out, seen);
      }
    }
  }
  return out;
}

// Every published control of a lowered Device, by name: a root control keeps
// its own name ('cutoff'), a nested Device's control its path ('voice/cutoff').
function controlTable(device, { graph, project, view }) {
  const entries = [];
  const viewParams = flattenViewParameters(view);
  const byPath = new Map(viewParams.map((c) => [c.path, c]));
  // Preserve authored presentation order first, then include any declared endpoint
  // omitted from a custom present() face so player.setControl() never drops it.
  const orderedPaths = viewParams.map((c) => c.path);
  for (const ep of project.endpoints ?? []) {
    if (ep?.path && !byPath.has(ep.path)) orderedPaths.push(ep.path);
  }
  for (const path of orderedPaths) {
    const component = byPath.get(path) ?? { type: 'parameter', path };
    const endpoint = graph.findParameter(path);
    if (!endpoint) continue;
    const node = graph.find(endpoint.nodeId);
    let description = graph
      .describeNode(node)
      .parameters.find((parameter) => parameter.id === endpoint.id);
    if (node?.type === 'control-value') {
      const firstEdge = (project.signal?.connections ?? []).find((e) => e.from === endpoint.nodeId);
      if (firstEdge) {
        const dstNode = graph.find(firstEdge.to);
        if (dstNode) {
          const dstSpec = configuredWorkspaceType(dstNode);
          const dstParamId = dstSpec?.inputParameters?.[firstEdge.inputPort];
          if (Number.isInteger(dstParamId)) {
            const fanoutDesc = dstSpec.parameters?.find((p) => p.id === dstParamId);
            if (fanoutDesc) description = fanoutDesc;
          }
        }
      }
    }
    const name = path.slice(1);
    const choices = description?.choices ?? component.choices;
    const choiceValues = description?.choiceValues ?? component.choiceValues;
    const meta = Object.freeze({
      id: name,
      path,
      label: component.label ?? name,
      min: endpoint.min,
      max: endpoint.max,
      default: endpoint.default,
      ...(component.unit ? { unit: component.unit } : {}),
      ...(component.group ? { group: component.group } : {}),
      ...(component.scale ? { scale: component.scale } : {}),
      discrete: Boolean(component.discrete || description?.discrete),
      ...(choices
        ? {
            choices: Object.freeze([...choices]),
            choiceValues: Object.freeze(choices.map((_, index) => choiceValues?.[index] ?? index)),
          }
        : {}),
    });
    entries.push({
      name,
      meta,
      endpoint,
      control: device.controls[name] ?? meta,
      value: parameterValue(project, path),
    });
  }
  return entries;
}

/** Web Audio hosting for a Device. The caller retains ownership of its AudioContext. */
export class BrowserDeviceHost {
  #context;
  #host;
  #preparedRuntime = null;
  #qualityMode = 0;
  #device;
  #session;
  #started = false;
  #closed = false;
  #routing;
  #midi = new Map();
  #byName = new Map();
  #byPath = new Map();
  #values = new Map();
  #snapshot = Object.freeze({});
  #snapshotDirty = false;
  #remoteSnapshotResolvers = [];
  #controls = Object.freeze({});
  #presets = Object.freeze([]);
  #resourcePool = createResourcePool();
  #uploadedResources = new Map();
  #nodeIdToKey = new Map();
  #instances = new Map();
  #listeners = new Set();
  #modListeners = new Set();
  #morphStateListeners = new Set();
  #remoteAppState = null;
  #remoteAppStateListeners = new Set();
  #remoteMessageListeners = new Set();
  #remoteMeters = Object.freeze({ rms: 0, peak: 0, nodeMeters: null, cpu: null });
  #remoteMeterListeners = new Set();
  #modSources = Object.freeze([]);
  #modSourceByKey = new Map();
  #modRoutes = new Map();
  #modRoutesSnapshot = Object.freeze([]);
  #maxModRoutes = MAX_MOD_ROUTES;
  #modSlotOwners = new Array(MAX_MOD_ROUTES).fill(null);
  #modPreview = null;
  #modTelemetryActive = undefined;
  #polyTargetsByPath = new Map();
  #voiceEpoch = 0;
  #controlSeq = 0;
  #latestControlSeq = new Map();
  #pendingControlBatch = new Map();
  #pendingControlFlush = false;
  #modQueue = Promise.resolve();
  #networkBridgeUrl = '';
  #networkBridgeActive = false;
  #networkReconnectTimer = null;
  #networkReconnectMs = 500;
  #networkMeterTimer = null;
  #networkMeterLastNonZero = false;
  #networkMeterTickCount = 0;
  #networkMeterLastCpuSig = '';
  #defaultTapNodeId = null;
  #remoteClientMode = false;
  #remoteCatalogManaged = false;
  #remoteAppPath = null;
  #remoteWsUrlOverride = null;
  #pendingRemoteWsQueue = [];
  #networkWs = null;
  #networkWsUrl = null;
  #morphSiteIds = [];
  #morphBankSlots = new Set();
  #morphEditorMeta = null;
  #networkControlUnsub = null;
  #suppressNetworkOut = false;
  #batchingNetworkOut = false;

  constructor(context, options = {}) {
    this.#context = context;
    this.#remoteClientMode = Boolean(options.remoteClient ?? globalThis.__MANIFOLD_REMOTE_CLIENT__);
    if (typeof options.remoteWsUrl === 'string' && options.remoteWsUrl.trim()) {
      this.#remoteWsUrlOverride = options.remoteWsUrl.trim();
    }
    if (typeof options.bridgeUrl === 'string') {
      this.#networkBridgeUrl = normalizeBridgeBase(options.bridgeUrl);
    }
    if (options.maxModRoutes !== undefined) {
      const limit = Number(options.maxModRoutes);
      if (!Number.isInteger(limit) || limit < 1 || limit > MAX_MOD_ROUTES) {
        fail(`maxModRoutes must be an integer in [1, ${MAX_MOD_ROUTES}]`);
      }
      this.#maxModRoutes = limit;
      this.#modSlotOwners = new Array(limit).fill(null);
    }
    if (this.#remoteClientMode) {
      // Thin remote-client adapter: never touches AudioContext, AudioWorklet, or Wasm.
      this.#host = createRemoteGraphHostAdapter(
        (payload) => this.#sendRemoteWs(payload),
        () => this.#remoteMeters,
      );
      this.#preparedRuntime = null;
      return;
    }
    // Both modes load manifold-node-v1 packs and `modules` dynamically, so the
    // choice depends only on whether shared memory is available.
    const execution =
      options.execution ??
      (globalThis.crossOriginIsolated && typeof SharedArrayBuffer !== 'undefined'
        ? 'prepared'
        : 'worklet');
    const { value: host, runtime } = observePreparedRuntimeCreation(
      () => new BrowserGraphHost(context, { ...options, execution }),
    );
    this.#host = host;
    this.#preparedRuntime = runtime;
  }

  get ready() {
    if (this.#closed) return false;
    if (this.#remoteClientMode) return this.#host.ready;
    return !!this.#session && this.#host.ready;
  }
  get diagnostics() {
    return this.#host.diagnostics;
  }
  /** Lock-free SAB snapshot of AudioWorklet block time (`lastBlockUs`, `peakBlockUs`, `overrunCount`, `quantumUs`, `cpuLoad`, `avgBlockUs`, `avgCpuLoad`, `overloadLevel`, `overloadEvents`). */
  readCpuTelemetry(options) {
    this.#requireReady();
    return this.#host.readCpuTelemetry(options);
  }
  /** Reset rolling CPU telemetry, peak/overrun counters, and overload hysteresis state. */
  resetCpuTelemetry() {
    this.#requireReady();
    this.#host.resetCpuTelemetry();
  }
  /** Set adaptive/pinned DSP quality mode (`'auto' | 'studio' | 'live' | 'eco' | 0 | 1 | 2 | 3`). */
  async setQualityMode(mode) {
    this.#requireReady();
    const { mode: modeNum } = normalizeQualityMode(mode);
    this.#qualityMode = modeNum;
    if (typeof this.#host.setQualityMode === 'function') {
      await this.#host.setQualityMode(modeNum);
    } else if (
      this.#preparedRuntime &&
      !this.#preparedRuntime.closed &&
      this.#preparedRuntime.ready
    ) {
      await this.#preparedRuntime.setQualityMode(modeNum);
    }
    return this.getQualityReport();
  }
  /** Snapshot active quality mode, effective quality tier, offline state, and CPU overload telemetry. */
  getQualityReport() {
    this.#requireReady();
    if (typeof this.#host.getQualityReport === 'function') {
      return this.#host.getQualityReport();
    }
    if (this.#preparedRuntime && !this.#preparedRuntime.closed && this.#preparedRuntime.ready) {
      return this.#preparedRuntime.getQualityReport();
    }
    const cpu = this.#host.readCpuTelemetry();
    const overloadLevel = cpu?.overloadLevel ?? 0;
    const effectiveTier = this.#qualityMode === 0 ? overloadLevel : this.#qualityMode - 1;
    const offline =
      typeof OfflineAudioContext !== 'undefined' && this.#context instanceof OfflineAudioContext;
    return {
      mode: QUALITY_MODES[this.#qualityMode] ?? 'auto',
      effectiveTier,
      offline,
      overloadLevel,
      overloadEvents: cpu?.overloadEvents ?? 0,
      avgCpuLoad: cpu?.avgCpuLoad ?? 0,
    };
  }
  /** Accepted control values by name, as one frozen snapshot that changes identity only on change. */
  get values() {
    if (this.#snapshotDirty) {
      this.#snapshot = Object.freeze(Object.fromEntries(this.#values));
      this.#snapshotDirty = false;
    }
    return this.#snapshot;
  }
  /** Declared control metadata by name. */
  get controls() {
    return this.#controls;
  }
  /** Declared factory presets, in declaration order. */
  get presets() {
    return this.#presets;
  }
  /** Content-addressed deduplicated resource pool adopted from this Device. */
  get resourcePool() {
    return this.#resourcePool;
  }
  /** Declared modulation sources (logical list; polyphonic sources include `voiceSlots`). */
  get modSources() {
    return this.#modSources;
  }
  /** Current additive modulation routes (identity-stable frozen snapshot). */
  get modRoutes() {
    return this.#modRoutesSnapshot;
  }

  #adoptDevice(device, lowered) {
    this.#voiceEpoch = ++voiceEpoch;
    const { graph, project } = lowered;
    this.#device = device;
    this.#instances.clear();
    this.#nodeIdToKey.clear();
    this.#uploadedResources.clear();
    this.#resourcePool = createResourcePool();
    this.#midi.clear();
    this.#defaultTapNodeId = null;
    this.#byName.clear();
    this.#byPath.clear();
    this.#values.clear();
    this.#latestControlSeq.clear();
    for (const instance of project.instances) {
      this.#instances.set(instance.path, instance.nodeId);
      const short = instance.path
        .replace(/^\/device\/[^/]+\/processors\//, '')
        .replace(/\/processors\//g, '/');
      if (short !== instance.path) {
        this.#instances.set(short, instance.nodeId);
        this.#nodeIdToKey.set(instance.nodeId, short);
      } else if (!this.#nodeIdToKey.has(instance.nodeId)) {
        this.#nodeIdToKey.set(instance.nodeId, instance.path);
      }
      const sigNode = project.signal.nodes.find((n) => n.id === instance.nodeId);
      if (sigNode?.type === 'midi-input')
        this.#midi.set(instance.path.split('/').at(-1), instance.nodeId);
      if (sigNode?.type === 'audio-tap') this.#defaultTapNodeId = instance.nodeId;
    }
    if (device.resourcePool && device.resourcePool.size > 0) {
      this.#resourcePool.merge(device.resourcePool);
    }
    if (project.resourcePool) {
      this.#resourcePool.merge(project.resourcePool);
    }
    for (const res of project.nodeResources ?? []) {
      const key = this.#nodeIdToKey.get(res.nodeId);
      if (key) {
        const slot = res.slot ?? 0;
        this.#uploadedResources.set(`${key}:${slot}`, {
          processorKey: key,
          slot,
          kind: res.kind,
          meta: new Float32Array(res.meta ?? []),
          data: new Float32Array(res.data ?? []),
        });
      }
    }
    const devicePresetMeta = new Map((device.presets ?? []).map((p) => [p.name, p]));
    this.#presets = Object.freeze(
      (project.presets ?? []).map((p) => {
        const extra = devicePresetMeta.get(p.name);
        return Object.freeze({
          ...(extra?.schemaVersion === PRESET_SCHEMA_VERSION
            ? { schemaVersion: PRESET_SCHEMA_VERSION }
            : {}),
          name: p.name,
          ...(extra?.category !== undefined ? { category: extra.category } : {}),
          ...(Array.isArray(extra?.tags) ? { tags: Object.freeze([...extra.tags]) } : {}),
          values: Object.freeze({ ...p.values }),
          ...(extra?.switches ? { switches: Object.freeze({ ...extra.switches }) } : {}),
          ...(Array.isArray(p.modRoutes)
            ? { modRoutes: Object.freeze(p.modRoutes.map((r) => Object.freeze({ ...r }))) }
            : {}),
          ...(extra?.resources ? { resources: Object.freeze({ ...extra.resources }) } : {}),
        });
      }),
    );
    for (const entry of controlTable(device, lowered)) {
      this.#byName.set(entry.name, entry);
      this.#byPath.set(entry.meta.path, entry);
      this.#values.set(entry.name, entry.value);
    }
    this.#adoptModulation(project);
    this.#controls = Object.freeze(
      Object.fromEntries([...this.#byName].map(([name, entry]) => [name, entry.meta])),
    );
    this.#snapshotDirty = true;
    this.#session = new LiveGraphSession(
      graph,
      (route) => this.#host.setRoute(route),
      (edit) => this.#host.setParameter(edit),
      null,
      (edits) => this.#host.setParameterBatch(edits),
      () => this.#host.readPublishedParameters(),
    );
  }

  #remoteCatalogChanged({ name, appPath, controls } = {}) {
    if (!Array.isArray(controls) || controls.length === 0) return false;
    if (this.#byName.size === 0) return true;
    const nextName = typeof name === 'string' && name.trim() ? name.trim() : null;
    if (nextName && this.#device?.name && nextName !== this.#device.name) return true;
    const nextAppPath = typeof appPath === 'string' && appPath.startsWith('/') ? appPath : null;
    if (nextAppPath && this.#remoteAppPath && nextAppPath !== this.#remoteAppPath) return true;
    let validCount = 0;
    for (const raw of controls) {
      if (!raw || typeof raw !== 'object') continue;
      const rawPath =
        typeof raw.path === 'string' && raw.path
          ? raw.path.startsWith('/')
            ? raw.path
            : `/${raw.path}`
          : typeof raw.key === 'string' && raw.key
            ? `/${raw.key.replace(/^\/+/, '')}`
            : null;
      if (!rawPath) continue;
      const ctrlName =
        typeof raw.key === 'string' && raw.key ? raw.key : rawPath.replace(/^\/+/, '');
      validCount++;
      const existing = this.#byName.get(ctrlName);
      if (!existing || existing.meta.path !== rawPath) return true;
    }
    return validCount !== this.#byName.size;
  }

  #hydrateFromRemoteCatalog({ name, appPath, controls, values, presets, modSources } = {}) {
    const canReplaceCatalog = this.#remoteCatalogManaged || this.#byName.size === 0;
    const catalogChanged =
      canReplaceCatalog && this.#remoteCatalogChanged({ name, appPath, controls });
    const resolvedName =
      typeof name === 'string' && name.trim() ? name.trim() : this.#device?.name || 'Remote Device';
    if (!this.#device || catalogChanged) {
      this.#device = {
        name: resolvedName,
        toPresentation: () => ({
          name: this.#device?.name ?? resolvedName,
          controls: Object.values(this.#controls),
        }),
      };
    } else if (
      this.#remoteCatalogManaged &&
      typeof name === 'string' &&
      name.trim() &&
      this.#device.name === 'Remote Device'
    ) {
      this.#device.name = name.trim();
    }
    if (typeof appPath === 'string' && appPath.startsWith('/') && canReplaceCatalog) {
      this.#remoteAppPath = appPath;
    }
    if (this.#midi.size === 0) {
      this.#midi.set('midi', 0);
    }
    if (catalogChanged) {
      this.#byName.clear();
      this.#byPath.clear();
      this.#values.clear();
      this.#pendingControlBatch.clear();
      this.#latestControlSeq.clear();
      const hydratedPairs = [];
      let idx = 0;
      for (const raw of controls) {
        if (!raw || typeof raw !== 'object') continue;
        const rawPath =
          typeof raw.path === 'string' && raw.path
            ? raw.path.startsWith('/')
              ? raw.path
              : `/${raw.path}`
            : typeof raw.key === 'string' && raw.key
              ? `/${raw.key.replace(/^\/+/, '')}`
              : null;
        if (!rawPath) continue;
        const ctrlName =
          typeof raw.key === 'string' && raw.key ? raw.key : rawPath.replace(/^\/+/, '');
        const min = Number.isFinite(Number(raw.min)) ? Number(raw.min) : 0;
        const max = Number.isFinite(Number(raw.max)) ? Number(raw.max) : 1;
        const def = Number.isFinite(Number(raw.default))
          ? Number(raw.default)
          : Number.isFinite(Number(raw.value))
            ? Number(raw.value)
            : min;
        const meta = Object.freeze({
          id: ctrlName,
          path: rawPath,
          label: typeof raw.label === 'string' && raw.label ? raw.label : ctrlName,
          min,
          max,
          default: def,
          unit: typeof raw.unit === 'string' ? raw.unit : '',
          group: typeof raw.group === 'string' ? raw.group : 'Controls',
          ...(typeof raw.scale === 'string' && raw.scale ? { scale: raw.scale } : {}),
          discrete: Boolean(raw.discrete),
          ...(Array.isArray(raw.choices) ? { choices: Object.freeze([...raw.choices]) } : {}),
          ...(Array.isArray(raw.choiceValues)
            ? { choiceValues: Object.freeze(raw.choiceValues.map(Number)) }
            : {}),
        });
        const entry = {
          name: ctrlName,
          control: null,
          endpoint: { nodeId: 0, id: idx++, default: def },
          meta,
        };
        this.#byName.set(ctrlName, entry);
        this.#byPath.set(rawPath, entry);
        const val =
          values &&
          typeof values === 'object' &&
          typeof values[rawPath] === 'number' &&
          Number.isFinite(values[rawPath])
            ? values[rawPath]
            : values &&
                typeof values === 'object' &&
                typeof values[ctrlName] === 'number' &&
                Number.isFinite(values[ctrlName])
              ? values[ctrlName]
              : Number.isFinite(Number(raw.value))
                ? Number(raw.value)
                : def;
        hydratedPairs.push([entry, val]);
      }
      this.#controls = Object.freeze(
        Object.fromEntries([...this.#byName].map(([k, entry]) => [k, entry.meta])),
      );
      this.#snapshotDirty = true;
      if (hydratedPairs.length > 0) {
        this.#publish(hydratedPairs, { f32Tolerance: false, suppressNetwork: true });
      }
    }
    if (
      catalogChanged ||
      (Array.isArray(presets) && presets.length > 0 && this.#presets.length === 0)
    ) {
      const nextPresets = Array.isArray(presets)
        ? presets
            .filter((p) => p && typeof p.name === 'string')
            .map((p) =>
              Object.freeze({
                name: p.name,
                ...(p.category !== undefined ? { category: p.category } : {}),
                ...(Array.isArray(p.tags) ? { tags: Object.freeze([...p.tags]) } : {}),
                values: Object.freeze({}),
              }),
            )
        : [];
      this.#presets = Object.freeze(nextPresets);
    }
    if (
      catalogChanged ||
      (Array.isArray(modSources) && modSources.length > 0 && this.#modSources.length === 0)
    ) {
      this.#modSourceByKey.clear();
      const list = [];
      let slot = 0;
      if (Array.isArray(modSources)) {
        for (const s of modSources) {
          if (!s || typeof s.key !== 'string' || !s.key) continue;
          const info = Object.freeze({
            key: s.key,
            label: typeof s.label === 'string' && s.label ? s.label : s.key,
            bipolar: Boolean(s.bipolar),
            slot: slot++,
            voiceSlots: null,
            reduction: 'first',
          });
          list.push(info);
          this.#modSourceByKey.set(info.key, info);
        }
      }
      this.#modSources = Object.freeze(list);
    }
  }

  /**
   * Prepare as an ultra-thin zero-lowering Remote UI client hydrated directly from the host's
   * WebSocket `snapshot` (never builds or lowers the DSP graph, never touches AudioContext/Wasm).
   */
  async prepareRemote(options = {}) {
    if (this.#started || this.#closed)
      throw new Error('Create a new host to prepare another device');
    if (!this.#remoteClientMode) {
      this.#remoteClientMode = true;
      this.#host = createRemoteGraphHostAdapter((payload) => this.#sendRemoteWs(payload));
      this.#preparedRuntime = null;
    }
    if (typeof options.remoteWsUrl === 'string' && options.remoteWsUrl.trim()) {
      this.#remoteWsUrlOverride = options.remoteWsUrl.trim();
    }
    this.#remoteCatalogManaged = true;
    this.#started = true;
    await this.#host.prepare(null);
    if (this.#closed) throw new Error('Device host was closed during preparation');
    this.#hydrateFromRemoteCatalog(options);

    const waitForSnapshot = options.waitForSnapshot !== false;
    const timeoutMs = Number.isFinite(Number(options.timeoutMs))
      ? Math.max(0, Number(options.timeoutMs))
      : 2000;

    let snapshotPromise = null;
    if (waitForSnapshot && typeof globalThis.WebSocket === 'function') {
      snapshotPromise = new Promise((resolve) => {
        let settled = false;
        const done = () => {
          if (settled) return;
          settled = true;
          clearTimeout(timer);
          resolve();
        };
        const timer = setTimeout(done, timeoutMs);
        if (typeof timer.unref === 'function') timer.unref();
        this.#remoteSnapshotResolvers.push(done);
      });
    }

    this.#connectRemoteClientWs();
    if (snapshotPromise && this.#networkWs) {
      await snapshotPromise;
    } else if (this.#remoteSnapshotResolvers.length > 0) {
      for (const fn of this.#remoteSnapshotResolvers.splice(0)) fn();
    }
    return this;
  }

  async prepare(device) {
    if (this.#remoteClientMode && !device) {
      return this.prepareRemote();
    }
    if (this.#started || this.#closed)
      throw new Error('Create a new host to prepare another device');
    const lowered = lowerDevice(device);
    const { project } = lowered;
    this.#remoteCatalogManaged = true;
    this.#started = true;
    if (this.#remoteClientMode) {
      await this.#host.prepare(project);
      if (this.#closed) throw new Error('Device host was closed during preparation');
      this.#adoptDevice(device, lowered);
      this.#connectRemoteClientWs();
      return this;
    }
    await this.#host.prepare(project);
    if (this.#closed) throw new Error('Device host was closed during preparation');
    this.#routing = new BrowserAudioRouting(this.#context, this.#host);
    this.#adoptDevice(device, lowered);
    // Quietly auto-reattach to an already-active local preview network bridge after a page reload.
    if (typeof globalThis.WebSocket === 'function' && typeof globalThis.fetch === 'function') {
      this.getNetworkStatus()
        .then((status) => {
          if (status?.active && !this.#closed) {
            this.#networkBridgeActive = true;
            const wsUrl = resolveBridgeWsUrl(this.#networkBridgeUrl);
            if (wsUrl) this.#connectNetworkWs(wsUrl);
          }
        })
        .catch(() => {});
    }
    return this;
  }

  /** Compile another Device with the same I/O layout off the audio thread and swap
   *  atomically at the next audio block boundary without stopping audio (prepared mode). */
  async replaceDevice(device) {
    this.#requireReady();
    const lowered = lowerDevice(device);
    const { project } = lowered;
    await this.#host.replaceGraph(project);
    if (this.#closed) throw new Error('Device host was closed during replacement');
    this.#adoptDevice(device, lowered);
    return this;
  }

  #requireReady() {
    if (!this.ready) throw new Error('Prepare the device before using its host');
  }

  // A DeviceControl reference, a control name ('cutoff', 'voice/cutoff') or a path ('/cutoff').
  #entry(control) {
    if (typeof control === 'string') {
      const entry = control.startsWith('/') ? this.#byPath.get(control) : this.#byName.get(control);
      if (!entry)
        fail(
          `Unknown control ${JSON.stringify(control)}. Controls: ${[...this.#byName.keys()].join(', ') || 'none'}`,
        );
      return entry;
    }
    const path = deviceControlPath(this.#device, control);
    return this.#byPath.get(path) ?? fail(`Control ${path} is not published by this device`);
  }

  #edit(control, value) {
    const entry = this.#entry(control);
    const number = resolveParameterValue(entry.meta, value, entry.meta.label);
    if (!Number.isFinite(number) || number < entry.meta.min || number > entry.meta.max)
      fail(`Invalid ${entry.name} value ${value}; expected ${entry.meta.min} to ${entry.meta.max}`);
    return { entry, value: number };
  }

  #publish(pairs, { f32Tolerance = false, suppressNetwork = false } = {}) {
    const changed = [];
    for (const [entry, value] of pairs) {
      const current = this.#values.get(entry.name);
      if (current === value) continue;
      if (
        f32Tolerance &&
        typeof current === 'number' &&
        typeof value === 'number' &&
        Math.fround(current) === Math.fround(value)
      ) {
        continue;
      }
      this.#values.set(entry.name, value);
      changed.push([entry, value]);
    }
    if (!changed.length) return changed;
    this.#snapshotDirty = true;
    const prevSuppress = this.#suppressNetworkOut;
    if (suppressNetwork) this.#suppressNetworkOut = true;
    const getValues = () => this.values;
    try {
      for (const [entry, value] of changed) {
        const event = {
          name: entry.name,
          path: entry.meta.path,
          control: entry.control,
          value,
          get values() {
            return getValues();
          },
        };
        for (const listener of [...this.#listeners]) listener(event);
      }
    } finally {
      this.#suppressNetworkOut = prevSuppress;
    }
    return changed;
  }

  #accept(project, entries) {
    const changed = [];
    for (const entry of entries) {
      const value = parameterValue(project, entry.meta.path);
      const current = this.#values.get(entry.name);
      // Float32 round-trip of the same value we already published optimistically
      // should not trigger a duplicate listener tick or micro-snapback.
      if (
        current !== value &&
        !(
          typeof current === 'number' &&
          typeof value === 'number' &&
          Math.fround(current) === Math.fround(value)
        )
      ) {
        changed.push([entry, value]);
        this.#values.set(entry.name, value);
      }
    }
    if (!changed.length) return;
    this.#snapshotDirty = true;
    const getValues = () => this.values;
    for (const [entry, value] of changed) {
      const event = {
        name: entry.name,
        path: entry.meta.path,
        control: entry.control,
        value,
        get values() {
          return getValues();
        },
      };
      for (const listener of [...this.#listeners]) listener(event);
    }
  }

  toPresentation() {
    this.#requireReady();
    return this.#device.toPresentation();
  }

  toProjectJson() {
    this.#requireReady();
    return JSON.stringify(this.#session.toProject());
  }

  connectInput(name, source, sourceOutput = 0) {
    this.#requireReady();
    if (!this.#remoteClientMode) {
      this.#routing.connectInput(name, source, sourceOutput);
    }
    return this;
  }

  connectOutput(name, destination, destinationInput = 0) {
    this.#requireReady();
    this.#host.connectOutput(name, destination, destinationInput);
    return this;
  }

  sendMidi(input, event) {
    this.#requireReady();
    const resolvedInput =
      typeof input === 'string' && input ? input : (this.#midi.keys().next().value ?? 'midi');
    let normalizedEvent = event;
    if (event && typeof event === 'object' && typeof event.type === 'string') {
      const map = {
        'note-on': 'noteOn',
        'note-off': 'noteOff',
        panic: 'allNotesOff',
        'all-notes-off': 'allNotesOff',
        'pitch-bend': 'pitchBend',
        'control-change': 'controlChange',
      };
      const mapped = map[event.type];
      if (mapped) normalizedEvent = { ...event, type: mapped };
    }
    if (this.#remoteClientMode) {
      this.#sendRemoteWs({ kind: 'midi-event', input: resolvedInput, event: normalizedEvent });
      return Promise.resolve(true);
    }
    const nodeId = this.#midi.get(resolvedInput);
    const encoded = encodeMidiEvent(nodeId, normalizedEvent);
    return Promise.resolve(this.#host.sendEvent(encoded));
  }

  #enqueueMod(fn) {
    const run = this.#modQueue.then(fn, fn);
    this.#modQueue = run.catch(() => {});
    return run;
  }

  setControl(control, value) {
    let edit;
    try {
      this.#requireReady();
      edit = this.#edit(control, value);
    } catch (error) {
      return Promise.reject(error);
    }
    const { entry } = edit;
    const seq = ++this.#controlSeq;
    const fromNetwork = this.#suppressNetworkOut;
    this.#latestControlSeq.set(entry.name, seq);
    this.#publish([[entry, edit.value]], { suppressNetwork: fromNetwork });
    if (this.#remoteClientMode) {
      this.#latestControlSeq.delete(entry.name);
      return Promise.resolve(edit.value);
    }
    return new Promise((resolve, reject) => {
      const existing = this.#pendingControlBatch.get(entry.name);
      if (existing) {
        existing.value = edit.value;
        existing.seq = seq;
        existing.fromNetwork = fromNetwork;
        existing.resolvers.push({ resolve, reject });
      } else {
        this.#pendingControlBatch.set(entry.name, {
          entry,
          value: edit.value,
          seq,
          fromNetwork,
          resolvers: [{ resolve, reject }],
        });
      }
      if (!this.#pendingControlFlush) {
        this.#pendingControlFlush = true;
        queueMicrotask(() => {
          void this.#flushControlBatch();
        });
      }
    });
  }

  async #flushControlBatch() {
    this.#pendingControlFlush = false;
    if (!this.#pendingControlBatch.size) return;
    const batch = [...this.#pendingControlBatch.values()];
    this.#pendingControlBatch.clear();
    if (this.#closed || !this.#session) {
      const err = new Error('Device host closed before control update flushed');
      for (const item of batch) {
        for (const r of item.resolvers) r.reject(err);
      }
      return;
    }
    if (batch.length === 1) {
      const { entry, value, seq, fromNetwork, resolvers } = batch[0];
      try {
        const result = await this.#session.setParameterPathFast(
          entry.meta.path,
          value,
          () => this.#latestControlSeq.get(entry.name) !== seq,
        );
        if (this.#latestControlSeq.get(entry.name) === seq) {
          this.#latestControlSeq.delete(entry.name);
          if (!result.skipped) {
            this.#publish([[entry, result.value]], {
              f32Tolerance: true,
              suppressNetwork: fromNetwork,
            });
          }
        }
        const currentVal = this.#values.get(entry.name);
        for (const r of resolvers) r.resolve(currentVal);
      } catch (error) {
        if (this.#latestControlSeq.get(entry.name) === seq) {
          this.#latestControlSeq.delete(entry.name);
          this.#publish([[entry, parameterValue(this.#session.toProject(), entry.meta.path)]], {
            f32Tolerance: true,
            suppressNetwork: fromNetwork,
          });
        }
        for (const r of resolvers) r.reject(error);
      }
      return;
    }
    const activeItems = batch.filter(
      (item) => this.#latestControlSeq.get(item.entry.name) === item.seq,
    );
    if (!activeItems.length) {
      for (const item of batch) {
        const currentVal = this.#values.get(item.entry.name);
        for (const r of item.resolvers) r.resolve(currentVal);
      }
      return;
    }
    try {
      const acceptedValues = await this.#session.setParametersFast(
        activeItems.map(({ entry, value }) => ({
          nodeId: entry.endpoint.nodeId,
          id: entry.endpoint.id,
          value,
        })),
      );
      const localPairs = [];
      const networkPairs = [];
      for (let i = 0; i < activeItems.length; i++) {
        const { entry, seq, fromNetwork } = activeItems[i];
        if (this.#latestControlSeq.get(entry.name) === seq) {
          this.#latestControlSeq.delete(entry.name);
          if (fromNetwork) networkPairs.push([entry, acceptedValues[i]]);
          else localPairs.push([entry, acceptedValues[i]]);
        }
      }
      if (localPairs.length) {
        this.#publish(localPairs, { f32Tolerance: true, suppressNetwork: false });
      }
      if (networkPairs.length) {
        this.#publish(networkPairs, { f32Tolerance: true, suppressNetwork: true });
      }
      for (const item of batch) {
        const currentVal = this.#values.get(item.entry.name);
        for (const r of item.resolvers) r.resolve(currentVal);
      }
    } catch (error) {
      const project = this.#session.toProject();
      const localReverted = [];
      const networkReverted = [];
      for (const { entry, seq, fromNetwork } of activeItems) {
        if (this.#latestControlSeq.get(entry.name) === seq) {
          this.#latestControlSeq.delete(entry.name);
          const pair = [entry, parameterValue(project, entry.meta.path)];
          if (fromNetwork) networkReverted.push(pair);
          else localReverted.push(pair);
        }
      }
      if (localReverted.length) {
        this.#publish(localReverted, { f32Tolerance: true, suppressNetwork: false });
      }
      if (networkReverted.length) {
        this.#publish(networkReverted, { f32Tolerance: true, suppressNetwork: true });
      }
      for (const item of batch) {
        for (const r of item.resolvers) r.reject(error);
      }
    }
  }

  /** Apply several controls as one acknowledged group, e.g. a preset. */
  async setControls(values) {
    this.#requireReady();
    if (!values || typeof values !== 'object' || Array.isArray(values))
      fail('setControls expects { [control name or path]: value }');
    const edits = Object.entries(values).map(([control, value]) => this.#edit(control, value));
    if (new Set(edits.map((edit) => edit.entry)).size !== edits.length)
      fail('setControls names each control once');
    if (!edits.length) return this.values;
    const seq = ++this.#controlSeq;
    const fromNetwork = this.#suppressNetworkOut;
    for (const { entry } of edits) this.#latestControlSeq.set(entry.name, seq);
    const sendAsBatch = !fromNetwork && edits.length > 1 && Boolean(this.#networkWs);
    const prevBatching = this.#batchingNetworkOut;
    if (sendAsBatch) this.#batchingNetworkOut = true;
    let changed;
    try {
      changed = this.#publish(
        edits.map(({ entry, value }) => [entry, value]),
        { suppressNetwork: fromNetwork },
      );
    } finally {
      this.#batchingNetworkOut = prevBatching;
    }
    if (sendAsBatch && changed.length > 0) {
      if (changed.length === 1) {
        const [entry, value] = changed[0];
        this.#sendRemoteWs({
          kind: 'parameter',
          path: entry.meta.path,
          name: entry.name,
          value,
        });
      } else {
        const batchValues = {};
        for (const [entry, value] of changed) {
          batchValues[entry.meta.path] = value;
        }
        this.#sendRemoteWs({
          kind: 'parameters',
          values: batchValues,
        });
      }
    }
    if (this.#remoteClientMode) {
      for (const { entry } of edits) this.#latestControlSeq.delete(entry.name);
      return this.values;
    }
    try {
      const acceptedValues =
        edits.length === 1
          ? [
              (await this.#session.setParameterPathFast(edits[0].entry.meta.path, edits[0].value))
                .value,
            ]
          : await this.#session.setParametersFast(
              edits.map(({ entry, value }) => ({
                nodeId: entry.endpoint.nodeId,
                id: entry.endpoint.id,
                value,
              })),
            );
      const pairs = [];
      for (let i = 0; i < edits.length; i++) {
        const entry = edits[i].entry;
        if (this.#latestControlSeq.get(entry.name) === seq) {
          this.#latestControlSeq.delete(entry.name);
          pairs.push([entry, acceptedValues[i]]);
        }
      }
      if (pairs.length) {
        this.#publish(pairs, { f32Tolerance: true, suppressNetwork: fromNetwork });
      }
      return this.values;
    } catch (error) {
      const project = this.#session.toProject();
      const reverted = [];
      for (const { entry } of edits) {
        if (this.#latestControlSeq.get(entry.name) === seq) {
          this.#latestControlSeq.delete(entry.name);
          reverted.push([entry, parameterValue(project, entry.meta.path)]);
        }
      }
      if (reverted.length) {
        this.#publish(reverted, { f32Tolerance: true, suppressNetwork: fromNetwork });
      }
      throw error;
    }
  }

  /** The current accepted value. */
  getControl(control) {
    this.#requireReady();
    return this.#values.get(this.#entry(control).name);
  }

  /**
   * Apply a declared preset by name (exact or case-insensitive) or a PresetV2 object.
   * Restores `values`, `switches`, `modRoutes`, and pooled `resources` automatically.
   */
  async loadPreset(nameOrV2, options = {}) {
    this.#requireReady();
    let preset;
    if (typeof nameOrV2 === 'string') {
      if (!nameOrV2.trim()) fail('loadPreset expects a preset name or PresetV2 object');
      const lower = nameOrV2.trim().toLowerCase();
      preset =
        this.#presets.find((p) => p.name === nameOrV2) ??
        this.#presets.find((p) => p.name.toLowerCase() === lower);
      if (!preset) {
        const available = this.#presets.map((p) => p.name).join(', ') || 'none';
        fail(`Unknown preset ${JSON.stringify(nameOrV2)}. Available presets: ${available}`);
      }
    } else if (nameOrV2 && typeof nameOrV2 === 'object' && !Array.isArray(nameOrV2)) {
      preset = nameOrV2;
    } else {
      fail('loadPreset expects a preset name or PresetV2 object');
    }

    const mergedControls = {};
    if (preset.values && typeof preset.values === 'object' && !Array.isArray(preset.values)) {
      Object.assign(mergedControls, preset.values);
    }
    if (preset.switches && typeof preset.switches === 'object' && !Array.isArray(preset.switches)) {
      Object.assign(mergedControls, preset.switches);
    }

    const snapshot =
      Object.keys(mergedControls).length > 0 ? await this.setControls(mergedControls) : this.values;

    if (Array.isArray(preset.modRoutes)) {
      const isConcrete =
        preset.modRoutes.length > 0 &&
        preset.modRoutes.every(
          (r) => r && Number.isInteger(r.dstNodeId) && Number.isInteger(r.srcSlot),
        );
      if (preset.modRoutes.length === 0) {
        await this.clearModRoutes();
      } else if (isConcrete) {
        await this.#enqueueMod(() => this.#applyRawModRoutes(preset.modRoutes));
      } else {
        await this.#enqueueMod(async () => {
          this.#modPreview = null;
          this.#modRoutes.clear();
          await this.#clearNonBankModRoutes();
          for (const route of preset.modRoutes) {
            await this.#applyModRoute(route, { commit: true });
          }
          this.#syncSessionModulation();
          this.#publishModRoutes();
        });
      }
    }

    if (
      preset.resources &&
      typeof preset.resources === 'object' &&
      !Array.isArray(preset.resources)
    ) {
      const optPool = options?.pool
        ? isResourcePool(options.pool)
          ? options.pool
          : createResourcePool(options.pool)
        : null;
      const inlinePool = preset.resourcePool
        ? isResourcePool(preset.resourcePool)
          ? preset.resourcePool
          : createResourcePool(preset.resourcePool)
        : null;

      for (const [targetKey, digestOrPayload] of Object.entries(preset.resources)) {
        const { processorKey, slot: keySlot } = parseResourceTargetKey(targetKey);
        let resolved;
        if (typeof digestOrPayload === 'string') {
          resolved =
            optPool?.get(digestOrPayload) ??
            inlinePool?.get(digestOrPayload) ??
            this.#resourcePool.get(digestOrPayload) ??
            null;
          if (!resolved) {
            fail(
              `Missing pooled resource digest ${JSON.stringify(digestOrPayload)} for "${targetKey}"`,
            );
          }
        } else if (digestOrPayload && typeof digestOrPayload === 'object') {
          resolved = normalizeResourceEntry(digestOrPayload);
        } else {
          fail(`Invalid resource entry for "${targetKey}"`);
        }
        const slot = targetKey.includes(':') ? keySlot : (resolved.slot ?? 0);
        await this.uploadResource(processorKey, {
          slot,
          kind: resolved.kind,
          meta: resolved.meta,
          data: resolved.data,
        });
      }
    }

    return snapshot;
  }

  /**
   * Snapshot the live host state (controls, switches, modulation routes, and uploaded
   * node resources) as a `schemaVersion: 2` PresetV2 record.
   */
  exportPresetV2(name, options = {}) {
    this.#requireReady();
    if (typeof name !== 'string' || !name.trim()) {
      fail('exportPresetV2 expects a non-empty preset name');
    }
    const splitSwitches = options.splitSwitches !== false;
    const includeModRoutes = options.includeModRoutes !== false;
    const includeResources = options.includeResources !== false;
    const values = {};
    const switches = {};
    for (const [controlName, value] of this.#values.entries()) {
      const entry = this.#byName.get(controlName);
      if (splitSwitches && entry?.meta?.discrete) {
        switches[controlName] = value;
      } else {
        values[controlName] = value;
      }
    }

    const modRoutes = includeModRoutes
      ? this.#modRoutesSnapshot.map((r) => ({
          id: r.id,
          src: r.src,
          dst: r.dst,
          amount: r.amount,
          bipolar: r.bipolar,
          stereo: r.stereo,
          bypass: r.bypass,
          power: r.power,
          scale: r.scale,
          min: r.min,
          max: r.max,
          ...(r.aux != null ? { aux: r.aux, auxAmount: r.auxAmount } : {}),
        }))
      : undefined;

    const resources = {};
    if (includeResources) {
      const slotCounts = new Map();
      for (const rec of this.#uploadedResources.values()) {
        slotCounts.set(rec.processorKey, (slotCounts.get(rec.processorKey) ?? 0) + 1);
      }
      for (const rec of this.#uploadedResources.values()) {
        const key =
          rec.slot === 0 && (slotCounts.get(rec.processorKey) ?? 0) === 1
            ? rec.processorKey
            : `${rec.processorKey}:${rec.slot}`;
        resources[key] = {
          kind: rec.kind,
          slot: rec.slot,
          meta: rec.meta,
          data: rec.data,
        };
      }
    }
    if (options.resources && typeof options.resources === 'object') {
      Object.assign(resources, options.resources);
    }

    return createPresetV2(
      {
        name: name.trim(),
        ...(options.category !== undefined ? { category: options.category } : {}),
        ...(options.tags !== undefined ? { tags: options.tags } : {}),
        values,
        ...(Object.keys(switches).length > 0 ? { switches } : {}),
        ...(modRoutes !== undefined ? { modRoutes } : {}),
        ...(Object.keys(resources).length > 0 ? { resources } : {}),
      },
      options.pool ?? null,
    );
  }

  #adoptModulation(project) {
    this.#modSourceByKey.clear();
    this.#modRoutes.clear();
    this.#modSlotOwners.fill(null);
    this.#morphBankSlots.clear();
    this.#morphSiteIds = [];
    this.#morphEditorMeta = null;
    this.#modPreview = null;
    this.#modTelemetryActive = project.modulation?.telemetryActive;
    this.#polyTargetsByPath.clear();

    const catalog = buildModulationCatalog(
      project.endpoints ?? [],
      project.signal?.nodes ?? [],
      project.signal?.connections ?? [],
      project.modulation?.sources ?? [],
      configuredWorkspaceType,
    );
    for (const [k, v] of catalog.polyTargetsByPath) this.#polyTargetsByPath.set(k, v);
    for (const [k, v] of catalog.modSourceByKey) this.#modSourceByKey.set(k, v);
    this.#modSources = catalog.modSources;
    this.#rebuildLogicalRoutes(project.modulation?.routes ?? []);
  }

  #rebuildLogicalRoutes(rawRoutes) {
    this.#modRoutes.clear();
    for (let s = 0; s < this.#modSlotOwners.length; s++) {
      if (this.#modSlotOwners[s] !== MORPH_BANK_SLOT_OWNER) {
        this.#modSlotOwners[s] = null;
      }
    }
    for (let i = 0; i < rawRoutes.length; i++) {
      const r = rawRoutes[i];
      const slot = Number.isInteger(r.slot) ? r.slot : i;
      const id =
        r.id ??
        `${r.srcKey ?? r.srcSlot}->${(r.dstPath ?? `${r.dstNodeId}:${r.dstParamId}`).replace(/^\//, '')}`;
      let existing = this.#modRoutes.get(id);
      if (!existing) {
        existing = {
          id,
          src: r.srcKey ?? String(r.srcSlot),
          dst: (r.dstPath ?? '').replace(/^\//, '') || `${r.dstNodeId}:${r.dstParamId}`,
          amount: r.amount ?? 0,
          bipolar: Boolean(r.bipolar),
          stereo: Boolean(r.stereo),
          bypass: Boolean(r.bypass),
          power: r.power ?? 0,
          scale: r.scale ?? 'linear',
          min: r.min,
          max: r.max,
          aux: r.auxSrcSlot !== undefined ? this.#findSourceKeyBySlot(r.auxSrcSlot) : null,
          auxAmount: r.auxAmount ?? 1,
          slots: [],
          concreteRoutes: [],
        };
        this.#modRoutes.set(id, existing);
      }
      if (Number.isInteger(slot) && slot >= 0 && slot < this.#modSlotOwners.length) {
        existing.slots.push(slot);
        existing.concreteRoutes.push({ ...r, slot });
        this.#modSlotOwners[slot] = id;
      }
    }
    this.#publishModRoutes();
  }

  #committedConcreteRoutes() {
    const routes = [];
    for (const [id, entry] of this.#modRoutes) {
      if (this.#modPreview?.id === id) {
        if (this.#modPreview.previous?.concreteRoutes?.length) {
          routes.push(...this.#modPreview.previous.concreteRoutes);
        }
        continue;
      }
      if (entry.concreteRoutes?.length) {
        routes.push(...entry.concreteRoutes);
      }
    }
    routes.sort((a, b) => a.slot - b.slot);
    return routes;
  }

  #syncSessionModulation() {
    if (!this.#session) return;
    const current = this.#session.getModulation();
    const sources = current?.sources ?? [];
    const routes = this.#committedConcreteRoutes();
    const telemetryActive =
      this.#modTelemetryActive !== undefined ? this.#modTelemetryActive : current?.telemetryActive;
    if (!sources.length && !routes.length && telemetryActive === undefined) {
      this.#session.setModulation(null);
      return;
    }
    this.#session.setModulation({
      sources,
      routes,
      ...(telemetryActive !== undefined ? { telemetryActive } : {}),
    });
  }

  #findSourceKeyBySlot(slot) {
    for (const s of this.#modSources) {
      if (s.slot === slot) return s.key;
      if (s.voiceSlots?.includes(slot)) return s.key;
    }
    return null;
  }

  #publishModRoutes() {
    this.#modRoutesSnapshot = Object.freeze(
      [...this.#modRoutes.values()].map((r) =>
        Object.freeze({
          id: r.id,
          src: r.src,
          dst: r.dst,
          amount: r.amount,
          bipolar: r.bipolar,
          stereo: r.stereo,
          bypass: r.bypass,
          power: r.power,
          scale: r.scale,
          min: r.min,
          max: r.max,
          aux: r.aux,
          auxAmount: r.auxAmount,
        }),
      ),
    );
    for (const listener of [...this.#modListeners]) listener(this.#modRoutesSnapshot);
    if (!this.#remoteClientMode && this.#networkWs?.readyState === 1) {
      this.#sendRemoteWs({
        kind: 'morph-state',
        morphEditorMeta: this.#morphEditorMeta,
        morphBankSlots: [...this.#morphBankSlots],
        modRoutes: [...this.#modRoutesSnapshot],
      });
    }
  }

  #resolveModSource(src) {
    const key =
      typeof src === 'string'
        ? src.trim().replace(/^\//, '')
        : src && typeof src === 'object' && typeof src.key === 'string'
          ? src.key.trim().replace(/^\//, '')
          : '';
    const found = this.#modSourceByKey.get(key);
    if (!found) {
      const avail = this.#modSources.map((s) => s.key).join(', ') || 'none';
      fail(`Unknown modulation source ${JSON.stringify(src)}. Sources: ${avail}`);
    }
    return found;
  }

  #resolveModDestination(dst) {
    const entry = this.#entry(dst);
    const polyTargets = this.#polyTargetsByPath.get(entry.meta.path);
    return {
      name: entry.name,
      path: entry.meta.path,
      min: entry.meta.min,
      max: entry.meta.max,
      targets: polyTargets ?? [{ nodeId: entry.endpoint.nodeId, paramId: entry.endpoint.id }],
      isPoly: Boolean(polyTargets),
    };
  }

  #allocModSlots(id, count, reuseSlots = []) {
    return preflightModRouteSlots(this.#modSlotOwners, id, count, reuseSlots, this.#maxModRoutes);
  }

  async #clearNonBankModRoutes() {
    if (this.#morphBankSlots.size === 0) {
      this.#modSlotOwners.fill(null);
      await this.#host.sendNodeCommand(0, GRAPH_CMD.MOD_CLEAR_ROUTES, []);
      return;
    }
    const toRemove = [];
    for (let s = 0; s < this.#modSlotOwners.length; s++) {
      const owner = this.#modSlotOwners[s];
      if (owner !== null && owner !== MORPH_BANK_SLOT_OWNER) {
        this.#modSlotOwners[s] = null;
        toRemove.push(s);
      }
    }
    if (toRemove.length > 0) {
      await Promise.all(
        toRemove.map((slot) => this.#host.sendNodeCommand(0, GRAPH_CMD.MOD_REMOVE_ROUTE, [slot])),
      );
    }
  }

  async #applyRawModRoutes(rawRoutes) {
    this.#modPreview = null;
    // Preflight slot assignments when an active MorphBank occupies reserved slots so
    // permanent/preset routes never collide with bank slots and overflow rejects atomically.
    const staged = [];
    const shadowOwners = this.#modSlotOwners.map((owner) =>
      owner === MORPH_BANK_SLOT_OWNER ? MORPH_BANK_SLOT_OWNER : null,
    );
    for (let i = 0; i < rawRoutes.length; i++) {
      const r = rawRoutes[i];
      const preferred = Number.isInteger(r.slot) ? r.slot : i;
      let slot = preferred;
      if (slot < 0 || slot >= this.#maxModRoutes || shadowOwners[slot] !== null) {
        const free = preflightModRouteSlots(
          shadowOwners,
          r.id ?? `raw-${i}`,
          1,
          [],
          this.#maxModRoutes,
        );
        slot = free[0];
      }
      shadowOwners[slot] = r.id ?? `raw-${i}`;
      staged.push({ ...r, slot });
    }
    await this.#clearNonBankModRoutes();
    const cmds = [];
    for (const r of staged) {
      cmds.push(
        this.#host.sendNodeCommand(
          0,
          GRAPH_CMD.MOD_SET_ROUTE,
          encodeModRouteCommand({ ...r, slot: r.slot }, r.slot),
        ),
      );
    }
    await Promise.all(cmds);
    this.#rebuildLogicalRoutes(staged);
    this.#syncSessionModulation();
  }

  async #applyModRoute(route, { commit = true, suppressNetwork = false } = {}) {
    this.#requireReady();
    if (!route || typeof route !== 'object') fail('setModRoute expects a route object');
    const srcMeta = this.#resolveModSource(route.src);
    const dstMeta = this.#resolveModDestination(route.dst);
    const auxMeta = route.aux != null ? this.#resolveModSource(route.aux) : null;
    const id =
      typeof route.id === 'string' && route.id.trim()
        ? route.id.trim()
        : `${srcMeta.key}->${dstMeta.name}`;
    const amount = Number(route.amount ?? 0);
    if (!Number.isFinite(amount) || Math.abs(amount) > 4) {
      fail(`Invalid modulation amount ${route.amount}; expected [-4, 4]`);
    }
    const power = Number(route.power ?? 0);
    if (!Number.isFinite(power) || Math.abs(power) > 4) {
      fail(`Invalid modulation power ${route.power}; expected [-4, 4]`);
    }
    const scale = route.scale === 'log' ? 'log' : 'linear';
    const bipolar = Boolean(route.bipolar);
    const stereo = Boolean(route.stereo);
    const bypass = Boolean(route.bypass);
    const min = Number.isFinite(route.min) ? route.min : dstMeta.min;
    const max = Number.isFinite(route.max) ? route.max : dstMeta.max;
    const auxAmount = Number.isFinite(route.auxAmount) ? route.auxAmount : 1;
    if (Math.abs(auxAmount) > 4) {
      fail(`Invalid modulation auxAmount ${route.auxAmount}; expected [-4, 4]`);
    }

    // Atomic slot-budget preflight before mutating any ownership or sending any
    // host commands: an over-budget polyphonic route fails cleanly with the
    // previous patch untouched.
    const existing = this.#modRoutes.get(id);
    const slots = this.#allocModSlots(id, dstMeta.targets.length, existing?.slots ?? []);
    const existingSlotSet = new Set(existing?.slots ?? []);
    const newlyAllocatedSlots = slots.filter((s) => !existingSlotSet.has(s));
    const shrunkSlots = existing ? existing.slots.filter((s) => !slots.includes(s)) : [];

    const concreteRoutes = dstMeta.targets.map((target, idx) => {
      const slot = slots[idx];
      const srcSlot =
        dstMeta.isPoly && srcMeta.voiceSlots && srcMeta.voiceSlots[idx] !== undefined
          ? srcMeta.voiceSlots[idx]
          : srcMeta.slot;
      const auxSrcSlot = auxMeta
        ? dstMeta.isPoly && auxMeta.voiceSlots && auxMeta.voiceSlots[idx] !== undefined
          ? auxMeta.voiceSlots[idx]
          : auxMeta.slot
        : undefined;
      return {
        slot,
        id,
        srcKey: srcMeta.key,
        dstPath: dstMeta.path,
        srcSlot,
        dstNodeId: target.nodeId,
        dstParamId: target.paramId,
        amount,
        bipolar,
        stereo,
        bypass,
        power,
        scale,
        min,
        max,
        ...(auxSrcSlot !== undefined ? { auxSrcSlot, auxAmount } : {}),
      };
    });

    let results;
    try {
      results = await Promise.all(
        concreteRoutes.map((concrete) =>
          this.#host.sendNodeCommand(
            0,
            GRAPH_CMD.MOD_SET_ROUTE,
            encodeModRouteCommand({ ...concrete, active: true }),
          ),
        ),
      );
    } catch (err) {
      await this.#rollbackModRoute(newlyAllocatedSlots, existing);
      throw err;
    }
    if (!results.every(Boolean)) {
      await this.#rollbackModRoute(newlyAllocatedSlots, existing);
      fail(`Rust engine rejected modulation route "${id}"`);
    }

    // Release any extra slots only after the replacement batch succeeded.
    if (shrunkSlots.length) {
      await Promise.all(
        shrunkSlots.map((oldSlot) =>
          this.#host.sendNodeCommand(0, GRAPH_CMD.MOD_REMOVE_ROUTE, [oldSlot]),
        ),
      );
      for (const oldSlot of shrunkSlots) {
        this.#modSlotOwners[oldSlot] = null;
      }
    }
    for (const slot of slots) {
      this.#modSlotOwners[slot] = id;
    }

    const stored = {
      id,
      src: srcMeta.key,
      dst: dstMeta.name,
      amount,
      bipolar,
      stereo,
      bypass,
      power,
      scale,
      min,
      max,
      aux: auxMeta ? auxMeta.key : null,
      auxAmount,
      slots,
      concreteRoutes,
    };
    this.#modRoutes.set(id, stored);
    if (commit) {
      if (this.#modPreview?.id === id) {
        this.#modPreview = null;
      }
      this.#syncSessionModulation();
      if (!suppressNetwork && !this.#suppressNetworkOut) {
        this.#sendRemoteWs({
          kind: 'mod-route-set',
          route: {
            id,
            src: srcMeta.key,
            dst: dstMeta.name,
            amount,
            bipolar,
            stereo,
            bypass,
            power,
            scale,
            min,
            max,
            ...(auxMeta ? { aux: auxMeta.key, auxAmount } : {}),
          },
        });
      }
    }
    this.#publishModRoutes();
    return this.#modRoutesSnapshot.find((r) => r.id === id);
  }

  async #rollbackModRoute(newlyAllocatedSlots, existing) {
    const cleanup = [];
    for (const slot of newlyAllocatedSlots) {
      cleanup.push(
        this.#host.sendNodeCommand(0, GRAPH_CMD.MOD_REMOVE_ROUTE, [slot]).catch(() => false),
      );
    }
    if (existing?.concreteRoutes?.length) {
      for (const concrete of existing.concreteRoutes) {
        cleanup.push(
          this.#host
            .sendNodeCommand(
              0,
              GRAPH_CMD.MOD_SET_ROUTE,
              encodeModRouteCommand({ ...concrete, active: true }),
            )
            .catch(() => false),
        );
      }
    }
    if (cleanup.length) {
      await Promise.all(cleanup);
    }
  }

  /** Add or update a live additive modulation route (auto-expands across poly() voices). */
  setModRoute(route) {
    this.#requireReady();
    const suppressNetwork = this.#suppressNetworkOut;
    return this.#enqueueMod(() => this.#applyModRoute(route, { commit: true, suppressNetwork }));
  }

  /** Stage a temporary hover-audition modulation route (call `revertModPreview()` to undo). */
  previewModRoute(route) {
    this.#requireReady();
    return this.#enqueueMod(async () => {
      if (!route || typeof route !== 'object') fail('previewModRoute expects a route object');
      const srcMeta = this.#resolveModSource(route.src);
      const dstMeta = this.#resolveModDestination(route.dst);
      const id =
        typeof route.id === 'string' && route.id.trim()
          ? route.id.trim()
          : `${srcMeta.key}->${dstMeta.name}`;
      if (this.#modPreview && this.#modPreview.id !== id) {
        await this.#revertModPreviewImpl();
      }
      if (!this.#modPreview) {
        const prior = this.#modRoutes.get(id);
        this.#modPreview = {
          id,
          previous: prior
            ? {
                ...prior,
                slots: [...prior.slots],
                concreteRoutes: (prior.concreteRoutes ?? []).map((r) => ({ ...r })),
              }
            : null,
        };
      }
      return this.#applyModRoute({ ...route, id }, { commit: false });
    });
  }

  async #revertModPreviewImpl() {
    if (!this.#modPreview) return false;
    const { id, previous } = this.#modPreview;
    this.#modPreview = null;
    if (previous) {
      await this.#applyModRoute(previous, { commit: true });
    } else {
      await this.#removeModRouteImpl(id);
    }
    return true;
  }

  /** Revert the active hover-audition modulation preview, if any. */
  revertModPreview() {
    return this.#enqueueMod(() => this.#revertModPreviewImpl());
  }

  async #removeModRouteImpl(id, { suppressNetwork = false } = {}) {
    this.#requireReady();
    const existing = this.#modRoutes.get(id);
    if (!existing) return false;
    for (const slot of existing.slots) {
      this.#modSlotOwners[slot] = null;
    }
    this.#modRoutes.delete(id);
    if (this.#modPreview?.id === id) this.#modPreview = null;
    this.#syncSessionModulation();
    this.#publishModRoutes();
    await Promise.all(
      existing.slots.map((slot) =>
        this.#host.sendNodeCommand(0, GRAPH_CMD.MOD_REMOVE_ROUTE, [slot]),
      ),
    );
    if (!suppressNetwork && !this.#suppressNetworkOut) {
      this.#sendRemoteWs({ kind: 'mod-route-remove', id });
    }
    return true;
  }

  /** Remove a modulation route by id, restoring unmodulated base parameter values. */
  removeModRoute(id) {
    this.#requireReady();
    const suppressNetwork = this.#suppressNetworkOut;
    return this.#enqueueMod(() => this.#removeModRouteImpl(id, { suppressNetwork }));
  }

  /** Clear all active non-MorphBank modulation routes, restoring unmodulated base values. */
  clearModRoutes() {
    this.#requireReady();
    const suppressNetwork = this.#suppressNetworkOut;
    return this.#enqueueMod(async () => {
      this.#modPreview = null;
      this.#modRoutes.clear();
      await this.#clearNonBankModRoutes();
      this.#syncSessionModulation();
      this.#publishModRoutes();
      if (!suppressNetwork && !this.#suppressNetworkOut) {
        this.#sendRemoteWs({ kind: 'mod-routes-clear' });
      }
      return true;
    });
  }

  /** Keep registered modulation sources awake for UI meters even with zero active routes. */
  async setModTelemetryActive(active) {
    this.#requireReady();
    const ok = await this.#host.sendNodeCommand(0, GRAPH_CMD.MOD_SET_TELEMETRY_ACTIVE, [
      active ? 1 : 0,
    ]);
    if (ok) {
      this.#modTelemetryActive = Boolean(active);
      this.#syncSessionModulation();
    }
    return ok;
  }

  #decorateModTelemetry(raw) {
    if (!raw) return null;
    const byKey = this.#modSourceByKey;
    const byName = this.#byName;
    const byPath = this.#byPath;
    const polyByPath = this.#polyTargetsByPath;
    const values = this.#values;
    return {
      ...raw,
      sourceValue(key, voiceIdx) {
        const src = byKey.get(key);
        if (!src) return 0;
        const sv = raw.sourceValues;
        if (Number.isInteger(voiceIdx) && src.voiceSlots?.length) {
          const vs = src.voiceSlots[voiceIdx];
          return vs !== undefined && vs < sv.length ? sv[vs] : 0;
        }
        const primary = src.slot < sv.length ? sv[src.slot] : 0;
        if (src.voiceSlots?.length && src.reduction === 'first' && Math.abs(primary) <= 1e-6) {
          let best = primary;
          let bestAbs = Math.abs(primary);
          for (let i = 0; i < src.voiceSlots.length; i++) {
            const vs = src.voiceSlots[i];
            if (vs < sv.length) {
              const v = sv[vs];
              const a = Math.abs(v);
              if (a > bestAbs) {
                best = v;
                bestAbs = a;
              }
            }
          }
          return best;
        }
        return primary;
      },
      targetEffective(controlNameOrPath, voiceIdx) {
        const entry =
          typeof controlNameOrPath === 'string' && controlNameOrPath.startsWith('/')
            ? byPath.get(controlNameOrPath)
            : byName.get(controlNameOrPath);
        if (!entry) return null;
        const poly = polyByPath.get(entry.meta.path);
        const td = raw.targetData;
        if (poly && poly.length > 0) {
          if (Number.isInteger(voiceIdx)) {
            const picked = poly[voiceIdx];
            if (!picked) return null;
            for (let i = 0; i < td.length; i += 4) {
              if (td[i] === picked.nodeId && td[i + 1] === picked.paramId) {
                return [td[i + 2], td[i + 3]];
              }
            }
            return null;
          }
          const base = values.get(entry.name);
          let fallback = null;
          let best = null;
          let bestDelta = -1;
          for (let v = 0; v < poly.length; v++) {
            const tgt = poly[v];
            for (let i = 0; i < td.length; i += 4) {
              if (td[i] === tgt.nodeId && td[i + 1] === tgt.paramId) {
                const effL = td[i + 2];
                const effR = td[i + 3];
                const delta = Number.isFinite(base)
                  ? Math.abs(effL - base) + Math.abs(effR - base)
                  : Math.abs(effL) + Math.abs(effR);
                if (v === 0) {
                  if (delta > 1e-6) return [effL, effR];
                  fallback = [effL, effR];
                } else if (fallback === null) {
                  fallback = [effL, effR];
                }
                if (delta > bestDelta) {
                  bestDelta = delta;
                  best = [effL, effR];
                }
                break;
              }
            }
          }
          return bestDelta > 1e-6 ? best : fallback;
        }
        const nodeId = entry.endpoint.nodeId;
        const paramId = entry.endpoint.id;
        for (let i = 0; i < td.length; i += 4) {
          if (td[i] === nodeId && td[i + 1] === paramId) {
            return [td[i + 2], td[i + 3]];
          }
        }
        return null;
      },
    };
  }

  /** Lock-free SAB flat modulation telemetry read (60 fps zero-alloc in prepared mode). */
  readModTelemetry(reuse = null) {
    this.#requireReady();
    return this.#decorateModTelemetry(this.#host.readModTelemetry(reuse));
  }

  /** Async flat modulation telemetry export (works in both prepared and non-SAB worklet modes). */
  async exportModTelemetry() {
    this.#requireReady();
    return this.#decorateModTelemetry(await this.#host.exportModTelemetry());
  }

  /** Capture active notes and their effective modulation targets in one resource read. */
  async exportVoiceTelemetry(allocator) {
    this.#requireReady();
    const node = this.#resolveNodeId(allocator, 'exportVoiceTelemetry');
    const epoch = this.#voiceEpoch;
    const result = await this.#host.exportNodeResource(node, {
      kind: NODE_RESOURCE.VOICE_TELEMETRY,
      slot: 0,
      offset: 0,
      maxMeta: 3,
      maxData: 128 * 10 + 256 * 9,
    });
    if (!result?.ok || epoch !== this.#voiceEpoch || this.#closed) return null;
    const { meta, data } = result;
    const [version, lanes, targets] = meta;
    if (
      version !== 1 ||
      !Number.isInteger(lanes) ||
      lanes < 1 ||
      lanes > 128 ||
      !Number.isInteger(targets) ||
      targets < 0 ||
      targets > 256 ||
      data.length !== lanes * 10 + targets * 9
    )
      return null;
    const u32 = (i) => data[i] + data[i + 1] * 65536;
    const voices = [];
    const byLane = new Map();
    for (let index = 0; index < lanes; index++) {
      const i = index * 10,
        flags = data[i + 4];
      if (!(flags & 1)) continue;
      // Fixed-width hex preserves the entire u64 stamp and sorts by onset.
      const generation = [9, 8, 7, 6]
        .map((part) => data[i + part].toString(16).padStart(4, '0'))
        .join('');
      const voice = Object.freeze({
        allocator: node,
        epoch,
        index,
        generation,
        channel: data[i],
        note: data[i + 1],
        noteId: flags & 8 ? u32(i + 2) : null,
        gate: Boolean(flags & 2),
        sustained: Boolean(flags & 4),
        velocity: data[i + 5],
      });
      voices.push(voice);
      byLane.set(index, voice);
    }
    voices.sort((a, b) => (a.generation < b.generation ? 1 : a.generation > b.generation ? -1 : 0));
    Object.freeze(voices);
    const rows = new Map();
    for (let i = lanes * 10; i < data.length; i += 9) {
      const voice = byLane.get(data[i]);
      if (!voice) continue;
      const nodeId = u32(i + 1) + u32(i + 3) * 4294967296;
      const paramId = u32(i + 5);
      const key = nodeId + ':' + paramId;
      rows.set(key, Object.freeze({ voice, value: Object.freeze([data[i + 7], data[i + 8]]) }));
    }
    // Snapshot the control map so stale snapshots remain internally coherent
    // even after a replacement Device is adopted by this host.
    const controls = new Map();
    for (const [name, entry] of this.#byName) {
      const path = entry.meta.path;
      const fanout = this.#polyTargetsByPath.get(path) ?? [];
      const members = Object.freeze(
        fanout.map(({ nodeId, paramId }) => rows.get(nodeId + ':' + paramId)).filter(Boolean),
      );
      controls.set(name, members);
      controls.set(path, members);
    }
    function focus(selector = 'newest') {
      if (selector === 'newest') return voices[0] ?? null;
      if (!selector || typeof selector !== 'object') return null;
      if ('generation' in selector) {
        if (selector.epoch !== epoch || selector.allocator !== node) return null;
        const voice = byLane.get(selector.index);
        return voice?.generation === selector.generation ? voice : null;
      }
      if (Number.isInteger(selector.noteId))
        return voices.find((v) => v.noteId === selector.noteId) ?? null;
      if (Number.isInteger(selector.note))
        return (
          voices.find(
            (v) =>
              v.note === selector.note &&
              (selector.channel === undefined || selector.channel === v.channel),
          ) ?? null
        );
      return null;
    }
    const empty = Object.freeze([]);
    const targetVoices = (name) => controls.get(name) ?? empty;
    return Object.freeze({
      voices,
      focus,
      targetVoices,
      targetEffective(name, selector) {
        const voice = focus(selector);
        return targetVoices(name).find((row) => row.voice === voice)?.value ?? null;
      },
      targetRange(name) {
        const rows = targetVoices(name);
        if (!rows.length) return null;
        const reduce = (op) =>
          Object.freeze([0, 1].map((channel) => op(...rows.map((r) => r.value[channel]))));
        return Object.freeze({ count: rows.length, min: reduce(Math.min), max: reduce(Math.max) });
      },
    });
  }

  /** Subscribe to logical modulation route changes. */
  onModulation(listener) {
    if (typeof listener !== 'function')
      throw new TypeError('onModulation expects a listener function');
    this.#modListeners.add(listener);
    return () => this.#modListeners.delete(listener);
  }

  #resolveNodeId(processorOrKey, operation) {
    let nodeId = null;
    if (Number.isInteger(processorOrKey)) {
      nodeId = processorOrKey;
    } else if (typeof processorOrKey === 'string') {
      nodeId = this.#instances.get(processorOrKey) ?? null;
    } else if (
      processorOrKey &&
      typeof processorOrKey === 'object' &&
      typeof processorOrKey.name === 'string'
    ) {
      nodeId = this.#instances.get(processorOrKey.name) ?? null;
    }
    if (nodeId === null)
      fail(
        `Unknown processor ${JSON.stringify(processorOrKey?.name ?? processorOrKey)} for ${operation}`,
      );
    return nodeId;
  }

  /** Read bounded DSP meter bands for a processor (by processor ref, key like 'env' / 'space/limiter', instance path, or numeric node ID). */
  async readMeters(processorOrKey, count = 8) {
    this.#requireReady();
    const nodeId = this.#resolveNodeId(processorOrKey, 'readMeters');
    return this.#host.readNodeMeters(nodeId, count);
  }

  /** Read bounded DSP meters for many processors in one batched call (lock-free SAB in prepared mode; single MessagePort round-trip fallback). */
  async readMetersBatch(entries) {
    this.#requireReady();
    if (Array.isArray(entries)) {
      const normalized = entries.map((entry) => {
        if (Array.isArray(entry)) {
          return {
            nodeId: this.#resolveNodeId(entry[0], 'readMetersBatch'),
            count: entry[1] ?? 8,
          };
        }
        if (entry && typeof entry === 'object' && 'processor' in entry) {
          return {
            nodeId: this.#resolveNodeId(entry.processor, 'readMetersBatch'),
            count: entry.count ?? 8,
          };
        }
        return {
          nodeId: this.#resolveNodeId(entry, 'readMetersBatch'),
          count: 8,
        };
      });
      return this.#host.readNodeMetersBatch(normalized);
    }
    if (entries && typeof entries === 'object') {
      const keys = Object.keys(entries);
      const normalized = keys.map((key) => {
        const spec = entries[key];
        if (typeof spec === 'number') {
          return { nodeId: this.#resolveNodeId(key, 'readMetersBatch'), count: spec };
        }
        if (Array.isArray(spec)) {
          return { nodeId: this.#resolveNodeId(spec[0], 'readMetersBatch'), count: spec[1] ?? 8 };
        }
        if (spec && typeof spec === 'object' && 'processor' in spec) {
          return {
            nodeId: this.#resolveNodeId(spec.processor, 'readMetersBatch'),
            count: spec.count ?? 8,
          };
        }
        return { nodeId: this.#resolveNodeId(spec, 'readMetersBatch'), count: 8 };
      });
      const values = await this.#host.readNodeMetersBatch(normalized);
      const out = {};
      for (let i = 0; i < keys.length; i++) out[keys[i]] = values[i];
      return out;
    }
    fail('readMetersBatch expects an array of processor requests or a { [key]: count } map');
  }

  /** Apply a bounded node-defined command (`CustomNode::apply_command`, e.g. updating `midiClip` notes or `automationLane` breakpoints live). Pass an array (such as `voices.voiceKeys('modMat')`) to broadcast to all matching nodes. */
  async sendCommand(processorOrKey, opcode, args = []) {
    this.#requireReady();
    if (Array.isArray(processorOrKey)) {
      const nodeIds = processorOrKey.map((item) => this.#resolveNodeId(item, 'sendCommand'));
      const results = await Promise.all(
        nodeIds.map((nodeId) => this.#host.sendNodeCommand(nodeId, opcode, args)),
      );
      return results.every(Boolean);
    }
    const nodeId = this.#resolveNodeId(processorOrKey, 'sendCommand');
    return this.#host.sendNodeCommand(nodeId, opcode, args);
  }

  /** Upload a generic `manifold-node-v1` resource (`CustomNode::receive_resource`) into a running processor without rebuilding the graph. Pass an array (such as `voices.voiceKeys('oscA')`) to broadcast to all matching nodes. */
  async uploadResource(processorOrKey, { slot = 0, kind, meta = [], data = [] }) {
    this.#requireReady();
    const recordUpload = (nodeId) => {
      const processorKey = this.#nodeIdToKey.get(nodeId);
      if (processorKey) {
        this.#uploadedResources.set(`${processorKey}:${slot}`, {
          processorKey,
          slot,
          kind,
          meta: new Float32Array(meta ?? []),
          data: new Float32Array(data ?? []),
        });
      }
    };
    if (Array.isArray(processorOrKey)) {
      const nodeIds = processorOrKey.map((item) => this.#resolveNodeId(item, 'uploadResource'));
      const results = await Promise.all(
        nodeIds.map((nodeId) => this.#host.uploadNodeResource(nodeId, { slot, kind, meta, data })),
      );
      for (let i = 0; i < nodeIds.length; i++) {
        if (results[i]) recordUpload(nodeIds[i]);
      }
      return results.every(Boolean);
    }
    const nodeId = this.#resolveNodeId(processorOrKey, 'uploadResource');
    const ok = await this.#host.uploadNodeResource(nodeId, { slot, kind, meta, data });
    if (ok) recordUpload(nodeId);
    return ok;
  }

  /** Hot-swap stereo interleaved Float32 PCM into a running sampler/slicer processor (`slot = 1`, `STEREO_PCM`) with zero graph rebuild. */
  async replaceSample(processorOrKey, pcm, sourceRate = 48000) {
    this.#requireReady();
    const nodeId = this.#resolveNodeId(processorOrKey, 'replaceSample');
    return this.#host.uploadNodeResource(nodeId, {
      slot: 1,
      kind: NODE_RESOURCE.STEREO_PCM,
      meta: [Number(sourceRate) || 48000],
      data: pcm,
    });
  }

  /** Export a generic `manifold-node-v1` resource slice (`CustomNode::export_resource`) from a processor. */
  async exportResource(processorOrKey, { slot = 0, kind, offset = 0, maxMeta = 0, maxData = 0 }) {
    this.#requireReady();
    const nodeId = this.#resolveNodeId(processorOrKey, 'exportResource');
    return this.#host.exportNodeResource(nodeId, { slot, kind, offset, maxMeta, maxData });
  }

  /** Copy a stopped `loopCapture` / `loopLayer` stereo PCM take through the bounded chunked snapshot path. */
  async snapshotLoop(processorOrKey) {
    this.#requireReady();
    const nodeId = this.#resolveNodeId(processorOrKey, 'snapshotLoop');
    return this.#host.snapshotLoop(nodeId);
  }

  /** Capture a rolling time window (seconds) from a `retrospectiveCapture` node through the bounded staging path. */
  async captureWindow(processorOrKey, window = 1) {
    this.#requireReady();
    const nodeId = this.#resolveNodeId(processorOrKey, 'captureWindow');
    return this.#host.captureWindow(nodeId, window);
  }

  /** Read the latest chronological stereo PCM window + stereo RMS/peak/correlation from an `audioTap` probe node. */
  async readTap(processorOrKey, frames = 512) {
    this.#requireReady();
    const clampedFrames = Math.max(16, Math.min(1024, Math.round(frames)));
    if (this.#remoteClientMode) {
      return this.#host.readAudioTap(0, clampedFrames);
    }
    const nodeId = this.#resolveNodeId(processorOrKey, 'readTap');
    const fast = this.#host.readAudioTap?.(nodeId, clampedFrames);
    if (fast) return fast;
    const offset = Math.max(0, 1024 - clampedFrames);
    const [meters, exported] = await Promise.all([
      this.#host.readNodeMeters(nodeId, 5),
      this.#host.exportNodeResource(nodeId, {
        slot: 0,
        kind: NODE_RESOURCE.STEREO_PCM,
        offset,
        maxMeta: 3,
        maxData: clampedFrames * 2,
      }),
    ]);
    const raw = exported?.data ?? new Float32Array(0);
    const meta = exported?.meta ?? new Float32Array(0);
    const count = Math.floor(raw.length / 2);
    const left = new Float32Array(count);
    const right = new Float32Array(count);
    for (let i = 0; i < count; i++) {
      left[i] = raw[i * 2];
      right[i] = raw[i * 2 + 1];
    }
    return {
      sampleRate: meta[0] || this.#context?.sampleRate || 48000,
      left,
      right,
      rmsL: meters[0] ?? 0,
      rmsR: meters[1] ?? 0,
      peakL: meters[2] ?? 0,
      peakR: meters[3] ?? 0,
      correlation: meters[4] ?? 0,
    };
  }

  /** Enable or disable universal opt-in zero-CPU idle sleep for bypassed/silent FX branches. */
  async setIdleSleep(enabled) {
    this.#requireReady();
    return this.#host.setIdleSleep(enabled);
  }

  /** Update the sample-accurate audio-thread host transport clock (`midiClip`, `clipPlayer`, `automationLane`, etc.). */
  async setTransport(patch = {}) {
    this.#requireReady();
    return this.#host.setTransport(patch);
  }

  /** Read the live audio-thread host transport state (exact PPQ when SAB is active). */
  getTransport() {
    this.#requireReady();
    return this.#host.getTransport();
  }

  #serializeBridgeControls() {
    const out = [];
    for (const [name, entry] of this.#byName.entries()) {
      const meta = entry.meta;
      out.push({
        key: name,
        path: meta.path,
        label: meta.label,
        min: meta.min,
        max: meta.max,
        default: meta.default,
        value: this.#values.get(name) ?? meta.default,
        unit: meta.unit ?? '',
        group: meta.group ?? 'Controls',
        ...(meta.scale ? { scale: meta.scale } : {}),
        discrete: Boolean(meta.discrete),
        ...(meta.choices ? { choices: [...meta.choices] } : {}),
        ...(meta.choiceValues ? { choiceValues: [...meta.choiceValues] } : {}),
      });
    }
    return out;
  }

  #serializeBridgePresets() {
    return this.#presets.map((p, index) => ({
      index,
      name: p.name,
      ...(p.category !== undefined ? { category: p.category } : {}),
      ...(Array.isArray(p.tags) ? { tags: [...p.tags] } : {}),
    }));
  }

  #stopNetworkMeterPump() {
    if (this.#networkMeterTimer !== null) {
      clearInterval(this.#networkMeterTimer);
      this.#networkMeterTimer = null;
    }
    this.#networkMeterLastNonZero = false;
    this.#networkMeterTickCount = 0;
    this.#networkMeterLastCpuSig = '';
  }

  #buildHostCpuPayload() {
    if (this.#remoteClientMode || !this.ready) return null;
    let cpu = null;
    let quality = null;
    try {
      cpu = this.readCpuTelemetry();
    } catch {}
    try {
      quality = this.getQualityReport();
    } catch {}
    if (!cpu && !quality) return null;
    return normalizeRemoteCpuPayload({
      ...(cpu ?? {}),
      ...(quality
        ? {
            mode: quality.mode,
            effectiveTier: quality.effectiveTier,
            offline: Boolean(quality.offline),
            overloadLevel: quality.overloadLevel ?? cpu?.overloadLevel ?? 0,
            overloadEvents: quality.overloadEvents ?? cpu?.overloadEvents ?? 0,
            avgCpuLoad: quality.avgCpuLoad ?? cpu?.avgCpuLoad ?? 0,
          }
        : {}),
    });
  }

  #startNetworkMeterPump() {
    this.#stopNetworkMeterPump();
    if (this.#remoteClientMode || this.#closed) return;
    this.#networkMeterTimer = setInterval(() => {
      if (this.#closed || !this.ready || !this.#networkWs || this.#networkWs.readyState !== 1) {
        return;
      }
      const tapNodeId = this.#defaultTapNodeId;
      this.#networkMeterTickCount++;
      const cpuTick = this.#networkMeterTickCount === 1 || this.#networkMeterTickCount % 2 === 0;
      const emit = (rms, peak) => {
        if (this.#closed || !this.#networkWs || this.#networkWs.readyState !== 1) return;
        const nonZero = rms > 1e-6 || peak > 1e-6;
        const cpu =
          cpuTick || nonZero || this.#networkMeterLastNonZero ? this.#buildHostCpuPayload() : null;
        const cpuSig = cpu
          ? `${Math.round(cpu.avgCpuLoad * 10000)}:${cpu.mode ?? ''}:${cpu.effectiveTier ?? ''}:${cpu.overloadLevel}:${cpu.overloadEvents}:${cpu.overrunCount}`
          : '';
        const cpuChanged = Boolean(cpu && cpuSig !== this.#networkMeterLastCpuSig);
        if (nonZero || this.#networkMeterLastNonZero || cpuChanged) {
          this.#networkMeterLastNonZero = nonZero;
          if (cpu) this.#networkMeterLastCpuSig = cpuSig;
          this.publishNetworkMeters({ rms, peak, ...(cpu ? { cpu } : {}) });
        }
      };
      if (tapNodeId !== null) {
        this.readTap(tapNodeId, 128)
          .then((tap) => {
            if (!tap) {
              if (cpuTick) emit(0, 0);
              return;
            }
            const rms = Math.max(Number(tap.rmsL) || 0, Number(tap.rmsR) || 0);
            const peak = Math.max(Number(tap.peakL) || 0, Number(tap.peakR) || 0);
            emit(rms, peak);
          })
          .catch(() => {
            if (cpuTick) emit(0, 0);
          });
      } else if (cpuTick) {
        emit(0, 0);
      }
    }, 100);
    if (typeof this.#networkMeterTimer.unref === 'function') {
      this.#networkMeterTimer.unref();
    }
  }

  /** Publish live RMS / peak / CPU / custom node meter telemetry to the local preview MCP & Remote Touch bridge. */
  publishNetworkMeters({ rms = 0, peak = 0, nodeMeters, cpu } = {}) {
    if (this.#remoteClientMode) return false;
    const safeRms = Number.isFinite(Number(rms)) ? Math.max(0, Number(rms)) : 0;
    const safePeak = Number.isFinite(Number(peak)) ? Math.max(0, Number(peak)) : 0;
    const normalizedCpu = cpu !== undefined ? normalizeRemoteCpuPayload(cpu) : null;
    return this.#sendRemoteWs({
      kind: 'meters',
      rms: safeRms,
      peak: safePeak,
      ...(nodeMeters !== undefined ? { nodeMeters } : {}),
      ...(normalizedCpu ? { cpu: normalizedCpu } : {}),
    });
  }

  #applyRemoteMeters(patch) {
    if (!patch || typeof patch !== 'object') return;
    const prev = this.#remoteMeters;
    const rms =
      typeof patch.rms === 'number' && Number.isFinite(patch.rms)
        ? Math.max(0, patch.rms)
        : prev.rms;
    const peak =
      typeof patch.peak === 'number' && Number.isFinite(patch.peak)
        ? Math.max(0, patch.peak)
        : prev.peak;
    const nodeMeters =
      patch.nodeMeters !== undefined ? (patch.nodeMeters ?? null) : prev.nodeMeters;
    const rawCpu =
      patch.cpu && typeof patch.cpu === 'object'
        ? patch.cpu
        : patch.quality && typeof patch.quality === 'object'
          ? patch.quality
          : patch.avgCpuLoad !== undefined || patch.effectiveTier !== undefined
            ? patch
            : null;
    const cpu = rawCpu ? normalizeRemoteCpuPayload(rawCpu) : prev.cpu;
    this.#remoteMeters = Object.freeze({ rms, peak, nodeMeters, cpu });
    for (const listener of this.#remoteMeterListeners) {
      try {
        listener(this.#remoteMeters);
      } catch {}
    }
  }

  #disconnectNetworkWs({ clearIntent = false } = {}) {
    this.#stopNetworkMeterPump();
    if (clearIntent) {
      this.#networkBridgeActive = false;
      this.#pendingRemoteWsQueue.length = 0;
    }
    if (this.#networkReconnectTimer !== null) {
      clearTimeout(this.#networkReconnectTimer);
      this.#networkReconnectTimer = null;
    }
    if (this.#networkControlUnsub) {
      try {
        this.#networkControlUnsub();
      } catch {}
      this.#networkControlUnsub = null;
    }
    const ws = this.#networkWs;
    this.#networkWs = null;
    this.#networkWsUrl = null;
    if (ws) {
      try {
        ws.onopen = null;
        ws.onmessage = null;
        ws.onclose = null;
        ws.onerror = null;
        if (ws.readyState === 0 || ws.readyState === 1) {
          ws.close();
        }
      } catch {}
    }
  }

  #sendRemoteWs(payload) {
    const ws = this.#networkWs;
    if (!ws) return false;
    if (ws.readyState === 0) {
      if (this.#pendingRemoteWsQueue.length < 128) {
        this.#pendingRemoteWsQueue.push(payload);
      }
      return true;
    }
    if (ws.readyState !== 1) return false;
    try {
      ws.send(JSON.stringify(payload));
      return true;
    } catch {
      return false;
    }
  }

  #applyInboundNetworkControl(pathOrName, rawValue, normalizedValue) {
    if (this.#closed || !this.ready || typeof pathOrName !== 'string' || !pathOrName) return;
    const entry = pathOrName.startsWith('/')
      ? this.#byPath.get(pathOrName)
      : this.#byName.get(pathOrName);
    if (!entry) return;
    let value = Number(rawValue);
    if (!Number.isFinite(value)) {
      const norm = Number(normalizedValue);
      if (!Number.isFinite(norm)) return;
      const clamped = Math.max(0, Math.min(1, norm));
      value = entry.meta.min + clamped * (entry.meta.max - entry.meta.min);
    }
    value = Math.max(entry.meta.min, Math.min(entry.meta.max, value));
    if (entry.meta.discrete) value = Math.round(value);
    const current = this.#values.get(entry.name);
    if (typeof current === 'number' && Math.fround(current) === Math.fround(value)) {
      return;
    }
    this.#suppressNetworkOut = true;
    try {
      this.setControl(entry.meta.path, value).catch(() => {});
    } finally {
      this.#suppressNetworkOut = false;
    }
  }

  #applyInboundNetworkControlBatch(valuesObj) {
    if (this.#closed || !this.ready || !valuesObj || typeof valuesObj !== 'object') return;
    const entries = Array.isArray(valuesObj)
      ? valuesObj.map((item) => [item?.path ?? item?.name, item?.value])
      : Object.entries(valuesObj);
    const batch = {};
    let count = 0;
    for (const [pathOrName, rawValue] of entries) {
      if (typeof pathOrName !== 'string' || !pathOrName) continue;
      const entry = pathOrName.startsWith('/')
        ? this.#byPath.get(pathOrName)
        : this.#byName.get(pathOrName);
      if (!entry) continue;
      let value = Number(rawValue);
      if (!Number.isFinite(value)) continue;
      value = Math.max(entry.meta.min, Math.min(entry.meta.max, value));
      if (entry.meta.discrete) value = Math.round(value);
      const current = this.#values.get(entry.name);
      if (typeof current === 'number' && Math.fround(current) === Math.fround(value)) {
        continue;
      }
      batch[entry.meta.path] = value;
      count++;
    }
    if (!count) return;
    this.#suppressNetworkOut = true;
    try {
      this.setControls(batch).catch(() => {});
    } finally {
      this.#suppressNetworkOut = false;
    }
  }

  #connectRemoteClientWs() {
    if (typeof globalThis.WebSocket !== 'function' || this.#closed) return;
    const cfg = globalThis.__MANIFOLD_REMOTE_CLIENT__ ?? {};
    let wsUrl =
      this.#remoteWsUrlOverride ||
      (typeof cfg.wsUrl === 'string' && cfg.wsUrl.trim() ? cfg.wsUrl.trim() : null);
    if (!wsUrl) {
      const loc = globalThis.location;
      if (!loc || !loc.host) return;
      const proto = loc.protocol === 'https:' ? 'wss:' : 'ws:';
      const wsPath = typeof cfg.wsPath === 'string' ? cfg.wsPath : '/__manifold/ws?role=remote';
      wsUrl = `${proto}//${loc.host}${wsPath}`;
    }
    this.#networkBridgeActive = true;
    this.#disconnectNetworkWs();
    let ws;
    try {
      ws = new globalThis.WebSocket(wsUrl);
    } catch {
      return;
    }
    this.#networkWs = ws;
    this.#networkWsUrl = wsUrl;

    const setPill = (state, label) => {
      try {
        globalThis.__manifoldSetRemotePill?.(state, label);
      } catch {}
    };

    this.#networkControlUnsub = this.onControl((change) => {
      if (this.#suppressNetworkOut || this.#batchingNetworkOut || this.#networkWs !== ws) return;
      this.#sendRemoteWs({
        kind: 'parameter',
        path: change.path,
        name: change.name,
        value: change.value,
      });
    });

    ws.onopen = () => {
      if (this.#networkWs !== ws || this.#closed) return;
      this.#networkReconnectMs = 500;
      setPill('wait', 'Connecting…');
      this.#sendRemoteWs({ kind: 'hello', role: 'remote' });
      if (this.#pendingRemoteWsQueue.length > 0) {
        const queued = this.#pendingRemoteWsQueue.splice(0);
        for (const msg of queued) {
          this.#sendRemoteWs(msg);
        }
      }
    };

    ws.onmessage = (ev) => {
      if (this.#networkWs !== ws || this.#closed) return;
      let msg;
      try {
        msg = JSON.parse(typeof ev.data === 'string' ? ev.data : String(ev.data ?? ''));
      } catch {
        return;
      }
      if (!msg || typeof msg !== 'object') return;
      if (msg.kind === 'snapshot') {
        setPill(
          msg.hostConnected ? 'live' : 'wait',
          msg.hostConnected ? 'Live' : 'Host Reloading…',
        );
        this.#hydrateFromRemoteCatalog(msg);
        let morphChanged = false;
        if (Object.hasOwn(msg, 'morphEditorMeta')) {
          this.#morphEditorMeta = msg.morphEditorMeta ?? null;
          morphChanged = true;
        }
        if (Array.isArray(msg.morphBankSlots)) {
          this.#morphBankSlots = new Set(msg.morphBankSlots);
          morphChanged = true;
        }
        if (msg.values && typeof msg.values === 'object') {
          const pairs = [];
          for (const [k, v] of Object.entries(msg.values)) {
            const entry = k.startsWith('/') ? this.#byPath.get(k) : this.#byName.get(k);
            if (entry && typeof v === 'number' && Number.isFinite(v)) {
              pairs.push([entry, v]);
            }
          }
          if (pairs.length) {
            this.#publish(pairs, { f32Tolerance: true, suppressNetwork: true });
          }
        }
        if (Object.hasOwn(msg, 'appState')) {
          this.#remoteAppState = msg.appState ?? null;
          this.#notifyRemoteAppState();
        }
        if (
          (msg.meters && typeof msg.meters === 'object') ||
          (msg.quality && typeof msg.quality === 'object')
        ) {
          this.#applyRemoteMeters({
            ...(msg.meters && typeof msg.meters === 'object' ? msg.meters : {}),
            ...(msg.quality && typeof msg.quality === 'object' ? { quality: msg.quality } : {}),
          });
        }
        if (Array.isArray(msg.modRoutes) && this.ready) {
          this.#enqueueMod(async () => {
            this.#modPreview = null;
            this.#modRoutes.clear();
            await this.#clearNonBankModRoutes();
            for (const route of msg.modRoutes) {
              try {
                await this.#applyModRoute(route, { commit: true, suppressNetwork: true });
              } catch {}
            }
            this.#syncSessionModulation();
            this.#publishModRoutes();
          }).catch(() => {});
        }
        if (morphChanged) this.#notifyMorphState();
        if (this.#remoteSnapshotResolvers.length > 0) {
          for (const fn of this.#remoteSnapshotResolvers.splice(0)) fn();
        }
      } else if (msg.kind === 'host-status') {
        setPill(
          msg.hostConnected ? 'live' : 'wait',
          msg.hostConnected ? 'Live' : 'Host Reloading…',
        );
      } else if (msg.kind === 'parameter') {
        const target = typeof msg.path === 'string' ? msg.path : msg.name;
        this.#applyInboundNetworkControl(target, msg.value, msg.normalized);
      } else if (msg.kind === 'parameters') {
        this.#applyInboundNetworkControlBatch(msg.values);
      } else if (msg.kind === 'morph-state') {
        let morphChanged = false;
        if (Object.hasOwn(msg, 'morphEditorMeta')) {
          this.#morphEditorMeta = msg.morphEditorMeta ?? null;
          morphChanged = true;
        }
        if (Array.isArray(msg.morphBankSlots)) {
          this.#morphBankSlots = new Set(msg.morphBankSlots);
          morphChanged = true;
        }
        if (morphChanged) this.#notifyMorphState();
      } else if (msg.kind === 'app-state') {
        this.#remoteAppState = msg.state ?? null;
        this.#notifyRemoteAppState();
      } else if (msg.kind === 'app-message') {
        this.#notifyRemoteMessage(msg.payload, msg);
      } else if (msg.kind === 'meters' || msg.kind === 'telemetry') {
        this.#applyRemoteMeters(msg);
      } else if (msg.kind === 'quality') {
        this.#applyRemoteMeters(msg.quality && typeof msg.quality === 'object' ? msg.quality : msg);
      } else if (msg.kind === 'mod-route-set' && msg.route && this.ready) {
        this.#enqueueMod(() =>
          this.#applyModRoute(msg.route, { commit: true, suppressNetwork: true }),
        ).catch(() => {});
      } else if (msg.kind === 'mod-route-remove' && msg.id && this.ready) {
        this.#enqueueMod(() => this.#removeModRouteImpl(msg.id, { suppressNetwork: true })).catch(
          () => {},
        );
      } else if (msg.kind === 'mod-routes-clear' && this.ready) {
        this.#suppressNetworkOut = true;
        try {
          this.clearModRoutes().catch(() => {});
        } finally {
          this.#suppressNetworkOut = false;
        }
      }
    };

    const scheduleReconnect = () => {
      if (this.#networkWs !== ws) return;
      setPill('err', 'Reconnecting…');
      this.#disconnectNetworkWs();
      if (this.#closed || !this.#networkBridgeActive) return;
      const delay = this.#networkReconnectMs;
      this.#networkReconnectMs = Math.min(Math.round(delay * 1.5), 4000);
      this.#networkReconnectTimer = setTimeout(() => {
        this.#networkReconnectTimer = null;
        if (!this.#closed && this.#networkBridgeActive) {
          this.#connectRemoteClientWs();
        }
      }, delay);
    };
    ws.onclose = scheduleReconnect;
    ws.onerror = scheduleReconnect;
  }

  #buildHostHelloPayload() {
    const loc = globalThis.location;
    return {
      kind: 'hello',
      role: 'host',
      name: this.#device?.name ?? 'Manifold Device',
      ...(loc?.origin ? { appOrigin: loc.origin } : {}),
      ...(loc?.pathname ? { appPath: loc.pathname } : {}),
      controls: this.#serializeBridgeControls(),
      presets: this.#serializeBridgePresets(),
      values: { ...this.values },
      morphEditorMeta: this.#morphEditorMeta,
      morphBankSlots: [...this.#morphBankSlots],
      modRoutes: [...this.#modRoutesSnapshot],
      modSources: this.#modSources.map((s) => ({
        key: s.key,
        label: s.label,
        bipolar: Boolean(s.bipolar),
      })),
      appState: this.#remoteAppState,
    };
  }

  #connectNetworkWs(wsUrl) {
    if (!wsUrl || typeof globalThis.WebSocket !== 'function' || this.#closed) return;
    this.#networkBridgeActive = true;
    if (
      this.#networkWs &&
      this.#networkWsUrl === wsUrl &&
      (this.#networkWs.readyState === 0 || this.#networkWs.readyState === 1)
    ) {
      if (this.#networkWs.readyState === 1 && this.#byName.size > 0) {
        this.#sendRemoteWs(this.#buildHostHelloPayload());
      }
      return;
    }

    this.#disconnectNetworkWs();
    let ws;
    try {
      ws = new globalThis.WebSocket(wsUrl);
    } catch {
      return;
    }
    this.#networkWs = ws;
    this.#networkWsUrl = wsUrl;

    this.#networkControlUnsub = this.onControl((change) => {
      if (
        this.#suppressNetworkOut ||
        this.#batchingNetworkOut ||
        this.#networkWs !== ws ||
        ws.readyState !== 1
      )
        return;
      this.#sendRemoteWs({
        kind: 'parameter',
        path: change.path,
        name: change.name,
        value: change.value,
      });
    });

    ws.onopen = () => {
      if (this.#networkWs !== ws || this.#closed) return;
      this.#networkReconnectMs = 500;
      this.#sendRemoteWs(this.#buildHostHelloPayload());
      this.#startNetworkMeterPump();
    };

    ws.onmessage = (ev) => {
      if (this.#networkWs !== ws || this.#closed) return;
      let msg;
      try {
        msg = JSON.parse(typeof ev.data === 'string' ? ev.data : String(ev.data ?? ''));
      } catch {
        return;
      }
      if (!msg || typeof msg !== 'object') return;
      if (msg.kind === 'parameter') {
        const target = typeof msg.path === 'string' ? msg.path : msg.name;
        this.#applyInboundNetworkControl(target, msg.value, msg.normalized);
      } else if (msg.kind === 'parameters') {
        this.#applyInboundNetworkControlBatch(msg.values);
      } else if (msg.kind === 'xy') {
        if (typeof msg.xPath === 'string') {
          this.#applyInboundNetworkControl(msg.xPath, msg.x, msg.nx);
        }
        if (typeof msg.yPath === 'string' && msg.yPath !== msg.xPath) {
          this.#applyInboundNetworkControl(msg.yPath, msg.y, msg.ny);
        }
      } else if (msg.kind === 'midi-event' && msg.event && this.ready) {
        this.sendMidi(msg.input, msg.event).catch(() => {});
      } else if (msg.kind === 'note-on' && this.ready) {
        this.sendMidi(msg.input, {
          type: 'noteOn',
          note: msg.note,
          velocity: msg.velocity ?? 100,
          channel: msg.channel ?? 0,
        }).catch(() => {});
      } else if (msg.kind === 'note-off' && this.ready) {
        this.sendMidi(msg.input, {
          type: 'noteOff',
          note: msg.note,
          channel: msg.channel ?? 0,
        }).catch(() => {});
      } else if (msg.kind === 'panic' && this.ready) {
        this.sendMidi(msg.input, { type: 'allNotesOff' }).catch(() => {});
      } else if (msg.kind === 'preset-apply' && this.ready) {
        const target =
          typeof msg.name === 'string' && msg.name.trim()
            ? msg.name.trim()
            : Number.isInteger(msg.index)
              ? (this.#presets[msg.index]?.name ?? null)
              : null;
        if (target) {
          this.loadPreset(target).catch(() => {});
        }
      } else if (msg.kind === 'morph-move-site' && this.ready) {
        this.moveMorphSite(msg.idOrIndex, msg.x, msg.y).catch(() => {});
      } else if (msg.kind === 'morph-locks' && this.ready) {
        this.setMorphLocks(msg.options ?? {}).catch(() => {});
      } else if (msg.kind === 'morph-quality-tier' && this.ready) {
        this.setMorphQualityTier(msg.tier).catch(() => {});
      } else if (msg.kind === 'morph-smoothing' && this.ready) {
        this.setMorphSmoothing(msg.ms, msg.prewarm).catch(() => {});
      } else if (msg.kind === 'morph-clear' && this.ready) {
        this.clearMorphBank().catch(() => {});
      } else if (msg.kind === 'morph-bank-install' && msg.spec && this.ready) {
        this.setMorphBank(msg.spec).catch(() => {});
      } else if (msg.kind === 'mod-route-set' && msg.route && this.ready) {
        this.#enqueueMod(() =>
          this.#applyModRoute(msg.route, { commit: true, suppressNetwork: true }),
        ).catch(() => {});
      } else if (msg.kind === 'mod-route-remove' && this.ready) {
        const routeId =
          typeof msg.id === 'string' && msg.id
            ? msg.id
            : Number.isInteger(msg.slot) &&
                msg.slot >= 0 &&
                msg.slot < this.#modSlotOwners.length &&
                this.#modSlotOwners[msg.slot] !== MORPH_BANK_SLOT_OWNER
              ? this.#modSlotOwners[msg.slot]
              : null;
        if (routeId) {
          this.#enqueueMod(() =>
            this.#removeModRouteImpl(routeId, { suppressNetwork: true }),
          ).catch(() => {});
        }
      } else if (msg.kind === 'mod-routes-clear' && this.ready) {
        this.#suppressNetworkOut = true;
        try {
          this.clearModRoutes().catch(() => {});
        } finally {
          this.#suppressNetworkOut = false;
        }
      } else if (msg.kind === 'app-message') {
        this.#notifyRemoteMessage(msg.payload, msg);
      } else if (msg.kind === 'app-state') {
        this.#remoteAppState = msg.state ?? null;
        this.#notifyRemoteAppState();
      } else if (msg.kind === 'quality.setMode' && msg.mode !== undefined && this.ready) {
        this.setQualityMode(msg.mode).catch(() => {});
      }
    };

    const handleDisconnect = () => {
      if (this.#networkWs !== ws) return;
      this.#disconnectNetworkWs();
      if (this.#closed || !this.#networkBridgeActive) return;
      const delay = this.#networkReconnectMs;
      this.#networkReconnectMs = Math.min(Math.round(delay * 1.5), 4000);
      this.#networkReconnectTimer = setTimeout(() => {
        this.#networkReconnectTimer = null;
        if (!this.#closed && this.#networkBridgeActive) {
          this.#connectNetworkWs(wsUrl);
        }
      }, delay);
    };
    ws.onclose = handleDisconnect;
    ws.onerror = handleDisconnect;
  }

  /** Query the opt-in `manifold preview` local OSC/OSCQuery/Remote Touch bridge status. Fails gracefully offline/on static hosts. */
  async getNetworkStatus(options = {}) {
    const base = normalizeBridgeBase(options?.bridgeUrl ?? this.#networkBridgeUrl);
    if (typeof globalThis.fetch !== 'function') {
      return unavailableNetworkStatus(this.#byName.size);
    }
    try {
      const response = await globalThis.fetch(`${base}/__manifold/network/status`, {
        method: 'GET',
        headers: { Accept: 'application/json' },
      });
      if (!response?.ok) {
        return unavailableNetworkStatus(this.#byName.size);
      }
      const status = await response.json();
      if (!status || typeof status !== 'object') {
        return unavailableNetworkStatus(this.#byName.size);
      }
      return status;
    } catch {
      return unavailableNetworkStatus(this.#byName.size);
    }
  }

  /** Configure the opt-in `manifold preview` local OSC/OSCQuery/Remote Touch bridge and connect/disconnect live WebSocket control sync. */
  async configureNetwork(config = {}) {
    const input = config && typeof config === 'object' && !Array.isArray(config) ? config : {};
    if (typeof input.bridgeUrl === 'string') {
      this.#networkBridgeUrl = normalizeBridgeBase(input.bridgeUrl);
    }
    const base = normalizeBridgeBase(input.bridgeUrl ?? this.#networkBridgeUrl);
    if (typeof globalThis.fetch !== 'function') {
      this.#disconnectNetworkWs();
      return unavailableNetworkStatus(this.#byName.size);
    }

    const { bridgeUrl: _bridgeUrl, ...rest } = input;
    const payload = {
      ...rest,
      ...(rest.controls === undefined && this.#byName.size > 0
        ? { controls: this.#serializeBridgeControls() }
        : {}),
      ...(rest.presets === undefined && this.#presets.length > 0
        ? { presets: this.#serializeBridgePresets() }
        : {}),
      ...(rest.name === undefined && this.#device?.name ? { name: this.#device.name } : {}),
    };

    let status;
    try {
      const response = await globalThis.fetch(`${base}/__manifold/network/configure`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Accept: 'application/json' },
        body: JSON.stringify(payload),
      });
      if (!response?.ok) {
        this.#disconnectNetworkWs();
        return unavailableNetworkStatus(this.#byName.size);
      }
      status = await response.json();
      if (!status || typeof status !== 'object') {
        this.#disconnectNetworkWs();
        return unavailableNetworkStatus(this.#byName.size);
      }
    } catch {
      this.#disconnectNetworkWs();
      return unavailableNetworkStatus(this.#byName.size);
    }

    if (status.active && !this.#closed) {
      const wsUrl = resolveBridgeWsUrl(base);
      if (wsUrl) this.#connectNetworkWs(wsUrl);
    } else {
      this.#disconnectNetworkWs({ clearIntent: true });
    }
    return status;
  }

  #morphCompileContext() {
    return {
      maxModRoutes: this.#maxModRoutes,
      slotOwners: this.#modSlotOwners,
      resolveControl: (selector, { required = false } = {}) => {
        if (required) {
          const entry = this.#entry(selector);
          return {
            ...entry,
            value: this.#values.get(entry.name) ?? entry.endpoint.default,
          };
        }
        if (typeof selector === 'string') {
          const entry = selector.startsWith('/')
            ? (this.#byPath.get(selector) ?? this.#byName.get(selector.replace(/^\//, '')) ?? null)
            : (this.#byName.get(selector) ?? this.#byPath.get(`/${selector}`) ?? null);
          return entry
            ? { ...entry, value: this.#values.get(entry.name) ?? entry.endpoint.default }
            : null;
        }
        try {
          const entry = this.#entry(selector);
          return {
            ...entry,
            value: this.#values.get(entry.name) ?? entry.endpoint.default,
          };
        } catch {
          return null;
        }
      },
      normalizeControlValue: (entry, rawValue) => this.#edit(entry.name, rawValue).value,
      resolveModSource: (src) => this.#resolveModSource(src),
      resolveModDestination: (dst) => this.#resolveModDestination(dst),
    };
  }

  /**
   * Purely compile a high-level `MorphBank` spec against this host's control catalog,
   * polyphonic voice fanout, and live modulation slot owners without mutating state.
   */
  compileMorphBank(spec) {
    this.#requireReady();
    return compileMorphBank(spec, this.#morphCompileContext());
  }

  /** Concrete modulation route slots currently reserved by the active RT `MorphBank`. */
  get morphBankSlots() {
    return Object.freeze([...this.#morphBankSlots].sort((a, b) => a - b));
  }

  /** Opaque off-audio editor metadata stored alongside the active `MorphBank`, if any. */
  getMorphEditorMeta() {
    return this.#morphEditorMeta;
  }

  #notifyMorphState() {
    if (this.#morphStateListeners.size === 0) return;
    const payload = Object.freeze({
      morphEditorMeta: this.#morphEditorMeta,
      morphBankSlots: Object.freeze([...this.#morphBankSlots].sort((a, b) => a - b)),
    });
    for (const listener of [...this.#morphStateListeners]) {
      try {
        listener(payload);
      } catch {}
    }
  }

  /** Subscribe to MorphBank metadata / slot changes (local installs/clears and inbound Remote Touch `snapshot` / `morph-state`). */
  onMorphState(listener) {
    if (typeof listener !== 'function')
      throw new TypeError('onMorphState expects a listener function');
    this.#morphStateListeners.add(listener);
    return () => this.#morphStateListeners.delete(listener);
  }

  #notifyRemoteAppState() {
    if (this.#remoteAppStateListeners.size === 0) return;
    const state = this.#remoteAppState;
    for (const listener of [...this.#remoteAppStateListeners]) {
      try {
        listener(state);
      } catch {}
    }
  }

  #notifyRemoteMessage(payload, envelope) {
    if (this.#remoteMessageListeners.size === 0) return;
    for (const listener of [...this.#remoteMessageListeners]) {
      try {
        listener(payload, envelope);
      } catch {}
    }
  }

  /** Send an opaque JSON-serializable app-sync message over the Remote Touch WebSocket (Host <-> Remotes). */
  sendRemoteMessage(payload) {
    return this.#sendRemoteWs({ kind: 'app-message', payload });
  }

  /** Subscribe to inbound opaque `app-message` payloads relayed over the Remote Touch WebSocket. */
  onRemoteMessage(listener) {
    if (typeof listener !== 'function')
      throw new TypeError('onRemoteMessage expects a listener function');
    this.#remoteMessageListeners.add(listener);
    return () => this.#remoteMessageListeners.delete(listener);
  }

  /** Publish the plugin's opaque cached app state (e.g. orbit/field/UI snapshot) to connected and newly joining Remote clients. */
  setRemoteAppState(state) {
    this.#remoteAppState = state ?? null;
    if (!this.#remoteClientMode) {
      this.#sendRemoteWs({ kind: 'app-state', state: this.#remoteAppState });
    }
    return this.#remoteAppState;
  }

  /** Read the latest cached opaque Remote app state (local on Host, synced via `snapshot`/`app-state` on Remote). */
  getRemoteAppState() {
    return this.#remoteAppState;
  }

  /** Subscribe to cached opaque `app-state` updates (fires on `snapshot` and live `app-state` pushes). */
  onRemoteAppState(listener) {
    if (typeof listener !== 'function')
      throw new TypeError('onRemoteAppState expects a listener function');
    this.#remoteAppStateListeners.add(listener);
    return () => this.#remoteAppStateListeners.delete(listener);
  }

  /** Read the latest Host RMS, peak, nodeMeters, and CPU telemetry cached in Remote Client mode. */
  getRemoteMeters() {
    return this.#remoteMeters;
  }

  /** Subscribe to live Host RMS, peak, nodeMeters, and CPU telemetry pushed over the Remote WebSocket. */
  onRemoteMeters(listener) {
    if (typeof listener !== 'function')
      throw new TypeError('onRemoteMeters expects a listener function');
    this.#remoteMeterListeners.add(listener);
    return () => this.#remoteMeterListeners.delete(listener);
  }

  /**
   * Compile and install a low-level RT `MorphBank` directly in Rust/Wasm (`NodeId(0)`,
   * `NODE_RESOURCE.MORPH_BANK`). Once installed and bound to `axes` (e.g. `{ x: 'morphX', y: 'morphY' }`),
   * moving those two controls (from UI or DAW automation) drives all morphed parameters +
   * modulation route depths natively on the audio thread with silent pre-warm and lock skipping.
   *
   * Shares the single modulation slot allocator with permanent and live `setModRoute()` routes:
   * preflights the combined slot budget before sending any commands, preserves non-bank routes,
   * swaps atomically on success, and rejects overflow cleanly without altering the running sound.
   */
  setMorphBank(spec) {
    this.#requireReady();
    return this.#enqueueMod(async () => {
      if (this.#remoteClientMode) {
        this.#sendRemoteWs({ kind: 'morph-bank-install', spec });
        this.#morphSiteIds = Array.isArray(spec?.sites)
          ? spec.sites.map((s, i) => String(s?.id ?? i))
          : [];
        if (spec?.editorMeta !== undefined) this.#morphEditorMeta = spec.editorMeta ?? null;
        this.#notifyMorphState();
        return true;
      }
      const compiled = compileMorphBank(spec, this.#morphCompileContext());
      const ok = await this.#host.uploadNodeResource(0, {
        slot: 0,
        kind: NODE_RESOURCE.MORPH_BANK,
        meta: compiled.meta,
        data: compiled.data,
      });
      if (!ok) return false;

      // Rust `replace_morph_bank` atomically retires every old bank route slot not carried over.
      for (const oldSlot of compiled.retiredSlots) {
        if (this.#modSlotOwners[oldSlot] === MORPH_BANK_SLOT_OWNER) {
          this.#modSlotOwners[oldSlot] = null;
        }
      }
      for (const slot of compiled.allocatedSlots) {
        this.#modSlotOwners[slot] = MORPH_BANK_SLOT_OWNER;
      }
      this.#morphBankSlots = new Set(compiled.allocatedSlots);
      this.#morphSiteIds = compiled.siteIds;
      this.#morphEditorMeta = compiled.editorMeta;
      this.#sendRemoteWs({
        kind: 'morph-state',
        morphEditorMeta: this.#morphEditorMeta,
        morphBankSlots: [...this.#morphBankSlots],
      });
      this.#notifyMorphState();
      return true;
    });
  }

  /** Move an existing Voronoi morph site `(x, y)` in place on the audio thread (zero alloc). */
  moveMorphSite(idOrIndex, x, y) {
    this.#requireReady();
    return this.#enqueueMod(async () => {
      if (this.#remoteClientMode) {
        return this.#sendRemoteWs({
          kind: 'morph-move-site',
          idOrIndex,
          x: Number(x),
          y: Number(y),
        });
      }
      const index = resolveMorphSiteIndex(
        idOrIndex,
        this.#morphSiteIds.length > 0 ? this.#morphSiteIds : this.#morphEditorMeta,
      );
      if (index < 0) return false;
      return this.#host.sendNodeCommand(0, GRAPH_CMD.MORPH_MOVE_SITE, [
        index,
        Number(x),
        Number(y),
      ]);
    });
  }

  /**
   * Update per-parameter morph lock/protect flags live on the audio thread.
   * Pass `{ clear: true }` to clear all locks, or `{ entries: [{ control, locked, protected }] }`.
   * Serialized on the modulation/morph command queue so overlapping lock replacements,
   * incremental lock edits, and bank swaps always land in strict FIFO call order.
   */
  setMorphLocks(options = {}) {
    this.#requireReady();
    if (this.#remoteClientMode) {
      return this.#enqueueMod(async () => this.#sendRemoteWs({ kind: 'morph-locks', options }));
    }
    const shouldClear = Boolean(options.clear);
    const clearLocked = options.clearLocked === false ? 0 : 1;
    const clearProtected = options.clearProtected === false ? 0 : 1;
    const entries = Array.isArray(options.entries) ? options.entries : [];
    const flat = [];
    for (const item of entries) {
      let nodeId;
      let paramId;
      if (Number.isInteger(item?.nodeId) && Number.isInteger(item?.paramId)) {
        nodeId = item.nodeId;
        paramId = item.paramId;
      } else if (item?.control !== undefined) {
        const entry = this.#entry(item.control);
        nodeId = entry.endpoint.nodeId;
        paramId = entry.endpoint.id;
      } else {
        continue;
      }
      const flags = (item.locked ? 1 : 0) | (item.protected ? 2 : 0);
      flat.push(nodeId, paramId, flags);
    }
    return this.#enqueueMod(async () => {
      let ok = true;
      if (shouldClear) {
        ok =
          (await this.#host.sendNodeCommand(0, GRAPH_CMD.MORPH_CLEAR_LOCKS, [
            clearLocked,
            clearProtected,
          ])) && ok;
      }
      // Batch up to 20 entries (60 floats <= MAX_NODE_CMD_ARGS = 64) per command.
      for (let i = 0; i < flat.length; i += 60) {
        const chunk = flat.slice(i, i + 60);
        ok = (await this.#host.sendNodeCommand(0, GRAPH_CMD.MORPH_SET_LOCK, chunk)) && ok;
      }
      return ok;
    });
  }

  /** Override Voronoi quality pruning tier (`'auto' | null` = follow engine, `'studio' | 'live' | 'eco'`). */
  setMorphQualityTier(tier) {
    this.#requireReady();
    if (this.#remoteClientMode) {
      return this.#enqueueMod(async () => this.#sendRemoteWs({ kind: 'morph-quality-tier', tier }));
    }
    let code = -1;
    if (tier === 'studio' || tier === 0) code = 0;
    else if (tier === 'live' || tier === 1) code = 1;
    else if (tier === 'eco' || tier === 2) code = 2;
    return this.#enqueueMod(() =>
      this.#host.sendNodeCommand(0, GRAPH_CMD.MORPH_SET_QUALITY_TIER, [code]),
    );
  }

  /** Update RT morph smoothing time constant (ms) and optional silent pre-warm toggle. */
  setMorphSmoothing(ms, prewarm) {
    this.#requireReady();
    if (this.#remoteClientMode) {
      return this.#enqueueMod(async () =>
        this.#sendRemoteWs({ kind: 'morph-smoothing', ms, prewarm }),
      );
    }
    const args = prewarm === undefined ? [Number(ms)] : [Number(ms), prewarm ? 1 : 0];
    return this.#enqueueMod(() =>
      this.#host.sendNodeCommand(0, GRAPH_CMD.MORPH_SET_SMOOTHING, args),
    );
  }

  /** Clear the active RT morph bank, axis binding, and bank-owned modulation route slots. */
  clearMorphBank() {
    this.#requireReady();
    return this.#enqueueMod(async () => {
      if (this.#remoteClientMode) {
        this.#morphBankSlots.clear();
        this.#morphSiteIds = [];
        this.#morphEditorMeta = null;
        this.#notifyMorphState();
        return this.#sendRemoteWs({ kind: 'morph-clear' });
      }
      const ok = await this.#host.sendNodeCommand(0, GRAPH_CMD.MORPH_CLEAR, []);
      if (ok) {
        // Rust `MORPH_CLEAR` atomically retires every bank-owned modulation route slot.
        for (const slot of this.#morphBankSlots) {
          if (this.#modSlotOwners[slot] === MORPH_BANK_SLOT_OWNER) {
            this.#modSlotOwners[slot] = null;
          }
        }
        this.#morphBankSlots.clear();
        this.#morphSiteIds = [];
        this.#morphEditorMeta = null;
        this.#sendRemoteWs({
          kind: 'morph-state',
          morphEditorMeta: null,
          morphBankSlots: [],
        });
        this.#notifyMorphState();
      }
      return ok;
    });
  }

  /** Read solved RT Voronoi/morph weights, active/pruned bitmasks, smoothed `(x, y)` cursor, and opaque `editorMeta`. */
  async readMorphWeights() {
    this.#requireReady();
    const meters = await this.#host.readNodeMeters(0, 22);
    const decoded = decodeMorphMeters(meters, this.#morphSiteIds);
    return {
      ...decoded,
      editorMeta: this.#morphEditorMeta,
    };
  }

  /** Called with { name, path, control, value, values } after each accepted change. */
  onControl(listener) {
    if (typeof listener !== 'function')
      throw new TypeError('onControl expects a listener function');
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }

  /** Alias for `close()`. */
  dispose() {
    return this.close();
  }

  async close() {
    this.#closed = true;
    this.#disconnectNetworkWs({ clearIntent: true });
    this.#listeners.clear();
    this.#modListeners.clear();
    this.#morphStateListeners.clear();
    this.#remoteAppStateListeners.clear();
    this.#remoteMessageListeners.clear();
    if (this.#remoteSnapshotResolvers.length > 0) {
      for (const fn of this.#remoteSnapshotResolvers.splice(0)) fn();
    }
    try {
      await this.#host.close();
    } finally {
      this.#routing?.close();
    }
  }
}
