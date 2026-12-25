import test from 'node:test';
import assert from 'node:assert/strict';

import { THEME_PRESETS, applyTheme, isLightColor } from '../../packages/manifold/ui/theme.js';
import {
  KNOB_SIZES,
  getControlStyle,
  listControlStyles,
  registerControlStyle,
} from '../../packages/manifold/ui/control-styles.js';
import { mountKnob, mountMeter, mountToggle } from '../../packages/manifold/ui/widgets.js';
import { mountFader } from '../../packages/manifold/ui/mixing-widgets.js';
import {
  mountSpectrum,
  selectNonCollidingTicks,
} from '../../packages/manifold/ui/analysis-widgets.js';
import { createGestureCommits } from '../../packages/manifold/ui/gesture-commits.js';
import { createModulationSession } from '../../packages/manifold/ui/mod-session.js';
import { attachPieModOverlay } from '../../packages/manifold/ui/pie-mod-overlay.js';

function installRecordingDom() {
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
          .filter(Boolean)) {
          set.add(n);
        }
        sync();
      },
    };
  };

  function makeRecordingCtx() {
    const ops = [];
    const stack = [];
    const state = {
      fillStyle: '#000000',
      strokeStyle: '#000000',
      lineWidth: 1,
      lineCap: 'butt',
      font: '10px sans-serif',
      textAlign: 'left',
      textBaseline: 'alphabetic',
      globalAlpha: 1,
      lineDash: [],
    };
    let currentPath = [];

    const ctx = {
      ops,
      get fillStyle() {
        return state.fillStyle;
      },
      set fillStyle(v) {
        state.fillStyle = v;
      },
      get strokeStyle() {
        return state.strokeStyle;
      },
      set strokeStyle(v) {
        state.strokeStyle = v;
      },
      get lineWidth() {
        return state.lineWidth;
      },
      set lineWidth(v) {
        state.lineWidth = v;
      },
      get lineCap() {
        return state.lineCap;
      },
      set lineCap(v) {
        state.lineCap = v;
      },
      get font() {
        return state.font;
      },
      set font(v) {
        state.font = v;
      },
      get textAlign() {
        return state.textAlign;
      },
      set textAlign(v) {
        state.textAlign = v;
      },
      get textBaseline() {
        return state.textBaseline;
      },
      set textBaseline(v) {
        state.textBaseline = v;
      },
      get globalAlpha() {
        return state.globalAlpha;
      },
      set globalAlpha(v) {
        state.globalAlpha = v;
      },
      save() {
        stack.push({ ...state, lineDash: [...state.lineDash] });
      },
      restore() {
        const prev = stack.pop();
        if (prev) Object.assign(state, prev);
      },
      setTransform() {},
      scale() {},
      clearRect() {
        ops.length = 0;
      },
      beginPath() {
        currentPath = [];
      },
      closePath() {
        currentPath.push({ kind: 'close' });
      },
      rect(x, y, w, h) {
        currentPath.push({ kind: 'rect', x, y, w, h });
      },
      roundRect(x, y, w, h, r) {
        currentPath.push({ kind: 'roundRect', x, y, w, h, r });
      },
      arc(cx, cy, r, a0, a1) {
        currentPath.push({ kind: 'arc', cx, cy, r, a0, a1 });
      },
      moveTo(x, y) {
        currentPath.push({ kind: 'moveTo', x, y });
      },
      lineTo(x, y) {
        currentPath.push({ kind: 'lineTo', x, y });
      },
      bezierCurveTo() {},
      translate() {},
      rotate() {},
      clip() {},
      setLineDash(d) {
        state.lineDash = [...(d ?? [])];
      },
      createLinearGradient() {
        const stops = [];
        return {
          kind: 'linearGradient',
          stops,
          addColorStop(o, c) {
            stops.push([o, c]);
          },
        };
      },
      createRadialGradient() {
        const stops = [];
        return {
          kind: 'radialGradient',
          stops,
          addColorStop(o, c) {
            stops.push([o, c]);
          },
        };
      },
      fill() {
        ops.push({
          type: 'fill',
          fillStyle: state.fillStyle,
          globalAlpha: state.globalAlpha,
          path: [...currentPath],
        });
      },
      stroke() {
        ops.push({
          type: 'stroke',
          strokeStyle: state.strokeStyle,
          lineWidth: state.lineWidth,
          lineDash: [...state.lineDash],
          globalAlpha: state.globalAlpha,
          path: [...currentPath],
        });
      },
      fillRect(x, y, w, h) {
        ops.push({
          type: 'fillRect',
          x,
          y,
          w,
          h,
          fillStyle: state.fillStyle,
          globalAlpha: state.globalAlpha,
        });
      },
      strokeRect(x, y, w, h) {
        ops.push({
          type: 'strokeRect',
          x,
          y,
          w,
          h,
          strokeStyle: state.strokeStyle,
          globalAlpha: state.globalAlpha,
        });
      },
      fillText(text, x, y) {
        ops.push({
          type: 'fillText',
          text: String(text),
          x,
          y,
          fillStyle: state.fillStyle,
          font: state.font,
          textAlign: state.textAlign,
          textBaseline: state.textBaseline,
          globalAlpha: state.globalAlpha,
          width: ctx.measureText(text).width,
        });
      },
      measureText(t) {
        const m = /(\d+(?:\.\d+)?)px/.exec(state.font);
        const px = m ? Number(m[1]) : 10;
        return { width: String(t).length * px * 0.62 };
      },
    };
    return ctx;
  }

  const createElement = (tag) => {
    const listeners = new Map();
    const attrs = new Map();
    let ctxInstance = null;
    const el = {
      tagName: tag.toUpperCase(),
      nodeType: 1,
      children: [],
      parentElement: null,
      dataset: {},
      textContent: '',
      hidden: false,
      disabled: false,
      tabIndex: 0,
      clientWidth: 80,
      clientHeight: 80,
      _className: '',
      style: {
        _props: new Map(),
        setProperty(k, v) {
          this._props.set(k, String(v));
        },
        getPropertyValue(k) {
          return this._props.get(k) ?? '';
        },
        removeProperty(k) {
          this._props.delete(k);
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
      closest(selector) {
        const attrMatch = /^\[([a-z0-9-]+)(?:="([^"]*)")?\]$/i.exec(selector.trim());
        if (!attrMatch) return null;
        const [, attr, expected] = attrMatch;
        let cur = this;
        while (cur) {
          if (cur.hasAttribute?.(attr)) {
            if (expected === undefined || cur.getAttribute(attr) === expected) return cur;
          }
          cur = cur.parentElement ?? null;
        }
        return null;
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
      contains(target) {
        return target === this || this.children.some((c) => c.contains?.(target));
      },
      querySelectorAll() {
        return [];
      },
      getBoundingClientRect() {
        return {
          left: 0,
          top: 0,
          right: this.clientWidth,
          bottom: this.clientHeight,
          width: this.clientWidth,
          height: this.clientHeight,
        };
      },
      getContext() {
        if (!ctxInstance) ctxInstance = makeRecordingCtx();
        return ctxInstance;
      },
      append(...nodes) {
        for (const n of nodes) {
          if (!n) continue;
          n.parentElement = this;
          this.children.push(n);
        }
      },
      appendChild(node) {
        this.append(node);
        return node;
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
  const docListeners = new Map();
  const winListeners = new Map();

  const prev = {
    document: globalThis.document,
    window: globalThis.window,
    devicePixelRatio: globalThis.devicePixelRatio,
  };

  const win = {
    innerWidth: 1280,
    innerHeight: 720,
    devicePixelRatio: 1,
    addEventListener(type, fn) {
      if (!winListeners.has(type)) winListeners.set(type, []);
      winListeners.get(type).push(fn);
    },
    removeEventListener(type, fn) {
      const list = winListeners.get(type);
      if (!list) return;
      const idx = list.indexOf(fn);
      if (idx >= 0) list.splice(idx, 1);
    },
    dispatch(type, event = {}) {
      for (const fn of [...(winListeners.get(type) ?? [])]) fn(event);
    },
  };

  globalThis.document = {
    documentElement: docEl,
    body,
    defaultView: win,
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
  globalThis.window = win;
  globalThis.devicePixelRatio = 1;

  return {
    docEl,
    body,
    win,
    createElement,
    restore: () => Object.assign(globalThis, prev),
  };
}

test('PC-051: control style registry and all 5 built-in knob variants render cleanly', () => {
  const dom = installRecordingDom();
  try {
    const builtins = listControlStyles('knob');
    for (const name of ['default', 'bevel-cap', 'arc-pill', 'mini-arc', 'hero-ring']) {
      assert.ok(builtins.includes(name), `expected built-in knob style '${name}'`);
      assert.equal(typeof getControlStyle('knob', name), 'function');
    }

    const root = dom.createElement('div');
    applyTheme(root, 'manifold-slate');

    for (const variant of ['default', 'bevel-cap', 'arc-pill', 'mini-arc', 'hero-ring']) {
      const el = dom.createElement('div');
      el.clientWidth = 88;
      el.clientHeight = 96;
      root.append(el);
      const knob = mountKnob(el, {
        label: 'Cutoff',
        min: 20,
        max: 20000,
        value: 1400,
        unit: 'Hz',
        variant,
        ring2: variant === 'hero-ring' ? { value: 0.45, color: '#fbbf24' } : null,
      });
      const ctx = el.children[0].getContext('2d');
      assert.ok(ctx.ops.length > 0, `expected variant '${variant}' to draw canvas ops`);
      const arcStrokes = ctx.ops.filter(
        (op) => op.type === 'stroke' && op.path.some((p) => p.kind === 'arc'),
      );
      assert.ok(
        arcStrokes.length >= 1,
        `expected variant '${variant}' to stroke arc/dial geometry`,
      );
      knob.destroy();
    }

    // Custom registered control style is resolved & invoked
    let customDraws = 0;
    let seenState = null;
    const unregister = registerControlStyle('knob', 'test-custom-dial', (ctx, state) => {
      customDraws++;
      seenState = state;
      ctx.beginPath();
      ctx.arc(state.width / 2, state.height / 2, 16, 0, Math.PI * 2);
      ctx.stroke();
    });
    assert.equal(typeof getControlStyle('knob', 'test-custom-dial'), 'function');
    assert.ok(listControlStyles('knob').includes('test-custom-dial'));

    const customEl = dom.createElement('div');
    root.append(customEl);
    const customKnob = mountKnob(customEl, {
      label: 'Warmth',
      value: 0.72,
      variant: 'test-custom-dial',
    });
    assert.ok(customDraws >= 1, 'custom control style should be called on mount');
    assert.equal(seenState.variant, 'test-custom-dial');
    assert.ok(Math.abs(seenState.unit - 0.72) < 1e-6);
    customKnob.destroy();
    unregister();
    assert.equal(getControlStyle('knob', 'test-custom-dial'), null);
  } finally {
    dom.restore();
  }
});

test('PC-051: mountKnob inside [data-mf-surface="well"] on mpc-cream uses light well ink, dark cap, and [data-mf-palette="cyan"]', () => {
  const dom = installRecordingDom();
  try {
    const mpc = THEME_PRESETS['mpc-cream'];
    const root = dom.createElement('div');
    applyTheme(root, 'mpc-cream');

    const well = dom.createElement('div');
    well.setAttribute('data-mf-surface', 'well');
    well.setAttribute('data-mf-palette', 'cyan');
    root.append(well);

    const knobEl = dom.createElement('div');
    knobEl.clientWidth = 76;
    knobEl.clientHeight = 84;
    well.append(knobEl);

    const knob = mountKnob(knobEl, {
      label: 'Reso',
      value: 0.65,
      variant: 'default',
    });

    const ctx = knobEl.children[0].getContext('2d');
    const textOps = ctx.ops.filter((op) => op.type === 'fillText');
    assert.ok(textOps.length >= 2, 'expected value and label fillText ops');
    for (const op of textOps) {
      assert.notEqual(
        op.fillStyle,
        mpc.ink.text,
        `knob inside dark mpc-cream well must not draw dark panel text (${mpc.ink.text})`,
      );
      assert.ok(
        isLightColor(op.fillStyle),
        `expected light well ink inside dark mpc-cream well, got ${op.fillStyle}`,
      );
    }

    const capFills = ctx.ops.filter(
      (op) => op.type === 'fill' && op.path.some((p) => p.kind === 'arc'),
    );
    assert.ok(capFills.length >= 1, 'expected circular knob cap fill');
    for (const op of capFills) {
      assert.notEqual(
        op.fillStyle,
        mpc.surfaces.control,
        `knob inside dark mpc-cream well must not draw bright cream cap (${mpc.surfaces.control})`,
      );
      assert.ok(
        !isLightColor(op.fillStyle),
        `expected dark well cap inside dark mpc-cream well, got ${op.fillStyle}`,
      );
    }

    const activeArc = ctx.ops.find(
      (op) =>
        op.type === 'stroke' &&
        op.strokeStyle === mpc.palette.cyan.colour &&
        op.path.some((p) => p.kind === 'arc'),
    );
    assert.ok(
      activeArc,
      `expected knob to inherit [data-mf-palette="cyan"] colour (${mpc.palette.cyan.colour})`,
    );

    // Toggle and Meter inside the same scoped well also use light well ink & cyan scope accent
    const togEl = dom.createElement('div');
    togEl.clientWidth = 120;
    togEl.clientHeight = 24;
    well.append(togEl);
    const tog = mountToggle(togEl, { label: 'Bypass', value: true });
    const togCtx = togEl.children[0].getContext('2d');
    const togTexts = togCtx.ops.filter((op) => op.type === 'fillText');
    assert.ok(togTexts.some((op) => isLightColor(op.fillStyle)));
    assert.ok(
      togCtx.ops.some(
        (op) =>
          op.fillStyle === mpc.palette.cyan.colour || op.strokeStyle === mpc.palette.cyan.colour,
      ),
    );

    const meterEl = dom.createElement('div');
    meterEl.clientWidth = 100;
    meterEl.clientHeight = 14;
    well.append(meterEl);
    const meter = mountMeter(meterEl, { value: 0.5 });
    const meterCtx = meterEl.children[0].getContext('2d');
    const gradOp = meterCtx.ops.find(
      (op) => op.type === 'fill' && op.fillStyle?.kind === 'linearGradient',
    );
    assert.ok(
      gradOp?.fillStyle?.stops?.some(([, c]) => c === mpc.palette.cyan.colour),
      'expected mountMeter to inherit [data-mf-palette="cyan"]',
    );

    knob.destroy();
    tog.destroy();
    meter.destroy();
  } finally {
    dom.restore();
  }
});

test('PC-051: mountKnob hero-ring setRing2, tokenized sizes, label/value positions, CSS type tokens, and disabled', () => {
  const dom = installRecordingDom();
  try {
    const root = dom.createElement('div');
    applyTheme(root, 'manifold-slate');
    root.style.setProperty('--mf-type-label', '11px');
    root.style.setProperty('--mf-type-value', '12px');
    root.style.setProperty('--mf-font-label', 'Studio Sans, sans-serif');
    root.style.setProperty('--mf-font-value', 'Studio Mono, monospace');

    // hero-ring + setRing2()
    const heroEl = dom.createElement('div');
    heroEl.clientWidth = 110;
    heroEl.clientHeight = 120;
    root.append(heroEl);
    const hero = mountKnob(heroEl, {
      label: 'Threshold',
      min: -48,
      max: 0,
      value: -12,
      unit: 'dB',
      variant: 'hero-ring',
      size: 'xl',
      labelPosition: 'above',
      valuePosition: 'inside',
      labelCase: 'upper',
      ring2: { from: 1, value: 0.72, color: '#f59e0b' },
    });

    const heroCtx = heroEl.children[0].getContext('2d');
    const ring2StrokeBefore = heroCtx.ops.find(
      (op) => op.type === 'stroke' && op.strokeStyle === '#f59e0b',
    );
    assert.ok(ring2StrokeBefore, 'expected initial ring2 stroke with custom color');

    const lblOp = heroCtx.ops.find((op) => op.type === 'fillText' && op.text === 'THRESHOLD');
    assert.ok(lblOp, 'expected labelCase: "upper" to render THRESHOLD');
    assert.ok(
      lblOp.font.includes('11px') && lblOp.font.includes('Studio Sans'),
      'expected CSS label tokens',
    );
    assert.ok(lblOp.y <= 14, 'expected labelPosition: "above" near top');

    const valOp = heroCtx.ops.find((op) => op.type === 'fillText' && op.text.includes('dB'));
    assert.ok(valOp, 'expected inside value readout');
    assert.ok(
      valOp.font.includes('12px') && valOp.font.includes('Studio Mono'),
      'expected CSS value tokens',
    );

    // Live setRing2 update
    hero.setRing2({ value: 0.35, color: '#ef4444' });
    assert.ok(
      heroCtx.ops.some((op) => op.type === 'stroke' && op.strokeStyle === '#ef4444'),
      'expected setRing2() to repaint secondary ring with updated color',
    );
    hero.setRing2(null);
    assert.ok(
      !heroCtx.ops.some((op) => op.type === 'stroke' && op.strokeStyle === '#ef4444'),
      'expected setRing2(null) to clear secondary ring',
    );

    // Tokenized sizes xs..xl
    assert.deepEqual(Object.keys(KNOB_SIZES), ['xs', 'sm', 'md', 'lg', 'xl']);
    for (const size of ['xs', 'sm', 'md', 'lg', 'xl']) {
      const szEl = dom.createElement('div');
      szEl.clientWidth = 100;
      szEl.clientHeight = 110;
      root.append(szEl);
      const k = mountKnob(szEl, {
        label: 'Gain',
        value: 0.5,
        size,
        labelPosition: size === 'xs' ? 'none' : size === 'sm' ? 'left' : 'below',
        valuePosition: size === 'xs' ? 'none' : size === 'md' ? 'pill' : 'below',
      });
      const c = szEl.children[0].getContext('2d');
      assert.ok(c.ops.length > 0, `expected size '${size}' to paint`);
      if (size === 'xs') {
        assert.equal(
          c.ops.filter((op) => op.type === 'fillText').length,
          0,
          'labelPosition: "none" and valuePosition: "none" should draw zero text',
        );
      }
      if (size === 'md') {
        assert.ok(
          c.ops.some((op) => op.type === 'fill' && op.path.some((p) => p.kind === 'roundRect')),
          'valuePosition: "pill" should draw rounded pill backdrop',
        );
      }
      k.destroy();
    }

    // Disabled state preserves geometry with dimmed alpha and blocks edits
    const disEl = dom.createElement('div');
    disEl.clientWidth = 72;
    disEl.clientHeight = 80;
    root.append(disEl);
    let disChanges = 0;
    const disKnob = mountKnob(disEl, {
      label: 'Drive',
      min: 0,
      max: 1,
      value: 0.4,
      disabled: true,
      disabledStyle: 'dim',
      onChange: () => disChanges++,
    });
    assert.equal(disEl.getAttribute('aria-disabled'), 'true');
    assert.equal(disEl.tabIndex, -1);
    const disCtx = disEl.children[0].getContext('2d');
    assert.ok(
      disCtx.ops.some((op) => op.type === 'stroke' && op.globalAlpha < 0.6),
      'expected disabled knob to preserve geometry while dimming alpha',
    );
    disEl.dispatch('pointerdown', { pointerId: 1, button: 0, clientY: 50 });
    disEl.dispatch('pointermove', { pointerId: 1, clientY: 10 });
    disEl.dispatch('pointerup', { pointerId: 1 });
    disEl.dispatch('keydown', { key: 'ArrowUp' });
    assert.equal(disKnob.getValue(), 0.4, 'disabled knob must ignore pointer and keyboard input');
    assert.equal(disChanges, 0);

    disKnob.setDisabled(false);
    assert.equal(disEl.getAttribute('aria-disabled'), null);
    disEl.dispatch('keydown', { key: 'ArrowUp' });
    assert.ok(disKnob.getValue() > 0.4, 're-enabled knob should respond to keyboard input');

    hero.destroy();
    disKnob.destroy();
  } finally {
    dom.restore();
  }
});

test('PC-051: mountFader variant "rail" supports drag, ParameterGesture commits, scope palette, and PC-017 modulation', async () => {
  const dom = installRecordingDom();
  try {
    const root = dom.createElement('div');
    applyTheme(root, 'manifold-slate');
    const modScope = dom.createElement('div');
    modScope.setAttribute('data-mf-palette', 'violet');
    root.append(modScope);

    const railEl = dom.createElement('div');
    railEl.clientWidth = 44;
    railEl.clientHeight = 140;
    modScope.append(railEl);

    const events = [];
    const gestures = [];
    const commitsLog = [];
    let currentVal = 0.25;

    const gestureCommits = createGestureCommits({
      valueOf: () => currentVal,
      commit: (edits) => commitsLog.push(edits),
      target: dom.win,
      rest: 10,
    });

    const rail = mountFader(railEl, {
      variant: 'rail',
      orientation: 'vertical',
      label: 'Send',
      min: 0,
      max: 1,
      value: 0.25,
      onGestureStart: (v) => gestures.push(['start', v]),
      onGestureEnd: (v) => gestures.push(['end', v]),
      onChange: (v) => {
        gestureCommits.move([{ path: '/send', value: v }], 'human');
        currentVal = v;
        events.push(v);
      },
    });

    assert.equal(railEl.getAttribute('aria-orientation'), 'vertical');
    assert.ok(railEl.classList.contains('mf-fader-rail'));

    const ctx = railEl.children[0].getContext('2d');
    const violet = THEME_PRESETS['manifold-slate'].palette.violet.colour;
    assert.ok(
      ctx.ops.some((op) => op.fillStyle === violet),
      `expected rail fader to inherit [data-mf-palette="violet"] (${violet})`,
    );

    // Drag up with window gesture capture (ParameterGesture / GestureCommits flow)
    dom.win.dispatch('pointerdown', { pointerId: 7 });
    railEl.dispatch('pointerdown', { pointerId: 7, button: 0, clientY: 110 });
    railEl.dispatch('pointermove', { pointerId: 7, clientY: 60 });
    railEl.dispatch('pointerup', { pointerId: 7 });
    dom.win.dispatch('pointerup', { pointerId: 7 });

    await new Promise((r) => setTimeout(r, 15));

    assert.ok(rail.getValue() > 0.7, `expected dragged rail value > 0.7, got ${rail.getValue()}`);
    assert.ok(events.length >= 1);
    assert.equal(gestures[0][0], 'start');
    assert.equal(gestures.at(-1)[0], 'end');
    assert.equal(commitsLog.length, 1, 'expected one undoable gesture commit on pointer release');
    assert.equal(commitsLog[0][0].path, '/send');

    // PC-017 modulation target compatibility (PieModOverlay + live stereo modulation)
    const modSession = createModulationSession({
      getSources: () => [{ id: 'lfo1', label: 'LFO 1', short: 'L1', colour: '#22d3ee' }],
      getTargets: () => [{ id: 'send', label: 'Send', min: 0, max: 1, stereo: true }],
      getRoutes: () => [{ sourceId: 'lfo1', targetId: 'send', amount: 0.3, bipolar: false }],
      getTargetNorm: () => rail.getValue(),
      getTargetValue: () => rail.getValue(),
    });
    const overlay = attachPieModOverlay(modSession, {
      document: globalThis.document,
      window: dom.win,
      mountTarget: dom.body,
    });
    overlay.registerTarget('send', railEl, rail);
    overlay.setTargetModulation('send', [0.15, -0.1]);
    rail.setModulationRange(0.2, 0.85, '#22d3ee');
    assert.ok(
      ctx.ops.some((op) => op.type === 'fillRect' && op.fillStyle === '#22d3ee'),
      'expected PC-017 modulation range bar to render on rail fader',
    );

    overlay.destroy();
    modSession.destroy();
    gestureCommits.dispose();
    rail.destroy();
  } finally {
    dom.restore();
  }
});

test('PC-053: selectNonCollidingTicks guarantees zero overlap across 180px, 360px, and 900px widths', () => {
  const freqs = [
    { f: 50, priority: 1 },
    { f: 100, priority: 2 },
    { f: 200, priority: 0 },
    { f: 500, priority: 1 },
    { f: 1000, priority: 2 },
    { f: 2000, priority: 0 },
    { f: 5000, priority: 1 },
    { f: 10000, priority: 2 },
  ];
  const minGap = 6;
  const counts = {};

  for (const width of [180, 360, 900]) {
    const padL = 28;
    const padR = 8;
    const gw = width - padL - padR;
    const candidates = freqs.map(({ f, priority }) => {
      const label = f >= 1000 ? `${f / 1000}k` : String(f);
      const x = padL + (Math.log(f / 20) / Math.log(1000)) * gw;
      return {
        x,
        label,
        width: label.length * 6,
        priority,
        align: 'center',
      };
    });

    const chosen = selectNonCollidingTicks(candidates, minGap, { minX: padL - 2, maxX: width - 2 });
    assert.ok(chosen.length >= 2, `expected at least 2 legible ticks at ${width}px`);
    counts[width] = chosen.length;

    for (let i = 1; i < chosen.length; i++) {
      const prev = chosen[i - 1];
      const curr = chosen[i];
      const prevRight = prev.x + prev.width / 2;
      const currLeft = curr.x - curr.width / 2;
      assert.ok(
        currLeft - prevRight >= minGap - 1e-6,
        `overlap at ${width}px between '${prev.label}' (right=${prevRight.toFixed(1)}) and '${curr.label}' (left=${currLeft.toFixed(1)})`,
      );
    }
  }

  // Wide renders all 8 ticks; narrow decimates cleanly while keeping primary decades
  assert.equal(counts[900], 8);
  assert.ok(counts[180] < counts[900], 'narrow width must decimate crowded ticks');
});

test('PC-053: mountSpectrum supports narrow tick decimation, role="reference", peakLabels, and tiltDbPerOct', () => {
  const dom = installRecordingDom();
  try {
    const root = dom.createElement('div');
    applyTheme(root, 'manifold-slate');
    root.style.setProperty('--mf-analyzer-ref-fill', 'rgba(148,163,184,0.14)');
    root.style.setProperty('--mf-analyzer-ref-stroke', 'rgba(148,163,184,0.45)');

    // Narrow 180px spectrum never draws overlapping frequency axis labels
    const narrowEl = dom.createElement('div');
    narrowEl.clientWidth = 180;
    narrowEl.clientHeight = 140;
    root.append(narrowEl);
    const narrowSpec = mountSpectrum(narrowEl, { mode: 'fft', bins: 64 });
    const narrowCtx = narrowEl.children[0].getContext('2d');
    const freqLabels = narrowCtx.ops
      .filter((op) => op.type === 'fillText' && op.textBaseline === 'bottom' && op.y >= 134)
      .sort((a, b) => a.x - b.x);
    assert.ok(freqLabels.length >= 2, 'expected decimated frequency labels at 180px');
    for (let i = 1; i < freqLabels.length; i++) {
      const prev = freqLabels[i - 1];
      const curr = freqLabels[i];
      const gap = curr.x - curr.width / 2 - (prev.x + prev.width / 2);
      assert.ok(
        gap >= 5.5,
        `narrow mountSpectrum tick labels overlapped: '${prev.text}' and '${curr.text}' (gap=${gap.toFixed(1)})`,
      );
    }
    narrowSpec.destroy();

    // Reference role + peakLabels + tiltDbPerOct
    const refEl = dom.createElement('div');
    refEl.clientWidth = 420;
    refEl.clientHeight = 160;
    root.append(refEl);
    const refSpec = mountSpectrum(refEl, {
      mode: 'fft',
      bins: 128,
      role: 'reference',
      peakLabels: true,
      tiltDbPerOct: -4.5,
    });
    const refCtx = refEl.children[0].getContext('2d');

    assert.ok(
      refCtx.ops.some((op) => op.type === 'fill' && op.fillStyle === 'rgba(148,163,184,0.14)'),
      'expected role="reference" to use --mf-analyzer-ref-fill token',
    );
    assert.ok(
      refCtx.ops.some((op) => op.type === 'stroke' && op.strokeStyle === 'rgba(148,163,184,0.45)'),
      'expected role="reference" to use --mf-analyzer-ref-stroke token',
    );
    assert.ok(
      refCtx.ops.some(
        (op) => op.type === 'stroke' && op.lineDash.length === 2 && op.lineDash[0] === 4,
      ),
      'expected tiltDbPerOct to stroke dashed tilt guide line',
    );
    assert.ok(
      refCtx.ops.some((op) => op.type === 'fillText' && op.text === '-4.5 dB/oct'),
      'expected tiltDbPerOct slope label',
    );
    const peakCallouts = refCtx.ops.filter(
      (op) => op.type === 'fillText' && /(Hz|k)\s+-?\d+dB/.test(op.text),
    );
    assert.ok(peakCallouts.length >= 1, 'expected peakLabels: true to render dB/Hz peak callouts');

    // Switching role to primary uses accent curve
    refSpec.setRole('primary');
    const cyan = THEME_PRESETS['manifold-slate'].palette.cyan.colour;
    assert.ok(
      refCtx.ops.some((op) => op.type === 'stroke' && op.strokeStyle === cyan),
      'expected primary role spectrum trace to use accent curve',
    );

    refSpec.destroy();
  } finally {
    dom.restore();
  }
});

test('mountKnob mode="encoder" renders full 360-degree sweep, wraps endlessly when wrap=true, emits onDelta, and toggles mode cleanly', () => {
  const dom = installRecordingDom();
  try {
    const root = dom.createElement('div');
    dom.body.append(root);
    applyTheme(root, 'manifold-slate');

    const captured = [];
    const unregister = registerControlStyle('knob', 'probe-encoder', (_ctx, state) => {
      captured.push({
        mode: state.mode,
        startAngle: state.startAngle,
        sweepAngle: state.sweepAngle,
        pointerAngle: state.pointerAngle,
        wrap: state.wrap,
        detents: state.detents,
        turns: state.turns,
      });
    });

    const el = dom.createElement('div');
    root.append(el);
    const deltas = [];
    const knob = mountKnob(el, {
      label: 'Phase',
      min: 0,
      max: 360,
      step: 30,
      value: 330,
      mode: 'encoder',
      wrap: true,
      detents: 12,
      turns: 1,
      variant: 'probe-encoder',
      onDelta: (d, v) => deltas.push([d, v]),
    });

    assert.equal(el.dataset.mfKnobMode, 'encoder');
    const first = captured.at(-1);
    assert.equal(first.mode, 'encoder');
    assert.ok(Math.abs(first.startAngle - -Math.PI * 0.5) < 1e-6);
    assert.ok(Math.abs(first.sweepAngle - Math.PI * 2) < 1e-6);
    assert.equal(first.wrap, true);
    assert.equal(first.detents, 12);

    // Stepping past max (330 + 30 = 360) wraps smoothly back to 0
    el.dispatch('keydown', { key: 'ArrowUp', preventDefault() {} });
    assert.equal(knob.getValue(), 0, 'encoder with wrap=true must wrap 330+30 -> 0');
    assert.deepEqual(deltas.at(-1), [30, 0]);

    // Stepping below min (0 - 30) wraps back to 330
    el.dispatch('keydown', { key: 'ArrowDown', preventDefault() {} });
    assert.equal(knob.getValue(), 330, 'encoder with wrap=true must wrap 0-30 -> 330');
    assert.deepEqual(deltas.at(-1), [-30, 330]);

    // Switching back to pot mode restores 270-degree sweep and clears dataset flag
    knob.setMode('pot');
    assert.equal(el.dataset.mfKnobMode, undefined);
    const potState = captured.at(-1);
    assert.equal(potState.mode, 'pot');
    assert.ok(Math.abs(potState.sweepAngle - Math.PI * 1.5) < 1e-6);

    knob.destroy();
    unregister();
  } finally {
    dom.restore();
  }
});
