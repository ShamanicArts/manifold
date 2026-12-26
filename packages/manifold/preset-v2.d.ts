/**
 * @experimental Internal prototype ONLY — NOT a supported or production-ready
 * preset format and NOT for downstream adoption. Wire encoding, digests,
 * resource target addressing, and apply semantics are unstable and subject to
 * complete redesign.
 * @module
 */

export declare const PRESET_SCHEMA_VERSION: 2;

/** Input payload for a pooled node resource (wavetable, MSEG, PCM sample, IR, partial table, etc.). */
export interface ResourceEntryInput {
  readonly kind: number;
  readonly slot?: number;
  readonly meta?: ArrayLike<number> | string;
  readonly data: ArrayLike<number> | string;
  readonly metaBase64?: string;
  readonly dataBase64?: string;
  readonly encoding?: string;
}

/** Normalized in-memory resource stored in a `ResourcePool`. */
export interface ResourceEntry {
  readonly digest: string;
  readonly kind: number;
  readonly slot: number;
  readonly meta: Float32Array;
  readonly data: Float32Array;
}

/** JSON-serialized resource entry in a PresetV2 `resourcePool`. */
export interface SerializedResourceEntry {
  readonly kind: number;
  readonly slot: number;
  readonly meta: readonly number[];
  readonly data: string | readonly number[];
  readonly encoding?: 'f32le-base64';
}

/** Map of content-addressed resource digests to serialized resource entries. */
export type SerializedResourcePool = Readonly<Record<string, SerializedResourceEntry>>;

/**
 * @experimental Unstable internal prototype — not for downstream adoption.
 * Content-addressed deduplicated resource store.
 */
export interface ResourcePool extends Iterable<readonly [string, ResourceEntry]> {
  readonly size: number;
  add(entry: ResourceEntryInput): string;
  get(digest: string): ResourceEntry | undefined;
  has(digest: string): boolean;
  delete(digest: string): boolean;
  clear(): void;
  digests(): string[];
  entries(): [string, ResourceEntry][];
  merge(
    other:
      | ResourcePool
      | Map<string, ResourceEntryInput>
      | readonly ResourceEntryInput[]
      | Readonly<Record<string, ResourceEntryInput>>
      | null
      | undefined,
  ): this;
  toJSON(options?: {
    readonly encoding?: 'base64' | 'array';
  }): Record<string, SerializedResourceEntry>;
}

/** Persisted 2D Voronoi morph site layout entry (`{ id, x, y, presetName }`). */
export interface MorphSiteLayout {
  readonly id: string;
  readonly x: number;
  readonly y: number;
  readonly presetName: string;
}

/** Discrete switch value accepted in `PresetV2.switches`. */
export type PresetSwitchValue = number | boolean | string;

/** Input record for `createPresetV2()`. */
export interface PresetV2Input {
  readonly schemaVersion?: number;
  readonly name: string;
  readonly category?: string;
  readonly tags?: readonly string[];
  readonly values: Readonly<Record<string, number>>;
  readonly modRoutes?: readonly Readonly<Record<string, unknown>>[];
  readonly switches?: Readonly<Record<string, PresetSwitchValue>>;
  readonly resources?: Readonly<Record<string, ResourceEntryInput | string>>;
  readonly resourcePool?: ResourcePool | Readonly<Record<string, ResourceEntryInput>> | null;
  readonly sites?: readonly MorphSiteLayout[];
  readonly morphSites?: readonly MorphSiteLayout[];
}

/**
 * @experimental Unstable internal prototype — not a supported cross-runtime preset contract.
 * Schema-version-2 preset record with optional switches, modRoutes, pooled resources, and Voronoi morph sites.
 */
export interface PresetV2 {
  readonly schemaVersion: 2;
  readonly name: string;
  readonly category?: string;
  readonly tags?: readonly string[];
  readonly values: Readonly<Record<string, number>>;
  readonly switches?: Readonly<Record<string, number | string>>;
  readonly modRoutes?: readonly Readonly<Record<string, unknown>>[];
  readonly resources?: Readonly<Record<string, string>>;
  readonly sites?: readonly MorphSiteLayout[];
  readonly resourcePool?: SerializedResourcePool;
}

/** Parsed result of `parsePresetBank()`. */
export interface ParsedPresetBank {
  readonly schemaVersion: 2;
  readonly pool: ResourcePool;
  readonly resourcePool: SerializedResourcePool;
  readonly presets: readonly PresetV2[];
  readonly sites?: readonly MorphSiteLayout[];
}

/** Legacy v1 preset record shape accepted by `serializePresetBank` / `parsePresetBank`. */
export interface LegacyPresetV1 {
  readonly name: string;
  readonly values: Readonly<Record<string, number>>;
  readonly modRoutes?: readonly Readonly<Record<string, unknown>>[];
}

/** Encode a Float32 array/iterable as little-endian IEEE-754 float32 base64. */
export function encodeFloat32Base64(data: ArrayLike<number>): string;

/** Decode little-endian IEEE-754 float32 base64 into a Float32Array. */
export function decodeFloat32Base64(base64: string): Float32Array;

/** Validate and normalize a resource payload to canonical `{ kind, slot, meta, data }`. */
export function normalizeResourceEntry(entry: ResourceEntryInput): {
  kind: number;
  slot: number;
  meta: Float32Array;
  data: Float32Array;
};

/** Compute a deterministic 64-bit FNV-1a lowercase hex digest over kind/slot/meta/f32 bytes. */
export function hashResource(entry: ResourceEntryInput): string;

/** Split `"processorKey:slot"` into `{ processorKey, slot }`. */
export function parseResourceTargetKey(
  targetKey: string,
  fallbackSlot?: number,
): { processorKey: string; slot: number };

/** True when `value` is a `ResourcePool` instance created by `createResourcePool()`. */
export function isResourcePool(value: unknown): value is ResourcePool;

/** True when `value` is a `schemaVersion: 2` `PresetV2` record. */
export function isPresetV2(value: unknown): value is PresetV2;

/**
 * @experimental Unstable internal prototype — not for downstream adoption.
 * Create a content-addressed deduplicated resource pool.
 */
export function createResourcePool(
  initial?:
    | ResourcePool
    | Map<string, ResourceEntryInput>
    | readonly ResourceEntryInput[]
    | Readonly<Record<string, ResourceEntryInput>>
    | null,
): ResourcePool;

/**
 * @experimental Unstable internal prototype — not for downstream adoption.
 * Build a `schemaVersion: 2` preset record, deduplicating inline resources into `pool` when provided.
 */
export function createPresetV2(input: PresetV2Input, pool?: ResourcePool | null): PresetV2;

/**
 * @experimental Unstable internal prototype — not for downstream adoption.
 * Serialize presets and their deduplicated resource pool as `{ schemaVersion: 2, resourcePool, presets }` JSON.
 */
export function serializePresetBank(
  presets:
    | readonly (PresetV2Input | LegacyPresetV1)[]
    | Readonly<Record<string, PresetV2Input | LegacyPresetV1 | Readonly<Record<string, number>>>>,
  pool?: ResourcePool | Readonly<Record<string, ResourceEntryInput>> | null,
  options?: {
    readonly pretty?: boolean;
    readonly encoding?: 'base64' | 'array';
    readonly sites?: readonly MorphSiteLayout[];
  },
): string;

/**
 * @experimental Unstable internal prototype — not for downstream adoption.
 * Parse a PresetV2 bank (JSON string or object) or legacy v1 preset array/map into a normalized PresetV2 bank.
 */
export function parsePresetBank(jsonOrObject: string | unknown): ParsedPresetBank;
