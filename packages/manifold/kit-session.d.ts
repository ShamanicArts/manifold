import type { BrowserDeviceHost } from './device-browser.js';

type Values = Readonly<Record<string, number>>;
type Options = { expectedRevision?: number };

export interface KitPattern {
  readonly kit: Values;
  readonly rhythm: Values;
}
export interface KitState extends KitPattern {
  readonly pattern: string;
  readonly revision: number;
}
export interface KitMovement {
  readonly targets: Values;
  /** Absolute displacement from the captured starting values, in [-1, 1]. */
  move(offset: number): Promise<KitState>;
}
export interface KitSession {
  /** Null until the first full launch has been acknowledged. */
  readonly state: KitState | null;
  launch(name: string, options?: Options & { carryKit?: boolean }): Promise<KitState>;
  reloadKit(options?: Options): Promise<KitState>;
  editKit(changes: Values, options?: Options): Promise<KitState>;
  /** An in-memory checkpoint valid only in this session. */
  checkpoint(options?: Options): Promise<KitState>;
  restore(
    checkpoint: KitState,
    options?: Options & { section?: 'kit' | 'rhythm' | 'both' },
  ): Promise<KitState>;
  /** Signed scales in control-range units. Use move(0) to return to the start. */
  beginMove(amounts: Values, options?: Options): Promise<KitMovement>;
}

/** Exclusive control writer for a prepared browser host. Pattern launches and
 * recalls apply one group of control values each, with no transport or DSP reset. */
export function createKitSession(
  host: Pick<BrowserDeviceHost, 'controls' | 'values' | 'setControls'>,
  patterns: Readonly<Record<string, KitPattern>>,
): KitSession;
