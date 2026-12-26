// @ts-self-types="./mixing-widgets.d.ts"
// Vertical console mixing fader and 2D acoustic spatial/room panner widgets.
// Zero dependencies, theme-reactive across all Manifold ThemeTokens & skins.
import { fillRoundedRect, strokeRoundedRect } from './compact-slider.js';
import { attachContextMenu } from './context-menu.js';
import { focusWithoutRing } from './a11y.js';
import { enableTouchSurface } from './touch-drag.js';
import {
  drawVerticalFaderModulation,
  parseModulationInput,
  parseModulationRange,
} from './modulation-visuals.js';
import {
  resolveControlTypography,
  resolveWidgetAccentColour,
  resolveWidgetSurfaceInk,
} from './control-styles.js';
import {
  contrastInk,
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
  const syncDisabledAria = () => {
    element.tabIndex = disabled ? -1 : 0;
    if (disabled) element.setAttribute('aria-disabled', 'true');
    else element.removeAttribute?.('aria-disabled');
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

  const { paint, on, cleanup } = setupCanvas(
    element,
    isRail ? 'mf-fader-rail' : 'mf-fader',
    (canvas) => {
      const { ctx, w, h } = getCtx(canvas, element, isRail ? 40 : 68, isRail ? 128 : 240);
      const theme = resolveTheme(element);
      const surfaceInk = resolveWidgetSurfaceInk(element, theme);
      const r = theme.radii.well;
      const accent = resolveWidgetAccentColour(element, theme, {
        palette: paletteKey,
        colour: colourOverride,
        fallback: isRail ? surfaceInk.accent : resolvePalettePair(theme, 'blue').colour,
        surfaceInk,
      });
      const norm = toNorm(value);

      if (isRail) {
        const typography = resolveControlTypography(element, theme, { labelPx: 9, valuePx: 9 });
        const topPad = showValue ? Math.ceil(typography.valueSize + 7) : 6;
        const bottomPad = label ? Math.ceil(typography.labelSize + 7) : 6;
        const thumbH = 8;
        const thumbW = clamp(Math.round(w * 0.56), 14, Math.max(14, w - 8));
        const trackH = Math.max(24, h - topPad - bottomPad);
        const travelH = Math.max(12, trackH - thumbH);
        const travelTop = topPad + thumbH / 2;
        const trackX = Math.round(w / 2);
        const railW = clamp(Math.round(w * 0.16), 4, 8);
        const railR = railW / 2;
        const activeCol = disabled ? surfaceInk.dim : accent;

        ctx.save();
        if (disabled) ctx.globalAlpha = 0.44;

        // Vertical rail track
        fillRoundedRect(ctx, trackX - railW / 2, topPad, railW, trackH, railR, surfaceInk.track);
        strokeRoundedRect(
          ctx,
          trackX - railW / 2 + 0.5,
          topPad + 0.5,
          railW - 1,
          trackH - 1,
          railR,
          withAlpha(surfaceInk.border, 0.55),
          1,
        );

        // Module-colored active fill bar
        const thumbY = travelTop + (1 - norm) * travelH;
        const fillTop = thumbY;
        const fillH = Math.max(0, topPad + trackH - fillTop);
        if (fillH > 0) {
          if (dragging && !disabled) {
            fillRoundedRect(
              ctx,
              trackX - railW / 2 - 1,
              fillTop,
              railW + 2,
              fillH,
              railR,
              withAlpha(activeCol, 0.25),
            );
          }
          fillRoundedRect(ctx, trackX - railW / 2, fillTop, railW, fillH, railR, activeCol);
        }

        // Crisp thumb bar
        const tx = Math.round(trackX - thumbW / 2);
        const ty = Math.round(thumbY - thumbH / 2);
        const thumbR = Math.min(thumbH / 2, theme.radii.control + 1);
        const thumbFill = dragging ? activeCol : hovered ? surfaceInk.capHover : surfaceInk.cap;
        fillRoundedRect(ctx, tx, ty, thumbW, thumbH, thumbR, thumbFill);
        strokeRoundedRect(
          ctx,
          tx + 0.5,
          ty + 0.5,
          thumbW - 1,
          thumbH - 1,
          thumbR,
          dragging ? activeCol : surfaceInk.border,
          1,
        );
        ctx.fillStyle = dragging ? contrastInk(activeCol, theme) : activeCol;
        ctx.fillRect(tx + 3, Math.round(thumbY) - 0.5, Math.max(2, thumbW - 6), 1.5);

        // PC-017 static modulation range + live mono/stereo micro-bars
        const railModX = Math.min(w - 5, Math.round(tx + thumbW + 2));
        drawVerticalFaderModulation(ctx, {
          element,
          theme,
          railX: railModX,
          travelTop,
          travelHeight: travelH,
          norm,
          modRange,
          modState,
        });

        // Value readout (top) + label (bottom)
        if (showValue) {
          ctx.font = `600 ${typography.valueSize}px ${typography.valueFont}`;
          ctx.textAlign = 'center';
          ctx.textBaseline = 'top';
          ctx.fillStyle = dragging && !disabled ? activeCol : surfaceInk.text;
          ctx.fillText(fmtDb(value), w / 2, 2);
        }
        if (label) {
          ctx.font = `600 ${typography.labelSize}px ${typography.labelFont}`;
          ctx.textAlign = 'center';
          ctx.textBaseline = 'bottom';
          ctx.fillStyle = surfaceInk.muted;
          ctx.fillText(label, w / 2, h - 2);
        }
        ctx.textAlign = 'left';
        ctx.restore();
        return;
      }

      const wellText = theme.ink.wellText ?? surfaceInk.text;
      const wellMuted = theme.ink.wellMuted ?? surfaceInk.muted;
      const wellDim = theme.ink.wellDim ?? wellMuted ?? surfaceInk.dim;

      fillRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, theme.surfaces.well);

      const topPad = 18;
      const bottomPad = 24;
      const trackH = Math.max(40, h - topPad - bottomPad);
      const capH = 22;
      const travelH = Math.max(16, trackH - capH);
      const travelTop = topPad + capH / 2;

      const trackX = showMeter ? Math.round(w * 0.5) : Math.round(w * 0.56);
      const tickX = Math.max(22, trackX - 18);
      const meterX = Math.min(w - 13, trackX + 14);

      // Scale ticks (dB or linear)
      ctx.font = `500 7.5px ${theme.typography.mono}`;
      ctx.textAlign = 'right';
      ctx.textBaseline = 'middle';
      const ticks = !isDbTaper
        ? [0, 0.25, 0.5, 0.75, 1].map((t) => {
            const tv = fromNorm(t);
            const labelTxt =
              minDb >= 0 && maxDb <= 1.0001
                ? `${Math.round(tv * 100)}`
                : Math.abs(tv) >= 1000
                  ? `${(tv / 1000).toFixed(1)}k`
                  : Math.abs(tv) >= 10
                    ? `${Math.round(tv)}`
                    : `${Number(tv.toFixed(1))}`;
            const isZero = minDb < 0 && maxDb > 0 ? Math.abs(tv) < 1e-4 : Math.abs(tv - 1) < 0.05;
            return { db: tv, label: labelTxt, zero: isZero };
          })
        : FADER_TICKS.map((t) => ({ ...t, zero: t.db === 0 }));
      for (const tick of ticks) {
        if (tick.db < minDb - 1e-4 || tick.db > maxDb + 1e-4) continue;
        const ty = Math.round(travelTop + (1 - toNorm(tick.db)) * travelH) + 0.5;
        const isZero = tick.zero;
        ctx.strokeStyle = isZero ? accent : (theme.surfaces.grid ?? theme.surfaces.border);
        ctx.lineWidth = isZero ? 1.2 : 1;
        ctx.beginPath();
        ctx.moveTo(tickX + 1, ty);
        ctx.lineTo(trackX - 5, ty);
        ctx.stroke();
        ctx.fillStyle = isZero ? wellText : wellDim;
        ctx.fillText(tick.label, tickX - 1, ty);
      }

      // Recessed fader slot
      const slotW = 5;
      fillRoundedRect(
        ctx,
        trackX - slotW / 2,
        topPad + 2,
        slotW,
        trackH - 4,
        theme.radii.control,
        theme.mode === 'light' ? (theme.surfaces.grid ?? theme.surfaces.border) : '#060709',
      );

      // Active throw fill below cap
      const capY = travelTop + (1 - norm) * travelH;
      const fillH = Math.max(0, topPad + trackH - 2 - capY);
      if (fillH > 0) {
        fillRoundedRect(ctx, trackX - 1.5, capY, 3, fillH, 1, accent);
      }

      // Flanking live stereo L/R meter
      if (showMeter && w >= 58) {
        const mW = 3.5;
        const mH = trackH - 4;
        const mTop = topPad + 2;
        for (let ch = 0; ch < 2; ch++) {
          const mx = meterX + ch * (mW + 1.5);
          const lv = ch === 0 ? levelL : levelR;
          const pk = ch === 0 ? peakL : peakR;
          fillRoundedRect(ctx, mx, mTop, mW, mH, 1, theme.surfaces.control);
          const fh = Math.round(mH * lv);
          if (fh > 0) {
            const g = ctx.createLinearGradient(0, mTop + mH, 0, mTop);
            g.addColorStop(0, theme.status.live);
            g.addColorStop(0.75, theme.status.live);
            g.addColorStop(0.9, theme.status.warn);
            g.addColorStop(1, theme.status.err);
            ctx.fillStyle = g;
            ctx.fillRect(mx, mTop + mH - fh, mW, fh);
          }
          if (pk > 0.02) {
            const py = Math.round(mTop + mH - mH * pk);
            ctx.fillStyle = pk > 0.9 ? theme.status.err : theme.status.warn;
            ctx.fillRect(mx, py, mW, 1.5);
          }
        }
      }

      // Sculpted fader cap
      const capW = Math.min(24, Math.max(16, w * 0.34));
      const cx = trackX - capW / 2;
      const cy = capY - capH / 2;
      if (theme.id === 'eurorack') {
        const cg = ctx.createLinearGradient(cx, cy, cx, cy + capH);
        cg.addColorStop(0, dragging ? '#d8dfe8' : '#a7b0be');
        cg.addColorStop(0.35, '#59616f');
        cg.addColorStop(0.5, '#3b414b');
        cg.addColorStop(0.65, '#59616f');
        cg.addColorStop(1, '#262b33');
        ctx.fillStyle = cg;
      } else if (theme.mode === 'light') {
        const cg = ctx.createLinearGradient(cx, cy, cx, cy + capH);
        cg.addColorStop(0, dragging ? '#ffffff' : '#f8f6f1');
        cg.addColorStop(1, '#d2cdc1');
        ctx.fillStyle = cg;
      } else {
        const cg = ctx.createLinearGradient(cx, cy, cx, cy + capH);
        cg.addColorStop(
          0,
          dragging
            ? theme.surfaces.controlActive
            : hovered
              ? theme.surfaces.controlHover
              : theme.surfaces.control,
        );
        cg.addColorStop(1, theme.surfaces.panel);
        ctx.fillStyle = cg;
      }
      ctx.beginPath();
      ctx.roundRect(cx, cy, capW, capH, theme.radii.control);
      ctx.fill();
      ctx.strokeStyle = dragging
        ? accent
        : hovered
          ? theme.surfaces.borderStrong
          : theme.surfaces.border;
      ctx.lineWidth = 1;
      ctx.stroke();

      // Recessed center indicator notch on cap
      ctx.fillStyle = accent;
      ctx.fillRect(cx + 2, Math.round(capY) - 0.5, capW - 4, 2);

      // Static modulation range preview + live mono/stereo modulation micro-bars
      const railX =
        showMeter && w >= 58
          ? Math.max(trackX + 4, Math.min(meterX - 5, Math.round(cx + capW - 1)))
          : Math.min(w - 6, Math.round(cx + capW + 2));
      drawVerticalFaderModulation(ctx, {
        element,
        theme,
        railX,
        travelTop,
        travelHeight: travelH,
        norm,
        modRange,
        modState,
      });

      // Top dB readout + bottom channel label
      ctx.font = `600 9px ${theme.typography.mono}`;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'top';
      ctx.fillStyle = dragging ? accent : wellText;
      ctx.fillText(fmtDb(value), w / 2, 4);

      ctx.font = `700 9.5px ${theme.typography.ui}`;
      ctx.textBaseline = 'bottom';
      ctx.fillStyle = wellMuted;
      ctx.fillText(label, w / 2, h - 5);
      ctx.textAlign = 'left';

      strokeRoundedRect(ctx, 0.5, 0.5, w - 1, h - 1, r, dragging ? accent : surfaceInk.border, 1);
    },
  );

  function setValue(nextDb, emit = false) {
    let clamped = clamp(Number(nextDb), minDb, maxDb);
    if (stepSize > 0) {
      clamped = clamp(minDb + Math.round((clamped - minDb) / stepSize) * stepSize, minDb, maxDb);
    }
    const eps = Math.min(1e-4, Math.max(1e-7, Math.abs(maxDb - minDb) * 1e-6));
    if (!Number.isFinite(clamped) || Math.abs(clamped - value) < eps) return;
    value = clamped;
    element.setAttribute('aria-valuenow', String(Number(value.toFixed(4))));
    paint();
    if (emit) onChange(value);
  }

  let faderPointerId = null;
  on(element, 'pointerdown', (e) => {
    if (disabled) return;
    if (e.isPrimary === false) return;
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
  on(element, 'wheel', (e) => {
    if (disabled) return;
    e.preventDefault();
    const dir = e.deltaY < 0 ? 1 : -1;
    if (isLog) {
      const stepNorm = e.shiftKey ? 0.005 : 0.025;
      setValue(fromNorm(toNorm(value) + dir * stepNorm), true);
      return;
    }
    const baseStep = stepSize > 0 ? stepSize : isLinear ? (maxDb - minDb) / 40 : 1.0;
    const step = stepSize > 0 ? stepSize : e.shiftKey ? baseStep * 0.2 : baseStep;
    setValue(value + dir * step, true);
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
    } else if (e.key === 'Home') {
      e.preventDefault();
      setValue(maxDb, true);
    } else if (e.key === 'End') {
      e.preventDefault();
      setValue(minDb, true);
    }
  });

  paint();
  let detachCtx = null;
  const handle = finishMount(
    {
      element,
      paint,
      getValue: () => value,
      setValue,
      setLabel(next) {
        label = String(next ?? '');
        element.setAttribute('aria-label', label ? `${label} fader` : 'Fader');
        paint();
      },
      setDisabled(next) {
        disabled = Boolean(next);
        if (disabled) {
          dragging = false;
          faderPointerId = null;
        }
        syncDisabledAria();
        paint();
      },
      setLevel(l, r = l) {
        levelL = clamp(Number(l) || 0, 0, 1);
        levelR = clamp(Number(r) || 0, 0, 1);
        peakL = Math.max(levelL, peakL * 0.95);
        peakR = Math.max(levelR, peakR * 0.95);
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
    if (e.isPrimary === false) return;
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
