/**
 * Generative music UI widgets: harmonic editors, Euclidean rhythm rings, and harmonic grids.
 * @module
 */

/** Contract specification for Harmonic Editor. */
export interface HarmonicEditorSpec {
  title?: string;
  width?: number;
  height?: number;
  count?: number;
  partials?: Float32Array | readonly number[];
  palette?: string;
  onChange?: (partials: Float32Array) => void;
}

/** Live control handle for Harmonic Editor. */
export interface HarmonicEditorHandle {
  setPartials(partials: Float32Array | readonly number[]): void;
  getPartials(): Float32Array;
  applyPreset(kind: 'saw' | 'odd' | 'even' | 'organ' | 'soft'): void;
  paint(): void;
  destroy(): void;
}

/** Contract specification for Euclidean Ring. */
export interface EuclideanRingSpec {
  id?: string;
  label?: string;
  steps?: number;
  pulses?: number;
  rotation?: number;
  palette?: string;
}

/** Contract specification for Euclidean. */
export interface EuclideanSpec {
  width?: number;
  height?: number;
  rings?: readonly EuclideanRingSpec[];
  playhead?: number;
  onChange?: (rings: Array<EuclideanRingSpec & { pattern: boolean[] }>) => void;
}

/** Live control handle for Euclidean. */
export interface EuclideanHandle {
  setRings(rings: readonly EuclideanRingSpec[]): void;
  getRings(): Array<EuclideanRingSpec & { pattern: boolean[] }>;
  setPlayhead(phase: number): void;
  paint(): void;
  destroy(): void;
}

/** Contract specification for Harmonic Grid. */
export interface HarmonicGridSpec {
  width?: number;
  height?: number;
  cols?: number;
  rows?: number;
  root?: number;
  scale?: 'minor' | 'major' | 'dorian' | 'pentatonic';
  baseMidi?: number;
  onNoteOn?: (note: number, velocity: number) => void;
  onNoteOff?: (note: number) => void;
}

/** Live control handle for Harmonic Grid. */
export interface HarmonicGridHandle {
  setScale(root?: number, scale?: 'minor' | 'major' | 'dorian' | 'pentatonic'): void;
  paint(): void;
  destroy(): void;
}

/** Contract specification for Chain Module. */
export interface ChainModuleSpec {
  id?: string;
  name?: string;
  kind?: string;
  palette?: string;
  bypassed?: boolean;
  mix?: number;
  level?: number;
}

/** Contract specification for Chain Rack. */
export interface ChainRackSpec {
  width?: number;
  height?: number;
  modules?: readonly ChainModuleSpec[];
  inspectedTap?: number;
  onReorder?: (modules: ChainModuleSpec[]) => void;
  onToggleBypass?: (event: { id: string; bypassed: boolean }) => void;
  onInspectTap?: (event: { index: number; afterModule: string }) => void;
}

/** Live control handle for Chain Rack. */
export interface ChainRackHandle {
  setModules(modules: readonly ChainModuleSpec[]): void;
  getModules(): ChainModuleSpec[];
  setLevels(levels: Record<string, number>): void;
  setInspectedTap(index: number): void;
  paint(): void;
  destroy(): void;
}

/** Manifold UI helper function `computeEuclidean` (compute euclidean). */
export function computeEuclidean(steps: number, pulses: number, rotation?: number): boolean[];
/** Mount a Manifold Harmonic Editor widget into a DOM container. */
export function mountHarmonicEditor(
  element: HTMLElement,
  spec?: HarmonicEditorSpec,
): HarmonicEditorHandle;
/** Mount a Manifold Euclidean widget into a DOM container. */
export function mountEuclidean(element: HTMLElement, spec?: EuclideanSpec): EuclideanHandle;
/** Mount a Manifold Harmonic Grid widget into a DOM container. */
export function mountHarmonicGrid(
  element: HTMLElement,
  spec?: HarmonicGridSpec,
): HarmonicGridHandle;
/** Mount a Manifold Chain Rack widget into a DOM container. */
export function mountChainRack(element: HTMLElement, spec?: ChainRackSpec): ChainRackHandle;
