import test from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import {
  collectReachableIpv4s,
  createPreviewNetworkBridge,
} from '../../packages/manifold/cli/preview-bridge.js';
import { listMcpInstances } from '../../packages/manifold/cli/mcp.js';
import { encodeQrMatrix, renderQrSvg } from '../../packages/manifold/ui/plugin-settings.js';
import {
  createInstrument,
  adsr,
  analogFilter,
  audioTap,
  constant,
  controlValue,
  gain,
  wavetableOsc,
} from '../../packages/manifold/index.js';
import { BrowserDeviceHost } from '../../packages/manifold/device-browser.js';
import { startInstrument } from '../../packages/manifold/browser.js';

function startPreviewServer(html = '<!doctype html><html><head><title>Morphulator</title></head><body><div id="stage"></div></body></html>') {
  return new Promise((resolve, reject) => {
    const srv = createServer((req, res) => {
      if (req.url === '/' || req.url === '/index.html') {
        res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
        res.end(html);
        return;
      }
      res.writeHead(404);
      res.end('Not Found');
    });
    srv.once('error', reject);
    srv.listen(0, '127.0.0.1', () => resolve(srv));
  });
}

test('Remote Touch: sticky port survives Disable -> Enable, Full UI proxies HTML with bridge, Compact Touch defaults morphY to Stage orientation', async () => {
  const srv = await startPreviewServer();
  const bridge = createPreviewNetworkBridge({
    server: srv,
    getDeviceMetadata: () => ({
      name: 'Morphulator',
      controls: [
        { path: '/morphX', label: 'Morph X', min: 0, max: 1, default: 0.25 },
        { path: '/morphY', label: 'Morph Y', min: 0, max: 1, default: 0.5 },
        { path: '/cutoff', label: 'Cutoff', min: 20, max: 20000, default: 1200, unit: 'Hz' },
      ],
    }),
  });
  try {
    // Enable on 0.0.0.0 with port 0 -> binds sticky port (4780 or fallback)
    const st1 = await bridge.configure({
      remoteUiEnabled: true,
      remoteBindAddr: '0.0.0.0',
      remoteUiPort: 0,
    });
    assert.equal(st1.remoteUiEnabled, true);
    assert.ok(st1.remoteUiPort > 0);
    assert.equal(st1.hasFullUi, true);
    assert.ok(Array.isArray(st1.reachableUrls) && st1.reachableUrls.length >= 1);

    // GET / on the remote port proxies Full Plugin UI and injects window.__MANIFOLD_REMOTE_CLIENT__
    const fullResp = await fetch(`http://127.0.0.1:${st1.remoteUiPort}/`);
    assert.equal(fullResp.status, 200);
    const fullHtml = await fullResp.text();
    assert.ok(fullHtml.includes('window.__MANIFOLD_REMOTE_CLIENT__'));
    assert.ok(fullHtml.includes('<div id="stage"></div>'));

    // GET /__manifold/remote?mode=compact serves Compact Touch with Stage Y toggle & Full UI switcher
    const compactResp = await fetch(
      `http://127.0.0.1:${st1.remoteUiPort}/__manifold/remote?mode=compact`,
    );
    assert.equal(compactResp.status, 200);
    const compactHtml = await compactResp.text();
    assert.ok(compactHtml.includes('xyInvertY'));
    assert.ok(compactHtml.includes('Host Reloading'));
    assert.ok(compactHtml.includes('Full UI'));

    // Disable -> re-enable with port 0 MUST keep the exact same sticky port!
    const stOff = await bridge.configure({ active: false });
    assert.equal(stOff.active, false);
    const st2 = await bridge.configure({
      remoteUiEnabled: true,
      remoteBindAddr: '0.0.0.0',
      remoteUiPort: 0,
    });
    assert.equal(st2.remoteUiPort, st1.remoteUiPort, 'sticky remote port must survive toggle');
  } finally {
    bridge.close();
    await new Promise((r) => srv.close(r));
  }
});

test('Browser Per-Plugin MCP: opt-in POST /mcp handles initialize, tools/list, set_controls, get_morph_state, and registers/deregisters cleanly', async () => {
  const tmpDir = mkdtempSync(join(tmpdir(), 'manifold-mcp-test-'));
  const regPath = join(tmpDir, 'mcp-instances.json');
  const prevReg = process.env.MANIFOLD_MCP_REGISTRY_PATH;
  process.env.MANIFOLD_MCP_REGISTRY_PATH = regPath;

  const srv = await startPreviewServer();
  const bridge = createPreviewNetworkBridge({
    server: srv,
    getDeviceMetadata: () => ({
      name: 'Vigor',
      controls: [
        { path: '/morphX', label: 'Morph X', min: 0, max: 1, default: 0.2 },
        { path: '/cutoff', label: 'Cutoff', min: 20, max: 20000, default: 1000, unit: 'Hz' },
      ],
    }),
  });
  try {
    const st = await bridge.configure({
      mcpEnabled: true,
      mcpBindAddr: '127.0.0.1',
      mcpPort: 0,
    });
    assert.equal(st.mcpEnabled, true);
    assert.ok(st.mcpUrl && st.mcpUrl.endsWith('/mcp'));
    assert.equal(st.mcpToken, null, 'loopback MCP defaults to auth-free');

    // Registered in live instance registry
    const listed = listMcpInstances(regPath);
    assert.equal(listed.length, 1);
    assert.equal(listed[0].pluginName, 'Vigor');
    assert.equal(listed[0].url, st.mcpUrl);

    const rpc = async (id, method, params = {}) => {
      const resp = await fetch(st.mcpUrl, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ jsonrpc: '2.0', id, method, params }),
      });
      assert.equal(resp.status, 200);
      return resp.json();
    };

    const init = await rpc(1, 'initialize');
    assert.equal(init.result.serverInfo.name, 'Vigor');

    const tools = await rpc(2, 'tools/list');
    assert.ok(tools.result.tools.some((t) => t.name === 'set_controls'));
    assert.ok(tools.result.tools.some((t) => t.name === 'capture_audio_analysis'));

    const setRes = await rpc(3, 'tools/call', {
      name: 'set_controls',
      arguments: { controls: { '/cutoff': 4200, '/morphX': 0.75 } },
    });
    assert.equal(setRes.result.isError, false);
    assert.equal(setRes.result.structuredContent.applied.length, 2);

    const listRes = await rpc(4, 'tools/call', {
      name: 'list_controls',
      arguments: { search: 'cutoff' },
    });
    assert.equal(listRes.result.structuredContent.controls[0].value, 4200);

    const morphRes = await rpc(5, 'tools/call', { name: 'get_morph_state', arguments: {} });
    assert.equal(morphRes.result.structuredContent.x, 0.75);

    // Disable deregisters cleanly
    await bridge.configure({ active: false });
    assert.equal(listMcpInstances(regPath).length, 0);
  } finally {
    bridge.close();
    await new Promise((r) => srv.close(r));
    if (prevReg === undefined) delete process.env.MANIFOLD_MCP_REGISTRY_PATH;
    else process.env.MANIFOLD_MCP_REGISTRY_PATH = prevReg;
    rmSync(tmpDir, { recursive: true, force: true });
  }
});

test('Pure-JS inline SVG QR code encodes LAN and Tailscale URLs with valid finder patterns', () => {
  const shortUrl = 'http://192.168.1.42:4780/';
  const longUrl =
    'http://100.88.42.19:4780/?token=0123456789abcdef0123456789abcdef&mode=full';
  for (const url of [shortUrl, longUrl]) {
    const mat = encodeQrMatrix(url);
    assert.ok(mat.version >= 1 && mat.version <= 10);
    assert.equal(mat.modules.length, mat.size);
    // Top-left finder pattern center 3x3 block is solid dark
    assert.equal(mat.modules[3][3], 1);
    assert.equal(mat.modules[0][0], 1);
    assert.equal(mat.modules[1][1], 0);
    const svg = renderQrSvg(url, { size: 128 });
    assert.ok(svg.startsWith('<svg '));
    assert.ok(svg.includes('<path d="M'));
    assert.ok(svg.endsWith('</svg>'));
  }
  const hosts = collectReachableIpv4s('0.0.0.0');
  assert.ok(Array.isArray(hosts) && hosts.length >= 1);
});

function createRemoteTestInstrument() {
  const d = createInstrument({ id: 'remote-test-synth', name: 'RemoteTestSynth' });
  const morphX = d.add('morphX', controlValue, { value: 0.25 });
  const morphY = d.add('morphY', controlValue, { value: 0.5 });
  const lfo = d.add('lfo', constant, { value: 0.5 });

  const voices = d.poly('voices', 2, (v) => {
    const osc = v.add('osc', wavetableOsc, { level: 0.4, unison: 1 });
    const env = v.add('env', adsr, { attack: 0.005, decay: 0.05, sustain: 1, release: 0.05 });
    const filt = v.add('filter', analogFilter, { cutoffHz: 1200, resonance: 0.2, mix: 1 });
    const amp = v.add('amp', gain, { level: 1 });
    v.connect(v.inputs.pitch, osc.inputs.freqHz);
    v.connect(v.inputs.gate, env.inputs.gate);
    v.connect(env.outputs.level, amp.inputs.level);
    v.chain(osc, filt, amp, v.outputs.audio);
    v.level(env.outputs.level);
    v.control('cutoff', filt.parameters.cutoffHz, { scale: 'log' });
  });

  const tap = d.add('tap', audioTap);
  const out = d.add('out', gain, { level: 0.8 });
  d.connect(d.inputs.midi, voices.inputs.midi);
  d.chain(voices, tap, out, d.outputs.audio);

  d.control('morphX', morphX.parameters.value, { min: 0, max: 1, default: 0.25 });
  d.control('morphY', morphY.parameters.value, { min: 0, max: 1, default: 0.5 });
  d.control('cutoff', voices.controls.cutoff, { scale: 'log' });
  d.control('master', out.parameters.level, { min: 0, max: 1, default: 0.8 });
  d.modSource('lfo1', lfo.outputs.out, { bipolar: false, label: 'LFO 1' });
  return d;
}

function waitForCondition(predicate, timeoutMs = 3000) {
  return new Promise((resolve, reject) => {
    const start = Date.now();
    const tick = () => {
      if (predicate()) return resolve();
      if (Date.now() - start > timeoutMs) {
        return reject(new Error('Timed out waiting for condition'));
      }
      setTimeout(tick, 15);
    };
    tick();
  });
}

test('Full Plugin UI Remote Mode: BrowserDeviceHost & startInstrument boot with zero AudioContext, ready === true, forward controls/MIDI/morph/mod over WS, and handle plugin helpers without throwing', async () => {
  const srv = await startPreviewServer();
  const bridge = createPreviewNetworkBridge({ server: srv });
  const receivedByHost = [];
  let hostWs = null;
  let remoteHost = null;
  let remotePlayer = null;
  try {
    const st = await bridge.configure({
      remoteUiEnabled: true,
      remoteBindAddr: '127.0.0.1',
      remoteUiPort: 0,
    });
    assert.equal(st.remoteUiEnabled, true);
    assert.ok(st.remoteWsUrl);

    const hostWsUrl = st.remoteWsUrl.replace('role=remote', 'role=host');
    hostWs = new WebSocket(hostWsUrl);
    await new Promise((resolve, reject) => {
      hostWs.onopen = () => {
        hostWs.send(
          JSON.stringify({
            kind: 'hello',
            role: 'host',
            name: 'RemoteTestSynth',
            controls: [
              { path: '/morphX', label: 'Morph X', min: 0, max: 1, default: 0.25 },
              { path: '/morphY', label: 'Morph Y', min: 0, max: 1, default: 0.5 },
              { path: '/cutoff', label: 'Cutoff', min: 40, max: 16000, default: 1200 },
              { path: '/master', label: 'Master', min: 0, max: 1, default: 0.8 },
            ],
            values: { morphX: 0.25, morphY: 0.5, cutoff: 1200, master: 0.8 },
          }),
        );
        resolve();
      };
      hostWs.onerror = reject;
    });
    hostWs.onmessage = (ev) => {
      try {
        receivedByHost.push(JSON.parse(String(ev.data)));
      } catch {}
    };

    const device = createRemoteTestInstrument();
    remoteHost = new BrowserDeviceHost(null, {
      remoteClient: true,
      remoteWsUrl: st.remoteWsUrl,
    });
    assert.equal(remoteHost.ready, false);
    await remoteHost.prepare(device);
    assert.equal(remoteHost.ready, true, 'remote client host MUST be ready after prepare()');
    assert.equal(remoteHost.diagnostics.remoteClient, true);

    // Wait for remote WS handshake to reach the bridge
    await waitForCondition(() => bridge.getStatus().remoteClients >= 1);

    // Exercise typical browser plugin lifecycle & telemetry helpers without throwing
    remoteHost.connectInput('audio', null);
    remoteHost.connectOutput('audio', null);
    assert.equal(await remoteHost.setIdleSleep(true), true);
    assert.equal(await remoteHost.setModTelemetryActive(true), true);

    const modTele = remoteHost.readModTelemetry();
    assert.equal(modTele.sourceValue('lfo1'), 0);
    assert.equal(modTele.targetEffective('cutoff'), null);
    const modTeleAsync = await remoteHost.exportModTelemetry();
    assert.equal(modTeleAsync.sourceValue('lfo1'), 0);

    const cpu = remoteHost.readCpuTelemetry();
    assert.equal(cpu.cpuLoad, 0);
    remoteHost.resetCpuTelemetry();

    const qReport = await remoteHost.setQualityMode('live');
    assert.equal(qReport.mode, 'live');
    assert.equal(remoteHost.getQualityReport().mode, 'live');

    const transport = await remoteHost.setTransport({ playing: true, tempo: 142 });
    assert.equal(transport.playing, true);
    assert.equal(remoteHost.getTransport().tempo, 142);

    const tap = await remoteHost.readTap('tap', 64);
    assert.equal(tap.left.length, 64);
    const meters = await remoteHost.readMeters('out', 4);
    assert.equal(meters.length, 4);
    const meterBatch = await remoteHost.readMetersBatch({ out: 2, tap: 3 });
    assert.equal(meterBatch.out.length, 2);
    assert.equal(meterBatch.tap.length, 3);
    assert.equal(await remoteHost.sendCommand('out', 1, [0]), true);
    assert.equal(await remoteHost.uploadResource('out', { slot: 0, kind: 1, data: [0, 1] }), true);

    // Exercise controls, MIDI, MorphBank, and ModRoutes over live WebSocket
    assert.equal(await remoteHost.setControl('cutoff', 2400), 2400);
    const snap = await remoteHost.setControls({ morphX: 0.65, morphY: 0.35 });
    assert.equal(snap.morphX, 0.65);
    assert.equal(await remoteHost.sendMidi('midi', { type: 'noteOn', note: 60, velocity: 0.8 }), true);

    assert.equal(
      await remoteHost.setMorphBank({
        axes: { x: 'morphX', y: 'morphY' },
        sites: [
          { id: 's1', x: 0.1, y: 0.1, values: { cutoff: 400 } },
          { id: 's2', x: 0.9, y: 0.9, values: { cutoff: 8000 } },
        ],
        editorMeta: { fieldName: 'Remote Field' },
      }),
      true,
    );
    assert.equal(remoteHost.getMorphEditorMeta()?.fieldName, 'Remote Field');
    const weights = await remoteHost.readMorphWeights();
    assert.equal(weights.editorMeta?.fieldName, 'Remote Field');
    assert.equal(await remoteHost.moveMorphSite('s1', 0.2, 0.8), true);
    assert.equal(
      await remoteHost.setMorphLocks({ clear: true, entries: [{ control: 'cutoff', locked: true }] }),
      true,
    );
    assert.equal(await remoteHost.setMorphQualityTier('live'), true);
    assert.equal(await remoteHost.setMorphSmoothing(25, true), true);
    assert.equal(await remoteHost.clearMorphBank(), true);

    const route = await remoteHost.setModRoute({
      id: 'r1',
      src: 'lfo1',
      dst: 'cutoff',
      amount: 0.5,
    });
    assert.equal(route.id, 'r1');
    assert.equal(await remoteHost.removeModRoute('r1'), true);
    assert.equal(await remoteHost.clearModRoutes(), true);

    await waitForCondition(() =>
      [
        'quality.setMode',
        'parameter',
        'midi-event',
        'morph-bank-install',
        'morph-move-site',
        'morph-locks',
        'morph-quality-tier',
        'morph-smoothing',
        'morph-clear',
        'mod-route-set',
        'mod-route-remove',
        'mod-routes-clear',
      ].every((kind) => receivedByHost.some((m) => m.kind === kind)),
    );

    // Inbound host parameter update reaches remoteHost.values cleanly
    hostWs.send(JSON.stringify({ kind: 'parameter', path: '/master', value: 0.42 }));
    await waitForCondition(() => Math.abs(remoteHost.values.master - 0.42) < 1e-4);

    // Also verify startInstrument(..., { remoteClient: true }) boots without an AudioContext
    remotePlayer = await startInstrument(device, {
      remoteClient: true,
      remoteWsUrl: st.remoteWsUrl,
    });
    assert.equal(remotePlayer.ready, true);
    assert.equal(await remotePlayer.setControl('cutoff', 3300), 3300);
    await remotePlayer.noteOn(64, 0.9);

    await remoteHost.close();
    assert.equal(remoteHost.ready, false);
    await remotePlayer.close();
    assert.equal(remotePlayer.ready, false);
  } finally {
    await remoteHost?.close().catch(() => {});
    await remotePlayer?.close().catch(() => {});
    if (hostWs && hostWs.readyState <= 1) hostWs.close();
    bridge.close();
    await new Promise((r) => srv.close(r));
  }
});

test('Remote Touch Full UI sub-path proxy: GET / 302-redirects to upstream appPath so relative ./styles.css and ./app.js resolve without 404', async () => {
  const srv = await new Promise((resolve, reject) => {
    const s = createServer((req, res) => {
      if (req.url === '/apps/morphulator/' || req.url === '/apps/morphulator/index.html') {
        res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
        res.end(
          '<!doctype html><html><head><link rel="stylesheet" href="./styles.css"></head><body><script type="module" src="./app.js"></script></body></html>',
        );
        return;
      }
      if (req.url === '/apps/morphulator/styles.css') {
        res.writeHead(200, { 'Content-Type': 'text/css; charset=utf-8' });
        res.end('body { color: #fff; }');
        return;
      }
      if (req.url === '/apps/morphulator/app.js') {
        res.writeHead(200, { 'Content-Type': 'application/javascript; charset=utf-8' });
        res.end('export const mounted = true;');
        return;
      }
      res.writeHead(404);
      res.end('Not Found');
    });
    s.once('error', reject);
    s.listen(0, '127.0.0.1', () => resolve(s));
  });
  const hubPort = srv.address().port;
  const bridge = createPreviewNetworkBridge({ server: srv });
  let hostWs = null;
  try {
    const st = await bridge.configure({
      remoteUiEnabled: true,
      remoteBindAddr: '127.0.0.1',
      remoteUiPort: 0,
    });
    const hostWsUrl = st.remoteWsUrl.replace('role=remote', 'role=host');
    hostWs = new WebSocket(hostWsUrl);
    await new Promise((resolve, reject) => {
      hostWs.onopen = () => {
        hostWs.send(
          JSON.stringify({
            kind: 'hello',
            role: 'host',
            name: 'Morphulator',
            appOrigin: `http://127.0.0.1:${hubPort}`,
            appPath: '/apps/morphulator/',
            controls: [],
            values: {},
          }),
        );
        resolve();
      };
      hostWs.onerror = reject;
    });
    await waitForCondition(() => bridge.getStatus().hasFullUi === true);
    // Give the bridge one tick to process the host hello message
    await new Promise((r) => setTimeout(r, 25));

    // GET / must 302-redirect to /apps/morphulator/ (preserving query string)
    const rootResp = await fetch(`http://127.0.0.1:${st.remoteUiPort}/?foo=bar`, {
      redirect: 'manual',
    });
    assert.equal(rootResp.status, 302);
    assert.equal(rootResp.headers.get('location'), '/apps/morphulator/?foo=bar');

    // GET /__manifold/remote?mode=full redirects directly to /apps/morphulator/
    const switchResp = await fetch(
      `http://127.0.0.1:${st.remoteUiPort}/__manifold/remote?mode=full`,
      { redirect: 'manual' },
    );
    assert.equal(switchResp.status, 302);
    assert.equal(switchResp.headers.get('location'), '/apps/morphulator/');

    // Following GET / lands on /apps/morphulator/ with injected bridge script
    const docResp = await fetch(`http://127.0.0.1:${st.remoteUiPort}/`);
    assert.equal(docResp.status, 200);
    assert.ok(docResp.url.endsWith('/apps/morphulator/'));
    const html = await docResp.text();
    assert.ok(html.includes('window.__MANIFOLD_REMOTE_CLIENT__'));

    // Relative assets resolved against document URL /apps/morphulator/ return 200 OK
    const cssResp = await fetch(new URL('./styles.css', docResp.url));
    assert.equal(cssResp.status, 200);
    assert.ok((await cssResp.text()).includes('color: #fff'));

    const jsResp = await fetch(new URL('./app.js', docResp.url));
    assert.equal(jsResp.status, 200);
    assert.ok((await jsResp.text()).includes('mounted = true'));
  } finally {
    if (hostWs && hostWs.readyState <= 1) hostWs.close();
    bridge.close();
    await new Promise((r) => srv.close(r));
  }
});
