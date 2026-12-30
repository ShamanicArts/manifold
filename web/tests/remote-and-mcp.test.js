import test from 'node:test';
import assert from 'node:assert/strict';
import { createServer, request as httpRequest } from 'node:http';
import { createSocket } from 'node:dgram';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import {
  collectReachableIpv4s,
  createPreviewNetworkBridge,
  encodeOscMessage,
} from '../../packages/manifold/cli/preview-bridge.js';
import { listMcpInstances } from '../../packages/manifold/cli/mcp.js';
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
import { bindContinuousDrag } from '../../packages/manifold/ui/touch-drag.js';
import { mountCompactSlider } from '../../packages/manifold/ui/compact-slider.js';
import { withIframeAudioWorklet } from './support/iframe-worklet.js';

function fetchFresh(url, init = {}) {
  return fetch(url, {
    ...init,
    headers: {
      connection: 'close',
      ...(init.headers ?? {}),
    },
  });
}

function startPreviewServer(
  html = '<!doctype html><html><head><title>Morphulator</title></head><body><div id="stage"></div></body></html>',
) {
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
    const fullResp = await fetchFresh(`http://127.0.0.1:${st1.remoteUiPort}/`);
    assert.equal(fullResp.status, 200);
    const fullHtml = await fullResp.text();
    assert.ok(fullHtml.includes('window.__MANIFOLD_REMOTE_CLIENT__'));
    assert.ok(fullHtml.includes('<div id="stage"></div>'));

    // GET /__manifold/remote?mode=compact serves Compact Touch with Stage Y toggle & Full UI switcher
    const compactResp = await fetchFresh(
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
      const resp = await fetchFresh(st.mcpUrl, {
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

test('collectReachableIpv4s returns at least one reachable IPv4 host for 0.0.0.0 bind', () => {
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
  d.preset('Warm Pad', { cutoff: 650, master: 0.7 }, { category: 'Pads' });
  d.preset('Bright Pluck', { cutoff: 6400, master: 0.9 }, { category: 'Plucks' });
  return d;
}

function waitForCondition(predicate, timeoutMs = 3000, label = 'condition') {
  return new Promise((resolve, reject) => {
    const start = Date.now();
    const tick = () => {
      if (predicate()) return resolve();
      if (Date.now() - start > timeoutMs) {
        return reject(new Error(`Timed out waiting for ${label}`));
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
    assert.equal(
      await remoteHost.sendMidi('midi', { type: 'noteOn', note: 60, velocity: 0.8 }),
      true,
    );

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
      await remoteHost.setMorphLocks({
        clear: true,
        entries: [{ control: 'cutoff', locked: true }],
      }),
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
    const rootResp = await fetchFresh(`http://127.0.0.1:${st.remoteUiPort}/?foo=bar`, {
      redirect: 'manual',
    });
    assert.equal(rootResp.status, 302);
    assert.equal(rootResp.headers.get('location'), '/apps/morphulator/?foo=bar');
    await rootResp.text();

    // GET /__manifold/remote?mode=full redirects directly to /apps/morphulator/
    const switchResp = await fetchFresh(
      `http://127.0.0.1:${st.remoteUiPort}/__manifold/remote?mode=full`,
      { redirect: 'manual' },
    );
    assert.equal(switchResp.status, 302);
    assert.equal(switchResp.headers.get('location'), '/apps/morphulator/');
    await switchResp.text();

    // Following GET / lands on /apps/morphulator/ with injected bridge script
    const docResp = await fetchFresh(`http://127.0.0.1:${st.remoteUiPort}/`);
    assert.equal(docResp.status, 200);
    assert.ok(docResp.url.endsWith('/apps/morphulator/'));
    const html = await docResp.text();
    assert.ok(html.includes('window.__MANIFOLD_REMOTE_CLIENT__'));

    // Relative assets resolved against document URL /apps/morphulator/ return 200 OK
    const cssResp = await fetchFresh(new URL('./styles.css', docResp.url));
    assert.equal(cssResp.status, 200);
    assert.ok((await cssResp.text()).includes('color: #fff'));

    const jsResp = await fetchFresh(new URL('./app.js', docResp.url));
    assert.equal(jsResp.status, 200);
    assert.ok((await jsResp.text()).includes('mounted = true'));
  } finally {
    if (hostWs && hostWs.readyState <= 1) hostWs.close();
    bridge.close();
    await new Promise((r) => srv.close(r));
  }
});

test('Combined Remote + OSC UDP + OSCQuery: sticky ports survive toggles, single-port :4780 serves OSCQuery, zero f32 echo loops, and onMorphState syncs', async () => {
  const apiSrv = await startPreviewServer();
  const apiBridge = createPreviewNetworkBridge({ server: apiSrv });
  const apiBase = `http://127.0.0.1:${apiSrv.address().port}`;

  // UDP feedback receiver socket to prove OSC inbound NEVER echoes back to OSC feedback
  const oscReceiver = createSocket('udp4');
  const oscReceivedPackets = [];
  await new Promise((resolve) => oscReceiver.bind(0, '127.0.0.1', resolve));
  const feedbackPort = oscReceiver.address().port;
  oscReceiver.on('message', (buf) => oscReceivedPackets.push(buf));

  let remoteWs = null;
  let remoteClient = null;
  try {
    // 1. Enable OSC + OSCQuery with auto ports -> verify sticky ports survive Remote UI toggle
    const st1 = await apiBridge.configure({
      oscEnabled: true,
      oscPort: 0,
      oscQueryEnabled: true,
      oscQueryPort: 0,
      oscFeedbackTarget: `127.0.0.1:${feedbackPort}`,
      remoteUiEnabled: false,
      remoteBindAddr: '0.0.0.0',
    });
    assert.ok(st1.oscPort > 0);
    assert.ok(st1.oscQueryUrl);

    const st2 = await apiBridge.configure({
      oscEnabled: true,
      oscPort: 0,
      oscQueryEnabled: true,
      oscQueryPort: 0,
      remoteUiEnabled: true,
      remoteUiPort: 0,
      remoteBindAddr: '0.0.0.0',
    });
    assert.equal(st2.oscPort, st1.oscPort, 'OSC UDP port must stay sticky when toggling Remote UI');
    assert.equal(
      st2.oscQueryUrl,
      st1.oscQueryUrl,
      'OSCQuery port must stay sticky when toggling Remote UI',
    );
    assert.ok(st2.remoteUiPort > 0);

    // Remote HTTP port (:4780) ALSO serves /__manifold/oscquery and /?HOST_INFO
    const oqOnRemote = await fetchFresh(`http://127.0.0.1:${st2.remoteUiPort}/__manifold/oscquery`);
    assert.equal(oqOnRemote.status, 200);
    await oqOnRemote.json();
    const oqHostInfo = await fetchFresh(`http://127.0.0.1:${st2.remoteUiPort}/?HOST_INFO`);
    assert.equal(oqHostInfo.status, 200);
    const hostInfoJson = await oqHostInfo.json();
    assert.equal(hostInfoJson.OSC_PORT, st2.oscPort);

    // 2. Boot a REAL Wasm BrowserDeviceHost as desktop host + connect a Remote client + spy WS
    const realFetch = globalThis.fetch;
    await withIframeAudioWorklet(async ({ ctx }) => {
      const wasmFetch = globalThis.fetch;
      globalThis.fetch = (url, init) => {
        const s = typeof url === 'string' ? url : url instanceof URL ? url.href : '';
        if (s.startsWith('http://') || s.startsWith('https://')) {
          return realFetch(url, {
            ...(init ?? {}),
            headers: { connection: 'close', ...(init?.headers ?? {}) },
          });
        }
        return wasmFetch(url, init);
      };
      const device = createRemoteTestInstrument();
      const host = new BrowserDeviceHost(ctx, { bridgeUrl: apiBase });
      await host.prepare(device);
      await host.configureNetwork({
        oscEnabled: true,
        oscPort: 0,
        oscQueryEnabled: true,
        oscQueryPort: 0,
        remoteUiEnabled: true,
        remoteUiPort: 0,
        remoteBindAddr: '0.0.0.0',
      });
      await waitForCondition(
        () => apiBridge.getStatus().hostConnected === true,
        3000,
        'hostConnected',
      );

      // Connect a remote BrowserDeviceHost to test onMorphState + bidirectional sync
      remoteClient = new BrowserDeviceHost(null, {
        remoteClient: true,
        remoteWsUrl: `ws://127.0.0.1:${st2.remoteUiPort}/__manifold/ws?role=remote`,
      });
      await remoteClient.prepare(device);
      const morphEvents = [];
      remoteClient.onMorphState((ev) => morphEvents.push(ev));

      // Install a MorphBank on host -> remoteClient.onMorphState must fire with editorMeta
      await host.setMorphBank({
        axes: { x: 'morphX', y: 'morphY' },
        sites: [
          { id: 'a', x: 0.1, y: 0.1, values: { cutoff: 500 } },
          { id: 'b', x: 0.9, y: 0.9, values: { cutoff: 5000 } },
        ],
        editorMeta: { fieldName: 'Synced Field' },
      });
      await waitForCondition(
        () => morphEvents.some((e) => e.morphEditorMeta?.fieldName === 'Synced Field'),
        3000,
        'morphEvents Synced Field',
      );

      // Connect raw WS spy pretending to be an external Remote dragging /morphX to 0.56
      // (0.56 in IEEE-754 f32 becomes 0.5600000023841858 after Wasm round-trip!)
      remoteWs = new WebSocket(`ws://127.0.0.1:${st2.remoteUiPort}/__manifold/ws?role=remote`);
      const spyMsgs = [];
      await new Promise((resolve, reject) => {
        remoteWs.onopen = () => {
          remoteWs.send(JSON.stringify({ kind: 'hello', role: 'remote' }));
          resolve();
        };
        remoteWs.onerror = reject;
      });
      remoteWs.onmessage = (ev) => {
        try {
          spyMsgs.push(JSON.parse(String(ev.data)));
        } catch {}
      };
      await new Promise((r) => setTimeout(r, 40));
      spyMsgs.length = 0;

      // Track onControl calls on desktop host for /morphX
      const hostControlTicks = [];
      host.onControl((ch) => {
        if (ch.name === 'morphX') hostControlTicks.push(ch.value);
      });

      // Send 0.56 from remoteWs -> host commits through real Wasm (f32 round-trip!)
      remoteWs.send(JSON.stringify({ kind: 'parameter', path: '/morphX', value: 0.56 }));
      await waitForCondition(
        () => Math.abs(host.values.morphX - 0.56) < 1e-4,
        3000,
        'host.values.morphX == 0.56',
      );
      // Wait past microtask + Wasm ack round-trip
      await new Promise((r) => setTimeout(r, 120));

      assert.equal(
        hostControlTicks.length,
        1,
        'host must fire exactly 1 onControl tick (no duplicate f32 round-trip tick)',
      );
      const echoedBackToSpy = spyMsgs.filter((m) => m.kind === 'parameter' && m.path === '/morphX');
      assert.equal(
        echoedBackToSpy.length,
        0,
        'host MUST NOT echo an inbound remote parameter edit back over WS after Wasm f32 commit',
      );

      // Now send an inbound OSC UDP packet (/morphY = 0.37) -> host + remote update, ZERO OSC feedback echo!
      oscReceivedPackets.length = 0;
      const oscSender = createSocket('udp4');
      try {
        const pkt = encodeOscMessage('/morphY', [{ type: 'f', value: 0.37 }]);
        await new Promise((resolve, reject) =>
          oscSender.send(pkt, st2.oscPort, '127.0.0.1', (err) => (err ? reject(err) : resolve())),
        );
        await waitForCondition(
          () => Math.abs(host.values.morphY - 0.37) < 1e-4,
          3000,
          'host.values.morphY == 0.37',
        );
        await waitForCondition(
          () => Math.abs(remoteClient.values.morphY - 0.37) < 1e-4,
          3000,
          'remoteClient.values.morphY == 0.37',
        );
        await new Promise((r) => setTimeout(r, 120));
        assert.equal(
          oscReceivedPackets.length,
          0,
          'inbound OSC edit MUST NOT echo back to oscFeedbackTarget after host Wasm commit',
        );
      } finally {
        oscSender.close();
      }

      // 3. Generic app-state snapshot + live updates + bidirectional app-message + Host->Remote mod-route sync
      const hostMsgs = [];
      const remoteMsgs = [];
      const remoteAppStates = [];
      host.onRemoteMessage((payload) => hostMsgs.push(payload));
      remoteClient.onRemoteMessage((payload) => remoteMsgs.push(payload));
      remoteClient.onRemoteAppState((s) => remoteAppStates.push(s));

      // Publish opaque app state on Host -> existing Remote receives live app-state
      host.setRemoteAppState({ orbitMode: 'tour', bars: 4, drift: true, fieldId: 'neon-canopy' });
      await waitForCondition(
        () => remoteClient.getRemoteAppState()?.orbitMode === 'tour',
        3000,
        'remoteClient live app-state',
      );
      assert.equal(remoteAppStates.at(-1)?.fieldId, 'neon-canopy');

      // Freshly joining Remote immediately receives cached appState on snapshot!
      const lateRemote = new BrowserDeviceHost(null, {
        remoteClient: true,
        remoteWsUrl: `ws://127.0.0.1:${st2.remoteUiPort}/__manifold/ws?role=remote`,
      });
      await lateRemote.prepare(device);
      const lateStates = [];
      lateRemote.onRemoteAppState((s) => lateStates.push(s));
      try {
        await waitForCondition(
          () => lateRemote.getRemoteAppState()?.orbitMode === 'tour',
          3000,
          'lateRemote snapshot appState',
        );
        assert.equal(lateStates.at(-1)?.bars, 4);
      } finally {
        await lateRemote.close();
      }

      // Bidirectional app-message (Host -> Remote and Remote -> Host)
      host.sendRemoteMessage({ type: 'cue-fire', cue: 2 });
      await waitForCondition(
        () => remoteMsgs.some((m) => m?.type === 'cue-fire' && m.cue === 2),
        3000,
        'remoteMsgs cue-fire',
      );
      remoteClient.sendRemoteMessage({ type: 'orbit-toggle', mode: 'circle' });
      await waitForCondition(
        () => hostMsgs.some((m) => m?.type === 'orbit-toggle' && m.mode === 'circle'),
        3000,
        'hostMsgs orbit-toggle',
      );

      // Host -> Remote modulation route mirror (Matrix edits on Desktop mirror to Remote!)
      await host.setModRoute({ id: 'desk->cut', src: 'lfo1', dst: 'cutoff', amount: 0.4 });
      await waitForCondition(
        () => remoteClient.modRoutes.some((r) => r.id === 'desk->cut'),
        3000,
        'remoteClient mirrors host setModRoute',
      );
      await host.removeModRoute('desk->cut');
      await waitForCondition(
        () => !remoteClient.modRoutes.some((r) => r.id === 'desk->cut'),
        3000,
        'remoteClient mirrors host removeModRoute',
      );

      // 4. Shared-port OSCQuery: when remoteUiEnabled + oscQueryEnabled without explicit oscQueryPort,
      //    oscQueryUrl advertises directly on the Remote HTTP port (:4780/__manifold/oscquery)
      const sharedSt = await apiBridge.configure({
        oscEnabled: true,
        oscQueryEnabled: true,
        remoteUiEnabled: true,
        remoteBindAddr: '0.0.0.0',
      });
      assert.ok(
        sharedSt.oscQueryUrl?.includes(`:${sharedSt.remoteUiPort}/__manifold/oscquery`),
        `expected shared-port oscQueryUrl on :${sharedSt.remoteUiPort}, got ${sharedSt.oscQueryUrl}`,
      );

      await host.close();
    });
  } finally {
    await remoteClient?.close().catch(() => {});
    if (remoteWs && remoteWs.readyState <= 1) remoteWs.close();
    oscReceiver.close();
    apiBridge.close();
    await new Promise((r) => apiSrv.close(r));
  }
});

test('Browser MCP end-to-end against real Wasm BrowserDeviceHost: audition_notes produces audio, list_mod_routes tracks set/remove, list_presets & apply_preset work, and live meters populate telemetry', async () => {
  const tmpDir = mkdtempSync(join(tmpdir(), 'manifold-mcp-e2e-'));
  const regPath = join(tmpDir, 'mcp-instances.json');
  const prevReg = process.env.MANIFOLD_MCP_REGISTRY_PATH;
  process.env.MANIFOLD_MCP_REGISTRY_PATH = regPath;

  const apiSrv = await startPreviewServer();
  const apiBridge = createPreviewNetworkBridge({ server: apiSrv });
  const apiBase = `http://127.0.0.1:${apiSrv.address().port}`;
  const realFetch = globalThis.fetch;

  try {
    await withIframeAudioWorklet(async ({ ctx, renderBlocks }) => {
      const wasmFetch = globalThis.fetch;
      globalThis.fetch = (url, init) => {
        const s = typeof url === 'string' ? url : url instanceof URL ? url.href : '';
        if (s.startsWith('http://') || s.startsWith('https://')) {
          return realFetch(url, init);
        }
        return wasmFetch(url, init);
      };

      const device = createRemoteTestInstrument();
      const host = new BrowserDeviceHost(ctx, { bridgeUrl: apiBase });
      await host.prepare(device);
      const st = await host.configureNetwork({
        mcpEnabled: true,
        mcpBindAddr: '127.0.0.1',
        mcpPort: 0,
      });
      assert.equal(st.mcpEnabled, true);
      assert.ok(st.mcpUrl);
      await waitForCondition(
        () => apiBridge.getStatus().hostConnected === true,
        3000,
        'mcp hostConnected',
      );

      const rpc = async (id, name, args = {}) => {
        const resp = await realFetch(st.mcpUrl, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json', connection: 'close' },
          body: JSON.stringify({
            jsonrpc: '2.0',
            id,
            method: 'tools/call',
            params: { name, arguments: args },
          }),
        });
        assert.equal(resp.status, 200);
        const body = await resp.json();
        assert.equal(
          body.result.isError,
          false,
          `MCP tool ${name} failed: ${JSON.stringify(body)}`,
        );
        return body.result.structuredContent;
      };

      // 1. list_presets & apply_preset
      const presetsRes = await rpc(1, 'list_presets');
      assert.deepEqual(
        presetsRes.presets.map((p) => p.name),
        ['Warm Pad', 'Bright Pluck'],
      );
      await rpc(2, 'apply_preset', { name: 'Bright Pluck' });
      await waitForCondition(
        () => Math.abs(host.values.cutoff - 6400) < 1,
        3000,
        'apply_preset Bright Pluck',
      );

      // 2. set_mod_route & remove_mod_route update list_mod_routes live
      await rpc(3, 'set_mod_route', {
        id: 'mcp->cut',
        src: 'lfo1',
        dst: 'cutoff',
        amount: 0.35,
      });
      await waitForCondition(
        () => host.modRoutes.some((r) => r.id === 'mcp->cut'),
        3000,
        'host applied mcp set_mod_route',
      );
      await new Promise((r) => setTimeout(r, 40));
      const routesAfterAdd = await rpc(4, 'list_mod_routes');
      assert.ok(
        routesAfterAdd.modRoutes.some((r) => r.id === 'mcp->cut'),
        `expected mcp->cut in list_mod_routes, got ${JSON.stringify(routesAfterAdd)}`,
      );

      await rpc(5, 'remove_mod_route', { id: 'mcp->cut' });
      await waitForCondition(
        () => !host.modRoutes.some((r) => r.id === 'mcp->cut'),
        3000,
        'host applied mcp remove_mod_route',
      );
      await new Promise((r) => setTimeout(r, 40));
      const routesAfterRemove = await rpc(6, 'list_mod_routes');
      assert.ok(!routesAfterRemove.modRoutes.some((r) => r.id === 'mcp->cut'));

      // 3. audition_notes drives real Wasm MIDI audio + panic silences it
      await rpc(7, 'audition_notes', { notes: [60, 64], on: true, velocity: 110 });
      await new Promise((r) => setTimeout(r, 40));
      const { outL, outR } = renderBlocks(16);
      let sumSq = 0;
      let peak = 0;
      for (let i = 0; i < outL.length; i++) {
        const s = Math.max(Math.abs(outL[i]), Math.abs(outR[i]));
        if (s > peak) peak = s;
        sumSq += outL[i] * outL[i] + outR[i] * outR[i];
      }
      const rms = Math.sqrt(sumSq / (outL.length * 2));
      assert.ok(rms > 0.01, `expected audible Wasm RMS from MCP audition_notes, got ${rms}`);

      // 4. publishNetworkMeters & auto-pump populate read_audio_telemetry / capture_audio_analysis
      assert.equal(host.publishNetworkMeters({ rms, peak, nodeMeters: { master: rms } }), true);
      await new Promise((r) => setTimeout(r, 40));
      const tele = await rpc(8, 'read_audio_telemetry');
      assert.ok(tele.rms > 0.01, `expected live rms > 0.01, got ${tele.rms}`);
      assert.ok(tele.peak >= tele.rms);
      assert.ok(tele.rmsDb > -60);
      assert.equal(tele.nodeMeters?.master, rms);

      // Panic silences active audition notes cleanly
      await rpc(9, 'audition_notes', { panic: true });
      await new Promise((r) => setTimeout(r, 40));
      renderBlocks(64);
      const tail = renderBlocks(8);
      let tailPeak = 0;
      for (let i = 0; i < tail.outL.length; i++) {
        tailPeak = Math.max(tailPeak, Math.abs(tail.outL[i]), Math.abs(tail.outR[i]));
      }
      assert.ok(tailPeak < 1e-3, `expected silence after MCP panic, got peak ${tailPeak}`);

      await host.close();
    });
  } finally {
    apiBridge.close();
    await new Promise((r) => apiSrv.close(r));
    if (prevReg === undefined) delete process.env.MANIFOLD_MCP_REGISTRY_PATH;
    else process.env.MANIFOLD_MCP_REGISTRY_PATH = prevReg;
    rmSync(tmpDir, { recursive: true, force: true });
  }
});

test('Zero-lowering Dumb Remote Client: prepareRemote() hydrates controls/presets/modSources from WS snapshot and batches setControls into one { kind: "parameters" } frame', async () => {
  const apiSrv = await startPreviewServer();
  const apiBridge = createPreviewNetworkBridge({ server: apiSrv });
  const apiBase = `http://127.0.0.1:${apiSrv.address().port}`;
  const realFetch = globalThis.fetch;

  let dumbRemote = null;
  let spyWs = null;
  try {
    await withIframeAudioWorklet(async ({ ctx }) => {
      const wasmFetch = globalThis.fetch;
      globalThis.fetch = (url, init) => {
        const s = typeof url === 'string' ? url : url instanceof URL ? url.href : '';
        if (s.startsWith('http://') || s.startsWith('https://')) {
          return realFetch(url, init);
        }
        return wasmFetch(url, init);
      };

      const device = createRemoteTestInstrument();
      const host = new BrowserDeviceHost(ctx, { bridgeUrl: apiBase });
      await host.prepare(device);
      const st = await host.configureNetwork({
        remoteUiEnabled: true,
        remoteUiPort: 0,
        remoteBindAddr: '127.0.0.1',
      });
      await waitForCondition(
        () => apiBridge.getStatus().hostConnected === true,
        3000,
        'hostConnected',
      );

      // Spy WS to inspect exact frames forwarded across bridge
      const remoteWsUrl = `ws://127.0.0.1:${st.remoteUiPort}/__manifold/ws?role=remote`;
      spyWs = new WebSocket(remoteWsUrl);
      const spyFrames = [];
      await new Promise((resolve, reject) => {
        spyWs.onopen = () => {
          spyWs.send(JSON.stringify({ kind: 'hello', role: 'remote' }));
          resolve();
        };
        spyWs.onerror = reject;
      });
      spyWs.onmessage = (ev) => {
        try {
          spyFrames.push(JSON.parse(String(ev.data)));
        } catch {}
      };
      await new Promise((r) => setTimeout(r, 40));
      spyFrames.length = 0;

      // Boot Dumb Remote Client with ZERO device argument (no lowerDevice(), no AudioContext!)
      dumbRemote = new BrowserDeviceHost(null, {
        remoteClient: true,
        remoteWsUrl,
      });
      await dumbRemote.prepare(); // delegates to prepareRemote() automatically!
      assert.equal(dumbRemote.ready, true);
      assert.ok(dumbRemote.controls.cutoff, 'cutoff hydrated from WS snapshot');
      assert.equal(
        dumbRemote.controls.cutoff.scale,
        'log',
        'log scale preserved across WS snapshot',
      );
      assert.ok(dumbRemote.controls.morphX, 'morphX hydrated from WS snapshot');
      assert.deepEqual(
        dumbRemote.presets.map((p) => p.name),
        ['Warm Pad', 'Bright Pluck'],
      );
      assert.ok(dumbRemote.modSources.some((s) => s.key === 'lfo1'));

      // Verify lazy values snapshot preserves strict identity when unchanged
      const snapA = dumbRemote.values;
      const snapB = dumbRemote.values;
      assert.equal(snapA, snapB);

      // Multi-control setControls() emits ONE batched { kind: 'parameters' } frame
      await dumbRemote.setControls({ morphX: 0.72, morphY: 0.28, cutoff: 3200 });
      assert.notEqual(dumbRemote.values, snapA);

      await waitForCondition(
        () =>
          Math.abs(host.values.morphX - 0.72) < 1e-4 &&
          Math.abs(host.values.morphY - 0.28) < 1e-4 &&
          Math.abs(host.values.cutoff - 3200) < 1,
        3000,
        'host applied batched parameters',
      );
      await new Promise((r) => setTimeout(r, 60));

      const batchedFrames = spyFrames.filter((f) => f.kind === 'parameters');
      const singleFrames = spyFrames.filter((f) => f.kind === 'parameter');
      assert.equal(
        batchedFrames.length,
        1,
        'expected exactly 1 batched { kind: "parameters" } frame',
      );
      assert.equal(singleFrames.length, 0, 'expected 0 individual { kind: "parameter" } frames');
      assert.equal(Object.keys(batchedFrames[0].values).length, 3);

      await dumbRemote.close();
      assert.equal(dumbRemote.ready, false);
      await host.close();
    });
  } finally {
    await dumbRemote?.close().catch(() => {});
    if (spyWs && spyWs.readyState <= 1) spyWs.close();
    apiBridge.close();
    await new Promise((r) => apiSrv.close(r));
  }
});

test('Multi-touch UI controls: second finger (isPrimary: false) drives a second control simultaneously while per-control ownership ignores stray extra fingers on the same control', () => {
  const makeFakeEl = () => {
    const listeners = new Map();
    const attrs = new Map();
    const classes = new Set();
    const children = [];
    const el = {
      style: {},
      dataset: {},
      children,
      classList: {
        add: (...names) => names.forEach((n) => classes.add(n)),
        remove: (...names) => names.forEach((n) => classes.delete(n)),
        toggle: (n, force) => (force ? classes.add(n) : classes.delete(n)),
        contains: (n) => classes.has(n),
      },
      setAttribute: (k, v) => attrs.set(k, String(v)),
      getAttribute: (k) => attrs.get(k) ?? null,
      addEventListener: (type, fn) => {
        if (!listeners.has(type)) listeners.set(type, new Set());
        listeners.get(type).add(fn);
      },
      removeEventListener: (type, fn) => listeners.get(type)?.delete(fn),
      dispatch: (type, ev) => {
        for (const fn of [...(listeners.get(type) ?? [])]) fn(ev);
      },
      getBoundingClientRect: () => ({
        left: 0,
        top: 0,
        width: 200,
        height: 24,
        right: 200,
        bottom: 24,
      }),
      setPointerCapture: () => {},
      releasePointerCapture: () => {},
      replaceChildren: (...nodes) => {
        children.length = 0;
        children.push(...nodes);
      },
      append: (...nodes) => children.push(...nodes),
      appendChild: (n) => {
        children.push(n);
        return n;
      },
      ownerDocument: null,
    };
    return el;
  };

  // 1. bindContinuousDrag accepts simultaneous Finger 1 (isPrimary: true) on A and Finger 2 (isPrimary: false) on B
  const elA = makeFakeEl();
  const elB = makeFakeEl();
  const movesA = [];
  const movesB = [];
  const cleanA = bindContinuousDrag(elA, { onMove: (e) => movesA.push([e.pointerId, e.clientX]) });
  const cleanB = bindContinuousDrag(elB, { onMove: (e) => movesB.push([e.pointerId, e.clientX]) });

  elA.dispatch('pointerdown', {
    pointerId: 1,
    isPrimary: true,
    pointerType: 'touch',
    clientX: 10,
    preventDefault() {},
  });
  // Second finger on B has isPrimary: false -> MUST be accepted!
  elB.dispatch('pointerdown', {
    pointerId: 2,
    isPrimary: false,
    pointerType: 'touch',
    clientX: 50,
    preventDefault() {},
  });
  // Third finger on A while pointer 1 owns A -> MUST be ignored!
  elA.dispatch('pointerdown', {
    pointerId: 3,
    isPrimary: false,
    pointerType: 'touch',
    clientX: 190,
    preventDefault() {},
  });

  elA.dispatch('pointermove', { pointerId: 1, isPrimary: true, clientX: 40, preventDefault() {} });
  elA.dispatch('pointermove', {
    pointerId: 3,
    isPrimary: false,
    clientX: 195,
    preventDefault() {},
  });
  elB.dispatch('pointermove', {
    pointerId: 2,
    isPrimary: false,
    clientX: 120,
    preventDefault() {},
  });

  assert.deepEqual(movesA, [[1, 40]], 'A tracks only its owning pointer 1');
  assert.deepEqual(movesB, [[2, 120]], 'B accepts non-primary finger 2 simultaneously');
  cleanA();
  cleanB();

  // 2. mountCompactSlider accepts isPrimary: false on Finger 2
  const fakeDoc = {
    createElement: () => makeFakeEl(),
    getElementById: () => ({ id: 'mf-dom-controls-css' }),
    head: { appendChild() {} },
    body: { appendChild() {} },
  };
  const sliderEl = makeFakeEl();
  sliderEl.ownerDocument = fakeDoc;
  const values = [];
  const slider = mountCompactSlider(sliderEl, {
    label: 'Cutoff',
    min: 0,
    max: 1,
    value: 0.2,
    onChange: (v) => values.push(v),
  });
  sliderEl.dispatch('pointerdown', {
    pointerId: 2,
    isPrimary: false,
    pointerType: 'touch',
    clientX: 40,
    shiftKey: false,
    preventDefault() {},
  });
  sliderEl.dispatch('pointermove', {
    pointerId: 2,
    isPrimary: false,
    pointerType: 'touch',
    clientX: 140,
    shiftKey: false,
    preventDefault() {},
  });
  assert.ok(
    values.length > 0 && values.at(-1) > 0.5,
    `expected slider to drag with Finger 2 (isPrimary: false), got ${JSON.stringify(values)}`,
  );
  slider.destroy();
});

test('PreviewBridge security: loopback MCP rejects hostile Host/Origin headers and remote WS cannot overwrite host metadata', async () => {
  const srv = await startPreviewServer();
  const bridge = createPreviewNetworkBridge({
    server: srv,
    getDeviceMetadata: () => ({
      name: 'SecureSynth',
      controls: [{ path: '/cutoff', label: 'Cutoff', min: 20, max: 20000, default: 1000 }],
    }),
  });
  const { port } = srv.address();

  let remoteWs = null;
  try {
    const st = await bridge.configure({
      mcpEnabled: true,
      mcpPort: 0,
      mcpBindAddr: '127.0.0.1',
      remoteUiEnabled: true,
      remoteUiPort: 0,
      remoteBindAddr: '127.0.0.1',
    });
    assert.equal(st.mcpEnabled, true);
    const mcpPort = st.mcpPort;
    assert.ok(mcpPort > 0);

    // 1. Hostile Origin on loopback MCP must be rejected with 403 (DNS-rebinding protection).
    const badOrigin = await fetch(`http://127.0.0.1:${mcpPort}/mcp`, {
      method: 'POST',
      headers: {
        'content-type': 'application/json',
        origin: 'https://evil.example',
        connection: 'close',
      },
      body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/list', params: {} }),
    });
    assert.equal(badOrigin.status, 403);
    await badOrigin.text();

    // 2. Hostile Host header on loopback MCP must be rejected with 403.
    const rawHostReject = await new Promise((resolve, reject) => {
      const req = httpRequest(
        {
          hostname: '127.0.0.1',
          port: mcpPort,
          path: '/mcp',
          method: 'POST',
          headers: {
            Host: 'evil.example:8080',
            'Content-Type': 'application/json',
            Connection: 'close',
          },
        },
        (res) => {
          res.resume();
          res.on('end', () => resolve(res.statusCode));
        },
      );
      req.on('error', reject);
      req.end(JSON.stringify({ jsonrpc: '2.0', id: 2, method: 'tools/list', params: {} }));
    });
    assert.equal(rawHostReject, 403);

    // 3. A remote WS client sending `hello` with spoofed `name` / `controls` / `appOrigin`
    //    must NOT overwrite host metadata.
    remoteWs = new WebSocket(`ws://127.0.0.1:${port}/__manifold/ws?role=remote`);
    const snapshots = [];
    remoteWs.addEventListener('message', (ev) => {
      try {
        const msg = JSON.parse(String(ev.data));
        if (msg.kind === 'snapshot') snapshots.push(msg);
      } catch {}
    });
    await new Promise((r) => remoteWs.addEventListener('open', r, { once: true }));
    await waitForCondition(() => snapshots.length >= 1, 2000, 'initial remote snapshot');
    remoteWs.send(
      JSON.stringify({
        kind: 'hello',
        role: 'remote',
        name: 'HijackedName',
        appOrigin: 'http://127.0.0.1:9999',
        controls: [{ path: '/pwned', label: 'Pwned', min: 0, max: 1, default: 0 }],
      }),
    );
    await waitForCondition(() => snapshots.length >= 2, 2000, 'post-hello snapshot');
    const after = snapshots.at(-1);
    assert.equal(after.name, 'SecureSynth');
    assert.equal(after.controls.length, 1);
    assert.equal(after.controls[0].path, '/cutoff');
  } finally {
    if (remoteWs && remoteWs.readyState <= 1) remoteWs.close();
    bridge.close();
    await new Promise((r) => srv.close(r));
  }
});

test('Remote Client telemetry: live Host meters + CPU relay through preview-bridge into getRemoteMeters/onRemoteMeters/readCpuTelemetry/getQualityReport and Full UI bridge exposes manifold-remote-status event', async () => {
  const srv = await startPreviewServer();
  const bridge = createPreviewNetworkBridge({
    server: srv,
    getDeviceMetadata: () => ({
      name: 'VigorRemote',
      controls: [{ path: '/cutoff', label: 'Cutoff', min: 20, max: 20000, default: 1200 }],
    }),
  });
  const { port } = srv.address();

  let hostWs = null;
  let remoteHost = null;
  try {
    const st = await bridge.configure({
      remoteUiEnabled: true,
      remoteUiPort: 0,
      remoteBindAddr: '127.0.0.1',
    });
    assert.ok(st.remoteFullUiUrl);

    // 1. Verify injected Full Plugin UI bridge exposes __MANIFOLD_REMOTE_STATUS__ and dispatches manifold-remote-status.
    const fullRes = await fetch(st.remoteFullUiUrl, { headers: { connection: 'close' } });
    assert.equal(fullRes.status, 200);
    const fullHtml = await fullRes.text();
    assert.ok(fullHtml.includes('window.__MANIFOLD_REMOTE_STATUS__'));
    assert.ok(fullHtml.includes("new CustomEvent('manifold-remote-status'"));

    // 2. Connect a simulated Host WS and a zero-lowering Remote Client.
    hostWs = new WebSocket(`ws://127.0.0.1:${port}/__manifold/ws?role=host`);
    await new Promise((r) => hostWs.addEventListener('open', r, { once: true }));
    hostWs.send(
      JSON.stringify({
        kind: 'hello',
        role: 'host',
        name: 'VigorRemote',
        controls: [{ path: '/cutoff', label: 'Cutoff', min: 20, max: 20000, default: 1200 }],
        values: { cutoff: 1200 },
      }),
    );

    remoteHost = new BrowserDeviceHost(null, {
      remoteClient: true,
      remoteWsUrl: `ws://127.0.0.1:${port}/__manifold/ws?role=remote`,
    });
    await remoteHost.prepareRemote({ timeoutMs: 2000 });

    const seen = [];
    const unsub = remoteHost.onRemoteMeters((m) => seen.push(m));

    // 3. Push active Host meters + CPU load (34% load, Live tier, 1 overload event).
    hostWs.send(
      JSON.stringify({
        kind: 'meters',
        rms: 0.42,
        peak: 0.88,
        nodeMeters: { out: [0.42, 0.88] },
        cpu: {
          avgCpuLoad: 0.34,
          avgBlockUs: 907,
          lastBlockUs: 920,
          peakBlockUs: 1240,
          quantumUs: 2667,
          overloadLevel: 1,
          overloadEvents: 2,
          overrunCount: 1,
          mode: 'auto',
          effectiveTier: 'live',
          offline: false,
        },
      }),
    );

    await waitForCondition(
      () => remoteHost.getRemoteMeters().rms > 0.4,
      2000,
      'remote received active meters + cpu',
    );
    const activeMeters = remoteHost.getRemoteMeters();
    assert.ok(Math.abs(activeMeters.rms - 0.42) < 1e-6);
    assert.ok(Math.abs(activeMeters.peak - 0.88) < 1e-6);
    assert.deepEqual(activeMeters.nodeMeters, { out: [0.42, 0.88] });

    const cpu = remoteHost.readCpuTelemetry();
    assert.ok(Math.abs(cpu.avgCpuLoad - 0.34) < 1e-6);
    assert.equal(cpu.avgBlockUs, 907);
    assert.equal(cpu.peakBlockUs, 1240);
    assert.equal(cpu.overloadLevel, 1);
    assert.equal(cpu.overloadEvents, 2);
    assert.equal(cpu.overrunCount, 1);

    const report = remoteHost.getQualityReport();
    assert.equal(report.mode, 'auto');
    assert.equal(report.effectiveTier, 1);
    assert.ok(Math.abs(report.avgCpuLoad - 0.34) < 1e-6);
    assert.equal(report.overloadLevel, 1);
    assert.equal(report.remote, true);

    const tap = await remoteHost.readTap('out', 64);
    assert.ok(Math.abs(tap.rmsL - 0.42) < 1e-6);
    assert.ok(Math.abs(tap.peakL - 0.88) < 1e-6);

    // 4. Push idle drop-back to 0% CPU and 0 RMS — verify it drops cleanly without freezing.
    const seenBeforeIdle = seen.length;
    hostWs.send(
      JSON.stringify({
        kind: 'meters',
        rms: 0,
        peak: 0,
        cpu: {
          avgCpuLoad: 0,
          avgBlockUs: 0,
          lastBlockUs: 0,
          peakBlockUs: 1240,
          quantumUs: 2667,
          overloadLevel: 0,
          overloadEvents: 2,
          overrunCount: 1,
          mode: 'auto',
          effectiveTier: 'studio',
          offline: false,
        },
      }),
    );
    await waitForCondition(
      () => seen.length > seenBeforeIdle && remoteHost.getRemoteMeters().rms === 0,
      2000,
      'remote received idle drop-back',
    );
    assert.equal(remoteHost.getRemoteMeters().rms, 0);
    assert.equal(remoteHost.readCpuTelemetry().avgCpuLoad, 0);
    assert.equal(remoteHost.getQualityReport().effectiveTier, 0);

    unsub();
  } finally {
    await remoteHost?.close().catch(() => {});
    if (hostWs && hostWs.readyState <= 1) hostWs.close();
    bridge.close();
    await new Promise((r) => srv.close(r));
  }
});

test('Hub plugin switch race: Remote connected before Host switches Device A -> Device B re-hydrates catalog, resets stale state, and syncs bidirectionally', async () => {
  const srv = await startPreviewServer();
  const bridge = createPreviewNetworkBridge({ server: srv });
  const { port } = srv.address();

  let hostAWs = null;
  let hostBWs = null;
  let hostCWs = null;
  let spyWs = null;
  let remoteHost = null;

  try {
    await bridge.configure({
      remoteUiEnabled: true,
      remoteUiPort: 0,
      remoteBindAddr: '127.0.0.1',
    });
    const waitOpen = (ws) =>
      new Promise((resolve, reject) => {
        ws.addEventListener('open', resolve, { once: true });
        ws.addEventListener(
          'error',
          (err) => reject(new Error(`WS error: ${err?.message ?? 'failed'}`)),
          {
            once: true,
          },
        );
      });

    // 1. Host A (CurveBox) connects first and populates bridge state.
    hostAWs = new WebSocket(`ws://127.0.0.1:${port}/__manifold/ws?role=host`);
    await waitOpen(hostAWs);
    hostAWs.send(
      JSON.stringify({
        kind: 'hello',
        role: 'host',
        name: 'CurveBox',
        appPath: '/apps/curvebox/',
        controls: [
          { path: '/curveMix', label: 'Curve Mix', min: 0, max: 1, default: 0.5 },
          { path: '/drive', label: 'Drive', min: 0, max: 1, default: 0.2 },
        ],
        presets: [{ name: 'Pump Init' }],
        modSources: [{ key: 'lfo1', label: 'LFO 1', bipolar: true }],
        values: { '/curveMix': 0.75, '/drive': 0.4 },
        morphEditorMeta: { kind: 'curve-meta' },
        morphBankSlots: [3],
        appState: { tab: 'curve', presetId: 'pump-1' },
      }),
    );

    // Spy remote to inspect raw bridge snapshots too.
    const spySnapshots = [];
    spyWs = new WebSocket(`ws://127.0.0.1:${port}/__manifold/ws?role=remote`);
    spyWs.addEventListener('message', (ev) => {
      try {
        const msg = JSON.parse(String(ev.data));
        if (msg.kind === 'snapshot') spySnapshots.push(msg);
      } catch {}
    });
    await waitOpen(spyWs);
    spyWs.send(JSON.stringify({ kind: 'hello', role: 'remote' }));
    await waitForCondition(
      () => spySnapshots.some((s) => s.name === 'CurveBox'),
      2000,
      'spy saw CurveBox snapshot',
    );

    // 2. Tablet Remote navigates to Plugin B early and connects while bridge still holds Plugin A.
    remoteHost = new BrowserDeviceHost(null, {
      remoteClient: true,
      remoteWsUrl: `ws://127.0.0.1:${port}/__manifold/ws?role=remote`,
    });
    await remoteHost.prepareRemote({ timeoutMs: 2000 });
    assert.equal(remoteHost.toPresentation().name, 'CurveBox');
    assert.equal(remoteHost.values.curveMix, 0.75);
    assert.equal(remoteHost.values.drive, 0.4);
    assert.deepEqual(remoteHost.getRemoteAppState(), { tab: 'curve', presetId: 'pump-1' });

    // Attach listeners after prepareRemote (matching a real mounted Plugin B Remote UI).
    const controlEvents = [];
    const appStateEvents = [];
    const unsubCtrl = remoteHost.onControl((ev) =>
      controlEvents.push({ name: ev.name, value: ev.value }),
    );
    const unsubApp = remoteHost.onRemoteAppState((st) => appStateEvents.push(st));

    // 3. Desktop navigates to Plugin B and immediately updates upstreamAppPath via configure()
    // before Wasm finishes booting — verify HEAD / flips immediately without waiting for Host hello.
    const preSwitchStatus = await bridge.configure({ upstreamAppPath: '/apps/true-q/' });
    assert.ok(preSwitchStatus.remoteUiPort > 0);
    const headRes = await fetch(`http://127.0.0.1:${preSwitchStatus.remoteUiPort}/`, {
      method: 'HEAD',
      redirect: 'manual',
      headers: { connection: 'close' },
    });
    assert.equal(headRes.status, 302);
    assert.equal(headRes.headers.get('location'), '/apps/true-q/');

    // Desktop unloads Host A and boots Host B (True-Q) with a different catalog + colliding key.
    hostAWs.close();
    const hostBInbound = [];
    hostBWs = new WebSocket(`ws://127.0.0.1:${port}/__manifold/ws?role=host`);
    hostBWs.addEventListener('message', (ev) => {
      try {
        hostBInbound.push(JSON.parse(String(ev.data)));
      } catch {}
    });
    await waitOpen(hostBWs);
    hostBWs.send(
      JSON.stringify({
        kind: 'hello',
        role: 'host',
        name: 'True-Q',
        appPath: '/apps/true-q/',
        controls: [
          {
            path: '/band1Freq',
            label: 'Band 1 Freq',
            min: 20,
            max: 20000,
            default: 500,
            scale: 'log',
          },
          { path: '/band1Gain', label: 'Band 1 Gain', min: -24, max: 24, default: 0 },
          { path: '/curveMix', label: 'Curve Mix', min: 0, max: 1, default: 0.1 },
        ],
        presets: [{ name: 'Vocal Air' }],
        values: { '/band1Freq': 880, '/band1Gain': 4.5, '/curveMix': 0.2 },
        appState: { activeBand: 1 },
      }),
    );

    await waitForCondition(
      () => remoteHost.toPresentation().name === 'True-Q' && remoteHost.values.band1Freq === 880,
      2000,
      'remote re-hydrated True-Q catalog and values',
    );

    // Bridge snapshot carried appPath and cleared Plugin A's stale morph/values/modSources.
    const trueQSnap = spySnapshots.findLast((s) => s.name === 'True-Q');
    assert.ok(trueQSnap, 'True-Q snapshot broadcast');
    assert.equal(trueQSnap.appPath, '/apps/true-q/');
    assert.equal(trueQSnap.values['/drive'], undefined);
    assert.equal(trueQSnap.morphEditorMeta, null);
    assert.deepEqual(trueQSnap.morphBankSlots, []);
    assert.deepEqual(trueQSnap.modSources, []);

    // Remote catalog rebuilt cleanly and notified onControl without echoing back to Host B.
    assert.equal(remoteHost.controls.drive, undefined);
    assert.equal(remoteHost.values.drive, undefined);
    assert.equal(remoteHost.controls.band1Freq.scale, 'log');
    assert.equal(remoteHost.values.band1Freq, 880);
    assert.equal(remoteHost.values.band1Gain, 4.5);
    assert.equal(remoteHost.values.curveMix, 0.2);
    assert.deepEqual(
      remoteHost.presets.map((p) => p.name),
      ['Vocal Air'],
    );
    assert.equal(remoteHost.modSources.length, 0);
    assert.deepEqual(remoteHost.getRemoteAppState(), { activeBand: 1 });
    assert.ok(controlEvents.some((e) => e.name === 'band1Freq' && e.value === 880));
    assert.ok(controlEvents.some((e) => e.name === 'band1Gain' && e.value === 4.5));
    assert.ok(controlEvents.some((e) => e.name === 'curveMix' && e.value === 0.2));
    assert.ok(appStateEvents.some((s) => s?.activeBand === 1));
    await new Promise((r) => setTimeout(r, 80));
    assert.equal(
      hostBInbound.filter((m) => m.kind === 'parameter' || m.kind === 'parameters').length,
      0,
      'hydration must not echo parameters back to Host B',
    );

    // 4. Verify bidirectional setControl + appState sync on Device B.
    await remoteHost.setControl('band1Freq', 1200);
    await waitForCondition(
      () =>
        hostBInbound.some(
          (m) => m.kind === 'parameter' && m.path === '/band1Freq' && m.value === 1200,
        ),
      2000,
      'Host B received Remote setControl on band1Freq',
    );

    hostBWs.send(JSON.stringify({ kind: 'parameter', path: '/band1Gain', value: -3 }));
    await waitForCondition(
      () => remoteHost.values.band1Gain === -3,
      2000,
      'Remote received Host B parameter update on band1Gain',
    );

    hostBWs.send(JSON.stringify({ kind: 'app-state', state: { activeBand: 2 } }));
    await waitForCondition(
      () => remoteHost.getRemoteAppState()?.activeBand === 2,
      2000,
      'Remote received Host B app-state update',
    );

    // 5. Switch to Host C omitting appState and presets — verify bridge + remote reset both cleanly.
    hostBWs.close();
    hostCWs = new WebSocket(`ws://127.0.0.1:${port}/__manifold/ws?role=host`);
    await waitOpen(hostCWs);
    hostCWs.send(
      JSON.stringify({
        kind: 'hello',
        role: 'host',
        name: 'Vigor',
        appPath: '/apps/vigor/',
        controls: [{ path: '/cutoff', label: 'Cutoff', min: 20, max: 20000, default: 1200 }],
        values: { '/cutoff': 2400 },
      }),
    );

    await waitForCondition(
      () => remoteHost.toPresentation().name === 'Vigor' && remoteHost.values.cutoff === 2400,
      2000,
      'Remote re-hydrated Host C',
    );
    assert.equal(remoteHost.values.band1Freq, undefined);
    assert.equal(remoteHost.presets.length, 0);
    assert.equal(remoteHost.getRemoteAppState(), null);

    unsubCtrl();
    unsubApp();
  } finally {
    await remoteHost?.close().catch(() => {});
    if (spyWs && spyWs.readyState <= 1) spyWs.close();
    if (hostAWs && hostAWs.readyState <= 1) hostAWs.close();
    if (hostBWs && hostBWs.readyState <= 1) hostBWs.close();
    if (hostCWs && hostCWs.readyState <= 1) hostCWs.close();
    bridge.close();
    await new Promise((r) => srv.close(r));
  }
});
