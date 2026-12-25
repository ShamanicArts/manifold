/**
 * Layout grammar primitives (`mountSpineSection`, `mountTabRail`, `mountScrollRegion`)
 * for `@shamanicarts/manifold/ui`.
 * @module
 */

/** Palette specifier accepted by layout primitives (semantic token name, alias, CSS color, or pair). */
export type LayoutPalette =
  | 'blue'
  | 'cyan'
  | 'violet'
  | 'pink'
  | 'amber'
  | 'green'
  | 'red'
  | (string & {})
  | { readonly colour?: string; readonly color?: string; readonly bg?: string };

/** Content slot accepted by layout containers (never rendered via unsafe `innerHTML`). */
export type LayoutSlotContent<THandle> =
  | Node
  | string
  | ((container: HTMLElement, handle: THandle) => void);

/** Options accepted by `mountSpineSection`. */
export interface SpineSectionOptions {
  readonly label: string;
  readonly palette?: LayoutPalette;
  readonly enabled?: boolean;
  readonly collapsed?: boolean;
  readonly className?: string;
  readonly onToggle?: (enabled: boolean) => void;
  readonly onCollapse?: (collapsed: boolean) => void;
  readonly content?: LayoutSlotContent<SpineSectionHandle>;
}

/** Live handle returned by `mountSpineSection`. */
export interface SpineSectionHandle {
  readonly element: HTMLElement | null;
  readonly body: HTMLElement | null;
  setEnabled(enabled: boolean, emit?: boolean): void;
  setCollapsed(collapsed: boolean, emit?: boolean): void;
  setLabel(label: string): void;
  setPalette(palette: LayoutPalette | null | undefined): void;
  getEnabled(): boolean;
  getCollapsed(): boolean;
  destroy(): void;
}

/** Mount a collapsible vertical-spine section with power toggle and collapse-to-titlebar. */
export function mountSpineSection(
  el: HTMLElement,
  options: SpineSectionOptions,
): SpineSectionHandle;

/** Geometry passed to `TabRailItem.renderIndicator`. */
export interface TabRailIndicatorRect {
  readonly width: number;
  readonly height: number;
  readonly dpr: number;
  readonly active: boolean;
  readonly id: string;
}

/** Item entry for `mountTabRail`. */
export interface TabRailItem {
  readonly id: string;
  readonly label: string;
  readonly palette?: LayoutPalette;
  readonly badge?: string | number;
  readonly disabled?: boolean;
  readonly renderIndicator?: (
    canvas: HTMLCanvasElement,
    ctx: CanvasRenderingContext2D | null,
    rect: TabRailIndicatorRect,
  ) => void;
}

/** Options accepted by `mountTabRail`. */
export interface TabRailOptions {
  readonly orientation?: 'vertical' | 'horizontal';
  readonly items: readonly TabRailItem[];
  readonly activeId?: string;
  readonly indicatorWidth?: number;
  readonly indicatorHeight?: number;
  readonly ariaLabel?: string;
  readonly className?: string;
  readonly onChange?: (id: string, item: TabRailItem) => void;
}

/** Live handle returned by `mountTabRail`. */
export interface TabRailHandle {
  readonly element: HTMLElement | null;
  repaintIndicators(): void;
  setActive(id: string, emit?: boolean): void;
  getActive(): string | null;
  getCanvas(id: string): HTMLCanvasElement | null;
  setItems(items: readonly TabRailItem[]): void;
  destroy(): void;
}

/** Mount a horizontal or vertical ARIA tab rail with optional mini-canvas activity indicators. */
export function mountTabRail(el: HTMLElement, options: TabRailOptions): TabRailHandle;

/** Scroll snap behaviour for `mountScrollRegion`. */
export type ScrollRegionSnap = 'none' | 'card';

/** Scroll affordance indicator mode for `mountScrollRegion`. */
export type ScrollRegionIndicator = 'none' | 'bar' | 'chip';

/** Edge fade mask presentation mode for `mountScrollRegion`. */
export type ScrollRegionFadeMode = 'overlay' | 'gutter' | 'none';

/** Options accepted by `mountScrollRegion`. */
export interface ScrollRegionOptions {
  readonly axis?: 'y' | 'x' | 'both';
  readonly fadeSize?: number;
  readonly snap?: ScrollRegionSnap;
  readonly snapSelector?: string;
  readonly indicator?: ScrollRegionIndicator;
  readonly fade?: ScrollRegionFadeMode;
  readonly ariaLabel?: string;
  readonly className?: string;
  readonly content?: LayoutSlotContent<ScrollRegionHandle>;
}

/** Edge fade visibility snapshot returned by `ScrollRegionHandle.updateFades()`. */
export interface ScrollRegionFadeState {
  readonly fadeStart: boolean;
  readonly fadeEnd: boolean;
  readonly canScrollStart: boolean;
  readonly canScrollEnd: boolean;
  readonly clippedCount: number;
  readonly xStart: boolean;
  readonly xEnd: boolean;
  readonly yStart: boolean;
  readonly yEnd: boolean;
}

/** Live handle returned by `mountScrollRegion`. */
export interface ScrollRegionHandle {
  readonly element: HTMLElement | null;
  readonly viewport: HTMLElement | null;
  readonly chip: HTMLButtonElement | null;
  updateFades(): ScrollRegionFadeState | void;
  refresh(): ScrollRegionFadeState | void;
  scrollTo(optionsOrX: ScrollToOptions | number, y?: number): void;
  destroy(): void;
}

/** Mount a scroll container with scroll- and resize-driven edge fade masks. */
export function mountScrollRegion(
  el: HTMLElement,
  options?: ScrollRegionOptions,
): ScrollRegionHandle;
