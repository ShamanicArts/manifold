/**
 * Sampler studio widgets: sample slicer, keyzone map, and drum rack pads.
 * @module
 */

/** Contract specification for Sample Slicer. */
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

/** Live control handle for Sample Slicer. */
export interface SampleSlicerHandle {
  setSamples(samples: Float32Array | readonly number[]): void;
  setMarkers(markers: readonly number[]): void;
  getMarkers(): number[];
  setPlayhead(norm: number): void;
  setSelectedSlice(index: number): void;
  paint(): void;
  destroy(): void;
}

/** Type definition for Manifold UI keyzone item. */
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

/** Contract specification for Keyzone Map. */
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

/** Live control handle for Keyzone Map. */
export interface KeyzoneMapHandle {
  setZones(zones: readonly KeyzoneItem[]): void;
  getZones(): KeyzoneItem[];
  setActiveHit(hit: { note: number; velocity: number } | null): void;
  paint(): void;
  destroy(): void;
}

/** Contract specification for Drum Pad. */
export interface DrumPadSpec {
  id?: string;
  name?: string;
  note?: number;
  palette?: string;
  choke?: string;
  muted?: boolean;
  solo?: boolean;
}

/** Contract specification for Drum Rack. */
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

/** Live control handle for Drum Rack. */
export interface DrumRackHandle {
  triggerPad(index: number, velocity?: number): void;
  getPads(): DrumPadSpec[];
  paint(): void;
  destroy(): void;
}

/** Mount a Manifold Sample Slicer widget into a DOM container. */
export function mountSampleSlicer(
  element: HTMLElement,
  spec?: SampleSlicerSpec,
): SampleSlicerHandle;
/** Mount a Manifold Keyzone Map widget into a DOM container. */
export function mountKeyzoneMap(element: HTMLElement, spec?: KeyzoneMapSpec): KeyzoneMapHandle;
/** Mount a Manifold Drum Rack widget into a DOM container. */
export function mountDrumRack(element: HTMLElement, spec?: DrumRackSpec): DrumRackHandle;
