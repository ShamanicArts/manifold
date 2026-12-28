// @ts-self-types="./dom-primitives.d.ts"
// Shared pure-DOM + inline-SVG primitives for standard Manifold UI controls.
// Zero external dependencies, zero <canvas> allocations, zero ResizeObservers,
// zero hot-path getComputedStyle() calls — all styling cascades live via `--mf-*` CSS tokens.

export const SVG_NS = 'http://www.w3.org/2000/svg';

const DOM_CONTROLS_STYLE_ID = 'mf-dom-controls-style';

const PALETTE_TOKEN_MAP = Object.freeze({
  blue: 'var(--mf-palette-blue, var(--mf-blue))',
  cyan: 'var(--mf-palette-cyan, var(--mf-cyan))',
  teal: 'var(--mf-palette-cyan, var(--mf-cyan))',
  aqua: 'var(--mf-palette-cyan, var(--mf-cyan))',
  sky: 'var(--mf-palette-blue, var(--mf-blue))',
  violet: 'var(--mf-palette-violet, var(--mf-violet))',
  purple: 'var(--mf-palette-violet, var(--mf-violet))',
  indigo: 'var(--mf-palette-violet, var(--mf-violet))',
  lavender: 'var(--mf-palette-violet, var(--mf-violet))',
  pink: 'var(--mf-palette-pink, var(--mf-pink))',
  magenta: 'var(--mf-palette-pink, var(--mf-pink))',
  rose: 'var(--mf-palette-pink, var(--mf-pink))',
  fuchsia: 'var(--mf-palette-pink, var(--mf-pink))',
  amber: 'var(--mf-palette-amber, var(--mf-amber))',
  orange: 'var(--mf-palette-amber, var(--mf-amber))',
  gold: 'var(--mf-palette-amber, var(--mf-amber))',
  yellow: 'var(--mf-palette-amber, var(--mf-amber))',
  green: 'var(--mf-palette-green, var(--mf-green))',
  emerald: 'var(--mf-palette-green, var(--mf-green))',
  mint: 'var(--mf-palette-green, var(--mf-green))',
  lime: 'var(--mf-palette-green, var(--mf-green))',
  red: 'var(--mf-palette-red, var(--mf-red))',
  crimson: 'var(--mf-palette-red, var(--mf-red))',
  coral: 'var(--mf-palette-red, var(--mf-red))',
});

/**
 * Create an SVG element in the SVG namespace, with graceful fallback to
 * `doc.createElement(tag)` for lightweight Node mini-DOM test harnesses.
 */
export function svgEl(tag, attrs = null, doc = globalThis.document) {
  const d = doc ?? globalThis.document;
  const el =
    typeof d?.createElementNS === 'function'
      ? d.createElementNS(SVG_NS, tag)
      : d.createElement(tag);
  if (attrs) {
    for (const [key, val] of Object.entries(attrs)) {
      if (val === undefined || val === null) continue;
      el.setAttribute(key, String(val));
    }
  }
  return el;
}

/**
 * Compute an SVG arc path `M x0 y0 A r r 0 largeArc sweep x1 y1` for angles in radians
 * (matching Canvas2D `ctx.arc(cx, cy, r, startRad, endRad)` clockwise screen coordinates:
 * `0` = 3 o'clock, `PI/2` = 6 o'clock, `3*PI/4` = 7:30, `-PI/2` = 12 o'clock).
 * Returns `''` when the arc span is negligible (`< 1e-4` rad).
 */
export function svgArcPathRad(cx, cy, r, startRad, endRad) {
  const delta = endRad - startRad;
  if (!Number.isFinite(delta) || Math.abs(delta) < 1e-4 || r <= 0) return '';
  const absDelta = Math.abs(delta);
  const sweepFlag = delta >= 0 ? 1 : 0;
  // Clamp full circles just shy of 2*PI so SVG arc start/end don't collapse.
  const clampedEnd =
    absDelta >= Math.PI * 2 - 1e-3
      ? startRad + (sweepFlag ? Math.PI * 2 - 1e-3 : -(Math.PI * 2 - 1e-3))
      : endRad;
  const x0 = cx + Math.cos(startRad) * r;
  const y0 = cy + Math.sin(startRad) * r;
  const x1 = cx + Math.cos(clampedEnd) * r;
  const y1 = cy + Math.sin(clampedEnd) * r;
  const largeArc = Math.abs(clampedEnd - startRad) > Math.PI ? 1 : 0;
  return `M ${x0.toFixed(2)} ${y0.toFixed(2)} A ${r.toFixed(2)} ${r.toFixed(2)} 0 ${largeArc} ${sweepFlag} ${x1.toFixed(2)} ${y1.toFixed(2)}`;
}

/**
 * Compute a closed pie-wedge SVG path from `(cx, cy)` through an arc `[startRad, endRad]`.
 */
export function svgWedgePathRad(cx, cy, r, startRad, endRad) {
  const arc = svgArcPathRad(cx, cy, r, startRad, endRad);
  if (!arc) return '';
  return `M ${cx.toFixed(2)} ${cy.toFixed(2)} L ${arc.slice(2)} Z`;
}

/**
 * Resolve an explicit palette key or color string to a pure CSS color expression
 * without calling `getComputedStyle()`.
 */
export function resolveCssAccent(
  colour,
  paletteKey = null,
  fallback = 'var(--mf-scope-accent, var(--mf-accent))',
) {
  if (typeof paletteKey === 'string' && paletteKey.trim()) {
    const mapped = PALETTE_TOKEN_MAP[paletteKey.trim().toLowerCase()];
    if (mapped) return mapped;
  }
  if (typeof colour === 'string' && colour.trim()) {
    const trimmed = colour.trim();
    const mapped = PALETTE_TOKEN_MAP[trimmed.toLowerCase()];
    return mapped ?? trimmed;
  }
  return fallback;
}

/**
 * Apply optional `[data-mf-palette]` and inline `--mc-accent` custom properties
 * on a control root so CSS cascade handles surface/palette scoping in O(1).
 */
export function applyControlPalette(element, { palette = null, colour = null, color = null } = {}) {
  if (!element) return;
  const pal = typeof palette === 'string' && palette.trim() ? palette.trim().toLowerCase() : null;
  if (pal) {
    element.setAttribute?.('data-mf-palette', pal);
  }
  const explicit = colour ?? color ?? null;
  if (typeof explicit === 'string' && explicit.trim()) {
    element.style?.setProperty?.('--mc-accent', resolveCssAccent(explicit, null));
  } else if (pal) {
    element.style?.setProperty?.('--mc-accent', resolveCssAccent(null, pal));
  } else {
    element.style?.removeProperty?.('--mc-accent');
  }
}

/**
 * Find the nearest ancestor `[data-mf-palette]` attribute value (for portal popups
 * appended to `document.body` so they inherit scoped palette accents cleanly).
 */
export function findClosestPaletteAttr(element) {
  if (!element) return null;
  if (typeof element.closest === 'function') {
    try {
      const m = element.closest('[data-mf-palette]');
      const v = m?.getAttribute?.('data-mf-palette');
      if (v) return v;
    } catch {}
  }
  let cur = element;
  while (cur) {
    const v = cur.getAttribute?.('data-mf-palette');
    if (v) return v;
    cur = cur.parentElement ?? null;
  }
  return null;
}

const DOM_CONTROLS_CSS = `
/* ── Manifold DOM + Inline SVG Standard Controls (token-driven across all 28 themes) ── */

.mf-knob,
.mf-dropdown,
.mf-slider,
.mf-fader,
.mf-fader-rail,
.mf-pie-dial,
.mf-toggle,
.mf-button,
.mf-segmented,
.mf-radio,
.mf-numberbox,
.mf-meter {
  --mc-ink: var(--mf-ink, var(--mf-text));
  --mc-muted: var(--mf-ink-muted, var(--mf-text-muted));
  --mc-dim: var(--mf-ink-dim, var(--mf-text-dim));
  --mc-disabled: var(--mf-ink-disabled, var(--mf-text-muted));
  --mc-bg: var(--mf-control);
  --mc-bg-hover: var(--mf-control-hover);
  --mc-bg-active: var(--mf-control-active);
  --mc-track: var(--mf-surface-alt, var(--mf-control));
  --mc-border: var(--mf-border);
  --mc-border-strong: var(--mf-border-strong);
  --mc-effective-accent: var(--mc-accent, var(--mf-scope-accent, var(--mf-accent)));
  --mc-effective-ink: var(--mf-scope-accent-ink, var(--mf-accent-ink));
  box-sizing: border-box;
  font-family: var(--mf-font);
  user-select: none;
  -webkit-user-select: none;
}

[data-mf-surface='well'] .mf-knob,
[data-mf-surface='well'] .mf-dropdown,
[data-mf-surface='well'] .mf-slider,
[data-mf-surface='well'] .mf-fader,
[data-mf-surface='well'] .mf-fader-rail,
[data-mf-surface='well'] .mf-pie-dial,
[data-mf-surface='well'] .mf-toggle,
[data-mf-surface='well'] .mf-button,
[data-mf-surface='well'] .mf-segmented,
[data-mf-surface='well'] .mf-radio,
[data-mf-surface='well'] .mf-numberbox,
[data-mf-surface='well'] .mf-meter {
  --mc-ink: var(--mf-well-text, var(--mf-text));
  --mc-muted: var(--mf-well-text-muted, var(--mf-text-muted));
  --mc-dim: var(--mf-well-dim, var(--mf-text-dim));
  --mc-disabled: var(--mf-well-ink-disabled, var(--mf-well-text-muted));
  --mc-bg: var(--mf-well-control, var(--mf-control));
  --mc-bg-hover: var(--mf-well-control, var(--mf-control-hover));
  --mc-track: var(--mf-surface-well, var(--mf-bg));
  --mc-border: var(--mf-well-border, var(--mf-border));
  --mc-effective-accent: var(--mc-accent, var(--mf-scope-accent-well-text, var(--mf-well-accent, var(--mf-accent))));
}

/* Focus ring (keyboard-only via focus-modality tracker) */
:root[data-mf-focus-modality='keyboard'] .mf-knob:focus-visible,
:root[data-mf-focus-modality='keyboard'] .mf-dropdown:focus-visible,
:root[data-mf-focus-modality='keyboard'] .mf-slider:focus-visible,
:root[data-mf-focus-modality='keyboard'] .mf-fader:focus-visible,
:root[data-mf-focus-modality='keyboard'] .mf-fader-rail:focus-visible,
:root[data-mf-focus-modality='keyboard'] .mf-pie-dial:focus-visible,
:root[data-mf-focus-modality='keyboard'] .mf-toggle:focus-visible,
:root[data-mf-focus-modality='keyboard'] .mf-button:focus-visible,
:root[data-mf-focus-modality='keyboard'] .mf-segmented:focus-visible,
:root[data-mf-focus-modality='keyboard'] .mf-radio:focus-visible,
:root[data-mf-focus-modality='keyboard'] .mf-numberbox:focus-visible {
  outline: 2px solid var(--mf-focus);
  outline-offset: 1px;
}

/* ── Knob (inline SVG + DOM labels) ─────────────────────────────────────── */
.mf-knob {
  position: relative;
  display: inline-flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 1px;
  cursor: ns-resize;
  touch-action: none;
  color: var(--mc-ink);
}
.mf-knob.is-layout-left {
  flex-direction: row;
  gap: 6px;
}
.mf-knob.is-disabled {
  cursor: default;
}
.mf-knob.is-disabled[data-disabled-style='dim'] {
  opacity: 0.45;
}
.mf-knob-dial-wrap {
  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: 0 1 auto;
  min-height: 16px;
  min-width: 16px;
  aspect-ratio: 1 / 1;
}
.mf-knob-svg {
  display: block;
  width: 100%;
  height: 100%;
  overflow: visible;
}
.mf-knob-pointer {
  transform-box: view-box;
  transform-origin: 50px 50px;
}
.mf-knob-value-inside {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
  font-family: var(--mf-font-value, var(--mf-mono));
  font-size: var(--mf-type-value, 9.5px);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  color: var(--mc-ink);
}
.mf-knob-label {
  flex: 0 0 auto;
  font-family: var(--mf-font-label, var(--mf-font));
  font-size: var(--mf-type-label, 9.5px);
  line-height: 1.08;
  color: var(--mc-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  max-width: 100%;
  text-align: center;
  pointer-events: none;
}
.mf-knob-value {
  flex: 0 0 auto;
  font-family: var(--mf-font-value, var(--mf-mono));
  font-size: var(--mf-type-value, 9.5px);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  line-height: 1.08;
  color: var(--mc-ink);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  max-width: 100%;
  text-align: center;
  pointer-events: none;
}
.mf-knob-value.is-pill {
  padding: 1px 6px;
  border-radius: 999px;
  background: var(--mc-track);
  border: 1px solid var(--mc-border);
}
.mf-knob.is-dragging .mf-knob-value,
.mf-knob.is-dragging .mf-knob-value-inside {
  color: var(--mc-effective-accent);
}

/* ── Dropdown (pure DOM trigger + lazy floating listbox) ────────────────── */
.mf-dropdown {
  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  min-height: var(--mf-control-h, 24px);
  padding: 0 8px;
  border-radius: var(--mf-radius-control, 2px);
  border: 1px solid var(--mc-border);
  background: var(--mc-bg);
  color: var(--mc-ink);
  font-size: var(--mf-type-value, 11.5px);
  cursor: pointer;
  outline: none;
  transition: border-color 80ms ease, background-color 80ms ease;
}
.mf-dropdown:hover,
.mf-dropdown.is-open {
  border-color: var(--mc-effective-accent);
  background: var(--mc-bg-hover);
}
.mf-dropdown-text {
  flex: 1 1 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  text-align: left;
  color: inherit;
  pointer-events: none;
}
.mf-dropdown-chevron {
  flex: 0 0 auto;
  width: 10px;
  height: 10px;
  color: var(--mc-muted);
  pointer-events: none;
  transition: transform 90ms ease;
}
.mf-dropdown.is-open .mf-dropdown-chevron {
  transform: rotate(180deg);
  color: var(--mc-effective-accent);
}
.mf-dropdown-overlay {
  position: fixed;
  z-index: 9999;
  display: flex;
  flex-direction: column;
  padding: 3px;
  border-radius: var(--mf-radius-control, 4px);
  border: 1px solid var(--mf-border-strong);
  background: var(--mf-surface-elevated, var(--mf-surface));
  color: var(--mf-text);
  box-shadow: var(--mf-float-shadow, 0 10px 28px rgba(0, 0, 0, 0.48));
  overflow-y: auto;
  box-sizing: border-box;
  font-family: var(--mf-font);
  font-size: var(--mf-type-value, 11.5px);
}
.mf-dropdown-option {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-height: 24px;
  padding: 2px 8px;
  border: 0;
  border-radius: calc(var(--mf-radius-control, 3px));
  background: transparent;
  color: var(--mf-text);
  font-family: inherit;
  font-size: inherit;
  text-align: left;
  cursor: pointer;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.mf-dropdown-option:hover:not(.is-disabled),
.mf-dropdown-option.is-hovered:not(.is-disabled) {
  background: var(--mf-control-hover, var(--mf-selection));
}
.mf-dropdown-option.is-selected,
.mf-dropdown-option.is-selected:hover:not(.is-disabled),
.mf-dropdown-option.is-selected.is-hovered:not(.is-disabled) {
  background: var(--mc-accent, var(--mf-scope-accent, var(--mf-accent)));
  color: var(--mf-scope-accent-ink, var(--mf-accent-ink));
  font-weight: 600;
}
.mf-dropdown-option.is-disabled {
  color: var(--mf-ink-disabled, var(--mf-text-muted));
  opacity: 0.5;
  cursor: default;
}

/* ── Compact Slider (pure DOM + CSS transforms) ─────────────────────────── */
.mf-slider {
  position: relative;
  display: inline-flex;
  align-items: center;
  min-height: var(--mf-control-h, 24px);
  border-radius: var(--mf-radius-control, 2px);
  border: 1px solid var(--mc-border);
  background: var(--mc-track);
  color: var(--mc-ink);
  cursor: ew-resize;
  overflow: hidden;
  touch-action: none;
  outline: none;
}
.mf-slider:hover,
.mf-slider.is-dragging {
  border-color: var(--mc-effective-accent);
}
.mf-slider-fill {
  position: absolute;
  inset: 0;
  background: var(--mc-effective-accent);
  opacity: 0.24;
  transform-origin: left center;
  pointer-events: none;
  will-change: transform;
}
.mf-slider-edge {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 2px;
  background: var(--mc-effective-accent);
  pointer-events: none;
}
.mf-slider-mod-range {
  position: absolute;
  bottom: 1px;
  height: 2.5px;
  border-radius: 2px;
  opacity: 0.34;
  pointer-events: none;
}
.mf-slider-mod-live {
  position: absolute;
  bottom: 1px;
  height: 2.5px;
  border-radius: 2px;
  pointer-events: none;
}
.mf-slider-mod-live-r {
  position: absolute;
  bottom: 4px;
  height: 2px;
  border-radius: 2px;
  pointer-events: none;
}
.mf-slider-content {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  width: 100%;
  padding: 0 6px;
  pointer-events: none;
}
.mf-slider-label {
  font-size: var(--mf-type-label, 10.5px);
  color: var(--mc-ink);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.mf-slider-value {
  font-family: var(--mf-mono);
  font-size: var(--mf-type-value, 10.5px);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  color: var(--mc-ink);
  white-space: nowrap;
}

/* ── Pie Dial (inline SVG) ──────────────────────────────────────────────── */
.mf-pie-dial {
  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: ns-resize;
  touch-action: none;
  outline: none;
}
.mf-pie-dial-svg {
  display: block;
  width: 100%;
  height: 100%;
  overflow: visible;
}

/* ── Fader (pure DOM + GPU transforms) ──────────────────────────────────── */
.mf-fader,
.mf-fader-rail {
  position: relative;
  display: inline-flex;
  flex-direction: column;
  align-items: center;
  gap: 4px;
  padding: 6px 4px;
  border-radius: var(--mf-radius-well, 3px);
  border: 1px solid var(--mc-border);
  background: var(--mc-track);
  color: var(--mc-ink);
  cursor: ns-resize;
  touch-action: none;
  outline: none;
}
.mf-fader.is-disabled,
.mf-fader-rail.is-disabled {
  opacity: 0.45;
  cursor: default;
}
.mf-fader-body {
  position: relative;
  flex: 1 1 auto;
  width: 100%;
  min-height: 48px;
  display: flex;
  align-items: stretch;
  justify-content: center;
  pointer-events: none;
}
.mf-fader-groove {
  position: relative;
  width: 6px;
  height: 100%;
  border-radius: 3px;
  background: var(--mf-bg, var(--mf-surface-well));
  border: 1px solid var(--mc-border);
}
.mf-fader-fill {
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  border-radius: 2px;
  background: var(--mc-effective-accent);
  opacity: 0.45;
}
.mf-fader-thumb {
  position: absolute;
  left: 50%;
  width: 24px;
  height: 12px;
  margin-left: -12px;
  margin-top: -6px;
  border-radius: 2px;
  border: 1px solid var(--mc-border-strong);
  background: var(--mc-bg);
  box-shadow: 0 1px 3px var(--mf-shadow, rgba(0, 0, 0, 0.4));
}
.mf-fader-thumb::after {
  content: '';
  position: absolute;
  left: 3px;
  right: 3px;
  top: 50%;
  height: 2px;
  margin-top: -1px;
  border-radius: 1px;
  background: var(--mc-effective-accent);
}
.mf-fader-meter {
  position: absolute;
  right: 4px;
  top: 2px;
  bottom: 2px;
  width: 8px;
  display: flex;
  gap: 1px;
}
.mf-fader-meter-ch {
  position: relative;
  flex: 1 1 0;
  background: var(--mf-surface-well, var(--mf-bg));
  border-radius: 1px;
  overflow: hidden;
}
.mf-fader-meter-bar {
  position: absolute;
  inset: 0;
  transform-origin: bottom center;
  background: linear-gradient(to top, var(--mf-meter-low) 0%, var(--mf-meter-mid) 72%, var(--mf-meter-hot) 95%);
}
.mf-fader-label,
.mf-fader-value {
  font-size: var(--mf-type-caption, 9.5px);
  line-height: 1.1;
  white-space: nowrap;
  pointer-events: none;
}
.mf-fader-label {
  color: var(--mc-muted);
}
.mf-fader-value {
  font-family: var(--mf-mono);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  color: var(--mc-ink);
}

/* ── Toggle, Button, Segmented, Radio, NumberBox, Meter ─────────────────── */
.mf-toggle,
.mf-widget.mf-toggle {
  position: relative;
  display: inline-flex;
  width: auto;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-height: var(--mf-control-h, 24px);
  padding: 0 8px;
  border-radius: var(--mf-radius-control, 2px);
  border: 1px solid var(--mc-border);
  background: var(--mc-bg);
  color: var(--mc-ink);
  font-size: var(--mf-type-label, 10.5px);
  cursor: pointer;
  outline: none;
}
.mf-toggle.is-on.is-style-fill {
  background: var(--mc-effective-accent);
  border-color: var(--mc-effective-accent);
  color: var(--mc-effective-ink);
}
.mf-toggle-led {
  width: 7px;
  height: 7px;
  border-radius: 999px;
  background: var(--mc-border-strong);
  flex: 0 0 auto;
}
.mf-toggle.is-on .mf-toggle-led {
  background: var(--mc-effective-accent);
  box-shadow: 0 0 6px var(--mc-effective-accent);
}
.mf-toggle-track {
  position: relative;
  width: 26px;
  height: 14px;
  border-radius: 999px;
  background: var(--mc-track);
  border: 1px solid var(--mc-border);
  flex: 0 0 auto;
}
.mf-toggle.is-on .mf-toggle-track {
  background: var(--mc-effective-accent);
  border-color: var(--mc-effective-accent);
}
.mf-toggle-knob {
  position: absolute;
  top: 1px;
  left: 1px;
  width: 10px;
  height: 10px;
  border-radius: 999px;
  background: var(--mc-ink);
  transition: transform 90ms ease;
}
.mf-toggle.is-on .mf-toggle-knob {
  transform: translateX(12px);
  background: var(--mc-effective-ink);
}

.mf-button,
.mf-widget.mf-button {
  position: relative;
  display: inline-flex;
  width: auto;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-height: var(--mf-control-h, 24px);
  padding: 0 10px;
  border-radius: var(--mf-radius-control, 2px);
  border: 1px solid var(--mc-border);
  background: var(--mc-bg);
  color: var(--mc-ink);
  font-size: var(--mf-type-label, 11px);
  font-weight: 600;
  cursor: pointer;
  outline: none;
}
.mf-button:hover {
  border-color: var(--mc-effective-accent);
  background: var(--mc-bg-hover);
}
.mf-button.is-pressed {
  background: var(--mc-effective-accent);
  border-color: var(--mc-effective-accent);
  color: var(--mc-effective-ink);
}

.mf-segmented {
  display: inline-flex;
  align-items: stretch;
  min-height: var(--mf-control-h, 24px);
  border-radius: var(--mf-radius-control, 2px);
  border: 1px solid var(--mc-border);
  background: var(--mc-track);
  overflow: hidden;
  outline: none;
}
.mf-segmented-item {
  flex: 1 1 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0 8px;
  border: 0;
  border-right: 1px solid var(--mc-border);
  background: transparent;
  color: var(--mc-muted);
  font-family: inherit;
  font-size: var(--mf-type-label, 10.5px);
  font-weight: 500;
  cursor: pointer;
  white-space: nowrap;
}
.mf-segmented-item:last-child {
  border-right: 0;
}
.mf-segmented-item.is-selected {
  background: var(--mc-effective-accent);
  color: var(--mc-effective-ink);
  font-weight: 600;
}

.mf-radio {
  display: inline-flex;
  flex-direction: column;
  gap: 4px;
  outline: none;
}
.mf-radio.is-horizontal {
  flex-direction: row;
  align-items: center;
  gap: 10px;
}
.mf-radio-item {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 2px 4px;
  border: 0;
  background: transparent;
  color: var(--mc-ink);
  font-family: inherit;
  font-size: var(--mf-type-label, 11px);
  cursor: pointer;
}
.mf-radio-dot {
  width: 12px;
  height: 12px;
  border-radius: 999px;
  border: 1.5px solid var(--mc-border-strong);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 auto;
}
.mf-radio-item.is-selected .mf-radio-dot {
  border-color: var(--mc-effective-accent);
}
.mf-radio-item.is-selected .mf-radio-dot::after {
  content: '';
  width: 6px;
  height: 6px;
  border-radius: 999px;
  background: var(--mc-effective-accent);
}

.mf-numberbox {
  position: relative;
  display: inline-flex;
  align-items: stretch;
  min-height: var(--mf-control-h, 24px);
  border-radius: var(--mf-radius-control, 2px);
  border: 1px solid var(--mc-border);
  background: var(--mc-bg);
  color: var(--mc-ink);
  overflow: hidden;
  outline: none;
}
.mf-numberbox-step {
  flex: 0 0 22px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: 0;
  background: transparent;
  color: var(--mc-muted);
  font-family: var(--mf-mono);
  font-size: 12px;
  cursor: pointer;
}
.mf-numberbox-step:hover {
  background: var(--mc-bg-hover);
  color: var(--mc-ink);
}
.mf-numberbox-display {
  flex: 1 1 auto;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 4px;
  padding: 0 6px;
  cursor: ns-resize;
  font-family: var(--mf-mono);
  font-size: var(--mf-type-value, 11px);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.mf-numberbox-input {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  border: 0;
  background: var(--mf-surface-well, var(--mf-bg));
  color: var(--mc-ink);
  font-family: var(--mf-mono);
  font-size: var(--mf-type-value, 11px);
  text-align: center;
  outline: none;
}

.mf-meter {
  position: relative;
  display: inline-block;
  border-radius: var(--mf-radius-control, 2px);
  border: 1px solid var(--mc-border);
  background: var(--mc-track);
  overflow: hidden;
}
.mf-meter-fill {
  position: absolute;
  inset: 0;
  background: var(--mc-effective-accent);
  will-change: transform;
}
.mf-meter-peak {
  position: absolute;
  background: var(--mf-meter-hot, var(--mf-err));
  pointer-events: none;
}

@media (prefers-reduced-motion: reduce) {
  .mf-dropdown,
  .mf-dropdown-chevron,
  .mf-toggle-knob {
    transition: none !important;
  }
}
`;

/** Lazily inject the shared DOM+SVG standard controls stylesheet once per Document. */
export function ensureDomControlStyles(doc = globalThis.document) {
  if (!doc || typeof doc.createElement !== 'function') return;
  if (typeof doc.getElementById === 'function' && doc.getElementById(DOM_CONTROLS_STYLE_ID)) return;
  const host = doc.head ?? doc.documentElement ?? doc.body;
  if (!host) return;
  const style = doc.createElement('style');
  style.id = DOM_CONTROLS_STYLE_ID;
  style.textContent = DOM_CONTROLS_CSS;
  if (typeof host.appendChild === 'function') host.appendChild(style);
  else host.append?.(style);
}

/**
 * Shared lazy-mounted pure-DOM `role="listbox"` popup used by `mountDropdown`.
 * Mounts onto `host` ONLY while open — zero permanent hidden overlays or canvases.
 */
export function createDomListbox({
  doc = globalThis.document,
  host,
  anchor,
  listboxId,
  ariaLabel,
  maxVisibleRows = 10,
  itemHeight = 24,
  getOptions,
  getSelected,
  onSelect,
  onClose,
}) {
  let open = false;
  let hoveredIdx = -1;
  let overlayEl = null;
  let optionEls = [];

  const win = doc?.defaultView ?? globalThis.window ?? globalThis;

  function positionOverlay() {
    if (!overlayEl || !anchor) return;
    const options = getOptions();
    const visibleRows = Math.max(1, Math.min(options.length || 1, maxVisibleRows));
    const listH = visibleRows * itemHeight + 8;
    const rect =
      typeof anchor.getBoundingClientRect === 'function'
        ? anchor.getBoundingClientRect()
        : { left: 0, top: 0, bottom: 24, width: 160, height: 24 };
    const vw = Number(win?.innerWidth) || 1280;
    const vh = Number(win?.innerHeight) || 720;
    const width = Math.max(120, Math.round(rect.width || 160));
    const spaceBelow = vh - (rect.bottom ?? 24) - 6;
    const flipUp = spaceBelow < listH && (rect.top ?? 0) > spaceBelow;
    const top = flipUp
      ? Math.max(6, Math.round((rect.top ?? 24) - Math.min(listH, (rect.top ?? 24) - 6) - 2))
      : Math.round((rect.bottom ?? 24) + 2);
    const left = Math.max(6, Math.min(Math.round(rect.left ?? 0), Math.max(6, vw - width - 6)));
    overlayEl.style.left = `${left}px`;
    overlayEl.style.top = `${top}px`;
    overlayEl.style.width = `${width}px`;
    overlayEl.style.maxHeight = `${listH}px`;
  }

  function updateHighlight() {
    const sel = getSelected();
    for (let i = 0; i < optionEls.length; i++) {
      const btn = optionEls[i];
      const isSelected = i === sel;
      const isHovered = i === hoveredIdx;
      btn.classList?.toggle?.('is-selected', isSelected);
      btn.classList?.toggle?.('is-hovered', isHovered);
      btn.setAttribute?.('aria-selected', isSelected ? 'true' : 'false');
    }
    if (hoveredIdx >= 0 && optionEls[hoveredIdx]) {
      anchor?.setAttribute?.('aria-activedescendant', optionEls[hoveredIdx].id);
    } else if (sel >= 0 && optionEls[sel]) {
      anchor?.setAttribute?.('aria-activedescendant', optionEls[sel].id);
    } else {
      anchor?.removeAttribute?.('aria-activedescendant');
    }
  }

  function onDocPointerDown(ev) {
    if (!open) return;
    const target = ev?.target;
    if (anchor?.contains?.(target) || overlayEl?.contains?.(target)) return;
    close();
  }

  function onWinResizeOrScroll() {
    if (open) positionOverlay();
  }

  function openMenu() {
    if (open) return;
    const options = getOptions();
    if (!options.length) return;
    ensureDomControlStyles(doc);
    open = true;
    hoveredIdx = getSelected();

    overlayEl = doc.createElement('div');
    overlayEl.id = listboxId;
    overlayEl.className = 'mf-dropdown-overlay';
    overlayEl.tabIndex = -1;
    overlayEl.setAttribute('role', 'listbox');
    overlayEl.setAttribute('aria-label', ariaLabel);
    overlayEl.setAttribute('data-mf-surface', 'floating');
    const pal = findClosestPaletteAttr(anchor);
    if (pal) overlayEl.setAttribute('data-mf-palette', pal);
    const inlineAccent = anchor?.style?.getPropertyValue?.('--mc-accent');
    if (inlineAccent) overlayEl.style.setProperty('--mc-accent', inlineAccent);

    optionEls = [];
    for (let i = 0; i < options.length; i++) {
      const opt = options[i];
      const btn = doc.createElement('button');
      btn.type = 'button';
      btn.id = `${listboxId}-opt-${i}`;
      btn.className = 'mf-dropdown-option';
      if (opt.disabled) btn.classList?.add?.('is-disabled');
      btn.setAttribute('role', 'option');
      btn.setAttribute('aria-disabled', opt.disabled ? 'true' : 'false');
      btn.textContent = opt.label;
      btn.addEventListener('pointerenter', () => {
        if (opt.disabled) return;
        hoveredIdx = i;
        updateHighlight();
      });
      btn.addEventListener('click', (ev) => {
        ev?.stopPropagation?.();
        if (opt.disabled) return;
        onSelect(i);
        close();
        if (doc?.activeElement === anchor) anchor?.blur?.();
      });
      if (typeof overlayEl.appendChild === 'function') overlayEl.appendChild(btn);
      else overlayEl.append?.(btn);
      optionEls.push(btn);
    }

    const portalHost = host ?? doc.body ?? anchor?.parentElement;
    if (typeof portalHost?.appendChild === 'function') portalHost.appendChild(overlayEl);
    else portalHost?.append?.(overlayEl);
    positionOverlay();
    updateHighlight();
    anchor?.setAttribute?.('aria-expanded', 'true');
    doc?.addEventListener?.('pointerdown', onDocPointerDown, true);
    win?.addEventListener?.('resize', onWinResizeOrScroll);
    win?.addEventListener?.('scroll', onWinResizeOrScroll, true);
  }

  function close() {
    if (!open) return;
    open = false;
    hoveredIdx = -1;
    doc?.removeEventListener?.('pointerdown', onDocPointerDown, true);
    win?.removeEventListener?.('resize', onWinResizeOrScroll);
    win?.removeEventListener?.('scroll', onWinResizeOrScroll, true);
    overlayEl?.remove?.();
    overlayEl = null;
    optionEls = [];
    anchor?.setAttribute?.('aria-expanded', 'false');
    anchor?.removeAttribute?.('aria-activedescendant');
    onClose?.();
  }

  function moveHover(delta) {
    const options = getOptions();
    if (!options.length) return;
    let idx = hoveredIdx >= 0 ? hoveredIdx : getSelected();
    for (let step = 0; step < options.length; step++) {
      idx = (idx + delta + options.length) % options.length;
      if (!options[idx].disabled) {
        hoveredIdx = idx;
        updateHighlight();
        optionEls[idx]?.scrollIntoView?.({ block: 'nearest' });
        return;
      }
    }
  }

  function commitHovered() {
    const options = getOptions();
    if (hoveredIdx >= 0 && hoveredIdx < options.length && !options[hoveredIdx].disabled) {
      onSelect(hoveredIdx);
    }
    close();
  }

  return {
    isOpen: () => open,
    open: openMenu,
    close,
    moveHover,
    commitHovered,
    refresh() {
      if (!open) return;
      close();
      openMenu();
    },
    destroy: close,
  };
}
