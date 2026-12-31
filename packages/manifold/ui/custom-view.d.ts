/**
 * Sandboxed custom HTML/Canvas/WebGL `device.webView(...)` face mount helper.
 * @module
 */

import type { LiveSnapshot, LiveRequest, LiveProjectRuntime } from '../live-project.js';
import type { WebView, PresentationControl } from '../presentation.js';
/** Presentation telemetry only. Bands are 32 log-spaced values over 20 Hz–Nyquist, normalized -72…0 dB. */
export interface AudioAnalysis {
  rms: number;
  bands?: ArrayLike<number>;
  peakHz?: number;
  sampleRate?: number;
}
/** Type definition for Manifold UI custom view api. */
export interface CustomViewAPI {
  readonly layout: PresentationControl[];
  subscribe(listener: (state: LiveSnapshot) => void): () => void;
  snapshot(): LiveSnapshot;
  value(path: string): number | undefined;
  set(path: string, value: number): Promise<unknown>;
  setBatch(edits: { path: string; value: number }[]): Promise<unknown>;
  beginGesture(path: string): boolean | void;
  endGesture(path: string): boolean | void;
  isGestureActive(path: string): boolean;
  hasActiveGestures(): boolean;
  getEditorState(): Record<string, unknown>;
  setEditorState(
    patch: Record<string, unknown>,
    options?: { readonly replace?: boolean },
  ): Record<string, unknown>;
  /** Ask the native DAW host to open its parameter context menu (VST3 IComponentHandler3 / CLAP context-menu) at editor coordinates. Returns `false` when unavailable. */
  openHostParameterMenu(path: string, coords?: { x?: number; y?: number }): boolean;
  network(): Record<string, unknown> | null;
  configureNetwork(config: Record<string, unknown>): Promise<unknown>;
  quality(): Record<string, unknown> | null;
  setQualityMode(mode: 'auto' | 'studio' | 'live' | 'eco' | 0 | 1 | 2 | 3): Promise<unknown>;
  morph(): Record<string, unknown> | null;
  morphEditorMeta(): unknown;
  morphBankSlots(): readonly number[];
  compileMorphBank(
    spec: import('../device-browser.js').RtMorphBankSpec,
    options?: {
      readonly maxModRoutes?: number;
      readonly slotOwners?: readonly (string | null)[];
      readonly morphBankSlots?: readonly number[];
    },
  ): import('../morph-compiler.js').CompiledMorphBank;
  setMorphBank(
    spec: import('../device-browser.js').RtMorphBankSpec,
    options?: {
      readonly maxModRoutes?: number;
      readonly slotOwners?: readonly (string | null)[];
      readonly morphBankSlots?: readonly number[];
    },
  ): Promise<boolean>;
  moveMorphSite(idOrIndex: string | number, x: number, y: number): Promise<unknown>;
  clearMorphBank(): Promise<unknown>;
  request(command: LiveRequest): Promise<unknown>;
  /** Resolve an embedded image or SVG to a URL in browser and native hosts. */
  assetUrl(path: string): Promise<string>;
  analysis(): AudioAnalysis | null;
  nodeMeters(): Record<string, number[]>;
  readMeter(nodeIdOrPath: number | string, slot?: number): number | null;
}
/** Live control handle for Custom View. */
export interface CustomViewInstance {
  update?(state: LiveSnapshot): void;
  updateLayout?(state: LiveSnapshot): void;
  dispose(): void;
}
/** Mount a Manifold Custom View widget into a DOM container. */
export function mountCustomView(
  element: HTMLElement,
  definition: WebView,
  runtime: Pick<LiveProjectRuntime, 'snapshot' | 'subscribe'> &
    Partial<Pick<LiveProjectRuntime, 'request'>> & {
      nodeMeters?: () => Record<string, number[]>;
      readMeter?: (nodeIdOrPath: number | string, slot?: number) => number | null;
      beginGesture?: (path: string) => boolean | void;
      endGesture?: (path: string) => boolean | void;
      isGestureActive?: (path: string) => boolean;
      hasActiveGestures?: () => boolean;
      getEditorState?: () => Record<string, unknown>;
      setEditorState?: (
        patch: Record<string, unknown>,
        options?: { readonly replace?: boolean },
      ) => Record<string, unknown>;
      openHostParameterMenu?: (path: string, coords?: { x?: number; y?: number }) => boolean;
      network?: () => Record<string, unknown> | null;
      configureNetwork?: (config: Record<string, unknown>) => Promise<unknown>;
      quality?: () => Record<string, unknown> | null;
      setQualityMode?: (
        mode: 'auto' | 'studio' | 'live' | 'eco' | 0 | 1 | 2 | 3,
      ) => Promise<unknown>;
      morph?: () => Record<string, unknown> | null;
      morphEditorMeta?: () => unknown;
      morphBankSlots?: () => readonly number[];
      setMorphBank?: (
        spec: import('../device-browser.js').RtMorphBankSpec,
        options?: Record<string, unknown>,
      ) => Promise<boolean>;
      moveMorphSite?: (idOrIndex: string | number, x: number, y: number) => Promise<unknown>;
      clearMorphBank?: () => Promise<unknown>;
    },
  options?: {
    modules?: Record<string, { version: string; load: () => Promise<Record<string, unknown>> }>;
    request?: (command: LiveRequest) => Promise<unknown>;
    analysis?: () => AudioAnalysis | null;
    beginGesture?: (path: string) => boolean | void;
    endGesture?: (path: string) => boolean | void;
    openHostParameterMenu?: (path: string, coords?: { x?: number; y?: number }) => boolean;
    network?: () => Record<string, unknown> | null;
    configureNetwork?: (config: Record<string, unknown>) => Promise<unknown>;
    quality?: () => Record<string, unknown> | null;
    setQualityMode?: (mode: 'auto' | 'studio' | 'live' | 'eco' | 0 | 1 | 2 | 3) => Promise<unknown>;
    onError?: (error: unknown) => void;
  },
): Promise<{ updateDefinition(definition: WebView): boolean; dispose(): void }>;
