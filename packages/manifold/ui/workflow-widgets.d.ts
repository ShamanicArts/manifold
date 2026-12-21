export interface PianoRollNote {
  id?: string;
  note: number;
  start: number;
  duration: number;
  velocity?: number;
}

export interface PianoRollSpec {
  width?: number;
  height?: number;
  bars?: number;
  beatsPerBar?: number;
  subdivisions?: number;
  lowNote?: number;
  highNote?: number;
  playhead?: number;
  palette?: string;
  notes?: readonly PianoRollNote[];
  onChange?: (notes: PianoRollNote[]) => void;
  onAudition?: (note: number, velocity: number) => void;
}

export interface PianoRollHandle {
  setNotes(notes: readonly PianoRollNote[]): void;
  getNotes(): PianoRollNote[];
  setPlayhead(beat: number): void;
  setSnap(subdivisions: number): void;
  paint(): void;
  destroy(): void;
}

export interface PatchbayJack {
  id: string;
  label?: string;
  group?: string;
  direction: 'out' | 'in';
  signal?: 'audio' | 'cv' | 'gate' | 'clock';
  x?: number;
  y?: number;
}

export interface PatchbayConnection {
  from: string;
  to: string;
  colour?: string;
}

export interface PatchbaySpec {
  width?: number;
  height?: number;
  jacks?: readonly PatchbayJack[];
  connections?: readonly PatchbayConnection[];
  onChange?: (connections: PatchbayConnection[]) => void;
}

export interface PatchbayHandle {
  setConnections(connections: readonly PatchbayConnection[]): void;
  getConnections(): PatchbayConnection[];
  setSignalLevels(levels: Record<string, number>): void;
  paint(): void;
  destroy(): void;
}

export interface PresetItem {
  id: string;
  name?: string;
  category?: string;
  author?: string;
}

export interface PresetBarSpec {
  presets?: readonly PresetItem[];
  activeId?: string;
  dirty?: boolean;
  slot?: 'A' | 'B';
  canUndo?: boolean;
  canRedo?: boolean;
  onSelect?: (preset: PresetItem) => void;
  onSlotChange?: (slot: 'A' | 'B') => void;
  onCopySlot?: (from: 'A' | 'B', to: 'A' | 'B') => void;
  onUndo?: () => void;
  onRedo?: () => void;
}

export interface PresetBarHandle {
  setPresets(presets: readonly PresetItem[]): void;
  setActivePreset(id: string): void;
  setDirty(dirty: boolean): void;
  setSlot(slot: 'A' | 'B'): void;
  setHistoryState(state: { canUndo?: boolean; canRedo?: boolean }): void;
  destroy(): void;
}

export function mountPianoRoll(element: HTMLElement, spec?: PianoRollSpec): PianoRollHandle;
export function mountPatchbay(element: HTMLElement, spec?: PatchbaySpec): PatchbayHandle;
export function mountPresetBar(element: HTMLElement, spec?: PresetBarSpec): PresetBarHandle;
