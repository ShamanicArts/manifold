// Argument parsing and device loading shared by every manifold CLI command.
import { existsSync } from 'node:fs';
import { readFile } from 'node:fs/promises';
import * as nodeModule from 'node:module';
import { resolve, sep } from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDevice } from '../device.js';
import { PKG_DIR, PKG_META } from './shared.js';

let selfResolveRegistered = false;

function buildBundledExportMap() {
  if (!PKG_DIR) return {};
  const map = {};
  for (const [subpath, target] of Object.entries(PKG_META.exports ?? {})) {
    const rel = typeof target === 'string' ? target : target?.default;
    if (!rel) continue;
    const key =
      subpath === '.' ? '@shamanicarts/manifold' : `@shamanicarts/manifold/${subpath.slice(2)}`;
    map[key] = pathToFileURL(resolve(PKG_DIR, rel)).href;
  }
  return map;
}

function isInsideDir(candidate, dir) {
  return candidate === dir || candidate.startsWith(dir.endsWith(sep) ? dir : dir + sep);
}

function resolveBundledSpecifier(specifier, exportMap) {
  if (exportMap[specifier]) return exportMap[specifier];
  const prefix = '@shamanicarts/manifold/';
  if (!specifier.startsWith(prefix)) return null;
  const candidate = resolve(PKG_DIR, specifier.slice(prefix.length));
  if (!isInsideDir(candidate, PKG_DIR) || !existsSync(candidate)) return null;
  return pathToFileURL(candidate).href;
}

/**
 * Let a globally installed `manifold` CLI import user Device files that write
 * `import ... from '@shamanicarts/manifold'` even when no local `node_modules`
 * has been installed yet. Project-local `node_modules` always wins when present.
 */
function ensureManifoldSelfResolve() {
  if (selfResolveRegistered || !PKG_DIR) return;
  selfResolveRegistered = true;
  let exportMap;
  try {
    exportMap = buildBundledExportMap();
  } catch {
    return;
  }
  try {
    if (typeof nodeModule.registerHooks === 'function') {
      nodeModule.registerHooks({
        resolve(specifier, context, nextResolve) {
          try {
            return nextResolve(specifier, context);
          } catch (err) {
            const fallback = resolveBundledSpecifier(specifier, exportMap);
            if (fallback) return { url: fallback, shortCircuit: true };
            throw err;
          }
        },
      });
      return;
    }
    if (typeof nodeModule.register === 'function') {
      const loaderSource = `
        import { existsSync } from 'node:fs';
        import { resolve as resolvePath, sep } from 'node:path';
        import { pathToFileURL } from 'node:url';
        let cfg = { pkgDir: '', exportMap: {} };
        export function initialize(data) { cfg = data; }
        export async function resolve(specifier, context, nextResolve) {
          try {
            return await nextResolve(specifier, context);
          } catch (err) {
            if (cfg.exportMap[specifier]) {
              return { url: cfg.exportMap[specifier], shortCircuit: true };
            }
            const prefix = '@shamanicarts/manifold/';
            if (specifier.startsWith(prefix)) {
              const candidate = resolvePath(cfg.pkgDir, specifier.slice(prefix.length));
              const root = cfg.pkgDir.endsWith(sep) ? cfg.pkgDir : cfg.pkgDir + sep;
              if ((candidate === cfg.pkgDir || candidate.startsWith(root)) && existsSync(candidate)) {
                return { url: pathToFileURL(candidate).href, shortCircuit: true };
              }
            }
            throw err;
          }
        }
      `;
      nodeModule.register(
        `data:text/javascript,${encodeURIComponent(loaderSource)}`,
        import.meta.url,
        {
          data: { pkgDir: PKG_DIR, exportMap },
        },
      );
    }
  } catch {
    // Non-Node runtimes (e.g. Deno/Bun) resolve via their own loader.
  }
}

export function parseArgs(argv) {
  const positionals = [];
  const flags = {};
  const repeatable = new Set(['compare', 'module', 'define']);
  const setFlag = (key, value) => {
    if (repeatable.has(key)) {
      if (!Array.isArray(flags[key])) flags[key] = [];
      flags[key].push(value);
    } else {
      flags[key] = value;
    }
  };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--') {
      positionals.push(...argv.slice(i + 1));
      break;
    }
    if (arg.startsWith('--')) {
      const eq = arg.indexOf('=');
      if (eq > 0) {
        setFlag(arg.slice(2, eq), arg.slice(eq + 1));
      } else {
        const key = arg.slice(2);
        const next = argv[i + 1];
        if (
          next !== undefined &&
          !next.startsWith('--') &&
          ![
            'json',
            'help',
            'isolated',
            'effect',
            'instrument',
            'rack',
            'blood',
            'web',
            'wasm',
            'native',
            'all',
            'no-test',
            'standalone',
            'no-web-build',
            'no-editor',
            'no-minify',
            'no-mdns',
            'confined',
            'check',
            'force',
            'install',
            'prebuilt',
            'compile',
            'ui',
            'propose-layouts',
            'allow-silent',
            'strict',
          ].includes(key)
        ) {
          setFlag(key, next);
          i++;
        } else {
          setFlag(key, true);
        }
      }
    } else if (arg === '-h') {
      flags.help = true;
    } else {
      positionals.push(arg);
    }
  }
  return { positionals, flags };
}

let reloadImportSeq = 0;

export async function loadDeviceModule(filePath, options = {}) {
  const abs = resolve(filePath);
  if (!existsSync(abs)) throw new Error(`File not found: ${abs}`);
  if (abs.endsWith('.json')) {
    return { abs, device: null, project: JSON.parse(await readFile(abs, 'utf8')) };
  }
  ensureManifoldSelfResolve();
  const baseHref = pathToFileURL(abs).href;
  const specifier = options.cacheBust
    ? `${baseHref}?manifold_reload=${Date.now()}-${++reloadImportSeq}`
    : baseHref;
  const mod = await import(specifier);
  const candidates = [mod.default, ...Object.values(mod)];
  for (const val of candidates) {
    if (isDevice(val)) return { abs, device: val, project: null };
  }
  // Support Devices created by a separate installed copy of @shamanicarts/manifold (e.g. global CLI vs local node_modules).
  for (const val of candidates) {
    if (
      val &&
      typeof val === 'object' &&
      typeof val.toProjectJson === 'function' &&
      typeof val.id === 'string'
    ) {
      return { abs, device: null, foreignDevice: val, project: JSON.parse(val.toProjectJson()) };
    }
  }
  throw new Error(`${filePath} does not export a Manifold Device (export default device)`);
}

export function parseCliControlValue(raw) {
  const trimmed = raw.trim();
  if (!trimmed) return NaN;
  if (trimmed === 'true') return true;
  if (trimmed === 'false') return false;
  const num = Number(trimmed);
  return Number.isFinite(num) ? num : trimmed;
}

export function parseControlAssignments(str) {
  if (!str) return {};
  const result = {};
  for (const part of String(str)
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean)) {
    const eq = part.indexOf('=');
    if (eq <= 0) throw new Error(`Invalid --set entry "${part}". Expected key=value`);
    const key = part.slice(0, eq).trim();
    const val = parseCliControlValue(part.slice(eq + 1));
    if (typeof val === 'number' && !Number.isFinite(val))
      throw new Error(`Invalid value in --set "${part}"`);
    result[key] = val;
  }
  return result;
}

export function parseCompares(raw) {
  if (!raw) return [];
  const entries = (Array.isArray(raw) ? raw : [raw])
    .flatMap((item) => String(item).split(','))
    .map((s) => s.trim())
    .filter(Boolean);
  return entries.map((str) => {
    const eq = str.indexOf('=');
    const colon = str.indexOf(':', eq + 1);
    if (eq <= 0 || colon <= eq + 1) {
      throw new Error(
        `Invalid --compare "${str}". Expected key=valA:valB (e.g. cutoff=300:8000 or mode=lowpass:highpass)`,
      );
    }
    const key = str.slice(0, eq).trim();
    const a = parseCliControlValue(str.slice(eq + 1, colon));
    const b = parseCliControlValue(str.slice(colon + 1));
    if (
      (typeof a === 'number' && !Number.isFinite(a)) ||
      (typeof b === 'number' && !Number.isFinite(b))
    ) {
      throw new Error(`Invalid values in --compare "${str}"`);
    }
    return { key, a, b };
  });
}

/**
 * Load a Device inside the PsychoScript sandbox instead of importing it: the file is read as
 * text and never executed by Node. Failures throw with the confined diagnostic attached, so
 * `--json` prints its kind, location and suggestions.
 */
export async function loadConfinedDeviceModule(filePath, flags = {}) {
  const abs = resolve(filePath);
  if (!existsSync(abs)) throw new Error(`File not found: ${abs}`);
  const { runConfinedDevice } = await import('../confined-runner.js');
  const timeoutMs = flags.timeout === undefined ? undefined : Number(flags.timeout);
  const result = await runConfinedDevice(await readFile(abs, 'utf8'), {
    typescript: /\.[cm]?ts$/.test(abs),
    ...(Number.isFinite(timeoutMs) ? { timeoutMs } : {}),
  });
  if (!result.ok) {
    const { kind, message, code, location, suggestions, details } = result.error;
    const where = location ? ` (${abs}:${location.line}:${location.column})` : '';
    const error = new Error(`${message.split('\n')[0]}${where}`);
    error.name = kind;
    error.code = code ?? kind;
    error.details = {
      ...(details ? { ...details } : {}),
      kind,
      confined: true,
      ...(location ? { location } : {}),
      ...(suggestions ? { suggestions } : {}),
      ...(result.logs.length ? { logs: result.logs } : {}),
      message,
    };
    throw error;
  }
  return {
    abs,
    device: null,
    project: result.project,
    lowered: { project: result.project, view: result.view, identity: result.identity },
    confined: { logs: result.logs, warnings: result.warnings },
  };
}

/** `--confined` picks the sandboxed loader; otherwise the module is imported natively. */
export function loadDeviceForCommand(filePath, flags) {
  return flags.confined ? loadConfinedDeviceModule(filePath, flags) : loadDeviceModule(filePath);
}
