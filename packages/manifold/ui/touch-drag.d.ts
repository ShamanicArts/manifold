/**
 * Continuous mobile touch and pointer drag surface helpers for audio controls.
 * @module
 */

/** Type definition for Manifold UI continuous drag handlers. */
export interface ContinuousDragHandlers {
  /** Called on primary pointerdown. Return `false` to ignore the gesture without capturing. */
  onStart?: (event: PointerEvent) => boolean | void;
  /** Called continuously while the active pointer moves. */
  onMove?: (event: PointerEvent) => void;
  /** Called when the active pointer is released cleanly. */
  onEnd?: (event: PointerEvent) => void;
  /** Called if the gesture is cancelled (defaults to `onEnd`). */
  onCancel?: (event: PointerEvent) => void;
  /** Mouse button to accept (default `0`, primary button). Ignored for touch/pen. */
  button?: number;
}

/** Configure `touch-action: none` and disable text selection/callout on an interactive control or canvas. */
export function enableTouchSurface(element: HTMLElement | SVGElement | null | undefined): void;

/** Bind a touch- & mouse-safe continuous single-pointer drag lifecycle with pointer capture and cleanup. */
export function bindContinuousDrag(
  element: HTMLElement | SVGElement,
  handlers: ContinuousDragHandlers,
): () => void;
