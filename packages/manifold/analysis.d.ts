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
