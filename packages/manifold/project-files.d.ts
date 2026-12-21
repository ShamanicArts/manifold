import type { ProjectFile, ProjectFileInfo } from './live-project.js';
/** Manifold helper function `projectFilePath` (project file path). */
export function projectFilePath(path: string): string;
/** Manifold helper function `projectFileType` (project file type). */
export function projectFileType(path: string): { mediaType: string; encoding: 'utf8' | 'base64' };
/** Validate Project Files. */
export function validateProjectFiles(entries?: ProjectFile[]): ProjectFile[];
/** Manifold helper function `projectFileManifest` (project file manifest). */
export function projectFileManifest(
  files: ProjectFile[],
  source: string,
  presentation?: string | null,
): ProjectFileInfo[];
/** Manifold helper function `projectFileDataUrl` (project file data url). */
export function projectFileDataUrl(file: ProjectFile): string;
