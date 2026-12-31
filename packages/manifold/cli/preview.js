// `manifold preview`: local audition server with a generated device page.
import { createServer } from 'node:http';
import { existsSync, watch } from 'node:fs';
import { readFile, stat } from 'node:fs/promises';
import * as nodeModule from 'node:module';
import { basename, dirname, extname, join, relative, resolve, sep } from 'node:path';
import { isDevice, lowerDevice } from '../device.js';
import { MIME, PKG_DIR } from './shared.js';
import { loadDeviceModule } from './args.js';
import { createPreviewNetworkBridge } from './preview-bridge.js';

/**
 * YUP-style resilient hot-reload state machine: validates a reloaded device
 * before committing it so syntax or lowering errors keep the last working
 * UI/audio state alive while emitting structured error diagnostics.
 * Generation-guarded so overlapping reloads never commit out of order.
 */
export function createResilientReloadController({ initial = null, load, onReload, onError } = {}) {
  let lastGood = initial;
  let lastError = null;
  let revision = initial ? 1 : 0;
  let activeTicket = 0;

  return {
    getLastGood: () => lastGood,
    getLastError: () => lastError,
    getRevision: () => revision,
    async reload() {
      const ticket = ++activeTicket;
      try {
        const next = await load();
        if (ticket !== activeTicket) {
          return { ok: true, stale: true, revision, value: lastGood, error: lastError };
        }
        if (!next) throw new Error('Reloaded module did not export a valid Device');
        lastGood = next;
        lastError = null;
        revision += 1;
        onReload?.({ revision, value: next });
        return { ok: true, revision, value: next, error: null };
      } catch (err) {
        if (ticket !== activeTicket) {
          return { ok: false, stale: true, revision, value: lastGood, error: lastError };
        }
        const diagnostic = {
          code: err?.code ?? err?.name ?? 'reload-error',
          message: err?.message ?? String(err),
          details: err?.details ?? null,
          revision,
        };
        lastError = diagnostic;
        onError?.(diagnostic);
        return { ok: false, revision, value: lastGood, error: diagnostic };
      }
    },
  };
}

function escapeHtml(text) {
  return String(text ?? '')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}

function isLoopbackHost(host) {
  if (!host) return false;
  const h = String(host).trim();
  const bare = h.startsWith('[') ? h.slice(1, h.indexOf(']')) : h.split(':')[0];
  return bare === '127.0.0.1' || bare === 'localhost' || bare === '::1';
}

function isLoopbackOrigin(origin) {
  if (!origin) return true;
  try {
    const u = new URL(origin);
    return (u.protocol === 'http:' || u.protocol === 'https:') && isLoopbackHost(u.host);
  } catch {
    return false;
  }
}

function previewHtmlForDevice(moduleRelUrl, device, hasUiWeb) {
  const safeName = escapeHtml(device.name);
  const hasAudioIn = Object.values(device.inputs ?? {}).some((p) => p?.signal === 'audio');
  const hasMidiIn = device.inputs.midi?.signal === 'midi';
  const isInst = hasMidiIn && !hasAudioIn;
  const controls = Object.entries(device.controls ?? {}).map(([key, c]) => ({
    key,
    label: c.label,
    min: c.min,
    max: c.max,
    default: c.default,
    unit: c.unit ?? '',
    group: c.group ?? 'Controls',
  }));
  const importMap = {
    imports: {
      '@shamanicarts/manifold': '/__manifold/index.js',
      '@shamanicarts/manifold/browser': '/__manifold/browser.js',
      '@shamanicarts/manifold/graph': '/__manifold/graph.js',
      '@shamanicarts/manifold/catalog': '/__manifold/catalog.generated.js',
      ...(hasUiWeb
        ? {
            '@shamanicarts/manifold/ui': '/__manifold/ui/index.js',
            '@shamanicarts/manifold/ui/widgets': '/__manifold/ui/widgets.js',
            '@shamanicarts/manifold/ui/slider': '/__manifold/ui/compact-slider.js',
            '@shamanicarts/manifold/ui/dropdown': '/__manifold/ui/dropdown.js',
            '@shamanicarts/manifold/ui/': '/__manifold/ui/',
          }
        : {}),
    },
  };
  const netPopoverCss = `<style>
  .mf-net-wrap { position: relative; display: inline-flex; align-items: center; }
  .mf-net-btn.active { border-color: var(--mf-live, #4ade80); color: var(--mf-live, #4ade80); }
  .mf-net-popover {
    position: absolute;
    top: calc(100% + 8px);
    right: 0;
    z-index: 60;
    width: 300px;
    padding: 12px;
    border-radius: 8px;
    background: var(--mf-surface-elevated, #141b28);
    border: 1px solid var(--mf-border-strong, #35435e);
    box-shadow: var(--mf-float-shadow, 0 10px 28px rgba(0, 0, 0, 0.55));
    color: var(--mf-text, #e6edf6);
    display: grid;
    gap: 10px;
    font: 12px/1.4 system-ui, sans-serif;
  }
  .mf-net-popover[hidden] { display: none; }
  .mf-net-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .mf-net-title { font-weight: 700; font-size: 11px; letter-spacing: 0.08em; text-transform: uppercase; color: var(--mf-text-muted, #8ea0b8); }
  .mf-net-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .mf-net-check { display: inline-flex; align-items: center; gap: 6px; cursor: pointer; }
  .mf-net-port {
    width: 68px;
    padding: 2px 6px;
    border-radius: 4px;
    background: var(--mf-surface-well, #0a0f18);
    border: 1px solid var(--mf-border, #253247);
    color: var(--mf-text, #e6edf6);
    font: 11px ui-monospace, monospace;
  }
  .mf-net-info {
    padding: 8px;
    border-radius: 6px;
    background: var(--mf-surface-well, #0a0f18);
    border: 1px solid var(--mf-border-subtle, #1d2839);
    display: grid;
    gap: 4px;
    font: 11px ui-monospace, monospace;
  }
  .mf-net-info a { color: var(--mf-accent, #38bdf8); text-decoration: none; word-break: break-all; }
  .mf-net-info a:hover { text-decoration: underline; }
  .mf-net-err { color: var(--mf-err, #f87171); font-size: 11px; }
  .mf-net-muted { color: var(--mf-text-muted, #8ea0b8); font-size: 11px; }
  .mf-hot-err {
    margin: 10px 16px 0;
    padding: 10px 12px;
    border-radius: 4px;
    background: rgba(127, 29, 29, 0.92);
    border: 1px solid var(--mf-err, #f87171);
    color: #fee2e2;
    font: 12px/1.4 ui-monospace, monospace;
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
  }
  .mf-hot-err[hidden] { display: none; }
  .mf-hot-err-msg { white-space: pre-wrap; word-break: break-word; }
</style>`;
  const uiHead = hasUiWeb
    ? `<link rel="stylesheet" href="/__manifold/ui/manifold-ui.css">
<link rel="stylesheet" href="/__manifold/ui/project-view.css">
${netPopoverCss}`
    : `<style>
  * { box-sizing: border-box; }
  body { margin: 0; font: 13px/1.4 system-ui, sans-serif; background: #0b1120; color: #dae1f0; }
  .mf-header { display: flex; align-items: center; gap: 12px; padding: 10px 16px; background: #0f1525; border-bottom: 1px solid #26314a; }
  .mf-brand-wordmark { font-size: 11px; font-weight: 700; letter-spacing: 0.16em; color: #a78bfa; margin-right: 6px; }
  .mf-spacer { flex: 1; }
  .mf-main { max-width: 960px; margin: 0 auto; padding: 14px 16px; display: grid; gap: 14px; }
  .mf-card { background: #14182b; border: 1px solid #35435e; border-radius: 6px; padding: 12px; display: grid; gap: 10px; }
  .mf-scope { width: 100%; height: 112px; display: block; background: #0d1420; border: 1px solid #1a1a3a; border-radius: 4px; }
  .mf-btn { background: #1e293b; color: #e2e8f0; border: 1px solid #35435e; border-radius: 4px; padding: 5px 10px; font: 600 12px system-ui, sans-serif; cursor: pointer; }
  button.fallback-btn { background: #0f766e; color: #f8fafc; border: 1px solid #2dd4bf; border-radius: 4px; padding: 6px 14px; font-weight: 600; cursor: pointer; }
  button.fallback-btn.on { background: #b91c1c; border-color: #f87171; }
  .grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; }
  .slot { height: 24px; border-radius: 2px; overflow: hidden; background: #1e1b33; position: relative; cursor: ew-resize; user-select: none; touch-action: none; }
  .fill { position: absolute; inset: 0 auto 0 0; background: #a78bfa; pointer-events: none; }
  .row { position: relative; z-index: 1; display: flex; justify-content: space-between; align-items: center; height: 100%; padding: 0 8px; font: 600 11px system-ui, sans-serif; pointer-events: none; }
  .keys { display: flex; gap: 6px; flex-wrap: wrap; }
  .key { background: #1e293b; color: #e2e8f0; border: 1px solid #35435e; padding: 8px 12px; border-radius: 4px; cursor: pointer; }
</style>
${netPopoverCss}`;
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${safeName} — Manifold Preview</title>
<script type="importmap">${JSON.stringify(importMap)}</script>
${uiHead}
</head>
<body class="mf-app">
  <header class="mf-header">
    <div class="mf-brand">
      <span class="mf-brand-wordmark">MANIFOLD</span>
      <strong>${safeName}</strong>
      <span class="mf-sub">${isInst ? 'Instrument' : 'Effect'}</span>
    </div>
    <span class="mf-status" id="status">Idle</span>
    <span class="mf-spacer"></span>
    <span class="mf-card-meta" id="mode"></span>
    ${hasMidiIn ? '<button type="button" class="mf-btn" id="midiStatus" title="Click to connect Web MIDI controller">MIDI</button>' : ''}
    <div class="mf-net-wrap" id="netWrap">
      <button type="button" class="mf-btn mf-net-btn" id="netBtn" aria-expanded="false" aria-controls="netPopover" title="Opt-in local OSC, OSCQuery, and Remote Touch control">Net: Off</button>
      <div class="mf-net-popover" id="netPopover" hidden>
        <div class="mf-net-head">
          <span class="mf-net-title">Local Control Bridge</span>
          <button type="button" class="mf-btn" id="netMasterToggle">Enable</button>
        </div>
        <div class="mf-net-row">
          <label class="mf-net-check"><input type="checkbox" id="netOsc"> OSC (UDP)</label>
          <input type="number" class="mf-net-port" id="netOscPort" min="0" max="65535" value="0" title="0 = auto ephemeral port">
        </div>
        <label class="mf-net-check"><input type="checkbox" id="netOscQuery"> OSCQuery Discovery (HTTP)</label>
        <div class="mf-net-row">
          <label class="mf-net-check"><input type="checkbox" id="netRemoteUi"> Remote Touch UI (WS)</label>
          <label class="mf-net-check mf-net-muted" title="Bind 0.0.0.0 for phone/tablet on LAN"><input type="checkbox" id="netLan"> LAN</label>
        </div>
        <div class="mf-net-info" id="netInfo" hidden></div>
        <div class="mf-net-err" id="netErr" hidden></div>
      </div>
    </div>
    ${hasUiWeb ? '<div id="themeSlot" style="width: 172px;"></div><div id="toggleSlot" style="width: 112px;"></div>' : '<button class="fallback-btn" id="toggle">Start audio</button>'}
  </header>
  <div class="mf-hot-err" id="hotErrBanner" role="alert" hidden>
    <div><strong>Hot-reload error (keeping last working UI/audio alive):</strong> <span class="mf-hot-err-msg" id="hotErrMsg"></span></div>
    <button type="button" class="mf-btn" id="hotErrDismiss">Dismiss</button>
  </div>
  <main class="mf-main">
    ${hasUiWeb && hasAudioIn ? '<div id="auditionHost"></div>' : ''}
    <section class="mf-card">
      <canvas class="mf-scope" id="scope" width="960" height="112" role="img" aria-label="Output waveform oscilloscope"></canvas>
    </section>
    ${!hasUiWeb && isInst ? '<div class="keys" id="keys"></div>' : ''}
    <div id="controls" class="${hasUiWeb ? 'mf-card' : 'mf-card grid'}"></div>
  </main>
<script type="module">
import mod from ${JSON.stringify(moduleRelUrl)};
import { startEffect, startInstrument } from '@shamanicarts/manifold/browser';
${hasUiWeb ? "import { applyTheme, mountAuditionBar, mountButton, mountDeviceView, mountThemeSwitcher } from '@shamanicarts/manifold/ui';" : ''}
let device = mod;
const specs = ${JSON.stringify(controls)};
const hasAudioIn = ${JSON.stringify(hasAudioIn)};
const hasMidiIn = ${JSON.stringify(hasMidiIn)};
const isInst = ${JSON.stringify(isInst)};
const hasUiWeb = ${JSON.stringify(hasUiWeb)};
if (hasUiWeb) {
  applyTheme(document.documentElement, 'manifold-slate');
  mountThemeSwitcher(document.getElementById('themeSlot'), { active: 'manifold-slate' });
}
document.getElementById('mode').textContent = window.crossOriginIsolated ? 'prepared · SAB' : 'worklet';
let ctx = null, player = null, view = null, analyser = null, stopSrc = null, wetGain = null, dryBypassGain = null;
const auditionBar = hasUiWeb && hasAudioIn
  ? mountAuditionBar(document.getElementById('auditionHost'), {
      showMidiChords: hasMidiIn,
      onBypassChange: (bypassed) => {
        if (!ctx || !wetGain || !dryBypassGain) return;
        wetGain.gain.setTargetAtTime(bypassed ? 0 : 1, ctx.currentTime, 0.01);
        dryBypassGain.gain.setTargetAtTime(bypassed ? 1 : 0, ctx.currentTime, 0.01);
      },
      onMidi: (ev) => {
        if (!player) return;
        if (ev.type === 'noteOn') player.noteOn?.(ev.note, ev.velocity, ev.channel);
        else player.noteOff?.(ev.note, ev.channel);
      },
    })
  : null;
const state = Object.fromEntries(specs.map(s => [s.key, s.default]));
const fallbackPainters = new Map();
const controlsEl = document.getElementById('controls');

if (hasUiWeb) {
  controlsEl.innerHTML = '<p class="mf-hint">Press Start audio to boot the Rust/WASM engine and mount the live Manifold face.</p>';
} else {
  for (const s of specs) {
    const slot = document.createElement('div');
    slot.className = 'slot';
    const fill = document.createElement('div'); fill.className = 'fill';
    const row = document.createElement('div'); row.className = 'row';
    const name = document.createElement('span'); name.textContent = s.label;
    const val = document.createElement('span');
    row.append(name, val); slot.append(fill, row); controlsEl.append(slot);
    const paint = (v) => {
      const t = (v - s.min) / Math.max(1e-9, s.max - s.min);
      fill.style.width = (Math.max(0, Math.min(1, t)) * 100).toFixed(1) + '%';
      val.textContent = (Math.abs(v) >= 100 ? v.toFixed(0) : v.toFixed(2)) + (s.unit ? ' ' + s.unit : '');
    };
    fallbackPainters.set(s.key, paint);
    paint(s.default);
    const setFrom = (e) => {
      const r = slot.getBoundingClientRect();
      const t = Math.max(0, Math.min(1, (e.clientX - r.left) / Math.max(1, r.width)));
      const v = s.min + t * (s.max - s.min);
      state[s.key] = v; paint(v);
      const ref = device.controls?.[s.key];
      if (player && ref) player.setControl(ref, v).catch(() => {});
    };
    slot.addEventListener('pointerdown', (e) => { slot.setPointerCapture(e.pointerId); setFrom(e); });
    slot.addEventListener('pointermove', (e) => { if (e.buttons & 1) setFrom(e); });
  }
  if (isInst) {
    const keysEl = document.getElementById('keys');
    for (const [label, note] of [['C4',60],['D4',62],['Eb4',63],['F4',65],['G4',67],['Ab4',68],['Bb4',70],['C5',72]]) {
      const b = document.createElement('button'); b.className = 'key'; b.textContent = label;
      b.onpointerdown = () => player?.noteOn(note, 100);
      b.onpointerup = () => player?.noteOff(note);
      b.onpointerleave = () => player?.noteOff(note);
      keysEl.append(b);
    }
  }
}

let scopeBuf = null;
function drawScope() {
  const canvas = document.getElementById('scope');
  const c2d = canvas.getContext('2d');
  c2d.fillStyle = '#0d1420'; c2d.fillRect(0, 0, canvas.width, canvas.height);
  c2d.strokeStyle = '#1a1a3a'; c2d.lineWidth = 1;
  c2d.beginPath(); c2d.moveTo(0, canvas.height / 2); c2d.lineTo(canvas.width, canvas.height / 2); c2d.stroke();
  if (analyser) {
    if (!scopeBuf || scopeBuf.length !== analyser.fftSize) {
      scopeBuf = new Float32Array(analyser.fftSize);
    }
    const data = scopeBuf;
    analyser.getFloatTimeDomainData(data);
    c2d.strokeStyle = '#22d3ee'; c2d.lineWidth = 1.75; c2d.beginPath();
    for (let i = 0; i < data.length; i++) {
      const x = (i / (data.length - 1)) * canvas.width;
      const y = (0.5 - data[i] * 0.45) * canvas.height;
      i === 0 ? c2d.moveTo(x, y) : c2d.lineTo(x, y);
    }
    c2d.stroke();
  }
  requestAnimationFrame(drawScope);
}
drawScope();

const status = document.getElementById('status');
let toggleBtn = null;
async function toggleAudio() {
  if (player) {
    auditionBar?.stop();
    view?.dispose(); view = null;
    stopSrc?.(); stopSrc = null;
    wetGain = null; dryBypassGain = null;
    await player.close(); player = null;
    await ctx.close(); ctx = null; analyser = null;
    if (toggleBtn) { toggleBtn.setLabel('Start audio'); toggleBtn.setBg('#0f766e'); }
    else { const b = document.getElementById('toggle'); b.textContent = 'Start audio'; b.classList.remove('on'); }
    status.textContent = 'Stopped'; status.className = 'mf-status';
    if (hasUiWeb) {
      controlsEl.className = 'mf-card';
      controlsEl.innerHTML = '<p class="mf-hint">Press Start audio to boot the Rust/WASM engine and mount the live Manifold face.</p>';
    }
    return;
  }
  try {
    ctx = new AudioContext();
    analyser = ctx.createAnalyser(); analyser.fftSize = 1024;
    analyser.connect(ctx.destination);
    if (isInst) {
      player = await startInstrument(device, { context: ctx, output: analyser });
    } else if (auditionBar) {
      const srcBus = auditionBar.attach(ctx);
      wetGain = ctx.createGain();
      dryBypassGain = ctx.createGain();
      const bypassed = auditionBar.getState().bypassed;
      wetGain.gain.value = bypassed ? 0 : 1;
      dryBypassGain.gain.value = bypassed ? 1 : 0;
      srcBus.connect(dryBypassGain);
      dryBypassGain.connect(analyser);
      wetGain.connect(analyser);
      player = await startEffect(device, { context: ctx, input: srcBus, output: wetGain });
      auditionBar.start();
    } else {
      const bus = ctx.createGain(); bus.gain.value = 0.14;
      const oscs = [65.41, 98.0, 155.56, 233.08].map((f) => {
        const o = ctx.createOscillator(); o.type = 'sawtooth'; o.frequency.value = f; o.connect(bus); o.start(); return o;
      });
      stopSrc = () => oscs.forEach((o) => { try { o.stop(); } catch {} });
      player = await startEffect(device, { context: ctx, input: bus, output: analyser });
    }
    if (hasUiWeb) {
      controlsEl.className = '';
      controlsEl.replaceChildren();
      view = mountDeviceView(controlsEl, device, player);
    } else {
      for (const s of specs) {
        const ref = device.controls?.[s.key];
        if (ref) await player.setControl(ref, state[s.key]);
      }
      player.onControl((change) => {
        state[change.name] = change.value;
        fallbackPainters.get(change.name)?.(change.value);
      });
    }
    void syncNetworkWithPlayer();
    if (toggleBtn) { toggleBtn.setLabel('Stop audio'); toggleBtn.setBg('#b91c1c'); }
    else { const b = document.getElementById('toggle'); b.textContent = 'Stop audio'; b.classList.add('on'); }
    status.textContent = 'Running · ' + ctx.sampleRate + ' Hz';
    status.className = 'mf-status live';
  } catch (err) {
    status.textContent = 'Error: ' + err.message;
    status.className = 'mf-status err';
  }
}

if (hasUiWeb) {
  toggleBtn = mountButton(document.getElementById('toggleSlot'), { label: 'Start audio', variant: 'run', onClick: toggleAudio });
} else {
  document.getElementById('toggle').onclick = toggleAudio;
}

if (hasMidiIn) {
  const midiBtn = document.getElementById('midiStatus');
  const NOTE_NAMES = ['C', 'C#', 'D', 'Eb', 'E', 'F', 'F#', 'G', 'Ab', 'A', 'Bb', 'B'];
  const fmtNote = (n) => NOTE_NAMES[n % 12] + (Math.floor(n / 12) - 1);
  let midiAccess = null;
  const boundMidi = new Set();
  const updateMidiBadge = () => {
    if (!midiBtn) return;
    const names = midiAccess ? [...midiAccess.inputs.values()].filter((p) => p.state === 'connected').map((p) => p.name || p.id) : [];
    midiBtn.textContent = names.length ? 'MIDI · ' + names[0].slice(0, 16) : (midiAccess ? 'MIDI Ready' : 'MIDI');
    midiBtn.title = names.length ? 'Connected: ' + names.join(', ') : 'Click to connect Web MIDI controller';
  };
  const bindMidiInput = (input) => {
    if (boundMidi.has(input.id)) return;
    boundMidi.add(input.id);
    input.onmidimessage = (ev) => {
      const d = ev.data;
      if (!d || d.length < 2) return;
      const type = d[0] & 0xf0, ch = d[0] & 0x0f, d1 = d[1], d2 = d[2] ?? 0;
      if (type === 0x90 && d2 > 0) {
        if (midiBtn) midiBtn.textContent = 'MIDI · ' + fmtNote(d1);
        if (player) player.noteOn?.(d1, d2, ch)?.catch(() => {});
        else status.textContent = 'MIDI ' + fmtNote(d1) + ' — press Start audio';
      } else if (type === 0x80 || (type === 0x90 && d2 === 0)) {
        player?.noteOff?.(d1, ch)?.catch(() => {});
      } else if (type === 0xe0) {
        player?.pitchBend?.(d1 | (d2 << 7), ch)?.catch(() => {});
      } else if (type === 0xb0) {
        if (d1 === 120 || d1 === 123) player?.allNotesOff?.(ch)?.catch(() => {});
        else player?.controlChange?.(d1, d2, ch)?.catch(() => {});
      }
    };
  };
  const requestHardwareMidi = async () => {
    if (!navigator.requestMIDIAccess) {
      if (midiBtn) midiBtn.textContent = 'MIDI Off';
      return;
    }
    try {
      midiAccess = await navigator.requestMIDIAccess({ sysex: false });
      for (const input of midiAccess.inputs.values()) bindMidiInput(input);
      midiAccess.onstatechange = (ev) => {
        if (ev.port?.type === 'input' && ev.port.state === 'connected') bindMidiInput(ev.port);
        updateMidiBadge();
      };
      updateMidiBadge();
    } catch {
      if (midiBtn) midiBtn.textContent = 'MIDI';
    }
  };
  midiBtn?.addEventListener('click', () => {
    void requestHardwareMidi();
    if (!player) void toggleAudio();
  });
  void requestHardwareMidi();
}

const netBtn = document.getElementById('netBtn');
const netPopover = document.getElementById('netPopover');
const netWrap = document.getElementById('netWrap');
const netMasterToggle = document.getElementById('netMasterToggle');
const netOsc = document.getElementById('netOsc');
const netOscPort = document.getElementById('netOscPort');
const netOscQuery = document.getElementById('netOscQuery');
const netRemoteUi = document.getElementById('netRemoteUi');
const netLan = document.getElementById('netLan');
const netInfo = document.getElementById('netInfo');
const netErr = document.getElementById('netErr');
let netStatus = { active: false };
let netPollTimer = null;

function renderNetStatus(st) {
  netStatus = st || { active: false };
  const active = Boolean(netStatus.active);
  netBtn.classList.toggle('active', active);
  if (!active) {
    netBtn.textContent = 'Net: Off';
  } else {
    const parts = [];
    if (netStatus.oscPort > 0) parts.push('OSC :' + netStatus.oscPort);
    if (netStatus.remoteUiEnabled) parts.push('Touch (' + (netStatus.remoteClients ?? 0) + ')');
    else if (netStatus.oscQueryEnabled) parts.push('OSCQ');
    netBtn.textContent = parts.length ? 'Net: ' + parts.join(' · ') : 'Net: On';
  }
  netMasterToggle.textContent = active ? 'Turn Off' : 'Enable';
  netOsc.checked = Boolean(netStatus.oscEnabled);
  if (netStatus.oscPort > 0 && document.activeElement !== netOscPort) {
    netOscPort.value = String(netStatus.oscPort);
  }
  netOscQuery.checked = Boolean(netStatus.oscQueryEnabled);
  netRemoteUi.checked = Boolean(netStatus.remoteUiEnabled);
  netLan.checked = netStatus.remoteBindAddr === '0.0.0.0';

  if (netStatus.error) {
    netErr.textContent = String(netStatus.error);
    netErr.hidden = false;
  } else {
    netErr.hidden = true;
  }

  const lines = [];
  if (netStatus.oscEnabled && netStatus.oscPort > 0) {
    lines.push('<div>OSC UDP: 127.0.0.1:' + netStatus.oscPort + '</div>');
  }
  if (netStatus.oscQueryEnabled && netStatus.oscQueryUrl) {
    lines.push('<div>OSCQuery: <a href="' + netStatus.oscQueryUrl + '" target="_blank" rel="noopener">' + netStatus.oscQueryUrl + '</a></div>');
  }
  if (netStatus.remoteUiEnabled && netStatus.remoteUiUrl) {
    const n = netStatus.remoteClients ?? 0;
    lines.push('<div>Remote UI: <a href="' + netStatus.remoteUiUrl + '" target="_blank" rel="noopener">' + netStatus.remoteUiUrl + '</a> (' + n + (n === 1 ? ' client' : ' clients') + ')</div>');
  }
  if (lines.length) {
    netInfo.innerHTML = lines.join('');
    netInfo.hidden = false;
  } else {
    netInfo.hidden = true;
  }
}

async function fetchNetStatus() {
  try {
    const st = player
      ? await player.getNetworkStatus()
      : await fetch('/__manifold/network/status').then((r) => r.json());
    renderNetStatus(st);
  } catch {}
}

async function applyNetConfig(cfg) {
  try {
    const st = player
      ? await player.configureNetwork(cfg)
      : await fetch('/__manifold/network/configure', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ ...cfg, controls: specs }),
        }).then((r) => r.json());
    renderNetStatus(st);
  } catch (err) {
    renderNetStatus({ ...netStatus, error: err?.message ?? String(err) });
  }
}

async function syncNetworkWithPlayer() {
  if (!player) return;
  const st = await player.getNetworkStatus();
  renderNetStatus(st);
  if (st.active) {
    const synced = await player.configureNetwork({
      oscEnabled: st.oscEnabled,
      oscPort: st.oscPort,
      oscQueryEnabled: st.oscQueryEnabled,
      remoteUiEnabled: st.remoteUiEnabled,
      remoteBindAddr: st.remoteBindAddr,
    });
    renderNetStatus(synced);
  }
}

function readPopoverConfig() {
  const port = Math.max(0, Math.min(65535, Number(netOscPort.value) || 0));
  return {
    oscEnabled: netOsc.checked,
    oscPort: port,
    oscQueryEnabled: netOscQuery.checked,
    remoteUiEnabled: netRemoteUi.checked,
    remoteBindAddr: netLan.checked ? '0.0.0.0' : '127.0.0.1',
  };
}

netBtn.addEventListener('click', () => {
  const open = netPopover.hidden;
  netPopover.hidden = !open;
  netBtn.setAttribute('aria-expanded', String(open));
  if (open) {
    void fetchNetStatus();
    if (!netPollTimer) netPollTimer = setInterval(fetchNetStatus, 2000);
  } else if (netPollTimer) {
    clearInterval(netPollTimer);
    netPollTimer = null;
  }
});

document.addEventListener('pointerdown', (ev) => {
  if (!netPopover.hidden && !netWrap.contains(ev.target)) {
    netPopover.hidden = true;
    netBtn.setAttribute('aria-expanded', 'false');
    if (netPollTimer) {
      clearInterval(netPollTimer);
      netPollTimer = null;
    }
  }
});

netMasterToggle.addEventListener('click', () => {
  if (netStatus.active) {
    void applyNetConfig({ active: false });
  } else {
    const cfg = readPopoverConfig();
    if (!cfg.oscEnabled && !cfg.oscQueryEnabled && !cfg.remoteUiEnabled) {
      cfg.oscEnabled = true;
      cfg.oscQueryEnabled = true;
      cfg.remoteUiEnabled = true;
    }
    void applyNetConfig(cfg);
  }
});

for (const el of [netOsc, netOscQuery, netRemoteUi, netLan]) {
  el.addEventListener('change', () => void applyNetConfig(readPopoverConfig()));
}
netOscPort.addEventListener('change', () => {
  if (netOsc.checked) void applyNetConfig(readPopoverConfig());
});
const hotErrBanner = document.getElementById('hotErrBanner');
const hotErrMsg = document.getElementById('hotErrMsg');
document.getElementById('hotErrDismiss')?.addEventListener('click', () => {
  if (hotErrBanner) hotErrBanner.hidden = true;
});
if (typeof EventSource === 'function') {
  const es = new EventSource('/__manifold/reload-events');
  es.onmessage = async (ev) => {
    try {
      const msg = JSON.parse(ev.data);
      if (msg.kind === 'reload-error') {
        if (hotErrMsg) hotErrMsg.textContent = msg.message || 'Reload failed';
        if (hotErrBanner) hotErrBanner.hidden = false;
      } else if (msg.kind === 'reload-ok') {
        if (hotErrBanner) hotErrBanner.hidden = true;
        if (player && typeof player.replaceDevice === 'function' && hasUiWeb) {
          try {
            const fresh = await import(${JSON.stringify(moduleRelUrl)} + '?t=' + Date.now());
            const nextDevice = fresh?.default;
            if (nextDevice) {
              const prevValues = { ...(player.values ?? {}) };
              await player.replaceDevice(nextDevice);
              device = nextDevice;
              view?.dispose?.();
              controlsEl.replaceChildren();
              view = mountDeviceView(controlsEl, device, player);
              for (const [k, v] of Object.entries(prevValues)) {
                if (nextDevice.controls && Object.hasOwn(nextDevice.controls, k)) {
                  player.setControl(k, v).catch(() => {});
                }
              }
              return;
            }
          } catch (swapErr) {
            if (hotErrMsg) hotErrMsg.textContent = swapErr?.message || String(swapErr);
            if (hotErrBanner) hotErrBanner.hidden = false;
            return;
          }
        }
        window.location.reload();
      }
    } catch {}
  };
}
</script>
</body>
</html>`;
}

export async function cmdPreview(positionals, flags) {
  if (flags.help || !positionals[0]) {
    console.log(
      'Usage: manifold preview <device.js | dir> [--port 0] [--isolated]\n  Start a local static/audition server with application/wasm MIME and automatic free port.',
    );
    return positionals[0] ? 0 : 2;
  }
  if (!PKG_DIR) {
    throw new Error(
      'manifold preview serves bundled local runtime and UI assets, which are not on disk when run from a remote JSR URL. Install the local CLI with install.sh or `npm i -g https://github.com/ShamanicArts/manifold/releases/latest/download/manifold.tgz`.',
    );
  }
  const target = resolve(positionals[0]);
  const info = await stat(target);
  const rootDir = info.isDirectory() ? target : dirname(target);
  let generatedHtml = null;
  let previewDeviceName = 'Manifold Preview';
  let previewControls = [];
  if (!info.isDirectory()) {
    const { device, foreignDevice } = await loadDeviceModule(target);
    const previewDevice = device ?? foreignDevice;
    if (!previewDevice)
      throw new Error('manifold preview expects a directory or a JS module exporting a Device');
    previewDeviceName = previewDevice.name ?? 'Manifold Preview';
    previewControls = Object.entries(previewDevice.controls ?? {}).map(([key, c]) => ({
      key,
      path: `/${key}`,
      label: c.label ?? key,
      min: c.min,
      max: c.max,
      default: c.default,
      unit: c.unit ?? '',
      group: c.group ?? 'Controls',
      discrete: Boolean(c.discrete),
      choices: Array.isArray(c.choices) ? c.choices : undefined,
    }));
    const uiPkg = resolve(PKG_DIR, 'ui');
    const rel = '/' + relative(rootDir, target).replaceAll('\\', '/');
    generatedHtml = previewHtmlForDevice(rel, previewDevice, existsSync(uiPkg));
  }

  const uiDir = resolve(PKG_DIR, 'ui');
  const requestedPort = Number(flags.port ?? 0);
  const isolated = Boolean(flags.isolated);
  const sseClients = new Set();
  const broadcastReload = (payload) => {
    const line = `data: ${JSON.stringify(payload)}\n\n`;
    for (const client of [...sseClients]) {
      try {
        client.write(line);
      } catch {
        sseClients.delete(client);
      }
    }
  };
  const reloadController = !info.isDirectory()
    ? createResilientReloadController({
        initial: { html: generatedHtml, name: previewDeviceName, controls: previewControls },
        load: async () => {
          const { device, foreignDevice } = await loadDeviceModule(target, { cacheBust: true });
          const nextDevice = device ?? foreignDevice;
          if (!nextDevice) throw new Error('Module did not export a Device');
          // Validate graph lowering before committing the reload revision.
          if (isDevice(nextDevice)) lowerDevice(nextDevice);
          else if (typeof nextDevice.toProjectJson === 'function') {
            JSON.parse(nextDevice.toProjectJson());
          }
          const nextName = nextDevice.name ?? 'Manifold Preview';
          const nextControls = Object.entries(nextDevice.controls ?? {}).map(([key, c]) => ({
            key,
            path: `/${key}`,
            label: c.label ?? key,
            min: c.min,
            max: c.max,
            default: c.default,
            unit: c.unit ?? '',
            group: c.group ?? 'Controls',
            discrete: Boolean(c.discrete),
            choices: Array.isArray(c.choices) ? c.choices : undefined,
          }));
          const rel = '/' + relative(rootDir, target).replaceAll('\\', '/');
          const nextHtml = previewHtmlForDevice(rel, nextDevice, existsSync(uiDir));
          return { html: nextHtml, name: nextName, controls: nextControls };
        },
        onReload: ({ revision, value }) => {
          generatedHtml = value.html;
          previewDeviceName = value.name;
          previewControls = value.controls;
          broadcastReload({ kind: 'reload-ok', revision });
        },
        onError: (diagnostic) => {
          console.error(`[preview] hot-reload error (last good kept): ${diagnostic.message}`);
          broadcastReload({ kind: 'reload-error', ...diagnostic });
        },
      })
    : null;

  let watcher = null;
  let reloadTimer = null;
  if (reloadController) {
    const targetName = basename(target);
    try {
      // Watch containing directory so atomic editor save-and-rename does not break watching.
      watcher = watch(rootDir, (_eventType, filename) => {
        if (filename && filename !== targetName) return;
        if (reloadTimer) clearTimeout(reloadTimer);
        reloadTimer = setTimeout(() => {
          reloadTimer = null;
          void reloadController.reload();
        }, 120);
      });
    } catch {
      watcher = null;
    }
  }

  const isInsideDir = (candidate, dir) =>
    candidate === dir || candidate.startsWith(dir.endsWith(sep) ? dir : dir + sep);

  const server = createServer(async (req, res) => {
    const rawPath = (req.url || '/').split('?')[0];
    let urlPath;
    try {
      urlPath = decodeURIComponent(rawPath);
    } catch {
      res.writeHead(400);
      res.end('Bad Request');
      return;
    }
    if (!isLoopbackHost(req.headers.host) || !isLoopbackOrigin(req.headers.origin)) {
      res.writeHead(403);
      res.end('Forbidden');
      return;
    }
    try {
      const headers = {
        'Cache-Control': 'no-cache',
        ...(req.headers.origin ? { 'Access-Control-Allow-Origin': req.headers.origin } : {}),
        'Cross-Origin-Resource-Policy': isolated ? 'same-origin' : 'cross-origin',
      };
      if (isolated) {
        headers['Cross-Origin-Opener-Policy'] = 'same-origin';
        headers['Cross-Origin-Embedder-Policy'] = 'require-corp';
      }
      if (urlPath === '/__manifold/reload-events') {
        res.writeHead(200, {
          ...headers,
          'Content-Type': 'text/event-stream',
          Connection: 'keep-alive',
        });
        res.write(': connected\n\n');
        const currentErr = reloadController?.getLastError?.();
        if (currentErr) {
          res.write(`data: ${JSON.stringify({ kind: 'reload-error', ...currentErr })}\n\n`);
        }
        sseClients.add(res);
        req.on('close', () => sseClients.delete(res));
        return;
      }
      if (generatedHtml && (urlPath === '/' || urlPath === '/index.html')) {
        res.writeHead(200, { ...headers, 'Content-Type': 'text/html; charset=utf-8' });
        res.end(generatedHtml);
        return;
      }
      let full;
      if (urlPath.startsWith('/__manifold/')) {
        full = resolve(PKG_DIR, urlPath.slice('/__manifold/'.length));
        if (!isInsideDir(full, PKG_DIR)) {
          res.writeHead(403);
          res.end('Forbidden');
          return;
        }
      } else if (urlPath.startsWith('/__manifold_ui/')) {
        full = resolve(uiDir, urlPath.slice('/__manifold_ui/'.length));
        if (!isInsideDir(full, uiDir)) {
          res.writeHead(403);
          res.end('Forbidden');
          return;
        }
      } else if (urlPath.startsWith('/node_modules/@shamanicarts/manifold/')) {
        const local = resolve(rootDir, urlPath.replace(/^\/+/, ''));
        if (isInsideDir(local, rootDir) && existsSync(local)) {
          full = local;
        } else {
          full = resolve(PKG_DIR, urlPath.slice('/node_modules/@shamanicarts/manifold/'.length));
          if (!isInsideDir(full, PKG_DIR)) {
            res.writeHead(403);
            res.end('Forbidden');
            return;
          }
        }
      } else {
        const rel = urlPath === '/' ? 'index.html' : urlPath.replace(/^\/+/, '');
        full = resolve(rootDir, rel);
        if (!isInsideDir(full, rootDir)) {
          res.writeHead(403);
          res.end('Forbidden');
          return;
        }
      }
      const st = await stat(full);
      const file = st.isDirectory() ? join(full, 'index.html') : full;
      const ext = extname(file);
      if (ext === '.ts' || ext === '.mts') {
        const source = await readFile(file, 'utf8');
        const strip = nodeModule.stripTypeScriptTypes;
        if (typeof strip !== 'function') {
          throw new Error(
            'Serving .ts files in manifold preview requires Node >= 22.13 with stripTypeScriptTypes',
          );
        }
        const js = strip(source, { mode: 'strip' });
        res.writeHead(200, { ...headers, 'Content-Type': 'text/javascript; charset=utf-8' });
        res.end(js);
        return;
      }
      const body = await readFile(file);
      res.writeHead(200, {
        ...headers,
        'Content-Type': MIME[ext] || 'application/octet-stream',
      });
      res.end(body);
    } catch {
      if (urlPath === '/favicon.ico') {
        res.writeHead(204);
        res.end();
        return;
      }
      console.error(`[preview] 404 ${urlPath}`);
      res.writeHead(404);
      res.end('Not found');
    }
  });

  const networkBridge = createPreviewNetworkBridge({
    server,
    getDeviceMetadata: () => ({
      name: previewDeviceName,
      controls: previewControls,
    }),
  });
  server.once('close', () => networkBridge.close());

  await new Promise((resolveListen, rejectListen) => {
    server.once('error', rejectListen);
    server.listen(requestedPort, '127.0.0.1', resolveListen);
  });
  const { port } = server.address();
  console.log(
    `Manifold preview running at http://127.0.0.1:${port}/ (${isolated ? 'COOP/COEP isolated' : 'plain AudioWorklet'})`,
  );
  console.log('Press Ctrl+C to stop.');
  await new Promise((resolveStop) => {
    const shutdown = () => {
      process.off('SIGINT', shutdown);
      process.off('SIGTERM', shutdown);
      if (reloadTimer) clearTimeout(reloadTimer);
      try {
        watcher?.close?.();
      } catch {}
      for (const client of sseClients) {
        try {
          client.end();
        } catch {}
      }
      sseClients.clear();
      networkBridge.close();
      server.close(() => resolveStop());
    };
    process.on('SIGINT', shutdown);
    process.on('SIGTERM', shutdown);
  });
  return 0;
}
