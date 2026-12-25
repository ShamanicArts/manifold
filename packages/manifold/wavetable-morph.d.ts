export interface WavetableMorphOptions {
  /** Number of frames including both endpoints, 2..256. Defaults to 33 for phase, 2 for linear. */
  readonly frameCount?: number;
  /** Shortest-phase interpolation per harmonic or a sample crossfade. */
  readonly mode?: 'phase' | 'linear';
  /** Rotation for exactly opposing phases. Default positive. */
  readonly halfTurn?: 'positive' | 'negative';
}

/** Offline preparation of equal power-of-two cycles for wavetableOsc.wavetable(). */
export declare function prepareWavetableMorph(
  from: readonly number[] | Float32Array | Float64Array,
  to: readonly number[] | Float32Array | Float64Array,
  options?: WavetableMorphOptions,
): Float32Array[];
