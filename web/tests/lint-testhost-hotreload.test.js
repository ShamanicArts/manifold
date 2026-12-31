import test from 'node:test';
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { fileURLToPath } from 'node:url';
import {
  createEffect,
  createInstrument,
  adsr,
  oscillator,
  svf,
} from '../../packages/manifold/index.js';
import { lintDevice } from '../../packages/manifold/cli/lint.js';
import { createResilientReloadController } from '../../packages/manifold/cli/preview.js';
import { createMockPluginHost } from '../../packages/manifold/test-host.js';

const execFileAsync = promisify(execFile);
const CLI_PATH = fileURLToPath(new URL('../../packages/manifold/cli.js', import.meta.url));
const EXAMPLE_EFFECT = fileURLToPath(
  new URL('../../packages/manifold/examples/filter-instrument.js', import.meta.url),
);

test('lintDevice catches voice-level feedback, passive wheel, primary-pointer multitouch, and canvas sprawl traps', () => {
  const synth = createInstrument({ id: 'leaky-synth', name: 'Leaky Synth' });
  const voices = synth.poly(4, (v) => {
    const osc = v.add('osc', oscillator, { waveform: 'saw', level: 0.4 });
    const env = v.add('env', adsr, { attack: 0.01, decay: 0.1, sustain: 0.5, release: 0.1 });
    v.connect(v.inputs.pitch, osc.inputs.frequency);
    v.connect(v.inputs.gate, env.inputs.gate);
    v.chain(osc, env, v.outputs.audio);
    // Intentionally omit v.level(env.outputs.level) to trigger dsp.voice-missing-level-feedback
  });
  synth.chain(synth.inputs.midi, voices, synth.outputs.audio);

  const badUiSource = `
    el.addEventListener('wheel', (e) => e.preventDefault());
    el.addEventListener('wheel', (e) => e.preventDefault(), { passive: false });
    el.addEventListener('pointerdown', (e) => { if (e.isPrimary === false) return; });
    const html = '<canvas></canvas><canvas></canvas><canvas></canvas><canvas></canvas><canvas></canvas><canvas></canvas>';
  `;

  const report = lintDevice(synth, { source: badUiSource, file: 'leaky.js' });
  const codes = new Set(report.diagnostics.map((d) => d.code));
  const wheelDiags = report.diagnostics.filter((d) => d.code === 'ui.passive-wheel-trap');
  assert.equal(
    wheelDiags.length,
    1,
    'arrow listener with { passive: false } must not false-positive',
  );
  assert.ok(codes.has('dsp.missing-idle-sleep'), `missing dsp.missing-idle-sleep in ${[...codes]}`);
  assert.ok(
    codes.has('dsp.voice-missing-level-feedback'),
    `missing dsp.voice-missing-level-feedback in ${[...codes]}`,
  );
  assert.ok(codes.has('ui.passive-wheel-trap'), `missing ui.passive-wheel-trap in ${[...codes]}`);
  assert.ok(
    codes.has('ui.primary-pointer-multitouch-trap'),
    `missing ui.primary-pointer-multitouch-trap in ${[...codes]}`,
  );
  assert.ok(codes.has('ui.canvas-sprawl'), `missing ui.canvas-sprawl in ${[...codes]}`);

  // Passing null / missing graph must fail explicitly (never silent ok: true).
  const missing = lintDevice(null, { file: 'missing.js' });
  assert.equal(missing.ok, false);
  assert.ok(missing.diagnostics.some((d) => d.code === 'graph.missing'));
});

test('manifold lint CLI emits clean structured --json including --confined mode', async () => {
  const { stdout } = await execFileAsync(process.execPath, [
    CLI_PATH,
    'lint',
    EXAMPLE_EFFECT,
    '--json',
  ]);
  const parsed = JSON.parse(stdout);
  assert.equal(parsed.ok, true, stdout);
  assert.equal(parsed.schemaVersion, 1);
  assert.equal(parsed.errorCount, 0);

  const confinedRes = await execFileAsync(process.execPath, [
    CLI_PATH,
    'lint',
    EXAMPLE_EFFECT,
    '--confined',
    '--json',
  ]);
  const confined = JSON.parse(confinedRes.stdout);
  assert.equal(confined.ok, true, confinedRes.stdout);
  assert.equal(confined.errorCount, 0);
});

test('createMockPluginHost drives controls, gestures, automation suppression, presets, MIDI, editorState, and context menus', async () => {
  const fx = createEffect({ id: 'mock-fx', name: 'Mock FX' });
  const filter = fx.add('filter', svf);
  fx.control('cutoff', filter.parameters.cutoff, {
    min: 80,
    max: 16000,
    default: 1200,
    unit: 'Hz',
  });
  fx.chain(fx.inputs.audio, filter, fx.outputs.audio);
  fx.preset('Dark', { cutoff: 420 });

  const host = createMockPluginHost(fx, { editorState: { tab: 'main' } });
  const seenControls = [];
  host.onControl((c) => seenControls.push(c));

  assert.equal(host.values.cutoff, 1200);
  assert.equal(host.isGestureActive('/cutoff'), false);

  // Gesture latching suppresses inbound DAW automation until gesture ends.
  assert.equal(host.beginGesture('/cutoff'), true);
  assert.equal(host.isGestureActive('/cutoff'), true);
  assert.equal(host.hasActiveGestures(), true);
  assert.equal(host.simulateHostAutomation('/cutoff', 5000), false);
  assert.equal(host.values.cutoff, 1200);

  await host.setControl('cutoff', 2400);
  assert.equal(host.values.cutoff, 2400);
  assert.equal(host.endGesture('/cutoff'), true);
  assert.equal(host.hasActiveGestures(), false);

  assert.equal(host.simulateHostAutomation('/cutoff', 5000), true);
  assert.equal(host.values.cutoff, 5000);

  // Preset loading, MIDI, editorState, and host context menus all log cleanly.
  assert.equal(await host.loadPreset('Dark'), true);
  assert.equal(host.values.cutoff, 420);
  host.noteOn(60, 110);
  host.noteOff(60);
  assert.equal(host.openHostParameterMenu('/cutoff', { x: 100, y: 200 }), true);
  assert.deepEqual(host.setEditorState({ zoom: 1.25, nested: { a: 1 } }), {
    tab: 'main',
    zoom: 1.25,
    nested: { a: 1 },
  });
  const snapState = host.getEditorState();
  snapState.nested.a = 999;
  assert.equal(host.getEditorState().nested.a, 1, 'getEditorState must deep-clone nested state');
  host.setEditorState({ tab: null, nested: undefined });
  assert.deepEqual(host.getEditorState(), { zoom: 1.25 });
  assert.throws(() => host.setEditorState({ huge: 'x'.repeat(70000) }), RangeError);

  assert.equal(host.log.gestures.length, 2);
  assert.equal(host.log.midiEvents.length, 2);
  assert.deepEqual(host.log.contextMenus, [{ path: '/cutoff', id: 1000, x: 100, y: 200 }]);
  assert.ok(seenControls.length >= 3);
  host.close();
});

test('createResilientReloadController keeps last working state alive on reload error and recovers on fix', async () => {
  const initial = { name: 'v1' };
  let phase = 0;
  const reloads = [];
  const errors = [];

  const controller = createResilientReloadController({
    initial,
    load: async () => {
      phase++;
      if (phase === 1) throw new SyntaxError('Unexpected token } at line 12');
      return { name: 'v2' };
    },
    onReload: (ev) => reloads.push(ev),
    onError: (err) => errors.push(err),
  });

  // Failing save keeps lastGood = v1 and records structured diagnostic.
  const failed = await controller.reload();
  assert.equal(failed.ok, false);
  assert.equal(controller.getLastGood(), initial);
  assert.equal(controller.getRevision(), 1);
  assert.equal(errors.length, 1);
  assert.match(errors[0].message, /Unexpected token/);

  // Fixed save clears error, bumps revision, and updates lastGood = v2.
  const ok = await controller.reload();
  assert.equal(ok.ok, true);
  assert.deepEqual(controller.getLastGood(), { name: 'v2' });
  assert.equal(controller.getLastError(), null);
  assert.equal(controller.getRevision(), 2);
  assert.equal(reloads.length, 1);

  // Overlapping reloads: a slow older reload must never overwrite a faster newer revision.
  let resolveSlow;
  let call = 0;
  const raceCtrl = createResilientReloadController({
    initial: { name: 'v0' },
    load: () => {
      call++;
      if (call === 1) {
        return new Promise((r) => {
          resolveSlow = () => r({ name: 'stale-v1' });
        });
      }
      return Promise.resolve({ name: 'fresh-v2' });
    },
  });
  const pSlow = raceCtrl.reload();
  const pFast = raceCtrl.reload();
  await pFast;
  resolveSlow();
  const slowRes = await pSlow;
  assert.equal(slowRes.stale, true);
  assert.deepEqual(raceCtrl.getLastGood(), { name: 'fresh-v2' });
});
