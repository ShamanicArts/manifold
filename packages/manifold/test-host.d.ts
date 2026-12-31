/**
 * Deterministic in-memory mock plugin host (`createMockPluginHost`) for fast
 * UI, control, gesture, DAW automation, preset, and MIDI tests without AudioWorklet/Wasm.
 * @module
 */

import type { Device } from './device.js';
import type { LiveRequest, LiveSnapshot } from './live-project.js';

export interface MockHostLog {
  readonly gestures: {
    readonly type: 'begin' | 'end';
    readonly path: string;
    readonly id: number;
  }[];
  readonly parameterEdits: {
    readonly name: string;
    readonly path: string;
    readonly value: number;
    readonly origin: 'ui' | 'host' | 'preset';
  }[];
  readonly midiEvents: Record<string, unknown>[];
  readonly contextMenus: {
    readonly path: string;
    readonly id: number;
    readonly x: number;
    readonly y: number;
  }[];
  readonly requests: LiveRequest[];
  readonly editorStatePatches: {
    readonly patch: Record<string, unknown>;
    readonly replace: boolean;
  }[];
}

export interface MockPluginHostOptions {
  readonly initialValues?: Readonly<Record<string, number>>;
  readonly presets?: readonly { readonly name: string; readonly values: Record<string, number> }[];
  readonly editorState?: Record<string, unknown>;
  readonly analysis?: Record<string, unknown> | null;
  readonly nodeMeters?: Record<string, number[]>;
  readonly network?: Record<string, unknown>;
  readonly quality?: Record<string, unknown>;
}

export interface MockPluginHost {
  readonly values: Record<string, number>;
  readonly log: MockHostLog;
  snapshot(): LiveSnapshot;
  subscribe(listener: (state: LiveSnapshot) => void): () => void;
  onControl(
    listener: (change: {
      readonly name: string;
      readonly path: string;
      readonly value: number;
      readonly normalized: number;
      readonly origin: 'ui' | 'host' | 'preset';
    }) => void,
  ): () => void;
  setControl(nameOrPath: string, value: number): Promise<boolean>;
  setControls(
    batch:
      | Readonly<Record<string, number>>
      | readonly { readonly path?: string; readonly name?: string; readonly value: number }[],
  ): Promise<boolean>;
  beginGesture(path: string): boolean;
  endGesture(path: string): boolean;
  isGestureActive(path: string): boolean;
  hasActiveGestures(): boolean;
  openHostParameterMenu(
    path: string,
    coords?: { readonly x?: number; readonly y?: number },
  ): boolean;
  simulateHostAutomation(nameOrPath: string, value: number): boolean;
  simulateAnalysis(frame: Record<string, unknown> | null): Record<string, unknown> | null;
  simulateNodeMeters(meters: Record<string, number[]>): void;
  analysis(): Record<string, unknown> | null;
  nodeMeters(): Record<string, number[]>;
  readMeter(nodeIdOrPath: number | string, slot?: number): number | null;
  noteOn(note: number, velocity?: number, channel?: number): void;
  noteOff(note: number, channel?: number): void;
  allNotesOff(): void;
  sendMidi(inputOrEvent: unknown, maybeEvent?: unknown): void;
  loadPreset(nameOrIndex: string | number): Promise<boolean>;
  getEditorState(): Record<string, unknown>;
  setEditorState(
    patch: Record<string, unknown>,
    opts?: { readonly replace?: boolean },
  ): Record<string, unknown>;
  network(): Record<string, unknown>;
  configureNetwork(config: Record<string, unknown>): Promise<Record<string, unknown>>;
  quality(): Record<string, unknown>;
  setQualityMode(
    mode: 'auto' | 'studio' | 'live' | 'eco' | 0 | 1 | 2 | 3 | string,
  ): Promise<Record<string, unknown>>;
  request(command: LiveRequest): Promise<unknown>;
  close(): void;
}

export function createMockPluginHost(
  deviceOrProject: Device<any, any> | Record<string, unknown>,
  options?: MockPluginHostOptions,
): MockPluginHost;
