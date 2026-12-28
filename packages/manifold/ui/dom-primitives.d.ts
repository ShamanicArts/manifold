/**
 * Shared pure-DOM + inline-SVG primitives for standard Manifold UI controls.
 * @module
 */

export declare const SVG_NS: 'http://www.w3.org/2000/svg';

export function svgEl(
  tag: string,
  attrs?: Record<string, string | number | null | undefined> | null,
  doc?: Document | null,
): Element;

export function svgArcPathRad(
  cx: number,
  cy: number,
  r: number,
  startRad: number,
  endRad: number,
): string;

export function svgWedgePathRad(
  cx: number,
  cy: number,
  r: number,
  startRad: number,
  endRad: number,
): string;

export function resolveCssAccent(
  colour?: string | null,
  paletteKey?: string | null,
  fallback?: string,
): string;

export function applyControlPalette(
  element: HTMLElement | null | undefined,
  opts?: {
    readonly palette?: string | null;
    readonly colour?: string | null;
    readonly color?: string | null;
  },
): void;

export function findClosestPaletteAttr(element: HTMLElement | null | undefined): string | null;

export function ensureDomControlStyles(doc?: Document | null): void;

export interface DomListboxOption {
  readonly label: string;
  readonly value: unknown;
  readonly disabled?: boolean;
}

export interface DomListboxHandle {
  isOpen(): boolean;
  open(): void;
  close(): void;
  moveHover(delta: number): void;
  commitHovered(): void;
  refresh(): void;
  destroy(): void;
}

export function createDomListbox(opts: {
  readonly doc?: Document | null;
  readonly host?: HTMLElement | null;
  readonly anchor: HTMLElement;
  readonly listboxId: string;
  readonly ariaLabel: string;
  readonly maxVisibleRows?: number;
  readonly itemHeight?: number;
  readonly getOptions: () => readonly DomListboxOption[];
  readonly getSelected: () => number;
  readonly onSelect: (index: number) => void;
  readonly onClose?: () => void;
}): DomListboxHandle;
