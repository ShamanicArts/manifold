/**
 * Anchored overlay, floating control dock, full-page overlay, and two-column category picker
 * primitives for `@shamanicarts/manifold/ui`.
 * @module
 */

/** Supported placements for `openPopover`. */
export type PopoverPlacement =
  | 'bottom'
  | 'top'
  | 'left'
  | 'right'
  | 'bottom-start'
  | 'bottom-end'
  | 'top-start'
  | 'top-end';

/** Viewport point anchor accepted by `openPopover`. */
export interface PopoverPointAnchor {
  readonly x: number;
  readonly y: number;
  readonly width?: number;
  readonly height?: number;
}

/** Dismiss behaviour configuration for `openPopover`. */
export interface PopoverDismissOptions {
  readonly escape?: boolean;
  readonly outside?: boolean;
}

/** Live handle returned by `openPopover`. */
export interface PopoverHandle {
  readonly element: HTMLElement | null;
  readonly body: HTMLElement | null;
  readonly arrow: HTMLElement | null;
  reposition(): void;
  close(): void;
  isOpen(): boolean;
  getPlacement(): PopoverPlacement;
}

/** Content accepted by overlay and panel primitives (never rendered via unsafe `innerHTML`). */
export type OverlayContent<THandle> =
  | Node
  | string
  | ((container: HTMLElement, handle: THandle) => void);

/** Options accepted by `openPopover`. */
export interface PopoverOptions {
  readonly portalRoot?: HTMLElement | null;
  readonly placement?: PopoverPlacement;
  readonly arrow?: boolean;
  readonly offset?: number;
  readonly margin?: number;
  readonly dismiss?: PopoverDismissOptions | false;
  readonly restoreFocus?: boolean;
  readonly autoFocus?: boolean;
  readonly role?: string;
  readonly ariaLabel?: string;
  readonly className?: string;
  readonly zIndex?: number;
  readonly ignoreOutsideEl?: Element | null;
  readonly onClose?: () => void;
}

/** Open a viewport-clamped, auto-flipping anchored popover. */
export function openPopover(
  anchorElOrPoint: Element | PopoverPointAnchor | null | undefined,
  content: OverlayContent<PopoverHandle>,
  options?: PopoverOptions,
): PopoverHandle;

/** Anchor positions for `mountFloatingPanel`. */
export type FloatingPanelAnchor =
  | 'bottom-center'
  | 'top-center'
  | 'bottom-left'
  | 'bottom-right'
  | 'top-right'
  | 'top-left';

/** Silhouette shapes for `mountFloatingPanel`. */
export type FloatingPanelShape = 'tabbed-curve' | 'pill' | 'dock';

/** Surface materials for `mountFloatingPanel`. */
export type FloatingPanelMaterial = 'glass' | 'bevel' | 'flat';

/** Tab entry for `mountFloatingPanel`. */
export interface FloatingPanelTab {
  readonly id: string;
  readonly label: string;
  readonly content?: OverlayContent<FloatingPanelHandle>;
  readonly onSelect?: (handle: FloatingPanelHandle) => void;
}

/** Options accepted by `mountFloatingPanel`. */
export interface FloatingPanelOptions {
  readonly anchor?: FloatingPanelAnchor;
  readonly shape?: FloatingPanelShape;
  readonly material?: FloatingPanelMaterial;
  readonly title?: string;
  readonly ariaLabel?: string;
  readonly className?: string;
  readonly tabs?: readonly FloatingPanelTab[];
  readonly activeTab?: string;
  readonly onTabChange?: (id: string, tab: FloatingPanelTab) => void;
  readonly content?: OverlayContent<FloatingPanelHandle>;
  readonly collapsible?: boolean;
  readonly collapsed?: boolean;
  readonly onCollapse?: (collapsed: boolean) => void;
  readonly visible?: boolean;
}

/** Live handle returned by `mountFloatingPanel`. */
export interface FloatingPanelHandle {
  readonly element: HTMLElement | null;
  readonly body: HTMLElement | null;
  setVisible(visible: boolean): void;
  setCollapsed(collapsed: boolean, emit?: boolean): void;
  setTab(id: string, emit?: boolean): void;
  getVisible(): boolean;
  getCollapsed(): boolean;
  getTab(): string | null;
  destroy(): void;
}

/** Mount a hovering glass/bevel/flat control dock over a surface or graph. */
export function mountFloatingPanel(
  el: HTMLElement,
  options?: FloatingPanelOptions,
): FloatingPanelHandle;

/** Dismiss behaviour configuration for `openPageOverlay`. */
export interface PageOverlayDismissOptions {
  readonly escape?: boolean;
  readonly backdrop?: boolean;
}

/** Options accepted by `openPageOverlay`. */
export interface PageOverlayOptions {
  readonly keep?: Element | string | readonly (Element | string)[];
  readonly backdrop?: boolean | string;
  readonly dismiss?: PageOverlayDismissOptions | false;
  readonly inertBackground?: boolean;
  /**
   * Scope of background `inert` isolation when `inertBackground` is true.
   * Defaults to `'root'` when `rootEl` is a sub-container (keeping outer headers,
   * keyboards, and `trigger` clickable) and `'document'` when `rootEl` is `document.body`.
   */
  readonly inertScope?: 'root' | 'document';
  readonly zIndex?: number;
  readonly label?: string;
  readonly ariaLabel?: string;
  readonly className?: string;
  readonly trigger?: HTMLElement | null;
  readonly onClose?: () => void;
}

/** Live handle returned by `openPageOverlay`. */
export interface PageOverlayHandle {
  readonly element: HTMLElement | null;
  readonly surface: HTMLElement | null;
  readonly backdrop: HTMLElement | null;
  readonly keptElements: readonly Element[];
  close(): void;
  destroy(): void;
  isOpen(): boolean;
}

/** Open a full-page overlay inside `rootEl` with optional pinned elevated elements. */
export function openPageOverlay(
  rootEl: HTMLElement,
  content: OverlayContent<PageOverlayHandle>,
  options?: PageOverlayOptions,
): PageOverlayHandle;

/** Item inside a `CategoryPickerGroup`. */
export interface CategoryPickerItem {
  readonly id?: string;
  readonly value?: string;
  readonly label: string;
  readonly subtitle?: string;
  readonly disabled?: boolean;
  readonly meta?: unknown;
}

/** Category group inside `mountCategoryPicker`. */
export interface CategoryPickerGroup {
  readonly id: string;
  readonly label: string;
  readonly palette?: string;
  readonly items: readonly CategoryPickerItem[];
}

/** Options accepted by `mountCategoryPicker`. */
export interface CategoryPickerOptions {
  readonly groups: readonly CategoryPickerGroup[];
  readonly selected?: string | null;
  readonly placeholder?: string;
  readonly emptyText?: string;
  readonly searchable?: boolean;
  readonly placement?: PopoverPlacement;
  readonly offset?: number;
  readonly portalRoot?: HTMLElement | null;
  readonly className?: string;
  readonly ariaLabel?: string;
  readonly onSelect: (value: string, item: CategoryPickerItem, group: CategoryPickerGroup) => void;
  readonly onClose?: () => void;
}

/** Live handle returned by `mountCategoryPicker`. */
export interface CategoryPickerHandle {
  open(): PopoverHandle | null;
  close(): void;
  isOpen(): boolean;
  setGroups(groups: readonly CategoryPickerGroup[]): void;
  setSelected(value: string | null): void;
  getSelected(): string | null;
  destroy(): void;
}

/** Mount a two-column categorized destination picker built on `openPopover`. */
export function mountCategoryPicker(
  anchor: Element | PopoverPointAnchor,
  options: CategoryPickerOptions,
): CategoryPickerHandle;
