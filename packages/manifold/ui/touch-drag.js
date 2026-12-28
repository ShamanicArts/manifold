// @ts-self-types="./touch-drag.d.ts"
// Shared continuous-touch & pointer drag utilities for Manifold UI widgets and
// custom canvases (filter curves, Dictator faders, XY pads, dials, piano rolls).
// Prevents mobile scroll-hijack (`pointercancel`) and multi-finger teleportation.

/** Mark an interactive surface so mobile browsers hand continuous finger gestures
 *  directly to Pointer Events instead of hijacking them for scroll/zoom/callout. */
export function enableTouchSurface(element) {
  if (!element || !element.style) return;
  element.style.touchAction = 'none';
  element.style.userSelect = 'none';
  element.style.webkitUserSelect = 'none';
  element.style.webkitTouchCallout = 'none';
  element.style.webkitTapHighlightColor = 'transparent';
}

/** Bind a continuous single-pointer drag gesture that works identically across
 *  mouse, stylus, and touch screens (Android Chrome, iOS Safari, desktop).
 *  Returns a dispose() cleanup function. */
export function bindContinuousDrag(element, { onStart, onMove, onEnd, onCancel, button = 0 } = {}) {
  enableTouchSurface(element);
  let activePointerId = null;

  const onPointerDown = (e) => {
    if (e.isPrimary === false) return;
    if (e.pointerType === 'mouse' && e.button !== button) return;
    if (activePointerId !== null) return;
    if (onStart && onStart(e) === false) return;
    // `preventDefault()` stops browsers from transferring focus away from an
    // unrelated previously-clicked button/trigger/input; blur stale focus so
    // subsequent QWERTY instrument playing or Space/Enter won't re-fire it.
    const doc = element.ownerDocument ?? globalThis.document;
    const active = doc?.activeElement;
    if (active && active !== doc.body && active !== element && !element.contains?.(active)) {
      active.blur?.();
    }
    e.preventDefault();
    activePointerId = e.pointerId;
    try {
      element.setPointerCapture?.(e.pointerId);
    } catch {}
  };

  const onPointerMove = (e) => {
    if (activePointerId === null || e.pointerId !== activePointerId) return;
    e.preventDefault();
    onMove?.(e);
  };

  const finish = (e, cancelled) => {
    if (activePointerId === null || e.pointerId !== activePointerId) return;
    activePointerId = null;
    try {
      if (element.hasPointerCapture?.(e.pointerId)) {
        element.releasePointerCapture(e.pointerId);
      }
    } catch {}
    if (cancelled) {
      (onCancel ?? onEnd)?.(e);
    } else {
      onEnd?.(e);
    }
  };

  const onPointerUp = (e) => finish(e, false);
  const onPointerCancel = (e) => finish(e, true);
  const onLostCapture = (e) => finish(e, false);

  element.addEventListener('pointerdown', onPointerDown);
  element.addEventListener('pointermove', onPointerMove);
  element.addEventListener('pointerup', onPointerUp);
  element.addEventListener('pointercancel', onPointerCancel);
  element.addEventListener('lostpointercapture', onLostCapture);

  return () => {
    activePointerId = null;
    element.removeEventListener('pointerdown', onPointerDown);
    element.removeEventListener('pointermove', onPointerMove);
    element.removeEventListener('pointerup', onPointerUp);
    element.removeEventListener('pointercancel', onPointerCancel);
    element.removeEventListener('lostpointercapture', onLostCapture);
  };
}
