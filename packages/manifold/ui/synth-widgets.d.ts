/**
 * Synthesizer studio widgets: modulation matrix, MSEG editor, wavetable viewer, and granular cloud viewer.
 * @module
 */

/** Type definition for Manifold UI mod route row. */
export interface ModRouteRow {
  readonly source: string;
  readonly target: string;
  readonly amount: number;
  readonly enabled?: boolean;
  readonly palette?: string;
}

/** Contract specification for Mod Matrix. */
export interface ModMatrixSpec {
  readonly sources?: readonly string[];
  readonly targets?: readonly string[];
  readonly rows?: readonly ModRouteRow[];
  readonly onChange?: (rows: ModRouteRow[]) => void;
}

/** Live control handle for Mod Matrix. */
export interface ModMatrixHandle {
  readonly element: HTMLElement;
  paint(): void;
  getRows(): ModRouteRow[];
  setRows(next: readonly ModRouteRow[]): void;
  onChange(cb: (rows: ModRouteRow[]) => void): void;
  destroy(): void;
}

/** Mount a Manifold Mod Matrix widget into a DOM container. */
export function mountModMatrix(element: HTMLElement, spec?: ModMatrixSpec): ModMatrixHandle;

/** Type definition for Manifold UI mseg point. */
export interface MsegPoint {
  readonly x: number;
  readonly y: number;
  readonly curve?: number;
}

/** Contract specification for Mseg. */
export interface MsegSpec {
  /** Optional separate container for numeric point and curve controls. */
  editor?: HTMLElement;
  readonly title?: string;
  readonly points?: readonly MsegPoint[];
  readonly grid?: number;
  readonly snap?: boolean;
  readonly loopStart?: number;
  readonly loopEnd?: number;
  readonly palette?: string;
  readonly height?: number;
  readonly onChange?: (points: MsegPoint[]) => void;
}

/** Live control handle for Mseg. */
export interface MsegHandle {
  readonly element: HTMLElement;
  paint(): void;
  getPoints(): MsegPoint[];
  /** Pack breakpoints directly for `player.uploadResource(key, mseg.toResourceData())` (`NODE_RESOURCE.MSEG_POINTS`). */
  toResourceData(): { slot: number; kind: number; meta: Float32Array; data: Float32Array };
  setPoints(next: readonly MsegPoint[]): void;
  setSnap(snap: boolean): void;
  setGrid(divs: number): void;
  setWaveform(samples: ArrayLike<number> | null): void;
  setPlayhead(phase01: number): void;
  flipHorizontal(): void;
  flipVertical(): void;
  onChange(cb: (points: MsegPoint[]) => void): void;
  destroy(): void;
}

/** Mount a Manifold Mseg widget into a DOM container. */
export function mountMseg(element: HTMLElement, spec?: MsegSpec): MsegHandle;

/** Contract specification for Wavetable View. */
export interface WavetableViewSpec {
  readonly title?: string;
  readonly frames?: readonly ArrayLike<number>[];
  readonly morph?: number;
  readonly palette?: string;
  readonly height?: number;
  readonly onChange?: (morph: number) => void;
}

/** Live control handle for Wavetable View. */
export interface WavetableViewHandle {
  readonly element: HTMLElement;
  paint(): void;
  getMorph(): number;
  setMorph(morph: number, emit?: boolean): void;
  setFrames(frames: readonly ArrayLike<number>[]): void;
  onChange(cb: (morph: number) => void): void;
  destroy(): void;
}

/** Mount a Manifold Wavetable View widget into a DOM container. */
export function mountWavetableView(
  element: HTMLElement,
  spec?: WavetableViewSpec,
): WavetableViewHandle;

/** Type definition for Manifold UI grain marker. */
export interface GrainMarker {
  readonly pos: number;
  readonly amp?: number;
  readonly pan?: number;
}

/** Contract specification for Granular View. */
export interface GranularViewSpec {
  readonly title?: string;
  readonly samples?: ArrayLike<number>;
  readonly position?: number;
  readonly spray?: number;
  readonly loopStart?: number;
  readonly loopEnd?: number;
  readonly slices?: readonly number[];
  readonly grains?: readonly GrainMarker[];
  readonly palette?: string;
  readonly height?: number;
  readonly onChange?: (state: {
    position: number;
    spray: number;
    loopStart: number;
    loopEnd: number;
  }) => void;
}

/** Live control handle for Granular View. */
export interface GranularViewHandle {
  readonly element: HTMLElement;
  paint(): void;
  getState(): { position: number; spray: number; loopStart: number; loopEnd: number };
  setState(
    patch: Partial<{ position: number; spray: number; loopStart: number; loopEnd: number }>,
  ): void;
  setGrains(grains: readonly GrainMarker[]): void;
  onChange(
    cb: (state: { position: number; spray: number; loopStart: number; loopEnd: number }) => void,
  ): void;
  destroy(): void;
}

/** Mount a Manifold Granular View widget into a DOM container. */
export function mountGranularView(
  element: HTMLElement,
  spec?: GranularViewSpec,
): GranularViewHandle;
