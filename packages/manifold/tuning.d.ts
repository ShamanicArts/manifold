import type { Device, DevicePort, PolyVoiceScope } from './device.js';

export interface KeyboardTuningSpec {
  readonly version?: 1;
  /** One to 64 ascending intervals, starting above unison. The last interval is the period. */
  readonly intervals: readonly (number | string)[];
  /** One period of zero-based degree indices. null silences a key before voice allocation. */
  readonly keyboard?: readonly (number | null)[];
  /** Physical MIDI key at keyboard slot zero. Defaults to 60. */
  readonly rootKey?: number;
  /** Defaults to MIDI key 69 at 440 Hz. The reference must be playable. */
  readonly referenceKey?: number;
  readonly referenceHz?: number;
  readonly firstKey?: number;
  readonly lastKey?: number;
}

declare const prepared: unique symbol;
export interface KeyboardTuning {
  readonly [prepared]: true;
  /** Recompile this serializable specification to edit the tuning. */
  readonly source: Required<KeyboardTuningSpec>;
  readonly periodCents: number;
  /** Cents above unison, including zero and excluding the period. */
  readonly degrees: readonly number[];
  /** 128 physical MIDI keys. An unmapped key has value null. */
  readonly frequencies: readonly (number | null)[];
}

/** Accept numeric cents and positive integer ratio strings such as '3/2'. */
export function prepareKeyboardTuning(spec: KeyboardTuningSpec): KeyboardTuning;

export type TunedPolyOptions = NonNullable<Parameters<Device['poly']>[2]> & {
  /** Second table for the 0–1 tuning control. Both tables must enable the same physical keys. */
  readonly alternate?: KeyboardTuning;
  /** Freeze the tuning mix on each gate rise (default) or glide it continuously. */
  readonly held?: 'freeze' | 'glide';
  /** One-pole smoothing divisor in samples, 1–96000. Defaults to 960. */
  readonly glideSamples?: number;
  /** Optional upstream MIDI processor output. Defaults to device.inputs.midi. */
  readonly midi?: DevicePort<'midi', 'outputs'>;
};

/** As device.poly, with MIDI already connected and a tuned pitch output in Hz. */
export function tunedPoly(
  device: Device<{ midi: DevicePort<'midi', 'outputs'> }>,
  name: string,
  voices: number,
  tuning: KeyboardTuning,
  buildVoice: (voice: PolyVoiceScope, pitch: DevicePort<'control', 'outputs'>) => void,
  options?: TunedPolyOptions,
): ReturnType<Device['poly']>;
