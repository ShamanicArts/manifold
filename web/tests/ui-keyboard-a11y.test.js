import test from 'node:test';
import assert from 'node:assert/strict';
import { THEME_PRESETS, applyTheme } from '../../packages/manifold/ui/theme.js';
import { mountPresetBar, mountThemeSwitcher } from '../../packages/manifold/ui/workflow-widgets.js';
import { mountStepSelector } from '../../packages/manifold/ui/value-controls.js';
import { mountKeyboard } from '../../packages/manifold/ui/keyboard.js';
import { mountDropdown } from '../../packages/manifold/ui/dropdown.js';
import { mountButton, mountSegmented, mountToggle } from '../../packages/manifold/ui/widgets.js';

function createA11yFakeDom() {
  const winListeners = new Map();
  const docListeners = new Map();
  let activeElement = null;
  let doc = null;

  function matchesSimple(el, sel) {
    const s = sel.trim();
    if (!s || !el || el.nodeType !== 1) return false;
    if (s.startsWith('.')) return el.classList.contains(s.slice(1));
    if (s.startsWith('#')) return el.id === s.slice(1);
    const attrMatch = /^\[([a-zA-Z0-9_-]+)(?:="([^"]*)")?\]$/.exec(s);
    if (attrMatch) {
      const [, attr, val] = attrMatch;
      if (val === undefined) return el.hasAttribute(attr);
      return el.getAttribute(attr) === val;
    }
    return el.tagName === s.toUpperCase();
  }

  function matchesList(el, selectorList) {
    return String(selectorList)
      .split(',')
      .some((part) => matchesSimple(el, part));
  }

  function makeCanvasCtx() {
    return {
      fillStyle: '',
      strokeStyle: '',
      lineWidth: 1,
      font: '',
      textAlign: 'left',
      textBaseline: 'alphabetic',
      setTransform() {},
      clearRect() {},
      save() {},
      restore() {},
      beginPath() {},
      closePath() {},
      moveTo() {},
      lineTo() {},
      quadraticCurveTo() {},
      arc() {},
      arcTo() {},
      roundRect() {},
      rect() {},
      clip() {},
      fill() {},
      stroke() {},
      fillRect() {},
      strokeRect() {},
      fillText() {},
      measureText(t) {
        return { width: String(t).length * 6 };
      },
    };
  }

  function createElement(tag = 'div') {
    const attrs = new Map();
    const listeners = new Map();
    const classes = new Set();
    const customProps = new Map();
    const scrollCalls = [];
    const focusCalls = [];
    let idVal = '';
    let valueVal = '';
    let textContentVal = '';
    let rect = { left: 40, top: 40, right: 200, bottom: 72, width: 160, height: 32 };

    const el = {
      nodeType: 1,
      tagName: String(tag).toUpperCase(),
      ownerDocument: null,
      parentElement: null,
      children: [],
      dataset: {},
      tabIndex: 0,
      hidden: false,
      disabled: false,
      type: '',
      placeholder: '',
      title: '',
      isConnected: false,
      clientWidth: 240,
      clientHeight: 28,
      width: 240,
      height: 28,
      _scrollCalls: scrollCalls,
      _focusCalls: focusCalls,
      get id() {
        return idVal;
      },
      set id(v) {
        idVal = String(v ?? '');
        attrs.set('id', idVal);
      },
      get value() {
        return valueVal;
      },
      set value(v) {
        valueVal = String(v ?? '');
      },
      get textContent() {
        return textContentVal;
      },
      set textContent(v) {
        textContentVal = String(v ?? '');
      },
      get className() {
        return [...classes].join(' ');
      },
      set className(v) {
        classes.clear();
        for (const tok of String(v ?? '')
          .split(/\s+/)
          .filter(Boolean)) {
          classes.add(tok);
        }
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
      },
      classList: {
        add(...names) {
          for (const n of names) if (n) classes.add(n);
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
          } else if (force) classes.add(name);
          else classes.delete(name);
        },
      },
      setAttribute(k, v) {
        if (k === 'id') idVal = String(v);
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
      closest(selectorList) {
        let cur = this;
        while (cur) {
          if (matchesList(cur, selectorList)) return cur;
          cur = cur.parentElement ?? null;
        }
        return null;
      },
      appendChild(node) {
        if (!node) return node;
        if (node.parentElement) node.remove();
        node.parentElement = el;
        node.ownerDocument = doc;
        node.isConnected = true;
        el.children.push(node);
        return node;
      },
      removeChild(node) {
        const idx = el.children.indexOf(node);
        if (idx >= 0) {
          el.children.splice(idx, 1);
          node.parentElement = null;
          node.isConnected = false;
        }
        return node;
      },
      append(...nodes) {
        for (const n of nodes) el.appendChild(n);
      },
      replaceChildren(...nodes) {
        for (const prev of [...el.children]) {
          prev.parentElement = null;
          prev.isConnected = false;
          if (activeElement === prev) activeElement = null;
        }
        el.children.length = 0;
        for (const n of nodes) el.appendChild(n);
      },
      remove() {
        if (el.parentElement) el.parentElement.removeChild(el);
        if (activeElement === el) activeElement = null;
        el.isConnected = false;
      },
      contains(target) {
        let cur = target;
        while (cur) {
          if (cur === el) return true;
          cur = cur.parentElement ?? null;
        }
        return false;
      },
      querySelector(sel) {
        const walk = (node) => {
          for (const ch of node.children) {
            if (matchesList(ch, sel)) return ch;
            const hit = walk(ch);
            if (hit) return hit;
          }
          return null;
        };
        return walk(el);
      },
      querySelectorAll(sel) {
        const out = [];
        const walk = (node) => {
          for (const ch of node.children) {
            if (matchesList(ch, sel)) out.push(ch);
            walk(ch);
          }
        };
        walk(el);
        return out;
      },
      getBoundingClientRect() {
        return { ...rect };
      },
      focus(opts) {
        activeElement = el;
        focusCalls.push(opts ?? {});
      },
      blur() {
        if (activeElement === el) activeElement = doc?.body ?? null;
      },
      scrollIntoView(opts) {
        scrollCalls.push(opts ?? {});
      },
      select() {},
      getContext() {
        return makeCanvasCtx();
      },
      addEventListener(type, fn) {
        if (!listeners.has(type)) listeners.set(type, new Set());
        listeners.get(type).add(fn);
      },
      removeEventListener(type, fn) {
        listeners.get(type)?.delete(fn);
      },
      dispatch(type, init = {}) {
        const event = {
          type,
          target: init.target ?? el,
          currentTarget: el,
          key: '',
          code: '',
          repeat: false,
          ctrlKey: false,
          metaKey: false,
          altKey: false,
          shiftKey: false,
          defaultPrevented: false,
          propagationStopped: false,
          preventDefault() {
            this.defaultPrevented = true;
          },
          stopPropagation() {
            this.propagationStopped = true;
          },
          ...init,
        };
        let cur = el;
        while (cur) {
          event.currentTarget = cur;
          for (const fn of [...(cur._listeners.get(type) ?? [])]) {
            fn(event);
          }
          if (event.propagationStopped) break;
          cur = cur.parentElement;
        }
        if (!event.propagationStopped) {
          for (const fn of [...(docListeners.get(type) ?? [])]) fn(event);
          for (const fn of [...(winListeners.get(type) ?? [])]) fn(event);
        }
        return event;
      },
      _listeners: listeners,
    };
    return el;
  }

  const head = createElement('head');
  const body = createElement('body');
  const documentElement = createElement('html');
  documentElement.isConnected = true;
  documentElement.append(head, body);

  const win = {
    innerWidth: 1280,
    innerHeight: 720,
    devicePixelRatio: 1,
    addEventListener(type, fn) {
      if (!winListeners.has(type)) winListeners.set(type, new Set());
      winListeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      winListeners.get(type)?.delete(fn);
    },
    dispatch(type, init = {}) {
      const event = {
        type,
        target: init.target ?? body,
        key: '',
        code: '',
        repeat: false,
        ctrlKey: false,
        metaKey: false,
        altKey: false,
        shiftKey: false,
        defaultPrevented: false,
        preventDefault() {
          this.defaultPrevented = true;
        },
        stopPropagation() {},
        ...init,
      };
      for (const fn of [...(winListeners.get(type) ?? [])]) fn(event);
      return event;
    },
  };

  doc = {
    head,
    body,
    documentElement,
    defaultView: win,
    get activeElement() {
      return activeElement;
    },
    set activeElement(el) {
      activeElement = el;
    },
    createElement(tag) {
      const el = createElement(tag);
      el.ownerDocument = doc;
      return el;
    },
    getElementById(id) {
      return documentElement.querySelector(`#${id}`);
    },
    addEventListener(type, fn) {
      if (!docListeners.has(type)) docListeners.set(type, new Set());
      docListeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      docListeners.get(type)?.delete(fn);
    },
  };

  head.ownerDocument = doc;
  body.ownerDocument = doc;
  documentElement.ownerDocument = doc;

  return { doc, win };
}

function withDom(fn) {
  const env = createA11yFakeDom();
  const prevDoc = globalThis.document;
  const prevWin = globalThis.window;
  globalThis.document = env.doc;
  globalThis.window = env.win;
  try {
    return fn(env);
  } finally {
    globalThis.document = prevDoc;
    globalThis.window = prevWin;
  }
}

test('PC-057: mountThemeSwitcher supports closed arrows/Home/End/typeahead, open listbox nav, and preserves trigger focus', () => {
  withDom(({ doc }) => {
    const host = doc.createElement('div');
    doc.body.append(host);

    const themes = Object.entries(THEME_PRESETS)
      .slice(0, 6)
      .map(([id, def]) => ({ id, name: def.name ?? id }));
    const changes = [];
    const switcher = mountThemeSwitcher(host, {
      themes,
      active: themes[0].id,
      onChange: (id) => changes.push(id),
    });

    const trigger = host.querySelector('.mf-theme-switcher-trigger');
    assert.ok(trigger, 'trigger must exist');
    assert.equal(trigger.getAttribute('role'), 'combobox');
    trigger.focus();
    assert.equal(doc.activeElement, trigger);

    // Closed ArrowDown / ArrowRight step forward and NEVER destroy trigger or drop focus
    trigger.dispatch('keydown', { key: 'ArrowDown' });
    assert.equal(switcher.getThemeId(), themes[1].id);
    assert.equal(
      host.querySelector('.mf-theme-switcher-trigger'),
      trigger,
      'trigger DOM node must persist',
    );
    assert.equal(doc.activeElement, trigger, 'focus must stay on trigger after ArrowDown');

    trigger.dispatch('keydown', { key: 'ArrowRight' });
    assert.equal(switcher.getThemeId(), themes[2].id);
    assert.equal(doc.activeElement, trigger);

    // Closed ArrowUp / ArrowLeft step backward
    trigger.dispatch('keydown', { key: 'ArrowUp' });
    assert.equal(switcher.getThemeId(), themes[1].id);
    trigger.dispatch('keydown', { key: 'ArrowLeft' });
    assert.equal(switcher.getThemeId(), themes[0].id);
    assert.equal(doc.activeElement, trigger);

    // Home / End
    trigger.dispatch('keydown', { key: 'End' });
    assert.equal(switcher.getThemeId(), themes[themes.length - 1].id);
    trigger.dispatch('keydown', { key: 'Home' });
    assert.equal(switcher.getThemeId(), themes[0].id);
    assert.equal(doc.activeElement, trigger);

    // External applyTheme must also preserve trigger node and focus
    applyTheme(doc.documentElement, themes[3].id);
    assert.equal(switcher.getThemeId(), themes[3].id);
    assert.equal(host.querySelector('.mf-theme-switcher-trigger'), trigger);
    assert.equal(doc.activeElement, trigger);

    // Closed printable keys must NOT hijack QWERTY instrument playing
    const beforeClosedKey = switcher.getThemeId();
    const targetTheme =
      themes.find(
        (t, idx) => idx !== 3 && t.name[0].toLowerCase() !== themes[3].name[0].toLowerCase(),
      ) ?? themes[0];
    trigger.dispatch('keydown', { key: targetTheme.name[0].toLowerCase() });
    assert.equal(
      switcher.getThemeId(),
      beforeClosedKey,
      'closed printable key must not switch theme (reserved for QWERTY instrument play)',
    );
    assert.equal(doc.activeElement, trigger);

    // Open drawer with Alt+ArrowDown
    const beforeOpen = switcher.getThemeId();
    trigger.dispatch('keydown', { key: 'ArrowDown', altKey: true });
    const drawer = doc.body.querySelector('.mf-theme-switcher-drawer');
    assert.ok(drawer, 'Alt+ArrowDown must open listbox drawer');
    assert.equal(drawer.getAttribute('role'), 'listbox');
    const opts = drawer.querySelectorAll('.mf-theme-switcher-option');
    assert.equal(opts.length, themes.length);
    assert.equal(opts[0].getAttribute('role'), 'option');

    // Navigate open drawer with ArrowDown and commit with Enter
    const startIdx = themes.findIndex((t) => t.id === beforeOpen);
    const nextIdx = (startIdx + 1) % themes.length;
    drawer.dispatch('keydown', { key: 'ArrowDown' });
    assert.equal(drawer.getAttribute('aria-activedescendant'), opts[nextIdx].id);
    assert.ok(opts[nextIdx]._scrollCalls.length > 0, 'active option must scrollIntoView');

    drawer.dispatch('keydown', { key: 'Enter' });
    assert.equal(switcher.getThemeId(), themes[nextIdx].id);
    assert.equal(
      doc.body.querySelector('.mf-theme-switcher-drawer'),
      null,
      'Enter must close drawer',
    );
    assert.equal(doc.activeElement, trigger, 'Enter must restore focus to trigger');

    // Open with Enter, move highlight, then Escape restores focus without changing theme
    const committed = switcher.getThemeId();
    trigger.dispatch('keydown', { key: 'Enter' });
    const drawer2 = doc.body.querySelector('.mf-theme-switcher-drawer');
    assert.ok(drawer2);
    drawer2.dispatch('keydown', { key: 'ArrowDown' });
    drawer2.dispatch('keydown', { key: 'Escape' });
    assert.equal(
      doc.body.querySelector('.mf-theme-switcher-drawer'),
      null,
      'Escape must close drawer',
    );
    assert.equal(switcher.getThemeId(), committed, 'Escape must not change committed theme');
    assert.equal(doc.activeElement, trigger, 'Escape must restore focus to trigger');

    assert.ok(changes.length >= 6);
    switcher.destroy();
  });
});

test('PC-057: mountPresetBar supports closed arrow stepping, open listbox/search nav with live audition, and preserves trigger focus', () => {
  withDom(({ doc }) => {
    const host = doc.createElement('div');
    doc.body.append(host);

    const presets = [
      { id: 'init', name: 'Init Saw', category: 'Lead' },
      { id: 'brass', name: 'Analog Brass', category: 'Brass' },
      { id: 'pad', name: 'Glass Pad', category: 'Pad' },
      { id: 'bass', name: 'Sub Bass', category: 'Bass' },
    ];
    const selectedLog = [];
    const bar = mountPresetBar(host, {
      presets,
      active: 'init',
      onSelect: (p) => selectedLog.push(p.id),
    });

    const trigger = host.querySelector('.mf-preset-trigger');
    assert.ok(trigger, 'preset trigger must exist');
    assert.equal(trigger.getAttribute('role'), 'combobox');
    trigger.focus();
    assert.equal(doc.activeElement, trigger);

    // Closed ArrowDown / ArrowRight / ArrowUp / ArrowLeft / Home / End keep trigger DOM & focus
    trigger.dispatch('keydown', { key: 'ArrowDown' });
    assert.equal(selectedLog.at(-1), 'brass');
    assert.equal(
      host.querySelector('.mf-preset-trigger'),
      trigger,
      'trigger DOM node must persist',
    );
    assert.equal(doc.activeElement, trigger, 'focus must stay on trigger after ArrowDown');

    trigger.dispatch('keydown', { key: 'ArrowRight' });
    assert.equal(selectedLog.at(-1), 'pad');
    trigger.dispatch('keydown', { key: 'ArrowUp' });
    assert.equal(selectedLog.at(-1), 'brass');
    trigger.dispatch('keydown', { key: 'ArrowLeft' });
    assert.equal(selectedLog.at(-1), 'init');
    trigger.dispatch('keydown', { key: 'End' });
    assert.equal(selectedLog.at(-1), 'bass');
    trigger.dispatch('keydown', { key: 'Home' });
    assert.equal(selectedLog.at(-1), 'init');
    assert.equal(doc.activeElement, trigger);

    // Closed printable key ('g') must NOT hijack QWERTY instrument playing
    trigger.dispatch('keydown', { key: 'g' });
    assert.equal(selectedLog.at(-1), 'init');
    assert.equal(doc.activeElement, trigger);

    // Step to 'pad' via ArrowDown so open-drawer ArrowDown below still steps to 'bass'
    trigger.dispatch('keydown', { key: 'ArrowDown' });
    trigger.dispatch('keydown', { key: 'ArrowDown' });
    assert.equal(selectedLog.at(-1), 'pad');

    // Open drawer via Space
    trigger.dispatch('keydown', { key: ' ' });
    const drawer = doc.body.querySelector('.mf-preset-drawer');
    assert.ok(drawer, 'Space must open preset drawer');
    const searchInput = drawer.querySelector('input');
    const listbox = drawer.querySelector('[role="listbox"]');
    assert.ok(searchInput && listbox, 'drawer must contain search input and role="listbox"');
    const rows = drawer.querySelectorAll('[role="option"]');
    assert.equal(rows.length, 4);

    // ArrowDown from search input highlights next row, sets aria-activedescendant, scrolls, and live-auditions
    searchInput.dispatch('keydown', { key: 'ArrowDown' });
    assert.equal(selectedLog.at(-1), 'bass', 'open ArrowDown must live-audition next preset');
    assert.equal(searchInput.getAttribute('aria-activedescendant'), rows[3].id);
    assert.ok(rows[3]._scrollCalls.length > 0);

    // Enter commits, closes drawer, and restores focus to trigger
    searchInput.dispatch('keydown', { key: 'Enter' });
    assert.equal(doc.body.querySelector('.mf-preset-drawer'), null);
    assert.equal(doc.activeElement, trigger, 'Enter must restore focus to preset trigger');

    // Open with Alt+ArrowDown, press Escape -> closes and restores focus
    trigger.dispatch('keydown', { key: 'ArrowDown', altKey: true });
    const drawer2 = doc.body.querySelector('.mf-preset-drawer');
    assert.ok(drawer2);
    drawer2.querySelector('input').dispatch('keydown', { key: 'Escape' });
    assert.equal(doc.body.querySelector('.mf-preset-drawer'), null);
    assert.equal(doc.activeElement, trigger, 'Escape must restore focus to preset trigger');

    bar.destroy();
  });
});

test('PC-057: mountStepSelector steps directly on closed ArrowDown/ArrowUp/typeahead and opens on Alt+ArrowDown/Enter/Space', () => {
  withDom(({ doc }) => {
    const host = doc.createElement('div');
    doc.body.append(host);

    const sel = mountStepSelector(host, {
      label: 'Filter',
      choices: ['Lowpass', 'Bandpass', 'Highpass', 'Notch'],
      value: 'Lowpass',
    });

    const trigger = host.querySelector('.mf-ss-trigger');
    const menu = doc.body.querySelector('.mf-ss-menu');
    assert.ok(trigger && menu);
    trigger.focus();

    // Closed ArrowDown steps +1 without opening menu and keeps focus
    trigger.dispatch('keydown', { key: 'ArrowDown' });
    assert.equal(sel.getValue(), 'Bandpass');
    assert.equal(menu.hidden, true, 'closed ArrowDown must step directly instead of opening menu');
    assert.equal(doc.activeElement, trigger);

    // Closed ArrowUp steps -1
    trigger.dispatch('keydown', { key: 'ArrowUp' });
    assert.equal(sel.getValue(), 'Lowpass');
    assert.equal(menu.hidden, true);
    assert.equal(doc.activeElement, trigger);

    // Closed Home / End step cleanly; closed printable letters do NOT hijack QWERTY play
    trigger.dispatch('keydown', { key: 'End' });
    assert.equal(sel.getValue(), 'Notch');
    trigger.dispatch('keydown', { key: 'Home' });
    assert.equal(sel.getValue(), 'Lowpass');
    trigger.dispatch('keydown', { key: 'h' });
    assert.equal(
      sel.getValue(),
      'Lowpass',
      'closed printable key must not mutate step-selector (reserved for QWERTY instrument play)',
    );
    assert.equal(menu.hidden, true);

    // Alt+ArrowDown opens menu, open typeahead 'h' highlights Highpass, Escape closes and restores focus
    trigger.dispatch('keydown', { key: 'ArrowDown', altKey: true });
    assert.equal(menu.hidden, false, 'Alt+ArrowDown must open step-selector menu');
    menu.dispatch('keydown', { key: 'h' });
    assert.ok(
      menu.getAttribute('aria-activedescendant')?.endsWith('-opt-2'),
      'open-menu typeahead must highlight Highpass',
    );
    menu.dispatch('keydown', { key: 'Escape' });
    assert.equal(menu.hidden, true);
    assert.equal(doc.activeElement, trigger);

    sel.destroy();
  });
});

test('PC-057: mountKeyboard ignores defaultPrevented events and custom listbox/menu/combobox/selector targets', () => {
  withDom(({ doc, win }) => {
    const kbHost = doc.createElement('div');
    doc.body.append(kbHost);

    const midiEvents = [];
    const octaveChanges = [];
    const kb = mountKeyboard(
      kbHost,
      {
        globalKeys: true,
        octaves: 2,
        onOctaveChange: (first) => octaveChanges.push(first),
      },
      (ev) => midiEvents.push(ev),
      'test',
    );

    // Normal target plays a note on 'a'
    const normalDiv = doc.createElement('div');
    doc.body.append(normalDiv);
    win.dispatch('keydown', { key: 'a', code: 'KeyA', target: normalDiv });
    assert.equal(midiEvents.length, 1, 'normal keydown on body/div must trigger note-on');
    assert.equal(midiEvents[0].event.type, 'note-on');
    win.dispatch('keyup', { key: 'a', code: 'KeyA', target: normalDiv });
    midiEvents.length = 0;

    // defaultPrevented must be ignored
    win.dispatch('keydown', { key: 's', code: 'KeyS', target: normalDiv, defaultPrevented: true });
    assert.equal(midiEvents.length, 0, 'defaultPrevented keydown must never trigger notes');

    // Open interactive ARIA roles and Manifold popup containers must block QWERTY interception
    const blockedTargets = [
      ['role', 'listbox'],
      ['role', 'menu'],
      ['role', 'menuitem'],
      ['role', 'option'],
      ['role', 'dialog'],
      ['class', 'mf-ss-menu'],
      ['class', 'mf-theme-switcher-drawer'],
      ['class', 'mf-preset-drawer'],
      ['class', 'mf-dropdown-overlay'],
      ['class', 'mf-cat-picker'],
    ];

    for (const [kind, value] of blockedTargets) {
      const container = doc.createElement('div');
      if (kind === 'role') container.setAttribute('role', value);
      else container.classList.add(value);
      const child = doc.createElement('span');
      container.append(child);
      doc.body.append(container);

      win.dispatch('keydown', { key: 'a', code: 'KeyA', target: child });
      win.dispatch('keydown', { key: 'z', code: 'KeyZ', target: child });
      assert.equal(
        midiEvents.length,
        0,
        `mountKeyboard must not intercept QWERTY keys inside ${kind}=${value}`,
      );
      assert.equal(
        octaveChanges.length,
        0,
        `mountKeyboard must not shift octave inside ${kind}=${value}`,
      );
      container.remove();
    }

    // Closed combobox trigger (aria-expanded="false") MUST allow QWERTY instrument play;
    // expanded combobox (aria-expanded="true") blocks QWERTY play.
    const combo = doc.createElement('button');
    combo.setAttribute('role', 'combobox');
    combo.classList.add('mf-ss-trigger');
    combo.setAttribute('aria-expanded', 'false');
    doc.body.append(combo);
    win.dispatch('keydown', { key: 'd', code: 'KeyD', target: combo });
    assert.equal(
      midiEvents.length,
      1,
      'closed combobox trigger must NOT block QWERTY instrument playing',
    );
    win.dispatch('keyup', { key: 'd', code: 'KeyD', target: combo });
    midiEvents.length = 0;

    combo.setAttribute('aria-expanded', 'true');
    win.dispatch('keydown', { key: 'd', code: 'KeyD', target: combo });
    assert.equal(
      midiEvents.length,
      0,
      'expanded combobox trigger must block QWERTY instrument playing',
    );
    combo.remove();

    kb.destroy();
  });
});

test('PC-057: mountDropdown supports closed ArrowLeft/ArrowRight, Alt+ArrowDown open, and typeahead', () => {
  withDom(({ doc }) => {
    const host = doc.createElement('div');
    doc.body.append(host);

    const selected = [];
    const dd = mountDropdown(host, {
      options: [
        { value: 'Sine', label: 'Sine' },
        { value: 'Triangle', label: 'Triangle' },
        { value: 'Saw', label: 'Saw' },
        { value: 'Square', label: 'Square' },
      ],
      value: 'Sine',
      onChange: (v) => selected.push(v),
    });

    host.focus();
    host.dispatch('keydown', { key: 'ArrowRight' });
    assert.equal(selected.at(-1), 'Triangle');
    host.dispatch('keydown', { key: 'ArrowLeft' });
    assert.equal(selected.at(-1), 'Sine');

    // Closed printable letter 's' must NOT hijack QWERTY instrument playing
    host.dispatch('keydown', { key: 's' });
    assert.equal(selected.at(-1), 'Sine');

    // Alt+ArrowDown opens overlay, open typeahead 's' highlights Saw, Escape closes and restores focus
    host.dispatch('keydown', { key: 'ArrowDown', altKey: true });
    assert.equal(host.getAttribute('aria-expanded'), 'true');
    const overlay = doc.body.querySelector('.mf-dropdown-overlay');
    assert.ok(overlay);
    overlay.dispatch('keydown', { key: 's' });
    assert.equal(
      overlay.querySelector('.is-hovered')?.textContent,
      'Saw',
      'open dropdown typeahead must highlight Saw',
    );
    overlay.dispatch('keydown', { key: 'Escape' });
    assert.equal(host.getAttribute('aria-expanded'), 'false');
    assert.equal(doc.activeElement, host);

    dd.destroy();
  });
});

test('Pointer-activated Manifold buttons/toggles/steppers blur focus while keyboard activation keeps it', () => {
  withDom(({ doc }) => {
    const btnHost = doc.createElement('button');
    const togHost = doc.createElement('button');
    const segHost = doc.createElement('div');
    const ssHost = doc.createElement('div');
    doc.body.append(btnHost, togHost, segHost, ssHost);

    let clicks = 0;
    const btn = mountButton(btnHost, { label: 'HOLD', onClick: () => clicks++ });
    const tog = mountToggle(togHost, { label: 'MUTE', value: false });
    const seg = mountSegmented(segHost, { options: ['F1', 'F2'], value: 'F1' });
    const ss = mountStepSelector(ssHost, {
      choices: ['Ladder24', 'Diode303', 'Formant'],
      value: 0,
    });

    // Pointer click (detail: 1) blurs button & toggle so later Space cannot re-fire them
    btnHost.focus();
    btnHost.dispatch('click', { detail: 1 });
    assert.equal(clicks, 1);
    assert.notEqual(doc.activeElement, btnHost, 'pointer click on mountButton must blur focus');

    // Keyboard click (detail: 0) keeps focus on button for keyboard users
    btnHost.focus();
    btnHost.dispatch('click', { detail: 0 });
    assert.equal(clicks, 2);
    assert.equal(doc.activeElement, btnHost, 'keyboard click on mountButton must keep focus');

    // Pointer click on mountToggle blurs focus; keyboard click keeps it
    togHost.focus();
    togHost.dispatch('click', { detail: 1 });
    assert.equal(tog.getValue(), true);
    assert.notEqual(doc.activeElement, togHost, 'pointer click on mountToggle must blur focus');
    togHost.focus();
    togHost.dispatch('click', { detail: 0 });
    assert.equal(tog.getValue(), false);
    assert.equal(doc.activeElement, togHost, 'keyboard click on mountToggle must keep focus');

    // Pointer click on mountSegmented blurs unrelated focused button without trapping focus
    btnHost.focus();
    segHost.dispatch('pointerdown', {
      isPrimary: true,
      pointerType: 'mouse',
      button: 0,
      pointerId: 1,
      clientX: 180,
    });
    assert.notEqual(doc.activeElement, btnHost, 'mountSegmented pointerdown must blur stale focus');
    assert.notEqual(
      doc.activeElement,
      segHost,
      'mountSegmented pointerdown must not trap focus on segmented strip',
    );

    // Pointer click on mountStepSelector next button blurs focus; keyboard click keeps it
    const nextBtn = ssHost.querySelector('.mf-ss-next');
    assert.ok(nextBtn);
    nextBtn.focus();
    nextBtn.dispatch('click', { detail: 1 });
    assert.equal(ss.getValue(), 'Diode303');
    assert.notEqual(doc.activeElement, nextBtn, 'pointer click on stepper arrow must blur focus');
    nextBtn.focus();
    nextBtn.dispatch('click', { detail: 0 });
    assert.equal(ss.getValue(), 'Formant');
    assert.equal(doc.activeElement, nextBtn, 'keyboard click on stepper arrow must keep focus');

    btn.destroy();
    tog.destroy();
    seg.destroy();
    ss.destroy();
  });
});
