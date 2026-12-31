// @ts-self-types="./value-controls.d.ts"
// PC-054: Three non-knob parameter controls for @shamanicarts/manifold/ui:
// - mountValueCell    : Rounded numeric value box with label lip, drag/type-in, & PC-017 mod bar
// - mountStepSelector : Compact ‹ Choice › stepper + themed viewport-clamped dropdown (no native <select>)
// - mountReadoutField : Large typographic tabular readout with optional dual-unit pair mode (e.g. SEMI / CENT)
//
// Zero external dependencies. Styles are injected lazily once per Document using pure --mf-* tokens.

import { blurAfterPointerActivation, focusWithoutRing, getSharedAnnouncer } from './a11y.js';
import {
  modRangeEqual,
  modStateEqual,
  parseModulationInput,
  parseModulationRange,
  resolveLiveModulation,
} from './modulation-visuals.js';
import { finishMount, onThemeChange } from './theme.js';
import { enableTouchSurface } from './touch-drag.js';
import { createWheelController, parseSmartUnitValue } from './wheel-control.js';
import { formatControlValue } from './widgets.js';

const STYLE_ID = 'mf-value-controls-style';
const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

const VALUE_CONTROLS_CSS = `
/* ── Manifold PC-054 Value Controls (token-driven across all 28 themes) ───── */

[data-mf-surface='well'] {
  --vc-disabled-ink: var(--mf-well-ink-disabled, var(--mf-well-text-muted));
  --vc-disabled-bg: var(--mf-surface-well, var(--mf-surface-disabled, var(--mf-surface)));
}

[data-mf-surface='panel'],
[data-mf-surface='raised'],
[data-mf-surface='inset'],
[data-mf-surface='floating'] {
  --vc-disabled-ink: var(--mf-ink-disabled, var(--mf-text-muted));
  --vc-disabled-bg: var(--mf-surface-disabled, var(--mf-surface));
}

.mf-value-cell {
  --vc-accent: var(--mf-scope-accent, var(--mf-accent));
  --vc-mod: var(--mf-mod, var(--mf-accent-alt, var(--vc-accent)));
  position: relative;
  display: inline-flex;
  flex-direction: column;
  align-items: stretch;
  gap: 3px;
  min-width: 64px;
  font-family: var(--mf-font);
  user-select: none;
  -webkit-user-select: none;
  box-sizing: border-box;
}

.mf-value-cell.is-disabled {
  color: var(--vc-disabled-ink, var(--mf-ink-disabled, var(--mf-text-muted)));
  pointer-events: none;
}

.mf-value-cell.is-disabled .mf-vc-box {
  background: var(--vc-disabled-bg, var(--mf-surface-disabled, var(--mf-surface)));
  border-color: var(--mf-border);
  color: var(--vc-disabled-ink, var(--mf-ink-disabled, var(--mf-text-muted)));
  cursor: default;
}

.mf-value-cell.is-disabled .mf-vc-label {
  color: var(--vc-disabled-ink, var(--mf-ink-disabled, var(--mf-text-muted)));
}

.mf-vc-box {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: var(--mf-control-h, 24px);
  padding: 2px 8px 4px;
  border-radius: var(--mf-radius-control, 4px);
  border: 1px solid var(--mf-border);
  background: var(--mf-surface-well, var(--mf-control));
  color: var(--mf-well-text, var(--mf-ink, var(--mf-text)));
  cursor: ns-resize;
  outline: none;
  overflow: hidden;
  transition:
    border-color 90ms ease,
    background-color 90ms ease,
    box-shadow 90ms ease;
}

.mf-vc-box:hover:not(.is-disabled) {
  border-color: var(--mf-border-strong);
}

:root[data-mf-focus-modality='keyboard'] .mf-vc-box:focus-visible {
  border-color: var(--vc-accent);
  box-shadow: 0 0 0 2px var(--mf-focus);
}

.mf-vc-box.is-dragging,
.mf-vc-box.is-editing {
  border-color: var(--vc-accent);
}

.mf-vc-value {
  font-family: var(--mf-mono);
  font-size: var(--mf-type-value, 12px);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  line-height: 1.2;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  color: inherit;
  pointer-events: none;
}

.mf-vc-box.is-dragging .mf-vc-value {
  color: var(--mf-well-accent, var(--vc-accent));
}

.mf-vc-box.is-editing .mf-vc-value {
  visibility: hidden;
}

.mf-vc-input {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  margin: 0;
  padding: 0 6px;
  border: none;
  background: var(--mf-surface-well, var(--mf-control));
  color: var(--mf-well-text, var(--mf-ink, var(--mf-text)));
  font-family: var(--mf-mono);
  font-size: var(--mf-type-value, 12px);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  text-align: center;
  outline: none;
  box-sizing: border-box;
  user-select: text;
  -webkit-user-select: text;
}

.mf-vc-label {
  display: block;
  padding: 0 3px;
  font-family: var(--mf-font);
  font-size: var(--mf-type-label, 10px);
  font-weight: 600;
  letter-spacing: 0.06em;
  text-transform: uppercase;
  text-align: center;
  line-height: 1.15;
  color: var(--mf-text-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.mf-vc-mod-track,
.mf-rf-mod-track {
  position: relative;
  width: 100%;
  height: 3px;
  border-radius: 999px;
  background: color-mix(in srgb, var(--mf-border-strong) 40%, transparent);
  overflow: hidden;
  pointer-events: none;
}

.mf-vc-box > .mf-vc-mod-track {
  position: absolute;
  left: 3px;
  right: 3px;
  bottom: 2px;
  width: auto;
  height: 2.5px;
  opacity: 0;
  transition: opacity 90ms ease;
}

.mf-value-cell[data-mod-active='true'] .mf-vc-box > .mf-vc-mod-track {
  opacity: 1;
}

.mf-vc-mod-range,
.mf-rf-mod-range {
  position: absolute;
  top: 0;
  bottom: 0;
  border-radius: 999px;
  background: var(--vc-mod-range-color, var(--vc-mod));
  opacity: 0.36;
}

.mf-vc-mod-live,
.mf-rf-mod-live {
  position: absolute;
  top: 0;
  bottom: 0;
  min-width: 2px;
  border-radius: 999px;
  background: var(--vc-mod-live-color, var(--vc-mod));
}

.mf-vc-mod-dots,
.mf-rf-mod-dots {
  position: absolute;
  top: 2px;
  right: 3px;
  display: flex;
  gap: 2px;
  pointer-events: none;
  z-index: 2;
}

.mf-vc-mod-dot {
  width: 4px;
  height: 4px;
  border-radius: 50%;
  background: var(--vc-mod);
}

.mf-vc-mod-dot.is-bypassed {
  opacity: 0.32;
}

/* ── StepSelector (‹ Choice › + floating themed listbox) ──────────────────── */

.mf-step-selector {
  --vc-accent: var(--mf-scope-accent, var(--mf-accent));
  position: relative;
  display: inline-flex;
  flex-direction: column;
  align-items: stretch;
  gap: 3px;
  min-width: 0;
  width: 100%;
  container-type: inline-size;
  font-family: var(--mf-font);
  user-select: none;
  -webkit-user-select: none;
  box-sizing: border-box;
}

.mf-step-selector.is-disabled {
  color: var(--vc-disabled-ink, var(--mf-ink-disabled, var(--mf-text-muted)));
  pointer-events: none;
}

.mf-step-selector.is-disabled .mf-ss-row {
  background: var(--vc-disabled-bg, var(--mf-surface-disabled, var(--mf-surface)));
  border-color: var(--mf-border);
}

.mf-step-selector.is-disabled .mf-ss-btn,
.mf-step-selector.is-disabled .mf-ss-trigger {
  background: var(--vc-disabled-bg, var(--mf-surface-disabled, var(--mf-surface)));
  color: var(--vc-disabled-ink, var(--mf-ink-disabled, var(--mf-text-muted)));
  cursor: default;
}

.mf-step-selector.is-disabled .mf-ss-caret,
.mf-step-selector.is-disabled .mf-ss-label {
  color: var(--vc-disabled-ink, var(--mf-ink-disabled, var(--mf-text-muted)));
}

.mf-ss-row {
  display: flex;
  align-items: stretch;
  min-height: var(--mf-control-h, 24px);
  border-radius: var(--mf-radius-control, 4px);
  border: 1px solid var(--mf-border);
  background: var(--mf-surface-well, var(--mf-control));
  overflow: hidden;
  transition:
    border-color 90ms ease,
    box-shadow 90ms ease;
}

.mf-step-selector:not(.is-disabled) .mf-ss-row:hover {
  border-color: var(--mf-border-strong);
}

.mf-step-selector.is-open .mf-ss-row {
  border-color: var(--vc-accent);
}

.mf-ss-btn {
  appearance: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 22px;
  flex-shrink: 0;
  width: 22px;
  margin: 0;
  padding: 0;
  border: none;
  background: var(--mf-control);
  color: var(--mf-ink, var(--mf-text-muted));
  font-family: var(--mf-font);
  font-size: 13px;
  font-weight: 600;
  line-height: 1;
  cursor: pointer;
  outline: none;
  transition:
    background-color 80ms ease,
    color 80ms ease;
}

.mf-ss-btn:hover:not(:disabled) {
  background: var(--mf-control-hover);
  color: var(--mf-ink, var(--mf-text));
}

.mf-ss-btn:active:not(:disabled) {
  background: var(--mf-control-active);
}

.mf-ss-btn:disabled {
  background: var(--vc-disabled-bg, var(--mf-surface-disabled, var(--mf-surface)));
  color: var(--vc-disabled-ink, var(--mf-ink-disabled, var(--mf-text-muted)));
  cursor: default;
}

.mf-ss-prev {
  border-right: 1px solid var(--mf-border);
}

.mf-ss-next {
  border-left: 1px solid var(--mf-border);
}

@container (max-width: 82px) {
  .mf-ss-btn {
    display: none;
  }
}

.mf-ss-trigger {
  appearance: none;
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  margin: 0;
  padding: 0 7px;
  border: none;
  background: var(--mf-surface-well, var(--mf-control));
  color: var(--mf-well-text, var(--mf-ink, var(--mf-text)));
  font-family: var(--mf-font);
  font-size: var(--mf-type-value, 11.5px);
  font-weight: 600;
  line-height: 1.2;
  cursor: pointer;
  outline: none;
}

:root[data-mf-focus-modality='keyboard'] .mf-ss-trigger:focus-visible,
:root[data-mf-focus-modality='keyboard'] .mf-ss-btn:focus-visible {
  box-shadow: inset 0 0 0 2px var(--mf-focus);
}

.mf-ss-value {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: inherit;
}

.mf-ss-caret {
  flex: 0 0 auto;
  font-size: 9px;
  color: var(--mf-well-text-muted, var(--mf-text-muted));
}

.mf-step-selector.is-open .mf-ss-caret {
  color: var(--mf-well-accent, var(--vc-accent));
}

.mf-ss-label {
  display: block;
  padding: 0 3px;
  font-family: var(--mf-font);
  font-size: var(--mf-type-label, 10px);
  font-weight: 600;
  letter-spacing: 0.06em;
  text-transform: uppercase;
  text-align: center;
  line-height: 1.15;
  color: var(--mf-text-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.mf-ss-menu {
  --vc-accent: var(--mf-scope-accent, var(--mf-accent));
  position: fixed;
  z-index: 9999;
  display: flex;
  flex-direction: column;
  gap: 1px;
  padding: 3px;
  max-height: 240px;
  overflow-y: auto;
  border-radius: var(--mf-radius-control, 4px);
  border: 1px solid var(--mf-border-strong);
  background: var(--mf-surface-elevated, var(--mf-surface));
  color: var(--mf-ink, var(--mf-text));
  box-shadow: 0 10px 26px var(--mf-shadow-lg, var(--mf-shadow));
  font-family: var(--mf-font);
  font-size: var(--mf-type-value, 11.5px);
  outline: none;
  box-sizing: border-box;
  user-select: none;
  -webkit-user-select: none;
}

.mf-ss-menu[hidden] {
  display: none;
}

.mf-ss-option {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-height: 24px;
  padding: 3px 8px;
  border-radius: var(--mf-radius-control, 3px);
  color: var(--mf-ink, var(--mf-text));
  cursor: pointer;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.mf-ss-option.is-highlighted:not(.is-disabled):not(.is-selected) {
  background: var(--mf-control-hover);
}

.mf-ss-option.is-selected,
.mf-ss-option.is-selected.is-highlighted:not(.is-disabled) {
  background: var(--vc-accent);
  color: var(--mf-scope-accent-ink, var(--mf-accent-ink));
  font-weight: 600;
}

.mf-ss-option.is-selected.is-highlighted:not(.is-disabled) {
  filter: brightness(1.06);
}

.mf-ss-option.is-disabled {
  color: var(--vc-disabled-ink, var(--mf-ink-disabled, var(--mf-text-muted)));
  cursor: not-allowed;
}

.mf-ss-option-check {
  flex: 0 0 auto;
  font-size: 10px;
  opacity: 0;
}

.mf-ss-option.is-selected .mf-ss-option-check {
  opacity: 1;
}

/* ── ReadoutField (large typographic tabular readout + optional dual-unit) ── */

.mf-readout-field {
  --vc-accent: var(--mf-scope-accent, var(--mf-accent));
  --vc-mod: var(--mf-mod, var(--mf-accent-alt, var(--vc-accent)));
  position: relative;
  display: inline-flex;
  flex-direction: column;
  align-items: stretch;
  gap: 4px;
  min-width: 72px;
  padding: 5px 8px 6px;
  border-radius: var(--mf-radius-control, 4px);
  border: 1px solid var(--mf-border-subtle, var(--mf-border));
  background: var(--mf-surface-well, var(--mf-control));
  color: var(--mf-well-text, var(--mf-ink, var(--mf-text)));
  font-family: var(--mf-font);
  user-select: none;
  -webkit-user-select: none;
  box-sizing: border-box;
  transition:
    border-color 90ms ease,
    box-shadow 90ms ease;
}

.mf-readout-field:hover:not(.is-disabled) {
  border-color: var(--mf-border-strong);
}

.mf-readout-field.is-dragging {
  border-color: var(--vc-accent);
}

.mf-readout-field.is-disabled {
  background: var(--vc-disabled-bg, var(--mf-surface-disabled, var(--mf-surface)));
  border-color: var(--mf-border);
  color: var(--vc-disabled-ink, var(--mf-ink-disabled, var(--mf-text-muted)));
  pointer-events: none;
}

.mf-readout-field.is-disabled .mf-rf-segment {
  cursor: default;
}

.mf-readout-field.is-disabled .mf-rf-group-label,
.mf-readout-field.is-disabled .mf-rf-value,
.mf-readout-field.is-disabled .mf-rf-segment.mf-rf-secondary .mf-rf-value,
.mf-readout-field.is-disabled .mf-rf-label {
  color: var(--vc-disabled-ink, var(--mf-ink-disabled, var(--mf-text-muted)));
}

.mf-rf-group-label {
  font-family: var(--mf-font);
  font-size: var(--mf-type-label, 10px);
  font-weight: 600;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  text-align: center;
  line-height: 1.1;
  color: var(--mf-well-text-muted, var(--mf-text-muted));
}

.mf-rf-pair {
  display: flex;
  align-items: stretch;
  justify-content: center;
  gap: 6px;
  min-width: 0;
}

.mf-rf-segment {
  position: relative;
  flex: 1 1 0;
  min-width: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 2px;
  padding: 1px 4px;
  border-radius: var(--mf-radius-well, 3px);
  cursor: ns-resize;
  outline: none;
}

:root[data-mf-focus-modality='keyboard'] .mf-rf-segment:focus-visible {
  box-shadow: 0 0 0 2px var(--mf-focus);
}

.mf-rf-value {
  font-family: var(--mf-mono);
  font-size: var(--mf-type-readout, 18px);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.02em;
  line-height: 1.1;
  white-space: nowrap;
  color: var(--mf-well-text, var(--mf-ink, var(--mf-text)));
  pointer-events: none;
}

.mf-rf-segment.mf-rf-secondary .mf-rf-value {
  color: var(--mf-well-text-muted, var(--mf-text-muted));
}

.mf-rf-segment.is-dragging .mf-rf-value,
.mf-rf-segment.mf-rf-secondary.is-dragging .mf-rf-value {
  color: var(--mf-well-accent, var(--vc-accent));
}

.mf-rf-segment.is-editing .mf-rf-value {
  visibility: hidden;
}

.mf-rf-label {
  font-family: var(--mf-font);
  font-size: var(--mf-type-label, 10px);
  font-weight: 600;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  line-height: 1.1;
  color: var(--mf-well-text-muted, var(--mf-text-muted));
  white-space: nowrap;
  pointer-events: none;
}

.mf-rf-sep {
  flex: 0 0 1px;
  width: 1px;
  margin: 2px 0;
  background: var(--mf-border);
  align-self: stretch;
}

.mf-rf-input {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  width: 100%;
  height: calc(var(--mf-type-readout, 18px) + 6px);
  margin: 0;
  padding: 0 4px;
  border: 1px solid var(--vc-accent);
  border-radius: var(--mf-radius-well, 3px);
  background: var(--mf-surface-well, var(--mf-control));
  color: var(--mf-well-text, var(--mf-ink, var(--mf-text)));
  font-family: var(--mf-mono);
  font-size: var(--mf-type-readout, 18px);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  text-align: center;
  outline: none;
  box-sizing: border-box;
  user-select: text;
  -webkit-user-select: text;
}

.mf-readout-field > .mf-rf-mod-track {
  margin-top: 1px;
  opacity: 0.28;
  transition: opacity 90ms ease;
}

.mf-readout-field[data-mod-active='true'] > .mf-rf-mod-track {
  opacity: 1;
}
`;

// ── DOM & Style Utilities ────────────────────────────────────────────────────

function getDoc(el) {
  return el?.ownerDocument ?? globalThis.document ?? null;
}

function getWin(doc) {
  return doc?.defaultView ?? globalThis.window ?? globalThis;
}

function appendNode(parent, child) {
  if (!parent || !child) return;
  if (typeof parent.appendChild === 'function') {
    parent.appendChild(child);
  } else if (typeof parent.append === 'function') {
    parent.append(child);
  }
}

function removeNode(node) {
  if (!node) return;
  if (typeof node.remove === 'function') {
    node.remove();
  } else if (node.parentElement && typeof node.parentElement.removeChild === 'function') {
    node.parentElement.removeChild(node);
  }
}

function toggleClass(el, name, active) {
  if (!el?.classList) return;
  if (active) el.classList.add?.(name);
  else el.classList.remove?.(name);
}

function ensureValueControlsStyles(doc) {
  if (!doc || typeof doc.createElement !== 'function') return null;
  if (typeof doc.getElementById === 'function') {
    const existing = doc.getElementById(STYLE_ID);
    if (existing) return existing;
  }
  const style = doc.createElement('style');
  style.id = STYLE_ID;
  style.textContent = VALUE_CONTROLS_CSS;
  const host = doc.head ?? doc.documentElement ?? doc.body;
  appendNode(host, style);
  return style;
}

function applyScopeAttributes(el, opts) {
  if (!el) return;
  if (typeof opts.surface === 'string' && opts.surface.trim()) {
    el.setAttribute?.('data-mf-surface', opts.surface.trim());
  }
  if (typeof opts.palette === 'string' && opts.palette.trim()) {
    const key = opts.palette.trim();
    el.setAttribute?.('data-mf-palette', key);
    el.style?.setProperty?.(
      '--vc-accent',
      {
        blue: 'var(--mf-palette-blue)',
        cyan: 'var(--mf-palette-cyan)',
        violet: 'var(--mf-palette-violet)',
        pink: 'var(--mf-palette-pink)',
        amber: 'var(--mf-palette-amber)',
        green: 'var(--mf-palette-green)',
        red: 'var(--mf-palette-red)',
      }[key] ?? 'var(--mf-scope-accent, var(--mf-accent))',
    );
  }
  const colour = opts.colour ?? opts.color ?? opts.accent;
  if (typeof colour === 'string' && colour.trim()) {
    el.style?.setProperty?.('--vc-accent', colour.trim());
  }
}

function copyThemeScopeAttributes(fromEl, toEl) {
  if (!fromEl || !toEl) return;
  const attrs = ['data-mf-theme', 'data-mf-mode', 'data-mf-surface', 'data-mf-palette'];
  for (const attr of attrs) {
    let cur = fromEl;
    let found = null;
    while (cur) {
      const val = cur.getAttribute?.(attr);
      if (val) {
        found = val;
        break;
      }
      cur = cur.parentElement ?? null;
    }
    if (found) toEl.setAttribute?.(attr, found);
    else toEl.removeAttribute?.(attr);
  }
  const inlineAccent = fromEl.style?.getPropertyValue?.('--vc-accent');
  if (inlineAccent && inlineAccent.trim()) {
    toEl.style?.setProperty?.('--vc-accent', inlineAccent.trim());
  } else {
    toEl.style?.removeProperty?.('--vc-accent');
  }
}

// ── Numeric Scaling, Formatting, & Parsing ───────────────────────────────────

function createNumericScale(opts = {}) {
  const min = Number.isFinite(Number(opts.min)) ? Number(opts.min) : 0;
  const max = Number.isFinite(Number(opts.max)) ? Number(opts.max) : 1;
  const step = Number.isFinite(Number(opts.step)) && Number(opts.step) > 0 ? Number(opts.step) : 0;
  const scale = opts.scale === 'log' || opts.scale === 'exp' ? opts.scale : 'linear';
  const logarithmic = scale === 'log' && min > 0 && max > min;
  const exponential = scale === 'exp' && max > min;
  const unit = opts.unit ?? '';
  const signed = Boolean(opts.signed);
  const formatFn = typeof opts.format === 'function' ? opts.format : null;
  const parseFn = typeof opts.parse === 'function' ? opts.parse : null;

  const toNorm = (v) => {
    const num = Number(v);
    if (!Number.isFinite(num)) return 0;
    if (logarithmic) {
      return clamp(Math.log(Math.max(min, num) / min) / Math.log(max / min), 0, 1);
    }
    if (exponential) {
      return Math.sqrt(clamp((num - min) / Math.max(1e-9, max - min), 0, 1));
    }
    return clamp((num - min) / Math.max(1e-9, max - min), 0, 1);
  };

  const fromNorm = (t) => {
    const k = clamp(Number(t) || 0, 0, 1);
    if (logarithmic) return min * Math.pow(max / min, k);
    if (exponential) return min + k * k * (max - min);
    return min + k * (max - min);
  };

  const snapAndClamp = (raw) => {
    const num = Number(raw);
    if (!Number.isFinite(num)) return null;
    let out = num;
    if (step > 0) {
      out = Math.round((out - min) / step) * step + min;
      out = Number(out.toFixed(6));
    }
    return clamp(out, min, max);
  };

  const format = (v) => {
    if (formatFn) return String(formatFn(v));
    const base = formatControlValue(v, { min, max, discrete: step >= 1, unit });
    if (signed && v > 0 && !base.startsWith('+')) {
      return `+${base}`;
    }
    return base;
  };

  const formatEditable = (v) => {
    if (!Number.isFinite(v)) return '';
    if (step >= 1) return String(Math.round(v));
    return String(Number(v.toFixed(4)));
  };

  const parse = (rawText) => {
    const text = String(rawText ?? '').trim();
    if (!text) return Number.NaN;
    if (parseFn) {
      const custom = Number(parseFn(text));
      return Number.isFinite(custom) ? custom : Number.NaN;
    }
    const smart = parseSmartUnitValue(text, { unit, min: -Infinity, max: Infinity });
    if (smart !== null) return smart;
    const match = /^[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?/i.exec(text);
    if (!match) return Number.NaN;
    const n = Number.parseFloat(match[0]);
    return Number.isFinite(n) ? n : Number.NaN;
  };

  const stepValue = (current, dir, { shiftKey = false, altKey = false } = {}) => {
    if (logarithmic) {
      const normStep = altKey ? 0.002 : shiftKey ? 0.1 : 0.01;
      return snapAndClamp(fromNorm(clamp(toNorm(current) + dir * normStep, 0, 1)));
    }
    if (step > 0) {
      const mult = altKey ? (step >= 1 ? 1 : 0.2) : shiftKey ? 10 : 1;
      return snapAndClamp(current + dir * step * mult);
    }
    const span = max - min;
    const frac = altKey ? 0.002 : shiftKey ? 0.1 : 0.01;
    return snapAndClamp(current + dir * span * frac);
  };

  return {
    min,
    max,
    step,
    scale,
    logarithmic,
    exponential,
    unit,
    toNorm,
    fromNorm,
    snapAndClamp,
    format,
    formatEditable,
    parse,
    stepValue,
  };
}

// ── ParameterGesture Lifecycle Dispatcher ────────────────────────────────────

function createGestureLifecycle(opts = {}) {
  const gesture = opts.gesture ?? opts.parameterGesture ?? null;
  const path = opts.path ?? opts.paramPath ?? null;
  const onGestureStart =
    typeof opts.onGestureStart === 'function'
      ? opts.onGestureStart
      : typeof opts.onDragStart === 'function'
        ? opts.onDragStart
        : typeof opts.onBegin === 'function'
          ? opts.onBegin
          : null;
  const onChange = typeof opts.onChange === 'function' ? opts.onChange : null;
  const onCommit = typeof opts.onCommit === 'function' ? opts.onCommit : null;
  const onGestureEnd =
    typeof opts.onGestureEnd === 'function'
      ? opts.onGestureEnd
      : typeof opts.onDragEnd === 'function'
        ? opts.onDragEnd
        : typeof opts.onEnd === 'function'
          ? opts.onEnd
          : null;

  let active = false;
  let startValue = 0;
  let lastValue = 0;
  let changed = false;

  function begin(value) {
    if (active) return;
    active = true;
    startValue = value;
    lastValue = value;
    changed = false;
    onGestureStart?.(value);
    if (gesture) {
      if (typeof gesture.beginDrag === 'function') gesture.beginDrag(path ?? value, value);
      else if (typeof gesture.start === 'function') gesture.start(path ?? value, value);
      else if (typeof gesture.begin === 'function') gesture.begin(path ?? value, value);
    }
  }

  function change(value) {
    lastValue = value;
    if (value !== startValue) changed = true;
    onChange?.(value);
    if (gesture) {
      if (typeof gesture.set === 'function' && path) {
        Promise.resolve(gesture.set(path, value)).catch(() => {});
      } else if (typeof gesture.change === 'function') {
        gesture.change(value);
      }
    }
  }

  function end({ cancelled = false } = {}) {
    if (!active) return;
    active = false;
    const didChange = changed && lastValue !== startValue;
    const committed = !cancelled && didChange;
    if (committed) {
      onCommit?.(lastValue);
      if (gesture && typeof gesture.commit === 'function') {
        gesture.commit(lastValue, { path, from: startValue });
      }
    }
    const info = { committed, cancelled, changed: didChange, from: startValue };
    onGestureEnd?.(lastValue, info);
    if (gesture) {
      if (typeof gesture.end === 'function') gesture.end(path ?? lastValue, info);
    }
  }

  function emitAtomic(prevValue, nextValue) {
    if (nextValue === prevValue) return;
    begin(prevValue);
    change(nextValue);
    end({ cancelled: false });
  }

  return {
    isActive: () => active,
    getStartValue: () => startValue,
    begin,
    change,
    end,
    emitAtomic,
  };
}

// ── PC-017 Modulation Bar & Session Integration ──────────────────────────────

function createModulationController({
  rootEl,
  trackEl,
  rangeEl,
  liveEl,
  dotsEl,
  scale,
  getValue,
  opts,
  doc,
}) {
  const defaultModColour = opts.modColour ?? opts.modColor ?? null;
  const modSession = opts.modSession ?? null;
  const targetId =
    typeof opts.targetId === 'string' && opts.targetId.trim() ? opts.targetId.trim() : null;

  let explicitRange = Array.isArray(opts.modRange)
    ? parseModulationRange(
        toModNorm(opts.modRange[0]),
        toModNorm(opts.modRange[1]),
        opts.modRangeColour ?? opts.modRangeColor ?? defaultModColour,
      )
    : null;
  let sessionRange = null;
  let liveState =
    opts.effectiveValue !== undefined && opts.effectiveValue !== null
      ? parseModulationInput(
          { left: scale.toNorm(opts.effectiveValue), mode: 'effective' },
          defaultModColour,
          defaultModColour,
        )
      : parseModulationInput(opts.modDepth ?? 0, defaultModColour, defaultModColour);
  let sessionRoutes = [];
  let selectedSourceId = null;

  function toModNorm(val, forceNormalized = false) {
    if (val === null || val === undefined) return null;
    const n = Number(val);
    if (!Number.isFinite(n)) return null;
    if (forceNormalized) return clamp(n, 0, 1);
    const inDomain = n >= scale.min && n <= scale.max;
    const inUnit = n >= 0 && n <= 1;
    if (!inDomain && inUnit && (scale.min > 1 || scale.max < 0)) {
      return clamp(n, 0, 1);
    }
    return scale.toNorm(n);
  }

  function computeRouteRange(route, sourceMeta) {
    const baseNorm = scale.toNorm(getValue());
    const amt = Number(route.amount) || 0;
    const col = sourceMeta?.colour ?? sourceMeta?.color ?? defaultModColour;
    if (route.bipolar) {
      const half = Math.abs(amt);
      return parseModulationRange(clamp(baseNorm - half, 0, 1), clamp(baseNorm + half, 0, 1), col);
    }
    const endNorm = clamp(baseNorm + amt, 0, 1);
    return parseModulationRange(Math.min(baseNorm, endNorm), Math.max(baseNorm, endNorm), col);
  }

  function renderDots() {
    if (!dotsEl) return;
    dotsEl.replaceChildren?.();
    if (!sessionRoutes.length) {
      dotsEl.hidden = true;
      return;
    }
    dotsEl.hidden = false;
    const sources = modSession?.adapter?.getSources?.() ?? [];
    for (const route of sessionRoutes.slice(0, 3)) {
      const dot = doc.createElement('span');
      dot.className = 'mf-vc-mod-dot';
      if (route.enabled === false) toggleClass(dot, 'is-bypassed', true);
      const src = sources.find((s) => s.id === route.sourceId);
      const col = src?.colour ?? src?.color ?? null;
      if (col && dot.style) dot.style.background = col;
      appendNode(dotsEl, dot);
    }
  }

  function paint() {
    const activeRange = explicitRange ?? sessionRange;
    const baseNorm = scale.toNorm(getValue());
    const live = resolveLiveModulation(liveState, baseNorm);

    if (rangeEl) {
      if (activeRange) {
        rangeEl.hidden = false;
        const leftPct = (activeRange.min * 100).toFixed(2);
        const widthPct = Math.max(1.5, (activeRange.max - activeRange.min) * 100).toFixed(2);
        if (rangeEl.style) {
          rangeEl.style.left = `${leftPct}%`;
          rangeEl.style.width = `${widthPct}%`;
          if (activeRange.colour) {
            rangeEl.style.setProperty?.('--vc-mod-range-color', activeRange.colour);
          } else {
            rangeEl.style.removeProperty?.('--vc-mod-range-color');
          }
        }
      } else {
        rangeEl.hidden = true;
        if (rangeEl.style) {
          rangeEl.style.left = '0%';
          rangeEl.style.width = '0%';
        }
      }
    }

    if (liveEl) {
      if (live.active) {
        liveEl.hidden = false;
        const lo = Math.min(baseNorm, live.endL);
        const hi = Math.max(baseNorm, live.endL);
        const leftPct = (lo * 100).toFixed(2);
        const widthPct = Math.max(2, (hi - lo) * 100).toFixed(2);
        if (liveEl.style) {
          liveEl.style.left = `${leftPct}%`;
          liveEl.style.width = `${widthPct}%`;
          if (liveState.colour) {
            liveEl.style.setProperty?.('--vc-mod-live-color', liveState.colour);
          } else {
            liveEl.style.removeProperty?.('--vc-mod-live-color');
          }
        }
      } else {
        liveEl.hidden = true;
        if (liveEl.style) {
          liveEl.style.left = '0%';
          liveEl.style.width = '0%';
        }
      }
    }

    const active = Boolean(activeRange || live.active || sessionRoutes.length > 0);
    if (rootEl?.dataset) rootEl.dataset.modActive = active ? 'true' : 'false';
    rootEl?.setAttribute?.('data-mod-active', active ? 'true' : 'false');
    if (trackEl) trackEl.setAttribute?.('data-mod-active', active ? 'true' : 'false');
    renderDots();
  }

  function syncFromSession(snap) {
    if (!modSession || !targetId) return;
    const adapter = modSession.adapter ?? {};
    const allRoutes = adapter.getRoutes?.() ?? [];
    const sources = adapter.getSources?.() ?? [];
    sessionRoutes = allRoutes.filter((r) => r.targetId === targetId);
    selectedSourceId = snap?.selectedSourceId ?? null;

    const drag = snap?.drag ?? null;
    const eligible = Boolean(
      drag && (!adapter.canConnect || adapter.canConnect(drag.sourceId, targetId)),
    );
    const isHover = Boolean(drag && drag.hoverTargetId === targetId);
    toggleClass(rootEl, 'mf-mod-eligible', eligible);
    toggleClass(rootEl, 'mf-mod-hover-target', isHover);

    if (drag?.preview && drag.preview.targetId === targetId) {
      const src = sources.find((s) => s.id === drag.sourceId);
      sessionRange = computeRouteRange(drag.preview, src);
    } else if (selectedSourceId) {
      const matched = sessionRoutes.find(
        (r) => r.sourceId === selectedSourceId && r.enabled !== false,
      );
      if (matched) {
        const src = sources.find((s) => s.id === matched.sourceId);
        sessionRange = computeRouteRange(matched, src);
      } else {
        sessionRange = null;
      }
    } else {
      const activeRoute = sessionRoutes.find((r) => r.enabled !== false);
      if (activeRoute) {
        const src = sources.find((s) => s.id === activeRoute.sourceId);
        sessionRange = computeRouteRange(activeRoute, src);
      } else {
        sessionRange = null;
      }
    }

    paint();
  }

  let detachTarget = null;
  let unsubSession = null;
  if (modSession && targetId) {
    toggleClass(rootEl, 'mf-mod-target', true);
    if (typeof modSession.attachTarget === 'function') {
      detachTarget = modSession.attachTarget(rootEl, targetId, {
        min: scale.min,
        max: scale.max,
        scale: scale.scale,
        label: opts.label ?? targetId,
      });
    }
    if (typeof modSession.subscribe === 'function') {
      unsubSession = modSession.subscribe(syncFromSession);
    }
  }

  function tryClickAssign() {
    if (!modSession || !targetId || !selectedSourceId) return false;
    const adapter = modSession.adapter ?? {};
    if (adapter.canConnect && !adapter.canConnect(selectedSourceId, targetId)) return false;
    const existing = (adapter.getRoutes?.() ?? []).find(
      (r) => r.sourceId === selectedSourceId && r.targetId === targetId,
    );
    if (existing) return false;
    const norm = scale.toNorm(getValue());
    const bipolar = Boolean(adapter.isSourceBipolar?.(selectedSourceId));
    const amount = bipolar
      ? clamp(Math.max(0.28, Math.min(norm, 1 - norm) * 2), 0.25, 0.85)
      : 1 - norm >= 0.22
        ? clamp(1 - norm, 0.28, 0.78)
        : -clamp(norm, 0.28, 0.78);
    adapter.commitPreview?.({
      sourceId: selectedSourceId,
      targetId,
      amount,
      bipolar,
    });
    modSession.notifyRoutesChanged?.();
    return true;
  }

  function setModRange(lo, hi, colour) {
    if (lo === null || lo === undefined || hi === null || hi === undefined) {
      explicitRange = null;
      paint();
      return;
    }
    const forceNorm = Boolean(colour && typeof colour === 'object' && colour.normalized);
    const nLo = toModNorm(lo, forceNorm);
    const nHi = toModNorm(hi, forceNorm);
    explicitRange = parseModulationRange(nLo, nHi, colour ?? defaultModColour);
    paint();
  }

  function setModulationRange(minNorm, maxNorm, colour) {
    const next = parseModulationRange(minNorm, maxNorm, colour ?? defaultModColour);
    if (modRangeEqual(explicitRange, next)) return;
    explicitRange = next;
    paint();
  }

  function setEffectiveValue(v, colour) {
    let next;
    if (v === null || v === undefined || !Number.isFinite(Number(v))) {
      next = parseModulationInput(null, colour, defaultModColour);
    } else {
      const norm = scale.toNorm(Number(v));
      next = parseModulationInput(
        { left: norm, right: norm, mode: 'effective' },
        colour,
        defaultModColour,
      );
    }
    if (modStateEqual(liveState, next)) return;
    liveState = next;
    paint();
  }

  function setModulation(input, colour) {
    const next = parseModulationInput(input, colour, defaultModColour);
    if (modStateEqual(liveState, next)) return;
    liveState = next;
    paint();
  }

  function destroy() {
    unsubSession?.();
    unsubSession = null;
    detachTarget?.();
    detachTarget = null;
    toggleClass(rootEl, 'mf-mod-target', false);
    toggleClass(rootEl, 'mf-mod-eligible', false);
    toggleClass(rootEl, 'mf-mod-hover-target', false);
    rootEl?.removeAttribute?.('data-mod-target');
    rootEl?.removeAttribute?.('data-mod-active');
    if (rootEl?.dataset) {
      delete rootEl.dataset.modTarget;
      delete rootEl.dataset.modActive;
    }
  }

  paint();

  return {
    paint,
    syncFromBase: () => {
      if (modSession && targetId) syncFromSession(modSession.getSnapshot?.());
      else paint();
    },
    tryClickAssign,
    setModRange,
    setModulationRange,
    setEffectiveValue,
    setModulation,
    destroy,
  };
}

// ── Shared Numeric Surface Interaction Binder (Drag + Type-in + Keyboard) ────

function bindNumericSurface({
  surfaceEl,
  valueEl,
  rootEl,
  inputClass,
  scale,
  defaultValue,
  opts,
  doc,
  getDisabled,
  onValueUpdated,
  onModTryClickAssign,
  onRegisterListener,
}) {
  let value = scale.snapAndClamp(opts.value ?? defaultValue) ?? scale.min;
  const resetValue = scale.snapAndClamp(opts.defaultValue ?? opts.value ?? defaultValue) ?? value;
  const editable = opts.editable !== false;
  const dblClickMode = opts.dblClickMode === 'reset' ? 'reset' : 'edit';
  const dragSensitivity =
    Number.isFinite(Number(opts.dragSensitivity)) && Number(opts.dragSensitivity) > 0
      ? Number(opts.dragSensitivity)
      : 140;

  const gesture = createGestureLifecycle(opts);

  let dragging = false;
  let dragPointerId = null;
  let dragMoved = false;
  let dragLastY = 0;
  let dragNorm = scale.toNorm(value);
  let editing = false;
  let activeInput = null;

  function syncDom() {
    const formatted = scale.format(value);
    valueEl.textContent = formatted;
    surfaceEl.setAttribute?.('aria-valuemin', String(scale.min));
    surfaceEl.setAttribute?.('aria-valuemax', String(scale.max));
    surfaceEl.setAttribute?.('aria-valuenow', String(value));
    surfaceEl.setAttribute?.('aria-valuetext', formatted);
    if (surfaceEl.dataset) surfaceEl.dataset.value = String(value);
    onValueUpdated?.(value);
  }

  function applyValue(nextRaw, emit = false) {
    const snapped = scale.snapAndClamp(nextRaw);
    if (snapped === null) return false;
    if (snapped === value) return false;
    value = snapped;
    syncDom();
    if (emit) gesture.change(value);
    return true;
  }

  function setValue(nextRaw, emit = false) {
    const snapped = scale.snapAndClamp(nextRaw);
    if (snapped === null) return;
    if (snapped === value) {
      syncDom();
      return;
    }
    value = snapped;
    syncDom();
    if (emit) gesture.change(value);
  }

  function closeEditor(restoreFocus = false) {
    if (!editing) return;
    editing = false;
    toggleClass(surfaceEl, 'is-editing', false);
    if (activeInput) {
      removeNode(activeInput);
      activeInput = null;
    }
    if (restoreFocus) surfaceEl.focus?.({ preventScroll: true });
  }

  function openEditor() {
    if (!editable || editing || getDisabled()) return;
    editing = true;
    toggleClass(surfaceEl, 'is-editing', true);

    const input = doc.createElement('input');
    input.type = 'text';
    input.className = inputClass;
    input.setAttribute?.('inputmode', 'decimal');
    input.setAttribute?.('aria-label', `${opts.label || 'Value'} numeric input`);
    input.value = scale.formatEditable(value);
    activeInput = input;

    let finished = false;
    const commitEdit = () => {
      if (finished) return;
      finished = true;
      const parsed = scale.parse(input.value);
      closeEditor(true);
      if (Number.isFinite(parsed)) {
        const clamped = scale.snapAndClamp(parsed);
        if (clamped !== null && clamped !== value) {
          const prev = value;
          value = clamped;
          syncDom();
          gesture.emitAtomic(prev, value);
        }
      }
    };
    const cancelEdit = () => {
      if (finished) return;
      finished = true;
      closeEditor(true);
    };

    input.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') {
        e.preventDefault?.();
        e.stopPropagation?.();
        commitEdit();
      } else if (e.key === 'Escape') {
        e.preventDefault?.();
        e.stopPropagation?.();
        cancelEdit();
      } else {
        e.stopPropagation?.();
      }
    });
    input.addEventListener('blur', () => commitEdit());
    input.addEventListener('pointerdown', (e) => e.stopPropagation?.());

    appendNode(surfaceEl, input);
    input.focus?.({ preventScroll: true });
    input.select?.();
  }

  function cancelDragIfActive() {
    if (!dragging) return;
    dragging = false;
    dragPointerId = null;
    toggleClass(surfaceEl, 'is-dragging', false);
    toggleClass(rootEl, 'is-dragging', false);
    const startVal = gesture.getStartValue();
    if (value !== startVal) {
      value = startVal;
      syncDom();
      gesture.change(value);
    }
    gesture.end({ cancelled: true });
  }

  onRegisterListener(surfaceEl, 'pointerdown', (e) => {
    if (getDisabled() || editing) return;
    if (dragPointerId !== null && dragPointerId !== (e.pointerId ?? null)) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;

    e.preventDefault?.();
    focusWithoutRing(surfaceEl);

    if (e.altKey || e.metaKey) {
      if (resetValue !== value) {
        const prev = value;
        value = resetValue;
        syncDom();
        gesture.emitAtomic(prev, value);
      }
      return;
    }

    dragging = true;
    dragMoved = false;
    dragPointerId = e.pointerId ?? null;
    dragLastY = Number(e.clientY) || 0;
    dragNorm = scale.toNorm(value);
    toggleClass(surfaceEl, 'is-dragging', true);
    toggleClass(rootEl, 'is-dragging', true);
    try {
      surfaceEl.setPointerCapture?.(e.pointerId);
    } catch {}
    gesture.begin(value);
  });

  onRegisterListener(surfaceEl, 'pointermove', (e) => {
    if (!dragging) return;
    if (dragPointerId !== null && e.pointerId !== undefined && e.pointerId !== dragPointerId) {
      return;
    }
    e.preventDefault?.();
    const curY = Number(e.clientY) || 0;
    const dy = dragLastY - curY;
    if (dy === 0) return;
    dragLastY = curY;
    dragMoved = true;
    const sens = e.shiftKey ? dragSensitivity * 4 : dragSensitivity;
    dragNorm = clamp(dragNorm + dy / sens, 0, 1);
    applyValue(scale.fromNorm(dragNorm), true);
  });

  const finishPointer = (e, cancelled) => {
    if (!dragging) return;
    if (dragPointerId !== null && e.pointerId !== undefined && e.pointerId !== dragPointerId) {
      return;
    }
    const wasMoved = dragMoved;
    dragging = false;
    dragPointerId = null;
    toggleClass(surfaceEl, 'is-dragging', false);
    toggleClass(rootEl, 'is-dragging', false);
    try {
      if (surfaceEl.hasPointerCapture?.(e.pointerId)) {
        surfaceEl.releasePointerCapture?.(e.pointerId);
      }
    } catch {}
    if (cancelled) {
      const startVal = gesture.getStartValue();
      if (value !== startVal) {
        value = startVal;
        syncDom();
        gesture.change(value);
      }
      gesture.end({ cancelled: true });
      return;
    }
    gesture.end({ cancelled: false });
    if (!wasMoved) {
      onModTryClickAssign?.();
    }
  };

  onRegisterListener(surfaceEl, 'pointerup', (e) => finishPointer(e, false));
  onRegisterListener(surfaceEl, 'pointercancel', (e) => finishPointer(e, true));
  onRegisterListener(surfaceEl, 'lostpointercapture', (e) => finishPointer(e, false));

  onRegisterListener(surfaceEl, 'dblclick', (e) => {
    if (getDisabled()) return;
    e.preventDefault?.();
    e.stopPropagation?.();
    if (dblClickMode === 'reset') {
      if (resetValue !== value) {
        const prev = value;
        value = resetValue;
        syncDom();
        gesture.emitAtomic(prev, value);
      }
    } else {
      openEditor();
    }
  });

  onRegisterListener(surfaceEl, 'keydown', (e) => {
    if (getDisabled() || editing) return;
    if (e.key === 'Escape' && dragging) {
      e.preventDefault?.();
      cancelDragIfActive();
      return;
    }
    const dir =
      e.key === 'ArrowUp' || e.key === 'ArrowRight'
        ? 1
        : e.key === 'ArrowDown' || e.key === 'ArrowLeft'
          ? -1
          : 0;
    let next = null;
    if (dir !== 0) {
      next = scale.stepValue(value, dir, {
        shiftKey: Boolean(e.shiftKey),
        altKey: Boolean(e.altKey),
      });
    } else if (e.key === 'PageUp') {
      next = scale.snapAndClamp(scale.fromNorm(clamp(scale.toNorm(value) + 0.1, 0, 1)));
    } else if (e.key === 'PageDown') {
      next = scale.snapAndClamp(scale.fromNorm(clamp(scale.toNorm(value) - 0.1, 0, 1)));
    } else if (e.key === 'Home') {
      next = scale.min;
    } else if (e.key === 'End') {
      next = scale.max;
    } else if (e.key === 'Backspace' || e.key === 'Delete') {
      next = resetValue;
    } else if ((e.key === 'Enter' || e.key === 'F2') && editable) {
      e.preventDefault?.();
      openEditor();
      return;
    } else {
      return;
    }
    e.preventDefault?.();
    if (next !== null && next !== value) {
      const prev = value;
      value = next;
      syncDom();
      gesture.emitAtomic(prev, value);
    }
  });

  const detachWheel = createWheelController(surfaceEl, {
    mode: opts.wheel ?? 'always',
    discrete: scale.step >= 1 && !scale.logarithmic,
    isDisabled: () => getDisabled() || editing,
    onGestureStart: () => gesture.begin(value),
    onGestureEnd: () => gesture.end({ cancelled: false }),
    onStep: (steps, precisionScale) => {
      let next = null;
      if (scale.logarithmic) {
        next = scale.snapAndClamp(
          scale.fromNorm(clamp(scale.toNorm(value) + steps * 0.01 * precisionScale, 0, 1)),
        );
      } else if (scale.step >= 1) {
        next = scale.snapAndClamp(value + Math.sign(steps) * scale.step);
      } else if (scale.step > 0) {
        const raw = value + steps * scale.step * precisionScale;
        next = precisionScale < 1 ? clamp(raw, scale.min, scale.max) : scale.snapAndClamp(raw);
      } else {
        next = scale.snapAndClamp(value + steps * (scale.max - scale.min) * 0.01 * precisionScale);
      }
      if (next !== null && next !== value) {
        value = next;
        syncDom();
        gesture.change(value);
      }
    },
  });

  syncDom();

  return {
    getValue: () => value,
    setValue,
    openEditor,
    closeEditor,
    cancelDrag: cancelDragIfActive,
    disposeWheel: detachWheel,
    syncDom,
  };
}

// ── 1. mountValueCell ────────────────────────────────────────────────────────

/**
 * Mount a rounded numeric value cell with subtle label lip, vertical drag,
 * inline numeric type-in, log/linear keyboard stepping, and PC-017 modulation bar.
 */
export function mountValueCell(el, opts = {}) {
  if (!el || typeof el !== 'object') {
    throw new TypeError('mountValueCell(el, opts) expects a DOM Element as argument 1');
  }
  const doc = getDoc(el);
  ensureValueControlsStyles(doc);

  const scale = createNumericScale(opts);
  const labelText = opts.label ?? '';
  let disabled = Boolean(opts.disabled);
  let disposed = false;
  const listeners = [];
  const on = (target, type, fn, options) => {
    target?.addEventListener?.(type, fn, options);
    listeners.push([target, type, fn, options]);
  };

  el.classList?.add?.('mf-value-cell');
  el.setAttribute?.('data-mf-control', 'value-cell');
  applyScopeAttributes(el, opts);

  const box = doc.createElement('div');
  box.className = 'mf-vc-box';
  box.tabIndex = disabled ? -1 : 0;
  box.setAttribute?.('role', 'slider');
  box.setAttribute?.('aria-orientation', 'vertical');
  box.setAttribute?.('aria-label', opts.ariaLabel ?? (labelText || 'Value'));
  enableTouchSurface(box);

  const valueSpan = doc.createElement('span');
  valueSpan.className = 'mf-vc-value';

  const modTrack = doc.createElement('div');
  modTrack.className = 'mf-vc-mod-track';
  const modRangeEl = doc.createElement('div');
  modRangeEl.className = 'mf-vc-mod-range';
  modRangeEl.hidden = true;
  const modLiveEl = doc.createElement('div');
  modLiveEl.className = 'mf-vc-mod-live';
  modLiveEl.hidden = true;
  appendNode(modTrack, modRangeEl);
  appendNode(modTrack, modLiveEl);

  const modDots = doc.createElement('div');
  modDots.className = 'mf-vc-mod-dots';
  modDots.hidden = true;

  appendNode(box, valueSpan);
  appendNode(box, modTrack);
  appendNode(box, modDots);

  let labelEl = null;
  if (labelText) {
    labelEl = doc.createElement('span');
    labelEl.className = 'mf-vc-label';
    labelEl.textContent = labelText;
    el.replaceChildren?.(box, labelEl);
  } else {
    el.replaceChildren?.(box);
  }

  let modCtrl = null;
  const surface = bindNumericSurface({
    surfaceEl: box,
    valueEl: valueSpan,
    rootEl: el,
    inputClass: 'mf-vc-input',
    scale,
    defaultValue: opts.defaultValue ?? opts.value ?? scale.min,
    opts,
    doc,
    getDisabled: () => disabled,
    onValueUpdated: () => {
      modCtrl?.syncFromBase();
    },
    onModTryClickAssign: () => modCtrl?.tryClickAssign(),
    onRegisterListener: on,
  });

  modCtrl = createModulationController({
    rootEl: el,
    trackEl: modTrack,
    rangeEl: modRangeEl,
    liveEl: modLiveEl,
    dotsEl: modDots,
    scale,
    getValue: surface.getValue,
    opts,
    doc,
  });

  function setDisabled(next) {
    disabled = Boolean(next);
    toggleClass(el, 'is-disabled', disabled);
    toggleClass(box, 'is-disabled', disabled);
    box.tabIndex = disabled ? -1 : 0;
    if (disabled) {
      box.setAttribute?.('aria-disabled', 'true');
      surface.cancelDrag();
      surface.closeEditor(false);
    } else {
      box.removeAttribute?.('aria-disabled');
    }
  }
  setDisabled(disabled);

  const unsubTheme = onThemeChange(() => {
    if (!disposed) modCtrl.paint();
  });

  const handle = {
    element: el,
    getValue: surface.getValue,
    setValue: surface.setValue,
    setDisabled,
    setModRange: modCtrl.setModRange,
    setEffectiveValue: modCtrl.setEffectiveValue,
    setModulationRange: modCtrl.setModulationRange,
    setModulation: modCtrl.setModulation,
    destroy() {
      if (disposed) return;
      disposed = true;
      surface.disposeWheel?.();
      surface.cancelDrag();
      surface.closeEditor(false);
      for (const [target, type, fn, options] of listeners) {
        target?.removeEventListener?.(type, fn, options);
      }
      listeners.length = 0;
      unsubTheme();
      modCtrl.destroy();
      el.classList?.remove?.('mf-value-cell', 'is-disabled', 'is-dragging');
      el.removeAttribute?.('data-mf-control');
      el.replaceChildren?.();
    },
  };

  return finishMount(handle, opts);
}

// ── 2. mountStepSelector ─────────────────────────────────────────────────────

function normalizeChoices(rawChoices = []) {
  return (Array.isArray(rawChoices) ? rawChoices : []).map((entry, idx) => {
    if (typeof entry === 'string' || typeof entry === 'number') {
      return { value: entry, label: String(entry), disabled: false };
    }
    const val = entry?.value !== undefined ? entry.value : idx;
    return {
      value: val,
      label: String(entry?.label ?? val),
      disabled: Boolean(entry?.disabled),
    };
  });
}

/**
 * Mount a compact `‹ Choice ›` inline stepper with a themed, viewport-clamped
 * floating dropdown menu (replaces native `<select>` across all 28 themes).
 */
export function mountStepSelector(el, opts = {}) {
  if (!el || typeof el !== 'object') {
    throw new TypeError('mountStepSelector(el, opts) expects a DOM Element as argument 1');
  }
  const doc = getDoc(el);
  const win = getWin(doc);
  ensureValueControlsStyles(doc);

  const wrap = opts.wrap !== false;
  const labelText = opts.label ?? '';
  let disabled = Boolean(opts.disabled);
  const onChange = typeof opts.onChange === 'function' ? opts.onChange : null;
  const onCommit = typeof opts.onCommit === 'function' ? opts.onCommit : null;

  let choices = normalizeChoices(opts.choices ?? opts.options ?? []);
  let selectedIndex = -1;
  let highlightedIndex = -1;
  let isOpen = false;
  let disposed = false;
  let typeaheadBuffer = '';
  let typeaheadTimer = null;

  const listeners = [];
  const on = (target, type, fn, options) => {
    target?.addEventListener?.(type, fn, options);
    listeners.push([target, type, fn, options]);
  };

  function findChoiceIndex(val) {
    if (val === undefined) return -1;
    let idx = choices.findIndex((c) => c.value === val);
    if (idx < 0) idx = choices.findIndex((c) => String(c.value) === String(val));
    return idx;
  }

  function firstEnabledIndex() {
    return choices.findIndex((c) => !c.disabled);
  }

  function lastEnabledIndex() {
    for (let i = choices.length - 1; i >= 0; i--) {
      if (!choices[i].disabled) return i;
    }
    return -1;
  }

  selectedIndex = findChoiceIndex(opts.value);
  if (selectedIndex < 0) selectedIndex = firstEnabledIndex();

  const menuId = `mf-ss-menu-${Math.random().toString(36).slice(2, 9)}`;
  const overlayHost = opts.overlayHost ?? doc.body ?? doc.documentElement ?? el;

  el.classList?.add?.('mf-step-selector');
  el.setAttribute?.('data-mf-control', 'step-selector');
  applyScopeAttributes(el, opts);

  const row = doc.createElement('div');
  row.className = 'mf-ss-row';

  const prevBtn = doc.createElement('button');
  prevBtn.type = 'button';
  prevBtn.className = 'mf-ss-btn mf-ss-prev';
  prevBtn.textContent = '‹';
  prevBtn.setAttribute?.('aria-label', `Previous ${labelText || 'choice'}`);
  prevBtn.tabIndex = -1;

  const trigger = doc.createElement('button');
  trigger.type = 'button';
  trigger.className = 'mf-ss-trigger';
  trigger.setAttribute?.('role', 'combobox');
  trigger.setAttribute?.('aria-haspopup', 'listbox');
  trigger.setAttribute?.('aria-expanded', 'false');
  trigger.setAttribute?.('aria-controls', menuId);
  trigger.setAttribute?.('aria-label', opts.ariaLabel ?? (labelText || 'Selector'));

  const valueSpan = doc.createElement('span');
  valueSpan.className = 'mf-ss-value';
  const caretSpan = doc.createElement('span');
  caretSpan.className = 'mf-ss-caret';
  caretSpan.setAttribute?.('aria-hidden', 'true');
  caretSpan.textContent = '▾';
  appendNode(trigger, valueSpan);
  appendNode(trigger, caretSpan);

  const nextBtn = doc.createElement('button');
  nextBtn.type = 'button';
  nextBtn.className = 'mf-ss-btn mf-ss-next';
  nextBtn.textContent = '›';
  nextBtn.setAttribute?.('aria-label', `Next ${labelText || 'choice'}`);
  nextBtn.tabIndex = -1;

  appendNode(row, prevBtn);
  appendNode(row, trigger);
  appendNode(row, nextBtn);

  let labelEl = null;
  if (labelText) {
    labelEl = doc.createElement('span');
    labelEl.className = 'mf-ss-label';
    labelEl.textContent = labelText;
    el.replaceChildren?.(row, labelEl);
  } else {
    el.replaceChildren?.(row);
  }

  const menu = doc.createElement('div');
  menu.id = menuId;
  menu.className = 'mf-ss-menu';
  menu.hidden = true;
  menu.tabIndex = -1;
  menu.setAttribute?.('role', 'listbox');
  menu.setAttribute?.('aria-label', `${labelText || 'Selector'} options`);
  appendNode(overlayHost, menu);

  let optionEls = [];

  function syncStepperButtons() {
    const first = firstEnabledIndex();
    const last = lastEnabledIndex();
    const noChoices = first < 0;
    prevBtn.disabled = disabled || noChoices || (!wrap && selectedIndex <= first);
    nextBtn.disabled = disabled || noChoices || (!wrap && selectedIndex >= last);
    trigger.disabled = disabled;
    trigger.tabIndex = disabled ? -1 : 0;
  }

  function syncDisplay() {
    const current = choices[selectedIndex] ?? null;
    const currentLabel = current ? current.label : '';
    valueSpan.textContent = current ? current.label : '—';
    caretSpan.textContent = isOpen ? '▴' : '▾';
    trigger.title = currentLabel;
    if (currentLabel) {
      trigger.setAttribute?.('title', currentLabel);
    } else {
      trigger.removeAttribute?.('title');
    }
    trigger.setAttribute?.('aria-expanded', String(isOpen));
    trigger.setAttribute?.('aria-valuetext', currentLabel);
    if (el.dataset) {
      el.dataset.value = current ? String(current.value) : '';
      el.dataset.selectedIndex = String(selectedIndex);
    }
    toggleClass(el, 'is-open', isOpen);
    syncStepperButtons();
  }

  function syncMenuHighlight() {
    for (let i = 0; i < optionEls.length; i++) {
      const optEl = optionEls[i];
      const sel = i === selectedIndex;
      const hi = i === highlightedIndex;
      toggleClass(optEl, 'is-selected', sel);
      toggleClass(optEl, 'is-highlighted', hi);
      optEl.setAttribute?.('aria-selected', String(sel));
    }
    if (highlightedIndex >= 0 && optionEls[highlightedIndex]) {
      const activeOptId = optionEls[highlightedIndex].id;
      if (activeOptId) {
        trigger.setAttribute?.('aria-activedescendant', activeOptId);
        menu.setAttribute?.('aria-activedescendant', activeOptId);
      }
      optionEls[highlightedIndex].scrollIntoView?.({ block: 'nearest' });
    } else {
      trigger.removeAttribute?.('aria-activedescendant');
      menu.removeAttribute?.('aria-activedescendant');
    }
  }

  function rebuildMenuOptions() {
    optionEls = [];
    menu.replaceChildren?.();
    for (let i = 0; i < choices.length; i++) {
      const choice = choices[i];
      const optEl = doc.createElement('div');
      optEl.id = `${menuId}-opt-${i}`;
      optEl.className = 'mf-ss-option';
      if (choice.disabled) toggleClass(optEl, 'is-disabled', true);
      optEl.setAttribute?.('role', 'option');
      optEl.setAttribute?.('aria-selected', String(i === selectedIndex));
      if (choice.disabled) optEl.setAttribute?.('aria-disabled', 'true');
      if (optEl.dataset) {
        optEl.dataset.index = String(i);
        optEl.dataset.value = String(choice.value);
      }

      const textNode = doc.createElement('span');
      textNode.textContent = choice.label;
      const checkNode = doc.createElement('span');
      checkNode.className = 'mf-ss-option-check';
      checkNode.setAttribute?.('aria-hidden', 'true');
      checkNode.textContent = '✓';
      appendNode(optEl, textNode);
      appendNode(optEl, checkNode);

      optEl.addEventListener('pointerenter', () => {
        if (choice.disabled) return;
        highlightedIndex = i;
        syncMenuHighlight();
      });
      optEl.addEventListener('pointerdown', (e) => {
        e.preventDefault?.();
        e.stopPropagation?.();
      });
      optEl.addEventListener('click', (e) => {
        e.preventDefault?.();
        e.stopPropagation?.();
        if (choice.disabled) return;
        selectIndex(i, true);
        close(false);
        if (doc?.activeElement === trigger) trigger.blur?.();
      });

      appendNode(menu, optEl);
      optionEls.push(optEl);
    }
    syncMenuHighlight();
  }

  function selectIndex(idx, emit = false) {
    if (idx < 0 || idx >= choices.length) return;
    if (choices[idx].disabled) return;
    const changed = idx !== selectedIndex;
    selectedIndex = idx;
    syncDisplay();
    if (isOpen) syncMenuHighlight();
    if (emit && changed) {
      const choice = choices[selectedIndex];
      getSharedAnnouncer(el).announce(`${labelText ? `${labelText}: ` : ''}${choice.label}`);
      onChange?.(choice.value, selectedIndex, choice);
      onCommit?.(choice.value, selectedIndex, choice);
    }
  }

  function stepBy(delta) {
    if (disabled || !choices.length) return;
    const n = choices.length;
    if (selectedIndex < 0) {
      const fallback = delta > 0 ? firstEnabledIndex() : lastEnabledIndex();
      if (fallback >= 0) selectIndex(fallback, true);
      return;
    }
    for (let step = 1; step <= n; step++) {
      const raw = selectedIndex + delta * step;
      if (!wrap && (raw < 0 || raw >= n)) return;
      const cand = ((raw % n) + n) % n;
      if (!choices[cand].disabled) {
        selectIndex(cand, true);
        return;
      }
    }
  }

  function moveHighlight(delta) {
    if (!choices.length) return;
    const n = choices.length;
    let cur = highlightedIndex >= 0 ? highlightedIndex : selectedIndex;
    if (cur < 0) cur = delta > 0 ? -1 : n;
    for (let step = 1; step <= n; step++) {
      const next = cur + delta * step;
      if (next < 0 || next >= n) return;
      if (!choices[next].disabled) {
        highlightedIndex = next;
        syncMenuHighlight();
        return;
      }
    }
  }

  function handleTypeahead(key) {
    if (key.length !== 1 || !/\S/.test(key)) return false;
    clearTimeout(typeaheadTimer);
    typeaheadBuffer += key.toLowerCase();
    typeaheadTimer = setTimeout(() => {
      typeaheadBuffer = '';
      typeaheadTimer = null;
    }, 500);
    const n = choices.length;
    const start = highlightedIndex >= 0 ? highlightedIndex : selectedIndex;
    for (let offset = 1; offset <= n; offset++) {
      const idx = (Math.max(0, start) + offset) % n;
      const c = choices[idx];
      if (!c.disabled && c.label.toLowerCase().startsWith(typeaheadBuffer)) {
        highlightedIndex = idx;
        syncMenuHighlight();
        return true;
      }
    }
    return false;
  }

  function positionMenu() {
    const rect = row.getBoundingClientRect?.() ??
      el.getBoundingClientRect?.() ?? {
        left: 0,
        top: 0,
        right: 140,
        bottom: 24,
        width: 140,
        height: 24,
      };
    const vw = Number(win?.innerWidth) || 1280;
    const vh = Number(win?.innerHeight) || 720;
    const width = Math.max(132, Math.round(rect.width || 140));
    const estHeight = Math.min(240, Math.max(32, choices.length * 25 + 8));
    const left = clamp(Math.round(rect.left), 4, Math.max(4, vw - width - 4));
    let top = Math.round(rect.bottom + 2);
    if (top + estHeight > vh - 4) {
      top = Math.max(4, Math.round(rect.top - estHeight - 2));
    }
    if (menu.style) {
      menu.style.left = `${left}px`;
      menu.style.top = `${top}px`;
      menu.style.minWidth = `${width}px`;
      menu.style.maxWidth = `${Math.max(width, vw - 8)}px`;
    }
  }

  function open() {
    if (disabled || disposed || isOpen || !choices.length) return;
    isOpen = true;
    copyThemeScopeAttributes(el, menu);
    rebuildMenuOptions();
    highlightedIndex = selectedIndex >= 0 ? selectedIndex : firstEnabledIndex();
    positionMenu();
    menu.hidden = false;
    syncDisplay();
    syncMenuHighlight();
    menu.focus?.({ preventScroll: true });
  }

  function close(restoreFocus = false) {
    if (!isOpen) return;
    isOpen = false;
    highlightedIndex = -1;
    clearTimeout(typeaheadTimer);
    typeaheadTimer = null;
    typeaheadBuffer = '';
    menu.hidden = true;
    syncDisplay();
    trigger.removeAttribute?.('aria-activedescendant');
    if (restoreFocus) trigger.focus?.({ preventScroll: true });
  }

  on(prevBtn, 'click', (e) => {
    e.preventDefault?.();
    e.stopPropagation?.();
    stepBy(-1);
    blurAfterPointerActivation(prevBtn, e);
  });

  on(nextBtn, 'click', (e) => {
    e.preventDefault?.();
    e.stopPropagation?.();
    stepBy(1);
    blurAfterPointerActivation(nextBtn, e);
  });

  on(trigger, 'click', (e) => {
    if (disabled) return;
    e.preventDefault?.();
    e.stopPropagation?.();
    if (isOpen) {
      const keyboardClick = Boolean(e && e.detail === 0 && !e.pointerType);
      close(keyboardClick);
      if (!keyboardClick) blurAfterPointerActivation(trigger, e);
    } else {
      open();
    }
  });

  const handleKeyDown = (e) => {
    if (disabled) return;
    if (e.key === 'Escape') {
      if (isOpen) {
        e.preventDefault?.();
        e.stopPropagation?.();
        close(true);
      }
      return;
    }
    if (e.key === 'ArrowLeft') {
      e.preventDefault?.();
      if (isOpen) close(true);
      stepBy(-1);
      return;
    }
    if (e.key === 'ArrowRight') {
      e.preventDefault?.();
      if (isOpen) close(true);
      stepBy(1);
      return;
    }
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault?.();
      if (isOpen) {
        if (highlightedIndex >= 0 && highlightedIndex < choices.length) {
          selectIndex(highlightedIndex, true);
        }
        close(true);
      } else {
        open();
      }
      return;
    }
    if (e.key === 'ArrowDown') {
      e.preventDefault?.();
      e.stopPropagation?.();
      if (isOpen) {
        moveHighlight(1);
      } else if (e.altKey) {
        open();
      } else {
        stepBy(1);
      }
      return;
    }
    if (e.key === 'ArrowUp') {
      e.preventDefault?.();
      e.stopPropagation?.();
      if (isOpen) {
        moveHighlight(-1);
      } else {
        stepBy(-1);
      }
      return;
    }
    if (e.key === 'Home') {
      e.preventDefault?.();
      e.stopPropagation?.();
      const first = firstEnabledIndex();
      if (isOpen) {
        highlightedIndex = first;
        syncMenuHighlight();
      } else if (first >= 0) {
        selectIndex(first, true);
      }
      return;
    }
    if (e.key === 'End') {
      e.preventDefault?.();
      e.stopPropagation?.();
      const last = lastEnabledIndex();
      if (isOpen) {
        highlightedIndex = last;
        syncMenuHighlight();
      } else if (last >= 0) {
        selectIndex(last, true);
      }
      return;
    }
    // Single-letter type-ahead runs ONLY while the popup menu is open so
    // printable QWERTY piano keys (A..K, Z/X) never hijack a closed selector.
    if (isOpen && !e.ctrlKey && !e.metaKey && !e.altKey) {
      if (handleTypeahead(e.key)) {
        e.preventDefault?.();
        e.stopPropagation?.();
      }
    }
  };

  on(trigger, 'keydown', handleKeyDown);
  on(menu, 'keydown', handleKeyDown);

  const detachStepWheel = createWheelController(trigger, {
    mode: opts.wheel ?? 'always',
    discrete: true,
    isDisabled: () => disposed || disabled || isOpen,
    onStep: (steps) => {
      stepBy(steps < 0 ? 1 : -1);
    },
  });

  const onOutsidePointerDown = (e) => {
    if (!isOpen) return;
    if (el.contains?.(e.target) || menu.contains?.(e.target)) return;
    close(false);
  };
  on(doc, 'pointerdown', onOutsidePointerDown);

  const unsubTheme = onThemeChange(() => {
    if (!disposed && isOpen) copyThemeScopeAttributes(el, menu);
  });

  function setValue(nextVal, emit = false) {
    const idx = findChoiceIndex(nextVal);
    if (idx >= 0) selectIndex(idx, emit);
  }

  function setChoices(nextChoices, nextValue) {
    const prevVal = choices[selectedIndex]?.value;
    choices = normalizeChoices(nextChoices);
    const targetVal = nextValue !== undefined ? nextValue : prevVal;
    let idx = findChoiceIndex(targetVal);
    if (idx < 0 || choices[idx]?.disabled) idx = firstEnabledIndex();
    selectedIndex = idx;
    if (isOpen) rebuildMenuOptions();
    syncDisplay();
  }

  function setDisabled(next) {
    disabled = Boolean(next);
    toggleClass(el, 'is-disabled', disabled);
    if (disabled) {
      el.setAttribute?.('aria-disabled', 'true');
      close(false);
    } else {
      el.removeAttribute?.('aria-disabled');
    }
    syncStepperButtons();
  }

  syncDisplay();
  setDisabled(disabled);

  const handle = {
    element: el,
    getValue: () => choices[selectedIndex]?.value,
    setValue,
    setChoices,
    setDisabled,
    open,
    close: () => close(false),
    destroy() {
      if (disposed) return;
      disposed = true;
      detachStepWheel();
      close(false);
      for (const [target, type, fn, options] of listeners) {
        target?.removeEventListener?.(type, fn, options);
      }
      listeners.length = 0;
      unsubTheme();
      removeNode(menu);
      el.classList?.remove?.('mf-step-selector', 'is-disabled', 'is-open');
      el.removeAttribute?.('data-mf-control');
      el.removeAttribute?.('aria-disabled');
      el.replaceChildren?.();
    },
  };

  return finishMount(handle, opts);
}

// ── 3. mountReadoutField ─────────────────────────────────────────────────────

/**
 * Mount a large typographic numeric readout field with uppercase label,
 * vertical drag, inline numeric type-in, PC-017 modulation bar underneath,
 * and optional dual-unit pair mode (e.g. primary `SEMI` + secondary `CENT`).
 */
export function mountReadoutField(el, opts = {}) {
  if (!el || typeof el !== 'object') {
    throw new TypeError('mountReadoutField(el, opts) expects a DOM Element as argument 1');
  }
  const doc = getDoc(el);
  ensureValueControlsStyles(doc);

  const primaryScale = createNumericScale(opts);
  const secondarySpec =
    opts.secondary && typeof opts.secondary === 'object' ? opts.secondary : null;
  const secondaryScale = secondarySpec ? createNumericScale(secondarySpec) : null;

  let disabled = Boolean(opts.disabled);
  let disposed = false;
  const listeners = [];
  const on = (target, type, fn, options) => {
    target?.addEventListener?.(type, fn, options);
    listeners.push([target, type, fn, options]);
  };

  el.classList?.add?.('mf-readout-field');
  if (secondarySpec) el.classList?.add?.('is-dual');
  el.setAttribute?.('data-mf-control', 'readout-field');
  applyScopeAttributes(el, opts);

  const children = [];
  if (opts.groupLabel) {
    const groupLabelEl = doc.createElement('span');
    groupLabelEl.className = 'mf-rf-group-label';
    groupLabelEl.textContent = String(opts.groupLabel);
    children.push(groupLabelEl);
  }

  const pairRow = doc.createElement('div');
  pairRow.className = 'mf-rf-pair';

  // Primary readout segment
  const primarySeg = doc.createElement('div');
  primarySeg.className = 'mf-rf-segment mf-rf-primary';
  primarySeg.tabIndex = disabled ? -1 : 0;
  primarySeg.setAttribute?.('role', 'slider');
  primarySeg.setAttribute?.('aria-orientation', 'vertical');
  primarySeg.setAttribute?.('aria-label', opts.ariaLabel ?? (opts.label || 'Readout'));
  enableTouchSurface(primarySeg);

  const primaryValueEl = doc.createElement('span');
  primaryValueEl.className = 'mf-rf-value';
  appendNode(primarySeg, primaryValueEl);

  if (opts.label) {
    const primaryLabelEl = doc.createElement('span');
    primaryLabelEl.className = 'mf-rf-label';
    primaryLabelEl.textContent = String(opts.label);
    appendNode(primarySeg, primaryLabelEl);
  }
  appendNode(pairRow, primarySeg);

  // Optional secondary readout segment (e.g. CENT paired with SEMI)
  let secondarySeg = null;
  let secondaryValueEl = null;
  if (secondarySpec && secondaryScale) {
    const sep = doc.createElement('div');
    sep.className = 'mf-rf-sep';
    sep.setAttribute?.('aria-hidden', 'true');
    appendNode(pairRow, sep);

    secondarySeg = doc.createElement('div');
    secondarySeg.className = 'mf-rf-segment mf-rf-secondary';
    secondarySeg.tabIndex = disabled ? -1 : 0;
    secondarySeg.setAttribute?.('role', 'slider');
    secondarySeg.setAttribute?.('aria-orientation', 'vertical');
    secondarySeg.setAttribute?.(
      'aria-label',
      secondarySpec.ariaLabel ?? (secondarySpec.label || 'Secondary readout'),
    );
    enableTouchSurface(secondarySeg);

    secondaryValueEl = doc.createElement('span');
    secondaryValueEl.className = 'mf-rf-value';
    appendNode(secondarySeg, secondaryValueEl);

    if (secondarySpec.label) {
      const secondaryLabelEl = doc.createElement('span');
      secondaryLabelEl.className = 'mf-rf-label';
      secondaryLabelEl.textContent = String(secondarySpec.label);
      appendNode(secondarySeg, secondaryLabelEl);
    }
    appendNode(pairRow, secondarySeg);
  }

  children.push(pairRow);

  // Modulation track underneath readout
  const modTrack = doc.createElement('div');
  modTrack.className = 'mf-rf-mod-track';
  const modRangeEl = doc.createElement('div');
  modRangeEl.className = 'mf-rf-mod-range';
  modRangeEl.hidden = true;
  const modLiveEl = doc.createElement('div');
  modLiveEl.className = 'mf-rf-mod-live';
  modLiveEl.hidden = true;
  appendNode(modTrack, modRangeEl);
  appendNode(modTrack, modLiveEl);
  children.push(modTrack);

  const modDots = doc.createElement('div');
  modDots.className = 'mf-rf-mod-dots';
  modDots.hidden = true;
  children.push(modDots);

  el.replaceChildren?.(...children);

  let modCtrl = null;
  const primarySurface = bindNumericSurface({
    surfaceEl: primarySeg,
    valueEl: primaryValueEl,
    rootEl: el,
    inputClass: 'mf-rf-input',
    scale: primaryScale,
    defaultValue: opts.defaultValue ?? opts.value ?? primaryScale.min,
    opts,
    doc,
    getDisabled: () => disabled,
    onValueUpdated: () => {
      modCtrl?.syncFromBase();
    },
    onModTryClickAssign: () => modCtrl?.tryClickAssign(),
    onRegisterListener: on,
  });

  let secondarySurface = null;
  if (secondarySpec && secondaryScale && secondarySeg && secondaryValueEl) {
    secondarySurface = bindNumericSurface({
      surfaceEl: secondarySeg,
      valueEl: secondaryValueEl,
      rootEl: el,
      inputClass: 'mf-rf-input',
      scale: secondaryScale,
      defaultValue: secondarySpec.defaultValue ?? secondarySpec.value ?? secondaryScale.min,
      opts: secondarySpec,
      doc,
      getDisabled: () => disabled,
      onValueUpdated: null,
      onModTryClickAssign: null,
      onRegisterListener: on,
    });
  }

  modCtrl = createModulationController({
    rootEl: el,
    trackEl: modTrack,
    rangeEl: modRangeEl,
    liveEl: modLiveEl,
    dotsEl: modDots,
    scale: primaryScale,
    getValue: primarySurface.getValue,
    opts,
    doc,
  });

  function setDisabled(next) {
    disabled = Boolean(next);
    toggleClass(el, 'is-disabled', disabled);
    toggleClass(primarySeg, 'is-disabled', disabled);
    primarySeg.tabIndex = disabled ? -1 : 0;
    if (secondarySeg) {
      toggleClass(secondarySeg, 'is-disabled', disabled);
      secondarySeg.tabIndex = disabled ? -1 : 0;
    }
    if (disabled) {
      primarySeg.setAttribute?.('aria-disabled', 'true');
      secondarySeg?.setAttribute?.('aria-disabled', 'true');
      primarySurface.cancelDrag();
      primarySurface.closeEditor(false);
      secondarySurface?.cancelDrag();
      secondarySurface?.closeEditor(false);
    } else {
      primarySeg.removeAttribute?.('aria-disabled');
      secondarySeg?.removeAttribute?.('aria-disabled');
    }
  }
  setDisabled(disabled);

  const unsubTheme = onThemeChange(() => {
    if (!disposed) modCtrl.paint();
  });

  const handle = {
    element: el,
    getValue: primarySurface.getValue,
    setValue: primarySurface.setValue,
    getSecondaryValue: () => (secondarySurface ? secondarySurface.getValue() : undefined),
    setSecondaryValue: (next, emit = false) => {
      secondarySurface?.setValue(next, emit);
    },
    setModRange: modCtrl.setModRange,
    setEffectiveValue: modCtrl.setEffectiveValue,
    setModulationRange: modCtrl.setModulationRange,
    setModulation: modCtrl.setModulation,
    setDisabled,
    destroy() {
      if (disposed) return;
      disposed = true;
      primarySurface.disposeWheel?.();
      secondarySurface?.disposeWheel?.();
      primarySurface.cancelDrag();
      primarySurface.closeEditor(false);
      secondarySurface?.cancelDrag();
      secondarySurface?.closeEditor(false);
      for (const [target, type, fn, options] of listeners) {
        target?.removeEventListener?.(type, fn, options);
      }
      listeners.length = 0;
      unsubTheme();
      modCtrl.destroy();
      el.classList?.remove?.('mf-readout-field', 'is-dual', 'is-disabled', 'is-dragging');
      el.removeAttribute?.('data-mf-control');
      el.replaceChildren?.();
    },
  };

  return finishMount(handle, opts);
}
