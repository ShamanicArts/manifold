export type SpectrumMode = 'fft' | 'waterfall' | 'split';

export interface SpectrumSpec {
  readonly title?: string;
  readonly bins?: number;
  readonly minDb?: number;
  readonly maxDb?: number;
  readonly sampleRate?: number;
  readonly palette?: string;
  readonly peakDecay?: number;
  readonly smoothing?: number;
  readonly mode?: SpectrumMode;
  readonly empty?: boolean;
  readonly height?: number;
}

export interface SpectrumHandle {
  readonly element: HTMLElement;
  paint(): void;
  pushBins(
    bins: ArrayLike<number>,
    options?: { linear?: boolean; logSpaced?: boolean; sampleRate?: number },
  ): void;
  getMode(): SpectrumMode;
  setMode(mode: SpectrumMode): void;
  resetPeaks(): void;
  destroy(): void;
}

export function mountSpectrum(element: HTMLElement, spec?: SpectrumSpec): SpectrumHandle;

export interface VectorscopeSpec {
  readonly title?: string;
  readonly points?: number;
  readonly correlation?: number;
  readonly widthPct?: number;
  readonly palette?: string;
  readonly empty?: boolean;
  readonly height?: number;
}

export interface VectorscopeHandle {
  readonly element: HTMLElement;
  paint(): void;
  pushStereo(left: ArrayLike<number>, right: ArrayLike<number>): void;
  getCorrelation(): number;
  getWidthPct(): number;
  destroy(): void;
}

export function mountVectorscope(element: HTMLElement, spec?: VectorscopeSpec): VectorscopeHandle;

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

export interface DynamicsFrame {
  readonly inputDb?: number;
  readonly outputDb?: number;
  readonly grDb?: number;
  readonly lufsM?: number;
  readonly lufsS?: number;
  readonly truePeakDb?: number;
}

export interface DynamicsHistoryHandle {
  readonly element: HTMLElement;
  paint(): void;
  pushFrame(frame: DynamicsFrame): void;
  setThreshold(db: number): void;
  resetPeaks(): void;
  destroy(): void;
}

export function mountDynamicsHistory(
  element: HTMLElement,
  spec?: DynamicsHistorySpec,
): DynamicsHistoryHandle;
