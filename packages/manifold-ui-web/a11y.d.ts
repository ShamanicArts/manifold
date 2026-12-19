export interface AnnouncerHandle {
  announce(message: string, options?: { priority?: 'polite' | 'assertive' }): void;
  clear(): void;
  destroy(): void;
}

export declare function createAnnouncer(root?: Element | null): AnnouncerHandle;
export declare function getSharedAnnouncer(element?: Element | null): AnnouncerHandle;
export declare function bindDialogFocus(
  panel: HTMLElement,
  trigger?: HTMLElement | null,
  options?: { onClose?: () => void; label?: string },
): () => void;
