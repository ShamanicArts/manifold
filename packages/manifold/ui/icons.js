// @ts-self-types="./icons.d.ts"
// Zero-dependency geometric studio SVG icon set for @shamanicarts/manifold-ui-web.
// Monochrome 24x24 viewBox, stroke="currentColor", 1.75px stroke — replaces color emoji
// across both HTML chrome (`iconSvg`, `createIcon`) and Canvas2D widgets (`drawIcon`).

const SVG_NS = 'http://www.w3.org/2000/svg';

/**
 * Each icon is a list of SVG `d` path strings on a 24x24 coordinate grid.
 * Using pure path data lets the exact same geometry render via `<svg>` AND Canvas2D `Path2D`.
 */
export const ICON_PATHS = Object.freeze({
  play: ['M6 4l14 8-14 8V4z'],
  pause: ['M6 4h4v16H6z', 'M14 4h4v16h-4z'],
  stop: ['M5 5h14v14H5z'],
  record: ['M12 5a7 7 0 1 0 0 14 7 7 0 1 0 0-14z'],
  loop: ['M17 2l4 4-4 4', 'M3 11V9a4 4 0 0 1 4-4h14', 'M7 22l-4-4 4-4', 'M21 13v2a4 4 0 0 1-4 4H3'],
  metronome: ['M6 20l4-16h4l4 16H6z', 'M12 16l5-9', 'M9 12h6'],
  dice: [
    'M4 5a1 1 0 0 1 1-1h14a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V5z',
    'M8.5 8.5h.01',
    'M15.5 8.5h.01',
    'M12 12h.01',
    'M8.5 15.5h.01',
    'M15.5 15.5h.01',
  ],
  lock: ['M5 11h14v9H5z', 'M8 11V7a4 4 0 0 1 8 0v4'],
  unlock: ['M5 11h14v9H5z', 'M8 11V7a4 4 0 0 1 7.6-1.7'],
  snowflake: [
    'M12 2v20',
    'M2 12h20',
    'M4.9 4.9l14.2 14.2',
    'M19.1 4.9L4.9 19.1',
    'M9 4l3 3 3-3',
    'M9 20l3-3 3 3',
  ],
  sun: [
    'M12 8a4 4 0 1 0 0 8 4 4 0 1 0 0-8z',
    'M12 2v2',
    'M12 20v2',
    'M4.93 4.93l1.41 1.41',
    'M17.66 17.66l1.41 1.41',
    'M2 12h2',
    'M20 12h2',
    'M4.93 19.07l1.41-1.41',
    'M17.66 6.34l1.41-1.41',
  ],
  moon: ['M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z'],
  sliders: [
    'M4 21v-7',
    'M4 10V3',
    'M12 21v-9',
    'M12 8V3',
    'M20 21v-5',
    'M20 12V3',
    'M2 14h4',
    'M10 8h4',
    'M18 16h4',
  ],
  scissors: [
    'M6 6a3 3 0 1 0 0 6 3 3 0 1 0 0-6z',
    'M6 12a3 3 0 1 0 0 6 3 3 0 1 0 0-6z',
    'M20 4L8.12 15.88',
    'M14.47 14.48L20 20',
    'M8.12 8.12L12 12',
  ],
  headphones: [
    'M3 18v-6a9 9 0 0 1 18 0v6',
    'M21 19a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3v5z',
    'M3 19a2 2 0 0 0 2 2h1a2 2 0 0 0 2-2v-3a2 2 0 0 0-2-2H3v5z',
  ],
  undo: ['M9 14L4 9l5-5', 'M4 9h10.5a5.5 5.5 0 0 1 0 11H11'],
  redo: ['M15 14l5-5-5-5', 'M20 9H9.5a5.5 5.5 0 0 0 0 11H13'],
  'chevron-down': ['M6 9l6 6 6-6'],
  'chevron-up': ['M18 15l-6-6-6 6'],
  'chevron-left': ['M15 18l-6-6 6-6'],
  'chevron-right': ['M9 18l6-6-6-6'],
  close: ['M18 6L6 18', 'M6 6l12 12'],
  settings: [
    'M12 9a3 3 0 1 0 0 6 3 3 0 1 0 0-6z',
    'M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.85 1 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z',
  ],
  power: ['M12 2v10', 'M18.36 6.64a9 9 0 1 1-12.73 0'],
  eye: ['M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7z', 'M12 9a3 3 0 1 0 0 6 3 3 0 1 0 0-6z'],
  'eye-off': [
    'M17.94 17.94A10.1 10.1 0 0 1 12 19c-6.5 0-10-7-10-7a18.4 18.4 0 0 1 5.06-5.94',
    'M9.9 4.24A9.1 9.1 0 0 1 12 4c6.5 0 10 7 10 7a18.5 18.5 0 0 1-2.16 3.19',
    'M2 2l20 20',
  ],
  layers: ['M12 2L2 7l10 5 10-5-10-5z', 'M2 17l10 5 10-5', 'M2 12l10 5 10-5'],
  volume: [
    'M11 5L6 9H2v6h4l5 4V5z',
    'M15.54 8.46a5 5 0 0 1 0 7.07',
    'M19.07 4.93a10 10 0 0 1 0 14.14',
  ],
  mute: ['M11 5L6 9H2v6h4l5 4V5z', 'M23 9l-6 6', 'M17 9l6 6'],
  midi: [
    'M12 3a9 9 0 1 0 0 18 9 9 0 1 0 0-18z',
    'M8 12h.01',
    'M12 8h.01',
    'M16 12h.01',
    'M9.5 9.5h.01',
    'M14.5 9.5h.01',
  ],
  folder: ['M3 6a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6z'],
  download: ['M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4', 'M7 10l5 5 5-5', 'M12 15V3'],
  upload: ['M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4', 'M17 8l-5-5-5 5', 'M12 3v12'],
  plus: ['M12 5v14', 'M5 12h14'],
  minus: ['M5 12h14'],
  grip: ['M9 6h.01', 'M9 12h.01', 'M9 18h.01', 'M15 6h.01', 'M15 12h.01', 'M15 18h.01'],
  maximize: ['M15 3h6v6', 'M9 21H3v-6', 'M21 3l-7 7', 'M3 21l7-7'],
  minimize: ['M4 14h6v6', 'M20 10h-6V4', 'M14 10l7-7', 'M3 21l7-7'],
  collapse: ['M15 18l-6-6 6-6', 'M19 4v16'],
  expand: ['M9 18l6-6-6-6', 'M5 4v16'],
  search: ['M11 4a7 7 0 1 0 0 14 7 7 0 1 0 0-14z', 'M21 21l-4.35-4.35'],
  waveform: ['M2 12h2l2-5 3 10 3-14 3 12 2-6 2 3h3'],
  keyboard: ['M3 6h18v12H3z', 'M7 6v7', 'M11 6v7', 'M15 6v7', 'M9 6v12', 'M13 6v12', 'M17 6v12'],
  speaker: ['M5 4h14v16H5z', 'M12 7h.01', 'M12 11a3.5 3.5 0 1 0 0 7 3.5 3.5 0 1 0 0-7z'],
  check: ['M20 6L9 17l-5-5'],
  warning: [
    'M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z',
    'M12 9v4',
    'M12 17h.01',
  ],
  spark: ['M13 2L3 14h9l-1 8 10-12h-9l1-8z'],
  shuffle: ['M16 3h5v5', 'M4 20L21 3', 'M21 16v5h-5', 'M15 15l6 6', 'M4 4l5 5'],
  trash: ['M3 6h18', 'M8 6V4h8v2', 'M19 6l-1 14H6L5 6', 'M10 11v6', 'M14 11v6'],
  copy: ['M9 9h11v11H9z', 'M5 15H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v1'],
  pin: [
    'M12 17v5',
    'M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16h14v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V6h1V4H8v2h1v4.76z',
  ],
  external: [
    'M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6',
    'M15 3h6v6',
    'M10 14L21 3',
  ],
});

export function listIcons() {
  return Object.keys(ICON_PATHS);
}

function escapeAttr(value) {
  return String(value ?? '')
    .replaceAll('&', '&amp;')
    .replaceAll('"', '&quot;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;');
}

/**
 * Render a monochrome geometric SVG icon string using `currentColor`.
 */
export function iconSvg(
  name,
  { size = 14, strokeWidth = 1.75, className = 'mf-icon', title = '', ariaHidden } = {},
) {
  const paths = ICON_PATHS[name];
  if (!paths) return '';
  const hidden = ariaHidden ?? !title;
  const cls = className ? ` class="${escapeAttr(className)}"` : '';
  const a11y = hidden
    ? ' aria-hidden="true" focusable="false"'
    : ` role="img" aria-label="${escapeAttr(title)}"`;
  const titleEl = title ? `<title>${escapeAttr(title)}</title>` : '';
  const body = paths.map((d) => `<path d="${d}"/>`).join('');
  return `<svg xmlns="${SVG_NS}" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="${strokeWidth}" stroke-linecap="round" stroke-linejoin="round"${cls}${a11y}>${titleEl}${body}</svg>`;
}

/**
 * Create a live `SVGSVGElement` DOM node for a Manifold studio icon.
 */
export function createIcon(
  name,
  { size = 14, strokeWidth = 1.75, className = 'mf-icon', title = '', ariaHidden } = {},
) {
  const paths = ICON_PATHS[name];
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('width', String(size));
  svg.setAttribute('height', String(size));
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('fill', 'none');
  svg.setAttribute('stroke', 'currentColor');
  svg.setAttribute('stroke-width', String(strokeWidth));
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  if (className) svg.setAttribute('class', className);
  const hidden = ariaHidden ?? !title;
  if (hidden) {
    svg.setAttribute('aria-hidden', 'true');
    svg.setAttribute('focusable', 'false');
  } else {
    svg.setAttribute('role', 'img');
    svg.setAttribute('aria-label', title);
    const t = document.createElementNS(SVG_NS, 'title');
    t.textContent = title;
    svg.appendChild(t);
  }
  if (paths) {
    for (const d of paths) {
      const p = document.createElementNS(SVG_NS, 'path');
      p.setAttribute('d', d);
      svg.appendChild(p);
    }
  }
  return svg;
}

const pathCache = new Map();

function getPath2DList(name) {
  if (typeof Path2D !== 'function') return null;
  let cached = pathCache.get(name);
  if (!cached) {
    const raw = ICON_PATHS[name];
    if (!raw) return null;
    cached = raw.map((d) => new Path2D(d));
    pathCache.set(name, cached);
  }
  return cached;
}

/**
 * Draw a Manifold studio icon directly onto a Canvas2D context (for canvas buttons/toggles).
 */
export function drawIcon(ctx, name, x, y, size, color, strokeWidth = 1.85) {
  const list = getPath2DList(name);
  if (!list || !ctx) return false;
  const scale = size / 24;
  ctx.save();
  ctx.translate(x, y);
  ctx.scale(scale, scale);
  ctx.strokeStyle = color;
  ctx.lineWidth = strokeWidth;
  ctx.lineCap = 'round';
  ctx.lineJoin = 'round';
  for (const path of list) {
    ctx.stroke(path);
  }
  ctx.restore();
  return true;
}
