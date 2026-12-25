/**
 * Coalesced monotonic parameter gesture commit tracker preventing snap-back on async host acknowledgements.
 * @module
 */

/** Type definition for Manifold UI gesture edit. */
export interface GestureEdit {
  path: string;
  value: number;
  origin?: unknown;
  pointerId?: number;
}

/** Type definition for Manifold UI committed gesture edit. */
export interface CommittedGestureEdit {
  path: string;
  value: number;
  from: number;
}

/** Optional per-move metadata for attributing edits to a pointer gesture. */
export interface GestureMoveOptions {
  pointerId?: number;
}

/** Configuration options for Gesture Commits. */
export interface GestureCommitsOptions {
  valueOf(path: string): number | undefined;
  commit(edits: CommittedGestureEdit[], origin: unknown): void;
  onCancel?(edits: CommittedGestureEdit[], origin: unknown): void;
  target?: EventTarget | null;
  rest?: number;
}

/** Live control handle for Gesture Commits. */
export interface GestureCommitsHandle {
  move(edits: GestureEdit[], origin?: unknown, options?: GestureMoveOptions): void;
  dispose(): void;
}

/** Create a new Gesture Commits instance. */
export function createGestureCommits(options: GestureCommitsOptions): GestureCommitsHandle;
