/**
 * Dedicated Looper UI pack widgets (`@shamanicarts/manifold/ui/looper`).
 *
 * Circular looper playhead donuts (`mountDonut` / `mountLoopDonut`) and audio
 * buffer / loop capture waveforms (`mountWaveform`) live here — separate from
 * core parameter controls (`@shamanicarts/manifold/ui/widgets`).
 */

/** Transport/capture state rendered by a looper ring widget. */
export type LooperRingState = 'idle' | 'armed' | 'recording' | 'overdubbing' | 'playing';

/**
 * Contract specification for Donut — strictly a circular looper playhead & waveform ring.
 * Never use `mountDonut` as a rotary knob or encoder; use `mountKnob(..., { mode: 'encoder' })` instead.
 */
export interface DonutSpec {
  readonly label?: string;
  readonly playhead?: number;
  readonly peaks?: readonly number[];
  readonly state?: LooperRingState;
  readonly valueText?: string;
  readonly format?: (playhead: number) => string;
  readonly palette?: string;
  readonly ringColour?: string;
  readonly colour?: string;
  readonly onSeek?: (playhead: number) => void;
}

/** Live control handle for Donut. */
export interface DonutHandle {
  readonly element: HTMLElement;
  paint(): void;
  getPlayhead(): number;
  setPlayhead(next: number, nextText?: string): void;
  getState(): LooperRingState;
  setState(next: LooperRingState): void;
  setPeaks(next: readonly number[]): void;
  onSeek(cb: (playhead: number) => void): void;
  destroy(): void;
}

/**
 * Mount a circular looper playhead Donut widget into a DOM container.
 * Strictly for looper/transport rings — never a rotary knob or encoder.
 */
export function mountDonut(element: HTMLElement, spec?: DonutSpec): DonutHandle;

/** Explicit alias for `mountDonut`. */
export const mountLoopDonut: typeof mountDonut;

/** Contract specification for Loop Buffer / Audio Capture Waveform. */
export interface WaveformSpec {
  readonly title?: string;
  readonly samples?: ArrayLike<number>;
  readonly playhead?: number;
  readonly palette?: string;
  readonly height?: number;
  readonly onSeek?: (playhead: number) => void;
}

/** Live control handle for Loop Buffer / Audio Capture Waveform. */
export interface WaveformHandle {
  readonly element: HTMLElement;
  paint(): void;
  setSamples(samples: ArrayLike<number>): void;
  setPlayhead(playhead: number): void;
  onSeek(cb: (playhead: number) => void): void;
  destroy(): void;
}

/** Mount a loop-capture / audio-buffer Waveform display with playhead scrub. */
export function mountWaveform(element: HTMLElement, spec?: WaveformSpec): WaveformHandle;
