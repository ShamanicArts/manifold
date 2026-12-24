/**
 * Live source-editing runtime (`LiveProjectRuntime`) with atomic hot-swap, rollback, and AST source mapping.
 * @module
 */

import type { WebView } from './web-view.js';
import { GraphWorkspace, GraphWorkspaceProject } from './graph-workspace.js';
/** Type definition for Manifold control mapping session. */
export interface ControlMappingSession {
  toProject(): GraphWorkspaceProject;
  /** Synchronous candidate mutation; host publication is awaited atomically. */
  transaction(update: (graph: GraphWorkspace) => void): void;
  parameterWithControl(
    edit: { nodeId: number; id: number; value: number },
    control: { path: string; value: number },
  ): void;
  parametersWithControl(
    edits: { nodeId: number; id: number; value: number }[],
    control: { path: string; value: number },
  ): void;
}
/** Type definition for Manifold event mapping session. */
export interface EventMappingSession extends Omit<ControlMappingSession, 'transaction'> {
  parameters(edits: { nodeId: number; id: number; value: number }[]): void;
}
/** Typed protocol payload for project event. */
export interface ProjectEvent {
  type: string;
  note?: number;
  velocity?: number;
  channel?: number;
  owner?: string;
  [field: string]: unknown;
}
/** Type definition for Manifold event mapping. */
export type EventMapping = (
  session: EventMappingSession,
  event: ProjectEvent,
  state: unknown,
) => unknown;
/** Type definition for Manifold control mapping. */
export type ControlMapping = (session: ControlMappingSession, path: string, value: number) => void;
/** Type definition for Manifold component style. */
export interface ComponentStyle {
  accent?: string;
  background?: string;
  text?: string;
}
/** Type definition for Manifold paint ui. */
export interface PaintUI {
  parameter(path: string, options?: Partial<Component>): void;
  control(path: string, options?: Partial<Component>): void;
  label(text: string, id?: string, options?: Partial<Component>): void;
  curve(options: Omit<Component, 'type'> & { points: [number, number][] }): void;
  keyboard(options?: Partial<Component>): void;
  filterResponse(base?: string, id?: string): void;
  wavetable(options?: Partial<Component>): void;
  timeline(options?: Partial<Component>): void;
  waveform(options?: Partial<Component>): void;
  euclidean(options?: Partial<Component>): void;
  granular(options?: Partial<Component>): void;
  dynamicsHistory(options?: Partial<Component>): void;
}
/** Type definition for Manifold component. */
export interface Component {
  style?: ComponentStyle;
  height?: number;
  fontSize?: number;
  id: string;
  type:
    | 'group'
    | 'row'
    | 'column'
    | 'grid'
    | 'tabs'
    | 'parameter'
    | 'control'
    | 'label'
    | 'filter-response'
    | 'keyboard'
    | 'chord-pads'
    | 'xypad'
    | 'adsr'
    | 'eq'
    | 'spatial-panner'
    | 'step-grid'
    | 'scope'
    | 'spectrum'
    | 'vectorscope'
    | 'loudness'
    | 'meter'
    | 'button'
    | 'curve'
    | 'wavetable'
    | 'timeline'
    | 'waveform'
    | 'euclidean'
    | 'granular'
    | 'dynamics-history';
  path?: string;
  base?: string;
  label?: string;
  choices?: string[];
  choiceValues?: number[];
  unit?: string;
  group?: string;
  firstNote?: number;
  noteCount?: number;
  activeNotes?: number[];
  points?: [number, number][];
  color?: string;
  morphPath?: string;
  tablePath?: string;
  warpPath?: string;
  seekPath?: string;
  stepsPath?: string;
  pulsesPath?: string;
  rotationPath?: string;
  positionPath?: string;
  sprayPath?: string;
  sizePath?: string;
  regionStartPath?: string;
  regionEndPath?: string;
  thresholdPath?: string;
  ratioPath?: string;
}
/** Type definition for Manifold project file. */
export interface ProjectFile {
  path: string;
  mediaType: string;
  encoding: 'utf8' | 'base64';
  content: string;
}
/** Type definition for Manifold project file info. */
export interface ProjectFileInfo {
  path: string;
  mediaType: string;
  bytes: number;
  virtual?: boolean;
}
/** Type definition for Manifold live project save. */
export interface LiveProjectSave {
  format: 'manifold.live-project';
  version: 1;
  source: string;
  files?: ProjectFile[];
  graph: GraphWorkspaceProject;
  view: Component[];
  network?: Record<string, unknown>;
  eventState?: unknown;
  eventStateSchema?: string | null;
}
/** State snapshot representing Live. */
export interface LiveSnapshot {
  audioNodes: unknown[];
  audioEdges: unknown[];
  audioPalette: unknown[];
  nodeSources: Record<string, import('./node-sources.js').NodeSource[]>;
  webView: WebView | null;
  editorGraph: Record<string, unknown> | null;
  files: ProjectFileInfo[];
  network: Record<string, unknown> | null;
  revision: number;
  source: string;
  graph: GraphWorkspaceProject;
  view: Component[];
  eventState: unknown;
  eventStateSchema: string | null;
  history: {
    origin: string;
    operation: string;
    revision: number;
    publicationMs: number;
    at: string;
  }[];
  undoDepth: number;
  running: boolean;
  diagnostics: unknown;
}
/** Type definition for Manifold live request. */
export type LiveRequest = {
  operation:
    | 'project.inspect'
    | 'project.save'
    | 'catalog.list'
    | 'file.list'
    | 'file.read'
    | 'file.write'
    | 'file.remove'
    | 'parameter.set'
    | 'parameter.batch'
    | 'control.set'
    | 'control.batch'
    | 'event.send'
    | 'event.midi'
    | 'network.configure'
    | 'network.receive'
    | 'source.apply'
    | 'project.restore'
    | 'project.undo'
    | 'graph.wrap'
    | 'graph.addInstance'
    | 'graph.add'
    | 'graph.addModule'
    | 'graph.remove'
    | 'graph.connect'
    | 'graph.disconnect'
    | 'graph.position'
    | 'graph.group'
    | 'graph.ungroup'
    | 'parameter.expose'
    | 'presentation.insert'
    | 'presentation.update';
  scope?: string;
  group?: string;
  ids?: number[];
  exposeParameters?: { id: number; parameter: string }[];
  definitionId?: string;
  files?: ProjectFile[];
  expectedContent?: string;
  expectedRevision?: number;
  origin?: string;
  type?: string;
  id?: number | string;
  paths?: string[];
  label?: string;
  from?: string | number;
  output?: string;
  to?: string | number;
  input?: string;
  x?: number;
  y?: number;
  space?: 'world';
  definition?: Record<string, unknown>;
  changes?: Record<string, unknown>;
  accent?: string;
  width?: number;
  settings?: Record<string, unknown>;
  event?: ProjectEvent;
  bytes?: ArrayLike<number>;
  owner?: string;
  path?: string;
  value?: number;
  edits?: { path: string; value: number }[];
  source?: string;
  project?: LiveProjectSave | GraphWorkspaceProject;
  newDocument?: boolean;
  mediaType?: string;
  encoding?: 'utf8' | 'base64';
  content?: string;
};
/** Type definition for Manifold live host. */
export interface LiveHost {
  ready: boolean;
  diagnostics?: unknown;
  setParameter(edit: { nodeId: number; id: number; value: number }): Promise<unknown>;
  setParameterBatch?(edits: { nodeId: number; id: number; value: number }[]): Promise<unknown>;
  replaceGraph(project: GraphWorkspaceProject): Promise<unknown>;
  updateMetadata?(project: GraphWorkspaceProject): Promise<unknown>;
  readPublishedParameters?(): { nodeId: number; id: number; value: number }[];
}
/** Manifold helper function `evaluateProjectSource` (evaluate project source). */
export function evaluateProjectSource(
  source: string,
  options?: { previous?: GraphWorkspaceProject },
): {
  webView: WebView | null;
  graph: GraphWorkspace;
  project: GraphWorkspaceProject;
  view: Component[];
  network: Record<string, unknown> | null;
  onNetwork: ((event: ProjectEvent, accepted: LiveSnapshot) => unknown) | null;
  paint: unknown;
  onControl: ControlMapping | null;
  reconcile: ((graph: GraphWorkspace, previous: GraphWorkspaceProject) => void) | null;
  onEvent: EventMapping | null;
  eventState: unknown;
  eventStateSchema: string | null;
};
/** Manifold runtime class `LiveProjectRuntime` (live project runtime). */
export class LiveProjectRuntime {
  constructor(host: LiveHost | null, source: string, saved?: LiveProjectSave | null);
  readonly revision: number;
  readonly source: string;
  readonly project: GraphWorkspaceProject;
  subscribe(listener: (state: LiveSnapshot) => void): () => void;
  snapshot(): LiveSnapshot;
  frame(): Component[];
  /** Reuse an accepted subscription snapshot for read-only frame rendering. */
  presentation(accepted?: LiveSnapshot): LiveSnapshot & {
    catalog: Record<string, unknown>;
    components: Component[];
    parameters: {
      path: string;
      min: number;
      max: number;
      default: number;
      value: number;
      operation?: string;
      discrete?: boolean;
    }[];
  };
  request(request: LiveRequest): Promise<LiveSnapshot | unknown>;
  save(): LiveProjectSave;
  adoptPublishedParameters(
    edits: { nodeId: number; id: number; value: number }[],
  ): GraphWorkspaceProject;
}
