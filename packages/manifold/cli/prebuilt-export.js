// Zero-Rust prebuilt shell resolution and stamping for `manifold export --prebuilt`.
import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { chmod, cp, mkdir, readFile, rm, stat, writeFile } from 'node:fs/promises';
import { homedir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import {
  EDITOR_ASSET_FILENAMES,
  assemblePrebuiltBundleFiles,
  prebuiltShellAssetName,
  prebuiltShellDownloadUrl,
} from '../export-prebuilt.js';

/**
 * Ad-hoc codesign a macOS `.clap` or `.vst3` bundle after its payload or
 * `Info.plist` has been mutated so Gatekeeper does not reject it as damaged.
 *
 * Returns `{ signed: true, skipped: false }` on macOS and a non-fatal
 * `{ signed: false, skipped: true }` note on other hosts.
 */
export function adHocCodesignMacBundle(bundlePath, opts = {}) {
  const platform = opts.platform ?? process.platform;
  const run = opts.runner ?? opts.execFileSync ?? execFileSync;
  const note = opts.warn ?? opts.log ?? ((message) => console.error(message));
  if (platform !== 'darwin') {
    note(
      `Note: ${bundlePath} was modified on ${platform}. On macOS, run: ` +
        `codesign --force --deep --sign - ${bundlePath}`,
    );
    return { signed: false, skipped: true };
  }
  const args = ['--force', '--deep', '--sign', '-', bundlePath];
  if (opts.execOptions) {
    run('codesign', args, opts.execOptions);
  } else {
    run('codesign', args);
  }
  return { signed: true, skipped: false };
}

/** Detect the current host Rust target triple without needing `rustc` on PATH. */
export function detectHostTarget() {
  if (process.platform === 'linux') {
    return process.arch === 'arm64' ? 'aarch64-unknown-linux-gnu' : 'x86_64-unknown-linux-gnu';
  }
  if (process.platform === 'darwin') {
    return process.arch === 'arm64' ? 'aarch64-apple-darwin' : 'x86_64-apple-darwin';
  }
  if (process.platform === 'win32') {
    return 'x86_64-pc-windows-msvc';
  }
  throw new Error(
    `Unsupported host platform "${process.platform}/${process.arch}" for prebuilt export.`,
  );
}

/** Resolve prebuilt shell binary paths inside a shell directory (supports release and Cargo layouts). */
export function resolveShellFiles(shellDir, target) {
  const dir = resolve(shellDir);
  const isLinux = target.includes('linux');
  const isApple = target.includes('apple');
  const isWindows = target.includes('windows');

  const pick = (candidates) => {
    for (const rel of candidates) {
      const full = join(dir, rel);
      if (existsSync(full)) return full;
    }
    return null;
  };

  const clap = pick(
    isLinux
      ? ['manifold.clap', 'libmanifold_clap.so', 'Manifold.clap']
      : isApple
        ? ['manifold.clap.dylib', 'libmanifold_clap.dylib']
        : ['manifold.clap.dll', 'manifold_clap.dll', 'Manifold.clap'],
  );
  const vst3 = pick(
    isLinux
      ? ['manifold.vst3.so', 'libmanifold_vst3.so', 'Manifold.so']
      : isApple
        ? ['manifold.vst3.dylib', 'libmanifold_vst3.dylib']
        : ['manifold.vst3.dll', 'manifold_vst3.dll', 'Manifold.vst3'],
  );
  const editorBin = isLinux ? pick(['manifold-editor']) : null;
  const webView2Loader = isWindows ? pick(['WebView2Loader.dll']) : null;
  const assetsDir = pick(['assets', 'editor']);
  return { dir, clap, vst3, editorBin, webView2Loader, assetsDir };
}

function defaultShellCacheDir(version, target) {
  const base = process.env.MANIFOLD_SHELL_CACHE_DIR
    ? resolve(process.env.MANIFOLD_SHELL_CACHE_DIR)
    : join(homedir(), '.cache', 'manifold', 'shells');
  const cleanVer = String(version).replace(/^v/, '');
  return join(base, `v${cleanVer}`, target);
}

/** Ensure prebuilt shells for `(version, target)` are present locally, downloading & caching if needed. */
export async function ensurePrebuiltShells({
  version,
  target,
  shellDir,
  wantClap,
  wantVst3,
  repo = 'ShamanicArts/manifold',
  quiet = false,
}) {
  const explicitDir = shellDir || process.env.MANIFOLD_SHELL_DIR;
  if (explicitDir) {
    const found = resolveShellFiles(explicitDir, target);
    if (wantClap && !found.clap) {
      throw new Error(`Prebuilt CLAP shell not found in ${found.dir} for target ${target}.`);
    }
    if (wantVst3 && !found.vst3) {
      throw new Error(`Prebuilt VST3 shell not found in ${found.dir} for target ${target}.`);
    }
    return found;
  }

  const cacheDir = defaultShellCacheDir(version, target);
  const cached = resolveShellFiles(cacheDir, target);
  if ((!wantClap || cached.clap) && (!wantVst3 || cached.vst3)) {
    return cached;
  }

  const url = prebuiltShellDownloadUrl(version, target, repo);
  if (!quiet) {
    console.error(
      `Downloading prebuilt Manifold shells (${prebuiltShellAssetName(version, target)})...`,
    );
  }
  const response = await fetch(url, {
    headers: { 'User-Agent': `manifold-cli/${version}` },
    redirect: 'follow',
  });
  if (!response.ok) {
    throw new Error(
      `Prebuilt Manifold shell archive not available at ${url} (HTTP ${response.status}). ` +
        `Pass --shell-dir <dir> with local shells, or install Rust (https://rustup.rs) and pass --compile.`,
    );
  }
  const archiveBytes = new Uint8Array(await response.arrayBuffer());
  await mkdir(cacheDir, { recursive: true });
  const archivePath = join(cacheDir, prebuiltShellAssetName(version, target));
  await writeFile(archivePath, archiveBytes);
  try {
    execFileSync('tar', ['-xzf', archivePath, '-C', cacheDir], { stdio: 'pipe' });
  } finally {
    await rm(archivePath, { force: true });
  }

  const extracted = resolveShellFiles(cacheDir, target);
  if (wantClap && !extracted.clap) {
    throw new Error(`Downloaded shell archive ${url} did not contain a CLAP shell for ${target}.`);
  }
  if (wantVst3 && !extracted.vst3) {
    throw new Error(`Downloaded shell archive ${url} did not contain a VST3 shell for ${target}.`);
  }
  return extracted;
}

/**
 * Stamp prebuilt generic Manifold CLAP and/or VST3 shells with a Device manifest + package.
 * Requires ZERO Rust toolchain (`rustc`/`cargo`) and completes in milliseconds.
 */
export async function stampPrebuiltExport({
  manifest,
  pkg,
  outDir,
  target,
  wantClap,
  wantVst3,
  includeEditor,
  webDist,
  shells,
  install = false,
}) {
  const t0 = performance.now();
  const isLinux = target.includes('linux');
  const isApple = target.includes('apple');
  const isWindows = target.includes('windows');

  await mkdir(outDir, { recursive: true });
  const effectiveWebDist =
    webDist && EDITOR_ASSET_FILENAMES.every((f) => existsSync(join(webDist, f)))
      ? webDist
      : shells.assetsDir &&
          EDITOR_ASSET_FILENAMES.every((f) => existsSync(join(shells.assetsDir, f)))
        ? shells.assetsDir
        : null;

  if (includeEditor && !effectiveWebDist) {
    throw new Error(
      'Missing WebView editor assets for prebuilt export. Pass --editor native or provide assets/ in --shell-dir.',
    );
  }

  const shellBytes = {
    clap: wantClap && shells.clap ? await readFile(shells.clap) : null,
    vst3: wantVst3 && shells.vst3 ? await readFile(shells.vst3) : null,
    editorBin:
      includeEditor && isLinux && shells.editorBin ? await readFile(shells.editorBin) : null,
    webView2Loader:
      includeEditor && isWindows && shells.webView2Loader
        ? await readFile(shells.webView2Loader)
        : null,
  };

  let editorAssets = null;
  if (includeEditor && effectiveWebDist) {
    editorAssets = {};
    for (const file of EDITOR_ASSET_FILENAMES) {
      editorAssets[file] = await readFile(join(effectiveWebDist, file));
    }
  }

  const assembled = assemblePrebuiltBundleFiles({
    manifest,
    pkg,
    target,
    wantClap,
    wantVst3,
    includeEditor,
    shells: shellBytes,
    editorAssets,
  });

  const safeName = assembled.safeName;
  const artifacts = {};
  if (assembled.artifacts.clap) artifacts.clap = join(outDir, assembled.artifacts.clap);
  if (assembled.artifacts.vst3) artifacts.vst3 = join(outDir, assembled.artifacts.vst3);

  for (const [relPath, entry] of Object.entries(assembled.files)) {
    const full = join(outDir, relPath);
    await mkdir(dirname(full), { recursive: true });
    await writeFile(full, entry.bytes);
    if ((entry.mode & 0o111) !== 0) {
      await chmod(full, entry.mode);
    }
  }

  if (isApple) {
    for (const bundle of [artifacts.clap, artifacts.vst3].filter(Boolean)) {
      adHocCodesignMacBundle(bundle);
    }
  }

  const buildMs = +(performance.now() - t0).toFixed(1);
  const linuxArchDir = target.startsWith('aarch64') ? 'aarch64-linux' : 'x86_64-linux';
  const artifactSizes = {};
  if (artifacts.clap && isLinux) artifactSizes.clap = (await stat(artifacts.clap)).size;
  if (artifacts.vst3 && isLinux) {
    artifactSizes.vst3 = (
      await stat(join(artifacts.vst3, 'Contents', linuxArchDir, `${safeName}.so`))
    ).size;
  }

  const installed = {};
  if (install) {
    const home = homedir();
    const winCommon = process.env.CommonProgramFiles || 'C:\\Program Files\\Common Files';
    const clapDir = isApple
      ? join(home, 'Library', 'Audio', 'Plug-Ins', 'CLAP')
      : isWindows
        ? join(winCommon, 'CLAP')
        : join(home, '.clap');
    const vst3Dir = isApple
      ? join(home, 'Library', 'Audio', 'Plug-Ins', 'VST3')
      : isWindows
        ? join(winCommon, 'VST3')
        : join(home, '.vst3');
    if (artifacts.clap) {
      await mkdir(clapDir, { recursive: true });
      const dst = join(clapDir, basename(artifacts.clap));
      if (isApple && existsSync(dst)) {
        await rm(dst, { recursive: true, force: true });
      }
      await cp(artifacts.clap, dst, { recursive: true, force: true });
      if ((isLinux || isWindows) && includeEditor) {
        const siblingEditor = join(outDir, 'manifold-editor');
        const siblingAssets = join(outDir, 'assets');
        const siblingLoader = join(outDir, 'WebView2Loader.dll');
        if (isLinux && existsSync(siblingEditor)) {
          await cp(siblingEditor, join(clapDir, 'manifold-editor'), { force: true });
        }
        if (existsSync(siblingAssets)) {
          await cp(siblingAssets, join(clapDir, 'assets'), { recursive: true, force: true });
        }
        if (isWindows && existsSync(siblingLoader)) {
          await cp(siblingLoader, join(clapDir, 'WebView2Loader.dll'), { force: true });
        }
      }
      installed.clap = dst;
    }
    if (artifacts.vst3) {
      await mkdir(vst3Dir, { recursive: true });
      const dst = join(vst3Dir, basename(artifacts.vst3));
      if (isApple && existsSync(dst)) {
        await rm(dst, { recursive: true, force: true });
      }
      await cp(artifacts.vst3, dst, { recursive: true, force: true });
      installed.vst3 = dst;
    }
  }

  return { buildMs, artifacts, artifactSizes, installed, shellDir: shells.dir };
}
