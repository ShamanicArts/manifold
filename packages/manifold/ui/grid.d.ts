/**
 * Responsive multi-column modular grid surface layout manager.
 * @module
 */

/** Type definition for Manifold UI grid packing mode. */
export type GridPackingMode = 'push' | 'strict';

/** Type definition for Manifold UI grid tile rect. */
export interface GridTileRect {
  readonly id: string;
  readonly col: number;
  readonly row: number;
  readonly colSpan: number;
  readonly rowSpan: number;
}

/** Contract specification for Grid Tile. */
export interface GridTileSpec {
  id: string;
  title?: string;
  subtitle?: string;
  palette?: string;
  col?: number;
  row?: number;
  colSpan?: number;
  rowSpan?: number;
  minColSpan?: number;
  minRowSpan?: number;
  render?: (body: HTMLElement, tile: GridTileRect) => void | (() => void) | { destroy(): void };
  headerActions?: (container: HTMLElement) => void;
}

/** Contract specification for Grid Surface. */
export interface GridSurfaceSpec {
  cols?: number;
  rowHeight?: number;
  gap?: number;
  packing?: GridPackingMode;
  editable?: boolean;
  items?: readonly GridTileSpec[];
  onLayoutChange?: (layout: GridTileRect[]) => void;
  onMount?: (handle: GridSurfaceHandle) => void;
}

/** Live control handle for Grid Surface. */
export interface GridSurfaceHandle {
  getLayout(): GridTileRect[];
  setLayout(rects: readonly Partial<GridTileRect>[]): void;
  setPacking(mode: GridPackingMode): void;
  getPacking(): GridPackingMode;
  getBody(id: string): HTMLElement | null;
  addItem(item: GridTileSpec): void;
  removeItem(id: string): void;
  destroy(): void;
}

/** Resolve Push Layout for a Manifold graph or package. */
export function resolvePushLayout<T extends GridTileRect>(
  items: readonly T[],
  anchorId: string | null,
  cols: number,
): T[];
/** Manifold UI helper function `canPlaceStrict` (can place strict). */
export function canPlaceStrict(
  items: readonly GridTileRect[],
  candidate: GridTileRect,
  cols: number,
): boolean;
/** Mount a Manifold Grid Surface widget into a DOM container. */
export function mountGridSurface(element: HTMLElement, spec?: GridSurfaceSpec): GridSurfaceHandle;
