/**
 * Declarative Modulation & Time-Scrub Meta-Primitives composed from Manifold's
 * atomic DSP primitives (`biquad` Allpass, `delayTap`, `microLooper`,
 * `spectralFreeze`, `lfo`, `fixedGain`, `linearBlend`).
 * @module
 */

import type { Device, DevicePort } from './device.js';

export type PhaserPresetName = 'classic4' | 'deep6' | 'stereoJet' | 'subtleWarm';
export type ChorusPresetName = 'ensemble' | 'dimension' | 'lushDetune' | 'subtleWide';
export type FlangerPresetName = 'jet' | 'hollow' | 'metallic' | 'subtle';
export type TimeScrubPresetName = 'wobble' | 'stutterFreeze' | 'spectralHold' | 'reverseGlitch';

type EffectDevice = Device<
  { audio: DevicePort<'audio', 'outputs'> },
  { audio: DevicePort<'audio', 'inputs'> }
>;

export interface PhaserEngineOptions {
  readonly id?: string;
  readonly name?: string;
  readonly preset?: PhaserPresetName;
  readonly includePresets?: boolean;
  readonly stages?: number;
  readonly rateHz?: number;
  readonly centerHz?: number;
  readonly depth?: number;
  readonly q?: number;
  readonly feedback?: number;
  readonly stereo?: boolean;
  readonly mix?: number;
}

export interface ChorusEngineOptions {
  readonly id?: string;
  readonly name?: string;
  readonly preset?: ChorusPresetName;
  readonly includePresets?: boolean;
  readonly delayMs?: number;
  readonly rateHz?: number;
  readonly depthMs?: number;
  readonly toneHz?: number;
  readonly mix?: number;
}

export interface FlangerEngineOptions {
  readonly id?: string;
  readonly name?: string;
  readonly preset?: FlangerPresetName;
  readonly includePresets?: boolean;
  readonly delayMs?: number;
  readonly rateHz?: number;
  readonly depthMs?: number;
  readonly feedback?: number;
  readonly invertFeedback?: boolean;
  readonly stereo?: boolean;
  readonly mix?: number;
}

export interface TimeScrubEngineOptions {
  readonly id?: string;
  readonly name?: string;
  readonly preset?: TimeScrubPresetName;
  readonly includePresets?: boolean;
  readonly delayMs?: number;
  readonly scrubMode?: string | number;
  readonly scrubRateHz?: number;
  readonly scrubDepth?: number;
  readonly loopMs?: number;
  readonly loopSpeed?: number;
  readonly loopFreeze?: string | number;
  readonly loopMix?: number;
  readonly spectralFreeze?: string | number;
  readonly spectralDecay?: number;
  readonly spectralTiltDb?: number;
  readonly spectralMix?: number;
  readonly mix?: number;
}

export declare const PHASER_PRESETS: Readonly<
  Record<PhaserPresetName, Readonly<Record<string, unknown>>>
>;
export declare const CHORUS_PRESETS: Readonly<
  Record<ChorusPresetName, Readonly<Record<string, unknown>>>
>;
export declare const FLANGER_PRESETS: Readonly<
  Record<FlangerPresetName, Readonly<Record<string, unknown>>>
>;
export declare const TIME_SCRUB_PRESETS: Readonly<
  Record<TimeScrubPresetName, Readonly<Record<string, unknown>>>
>;

export declare function createPhaserEngine(options?: PhaserEngineOptions): EffectDevice;
export declare function createChorusEngine(options?: ChorusEngineOptions): EffectDevice;
export declare function createFlangerEngine(options?: FlangerEngineOptions): EffectDevice;
export declare function createTimeScrubEngine(options?: TimeScrubEngineOptions): EffectDevice;
