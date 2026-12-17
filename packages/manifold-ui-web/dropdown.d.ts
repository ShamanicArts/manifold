export type DropdownOption<T = string | number> =
  | string
  | number
  | { readonly label: string; readonly value: T; readonly disabled?: boolean };

export interface DropdownSpec<T = string | number> {
  readonly id?: string;
  readonly label?: string;
  readonly options: readonly DropdownOption<T>[];
  readonly value?: T;
  readonly selected?: number;
  readonly radius?: number;
  readonly maxVisibleRows?: number;
  readonly colour?: string;
  readonly bg?: string;
  readonly border?: string;
  readonly style?: { colour?: string; bg?: string; border?: string; borderWidth?: number };
  readonly onChange?: (value: T, index: number) => void;
}

export interface DropdownHandle<T = string | number> {
  readonly element: HTMLElement;
  paint(): void;
  getValue(): T | undefined;
  getSelected(): number;
  setValue(next: T, emit?: boolean): void;
  setSelected(index: number, emit?: boolean): void;
  setLabel(next: string): void;
  setOptions(next: readonly DropdownOption<T>[]): void;
  setStyle(next: { colour?: string; bg?: string; border?: string }): void;
  onChange(cb: (value: T, index: number) => void): void;
  destroy(): void;
}

export function mountDropdown<T = string | number>(
  element: HTMLElement,
  spec?: DropdownSpec<T>,
  overlayHost?: HTMLElement | null,
): DropdownHandle<T>;
