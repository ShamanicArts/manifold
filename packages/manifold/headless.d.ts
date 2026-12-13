import type { Device } from './device.js';
import type { GraphWorkspaceProject } from './graph-workspace.js';

export type TestInputKind = 'chord' | 'saw' | 'sine' | 'noise' | 'impulse' | 'silence';

export interface HeadlessNoteEvent {
  readonly note: number;
  readonly velocity?: number;
  readonly channel?: number;
  readonly start?: number;
  readonly duration?: number;
}

export interface HeadlessRenderOptions {
  readonly sampleRate?: number;
  readonly seconds?: number;
  readonly input?: TestInputKind | readonly Float32Array[];
  readonly controls?: Readonly<Record<string, number>>;
  readonly notes?: readonly HeadlessNoteEvent[];
  readonly wasmUrl?: string | URL;
}

export interface ChannelAudioStats {
  readonly rms: number;
  readonly rmsDb: number;
  readonly peak: number;
  readonly peakDb: number;
}

export interface AudioStats {
  readonly sampleRate: number;
  readonly channels: number;
  readonly frames: number;
  readonly durationSeconds: number;
  readonly rms: number;
  readonly rmsDb: number;
  readonly peak: number;
  readonly peakDb: number;
  readonly dcOffset: number;
  readonly nanCount: number;
  readonly infCount: number;
  readonly clippingSamples: number;
  readonly silent: boolean;
  readonly stereoCorrelation: number | null;
  readonly zeroCrossingHz: number;
  readonly perChannel: readonly ChannelAudioStats[];
}

export interface AudioComparison {
  readonly diffRms: number;
  readonly diffRmsDb: number;
  readonly maxAbsDiff: number;
  readonly rmsDeltaDb: number | null;
  readonly peakDeltaDb: number | null;
  readonly zeroCrossingDeltaHz: number;
  readonly audibleDifference: boolean;
  readonly a: AudioStats;
  readonly b: AudioStats;
}

export interface HeadlessRenderResult {
  readonly sampleRate: number;
  readonly channels: number;
  readonly frames: number;
  readonly outputs: Float32Array[];
  readonly appliedControls: Readonly<Record<string, number>>;
  readonly stats: AudioStats;
}

export function generateTestInput(kind?: TestInputKind, frames?: number, sampleRate?: number): [Float32Array, Float32Array];
export function encodeWav(channels: readonly Float32Array[], sampleRate?: number): Buffer;
export function decodeWav(buffer: Uint8Array): { readonly sampleRate: number; readonly channels: Float32Array[] };
export function analyzeAudio(channels: readonly Float32Array[], sampleRate?: number): AudioStats;
export function compareAudio(channelsA: readonly Float32Array[], channelsB: readonly Float32Array[], sampleRate?: number): AudioComparison;
export function renderDevice(deviceOrProject: Device | GraphWorkspaceProject, options?: HeadlessRenderOptions): Promise<HeadlessRenderResult>;
