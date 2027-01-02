/**
 * Deterministic offline Rust/WASM audio rendering, WAV encoding/decoding, and acoustic analysis in Node/Deno/Bun.
 * @module
 */

import type { Device } from './device.js';
import type { GraphWorkspaceProject } from './graph-workspace.js';

/** Type definition for Manifold test input kind. */
export type TestInputKind = 'chord' | 'saw' | 'sine' | 'noise' | 'impulse' | 'silence';

/** Typed protocol payload for headless note event. */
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

/** A timed node or graph command dispatched before MIDI at the target sample boundary. */
export interface HeadlessCommandEvent {
  /** Execution time in seconds (defaults to 0 when `sample` is omitted). */
  readonly time?: number;
  /** Exact sample frame offset (takes precedence over `time` when supplied). */
  readonly sample?: number;
  /** Target graph node ID (numeric ID, node name/label/type, or `0` / `'graph'` for graph-level commands). */
  readonly node: number | string;
  readonly opcode: number;
  readonly args?: readonly number[];
}

/** Host transport configuration fed to `manifold_set_transport` per block during headless render. */
export interface HeadlessTransportOptions {
  readonly playing?: boolean;
  readonly tempoBpm?: number;
  readonly ppqStart?: number;
  readonly timeSigNum?: number;
  readonly timeSigDen?: number;
  readonly valid?: boolean;
}

/** Configuration options for Headless Render. */
export interface HeadlessRenderOptions {
  /** Supplying an automation lane or commands suppresses the demo chord when notes are omitted. */
  readonly automation?: readonly HeadlessControlEvent[];
  /** Scheduled node or graph commands (`CMD_SLICER_*`, `CMD_LOOP_QUEUE_ACTION`, `CMD_ARM_BAR_DEADLINE`, etc.). */
  readonly commands?: readonly HeadlessCommandEvent[];
  readonly sampleRate?: number;
  readonly seconds?: number;
  readonly input?: TestInputKind | readonly Float32Array[];
  readonly preset?: string | null;
  readonly controls?: Readonly<Record<string, number | string | boolean>>;
  readonly notes?: readonly HeadlessNoteEvent[];
  /**
   * How `notes[].velocity` is interpreted:
   * - `'auto'` (default): strictly per-event; fractional `(0, 1)` scales to `1..127`, `>= 1` is MIDI `1..127` (`1` is always MIDI 1).
   * - `'midi'`: strict `0..127` MIDI integer velocity.
   * - `'normalized'`: strict `0..1` normalized velocity (`1` -> MIDI `127`).
   */
  readonly velocityMode?: 'auto' | 'midi' | 'normalized';
  /**
   * When true, renders `totalFrames + latencySamples` (feeding zero-padded silence past `totalFrames`
   * and clamping scheduled automation, commands, and MIDI events strictly to `< totalFrames`) and
   * discards the leading `latencySamples` frames so outputs align sample-accurately with `[0, totalFrames)`.
   */
  readonly compensateLatency?: boolean;
  /** Convenience shorthand for `transport: { playing: true, tempoBpm }` to drive host-synced nodes. */
  readonly tempoBpm?: number;
  /** Explicit host transport state driven into `manifold_set_transport` on every audio block. */
  readonly transport?: HeadlessTransportOptions;
  readonly wasmUrl?: string | URL;
  readonly modules?: readonly (string | URL | WebAssembly.Module | ArrayBuffer | Uint8Array)[];
}

/** Type definition for Manifold channel audio stats. */
export interface ChannelAudioStats {
  readonly rms: number;
  readonly rmsDb: number;
  readonly peak: number;
  readonly peakDb: number;
}

/** Type definition for Manifold audio stats. */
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

/** Type definition for Manifold audio comparison. */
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

/** Type definition for Manifold render perf. */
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

/** Structured output returned by Headless Render. */
export interface HeadlessRenderResult {
  readonly sampleRate: number;
  readonly channels: number;
  readonly frames: number;
  /** Total critical-path processing latency reported by the compiled graph in samples (PDC). */
  readonly latencySamples: number;
  readonly outputs: Float32Array[];
  /** Last requested value per path, including automation inside the rendered interval. */
  readonly appliedControls: Readonly<Record<string, number>>;
  readonly stats: AudioStats;
  readonly perf: RenderPerf;
}

/** Type definition for Manifold pitch window. */
export interface PitchWindow {
  readonly startSec: number;
  readonly hz: number | null;
  readonly midi: number | null;
  readonly note: string | null;
  readonly clarity: number;
  readonly rmsDb: number;
}

/** Type definition for Manifold pitch analysis. */
export interface PitchAnalysis {
  readonly windowMs: number;
  readonly windows: readonly PitchWindow[];
  readonly pitchSequence: readonly number[];
  readonly noteSequence: readonly string[];
  readonly uniqueMidi: readonly number[];
  readonly uniqueNotes: readonly string[];
}

/** Configuration options for Analyze Pitches. */
export interface AnalyzePitchesOptions {
  readonly windowMs?: number;
  readonly minHz?: number;
  readonly maxHz?: number;
  readonly minRmsDb?: number;
  readonly minClarity?: number;
}

/** Manifold helper function `generateTestInput` (generate test input). */
export function generateTestInput(
  kind?: TestInputKind,
  frames?: number,
  sampleRate?: number,
): [Float32Array, Float32Array];

// Importing only the offline analysis helpers does not require Node globals.
// Node consumers still see their full Buffer interface for encodeWav.
type WavBytes = typeof globalThis extends { Buffer: { prototype: infer B } } ? B : Uint8Array;
/** Encode Wav. */
export function encodeWav(channels: readonly Float32Array[], sampleRate?: number): WavBytes;
/** Decode Wav. */
export function decodeWav(buffer: Uint8Array): {
  readonly sampleRate: number;
  readonly channels: Float32Array[];
};
/** Run acoustic or spectral analysis for Audio (accepts planar channels or a `decodeWav` object). */
export function analyzeAudio(
  channels:
    | readonly Float32Array[]
    | { readonly channels: readonly Float32Array[]; readonly sampleRate?: number },
  sampleRate?: number,
): AudioStats;
/** Run acoustic or spectral analysis for Pitches. */
export function analyzePitches(
  channels: readonly Float32Array[],
  sampleRate?: number,
  options?: AnalyzePitchesOptions,
): PitchAnalysis;
/** Compare Audio. */
export function compareAudio(
  channelsA: readonly Float32Array[],
  channelsB: readonly Float32Array[],
  sampleRate?: number,
): AudioComparison;
/** Render Device deterministically through the Manifold Wasm engine. */
export function renderDevice(
  deviceOrProject: Device | GraphWorkspaceProject,
  options?: HeadlessRenderOptions,
): Promise<HeadlessRenderResult>;

/** One monophonic occurrence. End is exclusive. Times are source frames. */
export interface NoteOccurrence {
  readonly id: number;
  readonly startFrame: number;
  readonly endFrame: number;
  readonly confirmedFrame: number;
  readonly channel: 'mid' | 'side' | number;
  readonly midi: number;
  readonly hz: number;
  readonly clarity: number;
}
export interface NoteEventOptions extends AnalyzePitchesOptions {
  /** Numeric index, arithmetic mix, stereo difference or strongest per window. */
  readonly channel?: 'strongest' | 'mid' | 'side' | number;
  readonly gateMs?: number;
  readonly releaseMs?: number;
  readonly minimumMs?: number;
  /** Extra attack boundaries, sorted by source frame. */
  readonly onsetFrames?: readonly number[];
}
export interface NoteEventAnalysis {
  readonly method: 'gated-autocorrelation-v1';
  readonly sampleRate: number;
  readonly frames: number;
  readonly channel: NonNullable<NoteEventOptions['channel']>;
  readonly windowFrames: number;
  readonly hopFrames: number;
  readonly windows: readonly (Pick<PitchWindow, 'midi' | 'hz' | 'clarity' | 'rmsDb'> & {
    readonly channel: 'mid' | 'side' | number;
    readonly startFrame: number;
    readonly endFrame: number;
  })[];
  readonly events: readonly NoteOccurrence[];
}
/** Offline, monophonic, channel-aware note segmentation. */
export function analyzeNoteEvents(
  channels: readonly Float32Array[],
  sampleRate?: number,
  options?: NoteEventOptions,
): NoteEventAnalysis;
