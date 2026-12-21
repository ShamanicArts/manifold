/**
 * Declarative composition and generative sequence visualizer widget.
 * @module
 */

import type { LiveProjectRuntime, LiveRequest } from '../live-project.js';
import type { AudioAnalysis } from './custom-view.js';
/** Type definition for Manifold UI visual api. */
export interface VisualAPI {
  /** A detached render-time observation. Null when disconnected or audio is stopped. */
  input(name: string): PresentationValue | (AudioAnalysis & { observedAt: number });
  parameter(name: string): number | undefined;
  assetUrl(path: string): Promise<string>;
  value(path: string): number | undefined;
  set(path: string, value: number): Promise<unknown>;
  setBatch(edits: { path: string; value: number }[]): Promise<unknown>;
  snapshot(): ReturnType<LiveProjectRuntime['snapshot']>;
  subscribe(listener: Parameters<LiveProjectRuntime['subscribe']>[0]): () => void;
  request(command: LiveRequest): Promise<unknown>;
  resource<T extends object>(name: string): T | null;
  exportResource(type: `resource:${string}`, value: object): PresentationResource;
}
/** Type definition for Manifold UI presentation resource. */
export interface PresentationResource {
  readonly type: `resource:${string}`;
}
/** Type definition for Manifold UI presentation value. */
export type PresentationValue = Field2D | number | readonly number[] | PresentationResource | null;
/** Type definition for Manifold UI field2 d. */
export interface Field2D {
  readonly width: number;
  readonly height: number;
  readonly values: readonly number[];
}
/** Type definition for Manifold UI presentation frame. */
export interface PresentationFrame {
  readonly time: number;
  readonly delta: number;
}
/** Type definition for Manifold UI presentation script. */
export interface PresentationScript {
  evaluate(
    api: VisualAPI,
    frame: PresentationFrame,
  ): Record<string, Field2D | number | readonly number[] | null>;
  dispose?(): void;
}
/** Type definition for Manifold UI scene object. */
export interface SceneObject {
  create(api: VisualAPI): {
    outputs?(): Record<string, PresentationValue>;
    update?(frame: PresentationFrame): void;
    dispose(): void;
  };
}
/** Type definition for Manifold UI node preview. */
export type NodePreview = {
  output: string;
  unit: string;
  sampledAt: number;
} & (
  | { kind: 'value'; values: number[]; history: number[][] }
  | {
      kind: 'field';
      width: number;
      height: number;
      pixels: number[];
      min: number;
      max: number;
      resolution: [number, number];
    }
);
/** Type definition for Manifold UI composition observation. */
export interface CompositionObservation {
  revision: number;
  nodes: Record<string, { status: string; outputs: Record<string, string>; preview?: NodePreview }>;
}
/** Mount a Manifold Composition View widget into a DOM container. */
export function mountCompositionView(
  element: HTMLElement,
  runtime: Pick<LiveProjectRuntime, 'snapshot' | 'subscribe'>,
  options?: {
    modules?: Record<string, { version: string; load: () => Promise<Record<string, unknown>> }>;
    /** Native hosts can advance hidden previews from their control/UI clock. */
    hostDrivenHidden?: boolean;
    target?: 'browser' | 'webview';
    analysis?: () => AudioAnalysis | null;
    request?: (command: LiveRequest) => Promise<unknown>;
    onError?: (error: unknown) => void;
    onIssues?: (issues: { id: number; label: string; message: string }[]) => void;
    onObservation?: (observation: CompositionObservation) => void;
  },
): { inspect(): CompositionObservation; setPreviewNodes(ids: number[]): void; dispose(): void };
