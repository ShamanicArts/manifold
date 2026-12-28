import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  openContextMenu,
  attachContextMenu,
  closeContextMenu,
  mountKnob,
  mountFader,
} from '../../packages/manifold/ui/index.js';

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');

function createMiniDom({ innerWidth = 800, innerHeight = 600 } = {}) {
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

  const doc = {
    activeElement: null,
    documentElement: null,
    body: null,
    defaultView: null,
    createElement(tag) {
      const attrs = new Map();
      const listeners = { capture: new Map(), bubble: new Map() };
      const styleMap = {};
      const el = {
        tagName: tag.toUpperCase(),
        ownerDocument: doc,
        parentNode: null,
        children: [],
        _className: '',
        textContent: '',
        disabled: false,
        tabIndex: -1,
        clientWidth: 80,
        clientHeight: 80,
        isConnected: true,
        style: new Proxy(styleMap, {
          set(target, prop, value) {
            target[prop] = value;
            return true;
          },
          get(target, prop) {
            if (prop === 'setProperty') {
              return (k, v) => {
                target[k] = v;
              };
            }
            if (prop === 'removeProperty') {
              return (k) => {
                delete target[k];
              };
            }
            return target[prop] ?? '';
          },
        }),
        set className(val) {
          el.classList.reset(val);
        },
        get className() {
          return el._className;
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
        appendChild(child) {
          child.parentNode = el;
          el.children.push(child);
          return child;
        },
        append(...nodes) {
          for (const n of nodes) el.appendChild(n);
        },
        replaceChildren(...nodes) {
          for (const c of el.children) c.parentNode = null;
          el.children = [];
          for (const n of nodes) el.appendChild(n);
        },
        remove() {
          if (!el.parentNode) return;
          const idx = el.parentNode.children.indexOf(el);
          if (idx >= 0) el.parentNode.children.splice(idx, 1);
          el.parentNode = null;
          el.isConnected = false;
        },
        contains(other) {
          let cur = other;
          while (cur) {
            if (cur === el) return true;
            cur = cur.parentNode;
          }
          return false;
        },
        focus() {
          doc.activeElement = el;
        },
        getBoundingClientRect() {
          if (el._rect) return el._rect;
          if (el.classList.contains('mf-ctx-menu')) {
            return { left: 0, top: 0, width: 240, height: 220, right: 240, bottom: 220 };
          }
          if (el.classList.contains('mf-ctx-slider-track')) {
            return { left: 100, top: 100, width: 200, height: 10, right: 300, bottom: 110 };
          }
          return { left: 10, top: 20, width: 80, height: 80, right: 90, bottom: 100 };
        },
        getContext() {
          return {
            setTransform() {},
            clearRect() {},
            beginPath() {},
            arc() {},
            stroke() {},
            fill() {},
            moveTo() {},
            lineTo() {},
            fillText() {},
            fillRect() {},
            strokeRect() {},
            roundRect() {},
            save() {},
            restore() {},
            clip() {},
            createLinearGradient: () => ({ addColorStop() {} }),
            measureText: () => ({ width: 20 }),
          };
        },
        addEventListener(type, fn, capture = false) {
          const bucket = capture ? listeners.capture : listeners.bubble;
          if (!bucket.has(type)) bucket.set(type, new Set());
          bucket.get(type).add(fn);
        },
        removeEventListener(type, fn, capture = false) {
          const bucket = capture ? listeners.capture : listeners.bubble;
          bucket.get(type)?.delete(fn);
        },
        dispatchEvent(ev) {
          ev.target = ev.target ?? el;
          ev.preventDefault =
            ev.preventDefault ??
            (() => {
              ev.defaultPrevented = true;
            });
          ev.stopPropagation =
            ev.stopPropagation ??
            (() => {
              ev._stopped = true;
            });
          const path = [];
          let cur = el;
          while (cur) {
            path.push(cur);
            cur = cur.parentNode;
          }
          path.reverse();
          for (const node of path) {
            for (const fn of [...(node._listeners.capture.get(ev.type) ?? [])]) {
              fn(ev);
            }
            if (ev._stopped) return !ev.defaultPrevented;
          }
          path.reverse();
          for (const node of path) {
            for (const fn of [...(node._listeners.bubble.get(ev.type) ?? [])]) {
              fn(ev);
            }
            if (ev._stopped) return !ev.defaultPrevented;
          }
          return !ev.defaultPrevented;
        },
        querySelectorAll(selector) {
          const out = [];
          const visit = (node) => {
            for (const c of node.children) {
              const role = c.getAttribute('role');
              const matchButton =
                selector.includes('button') && c.tagName === 'BUTTON' && !c.disabled;
              const matchRole =
                (selector.includes('menuitem') && role === 'menuitem') ||
                (selector.includes('menuitemcheckbox') && role === 'menuitemcheckbox') ||
                (selector.includes('slider') && role === 'slider');
              const matchClass =
                selector.startsWith('.') && c.classList.contains(selector.slice(1));
              if (matchClass || (!selector.startsWith('.') && (matchButton || matchRole))) {
                out.push(c);
              }
              visit(c);
            }
          };
          visit(el);
          return out;
        },
        _listeners: listeners,
      };
      el.classList = makeClassList(el);
      return el;
    },
  };

  const win = {
    innerWidth,
    innerHeight,
    addEventListener(type, fn, capture = false) {
      const bucket = capture ? winListeners.capture : winListeners.bubble;
      if (!bucket.has(type)) bucket.set(type, new Set());
      bucket.get(type).add(fn);
    },
    removeEventListener(type, fn, capture = false) {
      const bucket = capture ? winListeners.capture : winListeners.bubble;
      bucket.get(type)?.delete(fn);
    },
    dispatchEvent(ev) {
      ev.preventDefault =
        ev.preventDefault ??
        (() => {
          ev.defaultPrevented = true;
        });
      ev.stopPropagation =
        ev.stopPropagation ??
        (() => {
          ev._stopped = true;
        });
      for (const fn of [...(winListeners.capture.get(ev.type) ?? [])]) fn(ev);
      if (!ev._stopped) {
        for (const fn of [...(winListeners.bubble.get(ev.type) ?? [])]) fn(ev);
      }
    },
  };

  doc.defaultView = win;
  doc.documentElement = doc.createElement('html');
  doc.body = doc.createElement('body');
  doc.documentElement.appendChild(doc.body);

  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  globalThis.document = doc;
  globalThis.window = win;

  return {
    doc,
    win,
    restore() {
      closeContextMenu(doc);
      if (prevDoc === undefined) delete globalThis.document;
      else globalThis.document = prevDoc;
      if (prevWin === undefined) delete globalThis.window;
      else globalThis.window = prevWin;
    },
  };
}

test('PC-016: openContextMenu renders all item kinds, clamps viewport, and respects Linux pointerdown dismissal', () => {
  const env = createMiniDom({ innerWidth: 400, innerHeight: 300 });
  try {
    let actionClicks = 0;
    let toggleState = false;
    let chipClicks = [];
    let sliderVal = 0.25;
    let inlineClicks = 0;
    let closedCount = 0;

    const handle = openContextMenu({
      x: 380,
      y: 280,
      title: 'Filter Cutoff',
      subtitle: '1.2 kHz',
      onClose: () => {
        closedCount += 1;
      },
      items: [
        { kind: 'section', label: 'ACTIVE MODULATIONS' },
        {
          kind: 'slider',
          label: 'LFO 1',
          value: sliderVal,
          min: -1,
          max: 1,
          bipolar: true,
          actions: [
            {
              label: '±',
              title: 'Invert',
              onClick: () => {
                inlineClicks += 1;
              },
            },
          ],
          onChange: (v) => {
            sliderVal = v;
          },
        },
        {
          kind: 'chips',
          label: 'MOD SOURCE',
          chips: [
            {
              label: 'ENV 1',
              active: true,
              colour: '#38bdf8',
              onClick: (c) => chipClicks.push(c.label),
            },
            {
              label: 'LFO 2',
              onClick: (c) => chipClicks.push(c.label),
            },
          ],
        },
        '-',
        {
          kind: 'toggle',
          label: 'Bypass Filter',
          checked: false,
          onChange: (checked) => {
            toggleState = checked;
          },
        },
        {
          kind: 'action',
          label: 'Reset to Default',
          shortcut: 'DblClick',
          onSelect: () => {
            actionClicks += 1;
          },
        },
      ],
    });

    assert.equal(handle.isOpen(), true);
    // Viewport clamping keeps menu (240x220) inside 400x300 with 8px margin.
    assert.equal(handle.element.style.left, '152px');
    assert.equal(handle.element.style.top, '72px');

    // Right-click outside (button === 2) must NOT close the menu (Linux/Wayland guard).
    env.win.dispatchEvent({
      type: 'pointerdown',
      pointerType: 'mouse',
      button: 2,
      target: env.doc.body,
    });
    assert.equal(handle.isOpen(), true);

    // Inline slider pointer drag updates bipolar value without closing menu.
    const track = handle.element.querySelectorAll('.mf-ctx-slider-track')[0];
    assert.ok(track);
    track.dispatchEvent({
      type: 'pointerdown',
      pointerType: 'mouse',
      button: 0,
      pointerId: 1,
      clientX: 250, // (250-100)/200 = 0.75 => +0.5 bipolar
    });
    assert.equal(sliderVal, 0.5);
    assert.equal(handle.isOpen(), true);

    // Inline mini-action button works without closing menu.
    const miniBtn = handle.element.querySelectorAll('.mf-ctx-mini-btn')[0];
    miniBtn.dispatchEvent({ type: 'click' });
    assert.equal(inlineClicks, 1);
    assert.equal(handle.isOpen(), true);

    // Chips fire onClick without closing menu.
    const chips = handle.element.querySelectorAll('.mf-ctx-chip');
    assert.equal(chips.length, 2);
    chips[1].dispatchEvent({ type: 'click' });
    assert.deepEqual(chipClicks, ['LFO 2']);
    assert.equal(handle.isOpen(), true);

    // Toggle flips state and updates aria-checked.
    const toggleBtn = handle.element.querySelectorAll('.mf-ctx-toggle')[0];
    toggleBtn.dispatchEvent({ type: 'click' });
    assert.equal(toggleState, true);
    assert.equal(toggleBtn.getAttribute('aria-checked'), 'true');
    assert.equal(handle.isOpen(), true);

    // Escape closes cleanly and fires onClose once.
    env.win.dispatchEvent({ type: 'keydown', key: 'Escape' });
    assert.equal(handle.isOpen(), false);
    assert.equal(closedCount, 1);

    // Opening again and clicking an action fires onSelect and closes.
    const handle2 = openContextMenu({
      x: 40,
      y: 40,
      items: [{ label: 'Reset', onSelect: () => (actionClicks += 1) }],
    });
    const actionBtn = handle2.element.querySelectorAll('.mf-ctx-item')[0];
    actionBtn.dispatchEvent({ type: 'click' });
    assert.equal(actionClicks, 1);
    assert.equal(handle2.isOpen(), false);

    // Left-click (button === 0) outside DOES close menu.
    const handle3 = openContextMenu({
      x: 40,
      y: 40,
      items: [{ label: 'Stay' }],
    });
    env.win.dispatchEvent({
      type: 'pointerdown',
      pointerType: 'mouse',
      button: 0,
      target: env.doc.body,
    });
    assert.equal(handle3.isOpen(), false);
  } finally {
    env.restore();
  }
});

test('PC-016: attachContextMenu, mountKnob, and mountFader capture right-click over inner canvas and clean up on destroy', () => {
  const env = createMiniDom();
  try {
    const knobEl = env.doc.createElement('div');
    env.doc.body.appendChild(knobEl);
    let knobMenuOpens = 0;
    const knob = mountKnob(knobEl, {
      label: 'Cutoff',
      value: 0.5,
      contextMenu: (_ev, h) => {
        knobMenuOpens += 1;
        return {
          title: `Cutoff (${h.getValue()})`,
          items: [{ label: 'Reset', onSelect: () => h.setValue(0.5, true) }],
        };
      },
    });
    // Right-click fires on the nested SVG dial inside the knob container and bubbles to root.
    const findDial = (node) => {
      for (const c of node.children ?? []) {
        if (c.getAttribute?.('data-mf-dial') === 'true' || c.tagName === 'SVG') return c;
        const found = findDial(c);
        if (found) return found;
      }
      return null;
    };
    const knobDial = findDial(knobEl) ?? knobEl.children[0];
    assert.ok(knobDial, 'knob must render an inner dial element');
    assert.notEqual(knobDial.tagName, 'CANVAS', 'built-in knob must not allocate a <canvas>');
    const ev1 = { type: 'contextmenu', clientX: 60, clientY: 80 };
    knobDial.dispatchEvent(ev1);
    assert.equal(knobMenuOpens, 1);
    assert.equal(ev1.defaultPrevented, true);
    closeContextMenu(env.doc);

    knob.destroy();
    knobDial.dispatchEvent({ type: 'contextmenu', clientX: 60, clientY: 80 });
    assert.equal(knobMenuOpens, 1, 'destroy() must detach knob contextMenu listener');

    // mountFader also supports onContextMenu returning a spec.
    const faderEl = env.doc.createElement('div');
    env.doc.body.appendChild(faderEl);
    let faderMenuOpens = 0;
    const fader = mountFader(faderEl, {
      label: 'Main',
      value: 0,
      onContextMenu: () => {
        faderMenuOpens += 1;
        return { title: 'Main Fader', items: [{ label: 'Set 0 dB' }] };
      },
    });
    faderEl.children[0].dispatchEvent({ type: 'contextmenu', clientX: 120, clientY: 90 });
    assert.equal(faderMenuOpens, 1);
    closeContextMenu(env.doc);
    fader.destroy();

    // Standalone attachContextMenu detaches cleanly.
    const box = env.doc.createElement('div');
    env.doc.body.appendChild(box);
    let boxOpens = 0;
    const detach = attachContextMenu(box, () => {
      boxOpens += 1;
      return { items: [{ label: 'Inspect' }] };
    });
    box.dispatchEvent({ type: 'contextmenu', clientX: 20, clientY: 20 });
    assert.equal(boxOpens, 1);
    closeContextMenu(env.doc);
    detach();
    box.dispatchEvent({ type: 'contextmenu', clientX: 20, clientY: 20 });
    assert.equal(boxOpens, 1);
  } finally {
    env.restore();
  }
});

test('PC-016: manifold-ui.css context menu rules use --mf-* theme tokens with zero hardcoded hex colors', async () => {
  const css = await readFile(resolve(REPO_ROOT, 'packages/manifold/ui/manifold-ui.css'), 'utf8');
  const start = css.indexOf('/* ── Context Menu');
  assert.ok(start > 0, 'manifold-ui.css must define context menu styles');
  const section = css.slice(start);
  assert.match(section, /\.mf-ctx-menu\b/);
  assert.match(section, /var\(--mf-surface-elevated\)/);
  assert.match(section, /var\(--mf-accent\)/);
  assert.equal(
    /#[0-9a-fA-F]{3,8}\b/.test(section),
    false,
    'context menu CSS must not hardcode hex colors',
  );
});
