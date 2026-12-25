/**
 * Composable studio DSP engine builders (FDN/shimmer reverbs, tape/dub delays, and polyphonic synth engines).
 * @module
 */

import type { Device, DevicePort, DeviceProcessor, DeviceStage } from './device.js';

/** Type definition for Manifold reverb preset name. */
export type ReverbPresetName =
  | 'hall'
  | 'plate'
  | 'room'
  | 'chamber'
  | 'cathedral'
  | 'cloud'
  | 'shimmer';

/** Type definition for Manifold delay preset name. */
export type DelayPresetName = 'tape' | 'bbd' | 'digital' | 'pingpong' | 'dub' | 'diffused';

/** Configuration options for Reverb Engine. */
export interface ReverbEngineOptions {
  readonly id?: string;
  readonly name?: string;
  readonly preset?: ReverbPresetName;
  readonly includePresets?: boolean;
  readonly room?: string | number;
  readonly topology?: string | number;
  readonly decaySec?: number;
  readonly size?: number;
  readonly warp?: number;
  readonly tankDiffuse?: number;
  readonly drift?: number;
  readonly width?: number;
  readonly ducking?: number;
  readonly preDelayMs?: number;
  readonly highDampHz?: number;
  readonly highMult?: number;
  readonly lowCrossHz?: number;
  readonly bassMult?: number;
  readonly modRateHz?: number;
  readonly modDepth?: number;
  readonly diffusion?: number;
  readonly stages?: number;
  readonly erDampHz?: number;
  readonly lowCutHz?: number;
  readonly erWidth?: number;
  readonly erShape?: number;
  readonly erTaps?: readonly (
    | {
        readonly leftMs?: number;
        readonly rightMs?: number;
        readonly ms?: number;
        readonly gain?: number;
      }
    | readonly [number, number, number]
  )[];
  readonly erTankBalance?: number;
  readonly insertMix?: number;
  readonly insertDelayMs?: number;
  readonly insertDrive?: number;
  readonly shimmerSemitones?: number;
  readonly mix?: number;
  /**
   * Optional custom feedback insert wired inside the FDN tank (`tank.outputs.send`
   * -> `insert(tankSend, fx)` -> `feedbackSend` -> `feedbackReturn` -> `tank.inputs.insert`).
   */
  readonly insert?: (
    tankSend: DevicePort<'audio', 'outputs'>,
    device: Device<
      { audio: DevicePort<'audio', 'outputs'> },
      { audio: DevicePort<'audio', 'inputs'> }
    >,
  ) => DeviceStage;
}

/** Configuration options for Delay Engine. */
export interface DelayEngineOptions {
  readonly id?: string;
  readonly name?: string;
  readonly preset?: DelayPresetName;
  readonly includePresets?: boolean;
  readonly maxDelayMs?: number;
  readonly mode?: string | number;
  readonly timeLeftMs?: number;
  readonly timeRightMs?: number;
  readonly delayMs?: number;
  readonly delayRightMs?: number;
  readonly cross?: number;
  readonly feedback?: number;
  readonly pingPong?: number;
  readonly modRateHz?: number;
  readonly modDepthMs?: number;
  readonly drift?: number;
  readonly lowCutHz?: number;
  readonly highCutHz?: number;
  readonly saturation?: number;
  readonly drive?: number;
  readonly filterHz?: number;
  readonly resonance?: number;
  readonly sync?: string | number;
  readonly divLeft?: string | number;
  readonly divRight?: string | number;
  readonly diffuse?: boolean;
  readonly insertMix?: number;
  readonly insertDelayMs?: number;
  readonly insertDrive?: number;
  readonly mix?: number;
  /**
   * Optional custom feedback-loop insert: wired into `modDelay.outputs.send -> insert -> modDelay.inputs.insert`
   * on tape/bbd/digital/pingpong/diffused presets, or into `device.feedbackLoop` on `dub`.
   */
  readonly insert?: (
    signal: DevicePort<'audio', 'outputs'> | DeviceProcessor<'sum2'>,
    device: Device<
      { audio: DevicePort<'audio', 'outputs'> },
      { audio: DevicePort<'audio', 'inputs'> }
    >,
  ) => DeviceStage;
}

/** Constant `REVERB_PRESETS` defining reverb presets for Manifold. */
export declare const REVERB_PRESETS: Readonly<
  Record<ReverbPresetName, Readonly<Record<string, unknown>>>
>;
/** Constant `DELAY_PRESETS` defining delay presets for Manifold. */
export declare const DELAY_PRESETS: Readonly<
  Record<DelayPresetName, Readonly<Record<string, unknown>>>
>;

/** Create a new Reverb Engine instance. */
export declare function createReverbEngine(
  options?: ReverbEngineOptions,
): Device<{ audio: DevicePort<'audio', 'outputs'> }, { audio: DevicePort<'audio', 'inputs'> }>;

/** Create a new Delay Engine instance. */
export declare function createDelayEngine(
  options?: DelayEngineOptions,
): Device<{ audio: DevicePort<'audio', 'outputs'> }, { audio: DevicePort<'audio', 'inputs'> }>;

/** Type definition for Manifold wavetable synth preset name. */
export type WavetableSynthPresetName = 'pad' | 'acid' | 'westcoast' | 'bass' | 'glass';
/** Type definition for Manifold fm synth preset name. */
export type FmSynthPresetName = 'epiano' | 'bell' | 'bass' | 'brass';
/** Type definition for Manifold modal synth preset name. */
export type ModalSynthPresetName = 'string' | 'marimba' | 'bell' | 'drum';

/** Configuration options for Wavetable Synth. */
export interface WavetableSynthOptions {
  readonly id?: string;
  readonly name?: string;
  readonly preset?: WavetableSynthPresetName;
  readonly voices?: number;
  readonly oversample?: 1 | 2 | 4;
  readonly includePresets?: boolean;
  readonly wavetable?:
    | readonly ArrayLike<number>[]
    | { readonly frames: readonly ArrayLike<number>[] };
  readonly table?: string | number;
  readonly tablePos?: number;
  readonly warpMode?: string | number;
  readonly warp?: number;
  readonly unison?: number;
  readonly detuneCents?: number;
  readonly spread?: number;
  readonly phaseRand?: number;
  readonly lfoRateHz?: number;
  readonly lfoDepth?: number;
  readonly foldTopology?: string | number;
  readonly folds?: number;
  readonly foldSymmetry?: number;
  readonly foldDampHz?: number;
  readonly foldMix?: number;
  readonly filterTopology?: string | number;
  readonly cutoffHz?: number;
  readonly envAmountHz?: number;
  readonly resonance?: number;
  readonly driveDb?: number;
  readonly bassComp?: number;
  readonly filterMorph?: number;
  readonly filtAttack?: number;
  readonly filtDecay?: number;
  readonly attack?: number;
  readonly decay?: number;
  readonly sustain?: number;
  readonly release?: number;
  readonly reverbMix?: number;
}

/** Configuration options for Fm Synth. */
export interface FmSynthOptions {
  readonly id?: string;
  readonly name?: string;
  readonly preset?: FmSynthPresetName;
  readonly voices?: number;
  readonly includePresets?: boolean;
  readonly car1Waveform?: string | number;
  readonly car1Ratio?: number;
  readonly mod1Waveform?: string | number;
  readonly mod1Ratio?: number;
  readonly mod1Index?: number;
  readonly mod1Decay?: number;
  readonly mod1Feedback?: number;
  readonly car2Waveform?: string | number;
  readonly car2Ratio?: number;
  readonly mod2Waveform?: string | number;
  readonly mod2Ratio?: number;
  readonly mod2Index?: number;
  readonly mod2Decay?: number;
  readonly mod2Feedback?: number;
  readonly branch2Level?: number;
  readonly attack?: number;
  readonly decay?: number;
  readonly sustain?: number;
  readonly release?: number;
  readonly reverbMix?: number;
}

/** Configuration options for Modal Synth. */
export interface ModalSynthOptions {
  readonly id?: string;
  readonly name?: string;
  readonly preset?: ModalSynthPresetName;
  readonly voices?: number;
  readonly includePresets?: boolean;
  readonly modeTable?: readonly (
    | {
        readonly ratio: number;
        readonly decay?: number;
        readonly decayMult?: number;
        readonly amp?: number;
        readonly amplitude?: number;
      }
    | readonly [number, number, number]
  )[];
  readonly geometry?: string | number;
  readonly structure?: number;
  readonly brightness?: number;
  readonly dampingSec?: number;
  readonly position?: number;
  readonly stereoSpread?: number;
  readonly exciterDecay?: number;
  readonly malletToneHz?: number;
  readonly reverbMix?: number;
}

/** Constant `WAVETABLE_SYNTH_PRESETS` defining wavetable synth presets for Manifold. */
export declare const WAVETABLE_SYNTH_PRESETS: Readonly<
  Record<WavetableSynthPresetName, Readonly<Record<string, unknown>>>
>;
/** Constant `FM_SYNTH_PRESETS` defining fm synth presets for Manifold. */
export declare const FM_SYNTH_PRESETS: Readonly<
  Record<FmSynthPresetName, Readonly<Record<string, unknown>>>
>;
/** Constant `MODAL_SYNTH_PRESETS` defining modal synth presets for Manifold. */
export declare const MODAL_SYNTH_PRESETS: Readonly<
  Record<ModalSynthPresetName, Readonly<Record<string, unknown>>>
>;

/** Create a new Wavetable Synth instance. */
export declare function createWavetableSynth(
  options?: WavetableSynthOptions,
): Device<{ midi: DevicePort<'midi', 'outputs'> }, { audio: DevicePort<'audio', 'inputs'> }>;

/** Create a new Fm Synth instance. */
export declare function createFmSynth(
  options?: FmSynthOptions,
): Device<{ midi: DevicePort<'midi', 'outputs'> }, { audio: DevicePort<'audio', 'inputs'> }>;

/** Create a new Modal Synth instance. */
export declare function createModalSynth(
  options?: ModalSynthOptions,
): Device<{ midi: DevicePort<'midi', 'outputs'> }, { audio: DevicePort<'audio', 'inputs'> }>;

export {
  DYNAMICS_PRESETS,
  MULTIBAND_DYNAMICS_PRESETS,
  CHANNEL_STRIP_PRESETS,
  FREQUENCY_SHIFTER_PRESETS,
  TRANSIENT_SHAPER_PRESETS,
  DYNAMIC_EQ_PRESETS,
  createDynamicsEngine,
  createMultibandDynamicsEngine,
  createChannelStripEngine,
  createFrequencyShifterEngine,
  createTransientShaperEngine,
  createDynamicEqEngine,
} from './fx-engines.js';
export type {
  DynamicsPresetName,
  MultibandDynamicsPresetName,
  ChannelStripPresetName,
  FrequencyShifterPresetName,
  TransientShaperPresetName,
  DynamicEqPresetName,
  DynamicEqBandConfig,
  DynamicsEngineOptions,
  MultibandDynamicsEngineOptions,
  ChannelStripEngineOptions,
  FrequencyShifterEngineOptions,
  TransientShaperEngineOptions,
  DynamicEqEngineOptions,
} from './fx-engines.js';

export {
  PHASER_PRESETS,
  CHORUS_PRESETS,
  FLANGER_PRESETS,
  TIME_SCRUB_PRESETS,
  createPhaserEngine,
  createChorusEngine,
  createRotaryCabinetEngine,
  createFlangerEngine,
  createTimeScrubEngine,
} from './modulation-engines.js';
export type {
  PhaserPresetName,
  ChorusPresetName,
  FlangerPresetName,
  TimeScrubPresetName,
  PhaserEngineOptions,
  ChorusEngineOptions,
  RotaryCabinetEngineOptions,
  RotaryRotorOptions,
  FlangerEngineOptions,
  TimeScrubEngineOptions,
} from './modulation-engines.js';

export {
  VOCODER_PRESETS,
  FILTER_BANK_PRESETS,
  HARMONIC_SHIFTER_PRESETS,
  createVocoderEngine,
  createFilterBankEngine,
  createVoicedShiftEngine,
  createHarmonicShifterEngine,
} from './spectral-engines.js';
export type {
  VocoderPresetName,
  FilterBankPresetName,
  HarmonicShifterPresetName,
  VocoderEngineOptions,
  FilterBankEngineOptions,
  VoicedShiftEngineOptions,
  HarmonicShifterEngineOptions,
} from './spectral-engines.js';

export { createTonewheelEngine, prepareTonewheelMap } from './tonewheel-engine.js';
export type {
  TonewheelStop,
  TonewheelMapOptions,
  TonewheelMap,
  TonewheelEngineOptions,
} from './tonewheel-engine.js';
