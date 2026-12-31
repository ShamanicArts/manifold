/**
 * Non-knob parameter controls (`mountValueCell`, `mountStepSelector`, `mountReadoutField`)
 * for `@shamanicarts/manifold/ui`.
 * @module
 */

import type { ModulationSession } from './mod-session.js';
import type { ModulationColourOption, ModulationInput } from './modulation-visuals.js';
import type { WheelMode } from './wheel-control.js';

/** Gesture end metadata emitted at the close of a pointer, keyboard, or inline-edit gesture. */
export interface ParameterGestureEndInfo {
  readonly committed: boolean;
  readonly cancelled: boolean;
  readonly changed: boolean;
  readonly from: number;
}

/** Optional external parameter gesture adapter (compatible with `createParameterGesture()`). */
export interface ParameterGestureAdapter {
  beginDrag?(pathOrValue: string | number, value?: number): void;
  start?(pathOrValue: string | number, value?: number): void;
  begin?(pathOrValue: string | number, value?: number): void;
  set?(path: string, value: number): unknown;
  change?(value: number): void;
  commit?(value: number, info?: { readonly path?: string | null; readonly from: number }): void;
  end?(pathOrValue: string | number, info?: ParameterGestureEndInfo): void;
}

/** Optional colour or normalization options accepted by `setModRange`. */
export type ValueControlModRangeOption =
  | ModulationColourOption
  | { readonly colour?: string; readonly color?: string; readonly normalized?: boolean };

/** Shared numeric parameter control options for `mountValueCell` and `mountReadoutField`. */
export interface NumericControlBaseSpec {
  readonly label?: string;
  readonly ariaLabel?: string;
  readonly min?: number;
  readonly max?: number;
  readonly step?: number;
  readonly value?: number;
  readonly defaultValue?: number;
  readonly scale?: 'linear' | 'log' | 'exp';
  readonly unit?: string;
  readonly signed?: boolean;
  readonly editable?: boolean;
  readonly dblClickMode?: 'edit' | 'reset';
  readonly dragSensitivity?: number;
  readonly wheel?: WheelMode;
  readonly disabled?: boolean;
  readonly surface?: string;
  readonly palette?: string;
  readonly colour?: string;
  readonly color?: string;
  readonly accent?: string;
  readonly format?: (value: number) => string;
  readonly parse?: (text: string) => number;
  readonly path?: string;
  readonly paramPath?: string;
  readonly gesture?: ParameterGestureAdapter;
  readonly parameterGesture?: ParameterGestureAdapter;
  readonly onGestureStart?: (value: number) => void;
  readonly onDragStart?: (value: number) => void;
  readonly onBegin?: (value: number) => void;
  readonly onChange?: (value: number) => void;
  readonly onCommit?: (value: number) => void;
  readonly onGestureEnd?: (value: number, info: ParameterGestureEndInfo) => void;
  readonly onDragEnd?: (value: number, info: ParameterGestureEndInfo) => void;
  readonly onEnd?: (value: number, info: ParameterGestureEndInfo) => void;
}

/** Shared PC-017 modulation target options for `mountValueCell` and `mountReadoutField`. */
export interface ModulationTargetControlSpec {
  readonly modSession?: ModulationSession | null;
  readonly targetId?: string | null;
  readonly modDepth?: ModulationInput;
  readonly modColour?: string;
  readonly modColor?: string;
  readonly modRange?: readonly [number, number] | null;
  readonly modRangeColour?: string;
  readonly modRangeColor?: string;
  readonly effectiveValue?: number | null;
}

/** Contract specification for `mountValueCell`. */
export interface ValueCellSpec extends NumericControlBaseSpec, ModulationTargetControlSpec {
  readonly onMount?: (handle: ValueCellHandle) => void;
}

/** Live control handle returned by `mountValueCell`. */
export interface ValueCellHandle {
  readonly element: HTMLElement;
  getValue(): number;
  setValue(next: number, emit?: boolean): void;
  setDisabled(disabled: boolean): void;
  setModRange(
    lo: number | null | undefined,
    hi?: number | null,
    colour?: ValueControlModRangeOption,
  ): void;
  setEffectiveValue(value: number | null | undefined, colour?: string | null): void;
  setModulationRange(
    minNorm: number | null | undefined,
    maxNorm?: number | null,
    colour?: ModulationColourOption,
  ): void;
  setModulation(input: ModulationInput, colour?: string | null): void;
  destroy(): void;
}

/** Mount a rounded numeric value cell with label lip, vertical drag, inline edit, and modulation bar. */
export function mountValueCell(el: HTMLElement, opts?: ValueCellSpec): ValueCellHandle;

/** Choice object accepted by `mountStepSelector`. */
export interface StepSelectorChoiceObject {
  readonly value: string | number;
  readonly label?: string;
  readonly disabled?: boolean;
}

/** Choice entry accepted by `mountStepSelector`. */
export type StepSelectorChoice = string | number | StepSelectorChoiceObject;

/** Normalized choice record delivered to `mountStepSelector` callbacks. */
export interface NormalizedStepSelectorChoice {
  readonly value: string | number;
  readonly label: string;
  readonly disabled: boolean;
}

/** Contract specification for `mountStepSelector`. */
export interface StepSelectorSpec {
  readonly choices?: readonly StepSelectorChoice[];
  readonly options?: readonly StepSelectorChoice[];
  readonly value?: string | number;
  readonly label?: string;
  readonly ariaLabel?: string;
  readonly disabled?: boolean;
  readonly wrap?: boolean;
  readonly wheel?: WheelMode;
  readonly surface?: string;
  readonly palette?: string;
  readonly colour?: string;
  readonly color?: string;
  readonly accent?: string;
  readonly overlayHost?: HTMLElement | null;
  readonly onChange?: (
    value: string | number,
    index: number,
    choice: NormalizedStepSelectorChoice,
  ) => void;
  readonly onCommit?: (
    value: string | number,
    index: number,
    choice: NormalizedStepSelectorChoice,
  ) => void;
  readonly onMount?: (handle: StepSelectorHandle) => void;
}

/** Live control handle returned by `mountStepSelector`. */
export interface StepSelectorHandle {
  readonly element: HTMLElement;
  getValue(): string | number | undefined;
  setValue(next: string | number, emit?: boolean): void;
  setChoices(choices: readonly StepSelectorChoice[], value?: string | number): void;
  setDisabled(disabled: boolean): void;
  open(): void;
  close(): void;
  destroy(): void;
}

/** Mount a compact `‹ Choice ›` inline stepper with a themed viewport-clamped floating dropdown. */
export function mountStepSelector(el: HTMLElement, opts?: StepSelectorSpec): StepSelectorHandle;

/** Secondary unit configuration for dual-unit `mountReadoutField` (e.g. `CENT` alongside `SEMI`). */
export type ReadoutFieldSecondarySpec = Omit<
  NumericControlBaseSpec,
  'disabled' | 'surface' | 'palette' | 'colour' | 'color' | 'accent'
>;

/** Contract specification for `mountReadoutField`. */
export interface ReadoutFieldSpec extends NumericControlBaseSpec, ModulationTargetControlSpec {
  readonly groupLabel?: string;
  readonly secondary?: ReadoutFieldSecondarySpec | null;
  readonly onMount?: (handle: ReadoutFieldHandle) => void;
}

/** Live control handle returned by `mountReadoutField`. */
export interface ReadoutFieldHandle {
  readonly element: HTMLElement;
  getValue(): number;
  setValue(next: number, emit?: boolean): void;
  getSecondaryValue(): number | undefined;
  setSecondaryValue(next: number, emit?: boolean): void;
  setModRange(
    lo: number | null | undefined,
    hi?: number | null,
    colour?: ValueControlModRangeOption,
  ): void;
  setEffectiveValue(value: number | null | undefined, colour?: string | null): void;
  setModulationRange(
    minNorm: number | null | undefined,
    maxNorm?: number | null,
    colour?: ModulationColourOption,
  ): void;
  setModulation(input: ModulationInput, colour?: string | null): void;
  setDisabled(disabled: boolean): void;
  destroy(): void;
}

/** Mount a large typographic numeric readout field with optional dual-unit pair mode and modulation bar. */
export function mountReadoutField(el: HTMLElement, opts?: ReadoutFieldSpec): ReadoutFieldHandle;
