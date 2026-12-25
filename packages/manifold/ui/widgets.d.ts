/**
 * Core accessible studio widgets: knobs (270° pots & 360° rotary encoders), looper playhead donuts, toggles, segmented buttons, radios, number boxes, XY pads, meters, tabs, and settings panels.
 * @module
 */

import type { CompactSliderSpec } from './compact-slider.js';
import type { ContextMenuSpec } from './context-menu.js';
import type { KnobRing2Spec, KnobSizeToken, KnobVariant } from './control-styles.js';
import type { DropdownOption, DropdownSpec, DropdownHandle } from './dropdown.js';
import type {
  ModulationColourOption,
  ModulationInput,
  StereoModulationInput,
} from './modulation-visuals.js';
import type { PalettePair } from './theme.js';

export { mountCompactSlider } from './compact-slider.js';
export { mountDropdown } from './dropdown.js';
export type {
  CompactSliderSpec,
  DropdownOption,
  DropdownSpec,
  DropdownHandle,
  ModulationColourOption,
  ModulationInput,
  StereoModulationInput,
};

/** Constant `MANIFOLD_PALETTE` defining manifold palette for Manifold. */
export const MANIFOLD_PALETTE: Readonly<Record<string, PalettePair>>;

/** Contract specification for Toggle. */
export interface ToggleSpec {
  readonly label?: string;
  readonly onLabel?: string;
  readonly offLabel?: string;
  readonly value?: boolean;
  readonly palette?: string;
  readonly onColour?: string;
  readonly accent?: string;
  readonly toggleStyle?: 'led' | 'switch' | 'fill';
  readonly onChange?: (value: boolean) => void;
}

/** Live control handle for Toggle. */
export interface ToggleHandle {
  readonly element: HTMLElement;
  paint(): void;
  getValue(): boolean;
  setValue(next: boolean, emit?: boolean): void;
  setLabel(next: string): void;
  onChange(cb: (value: boolean) => void): void;
  destroy(): void;
}

/** Mount a Manifold Toggle widget into a DOM container. */
export function mountToggle(element: HTMLElement, spec?: ToggleSpec): ToggleHandle;

/** Contract specification for Segmented. */
export interface SegmentedSpec {
  readonly label?: string;
  readonly options: readonly (string | number | DropdownOption)[];
  readonly value?: string | number;
  readonly selected?: number;
  readonly selectedBg?: string;
  readonly selectedTextColour?: string;
  readonly onChange?: (value: string | number, index: number) => void;
}

/** Live control handle for Segmented. */
export interface SegmentedHandle {
  readonly element: HTMLElement;
  paint(): void;
  getValue(): string | number | undefined;
  getSelected(): number;
  setValue(next: string | number, emit?: boolean): void;
  setSelected(index: number, emit?: boolean): void;
  setOptions(next: readonly (string | number | DropdownOption)[]): void;
  onChange(cb: (value: string | number, index: number) => void): void;
  destroy(): void;
}

/** Mount a Manifold Segmented widget into a DOM container. */
export function mountSegmented(element: HTMLElement, spec?: SegmentedSpec): SegmentedHandle;

/** Contract specification for Radio. */
export interface RadioSpec {
  readonly label?: string;
  readonly options: readonly (string | number | DropdownOption)[];
  readonly value?: string | number;
  readonly selected?: number;
  readonly onChange?: (value: string | number, index: number) => void;
}

/** Live control handle for Radio. */
export interface RadioHandle {
  readonly element: HTMLElement;
  paint(): void;
  getValue(): string | number | undefined;
  getSelected(): number;
  setValue(next: string | number, emit?: boolean): void;
  setSelected(index: number, emit?: boolean): void;
  onChange(cb: (value: string | number, index: number) => void): void;
  destroy(): void;
}

/** Mount a Manifold Radio widget into a DOM container. */
export function mountRadio(element: HTMLElement, spec?: RadioSpec): RadioHandle;

/** Contract specification for Number Box. */
export interface NumberBoxSpec {
  readonly label?: string;
  readonly value?: number;
  readonly min?: number;
  readonly max?: number;
  readonly step?: number;
  readonly unit?: string;
  readonly format?: (value: number) => string;
  readonly onChange?: (value: number) => void;
  readonly contextMenu?:
    | ContextMenuSpec
    | ((event: MouseEvent, handle: KnobHandle) => ContextMenuSpec | null | undefined | false);
  readonly onContextMenu?: (
    event: MouseEvent,
    handle: KnobHandle,
  ) => ContextMenuSpec | null | undefined | void;
}

/** Live control handle for Number Box. */
export interface NumberBoxHandle {
  readonly element: HTMLElement;
  paint(): void;
  getValue(): number;
  setValue(next: number, emit?: boolean): void;
  setLabel(next: string): void;
  onChange(cb: (value: number) => void): void;
  destroy(): void;
}

/** Mount a Manifold Number Box widget into a DOM container. */
export function mountNumberBox(element: HTMLElement, spec?: NumberBoxSpec): NumberBoxHandle;

/** Contract specification for Button. */
export interface ButtonSpec {
  readonly label?: string;
  readonly icon?: string;
  readonly ariaLabel?: string;
  readonly variant?: 'default' | 'primary' | 'accent' | 'danger';
  readonly bg?: string;
  readonly width?: number | string;
  readonly fitContent?: boolean;
  readonly onClick?: () => void;
}

/** Live control handle for Button. */
export interface ButtonHandle {
  readonly element: HTMLElement;
  paint(): void;
  setLabel(next: string): void;
  setIcon(next: string | null): void;
  setBg(next: string | null): void;
  onClick(cb: () => void): void;
  destroy(): void;
}

/** Mount a Manifold Button widget into a DOM container. */
export function mountButton(element: HTMLElement, spec?: ButtonSpec): ButtonHandle;

/** Contract specification for Knob. */
/** Knob travel mode: bounded 270° potentiometer (`'pot'`) or full 360° rotary encoder (`'encoder'`). */
export type KnobMode = 'pot' | 'encoder';

export interface KnobSpec {
  readonly label?: string;
  readonly min?: number;
  readonly max?: number;
  readonly step?: number;
  readonly scale?: 'linear' | 'log';
  readonly value?: number;
  readonly unit?: string;
  readonly palette?: string;
  readonly colour?: string;
  readonly color?: string;
  readonly variant?: KnobVariant;
  /** `'pot'` (default 270° bounded knob) or `'encoder'` (full 360° rotary encoder). */
  readonly mode?: KnobMode;
  /** In `'encoder'` mode, wrap seamlessly past `max` back to `min` (endless 360° turn). */
  readonly wrap?: boolean;
  /** Optional detent tick count rendered around the 360° encoder collar. */
  readonly detents?: number;
  /** Full 360° cap rotations across `[min, max]` in `'encoder'` mode (default `1`). */
  readonly turns?: number;
  /** Optional relative delta callback for rotary encoder turns. */
  readonly onDelta?: (delta: number, value: number) => void;
  readonly size?: KnobSizeToken | number;
  readonly labelPosition?: 'below' | 'above' | 'left' | 'none';
  readonly valuePosition?: 'below' | 'inside' | 'pill' | 'none';
  readonly labelCase?: 'none' | 'upper';
  readonly ring2?: number | KnobRing2Spec | null;
  readonly disabled?: boolean;
  readonly disabledStyle?: 'dim' | 'muted' | 'outline';
  readonly modDepth?: ModulationInput;
  readonly modColour?: string;
  readonly modColor?: string;
  readonly modRange?: readonly [number, number] | null;
  readonly modRangeColour?: string;
  readonly modRangeColor?: string;
  readonly format?: (value: number) => string;
  readonly onChange?: (value: number) => void;
  readonly onGestureStart?: (value: number) => void;
  readonly onGestureEnd?: (value: number) => void;
  readonly contextMenu?:
    | ContextMenuSpec
    | ((event: MouseEvent, handle: KnobHandle) => ContextMenuSpec | null | undefined | false);
  readonly onContextMenu?: (
    event: MouseEvent,
    handle: KnobHandle,
  ) => ContextMenuSpec | null | undefined | void;
}

/** Live control handle for Knob. */
export interface KnobHandle {
  readonly element: HTMLElement;
  paint(): void;
  getValue(): number;
  setValue(next: number, emit?: boolean): void;
  setLabel(next: string): void;
  setRing2(next: number | KnobRing2Spec | null): void;
  setDisabled(next: boolean): void;
  setVariant(next: KnobVariant | null): void;
  setMode(next: KnobMode): void;
  setModulation(depth: ModulationInput, colour?: string | null): void;
  setModulationRange(
    minNorm: number | null | undefined,
    maxNorm?: number | null,
    colour?: ModulationColourOption,
  ): void;
  onChange(cb: (value: number) => void): void;
  destroy(): void;
}

/** Mount a Manifold Knob widget into a DOM container. */
export function mountKnob(element: HTMLElement, spec?: KnobSpec): KnobHandle;

/**
 * Contract specification for Donut — strictly a circular looper playhead & waveform ring.
 * Never use `mountDonut` as a rotary knob or encoder; use `mountKnob(..., { mode: 'encoder' })` instead.
 */
export interface DonutSpec {
  readonly label?: string;
  readonly playhead?: number;
  readonly peaks?: readonly number[];
  readonly palette?: string;
  readonly ringColour?: string;
  readonly colour?: string;
  readonly onSeek?: (playhead: number) => void;
}

/** Live control handle for Donut. */
export interface DonutHandle {
  readonly element: HTMLElement;
  paint(): void;
  getPlayhead(): number;
  setPlayhead(next: number): void;
  setPeaks(next: readonly number[]): void;
  onSeek(cb: (playhead: number) => void): void;
  destroy(): void;
}

/**
 * Mount a circular looper playhead Donut widget into a DOM container.
 * Strictly for looper/transport rings — never a rotary knob or encoder.
 */
export function mountDonut(element: HTMLElement, spec?: DonutSpec): DonutHandle;

/** Contract specification for XY Pad. */
export interface XYPadSpec {
  readonly title?: string;
  readonly xLabel?: string;
  readonly yLabel?: string;
  readonly x?: number;
  readonly y?: number;
  readonly height?: number;
  readonly handleColour?: string;
  readonly onChange?: (x: number, y: number) => void;
}

/** Live control handle for XY Pad. */
export interface XYPadHandle {
  readonly element: HTMLElement;
  paint(): void;
  getValues(): { x: number; y: number };
  setValues(x: number, y: number, emit?: boolean): void;
  onChange(cb: (x: number, y: number) => void): void;
  destroy(): void;
}

/** Mount a Manifold XY Pad widget into a DOM container. */
export function mountXYPad(element: HTMLElement, spec?: XYPadSpec): XYPadHandle;

/** Contract specification for Meter. */
export interface MeterSpec {
  readonly value?: number;
  readonly orientation?: 'horizontal' | 'vertical';
  readonly palette?: string;
  readonly colour?: string;
  readonly color?: string;
  readonly showPeak?: boolean;
  readonly decay?: number;
}

/** Live control handle for Meter. */
export interface MeterHandle {
  readonly element: HTMLElement;
  paint(): void;
  getValue(): number;
  setValue(next: number): void;
  destroy(): void;
}

/** Mount a Manifold Meter widget into a DOM container. */
export function mountMeter(element: HTMLElement, spec?: MeterSpec): MeterHandle;

/** Type definition for Manifold UI settings panel item. */
export type SettingsPanelItem =
  | ({
      readonly key: string;
      readonly type: 'slider';
      readonly span?: 'full';
      readonly palette?: string;
    } & CompactSliderSpec)
  | ({
      readonly key: string;
      readonly type: 'dropdown' | 'select';
      readonly span?: 'full';
    } & DropdownSpec)
  | ({ readonly key: string; readonly type: 'segmented'; readonly span?: 'full' } & SegmentedSpec)
  | ({ readonly key: string; readonly type: 'radio'; readonly span?: 'full' } & RadioSpec)
  | ({ readonly key: string; readonly type: 'toggle'; readonly span?: 'full' } & ToggleSpec)
  | ({ readonly key: string; readonly type: 'number'; readonly span?: 'full' } & NumberBoxSpec)
  | ({ readonly key: string; readonly type: 'button'; readonly span?: 'full' } & ButtonSpec)
  | ({ readonly key: string; readonly type: 'knob'; readonly span?: 'full' } & KnobSpec)
  | ({ readonly key: string; readonly type: 'xypad'; readonly span?: 'full' } & XYPadSpec)
  | ({ readonly key: string; readonly type: 'meter'; readonly span?: 'full' } & MeterSpec)
  | {
      readonly key: string;
      readonly type: 'status';
      readonly span?: 'full';
      readonly text?: string;
      readonly tone?: '' | 'live' | 'warn' | 'err';
    };

/** Contract specification for Settings Panel. */
export interface SettingsPanelSpec {
  readonly title?: string;
  readonly meta?: string;
  readonly accent?: string;
  readonly columns?: 1 | 2 | 3;
  readonly bare?: boolean;
  readonly items: readonly SettingsPanelItem[];
}

/** Live control handle for Settings Panel. */
export interface SettingsPanelHandle {
  readonly element: HTMLElement;
  readonly controls: Record<string, unknown>;
  readonly values: Readonly<Record<string, unknown>>;
  get(key: string): unknown;
  set(key: string, next: unknown): void;
  setMeta(text: string): void;
  paint(): void;
  onChange(
    fn: (change: {
      key: string;
      value: unknown;
      values: Readonly<Record<string, unknown>>;
    }) => void,
  ): () => void;
  destroy(): void;
}

/** Mount a Manifold Settings Panel widget into a DOM container. */
export function mountSettingsPanel(
  element: HTMLElement,
  spec?: SettingsPanelSpec,
): SettingsPanelHandle;

/** Contract specification for Tab. */
export interface TabSpec {
  readonly key?: string;
  readonly id?: string;
  readonly label?: string;
}

/** Contract specification for Tabs. */
export interface TabsSpec {
  readonly tabs: readonly TabSpec[];
  readonly active?: string;
  readonly value?: string;
  readonly onChange?: (key: string) => void;
}

/** Live control handle for Tabs. */
export interface TabsHandle {
  readonly element: HTMLElement;
  readonly panels: Record<string, HTMLDivElement>;
  getPanel(key: string): HTMLDivElement | null;
  getActive(): string;
  setActive(key: string, emit?: boolean): void;
  onChange(cb: (key: string) => void): void;
  destroy(): void;
}

/** Mount a Manifold Tabs widget into a DOM container. */
export function mountTabs(element: HTMLElement, spec?: TabsSpec): TabsHandle;
