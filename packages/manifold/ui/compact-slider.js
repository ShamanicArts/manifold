// @ts-self-types="./compact-slider.d.ts"
// Direct browser port of manifold/ui/widgets/slider.lua's compact retained
// display list and mouse mapping, upgraded to react live to Manifold themes
// and optional skin renderer hooks (`theme.renderers.slider`).
import {
  isLightColor,
  mixHex,
  onThemeChange,
  relativeLuminance,
  resolvePalettePair,
  resolveTheme,
  finishMount,
} from './theme.js';
import { focusWithoutRing } from './a11y.js';
import { enableTouchSurface } from './touch-drag.js';
import { createWheelController } from './wheel-control.js';
import { applyControlPalette, ensureDomControlStyles } from './dom-primitives.js';
import {
  drawHorizontalSliderModulation,
  modRangeEqual,
  modStateEqual,
  parseModulationInput,
  parseModulationRange,
  resolveCssModColour,
  resolveCssStereoModColours,
  resolveLiveModulation,
  resolveModColour,
  resolveStereoModColours,
} from './modulation-visuals.js';

const clamp = (value, low, high) => Math.max(low, Math.min(high, value));
const round = (value) => Math.floor(value + 0.5);

function contrastRatio(a, b) {
  const la = relativeLuminance(a);
  const lb = relativeLuminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

function pickReadableSliderInk(preferred, surfaceHex) {
  if (
    typeof preferred === 'string' &&
    /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.test(preferred) &&
    contrastRatio(preferred, surfaceHex) >= 4.5
  ) {
    return preferred;
  }
  const dark = '#0b0e14';
  const light = '#f4f7fb';
  return contrastRatio(dark, surfaceHex) >= contrastRatio(light, surfaceHex) ? dark : light;
}

export function rgba(argb) {
  if (typeof argb === 'string') return argb;
  const value = argb;
  return `rgba(${(value >>> 16) & 255},${(value >>> 8) & 255},${value & 255},${((value >>> 24) & 255) / 255})`;
}

export function brighten(hex, amount) {
  const value = Number.parseInt(hex.slice(1), 16);
  const channels = [16, 8, 0].map((shift) => clamp(((value >>> shift) & 255) + amount, 0, 255));
  return `#${channels.map((channel) => channel.toString(16).padStart(2, '0')).join('')}`;
}

export function darken(hex, amount) {
  return brighten(hex, -amount);
}

export function fillRoundedRect(ctx, x, y, width, height, radius, color) {
  if (width <= 0 || height <= 0) return;
  ctx.fillStyle = rgba(color);
  ctx.beginPath();
  ctx.roundRect(x, y, width, height, Math.min(radius, width / 2, height / 2));
  ctx.fill();
}

export function strokeRoundedRect(ctx, x, y, width, height, radius, color, thickness = 1) {
  if (width <= 0 || height <= 0 || thickness <= 0) return;
  ctx.strokeStyle = rgba(color);
  ctx.lineWidth = thickness;
  ctx.beginPath();
  ctx.roundRect(x, y, width, height, Math.min(radius, width / 2, height / 2));
  ctx.stroke();
}

export function drawText(ctx, text, x, y, width, height, color, align, fontSize) {
  ctx.save();
  ctx.beginPath();
  ctx.rect(x, y, width, height);
  ctx.clip();
  ctx.font = `${fontSize}px sans-serif`;
  ctx.textBaseline = 'top';
  ctx.fillStyle = rgba(color);
  // RuntimeNodeRenderer.cpp applies a 4px text inset on both alignments.
  const measured = ctx.measureText(text);
  const textX =
    align === 'right'
      ? x + Math.max(0, width - measured.width - 4)
      : align === 'center'
        ? x + Math.max(0, (width - measured.width) / 2)
        : x + 4;
  const textY = y + Math.max(0, (height - fontSize) / 2);
  ctx.fillText(text, textX, textY);
  ctx.restore();
}

export function mountCompactSlider(element, spec = {}) {
  const doc = element?.ownerDocument ?? globalThis.document ?? null;
  ensureDomControlStyles(doc);
  element.classList?.add('mf-slider');
  const paletteKey = typeof spec.palette === 'string' ? spec.palette : null;
  let explicitStyle = spec.style ? { ...spec.style } : null;

  const fillEl = doc.createElement('div');
  fillEl.className = 'mf-slider-fill';
  const edgeEl = doc.createElement('div');
  edgeEl.className = 'mf-slider-edge';
  const rangeEl = doc.createElement('div');
  rangeEl.className = 'mf-slider-mod-range';
  rangeEl.hidden = true;
  const liveEl = doc.createElement('div');
  liveEl.className = 'mf-slider-mod-live';
  liveEl.hidden = true;
  const liveREl = doc.createElement('div');
  liveREl.className = 'mf-slider-mod-live-r';
  liveREl.hidden = true;
  const contentEl = doc.createElement('div');
  contentEl.className = 'mf-slider-content';
  const labelEl = doc.createElement('span');
  labelEl.className = 'mf-slider-label';
  const valueEl = doc.createElement('span');
  valueEl.className = 'mf-slider-value';
  contentEl.append(labelEl, valueEl);
  element.append(fillEl, edgeEl, rangeEl, liveEl, liveREl, contentEl);

  let canvas = null;
  element.tabIndex = 0;
  element.setAttribute('role', 'slider');
  element.setAttribute('aria-orientation', 'horizontal');
  enableTouchSurface(element);
  const min = spec.min ?? 0;
  const max = spec.max ?? 1;
  const step = spec.step ?? 0;
  const defaultValue = spec.value ?? min;
  let value = defaultValue;
  let label = spec.label ?? '';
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
  let pointerAnchor;
  let fineDrag = false;
  let onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};
  const onGestureStart = typeof spec.onGestureStart === 'function' ? spec.onGestureStart : null;
  const onGestureEnd = typeof spec.onGestureEnd === 'function' ? spec.onGestureEnd : null;
  let disposed = false;
  const logarithmic = spec.scale === 'log' && min > 0 && max > min;
  const exponential = spec.scale === 'exp' && max > min;
  const toUnit = (next) =>
    logarithmic
      ? Math.log(Math.max(min, next) / min) / Math.log(max / min)
      : exponential
        ? Math.sqrt(clamp((next - min) / Math.max(0.001, max - min), 0, 1))
        : (next - min) / Math.max(0.001, max - min);
  const fromUnit = (unit) => {
    const raw = logarithmic
      ? min * Math.pow(max / min, unit)
      : exponential
        ? min + unit * unit * (max - min)
        : min + unit * (max - min);
    return clamp(raw, min, max);
  };

  function formatValue() {
    if (spec.format) return spec.format(value);
    const suffix = spec.suffix ?? '';
    if (step >= 1) return `${round(value)}${suffix}`;
    if (Math.abs(value) >= 1000) return `${value.toFixed(0)}${suffix}`;
    if (Math.abs(value) >= 100) return `${value.toFixed(1)}${suffix}`;
    if (Math.abs(value) > 0 && Math.abs(value) < 0.1) return `${value.toFixed(3)}${suffix}`;
    return `${value.toFixed(2)}${suffix}`;
  }

  function currentStyle(theme) {
    if (paletteKey) {
      const pair = resolvePalettePair(theme, paletteKey);
      return { colour: pair.colour, bg: pair.bg, text: explicitStyle?.text ?? null };
    }
    if (explicitStyle) {
      const base = resolvePalettePair(theme, 'blue');
      const colour = explicitStyle.colour ?? explicitStyle.color ?? base.colour;
      const bg =
        theme.trackStyle === 'recessed' && !spec.preserveBg
          ? theme.surfaces.well
          : (explicitStyle.bg ?? base.bg);
      return { colour, bg, text: explicitStyle.text ?? null };
    }
    const base = resolvePalettePair(theme, 'blue');
    return { colour: base.colour, bg: base.bg, text: null };
  }

  function syncPalette(theme) {
    if (paletteKey) {
      applyControlPalette(element, { palette: paletteKey });
    } else if (explicitStyle) {
      const colour = explicitStyle.colour ?? explicitStyle.color ?? null;
      applyControlPalette(element, { palette: colour ? null : 'blue', colour });
      if (!paletteKey) element.removeAttribute?.('data-mf-palette');
      if (!paletteKey && colour) {
        // Explicit colour is carried by --mc-accent; clear any stale palette key.
        element.removeAttribute?.('data-mf-palette');
      }
    } else {
      applyControlPalette(element, { palette: 'blue' });
    }
    if (element.style?.setProperty) {
      const textColour = explicitStyle?.text ?? null;
      if (textColour) element.style.setProperty('--mc-ink', textColour);
      else element.style.removeProperty?.('--mc-ink');
      let bg = !paletteKey && explicitStyle ? (explicitStyle.bg ?? null) : null;
      if (
        !paletteKey &&
        explicitStyle &&
        !bg &&
        theme?.trackStyle === 'recessed' &&
        !spec.preserveBg
      ) {
        bg = 'var(--mf-surface-well, var(--mf-bg))';
      }
      if (bg) element.style.setProperty('--mc-track', bg);
      else element.style.removeProperty?.('--mc-track');
    }
  }

  function setNodeHidden(node, hidden) {
    if (Boolean(node.hidden) === hidden) return;
    node.hidden = hidden;
  }

  function ensureCanvas() {
    if (canvas) return canvas;
    canvas = doc.createElement('canvas');
    canvas.style.display = 'block';
    canvas.style.width = '100%';
    canvas.style.height = '100%';
    enableTouchSurface(canvas);
    element.append(canvas);
    return canvas;
  }

  function hideDomNodes(hidden) {
    for (const node of [fillEl, edgeEl, rangeEl, liveEl, liveREl, contentEl]) {
      setNodeHidden(node, hidden);
    }
  }

  function paintCanvasFallback(theme) {
    const target = ensureCanvas();
    hideDomNodes(true);
    const width = element.clientWidth;
    const height = element.clientHeight;
    if (!width || !height) return;
    const style = currentStyle(theme);
    const rect =
      typeof element.getBoundingClientRect === 'function'
        ? element.getBoundingClientRect()
        : { width };
    const scale = rect.width / width;
    const ratio = Math.min(
      (globalThis.devicePixelRatio || 1) * (Number.isFinite(scale) && scale > 0 ? scale : 1),
      3,
    );
    const pixelWidth = Math.round(width * ratio);
    const pixelHeight = Math.round(height * ratio);
    if (target.width !== pixelWidth || target.height !== pixelHeight) {
      target.width = pixelWidth;
      target.height = pixelHeight;
    }
    const ctx = target.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.clearRect(0, 0, width, height);

    const baseT = clamp(toUnit(value), 0, 1);
    const fontSize = spec.fontSize ?? Math.min(10.5, Math.max(8, height - 13));
    const valueText = spec.showValue !== false ? formatValue() : '';
    const modLive = resolveLiveModulation(modState, baseT);
    const stereoCols = resolveStereoModColours(element, theme, modState.colour);
    theme.renderers.slider(ctx, {
      width,
      height,
      unit: baseT,
      value,
      min,
      max,
      colour: style.colour,
      bg: style.bg,
      label,
      valueText,
      hovered,
      dragging,
      fontSize,
      bidirectional: Boolean(spec.bidirectional),
      modDepth: modLive.active ? modLive.deltaL : 0,
      modColour: modLive.stereo
        ? stereoCols.left
        : resolveModColour(element, theme, modState.colour, '--mf-mod'),
      modColourR: stereoCols.right,
      modRightAlpha: stereoCols.rightAlpha,
      modRange,
      modRangeColour: modRange
        ? resolveModColour(element, theme, modRange.colour, '--mf-mod')
        : null,
      modLive,
      theme,
    });
  }

  function updateModulationDom(baseT) {
    if (modRange) {
      setNodeHidden(rangeEl, false);
      rangeEl.style.left = `${modRange.min * 100}%`;
      rangeEl.style.width = `${(modRange.max - modRange.min) * 100}%`;
      rangeEl.style.background = resolveCssModColour(modRange.colour, '--mf-mod');
    } else {
      setNodeHidden(rangeEl, true);
      rangeEl.style.left = '';
      rangeEl.style.width = '';
    }

    const live = resolveLiveModulation(modState, baseT);
    if (!live.active) {
      setNodeHidden(liveEl, true);
      setNodeHidden(liveREl, true);
      return;
    }

    if (!live.stereo) {
      const start = Math.min(baseT, live.endL);
      const span = Math.abs(live.endL - baseT);
      setNodeHidden(liveEl, false);
      liveEl.style.left = `${start * 100}%`;
      liveEl.style.width = `${span * 100}%`;
      liveEl.style.background = resolveCssModColour(modState.colour, '--mf-mod');
      liveEl.style.opacity = '1';
      setNodeHidden(liveREl, true);
      return;
    }

    const cols = resolveCssStereoModColours(modState.colour);
    if (Math.abs(live.endL - baseT) >= 1e-3) {
      setNodeHidden(liveEl, false);
      liveEl.style.left = `${Math.min(baseT, live.endL) * 100}%`;
      liveEl.style.width = `${Math.abs(live.endL - baseT) * 100}%`;
      liveEl.style.background = cols.left;
      liveEl.style.opacity = '1';
    } else {
      setNodeHidden(liveEl, true);
    }
    if (Math.abs(live.endR - baseT) >= 1e-3) {
      setNodeHidden(liveREl, false);
      liveREl.style.left = `${Math.min(baseT, live.endR) * 100}%`;
      liveREl.style.width = `${Math.abs(live.endR - baseT) * 100}%`;
      liveREl.style.background = cols.right;
      liveREl.style.opacity = String(cols.rightAlpha);
    } else {
      setNodeHidden(liveREl, true);
    }
  }

  function paint() {
    if (disposed) return;
    const theme = resolveTheme(element);
    if (typeof theme.renderers?.slider === 'function') {
      paintCanvasFallback(theme);
      return;
    }
    if (canvas) {
      canvas.remove?.();
      canvas = null;
    }
    hideDomNodes(false);

    const baseT = clamp(toUnit(value), 0, 1);
    const valueText = spec.showValue !== false ? formatValue() : '';

    fillEl.hidden = false;
    edgeEl.hidden = false;
    contentEl.hidden = false;

    if (spec.bidirectional) {
      const centerNorm = clamp(((min + max) / 2 - min) / Math.max(0.001, max - min), 0, 1);
      const span = Math.abs(baseT - centerNorm);
      const start = Math.min(baseT, centerNorm);
      fillEl.style.transform = `translateX(${start * 100}%) scaleX(${span})`;
      fillEl.style.transformOrigin = 'left center';
      fillEl.style.left = '0';
      fillEl.style.width = '100%';
      edgeEl.style.left = `${baseT * 100}%`;
    } else {
      fillEl.style.transform = `scaleX(${baseT})`;
      fillEl.style.transformOrigin = 'left center';
      fillEl.style.left = '0';
      fillEl.style.width = '100%';
      edgeEl.style.left = `${baseT * 100}%`;
    }

    labelEl.textContent = label;
    valueEl.textContent = valueText;
    updateModulationDom(baseT);
  }

  function setValue(next, emit = false) {
    const numeric = Number(next);
    if (!Number.isFinite(numeric)) return;
    const normalized = clamp(numeric, min, max);
    if (normalized === value) return;
    value = normalized;
    element.setAttribute('aria-valuenow', String(value));
    element.setAttribute('aria-valuetext', formatValue());
    paint();
    if (emit) onChange(value);
  }

  function valueFromPointer(event) {
    const bounds = element.getBoundingClientRect();
    const fraction = clamp((event.clientX - bounds.left) / Math.max(1, bounds.width), 0, 1);
    const unit = fineDrag
      ? clamp(
          pointerAnchor.unit +
            ((event.clientX - pointerAnchor.x) / Math.max(1, bounds.width)) * 0.1,
          0,
          1,
        )
      : fraction;
    const raw = fromUnit(unit);
    const snapped = step > 0 ? round(raw / step) * step : raw;
    setValue(clamp(snapped, min, max), true);
  }

  function stepBy(dir, event = {}) {
    if (logarithmic) {
      const normStep = event.altKey ? 0.002 : event.shiftKey ? 0.1 : 0.01;
      setValue(fromUnit(clamp(toUnit(value) + dir * normStep, 0, 1)), true);
      return;
    }
    const increment =
      step >= 1 ? step : (step || (max - min) / 100) / (event.altKey || event.shiftKey ? 10 : 1);
    const next = round((value + dir * increment) / increment) * increment;
    setValue(clamp(next, min, max), true);
  }

  const listeners = [];
  const on = (target, type, fn, options) => {
    target.addEventListener(type, fn, options);
    listeners.push([target, type, fn, options]);
  };
  let activePointerId = null;
  on(element, 'pointerdown', (event) => {
    if (activePointerId !== null && activePointerId !== event.pointerId) return;
    if (event.pointerType === 'mouse' && event.button !== 0) return;
    event.preventDefault?.();
    dragging = true;
    activePointerId = event.pointerId;
    fineDrag = event.shiftKey;
    pointerAnchor = { x: event.clientX, unit: toUnit(value) };
    focusWithoutRing(element);
    try {
      element.setPointerCapture?.(event.pointerId);
    } catch {}
    onGestureStart?.(value);
    valueFromPointer(event);
    paint();
  });
  on(element, 'pointermove', (event) => {
    if (!dragging || (activePointerId !== null && event.pointerId !== activePointerId)) return;
    event.preventDefault?.();
    valueFromPointer(event);
  });
  for (const name of ['pointerup', 'pointercancel', 'lostpointercapture']) {
    on(element, name, (event) => {
      if (activePointerId !== null && event.pointerId !== activePointerId) return;
      const wasDragging = dragging;
      dragging = false;
      activePointerId = null;
      if (wasDragging) onGestureEnd?.(value);
      paint();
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
  on(element, 'dblclick', () => setValue(defaultValue, true));
  on(element, 'keydown', (event) => {
    const dir =
      event.key === 'ArrowRight' || event.key === 'ArrowUp'
        ? 1
        : event.key === 'ArrowLeft' || event.key === 'ArrowDown'
          ? -1
          : 0;
    if (dir !== 0) {
      stepBy(dir, event);
    } else if (event.key === 'PageUp') {
      setValue(fromUnit(clamp(toUnit(value) + 0.1, 0, 1)), true);
    } else if (event.key === 'PageDown') {
      setValue(fromUnit(clamp(toUnit(value) - 0.1, 0, 1)), true);
    } else if (event.key === 'Home') setValue(min, true);
    else if (event.key === 'End') setValue(max, true);
    else return;
    event.preventDefault();
  });
  const detachWheel = createWheelController(element, {
    mode: spec.wheel ?? 'always',
    discrete: step >= 1,
    onGestureStart: () => onGestureStart?.(value),
    onGestureEnd: () => onGestureEnd?.(value),
    onStep: (steps, scale) => {
      if (logarithmic) {
        setValue(fromUnit(clamp(toUnit(value) + steps * 0.01 * scale, 0, 1)), true);
        return;
      }
      if (step >= 1) {
        const next = round((value + Math.sign(steps) * step) / step) * step;
        setValue(clamp(next, min, max), true);
        return;
      }
      const baseInc = step || (max - min) / 100;
      const next = value + steps * baseInc * scale;
      const snapped = step > 0 && scale === 1 ? round(next / step) * step : next;
      setValue(clamp(snapped, min, max), true);
    },
  });
  element.setAttribute('aria-valuemin', String(min));
  element.setAttribute('aria-valuemax', String(max));
  element.setAttribute('aria-valuenow', String(value));
  element.setAttribute('aria-valuetext', formatValue());
  element.setAttribute('aria-label', label);
  syncPalette(resolveTheme(element));
  const unsubTheme = onThemeChange(() => {
    if (!disposed) paint();
  });
  paint();
  let initRafId = null;
  if (typeof globalThis.requestAnimationFrame === 'function') {
    initRafId = globalThis.requestAnimationFrame(() => {
      initRafId = null;
      if (!disposed) paint();
    });
  }
  return finishMount(
    {
      getValue: () => value,
      setValue,
      setStyle(next) {
        explicitStyle = next ? { ...next } : null;
        syncPalette(resolveTheme(element));
        paint();
      },
      setLabel(next) {
        if (label === String(next ?? '')) return;
        label = String(next ?? '');
        element.setAttribute('aria-label', label);
        paint();
      },
      setModulation(depth, colour) {
        const next = parseModulationInput(depth, colour, defaultModColour);
        if (modStateEqual(modState, next)) return;
        modState = next;
        paint();
      },
      setModulationRange(minNorm, maxNorm, colour) {
        const next = parseModulationRange(minNorm, maxNorm, colour);
        if (modRangeEqual(modRange, next)) return;
        modRange = next;
        paint();
      },
      onChange(callback) {
        onChange = callback;
      },
      paint,
      destroy() {
        if (disposed) return;
        disposed = true;
        if (initRafId !== null && typeof globalThis.cancelAnimationFrame === 'function') {
          globalThis.cancelAnimationFrame(initRafId);
          initRafId = null;
        }
        for (const [target, type, fn, options] of listeners) {
          target.removeEventListener(type, fn, options);
        }
        listeners.length = 0;
        detachWheel();
        unsubTheme();
        fillEl.remove?.();
        edgeEl.remove?.();
        rangeEl.remove?.();
        liveEl.remove?.();
        liveREl.remove?.();
        contentEl.remove?.();
        canvas?.remove?.();
        canvas = null;
      },
    },
    spec,
  );
}
