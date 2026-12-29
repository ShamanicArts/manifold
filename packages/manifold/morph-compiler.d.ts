import type { RtMorphBankSpec } from './device-browser.js';
import type { LiveSnapshot } from './live-project.js';

/** Reserved slot-owner tag for concrete modulation routes owned by the RT `MorphBank`. */
export declare const MORPH_BANK_SLOT_OWNER: '__manifold_morph_bank__';

export interface MorphCompileControlEntry {
  readonly name: string;
  readonly path: string;
  readonly endpoint: {
    readonly nodeId: number;
    readonly id: number;
    readonly min: number;
    readonly max: number;
    readonly default: number;
  };
  readonly meta: {
    readonly label: string;
    readonly path: string;
    readonly min: number;
    readonly max: number;
    readonly default: number;
    readonly discrete: boolean;
    readonly scale: 'linear' | 'log';
    readonly choices?: readonly string[];
  };
  readonly value: number;
}

export interface MorphCompileContext {
  readonly maxModRoutes?: number;
  readonly slotOwners?: readonly (string | null)[];
  resolveControl(
    selector: unknown,
    options?: { readonly required?: boolean },
  ): MorphCompileControlEntry | null;
  normalizeControlValue(entry: MorphCompileControlEntry, rawValue: unknown): number;
  resolveModSource(src: unknown): {
    readonly key: string;
    readonly slot: number;
    readonly voiceSlots?: readonly number[] | null;
  };
  resolveModDestination(dst: unknown): {
    readonly name: string;
    readonly path: string;
    readonly min: number;
    readonly max: number;
    readonly targets: readonly { readonly nodeId: number; readonly paramId: number }[];
    readonly isPoly: boolean;
  };
}

export interface CompiledMorphBank {
  readonly mode: '1d' | '2d' | 'voronoi' | 0 | 1 | 2;
  readonly meta: Float32Array;
  readonly data: Float32Array;
  readonly siteIds: string[];
  readonly params: Record<string, unknown>[];
  readonly modRoutes: {
    readonly slot: number;
    readonly baseCmd: number[];
    readonly siteDepths?: readonly number[];
  }[];
  readonly allocatedSlots: number[];
  readonly retiredSlots: number[];
  readonly editorMeta: unknown;
}

/** Resolve a site ID or numeric index against a `siteIds` array or `editorMeta` object (`-1` if missing). */
export declare function resolveMorphSiteIndex(
  idOrIndex: string | number,
  siteIdsOrMeta?: readonly string[] | Record<string, unknown> | null,
): number;

/** Build a `compileMorphBank` context from a live `pluginRuntime` / `custom-view` snapshot. */
export declare function createMorphCompileContextFromSnapshot(
  snapshot: LiveSnapshot | Record<string, unknown>,
  options?: {
    readonly maxModRoutes?: number;
    readonly slotOwners?: readonly (string | null)[];
    readonly morphBankSlots?: readonly number[];
  },
): MorphCompileContext;

/**
 * Pure, shared RT `MorphBank` compiler used by both `BrowserDeviceHost` and native
 * `mountCustomView` / WebView faces. Preflights concrete modulation route slots without
 * mutating `context.slotOwners`, preserving all permanent/live routes and rejecting overflow cleanly.
 */
export declare function compileMorphBank(
  spec: RtMorphBankSpec,
  context: MorphCompileContext,
): CompiledMorphBank;

/** Preflight MorphBank route slots against `slotOwners` without mutating it. */
export declare function preflightMorphBankRouteSlots(
  slotOwners: readonly (string | null)[],
  needed: number,
  maxSlots?: number,
  ownerTag?: string,
): { readonly slots: number[]; readonly retiredSlots: number[] };

/** Validate explicit MorphBank route slots against `slotOwners` without mutating it. */
export declare function preflightExplicitMorphBankSlots(
  slotOwners: readonly (string | null)[],
  requestedSlots: readonly number[],
  maxSlots?: number,
  ownerTag?: string,
): { readonly slots: number[]; readonly retiredSlots: number[] };
