/**
 * Headless DOM-agnostic modulation patching & interaction state machine for `@shamanicarts/manifold/ui`.
 * @module
 */

/** Source descriptor supplied by a modulation adapter. */
export interface ModulationSourceDescriptor {
  readonly id: string;
  readonly label?: string;
  readonly short?: string;
  readonly colour?: string;
  readonly color?: string;
  readonly bipolar?: boolean;
}

/** Target descriptor supplied by a modulation adapter. */
export interface ModulationTargetDescriptor {
  readonly id: string;
  readonly label?: string;
  readonly min: number;
  readonly max: number;
  readonly def?: number;
  readonly defaultValue?: number;
  readonly scale?: 'linear' | 'log';
  readonly stereo?: boolean;
}

/** Active modulation route record supplied by a modulation adapter. */
export interface ModulationRouteDescriptor {
  readonly sourceId: string;
  readonly targetId: string;
  readonly amount: number;
  readonly bipolar?: boolean;
  readonly stereo?: boolean;
  readonly enabled?: boolean;
  readonly power?: number;
  readonly aux?: string | null;
  readonly auxAmount?: number;
}

/** Live route preview payload emitted during drag hover audition. */
export interface ModulationPreviewPayload {
  readonly sourceId: string;
  readonly targetId: string;
  readonly amount: number;
  readonly bipolar: boolean;
}

/** Stored preview state passed to `revertPreview`. */
export interface ModulationActivePreview {
  readonly targetId: string;
  readonly amount: number;
  readonly bipolar: boolean;
  readonly isNew: boolean;
  readonly prevAmount: number;
  readonly prevEnabled: boolean;
}

/** Adapter contract connecting `createModulationSession` to any DSP or store backend. */
export interface ModulationSessionAdapter {
  readonly getSources?: () => readonly ModulationSourceDescriptor[];
  readonly getTargets?: () => readonly ModulationTargetDescriptor[];
  readonly getRoutes?: () => readonly ModulationRouteDescriptor[];
  readonly getTargetNorm?: (targetId: string) => number;
  readonly getTargetValue?: (targetId: string) => number;
  readonly isSourceBipolar?: (sourceId: string) => boolean;
  readonly canConnect?: (sourceId: string, targetId: string) => boolean;
  readonly previewRoute?: (route: ModulationPreviewPayload) => void;
  readonly revertPreview?: (sourceId: string, preview: ModulationActivePreview) => void;
  readonly commitPreview?: (route: ModulationPreviewPayload) => void;
  readonly connectAux?: (auxSourceId: string, targetRoute: ModulationRouteDescriptor) => void;
  readonly clearAux?: (sourceId: string, targetId: string) => void;
  readonly setRouteDepth?: (sourceId: string, targetId: string, amount: number) => void;
  readonly updateRoute?: (
    sourceId: string,
    targetId: string,
    patch: Partial<ModulationRouteDescriptor>,
  ) => void;
  readonly toggleRouteBypass?: (sourceId: string, targetId: string) => void;
  readonly removeRoute?: (sourceId: string, targetId: string) => void;
  readonly clearTarget?: (targetId: string) => void;
  readonly resetControl?: (targetId: string) => void;
}

/** Options accepted by `createModulationSession`. */
export interface ModulationSessionOptions extends ModulationSessionAdapter {
  readonly adapter?: ModulationSessionAdapter;
  readonly dragThreshold?: number;
  readonly hoverCloseDelayMs?: number;
  readonly window?: Window & typeof globalThis;
}

/** Options for `session.attachSource(...)`. */
export interface AttachModSourceOptions {
  readonly dragThreshold?: number;
  readonly toggleSelectOnClick?: boolean;
  readonly onClick?: (event: MouseEvent) => boolean | void;
}

/** Active drag snapshot inside `ModulationSessionSnapshot`. */
export interface ModulationDragState {
  readonly sourceId: string;
  readonly startX: number;
  readonly startY: number;
  readonly x: number;
  readonly y: number;
  readonly active: boolean;
  readonly hoverTargetId: string | null;
  readonly hoverAuxRoute: ModulationRouteDescriptor | null;
  readonly preview: ModulationActivePreview | null;
}

/** Active pie-scrubbing state inside `ModulationSessionSnapshot`. */
export interface ModulationScrubbingRoute {
  readonly sourceId: string;
  readonly targetId: string;
  readonly amount: number;
  readonly clientX?: number;
  readonly clientY?: number;
}

/** Immutable snapshot emitted to subscribers of `createModulationSession`. */
export interface ModulationSessionSnapshot {
  readonly selectedSourceId: string | null;
  readonly hoveredTargetId: string | null;
  readonly hoveredPieRoute: { readonly sourceId: string; readonly targetId: string } | null;
  readonly scrubbingRoute: ModulationScrubbingRoute | null;
  readonly drag: ModulationDragState | null;
}

/** Registered target entry returned by `getTargetEntry` / `getAllTargets`. */
export interface ModulationTargetEntry {
  readonly el: HTMLElement;
  readonly targetId: string;
  readonly meta: Record<string, unknown>;
}

/** Live headless modulation session handle returned by `createModulationSession`. */
export interface ModulationSession {
  readonly adapter: ModulationSessionAdapter;
  subscribe(listener: (snapshot: ModulationSessionSnapshot) => void): () => void;
  getSnapshot(): ModulationSessionSnapshot;
  attachSource(el: HTMLElement, sourceId: string, opts?: AttachModSourceOptions): () => void;
  attachTarget(el: HTMLElement, targetId: string, meta?: Record<string, unknown>): () => void;
  attachAuxTarget(el: HTMLElement, route: ModulationRouteDescriptor): () => void;
  attachTabSwitch(el: HTMLElement, onActivate: () => void, delayMs?: number): () => void;
  getTargetEntry(targetId: string): ModulationTargetEntry | null;
  getAllTargets(): ModulationTargetEntry[];
  getSourceElements(sourceId: string): HTMLElement[];
  setSelectedSource(sourceId: string | null): void;
  setHoveredPie(route: { readonly sourceId: string; readonly targetId: string } | null): void;
  setScrubbingRoute(info: ModulationScrubbingRoute | null): void;
  keepHoverOpen(): void;
  releaseHover(delayMs?: number): void;
  cancelDrag(): void;
  notifyRoutesChanged(): void;
  destroy(): void;
}

/** Create a headless DOM-agnostic modulation patching state machine. */
export function createModulationSession(options?: ModulationSessionOptions): ModulationSession;
