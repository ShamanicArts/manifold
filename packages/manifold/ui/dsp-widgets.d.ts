/**
 * Interactive DSP editing canvases: ADSR envelopes, parametric EQ, LFOs, waveforms, curves, pad grids, and step grids.
 * @module
 */

/** Contract specification for Adsr. */
export interface AdsrSpec {
  readonly title?: string;
  readonly attack?: number;
  readonly decay?: number;
  readonly sustain?: number;
  readonly release?: number;
  readonly palette?: string;
  readonly colour?: string;
  readonly height?: number;
  readonly onChange?: (values: {
    attack: number;
    decay: number;
    sustain: number;
    release: number;
  }) => void;
}

/** Live control handle for Adsr. */
export interface AdsrHandle {
  readonly element: HTMLElement;
  paint(): void;
  getValues(): { attack: number; decay: number; sustain: number; release: number };
  setValues(
    next: Partial<{ attack: number; decay: number; sustain: number; release: number }>,
  ): void;
  onChange(
    cb: (values: { attack: number; decay: number; sustain: number; release: number }) => void,
  ): void;
  destroy(): void;
}

/** Mount a Manifold Adsr widget into a DOM container. */
export function mountAdsr(element: HTMLElement, spec?: AdsrSpec): AdsrHandle;

/** Type definition for Manifold UI eq band. */
export interface EqBand {
  readonly type?: 'peak' | 'lowshelf' | 'highshelf' | 'lowpass' | 'highpass';
  readonly freq: number;
  readonly gain: number;
  readonly q?: number;
  readonly enabled?: boolean;
  readonly palette?: string;
}

/** Contract specification for Eq. */
export interface EqSpec {
  readonly title?: string;
  readonly bands?: readonly EqBand[];
  readonly height?: number;
  readonly onChange?: (index: number, band: EqBand, allBands: EqBand[]) => void;
}

/** Live control handle for Eq. */
export interface EqHandle {
  readonly element: HTMLElement;
  paint(): void;
  getBands(): EqBand[];
  setBand(index: number, patch: Partial<EqBand>): void;
  onChange(cb: (index: number, band: EqBand, allBands: EqBand[]) => void): void;
  destroy(): void;
}

/** Mount a Manifold Eq widget into a DOM container. */
export function mountEq(element: HTMLElement, spec?: EqSpec): EqHandle;

/** Contract specification for Lfo. */
export interface LfoSpec {
  readonly title?: string;
  readonly shape?: number | string;
  readonly rate?: number;
  readonly depth?: number;
  readonly phase?: number;
  readonly palette?: string;
  readonly height?: number;
}

/** Live control handle for Lfo. */
export interface LfoHandle {
  readonly element: HTMLElement;
  paint(): void;
  setState(
    next: Partial<{ shape: number | string; rate: number; depth: number; phase: number }>,
  ): void;
  destroy(): void;
}

/** Mount a Manifold Lfo widget into a DOM container. */
export function mountLfo(element: HTMLElement, spec?: LfoSpec): LfoHandle;

/** Contract specification for Waveform. */
export interface WaveformSpec {
  readonly title?: string;
  readonly samples?: ArrayLike<number>;
  readonly playhead?: number;
  readonly palette?: string;
  readonly height?: number;
  readonly onSeek?: (playhead: number) => void;
}

/** Live control handle for Waveform. */
export interface WaveformHandle {
  readonly element: HTMLElement;
  paint(): void;
  setSamples(samples: ArrayLike<number>): void;
  setPlayhead(playhead: number): void;
  onSeek(cb: (playhead: number) => void): void;
  destroy(): void;
}

/** Mount a Manifold Waveform widget into a DOM container. */
export function mountWaveform(element: HTMLElement, spec?: WaveformSpec): WaveformHandle;

/** Contract specification for Curve. */
export interface CurveSpec {
  readonly title?: string;
  readonly drive?: number;
  readonly symmetry?: number;
  readonly palette?: string;
  readonly height?: number;
  readonly sampler?: (x: number, drive: number, symmetry: number) => number;
  readonly onChange?: (state: { drive: number; symmetry: number }) => void;
}

/** Live control handle for Curve. */
export interface CurveHandle {
  readonly element: HTMLElement;
  paint(): void;
  setDrive(drive: number): void;
  setSampler(fn: (x: number, drive: number, symmetry: number) => number): void;
  onChange(cb: (state: { drive: number; symmetry: number }) => void): void;
  destroy(): void;
}

/** Mount a Manifold Curve widget into a DOM container. */
export function mountCurve(element: HTMLElement, spec?: CurveSpec): CurveHandle;

/** State snapshot representing Pad Cell. */
export interface PadCellState {
  readonly palette?: string;
  readonly colour?: string;
  readonly active?: boolean;
  readonly label?: string;
}

/** Contract specification for Pad Grid. */
export interface PadGridSpec {
  readonly rows?: number;
  readonly cols?: number;
  readonly gap?: number;
  readonly label?: string;
  readonly topRow?: readonly PadCellState[];
  readonly sideCol?: readonly PadCellState[];
  readonly initialPads?: Readonly<Record<string, PadCellState>>;
  readonly onPadDown?: (row: number, col: number, index: number) => void;
  readonly onPadUp?: (row: number, col: number, index: number) => void;
}

/** Live control handle for Pad Grid. */
export interface PadGridHandle {
  readonly element: HTMLElement;
  paint(): void;
  setPad(row: number, col: number, state: PadCellState | null): void;
  onPadDown(cb: (row: number, col: number, index: number) => void): void;
  onPadUp(cb: (row: number, col: number, index: number) => void): void;
  destroy(): void;
}

/** Mount a Manifold Pad Grid widget into a DOM container. */
export function mountPadGrid(element: HTMLElement, spec?: PadGridSpec): PadGridHandle;

/** Contract specification for Step Grid. */
export interface StepGridSpec {
  readonly rows?: readonly string[];
  readonly rowPalettes?: readonly string[];
  readonly steps?: number;
  readonly initial?: readonly (readonly boolean[])[];
  readonly playhead?: number;
  readonly height?: number;
  readonly label?: string;
  readonly onChange?: (row: number, step: number, active: boolean) => void;
}

/** Live control handle for Step Grid. */
export interface StepGridHandle {
  readonly element: HTMLElement;
  paint(): void;
  getGrid(): boolean[][];
  setStep(row: number, step: number, active: boolean): void;
  setPlayhead(step: number): void;
  clear(): void;
  onChange(cb: (row: number, step: number, active: boolean) => void): void;
  destroy(): void;
}

/** Mount a Manifold Step Grid widget into a DOM container. */
export function mountStepGrid(element: HTMLElement, spec?: StepGridSpec): StepGridHandle;
