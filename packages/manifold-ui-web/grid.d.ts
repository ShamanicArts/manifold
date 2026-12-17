export type GridPackingMode = 'push' | 'strict';

export interface GridTileRect {
  readonly id: string;
  readonly col: number;
  readonly row: number;
  readonly colSpan: number;
  readonly rowSpan: number;
}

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

export function resolvePushLayout<T extends GridTileRect>(
  items: readonly T[],
  anchorId: string | null,
  cols: number,
): T[];
export function canPlaceStrict(
  items: readonly GridTileRect[],
  candidate: GridTileRect,
  cols: number,
): boolean;
export function mountGridSurface(element: HTMLElement, spec?: GridSurfaceSpec): GridSurfaceHandle;
