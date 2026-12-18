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

/** A step in seconds, applied before MIDI at the nearest sample. Nodes retain their own smoothing. */
export interface HeadlessControlEvent {
  readonly time: number;
  readonly control: string;
  readonly value: number | string | boolean;
}

export interface HeadlessRenderOptions {
  /** Supplying an automation lane suppresses the demo chord when notes are omitted. */
  readonly automation?: readonly HeadlessControlEvent[];
  readonly sampleRate?: number;
  readonly seconds?: number;
  readonly input?: TestInputKind | readonly Float32Array[];
  readonly preset?: string | null;
  readonly controls?: Readonly<Record<string, number | string | boolean>>;
  readonly notes?: readonly HeadlessNoteEvent[];
  readonly wasmUrl?: string | URL;
  readonly modules?: readonly (string | URL | WebAssembly.Module | ArrayBuffer | Uint8Array)[];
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

export interface RenderPerf {
  readonly dspMs: number;
  readonly audioSec: number;
  readonly cpuPctOfRealtime: number;
  readonly projectedLaptopCpuPct: number;
  readonly blocks: number;
  readonly avgBlockMs: number;
  readonly maxBlockMs: number;
  readonly quantumMs: number;
  readonly overBudgetBlocks: number;
}

export interface HeadlessRenderResult {
  readonly sampleRate: number;
  readonly channels: number;
  readonly frames: number;
  readonly outputs: Float32Array[];
  /** Last requested value per path, including automation inside the rendered interval. */
  readonly appliedControls: Readonly<Record<string, number>>;
  readonly stats: AudioStats;
  readonly perf: RenderPerf;
}

export interface PitchWindow {
  readonly startSec: number;
  readonly hz: number | null;
  readonly midi: number | null;
  readonly note: string | null;
  readonly clarity: number;
  readonly rmsDb: number;
}

export interface PitchAnalysis {
  readonly windowMs: number;
  readonly windows: readonly PitchWindow[];
  readonly pitchSequence: readonly number[];
  readonly noteSequence: readonly string[];
  readonly uniqueMidi: readonly number[];
  readonly uniqueNotes: readonly string[];
}

export interface AnalyzePitchesOptions {
  readonly windowMs?: number;
  readonly minHz?: number;
  readonly maxHz?: number;
  readonly minRmsDb?: number;
  readonly minClarity?: number;
}

export function generateTestInput(
  kind?: TestInputKind,
  frames?: number,
  sampleRate?: number,
): [Float32Array, Float32Array];
export function encodeWav(channels: readonly Float32Array[], sampleRate?: number): Buffer;
export function decodeWav(buffer: Uint8Array): {
  readonly sampleRate: number;
  readonly channels: Float32Array[];
};
export function analyzeAudio(channels: readonly Float32Array[], sampleRate?: number): AudioStats;
export function analyzePitches(
  channels: readonly Float32Array[],
  sampleRate?: number,
  options?: AnalyzePitchesOptions,
): PitchAnalysis;
export function compareAudio(
  channelsA: readonly Float32Array[],
  channelsB: readonly Float32Array[],
  sampleRate?: number,
): AudioComparison;
export function renderDevice(
  deviceOrProject: Device | GraphWorkspaceProject,
  options?: HeadlessRenderOptions,
): Promise<HeadlessRenderResult>;
