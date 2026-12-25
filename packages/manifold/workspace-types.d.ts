import type { CustomTypeId, CustomNodeSpec } from './custom-nodes.js';
import type { PrimitiveType, SignalType } from './catalog.generated.js';
import type { ParameterDescription } from './graph-workspace.js';

/** Type definition for Manifold workspace type. */
export interface WorkspaceType {
  readonly label: string;
  readonly category: string;
  readonly description: string;
  /** The first tick is zero-based. Center age is the signal age at the tick. */
  readonly analysis?: Readonly<{
    window: string;
    windowFrames: number;
    hopFrames: number;
    firstTickFrame: number;
    centerAgeFrames: number;
    channelPolicy: string;
  }>;
  readonly fixedId?: number;
  readonly code: number;
  readonly args: Readonly<{ a?: number; b?: number }>;
  readonly inputs: readonly SignalType[];
  readonly inputNames: readonly string[];
  readonly output: SignalType | null;
  readonly outputs: readonly SignalType[];
  readonly outputNames: readonly string[];
  readonly parameters?: readonly ParameterDescription[];
}

/** Type definition for Manifold custom workspace type. */
export type CustomWorkspaceType = Omit<WorkspaceType, 'code'> & {
  readonly customSpec: CustomNodeSpec;
};
/** Constant `WORKSPACE_TYPES` defining workspace types for Manifold. */
export const WORKSPACE_TYPES: Readonly<
  Record<PrimitiveType, WorkspaceType> & Record<CustomTypeId, CustomWorkspaceType>
>;
/** Constant `VISUAL_NAMES` defining visual names for Manifold. */
export const VISUAL_NAMES: readonly string[];
/** Manifold helper function `validMixerInputs` (valid mixer inputs). */
export function validMixerInputs(inputs: number): boolean;
/** Manifold helper function `configuredWorkspaceType` (configured workspace type). */
export function configuredWorkspaceType(node: { type: PrimitiveType; a?: number }): WorkspaceType;

/** Manifold helper function `customWorkspaceType` (custom workspace type). */
export function customWorkspaceType(spec: CustomNodeSpec): CustomWorkspaceType;
export function configuredWorkspaceType(node: {
  type: CustomTypeId;
  customSpec?: CustomNodeSpec;
}): CustomWorkspaceType;
