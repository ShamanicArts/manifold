/**
 * Portable `manifold.package` and `manifold.plugin-export` manifest creation, validation, and serialization.
 * @module
 */

import type { Device } from './device.js';
import type { GraphWorkspaceProject, ParameterEdit, PreparedRoute } from './graph-workspace.js';
import type { GraphEvent, EventAdmission } from './graph-host.js';

/** Type definition for Manifold project package. */
export interface ProjectPackage {
  readonly format: 'manifold.package';
  readonly schemaVersion: 1;
  readonly packageId: string;
  readonly packageVersion: string;
  readonly control: Readonly<{
    language: 'javascript';
    format: 'iife';
    bundle: string;
    sha256: string;
  }>;
  readonly presentation?: ReturnType<Device['toPresentation']>;
  readonly state: GraphWorkspaceProject;
}

/** Type definition for Manifold plugin export manifest. */
export interface PluginExportManifest {
  readonly format: 'manifold.plugin-export';
  readonly version: 1;
  readonly name: string;
  readonly id: string;
  readonly vendor: string;
  readonly pluginVersion: string;
  readonly category: 'Fx' | 'Instrument';
  readonly package: string;
  /** Plug-in editor backend; absent means `auto` (native egui unless the device authors a webView face). */
  readonly editor?: 'native' | 'webview';
}

/** Configuration options for Create Device Package. */
export interface CreateDevicePackageOptions {
  readonly packageId?: string;
  readonly packageVersion?: string;
  readonly bundle?: string;
  /** Previous project state to preserve stable node IDs and host parameter slot indices across re-exports. */
  readonly previous?: GraphWorkspaceProject;
}

/** Configuration options for Create Plugin Export Manifest. */
export interface CreatePluginExportManifestOptions {
  readonly name: string;
  readonly id: string;
  readonly vendor?: string;
  readonly pluginVersion?: string;
  readonly category?: 'Fx' | 'Instrument';
  readonly package?: string;
  readonly editor?: 'auto' | 'native' | 'webview';
}

/** Type definition for Manifold package host. */
export interface PackageHost {
  readPublishedParameters?(): readonly ParameterEdit[] | Promise<readonly ParameterEdit[]>;
  setParameter(edit: ParameterEdit): Promise<void | boolean> | void | boolean;
  setRoute(route: PreparedRoute): Promise<void | boolean> | void | boolean;
  replaceGraph?(project: GraphWorkspaceProject): Promise<void | boolean> | void | boolean;
  setParameterBatch?(edits: readonly ParameterEdit[]): Promise<void | boolean> | void | boolean;
  sendEvent?(event: GraphEvent): void | Promise<EventAdmission | void>;
  encodePcmBase64?(samples: Float32Array | readonly number[]): string;
}

/** Type definition for Manifold package controller. */
export interface PackageController {
  synchronizeParameters?(): Promise<GraphWorkspaceProject>;
  adoptPublishedParameters?(edits: readonly ParameterEdit[]): Promise<GraphWorkspaceProject>;
  toProject(): GraphWorkspaceProject;
  set?(path: string, value: number): Promise<GraphWorkspaceProject>;
}

/** Create a new Device Package instance. */
export function createDevicePackage(
  deviceOrProject: Device | GraphWorkspaceProject | Pick<Device, 'toProjectJson'>,
  options?: CreateDevicePackageOptions,
): Promise<ProjectPackage>;
/** Create a new Plugin Export Manifest instance. */
export function createPluginExportManifest(
  options: CreatePluginExportManifestOptions,
): PluginExportManifest;
/** Read Project Package from Manifold. */
export function readProjectPackage(input: string | ProjectPackage): Promise<ProjectPackage>;
/** Manifold helper function `instantiateProjectPackage` (instantiate project package). */
export function instantiateProjectPackage<T extends PackageController = PackageController>(
  input: string | ProjectPackage,
  host: PackageHost,
): Promise<{
  package: ProjectPackage;
  controller: T;
}>;
/** Manifold helper function `saveProjectPackage` (save project package). */
export function saveProjectPackage(
  packaged: ProjectPackage,
  project: GraphWorkspaceProject,
): ProjectPackage;

export {
  MANIFOLD_EXPORT_TRAILER_MAGIC,
  MANIFOLD_EXPORT_TRAILER_FOOTER_BYTES,
  EDITOR_ASSET_FILENAMES,
  encodeExportTrailer,
  decodeExportTrailer,
  stampClapBinary,
  plistXml,
  createBundlePayloadFiles,
  sanitizePluginBundleName,
  assemblePrebuiltBundleFiles,
  supportedPrebuiltTargets,
  prebuiltShellAssetName,
  prebuiltShellDownloadUrl,
  type BinaryInput,
  type DecodedExportTrailer,
  type BundlePlistOptions,
  type CreateBundlePayloadOptions,
  type AssembledBundleFile,
  type PrebuiltShellBytes,
  type AssemblePrebuiltBundleOptions,
  type AssembledPrebuiltBundle,
} from './export-prebuilt.js';
