/**
 * Pure-DOM + inline-SVG rotary knob renderer for Manifold's built-in variants.
 * @module
 */

import type { KnobDrawState } from './control-styles.js';

export type BuiltInKnobVariant = 'default' | 'bevel-cap' | 'arc-pill' | 'mini-arc' | 'hero-ring';

export type BuiltInKnobSvgState = Partial<KnobDrawState> & {
  readonly palette?: string | null;
  readonly paletteKey?: string | null;
};

export interface BuiltInKnobSvgHandle {
  update(state: BuiltInKnobSvgState): void;
  destroy(): void;
}

export declare const BUILT_IN_KNOB_VARIANTS: ReadonlySet<BuiltInKnobVariant>;

export function mountBuiltInKnobSvg(
  host: HTMLElement,
  initialState: BuiltInKnobSvgState,
): BuiltInKnobSvgHandle;
