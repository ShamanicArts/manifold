// @ts-self-types="./a11y.d.ts"
// First-class Web accessibility helpers for @shamanicarts/manifold/ui:
// - `createAnnouncer`: polite/assertive ARIA live regions for preset/mode/transport/value updates
// - `getSharedAnnouncer`: lazy document/root-scoped announcer used by Manifold widgets
// - `bindDialogFocus`: Escape-to-close, Tab focus trap, and focus restoration for popups/drawers
// - `installFocusModalityTracker` / `getFocusModality` / `focusWithoutRing`: keyboard-only focus rings

const FOCUS_MODALITY_ATTR = 'data-mf-focus-modality';
const KEYBOARD_NAV_KEYS = new Set([
  'Tab',
  'ArrowUp',
  'ArrowDown',
  'ArrowLeft',
  'ArrowRight',
  'Home',
  'End',
  'PageUp',
  'PageDown',
  'Enter',
  ' ',
  'Escape',
]);
const trackedModalityDocs = new WeakMap();

/**
 * Return whether `win` currently prefers reduced motion. Safe in Node/SSR
 * environments where `window` or `matchMedia` is unavailable.
 */
export function prefersReducedMotion(win = globalThis.window) {
  try {
    return (
      typeof win?.matchMedia === 'function' &&
      Boolean(win.matchMedia('(prefers-reduced-motion: reduce)')?.matches)
    );
  } catch {
    return false;
  }
}

/**
 * Subscribe to `prefers-reduced-motion: reduce` media-query changes on `win`.
 * Returns an idempotent unsubscribe function. Supports both modern
 * `addEventListener('change', ...)` and legacy `addListener(...)` APIs.
 */
export function onReducedMotionChange(listener, win = globalThis.window) {
  if (typeof listener !== 'function') return () => {};
  let mql = null;
  try {
    if (typeof win?.matchMedia !== 'function') return () => {};
    mql = win.matchMedia('(prefers-reduced-motion: reduce)');
  } catch {
    return () => {};
  }
  if (!mql) return () => {};

  const handler = (event) => {
    listener(Boolean(event?.matches ?? mql.matches));
  };

  const useEventListener = typeof mql.addEventListener === 'function';
  if (useEventListener) {
    mql.addEventListener('change', handler);
  } else if (typeof mql.addListener === 'function') {
    mql.addListener(handler);
  } else {
    return () => {};
  }

  let active = true;
  return () => {
    if (!active) return;
    active = false;
    if (useEventListener) {
      mql.removeEventListener?.('change', handler);
    } else {
      mql.removeListener?.(handler);
    }
  };
}

/**
 * Install an idempotent capture-phase input modality tracker on `doc`.
 * Sets `data-mf-focus-modality="pointer"` on mouse/touch/pen input and
 * `data-mf-focus-modality="keyboard"` on keyboard navigation keys so focus
 * rings stay strictly keyboard-only and never flash on mouse drags.
 */
export function installFocusModalityTracker(doc = globalThis.document) {
  if (!doc || typeof doc.addEventListener !== 'function') return () => {};
  const existing = trackedModalityDocs.get(doc);
  if (existing) return existing;

  const setModality = (mode) => {
    const root = doc.documentElement ?? doc.body ?? null;
    root?.setAttribute?.(FOCUS_MODALITY_ATTR, mode);
  };

  // Start in pointer modality so focus outlines NEVER appear until actual keyboard navigation.
  const initialRoot = doc.documentElement ?? doc.body ?? null;
  if (initialRoot && !initialRoot.getAttribute?.(FOCUS_MODALITY_ATTR)) {
    setModality('pointer');
  }

  const onPointer = () => setModality('pointer');
  const onKeyDown = (event) => {
    if (!event || event.ctrlKey || event.metaKey || event.altKey) return;
    if (KEYBOARD_NAV_KEYS.has(event.key)) {
      setModality('keyboard');
    }
  };

  doc.addEventListener('pointerdown', onPointer, true);
  doc.addEventListener('mousedown', onPointer, true);
  doc.addEventListener('touchstart', onPointer, true);
  doc.addEventListener('keydown', onKeyDown, true);

  const cleanup = () => {
    doc.removeEventListener('pointerdown', onPointer, true);
    doc.removeEventListener('mousedown', onPointer, true);
    doc.removeEventListener('touchstart', onPointer, true);
    doc.removeEventListener('keydown', onKeyDown, true);
    trackedModalityDocs.delete(doc);
  };
  trackedModalityDocs.set(doc, cleanup);
  return cleanup;
}

/** Return the active focus modality (`'pointer'` or `'keyboard'`) for `doc`. */
export function getFocusModality(doc = globalThis.document) {
  const root = doc?.documentElement ?? doc?.body ?? null;
  const val = root?.getAttribute?.(FOCUS_MODALITY_ATTR);
  return val === 'keyboard' ? 'keyboard' : 'pointer';
}

/**
 * Programmatically focus `element` from a pointer handler without triggering
 * keyboard focus rings (`data-mf-focus-modality="pointer"` + `focusVisible: false`).
 */
export function focusWithoutRing(element) {
  if (!element || typeof element.focus !== 'function') return;
  const doc = element.ownerDocument ?? globalThis.document;
  if (doc) {
    installFocusModalityTracker(doc);
    const root = doc.documentElement ?? doc.body ?? null;
    root?.setAttribute?.(FOCUS_MODALITY_ATTR, 'pointer');
  }
  try {
    element.focus({ preventScroll: true, focusVisible: false });
  } catch {
    element.focus({ preventScroll: true });
  }
}

/**
 * Release focus from a pointer-activated instrument button/control so a later
 * `Space`/`Enter` or QWERTY note key does not accidentally re-fire it, while
 * preserving focus for keyboard activations (`detail === 0`).
 */
export function blurAfterPointerActivation(element, event) {
  if (!element || typeof element.blur !== 'function') return;
  if (event && event.detail === 0 && !event.pointerType) return;
  const doc = element.ownerDocument ?? globalThis.document;
  if (doc?.activeElement === element) {
    element.blur();
  }
}

/**
 * Blur any unrelated focused element before a pointer gesture calls
 * `preventDefault()` (which otherwise suppresses default browser focus blur).
 */
export function blurUnrelatedActiveElement(element) {
  const doc = element?.ownerDocument ?? globalThis.document;
  const active = doc?.activeElement;
  if (active && active !== doc.body && active !== element && !element?.contains?.(active)) {
    active.blur?.();
  }
}

const SR_ONLY_STYLE = {
  position: 'absolute',
  width: '1px',
  height: '1px',
  padding: '0',
  margin: '-1px',
  overflow: 'hidden',
  clip: 'rect(0, 0, 0, 0)',
  whiteSpace: 'nowrap',
  border: '0',
};

const FOCUSABLE_SELECTOR = [
  'a[href]',
  'button:not([disabled])',
  'input:not([disabled])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  '[tabindex]:not([tabindex="-1"])',
].join(',');

/**
 * Mount polite + assertive visually-hidden `aria-live` regions for screen-reader feedback.
 */
export function createAnnouncer(root = globalThis.document?.body) {
  const canAppend =
    root && (typeof root.appendChild === 'function' || typeof root.append === 'function');
  if (
    !canAppend ||
    typeof document === 'undefined' ||
    typeof document.createElement !== 'function'
  ) {
    return {
      announce() {},
      clear() {},
      destroy() {},
    };
  }
  const container = document.createElement('div');
  container.className = 'mf-sr-only mf-announcer';
  if (container.style) Object.assign(container.style, SR_ONLY_STYLE);

  const polite = document.createElement('div');
  polite.setAttribute('role', 'status');
  polite.setAttribute('aria-live', 'polite');
  polite.setAttribute('aria-atomic', 'true');

  const assertive = document.createElement('div');
  assertive.setAttribute('role', 'alert');
  assertive.setAttribute('aria-live', 'assertive');
  assertive.setAttribute('aria-atomic', 'true');

  container.append(polite, assertive);
  if (typeof root.appendChild === 'function') {
    root.appendChild(container);
  } else {
    root.append(container);
  }

  let tick = 0;
  let clearTimer = null;
  let rafId = null;

  function announce(message, { priority = 'polite' } = {}) {
    const text = String(message ?? '').trim();
    if (!text) return;
    const region = priority === 'assertive' ? assertive : polite;
    // Clear and re-set across a micro-delay so identical consecutive messages re-announce.
    region.textContent = '';
    const stamp = ++tick;
    if (clearTimer !== null) {
      clearTimeout(clearTimer);
      clearTimer = null;
    }
    if (rafId !== null && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    const apply = () => {
      rafId = null;
      clearTimer = null;
      if (stamp !== tick) return;
      region.textContent = text;
    };
    if (typeof requestAnimationFrame === 'function') {
      rafId = requestAnimationFrame(apply);
    } else {
      clearTimer = setTimeout(apply, 16);
    }
  }

  function clear() {
    tick += 1;
    if (clearTimer !== null) {
      clearTimeout(clearTimer);
      clearTimer = null;
    }
    if (rafId !== null && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
    polite.textContent = '';
    assertive.textContent = '';
  }

  function destroy() {
    clear();
    container.remove();
  }

  return { announce, clear, destroy };
}

const sharedAnnouncers = new WeakMap();

/**
 * Return a shared document/root-scoped announcer for Manifold widgets.
 */
export function getSharedAnnouncer(element) {
  const doc = element?.ownerDocument ?? globalThis.document;
  const host = doc?.body;
  if (!host) {
    return { announce() {}, clear() {}, destroy() {} };
  }
  let announcer = sharedAnnouncers.get(host);
  if (!announcer) {
    announcer = createAnnouncer(host);
    sharedAnnouncers.set(host, announcer);
  }
  return announcer;
}

/**
 * Bind modal/drawer accessibility semantics (`role="dialog"`, `aria-modal="true"`),
 * Escape-to-close, Tab/Shift+Tab focus trapping, and focus restoration to `trigger`.
 */
export function bindDialogFocus(panel, trigger = null, { onClose, label } = {}) {
  if (!panel) return () => {};
  const previousFocus =
    trigger ?? (typeof document !== 'undefined' ? document.activeElement : null);

  if (!panel.hasAttribute('role')) panel.setAttribute('role', 'dialog');
  panel.setAttribute('aria-modal', 'true');
  if (label && !panel.hasAttribute('aria-label')) {
    panel.setAttribute('aria-label', label);
  }

  const getFocusables = () =>
    Array.from(panel.querySelectorAll(FOCUSABLE_SELECTOR)).filter(
      (el) => !el.hidden && el.offsetParent !== null,
    );

  const onKeyDown = (event) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onClose?.();
      return;
    }
    if (event.key !== 'Tab') return;
    const items = getFocusables();
    if (!items.length) {
      event.preventDefault();
      return;
    }
    const first = items[0];
    const last = items[items.length - 1];
    const active = panel.ownerDocument?.activeElement;
    if (event.shiftKey && (active === first || !panel.contains(active))) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && (active === last || !panel.contains(active))) {
      event.preventDefault();
      first.focus();
    }
  };

  panel.addEventListener('keydown', onKeyDown);
  const initial = getFocusables()[0] ?? panel;
  if (initial && typeof initial.focus === 'function') {
    if (initial === panel && !panel.hasAttribute('tabindex')) panel.tabIndex = -1;
    initial.focus({ preventScroll: true });
  }

  return () => {
    panel.removeEventListener('keydown', onKeyDown);
    if (previousFocus && typeof previousFocus.focus === 'function') {
      previousFocus.focus({ preventScroll: true });
    }
  };
}
