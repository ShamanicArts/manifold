// @ts-self-types="./pie-dial.d.ts"
// Compact frameless circular modulation-amount dial primitive for @shamanicarts/manifold/ui.
// Supports unipolar/bipolar wedges, stereo split indicator, aux halo ring, bypassed slash,
// unbounded vertical pointer drag, wheel scrub, keyboard navigation, and right-click context menu.
// Zero hardcoded hex colours: all chrome resolves through Manifold ThemeTokens and `--mf-*` CSS tokens.

import { attachContextMenu } from './context-menu.js';
import { ensureDomControlStyles, svgArcPathRad, svgEl, svgWedgePathRad } from './dom-primitives.js';
import { resolveCssModColour } from './modulation-visuals.js';
import { enableTouchSurface } from './touch-drag.js';
import { finishMount, onThemeChange } from './theme.js';

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const TWO_PI = Math.PI * 2;
const TOP_ANGLE = -Math.PI * 0.5;
const CENTER = 12;
const PIE_RADIUS = 8.3;

function getDocument(node) {
  return node?.ownerDocument ?? globalThis.document ?? null;
}

function setAttr(el, name, value) {
  if (!el) return;
  if (value === null || value === undefined) {
    if (el.hasAttribute?.(name)) el.removeAttribute?.(name);
    return;
  }
  const next = String(value);
  if (el.getAttribute?.(name) !== next) el.setAttribute(name, next);
}

function setHidden(el, hidden) {
  if (!el) return;
  setAttr(el, 'display', hidden ? 'none' : null);
  if (hidden) {
    if (el.style) el.style.display = 'none';
  } else if (el.style) {
    el.style.removeProperty?.('display');
    el.style.display = '';
  }
}

/**
 * Mount a compact frameless circular modulation-amount pie dial into `element`.
 */
export function mountPieDial(element, spec = {}) {
  const fixedSize = Number(spec.size) > 0 ? Math.max(12, Math.round(Number(spec.size))) : null;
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
  ensureDomControlStyles(doc);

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

  const svg = svgEl(
    'svg',
    {
      class: 'mf-pie-dial-svg',
      viewBox: '0 0 24 24',
      'data-mf-dial': 'true',
      'aria-hidden': 'true',
    },
    doc,
  );

  const halo = svgEl(
    'circle',
    {
      class: 'mf-pie-dial-halo',
      cx: CENTER,
      cy: CENTER,
      r: 10.8,
      fill: 'none',
      stroke: 'var(--mf-accent)',
      'stroke-width': 1.3,
      display: 'none',
    },
    doc,
  );
  const well = svgEl(
    'circle',
    {
      class: 'mf-pie-dial-well',
      cx: CENTER,
      cy: CENTER,
      r: 9.5,
      fill: 'var(--mf-surface-well)',
      stroke: 'var(--mf-border-strong)',
      'stroke-width': 1,
    },
    doc,
  );
  const wedge = svgEl(
    'path',
    {
      class: 'mf-pie-dial-wedge',
      d: '',
      fill: resolveCssModColour(colour, '--mf-mod'),
      display: 'none',
    },
    doc,
  );
  const stereoGroup = svgEl('g', { class: 'mf-pie-dial-stereo', display: 'none' }, doc);
  const stereoArc = svgEl(
    'path',
    {
      class: 'mf-pie-dial-stereo-arc',
      d: svgArcPathRad(CENTER, CENTER, PIE_RADIUS * 0.5, TOP_ANGLE, TOP_ANGLE + Math.PI),
      fill: 'none',
      stroke: 'var(--mf-surface-well)',
      'stroke-width': 1.2,
    },
    doc,
  );
  const stereoDot = svgEl(
    'circle',
    {
      class: 'mf-pie-dial-stereo-dot',
      cx: CENTER,
      cy: CENTER,
      r: 1.3,
      fill: 'var(--mf-surface-well)',
    },
    doc,
  );
  stereoGroup.append(stereoArc, stereoDot);
  const slash = svgEl(
    'line',
    {
      class: 'mf-pie-dial-slash',
      x1: CENTER - PIE_RADIUS * 0.72,
      y1: CENTER + PIE_RADIUS * 0.72,
      x2: CENTER + PIE_RADIUS * 0.72,
      y2: CENTER - PIE_RADIUS * 0.72,
      stroke: resolveCssModColour(null, '--mf-err'),
      'stroke-width': 1.5,
      'stroke-linecap': 'round',
      opacity: 0.9,
      display: 'none',
    },
    doc,
  );
  const highlight = svgEl(
    'circle',
    {
      class: 'mf-pie-dial-highlight',
      cx: CENTER,
      cy: CENTER,
      r: 10.3,
      fill: 'none',
      stroke: 'var(--mf-well-text, var(--mf-text))',
      'stroke-width': 1.5,
      display: 'none',
    },
    doc,
  );
  svg.append(halo, well, wedge, stereoGroup, slash, highlight);
  element.replaceChildren(svg);

  function paint() {
    if (disposed) return;
    const wedgeColour = resolveCssModColour(colour, '--mf-mod');
    const resolvedAux = auxColour ? resolveCssModColour(auxColour, '--mf-accent') : null;

    // Aux / drop-target outer halo ring.
    const haloVisible = Boolean(dropHighlight || resolvedAux);
    setHidden(halo, !haloVisible);
    if (haloVisible) {
      setAttr(halo, 'stroke', dropHighlight ? 'var(--mf-well-text, var(--mf-text))' : resolvedAux);
      setAttr(halo, 'stroke-width', dropHighlight ? 2 : 1.3);
      setAttr(halo, 'stroke-dasharray', dropHighlight ? null : '2.5 2');
    }

    // Filled circular pie wedge from 12 o'clock, scaled by value magnitude.
    const span = Math.max(1e-6, Math.max(Math.abs(min), Math.abs(max)));
    const mag = clamp(Math.abs(value) / span, 0, 1);
    if (mag > 0.005) {
      let path = '';
      if (bipolar) {
        const half = mag * Math.PI;
        path = svgWedgePathRad(CENTER, CENTER, PIE_RADIUS, TOP_ANGLE - half, TOP_ANGLE + half);
      } else if (value >= 0) {
        path = svgWedgePathRad(CENTER, CENTER, PIE_RADIUS, TOP_ANGLE, TOP_ANGLE + mag * TWO_PI);
      } else {
        path = svgWedgePathRad(CENTER, CENTER, PIE_RADIUS, TOP_ANGLE, TOP_ANGLE - mag * TWO_PI);
      }
      setHidden(wedge, !path);
      setAttr(wedge, 'd', path);
      setAttr(wedge, 'fill', wedgeColour);
      setAttr(wedge, 'opacity', bypassed ? 0.24 : dragging || hovered ? 0.96 : 0.84);
    } else {
      setHidden(wedge, true);
      setAttr(wedge, 'd', '');
    }

    // Stereo split inner arc/dot indicator.
    setHidden(stereoGroup, !stereo);
    if (stereo) {
      setAttr(stereoArc, 'stroke', 'var(--mf-surface-well)');
      setAttr(stereoDot, 'fill', 'var(--mf-surface-well)');
    }

    // Bypassed diagonal slash.
    setHidden(slash, !bypassed);
    if (bypassed) {
      setAttr(slash, 'stroke', resolveCssModColour(null, '--mf-err'));
    }

    // Center selection / hover highlight ring.
    setHidden(highlight, !(selected || hovered || dragging));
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
    if (activePointerId !== null && activePointerId !== (e.pointerId ?? 0)) return;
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
