/** Shared, free-running sine terminals and keyed drawbar buses. */
import type { createInstrument } from './device.js';

export interface TonewheelStop {
  /** Integer pitch offset from the key, before octave foldback. */
  readonly semitones: number;
  /** Linear stop gain in 0..1. Defaults to 1 for a custom stop. */
  readonly gain?: number;
  readonly label?: string;
}

export interface TonewheelMapOptions {
  /** Inclusive MIDI key range. Defaults to 36..96. */
  readonly lowNote?: number;
  readonly highNote?: number;
  /** Inclusive MIDI-numbered wheel range. Defaults to 36..114. Must cover a full octave. */
  readonly lowWheel?: number;
  readonly highWheel?: number;
  /** One to nine stops in drawbar order. */
  readonly stops?: readonly TonewheelStop[];
}

export interface TonewheelMap {
  readonly stops: readonly Required<TonewheelStop>[];
  /** MIDI-numbered terminals in drawbar order, including any repeated paths. */
  readonly keys: readonly {
    readonly note: number;
    readonly terminals: readonly number[];
  }[];
  /** Ordered unique MIDI-numbered terminals. */
  readonly wheels: readonly number[];
}

export interface TonewheelEngineOptions extends TonewheelMapOptions {
  readonly id?: string;
  readonly name?: string;
  /** Contact opening and closing times in seconds. Defaults to 0.002 and 0.008. */
  readonly attack?: number;
  readonly release?: number;
  /** Linear amplitude per terminal before contacts and bus gains. Defaults to 0.05. */
  readonly wheelLevel?: number;
}

/** Resolve the contact map without constructing an audio graph. */
export declare function prepareTonewheelMap(options?: TonewheelMapOptions): TonewheelMap;

/** A MIDI instrument with one linear control per stop, named drawbar1, drawbar2, etc. */
export declare function createTonewheelEngine(
  options?: TonewheelEngineOptions,
): ReturnType<typeof createInstrument>;
