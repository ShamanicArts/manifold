/**
 * Portable composed House widgets built once over leaf primitives (`group`, `row`, `column`, `grid`,
 * `tabs`, `parameter`, `button`, `meter`, `label`, `curve`, `keyboard`, etc.).
 * @module
 */

import type { DeviceSurface } from './device.js';

export function normalizeScaleId(scale?: string): string;
export function normalizeChordSetId(chordSet?: string): string;
export function parseRootPitchClass(root?: string | number): number;
export function buildDiatonicChordPads(options?: Readonly<Record<string, unknown>>): unknown[];
export function composeChordPads(
  ui: DeviceSurface,
  options?: Readonly<Record<string, unknown>>,
): void;
export function composePerformanceDeck(
  ui: DeviceSurface,
  options?: Readonly<Record<string, unknown>>,
): void;
export function composeChannelStrip(
  ui: DeviceSurface,
  options?: Readonly<Record<string, unknown>>,
): void;
export function composeTransportBar(
  ui: DeviceSurface,
  options?: Readonly<Record<string, unknown>>,
): void;
export function composeMacroBar(
  ui: DeviceSurface,
  controls?: readonly unknown[],
  options?: Readonly<Record<string, unknown>>,
): void;
export function composeDrumPads(
  ui: DeviceSurface,
  pads?: readonly unknown[],
  options?: Readonly<Record<string, unknown>>,
): void;
export function composeLfoView(
  ui: DeviceSurface,
  options?: Readonly<Record<string, unknown>>,
): void;
export function composeTransferPlot(
  ui: DeviceSurface,
  options?: Readonly<Record<string, unknown>>,
): void;
export function composeModMatrix(
  ui: DeviceSurface,
  rows?: readonly unknown[],
  options?: Readonly<Record<string, unknown>>,
): void;
export function composeClipLauncher(
  ui: DeviceSurface,
  options?: Readonly<Record<string, unknown>>,
): void;
export function composeHarmonicGrid(
  ui: DeviceSurface,
  options?: Readonly<Record<string, unknown>>,
): void;
export function composeChainRack(
  ui: DeviceSurface,
  modules?: readonly unknown[],
  options?: Readonly<Record<string, unknown>>,
): void;
export function composeAutomationCurve(
  ui: DeviceSurface,
  options?: Readonly<Record<string, unknown>>,
): void;
