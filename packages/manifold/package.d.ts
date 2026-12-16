import type { Device } from './device.js';
import type { GraphWorkspaceProject, ParameterEdit, PreparedRoute } from './graph-workspace.js';
import type { GraphEvent, EventAdmission } from './graph-host.js';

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
  readonly presentation?: Readonly<{
    readonly view: readonly Record<string, unknown>[];
    readonly webView?: Record<string, unknown>;
  }>;
  readonly state: GraphWorkspaceProject;
}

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

export interface CreateDevicePackageOptions {
  readonly packageId?: string;
  readonly packageVersion?: string;
  readonly bundle?: string;
  /** Previous project state to preserve stable node IDs and host parameter slot indices across re-exports. */
  readonly previous?: GraphWorkspaceProject;
}

export interface CreatePluginExportManifestOptions {
  readonly name: string;
  readonly id: string;
  readonly vendor?: string;
  readonly pluginVersion?: string;
  readonly category?: 'Fx' | 'Instrument';
  readonly package?: string;
  readonly editor?: 'auto' | 'native' | 'webview';
}

export interface PackageHost {
  readPublishedParameters?(): readonly ParameterEdit[] | Promise<readonly ParameterEdit[]>;
  setParameter(edit: ParameterEdit): Promise<void | boolean> | void | boolean;
  setRoute(route: PreparedRoute): Promise<void | boolean> | void | boolean;
  replaceGraph?(project: GraphWorkspaceProject): Promise<void | boolean> | void | boolean;
  setParameterBatch?(edits: readonly ParameterEdit[]): Promise<void | boolean> | void | boolean;
  sendEvent?(event: GraphEvent): void | Promise<EventAdmission | void>;
  encodePcmBase64?(samples: Float32Array | readonly number[]): string;
}

export interface PackageController {
  synchronizeParameters?(): Promise<GraphWorkspaceProject>;
  adoptPublishedParameters?(edits: readonly ParameterEdit[]): Promise<GraphWorkspaceProject>;
  toProject(): GraphWorkspaceProject;
  set?(path: string, value: number): Promise<GraphWorkspaceProject>;
}

export function createDevicePackage(
  deviceOrProject: Device | GraphWorkspaceProject | Pick<Device, 'toProjectJson'>,
  options?: CreateDevicePackageOptions,
): Promise<ProjectPackage>;
export function createPluginExportManifest(
  options: CreatePluginExportManifestOptions,
): PluginExportManifest;
export function readProjectPackage(input: string | ProjectPackage): Promise<ProjectPackage>;
export function instantiateProjectPackage<T extends PackageController = PackageController>(
  input: string | ProjectPackage,
  host: PackageHost,
): Promise<{
  package: ProjectPackage;
  controller: T;
}>;
export function saveProjectPackage(
  packaged: ProjectPackage,
  project: GraphWorkspaceProject,
): ProjectPackage;
