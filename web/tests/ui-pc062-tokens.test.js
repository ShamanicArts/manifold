import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  THEME_PRESETS,
  createTheme,
  drawCanvasTag,
  isLightColor,
  relativeLuminance,
  resolvePalettePair,
  resolveScopeAccent,
  resolveSurfaceInk,
  writeCssTokens,
} from '../../packages/manifold/ui/theme.js';
import { drawCanvasTag as drawCanvasTagFromIndex } from '../../packages/manifold/ui/index.js';

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const PALETTE_KEYS = ['blue', 'cyan', 'violet', 'pink', 'amber', 'green', 'red'];

function contrastRatio(hexA, hexB) {
  const l1 = relativeLuminance(hexA);
  const l2 = relativeLuminance(hexB);
  const hi = Math.max(l1, l2);
  const lo = Math.min(l1, l2);
  return (hi + 0.05) / (lo + 0.05);
}

function createFakeElement(tag = 'div') {
  const attrs = new Map();
  const props = new Map();
  const el = {
    nodeType: 1,
    tagName: tag.toUpperCase(),
    children: [],
    parentElement: null,
    dataset: {},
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
    setAttribute(k, v) {
      attrs.set(k, String(v));
    },
    getAttribute(k) {
      return attrs.get(k) ?? null;
    },
    hasAttribute(k) {
      return attrs.has(k);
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
        n.parentElement = el;
        el.children.push(n);
      }
    },
  };
  return el;
}

function createMockCtx({ withRoundRect = true, withQuadratic = true } = {}) {
  const ops = [];
  const state = {
    fillStyle: '',
    strokeStyle: '',
    lineWidth: 1,
    font: '',
    textAlign: 'left',
    textBaseline: 'alphabetic',
    globalAlpha: 1,
  };
  const stack = [];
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
      stack.push({ ...state });
    },
    restore() {
      const prev = stack.pop();
      if (prev) Object.assign(state, prev);
    },
    beginPath() {
      ops.push({ op: 'beginPath' });
    },
    closePath() {
      ops.push({ op: 'closePath' });
    },
    moveTo(x, y) {
      ops.push({ op: 'moveTo', x, y });
    },
    lineTo(x, y) {
      ops.push({ op: 'lineTo', x, y });
    },
    fill() {
      ops.push({ op: 'fill', style: state.fillStyle, alpha: state.globalAlpha });
    },
    stroke() {
      ops.push({
        op: 'stroke',
        style: state.strokeStyle,
        lineWidth: state.lineWidth,
        alpha: state.globalAlpha,
      });
    },
    fillRect(x, y, w, h) {
      ops.push({ op: 'fillRect', x, y, w, h, style: state.fillStyle, alpha: state.globalAlpha });
    },
    strokeRect(x, y, w, h) {
      ops.push({
        op: 'strokeRect',
        x,
        y,
        w,
        h,
        style: state.strokeStyle,
        alpha: state.globalAlpha,
      });
    },
    fillText(text, x, y) {
      ops.push({
        op: 'fillText',
        text: String(text),
        x,
        y,
        style: state.fillStyle,
        font: state.font,
        align: state.textAlign,
        baseline: state.textBaseline,
        alpha: state.globalAlpha,
      });
    },
    measureText(text) {
      return { width: String(text).length * 6 };
    },
  };
  if (withRoundRect) {
    ctx.roundRect = (x, y, w, h, r) => {
      ops.push({ op: 'roundRect', x, y, w, h, r });
    };
  }
  if (withQuadratic) {
    ctx.quadraticCurveTo = (cpx, cpy, x, y) => {
      ops.push({ op: 'quadraticCurveTo', cpx, cpy, x, y });
    };
  }
  return ctx;
}

test('PC-062b: all 28 themes emit contrast-solved --mf-ink-disabled (>= 3.1:1) and --mf-well-ink-disabled (>= 3.1:1)', () => {
  const presets = Object.values(THEME_PRESETS);
  assert.equal(presets.length, 28);

  for (const theme of presets) {
    const el = createFakeElement('div');
    writeCssTokens(el, theme);

    const inkDisabled = el.style.getPropertyValue('--mf-ink-disabled');
    const wellInkDisabled = el.style.getPropertyValue('--mf-well-ink-disabled');
    const surfaceDisabled = el.style.getPropertyValue('--mf-surface-disabled');
    const panelDisabled = el.style.getPropertyValue('--mf-panel-disabled');

    assert.equal(
      inkDisabled,
      theme.ink.disabled,
      `${theme.id} --mf-ink-disabled matches theme.ink.disabled`,
    );
    assert.equal(
      panelDisabled,
      theme.ink.disabled,
      `${theme.id} --mf-panel-disabled matches theme.ink.disabled`,
    );
    assert.equal(
      wellInkDisabled,
      theme.ink.wellDisabled,
      `${theme.id} --mf-well-ink-disabled matches theme.ink.wellDisabled`,
    );
    assert.equal(
      surfaceDisabled,
      theme.surfaces.disabled,
      `${theme.id} --mf-surface-disabled matches theme.surfaces.disabled`,
    );

    assert.match(inkDisabled, /^#[0-9a-f]{6}$/i, `${theme.id} ink.disabled must be hex`);
    assert.match(wellInkDisabled, /^#[0-9a-f]{6}$/i, `${theme.id} ink.wellDisabled must be hex`);
    assert.match(surfaceDisabled, /^#[0-9a-f]{6}$/i, `${theme.id} surfaces.disabled must be hex`);

    const panelCr = contrastRatio(inkDisabled, theme.surfaces.panel);
    const wellCr = contrastRatio(wellInkDisabled, theme.surfaces.well);
    assert.ok(
      panelCr >= 3.1,
      `${theme.id}: --mf-ink-disabled (${inkDisabled}) vs panel (${theme.surfaces.panel}) ratio ${panelCr.toFixed(2)} < 3.1`,
    );
    assert.ok(
      wellCr >= 3.1,
      `${theme.id}: --mf-well-ink-disabled (${wellInkDisabled}) vs well (${theme.surfaces.well}) ratio ${wellCr.toFixed(2)} < 3.1`,
    );

    // resolveSurfaceInk exposes disabled for panel, well, and nested floating surfaces
    const panel = createFakeElement('section');
    const well = createFakeElement('div');
    well.setAttribute('data-mf-surface', 'well');
    const wellChild = createFakeElement('div');
    const floating = createFakeElement('div');
    floating.setAttribute('data-mf-surface', 'floating');
    const floatingChild = createFakeElement('div');
    panel.append(well);
    well.append(wellChild, floating);
    floating.append(floatingChild);

    assert.equal(resolveSurfaceInk(panel, theme).disabled, theme.ink.disabled);
    assert.equal(resolveSurfaceInk(wellChild, theme).disabled, theme.ink.wellDisabled);
    assert.equal(resolveSurfaceInk(floatingChild, theme).disabled, theme.ink.disabled);
  }
});

test('PC-062b: all light themes and dark themes solve all 7 --mf-palette-<key>-text tokens to WCAG >= 4.5:1 against panel and panelAlt', () => {
  const presets = Object.values(THEME_PRESETS);
  const lightThemes = presets.filter((t) => t.mode === 'light');
  assert.ok(
    lightThemes.length >= 6,
    'expected built-in light themes including daylight-lab, mpc-cream, arrakis-sand',
  );

  for (const theme of presets) {
    const el = createFakeElement('div');
    writeCssTokens(el, theme);

    assert.ok(
      el.style.getPropertyValue('--mf-scope-accent-text').length > 0,
      `${theme.id} must emit --mf-scope-accent-text`,
    );

    for (const key of PALETTE_KEYS) {
      const palText = el.style.getPropertyValue(`--mf-palette-${key}-text`);
      const palWellText = el.style.getPropertyValue(`--mf-palette-${key}-well-text`);
      const palInk = el.style.getPropertyValue(`--mf-palette-${key}-ink`);

      assert.match(palText, /^#[0-9a-f]{6}$/i, `${theme.id} --mf-palette-${key}-text`);
      assert.match(palWellText, /^#[0-9a-f]{6}$/i, `${theme.id} --mf-palette-${key}-well-text`);
      assert.match(palInk, /^#[0-9a-f]{6}$/i, `${theme.id} --mf-palette-${key}-ink`);

      const crPanel = contrastRatio(palText, theme.surfaces.panel);
      const crPanelAlt = contrastRatio(palText, theme.surfaces.panelAlt);
      const crWell = contrastRatio(palWellText, theme.surfaces.well);

      assert.ok(
        crPanel >= 4.5,
        `${theme.id} [${theme.mode}] --mf-palette-${key}-text (${palText}) vs panel (${theme.surfaces.panel}) ratio ${crPanel.toFixed(2)} < 4.5`,
      );
      assert.ok(
        crPanelAlt >= 4.5,
        `${theme.id} [${theme.mode}] --mf-palette-${key}-text (${palText}) vs panelAlt (${theme.surfaces.panelAlt}) ratio ${crPanelAlt.toFixed(2)} < 4.5`,
      );
      assert.ok(
        crWell >= 4.5,
        `${theme.id} [${theme.mode}] --mf-palette-${key}-well-text (${palWellText}) vs well (${theme.surfaces.well}) ratio ${crWell.toFixed(2)} < 4.5`,
      );
    }
  }
});

test('PC-062b: resolvePalettePair and resolveScopeAccent return surface-aware .text for dark wells vs light panels', () => {
  for (const themeId of ['mpc-cream', 'arrakis-sand']) {
    const theme = createTheme(themeId);
    assert.equal(theme.mode, 'light');
    assert.equal(isLightColor(theme.surfaces.well), false, `${themeId} has a dark well`);

    for (const key of PALETTE_KEYS) {
      const panelPair = resolvePalettePair(theme, key, 'panel');
      const wellPair = resolvePalettePair(theme, key, 'well');

      assert.match(panelPair.ink, /^#[0-9a-f]{6}$/i);
      assert.match(panelPair.text, /^#[0-9a-f]{6}$/i);
      assert.match(wellPair.text, /^#[0-9a-f]{6}$/i);

      // Light panel gets high-contrast dark foreground hue; dark well gets bright legible hue
      assert.ok(
        contrastRatio(panelPair.text, theme.surfaces.panel) >= 4.5 &&
          contrastRatio(panelPair.text, theme.surfaces.panelAlt) >= 4.5,
        `${themeId}.${key} panelPair.text must reach >= 4.5:1 on both panel and panelAlt`,
      );
      assert.ok(
        contrastRatio(wellPair.text, theme.surfaces.well) >= 4.5,
        `${themeId}.${key} wellPair.text must reach >= 4.5:1 on dark well`,
      );
      assert.ok(
        relativeLuminance(wellPair.text) > relativeLuminance(panelPair.text),
        `${themeId}.${key} wellPair.text (${wellPair.text}) should be brighter than panelPair.text (${panelPair.text})`,
      );
    }

    // DOM nesting: palette > child (panel), palette > well > child (well), well > palette > child (well),
    // and palette > well > floating > child (restores panel)
    const paletteBox = createFakeElement('section');
    paletteBox.setAttribute('data-mf-palette', 'cyan');
    const panelChild = createFakeElement('div');
    const wellBox = createFakeElement('div');
    wellBox.setAttribute('data-mf-surface', 'well');
    const wellChild = createFakeElement('div');
    const nestedFloat = createFakeElement('div');
    nestedFloat.setAttribute('data-mf-surface', 'floating');
    const floatChild = createFakeElement('div');

    paletteBox.append(panelChild, wellBox);
    wellBox.append(wellChild, nestedFloat);
    nestedFloat.append(floatChild);

    const panelScope = resolveScopeAccent(panelChild, theme);
    const wellScope = resolveScopeAccent(wellChild, theme);
    const floatScope = resolveScopeAccent(floatChild, theme);

    assert.equal(panelScope.palette, 'cyan');
    assert.equal(panelScope.text, resolvePalettePair(theme, 'cyan', 'panel').text);
    assert.equal(wellScope.palette, 'cyan');
    assert.equal(wellScope.text, resolvePalettePair(theme, 'cyan', 'well').text);
    assert.equal(floatScope.text, panelScope.text);
    assert.ok(
      relativeLuminance(wellScope.text) > relativeLuminance(panelScope.text),
      `${themeId} dark-well scoped accent text must be brighter than light-panel scoped accent text`,
    );

    // Inverted nesting: well > palette > child
    const outerWell = createFakeElement('div');
    outerWell.setAttribute('data-mf-surface', 'well');
    const innerPal = createFakeElement('div');
    innerPal.setAttribute('data-mf-palette', 'amber');
    const innerChild = createFakeElement('div');
    outerWell.append(innerPal);
    innerPal.append(innerChild);
    const innerWellScope = resolveScopeAccent(innerChild, theme);
    assert.equal(innerWellScope.palette, 'amber');
    assert.equal(innerWellScope.text, resolvePalettePair(theme, 'amber', 'well').text);
  }

  // Light well on daylight-lab keeps dark high-contrast text inside the well too
  const daylight = createTheme('daylight-lab');
  const dlWellAmber = resolvePalettePair(daylight, 'amber', 'well');
  assert.ok(
    contrastRatio(dlWellAmber.text, daylight.surfaces.well) >= 4.5,
    'daylight-lab light well amber text must remain >= 4.5:1',
  );
});

test('PC-062d: drawCanvasTag measures, aligns, paints pill + border + text, returns bounds, and falls back without roundRect', () => {
  assert.equal(drawCanvasTag, drawCanvasTagFromIndex, 'index.js must re-export drawCanvasTag');
  const theme = createTheme('mpc-cream');

  // Default left/top alignment with theme defaults
  const ctx = createMockCtx({ withRoundRect: true });
  const rectLeft = drawCanvasTag(ctx, '-6.0 dB', 10, 20, { theme });
  // '-6.0 dB' = 7 chars * 6px = 42px + 2*5px padding = 52px wide; 10px font -> ceil(11.5)+4 = 16px tall
  assert.deepEqual(rectLeft, { x: 10, y: 20, width: 52, height: 16 });

  const fillOp = ctx.ops.find((o) => o.op === 'fill');
  const strokeOp = ctx.ops.find((o) => o.op === 'stroke');
  const textOp = ctx.ops.find((o) => o.op === 'fillText');
  assert.equal(fillOp?.style, theme.surfaces.well);
  assert.ok(Math.abs((fillOp?.alpha ?? 0) - 0.92) < 1e-6);
  assert.equal(strokeOp?.style, theme.surfaces.wellBorder);
  assert.equal(textOp?.text, '-6.0 dB');
  assert.equal(textOp?.style, theme.ink.wellText);
  assert.equal(textOp?.alpha, 1);

  // Center/middle and right/bottom alignment
  const ctxAlign = createMockCtx({ withRoundRect: true });
  const rectCenter = drawCanvasTag(ctxAlign, '1.2kHz', 100, 50, {
    align: 'center',
    baseline: 'middle',
    paddingX: 6,
    paddingY: 3,
  });
  // '1.2kHz' = 6 chars * 6px = 36px + 12 = 48px wide; ceil(11.5)+6 = 18px tall
  assert.deepEqual(rectCenter, { x: 76, y: 41, width: 48, height: 18 });

  const rectRight = drawCanvasTag(ctxAlign, '1.2kHz', 100, 50, {
    align: 'right',
    baseline: 'bottom',
    paddingX: 6,
    paddingY: 3,
  });
  assert.deepEqual(rectRight, { x: 52, y: 32, width: 48, height: 18 });

  // Headless mock context without roundRect (uses quadraticCurveTo fallback)
  const ctxNoRound = createMockCtx({ withRoundRect: false, withQuadratic: true });
  const rectQuad = drawCanvasTag(ctxNoRound, 'CLIP', 4, 8, { bg: '#111111', border: '#444444' });
  assert.equal(rectQuad.x, 4);
  assert.equal(rectQuad.y, 8);
  assert.ok(ctxNoRound.ops.some((o) => o.op === 'quadraticCurveTo'));
  assert.ok(ctxNoRound.ops.some((o) => o.op === 'fill'));
  assert.ok(ctxNoRound.ops.some((o) => o.op === 'stroke'));
  assert.ok(ctxNoRound.ops.some((o) => o.op === 'fillText' && o.text === 'CLIP'));

  // Minimal mock context without roundRect or quadraticCurveTo (uses fillRect/strokeRect fallback)
  const ctxMinimal = createMockCtx({ withRoundRect: false, withQuadratic: false });
  const rectMin = drawCanvasTag(ctxMinimal, 'PEAK', 0, 0);
  assert.ok(rectMin.width > 0 && rectMin.height > 0);
  assert.ok(ctxMinimal.ops.some((o) => o.op === 'fillRect'));
  assert.ok(ctxMinimal.ops.some((o) => o.op === 'strokeRect'));
  assert.ok(ctxMinimal.ops.some((o) => o.op === 'fillText' && o.text === 'PEAK'));
});

test('PC-062c + PC-062d: manifold-ui.css updates keyboard white-key octave label, mod presence dots, and disabled/palette text scopes', async () => {
  const css = await readFile(resolve(REPO_ROOT, 'packages/manifold/ui/manifold-ui.css'), 'utf8');

  // PC-062c keyboard octave label: 9.5px font with #1d2430 ink
  assert.match(
    css,
    /\.manifold-keyboard:has\(> \.white-key\) > button\.white-key\s*\{[^}]*color:\s*#1d2430;[^}]*font:\s*700 9\.5px var\(--mf-mono\);/s,
    'white-key octave label should use #1d2430 ink and 9.5px font',
  );

  // PC-062d mod presence dots positioning & ring-hug modifier
  assert.match(
    css,
    /\.mf-mod-presence-dots\s*\{[^}]*top:\s*2px;[^}]*right:\s*2px;/s,
    '.mf-mod-presence-dots should sit at top: 2px; right: 2px',
  );
  assert.ok(
    css.includes('.mf-mod-presence-dots.is-ring-hug'),
    'manifold-ui.css should support .mf-mod-presence-dots.is-ring-hug',
  );

  // PC-062b surface disabled + palette text tokens in CSS
  for (const snippet of [
    '--mf-ink-disabled:',
    '--mf-well-ink-disabled:',
    '--mf-surface-disabled:',
    '--mf-scope-accent-text:',
    '--mf-palette-blue-text:',
    '--mf-palette-amber-text:',
    '--mf-ink-disabled: var(--mf-well-ink-disabled);',
    '--mf-ink-disabled: var(--mf-panel-disabled);',
  ]) {
    assert.ok(css.includes(snippet), `manifold-ui.css must include ${snippet}`);
  }
});
