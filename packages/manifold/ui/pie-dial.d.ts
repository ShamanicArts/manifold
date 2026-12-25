/**
 * Compact frameless circular modulation-amount dial primitive for `@shamanicarts/manifold/ui`.
 * @module
 */

import type { ContextMenuSpec } from './context-menu.js';

/** Metadata passed to `PieDialSpec.onChange`. */
export interface PieDialChangeMeta {
  readonly dragging?: boolean;
  readonly clientX?: number;
  readonly clientY?: number;
  readonly wheel?: boolean;
  readonly reset?: boolean;
  readonly force?: boolean;
}

/** Specification accepted by `mountPieDial`. */
export interface PieDialSpec {
  readonly size?: number;
  readonly min?: number;
  readonly max?: number;
  readonly value?: number;
  readonly defaultValue?: number;
  readonly bipolar?: boolean;
  readonly bypassed?: boolean;
  readonly stereo?: boolean;
  readonly colour?: string | null;
  readonly color?: string | null;
  readonly auxColour?: string | null;
  readonly auxColor?: string | null;
  readonly selected?: boolean;
  readonly focusable?: boolean;
  readonly ariaLabel?: string;
  readonly contextMenu?:
    | ContextMenuSpec
    | ((event: MouseEvent, element: HTMLElement) => ContextMenuSpec | null | undefined | false)
    | null;
  readonly onChange?: (value: number, meta: PieDialChangeMeta) => void;
  readonly onDragStart?: (value: number, event: PointerEvent) => void;
  readonly onDragEnd?: (value: number, info: { readonly moved: boolean }) => void;
  readonly onRemove?: () => void;
  readonly onToggleBypass?: () => void;
  readonly onHoverStart?: () => void;
  readonly onHoverEnd?: () => void;
  readonly onMount?: (handle: PieDialHandle) => void;
}

/** Live handle returned by `mountPieDial`. */
export interface PieDialHandle {
  readonly element: HTMLElement;
  paint(): void;
  getValue(): number;
  setValue(next: number, emit?: boolean, meta?: PieDialChangeMeta): void;
  setBipolar(next: boolean): void;
  setBypassed(next: boolean): void;
  setStereo(next: boolean): void;
  setColour(next: string | null | undefined): void;
  setColor(next: string | null | undefined): void;
  setAuxColour(next: string | null | undefined): void;
  setAuxColor(next: string | null | undefined): void;
  setSelected(next: boolean): void;
  setDropHighlight(next: boolean): void;
  destroy(): void;
}

/** Mount a compact frameless circular modulation-amount pie dial into `element`. */
export function mountPieDial(element: HTMLElement, spec?: PieDialSpec): PieDialHandle;
