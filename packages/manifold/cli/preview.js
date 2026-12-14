// `manifold preview`: local audition server with a generated device page.
import { createServer } from 'node:http';
import { existsSync } from 'node:fs';
import { readFile, stat } from 'node:fs/promises';
import * as nodeModule from 'node:module';
import { dirname, extname, join, relative, resolve } from 'node:path';
import { MIME, PKG_DIR } from './shared.js';
import { loadDeviceModule } from './args.js';

function previewHtmlForDevice(moduleRelUrl, device, hasUiWeb) {
  const isInst = device.inputs.midi?.signal === 'midi';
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
      '@shamanicarts/manifold/catalog': '/__manifold/catalog.generated.js',
      ...(hasUiWeb
        ? { '@shamanicarts/manifold-ui-web/slider': '/__manifold_ui/compact-slider.js' }
        : {}),
    },
  };
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${device.name} — Manifold Preview</title>
<script type="importmap">${JSON.stringify(importMap)}</script>
<style>
  * { box-sizing: border-box; }
  body { margin: 0; font: 13px/1.4 ui-sans-serif, system-ui, sans-serif; background: #0b0e14; color: #e2e8f0; padding: 20px; }
  main { max-width: 760px; margin: 0 auto; display: grid; gap: 14px; }
  header { display: flex; justify-content: space-between; align-items: center; }
  h1 { margin: 0; font-size: 18px; letter-spacing: -0.01em; }
  .badge { font: 11px ui-monospace, monospace; color: #94a3b8; border: 1px solid #1e293b; padding: 4px 8px; border-radius: 999px; }
  .bar { display: flex; gap: 10px; align-items: center; }
  button { background: #38bdf8; color: #081018; border: 0; border-radius: 8px; padding: 8px 16px; font-weight: 700; cursor: pointer; }
  button.on { background: #f87171; color: #fff; }
  canvas#scope { width: 100%; height: 120px; display: block; background: #111622; border: 1px solid #1e293b; border-radius: 10px; }
  .grid { display: grid; gap: 8px; }
  .slot { height: 34px; border-radius: 6px; overflow: hidden; background: #141a26; position: relative; cursor: ew-resize; user-select: none; touch-action: none; }
  .fill { position: absolute; inset: 0 auto 0 0; background: #6366f1; opacity: 0.72; pointer-events: none; }
  .row { position: relative; z-index: 1; display: flex; justify-content: space-between; align-items: center; height: 100%; padding: 0 10px; font: 600 12px ui-monospace, monospace; pointer-events: none; }
  .keys { display: flex; gap: 6px; flex-wrap: wrap; }
  .key { background: #1e293b; color: #e2e8f0; border: 1px solid #334155; padding: 10px 14px; border-radius: 6px; }
  .key:active { background: #38bdf8; color: #081018; }
</style>
</head>
<body>
<main>
  <header>
    <h1>${device.name}</h1>
    <span class="badge" id="status">Idle · ${isInst ? 'Instrument' : 'Effect'}</span>
  </header>
  <div class="bar">
    <button id="toggle">Start</button>
    <span class="badge" id="mode"></span>
  </div>
  <canvas id="scope" width="760" height="120"></canvas>
  ${isInst ? '<div class="keys" id="keys"></div>' : ''}
  <div class="grid" id="controls"></div>
</main>
<script type="module">
import mod from ${JSON.stringify(moduleRelUrl)};
import { startEffect, startInstrument } from '@shamanicarts/manifold/browser';
const device = mod;
const specs = ${JSON.stringify(controls)};
const isInst = ${JSON.stringify(isInst)};
document.getElementById('mode').textContent = window.crossOriginIsolated ? 'prepared (SAB)' : 'worklet (no COOP/COEP)';
let ctx = null, player = null, analyser = null, stopSrc = null, raf = 0;
const state = Object.fromEntries(specs.map(s => [s.key, s.default]));
const controlsEl = document.getElementById('controls');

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

function drawScope() {
  const canvas = document.getElementById('scope');
  const c2d = canvas.getContext('2d');
  c2d.fillStyle = '#111622'; c2d.fillRect(0, 0, canvas.width, canvas.height);
  if (analyser) {
    const data = new Float32Array(analyser.fftSize);
    analyser.getFloatTimeDomainData(data);
    c2d.strokeStyle = '#38bdf8'; c2d.lineWidth = 2; c2d.beginPath();
    for (let i = 0; i < data.length; i++) {
      const x = (i / (data.length - 1)) * canvas.width;
      const y = (0.5 - data[i] * 0.45) * canvas.height;
      i === 0 ? c2d.moveTo(x, y) : c2d.lineTo(x, y);
    }
    c2d.stroke();
  }
  raf = requestAnimationFrame(drawScope);
}

const toggle = document.getElementById('toggle');
const status = document.getElementById('status');
toggle.onclick = async () => {
  if (player) {
    cancelAnimationFrame(raf);
    stopSrc?.(); stopSrc = null;
    await player.close(); player = null;
    await ctx.close(); ctx = null; analyser = null;
    toggle.textContent = 'Start'; toggle.classList.remove('on');
    status.textContent = 'Stopped';
    return;
  }
  try {
    ctx = new AudioContext();
    analyser = ctx.createAnalyser(); analyser.fftSize = 1024;
    analyser.connect(ctx.destination);
    if (isInst) {
      player = await startInstrument(device, { context: ctx, output: analyser });
    } else {
      const bus = ctx.createGain(); bus.gain.value = 0.14;
      const oscs = [65.41, 98.0, 155.56, 233.08].map((f) => {
        const o = ctx.createOscillator(); o.type = 'sawtooth'; o.frequency.value = f; o.connect(bus); o.start(); return o;
      });
      stopSrc = () => oscs.forEach((o) => { try { o.stop(); } catch {} });
      player = await startEffect(device, { context: ctx, input: bus, output: analyser });
    }
    for (const s of specs) {
      const ref = device.controls?.[s.key];
      if (ref) await player.setControl(ref, state[s.key]);
    }
    toggle.textContent = 'Stop'; toggle.classList.add('on');
    status.textContent = 'Running @ ' + ctx.sampleRate + ' Hz';
    drawScope();
  } catch (err) {
    status.textContent = 'Error: ' + err.message;
  }
};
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
  const target = resolve(positionals[0]);
  const info = await stat(target);
  const rootDir = info.isDirectory() ? target : dirname(target);
  let generatedHtml = null;
  if (!info.isDirectory()) {
    const { device, foreignDevice } = await loadDeviceModule(target);
    const previewDevice = device ?? foreignDevice;
    if (!previewDevice)
      throw new Error('manifold preview expects a directory or a JS module exporting a Device');
    const uiPkg = resolve(PKG_DIR, '../manifold-ui-web');
    const rel = '/' + relative(rootDir, target).replaceAll('\\', '/');
    generatedHtml = previewHtmlForDevice(rel, previewDevice, existsSync(uiPkg));
  }

  const uiDir = resolve(PKG_DIR, '../manifold-ui-web');
  const requestedPort = Number(flags.port ?? 0);
  const isolated = Boolean(flags.isolated);

  const server = createServer(async (req, res) => {
    try {
      const urlPath = decodeURIComponent((req.url || '/').split('?')[0]);
      const headers = {
        'Cache-Control': 'no-cache',
        'Access-Control-Allow-Origin': '*',
        'Cross-Origin-Resource-Policy': isolated ? 'same-origin' : 'cross-origin',
      };
      if (isolated) {
        headers['Cross-Origin-Opener-Policy'] = 'same-origin';
        headers['Cross-Origin-Embedder-Policy'] = 'require-corp';
      }
      if (generatedHtml && (urlPath === '/' || urlPath === '/index.html')) {
        res.writeHead(200, { ...headers, 'Content-Type': 'text/html; charset=utf-8' });
        res.end(generatedHtml);
        return;
      }
      let full;
      if (urlPath.startsWith('/__manifold/')) {
        full = resolve(PKG_DIR, urlPath.slice('/__manifold/'.length));
        if (!full.startsWith(PKG_DIR)) {
          res.writeHead(403);
          res.end('Forbidden');
          return;
        }
      } else if (urlPath.startsWith('/__manifold_ui/')) {
        full = resolve(uiDir, urlPath.slice('/__manifold_ui/'.length));
        if (!full.startsWith(uiDir)) {
          res.writeHead(403);
          res.end('Forbidden');
          return;
        }
      } else {
        const rel = urlPath === '/' ? 'index.html' : urlPath.replace(/^\/+/, '');
        full = resolve(rootDir, rel);
        if (!full.startsWith(rootDir)) {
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
      const urlPath = decodeURIComponent((req.url || '/').split('?')[0]);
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

  await new Promise((resolveListen, rejectListen) => {
    server.once('error', rejectListen);
    server.listen(requestedPort, '127.0.0.1', resolveListen);
  });
  const { port } = server.address();
  console.log(
    `Manifold preview running at http://127.0.0.1:${port}/ (${isolated ? 'COOP/COEP isolated' : 'plain AudioWorklet'})`,
  );
  console.log('Press Ctrl+C to stop.');
  await new Promise(() => {});
  return 0;
}
