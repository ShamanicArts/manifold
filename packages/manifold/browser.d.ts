import type {
  createEffect,
  createInstrument,
  Device,
  SampleData,
  SampleOptions,
} from './device.js';
import type { BrowserDeviceHost, BrowserDeviceOptions } from './device-browser.js';
export type {
  AudioTapSnapshot,
  ControlChange,
  ControlSelector,
  DeviceControlInfo,
} from './device-browser.js';

export * from './graph-host.js';
export * from './sab-ring.js';
export { BrowserDeviceHost } from './device-browser.js';
export type { BrowserDeviceOptions } from './device-browser.js';

export interface StartInstrumentOptions extends BrowserDeviceOptions {
  /** Reuse this context. Otherwise infer it from the output or create one. */
  context?: AudioContext;
  /** Defaults to the context's destination. */
  output?: AudioNode;
  /** AudioContext latency hint when creating a new context (defaults to 'playback' for xrun resilience on modest laptops). */
  latencyHint?: AudioContextLatencyCategory | number;
  /** Optional AudioContext sample rate when creating a new context. */
  sampleRate?: number;
}

export interface StartEffectOptions extends StartInstrumentOptions {
  /** An existing source in the same context as the output. */
  input: AudioNode;
  inputs?: never;
}

export interface NamedEffectOptions extends StartInstrumentOptions {
  input?: never;
  /** Declared audio buses. Unconnected buses receive silence. */
  inputs: Readonly<Record<string, AudioNode>>;
}

export interface StartedDevice
  extends Pick<
    BrowserDeviceHost,
    | 'toProjectJson'
    | 'toPresentation'
    | 'values'
    | 'controls'
    | 'presets'
    | 'diagnostics'
    | 'setControl'
    | 'setControls'
    | 'loadPreset'
    | 'getControl'
    | 'onControl'
    | 'readMeters'
    | 'sendCommand'
    | 'uploadResource'
    | 'replaceSample'
    | 'exportResource'
    | 'snapshotLoop'
    | 'captureWindow'
    | 'readTap'
    | 'close'
  > {
  /** The AudioContext driving this device (either supplied or created by startInstrument). */
  readonly context: AudioContext;
  /** Re-route a named audio input bus live (available on startEffect players). */
  connectInput?: BrowserDeviceHost['connectInput'];
  /** Available on hybrid Audio+MIDI effects that declare `inputs.midi`. */
  sendMidi?: (
    event: Parameters<BrowserDeviceHost['sendMidi']>[1],
  ) => ReturnType<BrowserDeviceHost['sendMidi']>;
  noteOn?: (
    note: number,
    velocity?: number,
    channel?: number,
  ) => ReturnType<BrowserDeviceHost['sendMidi']>;
  noteOff?: (note: number, channel?: number) => ReturnType<BrowserDeviceHost['sendMidi']>;
  allNotesOff?: (channel?: number) => ReturnType<BrowserDeviceHost['sendMidi']>;
  controlChange?: (
    controller: number,
    value: number,
    channel?: number,
  ) => ReturnType<BrowserDeviceHost['sendMidi']>;
  pitchBend?: (value: number, channel?: number) => ReturnType<BrowserDeviceHost['sendMidi']>;
  /** Hot-swap to another compatible Device off the audio thread without stopping audio (prepared mode). */
  replaceDevice(device: ReturnType<typeof createEffect>): Promise<void>;
}

type MidiSent = ReturnType<BrowserDeviceHost['sendMidi']>;
export interface StartedInstrument extends Omit<StartedDevice, 'replaceDevice'> {
  /** MIDI note and velocity are 0–127. Velocity defaults to 100. Channel is 0–15, default 0. */
  noteOn(note: number, velocity?: number, channel?: number): MidiSent;
  noteOff(note: number, channel?: number): MidiSent;
  allNotesOff(channel?: number): MidiSent;
  /** Controller and value are 0–127. */
  controlChange(controller: number, value: number, channel?: number): MidiSent;
  /** 14-bit bend from 0 to 16383; 8192 is the centre. */
  pitchBend(value: number, channel?: number): MidiSent;
  /** Hot-swap to another compatible instrument off the audio thread without stopping audio (prepared mode). */
  replaceDevice(instrument: ReturnType<typeof createInstrument>): Promise<void>;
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

/** Connect named audio sources to a Device with an output named "audio". */
export function startEffect(effect: Device, options: NamedEffectOptions): Promise<StartedDevice>;

/** Pre-fetch and compile core + required pack Wasm modules before a user gesture so startInstrument/startEffect starts with minimal latency. */
export function preloadDevice(device: Device, options?: BrowserDeviceOptions): Promise<void>;

/** Decode a mono or stereo sample for processor.sample(). Defaults to 48 kHz. */
export function loadSample(
  source: string | URL | ArrayBuffer,
  options?: Partial<SampleOptions>,
): Promise<SampleData>;
