/**
 * Playable harmonic chord pad deck widget with scale-aware voicing and velocity response.
 * @module
 */

/** Constant `NOTE_NAMES` defining note names for Manifold. */
export declare const NOTE_NAMES: readonly string[];

/** Contract specification for Scale. */
export interface ScaleDefinition {
  readonly label: string;
  readonly intervals: readonly number[];
}

/** Type definition for Manifold UI scale key. */
export type ScaleKey =
  | 'minor'
  | 'dorian'
  | 'phrygian'
  | 'harmonicMinor'
  | 'melodicMinor'
  | 'major'
  | 'lydian'
  | 'mixolydian'
  | 'minorPentatonic'
  | 'hirajoshi';

/** Type definition for Manifold UI chord set key. */
export type ChordSetKey = 'dub9' | 'sevenths' | 'elevenths' | 'triads' | 'sus' | 'power';

/** Constant `MUSIC_SCALES` defining music scales for Manifold. */
export declare const MUSIC_SCALES: Readonly<Record<ScaleKey, ScaleDefinition>>;
/** Constant `CHORD_SETS` defining chord sets for Manifold. */
export declare const CHORD_SETS: Readonly<
  Record<
    ChordSetKey,
    { readonly label: string; readonly tag: string; readonly degrees: readonly number[] }
  >
>;

/** Contract specification for Chord Pad. */
export interface ChordPadDescriptor {
  index: number;
  roman: string;
  name: string;
  notes: number[];
  noteNames: string[];
  tag: string;
  key: string;
  palette: string;
}

/** Contract specification for Chord Pads. */
export interface ChordPadsSpec {
  root?: number | string;
  scale?: ScaleKey;
  chordSet?: ChordSetKey;
  octave?: number;
  velocity?: number;
  globalKeys?: boolean;
  showToolbar?: boolean;
  player?: {
    sendMidi(
      input: string,
      event: { type: string; note?: number; velocity?: number },
    ): Promise<unknown> | unknown;
  };
  request?: (payload: unknown) => unknown;
  onNoteOn?: (note: number, velocity: number) => unknown;
  onNoteOff?: (note: number) => unknown;
  onChordOn?: (pad: ChordPadDescriptor, notes: number[]) => void;
  onChordOff?: (pad: ChordPadDescriptor, notes: number[]) => void;
  onScaleChange?: (state: {
    root: number;
    scale: ScaleKey;
    chordSet: ChordSetKey;
    octave: number;
  }) => void;
}

/** Live control handle for Chord Pads. */
export interface ChordPadsHandle {
  setScale(next?: {
    root?: number | string;
    scale?: ScaleKey;
    chordSet?: ChordSetKey;
    octave?: number;
  }): void;
  getPads(): ChordPadDescriptor[];
  releaseAll(): void;
  destroy(): void;
}

/** Contract specification for Performance Deck. */
export interface PerformanceDeckSpec extends ChordPadsSpec {
  id?: string;
  title?: string;
  mode?: 'keyboard' | 'pads';
  firstNote?: number;
  noteCount?: number;
  scaleMode?: 'off' | 'highlight' | 'fold';
  onModeChange?: (mode: 'keyboard' | 'pads') => void;
  onPanic?: () => void;
}

/** Live control handle for Performance Deck. */
export interface PerformanceDeckHandle {
  setMode(mode: 'keyboard' | 'pads'): void;
  setScale(next?: {
    root?: number | string;
    scale?: ScaleKey;
    chordSet?: ChordSetKey;
    octave?: number;
    scaleMode?: 'off' | 'highlight' | 'fold';
  }): void;
  sync(notes?: number[]): void;
  releaseAll(): void;
  destroy(): void;
}

/** Manifold UI helper function `parseRootNote` (parse root note). */
export declare function parseRootNote(root: number | string): number;
/** Manifold UI helper function `buildScaleChordPads` (build scale chord pads). */
export declare function buildScaleChordPads(options?: {
  root?: number | string;
  scale?: ScaleKey;
  chordSet?: ChordSetKey;
  octave?: number;
}): ChordPadDescriptor[];
/** Mount a Manifold Chord Pads widget into a DOM container. */
export declare function mountChordPads(element: HTMLElement, spec?: ChordPadsSpec): ChordPadsHandle;
/** Mount a Manifold Performance Deck widget into a DOM container. */
export declare function mountPerformanceDeck(
  element: HTMLElement,
  spec?: PerformanceDeckSpec,
): PerformanceDeckHandle;
