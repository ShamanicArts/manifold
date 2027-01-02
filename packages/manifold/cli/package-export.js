// `manifold package` and `manifold export`: device packages and native CLAP/VST3 builds.
import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { chmod, copyFile, cp, mkdir, readFile, rm, stat, writeFile } from 'node:fs/promises';
import { homedir } from 'node:os';
import { basename, dirname, extname, join, resolve } from 'node:path';
import { lowerDevice } from '../device.js';
import {
  PORTABLE_CONTROLLER_BUNDLE,
  createDevicePackage,
  createPluginExportManifest,
  readProjectPackage,
} from '../package.js';
import { resolveRequiredPackIds } from '../pack-manifest.js';
import { PKG_DIR, PKG_META } from './shared.js';
import { loadDeviceModule } from './args.js';
import {
  adHocCodesignMacBundle,
  detectHostTarget,
  ensurePrebuiltShells,
  stampPrebuiltExport,
} from './prebuilt-export.js';

export { adHocCodesignMacBundle };

async function buildPackageData(devicePath, outDir, flags) {
  const { abs, device, foreignDevice, project: rawProject } = await loadDeviceModule(devicePath);
  const loaded = device ?? foreignDevice ?? rawProject;
  let previous;
  const previousPath = flags.previous
    ? resolve(String(flags.previous))
    : join(outDir, 'project.package.json');
  if (existsSync(previousPath)) {
    try {
      const prior = await readProjectPackage(JSON.parse(await readFile(previousPath, 'utf8')));
      previous = prior.state;
    } catch {
      if (flags.previous) throw new Error(`Invalid --previous package: ${previousPath}`);
    }
  }
  const lowered = device ? lowerDevice(device, previous ? { previous } : undefined) : null;
  const project = lowered ? lowered.project : rawProject;
  const identity =
    lowered?.identity ??
    (foreignDevice
      ? { id: foreignDevice.id, name: foreignDevice.name }
      : { id: project?.id ?? 'device', name: project?.name ?? basename(abs, extname(abs)) });

  const hasMidi = Boolean((project?.signal?.nodes ?? []).some((n) => n.type === 'midi-input'));
  const slug =
    String(identity.id || 'device')
      .replace(/[^A-Za-z0-9._-]+/g, '-')
      .replace(/^-+|-+$/g, '') || 'device';
  const name = String(flags.name ?? identity.name ?? slug).trim();
  const id = String(flags.id ?? `arts.shamanic.manifold.${slug}`).trim();
  const vendor = String(flags.vendor ?? 'Shamanic Arts').trim();
  const pluginVersion = String(flags['plugin-version'] ?? flags.version ?? '0.1.0').trim();
  const category = String(flags.category ?? (hasMidi ? 'Instrument' : 'Fx')).trim();

  const pkg = await createDevicePackage(loaded, {
    packageId: id,
    packageVersion: pluginVersion,
    previous,
  });
  const packageFile = 'project.package.json';
  const manifest = createPluginExportManifest({
    name,
    id,
    vendor,
    pluginVersion,
    category,
    package: packageFile,
    editor: String(flags.editor ?? 'auto'),
  });

  const packagePath = join(outDir, packageFile);
  const manifestPath = join(outDir, 'export.json');
  return {
    outDir,
    pkg,
    packagePath,
    manifestPath,
    manifest,
    nodes: pkg.state.signal.nodes.length,
    connections: pkg.state.signal.connections.length,
    controls: (pkg.state.endpoints ?? []).length,
  };
}

async function writePackageFiles(devicePath, outDir, flags) {
  const built = await buildPackageData(devicePath, outDir, flags);
  await mkdir(outDir, { recursive: true });
  await writeFile(built.packagePath, JSON.stringify(built.pkg, null, 2) + '\n');
  await writeFile(built.manifestPath, JSON.stringify(built.manifest, null, 2) + '\n');
  return built;
}

function findManifoldRepo(explicitRepo) {
  const candidates = [];
  if (explicitRepo) candidates.push(resolve(String(explicitRepo)));
  if (process.env.MANIFOLD_REPO) candidates.push(resolve(process.env.MANIFOLD_REPO));
  // Walk up from installed package dir (when local) and current working directory
  for (let start of [PKG_DIR, process.cwd()].filter(Boolean)) {
    let cur = resolve(start);
    for (let depth = 0; depth < 6; depth++) {
      candidates.push(cur);
      const parent = dirname(cur);
      if (parent === cur) break;
      cur = parent;
    }
  }
  for (const dir of candidates) {
    if (
      existsSync(join(dir, 'Cargo.toml')) &&
      existsSync(join(dir, 'build', 'plugin-export.rs')) &&
      existsSync(join(dir, 'crates', 'manifold-clap', 'Cargo.toml'))
    ) {
      return dir;
    }
  }
  return null;
}

function plistXml(manifest, ext, executableName) {
  const esc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>${esc(executableName)}</string>
  <key>CFBundleIdentifier</key><string>${esc(manifest.id)}.${ext}</string>
  <key>CFBundleName</key><string>${esc(manifest.name)}</string>
  <key>CFBundlePackageType</key><string>BNDL</string>
  <key>CFBundleVersion</key><string>${esc(manifest.pluginVersion)}</string>
  <key>CFBundleShortVersionString</key><string>${esc(manifest.pluginVersion)}</string>
</dict>
</plist>
`;
}

const PACK_FEATURES = [
  'fx',
  'synth',
  'spatial',
  'daw',
  'compose',
  'spectral',
  'main',
  'sampler',
  'looper',
  'tape',
  'neural',
  'drumform',
  'ydsp',
];

/** `pack-*` Cargo features to link, or null for the default (every pack). */
function packFeatures(choice, graph) {
  const value = String(choice ?? 'auto').trim();
  if (value === 'all') return null;
  if (value === 'auto') {
    const ids = resolveRequiredPackIds(graph);
    return ids && ids.map((id) => 'pack-' + id.replace(/^manifold-/, ''));
  }
  const names = value
    .split(',')
    .map((name) => name.trim().replace(/^(manifold-|pack-)/, ''))
    .filter(Boolean);
  for (const name of names) {
    if (!PACK_FEATURES.includes(name))
      throw new Error(`Unknown pack "${name}". Expected all, auto or ${PACK_FEATURES.join(', ')}`);
  }
  return names.map((name) => 'pack-' + name);
}

function needsScripting(choice, pkg) {
  const value = String(choice ?? 'auto')
    .trim()
    .toLowerCase();
  if (value === 'on' || value === 'true') return true;
  if (value === 'off' || value === 'false') return false;
  if (value !== 'auto') {
    throw new Error(`Invalid --scripting "${choice}". Expected auto, on or off.`);
  }
  if (pkg.state?.liveAuthoring?.format === 'manifold.live-project') return true;
  const bundle = typeof pkg.control?.bundle === 'string' ? pkg.control.bundle.trim() : '';
  return Boolean(bundle) && bundle !== PORTABLE_CONTROLLER_BUNDLE.trim();
}

function formatBytes(bytes) {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

/**
 * The installed plug-in needs the WebView editor (manifold-editor + web
 * assets) only when it cannot draw the standard face natively: an authored
 * webView face, a live-authoring (creator) package, an explicit choice, or a
 * target platform without a native presenter.
 */
function needsWebEditor(manifest, pkg, hasNativePresenter) {
  if (manifest.editor === 'webview') return true;
  if (pkg.state?.liveAuthoring?.format === 'manifold.live-project') return true;
  if (!hasNativePresenter) return true;
  if (manifest.editor === 'native') return false;
  return Boolean(pkg.presentation?.webView);
}

export async function cmdPackage(positionals, flags) {
  if (flags.help || !positionals[0]) {
    console.log(
      'Usage: manifold package <device.js> [options]\n' +
        '  Package a Device into a validated manifold.package + manifold.plugin-export manifest.\n' +
        '  --out <dir>               Output directory (default: ./manifold-package)\n' +
        '  --id <reverse.dns.id>     Permanent plug-in ID (default: arts.shamanic.manifold.<id>)\n' +
        '  --name <title>            Display name (default: device name)\n' +
        '  --vendor <vendor>         Vendor name (default: Shamanic Arts)\n' +
        '  --plugin-version <ver>    Plug-in version (default: 0.1.0)\n' +
        '  --category <Fx|Instrument> Override auto-detected category\n' +
        '  --editor <auto|native|webview> Plug-in editor (default auto: native egui unless the device has a webView face)\n' +
        '  --json                    Machine-readable JSON output',
    );
    return positionals[0] ? 0 : 2;
  }
  const outDir = resolve(String(flags.out ?? 'manifold-package'));
  const result = await writePackageFiles(positionals[0], outDir, flags);
  if (flags.json) {
    console.log(JSON.stringify(result, null, 2));
    return 0;
  }
  console.log(
    `Packaged ${result.manifest.name} (${result.manifest.id}) [${result.manifest.category}]`,
  );
  console.log(
    `  Graph:    ${result.nodes} nodes, ${result.connections} connections, ${result.controls} controls`,
  );
  console.log(`  Package:  ${result.packagePath}`);
  console.log(`  Manifest: ${result.manifestPath}`);
  console.log(`\nNext: manifold export ${result.manifestPath} --out <dist-dir>`);
  return 0;
}

async function readCratesVersion() {
  const ver = PKG_META.manifoldCratesVersion || PKG_META.version;
  if (!ver) throw new Error('packages/manifold/package.json is missing version');
  return String(ver);
}

function isCompatibleViewDependency(name, available, requested) {
  if (!available) return false;
  if (available === requested) return true;
  if (!name.startsWith('@shamanicarts/manifold/')) return false;
  const a = String(available).split('.').map(Number);
  const r = String(requested).split('.').map(Number);
  return a.length >= 2 && r.length >= 2 && a[0] === r[0] && a[1] === r[1];
}

function tomlStringArray(items) {
  return `[${items.map((item) => JSON.stringify(item)).join(', ')}]`;
}

async function writeStandaloneCargoWorkspace(
  cargoDir,
  { wantClap, wantVst3, wantAuv3, wantEditorBin, cratesVersion, pluginFeatures },
) {
  const members = [];
  if (wantClap) members.push('clap');
  if (wantVst3) members.push('vst3');
  if (wantAuv3) members.push('auv3');
  if (wantEditorBin) members.push('editor');

  await mkdir(cargoDir, { recursive: true });
  await writeFile(
    join(cargoDir, 'Cargo.toml'),
    `[workspace]
members = ${tomlStringArray(members)}
resolver = "2"

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
strip = "symbols"
`,
  );

  const depFeatures = tomlStringArray(pluginFeatures);
  if (wantClap) {
    await mkdir(join(cargoDir, 'clap', 'src'), { recursive: true });
    await writeFile(
      join(cargoDir, 'clap', 'Cargo.toml'),
      `[package]
name = "manifold-exported-clap"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
manifold-clap = { version = ${JSON.stringify(cratesVersion)}, default-features = false, features = ${depFeatures} }
`,
    );
    await writeFile(
      join(cargoDir, 'clap', 'src', 'lib.rs'),
      'manifold_clap::export_clap_plugin!();\n',
    );
  }

  if (wantVst3) {
    await mkdir(join(cargoDir, 'vst3', 'src'), { recursive: true });
    await writeFile(
      join(cargoDir, 'vst3', 'Cargo.toml'),
      `[package]
name = "manifold-exported-vst3"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
manifold-vst3 = { version = ${JSON.stringify(cratesVersion)}, default-features = false, features = ${depFeatures} }
`,
    );
    await writeFile(
      join(cargoDir, 'vst3', 'src', 'lib.rs'),
      'manifold_vst3::export_vst3_plugin!();\n',
    );
  }

  if (wantAuv3) {
    const auv3Features = tomlStringArray(pluginFeatures);
    await mkdir(join(cargoDir, 'auv3', 'src'), { recursive: true });
    await writeFile(
      join(cargoDir, 'auv3', 'Cargo.toml'),
      `[package]
name = "manifold-exported-auv3"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["staticlib"]

[dependencies]
manifold-auv3 = { version = ${JSON.stringify(cratesVersion)}, default-features = false, features = ${auv3Features} }
`,
    );
    await writeFile(
      join(cargoDir, 'auv3', 'src', 'lib.rs'),
      `pub use manifold_auv3::*;

#[repr(transparent)]
struct SyncPtr(*const ());
unsafe impl Sync for SyncPtr {}

#[used]
static _MANIFOLD_AUV3_KEEP: [SyncPtr; 4] = [
    SyncPtr(manifold_auv3::manifold_auv3_product_name as *const ()),
    SyncPtr(manifold_auv3::manifold_auv3_macos_view_attach as *const ()),
    SyncPtr(manifold_auv3::manifold_auv3_macos_view_resize as *const ()),
    SyncPtr(manifold_auv3::manifold_auv3_macos_view_detach as *const ()),
];
`,
    );
  }

  if (wantEditorBin) {
    await mkdir(join(cargoDir, 'editor', 'src'), { recursive: true });
    await writeFile(
      join(cargoDir, 'editor', 'Cargo.toml'),
      `[package]
name = "manifold-exported-editor"
version = "0.1.0"
edition = "2024"

[[bin]]
name = "manifold-editor"
path = "src/main.rs"

[dependencies]
manifold-editor = ${JSON.stringify(cratesVersion)}
`,
    );
    await writeFile(
      join(cargoDir, 'editor', 'src', 'main.rs'),
      `#[cfg(target_os = "linux")]
fn main() {
    if let Err(error) = manifold_editor::run_linux_editor() {
        eprintln!("Manifold editor: {error}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Manifold editor standalone binary is only used on Linux X11");
    std::process::exit(1);
}
`,
    );
  }
}

export async function cmdExport(positionals, flags) {
  if (flags.help || !positionals[0]) {
    console.log(
      'Usage: manifold export <device.js | export.json> [options]\n' +
        '  Compile a Manifold Device into native CLAP, VST3, AUv2, and/or AUv3 plug-in bundles.\n' +
        '  Works standalone from crates.io with zero repo clone, or inside a local Manifold checkout.\n' +
        '  --out <dir>               Output directory (default: ./manifold-export)\n' +
        '  --format <clap,vst3,auv2,auv3> Comma-separated formats to build (default: clap,vst3)\n' +
        '  --prebuilt                Stamp prebuilt Manifold shells (zero Rust toolchain, <1s; automatic when rustc is absent)\n' +
        '  --shell-dir <dir>         Local directory containing prebuilt shells (or MANIFOLD_SHELL_DIR; implies --prebuilt)\n' +
        '  --compile                 Force compiling from Rust source with Cargo instead of prebuilt shells\n' +
        '  --standalone              Build from crates.io even when invoked inside a Manifold checkout\n' +
        '  --repo <dir>              Optional local Manifold Rust workspace checkout (or MANIFOLD_REPO)\n' +
        '  --crates-version <ver>    Manifold crates.io version for standalone builds (default: package version)\n' +
        '  --target <triple>         Rust target triple (default: current host)\n' +
        '  --no-web-build            Skip rebuilding web/dist editor assets\n' +
        '  --no-editor               Skip building/bundling the WebView editor\n' +
        '  --editor <auto|native|webview> Plug-in editor when exporting a .js Device (default auto)\n' +
        '  --packs <auto|all|fx,spectral,...> Official DSP packs to link (default auto: the ones the graph uses)\n' +
        '  --scripting <auto|on|off> Link PsychoScript JS runtime (default auto: omitted for static Devices)\n' +
        '  --check                   Validate manifest, packs, scripting and editor, print cargo command, exit without building\n' +
        '  --install                 Copy exported CLAP/VST3 bundles into user plug-in folders (~/.clap, ~/.vst3)\n' +
        '  --id / --name / --vendor / --plugin-version / --category  Override metadata when exporting a .js Device\n' +
        '  --json                    Machine-readable JSON output',
    );
    return positionals[0] ? 0 : 2;
  }

  const inputPath = resolve(positionals[0]);
  if (!existsSync(inputPath)) throw new Error(`File not found: ${inputPath}`);
  const formats = new Set(
    String(flags.format ?? 'clap,vst3')
      .split(/[\s,]+/)
      .map((s) => s.trim().toLowerCase())
      .filter(Boolean),
  );
  for (const fmt of formats) {
    if (fmt !== 'clap' && fmt !== 'vst3' && fmt !== 'auv2' && fmt !== 'auv3')
      throw new Error(`Unsupported export format "${fmt}". Expected clap, vst3, auv2, or auv3.`);
  }
  const wantAuv2 = formats.has('auv2');
  const wantAuv3 = formats.has('auv3');
  const wantClap = formats.has('clap');
  const wantVst3 = formats.has('vst3');
  if ((wantAuv2 || wantAuv3) && process.platform !== 'darwin') {
    console.error(
      `Audio Unit export (${[wantAuv2 && 'auv2', wantAuv3 && 'auv3'].filter(Boolean).join(', ')}) requires a macOS host with Xcode.`,
    );
    return 1;
  }
  const outDir = resolve(String(flags.out ?? 'manifold-export'));
  if (!flags.check) {
    await mkdir(outDir, { recursive: true });
  }

  let manifestPath;
  let manifest;
  let pkg;
  if (inputPath.endsWith('.json')) {
    manifestPath = inputPath;
    manifest = JSON.parse(await readFile(manifestPath, 'utf8'));
    if (manifest.format !== 'manifold.plugin-export' || manifest.version !== 1) {
      throw new Error(`Expected a manifold.plugin-export v1 JSON manifest at ${manifestPath}`);
    }
    const packagePath = resolve(dirname(manifestPath), manifest.package);
    pkg = await readProjectPackage(await readFile(packagePath, 'utf8'));
  } else if (flags.check) {
    // Dry-run check validates purely in memory without writing manifold-export/ files into CWD.
    const built = await buildPackageData(inputPath, outDir, flags);
    manifestPath = built.manifestPath;
    manifest = built.manifest;
    pkg = await readProjectPackage(built.pkg);
  } else {
    const packaged = await writePackageFiles(inputPath, outDir, flags);
    manifestPath = packaged.manifestPath;
    manifest = packaged.manifest;
    pkg = await readProjectPackage(await readFile(packaged.packagePath, 'utf8'));
  }
  const repoRoot = flags.standalone ? null : findManifoldRepo(flags.repo);
  const standalone = !repoRoot;
  const cratesVersion = String(
    flags['crates-version'] ?? process.env.MANIFOLD_CRATES_VERSION ?? (await readCratesVersion()),
  );

  const explicitPrebuilt = Boolean(
    !flags.compile && (flags.prebuilt || flags['shell-dir'] || process.env.MANIFOLD_SHELL_DIR),
  );
  let rustcInfo = null;
  if (!explicitPrebuilt) {
    try {
      rustcInfo = execFileSync('rustc', ['-vV'], { encoding: 'utf8' });
    } catch {
      rustcInfo = null;
    }
  }
  const usePrebuilt = explicitPrebuilt || (!rustcInfo && !flags.compile && !wantAuv2 && !wantAuv3);

  if (usePrebuilt) {
    if (wantAuv2 || wantAuv3) {
      throw new Error(
        `Prebuilt zero-Rust export supports clap and vst3. Audio Unit export (${[wantAuv2 && 'auv2', wantAuv3 && 'auv3'].filter(Boolean).join(', ')}) requires macOS + Xcode with --compile.`,
      );
    }
    const target = String(flags.target ?? detectHostTarget());
    const isLinux = target.includes('linux');
    const isApple = target.includes('apple');
    const isWindows = target.includes('windows');
    if (!isLinux && !isApple && !isWindows) {
      throw new Error(`Unsupported target "${target}" for prebuilt plug-in bundle layout`);
    }
    const webEditor = needsWebEditor(manifest, pkg, isLinux || isApple || isWindows);
    const includeEditor = webEditor && !flags['no-editor'];
    const bundledEditorDist = PKG_DIR ? join(PKG_DIR, 'runtime', 'editor') : null;
    const webDist = repoRoot ? join(repoRoot, 'web', 'dist', 'editor') : bundledEditorDist;

    if (flags.check) {
      const checkSummary = {
        ok: true,
        dryRun: true,
        mode: 'prebuilt',
        cratesVersion,
        name: manifest.name,
        id: manifest.id,
        category: manifest.category,
        target,
        manifest: manifestPath,
        editor: flags['no-editor'] ? 'none' : webEditor ? 'webview' : 'native',
        editorBundled: includeEditor,
        nativeGuiLinked: !webEditor && !flags['no-editor'],
        packs: 'all',
        scripting: true,
        shellDir: flags['shell-dir'] ?? process.env.MANIFOLD_SHELL_DIR ?? null,
      };
      if (flags.json) {
        console.log(JSON.stringify(checkSummary, null, 2));
        return 0;
      }
      console.log(
        `Check passed for ${checkSummary.name} (${checkSummary.id}) [${checkSummary.category}]`,
      );
      console.log(`  Mode:      prebuilt zero-Rust shell (v${cratesVersion})`);
      console.log(`  Target:    ${checkSummary.target}`);
      console.log(`  Editor:    ${checkSummary.editor}`);
      console.log(`  Packs:     all (prebuilt)`);
      return 0;
    }

    const shells = await ensurePrebuiltShells({
      version: cratesVersion,
      target,
      shellDir: flags['shell-dir'],
      wantClap,
      wantVst3,
      quiet: Boolean(flags.json),
    });
    const stamped = await stampPrebuiltExport({
      manifest,
      pkg,
      outDir,
      target,
      wantClap,
      wantVst3,
      includeEditor,
      webDist,
      shells,
      install: Boolean(flags.install),
    });
    const summary = {
      ok: true,
      mode: 'prebuilt',
      cratesVersion,
      name: manifest.name,
      id: manifest.id,
      category: manifest.category,
      target,
      buildMs: stamped.buildMs,
      manifest: manifestPath,
      editor: flags['no-editor'] ? 'none' : webEditor ? 'webview' : 'native',
      editorBundled: includeEditor,
      nativeGuiLinked: !webEditor && !flags['no-editor'],
      packs: 'all',
      scripting: true,
      shellDir: stamped.shellDir,
      artifacts: stamped.artifacts,
      ...(Object.keys(stamped.artifactSizes).length
        ? { artifactSizes: stamped.artifactSizes }
        : {}),
      ...(Object.keys(stamped.installed).length ? { installed: stamped.installed } : {}),
    };
    if (flags.json) {
      console.log(JSON.stringify(summary, null, 2));
      return 0;
    }
    console.log(
      `Exported ${summary.name} (${summary.id}) [${summary.category}] for ${target} in ${(stamped.buildMs / 1000).toFixed(2)}s (prebuilt zero-Rust)`,
    );
    if (stamped.artifacts.clap) {
      const sz = stamped.artifactSizes.clap ? ` (${formatBytes(stamped.artifactSizes.clap)})` : '';
      console.log(`  CLAP:      ${stamped.artifacts.clap}${sz}`);
    }
    if (stamped.artifacts.vst3) {
      const sz = stamped.artifactSizes.vst3 ? ` (${formatBytes(stamped.artifactSizes.vst3)})` : '';
      console.log(`  VST3:      ${stamped.artifacts.vst3}${sz}`);
    }
    return 0;
  }

  if (!rustcInfo) {
    throw new Error(
      `Manifest ready at ${manifestPath}, but Rust/Cargo (rustc) was not found on PATH. ` +
        `Use --prebuilt for zero-Rust CLAP/VST3 export, or install Rust from https://rustup.rs.`,
    );
  }
  const hostLine = rustcInfo.split('\n').find((l) => l.startsWith('host: '));
  const hostTriple = hostLine ? hostLine.slice('host: '.length).trim() : 'x86_64-unknown-linux-gnu';
  const target = String(flags.target ?? hostTriple);
  const isLinux = target.includes('linux');
  const isApple = target.includes('apple');
  const isWindows = target.includes('windows');
  if (!isLinux && !isApple && !isWindows) {
    throw new Error(`Unsupported Rust target "${target}" for plug-in bundle layout`);
  }

  if ((wantAuv2 || wantAuv3) && !isApple) {
    throw new Error(
      `Audio Unit export (${[wantAuv2 && 'auv2', wantAuv3 && 'auv3'].filter(Boolean).join(', ')}) requires a macOS host with Xcode.`,
    );
  }
  const appleDir = repoRoot || !PKG_DIR ? null : join(PKG_DIR, 'runtime', 'apple');
  if (standalone && wantAuv2 && (!appleDir || !existsSync(join(appleDir, 'build-auv2.sh')))) {
    throw new Error(
      `Missing bundled AUv2 packaging script at ${appleDir ?? '<remote JSR install>'}. Install the local CLI tarball or pass --repo /path/to/manifold.`,
    );
  }
  if (standalone && wantAuv3 && (!appleDir || !existsSync(join(appleDir, 'build-auv3.sh')))) {
    throw new Error(
      `Missing bundled AUv3 packaging assets at ${appleDir ?? '<remote JSR install>'}. Install the local CLI tarball or pass --repo /path/to/manifold.`,
    );
  }

  const features = packFeatures(flags.packs, pkg.state?.signal);
  const includeScripting = needsScripting(flags.scripting, pkg);
  const webEditor = needsWebEditor(manifest, pkg, isLinux || isApple || isWindows);
  const includeNativeGui = !webEditor && !flags['no-editor'] && (isLinux || isApple || isWindows);
  const includeEditor =
    webEditor &&
    !flags['no-editor'] &&
    (standalone || existsSync(join(repoRoot, 'crates', 'manifold-editor', 'Cargo.toml')));
  const bundledEditorDist = PKG_DIR ? join(PKG_DIR, 'runtime', 'editor') : null;
  const webDist = repoRoot ? join(repoRoot, 'web', 'dist', 'editor') : bundledEditorDist;

  // Fail early before spawning a long Cargo build.
  if (target !== hostTriple) {
    try {
      const installed = execFileSync('rustup', ['target', 'list', '--installed'], {
        encoding: 'utf8',
      })
        .split('\n')
        .map((s) => s.trim());
      if (!installed.includes(target)) {
        throw new Error(
          `Rust target "${target}" is not installed. Run: rustup target add ${target}`,
        );
      }
    } catch (err) {
      if (String(err?.message).includes('not installed')) throw err;
    }
  }
  const isWinHost = process.platform === 'win32';
  const npmCmd = isWinHost ? 'npm.cmd' : 'npm';
  if (includeEditor && !standalone && !flags['no-web-build']) {
    try {
      execFileSync(npmCmd, ['--version'], { stdio: 'pipe', shell: isWinHost });
    } catch {
      throw new Error('WebView editor build requires npm on PATH (or pass --no-web-build).');
    }
  }

  const pluginFeatures = [...(features ?? ['all-packs'])];
  if (includeScripting) pluginFeatures.push('scripting');
  if (includeNativeGui) pluginFeatures.push('native-gui');
  if (includeEditor) pluginFeatures.push('webview-editor');

  const standaloneCargoDir = join(outDir, '.manifold-cargo');
  const cargoManifestPath = standalone
    ? join(standaloneCargoDir, 'Cargo.toml')
    : join(repoRoot, 'Cargo.toml');
  const cargoCwd = standalone ? standaloneCargoDir : repoRoot;

  const cargoArgs = ['build', '--release', '--manifest-path', cargoManifestPath];
  const needsPrimaryCargoBuild = wantClap || wantVst3 || (standalone && wantAuv3);
  if (standalone) {
    if (wantClap) cargoArgs.push('-p', 'manifold-exported-clap');
    if (wantVst3) cargoArgs.push('-p', 'manifold-exported-vst3');
    if (wantAuv3) cargoArgs.push('-p', 'manifold-exported-auv3');
    if (includeEditor && isLinux) cargoArgs.push('-p', 'manifold-exported-editor');
    if (target !== hostTriple) cargoArgs.push('--target', target);
  } else {
    if (wantClap) cargoArgs.push('-p', 'manifold-clap');
    if (wantVst3) cargoArgs.push('-p', 'manifold-vst3');
    if (includeEditor && isLinux) cargoArgs.push('-p', 'manifold-editor');
    if (target !== hostTriple) cargoArgs.push('--target', target);
    if (features !== null || !includeScripting || !includeNativeGui || !includeEditor) {
      const plugins = [wantClap && 'manifold-clap', wantVst3 && 'manifold-vst3'].filter(Boolean);
      const workspaceFeatures = [...pluginFeatures, 'export-symbols'];
      cargoArgs.push('--no-default-features');
      const qualified = plugins.flatMap((crate) => workspaceFeatures.map((f) => `${crate}/${f}`));
      if (qualified.length) cargoArgs.push('--features', qualified.join(','));
    }
  }

  if (flags.check) {
    const checkSummary = {
      ok: true,
      dryRun: true,
      mode: standalone ? 'crates.io' : 'workspace',
      ...(standalone ? { cratesVersion } : {}),
      name: manifest.name,
      id: manifest.id,
      category: manifest.category,
      target,
      manifest: manifestPath,
      editor: flags['no-editor'] ? 'none' : webEditor ? 'webview' : 'native',
      editorBundled: includeEditor,
      nativeGuiLinked: includeNativeGui,
      packs: features ?? 'all',
      scripting: includeScripting,
      cargoCommand: ['cargo', ...cargoArgs].join(' '),
    };
    if (flags.json) {
      console.log(JSON.stringify(checkSummary, null, 2));
      return 0;
    }
    console.log(
      `Check passed for ${checkSummary.name} (${checkSummary.id}) [${checkSummary.category}]`,
    );
    console.log(
      `  Mode:      ${standalone ? `standalone (crates.io ${cratesVersion})` : 'local workspace'}`,
    );
    console.log(`  Target:    ${checkSummary.target}`);
    console.log(
      `  Editor:    ${
        checkSummary.editor === 'none'
          ? 'none (headless DSP)'
          : checkSummary.editor === 'native'
            ? 'native egui (no WebView)'
            : checkSummary.editorBundled
              ? 'WebView (bundled)'
              : 'omitted'
      }`,
    );
    console.log(
      `  Packs:     ${Array.isArray(checkSummary.packs) ? checkSummary.packs.join(', ') || 'none (core only)' : 'all'}`,
    );
    console.log(
      `  Scripting: ${checkSummary.scripting ? 'enabled (PsychoScript)' : 'disabled (pure DSP)'}`,
    );
    console.log(`  Cargo:     ${checkSummary.cargoCommand}`);
    return 0;
  }

  if (standalone) {
    await writeStandaloneCargoWorkspace(standaloneCargoDir, {
      wantClap,
      wantVst3,
      wantAuv3,
      wantEditorBin: includeEditor && isLinux,
      cratesVersion,
      pluginFeatures,
    });
  } else if (includeEditor && !flags['no-web-build']) {
    execFileSync(npmCmd, ['--prefix', join(repoRoot, 'web'), 'run', 'build:editor'], {
      stdio: flags.json ? 'pipe' : 'inherit',
      shell: isWinHost,
    });
  }

  const editorFiles = ['index.html', 'editor.js', 'editor.css', 'modules.json'];
  if (includeEditor) {
    if (!webDist || !editorFiles.every((file) => existsSync(join(webDist, file)))) {
      throw new Error(
        standalone
          ? `Missing bundled WebView editor assets at ${webDist ?? '<remote JSR install>'}. Reinstall the local CLI tarball or pass --editor native.`
          : 'Missing plug-in editor. Run npm --prefix web run build:editor first.',
      );
    }
    const versions = JSON.parse(await readFile(join(webDist, 'modules.json'), 'utf8'));
    for (const [name, version] of Object.entries(pkg.presentation?.webView?.dependencies ?? {})) {
      if (!isCompatibleViewDependency(name, versions[name], version))
        throw new Error('Unavailable native view dependency: ' + name + '@' + version);
    }
  }

  const t0 = performance.now();
  if (needsPrimaryCargoBuild) {
    const cargoEnv = { ...process.env, MANIFOLD_EXPORT_CONFIG: manifestPath };
    if (
      pluginFeatures.includes('pack-ydsp') &&
      !cargoEnv.YDSP_SOURCE_DIR &&
      !cargoEnv.YDSP_AUTO_FETCH
    ) {
      cargoEnv.YDSP_AUTO_FETCH = '1';
    }
    execFileSync('cargo', cargoArgs, {
      cwd: cargoCwd,
      env: cargoEnv,
      stdio: flags.json ? 'pipe' : 'inherit',
    });
  }
  const buildMs = +(performance.now() - t0).toFixed(1);

  const targetRoot = process.env.CARGO_TARGET_DIR
    ? resolve(process.env.CARGO_TARGET_DIR)
    : join(cargoCwd, 'target');
  const buildDir =
    target === hostTriple ? join(targetRoot, 'release') : join(targetRoot, target, 'release');
  const safeName = manifest.name.replace(/[^A-Za-z0-9 _-]+/g, '').trim() || 'ManifoldPlugin';
  const clapCrateStem = standalone ? 'manifold_exported_clap' : 'manifold_clap';
  const vst3CrateStem = standalone ? 'manifold_exported_vst3' : 'manifold_vst3';

  const artifacts = {};
  const assetDestinations = [];

  if (wantClap) {
    if (isLinux) {
      const dst = join(outDir, `${safeName}.clap`);
      await copyFile(join(buildDir, `lib${clapCrateStem}.so`), dst);
      artifacts.clap = dst;
      if (includeEditor) {
        const ed = join(outDir, 'manifold-editor');
        await copyFile(join(buildDir, 'manifold-editor'), ed);
        await chmod(ed, 0o755);
        assetDestinations.push(join(outDir, 'assets'));
      }
    } else if (isApple) {
      const bundle = join(outDir, `${safeName}.clap`);
      await mkdir(join(bundle, 'Contents', 'MacOS'), { recursive: true });
      await copyFile(
        join(buildDir, `lib${clapCrateStem}.dylib`),
        join(bundle, 'Contents', 'MacOS', safeName),
      );
      await writeFile(join(bundle, 'Contents', 'Info.plist'), plistXml(manifest, 'clap', safeName));
      artifacts.clap = bundle;
      if (includeEditor) assetDestinations.push(join(bundle, 'Contents', 'Resources', 'assets'));
    } else {
      const dst = join(outDir, `${safeName}.clap`);
      await copyFile(join(buildDir, `${clapCrateStem}.dll`), dst);
      artifacts.clap = dst;
      if (includeEditor) assetDestinations.push(join(outDir, 'assets'));
    }
  }

  if (wantVst3) {
    const vstBundle = join(outDir, `${safeName}.vst3`);
    const moduleDir = isLinux
      ? target.startsWith('aarch64')
        ? 'aarch64-linux'
        : 'x86_64-linux'
      : isApple
        ? 'MacOS'
        : 'x86_64-win';
    const moduleFile = isLinux ? `${safeName}.so` : isApple ? safeName : `${safeName}.vst3`;
    const libName = isLinux
      ? `lib${vst3CrateStem}.so`
      : isApple
        ? `lib${vst3CrateStem}.dylib`
        : `${vst3CrateStem}.dll`;
    const binDir = join(vstBundle, 'Contents', moduleDir);
    await mkdir(binDir, { recursive: true });
    await copyFile(join(buildDir, libName), join(binDir, moduleFile));
    if (isApple) {
      await writeFile(
        join(vstBundle, 'Contents', 'Info.plist'),
        plistXml(manifest, 'vst3', safeName),
      );
    }
    if (includeEditor && isLinux) {
      const ed = join(binDir, 'manifold-editor');
      await copyFile(join(buildDir, 'manifold-editor'), ed);
      await chmod(ed, 0o755);
    }
    if (includeEditor) assetDestinations.push(join(vstBundle, 'Contents', 'Resources', 'assets'));
    artifacts.vst3 = vstBundle;
  }

  // CLAP products may share a directory. Only write the common renderer.
  // The installed binary supplies its own face on editor-ready.
  for (const dst of new Set(assetDestinations)) {
    await mkdir(dst, { recursive: true });
    for (const file of editorFiles) await copyFile(join(webDist, file), join(dst, file));
  }
  if (isApple) {
    for (const bundle of [artifacts.clap, artifacts.vst3].filter(Boolean)) {
      adHocCodesignMacBundle(bundle);
    }
  }
  if (includeEditor && isWindows && target.endsWith('-gnu')) {
    const metadata = JSON.parse(
      execFileSync(
        'cargo',
        [
          'metadata',
          '--format-version',
          '1',
          '--filter-platform',
          target,
          '--manifest-path',
          cargoManifestPath,
          '--offline',
        ],
        { cwd: cargoCwd, maxBuffer: Infinity },
      ),
    );
    const sdk = metadata.packages.find((p) => p.name === 'webview2-com-sys');
    if (!sdk) throw new Error('Missing WebView2 SDK for native editor');
    const loader = join(
      dirname(sdk.manifest_path),
      target.startsWith('x86_64') ? 'x64' : 'x86',
      'WebView2Loader.dll',
    );
    if (wantClap) await copyFile(loader, join(outDir, 'WebView2Loader.dll'));
    if (wantVst3)
      await copyFile(loader, join(artifacts.vst3, 'Contents', 'x86_64-win', 'WebView2Loader.dll'));
  }

  if (wantAuv2 && isApple) {
    const auv2Script = repoRoot
      ? join(repoRoot, 'scripts', 'build-auv2.sh')
      : join(appleDir, 'build-auv2.sh');
    const auv2Out = join(outDir, 'auv2');
    const auv2Args = [auv2Script, manifestPath, '--out', auv2Out];
    if (flags.target) {
      auv2Args.push('--arch', target.startsWith('aarch64') ? 'arm64' : 'x86_64');
    }
    if (standalone) auv2Args.push('--cli', join(PKG_DIR, 'cli.js'), '--standalone');
    execFileSync('bash', auv2Args, {
      cwd: repoRoot ?? outDir,
      stdio: flags.json ? 'pipe' : 'inherit',
    });
    artifacts.auv2 = auv2Out;
  }
  if (wantAuv3 && isApple) {
    const auv3Script = repoRoot
      ? join(repoRoot, 'scripts', 'build-auv3.sh')
      : join(appleDir, 'build-auv3.sh');
    const auv3Out = join(outDir, 'auv3');
    const auv3Args = [auv3Script, manifestPath, '--out', auv3Out];
    if (includeEditor) {
      auv3Args.push('--assets-dir', webDist);
    }
    if (standalone) {
      auv3Args.push(
        '--staticlib',
        join(buildDir, 'libmanifold_exported_auv3.a'),
        '--macos-src',
        join(appleDir, 'macos'),
        '--inc-dir',
        join(appleDir, 'include'),
      );
    }
    execFileSync('bash', auv3Args, {
      cwd: repoRoot ?? outDir,
      stdio: flags.json ? 'pipe' : 'inherit',
    });
    artifacts.auv3 = auv3Out;
  }

  const linuxArchDir = target.startsWith('aarch64') ? 'aarch64-linux' : 'x86_64-linux';
  const artifactSizes = {};
  if (artifacts.clap && isLinux) artifactSizes.clap = (await stat(artifacts.clap)).size;
  if (artifacts.vst3 && isLinux) {
    artifactSizes.vst3 = (
      await stat(join(artifacts.vst3, 'Contents', linuxArchDir, `${safeName}.so`))
    ).size;
  }

  const installed = {};
  if (flags.install) {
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
    if (artifacts.auv2 && isApple) {
      const compSrc = join(artifacts.auv2, `${safeName}.component`);
      if (existsSync(compSrc)) {
        const auDir = join(home, 'Library', 'Audio', 'Plug-Ins', 'Components');
        await mkdir(auDir, { recursive: true });
        const dst = join(auDir, `${safeName}.component`);
        if (existsSync(dst)) {
          await rm(dst, { recursive: true, force: true });
        }
        await cp(compSrc, dst, { recursive: true, force: true });
        installed.auv2 = dst;
      }
    }
  }

  const summary = {
    ok: true,
    mode: standalone ? 'crates.io' : 'workspace',
    ...(standalone ? { cratesVersion } : {}),
    name: manifest.name,
    id: manifest.id,
    category: manifest.category,
    target,
    buildMs,
    manifest: manifestPath,
    editor: flags['no-editor'] ? 'none' : webEditor ? 'webview' : 'native',
    editorBundled: includeEditor,
    nativeGuiLinked: includeNativeGui,
    packs: features ?? 'all',
    scripting: includeScripting,
    artifacts,
    ...(Object.keys(artifactSizes).length ? { artifactSizes } : {}),
    ...(Object.keys(installed).length ? { installed } : {}),
  };
  if (flags.json) {
    console.log(JSON.stringify(summary, null, 2));
    return 0;
  }
  console.log(
    `Exported ${summary.name} (${summary.id}) [${summary.category}] for ${target} in ${(buildMs / 1000).toFixed(1)}s`,
  );
  if (artifacts.clap) {
    const sz = artifactSizes.clap ? ` (${formatBytes(artifactSizes.clap)})` : '';
    console.log(`  CLAP:      ${artifacts.clap}${sz}`);
  }
  if (artifacts.vst3) {
    const sz = artifactSizes.vst3 ? ` (${formatBytes(artifactSizes.vst3)})` : '';
    console.log(`  VST3:      ${artifacts.vst3}${sz}`);
  }
  console.log(
    `  Editor:    ${
      summary.editor === 'native'
        ? 'native egui (no WebView)'
        : summary.editorBundled
          ? 'WebView (index.html + assets bundled)'
          : 'omitted'
    }`,
  );
  console.log(
    `  Packs:     ${Array.isArray(summary.packs) ? summary.packs.join(', ') || 'none (core only)' : 'all'}`,
  );
  console.log(
    `  Scripting: ${summary.scripting ? 'enabled (PsychoScript)' : 'disabled (pure DSP)'}`,
  );
  return 0;
}
