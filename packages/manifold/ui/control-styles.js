// @ts-self-types="./control-styles.d.ts"
// Decoupled Control Style Registry + semantic surface-ink / scope-accent helpers
// for Manifold UI widgets. Zero hardcoded theme overrides: all built-in styles
// derive ink, caps, tracks, borders, and accents purely from resolved surface
// and scope tokens.

import { fillRoundedRect, strokeRoundedRect } from './compact-slider.js';
import { drawKnobModulation } from './modulation-visuals.js';
import * as themeMod from './theme.js';

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

export const KNOB_SIZES = Object.freeze({
  xs: 24,
  sm: 32,
  md: 44,
  lg: 58,
  xl: 76,
});

// ── DOM attribute & CSS token helpers ────────────────────────────────────────

function findClosestAttr(element, attrName) {
  if (!element) return null;
  if (typeof element.closest === 'function') {
    try {
      const match = element.closest(`[${attrName}]`);
      if (match) {
        const val = match.getAttribute?.(attrName);
        if (val != null && val !== '') return val;
      }
    } catch {}
  }
  let cur = element;
  while (cur) {
    const val = cur.getAttribute?.(attrName);
    if (val != null && val !== '') return val;
    cur = cur.parentElement ?? null;
  }
  return null;
}

export function readCssToken(element, tokenName) {
  if (!tokenName || typeof tokenName !== 'string') return '';
  if (element && typeof globalThis.getComputedStyle === 'function') {
    try {
      const cs = globalThis.getComputedStyle(element);
      const computed =
        typeof cs?.getPropertyValue === 'function' ? cs.getPropertyValue(tokenName)?.trim() : '';
      if (computed) return computed;
    } catch {}
  }
  let cur = element ?? null;
  while (cur) {
    const val =
      typeof cur.style?.getPropertyValue === 'function'
        ? cur.style.getPropertyValue(tokenName)?.trim()
        : '';
    if (val) return val;
    cur = cur.parentElement ?? null;
  }
  const rootStyle = globalThis.document?.documentElement?.style;
  const rootVal =
    typeof rootStyle?.getPropertyValue === 'function'
      ? rootStyle.getPropertyValue(tokenName)?.trim()
      : '';
  return rootVal || '';
}

export function readCssPxToken(element, tokenName, fallback) {
  const raw = readCssToken(element, tokenName);
  if (!raw) return fallback;
  const num = Number.parseFloat(raw);
  if (!Number.isFinite(num) || num <= 0) return fallback;
  if (raw.endsWith('rem') || raw.endsWith('em')) return num * 16;
  return num;
}

// ── Sibling-compatible Surface Ink & Scope Accent wrappers ───────────────────

export function resolveWidgetSurfaceInk(element, theme) {
  const t = theme ?? themeMod.resolveTheme(element);
  if (typeof themeMod.resolveSurfaceInk === 'function') {
    return themeMod.resolveSurfaceInk(element, t);
  }
  const surface = findClosestAttr(element, 'data-mf-surface') || 'panel';
  const wellLight = themeMod.isLightColor(t.surfaces.well);
  const panelLight = themeMod.isLightColor(t.surfaces.panel);
  const invertedWell = wellLight !== panelLight;

  if (surface === 'well') {
    const fallbackCap = invertedWell
      ? themeMod.mixHex(t.surfaces.well, wellLight ? '#000000' : '#ffffff', 0.08)
      : t.surfaces.well;
    const fallbackCapHover = invertedWell
      ? themeMod.mixHex(t.surfaces.well, wellLight ? '#000000' : '#ffffff', 0.16)
      : t.surfaces.controlHover;
    const fallbackBorder = invertedWell ? t.surfaces.grid : t.surfaces.border;
    return {
      surface: 'well',
      text: t.ink.wellText ?? t.ink.text,
      muted: t.ink.wellMuted ?? t.ink.muted,
      dim: t.ink.wellDim ?? t.ink.wellMuted ?? t.ink.dim,
      accent: t.ink.wellAccent ?? t.accent,
      cap: t.surfaces.wellControl ?? fallbackCap,
      capHover: t.surfaces.wellControlHover ?? t.surfaces.wellControl ?? fallbackCapHover,
      track: t.surfaces.wellBorder ?? fallbackBorder,
      border: t.surfaces.wellBorder ?? fallbackBorder,
    };
  }

  return {
    surface,
    text: t.ink.text,
    muted: t.ink.muted,
    dim: t.ink.dim,
    accent: t.accent,
    cap: t.surfaces.control,
    capHover: t.surfaces.controlHover,
    track: invertedWell ? t.surfaces.border : t.surfaces.well,
    border: t.surfaces.border,
  };
}

export function resolveWidgetScopeAccent(element, theme) {
  const t = theme ?? themeMod.resolveTheme(element);
  if (typeof themeMod.resolveScopeAccent === 'function') {
    const res = themeMod.resolveScopeAccent(element, t);
    if (res) return res;
  }
  const pal = findClosestAttr(element, 'data-mf-palette');
  if (pal) {
    const pair = themeMod.resolvePalettePair(t, pal);
    const colour = pair?.colour ?? t.accent;
    return {
      palette: pal,
      colour,
      color: colour,
      fill: colour,
      soft: themeMod.withAlpha(colour, t.mode === 'light' ? 0.14 : 0.16),
      ink: themeMod.contrastInk(colour, t),
    };
  }
  const colour = t.accent;
  return {
    palette: null,
    colour,
    color: colour,
    fill: colour,
    soft: themeMod.withAlpha(colour, t.mode === 'light' ? 0.14 : 0.16),
    ink: t.ink.accentInk ?? themeMod.contrastInk(colour, t),
  };
}

export function resolveWidgetAccentColour(
  element,
  theme,
  { palette = null, colour = null, color = null, fallback = null, surfaceInk = null } = {},
) {
  const t = theme ?? themeMod.resolveTheme(element);
  if (typeof palette === 'string' && palette.trim()) {
    return themeMod.resolvePalettePair(t, palette).colour;
  }
  const explicit = colour ?? color;
  if (typeof explicit === 'string' && explicit.trim()) {
    return explicit;
  }
  const scope = resolveWidgetScopeAccent(element, t);
  if (scope?.palette && (scope.colour || scope.color)) {
    return scope.colour ?? scope.color;
  }
  if (fallback) return fallback;
  return surfaceInk?.accent ?? scope?.colour ?? t.accent;
}

export function resolveControlTypography(element, theme, { labelPx = 9.5, valuePx = 9.5 } = {}) {
  const uiFont = theme?.typography?.ui ?? 'system-ui, sans-serif';
  const monoFont = theme?.typography?.mono ?? 'ui-monospace, monospace';
  const labelFont = readCssToken(element, '--mf-font-label') || uiFont;
  const valueFont = readCssToken(element, '--mf-font-value') || monoFont;
  const labelSize = readCssPxToken(element, '--mf-type-label', labelPx);
  const valueSize = readCssPxToken(element, '--mf-type-value', valuePx);
  return { labelFont, valueFont, labelSize, valueSize, uiFont, monoFont };
}

export function resolveKnobDiameter(size) {
  if (typeof size === 'number' && Number.isFinite(size) && size > 0) {
    return clamp(size, 16, 160);
  }
  if (typeof size === 'string' && Object.hasOwn(KNOB_SIZES, size)) {
    return KNOB_SIZES[size];
  }
  return null;
}

export function normalizeKnobRing2(input, fallbackColor) {
  if (input === null || input === undefined) return null;
  if (typeof input === 'number') {
    if (!Number.isFinite(input)) return null;
    return {
      value: clamp(input, 0, 1),
      from: 0,
      color: fallbackColor,
    };
  }
  if (typeof input === 'object') {
    const rawVal = Number(input.value);
    if (!Number.isFinite(rawVal)) return null;
    const rawFrom = input.from !== undefined ? Number(input.from) : 0;
    return {
      value: clamp(rawVal, 0, 1),
      from: Number.isFinite(rawFrom) ? clamp(rawFrom, 0, 1) : 0,
      color: input.color ?? input.colour ?? fallbackColor,
    };
  }
  return null;
}

// ── Control Style Registry ───────────────────────────────────────────────────

const styleRegistry = new Map();
const svgStyleRegistry = new Map();

function isSvgSkinDescriptor(value) {
  return (
    Boolean(value) &&
    typeof value === 'object' &&
    value.renderMode === 'svg' &&
    typeof value.mount === 'function'
  );
}

/**
 * Register a custom skin renderer for a control kind and style variant name.
 * Accepts either:
 * - An SVG/DOM skin descriptor `{ renderMode: 'svg', mount(host, ctx) => { update(state), destroy?() } }` (recommended), or
 * - A legacy Canvas2D draw routine `(ctx, state) => void` (lazy canvas fallback).
 * Returns an unregister callback.
 */
export function registerControlStyle(kind, name, drawOrSkin) {
  const k = String(kind ?? '').trim();
  const n = String(name ?? '').trim();
  if (!k) throw new TypeError('registerControlStyle requires a non-empty kind');
  if (!n) throw new TypeError('registerControlStyle requires a non-empty style name');
  if (isSvgSkinDescriptor(drawOrSkin)) {
    let bucket = svgStyleRegistry.get(k);
    if (!bucket) {
      bucket = new Map();
      svgStyleRegistry.set(k, bucket);
    }
    bucket.set(n, drawOrSkin);
    return () => {
      if (bucket.get(n) === drawOrSkin) bucket.delete(n);
    };
  }
  if (typeof drawOrSkin !== 'function') {
    throw new TypeError(
      'registerControlStyle requires a drawFn function or { renderMode: "svg", mount } descriptor',
    );
  }
  let bucket = styleRegistry.get(k);
  if (!bucket) {
    bucket = new Map();
    styleRegistry.set(k, bucket);
  }
  bucket.set(n, drawOrSkin);
  return () => {
    if (bucket.get(n) === drawOrSkin) bucket.delete(n);
  };
}

/**
 * Look up a registered SVG/DOM skin descriptor for `(kind, name)`, or `null` if missing.
 */
export function getSvgControlStyle(kind, name) {
  const k = String(kind ?? '').trim();
  const n = String(name ?? '').trim();
  if (!k || !n) return null;
  return svgStyleRegistry.get(k)?.get(n) ?? null;
}

/** Look up a registered Canvas2D draw function (or SVG skin descriptor) for `(kind, name)`. */
export function getControlStyle(kind, name) {
  const k = String(kind ?? '').trim();
  const n = String(name ?? '').trim();
  if (!k || !n) return null;
  return styleRegistry.get(k)?.get(n) ?? svgStyleRegistry.get(k)?.get(n) ?? null;
}

/** List registered style variant names for a control kind (both SVG and Canvas2D). */
export function listControlStyles(kind) {
  const k = String(kind ?? '').trim();
  if (!k) return [];
  const names = new Set();
  const canvasBucket = styleRegistry.get(k);
  if (canvasBucket) for (const key of canvasBucket.keys()) names.add(key);
  const svgBucket = svgStyleRegistry.get(k);
  if (svgBucket) for (const key of svgBucket.keys()) names.add(key);
  return [...names];
}

// ── Shared Knob Layout & Primitives ──────────────────────────────────────────

function computeKnobLayout(state) {
  const { width: w, height: h, label, labelPosition, valuePosition, diameter, typography } = state;
  const hasLabel = Boolean(label) && labelPosition !== 'none';
  const labelLineH = hasLabel ? Math.ceil(typography.labelSize + 3) : 0;
  const valueBelowH =
    valuePosition === 'below'
      ? Math.ceil(typography.valueSize + 3)
      : valuePosition === 'pill'
        ? Math.ceil(typography.valueSize + 7)
        : 0;

  // Preserve classic Manifold knob geometry when no explicit size or non-default
  // label/value placement is requested so existing layouts & outer modulation rings align 1:1.
  if (
    !diameter &&
    (labelPosition === 'below' || labelPosition === 'none') &&
    (valuePosition === 'below' || valuePosition === 'inside' || valuePosition === 'none')
  ) {
    const cx = w / 2;
    const reserve = valuePosition === 'below' || hasLabel ? 24 : 10;
    const r = Math.max(10, Math.min(w * 0.36, (h - reserve) * 0.44));
    const cy = valuePosition === 'below' || hasLabel ? r + 6 : h / 2;
    return {
      cx,
      cy,
      r,
      topPad: 4,
      bottomPad: reserve,
      leftPad: 4,
      rightPad: 4,
      hasLabel,
      labelLineH,
      valueBelowH,
    };
  }

  let topPad = 4;
  let bottomPad = 4;
  let leftPad = 4;
  let rightPad = 4;

  if (hasLabel && labelPosition === 'above') {
    topPad += labelLineH + 2;
  } else if (hasLabel && labelPosition === 'below') {
    bottomPad += labelLineH + 1;
  } else if (hasLabel && labelPosition === 'left') {
    leftPad += clamp(Math.round(w * 0.42), 24, Math.max(24, w - 30));
  }

  if (valuePosition === 'below') {
    bottomPad += valueBelowH;
  } else if (valuePosition === 'pill') {
    bottomPad += Math.ceil(valueBelowH * 0.65);
  }

  const availW = Math.max(16, w - leftPad - rightPad);
  const availH = Math.max(16, h - topPad - bottomPad);
  const maxR = Math.max(8, Math.min(availW, availH) * 0.46);
  const targetR = diameter
    ? Math.min(maxR, diameter * 0.5)
    : Math.max(10, Math.min(availW * 0.4, availH * 0.46));
  const r = Math.max(8, targetR);
  const cx = leftPad + availW / 2;
  const cy = topPad + Math.max(r + 2, availH * 0.5);

  return {
    cx,
    cy,
    r,
    topPad,
    bottomPad,
    leftPad,
    rightPad,
    hasLabel,
    labelLineH,
    valueBelowH,
  };
}

function drawRing2Arc(ctx, { cx, cy, radius, startAngle, sweepAngle, ring2, lineWidth = 2.2 }) {
  if (!ring2) return;
  const a0 = startAngle + ring2.from * sweepAngle;
  const a1 = startAngle + ring2.value * sweepAngle;
  if (Math.abs(a1 - a0) <= 1e-4) return;
  ctx.save();
  ctx.lineCap = 'round';
  ctx.strokeStyle = ring2.color;
  ctx.lineWidth = lineWidth;
  ctx.beginPath();
  ctx.arc(cx, cy, radius, Math.min(a0, a1), Math.max(a0, a1));
  ctx.stroke();
  ctx.restore();
}

function drawKnobLabelsAndValue(ctx, state, layout) {
  const {
    width: w,
    height: h,
    label,
    valueText,
    labelPosition,
    valuePosition,
    surfaceInk,
    colour,
    dragging,
    disabled,
    typography,
    theme,
  } = state;
  const { cx, cy, r, leftPad, hasLabel } = layout;

  const valueInk = disabled ? surfaceInk.dim : dragging ? colour : surfaceInk.text;
  const labelInk = disabled ? surfaceInk.dim : surfaceInk.muted;

  // Value readout
  if (valueText && valuePosition !== 'none') {
    const valPx = clamp(typography.valueSize, 8, Math.max(9.5, r * 0.58));
    ctx.font = `600 ${valPx}px ${typography.valueFont}`;
    ctx.textAlign = 'center';

    if (valuePosition === 'inside') {
      ctx.textBaseline = 'middle';
      ctx.fillStyle = valueInk;
      ctx.fillText(valueText, cx, cy);
    } else if (valuePosition === 'pill') {
      const textW =
        typeof ctx.measureText === 'function'
          ? ctx.measureText(valueText).width
          : valueText.length * 6;
      const pillW = clamp(Math.ceil(textW + 10), 26, Math.max(26, w - 6));
      const pillH = Math.ceil(valPx + 5);
      const pillX = clamp(cx - pillW / 2, 2, Math.max(2, w - pillW - 2));
      const pillY = Math.min(
        h - pillH - (hasLabel && labelPosition === 'below' ? layout.labelLineH + 2 : 2),
        cy + r * 0.45,
      );
      const pillR = Math.min(pillH / 2, (theme?.radii?.control ?? 2) + 3);
      fillRoundedRect(ctx, pillX, pillY, pillW, pillH, pillR, surfaceInk.cap);
      strokeRoundedRect(
        ctx,
        pillX + 0.5,
        pillY + 0.5,
        pillW - 1,
        pillH - 1,
        pillR,
        dragging ? colour : surfaceInk.border,
        1,
      );
      ctx.textBaseline = 'middle';
      ctx.fillStyle = valueInk;
      ctx.fillText(valueText, pillX + pillW / 2, pillY + pillH / 2 + 0.5);
    } else {
      // 'below'
      const valY = Math.min(
        h -
          (hasLabel && labelPosition === 'below'
            ? layout.labelLineH + Math.ceil(valPx) + 2
            : Math.ceil(valPx) + 2),
        cy + r + 3,
      );
      ctx.textBaseline = 'top';
      ctx.fillStyle = valueInk;
      ctx.fillText(valueText, cx, valY);
    }
  }

  // Label text
  if (hasLabel) {
    const lblPx = clamp(typography.labelSize, 8, 12);
    ctx.font = `500 ${lblPx}px ${typography.labelFont}`;
    ctx.fillStyle = labelInk;

    if (labelPosition === 'above') {
      ctx.textAlign = 'center';
      ctx.textBaseline = 'top';
      ctx.fillText(label, cx, 2);
    } else if (labelPosition === 'left') {
      ctx.textAlign = 'right';
      ctx.textBaseline = 'middle';
      ctx.fillText(label, Math.max(12, leftPad - 6), cy);
    } else {
      // 'below'
      ctx.textAlign = 'center';
      ctx.textBaseline = 'bottom';
      ctx.fillText(label, cx, h - 1);
    }
  }

  ctx.textAlign = 'left';
  ctx.textBaseline = 'alphabetic';
}

function applyDisabledAlpha(ctx, state) {
  if (!state.disabled) return;
  if (state.disabledStyle === 'muted') {
    ctx.globalAlpha = 0.52;
  } else if (state.disabledStyle === 'outline') {
    ctx.globalAlpha = 0.38;
  } else {
    ctx.globalAlpha = 0.44;
  }
}

// ── Built-in 'knob' styles ───────────────────────────────────────────────────

function drawEncoderDetents(
  ctx,
  { cx, cy, radius, detents, startAngle, activeCol, surfaceInk, disabled },
) {
  const count = detents > 0 ? Math.min(48, Math.max(6, detents)) : 12;
  for (let i = 0; i < count; i++) {
    const a = startAngle + (i / count) * Math.PI * 2;
    const isTop = i === 0;
    const isMajor = i % Math.max(1, Math.round(count / 4)) === 0;
    ctx.strokeStyle =
      isTop && !disabled ? activeCol : isMajor ? surfaceInk.muted : surfaceInk.border;
    ctx.lineWidth = isTop ? 1.6 : isMajor ? 1.15 : 0.85;
    ctx.beginPath();
    ctx.moveTo(cx + Math.cos(a) * radius, cy + Math.sin(a) * radius);
    ctx.lineTo(
      cx + Math.cos(a) * (radius + (isTop ? 4.2 : isMajor ? 3 : 2)),
      cy + Math.sin(a) * (radius + (isTop ? 4.2 : isMajor ? 3 : 2)),
    );
    ctx.stroke();
  }
}

function drawEncoderCapDimple(ctx, { cx, cy, capR, angle, activeCol, surfaceInk, disabled }) {
  const dotR = clamp(capR * 0.16, 1.8, 3.2);
  const dist = Math.max(2, capR - dotR - 2.4);
  const dx = cx + Math.cos(angle) * dist;
  const dy = cy + Math.sin(angle) * dist;
  ctx.fillStyle = disabled ? surfaceInk.dim : activeCol;
  ctx.beginPath();
  ctx.arc(dx, dy, dotR, 0, Math.PI * 2);
  ctx.fill();
  ctx.strokeStyle = themeMod.withAlpha(surfaceInk.text, 0.4);
  ctx.lineWidth = 0.7;
  ctx.stroke();
}

function drawKnobDefault(ctx, state) {
  const {
    unit,
    colour,
    hovered,
    dragging,
    disabled,
    mode,
    wrap,
    detents,
    startAngle,
    sweepAngle,
    ring2,
    modRange,
    modState,
    surfaceInk,
    theme,
    element,
  } = state;
  const isEncoder = mode === 'encoder';
  const pointerAngle = state.pointerAngle ?? startAngle + unit * sweepAngle;
  const layout = computeKnobLayout(state);
  const { cx, cy, r } = layout;
  const arcW = clamp(r * 0.19, 2.5, 4.5);
  const activeCol = disabled ? surfaceInk.dim : colour;

  ctx.save();
  applyDisabledAlpha(ctx, state);

  if (isEncoder) {
    drawEncoderDetents(ctx, {
      cx,
      cy,
      radius: r + arcW * 0.55 + 1.2,
      detents,
      startAngle,
      activeCol,
      surfaceInk,
      disabled,
    });
  }

  // Background track (270° pot or full 360° encoder collar)
  ctx.lineCap = isEncoder ? 'butt' : 'round';
  ctx.strokeStyle = surfaceInk.track;
  ctx.lineWidth = arcW;
  ctx.beginPath();
  ctx.arc(cx, cy, r, startAngle, startAngle + sweepAngle);
  ctx.stroke();

  // Active value arc (or endless rotating comet marker when wrap=true)
  if (isEncoder && wrap) {
    ctx.lineCap = 'round';
    ctx.strokeStyle = activeCol;
    ctx.lineWidth = arcW;
    ctx.beginPath();
    ctx.arc(cx, cy, r, pointerAngle - 0.28, pointerAngle + 0.28);
    ctx.stroke();
  } else if (unit > 0.002) {
    ctx.lineCap = isEncoder ? 'butt' : 'round';
    ctx.strokeStyle = activeCol;
    ctx.lineWidth = arcW;
    ctx.beginPath();
    ctx.arc(cx, cy, r, startAngle, startAngle + unit * sweepAngle);
    ctx.stroke();
  }

  if (ring2) {
    drawRing2Arc(ctx, {
      cx,
      cy,
      radius: r + arcW * 0.75 + 1.2,
      startAngle,
      sweepAngle,
      ring2,
      lineWidth: 2,
    });
  }

  // Static modulation range + live mono/stereo rings
  drawKnobModulation(ctx, {
    element,
    theme,
    cx,
    cy,
    radius: r + 3.8,
    startAngle,
    sweepAngle,
    norm: unit,
    modRange,
    modState,
  });

  // Center cap
  const capR = Math.max(4, r - arcW);
  const capFill = dragging
    ? themeMod.mixHex(surfaceInk.capHover, activeCol, 0.14)
    : hovered
      ? surfaceInk.capHover
      : surfaceInk.cap;
  ctx.fillStyle = capFill;
  ctx.beginPath();
  ctx.arc(cx, cy, capR, 0, Math.PI * 2);
  ctx.fill();
  ctx.strokeStyle = dragging && !disabled ? activeCol : surfaceInk.border;
  ctx.lineWidth = 1;
  ctx.stroke();

  // Pointer indicator (radial needle for 270° pot, machined dimple + notch for 360° encoder)
  if (state.valuePosition !== 'inside') {
    if (isEncoder) {
      drawEncoderCapDimple(ctx, {
        cx,
        cy,
        capR,
        angle: pointerAngle,
        activeCol,
        surfaceInk,
        disabled,
      });
    } else {
      ctx.strokeStyle = disabled ? surfaceInk.dim : surfaceInk.text;
      ctx.lineWidth = clamp(r * 0.09, 1.4, 2.2);
      ctx.beginPath();
      ctx.moveTo(
        cx + Math.cos(pointerAngle) * (capR * 0.24),
        cy + Math.sin(pointerAngle) * (capR * 0.24),
      );
      ctx.lineTo(
        cx + Math.cos(pointerAngle) * (capR - 1.5),
        cy + Math.sin(pointerAngle) * (capR - 1.5),
      );
      ctx.stroke();
    }
  }

  drawKnobLabelsAndValue(ctx, state, layout);
  ctx.restore();
}

function drawKnobBevelCap(ctx, state) {
  const {
    unit,
    colour,
    hovered,
    dragging,
    disabled,
    startAngle,
    sweepAngle,
    ring2,
    modRange,
    modState,
    surfaceInk,
    theme,
    element,
  } = state;
  const layout = computeKnobLayout(state);
  const { cx, cy } = layout;
  const r = Math.max(8, layout.r - 3.5);
  const activeCol = disabled ? surfaceInk.dim : colour;
  const capIsLight = themeMod.isLightColor(surfaceInk.cap);

  ctx.save();
  applyDisabledAlpha(ctx, state);

  // Outer tick scale ring
  const isEncoder = state.mode === 'encoder';
  const pointerAngle = state.pointerAngle ?? startAngle + unit * sweepAngle;
  const ticks = isEncoder
    ? state.detents > 0
      ? Math.min(36, Math.max(8, state.detents))
      : 16
    : 10;
  const tickEnd = isEncoder ? ticks - 1 : ticks;
  for (let i = 0; i <= tickEnd; i++) {
    const t = i / ticks;
    const a = startAngle + t * sweepAngle;
    const major = isEncoder
      ? i % Math.max(1, Math.round(ticks / 4)) === 0
      : i === 0 || i === 5 || i === 10;
    const lit =
      isEncoder && state.wrap
        ? Math.abs(Math.atan2(Math.sin(a - pointerAngle), Math.cos(a - pointerAngle))) < 0.35 &&
          !disabled
        : t <= unit + 0.01 && !disabled;
    ctx.strokeStyle = lit ? activeCol : surfaceInk.border;
    ctx.lineWidth = major ? 1.5 : 1;
    ctx.beginPath();
    ctx.moveTo(cx + Math.cos(a) * (r + 2.5), cy + Math.sin(a) * (r + 2.5));
    ctx.lineTo(
      cx + Math.cos(a) * (r + (major ? 6 : 4.5)),
      cy + Math.sin(a) * (r + (major ? 6 : 4.5)),
    );
    ctx.stroke();
  }

  if (ring2) {
    drawRing2Arc(ctx, {
      cx,
      cy,
      radius: r + 7.5,
      startAngle,
      sweepAngle,
      ring2,
      lineWidth: 2,
    });
  }

  drawKnobModulation(ctx, {
    element,
    theme,
    cx,
    cy,
    radius: r + 7,
    startAngle,
    sweepAngle,
    norm: unit,
    modRange,
    modState,
  });

  // Recessed bezel shadow
  ctx.fillStyle = themeMod.withAlpha(themeMod.mixHex(surfaceInk.cap, '#000000', 0.72), 0.55);
  ctx.beginPath();
  ctx.arc(cx, cy + 1.5, r + 1.2, 0, Math.PI * 2);
  ctx.fill();

  // Metallic bevelled rotary cap derived from surfaceInk.cap
  const hiStop = themeMod.mixHex(
    hovered || dragging ? surfaceInk.capHover : surfaceInk.cap,
    '#ffffff',
    capIsLight ? 0.24 : 0.2,
  );
  const midStop = surfaceInk.cap;
  const loStop = themeMod.mixHex(surfaceInk.cap, '#000000', capIsLight ? 0.28 : 0.48);
  const capGrad = ctx.createRadialGradient(cx - r * 0.3, cy - r * 0.34, 1, cx, cy, r);
  capGrad.addColorStop(0, hiStop);
  capGrad.addColorStop(0.58, midStop);
  capGrad.addColorStop(1, loStop);
  ctx.fillStyle = capGrad;
  ctx.beginPath();
  ctx.arc(cx, cy, r, 0, Math.PI * 2);
  ctx.fill();

  // Outer chamfer rim
  ctx.strokeStyle = dragging && !disabled ? activeCol : surfaceInk.border;
  ctx.lineWidth = 1.1;
  ctx.stroke();

  // Inner machined top disc
  const innerR = r * 0.72;
  ctx.fillStyle = themeMod.mixHex(surfaceInk.cap, '#000000', capIsLight ? 0.08 : 0.22);
  ctx.beginPath();
  ctx.arc(cx, cy, innerR, 0, Math.PI * 2);
  ctx.fill();
  ctx.strokeStyle = themeMod.withAlpha(hiStop, 0.35);
  ctx.lineWidth = 0.8;
  ctx.stroke();

  // Crisp milled pointer notch (or rotary encoder dimple)
  if (state.valuePosition !== 'inside') {
    if (isEncoder) {
      drawEncoderCapDimple(ctx, {
        cx,
        cy,
        capR: r * 0.92,
        angle: pointerAngle,
        activeCol,
        surfaceInk,
        disabled,
      });
    } else {
      ctx.lineCap = 'round';
      ctx.strokeStyle = activeCol;
      ctx.lineWidth = clamp(r * 0.13, 1.8, 2.8);
      ctx.beginPath();
      ctx.moveTo(
        cx + Math.cos(pointerAngle) * (r * 0.26),
        cy + Math.sin(pointerAngle) * (r * 0.26),
      );
      ctx.lineTo(cx + Math.cos(pointerAngle) * (r * 0.9), cy + Math.sin(pointerAngle) * (r * 0.9));
      ctx.stroke();
    }
  }

  drawKnobLabelsAndValue(ctx, state, layout);
  ctx.restore();
}

function drawKnobArcPill(ctx, state) {
  const {
    unit,
    colour,
    hovered,
    dragging,
    disabled,
    startAngle,
    sweepAngle,
    ring2,
    modRange,
    modState,
    surfaceInk,
    theme,
    element,
  } = state;
  const layout = computeKnobLayout(state);
  const { cx, cy, r } = layout;
  const arcW = clamp(r * 0.2, 3, 5);
  const activeCol = disabled ? surfaceInk.dim : colour;

  ctx.save();
  applyDisabledAlpha(ctx, state);

  // Subtle open core disc
  ctx.fillStyle = themeMod.withAlpha(surfaceInk.cap, hovered || dragging ? 0.72 : 0.45);
  ctx.beginPath();
  ctx.arc(cx, cy, Math.max(4, r - arcW * 0.9), 0, Math.PI * 2);
  ctx.fill();

  // Open luminous track
  ctx.lineCap = 'round';
  ctx.strokeStyle = surfaceInk.track;
  ctx.lineWidth = arcW;
  ctx.beginPath();
  ctx.arc(cx, cy, r, startAngle, startAngle + sweepAngle);
  ctx.stroke();

  // Soft glow halo + bright luminous value arc
  if (unit > 0.002) {
    const endAngle = startAngle + unit * sweepAngle;
    if (!disabled) {
      ctx.strokeStyle = themeMod.withAlpha(activeCol, clamp(theme?.glow ?? 0.22, 0.12, 0.35));
      ctx.lineWidth = arcW + 3.5;
      ctx.beginPath();
      ctx.arc(cx, cy, r, startAngle, endAngle);
      ctx.stroke();
    }
    ctx.strokeStyle = activeCol;
    ctx.lineWidth = arcW;
    ctx.beginPath();
    ctx.arc(cx, cy, r, startAngle, endAngle);
    ctx.stroke();

    // Luminous tip bead
    ctx.fillStyle = disabled ? surfaceInk.dim : surfaceInk.text;
    ctx.beginPath();
    ctx.arc(cx + Math.cos(endAngle) * r, cy + Math.sin(endAngle) * r, arcW * 0.42, 0, Math.PI * 2);
    ctx.fill();
  }

  if (ring2) {
    drawRing2Arc(ctx, {
      cx,
      cy,
      radius: r + arcW * 0.7 + 1.5,
      startAngle,
      sweepAngle,
      ring2,
      lineWidth: 2,
    });
  }

  drawKnobModulation(ctx, {
    element,
    theme,
    cx,
    cy,
    radius: r + arcW * 0.75 + 2,
    startAngle,
    sweepAngle,
    norm: unit,
    modRange,
    modState,
  });

  // Short crisp radial needle inside open arc when value isn't inside
  if (state.valuePosition !== 'inside') {
    const angle = state.pointerAngle ?? startAngle + unit * sweepAngle;
    ctx.strokeStyle = dragging && !disabled ? activeCol : surfaceInk.muted;
    ctx.lineWidth = 1.6;
    ctx.beginPath();
    ctx.moveTo(cx + Math.cos(angle) * (r * 0.28), cy + Math.sin(angle) * (r * 0.28));
    ctx.lineTo(cx + Math.cos(angle) * (r * 0.68), cy + Math.sin(angle) * (r * 0.68));
    ctx.stroke();
  }

  drawKnobLabelsAndValue(ctx, state, layout);
  ctx.restore();
}

function drawKnobMiniArc(ctx, state) {
  const {
    unit,
    colour,
    hovered,
    dragging,
    disabled,
    startAngle,
    sweepAngle,
    ring2,
    modRange,
    modState,
    surfaceInk,
    theme,
    element,
  } = state;
  const layout = computeKnobLayout(state);
  const { cx, cy, r } = layout;
  const arcW = clamp(r * 0.22, 2, 3.2);
  const activeCol = disabled ? surfaceInk.dim : colour;

  ctx.save();
  applyDisabledAlpha(ctx, state);

  // Compact open 270° track
  ctx.lineCap = 'round';
  ctx.strokeStyle = surfaceInk.track;
  ctx.lineWidth = arcW;
  ctx.beginPath();
  ctx.arc(cx, cy, r, startAngle, startAngle + sweepAngle);
  ctx.stroke();

  // Active arc
  if (unit > 0.002) {
    ctx.strokeStyle = activeCol;
    ctx.lineWidth = arcW;
    ctx.beginPath();
    ctx.arc(cx, cy, r, startAngle, startAngle + unit * sweepAngle);
    ctx.stroke();
  }

  if (ring2) {
    drawRing2Arc(ctx, {
      cx,
      cy,
      radius: Math.max(4, r - arcW - 1.5),
      startAngle,
      sweepAngle,
      ring2,
      lineWidth: 1.5,
    });
  }

  drawKnobModulation(ctx, {
    element,
    theme,
    cx,
    cy,
    radius: r + arcW * 0.8 + 1,
    startAngle,
    sweepAngle,
    norm: unit,
    modRange,
    modState,
  });

  // Minimal center pivot dot + short tick
  if (state.valuePosition !== 'inside') {
    const angle = state.pointerAngle ?? startAngle + unit * sweepAngle;
    ctx.strokeStyle = hovered || dragging ? activeCol : surfaceInk.text;
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.moveTo(cx, cy);
    ctx.lineTo(cx + Math.cos(angle) * (r * 0.65), cy + Math.sin(angle) * (r * 0.65));
    ctx.stroke();

    ctx.fillStyle = hovered || dragging ? activeCol : surfaceInk.muted;
    ctx.beginPath();
    ctx.arc(cx, cy, Math.max(1.5, r * 0.14), 0, Math.PI * 2);
    ctx.fill();
  }

  drawKnobLabelsAndValue(ctx, state, layout);
  ctx.restore();
}

function drawKnobHeroRing(ctx, state) {
  const {
    unit,
    colour,
    hovered,
    dragging,
    disabled,
    startAngle,
    sweepAngle,
    ring2,
    modRange,
    modState,
    surfaceInk,
    theme,
    element,
  } = state;
  const layout = computeKnobLayout(state);
  const { cx, cy } = layout;
  const outerR = layout.r;
  const primaryR = Math.max(10, outerR - 5);
  const arcW = clamp(primaryR * 0.17, 3, 5.5);
  const activeCol = disabled ? surfaceInk.dim : colour;
  const capIsLight = themeMod.isLightColor(surfaceInk.cap);

  ctx.save();
  applyDisabledAlpha(ctx, state);

  // Outer secondary ring track (for live dynamic GR / modulation range)
  const ring2R = outerR - 0.5;
  ctx.lineCap = 'round';
  ctx.strokeStyle = themeMod.withAlpha(surfaceInk.border, 0.45);
  ctx.lineWidth = 2.2;
  ctx.beginPath();
  ctx.arc(cx, cy, ring2R, startAngle, startAngle + sweepAngle);
  ctx.stroke();

  if (ring2) {
    drawRing2Arc(ctx, {
      cx,
      cy,
      radius: ring2R,
      startAngle,
      sweepAngle,
      ring2,
      lineWidth: 2.6,
    });
  }

  // Subtle precision ticks between outer ring and primary arc
  for (let i = 0; i <= 12; i++) {
    const a = startAngle + (i / 12) * sweepAngle;
    const major = i % 3 === 0;
    ctx.strokeStyle = major ? surfaceInk.muted : surfaceInk.border;
    ctx.lineWidth = major ? 1.1 : 0.75;
    ctx.beginPath();
    ctx.moveTo(
      cx + Math.cos(a) * (primaryR + arcW * 0.55),
      cy + Math.sin(a) * (primaryR + arcW * 0.55),
    );
    ctx.lineTo(
      cx + Math.cos(a) * (primaryR + arcW * 0.55 + (major ? 2.5 : 1.5)),
      cy + Math.sin(a) * (primaryR + arcW * 0.55 + (major ? 2.5 : 1.5)),
    );
    ctx.stroke();
  }

  // Primary mastering track
  ctx.strokeStyle = surfaceInk.track;
  ctx.lineWidth = arcW;
  ctx.beginPath();
  ctx.arc(cx, cy, primaryR, startAngle, startAngle + sweepAngle);
  ctx.stroke();

  // Primary mastering active arc
  if (unit > 0.002) {
    const endAngle = startAngle + unit * sweepAngle;
    if (!disabled) {
      ctx.strokeStyle = themeMod.withAlpha(activeCol, clamp(theme?.glow ?? 0.2, 0.1, 0.3));
      ctx.lineWidth = arcW + 3;
      ctx.beginPath();
      ctx.arc(cx, cy, primaryR, startAngle, endAngle);
      ctx.stroke();
    }
    ctx.strokeStyle = activeCol;
    ctx.lineWidth = arcW;
    ctx.beginPath();
    ctx.arc(cx, cy, primaryR, startAngle, endAngle);
    ctx.stroke();
  }

  // Modulation visual overlay
  drawKnobModulation(ctx, {
    element,
    theme,
    cx,
    cy,
    radius: ring2R + 2.5,
    startAngle,
    sweepAngle,
    norm: unit,
    modRange,
    modState,
  });

  // Large mastering rotary cap
  const capR = Math.max(6, primaryR - arcW - 1.5);
  const capGrad = ctx.createRadialGradient(cx - capR * 0.28, cy - capR * 0.3, 1, cx, cy, capR);
  capGrad.addColorStop(
    0,
    themeMod.mixHex(
      hovered || dragging ? surfaceInk.capHover : surfaceInk.cap,
      '#ffffff',
      capIsLight ? 0.22 : 0.14,
    ),
  );
  capGrad.addColorStop(1, themeMod.mixHex(surfaceInk.cap, '#000000', capIsLight ? 0.14 : 0.32));
  ctx.fillStyle = capGrad;
  ctx.beginPath();
  ctx.arc(cx, cy, capR, 0, Math.PI * 2);
  ctx.fill();
  ctx.strokeStyle = dragging && !disabled ? activeCol : surfaceInk.border;
  ctx.lineWidth = 1.2;
  ctx.stroke();

  // High-contrast mastering pointer (or 360° rotary encoder dimple)
  if (state.valuePosition !== 'inside') {
    const angle = state.pointerAngle ?? startAngle + unit * sweepAngle;
    if (state.mode === 'encoder') {
      drawEncoderCapDimple(ctx, {
        cx,
        cy,
        capR,
        angle,
        activeCol,
        surfaceInk,
        disabled,
      });
    } else {
      ctx.strokeStyle = dragging && !disabled ? activeCol : surfaceInk.text;
      ctx.lineWidth = clamp(capR * 0.11, 1.8, 2.8);
      ctx.beginPath();
      ctx.moveTo(cx + Math.cos(angle) * (capR * 0.3), cy + Math.sin(angle) * (capR * 0.3));
      ctx.lineTo(cx + Math.cos(angle) * (capR - 2), cy + Math.sin(angle) * (capR - 2));
      ctx.stroke();
    }
  }

  drawKnobLabelsAndValue(ctx, state, layout);
  ctx.restore();
}

registerControlStyle('knob', 'default', drawKnobDefault);
registerControlStyle('knob', 'bevel-cap', drawKnobBevelCap);
registerControlStyle('knob', 'arc-pill', drawKnobArcPill);
registerControlStyle('knob', 'mini-arc', drawKnobMiniArc);
registerControlStyle('knob', 'hero-ring', drawKnobHeroRing);
