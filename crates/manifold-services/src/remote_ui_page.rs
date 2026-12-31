//! Self-contained, zero-CDN, mobile-touch-friendly HTML/CSS/JS Touch & Stage
//! controller surface served by [`super::RemoteUiServer`] at `GET /`.

/// Render the self-contained Touch/Stage web controller page for the given
/// plugin title, WebSocket port, and per-session authentication token.
///
/// The page resolves its WebSocket host dynamically from `window.location.hostname`
/// so phones and tablets connecting over loopback, LAN, or Tailscale automatically
/// reach the matching WebSocket endpoint with zero external CDN dependencies.
#[cfg(test)]
pub(crate) fn render_touch_page(title: &str, ws_port: u16, session_token: &str) -> String {
    render_touch_page_with_mode(title, ws_port, session_token, false)
}

/// Render the self-contained Compact Touch/Stage controller page, optionally showing
/// a one-tap switcher back to the plugin's Full Plugin UI when available.
pub(crate) fn render_touch_page_with_mode(
    title: &str,
    ws_port: u16,
    session_token: &str,
    has_full_ui: bool,
) -> String {
    let escaped_title = escape_html(title);
    let json_title = escape_js_json_string(title);
    let json_token = escape_js_json_string(session_token);
    let full_ui_btn = if has_full_ui {
        format!(
            r#"<a class="badge mode-link" href="/?mode=full&amp;token={}">Full UI</a>"#,
            escape_html(session_token)
        )
    } else {
        String::new()
    };
    TOUCH_PAGE_TEMPLATE
        .replace("__MANIFOLD_TITLE_JSON__", &json_title)
        .replace("__MANIFOLD_TOKEN_JSON__", &json_token)
        .replace("__MANIFOLD_TITLE__", &escaped_title)
        .replace("__MANIFOLD_WS_PORT__", &ws_port.to_string())
        .replace("__MANIFOLD_FULL_UI_BTN__", &full_ui_btn)
}

/// Render the inline `<script>` shim injected into an authored plugin's `index.html`
/// so the real Full Plugin UI runs remotely in any phone/tablet browser over the
/// authenticated Remote WebSocket, speaking the exact native WebView IPC protocol
/// (`window.ipc.postMessage` <-> `window.manifoldEditorReceive` / `window.manifoldEditorResourceResult`).
pub(crate) fn render_full_ui_bridge_script(ws_port: u16, session_token: &str) -> String {
    let json_token = escape_js_json_string(session_token);
    let compact_href = format!("/?mode=compact&token={session_token}");
    let json_compact_href = escape_js_json_string(&compact_href);
    FULL_UI_BRIDGE_TEMPLATE
        .replace("__MANIFOLD_WS_PORT__", &ws_port.to_string())
        .replace("__MANIFOLD_TOKEN_JSON__", &json_token)
        .replace("__MANIFOLD_COMPACT_HREF_JSON__", &json_compact_href)
}

fn escape_js_json_string(input: &str) -> String {
    serde_json::to_string(input)
        .unwrap_or_else(|_| "\"\"".to_owned())
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

const TOUCH_PAGE_TEMPLATE: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no,viewport-fit=cover">
<meta name="apple-mobile-web-app-capable" content="yes">
<meta name="color-scheme" content="dark light">
<title>__MANIFOLD_TITLE__ — Manifold Remote</title>
<style>
:root {
  --bg: #0c0e12;
  --surface: #141820;
  --surface-2: #1b212d;
  --border: #283142;
  --text: #eef2f7;
  --muted: #8a96ab;
  --accent: #38bdf8;
  --accent-2: #818cf8;
  --ok: #34d399;
  --warn: #fbbf24;
  --danger: #f87171;
  --track: #232b3a;
  --radius: 12px;
  --shadow: 0 6px 20px rgba(0, 0, 0, 0.35);
}
@media (prefers-color-scheme: light) {
  :root[data-theme="auto"] {
    --bg: #f1f4f9;
    --surface: #ffffff;
    --surface-2: #e7ecf4;
    --border: #cfd8e6;
    --text: #0f172a;
    --muted: #526075;
    --accent: #0284c7;
    --accent-2: #4f46e5;
    --ok: #059669;
    --warn: #d97706;
    --danger: #dc2626;
    --track: #d5deec;
    --shadow: 0 4px 14px rgba(15, 23, 42, 0.08);
  }
}
* { box-sizing: border-box; -webkit-tap-highlight-color: transparent; }
html, body {
  margin: 0;
  padding: 0;
  background: var(--bg);
  color: var(--text);
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Inter, system-ui, sans-serif;
  min-height: 100%;
  overscroll-behavior: none;
}
.app {
  max-width: 1120px;
  margin: 0 auto;
  padding: max(12px, env(safe-area-inset-top)) max(14px, env(safe-area-inset-right)) max(24px, env(safe-area-inset-bottom)) max(14px, env(safe-area-inset-left));
  display: flex;
  flex-direction: column;
  gap: 14px;
}
header.topbar {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 12px 14px;
  box-shadow: var(--shadow);
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}
.brand {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}
.dot {
  width: 10px;
  height: 10px;
  border-radius: 50%;
  background: var(--warn);
  box-shadow: 0 0 10px currentColor;
  flex: 0 0 auto;
}
.dot.online { background: var(--ok); color: var(--ok); }
.dot.offline { background: var(--danger); color: var(--danger); }
.title-wrap { min-width: 0; }
.title-wrap h1 {
  margin: 0;
  font-size: 16px;
  font-weight: 700;
  letter-spacing: 0.01em;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.subtitle {
  font-size: 12px;
  color: var(--muted);
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.badges {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.badge {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 6px 10px;
  border-radius: 999px;
  background: var(--surface-2);
  border: 1px solid var(--border);
  font-size: 12px;
  font-weight: 600;
  color: var(--text);
}
.quality-bar {
  display: inline-flex;
  background: var(--surface-2);
  border: 1px solid var(--border);
  border-radius: 999px;
  padding: 2px;
  gap: 2px;
}
.quality-btn {
  appearance: none;
  border: 0;
  background: transparent;
  color: var(--muted);
  font-size: 12px;
  font-weight: 600;
  padding: 6px 10px;
  min-height: 32px;
  border-radius: 999px;
  cursor: pointer;
  touch-action: manipulation;
}
.quality-btn.active {
  background: var(--accent);
  color: #06131f;
}
.meter-strip {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 10px 14px;
  display: flex;
  align-items: center;
  gap: 12px;
}
.meter-label {
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--muted);
  flex: 0 0 auto;
}
.meter-track {
  position: relative;
  flex: 1 1 auto;
  height: 14px;
  border-radius: 999px;
  background: var(--track);
  overflow: hidden;
}
.meter-rms {
  position: absolute;
  inset: 0 auto 0 0;
  width: 0%;
  background: linear-gradient(90deg, var(--ok) 0%, var(--accent) 68%, var(--warn) 88%, var(--danger) 100%);
  border-radius: 999px;
  transition: width 40ms linear;
}
.meter-peak {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 3px;
  left: 0%;
  background: var(--text);
  opacity: 0.9;
}
.meter-readout {
  font-variant-numeric: tabular-nums;
  font-size: 12px;
  color: var(--muted);
  min-width: 58px;
  text-align: right;
}
.panel {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 14px;
  box-shadow: var(--shadow);
}
.panel-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 12px;
  flex-wrap: wrap;
}
.panel-title {
  margin: 0;
  font-size: 12px;
  font-weight: 700;
  letter-spacing: 0.09em;
  text-transform: uppercase;
  color: var(--muted);
}
.xy-controls {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}
.xy-controls select {
  background: var(--surface-2);
  color: var(--text);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 6px 8px;
  font-size: 12px;
  min-height: 36px;
}
.xy-pad {
  position: relative;
  width: 100%;
  height: 220px;
  border-radius: 10px;
  background:
    radial-gradient(circle at 50% 50%, rgba(56, 189, 248, 0.12), transparent 65%),
    linear-gradient(to right, rgba(255,255,255,0.04) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(255,255,255,0.04) 1px, transparent 1px),
    var(--surface-2);
  background-size: 100% 100%, 25% 25%, 25% 25%, 100% 100%;
  border: 1px solid var(--border);
  touch-action: none;
  user-select: none;
  cursor: crosshair;
  overflow: hidden;
}
.xy-cross-x, .xy-cross-y {
  position: absolute;
  background: rgba(56, 189, 248, 0.35);
  pointer-events: none;
}
.xy-cross-x { left: 0; right: 0; height: 1px; top: 50%; }
.xy-cross-y { top: 0; bottom: 0; width: 1px; left: 50%; }
.xy-puck {
  position: absolute;
  width: 30px;
  height: 30px;
  margin-left: -15px;
  margin-top: -15px;
  border-radius: 50%;
  background: var(--accent);
  border: 3px solid #ffffff;
  box-shadow: 0 0 18px rgba(56, 189, 248, 0.7);
  pointer-events: none;
  left: 50%;
  top: 50%;
}
.xy-readout {
  margin-top: 8px;
  display: flex;
  justify-content: space-between;
  font-size: 12px;
  color: var(--muted);
  font-variant-numeric: tabular-nums;
}
.groups {
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.controls-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
  gap: 12px;
}
.control-card {
  background: var(--surface-2);
  border: 1px solid var(--border);
  border-radius: 10px;
  padding: 12px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.control-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
}
.control-label {
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.control-value {
  font-size: 13px;
  font-weight: 700;
  font-variant-numeric: tabular-nums;
  color: var(--accent);
  flex: 0 0 auto;
}
.fader {
  position: relative;
  height: 46px;
  border-radius: 9px;
  background: var(--track);
  border: 1px solid var(--border);
  touch-action: none;
  user-select: none;
  cursor: ew-resize;
  overflow: hidden;
}
.fader-fill {
  position: absolute;
  inset: 0 auto 0 0;
  background: linear-gradient(90deg, rgba(56, 189, 248, 0.35), rgba(56, 189, 248, 0.75));
  pointer-events: none;
}
.fader-thumb {
  position: absolute;
  top: 4px;
  bottom: 4px;
  width: 10px;
  margin-left: -5px;
  border-radius: 4px;
  background: var(--text);
  box-shadow: 0 1px 6px rgba(0, 0, 0, 0.5);
  pointer-events: none;
}
.toggle-btn {
  appearance: none;
  width: 100%;
  min-height: 46px;
  border-radius: 9px;
  border: 1px solid var(--border);
  background: var(--track);
  color: var(--muted);
  font-size: 14px;
  font-weight: 700;
  cursor: pointer;
  touch-action: manipulation;
}
.toggle-btn.on {
  background: var(--accent);
  border-color: var(--accent);
  color: #06131f;
}
.stepper {
  display: flex;
  align-items: center;
  gap: 8px;
}
.step-btn {
  appearance: none;
  flex: 0 0 48px;
  height: 46px;
  border-radius: 9px;
  border: 1px solid var(--border);
  background: var(--track);
  color: var(--text);
  font-size: 20px;
  font-weight: 700;
  cursor: pointer;
  touch-action: manipulation;
}
.step-btn:active { background: var(--accent); color: #06131f; }
.step-bar {
  flex: 1 1 auto;
  height: 46px;
  border-radius: 9px;
  background: var(--track);
  border: 1px solid var(--border);
  display: flex;
  align-items: center;
  justify-content: center;
  font-variant-numeric: tabular-nums;
  font-weight: 700;
}
.empty {
  text-align: center;
  padding: 28px 16px;
  color: var(--muted);
  font-size: 14px;
}
</style>
</head>
<body data-theme="auto">
<div class="app">
  <header class="topbar">
    <div class="brand">
      <span id="conn-dot" class="dot"></span>
      <div class="title-wrap">
        <h1 id="plugin-name">__MANIFOLD_TITLE__</h1>
        <div class="subtitle">
          <span id="conn-label">Connecting…</span>
          <span id="network-badge"></span>
        </div>
      </div>
    </div>
    <div class="badges">
      <div id="quality-bar" class="quality-bar" role="group" aria-label="Quality Mode">
        <button class="quality-btn" data-mode="auto">Auto</button>
        <button class="quality-btn" data-mode="studio">Studio</button>
        <button class="quality-btn" data-mode="live">Live</button>
        <button class="quality-btn" data-mode="eco">Eco</button>
      </div>
      __MANIFOLD_FULL_UI_BTN__
      <span id="clients-badge" class="badge">0 clients</span>
    </div>
  </header>

  <section class="meter-strip" aria-label="Output Meter">
    <span class="meter-label">Out</span>
    <div class="meter-track">
      <div id="meter-rms" class="meter-rms"></div>
      <div id="meter-peak" class="meter-peak"></div>
    </div>
    <span id="meter-db" class="meter-readout">-inf dB</span>
  </section>

  <section id="xy-panel" class="panel" hidden>
    <div class="panel-head">
      <h2 class="panel-title">XY Performance Pad</h2>
      <div class="xy-controls">
        <select id="xy-x" aria-label="X Parameter"></select>
        <select id="xy-y" aria-label="Y Parameter"></select>
        <button id="xy-invert-y" type="button" class="quality-btn" title="Flip vertical Y axis orientation">Invert Y</button>
      </div>
    </div>
    <div id="xy-pad" class="xy-pad">
      <div id="xy-cross-x" class="xy-cross-x"></div>
      <div id="xy-cross-y" class="xy-cross-y"></div>
      <div id="xy-puck" class="xy-puck"></div>
    </div>
    <div class="xy-readout">
      <span id="xy-read-x">X: --</span>
      <span id="xy-read-y">Y: --</span>
    </div>
  </section>

  <main id="groups" class="groups">
    <div class="panel empty">Waiting for live parameter snapshot…</div>
  </main>
</div>

<script>
(() => {
  const WS_PORT = __MANIFOLD_WS_PORT__;
  const AUTH_TOKEN = __MANIFOLD_TOKEN_JSON__;
  const state = {
    name: __MANIFOLD_TITLE_JSON__,
    parameters: [],
    byPath: new Map(),
    widgets: new Map(),
    dragging: new Set(),
    xyX: null,
    xyY: null,
    xyInvertY: null,
    ws: null,
    reconnectMs: 400,
  };

  function isStageYAxis(path) {
    if (!path) return false;
    const low = String(path).toLowerCase();
    return low.endsWith("/morphy") || low.endsWith("morphy") || low.endsWith("stagey") || low.endsWith("pady");
  }

  function effectiveInvertY() {
    if (typeof state.xyInvertY === "boolean") return state.xyInvertY;
    return !isStageYAxis(state.xyY);
  }

  const els = {
    dot: document.getElementById("conn-dot"),
    connLabel: document.getElementById("conn-label"),
    pluginName: document.getElementById("plugin-name"),
    networkBadge: document.getElementById("network-badge"),
    clientsBadge: document.getElementById("clients-badge"),
    qualityBar: document.getElementById("quality-bar"),
    meterRms: document.getElementById("meter-rms"),
    meterPeak: document.getElementById("meter-peak"),
    meterDb: document.getElementById("meter-db"),
    xyPanel: document.getElementById("xy-panel"),
    xyPad: document.getElementById("xy-pad"),
    xyPuck: document.getElementById("xy-puck"),
    xyCrossX: document.getElementById("xy-cross-x"),
    xyCrossY: document.getElementById("xy-cross-y"),
    xyX: document.getElementById("xy-x"),
    xyY: document.getElementById("xy-y"),
    xyInvertY: document.getElementById("xy-invert-y"),
    xyReadX: document.getElementById("xy-read-x"),
    xyReadY: document.getElementById("xy-read-y"),
    groups: document.getElementById("groups"),
  };

  function send(msg) {
    if (state.ws && state.ws.readyState === WebSocket.OPEN) {
      state.ws.send(JSON.stringify(msg));
    }
  }

  function clamp(v, lo, hi) {
    return Math.min(hi, Math.max(lo, v));
  }

  function normOf(p) {
    const span = p.max - p.min;
    if (!Number.isFinite(span) || Math.abs(span) < 1e-12) return 0;
    return clamp((p.value - p.min) / span, 0, 1);
  }

  function formatVal(p) {
    const v = p.value;
    const num = p.discrete
      ? String(Math.round(v))
      : Math.abs(v) >= 100
        ? v.toFixed(1)
        : Math.abs(v) >= 10
          ? v.toFixed(2)
          : v.toFixed(3);
    return p.unit ? `${num} ${p.unit}` : num;
  }

  function updateMeters(meters) {
    if (!meters) return;
    const rms = clamp(Number(meters.rms) || 0, 0, 1);
    const peak = clamp(Number(meters.peak) || rms, 0, 1);
    const rmsPct = clamp(Math.pow(rms, 0.5) * 100, 0, 100);
    const peakPct = clamp(Math.pow(peak, 0.5) * 100, 0, 100);
    els.meterRms.style.width = `${rmsPct.toFixed(1)}%`;
    els.meterPeak.style.left = `${peakPct.toFixed(1)}%`;
    if (peak > 1e-5) {
      const db = 20 * Math.log10(peak);
      els.meterDb.textContent = `${db.toFixed(1)} dB`;
    } else {
      els.meterDb.textContent = "-inf dB";
    }
  }

  function updateQuality(quality) {
    if (!quality) return;
    const mode = String(quality.mode || "auto").toLowerCase();
    for (const btn of els.qualityBar.querySelectorAll(".quality-btn")) {
      btn.classList.toggle("active", btn.dataset.mode === mode);
    }
  }

  function updateNetwork(network, connect) {
    const clients = (connect && typeof connect.clients === "number")
      ? connect.clients
      : (network && typeof network.remoteClients === "number" ? network.remoteClients : null);
    if (clients !== null) {
      els.clientsBadge.textContent = `${clients} ${clients === 1 ? "client" : "clients"}`;
    }
    if (!network) return;
    const parts = [];
    if (network.oscPort) parts.push(`OSC :${network.oscPort}`);
    if (network.linkPeers) parts.push(`Link ${network.linkPeers}`);
    if (network.paramCount) parts.push(`${network.paramCount} params`);
    els.networkBadge.textContent = parts.join(" · ");
  }

  function syncWidget(path) {
    const p = state.byPath.get(path);
    const w = state.widgets.get(path);
    if (!p || !w) return;
    w.valueEl.textContent = formatVal(p);
    if (w.kind === "fader") {
      const pct = (normOf(p) * 100).toFixed(2);
      w.fillEl.style.width = `${pct}%`;
      w.thumbEl.style.left = `${pct}%`;
    } else if (w.kind === "toggle") {
      const on = p.value >= (p.min + p.max) * 0.5;
      w.btnEl.classList.toggle("on", on);
      w.btnEl.textContent = on ? "ON" : "OFF";
    } else if (w.kind === "stepper") {
      w.stepReadout.textContent = formatVal(p);
    }
    if (path === state.xyX || path === state.xyY) {
      syncXyPad();
    }
  }

  function syncXyPad() {
    const px = state.byPath.get(state.xyX);
    const py = state.byPath.get(state.xyY);
    if (!px || !py) return;
    const nx = normOf(px);
    const ny = normOf(py);
    const invY = effectiveInvertY();
    const leftPct = (nx * 100).toFixed(2) + "%";
    const topPct = ((invY ? (1 - ny) : ny) * 100).toFixed(2) + "%";
    els.xyPuck.style.left = leftPct;
    els.xyPuck.style.top = topPct;
    els.xyCrossY.style.left = leftPct;
    els.xyCrossX.style.top = topPct;
    if (els.xyInvertY) {
      els.xyInvertY.classList.toggle("active", !invY);
      els.xyInvertY.textContent = invY ? "Y: Up" : "Y: Stage";
    }
    els.xyReadX.textContent = `X (${px.label}): ${formatVal(px)}`;
    els.xyReadY.textContent = `Y (${py.label}): ${formatVal(py)}`;
  }

  function buildXyPad() {
    const list = state.parameters;
    if (list.length < 2) {
      els.xyPanel.hidden = true;
      return;
    }
    els.xyPanel.hidden = false;
    const prevX = state.xyX;
    const prevY = state.xyY;
    els.xyX.innerHTML = "";
    els.xyY.innerHTML = "";
    for (const p of list) {
      const ox = document.createElement("option");
      ox.value = p.path;
      ox.textContent = `X: ${p.label}`;
      els.xyX.appendChild(ox);
      const oy = document.createElement("option");
      oy.value = p.path;
      oy.textContent = `Y: ${p.label}`;
      els.xyY.appendChild(oy);
    }
    const defaultX = list.find((p) => p.path.toLowerCase().endsWith("/morphx"))?.path ?? list[0].path;
    const defaultY = list.find((p) => p.path.toLowerCase().endsWith("/morphy"))?.path ?? list[1].path;
    state.xyX = state.byPath.has(prevX) ? prevX : defaultX;
    state.xyY = state.byPath.has(prevY) ? prevY : defaultY;
    els.xyX.value = state.xyX;
    els.xyY.value = state.xyY;
    syncXyPad();
  }

  function renderControls() {
    els.groups.innerHTML = "";
    state.widgets.clear();
    if (!state.parameters.length) {
      const empty = document.createElement("div");
      empty.className = "panel empty";
      empty.textContent = "No exposed parameters on this graph yet.";
      els.groups.appendChild(empty);
      buildXyPad();
      return;
    }
    const byGroup = new Map();
    for (const p of state.parameters) {
      const g = p.group || "Controls";
      if (!byGroup.has(g)) byGroup.set(g, []);
      byGroup.get(g).push(p);
    }
    for (const [groupName, items] of byGroup.entries()) {
      const section = document.createElement("section");
      section.className = "panel";
      const head = document.createElement("div");
      head.className = "panel-head";
      const h2 = document.createElement("h2");
      h2.className = "panel-title";
      h2.textContent = groupName;
      head.appendChild(h2);
      section.appendChild(head);

      const grid = document.createElement("div");
      grid.className = "controls-grid";
      for (const p of items) {
        const card = document.createElement("div");
        card.className = "control-card";
        const chead = document.createElement("div");
        chead.className = "control-head";
        const label = document.createElement("span");
        label.className = "control-label";
        label.textContent = p.label || p.path;
        const valEl = document.createElement("span");
        valEl.className = "control-value";
        chead.append(label, valEl);
        card.appendChild(chead);

        const span = Math.abs(p.max - p.min);
        if (p.discrete && span <= 1.01) {
          const btn = document.createElement("button");
          btn.className = "toggle-btn";
          btn.type = "button";
          btn.addEventListener("click", () => {
            const on = p.value >= (p.min + p.max) * 0.5;
            const next = on ? p.min : p.max;
            p.value = next;
            syncWidget(p.path);
            send({ kind: "gesture-begin", path: p.path });
            send({ kind: "parameter", path: p.path, value: next });
            send({ kind: "gesture-end", path: p.path });
          });
          card.appendChild(btn);
          state.widgets.set(p.path, { kind: "toggle", valueEl: valEl, btnEl: btn });
        } else if (p.discrete && span <= 12) {
          const row = document.createElement("div");
          row.className = "stepper";
          const dec = document.createElement("button");
          dec.className = "step-btn";
          dec.type = "button";
          dec.textContent = "-";
          const mid = document.createElement("div");
          mid.className = "step-bar";
          const inc = document.createElement("button");
          inc.className = "step-btn";
          inc.type = "button";
          inc.textContent = "+";
          const nudge = (delta) => {
            const next = clamp(Math.round(p.value + delta), p.min, p.max);
            p.value = next;
            syncWidget(p.path);
            send({ kind: "gesture-begin", path: p.path });
            send({ kind: "parameter", path: p.path, value: next });
            send({ kind: "gesture-end", path: p.path });
          };
          dec.addEventListener("click", () => nudge(-1));
          inc.addEventListener("click", () => nudge(1));
          row.append(dec, mid, inc);
          card.appendChild(row);
          state.widgets.set(p.path, { kind: "stepper", valueEl: valEl, stepReadout: mid });
        } else {
          const track = document.createElement("div");
          track.className = "fader";
          const fill = document.createElement("div");
          fill.className = "fader-fill";
          const thumb = document.createElement("div");
          thumb.className = "fader-thumb";
          track.append(fill, thumb);

          const updateFromClientX = (clientX) => {
            const rect = track.getBoundingClientRect();
            const norm = rect.width > 0 ? clamp((clientX - rect.left) / rect.width, 0, 1) : 0;
            let next = p.min + norm * (p.max - p.min);
            if (p.discrete) next = Math.round(next);
            p.value = clamp(next, p.min, p.max);
            syncWidget(p.path);
            send({ kind: "parameter", path: p.path, value: p.value });
          };

          track.addEventListener("pointerdown", (ev) => {
            ev.preventDefault();
            track.setPointerCapture(ev.pointerId);
            state.dragging.add(p.path);
            send({ kind: "gesture-begin", path: p.path });
            updateFromClientX(ev.clientX);
          });
          track.addEventListener("pointermove", (ev) => {
            if (!state.dragging.has(p.path)) return;
            updateFromClientX(ev.clientX);
          });
          const finish = () => {
            if (!state.dragging.delete(p.path)) return;
            send({ kind: "gesture-end", path: p.path });
          };
          track.addEventListener("pointerup", finish);
          track.addEventListener("pointercancel", finish);

          card.appendChild(track);
          state.widgets.set(p.path, { kind: "fader", valueEl: valEl, fillEl: fill, thumbEl: thumb });
        }
        grid.appendChild(card);
        syncWidget(p.path);
      }
      section.appendChild(grid);
      els.groups.appendChild(section);
    }
    buildXyPad();
  }

  function applySnapshot(snap) {
    if (!snap) return;
    if (snap.name) {
      state.name = snap.name;
      els.pluginName.textContent = snap.name;
      document.title = `${snap.name} — Manifold Remote`;
    }
    if (Array.isArray(snap.parameters)) {
      state.parameters = snap.parameters.map((p) => ({ ...p }));
      state.byPath.clear();
      for (const p of state.parameters) state.byPath.set(p.path, p);
      renderControls();
    }
    if (snap.meters) updateMeters(snap.meters);
    if (snap.quality) updateQuality(snap.quality);
    updateNetwork(snap.network, snap.connect);
  }

  els.xyX.addEventListener("change", () => { state.xyX = els.xyX.value; syncXyPad(); });
  els.xyY.addEventListener("change", () => { state.xyY = els.xyY.value; state.xyInvertY = null; syncXyPad(); });
  if (els.xyInvertY) {
    els.xyInvertY.addEventListener("click", () => {
      state.xyInvertY = !effectiveInvertY();
      syncXyPad();
    });
  }

  let xyActive = false;
  function updateXyFromPointer(ev) {
    const px = state.byPath.get(state.xyX);
    const py = state.byPath.get(state.xyY);
    if (!px || !py) return;
    const rect = els.xyPad.getBoundingClientRect();
    const nx = rect.width > 0 ? clamp((ev.clientX - rect.left) / rect.width, 0, 1) : 0;
    const rawY = rect.height > 0 ? clamp((ev.clientY - rect.top) / rect.height, 0, 1) : 0;
    const ny = effectiveInvertY() ? (1 - rawY) : rawY;
    let xv = px.min + nx * (px.max - px.min);
    let yv = py.min + ny * (py.max - py.min);
    if (px.discrete) xv = Math.round(xv);
    if (py.discrete) yv = Math.round(yv);
    px.value = clamp(xv, px.min, px.max);
    py.value = clamp(yv, py.min, py.max);
    syncWidget(px.path);
    syncWidget(py.path);
    send({ kind: "xy", xPath: px.path, xValue: px.value, yPath: py.path, yValue: py.value });
  }
  els.xyPad.addEventListener("pointerdown", (ev) => {
    ev.preventDefault();
    els.xyPad.setPointerCapture(ev.pointerId);
    xyActive = true;
    if (state.xyX) { state.dragging.add(state.xyX); send({ kind: "gesture-begin", path: state.xyX }); }
    if (state.xyY && state.xyY !== state.xyX) { state.dragging.add(state.xyY); send({ kind: "gesture-begin", path: state.xyY }); }
    updateXyFromPointer(ev);
  });
  els.xyPad.addEventListener("pointermove", (ev) => {
    if (!xyActive) return;
    updateXyFromPointer(ev);
  });
  function endXy() {
    if (!xyActive) return;
    xyActive = false;
    if (state.xyX) { state.dragging.delete(state.xyX); send({ kind: "gesture-end", path: state.xyX }); }
    if (state.xyY && state.xyY !== state.xyX) { state.dragging.delete(state.xyY); send({ kind: "gesture-end", path: state.xyY }); }
  }
  els.xyPad.addEventListener("pointerup", endXy);
  els.xyPad.addEventListener("pointercancel", endXy);

  for (const btn of els.qualityBar.querySelectorAll(".quality-btn")) {
    btn.addEventListener("click", () => {
      send({ kind: "quality.setMode", mode: btn.dataset.mode });
    });
  }

  function connectWs() {
    const proto = location.protocol === "https:" ? "wss:" : "ws:";
    const host = location.hostname || "127.0.0.1";
    const tokenQuery = AUTH_TOKEN ? `?token=${encodeURIComponent(AUTH_TOKEN)}` : "";
    const hubWs = window.__MANIFOLD_SESSION_HUB__ && window.__MANIFOLD_SESSION_HUB__.wsPath;
    const wsUrl = hubWs
      ? `${proto}//${location.host}${hubWs}${tokenQuery}`
      : `${proto}//${host}:${WS_PORT}/${tokenQuery}`;
    const ws = new WebSocket(wsUrl);
    state.ws = ws;
    ws.addEventListener("open", () => {
      state.reconnectMs = 400;
      els.dot.className = "dot online";
      els.connLabel.textContent = "Live";
    });
    ws.addEventListener("message", (ev) => {
      let msg;
      try { msg = JSON.parse(ev.data); } catch { return; }
      if (msg.kind === "snapshot") {
        applySnapshot(msg);
      } else if (msg.kind === "parameter") {
        const p = state.byPath.get(msg.path);
        if (p && !state.dragging.has(msg.path) && typeof msg.value === "number") {
          p.value = msg.value;
          syncWidget(p.path);
        }
      } else if (msg.kind === "meters") {
        updateMeters(msg);
      } else if (msg.kind === "quality") {
        updateQuality(msg.quality || msg);
      } else if (msg.kind === "network") {
        updateNetwork(msg.network || msg, null);
      }
    });
    ws.addEventListener("close", () => {
      els.dot.className = "dot offline";
      els.connLabel.textContent = "Reconnecting…";
      setTimeout(connectWs, state.reconnectMs);
      state.reconnectMs = Math.min(state.reconnectMs * 1.5, 4000);
    });
    ws.addEventListener("error", () => {
      try { ws.close(); } catch {}
    });
  }

  const stateUrl = AUTH_TOKEN
    ? `/api/state?token=${encodeURIComponent(AUTH_TOKEN)}`
    : "/api/state";
  fetch(stateUrl, { cache: "no-store" })
    .then((r) => (r.ok ? r.json() : null))
    .then((snap) => { if (snap) applySnapshot(snap); })
    .catch(() => {});
  connectWs();
})();
</script>
</body>
</html>
"##;

const FULL_UI_BRIDGE_TEMPLATE: &str = r##"<script>
(() => {
  const WS_PORT = __MANIFOLD_WS_PORT__;
  const AUTH_TOKEN = __MANIFOLD_TOKEN_JSON__;
  const COMPACT_HREF = __MANIFOLD_COMPACT_HREF_JSON__;
  const queue = [];
  let ws = null;
  let reconnectMs = 400;
  let pillDot = null;
  let pillText = null;
  let lastPresentation = null;
  const controlsByPath = new Map();

  window.__MANIFOLD_REMOTE_CLIENT__ = true;
  window.__MANIFOLD_REMOTE_STATUS__ = { state: "wait", label: "Connecting…", compactUrl: COMPACT_HREF };

  function setStatus(state, label) {
    const detail = { state, label, compactUrl: COMPACT_HREF };
    window.__MANIFOLD_REMOTE_STATUS__ = detail;
    if (pillDot) {
      pillDot.style.background = state === "live" ? "#34d399" : state === "wait" ? "#fbbf24" : "#f87171";
    }
    if (pillText) pillText.textContent = label;
    try {
      window.dispatchEvent(new CustomEvent("manifold-remote-status", { detail }));
    } catch {}
  }

  function flushQueue() {
    while (ws && ws.readyState === WebSocket.OPEN && queue.length > 0) {
      ws.send(queue.shift());
    }
  }

  window.ipc = {
    postMessage(raw) {
      let parsed = null;
      try { parsed = typeof raw === "string" ? JSON.parse(raw) : raw; } catch { return; }
      const payload = JSON.stringify({ kind: "editor-ipc", message: parsed });
      if (ws && ws.readyState === WebSocket.OPEN) {
        ws.send(payload);
      } else {
        if (queue.length >= 256) queue.shift();
        queue.push(payload);
      }
    },
  };

  function indexPresentation(doc) {
    controlsByPath.clear();
    if (!doc || typeof doc !== "object") return;
    const controls = Array.isArray(doc.controls) ? doc.controls : [];
    const endpoints = Array.isArray(doc.device && doc.device.endpoints)
      ? doc.device.endpoints
      : [];
    const byNodeParam = new Map();
    for (const c of controls) {
      if (c && typeof c === "object") {
        byNodeParam.set(`${c.nodeId}:${c.parameterId}`, c);
      }
    }
    for (const ep of endpoints) {
      if (!ep || typeof ep.path !== "string") continue;
      const ctrl = byNodeParam.get(`${ep.nodeId}:${ep.id}`);
      if (ctrl) {
        controlsByPath.set(ep.path, ctrl);
        if (!ep.path.startsWith("/")) {
          controlsByPath.set(`/${ep.path}`, ctrl);
        }
      }
    }
  }

  function deliverDocument(doc) {
    if (!doc || typeof doc !== "object") return;
    lastPresentation = doc;
    indexPresentation(doc);
    if (typeof window.manifoldEditorReceive === "function") {
      window.manifoldEditorReceive(doc);
    } else {
      window.__manifoldPendingState = doc;
    }
  }

  function applyLiveParameter(path, physical) {
    if (!lastPresentation || typeof path !== "string" || !Number.isFinite(physical)) return;
    const ctrl = controlsByPath.get(path) || controlsByPath.get(path.replace(/^\/+/, ""));
    if (!ctrl || !Number.isFinite(ctrl.min) || !Number.isFinite(ctrl.max) || ctrl.max <= ctrl.min) {
      return;
    }
    const norm = Math.max(0, Math.min(1, (physical - ctrl.min) / (ctrl.max - ctrl.min)));
    if (Math.abs((ctrl.normalized ?? 0) - norm) <= 1e-6) return;
    ctrl.normalized = norm;
    if (typeof window.manifoldEditorReceive === "function") {
      window.manifoldEditorReceive(lastPresentation);
    }
  }

  function connect() {
    const proto = location.protocol === "https:" ? "wss:" : "ws:";
    const host = location.hostname || "127.0.0.1";
    const tokenQuery = AUTH_TOKEN ? `?token=${encodeURIComponent(AUTH_TOKEN)}&mode=full` : "?mode=full";
    const hubWs = window.__MANIFOLD_SESSION_HUB__ && window.__MANIFOLD_SESSION_HUB__.wsPath;
    const wsUrl = hubWs
      ? `${proto}//${location.host}${hubWs}${tokenQuery}`
      : `${proto}//${host}:${WS_PORT}/${tokenQuery}`;
    setStatus("wait", "Connecting…");
    ws = new WebSocket(wsUrl);
    ws.addEventListener("open", () => {
      reconnectMs = 400;
      setStatus("live", "Live");
      flushQueue();
    });
    ws.addEventListener("message", (ev) => {
      let msg;
      try { msg = JSON.parse(ev.data); } catch { return; }
      if (msg.kind === "presentation" && msg.document) {
        deliverDocument(msg.document);
      } else if (msg.kind === "snapshot" && msg.presentation) {
        deliverDocument(msg.presentation);
      } else if (msg.kind === "parameter") {
        applyLiveParameter(msg.path, Number(msg.value));
      } else if (msg.kind === "meters" && lastPresentation && msg.nodeMeters) {
        lastPresentation.nodeMeters = msg.nodeMeters;
        if (typeof window.manifoldEditorReceive === "function") {
          window.manifoldEditorReceive(lastPresentation);
        }
      } else if (msg.kind === "quality" && lastPresentation) {
        lastPresentation.quality = msg.quality || msg;
        if (typeof window.manifoldEditorReceive === "function") {
          window.manifoldEditorReceive(lastPresentation);
        }
      } else if (msg.kind === "resource-result") {
        const res = msg.result || msg;
        if (typeof window.manifoldResourceResult === "function") {
          window.manifoldResourceResult(res);
        } else if (typeof window.manifoldEditorResourceResult === "function") {
          window.manifoldEditorResourceResult(res);
        }
      }
    });
    ws.addEventListener("close", () => {
      setStatus("err", "Reconnecting…");
      setTimeout(connect, reconnectMs);
      reconnectMs = Math.min(reconnectMs * 1.5, 4000);
    });
    ws.addEventListener("error", () => {
      try { ws.close(); } catch {}
    });
  }

  function mountPill() {
    if (document.getElementById("mf-remote-pill")) return;
    const pill = document.createElement("div");
    pill.id = "mf-remote-pill";
    pill.style.cssText =
      "position:fixed;right:10px;bottom:10px;z-index:2147483647;display:inline-flex;align-items:center;gap:7px;" +
      "padding:5px 10px;border-radius:999px;background:rgba(12,16,24,0.86);color:#e6edf6;" +
      "border:1px solid rgba(148,163,184,0.32);font:600 11px/1 system-ui,sans-serif;backdrop-filter:blur(8px);";
    pillDot = document.createElement("span");
    pillDot.style.cssText = "width:7px;height:7px;border-radius:50%;background:#fbbf24;display:inline-block;";
    pillText = document.createElement("span");
    pillText.textContent = "Connecting…";
    const link = document.createElement("a");
    link.href = COMPACT_HREF;
    link.textContent = "Compact";
    link.style.cssText = "color:#38bdf8;text-decoration:none;margin-left:4px;padding-left:6px;border-left:1px solid rgba(148,163,184,0.28);";
    pill.append(pillDot, pillText, link);
    document.body.appendChild(pill);
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", mountPill, { once: true });
  } else {
    mountPill();
  }
  connect();
})();
</script>"##;
