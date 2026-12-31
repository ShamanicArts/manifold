import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { dirname, join, resolve } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { startSessionHub } from '../../packages/manifold/cli/hub.js';
import { encodeMdnsResponse, parseMdnsQuestions } from '../../packages/manifold/cli/mdns.js';
import { createWsClient } from '../../packages/manifold/cli/preview-remote-ui.js';
import {
  deregisterSessionInstance,
  listSessionInstances,
  registerSessionInstance,
} from '../../packages/manifold/cli/session-registry.js';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..');
const WS_MAGIC = '258EAFA5-E914-47DA-95CA-C5AB0DC85B11';

function makeScratchDir(prefix) {
  const base = process.env.TMPDIR || join(ROOT, 'web', '.tmp-hub-tests');
  mkdirSync(base, { recursive: true });
  return mkdtempSync(join(base, prefix));
}

async function startMockPluginInstance({ name, cutoffValue = 1200, token = 'secret123' }) {
  const wsSeen = [];
  const server = createServer((req, res) => {
    const parsed = new URL(req.url || '/', 'http://127.0.0.1');
    if (parsed.pathname === '/oscquery' || parsed.searchParams.has('HOST_INFO')) {
      const doc = {
        HOST_INFO: { NAME: name, OSC_IP: '127.0.0.1', OSC_PORT: 9123 },
        FULL_PATH: '/',
        CONTENTS: {
          cutoff: {
            FULL_PATH: '/cutoff',
            TYPE: 'f',
            VALUE: [cutoffValue],
            RANGE: [{ MIN: 20, MAX: 20000 }],
          },
        },
      };
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify(doc));
      return;
    }
    if (parsed.pathname === '/' || parsed.pathname === '/index.html') {
      assert.equal(parsed.searchParams.get('token'), token);
      res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
      res.end(
        `<!doctype html><html><head><script>window.__EARLY_BOOT__=1;</script><title>${name}</title></head><body><h1>${name}</h1></body></html>`,
      );
      return;
    }
    res.writeHead(404);
    res.end('Not found');
  });

  server.on('upgrade', (req, socket) => {
    const parsed = new URL(req.url || '/', 'http://127.0.0.1');
    if (parsed.searchParams.get('token') !== token) {
      socket.write('HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n');
      socket.destroy();
      return;
    }
    const key = req.headers['sec-websocket-key'];
    const accept = createHash('sha1').update(`${key}${WS_MAGIC}`).digest('base64');
    socket.write(
      `HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`,
    );
    const client = createWsClient(socket, {
      role: 'remote',
      onText(_c, text) {
        const msg = JSON.parse(text);
        wsSeen.push(msg);
        client.sendJson({ kind: 'ack', echo: msg, plugin: name });
      },
      onClose() {},
    });
    client.sendJson({ kind: 'hello-from-plugin', plugin: name });
  });

  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  const port = server.address().port;
  return {
    port,
    wsSeen,
    oscQueryUrl: `http://127.0.0.1:${port}/oscquery`,
    remoteUiUrl: `http://127.0.0.1:${port}/?token=${token}`,
    remoteWsUrl: `ws://127.0.0.1:${port}/ws?token=${token}`,
    close: () =>
      new Promise((r) => {
        server.closeAllConnections?.();
        server.close(r);
      }),
  };
}

function connectWs(url) {
  return new Promise((resolveWs, rejectWs) => {
    const ws = new WebSocket(url);
    const inbox = [];
    const waiters = [];
    ws.addEventListener('message', (ev) => {
      const parsed = JSON.parse(String(ev.data));
      if (waiters.length > 0) {
        waiters.shift()(parsed);
      } else {
        inbox.push(parsed);
      }
    });
    ws.addEventListener('open', () => {
      resolveWs({
        ws,
        sendJson(obj) {
          ws.send(JSON.stringify(obj));
        },
        nextMessage(timeoutMs = 2000) {
          if (inbox.length > 0) return Promise.resolve(inbox.shift());
          return new Promise((res, rej) => {
            const timer = setTimeout(() => rej(new Error('WS message timeout')), timeoutMs);
            waiters.push((msg) => {
              clearTimeout(timer);
              res(msg);
            });
          });
        },
        close() {
          ws.close();
        },
      });
    });
    ws.addEventListener('error', (err) => rejectWs(err));
  });
}

test('Stage 1 Session Hub multiplexes /api/instances, /ws/session, /i/<id>/ HTML+WS proxy, Aggregated OSCQuery, and --deck-dir', async () => {
  const scratch = makeScratchDir('manifold-hub-');
  const registryPath = join(scratch, 'instances.json');
  const deckDir = join(scratch, 'deck');
  mkdirSync(deckDir, { recursive: true });
  writeFileSync(join(deckDir, 'index.html'), '<!doctype html><html><body>DECK_UI_OK</body></html>');

  const instA = await startMockPluginInstance({ name: 'Morphulator', cutoffValue: 1800 });
  const instB = await startMockPluginInstance({ name: 'Morphulator', cutoffValue: 4200 });

  registerSessionInstance(
    {
      instanceId: 'morph-a',
      pid: process.pid,
      kind: 'native',
      pluginName: 'Morphulator',
      productId: 'arts.shamanic.morphulator',
      label: 'Morphulator',
      bindAddr: '127.0.0.1',
      oscPort: 9101,
      oscQueryUrl: instA.oscQueryUrl,
      remoteUiUrl: instA.remoteUiUrl,
      remoteWsUrl: instA.remoteWsUrl,
      mcpUrl: null,
      hasFullUi: true,
      paramCount: 120,
    },
    registryPath,
  );

  const hub = await startSessionHub({
    port: 0,
    bindAddr: '127.0.0.1',
    registryPath,
    deckDir,
    mdns: false,
    pollMs: 100,
  });

  let sessionWs = null;
  let proxyWs = null;
  try {
    const base = `http://127.0.0.1:${hub.port}`;

    // 1. GET /api/instances
    const apiRes = await fetch(`${base}/api/instances`);
    assert.equal(apiRes.status, 200);
    const apiJson = await apiRes.json();
    assert.equal(apiJson.ok, true);
    assert.equal(apiJson.hubPort, hub.port);
    assert.equal(apiJson.instances.length, 1);
    assert.equal(apiJson.instances[0].instanceId, 'morph-a');
    assert.equal(apiJson.instances[0].slug, 'morphulator_1');

    // 2. WS /ws/session receives initial snapshot + live update when instB joins
    sessionWs = await connectWs(`ws://127.0.0.1:${hub.port}/ws/session`);
    const firstMsg = await sessionWs.nextMessage();
    assert.equal(firstMsg.kind, 'instances');
    assert.equal(firstMsg.instances.length, 1);

    registerSessionInstance(
      {
        instanceId: 'morph-b',
        pid: process.pid,
        kind: 'native',
        pluginName: 'Morphulator',
        productId: 'arts.shamanic.morphulator',
        label: 'Morphulator',
        bindAddr: '127.0.0.1',
        oscPort: 9102,
        oscQueryUrl: instB.oscQueryUrl,
        remoteUiUrl: instB.remoteUiUrl,
        remoteWsUrl: instB.remoteWsUrl,
        mcpUrl: null,
        hasFullUi: true,
        paramCount: 120,
      },
      registryPath,
    );

    const joinMsg = await sessionWs.nextMessage();
    assert.equal(joinMsg.kind, 'instances');
    assert.equal(joinMsg.instances.length, 2);
    assert.deepEqual(
      joinMsg.instances.map((i) => i.slug),
      ['morphulator_1', 'morphulator_2'],
    );

    // 3. Reverse-proxied HTML injects window.__MANIFOLD_SESSION_HUB__ and preserves upstream token
    const htmlRes = await fetch(`${base}/i/morph-a/`);
    assert.equal(htmlRes.status, 200);
    const html = await htmlRes.text();
    assert.ok(html.includes('<h1>Morphulator</h1>'));
    const hubIdx = html.indexOf('window.__MANIFOLD_SESSION_HUB__=');
    const earlyIdx = html.indexOf('window.__EARLY_BOOT__=1');
    assert.ok(
      hubIdx !== -1 && earlyIdx !== -1 && hubIdx < earlyIdx,
      'SESSION_HUB script must execute before any <head> script',
    );
    assert.ok(html.includes('"basePath":"/i/morph-a"'));
    assert.ok(html.includes('"wsPath":"/i/morph-a/ws"'));
    assert.ok(html.includes('"sessionWsPath":"/ws/session"'));
    assert.ok(html.includes('"deckUrl":"/deck"'));

    // 4. Reverse-proxied WebSocket /i/morph-a/ws tunnels bidirectionally with upstream token auth
    proxyWs = await connectWs(`ws://127.0.0.1:${hub.port}/i/morph-a/ws`);
    const hello = await proxyWs.nextMessage();
    assert.equal(hello.kind, 'hello-from-plugin');
    proxyWs.sendJson({ kind: 'parameter', path: '/cutoff', value: 2400 });
    const ack = await proxyWs.nextMessage();
    assert.equal(ack.kind, 'ack');
    assert.equal(ack.echo.value, 2400);
    proxyWs.close();

    // 5. Aggregated OSCQuery at /?HOST_INFO and /<slug>_<n>/cutoff
    const hostInfoRes = await fetch(`${base}/?HOST_INFO`);
    assert.equal(hostInfoRes.status, 200);
    const hostInfo = await hostInfoRes.json();
    assert.equal(hostInfo.NAME, 'Manifold Session Hub');

    const rootOscRes = await fetch(`${base}/`, { headers: { Accept: 'application/json' } });
    const rootOsc = await rootOscRes.json();
    assert.equal(rootOsc.CONTENTS.morphulator_1.CONTENTS.cutoff.FULL_PATH, '/morphulator_1/cutoff');
    assert.equal(rootOsc.CONTENTS.morphulator_2.CONTENTS.cutoff.FULL_PATH, '/morphulator_2/cutoff');

    const valRes = await fetch(`${base}/morphulator_2/cutoff?VALUE`);
    assert.deepEqual(await valRes.json(), { VALUE: [4200] });

    // 6. --deck-dir serves Composable Multi-Plugin Deck at / and /deck for browsers
    const deckRootRes = await fetch(`${base}/`, { headers: { Accept: 'text/html' } });
    assert.ok((await deckRootRes.text()).includes('DECK_UI_OK'));
    const deckPathRes = await fetch(`${base}/deck`);
    assert.ok((await deckPathRes.text()).includes('DECK_UI_OK'));

    // 6b. /__manifold/* serves canonical package assets path-jailed to packages/manifold
    const pkgJsRes = await fetch(`${base}/__manifold/remote-utils.js`);
    assert.equal(pkgJsRes.status, 200);
    assert.match(pkgJsRes.headers.get('content-type') || '', /javascript/);
    assert.ok((await pkgJsRes.text()).includes('encodeQrMatrix'));

    const pkgCssRes = await fetch(`${base}/__manifold/ui/manifold-ui.css`);
    assert.equal(pkgCssRes.status, 200);
    assert.match(pkgCssRes.headers.get('content-type') || '', /text\/css/);

    const escapeRes = await fetch(`${base}/__manifold/..%2f..%2fpackage.json`);
    assert.ok(escapeRes.status === 403 || escapeRes.status === 404);

    // 7. Deregistering instB updates registry and WS /ws/session
    deregisterSessionInstance('morph-b', registryPath);
    const leaveMsg = await sessionWs.nextMessage();
    assert.equal(leaveMsg.kind, 'instances');
    assert.equal(leaveMsg.instances.length, 1);
    assert.equal(listSessionInstances(registryPath).length, 1);

    sessionWs.close();
  } finally {
    proxyWs?.close();
    sessionWs?.close();
    await hub.close();
    await instA.close();
    await instB.close();
    rmSync(scratch, { recursive: true, force: true });
  }
});

test('pure-JS RFC 6762 mDNS encoder advertises _oscjson._tcp & _manifold._tcp and parses queries', () => {
  const pkt = encodeMdnsResponse(
    [
      {
        serviceType: '_oscjson._tcp',
        instanceName: 'Manifold Session Hub',
        hostLabel: 'studio-host',
        ipv4: '192.168.1.42',
        port: 4780,
        txt: ['path=/'],
      },
      {
        serviceType: '_manifold._tcp',
        instanceName: 'Manifold Session Hub',
        hostLabel: 'studio-host',
        ipv4: '192.168.1.42',
        port: 4780,
        txt: ['version=1'],
      },
    ],
    120,
  );
  assert.equal(pkt.readUInt16BE(2), 0x8400);
  assert.equal(pkt.readUInt16BE(6), 8);
  assert.deepEqual(parseMdnsQuestions(pkt), []);
});
