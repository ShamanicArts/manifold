export interface FaderSpec {
  readonly label?: string;
  readonly value?: number;
  readonly minDb?: number;
  readonly maxDb?: number;
  readonly levelL?: number;
  readonly levelR?: number;
  readonly showMeter?: boolean;
  readonly palette?: string;
  readonly height?: number;
  readonly onChange?: (db: number) => void;
}

export interface FaderHandle {
  readonly element: HTMLElement;
  paint(): void;
  getValue(): number;
  setValue(db: number, emit?: boolean): void;
  setLevel(left: number, right?: number): void;
  onChange(cb: (db: number) => void): void;
  destroy(): void;
}

export function dbToFaderNorm(db: number, minDb?: number, maxDb?: number): number;
export function faderNormToDb(norm: number, minDb?: number, maxDb?: number): number;
export function mountFader(element: HTMLElement, spec?: FaderSpec): FaderHandle;

export interface SpatialSource {
  readonly id?: string;
  readonly label?: string;
  readonly x: number;
  readonly y: number;
  readonly spread?: number;
  readonly palette?: string;
}

export interface SpatialPannerSpec {
  readonly roomName?: string;
  readonly roomSize?: number;
  readonly damping?: number;
  readonly sources?: readonly SpatialSource[];
  readonly height?: number;
  readonly onChange?: (index: number, source: SpatialSource, allSources: SpatialSource[]) => void;
}

export interface SpatialPannerHandle {
  readonly element: HTMLElement;
  paint(): void;
  getSources(): SpatialSource[];
  setSource(index: number, patch: Partial<SpatialSource>): void;
  setRoom(patch: { name?: string; size?: number; damping?: number }): void;
  onChange(cb: (index: number, source: SpatialSource, allSources: SpatialSource[]) => void): void;
  destroy(): void;
}

export function mountSpatialPanner(
  element: HTMLElement,
  spec?: SpatialPannerSpec,
): SpatialPannerHandle;
