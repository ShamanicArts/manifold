/**
 * Mixing console widgets including studio faders and 3D Ambisonics spatial panners.
 * @module
 */

import type { ContextMenuSpec } from './context-menu.js';
import type { WheelMode } from './wheel-control.js';
import type {
  ModulationColourOption,
  ModulationInput,
  StereoModulationInput,
} from './modulation-visuals.js';

export type { ModulationColourOption, ModulationInput, StereoModulationInput };

/** Contract specification for Fader. */
export interface FaderSpec {
  readonly label?: string;
  readonly value?: number;
  readonly min?: number;
  readonly max?: number;
  readonly minDb?: number;
  readonly maxDb?: number;
  readonly scale?: 'linear' | 'log' | 'db';
  readonly wheel?: WheelMode;
  readonly step?: number;
  readonly format?: (value: number) => string;
  readonly variant?: 'console' | 'default' | 'rail';
  readonly orientation?: 'vertical';
  readonly showValue?: boolean;
  readonly disabled?: boolean;
  readonly levelL?: number;
  readonly levelR?: number;
  readonly showMeter?: boolean;
  readonly palette?: string;
  readonly colour?: string;
  readonly color?: string;
  readonly height?: number;
  readonly modDepth?: ModulationInput;
  readonly modColour?: string;
  readonly modColor?: string;
  readonly modRange?: readonly [number, number] | null;
  readonly modRangeColour?: string;
  readonly modRangeColor?: string;
  readonly onChange?: (db: number) => void;
  readonly onGestureStart?: (value: number) => void;
  readonly onGestureEnd?: (value: number) => void;
  readonly contextMenu?:
    | ContextMenuSpec
    | ((event: MouseEvent, handle: FaderHandle) => ContextMenuSpec | null | undefined | false);
  readonly onContextMenu?: (
    event: MouseEvent,
    handle: FaderHandle,
  ) => ContextMenuSpec | null | undefined | void;
}

/** Live control handle for Fader. */
export interface FaderHandle {
  readonly element: HTMLElement;
  paint(): void;
  getValue(): number;
  setValue(db: number, emit?: boolean): void;
  setLabel(next: string): void;
  setDisabled(next: boolean): void;
  setLevel(left: number, right?: number): void;
  setModulation(depth: ModulationInput, colour?: string | null): void;
  setModulationRange(
    minNorm: number | null | undefined,
    maxNorm?: number | null,
    colour?: ModulationColourOption,
  ): void;
  onChange(cb: (db: number) => void): void;
  destroy(): void;
}

/** Manifold UI helper function `dbToFaderNorm` (db to fader norm). */
export function dbToFaderNorm(db: number, minDb?: number, maxDb?: number): number;
/** Manifold UI helper function `faderNormToDb` (fader norm to db). */
export function faderNormToDb(norm: number, minDb?: number, maxDb?: number): number;
/** Mount a Manifold Fader widget into a DOM container. */
export function mountFader(element: HTMLElement, spec?: FaderSpec): FaderHandle;

/** Type definition for Manifold UI spatial source. */
export interface SpatialSource {
  readonly id?: string;
  readonly label?: string;
  readonly x: number;
  readonly y: number;
  readonly spread?: number;
  readonly palette?: string;
}

/** Contract specification for Spatial Panner. */
export interface SpatialPannerSpec {
  readonly roomName?: string;
  readonly roomSize?: number;
  readonly damping?: number;
  readonly sources?: readonly SpatialSource[];
  readonly height?: number;
  readonly onChange?: (index: number, source: SpatialSource, allSources: SpatialSource[]) => void;
}

/** Live control handle for Spatial Panner. */
export interface SpatialPannerHandle {
  readonly element: HTMLElement;
  paint(): void;
  getSources(): SpatialSource[];
  setSource(index: number, patch: Partial<SpatialSource>): void;
  setRoom(patch: { name?: string; size?: number; damping?: number }): void;
  onChange(cb: (index: number, source: SpatialSource, allSources: SpatialSource[]) => void): void;
  destroy(): void;
}

/** Mount a Manifold Spatial Panner widget into a DOM container. */
export function mountSpatialPanner(
  element: HTMLElement,
  spec?: SpatialPannerSpec,
): SpatialPannerHandle;
