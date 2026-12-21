import type { GraphWorkspaceProject } from './graph-workspace.js';
import type { Composition, VisualDefinition } from './composition.js';
/** Type definition for Manifold node source. */
export interface NodeSource {
  role: string;
  label: string;
  path: string;
  from?: number;
  to?: number;
  excerpt?: string;
  sharedInstances?: number;
}
/** Manifold helper function `nodeDeclaration` (node declaration). */
export function nodeDeclaration(
  source: string,
  node: { id: number; type: string },
  graph: GraphWorkspaceProject,
): NodeSource;
/** Manifold helper function `describeNodeSources` (describe node sources). */
export function describeNodeSources(
  source: string,
  graph: GraphWorkspaceProject,
  composition: Composition,
  definitions: (VisualDefinition & { sources: Record<string, string> })[],
): Record<string, NodeSource[]>;
/** Manifold helper function `sourceSelection` (source selection). */
export function sourceSelection(
  text: string,
  link: NodeSource,
): { anchor: number; head: number } | null;
