/**
 * Deterministic procedural faceplate layout proposer (`proposeFaceplates`) for Manifold `device.present(ui)` views.
 * @module
 */

import type { DeviceUiReport, UiInspectOptions } from './ui-perception.js';

/** Type definition for Manifold proposed faceplate. */
export interface ProposedFaceplate {
  id: string;
  name: string;
  summary: string;
  score: number;
  metrics: DeviceUiReport['metrics'];
  hints: DeviceUiReport['hints'];
  svg: string;
  presentCode: string;
}

/** Type definition for Manifold faceplate proposal set. */
export interface FaceplateProposalSet {
  device: string;
  controlCount: number;
  groupCount: number;
  isInstrument: boolean;
  candidates: ProposedFaceplate[];
}

/** Generate procedural Faceplates. */
export function proposeFaceplates(
  lowered: unknown,
  options?: UiInspectOptions,
): FaceplateProposalSet;
