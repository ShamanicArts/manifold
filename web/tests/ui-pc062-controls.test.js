import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  mountReadoutField,
  mountStepSelector,
  mountValueCell,
} from '../../packages/manifold/ui/value-controls.js';

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');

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
    let titleVal = '';
    let rect = { left: 100, top: 80, right: 240, bottom: 108, width: 140, height: 28 };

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
      get title() {
        return titleVal;
      },
      set title(v) {
        titleVal = String(v ?? '');
        attrs.set('title', titleVal);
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
        if (k === 'title') titleVal = String(v);
        attrs.set(k, String(v));
      },
      getAttribute(k) {
        return attrs.get(k) ?? null;
      },
      removeAttribute(k) {
        if (k === 'title') titleVal = '';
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
      focus() {},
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
  };

  head.ownerDocument = doc;
  body.ownerDocument = doc;
  documentElement.ownerDocument = doc;

  const findByClass = (root, cls) => walkFind(root, (n) => n.classList?.contains(cls));
  const findAllByClass = (root, cls) => walkAll(root, (n) => n.classList?.contains(cls));

  return { doc, win, findByClass, findAllByClass };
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

function extractCssBlock(css, selector) {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const match = css.match(new RegExp(`(?:^|\\n)${escaped}\\s*\\{([^}]*)\\}`));
  return match ? match[1] : null;
}

describe('PC-062b/c: value-controls injected CSS invariants', () => {
  it('enforces typography floor without all-small-caps, contrast-solved disabled tokens without opacity dimming, and narrow StepSelector container query', () => {
    withDom({}, ({ doc }) => {
      const host = doc.createElement('div');
      doc.body.append(host);
      const handle = mountValueCell(host, { label: 'Gain', min: -24, max: 12, value: 0 });

      try {
        const styleEl = doc.getElementById('mf-value-controls-style');
        assert.ok(styleEl, '#mf-value-controls-style must be injected');
        const css = styleEl.textContent;

        // PC-062c typography floor: no all-small-caps, uppercase 10px floor on labels
        assert.doesNotMatch(
          css,
          /font-variant\s*:\s*all-small-caps/i,
          'must not use font-variant: all-small-caps',
        );

        for (const selector of [
          '.mf-rf-label',
          '.mf-rf-group-label',
          '.mf-vc-label',
          '.mf-ss-label',
        ]) {
          const block = extractCssBlock(css, selector);
          assert.ok(block, `${selector} rule must exist`);
          assert.match(
            block,
            /font-size\s*:\s*var\(--mf-type-label,\s*10px\)/,
            `${selector} must default to var(--mf-type-label, 10px)`,
          );
          assert.match(
            block,
            /text-transform\s*:\s*uppercase/,
            `${selector} must keep text-transform: uppercase`,
          );
        }

        // PC-062b contrast-solved disabled tokens (no text-dimming opacity)
        for (const selector of [
          '.mf-value-cell.is-disabled',
          '.mf-step-selector.is-disabled',
          '.mf-readout-field.is-disabled',
          '.mf-ss-btn:disabled',
          '.mf-ss-option.is-disabled',
        ]) {
          const block = extractCssBlock(css, selector);
          assert.ok(block, `${selector} rule must exist`);
          assert.doesNotMatch(block, /\bopacity\s*:/, `${selector} must not dim text with opacity`);
          assert.match(
            block,
            /var\(--mf-ink-disabled/,
            `${selector} must use var(--mf-ink-disabled`,
          );
        }

        assert.match(
          css,
          /\[data-mf-surface='well'\][\s\S]*?var\(--mf-well-ink-disabled,\s*var\(--mf-well-text-muted\)\)/,
          'well surface disabled scope must use --mf-well-ink-disabled with well-text-muted fallback',
        );
        assert.match(
          css,
          /var\(--mf-surface-disabled,\s*var\(--mf-surface\)\)/,
          'disabled control backgrounds must use --mf-surface-disabled with --mf-surface fallback',
        );

        // PC-062c StepSelector narrow-container hardening
        const ssBlock = extractCssBlock(css, '.mf-step-selector');
        assert.ok(ssBlock, '.mf-step-selector rule must exist');
        assert.match(
          ssBlock,
          /container-type\s*:\s*inline-size/,
          '.mf-step-selector must set container-type: inline-size',
        );

        const btnBlock = extractCssBlock(css, '.mf-ss-btn');
        assert.ok(btnBlock, '.mf-ss-btn rule must exist');
        assert.match(
          btnBlock,
          /flex\s*:\s*0\s+0\s+/,
          '.mf-ss-btn must use non-shrinking flex: 0 0 ...',
        );
        assert.match(btnBlock, /flex-shrink\s*:\s*0/, '.mf-ss-btn must set flex-shrink: 0');

        assert.match(
          css,
          /@container\s*\(\s*max-width\s*:\s*82px\s*\)\s*\{\s*\.mf-ss-btn\s*\{\s*display\s*:\s*none\s*;\s*\}\s*\}/,
          '@container (max-width: 82px) must hide .mf-ss-btn',
        );
      } finally {
        handle.destroy();
      }
    });
  });

  it('only references defined --mf-* tokens or the PC-062b sibling token contract', async () => {
    const [vcSrc, cssSrc, themeSrc] = await Promise.all([
      readFile(resolve(REPO_ROOT, 'packages/manifold/ui/value-controls.js'), 'utf8'),
      readFile(resolve(REPO_ROOT, 'packages/manifold/ui/manifold-ui.css'), 'utf8'),
      readFile(resolve(REPO_ROOT, 'packages/manifold/ui/theme.js'), 'utf8'),
    ]);

    const defined = new Set([
      ...[...cssSrc.matchAll(/(--mf-[a-z0-9-]+)\s*:/g)].map((m) => m[1]),
      ...[...themeSrc.matchAll(/setProperty\(['"](--mf-[a-z0-9-]+)['"]/g)].map((m) => m[1]),
      // Tokens added in PC-062b by sibling worktree Mullion
      '--mf-ink-disabled',
      '--mf-well-ink-disabled',
      '--mf-surface-disabled',
      '--mf-scope-accent-text',
    ]);

    const unknown = [];
    for (const m of vcSrc.matchAll(/var\((--mf-[a-z0-9-]+)/g)) {
      if (!defined.has(m[1])) unknown.push(m[1]);
    }
    assert.deepEqual(
      unknown,
      [],
      `unexpected --mf-* tokens in value-controls.js: ${unknown.join(', ')}`,
    );
  });
});

describe('PC-062c: mountStepSelector trigger.title tooltip tracking', () => {
  it('sets trigger.title on mount and updates it across setValue, setChoices, arrow stepping, and menu selection', () => {
    withDom({}, ({ doc, findByClass, findAllByClass }) => {
      const el = doc.createElement('div');
      doc.body.append(el);

      const sel = mountStepSelector(el, {
        label: 'Filter Mode',
        choices: [
          { value: 'lp24', label: '24 dB/oct Ladder Lowpass' },
          { value: 'bp12', label: '12 dB/oct State-Variable Bandpass' },
          { value: 'hp24', label: '24 dB/oct Zero-Delay Highpass' },
        ],
        value: 'lp24',
      });

      const trigger = findByClass(el, 'mf-ss-trigger');
      const prevBtn = findByClass(el, 'mf-ss-prev');
      const nextBtn = findByClass(el, 'mf-ss-next');
      assert.ok(trigger && prevBtn && nextBtn);

      // 1. Initial mount
      assert.equal(trigger.title, '24 dB/oct Ladder Lowpass');
      assert.equal(trigger.getAttribute('title'), '24 dB/oct Ladder Lowpass');

      // 2. Arrow button stepping forward & backward
      nextBtn.dispatch('click');
      assert.equal(trigger.title, '12 dB/oct State-Variable Bandpass');
      prevBtn.dispatch('click');
      assert.equal(trigger.title, '24 dB/oct Ladder Lowpass');

      // 3. Programmatic setValue
      sel.setValue('hp24');
      assert.equal(trigger.title, '24 dB/oct Zero-Delay Highpass');

      // 4. Floating menu click selection
      trigger.dispatch('click');
      const menu = findByClass(doc.body, 'mf-ss-menu');
      assert.ok(menu && !menu.hidden);
      const optionEls = findAllByClass(menu, 'mf-ss-option');
      optionEls[1].dispatch('click');
      assert.equal(sel.getValue(), 'bp12');
      assert.equal(trigger.title, '12 dB/oct State-Variable Bandpass');

      // 5. Menu keyboard selection (Enter)
      trigger.dispatch('keydown', { key: 'Enter' });
      menu.dispatch('keydown', { key: 'ArrowDown' });
      menu.dispatch('keydown', { key: 'Enter' });
      assert.equal(sel.getValue(), 'hp24');
      assert.equal(trigger.title, '24 dB/oct Zero-Delay Highpass');

      // 6. setChoices updates trigger.title for replaced choices and clears on empty list
      sel.setChoices(
        [
          { value: 'hall', label: 'Cathedral Hall (Long Tail)' },
          { value: 'plate', label: 'EMT 140 Vintage Plate' },
        ],
        'plate',
      );
      assert.equal(trigger.title, 'EMT 140 Vintage Plate');

      sel.setChoices([]);
      assert.equal(trigger.title, '');
      assert.equal(trigger.hasAttribute('title'), false);

      sel.destroy();
    });
  });
});

describe('PC-062b: disabled behavior across value controls', () => {
  it('toggles is-disabled and blocks edits cleanly on ValueCell, StepSelector, and ReadoutField', () => {
    withDom({}, ({ doc, findByClass }) => {
      const well = doc.createElement('div');
      well.setAttribute('data-mf-surface', 'well');
      const vcEl = doc.createElement('div');
      const ssEl = doc.createElement('div');
      const rfEl = doc.createElement('div');
      well.append(vcEl, ssEl, rfEl);
      doc.body.append(well);

      const vc = mountValueCell(vcEl, {
        label: 'Mix',
        min: 0,
        max: 100,
        value: 50,
        disabled: true,
      });
      const ss = mountStepSelector(ssEl, {
        label: 'Routing',
        choices: ['Serial', 'Parallel'],
        value: 'Serial',
        disabled: true,
      });
      const rf = mountReadoutField(rfEl, {
        groupLabel: 'TUNE',
        label: 'SEMI',
        min: -12,
        max: 12,
        step: 1,
        value: 0,
        disabled: true,
      });

      const vcBox = findByClass(vcEl, 'mf-vc-box');
      const ssNext = findByClass(ssEl, 'mf-ss-next');
      const rfSeg = findByClass(rfEl, 'mf-rf-primary');

      assert.ok(vcEl.classList.contains('is-disabled'));
      assert.ok(ssEl.classList.contains('is-disabled'));
      assert.ok(rfEl.classList.contains('is-disabled'));
      assert.equal(ssNext.disabled, true);

      // Interactions are blocked while disabled
      vcBox.dispatch('keydown', { key: 'ArrowUp' });
      ssNext.dispatch('click');
      rfSeg.dispatch('keydown', { key: 'ArrowUp' });
      assert.equal(vc.getValue(), 50);
      assert.equal(ss.getValue(), 'Serial');
      assert.equal(rf.getValue(), 0);

      // Re-enabling restores full interactivity
      vc.setDisabled(false);
      ss.setDisabled(false);
      rf.setDisabled(false);
      assert.equal(vcEl.classList.contains('is-disabled'), false);
      assert.equal(ssEl.classList.contains('is-disabled'), false);
      assert.equal(rfEl.classList.contains('is-disabled'), false);

      vcBox.dispatch('keydown', { key: 'ArrowUp' });
      ssNext.dispatch('click');
      rfSeg.dispatch('keydown', { key: 'ArrowUp' });
      assert.ok(vc.getValue() > 50);
      assert.equal(ss.getValue(), 'Parallel');
      assert.equal(rf.getValue(), 1);

      vc.destroy();
      ss.destroy();
      rf.destroy();
    });
  });
});
