/**
 * Declarative FX Meta-Primitives composed from Manifold's atomic DSP primitives.
 * @module
 */

import type { Device, DevicePort, DeviceStage } from './device.js';

export type DynamicsPresetName = 'compressor' | 'busGlue' | 'upward' | 'gate' | 'limiter';
export type MultibandDynamicsPresetName =
  | 'balanced'
  | 'upwardLift'
  | 'masterGlue'
  | 'deEss'
  | 'bassControl';
export type ChannelStripPresetName = 'console' | 'vocal' | 'drumBus' | 'clean';
export type FrequencyShifterPresetName =
  | 'upShift'
  | 'downShift'
  | 'subtleDetune'
  | 'dualSideband'
  | 'phaseRotator';
export type TransientShaperPresetName = 'punch' | 'snap' | 'soften' | 'sustainLift';
export type DynamicEqPresetName = 'resonanceTamer' | 'deEsser' | 'vocalClarity' | 'bassTightener';

export interface DynamicEqBandConfig {
  name?: string;
  freqHz?: number;
  q?: number;
  /** Fixed key frequency. Omit to follow band frequency automation. */
  detectorHz?: number;
  detectorQ?: number;
  filterMode?: 'Peak' | 'LowShelf' | 'HighShelf' | 'Lowpass' | 'Highpass' | 'Bandpass' | 'Notch';
  mode?: 'DownwardComp' | 'UpwardComp' | 'Expander' | 'Gate' | 'Limiter';
  thresholdDb?: number;
  ratio?: number;
  kneeDb?: number;
  rangeDb?: number;
  staticGainDb?: number;
  floorDb?: number;
  attackMs?: number;
  releaseMs?: number;
  detectorMode?: 'RMS' | 'Peak';
}

export interface DynamicEqEngineOptions {
  id?: string;
  name?: string;
  preset?: DynamicEqPresetName;
  bands?: readonly DynamicEqBandConfig[];
  /** Add a stereo key input in place of internal programme detection. */
  externalKey?: boolean;
  mix?: number;
}

type EffectDevice = Device<
  { audio: DevicePort<'audio', 'outputs'> },
  { audio: DevicePort<'audio', 'inputs'> }
>;

export interface DynamicsEngineOptions {
  readonly id?: string;
  readonly name?: string;
  readonly preset?: DynamicsPresetName;
  readonly includePresets?: boolean;
  readonly mode?: string | number;
  readonly thresholdDb?: number;
  readonly ratio?: number;
  readonly kneeDb?: number;
  readonly hysteresisDb?: number;
  readonly rangeDb?: number;
  readonly makeupDb?: number;
  readonly attackMs?: number;
  readonly releaseMs?: number;
  readonly detectorMode?: string | number;
  readonly sidechainHz?: number;
  readonly sensitivity?: number;
  readonly mix?: number;
  readonly insert?: (vcaOut: DevicePort<'audio', 'outputs'>, device: EffectDevice) => DeviceStage;
}

export interface MultibandDynamicsEngineOptions {
  readonly id?: string;
  readonly name?: string;
  readonly preset?: MultibandDynamicsPresetName;
  readonly includePresets?: boolean;
  readonly lowHz?: number;
  readonly highHz?: number;
  readonly lowMode?: string | number;
  readonly lowThresholdDb?: number;
  readonly lowRatio?: number;
  readonly lowKneeDb?: number;
  readonly lowMakeupDb?: number;
  readonly lowAttackMs?: number;
  readonly lowReleaseMs?: number;
  readonly lowLevel?: number;
  readonly midMode?: string | number;
  readonly midThresholdDb?: number;
  readonly midRatio?: number;
  readonly midKneeDb?: number;
  readonly midMakeupDb?: number;
  readonly midAttackMs?: number;
  readonly midReleaseMs?: number;
  readonly midLevel?: number;
  readonly highMode?: string | number;
  readonly highThresholdDb?: number;
  readonly highRatio?: number;
  readonly highKneeDb?: number;
  readonly highMakeupDb?: number;
  readonly highAttackMs?: number;
  readonly highReleaseMs?: number;
  readonly highLevel?: number;
  readonly mix?: number;
  readonly bandInsert?: (
    band: 'low' | 'mid' | 'high',
    bandOut: DevicePort<'audio', 'outputs'>,
    device: EffectDevice,
  ) => DeviceStage | null | undefined;
}

export interface ChannelStripEngineOptions {
  readonly id?: string;
  readonly name?: string;
  readonly preset?: ChannelStripPresetName;
  readonly includePresets?: boolean;
  readonly inputGain?: number;
  readonly hpfHz?: number;
  readonly hpfMix?: number;
  readonly lowGainDb?: number;
  readonly lowHz?: number;
  readonly midGainDb?: number;
  readonly midHz?: number;
  readonly midQ?: number;
  readonly highGainDb?: number;
  readonly highHz?: number;
  readonly compMode?: string | number;
  readonly thresholdDb?: number;
  readonly ratio?: number;
  readonly kneeDb?: number;
  readonly attackMs?: number;
  readonly releaseMs?: number;
  readonly makeupDb?: number;
  readonly pan?: number;
  readonly fader?: number;
  readonly insert?: (postComp: DevicePort<'audio', 'outputs'>, device: EffectDevice) => DeviceStage;
}

export interface FrequencyShifterEngineOptions {
  readonly id?: string;
  readonly name?: string;
  readonly preset?: FrequencyShifterPresetName;
  readonly includePresets?: boolean;
  readonly shiftHz?: number;
  readonly phase?: number;
  readonly phaseDeg?: number;
  readonly sideband?: number;
  readonly mix?: number;
}

export interface TransientShaperEngineOptions {
  readonly id?: string;
  readonly name?: string;
  readonly preset?: TransientShaperPresetName;
  readonly includePresets?: boolean;
  readonly attack?: number;
  readonly sustain?: number;
  readonly fastAttackMs?: number;
  readonly fastReleaseMs?: number;
  readonly slowAttackMs?: number;
  readonly slowReleaseMs?: number;
  readonly mix?: number;
}

export declare const DYNAMICS_PRESETS: Readonly<
  Record<DynamicsPresetName, Readonly<Record<string, unknown>>>
>;
export declare const MULTIBAND_DYNAMICS_PRESETS: Readonly<
  Record<MultibandDynamicsPresetName, Readonly<Record<string, unknown>>>
>;
export declare const CHANNEL_STRIP_PRESETS: Readonly<
  Record<ChannelStripPresetName, Readonly<Record<string, unknown>>>
>;
export declare const FREQUENCY_SHIFTER_PRESETS: Readonly<
  Record<FrequencyShifterPresetName, Readonly<Record<string, unknown>>>
>;
export declare const TRANSIENT_SHAPER_PRESETS: Readonly<
  Record<TransientShaperPresetName, Readonly<Record<string, unknown>>>
>;
export declare const DYNAMIC_EQ_PRESETS: Readonly<
  Record<DynamicEqPresetName, Readonly<Record<string, unknown>>>
>;

export declare function createDynamicsEngine(options?: DynamicsEngineOptions): EffectDevice;
export declare function createMultibandDynamicsEngine(
  options?: MultibandDynamicsEngineOptions,
): EffectDevice;
export declare function createChannelStripEngine(options?: ChannelStripEngineOptions): EffectDevice;
export declare function createFrequencyShifterEngine(
  options?: FrequencyShifterEngineOptions,
): EffectDevice;
export declare function createTransientShaperEngine(
  options?: TransientShaperEngineOptions,
): EffectDevice;
export declare function createDynamicEqEngine(
  options: DynamicEqEngineOptions & { externalKey: true },
): Device<
  { audio: DevicePort<'audio', 'outputs'>; key: DevicePort<'audio', 'outputs'> },
  { audio: DevicePort<'audio', 'inputs'> }
>;
export declare function createDynamicEqEngine(options?: DynamicEqEngineOptions): EffectDevice;
