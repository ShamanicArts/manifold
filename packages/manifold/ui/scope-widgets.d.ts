/**
 * Real-time audio metering and scope widgets: oscilloscope, FFT spectrum, vectorscope, loudness meter, and dynamics history.
 * @module
 */

/** Contract specification for Oscilloscope. */
export interface OscilloscopeSpec {
  title?: string;
  width?: number;
  height?: number;
  samples?: Float32Array | readonly number[];
  compareSamples?: Float32Array | readonly number[] | null;
  triggerLevel?: number;
  zoom?: number;
  frozen?: boolean;
  sampleRate?: number;
  palette?: string;
  comparePalette?: string;
}

/** Live control handle for Oscilloscope. */
export interface OscilloscopeHandle {
  pushSamples(
    samples?: Float32Array | readonly number[],
    compare?: Float32Array | readonly number[] | null,
  ): void;
  setTrigger(level: number): void;
  setZoom(zoom: number): void;
  setFrozen(frozen: boolean): void;
  paint(): void;
  destroy(): void;
}

/** Contract specification for Loudness Meter. */
export interface LoudnessMeterSpec {
  title?: string;
  width?: number;
  height?: number;
  targetLufs?: number;
  momentary?: number;
  shortTerm?: number;
  integrated?: number;
  truePeak?: number;
  lra?: number;
}

/** Live control handle for Loudness Meter. */
export interface LoudnessMeterHandle {
  pushMetrics(metrics: {
    momentary?: number;
    shortTerm?: number;
    integrated?: number;
    truePeak?: number;
    lra?: number;
  }): void;
  setTarget(lufs: number): void;
  paint(): void;
  destroy(): void;
}

/** Contract specification for Transfer Plot. */
export interface TransferPlotSpec {
  title?: string;
  width?: number;
  height?: number;
  mode?: 'bode' | 'rt60';
  cutoffHz?: number;
  resonance?: number;
  rt60Low?: number;
  rt60Mid?: number;
  rt60High?: number;
  palette?: string;
}

/** Live control handle for Transfer Plot. */
export interface TransferPlotHandle {
  setMode(mode: 'bode' | 'rt60'): void;
  setBode(params: { cutoffHz?: number; resonance?: number }): void;
  setRt60(params: { low?: number; mid?: number; high?: number }): void;
  paint(): void;
  destroy(): void;
}

/** Mount a Manifold Oscilloscope widget into a DOM container. */
export function mountOscilloscope(
  element: HTMLElement,
  spec?: OscilloscopeSpec,
): OscilloscopeHandle;
/** Mount a Manifold Loudness Meter widget into a DOM container. */
export function mountLoudnessMeter(
  element: HTMLElement,
  spec?: LoudnessMeterSpec,
): LoudnessMeterHandle;
/** Mount a Manifold Transfer Plot widget into a DOM container. */
export function mountTransferPlot(
  element: HTMLElement,
  spec?: TransferPlotSpec,
): TransferPlotHandle;
