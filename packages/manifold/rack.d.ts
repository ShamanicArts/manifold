/**
 * Modular multi-device Rack composer (`createRack`) with grid layout, routing, and live hot-swap.
 * @module
 */

import type { Device } from './device.js';

/** Type definition for Manifold rack module layout. */
export interface RackModuleLayout {
  readonly col?: number;
  readonly row?: number;
  readonly colSpan?: number;
  readonly rowSpan?: number;
}

/** Type definition for Manifold rack module. */
export interface RackModule {
  readonly id: string;
  readonly name?: string;
  readonly kind?: string;
  readonly palette?: string;
  readonly device: Device;
  readonly face?: (
    element: HTMLElement,
    ui: unknown,
    entry: RackEntry,
  ) => void | (() => void) | { destroy(): void };
  readonly layout?: RackModuleLayout;
}

/** Type definition for Manifold rack entry. */
export interface RackEntry {
  readonly key: string;
  readonly module: RackModule;
  readonly bypassed: boolean;
  readonly layout: Required<RackModuleLayout>;
}

/** Type definition for Manifold rack patch. */
export interface RackPatch {
  readonly from: string;
  readonly to: string;
  readonly signal: 'audio' | 'cv' | 'gate' | 'clock' | 'midi';
  readonly colour?: string;
}

/** Contract specification for Rack. */
export interface RackSpec {
  id?: string;
  name?: string;
  kind?: 'instrument' | 'effect';
  probed?: boolean;
  cols?: number;
  modules?: readonly (
    | Device
    | RackModule
    | { key?: string; module: RackModule; bypassed?: boolean; layout?: RackModuleLayout }
  )[];
  patches?: readonly RackPatch[];
}

/** Type definition for Manifold rack. */
export interface Rack {
  readonly id: string;
  readonly name: string;
  readonly kind: 'instrument' | 'effect';
  readonly probed: boolean;
  readonly cols: number;
  readonly modules: readonly RackEntry[];
  readonly patches: readonly RackPatch[];
  insert(
    moduleOrDevice: Device | RackModule,
    options?: { at?: number; key?: string; bypassed?: boolean; layout?: RackModuleLayout },
  ): Rack;
  remove(key: string): Rack;
  move(key: string, toIndex: number): Rack;
  reorder(keys: readonly string[]): Rack;
  bypass(key: string, bypassed: boolean): Rack;
  setLayout(key: string, rect: Partial<RackModuleLayout>): Rack;
  patch(
    from: string,
    to: string,
    options?: { signal?: RackPatch['signal']; colour?: string },
  ): Rack;
  unpatch(to: string): Rack;
  setPatches(patches: readonly Partial<RackPatch>[]): Rack;
  toDevice(): Device;
  toJSON(): Record<string, unknown>;
}

/** Create a new Rack instance. */
export function createRack(spec?: RackSpec): Rack;
