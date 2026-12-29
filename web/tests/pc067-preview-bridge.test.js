import assert from 'node:assert/strict';
import dgram from 'node:dgram';
import http from 'node:http';
import { describe, it } from 'node:test';
import {
  createPreviewNetworkBridge,
  decodeOscPacket,
  encodeOscBundle,
  encodeOscMessage,
} from '../../packages/manifold/cli/preview-bridge.js';
import { BrowserDeviceHost } from '../../packages/manifold/device-browser.js';
import { pluginRuntime } from '../src/plugin-runtime.js';

function startHttpServer() {
  const server = http.createServer();
  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => {
      server.removeListener('error', reject);
      const { port } = server.address();
      resolve({ server, port, baseUrl: `http://127.0.0.1:${port}` });
    });
  });
}

function closeHttpServer(server) {
  return new Promise((resolve) => {
    try {
      server.closeAllConnections?.();
    } catch {}
    server.close(() => resolve());
  });
}

function connectWs(url) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(url);
    const queue = [];
    const waiters = [];

    ws.addEventListener('message', (ev) => {
      const parsed = JSON.parse(String(ev.data));
      if (waiters.length > 0) {
        const next = waiters.shift();
        next(parsed);
      } else {
        queue.push(parsed);
      }
    });

    const handle = {
      ws,
      nextMessage(predicate = () => true, timeoutMs = 2000) {
        return new Promise((res, rej) => {
          const idx = queue.findIndex(predicate);
          if (idx >= 0) {
            res(queue.splice(idx, 1)[0]);
            return;
          }
          const timer = setTimeout(() => {
            const wIdx = waiters.indexOf(onMsg);
            if (wIdx >= 0) waiters.splice(wIdx, 1);
            rej(new Error('Timed out waiting for WebSocket message'));
          }, timeoutMs);
          function onMsg(msg) {
            if (predicate(msg)) {
              clearTimeout(timer);
              res(msg);
            } else {
              queue.push(msg);
              waiters.push(onMsg);
            }
          }
          waiters.push(onMsg);
        });
      },
      waitClose(timeoutMs = 2000) {
        if (ws.readyState === WebSocket.CLOSED) return Promise.resolve();
        return new Promise((res, rej) => {
          const timer = setTimeout(
            () => rej(new Error('Timed out waiting for WS close')),
            timeoutMs,
          );
          ws.addEventListener(
            'close',
            () => {
              clearTimeout(timer);
              res();
            },
            { once: true },
          );
        });
      },
      close() {
        try {
          ws.close();
        } catch {}
      },
    };

    const timer = setTimeout(() => reject(new Error('Timed out opening WebSocket')), 2000);
    ws.addEventListener(
      'open',
      () => {
        clearTimeout(timer);
        resolve(handle);
      },
      { once: true },
    );
    ws.addEventListener(
      'error',
      () => {
        clearTimeout(timer);
        reject(new Error(`WebSocket connection failed: ${url}`));
      },
      { once: true },
    );
  });
}

function sendUdpPacket(port, buf) {
  return new Promise((resolve, reject) => {
    const sock = dgram.createSocket('udp4');
    sock.send(buf, port, '127.0.0.1', (err) => {
      sock.close();
      if (err) reject(err);
      else resolve();
    });
  });
}

describe('PC-067b: Pure-JS OSC 1.0 codec', () => {
  it('round-trips float32, int32, string, boolean, and #bundle packets', () => {
    const msgBuf = encodeOscMessage('/synth/cutoff', [
      { type: 'f', value: 880.25 },
      42,
      'resonant-filter',
      true,
      false,
    ]);
    assert.equal(msgBuf.length % 4, 0, 'OSC packet length must be 4-byte aligned');

    const decoded = decodeOscPacket(msgBuf);
    assert.equal(decoded.kind, 'message');
    assert.equal(decoded.address, '/synth/cutoff');
    assert.equal(decoded.types, 'fisTF');
    assert.ok(Math.abs(decoded.args[0] - 880.25) < 1e-4);
    assert.equal(decoded.args[1], 42);
    assert.equal(decoded.args[2], 'resonant-filter');
    assert.equal(decoded.args[3], true);
    assert.equal(decoded.args[4], false);

    // Bundle with mixed messages and nested bundle
    const nested = encodeOscBundle([{ address: '/nested/flag', args: [true] }], 99n);
    const bundleBuf = encodeOscBundle(
      [
        { address: '/cutoff', args: [{ type: 'f', value: 1200.5 }] },
        { address: '/mode', args: [3, 'warm'] },
        nested,
      ],
      123456n,
    );
    const decodedBundle = decodeOscPacket(bundleBuf);
    assert.equal(decodedBundle.kind, 'bundle');
    assert.equal(decodedBundle.timetag, 123456n);
    assert.equal(decodedBundle.elements.length, 3);
    assert.equal(decodedBundle.elements[0].address, '/cutoff');
    assert.ok(Math.abs(decodedBundle.elements[0].args[0] - 1200.5) < 1e-4);
    assert.deepEqual(decodedBundle.elements[1].args, [3, 'warm']);
    assert.equal(decodedBundle.elements[2].kind, 'bundle');
    assert.equal(decodedBundle.elements[2].elements[0].address, '/nested/flag');
    assert.deepEqual(decodedBundle.elements[2].elements[0].args, [true]);

    assert.throws(() => decodeOscPacket(Buffer.from('bad')));
    assert.throws(() => encodeOscMessage('no-leading-slash', [1]));
  });
});

describe('PC-067b: Opt-in preview local OSC / OSCQuery / Remote Touch WS bridge', () => {
  const sampleMeta = () => ({
    name: 'Test Acid Synth',
    controls: [
      {
        key: 'cutoff',
        path: '/cutoff',
        label: 'Filter Cutoff',
        min: 20,
        max: 20000,
        default: 440,
        unit: 'Hz',
        group: 'Filter',
      },
      {
        key: 'reso',
        path: '/reso',
        label: 'Resonance',
        min: 0,
        max: 1,
        default: 0.25,
        group: 'Filter',
      },
      {
        key: 'bypass',
        path: '/bypass',
        label: 'Bypass',
        min: 0,
        max: 1,
        default: 0,
        discrete: true,
      },
    ],
  });

  it('starts strictly OFF and rejects /__manifold/remote, /__manifold/oscquery, and /__manifold/ws', async () => {
    const { server, baseUrl, port } = await startHttpServer();
    const bridge = createPreviewNetworkBridge({ server, getDeviceMetadata: sampleMeta });
    try {
      const statusRes = await fetch(`${baseUrl}/__manifold/network/status`);
      assert.equal(statusRes.status, 200);
      const status = await statusRes.json();
      assert.equal(status.active, false);
      assert.equal(status.oscEnabled, false);
      assert.equal(status.oscPort, 0);
      assert.equal(status.oscQueryEnabled, false);
      assert.equal(status.oscQueryUrl, null);
      assert.equal(status.remoteUiEnabled, false);
      assert.equal(status.remoteUiUrl, null);
      assert.equal(status.remoteClients, 0);
      assert.equal(status.paramCount, 3);
      assert.equal(status.error, null);

      const remoteRes = await fetch(`${baseUrl}/__manifold/remote`);
      assert.equal(remoteRes.status, 403);

      const oscqRes = await fetch(`${baseUrl}/__manifold/oscquery`);
      assert.equal(oscqRes.status, 403);

      await assert.rejects(() => connectWs(`ws://127.0.0.1:${port}/__manifold/ws?role=host`));
    } finally {
      bridge.close();
      await closeHttpServer(server);
    }
  });

  it('enables OSC, OSCQuery, and Remote Touch WS, relays real UDP OSC & remote edits, and tears down cleanly', async () => {
    const { server, baseUrl, port } = await startHttpServer();
    const bridge = createPreviewNetworkBridge({ server, getDeviceMetadata: sampleMeta });

    // Create a real UDP feedback receiver to verify outbound OSC feedback as well.
    const feedbackSock = dgram.createSocket('udp4');
    const feedbackPackets = [];
    await new Promise((res) => feedbackSock.bind(0, '127.0.0.1', res));
    const feedbackPort = feedbackSock.address().port;
    feedbackSock.on('message', (msg) => {
      feedbackPackets.push(decodeOscPacket(msg));
    });

    let hostWs = null;
    let remoteWs = null;
    try {
      const cfgRes = await fetch(`${baseUrl}/__manifold/network/configure`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          oscEnabled: true,
          oscPort: 0,
          oscQueryEnabled: true,
          remoteUiEnabled: true,
          oscFeedbackTarget: `127.0.0.1:${feedbackPort}`,
        }),
      });
      assert.equal(cfgRes.status, 200);
      const status = await cfgRes.json();
      assert.equal(status.active, true);
      assert.equal(status.oscEnabled, true);
      assert.ok(status.oscPort > 0, 'UDP OSC socket must bind an ephemeral port');
      assert.equal(status.oscQueryEnabled, true);
      assert.ok(status.oscQueryUrl.includes('/__manifold/oscquery'));
      assert.equal(status.remoteUiEnabled, true);
      assert.ok(status.remoteUiUrl.includes('/__manifold/remote'));
      assert.equal(status.paramCount, 3);
      assert.equal(status.error, null);

      // 1. OSCQuery JSON exposes HOST_INFO and CONTENTS with RANGE/UNIT/DESCRIPTION
      const oscqRes = await fetch(`${baseUrl}/__manifold/oscquery`);
      assert.equal(oscqRes.status, 200);
      const oscq = await oscqRes.json();
      assert.equal(oscq.HOST_INFO.NAME, 'Test Acid Synth');
      assert.equal(oscq.HOST_INFO.OSC_PORT, status.oscPort);
      assert.equal(oscq.HOST_INFO.OSC_TRANSPORT, 'UDP');
      assert.equal(oscq.CONTENTS.cutoff.FULL_PATH, '/cutoff');
      assert.equal(oscq.CONTENTS.cutoff.DESCRIPTION, 'Filter Cutoff');
      assert.equal(oscq.CONTENTS.cutoff.TYPE, 'f');
      assert.deepEqual(oscq.CONTENTS.cutoff.RANGE, [{ MIN: 20, MAX: 20000 }]);
      assert.deepEqual(oscq.CONTENTS.cutoff.UNIT, ['Hz']);
      assert.deepEqual(oscq.CONTENTS.cutoff.VALUE, [440]);
      assert.equal(oscq.CONTENTS.bypass.TYPE, 'i');

      const hostInfoRes = await fetch(`${baseUrl}/__manifold/oscquery?HOST_INFO`);
      assert.equal(hostInfoRes.status, 200);
      const hostInfo = await hostInfoRes.json();
      assert.equal(hostInfo.OSC_PORT, status.oscPort);

      // 2. Remote Touch HTML page served offline
      const remoteRes = await fetch(`${baseUrl}/__manifold/remote`);
      assert.equal(remoteRes.status, 200);
      assert.match(remoteRes.headers.get('content-type'), /text\/html/);
      const html = await remoteRes.text();
      assert.match(html, /Test Acid Synth/);
      assert.match(html, /XY Stage Pad/);
      assert.match(html, /\/__manifold\/ws\?role=remote/);

      // 3. Connect host WS and remote Touch WS
      hostWs = await connectWs(`ws://127.0.0.1:${port}/__manifold/ws?role=host`);
      remoteWs = await connectWs(`ws://127.0.0.1:${port}/__manifold/ws?role=remote`);
      const snap = await remoteWs.nextMessage((m) => m.kind === 'snapshot');
      assert.equal(snap.name, 'Test Acid Synth');
      assert.equal(snap.controls.length, 3);
      assert.equal(snap.values['/cutoff'], 440);

      const statusWithClient = await (await fetch(`${baseUrl}/__manifold/network/status`)).json();
      assert.equal(statusWithClient.remoteClients, 1);

      // 4. Send real UDP OSC packet `/cutoff 880.0` -> relayed to host & remote WS clients
      const oscPacket = encodeOscMessage('/cutoff', [{ type: 'f', value: 880.0 }]);
      await sendUdpPacket(status.oscPort, oscPacket);

      const hostOscMsg = await hostWs.nextMessage(
        (m) => m.kind === 'parameter' && m.path === '/cutoff',
      );
      assert.equal(hostOscMsg.value, 880);
      assert.equal(hostOscMsg.source, 'osc');

      const remoteOscMsg = await remoteWs.nextMessage(
        (m) => m.kind === 'parameter' && m.path === '/cutoff',
      );
      assert.equal(remoteOscMsg.value, 880);

      // OSCQuery VALUE reflects live updated parameter
      const updatedOscq = await (await fetch(`${baseUrl}/__manifold/oscquery`)).json();
      assert.deepEqual(updatedOscq.CONTENTS.cutoff.VALUE, [880]);

      // 5. Remote Touch client sends parameter edit -> relayed back to host WS & UDP feedback
      remoteWs.ws.send(JSON.stringify({ kind: 'gesture-begin', path: '/cutoff' }));
      remoteWs.ws.send(JSON.stringify({ kind: 'parameter', path: '/cutoff', value: 1600 }));
      remoteWs.ws.send(JSON.stringify({ kind: 'gesture-end', path: '/cutoff' }));

      const beginMsg = await hostWs.nextMessage((m) => m.kind === 'gesture-begin');
      assert.equal(beginMsg.path, '/cutoff');
      const editMsg = await hostWs.nextMessage(
        (m) => m.kind === 'parameter' && m.path === '/cutoff' && m.value === 1600,
      );
      assert.equal(editMsg.source, 'remote');
      const endMsg = await hostWs.nextMessage((m) => m.kind === 'gesture-end');
      assert.equal(endMsg.path, '/cutoff');

      // Wait briefly for UDP feedback packet
      await new Promise((res) => setTimeout(res, 40));
      assert.ok(
        feedbackPackets.some(
          (p) => p.kind === 'message' && p.address === '/cutoff' && p.args[0] === 1600,
        ),
        'Expected OSC feedback UDP packet for /cutoff 1600',
      );

      // 6. Disabling tears down UDP socket & WebSocket clients cleanly
      const offRes = await fetch(`${baseUrl}/__manifold/network/configure`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          oscEnabled: false,
          oscQueryEnabled: false,
          remoteUiEnabled: false,
        }),
      });
      assert.equal(offRes.status, 200);
      const offStatus = await offRes.json();
      assert.equal(offStatus.active, false);
      assert.equal(offStatus.oscPort, 0);
      assert.equal(offStatus.remoteUiEnabled, false);
      assert.equal(offStatus.remoteClients, 0);

      await Promise.all([hostWs.waitClose(), remoteWs.waitClose()]);
      assert.equal((await fetch(`${baseUrl}/__manifold/remote`)).status, 403);
    } finally {
      hostWs?.close();
      remoteWs?.close();
      feedbackSock.close();
      bridge.close();
      await closeHttpServer(server);
    }
  });
});

describe('PC-067b: BrowserDeviceHost & pluginRuntime network adapter helpers', () => {
  it('BrowserDeviceHost.configureNetwork / getNetworkStatus fail gracefully when no bridge is running', async () => {
    const fakeContext = {
      sampleRate: 48000,
      audioWorklet: { addModule: async () => {} },
    };
    const host = new BrowserDeviceHost(fakeContext, {
      execution: 'worklet',
      bridgeUrl: 'http://127.0.0.1:1',
    });
    try {
      const status = await host.getNetworkStatus();
      assert.equal(status.active, false);
      assert.equal(status.error, 'Preview network bridge unavailable');

      const configured = await host.configureNetwork({
        oscEnabled: true,
        oscQueryEnabled: true,
        remoteUiEnabled: true,
      });
      assert.equal(configured.active, false);
      assert.equal(configured.error, 'Preview network bridge unavailable');
    } finally {
      await host.close();
    }
  });

  it('BrowserDeviceHost connects WS when bridge is enabled and disconnects cleanly on disable/close', async () => {
    const { server, baseUrl, port } = await startHttpServer();
    const bridge = createPreviewNetworkBridge({
      server,
      getDeviceMetadata: () => ({
        name: 'Host Adapter Test',
        controls: [
          { key: 'cutoff', path: '/cutoff', label: 'Cutoff', min: 20, max: 20000, default: 440 },
        ],
      }),
    });

    const fakeContext = {
      sampleRate: 48000,
      audioWorklet: { addModule: async () => {} },
    };
    const host = new BrowserDeviceHost(fakeContext, {
      execution: 'worklet',
      bridgeUrl: baseUrl,
    });

    let remoteWs = null;
    try {
      const st = await host.configureNetwork({
        oscEnabled: true,
        oscPort: 0,
        oscQueryEnabled: true,
        remoteUiEnabled: true,
      });
      assert.equal(st.active, true);
      assert.ok(st.oscPort > 0);

      remoteWs = await connectWs(`ws://127.0.0.1:${port}/__manifold/ws?role=remote`);
      const snap = await remoteWs.nextMessage((m) => m.kind === 'snapshot');
      assert.equal(snap.controls[0].path, '/cutoff');

      const off = await host.configureNetwork({ active: false });
      assert.equal(off.active, false);
      await remoteWs.waitClose();
    } finally {
      remoteWs?.close();
      await host.close();
      bridge.close();
      await closeHttpServer(server);
    }
  });

  it('pluginRuntime passes through remoteUiEnabled, remoteUiPort, remoteBindAddr, remoteUiUrl, remoteWsUrl, and remoteClients', async () => {
    const sent = [];
    const rt = pluginRuntime(
      {
        name: 'Remote-Ready Plugin',
        endpoints: [{ path: '/cutoff', nodeId: 4, id: 0, min: 20, max: 20000, default: 1000 }],
        initialParameters: [{ nodeId: 4, id: 0, value: 1000 }],
      },
      (msg) => sent.push(msg),
    );

    rt.receive({
      nodes: [{ id: 4, type: 'svf' }],
      connections: [],
      controls: [{ id: 1001, nodeId: 4, parameterId: 0, min: 20, max: 20000, normalized: 0.5 }],
      network: {
        active: true,
        oscEnabled: true,
        oscPort: 9000,
        oscQueryUrl: 'http://127.0.0.1:9001',
        linkPeers: 1,
        remoteUiEnabled: true,
        remoteUiPort: 9002,
        remoteBindAddr: '0.0.0.0',
        remoteUiUrl: 'http://192.168.1.50:9002/__manifold/remote',
        remoteWsUrl: 'ws://192.168.1.50:9002/__manifold/ws',
        remoteClients: 2,
      },
    });

    assert.deepEqual(rt.network(), {
      active: true,
      oscEnabled: true,
      oscPort: 9000,
      oscQueryUrl: 'http://127.0.0.1:9001',
      linkPeers: 1,
      remoteUiEnabled: true,
      remoteUiPort: 9002,
      remoteBindAddr: '0.0.0.0',
      remoteUiUrl: 'http://192.168.1.50:9002/__manifold/remote',
      remoteWsUrl: 'ws://192.168.1.50:9002/__manifold/ws',
      remoteClients: 2,
    });

    const configuredPromise = rt.configureNetwork({
      oscEnabled: true,
      oscPort: 9000,
      remoteUiEnabled: true,
      remoteUiPort: 9002,
      remoteBindAddr: '0.0.0.0',
      mcpEnabled: true,
    });
    rt.receiveNetworkStatus({
      active: true,
      oscEnabled: true,
      oscPort: 9000,
      remoteUiEnabled: true,
      remoteUiPort: 9002,
      remoteBindAddr: '0.0.0.0',
      mcpEnabled: true,
      mcpUrl: 'http://127.0.0.1:4791/mcp',
    });
    const configured = await configuredPromise;
    assert.equal(configured.mcpEnabled, true);
    assert.equal(configured.mcpUrl, 'http://127.0.0.1:4791/mcp');
    assert.equal(rt.network().mcpEnabled, true);

    assert.deepEqual(sent, [
      {
        kind: 'network-configure',
        config: {
          oscEnabled: true,
          oscPort: 9000,
          remoteUiEnabled: true,
          remoteUiPort: 9002,
          remoteBindAddr: '0.0.0.0',
          mcpEnabled: true,
        },
      },
    ]);

    await assert.rejects(() => rt.configureNetwork({ remoteUiPort: 99999 }), RangeError);
    await assert.rejects(() => rt.configureNetwork({ remoteUiEnabled: 'yes' }), TypeError);
    rt.dispose();
  });
});
