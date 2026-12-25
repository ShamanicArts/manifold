/**
 * Performance and workflow widgets: piano roll, patchbay, preset bar, scale-aware keyboard, and performance deck.
 * @module
 */

/** Type definition for Manifold UI piano roll note. */
export interface PianoRollNote {
  id?: string;
  note: number;
  start: number;
  duration: number;
  velocity?: number;
}

/** Contract specification for Piano Roll. */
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

/** Live control handle for Piano Roll. */
export interface PianoRollHandle {
  setNotes(notes: readonly PianoRollNote[]): void;
  getNotes(): PianoRollNote[];
  setPlayhead(beat: number): void;
  setSnap(subdivisions: number): void;
  paint(): void;
  destroy(): void;
}

/** Type definition for Manifold UI patchbay jack. */
export interface PatchbayJack {
  id: string;
  label?: string;
  group?: string;
  direction: 'out' | 'in';
  signal?: 'audio' | 'cv' | 'gate' | 'clock';
  x?: number;
  y?: number;
}

/** Type definition for Manifold UI patchbay connection. */
export interface PatchbayConnection {
  from: string;
  to: string;
  colour?: string;
}

/** Contract specification for Patchbay. */
export interface PatchbaySpec {
  /** Optional separate container for source and destination pickers. */
  editor?: HTMLElement;
  title?: string;
  width?: number;
  height?: number;
  jacks?: readonly PatchbayJack[];
  connections?: readonly PatchbayConnection[];
  onChange?: (connections: PatchbayConnection[]) => void;
}

/** Live control handle for Patchbay. */
export interface PatchbayHandle {
  setConnections(connections: readonly PatchbayConnection[]): void;
  getConnections(): PatchbayConnection[];
  setSignalLevels(levels: Record<string, number>): void;
  paint(): void;
  destroy(): void;
}

/** Type definition for Manifold UI preset item. */
export interface PresetItem {
  id: string;
  name?: string;
  category?: string;
  author?: string;
}

/** Contract specification for Preset Bar. */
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

/** Live control handle for Preset Bar. */
export interface PresetBarHandle {
  setPresets(presets: readonly PresetItem[]): void;
  setActivePreset(id: string): void;
  setDirty(dirty: boolean): void;
  setSlot(slot: 'A' | 'B'): void;
  setHistoryState(state: { canUndo?: boolean; canRedo?: boolean }): void;
  destroy(): void;
}

import type { ManifoldTheme, ThemeId } from './theme.js';

/** Option entry accepted by `mountThemeSwitcher`. */
export interface ThemeSwitcherEntry {
  id: ThemeId;
  name?: string;
  category?: string;
  mode?: 'dark' | 'light';
}

/** Contract specification for Theme Switcher. */
export interface ThemeSwitcherSpec {
  target?: HTMLElement | null;
  themes?: ReadonlyArray<ThemeId | ThemeSwitcherEntry>;
  label?: string;
  onChange?: (themeId: ThemeId, theme: ManifoldTheme) => void;
}

/** Live control handle for Theme Switcher. */
export interface ThemeSwitcherHandle {
  readonly element: HTMLElement;
  getThemeId(): ThemeId;
  getThemeLabel(): string;
  setTheme(id: ThemeId): ManifoldTheme;
  setThemes(themes: ReadonlyArray<ThemeId | ThemeSwitcherEntry>): void;
  open(): void;
  close(): void;
  destroy(): void;
}

/** Mount a Manifold Piano Roll widget into a DOM container. */
export function mountPianoRoll(element: HTMLElement, spec?: PianoRollSpec): PianoRollHandle;
/** Mount a Manifold Patchbay widget into a DOM container. */
export function mountPatchbay(element: HTMLElement, spec?: PatchbaySpec): PatchbayHandle;
/** Mount a Manifold Preset Bar widget into a DOM container. */
export function mountPresetBar(element: HTMLElement, spec?: PresetBarSpec): PresetBarHandle;
/** Mount a live-synced Manifold Theme Switcher into a DOM container. */
export function mountThemeSwitcher(
  element: HTMLElement,
  spec?: ThemeSwitcherSpec,
): ThemeSwitcherHandle;
