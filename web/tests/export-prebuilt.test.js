import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { createInstrument, oscillator } from '../../packages/manifold/index.js';
import {
  MANIFOLD_EXPORT_TRAILER_FOOTER_BYTES,
  MANIFOLD_EXPORT_TRAILER_MAGIC,
  createBundlePayloadFiles,
  createDevicePackage,
  createPluginExportManifest,
  decodeExportTrailer,
  encodeExportTrailer,
  prebuiltShellAssetName,
  prebuiltShellDownloadUrl,
  stampClapBinary,
  supportedPrebuiltTargets,
} from '../../packages/manifold/package.js';
import { stampPrebuiltExport } from '../../packages/manifold/cli/prebuilt-export.js';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..');
const CLI = join(ROOT, 'packages', 'manifold', 'cli.js');

function makeScratchDir(prefix) {
  const base = process.env.TMPDIR || join(ROOT, 'web', '.tmp-prebuilt-tests');
  mkdirSync(base, { recursive: true });
  return mkdtempSync(join(base, prefix));
}

test('export trailer encodes, decodes, and idempotently re-stamps single-file CLAP shells', async () => {
  const devA = createInstrument({ id: 'stamp-a', name: 'Stamp Synth A' }, (d) => {
    const osc = d.add(oscillator({ waveform: 1, frequency: 220 }));
    d.output(osc);
  });
  const devB = createInstrument({ id: 'stamp-b', name: 'Stamp Synth B' }, (d) => {
    const osc = d.add(oscillator({ waveform: 2, frequency: 440 }));
    d.output(osc);
  });

  const pkgA = await createDevicePackage(devA, { packageId: 'arts.shamanic.stamp.a' });
  const manA = createPluginExportManifest({
    name: 'Stamp Synth A',
    id: 'arts.shamanic.stamp.a',
    category: 'Instrument',
    editor: 'native',
  });
  const pkgB = await createDevicePackage(devB, { packageId: 'arts.shamanic.stamp.b' });
  const manB = createPluginExportManifest({
    name: 'Stamp Synth B',
    id: 'arts.shamanic.stamp.b',
    category: 'Instrument',
    editor: 'native',
  });

  const fakeShell = new Uint8Array([0x7f, 0x45, 0x4c, 0x46, 0xde, 0xad, 0xbe, 0xef]);
  assert.equal(decodeExportTrailer(fakeShell), null);

  const trailerA = encodeExportTrailer(manA, pkgA);
  assert.ok(trailerA.length > MANIFOLD_EXPORT_TRAILER_FOOTER_BYTES);
  assert.deepEqual(
    trailerA.subarray(trailerA.length - MANIFOLD_EXPORT_TRAILER_MAGIC.length),
    MANIFOLD_EXPORT_TRAILER_MAGIC,
  );

  // Stamp shell -> Plugin A, then re-stamp Plugin A -> Plugin B (plugin-makes-plugin).
  const stampedA = stampClapBinary(fakeShell, manA, pkgA);
  const decodedA = decodeExportTrailer(stampedA);
  assert.ok(decodedA);
  assert.deepEqual(decodedA.shellBytes, fakeShell);
  assert.equal(decodedA.manifest.id, 'arts.shamanic.stamp.a');
  assert.equal(decodedA.pkg.packageId, 'arts.shamanic.stamp.a');

  const stampedB = stampClapBinary(stampedA, manB, pkgB);
  const decodedB = decodeExportTrailer(stampedB);
  assert.ok(decodedB);
  assert.deepEqual(decodedB.shellBytes, fakeShell);
  assert.equal(decodedB.manifest.id, 'arts.shamanic.stamp.b');
  assert.equal(decodedB.pkg.packageId, 'arts.shamanic.stamp.b');
});

test('createBundlePayloadFiles and stampPrebuiltExport emit valid CLAP and VST3 layouts without rustc', async () => {
  const scratch = makeScratchDir('manifold-prebuilt-');
  try {
    const dev = createInstrument({ id: 'zero-rust-toy', name: 'Zero Rust Toy' }, (d) => {
      const osc = d.add(oscillator({ waveform: 0, frequency: 330 }));
      d.output(osc);
    });
    const pkg = await createDevicePackage(dev, { packageId: 'arts.shamanic.zero.rust.toy' });
    const manifest = createPluginExportManifest({
      name: 'Zero Rust Toy',
      id: 'arts.shamanic.zero.rust.toy',
      category: 'Instrument',
      editor: 'native',
    });

    const macFiles = createBundlePayloadFiles(manifest, pkg, {
      plist: { ext: 'vst3', executableName: 'Zero Rust Toy' },
    });
    assert.ok(macFiles['Contents/Resources/export.json']);
    assert.ok(macFiles['Contents/Resources/project.package.json']);
    assert.ok(macFiles['Contents/Info.plist']);

    const shellDir = join(scratch, 'shells');
    const outDir = join(scratch, 'out');
    mkdirSync(shellDir, { recursive: true });
    const fakeClap = new Uint8Array([0x7f, 0x45, 0x4c, 0x46, 0x01, 0x02, 0x03, 0x04]);
    const fakeVst3 = new Uint8Array([0x7f, 0x45, 0x4c, 0x46, 0x05, 0x06, 0x07, 0x08]);
    writeFileSync(join(shellDir, 'manifold.clap'), fakeClap);
    writeFileSync(join(shellDir, 'manifold.vst3.so'), fakeVst3);

    const res = await stampPrebuiltExport({
      manifest,
      pkg,
      outDir,
      target: 'x86_64-unknown-linux-gnu',
      wantClap: true,
      wantVst3: true,
      includeEditor: false,
      webDist: null,
      shells: {
        dir: shellDir,
        clap: join(shellDir, 'manifold.clap'),
        vst3: join(shellDir, 'manifold.vst3.so'),
        editorBin: null,
        webView2Loader: null,
        assetsDir: null,
      },
    });

    assert.ok(existsSync(res.artifacts.clap));
    const decoded = decodeExportTrailer(new Uint8Array(readFileSync(res.artifacts.clap)));
    assert.ok(decoded);
    assert.equal(decoded.manifest.name, 'Zero Rust Toy');
    assert.deepEqual(decoded.shellBytes, fakeClap);

    const vst3Export = join(res.artifacts.vst3, 'Contents', 'Resources', 'export.json');
    const vst3Pkg = join(res.artifacts.vst3, 'Contents', 'Resources', 'project.package.json');
    assert.ok(existsSync(vst3Export));
    assert.ok(existsSync(vst3Pkg));
    assert.equal(JSON.parse(readFileSync(vst3Export, 'utf8')).id, 'arts.shamanic.zero.rust.toy');
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
});

test('manifold export CLI automatically selects zero-Rust prebuilt mode when rustc is absent from PATH', () => {
  const scratch = makeScratchDir('manifold-cli-norust-');
  try {
    const devPath = join(scratch, 'tiny.mjs');
    writeFileSync(
      devPath,
      `import { createInstrument, oscillator } from '${join(ROOT, 'packages', 'manifold', 'index.js')}';
export default createInstrument({ id: 'no-rust-cli', name: 'No Rust CLI' }, (d) => {
  d.output(d.add(oscillator({ waveform: 1, frequency: 220 })));
});
`,
    );
    const out = execFileSync(process.execPath, [CLI, 'export', devPath, '--check', '--json'], {
      encoding: 'utf8',
      env: { ...process.env, PATH: dirname(process.execPath) },
    });
    const parsed = JSON.parse(out);
    assert.equal(parsed.ok, true);
    assert.equal(parsed.mode, 'prebuilt');
    assert.equal(parsed.name, 'No Rust CLI');
    assert.equal(parsed.category, 'Instrument');
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
});

test('prebuilt shell release URL helpers format canonical GitHub Release asset names', () => {
  assert.ok(supportedPrebuiltTargets().includes('x86_64-unknown-linux-gnu'));
  assert.ok(supportedPrebuiltTargets().includes('aarch64-apple-darwin'));
  assert.ok(supportedPrebuiltTargets().includes('x86_64-pc-windows-msvc'));
  assert.equal(
    prebuiltShellAssetName('0.2.52', 'x86_64-unknown-linux-gnu'),
    'manifold-shell-v0.2.52-x86_64-unknown-linux-gnu.tar.gz',
  );
  assert.equal(
    prebuiltShellDownloadUrl('v0.2.52', 'aarch64-apple-darwin'),
    'https://github.com/ShamanicArts/manifold/releases/download/v0.2.52/manifold-shell-v0.2.52-aarch64-apple-darwin.tar.gz',
  );
});
