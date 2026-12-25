/**
 * Off-thread sample, onset, pitch, and spectral analysis worker helpers for Manifold.
 * @module
 */

/** Type definition for Manifold stereo analysis. */
export interface StereoAnalysis {
  peak: number;
  rms: number;
  pitchHz: number;
  confidence: number;
  peaks: Float32Array;
}
/** Run acoustic or spectral analysis for Stereo. */
export function analyzeStereo(stereo: Float32Array, sourceRate: number): Promise<StereoAnalysis>;

export interface LandmarkEdit {
  readonly id: string;
  readonly sourceId: string;
  readonly revision: string;
  readonly kind: 'slice' | 'reject' | 'downbeat';
  readonly frame: number;
  readonly originalFrame?: number;
}
export interface LandmarkOptions {
  readonly sourceId: string;
  readonly revision: string;
  readonly hopMs?: number;
  readonly thresholdDb?: number;
  readonly riseDb?: number;
  readonly separationMs?: number;
  readonly edits?: readonly LandmarkEdit[];
}
export interface LandmarkAnalysis {
  readonly sourceId: string;
  readonly revision: string;
  readonly sampleRate: number;
  readonly frames: number;
  readonly method: 'peak-rise-v1';
  readonly hopFrames: number;
  readonly thresholdDb: number;
  readonly riseDb: number;
  readonly separationFrames: number;
  readonly candidates: readonly {
    readonly frame: number;
    readonly channel: number;
    readonly scoreDb: number;
    readonly peak: number;
    readonly windowStart: number;
    readonly windowEnd: number;
  }[];
  readonly edits: readonly Required<LandmarkEdit>[];
  readonly slices: readonly number[];
  readonly downbeats: readonly number[];
}
export function analyzeLandmarks(
  channels: readonly Float32Array[],
  sampleRate: number,
  options: LandmarkOptions,
): LandmarkAnalysis;
export function slicerCuts(analysis: Pick<LandmarkAnalysis, 'frames' | 'slices'>): number[];
