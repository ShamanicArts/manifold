// @ts-self-types="./overlays.d.ts"
// Anchored overlay, floating control dock, page overlay, and two-column category picker
// primitives for @shamanicarts/manifold/ui.
// Pure DOM + `--mf-*` semantic theme tokens; zero dependencies, zero native `<select>`, zero emoji.

import { bindDialogFocus } from './a11y.js';
import { ICON_PATHS } from './icons.js';
import { applyTheme, observeResize, resolveTheme } from './theme.js';
import { PALETTE_ALIASES } from './ui-spec.generated.js';

const SVG_NS = 'http://www.w3.org/2000/svg';
const OVERLAY_STYLE_ID = 'mf-overlays-style';
const DEFAULT_MARGIN = 8;
const DEFAULT_OFFSET = 8;

const PALETTE_KEYS = new Set(['blue', 'cyan', 'violet', 'pink', 'amber', 'green', 'red']);

const VALID_PLACEMENTS = new Set([
  'bottom',
  'top',
  'left',
  'right',
  'bottom-start',
  'bottom-end',
  'top-start',
  'top-end',
]);

const OVERLAY_CSS = `
.mf-popover {
  position: fixed;
  z-index: 9600;
  box-sizing: border-box;
  min-width: 140px;
  max-width: calc(100vw - 16px);
  max-height: calc(100vh - 16px);
  background: var(--mf-surface-elevated, var(--mf-surface));
  color: var(--mf-text);
  border: 1px solid var(--mf-border-strong);
  border-radius: var(--mf-radius-card);
  box-shadow: 0 10px 28px var(--mf-shadow-lg), 0 2px 6px var(--mf-shadow);
  font-family: var(--mf-font);
  font-size: 12px;
  line-height: 1.35;
  outline: none;
}
:root[data-mf-focus-modality='keyboard'] .mf-popover:focus-visible {
  outline: 2px solid var(--mf-focus);
  outline-offset: 1px;
}
.mf-popover-body {
  position: relative;
  z-index: 1;
  box-sizing: border-box;
}
.mf-popover-arrow {
  position: absolute;
  width: 10px;
  height: 10px;
  background: var(--mf-surface-elevated, var(--mf-surface));
  border-top: 1px solid var(--mf-border-strong);
  border-left: 1px solid var(--mf-border-strong);
  pointer-events: none;
  z-index: 0;
}
.mf-popover[data-placement^='bottom'] > .mf-popover-arrow {
  top: -6px;
  transform: translateX(-50%) rotate(45deg);
}
.mf-popover[data-placement^='top'] > .mf-popover-arrow {
  bottom: -6px;
  transform: translateX(-50%) rotate(225deg);
}
.mf-popover[data-placement='right'] > .mf-popover-arrow {
  left: -6px;
  transform: translateY(-50%) rotate(-45deg);
}
.mf-popover[data-placement='left'] > .mf-popover-arrow {
  right: -6px;
  transform: translateY(-50%) rotate(135deg);
}

/* ── Floating panel dock ─────────────────────────────────────────────────── */
.mf-floating-panel {
  position: absolute;
  z-index: 40;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  max-width: calc(100% - 20px);
  color: var(--mf-text);
  font-family: var(--mf-font);
  font-size: 12px;
  pointer-events: auto;
  transition: opacity 120ms ease, transform 120ms ease;
}
.mf-floating-panel[hidden],
.mf-floating-panel[data-visible='false'] {
  display: none;
}
.mf-floating-panel[data-anchor='bottom-center'] {
  left: 50%;
  bottom: 10px;
  transform: translateX(-50%);
}
.mf-floating-panel[data-anchor='top-center'] {
  left: 50%;
  top: 10px;
  transform: translateX(-50%);
}
.mf-floating-panel[data-anchor='bottom-left'] {
  left: 10px;
  bottom: 10px;
}
.mf-floating-panel[data-anchor='bottom-right'] {
  right: 10px;
  bottom: 10px;
}
.mf-floating-panel[data-anchor='top-right'] {
  right: 10px;
  top: 10px;
}
.mf-floating-panel[data-anchor='top-left'] {
  left: 10px;
  top: 10px;
}
.mf-floating-panel[data-shape='dock'] {
  border-radius: var(--mf-radius-card);
}
.mf-floating-panel[data-shape='pill'] {
  border-radius: 999px;
}
.mf-floating-panel[data-shape='tabbed-curve'] {
  border-radius: 14px 14px var(--mf-radius-card) var(--mf-radius-card);
}
.mf-floating-panel[data-shape='tabbed-curve'][data-anchor^='top'] {
  border-radius: var(--mf-radius-card) var(--mf-radius-card) 14px 14px;
}
.mf-floating-panel[data-material='glass'] {
  background: color-mix(in srgb, var(--mf-surface-elevated, var(--mf-surface)) 80%, transparent);
  backdrop-filter: blur(12px) saturate(1.18);
  -webkit-backdrop-filter: blur(12px) saturate(1.18);
  border: 1px solid var(--mf-border-strong);
  box-shadow: 0 8px 24px var(--mf-shadow-lg);
}
.mf-floating-panel[data-material='bevel'] {
  background: linear-gradient(180deg, var(--mf-surface-elevated, var(--mf-surface)) 0%, var(--mf-surface) 100%);
  border: 1px solid var(--mf-border-strong);
  box-shadow:
    inset 0 1px 0 var(--mf-border-strong),
    inset 0 -1px 0 var(--mf-shadow),
    0 6px 18px var(--mf-shadow-lg);
}
.mf-floating-panel[data-material='flat'] {
  background: var(--mf-surface);
  border: 1px solid var(--mf-border);
  box-shadow: 0 4px 14px var(--mf-shadow);
}
.mf-floating-panel-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 5px 10px;
  border-bottom: 1px solid var(--mf-border-subtle);
  min-height: 28px;
}
.mf-floating-panel[data-collapsed='true'] .mf-floating-panel-head {
  border-bottom: none;
}
.mf-floating-panel-title {
  font-size: 10px;
  font-weight: 700;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--mf-text-muted);
}
.mf-floating-panel-tabs {
  display: inline-flex;
  align-items: center;
  gap: 3px;
}
.mf-floating-panel-tab {
  appearance: none;
  border: 1px solid transparent;
  background: transparent;
  color: var(--mf-text-muted);
  font-family: var(--mf-font);
  font-size: 11px;
  font-weight: 600;
  padding: 3px 8px;
  border-radius: var(--mf-radius-control);
  cursor: pointer;
}
.mf-floating-panel-tab:hover {
  color: var(--mf-text);
  background: var(--mf-control-hover);
}
.mf-floating-panel-tab[aria-selected='true'] {
  color: var(--mf-accent-text, var(--mf-accent));
  background: var(--mf-selection);
  border-color: var(--mf-selection-border);
}
.mf-floating-panel-collapse {
  appearance: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  padding: 0;
  border: 1px solid transparent;
  border-radius: var(--mf-radius-control);
  background: transparent;
  color: var(--mf-text-muted);
  cursor: pointer;
}
.mf-floating-panel-collapse:hover {
  color: var(--mf-text);
  background: var(--mf-control-hover);
}
:root[data-mf-focus-modality='keyboard'] .mf-floating-panel-collapse:focus-visible,
:root[data-mf-focus-modality='keyboard'] .mf-floating-panel-tab:focus-visible {
  outline: 2px solid var(--mf-focus);
  outline-offset: 1px;
}
.mf-floating-panel-body {
  padding: 8px 10px;
  min-width: 0;
}
.mf-floating-panel[data-collapsed='true'] .mf-floating-panel-body {
  display: none;
}

/* ── Page overlay ────────────────────────────────────────────────────────── */
.mf-page-overlay {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  box-sizing: border-box;
  font-family: var(--mf-font);
  color: var(--mf-text);
}
.mf-page-overlay[data-fixed='true'] {
  position: fixed;
}
.mf-page-overlay-backdrop {
  position: absolute;
  inset: 0;
  background: color-mix(in srgb, var(--mf-bg) 82%, transparent);
  backdrop-filter: blur(6px);
  -webkit-backdrop-filter: blur(6px);
}
.mf-page-overlay-backdrop[data-backdrop='false'] {
  background: transparent;
  backdrop-filter: none;
  -webkit-backdrop-filter: none;
}
.mf-page-overlay-surface {
  position: relative;
  flex: 1 1 auto;
  min-height: 0;
  min-width: 0;
  overflow: auto;
  outline: none;
}
:root[data-mf-focus-modality='keyboard'] .mf-page-overlay-surface:focus-visible {
  outline: 2px solid var(--mf-focus);
  outline-offset: -2px;
}

/* ── Two-column category picker ──────────────────────────────────────────── */
.mf-cat-picker {
  display: flex;
  flex-direction: column;
  width: 360px;
  max-width: calc(100vw - 24px);
  color: var(--mf-text);
  font-family: var(--mf-font);
}
.mf-cat-picker-search-wrap {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 6px 8px;
  border-bottom: 1px solid var(--mf-border);
  background: var(--mf-surface-alt, var(--mf-surface));
  color: var(--mf-text-muted);
}
.mf-cat-picker-search {
  flex: 1 1 auto;
  min-width: 0;
  border: 1px solid var(--mf-border);
  border-radius: var(--mf-radius-control);
  background: var(--mf-surface-well);
  color: var(--mf-well-text, var(--mf-text));
  font-family: var(--mf-font);
  font-size: 11.5px;
  padding: 4px 7px;
  outline: none;
}
.mf-cat-picker-search::placeholder {
  color: var(--mf-well-text-muted, var(--mf-text-dim));
}
.mf-cat-picker-search:focus {
  border-color: var(--mf-accent);
  box-shadow: 0 0 0 1px var(--mf-focus);
}
.mf-cat-picker-columns {
  display: grid;
  grid-template-columns: minmax(118px, 0.85fr) minmax(170px, 1.15fr);
  min-height: 180px;
  max-height: 280px;
}
.mf-cat-picker-cats {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 5px;
  overflow-y: auto;
  border-right: 1px solid var(--mf-border);
  background: var(--mf-surface-alt, var(--mf-surface));
}
.mf-cat-picker-items {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 5px;
  overflow-y: auto;
  background: var(--mf-surface-elevated, var(--mf-surface));
}
.mf-cat-picker-cat,
.mf-cat-picker-item {
  appearance: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  width: 100%;
  text-align: left;
  border: 1px solid transparent;
  border-radius: var(--mf-radius-control);
  background: transparent;
  color: var(--mf-text);
  font-family: var(--mf-font);
  font-size: 11.5px;
  padding: 5px 7px;
  cursor: pointer;
}
.mf-cat-picker-cat:hover:not(.is-active),
.mf-cat-picker-item:hover:not([disabled]):not(.is-selected) {
  background: var(--mf-control-hover);
}
.mf-cat-picker-cat[aria-selected='true'],
.mf-cat-picker-cat.is-active {
  background: var(--mf-selection);
  border-color: var(--mf-selection-border);
  color: var(--mf-text);
  font-weight: 600;
}
.mf-cat-picker-cat[data-mf-palette='blue'] { --cat-dot: var(--mf-palette-blue); }
.mf-cat-picker-cat[data-mf-palette='cyan'] { --cat-dot: var(--mf-palette-cyan); }
.mf-cat-picker-cat[data-mf-palette='violet'] { --cat-dot: var(--mf-palette-violet); }
.mf-cat-picker-cat[data-mf-palette='pink'] { --cat-dot: var(--mf-palette-pink); }
.mf-cat-picker-cat[data-mf-palette='amber'] { --cat-dot: var(--mf-palette-amber); }
.mf-cat-picker-cat[data-mf-palette='green'] { --cat-dot: var(--mf-palette-green); }
.mf-cat-picker-cat[data-mf-palette='red'] { --cat-dot: var(--mf-palette-red); }
.mf-cat-picker-cat-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex-shrink: 0;
  background: var(--cat-dot, var(--mf-accent));
}
.mf-cat-picker-cat-label,
.mf-cat-picker-item-label {
  flex: 1 1 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.mf-cat-picker-item-sub {
  font-size: 10px;
  font-family: var(--mf-mono);
  color: var(--mf-text-dim);
  flex-shrink: 0;
}
.mf-cat-picker-item.is-focused {
  background: var(--mf-control-hover);
  border-color: var(--mf-border-strong);
}
.mf-cat-picker-item[aria-selected='true'],
.mf-cat-picker-item.is-selected {
  background: var(--mf-selection);
  border-color: var(--mf-selection-border);
  color: var(--mf-accent-text, var(--mf-accent));
  font-weight: 600;
}
.mf-cat-picker-item[disabled] {
  opacity: 0.42;
  cursor: not-allowed;
}
:root[data-mf-focus-modality='keyboard'] .mf-cat-picker-cat:focus-visible,
:root[data-mf-focus-modality='keyboard'] .mf-cat-picker-item:focus-visible {
  outline: 2px solid var(--mf-focus);
  outline-offset: -1px;
}
.mf-cat-picker-empty {
  padding: 14px 10px;
  text-align: center;
  font-size: 11px;
  color: var(--mf-text-dim);
}
`;

function clamp(value, lo, hi) {
  return Math.max(lo, Math.min(hi, value));
}

function getDocument(node) {
  return node?.ownerDocument ?? globalThis.document ?? null;
}

function getWindow(doc) {
  return doc?.defaultView ?? globalThis.window ?? globalThis;
}

function isElementLike(value) {
  return Boolean(
    value &&
      typeof value === 'object' &&
      (typeof value.nodeType === 'number' || typeof value.getBoundingClientRect === 'function'),
  );
}

function setDataAttr(el, camelKey, attrName, value) {
  if (!el) return;
  const str = String(value);
  if (el.dataset) el.dataset[camelKey] = str;
  el.setAttribute?.(attrName, str);
}

function removeDataAttr(el, camelKey, attrName) {
  if (!el) return;
  if (el.dataset) delete el.dataset[camelKey];
  el.removeAttribute?.(attrName);
}

function ensureOverlayStyles(doc) {
  if (!doc || typeof doc.createElement !== 'function') return;
  if (typeof doc.getElementById === 'function' && doc.getElementById(OVERLAY_STYLE_ID)) return;
  const host = doc.head ?? doc.documentElement ?? doc.body;
  if (!host || typeof host.appendChild !== 'function') return;
  const style = doc.createElement('style');
  style.id = OVERLAY_STYLE_ID;
  style.textContent = OVERLAY_CSS;
  host.appendChild(style);
}

function makeIcon(doc, name, size = 12) {
  const paths = ICON_PATHS[name];
  if (paths && typeof doc.createElementNS === 'function') {
    const svg = doc.createElementNS(SVG_NS, 'svg');
    svg.setAttribute('width', String(size));
    svg.setAttribute('height', String(size));
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('fill', 'none');
    svg.setAttribute('stroke', 'currentColor');
    svg.setAttribute('stroke-width', '1.85');
    svg.setAttribute('stroke-linecap', 'round');
    svg.setAttribute('stroke-linejoin', 'round');
    svg.setAttribute('class', 'mf-icon');
    svg.setAttribute('aria-hidden', 'true');
    for (const d of paths) {
      const p = doc.createElementNS(SVG_NS, 'path');
      p.setAttribute('d', d);
      svg.appendChild(p);
    }
    return svg;
  }
  const span = doc.createElement('span');
  span.className = 'mf-icon';
  span.setAttribute('aria-hidden', 'true');
  return span;
}

function syncSubtreeTheme(target, anchor, doc) {
  if (!isElementLike(anchor) || !doc) return;
  const rootTheme = resolveTheme(doc.documentElement);
  const anchorTheme = resolveTheme(anchor);
  if (anchorTheme && rootTheme && anchorTheme.id !== rootTheme.id) {
    applyTheme(target, anchorTheme);
  }
}

function normalizePaletteName(palette) {
  if (typeof palette !== 'string') return null;
  const key = palette.trim().toLowerCase();
  if (!key) return null;
  if (PALETTE_KEYS.has(key)) return key;
  if (PALETTE_ALIASES[key]) return PALETTE_ALIASES[key];
  return null;
}

function mountContentSlot(target, content, api) {
  if (typeof content === 'function') {
    content(target, api);
    return;
  }
  if (content && typeof content === 'object' && typeof content.nodeType === 'number') {
    target.appendChild(content);
    return;
  }
  if (content !== null && content !== undefined) {
    target.textContent = String(content);
  }
}

function parsePlacement(raw) {
  const placement = VALID_PLACEMENTS.has(raw) ? raw : 'bottom-start';
  const [side, align = 'center'] = placement.split('-');
  return { side, align };
}

function formatPlacement(side, align) {
  if (side === 'left' || side === 'right' || align === 'center') return side;
  return `${side}-${align}`;
}

function getAnchorRect(anchorElOrPoint, margin) {
  if (
    isElementLike(anchorElOrPoint) &&
    typeof anchorElOrPoint.getBoundingClientRect === 'function'
  ) {
    const r = anchorElOrPoint.getBoundingClientRect();
    const left = Number(r.left) || 0;
    const top = Number(r.top) || 0;
    const width = Number(r.width) || Math.max(0, (Number(r.right) || left) - left);
    const height = Number(r.height) || Math.max(0, (Number(r.bottom) || top) - top);
    return {
      left,
      top,
      right: Number.isFinite(r.right) ? Number(r.right) : left + width,
      bottom: Number.isFinite(r.bottom) ? Number(r.bottom) : top + height,
      width,
      height,
    };
  }
  if (anchorElOrPoint && typeof anchorElOrPoint === 'object') {
    const x = Number.isFinite(anchorElOrPoint.x) ? Number(anchorElOrPoint.x) : margin;
    const y = Number.isFinite(anchorElOrPoint.y) ? Number(anchorElOrPoint.y) : margin;
    const w = Number.isFinite(anchorElOrPoint.width) ? Number(anchorElOrPoint.width) : 0;
    const h = Number.isFinite(anchorElOrPoint.height) ? Number(anchorElOrPoint.height) : 0;
    return { left: x, top: y, right: x + w, bottom: y + h, width: w, height: h };
  }
  return { left: margin, top: margin, right: margin, bottom: margin, width: 0, height: 0 };
}

/**
 * Open a viewport-clamped, auto-flipping anchored popover portaled to `document.body`
 * (or `options.portalRoot`).
 */
export function openPopover(anchorElOrPoint, content, options = {}) {
  const anchorEl = isElementLike(anchorElOrPoint) ? anchorElOrPoint : null;
  const doc = getDocument(options.portalRoot ?? anchorEl);
  if (!doc || typeof doc.createElement !== 'function') {
    return {
      element: null,
      body: null,
      arrow: null,
      reposition() {},
      close() {},
      isOpen: () => false,
      getPlacement: () => 'bottom-start',
    };
  }

  ensureOverlayStyles(doc);
  const win = getWindow(doc);
  const portalRoot = options.portalRoot ?? doc.body ?? doc.documentElement;
  const offset = Number.isFinite(options.offset) ? Number(options.offset) : DEFAULT_OFFSET;
  const margin = Number.isFinite(options.margin) ? Number(options.margin) : DEFAULT_MARGIN;
  const dismissCfg =
    options.dismiss === false
      ? { escape: false, outside: false }
      : {
          escape: options.dismiss?.escape !== false,
          outside: options.dismiss?.outside !== false,
        };
  const restoreFocus = options.restoreFocus !== false;
  const autoFocus = options.autoFocus !== false;
  const ignoreOutsideEl = options.ignoreOutsideEl ?? null;
  const { side: requestedSide, align: requestedAlign } = parsePlacement(options.placement);

  const activeBefore = doc.activeElement ?? null;
  const previousFocus =
    activeBefore && activeBefore !== doc.body && activeBefore !== doc.documentElement
      ? activeBefore
      : (anchorEl ?? activeBefore);

  const popover = doc.createElement('div');
  popover.className = 'mf-popover';
  if (options.className) {
    for (const cls of String(options.className).trim().split(/\s+/)) {
      if (cls) popover.classList.add(cls);
    }
  }
  popover.setAttribute('role', options.role ?? 'dialog');
  if (options.ariaLabel) popover.setAttribute('aria-label', String(options.ariaLabel));
  popover.tabIndex = -1;
  if (Number.isFinite(options.zIndex)) popover.style.zIndex = String(options.zIndex);

  syncSubtreeTheme(popover, anchorEl, doc);

  let arrowEl = null;
  if (options.arrow) {
    arrowEl = doc.createElement('div');
    arrowEl.className = 'mf-popover-arrow';
    arrowEl.setAttribute('aria-hidden', 'true');
    popover.appendChild(arrowEl);
  }

  const body = doc.createElement('div');
  body.className = 'mf-popover-body';
  popover.appendChild(body);

  let open = true;
  let currentPlacement = formatPlacement(requestedSide, requestedAlign);

  function computePosition() {
    const vw = Number(win?.innerWidth) || 1280;
    const vh = Number(win?.innerHeight) || 720;
    const anchor = getAnchorRect(anchorElOrPoint, margin);
    const popRect = popover.getBoundingClientRect?.() ?? {};
    const w =
      Number(popRect.width) || Number(popover.offsetWidth) || Number(popover.clientWidth) || 200;
    const h =
      Number(popRect.height) || Number(popover.offsetHeight) || Number(popover.clientHeight) || 120;

    let side = requestedSide;
    const spaceBelow = vh - anchor.bottom - offset - margin;
    const spaceAbove = anchor.top - offset - margin;
    const spaceRight = vw - anchor.right - offset - margin;
    const spaceLeft = anchor.left - offset - margin;

    if (side === 'bottom' && spaceBelow < h && spaceAbove > spaceBelow) {
      side = 'top';
    } else if (side === 'top' && spaceAbove < h && spaceBelow > spaceAbove) {
      side = 'bottom';
    } else if (side === 'right' && spaceRight < w && spaceLeft > spaceRight) {
      side = 'left';
    } else if (side === 'left' && spaceLeft < w && spaceRight > spaceLeft) {
      side = 'right';
    }

    let rawLeft = 0;
    let rawTop = 0;

    if (side === 'bottom' || side === 'top') {
      rawTop = side === 'bottom' ? anchor.bottom + offset : anchor.top - h - offset;
      if (requestedAlign === 'start') rawLeft = anchor.left;
      else if (requestedAlign === 'end') rawLeft = anchor.right - w;
      else rawLeft = anchor.left + (anchor.width - w) / 2;
    } else {
      rawLeft = side === 'right' ? anchor.right + offset : anchor.left - w - offset;
      rawTop = anchor.top + (anchor.height - h) / 2;
    }

    const maxLeft = Math.max(margin, vw - w - margin);
    const maxTop = Math.max(margin, vh - h - margin);
    const left = Math.round(clamp(rawLeft, margin, maxLeft));
    const top = Math.round(clamp(rawTop, margin, maxTop));

    currentPlacement = formatPlacement(side, requestedAlign);
    popover.style.left = `${left}px`;
    popover.style.top = `${top}px`;
    setDataAttr(popover, 'placement', 'data-placement', currentPlacement);

    if (arrowEl) {
      if (side === 'bottom' || side === 'top') {
        const anchorMidX = anchor.left + anchor.width / 2;
        const arrowX = Math.round(clamp(anchorMidX - left, 10, Math.max(10, w - 10)));
        arrowEl.style.left = `${arrowX}px`;
        arrowEl.style.top = '';
      } else {
        const anchorMidY = anchor.top + anchor.height / 2;
        const arrowY = Math.round(clamp(anchorMidY - top, 10, Math.max(10, h - 10)));
        arrowEl.style.top = `${arrowY}px`;
        arrowEl.style.left = '';
      }
    }
  }

  function reposition() {
    if (!open) return;
    computePosition();
  }

  const onWindowPointerDown = (event) => {
    if (!open || !dismissCfg.outside) return;
    if (event.pointerType === 'mouse' && event.button !== undefined && event.button !== 0) return;
    if (event.button !== undefined && event.button !== 0 && !event.pointerType) return;
    const target = event.target;
    if (target && (target === popover || popover.contains?.(target))) return;
    if (
      ignoreOutsideEl &&
      target &&
      (target === ignoreOutsideEl || ignoreOutsideEl.contains?.(target))
    ) {
      return;
    }
    close();
  };

  const onWindowKeyDown = (event) => {
    if (!open || !dismissCfg.escape) return;
    if (event.key === 'Escape') {
      event.preventDefault?.();
      event.stopPropagation?.();
      close();
    }
  };

  const onViewportChange = () => {
    if (open) computePosition();
  };

  let stopResizeObserve = () => {};

  function close() {
    if (!open) return;
    open = false;
    win?.removeEventListener?.('pointerdown', onWindowPointerDown, true);
    win?.removeEventListener?.('keydown', onWindowKeyDown, true);
    win?.removeEventListener?.('resize', onViewportChange);
    win?.removeEventListener?.('scroll', onViewportChange, true);
    stopResizeObserve();
    popover.remove?.();
    if (
      restoreFocus &&
      previousFocus &&
      typeof previousFocus.focus === 'function' &&
      previousFocus.isConnected !== false
    ) {
      try {
        previousFocus.focus({ preventScroll: true });
      } catch {}
    }
    options.onClose?.();
  }

  const handle = {
    element: popover,
    body,
    arrow: arrowEl,
    reposition,
    close,
    isOpen: () => open,
    getPlacement: () => currentPlacement,
  };

  mountContentSlot(body, content, handle);

  if (typeof portalRoot?.appendChild === 'function') {
    portalRoot.appendChild(popover);
  }
  computePosition();

  if (dismissCfg.outside) {
    win?.addEventListener?.('pointerdown', onWindowPointerDown, true);
  }
  if (dismissCfg.escape) {
    win?.addEventListener?.('keydown', onWindowKeyDown, true);
  }
  win?.addEventListener?.('resize', onViewportChange);
  win?.addEventListener?.('scroll', onViewportChange, true);
  stopResizeObserve = observeResize(popover, onViewportChange);

  if (autoFocus && typeof popover.focus === 'function') {
    try {
      popover.focus({ preventScroll: true });
    } catch {}
  }

  return handle;
}

/**
 * Mount a hovering glass/bevel/flat control dock positioned over a full-bleed graph or surface.
 */
export function mountFloatingPanel(el, options = {}) {
  const doc = getDocument(el);
  if (!el || !doc || typeof doc.createElement !== 'function') {
    return {
      element: null,
      body: null,
      setVisible() {},
      setCollapsed() {},
      setTab() {},
      getVisible: () => false,
      getCollapsed: () => false,
      getTab: () => null,
      destroy() {},
    };
  }

  ensureOverlayStyles(doc);

  const validAnchors = new Set([
    'bottom-center',
    'top-center',
    'bottom-left',
    'bottom-right',
    'top-right',
    'top-left',
  ]);
  const validShapes = new Set(['tabbed-curve', 'pill', 'dock']);
  const validMaterials = new Set(['glass', 'bevel', 'flat']);

  const anchor = validAnchors.has(options.anchor) ? options.anchor : 'bottom-center';
  const shape = validShapes.has(options.shape) ? options.shape : 'dock';
  const material = validMaterials.has(options.material) ? options.material : 'glass';
  const collapsible = Boolean(options.collapsible);
  const tabs = Array.isArray(options.tabs) ? options.tabs.filter(Boolean) : [];

  let visible = options.visible !== false;
  let collapsed = Boolean(options.collapsed);
  let activeTabId =
    options.activeTab !== undefined
      ? String(options.activeTab)
      : tabs.length > 0
        ? String(tabs[0].id)
        : null;

  // Ensure parent host establishes a positioning context without mutating existing positioning.
  const prevInlinePosition = el.style?.position ?? '';
  let setHostRelative = false;
  if (el !== doc.body && el !== doc.documentElement && el.style) {
    const win = getWindow(doc);
    const computedPos = win?.getComputedStyle?.(el)?.position;
    if (!prevInlinePosition && (!computedPos || computedPos === 'static')) {
      el.style.position = 'relative';
      setHostRelative = true;
    }
  }

  const panel = doc.createElement('div');
  panel.className = 'mf-floating-panel';
  if (options.className) {
    for (const cls of String(options.className).trim().split(/\s+/)) {
      if (cls) panel.classList.add(cls);
    }
  }
  panel.setAttribute('role', 'region');
  if (options.ariaLabel ?? options.title) {
    panel.setAttribute('aria-label', String(options.ariaLabel ?? options.title));
  }

  setDataAttr(panel, 'anchor', 'data-anchor', anchor);
  setDataAttr(panel, 'shape', 'data-shape', shape);
  setDataAttr(panel, 'material', 'data-material', material);

  const body = doc.createElement('div');
  body.className = 'mf-floating-panel-body';

  /** @type {Map<string, HTMLButtonElement>} */
  const tabButtons = new Map();
  let collapseBtn = null;

  const hasHeader = collapsible || tabs.length > 0 || Boolean(options.title);
  if (hasHeader) {
    const head = doc.createElement('div');
    head.className = 'mf-floating-panel-head';

    if (options.title) {
      const titleEl = doc.createElement('span');
      titleEl.className = 'mf-floating-panel-title';
      titleEl.textContent = String(options.title);
      head.appendChild(titleEl);
    }

    if (tabs.length > 0) {
      const tabStrip = doc.createElement('div');
      tabStrip.className = 'mf-floating-panel-tabs';
      tabStrip.setAttribute('role', 'tablist');
      for (const tab of tabs) {
        const id = String(tab.id);
        const btn = doc.createElement('button');
        btn.type = 'button';
        btn.className = 'mf-floating-panel-tab';
        btn.setAttribute('role', 'tab');
        setDataAttr(btn, 'tabId', 'data-tab-id', id);
        btn.textContent = String(tab.label ?? id);
        btn.addEventListener('click', () => setTab(id, true));
        tabStrip.appendChild(btn);
        tabButtons.set(id, btn);
      }
      head.appendChild(tabStrip);
    }

    if (collapsible) {
      collapseBtn = doc.createElement('button');
      collapseBtn.type = 'button';
      collapseBtn.className = 'mf-floating-panel-collapse';
      collapseBtn.setAttribute('aria-label', 'Toggle panel');
      collapseBtn.addEventListener('click', () => setCollapsed(!collapsed, true));
      head.appendChild(collapseBtn);
    }

    panel.appendChild(head);
  }

  panel.appendChild(body);

  function renderCollapseIcon() {
    if (!collapseBtn) return;
    collapseBtn.replaceChildren(makeIcon(doc, collapsed ? 'chevron-up' : 'chevron-down', 12));
    collapseBtn.setAttribute('aria-expanded', String(!collapsed));
  }

  function syncState() {
    panel.hidden = !visible;
    setDataAttr(panel, 'visible', 'data-visible', visible ? 'true' : 'false');
    setDataAttr(panel, 'collapsed', 'data-collapsed', collapsed ? 'true' : 'false');
    body.hidden = collapsed;
    renderCollapseIcon();
    for (const [id, btn] of tabButtons) {
      const selected = id === activeTabId;
      btn.setAttribute('aria-selected', String(selected));
      btn.tabIndex = selected ? 0 : -1;
      btn.classList.toggle('is-active', selected);
    }
  }

  function mountActiveTabContent() {
    if (tabs.length === 0) return;
    const activeTab = tabs.find((t) => String(t.id) === activeTabId);
    if (!activeTab || activeTab.content === undefined) return;
    body.replaceChildren();
    mountContentSlot(body, activeTab.content, handle);
  }

  function setVisible(next) {
    visible = Boolean(next);
    syncState();
  }

  function setCollapsed(next, emit = false) {
    const val = Boolean(next);
    if (val === collapsed) return;
    collapsed = val;
    syncState();
    if (emit) options.onCollapse?.(collapsed);
  }

  function setTab(id, emit = false) {
    const nextId = String(id);
    const tab = tabs.find((t) => String(t.id) === nextId);
    if (!tab) return;
    const changed = nextId !== activeTabId;
    activeTabId = nextId;
    syncState();
    if (changed) {
      mountActiveTabContent();
      tab.onSelect?.(handle);
      if (emit) options.onTabChange?.(activeTabId, tab);
    }
  }

  function destroy() {
    panel.remove?.();
    if (setHostRelative && el.style) {
      el.style.position = prevInlinePosition;
    }
  }

  const handle = {
    element: panel,
    body,
    setVisible,
    setCollapsed,
    setTab,
    getVisible: () => visible,
    getCollapsed: () => collapsed,
    getTab: () => activeTabId,
    destroy,
  };

  if (options.content !== undefined) {
    mountContentSlot(body, options.content, handle);
  } else if (tabs.length > 0) {
    mountActiveTabContent();
  }

  syncState();
  el.appendChild(panel);

  return handle;
}

function resolveKeepElements(keep, rootEl, doc) {
  if (!keep) return [];
  const list = Array.isArray(keep) ? keep : [keep];
  const seen = new Set();
  const resolved = [];
  for (const entry of list) {
    if (!entry) continue;
    if (typeof entry === 'string') {
      const fromRoot = rootEl?.querySelectorAll?.(entry);
      const matches =
        fromRoot && fromRoot.length > 0
          ? Array.from(fromRoot)
          : Array.from(doc?.querySelectorAll?.(entry) ?? []);
      for (const el of matches) {
        if (el && !seen.has(el)) {
          seen.add(el);
          resolved.push(el);
        }
      }
    } else if (isElementLike(entry)) {
      if (!seen.has(entry)) {
        seen.add(entry);
        resolved.push(entry);
      }
    }
  }
  return resolved;
}

const NON_INERT_TAGS = new Set(['SCRIPT', 'STYLE', 'LINK', 'META', 'TEMPLATE', 'NOSCRIPT', 'HEAD']);

function nodeContainsAny(parent, targets) {
  for (const target of targets) {
    if (target === parent) return true;
    if (typeof parent.contains === 'function' && parent.contains(target)) return true;
  }
  return false;
}

function applyInertBackground(rootEl, overlay, keptElements, doc, opts = {}) {
  const saved = [];
  const visited = new Set();
  const triggerEl = isElementLike(opts.trigger) ? opts.trigger : null;
  const protectedNodes = triggerEl
    ? [overlay, ...keptElements, triggerEl]
    : [overlay, ...keptElements];
  const keptSet = new Set(triggerEl ? [...keptElements, triggerEl] : keptElements);
  const walkDocument = opts.scope === 'document';

  function markSiblings(container) {
    const children = Array.from(container?.children ?? []);
    for (const child of children) {
      if (!child || child.nodeType !== 1 || visited.has(child)) continue;
      if (child === overlay || keptSet.has(child)) continue;
      if (NON_INERT_TAGS.has(String(child.tagName ?? '').toUpperCase())) continue;
      if (child.classList?.contains?.('mf-announcer')) continue;
      if (nodeContainsAny(child, protectedNodes)) {
        markSiblings(child);
        continue;
      }
      visited.add(child);
      const prevInert = Boolean(child.inert);
      const prevAriaHidden =
        typeof child.getAttribute === 'function' ? child.getAttribute('aria-hidden') : null;
      child.inert = true;
      child.setAttribute?.('aria-hidden', 'true');
      saved.push({ el: child, prevInert, prevAriaHidden });
    }
  }

  let ancestor = rootEl;
  while (ancestor) {
    markSiblings(ancestor);
    if (!walkDocument || ancestor === doc.body || ancestor === doc.documentElement) break;
    const parent = ancestor.parentElement ?? null;
    if (!parent || parent === doc.documentElement) break;
    ancestor = parent;
  }

  return saved;
}

function restoreInertBackground(saved) {
  for (const entry of saved) {
    entry.el.inert = entry.prevInert;
    if (entry.prevAriaHidden === null) {
      entry.el.removeAttribute?.('aria-hidden');
    } else {
      entry.el.setAttribute?.('aria-hidden', entry.prevAriaHidden);
    }
  }
}

/**
 * Open a full-page overlay inside `rootEl`, optionally keeping specified pinned elements
 * elevated above the backdrop (`z-index`) with Escape dismissal, background `inert`
 * isolation, and focus trap/restoration.
 */
export function openPageOverlay(rootEl, content, options = {}) {
  const doc = getDocument(rootEl);
  if (!rootEl || !doc || typeof doc.createElement !== 'function') {
    return {
      element: null,
      surface: null,
      backdrop: null,
      keptElements: [],
      close() {},
      destroy() {},
      isOpen: () => false,
    };
  }

  ensureOverlayStyles(doc);
  const win = getWindow(doc);
  const baseZ = Number.isFinite(options.zIndex) ? Number(options.zIndex) : 8000;
  const dismissCfg =
    options.dismiss === false
      ? { escape: false, backdrop: false }
      : {
          escape: options.dismiss?.escape !== false,
          backdrop: Boolean(options.dismiss?.backdrop),
        };
  const inertBackground = options.inertBackground !== false;
  const isViewportRoot = rootEl === doc.body || rootEl === doc.documentElement;
  const inertScope =
    options.inertScope === 'document' || options.inertScope === 'root'
      ? options.inertScope
      : isViewportRoot
        ? 'document'
        : 'root';
  const previousFocus = options.trigger ?? doc.activeElement ?? null;

  const prevRootPosition = rootEl.style?.position ?? '';
  let setRootRelative = false;
  if (!isViewportRoot && rootEl.style) {
    const computedPos = win?.getComputedStyle?.(rootEl)?.position;
    if (!prevRootPosition && (!computedPos || computedPos === 'static')) {
      rootEl.style.position = 'relative';
      setRootRelative = true;
    }
  }

  const overlay = doc.createElement('div');
  overlay.className = 'mf-page-overlay';
  if (options.className) {
    for (const cls of String(options.className).trim().split(/\s+/)) {
      if (cls) overlay.classList.add(cls);
    }
  }
  overlay.style.zIndex = String(baseZ);
  setDataAttr(overlay, 'fixed', 'data-fixed', isViewportRoot ? 'true' : 'false');

  const backdropEl = doc.createElement('div');
  backdropEl.className = 'mf-page-overlay-backdrop';
  backdropEl.style.zIndex = String(baseZ);
  if (options.backdrop === false) {
    setDataAttr(backdropEl, 'backdrop', 'data-backdrop', 'false');
  } else {
    setDataAttr(backdropEl, 'backdrop', 'data-backdrop', 'true');
    if (typeof options.backdrop === 'string') {
      backdropEl.style.background = options.backdrop;
    }
  }

  const surface = doc.createElement('div');
  surface.className = 'mf-page-overlay-surface';
  surface.style.zIndex = String(baseZ + 1);
  surface.tabIndex = -1;

  overlay.appendChild(backdropEl);
  overlay.appendChild(surface);

  const keptElements = resolveKeepElements(options.keep, rootEl, doc);
  const savedKept = keptElements.map((el) => {
    const prevZ = el.style?.zIndex ?? '';
    const prevPos = el.style?.position ?? '';
    const computedPos = win?.getComputedStyle?.(el)?.position;
    const hadClass = Boolean(el.classList?.contains?.('mf-overlay-kept'));
    if (el.style) {
      if (!prevPos && (!computedPos || computedPos === 'static')) {
        el.style.position = 'relative';
      }
      el.style.zIndex = String(baseZ + 2);
    }
    el.classList?.add?.('mf-overlay-kept');
    setDataAttr(el, 'mfOverlayKept', 'data-mf-overlay-kept', 'true');
    return { el, prevZ, prevPos, hadClass };
  });

  let open = true;
  let releaseFocus = () => {};
  let savedInert = [];

  const onBackdropClick = () => {
    if (open && dismissCfg.backdrop) close();
  };

  const onWindowKeyDown = (event) => {
    if (!open || !dismissCfg.escape) return;
    if (event.key === 'Escape') {
      event.preventDefault?.();
      event.stopPropagation?.();
      close();
    }
  };

  function close() {
    if (!open) return;
    open = false;
    backdropEl.removeEventListener?.('click', onBackdropClick);
    win?.removeEventListener?.('keydown', onWindowKeyDown, true);
    for (const entry of savedKept) {
      if (entry.el.style) {
        entry.el.style.zIndex = entry.prevZ;
        entry.el.style.position = entry.prevPos;
      }
      if (!entry.hadClass) entry.el.classList?.remove?.('mf-overlay-kept');
      removeDataAttr(entry.el, 'mfOverlayKept', 'data-mf-overlay-kept');
    }
    if (setRootRelative && rootEl.style) {
      rootEl.style.position = prevRootPosition;
    }
    restoreInertBackground(savedInert);
    savedInert = [];
    overlay.remove?.();
    releaseFocus();
    options.onClose?.();
  }

  const handle = {
    element: overlay,
    surface,
    backdrop: backdropEl,
    keptElements,
    close,
    destroy: close,
    isOpen: () => open,
  };

  mountContentSlot(surface, content, handle);
  rootEl.appendChild(overlay);
  if (inertBackground) {
    savedInert = applyInertBackground(rootEl, overlay, keptElements, doc, {
      scope: inertScope,
      trigger: options.trigger,
    });
  }

  backdropEl.addEventListener?.('click', onBackdropClick);
  if (dismissCfg.escape) {
    win?.addEventListener?.('keydown', onWindowKeyDown, true);
  }

  releaseFocus = bindDialogFocus(surface, previousFocus, {
    onClose: dismissCfg.escape ? close : undefined,
    label: options.ariaLabel ?? options.label ?? 'Overlay',
  });

  return handle;
}

function normalizeGroups(rawGroups) {
  if (!Array.isArray(rawGroups)) return [];
  return rawGroups.filter(Boolean).map((group, gIdx) => {
    const id = String(group.id ?? `group-${gIdx}`);
    const label = String(group.label ?? id);
    const palette = group.palette ?? null;
    const items = (Array.isArray(group.items) ? group.items : [])
      .filter(Boolean)
      .map((item, iIdx) => {
        const value = String(item.value ?? item.id ?? `${id}-${iIdx}`);
        return {
          ...item,
          id: String(item.id ?? value),
          value,
          label: String(item.label ?? value),
          subtitle: item.subtitle !== undefined ? String(item.subtitle) : '',
          disabled: Boolean(item.disabled),
        };
      });
    return { id, label, palette, items };
  });
}

/**
 * Mount a two-column categorized destination picker (categories on the left, items + instant
 * search filter on the right) built on `openPopover`, replacing native `<select>` menus.
 */
export function mountCategoryPicker(anchor, options = {}) {
  const doc = getDocument(anchor);
  let groups = normalizeGroups(options.groups);
  let selected =
    options.selected !== undefined && options.selected !== null ? String(options.selected) : null;
  const searchable = options.searchable !== false;
  const placeholder = String(options.placeholder ?? 'Search...');
  const emptyText = String(options.emptyText ?? 'No matching destinations');
  const onSelect = typeof options.onSelect === 'function' ? options.onSelect : () => {};
  const onClose = typeof options.onClose === 'function' ? options.onClose : () => {};

  let popoverHandle = null;
  let destroyed = false;

  if (isElementLike(anchor)) {
    anchor.setAttribute?.('aria-haspopup', 'dialog');
    anchor.setAttribute?.('aria-expanded', 'false');
  }

  function findGroupIndexForValue(list, val) {
    if (val === null) return 0;
    const idx = list.findIndex((g) => g.items.some((item) => item.value === val));
    return idx >= 0 ? idx : 0;
  }

  function filterGroups(queryText) {
    const q = String(queryText ?? '')
      .trim()
      .toLowerCase();
    if (!q) return groups;
    const result = [];
    for (const group of groups) {
      const groupMatches = group.label.toLowerCase().includes(q);
      const matchingItems = groupMatches
        ? group.items
        : group.items.filter(
            (item) =>
              item.label.toLowerCase().includes(q) ||
              item.value.toLowerCase().includes(q) ||
              item.subtitle.toLowerCase().includes(q),
          );
      if (matchingItems.length > 0) {
        result.push({ ...group, items: matchingItems });
      }
    }
    return result;
  }

  let renderLive = null;

  function open() {
    if (destroyed || !doc) return popoverHandle;
    if (popoverHandle && popoverHandle.isOpen()) return popoverHandle;

    let query = '';
    let visibleGroups = filterGroups(query);
    let activeGroupIdx = findGroupIndexForValue(visibleGroups, selected);
    let activeItemIdx = 0;
    let activeColumn = 'items';

    const syncInitialItemIdx = () => {
      const activeGroup = visibleGroups[activeGroupIdx];
      if (!activeGroup || activeGroup.items.length === 0) {
        activeItemIdx = -1;
        return;
      }
      const selIdx = activeGroup.items.findIndex((it) => it.value === selected && !it.disabled);
      if (selIdx >= 0) {
        activeItemIdx = selIdx;
        return;
      }
      activeItemIdx = activeGroup.items.findIndex((it) => !it.disabled);
    };
    syncInitialItemIdx();

    popoverHandle = openPopover(
      anchor,
      (body, api) => {
        const root = doc.createElement('div');
        root.className = 'mf-cat-picker';

        let searchInput = null;
        if (searchable) {
          const searchWrap = doc.createElement('div');
          searchWrap.className = 'mf-cat-picker-search-wrap';
          searchWrap.appendChild(makeIcon(doc, 'search', 12));
          searchInput = doc.createElement('input');
          searchInput.type = 'text';
          searchInput.className = 'mf-cat-picker-search';
          searchInput.placeholder = placeholder;
          searchInput.setAttribute('aria-label', placeholder);
          searchInput.value = query;
          searchWrap.appendChild(searchInput);
          root.appendChild(searchWrap);
        }

        const columns = doc.createElement('div');
        columns.className = 'mf-cat-picker-columns';

        const catsCol = doc.createElement('div');
        catsCol.className = 'mf-cat-picker-cats';
        catsCol.setAttribute('role', 'listbox');
        catsCol.setAttribute('aria-label', 'Categories');

        const itemsCol = doc.createElement('div');
        itemsCol.className = 'mf-cat-picker-items';
        itemsCol.setAttribute('role', 'listbox');
        itemsCol.setAttribute('aria-label', 'Items');

        columns.appendChild(catsCol);
        columns.appendChild(itemsCol);
        root.appendChild(columns);
        body.appendChild(root);

        /** @type {HTMLButtonElement[]} */
        let catButtons = [];
        /** @type {HTMLButtonElement[]} */
        let itemButtons = [];

        function selectItem(item, group) {
          if (!item || item.disabled) return;
          selected = item.value;
          onSelect(item.value, item, group);
          api.close();
        }

        function focusActiveButton() {
          if (activeColumn === 'categories') {
            catButtons[activeGroupIdx]?.focus?.({ preventScroll: true });
          } else if (activeItemIdx >= 0) {
            itemButtons[activeItemIdx]?.focus?.({ preventScroll: true });
          }
        }

        function renderColumns(moveFocus = false) {
          visibleGroups = filterGroups(query);
          if (visibleGroups.length === 0) {
            activeGroupIdx = -1;
            activeItemIdx = -1;
          } else {
            if (activeGroupIdx < 0 || activeGroupIdx >= visibleGroups.length) {
              activeGroupIdx = 0;
            }
            const curItems = visibleGroups[activeGroupIdx].items;
            if (
              activeItemIdx < 0 ||
              activeItemIdx >= curItems.length ||
              curItems[activeItemIdx]?.disabled
            ) {
              syncInitialItemIdx();
            }
          }

          catsCol.replaceChildren();
          itemsCol.replaceChildren();
          catButtons = [];
          itemButtons = [];

          visibleGroups.forEach((group, gIdx) => {
            const btn = doc.createElement('button');
            btn.type = 'button';
            btn.className = 'mf-cat-picker-cat';
            btn.setAttribute('role', 'option');
            setDataAttr(btn, 'groupId', 'data-group-id', group.id);
            const isActive = gIdx === activeGroupIdx;
            btn.setAttribute('aria-selected', String(isActive));
            btn.classList.toggle('is-active', isActive);
            btn.tabIndex = isActive ? 0 : -1;

            const palName = normalizePaletteName(group.palette);
            if (palName) {
              setDataAttr(btn, 'mfPalette', 'data-mf-palette', palName);
            } else if (typeof group.palette === 'string' && group.palette) {
              btn.style.setProperty('--cat-dot', group.palette);
            }

            if (group.palette) {
              const dot = doc.createElement('span');
              dot.className = 'mf-cat-picker-cat-dot';
              dot.setAttribute('aria-hidden', 'true');
              btn.appendChild(dot);
            }

            const lbl = doc.createElement('span');
            lbl.className = 'mf-cat-picker-cat-label';
            lbl.textContent = group.label;
            btn.appendChild(lbl);

            btn.addEventListener('click', () => {
              activeGroupIdx = gIdx;
              activeColumn = 'categories';
              syncInitialItemIdx();
              renderColumns(false);
            });

            catsCol.appendChild(btn);
            catButtons.push(btn);
          });

          const activeGroup = visibleGroups[activeGroupIdx];
          if (!activeGroup || activeGroup.items.length === 0) {
            const empty = doc.createElement('div');
            empty.className = 'mf-cat-picker-empty';
            empty.textContent = emptyText;
            itemsCol.appendChild(empty);
          } else {
            activeGroup.items.forEach((item, iIdx) => {
              const btn = doc.createElement('button');
              btn.type = 'button';
              btn.className = 'mf-cat-picker-item';
              btn.setAttribute('role', 'option');
              setDataAttr(btn, 'itemValue', 'data-item-value', item.value);
              const isSelected = item.value === selected;
              const isFocused = iIdx === activeItemIdx;
              btn.setAttribute('aria-selected', String(isSelected));
              btn.classList.toggle('is-selected', isSelected);
              btn.classList.toggle('is-focused', isFocused);
              btn.tabIndex = isFocused ? 0 : -1;
              if (item.disabled) {
                btn.disabled = true;
                btn.setAttribute('aria-disabled', 'true');
              }

              const lbl = doc.createElement('span');
              lbl.className = 'mf-cat-picker-item-label';
              lbl.textContent = item.label;
              btn.appendChild(lbl);

              if (item.subtitle) {
                const sub = doc.createElement('span');
                sub.className = 'mf-cat-picker-item-sub';
                sub.textContent = item.subtitle;
                btn.appendChild(sub);
              }

              if (isSelected) {
                btn.appendChild(makeIcon(doc, 'check', 11));
              }

              btn.addEventListener('click', () => selectItem(item, activeGroup));
              itemsCol.appendChild(btn);
              itemButtons.push(btn);
            });
          }

          if (moveFocus) focusActiveButton();
        }

        function stepEnabledItem(delta) {
          const activeGroup = visibleGroups[activeGroupIdx];
          if (!activeGroup || activeGroup.items.length === 0) return;
          const len = activeGroup.items.length;
          let idx = activeItemIdx < 0 ? (delta > 0 ? -1 : 0) : activeItemIdx;
          for (let tries = 0; tries < len; tries++) {
            idx = (idx + delta + len) % len;
            if (!activeGroup.items[idx].disabled) {
              activeItemIdx = idx;
              return;
            }
          }
        }

        const onKeyDown = (event) => {
          const inSearch = searchInput && doc.activeElement === searchInput;
          const key = event.key;

          if (key === 'Escape') {
            event.preventDefault?.();
            event.stopPropagation?.();
            api.close();
            return;
          }

          if (key === 'ArrowDown') {
            event.preventDefault?.();
            event.stopPropagation?.();
            if (inSearch) {
              activeColumn = 'items';
              if (activeItemIdx < 0) syncInitialItemIdx();
              renderColumns(true);
            } else if (activeColumn === 'categories') {
              if (visibleGroups.length > 0) {
                activeGroupIdx = (activeGroupIdx + 1) % visibleGroups.length;
                syncInitialItemIdx();
                renderColumns(true);
              }
            } else {
              stepEnabledItem(1);
              renderColumns(true);
            }
            return;
          }

          if (key === 'ArrowUp') {
            event.preventDefault?.();
            event.stopPropagation?.();
            if (inSearch) {
              activeColumn = 'items';
              stepEnabledItem(-1);
              renderColumns(true);
            } else if (activeColumn === 'categories') {
              if (visibleGroups.length > 0) {
                activeGroupIdx = (activeGroupIdx - 1 + visibleGroups.length) % visibleGroups.length;
                syncInitialItemIdx();
                renderColumns(true);
              }
            } else {
              stepEnabledItem(-1);
              renderColumns(true);
            }
            return;
          }

          if (key === 'ArrowRight') {
            if (inSearch) return;
            event.preventDefault?.();
            event.stopPropagation?.();
            activeColumn = 'items';
            if (activeItemIdx < 0) syncInitialItemIdx();
            renderColumns(true);
            return;
          }

          if (key === 'ArrowLeft') {
            if (inSearch) return;
            event.preventDefault?.();
            event.stopPropagation?.();
            activeColumn = 'categories';
            renderColumns(true);
            return;
          }

          if (key === 'Enter') {
            event.preventDefault?.();
            event.stopPropagation?.();
            if (activeColumn === 'categories' && !inSearch) {
              activeColumn = 'items';
              if (activeItemIdx < 0) syncInitialItemIdx();
              renderColumns(true);
              return;
            }
            const activeGroup = visibleGroups[activeGroupIdx];
            const item = activeGroup?.items?.[activeItemIdx];
            if (item && !item.disabled) {
              selectItem(item, activeGroup);
            }
          }
        };

        root.addEventListener('keydown', onKeyDown);

        if (searchInput) {
          searchInput.addEventListener('input', () => {
            query = searchInput.value;
            activeGroupIdx = 0;
            activeItemIdx = 0;
            renderColumns(false);
          });
        }

        renderLive = () => renderColumns(false);
        renderColumns(false);

        if (searchInput) {
          searchInput.focus?.({ preventScroll: true });
        } else {
          focusActiveButton();
        }
      },
      {
        placement: options.placement ?? 'bottom-start',
        offset: options.offset ?? 6,
        portalRoot: options.portalRoot,
        className: options.className,
        role: 'dialog',
        ariaLabel: options.ariaLabel ?? 'Category picker',
        autoFocus: false,
        ignoreOutsideEl: isElementLike(anchor) ? anchor : null,
        onClose: () => {
          renderLive = null;
          popoverHandle = null;
          if (isElementLike(anchor)) {
            anchor.setAttribute?.('aria-expanded', 'false');
          }
          onClose();
        },
      },
    );

    if (isElementLike(anchor)) {
      anchor.setAttribute?.('aria-expanded', 'true');
    }
    return popoverHandle;
  }

  function close() {
    if (popoverHandle && popoverHandle.isOpen()) {
      popoverHandle.close();
    }
  }

  function setGroups(nextGroups) {
    groups = normalizeGroups(nextGroups);
    renderLive?.();
  }

  function setSelected(nextValue) {
    selected = nextValue !== undefined && nextValue !== null ? String(nextValue) : null;
    renderLive?.();
  }

  const onAnchorClick = () => {
    if (destroyed) return;
    if (popoverHandle && popoverHandle.isOpen()) close();
    else open();
  };

  if (isElementLike(anchor)) {
    anchor.addEventListener?.('click', onAnchorClick);
  }

  function destroy() {
    if (destroyed) return;
    destroyed = true;
    close();
    if (isElementLike(anchor)) {
      anchor.removeEventListener?.('click', onAnchorClick);
      anchor.removeAttribute?.('aria-expanded');
    }
  }

  return {
    open,
    close,
    isOpen: () => Boolean(popoverHandle?.isOpen()),
    setGroups,
    setSelected,
    getSelected: () => selected,
    destroy,
  };
}
