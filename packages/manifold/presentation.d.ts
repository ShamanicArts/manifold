/**
 * Declarative `device.present(ui)` presentation tree types and layout builders.
 * @module
 */

export { compositionOrder } from './composition.js';
export type { CompositionGraph } from './composition.js';
export { evaluateProjectModules, prepareProjectModules } from './project-modules.js';
export { projectFileDataUrl } from './project-files.js';
export { validateWebView } from './web-view.js';
export type { PresentationControl, WebView } from './web-view.js';
export { WORKSPACE_TYPES } from './workspace-types.js';
export type { CustomWorkspaceType, WorkspaceType } from './workspace-types.js';

/** True for `resource:<contract>` port types (renderer-only values). */
export function isResourceType(type: string): boolean;
/** True for presentation-only port types (analysis, fields, images, resources). */
export function isPresentationType(type: string): boolean;
/** Current value of a control or parameter endpoint path in an accepted graph. */
export function projectParameterValue(graph: unknown, path: string): number | undefined;

/**
 * Evaluate live-authoring source against a fixed map of built-in static imports.
 * This is a control-side adapter, not a sandbox or a general dependency loader.
 */
export function evaluateSource(
  source: string,
  modules: Readonly<Record<string, Readonly<Record<string, unknown>>>>,
  legacyBindings: unknown,
  fail: (code: string, message: string) => never,
): unknown;
