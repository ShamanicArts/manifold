/**
 * Theme-token-driven right-click context menu primitive for `@shamanicarts/manifold/ui`.
 * @module
 */

/** Live handle returned by `openContextMenu`. */
export interface ContextMenuHandle {
  readonly element: HTMLElement | null;
  /** Re-render the menu in place with updated items or title without tearing down listeners. */
  update(nextSpec: Partial<ContextMenuSpec>): void;
  /** Close and clean up the menu. */
  close(): void;
  /** Whether the menu is currently open. */
  isOpen(): boolean;
}

/** Section header item inside a context menu. */
export interface ContextMenuSectionItem {
  readonly kind: 'section';
  readonly label: string;
}

/** Horizontal divider item inside a context menu. */
export interface ContextMenuSeparatorItem {
  readonly kind: 'separator';
}

/** Clickable command item inside a context menu. */
export interface ContextMenuActionItem {
  readonly kind?: 'action';
  readonly label: string;
  readonly shortcut?: string;
  readonly danger?: boolean;
  readonly active?: boolean;
  readonly disabled?: boolean;
  readonly keepOpen?: boolean;
  readonly onSelect?: (handle: ContextMenuHandle, event: MouseEvent) => void;
}

/** Checkable boolean toggle row inside a context menu. */
export interface ContextMenuToggleItem {
  readonly kind: 'toggle';
  readonly label: string;
  readonly checked: boolean;
  readonly onLabel?: string;
  readonly offLabel?: string;
  readonly disabled?: boolean;
  readonly keepOpen?: boolean;
  readonly onChange?: (checked: boolean, handle: ContextMenuHandle, event: MouseEvent) => void;
}

/** Individual chip inside a `ContextMenuChipsItem`. */
export interface ContextMenuChip {
  readonly label: string;
  readonly value?: string | number;
  readonly active?: boolean;
  readonly colour?: string;
  readonly color?: string;
  readonly disabled?: boolean;
  readonly title?: string;
  readonly onClick?: (chip: ContextMenuChip, handle: ContextMenuHandle, event: MouseEvent) => void;
}

/** Wrap grid of compact selectable chips (e.g. modulation source assignment). */
export interface ContextMenuChipsItem {
  readonly kind: 'chips';
  readonly label?: string;
  readonly chips: readonly (ContextMenuChip | null | undefined | false)[];
  readonly keepOpen?: boolean;
}

/** Inline mini-action button attached to a `ContextMenuSliderItem` header (e.g. invert, bypass, remove). */
export interface ContextMenuInlineAction {
  readonly label: string;
  readonly title?: string;
  readonly active?: boolean;
  readonly danger?: boolean;
  readonly disabled?: boolean;
  readonly onClick?: (handle: ContextMenuHandle, event: MouseEvent) => void;
}

/** Inline draggable unipolar or bipolar slider row inside a context menu. */
export interface ContextMenuSliderItem {
  readonly kind: 'slider';
  readonly label: string;
  readonly value: number;
  readonly min?: number;
  readonly max?: number;
  readonly step?: number;
  readonly defaultValue?: number;
  readonly bipolar?: boolean;
  readonly colour?: string;
  readonly color?: string;
  readonly disabled?: boolean;
  readonly format?: (value: number) => string;
  readonly actions?: readonly (ContextMenuInlineAction | null | undefined | false)[];
  readonly onChange?: (value: number, handle: ContextMenuHandle) => void;
  readonly onCommit?: (value: number, handle: ContextMenuHandle) => void;
}

/** Union of supported items inside `ContextMenuSpec.items`. */
export type ContextMenuItem =
  | '-'
  | ContextMenuSectionItem
  | ContextMenuSeparatorItem
  | ContextMenuActionItem
  | ContextMenuToggleItem
  | ContextMenuChipsItem
  | ContextMenuSliderItem
  | null
  | undefined
  | false;

/** Specification accepted by `openContextMenu`. */
export interface ContextMenuSpec {
  readonly x?: number;
  readonly y?: number;
  readonly anchor?: HTMLElement | null;
  readonly title?: string;
  readonly subtitle?: string;
  readonly minWidth?: number;
  readonly maxWidth?: number;
  readonly className?: string;
  readonly mountTarget?: HTMLElement | null;
  readonly preserveExisting?: boolean;
  readonly autoFocus?: boolean;
  readonly items: readonly ContextMenuItem[];
  readonly onClose?: () => void;
}

/** Options accepted by `attachContextMenu`. */
export interface AttachContextMenuOptions {
  readonly preventDefault?: 'when-open' | 'always';
}

/** Close any currently open Manifold context menu in the document. */
export function closeContextMenu(doc?: Document): void;

/** Open a themed floating context menu at `(x, y)` or anchored to an element. */
export function openContextMenu(spec: ContextMenuSpec): ContextMenuHandle;

/** Attach a capture-phase `contextmenu` trigger to an element; returns a `detach()` cleanup function. */
export function attachContextMenu(
  element: HTMLElement,
  buildSpec:
    | ContextMenuSpec
    | ((event: MouseEvent, element: HTMLElement) => ContextMenuSpec | null | undefined | false),
  options?: AttachContextMenuOptions,
): () => void;
