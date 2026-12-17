import type { SliderSpec, mountCompactSlider as _mountCompactSlider } from './compact-slider.js';
import type { DropdownHandle, DropdownOption, DropdownSpec } from './dropdown.js';

export { mountCompactSlider } from './compact-slider.js';
export { mountDropdown } from './dropdown.js';
export type { DropdownHandle, DropdownOption, DropdownSpec } from './dropdown.js';

export type CompactSliderHandle = ReturnType<typeof _mountCompactSlider>;
export type CompactSliderSpec = SliderSpec & {
  readonly palette?: keyof typeof MANIFOLD_PALETTE;
  readonly colour?: string;
  readonly bg?: string;
  readonly onChange?: (value: number) => void;
};

export interface PalettePair {
  readonly colour: string;
  readonly bg: string;
}

export declare const MANIFOLD_PALETTE: Readonly<{
  readonly green: PalettePair;
  readonly cyan: PalettePair;
  readonly blue: PalettePair;
  readonly violet: PalettePair;
  readonly pink: PalettePair;
  readonly amber: PalettePair;
  readonly rose: PalettePair;
}>;

export interface ToggleSpec {
  readonly label?: string;
  readonly onLabel?: string;
  readonly offLabel?: string;
  readonly value?: boolean;
  readonly onColour?: string;
  readonly offColour?: string;
  readonly colour?: string;
  readonly textColour?: string;
  readonly fontSize?: number;
  readonly radius?: number;
  readonly disabled?: boolean;
  readonly onChange?: (value: boolean) => void;
}

export interface ToggleHandle {
  readonly element: HTMLElement;
  paint(): void;
  getValue(): boolean;
  setValue(next: boolean, emit?: boolean): void;
  setLabel(next: string): void;
  setStyle(next: { onColour?: string; offColour?: string; textColour?: string }): void;
  setDisabled(next: boolean): void;
  onChange(cb: (value: boolean) => void): void;
  destroy(): void;
}

export function mountToggle(element: HTMLElement, spec?: ToggleSpec): ToggleHandle;

export interface SegmentedSpec<T = string | number> {
  readonly label?: string;
  readonly options?: readonly DropdownOption<T>[];
  readonly segments?: readonly DropdownOption<T>[];
  readonly value?: T;
  readonly selected?: number;
  readonly bg?: string;
  readonly selectedBg?: string;
  readonly colour?: string;
  readonly textColour?: string;
  readonly selectedTextColour?: string;
  readonly radius?: number;
  readonly onChange?: (value: T, index: number) => void;
}

export interface SegmentedHandle<T = string | number> {
  readonly element: HTMLElement;
  paint(): void;
  getValue(): T | undefined;
  getSelected(): number;
  setValue(next: T, emit?: boolean): void;
  setSelected(index: number, emit?: boolean): void;
  setLabel(next: string): void;
  setOptions(next: readonly DropdownOption<T>[]): void;
  setStyle(next: { bg?: string; selectedBg?: string; colour?: string }): void;
  onChange(cb: (value: T, index: number) => void): void;
  destroy(): void;
}

export function mountSegmented<T = string | number>(
  element: HTMLElement,
  spec?: SegmentedSpec<T>,
): SegmentedHandle<T>;

export interface NumberBoxSpec {
  readonly label?: string;
  readonly value?: number;
  readonly defaultValue?: number;
  readonly min?: number;
  readonly max?: number;
  readonly step?: number;
  readonly unit?: string;
  readonly suffix?: string;
  readonly colour?: string;
  readonly bg?: string;
  readonly radius?: number;
  readonly format?: (value: number) => string;
  readonly onChange?: (value: number) => void;
}

export interface NumberBoxHandle {
  readonly element: HTMLElement;
  paint(): void;
  getValue(): number;
  setValue(next: number, emit?: boolean): void;
  setLabel(next: string): void;
  setStyle(next: { colour?: string; bg?: string }): void;
  onChange(cb: (value: number) => void): void;
  destroy(): void;
}

export function mountNumberBox(element: HTMLElement, spec?: NumberBoxSpec): NumberBoxHandle;

export interface ButtonSpec {
  readonly label?: string;
  readonly variant?: 'default' | 'primary' | 'accent' | 'run' | 'danger';
  readonly bg?: string;
  readonly textColour?: string;
  readonly fontSize?: number;
  readonly radius?: number;
  readonly active?: boolean;
  readonly disabled?: boolean;
  readonly onClick?: (event: Event) => void;
}

export interface ButtonHandle {
  readonly element: HTMLElement;
  paint(): void;
  setLabel(next: string): void;
  setActive(next: boolean): void;
  setDisabled(next: boolean): void;
  setBg(next: string): void;
  onClick(cb: (event: Event) => void): void;
  destroy(): void;
}

export function mountButton(element: HTMLElement, spec?: ButtonSpec): ButtonHandle;

export interface KnobSpec {
  readonly label?: string;
  readonly value?: number;
  readonly defaultValue?: number;
  readonly min?: number;
  readonly max?: number;
  readonly step?: number;
  readonly suffix?: string;
  readonly colour?: string;
  readonly bg?: string;
  readonly format?: (value: number) => string;
  readonly onChange?: (value: number) => void;
}

export interface KnobHandle {
  readonly element: HTMLElement;
  paint(): void;
  getValue(): number;
  setValue(next: number, emit?: boolean): void;
  setLabel(next: string): void;
  onChange(cb: (value: number) => void): void;
  destroy(): void;
}

export function mountKnob(element: HTMLElement, spec?: KnobSpec): KnobHandle;

export interface XYPadSpec {
  readonly title?: string;
  readonly xLabel?: string;
  readonly yLabel?: string;
  readonly x?: number;
  readonly y?: number;
  readonly handleColour?: string;
  readonly colour?: string;
  readonly bgColour?: string;
  readonly gridColour?: string;
  readonly radius?: number;
  readonly onChange?: (x: number, y: number) => void;
}

export interface XYPadHandle {
  readonly element: HTMLElement;
  paint(): void;
  getValues(): { x: number; y: number };
  setValues(x: number, y: number, emit?: boolean): void;
  onChange(cb: (x: number, y: number) => void): void;
  destroy(): void;
}

export function mountXYPad(element: HTMLElement, spec?: XYPadSpec): XYPadHandle;

export interface MeterSpec {
  readonly value?: number;
  readonly orientation?: 'horizontal' | 'vertical';
  readonly colour?: string;
  readonly bg?: string;
  readonly showPeak?: boolean;
  readonly decay?: number;
}

export interface MeterHandle {
  readonly element: HTMLElement;
  paint(): void;
  getValue(): number;
  setValue(next: number): void;
  destroy(): void;
}

export function mountMeter(element: HTMLElement, spec?: MeterSpec): MeterHandle;

export type SettingsPanelItem =
  | ({ readonly key: string; readonly type: 'slider'; readonly span?: 'full' } & CompactSliderSpec)
  | ({
      readonly key: string;
      readonly type: 'dropdown' | 'select';
      readonly span?: 'full';
    } & DropdownSpec)
  | ({ readonly key: string; readonly type: 'segmented'; readonly span?: 'full' } & SegmentedSpec)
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

export interface SettingsPanelSpec {
  readonly title?: string;
  readonly meta?: string;
  readonly accent?: string;
  readonly columns?: 1 | 2 | 3;
  readonly items: readonly SettingsPanelItem[];
}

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

export function mountSettingsPanel(
  element: HTMLElement,
  spec?: SettingsPanelSpec,
): SettingsPanelHandle;
