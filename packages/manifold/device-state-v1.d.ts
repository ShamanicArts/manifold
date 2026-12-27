/**
 * Layer 1 (`device-and-state-v1`) portable Device Container, State Snapshot,
 * and content-addressed `MFR1` asset contract.
 * @module
 */

/** Canonical `device-and-state-v1` typed error codes. */
export type DeviceStateErrorCode =
  | 'UNSUPPORTED_COMPRESSION'
  | 'INVALID_ENTRY_PATH'
  | 'DUPLICATE_ENTRY'
  | 'DIGEST_MISMATCH'
  | 'NON_FINITE_DATA'
  | 'MISSING_ASSET'
  | 'DEVICE_ID_MISMATCH'
  | 'KIND_MISMATCH'
  | 'INVALID_FORMAT'
  | 'LIMIT_EXCEEDED';

/** Typed error carrying a canonical `device-and-state-v1` code. */
export class DeviceStateError extends Error {
  readonly code: DeviceStateErrorCode;
  readonly details?: unknown;
  constructor(code: DeviceStateErrorCode, message: string, details?: unknown);
}

/** Binary input accepted by container, ZIP, and MFR1 readers. */
export type BinaryInput = Uint8Array | ArrayBuffer | ArrayBufferView;

/** Decoded Store-only ZIP entry. */
export interface ZipEntry {
  readonly name: string;
  readonly data: Uint8Array;
}

/** Entry accepted by `encodeStoreZip()`. */
export interface ZipEntryInput {
  readonly name: string;
  readonly data: BinaryInput | string;
}

/**
 * Encode entries as a canonical Store-only ZIP (`method 0`, UTF-8 flag `0x0800`,
 * deterministic timestamp, Central Directory sorted by UTF-8 byte order).
 */
export function encodeStoreZip(entries: readonly ZipEntryInput[]): Uint8Array;

/**
 * Decode a Store-only canonical ZIP. Refuses compression methods other than 0,
 * unsafe or duplicate paths, unsorted Central Directory, overlapping entries,
 * CRC/size mismatches, and limit violations.
 */
export function decodeStoreZip(bytes: BinaryInput): ZipEntry[];

/** Input to `encodeMfr1()`. */
export interface Mfr1Input {
  readonly kind: number;
  readonly meta?: ArrayLike<number>;
  readonly data?: ArrayLike<number>;
}

/** Encoded canonical MFR1 frame plus its lowercase SHA-256 digest. */
export interface Mfr1Encoded {
  readonly bytes: Uint8Array;
  readonly digest: string;
}

/** Decoded canonical MFR1 frame. */
export interface Mfr1Frame {
  readonly version: number;
  readonly flags: number;
  readonly kind: number;
  readonly meta: Float32Array;
  readonly data: Float32Array;
}

/**
 * Encode canonical `MFR1` bytes and compute their lowercase SHA-256 digest.
 * Rejects non-finite floats and canonicalizes `-0.0` to `+0.0`.
 */
export function encodeMfr1(input: Mfr1Input): Promise<Mfr1Encoded>;

/**
 * Decode a canonical `MFR1` frame, rejecting malformed headers, flags, sizes,
 * trailing bytes, and non-finite floats.
 */
export function decodeMfr1(bytes: BinaryInput): Mfr1Frame;

/** Source entry accepted by `computeSourceSha256()`. */
export interface SourceEntryInput {
  readonly path: string;
  readonly data: BinaryInput | string;
}

/**
 * Compute the canonical `sourceSha256` over sorted
 * `path + NUL + u64LE(len) + bytes`.
 */
export function computeSourceSha256(entries: readonly SourceEntryInput[]): Promise<string>;

/** Device manifest kind. */
export type DeviceKind = 'instrument' | 'effect' | 'utility';

/** Device manifest I/O declaration. */
export interface DeviceIoDeclaration {
  readonly audioInputs?: number;
  readonly audioOutputs?: number;
  readonly midiInputs?: number;
  readonly midiOutputs?: number;
}

/** Device pack dependency declaration. */
export interface RequiredPack {
  readonly id: string;
  readonly minAbi?: number;
}

/** Device source provenance metadata. */
export interface DeviceSourceProvenance {
  readonly entry?: string;
  readonly sourceSha256: string;
  readonly graphDerivedFromSourceSha256?: string;
}

/** `manifest.json` object embedded in a `.mfdevice` container. */
export interface DeviceManifest {
  readonly format: 'manifold.device';
  readonly schemaVersion: 1;
  readonly deviceId: string;
  readonly deviceVersion?: string;
  readonly kind: DeviceKind;
  readonly name?: string;
  readonly vendor?: string;
  readonly io?: DeviceIoDeclaration;
  readonly requiredPacks?: readonly RequiredPack[];
  readonly graphSha256: string;
  readonly source?: DeviceSourceProvenance;
  readonly extensions?: Readonly<Record<string, unknown>>;
  readonly [key: string]: unknown;
}

/** Options for `DeviceContainer.fromZipBytes()`. */
export interface DeviceContainerOptions {
  readonly expectedKind?: DeviceKind | string | null;
}

/**
 * Immutable Manifold Device Container (`manifest.json` + `graph.json` +
 * optional `source/` and content-addressed `assets/`).
 */
export class DeviceContainer {
  private constructor();
  readonly manifest: DeviceManifest;
  readonly manifestBytes: Uint8Array;
  readonly graph: unknown;
  readonly graphBytes: Uint8Array;
  readonly sourceInSync: boolean;
  readonly sourceSha256: string;
  readonly entries: Map<string, Uint8Array>;
  readonly assets: Map<string, Uint8Array>;

  static fromZipBytes(
    bytes: BinaryInput,
    options?: DeviceContainerOptions,
  ): Promise<DeviceContainer>;

  embeddedAsset(digest: string): Uint8Array | undefined;

  toZipBytes(): Promise<Uint8Array>;
}

/** Canonical content-addressed asset reference. */
export interface AssetRef {
  readonly scheme: 'sha256';
  readonly digest: string;
  readonly kind: number;
  readonly byteLength: number;
  readonly hint?: string;
  readonly [key: string]: unknown;
}

/** Structured resource target (named node, numeric node, graph scope, or control group). */
export type ResourceTarget =
  | { readonly nodeKey: string; readonly slot: number }
  | { readonly nodeId: number; readonly slot: number }
  | { readonly scope: 'graph'; readonly slot: number }
  | { readonly controlGroup: string; readonly slot: number };

/** Resource binding loaded into a live graph/node slot. */
export interface ResourceBinding {
  readonly target: ResourceTarget;
  readonly asset: AssetRef;
  readonly [key: string]: unknown;
}

/** Modulation route persisted in a state snapshot. */
export interface StateModRoute {
  readonly id: string;
  readonly source: string;
  readonly target: string;
  readonly amount: number;
  readonly bipolar: boolean;
  readonly [key: string]: unknown;
}

/** Inline JSON-transported MFR1 asset entry. */
export interface InlineAssetEntry {
  readonly format: 'mfr1-base64';
  readonly bytes: string;
}

/** Canonical JSON state snapshot payload. */
export interface StateSnapshotJson {
  readonly format: 'manifold.state';
  readonly schemaVersion: 1;
  readonly deviceId: string;
  readonly deviceVersion?: string;
  readonly name?: string;
  readonly parameters?: Readonly<Record<string, number>>;
  readonly switches?: Readonly<Record<string, unknown>>;
  readonly modRoutes?: readonly StateModRoute[];
  readonly resources?: readonly ResourceBinding[];
  readonly retainedAssets?: readonly AssetRef[];
  readonly inlineAssets?: Readonly<Record<string, InlineAssetEntry>>;
  readonly extensions?: Readonly<Record<string, unknown>>;
}

/** Missing asset open policy. */
export const OpenPolicy: {
  readonly Strict: 'strict';
  readonly Recoverable: 'recoverable';
};

/** Value type of `OpenPolicy`. */
export type OpenPolicyValue = (typeof OpenPolicy)[keyof typeof OpenPolicy];

/** Asset resolver port (hosts may implement `get`, `resolve`, or `fetch`). */
export interface AssetResolver {
  get?(digest: string): Uint8Array | undefined | Promise<Uint8Array | undefined>;
  resolve?(digest: string): Uint8Array | undefined | Promise<Uint8Array | undefined>;
  fetch?(digest: string): Uint8Array | undefined | Promise<Uint8Array | undefined>;
}

/**
 * In-memory content-addressed asset resolver keyed by lowercase SHA-256 digest.
 */
export class MemoryAssetResolver implements AssetResolver {
  constructor();
  readonly size: number;
  has(digest: string): boolean;
  get(digest: string): Uint8Array | undefined;
  set(digest: string, bytes: BinaryInput): void;
  clear(): void;
  digests(): string[];
  insertMfr1Bytes(bytes: BinaryInput): Promise<string>;
  resolve(digest: string): Promise<Uint8Array | undefined>;
}

/** Resolved asset reference plus its verified bytes. */
export interface ResolvedAsset {
  readonly target: ResourceTarget | null;
  readonly digest: string;
  readonly kind: number;
  readonly byteLength: number;
  readonly hint?: string;
  readonly asset: AssetRef;
  readonly bytes: Uint8Array;
}

/** Structured missing-asset report (Strict error details and Recoverable result). */
export interface MissingAssetReport {
  readonly target: ResourceTarget | null;
  readonly digest: string;
  readonly hint?: string;
}

/** Result returned by `StateSnapshot.resolveAssets()`. */
export interface ResolveAssetsResult {
  readonly resolved: ResolvedAsset[];
  readonly missing: MissingAssetReport[];
}

/** Options for `StateSnapshot.resolveAssets()`. */
export interface ResolveAssetsOptions {
  readonly policy?: OpenPolicyValue;
  readonly resolvers?: readonly AssetResolver[];
}

/** Options for `StateSnapshot.fromJson()`. */
export interface ParseStateOptions {
  readonly strictUnknownKeys?: boolean;
}

/** Options for `StateSnapshot.toZipBytes()`. */
export interface BundleStateOptions {
  readonly resolvers?: readonly AssetResolver[];
}

/** Bundled `.mfstate` ZIP decode result. */
export interface StateArchiveDecodeResult {
  readonly state: StateSnapshot;
  readonly assets: MemoryAssetResolver;
}

/** Options for `StateSnapshot.validateForDevice()`. */
export interface ValidateForDeviceOptions {
  readonly strict?: boolean;
}

/**
 * Mutable runtime state snapshot bound optionally to a `deviceId`.
 */
export class StateSnapshot {
  private constructor();
  readonly format: 'manifold.state';
  readonly schemaVersion: 1;
  readonly deviceId: string;
  readonly deviceVersion?: string;
  readonly name?: string;
  readonly parameters: Readonly<Record<string, number>>;
  readonly switches: Readonly<Record<string, unknown>>;
  readonly modRoutes: readonly StateModRoute[];
  readonly resources: readonly ResourceBinding[];
  readonly retainedAssets: readonly AssetRef[];
  readonly extensions: Readonly<Record<string, unknown>>;
  readonly warnings: readonly string[];

  static fromJson(
    jsonOrObj: string | StateSnapshotJson | Record<string, unknown>,
    options?: ParseStateOptions,
  ): Promise<StateSnapshot>;

  static fromZipBytes(bytes: BinaryInput): Promise<StateArchiveDecodeResult>;

  validateForDevice(expectedDeviceId: string, options?: ValidateForDeviceOptions): boolean;

  toJson(): string;

  toZipBytes(options?: BundleStateOptions): Promise<Uint8Array>;

  resolveAssets(options?: ResolveAssetsOptions): Promise<ResolveAssetsResult>;
}

/**
 * Authoritative asset liveness root:
 * `resources[].asset.digest ∪ retainedAssets[].digest`.
 */
export function collectLivenessDigests(
  state:
    | Pick<StateSnapshot, 'resources' | 'retainedAssets'>
    | Pick<StateSnapshotJson, 'resources' | 'retainedAssets'>,
): Set<string>;
