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

export function mountAdsr(element: HTMLElement, spec?: AdsrSpec): AdsrHandle;

export interface EqBand {
  readonly type?: 'peak' | 'lowshelf' | 'highshelf' | 'lowpass' | 'highpass';
  readonly freq: number;
  readonly gain: number;
  readonly q?: number;
  readonly enabled?: boolean;
  readonly palette?: string;
}

export interface EqSpec {
  readonly title?: string;
  readonly bands?: readonly EqBand[];
  readonly height?: number;
  readonly onChange?: (index: number, band: EqBand, allBands: EqBand[]) => void;
}

export interface EqHandle {
  readonly element: HTMLElement;
  paint(): void;
  getBands(): EqBand[];
  setBand(index: number, patch: Partial<EqBand>): void;
  onChange(cb: (index: number, band: EqBand, allBands: EqBand[]) => void): void;
  destroy(): void;
}

export function mountEq(element: HTMLElement, spec?: EqSpec): EqHandle;

export interface LfoSpec {
  readonly title?: string;
  readonly shape?: number | string;
  readonly rate?: number;
  readonly depth?: number;
  readonly phase?: number;
  readonly palette?: string;
  readonly height?: number;
}

export interface LfoHandle {
  readonly element: HTMLElement;
  paint(): void;
  setState(
    next: Partial<{ shape: number | string; rate: number; depth: number; phase: number }>,
  ): void;
  destroy(): void;
}

export function mountLfo(element: HTMLElement, spec?: LfoSpec): LfoHandle;

export interface WaveformSpec {
  readonly title?: string;
  readonly samples?: ArrayLike<number>;
  readonly playhead?: number;
  readonly palette?: string;
  readonly height?: number;
  readonly onSeek?: (playhead: number) => void;
}

export interface WaveformHandle {
  readonly element: HTMLElement;
  paint(): void;
  setSamples(samples: ArrayLike<number>): void;
  setPlayhead(playhead: number): void;
  onSeek(cb: (playhead: number) => void): void;
  destroy(): void;
}

export function mountWaveform(element: HTMLElement, spec?: WaveformSpec): WaveformHandle;

export interface CurveSpec {
  readonly title?: string;
  readonly drive?: number;
  readonly symmetry?: number;
  readonly palette?: string;
  readonly height?: number;
  readonly sampler?: (x: number, drive: number, symmetry: number) => number;
  readonly onChange?: (state: { drive: number; symmetry: number }) => void;
}

export interface CurveHandle {
  readonly element: HTMLElement;
  paint(): void;
  setDrive(drive: number): void;
  setSampler(fn: (x: number, drive: number, symmetry: number) => number): void;
  onChange(cb: (state: { drive: number; symmetry: number }) => void): void;
  destroy(): void;
}

export function mountCurve(element: HTMLElement, spec?: CurveSpec): CurveHandle;

export interface PadCellState {
  readonly palette?: string;
  readonly colour?: string;
  readonly active?: boolean;
  readonly label?: string;
}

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

export interface PadGridHandle {
  readonly element: HTMLElement;
  paint(): void;
  setPad(row: number, col: number, state: PadCellState | null): void;
  onPadDown(cb: (row: number, col: number, index: number) => void): void;
  onPadUp(cb: (row: number, col: number, index: number) => void): void;
  destroy(): void;
}

export function mountPadGrid(element: HTMLElement, spec?: PadGridSpec): PadGridHandle;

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

export function mountStepGrid(element: HTMLElement, spec?: StepGridSpec): StepGridHandle;
