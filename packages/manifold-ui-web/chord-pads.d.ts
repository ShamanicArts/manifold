export declare const NOTE_NAMES: readonly string[];

export interface ScaleDefinition {
  readonly label: string;
  readonly intervals: readonly number[];
}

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

export type ChordSetKey = 'dub9' | 'sevenths' | 'elevenths' | 'triads' | 'sus' | 'power';

export declare const MUSIC_SCALES: Readonly<Record<ScaleKey, ScaleDefinition>>;
export declare const CHORD_SETS: Readonly<
  Record<
    ChordSetKey,
    { readonly label: string; readonly tag: string; readonly degrees: readonly number[] }
  >
>;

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

export declare function parseRootNote(root: number | string): number;
export declare function buildScaleChordPads(options?: {
  root?: number | string;
  scale?: ScaleKey;
  chordSet?: ChordSetKey;
  octave?: number;
}): ChordPadDescriptor[];
export declare function mountChordPads(element: HTMLElement, spec?: ChordPadsSpec): ChordPadsHandle;
export declare function mountPerformanceDeck(
  element: HTMLElement,
  spec?: PerformanceDeckSpec,
): PerformanceDeckHandle;
