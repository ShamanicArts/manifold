/**
 * Accessible compact slider control widget with modulation indicators, fine-drag, and keyboard stepping.
 * @module
 */

import type {
  ModulationColourOption,
  ModulationInput,
  StereoModulationInput,
} from './modulation-visuals.js';
import type { WheelMode } from './wheel-control.js';

export type { ModulationColourOption, ModulationInput, StereoModulationInput };

/** Contract specification for Slider. */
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
  wheel?: WheelMode;
  palette?: string;
  preserveBg?: boolean;
  modDepth?: ModulationInput;
  modColour?: string;
  modColor?: string;
  modRange?: readonly [number, number] | null;
  modRangeColour?: string;
  modRangeColor?: string;
  format?: (value: number) => string;
  onChange?: (value: number) => void;
  style?: { colour?: string; color?: string; bg?: string; text?: string };
}
/** Contract specification for Compact Slider. */
export type CompactSliderSpec = SliderSpec;
/** Live control handle for Compact Slider. */
export interface CompactSliderHandle {
  getValue(): number;
  setValue(value: number, emit?: boolean): void;
  setLabel(label: string): void;
  setStyle(style: NonNullable<SliderSpec['style']> | null): void;
  setModulation(depth: ModulationInput, colour?: string | null): void;
  setModulationRange(
    minNorm: number | null | undefined,
    maxNorm?: number | null,
    colour?: ModulationColourOption,
  ): void;
  onChange(callback: (value: number) => void): void;
  paint(): void;
  destroy(): void;
}
/** Mount a Manifold Compact Slider widget into a DOM container. */
export function mountCompactSlider(element: HTMLElement, spec?: SliderSpec): CompactSliderHandle;
/** Manifold UI helper function `rgba` (rgba). */
export function rgba(colour: number | string): string;
/** Manifold UI helper function `brighten` (brighten). */
export function brighten(hex: string, amount: number): string;
/** Manifold UI helper function `darken` (darken). */
export function darken(hex: string, amount: number): string;
/** Manifold UI helper function `fillRoundedRect` (fill rounded rect). */
export function fillRoundedRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  width: number,
  height: number,
  radius: number,
  color: number | string,
): void;
/** Manifold UI helper function `strokeRoundedRect` (stroke rounded rect). */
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
/** Manifold UI helper function `drawText` (draw text). */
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
