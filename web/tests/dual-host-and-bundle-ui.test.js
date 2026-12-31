import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath, pathToFileURL } from 'node:url';
import {
  createDualHostPlayer,
  createRemoteViewportFit,
  encodeQrMatrix,
} from '../../packages/manifold/browser.js';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..');
const CLI = join(ROOT, 'packages', 'manifold', 'cli.js');

function makeScratchDir(prefix) {
  const base = process.env.TMPDIR || join(ROOT, 'web', '.tmp-dual-host-tests');
  mkdirSync(base, { recursive: true });
  return mkdtempSync(join(base, prefix));
}

test('createDualHostPlayer defers listeners across lazy boot, unlocks suspended desktop audio, and normalizes telemetry', async () => {
  const controlListeners = new Set();
  const appStateListeners = new Set();
  const contextStateListeners = new Set();
  let contextState = 'suspended';
  let closedCount = 0;
  let lastSetControl = null;

  const fakePlayer = {
    ready: true,
    values: { cutoff: 1200 },
    controls: { cutoff: { min: 80, max: 12000, default: 1200 } },
    presets: [],
    modSources: [],
    modRoutes: [],
    morphBankSlots: [],
    context: {
      get state() {
        return contextState;
      },
      addEventListener(ev, fn) {
        if (ev === 'statechange') contextStateListeners.add(fn);
      },
      removeEventListener(ev, fn) {
        if (ev === 'statechange') contextStateListeners.delete(fn);
      },
      async resume() {
        contextState = 'running';
        for (const fn of contextStateListeners) fn();
      },
    },
    onControl(fn) {
      controlListeners.add(fn);
      return () => controlListeners.delete(fn);
    },
    onRemoteAppState(fn) {
      appStateListeners.add(fn);
      return () => appStateListeners.delete(fn);
    },
    getControl(k) {
      return this.values[k];
    },
    async setControl(k, v) {
      lastSetControl = [k, v];
      this.values = { ...this.values, [k]: v };
      for (const fn of controlListeners) fn(this.values);
      return true;
    },
    async noteOn() {
      return true;
    },
    readCpuTelemetry() {
      return {
        avgCpuLoad: 0.14,
        avgBlockUs: 370,
        peakBlockUs: 510,
        quantumUs: 2666.7,
        overloadLevel: 0,
        overloadEvents: 0,
        blockCount: 12,
      };
    },
    getQualityReport() {
      return {
        mode: 'auto',
        effectiveTier: 'studio',
        avgCpuLoad: 0.14,
        overloadLevel: 0,
        overloadEvents: 0,
      };
    },
    getRemoteMeters() {
      return { rms: 0.25, peak: 0.62, nodeMeters: { out: [0.25, 0.62] }, updatedAt: 1234 };
    },
    async close() {
      closedCount++;
    },
  };

  let factoryWaitForResume = null;
  const dual = createDualHostPlayer({
    autoStartDesktop: false,
    unlockOnGesture: false,
    closeOnPageHide: false,
    hostFactory: async ({ waitForResume }) => {
      factoryWaitForResume = waitForResume;
      return fakePlayer;
    },
  });

  // Register listeners BEFORE boot — they must fire once the underlying player starts.
  const seenStates = [];
  const seenControls = [];
  const seenAppStates = [];
  dual.onStateChange((s) => seenStates.push(s));
  dual.onControl((vals) => seenControls.push(vals));
  dual.onRemoteAppState((st) => seenAppStates.push(st));

  assert.equal(dual.state, 'idle');
  assert.equal(dual.ready, false);

  // Lazy start attaches in desktop suspended mode (`waitForResume: false`).
  await dual.start();
  assert.equal(factoryWaitForResume, false);
  assert.equal(dual.state, 'ready');
  assert.equal(dual.ready, true);

  await dual.setControl('cutoff', 2400);
  assert.deepEqual(lastSetControl, ['cutoff', 2400]);
  assert.equal(seenControls.length, 1);
  assert.equal(seenControls[0].cutoff, 2400);

  for (const fn of appStateListeners) fn({ orbit: 'tour' });
  assert.deepEqual(seenAppStates, [{ orbit: 'tour' }]);

  // noteOn triggers ensureRunning() -> resumes AudioContext -> state becomes 'running'.
  await dual.noteOn(60, 100);
  assert.equal(dual.state, 'running');

  const tel = dual.getTelemetry();
  assert.equal(tel.rms, 0.25);
  assert.equal(tel.peak, 0.62);
  assert.equal(tel.cpu.avgCpuLoad, 0.14);
  assert.equal(tel.quality.effectiveTier, 'studio');

  await dual.close();
  assert.equal(closedCount, 1);
  assert.equal(dual.state, 'closed');
  assert.deepEqual(seenStates, ['starting', 'ready', 'running', 'closed']);
});

test('createDualHostPlayer skips createDevice() completely in zero-lowering remoteClient mode', async () => {
  let deviceCreated = false;
  let seenRemoteFlag = false;
  const dual = createDualHostPlayer({
    remoteClient: true,
    closeOnPageHide: false,
    createDevice: () => {
      deviceCreated = true;
      throw new Error('must never lower a device on remote client');
    },
    hostFactory: async ({ isRemoteClient }) => {
      seenRemoteFlag = isRemoteClient;
      return {
        ready: true,
        context: null,
        values: {},
        controls: {},
        presets: [],
        modSources: [],
        modRoutes: [],
        morphBankSlots: [],
        async close() {},
      };
    },
  });

  await dual.start();
  assert.equal(dual.isRemoteClient, true);
  assert.equal(seenRemoteFlag, true);
  assert.equal(deviceCreated, false);
  assert.equal(dual.state, 'running');
  await dual.close();
});

test('createRemoteViewportFit scales and rotates cleanly without getBoundingClientRect feedback', () => {
  const style = { touchAction: '', transformOrigin: '', transform: '', width: '', height: '' };
  const fakeEl = {
    style,
    getBoundingClientRect() {
      throw new Error('must never read getBoundingClientRect on transformed element');
    },
  };

  let vp = { width: 1000, height: 600, dpr: 2 };
  const fit = createRemoteViewportFit(fakeEl, {
    width: 1440,
    height: 900,
    orientation: 'landscape',
    viewport: () => vp,
  });

  assert.equal(style.touchAction, 'none');
  assert.equal(fit.isRotated(), false);
  assert.ok(fit.getScale() > 0.6 && fit.getScale() < 0.7);
  assert.match(style.transform, /scale\(/);

  // Portrait phone viewport rotates 90deg to fit landscape 1440x900 cleanly.
  vp = { width: 420, height: 900, dpr: 3 };
  const m = fit.update();
  assert.equal(m.rotated, true);
  assert.equal(fit.isRotated(), true);
  assert.match(style.transform, /rotate\(90deg\)/);

  fit.dispose();
  assert.equal(style.touchAction, '');
  assert.equal(style.transform, '');
});

test('encodeQrMatrix produces valid ISO/IEC 18004 QR matrices across versions and EC levels', () => {
  const shortQr = encodeQrMatrix('http://127.0.0.1:4780/', { ecc: 'M' });
  assert.equal(shortQr.version, 2);
  assert.equal(shortQr.size, 25);
  assert.equal(shortQr.modules.length, 25 * 25);

  // Top-left, top-right, and bottom-left 7x7 finder corners must be dark on outer border + 3x3 center.
  for (const [oy, ox] of [
    [0, 0],
    [0, shortQr.size - 7],
    [shortQr.size - 7, 0],
  ]) {
    assert.equal(shortQr.isDark(ox, oy), true);
    assert.equal(shortQr.isDark(ox + 6, oy + 6), true);
    assert.equal(shortQr.isDark(ox + 1, oy + 1), false);
    assert.equal(shortQr.isDark(ox + 3, oy + 3), true);
  }
  // Dark module at (8, size - 8)
  assert.equal(shortQr.isDark(8, shortQr.size - 8), true);
  // Timing pattern alternates on row 6 / col 6
  assert.equal(shortQr.isDark(8, 6), true);
  assert.equal(shortQr.isDark(9, 6), false);

  // Longer Tailscale Remote URL cleanly steps up version.
  const longQr = encodeQrMatrix('http://100.112.48.9:4780/apps/morphulator/?remote=1', {
    ecc: 'Q',
  });
  assert.ok(longQr.version >= 4 && longQr.size === 17 + longQr.version * 4);

  assert.throws(() => encodeQrMatrix('hi', { ecc: 'Z' }), /Unsupported QR error-correction level/);
});

test('manifold bundle-ui CLI bundles entry, CSS, and device metadata into a validated WebView ES module', async () => {
  const scratch = makeScratchDir('manifold-bundle-ui-');
  try {
    const devPath = join(scratch, 'device.js');
    const cssPath = join(scratch, 'styles.css');
    const entryPath = join(scratch, 'webview-entry.js');
    const outPath = join(scratch, 'webview-source.generated.js');

    writeFileSync(
      devPath,
      `import { createInstrument, oscillator, lowPassFilter } from '${join(ROOT, 'packages', 'manifold', 'index.js')}';
export function createBundleDevice() {
  const synth = createInstrument({ id: 'bundle-test', name: 'Bundle Test' });
  const osc = synth.add('osc', oscillator, { waveform: 'saw', frequency: 220 });
  const filt = synth.add('filt', lowPassFilter, { cutoff: 1400, resonance: 0.4 });
  synth.control('cutoff', filt.parameters.cutoff, { label: 'Cutoff', min: 100, max: 10000, default: 1400, unit: 'Hz' });
  synth.chain(osc, filt, synth.outputs.audio);
  return { synth, extras: true };
}
export default createBundleDevice().synth;
`,
    );
    writeFileSync(cssPath, '.mf-root { color: #00e5ff; }\n');
    writeFileSync(
      entryPath,
      `export default function mount(root) {
  const style = document.createElement('style');
  style.textContent = __MANIFOLD_WEBVIEW_CSS__;
  root.appendChild(style);
  root.dataset.controls = String(Object.keys(__MANIFOLD_CONTROLS_META__).length);
  root.dataset.targets = String(Object.keys(__MANIFOLD_NATIVE_GRAPH_MAP__.targetsByControl).length);
  root.dataset.bands = String(__PROQ_CAPABILITIES__.bands);
  root.dataset.tag = __BUILD_TAG__;
  return { dispose() {} };
}
`,
    );

    const out = execFileSync(
      process.execPath,
      [
        CLI,
        'bundle-ui',
        entryPath,
        '--device',
        devPath,
        '--device-export',
        'createBundleDevice',
        '--css',
        cssPath,
        '--out',
        outPath,
        '--width',
        '1280',
        '--height',
        '760',
        '--define',
        '__PROQ_CAPABILITIES__={"bands":24}',
        '--define',
        '__BUILD_TAG__=canary',
        '--json',
      ],
      { encoding: 'utf8' },
    );

    const summary = JSON.parse(out);
    assert.equal(summary.ok, true);
    assert.equal(summary.width, 1280);
    assert.equal(summary.height, 760);
    assert.equal(summary.controlCount, 1);
    assert.equal(summary.targetCount, 1);
    assert.ok(existsSync(outPath));

    const generated = await import(pathToFileURL(outPath).href);
    assert.equal(generated.WEBVIEW_WIDTH, 1280);
    assert.equal(generated.WEBVIEW_HEIGHT, 760);
    assert.equal(generated.WEBVIEW_SPEC.version, 1);
    assert.ok(generated.WEBVIEW_SOURCE.includes('#00e5ff'));
    assert.ok(generated.WEBVIEW_SOURCE.includes('cutoff'));
    assert.ok(generated.WEBVIEW_SOURCE.includes('24'));
    assert.ok(generated.WEBVIEW_SOURCE.includes('canary'));
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
});

test('device.validate() surfaces 256-slot concrete modulation-route budget pressure early', async () => {
  const { createInstrument, oscillator, lowPassFilter, lfo } = await import(
    '../../packages/manifold/index.js'
  );
  const synth = createInstrument({ id: 'mod-budget', name: 'Mod Budget' });
  const mod = synth.add('lfo', lfo, { rate: 1.5 });
  synth.modSource('lfo1', mod.outputs.out);

  // 8 voices x 25 routes/voice = 200 concrete slots (>= 192 pressure threshold, < 256 limit)
  const voices = synth.poly(8, (v) => {
    const osc = v.add('osc', oscillator, { waveform: 'saw' });
    const f1 = v.add('f1', lowPassFilter, { cutoff: 1200 });
    v.chain(osc, f1, v.outputs.audio);
    v.connect(v.inputs.pitch, osc.inputs.frequency);
    for (let i = 0; i < 25; i++) {
      v.modRoute('lfo1', i % 2 === 0 ? f1.parameters.cutoff : f1.parameters.resonance, {
        id: `r${i}`,
        amount: 0.01,
      });
    }
  });
  synth.chain(synth.inputs.midi, voices, synth.outputs.audio);

  const report = synth.validate();
  assert.equal(report.valid, true);
  const pressure = report.warnings.find((w) => w.code === 'mod-route-budget-pressure');
  assert.ok(
    pressure,
    `expected mod-route-budget-pressure warning, got: ${JSON.stringify(report.warnings)}`,
  );
  assert.equal(pressure.used, 200);
  assert.equal(pressure.limit, 256);
  assert.equal(pressure.headroom, 56);
});
