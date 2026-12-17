export interface SliderSpec {
  label?: string;
  min?: number;
  max?: number;
  step?: number;
  value?: number;
  suffix?: string;
  showValue?: boolean;
  bidirectional?: boolean;
  fitLabel?: boolean;
  fontSize?: number;
  scale?: 'linear' | 'log' | 'exp';
  palette?: string;
  preserveBg?: boolean;
  modDepth?: number;
  modColour?: string;
  format?: (value: number) => string;
  onChange?: (value: number) => void;
  style?: { colour?: string; color?: string; bg?: string; text?: string };
}
export type CompactSliderSpec = SliderSpec;
export interface CompactSliderHandle {
  getValue(): number;
  setValue(value: number, emit?: boolean): void;
  setLabel(label: string): void;
  setStyle(style: NonNullable<SliderSpec['style']> | null): void;
  setModulation(depth: number, colour?: string | null): void;
  onChange(callback: (value: number) => void): void;
  paint(): void;
  destroy(): void;
}
export function mountCompactSlider(element: HTMLElement, spec?: SliderSpec): CompactSliderHandle;
export function rgba(colour: number | string): string;
export function brighten(hex: string, amount: number): string;
export function darken(hex: string, amount: number): string;
export function fillRoundedRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  width: number,
  height: number,
  radius: number,
  color: number | string,
): void;
export function strokeRoundedRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  width: number,
  height: number,
  radius: number,
  color: number | string,
  thickness?: number,
): void;
export function drawText(
  ctx: CanvasRenderingContext2D,
  text: string,
  x: number,
  y: number,
  width: number,
  height: number,
  color: number | string,
  align: 'left' | 'center' | 'right',
  fontSize: number,
): void;
