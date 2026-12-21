export interface SampleSlicerSpec {
  title?: string;
  width?: number;
  height?: number;
  samples?: Float32Array | readonly number[];
  markers?: readonly number[];
  selectedSlice?: number;
  playhead?: number;
  baseNote?: number;
  onChange?: (state: { markers: number[]; selectedSlice: number }) => void;
  onTriggerSlice?: (slice: { index: number; note: number; start: number; end: number }) => void;
}

export interface SampleSlicerHandle {
  setSamples(samples: Float32Array | readonly number[]): void;
  setMarkers(markers: readonly number[]): void;
  getMarkers(): number[];
  setPlayhead(norm: number): void;
  setSelectedSlice(index: number): void;
  paint(): void;
  destroy(): void;
}

export interface KeyzoneItem {
  id?: string;
  name?: string;
  lowKey: number;
  highKey: number;
  rootKey?: number;
  lowVel?: number;
  highVel?: number;
  palette?: string;
}

export interface KeyzoneMapSpec {
  title?: string;
  width?: number;
  height?: number;
  lowKey?: number;
  highKey?: number;
  zones?: readonly KeyzoneItem[];
  selectedId?: string;
  onChange?: (zones: KeyzoneItem[]) => void;
  onSelect?: (zone: KeyzoneItem) => void;
}

export interface KeyzoneMapHandle {
  setZones(zones: readonly KeyzoneItem[]): void;
  getZones(): KeyzoneItem[];
  setActiveHit(hit: { note: number; velocity: number } | null): void;
  paint(): void;
  destroy(): void;
}

export interface DrumPadSpec {
  id?: string;
  name?: string;
  note?: number;
  palette?: string;
  choke?: string;
  muted?: boolean;
  solo?: boolean;
}

export interface DrumRackSpec {
  width?: number;
  height?: number;
  cols?: number;
  rows?: number;
  pads?: readonly DrumPadSpec[];
  selected?: number;
  onTrigger?: (event: { index: number; pad: DrumPadSpec; note: number; velocity: number }) => void;
  onChange?: (pads: DrumPadSpec[]) => void;
}

export interface DrumRackHandle {
  triggerPad(index: number, velocity?: number): void;
  getPads(): DrumPadSpec[];
  paint(): void;
  destroy(): void;
}

export function mountSampleSlicer(
  element: HTMLElement,
  spec?: SampleSlicerSpec,
): SampleSlicerHandle;
export function mountKeyzoneMap(element: HTMLElement, spec?: KeyzoneMapSpec): KeyzoneMapHandle;
export function mountDrumRack(element: HTMLElement, spec?: DrumRackSpec): DrumRackHandle;
