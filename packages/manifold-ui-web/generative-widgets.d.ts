export interface HarmonicEditorSpec {
  title?: string;
  width?: number;
  height?: number;
  count?: number;
  partials?: Float32Array | readonly number[];
  palette?: string;
  onChange?: (partials: Float32Array) => void;
}

export interface HarmonicEditorHandle {
  setPartials(partials: Float32Array | readonly number[]): void;
  getPartials(): Float32Array;
  applyPreset(kind: 'saw' | 'odd' | 'even' | 'organ' | 'soft'): void;
  paint(): void;
  destroy(): void;
}

export interface EuclideanRingSpec {
  id?: string;
  label?: string;
  steps?: number;
  pulses?: number;
  rotation?: number;
  palette?: string;
}

export interface EuclideanSpec {
  width?: number;
  height?: number;
  rings?: readonly EuclideanRingSpec[];
  playhead?: number;
  onChange?: (rings: Array<EuclideanRingSpec & { pattern: boolean[] }>) => void;
}

export interface EuclideanHandle {
  setRings(rings: readonly EuclideanRingSpec[]): void;
  getRings(): Array<EuclideanRingSpec & { pattern: boolean[] }>;
  setPlayhead(phase: number): void;
  paint(): void;
  destroy(): void;
}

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

export interface HarmonicGridHandle {
  setScale(root?: number, scale?: 'minor' | 'major' | 'dorian' | 'pentatonic'): void;
  paint(): void;
  destroy(): void;
}

export interface ChainModuleSpec {
  id?: string;
  name?: string;
  kind?: string;
  palette?: string;
  bypassed?: boolean;
  mix?: number;
  level?: number;
}

export interface ChainRackSpec {
  width?: number;
  height?: number;
  modules?: readonly ChainModuleSpec[];
  inspectedTap?: number;
  onReorder?: (modules: ChainModuleSpec[]) => void;
  onToggleBypass?: (event: { id: string; bypassed: boolean }) => void;
  onInspectTap?: (event: { index: number; afterModule: string }) => void;
}

export interface ChainRackHandle {
  setModules(modules: readonly ChainModuleSpec[]): void;
  getModules(): ChainModuleSpec[];
  setLevels(levels: Record<string, number>): void;
  setInspectedTap(index: number): void;
  paint(): void;
  destroy(): void;
}

export function computeEuclidean(steps: number, pulses: number, rotation?: number): boolean[];
export function mountHarmonicEditor(
  element: HTMLElement,
  spec?: HarmonicEditorSpec,
): HarmonicEditorHandle;
export function mountEuclidean(element: HTMLElement, spec?: EuclideanSpec): EuclideanHandle;
export function mountHarmonicGrid(
  element: HTMLElement,
  spec?: HarmonicGridSpec,
): HarmonicGridHandle;
export function mountChainRack(element: HTMLElement, spec?: ChainRackSpec): ChainRackHandle;
