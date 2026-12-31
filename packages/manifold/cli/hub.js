// Single-port Manifold Session Hub (`manifold hub`):
// - Watches `~/.cache/manifold/instances.json` (`MANIFOLD_SESSION_REGISTRY_PATH` override)
// - Serves `GET /api/instances` and `WS /ws/session` live instance + telemetry stream
// - Reverse-proxies `GET /i/<instanceId>/...` (injecting `window.__MANIFOLD_SESSION_HUB__`)
//   and `WS /i/<instanceId>/ws` over ONE sticky port (default `:4780`)
// - Serves Aggregated OSCQuery (`GET /?HOST_INFO` + `GET /<slug>/*`) across all live instances
// - Announces `_oscjson._tcp.local.` + `_manifold._tcp.local.` over MIT-clean mDNS
// - Optionally serves a static Multi-Plugin Deck UI (`--deck-dir <path>`) at `/` and `/deck`

import { createHash } from 'node:crypto';
import { existsSync, statSync, watch } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { createServer, request as httpRequest } from 'node:http';
import { connect as netConnect } from 'node:net';
import { hostname } from 'node:os';
import { dirname, extname, join, normalize, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { startMdnsResponder } from './mdns.js';
import { resolveOscQueryRequest } from './preview-osc.js';
import {
  collectReachableIpv4s,
  createWsClient,
  extractRequestHostIp,
  injectHtmlBridge,
  pickLanIpv4,
} from './preview-remote-ui.js';
import { listSessionInstances, resolveSessionRegistryPath } from './session-registry.js';

const WS_MAGIC = '258EAFA5-E914-47DA-95CA-C5AB0DC85B11';
const DEFAULT_HUB_PORT = 4780;
const MAX_SESSION_CLIENTS = 64;
const MANIFOLD_PKG_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');

const MIME_BY_EXT = Object.freeze({
  '.html': 'text/html; charset=utf-8',
  '.htm': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.webp': 'image/webp',
  '.woff2': 'font/woff2',
  '.woff': 'font/woff',
  '.wasm': 'application/wasm',
  '.ico': 'image/x-icon',
});

function toBaseSlug(name) {
  return (
    String(name ?? 'manifold')
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '_')
      .replace(/^_+|_+$/g, '') || 'manifold'
  );
}

/** Assign stable `<slug>_<n>` OSC prefixes and proxy paths to live session instances. */
export function decorateSessionInstances(rawInstances, prevSlugById = new Map()) {
  const used = new Set();
  const nextSlugById = new Map();
  const decorated = [];

  // Pass 1: preserve existing slugs for still-live instances so OSC paths never jump.
  for (const inst of rawInstances) {
    const prev = prevSlugById.get(inst.instanceId);
    if (prev && !used.has(prev)) {
      used.add(prev);
      nextSlugById.set(inst.instanceId, prev);
    }
  }

  // Pass 2: assign deterministic `<base>_<n>` to newly arrived instances.
  for (const inst of rawInstances) {
    let slug = nextSlugById.get(inst.instanceId);
    if (!slug) {
      const base = toBaseSlug(inst.label || inst.pluginName || inst.instanceId);
      let n = 1;
      while (used.has(`${base}_${n}`)) n += 1;
      slug = `${base}_${n}`;
      used.add(slug);
      nextSlugById.set(inst.instanceId, slug);
    }
    decorated.push({
      ...inst,
      slug,
      oscPrefix: `/${slug}`,
      proxyPath: `/i/${encodeURIComponent(inst.instanceId)}`,
      proxyWsPath: `/i/${encodeURIComponent(inst.instanceId)}/ws`,
    });
  }

  return { instances: decorated, slugById: nextSlugById };
}

function injectSessionHubScriptFirst(html, script) {
  const headOpen = /<head\b[^>]*>/i;
  if (headOpen.test(html)) {
    return html.replace(headOpen, (m) => `${m}${script}`);
  }
  const htmlOpen = /<html\b[^>]*>/i;
  if (htmlOpen.test(html)) {
    return html.replace(htmlOpen, (m) => `${m}${script}`);
  }
  return injectHtmlBridge(html, script);
}

function renderSessionHubScript(instanceId) {
  const encodedId = encodeURIComponent(instanceId);
  const payload = {
    instanceId,
    basePath: `/i/${encodedId}`,
    wsPath: `/i/${encodedId}/ws`,
    sessionWsPath: '/ws/session',
    deckUrl: '/deck',
  };
  return `<script>window.__MANIFOLD_SESSION_HUB__=${JSON.stringify(payload)};</script>`;
}

function prefixOscQueryNode(node, prefix) {
  if (!node || typeof node !== 'object') return node;
  const copy = { ...node };
  if (typeof copy.FULL_PATH === 'string') {
    copy.FULL_PATH = copy.FULL_PATH === '/' ? prefix : `${prefix}${copy.FULL_PATH}`;
  }
  if (copy.CONTENTS && typeof copy.CONTENTS === 'object') {
    const nextContents = {};
    for (const [k, child] of Object.entries(copy.CONTENTS)) {
      nextContents[k] = prefixOscQueryNode(child, prefix);
    }
    copy.CONTENTS = nextContents;
  }
  return copy;
}

async function fetchJsonWithTimeout(url, timeoutMs = 800) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  timer.unref?.();
  try {
    const res = await fetch(url, { signal: controller.signal });
    if (!res.ok) return null;
    return await res.json();
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

function isOscQueryRequest(req, parsedUrl) {
  const q = parsedUrl.searchParams;
  if (
    q.has('HOST_INFO') ||
    q.has('VALUE') ||
    q.has('RANGE') ||
    q.has('DESCRIPTION') ||
    q.has('TYPE') ||
    q.has('ACCESS') ||
    q.has('UNIT')
  ) {
    return true;
  }
  const accept = String(req.headers.accept ?? '');
  return accept.includes('application/json') && !accept.includes('text/html');
}

function sendJson(res, status, payload) {
  const body = JSON.stringify(payload);
  res.writeHead(status, {
    'Content-Type': 'application/json; charset=utf-8',
    'Cache-Control': 'no-store',
    'Access-Control-Allow-Origin': '*',
    'Content-Length': Buffer.byteLength(body),
  });
  res.end(body);
}

function renderDefaultLandingHtml(hubPort, urls, instances) {
  const rows = instances.length
    ? instances
        .map(
          (i) =>
            `<li><a href="${i.proxyPath}/">${i.label}</a> <code>${i.pluginName}</code> (${i.paramCount} params, OSC <code>${i.oscPrefix}/*</code>)</li>`,
        )
        .join('\n')
    : '<li>No live Manifold instances registered yet. Enable Network / Remote Touch in any plugin or run <code>manifold preview</code>.</li>';
  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Manifold Session Hub :${hubPort}</title>
  <style>
    body { margin: 0; padding: 24px; background: #101318; color: #e8eef7; font-family: system-ui, sans-serif; }
    a { color: #4ce0ff; }
    code { background: #1b2230; padding: 2px 6px; border-radius: 2px; }
    ul { line-height: 1.8; }
  </style>
</head>
<body>
  <h2>Manifold Session Hub (:${hubPort})</h2>
  <p>Reachable URLs: ${urls.map((u) => `<code>${u}</code>`).join(' ')}</p>
  <p>API: <a href="/api/instances">/api/instances</a> &middot; OSCQuery: <a href="/?HOST_INFO">/?HOST_INFO</a></p>
  <h3>Live Instances (${instances.length})</h3>
  <ul>${rows}</ul>
</body>
</html>`;
}

function proxyHttpToInstance(req, res, instance, restPath, rawQuery) {
  if (!instance.remoteUiUrl) {
    sendJson(res, 502, {
      ok: false,
      error: `Instance "${instance.instanceId}" does not expose a Remote UI URL`,
    });
    return;
  }
  let upstream;
  try {
    upstream = new URL(instance.remoteUiUrl);
  } catch {
    sendJson(res, 502, { ok: false, error: 'Invalid upstream remoteUiUrl' });
    return;
  }

  // Merge upstream query params (e.g. session token) with incoming query params.
  const mergedParams = new URLSearchParams(upstream.searchParams);
  if (rawQuery) {
    const incoming = new URLSearchParams(rawQuery);
    for (const [k, v] of incoming.entries()) {
      mergedParams.set(k, v);
    }
  }
  const basePath = upstream.pathname.replace(/\/+$/, '');
  const cleanRest = restPath.startsWith('/') ? restPath : `/${restPath}`;
  const targetPathOnly =
    basePath && basePath !== '/'
      ? cleanRest === '/'
        ? `${basePath}/`
        : `${basePath}${cleanRest}`
      : cleanRest;
  const qs = mergedParams.toString();
  const targetPath = qs ? `${targetPathOnly}?${qs}` : targetPathOnly;

  const headers = { ...req.headers };
  delete headers['accept-encoding'];
  headers.host = upstream.host;
  headers['x-forwarded-host'] = req.headers.host ?? '';
  headers['x-forwarded-prefix'] = `/i/${encodeURIComponent(instance.instanceId)}`;

  const upstreamReq = httpRequest(
    {
      protocol: upstream.protocol,
      hostname: upstream.hostname,
      port: upstream.port || (upstream.protocol === 'https:' ? 443 : 80),
      method: req.method,
      path: targetPath,
      headers,
    },
    (upstreamRes) => {
      const contentType = String(upstreamRes.headers['content-type'] ?? '').toLowerCase();
      const isHtml = contentType.includes('text/html');
      const status = upstreamRes.statusCode ?? 200;

      // Rewrite relative Location redirects to stay under /i/<instanceId>
      const outHeaders = { ...upstreamRes.headers };
      if (typeof outHeaders.location === 'string' && outHeaders.location.startsWith('/')) {
        const prefix = `/i/${encodeURIComponent(instance.instanceId)}`;
        if (!outHeaders.location.startsWith(prefix)) {
          outHeaders.location = `${prefix}${outHeaders.location}`;
        }
      }

      if (!isHtml) {
        res.writeHead(status, outHeaders);
        upstreamRes.pipe(res);
        return;
      }

      const chunks = [];
      upstreamRes.on('data', (chunk) => chunks.push(chunk));
      upstreamRes.on('end', () => {
        const rawHtml = Buffer.concat(chunks).toString('utf8');
        const injected = injectSessionHubScriptFirst(
          rawHtml,
          renderSessionHubScript(instance.instanceId),
        );
        const body = Buffer.from(injected, 'utf8');
        delete outHeaders['content-length'];
        delete outHeaders['transfer-encoding'];
        outHeaders['content-length'] = body.length;
        outHeaders['cache-control'] = 'no-store';
        res.writeHead(status, outHeaders);
        res.end(body);
      });
    },
  );

  upstreamReq.on('error', (err) => {
    if (!res.headersSent) {
      sendJson(res, 502, {
        ok: false,
        error: `Upstream instance unreachable: ${err?.message ?? String(err)}`,
      });
    } else {
      try {
        res.end();
      } catch {}
    }
  });

  req.pipe(upstreamReq);
}

function tunnelWsToInstance(req, clientSocket, head, instance, rawQuery) {
  if (!instance.remoteWsUrl) {
    clientSocket.write('HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n');
    clientSocket.destroy();
    return;
  }
  let upstream;
  try {
    upstream = new URL(instance.remoteWsUrl);
  } catch {
    clientSocket.write('HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n');
    clientSocket.destroy();
    return;
  }

  const mergedParams = new URLSearchParams(upstream.searchParams);
  if (rawQuery) {
    const incoming = new URLSearchParams(rawQuery);
    for (const [k, v] of incoming.entries()) {
      mergedParams.set(k, v);
    }
  }
  const basePath = upstream.pathname || '/';
  const qs = mergedParams.toString();
  const targetPath = qs ? `${basePath}?${qs}` : basePath;
  const port = Number(upstream.port) || (upstream.protocol === 'wss:' ? 443 : 80);

  const upstreamSocket = netConnect({ host: upstream.hostname, port });
  let tornDown = false;
  const teardown = () => {
    if (tornDown) return;
    tornDown = true;
    try {
      clientSocket.destroy();
    } catch {}
    try {
      upstreamSocket.destroy();
    } catch {}
  };

  upstreamSocket.on('error', teardown);
  clientSocket.on('error', teardown);
  upstreamSocket.on('close', teardown);
  clientSocket.on('close', teardown);

  upstreamSocket.on('connect', () => {
    const lines = [`GET ${targetPath} HTTP/1.1`, `Host: ${upstream.host}`];
    for (const [k, v] of Object.entries(req.headers)) {
      const lower = k.toLowerCase();
      if (lower === 'host' || v === undefined) continue;
      if (Array.isArray(v)) {
        for (const item of v) lines.push(`${k}: ${item}`);
      } else {
        lines.push(`${k}: ${v}`);
      }
    }
    lines.push('', '');
    upstreamSocket.write(lines.join('\r\n'));
    if (head && head.length > 0) upstreamSocket.write(head);
    upstreamSocket.pipe(clientSocket);
    clientSocket.pipe(upstreamSocket);
  });
}

async function serveDeckFile(res, deckDir, relPath, { spaFallback = true } = {}) {
  const root = resolve(deckDir);
  const cleanRel = normalize(relPath.replace(/^\/+/, '')).replace(/^(\.\.(\/|\\|$))+/, '');
  let target = resolve(root, cleanRel || (spaFallback ? 'index.html' : ''));
  if (target !== root && !target.startsWith(root + sep)) {
    sendJson(res, 403, { ok: false, error: 'Forbidden' });
    return;
  }
  if (existsSync(target) && statSync(target).isDirectory()) {
    target = join(target, 'index.html');
  }
  if (!existsSync(target)) {
    // SPA fallback to index.html for client-side routes without file extensions.
    if (spaFallback && !extname(target) && existsSync(join(root, 'index.html'))) {
      target = join(root, 'index.html');
    } else {
      sendJson(res, 404, { ok: false, error: 'Not found' });
      return;
    }
  }
  try {
    const body = await readFile(target);
    const mime = MIME_BY_EXT[extname(target).toLowerCase()] ?? 'application/octet-stream';
    res.writeHead(200, {
      'Content-Type': mime,
      'Cache-Control': 'no-cache',
      'Content-Length': body.length,
    });
    res.end(body);
  } catch (err) {
    sendJson(res, 500, { ok: false, error: err?.message ?? 'Read error' });
  }
}

/**
 * Start the single-port Manifold Session Hub HTTP/WS multiplexer + Aggregated OSCQuery + mDNS.
 */
export async function startSessionHub({
  port = DEFAULT_HUB_PORT,
  bindAddr = '0.0.0.0',
  registryPath = resolveSessionRegistryPath(),
  deckDir = null,
  mdns = true,
  pollMs = 500,
} = {}) {
  let closed = false;
  let slugById = new Map();
  let currentInstances = [];
  let lastSnapshotKey = '';
  const sessionClients = new Set();

  function refreshInstances(broadcast = true) {
    const raw = listSessionInstances(registryPath);
    const result = decorateSessionInstances(raw, slugById);
    slugById = result.slugById;
    currentInstances = result.instances;
    const key = JSON.stringify(currentInstances);
    if (key !== lastSnapshotKey) {
      lastSnapshotKey = key;
      if (broadcast && sessionClients.size > 0) {
        const msg = { kind: 'instances', instances: currentInstances };
        for (const client of sessionClients) {
          client.sendJson(msg);
        }
      }
      return true;
    }
    return false;
  }

  refreshInstances(false);

  async function buildAggregatedOscQuery(req) {
    const hostIp = extractRequestHostIp(req) || pickLanIpv4() || '127.0.0.1';
    const contents = {};
    await Promise.all(
      currentInstances.map(async (inst) => {
        if (inst.oscQueryUrl) {
          const doc = await fetchJsonWithTimeout(inst.oscQueryUrl, 800);
          if (doc && typeof doc === 'object') {
            const sub = prefixOscQueryNode(doc, inst.oscPrefix);
            delete sub.HOST_INFO;
            sub.DESCRIPTION = inst.label || inst.pluginName;
            contents[inst.slug] = sub;
            return;
          }
        }
        contents[inst.slug] = {
          FULL_PATH: inst.oscPrefix,
          DESCRIPTION: inst.label || inst.pluginName,
          CONTENTS: {},
        };
      }),
    );

    return {
      HOST_INFO: {
        NAME: 'Manifold Session Hub',
        OSC_IP: hostIp,
        OSC_PORT: currentInstances.find((i) => i.oscPort > 0)?.oscPort ?? 0,
        OSC_TRANSPORT: 'UDP',
        EXTENSIONS: {
          ACCESS: true,
          VALUE: true,
          RANGE: true,
          DESCRIPTION: true,
          UNIT: true,
        },
      },
      FULL_PATH: '/',
      DESCRIPTION: 'Manifold Session Hub (Aggregated OSCQuery)',
      CONTENTS: contents,
    };
  }

  let hubPort = port;
  const getReachableUrls = () => {
    const ips = collectReachableIpv4s(bindAddr);
    return ips.map((ip) => `http://${ip}:${hubPort}`);
  };

  const server = createServer(async (req, res) => {
    try {
      const parsed = new URL(req.url || '/', `http://${req.headers.host || '127.0.0.1'}`);
      const pathname = parsed.pathname;
      const rawQuery = parsed.search ? parsed.search.slice(1) : '';

      if (req.method === 'OPTIONS') {
        res.writeHead(204, {
          'Access-Control-Allow-Origin': '*',
          'Access-Control-Allow-Methods': 'GET, POST, OPTIONS',
          'Access-Control-Allow-Headers': 'Content-Type',
        });
        res.end();
        return;
      }

      if (pathname === '/api/instances') {
        refreshInstances(false);
        sendJson(res, 200, {
          ok: true,
          hubPort,
          bindAddr,
          urls: getReachableUrls(),
          instances: currentInstances,
        });
        return;
      }

      // Serve canonical `@shamanicarts/manifold` runtime/UI assets at `/__manifold/*`
      // for `--deck-dir` apps and proxied browser plugins (path-jailed to package root).
      if (pathname.startsWith('/__manifold/')) {
        let rawSub;
        try {
          rawSub = decodeURIComponent(pathname.slice('/__manifold/'.length));
        } catch {
          sendJson(res, 400, { ok: false, error: 'Bad path encoding' });
          return;
        }
        if (rawSub.includes('..') || rawSub.includes('\0')) {
          sendJson(res, 403, { ok: false, error: 'Forbidden' });
          return;
        }
        await serveDeckFile(res, MANIFOLD_PKG_ROOT, rawSub, { spaFallback: false });
        return;
      }

      // Proxy /i/<instanceId> and /i/<instanceId>/...
      if (pathname.startsWith('/i/')) {
        const tail = pathname.slice(3);
        const slashIdx = tail.indexOf('/');
        const encodedId = slashIdx === -1 ? tail : tail.slice(0, slashIdx);
        const instanceId = decodeURIComponent(encodedId);
        const restPath = slashIdx === -1 ? '' : tail.slice(slashIdx);

        if (slashIdx === -1) {
          const loc = `/i/${encodedId}/${rawQuery ? `?${rawQuery}` : ''}`;
          res.writeHead(302, { Location: loc });
          res.end();
          return;
        }

        refreshInstances(false);
        const inst = currentInstances.find((i) => i.instanceId === instanceId);
        if (!inst) {
          sendJson(res, 404, { ok: false, error: `Unknown live instance "${instanceId}"` });
          return;
        }
        proxyHttpToInstance(req, res, inst, restPath || '/', rawQuery);
        return;
      }

      // Deck UI routes (`/deck` or `/` when `--deck-dir` is set and not an OSCQuery request)
      if (deckDir && (pathname === '/deck' || pathname.startsWith('/deck/'))) {
        const sub = pathname === '/deck' ? '' : pathname.slice('/deck/'.length);
        await serveDeckFile(res, deckDir, sub);
        return;
      }

      // Aggregated OSCQuery on `/?HOST_INFO` or `/<slug>/*`
      if (pathname === '/' && isOscQueryRequest(req, parsed)) {
        refreshInstances(false);
        const doc = await buildAggregatedOscQuery(req);
        const resolved = resolveOscQueryRequest(doc, '/', rawQuery);
        sendJson(res, resolved == null ? 404 : 200, resolved ?? { error: 'Not found' });
        return;
      }

      // Check if pathname matches a live instance OSCQuery slug (`/<slug>` or `/<slug>/...`)
      const firstSeg = pathname.slice(1).split('/')[0];
      if (firstSeg && currentInstances.some((i) => i.slug === firstSeg)) {
        refreshInstances(false);
        const doc = await buildAggregatedOscQuery(req);
        const resolved = resolveOscQueryRequest(doc, pathname, rawQuery);
        sendJson(res, resolved == null ? 404 : 200, resolved ?? { error: 'Not found' });
        return;
      }

      if (deckDir) {
        await serveDeckFile(res, deckDir, pathname);
        return;
      }

      if (pathname === '/') {
        refreshInstances(false);
        const html = renderDefaultLandingHtml(hubPort, getReachableUrls(), currentInstances);
        res.writeHead(200, {
          'Content-Type': 'text/html; charset=utf-8',
          'Cache-Control': 'no-store',
          'Content-Length': Buffer.byteLength(html),
        });
        res.end(html);
        return;
      }

      sendJson(res, 404, { ok: false, error: 'Not found' });
    } catch (err) {
      if (!res.headersSent) {
        sendJson(res, 500, { ok: false, error: err?.message ?? 'Internal Hub error' });
      }
    }
  });

  server.on('upgrade', (req, socket, head) => {
    const parsed = new URL(req.url || '/', `http://${req.headers.host || '127.0.0.1'}`);
    const pathname = parsed.pathname;
    const rawQuery = parsed.search ? parsed.search.slice(1) : '';

    // 1. Live session discovery & telemetry stream: WS /ws/session
    if (pathname === '/ws/session') {
      if (sessionClients.size >= MAX_SESSION_CLIENTS) {
        socket.write('HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\n\r\n');
        socket.destroy();
        return;
      }
      const key = req.headers['sec-websocket-key'];
      if (typeof key !== 'string' || !key.trim()) {
        socket.write('HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n');
        socket.destroy();
        return;
      }
      const accept = createHash('sha1')
        .update(key.trim() + WS_MAGIC)
        .digest('base64');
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

      let client;
      client = createWsClient(socket, {
        role: 'session',
        isLocalPeer: true,
        onText(_wsClient, text) {
          let msg;
          try {
            msg = JSON.parse(text);
          } catch {
            return;
          }
          if (msg?.kind === 'telemetry' && typeof msg.instanceId === 'string') {
            for (const peer of sessionClients) {
              if (peer !== client) peer.sendJson(msg);
            }
          } else if (msg?.kind === 'refresh') {
            refreshInstances(false);
            client.sendJson({ kind: 'instances', instances: currentInstances });
          }
        },
        onClose() {
          sessionClients.delete(client);
        },
      });
      sessionClients.add(client);
      refreshInstances(false);
      client.sendJson({ kind: 'instances', instances: currentInstances });
      return;
    }

    // 2. Transparent per-instance WebSocket proxy: WS /i/<instanceId>/ws
    const wsMatch = pathname.match(/^\/i\/([^/]+)\/ws$/);
    if (wsMatch) {
      const instanceId = decodeURIComponent(wsMatch[1]);
      refreshInstances(false);
      const inst = currentInstances.find((i) => i.instanceId === instanceId);
      if (!inst) {
        socket.write('HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n');
        socket.destroy();
        return;
      }
      tunnelWsToInstance(req, socket, head, inst, rawQuery);
      return;
    }

    socket.write('HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n');
    socket.destroy();
  });

  await new Promise((resolveListen, rejectListen) => {
    server.once('error', rejectListen);
    server.listen(port, bindAddr, () => {
      server.removeListener('error', rejectListen);
      resolveListen();
    });
  });

  const addr = server.address();
  hubPort = typeof addr === 'object' && addr ? addr.port : port;

  // Watch registry directory + fallback interval poll for cross-platform reliability.
  let watcher = null;
  try {
    const regDir = dirname(resolve(registryPath));
    if (existsSync(regDir)) {
      watcher = watch(regDir, { persistent: false }, () => {
        if (!closed) refreshInstances(true);
      });
      watcher.on('error', () => {});
    }
  } catch {}
  const pollTimer = setInterval(
    () => {
      if (!closed) refreshInstances(true);
    },
    Math.max(100, pollMs),
  );
  pollTimer.unref?.();

  // Opt-in mDNS responder announcing `_oscjson._tcp.local.` + `_manifold._tcp.local.`
  let mdnsHandle = { active: false, close: async () => {} };
  if (mdns) {
    const hostIp = pickLanIpv4() || '127.0.0.1';
    const hostLabel = hostname() || 'manifold';
    mdnsHandle = await startMdnsResponder([
      {
        serviceType: '_oscjson._tcp',
        instanceName: 'Manifold Session Hub',
        hostLabel,
        ipv4: hostIp,
        port: hubPort,
        txt: ['path=/', 'version=1'],
      },
      {
        serviceType: '_manifold._tcp',
        instanceName: 'Manifold Session Hub',
        hostLabel,
        ipv4: hostIp,
        port: hubPort,
        txt: ['version=1', 'api=/api/instances', 'ws=/ws/session'],
      },
    ]);
  }

  return {
    port: hubPort,
    bindAddr,
    urls: getReachableUrls(),
    mdnsActive: mdnsHandle.active,
    getInstances: () => {
      refreshInstances(false);
      return currentInstances;
    },
    broadcastTelemetry(payload) {
      if (closed || !payload?.instanceId) return;
      const msg = { kind: 'telemetry', ...payload };
      for (const client of sessionClients) {
        client.sendJson(msg);
      }
    },
    async close() {
      if (closed) return;
      closed = true;
      clearInterval(pollTimer);
      try {
        watcher?.close();
      } catch {}
      for (const client of [...sessionClients]) {
        client.close();
      }
      sessionClients.clear();
      await mdnsHandle.close();
      await new Promise((resolveClose) => {
        server.closeAllConnections?.();
        server.close(() => resolveClose());
      });
    },
  };
}

export async function cmdHub(_positionals, flags) {
  if (flags.help) {
    console.log(
      'Usage: manifold hub [--port 4780] [--bind 0.0.0.0] [--deck-dir <path>] [--no-mdns] [--json]\n' +
        '  Start the single-port Manifold Session Hub (multi-instance discovery, HTTP/WS proxy,\n' +
        '  aggregated OSCQuery, and mDNS announcement for _oscjson._tcp & _manifold._tcp).',
    );
    return 0;
  }

  const port = flags.port !== undefined ? Number(flags.port) : DEFAULT_HUB_PORT;
  if (!Number.isInteger(port) || port < 0 || port > 65535) {
    throw new RangeError(`Invalid --port "${flags.port}"`);
  }
  const bindAddr =
    typeof flags.bind === 'string' && flags.bind.trim() ? flags.bind.trim() : '0.0.0.0';
  const deckDir =
    typeof flags['deck-dir'] === 'string' && flags['deck-dir'].trim()
      ? resolve(flags['deck-dir'])
      : null;
  const mdns = !flags['no-mdns'];

  const hub = await startSessionHub({ port, bindAddr, deckDir, mdns });

  if (flags.json) {
    console.log(
      JSON.stringify(
        {
          ok: true,
          hubPort: hub.port,
          bindAddr: hub.bindAddr,
          urls: hub.urls,
          mdnsActive: hub.mdnsActive,
          deckDir,
          instances: hub.getInstances(),
        },
        null,
        2,
      ),
    );
  } else {
    console.log(`Manifold Session Hub listening on ${hub.bindAddr}:${hub.port}`);
    for (const url of hub.urls) {
      console.log(`  URL:      ${url}`);
    }
    console.log(`  API:      /api/instances  |  WS: /ws/session  |  OSCQuery: /?HOST_INFO`);
    if (deckDir) console.log(`  Deck UI:  ${deckDir} (served at / and /deck)`);
    console.log(
      `  mDNS:     ${hub.mdnsActive ? 'active (_oscjson._tcp, _manifold._tcp)' : 'disabled'}`,
    );
    console.log('Press Ctrl+C to stop.');
  }

  await new Promise((resolveExit) => {
    const shutdown = async () => {
      await hub.close();
      resolveExit();
    };
    process.once('SIGINT', shutdown);
    process.once('SIGTERM', shutdown);
  });
  return 0;
}
