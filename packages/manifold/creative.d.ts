import type { AuthorPrimitive } from './graph-workspace.js';
export { GraphContractError } from './graph-workspace.js';
import type { PrimitiveType } from './catalog.generated.js';
import type { CustomNodeDefinition } from './custom-nodes.js';

/** Verified `meter(band)` telemetry contracts keyed by primitive type. */
export declare const NODE_METERS: Readonly<Record<string, readonly string[]>>;

/** Lightweight audition hint for primitives whose defaults are silent until excited. */
export interface PrimitiveAuditionHint {
  readonly excitation: string;
  readonly sweetSpot?: Readonly<Record<string, number>>;
  readonly pairsWith?: readonly string[];
}

/** Functional role inferred from a primitive's declared signal ports. */
export type PrimitiveRole =
  | 'source'
  | 'instrument'
  | 'effect'
  | 'modulator'
  | 'midi'
  | 'analysis'
  | 'spectral'
  | 'utility';

/** Type definition for Manifold described primitive. */
export type DescribedPrimitive<T extends PrimitiveType = PrimitiveType> = (
  | AuthorPrimitive<T>
  | CustomNodeDefinition
) & {
  readonly exportName: string;
  /** Origin pack id (`'core'`, `'manifold-fx'`, `'manifold-synth'`, ..., or `'custom'`). */
  readonly pack: string;
  /** Functional role inferred from signal inputs and outputs. */
  readonly role: PrimitiveRole;
  /** Verified `meter(band)` telemetry channels (empty array when unmetered). */
  readonly meters: readonly string[];
  /** Optional excitation/sweet-spot hint for silent-by-default primitives. */
  readonly audition?: PrimitiveAuditionHint;
};

/** Inspect any built-in or registered custom primitive's ports, parameters, ranges, pack origin, meters, and defaults. */
export function describePrimitive<T extends PrimitiveType>(
  typeOrDefinition: T | AuthorPrimitive<T> | CustomNodeDefinition | string,
): DescribedPrimitive<T>;
/** List all user-addable DSP primitives with their export names, pack origin, role, meters, ports, parameters, and ranges. */
export function listPrimitives(): readonly DescribedPrimitive[];

export {
  createDevice,
  createEffect,
  createInstrument,
  audio,
  midi,
  lowPassFilter,
  sawOscillator,
  sineOscillator,
} from './device.js';
export type {
  Device,
  DeviceIdentity,
  DeviceProcessor,
  CustomDeviceProcessor,
  DeviceInstance,
  DeviceParameter,
  DevicePort,
  DeviceControl,
  DeviceControlOptions,
} from './device.js';
// Boundary nodes and Studio visual helpers stay on their own entry points
// (@shamanicarts/manifold/graph, @shamanicarts/manifold/visual-primitives).
export * from './device-primitives.js';
export { preparePartialTracks } from './partial-tracks.js';
export type { PartialTrackId, PartialTrackPoint, PreparedPartialTracks } from './partial-tracks.js';

export {
  defineCustomNode,
  registerCustomNode,
  getCustomNode,
  listCustomNodes,
  registerCustomManifest,
} from './custom-nodes.js';
export type {
  CustomNodeSpec,
  CustomPortSpec,
  CustomParamSpec,
  CustomNodeDefinition,
  CustomNodeManifest,
  CustomNodeConfig,
} from './custom-nodes.js';

export {
  createReverbEngine,
  createDelayEngine,
  createWavetableSynth,
  createFmSynth,
  createModalSynth,
  createDynamicsEngine,
  createMultibandDynamicsEngine,
  createChannelStripEngine,
  createFrequencyShifterEngine,
  createTransientShaperEngine,
  createDynamicEqEngine,
  createPhaserEngine,
  createChorusEngine,
  createRotaryCabinetEngine,
  createFlangerEngine,
  createTimeScrubEngine,
  createVocoderEngine,
  createFilterBankEngine,
  createVoicedShiftEngine,
  createHarmonicShifterEngine,
  createTonewheelEngine,
  prepareTonewheelMap,
  REVERB_PRESETS,
  DELAY_PRESETS,
  WAVETABLE_SYNTH_PRESETS,
  FM_SYNTH_PRESETS,
  MODAL_SYNTH_PRESETS,
  DYNAMICS_PRESETS,
  MULTIBAND_DYNAMICS_PRESETS,
  CHANNEL_STRIP_PRESETS,
  FREQUENCY_SHIFTER_PRESETS,
  TRANSIENT_SHAPER_PRESETS,
  DYNAMIC_EQ_PRESETS,
  PHASER_PRESETS,
  CHORUS_PRESETS,
  FLANGER_PRESETS,
  TIME_SCRUB_PRESETS,
  VOCODER_PRESETS,
  FILTER_BANK_PRESETS,
  HARMONIC_SHIFTER_PRESETS,
} from './engines.js';
export type {
  ReverbPresetName,
  DelayPresetName,
  ReverbEngineOptions,
  DelayEngineOptions,
  WavetableSynthPresetName,
  FmSynthPresetName,
  ModalSynthPresetName,
  WavetableSynthOptions,
  FmSynthOptions,
  ModalSynthOptions,
  DynamicsPresetName,
  MultibandDynamicsPresetName,
  ChannelStripPresetName,
  FrequencyShifterPresetName,
  TransientShaperPresetName,
  DynamicsEngineOptions,
  MultibandDynamicsEngineOptions,
  ChannelStripEngineOptions,
  FrequencyShifterEngineOptions,
  TransientShaperEngineOptions,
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
  VocoderPresetName,
  FilterBankPresetName,
  HarmonicShifterPresetName,
  VocoderEngineOptions,
  FilterBankEngineOptions,
  VoicedShiftEngineOptions,
  HarmonicShifterEngineOptions,
  TonewheelStop,
  TonewheelMapOptions,
  TonewheelMap,
  TonewheelEngineOptions,
} from './engines.js';
export { createRack } from './rack.js';
export type { Rack, RackEntry, RackModule, RackModuleLayout, RackPatch, RackSpec } from './rack.js';

export { prepareWavetableMorph } from './wavetable-morph.js';
export type { WavetableMorphOptions } from './wavetable-morph.js';
