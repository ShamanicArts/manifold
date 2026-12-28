/**
 * Shared atomic modulation visual types and helpers for Manifold UI controls.
 * @module
 */

/** Stereo or mono live modulation payload accepted by `setModulation(...)`. */
export interface StereoModulationInput {
  readonly left: number;
  readonly right: number;
  /**
   * `'delta'` (default): `left`/`right` are normalized offsets from the control's current value (`[-1, 1]`).
   * `'effective'`: `left`/`right` are effective normalized positions directly in `[0, 1]`.
   */
  readonly mode?: 'delta' | 'effective';
  readonly colour?: string | null;
  readonly color?: string | null;
}

/** Input accepted by `setModulation(...)` on `mountKnob`, `mountCompactSlider`, and `mountFader`. */
export type ModulationInput =
  | number
  | null
  | undefined
  | readonly [left: number, right: number]
  | StereoModulationInput;

/** Optional colour override accepted by `setModulationRange(...)`. */
export type ModulationColourOption =
  | string
  | null
  | {
      readonly colour?: string | null;
      readonly color?: string | null;
    };

/** Normalized static modulation range preview bounds in `[0, 1]`. */
export interface NormalizedModulationRange {
  readonly min: number;
  readonly max: number;
  readonly colour: string | null;
}

/** Parsed internal live modulation state. */
export interface ParsedModulationState {
  readonly active: boolean;
  readonly mode: 'delta' | 'effective';
  readonly left: number | null;
  readonly right: number | null;
  readonly colour: string | null;
}

/** Evaluated live modulation deltas and clamped target positions against a control's current value. */
export interface ResolvedLiveModulation {
  readonly active: boolean;
  readonly stereo: boolean;
  readonly deltaL: number;
  readonly deltaR: number;
  readonly endL: number;
  readonly endR: number;
}

export declare const MOD_RANGE_EPS: number;
export declare const MOD_STEREO_EPS: number;
export declare const MOD_LIVE_EPS: number;

export function resolveCssModColour(override?: string | null, fallbackToken?: string): string;

export function resolveCssStereoModColours(override?: string | null): {
  readonly left: string;
  readonly right: string;
  readonly rightAlpha: number;
};

export function modRangeEqual(
  a: NormalizedModulationRange | null | undefined,
  b: NormalizedModulationRange | null | undefined,
): boolean;

export function modStateEqual(
  a: ParsedModulationState | null | undefined,
  b: ParsedModulationState | null | undefined,
): boolean;

export function resolveModColour(
  element: HTMLElement | null | undefined,
  theme: Record<string, unknown>,
  override?: string | null,
  fallbackToken?: string,
): string;

export function resolveStereoModColours(
  element: HTMLElement | null | undefined,
  theme: Record<string, unknown>,
  override?: string | null,
): { readonly left: string; readonly right: string; readonly rightAlpha: number };

export function parseModulationRange(
  minNorm: number | null | undefined,
  maxNorm?: number | null,
  colour?: ModulationColourOption,
): NormalizedModulationRange | null;

export function parseModulationInput(
  input: ModulationInput,
  colour?: string | null,
  defaultColour?: string | null,
): ParsedModulationState;

export function resolveLiveModulation(
  state: ParsedModulationState | null | undefined,
  norm: number,
): ResolvedLiveModulation;

export function drawKnobModulation(
  ctx: CanvasRenderingContext2D,
  opts: {
    readonly element: HTMLElement;
    readonly theme: Record<string, unknown>;
    readonly cx: number;
    readonly cy: number;
    readonly radius: number;
    readonly startAngle: number;
    readonly sweepAngle: number;
    readonly norm: number;
    readonly modRange: NormalizedModulationRange | null;
    readonly modState: ParsedModulationState;
  },
): void;

export function drawHorizontalSliderModulation(
  ctx: CanvasRenderingContext2D,
  opts: {
    readonly element: HTMLElement;
    readonly theme: Record<string, unknown>;
    readonly x?: number;
    readonly y?: number;
    readonly width: number;
    readonly norm: number;
    readonly modRange: NormalizedModulationRange | null;
    readonly modState: ParsedModulationState;
    readonly trackIsLight?: boolean;
  },
): void;

export function drawVerticalFaderModulation(
  ctx: CanvasRenderingContext2D,
  opts: {
    readonly element: HTMLElement;
    readonly theme: Record<string, unknown>;
    readonly railX: number;
    readonly travelTop: number;
    readonly travelHeight: number;
    readonly norm: number;
    readonly modRange: NormalizedModulationRange | null;
    readonly modState: ParsedModulationState;
  },
): void;
