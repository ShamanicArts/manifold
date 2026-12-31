// `manifold bundle-ui`: offline WebView UI bundler replacing per-plugin build-webview.mjs scripts.
import { createRequire } from 'node:module';
import { existsSync, readFileSync } from 'node:fs';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { createDevicePackage } from '../package.js';
import { validateWebView, WORKSPACE_TYPES } from '../presentation.js';
import { PKG_DIR, PKG_META } from './shared.js';

function loadEsbuild() {
  const candidates = [
    resolve(process.cwd(), 'package.json'),
    resolve(PKG_DIR, 'package.json'),
    resolve(PKG_DIR, '..', '..', 'web', 'package.json'),
  ];
  for (const anchor of candidates) {
    if (!existsSync(anchor)) continue;
    try {
      const req = createRequire(anchor);
      const mod = req('esbuild');
      if (mod?.build) return mod;
    } catch {}
  }
  throw new Error(
    'esbuild is required for `manifold bundle-ui` (install `esbuild` in your project devDependencies).',
  );
}

/** Extract control metadata and lowered node/voice target maps from a Manifold Device. */
export async function extractNativeGraphMetadata(device) {
  const pkg = await createDevicePackage(device);
  const project = pkg.state;

  const controlsMeta = {};
  for (const [k, meta] of Object.entries(device.controls ?? {})) {
    controlsMeta[k] = {
      label: meta.label,
      min: meta.min,
      max: meta.max,
      default: meta.default,
      ...(meta.unit ? { unit: meta.unit } : {}),
      ...(meta.scale ? { scale: meta.scale } : {}),
      ...(meta.discrete ? { discrete: true } : {}),
      ...(Array.isArray(meta.choices) ? { choices: [...meta.choices] } : {}),
    };
  }

  const nodesById = new Map((project.signal?.nodes ?? []).map((n) => [n.id, n]));
  const targetsByControl = {};
  for (const ep of project.endpoints ?? []) {
    const ctrlKey = String(ep.path ?? '').replace(/^\//, '');
    if (!ctrlKey) continue;
    const node = nodesById.get(ep.nodeId);
    if (node?.type === 'control-value') {
      const fanout = [];
      for (const edge of project.signal?.connections ?? []) {
        if (edge.from !== ep.nodeId) continue;
        const dstNode = nodesById.get(edge.to);
        if (!dstNode) continue;
        const spec = WORKSPACE_TYPES[dstNode.type];
        const paramId = spec?.inputParameters?.[edge.inputPort];
        if (Number.isInteger(paramId)) fanout.push({ nodeId: edge.to, paramId });
      }
      if (fanout.length > 0) {
        targetsByControl[ctrlKey] = fanout;
        continue;
      }
    }
    if (Number.isInteger(ep.nodeId) && Number.isInteger(ep.id)) {
      targetsByControl[ctrlKey] = [{ nodeId: ep.nodeId, paramId: ep.id }];
    }
  }

  const voiceNodeIds = {};
  const nodeIdsByKey = {};
  for (const inst of project.instances ?? []) {
    if (!inst?.path || !Number.isInteger(inst.nodeId)) continue;
    const tail = String(inst.path).split('/').at(-1) ?? '';
    if (!tail || tail.startsWith('__poly_')) continue;
    nodeIdsByKey[tail] = inst.nodeId;
    const m = tail.match(/^v(\d+)_(.+)$/);
    if (m) {
      const idx = Number(m[1]) - 1;
      const name = m[2];
      if (!voiceNodeIds[name]) voiceNodeIds[name] = [];
      voiceNodeIds[name][idx] = inst.nodeId;
    }
  }

  return {
    controlsMeta,
    nativeGraphMap: { targetsByControl, voiceNodeIds, nodeIdsByKey },
  };
}

async function unwrapDeviceCandidate(val) {
  const built = typeof val === 'function' ? await val({ includeWebView: false }) : val;
  if (built && typeof built === 'object') {
    if (built.synth && typeof built.synth.toProjectJson === 'function') return built.synth;
    if (built.device && typeof built.device.toProjectJson === 'function') return built.device;
    if (built.effect && typeof built.effect.toProjectJson === 'function') return built.effect;
  }
  return built;
}

async function resolveDeviceExport(devicePath, exportName = null) {
  const mod = await import(pathToFileURL(resolve(devicePath)).href);
  if (exportName) {
    if (!(exportName in mod)) {
      throw new Error(`Export "${exportName}" not found in ${devicePath}`);
    }
    return await unwrapDeviceCandidate(mod[exportName]);
  }
  if (mod.default) {
    return await unwrapDeviceCandidate(mod.default);
  }
  for (const val of Object.values(mod)) {
    if (val && typeof val === 'object' && typeof val.toProjectJson === 'function') return val;
  }
  throw new Error(`No Manifold Device export found in ${devicePath}`);
}

function parseCliDefines(rawDefines) {
  if (!rawDefines) return {};
  const list = Array.isArray(rawDefines) ? rawDefines : [rawDefines];
  const out = {};
  for (const entry of list) {
    const str = String(entry ?? '');
    const eq = str.indexOf('=');
    if (eq <= 0) {
      throw new Error(`Invalid --define "${str}". Expected IDENT=JSON_OR_STRING`);
    }
    const key = str.slice(0, eq).trim();
    const rawVal = str.slice(eq + 1);
    if (!key) throw new Error(`Invalid --define "${str}": empty identifier`);
    try {
      JSON.parse(rawVal);
      out[key] = rawVal;
    } catch {
      out[key] = JSON.stringify(rawVal);
    }
  }
  return out;
}

/**
 * Bundle a custom WebView UI entry point into a validated `device.webView(...)`
 * generated ES module with optional inlined CSS, control metadata, and graph map defines.
 */
export async function buildWebViewBundle({
  entry,
  out,
  devicePath = null,
  deviceExport = null,
  cssPath = null,
  role = 'instrument',
  width = 1440,
  height = 900,
  prefix = '',
  cssDefine = '__MANIFOLD_WEBVIEW_CSS__',
  controlsDefine = '__MANIFOLD_CONTROLS_META__',
  graphDefine = '__MANIFOLD_NATIVE_GRAPH_MAP__',
  external = ['@shamanicarts/manifold/ui'],
  define = {},
  minify = true,
  uiVersion = PKG_META.version,
}) {
  const absEntry = resolve(entry);
  const absOut = resolve(out ?? resolve(dirname(absEntry), 'webview-source.generated.js'));
  const esbuild = loadEsbuild();

  const mergedDefine = { ...define };
  let controlsMeta = null;
  let nativeGraphMap = null;

  if (cssPath) {
    const cssText = readFileSync(resolve(cssPath), 'utf8');
    mergedDefine[cssDefine] = JSON.stringify(cssText);
  }
  if (devicePath) {
    const resolved = await resolveDeviceExport(devicePath, deviceExport);
    const extracted = await extractNativeGraphMetadata(resolved);
    controlsMeta = extracted.controlsMeta;
    nativeGraphMap = extracted.nativeGraphMap;
    mergedDefine[controlsDefine] = JSON.stringify(controlsMeta);
    mergedDefine[graphDefine] = JSON.stringify(nativeGraphMap);
  }

  const res = await esbuild.build({
    entryPoints: [absEntry],
    bundle: true,
    write: false,
    format: 'esm',
    target: 'es2022',
    platform: 'browser',
    minify,
    external,
    define: mergedDefine,
  });

  const bundled = res.outputFiles[0].text;
  const normalizedSource = bundled.replace(
    /export\s*\{\s*([A-Za-z_$][\w$]*)\s+as\s+default\s*\}\s*;?\s*$/,
    'export default $1;\n',
  );

  const validated = validateWebView({
    version: 1,
    role,
    width: Number(width),
    height: Number(height),
    dependencies: { '@shamanicarts/manifold/ui': uiVersion },
    source: normalizedSource,
  });

  const cleanPrefix = prefix
    ? `${String(prefix)
        .replace(/[^A-Za-z0-9_]/g, '')
        .toUpperCase()}_`
    : '';
  const generated =
    `// AUTO-GENERATED by \`manifold bundle-ui\` — do not hand-edit.\n` +
    `export const ${cleanPrefix}WEBVIEW_UI_VERSION = ${JSON.stringify(uiVersion)};\n` +
    `export const ${cleanPrefix}WEBVIEW_WIDTH = ${validated.width};\n` +
    `export const ${cleanPrefix}WEBVIEW_HEIGHT = ${validated.height};\n` +
    `export const ${cleanPrefix}WEBVIEW_SOURCE = ${JSON.stringify(validated.source)};\n` +
    `export const ${cleanPrefix}WEBVIEW_SPEC = Object.freeze({\n` +
    `  version: 1,\n` +
    `  role: ${JSON.stringify(validated.role)},\n` +
    `  width: ${validated.width},\n` +
    `  height: ${validated.height},\n` +
    `  dependencies: Object.freeze({ '@shamanicarts/manifold/ui': ${JSON.stringify(uiVersion)} }),\n` +
    `  source: ${cleanPrefix}WEBVIEW_SOURCE,\n` +
    `});\n`;

  await mkdir(dirname(absOut), { recursive: true });
  await writeFile(absOut, generated, 'utf8');

  return {
    ok: true,
    entry: absEntry,
    out: absOut,
    bytes: Buffer.byteLength(validated.source, 'utf8'),
    uiVersion,
    role: validated.role,
    width: validated.width,
    height: validated.height,
    controlCount: controlsMeta ? Object.keys(controlsMeta).length : 0,
    targetCount: nativeGraphMap ? Object.keys(nativeGraphMap.targetsByControl).length : 0,
  };
}

export async function cmdBundleUi(positionals, flags) {
  if (flags.help || !positionals[0]) {
    console.log(
      'Usage: manifold bundle-ui <entry.js> [--out <webview-source.generated.js>]\n' +
        '                          [--device <device.js>] [--device-export <name>] [--css <styles.css>]\n' +
        '                          [--role instrument|effect] [--width 1440] [--height 900]\n' +
        '                          [--prefix <NAME>] [--css-define <IDENT>] [--controls-define <IDENT>]\n' +
        '                          [--graph-define <IDENT>] [--define IDENT=JSON]... [--external <a,b>]\n' +
        '                          [--no-minify] [--json]\n' +
        '  Bundle a custom WebView UI entry into a validated offline device.webView() ES module.',
    );
    return flags.help ? 0 : 2;
  }

  const extraExternal =
    typeof flags.external === 'string' && flags.external.trim()
      ? flags.external
          .split(',')
          .map((s) => s.trim())
          .filter(Boolean)
      : [];
  const external = [...new Set(['@shamanicarts/manifold/ui', ...extraExternal])];

  const result = await buildWebViewBundle({
    entry: positionals[0],
    out: flags.out,
    devicePath: flags.device ?? null,
    deviceExport: flags['device-export'] ?? null,
    cssPath: flags.css ?? null,
    role: flags.role ?? 'instrument',
    width: flags.width ? Number(flags.width) : 1440,
    height: flags.height ? Number(flags.height) : 900,
    prefix: flags.prefix ?? '',
    cssDefine: flags['css-define'] ?? '__MANIFOLD_WEBVIEW_CSS__',
    controlsDefine: flags['controls-define'] ?? '__MANIFOLD_CONTROLS_META__',
    graphDefine: flags['graph-define'] ?? '__MANIFOLD_NATIVE_GRAPH_MAP__',
    external,
    define: parseCliDefines(flags.define),
    minify: flags['no-minify'] ? false : true,
  });

  if (flags.json) {
    console.log(JSON.stringify(result, null, 2));
  } else {
    const kb = (result.bytes / 1024).toFixed(1);
    console.log(
      `Bundled WebView UI -> ${result.out} (${kb} KB, ui@${result.uiVersion}, ${result.width}x${result.height}` +
        (result.controlCount
          ? `, ${result.controlCount} controls, ${result.targetCount} targets`
          : '') +
        ')',
    );
  }
  return 0;
}
