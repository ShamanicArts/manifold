// @ts-self-types="./package.d.ts"
import { GraphWorkspace } from './graph-workspace.js';
import { isDevice, lowerDevice } from './device.js';

const PACKAGE_KEYS = ['format', 'schemaVersion', 'packageId', 'packageVersion', 'control', 'state'];
const CONTROL_KEYS = ['language', 'format', 'bundle', 'sha256'];
const exactKeys = (value, keys) =>
  value &&
  typeof value === 'object' &&
  !Array.isArray(value) &&
  Object.keys(value).length === keys.length &&
  keys.every((key) => Object.hasOwn(value, key));
const label = (value) =>
  typeof value === 'string' &&
  value.length > 0 &&
  value.length <= 128 &&
  /^[A-Za-z0-9._-]+$/.test(value);
const fail = (message) => {
  throw new TypeError(`Invalid Manifold package: ${message}`);
};

export const PORTABLE_CONTROLLER_BUNDLE = `var ManifoldProject = (() => {
  function makeController(host, initial) {
    let doc = structuredClone(initial);
    return {
      toProject() { return doc; },
      presentation() { return { graph: doc, parameters: doc.endpoints || [] }; },
      async set(path, value) {
        const ep = (doc.endpoints || []).find(e => e.path === path);
        if (!ep) throw new Error('unknown path: ' + path);
        const accepted = await host.setParameter({ nodeId: ep.nodeId, id: ep.id, value });
        if (!accepted) throw new Error('rejected: ' + path);
        const entry = doc.signal.initialParameters.find(p => p.nodeId === ep.nodeId && p.id === ep.id);
        if (entry) entry.value = value;
        else doc.signal.initialParameters.push({ nodeId: ep.nodeId, id: ep.id, value });
        return doc;
      },
      adoptPublishedParameters(edits) {
        for (const edit of edits) {
          const entry = doc.signal.initialParameters.find(p => p.nodeId === edit.nodeId && p.id === edit.id);
          if (entry) entry.value = edit.value;
          else doc.signal.initialParameters.push(edit);
        }
        return doc;
      },
    };
  }
  return {
    createProject() { throw new Error('saved state required'); },
    restoreProject(host, saved) { return makeController(host, saved); },
  };
})();
`;

async function sha256Hex(text) {
  const bytes = new TextEncoder().encode(text);
  const digest = await crypto.subtle.digest('SHA-256', bytes);
  return Array.from(new Uint8Array(digest), (byte) => byte.toString(16).padStart(2, '0')).join('');
}

/** Package any Manifold Device (or validated project JSON) into a portable manifold.package v1 document. */
export async function createDevicePackage(
  deviceOrProject,
  { packageId, packageVersion = '0.1.0', bundle = PORTABLE_CONTROLLER_BUNDLE, previous } = {},
) {
  let state, presentation;
  let inferredId = 'device';
  if (isDevice(deviceOrProject)) {
    const lowered = lowerDevice(deviceOrProject, previous ? { previous } : undefined);
    state = lowered.project;
    presentation = {
      view: lowered.view,
      ...(lowered.theme ? { theme: lowered.theme } : {}),
      ...(lowered.webView ? { webView: lowered.webView } : {}),
    };
    inferredId = lowered.identity?.id ?? deviceOrProject.id ?? inferredId;
  } else if (deviceOrProject && typeof deviceOrProject.toProjectJson === 'function') {
    state = JSON.parse(deviceOrProject.toProjectJson());
    // Includes live players and Devices from a separate npm installation.
    presentation = deviceOrProject.toPresentation?.();
    inferredId = deviceOrProject.id ?? inferredId;
  } else if (deviceOrProject && typeof deviceOrProject === 'object') {
    state = structuredClone(deviceOrProject);
    inferredId = deviceOrProject.id ?? inferredId;
  } else {
    fail('expected a Device or project object');
  }

  if (state && typeof state === 'object' && !('stateVersion' in state)) {
    state = { stateVersion: 1, ...state };
  }
  const sanitizedId =
    String(packageId ?? `arts.shamanic.manifold.${inferredId}`)
      .replace(/[^A-Za-z0-9._-]+/g, '-')
      .replace(/^-+|-+$/g, '') || 'arts.shamanic.manifold.device';
  const doc = {
    format: 'manifold.package',
    schemaVersion: 1,
    packageId: sanitizedId,
    packageVersion: String(packageVersion),
    control: {
      language: 'javascript',
      format: 'iife',
      bundle: String(bundle),
      sha256: await sha256Hex(String(bundle)),
    },
    ...(presentation ? { presentation } : {}),
    state,
  };
  return await readProjectPackage(doc);
}

/** Create a validated manifold.plugin-export v1 manifest matching build/plugin-export.rs. */
export function createPluginExportManifest({
  name,
  id,
  vendor = 'Shamanic Arts',
  pluginVersion = '0.1.0',
  category = 'Fx',
  package: packageFile = 'project.package.json',
  editor = 'auto',
}) {
  const checkLabel = (key, value) => {
    const str = String(value ?? '').trim();
    if (!str || str.length >= 120 || str.includes('\0')) {
      throw new TypeError(`Invalid plugin export ${key}: "${str}"`);
    }
    return str;
  };
  const cleanName = checkLabel('name', name);
  const cleanId = checkLabel('id', id);
  if (!/^[A-Za-z0-9._-]+$/.test(cleanId)) {
    throw new TypeError(
      `Invalid plugin export id "${cleanId}": use only ASCII letters, digits, '.', '-', '_'`,
    );
  }
  const cleanVendor = checkLabel('vendor', vendor);
  const cleanVersion = checkLabel('pluginVersion', pluginVersion);
  const cleanCategory = checkLabel('category', category);
  if (cleanCategory !== 'Fx' && cleanCategory !== 'Instrument') {
    throw new TypeError(
      `Invalid plugin export category "${cleanCategory}": expected "Fx" or "Instrument"`,
    );
  }
  const cleanPackage = checkLabel('package', packageFile);
  if (!['auto', 'native', 'webview'].includes(editor)) {
    throw new TypeError(
      `Invalid plugin export editor "${editor}": expected auto, native or webview`,
    );
  }
  return {
    format: 'manifold.plugin-export',
    version: 1,
    name: cleanName,
    id: cleanId,
    vendor: cleanVendor,
    pluginVersion: cleanVersion,
    category: cleanCategory,
    package: cleanPackage,
    // auto: native egui face unless the device authors a webView face.
    ...(editor === 'auto' ? {} : { editor }),
  };
}

/** Validate a self-contained controller and project state before importing code. */
export async function readProjectPackage(input) {
  let value;
  try {
    value = typeof input === 'string' ? JSON.parse(input) : input;
  } catch {
    fail('JSON');
  }
  if (
    !exactKeys(
      value,
      value && Object.hasOwn(value, 'presentation')
        ? [...PACKAGE_KEYS, 'presentation']
        : PACKAGE_KEYS,
    ) ||
    value.format !== 'manifold.package' ||
    value.schemaVersion !== 1 ||
    !label(value.packageId) ||
    !label(value.packageVersion)
  )
    fail('manifest');
  if (Object.hasOwn(value, 'presentation')) {
    const face = value.presentation;
    if (!Array.isArray(face?.view)) fail('presentation');
    const custom = Object.hasOwn(face, 'webView');
    const themed = Object.hasOwn(face, 'theme');
    const allowed = ['view', ...(themed ? ['theme'] : []), ...(custom ? ['webView'] : [])];
    const validTheme =
      !themed ||
      (typeof face.theme === 'string' && face.theme.trim().length > 0) ||
      (face.theme && typeof face.theme === 'object' && !Array.isArray(face.theme));
    if (!exactKeys(face, allowed) || !validTheme) fail('presentation');
    if (custom) {
      const { validateWebView } = await import('./web-view.js');
      if (!validateWebView(face.webView)) fail('presentation');
    }
  }
  const control = value.control;
  if (
    !exactKeys(control, CONTROL_KEYS) ||
    control.language !== 'javascript' ||
    control.format !== 'iife' ||
    typeof control.bundle !== 'string' ||
    !/^[a-fA-F0-9]{64}$/.test(control.sha256)
  )
    fail('control entry');
  const bytes = new TextEncoder().encode(control.bundle);
  if (!bytes.length) fail('control bundle size');
  const digest = await crypto.subtle.digest('SHA-256', bytes);
  const actual = Array.from(new Uint8Array(digest), (byte) =>
    byte.toString(16).padStart(2, '0'),
  ).join('');
  if (actual !== control.sha256.toLowerCase()) fail('controller hash');
  GraphWorkspace.fromProject(value.state);
  return value;
}

/** Import the same bundled author module used by native PsychoScript hosts. */
export async function instantiateProjectPackage(input, host) {
  const packaged = await readProjectPackage(input);
  const source = `${packaged.control.bundle}\nexport default ManifoldProject;`;
  const url = URL.createObjectURL(new Blob([source], { type: 'text/javascript' }));
  let module;
  try {
    module = await import(/* @vite-ignore */ url);
  } finally {
    URL.revokeObjectURL(url);
  }
  if (typeof module.default?.restoreProject !== 'function') fail('restoreProject entry');
  const controller = module.default.restoreProject(host, structuredClone(packaged.state));
  if (typeof controller?.toProject !== 'function') {
    fail('project controller');
  }
  const expected = GraphWorkspace.fromProject(packaged.state).toProject();
  if (JSON.stringify(controller.toProject()) !== JSON.stringify(expected)) {
    fail('restored graph differs from saved state');
  }
  return { package: packaged, controller };
}

export function saveProjectPackage(packaged, project) {
  GraphWorkspace.fromProject(project);
  return { ...packaged, state: structuredClone(project) };
}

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
} from './export-prebuilt.js';
