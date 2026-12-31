// @ts-self-types="./wheel-control.d.ts"
// Shared, zero-dependency mouse-wheel & precision trackpad controller plus
// smart unit text parsing for all Manifold UI controls.
//
// Solves four long-standing audio-plugin UI paper cuts uniformly:
// 1. Ctrl/Cmd + wheel fine adjustment with `{ passive: false }` so Chromium /
//    WebView never zooms the plug-in window while adjusting a control.
// 2. Unified fine modifiers across linear & logarithmic controls
//    (Ctrl/Cmd/Shift = 10x finer, Alt = 50x ultra-fine).
// 3. Proportional trackpad micro-delta handling & discrete detent accumulation
//    (1 mouse wheel notch = 1 option; trackpad swipes never fire 40 ticks).
// 4. Debounced DAW automation / undo gesture bracketing (180 ms idle tail)
//    with guaranteed flush on destroy(), plus optional `wheel: 'focus' | 'off'`
//    to avoid hijacking scroll inside tall scrollable containers.

export const WHEEL_GESTURE_IDLE_MS = 180;
export const WHEEL_NOTCH_PX = 100;
export const WHEEL_DISCRETE_DETENT_PX = 40;

/**
 * Resolve precision multiplier for wheel / keyboard fine adjustments.
 * - Alt: 0.02 (50x ultra-fine)
 * - Ctrl / Meta / Shift: 0.1 (10x fine)
 * - Default: 1
 */
export function wheelPrecisionScale(event = {}) {
  if (event.altKey) return 0.02;
  if (event.ctrlKey || event.metaKey || event.shiftKey) return 0.1;
  return 1;
}

/**
 * Normalize WheelEvent deltaY into CSS-pixel equivalents across
 * DOM_DELTA_PIXEL (0), DOM_DELTA_LINE (1), and DOM_DELTA_PAGE (2).
 */
export function normalizeWheelPixels(event) {
  const raw = Number(event?.deltaY ?? 0);
  if (!Number.isFinite(raw) || raw === 0) return 0;
  const mode = Number(event?.deltaMode ?? 0);
  if (mode === 1) return raw * (WHEEL_NOTCH_PX / 3);
  if (mode === 2) return raw * 240;
  return raw;
}

/**
 * Attach a shared wheel controller to any interactive control element.
 * Returns a dispose() function that removes the listener and flushes any open
 * debounced gesture cleanly.
 */
export function createWheelController(
  element,
  {
    mode = 'always',
    discrete = false,
    idleMs = WHEEL_GESTURE_IDLE_MS,
    detentPx = WHEEL_DISCRETE_DETENT_PX,
    isDisabled = () => false,
    onStep,
    onGestureStart,
    onGestureEnd,
  } = {},
) {
  if (!element || typeof element.addEventListener !== 'function' || mode === 'off') {
    return () => {};
  }

  let accumPx = 0;
  let gestureOpen = false;
  let idleTimer = null;

  const flushGestureEnd = () => {
    if (idleTimer !== null) {
      clearTimeout(idleTimer);
      idleTimer = null;
    }
    accumPx = 0;
    if (gestureOpen) {
      gestureOpen = false;
      onGestureEnd?.();
    }
  };

  const onWheel = (event) => {
    if (isDisabled()) return;
    if (mode === 'focus') {
      const doc = element.ownerDocument ?? globalThis.document;
      const active = doc?.activeElement;
      if (active !== element && !element.contains?.(active)) return;
    }

    const px = normalizeWheelPixels(event);
    if (px === 0) return;

    // Must be registered with { passive: false } so Ctrl/Cmd+wheel never zooms
    // the browser or DAW WebView while nudging a control.
    event.preventDefault?.();

    let steps = 0;
    if (discrete) {
      // Single clicky wheel notch (>= detentPx) always advances exactly 1 item;
      // sub-detent precision trackpad deltas accumulate smoothly.
      if (Math.abs(px) >= detentPx) {
        accumPx = 0;
        steps = px < 0 ? 1 : -1;
      } else {
        if (accumPx !== 0 && Math.sign(accumPx) !== Math.sign(px)) {
          accumPx = 0;
        }
        accumPx += px;
        if (Math.abs(accumPx) < detentPx) {
          if (idleTimer !== null) clearTimeout(idleTimer);
          idleTimer = setTimeout(flushGestureEnd, idleMs);
          return;
        }
        const whole = Math.trunc(accumPx / detentPx);
        accumPx -= whole * detentPx;
        steps = -Math.sign(whole);
      }
    } else {
      steps = Math.max(-2, Math.min(2, -px / WHEEL_NOTCH_PX));
    }

    if (steps === 0) return;

    if (!gestureOpen) {
      gestureOpen = true;
      onGestureStart?.();
    }
    if (idleTimer !== null) clearTimeout(idleTimer);
    idleTimer = setTimeout(flushGestureEnd, idleMs);

    onStep?.(steps, wheelPrecisionScale(event), event);
  };

  element.addEventListener('wheel', onWheel, { passive: false });

  return () => {
    flushGestureEnd();
    element.removeEventListener('wheel', onWheel, { passive: false });
  };
}

/**
 * Parse human audio shorthand into a physical control value:
 *   "2.4k" / "2.4 kHz" -> 2400 (for Hz controls)
 *   "250m" / "250 ms"  -> 0.25 (for s controls)
 *   "0.5 s"            -> 500  (for ms controls)
 *   "-6 dB" / "-3dBTP" -> -6 / -3
 *   "50%"              -> 0.5 (when max <= 1.01) or 50
 * Returns null if the input cannot be parsed as a finite number.
 */
export function parseSmartUnitValue(raw, { unit = '', min = -Infinity, max = Infinity } = {}) {
  const trimmed = String(raw ?? '').trim();
  if (!trimmed) return null;

  // Support European decimal comma (e.g. "1,5k") when no dot is present and
  // the comma is not a 3-digit thousands separator (e.g. "1,200").
  const normalized =
    trimmed.includes(',') && !trimmed.includes('.') && !/,\d{3}(?!\d)/.test(trimmed)
      ? trimmed.replace(',', '.')
      : trimmed.replace(/,/g, '');

  const match = /^([+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?)\s*([a-z%]+)?$/i.exec(normalized);
  if (!match) return null;

  let value = Number.parseFloat(match[1]);
  if (!Number.isFinite(value)) return null;

  const suffix = (match[2] ?? '').toLowerCase();
  const normUnit = String(unit ?? '')
    .trim()
    .toLowerCase();

  if (suffix === 'khz' || (suffix === 'k' && (normUnit === 'hz' || normUnit === ''))) {
    value *= 1000;
  } else if (suffix === 'ms' && normUnit === 's') {
    value /= 1000;
  } else if (suffix === 'm' && normUnit === 's') {
    value /= 1000;
  } else if (suffix === 's' && normUnit === 'ms') {
    value *= 1000;
  } else if (
    suffix === '%' &&
    (normUnit === '%' || normUnit === '') &&
    Number.isFinite(max) &&
    max <= 1.01 &&
    min >= 0
  ) {
    value /= 100;
  } else if (
    suffix &&
    !['hz', 'db', 'dbtp', 'ms', 's', '%', 'st', 'ct', 'bpm', 'x'].includes(suffix)
  ) {
    return null;
  }

  if (!Number.isFinite(value)) return null;
  if (Number.isFinite(min) && value < min) value = min;
  if (Number.isFinite(max) && value > max) value = max;
  return value;
}
