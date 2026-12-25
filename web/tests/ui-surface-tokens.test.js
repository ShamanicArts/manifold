import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  THEME_PRESETS,
  applyTheme,
  createTheme,
  isLightColor,
  relativeLuminance,
  resolveScopeAccent,
  resolveSurfaceInk,
  writeCssTokens,
} from '../../packages/manifold/ui/theme.js';
import { mountDropdown } from '../../packages/manifold/ui/dropdown.js';
import { mountThemeSwitcher } from '../../packages/manifold/ui/workflow-widgets.js';

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');

function contrastRatio(hexA, hexB) {
  const l1 = relativeLuminance(hexA);
  const l2 = relativeLuminance(hexB);
  const hi = Math.max(l1, l2);
  const lo = Math.min(l1, l2);
  return (hi + 0.05) / (lo + 0.05);
}

function createFakeDom() {
  const docListeners = new Map();

  function makeCtx(ops) {
    const state = {
      fillStyle: '',
      strokeStyle: '',
      lineWidth: 1,
      font: '',
      textAlign: 'left',
      textBaseline: 'alphabetic',
    };
    return {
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
      fill() {
        ops.push({ op: 'fill', style: state.fillStyle });
      },
      stroke() {
        ops.push({ op: 'stroke', style: state.strokeStyle });
      },
      fillRect() {
        ops.push({ op: 'fillRect', style: state.fillStyle });
      },
      strokeRect() {
        ops.push({ op: 'strokeRect', style: state.strokeStyle });
      },
      fillText(text) {
        ops.push({ op: 'fillText', text: String(text), style: state.fillStyle });
      },
      measureText(text) {
        return { width: String(text).length * 6.5 };
      },
    };
  }

  function createElement(tag = 'div') {
    const attrs = new Map();
    const listeners = new Map();
    const classes = new Set();
    const props = new Map();
    const ops = [];
    const ctx = makeCtx(ops);
    const el = {
      nodeType: 1,
      tagName: tag.toUpperCase(),
      children: [],
      parentElement: null,
      dataset: {},
      textContent: '',
      hidden: false,
      disabled: false,
      tabIndex: 0,
      width: 0,
      height: 0,
      clientWidth: 180,
      clientHeight: 24,
      _ops: ops,
      _props: props,
      style: {
        setProperty(k, v) {
          props.set(k, String(v));
        },
        getPropertyValue(k) {
          return props.get(k) ?? '';
        },
        removeProperty(k) {
          props.delete(k);
        },
      },
      classList: {
        add(...names) {
          for (const n of names) if (n) classes.add(n);
        },
        remove(...names) {
          for (const n of names) classes.delete(n);
        },
        contains: (n) => classes.has(n),
      },
      get className() {
        return [...classes].join(' ');
      },
      set className(str) {
        classes.clear();
        for (const n of String(str ?? '')
          .split(/\s+/)
          .filter(Boolean)) {
          classes.add(n);
        }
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
        const m = /^\[([a-zA-Z0-9_-]+)\]$/.exec(selector);
        if (!m) return null;
        const attr = m[1];
        let cur = this;
        while (cur) {
          if (cur.hasAttribute(attr)) return cur;
          cur = cur.parentElement ?? null;
        }
        return null;
      },
      append(...nodes) {
        for (const n of nodes) {
          if (!n || typeof n !== 'object') continue;
          if (n.parentElement) {
            const i = n.parentElement.children.indexOf(n);
            if (i >= 0) n.parentElement.children.splice(i, 1);
          }
          n.parentElement = el;
          el.children.push(n);
        }
      },
      replaceChildren(...nodes) {
        for (const c of el.children) c.parentElement = null;
        el.children.length = 0;
        el.append(...nodes);
      },
      remove() {
        if (!el.parentElement) return;
        const i = el.parentElement.children.indexOf(el);
        if (i >= 0) el.parentElement.children.splice(i, 1);
        el.parentElement = null;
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
        const cls = sel.startsWith('.') ? sel.slice(1) : null;
        const walk = (node) => {
          for (const child of node.children) {
            if (cls && child.classList.contains(cls)) return child;
            const found = walk(child);
            if (found) return found;
          }
          return null;
        };
        return walk(el);
      },
      querySelectorAll(sel) {
        const cls = sel.startsWith('.') ? sel.slice(1) : null;
        const out = [];
        const walk = (node) => {
          for (const child of node.children) {
            if (cls && child.classList.contains(cls)) out.push(child);
            walk(child);
          }
        };
        walk(el);
        return out;
      },
      addEventListener(type, fn) {
        if (!listeners.has(type)) listeners.set(type, new Set());
        listeners.get(type).add(fn);
      },
      removeEventListener(type, fn) {
        listeners.get(type)?.delete(fn);
      },
      dispatch(type, ev = {}) {
        const event = { preventDefault() {}, stopPropagation() {}, target: el, ...ev };
        for (const fn of [...(listeners.get(type) ?? [])]) fn(event);
      },
      click() {
        el.dispatch('click');
      },
      focus() {},
      getBoundingClientRect() {
        return { left: 20, top: 20, bottom: 44, right: 200, width: 180, height: 24 };
      },
      getContext() {
        return ctx;
      },
    };
    return el;
  }

  const documentElement = createElement('html');
  const body = createElement('body');
  documentElement.append(body);

  const document = {
    documentElement,
    body,
    createElement,
    addEventListener(type, fn) {
      if (!docListeners.has(type)) docListeners.set(type, new Set());
      docListeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      docListeners.get(type)?.delete(fn);
    },
  };

  return { document, documentElement, body, createElement };
}

test('PC-049: resolveSurfaceInk gives light high-contrast ink and dark caps inside dark wells on mpc-cream and arrakis-sand', () => {
  const { createElement } = createFakeDom();

  for (const themeId of ['mpc-cream', 'arrakis-sand']) {
    const theme = createTheme(themeId);
    const panel = createElement('section');
    const well = createElement('div');
    well.setAttribute('data-mf-surface', 'well');
    const wellChild = createElement('div');
    const nestedFloat = createElement('div');
    nestedFloat.setAttribute('data-mf-surface', 'floating');
    const floatChild = createElement('div');

    panel.append(well);
    well.append(wellChild, nestedFloat);
    nestedFloat.append(floatChild);

    const panelInk = resolveSurfaceInk(panel, theme);
    const wellInk = resolveSurfaceInk(wellChild, theme);
    const floatInk = resolveSurfaceInk(floatChild, theme);

    assert.equal(panelInk.surface, 'panel');
    assert.equal(panelInk.text, theme.ink.text);
    assert.equal(panelInk.cap, theme.surfaces.control);
    assert.ok(isLightColor(panelInk.cap), `${themeId} panel cap should be light`);

    assert.equal(wellInk.surface, 'well');
    assert.equal(wellInk.text, theme.ink.wellText);
    assert.equal(wellInk.muted, theme.ink.wellMuted);
    assert.equal(wellInk.dim, theme.ink.wellDim);
    assert.equal(wellInk.accent, theme.ink.wellAccent);
    assert.equal(wellInk.cap, theme.surfaces.wellControl);
    assert.equal(wellInk.border, theme.surfaces.wellBorder);

    // Dark well must get light ink AND dark cap (never bright cream/sand discs)
    assert.ok(isLightColor(wellInk.text), `${themeId} well ink must be light`);
    assert.ok(!isLightColor(wellInk.cap), `${themeId} well cap must be dark, got ${wellInk.cap}`);
    assert.ok(
      !isLightColor(wellInk.capHover),
      `${themeId} well capHover must be dark, got ${wellInk.capHover}`,
    );
    assert.ok(
      contrastRatio(wellInk.text, theme.surfaces.well) >= 7,
      `${themeId} well text contrast must be high against well bg`,
    );
    assert.ok(
      contrastRatio(wellInk.text, wellInk.cap) >= 4.5,
      `${themeId} well text must stay legible on wellControl cap`,
    );

    // Nested floating surface inside a well restores panel ink
    assert.equal(floatInk.surface, 'floating');
    assert.equal(floatInk.text, theme.ink.text);
    assert.equal(floatInk.border, theme.surfaces.borderStrong);
  }
});

test('PC-049: all 28 theme presets compute derived wellControl, wellBorder, and wellDim tokens', () => {
  const presets = Object.values(THEME_PRESETS);
  assert.equal(presets.length, 28);
  for (const theme of presets) {
    assert.match(theme.surfaces.wellControl, /^#[0-9a-f]{6}$/i, `${theme.id} wellControl`);
    assert.match(theme.surfaces.wellBorder, /^#[0-9a-f]{6}$/i, `${theme.id} wellBorder`);
    assert.match(theme.ink.wellDim, /^#[0-9a-f]{6}$/i, `${theme.id} wellDim`);
    // Well cap polarity should always match well polarity
    assert.equal(
      isLightColor(theme.surfaces.wellControl),
      isLightColor(theme.surfaces.well),
      `${theme.id} wellControl luminance polarity should match surfaces.well`,
    );
  }
});

test('PC-050: resolveScopeAccent walks nested data-mf-palette ancestors, resolves aliases, and falls back to --mf-scope-accent', () => {
  const { createElement } = createFakeDom();
  const theme = createTheme('mpc-cream');

  const outer = createElement('section');
  outer.setAttribute('data-mf-palette', 'cyan');
  const outerChild = createElement('div');

  const inner = createElement('div');
  inner.setAttribute('data-mf-palette', 'amber');
  const innerChild = createElement('div');

  const aliasBox = createElement('div');
  aliasBox.setAttribute('data-mf-palette', 'teal');
  const aliasChild = createElement('div');

  const resetBox = createElement('div');
  resetBox.setAttribute('data-mf-palette', 'default');
  const resetChild = createElement('div');

  outer.append(outerChild, inner, aliasBox, resetBox);
  inner.append(innerChild);
  aliasBox.append(aliasChild);
  resetBox.append(resetChild);

  const cyanScope = resolveScopeAccent(outerChild, theme);
  assert.equal(cyanScope.palette, 'cyan');
  assert.equal(cyanScope.colour, theme.palette.cyan.colour);
  assert.equal(cyanScope.color, theme.palette.cyan.colour);
  assert.match(cyanScope.fill, /^rgba\(/);
  assert.equal(cyanScope.soft, cyanScope.fill);
  assert.match(cyanScope.ink, /^#[0-9a-f]{6}$/i);

  const amberScope = resolveScopeAccent(innerChild, theme);
  assert.equal(amberScope.palette, 'amber');
  assert.equal(amberScope.colour, theme.palette.amber.colour);
  assert.notEqual(amberScope.colour, cyanScope.colour);

  const tealScope = resolveScopeAccent(aliasChild, theme);
  assert.equal(tealScope.palette, 'cyan');
  assert.equal(tealScope.colour, theme.palette.cyan.colour);

  const resetScope = resolveScopeAccent(resetChild, theme);
  assert.equal(resetScope.palette, null);
  assert.equal(resetScope.colour, theme.accent);
  assert.equal(resetScope.ink, theme.ink.accentInk);

  // CSS custom property fallback (--mf-scope-accent) when no data-mf-palette is set
  const cssHost = createElement('div');
  cssHost.style.setProperty('--mf-scope-accent', '#ff6600');
  const cssChild = createElement('div');
  cssHost.append(cssChild);
  const cssScope = resolveScopeAccent(cssChild, theme);
  assert.equal(cssScope.palette, null);
  assert.equal(cssScope.colour, '#ff6600');
  assert.equal(cssScope.color, '#ff6600');
  assert.match(cssScope.soft, /^rgba\(255,102,0,/);

  // Unscoped element falls back to theme accent
  const plain = createElement('div');
  const plainScope = resolveScopeAccent(plain, theme);
  assert.equal(plainScope.palette, null);
  assert.equal(plainScope.colour, theme.accent);
  assert.equal(plainScope.ink, theme.ink.accentInk);
});

test('PC-052: writeCssTokens emits all material, depth, palette-scope, analyzer, and typographic scale tokens across dark and light themes', () => {
  const { createElement } = createFakeDom();
  const requiredTokens = [
    '--mf-well-control',
    '--mf-well-border',
    '--mf-well-dim',
    '--mf-ink',
    '--mf-ink-muted',
    '--mf-ink-dim',
    '--mf-scope-accent',
    '--mf-scope-accent-soft',
    '--mf-scope-accent-ink',
    '--mf-palette-cyan-soft',
    '--mf-palette-cyan-ink',
    '--mf-palette-amber-soft',
    '--mf-palette-amber-ink',
    '--mf-surface-raised',
    '--mf-raise-hi',
    '--mf-raise-lo',
    '--mf-inset-shadow',
    '--mf-float-shadow',
    '--mf-border-width',
    '--mf-safe-gutter',
    '--mf-type-caption',
    '--mf-type-label',
    '--mf-type-value',
    '--mf-type-readout',
    '--mf-type-section',
    '--mf-type-display',
    '--mf-font-label',
    '--mf-font-value',
    '--mf-font-readout',
    '--mf-type-label-case',
    '--mf-type-label-tracking',
    '--mf-analyzer-ref-fill',
    '--mf-analyzer-ref-stroke',
  ];

  for (const id of ['manifold-slate', 'phosphor', 'daylight-lab', 'mpc-cream', 'arrakis-sand']) {
    const el = createElement('div');
    const theme = createTheme(id);
    writeCssTokens(el, theme);

    for (const token of requiredTokens) {
      const val = el.style.getPropertyValue(token);
      assert.ok(val && val.length > 0, `${id} must emit non-empty ${token}`);
    }
    assert.equal(el.style.getPropertyValue('--mf-type-caption'), '9.5px');
    assert.equal(el.style.getPropertyValue('--mf-type-label'), '10.5px');
    assert.equal(el.style.getPropertyValue('--mf-type-value'), '11.5px');
    assert.equal(el.style.getPropertyValue('--mf-type-readout'), '18px');
    assert.equal(el.style.getPropertyValue('--mf-type-section'), '11.5px');
    assert.equal(el.style.getPropertyValue('--mf-type-display'), '20px');
    assert.equal(el.style.getPropertyValue('--mf-border-width'), '1px');
    assert.match(el.style.getPropertyValue('--mf-safe-gutter'), /^\d+px$/);
    assert.match(el.style.getPropertyValue('--mf-raise-hi'), /^#[0-9a-f]{6}$/i);
    assert.match(el.style.getPropertyValue('--mf-raise-lo'), /^#[0-9a-f]{6}$/i);
    assert.match(el.style.getPropertyValue('--mf-inset-shadow'), /^inset /);
    assert.match(el.style.getPropertyValue('--mf-float-shadow'), /^0 10px 28px /);
  }
});

test('PC-049 + PC-050: mountDropdown inside dark well + palette scope uses dark well cap, light well ink, and scoped accent', () => {
  const prevDoc = globalThis.document;
  const { document, documentElement, body, createElement } = createFakeDom();
  globalThis.document = document;

  try {
    applyTheme(documentElement, 'mpc-cream');
    const theme = THEME_PRESETS['mpc-cream'];

    const section = createElement('section');
    section.setAttribute('data-mf-surface', 'well');
    section.setAttribute('data-mf-palette', 'cyan');
    const hostEl = createElement('div');
    section.append(hostEl);
    body.append(section);

    const dd = mountDropdown(hostEl, {
      label: 'Mode',
      options: ['LP24', 'BP12', 'HP24'],
      selected: 0,
    });

    const canvas = hostEl.children[0];
    // Verify initial paint on dark well uses dark wellControl cap and light wellText
    const initialFills = canvas._ops.filter((o) => o.op === 'fill').map((o) => o.style);
    const initialTexts = canvas._ops.filter((o) => o.op === 'fillText');
    assert.ok(
      initialFills.includes(theme.surfaces.wellControl),
      `expected wellControl fill ${theme.surfaces.wellControl}, got ${JSON.stringify(initialFills)}`,
    );
    assert.ok(
      initialTexts.some((t) => t.text === 'LP24' && t.style === theme.ink.wellText),
      `expected light wellText on LP24, got ${JSON.stringify(initialTexts)}`,
    );

    // Hovering inside a well must stay dark (well capHover), NOT flash bright cream controlHover
    canvas._ops.length = 0;
    hostEl.dispatch('pointerenter');
    const hoverFills = canvas._ops.filter((o) => o.op === 'fill').map((o) => o.style);
    assert.ok(
      hoverFills.every((c) => !isLightColor(c)),
      `hovered dropdown in dark well must keep dark cap, got ${JSON.stringify(hoverFills)}`,
    );

    // Opening overlay must highlight active row with scoped cyan palette colour (not mpc-cream red accent)
    hostEl.click();
    const overlay = body.children.find((c) => c.className.includes('mf-dropdown-overlay'));
    assert.ok(overlay, 'dropdown overlay should mount');
    const overlayCanvas = overlay.children[0];
    const overlayFills = overlayCanvas._ops.filter((o) => o.op === 'fill').map((o) => o.style);
    assert.ok(
      overlayFills.includes(theme.palette.cyan.colour),
      `active overlay row should use scoped cyan ${theme.palette.cyan.colour}, got ${JSON.stringify(overlayFills)}`,
    );

    dd.destroy();
  } finally {
    applyTheme(documentElement, 'manifold-slate');
    globalThis.document = prevDoc;
  }
});

test('PC-049: mountThemeSwitcher syncs label and active state on external applyTheme() and unsubscribes on destroy()', () => {
  const prevDoc = globalThis.document;
  const { document, documentElement, body, createElement } = createFakeDom();
  globalThis.document = document;

  try {
    applyTheme(documentElement, 'manifold-slate');
    const slot = createElement('div');
    body.append(slot);

    const switcher = mountThemeSwitcher(slot, { target: documentElement, label: 'Theme' });
    assert.equal(switcher.getThemeId(), 'manifold-slate');
    assert.equal(switcher.getThemeLabel(), THEME_PRESETS['manifold-slate'].name);
    assert.equal(
      slot.querySelector('.mf-theme-switcher-label')?.textContent,
      THEME_PRESETS['manifold-slate'].name,
    );

    // Open drawer, then applyTheme() externally: both trigger label and active drawer option sync immediately
    switcher.open();
    applyTheme(documentElement, 'mpc-cream');
    assert.equal(switcher.getThemeId(), 'mpc-cream');
    assert.equal(switcher.getThemeLabel(), THEME_PRESETS['mpc-cream'].name);
    assert.equal(slot.dataset.themeId, 'mpc-cream');
    assert.equal(
      slot.querySelector('.mf-theme-switcher-label')?.textContent,
      THEME_PRESETS['mpc-cream'].name,
    );

    const drawer = body.children.find((c) => c.className.includes('mf-theme-switcher-drawer'));
    assert.ok(drawer, 'theme switcher drawer should remain open and re-synced');
    const activeOpt = drawer
      .querySelectorAll('.mf-theme-switcher-option')
      .find((opt) => opt.getAttribute('aria-selected') === 'true');
    assert.equal(activeOpt?.dataset.themeId, 'mpc-cream');

    // Destroy must unsubscribe from onThemeChange and tear down drawer
    switcher.destroy();
    assert.equal(
      body.children.some((c) => c.className.includes('mf-theme-switcher-drawer')),
      false,
      'destroy must remove portal drawer',
    );
    assert.equal(slot.children.length, 0);

    // External applyTheme after destroy must NOT re-render or mutate destroyed switcher
    applyTheme(documentElement, 'arrakis-sand');
    assert.equal(slot.children.length, 0);
    assert.equal(switcher.getThemeId(), 'mpc-cream');
  } finally {
    applyTheme(documentElement, 'manifold-slate');
    globalThis.document = prevDoc;
  }
});

test('PC-049/050/052: manifold-ui.css defines surface ink scopes, palette scopes, and .mf-surface tier/material rules', async () => {
  const css = await readFile(resolve(REPO_ROOT, 'packages/manifold/ui/manifold-ui.css'), 'utf8');
  for (const selector of [
    "[data-mf-surface='well']",
    "[data-mf-surface='raised']",
    "[data-mf-surface='inset']",
    "[data-mf-surface='floating']",
    "[data-mf-palette='cyan']",
    "[data-mf-palette='amber']",
    "[data-mf-palette='teal']",
    "[data-mf-palette='orange']",
    "[data-mf-palette='indigo']",
    ".mf-surface[data-tier='canvas']",
    ".mf-surface[data-tier='panel']",
    ".mf-surface[data-tier='raised']",
    ".mf-surface[data-tier='inset']",
    ".mf-surface[data-tier='well']",
    ".mf-surface[data-tier='floating']",
    ".mf-surface[data-material='flat']",
    ".mf-surface[data-material='bevel']",
    ".mf-surface[data-material='soft']",
    ".mf-surface[data-material='glass']",
    ".mf-surface[data-material='none']",
  ]) {
    assert.ok(css.includes(selector), `manifold-ui.css must include ${selector}`);
  }
});
