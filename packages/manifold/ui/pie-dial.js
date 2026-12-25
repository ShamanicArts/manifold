// @ts-self-types="./pie-dial.d.ts"
// Compact frameless circular modulation-amount dial primitive for @shamanicarts/manifold/ui.
// Supports unipolar/bipolar wedges, stereo split indicator, aux halo ring, bypassed slash,
// unbounded vertical pointer drag, wheel scrub, keyboard navigation, and right-click context menu.
// Zero hardcoded hex colours: all chrome resolves through Manifold ThemeTokens and `--mf-*` CSS tokens.

import { attachContextMenu } from './context-menu.js';
import { resolveModColour } from './modulation-visuals.js';
import { enableTouchSurface } from './touch-drag.js';
import { finishMount, observeResize, onThemeChange, resolveTheme } from './theme.js';

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const TWO_PI = Math.PI * 2;
const TOP_ANGLE = -Math.PI * 0.5;

function readCssToken(element, tokenName) {
  if (!tokenName || typeof tokenName !== 'string') return '';
  if (element && typeof globalThis.getComputedStyle === 'function') {
    try {
      const computed = globalThis.getComputedStyle(element)?.getPropertyValue?.(tokenName)?.trim();
      if (computed) return computed;
    } catch {}
  }
  let cur = element ?? null;
  while (cur) {
    const val = cur.style?.getPropertyValue?.(tokenName)?.trim();
    if (val) return val;
    cur = cur.parentElement ?? null;
  }
  return globalThis.document?.documentElement?.style?.getPropertyValue?.(tokenName)?.trim() || '';
}

function getDocument(node) {
  return node?.ownerDocument ?? globalThis.document ?? null;
}

function getWindow(doc) {
  return doc?.defaultView ?? globalThis.window ?? globalThis;
}

/**
 * Mount a compact frameless circular modulation-amount pie dial into `element`.
 */
export function mountPieDial(element, spec = {}) {
  const fixedSize = Number(spec.size) > 0 ? Math.max(12, Math.round(Number(spec.size))) : null;
  const fallbackSize = fixedSize ?? 22;
  const min = Number.isFinite(spec.min) ? Number(spec.min) : -1;
  const max = Number.isFinite(spec.max) ? Number(spec.max) : 1;
  const defaultValue = clamp(Number(spec.defaultValue ?? 0), min, max);

  let value = clamp(Number(spec.value ?? defaultValue), min, max);
  let bipolar = Boolean(spec.bipolar);
  let bypassed = Boolean(spec.bypassed);
  let stereo = Boolean(spec.stereo);
  let colour = spec.colour ?? spec.color ?? null;
  let auxColour = spec.auxColour ?? spec.auxColor ?? null;
  let selected = Boolean(spec.selected);
  let dropHighlight = false;
  let hovered = false;
  let dragging = false;
  let disposed = false;

  const onChange = typeof spec.onChange === 'function' ? spec.onChange : () => {};
  const onDragStart = typeof spec.onDragStart === 'function' ? spec.onDragStart : null;
  const onDragEnd = typeof spec.onDragEnd === 'function' ? spec.onDragEnd : null;
  const onRemove = typeof spec.onRemove === 'function' ? spec.onRemove : null;
  const onToggleBypass = typeof spec.onToggleBypass === 'function' ? spec.onToggleBypass : null;
  const onHoverStart = typeof spec.onHoverStart === 'function' ? spec.onHoverStart : null;
  const onHoverEnd = typeof spec.onHoverEnd === 'function' ? spec.onHoverEnd : null;

  const doc = getDocument(element);
  const win = getWindow(doc);

  element.classList?.add?.('mf-pie-dial');
  if (fixedSize !== null) {
    element.style.width = `${fixedSize}px`;
    element.style.height = `${fixedSize}px`;
  }
  enableTouchSurface(element);
  element.tabIndex = spec.focusable === false ? -1 : 0;
  element.setAttribute('role', 'slider');
  element.setAttribute('aria-valuemin', String(min));
  element.setAttribute('aria-valuemax', String(max));
  element.setAttribute('aria-valuenow', value.toFixed(3));
  if (spec.ariaLabel) element.setAttribute('aria-label', String(spec.ariaLabel));

  const canvas = doc.createElement('canvas');
  canvas.style.display = 'block';
  canvas.style.width = fixedSize !== null ? `${fixedSize}px` : '100%';
  canvas.style.height = fixedSize !== null ? `${fixedSize}px` : '100%';
  enableTouchSurface(canvas);
  element.replaceChildren(canvas);

  function resolveSize() {
    if (fixedSize !== null) return fixedSize;
    const cw = Number(element.clientWidth) || 0;
    const ch = Number(element.clientHeight) || 0;
    const measured = cw > 0 && ch > 0 ? Math.min(cw, ch) : cw || ch || fallbackSize;
    return Math.max(12, Math.round(measured));
  }

  function paint() {
    if (disposed) return;
    const size = resolveSize();
    const dpr = Math.min(Number(win?.devicePixelRatio) || 1, 3);
    const pw = Math.max(1, Math.round(size * dpr));
    if (canvas.width !== pw || canvas.height !== pw) {
      canvas.width = pw;
      canvas.height = pw;
    }
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, size, size);

    const theme = resolveTheme(element);
    const wellBg = readCssToken(element, '--mf-surface-well') || theme.surfaces.well;
    const borderIdle = readCssToken(element, '--mf-border-strong') || theme.surfaces.borderStrong;
    const inkText = readCssToken(element, '--mf-well-text') || theme.ink.wellText || theme.ink.text;
    const errColour = resolveModColour(element, theme, null, '--mf-err');
    const wedgeColour = resolveModColour(element, theme, colour, '--mf-mod');
    const resolvedAux = auxColour
      ? resolveModColour(element, theme, auxColour, '--mf-accent')
      : null;

    const cx = size * 0.5;
    const cy = size * 0.5;
    const outerR = size * 0.5 - 1.5;

    // Outer drop-target or aux-modulation halo ring
    if (dropHighlight || resolvedAux) {
      ctx.save();
      ctx.beginPath();
      ctx.arc(cx, cy, outerR + 0.5, 0, TWO_PI);
      ctx.strokeStyle = dropHighlight ? inkText : resolvedAux;
      ctx.lineWidth = dropHighlight ? 2 : 1.3;
      if (!dropHighlight) ctx.setLineDash([2.5, 2]);
      ctx.stroke();
      ctx.restore();
    }

    // Recessed circular well
    ctx.save();
    ctx.beginPath();
    ctx.arc(cx, cy, outerR - 0.5, 0, TWO_PI);
    ctx.fillStyle = wellBg;
    ctx.fill();

    // Filled circular pie wedge
    const span = Math.max(1e-6, Math.max(Math.abs(min), Math.abs(max)));
    const mag = clamp(Math.abs(value) / span, 0, 1);
    const pieR = Math.max(2, outerR - 2.2);
    if (mag > 0.005) {
      ctx.save();
      ctx.globalAlpha = bypassed ? 0.24 : dragging || hovered ? 0.96 : 0.84;
      ctx.fillStyle = wedgeColour;
      ctx.beginPath();
      ctx.moveTo(cx, cy);
      if (bipolar) {
        const half = mag * Math.PI;
        ctx.arc(cx, cy, pieR, TOP_ANGLE - half, TOP_ANGLE + half, false);
      } else if (value >= 0) {
        ctx.arc(cx, cy, pieR, TOP_ANGLE, TOP_ANGLE + mag * TWO_PI, false);
      } else {
        ctx.arc(cx, cy, pieR, TOP_ANGLE, TOP_ANGLE - mag * TWO_PI, true);
      }
      ctx.closePath();
      ctx.fill();
      ctx.restore();
    }

    // Optional stereo L/R split hairline
    if (stereo && !bypassed) {
      ctx.save();
      ctx.strokeStyle = wellBg;
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.moveTo(cx, cy - pieR);
      ctx.lineTo(cx, cy + pieR);
      ctx.stroke();
      ctx.restore();
    }

    // 12-o'clock reference tick
    ctx.save();
    ctx.strokeStyle = inkText;
    ctx.globalAlpha = bipolar ? 0.95 : 0.55;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(cx, cy - pieR - 0.5);
    ctx.lineTo(cx, cy - pieR * 0.45);
    ctx.stroke();
    ctx.restore();

    // Center hub dot
    ctx.save();
    ctx.beginPath();
    ctx.arc(cx, cy, Math.max(1.4, size * 0.09), 0, TWO_PI);
    ctx.fillStyle = bypassed ? borderIdle : inkText;
    ctx.globalAlpha = bypassed ? 0.85 : dragging || hovered ? 1 : 0.9;
    ctx.fill();
    ctx.restore();

    // Bypassed diagonal slash
    if (bypassed) {
      ctx.save();
      const d = pieR * 0.72;
      ctx.strokeStyle = errColour;
      ctx.globalAlpha = 0.9;
      ctx.lineWidth = 1.5;
      ctx.lineCap = 'round';
      ctx.beginPath();
      ctx.moveTo(cx - d, cy + d);
      ctx.lineTo(cx + d, cy - d);
      ctx.stroke();
      ctx.restore();
    }

    // Outer rim
    ctx.beginPath();
    ctx.arc(cx, cy, outerR - 0.5, 0, TWO_PI);
    ctx.strokeStyle =
      dragging || selected || dropHighlight ? inkText : bypassed ? borderIdle : wedgeColour;
    ctx.globalAlpha = dragging || hovered || selected || dropHighlight ? 1 : bypassed ? 0.55 : 0.75;
    ctx.lineWidth = dragging || hovered || selected ? 1.5 : 1.1;
    ctx.stroke();
    ctx.restore();
  }

  function setValue(next, emit = false, meta = {}) {
    const clamped = clamp(Number(next) || 0, min, max);
    if (Math.abs(clamped - value) < 1e-5 && !meta.force) return;
    value = clamped;
    element.setAttribute('aria-valuenow', value.toFixed(3));
    paint();
    if (emit) onChange(value, meta);
  }

  const listeners = [];
  const on = (target, type, fn, options) => {
    target.addEventListener(type, fn, options);
    listeners.push([target, type, fn, options]);
  };

  let activePointerId = null;
  let startY = 0;
  let startVal = 0;
  let moved = false;

  on(element, 'pointerdown', (e) => {
    if (e.isPrimary === false) return;
    if (e.button === 1) {
      e.preventDefault();
      e.stopPropagation?.();
      onToggleBypass?.();
      return;
    }
    if (e.button !== undefined && e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation?.();
    activePointerId = e.pointerId ?? 0;
    startY = e.clientY;
    startVal = value;
    moved = false;
    dragging = true;
    try {
      element.setPointerCapture?.(activePointerId);
    } catch {}
    onDragStart?.(value, e);
    paint();
  });

  on(element, 'pointermove', (e) => {
    if (!dragging || (activePointerId !== null && (e.pointerId ?? 0) !== activePointerId)) return;
    e.preventDefault();
    const dy = startY - e.clientY;
    if (Math.abs(dy) > 2) moved = true;
    const sens = e.shiftKey ? 420 : 120;
    const rangeSpan = Math.max(1e-6, (max - min) * 0.5);
    const next = clamp(startVal + (dy / sens) * rangeSpan, min, max);
    setValue(next, true, { dragging: true, clientX: e.clientX, clientY: e.clientY });
  });

  const endDrag = (e) => {
    if (!dragging) return;
    if (activePointerId !== null && e?.pointerId !== undefined && e.pointerId !== activePointerId) {
      return;
    }
    dragging = false;
    activePointerId = null;
    try {
      if (e?.pointerId !== undefined) element.releasePointerCapture?.(e.pointerId);
    } catch {}
    onDragEnd?.(value, { moved });
    paint();
  };

  on(element, 'pointerup', endDrag);
  on(element, 'pointercancel', endDrag);
  on(element, 'lostpointercapture', endDrag);

  on(element, 'pointerenter', () => {
    hovered = true;
    onHoverStart?.();
    paint();
  });

  on(element, 'pointerleave', () => {
    hovered = false;
    onHoverEnd?.();
    paint();
  });

  on(element, 'dblclick', (e) => {
    e.preventDefault();
    e.stopPropagation?.();
    if (onRemove) onRemove();
    else setValue(defaultValue, true, { reset: true });
  });

  on(
    element,
    'wheel',
    (e) => {
      e.preventDefault();
      e.stopPropagation?.();
      const step = e.shiftKey ? 0.01 : 0.05;
      const dir = e.deltaY < 0 ? 1 : -1;
      setValue(value + dir * step, true, { wheel: true });
    },
    { passive: false },
  );

  on(element, 'keydown', (e) => {
    const step = e.shiftKey ? 0.01 : 0.05;
    if (e.key === 'ArrowUp' || e.key === 'ArrowRight') {
      e.preventDefault();
      setValue(value + step, true);
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowLeft') {
      e.preventDefault();
      setValue(value - step, true);
    } else if (e.key === 'PageUp') {
      e.preventDefault();
      setValue(value + 0.1, true);
    } else if (e.key === 'PageDown') {
      e.preventDefault();
      setValue(value - 0.1, true);
    } else if (e.key === 'Home') {
      e.preventDefault();
      setValue(min, true);
    } else if (e.key === 'End') {
      e.preventDefault();
      setValue(max, true);
    } else if (e.key === 'Delete' || e.key === 'Backspace') {
      e.preventDefault();
      if (onRemove) onRemove();
      else setValue(defaultValue, true, { reset: true });
    }
  });

  let detachCtx = null;
  if (
    typeof spec.contextMenu === 'function' ||
    (spec.contextMenu && typeof spec.contextMenu === 'object')
  ) {
    detachCtx = attachContextMenu(element, spec.contextMenu);
  }

  const stopResize = observeResize(element, paint);
  const unsubTheme = onThemeChange(paint);
  let initRafId = null;
  if (typeof globalThis.requestAnimationFrame === 'function') {
    initRafId = globalThis.requestAnimationFrame(() => {
      initRafId = null;
      paint();
    });
  }

  paint();

  const setColour = (next) => {
    colour = next ? String(next) : null;
    paint();
  };
  const setAuxColour = (next) => {
    auxColour = next ? String(next) : null;
    paint();
  };

  return finishMount(
    {
      element,
      paint,
      getValue: () => value,
      setValue,
      setBipolar(next) {
        bipolar = Boolean(next);
        paint();
      },
      setBypassed(next) {
        bypassed = Boolean(next);
        paint();
      },
      setStereo(next) {
        stereo = Boolean(next);
        paint();
      },
      setColour,
      setColor: setColour,
      setAuxColour,
      setAuxColor: setAuxColour,
      setSelected(next) {
        selected = Boolean(next);
        paint();
      },
      setDropHighlight(next) {
        const b = Boolean(next);
        if (b !== dropHighlight) {
          dropHighlight = b;
          paint();
        }
      },
      destroy() {
        if (disposed) return;
        disposed = true;
        if (initRafId !== null && typeof globalThis.cancelAnimationFrame === 'function') {
          globalThis.cancelAnimationFrame(initRafId);
          initRafId = null;
        }
        stopResize();
        unsubTheme();
        detachCtx?.();
        detachCtx = null;
        for (const [target, type, fn, options] of listeners) {
          target.removeEventListener(type, fn, options);
        }
        listeners.length = 0;
        element.replaceChildren();
      },
    },
    spec,
  );
}
