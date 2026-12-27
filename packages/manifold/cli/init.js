// `manifold init`: scaffold a starter effect or instrument project.
import { existsSync } from 'node:fs';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { basename, join, relative, resolve } from 'node:path';
import { scaffoldBloodProject } from './blood.js';
import { PKG_META } from './shared.js';

const PKG_VERSION = PKG_META.version;

export async function cmdInit(positionals, flags) {
  const wantsForce = positionals.includes('-f');
  const initWithArgs = positionals.filter((arg) => arg !== '-f');
  if (wantsForce) flags.force = true;
  if (flags.help || !initWithArgs[0]) {
    console.log(
      'Usage: manifold init <dir> [--effect | --instrument | --rack | --blood] [--web] [--force | -f] [--type-id <ns/name>]\n' +
        '  Scaffold a minimal Manifold Device, modular Rack, or Blood DSP node project.\n' +
        '  Pass --blood to scaffold a Blood DSP node with the bundled manifold_node SDK and @budget zero-alloc test.\n' +
        '  Pass --web (automatic for --rack) to include a Manifold House UI index.html shell.\n' +
        '  Pass --force or -f to overwrite existing scaffold files.',
    );
    return initWithArgs[0] ? 0 : 2;
  }
  const dir = resolve(initWithArgs[0]);
  const name =
    basename(dir)
      .replace(/[^A-Za-z0-9_-]/g, '-')
      .toLowerCase() || 'manifold-device';
  if (flags.blood) {
    return await scaffoldBloodProject(dir, name, flags);
  }
  const isRack = Boolean(flags.rack);
  const isInst = Boolean(flags.instrument) && !isRack;
  const withWeb = Boolean(flags.web) || isRack;

  const deviceFile = isRack ? 'rack.js' : isInst ? 'instrument.js' : 'effect.js';
  // package.json and .npmrc are merged non-destructively below so `manifold init`
  // can initialize inside an existing npm project without clobbering user config.
  const targetFiles = [deviceFile, ...(withWeb ? ['index.html'] : [])];
  const forceOverwrite =
    flags.force === true ||
    flags.force === 1 ||
    (typeof flags.force === 'string' && /^(true|1|yes)$/i.test(flags.force.trim()));
  const existingFiles = targetFiles.filter((file) => existsSync(join(dir, file)));
  if (existingFiles.length && !forceOverwrite) {
    console.error(
      `Refusing to overwrite existing file(s) in ${dir}: ${existingFiles.join(', ')}\n` +
        'Pass --force (-f) to overwrite.',
    );
    return 1;
  }
  await mkdir(dir, { recursive: true });
  const rackCode = `import {
  analogFilter,
  createEffect,
  createRack,
  fdnTank,
  modDelay,
  wavefolder,
} from '@shamanicarts/manifold';

const foldMod = createEffect({ id: '${name}-fold', name: 'Wavefolder' });
const wf = foldMod.add('wf', wavefolder, { folds: 2.6, symmetry: 0.15, mix: 0.65 });
foldMod.expose('Fold', {
  drive: wf.parameters.folds,
  symmetry: wf.parameters.symmetry,
  mix: wf.parameters.mix,
});
foldMod.chain(foldMod.inputs.audio, wf, foldMod.outputs.audio);

const filterMod = createEffect({ id: '${name}-filter', name: 'Analog Filter' });
const flt = filterMod.add('flt', analogFilter, { cutoffHz: 1850, resonance: 0.42, driveDb: 2.5 });
filterMod.expose('Filter', {
  cutoff: flt.parameters.cutoffHz,
  resonance: flt.parameters.resonance,
  drive: flt.parameters.driveDb,
});
filterMod.chain(filterMod.inputs.audio, flt, filterMod.outputs.audio);

const delayMod = createEffect({ id: '${name}-delay', name: 'Mod Delay' });
const dly = delayMod.add('dly', modDelay, { timeLeftMs: 320, feedback: 0.42, mix: 0.34 });
delayMod.expose('Delay', {
  time: dly.parameters.timeLeftMs,
  feedback: dly.parameters.feedback,
  mix: dly.parameters.mix,
});
delayMod.chain(delayMod.inputs.audio, dly, delayMod.outputs.audio);

const spaceMod = createEffect({ id: '${name}-space', name: 'FDN Reverb Tank' });
const fdn = spaceMod.add('fdn', fdnTank, { decaySec: 3.4, highDampHz: 5500, mix: 0.4 });
spaceMod.expose('Space', {
  decay: fdn.parameters.decaySec,
  damping: fdn.parameters.highDampHz,
  mix: fdn.parameters.mix,
});
spaceMod.chain(spaceMod.inputs.audio, fdn, spaceMod.outputs.audio);

export const rack = createRack({
  id: '${name}',
  name: '${name}',
  kind: 'effect',
  probed: true,
  cols: 12,
  modules: [
    { id: 'fold', name: 'Wavefolder', kind: 'SHAPER', palette: 'amber', device: foldMod, layout: { col: 0, row: 0, colSpan: 4, rowSpan: 3 } },
    { id: 'filter', name: 'Analog Filter', kind: 'FILTER', palette: 'blue', device: filterMod, layout: { col: 4, row: 0, colSpan: 4, rowSpan: 3 } },
    { id: 'delay', name: 'Mod Delay', kind: 'TIME', palette: 'violet', device: delayMod, layout: { col: 8, row: 0, colSpan: 4, rowSpan: 3 } },
    { id: 'space', name: 'FDN Reverb Tank', kind: 'SPACE', palette: 'green', device: spaceMod, layout: { col: 6, row: 3, colSpan: 6, rowSpan: 3 } },
  ],
});

export default rack.toDevice();
`;
  const deviceCode = isRack
    ? rackCode
    : isInst
      ? `import { createInstrument, voiceSynth, lowPassFilter, stereoDelay } from '@shamanicarts/manifold';

const synth = createInstrument({ id: '${name}', name: '${name}' });
const voice = synth.add('voice', voiceSynth);
const filter = synth.add('filter', lowPassFilter);
const delay = synth.add('delay', stereoDelay);

voice.configure({ waveform: 'Saw', attack: 0.01, decay: 0.25, sustain: 0.4, release: 0.35, level: 0.25 });
filter.configure({ cutoff: 2400, resonance: 0.5 });
delay.configure({ leftTimeMs: 250, rightTimeMs: 375, feedback: 0.35, mix: 0.28, pingPong: 'On' });

export const cutoff = synth.control('cutoff', filter.parameters.cutoff, {
  label: 'Cutoff', min: 120, max: 12000, default: 2400, unit: 'Hz', group: 'Tone',
});
export const resonance = synth.control('resonance', filter.parameters.resonance, {
  label: 'Resonance', min: 0.1, max: 0.95, default: 0.5, group: 'Tone',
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
  ui.keyboard({ id: 'keys', firstNote: 48, noteCount: 25, group: 'Play' });
});

export default synth;
`
      : `import { createEffect, distortion, modulatedSvf, lfo, crossfader } from '@shamanicarts/manifold';

const fx = createEffect({ id: '${name}', name: '${name}' });
const driveNode = fx.add('drive', distortion).configure({ drive: 3.5, wetMix: 1, output: 0.85 });
const filter = fx.add('filter', modulatedSvf).configure({ mode: 'Lowpass', cutoff: 1400, resonance: 0.55, cvDepthHz: 1800 });
const mod = fx.add('lfo', lfo).configure({ waveform: 'Sine', rate: 1.5 });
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
      export: `manifold export ${deviceFile}`,
    },
    dependencies: {
      '@shamanicarts/manifold': `npm:@jsr/shamanicarts__manifold@^${PKG_VERSION}`,
    },
  };

  const importMapJson = `{
  "imports": {
    "@shamanicarts/manifold": "/node_modules/@shamanicarts/manifold/index.js",
    "@shamanicarts/manifold/browser": "/node_modules/@shamanicarts/manifold/browser.js",
    "@shamanicarts/manifold/rack": "/node_modules/@shamanicarts/manifold/rack.js",
    "@shamanicarts/manifold/graph": "/node_modules/@shamanicarts/manifold/graph.js",
    "@shamanicarts/manifold/presentation": "/node_modules/@shamanicarts/manifold/presentation.js",
    "@shamanicarts/manifold/catalog": "/node_modules/@shamanicarts/manifold/catalog.generated.js",
    "@shamanicarts/manifold/ui": "/node_modules/@shamanicarts/manifold/ui/index.js",
    "@shamanicarts/manifold/ui/styles": "/node_modules/@shamanicarts/manifold/ui/styles.js",
    "@shamanicarts/manifold/ui/theme": "/node_modules/@shamanicarts/manifold/ui/theme.js",
    "@shamanicarts/manifold/ui/widgets": "/node_modules/@shamanicarts/manifold/ui/widgets.js",
    "@shamanicarts/manifold/ui/daw-widgets": "/node_modules/@shamanicarts/manifold/ui/daw-widgets.js",
    "@shamanicarts/manifold/ui/looper": "/node_modules/@shamanicarts/manifold/ui/looper-widgets.js",
    "@shamanicarts/manifold/ui/looper-widgets": "/node_modules/@shamanicarts/manifold/ui/looper-widgets.js",
    "@shamanicarts/manifold/ui/bind": "/node_modules/@shamanicarts/manifold/ui/bind.js",
    "@shamanicarts/manifold/ui/grid": "/node_modules/@shamanicarts/manifold/ui/grid.js",
    "@shamanicarts/manifold/ui/rack": "/node_modules/@shamanicarts/manifold/ui/rack.js",
    "@shamanicarts/manifold/ui/slider": "/node_modules/@shamanicarts/manifold/ui/compact-slider.js",
    "@shamanicarts/manifold/ui/dropdown": "/node_modules/@shamanicarts/manifold/ui/dropdown.js",
    "@shamanicarts/manifold/ui/scope-widgets": "/node_modules/@shamanicarts/manifold/ui/scope-widgets.js",
    "@shamanicarts/manifold/ui/workflow-widgets": "/node_modules/@shamanicarts/manifold/ui/workflow-widgets.js",
    "@shamanicarts/manifold/ui/value-controls": "/node_modules/@shamanicarts/manifold/ui/value-controls.js",
    "@shamanicarts/manifold/ui/overlays": "/node_modules/@shamanicarts/manifold/ui/overlays.js",
    "@shamanicarts/manifold/ui/layout-primitives": "/node_modules/@shamanicarts/manifold/ui/layout-primitives.js",
    "@shamanicarts/manifold/ui/control-styles": "/node_modules/@shamanicarts/manifold/ui/control-styles.js",
    "@shamanicarts/manifold/": "/node_modules/@shamanicarts/manifold/"
  }
}`;

  const rackHtml = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${name} — Manifold Modular Rack</title>
<link rel="stylesheet" href="/node_modules/@shamanicarts/manifold/ui/manifold-ui.css">
<link rel="stylesheet" href="/node_modules/@shamanicarts/manifold/ui/project-view.css">
<script type="importmap">
${importMapJson}
</script>
</head>
<body class="mf-app">
  <header class="mf-header">
    <div class="mf-brand">
      <span class="mf-brand-wordmark">MANIFOLD</span>
      <strong>${name}</strong>
      <span class="mf-sub">Modular Rack</span>
    </div>
    <span class="mf-status" id="status">Idle</span>
    <span class="mf-spacer"></span>
    <div id="themeSlot" style="width: 152px;"></div>
    <div id="startSlot" style="width: 112px;"></div>
  </header>

  <main class="mf-main">
    <div id="rackSlot"></div>
  </main>

<script type="module">
import { rack as initialRack } from './rack.js';
import { startEffect } from '@shamanicarts/manifold/browser';
import {
  applyTheme,
  createBindings,
  mountButton,
  mountRack,
  mountThemeSwitcher,
} from '@shamanicarts/manifold/ui';

applyTheme(document.documentElement, 'manifold-slate');
mountThemeSwitcher(document.getElementById('themeSlot'), {
  active: 'manifold-slate',
});

const statusEl = document.getElementById('status');
const rackSlot = document.getElementById('rackSlot');
let currentRack = initialRack;
let ctx = null, player = null, bindings = null, stopSrc = null;

function mountLiveRack() {
  bindings?.destroy();
  bindings = player ? createBindings(player) : null;
  mountRack(rackSlot, {
    rack: currentRack,
    player,
    bindings,
    view: 'grid',
    packing: 'strict',
    onRackChange: async (nextRack) => {
      const orderChanged =
        nextRack.modules.map((m) => m.key + ':' + m.bypassed).join(',') !==
        currentRack.modules.map((m) => m.key + ':' + m.bypassed).join(',');
      currentRack = nextRack;
      if (player && orderChanged && typeof player.replaceDevice === 'function') {
        await player.replaceDevice(currentRack.toDevice());
      }
    },
  });
}
mountLiveRack();

const startBtn = mountButton(document.getElementById('startSlot'), {
  label: 'Start audio',
  variant: 'run',
  onClick: async () => {
    if (player) {
      stopSrc?.(); stopSrc = null;
      await player.close(); player = null;
      await ctx.close(); ctx = null;
      startBtn.setLabel('Start audio');
      statusEl.textContent = 'Stopped';
      statusEl.className = 'mf-status';
      mountLiveRack();
      return;
    }
    try {
      ctx = new AudioContext();
      const bus = ctx.createGain();
      bus.gain.value = 0.14;
      const oscs = [110.0, 164.81, 220.0, 277.18].map((f) => {
        const o = ctx.createOscillator(); o.type = 'sawtooth'; o.frequency.value = f; o.connect(bus); o.start(); return o;
      });
      stopSrc = () => oscs.forEach((o) => { try { o.stop(); } catch {} });
      player = await startEffect(currentRack.toDevice(), { context: ctx, input: bus, output: ctx.destination });
      startBtn.setLabel('Stop audio');
      statusEl.textContent = 'Running · ' + ctx.sampleRate + ' Hz';
      statusEl.className = 'mf-status live';
      mountLiveRack();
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

  const webHtml = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${name} — Manifold</title>
<link rel="stylesheet" href="/node_modules/@shamanicarts/manifold/ui/manifold-ui.css">
<link rel="stylesheet" href="/node_modules/@shamanicarts/manifold/ui/project-view.css">
<script type="importmap">
${importMapJson}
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
    ${isInst ? '<button type="button" class="mf-btn" id="midiStatus" title="Click to connect Web MIDI controller">MIDI</button>' : ''}
    <div id="themeSlot" style="width: 172px;"></div>
    <div id="startSlot" style="width: 112px;"></div>
  </header>

  <main class="mf-main">
    <section class="mf-card">
      <div class="mf-card-head">
        <h3 class="mf-card-title">Output Scope</h3>
        <span class="mf-card-meta">Real-time Rust/WASM AudioWorklet</span>
      </div>
      <div id="scopeSlot"></div>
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
  applyTheme,
  mountButton,
  mountDeviceView,
  mountOscilloscope,
  mountSettingsPanel,
  mountThemeSwitcher,
} from '@shamanicarts/manifold/ui';

applyTheme(document.documentElement, 'manifold-slate');
mountThemeSwitcher(document.getElementById('themeSlot'), {
  active: 'manifold-slate',
});

const statusEl = document.getElementById('status');
const modeEl = document.getElementById('mode');
const faceEl = document.getElementById('deviceFace');
const scopeWidget = mountOscilloscope(document.getElementById('scopeSlot'), { height: 118, palette: 'cyan' });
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

let ctx = null, player = null, view = null, analyser = null, stopSrc = null, scopeBuf = null;
${
  isInst
    ? `const midiBtn = document.getElementById('midiStatus');
const NOTE_NAMES = ['C', 'C#', 'D', 'Eb', 'E', 'F', 'F#', 'G', 'Ab', 'A', 'Bb', 'B'];
const fmtNote = (n) => NOTE_NAMES[n % 12] + (Math.floor(n / 12) - 1);
let midiAccess = null;
const boundMidi = new Set();
function updateMidiBadge() {
  if (!midiBtn) return;
  const names = midiAccess ? [...midiAccess.inputs.values()].filter((p) => p.state === 'connected').map((p) => p.name || p.id) : [];
  midiBtn.textContent = names.length ? 'MIDI · ' + names[0].slice(0, 16) : (midiAccess ? 'MIDI Ready' : 'MIDI');
  midiBtn.title = names.length ? 'Connected: ' + names.join(', ') : 'Click to connect Web MIDI controller';
}
function bindMidiInput(input) {
  if (boundMidi.has(input.id)) return;
  boundMidi.add(input.id);
  input.onmidimessage = (ev) => {
    const d = ev.data;
    if (!d || d.length < 2) return;
    const type = d[0] & 0xf0, ch = d[0] & 0x0f, d1 = d[1], d2 = d[2] ?? 0;
    if (type === 0x90 && d2 > 0) {
      if (midiBtn) midiBtn.textContent = 'MIDI · ' + fmtNote(d1);
      if (player) player.noteOn?.(d1, d2, ch)?.catch(() => {});
      else statusEl.textContent = 'MIDI ' + fmtNote(d1) + ' — press Start audio';
    } else if (type === 0x80 || (type === 0x90 && d2 === 0)) {
      player?.noteOff?.(d1, ch)?.catch(() => {});
    } else if (type === 0xe0) {
      player?.pitchBend?.(d1 | (d2 << 7), ch)?.catch(() => {});
    } else if (type === 0xb0) {
      if (d1 === 120 || d1 === 123) player?.allNotesOff?.(ch)?.catch(() => {});
      else player?.controlChange?.(d1, d2, ch)?.catch(() => {});
    }
  };
}
async function requestHardwareMidi() {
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
}
midiBtn?.addEventListener('click', () => {
  void requestHardwareMidi();
  if (!player) startBtn?.element?.click?.();
});
void requestHardwareMidi();`
    : ''
}

function tickScope() {
  if (analyser && sessionSettings.get('scopeMode') !== 1) {
    if (!scopeBuf || scopeBuf.length !== analyser.fftSize) {
      scopeBuf = new Float32Array(analyser.fftSize);
    }
    const data = scopeBuf;
    analyser.getFloatTimeDomainData(data);
    const scale = Number(sessionSettings.get('scopeGain') ?? 1.4);
    for (let i = 0; i < data.length; i++) data[i] *= scale;
    scopeWidget.setSamples(data);
  }
  requestAnimationFrame(tickScope);
}
tickScope();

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
    await writeFile(join(dir, 'index.html'), isRack ? rackHtml : webHtml);
  }
  const pkgPath = join(dir, 'package.json');
  let existingPkg = null;
  if (existsSync(pkgPath)) {
    try {
      existingPkg = JSON.parse(await readFile(pkgPath, 'utf8'));
    } catch {
      existingPkg = null;
    }
  }
  if (existingPkg && typeof existingPkg === 'object' && !Array.isArray(existingPkg)) {
    existingPkg.type ??= 'module';
    existingPkg.scripts = { ...(existingPkg.scripts ?? {}) };
    for (const [key, cmd] of Object.entries(pkgJson.scripts)) {
      if (!existingPkg.scripts[key]) existingPkg.scripts[key] = cmd;
    }
    existingPkg.dependencies = { ...(existingPkg.dependencies ?? {}) };
    for (const [key, version] of Object.entries(pkgJson.dependencies)) {
      if (!existingPkg.dependencies[key]) existingPkg.dependencies[key] = version;
    }
    await writeFile(pkgPath, JSON.stringify(existingPkg, null, 2) + '\n');
  } else {
    await writeFile(pkgPath, JSON.stringify(pkgJson, null, 2) + '\n');
  }
  const npmrcPath = join(dir, '.npmrc');
  const jsrLine = '@jsr:registry=https://npm.jsr.io';
  if (existsSync(npmrcPath)) {
    const existingNpmrc = await readFile(npmrcPath, 'utf8');
    if (!/^\s*@jsr:registry\s*=/m.test(existingNpmrc)) {
      const sep = existingNpmrc.length > 0 && !existingNpmrc.endsWith('\n') ? '\n' : '';
      await writeFile(npmrcPath, `${existingNpmrc}${sep}${jsrLine}\n`);
    }
  } else {
    await writeFile(npmrcPath, `${jsrLine}\n`);
  }
  console.log(
    `Scaffolded ${isRack ? 'modular rack' : isInst ? 'instrument' : 'effect'} in ${dir}:`,
  );
  console.log(`  - ${deviceFile}`);
  if (withWeb) console.log(`  - index.html (Manifold House UI${isRack ? ' + Rack' : ''})`);
  console.log(`  - package.json`);
  console.log(`  - .npmrc`);
  const relDir = relative(process.cwd(), dir) || '.';
  const relDevice = relative(process.cwd(), join(dir, deviceFile)) || deviceFile;
  console.log(
    `\nNext:\n  manifold preview ${withWeb ? relDir : relDevice}\n  manifold render ${relDevice}\n  manifold export ${relDevice}`,
  );
  return 0;
}
