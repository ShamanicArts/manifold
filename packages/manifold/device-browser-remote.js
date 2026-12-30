import { QUALITY_MODES } from './prepared-runtime.js';
import { parameterValue } from './graph-workspace.js';
import { configuredWorkspaceType } from './workspace-types.js';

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

export {
  normalizeBridgeBase,
  unavailableNetworkStatus,
  normalizeEffectiveTier,
  normalizeRemoteCpuPayload,
  createRemoteGraphHostAdapter,
  resolveBridgeWsUrl,
  flattenViewParameters,
  controlTable,
};
