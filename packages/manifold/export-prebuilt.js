// @ts-self-types="./export-prebuilt.d.ts"
// Zero-Rust prebuilt plugin shell stamping primitives (portable: browser, WebView, Node, Deno, Bun).

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/** 20-byte trailer magic matching `manifold_plugin_host::product::TRAILER_MAGIC`. */
export const MANIFOLD_EXPORT_TRAILER_MAGIC = new Uint8Array([
  0x4d, 0x41, 0x4e, 0x49, 0x46, 0x4f, 0x4c, 0x44, 0x5f, 0x45, 0x58, 0x50, 0x4f, 0x52, 0x54, 0x5f,
  0x56, 0x31, 0x00, 0x00,
]);

/** Footer length: manifestLen (u64 LE) + packageLen (u64 LE) + 20-byte magic = 36 bytes. */
export const MANIFOLD_EXPORT_TRAILER_FOOTER_BYTES = 8 + 8 + MANIFOLD_EXPORT_TRAILER_MAGIC.length;

const MAX_MANIFEST_BYTES = 1024 * 1024;
const MAX_PACKAGE_BYTES = 128 * 1024 * 1024;

function toUint8Array(input, label) {
  if (input instanceof Uint8Array) return input;
  if (input instanceof ArrayBuffer) return new Uint8Array(input);
  if (ArrayBuffer.isView(input)) {
    return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  }
  if (typeof input === 'string') return encoder.encode(input);
  if (input && typeof input === 'object') {
    return encoder.encode(JSON.stringify(input, null, 2) + '\n');
  }
  throw new TypeError(`Expected ${label} as object, JSON string, or Uint8Array`);
}

function bytesEqual(a, offsetA, b) {
  if (a.length - offsetA < b.length) return false;
  for (let i = 0; i < b.length; i++) {
    if (a[offsetA + i] !== b[i]) return false;
  }
  return true;
}

/**
 * Encode a `manifold.plugin-export` manifest and `manifold.package` into the
 * `MANIFOLD_EXPORT_V1` EOF binary trailer read by prebuilt Manifold CLAP/VST3 shells.
 */
export function encodeExportTrailer(manifest, pkg) {
  const manifestBytes = toUint8Array(manifest, 'manifest');
  const packageBytes = toUint8Array(pkg, 'package');
  if (manifestBytes.length === 0 || manifestBytes.length > MAX_MANIFEST_BYTES) {
    throw new RangeError(`Invalid export manifest byte length: ${manifestBytes.length}`);
  }
  if (packageBytes.length === 0 || packageBytes.length > MAX_PACKAGE_BYTES) {
    throw new RangeError(`Invalid export package byte length: ${packageBytes.length}`);
  }
  const parsedManifest = JSON.parse(decoder.decode(manifestBytes));
  if (parsedManifest?.format !== 'manifold.plugin-export' || parsedManifest?.version !== 1) {
    throw new TypeError('Expected a manifold.plugin-export v1 manifest');
  }

  const total = manifestBytes.length + packageBytes.length + MANIFOLD_EXPORT_TRAILER_FOOTER_BYTES;
  const out = new Uint8Array(total);
  out.set(manifestBytes, 0);
  out.set(packageBytes, manifestBytes.length);

  const view = new DataView(out.buffer, out.byteOffset, out.byteLength);
  const footerOffset = manifestBytes.length + packageBytes.length;
  view.setBigUint64(footerOffset, BigInt(manifestBytes.length), true);
  view.setBigUint64(footerOffset + 8, BigInt(packageBytes.length), true);
  out.set(MANIFOLD_EXPORT_TRAILER_MAGIC, footerOffset + 16);
  return out;
}

/**
 * Inspect and strip a `MANIFOLD_EXPORT_V1` EOF trailer from a stamped plugin binary.
 * Returns `null` when the binary is an unstamped shell (or compile-time exported binary).
 */
export function decodeExportTrailer(binary) {
  const bytes = toUint8Array(binary, 'binary');
  if (bytes.length < MANIFOLD_EXPORT_TRAILER_FOOTER_BYTES) return null;
  const footerOffset = bytes.length - MANIFOLD_EXPORT_TRAILER_FOOTER_BYTES;
  if (!bytesEqual(bytes, footerOffset + 16, MANIFOLD_EXPORT_TRAILER_MAGIC)) return null;

  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const manifestLenBig = view.getBigUint64(footerOffset, true);
  const packageLenBig = view.getBigUint64(footerOffset + 8, true);
  if (
    manifestLenBig === 0n ||
    manifestLenBig > BigInt(MAX_MANIFEST_BYTES) ||
    packageLenBig === 0n ||
    packageLenBig > BigInt(MAX_PACKAGE_BYTES)
  ) {
    return null;
  }
  const manifestLen = Number(manifestLenBig);
  const packageLen = Number(packageLenBig);
  const payloadLen = manifestLen + packageLen;
  if (payloadLen > footerOffset) return null;

  const payloadStart = footerOffset - payloadLen;
  const shellBytes = bytes.subarray(0, payloadStart);
  const manifestBytes = bytes.subarray(payloadStart, payloadStart + manifestLen);
  const packageBytes = bytes.subarray(payloadStart + manifestLen, footerOffset);
  const manifest = JSON.parse(decoder.decode(manifestBytes));
  const pkg = JSON.parse(decoder.decode(packageBytes));
  return { shellBytes, manifestBytes, packageBytes, manifest, pkg };
}

/**
 * Stamp a single-file Linux or Windows `.clap` shell binary with a Device manifest + package.
 * Idempotent: re-stamping an already-stamped `.clap` replaces its existing trailer cleanly,
 * allowing any Manifold plugin to export new standalone plugins from a copy of its own binary.
 */
export function stampClapBinary(shellBinary, manifest, pkg) {
  const raw = toUint8Array(shellBinary, 'shell binary');
  const existing = decodeExportTrailer(raw);
  const baseShell = existing ? existing.shellBytes : raw;
  const trailer = encodeExportTrailer(manifest, pkg);
  const out = new Uint8Array(baseShell.length + trailer.length);
  out.set(baseShell, 0);
  out.set(trailer, baseShell.length);
  return out;
}

/** Build a macOS `Contents/Info.plist` XML document for a `.clap` or `.vst3` bundle. */
export function plistXml(manifest, ext, executableName) {
  const esc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>${esc(executableName)}</string>
  <key>CFBundleIdentifier</key><string>${esc(manifest.id)}.${esc(ext)}</string>
  <key>CFBundleName</key><string>${esc(manifest.name)}</string>
  <key>CFBundlePackageType</key><string>BNDL</string>
  <key>CFBundleVersion</key><string>${esc(manifest.pluginVersion)}</string>
  <key>CFBundleShortVersionString</key><string>${esc(manifest.pluginVersion)}</string>
</dict>
</plist>
`;
}

/**
 * Produce the virtual file entries (`Contents/Resources/export.json`,
 * `Contents/Resources/<package>`, and optional `Contents/Info.plist`) required to stamp a
 * `.vst3` bundle (all OSes) or macOS `.clap` bundle with zero Rust compilation.
 */
export function createBundlePayloadFiles(manifest, pkg, options = {}) {
  const manifestBytes = toUint8Array(manifest, 'manifest');
  const packageBytes = toUint8Array(pkg, 'package');
  const parsedManifest = JSON.parse(decoder.decode(manifestBytes));
  if (parsedManifest?.format !== 'manifold.plugin-export' || parsedManifest?.version !== 1) {
    throw new TypeError('Expected a manifold.plugin-export v1 manifest');
  }
  const packageFile = String(parsedManifest.package || 'project.package.json');
  const files = {
    'Contents/Resources/export.json': manifestBytes,
    [`Contents/Resources/${packageFile}`]: packageBytes,
  };
  if (options?.plist) {
    const ext = String(options.plist.ext || 'vst3');
    const executableName = String(options.plist.executableName || parsedManifest.name);
    files['Contents/Info.plist'] = encoder.encode(plistXml(parsedManifest, ext, executableName));
  }
  return files;
}

const PREBUILT_TARGETS = Object.freeze([
  'x86_64-unknown-linux-gnu',
  'aarch64-unknown-linux-gnu',
  'aarch64-apple-darwin',
  'x86_64-apple-darwin',
  'x86_64-pc-windows-msvc',
]);

/** Canonical standard WebView editor filenames bundled into prebuilt plugin exports. */
export const EDITOR_ASSET_FILENAMES = Object.freeze([
  'index.html',
  'editor.js',
  'editor.css',
  'modules.json',
]);

/** Sanitize a plugin display name into a portable bundle/binary filename stem. */
export function sanitizePluginBundleName(name) {
  return (
    String(name ?? '')
      .replace(/[^A-Za-z0-9 _-]+/g, '')
      .trim() || 'ManifoldPlugin'
  );
}

/**
 * Assemble the complete virtual file tree (`{ [relativePath]: { bytes: Uint8Array, mode: number } }`)
 * for a zero-Rust prebuilt CLAP and/or VST3 plugin export on Linux, macOS, or Windows.
 *
 * Portable across browsers, WebViews, Node, Deno, and Bun (zero filesystem dependencies) so
 * CLI `manifold export --prebuilt` and client-side browser exporters share one layout contract.
 */
export function assemblePrebuiltBundleFiles({
  manifest,
  pkg,
  target,
  wantClap,
  wantVst3,
  includeEditor,
  shells = {},
  editorAssets = null,
} = {}) {
  if (typeof target !== 'string' || !target) {
    throw new TypeError('assemblePrebuiltBundleFiles requires a target triple string');
  }
  const manifestBytes = toUint8Array(manifest, 'manifest');
  const packageBytes = toUint8Array(pkg, 'package');
  const parsedManifest = JSON.parse(decoder.decode(manifestBytes));
  if (parsedManifest?.format !== 'manifold.plugin-export' || parsedManifest?.version !== 1) {
    throw new TypeError('Expected a manifold.plugin-export v1 manifest');
  }

  const isLinux = target.includes('linux');
  const isApple = target.includes('apple');
  const isWindows = target.includes('windows');
  if (!isLinux && !isApple && !isWindows) {
    throw new RangeError(`Unsupported prebuilt target triple: ${target}`);
  }

  const safeName = sanitizePluginBundleName(parsedManifest.name);
  const buildClap = wantClap ?? Boolean(shells?.clap);
  const buildVst3 = wantVst3 ?? Boolean(shells?.vst3);
  const withEditor = includeEditor ?? Boolean(editorAssets && Object.keys(editorAssets).length > 0);

  if (withEditor) {
    const missing = EDITOR_ASSET_FILENAMES.filter((file) => !editorAssets?.[file]);
    if (missing.length > 0) {
      throw new Error(`Missing WebView editor assets for prebuilt export: ${missing.join(', ')}`);
    }
  }

  const files = {};
  const artifacts = {};
  const assetDirs = new Set();
  const putFile = (relPath, raw, mode = 0o644) => {
    files[relPath] = { bytes: toUint8Array(raw, relPath), mode };
  };

  if (buildClap) {
    if (!shells?.clap) {
      throw new Error(`Prebuilt CLAP shell bytes required for target ${target}.`);
    }
    if (isLinux) {
      const clapPath = `${safeName}.clap`;
      putFile(clapPath, stampClapBinary(shells.clap, manifestBytes, packageBytes), 0o755);
      artifacts.clap = clapPath;
      if (withEditor) {
        if (shells.editorBin) putFile('manifold-editor', shells.editorBin, 0o755);
        assetDirs.add('assets');
      }
    } else if (isApple) {
      const bundle = `${safeName}.clap`;
      putFile(`${bundle}/Contents/MacOS/${safeName}`, shells.clap, 0o755);
      const payloadFiles = createBundlePayloadFiles(manifestBytes, packageBytes, {
        plist: { ext: 'clap', executableName: safeName },
      });
      for (const [relPath, bytes] of Object.entries(payloadFiles)) {
        putFile(`${bundle}/${relPath}`, bytes, 0o644);
      }
      artifacts.clap = bundle;
      if (withEditor) assetDirs.add(`${bundle}/Contents/Resources/assets`);
    } else {
      const clapPath = `${safeName}.clap`;
      putFile(clapPath, stampClapBinary(shells.clap, manifestBytes, packageBytes), 0o644);
      artifacts.clap = clapPath;
      if (withEditor) {
        assetDirs.add('assets');
        if (shells.webView2Loader) {
          putFile('WebView2Loader.dll', shells.webView2Loader, 0o644);
        }
      }
    }
  }

  if (buildVst3) {
    if (!shells?.vst3) {
      throw new Error(`Prebuilt VST3 shell bytes required for target ${target}.`);
    }
    const vstBundle = `${safeName}.vst3`;
    const moduleDir = isLinux
      ? target.startsWith('aarch64')
        ? 'aarch64-linux'
        : 'x86_64-linux'
      : isApple
        ? 'MacOS'
        : 'x86_64-win';
    const moduleFile = isLinux ? `${safeName}.so` : isApple ? safeName : `${safeName}.vst3`;
    const binPrefix = `${vstBundle}/Contents/${moduleDir}`;
    putFile(`${binPrefix}/${moduleFile}`, shells.vst3, isLinux || isApple ? 0o755 : 0o644);

    const payloadFiles = createBundlePayloadFiles(
      manifestBytes,
      packageBytes,
      isApple ? { plist: { ext: 'vst3', executableName: safeName } } : undefined,
    );
    for (const [relPath, bytes] of Object.entries(payloadFiles)) {
      putFile(`${vstBundle}/${relPath}`, bytes, 0o644);
    }
    if (withEditor && isLinux && shells.editorBin) {
      putFile(`${binPrefix}/manifold-editor`, shells.editorBin, 0o755);
    }
    if (withEditor && isWindows && shells.webView2Loader) {
      putFile(`${binPrefix}/WebView2Loader.dll`, shells.webView2Loader, 0o644);
    }
    if (withEditor) assetDirs.add(`${vstBundle}/Contents/Resources/assets`);
    artifacts.vst3 = vstBundle;
  }

  if (withEditor && editorAssets) {
    for (const dir of assetDirs) {
      for (const file of EDITOR_ASSET_FILENAMES) {
        putFile(`${dir}/${file}`, editorAssets[file], 0o644);
      }
    }
  }

  return { safeName, target, artifacts, files };
}

/** Canonical Rust target triples published as prebuilt plugin shells on GitHub Releases. */
export function supportedPrebuiltTargets() {
  return PREBUILT_TARGETS;
}

/** Release archive filename for a prebuilt plugin shell bundle. */
export function prebuiltShellAssetName(version, target) {
  const cleanVer = String(version).replace(/^v/, '');
  return `manifold-shell-v${cleanVer}-${String(target)}.tar.gz`;
}

/** GitHub Releases download URL for a prebuilt plugin shell archive. */
export function prebuiltShellDownloadUrl(version, target, repo = 'ShamanicArts/manifold') {
  const cleanVer = String(version).replace(/^v/, '');
  return `https://github.com/${repo}/releases/download/v${cleanVer}/${prebuiltShellAssetName(cleanVer, target)}`;
}
