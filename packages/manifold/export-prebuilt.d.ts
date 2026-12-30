/**
 * Zero-Rust prebuilt plugin shell stamping primitives (portable across browser, WebView, Node, Deno, Bun).
 * @module
 */

import type { PluginExportManifest, ProjectPackage } from './package.js';

export type BinaryInput = Uint8Array | ArrayBuffer | ArrayBufferView | string | object;

/** 20-byte trailer magic matching `manifold_plugin_host::product::TRAILER_MAGIC`. */
export declare const MANIFOLD_EXPORT_TRAILER_MAGIC: Uint8Array;

/** Footer byte length (`manifestLen: u64 LE + packageLen: u64 LE + 20-byte magic = 36`). */
export declare const MANIFOLD_EXPORT_TRAILER_FOOTER_BYTES: number;

/** Decoded contents of a `MANIFOLD_EXPORT_V1` embedded plugin trailer. */
export interface DecodedExportTrailer {
  readonly shellBytes: Uint8Array;
  readonly manifestBytes: Uint8Array;
  readonly packageBytes: Uint8Array;
  readonly manifest: PluginExportManifest;
  readonly pkg: ProjectPackage;
}

/** Optional macOS `Contents/Info.plist` metadata for bundle payload generation. */
export interface BundlePlistOptions {
  readonly ext: 'clap' | 'vst3';
  readonly executableName: string;
}

/** Options for `createBundlePayloadFiles`. */
export interface CreateBundlePayloadOptions {
  readonly plist?: BundlePlistOptions;
}

/**
 * Encode a `manifold.plugin-export` manifest and `manifold.package` into the
 * `MANIFOLD_EXPORT_V1` EOF binary trailer read by prebuilt Manifold CLAP/VST3 shells.
 */
export function encodeExportTrailer(
  manifest: PluginExportManifest | BinaryInput,
  pkg: ProjectPackage | BinaryInput,
): Uint8Array;

/**
 * Inspect and strip a `MANIFOLD_EXPORT_V1` EOF trailer from a stamped plugin binary.
 * Returns `null` when no valid trailer is present.
 */
export function decodeExportTrailer(
  binary: Uint8Array | ArrayBuffer | ArrayBufferView,
): DecodedExportTrailer | null;

/**
 * Stamp a single-file Linux or Windows `.clap` shell binary with a Device manifest and package.
 * Re-stamping an already-stamped `.clap` replaces its trailer cleanly.
 */
export function stampClapBinary(
  shellBinary: Uint8Array | ArrayBuffer | ArrayBufferView,
  manifest: PluginExportManifest | BinaryInput,
  pkg: ProjectPackage | BinaryInput,
): Uint8Array;

/** Build a macOS `Contents/Info.plist` XML string for a `.clap` or `.vst3` bundle. */
export function plistXml(
  manifest: PluginExportManifest,
  ext: string,
  executableName: string,
): string;

/**
 * Build virtual bundle payload files (`Contents/Resources/export.json`,
 * `Contents/Resources/<package>`, and optional `Contents/Info.plist`) for a `.vst3` or macOS `.clap`.
 */
export function createBundlePayloadFiles(
  manifest: PluginExportManifest | BinaryInput,
  pkg: ProjectPackage | BinaryInput,
  options?: CreateBundlePayloadOptions,
): Record<string, Uint8Array>;

/** Canonical standard WebView editor filenames bundled into prebuilt plugin exports. */
export declare const EDITOR_ASSET_FILENAMES: readonly [
  'index.html',
  'editor.js',
  'editor.css',
  'modules.json',
];

/** Sanitize a plugin display name into a portable bundle/binary filename stem. */
export function sanitizePluginBundleName(name: string): string;

/** One virtual file entry emitted by `assemblePrebuiltBundleFiles`. */
export interface AssembledBundleFile {
  readonly bytes: Uint8Array;
  /** POSIX permission bits (`0o755` for executables/shared binaries on Linux/macOS, `0o644` for data/Windows). */
  readonly mode: number;
}

/** Prebuilt shell binaries supplied to `assemblePrebuiltBundleFiles`. */
export interface PrebuiltShellBytes {
  readonly clap?: BinaryInput | null;
  readonly vst3?: BinaryInput | null;
  readonly editorBin?: BinaryInput | null;
  readonly webView2Loader?: BinaryInput | null;
}

/** Options for `assemblePrebuiltBundleFiles`. */
export interface AssemblePrebuiltBundleOptions {
  readonly manifest: PluginExportManifest | BinaryInput;
  readonly pkg: ProjectPackage | BinaryInput;
  readonly target: string;
  readonly wantClap?: boolean;
  readonly wantVst3?: boolean;
  readonly includeEditor?: boolean;
  readonly shells: PrebuiltShellBytes;
  readonly editorAssets?: Readonly<Record<string, BinaryInput>> | null;
}

/** Portable assembled plugin bundle layout returned by `assemblePrebuiltBundleFiles`. */
export interface AssembledPrebuiltBundle {
  readonly safeName: string;
  readonly target: string;
  readonly artifacts: {
    readonly clap?: string;
    readonly vst3?: string;
  };
  readonly files: Record<string, AssembledBundleFile>;
}

/**
 * Assemble the complete virtual file tree (`{ [relativePath]: { bytes, mode } }`) for a
 * zero-Rust prebuilt CLAP and/or VST3 export on Linux, macOS, or Windows (browser + Node portable).
 */
export function assemblePrebuiltBundleFiles(
  options: AssemblePrebuiltBundleOptions,
): AssembledPrebuiltBundle;

/** Canonical Rust target triples published as prebuilt plugin shells on GitHub Releases. */
export function supportedPrebuiltTargets(): readonly string[];

/** Release archive filename for a prebuilt plugin shell bundle. */
export function prebuiltShellAssetName(version: string, target: string): string;

/** GitHub Releases download URL for a prebuilt plugin shell archive. */
export function prebuiltShellDownloadUrl(version: string, target: string, repo?: string): string;
