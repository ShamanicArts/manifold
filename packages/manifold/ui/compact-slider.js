// @ts-self-types="./compact-slider.d.ts"
// Direct browser port of manifold/ui/widgets/slider.lua's compact retained
// display list and mouse mapping, upgraded to react live to Manifold themes
// and optional skin renderer hooks (`theme.renderers.slider`).
import {
  isLightColor,
  observeResize,
  onThemeChange,
  resolvePalettePair,
  resolveTheme,
  finishMount,
} from './theme.js';
import { focusWithoutRing } from './a11y.js';
import { enableTouchSurface } from './touch-drag.js';
import {
  drawHorizontalSliderModulation,
  parseModulationInput,
  parseModulationRange,
  resolveLiveModulation,
  resolveModColour,
  resolveStereoModColours,
} from './modulation-visuals.js';

const clamp = (value, low, high) => Math.max(low, Math.min(high, value));
const round = (value) => Math.floor(value + 0.5);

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
  element.classList?.add('mf-slider');
  const paletteKey = typeof spec.palette === 'string' ? spec.palette : null;
  let explicitStyle = spec.style ? { ...spec.style } : null;
  const canvas = document.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = '100%';
  canvas.style.height = '100%';
  enableTouchSurface(canvas);
  element.append(canvas);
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
    if (paletteKey) return resolvePalettePair(theme, paletteKey);
    if (explicitStyle) {
      const base = resolvePalettePair(theme, 'blue');
      const colour = explicitStyle.colour ?? explicitStyle.color ?? base.colour;
      const bg =
        theme.trackStyle === 'recessed' && !spec.preserveBg
          ? theme.surfaces.well
          : (explicitStyle.bg ?? base.bg);
      return { colour, bg, text: explicitStyle.text };
    }
    return resolvePalettePair(theme, 'blue');
  }

  function paint() {
    const width = element.clientWidth;
    const height = element.clientHeight;
    if (!width || !height) return;
    const theme = resolveTheme(element);
    const style = currentStyle(theme);
    const scale = element.getBoundingClientRect().width / width;
    const ratio = Math.min((devicePixelRatio || 1) * scale, 3);
    const pixelWidth = Math.round(width * ratio);
    const pixelHeight = Math.round(height * ratio);
    if (canvas.width !== pixelWidth || canvas.height !== pixelHeight) {
      canvas.width = pixelWidth;
      canvas.height = pixelHeight;
    }
    const ctx = canvas.getContext('2d');
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.clearRect(0, 0, width, height);

    const baseT = clamp(toUnit(value), 0, 1);
    const fontSize = spec.fontSize ?? Math.min(10.5, Math.max(8, height - 13));
    const valueText = spec.showValue !== false ? formatValue() : '';

    if (typeof theme.renderers?.slider === 'function') {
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
      return;
    }

    const r = theme.radii.control;
    const trackIsLight = isLightColor(style.bg);
    fillRoundedRect(ctx, 0, 0, width, height, r, style.bg);
    const fill = dragging
      ? brighten(style.colour, trackIsLight ? -16 : 20)
      : hovered
        ? brighten(style.colour, trackIsLight ? -8 : 10)
        : style.colour;

    if (spec.bidirectional) {
      const centerX = round(
        width * clamp(((min + max) / 2 - min) / Math.max(0.001, max - min), 0, 1),
      );
      const valueX = round(width * baseT);
      fillRoundedRect(
        ctx,
        Math.min(centerX, valueX),
        0,
        Math.abs(valueX - centerX),
        height,
        r,
        fill,
      );
      ctx.fillStyle = trackIsLight ? 'rgba(26,28,32,0.45)' : rgba(0x70e2e8f0);
      ctx.fillRect(Math.max(0, centerX - 1), 2, 2, Math.max(1, height - 4));
    } else {
      fillRoundedRect(ctx, 0, 0, Math.max(0, round(width * baseT)), height, r, fill);
    }

    if (trackIsLight) {
      strokeRoundedRect(
        ctx,
        0.5,
        0.5,
        width - 1,
        height - 1,
        r,
        hovered || dragging ? theme.surfaces.borderStrong : theme.surfaces.border,
        1,
      );
    } else {
      fillRoundedRect(ctx, 0, 0, width, height, r, hovered ? 0x36000000 : 0x2a000000);
      if (theme.radii.control === 0 || theme.trackStyle === 'recessed') {
        strokeRoundedRect(
          ctx,
          0.5,
          0.5,
          width - 1,
          height - 1,
          r,
          hovered || dragging ? theme.surfaces.borderStrong : theme.surfaces.border,
          1,
        );
      }
    }

    const textColor = style.text ?? (trackIsLight ? '#14161a' : '#f4f7fb');
    const valColor = style.text ?? (trackIsLight ? '#1a1c20' : '#e4eaf3');
    const shadowColor = trackIsLight ? 'rgba(255,255,255,0.55)' : 0x90000000;

    if (label) {
      let caption = label,
        labelWidth = Math.max(1, width - 6);
      if (spec.fitLabel && spec.showValue !== false) {
        ctx.font = `${fontSize}px sans-serif`;
        labelWidth = Math.max(1, width - ctx.measureText(valueText).width - 18);
        if (ctx.measureText(caption).width > labelWidth - 8) {
          while (caption.length && ctx.measureText(caption + '…').width > labelWidth - 8)
            caption = caption.slice(0, -1);
          caption += '…';
        }
      }
      if (!trackIsLight)
        drawText(ctx, caption, 4, 1, labelWidth, height, shadowColor, 'left', fontSize);
      drawText(ctx, caption, 3, 0, labelWidth, height, textColor, 'left', fontSize);
    }
    if (valueText) {
      if (!trackIsLight)
        drawText(
          ctx,
          valueText,
          4,
          1,
          Math.max(1, width - 6),
          height,
          shadowColor,
          'right',
          fontSize,
        );
      drawText(ctx, valueText, 3, 0, Math.max(1, width - 6), height, valColor, 'right', fontSize);
    }
    drawHorizontalSliderModulation(ctx, {
      element,
      theme,
      x: 0,
      y: 0,
      width,
      norm: baseT,
      modRange,
      modState,
      trackIsLight,
    });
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

  let disposed = false;
  const listeners = [];
  const on = (target, type, fn, options) => {
    target.addEventListener(type, fn, options);
    listeners.push([target, type, fn, options]);
  };
  let activePointerId = null;
  on(element, 'pointerdown', (event) => {
    if (event.isPrimary === false) return;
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
      dragging = false;
      activePointerId = null;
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
      if (logarithmic) {
        const normStep = event.altKey ? 0.002 : event.shiftKey ? 0.1 : 0.01;
        setValue(fromUnit(clamp(toUnit(value) + dir * normStep, 0, 1)), true);
      } else {
        const increment =
          step >= 1
            ? step
            : (step || (max - min) / 100) / (event.altKey || event.shiftKey ? 10 : 1);
        const next = round((value + dir * increment) / increment) * increment;
        setValue(clamp(next, min, max), true);
      }
    } else if (event.key === 'PageUp') {
      setValue(fromUnit(clamp(toUnit(value) + 0.1, 0, 1)), true);
    } else if (event.key === 'PageDown') {
      setValue(fromUnit(clamp(toUnit(value) - 0.1, 0, 1)), true);
    } else if (event.key === 'Home') setValue(min, true);
    else if (event.key === 'End') setValue(max, true);
    else return;
    event.preventDefault();
  });
  element.setAttribute('aria-valuemin', String(min));
  element.setAttribute('aria-valuemax', String(max));
  element.setAttribute('aria-valuenow', String(value));
  element.setAttribute('aria-valuetext', formatValue());
  element.setAttribute('aria-label', label);
  const unsubTheme = onThemeChange(() => {
    if (!disposed) paint();
  });
  const stopResize = observeResize(element, () => {
    if (!disposed) paint();
  });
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
        paint();
      },
      setLabel(next) {
        if (label === String(next ?? '')) return;
        label = String(next ?? '');
        element.setAttribute('aria-label', label);
        paint();
      },
      setModulation(depth, colour) {
        modState = parseModulationInput(depth, colour, defaultModColour);
        paint();
      },
      setModulationRange(minNorm, maxNorm, colour) {
        modRange = parseModulationRange(minNorm, maxNorm, colour);
        paint();
      },
      onChange(callback) {
        onChange = callback;
      },
      paint,
      destroy() {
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
        canvas.remove();
      },
    },
    spec,
  );
}
