/**
 * Accessibility helpers, ARIA live-region announcements, focus management, and screen-reader formatting.
 * @module
 */

/**
 * Return whether `win` currently prefers reduced motion
 * (`prefers-reduced-motion: reduce`). Safe in Node/SSR environments.
 */
export declare function prefersReducedMotion(win?: Window | null): boolean;

/**
 * Subscribe to `prefers-reduced-motion: reduce` changes on `win`.
 * Returns an idempotent unsubscribe function.
 */
export declare function onReducedMotionChange(
  listener: (reducedMotion: boolean) => void,
  win?: Window | null,
): () => void;

/** Live control handle for Announcer. */
export interface AnnouncerHandle {
  announce(message: string, options?: { priority?: 'polite' | 'assertive' }): void;
  clear(): void;
  destroy(): void;
}

/** Create a new Announcer instance. */
export declare function createAnnouncer(root?: Element | null): AnnouncerHandle;
/** Read Shared Announcer from Manifold. */
export declare function getSharedAnnouncer(element?: Element | null): AnnouncerHandle;
/** Attach bind dialog focus behavior to an interactive Manifold surface. */
export declare function bindDialogFocus(
  panel: HTMLElement,
  trigger?: HTMLElement | null,
  options?: { onClose?: () => void; label?: string },
): () => void;

/** Input modality controlling whether focus outlines are shown. */
export type FocusModality = 'keyboard' | 'pointer';

/**
 * Install an idempotent document-level pointer/keyboard modality tracker
 * (`data-mf-focus-modality="pointer|keyboard"` on `document.documentElement`).
 */
export declare function installFocusModalityTracker(doc?: Document | null): () => void;

/** Return the active focus modality for `doc` (`'keyboard'` or `'pointer'`). */
export declare function getFocusModality(doc?: Document | null): FocusModality;

/**
 * Focus an interactive element from a pointer handler without showing a
 * keyboard focus ring (`focusVisible: false` + `data-mf-focus-modality="pointer"`).
 */
export declare function focusWithoutRing(element?: HTMLElement | null): void;

/**
 * Release focus from a pointer-activated instrument button/control so later
 * `Space`/`Enter` or QWERTY playing never re-triggers it, while keeping
 * keyboard-activated focus (`detail === 0`) intact.
 */
export declare function blurAfterPointerActivation(
  element?: HTMLElement | null,
  event?: { detail?: number; pointerType?: string } | null,
): void;

/**
 * Blur any unrelated focused control when a pointer handler calls
 * `preventDefault()` on an interactive instrument surface.
 */
export declare function blurUnrelatedActiveElement(element?: HTMLElement | null): void;
