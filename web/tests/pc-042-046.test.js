import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  adsr,
  analogFilter,
  createEffect,
  createInstrument,
  lfo,
  modulatedGain,
  oscillator,
  phaser,
  svf,
} from '../../packages/manifold/index.js';
import { BrowserDeviceHost } from '../../packages/manifold/device-browser.js';
import { createModulationSession } from '../../packages/manifold/ui/mod-session.js';
import { attachPieModOverlay } from '../../packages/manifold/ui/pie-mod-overlay.js';
import { mountKeyboard } from '../../packages/manifold/ui/keyboard.js';
import { mountPresetBar } from '../../packages/manifold/ui/workflow-widgets.js';
import { encodeMidiEvent } from '../../packages/manifold/midi-event.js';
import { PreparedGraphRuntime } from '../../packages/manifold/prepared-runtime.js';
import { withIframeAudioWorklet } from './support/iframe-worklet.js';

function fakeElement(initialClasses = []) {
  const classes = new Set(initialClasses);
  const children = [];
  const listeners = new Map();
  const focusCalls = [];
  const el = {
    nodeType: 1,
    tagName: 'DIV',
    dataset: {},
    style: {
      setProperty() {},
      removeProperty() {},
    },
    children,
    parentElement: null,
    offsetParent: {},
    classList: {
      add(...names) {
        for (const n of names) classes.add(n);
      },
      remove(...names) {
        for (const n of names) classes.delete(n);
      },
      toggle(name, force) {
        if (force === undefined) {
          if (classes.has(name)) classes.delete(name);
          else classes.add(name);
        } else if (force) {
          classes.add(name);
        } else {
          classes.delete(name);
        }
      },
      contains(name) {
        return classes.has(name);
      },
    },
    setAttribute() {},
    append(...nodes) {
      for (const n of nodes) {
        children.push(n);
        if (n && typeof n === 'object') n.parentElement = el;
      }
    },
    replaceChildren(...nodes) {
      children.length = 0;
      this.append(...nodes);
    },
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, new Set());
      listeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      listeners.get(type)?.delete(fn);
    },
    focus(opts) {
      focusCalls.push(opts);
    },
    setPointerCapture() {},
    remove() {},
    _classes: classes,
    _focusCalls: focusCalls,
  };
  return el;
}

test('PC-043: createModulationSession and attachPieModOverlay throw clear TypeErrors on miswiring', () => {
  const domEl = fakeElement(['panel']);

  assert.throws(
    () => createModulationSession({ sources: [], onCommit: () => {} }),
    (err) =>
      err instanceof TypeError && /getSources/.test(err.message) && /sources/.test(err.message),
  );

  assert.throws(
    () => createModulationSession(domEl),
    (err) => err instanceof TypeError && /DOM Element/.test(err.message),
  );

  const session = createModulationSession({
    getSources: () => [{ id: 'lfo1', label: 'LFO 1' }],
    getRoutes: () => [],
  });

  assert.throws(
    () => attachPieModOverlay(domEl, session),
    (err) => err instanceof TypeError && /argument 1/.test(err.message),
  );

  assert.throws(
    () => session.attachTarget(domEl, { id: 'cutoff' }),
    (err) => err instanceof TypeError && /targetId/.test(err.message),
  );

  assert.throws(
    () => session.attachTarget(domEl, ''),
    (err) => err instanceof TypeError && /targetId/.test(err.message),
  );

  assert.throws(
    () => session.attachSource(domEl, { id: 'lfo1' }),
    (err) => err instanceof TypeError && /sourceId/.test(err.message),
  );

  session.destroy();
});

test('PC-044: phaser choiceValues propagate to controls and reject invalid preset values early', () => {
  const fx = createEffect({ id: 'phaser-choice-check', name: 'Phaser Choice Check' });
  const p = fx.add('ph', phaser, { stages: 6 });
  fx.chain(fx.inputs.audio, p, fx.outputs.audio);
  fx.expose({ stages: p.parameters.stages });

  assert.deepEqual([...fx.controls.stages.choiceValues], [6, 12]);

  assert.throws(() => {
    const bad = createEffect({ id: 'phaser-bad-preset', name: 'Phaser Bad Preset' });
    const ph = bad.add('ph', phaser, { stages: 6 });
    bad.chain(bad.inputs.audio, ph, bad.outputs.audio);
    bad.expose({ stages: ph.parameters.stages });
    bad.preset('Bad', { stages: 8 });
  }, /must be one of \[6, 12\]/);

  const good = createEffect({ id: 'phaser-good-preset', name: 'Phaser Good Preset' });
  const phGood = good.add('ph', phaser, { stages: 6 });
  good.chain(good.inputs.audio, phGood, good.outputs.audio);
  good.expose({ stages: phGood.parameters.stages });
  good.preset('Deep', { stages: 12 });
  assert.equal(good.presets.length, 1);
  assert.equal(good.presets[0].values['/stages'], 12);
});

test('PC-045: mountKeyboard preserves container classes, focuses without scrolling, and supports compact/showToolbar:false', () => {
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  const parent = fakeElement(['rack-strip']);
  const kbEl = fakeElement(['custom-kbd', 'dock-bottom']);
  parent.append(kbEl);

  const winListeners = new Map();
  globalThis.window = {
    addEventListener(type, fn) {
      if (!winListeners.has(type)) winListeners.set(type, new Set());
      winListeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      winListeners.get(type)?.delete(fn);
    },
  };
  globalThis.document = {
    createElement(tag) {
      const node = fakeElement();
      node.tagName = tag.toUpperCase();
      return node;
    },
  };

  try {
    const handle = mountKeyboard(
      kbEl,
      { showToolbar: false, compact: true, noteCount: 12 },
      () => {},
    );
    assert.ok(kbEl._classes.has('custom-kbd'), 'must preserve caller class custom-kbd');
    assert.ok(kbEl._classes.has('dock-bottom'), 'must preserve caller class dock-bottom');
    assert.ok(kbEl._classes.has('manifold-keyboard'), 'must add manifold-keyboard');
    assert.ok(kbEl._classes.has('is-compact'), 'must add is-compact');
    assert.equal(parent.children.length, 1);

    const firstKey = kbEl.children[0];
    assert.ok(firstKey?.onpointerdown);
    firstKey.onpointerdown({ preventDefault() {}, pointerId: 1 });
    assert.deepEqual(kbEl._focusCalls, [{ preventScroll: true, focusVisible: false }]);
    handle.destroy();
  } finally {
    globalThis.document = prevDoc;
    globalThis.window = prevWin;
  }
});

test('PC-046: encodeMidiEvent throws RangeError on fractional/out-of-range velocity and PreparedGraphRuntime exposes CPU telemetry', () => {
  assert.throws(
    () => encodeMidiEvent(1, { type: 'noteOn', note: 60, velocity: 0.8 }),
    (err) => err instanceof RangeError && /velocity/.test(err.message),
  );
  assert.throws(
    () => encodeMidiEvent(1, { type: 'noteOn', note: 60, velocity: 200 }),
    (err) => err instanceof RangeError && /velocity/.test(err.message),
  );
  assert.equal(encodeMidiEvent(1, { type: 'noteOn', note: 60, velocity: 100 }).velocity, 100);

  const rt = new PreparedGraphRuntime({ sampleRate: 48000, audioWorklet: {} });
  Atomics.store(rt.control, 24, 640);
  Atomics.store(rt.control, 25, 1820);
  Atomics.store(rt.control, 26, 2);
  Atomics.store(rt.control, 27, 2667);

  const diag = rt.diagnostics;
  assert.equal(diag.lastBlockUs, 640);
  assert.equal(diag.peakBlockUs, 1820);
  assert.equal(diag.overrunCount, 2);
  assert.equal(diag.quantumUs, 2667);
  assert.ok(Math.abs(diag.cpuLoad - 640 / 2667) < 1e-6);

  const reset = rt.readCpuTelemetry({ resetPeak: true });
  assert.equal(reset.peakBlockUs, 1820);
  assert.equal(rt.readCpuTelemetry().peakBlockUs, 640);
});

test('PC-042: BrowserDeviceHost serializes unawaited clearModRoutes->setModRoute, coalesces rapid setControl, validates MIDI sync, and cleans up on pagehide/dispose', async () => {
  const synth = createInstrument({ id: 'pc042-synth', name: 'PC042 Synth' });
  const osc = synth.add('osc', oscillator, { waveform: 1, frequency: 220, level: 0.3 });
  const flt = synth.add('flt', svf, { cutoff: 1200, resonance: 0.7 });
  const mod = synth.add('lfo1', lfo, { rate: 2 });
  synth.chain(osc, flt, synth.outputs.audio);
  synth.expose({
    freq: osc.parameters.frequency,
    amp: osc.parameters.level,
    cutoff: flt.parameters.cutoff,
    q: flt.parameters.resonance,
    rate: mod.parameters.rate,
  });
  synth.modSource('lfo1', mod.outputs.out, { bipolar: true, label: 'LFO 1' });

  await withIframeAudioWorklet(async ({ ctx }) => {
    const host = new BrowserDeviceHost(ctx, { execution: 'worklet' });
    await host.prepare(synth);

    // 1. Seed a route, then call clearModRoutes() + setModRoute() WITHOUT awaiting in between.
    await host.setModRoute({ id: 'old', src: 'lfo1', dst: 'cutoff', amount: 0.2 });
    const pClear = host.clearModRoutes();
    const pAdd = host.setModRoute({ id: 'fresh', src: 'lfo1', dst: 'cutoff', amount: 0.5 });
    await Promise.all([pClear, pAdd]);
    assert.equal(host.modRoutes.length, 1);
    assert.equal(host.modRoutes[0].id, 'fresh');
    assert.equal(host.modRoutes[0].amount, 0.5);

    // 2. Rapid synchronous setControl loop coalesces into a single batch and lands final values.
    const updates = [
      host.setControl('freq', 330),
      host.setControl('amp', 0.45),
      host.setControl('cutoff', 2400),
      host.setControl('q', 0.85),
      host.setControl('rate', 5.5),
      host.setControl('cutoff', 3200),
    ];
    await Promise.all(updates);
    assert.equal(host.getControl('freq'), 330);
    assert.equal(host.getControl('amp'), 0.45);
    assert.equal(host.getControl('cutoff'), 3200);
    assert.equal(host.getControl('q'), 0.85);
    assert.equal(host.getControl('rate'), 5.5);

    // 3. Synchronous MIDI velocity RangeError BEFORE returning a Promise.
    assert.throws(
      () => host.sendMidi('midi', { type: 'noteOn', note: 60, velocity: 0.75 }),
      RangeError,
    );

    // 4. dispose() alias cleanly closes the host.
    assert.equal(host.ready, true);
    await host.dispose();
    assert.equal(host.ready, false);
  });
});

test('PC-047: mountPresetBar uses --mf-well-text / --mf-well-accent on --mf-surface-well trigger for light-theme dark wells', () => {
  const prevDoc = globalThis.document;
  const root = fakeElement();
  globalThis.document = {
    body: fakeElement(),
    createElement(tag) {
      const node = fakeElement();
      node.tagName = tag.toUpperCase();
      return node;
    },
    addEventListener() {},
    removeEventListener() {},
  };
  try {
    const handle = mountPresetBar(root, {
      presets: [{ name: 'Init', category: 'Lead' }],
      currentIndex: 0,
    });
    const findByClass = (node, cls) => {
      if (node.className === cls || node._classes?.has(cls)) return node;
      for (const ch of node.children ?? []) {
        const hit = findByClass(ch, cls);
        if (hit) return hit;
      }
      return null;
    };
    const trigger = findByClass(root, 'mf-preset-trigger');
    assert.ok(trigger, 'preset trigger button should mount');
    assert.equal(trigger.style.background, 'var(--mf-surface-well)');
    assert.match(trigger.style.color, /--mf-well-text/);
    handle.destroy();
  } finally {
    globalThis.document = prevDoc;
  }
});

test('PC-048: polyphonic modTelemetry targetEffective and sourceValue track active voice 2..N when voice 1 is idle', async () => {
  const synth = createInstrument({ id: 'pc048-poly-tel', name: 'PC048 Poly Tel' });
  const voices = synth.poly('voices', 3, (v) => {
    const osc = v.add('osc', oscillator, { waveform: 1, frequency: 220, level: 0.4 });
    const flt = v.add('flt', analogFilter, { cutoffHz: 800, resonance: 0.2, mix: 1 });
    const env = v.add('env', adsr, { attack: 0.002, decay: 0.2, sustain: 0.9, release: 0.02 });
    const vca = v.add('vca', modulatedGain, { base: 0, depth: 1 });
    v.connect(v.inputs.pitch, osc.inputs.frequency);
    v.connect(v.inputs.gate, env.inputs.gate);
    v.connect(env.outputs.level, vca.inputs.cv);
    v.chain(osc, flt, vca, v.outputs.audio);
    v.level(env.outputs.level);
    v.control('cutoff', flt.parameters.cutoffHz, {
      min: 80,
      max: 12000,
      default: 800,
      scale: 'log',
    });
    v.modSource('env', env.outputs.level, { bipolar: false, label: 'ENV' });
    v.modRoute('env', 'cutoff', { amount: 0.6, scale: 'log' });
  });
  synth.connect(synth.inputs.midi, voices.inputs.midi);
  synth.chain(voices, synth.outputs.audio);
  synth.control('cutoff', voices.controls.cutoff, { scale: 'log' });

  await withIframeAudioWorklet(async ({ ctx, renderBlocks }) => {
    const host = new BrowserDeviceHost(ctx, { execution: 'worklet' });
    try {
      await host.prepare(synth);
      await host.setModTelemetryActive(true);

      // Hold note 1 (voice 0) AND note 2 (voice 1), then release note 1 so ONLY voice 1 is active!
      await host.sendMidi('midi', { type: 'noteOn', note: 60, velocity: 100 });
      await host.sendMidi('midi', { type: 'noteOn', note: 67, velocity: 100 });
      renderBlocks(8);
      await host.sendMidi('midi', { type: 'noteOff', note: 60, velocity: 0 });
      renderBlocks(32); // let voice 0 finish its 20 ms release while voice 1 stays held at sustain 0.9

      const tel = await host.exportModTelemetry();
      assert.ok(tel, 'telemetry snapshot should be present');
      // Voice 0 is now idle, voice 1 is actively held!
      const v0Eff = tel.targetEffective('cutoff', 0);
      const v1Eff = tel.targetEffective('cutoff', 1);
      const autoEff = tel.targetEffective('cutoff');
      assert.ok(v0Eff && v1Eff && autoEff);
      assert.ok(
        v1Eff[0] > 1500,
        `expected held voice 1 cutoff to be modulated well above 800 Hz, got ${v1Eff[0]}`,
      );
      assert.ok(
        Math.abs(autoEff[0] - v1Eff[0]) < 1e-2,
        `expected auto targetEffective() to track active voice 1 (${v1Eff[0]}), got ${autoEff[0]} (v0=${v0Eff[0]})`,
      );
      const autoSrc = tel.sourceValue('voices/env');
      assert.ok(
        autoSrc > 0.5,
        `expected sourceValue('voices/env') to report active voice 1 envelope > 0.5, got ${autoSrc}`,
      );
    } finally {
      await host.close();
    }
  });
});
