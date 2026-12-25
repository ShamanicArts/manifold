import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { createGestureCommits } from '../../packages/manifold/ui/gesture-commits.js';
import { mountKnob } from '../../packages/manifold/ui/widgets.js';
import { mountCompactSlider } from '../../packages/manifold/ui/compact-slider.js';

function createFakeEventTarget() {
  const listeners = new Map();
  return {
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, new Set());
      listeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      listeners.get(type)?.delete(fn);
    },
    dispatch(type, event = {}) {
      for (const fn of listeners.get(type) ?? []) fn(event);
    },
  };
}

function createFakeWidgetElement() {
  const listeners = new Map();
  const attrs = new Map();
  const classes = new Set();
  const children = [];
  const el = {
    tagName: 'DIV',
    style: {},
    dataset: {},
    tabIndex: 0,
    clientWidth: 120,
    clientHeight: 28,
    children,
    classList: {
      add: (...c) => c.forEach((x) => classes.add(x)),
      remove: (...c) => c.forEach((x) => classes.delete(x)),
      contains: (c) => classes.has(c),
    },
    setAttribute(k, v) {
      attrs.set(k, String(v));
    },
    getAttribute(k) {
      return attrs.get(k) ?? null;
    },
    getBoundingClientRect() {
      return { left: 0, top: 0, width: 120, height: 28 };
    },
    focus() {},
    setPointerCapture() {},
    append(...nodes) {
      children.push(...nodes);
    },
    replaceChildren(...nodes) {
      children.length = 0;
      children.push(...nodes);
    },
    remove() {},
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, new Set());
      listeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      listeners.get(type)?.delete(fn);
    },
    dispatch(type, event = {}) {
      const payload = { preventDefault() {}, ...event };
      for (const fn of listeners.get(type) ?? []) fn(payload);
    },
  };
  return el;
}

function withFakeDom(fn) {
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  const prevDpr = globalThis.devicePixelRatio;
  const prevRO = globalThis.ResizeObserver;
  const prevGetCS = globalThis.getComputedStyle;
  const fakeCtx = {
    save() {},
    restore() {},
    beginPath() {},
    rect() {},
    clip() {},
    clearRect() {},
    fillRect() {},
    fill() {},
    stroke() {},
    arc() {},
    roundRect() {},
    moveTo() {},
    lineTo() {},
    fillText() {},
    setTransform() {},
    measureText: (t) => ({ width: String(t).length * 6 }),
  };
  globalThis.document = {
    createElement(tag) {
      const node = createFakeWidgetElement();
      node.tagName = tag.toUpperCase();
      node.getContext = () => fakeCtx;
      return node;
    },
    documentElement: createFakeWidgetElement(),
  };
  globalThis.window = createFakeEventTarget();
  globalThis.devicePixelRatio = 1;
  globalThis.ResizeObserver = class {
    observe() {}
    disconnect() {}
  };
  globalThis.getComputedStyle = () => ({ getPropertyValue: () => '' });
  try {
    return fn();
  } finally {
    globalThis.document = prevDoc;
    globalThis.window = prevWin;
    globalThis.devicePixelRatio = prevDpr;
    globalThis.ResizeObserver = prevRO;
    globalThis.getComputedStyle = prevGetCS;
  }
}

describe('M08: gesture-commits independent multi-pointer sessions', () => {
  it('isolates simultaneous touches from different origins and drops cancelled gestures without committing', async () => {
    const target = createFakeEventTarget();
    const commits = [];
    const cancels = [];
    const values = { A: 0, B: 0 };

    const gc = createGestureCommits({
      valueOf: (path) => values[path],
      commit: (edits, origin) => commits.push({ edits, origin }),
      onCancel: (edits, origin) => cancels.push({ edits, origin }),
      target,
      rest: 50,
    });

    try {
      // Touch 1 presses and drags A under origin 'first'.
      target.dispatch('pointerdown', { pointerId: 1 });
      gc.move([{ path: 'A', value: 1 }], 'first');

      // Touch 2 presses simultaneously and drags B under origin 'second'.
      target.dispatch('pointerdown', { pointerId: 2 });
      gc.move([{ path: 'B', value: 2 }], 'second');

      // Touch 1 lifts: must flush ONLY A under 'first', leaving touch 2 active.
      target.dispatch('pointerup', { pointerId: 1 });
      await new Promise((r) => setTimeout(r, 15));

      assert.equal(commits.length, 1);
      assert.equal(commits[0].origin, 'first');
      assert.deepEqual(commits[0].edits, [{ path: 'A', value: 1, from: 0 }]);

      // Touch 2 continues moving B, then is cancelled: must NOT produce a commit.
      gc.move([{ path: 'B', value: 3 }], 'second');
      target.dispatch('pointercancel', { pointerId: 2 });
      await new Promise((r) => setTimeout(r, 15));

      assert.equal(commits.length, 1, 'cancelled touch must not emit a commit');
      assert.equal(cancels.length, 1);
      assert.equal(cancels[0].origin, 'second');
      assert.deepEqual(cancels[0].edits, [{ path: 'B', value: 3, from: 0 }]);
    } finally {
      gc.dispose();
    }
  });

  it('commits both independent touches under their respective origins when both lift normally', async () => {
    const target = createFakeEventTarget();
    const commits = [];
    const gc = createGestureCommits({
      valueOf: () => 0,
      commit: (edits, origin) => commits.push({ edits, origin }),
      target,
      rest: 50,
    });
    try {
      target.dispatch('pointerdown', { pointerId: 10 });
      gc.move([{ path: 'cutoff', value: 0.4 }], 'left-hand');
      target.dispatch('pointerdown', { pointerId: 20 });
      gc.move([{ path: 'resonance', value: 0.7 }], 'right-hand');

      target.dispatch('pointerup', { pointerId: 10 });
      await new Promise((r) => setTimeout(r, 15));
      assert.equal(commits.length, 1);
      assert.equal(commits[0].origin, 'left-hand');
      assert.deepEqual(commits[0].edits, [{ path: 'cutoff', value: 0.4, from: 0 }]);

      target.dispatch('pointerup', { pointerId: 20 });
      await new Promise((r) => setTimeout(r, 15));
      assert.equal(commits.length, 2);
      assert.equal(commits[1].origin, 'right-hand');
      assert.deepEqual(commits[1].edits, [{ path: 'resonance', value: 0.7, from: 0 }]);
    } finally {
      gc.dispose();
    }
  });
});

describe('M09: log-scale keyboard stepping on knobs and compact sliders', () => {
  it('steps mountKnob logarithmically in normalized space (0.01 normal, 0.1 Shift, 0.002 Alt) without fivefold jumps', () => {
    withFakeDom(() => {
      const el = createFakeWidgetElement();
      const knob = mountKnob(el, {
        min: 20,
        max: 20000,
        value: 100,
        scale: 'log',
        label: 'Cutoff',
      });
      try {
        // Normal ArrowUp: 0.01 normalized step -> 100 * 1000^0.01 ~= 107.152 Hz (NOT 499.6 Hz!)
        el.dispatch('keydown', { key: 'ArrowUp' });
        const afterNormal = knob.getValue();
        const expectedNormal = 100 * Math.pow(1000, 0.01);
        assert.ok(
          Math.abs(afterNormal - expectedNormal) < 1e-3,
          `expected ~${expectedNormal.toFixed(3)} Hz, got ${afterNormal}`,
        );

        // ArrowDown returns cleanly to 100 Hz
        el.dispatch('keydown', { key: 'ArrowDown' });
        assert.ok(Math.abs(knob.getValue() - 100) < 1e-3);

        // Alt+ArrowUp: 0.002 fine normalized step -> 100 * 1000^0.002 ~= 101.391 Hz
        el.dispatch('keydown', { key: 'ArrowUp', altKey: true });
        const expectedFine = 100 * Math.pow(1000, 0.002);
        assert.ok(
          Math.abs(knob.getValue() - expectedFine) < 1e-3,
          `expected fine ~${expectedFine.toFixed(3)} Hz, got ${knob.getValue()}`,
        );

        // Reset to 100 Hz, then Shift+ArrowUp: 0.1 coarse normalized step -> 100 * 1000^0.1 ~= 199.526 Hz
        knob.setValue(100);
        el.dispatch('keydown', { key: 'ArrowUp', shiftKey: true });
        const expectedCoarse = 100 * Math.pow(1000, 0.1);
        assert.ok(
          Math.abs(knob.getValue() - expectedCoarse) < 1e-2,
          `expected coarse ~${expectedCoarse.toFixed(3)} Hz, got ${knob.getValue()}`,
        );
      } finally {
        knob.destroy();
      }
    });
  });

  it('steps mountCompactSlider logarithmically with the same normalized increments and preserves explicit linear step', () => {
    withFakeDom(() => {
      const logEl = createFakeWidgetElement();
      const logSlider = mountCompactSlider(logEl, {
        min: 20,
        max: 20000,
        value: 100,
        scale: 'log',
        label: 'Freq',
      });
      const linEl = createFakeWidgetElement();
      const linSlider = mountCompactSlider(linEl, {
        min: 0,
        max: 10,
        step: 2,
        value: 4,
        scale: 'linear',
        label: 'Voices',
      });
      try {
        logEl.dispatch('keydown', { key: 'ArrowUp' });
        assert.ok(Math.abs(logSlider.getValue() - 100 * Math.pow(1000, 0.01)) < 1e-3);

        logSlider.setValue(100);
        logEl.dispatch('keydown', { key: 'ArrowUp', altKey: true });
        assert.ok(Math.abs(logSlider.getValue() - 100 * Math.pow(1000, 0.002)) < 1e-3);

        logSlider.setValue(100);
        logEl.dispatch('keydown', { key: 'ArrowUp', shiftKey: true });
        assert.ok(Math.abs(logSlider.getValue() - 100 * Math.pow(1000, 0.1)) < 1e-2);

        // Explicit linear step is preserved.
        linEl.dispatch('keydown', { key: 'ArrowUp' });
        assert.equal(linSlider.getValue(), 6);
      } finally {
        logSlider.destroy();
        linSlider.destroy();
      }
    });
  });
});
