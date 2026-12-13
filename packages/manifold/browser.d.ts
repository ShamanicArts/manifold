import type { createEffect, createInstrument } from './device.js';
import type { BrowserDeviceHost, BrowserDeviceOptions } from './device-browser.js';

export * from './graph-host.js';
export { BrowserDeviceHost } from './device-browser.js';
export type { BrowserDeviceOptions } from './device-browser.js';

export interface StartInstrumentOptions extends BrowserDeviceOptions {
  /** Reuse this context. Otherwise infer it from the output or create one. */
  context?: AudioContext;
  /** Defaults to the context's destination. */
  output?: AudioNode;
}

export interface StartEffectOptions extends StartInstrumentOptions {
  /** An existing source in the same context as the output. */
  input: AudioNode;
}

export interface StartedDevice extends Pick<BrowserDeviceHost, 'setControl' | 'close'> {
  /** The AudioContext driving this device (either supplied or created by startInstrument). */
  readonly context: AudioContext;
}

export interface StartedInstrument extends StartedDevice {
  /** MIDI note and velocity are 0–127. Velocity defaults to 100. */
  noteOn(note: number, velocity?: number): ReturnType<BrowserDeviceHost['sendMidi']>;
  noteOff(note: number): ReturnType<BrowserDeviceHost['sendMidi']>;
}

/** Start from a user gesture. Uses prepared execution when cross-origin isolated,
 *  and falls back to AudioWorklet execution otherwise. close() also closes the context if this call created it. */
export function startInstrument(
  instrument: ReturnType<typeof createInstrument>,
  options?: StartInstrumentOptions,
): Promise<StartedInstrument>;

/** Route an existing Web Audio source through an effect. Uses prepared execution when cross-origin isolated,
 *  and falls back to AudioWorklet execution otherwise. close() leaves the source and its context running. */
export function startEffect(
  effect: ReturnType<typeof createEffect>,
  options: StartEffectOptions,
): Promise<StartedDevice>;
