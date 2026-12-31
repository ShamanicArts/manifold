// Opt-in local OSC, OSCQuery, and Remote Touch WebSocket bridge for `manifold preview`.
// Strictly OFF by default: zero UDP sockets, zero extra HTTP listeners, and zero WebSocket
// endpoints are active until explicitly enabled via `POST /__manifold/network/configure`.
// Uses only Node.js built-ins (`node:crypto`, `node:dgram`, `node:http`, `node:os`).
import { createHash } from 'node:crypto';
import { createSocket } from 'node:dgram';
import { createServer, request as httpRequest } from 'node:http';
import {
  MCP_PROTOCOL_VERSION,
  constantTimeTokenEquals,
  deregisterMcpInstance,
  generateMcpToken,
  handleMcpJsonRpc,
  registerMcpInstance,
} from './mcp.js';
import {
  buildOscQueryDocument,
  decodeOscPacket,
  encodeOscBundle,
  encodeOscMessage,
  flattenOscMessages,
  normalizeControlsList,
  parseHostPortTarget,
  resolveOscQueryRequest,
} from './preview-osc.js';
import {
  deregisterSessionInstance,
  generateSessionInstanceId,
  registerSessionInstance,
} from './session-registry.js';
import {
  collectReachableIpv4s,
  createWsClient,
  extractRequestHostIp,
  injectHtmlBridge,
  isLoopbackAddress,
  isLoopbackOrigin,
  pickLanIpv4,
  renderFullUiRemoteBridgeScript,
  renderRemoteTouchHtml,
} from './preview-remote-ui.js';

export { collectReachableIpv4s, decodeOscPacket, encodeOscBundle, encodeOscMessage };

const WS_MAGIC = '258EAFA5-E914-47DA-95CA-C5AB0DC85B11';
const MAX_HTTP_BODY_BYTES = 128 * 1024;
const MAX_WS_CLIENTS = 32;
const DEFAULT_REMOTE_UI_PORT = 4780;

// ---------------------------------------------------------------------------
// Main bridge factory
// ---------------------------------------------------------------------------

function readJsonBody(req) {
  return new Promise((resolveBody, rejectBody) => {
    const chunks = [];
    let total = 0;
    req.on('data', (chunk) => {
      total += chunk.length;
      if (total > MAX_HTTP_BODY_BYTES) {
        rejectBody(new Error('Request body too large'));
        req.destroy();
        return;
      }
      chunks.push(chunk);
    });
    req.on('end', () => {
      if (chunks.length === 0) {
        resolveBody({});
        return;
      }
      try {
        const parsed = JSON.parse(Buffer.concat(chunks).toString('utf8'));
        if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
          rejectBody(new Error('Expected JSON object body'));
          return;
        }
        resolveBody(parsed);
      } catch (err) {
        rejectBody(err);
      }
    });
    req.on('error', rejectBody);
  });
}

function sendJson(res, statusCode, payload, req) {
  const body = JSON.stringify(payload);
  const headers = {
    'Content-Type': 'application/json; charset=utf-8',
    'Cache-Control': 'no-store',
    'Content-Length': Buffer.byteLength(body),
  };
  if (req?.headers?.origin && isLoopbackOrigin(req.headers.origin)) {
    headers['Access-Control-Allow-Origin'] = req.headers.origin;
  }
  res.writeHead(statusCode, headers);
  res.end(body);
}

/**
 * Create an opt-in local OSC / OSCQuery / Remote Touch WebSocket bridge attached to an HTTP server.
 * Strictly OFF by default: binds zero extra sockets until configured via `POST /__manifold/network/configure`.
 */
export function createPreviewNetworkBridge({ server, getDeviceMetadata } = {}) {
  if (!server || typeof server.on !== 'function') {
    throw new TypeError('createPreviewNetworkBridge requires an http.Server instance');
  }

  let closed = false;
  const DEFAULT_OSC_PORT = 9000;
  let oscEnabled = false;
  let oscPort = 0;
  let stickyOscPort = 0;
  let oscBindAddr = '127.0.0.1';
  let oscSocket = null;
  let oscFeedbackSocket = null;
  let oscFeedbackTarget = null;

  let oscQueryEnabled = false;
  let oscQueryServer = null;
  let oscQueryPort = 0;
  let stickyOscQueryPort = 0;
  let oscQueryBindAddr = '127.0.0.1';
  let oscQueryDedicated = false;

  let remoteUiEnabled = false;
  let remoteBindAddr = '127.0.0.1';
  const sessionInstanceId = generateSessionInstanceId('preview');
  let sessionRegistered = false;
  let remoteServerBindAddr = '127.0.0.1';
  let remoteServer = null;
  let remoteUiPort = 0;
  let stickyRemotePort = 0;
  let remoteAppOrigin = null;
  let remoteAppPath = '/';

  let mcpEnabled = false;
  let mcpBindAddr = '127.0.0.1';
  let mcpServerBindAddr = '127.0.0.1';
  let mcpServer = null;
  let mcpPort = 0;
  let mcpToken = null;
  let mcpInstanceId = null;
  let lastMeters = { rms: 0, peak: 0, nodeMeters: null };

  let lastError = null;
  let overrideDeviceName = null;
  let overrideControls = null;
  let overridePresets = null;
  let latestMorphEditorMeta = null;
  let latestMorphBankSlots = [];
  let latestModRoutes = [];
  let latestModSources = [];
  let latestAppState = null;

  const liveValues = new Map();
  const wsClients = new Set();

  function countHostClients() {
    let count = 0;
    for (const client of wsClients) {
      if (!client.closed && client.role === 'host') count++;
    }
    return count;
  }

  function resolveUpstreamAppTarget() {
    if (remoteAppOrigin) {
      try {
        const parsed = new URL(remoteAppOrigin);
        if (isLoopbackAddress(parsed.hostname)) {
          return {
            hostname: '127.0.0.1',
            port: Number(parsed.port) || 80,
            appPath: remoteAppPath || '/',
          };
        }
      } catch {}
    }
    const previewPort = getPreviewPort();
    if (previewPort > 0) {
      return { hostname: '127.0.0.1', port: previewPort, appPath: remoteAppPath || '/' };
    }
    return null;
  }

  function normalizePresetsList(raw) {
    if (!Array.isArray(raw)) return [];
    const out = [];
    for (let i = 0; i < raw.length; i++) {
      const item = raw[i];
      if (typeof item === 'string' && item.trim()) {
        out.push({ index: out.length, name: item.trim() });
      } else if (
        item &&
        typeof item === 'object' &&
        typeof item.name === 'string' &&
        item.name.trim()
      ) {
        out.push({
          index: Number.isInteger(item.index) ? item.index : out.length,
          name: item.name.trim(),
          ...(typeof item.category === 'string' && item.category
            ? { category: item.category }
            : {}),
          ...(Array.isArray(item.tags) ? { tags: item.tags.map(String) } : {}),
        });
      }
    }
    return out;
  }

  function getDeviceInfo() {
    let meta = null;
    if (typeof getDeviceMetadata === 'function') {
      try {
        meta = getDeviceMetadata() ?? null;
      } catch {}
    }
    const name = overrideDeviceName ?? meta?.name ?? 'Manifold Preview';
    const controls = normalizeControlsList(overrideControls ?? meta?.controls ?? []);
    const presets = normalizePresetsList(overridePresets ?? meta?.presets ?? []);
    for (const ctrl of controls) {
      if (!liveValues.has(ctrl.path)) {
        liveValues.set(ctrl.path, ctrl.value);
      }
    }
    return { name, controls, presets };
  }

  function findControl(pathOrName) {
    if (typeof pathOrName !== 'string' || !pathOrName) return null;
    const targetPath = pathOrName.startsWith('/') ? pathOrName : `/${pathOrName}`;
    const { controls } = getDeviceInfo();
    return controls.find((c) => c.path === targetPath) ?? null;
  }

  function getPreviewPort() {
    try {
      const addr = server.address();
      return addr && typeof addr === 'object' ? addr.port : 0;
    } catch {
      return 0;
    }
  }

  function countRemoteClients() {
    let count = 0;
    for (const client of wsClients) {
      if (!client.closed && client.role !== 'host') count++;
    }
    return count;
  }

  function isActive() {
    return oscEnabled || oscQueryEnabled || remoteUiEnabled || mcpEnabled;
  }

  function getStatus() {
    const { controls } = getDeviceInfo();
    const previewPort = getPreviewPort();
    const displayHost =
      remoteBindAddr === '0.0.0.0' || remoteBindAddr === '::' ? pickLanIpv4() : remoteBindAddr;
    const reachableHosts = collectReachableIpv4s(remoteBindAddr);
    const oscQueryUrl = !oscQueryEnabled
      ? null
      : oscQueryDedicated && oscQueryPort > 0
        ? `http://${displayHost}:${oscQueryPort}`
        : remoteUiEnabled && remoteServer && remoteUiPort > 0
          ? `http://${displayHost}:${remoteUiPort}/__manifold/oscquery`
          : previewPort > 0
            ? `http://${isLoopbackAddress(remoteBindAddr) ? '127.0.0.1' : displayHost}:${previewPort}/__manifold/oscquery`
            : '/__manifold/oscquery';

    let remoteUiUrl = null;
    let remoteFullUiUrl = null;
    let remoteWsUrl = null;
    let reachableUrls = [];
    let effectiveRemotePort = 0;
    const hasFullUi = Boolean(resolveUpstreamAppTarget());
    if (remoteUiEnabled) {
      if (remoteServer && remoteUiPort > 0) {
        effectiveRemotePort = remoteUiPort;
        remoteUiUrl = `http://${displayHost}:${remoteUiPort}/__manifold/remote`;
        remoteFullUiUrl = hasFullUi ? `http://${displayHost}:${remoteUiPort}/` : remoteUiUrl;
        remoteWsUrl = `ws://${displayHost}:${remoteUiPort}/__manifold/ws`;
        reachableUrls = reachableHosts.map(
          (host) => `http://${host}:${remoteUiPort}${hasFullUi ? '/' : '/__manifold/remote'}`,
        );
      } else if (previewPort > 0) {
        effectiveRemotePort = previewPort;
        remoteUiUrl = `http://127.0.0.1:${previewPort}/__manifold/remote`;
        remoteFullUiUrl = hasFullUi ? `http://127.0.0.1:${previewPort}/` : remoteUiUrl;
        remoteWsUrl = `ws://127.0.0.1:${previewPort}/__manifold/ws`;
        reachableUrls = [remoteFullUiUrl];
      }
    }

    const mcpDisplayHost =
      mcpBindAddr === '0.0.0.0' || mcpBindAddr === '::' ? pickLanIpv4() : mcpBindAddr;
    const mcpUrl =
      mcpEnabled && mcpServer && mcpPort > 0
        ? `http://${mcpDisplayHost}:${mcpPort}/mcp`
        : mcpEnabled && previewPort > 0
          ? `http://127.0.0.1:${previewPort}/__manifold/mcp`
          : null;

    return {
      active: isActive(),
      oscEnabled,
      oscPort: oscEnabled ? oscPort : 0,
      oscQueryEnabled,
      oscQueryUrl,
      oscFeedbackTarget: oscFeedbackTarget ? oscFeedbackTarget.text : null,
      remoteUiEnabled,
      remoteUiPort: effectiveRemotePort,
      remoteBindAddr,
      remoteUiUrl,
      remoteFullUiUrl,
      remoteWsUrl,
      reachableUrls,
      hasFullUi,
      hostConnected: countHostClients() > 0,
      remoteClients: countRemoteClients(),
      mcpEnabled,
      mcpPort: mcpEnabled ? mcpPort || previewPort : 0,
      mcpBindAddr,
      mcpUrl,
      mcpToken: mcpEnabled && !isLoopbackAddress(mcpBindAddr) ? mcpToken : null,
      mcpInstanceId: mcpEnabled ? mcpInstanceId : null,
      paramCount: controls.length,
      error: lastError,
    };
  }

  function buildSnapshotPayload() {
    const { name, controls, presets } = getDeviceInfo();
    const valuesObj = {};
    for (const ctrl of controls) {
      valuesObj[ctrl.path] = liveValues.has(ctrl.path) ? liveValues.get(ctrl.path) : ctrl.value;
    }
    return {
      kind: 'snapshot',
      name,
      appPath: remoteAppPath,
      controls,
      presets,
      values: valuesObj,
      hostConnected: countHostClients() > 0,
      hasFullUi: Boolean(resolveUpstreamAppTarget()),
      morphEditorMeta: latestMorphEditorMeta,
      morphBankSlots: latestMorphBankSlots,
      modRoutes: latestModRoutes,
      modSources: latestModSources,
      appState: latestAppState,
      meters: { ...lastMeters },
      status: getStatus(),
    };
  }

  function broadcastWs(payload, { exclude = null, roleFilter = null } = {}) {
    const text = JSON.stringify(payload);
    for (const client of [...wsClients]) {
      if (client === exclude || client.closed) continue;
      if (roleFilter && client.role !== roleFilter) continue;
      client.sendText(text);
    }
  }

  function broadcastStatus() {
    broadcastWs({ kind: 'status', status: getStatus() });
  }

  function sendOscFeedback(path, value, discrete) {
    if (!oscFeedbackTarget) return;
    if (
      oscEnabled &&
      oscPort > 0 &&
      isLoopbackAddress(oscFeedbackTarget.host) &&
      oscFeedbackTarget.port === oscPort
    ) {
      return;
    }
    const sock = oscSocket ?? oscFeedbackSocket;
    if (!sock) return;
    try {
      const arg = discrete && isInt32(value) ? { type: 'i', value } : { type: 'f', value };
      const buf = encodeOscMessage(path, [arg]);
      sock.send(buf, oscFeedbackTarget.port, oscFeedbackTarget.host);
    } catch {}
  }

  function applyParameterUpdate(
    pathOrName,
    rawValue,
    normalizedInput,
    source,
    senderClient = null,
  ) {
    const path = pathOrName.startsWith('/') ? pathOrName : `/${pathOrName}`;
    const ctrl = findControl(path);
    let value = Number(rawValue);
    let normalized = Number(normalizedInput);

    if (!Number.isFinite(value)) {
      if (ctrl && Number.isFinite(normalized)) {
        const clampedNorm = Math.max(0, Math.min(1, normalized));
        value = ctrl.min + clampedNorm * (ctrl.max - ctrl.min);
        if (ctrl.discrete) value = Math.round(value);
      } else {
        return;
      }
    }

    if (ctrl) {
      value = Math.max(ctrl.min, Math.min(ctrl.max, value));
      if (ctrl.discrete) value = Math.round(value);
      normalized = (value - ctrl.min) / Math.max(1e-9, ctrl.max - ctrl.min);
    } else if (!Number.isFinite(normalized)) {
      normalized = value;
    }

    // Ignore no-op float32-equivalent updates so Wasm f32 round-trips never ping-pong across WS/OSC.
    if (liveValues.has(path) && Math.fround(liveValues.get(path)) === Math.fround(value)) {
      return;
    }

    liveValues.set(path, value);

    broadcastWs(
      {
        kind: 'parameter',
        path,
        name: path.slice(1),
        value,
        normalized,
        source,
      },
      { exclude: senderClient },
    );

    if (source !== 'osc') {
      sendOscFeedback(path, value, Boolean(ctrl?.discrete));
    }
  }

  function applyParameterBatch(valuesInput, source, senderClient = null) {
    const entries = Array.isArray(valuesInput)
      ? valuesInput.map((item) => [item?.path ?? item?.name, item?.value])
      : valuesInput && typeof valuesInput === 'object'
        ? Object.entries(valuesInput)
        : [];
    if (!entries.length) return;
    const changed = {};
    const oscItems = [];
    let count = 0;
    for (const [pathOrName, rawValue] of entries) {
      if (typeof pathOrName !== 'string' || !pathOrName) continue;
      const path = pathOrName.startsWith('/') ? pathOrName : `/${pathOrName}`;
      const ctrl = findControl(path);
      let value = Number(rawValue);
      if (!Number.isFinite(value)) continue;
      if (ctrl) {
        value = Math.max(ctrl.min, Math.min(ctrl.max, value));
        if (ctrl.discrete) value = Math.round(value);
      }
      if (liveValues.has(path) && Math.fround(liveValues.get(path)) === Math.fround(value)) {
        continue;
      }
      liveValues.set(path, value);
      changed[path] = value;
      count++;
      if (source !== 'osc') {
        oscItems.push([path, value, Boolean(ctrl?.discrete)]);
      }
    }
    if (!count) return;
    broadcastWs(
      {
        kind: 'parameters',
        values: changed,
        source,
      },
      { exclude: senderClient },
    );
    for (const [path, value, discrete] of oscItems) {
      sendOscFeedback(path, value, discrete);
    }
  }

  function handleWsMessage(client, text) {
    let msg;
    try {
      msg = JSON.parse(text);
    } catch {
      return;
    }
    if (!msg || typeof msg !== 'object') return;

    if (msg.kind === 'hello') {
      if (msg.role === 'host' && client.isLocalPeer) {
        client.role = 'host';
      } else if (msg.role === 'remote' || !client.isLocalPeer) {
        client.role = 'remote';
      }
      if (client.role === 'host' && client.isLocalPeer) {
        const nextName = typeof msg.name === 'string' && msg.name.trim() ? msg.name.trim() : null;
        const nextAppPath =
          typeof msg.appPath === 'string' && msg.appPath.startsWith('/') ? msg.appPath : null;
        const nextControls = msg.controls ? normalizeControlsList(msg.controls) : null;

        let controlsChanged = false;
        if (nextControls) {
          if (!Array.isArray(overrideControls) || overrideControls.length !== nextControls.length) {
            controlsChanged = true;
          } else {
            for (let i = 0; i < nextControls.length; i++) {
              if (overrideControls[i]?.path !== nextControls[i]?.path) {
                controlsChanged = true;
                break;
              }
            }
          }
        }
        const deviceChanged =
          controlsChanged ||
          (nextName !== null && overrideDeviceName !== null && nextName !== overrideDeviceName) ||
          (nextAppPath !== null && remoteAppPath && nextAppPath !== remoteAppPath);
        const hadPriorHostCatalog = overrideControls !== null;

        if (deviceChanged || nextControls) {
          liveValues.clear();
          lastMeters = { rms: 0, peak: 0, nodeMeters: null };
        }
        if (nextName !== null) {
          overrideDeviceName = nextName;
        }
        if (nextControls) {
          overrideControls = nextControls;
        }
        if (Array.isArray(msg.presets)) {
          overridePresets = normalizePresetsList(msg.presets);
        } else if (deviceChanged && hadPriorHostCatalog) {
          overridePresets = [];
        }
        if (typeof msg.appOrigin === 'string' && msg.appOrigin.trim()) {
          remoteAppOrigin = msg.appOrigin.trim();
        }
        if (nextAppPath !== null) {
          remoteAppPath = nextAppPath;
        }
        if (Object.hasOwn(msg, 'morphEditorMeta')) {
          latestMorphEditorMeta = msg.morphEditorMeta ?? null;
        } else if (deviceChanged) {
          latestMorphEditorMeta = null;
        }
        if (Array.isArray(msg.morphBankSlots)) {
          latestMorphBankSlots = [...msg.morphBankSlots];
        } else if (deviceChanged) {
          latestMorphBankSlots = [];
        }
        if (Array.isArray(msg.modRoutes)) {
          latestModRoutes = msg.modRoutes;
        } else if (deviceChanged) {
          latestModRoutes = [];
        }
        if (Array.isArray(msg.modSources)) {
          latestModSources = msg.modSources;
        } else if (deviceChanged) {
          latestModSources = [];
        }
        if (Object.hasOwn(msg, 'appState')) {
          latestAppState = msg.appState ?? null;
        } else if (deviceChanged) {
          latestAppState = null;
        }
        if (msg.values && typeof msg.values === 'object') {
          for (const [k, v] of Object.entries(msg.values)) {
            if (typeof v === 'number' && Number.isFinite(v)) {
              const p = k.startsWith('/') ? k : `/${k}`;
              liveValues.set(p, v);
            }
          }
        }
      }
      if (client.role === 'host') {
        broadcastWs(
          {
            kind: 'host-status',
            hostConnected: true,
            hasFullUi: Boolean(resolveUpstreamAppTarget()),
          },
          { exclude: client, roleFilter: 'remote' },
        );
        broadcastWs(buildSnapshotPayload(), { exclude: client, roleFilter: 'remote' });
      } else if (client.role === 'remote') {
        client.sendJson(buildSnapshotPayload());
      }
      broadcastStatus();
      return;
    }

    if (msg.kind === 'request-snapshot') {
      client.sendJson(buildSnapshotPayload());
      return;
    }

    if (msg.kind === 'parameter') {
      const target = typeof msg.path === 'string' ? msg.path : msg.name;
      if (typeof target === 'string' && target.length > 0) {
        applyParameterUpdate(target, msg.value, msg.normalized, client.role, client);
      }
      return;
    }

    if (msg.kind === 'parameters') {
      applyParameterBatch(msg.values, client.role, client);
      return;
    }

    if (msg.kind === 'gesture-begin' || msg.kind === 'gesture-end') {
      broadcastWs(msg, { exclude: client });
      return;
    }

    if (msg.kind === 'xy') {
      // Apply and update each axis once without double-sending both `xy` and `parameter` to host.
      if (typeof msg.xPath === 'string' && msg.xPath) {
        applyParameterUpdate(msg.xPath, msg.x, msg.nx, client.role, client);
      }
      if (typeof msg.yPath === 'string' && msg.yPath && msg.yPath !== msg.xPath) {
        applyParameterUpdate(msg.yPath, msg.y, msg.ny, client.role, client);
      }
      return;
    }

    if (
      msg.kind === 'midi-event' ||
      msg.kind === 'note-on' ||
      msg.kind === 'note-off' ||
      msg.kind === 'panic' ||
      msg.kind === 'mod-route-set' ||
      msg.kind === 'mod-route-remove' ||
      msg.kind === 'mod-routes-clear' ||
      msg.kind === 'morph-move-site' ||
      msg.kind === 'morph-locks' ||
      msg.kind === 'morph-quality-tier' ||
      msg.kind === 'morph-smoothing' ||
      msg.kind === 'morph-clear' ||
      msg.kind === 'morph-bank-install' ||
      msg.kind === 'morph-state' ||
      msg.kind === 'app-message' ||
      msg.kind === 'app-state' ||
      msg.kind === 'telemetry' ||
      msg.kind === 'host-rpc' ||
      msg.kind === 'host-rpc-result'
    ) {
      if (client.role === 'host' && msg.kind === 'morph-state') {
        if (Object.hasOwn(msg, 'morphEditorMeta')) {
          latestMorphEditorMeta = msg.morphEditorMeta ?? null;
        }
        if (Array.isArray(msg.morphBankSlots)) {
          latestMorphBankSlots = [...msg.morphBankSlots];
        }
        if (Array.isArray(msg.modRoutes)) {
          latestModRoutes = msg.modRoutes;
        }
      }
      if (client.role === 'host' && msg.kind === 'app-state') {
        latestAppState = msg.state ?? null;
      }
      broadcastWs(msg, { exclude: client });
      return;
    }

    if (msg.kind === 'quality.setMode' && msg.mode !== undefined) {
      broadcastWs(
        { kind: 'quality.setMode', mode: msg.mode, source: client.role },
        { exclude: client },
      );
      return;
    }

    if (msg.kind === 'meters') {
      if (typeof msg.rms === 'number' && Number.isFinite(msg.rms)) lastMeters.rms = msg.rms;
      if (typeof msg.peak === 'number' && Number.isFinite(msg.peak)) lastMeters.peak = msg.peak;
      if (msg.nodeMeters !== undefined) lastMeters.nodeMeters = msg.nodeMeters;
      if (msg.cpu && typeof msg.cpu === 'object') lastMeters.cpu = msg.cpu;
      broadcastWs(msg, { exclude: client });
      return;
    }

    if (msg.kind === 'sync' && msg.values && typeof msg.values === 'object') {
      for (const [k, v] of Object.entries(msg.values)) {
        if (typeof v === 'number' && Number.isFinite(v)) {
          const p = k.startsWith('/') ? k : `/${k}`;
          liveValues.set(p, v);
        }
      }
      broadcastWs(msg, { exclude: client });
    }
  }

  function closeOscSocket() {
    if (oscSocket) {
      try {
        oscSocket.close();
      } catch {}
      oscSocket = null;
    }
    oscPort = 0;
  }

  function closeFeedbackSocket() {
    if (oscFeedbackSocket) {
      try {
        oscFeedbackSocket.close();
      } catch {}
      oscFeedbackSocket = null;
    }
  }

  function closeOscQueryServer() {
    if (oscQueryServer) {
      try {
        oscQueryServer.closeAllConnections?.();
      } catch {}
      try {
        oscQueryServer.close();
      } catch {}
      oscQueryServer = null;
    }
    oscQueryPort = 0;
    oscQueryDedicated = false;
  }

  function closeMcpServer() {
    if (mcpInstanceId) {
      deregisterMcpInstance(mcpInstanceId);
      mcpInstanceId = null;
    }
    if (mcpServer) {
      try {
        mcpServer.closeAllConnections?.();
      } catch {}
      try {
        mcpServer.close();
      } catch {}
      mcpServer = null;
    }
    mcpPort = 0;
  }

  function callBrowserMcpTool(toolName, args = {}) {
    const { name, controls } = getDeviceInfo();
    if (toolName === 'get_plugin_info') {
      return {
        name,
        kind: 'browser',
        paramCount: controls.length,
        network: getStatus(),
      };
    }
    if (toolName === 'list_controls') {
      const groupFilter =
        typeof args.group === 'string' && args.group ? args.group.toLowerCase() : null;
      const searchFilter =
        typeof args.search === 'string' && args.search ? args.search.toLowerCase() : null;
      const offset = Number.isInteger(args.offset) && args.offset >= 0 ? args.offset : 0;
      const limit =
        Number.isInteger(args.limit) && args.limit >= 1 ? Math.min(args.limit, 512) : 256;
      const matched = [];
      for (const ctrl of controls) {
        if (groupFilter && !ctrl.group.toLowerCase().includes(groupFilter)) continue;
        if (
          searchFilter &&
          !ctrl.path.toLowerCase().includes(searchFilter) &&
          !ctrl.label.toLowerCase().includes(searchFilter)
        ) {
          continue;
        }
        matched.push({
          ...ctrl,
          value: liveValues.has(ctrl.path) ? liveValues.get(ctrl.path) : ctrl.value,
        });
      }
      const page = matched.slice(offset, offset + limit);
      return { total: matched.length, offset, count: page.length, controls: page };
    }
    if (toolName === 'set_controls') {
      const applied = [];
      const errors = [];
      const raw = args.controls;
      const entries = Array.isArray(raw)
        ? raw.map((item) => [item?.path, item?.value])
        : raw && typeof raw === 'object'
          ? Object.entries(raw)
          : null;
      if (!entries) {
        throw new Error('set_controls requires `controls` object or array');
      }
      for (const [path, val] of entries) {
        if (typeof path !== 'string' || !path) {
          errors.push('Missing control path');
          continue;
        }
        const ctrl = findControl(path);
        if (!ctrl) {
          errors.push(`Unknown control path: ${path}`);
          continue;
        }
        const num = typeof val === 'boolean' ? (val ? 1 : 0) : Number(val);
        if (!Number.isFinite(num)) {
          errors.push(`Non-numeric value for ${path}`);
          continue;
        }
        applyParameterUpdate(ctrl.path, num, undefined, 'mcp', null);
        applied.push({ path: ctrl.path, value: liveValues.get(ctrl.path) });
      }
      if (!applied.length && errors.length) throw new Error(errors.join('; '));
      return { applied, errors };
    }
    if (toolName === 'list_mod_routes') {
      return { modRoutes: latestModRoutes };
    }
    if (toolName === 'set_mod_route') {
      broadcastWs({ kind: 'mod-route-set', route: args }, { roleFilter: 'host' });
      return { queued: true, route: args };
    }
    if (toolName === 'remove_mod_route') {
      broadcastWs(
        { kind: 'mod-route-remove', id: args.id, slot: args.slot },
        { roleFilter: 'host' },
      );
      return { queued: true, id: args.id ?? null, slot: args.slot ?? null };
    }
    if (toolName === 'get_morph_state') {
      return {
        x: liveValues.get('/morphX') ?? null,
        y: liveValues.get('/morphY') ?? null,
        morphEditorMeta: latestMorphEditorMeta,
        morphBankSlots: latestMorphBankSlots,
      };
    }
    if (toolName === 'set_morph') {
      const actions = [];
      if (typeof args.x === 'number' && Number.isFinite(args.x)) {
        applyParameterUpdate('/morphX', args.x, undefined, 'mcp', null);
        actions.push({ axis: 'x', value: liveValues.get('/morphX') });
      }
      if (typeof args.y === 'number' && Number.isFinite(args.y)) {
        applyParameterUpdate('/morphY', args.y, undefined, 'mcp', null);
        actions.push({ axis: 'y', value: liveValues.get('/morphY') });
      }
      if (args.moveSite && typeof args.moveSite === 'object') {
        broadcastWs(
          {
            kind: 'morph-move-site',
            idOrIndex: args.moveSite.index,
            x: args.moveSite.x,
            y: args.moveSite.y,
          },
          { roleFilter: 'host' },
        );
        actions.push({ movedSite: args.moveSite.index });
      }
      if (typeof args.qualityTier === 'string') {
        broadcastWs({ kind: 'morph-quality-tier', tier: args.qualityTier }, { roleFilter: 'host' });
        actions.push({ qualityTier: args.qualityTier });
      }
      if (typeof args.smoothingMs === 'number') {
        broadcastWs({ kind: 'morph-smoothing', ms: args.smoothingMs }, { roleFilter: 'host' });
        actions.push({ smoothingMs: args.smoothingMs });
      }
      if (args.clear === true) {
        broadcastWs({ kind: 'morph-clear' }, { roleFilter: 'host' });
        actions.push({ cleared: true });
      }
      return { actions };
    }
    if (toolName === 'list_presets') {
      const { presets } = getDeviceInfo();
      return { presets };
    }
    if (toolName === 'apply_preset') {
      const { presets } = getDeviceInfo();
      let name = typeof args.name === 'string' && args.name.trim() ? args.name.trim() : null;
      let index = Number.isInteger(args.index) ? args.index : null;
      if (name === null && index !== null) {
        const found = presets.find((p) => p.index === index) ?? presets[index] ?? null;
        if (found) name = found.name;
      } else if (index === null && name !== null) {
        const lower = name.toLowerCase();
        const found =
          presets.find((p) => p.name === name) ??
          presets.find((p) => p.name.toLowerCase() === lower) ??
          null;
        if (found) index = found.index;
      }
      broadcastWs({ kind: 'preset-apply', name, index }, { roleFilter: 'host' });
      return { queued: true, name, index };
    }
    if (toolName === 'read_audio_telemetry' || toolName === 'capture_audio_analysis') {
      const rms = lastMeters.rms || 0;
      const peak = lastMeters.peak || 0;
      const rmsDb = rms > 1e-6 ? 20 * Math.log10(rms) : -120;
      const peakDb = peak > 1e-6 ? 20 * Math.log10(peak) : -120;
      const crestDb = rms > 1e-6 && peak >= rms ? 20 * Math.log10(peak / rms) : 0;
      return { rms, peak, rmsDb, peakDb, crestDb, nodeMeters: lastMeters.nodeMeters };
    }
    if (toolName === 'audition_notes') {
      const input = typeof args.input === 'string' && args.input ? args.input : 'midi';
      if (args.panic === true) {
        broadcastWs(
          { kind: 'midi-event', input, event: { type: 'allNotesOff' } },
          { roleFilter: 'host' },
        );
        return { panic: true };
      }
      const notes = Array.isArray(args.notes) ? args.notes : [];
      const on = args.on !== false;
      const velocity = Number.isInteger(args.velocity) ? args.velocity : on ? 100 : 0;
      for (const note of notes) {
        broadcastWs(
          {
            kind: 'midi-event',
            input,
            event: { type: on ? 'noteOn' : 'noteOff', note, velocity },
          },
          { roleFilter: 'host' },
        );
      }
      return { queued: true, on, notes, velocity };
    }
    throw new Error(`Unknown MCP tool: ${toolName}`);
  }

  function handleMcpHttp(req, res) {
    if (!mcpEnabled) {
      sendJson(res, 403, { error: 'MCP server is disabled' }, req);
      return;
    }
    const requireAuth = !isLoopbackAddress(mcpBindAddr);
    if (!requireAuth) {
      const hostHeader = String(req.headers.host ?? '').trim();
      if (hostHeader && !isLoopbackAddress(hostHeader)) {
        sendJson(res, 403, { error: 'Forbidden: non-loopback Host header' }, req);
        return;
      }
      const originHeader = String(req.headers.origin ?? '').trim();
      if (originHeader && !isLoopbackOrigin(originHeader)) {
        sendJson(res, 403, { error: 'Forbidden: non-loopback Origin header' }, req);
        return;
      }
    }
    if (requireAuth) {
      const authHeader = String(req.headers.authorization ?? '');
      const provided = authHeader.startsWith('Bearer ')
        ? authHeader.slice(7).trim()
        : String(req.headers['x-manifold-token'] ?? '').trim();
      if (!mcpToken || !constantTimeTokenEquals(provided, mcpToken)) {
        sendJson(res, 401, { error: 'Unauthorized: missing or invalid Bearer token' }, req);
        return;
      }
    }
    const rawUrl = req.url || '/mcp';
    const pathPart = rawUrl.split('?')[0];
    if (req.method === 'OPTIONS') {
      res.writeHead(204, {
        'Access-Control-Allow-Methods': 'GET, POST, DELETE, OPTIONS',
        'Access-Control-Allow-Headers':
          'Content-Type, Authorization, X-Manifold-Token, Mcp-Session-Id',
        'Cache-Control': 'no-store',
      });
      res.end();
      return;
    }
    if (req.method === 'GET' && pathPart === '/health') {
      const { name } = getDeviceInfo();
      sendJson(
        res,
        200,
        { ok: true, instanceId: mcpInstanceId, name, url: getStatus().mcpUrl },
        req,
      );
      return;
    }
    if (req.method === 'DELETE' && (pathPart === '/mcp' || pathPart === '/__manifold/mcp')) {
      res.writeHead(204, { 'Cache-Control': 'no-store' });
      res.end();
      return;
    }
    if (req.method === 'GET' && (pathPart === '/mcp' || pathPart === '/__manifold/mcp')) {
      const { name } = getDeviceInfo();
      sendJson(
        res,
        200,
        {
          transport: 'streamable-http',
          protocolVersion: MCP_PROTOCOL_VERSION,
          serverInfo: { name, version: '0.2.69' },
          instanceId: mcpInstanceId,
        },
        req,
      );
      return;
    }
    if (req.method === 'POST' && (pathPart === '/mcp' || pathPart === '/__manifold/mcp')) {
      readJsonBody(req)
        .then((body) => {
          const { name } = getDeviceInfo();
          const reply = handleMcpJsonRpc(body, {
            serverName: name,
            serverVersion: '0.2.69',
            callTool: callBrowserMcpTool,
          });
          if (reply.status === 202) {
            res.writeHead(202, { 'Cache-Control': 'no-store' });
            res.end();
          } else {
            sendJson(res, reply.status, reply.body, req);
          }
        })
        .catch(() => {
          sendJson(
            res,
            400,
            { jsonrpc: '2.0', id: null, error: { code: -32700, message: 'Invalid JSON-RPC body' } },
            req,
          );
        });
      return;
    }
    res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
    res.end('Not Found');
  }

  async function bindMcpServer(requestedPort, bindHost) {
    closeMcpServer();
    const srv = createServer((req, res) => handleMcpHttp(req, res));
    await new Promise((resolveListen, rejectListen) => {
      srv.once('error', rejectListen);
      srv.listen(requestedPort, bindHost, () => {
        srv.removeListener('error', rejectListen);
        resolveListen();
      });
    });
    mcpServer = srv;
    mcpPort = srv.address().port;
    mcpServerBindAddr = bindHost;
    const { name } = getDeviceInfo();
    const slug =
      String(name || 'manifold')
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/^-|-$/g, '') || 'manifold';
    mcpInstanceId = `${slug}-browser-${process.pid}-${mcpPort}`;
    const displayHost = bindHost === '0.0.0.0' || bindHost === '::' ? pickLanIpv4() : bindHost;
    registerMcpInstance({
      instanceId: mcpInstanceId,
      pid: process.pid,
      kind: 'browser',
      pluginName: name,
      productId: '',
      url: `http://${displayHost}:${mcpPort}/mcp`,
      bindAddr: bindHost,
      tokenRequired: !isLoopbackAddress(bindHost),
    });
  }

  function closeRemoteServer() {
    if (remoteServer) {
      try {
        remoteServer.closeAllConnections?.();
      } catch {}
      try {
        remoteServer.close();
      } catch {}
      remoteServer = null;
    }
    remoteUiPort = 0;
  }

  function closeAllWsClients(filter = null) {
    for (const client of [...wsClients]) {
      if (filter && !filter(client)) continue;
      client.close(1001);
      wsClients.delete(client);
    }
  }

  async function bindOscSocket(requestedPort, bindHost, preferSticky = false) {
    closeOscSocket();
    const tryBind = (port) =>
      new Promise((resolveBind, rejectBind) => {
        const sock = createSocket('udp4');
        const onErr = (err) => {
          sock.removeListener('listening', onListen);
          try {
            sock.close();
          } catch {}
          rejectBind(err);
        };
        const onListen = () => {
          sock.removeListener('error', onErr);
          resolveBind(sock);
        };
        sock.once('error', onErr);
        sock.once('listening', onListen);
        sock.bind(port, bindHost);
      });

    let sock;
    if (requestedPort > 0) {
      try {
        sock = await tryBind(requestedPort);
      } catch (err) {
        if (preferSticky && err?.code === 'EADDRINUSE') {
          sock = await tryBind(0);
        } else {
          throw err;
        }
      }
    } else if (preferSticky) {
      try {
        sock = await tryBind(stickyOscPort || DEFAULT_OSC_PORT);
      } catch (err) {
        if (err?.code === 'EADDRINUSE') {
          sock = await tryBind(0);
        } else {
          throw err;
        }
      }
    } else {
      sock = await tryBind(0);
    }

    sock.on('error', (err) => {
      lastError = err?.message ?? String(err);
    });
    sock.on('message', (msgBuf) => {
      try {
        const packet = decodeOscPacket(msgBuf);
        const messages = flattenOscMessages(packet);
        for (const m of messages) {
          if (!m.args.length) continue;
          const first = m.args[0];
          const num =
            typeof first === 'number' ? first : typeof first === 'boolean' ? (first ? 1 : 0) : NaN;
          if (Number.isFinite(num)) {
            applyParameterUpdate(m.address, num, undefined, 'osc', null);
          }
        }
      } catch {}
    });

    oscSocket = sock;
    oscPort = sock.address().port;
    oscBindAddr = bindHost;
    stickyOscPort = oscPort;
  }

  function handleOscQueryHttp(req, res, subPath, query) {
    if (!oscQueryEnabled) {
      sendJson(res, 403, { error: 'OSCQuery is disabled' }, req);
      return;
    }
    const { name, controls } = getDeviceInfo();
    const displayHost =
      remoteBindAddr === '0.0.0.0' || remoteBindAddr === '::' ? pickLanIpv4() : remoteBindAddr;
    const oscIp = extractRequestHostIp(req) ?? displayHost;
    const doc = buildOscQueryDocument({
      name,
      controls,
      values: liveValues,
      oscIp,
      oscPort: oscEnabled ? oscPort : 0,
    });
    const resolved = resolveOscQueryRequest(doc, subPath, query);
    if (resolved == null) {
      sendJson(res, 404, { error: 'OSCQuery path not found' }, req);
      return;
    }
    sendJson(res, 200, resolved, req);
  }

  async function bindOscQueryServer(requestedPort, bindHost = '127.0.0.1', preferSticky = false) {
    closeOscQueryServer();
    const makeSrv = () =>
      createServer((req, res) => {
        const rawUrl = req.url || '/';
        const qIdx = rawUrl.indexOf('?');
        const pathPart = qIdx >= 0 ? rawUrl.slice(0, qIdx) : rawUrl;
        const queryPart = qIdx >= 0 ? rawUrl.slice(qIdx + 1) : '';
        handleOscQueryHttp(req, res, pathPart, queryPart);
      });
    const tryListen = (port) =>
      new Promise((resolveListen, rejectListen) => {
        const srv = makeSrv();
        srv.once('error', rejectListen);
        srv.listen(port, bindHost, () => {
          srv.removeListener('error', rejectListen);
          resolveListen(srv);
        });
      });

    let srv;
    if (requestedPort > 0) {
      try {
        srv = await tryListen(requestedPort);
      } catch (err) {
        if (preferSticky && err?.code === 'EADDRINUSE') {
          srv = await tryListen(0);
        } else {
          throw err;
        }
      }
    } else if (preferSticky && stickyOscQueryPort > 0) {
      try {
        srv = await tryListen(stickyOscQueryPort);
      } catch (err) {
        if (err?.code === 'EADDRINUSE') {
          srv = await tryListen(0);
        } else {
          throw err;
        }
      }
    } else {
      srv = await tryListen(0);
    }
    oscQueryServer = srv;
    oscQueryPort = srv.address().port;
    oscQueryBindAddr = bindHost;
    stickyOscQueryPort = oscQueryPort;
    oscQueryDedicated = true;
  }

  function handleUpgrade(req, socket, head) {
    if (closed) {
      socket.write('HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\n\r\n');
      socket.destroy();
      return;
    }
    let parsed;
    try {
      parsed = new URL(req.url || '/', 'http://127.0.0.1');
    } catch {
      socket.write('HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n');
      socket.destroy();
      return;
    }
    if (parsed.pathname !== '/__manifold/ws') {
      socket.write('HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n');
      socket.destroy();
      return;
    }
    if (!isActive()) {
      socket.write('HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\n\r\n');
      socket.destroy();
      return;
    }

    const roleParam = parsed.searchParams.get('role');
    const isLocalPeer = isLoopbackAddress(socket.remoteAddress);
    const role =
      roleParam === 'host' && isLocalPeer
        ? 'host'
        : roleParam === 'remote'
          ? 'remote'
          : isLocalPeer
            ? 'client'
            : 'remote';

    if ((role === 'remote' || !isLocalPeer) && !remoteUiEnabled) {
      socket.write('HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n');
      socket.destroy();
      return;
    }
    if (wsClients.size >= MAX_WS_CLIENTS) {
      socket.write('HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\n\r\n');
      socket.destroy();
      return;
    }

    const key = req.headers['sec-websocket-key'];
    const upgradeHeader = String(req.headers.upgrade ?? '').toLowerCase();
    if (!key || upgradeHeader !== 'websocket') {
      socket.write('HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n');
      socket.destroy();
      return;
    }

    const accept = createHash('sha1').update(`${key}${WS_MAGIC}`).digest('base64');
    socket.write(
      [
        'HTTP/1.1 101 Switching Protocols',
        'Upgrade: websocket',
        'Connection: Upgrade',
        `Sec-WebSocket-Accept: ${accept}`,
        '',
        '',
      ].join('\r\n'),
    );

    const client = createWsClient(socket, {
      role,
      isLocalPeer,
      onText: handleWsMessage,
      onClose: (c) => {
        if (wsClients.delete(c)) {
          if (c.role === 'host') {
            broadcastWs(
              {
                kind: 'host-status',
                hostConnected: countHostClients() > 0,
                hasFullUi: Boolean(resolveUpstreamAppTarget()),
              },
              { roleFilter: 'remote' },
            );
          }
          broadcastStatus();
        }
      },
    });
    wsClients.add(client);

    if (head && head.length > 0) {
      client._feed(head);
    }
    if (role === 'remote') {
      client.sendJson(buildSnapshotPayload());
      broadcastStatus();
    }
  }

  function proxyFullPluginUi(req, res, rawUrl) {
    const upstream = resolveUpstreamAppTarget();
    if (!upstream) return false;
    const qIdx = rawUrl.indexOf('?');
    const pathOnly = qIdx >= 0 ? rawUrl.slice(0, qIdx) : rawUrl;
    const queryPart = qIdx >= 0 ? rawUrl.slice(qIdx) : '';
    const normalizedAppPath =
      typeof upstream.appPath === 'string' &&
      upstream.appPath.startsWith('/') &&
      !upstream.appPath.startsWith('//')
        ? upstream.appPath
        : '/';
    if (
      (req.method === 'GET' || req.method === 'HEAD' || !req.method) &&
      pathOnly === '/' &&
      normalizedAppPath !== '/'
    ) {
      res.writeHead(302, {
        Location: normalizedAppPath + queryPart,
        'Cache-Control': 'no-store',
      });
      res.end();
      return true;
    }
    const targetPath = rawUrl;
    const upstreamOrigin = `http://${upstream.hostname}:${upstream.port}`;
    const proxyReq = httpRequest(
      {
        hostname: upstream.hostname,
        port: upstream.port,
        path: targetPath,
        method: req.method || 'GET',
        headers: {
          ...req.headers,
          host: `${upstream.hostname}:${upstream.port}`,
          'accept-encoding': 'identity',
        },
      },
      (proxyRes) => {
        const headers = { ...proxyRes.headers };
        if (typeof headers.location === 'string' && headers.location.startsWith(upstreamOrigin)) {
          headers.location = headers.location.slice(upstreamOrigin.length) || '/';
        }
        const ct = String(headers['content-type'] ?? '');
        if (ct.includes('text/html')) {
          const chunks = [];
          proxyRes.on('data', (c) => chunks.push(c));
          proxyRes.on('end', () => {
            const rawHtml = Buffer.concat(chunks).toString('utf8');
            const injected = injectHtmlBridge(
              rawHtml,
              renderFullUiRemoteBridgeScript('/__manifold/remote?mode=compact'),
            );
            delete headers['content-encoding'];
            delete headers['transfer-encoding'];
            headers['content-type'] = 'text/html; charset=utf-8';
            headers['cache-control'] = 'no-store';
            headers['content-length'] = Buffer.byteLength(injected);
            res.writeHead(proxyRes.statusCode || 200, headers);
            res.end(injected);
          });
        } else {
          res.writeHead(proxyRes.statusCode || 200, headers);
          proxyRes.pipe(res);
        }
      },
    );
    proxyReq.on('error', () => {
      if (!res.headersSent) {
        const { name } = getDeviceInfo();
        const html = renderRemoteTouchHtml(name);
        res.writeHead(200, {
          'Content-Type': 'text/html; charset=utf-8',
          'Cache-Control': 'no-store',
          'Content-Length': Buffer.byteLength(html),
        });
        res.end(html);
      }
    });
    if (req.method !== 'GET' && req.method !== 'HEAD') {
      req.pipe(proxyReq);
    } else {
      proxyReq.end();
    }
    return true;
  }

  async function bindRemoteServer(requestedPort, bindHost, preferSticky = false) {
    closeRemoteServer();
    const makeServer = () => {
      const srv = createServer((req, res) => {
        const rawUrl = req.url || '/';
        const qIdx = rawUrl.indexOf('?');
        const pathPart = qIdx >= 0 ? rawUrl.slice(0, qIdx) : rawUrl;
        const query = qIdx >= 0 ? rawUrl.slice(qIdx + 1) : '';
        const params = new URLSearchParams(query);
        if (pathPart === '/__manifold/oscquery' || pathPart.startsWith('/__manifold/oscquery/')) {
          const subPath = pathPart.slice('/__manifold/oscquery'.length) || '/';
          handleOscQueryHttp(req, res, subPath, query);
          return;
        }
        if (oscQueryEnabled && pathPart === '/' && params.has('HOST_INFO')) {
          handleOscQueryHttp(req, res, '/', query);
          return;
        }
        if (!remoteUiEnabled) {
          sendJson(res, 403, { error: 'Remote Touch UI is disabled' }, req);
          return;
        }
        if (pathPart === '/__manifold/remote' || pathPart === '/__manifold/remote/') {
          const upstream = resolveUpstreamAppTarget();
          if (params.get('mode') === 'full' && upstream) {
            const dest =
              typeof upstream.appPath === 'string' &&
              upstream.appPath.startsWith('/') &&
              !upstream.appPath.startsWith('//')
                ? upstream.appPath
                : '/';
            res.writeHead(302, { Location: dest, 'Cache-Control': 'no-store' });
            res.end();
            return;
          }
          const { name } = getDeviceInfo();
          const html = renderRemoteTouchHtml(name);
          res.writeHead(200, {
            'Content-Type': 'text/html; charset=utf-8',
            'Cache-Control': 'no-store',
            'Content-Length': Buffer.byteLength(html),
          });
          res.end(html);
          return;
        }
        if (pathPart === '/' && params.get('mode') === 'compact') {
          const { name } = getDeviceInfo();
          const html = renderRemoteTouchHtml(name);
          res.writeHead(200, {
            'Content-Type': 'text/html; charset=utf-8',
            'Cache-Control': 'no-store',
            'Content-Length': Buffer.byteLength(html),
          });
          res.end(html);
          return;
        }
        if (proxyFullPluginUi(req, res, rawUrl)) {
          return;
        }
        if (pathPart === '/') {
          const { name } = getDeviceInfo();
          const html = renderRemoteTouchHtml(name);
          res.writeHead(200, {
            'Content-Type': 'text/html; charset=utf-8',
            'Cache-Control': 'no-store',
            'Content-Length': Buffer.byteLength(html),
          });
          res.end(html);
          return;
        }
        res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
        res.end('Not Found');
      });
      srv.on('upgrade', handleUpgrade);
      return srv;
    };

    const tryListen = (port) =>
      new Promise((resolveListen, rejectListen) => {
        const srv = makeServer();
        srv.once('error', rejectListen);
        srv.listen(port, bindHost, () => {
          srv.removeListener('error', rejectListen);
          resolveListen(srv);
        });
      });

    let srv;
    if (requestedPort > 0) {
      try {
        srv = await tryListen(requestedPort);
      } catch (err) {
        if (preferSticky && err?.code === 'EADDRINUSE') {
          srv = await tryListen(0);
        } else {
          throw err;
        }
      }
    } else if (preferSticky) {
      try {
        srv = await tryListen(stickyRemotePort || DEFAULT_REMOTE_UI_PORT);
      } catch (err) {
        if (err?.code === 'EADDRINUSE') {
          srv = await tryListen(0);
        } else {
          throw err;
        }
      }
    } else {
      srv = await tryListen(0);
    }
    remoteServer = srv;
    remoteUiPort = srv.address().port;
    remoteServerBindAddr = bindHost;
    stickyRemotePort = remoteUiPort;
  }

  async function configure(config = {}) {
    if (closed) {
      throw new Error('Preview network bridge is closed');
    }
    if (!config || typeof config !== 'object' || Array.isArray(config)) {
      throw new TypeError('Network configuration must be an object');
    }

    lastError = null;

    if (typeof config.name === 'string' && config.name.trim()) {
      overrideDeviceName = config.name.trim();
    }
    if (config.controls !== undefined) {
      overrideControls = normalizeControlsList(config.controls);
    }
    if (Array.isArray(config.presets)) {
      overridePresets = normalizePresetsList(config.presets);
    }

    if (config.oscFeedbackTarget !== undefined) {
      oscFeedbackTarget = parseHostPortTarget(config.oscFeedbackTarget);
    }

    const nextAppPath =
      typeof config.upstreamAppPath === 'string' ? config.upstreamAppPath : config.appPath;
    if (
      typeof nextAppPath === 'string' &&
      nextAppPath.startsWith('/') &&
      !nextAppPath.startsWith('//')
    ) {
      remoteAppPath = nextAppPath;
    }
    const nextOrigin =
      typeof config.upstreamOrigin === 'string' ? config.upstreamOrigin : config.appOrigin;
    if (typeof nextOrigin === 'string' && nextOrigin.trim()) {
      remoteAppOrigin = nextOrigin.trim();
    }

    const hasServiceFlags =
      config.active !== undefined ||
      config.oscEnabled !== undefined ||
      config.oscQueryEnabled !== undefined ||
      config.remoteUiEnabled !== undefined ||
      config.mcpEnabled !== undefined;

    if (!hasServiceFlags) {
      return getStatus();
    }

    const disableAll = config.active === false;
    const nextOscEnabled = disableAll ? false : Boolean(config.oscEnabled);
    const nextOscQueryEnabled = disableAll ? false : Boolean(config.oscQueryEnabled);
    const nextRemoteUiEnabled = disableAll ? false : Boolean(config.remoteUiEnabled);
    const nextMcpEnabled = disableAll ? false : Boolean(config.mcpEnabled);

    const reqOscPort = config.oscPort == null ? 0 : Number(config.oscPort);
    if (!Number.isInteger(reqOscPort) || reqOscPort < 0 || reqOscPort > 65535) {
      throw new RangeError(`Invalid oscPort: ${config.oscPort}`);
    }

    const hasExplicitOscQueryPort =
      config.oscQueryPort !== undefined && config.oscQueryPort !== null;
    const reqOscQueryPort = hasExplicitOscQueryPort ? Number(config.oscQueryPort) : 0;
    if (
      hasExplicitOscQueryPort &&
      (!Number.isInteger(reqOscQueryPort) || reqOscQueryPort < 0 || reqOscQueryPort > 65535)
    ) {
      throw new RangeError(`Invalid oscQueryPort: ${config.oscQueryPort}`);
    }

    const nextBindAddr =
      typeof config.remoteBindAddr === 'string' && config.remoteBindAddr.trim()
        ? config.remoteBindAddr.trim()
        : '127.0.0.1';
    const hasExplicitRemotePort = config.remoteUiPort !== undefined && config.remoteUiPort !== null;
    const reqRemotePort = hasExplicitRemotePort ? Number(config.remoteUiPort) : 0;
    if (
      hasExplicitRemotePort &&
      (!Number.isInteger(reqRemotePort) || reqRemotePort < 0 || reqRemotePort > 65535)
    ) {
      throw new RangeError(`Invalid remoteUiPort: ${config.remoteUiPort}`);
    }

    // 1. Configure UDP OSC listener (sticky & reusable across Remote/OSCQuery toggles)
    if (nextOscEnabled) {
      const oscBindHost = isLoopbackAddress(nextBindAddr) ? '127.0.0.1' : nextBindAddr;
      const shouldReuse =
        oscSocket &&
        oscEnabled &&
        oscBindAddr === oscBindHost &&
        (reqOscPort === 0 || reqOscPort === oscPort);
      if (!shouldReuse) {
        const targetPort = reqOscPort > 0 ? reqOscPort : stickyOscPort;
        await bindOscSocket(targetPort, oscBindHost, reqOscPort === 0);
      }
      oscEnabled = true;
    } else {
      closeOscSocket();
      oscEnabled = false;
    }

    // Optional feedback-only UDP sender when feedback target is set without inbound OSC
    if (oscFeedbackTarget && !oscSocket && (nextOscQueryEnabled || nextRemoteUiEnabled)) {
      if (!oscFeedbackSocket) {
        oscFeedbackSocket = createSocket('udp4');
      }
    } else {
      closeFeedbackSocket();
    }

    // 2. Configure OSCQuery (reusable & sticky port; shares :4780 when Remote Touch is on and no explicit oscQueryPort is set)
    const oscQueryBindHost = isLoopbackAddress(nextBindAddr) ? '127.0.0.1' : nextBindAddr;
    if (nextOscQueryEnabled) {
      oscQueryEnabled = true;
      const needsDedicatedOscQuery =
        hasExplicitOscQueryPort || (!isLoopbackAddress(nextBindAddr) && !nextRemoteUiEnabled);
      if (needsDedicatedOscQuery) {
        const shouldReuseOscQuery =
          oscQueryServer &&
          oscQueryDedicated &&
          oscQueryPort > 0 &&
          oscQueryBindAddr === oscQueryBindHost &&
          (reqOscQueryPort === 0 || reqOscQueryPort === oscQueryPort);
        if (!shouldReuseOscQuery) {
          const targetPort = reqOscQueryPort > 0 ? reqOscQueryPort : stickyOscQueryPort;
          await bindOscQueryServer(targetPort, oscQueryBindHost, reqOscQueryPort === 0);
        }
      } else {
        closeOscQueryServer();
      }
    } else {
      oscQueryEnabled = false;
      closeOscQueryServer();
    }

    // 3. Configure Remote Touch UI
    remoteBindAddr = nextBindAddr;
    if (nextRemoteUiEnabled) {
      remoteUiEnabled = true;
      const needsSeparateRemoteServer =
        !isLoopbackAddress(remoteBindAddr) ||
        (hasExplicitRemotePort && reqRemotePort !== getPreviewPort());
      if (needsSeparateRemoteServer) {
        const targetPort = reqRemotePort > 0 ? reqRemotePort : stickyRemotePort;
        const preferSticky = reqRemotePort === 0;
        const alreadyBoundSame =
          remoteServer &&
          remoteUiPort > 0 &&
          remoteServerBindAddr === remoteBindAddr &&
          (reqRemotePort === 0 || reqRemotePort === remoteUiPort);
        if (!alreadyBoundSame) {
          await bindRemoteServer(targetPort, remoteBindAddr, preferSticky);
        }
      } else {
        closeRemoteServer();
      }
    } else {
      remoteUiEnabled = false;
      closeRemoteServer();
      closeAllWsClients((c) => c.role === 'remote');
    }

    // 4. Configure opt-in Per-Plugin MCP server (`POST /mcp`)
    const nextMcpBindAddr =
      typeof config.mcpBindAddr === 'string' && config.mcpBindAddr.trim()
        ? config.mcpBindAddr.trim()
        : '127.0.0.1';
    const reqMcpPort = config.mcpPort == null ? 0 : Number(config.mcpPort);
    if (!Number.isInteger(reqMcpPort) || reqMcpPort < 0 || reqMcpPort > 65535) {
      throw new RangeError(`Invalid mcpPort: ${config.mcpPort}`);
    }
    mcpBindAddr = nextMcpBindAddr;
    if (nextMcpEnabled) {
      mcpEnabled = true;
      if (!isLoopbackAddress(mcpBindAddr) && !mcpToken) {
        mcpToken = generateMcpToken();
      }
      const alreadyBound =
        mcpServer &&
        mcpPort > 0 &&
        mcpServerBindAddr === mcpBindAddr &&
        (reqMcpPort === 0 || reqMcpPort === mcpPort);
      if (!alreadyBound) {
        await bindMcpServer(reqMcpPort, mcpBindAddr);
      }
    } else {
      mcpEnabled = false;
      closeMcpServer();
    }

    if (!isActive()) {
      closeAllWsClients();
      if (sessionRegistered) {
        deregisterSessionInstance(sessionInstanceId);
        sessionRegistered = false;
      }
    } else {
      broadcastStatus();
      const st = getStatus();
      const meta = typeof getDeviceMetadata === 'function' ? (getDeviceMetadata() ?? {}) : {};
      const pluginName = meta.name || meta.title || 'Manifold Preview';
      const productId = meta.id || meta.productId || '';
      registerSessionInstance({
        instanceId: sessionInstanceId,
        pid: process.pid,
        kind: 'browser',
        pluginName,
        productId,
        label:
          typeof config.label === 'string' && config.label.trim()
            ? config.label.trim()
            : pluginName,
        bindAddr: remoteBindAddr || '127.0.0.1',
        oscPort: st.oscPort ?? 0,
        oscQueryUrl: st.oscQueryUrl ?? null,
        remoteUiUrl: st.remoteFullUiUrl ?? st.remoteUiUrl ?? null,
        remoteWsUrl: st.remoteWsUrl ?? null,
        mcpUrl: st.mcpUrl ?? null,
        hasFullUi: Boolean(st.hasFullUi),
        paramCount: st.paramCount ?? 0,
      });
      sessionRegistered = true;
    }

    return getStatus();
  }

  function handleRequest(req, res) {
    const rawUrl = req.url || '/';
    const qIdx = rawUrl.indexOf('?');
    const rawPath = qIdx >= 0 ? rawUrl.slice(0, qIdx) : rawUrl;
    const query = qIdx >= 0 ? rawUrl.slice(qIdx + 1) : '';

    let urlPath;
    try {
      urlPath = decodeURIComponent(rawPath);
    } catch {
      return false;
    }

    if (urlPath === '/__manifold/network/status') {
      if (!isLoopbackAddress(req.headers.host) || !isLoopbackOrigin(req.headers.origin)) {
        sendJson(res, 403, { error: 'Forbidden' }, req);
        return true;
      }
      if (req.method === 'OPTIONS') {
        res.writeHead(204, {
          ...(req.headers.origin ? { 'Access-Control-Allow-Origin': req.headers.origin } : {}),
          'Access-Control-Allow-Methods': 'GET, POST, OPTIONS',
          'Access-Control-Allow-Headers': 'Content-Type',
        });
        res.end();
        return true;
      }
      if (req.method !== 'GET') {
        sendJson(res, 405, { error: 'Method Not Allowed' }, req);
        return true;
      }
      sendJson(res, 200, getStatus(), req);
      return true;
    }

    if (urlPath === '/__manifold/network/configure') {
      if (!isLoopbackAddress(req.headers.host) || !isLoopbackOrigin(req.headers.origin)) {
        sendJson(res, 403, { error: 'Forbidden' }, req);
        return true;
      }
      if (req.method === 'OPTIONS') {
        res.writeHead(204, {
          ...(req.headers.origin ? { 'Access-Control-Allow-Origin': req.headers.origin } : {}),
          'Access-Control-Allow-Methods': 'GET, POST, OPTIONS',
          'Access-Control-Allow-Headers': 'Content-Type',
        });
        res.end();
        return true;
      }
      if (req.method !== 'POST') {
        sendJson(res, 405, { error: 'Method Not Allowed' }, req);
        return true;
      }
      readJsonBody(req)
        .then((body) => configure(body))
        .then((status) => sendJson(res, 200, status, req))
        .catch((err) => {
          lastError = err?.message ?? String(err);
          sendJson(res, 400, { ...getStatus(), error: lastError }, req);
        });
      return true;
    }

    if (urlPath === '/__manifold/oscquery' || urlPath.startsWith('/__manifold/oscquery/')) {
      const subPath =
        urlPath === '/__manifold/oscquery' ? '/' : urlPath.slice('/__manifold/oscquery'.length);
      handleOscQueryHttp(req, res, subPath, query);
      return true;
    }

    if (urlPath === '/__manifold/remote' || urlPath === '/__manifold/remote/') {
      if (!remoteUiEnabled) {
        sendJson(res, 403, { error: 'Remote Touch UI is disabled' }, req);
        return true;
      }
      const { name } = getDeviceInfo();
      const html = renderRemoteTouchHtml(name);
      res.writeHead(200, {
        'Content-Type': 'text/html; charset=utf-8',
        'Cache-Control': 'no-store',
        'Content-Length': Buffer.byteLength(html),
      });
      res.end(html);
      return true;
    }

    if (urlPath === '/__manifold/mcp' || urlPath === '/mcp') {
      handleMcpHttp(req, res);
      return true;
    }

    return false;
  }

  // Attach request interceptor before any existing request listeners so bridge routes
  // never collide with the preview server's static/404 handler.
  const previousRequestListeners = server.listeners('request').slice();
  server.removeAllListeners('request');
  const dispatchRequest = (req, res) => {
    if (handleRequest(req, res)) return;
    if (previousRequestListeners.length === 0) {
      res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
      res.end('Not Found');
      return;
    }
    for (const fn of previousRequestListeners) {
      fn.call(server, req, res);
    }
  };
  server.on('request', dispatchRequest);
  server.on('upgrade', handleUpgrade);

  function close() {
    if (closed) return;
    closed = true;
    oscEnabled = false;
    oscQueryEnabled = false;
    remoteUiEnabled = false;
    mcpEnabled = false;
    closeOscSocket();
    closeFeedbackSocket();
    closeOscQueryServer();
    closeRemoteServer();
    closeMcpServer();
    if (sessionRegistered) {
      deregisterSessionInstance(sessionInstanceId);
      sessionRegistered = false;
    }
    closeAllWsClients();
    server.removeListener('upgrade', handleUpgrade);
    server.removeListener('request', dispatchRequest);
    for (const fn of previousRequestListeners) {
      server.on('request', fn);
    }
  }

  return {
    getStatus,
    configure,
    handleRequest,
    close,
  };
}
