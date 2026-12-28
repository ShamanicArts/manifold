// @ts-self-types="./knob-svg.d.ts"
// Pure-DOM + inline-SVG rotary knob renderer for Manifold's built-in hardware variants.
// Zero <canvas>, zero ResizeObserver, zero getComputedStyle(), zero hardcoded hex colours:
// all paint cascades through `--mf-*` / `--mc-*` CSS tokens and token-driven SVG gradients.

import {
  ensureDomControlStyles,
  svgEl,
  svgArcPathRad,
  applyControlPalette,
  resolveCssAccent,
} from './dom-primitives.js';
import { resolveCssModColour, resolveCssStereoModColours } from './modulation-visuals.js';

export const BUILT_IN_KNOB_VARIANTS = Object.freeze(
  new Set(['default', 'bevel-cap', 'arc-pill', 'mini-arc', 'hero-ring']),
);

const TWO_PI = Math.PI * 2;
const CX = 50;
const CY = 50;

function appendNode(parent, child) {
  if (!parent || !child) return child;
  if (typeof parent.appendChild === 'function') return parent.appendChild(child);
  parent.append?.(child);
  return child;
}

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const isFiniteNumber = (v) => typeof v === 'number' && Number.isFinite(v);

// All visual colour expressions resolve from CSS custom properties.
const INK = 'var(--mc-ink, var(--mf-ink, var(--mf-text)))';
const MUTED = 'var(--mc-muted, var(--mf-ink-muted, var(--mf-text-muted)))';
const DIM = 'var(--mc-dim, var(--mf-ink-dim, var(--mf-text-dim)))';
const DISABLED_COL = 'var(--mc-disabled, var(--mf-ink-disabled, var(--mf-text-muted)))';
const BORDER = 'var(--mc-border, var(--mf-border))';
const BORDER_STRONG = 'var(--mc-border-strong, var(--mf-border-strong, var(--mf-border)))';
const TRACK = 'var(--mc-track, var(--mf-surface-well, var(--mf-surface-alt)))';
const ACCENT =
  'var(--mc-effective-accent, var(--mc-accent, var(--mf-scope-accent, var(--mf-accent))))';
const CAP_SURFACE = 'var(--mc-bg, var(--mf-control, var(--mf-surface)))';
const CAP_HOVER = 'var(--mc-bg-hover, var(--mf-control-hover, var(--mc-bg)))';
const CAP_WELL = 'var(--mf-surface-well, var(--mf-bg, var(--mc-track)))';
const RAISE_HI = 'var(--mf-raise-hi, var(--mc-border-strong, var(--mf-border-strong)))';
const RAISE_LO = 'var(--mf-raise-lo, var(--mf-surface-well, var(--mf-bg)))';
const WARN = 'var(--mf-warn, var(--mf-amber, var(--mc-effective-accent, var(--mf-accent))))';

let instanceCounter = 0;

// ── Cached DOM/SVG mutation helpers ──────────────────────────────────────────

function createAttributeMutationCache() {
  const buckets = new WeakMap();

  return function setAttr(el, name, value) {
    if (!el) return;
    const str = value === null || value === undefined ? null : String(value);
    let bucket = buckets.get(el);
    if (!bucket) {
      bucket = new Map();
      buckets.set(el, bucket);
    }
    if (bucket.has(name) && bucket.get(name) === str) return;
    bucket.set(name, str);
    if (str === null) {
      el.removeAttribute?.(name);
    } else {
      el.setAttribute(name, str);
    }
  };
}

function createStyleMutationCache() {
  const buckets = new WeakMap();

  return function setStyle(el, prop, value) {
    if (!el?.style) return;
    const str = value === null || value === undefined ? '' : String(value);
    let bucket = buckets.get(el);
    if (!bucket) {
      bucket = new Map();
      buckets.set(el, bucket);
    }
    if (bucket.has(prop) && bucket.get(prop) === str) return;
    bucket.set(prop, str);
    try {
      el.style[prop] = str;
    } catch {
      el.style.setProperty?.(prop, str);
    }
  };
}

function createTextMutationCache() {
  const buckets = new WeakMap();

  return function setText(el, value) {
    if (!el) return;
    const str = value === null || value === undefined ? '' : String(value);
    const previous = buckets.get(el);
    if (previous === str) return;
    buckets.set(el, str);
    el.textContent = str;
  };
}

function createClassMutationCache() {
  const buckets = new WeakMap();

  return function setClass(el, name, on) {
    if (!el?.classList) return;
    const next = Boolean(on);
    let bucket = buckets.get(el);
    if (!bucket) {
      bucket = new Map();
      buckets.set(el, bucket);
    }
    if (bucket.has(name) && bucket.get(name) === next) return;
    bucket.set(name, next);
    if (typeof el.classList.toggle === 'function') {
      el.classList.toggle(name, next);
      return;
    }
    if (next) el.classList.add?.(name);
    else el.classList.remove?.(name);
  };
}

// ── Geometry / SVG element factories ─────────────────────────────────────────

function createPath(doc, attrs) {
  return svgEl('path', { fill: 'none', ...attrs }, doc);
}

function createCircle(doc, attrs) {
  return svgEl('circle', { cx: CX, cy: CY, ...attrs }, doc);
}

function createModRig(doc) {
  const range = createPath(doc, {
    class: 'mf-knob-mod mf-knob-mod-range',
    d: '',
    display: 'none',
    stroke: 'var(--mf-mod)',
    'stroke-width': 2.8,
    'stroke-linecap': 'round',
    'stroke-opacity': 0.28,
  });
  const mono = createPath(doc, {
    class: 'mf-knob-mod mf-knob-mod-live mf-knob-mod-live-mono',
    d: '',
    display: 'none',
    stroke: 'var(--mf-mod)',
    'stroke-width': 2.6,
    'stroke-linecap': 'round',
  });
  const left = createPath(doc, {
    class: 'mf-knob-mod mf-knob-mod-live mf-knob-mod-live-left',
    d: '',
    display: 'none',
    stroke: 'var(--mf-mod)',
    'stroke-width': 2,
    'stroke-linecap': 'round',
  });
  const right = createPath(doc, {
    class: 'mf-knob-mod mf-knob-mod-live mf-knob-mod-live-right',
    d: '',
    display: 'none',
    stroke: 'var(--mf-mod-stereo, var(--mf-mod))',
    'stroke-width': 2,
    'stroke-linecap': 'round',
  });
  return { range, mono, left, right };
}

function createTickSet(doc, setAttr) {
  const group = svgEl('g', { class: 'mf-knob-ticks', display: 'none' }, doc);
  const lines = [];
  setAttr(group, 'display', 'none');
  return { group, lines, doc };
}

function createPointerRig(doc, { lineFrom, lineTo, strokeWidth, encDotR, encDotDist }) {
  const group = svgEl('g', { class: 'mf-knob-pointer' }, doc);
  const pot = svgEl(
    'line',
    {
      class: 'mf-knob-pointer-needle',
      x1: CX,
      y1: CY - lineFrom,
      x2: CX,
      y2: CY - lineTo,
      stroke: INK,
      'stroke-width': strokeWidth,
      'stroke-linecap': 'round',
    },
    doc,
  );
  const enc = svgEl('g', { class: 'mf-knob-pointer-encoder', display: 'none' }, doc);
  const encDot = createCircle(doc, {
    class: 'mf-knob-pointer-dimple',
    cy: CY - encDotDist,
    r: encDotR,
    fill: ACCENT,
    stroke: INK,
    'stroke-opacity': 0.4,
    'stroke-width': encDotR > 2.4 ? 0.8 : 0.6,
  });
  appendNode(enc, encDot);
  appendNode(group, pot);
  appendNode(group, enc);
  return { group, pot, enc, encDot };
}

const SHARED_DEFS_ID = 'mf-knob-shared-defs';
const SHARED_UID = 'mf-knob-shared';

function ensureSharedDefs(doc) {
  if (!doc || typeof doc.createElementNS !== 'function') return false;
  const host = doc.body ?? doc.documentElement;
  if (!host) return false;
  if (typeof doc.getElementById === 'function' && doc.getElementById(SHARED_DEFS_ID)) {
    return true;
  }
  const holder = svgEl(
    'svg',
    {
      id: SHARED_DEFS_ID,
      width: '0',
      height: '0',
      'aria-hidden': 'true',
      focusable: 'false',
    },
    doc,
  );
  if (holder.style) {
    holder.style.position = 'absolute';
    holder.style.width = '0';
    holder.style.height = '0';
    holder.style.overflow = 'hidden';
    holder.style.pointerEvents = 'none';
  }
  appendNode(holder, createDefs(doc, SHARED_UID));
  appendNode(host, holder);
  return true;
}

function createDefs(doc, uid) {
  const defs = svgEl('defs', null, doc);

  const capGrad = svgEl(
    'radialGradient',
    { id: `${uid}-cap-grad`, cx: '32%', cy: '28%', r: '78%' },
    doc,
  );
  appendNode(
    capGrad,
    svgEl('stop', { offset: '0%', 'stop-color': CAP_HOVER, 'stop-opacity': '1' }, doc),
  );
  appendNode(
    capGrad,
    svgEl('stop', { offset: '52%', 'stop-color': CAP_SURFACE, 'stop-opacity': '1' }, doc),
  );
  appendNode(
    capGrad,
    svgEl('stop', { offset: '100%', 'stop-color': CAP_WELL, 'stop-opacity': '0.96' }, doc),
  );

  const bevelRing = svgEl(
    'linearGradient',
    { id: `${uid}-bevel-ring-grad`, x1: '12%', y1: '0%', x2: '88%', y2: '100%' },
    doc,
  );
  appendNode(
    bevelRing,
    svgEl('stop', { offset: '0%', 'stop-color': RAISE_HI, 'stop-opacity': '0.95' }, doc),
  );
  appendNode(
    bevelRing,
    svgEl('stop', { offset: '28%', 'stop-color': CAP_HOVER, 'stop-opacity': '0.9' }, doc),
  );
  appendNode(
    bevelRing,
    svgEl('stop', { offset: '52%', 'stop-color': BORDER_STRONG, 'stop-opacity': '0.7' }, doc),
  );
  appendNode(
    bevelRing,
    svgEl('stop', { offset: '74%', 'stop-color': CAP_SURFACE, 'stop-opacity': '0.9' }, doc),
  );
  appendNode(
    bevelRing,
    svgEl('stop', { offset: '100%', 'stop-color': RAISE_LO, 'stop-opacity': '0.95' }, doc),
  );

  const bevelCap = svgEl(
    'radialGradient',
    { id: `${uid}-bevel-cap-grad`, cx: '32%', cy: '27%', r: '80%' },
    doc,
  );
  appendNode(
    bevelCap,
    svgEl('stop', { offset: '0%', 'stop-color': RAISE_HI, 'stop-opacity': '0.85' }, doc),
  );
  appendNode(
    bevelCap,
    svgEl('stop', { offset: '46%', 'stop-color': CAP_HOVER, 'stop-opacity': '1' }, doc),
  );
  appendNode(
    bevelCap,
    svgEl('stop', { offset: '74%', 'stop-color': CAP_SURFACE, 'stop-opacity': '1' }, doc),
  );
  appendNode(
    bevelCap,
    svgEl('stop', { offset: '100%', 'stop-color': CAP_WELL, 'stop-opacity': '0.96' }, doc),
  );

  appendNode(defs, capGrad);
  appendNode(defs, bevelRing);
  appendNode(defs, bevelCap);
  return defs;
}

// ── Shared updates ───────────────────────────────────────────────────────────

function normalizeLiveMod(modLive, modState, norm) {
  const base = clamp(Number(norm) || 0, 0, 1);
  const source = modLive && typeof modLive === 'object' ? modLive : modState;
  if (!source || typeof source !== 'object') return { active: false };

  if ('endL' in source || 'endR' in source || 'stereo' in source) {
    if (!source.active) return { active: false };
    const endL = clamp(Number(source.endL ?? source.left ?? base), 0, 1);
    const endR = clamp(Number(source.endR ?? source.right ?? endL), 0, 1);
    if (Math.abs(endL - base) < 1e-3 && Math.abs(endR - base) < 1e-3) {
      return { active: false };
    }
    const stereo =
      source.stereo !== undefined ? Boolean(source.stereo) : Math.abs(endL - endR) >= 1e-4;
    return { active: true, stereo, endL, endR };
  }

  if (source.active === false) return { active: false };
  const mode = source.mode === 'effective' ? 'effective' : 'delta';
  const hasL =
    source.left !== null && source.left !== undefined && Number.isFinite(Number(source.left));
  const hasR =
    source.right !== null && source.right !== undefined && Number.isFinite(Number(source.right));
  if (!hasL && !hasR) return { active: false };
  let endL;
  let endR;
  if (mode === 'effective') {
    endL = hasL ? clamp(Number(source.left), 0, 1) : base;
    endR = hasR ? clamp(Number(source.right), 0, 1) : base;
  } else {
    endL = clamp(base + (hasL ? clamp(Number(source.left), -1, 1) : 0), 0, 1);
    endR = clamp(base + (hasR ? clamp(Number(source.right), -1, 1) : 0), 0, 1);
  }
  if (Math.abs(endL - base) < 1e-3 && Math.abs(endR - base) < 1e-3) {
    return { active: false };
  }
  return { active: true, stereo: Math.abs(endL - endR) >= 1e-4, endL, endR };
}

function updateArc(setAttr, el, d) {
  setAttr(el, 'd', d || '');
  setAttr(el, 'display', d ? '' : 'none');
}

function updateRing2(setAttr, el, { radius, startAngle, sweepAngle, ring2 }) {
  const spec = typeof ring2 === 'number' ? { value: ring2, from: 0, color: null } : ring2;
  if (!spec || !isFiniteNumber(Number(spec.value))) {
    setAttr(el, 'd', '');
    setAttr(el, 'display', 'none');
    return;
  }
  const from = clamp(isFiniteNumber(Number(spec.from)) ? Number(spec.from) : 0, 0, 1);
  const value = clamp(Number(spec.value), 0, 1);
  const a0 = startAngle + from * sweepAngle;
  const a1 = startAngle + value * sweepAngle;
  if (Math.abs(a1 - a0) <= 1e-4) {
    setAttr(el, 'd', '');
    setAttr(el, 'display', 'none');
    return;
  }
  setAttr(el, 'd', svgArcPathRad(CX, CY, radius, Math.min(a0, a1), Math.max(a0, a1)));
  setAttr(el, 'display', '');
  const colour = resolveCssAccent(spec.color ?? spec.colour ?? null, null, WARN);
  setAttr(el, 'stroke', colour);
}

function updateModulation(setAttr, rig, opts) {
  const { radius, startAngle, sweepAngle, unit, modRange, modState, modLive, isLight } = opts;

  let rangeVisible = false;
  if (modRange) {
    const min = Number(modRange.min);
    const max = Number(modRange.max);
    if (Number.isFinite(min) && Number.isFinite(max) && Math.abs(max - min) >= 1e-4) {
      const a0 = startAngle + clamp(min, 0, 1) * sweepAngle;
      const a1 = startAngle + clamp(max, 0, 1) * sweepAngle;
      const d = svgArcPathRad(CX, CY, radius, Math.min(a0, a1), Math.max(a0, a1));
      if (d) {
        rangeVisible = true;
        setAttr(rig.range, 'd', d);
        setAttr(rig.range, 'display', '');
        setAttr(rig.range, 'stroke', resolveCssModColour(modRange.colour, '--mf-mod'));
        setAttr(rig.range, 'stroke-opacity', isLight ? '0.34' : '0.28');
      }
    }
  }
  if (!rangeVisible) {
    setAttr(rig.range, 'd', '');
    setAttr(rig.range, 'display', 'none');
  }

  const live = normalizeLiveMod(modLive, modState, unit);
  if (!live.active) {
    setAttr(rig.mono, 'd', '');
    setAttr(rig.mono, 'display', 'none');
    setAttr(rig.left, 'd', '');
    setAttr(rig.left, 'display', 'none');
    setAttr(rig.right, 'd', '');
    setAttr(rig.right, 'display', 'none');
    return;
  }

  const colour =
    (modState && typeof modState === 'object' && modState.colour) ||
    (modLive && typeof modLive === 'object' && modLive.colour) ||
    null;
  const baseNorm = clamp(Number(unit) || 0, 0, 1);
  const baseAngle = startAngle + baseNorm * sweepAngle;

  if (!live.stereo) {
    const targetAngle = startAngle + clamp(live.endL, 0, 1) * sweepAngle;
    const d =
      Math.abs(targetAngle - baseAngle) <= 1e-4
        ? ''
        : svgArcPathRad(
            CX,
            CY,
            radius,
            Math.min(baseAngle, targetAngle),
            Math.max(baseAngle, targetAngle),
          );
    setAttr(rig.mono, 'd', d);
    setAttr(rig.mono, 'display', d ? '' : 'none');
    setAttr(rig.mono, 'stroke', resolveCssModColour(colour, '--mf-mod'));
    setAttr(rig.mono, 'stroke-opacity', '1');
    setAttr(rig.left, 'd', '');
    setAttr(rig.left, 'display', 'none');
    setAttr(rig.right, 'd', '');
    setAttr(rig.right, 'display', 'none');
    return;
  }

  const cols = resolveCssStereoModColours(colour);
  const outerR = radius + 1.2;
  const innerR = Math.max(4, radius - 1.4);
  const endL = startAngle + clamp(live.endL, 0, 1) * sweepAngle;
  const endR = startAngle + clamp(live.endR, 0, 1) * sweepAngle;

  setAttr(rig.mono, 'd', '');
  setAttr(rig.mono, 'display', 'none');

  const dL =
    Math.abs(endL - baseAngle) <= 1e-4
      ? ''
      : svgArcPathRad(CX, CY, outerR, Math.min(baseAngle, endL), Math.max(baseAngle, endL));
  setAttr(rig.left, 'd', dL);
  setAttr(rig.left, 'display', dL ? '' : 'none');
  setAttr(rig.left, 'stroke', cols.left);
  setAttr(rig.left, 'stroke-opacity', '1');

  const dR =
    Math.abs(endR - baseAngle) <= 1e-4
      ? ''
      : svgArcPathRad(CX, CY, innerR, Math.min(baseAngle, endR), Math.max(baseAngle, endR));
  setAttr(rig.right, 'd', dR);
  setAttr(rig.right, 'display', dR ? '' : 'none');
  setAttr(rig.right, 'stroke', cols.right);
  setAttr(rig.right, 'stroke-opacity', String(cols.rightAlpha));
}

function updateTickSet(setAttr, ticks, o) {
  if (!o.show) {
    setAttr(ticks.group, 'display', 'none');
    return;
  }
  setAttr(ticks.group, 'display', '');
  const count = Math.max(1, Math.min(48, Math.round(o.count)));
  while (ticks.lines.length < count) {
    const line = svgEl('line', { display: 'none', 'stroke-linecap': 'round' }, ticks.doc);
    appendNode(ticks.group, line);
    ticks.lines.push(line);
  }
  for (let i = 0; i < ticks.lines.length; i++) {
    const line = ticks.lines[i];
    if (i >= count) {
      setAttr(line, 'display', 'none');
      continue;
    }
    setAttr(line, 'display', '');
    const t = o.fullCircle ? i / count : i / Math.max(1, count - 1);
    const angle = o.startAngle + t * (o.fullCircle ? TWO_PI : o.sweepAngle);
    const isTop = i === 0;
    const major = o.majorEvery > 0 && i % o.majorEvery === 0;
    const length = isTop && o.topLen ? o.topLen : major ? o.majorLen : o.minorLen;
    const cos = Math.cos(angle);
    const sin = Math.sin(angle);
    setAttr(line, 'x1', (CX + cos * o.rInner).toFixed(2));
    setAttr(line, 'y1', (CY + sin * o.rInner).toFixed(2));
    setAttr(line, 'x2', (CX + cos * (o.rInner + length)).toFixed(2));
    setAttr(line, 'y2', (CY + sin * (o.rInner + length)).toFixed(2));

    let col;
    if (o.disabled) {
      col = o.borderCol;
    } else if (o.topActive && isTop) {
      col = o.activeCol;
    } else if (o.litByUnit) {
      const nearPointer =
        o.wrap &&
        Math.abs(Math.atan2(Math.sin(angle - o.pointerAngle), Math.cos(angle - o.pointerAngle))) <
          0.35;
      const lit = o.wrap ? nearPointer : t <= o.unit + 0.01;
      col = lit ? o.activeCol : major ? o.mutedCol : o.borderCol;
    } else {
      col = major ? o.mutedCol : o.borderCol;
    }
    setAttr(line, 'stroke', col);
    const width = o.topActive && isTop ? o.topWidth : major ? o.majorWidth : o.minorWidth;
    setAttr(line, 'stroke-width', Number(width).toFixed(2));
  }
}

function updatePointer(
  setAttr,
  setStyle,
  rig,
  { angle, show, isEncoder, pointerColor, encoderColor },
) {
  setAttr(rig.group, 'display', show ? '' : 'none');
  if (!show) return;
  const useEncoder = Boolean(isEncoder && rig.enc);
  setAttr(rig.pot, 'display', useEncoder ? 'none' : '');
  if (rig.enc) setAttr(rig.enc, 'display', useEncoder ? '' : 'none');
  setAttr(rig.pot, 'stroke', pointerColor);
  if (rig.encDot) setAttr(rig.encDot, 'fill', encoderColor);

  const deg = (((angle + Math.PI / 2) * 180) / Math.PI).toFixed(2);
  setAttr(rig.group, 'transform', `rotate(${deg} ${CX} ${CY})`);
  setStyle(rig.group, 'transform', `rotate(${deg}deg)`);
}

function valueArcPath({ radius, startAngle, sweepAngle, unit, isEncoder, wrap, pointerAngle }) {
  if (isEncoder && wrap) {
    return svgArcPathRad(CX, CY, radius, pointerAngle - 0.28, pointerAngle + 0.28);
  }
  if (unit <= 0.002) return '';
  return svgArcPathRad(CX, CY, radius, startAngle, startAngle + unit * sweepAngle);
}

function trackPath({ radius, startAngle, sweepAngle }) {
  return svgArcPathRad(CX, CY, radius, startAngle, startAngle + sweepAngle);
}

// ── Variant builders ─────────────────────────────────────────────────────────

function buildDefaultVariant(doc, uid, setAttr) {
  const r = 34.5;
  const arcW = 7;
  const capR = r - arcW;
  const ring2R = r + arcW * 0.75 + 2;
  const modR = r + 4.9;
  const detentR = r + arcW * 0.55 + 1.2;

  const g = svgEl('g', { 'data-mf-variant': 'default' }, doc);
  const ticks = createTickSet(doc, setAttr);
  appendNode(g, ticks.group);

  const track = createPath(doc, {
    class: 'mf-knob-track',
    stroke: TRACK,
    'stroke-width': arcW,
    'stroke-linecap': 'round',
  });
  const valueArc = createPath(doc, {
    class: 'mf-knob-value-arc',
    stroke: ACCENT,
    'stroke-width': arcW,
    'stroke-linecap': 'round',
  });
  appendNode(g, track);
  appendNode(g, valueArc);

  const ring2 = createPath(doc, {
    class: 'mf-knob-ring2',
    stroke: WARN,
    'stroke-width': 2,
    'stroke-linecap': 'round',
    display: 'none',
  });
  appendNode(g, ring2);

  const mod = createModRig(doc);
  appendNode(g, mod.range);
  appendNode(g, mod.mono);
  appendNode(g, mod.left);
  appendNode(g, mod.right);

  const capShadow = createCircle(doc, {
    class: 'mf-knob-cap-shadow',
    cy: CY + 1.4,
    r: capR + 1.2,
    fill: CAP_WELL,
    'fill-opacity': 0.4,
  });
  const cap = createCircle(doc, {
    class: 'mf-knob-cap',
    r: capR,
    fill: `url(#${uid}-cap-grad)`,
    stroke: BORDER,
    'stroke-width': 1.4,
  });
  const capHover = createCircle(doc, {
    class: 'mf-knob-cap-hover',
    r: capR - 0.8,
    fill: CAP_HOVER,
    'fill-opacity': 0,
  });
  const capDrag = createCircle(doc, {
    class: 'mf-knob-cap-drag',
    r: capR - 0.8,
    fill: ACCENT,
    'fill-opacity': 0,
  });
  appendNode(g, capShadow);
  appendNode(g, cap);
  appendNode(g, capHover);
  appendNode(g, capDrag);

  const pointer = createPointerRig(doc, {
    lineFrom: capR * 0.24,
    lineTo: capR - 1.5,
    strokeWidth: clamp(r * 0.09, 1.4, 2.4),
    encDotR: clamp(capR * 0.16, 1.8, 3.2),
    encDotDist: Math.max(2, capR - clamp(capR * 0.16, 1.8, 3.2) - 2.4),
  });
  appendNode(g, pointer.group);

  return {
    g,
    update(c) {
      updateTickSet(setAttr, ticks, {
        show: c.isEncoder,
        count: c.detents > 0 ? clamp(Math.round(c.detents), 6, 48) : 12,
        fullCircle: true,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        rInner: detentR,
        majorEvery: Math.max(
          1,
          Math.round((c.detents > 0 ? clamp(Math.round(c.detents), 6, 48) : 12) / 4),
        ),
        topLen: 4.8,
        majorLen: 3.6,
        minorLen: 2.4,
        topActive: true,
        topWidth: 1.8,
        majorWidth: 1.35,
        minorWidth: 1,
        litByUnit: false,
        wrap: false,
        unit: c.unit,
        pointerAngle: c.pointerAngle,
        disabled: c.disabled,
        activeCol: c.activeCol,
        mutedCol: MUTED,
        borderCol: BORDER,
      });

      updateArc(
        setAttr,
        track,
        trackPath({ radius: r, startAngle: c.startAngle, sweepAngle: c.sweepAngle }),
      );
      setAttr(track, 'stroke-linecap', c.isEncoder ? 'butt' : 'round');
      setAttr(track, 'stroke', TRACK);

      const dValue = valueArcPath({
        radius: r,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        unit: c.unit,
        isEncoder: c.isEncoder,
        wrap: c.wrap,
        pointerAngle: c.pointerAngle,
      });
      updateArc(setAttr, valueArc, dValue);
      setAttr(valueArc, 'stroke', c.activeCol);
      setAttr(valueArc, 'stroke-linecap', c.isEncoder && !c.wrap ? 'butt' : 'round');

      updateRing2(setAttr, ring2, {
        radius: ring2R,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        ring2: c.ring2,
      });
      updateModulation(setAttr, mod, {
        radius: modR,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        unit: c.unit,
        modRange: c.modRange,
        modState: c.modState,
        modLive: c.modLive,
        isLight: c.isLight,
      });

      setAttr(capHover, 'fill-opacity', c.hovered && !c.disabled ? '0.35' : '0');
      setAttr(capDrag, 'fill-opacity', c.dragging && !c.disabled ? '0.16' : '0');
      setAttr(cap, 'stroke', c.dragging && !c.disabled ? c.activeCol : BORDER);

      updatePointer(setAttr, c.setStyle, pointer, {
        angle: c.pointerAngle,
        show: c.valuePosition !== 'inside',
        isEncoder: c.isEncoder,
        pointerColor: c.disabled ? DIM : INK,
        encoderColor: c.disabled ? DISABLED_COL : ACCENT,
      });
    },
  };
}

function buildBevelCapVariant(doc, uid, setAttr) {
  const capR = 28.5;
  const ringR = 31.5;
  const arcR = 34.2;
  const arcW = 3.2;
  const tickR = 36.2;
  const ring2R = 41.2;
  const modR = 43.6;
  const specularD = svgArcPathRad(CX, CY, capR * 0.86, -Math.PI * 0.82, -Math.PI * 0.18);

  const g = svgEl('g', { 'data-mf-variant': 'bevel-cap', display: 'none' }, doc);
  const ticks = createTickSet(doc, setAttr);
  appendNode(g, ticks.group);

  const track = createPath(doc, {
    class: 'mf-knob-track',
    stroke: TRACK,
    'stroke-width': arcW,
    'stroke-linecap': 'round',
  });
  const valueArc = createPath(doc, {
    class: 'mf-knob-value-arc',
    stroke: ACCENT,
    'stroke-width': arcW,
    'stroke-linecap': 'round',
  });
  appendNode(g, track);
  appendNode(g, valueArc);

  const ring2 = createPath(doc, {
    class: 'mf-knob-ring2',
    stroke: WARN,
    'stroke-width': 2,
    'stroke-linecap': 'round',
    display: 'none',
  });
  appendNode(g, ring2);

  const mod = createModRig(doc);
  appendNode(g, mod.range);
  appendNode(g, mod.mono);
  appendNode(g, mod.left);
  appendNode(g, mod.right);

  const bezelShadow = createCircle(doc, {
    class: 'mf-knob-bezel-shadow',
    cy: CY + 1.5,
    r: ringR + 1.8,
    fill: CAP_WELL,
    'fill-opacity': 0.55,
  });
  const bevelRing = createCircle(doc, {
    class: 'mf-knob-bevel-ring',
    r: ringR,
    fill: `url(#${uid}-bevel-ring-grad)`,
    stroke: BORDER,
    'stroke-width': 0.8,
  });
  const cap = createCircle(doc, {
    class: 'mf-knob-bevel-cap',
    r: capR,
    fill: `url(#${uid}-bevel-cap-grad)`,
    stroke: BORDER,
    'stroke-width': 1.3,
  });
  const capHover = createCircle(doc, {
    class: 'mf-knob-cap-hover',
    r: capR - 0.8,
    fill: RAISE_HI,
    'fill-opacity': 0,
  });
  const capDrag = createCircle(doc, {
    class: 'mf-knob-cap-drag',
    r: capR - 0.8,
    fill: ACCENT,
    'fill-opacity': 0,
  });
  const innerDisc = createCircle(doc, {
    class: 'mf-knob-bevel-inner-disc',
    r: capR * 0.72,
    fill: TRACK,
    'fill-opacity': 0.45,
    stroke: BORDER_STRONG,
    'stroke-opacity': 0.35,
    'stroke-width': 0.9,
  });
  const specular = createPath(doc, {
    class: 'mf-knob-specular',
    d: specularD,
    stroke: RAISE_HI,
    'stroke-width': 1.6,
    'stroke-linecap': 'round',
    'stroke-opacity': 0.45,
  });

  appendNode(g, bezelShadow);
  appendNode(g, bevelRing);
  appendNode(g, cap);
  appendNode(g, capHover);
  appendNode(g, capDrag);
  appendNode(g, innerDisc);
  appendNode(g, specular);

  const pointer = createPointerRig(doc, {
    lineFrom: capR * 0.26,
    lineTo: capR * 0.9,
    strokeWidth: clamp(capR * 0.13, 1.8, 3),
    encDotR: clamp(capR * 0.92 * 0.16, 1.8, 3.2),
    encDotDist: Math.max(2, capR * 0.92 - clamp(capR * 0.92 * 0.16, 1.8, 3.2) - 2.4),
  });
  appendNode(g, pointer.group);

  return {
    g,
    update(c) {
      const tickCount = c.isEncoder
        ? c.detents > 0
          ? clamp(Math.round(c.detents), 8, 36)
          : 16
        : 11;
      updateTickSet(setAttr, ticks, {
        show: true,
        count: tickCount,
        fullCircle: c.isEncoder,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        rInner: tickR,
        majorEvery: c.isEncoder ? Math.max(1, Math.round(tickCount / 4)) : 5,
        majorLen: 3.8,
        minorLen: 2.4,
        topActive: false,
        topWidth: 1.7,
        majorWidth: 1.5,
        minorWidth: 1.05,
        litByUnit: true,
        wrap: c.isEncoder && c.wrap,
        unit: c.unit,
        pointerAngle: c.pointerAngle,
        disabled: c.disabled,
        activeCol: c.activeCol,
        mutedCol: MUTED,
        borderCol: BORDER,
      });

      updateArc(
        setAttr,
        track,
        trackPath({ radius: arcR, startAngle: c.startAngle, sweepAngle: c.sweepAngle }),
      );
      setAttr(track, 'stroke', TRACK);
      setAttr(track, 'stroke-linecap', c.isEncoder ? 'butt' : 'round');

      const dValue = valueArcPath({
        radius: arcR,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        unit: c.unit,
        isEncoder: c.isEncoder,
        wrap: c.wrap,
        pointerAngle: c.pointerAngle,
      });
      updateArc(setAttr, valueArc, dValue);
      setAttr(valueArc, 'stroke', c.activeCol);
      setAttr(valueArc, 'stroke-linecap', c.isEncoder && !c.wrap ? 'butt' : 'round');

      updateRing2(setAttr, ring2, {
        radius: ring2R,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        ring2: c.ring2,
      });
      updateModulation(setAttr, mod, {
        radius: modR,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        unit: c.unit,
        modRange: c.modRange,
        modState: c.modState,
        modLive: c.modLive,
        isLight: c.isLight,
      });

      setAttr(capHover, 'fill-opacity', c.hovered && !c.disabled ? '0.35' : '0');
      setAttr(capDrag, 'fill-opacity', c.dragging && !c.disabled ? '0.16' : '0');
      setAttr(cap, 'stroke', c.dragging && !c.disabled ? c.activeCol : BORDER);

      updatePointer(setAttr, c.setStyle, pointer, {
        angle: c.pointerAngle,
        show: c.valuePosition !== 'inside',
        isEncoder: c.isEncoder,
        pointerColor: c.activeCol,
        encoderColor: c.activeCol,
      });
    },
  };
}

function buildArcPillVariant(doc, uid, setAttr) {
  const r = 33;
  const arcW = 6.4;
  const coreR = Math.max(4, r - arcW * 0.9);
  const ring2R = r + arcW * 0.7 + 1.5;
  const modR = r + arcW * 0.75 + 2;
  const detentR = 41.8;

  const g = svgEl('g', { 'data-mf-variant': 'arc-pill', display: 'none' }, doc);
  const ticks = createTickSet(doc, setAttr);
  appendNode(g, ticks.group);

  const core = createCircle(doc, {
    class: 'mf-knob-arc-core',
    r: coreR,
    fill: `url(#${uid}-cap-grad)`,
    'fill-opacity': 0.45,
  });
  appendNode(g, core);

  const track = createPath(doc, {
    class: 'mf-knob-track',
    stroke: TRACK,
    'stroke-width': arcW,
    'stroke-linecap': 'round',
  });
  const glow = createPath(doc, {
    class: 'mf-knob-value-glow',
    stroke: ACCENT,
    'stroke-width': arcW + 3.5,
    'stroke-linecap': 'round',
    'stroke-opacity': 0.22,
    display: 'none',
  });
  const valueArc = createPath(doc, {
    class: 'mf-knob-value-arc',
    stroke: ACCENT,
    'stroke-width': arcW,
    'stroke-linecap': 'round',
  });
  const tip = createCircle(doc, {
    class: 'mf-knob-value-tip',
    r: arcW * 0.42,
    fill: INK,
    display: 'none',
  });
  appendNode(g, track);
  appendNode(g, glow);
  appendNode(g, valueArc);
  appendNode(g, tip);

  const ring2 = createPath(doc, {
    class: 'mf-knob-ring2',
    stroke: WARN,
    'stroke-width': 2,
    'stroke-linecap': 'round',
    display: 'none',
  });
  appendNode(g, ring2);

  const mod = createModRig(doc);
  appendNode(g, mod.range);
  appendNode(g, mod.mono);
  appendNode(g, mod.left);
  appendNode(g, mod.right);

  const pointer = createPointerRig(doc, {
    lineFrom: r * 0.28,
    lineTo: r * 0.68,
    strokeWidth: 1.8,
    encDotR: 2.6,
    encDotDist: r * 0.52,
  });
  appendNode(g, pointer.group);

  return {
    g,
    update(c) {
      updateTickSet(setAttr, ticks, {
        show: c.isEncoder,
        count: c.detents > 0 ? clamp(Math.round(c.detents), 6, 48) : 12,
        fullCircle: true,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        rInner: detentR,
        majorEvery: Math.max(
          1,
          Math.round((c.detents > 0 ? clamp(Math.round(c.detents), 6, 48) : 12) / 4),
        ),
        majorLen: 3.4,
        minorLen: 2.2,
        topActive: false,
        topWidth: 1.7,
        majorWidth: 1.35,
        minorWidth: 1,
        litByUnit: true,
        wrap: c.isEncoder && c.wrap,
        unit: c.unit,
        pointerAngle: c.pointerAngle,
        disabled: c.disabled,
        activeCol: c.activeCol,
        mutedCol: MUTED,
        borderCol: BORDER,
      });

      setAttr(core, 'fill-opacity', c.hovered || c.dragging ? '0.72' : '0.45');

      updateArc(
        setAttr,
        track,
        trackPath({ radius: r, startAngle: c.startAngle, sweepAngle: c.sweepAngle }),
      );
      setAttr(track, 'stroke', TRACK);
      setAttr(track, 'stroke-linecap', c.isEncoder ? 'butt' : 'round');

      const dValue = valueArcPath({
        radius: r,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        unit: c.unit,
        isEncoder: c.isEncoder,
        wrap: c.wrap,
        pointerAngle: c.pointerAngle,
      });
      const showValue = Boolean(dValue);
      updateArc(setAttr, valueArc, dValue);
      setAttr(valueArc, 'stroke', c.activeCol);
      setAttr(valueArc, 'stroke-linecap', c.isEncoder && !c.wrap ? 'butt' : 'round');

      if (showValue && !c.disabled) {
        setAttr(glow, 'd', dValue);
        setAttr(glow, 'display', '');
        setAttr(glow, 'stroke', ACCENT);
        setAttr(glow, 'stroke-opacity', String(clamp(c.glow, 0.12, 0.35)));
      } else {
        setAttr(glow, 'd', '');
        setAttr(glow, 'display', 'none');
      }

      if (c.unit > 0.002) {
        const endAngle = c.isEncoder ? c.pointerAngle : c.startAngle + c.unit * c.sweepAngle;
        setAttr(tip, 'cx', (CX + Math.cos(endAngle) * r).toFixed(2));
        setAttr(tip, 'cy', (CY + Math.sin(endAngle) * r).toFixed(2));
        setAttr(tip, 'fill', c.disabled ? DISABLED_COL : INK);
        setAttr(tip, 'display', '');
      } else {
        setAttr(tip, 'display', 'none');
      }

      updateRing2(setAttr, ring2, {
        radius: ring2R,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        ring2: c.ring2,
      });
      updateModulation(setAttr, mod, {
        radius: modR,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        unit: c.unit,
        modRange: c.modRange,
        modState: c.modState,
        modLive: c.modLive,
        isLight: c.isLight,
      });

      updatePointer(setAttr, c.setStyle, pointer, {
        angle: c.pointerAngle,
        show: c.valuePosition !== 'inside',
        isEncoder: c.isEncoder,
        pointerColor: c.disabled ? DIM : c.dragging ? ACCENT : MUTED,
        encoderColor: c.disabled ? DISABLED_COL : ACCENT,
      });
    },
  };
}

function buildMiniArcVariant(doc, uid, setAttr) {
  const r = 31;
  const arcW = 7;
  const innerCapR = 15;
  const ring2R = Math.max(4, r - arcW - 1.5);
  const modR = r + arcW * 0.8 + 1;
  const detentR = 39.8;

  const g = svgEl('g', { 'data-mf-variant': 'mini-arc', display: 'none' }, doc);
  const ticks = createTickSet(doc, setAttr);
  appendNode(g, ticks.group);

  const track = createPath(doc, {
    class: 'mf-knob-track',
    stroke: TRACK,
    'stroke-width': arcW,
    'stroke-linecap': 'round',
  });
  const valueArc = createPath(doc, {
    class: 'mf-knob-value-arc',
    stroke: ACCENT,
    'stroke-width': arcW,
    'stroke-linecap': 'round',
  });
  appendNode(g, track);
  appendNode(g, valueArc);

  const ring2 = createPath(doc, {
    class: 'mf-knob-ring2',
    stroke: WARN,
    'stroke-width': 1.5,
    'stroke-linecap': 'round',
    display: 'none',
  });
  appendNode(g, ring2);

  const mod = createModRig(doc);
  appendNode(g, mod.range);
  appendNode(g, mod.mono);
  appendNode(g, mod.left);
  appendNode(g, mod.right);

  const innerCap = createCircle(doc, {
    class: 'mf-knob-mini-cap',
    r: innerCapR,
    fill: `url(#${uid}-cap-grad)`,
    'fill-opacity': 0.3,
    stroke: BORDER,
    'stroke-opacity': 0.45,
    'stroke-width': 1,
  });
  appendNode(g, innerCap);

  const pivot = createCircle(doc, {
    class: 'mf-knob-mini-pivot',
    r: Math.max(2.4, r * 0.14),
    fill: MUTED,
  });
  appendNode(g, pivot);

  const pointer = createPointerRig(doc, {
    lineFrom: 0,
    lineTo: r * 0.65,
    strokeWidth: 2.2,
    encDotR: 2.8,
    encDotDist: r * 0.55,
  });
  appendNode(g, pointer.group);

  return {
    g,
    update(c) {
      updateTickSet(setAttr, ticks, {
        show: c.isEncoder,
        count: c.detents > 0 ? clamp(Math.round(c.detents), 6, 48) : 12,
        fullCircle: true,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        rInner: detentR,
        majorEvery: Math.max(
          1,
          Math.round((c.detents > 0 ? clamp(Math.round(c.detents), 6, 48) : 12) / 4),
        ),
        majorLen: 3.4,
        minorLen: 2.2,
        topActive: false,
        topWidth: 1.7,
        majorWidth: 1.35,
        minorWidth: 1,
        litByUnit: true,
        wrap: c.isEncoder && c.wrap,
        unit: c.unit,
        pointerAngle: c.pointerAngle,
        disabled: c.disabled,
        activeCol: c.activeCol,
        mutedCol: MUTED,
        borderCol: BORDER,
      });

      updateArc(
        setAttr,
        track,
        trackPath({ radius: r, startAngle: c.startAngle, sweepAngle: c.sweepAngle }),
      );
      setAttr(track, 'stroke', TRACK);
      setAttr(track, 'stroke-linecap', c.isEncoder ? 'butt' : 'round');

      const dValue = valueArcPath({
        radius: r,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        unit: c.unit,
        isEncoder: c.isEncoder,
        wrap: c.wrap,
        pointerAngle: c.pointerAngle,
      });
      updateArc(setAttr, valueArc, dValue);
      setAttr(valueArc, 'stroke', c.activeCol);
      setAttr(valueArc, 'stroke-linecap', c.isEncoder && !c.wrap ? 'butt' : 'round');

      updateRing2(setAttr, ring2, {
        radius: ring2R,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        ring2: c.ring2,
      });
      updateModulation(setAttr, mod, {
        radius: modR,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        unit: c.unit,
        modRange: c.modRange,
        modState: c.modState,
        modLive: c.modLive,
        isLight: c.isLight,
      });

      setAttr(innerCap, 'fill-opacity', c.hovered || c.dragging ? '0.55' : '0.3');
      setAttr(innerCap, 'stroke', c.dragging && !c.disabled ? c.activeCol : BORDER);

      const activeInk = c.hovered || c.dragging ? c.activeCol : INK;
      const showPointer = c.valuePosition !== 'inside';
      setAttr(pivot, 'display', showPointer ? '' : 'none');
      setAttr(pivot, 'fill', c.disabled ? DISABLED_COL : c.hovered || c.dragging ? ACCENT : MUTED);
      updatePointer(setAttr, c.setStyle, pointer, {
        angle: c.pointerAngle,
        show: showPointer,
        isEncoder: c.isEncoder,
        pointerColor: c.disabled ? DIM : activeInk,
        encoderColor: c.disabled ? DISABLED_COL : ACCENT,
      });
    },
  };
}

function buildHeroRingVariant(doc, uid, setAttr) {
  const outerR = 43;
  const primaryR = 34.5;
  const arcW = 5.5;
  const ring2R = outerR - 0.5;
  const tickR = primaryR + arcW * 0.55;
  const modR = ring2R + 2.4;
  const capR = Math.max(6, primaryR - arcW - 1.5);

  const g = svgEl('g', { 'data-mf-variant': 'hero-ring', display: 'none' }, doc);

  const outerTrack = createPath(doc, {
    class: 'mf-knob-hero-outer-track',
    stroke: BORDER,
    'stroke-width': 2.2,
    'stroke-linecap': 'round',
    'stroke-opacity': 0.45,
  });
  const ring2 = createPath(doc, {
    class: 'mf-knob-ring2',
    stroke: WARN,
    'stroke-width': 2.8,
    'stroke-linecap': 'round',
    display: 'none',
  });
  appendNode(g, outerTrack);
  appendNode(g, ring2);

  const ticks = createTickSet(doc, setAttr);
  appendNode(g, ticks.group);

  const track = createPath(doc, {
    class: 'mf-knob-track',
    stroke: TRACK,
    'stroke-width': arcW,
    'stroke-linecap': 'round',
  });
  const glow = createPath(doc, {
    class: 'mf-knob-value-glow',
    stroke: ACCENT,
    'stroke-width': arcW + 3,
    'stroke-linecap': 'round',
    'stroke-opacity': 0.2,
    display: 'none',
  });
  const valueArc = createPath(doc, {
    class: 'mf-knob-value-arc',
    stroke: ACCENT,
    'stroke-width': arcW,
    'stroke-linecap': 'round',
  });
  appendNode(g, track);
  appendNode(g, glow);
  appendNode(g, valueArc);

  const mod = createModRig(doc);
  appendNode(g, mod.range);
  appendNode(g, mod.mono);
  appendNode(g, mod.left);
  appendNode(g, mod.right);

  const cap = createCircle(doc, {
    class: 'mf-knob-cap',
    r: capR,
    fill: `url(#${uid}-cap-grad)`,
    stroke: BORDER,
    'stroke-width': 1.6,
  });
  const capHover = createCircle(doc, {
    class: 'mf-knob-cap-hover',
    r: capR - 0.9,
    fill: CAP_HOVER,
    'fill-opacity': 0,
  });
  const capDrag = createCircle(doc, {
    class: 'mf-knob-cap-drag',
    r: capR - 0.9,
    fill: ACCENT,
    'fill-opacity': 0,
  });
  appendNode(g, cap);
  appendNode(g, capHover);
  appendNode(g, capDrag);

  const pointer = createPointerRig(doc, {
    lineFrom: capR * 0.3,
    lineTo: capR - 2,
    strokeWidth: clamp(capR * 0.11, 1.8, 3),
    encDotR: clamp(capR * 0.16, 1.8, 3.2),
    encDotDist: Math.max(2, capR - clamp(capR * 0.16, 1.8, 3.2) - 2.4),
  });
  appendNode(g, pointer.group);

  return {
    g,
    update(c) {
      updateArc(
        setAttr,
        outerTrack,
        trackPath({ radius: ring2R, startAngle: c.startAngle, sweepAngle: c.sweepAngle }),
      );
      setAttr(outerTrack, 'stroke', BORDER);

      updateRing2(setAttr, ring2, {
        radius: ring2R,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        ring2: c.ring2,
      });

      if (c.isEncoder) {
        const count = c.detents > 0 ? clamp(Math.round(c.detents), 6, 48) : 12;
        updateTickSet(setAttr, ticks, {
          show: true,
          count,
          fullCircle: true,
          startAngle: c.startAngle,
          sweepAngle: c.sweepAngle,
          rInner: tickR,
          majorEvery: Math.max(1, Math.round(count / 4)),
          majorLen: 2.8,
          minorLen: 1.7,
          topActive: false,
          topWidth: 1.6,
          majorWidth: 1.35,
          minorWidth: 0.95,
          litByUnit: true,
          wrap: c.wrap,
          unit: c.unit,
          pointerAngle: c.pointerAngle,
          disabled: c.disabled,
          activeCol: c.activeCol,
          mutedCol: MUTED,
          borderCol: BORDER,
        });
      } else {
        updateTickSet(setAttr, ticks, {
          show: true,
          count: 13,
          fullCircle: false,
          startAngle: c.startAngle,
          sweepAngle: c.sweepAngle,
          rInner: tickR,
          majorEvery: 3,
          majorLen: 2.8,
          minorLen: 1.7,
          topActive: false,
          topWidth: 1.3,
          majorWidth: 1.3,
          minorWidth: 1,
          litByUnit: false,
          wrap: false,
          unit: c.unit,
          pointerAngle: c.pointerAngle,
          disabled: c.disabled,
          activeCol: c.activeCol,
          mutedCol: MUTED,
          borderCol: BORDER,
        });
      }

      updateArc(
        setAttr,
        track,
        trackPath({ radius: primaryR, startAngle: c.startAngle, sweepAngle: c.sweepAngle }),
      );
      setAttr(track, 'stroke', TRACK);
      setAttr(track, 'stroke-linecap', c.isEncoder ? 'butt' : 'round');

      const dValue = valueArcPath({
        radius: primaryR,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        unit: c.unit,
        isEncoder: c.isEncoder,
        wrap: c.wrap,
        pointerAngle: c.pointerAngle,
      });
      updateArc(setAttr, valueArc, dValue);
      setAttr(valueArc, 'stroke', c.activeCol);
      setAttr(valueArc, 'stroke-linecap', c.isEncoder && !c.wrap ? 'butt' : 'round');

      if (dValue && !c.disabled) {
        setAttr(glow, 'd', dValue);
        setAttr(glow, 'display', '');
        setAttr(glow, 'stroke', ACCENT);
        setAttr(glow, 'stroke-opacity', String(clamp(c.glow, 0.1, 0.3)));
      } else {
        setAttr(glow, 'd', '');
        setAttr(glow, 'display', 'none');
      }

      updateModulation(setAttr, mod, {
        radius: modR,
        startAngle: c.startAngle,
        sweepAngle: c.sweepAngle,
        unit: c.unit,
        modRange: c.modRange,
        modState: c.modState,
        modLive: c.modLive,
        isLight: c.isLight,
      });

      setAttr(capHover, 'fill-opacity', c.hovered && !c.disabled ? '0.35' : '0');
      setAttr(capDrag, 'fill-opacity', c.dragging && !c.disabled ? '0.16' : '0');
      setAttr(cap, 'stroke', c.dragging && !c.disabled ? c.activeCol : BORDER);

      updatePointer(setAttr, c.setStyle, pointer, {
        angle: c.pointerAngle,
        show: c.valuePosition !== 'inside',
        isEncoder: c.isEncoder,
        pointerColor: c.disabled ? DIM : c.dragging ? ACCENT : INK,
        encoderColor: c.disabled ? DISABLED_COL : ACCENT,
      });
    },
  };
}

// ── Mount ────────────────────────────────────────────────────────────────────

export function mountBuiltInKnobSvg(host, initialState) {
  const doc =
    typeof host?.ownerDocument?.createElement === 'function'
      ? host.ownerDocument
      : globalThis.document;
  if (!host || !doc) {
    return { update() {}, destroy() {} };
  }

  ensureDomControlStyles(doc);
  const useSharedDefs = ensureSharedDefs(doc);
  const uid = useSharedDefs ? SHARED_UID : `mf-knob-${++instanceCounter}`;
  const setAttr = createAttributeMutationCache();
  const setStyle = createStyleMutationCache();
  const setText = createTextMutationCache();
  const setClass = createClassMutationCache();

  host.classList?.add?.('mf-knob');
  if (typeof host.replaceChildren === 'function') {
    host.replaceChildren();
  } else {
    while (host.firstChild) host.removeChild(host.firstChild);
  }

  const wrap = doc.createElement('div');
  wrap.className = 'mf-knob-dial-wrap';

  const svg = svgEl(
    'svg',
    {
      class: 'mf-knob-svg',
      viewBox: '0 0 100 100',
      'data-mf-dial': 'true',
      'aria-hidden': 'true',
      focusable: 'false',
    },
    doc,
  );
  if (!useSharedDefs) {
    appendNode(svg, createDefs(doc, uid));
  }

  const variantBuilders = {
    default: buildDefaultVariant,
    'bevel-cap': buildBevelCapVariant,
    'arc-pill': buildArcPillVariant,
    'mini-arc': buildMiniArcVariant,
    'hero-ring': buildHeroRingVariant,
  };
  const variants = Object.create(null);
  function getOrBuildVariant(name) {
    const key = BUILT_IN_KNOB_VARIANTS.has(name) ? name : 'default';
    if (!variants[key]) {
      variants[key] = variantBuilders[key](doc, uid, setAttr);
      appendNode(svg, variants[key].g);
    }
    return variants[key];
  }

  const valueInside = doc.createElement('span');
  valueInside.className = 'mf-knob-value-inside';
  appendNode(wrap, svg);
  appendNode(wrap, valueInside);

  const labelEl = doc.createElement('span');
  labelEl.className = 'mf-knob-label';
  const valueEl = doc.createElement('span');
  valueEl.className = 'mf-knob-value';

  appendNode(host, labelEl);
  appendNode(host, wrap);
  appendNode(host, valueEl);

  let destroyed = false;
  let prevPalette;
  let prevColour;
  let prevVariant = null;

  function update(nextState) {
    if (destroyed) return;
    const state = nextState && typeof nextState === 'object' ? nextState : {};

    const variant = BUILT_IN_KNOB_VARIANTS.has(state.variant) ? state.variant : 'default';
    const mode = state.mode === 'encoder' ? 'encoder' : 'pot';
    const isEncoder = mode === 'encoder';
    const wrapMode = Boolean(state.wrap);
    const unit = clamp(Number(state.unit ?? 0) || 0, 0, 1);
    const startAngle = isFiniteNumber(state.startAngle)
      ? state.startAngle
      : isEncoder
        ? -Math.PI * 0.5
        : Math.PI * 0.75;
    const sweepAngle = isFiniteNumber(state.sweepAngle)
      ? state.sweepAngle
      : isEncoder
        ? TWO_PI
        : Math.PI * 1.5;
    const pointerAngle = isFiniteNumber(state.pointerAngle)
      ? state.pointerAngle
      : startAngle + unit * sweepAngle;
    const disabled = Boolean(state.disabled);
    const disabledStyle =
      state.disabledStyle === 'muted' || state.disabledStyle === 'outline'
        ? state.disabledStyle
        : 'dim';
    const hovered = Boolean(state.hovered);
    const dragging = Boolean(state.dragging);
    const labelPosition =
      state.labelPosition === 'above' ||
      state.labelPosition === 'left' ||
      state.labelPosition === 'none'
        ? state.labelPosition
        : 'below';
    const defaultValuePosition =
      variant === 'arc-pill' ? 'pill' : variant === 'mini-arc' ? 'none' : 'below';
    const valuePosition =
      state.valuePosition === 'below' ||
      state.valuePosition === 'inside' ||
      state.valuePosition === 'pill' ||
      state.valuePosition === 'none'
        ? state.valuePosition
        : defaultValuePosition;
    const labelCase = state.labelCase === 'upper' ? 'upper' : 'none';
    const rawLabel = state.label ?? state.rawLabel ?? '';
    const labelText = labelCase === 'upper' ? String(rawLabel).toUpperCase() : String(rawLabel);
    const valueText = state.valueText ?? '';
    const hasLabel = Boolean(labelText) && labelPosition !== 'none';
    const diameter = isFiniteNumber(state.diameter) ? clamp(state.diameter, 16, 160) : null;
    const theme = state.theme;
    const isLight = theme?.mode === 'light';
    const glow = isFiniteNumber(theme?.glow) ? theme.glow : 0.22;
    const activeCol = disabled ? DISABLED_COL : ACCENT;

    const palette =
      typeof state.palette === 'string' && state.palette.trim()
        ? state.palette
        : typeof state.paletteKey === 'string' && state.paletteKey.trim()
          ? state.paletteKey
          : null;
    const colour = state.colour ?? state.color ?? null;
    if (palette !== prevPalette || colour !== prevColour) {
      applyControlPalette(host, { palette, colour });
      prevPalette = palette;
      prevColour = colour;
    }

    setAttr(host, 'data-mf-variant', variant);
    setAttr(host, 'data-mf-knob-mode', isEncoder ? 'encoder' : null);
    setAttr(host, 'data-disabled-style', disabled ? disabledStyle : null);
    setClass(host, 'is-layout-left', labelPosition === 'left' && Boolean(labelText));
    setClass(host, 'is-disabled', disabled);
    setClass(host, 'is-dragging', dragging);
    setClass(host, 'is-hovered', hovered);
    const disabledOpacity = disabled
      ? disabledStyle === 'muted'
        ? '0.52'
        : disabledStyle === 'outline'
          ? '0.38'
          : '0.45'
      : '';
    setStyle(host, 'opacity', disabledOpacity);

    // Dial diameter: exact authored size when unconstrained, shrinking cleanly
    // along the cross/main axis inside fixed-height compact cells so label/value never clip.
    const dialPx = diameter ?? 44;
    const sizePx = `${dialPx}px`;
    const isRow = labelPosition === 'left' && Boolean(labelText);
    setStyle(wrap, 'height', sizePx);
    setStyle(wrap, 'width', isRow ? sizePx : 'auto');
    setStyle(wrap, 'maxWidth', sizePx);
    setStyle(wrap, 'maxHeight', sizePx);
    setAttr(svg, 'width', dialPx);
    setAttr(svg, 'height', dialPx);

    // Label / value DOM elements.
    setText(labelEl, hasLabel ? labelText : '');
    setStyle(labelEl, 'display', hasLabel ? '' : 'none');
    setStyle(
      labelEl,
      'order',
      labelPosition === 'below'
        ? '3'
        : labelPosition === 'left' || labelPosition === 'above'
          ? '0'
          : '0',
    );
    setStyle(wrap, 'order', '1');

    const showValueBelow =
      Boolean(valueText) && (valuePosition === 'below' || valuePosition === 'pill');
    setText(valueEl, showValueBelow ? String(valueText) : '');
    setStyle(valueEl, 'display', showValueBelow ? '' : 'none');
    setStyle(valueEl, 'order', '2');
    setClass(valueEl, 'is-pill', valuePosition === 'pill');

    const showValueInside = Boolean(valueText) && valuePosition === 'inside';
    setText(valueInside, showValueInside ? String(valueText) : '');
    setStyle(valueInside, 'display', showValueInside ? '' : 'none');

    // Lazily mount the requested variant and toggle visibility only across built variants.
    const active = getOrBuildVariant(variant);
    if (prevVariant !== variant) {
      for (const key of Object.keys(variants)) {
        setAttr(variants[key].g, 'display', key === variant ? '' : 'none');
      }
      prevVariant = variant;
    }

    const ring2 = state.ring2 ?? null;
    active.update({
      unit,
      startAngle,
      sweepAngle,
      pointerAngle,
      isEncoder,
      wrap: wrapMode,
      detents: isFiniteNumber(state.detents) && state.detents > 0 ? Math.round(state.detents) : 0,
      disabled,
      disabledStyle,
      hovered,
      dragging,
      valuePosition,
      ring2,
      modRange: state.modRange ?? null,
      modState: state.modState ?? null,
      modLive: state.modLive ?? null,
      isLight,
      glow,
      activeCol,
      setStyle,
    });
  }

  function destroy() {
    if (destroyed) return;
    destroyed = true;
    wrap.remove?.();
    labelEl.remove?.();
    valueEl.remove?.();
    if (prevVariant !== null) prevVariant = null;
    setClass(host, 'is-layout-left', false);
    setClass(host, 'is-disabled', false);
    setClass(host, 'is-dragging', false);
    setClass(host, 'is-hovered', false);
    host.removeAttribute?.('data-mf-variant');
    host.removeAttribute?.('data-mf-knob-mode');
    host.removeAttribute?.('data-disabled-style');
    setStyle(host, 'opacity', '');
  }

  update(initialState ?? {});
  return { update, destroy };
}
