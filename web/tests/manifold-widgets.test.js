import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile, mkdtemp, rm } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import {
  THEME_PRESETS,
  applyTheme,
  createTheme,
  observeResize,
  resolveTheme,
} from '../../packages/manifold/ui/theme.js';
import {
  MANIFOLD_PALETTE,
  mountButton,
  mountCompactSlider,
  mountDropdown,
  mountKnob,
  mountMeter,
  mountNumberBox,
  mountRadio,
  mountSegmented,
  mountSettingsPanel,
  mountTabs,
  mountToggle,
  mountXYPad,
} from '../../packages/manifold/ui/widgets.js';
import {
  mountAdsr,
  mountCurve,
  mountEq,
  mountLfo,
  mountPadGrid,
  mountStepGrid,
} from '../../packages/manifold/ui/dsp-widgets.js';
import { mountDonut, mountWaveform } from '../../packages/manifold/ui/looper-widgets.js';
import {
  mountDynamicsHistory,
  mountSpectrum,
  mountVectorscope,
} from '../../packages/manifold/ui/analysis-widgets.js';
import {
  dbToFaderNorm,
  faderNormToDb,
  mountFader,
  mountSpatialPanner,
} from '../../packages/manifold/ui/mixing-widgets.js';
import {
  mountGranularView,
  mountModMatrix,
  mountMseg,
  mountWavetableView,
} from '../../packages/manifold/ui/synth-widgets.js';
import {
  mountPatchbay,
  mountPianoRoll,
  mountPresetBar,
} from '../../packages/manifold/ui/workflow-widgets.js';
import {
  mountDrumRack,
  mountKeyzoneMap,
  mountSampleSlicer,
} from '../../packages/manifold/ui/sampler-widgets.js';
import {
  mountLoudnessMeter,
  mountOscilloscope,
  mountTransferPlot,
} from '../../packages/manifold/ui/scope-widgets.js';
import {
  computeEuclidean,
  mountChainRack,
  mountEuclidean,
  mountHarmonicEditor,
  mountHarmonicGrid,
} from '../../packages/manifold/ui/generative-widgets.js';
import { createBindings } from '../../packages/manifold/ui/bind.js';
import {
  canPlaceStrict,
  mountGridSurface,
  resolvePushLayout,
} from '../../packages/manifold/ui/grid.js';
import { mountRack } from '../../packages/manifold/ui/rack.js';
import {
  attachPieModOverlay,
  closeContextMenu,
  createModulationSession,
  mountPieDial,
} from '../../packages/manifold/ui/index.js';
import { createEffect, createRack, gain, wavefolder } from '../../packages/manifold/index.js';
import { renderDevice } from '../../packages/manifold/headless.js';

const execFileAsync = promisify(execFile);
const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');

function installMiniDom() {
  const makeClassList = (el) => {
    const set = new Set();
    const sync = () => {
      el._className = [...set].join(' ');
    };
    return {
      add(...names) {
        for (const n of names) if (n) set.add(n);
        sync();
      },
      remove(...names) {
        for (const n of names) set.delete(n);
        sync();
      },
      toggle(name, force) {
        const on = force === undefined ? !set.has(name) : Boolean(force);
        if (on) set.add(name);
        else set.delete(name);
        sync();
        return on;
      },
      contains: (name) => set.has(name),
      reset(str) {
        set.clear();
        for (const n of String(str ?? '')
          .split(/\s+/)
          .filter(Boolean))
          set.add(n);
        sync();
      },
    };
  };
  const createElement = (tag) => {
    const listeners = new Map();
    const attrs = new Map();
    const el = {
      tagName: tag.toUpperCase(),
      children: [],
      parentElement: null,
      dataset: {},
      textContent: '',
      hidden: false,
      disabled: false,
      tabIndex: 0,
      clientWidth: 200,
      clientHeight: 28,
      _className: '',
      style: {
        _props: new Map(),
        setProperty(k, v) {
          this._props.set(k, String(v));
        },
        getPropertyValue(k) {
          return this._props.get(k) ?? '';
        },
      },
      get className() {
        return this._className;
      },
      set className(v) {
        this.classList.reset(v);
      },
      setAttribute(k, v) {
        attrs.set(k, String(v));
      },
      getAttribute(k) {
        return attrs.get(k) ?? null;
      },
      hasAttribute(k) {
        return attrs.has(k);
      },
      removeAttribute(k) {
        attrs.delete(k);
      },
      addEventListener(type, fn) {
        if (!listeners.has(type)) listeners.set(type, []);
        listeners.get(type).push(fn);
      },
      removeEventListener(type, fn) {
        const list = listeners.get(type);
        if (!list) return;
        const idx = list.indexOf(fn);
        if (idx >= 0) list.splice(idx, 1);
      },
      dispatch(type, event = {}) {
        const ev = { preventDefault() {}, ...event, target: this };
        for (const fn of [...(listeners.get(type) ?? [])]) fn(ev);
      },
      click() {
        if (!this.disabled) this.dispatch('click');
      },
      focus() {},
      select() {},
      get childNodes() {
        return this.children;
      },
      insertBefore(node, ref) {
        if (!node) return node;
        const prev = this.children.indexOf(node);
        if (prev >= 0) this.children.splice(prev, 1);
        node.parentElement = this;
        const idx = ref ? this.children.indexOf(ref) : -1;
        if (idx >= 0) this.children.splice(idx, 0, node);
        else this.children.push(node);
        return node;
      },
      contains(target) {
        return target === this || this.children.some((c) => c.contains?.(target));
      },
      querySelectorAll() {
        return [];
      },
      getBoundingClientRect: () => ({ left: 0, top: 0, bottom: 28, width: 200, height: 28 }),
      getContext: () => ({
        save() {},
        restore() {},
        setTransform() {},
        scale() {},
        clearRect() {},
        fillRect() {},
        strokeRect() {},
        fillText() {},
        beginPath() {},
        rect() {},
        roundRect() {},
        arc() {},
        moveTo() {},
        lineTo() {},
        bezierCurveTo() {},
        translate() {},
        rotate() {},
        closePath() {},
        setLineDash() {},
        createLinearGradient: () => ({ addColorStop() {} }),
        createRadialGradient: () => ({ addColorStop() {} }),
        fill() {},
        stroke() {},
        clip() {},
        measureText: (t) => ({ width: String(t).length * 7 }),
      }),
      append(...nodes) {
        for (const n of nodes) {
          if (!n) continue;
          n.parentElement = this;
          this.children.push(n);
        }
      },
      replaceChildren(...nodes) {
        for (const c of this.children) c.parentElement = null;
        this.children = [];
        this.append(...nodes);
      },
      remove() {
        if (!this.parentElement) return;
        const idx = this.parentElement.children.indexOf(this);
        if (idx >= 0) this.parentElement.children.splice(idx, 1);
        this.parentElement = null;
      },
    };
    el.classList = makeClassList(el);
    return el;
  };
  const docEl = createElement('html');
  const body = createElement('body');
  docEl.append(body);
  const prev = {
    document: globalThis.document,
    window: globalThis.window,
    devicePixelRatio: globalThis.devicePixelRatio,
  };
  const docListeners = new Map();
  globalThis.document = {
    documentElement: docEl,
    body,
    createElement,
    addEventListener(type, fn) {
      if (!docListeners.has(type)) docListeners.set(type, []);
      docListeners.get(type).push(fn);
    },
    removeEventListener(type, fn) {
      const list = docListeners.get(type);
      if (!list) return;
      const idx = list.indexOf(fn);
      if (idx >= 0) list.splice(idx, 1);
    },
    dispatch(type, event = {}) {
      for (const fn of [...(docListeners.get(type) ?? [])]) fn(event);
    },
  };
  globalThis.window = { devicePixelRatio: 1, addEventListener() {}, removeEventListener() {} };
  globalThis.devicePixelRatio = 1;
  return {
    createElement,
    restore: () => Object.assign(globalThis, prev),
  };
}

test('Manifold ported widgets: dropdown, toggle, segmented, numberbox, button, knob, xypad, meter, settings panel', async () => {
  const dom = installMiniDom();
  try {
    // Dropdown (ported from dropdown.lua)
    const dropSlot = dom.createElement('div');
    const dropEvents = [];
    const drop = mountDropdown(dropSlot, {
      label: 'Scale',
      options: ['Major', 'Minor', 'Dorian'],
      value: 0,
      onChange: (v) => dropEvents.push(v),
    });
    assert.equal(drop.getValue(), 0);
    dropSlot.dispatch('keydown', { key: 'ArrowDown' });
    assert.equal(drop.getValue(), 1);
    assert.deepEqual(dropEvents, [1]);
    drop.destroy();

    // Toggle (ported from toggle.lua)
    const togSlot = dom.createElement('div');
    const togEvents = [];
    const tog = mountToggle(togSlot, {
      label: 'Send MIDI clock',
      value: false,
      onChange: (v) => togEvents.push(v),
    });
    togSlot.click();
    assert.equal(tog.getValue(), true);
    assert.deepEqual(togEvents, [true]);
    tog.destroy();

    // Segmented (ported from segmented.lua)
    const segSlot = dom.createElement('div');
    const segEvents = [];
    const seg = mountSegmented(segSlot, {
      label: 'Sync',
      options: [
        { label: 'Standalone', value: 'standalone' },
        { label: 'MIDI', value: 'midi' },
        { label: 'Link', value: 'link', disabled: true },
      ],
      value: 'standalone',
      onChange: (v) => segEvents.push(v),
    });
    seg.element.dispatch('keydown', { key: 'ArrowRight' });
    assert.equal(seg.getValue(), 'midi');
    assert.deepEqual(segEvents, ['midi']);
    // Disabled 'link' is skipped, wraps back to standalone
    seg.element.dispatch('keydown', { key: 'ArrowRight' });
    assert.equal(seg.getValue(), 'standalone');
    seg.destroy();

    // NumberBox (ported from numberbox.lua with flanking −/+)
    const numSlot = dom.createElement('div');
    const numEvents = [];
    const num = mountNumberBox(numSlot, {
      label: 'Tempo',
      value: 120,
      min: 30,
      max: 240,
      step: 1,
      unit: 'BPM',
      onChange: (v) => numEvents.push(v),
    });
    numSlot.dispatch('pointerdown', { clientX: 195, clientY: 14 }); // hits '+' button
    assert.equal(num.getValue(), 121);
    numSlot.dispatch('pointerdown', { clientX: 5, clientY: 14 }); // hits '−' button
    assert.equal(num.getValue(), 120);
    numSlot.dispatch('keydown', { key: 'ArrowUp', shiftKey: true });
    assert.equal(num.getValue(), 130);
    assert.deepEqual(numEvents, [121, 120, 130]);
    num.destroy();

    // Button (ported from button.lua)
    const btnSlot = dom.createElement('div');
    let clicks = 0;
    const btn = mountButton(btnSlot, {
      label: 'Re-sync',
      variant: 'primary',
      onClick: () => clicks++,
    });
    btnSlot.click();
    assert.equal(clicks, 1);
    btn.destroy();

    // Knob (ported from knob.lua)
    const knobSlot = dom.createElement('div');
    const knob = mountKnob(knobSlot, { label: 'Drive', min: 0, max: 10, value: 5 });
    knob.setValue(7.5, false);
    assert.equal(knob.getValue(), 7.5);
    knob.destroy();

    // XYPad (ported from xypad.lua)
    const xySlot = dom.createElement('div');
    const xyEvents = [];
    const xy = mountXYPad(xySlot, { x: 0.5, y: 0.5, onChange: (x, y) => xyEvents.push([x, y]) });
    xy.setValues(0.25, 0.75, true);
    assert.deepEqual(xy.getValues(), { x: 0.25, y: 0.75 });
    assert.deepEqual(xyEvents, [[0.25, 0.75]]);
    xy.destroy();

    // Meter (ported from meter.lua)
    const meterSlot = dom.createElement('div');
    const meter = mountMeter(meterSlot, { value: 0.4 });
    meter.setValue(0.8);
    assert.equal(meter.getValue(), 0.8);
    meter.destroy();

    // SettingsPanel composing real Manifold widgets
    const panelSlot = dom.createElement('div');
    const panel = mountSettingsPanel(panelSlot, {
      title: 'Sync',
      accent: MANIFOLD_PALETTE.cyan.colour,
      columns: 2,
      items: [
        {
          key: 'clock',
          type: 'segmented',
          options: ['Standalone', 'MIDI', 'Link'],
          value: 0,
          span: 'full',
        },
        { key: 'bpm', type: 'number', label: 'Tempo', value: 120, min: 30, max: 300, unit: 'BPM' },
        { key: 'send', type: 'toggle', label: 'Send MIDI clock', value: false },
        {
          key: 'bright',
          type: 'slider',
          label: 'Brightness',
          min: 0,
          max: 100,
          value: 85,
          palette: 'amber',
          span: 'full',
        },
      ],
    });
    panel.controls.send.element.click();
    assert.equal(panel.get('send'), true);
    panel.set('bpm', 128);
    assert.equal(panel.get('bpm'), 128);
    panel.destroy();

    // Radio + Donut + Tabs + ThemeTokens + DSP visualizers + Musical Surfaces
    const radioSlot = dom.createElement('div');
    const radioEvents = [];
    const radio = mountRadio(radioSlot, {
      options: ['Poly', 'Mono', 'Unison'],
      value: 0,
      onChange: (v) => radioEvents.push(v),
    });
    radioSlot.dispatch('keydown', { key: 'ArrowRight' });
    assert.equal(radio.getValue(), 1);
    assert.deepEqual(radioEvents, [1]);
    radio.destroy();

    const donutSlot = dom.createElement('div');
    const donut = mountDonut(donutSlot, { playhead: 0.25, state: 'recording' });
    donut.setPlayhead(0.75);
    assert.equal(donut.getPlayhead(), 0.75);
    assert.equal(donut.getState(), 'recording');
    donut.setState('overdubbing');
    assert.equal(donut.getState(), 'overdubbing');
    donut.setPeaks([0.2, 0.8, 0.5, 0.9]);
    donut.destroy();

    // Looper widgets must not be exported from core ui/index.js or ui/widgets.js,
    // and widget: 'donut' must be rejected on core parameter controls.
    const coreUiIndex = await import('../../packages/manifold/ui/index.js');
    const coreWidgets = await import('../../packages/manifold/ui/widgets.js');
    assert.equal('mountDonut' in coreUiIndex, false, 'mountDonut must not be in core ui/index.js');
    assert.equal(
      'mountDonut' in coreWidgets,
      false,
      'mountDonut must not be in core ui/widgets.js',
    );
    assert.equal(
      'mountWaveform' in coreUiIndex,
      false,
      'mountWaveform must live in ui/looper-widgets.js, not core ui/index.js',
    );
    const { createEffect: createEffectForDonut, gain: gainForDonut } = await import(
      '../../packages/manifold/index.js'
    );
    const donutCheckFx = createEffectForDonut({ id: 'bad-donut', name: 'Bad Donut' });
    const donutCheckGain = donutCheckFx.add('g', gainForDonut);
    assert.throws(
      () =>
        donutCheckFx.control('level', donutCheckGain.parameters.level, {
          label: 'Level',
          widget: 'donut',
        }),
      /looper/i,
    );

    // Keyboard-only focus rings: pointerdown / touchstart keep modality='pointer' and pass focusVisible: false;
    // only keyboard navigation (Tab/Arrows) enables modality='keyboard'.
    const { installFocusModalityTracker, getFocusModality } = await import(
      '../../packages/manifold/ui/a11y.js'
    );
    const docListeners = new Map();
    const fakeDocRoot = dom.createElement('html');
    const fakeDoc = {
      documentElement: fakeDocRoot,
      addEventListener(type, fn) {
        if (!docListeners.has(type)) docListeners.set(type, []);
        docListeners.get(type).push(fn);
      },
      removeEventListener(type, fn) {
        const arr = docListeners.get(type) ?? [];
        const idx = arr.indexOf(fn);
        if (idx >= 0) arr.splice(idx, 1);
      },
      dispatch(type, ev) {
        for (const fn of docListeners.get(type) ?? []) fn(ev);
      },
    };
    const stopModality = installFocusModalityTracker(fakeDoc);
    assert.equal(
      getFocusModality(fakeDoc),
      'pointer',
      'starts in pointer modality (never mouse ring)',
    );
    fakeDoc.dispatch('keydown', { key: 'Tab' });
    assert.equal(getFocusModality(fakeDoc), 'keyboard', 'Tab enables keyboard focus rings');
    fakeDoc.dispatch('pointerdown', { pointerType: 'mouse', button: 0 });
    assert.equal(
      getFocusModality(fakeDoc),
      'pointer',
      'mouse pointerdown clears keyboard focus ring',
    );
    fakeDoc.dispatch('keydown', { key: 'ArrowRight' });
    assert.equal(getFocusModality(fakeDoc), 'keyboard', 'Arrow key enables keyboard focus rings');
    fakeDoc.dispatch('touchstart', {});
    assert.equal(getFocusModality(fakeDoc), 'pointer', 'touchstart clears keyboard focus ring');
    stopModality();

    const knobModSlot = dom.createElement('div');
    knobModSlot.ownerDocument = fakeDoc;
    const focusCalls = [];
    knobModSlot.focus = (opts) => focusCalls.push(opts);
    const knobMod = mountKnob(knobModSlot, { label: 'Detune', value: 0.5 });
    fakeDoc.dispatch('keydown', { key: 'Tab' });
    assert.equal(getFocusModality(fakeDoc), 'keyboard');
    knobModSlot.dispatch('pointerdown', {
      pointerId: 1,
      pointerType: 'mouse',
      button: 0,
      clientY: 50,
    });
    assert.equal(getFocusModality(fakeDoc), 'pointer', 'knob pointerdown forces pointer modality');
    assert.equal(
      focusCalls.at(-1)?.focusVisible,
      false,
      'knob pointerdown passes focusVisible: false',
    );
    knobMod.destroy();

    const cssText = await readFile(
      new URL('../../packages/manifold/ui/manifold-ui.css', import.meta.url),
      'utf8',
    );
    assert.match(
      cssText,
      /:root\[data-mf-focus-modality='keyboard'\] \.mf-widget:focus-visible/,
      'manifold-ui.css must gate widget focus rings strictly on keyboard modality',
    );

    // Narrow mountLoudnessMeter (< 320px): compact header & 4-bar layout without clipping
    const { mountLoudnessMeter } = await import('../../packages/manifold/ui/scope-widgets.js');
    const narrowLoud = dom.createElement('div');
    narrowLoud.clientWidth = 220;
    narrowLoud.clientHeight = 140;
    const loudDraws = [];
    const docRef = globalThis.document;
    const origCreate = docRef.createElement.bind(docRef);
    let overrideRect = { width: 220, height: 140 };
    docRef.createElement = (tag) => {
      const el = origCreate(tag);
      if (tag === 'canvas') {
        el.getBoundingClientRect = () => overrideRect;
        const origGetCtx = el.getContext.bind(el);
        el.getContext = (kind) => {
          const ctx = origGetCtx(kind);
          const origFillText = ctx.fillText.bind(ctx);
          ctx.fillText = (text, x, y) => {
            loudDraws.push({ text: String(text), x, y, fill: ctx.fillStyle });
            return origFillText(text, x, y);
          };
          return ctx;
        };
      }
      return el;
    };
    try {
      const lm = mountLoudnessMeter(narrowLoud, { width: 220, height: 140 });
      assert.ok(
        loudDraws.some((d) => d.text === 'LOUDNESS'),
        'narrow loudness meter uses compact LOUDNESS title',
      );
      assert.equal(
        loudDraws.some((d) => d.text.includes('ITU-R')),
        false,
        'narrow loudness meter omits long ITU-R title that collides at 220px',
      );
      assert.ok(
        loudDraws.every((d) => d.x >= 0 && d.x <= 220),
        'narrow loudness meter keeps every text coordinate inside 220px canvas',
      );
      lm.destroy();

      // Cyberpunk compact slider: bright neon green fill must paint dark readable ink over filled region
      overrideRect = { width: 200, height: 26 };
      const cyberHost = dom.createElement('div');
      cyberHost.clientWidth = 200;
      cyberHost.clientHeight = 26;
      applyTheme(cyberHost, 'cyberpunk');
      loudDraws.length = 0;
      const cyberSlider = mountCompactSlider(cyberHost, {
        label: 'DRIVE',
        min: 0,
        max: 1,
        value: 0.85,
        palette: 'green',
      });
      cyberSlider.paint();
      assert.ok(
        loudDraws.some((d) => d.text === 'DRIVE' && d.fill === '#0b0e14'),
        'compact slider must use dark high-contrast ink over bright cyberpunk neon fill',
      );
      cyberSlider.destroy();
    } finally {
      docRef.createElement = origCreate;
    }

    const tabSlot = dom.createElement('div');
    const tabEvents = [];
    const tabs = mountTabs(tabSlot, {
      tabs: [
        { key: 'routing', label: 'Voice & Routing' },
        { key: 'midi', label: 'MIDI & Clock' },
      ],
      active: 'routing',
      onChange: (k) => tabEvents.push(k),
    });
    assert.equal(tabs.getActive(), 'routing');
    tabs.setActive('midi', true);
    assert.equal(tabs.getActive(), 'midi');
    assert.deepEqual(tabEvents, ['midi']);
    assert.ok(tabs.getPanel('routing'));
    tabs.destroy();

    // Theme switching across all 5 built-in presets + custom renderer skin hook
    let customKnobCalls = 0;
    const root = dom.createElement('div');
    const themedKnobSlot = dom.createElement('div');
    root.append(themedKnobSlot);
    const themedKnob = mountKnob(themedKnobSlot, { label: 'Mix', value: 0.5 });
    for (const id of Object.keys(THEME_PRESETS)) {
      applyTheme(root, id);
      assert.equal(resolveTheme(themedKnobSlot).id, id);
    }
    const customSkin = createTheme('eurorack', {
      id: 'custom-skin',
      renderers: {
        knob() {
          customKnobCalls++;
        },
      },
    });
    applyTheme(root, customSkin);
    assert.ok(customKnobCalls >= 1, 'Custom theme.renderers.knob hook should run on theme apply');
    themedKnob.destroy();

    // DSP visualizers & musical surfaces
    const adsr = mountAdsr(dom.createElement('div'), { attack: 0.05, sustain: 0.7 });
    adsr.setValues({ attack: 0.12 });
    assert.equal(adsr.getValues().attack, 0.12);
    adsr.destroy();

    const eq = mountEq(dom.createElement('div'));
    eq.setBand(0, { gain: 6 });
    assert.equal(eq.getBands()[0].gain, 6);
    eq.destroy();

    const lfo = mountLfo(dom.createElement('div'), { shape: 0, rate: 2 });
    lfo.setState({ shape: 2, phase: 0.5 });
    lfo.destroy();

    const wave = mountWaveform(dom.createElement('div'));
    wave.setPlayhead(0.6);
    wave.destroy();

    const curve = mountCurve(dom.createElement('div'), { drive: 0.5 });
    curve.setDrive(0.8);
    curve.destroy();

    const pads = mountPadGrid(dom.createElement('div'), { rows: 4, cols: 4 });
    pads.setPad(0, 0, { palette: 'blue', label: 'C' });
    pads.destroy();

    const seq = mountStepGrid(dom.createElement('div'), { steps: 8 });
    seq.setStep(0, 2, true);
    assert.equal(seq.getGrid()[0][2], true);
    seq.setPlayhead(2);
    seq.clear();
    assert.equal(seq.getGrid()[0][2], false);
    seq.destroy();

    // Pass 1: Real-time metering & spectral analysis widgets
    const specWidget = mountSpectrum(dom.createElement('div'), { mode: 'fft', bins: 64 });
    specWidget.pushBins(new Float32Array(64).fill(-24));
    specWidget.setMode('split');
    assert.equal(specWidget.getMode(), 'split');
    specWidget.setMode('waterfall');
    assert.equal(specWidget.getMode(), 'waterfall');
    specWidget.resetPeaks();
    specWidget.destroy();

    const vec = mountVectorscope(dom.createElement('div'));
    // Perfectly correlated mono signal -> correlation moves toward +1
    const mono = Float32Array.from({ length: 128 }, (_, i) => Math.sin(i * 0.2));
    for (let k = 0; k < 12; k++) vec.pushStereo(mono, mono);
    assert.ok(
      vec.getCorrelation() > 0.95,
      `expected mono correlation > 0.95, got ${vec.getCorrelation()}`,
    );
    // Anti-phase stereo signal -> correlation drops negative
    const inv = mono.map((v) => -v);
    for (let k = 0; k < 18; k++) vec.pushStereo(mono, inv);
    assert.ok(
      vec.getCorrelation() < -0.5,
      `expected anti-phase correlation < -0.5, got ${vec.getCorrelation()}`,
    );
    vec.destroy();

    const dyn = mountDynamicsHistory(dom.createElement('div'), { thresholdDb: -12 });
    dyn.pushFrame({
      inputDb: -6,
      outputDb: -10,
      grDb: -4,
      lufsM: -10.5,
      lufsS: -11.2,
      truePeakDb: -0.5,
    });
    dyn.setThreshold(-16);
    dyn.resetPeaks();
    dyn.destroy();

    // Pass 2: Vertical console fader & 2D spatial panner
    assert.ok(Math.abs(faderNormToDb(dbToFaderNorm(-12)) - -12) < 1e-4);
    assert.ok(Math.abs(faderNormToDb(dbToFaderNorm(0)) - 0) < 1e-4);
    assert.ok(Math.abs(faderNormToDb(dbToFaderNorm(-18, -60, 0), -60, 0) - -18) < 1e-4);
    assert.ok(Math.abs(dbToFaderNorm(0.5, 0, 1) - 0.5) < 1e-6);
    assert.ok(Math.abs(faderNormToDb(0.25, 0, 1) - 0.25) < 1e-6);
    const faderEvents = [];
    const faderSlot = dom.createElement('div');
    const fader = mountFader(faderSlot, {
      label: 'BUS',
      value: 0,
      onChange: (db) => faderEvents.push(db),
    });
    faderSlot.dispatch('keydown', { key: 'ArrowDown' });
    assert.equal(fader.getValue(), -1);
    assert.deepEqual(faderEvents, [-1]);
    fader.setLevel(0.7, 0.65);
    fader.destroy();

    // Non-negative / non-dB fader uses full linear travel (even if minDb/maxDb passed)
    const linSlot = dom.createElement('div');
    linSlot.getBoundingClientRect = () => ({ left: 0, top: 0, width: 64, height: 264 });
    const linEvents = [];
    const linFader = mountFader(linSlot, {
      label: 'MIX',
      minDb: 0,
      maxDb: 1,
      value: 0,
      onChange: (v) => linEvents.push(v),
    });
    // travel = height - 64 = 200px; dragging up 100px = +0.50 linear throw
    linSlot.dispatch('pointerdown', { pointerId: 1, button: 0, clientY: 180 });
    linSlot.dispatch('pointermove', { pointerId: 1, clientY: 80 });
    linSlot.dispatch('pointerup', { pointerId: 1 });
    assert.ok(
      Math.abs(linFader.getValue() - 0.5) < 1e-3,
      `expected 0.5, got ${linFader.getValue()}`,
    );
    assert.ok(linEvents.length >= 1 && Math.abs(linEvents.at(-1) - 0.5) < 1e-3);
    linFader.destroy();

    // Log-scaled frequency fader moves geometrically across full throw
    const logSlot = dom.createElement('div');
    logSlot.getBoundingClientRect = () => ({ left: 0, top: 0, width: 64, height: 264 });
    const logFader = mountFader(logSlot, {
      label: 'FREQ',
      min: 20,
      max: 20000,
      scale: 'log',
      value: 20,
    });
    logSlot.dispatch('pointerdown', { pointerId: 2, button: 0, clientY: 180 });
    logSlot.dispatch('pointermove', { pointerId: 2, clientY: 80 });
    logSlot.dispatch('pointerup', { pointerId: 2 });
    const expectedGeoMid = Math.sqrt(20 * 20000);
    assert.ok(
      Math.abs(logFader.getValue() - expectedGeoMid) < 2,
      `expected ~${expectedGeoMid}, got ${logFader.getValue()}`,
    );
    logFader.destroy();

    const sp = mountSpatialPanner(dom.createElement('div'), { roomName: 'Chamber' });
    sp.setSource(0, { x: 0.5, y: 0.25, spread: 0.6 });
    assert.equal(sp.getSources()[0].x, 0.5);
    sp.setRoom({ name: 'Hall', size: 0.9, damping: 0.2 });
    sp.destroy();

    // Pass 3: Mod matrix, modulation range rings, MSEG, 3D wavetable, granular cloud
    const modKnob = mountKnob(dom.createElement('div'), {
      label: 'Cutoff',
      value: 0.5,
      modDepth: 0.3,
    });
    modKnob.setModulation(-0.25);
    modKnob.destroy();

    const matrix = mountModMatrix(dom.createElement('div'));
    assert.ok(matrix.getRows().length >= 4);
    matrix.setRows([{ source: 'LFO 1', target: 'Cutoff', amount: 0.6, enabled: true }]);
    assert.equal(matrix.getRows().length, 1);
    matrix.destroy();

    const mseg = mountMseg(dom.createElement('div'));
    assert.ok(mseg.getPoints().length >= 4);
    mseg.setSnap(true);
    mseg.setGrid(16);
    mseg.destroy();

    const wt = mountWavetableView(dom.createElement('div'), { morph: 0.3 });
    wt.setMorph(0.75);
    assert.equal(wt.getMorph(), 0.75);
    wt.destroy();

    const gran = mountGranularView(dom.createElement('div'));
    gran.setState({ position: 0.6, spray: 0.25 });
    assert.equal(gran.getState().position, 0.6);
    gran.destroy();

    // Pass 4: Piano roll, modular patchbay, preset bar
    const pr = mountPianoRoll(dom.createElement('div'));
    assert.ok(pr.getNotes().length >= 8);
    pr.setNotes([{ id: 'a', note: 60, start: 0, duration: 1, velocity: 0.9 }]);
    assert.equal(pr.getNotes().length, 1);
    pr.setPlayhead(0.5);
    pr.setSnap(2);
    pr.destroy();

    const pb = mountPatchbay(dom.createElement('div'));
    assert.ok(pb.getConnections().length >= 3);
    pb.setConnections([{ from: 'vco-out', to: 'vcf-in', colour: 'cyan' }]);
    assert.equal(pb.getConnections().length, 1);
    pb.setSignalLevels({ 'vco-out': 0.8 });
    pb.destroy();

    const presetEvents = [];
    const barSlot = dom.createElement('div');
    const bar = mountPresetBar(barSlot, {
      onSelect: (p) => presetEvents.push(p.id),
      onSlotChange: (s) => presetEvents.push(`slot:${s}`),
    });
    bar.setDirty(true);
    bar.setSlot('B');
    bar.setHistoryState({ canUndo: true, canRedo: true });
    bar.destroy();

    // Pass 5: Sampling, slicing & drum crate
    const slicer = mountSampleSlicer(dom.createElement('div'));
    assert.ok(slicer.getMarkers().length >= 4);
    slicer.setMarkers([0, 0.25, 0.5, 0.75]);
    assert.equal(slicer.getMarkers().length, 4);
    slicer.destroy();

    const kz = mountKeyzoneMap(dom.createElement('div'));
    assert.ok(kz.getZones().length >= 4);
    kz.setActiveHit({ note: 60, velocity: 96 });
    kz.destroy();

    const drums = mountDrumRack(dom.createElement('div'));
    assert.equal(drums.getPads().length, 16);
    drums.triggerPad(0, 0.9);
    drums.destroy();

    // Pass 6: Triggered oscilloscope, LUFS loudness meter, Bode/RT60 transfer plot
    const scope = mountOscilloscope(dom.createElement('div'));
    scope.setTrigger(0.1);
    scope.setZoom(3);
    scope.pushSamples(Float32Array.from({ length: 128 }, (_, i) => Math.sin(i * 0.2)));
    scope.destroy();

    const lufs = mountLoudnessMeter(dom.createElement('div'));
    lufs.pushMetrics({ momentary: -11.5, shortTerm: -13.2, integrated: -14.0, truePeak: -0.9 });
    lufs.setTarget(-16);
    lufs.destroy();

    const xfer = mountTransferPlot(dom.createElement('div'));
    xfer.setBode({ cutoffHz: 2200, resonance: 0.7 });
    xfer.setMode('rt60');
    xfer.setRt60({ low: 5.0, mid: 3.2, high: 1.1 });
    xfer.destroy();

    // Pass 7: Additive harmonic drawbars, Euclidean rings, isomorphic lattice, chain rack
    const harm = mountHarmonicEditor(dom.createElement('div'), { count: 16 });
    harm.applyPreset('odd');
    assert.equal(harm.getPartials().length, 16);
    assert.equal(harm.getPartials()[1], 0);
    harm.destroy();

    const eucPat = computeEuclidean(16, 5, 0);
    assert.equal(eucPat.filter(Boolean).length, 5);
    const euc = mountEuclidean(dom.createElement('div'));
    euc.setPlayhead(0.5);
    assert.equal(euc.getRings().length, 4);
    euc.destroy();

    const lat = mountHarmonicGrid(dom.createElement('div'));
    lat.setScale(0, 'major');
    lat.destroy();

    const rack = mountChainRack(dom.createElement('div'));
    assert.ok(rack.getModules().length >= 5);
    rack.setLevels({ osc: 0.9 });
    rack.setInspectedTap(1);
    rack.destroy();

    // createBindings(player) two-way control sync, A/B, Undo/Redo, and live tap polling
    const mockState = {
      cutoff: 1200,
      drive: 0.4,
      attack: 0.05,
      decay: 0.2,
      sustain: 0.7,
      release: 0.4,
    };
    const mockListeners = new Set();
    const mockPlayer = {
      controls: {
        cutoff: { label: 'Cutoff', min: 20, max: 20000, default: 1200, unit: 'Hz', scale: 'log' },
        drive: { label: 'Drive', min: 0, max: 1, default: 0.4 },
        attack: { label: 'Attack', min: 0.001, max: 2, default: 0.05, unit: 's' },
        decay: { label: 'Decay', min: 0.001, max: 2, default: 0.2, unit: 's' },
        sustain: { label: 'Sustain', min: 0, max: 1, default: 0.7 },
        release: { label: 'Release', min: 0.001, max: 5, default: 0.4, unit: 's' },
      },
      get values() {
        return { ...mockState };
      },
      presets: [{ name: 'Warm Lead' }, { name: 'Dark Pad' }],
      async setControl(name, val) {
        mockState[name] = val;
        for (const fn of mockListeners) fn({ name, value: val });
        return val;
      },
      async setControls(map) {
        Object.assign(mockState, map);
        for (const [name, value] of Object.entries(map)) {
          for (const fn of mockListeners) fn({ name, value });
        }
      },
      onControl(fn) {
        mockListeners.add(fn);
        return () => mockListeners.delete(fn);
      },
      async readTap() {
        const buf = Float32Array.from({ length: 128 }, (_, i) => Math.sin(i * 0.2));
        return {
          sampleRate: 48000,
          left: buf,
          right: buf,
          rmsL: 0.5,
          rmsR: 0.5,
          peakL: 0.8,
          peakR: 0.8,
          correlation: 1,
        };
      },
    };
    const ui = createBindings(mockPlayer);
    const boundKnob = mountKnob(
      dom.createElement('div'),
      ui.control('cutoff', { palette: 'blue' }),
    );
    assert.equal(boundKnob.getValue(), 1200);
    // Remote change updates widget cleanly
    await mockPlayer.setControl('cutoff', 3600);
    assert.equal(boundKnob.getValue(), 3600);
    // Widget change updates player cleanly
    boundKnob.setValue(800, true);
    assert.equal(mockState.cutoff, 800);
    const boundScope = mountOscilloscope(dom.createElement('div'), ui.tap('tap_filter'));
    await ui.pollTapsNow();
    boundScope.setTapTarget('tap_fold');
    const boundPreset = mountPresetBar(dom.createElement('div'), ui.presetBar());
    boundPreset.destroy();
    ui.destroy({ destroyWidgets: true });

    // Euro Grid packing math (push vs strict) + mountGridSurface
    const pushed = resolvePushLayout(
      [
        { id: 'a', col: 0, row: 0, colSpan: 4, rowSpan: 2 },
        { id: 'b', col: 2, row: 0, colSpan: 4, rowSpan: 2 },
      ],
      'a',
      12,
    );
    assert.equal(pushed.find((x) => x.id === 'b').row, 2);
    assert.equal(
      canPlaceStrict(
        [{ id: 'a', col: 0, row: 0, colSpan: 4, rowSpan: 2 }],
        { id: 'b', col: 2, row: 0, colSpan: 4, rowSpan: 2 },
        12,
      ),
      false,
    );
    assert.equal(
      canPlaceStrict(
        [{ id: 'a', col: 0, row: 0, colSpan: 4, rowSpan: 2 }],
        { id: 'b', col: 4, row: 0, colSpan: 4, rowSpan: 2 },
        12,
      ),
      true,
    );
    const gridHandle = mountGridSurface(dom.createElement('div'), {
      cols: 12,
      packing: 'strict',
      items: [
        { id: 't1', title: 'OSC', col: 0, row: 0, colSpan: 4, rowSpan: 2 },
        { id: 't2', title: 'FLT', col: 4, row: 0, colSpan: 4, rowSpan: 2 },
      ],
    });
    assert.equal(gridHandle.getPacking(), 'strict');
    gridHandle.setPacking('push');
    assert.equal(gridHandle.getLayout().length, 2);
    gridHandle.destroy();

    // Composable createRack -> toDevice() -> real manifold.wasm render + mountRack (strip & grid)
    const modA = createEffect({ id: 'mod-a', name: 'Gain Stage' });
    const gNode = modA.add('g', gain, { level: 0.6 });
    modA.control('level', gNode.parameters.level, { label: 'Level' });
    modA.chain(modA.inputs.audio, gNode, modA.outputs.audio);

    const modB = createEffect({ id: 'mod-b', name: 'Wavefold' });
    const fNode = modB.add('wf', wavefolder, { folds: 2.8, mix: 1 });
    modB.control('folds', fNode.parameters.folds, { label: 'Folds' });
    modB.chain(modB.inputs.audio, fNode, modB.outputs.audio);

    let compRack = createRack({
      id: 'test-rack',
      name: 'Test Rack',
      kind: 'effect',
      probed: true,
      modules: [
        { id: 'stageA', name: 'Gain Stage', kind: 'AMP', palette: 'cyan', device: modA },
        { id: 'stageB', name: 'Wavefold', kind: 'SHAPER', palette: 'amber', device: modB },
      ],
    });
    compRack = compRack.move('stageB', 0);
    assert.equal(compRack.modules[0].key, 'stageB');
    const compiledDev = compRack.toDevice();
    const sine = Float32Array.from({ length: 2400 }, (_, i) => Math.sin(i * 0.08) * 0.5);
    const rendered = await renderDevice(compiledDev, {
      seconds: 0.05,
      sampleRate: 48000,
      input: [sine, sine],
    });
    assert.equal(rendered.stats.silent, false);
    assert.equal(rendered.stats.nanCount, 0);

    const rackHost = mountRack(dom.createElement('div'), {
      rack: compRack,
      view: 'strip',
      packing: 'push',
    });
    rackHost.setView('grid');
    rackHost.setPacking('strict');
    rackHost.destroy();
  } finally {
    dom.restore();
  }
});

test('@shamanicarts/manifold/ui and /ui/widgets never pull in bare acorn imports', async () => {
  const seen = new Set();
  const external = new Set();
  const manifoldRoot = join(REPO_ROOT, 'packages/manifold');
  const uiRoot = join(REPO_ROOT, 'packages/manifold/ui');
  const pkgMap = {
    '@shamanicarts/manifold': join(manifoldRoot, 'index.js'),
    '@shamanicarts/manifold/graph': join(manifoldRoot, 'graph.js'),
    '@shamanicarts/manifold/browser': join(manifoldRoot, 'browser.js'),
    '@shamanicarts/manifold/presentation': join(manifoldRoot, 'presentation.js'),
    '@shamanicarts/manifold/live-project': join(manifoldRoot, 'live-project.js'),
  };

  async function walk(file) {
    const abs = resolve(file);
    if (seen.has(abs)) return;
    seen.add(abs);
    const src = await readFile(abs, 'utf8');
    const re = /\b(?:import|export)\s+(?:[^'"]*?\s+from\s+)?['"]([^'"]+)['"]/g;
    for (const match of src.matchAll(re)) {
      const spec = match[1];
      if (spec.startsWith('.')) await walk(resolve(dirname(abs), spec));
      else if (pkgMap[spec]) await walk(pkgMap[spec]);
      else external.add(spec);
    }
  }

  await walk(join(uiRoot, 'index.js'));
  await walk(join(uiRoot, 'theme.js'));
  await walk(join(uiRoot, 'widgets.js'));
  await walk(join(uiRoot, 'dsp-widgets.js'));
  await walk(join(uiRoot, 'analysis-widgets.js'));
  await walk(join(uiRoot, 'mixing-widgets.js'));
  await walk(join(uiRoot, 'synth-widgets.js'));
  await walk(join(uiRoot, 'workflow-widgets.js'));
  await walk(join(uiRoot, 'sampler-widgets.js'));
  await walk(join(uiRoot, 'scope-widgets.js'));
  await walk(join(uiRoot, 'generative-widgets.js'));
  await walk(join(uiRoot, 'bind.js'));
  await walk(join(uiRoot, 'grid.js'));
  await walk(join(uiRoot, 'rack.js'));
  assert.equal(
    external.has('acorn'),
    false,
    `manifold-ui-web must not pull in acorn; found externals: ${[...external].join(', ')}`,
  );
});

test('manifold init --instrument --web scaffolds a Manifold House UI index.html shell', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'manifold-init-web-'));
  try {
    const cli = join(REPO_ROOT, 'packages/manifold/cli.js');
    await execFileAsync(process.execPath, [cli, 'init', dir, '--instrument', '--web']);
    assert.ok(existsSync(join(dir, 'instrument.js')));
    assert.ok(existsSync(join(dir, 'index.html')));
    assert.ok(existsSync(join(dir, 'package.json')));
    const html = await readFile(join(dir, 'index.html'), 'utf8');
    assert.ok(html.includes('project-view.css'));
    assert.ok(html.includes('mountDeviceView'));
    assert.ok(html.includes('mountSettingsPanel'));
    assert.ok(html.includes('mountButton'));
    const pkg = JSON.parse(await readFile(join(dir, 'package.json'), 'utf8'));
    assert.ok(pkg.dependencies['@shamanicarts/manifold']);
    assert.equal(pkg.dependencies['@shamanicarts/manifold-ui-web'], undefined);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

test('manifold init --rack scaffolds a runnable modular Rack + House UI shell', async () => {
  const dir = await mkdtemp(join(tmpdir(), 'manifold-init-rack-'));
  try {
    const cli = join(REPO_ROOT, 'packages/manifold/cli.js');
    await execFileAsync(process.execPath, [cli, 'init', dir, '--rack']);
    assert.ok(existsSync(join(dir, 'rack.js')));
    assert.ok(existsSync(join(dir, 'index.html')));
    assert.ok(existsSync(join(dir, 'package.json')));
    const html = await readFile(join(dir, 'index.html'), 'utf8');
    assert.ok(html.includes('manifold-ui.css'));
    assert.ok(html.includes('mountRack'));
    assert.ok(html.includes('createBindings'));
    assert.ok(html.includes('applyTheme'));
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
});

test('every var(--mf-*) referenced in manifold/ui is defined in manifold-ui.css and theme.js', async () => {
  const { readdir } = await import('node:fs/promises');
  const uiRoot = join(REPO_ROOT, 'packages/manifold/ui');
  const cssSrc = await readFile(join(uiRoot, 'manifold-ui.css'), 'utf8');
  const themeSrc = await readFile(join(uiRoot, 'theme.js'), 'utf8');
  const cssDefined = new Set([...cssSrc.matchAll(/(--mf-[a-z0-9-]+)\s*:/g)].map((m) => m[1]));
  const themeDefined = new Set(
    [...themeSrc.matchAll(/setProperty\(['"](--mf-[a-z0-9-]+)['"]/g)].map((m) => m[1]),
  );
  const files = (await readdir(uiRoot)).filter((f) => /\.(js|css)$/.test(f));
  const missing = [];
  for (const file of files) {
    const src = await readFile(join(uiRoot, file), 'utf8');
    for (const m of src.matchAll(/var\((--mf-[a-z0-9-]+)/g)) {
      const tok = m[1];
      if (!cssDefined.has(tok) || !themeDefined.has(tok)) {
        missing.push(`${file}: ${tok}`);
      }
    }
  }
  assert.deepEqual(
    missing,
    [],
    `Undefined CSS custom properties found (causes transparent surfaces): ${missing.join(', ')}`,
  );
});

test('createRack cross-module patches lower into real Device connections and survive setPatches/unpatch', async () => {
  const { audio, createEffect, createRack, gain, sum2, analogFilter } = await import(
    '../../packages/manifold/index.js'
  );
  const srcMod = createEffect({ id: 'src-mod', name: 'Source Mod' });
  const g = srcMod.add('g', gain, { gain: 1 });
  srcMod.output('dry', audio.stereo);
  srcMod.connect(srcMod.inputs.audio, srcMod.outputs.dry);
  srcMod.chain(srcMod.inputs.audio, g, srcMod.outputs.audio);

  const fltMod = createEffect({ id: 'flt-mod', name: 'Filter Mod' });
  const bus = fltMod.add('bus', sum2);
  const flt = fltMod.add('flt', analogFilter, { cutoffHz: 1200, resonance: 0.3 });
  fltMod.input('send', audio.stereo, { optional: true });
  fltMod.connect(fltMod.inputs.audio, bus.inputs.a);
  fltMod.connect(fltMod.inputs.send, bus.inputs.b);
  fltMod.chain(bus, flt, fltMod.outputs.audio);

  let rack = createRack({
    id: 'patch-test',
    kind: 'effect',
    modules: [
      { id: 'src', device: srcMod },
      { id: 'flt', device: fltMod },
    ],
  });
  rack = rack.patch('src.dry', 'flt.send', { signal: 'audio', colour: 'cyan' });
  assert.equal(rack.patches.length, 1);
  const compiled = rack.toDevice();
  assert.equal(compiled.id, 'patch-test');
  const cleared = rack.setPatches([]);
  assert.equal(cleared.patches.length, 0);
});

test('studio canvases expose ARIA roles, valuetext, and keyboard editing across ADSR, EQ, MSEG, Slicer, Automation, Piano Roll, and Patchbay', async () => {
  const { mountAutomationCurve } = await import('../../packages/manifold/ui/daw-widgets.js');
  const dom = installMiniDom();
  try {
    // 1. ADSR keyboard stage stepping + value edits
    const adsrEl = dom.createElement('div');
    const adsrChanges = [];
    const adsr = mountAdsr(adsrEl, {
      attack: 0.05,
      decay: 0.2,
      sustain: 0.6,
      release: 0.4,
      onChange: (v) => adsrChanges.push(v),
    });
    assert.equal(adsrEl.getAttribute('role'), 'application');
    assert.ok(adsrEl.getAttribute('aria-valuetext')?.includes('Attack'));
    adsrEl.dispatch('keydown', { key: '3' }); // select Sustain
    adsrEl.dispatch('keydown', { key: 'ArrowUp' });
    assert.ok(adsr.getValues().sustain > 0.6);
    assert.ok(adsrChanges.length >= 1);
    adsr.destroy();

    // 2. EQ keyboard band selection + gain/freq/mute edits
    const eqEl = dom.createElement('div');
    const eq = mountEq(eqEl);
    const b0Before = eq.getBands()[0].gain;
    eqEl.dispatch('keydown', { key: '1' });
    eqEl.dispatch('keydown', { key: 'ArrowUp' });
    assert.ok(eq.getBands()[0].gain > b0Before);
    eqEl.dispatch('keydown', { key: 'm' });
    assert.equal(eq.getBands()[0].enabled, false);
    eq.destroy();

    // 3. MSEG keyboard breakpoint stepping + level edit
    const msegEl = dom.createElement('div');
    const mseg = mountMseg(msegEl);
    msegEl.dispatch('keydown', { key: ']' });
    const yBefore = mseg.getPoints()[1].y;
    msegEl.dispatch('keydown', { key: 'ArrowDown' });
    assert.ok(mseg.getPoints()[1].y < yBefore);
    mseg.destroy();

    // 4. Sample Slicer keyboard slice stepping + Enter audition
    const slicerEl = dom.createElement('div');
    const triggered = [];
    const slicer = mountSampleSlicer(slicerEl, {
      onTriggerSlice: (info) => triggered.push(info.index),
    });
    const slicerCanvas = slicerEl.children[0];
    assert.equal(slicerCanvas.tabIndex, 0);
    slicerCanvas.dispatch('keydown', { key: 'ArrowRight' });
    slicerCanvas.dispatch('keydown', { key: 'Enter' });
    assert.deepEqual(triggered, [1]);
    slicer.destroy();

    // 5. Automation Curve keyboard value & curve-shape cycling
    const autoEl = dom.createElement('div');
    const auto = mountAutomationCurve(autoEl);
    const autoCanvas = autoEl.children[0];
    const p0Before = auto.getPoints()[0].value;
    autoCanvas.dispatch('keydown', { key: 'ArrowUp' });
    assert.ok(auto.getPoints()[0].value > p0Before);
    auto.destroy();

    // 6. Piano Roll keyboard note stepping + transpose
    const prEl = dom.createElement('div');
    const pr = mountPianoRoll(prEl, {
      notes: [{ id: 'n1', note: 60, start: 0, duration: 1, velocity: 0.8 }],
    });
    const prCanvas = prEl.children[0];
    prCanvas.dispatch('keydown', { key: 'ArrowUp' });
    assert.equal(pr.getNotes()[0].note, 61);
    pr.destroy();

    // 7. Patchbay keyboard jack navigation + Enter patching
    const pbEl = dom.createElement('div');
    const pb = mountPatchbay(pbEl, {
      jacks: [
        { id: 'out1', label: 'OUT 1', direction: 'out', signal: 'cv' },
        { id: 'in1', label: 'IN 1', direction: 'in', signal: 'cv' },
      ],
      connections: [],
    });
    const pbCanvas = pbEl.children[0];
    pbCanvas.dispatch('keydown', { key: 'Enter' }); // select out1
    pbCanvas.dispatch('keydown', { key: 'ArrowDown' }); // move to in1
    pbCanvas.dispatch('keydown', { key: 'Enter' }); // patch out1 -> in1
    assert.equal(pb.getConnections().length, 1);
    assert.equal(pb.getConnections()[0].from, 'out1');
    assert.equal(pb.getConnections()[0].to, 'in1');
    pb.destroy();
  } finally {
    dom.restore();
  }
});

test('Device control description & valueFormatter lower cleanly into presentation view', async () => {
  const { createEffect, gain } = await import('../../packages/manifold/index.js');
  const fx = createEffect({ id: 'a11y-meta-fx', name: 'Meta FX' });
  const g = fx.add('g', gain, { level: 0.5 });
  const lvl = fx.control('level', g.parameters.level, {
    label: 'Level',
    description: 'Output stage gain level',
    valueFormatter: (v) => `${Math.round(v * 100)} percent`,
  });
  fx.chain(fx.inputs.audio, g, fx.outputs.audio);
  fx.present((ui) => {
    ui.group('Output', (grp) => grp.knob(lvl), {
      landmark: 'Output stage controls',
      description: 'Master output section',
    });
  });
  const lowered = fx.toPresentation();
  const groupNode = lowered.view[0];
  assert.equal(groupNode.landmark, 'Output stage controls');
  assert.equal(groupNode.description, 'Master output section');
  const ctrlNode = groupNode.children[0];
  assert.equal(ctrlNode.description, 'Output stage gain level');
  assert.equal(ctrlNode.valueFormatter(0.5), '50 percent');
});

test('ProjectView snaps discrete parameters from component.discrete to exact integers on drag and Shift+Arrow', async () => {
  const { mountProjectView } = await import('../../packages/manifold/ui/project-view.js');
  const dom = installMiniDom();
  const prevRO = globalThis.ResizeObserver;
  globalThis.ResizeObserver = class {
    observe() {}
    disconnect() {}
  };
  try {
    const sent = [];
    const state = {
      graph: {
        signal: {
          nodes: [],
          connections: [],
          initialParameters: [
            { nodeId: 1, id: 1, value: 8 },
            { nodeId: 1, id: 2, value: 0 },
          ],
        },
        // lowerDevice() omits `discrete` on project.endpoints and sets it on view components
        endpoints: [
          { path: '/steps', nodeId: 1, id: 1, min: 1, max: 16, default: 8 },
          { path: '/gate', nodeId: 1, id: 2, min: 0, max: 1, default: 0 },
        ],
      },
      view: [
        { id: 'steps', type: 'parameter', path: '/steps', label: 'Steps', discrete: true },
        { id: 'gate', type: 'parameter', path: '/gate', label: 'Gate', discrete: true },
      ],
    };
    const runtime = {
      snapshot: () => state,
      subscribe: () => () => {},
    };
    const root = dom.createElement('div');
    const mounted = mountProjectView(root, runtime, {
      undo: false,
      request: async (cmd) => {
        if (cmd.operation === 'parameter.set') sent.push({ path: cmd.path, value: cmd.value });
        if (cmd.operation === 'parameter.batch') {
          for (const e of cmd.edits ?? []) sent.push({ path: e.path, value: e.value });
        }
      },
    });
    const findByClass = (el, cls) => {
      if (el.className?.split(/\s+/).includes(cls)) return el;
      for (const child of el.children ?? []) {
        const hit = findByClass(child, cls);
        if (hit) return hit;
      }
      return null;
    };
    const sliderRow = findByClass(root, 'manifold-slider');
    const toggleRow = findByClass(root, 'manifold-toggle');
    assert.ok(sliderRow, 'discrete multi-value parameter should mount a slider');
    assert.ok(toggleRow, '0..1 discrete parameter without choices should auto-mount a toggle');

    sliderRow.getBoundingClientRect = () => ({ left: 0, top: 0, width: 200, height: 24 });
    sliderRow.dispatch('pointerdown', { pointerId: 1, button: 0, clientX: 67 });
    await new Promise((r) => setTimeout(r, 20));
    sliderRow.dispatch('pointermove', { pointerId: 1, clientX: 113 });
    await new Promise((r) => setTimeout(r, 20));
    sliderRow.dispatch('pointerup', { pointerId: 1 });
    sliderRow.dispatch('keydown', { key: 'ArrowRight', shiftKey: true });
    await new Promise((r) => setTimeout(r, 20));

    const stepEdits = sent.filter((e) => e.path === '/steps');
    assert.ok(stepEdits.length >= 2, 'expected discrete slider edits');
    for (const edit of stepEdits) {
      assert.ok(
        Number.isInteger(edit.value),
        `expected integer for discrete /steps, got ${edit.value}`,
      );
    }
    mounted.destroy();
  } finally {
    globalThis.ResizeObserver = prevRO;
    dom.restore();
  }
});

test('device-live strips raw ControlRef objects from lowered portable extended widgets', async () => {
  const { createEffect, euclideanSeq, granulator, limiter, loopCapture, wavetableOsc } =
    await import('../../packages/manifold/index.js');

  const dev = createEffect({ id: 'ext-strip-test', name: 'Ext Strip Test' });
  const wt = dev.add('wt', wavetableOsc);
  const loop = dev.add('loop', loopCapture);
  const euc = dev.add('euc', euclideanSeq);
  const gran = dev.add('gran', granulator);
  const lim = dev.add('lim', limiter);
  dev.connect(dev.inputs.audio, loop.inputs.audio);
  dev.connect(loop.outputs.out, gran.inputs.audio);
  dev.connect(gran.outputs.out, lim.inputs.audio);
  dev.connect(lim.outputs.out, dev.outputs.audio);

  const morph = dev.control('morph', wt.parameters.tablePos);
  const table = dev.control('table', wt.parameters.table);
  const rec = dev.control('rec', loop.parameters.record);
  const steps = dev.control('steps', euc.parameters.steps);
  const pulses = dev.control('pulses', euc.parameters.pulses);
  const rot = dev.control('rot', euc.parameters.rotation);
  const gpos = dev.control('gpos', gran.parameters.position);
  const gspray = dev.control('gspray', gran.parameters.spray);
  const gsize = dev.control('gsize', gran.parameters.grainSize);
  const thr = dev.control('thr', lim.parameters.thresholdDb);

  dev.present((ui) => {
    ui.wavetable({ id: 'w1', morph, table });
    ui.timeline({ id: 't1', tracks: [{ id: 'tr1', name: 'Layer 1', arm: rec }] });
    ui.waveform({ id: 'wf1', seek: gpos });
    ui.euclidean({ id: 'e1', steps, pulses, rotation: rot });
    ui.granular({ id: 'g1', position: gpos, spray: gspray, size: gsize });
    ui.dynamicsHistory({ id: 'd1', threshold: thr });
  });

  const { view } = dev.toPresentation();
  const byId = Object.fromEntries(view.map((c) => [c.id, c]));

  assert.equal(byId.w1.morphPath, '/morph');
  assert.equal(byId.w1.tablePath, '/table');
  assert.equal(byId.w1.morph, undefined);
  assert.equal(byId.w1.table, undefined);

  assert.equal(byId.t1.tracks[0].armPath, '/rec');
  assert.equal(byId.t1.tracks[0].arm, undefined);

  assert.equal(byId.wf1.seekPath, '/gpos');
  assert.equal(byId.wf1.seek, undefined);

  assert.equal(byId.e1.stepsPath, '/steps');
  assert.equal(byId.e1.pulsesPath, '/pulses');
  assert.equal(byId.e1.rotationPath, '/rot');
  assert.equal(byId.e1.steps, undefined);
  assert.equal(byId.e1.pulses, undefined);
  assert.equal(byId.e1.rotation, undefined);

  assert.equal(byId.g1.positionPath, '/gpos');
  assert.equal(byId.g1.sprayPath, '/gspray');
  assert.equal(byId.g1.sizePath, '/gsize');
  assert.equal(byId.g1.position, undefined);
  assert.equal(byId.g1.spray, undefined);
  assert.equal(byId.g1.size, undefined);

  assert.equal(byId.d1.thresholdPath, '/thr');
  assert.equal(byId.d1.threshold, undefined);
});

test('mountProjectView spatial-panner reaches exact (0,0) centroid without radial floor clamp', async () => {
  const { mountProjectView } = await import('../../packages/manifold/ui/project-view.js');
  const dom = installMiniDom();
  const prevRO = globalThis.ResizeObserver;
  globalThis.ResizeObserver = class {
    observe() {}
    disconnect() {}
  };
  try {
    const sent = [];
    let currentAz = 45;
    let currentDist = 12;
    const listeners = new Set();
    const makeSnap = () => ({
      graph: {
        endpoints: [
          { path: '/az', nodeId: 1, id: 0, min: -180, max: 180, default: 0, discrete: false },
          { path: '/dist', nodeId: 1, id: 1, min: 0.25, max: 50, default: 1, discrete: false },
        ],
        signal: {
          initialParameters: [
            { nodeId: 1, id: 0, value: currentAz },
            { nodeId: 1, id: 1, value: currentDist },
          ],
        },
      },
      view: [
        {
          id: 'pan1',
          type: 'spatial-panner',
          azimuthPath: '/az',
          distancePath: '/dist',
          height: 176,
        },
      ],
    });
    const runtime = {
      snapshot: makeSnap,
      subscribe(fn) {
        listeners.add(fn);
        return () => listeners.delete(fn);
      },
    };
    const root = dom.createElement('div');
    const mounted = mountProjectView(root, runtime, {
      undo: false,
      request: async (cmd) => {
        const list =
          cmd.operation === 'parameter.batch'
            ? (cmd.edits ?? [])
            : cmd.operation === 'parameter.set'
              ? [{ path: cmd.path, value: cmd.value }]
              : [];
        for (const e of list) {
          sent.push(e);
          if (e.path === '/az') currentAz = e.value;
          if (e.path === '/dist') currentDist = e.value;
        }
        for (const fn of listeners) fn(makeSnap());
      },
    });
    const findByAttr = (el, key, val) => {
      if (el.dataset?.[key] === val) return el;
      for (const child of el.children ?? []) {
        const hit = findByAttr(child, key, val);
        if (hit) return hit;
      }
      return null;
    };
    const panEl = findByAttr(root, 'componentId', 'pan1');
    assert.ok(panEl, 'spatial-panner element should mount');
    // padT=24, padB=22 on height=176 -> room center cy = 24 + (176-46)/2 = 89
    panEl.getBoundingClientRect = () => ({ left: 0, top: 0, width: 320, height: 176 });
    panEl.dispatch('pointerdown', { pointerId: 1, button: 0, clientX: 160, clientY: 89 });
    await new Promise((r) => setTimeout(r, 20));
    panEl.dispatch('pointerup', { pointerId: 1 });

    const distEdit = sent.find((e) => e.path === '/dist');
    const azEdit = sent.find((e) => e.path === '/az');
    assert.ok(distEdit, 'clicking spatial-panner centroid should emit /dist edit');
    assert.ok(
      Math.abs(distEdit.value - 0.25) < 1e-6,
      `expected exact dist.min=0.25 at centroid, got ${distEdit.value}`,
    );
    assert.ok(
      azEdit && Math.abs(azEdit.value) < 1e-6,
      `expected az=0 at centroid, got ${azEdit?.value}`,
    );
    mounted.destroy();
  } finally {
    globalThis.ResizeObserver = prevRO;
    dom.restore();
  }
});

test('PC-017 Layer 1: mountKnob, mountCompactSlider, and mountFader support setModulationRange and mono/stereo setModulation', async () => {
  const dom = installMiniDom();
  const prevRO = globalThis.ResizeObserver;
  const resizeCallbacks = [];
  globalThis.ResizeObserver = class {
    constructor(cb) {
      this._cb = cb;
      resizeCallbacks.push(cb);
    }
    observe() {}
    disconnect() {
      const idx = resizeCallbacks.indexOf(this._cb);
      if (idx >= 0) resizeCallbacks.splice(idx, 1);
    }
  };

  function makeRecordingCanvasEl(w, h) {
    const el = dom.createElement('div');
    el.clientWidth = w;
    el.clientHeight = h;
    el.getBoundingClientRect = () => ({
      left: 0,
      top: 0,
      width: w,
      height: h,
      bottom: h,
      right: w,
    });
    const ops = [];
    const origCreate = globalThis.document.createElement;
    globalThis.document.createElement = (tag) => {
      const node = origCreate(tag);
      if (tag === 'canvas') {
        const stateStack = [];
        let state = {
          strokeStyle: '',
          fillStyle: '',
          lineWidth: 1,
          globalAlpha: 1,
          lineCap: 'butt',
        };
        let lastArc = null;
        const ctx = {
          get strokeStyle() {
            return state.strokeStyle;
          },
          set strokeStyle(v) {
            state.strokeStyle = v;
          },
          get fillStyle() {
            return state.fillStyle;
          },
          set fillStyle(v) {
            state.fillStyle = v;
          },
          get lineWidth() {
            return state.lineWidth;
          },
          set lineWidth(v) {
            state.lineWidth = v;
          },
          get globalAlpha() {
            return state.globalAlpha;
          },
          set globalAlpha(v) {
            state.globalAlpha = v;
          },
          get lineCap() {
            return state.lineCap;
          },
          set lineCap(v) {
            state.lineCap = v;
          },
          save() {
            stateStack.push({ ...state });
          },
          restore() {
            state = stateStack.pop() ?? state;
          },
          setTransform() {},
          scale() {},
          clearRect() {
            ops.length = 0;
          },
          fillRect(x, y, rw, rh) {
            ops.push({
              op: 'fillRect',
              x,
              y,
              w: rw,
              h: rh,
              fillStyle: state.fillStyle,
              globalAlpha: state.globalAlpha,
            });
          },
          strokeRect() {},
          fillText() {},
          beginPath() {
            lastArc = null;
          },
          rect() {},
          roundRect() {},
          arc(cx, cy, r, a0, a1) {
            lastArc = { cx, cy, r, a0, a1 };
          },
          moveTo() {},
          lineTo() {},
          bezierCurveTo() {},
          translate() {},
          rotate() {},
          closePath() {},
          setLineDash() {},
          createLinearGradient: () => ({ addColorStop() {} }),
          createRadialGradient: () => ({ addColorStop() {} }),
          fill() {},
          stroke() {
            if (lastArc) {
              ops.push({
                op: 'arcStroke',
                ...lastArc,
                strokeStyle: state.strokeStyle,
                lineWidth: state.lineWidth,
                globalAlpha: state.globalAlpha,
              });
            }
          },
          clip() {},
          measureText: (t) => ({ width: String(t).length * 7 }),
        };
        node.getContext = () => ctx;
      }
      return node;
    };
    return {
      el,
      ops,
      restoreCreate: () => {
        globalThis.document.createElement = origCreate;
      },
    };
  }

  try {
    const root = dom.createElement('div');
    applyTheme(root, 'manifold-slate');
    const slate = THEME_PRESETS['manifold-slate'];

    // ── 1. mountKnob ───────────────────────────────────────────────────────
    const knobRec = makeRecordingCanvasEl(66, 76);
    root.append(knobRec.el);
    const knob = mountKnob(knobRec.el, { label: 'Cutoff', min: 0, max: 1, value: 0.5 });
    knobRec.restoreCreate();

    const START = Math.PI * 0.75;
    const SWEEP = Math.PI * 1.5;
    const baseR = Math.max(12, Math.min(66 * 0.36, (76 - 24) * 0.44));
    const modArcs = () => knobRec.ops.filter((o) => o.op === 'arcStroke' && o.r > baseR + 1.5);

    // Baseline: zero modulation arcs
    assert.equal(modArcs().length, 0);

    // setModulationRange with minNorm > maxNorm and out-of-bounds clamping
    knob.setModulationRange(1.2, 0.25);
    let arcs = modArcs();
    assert.equal(arcs.length, 1, 'static range should draw 1 translucent outer arc');
    assert.ok(arcs[0].globalAlpha > 0.15 && arcs[0].globalAlpha < 0.5);
    assert.ok(Math.abs(arcs[0].a0 - (START + 0.25 * SWEEP)) < 1e-4);
    assert.ok(Math.abs(arcs[0].a1 - (START + 1.0 * SWEEP)) < 1e-4);
    assert.equal(arcs[0].strokeStyle, slate.accentAlt);

    // Clearing range with < 1e-4 span, non-finite, or null
    knob.setModulationRange(0.4, 0.40005);
    assert.equal(modArcs().length, 0, 'range narrower than 1e-4 should clear');
    knob.setModulationRange(0.2, 0.8, 'amber');
    assert.equal(modArcs()[0].strokeStyle, slate.palette.amber.colour);
    knob.setModulationRange(Number.NaN, 0.8);
    assert.equal(modArcs().length, 0, 'non-finite range should clear');
    knob.setModulationRange(0.1, 0.9);
    assert.equal(modArcs().length, 1);
    knob.setModulationRange(null);
    assert.equal(modArcs().length, 0, 'setModulationRange(null) should clear');

    // Back-compatible scalar setModulation(delta, colour?)
    knob.setModulation(0.25);
    arcs = modArcs();
    assert.equal(arcs.length, 1);
    assert.equal(arcs[0].globalAlpha, 1);
    assert.ok(Math.abs(arcs[0].a0 - (START + 0.5 * SWEEP)) < 1e-4);
    assert.ok(Math.abs(arcs[0].a1 - (START + 0.75 * SWEEP)) < 1e-4);

    // Stereo tuple [deltaL, deltaR] draws concentric outer (L) and inner (R) arcs
    knob.setModulation([0.3, -0.2]);
    arcs = modArcs();
    assert.equal(arcs.length, 2, 'distinct L/R deltas should draw 2 concentric arcs');
    assert.ok(arcs[0].r > arcs[1].r, 'L arc should sit outside R arc');
    assert.ok(Math.abs(arcs[0].a1 - (START + 0.8 * SWEEP)) < 1e-4);
    assert.ok(Math.abs(arcs[1].a0 - (START + 0.3 * SWEEP)) < 1e-4);
    assert.notEqual(
      arcs[0].strokeStyle,
      arcs[1].strokeStyle,
      'default stereo L/R use distinct tokens',
    );

    // Stereo tuple with |deltaL - deltaR| < 1e-4 collapses cleanly to single mono arc
    knob.setModulation([0.2, 0.20005]);
    arcs = modArcs();
    assert.equal(arcs.length, 1, 'nearly equal L/R deltas should collapse to single mono arc');

    // Object effective mode `{ left, right, mode: 'effective', color }`
    knob.setModulation({ left: 0.85, right: 0.15, mode: 'effective', color: 'var(--mf-pink)' });
    arcs = modArcs();
    assert.equal(arcs.length, 2);
    assert.equal(arcs[0].strokeStyle, slate.palette.pink.colour);
    assert.equal(arcs[1].strokeStyle, slate.palette.pink.colour);
    assert.ok(Math.abs(arcs[0].a1 - (START + 0.85 * SWEEP)) < 1e-4);
    assert.ok(Math.abs(arcs[1].a0 - (START + 0.15 * SWEEP)) < 1e-4);

    // Moving knob value while effective mode is active updates delta = effective - norm live
    knob.setValue(0.85, false);
    arcs = modArcs();
    assert.equal(arcs.length, 1, 'when norm reaches left effective pos, only right arc remains');
    assert.ok(Math.abs(arcs[0].a0 - (START + 0.15 * SWEEP)) < 1e-4);
    assert.ok(Math.abs(arcs[0].a1 - (START + 0.85 * SWEEP)) < 1e-4);
    knob.setValue(0.5, false);

    // Both static range + stereo live arcs layer together cleanly
    knob.setModulationRange(0.1, 0.9);
    knob.setModulation([0.25, -0.25]);
    assert.equal(modArcs().length, 3, 'static range + L + R should render 3 outer arcs');

    // Theme change redraws with updated theme tokens (zero hardcoded hex)
    applyTheme(root, 'phosphor');
    const phosphor = THEME_PRESETS.phosphor;
    arcs = modArcs();
    assert.equal(arcs[0].strokeStyle, phosphor.accentAlt);

    // Clearing live modulation leaves static range intact
    knob.setModulation(0);
    assert.equal(modArcs().length, 1);
    knob.setModulation(null);
    assert.equal(modArcs().length, 1);
    knob.setModulationRange(null);
    assert.equal(modArcs().length, 0);

    // ResizeObserver triggers clean repaint without layout shift
    knob.setModulationRange(0.2, 0.7);
    assert.ok(resizeCallbacks.length >= 1);
    for (const cb of resizeCallbacks) cb();
    assert.equal(modArcs().length, 1);

    // Eurorack custom skin renderer also paints static range + stereo live arcs
    applyTheme(root, 'eurorack');
    knob.setModulation([0.2, -0.2]);
    assert.equal(modArcs().length, 3, 'eurorack knob skin should render range + stereo live arcs');
    applyTheme(root, 'manifold-slate');
    knob.destroy();

    // ── 2. mountCompactSlider ──────────────────────────────────────────────
    const sliderRec = makeRecordingCanvasEl(200, 24);
    root.append(sliderRec.el);
    const slider = mountCompactSlider(sliderRec.el, {
      label: 'Morph',
      min: 0,
      max: 1,
      value: 0.5,
    });
    sliderRec.restoreCreate();

    const sliderModRects = () => sliderRec.ops.filter((o) => o.op === 'fillRect' && o.y <= 3.5);
    assert.equal(sliderModRects().length, 0);

    // Static range preview (inverted order normalized cleanly)
    slider.setModulationRange(0.8, 0.2);
    let sRects = sliderModRects();
    assert.equal(sRects.length, 1);
    assert.equal(sRects[0].x, 40);
    assert.equal(sRects[0].w, 120);
    assert.ok(sRects[0].globalAlpha < 0.5);
    assert.equal(sRects[0].fillStyle, slate.accentAlt);

    // Stereo split dual micro-bars on top rim
    slider.setModulation([0.25, -0.2]);
    sRects = sliderModRects();
    assert.equal(sRects.length, 3, 'range + stereo L + stereo R micro-bars');
    assert.equal(sRects[1].x, 100);
    assert.equal(sRects[1].w, 50);
    assert.equal(sRects[2].x, 60);
    assert.equal(sRects[2].w, 40);
    assert.ok(sRects[2].y > sRects[1].y, 'R micro-bar sits cleanly below L micro-bar');

    // Stereo collapse when |deltaL - deltaR| < 1e-4
    slider.setModulation([0.2, 0.20004]);
    assert.equal(sliderModRects().length, 2, 'range + single collapsed mono bar');

    // Effective mode object with colour override
    slider.setModulationRange(null);
    slider.setModulation({ left: 0.9, right: 0.1, mode: 'effective', colour: 'cyan' });
    sRects = sliderModRects();
    assert.equal(sRects.length, 2);
    assert.equal(sRects[0].fillStyle, slate.palette.cyan.colour);
    assert.equal(sRects[0].x, 100);
    assert.equal(sRects[0].w, 80);
    assert.equal(sRects[1].x, 20);
    assert.equal(sRects[1].w, 80);

    // Clear live modulation
    slider.setModulation(null);
    assert.equal(sliderModRects().length, 0);

    // Eurorack skin slider also supports static range + stereo live bars
    applyTheme(root, 'eurorack');
    slider.setModulationRange(0.15, 0.85);
    slider.setModulation([0.2, -0.25]);
    const euroModRects = sliderRec.ops.filter((o) => o.op === 'fillRect' && o.y <= 3.5);
    assert.equal(euroModRects.length, 3, 'eurorack slider renders range + stereo L/R bars');
    applyTheme(root, 'manifold-slate');
    slider.destroy();

    // ── 3. mountFader ──────────────────────────────────────────────────────
    const faderRec = makeRecordingCanvasEl(68, 240);
    root.append(faderRec.el);
    const fader = mountFader(faderRec.el, {
      label: 'GAIN',
      min: 0,
      max: 1,
      value: 0.5,
      showMeter: true,
    });
    faderRec.restoreCreate();

    // Cap center notch is wide (capW - 4 >= 12); modulation rail bars have width <= 4.
    const faderModRects = () =>
      faderRec.ops.filter((o) => o.op === 'fillRect' && o.w <= 4.1 && o.x >= 38 && o.x <= 47);
    assert.equal(faderModRects().length, 0);

    // Static range preview
    fader.setModulationRange(0.2, 0.8);
    let fRects = faderModRects();
    assert.equal(fRects.length, 1);
    assert.ok(fRects[0].globalAlpha < 0.5);
    assert.equal(fRects[0].fillStyle, slate.accentAlt);
    assert.ok(fRects[0].h > 80, 'range band spans 60% of vertical fader travel');

    // Back-compat scalar delta
    fader.setModulation(0.25);
    fRects = faderModRects();
    assert.equal(fRects.length, 2, 'static range + mono vertical bar');

    // Stereo split dual vertical micro-bars
    fader.setModulation({ left: 0.8, right: 0.2, mode: 'effective', colour: 'var(--mf-amber)' });
    fRects = faderModRects();
    assert.equal(fRects.length, 3, 'static range + stereo L + stereo R vertical micro-bars');
    assert.equal(fRects[1].fillStyle, slate.palette.amber.colour);
    assert.equal(fRects[2].fillStyle, slate.palette.amber.colour);
    assert.ok(fRects[2].x > fRects[1].x, 'R micro-bar sits cleanly to the right of L micro-bar');
    assert.ok(fRects[1].y < fRects[2].y, 'L (0.8) extends upward while R (0.2) extends downward');

    // Stereo collapse when |deltaL - deltaR| < 1e-4
    fader.setModulation([0.15, 0.15002]);
    assert.equal(faderModRects().length, 2, 'nearly equal L/R collapses to mono on fader');

    // Clear both live and range cleanly
    fader.setModulation(0);
    assert.equal(faderModRects().length, 1);
    fader.setModulationRange(null);
    assert.equal(faderModRects().length, 0);
    fader.destroy();

    // Audit: modulation-visuals.js contains ZERO hardcoded hex colours
    const modVisSrc = await readFile(
      join(REPO_ROOT, 'packages/manifold/ui/modulation-visuals.js'),
      'utf8',
    );
    assert.equal(
      /#[0-9a-fA-F]{3,8}\b/.test(modVisSrc),
      false,
      'modulation-visuals.js must not hardcode raw hex colours',
    );
  } finally {
    globalThis.ResizeObserver = prevRO;
    dom.restore();
  }
});

test('mountKnob, mountCompactSlider, and mountFader remove keydown/pointer listeners on destroy (no remount leak)', () => {
  const dom = installMiniDom();
  try {
    const cases = [
      {
        name: 'mountKnob',
        mount: (el, onChange) =>
          mountKnob(el, { label: 'Cutoff', min: 0, max: 100, value: 50, step: 1, onChange }),
      },
      {
        name: 'mountCompactSlider',
        mount: (el, onChange) =>
          mountCompactSlider(el, {
            label: 'Cutoff',
            min: 0,
            max: 100,
            value: 50,
            step: 1,
            onChange,
          }),
      },
      {
        name: 'mountFader',
        mount: (el, onChange) =>
          mountFader(el, { label: 'Gain', min: 0, max: 100, value: 50, step: 1, onChange }),
      },
    ];

    for (const { name, mount } of cases) {
      const el = dom.createElement('div');
      const oldCalls = [];
      const newCalls = [];

      const first = mount(el, (v) => oldCalls.push(v));
      el.dispatch('keydown', { key: 'ArrowUp' });
      assert.equal(oldCalls.length, 1, `${name}: initial mount fires onChange once on ArrowUp`);

      first.destroy();

      // Dispatching keydown/dblclick after destroy must not invoke the destroyed handler.
      el.dispatch('keydown', { key: 'ArrowUp' });
      el.dispatch('dblclick');
      assert.equal(
        oldCalls.length,
        1,
        `${name}: destroyed widget must not respond to keydown/dblclick`,
      );

      // Remount on the SAME DOM element and dispatch ArrowUp: ONLY the new handler fires once.
      const second = mount(el, (v) => newCalls.push(v));
      el.dispatch('keydown', { key: 'ArrowUp' });
      assert.equal(oldCalls.length, 1, `${name}: old handler must not fire after remount`);
      assert.equal(newCalls.length, 1, `${name}: new handler must fire exactly once on ArrowUp`);
      assert.equal(second.getValue(), 51, `${name}: value increments once from 50 to 51`);

      second.destroy();
      el.dispatch('keydown', { key: 'ArrowUp' });
      assert.equal(
        newCalls.length,
        1,
        `${name}: second destroyed widget removes its listeners too`,
      );
    }
  } finally {
    dom.restore();
  }
});

test('PC-020: mountOscilloscope prevents title/readout text overlap at narrow widths (< 210px)', () => {
  const dom = installMiniDom();
  try {
    for (const width of [140, 180, 205, 420]) {
      const el = dom.createElement('div');
      el.clientWidth = width;
      el.clientHeight = 160;
      el.getBoundingClientRect = () => ({ left: 0, top: 0, bottom: 160, width, height: 160 });

      const textDraws = [];
      const origCreate = globalThis.document.createElement;
      globalThis.document.createElement = (tag) => {
        const node = origCreate(tag);
        if (tag === 'canvas') {
          node.getBoundingClientRect = () => ({ left: 0, top: 0, bottom: 160, width, height: 160 });
          const baseCtx = node.getContext('2d');
          const spyCtx = {
            ...baseCtx,
            textAlign: 'left',
            measureText: (t) => ({ width: String(t).length * 6.5 }),
            fillText(text, x, y) {
              if (y <= 16) {
                textDraws.push({
                  text: String(text),
                  x,
                  y,
                  align: this.textAlign,
                  width: String(text).length * 6.5,
                });
              }
            },
          };
          node.getContext = () => spyCtx;
        }
        return node;
      };

      const scope = mountOscilloscope(el, {
        title: 'TRIGGERED OSCILLOSCOPE',
        width,
        height: 160,
      });
      globalThis.document.createElement = origCreate;

      const leftDraw = textDraws.find((d) => d.align === 'left');
      const rightDraw = textDraws.find((d) => d.align === 'right');
      assert.ok(leftDraw, `width=${width}: title must be drawn`);
      if (rightDraw) {
        const leftRightEdge = leftDraw.x + leftDraw.width;
        const rightLeftEdge = rightDraw.x - rightDraw.width;
        assert.ok(
          leftRightEdge + 7.5 <= rightLeftEdge,
          `width=${width}: header texts overlap! left="${leftDraw.text}" ends at ${leftRightEdge}, right="${rightDraw.text}" starts at ${rightLeftEdge}`,
        );
      }
      if (width < 210 && rightDraw) {
        assert.equal(
          rightDraw.text.includes('×'),
          false,
          `width=${width}: narrow scope should compact readout instead of full Hz/PK/zoom string`,
        );
      }
      scope.destroy();
    }
  } finally {
    dom.restore();
  }
});

test('PC-021: mountPresetBar portals preset drawer to document.body with fixed clamping and cleans up', () => {
  const dom = installMiniDom();
  try {
    const host = dom.createElement('div');
    document.body.append(host);
    let selected = null;
    const bar = mountPresetBar(host, {
      presets: [
        { id: 'p1', name: 'Init Lead', category: 'Lead' },
        { id: 'p2', name: 'Sub Bass', category: 'Bass' },
      ],
      activeId: 'p1',
      onSelect(p) {
        selected = p.id;
      },
    });
    const findByClass = (node, cls) => {
      if (!node) return null;
      if (node.className === cls) return node;
      for (const ch of node.children ?? []) {
        const hit = findByClass(ch, cls);
        if (hit) return hit;
      }
      return null;
    };
    const trigger = findByClass(host, 'mf-preset-trigger');
    assert.ok(trigger, 'trigger must exist');
    trigger.getBoundingClientRect = () => ({
      left: 1100,
      top: 20,
      bottom: 44,
      width: 220,
      height: 24,
    });
    trigger.dispatch('click', { target: trigger });

    const drawerInBody = document.body.children.find((el) => el.className === 'mf-preset-drawer');
    assert.ok(drawerInBody, 'drawer must be portaled to document.body');
    assert.equal(drawerInBody.style.position, 'fixed');
    assert.ok(
      parseInt(drawerInBody.style.left, 10) <= 1280 - 280,
      'drawer left must be viewport-clamped',
    );
    assert.equal(
      findByClass(host, 'mf-preset-drawer'),
      null,
      'drawer must not remain inside clipped host',
    );

    // Clicking inside the portaled drawer must NOT dismiss it.
    const input = drawerInBody.children[0];
    document.dispatch('pointerdown', { target: input });
    assert.ok(
      document.body.children.some((el) => el.className === 'mf-preset-drawer'),
      'clicking inside portaled drawer must keep it open',
    );

    // Selecting an item closes & removes the portaled drawer.
    const listEl = drawerInBody.children[2];
    const secondBtn = listEl.children[1];
    secondBtn.dispatch('click', { target: secondBtn });
    assert.equal(selected, 'p2');
    assert.equal(
      document.body.children.some((el) => el.className === 'mf-preset-drawer'),
      false,
      'drawer must be removed from document.body after selection',
    );

    // Reopen then destroy cleans up portaled drawer.
    const trigger2 = findByClass(host, 'mf-preset-trigger');
    trigger2.dispatch('click', { target: trigger2 });
    assert.ok(document.body.children.some((el) => el.className === 'mf-preset-drawer'));
    bar.destroy();
    assert.equal(
      document.body.children.some((el) => el.className === 'mf-preset-drawer'),
      false,
      'destroy() must remove portaled drawer from document.body',
    );
  } finally {
    dom.restore();
  }
});

test('PC-022: mountDropdown mouse click tolerates drift, scrollbar drags, and observeResize coalesces via rAF', () => {
  const dom = installMiniDom();
  const prevRO = globalThis.ResizeObserver;
  const prevRAF = globalThis.requestAnimationFrame;
  const prevCAF = globalThis.cancelAnimationFrame;
  try {
    const el = dom.createElement('div');
    el.clientWidth = 200;
    el.clientHeight = 26;
    el.getBoundingClientRect = () => ({ left: 10, top: 10, bottom: 36, width: 200, height: 26 });
    document.body.append(el);

    const options = Array.from({ length: 28 }, (_, i) => ({
      label: `Theme ${i + 1}`,
      value: `theme-${i + 1}`,
    }));
    const picked = [];
    const dd = mountDropdown(el, {
      options,
      selected: 0,
      maxVisibleRows: 10,
      onChange(val) {
        picked.push(val);
      },
    });
    const overlay = document.body.children.find((node) => node.className === 'mf-dropdown-overlay');
    assert.ok(overlay, 'dropdown overlay must mount on document.body');
    overlay.clientWidth = 200;
    overlay.clientHeight = 244;
    overlay.getBoundingClientRect = () => ({
      left: 10,
      top: 38,
      bottom: 282,
      width: 200,
      height: 244,
    });

    // Open dropdown, mouse pointerdown + 9px vertical drift + pointerup MUST still select option!
    el.dispatch('click', { target: el });
    assert.equal(overlay.hidden, false);
    overlay.dispatch('pointerdown', {
      pointerId: 1,
      pointerType: 'mouse',
      button: 0,
      clientX: 60,
      clientY: 38 + 2 + 24 * 2 + 4, // row 2
    });
    overlay.dispatch('pointermove', {
      pointerId: 1,
      pointerType: 'mouse',
      clientX: 60,
      clientY: 38 + 2 + 24 * 2 + 13, // +9px drift still inside row 2
    });
    overlay.dispatch('pointerup', {
      pointerId: 1,
      pointerType: 'mouse',
      clientX: 60,
      clientY: 38 + 2 + 24 * 2 + 13,
    });
    assert.deepEqual(picked, ['theme-3'], 'mouse click with 9px drift must select option');
    assert.equal(overlay.hidden, true, 'overlay must close after mouse selection');

    // Reopen and drag the painted scrollbar track/thumb down to the bottom; must scroll without closing!
    el.dispatch('click', { target: el });
    assert.equal(overlay.hidden, false);
    overlay.dispatch('pointerdown', {
      pointerId: 2,
      pointerType: 'mouse',
      button: 0,
      clientX: 10 + 194, // inside right scrollbar track (trackX = 200 - 10 - 2 = 188)
      clientY: 38 + 20,
    });
    overlay.dispatch('pointermove', {
      pointerId: 2,
      pointerType: 'mouse',
      clientX: 10 + 194,
      clientY: 38 + 230, // drag thumb near bottom
    });
    overlay.dispatch('pointerup', {
      pointerId: 2,
      pointerType: 'mouse',
      clientX: 10 + 194,
      clientY: 38 + 230,
    });
    assert.equal(overlay.hidden, false, 'dragging scrollbar must keep dropdown open');
    // Clicking row 0 now should pick a scrolled-down option (> index 10), not theme-1!
    overlay.dispatch('pointerdown', {
      pointerId: 3,
      pointerType: 'mouse',
      button: 0,
      clientX: 60,
      clientY: 38 + 10,
    });
    overlay.dispatch('pointerup', {
      pointerId: 3,
      pointerType: 'mouse',
      clientX: 60,
      clientY: 38 + 10,
    });
    assert.ok(
      dd.getSelected() >= 10,
      `dragging scrollbar thumb must scroll list (selected index=${dd.getSelected()})`,
    );
    dd.destroy();

    // observeResize must coalesce bursts into a single rAF and cancel on cleanup.
    let triggerRO = null;
    const queued = new Map();
    let nextId = 1;
    globalThis.ResizeObserver = class {
      constructor(cb) {
        triggerRO = cb;
      }
      observe() {}
      disconnect() {
        triggerRO = null;
      }
    };
    globalThis.requestAnimationFrame = (cb) => {
      const id = nextId++;
      queued.set(id, cb);
      return id;
    };
    globalThis.cancelAnimationFrame = (id) => {
      queued.delete(id);
    };

    let paints = 0;
    const stop = observeResize(el, () => {
      paints += 1;
    });
    triggerRO?.();
    triggerRO?.();
    triggerRO?.();
    assert.equal(paints, 0, 'ResizeObserver callback must not paint synchronously');
    assert.equal(queued.size, 1, 'multiple resize callbacks must coalesce into 1 rAF');
    for (const [id, fn] of [...queued.entries()]) {
      queued.delete(id);
      fn();
    }
    assert.equal(paints, 1, 'flushing rAF must paint exactly once');

    triggerRO?.();
    assert.equal(queued.size, 1);
    stop();
    assert.equal(queued.size, 0, 'cleanup must cancel pending rAF');
  } finally {
    globalThis.ResizeObserver = prevRO;
    globalThis.requestAnimationFrame = prevRAF;
    globalThis.cancelAnimationFrame = prevCAF;
    dom.restore();
  }
});

function installModulationDom({ innerWidth = 1280, innerHeight = 720 } = {}) {
  const prev = {
    document: globalThis.document,
    window: globalThis.window,
    devicePixelRatio: globalThis.devicePixelRatio,
    getComputedStyle: globalThis.getComputedStyle,
  };
  const winListeners = { capture: new Map(), bubble: new Map() };
  const makeClassList = (el) => {
    const set = new Set();
    const sync = () => {
      el._className = [...set].join(' ');
    };
    return {
      add(...names) {
        for (const n of names) if (n) set.add(n);
        sync();
      },
      remove(...names) {
        for (const n of names) set.delete(n);
        sync();
      },
      toggle(name, force) {
        const on = force === undefined ? !set.has(name) : Boolean(force);
        if (on) set.add(name);
        else set.delete(name);
        sync();
        return on;
      },
      contains: (name) => set.has(name),
      reset(str) {
        set.clear();
        for (const n of String(str ?? '')
          .split(/\s+/)
          .filter(Boolean))
          set.add(n);
        sync();
      },
    };
  };

  function matchesSimpleSelector(el, sel) {
    const s = sel.trim();
    if (!s) return false;
    if (s.startsWith('.')) return el.classList.contains(s.slice(1));
    if (s === '[data-mod-source]') return Boolean(el.dataset.modSource);
    if (s === '[data-mod-target]') return Boolean(el.dataset.modTarget);
    if (s === '[role="slider"]') return el.getAttribute('role') === 'slider';
    return el.tagName.toLowerCase() === s.toLowerCase();
  }

  function makeRecordingCtx(ops) {
    const stateStack = [];
    let state = {
      strokeStyle: '',
      fillStyle: '',
      lineWidth: 1,
      globalAlpha: 1,
      lineCap: 'butt',
      lineDash: [],
    };
    let pathOps = [];
    return {
      get strokeStyle() {
        return state.strokeStyle;
      },
      set strokeStyle(v) {
        state.strokeStyle = v;
      },
      get fillStyle() {
        return state.fillStyle;
      },
      set fillStyle(v) {
        state.fillStyle = v;
      },
      get lineWidth() {
        return state.lineWidth;
      },
      set lineWidth(v) {
        state.lineWidth = v;
      },
      get globalAlpha() {
        return state.globalAlpha;
      },
      set globalAlpha(v) {
        state.globalAlpha = v;
      },
      get lineCap() {
        return state.lineCap;
      },
      set lineCap(v) {
        state.lineCap = v;
      },
      save() {
        stateStack.push({ ...state, lineDash: [...state.lineDash] });
      },
      restore() {
        state = stateStack.pop() ?? state;
      },
      setTransform() {},
      scale() {},
      clearRect() {
        ops.length = 0;
      },
      fillRect(x, y, w, h) {
        ops.push({
          op: 'fillRect',
          x,
          y,
          w,
          h,
          fillStyle: state.fillStyle,
          globalAlpha: state.globalAlpha,
        });
      },
      strokeRect() {},
      fillText() {},
      beginPath() {
        pathOps = [];
      },
      rect() {},
      roundRect() {},
      arc(cx, cy, r, a0, a1, ccw = false) {
        pathOps.push({ kind: 'arc', cx, cy, r, a0, a1, ccw });
      },
      moveTo(x, y) {
        pathOps.push({ kind: 'moveTo', x, y });
      },
      lineTo(x, y) {
        pathOps.push({ kind: 'lineTo', x, y });
      },
      bezierCurveTo() {},
      translate() {},
      rotate() {},
      closePath() {},
      setLineDash(d) {
        state.lineDash = [...d];
      },
      createLinearGradient: () => ({ addColorStop() {} }),
      createRadialGradient: () => ({ addColorStop() {} }),
      fill() {
        ops.push({
          op: 'fill',
          path: [...pathOps],
          fillStyle: state.fillStyle,
          globalAlpha: state.globalAlpha,
        });
      },
      stroke() {
        ops.push({
          op: 'stroke',
          path: [...pathOps],
          strokeStyle: state.strokeStyle,
          lineWidth: state.lineWidth,
          globalAlpha: state.globalAlpha,
          lineDash: [...state.lineDash],
        });
      },
      clip() {},
      measureText: (t) => ({ width: String(t).length * 7 }),
    };
  }

  const doc = {
    activeElement: null,
    documentElement: null,
    body: null,
    defaultView: null,
    createElement(tag) {
      const listeners = { capture: new Map(), bubble: new Map() };
      const attrs = new Map();
      const styleMap = {};
      const canvasOps = [];
      const canvasCtx = makeRecordingCtx(canvasOps);
      const el = {
        tagName: tag.toUpperCase(),
        ownerDocument: doc,
        parentElement: null,
        parentNode: null,
        children: [],
        dataset: {},
        textContent: '',
        title: '',
        hidden: false,
        disabled: false,
        tabIndex: 0,
        clientWidth: 80,
        clientHeight: 80,
        isConnected: true,
        _className: '',
        _canvasOps: canvasOps,
        style: new Proxy(styleMap, {
          set(target, prop, value) {
            target[prop] = value;
            return true;
          },
          get(target, prop) {
            if (prop === 'setProperty') {
              return (k, v) => {
                target[k] = String(v);
              };
            }
            if (prop === 'getPropertyValue') {
              return (k) => target[k] ?? '';
            }
            if (prop === 'removeProperty') {
              return (k) => {
                delete target[k];
              };
            }
            return target[prop] ?? '';
          },
        }),
        get className() {
          return this._className;
        },
        set className(v) {
          this.classList.reset(v);
        },
        get childNodes() {
          return this.children;
        },
        setAttribute(k, v) {
          attrs.set(k, String(v));
        },
        getAttribute(k) {
          return attrs.has(k) ? attrs.get(k) : null;
        },
        hasAttribute(k) {
          return attrs.has(k);
        },
        removeAttribute(k) {
          attrs.delete(k);
        },
        addEventListener(type, fn, opts) {
          const cap = typeof opts === 'boolean' ? opts : Boolean(opts?.capture);
          const bag = cap ? listeners.capture : listeners.bubble;
          if (!bag.has(type)) bag.set(type, []);
          bag.get(type).push(fn);
        },
        removeEventListener(type, fn, opts) {
          const cap = typeof opts === 'boolean' ? opts : Boolean(opts?.capture);
          const bag = cap ? listeners.capture : listeners.bubble;
          const list = bag.get(type);
          if (!list) return;
          const idx = list.indexOf(fn);
          if (idx >= 0) list.splice(idx, 1);
        },
        dispatch(type, event = {}) {
          let stopped = false;
          const ev = {
            type,
            preventDefault() {},
            stopPropagation() {
              stopped = true;
            },
            ...event,
            target: event.target ?? this,
          };
          for (const fn of [...(listeners.capture.get(type) ?? [])]) {
            if (stopped) break;
            fn(ev);
          }
          if (!stopped) {
            for (const fn of [...(listeners.bubble.get(type) ?? [])]) {
              if (stopped) break;
              fn(ev);
            }
          }
          return ev;
        },
        listenerCount(type) {
          return (
            (listeners.capture.get(type)?.length ?? 0) + (listeners.bubble.get(type)?.length ?? 0)
          );
        },
        click() {
          if (!this.disabled) this.dispatch('click');
        },
        focus() {
          doc.activeElement = this;
        },
        select() {},
        appendChild(child) {
          if (!child) return child;
          child.parentElement = this;
          child.parentNode = this;
          child.isConnected = true;
          this.children.push(child);
          return child;
        },
        append(...nodes) {
          for (const n of nodes) this.appendChild(n);
        },
        replaceChildren(...nodes) {
          for (const c of this.children) {
            c.parentElement = null;
            c.parentNode = null;
            c.isConnected = false;
          }
          this.children = [];
          this.append(...nodes);
        },
        remove() {
          const parent = this.parentElement ?? this.parentNode;
          if (!parent) return;
          const idx = parent.children.indexOf(this);
          if (idx >= 0) parent.children.splice(idx, 1);
          this.parentElement = null;
          this.parentNode = null;
          this.isConnected = false;
        },
        contains(target) {
          return target === this || this.children.some((c) => c.contains?.(target));
        },
        closest(selector) {
          const parts = selector.split(',').map((s) => s.trim());
          let cur = this;
          while (cur) {
            if (parts.some((p) => matchesSimpleSelector(cur, p))) return cur;
            cur = cur.parentElement;
          }
          return null;
        },
        querySelectorAll(selector) {
          const out = [];
          const parts = selector.split(',').map((s) => s.trim());
          const walk = (node) => {
            for (const c of node.children) {
              if (parts.some((p) => matchesSimpleSelector(c, p))) out.push(c);
              walk(c);
            }
          };
          walk(this);
          return out;
        },
        getBoundingClientRect: () => ({
          left: 0,
          top: 0,
          right: 80,
          bottom: 80,
          width: 80,
          height: 80,
        }),
        getContext: () => canvasCtx,
      };
      el.classList = makeClassList(el);
      return el;
    },
  };

  const win = {
    innerWidth,
    innerHeight,
    devicePixelRatio: 1,
    addEventListener(type, fn, opts) {
      const cap = typeof opts === 'boolean' ? opts : Boolean(opts?.capture);
      const bag = cap ? winListeners.capture : winListeners.bubble;
      if (!bag.has(type)) bag.set(type, []);
      bag.get(type).push(fn);
    },
    removeEventListener(type, fn, opts) {
      const cap = typeof opts === 'boolean' ? opts : Boolean(opts?.capture);
      const bag = cap ? winListeners.capture : winListeners.bubble;
      const list = bag.get(type);
      if (!list) return;
      const idx = list.indexOf(fn);
      if (idx >= 0) list.splice(idx, 1);
    },
    dispatch(type, event = {}) {
      let stopped = false;
      const ev = {
        type,
        preventDefault() {},
        stopPropagation() {
          stopped = true;
        },
        ...event,
      };
      for (const fn of [...(winListeners.capture.get(type) ?? [])]) {
        if (stopped) break;
        fn(ev);
      }
      if (!stopped) {
        for (const fn of [...(winListeners.bubble.get(type) ?? [])]) {
          if (stopped) break;
          fn(ev);
        }
      }
      return ev;
    },
    listenerCount(type) {
      return (
        (winListeners.capture.get(type)?.length ?? 0) + (winListeners.bubble.get(type)?.length ?? 0)
      );
    },
  };

  doc.defaultView = win;
  doc.documentElement = doc.createElement('html');
  doc.body = doc.createElement('body');
  doc.documentElement.appendChild(doc.body);

  globalThis.document = doc;
  globalThis.window = win;
  globalThis.devicePixelRatio = 1;
  globalThis.getComputedStyle = (el) => ({
    getPropertyValue(name) {
      let cur = el;
      while (cur) {
        const v = cur.style?.getPropertyValue?.(name);
        if (v) return v;
        cur = cur.parentElement;
      }
      return doc.documentElement.style.getPropertyValue(name) || '';
    },
  });

  return {
    doc,
    win,
    createElement: (tag) => doc.createElement(tag),
    restore() {
      closeContextMenu(doc);
      Object.assign(globalThis, prev);
    },
  };
}

test('PC-017 Layer 2: mountPieDial paints unipolar/bipolar/stereo/aux/bypassed states, handles gestures, and cleans up on destroy', async () => {
  const dom = installModulationDom();
  const prevRO = globalThis.ResizeObserver;
  let roCount = 0;
  const roCallbacks = [];
  globalThis.ResizeObserver = class {
    constructor(cb) {
      this._cb = cb;
      roCount += 1;
      roCallbacks.push(cb);
    }
    observe() {}
    disconnect() {
      roCount -= 1;
      const idx = roCallbacks.indexOf(this._cb);
      if (idx >= 0) roCallbacks.splice(idx, 1);
    }
  };

  try {
    const root = dom.createElement('div');
    dom.doc.body.appendChild(root);
    applyTheme(root, 'manifold-slate');
    const slate = THEME_PRESETS['manifold-slate'];

    const host = dom.createElement('div');
    root.appendChild(host);

    const changes = [];
    let bypasses = 0;
    let removes = 0;
    const dial = mountPieDial(host, {
      size: 24,
      value: 0.5,
      defaultValue: 0,
      ariaLabel: 'LFO 1 to Cutoff',
      contextMenu: () => ({
        title: 'Route Menu',
        items: [{ kind: 'action', label: 'Disconnect', onSelect: () => {} }],
      }),
      onChange: (v, meta) => changes.push({ v, meta }),
      onToggleBypass: () => {
        bypasses += 1;
      },
    });

    assert.equal(host.classList.contains('mf-pie-dial'), true);
    assert.equal(host.getAttribute('role'), 'slider');
    assert.equal(host.getAttribute('aria-label'), 'LFO 1 to Cutoff');
    assert.equal(roCount, 1, 'mountPieDial must observe resize via observeResize');

    const canvas = host.children[0];
    const ops = () => canvas._canvasOps;

    // 1. Unipolar positive wedge: clockwise from -PI/2 by +PI
    let wedge = ops().find((o) => o.op === 'fill' && o.fillStyle === slate.accentAlt);
    assert.ok(wedge, 'unipolar wedge should resolve default --mf-mod token');
    let arc = wedge.path.find((p) => p.kind === 'arc');
    assert.equal(arc.ccw, false);
    assert.ok(Math.abs(arc.a0 - -Math.PI * 0.5) < 1e-4);
    assert.ok(Math.abs(arc.a1 - Math.PI * 0.5) < 1e-4);

    // 2. Unipolar negative wedge: counter-clockwise
    dial.setValue(-0.5, false);
    wedge = ops().find((o) => o.op === 'fill' && o.fillStyle === slate.accentAlt);
    arc = wedge.path.find((p) => p.kind === 'arc');
    assert.equal(arc.ccw, true);

    // 3. Bipolar symmetric wedge centered at 12 o'clock
    dial.setBipolar(true);
    wedge = ops().find((o) => o.op === 'fill' && o.fillStyle === slate.accentAlt);
    arc = wedge.path.find((p) => p.kind === 'arc');
    assert.equal(arc.ccw, false);
    assert.ok(Math.abs(arc.a0 - (-Math.PI * 0.5 - Math.PI * 0.5)) < 1e-4);
    assert.ok(Math.abs(arc.a1 - (-Math.PI * 0.5 + Math.PI * 0.5)) < 1e-4);

    // 4. Stereo split line + aux dashed ring + bypassed diagonal slash
    dial.setStereo(true);
    dial.setAuxColour('amber');
    const auxRing = ops().find(
      (o) =>
        o.op === 'stroke' &&
        o.lineDash.length === 2 &&
        o.strokeStyle === slate.palette.amber.colour,
    );
    assert.ok(auxRing, 'auxColour should render dashed outer halo ring');
    const stereoSplit = ops().find(
      (o) =>
        o.op === 'stroke' &&
        o.strokeStyle === slate.surfaces.well &&
        o.path.some((p) => p.kind === 'lineTo'),
    );
    assert.ok(stereoSplit, 'stereo mode should draw vertical center split line');

    dial.setBypassed(true);
    const slash = ops().find((o) => o.op === 'stroke' && o.strokeStyle === slate.status.err);
    assert.ok(slash, 'bypassed state should draw diagonal slash using --mf-err token');
    dial.setBypassed(false);

    // 5. Pointer vertical drag (+ Shift fine precision)
    dial.setValue(0, false);
    host.dispatch('pointerdown', { button: 0, pointerId: 1, clientX: 10, clientY: 100 });
    host.dispatch('pointermove', { pointerId: 1, clientX: 10, clientY: 40 }); // dy = +60 -> +0.5
    host.dispatch('pointerup', { pointerId: 1, clientX: 10, clientY: 40 });
    assert.ok(Math.abs(dial.getValue() - 0.5) < 1e-3);
    assert.equal(changes.at(-1).meta.dragging, true);

    // Middle-click toggles bypass
    host.dispatch('pointerdown', { button: 1, pointerId: 2, clientX: 10, clientY: 10 });
    assert.equal(bypasses, 1);

    // Keyboard navigation & double-click reset
    host.dispatch('keydown', { key: 'ArrowUp' });
    assert.ok(Math.abs(dial.getValue() - 0.55) < 1e-3);
    host.dispatch('keydown', { key: 'ArrowDown', shiftKey: true });
    assert.ok(Math.abs(dial.getValue() - 0.54) < 1e-3);
    host.dispatch('dblclick');
    assert.equal(dial.getValue(), 0, 'double-click without onRemove resets to defaultValue');

    // Right-click opens context menu
    host.dispatch('contextmenu', { clientX: 40, clientY: 50 });
    assert.ok(
      dom.doc.body.children.some((c) => c.classList.contains('mf-ctx-menu')),
      'right-clicking pie dial should open context menu',
    );
    closeContextMenu(dom.doc);

    // Theme switch repaints with new theme tokens
    applyTheme(root, 'phosphor');
    assert.ok(
      ops().some((o) => o.op === 'stroke' && o.strokeStyle === THEME_PRESETS.phosphor.accentAlt),
      'theme change should repaint pie dial with new theme tokens',
    );
    applyTheme(root, 'manifold-slate');

    // destroy() removes ALL listeners and disconnects ResizeObserver
    dial.destroy();
    assert.equal(roCount, 0, 'destroy() must disconnect ResizeObserver');
    for (const ev of [
      'pointerdown',
      'pointermove',
      'pointerup',
      'pointercancel',
      'lostpointercapture',
      'pointerenter',
      'pointerleave',
      'dblclick',
      'wheel',
      'keydown',
      'contextmenu',
    ]) {
      assert.equal(host.listenerCount(ev), 0, `destroy() must remove ${ev} listener`);
    }

    // Remount with onRemove verifies dblclick & Delete invoke onRemove cleanly
    const dial2 = mountPieDial(host, {
      size: 20,
      value: 0.4,
      onRemove: () => {
        removes += 1;
      },
    });
    host.dispatch('dblclick');
    host.dispatch('keydown', { key: 'Delete' });
    assert.equal(removes, 2);
    dial2.destroy();

    // Audit: zero hardcoded hex colours in pie-dial.js, mod-session.js, pie-mod-overlay.js
    for (const file of ['pie-dial.js', 'mod-session.js', 'pie-mod-overlay.js']) {
      const src = await readFile(join(REPO_ROOT, 'packages/manifold/ui', file), 'utf8');
      assert.equal(
        /#[0-9a-fA-F]{3,8}\b/.test(src),
        false,
        `${file} must not hardcode raw hex colours`,
      );
    }
  } finally {
    globalThis.ResizeObserver = prevRO;
    dom.restore();
  }
});

test('PC-017 Layer 2: createModulationSession handles drag threshold, hover audition, pie scrub, click-lock, aux patching, tab auto-switch, Escape cancel, and destroy', async () => {
  const dom = installModulationDom();
  try {
    const routes = [{ sourceId: 'lfo1', targetId: 'cutoff', amount: 0.4, bipolar: false }];
    const previews = [];
    const reverts = [];
    const commits = [];
    const auxLinks = [];

    const session = createModulationSession({
      window: dom.win,
      dragThreshold: 6,
      hoverCloseDelayMs: 25,
      getRoutes: () => routes,
      getTargetNorm: (id) => (id === 'highKnob' ? 0.9 : 0.4),
      isSourceBipolar: (id) => id === 'lfo2',
      canConnect: (_s, t) => t !== 'blocked',
      previewRoute: (p) => previews.push({ ...p }),
      revertPreview: (src, prev) => reverts.push({ src, prev }),
      commitPreview: (c) => {
        commits.push({ ...c });
        routes.push({ ...c, enabled: true });
      },
      connectAux: (auxSrc, route) => auxLinks.push({ auxSrc, route }),
    });

    const srcEl = dom.createElement('div');
    const src2El = dom.createElement('div');
    const tgtEl = dom.createElement('div');
    const auxEl = dom.createElement('div');
    const tabEl = dom.createElement('div');
    const outsideEl = dom.createElement('div');

    tgtEl.getBoundingClientRect = () => ({
      left: 100,
      top: 100,
      right: 160,
      bottom: 160,
      width: 60,
      height: 60,
    });
    auxEl.getBoundingClientRect = () => ({
      left: 200,
      top: 100,
      right: 224,
      bottom: 124,
      width: 24,
      height: 24,
    });
    tabEl.getBoundingClientRect = () => ({
      left: 300,
      top: 10,
      right: 380,
      bottom: 36,
      width: 80,
      height: 26,
    });

    session.attachSource(srcEl, 'lfo1');
    session.attachSource(src2El, 'lfo2');
    session.attachTarget(tgtEl, 'res');
    session.attachAuxTarget(auxEl, routes[0]);
    let tabSwitched = 0;
    session.attachTabSwitch(
      tabEl,
      () => {
        tabSwitched += 1;
      },
      20,
    );

    // 1. Click-lock: short move below threshold does NOT start drag; click locks source
    srcEl.dispatch('pointerdown', { button: 0, clientX: 10, clientY: 10 });
    dom.win.dispatch('pointermove', { clientX: 12, clientY: 12 });
    assert.equal(session.getSnapshot().drag, null, 'movement below threshold must not start drag');
    dom.win.dispatch('pointerup');
    srcEl.dispatch('click');
    assert.equal(session.getSnapshot().selectedSourceId, 'lfo1', 'click locks source');

    // Escape clears click-lock when idle
    dom.win.dispatch('keydown', { key: 'Escape' });
    assert.equal(session.getSnapshot().selectedSourceId, null, 'Escape clears click-lock');

    // Click outside also clears click-lock
    srcEl.dispatch('click');
    assert.equal(session.getSnapshot().selectedSourceId, 'lfo1');
    dom.win.dispatch('pointerdown', { target: outsideEl });
    assert.equal(session.getSnapshot().selectedSourceId, null);

    // 2. Drag-to-patch lifecycle: hover audition -> wheel scrub -> Alt bipolar -> leave reverts -> re-enter commits
    srcEl.dispatch('pointerdown', { button: 0, clientX: 10, clientY: 10 });
    dom.win.dispatch('pointermove', { clientX: 120, clientY: 120 }); // inside tgtEl
    assert.equal(session.getSnapshot().drag?.active, true);
    assert.equal(session.getSnapshot().drag?.hoverTargetId, 'res');
    assert.equal(previews.length, 1, 'entering target triggers live hover preview');
    const initialAmt = previews[0].amount;
    assert.ok(initialAmt > 0.25, 'smart headroom depth is positive for norm=0.4');

    // Wheel scrubs preview depth mid-drag
    dom.win.dispatch('wheel', { deltaY: -100 });
    assert.ok(Math.abs(session.getSnapshot().drag.preview.amount - (initialAmt + 0.05)) < 1e-4);

    // Alt keydown toggles bipolar on new preview
    dom.win.dispatch('keydown', { key: 'Alt' });
    assert.equal(session.getSnapshot().drag.preview.bipolar, true);

    // Leaving target reverts preview
    dom.win.dispatch('pointermove', { clientX: 20, clientY: 20 });
    assert.equal(reverts.length, 1, 'leaving target reverts preview');
    assert.equal(session.getSnapshot().drag.hoverTargetId, null);

    // Re-enter and drop commits preview
    dom.win.dispatch('pointermove', { clientX: 130, clientY: 130 });
    dom.win.dispatch('pointerup');
    assert.equal(commits.length, 1);
    assert.equal(commits[0].sourceId, 'lfo1');
    assert.equal(commits[0].targetId, 'res');
    assert.equal(session.getSnapshot().drag, null);

    // Suppressed click right after drag must NOT toggle click-lock
    srcEl.dispatch('click');
    assert.equal(session.getSnapshot().selectedSourceId, null);

    // 3. Escape cancels active drag and reverts preview
    src2El.dispatch('pointerdown', { button: 0, clientX: 10, clientY: 10 });
    dom.win.dispatch('pointermove', { clientX: 130, clientY: 130 });
    assert.equal(session.getSnapshot().drag?.hoverTargetId, 'res');
    const revertsBeforeEsc = reverts.length;
    dom.win.dispatch('keydown', { key: 'Escape' });
    assert.equal(session.getSnapshot().drag, null, 'Escape cancels active drag');
    assert.equal(reverts.length, revertsBeforeEsc + 1, 'Escape reverts active preview');

    // 4. Aux patching: dragging lfo2 onto lfo1->cutoff aux target links aux
    src2El.dispatch('pointerdown', { button: 0, clientX: 10, clientY: 10 });
    dom.win.dispatch('pointermove', { clientX: 210, clientY: 110 }); // inside auxEl
    assert.equal(session.getSnapshot().drag?.hoverAuxRoute?.sourceId, 'lfo1');
    dom.win.dispatch('pointerup');
    assert.equal(auxLinks.length, 1);
    assert.equal(auxLinks[0].auxSrc, 'lfo2');
    assert.equal(auxLinks[0].route.targetId, 'cutoff');

    // 5. Tab auto-switch during drag
    srcEl.dispatch('pointerdown', { button: 0, clientX: 10, clientY: 10 });
    dom.win.dispatch('pointermove', { clientX: 330, clientY: 20 }); // inside tabEl
    await new Promise((r) => setTimeout(r, 45));
    assert.equal(tabSwitched, 1, 'holding drag over tab switcher activates tab');

    // 6. Pie scrubbing prevents hover-close timeout
    dom.win.dispatch('pointerup');
    tgtEl.dispatch('pointerenter');
    assert.equal(session.getSnapshot().hoveredTargetId, 'res');
    session.setScrubbingRoute({
      sourceId: 'lfo1',
      targetId: 'res',
      amount: 0.6,
      clientX: 50,
      clientY: 50,
    });
    tgtEl.dispatch('pointerleave');
    await new Promise((r) => setTimeout(r, 45));
    assert.equal(session.getSnapshot().hoveredTargetId, 'res', 'scrubbing holds hover open');
    session.setScrubbingRoute(null);
    session.releaseHover(15);
    await new Promise((r) => setTimeout(r, 35));
    assert.equal(session.getSnapshot().hoveredTargetId, null, 'hover closes after grace delay');

    // 7. destroy() cancels an active drag and removes all window & element listeners
    srcEl.dispatch('pointerdown', { button: 0, clientX: 10, clientY: 10 });
    dom.win.dispatch('pointermove', { clientX: 130, clientY: 130 });
    const revertsBeforeDestroy = reverts.length;
    session.destroy();
    assert.equal(
      reverts.length,
      revertsBeforeDestroy + 1,
      'destroy() reverts in-flight drag preview',
    );
    assert.equal(dom.win.listenerCount('keydown'), 0);
    assert.equal(dom.win.listenerCount('pointerdown'), 0);
    assert.equal(dom.win.listenerCount('pointermove'), 0);
    assert.equal(srcEl.listenerCount('pointerdown'), 0);
    assert.equal(tgtEl.listenerCount('pointerenter'), 0);
  } finally {
    dom.restore();
  }
});

test('PC-017 Layer 3: attachPieModOverlay wires pie badges, context menus, and setModulationRange/setModulation across knob/slider/fader and cleans up on destroy', () => {
  const dom = installModulationDom();
  try {
    const root = dom.createElement('div');
    dom.doc.body.appendChild(root);
    applyTheme(root, 'manifold-slate');

    const sources = [
      { id: 'lfo1', label: 'LFO 1', short: 'L1', colour: 'var(--mf-cyan)' },
      { id: 'env1', label: 'Env 1', short: 'E1', colour: 'var(--mf-amber)' },
    ];
    const targets = [
      { id: 'cutoff', label: 'Cutoff', min: 20, max: 20000, def: 1000, scale: 'log', stereo: true },
      { id: 'morph', label: 'Morph', min: 0, max: 1, def: 0.5, scale: 'linear', stereo: false },
      { id: 'gain', label: 'Gain', min: 0, max: 1, def: 0.5, scale: 'linear', stereo: true },
    ];
    const routes = [
      {
        sourceId: 'lfo1',
        targetId: 'cutoff',
        amount: 0.4,
        bipolar: false,
        stereo: true,
        enabled: true,
      },
      {
        sourceId: 'lfo1',
        targetId: 'morph',
        amount: 0.3,
        bipolar: true,
        stereo: false,
        enabled: true,
      },
      {
        sourceId: 'lfo1',
        targetId: 'gain',
        amount: -0.25,
        bipolar: false,
        stereo: false,
        enabled: true,
      },
    ];

    const rangeCalls = { cutoff: [], morph: [], gain: [] };
    const modCalls = { cutoff: [], morph: [], gain: [] };

    const knobEl = dom.createElement('div');
    const sliderEl = dom.createElement('div');
    const faderEl = dom.createElement('div');
    knobEl.getBoundingClientRect = () => ({
      left: 20,
      top: 20,
      right: 86,
      bottom: 96,
      width: 66,
      height: 76,
    });
    sliderEl.getBoundingClientRect = () => ({
      left: 120,
      top: 20,
      right: 280,
      bottom: 44,
      width: 160,
      height: 24,
    });
    faderEl.getBoundingClientRect = () => ({
      left: 320,
      top: 20,
      right: 388,
      bottom: 260,
      width: 68,
      height: 240,
    });
    root.append(knobEl, sliderEl, faderEl);

    const knob = mountKnob(knobEl, { label: 'Cutoff', min: 20, max: 20000, value: 1000 });
    const slider = mountCompactSlider(sliderEl, { label: 'Morph', min: 0, max: 1, value: 0.5 });
    const fader = mountFader(faderEl, { label: 'Gain', min: 0, max: 1, value: 0.5 });

    const wrapControl = (id, ctrl) => ({
      setModulationRange(lo, hi, col) {
        rangeCalls[id].push({ lo, hi, col });
        ctrl.setModulationRange(lo, hi, col);
      },
      setModulation(input, col) {
        modCalls[id].push({ input, col });
        ctrl.setModulation(input, col);
      },
    });

    const adapter = {
      getSources: () => sources,
      getTargets: () => targets,
      getRoutes: () => routes,
      getTargetNorm: (id) => (id === 'cutoff' ? 0.566 : 0.5),
      getTargetValue: (id) => (id === 'cutoff' ? 1000 : 0.5),
      setRouteDepth(src, tgt, amt) {
        const r = routes.find((x) => x.sourceId === src && x.targetId === tgt);
        if (r) r.amount = amt;
        overlay.session.notifyRoutesChanged();
      },
      updateRoute(src, tgt, patch) {
        const r = routes.find((x) => x.sourceId === src && x.targetId === tgt);
        if (r) Object.assign(r, patch);
        overlay.session.notifyRoutesChanged();
      },
      toggleRouteBypass(src, tgt) {
        const r = routes.find((x) => x.sourceId === src && x.targetId === tgt);
        if (r) r.enabled = r.enabled === false;
        overlay.session.notifyRoutesChanged();
      },
      removeRoute(src, tgt) {
        const idx = routes.findIndex((x) => x.sourceId === src && x.targetId === tgt);
        if (idx >= 0) routes.splice(idx, 1);
        overlay.session.notifyRoutesChanged();
      },
      commitPreview(route) {
        routes.push({ ...route, enabled: true });
        overlay.session.notifyRoutesChanged();
      },
    };

    const overlay = attachPieModOverlay({
      adapter,
      pieSize: 22,
      document: dom.doc,
      window: dom.win,
      mountTarget: dom.doc.body,
    });

    overlay.registerTarget('cutoff', knobEl, wrapControl('cutoff', knob));
    overlay.registerTarget('morph', sliderEl, wrapControl('morph', slider));
    overlay.registerTarget('gain', faderEl, wrapControl('gain', fader));

    const stripEl = dom.createElement('div');
    root.appendChild(stripEl);
    overlay.registerEmbeddedStrip('lfo1', stripEl);

    // Presence dots rendered on all 3 control types (with stereo class on cutoff)
    for (const el of [knobEl, sliderEl, faderEl]) {
      const dots = el.querySelectorAll('.mf-mod-dot');
      assert.equal(dots.length, 1, 'each modulated control should show 1 presence dot');
    }
    assert.equal(knobEl.querySelectorAll('.mf-mod-dot')[0].classList.contains('is-stereo'), true);
    assert.equal(
      stripEl.querySelectorAll('.mf-mod-mini-pie').length,
      3,
      'embedded strip shows 3 mini pies',
    );

    // Selecting source mounts floating pie badges on all 3 targets AND syncs setModulationRange across knob/slider/fader
    overlay.session.setSelectedSource('lfo1');
    const pieLayer = dom.doc.body.children.find((c) => c.classList.contains('mf-mod-pie-layer'));
    assert.ok(pieLayer, 'floating pie layer must be mounted');
    assert.equal(pieLayer.children.length, 3, '3 floating pie dials mounted for lfo1 routes');

    const lastKnobRange = rangeCalls.cutoff.at(-1);
    const lastSliderRange = rangeCalls.morph.at(-1);
    const lastFaderRange = rangeCalls.gain.at(-1);
    assert.ok(lastKnobRange.hi > lastKnobRange.lo, 'knob range arc synced (log scale)');
    assert.ok(
      Math.abs(lastSliderRange.lo - 0.2) < 1e-4 && Math.abs(lastSliderRange.hi - 0.8) < 1e-4,
      'slider bipolar range synced',
    );
    assert.ok(
      Math.abs(lastFaderRange.lo - 0.25) < 1e-4 && Math.abs(lastFaderRange.hi - 0.5) < 1e-4,
      'fader negative range synced',
    );

    // Live stereo setModulation forwarding
    overlay.setTargetModulation('cutoff', [0.2, -0.15]);
    assert.deepEqual(modCalls.cutoff.at(-1).input, [0.2, -0.15]);

    // Context menu on target cell opens & toggles a new source chip
    knobEl.dispatch('contextmenu', { clientX: 40, clientY: 40 });
    const ctxMenu = dom.doc.body.children.find((c) => c.classList.contains('mf-ctx-menu'));
    assert.ok(ctxMenu, 'right-clicking target opens context menu');
    const envChip = ctxMenu
      .querySelectorAll('.mf-ctx-chip')
      .find((b) => b.textContent.includes('E1'));
    assert.ok(envChip, 'context menu includes available source chip');
    envChip.click();
    assert.ok(
      routes.some((r) => r.sourceId === 'env1' && r.targetId === 'cutoff'),
      'clicking source chip commits new route',
    );
    closeContextMenu(dom.doc);

    // Context menu on floating pie opens, toggles bipolar, and disconnects route cleanly
    const cutoffPie = pieLayer.children.find((c) => c.dataset.modPieTarget === 'cutoff');
    cutoffPie.dispatch('contextmenu', { clientX: 80, clientY: 30 });
    const pieMenu = dom.doc.body.children.find((c) => c.classList.contains('mf-ctx-menu'));
    assert.ok(pieMenu, 'right-clicking pie dial opens route context menu');
    const itemText = (node) =>
      `${node.textContent ?? ''}${node.children.map((ch) => itemText(ch)).join('')}`;
    const bipolarToggle = pieMenu
      .querySelectorAll('.mf-ctx-item')
      .find((b) => itemText(b).includes('Bipolar'));
    assert.ok(bipolarToggle, 'route menu exposes Bipolar toggle');
    bipolarToggle.click();
    assert.equal(
      routes.find((r) => r.sourceId === 'lfo1' && r.targetId === 'cutoff')?.bipolar,
      true,
      'clicking Bipolar toggle updates route',
    );
    const disconnectBtn = pieMenu
      .querySelectorAll('.mf-ctx-item')
      .find((b) => itemText(b).includes('Disconnect'));
    assert.ok(disconnectBtn, 'route menu exposes Disconnect action');
    disconnectBtn.click();
    assert.equal(
      routes.some((r) => r.sourceId === 'lfo1' && r.targetId === 'cutoff'),
      false,
      'clicking Disconnect removes route',
    );

    // Mono target route menu disables Stereo L/R toggle
    const morphMenuHandle = overlay.openRouteContextMenu(
      routes.find((r) => r.targetId === 'morph'),
      { x: 100, y: 100 },
    );
    const stereoToggle = morphMenuHandle.element
      .querySelectorAll('.mf-ctx-item')
      .find((b) => itemText(b).includes('Stereo L/R'));
    assert.ok(stereoToggle);
    assert.equal(stereoToggle.disabled, true, 'mono target disables stereo split toggle');
    morphMenuHandle.close();

    // destroy() cleans up overlay elements, ranges, classes, embedded strips, and listeners
    overlay.destroy();
    assert.equal(
      dom.doc.body.children.some((c) => c.classList.contains('mf-mod-pie-layer')),
      false,
      'destroy() removes pie layer',
    );
    assert.equal(
      dom.doc.body.children.some((c) => c.classList.contains('mf-mod-cursor-ring')),
      false,
      'destroy() removes cursor ring',
    );
    assert.equal(
      dom.doc.body.children.some((c) => c.classList.contains('mf-mod-scrub-hud')),
      false,
      'destroy() removes scrub HUD',
    );
    assert.equal(knobEl.classList.contains('mf-mod-target'), false);
    assert.equal(knobEl.querySelectorAll('.mf-mod-presence-dots').length, 0);
    assert.equal(rangeCalls.morph.at(-1).lo, null, 'destroy() clears setModulationRange');
    assert.equal(modCalls.cutoff.at(-1).input, null, 'destroy() clears setModulation');
    assert.equal(stripEl.children.length, 0, 'destroy() clears embedded strip');
    assert.equal(dom.win.listenerCount('resize'), 0);
    assert.equal(dom.win.listenerCount('scroll'), 0);

    knob.destroy();
    slider.destroy();
    fader.destroy();
  } finally {
    dom.restore();
  }
});

test('PC-025: NODE_RESOURCE.STEREO_PCM JSDoc accurately specifies interleaved stereo PCM', async () => {
  const jsSrc = await readFile(join(REPO_ROOT, 'packages/manifold/wasm-bridge.js'), 'utf8');
  const dtsSrc = await readFile(join(REPO_ROOT, 'packages/manifold/wasm-bridge.d.ts'), 'utf8');
  assert.match(
    jsSrc,
    /Interleaved stereo PCM `\[L0, R0, L1, R1, \.\.\.\]`[\s\S]{0,80}STEREO_PCM:\s*1/,
  );
  assert.match(
    dtsSrc,
    /Interleaved stereo PCM `\[L0, R0, L1, R1, \.\.\.\]`[\s\S]{0,80}STEREO_PCM:\s*1/,
  );
  assert.equal(/Planar stereo PCM[\s\S]{0,80}STEREO_PCM/.test(jsSrc), false);
});

function editorControl(slot, label) {
  const root = slot.children.find((el) => el.getAttribute('role') === 'group');
  const controls = root.children.flatMap((node) => [node, ...node.children]);
  const control = controls.find(
    (node) =>
      node.getAttribute('aria-label') === label ||
      (node.tagName === 'BUTTON' && node.textContent === label) ||
      node.getAttribute('role') === label,
  );
  assert.ok(control, `missing editor control ${label}`);
  return control;
}

test('MSEG numeric editor validates a whole point, follows the canvas and preserves live drafts', () => {
  const dom = installMiniDom();
  try {
    const el = dom.createElement('div');
    const editor = dom.createElement('div');
    const sibling = dom.createElement('p');
    editor.append(sibling);
    const edits = [];
    const mseg = mountMseg(el, {
      editor,
      grid: 8,
      snap: true,
      loopStart: 1,
      loopEnd: 2,
      points: [
        { x: 0, y: 0 },
        { x: 0.5, y: 1 },
        { x: 1, y: 0 },
      ],
      onChange: (points) => edits.push(points),
    });
    const picker = editorControl(editor, 'Point');
    const x = editorControl(editor, 'Time');
    const y = editorControl(editor, 'Level');
    const curve = editorControl(editor, 'Incoming curve');
    const apply = editorControl(editor, 'Apply point');
    const add = editorControl(editor, 'Add point');
    const remove = editorControl(editor, 'Remove point');
    const status = editorControl(editor, 'status');
    assert.equal(status.getAttribute('aria-live'), 'polite');
    assert.ok(x.disabled && curve.disabled && remove.disabled);
    picker.value = '1';
    picker.dispatch('change');
    assert.equal(x.disabled, false);
    x.value = '0.62';
    y.value = '0.25';
    curve.value = '';
    apply.click();
    assert.equal(edits.length, 0);
    assert.match(status.textContent, /numeric/);
    curve.value = '-0.75';
    x.value = '0.99'; // Snaps onto the right endpoint.
    apply.click();
    assert.match(status.textContent, /between/);
    assert.equal(edits.length, 0);
    x.value = '0.62';
    mseg.setPlayhead(0.6);
    mseg.setWaveform([0.4, 0.6]);
    assert.equal(y.value, '0.25');
    y.dispatch('keydown', { key: 'Enter' });
    assert.equal(edits.length, 1);
    assert.deepEqual(edits[0][1], { x: 0.625, y: 0.25, curve: -0.75 });
    assert.equal(mseg.toResourceData().data[2], 0.75);
    assert.equal(x.value, '0.625');
    edits[0][1].y = 9;
    assert.equal(mseg.getPoints()[1].y, 0.25);
    apply.click();
    assert.equal(edits.length, 1);
    y.value = '0.75';
    y.dispatch('keydown', { key: 'Escape' });
    assert.equal(y.value, '0.25');
    el.dispatch('keydown', { key: '[' });
    assert.equal(picker.value, '0');
    add.click();
    assert.equal(edits.length, 2);
    assert.equal(picker.children.length, 4);
    assert.equal(picker.value, '1');
    assert.deepEqual([...mseg.toResourceData().meta], [3, 2, 3]);
    remove.click();
    assert.deepEqual([...mseg.toResourceData().meta], [2, 1, 2]);
    assert.equal(edits.length, 3);
    mseg.setPoints(Array.from({ length: 16 }, (_, i) => ({ x: i / 15, y: i / 15 })));
    assert.equal(add.disabled, true);
    assert.equal(picker.children.length, 16);
    assert.equal(edits.length, 3);
    mseg.flipVertical();
    assert.equal(Number(y.value), 1 - 1 / 15);
    assert.equal(edits.length, 4);
    mseg.destroy();
    assert.deepEqual(editor.children, [sibling]);
    y.value = '0.8';
    apply.click();
    el.dispatch('keydown', { key: 'ArrowDown' });
    assert.equal(edits.length, 4);
  } finally {
    dom.restore();
  }
});

test('patch pickers connect, replace and disconnect one input while retaining fan-out', () => {
  const dom = installMiniDom();
  try {
    const el = dom.createElement('div');
    const editor = dom.createElement('div');
    const edits = [];
    const bay = mountPatchbay(el, {
      editor,
      jacks: [
        { id: 'cv', label: 'Motion', group: 'A', direction: 'out', signal: 'cv' },
        { id: 'clock', label: 'Pulse', direction: 'out', signal: 'clock' },
        { id: 'rate', label: 'Rate', direction: 'in' },
        { id: 'depth', label: 'Depth', direction: 'in' },
      ],
      connections: [],
      onChange: (c) => edits.push(c),
    });
    const source = editorControl(editor, 'Source');
    const destination = editorControl(editor, 'Destination');
    const connect = editorControl(editor, 'Connect');
    const disconnect = editorControl(editor, 'Disconnect input');
    disconnect.focus = () => {
      document.activeElement = disconnect;
    };
    document.activeElement = connect;
    const status = editorControl(editor, 'status');
    assert.equal(disconnect.disabled, true);
    assert.deepEqual(
      source.children.map((opt) => opt.value),
      ['cv', 'clock'],
    );
    assert.deepEqual(
      destination.children.map((opt) => opt.value),
      ['rate', 'depth'],
    );
    assert.match(source.children[0].textContent, /A Motion/);
    connect.click();
    assert.equal(document.activeElement, disconnect);
    connect.click();
    assert.equal(edits.length, 1);
    assert.deepEqual(edits[0], [{ from: 'cv', to: 'rate', colour: 'violet' }]);
    destination.value = 'depth';
    destination.dispatch('change');
    connect.click();
    source.value = 'clock';
    source.dispatch('change');
    assert.match(status.textContent, /Depth receives Motion/);
    assert.equal(connect.textContent, 'Replace cable');
    connect.click();
    assert.equal(edits.length, 3);
    assert.deepEqual(edits[2], [
      { from: 'cv', to: 'rate', colour: 'violet' },
      { from: 'clock', to: 'depth', colour: 'green' },
    ]);
    assert.match(el.children[0].getAttribute('aria-valuetext'), /Pulse/);
    edits[2][1].from = 'other';
    assert.equal(bay.getConnections()[1].from, 'clock');
    disconnect.click();
    assert.deepEqual(bay.getConnections(), edits[0]);
    assert.equal(edits.length, 4);
    bay.setConnections([{ from: 'clock', to: 'depth' }]);
    assert.equal(connect.disabled, true);
    assert.equal(edits.length, 4);
    el.children[0].dispatch('keydown', { key: 'Delete' });
    assert.equal(disconnect.disabled, true);
    assert.equal(edits.length, 5);
    bay.destroy();
    assert.equal(editor.children.length, 0);
    connect.click();
    assert.equal(edits.length, 5);
    const empty = mountPatchbay(el, { editor, jacks: [], connections: [] });
    assert.equal(editorControl(editor, 'Connect').disabled, true);
    assert.equal(editorControl(editor, 'Disconnect input').disabled, true);
    empty.destroy();
  } finally {
    dom.restore();
  }
});
