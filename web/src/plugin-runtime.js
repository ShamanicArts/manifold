// Project the native host's accepted, normalized controls onto the same named
// endpoints the browser view reads. Slot numbers are host identities, not paths.

const RESOURCE_CHUNK_BYTES = 2048;
const MAX_MOD_ROUTES = 256;
const MAX_MOD_SOURCES = 128;
const MAX_NODE_CMD_ARGS = 64;
const QUALITY_MODE_NAMES = Object.freeze(['auto', 'studio', 'live', 'eco']);

function normalizeQualityMode(mode) {
  if (typeof mode === 'number') {
    if (Number.isInteger(mode) && mode >= 0 && mode < QUALITY_MODE_NAMES.length) {
      return QUALITY_MODE_NAMES[mode];
    }
    throw new RangeError('Invalid quality mode: ' + mode);
  }
  if (typeof mode === 'string') {
    const normalized = mode.trim().toLowerCase();
    if (QUALITY_MODE_NAMES.includes(normalized)) return normalized;
  }
  throw new RangeError('Invalid quality mode: ' + mode);
}

function bytesToBase64(bytes) {
  let binary = '';
  for (let i = 0; i < bytes.length; i++) {
    binary += String.fromCharCode(bytes[i]);
  }
  return btoa(binary);
}

function normalizeNodeIds(command, operation, allowGraphNode = false) {
  const raw = command.nodeIds ?? (command.nodeId != null ? [command.nodeId] : null);
  if (!Array.isArray(raw) || raw.length === 0) {
    throw new TypeError(`${operation} requires a non-empty nodeIds array`);
  }
  const out = [];
  for (const id of raw) {
    if (!Number.isInteger(id) || (allowGraphNode ? id < 0 : id <= 0)) {
      throw new RangeError(`${operation} invalid nodeId: ${id}`);
    }
    out.push(id);
  }
  return out;
}

function normalizeFiniteFloats(input, label) {
  if (input == null) return [];
  if (!Array.isArray(input) && !ArrayBuffer.isView(input)) {
    throw new TypeError(`${label} must be an array or TypedArray`);
  }
  const out = new Array(input.length);
  for (let i = 0; i < input.length; i++) {
    const v = Number(input[i]);
    if (!Number.isFinite(v)) {
      throw new RangeError(`${label}[${i}] must be finite`);
    }
    out[i] = v;
  }
  return out;
}

function normalizeNetworkConfig(raw) {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) {
    throw new TypeError('network.configure requires a config object');
  }
  const out = { ...raw };
  if ('remoteUiEnabled' in out && out.remoteUiEnabled !== undefined) {
    if (typeof out.remoteUiEnabled !== 'boolean') {
      throw new TypeError('network.configure remoteUiEnabled must be a boolean');
    }
  }
  if ('remoteUiPort' in out && out.remoteUiPort !== undefined && out.remoteUiPort !== null) {
    const port = Number(out.remoteUiPort);
    if (!Number.isInteger(port) || port < 0 || port > 65535) {
      throw new RangeError('network.configure invalid remoteUiPort: ' + out.remoteUiPort);
    }
    out.remoteUiPort = port;
  }
  if ('remoteBindAddr' in out && out.remoteBindAddr !== undefined && out.remoteBindAddr !== null) {
    if (typeof out.remoteBindAddr !== 'string') {
      throw new TypeError('network.configure remoteBindAddr must be a string');
    }
    out.remoteBindAddr = out.remoteBindAddr.trim();
  }
  if ('mcpEnabled' in out && out.mcpEnabled !== undefined) {
    if (typeof out.mcpEnabled !== 'boolean') {
      throw new TypeError('network.configure mcpEnabled must be a boolean');
    }
  }
  if ('mcpPort' in out && out.mcpPort !== undefined && out.mcpPort !== null) {
    const port = Number(out.mcpPort);
    if (!Number.isInteger(port) || port < 0 || port > 65535) {
      throw new RangeError('network.configure invalid mcpPort: ' + out.mcpPort);
    }
    out.mcpPort = port;
  }
  if ('mcpBindAddr' in out && out.mcpBindAddr !== undefined && out.mcpBindAddr !== null) {
    if (typeof out.mcpBindAddr !== 'string') {
      throw new TypeError('network.configure mcpBindAddr must be a string');
    }
    out.mcpBindAddr = out.mcpBindAddr.trim();
  }
  return out;
}

function normalizeNetworkStatus(raw) {
  if (raw == null || typeof raw !== 'object' || Array.isArray(raw)) return raw ?? null;
  const out = { ...raw };
  if (out.remoteUiEnabled === undefined && raw.remote_ui_enabled !== undefined) {
    out.remoteUiEnabled = Boolean(raw.remote_ui_enabled);
  }
  if (out.remoteUiPort === undefined && raw.remote_ui_port !== undefined) {
    out.remoteUiPort = raw.remote_ui_port;
  }
  if (out.remoteBindAddr === undefined && raw.remote_bind_addr !== undefined) {
    out.remoteBindAddr = raw.remote_bind_addr;
  }
  if (out.remoteUiUrl === undefined && raw.remote_ui_url !== undefined) {
    out.remoteUiUrl = raw.remote_ui_url;
  }
  if (out.remoteWsUrl === undefined && raw.remote_ws_url !== undefined) {
    out.remoteWsUrl = raw.remote_ws_url;
  }
  if (out.remoteClients === undefined && raw.remote_clients !== undefined) {
    out.remoteClients = raw.remote_clients;
  }
  if (out.reachableUrls === undefined && raw.reachable_urls !== undefined) {
    out.reachableUrls = raw.reachable_urls;
  }
  if (out.hasFullUi === undefined && raw.has_full_ui !== undefined) {
    out.hasFullUi = Boolean(raw.has_full_ui);
  }
  if (out.mcpEnabled === undefined && raw.mcp_enabled !== undefined) {
    out.mcpEnabled = Boolean(raw.mcp_enabled);
  }
  if (out.mcpUrl === undefined && raw.mcp_url !== undefined) {
    out.mcpUrl = raw.mcp_url;
  }
  if (out.mcpToken === undefined && raw.mcp_token !== undefined) {
    out.mcpToken = raw.mcp_token;
  }
  if (out.mcpInstanceId === undefined && raw.mcp_instance_id !== undefined) {
    out.mcpInstanceId = raw.mcp_instance_id;
  }
  return out;
}

export function pluginRuntime(device, send) {
  const listeners = new Set();
  const controlListeners = new Set();
  const openGestures = new Set();
  const endpoints = device.endpoints ?? [];
  const view =
    device.presentation?.view ??
    endpoints.map(({ path }) => ({ id: path, type: 'parameter', label: path, path }));
  const key = (node, id) => node + ':' + id;
  let state;
  let byPath = new Map();
  let byKey = new Map();
  const lastPhysicalByPath = new Map();
  let latestAnalysis = null;
  let latestModulation = device.modulation ?? { sources: [], routes: [] };
  let latestModTelemetry = null;
  let latestMorph = device.morph ?? null;
  let latestMorphEditorMeta = device.morphEditorMeta ?? null;
  let latestMorphBankSlots = Array.isArray(device.morphBankSlots) ? [...device.morphBankSlots] : [];
  let latestEditorState =
    device.editorState &&
    typeof device.editorState === 'object' &&
    !Array.isArray(device.editorState)
      ? { ...device.editorState }
      : {};
  let supportsResourceAck = Boolean(device.resourceAck);
  let supportsHostContextMenu = Boolean(device.hostContextMenu);
  let nextResourceRequestId = 1;
  const pendingResourceUploads = new Map();
  let latestNodeMeters = {};
  let latestInstances = Array.isArray(device.instances) ? device.instances : [];
  let latestPresets = device.presets ?? [];
  let latestNetwork = normalizeNetworkStatus(device.network ?? null);
  let latestQuality = device.quality ?? null;
  const pendingNetworkResolvers = [];
  const pendingQualityResolvers = [];

  function resolvePendingNetwork(status) {
    while (pendingNetworkResolvers.length > 0) {
      const entry = pendingNetworkResolvers.shift();
      clearTimeout(entry.timer);
      entry.resolve(status);
    }
  }

  function resolvePendingQuality(quality) {
    while (pendingQualityResolvers.length > 0) {
      const entry = pendingQualityResolvers.shift();
      clearTimeout(entry.timer);
      entry.resolve(quality);
    }
  }

  function waitForNetworkStatus() {
    return new Promise((resolve) => {
      const entry = {
        resolve,
        timer: setTimeout(() => {
          const idx = pendingNetworkResolvers.indexOf(entry);
          if (idx >= 0) pendingNetworkResolvers.splice(idx, 1);
          resolve(state?.network ?? latestNetwork);
        }, 1500),
      };
      entry.timer?.unref?.();
      pendingNetworkResolvers.push(entry);
    });
  }

  function waitForQualityStatus() {
    return new Promise((resolve) => {
      const entry = {
        resolve,
        timer: setTimeout(() => {
          const idx = pendingQualityResolvers.indexOf(entry);
          if (idx >= 0) pendingQualityResolvers.splice(idx, 1);
          resolve(state?.quality ?? latestQuality);
        }, 1500),
      };
      entry.timer?.unref?.();
      pendingQualityResolvers.push(entry);
    });
  }

  function beginGesture(path) {
    if (typeof path !== 'string' || !path) return false;
    const c = byPath.get(path);
    if (!c || openGestures.has(c.id)) return false;
    openGestures.add(c.id);
    send({ kind: 'gesture-begin', id: c.id });
    return true;
  }

  function endGesture(path) {
    if (typeof path !== 'string' || !path) return false;
    const c = byPath.get(path);
    if (!c || !openGestures.has(c.id)) return false;
    openGestures.delete(c.id);
    send({ kind: 'gesture-end', id: c.id });
    return true;
  }

  function isGestureActive(path) {
    if (typeof path !== 'string' || !path) return false;
    const c = byPath.get(path);
    return Boolean(c && openGestures.has(c.id));
  }

  function hasActiveGestures() {
    return openGestures.size > 0;
  }

  function flushOpenGestures() {
    if (openGestures.size === 0) return;
    for (const id of openGestures) {
      send({ kind: 'gesture-end', id });
    }
    openGestures.clear();
  }

  const onUnload = () => flushOpenGestures();
  const unloadTarget = typeof globalThis.addEventListener === 'function' ? globalThis : null;
  unloadTarget?.addEventListener('beforeunload', onUnload);

  function extractMorphBankSlotsFromPayload(meta, data) {
    if (!Array.isArray(meta) || meta.length < 14) return null;
    const rawMode = Math.round(meta[0]);
    const siteCount = Math.round(meta[1]);
    const expectedSites = rawMode === 0 ? 2 : rawMode === 1 ? 4 : rawMode === 2 ? siteCount : 0;
    if (expectedSites <= 0 || expectedSites > 16 || siteCount !== expectedSites) return null;
    const paramCount = Math.round(meta[2]);
    const modRouteCount = Math.round(meta[3]);
    if (paramCount < 0 || paramCount > 4096 || modRouteCount < 0 || modRouteCount > 256) {
      return null;
    }
    const coordsFloats = siteCount * 2;
    const paramStride = 6 + siteCount;
    const routeStride = 13 + siteCount;
    const routeBase = coordsFloats + paramCount * paramStride;
    const requiredData = routeBase + modRouteCount * routeStride;
    if (!data || data.length < requiredData) return null;
    const slots = [];
    const seen = new Set();
    for (let r = 0; r < modRouteCount; r++) {
      const slot = Math.round(data[routeBase + r * routeStride]);
      if (Number.isInteger(slot) && slot >= 0 && slot < 256 && !seen.has(slot)) {
        seen.add(slot);
        slots.push(slot);
      }
    }
    slots.sort((a, b) => a - b);
    return slots;
  }

  function decorateMorph(morph, editorMeta) {
    if (morph && typeof morph === 'object') {
      if (editorMeta !== null && editorMeta !== undefined) {
        return { ...morph, editorMeta };
      }
      if (Object.hasOwn(morph, 'editorMeta')) {
        const { editorMeta: _dropped, ...rest } = morph;
        return rest;
      }
    }
    return morph;
  }

  function publishMorphMetaState(nextMeta, nextSlots) {
    latestMorphEditorMeta = nextMeta ?? null;
    if (Array.isArray(nextSlots)) {
      latestMorphBankSlots = [...nextSlots];
    }
    if (state) {
      state = {
        ...state,
        morph: decorateMorph(latestMorph, latestMorphEditorMeta),
        morphEditorMeta: latestMorphEditorMeta,
        morphBankSlots: latestMorphBankSlots,
      };
      for (const listener of listeners) listener(state);
    }
  }

  function receive(document) {
    if (typeof document.hostContextMenu === 'boolean') {
      supportsHostContextMenu = document.hostContextMenu;
    }
    const controls = new Map(
      (document.controls ?? []).map((c) => [key(c.nodeId, c.parameterId), c]),
    );
    const values = new Map((device.initialParameters ?? []).map((p) => [key(p.nodeId, p.id), p]));
    byPath = new Map();
    byKey = new Map();
    const changedEvents = [];
    for (const ep of endpoints) {
      const k = key(ep.nodeId, ep.id);
      const c = controls.get(k);
      if (!c) continue;
      byPath.set(ep.path, c);
      byKey.set(k, { path: ep.path, control: c });
      const physical = c.min + c.normalized * (c.max - c.min);
      const resolved = c.discrete ? Math.round(physical) : physical;
      if (lastPhysicalByPath.get(ep.path) !== resolved) {
        lastPhysicalByPath.set(ep.path, resolved);
        changedEvents.push({
          name: ep.name ?? ep.path,
          path: ep.path,
          value: resolved,
          normalized: c.normalized,
        });
      }
      values.set(k, {
        nodeId: ep.nodeId,
        id: ep.id,
        value: resolved,
      });
    }
    if (document.analysis !== undefined) latestAnalysis = document.analysis;
    if (document.modulation !== undefined) latestModulation = document.modulation;
    if (document.modTelemetry !== undefined) latestModTelemetry = document.modTelemetry;
    if (document.morph !== undefined) latestMorph = document.morph;
    if (Object.hasOwn(document, 'morphEditorMeta')) {
      latestMorphEditorMeta = document.morphEditorMeta ?? null;
    }
    if (Array.isArray(document.morphBankSlots)) {
      latestMorphBankSlots = [...document.morphBankSlots];
    }
    if (document.resourceAck === true) supportsResourceAck = true;
    if (document.nodeMeters !== undefined) latestNodeMeters = document.nodeMeters ?? {};
    if (Array.isArray(document.instances)) latestInstances = document.instances;
    if (document.presets !== undefined) latestPresets = document.presets;
    if (document.network !== undefined) {
      latestNetwork = normalizeNetworkStatus(document.network);
      resolvePendingNetwork(latestNetwork);
    }
    if (document.quality !== undefined) {
      latestQuality = document.quality;
      resolvePendingQuality(latestQuality);
    }
    if (
      document.editorState &&
      typeof document.editorState === 'object' &&
      !Array.isArray(document.editorState)
    ) {
      latestEditorState = { ...document.editorState };
    }
    const decoratedMorph = decorateMorph(latestMorph, latestMorphEditorMeta);
    state = {
      view,
      presets: latestPresets,
      modulation: latestModulation,
      modTelemetry: latestModTelemetry,
      morph: decoratedMorph,
      morphEditorMeta: latestMorphEditorMeta,
      morphBankSlots: latestMorphBankSlots,
      nodeMeters: latestNodeMeters,
      analysis: latestAnalysis,
      network: latestNetwork,
      quality: latestQuality,
      editorState: latestEditorState,
      graph: {
        endpoints,
        signal: {
          nodes: document.nodes,
          connections: document.connections,
          initialParameters: [...values.values()],
        },
      },
    };
    for (const listener of listeners) listener(state);
    if (controlListeners.size > 0) {
      for (const change of changedEvents) {
        for (const listener of controlListeners) listener(change);
      }
    }
  }

  async function request(command) {
    if (command.operation === 'event.send') {
      const ev = command.event ?? {};
      if (ev.type === 'note-on') {
        send({ kind: 'midi-note', on: true, note: ev.note, velocity: ev.velocity ?? 100 });
        return;
      }
      if (ev.type === 'note-off') {
        send({ kind: 'midi-note', on: false, note: ev.note, velocity: 0 });
        return;
      }
      if (ev.type === 'panic') {
        send({ kind: 'midi-panic' });
        return;
      }
      throw new Error('Unsupported native editor event: ' + ev.type);
    }

    if (command.operation === 'modulation.setRoute') {
      const r = command.route ?? command;
      if (!Number.isInteger(r.slot) || r.slot < 0 || r.slot >= MAX_MOD_ROUTES) {
        throw new RangeError('Invalid modulation route slot: ' + r.slot);
      }
      if (!Number.isInteger(r.srcSlot) || r.srcSlot < 0 || r.srcSlot >= MAX_MOD_SOURCES) {
        throw new RangeError('Invalid modulation srcSlot: ' + r.srcSlot);
      }
      if (!Number.isInteger(r.dstNodeId) || r.dstNodeId <= 0) {
        throw new RangeError('Invalid modulation dstNodeId: ' + r.dstNodeId);
      }
      if (!Number.isInteger(r.dstParamId) || r.dstParamId < 0) {
        throw new RangeError('Invalid modulation dstParamId: ' + r.dstParamId);
      }
      const amount = Number(r.amount);
      if (!Number.isFinite(amount) || Math.abs(amount) > 4) {
        throw new RangeError('Invalid modulation amount: ' + r.amount);
      }
      const power = r.power != null ? Number(r.power) : 0;
      if (!Number.isFinite(power) || Math.abs(power) > 4) {
        throw new RangeError('Invalid modulation power: ' + r.power);
      }
      const min = r.min != null ? Number(r.min) : 0;
      const max = r.max != null ? Number(r.max) : 1;
      if (!Number.isFinite(min) || !Number.isFinite(max)) {
        throw new RangeError('Invalid modulation min/max');
      }
      const scale = r.scale === 'log' || r.scale === 1 ? 'log' : 'linear';
      const msg = {
        kind: 'mod-set-route',
        slot: r.slot,
        srcSlot: r.srcSlot,
        dstNodeId: r.dstNodeId,
        dstParamId: r.dstParamId,
        amount,
        active: r.active !== false,
        bypass: Boolean(r.bypass),
        bipolar: Boolean(r.bipolar),
        stereo: Boolean(r.stereo),
        power,
        scale,
        min,
        max,
      };
      if (r.auxSrcSlot != null) {
        if (
          !Number.isInteger(r.auxSrcSlot) ||
          r.auxSrcSlot < 0 ||
          r.auxSrcSlot >= MAX_MOD_SOURCES
        ) {
          throw new RangeError('Invalid modulation auxSrcSlot: ' + r.auxSrcSlot);
        }
        const auxAmount = r.auxAmount != null ? Number(r.auxAmount) : 1;
        if (!Number.isFinite(auxAmount) || Math.abs(auxAmount) > 4) {
          throw new RangeError('Invalid modulation auxAmount: ' + r.auxAmount);
        }
        msg.auxSrcSlot = r.auxSrcSlot;
        msg.auxAmount = auxAmount;
      }
      if (typeof r.id === 'string') msg.id = r.id;
      if (typeof r.srcKey === 'string') msg.srcKey = r.srcKey;
      if (typeof r.dstPath === 'string') msg.dstPath = r.dstPath;
      send(msg);
      return;
    }

    if (command.operation === 'modulation.removeRoute') {
      const slots = Array.isArray(command.slots) ? command.slots : [command.slot];
      for (const slot of slots) {
        if (!Number.isInteger(slot) || slot < 0 || slot >= MAX_MOD_ROUTES) {
          throw new RangeError('Invalid modulation route slot: ' + slot);
        }
      }
      for (const slot of slots) {
        send({ kind: 'mod-remove-route', slot });
      }
      return;
    }

    if (command.operation === 'modulation.clearRoutes') {
      send({ kind: 'mod-clear-routes' });
      return;
    }

    if (command.operation === 'preset.apply') {
      const hasIndex = Number.isInteger(command.index) && command.index >= 0;
      const hasName = typeof command.name === 'string' && command.name.length > 0;
      if (!hasIndex && !hasName) {
        throw new RangeError(
          'preset.apply requires a non-negative integer index or non-empty name',
        );
      }
      const msg = { kind: 'preset-apply' };
      if (hasIndex) msg.index = command.index;
      if (hasName) msg.name = command.name;
      send(msg);
      return;
    }

    if (command.operation === 'resource.upload') {
      const slot = command.slot ?? 0;
      if (!Number.isInteger(slot) || slot < 0) {
        throw new RangeError('Invalid resource slot: ' + slot);
      }
      const resourceKind = command.kind;
      if (!Number.isInteger(resourceKind) || resourceKind < 0) {
        throw new RangeError('Invalid resource kind: ' + resourceKind);
      }
      const allowGraphNode = slot === 0 && resourceKind === 13;
      const nodeIds = normalizeNodeIds(command, 'resource.upload', allowGraphNode);
      const meta = normalizeFiniteFloats(command.meta ?? [], 'resource.meta');
      const dataInput = command.data ?? [];
      if (!Array.isArray(dataInput) && !ArrayBuffer.isView(dataInput)) {
        throw new TypeError('resource.data must be an array or TypedArray');
      }
      if (dataInput.length > (16 * 1024 * 1024) / Float32Array.BYTES_PER_ELEMENT) {
        throw new RangeError('resource.data exceeds 16 MiB limit');
      }
      const f32 = new Float32Array(dataInput.length);
      for (let i = 0; i < dataInput.length; i++) {
        const v = Number(dataInput[i]);
        if (!Number.isFinite(v)) {
          throw new RangeError(`resource.data[${i}] must be finite`);
        }
        f32[i] = v;
      }
      let editorMetaBytes = null;
      if (command.editorMeta !== undefined && command.editorMeta !== null) {
        const encoded = new TextEncoder().encode(JSON.stringify(command.editorMeta));
        if (encoded.byteLength > 512 * 1024) {
          throw new RangeError('resource.editorMeta exceeds 512 KiB limit');
        }
        editorMetaBytes = encoded;
      }
      const bytes = new Uint8Array(f32.buffer, f32.byteOffset, f32.byteLength);
      const requestId = nextResourceRequestId++;
      let settled = false;
      let syncOutcome = null;
      let resolvePending;
      let rejectPending;
      const ackPromise = new Promise((resolve, reject) => {
        resolvePending = resolve;
        rejectPending = reject;
      });
      // Prevent spurious unhandledRejection if the host settles synchronously inside `send()`.
      ackPromise.catch(() => {});
      pendingResourceUploads.set(requestId, {
        resolve: (ok) => {
          settled = true;
          syncOutcome = { ok: true, value: ok };
          resolvePending(ok);
        },
        reject: (err) => {
          settled = true;
          syncOutcome = { ok: false, error: err };
          rejectPending(err);
        },
      });
      const startMsg = {
        kind: 'resource-start',
        requestId,
        nodeIds,
        slot,
        resourceKind,
        meta,
        size: bytes.byteLength,
      };
      if (editorMetaBytes) {
        startMsg.editorMetaSize = editorMetaBytes.byteLength;
      }
      send(startMsg);
      for (let offset = 0; offset < bytes.byteLength; offset += RESOURCE_CHUNK_BYTES) {
        const slice = bytes.subarray(
          offset,
          Math.min(offset + RESOURCE_CHUNK_BYTES, bytes.byteLength),
        );
        send({ kind: 'resource-chunk', data: bytesToBase64(slice) });
      }
      if (editorMetaBytes) {
        for (let offset = 0; offset < editorMetaBytes.byteLength; offset += RESOURCE_CHUNK_BYTES) {
          const slice = editorMetaBytes.subarray(
            offset,
            Math.min(offset + RESOURCE_CHUNK_BYTES, editorMetaBytes.byteLength),
          );
          send({ kind: 'resource-meta-chunk', data: bytesToBase64(slice) });
        }
      }
      send({ kind: 'resource-end' });
      const isMorphBankUpload = allowGraphNode && nodeIds.length === 1 && nodeIds[0] === 0;
      const acceptedMorphSlots = isMorphBankUpload
        ? Array.isArray(command.morphBankSlots)
          ? [...command.morphBankSlots]
          : (extractMorphBankSlotsFromPayload(meta, f32) ?? [])
        : null;
      if (settled) {
        pendingResourceUploads.delete(requestId);
        if (!syncOutcome.ok) throw syncOutcome.error;
        if (isMorphBankUpload && syncOutcome.value !== false) {
          publishMorphMetaState(command.editorMeta ?? null, acceptedMorphSlots);
        }
        return syncOutcome.value;
      }
      if (supportsResourceAck || command.awaitAck === true) {
        const ok = await ackPromise;
        if (ok && isMorphBankUpload) {
          publishMorphMetaState(command.editorMeta ?? null, acceptedMorphSlots);
        }
        return ok;
      }
      pendingResourceUploads.delete(requestId);
      if (isMorphBankUpload) {
        publishMorphMetaState(command.editorMeta ?? null, acceptedMorphSlots);
      }
      return true;
    }

    if (command.operation === 'node.command') {
      const op = command.op ?? command.opcode;
      if (!Number.isInteger(op) || op < 0) {
        throw new RangeError('Invalid node.command op: ' + op);
      }
      const allowGraphNode = (op >= 1 && op <= 6) || (op >= 10 && op <= 16);
      const nodeIds = normalizeNodeIds(command, 'node.command', allowGraphNode);
      const args = normalizeFiniteFloats(command.args ?? [], 'node.command.args');
      if (args.length > MAX_NODE_CMD_ARGS) {
        throw new RangeError(`node.command args length exceeds ${MAX_NODE_CMD_ARGS}`);
      }
      send({ kind: 'node-command', nodeIds, op, args });
      if (op === 16 && nodeIds.includes(0)) {
        publishMorphMetaState(null, []);
      }
      return;
    }

    if (command.operation === 'network.configure') {
      let config = command.config ?? command.settings;
      if (config === undefined) {
        const { operation: _op, origin: _origin, ...rest } = command;
        config = rest;
      }
      const pending = waitForNetworkStatus();
      send({ kind: 'network-configure', config: normalizeNetworkConfig(config) });
      return pending;
    }

    if (command.operation === 'network.status') {
      return state?.network ?? latestNetwork;
    }

    if (command.operation === 'quality.setMode') {
      const mode = normalizeQualityMode(command.mode);
      const pending = waitForQualityStatus();
      send({ kind: 'quality-set-mode', mode });
      return pending;
    }

    if (command.operation === 'parameter.beginGesture') {
      const c = byPath.get(command.path);
      if (!c) throw new Error('No host parameter for ' + command.path);
      if (!openGestures.has(c.id)) {
        openGestures.add(c.id);
        send({ kind: 'gesture-begin', id: c.id });
      }
      return;
    }

    if (command.operation === 'parameter.endGesture') {
      endGesture(command.path);
      return;
    }

    if (command.operation === 'parameter.contextMenu') {
      return openHostParameterMenu(command.path, { x: command.x, y: command.y });
    }

    if (command.operation !== 'parameter.set' && command.operation !== 'parameter.batch')
      throw new Error('Unsupported native editor operation: ' + command.operation);
    const edits = command.operation === 'parameter.batch' ? command.edits : [command];
    const messages = edits.map(({ path, value }) => {
      const c = byPath.get(path);
      if (!c) throw new Error('No host parameter for ' + path);
      if (!Number.isFinite(value) || value < c.min || value > c.max || c.max <= c.min)
        throw new RangeError('Invalid value for ' + path);
      return { id: c.id, value: (value - c.min) / (c.max - c.min) };
    });
    for (const { id, value } of messages) {
      if (openGestures.has(id)) {
        send({ kind: 'parameter', id, value });
      } else {
        send({ kind: 'gesture-begin', id });
        send({ kind: 'parameter', id, value });
        send({ kind: 'gesture-end', id });
      }
    }
  }

  function readMeter(nodeIdOrPath, slot = 0) {
    if (nodeIdOrPath == null) return null;
    if (!Number.isInteger(slot) || slot < 0) return null;
    let nodeKey = null;
    if (typeof nodeIdOrPath === 'number') {
      if (!Number.isInteger(nodeIdOrPath) || nodeIdOrPath <= 0) return null;
      nodeKey = String(nodeIdOrPath);
    } else if (typeof nodeIdOrPath === 'string') {
      const trimmed = nodeIdOrPath.trim();
      if (!trimmed) return null;
      if (/^\d+$/.test(trimmed)) {
        nodeKey = trimmed;
      } else {
        const normalized = trimmed.startsWith('/') ? trimmed : '/' + trimmed;
        const match = latestInstances.find(
          (inst) =>
            inst &&
            typeof inst.path === 'string' &&
            (inst.path === trimmed ||
              inst.path === normalized ||
              inst.path.endsWith('/' + trimmed)),
        );
        if (match && match.nodeId != null) {
          nodeKey = String(match.nodeId);
        }
      }
    }
    if (!nodeKey) return null;
    const v = latestNodeMeters?.[nodeKey]?.[slot];
    return typeof v === 'number' && Number.isFinite(v) ? v : null;
  }

  function receiveResourceResult(message) {
    if (!message || typeof message !== 'object') return;
    const reqId = Number.isInteger(message.requestId)
      ? message.requestId
      : pendingResourceUploads.keys().next().value;
    if (reqId === undefined) return;
    const pending = pendingResourceUploads.get(reqId);
    if (!pending) return;
    pendingResourceUploads.delete(reqId);
    if (message.ok === false) {
      pending.reject(new Error(message.error || 'Host rejected node resource upload'));
    } else {
      pending.resolve(true);
    }
  }

  function receiveNetworkStatus(raw) {
    latestNetwork = normalizeNetworkStatus(raw);
    if (state) {
      state = { ...state, network: latestNetwork };
      for (const listener of listeners) listener(state);
    }
    resolvePendingNetwork(latestNetwork);
  }

  function receiveQualityStatus(raw) {
    latestQuality = raw ?? null;
    if (state) {
      state = { ...state, quality: latestQuality };
      for (const listener of listeners) listener(state);
    }
    resolvePendingQuality(latestQuality);
  }

  function receiveParameterDeltas(changes) {
    if (!Array.isArray(changes) || changes.length === 0 || !state) return;
    const params = state.graph?.signal?.initialParameters;
    let anyChanged = false;
    const emitted = [];
    for (const entry of changes) {
      if (!Array.isArray(entry) || entry.length < 3) continue;
      const nodeId = Number(entry[0]);
      const paramId = Number(entry[1]);
      const normalized = Number(entry[2]);
      if (!Number.isFinite(normalized)) continue;
      const found = byKey.get(key(nodeId, paramId));
      if (!found) continue;
      const { path, control } = found;
      control.normalized = normalized;
      const physical = control.min + normalized * (control.max - control.min);
      const resolved = control.discrete ? Math.round(physical) : physical;
      if (lastPhysicalByPath.get(path) === resolved) continue;
      lastPhysicalByPath.set(path, resolved);
      anyChanged = true;
      if (Array.isArray(params)) {
        const slot = params.find((p) => p.nodeId === nodeId && p.id === paramId);
        if (slot) slot.value = resolved;
        else params.push({ nodeId, id: paramId, value: resolved });
      }
      emitted.push({ name: control.name ?? path, path, value: resolved, normalized });
    }
    if (!anyChanged) return;
    if (controlListeners.size > 0) {
      for (const change of emitted) {
        for (const listener of controlListeners) listener(change);
      }
    }
    for (const listener of listeners) listener(state);
  }

  function cloneEditorStateObj(obj) {
    return JSON.parse(JSON.stringify(obj ?? {}));
  }

  function getEditorState() {
    return cloneEditorStateObj(latestEditorState);
  }

  function setEditorState(patch, { replace = false } = {}) {
    if (!patch || typeof patch !== 'object' || Array.isArray(patch)) {
      throw new TypeError('editorState patch must be a plain JSON object');
    }
    const next = replace ? {} : cloneEditorStateObj(latestEditorState);
    const wirePatch = {};
    for (const [k, v] of Object.entries(patch)) {
      if (v === null || v === undefined) {
        delete next[k];
        if (!replace) wirePatch[k] = null;
      } else {
        const cloned = JSON.parse(JSON.stringify(v));
        next[k] = cloned;
        wirePatch[k] = cloned;
      }
    }
    const bytes = new TextEncoder().encode(JSON.stringify(next)).byteLength;
    if (bytes > 64 * 1024) {
      throw new RangeError('editorState exceeds 64 KiB limit');
    }
    latestEditorState = next;
    if (state) {
      state = { ...state, editorState: cloneEditorStateObj(latestEditorState) };
    }
    send({ kind: 'editor-state', state: replace ? next : wirePatch, merge: !replace });
    return cloneEditorStateObj(latestEditorState);
  }

  function openHostParameterMenu(path, coords = {}) {
    if (!supportsHostContextMenu) return false;
    if (typeof path !== 'string' || !path) return false;
    const c = byPath.get(path) ?? byPath.get(path.startsWith('/') ? path.slice(1) : '/' + path);
    if (!c || !Number.isInteger(c.id)) return false;
    const x = Number.isFinite(coords?.x) ? Math.round(coords.x) : 0;
    const y = Number.isFinite(coords?.y) ? Math.round(coords.y) : 0;
    send({ kind: 'parameter-context-menu', id: c.id, x, y });
    return true;
  }
  return {
    receive,
    receiveResourceResult,
    receiveNetworkStatus,
    receiveQualityStatus,
    receiveParameterDeltas,
    request,
    beginGesture,
    endGesture,
    isGestureActive,
    hasActiveGestures,
    getEditorState,
    setEditorState,
    openHostParameterMenu,
    snapshot: () => state,
    analysis: () => latestAnalysis,
    nodeMeters: () => latestNodeMeters,
    readMeter,
    network: () => state?.network ?? latestNetwork,
    configureNetwork: (config) => request({ operation: 'network.configure', config }),
    quality: () => state?.quality ?? latestQuality,
    setQualityMode: (mode) => request({ operation: 'quality.setMode', mode }),
    morph: () => (state ? state.morph : latestMorph),
    morphEditorMeta: () => (state ? state.morphEditorMeta : latestMorphEditorMeta),
    morphBankSlots: () => (state ? state.morphBankSlots : latestMorphBankSlots),
    moveMorphSite: (index, x, y) =>
      request({ operation: 'node.command', nodeIds: [0], op: 11, args: [index, x, y] }),
    setMorphQualityTier: (tier) => {
      let code = -1;
      if (tier === 'studio' || tier === 0) code = 0;
      else if (tier === 'live' || tier === 1) code = 1;
      else if (tier === 'eco' || tier === 2) code = 2;
      return request({ operation: 'node.command', nodeIds: [0], op: 14, args: [code] });
    },
    setMorphSmoothing: (ms, prewarm) =>
      request({
        operation: 'node.command',
        nodeIds: [0],
        op: 15,
        args: prewarm === undefined ? [Number(ms)] : [Number(ms), prewarm ? 1 : 0],
      }),
    clearMorphBank: () => request({ operation: 'node.command', nodeIds: [0], op: 16, args: [] }),
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    onControl(listener) {
      if (typeof listener !== 'function') return () => {};
      controlListeners.add(listener);
      return () => controlListeners.delete(listener);
    },
    dispose() {
      flushOpenGestures();
      resolvePendingNetwork(state?.network ?? latestNetwork);
      resolvePendingQuality(state?.quality ?? latestQuality);
      if (unloadTarget && typeof unloadTarget.removeEventListener === 'function') {
        unloadTarget.removeEventListener('beforeunload', onUnload);
      }
      listeners.clear();
      controlListeners.clear();
    },
  };
}
