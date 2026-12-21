/**
 * Accessibility helpers, ARIA live-region announcements, focus management, and screen-reader formatting.
 * @module
 */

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
