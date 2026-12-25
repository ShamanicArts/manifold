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
  mountDonut,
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
  mountWaveform,
} from '../../packages/manifold/ui/dsp-widgets.js';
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
    const donut = mountDonut(donutSlot, { playhead: 0.25 });
    donut.setPlayhead(0.75);
    assert.equal(donut.getPlayhead(), 0.75);
    donut.destroy();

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
