import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  mountCategoryPicker,
  mountFloatingPanel,
  openPageOverlay,
  openPopover,
} from '../../packages/manifold/ui/overlays.js';
import {
  mountScrollRegion,
  mountSpineSection,
  mountTabRail,
} from '../../packages/manifold/ui/layout-primitives.js';

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');

function createTestDom({ width = 1280, height = 720 } = {}) {
  const winListeners = new Map();
  const resizeObservers = [];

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
      return { position: el?.style?.position || 'static' };
    },
    _listenerCount(type) {
      return (
        (winListeners.get(`${type}:true`)?.size ?? 0) +
        (winListeners.get(`${type}:false`)?.size ?? 0)
      );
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
    const style = {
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
    return style;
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
      tabIndex: -1,
      value: '',
      type: '',
      placeholder: '',
      clientWidth: 200,
      clientHeight: 120,
      offsetWidth: 200,
      offsetHeight: 120,
      scrollWidth: 200,
      scrollHeight: 120,
      scrollTop: 0,
      scrollLeft: 0,
      width: 0,
      height: 0,
      _rect: null,
      _className: '',
      _focusCount: 0,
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
        el._focusCount += 1;
        doc.activeElement = el;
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
            setTransform(...args) {
              ops.push(['setTransform', ...args]);
            },
            clearRect(...args) {
              ops.push(['clearRect', ...args]);
            },
            beginPath() {
              ops.push(['beginPath']);
            },
            moveTo(x, y) {
              ops.push(['moveTo', x, y]);
            },
            lineTo(x, y) {
              ops.push(['lineTo', x, y]);
            },
            stroke() {
              ops.push(['stroke']);
            },
            fillRect(...args) {
              ops.push(['fillRect', ...args]);
            },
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

  const prev = {
    document: globalThis.document,
    window: globalThis.window,
    ResizeObserver: globalThis.ResizeObserver,
    requestAnimationFrame: globalThis.requestAnimationFrame,
    cancelAnimationFrame: globalThis.cancelAnimationFrame,
    devicePixelRatio: globalThis.devicePixelRatio,
  };

  globalThis.document = doc;
  globalThis.window = win;
  globalThis.ResizeObserver = FakeResizeObserver;
  globalThis.requestAnimationFrame = (fn) => {
    fn();
    return 1;
  };
  globalThis.cancelAnimationFrame = () => {};
  globalThis.devicePixelRatio = 2;

  return {
    doc,
    win,
    resizeObservers,
    restore() {
      globalThis.document = prev.document;
      globalThis.window = prev.window;
      globalThis.ResizeObserver = prev.ResizeObserver;
      globalThis.requestAnimationFrame = prev.requestAnimationFrame;
      globalThis.cancelAnimationFrame = prev.cancelAnimationFrame;
      globalThis.devicePixelRatio = prev.devicePixelRatio;
    },
  };
}

test('PC-055 openPopover: viewport clamping, auto-flip, arrow, safe string content, Escape & outside-click dismissal, focus restoration', () => {
  const env = createTestDom({ width: 400, height: 300 });
  try {
    const trigger = env.doc.createElement('button');
    trigger.tabIndex = 0;
    // Anchor near bottom-right corner so 'bottom-start' overflows bottom & right edges
    trigger._rect = { left: 320, top: 260, right: 380, bottom: 288, width: 60, height: 28 };
    env.doc.body.appendChild(trigger);
    trigger.focus();

    let closedCount = 0;
    const pop = openPopover(trigger, '<b>safe text</b>', {
      placement: 'bottom-start',
      arrow: true,
      offset: 8,
      onClose: () => {
        closedCount += 1;
      },
    });

    assert.equal(pop.isOpen(), true);
    assert.equal(pop.element.parentElement, env.doc.body, 'portaled to document.body');
    assert.equal(pop.body.textContent, '<b>safe text</b>', 'string content rendered as text');
    assert.equal(pop.body.children.length, 0, 'never injects unsafe HTML elements');
    assert.ok(pop.arrow, 'renders optional arrow element');
    // Popover default size 200x120 overflows below y=288 in 300px viewport -> flips to top-start
    assert.equal(pop.getPlacement(), 'top-start');
    assert.equal(pop.element.getAttribute('data-placement'), 'top-start');
    const clampedLeft = Number.parseFloat(pop.element.style.left);
    const clampedTop = Number.parseFloat(pop.element.style.top);
    assert.ok(clampedLeft >= 8 && clampedLeft <= 400 - 200 - 8, `clamped left: ${clampedLeft}`);
    assert.ok(clampedTop >= 8 && clampedTop <= 300 - 120 - 8, `clamped top: ${clampedTop}`);

    // Clicking inside popover or right-clicking outside must NOT dismiss
    env.win.dispatchEvent({
      type: 'pointerdown',
      pointerType: 'mouse',
      button: 0,
      target: pop.body,
    });
    assert.equal(pop.isOpen(), true);

    env.win.dispatchEvent({
      type: 'pointerdown',
      pointerType: 'mouse',
      button: 2,
      target: env.doc.body,
    });
    assert.equal(pop.isOpen(), true);

    // Primary outside pointerdown dismisses and restores focus + removes window listeners
    env.win.dispatchEvent({
      type: 'pointerdown',
      pointerType: 'mouse',
      button: 0,
      target: env.doc.body,
    });
    assert.equal(pop.isOpen(), false);
    assert.equal(closedCount, 1);
    assert.equal(pop.element.parentElement, null);
    assert.equal(env.doc.activeElement, trigger, 'focus restored to anchor');
    assert.equal(env.win._listenerCount('pointerdown'), 0);
    assert.equal(env.win._listenerCount('keydown'), 0);

    // Point anchor near right edge flips 'right' -> 'left', and Escape dismisses
    const portal = env.doc.createElement('div');
    env.doc.body.appendChild(portal);
    const p2 = openPopover(
      { x: 380, y: 120 },
      (container, api) => {
        const span = env.doc.createElement('span');
        span.textContent = api.isOpen() ? 'live' : 'closed';
        container.appendChild(span);
      },
      { placement: 'right', portalRoot: portal, offset: 8 },
    );
    assert.equal(p2.element.parentElement, portal);
    assert.equal(p2.getPlacement(), 'left');
    assert.equal(p2.body.textContent, 'live');

    env.win.dispatchEvent({
      type: 'keydown',
      key: 'Escape',
      preventDefault() {},
      stopPropagation() {},
    });
    assert.equal(p2.isOpen(), false);
    assert.equal(p2.element.parentElement, null);
    assert.equal(env.win._listenerCount('keydown'), 0);
  } finally {
    env.restore();
  }
});

test('PC-055 mountFloatingPanel: anchor/shape/material, visibility, collapse, tabs, and non-destructive mount/destroy', () => {
  const env = createTestDom();
  try {
    const graphHost = env.doc.createElement('div');
    const graphCanvas = env.doc.createElement('canvas');
    graphHost.appendChild(graphCanvas);
    env.doc.body.appendChild(graphHost);

    const collapseEvents = [];
    const tabEvents = [];

    const dock = mountFloatingPanel(graphHost, {
      anchor: 'bottom-center',
      shape: 'tabbed-curve',
      material: 'glass',
      collapsible: true,
      visible: true,
      tabs: [
        { id: 'eq', label: 'EQ', content: 'EQ Controls' },
        { id: 'mod', label: 'Mod', content: 'Mod Controls' },
      ],
      onCollapse: (c) => collapseEvents.push(c),
      onTabChange: (id) => tabEvents.push(id),
    });

    assert.equal(graphHost.children.length, 2, 'preserves underlying graph canvas');
    assert.equal(graphHost.children[0], graphCanvas);
    assert.equal(dock.element.getAttribute('data-anchor'), 'bottom-center');
    assert.equal(dock.element.getAttribute('data-shape'), 'tabbed-curve');
    assert.equal(dock.element.getAttribute('data-material'), 'glass');
    assert.equal(dock.element.getAttribute('data-visible'), 'true');
    assert.equal(dock.element.getAttribute('data-collapsed'), 'false');
    assert.equal(dock.getTab(), 'eq');
    assert.equal(dock.body.textContent, 'EQ Controls');

    // Switch tab by clicking tab button
    const modTabBtn = dock.element.querySelector('[data-tab-id="mod"]');
    assert.ok(modTabBtn);
    modTabBtn.click();
    assert.equal(dock.getTab(), 'mod');
    assert.equal(dock.body.textContent, 'Mod Controls');
    assert.deepEqual(tabEvents, ['mod']);

    // Toggle collapse via header button
    const collapseBtn = dock.element.querySelector('.mf-floating-panel-collapse');
    assert.ok(collapseBtn);
    collapseBtn.click();
    assert.equal(dock.getCollapsed(), true);
    assert.equal(dock.element.getAttribute('data-collapsed'), 'true');
    assert.equal(dock.body.hidden, true);
    assert.deepEqual(collapseEvents, [true]);

    // Programmatic visibility and collapse transitions
    dock.setCollapsed(false);
    assert.equal(dock.body.hidden, false);
    dock.setVisible(false);
    assert.equal(dock.element.hidden, true);
    assert.equal(dock.element.getAttribute('data-visible'), 'false');
    dock.setVisible(true);
    assert.equal(dock.element.hidden, false);

    dock.destroy();
    assert.equal(graphHost.children.length, 1);
    assert.equal(graphHost.children[0], graphCanvas);
  } finally {
    env.restore();
  }
});

test('PC-055 openPageOverlay: backdrop, pinned keep elevation, Escape cleanup & exact style restoration', () => {
  const env = createTestDom();
  try {
    const workspace = env.doc.createElement('div');
    const header = env.doc.createElement('header');
    header.className = 'pinned-bar';
    header.style.zIndex = '12';
    header.style.position = 'sticky';

    const transport = env.doc.createElement('div');
    transport.id = 'transport-dock';

    const openBtn = env.doc.createElement('button');
    openBtn.tabIndex = 0;
    workspace.append(header, transport, openBtn);
    env.doc.body.appendChild(workspace);
    openBtn.focus();

    let closed = 0;
    const overlay = openPageOverlay(
      workspace,
      (surface) => {
        const closeBtn = env.doc.createElement('button');
        closeBtn.tabIndex = 0;
        closeBtn.textContent = 'Close';
        surface.appendChild(closeBtn);
      },
      {
        keep: [header, '#transport-dock'],
        backdrop: true,
        zIndex: 8200,
        label: 'Preset Browser',
        onClose: () => {
          closed += 1;
        },
      },
    );

    assert.equal(overlay.isOpen(), true);
    assert.equal(overlay.backdrop.getAttribute('data-backdrop'), 'true');
    assert.equal(overlay.surface.getAttribute('role'), 'dialog');
    assert.equal(overlay.surface.getAttribute('aria-modal'), 'true');
    assert.equal(overlay.keptElements.length, 2);

    // Pinned elements elevated above overlay zIndex (8200) & surface (8201)
    assert.equal(Number(header.style.zIndex), 8202);
    assert.equal(header.style.position, 'sticky', 'preserves existing non-static position');
    assert.equal(header.getAttribute('data-mf-overlay-kept'), 'true');
    assert.equal(Number(transport.style.zIndex), 8202);
    assert.equal(transport.style.position, 'relative', 'elevates static kept element');

    // Escape closes overlay and restores kept elements + focus
    env.win.dispatchEvent({
      type: 'keydown',
      key: 'Escape',
      preventDefault() {},
      stopPropagation() {},
    });

    assert.equal(overlay.isOpen(), false);
    assert.equal(closed, 1);
    assert.equal(overlay.element.parentElement, null);
    assert.equal(header.style.zIndex, '12', 'restores prior zIndex');
    assert.equal(header.style.position, 'sticky', 'restores prior position');
    assert.equal(header.getAttribute('data-mf-overlay-kept'), null);
    assert.equal(transport.style.zIndex, '', 'restores empty zIndex');
    assert.equal(transport.style.position, '', 'restores empty position');
    assert.equal(env.doc.activeElement, openBtn, 'restores focus to trigger');
  } finally {
    env.restore();
  }
});

test('PC-055 mountCategoryPicker: two-column switching, search filter, keyboard nav, zero native <select>', () => {
  const env = createTestDom();
  try {
    const anchor = env.doc.createElement('button');
    anchor.tabIndex = 0;
    anchor._rect = { left: 40, top: 40, right: 160, bottom: 66, width: 120, height: 26 };
    env.doc.body.appendChild(anchor);

    const selections = [];
    const groups = [
      {
        id: 'osc',
        label: 'Oscillators',
        palette: 'cyan',
        items: [
          { value: 'osc1.pitch', label: 'Osc 1 Pitch', subtitle: 'st' },
          { value: 'osc1.shape', label: 'Osc 1 Shape' },
        ],
      },
      {
        id: 'filter',
        label: 'Filter',
        palette: 'amber',
        items: [
          { value: 'flt.cutoff', label: 'Cutoff', subtitle: 'Hz' },
          { value: 'flt.res', label: 'Resonance', subtitle: '%' },
        ],
      },
    ];

    const picker = mountCategoryPicker(anchor, {
      groups,
      selected: 'osc1.pitch',
      placeholder: 'Find destination...',
      searchable: true,
      onSelect: (value, item, group) =>
        selections.push({ value, label: item.label, group: group.id }),
    });

    // Clicking anchor opens popover
    anchor.click();
    assert.equal(picker.isOpen(), true);
    assert.equal(anchor.getAttribute('aria-expanded'), 'true');

    const popEl = env.doc.body.querySelector('.mf-popover');
    assert.ok(popEl);
    assert.equal(popEl.querySelectorAll('select').length, 0, 'zero native <select> elements');

    const catButtons = popEl.querySelectorAll('.mf-cat-picker-cat');
    assert.equal(catButtons.length, 2);
    assert.equal(catButtons[0].getAttribute('aria-selected'), 'true');
    assert.equal(popEl.querySelectorAll('.mf-cat-picker-item').length, 2);

    // Click second category -> switches right column items
    catButtons[1].click();
    const filterItems = popEl.querySelectorAll('.mf-cat-picker-item');
    assert.equal(filterItems.length, 2);
    assert.equal(filterItems[0].getAttribute('data-item-value'), 'flt.cutoff');

    // Instant search filtering narrows categories & items
    const searchInput = popEl.querySelector('.mf-cat-picker-search');
    assert.ok(searchInput);
    searchInput.value = 'reson';
    searchInput.dispatchEvent({ type: 'input' });
    assert.equal(popEl.querySelectorAll('.mf-cat-picker-cat').length, 1);
    const filteredItems = popEl.querySelectorAll('.mf-cat-picker-item');
    assert.equal(filteredItems.length, 1);
    assert.equal(filteredItems[0].getAttribute('data-item-value'), 'flt.res');

    // Clear search and test full keyboard navigation (ArrowDown -> ArrowLeft -> ArrowDown -> ArrowRight -> ArrowDown -> Enter)
    searchInput.value = '';
    searchInput.dispatchEvent({ type: 'input' });
    searchInput.focus();
    const pickerRoot = popEl.querySelector('.mf-cat-picker');

    // From search -> ArrowDown enters items column
    pickerRoot.dispatchEvent({ type: 'keydown', key: 'ArrowDown' });
    // ArrowLeft moves to categories column (Oscillators)
    pickerRoot.dispatchEvent({ type: 'keydown', key: 'ArrowLeft' });
    // ArrowDown moves to second category (Filter)
    pickerRoot.dispatchEvent({ type: 'keydown', key: 'ArrowDown' });
    // ArrowRight moves into Filter items (Cutoff)
    pickerRoot.dispatchEvent({ type: 'keydown', key: 'ArrowRight' });
    // ArrowDown moves to Resonance
    pickerRoot.dispatchEvent({ type: 'keydown', key: 'ArrowDown' });
    // Enter commits selection and closes
    pickerRoot.dispatchEvent({ type: 'keydown', key: 'Enter' });

    assert.equal(picker.isOpen(), false);
    assert.equal(picker.getSelected(), 'flt.res');
    assert.deepEqual(selections, [{ value: 'flt.res', label: 'Resonance', group: 'filter' }]);

    // Open again and dismiss via Escape
    picker.open();
    assert.equal(picker.isOpen(), true);
    env.doc.body.querySelector('.mf-cat-picker').dispatchEvent({ type: 'keydown', key: 'Escape' });
    assert.equal(picker.isOpen(), false);

    picker.destroy();
  } finally {
    env.restore();
  }
});

test('PC-056 mountSpineSection: collapse-to-titlebar, power toggle callback, palette scoping & alias normalization', () => {
  const env = createTestDom();
  try {
    const host = env.doc.createElement('div');
    env.doc.body.appendChild(host);

    const toggleLog = [];
    const collapseLog = [];

    const spine = mountSpineSection(host, {
      label: 'Filter',
      palette: 'emerald', // alias -> 'green'
      enabled: true,
      collapsed: false,
      content: (body) => {
        const inner = env.doc.createElement('div');
        inner.textContent = 'Cutoff & Res';
        body.appendChild(inner);
      },
      onToggle: (en) => toggleLog.push(en),
      onCollapse: (col) => collapseLog.push(col),
    });

    assert.equal(spine.element.getAttribute('data-mf-palette'), 'green');
    assert.equal(spine.element.getAttribute('data-enabled'), 'true');
    assert.equal(spine.element.getAttribute('data-collapsed'), 'false');
    assert.equal(spine.body.hidden, false);
    assert.equal(spine.element.querySelector('.mf-spine-label').textContent, 'Filter');

    // Click power button -> bypasses & notifies callback
    const powerBtn = spine.element.querySelector('.mf-spine-power');
    powerBtn.click();
    assert.equal(spine.getEnabled(), false);
    assert.equal(spine.element.getAttribute('data-enabled'), 'false');
    assert.equal(powerBtn.getAttribute('aria-checked'), 'false');
    assert.deepEqual(toggleLog, [false]);

    // Click collapse button -> cleanly hides body with zero overflow
    const collapseBtn = spine.element.querySelector('.mf-spine-collapse');
    collapseBtn.click();
    assert.equal(spine.getCollapsed(), true);
    assert.equal(spine.element.getAttribute('data-collapsed'), 'true');
    assert.equal(spine.body.hidden, true);
    assert.equal(spine.body.getAttribute('aria-hidden'), 'true');
    assert.equal(collapseBtn.getAttribute('aria-expanded'), 'false');
    assert.deepEqual(collapseLog, [true]);

    // Dynamic setters
    spine.setLabel('Drive');
    spine.setPalette('violet');
    spine.setCollapsed(false);
    assert.equal(spine.element.querySelector('.mf-spine-label').textContent, 'Drive');
    assert.equal(spine.element.getAttribute('data-mf-palette'), 'violet');
    assert.equal(spine.body.hidden, false);

    spine.destroy();
    assert.equal(host.children.length, 0);
  } finally {
    env.restore();
  }
});

test('PC-056 mountTabRail: horizontal & vertical selection, mini-canvas renderIndicator calls, ARIA keyboard nav', () => {
  const env = createTestDom();
  try {
    const hHost = env.doc.createElement('div');
    env.doc.body.appendChild(hHost);

    const indicatorCalls = [];
    const changes = [];

    const hRail = mountTabRail(hHost, {
      orientation: 'horizontal',
      activeId: 'env1',
      items: [
        {
          id: 'env1',
          label: 'ENV 1',
          palette: 'cyan',
          renderIndicator(canvas, ctx, rect) {
            indicatorCalls.push({
              id: rect.id,
              active: rect.active,
              w: rect.width,
              h: rect.height,
            });
            ctx.beginPath();
            ctx.moveTo(0, rect.height);
            ctx.lineTo(rect.width, 0);
            ctx.stroke();
          },
        },
        { id: 'env2', label: 'ENV 2', disabled: true },
        {
          id: 'lfo1',
          label: 'LFO 1',
          palette: 'amber',
          badge: '1/4',
          renderIndicator(_canvas, _ctx, rect) {
            indicatorCalls.push({
              id: rect.id,
              active: rect.active,
              w: rect.width,
              h: rect.height,
            });
          },
        },
      ],
      onChange: (id) => changes.push(id),
    });

    assert.equal(hRail.element.getAttribute('role'), 'tablist');
    assert.equal(hRail.element.getAttribute('aria-orientation'), 'horizontal');
    assert.equal(hRail.getActive(), 'env1');
    assert.ok(hRail.getCanvas('env1'), 'exposes indicator canvas for env1');
    assert.equal(hRail.getCanvas('env2'), null, 'null when item has no renderIndicator');
    assert.equal(indicatorCalls.length, 2, 'repaints indicators on mount');

    // ArrowRight skips disabled env2 -> activates lfo1
    hRail.element.dispatchEvent({ type: 'keydown', key: 'ArrowRight' });
    assert.equal(hRail.getActive(), 'lfo1');
    assert.deepEqual(changes, ['lfo1']);

    // Manual repaintIndicators triggers renderIndicator with updated active state
    indicatorCalls.length = 0;
    hRail.repaintIndicators();
    assert.deepEqual(
      indicatorCalls.map((c) => [c.id, c.active]),
      [
        ['env1', false],
        ['lfo1', true],
      ],
    );

    // Vertical tab rail responds to ArrowDown / ArrowUp / Home / End
    const vHost = env.doc.createElement('div');
    env.doc.body.appendChild(vHost);
    const vChanges = [];
    const vRail = mountTabRail(vHost, {
      orientation: 'vertical',
      items: [
        { id: 'a', label: 'A' },
        { id: 'b', label: 'B' },
        { id: 'c', label: 'C' },
      ],
      onChange: (id) => vChanges.push(id),
    });
    assert.equal(vRail.element.getAttribute('aria-orientation'), 'vertical');
    assert.equal(vRail.getActive(), 'a');
    vRail.element.dispatchEvent({ type: 'keydown', key: 'ArrowDown' });
    assert.equal(vRail.getActive(), 'b');
    vRail.element.dispatchEvent({ type: 'keydown', key: 'End' });
    assert.equal(vRail.getActive(), 'c');
    vRail.element.dispatchEvent({ type: 'keydown', key: 'Home' });
    assert.equal(vRail.getActive(), 'a');
    vRail.element.dispatchEvent({ type: 'keydown', key: 'ArrowUp' });
    assert.equal(vRail.getActive(), 'c');
    assert.deepEqual(vChanges, ['b', 'c', 'a', 'c']);

    hRail.destroy();
    vRail.destroy();
  } finally {
    env.restore();
  }
});

test('PC-056 mountScrollRegion: fade-state flags update on scroll, scrollTo, and ResizeObserver across y/x axes', () => {
  const env = createTestDom();
  try {
    // Vertical scroll region
    const yHost = env.doc.createElement('div');
    const preChild = env.doc.createElement('div');
    preChild.textContent = 'existing child';
    yHost.appendChild(preChild);
    env.doc.body.appendChild(yHost);

    const region = mountScrollRegion(yHost, { axis: 'y', fadeSize: 24 });
    assert.equal(region.viewport.children[0], preChild, 'adopts pre-existing children');
    assert.equal(region.element.style.getPropertyValue('--mf-scroll-fade-size'), '24px');

    // Simulate overflowing vertical content
    region.viewport.clientHeight = 100;
    region.viewport.scrollHeight = 320;
    region.viewport.scrollTop = 0;
    region.updateFades();
    assert.equal(region.element.getAttribute('data-fade-start'), 'false');
    assert.equal(region.element.getAttribute('data-fade-end'), 'true');

    // Scroll to middle via scroll event
    region.viewport.scrollTop = 110;
    region.viewport.dispatchEvent({ type: 'scroll' });
    assert.equal(region.element.getAttribute('data-fade-start'), 'true');
    assert.equal(region.element.getAttribute('data-fade-end'), 'true');

    // Scroll to bottom via scrollTo
    region.scrollTo({ top: 220 });
    assert.equal(region.element.getAttribute('data-fade-start'), 'true');
    assert.equal(region.element.getAttribute('data-fade-end'), 'false');

    // Content shrinks to fit -> ResizeObserver clears both fades
    region.viewport.scrollTop = 0;
    region.viewport.scrollHeight = 100;
    for (const ro of env.resizeObservers) ro.trigger();
    assert.equal(region.element.getAttribute('data-fade-start'), 'false');
    assert.equal(region.element.getAttribute('data-fade-end'), 'false');

    // Horizontal scroll region
    const xHost = env.doc.createElement('div');
    env.doc.body.appendChild(xHost);
    const xRegion = mountScrollRegion(xHost, { axis: 'x', content: 'wide strip' });
    xRegion.viewport.clientWidth = 200;
    xRegion.viewport.scrollWidth = 500;
    xRegion.viewport.scrollLeft = 0;
    xRegion.updateFades();
    assert.equal(xRegion.element.getAttribute('data-fade-start'), 'false');
    assert.equal(xRegion.element.getAttribute('data-fade-end'), 'true');

    xRegion.scrollTo(150, 0);
    assert.equal(xRegion.element.getAttribute('data-fade-start'), 'true');
    assert.equal(xRegion.element.getAttribute('data-fade-end'), 'true');

    xRegion.scrollTo(300, 0);
    assert.equal(xRegion.element.getAttribute('data-fade-start'), 'true');
    assert.equal(xRegion.element.getAttribute('data-fade-end'), 'false');

    region.destroy();
    xRegion.destroy();
  } finally {
    env.restore();
  }
});

test('PC-055 & PC-056: idempotent style injection, pure --mf-* tokens (zero hardcoded hex), zero emoji', async () => {
  const env = createTestDom();
  try {
    const a = env.doc.createElement('div');
    const b = env.doc.createElement('div');
    env.doc.body.append(a, b);
    const p1 = openPopover({ x: 10, y: 10 }, 'one');
    const p2 = openPopover({ x: 20, y: 20 }, 'two');
    const s1 = mountSpineSection(a, { label: 'One' });
    const s2 = mountSpineSection(b, { label: 'Two' });
    assert.equal(env.doc.head.querySelectorAll('#mf-overlays-style').length, 1);
    assert.equal(env.doc.head.querySelectorAll('#mf-layout-primitives-style').length, 1);
    p1.close();
    p2.close();
    s1.destroy();
    s2.destroy();
  } finally {
    env.restore();
  }

  for (const rel of [
    'packages/manifold/ui/overlays.js',
    'packages/manifold/ui/layout-primitives.js',
  ]) {
    const src = await readFile(resolve(REPO_ROOT, rel), 'utf8');
    assert.equal(
      /#[0-9a-fA-F]{3,8}\b/.test(src),
      false,
      `${rel} must not contain hardcoded hex colors`,
    );
    assert.equal(/\p{Extended_Pictographic}/u.test(src), false, `${rel} must not contain emoji`);
  }
});
