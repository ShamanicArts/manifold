// @ts-self-types="./modulation-visuals.d.ts"
// Shared Layer-1 atomic modulation visuals for Manifold UI controls
// (`mountKnob`, `mountCompactSlider`, `mountFader`).
// Zero hardcoded hex colours: defaults resolve through `--mf-*` CSS tokens and
// active Manifold ThemeTokens, and opacity layering uses Canvas `globalAlpha`.

import { resolvePalettePair } from './theme.js';

const clamp = (value, low, high) => Math.max(low, Math.min(high, value));

export const MOD_RANGE_EPS = 1e-4;
export const MOD_STEREO_EPS = 1e-4;
export const MOD_LIVE_EPS = 1e-3;

const PALETTE_CSS_MAP = Object.freeze({
  blue: 'var(--mf-palette-blue, var(--mf-blue))',
  cyan: 'var(--mf-palette-cyan, var(--mf-cyan))',
  teal: 'var(--mf-palette-cyan, var(--mf-cyan))',
  aqua: 'var(--mf-palette-cyan, var(--mf-cyan))',
  violet: 'var(--mf-palette-violet, var(--mf-violet))',
  purple: 'var(--mf-palette-violet, var(--mf-violet))',
  indigo: 'var(--mf-palette-violet, var(--mf-violet))',
  pink: 'var(--mf-palette-pink, var(--mf-pink))',
  magenta: 'var(--mf-palette-pink, var(--mf-pink))',
  rose: 'var(--mf-palette-pink, var(--mf-pink))',
  amber: 'var(--mf-palette-amber, var(--mf-amber))',
  orange: 'var(--mf-palette-amber, var(--mf-amber))',
  gold: 'var(--mf-palette-amber, var(--mf-amber))',
  yellow: 'var(--mf-palette-amber, var(--mf-amber))',
  green: 'var(--mf-palette-green, var(--mf-green))',
  emerald: 'var(--mf-palette-green, var(--mf-green))',
  mint: 'var(--mf-palette-green, var(--mf-green))',
  red: 'var(--mf-palette-red, var(--mf-red))',
  crimson: 'var(--mf-palette-red, var(--mf-red))',
  coral: 'var(--mf-palette-red, var(--mf-red))',
});

/**
 * Resolve a pure CSS color expression for DOM/SVG modulation elements without
 * calling `getComputedStyle()`, so theme changes cascade in O(1).
 */
export function resolveCssModColour(override, fallbackToken = '--mf-mod') {
  if (typeof override === 'string') {
    const trimmed = override.trim();
    if (trimmed) {
      const pal = PALETTE_CSS_MAP[trimmed.toLowerCase()];
      return pal ?? trimmed;
    }
  }
  return `var(${fallbackToken})`;
}

/**
 * Resolve pure CSS stereo L/R modulation colours without calling `getComputedStyle()`.
 */
export function resolveCssStereoModColours(override) {
  const hasExplicit = typeof override === 'string' && override.trim().length > 0;
  const left = resolveCssModColour(hasExplicit ? override : null, '--mf-mod');
  if (hasExplicit) {
    return { left, right: left, rightAlpha: 0.72 };
  }
  return {
    left,
    right: 'var(--mf-mod-stereo, var(--mf-palette-cyan, var(--mf-accent)))',
    rightAlpha: 0.92,
  };
}

/** Value-equality check for parsed static modulation ranges (`parseModulationRange` outputs). */
export function modRangeEqual(a, b) {
  if (a === b) return true;
  if (!a || !b) return false;
  return (
    Math.abs(a.min - b.min) < MOD_RANGE_EPS &&
    Math.abs(a.max - b.max) < MOD_RANGE_EPS &&
    (a.colour ?? null) === (b.colour ?? null)
  );
}

/** Value-equality check for parsed live modulation states (`parseModulationInput` outputs). */
export function modStateEqual(a, b) {
  if (a === b) return true;
  if (!a || !b) return false;
  if (Boolean(a.active) !== Boolean(b.active)) return false;
  if (!a.active && !b.active) return (a.colour ?? null) === (b.colour ?? null);
  if (a.mode !== b.mode || (a.colour ?? null) !== (b.colour ?? null)) return false;
  const numEq = (x, y) =>
    (x === null || x === undefined) === (y === null || y === undefined) &&
    (x === null || x === undefined || Math.abs(x - y) < MOD_RANGE_EPS);
  return numEq(a.left, b.left) && numEq(a.right, b.right);
}

const CSS_VAR_RE = /^var\(\s*(--[a-z0-9-]+)\s*(?:,\s*([^)]+))?\)$/i;
const RAW_COLOR_RE = /^(#|rgba?\(|hsla?\(|oklch\(|oklab\(|lch\(|lab\(|color\()/i;

function readCssToken(element, tokenName) {
  if (!tokenName || typeof tokenName !== 'string') return '';
  if (element && typeof globalThis.getComputedStyle === 'function') {
    try {
      const computed = globalThis.getComputedStyle(element)?.getPropertyValue?.(tokenName)?.trim();
      if (computed) return computed;
    } catch {}
  }
  let cur = element ?? null;
  while (cur) {
    const val = cur.style?.getPropertyValue?.(tokenName)?.trim();
    if (val) return val;
    cur = cur.parentElement ?? null;
  }
  const rootVal = globalThis.document?.documentElement?.style
    ?.getPropertyValue?.(tokenName)
    ?.trim();
  return rootVal || '';
}

function themeTokenFallback(theme, tokenName) {
  const pal = theme?.palette ?? {};
  switch (tokenName) {
    case '--mf-mod':
    case '--mf-accent-alt':
      return theme?.accentAlt ?? theme?.accent ?? 'currentColor';
    case '--mf-mod-stereo':
      return pal.cyan?.colour ?? theme?.accent ?? 'currentColor';
    case '--mf-accent':
    case '--mf-accent-text':
    case '--mf-well-accent':
      return theme?.accent ?? 'currentColor';
    case '--mf-blue':
    case '--mf-palette-blue':
      return pal.blue?.colour ?? theme?.accent ?? 'currentColor';
    case '--mf-cyan':
    case '--mf-palette-cyan':
      return pal.cyan?.colour ?? theme?.accent ?? 'currentColor';
    case '--mf-violet':
    case '--mf-palette-violet':
      return pal.violet?.colour ?? theme?.accentAlt ?? theme?.accent ?? 'currentColor';
    case '--mf-pink':
    case '--mf-palette-pink':
      return pal.pink?.colour ?? theme?.accentAlt ?? theme?.accent ?? 'currentColor';
    case '--mf-amber':
    case '--mf-palette-amber':
    case '--mf-warn':
      return pal.amber?.colour ?? theme?.status?.warn ?? theme?.accent ?? 'currentColor';
    case '--mf-green':
    case '--mf-palette-green':
    case '--mf-live':
      return pal.green?.colour ?? theme?.status?.live ?? theme?.accent ?? 'currentColor';
    case '--mf-red':
    case '--mf-palette-red':
    case '--mf-err':
      return pal.red?.colour ?? theme?.status?.err ?? theme?.accent ?? 'currentColor';
    case '--mf-text':
      return theme?.ink?.text ?? 'currentColor';
    case '--mf-text-muted':
      return theme?.ink?.muted ?? theme?.ink?.text ?? 'currentColor';
    default:
      return theme?.accentAlt ?? theme?.accent ?? 'currentColor';
  }
}

function resolveCssOrThemeValue(element, theme, raw, depth = 0) {
  const trimmed = String(raw ?? '').trim();
  if (!trimmed) return '';
  if (depth < 3) {
    const match = CSS_VAR_RE.exec(trimmed);
    if (match) {
      const token = match[1];
      const fallback = match[2]?.trim() ?? '';
      const fromCss = readCssToken(element, token);
      if (fromCss) {
        const resolved = resolveCssOrThemeValue(element, theme, fromCss, depth + 1);
        if (resolved) return resolved;
      }
      const fromTheme = themeTokenFallback(theme, token);
      if (fromTheme && fromTheme !== 'currentColor') return fromTheme;
      if (fallback) return resolveCssOrThemeValue(element, theme, fallback, depth + 1);
      return fromTheme;
    }
  }
  if (RAW_COLOR_RE.test(trimmed)) return trimmed;
  const lower = trimmed.toLowerCase();
  if (theme?.palette?.[lower]) return theme.palette[lower].colour;
  const pair = resolvePalettePair(theme, trimmed);
  // Only adopt palette resolution when the input actually matches a known palette name/alias;
  // otherwise preserve valid CSS colour keywords (e.g. 'orange', 'rebeccapurple').
  if (
    lower === 'blue' ||
    lower === 'cyan' ||
    lower === 'violet' ||
    lower === 'pink' ||
    lower === 'amber' ||
    lower === 'green' ||
    lower === 'red' ||
    (pair?.colour && pair.colour !== theme?.palette?.blue?.colour)
  ) {
    return pair.colour;
  }
  return trimmed;
}

/**
 * Resolve a Canvas-ready colour string from an explicit override or theme `--mf-*` token.
 */
export function resolveModColour(element, theme, override, fallbackToken = '--mf-mod') {
  if (typeof override === 'string' && override.trim()) {
    const resolved = resolveCssOrThemeValue(element, theme, override);
    if (resolved) return resolved;
  }
  const fromCss = readCssToken(element, fallbackToken);
  if (fromCss) {
    const resolved = resolveCssOrThemeValue(element, theme, fromCss);
    if (resolved) return resolved;
  }
  return themeTokenFallback(theme, fallbackToken);
}

/**
 * Resolve stereo L/R Canvas colours. When no explicit colour override is supplied,
 * left resolves `--mf-mod` and right resolves `--mf-mod-stereo` (ensuring L and R
 * stay distinct). When an explicit override is supplied, both channels honour the
 * source colour while right uses a softer opacity on its dedicated inner/secondary lane.
 */
export function resolveStereoModColours(element, theme, override) {
  const hasExplicit = typeof override === 'string' && override.trim().length > 0;
  const left = resolveModColour(element, theme, hasExplicit ? override : null, '--mf-mod');
  if (hasExplicit) {
    return { left, right: left, rightAlpha: 0.72 };
  }
  let right = resolveModColour(element, theme, null, '--mf-mod-stereo');
  if (right.toLowerCase() === left.toLowerCase()) {
    const alt =
      theme?.accent && theme.accent.toLowerCase() !== left.toLowerCase()
        ? theme.accent
        : (theme?.palette?.amber?.colour ?? left);
    right = alt;
  }
  return { left, right, rightAlpha: right.toLowerCase() === left.toLowerCase() ? 0.72 : 0.92 };
}

/**
 * Normalize `setModulationRange(minNorm, maxNorm, colour?)` arguments.
 * Returns `null` when cleared, non-finite, or narrower than `1e-4`.
 */
export function parseModulationRange(minNorm, maxNorm, colour) {
  if (minNorm === null || minNorm === undefined || maxNorm === null || maxNorm === undefined) {
    return null;
  }
  const rawA = Number(minNorm);
  const rawB = Number(maxNorm);
  if (!Number.isFinite(rawA) || !Number.isFinite(rawB)) return null;
  if (Math.abs(rawB - rawA) < MOD_RANGE_EPS) return null;
  const clampedA = clamp(rawA, 0, 1);
  const clampedB = clamp(rawB, 0, 1);
  const min = Math.min(clampedA, clampedB);
  const max = Math.max(clampedA, clampedB);
  if (max - min < MOD_RANGE_EPS) return null;
  let nextColour = null;
  if (typeof colour === 'string') {
    nextColour = colour.trim() || null;
  } else if (colour && typeof colour === 'object') {
    const rawCol = colour.colour ?? colour.color ?? null;
    nextColour = typeof rawCol === 'string' && rawCol.trim() ? rawCol.trim() : null;
  }
  return { min, max, colour: nextColour };
}

/**
 * Parse initial or live `setModulation(input, colour?)` arguments into an internal
 * modulation state record. Supports:
 * - `number` (back-compatible scalar normalized delta in `[-1, 1]`)
 * - `[deltaL, deltaR]` (stereo normalized deltas in `[-1, 1]`)
 * - `{ left, right, mode?: 'delta' | 'effective', colour?, color? }`
 * - `null` / `undefined` / `0` (clears live modulation)
 */
export function parseModulationInput(input, colour, defaultColour = null) {
  const resolveCol = (objCol, argCol) => {
    const chosen = objCol !== undefined ? objCol : argCol;
    if (chosen === undefined) return defaultColour;
    if (chosen === null) return null;
    const s = String(chosen).trim();
    return s || null;
  };

  if (input === null || input === undefined) {
    return {
      active: false,
      mode: 'delta',
      left: 0,
      right: 0,
      colour: resolveCol(undefined, colour),
    };
  }

  if (Array.isArray(input)) {
    const rawL = Number(input[0]);
    const rawR = Number(input.length > 1 ? input[1] : input[0]);
    const hasL = Number.isFinite(rawL);
    const hasR = Number.isFinite(rawR);
    if (!hasL && !hasR) {
      return {
        active: false,
        mode: 'delta',
        left: 0,
        right: 0,
        colour: resolveCol(undefined, colour),
      };
    }
    const left = clamp(hasL ? rawL : 0, -1, 1);
    const right = clamp(hasR ? rawR : 0, -1, 1);
    const active = Math.abs(left) >= MOD_LIVE_EPS || Math.abs(right) >= MOD_LIVE_EPS;
    return { active, mode: 'delta', left, right, colour: resolveCol(undefined, colour) };
  }

  if (typeof input === 'object') {
    const mode = input.mode === 'effective' ? 'effective' : 'delta';
    const rawL = Number(input.left);
    const rawR = Number(input.right !== undefined ? input.right : input.left);
    const hasL = Number.isFinite(rawL);
    const hasR = Number.isFinite(rawR);
    const objCol = input.colour !== undefined ? input.colour : input.color;
    const resolvedColour = resolveCol(objCol, colour);
    if (!hasL && !hasR) {
      return { active: false, mode, left: 0, right: 0, colour: resolvedColour };
    }
    if (mode === 'effective') {
      const left = hasL ? clamp(rawL, 0, 1) : null;
      const right = hasR ? clamp(rawR, 0, 1) : null;
      return { active: true, mode: 'effective', left, right, colour: resolvedColour };
    }
    const left = clamp(hasL ? rawL : 0, -1, 1);
    const right = clamp(hasR ? rawR : 0, -1, 1);
    const active = Math.abs(left) >= MOD_LIVE_EPS || Math.abs(right) >= MOD_LIVE_EPS;
    return { active, mode: 'delta', left, right, colour: resolvedColour };
  }

  const scalar = Number(input);
  const resolvedColour = resolveCol(undefined, colour);
  if (!Number.isFinite(scalar) || Math.abs(scalar) < MOD_LIVE_EPS) {
    return { active: false, mode: 'delta', left: 0, right: 0, colour: resolvedColour };
  }
  const clamped = clamp(scalar, -1, 1);
  return { active: true, mode: 'delta', left: clamped, right: clamped, colour: resolvedColour };
}

/**
 * Evaluate live modulation state against the control's current normalized value `[0, 1]`.
 * Collapses stereo into mono cleanly when `|deltaL - deltaR| < 1e-4`.
 */
export function resolveLiveModulation(state, norm) {
  const base = clamp(Number(norm) || 0, 0, 1);
  if (!state || !state.active) {
    return { active: false, stereo: false, deltaL: 0, deltaR: 0, endL: base, endR: base };
  }
  let deltaL;
  let deltaR;
  let endL;
  let endR;
  if (state.mode === 'effective') {
    endL = state.left === null ? base : clamp(state.left, 0, 1);
    endR = state.right === null ? base : clamp(state.right, 0, 1);
    deltaL = endL - base;
    deltaR = endR - base;
  } else {
    deltaL = clamp(state.left ?? 0, -1, 1);
    deltaR = clamp(state.right ?? deltaL, -1, 1);
    endL = clamp(base + deltaL, 0, 1);
    endR = clamp(base + deltaR, 0, 1);
  }
  const hasL = Math.abs(endL - base) >= MOD_LIVE_EPS;
  const hasR = Math.abs(endR - base) >= MOD_LIVE_EPS;
  if (!hasL && !hasR) {
    return { active: false, stereo: false, deltaL, deltaR, endL, endR };
  }
  const stereo = Math.abs(deltaL - deltaR) >= MOD_STEREO_EPS;
  return { active: true, stereo, deltaL, deltaR, endL, endR };
}

/**
 * Draw static range arc + mono or stereo concentric live modulation arcs on a rotary knob.
 */
export function drawKnobModulation(
  ctx,
  { element, theme, cx, cy, radius, startAngle, sweepAngle, norm, modRange, modState },
) {
  const isLight = theme?.mode === 'light';

  if (modRange) {
    const a0 = startAngle + modRange.min * sweepAngle;
    const a1 = startAngle + modRange.max * sweepAngle;
    if (a1 - a0 > 1e-4) {
      const rangeCol = resolveModColour(element, theme, modRange.colour, '--mf-mod');
      ctx.save();
      ctx.lineCap = 'round';
      ctx.globalAlpha = isLight ? 0.34 : 0.28;
      ctx.strokeStyle = rangeCol;
      ctx.lineWidth = 2.6;
      ctx.beginPath();
      ctx.arc(cx, cy, radius, a0, a1);
      ctx.stroke();
      ctx.restore();
    }
  }

  const live = resolveLiveModulation(modState, norm);
  if (!live.active) return;

  const baseAngle = startAngle + clamp(norm, 0, 1) * sweepAngle;
  if (!live.stereo) {
    const targetAngle = startAngle + live.endL * sweepAngle;
    if (Math.abs(targetAngle - baseAngle) <= 1e-4) return;
    const monoCol = resolveModColour(element, theme, modState?.colour, '--mf-mod');
    ctx.save();
    ctx.lineCap = 'round';
    ctx.strokeStyle = monoCol;
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.arc(cx, cy, radius, Math.min(baseAngle, targetAngle), Math.max(baseAngle, targetAngle));
    ctx.stroke();
    ctx.restore();
    return;
  }

  const {
    left: leftCol,
    right: rightCol,
    rightAlpha,
  } = resolveStereoModColours(element, theme, modState?.colour);
  const outerR = radius + 0.8;
  const innerR = Math.max(4, radius - 1.0);
  const endAngleL = startAngle + live.endL * sweepAngle;
  const endAngleR = startAngle + live.endR * sweepAngle;

  ctx.save();
  ctx.lineCap = 'round';
  ctx.lineWidth = 1.4;
  if (Math.abs(endAngleL - baseAngle) > 1e-4) {
    ctx.globalAlpha = 1;
    ctx.strokeStyle = leftCol;
    ctx.beginPath();
    ctx.arc(cx, cy, outerR, Math.min(baseAngle, endAngleL), Math.max(baseAngle, endAngleL));
    ctx.stroke();
  }
  if (Math.abs(endAngleR - baseAngle) > 1e-4) {
    ctx.globalAlpha = rightAlpha;
    ctx.strokeStyle = rightCol;
    ctx.beginPath();
    ctx.arc(cx, cy, innerR, Math.min(baseAngle, endAngleR), Math.max(baseAngle, endAngleR));
    ctx.stroke();
  }
  ctx.restore();
}

/**
 * Draw static range band + mono or stereo split dual micro-bars on a horizontal compact slider.
 */
export function drawHorizontalSliderModulation(
  ctx,
  { element, theme, x = 0, y = 0, width, norm, modRange, modState, trackIsLight = false },
) {
  if (width <= 0) return;
  const round = (v) => Math.floor(v + 0.5);
  const baseNorm = clamp(norm, 0, 1);

  if (modRange) {
    const xLo = x + round(width * modRange.min);
    const xHi = x + round(width * modRange.max);
    const span = Math.max(2, xHi - xLo);
    const rangeCol = resolveModColour(element, theme, modRange.colour, '--mf-mod');
    ctx.save();
    ctx.globalAlpha = trackIsLight ? 0.34 : 0.28;
    ctx.fillStyle = rangeCol;
    ctx.fillRect(xLo, y, span, 3.5);
    ctx.restore();
  }

  const live = resolveLiveModulation(modState, baseNorm);
  if (!live.active) return;

  const startX = x + round(width * baseNorm);
  if (!live.stereo) {
    const endX = x + round(width * live.endL);
    const monoCol = resolveModColour(element, theme, modState?.colour, '--mf-mod');
    ctx.save();
    ctx.fillStyle = monoCol;
    ctx.fillRect(Math.min(startX, endX), y, Math.max(2, Math.abs(endX - startX)), 2.5);
    ctx.restore();
    return;
  }

  const {
    left: leftCol,
    right: rightCol,
    rightAlpha,
  } = resolveStereoModColours(element, theme, modState?.colour);
  ctx.save();
  if (Math.abs(live.endL - baseNorm) >= MOD_LIVE_EPS) {
    const endXL = x + round(width * live.endL);
    ctx.globalAlpha = 1;
    ctx.fillStyle = leftCol;
    ctx.fillRect(Math.min(startX, endXL), y, Math.max(2, Math.abs(endXL - startX)), 1.5);
  }
  if (Math.abs(live.endR - baseNorm) >= MOD_LIVE_EPS) {
    const endXR = x + round(width * live.endR);
    ctx.globalAlpha = rightAlpha;
    ctx.fillStyle = rightCol;
    ctx.fillRect(Math.min(startX, endXR), y + 2.25, Math.max(2, Math.abs(endXR - startX)), 1.5);
  }
  ctx.restore();
}

/**
 * Draw static range band + mono or stereo split dual micro-bars on a vertical mixing fader.
 */
export function drawVerticalFaderModulation(
  ctx,
  { element, theme, railX, travelTop, travelHeight, norm, modRange, modState },
) {
  if (travelHeight <= 0) return;
  const isLight = theme?.mode === 'light';
  const baseNorm = clamp(norm, 0, 1);
  const yForNorm = (n) => travelTop + (1 - clamp(n, 0, 1)) * travelHeight;

  if (modRange) {
    const yTop = yForNorm(modRange.max);
    const yBot = yForNorm(modRange.min);
    const span = Math.max(2, yBot - yTop);
    const rangeCol = resolveModColour(element, theme, modRange.colour, '--mf-mod');
    ctx.save();
    ctx.globalAlpha = isLight ? 0.34 : 0.28;
    ctx.fillStyle = rangeCol;
    ctx.fillRect(railX, yTop, 4, span);
    ctx.restore();
  }

  const live = resolveLiveModulation(modState, baseNorm);
  if (!live.active) return;

  const baseY = yForNorm(baseNorm);
  if (!live.stereo) {
    const endY = yForNorm(live.endL);
    const monoCol = resolveModColour(element, theme, modState?.colour, '--mf-mod');
    ctx.save();
    ctx.fillStyle = monoCol;
    ctx.fillRect(railX + 0.75, Math.min(baseY, endY), 2.5, Math.max(2, Math.abs(endY - baseY)));
    ctx.restore();
    return;
  }

  const {
    left: leftCol,
    right: rightCol,
    rightAlpha,
  } = resolveStereoModColours(element, theme, modState?.colour);
  ctx.save();
  if (Math.abs(live.endL - baseNorm) >= MOD_LIVE_EPS) {
    const endYL = yForNorm(live.endL);
    ctx.globalAlpha = 1;
    ctx.fillStyle = leftCol;
    ctx.fillRect(railX, Math.min(baseY, endYL), 1.5, Math.max(2, Math.abs(endYL - baseY)));
  }
  if (Math.abs(live.endR - baseNorm) >= MOD_LIVE_EPS) {
    const endYR = yForNorm(live.endR);
    ctx.globalAlpha = rightAlpha;
    ctx.fillStyle = rightCol;
    ctx.fillRect(railX + 2.5, Math.min(baseY, endYR), 1.5, Math.max(2, Math.abs(endYR - baseY)));
  }
  ctx.restore();
}
