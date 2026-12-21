/**
 * Reactive control and telemetry binding helpers connecting Manifold players to DOM widgets.
 * @module
 */

/** Type definition for Manifold UI bindable player. */
export interface BindablePlayer {
  readonly controls?: Readonly<
    Record<
      string,
      {
        readonly id?: string;
        readonly label?: string;
        readonly min: number;
        readonly max: number;
        readonly default?: number;
        readonly unit?: string;
        readonly scale?: 'linear' | 'log' | 'exp';
        readonly discrete?: boolean;
        readonly choices?: readonly string[];
        readonly choiceValues?: readonly number[];
      }
    >
  >;
  readonly values?: Readonly<Record<string, number>>;
  readonly presets?: ReadonlyArray<{ readonly name: string; readonly category?: string }>;
  setControl(name: string, value: number): Promise<number> | number;
  setControls?(values: Readonly<Record<string, number>>): Promise<unknown> | unknown;
  loadPreset?(name: string): Promise<unknown> | unknown;
  getControl?(name: string): number;
  onControl?(
    listener: (change: { readonly name: string; readonly value: number }) => void,
  ): () => void;
  readTap?(
    processorOrKey: string | number | { readonly name: string },
    frames?: number,
  ): Promise<{
    readonly sampleRate: number;
    readonly left: Float32Array;
    readonly right: Float32Array;
    readonly rmsL: number;
    readonly rmsR: number;
    readonly peakL: number;
    readonly peakR: number;
    readonly correlation: number;
  }>;
}

/** Configuration options for Create Bindings. */
export interface CreateBindingsOptions {
  /** Shared tap polling rate in frames per second (default 30). */
  tapFps?: number;
}

/** Type definition for Manifold UI player bindings. */
export interface PlayerBindings {
  control<T extends Record<string, unknown> = Record<string, unknown>>(
    name: string,
    overrides?: T,
  ): Record<string, unknown>;
  adsr<T extends Record<string, unknown> = Record<string, unknown>>(
    map: { attack?: string; decay?: string; sustain?: string; release?: string },
    overrides?: T,
  ): Record<string, unknown>;
  xy<T extends Record<string, unknown> = Record<string, unknown>>(
    xControl: string,
    yControl: string,
    overrides?: T,
  ): Record<string, unknown>;
  fader<T extends Record<string, unknown> = Record<string, unknown>>(
    gainControl: string,
    overrides?: T & { tap?: string | AnalyserNode },
  ): Record<string, unknown>;
  presetBar<T extends Record<string, unknown> = Record<string, unknown>>(
    overrides?: T,
  ): Record<string, unknown>;
  tap<T extends Record<string, unknown> = Record<string, unknown>>(
    target: string | AnalyserNode,
    overrides?: T & { frames?: number; bins?: number },
  ): Record<string, unknown> & { setTarget(nextTarget: string | AnalyserNode): void };
  pollTapsNow(): Promise<void>;
  destroy(options?: { destroyWidgets?: boolean }): void;
}

/** Create a new Bindings instance. */
export function createBindings(
  player: BindablePlayer,
  options?: CreateBindingsOptions,
): PlayerBindings;
