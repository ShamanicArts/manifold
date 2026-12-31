// @ts-self-types="./mixing-widgets.d.ts"
// Vertical console mixing fader and 2D acoustic spatial/room panner widgets.
// Zero dependencies, theme-reactive across all Manifold ThemeTokens & skins.
import { fillRoundedRect, strokeRoundedRect } from './compact-slider.js';
import { attachContextMenu } from './context-menu.js';
import { focusWithoutRing } from './a11y.js';
import { enableTouchSurface } from './touch-drag.js';
import { createWheelController } from './wheel-control.js';
import {
  modRangeEqual,
  modStateEqual,
  parseModulationInput,
  parseModulationRange,
  resolveCssModColour,
  resolveCssStereoModColours,
  resolveLiveModulation,
} from './modulation-visuals.js';
import { applyControlPalette, ensureDomControlStyles } from './dom-primitives.js';
import {
  mixHex,
  observeResize,
  onThemeChange,
  resolvePalettePair,
  resolveTheme,
  withAlpha,
  finishMount,
} from './theme.js';

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

function setupCanvas(element, className, paintFn) {
  element.classList?.add?.('mf-widget', className);
  enableTouchSurface(element);
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  enableTouchSurface(canvas);
  element.replaceChildren(canvas);

  let disposed = false;
  const listeners = [];
  const on = (target, type, fn, options) => {
    target.addEventListener(type, fn, options);
    listeners.push([target, type, fn, options]);
  };
  const paint = () => {
    if (!disposed) paintFn(canvas);
  };
  const stopResize = observeResize(element, paint);
  const unsubTheme = onThemeChange(() => paint());
  let initRafId = null;
  if (typeof globalThis.requestAnimationFrame === 'function') {
    initRafId = globalThis.requestAnimationFrame(() => {
      initRafId = null;
      paint();
    });
  }
  return {
    canvas,
    paint,
    on,
    cleanup() {
      disposed = true;
      if (initRafId !== null && typeof globalThis.cancelAnimationFrame === 'function') {
        globalThis.cancelAnimationFrame(initRafId);
        initRafId = null;
      }
      for (const [target, type, fn, options] of listeners) {
        target.removeEventListener(type, fn, options);
      }
      listeners.length = 0;
      unsubTheme();
      stopResize();
      element.replaceChildren();
    },
  };
}

function getCtx(canvas, element, fallbackW, fallbackH) {
  const w = element.clientWidth || fallbackW;
  const h = element.clientHeight || fallbackH;
  const rect = element.getBoundingClientRect?.();
  const scale = rect && element.clientWidth ? rect.width / Math.max(1, element.clientWidth) : 1;
  const ratio = Math.min((globalThis.devicePixelRatio || 1) * scale, 3);
  const pw = Math.max(1, Math.round(w * ratio));
  const ph = Math.max(1, Math.round(h * ratio));
  if (canvas.width !== pw || canvas.height !== ph) {
    canvas.width = pw;
    canvas.height = ph;
  }
  const ctx = canvas.getContext('2d');
  ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
  ctx.clearRect(0, 0, w, h);
  return { ctx, w, h };
}

// ── 1. Vertical Console Channel-Strip Fader (-∞ .. +6 dB) ────────────────────
// Piecewise console taper: +6 dB at 1.0, 0 dB at 0.78, -12 dB at 0.54, -24 dB at 0.34,
// -48 dB at 0.12, -∞ (-60 dB floor) at 0.0.

const FADER_TICKS = [
  { db: 6, label: '+6' },
  { db: 0, label: '0' },
  { db: -6, label: '-6' },
  { db: -12, label: '-12' },
  { db: -24, label: '-24' },
  { db: -48, label: '-48' },
  { db: -60, label: '-∞' },
];

export function dbToFaderNorm(db, minDb = -60, maxDb = 6) {
  if (db <= minDb) return 0;
  if (db >= maxDb) return 1;
  if (minDb >= 0 || maxDb <= minDb) {
    return clamp((db - minDb) / Math.max(1e-6, maxDb - minDb), 0, 1);
  }
  if (maxDb <= 0) {
    const t = clamp((db - minDb) / Math.max(1e-6, maxDb - minDb), 0, 1);
    return Math.pow(t, 1.45);
  }
  if (db >= 0) return 0.78 + (db / Math.max(0.1, maxDb)) * 0.22;
  const t = clamp((db - minDb) / Math.max(1, -minDb), 0, 1);
  return Math.pow(t, 1.45) * 0.78;
}

export function faderNormToDb(norm, minDb = -60, maxDb = 6) {
  const u = clamp(norm, 0, 1);
  if (minDb >= 0 || maxDb <= minDb) {
    return minDb + u * (maxDb - minDb);
  }
  if (u <= 0.0001) return minDb;
  if (maxDb <= 0) {
    return minDb + Math.pow(u, 1 / 1.45) * (maxDb - minDb);
  }
  if (u >= 0.78) return ((u - 0.78) / 0.22) * maxDb;
  return minDb + Math.pow(u / 0.78, 1 / 1.45) * -minDb;
}

export function mountFader(element, spec = {}) {
  const minDb = spec.minDb ?? spec.min ?? -60;
  const maxDb = spec.maxDb ?? spec.max ?? 6;
  const stepSize = Number(spec.step) > 0 ? Number(spec.step) : 0;
  const isLog = spec.scale === 'log' && minDb > 0 && maxDb > minDb;
  const isLinear =
    !isLog &&
    (spec.scale === 'linear' || minDb >= 0 || (spec.minDb === undefined && spec.min !== undefined));
  const isDbTaper = !isLog && !isLinear;
  const logRatio = isLog ? Math.log(maxDb / minDb) : 1;
  const toNorm = (v) => {
    if (isLog) {
      return clamp(Math.log(Math.max(minDb, v) / minDb) / logRatio, 0, 1);
    }
    if (isLinear) {
      return clamp((v - minDb) / Math.max(1e-6, maxDb - minDb), 0, 1);
    }
    return dbToFaderNorm(v, minDb, maxDb);
  };
  const fromNorm = (n) => {
    const u = clamp(n, 0, 1);
    if (isLog) return minDb * Math.pow(maxDb / minDb, u);
    if (isLinear) return minDb + u * (maxDb - minDb);
    return faderNormToDb(u, minDb, maxDb);
  };
  const defaultValue = clamp(Number(spec.value ?? (isDbTaper ? 0 : minDb)), minDb, maxDb);
  const variant = spec.variant === 'rail' ? 'rail' : 'console';
  const isRail = variant === 'rail';
  let value = defaultValue;
  let label = spec.label ?? (isRail ? '' : 'CH');
  let levelL = clamp(Number(spec.levelL ?? 0), 0, 1);
  let levelR = clamp(Number(spec.levelR ?? levelL), 0, 1);
  let peakL = levelL;
  let peakR = levelR;
  const showMeter = spec.showMeter !== undefined ? Boolean(spec.showMeter) : !isRail;
  const showValue = spec.showValue !== false;
  const paletteKey = typeof spec.palette === 'string' ? spec.palette : null;
  const colourOverride = spec.colour ?? spec.color ?? null;
  let disabled = Boolean(spec.disabled ?? false);
  const defaultModColour = spec.modColour ?? spec.modColor ?? null;
  let modState = parseModulationInput(spec.modDepth ?? 0, defaultModColour, defaultModColour);
  let modRange = Array.isArray(spec.modRange)
    ? parseModulationRange(
        spec.modRange[0],
        spec.modRange[1],
        spec.modRangeColour ?? spec.modRangeColor ?? null,
      )
    : null;
  let hovered = false;
  let dragging = false;
  let dragStartY = 0;
  let dragStartNorm = 0;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};
  const onGestureStart = typeof spec.onGestureStart === 'function' ? spec.onGestureStart : null;
  const onGestureEnd = typeof spec.onGestureEnd === 'function' ? spec.onGestureEnd : null;

  if (spec.height) element.style.height = `${spec.height}px`;
  else element.style.height = isRail ? '128px' : '240px';
  element.style.touchAction = 'none';
  enableTouchSurface(element);
  element.classList?.add?.('mf-widget', isRail ? 'mf-fader-rail' : 'mf-fader');
  const doc =
    typeof element?.ownerDocument?.createElement === 'function'
      ? element.ownerDocument
      : globalThis.document;
  const appendChildSafe = (parent, child) => {
    if (!parent || !child) return child;
    if (typeof parent.appendChild === 'function') return parent.appendChild(child);
    parent.append?.(child);
    return child;
  };
  ensureDomControlStyles(doc);
  applyControlPalette(element, { palette: paletteKey, colour: colourOverride });

  const styleCache = new WeakMap();
  function setStyle(target, prop, nextValue) {
    if (!target?.style) return;
    let cached = styleCache.get(target);
    if (!cached) {
      cached = new Map();
      styleCache.set(target, cached);
    }
    if (cached.get(prop) === nextValue) return;
    cached.set(prop, nextValue);
    if (prop.startsWith('--')) target.style.setProperty?.(prop, nextValue);
    else target.style[prop] = nextValue;
  }
  function setText(target, nextText) {
    if (!target) return;
    const text = String(nextText ?? '');
    if (target.textContent !== text) target.textContent = text;
  }
  function setAttr(target, name, nextValue) {
    if (!target) return;
    const valueText = String(nextValue);
    if (target.getAttribute?.(name) !== valueText) target.setAttribute(name, valueText);
  }
  function setClass(target, name, enabled) {
    if (!target?.classList) return;
    const has = Boolean(target.classList.contains?.(name));
    if (has === Boolean(enabled)) return;
    if (enabled) target.classList.add?.(name);
    else target.classList.remove?.(name);
  }

  const syncDisabledAria = () => {
    element.tabIndex = disabled ? -1 : 0;
    if (disabled) element.setAttribute('aria-disabled', 'true');
    else element.removeAttribute?.('aria-disabled');
    setClass(element, 'is-disabled', disabled);
  };
  element.setAttribute('role', 'slider');
  element.setAttribute('aria-orientation', 'vertical');
  element.setAttribute('aria-valuemin', String(minDb));
  element.setAttribute('aria-valuemax', String(maxDb));
  element.setAttribute('aria-valuenow', String(value));
  element.setAttribute('aria-label', label ? `${label} fader` : 'Fader');
  syncDisabledAria();

  const fmtDb = (v) => {
    if (typeof spec.format === 'function') return spec.format(v);
    if (!isDbTaper) {
      if (minDb >= 0 && maxDb <= 1.0001) return `${Math.round(v * 100)}%`;
      if (Math.abs(v) >= 100) return `${Math.round(v)}`;
      return Math.abs(maxDb - minDb) <= 10 ? v.toFixed(2) : v.toFixed(1);
    }
    return v <= minDb + 0.05 ? '-∞' : `${v > 0 ? '+' : ''}${v.toFixed(1)}`;
  };

  const labelEl = doc.createElement('div');
  labelEl.className = 'mf-fader-label';
  if (label) labelEl.textContent = label;

  const bodyEl = doc.createElement('div');
  bodyEl.className = 'mf-fader-body';

  const grooveEl = doc.createElement('div');
  grooveEl.className = 'mf-fader-groove';
  grooveEl.setAttribute('data-mf-dial', 'true');

  const fillEl = doc.createElement('div');
  fillEl.className = 'mf-fader-fill';
  appendChildSafe(grooveEl, fillEl);

  const modRangeEl = doc.createElement('div');
  modRangeEl.className = 'mf-fader-mod-range';
  modRangeEl.style.position = 'absolute';
  modRangeEl.style.left = 'calc(100% + 4px)';
  modRangeEl.style.width = '3px';
  modRangeEl.style.borderRadius = '2px';
  modRangeEl.style.pointerEvents = 'none';
  modRangeEl.style.opacity = '0.28';
  modRangeEl.style.display = 'none';
  appendChildSafe(grooveEl, modRangeEl);

  const modLiveEl = doc.createElement('div');
  modLiveEl.className = 'mf-fader-mod-live';
  modLiveEl.style.position = 'absolute';
  modLiveEl.style.left = 'calc(100% + 8px)';
  modLiveEl.style.width = '2px';
  modLiveEl.style.borderRadius = '1px';
  modLiveEl.style.pointerEvents = 'none';
  modLiveEl.style.display = 'none';
  appendChildSafe(grooveEl, modLiveEl);

  const modLiveREl = doc.createElement('div');
  modLiveREl.className = 'mf-fader-mod-live-r';
  modLiveREl.style.position = 'absolute';
  modLiveREl.style.left = 'calc(100% + 11px)';
  modLiveREl.style.width = '2px';
  modLiveREl.style.borderRadius = '1px';
  modLiveREl.style.pointerEvents = 'none';
  modLiveREl.style.display = 'none';
  appendChildSafe(grooveEl, modLiveREl);

  const thumbEl = doc.createElement('div');
  thumbEl.className = 'mf-fader-thumb';
  appendChildSafe(grooveEl, thumbEl);
  appendChildSafe(bodyEl, grooveEl);

  let meterBarL = null;
  let meterBarR = null;
  if (showMeter) {
    const meterEl = doc.createElement('div');
    meterEl.className = 'mf-fader-meter';
    const mkChannel = (level) => {
      const ch = doc.createElement('div');
      ch.className = 'mf-fader-meter-ch';
      const bar = doc.createElement('div');
      bar.className = 'mf-fader-meter-bar';
      bar.style.transformOrigin = 'bottom center';
      bar.style.transform = `scaleY(${level})`;
      appendChildSafe(ch, bar);
      appendChildSafe(meterEl, ch);
      return bar;
    };
    meterBarL = mkChannel(levelL);
    meterBarR = mkChannel(levelR);
    appendChildSafe(bodyEl, meterEl);
  }

  let valueEl = null;
  if (showValue) {
    valueEl = doc.createElement('div');
    valueEl.className = 'mf-fader-value';
    valueEl.textContent = fmtDb(value);
  }

  const syncChildren = () => {
    const children = [];
    if (label) children.push(labelEl);
    children.push(bodyEl);
    if (valueEl) children.push(valueEl);
    element.replaceChildren(...children);
  };
  syncChildren();

  function paintModRange() {
    if (!modRange) {
      setStyle(modRangeEl, 'display', 'none');
      return;
    }
    setStyle(modRangeEl, 'display', 'block');
    setStyle(modRangeEl, 'bottom', `${modRange.min * 100}%`);
    setStyle(modRangeEl, 'height', `${(modRange.max - modRange.min) * 100}%`);
    setStyle(modRangeEl, 'background', resolveCssModColour(modRange.colour));
  }

  function paintModLive(norm) {
    const live = resolveLiveModulation(modState, norm);
    if (!live.active) {
      setStyle(modLiveEl, 'display', 'none');
      setStyle(modLiveREl, 'display', 'none');
      return;
    }
    if (!live.stereo) {
      const bottom = Math.min(norm, live.endL);
      const span = Math.max(Math.abs(live.endL - norm) * 100, 1);
      setStyle(modLiveEl, 'display', 'block');
      setStyle(modLiveEl, 'bottom', `${bottom * 100}%`);
      setStyle(modLiveEl, 'height', `${span}%`);
      setStyle(modLiveEl, 'background', resolveCssModColour(modState?.colour));
      setStyle(modLiveEl, 'opacity', '1');
      setStyle(modLiveREl, 'display', 'none');
      return;
    }
    const colours = resolveCssStereoModColours(modState?.colour);
    if (Math.abs(live.endL - norm) >= 1e-3) {
      setStyle(modLiveEl, 'display', 'block');
      setStyle(modLiveEl, 'bottom', `${Math.min(norm, live.endL) * 100}%`);
      setStyle(modLiveEl, 'height', `${Math.max(Math.abs(live.endL - norm) * 100, 1)}%`);
      setStyle(modLiveEl, 'background', colours.left);
      setStyle(modLiveEl, 'opacity', '1');
    } else {
      setStyle(modLiveEl, 'display', 'none');
    }
    if (Math.abs(live.endR - norm) >= 1e-3) {
      setStyle(modLiveREl, 'display', 'block');
      setStyle(modLiveREl, 'bottom', `${Math.min(norm, live.endR) * 100}%`);
      setStyle(modLiveREl, 'height', `${Math.max(Math.abs(live.endR - norm) * 100, 1)}%`);
      setStyle(modLiveREl, 'background', colours.right);
      setStyle(modLiveREl, 'opacity', String(colours.rightAlpha));
    } else {
      setStyle(modLiveREl, 'display', 'none');
    }
  }

  function paint() {
    const norm = clamp(toNorm(value), 0, 1);
    setStyle(fillEl, 'height', `${norm * 100}%`);
    setStyle(thumbEl, 'top', `${(1 - norm) * 100}%`);
    if (valueEl) setText(valueEl, fmtDb(value));
    if (meterBarL) setStyle(meterBarL, 'transform', `scaleY(${levelL})`);
    if (meterBarR) setStyle(meterBarR, 'transform', `scaleY(${levelR})`);
    paintModRange();
    paintModLive(norm);
    setClass(element, 'is-dragging', dragging);
    setClass(element, 'is-hovered', hovered);
  }

  const listeners = [];
  const on = (target, type, fn, options) => {
    target.addEventListener(type, fn, options);
    listeners.push([target, type, fn, options]);
  };

  function setValue(nextDb, emit = false) {
    let clamped = clamp(Number(nextDb), minDb, maxDb);
    if (stepSize > 0) {
      clamped = clamp(minDb + Math.round((clamped - minDb) / stepSize) * stepSize, minDb, maxDb);
    }
    const eps = Math.min(1e-4, Math.max(1e-7, Math.abs(maxDb - minDb) * 1e-6));
    if (!Number.isFinite(clamped) || Math.abs(clamped - value) < eps) return;
    value = clamped;
    setAttr(element, 'aria-valuenow', String(Number(value.toFixed(4))));
    paint();
    if (emit) onChange(value);
  }

  let faderPointerId = null;
  on(element, 'pointerdown', (e) => {
    if (disabled) return;
    if (faderPointerId !== null && faderPointerId !== e.pointerId) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    focusWithoutRing(element);
    dragging = true;
    faderPointerId = e.pointerId;
    dragStartY = e.clientY;
    dragStartNorm = toNorm(value);
    try {
      element.setPointerCapture?.(e.pointerId);
    } catch {}
    onGestureStart?.(value);
    paint();
  });
  on(element, 'pointermove', (e) => {
    if (disabled || !dragging || (faderPointerId !== null && e.pointerId !== faderPointerId))
      return;
    e.preventDefault();
    const rect = element.getBoundingClientRect();
    const travel = isRail
      ? Math.max(24, rect.height - ((showValue ? 16 : 6) + (label ? 16 : 6) + 8))
      : Math.max(40, rect.height - 64);
    const mult = e.shiftKey ? 0.2 : 1;
    const deltaNorm = ((dragStartY - e.clientY) / travel) * mult;
    setValue(fromNorm(dragStartNorm + deltaNorm), true);
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    on(element, ev, (e) => {
      if (faderPointerId !== null && e.pointerId !== faderPointerId) return;
      if (dragging) {
        dragging = false;
        faderPointerId = null;
        onGestureEnd?.(value);
        paint();
      }
    });
  }
  on(element, 'pointerenter', () => {
    hovered = true;
    paint();
  });
  on(element, 'pointerleave', () => {
    hovered = false;
    paint();
  });
  on(element, 'dblclick', () => {
    if (disabled) return;
    setValue(defaultValue, true);
  });
  const detachFaderWheel = createWheelController(element, {
    mode: spec.wheel ?? 'always',
    discrete: stepSize >= 1 && !isLog,
    isDisabled: () => disabled,
    onGestureStart: () => onGestureStart?.(value),
    onGestureEnd: () => onGestureEnd?.(value),
    onStep: (steps, scale) => {
      if (isLog) {
        setValue(fromNorm(toNorm(value) + steps * 0.025 * scale), true);
        return;
      }
      if (stepSize >= 1) {
        setValue(value + Math.sign(steps) * stepSize, true);
        return;
      }
      const baseStep = stepSize > 0 ? stepSize : isLinear ? (maxDb - minDb) / 40 : 1.0;
      setValue(value + steps * baseStep * scale, true);
    },
  });
  on(element, 'keydown', (e) => {
    if (disabled) return;
    const baseStep = stepSize > 0 ? stepSize : isLinear ? (maxDb - minDb) / 40 : 1.0;
    const step = stepSize > 0 ? stepSize : e.shiftKey ? baseStep * 0.25 : baseStep;
    const stepNorm = e.shiftKey ? 0.00625 : 0.025;
    if (e.key === 'ArrowUp' || e.key === 'ArrowRight') {
      e.preventDefault();
      setValue(isLog ? fromNorm(toNorm(value) + stepNorm) : value + step, true);
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowLeft') {
      e.preventDefault();
      setValue(isLog ? fromNorm(toNorm(value) - stepNorm) : value - step, true);
    } else if (e.key === 'PageUp') {
      e.preventDefault();
      setValue(fromNorm(toNorm(value) + 0.1), true);
    } else if (e.key === 'PageDown') {
      e.preventDefault();
      setValue(fromNorm(toNorm(value) - 0.1), true);
    } else if (e.key === 'Home') {
      e.preventDefault();
      setValue(maxDb, true);
    } else if (e.key === 'End') {
      e.preventDefault();
      setValue(minDb, true);
    }
  });

  paint();
  const cleanup = () => {
    detachFaderWheel();
    for (const [target, type, fn, options] of listeners) {
      target.removeEventListener(type, fn, options);
    }
    listeners.length = 0;
    element.replaceChildren();
  };
  let detachCtx = null;
  const handle = finishMount(
    {
      element,
      paint,
      getValue: () => value,
      setValue,
      setLabel(next) {
        const nextLabel = String(next ?? '');
        if (nextLabel === label) return;
        const hadLabel = Boolean(label);
        label = nextLabel;
        setAttr(element, 'aria-label', label ? `${label} fader` : 'Fader');
        if (label) setText(labelEl, label);
        if (hadLabel !== Boolean(label)) syncChildren();
        paint();
      },
      setDisabled(next) {
        const nextDisabled = Boolean(next);
        if (nextDisabled === disabled) return;
        disabled = nextDisabled;
        if (disabled) {
          dragging = false;
          faderPointerId = null;
        }
        syncDisabledAria();
        paint();
      },
      setLevel(l, r = l) {
        const nextL = clamp(Number(l) || 0, 0, 1);
        const nextR = clamp(Number(r) || 0, 0, 1);
        if (nextL === levelL && nextR === levelR) return;
        levelL = nextL;
        levelR = nextR;
        peakL = Math.max(levelL, peakL * 0.95);
        peakR = Math.max(levelR, peakR * 0.95);
        paint();
      },
      setModulation(depth, colour) {
        const nextState = parseModulationInput(depth, colour, defaultModColour);
        if (modStateEqual(modState, nextState)) return;
        modState = nextState;
        paint();
      },
      setModulationRange(minNorm, maxNorm, colour) {
        const nextRange = parseModulationRange(minNorm, maxNorm, colour);
        if (modRangeEqual(modRange, nextRange)) return;
        modRange = nextRange;
        paint();
      },
      onChange(cb) {
        onChange = typeof cb === 'function' ? cb : () => {};
      },
      destroy() {
        detachCtx?.();
        detachCtx = null;
        cleanup();
      },
    },
    spec,
  );
  if (spec.contextMenu !== undefined) {
    detachCtx = attachContextMenu(element, (ev) =>
      typeof spec.contextMenu === 'function' ? spec.contextMenu(ev, handle) : spec.contextMenu,
    );
  } else if (typeof spec.onContextMenu === 'function') {
    detachCtx = attachContextMenu(element, (ev) => spec.onContextMenu(ev, handle));
  }
  return handle;
}

// ── 2. 2D Acoustic Spatial Panner & Early-Reflections Room View ──────────────

const DEFAULT_SOURCES = [
  { id: 'lead', label: 'Lead', x: -0.32, y: 0.48, spread: 0.28, palette: 'cyan' },
  { id: 'pad', label: 'Pad', x: 0.44, y: 0.25, spread: 0.62, palette: 'violet' },
  { id: 'perc', label: 'Perc', x: 0.14, y: -0.35, spread: 0.18, palette: 'amber' },
];

export function mountSpatialPanner(element, spec = {}) {
  let sources = (spec.sources ?? DEFAULT_SOURCES).map((s, idx) => ({
    id: s.id ?? `src-${idx + 1}`,
    label: s.label ?? `S${idx + 1}`,
    x: clamp(Number(s.x ?? 0), -1, 1),
    y: clamp(Number(s.y ?? 0.4), -1, 1),
    spread: clamp(Number(s.spread ?? 0.3), 0, 1),
    palette: s.palette ?? ['cyan', 'violet', 'amber', 'pink', 'green'][idx % 5],
  }));
  let roomName = spec.roomName ?? 'Studio Hall';
  let roomSize = clamp(Number(spec.roomSize ?? 0.68), 0.25, 1);
  let damping = clamp(Number(spec.damping ?? 0.35), 0, 1);
  const distRange =
    Array.isArray(spec.distRange) && spec.distRange.length === 2
      ? [Number(spec.distRange[0]), Number(spec.distRange[1])]
      : [0, 10];
  let activeIdx = 0;
  let dragging = false;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};

  if (spec.height) element.style.height = `${spec.height}px`;
  else element.style.height = '280px';
  element.style.touchAction = 'none';
  element.tabIndex = 0;
  element.setAttribute('role', 'group');
  element.setAttribute('aria-label', `${roomName} 2D spatial panner`);

  function roomBounds(w, h) {
    const padX = 20;
    const padT = 24;
    const padB = 22;
    const maxW = Math.max(60, w - padX * 2);
    const maxH = Math.max(60, h - padT - padB);
    const scale = 0.68 + roomSize * 0.32;
    const rw = maxW * scale;
    const rh = maxH * scale;
    const rx = (w - rw) / 2;
    const ry = padT + (maxH - rh) / 2;
    return { rx, ry, rw, rh, cx: rx + rw / 2, cy: ry + rh / 2 };
  }

  const srcToPx = (src, box) => ({
    px: box.cx + src.x * (box.rw * 0.44),
    py: box.cy - src.y * (box.rh * 0.44),
  });

  const { paint, on, cleanup } = setupCanvas(element, 'mf-spatial-panner', (canvas) => {
    const { ctx, w, h } = getCtx(canvas, element, 320, 280);
    const theme = resolveTheme(element);
    const r = theme.radii.well;

    fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);

    const box = roomBounds(w, h);
    const { rx, ry, rw, rh, cx, cy } = box;

    // Acoustic room enclosure walls
    fillRoundedRect(
      ctx,
      rx,
      ry,
      rw,
      rh,
      theme.radii.control,
      mixHex(theme.surfaces.well, theme.surfaces.panel, 0.45),
    );
    strokeRoundedRect(ctx, rx, ry, rw, rh, theme.radii.control, theme.surfaces.borderStrong, 1.2);

    // Distance rings + cardinal axes
    ctx.strokeStyle = theme.surfaces.grid;
    ctx.lineWidth = 1;
    const maxRad = Math.min(rw, rh) * 0.44;
    for (const k of [0.35, 0.68, 1]) {
      ctx.beginPath();
      ctx.arc(cx, cy, maxRad * k, 0, Math.PI * 2);
      ctx.stroke();
    }
    ctx.beginPath();
    ctx.moveTo(cx, ry + 2);
    ctx.lineTo(cx, ry + rh - 2);
    ctx.moveTo(rx + 2, cy);
    ctx.lineTo(rx + rw - 2, cy);
    ctx.stroke();

    // First-order geometric early reflection rays for active source (image-source bounces)
    const active = sources[activeIdx];
    if (active) {
      const { px, py } = srcToPx(active, box);
      const col = resolvePalettePair(theme, active.palette).colour;
      const bounceAlpha = (1 - damping * 0.65) * (theme.mode === 'light' ? 0.42 : 0.36);
      const bounces = [
        // Left wall reflection point
        { bx: rx, by: py + ((cy - py) * (px - rx)) / Math.max(1, px - rx + (cx - rx)) },
        // Right wall reflection point
        {
          bx: rx + rw,
          by: py + ((cy - py) * (rx + rw - px)) / Math.max(1, rx + rw - px + (rx + rw - cx)),
        },
        // Front (top) wall reflection point
        { bx: px + ((cx - px) * (py - ry)) / Math.max(1, py - ry + (cy - ry)), by: ry },
        // Rear (bottom) wall reflection point
        {
          bx: px + ((cx - px) * (ry + rh - py)) / Math.max(1, ry + rh - py + (ry + rh - cy)),
          by: ry + rh,
        },
      ];
      ctx.strokeStyle = withAlpha(col, bounceAlpha);
      ctx.lineWidth = 1;
      ctx.setLineDash([3, 3]);
      for (const b of bounces) {
        ctx.beginPath();
        ctx.moveTo(px, py);
        ctx.lineTo(b.bx, b.by);
        ctx.lineTo(cx, cy);
        ctx.stroke();
      }
      ctx.setLineDash([]);

      // Direct line from source to listener
      ctx.strokeStyle = withAlpha(col, 0.72);
      ctx.lineWidth = 1.25;
      ctx.beginPath();
      ctx.moveTo(px, py);
      ctx.lineTo(cx, cy);
      ctx.stroke();
    }

    // Listener head icon at center (facing top = front stage)
    ctx.fillStyle = theme.surfaces.control;
    ctx.strokeStyle = theme.ink.muted;
    ctx.lineWidth = 1.2;
    ctx.beginPath();
    ctx.arc(cx, cy, 8, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
    // Nose pointer facing forward
    ctx.fillStyle = theme.ink.text;
    ctx.beginPath();
    ctx.moveTo(cx, cy - 11.5);
    ctx.lineTo(cx - 3, cy - 7.5);
    ctx.lineTo(cx + 3, cy - 7.5);
    ctx.closePath();
    ctx.fill();

    // Sound sources + stereo spread halos
    sources.forEach((src, idx) => {
      const { px, py } = srcToPx(src, box);
      const col = resolvePalettePair(theme, src.palette).colour;
      const isSel = idx === activeIdx;
      const haloR = 10 + src.spread * 24;
      ctx.fillStyle = withAlpha(col, isSel ? 0.2 : 0.12);
      ctx.beginPath();
      ctx.arc(px, py, haloR, 0, Math.PI * 2);
      ctx.fill();
      ctx.strokeStyle = withAlpha(col, isSel ? 0.5 : 0.25);
      ctx.lineWidth = 1;
      ctx.stroke();

      ctx.fillStyle = isSel ? col : theme.surfaces.panel;
      ctx.strokeStyle = col;
      ctx.lineWidth = isSel ? 2 : 1.5;
      ctx.beginPath();
      ctx.arc(px, py, isSel ? 7 : 5.5, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();

      ctx.font = `600 9px ${theme.typography.mono}`;
      ctx.fillStyle = isSel ? theme.ink.text : theme.ink.muted;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'bottom';
      ctx.fillText(src.label, px, py - 9);
    });

    // Top header + bottom active source telemetry (Azimuth, Distance, Spread)
    ctx.font = `600 9.5px ${theme.typography.mono}`;
    ctx.textAlign = 'left';
    ctx.textBaseline = 'top';
    ctx.fillStyle = active ? resolvePalettePair(theme, active.palette).colour : theme.accent;
    ctx.fillText(w < 260 ? roomName.toUpperCase() : `SPACE · ${roomName.toUpperCase()}`, 7, 5);
    if (w >= 260) {
      ctx.textAlign = 'right';
      ctx.fillStyle = theme.ink.muted;
      ctx.fillText(
        `SIZE ${Math.round(roomSize * 100)}% · DAMP ${Math.round(damping * 100)}%`,
        w - 7,
        5,
      );
    }

    if (active) {
      const rNorm = Math.min(1, Math.hypot(active.x, active.y));
      const azDeg =
        rNorm < 1e-4 ? 0 : Math.round((-Math.atan2(active.x, active.y) * 180) / Math.PI);
      const distM = (distRange[0] + rNorm * (distRange[1] - distRange[0])).toFixed(1);
      ctx.textAlign = 'left';
      ctx.textBaseline = 'bottom';
      ctx.fillStyle = resolvePalettePair(theme, active.palette).colour;
      const summary =
        w < 260
          ? `AZ ${azDeg >= 0 ? '+' : ''}${azDeg}° · ${distM}m`
          : `${active.label}: Az ${azDeg >= 0 ? '+' : ''}${azDeg}° · ${distM} m · Spread ${Math.round(active.spread * 100)}%`;
      ctx.fillText(summary, 7, h - 4);
      if (w >= 340) {
        ctx.textAlign = 'right';
        ctx.fillStyle = theme.ink.dim;
        ctx.fillText('Drag source · Scroll = spread', w - 7, h - 4);
      }
    }
    ctx.textAlign = 'left';
    ctx.textBaseline = 'top';

    strokeRoundedRect(
      ctx,
      0.5,
      0.5,
      w - 1,
      h - 1,
      r,
      dragging ? theme.accent : theme.surfaces.border,
      1,
    );
  });

  function updateActiveFromPointer(e) {
    const rect = element.getBoundingClientRect();
    const box = roomBounds(rect.width, rect.height);
    const src = sources[activeIdx];
    if (!src) return;
    let nx = (e.clientX - rect.left - box.cx) / Math.max(1, box.rw * 0.44);
    let ny = -(e.clientY - rect.top - box.cy) / Math.max(1, box.rh * 0.44);
    const rad = Math.hypot(nx, ny);
    if (rad < 0.025) {
      nx = 0;
      ny = 0;
    } else if (rad > 1) {
      nx /= rad;
      ny /= rad;
    }
    src.x = clamp(nx, -1, 1);
    src.y = clamp(ny, -1, 1);
    paint();
    onChange(
      activeIdx,
      { ...src },
      sources.map((s) => ({ ...s })),
    );
  }

  let panPointerId = null;
  on(element, 'pointerdown', (e) => {
    if (panPointerId !== null && panPointerId !== e.pointerId) return;
    if (e.pointerType === 'mouse' && e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    const rect = element.getBoundingClientRect();
    const box = roomBounds(rect.width, rect.height);
    const mx = e.clientX - rect.left;
    const my = e.clientY - rect.top;
    let best = activeIdx;
    let bestD = e.pointerType === 'touch' ? 30 : 22;
    sources.forEach((src, i) => {
      const { px, py } = srcToPx(src, box);
      const d = Math.hypot(mx - px, my - py);
      if (d < bestD) {
        bestD = d;
        best = i;
      }
    });
    activeIdx = best;
    dragging = true;
    panPointerId = e.pointerId;
    try {
      element.setPointerCapture?.(e.pointerId);
    } catch {}
    updateActiveFromPointer(e);
  });
  on(element, 'pointermove', (e) => {
    if (!dragging || (panPointerId !== null && e.pointerId !== panPointerId)) return;
    e.preventDefault();
    updateActiveFromPointer(e);
  });
  for (const ev of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    on(element, ev, (e) => {
      if (panPointerId !== null && e.pointerId !== panPointerId) return;
      if (dragging) {
        dragging = false;
        panPointerId = null;
        paint();
      }
    });
  }
  on(element, 'wheel', (e) => {
    const src = sources[activeIdx];
    if (!src) return;
    e.preventDefault();
    src.spread = clamp(src.spread + (e.deltaY < 0 ? 0.05 : -0.05), 0, 1);
    paint();
    onChange(
      activeIdx,
      { ...src },
      sources.map((s) => ({ ...s })),
    );
  });

  paint();
  return finishMount(
    {
      element,
      paint,
      getSources: () => sources.map((s) => ({ ...s })),
      setSource(idx, patch) {
        if (!sources[idx]) return;
        sources[idx] = {
          ...sources[idx],
          ...patch,
          x: clamp(Number(patch.x ?? sources[idx].x), -1, 1),
          y: clamp(Number(patch.y ?? sources[idx].y), -1, 1),
          spread: clamp(Number(patch.spread ?? sources[idx].spread), 0, 1),
        };
        paint();
      },
      setSources(next) {
        if (!Array.isArray(next)) return;
        sources = next.map((s, idx) => ({
          id: s.id ?? `src-${idx + 1}`,
          label: s.label ?? `S${idx + 1}`,
          x: clamp(Number(s.x ?? 0), -1, 1),
          y: clamp(Number(s.y ?? 0.4), -1, 1),
          spread: clamp(Number(s.spread ?? 0.3), 0, 1),
          palette: s.palette ?? ['cyan', 'violet', 'amber', 'pink', 'green'][idx % 5],
        }));
        paint();
      },
      setRoom({ name, size, damping: nextDamp } = {}) {
        if (name !== undefined) roomName = String(name);
        if (size !== undefined) roomSize = clamp(Number(size), 0.25, 1);
        if (nextDamp !== undefined) damping = clamp(Number(nextDamp), 0, 1);
        paint();
      },
      onChange(cb) {
        onChange = typeof cb === 'function' ? cb : () => {};
      },
      destroy() {
        cleanup();
      },
    },
    spec,
  );
}
