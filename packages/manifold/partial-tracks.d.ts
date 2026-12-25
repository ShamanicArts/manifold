/** Explicit trajectory identity. Number and string IDs are distinct. */
export type PartialTrackId = number | string;

export interface PartialTrackPoint {
  readonly id: PartialTrackId;
  /** Frequency in Hz. */
  readonly frequency: number;
  readonly amplitude: number;
  /** Phase in radians. A running sine bank preserves existing slot phase. */
  readonly phase?: number;
  readonly decay?: number;
}

export interface PreparedPartialTracks {
  /** Slot order. Integers first in numerical order, then strings in lexical order. */
  readonly ids: readonly PartialTrackId[];
  /** Pass each target directly to temporalResynth's partials method. */
  readonly targets: readonly {
    readonly target: number;
    readonly fundamental: number;
    readonly values: readonly number[];
  }[];
}

/** Compile up to 128 frames and 32 distinct trajectories into stable partial slots. */
export declare function preparePartialTracks(
  frames: readonly (readonly PartialTrackPoint[])[],
  options: { readonly fundamental: number },
): PreparedPartialTracks;
