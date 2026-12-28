import type {
  AssetResolver,
  DeviceContainer,
  OpenPolicyValue,
  ResolveAssetsResult,
  StateSnapshot,
} from './device-state-v1.js';

export type PresetLibraryErrorCode =
  | 'UNSUPPORTED_COMPRESSION'
  | 'INVALID_ENTRY_PATH'
  | 'DUPLICATE_ENTRY'
  | 'DIGEST_MISMATCH'
  | 'NON_FINITE_DATA'
  | 'MISSING_ASSET'
  | 'DEVICE_ID_MISMATCH'
  | 'KIND_MISMATCH'
  | 'INVALID_FORMAT'
  | 'LIMIT_EXCEEDED'
  | 'IO'
  | 'DUPLICATE_PRESET_ID'
  | 'MISSING_PRESET_ENTRY'
  | 'READ_ONLY_PRESET';

export type PresetOrigin = 'factory' | 'expansion' | 'user';

export type SniffedFormat =
  | 'device-container'
  | 'state-archive'
  | 'state-json'
  | 'preset-bank'
  | 'user-annotations';

export declare const INSTRUMENT_CATEGORIES: readonly string[];
export declare const EFFECT_CATEGORIES: readonly string[];
export declare const CHARACTER_TAGS: readonly string[];

export declare const CLAP_FLAG_IS_FACTORY_CONTENT: number;
export declare const CLAP_FLAG_IS_USER_CONTENT: number;
export declare const CLAP_FLAG_IS_DEMO_CONTENT: number;
export declare const CLAP_FLAG_IS_FAVORITE: number;

export declare const PresetTier: Readonly<{
  EmbeddedFactory: 1;
  ExternalBank: 2;
  UserLibrary: 3;
}>;
export type PresetTierValue = (typeof PresetTier)[keyof typeof PresetTier];

export declare class PresetLibraryError extends Error {
  readonly code: PresetLibraryErrorCode;
  readonly details?: unknown;
  constructor(code: PresetLibraryErrorCode, message: string, details?: unknown);
}

export interface FileBranding {
  readonly deviceExt: string;
  readonly stateExt: string;
  readonly stateJsonExt: string;
  readonly bankExt: string;
  readonly vendorNamespace: string;
}

export declare const DEFAULT_FILE_BRANDING: FileBranding;
export declare function createFileBranding(overrides?: Partial<FileBranding>): FileBranding;
export declare function matchesBrandingFilename(
  filename: string,
  kind: 'device' | 'state' | 'bank',
  branding?: FileBranding,
  acceptCanonicalMf?: boolean,
): boolean;

export declare function sniffFormat(
  input: Uint8Array | ArrayBuffer | ArrayBufferView | string,
): SniffedFormat;

export interface PresetProvenance {
  presetId: string;
  bankId: string | null;
}

export interface PresetMeta {
  presetId: string | null;
  name: string;
  creators: string[];
  description: string | null;
  category: string | null;
  subCategory: string | null;
  tags: string[];
  soundpackId: string | null;
  origin: PresetOrigin | null;
  flags: string[];
  createdAt: string | null;
  modifiedAt: string | null;
  derivedFrom: PresetProvenance | null;
  extensions: Record<string, unknown>;
}

export interface ClapPresetDiscoveryRecord {
  pluginAbi: 'clap';
  pluginId: string;
  name: string;
  soundpackId: string | null;
  flags: number;
  creators: string[];
  description: string | null;
  features: string[];
  extraInfo: Record<string, string>;
}

export declare function parsePresetMeta(raw: unknown, context?: string): PresetMeta;
export declare function serializePresetMeta(meta: Partial<PresetMeta>): Record<string, unknown>;
export declare function toClapDiscoveryMetadata(
  meta: Partial<PresetMeta>,
  deviceId: string,
  favoriteOverride?: boolean | null,
): ClapPresetDiscoveryRecord;

export interface UserAnnotation {
  favorite: boolean;
  userTags: string[];
  rating: number | null;
  color: string | null;
  lastUsedAt: string | null;
}

export declare class UserAnnotations {
  format: 'manifold.preset.annotations';
  schemaVersion: 1;
  entries: Map<string, UserAnnotation>;
  extensions: Record<string, unknown>;
  constructor(init?: {
    entries?: Map<string, UserAnnotation> | Record<string, UserAnnotation>;
    extensions?: Record<string, unknown>;
  });
  static key(deviceId: string, presetId: string): string;
  static fromJSONBytes(input: Uint8Array | ArrayBuffer | ArrayBufferView | string): UserAnnotations;
  toCanonicalJSONBytes(): Uint8Array;
}

export interface BankPresetEntry {
  presetId: string;
  path: string;
  deviceId: string;
  meta: PresetMeta;
}

export interface BankManifest {
  format: 'manifold.bank';
  schemaVersion: 1;
  bankId: string;
  bankVersion: string;
  name: string;
  vendor: string;
  description: string | null;
  targetDeviceIds: string[];
  origin: PresetOrigin;
  presets: BankPresetEntry[];
  extensions: Record<string, unknown>;
}

export declare class PresetBank implements AssetResolver {
  readonly manifest: BankManifest;
  readonly entries: Map<string, Uint8Array>;
  constructor(manifest: BankManifest, entries: Map<string, Uint8Array>);
  static readManifestOnly(input: Uint8Array | ArrayBuffer | ArrayBufferView): BankManifest;
  static fromZipBytes(input: Uint8Array | ArrayBuffer | ArrayBufferView): Promise<PresetBank>;
  static build(
    manifest: Omit<BankManifest, 'format' | 'schemaVersion'>,
    presetSnapshots: Map<string, StateSnapshot> | Record<string, StateSnapshot>,
    assetsByDigest?: Map<string, Uint8Array> | Record<string, Uint8Array>,
  ): Promise<PresetBank>;
  loadPreset(presetId: string): Promise<StateSnapshot>;
  resolve(digest: string): Uint8Array | undefined;
  toZipBytes(): Uint8Array;
}

export interface LibraryEntry {
  tier: PresetTierValue;
  readOnly: boolean;
  deviceId: string;
  presetId: string;
  bankId: string | null;
  sourceLabel: string;
  meta: PresetMeta;
  annotation: UserAnnotation | null;
}

export declare function forkToUser(
  source: StateSnapshot,
  options: {
    sourcePresetId: string;
    sourceBankId?: string | null;
    newPresetId: string;
    newName: string;
    timestampIso?: string | null;
  },
): Promise<StateSnapshot>;

export declare class PresetLibrary {
  readonly branding: FileBranding;
  annotations: UserAnnotations;
  constructor(branding?: Partial<FileBranding>);
  setAnnotations(annotations: UserAnnotations): void;
  mountEmbeddedDevice(device: DeviceContainer): Promise<number>;
  mountBank(bank: PresetBank): void;
  saveUserPreset(storageKey: string, state: StateSnapshot): string;
  tryOverwriteEntry(entry: LibraryEntry, updatedState: StateSnapshot): void;
  listForDevice(deviceId: string): LibraryEntry[];
  loadWithAssets(
    entry: LibraryEntry,
    options?: {
      policy?: OpenPolicyValue;
      sessionResolver?: AssetResolver | null;
      hostResolvers?: AssetResolver[];
    },
  ): Promise<{ state: StateSnapshot; resolution: ResolveAssetsResult }>;
}
