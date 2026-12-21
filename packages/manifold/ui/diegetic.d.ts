/**
 * Diegetic 3D/canvas-projected panel positioning helpers for Three.js and WebGL audio instruments.
 * @module
 */

/** Manifold UI helper function `imagePixelPoint` (image pixel point). */
export declare function imagePixelPoint(
  x: number,
  y: number,
  imageWidth: number,
  imageHeight: number,
  worldWidth: number,
  worldHeight: number,
): { x: number; y: number };
/** Manifold UI helper function `imagePixelRect` (image pixel rect). */
export declare function imagePixelRect(
  x: number,
  y: number,
  width: number,
  height: number,
  imageWidth: number,
  imageHeight: number,
  worldWidth: number,
  worldHeight: number,
): { x: number; y: number; width: number; height: number };
/** Manifold UI helper function `followTelemetry` (follow telemetry). */
export declare function followTelemetry(
  current: number,
  target: number,
  elapsedSeconds: number,
  responsePerSecond: number,
): number;
