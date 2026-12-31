import test from 'node:test';
import assert from 'node:assert/strict';

import {
  mountCompactSlider,
  mountDropdown,
  mountFader,
  mountKnob,
  mountNumberBox,
  mountReadoutField,
  mountSegmented,
  mountStepSelector,
  mountValueCell,
  parseSmartUnitValue,
} from '../../packages/manifold/ui/index.js';

function createStubDom() {
  class StubClassList {
    constructor() {
      this._set = new Set();
    }
    add(...names) {
      for (const n of names) if (n) this._set.add(n);
    }
    remove(...names) {
      for (const n of names) this._set.delete(n);
    }
    toggle(name, force) {
      if (force === undefined) {
        if (this._set.has(name)) {
          this._set.delete(name);
          return false;
        }
        this._set.add(name);
        return true;
      }
      if (force) this._set.add(name);
      else this._set.delete(name);
      return Boolean(force);
    }
    contains(name) {
      return this._set.has(name);
    }
  }

  class StubElement {
    constructor(tag, doc) {
      this.tagName = String(tag).toUpperCase();
      this.ownerDocument = doc;
      this.children = [];
      this.parentElement = null;
      this.attributes = new Map();
      this.dataset = {};
      this.classList = new StubClassList();
      this.listeners = new Map();
      this.listenerOptions = new Map();
      this.style = {
        _props: new Map(),
        setProperty(k, v) {
          this._props.set(k, v);
        },
        removeProperty(k) {
          this._props.delete(k);
        },
        getPropertyValue(k) {
          return this._props.get(k) ?? '';
        },
      };
      this.textContent = '';
      this.value = '';
      this.hidden = false;
      this.disabled = false;
      this.tabIndex = -1;
    }
    set className(v) {
      this.classList._set = new Set(
        String(v ?? '')
          .split(/\s+/)
          .filter(Boolean),
      );
    }
    get className() {
      return [...this.classList._set].join(' ');
    }
    setAttribute(k, v) {
      this.attributes.set(k, String(v));
      if (k === 'id') this.id = String(v);
    }
    getAttribute(k) {
      return this.attributes.get(k) ?? null;
    }
    removeAttribute(k) {
      this.attributes.delete(k);
    }
    appendChild(child) {
      if (!child) return child;
      child.parentElement = this;
      this.children.push(child);
      return child;
    }
    append(...nodes) {
      for (const n of nodes) this.appendChild(n);
    }
    removeChild(child) {
      const idx = this.children.indexOf(child);
      if (idx >= 0) this.children.splice(idx, 1);
      if (child) child.parentElement = null;
      return child;
    }
    remove() {
      this.parentElement?.removeChild(this);
    }
    replaceChildren(...nodes) {
      for (const c of this.children) c.parentElement = null;
      this.children = [];
      for (const n of nodes) this.appendChild(n);
    }
    contains(target) {
      if (target === this) return true;
      for (const c of this.children) {
        if (c.contains?.(target)) return true;
      }
      return false;
    }
    querySelector(sel) {
      if (sel.startsWith('.')) {
        const cls = sel.slice(1);
        for (const c of this.children) {
          if (c.classList?.contains(cls)) return c;
          const nested = c.querySelector?.(sel);
          if (nested) return nested;
        }
      }
      return null;
    }
    querySelectorAll(sel) {
      const out = [];
      const walk = (node) => {
        for (const c of node.children ?? []) {
          if (sel.startsWith('.') && c.classList?.contains(sel.slice(1))) out.push(c);
          else if (c.tagName === sel.toUpperCase()) out.push(c);
          walk(c);
        }
      };
      walk(this);
      return out;
    }
    addEventListener(type, fn, options) {
      if (!this.listeners.has(type)) this.listeners.set(type, new Set());
      this.listeners.get(type).add(fn);
      this.listenerOptions.set(fn, options);
    }
    removeEventListener(type, fn) {
      this.listeners.get(type)?.delete(fn);
    }
    dispatch(type, event = {}) {
      let prevented = false;
      const ev = {
        type,
        target: this,
        defaultPrevented: false,
        preventDefault() {
          prevented = true;
          this.defaultPrevented = true;
        },
        stopPropagation() {},
        ...event,
      };
      for (const fn of [...(this.listeners.get(type) ?? [])]) {
        fn(ev);
      }
      return { event: ev, prevented };
    }
    getBoundingClientRect() {
      return { left: 0, top: 0, width: 160, height: 28, right: 160, bottom: 28 };
    }
    focus() {
      this.ownerDocument.activeElement = this;
    }
    blur() {
      if (this.ownerDocument.activeElement === this) this.ownerDocument.activeElement = null;
    }
    select() {}
  }

  const doc = {
    activeElement: null,
    listeners: new Map(),
    createElement(tag) {
      return new StubElement(tag, doc);
    },
    createElementNS(_ns, tag) {
      return new StubElement(tag, doc);
    },
    getElementById(id) {
      const walk = (node) => {
        if (node.id === id) return node;
        for (const c of node.children ?? []) {
          const hit = walk(c);
          if (hit) return hit;
        }
        return null;
      };
      return walk(doc.head) || walk(doc.body);
    },
    addEventListener(type, fn) {
      if (!doc.listeners.has(type)) doc.listeners.set(type, new Set());
      doc.listeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      doc.listeners.get(type)?.delete(fn);
    },
  };
  doc.head = new StubElement('head', doc);
  doc.body = new StubElement('body', doc);
  doc.documentElement = new StubElement('html', doc);
  doc.defaultView = {
    addEventListener() {},
    removeEventListener() {},
    getComputedStyle() {
      return { getPropertyValue: () => '' };
    },
  };
  return doc;
}

function withStubDom(fn) {
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  const doc = createStubDom();
  globalThis.document = doc;
  globalThis.window = doc.defaultView;
  try {
    return fn(doc);
  } finally {
    globalThis.document = prevDoc;
    globalThis.window = prevWin;
  }
}

test('parseSmartUnitValue handles kHz/Hz/ms/s/dB/% and decimal comma cleanly', () => {
  assert.equal(parseSmartUnitValue('2.4k', { unit: 'Hz', min: 20, max: 20000 }), 2400);
  assert.equal(parseSmartUnitValue('1,5kHz', { unit: 'Hz', min: 20, max: 20000 }), 1500);
  assert.equal(parseSmartUnitValue('250m', { unit: 's', min: 0, max: 10 }), 0.25);
  assert.equal(parseSmartUnitValue('0.5 s', { unit: 'ms', min: 0, max: 5000 }), 500);
  assert.equal(parseSmartUnitValue('-6.5dB', { unit: 'dB', min: -48, max: 6 }), -6.5);
  assert.equal(parseSmartUnitValue('50%', { unit: '%', min: 0, max: 1 }), 0.5);
  assert.equal(parseSmartUnitValue('not-a-number', { unit: 'Hz' }), null);
});

test('mountCompactSlider fixes inverted log Shift+wheel, supports Ctrl+wheel {passive:false}, and coalesces DAW gestures', async () => {
  await withStubDom(async (doc) => {
    const el = doc.createElement('div');
    let starts = 0;
    let ends = 0;
    const slider = mountCompactSlider(el, {
      min: 20,
      max: 20000,
      value: 1000,
      scale: 'log',
      label: 'Cutoff',
      onGestureStart: () => starts++,
      onGestureEnd: () => ends++,
    });

    // Confirm wheel listener is registered non-passive so Ctrl+wheel blocks page zoom.
    const wheelFns = [...(el.listeners.get('wheel') ?? [])];
    assert.equal(wheelFns.length, 1);
    assert.deepEqual(el.listenerOptions.get(wheelFns[0]), { passive: false });

    // Normal notch up (+100px = +0.01 log norm)
    const r1 = el.dispatch('wheel', { deltaY: -100 });
    assert.equal(r1.prevented, true);
    const normalDelta = slider.getValue() - 1000;
    assert.ok(normalDelta > 50, `expected normal log step > 50 Hz, got ${normalDelta}`);

    // Ctrl+wheel must be ~10x finer than normal, NOT coarser or zooming.
    slider.setValue(1000);
    const r2 = el.dispatch('wheel', { deltaY: -100, ctrlKey: true });
    assert.equal(r2.prevented, true);
    const ctrlDelta = slider.getValue() - 1000;
    assert.ok(
      ctrlDelta > 0 && ctrlDelta < normalDelta * 0.2,
      `expected Ctrl fine delta, got ${ctrlDelta}`,
    );

    // Shift+wheel must ALSO be ~10x finer on log sliders (previously inverted to 10x coarser!).
    slider.setValue(1000);
    el.dispatch('wheel', { deltaY: -100, shiftKey: true });
    const shiftDelta = slider.getValue() - 1000;
    assert.ok(
      Math.abs(shiftDelta - ctrlDelta) < 1e-6,
      `Shift+wheel (${shiftDelta}) should match Ctrl+wheel (${ctrlDelta}) fine precision`,
    );

    // Multiple rapid wheel ticks must coalesce into 1 gesture, and destroy() flushes gesture end.
    assert.equal(starts, 1);
    assert.equal(ends, 0);
    slider.destroy();
    assert.equal(ends, 1, 'destroy() must flush active wheel gesture end');
  });
});

test('mountKnob and mountFader support Ctrl/Cmd+wheel {passive:false} and debounced gestures', async () => {
  await withStubDom(async (doc) => {
    const knobEl = doc.createElement('div');
    let knobStarts = 0;
    let knobEnds = 0;
    const knob = mountKnob(knobEl, {
      min: 0,
      max: 100,
      value: 50,
      onGestureStart: () => knobStarts++,
      onGestureEnd: () => knobEnds++,
    });

    const wheelFns = [...(knobEl.listeners.get('wheel') ?? [])];
    assert.equal(wheelFns.length, 1);
    assert.deepEqual(knobEl.listenerOptions.get(wheelFns[0]), { passive: false });

    knobEl.dispatch('wheel', { deltaY: -100 });
    assert.equal(knob.getValue(), 52);
    knobEl.dispatch('wheel', { deltaY: -100, ctrlKey: true });
    assert.ok(Math.abs(knob.getValue() - 52.2) < 1e-6, `expected 52.2, got ${knob.getValue()}`);
    assert.equal(knobStarts, 1);
    await new Promise((r) => setTimeout(r, 220));
    assert.equal(knobEnds, 1, 'debounced wheel gesture should close after idle tail');
    knob.destroy();

    const faderEl = doc.createElement('div');
    const fader = mountFader(faderEl, { minDb: -48, maxDb: 6, value: -6 });
    const faderWheel = [...(faderEl.listeners.get('wheel') ?? [])];
    assert.deepEqual(faderEl.listenerOptions.get(faderWheel[0]), { passive: false });
    const res = faderEl.dispatch('wheel', { deltaY: -100, ctrlKey: true });
    assert.equal(res.prevented, true);
    assert.ok(
      Math.abs(fader.getValue() - -5.9) < 1e-6,
      `expected -5.9 dB, got ${fader.getValue()}`,
    );
    fader.destroy();
  });
});

test('mountDropdown, mountStepSelector, and mountSegmented handle closed wheel stepping and open listbox scroll pass-through', () => {
  withStubDom((doc) => {
    // 1. mountDropdown
    const ddEl = doc.createElement('div');
    const dd = mountDropdown(ddEl, {
      options: ['LP12', 'LP24', 'Ladder', 'Diode', 'Formant'],
      selected: 1,
    });
    // Single clicky notch down advances strictly 1 option (not 3).
    const closedDown = ddEl.dispatch('wheel', { deltaY: 120 });
    assert.equal(closedDown.prevented, true);
    assert.equal(dd.getSelected(), 2);

    // Small trackpad micro-deltas accumulate until detent (40px).
    ddEl.dispatch('wheel', { deltaY: 15 });
    assert.equal(dd.getSelected(), 2);
    ddEl.dispatch('wheel', { deltaY: 15 });
    assert.equal(dd.getSelected(), 2);
    ddEl.dispatch('wheel', { deltaY: 15 });
    assert.equal(dd.getSelected(), 3);

    // When opened, wheel must NOT hijack or preventDefault so the menu scrolls naturally.
    dd.open();
    const whileOpen = ddEl.dispatch('wheel', { deltaY: 120 });
    assert.equal(whileOpen.prevented, false);
    assert.equal(dd.getSelected(), 3);
    dd.destroy();

    // 2. mountStepSelector
    const ssEl = doc.createElement('div');
    const ss = mountStepSelector(ssEl, {
      choices: ['Sine', 'Tri', 'Saw', 'Square'],
      value: 'Tri',
    });
    const trigger = ssEl.querySelector('.mf-ss-trigger');
    assert.ok(trigger);
    trigger.dispatch('wheel', { deltaY: 120 });
    assert.equal(ss.getValue(), 'Saw');
    ss.open();
    const ssOpen = trigger.dispatch('wheel', { deltaY: 120 });
    assert.equal(ssOpen.prevented, false);
    assert.equal(ss.getValue(), 'Saw');
    ss.destroy();

    // 3. mountSegmented with wheel: 'focus' opt-out mode
    const segEl = doc.createElement('div');
    const seg = mountSegmented(segEl, {
      options: ['A', 'B', 'C'],
      selected: 0,
      wheel: 'focus',
    });
    const unfocused = segEl.dispatch('wheel', { deltaY: 120 });
    assert.equal(unfocused.prevented, false);
    assert.equal(seg.getSelected(), 0);
    segEl.focus();
    const focused = segEl.dispatch('wheel', { deltaY: 120 });
    assert.equal(focused.prevented, true);
    assert.equal(seg.getSelected(), 1);
    seg.destroy();
  });
});

test('mountNumberBox, mountValueCell, and mountReadoutField support Ctrl+wheel and smart unit entry', () => {
  withStubDom((doc) => {
    const nbEl = doc.createElement('div');
    const nb = mountNumberBox(nbEl, { min: 20, max: 20000, value: 440, step: 0.5, suffix: ' Hz' });
    nbEl.dispatch('wheel', { deltaY: -100, ctrlKey: true });
    assert.ok(Math.abs(nb.getValue() - 440.05) < 1e-6);
    nbEl.dispatch('dblclick', {});
    const nbInput = nbEl.querySelector('.mf-numberbox-input');
    assert.ok(nbInput);
    nbInput.value = '2.4k';
    nbInput.dispatch('keydown', { key: 'Enter' });
    assert.equal(nb.getValue(), 2400);
    nb.destroy();

    const vcEl = doc.createElement('div');
    const vc = mountValueCell(vcEl, { min: 0, max: 10, value: 1, unit: 's' });
    const box = vcEl.querySelector('.mf-vc-box');
    box.dispatch('wheel', { deltaY: -100, ctrlKey: true });
    assert.ok(Math.abs(vc.getValue() - 1.01) < 1e-6);
    vc.destroy();

    const rfEl = doc.createElement('div');
    const rf = mountReadoutField(rfEl, { min: -24, max: 24, value: 0, step: 1, unit: 'st' });
    const seg = rfEl.querySelector('.mf-rf-segment');
    seg.dispatch('wheel', { deltaY: -100 });
    assert.equal(rf.getValue(), 1);
    rf.destroy();
  });
});

test('pluginRuntime receiveParameterDeltas dispatches event-driven onControl updates without full snapshots', async () => {
  const { pluginRuntime } = await import('../src/plugin-runtime.js');
  const sent = [];
  const rt = pluginRuntime(
    {
      name: 'TestSynth',
      endpoints: [
        { nodeId: 10, id: 1, path: '/cutoff', name: 'cutoff' },
        { nodeId: 10, id: 2, path: '/mode', name: 'mode' },
      ],
      initialParameters: [
        { nodeId: 10, id: 1, value: 1000 },
        { nodeId: 10, id: 2, value: 0 },
      ],
    },
    (msg) => sent.push(msg),
  );
  rt.receive({
    nodes: [],
    connections: [],
    controls: [
      {
        id: 1,
        nodeId: 10,
        parameterId: 1,
        name: 'cutoff',
        min: 20,
        max: 20020,
        normalized: 0.049,
        discrete: false,
      },
      {
        id: 2,
        nodeId: 10,
        parameterId: 2,
        name: 'mode',
        min: 0,
        max: 3,
        normalized: 0,
        discrete: true,
      },
    ],
  });
  const events = [];
  const unsub = rt.onControl((change) => events.push(change));
  rt.receiveParameterDeltas([
    [10, 1, 0.5],
    [10, 2, 0.67],
  ]);
  assert.equal(events.length, 2);
  assert.equal(events[0].path, '/cutoff');
  assert.ok(Math.abs(events[0].value - 10020) < 1e-3);
  assert.equal(events[1].path, '/mode');
  assert.equal(events[1].value, 2);

  // Duplicate delta value must not re-fire listeners.
  rt.receiveParameterDeltas([[10, 2, 0.67]]);
  assert.equal(events.length, 2);
  unsub();
  rt.dispose();
});
test('pluginRuntime exposes isGestureActive/hasActiveGestures and mountToggle ignores mouse right-click', async () => {
  const { pluginRuntime } = await import('../src/plugin-runtime.js');
  const { mountToggle } = await import('../../packages/manifold/ui/index.js');

  const sent = [];
  const rt = pluginRuntime(
    {
      name: 'GestureTest',
      endpoints: [{ nodeId: 10, id: 1, path: '/cutoff', name: 'cutoff' }],
      initialParameters: [{ nodeId: 10, id: 1, value: 1000 }],
    },
    (msg) => sent.push(msg),
  );
  rt.receive({
    nodes: [],
    connections: [],
    controls: [
      {
        id: 1,
        nodeId: 10,
        parameterId: 1,
        name: 'cutoff',
        min: 20,
        max: 20020,
        normalized: 0.5,
        discrete: false,
      },
    ],
  });

  assert.equal(rt.hasActiveGestures(), false);
  assert.equal(rt.isGestureActive('/cutoff'), false);
  assert.equal(rt.beginGesture('/cutoff'), true);
  assert.equal(rt.hasActiveGestures(), true);
  assert.equal(rt.isGestureActive('/cutoff'), true);
  assert.equal(rt.endGesture('/cutoff'), true);
  assert.equal(rt.hasActiveGestures(), false);
  assert.equal(rt.isGestureActive('/cutoff'), false);
  rt.dispose();

  withStubDom((doc) => {
    const el = doc.createElement('div');
    let toggled = 0;
    const toggle = mountToggle(el, { label: 'Bypass', value: false, onChange: () => toggled++ });
    el.dispatch('pointerdown', { pointerType: 'mouse', button: 2 });
    assert.equal(el.classList.contains('is-pressed'), false, 'right-click must not press toggle');
    el.dispatch('pointerdown', { pointerType: 'mouse', button: 0 });
    assert.equal(el.classList.contains('is-pressed'), true, 'left-click should press toggle');
    assert.equal(toggled, 0);
    toggle.destroy();
  });
});

test('pluginRuntime persists and merges non-audio editorState across reopen snapshots', async () => {
  const { pluginRuntime } = await import('../src/plugin-runtime.js');
  const sent = [];
  const rt = pluginRuntime(
    {
      name: 'EditorStateTest',
      endpoints: [],
      initialParameters: [],
      editorState: { activeTab: 'osc', zoom: 1.0 },
    },
    (msg) => sent.push(msg),
  );
  rt.receive({
    nodes: [],
    connections: [],
    controls: [],
    editorState: { activeTab: 'fx', zoom: 1.25 },
  });
  assert.deepEqual(rt.getEditorState(), { activeTab: 'fx', zoom: 1.25 });

  const merged = rt.setEditorState({ drawerOpen: true, zoom: null });
  assert.deepEqual(merged, { activeTab: 'fx', drawerOpen: true });
  assert.deepEqual(sent.at(-1), {
    kind: 'editor-state',
    state: { drawerOpen: true, zoom: null },
    merge: true,
  });

  const replaced = rt.setEditorState({ activeTab: 'mod' }, { replace: true });
  assert.deepEqual(replaced, { activeTab: 'mod' });
  assert.throws(() => rt.setEditorState({ blob: 'x'.repeat(70000) }), /64 KiB/);
  rt.dispose();
});

test('parseSmartUnitValue converts percentage shorthand for unitless [0..1] controls', () => {
  assert.equal(parseSmartUnitValue('50%', { min: 0, max: 1 }), 0.5);
  assert.equal(parseSmartUnitValue('25%', { unit: '', min: 0, max: 1 }), 0.25);
  assert.equal(parseSmartUnitValue('50%', { unit: '%', min: 0, max: 100 }), 50);
});
