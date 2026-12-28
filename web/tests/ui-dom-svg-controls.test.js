import assert from 'node:assert/strict';
import test from 'node:test';
import {
  applyTheme,
  attachPieModOverlay,
  createModulationSession,
  createTheme,
  getSvgControlStyle,
  mountButton,
  mountCompactSlider,
  mountDropdown,
  mountFader,
  mountKnob,
  mountMeter,
  mountNumberBox,
  mountPieDial,
  mountRadio,
  mountSegmented,
  mountToggle,
  registerControlStyle,
  registerTheme,
} from '../../packages/manifold/ui/index.js';

/**
 * Lightweight instrumented DOM harness that tracks:
 * - every `<canvas>` created
 * - every `ResizeObserver` instantiated
 * - every `getComputedStyle` call
 * - every DOM/SVG attribute & style mutation on a subtree
 */
function createInstrumentedDom() {
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  const prevRO = globalThis.ResizeObserver;
  const prevGCS = globalThis.getComputedStyle;
  const prevRAF = globalThis.requestAnimationFrame;
  const prevCAF = globalThis.cancelAnimationFrame;

  const stats = {
    canvasCount: 0,
    resizeObservers: 0,
    getComputedStyleCalls: 0,
    attrMutations: 0,
    styleMutations: 0,
    textMutations: 0,
  };

  class FakeStyle {
    constructor(owner) {
      this._owner = owner;
      this._props = new Map();
    }
    setProperty(k, v) {
      stats.styleMutations += 1;
      this._props.set(String(k), String(v));
    }
    getPropertyValue(k) {
      return this._props.get(String(k)) ?? '';
    }
    removeProperty(k) {
      stats.styleMutations += 1;
      this._props.delete(String(k));
    }
  }
  const styleProxy = (owner) =>
    new Proxy(new FakeStyle(owner), {
      get(target, prop) {
        if (prop in target) {
          const val = target[prop];
          return typeof val === 'function' ? val.bind(target) : val;
        }
        return target._props.get(String(prop)) ?? '';
      },
      set(target, prop, value) {
        stats.styleMutations += 1;
        target._props.set(String(prop), String(value));
        return true;
      },
    });

  class FakeClassList {
    constructor(el) {
      this._el = el;
      this._set = new Set();
    }
    add(...names) {
      for (const n of names) if (n) this._set.add(n);
      this._sync();
    }
    remove(...names) {
      for (const n of names) this._set.delete(n);
      this._sync();
    }
    toggle(name, force) {
      const has = this._set.has(name);
      const next = force === undefined ? !has : Boolean(force);
      if (next) this._set.add(name);
      else this._set.delete(name);
      this._sync();
      return next;
    }
    contains(name) {
      return this._set.has(name);
    }
    _sync() {
      this._el._className = [...this._set].join(' ');
    }
  }

  class FakeElement {
    constructor(tagName, ownerDocument, ns = null) {
      this.tagName = String(tagName).toUpperCase();
      this.namespaceURI = ns;
      this.ownerDocument = ownerDocument;
      this.children = [];
      this.parentElement = null;
      this.attributes = new Map();
      this.dataset = {};
      this.listeners = new Map();
      this.style = styleProxy(this);
      this.classList = new FakeClassList(this);
      this._className = '';
      this._textContent = '';
      this.tabIndex = -1;
      this.hidden = false;
      this.disabled = false;
      this.clientWidth = 96;
      this.clientHeight = 96;
      this.offsetParent = {};
      this.value = '';
      this.id = '';
    }
    get isConnected() {
      let cur = this;
      while (cur) {
        if (cur === this.ownerDocument.documentElement || cur === this.ownerDocument.body) {
          return true;
        }
        cur = cur.parentElement;
      }
      return false;
    }
    get className() {
      return this._className;
    }
    set className(val) {
      this._className = String(val ?? '');
      this.classList._set = new Set(this._className.split(/\s+/).filter(Boolean));
    }
    get textContent() {
      return this._textContent;
    }
    set textContent(val) {
      const next = String(val ?? '');
      if (next !== this._textContent) {
        stats.textMutations += 1;
        this._textContent = next;
      }
    }
    get firstChild() {
      return this.children[0] ?? null;
    }
    append(...nodes) {
      for (const n of nodes) this.appendChild(n);
    }
    appendChild(child) {
      if (!child) return child;
      if (child.parentElement) child.remove();
      child.parentElement = this;
      this.children.push(child);
      return child;
    }
    replaceChildren(...nodes) {
      for (const c of this.children) c.parentElement = null;
      this.children = [];
      this.append(...nodes);
    }
    remove() {
      if (!this.parentElement) return;
      const idx = this.parentElement.children.indexOf(this);
      if (idx >= 0) this.parentElement.children.splice(idx, 1);
      this.parentElement = null;
    }
    contains(node) {
      if (!node) return false;
      let cur = node;
      while (cur) {
        if (cur === this) return true;
        cur = cur.parentElement;
      }
      return false;
    }
    setAttribute(k, v) {
      const key = String(k);
      const val = String(v);
      if (this.attributes.get(key) !== val) {
        stats.attrMutations += 1;
        this.attributes.set(key, val);
      }
      if (key === 'id') this.id = val;
      if (key === 'class') this.className = val;
      if (key.startsWith('data-')) {
        const camel = key.slice(5).replace(/-([a-z])/g, (_, c) => c.toUpperCase());
        this.dataset[camel] = val;
      }
    }
    getAttribute(k) {
      return this.attributes.has(k) ? this.attributes.get(k) : null;
    }
    removeAttribute(k) {
      if (this.attributes.delete(k)) stats.attrMutations += 1;
    }
    hasAttribute(k) {
      return this.attributes.has(k);
    }
    matches(selector) {
      return selector.split(',').some((raw) => {
        const sel = raw.trim();
        if (!sel) return false;
        if (sel.startsWith('#')) return this.id === sel.slice(1);
        if (sel.startsWith('.')) return this.classList.contains(sel.slice(1));
        if (sel.startsWith('[') && sel.endsWith(']')) {
          const inner = sel.slice(1, -1);
          const eq = inner.indexOf('=');
          if (eq < 0) return this.hasAttribute(inner);
          const attr = inner.slice(0, eq).trim();
          const expected = inner
            .slice(eq + 1)
            .trim()
            .replace(/^['"]|['"]$/g, '');
          return this.getAttribute(attr) === expected;
        }
        return this.tagName === sel.toUpperCase();
      });
    }
    closest(selector) {
      let cur = this;
      while (cur) {
        if (cur.matches(selector)) return cur;
        cur = cur.parentElement;
      }
      return null;
    }
    querySelectorAll(selector) {
      const out = [];
      const walk = (node) => {
        for (const c of node.children) {
          if (c.matches(selector)) out.push(c);
          walk(c);
        }
      };
      walk(this);
      return out;
    }
    querySelector(selector) {
      return this.querySelectorAll(selector)[0] ?? null;
    }
    addEventListener(type, fn) {
      let list = this.listeners.get(type);
      if (!list) {
        list = [];
        this.listeners.set(type, list);
      }
      list.push(fn);
    }
    removeEventListener(type, fn) {
      const list = this.listeners.get(type);
      if (!list) return;
      const idx = list.indexOf(fn);
      if (idx >= 0) list.splice(idx, 1);
    }
    dispatchEvent(ev) {
      const event = {
        target: this,
        currentTarget: this,
        defaultPrevented: false,
        propagationStopped: false,
        preventDefault() {
          this.defaultPrevented = true;
        },
        stopPropagation() {
          this.propagationStopped = true;
        },
        ...ev,
      };
      let cur = this;
      while (cur && !event.propagationStopped) {
        event.currentTarget = cur;
        for (const fn of [...(cur.listeners.get(event.type) ?? [])]) {
          fn(event);
        }
        cur = cur.parentElement;
      }
      return !event.defaultPrevented;
    }
    click() {
      this.dispatchEvent({ type: 'click', button: 0 });
    }
    focus() {}
    blur() {}
    select() {}
    scrollIntoView() {}
    setPointerCapture() {}
    releasePointerCapture() {}
    getBoundingClientRect() {
      if (this.hidden || this.style.display === 'none') {
        return { left: 0, top: 0, right: 0, bottom: 0, width: 0, height: 0 };
      }
      const w = this.clientWidth || 80;
      const h = this.clientHeight || 80;
      return { left: 10, top: 10, right: 10 + w, bottom: 10 + h, width: w, height: h };
    }
    getContext() {
      return {
        setTransform() {},
        clearRect() {},
        save() {},
        restore() {},
        beginPath() {},
        closePath() {},
        moveTo() {},
        lineTo() {},
        arc() {},
        rect() {},
        roundRect() {},
        fill() {},
        stroke() {},
        clip() {},
        fillRect() {},
        strokeRect() {},
        fillText() {},
        measureText: (t) => ({ width: String(t ?? '').length * 6 }),
        createLinearGradient: () => ({ addColorStop() {} }),
        createRadialGradient: () => ({ addColorStop() {} }),
        setLineDash() {},
      };
    }
  }

  const doc = {
    documentElement: null,
    head: null,
    body: null,
    listeners: new Map(),
    createElement(tag) {
      if (String(tag).toLowerCase() === 'canvas') stats.canvasCount += 1;
      return new FakeElement(tag, doc, null);
    },
    createElementNS(ns, tag) {
      return new FakeElement(tag, doc, ns);
    },
    getElementById(id) {
      return doc.documentElement.querySelector(`#${id}`);
    },
    querySelector(sel) {
      return doc.documentElement.querySelector(sel);
    },
    querySelectorAll(sel) {
      return doc.documentElement.querySelectorAll(sel);
    },
    addEventListener(type, fn) {
      let list = doc.listeners.get(type);
      if (!list) {
        list = [];
        doc.listeners.set(type, list);
      }
      list.push(fn);
    },
    removeEventListener(type, fn) {
      const list = doc.listeners.get(type);
      if (!list) return;
      const idx = list.indexOf(fn);
      if (idx >= 0) list.splice(idx, 1);
    },
  };
  doc.documentElement = new FakeElement('html', doc);
  doc.head = new FakeElement('head', doc);
  doc.body = new FakeElement('body', doc);
  doc.documentElement.append(doc.head, doc.body);

  const win = {
    document: doc,
    devicePixelRatio: 2,
    innerWidth: 1440,
    innerHeight: 900,
    addEventListener() {},
    removeEventListener() {},
    getComputedStyle(el) {
      stats.getComputedStyleCalls += 1;
      return {
        position: 'relative',
        getPropertyValue: (k) => el?.style?.getPropertyValue?.(k) ?? '',
      };
    },
  };
  doc.defaultView = win;

  globalThis.document = doc;
  globalThis.window = win;
  globalThis.getComputedStyle = win.getComputedStyle;
  globalThis.ResizeObserver = class {
    constructor() {
      stats.resizeObservers += 1;
    }
    observe() {}
    unobserve() {}
    disconnect() {}
  };
  globalThis.requestAnimationFrame = () => 1;
  globalThis.cancelAnimationFrame = () => {};

  return {
    doc,
    win,
    stats,
    resetCounters() {
      stats.getComputedStyleCalls = 0;
      stats.attrMutations = 0;
      stats.styleMutations = 0;
      stats.textMutations = 0;
    },
    restore() {
      globalThis.document = prevDoc;
      globalThis.window = prevWin;
      globalThis.ResizeObserver = prevRO;
      globalThis.getComputedStyle = prevGCS;
      globalThis.requestAnimationFrame = prevRAF;
      globalThis.cancelAnimationFrame = prevCAF;
    },
  };
}

test('DOM+SVG Oracle: all 11 standard controls mount with 0 <canvas> and 0 ResizeObserver under built-in themes', () => {
  const env = createInstrumentedDom();
  try {
    applyTheme(env.doc.documentElement, 'manifold-slate');
    const handles = [];

    // 1. mountKnob across all 5 built-in variants + encoder mode + ring2
    for (const variant of ['default', 'bevel-cap', 'arc-pill', 'mini-arc', 'hero-ring']) {
      const el = env.doc.createElement('div');
      env.doc.body.append(el);
      handles.push(
        mountKnob(el, {
          label: `Knob ${variant}`,
          min: 0,
          max: 1,
          value: 0.5,
          variant,
          ring2: variant === 'hero-ring' ? { value: 0.4, color: 'amber' } : null,
        }),
      );
      assert.ok(el.querySelector('svg'), `mountKnob(${variant}) must render an inline <svg>`);
      assert.ok(
        el.querySelector('[data-mf-dial]'),
        `mountKnob(${variant}) must expose [data-mf-dial] for ring-hug anchoring`,
      );
    }
    const encEl = env.doc.createElement('div');
    env.doc.body.append(encEl);
    handles.push(mountKnob(encEl, { label: 'Enc', mode: 'encoder', value: 0.25, wrap: true }));

    // 2. mountDropdown (zero trigger canvas AND zero hidden overlay on body when closed!)
    const ddEl = env.doc.createElement('div');
    env.doc.body.append(ddEl);
    handles.push(mountDropdown(ddEl, { label: 'Filter', options: ['LP24', 'BP12', 'HP24'] }));
    assert.equal(
      env.doc.body.querySelectorAll('.mf-dropdown-overlay').length,
      0,
      'closed mountDropdown must NOT leave a hidden overlay in document.body',
    );

    // 3. mountCompactSlider
    const slEl = env.doc.createElement('div');
    env.doc.body.append(slEl);
    handles.push(mountCompactSlider(slEl, { label: 'Mix', min: 0, max: 1, value: 0.4 }));

    // 4. mountFader (console & rail)
    for (const variant of ['console', 'rail']) {
      const fEl = env.doc.createElement('div');
      env.doc.body.append(fEl);
      handles.push(mountFader(fEl, { label: 'Ch 1', value: -6, variant }));
    }

    // 5. mountPieDial
    const pieEl = env.doc.createElement('div');
    env.doc.body.append(pieEl);
    handles.push(mountPieDial(pieEl, { value: 0.4, bipolar: true, size: 22 }));
    assert.ok(pieEl.querySelector('svg'), 'mountPieDial must render an inline <svg>');

    // 6-11. mountToggle, mountButton, mountSegmented, mountRadio, mountNumberBox, mountMeter
    for (const style of ['led', 'switch', 'fill']) {
      const tEl = env.doc.createElement('div');
      env.doc.body.append(tEl);
      handles.push(mountToggle(tEl, { label: style, value: true, style }));
    }
    const btnEl = env.doc.createElement('div');
    env.doc.body.append(btnEl);
    handles.push(mountButton(btnEl, { label: 'Trigger' }));

    const segEl = env.doc.createElement('div');
    env.doc.body.append(segEl);
    handles.push(mountSegmented(segEl, { options: ['Saw', 'Pulse', 'Tri'], selected: 0 }));

    const radEl = env.doc.createElement('div');
    env.doc.body.append(radEl);
    handles.push(mountRadio(radEl, { options: ['Mono', 'Poly'], selected: 1 }));

    const numEl = env.doc.createElement('div');
    env.doc.body.append(numEl);
    handles.push(mountNumberBox(numEl, { label: 'Oct', min: -2, max: 2, step: 1, value: 0 }));

    const metEl = env.doc.createElement('div');
    env.doc.body.append(metEl);
    handles.push(mountMeter(metEl, { value: 0.6 }));

    assert.equal(env.stats.canvasCount, 0, 'standard controls must allocate 0 <canvas> elements');
    assert.equal(
      env.stats.resizeObservers,
      0,
      'standard controls must register 0 ResizeObserver instances',
    );

    for (const h of handles) h.destroy();
  } finally {
    env.restore();
  }
});

test('DOM+SVG Oracle: modulation dirty-gating + zero hot-path getComputedStyle on knob, slider, fader', () => {
  const env = createInstrumentedDom();
  try {
    applyTheme(env.doc.documentElement, 'manifold-slate');
    const kEl = env.doc.createElement('div');
    const sEl = env.doc.createElement('div');
    const fEl = env.doc.createElement('div');
    env.doc.body.append(kEl, sEl, fEl);

    const knob = mountKnob(kEl, { label: 'Cutoff', value: 0.5 });
    const slider = mountCompactSlider(sEl, { label: 'Drive', value: 0.5 });
    const fader = mountFader(fEl, { label: 'Out', value: 0 });

    // First real modulation update must not call getComputedStyle.
    env.resetCounters();
    knob.setModulationRange(0.2, 0.8, 'cyan');
    knob.setModulation(0.15, 'cyan');
    slider.setModulationRange(0.2, 0.8, 'cyan');
    slider.setModulation(0.15, 'cyan');
    fader.setModulationRange(0.2, 0.8, 'cyan');
    fader.setModulation(0.15, 'cyan');
    assert.equal(
      env.stats.getComputedStyleCalls,
      0,
      'hot-path setModulation/setModulationRange must never call getComputedStyle()',
    );

    // Identical repeat updates must produce ZERO DOM/SVG/style mutations!
    env.resetCounters();
    knob.setModulationRange(0.2, 0.8, 'cyan');
    knob.setModulation(0.15, 'cyan');
    slider.setModulationRange(0.2, 0.8, 'cyan');
    slider.setModulation(0.15, 'cyan');
    fader.setModulationRange(0.2, 0.8, 'cyan');
    fader.setModulation(0.15, 'cyan');
    assert.equal(
      env.stats.attrMutations + env.stats.styleMutations + env.stats.textMutations,
      0,
      'unchanged setModulation/setModulationRange must be a pure no-op',
    );

    // Clearing to null twice: second clear must be a pure no-op.
    knob.setModulationRange(null);
    slider.setModulationRange(null);
    fader.setModulationRange(null);
    env.resetCounters();
    knob.setModulationRange(null);
    slider.setModulationRange(null);
    fader.setModulationRange(null);
    assert.equal(
      env.stats.attrMutations + env.stats.styleMutations + env.stats.textMutations,
      0,
      'repeated null -> null setModulationRange must be a pure no-op',
    );

    knob.destroy();
    slider.destroy();
    fader.destroy();
  } finally {
    env.restore();
  }
});

test('DOM+SVG Oracle: lazy mountDropdown lifecycle, SVG skin registration, Canvas2D fallback, and pie-mod-overlay', () => {
  const env = createInstrumentedDom();
  try {
    applyTheme(env.doc.documentElement, 'manifold-slate');

    // 1. mountDropdown opens lazily, selects via DOM option, and unmounts on close.
    const ddEl = env.doc.createElement('div');
    env.doc.body.append(ddEl);
    let picked = null;
    const dd = mountDropdown(ddEl, {
      label: 'Mode',
      options: ['LP24', 'BP12', 'HP24'],
      onChange: (val, idx) => {
        picked = { val, idx };
      },
    });
    assert.equal(env.doc.body.querySelectorAll('.mf-dropdown-overlay').length, 0);
    ddEl.click();
    const overlay = env.doc.body.querySelector('.mf-dropdown-overlay');
    assert.ok(overlay, 'clicking dropdown must lazily mount .mf-dropdown-overlay');
    assert.equal(env.stats.canvasCount, 0, 'open dropdown overlay must use pure DOM, 0 canvases');
    const opts = overlay.querySelectorAll('.mf-dropdown-option');
    assert.equal(opts.length, 3);
    opts[2].click();
    assert.deepEqual(picked, { val: 2, idx: 2 });
    assert.equal(
      env.doc.body.querySelectorAll('.mf-dropdown-overlay').length,
      0,
      'selecting an option must unmount the lazy overlay',
    );
    dd.destroy();

    // 2. Programmatic SVG skin via registerControlStyle creates 0 canvases.
    let svgSkinUpdates = 0;
    const unregSvg = registerControlStyle('knob', 'oracle-svg-skin', {
      renderMode: 'svg',
      mount(host) {
        const marker = host.ownerDocument.createElement('div');
        marker.className = 'oracle-svg-marker';
        host.replaceChildren(marker);
        return {
          update(state) {
            svgSkinUpdates += 1;
            marker.textContent = state.valueText;
          },
        };
      },
    });
    assert.ok(getSvgControlStyle('knob', 'oracle-svg-skin'));
    const svgHost = env.doc.createElement('div');
    env.doc.body.append(svgHost);
    const svgKnob = mountKnob(svgHost, { value: 0.4, variant: 'oracle-svg-skin' });
    assert.ok(svgSkinUpdates >= 1, 'SVG skin update() must run on mount');
    assert.equal(env.stats.canvasCount, 0, 'SVG skin must allocate 0 canvases');
    svgKnob.destroy();
    unregSvg();

    // 3. Legacy Canvas2D fallback (theme.renderers.knob) lazily allocates canvas ONLY when requested.
    let customRendererCalls = 0;
    const customTheme = createTheme('manifold-slate', {
      id: 'oracle-canvas-skin-theme',
      name: 'Oracle Canvas Skin',
      renderers: {
        knob(_ctx, _state) {
          customRendererCalls += 1;
        },
      },
    });
    registerTheme('oracle-canvas-skin-theme', customTheme);
    const themedHost = env.doc.createElement('div');
    applyTheme(themedHost, 'oracle-canvas-skin-theme');
    const fallbackEl = env.doc.createElement('div');
    themedHost.append(fallbackEl);
    env.doc.body.append(themedHost);
    const fallbackKnob = mountKnob(fallbackEl, { label: 'Legacy', value: 0.5 });
    assert.ok(customRendererCalls >= 1, 'theme.renderers.knob must still be invoked as fallback');
    assert.equal(env.stats.canvasCount, 1, 'only the legacy Canvas2D fallback should create 1 canvas');
    fallbackKnob.destroy();

    // 4. pie-mod-overlay skips hidden-tab targets & anchors ring-hug to [data-mf-dial].
    const hiddenCell = env.doc.createElement('div');
    hiddenCell.hidden = true;
    hiddenCell.offsetParent = null;
    env.doc.body.append(hiddenCell);
    let hiddenRangeCalls = 0;
    const session = createModulationSession({
      getSources: () => [{ id: 'lfo1', label: 'LFO 1', colour: 'cyan' }],
      getTargets: () => [{ id: 'cutoff', label: 'Cutoff', min: 0, max: 1, defaultValue: 0.5 }],
      getRoutes: () => [{ sourceId: 'lfo1', targetId: 'cutoff', amount: 0.4, bipolar: false }],
      getTargetValue: () => 0.5,
    });
    const overlayCtrl = attachPieModOverlay(session, { dotOffset: 'ring-hug' });
    overlayCtrl.registerTarget('cutoff', hiddenCell, {
      setModulationRange() {
        hiddenRangeCalls += 1;
      },
    });
    session.setSelectedSource('lfo1');
    assert.equal(
      hiddenRangeCalls,
      0,
      'pie-mod-overlay must not push setModulationRange onto hidden-tab controls',
    );
    overlayCtrl.destroy();
  } finally {
    env.restore();
  }
});
