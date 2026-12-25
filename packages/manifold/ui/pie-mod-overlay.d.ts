/**
 * Opt-in circular pie modulation presenter for `@shamanicarts/manifold/ui`.
 * @module
 */

import type { ContextMenuHandle } from './context-menu.js';
import type {
  ModulationRouteDescriptor,
  ModulationSession,
  ModulationSessionAdapter,
  ModulationSessionOptions,
} from './mod-session.js';
import type { ModulationColourOption, ModulationInput } from './modulation-visuals.js';

/** Minimal control handle contract satisfied by `mountKnob`, `mountCompactSlider`, and `mountFader`. */
export interface ModulatableControlHandle {
  setModulationRange?(
    minNorm: number | null,
    maxNorm?: number | null,
    colour?: ModulationColourOption,
  ): void;
  setModulation?(input: ModulationInput, colour?: string | null): void;
}

/** Positioning mode or pixel offsets for `.mf-mod-presence-dots` on target controls. */
export type PieModDotOffset = { readonly top?: number; readonly right?: number } | 'ring-hug';

/** Options accepted by `attachPieModOverlay`. */
export interface PieModOverlayOptions extends ModulationSessionOptions {
  readonly session?: ModulationSession;
  readonly adapter?: ModulationSessionAdapter;
  readonly pieSize?: number;
  readonly miniPieSize?: number;
  readonly maxInlinePies?: number;
  readonly maxEmbeddedPies?: number;
  readonly dotOffset?: PieModDotOffset;
  readonly mountTarget?: HTMLElement | null;
  readonly document?: Document;
}

/** Coordinates for programmatically opening a target or route context menu. */
export interface OverlayMenuCoords {
  readonly x?: number;
  readonly y?: number;
}

/** Live presenter handle returned by `attachPieModOverlay`. */
export interface PieModOverlayHandle {
  readonly session: ModulationSession;
  registerTarget(
    targetId: string,
    cellEl: HTMLElement,
    controlHandle?: ModulatableControlHandle | null,
    meta?: Record<string, unknown>,
  ): () => void;
  registerTargetVisual(
    targetId: string,
    cellEl: HTMLElement,
    controlHandle?: ModulatableControlHandle | null,
    meta?: Record<string, unknown>,
  ): () => void;
  registerEmbeddedStrip(sourceId: string, containerEl: HTMLElement): () => void;
  setSourceLevels(levelMap: ReadonlyMap<string, number> | Readonly<Record<string, number>>): void;
  setTargetModulation(targetId: string, input: ModulationInput, colour?: string | null): void;
  openTargetContextMenu(targetId: string, coords?: OverlayMenuCoords): ContextMenuHandle;
  openRouteContextMenu(
    route: ModulationRouteDescriptor,
    coords?: OverlayMenuCoords,
  ): ContextMenuHandle;
  refresh(): void;
  destroy(): void;
}

/** Attach the stock circular pie modulation presenter to an existing `ModulationSession`. */
export function attachPieModOverlay(
  session: ModulationSession,
  opts?: Omit<PieModOverlayOptions, 'session' | 'adapter'>,
): PieModOverlayHandle;
/** Attach the stock circular pie modulation presenter with an options object (`{ session }` or `{ adapter }`). */
export function attachPieModOverlay(options: PieModOverlayOptions): PieModOverlayHandle;
