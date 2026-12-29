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
