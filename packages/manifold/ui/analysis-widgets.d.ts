/**
 * Interactive DSP analysis widgets (filter response curves, transfer plots, and dynamic response views).
 * @module
 */

/** Type definition for Manifold UI spectrum mode. */
export type SpectrumMode = 'fft' | 'waterfall' | 'split';

/** Visual hierarchy role for analyzer overlays. */
export type SpectrumRole = 'primary' | 'reference';

/** Horizontal tick label candidate for collision-aware decimation. */
export interface AxisTickCandidate {
  readonly x: number;
  readonly label: string;
  readonly width: number;
  readonly priority?: number;
  readonly align?: 'center' | 'left' | 'right';
}

/** Optional bounds for collision-aware tick filtering. */
export interface AxisTickBounds {
  readonly minX?: number;
  readonly maxX?: number;
}

/** Priority-aware horizontal collision decimation guaranteeing at least `minGapPx` clearance. */
export function selectNonCollidingTicks<T extends AxisTickCandidate>(
  ticks: readonly T[],
  minGapPx?: number,
  bounds?: AxisTickBounds | null,
): T[];

/** Peak callout display configuration for `mountSpectrum`. */
export interface SpectrumPeakLabelsOptions {
  readonly max?: number;
  readonly minDb?: number;
}

/** Contract specification for Spectrum. */
export interface SpectrumSpec {
  readonly title?: string;
  readonly bins?: number;
  readonly minDb?: number;
  readonly maxDb?: number;
  readonly sampleRate?: number;
  readonly palette?: string;
  readonly colour?: string;
  readonly color?: string;
  readonly role?: SpectrumRole;
  readonly peakLabels?: boolean | SpectrumPeakLabelsOptions;
  readonly tiltDbPerOct?: number | null;
  readonly tiltPivotHz?: number;
  readonly tiltAnchorDb?: number;
  readonly peakDecay?: number;
  readonly smoothing?: number;
  readonly mode?: SpectrumMode;
  readonly empty?: boolean;
  readonly height?: number;
}

/** Live control handle for Spectrum. */
export interface SpectrumHandle {
  readonly element: HTMLElement;
  paint(): void;
  pushBins(
    bins: ArrayLike<number>,
    options?: { linear?: boolean; logSpaced?: boolean; sampleRate?: number },
  ): void;
  getMode(): SpectrumMode;
  setMode(mode: SpectrumMode): void;
  setRole(role: SpectrumRole): void;
  setPeakLabels(enabled: boolean | SpectrumPeakLabelsOptions): void;
  setTiltDbPerOct(dbPerOct: number | null): void;
  resetPeaks(): void;
  destroy(): void;
}

/** Mount a Manifold Spectrum widget into a DOM container. */
export function mountSpectrum(element: HTMLElement, spec?: SpectrumSpec): SpectrumHandle;

/** Contract specification for Vectorscope. */
export interface VectorscopeSpec {
  readonly title?: string;
  readonly points?: number;
  readonly correlation?: number;
  readonly widthPct?: number;
  readonly palette?: string;
  readonly empty?: boolean;
  readonly height?: number;
}

/** Live control handle for Vectorscope. */
export interface VectorscopeHandle {
  readonly element: HTMLElement;
  paint(): void;
  pushStereo(left: ArrayLike<number>, right: ArrayLike<number>): void;
  getCorrelation(): number;
  getWidthPct(): number;
  destroy(): void;
}

/** Mount a Manifold Vectorscope widget into a DOM container. */
export function mountVectorscope(element: HTMLElement, spec?: VectorscopeSpec): VectorscopeHandle;

/** Contract specification for Dynamics History. */
export interface DynamicsHistorySpec {
  readonly title?: string;
  readonly history?: number;
  readonly minDb?: number;
  readonly maxDb?: number;
  readonly thresholdDb?: number;
  readonly lufsM?: number;
  readonly lufsS?: number;
  readonly truePeakDb?: number;
  readonly maxGrDb?: number;
  readonly empty?: boolean;
  readonly height?: number;
}

/** Type definition for Manifold UI dynamics frame. */
export interface DynamicsFrame {
  readonly inputDb?: number;
  readonly outputDb?: number;
  readonly grDb?: number;
  readonly lufsM?: number;
  readonly lufsS?: number;
  readonly truePeakDb?: number;
}

/** Live control handle for Dynamics History. */
export interface DynamicsHistoryHandle {
  readonly element: HTMLElement;
  paint(): void;
  pushFrame(frame: DynamicsFrame): void;
  setThreshold(db: number): void;
  resetPeaks(): void;
  destroy(): void;
}

/** Mount a Manifold Dynamics History widget into a DOM container. */
export function mountDynamicsHistory(
  element: HTMLElement,
  spec?: DynamicsHistorySpec,
): DynamicsHistoryHandle;
