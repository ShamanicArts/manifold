/**
 * Host-synchronized parameter gesture lifecycle (`begin`, `value`, `end`) controller.
 * @module
 */

import type { LiveProjectRuntime, LiveRequest, LiveSnapshot } from '../live-project.js';
/** Constant `PARAMETER_GESTURE` defining parameter gesture for Manifold. */
export declare const PARAMETER_GESTURE: unique symbol;
/** Create a new Parameter Gesture instance. */
export function createParameterGesture(
  runtime: Pick<LiveProjectRuntime, 'snapshot' | 'subscribe'> &
    Partial<Pick<LiveProjectRuntime, 'presentation' | 'frame'>>,
  request: (command: LiveRequest) => Promise<unknown>,
  onError?: (error: unknown) => void,
  options?: { undo?: boolean },
): {
  readonly [PARAMETER_GESTURE]: true;
  set(
    path: string,
    value: number,
    origin?: string,
    operation?: 'parameter.set' | 'control.set',
  ): Promise<unknown>;
  setBatch(
    edits: { path: string; value: number }[],
    origin?: string,
    operation?: 'parameter.set' | 'control.set',
  ): Promise<unknown>;
  present<T extends LiveSnapshot>(state: T): T;
  snapshot(): LiveSnapshot;
  presentation(base?: LiveSnapshot): ReturnType<LiveProjectRuntime['presentation']>;
  subscribe(listener: (state: LiveSnapshot) => void): () => void;
  settled(): Promise<void>;
  destroy(): void;
};
