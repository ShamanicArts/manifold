import type { Device, DevicePort, DeviceProcessor, DeviceStage } from './device.js';

export type ReverbPresetName =
  | 'hall'
  | 'plate'
  | 'room'
  | 'chamber'
  | 'cathedral'
  | 'cloud'
  | 'shimmer';

export type DelayPresetName = 'tape' | 'bbd' | 'digital' | 'pingpong' | 'dub' | 'diffused';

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

export declare const REVERB_PRESETS: Readonly<
  Record<ReverbPresetName, Readonly<Record<string, unknown>>>
>;
export declare const DELAY_PRESETS: Readonly<
  Record<DelayPresetName, Readonly<Record<string, unknown>>>
>;

export declare function createReverbEngine(
  options?: ReverbEngineOptions,
): Device<{ audio: DevicePort<'audio', 'outputs'> }, { audio: DevicePort<'audio', 'inputs'> }>;

export declare function createDelayEngine(
  options?: DelayEngineOptions,
): Device<{ audio: DevicePort<'audio', 'outputs'> }, { audio: DevicePort<'audio', 'inputs'> }>;
