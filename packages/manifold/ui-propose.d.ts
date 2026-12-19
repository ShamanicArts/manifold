import type { DeviceUiReport, UiInspectOptions } from './ui-perception.js';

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

export interface FaceplateProposalSet {
  device: string;
  controlCount: number;
  groupCount: number;
  isInstrument: boolean;
  candidates: ProposedFaceplate[];
}

export function proposeFaceplates(
  lowered: unknown,
  options?: UiInspectOptions,
): FaceplateProposalSet;
