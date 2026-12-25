/**
 * Declarative Spectral, Filterbank & Pitch-Tracked Engines composed from
 * Manifold's atomic DSP primitives.
 * @module
 */

import type { Device, DevicePort, DeviceStage } from './device.js';

export type VocoderPresetName = 'classic8' | 'crisp12' | 'warm6';
export type FilterBankPresetName = 'harmonic' | 'vowelAh' | 'octaveBank' | 'metallic';
export type HarmonicShifterPresetName = 'octaveUp' | 'fifthUp' | 'subHarmonic' | 'dualOvertone';

type EffectDevice = Device<
  { audio: DevicePort<'audio', 'outputs'> },
  { audio: DevicePort<'audio', 'inputs'> }
>;

type VocoderDevice = Device<
  { carrier: DevicePort<'audio', 'outputs'>; modulator: DevicePort<'audio', 'outputs'> },
  { audio: DevicePort<'audio', 'inputs'> }
>;

export interface VocoderEngineOptions {
  readonly id?: string;
  readonly name?: string;
  readonly preset?: VocoderPresetName;
  readonly bands?: number;
  readonly lowHz?: number;
  readonly highHz?: number;
  readonly q?: number;
  readonly attackMs?: number;
  readonly releaseMs?: number;
  readonly sensitivity?: number;
  readonly sibilanceHz?: number;
  readonly sibilanceLevel?: number;
  readonly mix?: number;
  readonly bandInsert?: (
    bandIndex: number,
    bandOut: DevicePort<'audio', 'outputs'>,
    device: VocoderDevice,
  ) => DeviceStage | null | undefined;
}

export interface FilterBankEngineOptions {
  readonly id?: string;
  readonly name?: string;
  readonly preset?: FilterBankPresetName;
  readonly frequencies?: readonly number[];
  readonly q?: number;
  readonly stereoSpread?: number;
  readonly mix?: number;
  readonly bandInsert?: (
    bandIndex: number,
    bandOut: DevicePort<'audio', 'outputs'>,
    device: EffectDevice,
  ) => DeviceStage | null | undefined;
}

export interface VoicedShiftEngineOptions {
  readonly id?: string;
  readonly name?: string;
  readonly minHz?: number;
  readonly maxHz?: number;
  readonly threshold?: number;
  readonly glideMs?: number;
  readonly pitchSemitones?: number;
  readonly formantShift?: number;
  readonly smoothGrains?: number;
  readonly riseSamples?: number;
  readonly fallSamples?: number;
}
export declare function createVoicedShiftEngine(options?: VoicedShiftEngineOptions): EffectDevice;

export interface HarmonicShifterEngineOptions {
  readonly id?: string;
  readonly name?: string;
  readonly preset?: HarmonicShifterPresetName;
  readonly includePresets?: boolean;
  readonly minHz?: number;
  readonly maxHz?: number;
  readonly ratio?: number;
  readonly sideband?: number;
  readonly phaseDeg?: number;
  readonly mix?: number;
}

export declare const VOCODER_PRESETS: Readonly<
  Record<VocoderPresetName, Readonly<Record<string, unknown>>>
>;
export declare const FILTER_BANK_PRESETS: Readonly<
  Record<FilterBankPresetName, Readonly<Record<string, unknown>>>
>;
export declare const HARMONIC_SHIFTER_PRESETS: Readonly<
  Record<HarmonicShifterPresetName, Readonly<Record<string, unknown>>>
>;

export declare function createVocoderEngine(options?: VocoderEngineOptions): VocoderDevice;
export declare function createFilterBankEngine(options?: FilterBankEngineOptions): EffectDevice;
export declare function createHarmonicShifterEngine(
  options?: HarmonicShifterEngineOptions,
): EffectDevice;
