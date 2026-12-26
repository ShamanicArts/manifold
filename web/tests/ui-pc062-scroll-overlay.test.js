import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  mountScrollRegion,
  mountSpineSection,
  mountTabRail,
} from '../../packages/manifold/ui/layout-primitives.js';
import { openPageOverlay } from '../../packages/manifold/ui/overlays.js';
import { attachPieModOverlay } from '../../packages/manifold/ui/pie-mod-overlay.js';

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');

function createTestDom({ width = 1280, height = 720 } = {}) {
  const winListeners = new Map();
  const resizeObservers = [];
  const mutationObservers = [];

  const win = {
    innerWidth: width,
    innerHeight: height,
    addEventListener(type, fn, capture = false) {
      const key = `${type}:${Boolean(capture)}`;
      if (!winListeners.has(key)) winListeners.set(key, new Set());
      winListeners.get(key).add(fn);
    },
    removeEventListener(type, fn, capture = false) {
      const key = `${type}:${Boolean(capture)}`;
      winListeners.get(key)?.delete(fn);
    },
    dispatchEvent(event) {
      const type = event.type;
      for (const capture of [true, false]) {
        const key = `${type}:${capture}`;
        for (const fn of [...(winListeners.get(key) ?? [])]) {
          fn(event);
        }
      }
    },
    getComputedStyle(el) {
      return {
        position: el?.style?.position || 'static',
        getPropertyValue: (k) => el?.style?.getPropertyValue?.(k) ?? '',
      };
    },
  };

  function makeClassList(el) {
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
  }

  function makeStyle() {
    const props = new Map();
    return {
      _props: props,
      setProperty(k, v) {
        props.set(k, String(v));
      },
      getPropertyValue(k) {
        return props.get(k) ?? '';
      },
      removeProperty(k) {
        props.delete(k);
      },
    };
  }

  function matchesSimpleSelector(el, selector) {
    const sel = selector.trim();
    if (!sel) return false;
    if (sel.startsWith('#')) return el.id === sel.slice(1);
    if (sel.startsWith('.')) return el.classList.contains(sel.slice(1));
    if (sel.includes(':not([disabled])')) {
      const base = sel.replace(':not([disabled])', '').trim();
      return !el.disabled && matchesSimpleSelector(el, base);
    }
    if (sel === '[tabindex]:not([tabindex="-1"])') {
      return el.tabIndex >= 0 && el.getAttribute('tabindex') !== '-1';
    }
    if (sel.startsWith('[')) {
      const m = sel.match(/^\[([^\]=]+)(?:="([^"]*)")?\]$/);
      if (!m) return false;
      const [, attr, val] = m;
      if (val === undefined) return el.hasAttribute(attr);
      return el.getAttribute(attr) === val;
    }
    const attrTag = sel.match(/^([a-z0-9_-]+)\[([^\]]+)\]$/i);
    if (attrTag) {
      return (
        el.tagName === attrTag[1].toUpperCase() && matchesSimpleSelector(el, `[${attrTag[2]}]`)
      );
    }
    return el.tagName === sel.toUpperCase();
  }

  function matchesSelector(el, selectorList) {
    return selectorList.split(',').some((part) => matchesSimpleSelector(el, part));
  }

  function createElement(tag) {
    const listeners = new Map();
    const attrs = new Map();
    let textContent = '';
    const el = {
      nodeType: 1,
      tagName: String(tag).toUpperCase(),
      id: '',
      children: [],
      parentElement: null,
      ownerDocument: null,
      dataset: {},
      hidden: false,
      disabled: false,
      inert: false,
      tabIndex: -1,
      value: '',
      type: '',
      placeholder: '',
      clientWidth: 200,
      clientHeight: 120,
      offsetWidth: 200,
      offsetHeight: 120,
      offsetTop: 0,
      offsetLeft: 0,
      scrollWidth: 200,
      scrollHeight: 120,
      scrollTop: 0,
      scrollLeft: 0,
      width: 0,
      height: 0,
      _rect: null,
      _className: '',
      _scrollCalls: [],
      style: makeStyle(),
      get offsetParent() {
        return el.hidden ? null : {};
      },
      get isConnected() {
        let cur = el;
        while (cur) {
          if (cur === doc.documentElement) return true;
          cur = cur.parentElement;
        }
        return false;
      },
      get className() {
        return el._className;
      },
      set className(v) {
        el.classList.reset(v);
      },
      get textContent() {
        if (el.children.length === 0) return textContent;
        return textContent + el.children.map((c) => c.textContent).join('');
      },
      set textContent(v) {
        textContent = String(v ?? '');
        el.children.length = 0;
      },
      setAttribute(k, v) {
        const s = String(v);
        attrs.set(k, s);
        if (k === 'id') el.id = s;
        if (k === 'class') el.classList.reset(s);
        if (k === 'tabindex') el.tabIndex = Number(s);
      },
      getAttribute(k) {
        if (k === 'id' && el.id) return el.id;
        return attrs.has(k) ? attrs.get(k) : null;
      },
      hasAttribute(k) {
        return attrs.has(k) || (k === 'id' && Boolean(el.id));
      },
      removeAttribute(k) {
        attrs.delete(k);
        if (k === 'id') el.id = '';
      },
      appendChild(child) {
        if (!child) return child;
        if (child.parentElement) child.remove();
        child.parentElement = el;
        el.children.push(child);
        return child;
      },
      append(...nodes) {
        for (const n of nodes) el.appendChild(n);
      },
      replaceChildren(...nodes) {
        for (const c of el.children) c.parentElement = null;
        el.children.length = 0;
        textContent = '';
        for (const n of nodes) el.appendChild(n);
      },
      remove() {
        if (!el.parentElement) return;
        const idx = el.parentElement.children.indexOf(el);
        if (idx >= 0) el.parentElement.children.splice(idx, 1);
        el.parentElement = null;
      },
      contains(target) {
        let cur = target;
        while (cur) {
          if (cur === el) return true;
          cur = cur.parentElement;
        }
        return false;
      },
      closest(sel) {
        let cur = el;
        while (cur) {
          if (matchesSelector(cur, sel)) return cur;
          cur = cur.parentElement;
        }
        return null;
      },
      querySelectorAll(sel) {
        const out = [];
        const walk = (node) => {
          for (const child of node.children) {
            if (matchesSelector(child, sel)) out.push(child);
            walk(child);
          }
        };
        walk(el);
        return out;
      },
      querySelector(sel) {
        return el.querySelectorAll(sel)[0] ?? null;
      },
      addEventListener(type, fn) {
        if (!listeners.has(type)) listeners.set(type, new Set());
        listeners.get(type).add(fn);
      },
      removeEventListener(type, fn) {
        listeners.get(type)?.delete(fn);
      },
      dispatchEvent(event) {
        const ev = {
          defaultPrevented: false,
          propagationStopped: false,
          target: el,
          currentTarget: el,
          preventDefault() {
            this.defaultPrevented = true;
          },
          stopPropagation() {
            this.propagationStopped = true;
          },
          ...event,
        };
        let cur = el;
        while (cur && !ev.propagationStopped) {
          ev.currentTarget = cur;
          const set = cur._listeners?.get(ev.type);
          if (set) {
            for (const fn of [...set]) fn(ev);
          }
          cur = cur.parentElement;
        }
        return ev;
      },
      click() {
        if (el.disabled) return;
        el.dispatchEvent({ type: 'click' });
      },
      focus() {
        doc.activeElement = el;
      },
      scrollTo(arg0, arg1) {
        el._scrollCalls.push(arg1 === undefined ? arg0 : { left: arg0, top: arg1 });
      },
      getBoundingClientRect() {
        if (el._rect) return el._rect;
        const left = Number.parseFloat(el.style.left) || 0;
        const top = Number.parseFloat(el.style.top) || 0;
        const w = el.offsetWidth || el.clientWidth || 0;
        const h = el.offsetHeight || el.clientHeight || 0;
        return { left, top, right: left + w, bottom: top + h, width: w, height: h };
      },
      getContext(kind) {
        if (kind !== '2d') return null;
        if (!el._ctx2d) {
          const ops = [];
          el._ctx2d = {
            ops,
            save() {},
            restore() {},
            setTransform() {},
            clearRect() {},
            beginPath() {},
            arc() {},
            moveTo() {},
            lineTo() {},
            closePath() {},
            stroke() {},
            fill() {},
            fillRect() {},
          };
        }
        return el._ctx2d;
      },
      _listeners: listeners,
    };
    el.classList = makeClassList(el);
    el.ownerDocument = doc;
    return el;
  }

  class FakeResizeObserver {
    constructor(cb) {
      this._cb = cb;
      this.targets = new Set();
      this.disconnected = false;
      resizeObservers.push(this);
    }
    observe(target) {
      this.targets.add(target);
    }
    unobserve(target) {
      this.targets.delete(target);
    }
    disconnect() {
      this.disconnected = true;
      this.targets.clear();
    }
    trigger() {
      if (!this.disconnected) this._cb([]);
    }
  }

  class FakeMutationObserver {
    constructor(cb) {
      this._cb = cb;
      this.target = null;
      this.options = null;
      this.disconnected = false;
      mutationObservers.push(this);
    }
    observe(target, options) {
      this.target = target;
      this.options = options;
    }
    disconnect() {
      this.disconnected = true;
    }
    trigger() {
      if (!this.disconnected) this._cb([]);
    }
  }

  win.MutationObserver = FakeMutationObserver;

  const doc = {
    defaultView: win,
    activeElement: null,
    documentElement: null,
    head: null,
    body: null,
    createElement,
    createElementNS(_ns, tag) {
      return createElement(tag);
    },
    getElementById(id) {
      return doc.documentElement.querySelector(`#${id}`);
    },
    querySelectorAll(sel) {
      return doc.documentElement.querySelectorAll(sel);
    },
    querySelector(sel) {
      return doc.documentElement.querySelector(sel);
    },
  };

  doc.documentElement = createElement('html');
  doc.head = createElement('head');
  doc.body = createElement('body');
  doc.documentElement.append(doc.head, doc.body);

  const prev = {
    document: globalThis.document,
    window: globalThis.window,
    ResizeObserver: globalThis.ResizeObserver,
    MutationObserver: globalThis.MutationObserver,
    requestAnimationFrame: globalThis.requestAnimationFrame,
    cancelAnimationFrame: globalThis.cancelAnimationFrame,
    devicePixelRatio: globalThis.devicePixelRatio,
  };

  globalThis.document = doc;
  globalThis.window = win;
  globalThis.ResizeObserver = FakeResizeObserver;
  globalThis.MutationObserver = FakeMutationObserver;
  globalThis.requestAnimationFrame = (fn) => {
    fn();
    return 1;
  };
  globalThis.cancelAnimationFrame = () => {};
  globalThis.devicePixelRatio = 1;

  return {
    doc,
    win,
    resizeObservers,
    mutationObservers,
    restore() {
      globalThis.document = prev.document;
      globalThis.window = prev.window;
      globalThis.ResizeObserver = prev.ResizeObserver;
      globalThis.MutationObserver = prev.MutationObserver;
      globalThis.requestAnimationFrame = prev.requestAnimationFrame;
      globalThis.cancelAnimationFrame = prev.cancelAnimationFrame;
      globalThis.devicePixelRatio = prev.devicePixelRatio;
    },
  };
}

test('PC-062a mountScrollRegion: snap card + snapSelector, refresh & MutationObserver re-application', () => {
  const env = createTestDom();
  try {
    const host = env.doc.createElement('div');
    env.doc.body.appendChild(host);

    const wrap = env.doc.createElement('div');
    wrap.className = 'card-list';
    const card1 = env.doc.createElement('article');
    card1.className = 'preset-card';
    const card2 = env.doc.createElement('article');
    card2.className = 'preset-card';
    wrap.append(card1, card2);

    const region = mountScrollRegion(host, {
      axis: 'y',
      snap: 'card',
      snapSelector: '.preset-card',
      content: wrap,
    });

    assert.equal(region.element.getAttribute('data-snap'), 'card');
    assert.equal(region.element.getAttribute('data-snap-selector'), '.preset-card');
    assert.equal(card1.getAttribute('data-mf-snap-item'), 'true');
    assert.equal(card1.style.scrollSnapAlign, 'start');
    assert.equal(card1.style.getPropertyValue('scroll-snap-align'), 'start');
    assert.equal(card2.getAttribute('data-mf-snap-item'), 'true');

    // Dynamically appended card receives scroll-snap-align on MutationObserver / refresh()
    const card3 = env.doc.createElement('article');
    card3.className = 'preset-card';
    wrap.appendChild(card3);
    assert.equal(card3.getAttribute('data-mf-snap-item'), null);
    for (const mo of env.mutationObservers) mo.trigger();
    assert.equal(card3.getAttribute('data-mf-snap-item'), 'true');
    assert.equal(card3.style.scrollSnapAlign, 'start');

    // Refresh also catches new cards without MutationObserver trigger
    const card4 = env.doc.createElement('article');
    card4.className = 'preset-card';
    wrap.appendChild(card4);
    region.refresh();
    assert.equal(card4.getAttribute('data-mf-snap-item'), 'true');
    assert.equal(card4.style.scrollSnapAlign, 'start');

    // Verify injected CSS contains scroll-snap-type proximity & scroll-padding rules
    const styleEl = env.doc.getElementById('mf-layout-primitives-style');
    assert.ok(styleEl);
    assert.match(styleEl.textContent, /scroll-snap-type:\s*y proximity/);
    assert.match(styleEl.textContent, /scroll-snap-type:\s*x proximity/);
    assert.match(styleEl.textContent, /scroll-padding-block:\s*8px/);
    assert.match(styleEl.textContent, /scroll-padding-inline:\s*8px/);
    assert.match(styleEl.textContent, /scroll-snap-align:\s*start/);

    region.destroy();
    assert.ok(env.mutationObservers.every((mo) => mo.disconnected));
  } finally {
    env.restore();
  }
});

test('PC-062a mountScrollRegion: indicator bar & chip (visibility, count text, click-to-scroll, hides at end) and fade gutter/none', () => {
  const env = createTestDom();
  try {
    // 1. indicator: 'bar' + fade: 'gutter'
    const barHost = env.doc.createElement('div');
    env.doc.body.appendChild(barHost);
    const barRegion = mountScrollRegion(barHost, {
      axis: 'y',
      indicator: 'bar',
      fade: 'gutter',
    });
    assert.equal(barRegion.element.getAttribute('data-indicator'), 'bar');
    assert.equal(barRegion.element.getAttribute('data-fade'), 'gutter');
    assert.equal(barRegion.chip, null, 'bar indicator does not mount a chip');
    assert.equal(
      barRegion.element.style.getPropertyValue('--scroll-fade-size'),
      '8px',
      'gutter fade defaults to 8px matching padding',
    );
    const styleEl = env.doc.getElementById('mf-layout-primitives-style');
    assert.match(styleEl.textContent, /scrollbar-width:\s*thin/);
    assert.match(styleEl.textContent, /scrollbar-color:\s*var\(--mf-border-strong\)\s*transparent/);
    assert.match(styleEl.textContent, /padding-block:\s*var\(--scroll-fade-size,\s*8px\)/);
    assert.match(styleEl.textContent, /padding-inline:\s*var\(--scroll-fade-size,\s*8px\)/);
    barRegion.destroy();

    // 2. indicator: 'chip' with 5 cards (2 visible, 3 clipped) + fade: 'none'
    const chipHost = env.doc.createElement('div');
    env.doc.body.appendChild(chipHost);
    const cards = [];
    const chipRegion = mountScrollRegion(chipHost, {
      axis: 'y',
      snap: 'card',
      indicator: 'chip',
      fade: 'none',
      content: (vp) => {
        for (let i = 0; i < 5; i++) {
          const card = env.doc.createElement('div');
          card.className = 'item-card';
          card.offsetTop = i * 60;
          card.offsetHeight = 60;
          card.clientHeight = 60;
          card._rect = {
            left: 0,
            top: i * 60,
            right: 200,
            bottom: (i + 1) * 60,
            width: 200,
            height: 60,
          };
          cards.push(card);
          vp.appendChild(card);
        }
      },
    });

    assert.ok(chipRegion.chip, 'chip element mounted');
    assert.equal(chipRegion.chip.getAttribute('data-mf-surface'), 'well');
    assert.equal(chipRegion.element.getAttribute('data-fade'), 'none');

    // Configure viewport showing first 2 cards (120px of 300px)
    chipRegion.viewport.clientHeight = 120;
    chipRegion.viewport.scrollHeight = 300;
    chipRegion.viewport.scrollTop = 0;
    chipRegion.viewport._rect = {
      left: 0,
      top: 0,
      right: 200,
      bottom: 120,
      width: 200,
      height: 120,
    };
    const snap0 = chipRegion.updateFades();

    assert.equal(snap0.canScrollEnd, true);
    assert.equal(snap0.clippedCount, 3);
    assert.equal(
      chipRegion.element.getAttribute('data-fade-end'),
      'false',
      'fade: none disables edge fade attributes while chip remains active',
    );
    assert.equal(chipRegion.chip.hidden, false);
    assert.equal(chipRegion.chip.getAttribute('data-visible'), 'true');
    assert.equal(chipRegion.chip.textContent, '▾ 3 more');

    // Clicking chip scrolls smoothly forward to next clipped item / viewport page (top = 120)
    chipRegion.chip.click();
    assert.equal(chipRegion.viewport.scrollTop, 120);
    assert.equal(chipRegion.viewport._scrollCalls.at(-1).behavior, 'smooth');
    assert.equal(chipRegion.viewport._scrollCalls.at(-1).top, 120);

    // Update rects to reflect scrolled position (120px scrolled -> only card 4 clipped)
    cards.forEach((card, i) => {
      card._rect = {
        left: 0,
        top: i * 60 - 120,
        right: 200,
        bottom: (i + 1) * 60 - 120,
        width: 200,
        height: 60,
      };
    });
    const snap1 = chipRegion.updateFades();
    assert.equal(snap1.clippedCount, 1);
    assert.equal(chipRegion.chip.textContent, '▾ 1 more');
    assert.equal(chipRegion.chip.hidden, false);

    // Clicking chip again reaches scroll end (top = 180) and hides chip
    chipRegion.chip.click();
    assert.equal(chipRegion.viewport.scrollTop, 180);
    assert.equal(chipRegion.chip.hidden, true);
    assert.equal(chipRegion.chip.getAttribute('data-visible'), 'false');

    // Unmeasured text content falls back cleanly to '▾ More'
    const fallbackHost = env.doc.createElement('div');
    env.doc.body.appendChild(fallbackHost);
    const fbRegion = mountScrollRegion(fallbackHost, {
      axis: 'y',
      indicator: 'chip',
      content: 'Long scrollable plain text',
    });
    fbRegion.viewport.clientHeight = 100;
    fbRegion.viewport.scrollHeight = 280;
    fbRegion.viewport.scrollTop = 0;
    fbRegion.updateFades();
    assert.equal(fbRegion.chip.hidden, false);
    assert.equal(fbRegion.chip.textContent, '▾ More');

    chipRegion.destroy();
    fbRegion.destroy();
  } finally {
    env.restore();
  }
});

test('PC-062b layout-primitives: disabled spine sections & tab-rail items use desaturated disabled tokens instead of low opacity', async () => {
  const src = await readFile(
    resolve(REPO_ROOT, 'packages/manifold/ui/layout-primitives.js'),
    'utf8',
  );

  // Verify no low-opacity dimming rules remain on disabled spine body or disabled tab rail item
  assert.equal(
    /\.mf-spine-section\[data-enabled='false'\]\s+\.mf-spine-body\s*\{[^}]*opacity\s*:/s.test(src),
    false,
    'disabled spine body must not dim via opacity',
  );
  assert.equal(
    /\.mf-tab-rail-item\[disabled\]\s*\{[^}]*opacity\s*:/s.test(src),
    false,
    'disabled tab-rail item must not dim via opacity',
  );

  // Verify desaturated disabled ink + well disabled ink tokens are used
  assert.match(src, /var\(--mf-ink-disabled,\s*var\(--mf-text-muted\)\)/);
  assert.match(src, /var\(--mf-well-ink-disabled,\s*var\(--mf-well-text-muted\)\)/);
  assert.match(src, /var\(--mf-surface-disabled,/);

  // Mount disabled spine & tab rail to verify DOM state stays intact
  const env = createTestDom();
  try {
    const spineHost = env.doc.createElement('div');
    const railHost = env.doc.createElement('div');
    env.doc.body.append(spineHost, railHost);
    const spine = mountSpineSection(spineHost, { label: 'Bypassed', enabled: false });
    assert.equal(spine.element.getAttribute('data-enabled'), 'false');
    const rail = mountTabRail(railHost, {
      items: [
        { id: 'a', label: 'Active' },
        { id: 'b', label: 'Disabled', disabled: true },
      ],
    });
    const disabledBtn = rail.element.querySelector('[data-tab-id="b"]');
    assert.equal(disabledBtn.disabled, true);
    assert.equal(disabledBtn.getAttribute('aria-disabled'), 'true');
    spine.destroy();
    rail.destroy();
  } finally {
    env.restore();
  }
});

test('PC-062d/e openPageOverlay: scopes default inert to rootEl, protects options.trigger & keep, supports inertScope: document, restores exact previous state', () => {
  const env = createTestDom();
  try {
    const topNav = env.doc.createElement('nav');
    topNav.id = 'global-nav';
    topNav.setAttribute('aria-hidden', 'false');
    const presetTrigger = env.doc.createElement('button');
    presetTrigger.id = 'preset-trigger';
    topNav.append(presetTrigger);

    const keyboardFooter = env.doc.createElement('footer');
    keyboardFooter.id = 'bottom-keyboard';

    const alreadyInertPanel = env.doc.createElement('aside');
    alreadyInertPanel.inert = true;
    alreadyInertPanel.setAttribute('aria-hidden', 'true');

    const workspace = env.doc.createElement('div');
    const header = env.doc.createElement('header');
    header.id = 'pinned-header';

    const dockWrapper = env.doc.createElement('div');
    dockWrapper.className = 'dock-wrapper';
    const transport = env.doc.createElement('div');
    transport.id = 'transport-dock';
    const dockSibling = env.doc.createElement('button');
    dockSibling.id = 'dock-sibling';
    dockWrapper.append(transport, dockSibling);

    const underlyingTabs = env.doc.createElement('div');
    underlyingTabs.id = 'underlying-tabs';

    workspace.append(header, dockWrapper, underlyingTabs);
    env.doc.body.append(topNav, alreadyInertPanel, workspace, keyboardFooter);

    // 1. Default scoped overlay on sub-container (rootEl !== document.body):
    //    siblings INSIDE workspace become inert, while outer header/trigger & keyboard stay live!
    const scopedOverlay = openPageOverlay(workspace, 'Preset Browser', {
      keep: [header, '#transport-dock'],
      trigger: presetTrigger,
      label: 'Presets',
    });

    assert.equal(underlyingTabs.inert, true);
    assert.equal(underlyingTabs.getAttribute('aria-hidden'), 'true');
    assert.equal(dockSibling.inert, true);
    assert.equal(dockSibling.getAttribute('aria-hidden'), 'true');
    assert.equal(topNav.inert, false, 'outer header stays live for root-scoped overlay');
    assert.equal(topNav.getAttribute('aria-hidden'), 'false');
    assert.equal(presetTrigger.inert, false, 'options.trigger must never be marked inert');
    assert.equal(keyboardFooter.inert, false, 'outer keyboard stays live for root-scoped overlay');
    assert.equal(alreadyInertPanel.inert, true);

    assert.equal(scopedOverlay.element.inert, false);
    assert.equal(header.inert, false);
    assert.equal(transport.inert, false);
    assert.equal(dockWrapper.inert, false, 'ancestor of kept element must NOT be inert');

    scopedOverlay.close();
    assert.equal(underlyingTabs.inert, false);
    assert.equal(underlyingTabs.getAttribute('aria-hidden'), null);
    assert.equal(dockSibling.inert, false);
    assert.equal(dockSibling.getAttribute('aria-hidden'), null);

    // 2. Explicit inertScope: 'document' marks outer siblings inert EXCEPT options.trigger & its ancestors
    const docOverlay = openPageOverlay(workspace, 'Modal Content', {
      keep: [header, '#transport-dock'],
      trigger: presetTrigger,
      inertScope: 'document',
      label: 'Settings',
    });

    assert.equal(underlyingTabs.inert, true);
    assert.equal(dockSibling.inert, true);
    assert.equal(keyboardFooter.inert, true);
    assert.equal(keyboardFooter.getAttribute('aria-hidden'), 'true');
    assert.equal(
      topNav.inert,
      false,
      'ancestor of options.trigger stays live even in document scope',
    );
    assert.equal(presetTrigger.inert, false, 'options.trigger stays live even in document scope');
    assert.equal(alreadyInertPanel.inert, true);

    // Close restores EXACT previous inert boolean & aria-hidden attribute values
    docOverlay.close();
    assert.equal(underlyingTabs.inert, false);
    assert.equal(underlyingTabs.getAttribute('aria-hidden'), null);
    assert.equal(dockSibling.inert, false);
    assert.equal(dockSibling.getAttribute('aria-hidden'), null);
    assert.equal(keyboardFooter.inert, false);
    assert.equal(keyboardFooter.getAttribute('aria-hidden'), null);
    assert.equal(topNav.inert, false);
    assert.equal(topNav.getAttribute('aria-hidden'), 'false', 'restores prior aria-hidden="false"');
    assert.equal(alreadyInertPanel.inert, true, 'restores prior inert=true');
    assert.equal(
      alreadyInertPanel.getAttribute('aria-hidden'),
      'true',
      'restores prior aria-hidden="true"',
    );

    // 3. Also verify destroy() alias restores cleanly
    const overlay2 = openPageOverlay(workspace, 'Second Overlay', { keep: [header] });
    assert.equal(underlyingTabs.inert, true);
    overlay2.destroy();
    assert.equal(overlay2.isOpen(), false);
    assert.equal(underlyingTabs.inert, false);
    assert.equal(underlyingTabs.getAttribute('aria-hidden'), null);
  } finally {
    env.restore();
  }
});

test('PC-062d attachPieModOverlay: maxInlinePies default 1 (+N badge for 3 routes), honors maxInlinePies: 2, and dotOffset positioning', () => {
  const env = createTestDom();
  try {
    const sources = [
      { id: 'lfo1', label: 'LFO 1', short: 'L1', colour: 'var(--mf-cyan)' },
      { id: 'env1', label: 'Env 1', short: 'E1', colour: 'var(--mf-amber)' },
      { id: 'vel', label: 'Velocity', short: 'VEL', colour: 'var(--mf-pink)' },
    ];
    const targets = [{ id: 'cutoff', label: 'Cutoff', min: 20, max: 20000, def: 1000 }];
    const routes = [
      { sourceId: 'lfo1', targetId: 'cutoff', amount: 0.4, bipolar: false, enabled: true },
      { sourceId: 'env1', targetId: 'cutoff', amount: 0.25, bipolar: true, enabled: true },
      { sourceId: 'vel', targetId: 'cutoff', amount: -0.2, bipolar: false, enabled: true },
    ];
    const makeAdapter = () => ({
      getSources: () => sources,
      getTargets: () => targets,
      getRoutes: () => routes,
      getTargetNorm: () => 0.5,
      getTargetValue: () => 1000,
    });

    // 1. Default maxInlinePies (1) + default dotOffset (top: 2px; right: 2px)
    const cell1 = env.doc.createElement('div');
    cell1._rect = { left: 40, top: 40, right: 110, bottom: 120, width: 70, height: 80 };
    env.doc.body.appendChild(cell1);

    const ov1 = attachPieModOverlay({
      adapter: makeAdapter(),
      document: env.doc,
      window: env.win,
      mountTarget: env.doc.body,
    });
    ov1.registerTarget('cutoff', cell1);

    const dots1 = cell1.querySelector('.mf-mod-presence-dots');
    assert.ok(dots1);
    assert.equal(dots1.style.top, '2px');
    assert.equal(dots1.style.right, '2px');

    // Hovering target with 3 routes renders 1 pie + '+2' overflow badge
    cell1.dispatchEvent({ type: 'pointerenter' });
    const layer1 = env.doc.body.querySelector('.mf-mod-pie-layer');
    assert.equal(layer1.querySelectorAll('.mf-mod-floating-pie').length, 1);
    const badge1 = layer1.querySelector('.mf-mod-overflow-badge');
    assert.ok(badge1, 'renders overflow count pill for hidden routes');
    assert.equal(badge1.textContent, '+2');
    assert.equal(badge1.getAttribute('data-mod-overflow-count'), '2');

    // Verify 9px compact badge CSS is injected
    const modStyle = env.doc.getElementById('mf-pie-mod-overlay-style');
    assert.ok(modStyle);
    assert.match(modStyle.textContent, /\.mf-mod-overflow-badge[\s\S]*font-size:\s*9px/);

    // Clicking the '+2' pill opens the target context menu
    badge1.click();
    const ctxMenu = env.doc.body.querySelector('.mf-ctx-menu');
    assert.ok(ctxMenu, 'clicking +N overflow badge opens target route menu');
    ctxMenu.remove();
    ov1.destroy();

    // 2. maxInlinePies: 2 + custom dotOffset { top: 6, right: 8 }
    const cell2 = env.doc.createElement('div');
    cell2._rect = { left: 40, top: 40, right: 110, bottom: 120, width: 70, height: 80 };
    env.doc.body.appendChild(cell2);

    const ov2 = attachPieModOverlay({
      adapter: makeAdapter(),
      maxInlinePies: 2,
      dotOffset: { top: 6, right: 8 },
      document: env.doc,
      window: env.win,
      mountTarget: env.doc.body,
    });
    ov2.registerTarget('cutoff', cell2);

    const dots2 = cell2.querySelector('.mf-mod-presence-dots');
    assert.equal(dots2.style.top, '6px');
    assert.equal(dots2.style.right, '8px');
    assert.equal(dots2.getAttribute('data-dot-offset'), 'custom');

    cell2.dispatchEvent({ type: 'pointerenter' });
    const layer2 = env.doc.body.querySelector('.mf-mod-pie-layer');
    assert.equal(layer2.querySelectorAll('.mf-mod-floating-pie').length, 2);
    const badge2 = layer2.querySelector('.mf-mod-overflow-badge');
    assert.ok(badge2);
    assert.equal(badge2.textContent, '+1');
    ov2.destroy();

    // 3. dotOffset: 'ring-hug' anchors cleanly to knob canvas ring inside wider cell
    const cell3 = env.doc.createElement('div');
    cell3._rect = { left: 20, top: 20, right: 100, bottom: 110, width: 80, height: 90 };
    const knobCanvas = env.doc.createElement('canvas');
    knobCanvas._rect = { left: 32, top: 26, right: 88, bottom: 82, width: 56, height: 56 };
    cell3.appendChild(knobCanvas);
    env.doc.body.appendChild(cell3);

    const ov3 = attachPieModOverlay({
      adapter: makeAdapter(),
      dotOffset: 'ring-hug',
      document: env.doc,
      window: env.win,
      mountTarget: env.doc.body,
    });
    ov3.registerTarget('cutoff', cell3);

    const dots3 = cell3.querySelector('.mf-mod-presence-dots');
    assert.equal(dots3.getAttribute('data-dot-offset'), 'ring-hug');
    assert.equal(dots3.style.top, '11px', 'hugs top-right of 56x56 ring inside 80x90 cell');
    assert.equal(dots3.style.right, '17px', 'hugs right edge of 56x56 ring inside 80x90 cell');
    ov3.destroy();
  } finally {
    env.restore();
  }
});
