export interface GestureEdit {
  path: string;
  value: number;
  origin?: unknown;
}

export interface CommittedGestureEdit {
  path: string;
  value: number;
  from: number;
}

export interface GestureCommitsOptions {
  valueOf(path: string): number | undefined;
  commit(edits: CommittedGestureEdit[], origin: unknown): void;
  target?: EventTarget | null;
  rest?: number;
}

export interface GestureCommitsHandle {
  move(edits: GestureEdit[], origin?: unknown): void;
  dispose(): void;
}

export function createGestureCommits(options: GestureCommitsOptions): GestureCommitsHandle;
