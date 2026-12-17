import type { ScaleKey } from './chord-pads.js';

export type KeyboardScaleMode = 'off' | 'highlight' | 'fold';

export interface KeyboardComponentSpec {
  id?: string;
  firstNote?: number;
  noteCount?: number;
  globalKeys?: boolean;
  root?: number | string;
  scale?: 'chromatic' | ScaleKey;
  scaleMode?: KeyboardScaleMode;
  player?: {
    sendMidi(input: string, event: { type: string; note?: number; velocity?: number }): unknown;
  };
}

export interface KeyboardHandle {
  sync(notes?: number[]): void;
  setScale(next?: {
    root?: number | string;
    scale?: 'chromatic' | ScaleKey;
    scaleMode?: KeyboardScaleMode;
  }): void;
  destroy(): void;
}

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
