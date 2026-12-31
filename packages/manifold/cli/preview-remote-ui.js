// Pure-Node RFC 6455 WebSocket helpers, LAN/Tailscale IP discovery, and Remote Touch HTML views.
import { networkInterfaces } from 'node:os';

const MAX_WS_FRAME_BYTES = 256 * 1024;

// ---------------------------------------------------------------------------
// Pure-Node RFC 6455 WebSocket helpers
// ---------------------------------------------------------------------------

function encodeWsFrame(opcode, payloadBuf) {
  const payload = Buffer.isBuffer(payloadBuf) ? payloadBuf : Buffer.from(payloadBuf ?? '');
  const len = payload.length;
  let header;
  if (len < 126) {
    header = Buffer.allocUnsafe(2);
    header[0] = 0x80 | (opcode & 0x0f);
    header[1] = len;
  } else if (len < 65536) {
    header = Buffer.allocUnsafe(4);
    header[0] = 0x80 | (opcode & 0x0f);
    header[1] = 126;
    header.writeUInt16BE(len, 2);
  } else {
    header = Buffer.allocUnsafe(10);
    header[0] = 0x80 | (opcode & 0x0f);
    header[1] = 127;
    header.writeBigUInt64BE(BigInt(len), 2);
  }
  return Buffer.concat([header, payload]);
}

function createWsClient(socket, { role, isLocalPeer = true, onText, onClose }) {
  let buffer = Buffer.alloc(0);
  let closed = false;
  let fragOpcode = 0;
  let fragChunks = [];

  const client = {
    role,
    isLocalPeer: Boolean(isLocalPeer),
    socket,
    get closed() {
      return closed;
    },
    sendText(text) {
      if (closed || socket.destroyed || !socket.writable) return false;
      try {
        socket.write(encodeWsFrame(0x1, Buffer.from(text, 'utf8')));
        return true;
      } catch {
        return false;
      }
    },
    sendJson(obj) {
      return client.sendText(JSON.stringify(obj));
    },
    close(code = 1000) {
      if (closed) return;
      closed = true;
      try {
        if (!socket.destroyed && socket.writable) {
          const payload = Buffer.allocUnsafe(2);
          payload.writeUInt16BE(code, 0);
          socket.write(encodeWsFrame(0x8, payload));
        }
      } catch {}
      try {
        socket.destroy();
      } catch {}
      onClose(client);
    },
  };

  function consume(chunk) {
    if (closed || !chunk || chunk.length === 0) return;
    buffer = buffer.length === 0 ? Buffer.from(chunk) : Buffer.concat([buffer, chunk]);
    if (buffer.length > MAX_WS_FRAME_BYTES * 2) {
      client.close(1009);
      return;
    }

    while (buffer.length >= 2 && !closed) {
      const b0 = buffer[0];
      const b1 = buffer[1];
      const fin = (b0 & 0x80) !== 0;
      const opcode = b0 & 0x0f;
      const masked = (b1 & 0x80) !== 0;
      let payloadLen = b1 & 0x7f;
      let offset = 2;

      if (payloadLen === 126) {
        if (buffer.length < offset + 2) return;
        payloadLen = buffer.readUInt16BE(offset);
        offset += 2;
      } else if (payloadLen === 127) {
        if (buffer.length < offset + 8) return;
        const bigLen = buffer.readBigUInt64BE(offset);
        if (bigLen > BigInt(MAX_WS_FRAME_BYTES)) {
          client.close(1009);
          return;
        }
        payloadLen = Number(bigLen);
        offset += 8;
      }

      if (payloadLen > MAX_WS_FRAME_BYTES) {
        client.close(1009);
        return;
      }

      const maskLen = masked ? 4 : 0;
      if (buffer.length < offset + maskLen + payloadLen) return;

      const maskKey = masked ? buffer.subarray(offset, offset + 4) : null;
      offset += maskLen;
      const payload = Buffer.from(buffer.subarray(offset, offset + payloadLen));
      buffer = buffer.subarray(offset + payloadLen);

      if (maskKey) {
        for (let i = 0; i < payload.length; i++) {
          payload[i] ^= maskKey[i & 3];
        }
      }

      if (opcode === 0x8) {
        client.close(1000);
        return;
      }
      if (opcode === 0x9) {
        try {
          if (!socket.destroyed && socket.writable) {
            socket.write(encodeWsFrame(0xa, payload));
          }
        } catch {}
        continue;
      }
      if (opcode === 0xa) {
        continue;
      }

      let effectiveOpcode = opcode;
      if (opcode === 0x0) {
        effectiveOpcode = fragOpcode;
        fragChunks.push(payload);
      } else if (!fin) {
        fragOpcode = opcode;
        fragChunks = [payload];
        continue;
      } else {
        fragOpcode = 0;
        fragChunks = [];
      }

      if (!fin) continue;
      const fullPayload = fragChunks.length > 0 ? Buffer.concat(fragChunks) : payload;
      fragOpcode = 0;
      fragChunks = [];

      if (effectiveOpcode === 0x1) {
        onText(client, fullPayload.toString('utf8'));
      }
    }
  }

  socket.on('data', consume);
  socket.on('error', () => client.close(1006));
  socket.on('close', () => {
    if (!closed) {
      closed = true;
      onClose(client);
    }
  });
  client._feed = consume;
  return client;
}

// ---------------------------------------------------------------------------
// Helpers: host validation, LAN IP discovery, control normalization, OSCQuery
// ---------------------------------------------------------------------------

function isLoopbackAddress(host) {
  if (!host) return false;
  const h = String(host).trim();
  const bare = h.startsWith('[') ? h.slice(1, h.indexOf(']')) : h.split(':')[0];
  return (
    bare === '127.0.0.1' || bare === 'localhost' || bare === '::1' || bare === '::ffff:127.0.0.1'
  );
}

function isLoopbackOrigin(origin) {
  if (!origin) return true;
  try {
    const u = new URL(origin);
    return (u.protocol === 'http:' || u.protocol === 'https:') && isLoopbackAddress(u.host);
  } catch {
    return false;
  }
}

const VIRTUAL_IFACE_RE = /^(lo|docker|br-|veth|virbr|cni|flannel|kube|podman|lxc|vmnet|vboxnet)/i;

function isTailscaleIpv4(ip) {
  const parts = String(ip).split('.').map(Number);
  return parts.length === 4 && parts[0] === 100 && parts[1] >= 64 && parts[1] <= 127;
}

function isPrivateLanIpv4(ip) {
  const parts = String(ip).split('.').map(Number);
  if (parts.length !== 4) return false;
  if (parts[0] === 10) return true;
  if (parts[0] === 172 && parts[1] >= 16 && parts[1] <= 31) return true;
  if (parts[0] === 192 && parts[1] === 168) return true;
  return false;
}

export function collectReachableIpv4s(bindAddr = '0.0.0.0') {
  if (bindAddr && bindAddr !== '0.0.0.0' && bindAddr !== '::') {
    return [bindAddr];
  }
  const lan = [];
  const tailscale = [];
  const other = [];
  try {
    const ifaces = networkInterfaces();
    for (const [ifaceName, entries] of Object.entries(ifaces)) {
      const virtual = VIRTUAL_IFACE_RE.test(ifaceName);
      for (const entry of entries ?? []) {
        if (!entry || entry.family !== 'IPv4' || entry.internal || !entry.address) continue;
        if (isTailscaleIpv4(entry.address)) {
          if (!tailscale.includes(entry.address)) tailscale.push(entry.address);
        } else if (!virtual && isPrivateLanIpv4(entry.address)) {
          if (!lan.includes(entry.address)) lan.push(entry.address);
        } else if (!virtual) {
          if (!other.includes(entry.address)) other.push(entry.address);
        }
      }
    }
  } catch {}
  const combined = [...lan, ...tailscale, ...other];
  return combined.length > 0 ? combined : ['127.0.0.1'];
}

function pickLanIpv4() {
  return collectReachableIpv4s('0.0.0.0')[0] ?? '127.0.0.1';
}

function extractRequestHostIp(req) {
  const raw = String(req?.headers?.host ?? '').trim();
  if (!raw) return null;
  const host = raw.startsWith('[') ? raw.slice(1, raw.indexOf(']')) : raw.split(':')[0];
  return /^\d{1,3}(\.\d{1,3}){3}$/.test(host) ? host : null;
}

function renderFullUiRemoteBridgeScript(compactUrl = '/__manifold/remote?mode=compact') {
  const safeCompact = JSON.stringify(compactUrl).replace(/</g, '\\u003c');
  return `<script>
(() => {
  const COMPACT_URL = ${safeCompact};
  const HUB_WS = window.__MANIFOLD_SESSION_HUB__ && window.__MANIFOLD_SESSION_HUB__.wsPath;
  const RESOLVED_WS_PATH =
    typeof HUB_WS === 'string' && HUB_WS
      ? HUB_WS + (HUB_WS.includes('?') ? '&role=remote' : '?role=remote')
      : '/__manifold/ws?role=remote';
  window.__MANIFOLD_REMOTE_CLIENT__ = {
    wsPath: RESOLVED_WS_PATH,
    compactUrl: COMPACT_URL,
    mode: 'full',
  };
  window.__MANIFOLD_REMOTE_STATUS__ = {
    state: 'wait',
    label: 'Connecting…',
    compactUrl: COMPACT_URL,
  };
  let pillDot = null;
  let pillText = null;
  window.__manifoldSetRemotePill = (state, label) => {
    const detail = { state, label, compactUrl: COMPACT_URL };
    window.__MANIFOLD_REMOTE_STATUS__ = detail;
    if (pillDot) {
      pillDot.style.background =
        state === 'live' ? '#34d399' : state === 'wait' ? '#fbbf24' : '#f87171';
    }
    if (pillText) pillText.textContent = label;
    try {
      window.dispatchEvent(new CustomEvent('manifold-remote-status', { detail }));
    } catch {}
  };
  const mountPill = () => {
    if (document.getElementById('mf-remote-pill')) return;
    const pill = document.createElement('div');
    pill.id = 'mf-remote-pill';
    pill.style.cssText =
      'position:fixed;right:10px;bottom:10px;z-index:2147483647;display:inline-flex;align-items:center;gap:7px;' +
      'padding:5px 10px;border-radius:999px;background:rgba(12,16,24,0.86);color:#e6edf6;' +
      'border:1px solid rgba(148,163,184,0.32);font:600 11px/1 system-ui,sans-serif;backdrop-filter:blur(8px);';
    pillDot = document.createElement('span');
    pillDot.style.cssText =
      'width:7px;height:7px;border-radius:50%;background:#fbbf24;display:inline-block;';
    pillText = document.createElement('span');
    pillText.textContent = 'Connecting…';
    const link = document.createElement('a');
    link.href = COMPACT_URL;
    link.textContent = 'Compact';
    link.style.cssText =
      'color:#38bdf8;text-decoration:none;margin-left:4px;padding-left:6px;border-left:1px solid rgba(148,163,184,0.28);';
    pill.append(pillDot, pillText, link);
    document.body.appendChild(pill);
  };
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', mountPill, { once: true });
  } else {
    mountPill();
  }
})();
</script>`;
}

function injectHtmlBridge(html, snippet) {
  const headEnd = html.indexOf('</head>');
  if (headEnd >= 0) {
    return html.slice(0, headEnd) + snippet + html.slice(headEnd);
  }
  const bodyStart = html.indexOf('<body');
  if (bodyStart >= 0) {
    return html.slice(0, bodyStart) + snippet + html.slice(bodyStart);
  }
  return snippet + '\n' + html;
}

function escapeHtml(text) {
  return String(text ?? '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}

function renderRemoteTouchHtml(deviceName) {
  const safeName = escapeHtml(deviceName || 'Manifold Remote');
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no">
<title>${safeName} — Manifold Remote Touch</title>
<style>
  * { box-sizing: border-box; -webkit-tap-highlight-color: transparent; }
  :root {
    --bg: #0d121c;
    --surface: #141b28;
    --well: #0a0f18;
    --border: #253247;
    --text: #e6edf6;
    --muted: #8ea0b8;
    --accent: #38bdf8;
    --accent-alt: #a78bfa;
    --live: #4ade80;
    --warn: #fbbf24;
    --err: #f87171;
  }
  body {
    margin: 0;
    font: 14px/1.4 system-ui, -apple-system, sans-serif;
    background: var(--bg);
    color: var(--text);
    overscroll-behavior: none;
  }
  header {
    position: sticky;
    top: 0;
    z-index: 10;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
    background: #101622;
    border-bottom: 1px solid var(--border);
  }
  .wordmark { font-size: 10px; font-weight: 700; letter-spacing: 0.16em; color: var(--accent-alt); }
  .title { font-weight: 700; font-size: 14px; }
  .spacer { flex: 1; }
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    background: var(--well);
    border: 1px solid var(--border);
    color: var(--muted);
  }
  .pill.live { color: var(--live); border-color: rgba(74, 222, 128, 0.45); }
  .pill.err { color: var(--err); border-color: rgba(248, 113, 113, 0.45); }
  .dot { width: 7px; height: 7px; border-radius: 50%; background: currentColor; }
  select.qual {
    background: var(--surface);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 4px 8px;
    font-size: 12px;
  }
  main { max-width: 980px; margin: 0 auto; padding: 12px; display: grid; gap: 12px; }
  .card {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 12px;
    display: grid;
    gap: 10px;
  }
  .card-head { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .card-title { font-size: 11px; font-weight: 700; letter-spacing: 0.1em; text-transform: uppercase; color: var(--muted); }
  .xy-wrap {
    position: relative;
    height: 196px;
    background: radial-gradient(circle at 50% 50%, rgba(56,189,248,0.08), var(--well) 72%);
    border: 1px solid var(--border);
    border-radius: 6px;
    touch-action: none;
    user-select: none;
    overflow: hidden;
  }
  .xy-grid-x, .xy-grid-y { position: absolute; pointer-events: none; background: rgba(142,160,184,0.16); }
  .xy-grid-x { left: 0; right: 0; top: 50%; height: 1px; }
  .xy-grid-y { top: 0; bottom: 0; left: 50%; width: 1px; }
  .xy-puck {
    position: absolute;
    width: 24px;
    height: 24px;
    margin: -12px 0 0 -12px;
    border-radius: 50%;
    border: 2px solid var(--accent);
    background: rgba(56, 189, 248, 0.28);
    box-shadow: 0 0 18px rgba(56, 189, 248, 0.45);
    pointer-events: none;
  }
  .xy-readout {
    position: absolute;
    left: 10px;
    bottom: 8px;
    font: 600 11px ui-monospace, monospace;
    color: var(--muted);
    pointer-events: none;
  }
  .controls-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); gap: 10px; }
  .ctrl {
    position: relative;
    min-height: 54px;
    border-radius: 6px;
    background: var(--well);
    border: 1px solid var(--border);
    overflow: hidden;
    touch-action: none;
    user-select: none;
  }
  .ctrl-fill {
    position: absolute;
    inset: 0 auto 0 0;
    background: linear-gradient(90deg, rgba(56, 189, 248, 0.24), rgba(167, 139, 250, 0.34));
    border-right: 2px solid var(--accent);
    pointer-events: none;
  }
  .ctrl-inner {
    position: relative;
    z-index: 1;
    display: flex;
    justify-content: space-between;
    align-items: center;
    height: 100%;
    min-height: 54px;
    padding: 0 12px;
    gap: 8px;
  }
  .ctrl-name { font-size: 13px; font-weight: 600; }
  .ctrl-val { font: 600 12px ui-monospace, monospace; color: var(--accent); }
  .toggle-btn {
    width: 100%;
    min-height: 54px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--well);
    color: var(--text);
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 0 12px;
    font: 600 13px system-ui, sans-serif;
    cursor: pointer;
  }
  .toggle-btn.on { border-color: var(--accent); background: rgba(56, 189, 248, 0.16); }
  .meter-bar { height: 6px; background: var(--well); border-radius: 3px; overflow: hidden; border: 1px solid var(--border); }
  .meter-fill { height: 100%; width: 0%; background: linear-gradient(90deg, var(--live), var(--warn), var(--err)); transition: width 40ms linear; }
  .hint { color: var(--muted); font-size: 12px; margin: 0; }
</style>
</head>
<body>
  <header>
    <span class="wordmark">MANIFOLD REMOTE</span>
    <span class="title" id="devName">${safeName}</span>
    <span class="spacer"></span>
    <a class="qual" id="fullUiLink" href="/" style="display:none;text-decoration:none;color:var(--accent)">Full UI</a>
    <select class="qual" id="qualitySelect" aria-label="DSP Quality Mode">
      <option value="auto">Quality: Auto</option>
      <option value="studio">Quality: Studio</option>
      <option value="live">Quality: Live</option>
      <option value="eco">Quality: Eco</option>
    </select>
    <span class="pill" id="connPill"><span class="dot"></span><span id="connText">Connecting</span></span>
  </header>
  <main>
    <section class="card" id="xyCard">
      <div class="card-head">
        <span class="card-title">XY Stage Pad</span>
        <span class="spacer"></span>
        <label style="font-size:11px;color:var(--muted)">X <select class="qual" id="xySelectX"></select></label>
        <label style="font-size:11px;color:var(--muted)">Y <select class="qual" id="xySelectY"></select></label>
        <button type="button" class="qual" id="xyInvertY" title="Flip vertical Y axis orientation">Y: Up</button>
      </div>
      <div class="xy-wrap" id="xyPad">
        <div class="xy-grid-x"></div>
        <div class="xy-grid-y"></div>
        <div class="xy-puck" id="xyPuck" style="left:50%;top:50%"></div>
        <div class="xy-readout" id="xyReadout">X: — · Y: —</div>
      </div>
      <div class="meter-bar" title="Live output meter"><div class="meter-fill" id="meterFill"></div></div>
    </section>
    <section class="card">
      <div class="card-head">
        <span class="card-title">Controls</span>
        <span class="spacer"></span>
        <span class="hint" id="paramCount">0 controls</span>
      </div>
      <div class="controls-grid" id="controlsGrid"></div>
    </section>
  </main>
<script>
(() => {
  const connPill = document.getElementById('connPill');
  const connText = document.getElementById('connText');
  const devNameEl = document.getElementById('devName');
  const fullUiLink = document.getElementById('fullUiLink');
  const grid = document.getElementById('controlsGrid');
  const countEl = document.getElementById('paramCount');
  const xyPad = document.getElementById('xyPad');
  const xyPuck = document.getElementById('xyPuck');
  const xyReadout = document.getElementById('xyReadout');
  const xySelectX = document.getElementById('xySelectX');
  const xySelectY = document.getElementById('xySelectY');
  const xyInvertYBtn = document.getElementById('xyInvertY');
  const qualitySelect = document.getElementById('qualitySelect');
  const meterFill = document.getElementById('meterFill');

  let ws = null;
  let reconnectMs = 400;
  let hostConnected = false;
  let controls = [];
  const byPath = new Map();
  const values = new Map();
  const painters = new Map();
  let xPath = '';
  let yPath = '';
  let xyInvertYOverride = null;

  const isStageYAxis = (path) => {
    if (!path) return false;
    const low = String(path).toLowerCase();
    return low.endsWith('/morphy') || low.endsWith('morphy') || low.endsWith('stagey') || low.endsWith('pady');
  };
  const effectiveInvertY = () =>
    typeof xyInvertYOverride === 'boolean' ? xyInvertYOverride : !isStageYAxis(yPath);

  const syncConnPill = () => {
    if (!ws || ws.readyState !== WebSocket.OPEN) {
      connPill.className = 'pill err';
      connText.textContent = 'Reconnecting…';
    } else if (hostConnected) {
      connPill.className = 'pill live';
      connText.textContent = 'Live';
    } else {
      connPill.className = 'pill';
      connText.textContent = 'Host Reloading…';
    }
  };

  const fmt = (ctrl, v) => {
    if (ctrl.choices && ctrl.choices.length) {
      const idx = Math.max(0, Math.min(ctrl.choices.length - 1, Math.round(v)));
      return ctrl.choices[idx];
    }
    if (ctrl.discrete) return String(Math.round(v));
    const n = Math.abs(v) >= 100 ? v.toFixed(0) : v.toFixed(2);
    return ctrl.unit ? n + ' ' + ctrl.unit : n;
  };

  const send = (obj) => {
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify(obj));
    }
  };

  const paintXY = () => {
    const cx = byPath.get(xPath);
    const cy = byPath.get(yPath);
    if (!cx && !cy) {
      xyReadout.textContent = 'No continuous controls mapped';
      return;
    }
    const nx = cx ? Math.max(0, Math.min(1, ((values.get(xPath) ?? cx.default) - cx.min) / Math.max(1e-9, cx.max - cx.min))) : 0.5;
    const ny = cy ? Math.max(0, Math.min(1, ((values.get(yPath) ?? cy.default) - cy.min) / Math.max(1e-9, cy.max - cy.min))) : 0.5;
    const invY = effectiveInvertY();
    xyPuck.style.left = (nx * 100).toFixed(1) + '%';
    xyPuck.style.top = ((invY ? (1 - ny) : ny) * 100).toFixed(1) + '%';
    xyInvertYBtn.textContent = invY ? 'Y: Up' : 'Y: Stage';
    const xTxt = cx ? cx.label + ': ' + fmt(cx, values.get(xPath) ?? cx.default) : '—';
    const yTxt = cy ? cy.label + ': ' + fmt(cy, values.get(yPath) ?? cy.default) : '—';
    xyReadout.textContent = xTxt + ' · ' + yTxt;
  };

  const applyLocal = (path, value) => {
    values.set(path, value);
    painters.get(path)?.(value);
    if (path === xPath || path === yPath) paintXY();
  };

  const renderControls = () => {
    grid.replaceChildren();
    painters.clear();
    countEl.textContent = controls.length + (controls.length === 1 ? ' control' : ' controls');

    xySelectX.replaceChildren();
    xySelectY.replaceChildren();
    for (const ctrl of controls) {
      for (const sel of [xySelectX, xySelectY]) {
        const opt = document.createElement('option');
        opt.value = ctrl.path;
        opt.textContent = ctrl.label;
        sel.append(opt);
      }
    }
    const defX = controls.find((c) => c.path.toLowerCase().endsWith('/morphx'))?.path ?? controls[0]?.path ?? '';
    const defY = controls.find((c) => c.path.toLowerCase().endsWith('/morphy'))?.path ?? controls[1]?.path ?? controls[0]?.path ?? '';
    if (!byPath.has(xPath)) xPath = defX;
    if (!byPath.has(yPath)) yPath = defY;
    xySelectX.value = xPath;
    xySelectY.value = yPath;

    for (const ctrl of controls) {
      const curVal = values.has(ctrl.path) ? values.get(ctrl.path) : ctrl.default;
      values.set(ctrl.path, curVal);

      if (ctrl.discrete && ctrl.max - ctrl.min <= 1) {
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'toggle-btn';
        const nm = document.createElement('span');
        nm.textContent = ctrl.label;
        const st = document.createElement('span');
        st.className = 'ctrl-val';
        btn.append(nm, st);
        const paint = (v) => {
          const on = Math.round(v) >= ctrl.max;
          btn.classList.toggle('on', on);
          st.textContent = ctrl.choices ? fmt(ctrl, v) : (on ? 'ON' : 'OFF');
        };
        paint(curVal);
        painters.set(ctrl.path, paint);
        btn.addEventListener('click', () => {
          const next = Math.round(values.get(ctrl.path) ?? ctrl.default) >= ctrl.max ? ctrl.min : ctrl.max;
          applyLocal(ctrl.path, next);
          send({ kind: 'gesture-begin', path: ctrl.path });
          send({ kind: 'parameter', path: ctrl.path, value: next });
          send({ kind: 'gesture-end', path: ctrl.path });
        });
        grid.append(btn);
        continue;
      }

      const slot = document.createElement('div');
      slot.className = 'ctrl';
      const fill = document.createElement('div');
      fill.className = 'ctrl-fill';
      const inner = document.createElement('div');
      inner.className = 'ctrl-inner';
      const nm = document.createElement('span');
      nm.className = 'ctrl-name';
      nm.textContent = ctrl.label;
      const valEl = document.createElement('span');
      valEl.className = 'ctrl-val';
      inner.append(nm, valEl);
      slot.append(fill, inner);
      grid.append(slot);

      const paint = (v) => {
        const t = Math.max(0, Math.min(1, (v - ctrl.min) / Math.max(1e-9, ctrl.max - ctrl.min)));
        fill.style.width = (t * 100).toFixed(1) + '%';
        valEl.textContent = fmt(ctrl, v);
      };
      paint(curVal);
      painters.set(ctrl.path, paint);

      const setFromPointer = (ev) => {
        const r = slot.getBoundingClientRect();
        const t = Math.max(0, Math.min(1, (ev.clientX - r.left) / Math.max(1, r.width)));
        let v = ctrl.min + t * (ctrl.max - ctrl.min);
        if (ctrl.discrete) v = Math.round(v);
        applyLocal(ctrl.path, v);
        send({ kind: 'parameter', path: ctrl.path, value: v, normalized: t });
      };
      slot.addEventListener('pointerdown', (ev) => {
        slot.setPointerCapture(ev.pointerId);
        send({ kind: 'gesture-begin', path: ctrl.path });
        setFromPointer(ev);
      });
      slot.addEventListener('pointermove', (ev) => {
        if (ev.buttons & 1 || ev.pointerType === 'touch') setFromPointer(ev);
      });
      const endDrag = () => send({ kind: 'gesture-end', path: ctrl.path });
      slot.addEventListener('pointerup', endDrag);
      slot.addEventListener('pointercancel', endDrag);
    }
    paintXY();
  };

  xySelectX.addEventListener('change', () => { xPath = xySelectX.value; paintXY(); });
  xySelectY.addEventListener('change', () => { yPath = xySelectY.value; xyInvertYOverride = null; paintXY(); });
  xyInvertYBtn.addEventListener('click', () => { xyInvertYOverride = !effectiveInvertY(); paintXY(); });
  qualitySelect.addEventListener('change', () => {
    send({ kind: 'quality.setMode', mode: qualitySelect.value });
  });

  const driveXY = (ev) => {
    const r = xyPad.getBoundingClientRect();
    const nx = Math.max(0, Math.min(1, (ev.clientX - r.left) / Math.max(1, r.width)));
    const rawY = Math.max(0, Math.min(1, (ev.clientY - r.top) / Math.max(1, r.height)));
    const ny = effectiveInvertY() ? (1 - rawY) : rawY;
    const cx = byPath.get(xPath);
    const cy = byPath.get(yPath);
    const xv = cx ? (cx.discrete ? Math.round(cx.min + nx * (cx.max - cx.min)) : cx.min + nx * (cx.max - cx.min)) : nx;
    const yv = cy ? (cy.discrete ? Math.round(cy.min + ny * (cy.max - cy.min)) : cy.min + ny * (cy.max - cy.min)) : ny;
    if (cx) applyLocal(xPath, xv);
    if (cy) applyLocal(yPath, yv);
    send({ kind: 'xy', xPath, yPath, x: xv, y: yv, nx, ny });
  };
  let xyActive = false;
  xyPad.addEventListener('pointerdown', (ev) => {
    xyActive = true;
    xyPad.setPointerCapture(ev.pointerId);
    if (xPath) send({ kind: 'gesture-begin', path: xPath });
    if (yPath && yPath !== xPath) send({ kind: 'gesture-begin', path: yPath });
    driveXY(ev);
  });
  xyPad.addEventListener('pointermove', (ev) => { if (xyActive) driveXY(ev); });
  const endXY = () => {
    if (!xyActive) return;
    xyActive = false;
    if (xPath) send({ kind: 'gesture-end', path: xPath });
    if (yPath && yPath !== xPath) send({ kind: 'gesture-end', path: yPath });
  };
  xyPad.addEventListener('pointerup', endXY);
  xyPad.addEventListener('pointercancel', endXY);

  function connect() {
    const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
    connPill.className = 'pill';
    connText.textContent = 'Connecting…';
    const hubWs = window.__MANIFOLD_SESSION_HUB__ && window.__MANIFOLD_SESSION_HUB__.wsPath;
    const wsPath =
      typeof hubWs === 'string' && hubWs
        ? hubWs + (hubWs.includes('?') ? '&role=remote' : '?role=remote')
        : '/__manifold/ws?role=remote';
    ws = new WebSocket(proto + '//' + location.host + wsPath);
    ws.onopen = () => {
      reconnectMs = 400;
      syncConnPill();
      send({ kind: 'hello', role: 'remote' });
    };
    ws.onmessage = (ev) => {
      let msg;
      try { msg = JSON.parse(ev.data); } catch { return; }
      if (msg.kind === 'snapshot') {
        if (typeof msg.hostConnected === 'boolean') hostConnected = msg.hostConnected;
        if (msg.hasFullUi) fullUiLink.style.display = 'inline-block';
        syncConnPill();
        if (msg.name) devNameEl.textContent = msg.name;
        controls = Array.isArray(msg.controls) ? msg.controls : [];
        byPath.clear();
        values.clear();
        for (const c of controls) byPath.set(c.path, c);
        if (msg.values && typeof msg.values === 'object') {
          for (const [k, v] of Object.entries(msg.values)) {
            const p = k.startsWith('/') ? k : '/' + k;
            if (typeof v === 'number' && Number.isFinite(v)) values.set(p, v);
          }
        }
        renderControls();
      } else if (msg.kind === 'host-status') {
        hostConnected = Boolean(msg.hostConnected);
        if (msg.hasFullUi) fullUiLink.style.display = 'inline-block';
        syncConnPill();
      } else if (msg.kind === 'parameter' && typeof msg.path === 'string' && typeof msg.value === 'number') {
        if (xyActive && (msg.path === xPath || msg.path === yPath)) return;
        applyLocal(msg.path, msg.value);
      } else if (msg.kind === 'meters') {
        const level = typeof msg.peak === 'number' ? msg.peak : Array.isArray(msg.values) ? Math.max(...msg.values.map(Math.abs), 0) : 0;
        meterFill.style.width = (Math.max(0, Math.min(1, level)) * 100).toFixed(1) + '%';
      }
    };
    ws.onclose = () => {
      hostConnected = false;
      syncConnPill();
      setTimeout(connect, reconnectMs);
      reconnectMs = Math.min(Math.round(reconnectMs * 1.5), 4000);
    };
    ws.onerror = () => {
      try { ws.close(); } catch {}
    };
  }
  connect();
})();
</script>
</body>
</html>`;
}

export {
  encodeWsFrame,
  createWsClient,
  isLoopbackAddress,
  isLoopbackOrigin,
  pickLanIpv4,
  extractRequestHostIp,
  renderFullUiRemoteBridgeScript,
  injectHtmlBridge,
  escapeHtml,
  renderRemoteTouchHtml,
};
