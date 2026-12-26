// @ts-self-types="./layout-primitives.d.ts"
// Layout grammar primitives for @shamanicarts/manifold/ui:
// - `mountSpineSection`: rotated vertical spine label, palette accent, power toggle, collapse-to-titlebar
// - `mountTabRail`: horizontal/vertical ARIA tablist with live mini-canvas activity indicators
// - `mountScrollRegion`: edge-fade scroll container driven by scroll position + ResizeObserver
// Pure DOM + `--mf-*` semantic theme tokens; zero dependencies, zero emoji.

import { ICON_PATHS } from './icons.js';
import { observeResize, onThemeChange } from './theme.js';
import { PALETTE_ALIASES } from './ui-spec.generated.js';

const SVG_NS = 'http://www.w3.org/2000/svg';
const LAYOUT_STYLE_ID = 'mf-layout-primitives-style';
const PALETTE_KEYS = new Set(['blue', 'cyan', 'violet', 'pink', 'amber', 'green', 'red']);

const LAYOUT_CSS = `
/* ── Palette token mappings (follows all 28 themes live) ─────────────────── */
[data-mf-palette='blue'] {
  --lp-accent: var(--mf-palette-blue);
  --lp-accent-bg: var(--mf-blue-bg);
}
[data-mf-palette='cyan'] {
  --lp-accent: var(--mf-palette-cyan);
  --lp-accent-bg: var(--mf-cyan-bg);
}
[data-mf-palette='violet'] {
  --lp-accent: var(--mf-palette-violet);
  --lp-accent-bg: var(--mf-violet-bg);
}
[data-mf-palette='pink'] {
  --lp-accent: var(--mf-palette-pink);
  --lp-accent-bg: var(--mf-pink-bg);
}
[data-mf-palette='amber'] {
  --lp-accent: var(--mf-palette-amber);
  --lp-accent-bg: var(--mf-amber-bg);
}
[data-mf-palette='green'] {
  --lp-accent: var(--mf-palette-green);
  --lp-accent-bg: var(--mf-green-bg);
}
[data-mf-palette='red'] {
  --lp-accent: var(--mf-palette-red);
  --lp-accent-bg: var(--mf-red-bg);
}

/* ── Spine section ───────────────────────────────────────────────────────── */
.mf-spine-section {
  --spine-w: 28px;
  display: flex;
  flex-direction: row;
  align-items: stretch;
  min-width: var(--spine-w);
  min-height: 84px;
  box-sizing: border-box;
  background: var(--mf-surface);
  border: 1px solid var(--mf-border);
  border-radius: var(--mf-radius-card);
  color: var(--mf-text);
  font-family: var(--mf-font);
  overflow: hidden;
}
.mf-spine-section[data-collapsed='true'] {
  width: var(--spine-w);
  min-width: var(--spine-w);
  max-width: var(--spine-w);
  flex: 0 0 auto;
}
.mf-spine-section[data-enabled='false'] {
  border-color: var(--mf-border);
  background: var(--mf-surface-disabled, var(--mf-surface-alt));
}
.mf-spine-rail {
  width: var(--spine-w);
  min-width: var(--spine-w);
  flex: 0 0 var(--spine-w);
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding: 5px 2px;
  box-sizing: border-box;
  background: var(--lp-accent-bg, var(--mf-surface-alt));
  border-right: 1px solid var(--mf-border);
  box-shadow: inset 3px 0 0 var(--lp-accent, var(--mf-accent));
  user-select: none;
}
.mf-spine-section[data-collapsed='true'] .mf-spine-rail {
  border-right: none;
}
.mf-spine-section[data-enabled='false'] .mf-spine-rail {
  box-shadow: inset 3px 0 0 var(--mf-border-strong);
  background: var(--mf-surface-alt);
}
.mf-spine-power,
.mf-spine-collapse {
  appearance: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 20px;
  height: 20px;
  padding: 0;
  border: 1px solid transparent;
  border-radius: var(--mf-radius-control);
  background: transparent;
  color: var(--mf-text-muted);
  cursor: pointer;
  flex-shrink: 0;
}
.mf-spine-power[aria-checked='true'] {
  color: var(--lp-accent, var(--mf-accent));
  background: color-mix(in srgb, var(--lp-accent, var(--mf-accent)) 16%, transparent);
  border-color: color-mix(in srgb, var(--lp-accent, var(--mf-accent)) 45%, transparent);
}
.mf-spine-power:hover,
.mf-spine-collapse:hover {
  color: var(--mf-text);
  background: var(--mf-control-hover);
}
.mf-spine-label-btn {
  appearance: none;
  flex: 1 1 auto;
  min-height: 0;
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 4px 0;
  border: none;
  background: transparent;
  color: var(--mf-text);
  cursor: pointer;
  overflow: hidden;
}
.mf-spine-section[data-enabled='false'] .mf-spine-label-btn {
  color: var(--mf-ink-disabled, var(--mf-text-muted));
}
.mf-spine-label {
  display: inline-block;
  writing-mode: vertical-rl;
  transform: rotate(180deg);
  font-size: 10px;
  font-weight: 700;
  letter-spacing: 0.1em;
  text-transform: uppercase;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
:root[data-mf-focus-modality='keyboard'] .mf-spine-power:focus-visible,
:root[data-mf-focus-modality='keyboard'] .mf-spine-collapse:focus-visible,
:root[data-mf-focus-modality='keyboard'] .mf-spine-label-btn:focus-visible {
  outline: 2px solid var(--mf-focus);
  outline-offset: -1px;
}
.mf-spine-body {
  flex: 1 1 auto;
  min-width: 0;
  min-height: 0;
  padding: var(--mf-card-pad, 8px);
  box-sizing: border-box;
  overflow: hidden;
}
.mf-spine-section[data-collapsed='true'] .mf-spine-body {
  display: none;
}
.mf-spine-section[data-enabled='false'] .mf-spine-body {
  color: var(--mf-ink-disabled, var(--mf-text-muted));
  border-color: var(--mf-border);
}
[data-mf-surface='well'] .mf-spine-section[data-enabled='false'] .mf-spine-label-btn,
[data-mf-surface='well'] .mf-spine-section[data-enabled='false'] .mf-spine-body,
.mf-spine-section[data-enabled='false'] [data-mf-surface='well'] {
  color: var(--mf-well-ink-disabled, var(--mf-well-text-muted));
}

/* ── Tab rail with live mini-canvas activity indicators ──────────────────── */
.mf-tab-rail {
  display: flex;
  gap: 3px;
  padding: 3px;
  box-sizing: border-box;
  background: var(--mf-surface-alt, var(--mf-surface));
  border: 1px solid var(--mf-border);
  border-radius: var(--mf-radius-card);
  font-family: var(--mf-font);
}
.mf-tab-rail[data-orientation='horizontal'] {
  flex-direction: row;
  align-items: stretch;
}
.mf-tab-rail[data-orientation='vertical'] {
  flex-direction: column;
  align-items: stretch;
}
.mf-tab-rail-item {
  appearance: none;
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 4px 8px;
  border: 1px solid transparent;
  border-radius: var(--mf-radius-control);
  background: transparent;
  color: var(--mf-text-muted);
  font-family: var(--mf-font);
  font-size: 11px;
  font-weight: 600;
  cursor: pointer;
  min-width: 0;
  text-align: left;
}
.mf-tab-rail-item:hover:not([disabled]) {
  color: var(--mf-text);
  background: var(--mf-control-hover);
}
.mf-tab-rail-item[aria-selected='true'] {
  color: var(--mf-text);
  background: var(--mf-control-active, var(--mf-selection));
  border-color: var(--lp-accent, var(--mf-selection-border));
  box-shadow: inset 0 -2px 0 var(--lp-accent, var(--mf-accent));
}
.mf-tab-rail[data-orientation='vertical'] .mf-tab-rail-item[aria-selected='true'] {
  box-shadow: inset 2px 0 0 var(--lp-accent, var(--mf-accent));
}
.mf-tab-rail-item[disabled] {
  color: var(--mf-ink-disabled, var(--mf-text-muted));
  border-color: var(--mf-border);
  background: var(--mf-surface-disabled, transparent);
  cursor: not-allowed;
}
[data-mf-surface='well'] .mf-tab-rail-item[disabled] {
  color: var(--mf-well-ink-disabled, var(--mf-well-text-muted));
  border-color: var(--mf-well-border, var(--mf-border));
}
.mf-tab-rail-item[disabled] .mf-tab-rail-badge {
  color: var(--mf-well-ink-disabled, var(--mf-well-text-muted));
  border-color: var(--mf-border);
}
:root[data-mf-focus-modality='keyboard'] .mf-tab-rail-item:focus-visible {
  outline: 2px solid var(--mf-focus);
  outline-offset: -1px;
}
.mf-tab-rail-indicator {
  display: block;
  flex-shrink: 0;
  border-radius: var(--mf-radius-well);
  background: var(--mf-surface-well);
  border: 1px solid var(--mf-border-subtle);
}
.mf-tab-rail-label {
  flex: 1 1 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.mf-tab-rail-badge {
  font-size: 9.5px;
  font-family: var(--mf-mono);
  font-weight: 700;
  padding: 1px 5px;
  border-radius: 999px;
  background: var(--mf-surface-well);
  color: var(--lp-accent, var(--mf-well-accent, var(--mf-accent)));
  border: 1px solid var(--mf-border);
  flex-shrink: 0;
}

/* ── Scroll region with edge fade masks ──────────────────────────────────── */
.mf-scroll-region {
  --scroll-fade-size: 20px;
  position: relative;
  display: flex;
  min-width: 0;
  min-height: 0;
  box-sizing: border-box;
  overflow: hidden;
}
.mf-scroll-region-viewport {
  flex: 1 1 auto;
  min-width: 0;
  min-height: 0;
  box-sizing: border-box;
  scrollbar-width: none;
}
.mf-scroll-region-viewport::-webkit-scrollbar {
  width: 4px;
  height: 4px;
}
.mf-scroll-region-viewport::-webkit-scrollbar-track {
  background: transparent;
}
.mf-scroll-region-viewport::-webkit-scrollbar-thumb {
  background: var(--mf-border-strong);
  border-radius: var(--mf-radius-control);
}
.mf-scroll-region[data-axis='y'] > .mf-scroll-region-viewport {
  overflow-y: auto;
  overflow-x: hidden;
}
.mf-scroll-region[data-axis='x'] > .mf-scroll-region-viewport {
  overflow-x: auto;
  overflow-y: hidden;
}
.mf-scroll-region[data-axis='both'] > .mf-scroll-region-viewport {
  overflow: auto;
}
.mf-scroll-region[data-snap='card'][data-axis='y'] > .mf-scroll-region-viewport {
  scroll-snap-type: y proximity;
  scroll-padding-block: 8px;
}
.mf-scroll-region[data-snap='card'][data-axis='x'] > .mf-scroll-region-viewport {
  scroll-snap-type: x proximity;
  scroll-padding-inline: 8px;
}
.mf-scroll-region[data-snap='card'][data-axis='both'] > .mf-scroll-region-viewport {
  scroll-snap-type: both proximity;
  scroll-padding: 8px;
}
.mf-scroll-region[data-snap='card']:not([data-snap-selector]) > .mf-scroll-region-viewport > *,
.mf-scroll-region[data-snap='card'] [data-mf-snap-item='true'] {
  scroll-snap-align: start;
}
.mf-scroll-region[data-indicator='bar'] > .mf-scroll-region-viewport {
  scrollbar-width: thin;
  scrollbar-color: var(--mf-border-strong) transparent;
}
.mf-scroll-region[data-indicator='bar'] > .mf-scroll-region-viewport::-webkit-scrollbar {
  width: 5px;
  height: 5px;
}
.mf-scroll-region[data-indicator='bar'] > .mf-scroll-region-viewport::-webkit-scrollbar-track {
  background: transparent;
}
.mf-scroll-region[data-indicator='bar'] > .mf-scroll-region-viewport::-webkit-scrollbar-thumb {
  background: var(--mf-border-strong);
  border-radius: 999px;
}
.mf-scroll-region[data-fade='gutter'][data-axis='y'] > .mf-scroll-region-viewport {
  padding-block: var(--scroll-fade-size, 8px);
}
.mf-scroll-region[data-fade='gutter'][data-axis='x'] > .mf-scroll-region-viewport {
  padding-inline: var(--scroll-fade-size, 8px);
}
.mf-scroll-region[data-fade='gutter'][data-axis='both'] > .mf-scroll-region-viewport {
  padding: var(--scroll-fade-size, 8px);
}
.mf-scroll-region[data-fade='none']::before,
.mf-scroll-region[data-fade='none']::after {
  display: none;
  opacity: 0;
}
.mf-scroll-region-chip {
  position: absolute;
  z-index: 3;
  appearance: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 3px;
  padding: 2px 8px;
  border-radius: 999px;
  border: 1px solid var(--mf-well-border, var(--mf-border-strong));
  background: var(--mf-surface-well);
  color: var(--mf-well-text, var(--mf-text));
  font-family: var(--mf-font);
  font-size: 10px;
  font-weight: 600;
  line-height: 1.3;
  white-space: nowrap;
  cursor: pointer;
  box-shadow: 0 2px 8px var(--mf-shadow);
  transition: border-color 120ms ease, color 120ms ease;
}
.mf-scroll-region[data-axis='y'] > .mf-scroll-region-chip,
.mf-scroll-region[data-axis='both'] > .mf-scroll-region-chip {
  left: 50%;
  bottom: 4px;
  transform: translateX(-50%);
}
.mf-scroll-region[data-axis='x'] > .mf-scroll-region-chip {
  right: 4px;
  top: 50%;
  transform: translateY(-50%);
}
.mf-scroll-region-chip:hover {
  border-color: var(--mf-well-accent, var(--mf-accent));
  color: var(--mf-well-accent, var(--mf-accent));
}
:root[data-mf-focus-modality='keyboard'] .mf-scroll-region-chip:focus-visible {
  outline: 2px solid var(--mf-focus);
  outline-offset: 1px;
}
.mf-scroll-region-chip[hidden],
.mf-scroll-region-chip[data-visible='false'] {
  display: none;
}
.mf-scroll-region::before,
.mf-scroll-region::after {
  content: '';
  position: absolute;
  pointer-events: none;
  z-index: 2;
  opacity: 0;
  transition: opacity 120ms ease;
}
.mf-scroll-region[data-axis='y']::before,
.mf-scroll-region[data-axis='both']::before {
  left: 0;
  right: 0;
  top: 0;
  height: var(--scroll-fade-size);
  background: linear-gradient(180deg, var(--mf-surface) 0%, transparent 100%);
}
.mf-scroll-region[data-axis='y']::after,
.mf-scroll-region[data-axis='both']::after {
  left: 0;
  right: 0;
  bottom: 0;
  height: var(--scroll-fade-size);
  background: linear-gradient(0deg, var(--mf-surface) 0%, transparent 100%);
}
.mf-scroll-region[data-axis='x']::before {
  top: 0;
  bottom: 0;
  left: 0;
  width: var(--scroll-fade-size);
  background: linear-gradient(90deg, var(--mf-surface) 0%, transparent 100%);
}
.mf-scroll-region[data-axis='x']::after {
  top: 0;
  bottom: 0;
  right: 0;
  width: var(--scroll-fade-size);
  background: linear-gradient(270deg, var(--mf-surface) 0%, transparent 100%);
}
.mf-scroll-region[data-fade-start='true']::before {
  opacity: 1;
}
.mf-scroll-region[data-fade-end='true']::after {
  opacity: 1;
}
`;

function getDocument(node) {
  return node?.ownerDocument ?? globalThis.document ?? null;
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

function ensureLayoutStyles(doc) {
  if (!doc || typeof doc.createElement !== 'function') return;
  if (typeof doc.getElementById === 'function' && doc.getElementById(LAYOUT_STYLE_ID)) return;
  const host = doc.head ?? doc.documentElement ?? doc.body;
  if (!host || typeof host.appendChild !== 'function') return;
  const style = doc.createElement('style');
  style.id = LAYOUT_STYLE_ID;
  style.textContent = LAYOUT_CSS;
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

function applyPaletteAttr(el, palette) {
  if (!el) return;
  if (!palette) {
    removeDataAttr(el, 'mfPalette', 'data-mf-palette');
    el.style?.removeProperty?.('--lp-accent');
    el.style?.removeProperty?.('--lp-accent-bg');
    return;
  }
  if (typeof palette === 'string') {
    const key = palette.trim().toLowerCase();
    const mapped = PALETTE_KEYS.has(key) ? key : (PALETTE_ALIASES[key] ?? null);
    if (mapped) {
      setDataAttr(el, 'mfPalette', 'data-mf-palette', mapped);
      el.style?.removeProperty?.('--lp-accent');
      el.style?.removeProperty?.('--lp-accent-bg');
    } else {
      setDataAttr(el, 'mfPalette', 'data-mf-palette', key);
      el.style?.setProperty?.('--lp-accent', palette);
      el.style?.removeProperty?.('--lp-accent-bg');
    }
    return;
  }
  if (typeof palette === 'object') {
    const colour = palette.colour ?? palette.color;
    if (colour) el.style?.setProperty?.('--lp-accent', String(colour));
    if (palette.bg) el.style?.setProperty?.('--lp-accent-bg', String(palette.bg));
    setDataAttr(el, 'mfPalette', 'data-mf-palette', 'custom');
  }
}

function mountSlotContent(target, content, handle, existingChildren = []) {
  if (typeof content === 'function') {
    content(target, handle);
    return;
  }
  if (content && typeof content === 'object' && typeof content.nodeType === 'number') {
    target.appendChild(content);
    return;
  }
  if (content !== null && content !== undefined) {
    target.textContent = String(content);
    return;
  }
  for (const child of existingChildren) {
    target.appendChild(child);
  }
}

/**
 * Mount a collapsible spine section with a rotated vertical label on a palette-colored
 * left spine, integrated power/bypass toggle, and clean collapse-to-titlebar behavior.
 */
export function mountSpineSection(el, options = {}) {
  const doc = getDocument(el);
  if (!el || !doc || typeof doc.createElement !== 'function') {
    return {
      element: null,
      body: null,
      setEnabled() {},
      setCollapsed() {},
      setLabel() {},
      setPalette() {},
      getEnabled: () => true,
      getCollapsed: () => false,
      destroy() {},
    };
  }

  ensureLayoutStyles(doc);

  const existingChildren =
    options.content === undefined && Array.isArray(el.children) ? [...el.children] : [];

  let label = String(options.label ?? '');
  let enabled = options.enabled !== false;
  let collapsed = Boolean(options.collapsed);
  const onToggle = typeof options.onToggle === 'function' ? options.onToggle : () => {};
  const onCollapse = typeof options.onCollapse === 'function' ? options.onCollapse : () => {};

  const root = doc.createElement('section');
  root.className = 'mf-spine-section';
  if (options.className) {
    for (const cls of String(options.className).trim().split(/\s+/)) {
      if (cls) root.classList.add(cls);
    }
  }
  if (label) root.setAttribute('aria-label', label);

  const rail = doc.createElement('div');
  rail.className = 'mf-spine-rail';

  const powerBtn = doc.createElement('button');
  powerBtn.type = 'button';
  powerBtn.className = 'mf-spine-power';
  powerBtn.setAttribute('role', 'switch');
  powerBtn.appendChild(makeIcon(doc, 'power', 11));

  const labelBtn = doc.createElement('button');
  labelBtn.type = 'button';
  labelBtn.className = 'mf-spine-label-btn';
  const labelSpan = doc.createElement('span');
  labelSpan.className = 'mf-spine-label';
  labelBtn.appendChild(labelSpan);

  const collapseBtn = doc.createElement('button');
  collapseBtn.type = 'button';
  collapseBtn.className = 'mf-spine-collapse';

  rail.appendChild(powerBtn);
  rail.appendChild(labelBtn);
  rail.appendChild(collapseBtn);

  const body = doc.createElement('div');
  body.className = 'mf-spine-body';

  root.appendChild(rail);
  root.appendChild(body);

  function syncState() {
    labelSpan.textContent = label;
    if (label) root.setAttribute('aria-label', label);
    powerBtn.setAttribute('aria-label', `Toggle ${label || 'section'}`);
    powerBtn.setAttribute('aria-checked', String(enabled));
    setDataAttr(root, 'enabled', 'data-enabled', enabled ? 'true' : 'false');

    setDataAttr(root, 'collapsed', 'data-collapsed', collapsed ? 'true' : 'false');
    body.hidden = collapsed;
    if (collapsed) body.setAttribute('aria-hidden', 'true');
    else body.removeAttribute?.('aria-hidden');

    labelBtn.setAttribute('aria-expanded', String(!collapsed));
    labelBtn.setAttribute('aria-label', collapsed ? `Expand ${label}` : `Collapse ${label}`);
    collapseBtn.setAttribute('aria-expanded', String(!collapsed));
    collapseBtn.setAttribute('aria-label', collapsed ? `Expand ${label}` : `Collapse ${label}`);
    collapseBtn.replaceChildren(makeIcon(doc, collapsed ? 'chevron-right' : 'chevron-left', 11));
  }

  function setEnabled(next, emit = false) {
    const val = Boolean(next);
    if (val === enabled) return;
    enabled = val;
    syncState();
    if (emit) onToggle(enabled);
  }

  function setCollapsed(next, emit = false) {
    const val = Boolean(next);
    if (val === collapsed) return;
    collapsed = val;
    syncState();
    if (emit) onCollapse(collapsed);
  }

  function setLabel(nextLabel) {
    label = String(nextLabel ?? '');
    syncState();
  }

  function setPalette(nextPalette) {
    applyPaletteAttr(root, nextPalette);
  }

  const onPowerClick = () => setEnabled(!enabled, true);
  const onCollapseClick = () => setCollapsed(!collapsed, true);

  powerBtn.addEventListener('click', onPowerClick);
  labelBtn.addEventListener('click', onCollapseClick);
  collapseBtn.addEventListener('click', onCollapseClick);

  function destroy() {
    powerBtn.removeEventListener('click', onPowerClick);
    labelBtn.removeEventListener('click', onCollapseClick);
    collapseBtn.removeEventListener('click', onCollapseClick);
    root.remove?.();
  }

  const handle = {
    element: root,
    body,
    setEnabled,
    setCollapsed,
    setLabel,
    setPalette,
    getEnabled: () => enabled,
    getCollapsed: () => collapsed,
    destroy,
  };

  applyPaletteAttr(root, options.palette);
  mountSlotContent(body, options.content, handle, existingChildren);
  syncState();
  el.replaceChildren(root);

  return handle;
}

function normalizeTabRailItems(rawItems) {
  if (!Array.isArray(rawItems)) return [];
  return rawItems.filter(Boolean).map((item, idx) => ({
    ...item,
    id: String(item.id ?? `tab-${idx}`),
    label: String(item.label ?? item.id ?? `Tab ${idx + 1}`),
    palette: item.palette ?? null,
    badge: item.badge,
    disabled: Boolean(item.disabled),
    renderIndicator: typeof item.renderIndicator === 'function' ? item.renderIndicator : null,
  }));
}

/**
 * Mount a horizontal or vertical ARIA tab rail where each tab can render a live mini-canvas
 * activity indicator (e.g. envelope, LFO, or modulation curve preview).
 */
export function mountTabRail(el, options = {}) {
  const doc = getDocument(el);
  if (!el || !doc || typeof doc.createElement !== 'function') {
    return {
      element: null,
      repaintIndicators() {},
      setActive() {},
      getActive: () => null,
      getCanvas: () => null,
      setItems() {},
      destroy() {},
    };
  }

  ensureLayoutStyles(doc);

  const orientation = options.orientation === 'vertical' ? 'vertical' : 'horizontal';
  const indicatorWidth = Math.max(12, Math.round(Number(options.indicatorWidth) || 36));
  const indicatorHeight = Math.max(10, Math.round(Number(options.indicatorHeight) || 18));
  const onChange = typeof options.onChange === 'function' ? options.onChange : () => {};

  let items = normalizeTabRailItems(options.items);
  let activeId =
    options.activeId !== undefined && items.some((it) => it.id === String(options.activeId))
      ? String(options.activeId)
      : (items.find((it) => !it.disabled)?.id ?? items[0]?.id ?? null);

  const root = doc.createElement('div');
  root.className = 'mf-tab-rail';
  if (options.className) {
    for (const cls of String(options.className).trim().split(/\s+/)) {
      if (cls) root.classList.add(cls);
    }
  }
  root.setAttribute('role', 'tablist');
  root.setAttribute('aria-orientation', orientation);
  root.setAttribute('aria-label', String(options.ariaLabel ?? 'Tabs'));
  setDataAttr(root, 'orientation', 'data-orientation', orientation);

  /** @type {Map<string, HTMLButtonElement>} */
  const buttons = new Map();
  /** @type {Map<string, { canvas: HTMLCanvasElement, item: any }>} */
  const indicators = new Map();

  function repaintIndicators() {
    const dpr = Math.min(Number(globalThis.devicePixelRatio) || 1, 3);
    for (const [id, entry] of indicators) {
      const { canvas, item } = entry;
      if (!item.renderIndicator) continue;
      const width = Number(canvas.clientWidth) || indicatorWidth;
      const height = Number(canvas.clientHeight) || indicatorHeight;
      const pxW = Math.max(1, Math.round(width * dpr));
      const pxH = Math.max(1, Math.round(height * dpr));
      if (canvas.width !== pxW) canvas.width = pxW;
      if (canvas.height !== pxH) canvas.height = pxH;
      const ctx = canvas.getContext?.('2d') ?? null;
      if (ctx) {
        ctx.setTransform?.(dpr, 0, 0, dpr, 0, 0);
        ctx.clearRect?.(0, 0, width, height);
      }
      item.renderIndicator(canvas, ctx, {
        width,
        height,
        dpr,
        active: id === activeId,
        id,
      });
    }
  }

  function syncSelection() {
    for (const item of items) {
      const btn = buttons.get(item.id);
      if (!btn) continue;
      const selected = item.id === activeId;
      btn.setAttribute('aria-selected', String(selected));
      btn.tabIndex = selected ? 0 : -1;
      btn.classList.toggle('is-active', selected);
    }
  }

  function setActive(id, emit = false) {
    const nextId = String(id);
    const target = items.find((it) => it.id === nextId);
    if (!target || target.disabled) return;
    const changed = nextId !== activeId;
    activeId = nextId;
    syncSelection();
    repaintIndicators();
    if (changed && emit) {
      onChange(activeId, target);
    }
  }

  function moveBy(delta) {
    const enabledItems = items.filter((it) => !it.disabled);
    if (enabledItems.length === 0) return;
    const curIdx = enabledItems.findIndex((it) => it.id === activeId);
    const nextIdx = curIdx < 0 ? 0 : (curIdx + delta + enabledItems.length) % enabledItems.length;
    const next = enabledItems[nextIdx];
    setActive(next.id, true);
    buttons.get(next.id)?.focus?.({ preventScroll: true });
  }

  function moveToEdge(end) {
    const enabledItems = items.filter((it) => !it.disabled);
    if (enabledItems.length === 0) return;
    const next = end ? enabledItems[enabledItems.length - 1] : enabledItems[0];
    setActive(next.id, true);
    buttons.get(next.id)?.focus?.({ preventScroll: true });
  }

  const onKeyDown = (event) => {
    const key = event.key;
    const nextKey = orientation === 'vertical' ? 'ArrowDown' : 'ArrowRight';
    const prevKey = orientation === 'vertical' ? 'ArrowUp' : 'ArrowLeft';
    if (key === nextKey) {
      event.preventDefault?.();
      moveBy(1);
    } else if (key === prevKey) {
      event.preventDefault?.();
      moveBy(-1);
    } else if (key === 'Home') {
      event.preventDefault?.();
      moveToEdge(false);
    } else if (key === 'End') {
      event.preventDefault?.();
      moveToEdge(true);
    }
  };

  function buildTabs() {
    root.replaceChildren();
    buttons.clear();
    indicators.clear();

    for (const item of items) {
      const btn = doc.createElement('button');
      btn.type = 'button';
      btn.className = 'mf-tab-rail-item';
      btn.setAttribute('role', 'tab');
      setDataAttr(btn, 'tabId', 'data-tab-id', item.id);
      if (item.disabled) {
        btn.disabled = true;
        btn.setAttribute('aria-disabled', 'true');
      }
      if (item.palette) applyPaletteAttr(btn, item.palette);

      if (item.renderIndicator) {
        const canvas = doc.createElement('canvas');
        canvas.className = 'mf-tab-rail-indicator';
        canvas.width = indicatorWidth;
        canvas.height = indicatorHeight;
        canvas.style.width = `${indicatorWidth}px`;
        canvas.style.height = `${indicatorHeight}px`;
        canvas.setAttribute('aria-hidden', 'true');
        btn.appendChild(canvas);
        indicators.set(item.id, { canvas, item });
      }

      const labelEl = doc.createElement('span');
      labelEl.className = 'mf-tab-rail-label';
      labelEl.textContent = item.label;
      btn.appendChild(labelEl);

      if (item.badge !== undefined && item.badge !== null && item.badge !== '') {
        const badgeEl = doc.createElement('span');
        badgeEl.className = 'mf-tab-rail-badge';
        badgeEl.textContent = String(item.badge);
        btn.appendChild(badgeEl);
      }

      btn.addEventListener('click', () => setActive(item.id, true));
      root.appendChild(btn);
      buttons.set(item.id, btn);
    }

    if (activeId === null || !items.some((it) => it.id === activeId)) {
      activeId = items.find((it) => !it.disabled)?.id ?? items[0]?.id ?? null;
    }
    syncSelection();
    repaintIndicators();
  }

  root.addEventListener('keydown', onKeyDown);
  buildTabs();
  el.replaceChildren(root);

  const stopTheme = onThemeChange(() => repaintIndicators());
  const stopResize = observeResize(root, () => repaintIndicators());

  function setItems(nextItems) {
    items = normalizeTabRailItems(nextItems);
    buildTabs();
  }

  function destroy() {
    root.removeEventListener('keydown', onKeyDown);
    stopTheme();
    stopResize();
    buttons.clear();
    indicators.clear();
    root.remove?.();
  }

  return {
    element: root,
    repaintIndicators,
    setActive,
    getActive: () => activeId,
    getCanvas: (id) => indicators.get(String(id))?.canvas ?? null,
    setItems,
    destroy,
  };
}

/**
 * Mount a scroll container with clean edge fade masks (`data-fade-start` / `data-fade-end`),
 * optional card snapping (`snap: 'card'`, `snapSelector`), visible scroll affordance
 * (`indicator: 'bar' | 'chip'`), and gutter-safe fades (`fade: 'overlay' | 'gutter' | 'none'`).
 */
export function mountScrollRegion(el, options = {}) {
  const doc = getDocument(el);
  if (!el || !doc || typeof doc.createElement !== 'function') {
    return {
      element: null,
      viewport: null,
      chip: null,
      updateFades() {},
      refresh() {},
      scrollTo() {},
      destroy() {},
    };
  }

  ensureLayoutStyles(doc);

  const existingChildren =
    options.content === undefined && Array.isArray(el.children) ? [...el.children] : [];

  const axis = options.axis === 'x' || options.axis === 'both' ? options.axis : 'y';
  const snap = options.snap === 'card' ? 'card' : 'none';
  const snapSelector =
    typeof options.snapSelector === 'string' && options.snapSelector.trim()
      ? options.snapSelector.trim()
      : null;
  const indicator =
    options.indicator === 'bar' || options.indicator === 'chip' ? options.indicator : 'none';
  const fade = options.fade === 'gutter' || options.fade === 'none' ? options.fade : 'overlay';
  const defaultFadeSize = fade === 'gutter' ? 8 : 20;
  const fadeSize = Math.max(
    0,
    Math.round(Number.isFinite(options.fadeSize) ? Number(options.fadeSize) : defaultFadeSize),
  );

  const root = doc.createElement('div');
  root.className = 'mf-scroll-region';
  if (options.className) {
    for (const cls of String(options.className).trim().split(/\s+/)) {
      if (cls) root.classList.add(cls);
    }
  }
  setDataAttr(root, 'axis', 'data-axis', axis);
  setDataAttr(root, 'snap', 'data-snap', snap);
  if (snapSelector) {
    setDataAttr(root, 'snapSelector', 'data-snap-selector', snapSelector);
  }
  setDataAttr(root, 'indicator', 'data-indicator', indicator);
  setDataAttr(root, 'fade', 'data-fade', fade);
  root.style.setProperty('--scroll-fade-size', `${fadeSize}px`);
  if (options.ariaLabel) root.setAttribute('aria-label', String(options.ariaLabel));

  const viewport = doc.createElement('div');
  viewport.className = 'mf-scroll-region-viewport';
  root.appendChild(viewport);

  let chip = null;
  if (indicator === 'chip') {
    chip = doc.createElement('button');
    chip.type = 'button';
    chip.className = 'mf-scroll-region-chip';
    setDataAttr(chip, 'mfSurface', 'data-mf-surface', 'well');
    chip.hidden = true;
    setDataAttr(chip, 'visible', 'data-visible', 'false');
    root.appendChild(chip);
  }

  /** @type {Set<HTMLElement>} */
  const markedSnapItems = new Set();

  function querySnapItems() {
    if (snapSelector && typeof viewport.querySelectorAll === 'function') {
      try {
        return Array.from(viewport.querySelectorAll(snapSelector));
      } catch {
        return [];
      }
    }
    return Array.from(viewport.children ?? []);
  }

  function applySnapItems() {
    if (snap !== 'card' || !snapSelector) return;
    const matched = new Set(querySnapItems());
    for (const prev of [...markedSnapItems]) {
      if (!matched.has(prev)) {
        removeDataAttr(prev, 'mfSnapItem', 'data-mf-snap-item');
        if (prev.style) {
          prev.style.removeProperty?.('scroll-snap-align');
          if ('scrollSnapAlign' in prev.style) prev.style.scrollSnapAlign = '';
        }
        markedSnapItems.delete(prev);
      }
    }
    for (const item of matched) {
      setDataAttr(item, 'mfSnapItem', 'data-mf-snap-item', 'true');
      if (item.style) {
        item.style.setProperty?.('scroll-snap-align', 'start');
        item.style.scrollSnapAlign = 'start';
      }
      markedSnapItems.add(item);
    }
  }

  const EPS = 1;

  function measureClippedItems(scrollTop, scrollLeft, clientHeight, clientWidth) {
    const items = querySnapItems();
    if (items.length === 0) {
      return { clippedCount: 0, firstClippedStart: null };
    }
    const isHorizontal = axis === 'x';
    const scrollPos = isHorizontal ? scrollLeft : scrollTop;
    const clientExtent = isHorizontal ? clientWidth : clientHeight;

    // Prefer bounding rect comparison when viewport & items have real non-zero geometry.
    const vpRect =
      typeof viewport.getBoundingClientRect === 'function'
        ? viewport.getBoundingClientRect()
        : null;
    const vpExtent = vpRect
      ? isHorizontal
        ? Number(vpRect.width) || 0
        : Number(vpRect.height) || 0
      : 0;

    let rectClippedCount = 0;
    let rectFirstStart = null;
    let hasDistinctRects = false;
    if (vpRect && vpExtent > 0) {
      const vpStart = isHorizontal ? Number(vpRect.left) || 0 : Number(vpRect.top) || 0;
      const vpEnd = isHorizontal
        ? Number(vpRect.right) || vpStart + vpExtent
        : Number(vpRect.bottom) || vpStart + vpExtent;
      for (const item of items) {
        if (typeof item.getBoundingClientRect !== 'function') continue;
        const r = item.getBoundingClientRect();
        const itemExtent = isHorizontal ? Number(r.width) || 0 : Number(r.height) || 0;
        if (itemExtent <= 0) continue;
        const itemStart = isHorizontal ? Number(r.left) || 0 : Number(r.top) || 0;
        const itemEnd = isHorizontal
          ? Number(r.right) || itemStart + itemExtent
          : Number(r.bottom) || itemStart + itemExtent;
        if (itemEnd > vpEnd + 2) {
          hasDistinctRects = true;
          rectClippedCount += 1;
          if (rectFirstStart === null) {
            rectFirstStart = Math.max(0, scrollPos + (itemStart - vpStart));
          }
        }
      }
    }
    if (hasDistinctRects) {
      return { clippedCount: rectClippedCount, firstClippedStart: rectFirstStart };
    }

    // Fallback to offsetTop/offsetHeight (or offsetLeft/offsetWidth) when available.
    const hasOffsetLayout = items.some((it) => {
      const off = isHorizontal ? Number(it.offsetLeft) : Number(it.offsetTop);
      return Number.isFinite(off) && off > 0;
    });
    if (hasOffsetLayout && clientExtent > 0) {
      let clippedCount = 0;
      let firstClippedStart = null;
      const visibleEnd = scrollPos + clientExtent;
      for (const item of items) {
        const start = Number(isHorizontal ? item.offsetLeft : item.offsetTop) || 0;
        const size =
          Number(
            isHorizontal
              ? item.offsetWidth || item.clientWidth
              : item.offsetHeight || item.clientHeight,
          ) || 0;
        if (size <= 0) continue;
        if (start + size > visibleEnd + 2) {
          clippedCount += 1;
          if (firstClippedStart === null) {
            firstClippedStart = start;
          }
        }
      }
      return { clippedCount, firstClippedStart };
    }

    return { clippedCount: 0, firstClippedStart: null };
  }

  let lastFirstClippedStart = null;

  function updateFades() {
    const scrollTop = Number(viewport.scrollTop) || 0;
    const scrollLeft = Number(viewport.scrollLeft) || 0;
    const clientHeight = Number(viewport.clientHeight) || 0;
    const scrollHeight = Number(viewport.scrollHeight) || 0;
    const clientWidth = Number(viewport.clientWidth) || 0;
    const scrollWidth = Number(viewport.scrollWidth) || 0;

    const yStart = scrollTop > EPS;
    const yEnd = scrollHeight > clientHeight + EPS && scrollTop + clientHeight < scrollHeight - EPS;
    const xStart = scrollLeft > EPS;
    const xEnd = scrollWidth > clientWidth + EPS && scrollLeft + clientWidth < scrollWidth - EPS;

    const canScrollStart = axis === 'x' ? xStart : axis === 'y' ? yStart : yStart || xStart;
    const canScrollEnd = axis === 'x' ? xEnd : axis === 'y' ? yEnd : yEnd || xEnd;
    const fadeStart = fade !== 'none' && canScrollStart;
    const fadeEnd = fade !== 'none' && canScrollEnd;

    setDataAttr(root, 'fadeStart', 'data-fade-start', fadeStart ? 'true' : 'false');
    setDataAttr(root, 'fadeEnd', 'data-fade-end', fadeEnd ? 'true' : 'false');
    setDataAttr(
      root,
      'fadeYStart',
      'data-fade-y-start',
      fade !== 'none' && yStart ? 'true' : 'false',
    );
    setDataAttr(root, 'fadeYEnd', 'data-fade-y-end', fade !== 'none' && yEnd ? 'true' : 'false');
    setDataAttr(
      root,
      'fadeXStart',
      'data-fade-x-start',
      fade !== 'none' && xStart ? 'true' : 'false',
    );
    setDataAttr(root, 'fadeXEnd', 'data-fade-x-end', fade !== 'none' && xEnd ? 'true' : 'false');

    const { clippedCount, firstClippedStart } = canScrollEnd
      ? measureClippedItems(scrollTop, scrollLeft, clientHeight, clientWidth)
      : { clippedCount: 0, firstClippedStart: null };
    lastFirstClippedStart = firstClippedStart;

    if (chip) {
      chip.hidden = !canScrollEnd;
      setDataAttr(chip, 'visible', 'data-visible', canScrollEnd ? 'true' : 'false');
      const arrow = axis === 'x' ? '\u25B8' : '\u25BE';
      const label = clippedCount > 0 ? `${arrow} ${clippedCount} more` : `${arrow} More`;
      chip.textContent = label;
      chip.setAttribute(
        'aria-label',
        clippedCount > 0 ? `Scroll to ${clippedCount} more items` : 'Scroll for more',
      );
    }

    return {
      fadeStart,
      fadeEnd,
      canScrollStart,
      canScrollEnd,
      clippedCount,
      xStart,
      xEnd,
      yStart,
      yEnd,
    };
  }

  function refresh() {
    applySnapItems();
    return updateFades();
  }

  function scrollTo(optionsOrX, maybeY) {
    if (optionsOrX && typeof optionsOrX === 'object') {
      if (typeof viewport.scrollTo === 'function') {
        viewport.scrollTo(optionsOrX);
      }
      if (Number.isFinite(optionsOrX.top)) viewport.scrollTop = Number(optionsOrX.top);
      if (Number.isFinite(optionsOrX.left)) viewport.scrollLeft = Number(optionsOrX.left);
    } else {
      const left = Number.isFinite(optionsOrX) ? Number(optionsOrX) : viewport.scrollLeft || 0;
      const top = Number.isFinite(maybeY) ? Number(maybeY) : viewport.scrollTop || 0;
      if (typeof viewport.scrollTo === 'function') {
        viewport.scrollTo(left, top);
      }
      viewport.scrollLeft = left;
      viewport.scrollTop = top;
    }
    updateFades();
  }

  const onChipClick = () => {
    const isHorizontal = axis === 'x';
    const scrollPos = Number(isHorizontal ? viewport.scrollLeft : viewport.scrollTop) || 0;
    const clientExtent = Number(isHorizontal ? viewport.clientWidth : viewport.clientHeight) || 0;
    const scrollExtent = Number(isHorizontal ? viewport.scrollWidth : viewport.scrollHeight) || 0;
    const maxScroll = Math.max(0, scrollExtent - clientExtent);
    const pageTarget = Math.min(maxScroll, scrollPos + Math.max(1, clientExtent));
    const target =
      lastFirstClippedStart !== null && lastFirstClippedStart > scrollPos + 2
        ? Math.min(maxScroll, lastFirstClippedStart)
        : pageTarget;
    scrollTo(
      isHorizontal ? { left: target, behavior: 'smooth' } : { top: target, behavior: 'smooth' },
    );
  };

  const onScroll = () => updateFades();
  viewport.addEventListener('scroll', onScroll, { passive: true });
  chip?.addEventListener('click', onChipClick);

  const handle = {
    element: root,
    viewport,
    chip,
    updateFades,
    refresh,
    scrollTo,
    destroy,
  };

  mountSlotContent(viewport, options.content, handle, existingChildren);
  el.replaceChildren(root);

  let mutationObserver = null;
  const MutationObsCtor = doc.defaultView?.MutationObserver ?? globalThis.MutationObserver;
  if (typeof MutationObsCtor === 'function' && (snapSelector || indicator === 'chip')) {
    try {
      mutationObserver = new MutationObsCtor(() => {
        refresh();
      });
      mutationObserver.observe(viewport, {
        childList: true,
        subtree: Boolean(snapSelector),
      });
    } catch {
      mutationObserver = null;
    }
  }

  const stopResizeViewport = observeResize(viewport, updateFades);
  const stopResizeRoot = observeResize(root, updateFades);
  refresh();

  function destroy() {
    viewport.removeEventListener('scroll', onScroll);
    chip?.removeEventListener('click', onChipClick);
    mutationObserver?.disconnect?.();
    mutationObserver = null;
    markedSnapItems.clear();
    stopResizeViewport();
    stopResizeRoot();
    root.remove?.();
  }

  return handle;
}
