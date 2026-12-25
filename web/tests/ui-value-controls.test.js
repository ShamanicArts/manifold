import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { createModulationSession } from '../../packages/manifold/ui/mod-session.js';
import {
  mountReadoutField,
  mountStepSelector,
  mountValueCell,
} from '../../packages/manifold/ui/value-controls.js';

function createFakeDom({ innerWidth = 1280, innerHeight = 720 } = {}) {
  const winListeners = new Map();
  const docListeners = new Map();

  function createElement(tag) {
    const listeners = new Map();
    const attrs = new Map();
    const classes = new Set();
    const children = [];
    const customProps = new Map();
    let idVal = '';
    let classNameVal = '';
    let textContentVal = '';
    let valueVal = '';
    let rect = { left: 100, top: 80, right: 240, bottom: 108, width: 140, height: 28 };
    const focusCalls = [];

    const syncClassSet = () => {
      classes.clear();
      for (const token of String(classNameVal).split(/\s+/)) {
        if (token) classes.add(token);
      }
    };

    const el = {
      nodeType: 1,
      tagName: String(tag).toUpperCase(),
      ownerDocument: null,
      parentElement: null,
      children,
      dataset: {},
      tabIndex: 0,
      hidden: false,
      disabled: false,
      type: '',
      isConnected: true,
      get id() {
        return idVal;
      },
      set id(v) {
        idVal = String(v ?? '');
        attrs.set('id', idVal);
      },
      get className() {
        return [...classes].join(' ');
      },
      set className(v) {
        classNameVal = String(v ?? '');
        syncClassSet();
      },
      get textContent() {
        return textContentVal;
      },
      set textContent(v) {
        textContentVal = String(v ?? '');
      },
      get value() {
        return valueVal;
      },
      set value(v) {
        valueVal = String(v ?? '');
      },
      style: {
        setProperty(k, v) {
          customProps.set(k, String(v));
        },
        getPropertyValue(k) {
          return customProps.get(k) ?? '';
        },
        removeProperty(k) {
          customProps.delete(k);
        },
        _customProps: customProps,
      },
      classList: {
        add(...names) {
          for (const n of names) {
            if (n) classes.add(n);
          }
        },
        remove(...names) {
          for (const n of names) classes.delete(n);
        },
        contains(name) {
          return classes.has(name);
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
      },
      setAttribute(k, v) {
        if (k === 'id') idVal = String(v);
        attrs.set(k, String(v));
      },
      getAttribute(k) {
        return attrs.get(k) ?? null;
      },
      removeAttribute(k) {
        attrs.delete(k);
      },
      hasAttribute(k) {
        return attrs.has(k);
      },
      appendChild(node) {
        if (!node) return node;
        if (node.parentElement && node.parentElement !== el) {
          node.remove();
        }
        children.push(node);
        node.parentElement = el;
        node.isConnected = true;
        return node;
      },
      removeChild(node) {
        const idx = children.indexOf(node);
        if (idx >= 0) {
          children.splice(idx, 1);
          node.parentElement = null;
          node.isConnected = false;
        }
        return node;
      },
      append(...nodes) {
        for (const n of nodes) el.appendChild(n);
      },
      replaceChildren(...nodes) {
        for (const prev of [...children]) {
          prev.parentElement = null;
          prev.isConnected = false;
        }
        children.length = 0;
        for (const n of nodes) el.appendChild(n);
      },
      remove() {
        if (el.parentElement) {
          el.parentElement.removeChild(el);
        }
        el.isConnected = false;
      },
      contains(target) {
        if (!target) return false;
        if (target === el) return true;
        for (const ch of children) {
          if (ch.contains?.(target)) return true;
        }
        return false;
      },
      getBoundingClientRect() {
        return { ...rect };
      },
      _setRect(next) {
        rect = { ...rect, ...next };
      },
      focus(opts) {
        focusCalls.push(opts ?? {});
      },
      select() {},
      scrollIntoView() {},
      setPointerCapture() {},
      hasPointerCapture() {
        return false;
      },
      releasePointerCapture() {},
      addEventListener(type, fn) {
        if (!listeners.has(type)) listeners.set(type, new Set());
        listeners.get(type).add(fn);
      },
      removeEventListener(type, fn) {
        listeners.get(type)?.delete(fn);
      },
      dispatch(type, event = {}) {
        const payload = {
          type,
          target: el,
          defaultPrevented: false,
          propagationStopped: false,
          preventDefault() {
            this.defaultPrevented = true;
          },
          stopPropagation() {
            this.propagationStopped = true;
          },
          ...event,
        };
        for (const fn of [...(listeners.get(type) ?? [])]) {
          fn(payload);
        }
        return payload;
      },
      _listeners: listeners,
      _focusCalls: focusCalls,
      _classes: classes,
    };
    return el;
  }

  function walkFind(root, predicate) {
    if (!root) return null;
    if (predicate(root)) return root;
    for (const ch of root.children ?? []) {
      const hit = walkFind(ch, predicate);
      if (hit) return hit;
    }
    return null;
  }

  function walkAll(root, predicate, out = []) {
    if (!root) return out;
    if (predicate(root)) out.push(root);
    for (const ch of root.children ?? []) {
      walkAll(ch, predicate, out);
    }
    return out;
  }

  const head = createElement('head');
  const body = createElement('body');
  const documentElement = createElement('html');
  documentElement.append(head, body);

  const win = {
    innerWidth,
    innerHeight,
    addEventListener(type, fn) {
      if (!winListeners.has(type)) winListeners.set(type, new Set());
      winListeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      winListeners.get(type)?.delete(fn);
    },
    dispatch(type, event = {}) {
      const payload = {
        type,
        preventDefault() {},
        stopPropagation() {},
        ...event,
      };
      for (const fn of [...(winListeners.get(type) ?? [])]) fn(payload);
      return payload;
    },
    _listeners: winListeners,
  };

  const doc = {
    head,
    body,
    documentElement,
    defaultView: win,
    createElement(tag) {
      const node = createElement(tag);
      node.ownerDocument = doc;
      return node;
    },
    getElementById(id) {
      return walkFind(documentElement, (n) => n.id === id);
    },
    addEventListener(type, fn) {
      if (!docListeners.has(type)) docListeners.set(type, new Set());
      docListeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      docListeners.get(type)?.delete(fn);
    },
    dispatch(type, event = {}) {
      const payload = {
        type,
        preventDefault() {},
        stopPropagation() {},
        ...event,
      };
      for (const fn of [...(docListeners.get(type) ?? [])]) fn(payload);
      return payload;
    },
    _listeners: docListeners,
  };

  head.ownerDocument = doc;
  body.ownerDocument = doc;
  documentElement.ownerDocument = doc;

  const findByClass = (root, cls) => walkFind(root, (n) => n.classList?.contains(cls));
  const findAllByClass = (root, cls) => walkAll(root, (n) => n.classList?.contains(cls));
  const findByTag = (root, tag) => walkFind(root, (n) => n.tagName === tag.toUpperCase());

  return { doc, win, findByClass, findAllByClass, findByTag };
}

function withDom(opts, fn) {
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  const env = createFakeDom(opts);
  globalThis.document = env.doc;
  globalThis.window = env.win;
  try {
    return fn(env);
  } finally {
    globalThis.document = prevDoc;
    globalThis.window = prevWin;
  }
}

describe('PC-054: shared style injection & token safety', () => {
  it('injects #mf-value-controls-style idempotently once per document with pure --mf-* tokens', () => {
    withDom({}, ({ doc, findAllByClass }) => {
      const a = doc.createElement('div');
      const b = doc.createElement('div');
      const c = doc.createElement('div');
      doc.body.append(a, b, c);

      const vc = mountValueCell(a, { label: 'Gain', min: -24, max: 12, value: 0 });
      const ss = mountStepSelector(b, { label: 'Filter', choices: ['LP', 'BP', 'HP'] });
      const rf = mountReadoutField(c, { label: 'SEMI', min: -24, max: 24, value: 0 });

      try {
        const styles = doc.head.children.filter((n) => n.tagName === 'STYLE');
        assert.equal(styles.length, 1, 'style tag must be injected exactly once');
        assert.equal(styles[0].id, 'mf-value-controls-style');
        assert.match(styles[0].textContent, /--mf-surface-well/);
        assert.match(styles[0].textContent, /--mf-scope-accent/);
        assert.match(styles[0].textContent, /--mf-type-readout/);
        assert.doesNotMatch(
          styles[0].textContent,
          /#[0-9a-fA-F]{3,8}\b/,
          'injected CSS must not contain hardcoded hex colours',
        );
        assert.equal(findAllByClass(doc.body, 'mf-value-cell').length, 1);
      } finally {
        vc.destroy();
        ss.destroy();
        rf.destroy();
      }
    });
  });
});

describe('PC-054: mountValueCell', () => {
  it('handles vertical drag updates, Shift fine drag, full gesture commit lifecycle, and cancel rollback', () => {
    withDom({}, ({ doc, findByClass }) => {
      const el = doc.createElement('div');
      el.classList.add('caller-cell');
      doc.body.append(el);

      const events = [];
      const handle = mountValueCell(el, {
        label: 'Drive',
        min: 0,
        max: 100,
        value: 50,
        defaultValue: 25,
        unit: '%',
        onGestureStart: (v) => events.push(['start', v]),
        onChange: (v) => events.push(['change', v]),
        onCommit: (v) => events.push(['commit', v]),
        onGestureEnd: (v, info) => events.push(['end', v, info.committed, info.cancelled]),
      });

      const box = findByClass(el, 'mf-vc-box');
      assert.ok(box, 'value box should mount');
      assert.equal(box.getAttribute('role'), 'slider');
      assert.ok(el.classList.contains('caller-cell'), 'must preserve caller class');

      // Drag up by 70px (140px full sweep -> +0.5 norm -> 100)
      box.dispatch('pointerdown', { pointerId: 1, button: 0, pointerType: 'mouse', clientY: 100 });
      box.dispatch('pointermove', { pointerId: 1, clientY: 65 }); // +0.25 -> 75
      assert.ok(Math.abs(handle.getValue() - 75) < 1e-6);

      // Shift fine drag (560px full sweep): moving up 56px -> +0.1 norm -> 85
      box.dispatch('pointermove', { pointerId: 1, clientY: 9, shiftKey: true });
      assert.ok(Math.abs(handle.getValue() - 85) < 1e-6);

      box.dispatch('pointerup', { pointerId: 1, clientY: 9 });
      assert.equal(events[0][0], 'start');
      assert.equal(events[0][1], 50);
      assert.equal(events.at(-2)[0], 'commit');
      assert.ok(Math.abs(events.at(-2)[1] - 85) < 1e-6);
      assert.deepEqual(events.at(-1).slice(2), [true, false]);

      // Pointer cancel must roll back to start value without committing
      const beforeCancel = events.length;
      box.dispatch('pointerdown', { pointerId: 2, button: 0, pointerType: 'mouse', clientY: 100 });
      box.dispatch('pointermove', { pointerId: 2, clientY: 135 }); // down 35px -> 60
      assert.ok(Math.abs(handle.getValue() - 60) < 1e-6);
      box.dispatch('pointercancel', { pointerId: 2 });
      assert.ok(Math.abs(handle.getValue() - 85) < 1e-6, 'cancel should revert value');
      const cancelSlice = events.slice(beforeCancel);
      assert.equal(
        cancelSlice.some((e) => e[0] === 'commit'),
        false,
        'cancelled gesture must not commit',
      );
      assert.deepEqual(cancelSlice.at(-1).slice(2), [false, true]);

      // Alt-click resets to defaultValue (25)
      box.dispatch('pointerdown', {
        pointerId: 3,
        button: 0,
        pointerType: 'mouse',
        clientY: 100,
        altKey: true,
      });
      assert.equal(handle.getValue(), 25);

      handle.destroy();
    });
  });

  it('supports double-click inline numeric type-in with unit parsing, clamping, Enter commit, and Escape cancel', () => {
    withDom({}, ({ doc, findByClass, findByTag }) => {
      const el = doc.createElement('div');
      doc.body.append(el);
      const committed = [];

      const handle = mountValueCell(el, {
        label: 'Cutoff',
        min: 20,
        max: 20000,
        value: 1000,
        scale: 'log',
        unit: 'Hz',
        onCommit: (v) => committed.push(v),
      });

      const box = findByClass(el, 'mf-vc-box');

      // Double-click -> type "2.5k" -> Enter commits 2500 Hz
      box.dispatch('dblclick');
      const input1 = findByTag(box, 'input');
      assert.ok(input1, 'inline numeric input should appear on dblclick');
      input1.value = '2.5k';
      input1.dispatch('keydown', { key: 'Enter' });
      assert.equal(handle.getValue(), 2500);
      assert.deepEqual(committed, [2500]);
      assert.equal(findByTag(box, 'input'), null, 'input should close after commit');

      // Out-of-range value clamps cleanly to max (20000)
      box.dispatch('dblclick');
      const input2 = findByTag(box, 'input');
      input2.value = '99999';
      input2.dispatch('keydown', { key: 'Enter' });
      assert.equal(handle.getValue(), 20000);
      assert.deepEqual(committed, [2500, 20000]);

      // Escape cancels without changing value or emitting commit
      box.dispatch('dblclick');
      const input3 = findByTag(box, 'input');
      input3.value = '440';
      input3.dispatch('keydown', { key: 'Escape' });
      assert.equal(handle.getValue(), 20000);
      assert.deepEqual(committed, [2500, 20000]);
      assert.equal(findByTag(box, 'input'), null);

      handle.destroy();
    });
  });

  it('steps logarithmically in normalized space when scale="log" and linearly with explicit step', () => {
    withDom({}, ({ doc, findByClass }) => {
      const logEl = doc.createElement('div');
      const linEl = doc.createElement('div');
      doc.body.append(logEl, linEl);

      const logCell = mountValueCell(logEl, {
        label: 'Freq',
        min: 20,
        max: 20000,
        value: 100,
        scale: 'log',
        unit: 'Hz',
      });
      const linCell = mountValueCell(linEl, {
        label: 'Voices',
        min: 0,
        max: 16,
        step: 2,
        value: 4,
      });

      const logBox = findByClass(logEl, 'mf-vc-box');
      const linBox = findByClass(linEl, 'mf-vc-box');

      // Log ArrowUp: 0.01 norm -> 100 * 1000^0.01 ~= 107.152
      logBox.dispatch('keydown', { key: 'ArrowUp' });
      assert.ok(Math.abs(logCell.getValue() - 100 * Math.pow(1000, 0.01)) < 1e-3);

      // ArrowDown returns to 100
      logBox.dispatch('keydown', { key: 'ArrowDown' });
      assert.ok(Math.abs(logCell.getValue() - 100) < 1e-3);

      // Alt+ArrowUp fine: 0.002 norm
      logBox.dispatch('keydown', { key: 'ArrowUp', altKey: true });
      assert.ok(Math.abs(logCell.getValue() - 100 * Math.pow(1000, 0.002)) < 1e-3);

      // Shift+ArrowUp coarse: 0.1 norm
      logCell.setValue(100);
      logBox.dispatch('keydown', { key: 'ArrowUp', shiftKey: true });
      assert.ok(Math.abs(logCell.getValue() - 100 * Math.pow(1000, 0.1)) < 1e-2);

      // Home / End
      logBox.dispatch('keydown', { key: 'Home' });
      assert.equal(logCell.getValue(), 20);
      logBox.dispatch('keydown', { key: 'End' });
      assert.equal(logCell.getValue(), 20000);

      // Linear explicit step=2
      linBox.dispatch('keydown', { key: 'ArrowUp' });
      assert.equal(linCell.getValue(), 6);
      linBox.dispatch('keydown', { key: 'PageUp' });
      assert.equal(linCell.getValue(), 8);

      logCell.destroy();
      linCell.destroy();
    });
  });

  it('supports setModRange, setEffectiveValue, PC-017 modSession registration/click-assign, and destroy cleanup', () => {
    withDom({}, ({ doc, win, findByClass }) => {
      const el = doc.createElement('div');
      doc.body.append(el);

      const routes = [];
      const session = createModulationSession({
        window: win,
        getSources: () => [{ id: 'lfo1', label: 'LFO 1', colour: 'var(--mf-cyan)' }],
        getRoutes: () => routes,
        commitPreview: (payload) => {
          routes.push({ ...payload, enabled: true });
        },
      });

      const handle = mountValueCell(el, {
        label: 'Reso',
        min: 0,
        max: 100,
        value: 50,
        modSession: session,
        targetId: 'filter.reso',
      });

      assert.ok(session.getTargetEntry('filter.reso'), 'must register target with modSession');
      assert.equal(el.dataset.modTarget, 'filter.reso');

      const rangeEl = findByClass(el, 'mf-vc-mod-range');
      const liveEl = findByClass(el, 'mf-vc-mod-live');

      // Explicit modRange + effectiveValue
      handle.setModRange(20, 80);
      assert.equal(rangeEl.hidden, false);
      assert.equal(rangeEl.style.left, '20.00%');
      assert.equal(rangeEl.style.width, '60.00%');
      assert.equal(el.dataset.modActive, 'true');

      handle.setEffectiveValue(70);
      assert.equal(liveEl.hidden, false);
      assert.equal(liveEl.style.left, '50.00%');
      assert.equal(liveEl.style.width, '20.00%');

      handle.setModRange(null);
      handle.setEffectiveValue(null);
      assert.equal(rangeEl.hidden, true);
      assert.equal(liveEl.hidden, true);

      // Click-assign when a source is selected in modSession
      session.setSelectedSource('lfo1');
      const box = findByClass(el, 'mf-vc-box');
      box.dispatch('pointerdown', { pointerId: 1, button: 0, pointerType: 'mouse', clientY: 50 });
      box.dispatch('pointerup', { pointerId: 1, clientY: 50 });
      assert.equal(routes.length, 1, 'click with selectedSourceId should assign mod route');
      assert.equal(routes[0].sourceId, 'lfo1');
      assert.equal(routes[0].targetId, 'filter.reso');
      assert.equal(el.dataset.modActive, 'true');

      // Disabled blocks interaction
      handle.setDisabled(true);
      box.dispatch('keydown', { key: 'ArrowUp' });
      assert.equal(handle.getValue(), 50);

      // Destroy unregisters target and cleans DOM
      handle.destroy();
      assert.equal(session.getTargetEntry('filter.reso'), null, 'destroy must detach modSession');
      assert.equal(el.children.length, 0);
      assert.equal(el.classList.contains('mf-value-cell'), false);
      assert.equal(el.dataset.modTarget, undefined);

      session.destroy();
    });
  });
});

describe('PC-054: mountStepSelector', () => {
  it('steps with ‹/› buttons and ArrowLeft/ArrowRight with wrap=true and wrap=false without native <select>', () => {
    withDom({}, ({ doc, findByClass, findByTag }) => {
      const wrapEl = doc.createElement('div');
      const clampEl = doc.createElement('div');
      doc.body.append(wrapEl, clampEl);

      const wrapEvents = [];
      const wrapSel = mountStepSelector(wrapEl, {
        label: 'Shape',
        choices: ['Sine', 'Saw', { value: 'sqr', label: 'Square' }],
        value: 'Sine',
        onChange: (v) => wrapEvents.push(['change', v]),
        onCommit: (v) => wrapEvents.push(['commit', v]),
      });

      assert.equal(findByTag(wrapEl, 'select'), null, 'must never render a native <select>');
      const prevBtn = findByClass(wrapEl, 'mf-ss-prev');
      const nextBtn = findByClass(wrapEl, 'mf-ss-next');
      const trigger = findByClass(wrapEl, 'mf-ss-trigger');

      // Wrap backwards from index 0 -> 'sqr'
      prevBtn.dispatch('click');
      assert.equal(wrapSel.getValue(), 'sqr');
      assert.deepEqual(wrapEvents, [
        ['change', 'sqr'],
        ['commit', 'sqr'],
      ]);

      // Wrap forwards from last -> 'Sine'
      nextBtn.dispatch('click');
      assert.equal(wrapSel.getValue(), 'Sine');

      // Keyboard ArrowRight / ArrowLeft
      trigger.dispatch('keydown', { key: 'ArrowRight' });
      assert.equal(wrapSel.getValue(), 'Saw');
      trigger.dispatch('keydown', { key: 'ArrowLeft' });
      assert.equal(wrapSel.getValue(), 'Sine');

      // Non-wrapping selector clamps and disables boundary buttons
      const clampSel = mountStepSelector(clampEl, {
        label: 'Slope',
        choices: [
          { value: 12, label: '12 dB' },
          { value: 18, label: '18 dB', disabled: true },
          { value: 24, label: '24 dB' },
        ],
        value: 12,
        wrap: false,
      });

      const cPrev = findByClass(clampEl, 'mf-ss-prev');
      const cNext = findByClass(clampEl, 'mf-ss-next');
      assert.equal(cPrev.disabled, true, 'prev button disabled at lower clamp bound');
      assert.equal(cNext.disabled, false);

      cPrev.dispatch('click');
      assert.equal(clampSel.getValue(), 12, 'must stay clamped at first item');

      // Stepping forward skips disabled '18 dB' -> lands on 24
      cNext.dispatch('click');
      assert.equal(clampSel.getValue(), 24);
      assert.equal(cNext.disabled, true, 'next button disabled at upper clamp bound');

      wrapSel.destroy();
      clampSel.destroy();
    });
  });

  it('opens a themed viewport-clamped floating dropdown, supports keyboard/typeahead selection, Escape close, and destroy cleanup', () => {
    withDom({ innerWidth: 320, innerHeight: 200 }, ({ doc, findByClass, findAllByClass }) => {
      const hostPanel = doc.createElement('div');
      hostPanel.setAttribute('data-mf-theme', 'daylight-lab');
      hostPanel.setAttribute('data-mf-surface', 'well');
      const el = doc.createElement('div');
      hostPanel.append(el);
      doc.body.append(hostPanel);

      const commits = [];
      const sel = mountStepSelector(el, {
        label: 'Mode',
        choices: ['Lowpass', 'Bandpass', 'Highpass', 'Notch'],
        value: 'Lowpass',
        onCommit: (v) => commits.push(v),
      });

      const row = findByClass(el, 'mf-ss-row');
      // Place near bottom-right edge so menu must clamp horizontally and flip upward
      row._setRect({ left: 260, top: 168, right: 315, bottom: 194, width: 55, height: 26 });

      const trigger = findByClass(el, 'mf-ss-trigger');
      trigger.dispatch('keydown', { key: 'Enter' });

      const menu = findByClass(doc.body, 'mf-ss-menu');
      assert.ok(menu, 'floating menu should be mounted in body');
      assert.equal(menu.hidden, false, 'Enter should open menu');
      assert.equal(trigger.getAttribute('aria-expanded'), 'true');
      assert.equal(menu.getAttribute('data-mf-theme'), 'daylight-lab');
      assert.equal(menu.getAttribute('data-mf-surface'), 'well');

      // Viewport clamping verification
      const leftPx = Number.parseInt(menu.style.left, 10);
      const topPx = Number.parseInt(menu.style.top, 10);
      assert.ok(
        leftPx <= 320 - 132 - 4,
        `menu left (${leftPx}) should clamp inside 320px viewport`,
      );
      assert.ok(topPx < 168, `menu top (${topPx}) should flip above trigger near bottom edge`);

      // Keyboard navigation: ArrowDown -> Bandpass, typeahead 'n' -> Notch, Enter selects Notch
      menu.dispatch('keydown', { key: 'ArrowDown' });
      const opts = findAllByClass(menu, 'mf-ss-option');
      assert.ok(opts[1].classList.contains('is-highlighted'));

      menu.dispatch('keydown', { key: 'n' });
      assert.ok(
        opts[3].classList.contains('is-highlighted'),
        'typeahead "n" should highlight Notch',
      );

      menu.dispatch('keydown', { key: 'Enter' });
      assert.equal(sel.getValue(), 'Notch');
      assert.equal(menu.hidden, true, 'selecting option should close menu');
      assert.deepEqual(commits, ['Notch']);

      // Open with Space, then close with Escape without changing value
      trigger.dispatch('keydown', { key: ' ' });
      assert.equal(menu.hidden, false);
      menu.dispatch('keydown', { key: 'ArrowUp' });
      menu.dispatch('keydown', { key: 'Escape' });
      assert.equal(menu.hidden, true);
      assert.equal(sel.getValue(), 'Notch');
      assert.equal(trigger.getAttribute('aria-expanded'), 'false');

      // setChoices updates choices cleanly
      sel.setChoices(['Mono', 'Poly'], 'Poly');
      assert.equal(sel.getValue(), 'Poly');

      // Destroy removes portal menu from body
      sel.destroy();
      assert.equal(findByClass(doc.body, 'mf-ss-menu'), null, 'destroy must remove floating menu');
      assert.equal(el.children.length, 0);
    });
  });
});

describe('PC-054: mountReadoutField', () => {
  it('supports primary drag, inline type-in, dual-unit SEMI/CENT independent editing, mod bar, and destroy cleanup', () => {
    withDom({}, ({ doc, win, findByClass, findByTag }) => {
      const el = doc.createElement('div');
      doc.body.append(el);

      const primaryLog = [];
      const secondaryLog = [];
      const session = createModulationSession({
        window: win,
        getSources: () => [{ id: 'env1', label: 'ENV 1' }],
        getRoutes: () => [],
      });

      const handle = mountReadoutField(el, {
        groupLabel: 'PITCH',
        label: 'SEMI',
        min: -24,
        max: 24,
        step: 1,
        value: 0,
        signed: true,
        onChange: (v) => primaryLog.push(['change', v]),
        onCommit: (v) => primaryLog.push(['commit', v]),
        secondary: {
          label: 'CENT',
          min: -50,
          max: 50,
          step: 1,
          value: 0,
          signed: true,
          onChange: (v) => secondaryLog.push(['change', v]),
          onCommit: (v) => secondaryLog.push(['commit', v]),
        },
        modSession: session,
        targetId: 'osc1.pitch',
      });

      assert.ok(el.classList.contains('is-dual'));
      const primarySeg = findByClass(el, 'mf-rf-primary');
      const secondarySeg = findByClass(el, 'mf-rf-secondary');
      assert.ok(primarySeg && secondarySeg, 'dual-unit segments should both mount');
      assert.equal(primarySeg.getAttribute('role'), 'slider');
      assert.equal(secondarySeg.getAttribute('role'), 'slider');

      // Drag primary SEMI up by 35px (0.25 norm * 48 span = +12 semitones)
      primarySeg.dispatch('pointerdown', {
        pointerId: 1,
        button: 0,
        pointerType: 'mouse',
        clientY: 100,
      });
      primarySeg.dispatch('pointermove', { pointerId: 1, clientY: 65 });
      primarySeg.dispatch('pointerup', { pointerId: 1, clientY: 65 });

      assert.equal(handle.getValue(), 12);
      assert.equal(handle.getSecondaryValue(), 0, 'primary drag must not alter secondary CENT');
      assert.equal(secondaryLog.length, 0);
      assert.equal(primaryLog.at(-1)[0], 'commit');
      assert.equal(primaryLog.at(-1)[1], 12);
      assert.equal(findByClass(primarySeg, 'mf-rf-value').textContent, '+12');

      // Double-click type-in on primary SEMI with out-of-range clamp
      primarySeg.dispatch('dblclick');
      const pInput = findByTag(primarySeg, 'input');
      assert.ok(pInput);
      pInput.value = '-99';
      pInput.dispatch('keydown', { key: 'Enter' });
      assert.equal(handle.getValue(), -24);

      // Drag secondary CENT independently (down 35px -> -0.25 norm * 100 span = -25 cents)
      secondarySeg.dispatch('pointerdown', {
        pointerId: 2,
        button: 0,
        pointerType: 'mouse',
        clientY: 100,
      });
      secondarySeg.dispatch('pointermove', { pointerId: 2, clientY: 135 });
      secondarySeg.dispatch('pointerup', { pointerId: 2, clientY: 135 });

      assert.equal(handle.getSecondaryValue(), -25);
      assert.equal(handle.getValue(), -24, 'secondary drag must not alter primary SEMI');
      assert.equal(secondaryLog.at(-1)[0], 'commit');
      assert.equal(secondaryLog.at(-1)[1], -25);

      // Programmatic setSecondaryValue updates display silently
      const secCountBefore = secondaryLog.length;
      handle.setSecondaryValue(15);
      assert.equal(handle.getSecondaryValue(), 15);
      assert.equal(findByClass(secondarySeg, 'mf-rf-value').textContent, '+15');
      assert.equal(secondaryLog.length, secCountBefore);

      // Mod range & effective value render under readout
      const rangeEl = findByClass(el, 'mf-rf-mod-range');
      const liveEl = findByClass(el, 'mf-rf-mod-live');
      handle.setValue(0);
      handle.setModRange(-12, 12);
      assert.equal(rangeEl.hidden, false);
      assert.equal(rangeEl.style.left, '25.00%');
      assert.equal(rangeEl.style.width, '50.00%');
      assert.equal(el.dataset.modActive, 'true');

      handle.setEffectiveValue(12);
      assert.equal(liveEl.hidden, false);
      assert.equal(liveEl.style.left, '50.00%');
      assert.equal(liveEl.style.width, '25.00%');

      // Destroy cleans up modSession target and DOM
      assert.ok(session.getTargetEntry('osc1.pitch'));
      handle.destroy();
      assert.equal(session.getTargetEntry('osc1.pitch'), null);
      assert.equal(el.children.length, 0);
      assert.equal(el.classList.contains('mf-readout-field'), false);
      assert.equal(el.classList.contains('is-dual'), false);

      session.destroy();
    });
  });

  it('handles single-unit mode gracefully when secondary is omitted', () => {
    withDom({}, ({ doc, findByClass }) => {
      const el = doc.createElement('div');
      doc.body.append(el);
      const handle = mountReadoutField(el, {
        label: 'TEMPO',
        min: 40,
        max: 240,
        step: 1,
        value: 120,
        unit: 'BPM',
      });
      assert.equal(el.classList.contains('is-dual'), false);
      assert.equal(findByClass(el, 'mf-rf-secondary'), null);
      assert.equal(handle.getSecondaryValue(), undefined);
      handle.setSecondaryValue(10); // safe no-op
      assert.equal(handle.getSecondaryValue(), undefined);
      assert.equal(handle.getValue(), 120);
      handle.destroy();
    });
  });
});
