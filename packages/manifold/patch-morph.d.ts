/**
 * Playable patch-to-patch morphing:
 * - Tier 1: Zero-extra-voice 1D/2D parameter, modulation-route & switch-hysteresis morpher (`createPatchMorpher`).
 * - Tier 2: Declarative equal-power crossfade & `SignalKind::Partials` spectral morph combinator (`createSpectralPatchMorph`).
 * @module
 */

import type {
  ControlScale,
  Device,
  DeviceControl,
  DeviceParameter,
  DevicePort,
  DevicePreset,
  DeviceProcessor,
  DeviceStage,
  PartialSetData,
} from './device.js';
import type { PresetV2, PresetV2Input } from './preset-v2.js';
import type {
  VoronoiQualityTier,
  VoronoiQualityTierInput,
  VoronoiWeightResult,
} from './voronoi-morph.js';

/** Minimal control metadata read by `createPatchMorpher`. */
export interface MorphControlMeta {
  readonly min?: number;
  readonly max?: number;
  readonly default?: number;
  readonly scale?: ControlScale;
  readonly discrete?: boolean;
}

/** A corner patch input: preset name, PresetV2/v1 preset object, or flat `{ [control]: value }` map. */
export type MorphCornerInput =
  | string
  | PresetV2
  | PresetV2Input
  | DevicePreset
  | Readonly<Record<string, number | boolean | string>>;

/** 1D `{ a, b }` or 2D XY `{ a, b, c, d }` corner specification. */
export type PatchMorphCorners =
  | {
      readonly a: MorphCornerInput;
      readonly b: MorphCornerInput;
      readonly c?: undefined;
      readonly d?: undefined;
    }
  | {
      readonly a: MorphCornerInput;
      readonly b: MorphCornerInput;
      readonly c: MorphCornerInput;
      readonly d: MorphCornerInput;
    };

/** Interpolated modulation route emitted by `PatchMorpher.evaluate()`. */
export interface MorphedModRoute {
  readonly id: string;
  readonly src: string;
  readonly dst: string;
  readonly amount: number;
  readonly bipolar: boolean;
  readonly stereo: boolean;
  readonly bypass: boolean;
  readonly power: number;
  readonly scale: 'linear' | 'log';
  readonly min?: number;
  readonly max?: number;
  readonly aux?: string;
  readonly auxAmount?: number;
}

/** A positioned Voronoi morph site binding a 2D coordinate in `[0, 1]^2` to a patch preset. */
export interface PatchMorphSiteInput {
  readonly id: string;
  readonly x: number;
  readonly y: number;
  readonly preset?: MorphCornerInput;
  readonly presetName?: string;
}

/** Read-only site metadata returned by `PatchMorpher.getSites()`. */
export interface PatchMorphSiteInfo {
  readonly id: string;
  readonly x: number;
  readonly y: number;
  readonly presetName: string | null;
}

/** Evaluated morph snapshot returned by `evaluate()`, `step()`, `setMorph()`, and `apply()`. */
export interface PatchMorphSnapshot {
  readonly x: number;
  readonly y: number;
  readonly mode: '1d' | '2d' | 'voronoi';
  readonly settled: boolean;
  readonly values: Readonly<Record<string, number>>;
  readonly switches: Readonly<Record<string, number | string>>;
  readonly modRoutes: readonly MorphedModRoute[];
  readonly weights?: readonly number[];
  readonly siteIds?: readonly string[];
  readonly activeMask?: number;
  readonly prunedMask?: number;
  readonly qualityTier?: VoronoiQualityTier;
}

/** Current position and target state of a `PatchMorpher`. */
export interface PatchMorphPosition {
  readonly x: number;
  readonly y: number;
  readonly targetX: number;
  readonly targetY: number;
  readonly mode: '1d' | '2d' | 'voronoi';
  readonly settled: boolean;
}

/** Target interface accepted by `createPatchMorpher` (`BrowserDeviceHost`, `startInstrument` player, or offline metadata). */
export interface PatchMorphTarget {
  readonly ready?: boolean;
  readonly controls?: Readonly<Record<string, MorphControlMeta>>;
  readonly presets?: readonly (DevicePreset | PresetV2)[];
  setControl?(control: string, value: number | string | boolean): Promise<unknown> | unknown;
  setControls?(
    values: Readonly<Record<string, number | string | boolean>>,
  ): Promise<unknown> | unknown;
  setModRoute?(route: MorphedModRoute): Promise<unknown> | unknown;
  removeModRoute?(id: string): Promise<unknown> | unknown;
  getQualityReport?(): { readonly effectiveTier?: VoronoiQualityTierInput } | null | undefined;
  getQualityTier?(): VoronoiQualityTierInput | null | undefined;
}

/** Configuration options for `createPatchMorpher()`. */
export interface PatchMorphOptions {
  readonly corners?: PatchMorphCorners;
  readonly sites?: readonly PatchMorphSiteInput[];
  readonly a?: MorphCornerInput;
  readonly b?: MorphCornerInput;
  readonly c?: MorphCornerInput;
  readonly d?: MorphCornerInput;
  readonly controls?: Readonly<Record<string, MorphControlMeta>>;
  readonly presets?: readonly (DevicePreset | PresetV2)[];
  /** Explicit quality tier override (`0 = Studio`, `1 = Live`, `2 = Eco`); omits to auto-read `target.getQualityReport()`. */
  readonly qualityTier?: VoronoiQualityTierInput | null;
  /** Exponential smoothing time constant in milliseconds (0 = immediate). */
  readonly smoothingMs?: number;
  /** Lower deadband threshold for discrete switch hysteresis (default 0.45). */
  readonly hysteresisLow?: number;
  /** Upper deadband threshold for discrete switch hysteresis (default 0.55). */
  readonly hysteresisHigh?: number;
  /** Initial 1D morph or X coordinate in `[0, 1]` (default 0). */
  readonly initialMorph?: number;
  readonly initialX?: number;
  /** Initial Y coordinate in `[0, 1]` (default 0). */
  readonly initialY?: number;
  /** Automatically drive `apply()` on `setMorph` / `setMorphXY` / `step` when a live target is attached (default true). */
  readonly autoApply?: boolean;
  /** Automatically schedule `requestAnimationFrame` ticks when `smoothingMs > 0` in browsers. */
  readonly autoTick?: boolean;
}

/** Live or offline Tier 1 patch-to-patch morpher handle. */
export interface PatchMorpher {
  setCorners(corners: PatchMorphCorners): PatchMorpher;
  setSites(sites: readonly PatchMorphSiteInput[]): PatchMorpher;
  addSite(site: PatchMorphSiteInput): PatchMorpher;
  moveSite(id: string, x: number, y: number): PatchMorpher;
  removeSite(id: string): PatchMorpher;
  getSites(): readonly PatchMorphSiteInfo[];
  getSiteWeights(): VoronoiWeightResult;
  setQualityTier(tier: VoronoiQualityTierInput | null | undefined): PatchMorpher;
  setMorph(t: number): PatchMorphSnapshot;
  setMorphXY(x: number, y: number): PatchMorphSnapshot;
  step(dtMs: number): PatchMorphSnapshot;
  getPosition(): PatchMorphPosition;
  evaluate(x?: number, y?: number): PatchMorphSnapshot;
  apply(): Promise<PatchMorphSnapshot>;
  dispose(): void;
}

/** Create a Tier 1 zero-extra-voice 1D/2D patch morpher. */
export function createPatchMorpher(
  target?: PatchMorphTarget | PatchMorphOptions | null,
  options?: PatchMorphOptions,
): PatchMorpher;

/** Temporal resynthesis frame table specification for spectral patch morphing. */
export type SpectralFramesSpec =
  | readonly PartialSetData[]
  | {
      readonly targets?: readonly PartialSetData[];
      readonly frames?: readonly PartialSetData[];
      readonly position?: number;
      readonly positionPort?: DevicePort<'control', 'outputs'>;
      readonly smooth?: number;
      readonly contrast?: number;
      readonly speed?: number;
    };

/** Options for Tier 2 equal-power crossfade morph mode. */
export interface CrossfadePatchMorphOptions {
  readonly mode?: 'crossfade';
  readonly key?: string;
  readonly audioA: DeviceStage;
  readonly audioB: DeviceStage;
  readonly audioC?: DeviceStage;
  readonly audioD?: DeviceStage;
  readonly controlName?: string | false;
  readonly label?: string;
  readonly group?: string;
  readonly default?: number;
  readonly gainDb?: number;
  readonly connectOutput?: boolean | DeviceStage;
}

/** Options for Tier 2 `SignalKind::Partials` spectral morph mode. */
export interface SpectralPatchMorphOptions {
  readonly mode: 'spectral';
  readonly key?: string;
  readonly partialsA?: DevicePort<'partials', 'outputs'> | DeviceProcessor<any> | PartialSetData;
  readonly partialsB?: DevicePort<'partials', 'outputs'> | DeviceProcessor<any> | PartialSetData;
  readonly partialSetA?: PartialSetData;
  readonly partialSetB?: PartialSetData;
  readonly framesA?: SpectralFramesSpec;
  readonly framesB?: SpectralFramesSpec;
  readonly depth?: number;
  readonly curve?: 'Linear' | 'Eased' | 'Equal power' | number;
  /** Set `false` to output raw `partials` instead of resynthesizing via `sineBank`. */
  readonly resynth?: boolean;
  readonly frequency?: number;
  readonly amplitude?: number;
  readonly stereoSpread?: number;
  readonly unison?: number;
  readonly detuneCents?: number;
  readonly drive?: number;
  readonly pitch?: DevicePort<'control', 'outputs'>;
  readonly sync?: DevicePort<'audio', 'outputs'>;
  readonly controlName?: string | false;
  readonly label?: string;
  readonly group?: string;
  readonly default?: number;
  readonly connectOutput?: boolean | DeviceStage;
}

/** Returned handle from `createSpectralPatchMorph(device, { mode: 'crossfade', ... })`. */
export interface CrossfadePatchMorphHandle {
  readonly mode: 'crossfade';
  readonly output: DevicePort<'audio', 'outputs'>;
  readonly control: DeviceControl | null;
  readonly morph: DeviceControl | null;
  readonly router: DeviceProcessor<'crossfade-router'>;
  readonly parameters: {
    readonly morph: DeviceParameter;
  };
  readonly inputs: DeviceProcessor<'crossfade-router'>['inputs'];
  readonly outputs: DeviceProcessor<'crossfade-router'>['outputs'];
}

/** Returned handle from `createSpectralPatchMorph(device, { mode: 'spectral', ... })`. */
export interface SpectralPatchMorphHandle {
  readonly mode: 'spectral';
  readonly output: DevicePort<'audio', 'outputs'> | DevicePort<'partials', 'outputs'>;
  readonly partials: DevicePort<'partials', 'outputs'>;
  readonly control: DeviceControl | null;
  readonly morph: DeviceControl | null;
  readonly morphNode: DeviceProcessor<'partial-morph'>;
  readonly sourceA: DeviceProcessor<'partial-set'> | DeviceProcessor<'temporal-resynth'> | null;
  readonly sourceB: DeviceProcessor<'partial-set'> | DeviceProcessor<'temporal-resynth'> | null;
  readonly bank: DeviceProcessor<'sine-bank'> | null;
  readonly parameters: {
    readonly morph: DeviceParameter;
    readonly depth: DeviceParameter;
    readonly curve: DeviceParameter;
    readonly frequency?: DeviceParameter;
    readonly amplitude?: DeviceParameter;
  };
}

/** Tier 2 structural / spectral patch morph combinator for `Device` graphs. */
export function createSpectralPatchMorph(
  device: Device<any, any>,
  options: CrossfadePatchMorphOptions,
): CrossfadePatchMorphHandle;
export function createSpectralPatchMorph(
  device: Device<any, any>,
  options: SpectralPatchMorphOptions,
): SpectralPatchMorphHandle;
export function createSpectralPatchMorph(
  device: Device<any, any>,
  options: CrossfadePatchMorphOptions | SpectralPatchMorphOptions,
): CrossfadePatchMorphHandle | SpectralPatchMorphHandle;
