import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  THEME_PRESETS,
  createTheme,
  relativeLuminance,
  writeCssTokens,
} from '../../packages/manifold/ui/theme.js';

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');

function contrastRatio(hexA, hexB) {
  const l1 = relativeLuminance(hexA);
  const l2 = relativeLuminance(hexB);
  const hi = Math.max(l1, l2);
  const lo = Math.min(l1, l2);
  return (hi + 0.05) / (lo + 0.05);
}

function assertContrast(fg, bg, minimum, label) {
  const ratio = contrastRatio(fg, bg);
  assert.ok(
    ratio >= minimum,
    `${label}: expected contrast >= ${minimum}, got ${ratio.toFixed(3)} (${fg} on ${bg})`,
  );
}

function createStyleElement() {
  const properties = new Map();
  return {
    style: {
      setProperty(name, value) {
        properties.set(name, String(value));
      },
      getPropertyValue(name) {
        return properties.get(name) ?? '';
      },
      removeProperty(name) {
        properties.delete(name);
      },
    },
  };
}

test('W4-1: all 28 theme presets meet WCAG contrast floors and preserve designed compliant tokens', () => {
  const presets = Object.values(THEME_PRESETS);
  assert.equal(presets.length, 28);

  for (const theme of presets) {
    const { id, surfaces, ink } = theme;
    assertContrast(ink.text, surfaces.panel, 4.5, `${id} ink.text / panel`);
    assertContrast(ink.muted, surfaces.panel, 4.5, `${id} ink.muted / panel`);
    assertContrast(ink.dim, surfaces.panel, 4.5, `${id} ink.dim / panel`);
    assertContrast(ink.wellText, surfaces.well, 4.5, `${id} ink.wellText / well`);
    assertContrast(ink.wellMuted, surfaces.well, 4.5, `${id} ink.wellMuted / well`);
    assertContrast(ink.wellDim, surfaces.well, 4.5, `${id} ink.wellDim / well`);
    assertContrast(ink.disabled, surfaces.panel, 3.1, `${id} ink.disabled / panel`);
    assertContrast(ink.wellDisabled, surfaces.well, 3.1, `${id} ink.wellDisabled / well`);
    assertContrast(surfaces.borderStrong, surfaces.panel, 3.0, `${id} borderStrong / panel`);
    assertContrast(theme.accent, surfaces.panel, 3.0, `${id} accent / panel`);
    assertContrast(ink.accentInk, theme.accent, 4.5, `${id} ink.accentInk / accent`);
    assertContrast(ink.accentText, surfaces.panel, 4.5, `${id} ink.accentText / panel`);
    assertContrast(ink.accentText, surfaces.panelAlt, 4.5, `${id} ink.accentText / panelAlt`);
    assertContrast(ink.wellAccent, surfaces.well, 3.0, `${id} ink.wellAccent / well`);
  }

  // Compliant designed tokens (like stilltent-night gold accentText) must remain intact.
  assert.equal(THEME_PRESETS['stilltent-night'].ink.accentText, '#e6b958');
  assert.equal(THEME_PRESETS['arrakis-sand'].ink.wellAccent, '#00c4ff');
});

test('W4-1: writeCssTokens emits WCAG-compliant token pairs, focus ring, and status button ink across all 28 presets', () => {
  for (const theme of Object.values(THEME_PRESETS)) {
    const element = createStyleElement();
    writeCssTokens(element, theme);
    const token = (name) => element.style.getPropertyValue(name);

    const panel = token('--mf-surface');
    const panelAlt = token('--mf-surface-alt');
    const well = token('--mf-surface-well');
    const accent = token('--mf-accent');

    assertContrast(token('--mf-text'), panel, 4.5, `${theme.id} --mf-text`);
    assertContrast(token('--mf-text-muted'), panel, 4.5, `${theme.id} --mf-text-muted`);
    assertContrast(token('--mf-text-dim'), panel, 4.5, `${theme.id} --mf-text-dim`);
    assertContrast(token('--mf-well-text'), well, 4.5, `${theme.id} --mf-well-text`);
    assertContrast(token('--mf-well-text-muted'), well, 4.5, `${theme.id} --mf-well-text-muted`);
    assertContrast(token('--mf-well-dim'), well, 4.5, `${theme.id} --mf-well-dim`);
    assertContrast(token('--mf-ink-disabled'), panel, 3.1, `${theme.id} --mf-ink-disabled`);
    assertContrast(token('--mf-well-ink-disabled'), well, 3.1, `${theme.id} --mf-well-disabled`);
    assertContrast(token('--mf-border-strong'), panel, 3.0, `${theme.id} --mf-border-strong`);
    assertContrast(accent, panel, 3.0, `${theme.id} --mf-accent`);
    assertContrast(token('--mf-focus'), panel, 3.0, `${theme.id} --mf-focus`);
    assertContrast(token('--mf-accent-ink'), accent, 4.5, `${theme.id} --mf-accent-ink`);
    assertContrast(token('--mf-accent-text'), panel, 4.5, `${theme.id} --mf-accent-text`);
    assertContrast(token('--mf-accent-text'), panelAlt, 4.5, `${theme.id} --mf-accent-text alt`);
    assertContrast(token('--mf-well-accent'), well, 3.0, `${theme.id} --mf-well-accent`);
    assertContrast(token('--mf-live-ink'), token('--mf-live'), 4.5, `${theme.id} --mf-live-ink`);
    assertContrast(token('--mf-warn-ink'), token('--mf-warn'), 4.5, `${theme.id} --mf-warn-ink`);
    assertContrast(token('--mf-err-ink'), token('--mf-err'), 4.5, `${theme.id} --mf-err-ink`);
  }
});

test('W4-1: custom overrides handle accent re-solve, mid-gray poles, and consistent object vs string overloads', () => {
  // Explicit custom accent preserves accent and solves accentInk.
  const custom = createTheme('manifold-slate', { accent: '#f5f5f5' });
  assert.equal(custom.accent, '#f5f5f5');
  assertContrast(custom.ink.accentInk, custom.accent, 4.5, 'custom accentInk / accent');

  // Panel override re-solves inherited accent so it never vanishes at 1:1.
  const clash = createTheme('manifold-slate', { panel: '#38bdf8' });
  assertContrast(clash.accent, clash.surfaces.panel, 3.0, 'inherited accent on matching panel');

  // Mid-luminance gray panel reaches >= 4.5:1 for accentText and dim ink via best pure pole.
  const midGray = createTheme('manifold-slate', { panel: '#888888', panelAlt: '#888888' });
  assertContrast(midGray.ink.accentText, midGray.surfaces.panel, 4.5, 'mid-gray accentText');
  assertContrast(midGray.ink.dim, midGray.surfaces.panel, 4.5, 'mid-gray dim');

  // Object overload and string+overrides overload preserve explicit tokens identically.
  const explicit = {
    textDim: '#141b28',
    borderStrong: '#141b28',
    wellDim: '#0a0f18',
  };
  const viaString = createTheme('manifold-slate', explicit);
  const viaObject = createTheme({ base: 'manifold-slate', ...explicit });
  assert.equal(viaObject.ink.dim, viaString.ink.dim);
  assert.equal(viaObject.surfaces.borderStrong, viaString.surfaces.borderStrong);
  assert.equal(viaObject.ink.wellDim, viaString.ink.wellDim);
  const el = createStyleElement();
  writeCssTokens(el, viaObject);
  assert.equal(el.style.getPropertyValue('--mf-well-dim'), '#0a0f18');
});

test('W4-1: standalone manifold-ui.css :root defaults meet WCAG floors without applyTheme()', async () => {
  const css = await readFile(resolve(REPO_ROOT, 'packages/manifold/ui/manifold-ui.css'), 'utf8');
  const rootMatch = css.match(/:root\s*\{([\s\S]*?)\}/);
  assert.ok(rootMatch, ':root block must exist in manifold-ui.css');
  const tokens = new Map();
  for (const [, name, val] of rootMatch[1].matchAll(/(--mf-[a-z0-9-]+)\s*:\s*([^;]+);/gi)) {
    tokens.set(name, val.trim());
  }
  const panel = tokens.get('--mf-surface');
  const well = tokens.get('--mf-surface-well');
  assertContrast(tokens.get('--mf-border-strong'), panel, 3.0, ':root --mf-border-strong');
  assertContrast(tokens.get('--mf-text-dim'), panel, 4.5, ':root --mf-text-dim');
  assertContrast(tokens.get('--mf-ink-dim'), panel, 4.5, ':root --mf-ink-dim');
  assertContrast(tokens.get('--mf-panel-dim'), panel, 4.5, ':root --mf-panel-dim');
  assertContrast(tokens.get('--mf-well-dim'), well, 4.5, ':root --mf-well-dim');
  assertContrast(tokens.get('--mf-focus'), panel, 3.0, ':root --mf-focus');
  assertContrast(tokens.get('--mf-live-ink'), '#4ade80', 4.5, ':root --mf-live-ink');
  assertContrast(tokens.get('--mf-warn-ink'), '#fbbf24', 4.5, ':root --mf-warn-ink');
  assertContrast(tokens.get('--mf-err-ink'), '#f87171', 4.5, ':root --mf-err-ink');
});
