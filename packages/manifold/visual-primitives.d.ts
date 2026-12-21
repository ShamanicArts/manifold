/**
 * Visual metadata and portable presentation primitive descriptors shared between web and native `egui` faces.
 * @module
 */

import type { VisualDefinition } from './composition.js';
/** Ordered project images. Frame numbers begin at zero. */
export function imageFrames(options?: {
  id?: string;
  label?: string;
  frames?: string[];
}): VisualDefinition;
/** Exported Manifold binding `selectImageFrame` (select image frame). */
export const selectImageFrame: VisualDefinition;
/** Exported Manifold binding `transformImage` (transform image). */
export const transformImage: VisualDefinition;
/** Exported Manifold binding `imageLayer` (image layer). */
export const imageLayer: VisualDefinition;
/** Type definition for Manifold image2 d. */
export interface Image2D {
  asset: string;
  transform: readonly [number, number, number, number, number, number];
  opacity: number;
}
/** Type definition for Manifold image sequence. */
export interface ImageSequence {
  frames: readonly string[];
}
