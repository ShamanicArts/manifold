import type { ScaleKey } from './chord-pads.js';

/** Type definition for Manifold UI keyboard scale mode. */
export type KeyboardScaleMode = 'off' | 'highlight' | 'fold';

/** Contract specification for Keyboard Component. */
export interface KeyboardComponentSpec {
  id?: string;
  firstNote?: number;
  noteCount?: number;
  globalKeys?: boolean;
  showToolbar?: boolean;
  compact?: boolean;
  root?: number | string;
  scale?: 'chromatic' | ScaleKey;
  scaleMode?: KeyboardScaleMode;
  onOctaveChange?: (firstNote: number) => void;
  player?: {
    sendMidi(input: string, event: { type: string; note?: number; velocity?: number }): unknown;
  };
}

/** Live control handle for Keyboard. */
export interface KeyboardHandle {
  sync(notes?: number[]): void;
  setFirstNote(firstNote: number): number;
  getFirstNote(): number;
  setOctave(octave: number): number;
  shiftOctave(delta: number): number;
  setScale(next?: {
    root?: number | string;
    scale?: 'chromatic' | ScaleKey;
    scaleMode?: KeyboardScaleMode;
  }): void;
  destroy(): void;
}

/** Mount a Manifold Keyboard widget into a DOM container. */
export declare function mountKeyboard(
  element: HTMLElement,
  component?: KeyboardComponentSpec,
  requestOrPlayer?:
    | ((payload: unknown) => unknown)
    | {
        sendMidi(input: string, event: { type: string; note?: number; velocity?: number }): unknown;
      },
  onError?: (error: unknown) => void,
): KeyboardHandle;
