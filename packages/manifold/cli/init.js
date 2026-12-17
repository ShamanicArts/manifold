// `manifold init`: scaffold a starter effect or instrument project.
import { existsSync } from 'node:fs';
import { mkdir, writeFile } from 'node:fs/promises';
import { basename, join, resolve } from 'node:path';

export async function cmdInit(positionals, flags) {
  if (flags.help || !positionals[0]) {
    console.log(
      'Usage: manifold init <dir> [--effect | --instrument] [--web]\n  Scaffold a minimal Manifold Device project ready for inspect, render, and preview.\n  Pass --web to include a Manifold House UI index.html shell.',
    );
    return positionals[0] ? 0 : 2;
  }
  const dir = resolve(positionals[0]);
  const isInst = Boolean(flags.instrument);
  const withWeb = Boolean(flags.web);
  const name =
    basename(dir)
      .replace(/[^A-Za-z0-9_-]/g, '-')
      .toLowerCase() || 'manifold-device';
  await mkdir(dir, { recursive: true });

  const deviceFile = isInst ? 'instrument.js' : 'effect.js';
  const deviceCode = isInst
    ? `import { createInstrument, voiceSynth, lowPassFilter, stereoDelay } from '@shamanicarts/manifold';

const synth = createInstrument({ id: '${name}', name: '${name}' });
const voice = synth.add('voice', voiceSynth);
const filter = synth.add('filter', lowPassFilter);
const delay = synth.add('delay', stereoDelay);

voice.configure({ waveform: 1, attack: 0.01, decay: 0.25, sustain: 0.4, release: 0.35, level: 0.25 });
filter.configure({ cutoff: 2400, resonance: 0.5 });
delay.configure({ leftTimeMs: 250, rightTimeMs: 375, feedback: 0.35, mix: 0.28, pingPong: 1 });

export const cutoff = synth.control('cutoff', filter.parameters.cutoff, {
  label: 'Cutoff', min: 120, max: 12000, default: 2400, unit: 'Hz', group: 'Tone',
});
export const resonance = synth.control('resonance', filter.parameters.resonance, {
  label: 'Resonance', min: 0.1, max: 1.8, default: 0.5, group: 'Tone',
});
export const delayMix = synth.control('delayMix', delay.parameters.mix, {
  label: 'Delay', min: 0, max: 1, default: 0.28, group: 'Space',
});

synth.connect(synth.inputs.midi, voice.inputs.midi);
synth.connect(voice.outputs.out, filter.inputs.audio);
synth.connect(filter.outputs.out, delay.inputs.audio);
synth.connect(delay.outputs.out, synth.outputs.audio);

synth.present((ui, live) => {
  ui.label('Tone', { group: 'Tone' });
  ui.control(cutoff);
  ui.control(resonance);
  ui.label(\`\${Math.round(live.value(cutoff))} Hz\`, { group: 'Tone' });
  ui.control(delayMix);
});

export default synth;
`
    : `import { createEffect, distortion, modulatedSvf, lfo, crossfader } from '@shamanicarts/manifold';

const fx = createEffect({ id: '${name}', name: '${name}' });
const driveNode = fx.add('drive', distortion).configure({ drive: 3.5, wetMix: 1, output: 0.85 });
const filter = fx.add('filter', modulatedSvf).configure({ mode: 0, cutoff: 1400, resonance: 0.55, cvDepthHz: 1800 });
const mod = fx.add('lfo', lfo).configure({ waveform: 0, rate: 1.5 });
const blend = fx.add('blend', crossfader).configure({ position: 0.6, wetMix: 1 });

export const drive = fx.control('drive', driveNode.parameters.drive, { label: 'Drive', min: 1, max: 20, default: 3.5, group: 'Tone' });
export const cutoff = fx.control('cutoff', filter.parameters.cutoff, { label: 'Cutoff', min: 120, max: 12000, default: 1400, unit: 'Hz', group: 'Filter' });
export const resonance = fx.control('resonance', filter.parameters.resonance, { label: 'Resonance', min: 0.1, max: 0.95, default: 0.55, group: 'Filter' });
export const wobbleRate = fx.control('wobbleRate', mod.parameters.rate, { label: 'Wobble Rate', min: 0.1, max: 12, default: 1.5, unit: 'Hz', group: 'Motion' });
export const mix = fx.control('mix', blend.parameters.position, { label: 'Mix', min: -1, max: 1, default: 0.6, group: 'Output' });

fx.connect(fx.inputs.audio, driveNode.inputs.audio);
fx.connect(driveNode.outputs.out, filter.inputs.audio);
fx.connect(mod.outputs.out, filter.inputs.cv);
fx.connect(fx.inputs.audio, blend.inputs.a);
fx.connect(filter.outputs.out, blend.inputs.b);
fx.connect(blend.outputs.out, fx.outputs.audio);

fx.present((ui, live) => {
  ui.control(drive);
  ui.control(cutoff);
  ui.control(resonance);
  ui.control(wobbleRate);
  ui.control(mix);
  ui.label(\`\${Math.round(live.value(cutoff))} Hz · \${live.value(wobbleRate).toFixed(1)} Hz LFO\`, { group: 'Filter' });
});

export default fx;
`;

  const pkgJson = {
    name,
    private: true,
    type: 'module',
    scripts: {
      inspect: `manifold inspect ${deviceFile}`,
      render: `manifold render ${deviceFile}`,
      preview: withWeb ? 'manifold preview . --isolated' : `manifold preview ${deviceFile}`,
    },
    dependencies: {
      '@shamanicarts/manifold': '^0.1.1',
      ...(withWeb ? { '@shamanicarts/manifold-ui-web': '^0.1.1' } : {}),
    },
  };

  const webHtml = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${name} — Manifold</title>
<link rel="stylesheet" href="/node_modules/@shamanicarts/manifold-ui-web/project-view.css">
<script type="importmap">
{
  "imports": {
    "@shamanicarts/manifold": "/node_modules/@shamanicarts/manifold/index.js",
    "@shamanicarts/manifold/browser": "/node_modules/@shamanicarts/manifold/browser.js",
    "@shamanicarts/manifold/graph": "/node_modules/@shamanicarts/manifold/graph.js",
    "@shamanicarts/manifold/catalog": "/node_modules/@shamanicarts/manifold/catalog.generated.js",
    "@shamanicarts/manifold-ui-web": "/node_modules/@shamanicarts/manifold-ui-web/index.js",
    "@shamanicarts/manifold-ui-web/widgets": "/node_modules/@shamanicarts/manifold-ui-web/widgets.js",
    "@shamanicarts/manifold-ui-web/slider": "/node_modules/@shamanicarts/manifold-ui-web/compact-slider.js",
    "@shamanicarts/manifold-ui-web/dropdown": "/node_modules/@shamanicarts/manifold-ui-web/dropdown.js"
  }
}
</script>
</head>
<body class="mf-app">
  <header class="mf-header">
    <div class="mf-brand">
      <span class="mf-brand-wordmark">MANIFOLD</span>
      <strong>${name}</strong>
      <span class="mf-sub">${isInst ? 'Instrument' : 'Effect'}</span>
    </div>
    <span class="mf-status" id="status">Idle</span>
    <span class="mf-spacer"></span>
    <span class="mf-card-meta" id="mode"></span>
    <div id="startSlot" style="width: 112px;"></div>
  </header>

  <main class="mf-main">
    <section class="mf-card">
      <div class="mf-card-head">
        <h3 class="mf-card-title" style="color: var(--mf-cyan);">Output Scope</h3>
        <span class="mf-card-meta">Real-time Rust/WASM AudioWorklet</span>
      </div>
      <canvas class="mf-scope" id="scope" width="960" height="112"></canvas>
    </section>

    <div id="sessionSettings"></div>

    <div id="deviceFace" class="mf-card">
      <p class="mf-hint">Press Start audio to boot the Rust/WASM engine and mount live controls.</p>
    </div>
  </main>

<script type="module">
import device from './${deviceFile}';
import { ${isInst ? 'startInstrument' : 'startEffect'} } from '@shamanicarts/manifold/browser';
import {
  MANIFOLD_PALETTE,
  mountButton,
  mountDeviceView,
  mountSettingsPanel,
} from '@shamanicarts/manifold-ui-web';

const statusEl = document.getElementById('status');
const modeEl = document.getElementById('mode');
const faceEl = document.getElementById('deviceFace');
const scopeCanvas = document.getElementById('scope');
const scopeCtx = scopeCanvas.getContext('2d');
modeEl.textContent = window.crossOriginIsolated ? 'prepared · SAB' : 'worklet';

const sessionSettings = mountSettingsPanel(document.getElementById('sessionSettings'), {
  title: 'Monitor',
  meta: 'Session',
  accent: MANIFOLD_PALETTE.cyan.colour,
  columns: 2,
  items: [
    { key: 'scopeMode', type: 'segmented', label: 'Scope', options: ['Live', 'Hold'], value: 0 },
    { key: 'scopeGain', type: 'slider', label: 'Scope Gain', min: 0.5, max: 4, value: 1.4, palette: 'cyan' },
  ],
});

let ctx = null, player = null, view = null, analyser = null, stopSrc = null;

function drawScope() {
  const w = scopeCanvas.width, h = scopeCanvas.height;
  scopeCtx.fillStyle = '#0d1420';
  scopeCtx.fillRect(0, 0, w, h);
  scopeCtx.strokeStyle = '#1a1a3a';
  scopeCtx.lineWidth = 1;
  scopeCtx.beginPath();
  scopeCtx.moveTo(0, h / 2);
  scopeCtx.lineTo(w, h / 2);
  scopeCtx.stroke();
  if (analyser && sessionSettings.get('scopeMode') !== 1) {
    const data = new Float32Array(analyser.fftSize);
    analyser.getFloatTimeDomainData(data);
    const scale = Number(sessionSettings.get('scopeGain') ?? 1.4);
    scopeCtx.strokeStyle = '#22d3ee';
    scopeCtx.lineWidth = 1.75;
    scopeCtx.beginPath();
    for (let i = 0; i < data.length; i++) {
      const x = (i / (data.length - 1)) * w;
      const y = (0.5 - Math.max(-1, Math.min(1, data[i] * scale)) * 0.45) * h;
      i === 0 ? scopeCtx.moveTo(x, y) : scopeCtx.lineTo(x, y);
    }
    scopeCtx.stroke();
  }
  requestAnimationFrame(drawScope);
}
drawScope();

const startBtn = mountButton(document.getElementById('startSlot'), {
  label: 'Start audio',
  variant: 'run',
  onClick: async () => {
    if (player) {
      view?.dispose(); view = null;
      stopSrc?.(); stopSrc = null;
      await player.close(); player = null;
      await ctx.close(); ctx = null; analyser = null;
      startBtn.setLabel('Start audio');
      startBtn.setBg('#0f766e');
      statusEl.textContent = 'Stopped';
      statusEl.className = 'mf-status';
      faceEl.className = 'mf-card';
      faceEl.innerHTML = '<p class="mf-hint">Press Start audio to boot the Rust/WASM engine and mount live controls.</p>';
      return;
    }
    try {
      ctx = new AudioContext();
      analyser = ctx.createAnalyser();
      analyser.fftSize = 1024;
      analyser.connect(ctx.destination);
      ${
        isInst
          ? `player = await startInstrument(device, { context: ctx, output: analyser });`
          : `const bus = ctx.createGain(); bus.gain.value = 0.14;
      const oscs = [65.41, 98.0, 155.56, 233.08].map((f) => {
        const o = ctx.createOscillator(); o.type = 'sawtooth'; o.frequency.value = f; o.connect(bus); o.start(); return o;
      });
      stopSrc = () => oscs.forEach((o) => { try { o.stop(); } catch {} });
      player = await startEffect(device, { context: ctx, input: bus, output: analyser });`
      }
      faceEl.className = '';
      faceEl.replaceChildren();
      view = mountDeviceView(faceEl, device, player);
      startBtn.setLabel('Stop audio');
      startBtn.setBg('#b91c1c');
      statusEl.textContent = 'Running · ' + ctx.sampleRate + ' Hz';
      statusEl.className = 'mf-status live';
    } catch (err) {
      statusEl.textContent = 'Error: ' + err.message;
      statusEl.className = 'mf-status err';
    }
  },
});
</script>
</body>
</html>
`;

  await writeFile(join(dir, deviceFile), deviceCode);
  if (withWeb) {
    await writeFile(join(dir, 'index.html'), webHtml);
  }
  if (!existsSync(join(dir, 'package.json'))) {
    await writeFile(join(dir, 'package.json'), JSON.stringify(pkgJson, null, 2) + '\n');
  }
  console.log(`Scaffolded ${isInst ? 'instrument' : 'effect'} in ${dir}:`);
  console.log(`  - ${deviceFile}`);
  if (withWeb) console.log(`  - index.html (Manifold House UI)`);
  console.log(`  - package.json`);
  console.log(
    `\nNext:\n  npx manifold inspect ${join(dir, deviceFile)}\n  npx manifold render ${join(dir, deviceFile)} --compare cutoff=300:8000\n  npx manifold preview ${withWeb ? `${dir} --isolated` : join(dir, deviceFile)}`,
  );
  return 0;
}
