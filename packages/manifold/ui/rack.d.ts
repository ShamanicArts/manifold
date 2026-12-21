/**
 * Interactive drag-and-reorder modular Rack UI renderer (`mountRack`).
 * @module
 */

import type { BindablePlayer, PlayerBindings } from './bind.js';
import type { GridPackingMode } from './grid.js';

/** Contract specification for Rack Host. */
export interface RackHostSpec {
  rack: {
    readonly id: string;
    readonly name?: string;
    readonly cols?: number;
    readonly modules: ReadonlyArray<{
      readonly key: string;
      readonly bypassed: boolean;
      readonly layout: { col: number; row: number; colSpan: number; rowSpan: number };
      readonly module: {
        readonly id: string;
        readonly name?: string;
        readonly kind?: string;
        readonly palette?: string;
        readonly face?: (
          element: HTMLElement,
          ui: PlayerBindings | null,
          entry: unknown,
        ) => void | (() => void) | { destroy(): void };
      };
    }>;
    readonly patches: readonly unknown[];
    move(key: string, toIndex: number): RackHostSpec['rack'];
    bypass(key: string, bypassed: boolean): RackHostSpec['rack'];
    setLayout(key: string, rect: Record<string, number>): RackHostSpec['rack'];
    toDevice(): unknown;
  };
  player?: BindablePlayer & { replaceDevice?(device: unknown): Promise<void> };
  bindings?: PlayerBindings;
  view?: 'strip' | 'grid';
  packing?: GridPackingMode;
  showPatchbay?: boolean;
  inspectedTap?: number;
  onRackChange?: (rack: RackHostSpec['rack']) => void;
  onSelectTap?: (info: { index: number; tapKey: string | null }) => void;
  onMount?: (handle: RackHostHandle) => void;
}

/** Live control handle for Rack Host. */
export interface RackHostHandle {
  setRack(rack: RackHostSpec['rack']): void;
  getRack(): RackHostSpec['rack'];
  setView(view: 'strip' | 'grid'): void;
  setPacking(packing: GridPackingMode): void;
  destroy(): void;
}

/** Mount a Manifold Rack widget into a DOM container. */
export function mountRack(element: HTMLElement, spec: RackHostSpec): RackHostHandle;
