import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, extname, join, posix } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { parse } from 'acorn';

const CLI = fileURLToPath(new URL('../../packages/manifold/cli.js', import.meta.url));
const TEST_DIR = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = fileURLToPath(new URL('../..', import.meta.url));
const PKG_ROOT = join(REPO_ROOT, 'packages', 'manifold');

function runCli(args, options = {}) {
  return spawnSync(process.execPath, [CLI, ...args], {
    encoding: 'utf8',
    ...options,
  });
}

test('manifold init writes .npmrc and refuses to overwrite without --force', () => {
  const scratch = mkdtempSync(join(TEST_DIR, '.tmp-wave1-init-'));
  try {
    const projectDir = join(scratch, 'demo-synth');
    const first = runCli(['init', projectDir, '--instrument', '--web']);
    assert.equal(first.status, 0, first.stderr);
    assert.equal(
      readFileSync(join(projectDir, '.npmrc'), 'utf8'),
      '@jsr:registry=https://npm.jsr.io\n',
    );
    const pkg = JSON.parse(readFileSync(join(projectDir, 'package.json'), 'utf8'));
    assert.match(pkg.dependencies['@shamanicarts/manifold'], /^npm:@jsr\/shamanicarts__manifold@/);

    writeFileSync(join(projectDir, 'instrument.js'), '// keep me\n');
    const savedPackage = readFileSync(join(projectDir, 'package.json'), 'utf8');
    const blocked = runCli(['init', projectDir, '--instrument', '--web']);
    assert.equal(blocked.status, 1);
    assert.match(blocked.stderr, /Refusing to overwrite existing file/);
    assert.match(blocked.stderr, /instrument\.js/);
    assert.match(blocked.stderr, /--force/);
    assert.equal(readFileSync(join(projectDir, 'instrument.js'), 'utf8'), '// keep me\n');
    assert.equal(readFileSync(join(projectDir, 'package.json'), 'utf8'), savedPackage);

    const blockedExplicitFalse = runCli([
      'init',
      projectDir,
      '--instrument',
      '--web',
      '--force=false',
    ]);
    assert.equal(blockedExplicitFalse.status, 1);
    assert.equal(readFileSync(join(projectDir, 'instrument.js'), 'utf8'), '// keep me\n');

    const forced = runCli(['init', projectDir, '--instrument', '--web', '--force']);
    assert.equal(forced.status, 0, forced.stderr);
    assert.match(readFileSync(join(projectDir, 'instrument.js'), 'utf8'), /createInstrument/);
    assert.equal(
      readFileSync(join(projectDir, '.npmrc'), 'utf8'),
      '@jsr:registry=https://npm.jsr.io\n',
    );

    const forcedShort = runCli(['init', '-f', projectDir, '--instrument', '--web']);
    assert.equal(forcedShort.status, 0, forcedShort.stderr);

    // Existing .npmrc auth lines and package.json must be preserved without --force.
    const existingDir = join(scratch, 'existing-repo');
    writeFileSync(join(scratch, 'seed.txt'), 'ok');
    const pre = runCli(['init', existingDir, '--instrument', '--web']);
    assert.equal(pre.status, 0, pre.stderr);
    rmSync(join(existingDir, 'instrument.js'), { force: true });
    rmSync(join(existingDir, 'index.html'), { force: true });
    rmSync(join(existingDir, 'README.md'), { force: true });
    writeFileSync(join(existingDir, '.npmrc'), '//registry.npmjs.org/:_authToken=secret\n');
    const second = runCli(['init', existingDir, '--instrument', '--web']);
    assert.equal(second.status, 0, second.stderr);
    const mergedNpmrc = readFileSync(join(existingDir, '.npmrc'), 'utf8');
    assert.match(mergedNpmrc, /_authToken=secret/);
    assert.match(mergedNpmrc, /@jsr:registry=https:\/\/npm\.jsr\.io/);
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
});

test('manifold render rejects --seconds 99999 with a clean CLI error', () => {
  const device = join(PKG_ROOT, 'examples', 'filter-instrument.js');
  const result = runCli(['render', device, '--seconds', '99999']);
  assert.equal(result.status, 1);
  assert.match(result.stderr, /Invalid --seconds/);
  assert.match(result.stderr, /3600/);
  assert.doesNotMatch(result.stderr, /Array buffer allocation failed/);

  const tooManyFrames = runCli(['render', device, '--seconds', '3600', '--rate', '96000']);
  assert.equal(tooManyFrames.status, 1);
  assert.match(tooManyFrames.stderr, /Render is too large/);
  assert.match(tooManyFrames.stderr, /200000000/);
});

test(
  'manifold export --format auv3 --check exits non-zero on Linux',
  { skip: process.platform === 'darwin' },
  () => {
    const device = join(PKG_ROOT, 'examples', 'filter-instrument.js');
    const result = runCli(['export', device, '--format', 'auv3', '--check']);
    assert.equal(result.status, 1);
    assert.match(result.stderr, /Audio Unit export \(auv3\) requires a macOS host/);
  },
);

test('flagship README snippet builds its graph without GraphContractError', async () => {
  const readme = readFileSync(join(REPO_ROOT, 'README.md'), 'utf8');
  const match = readme.match(/```js\n([\s\S]*?)```/);
  assert.ok(match, 'README.md should contain a JavaScript example block');
  const snippet = match[1];
  assert.match(snippet, /direction: 'Ping-pong'/);
  assert.doesNotMatch(snippet, /up-down/);

  const marker = '// Inside a user gesture';
  const declarationEnd = snippet.indexOf(marker);
  assert.ok(declarationEnd > 0, 'flagship snippet should keep the browser-playback marker');
  const moduleSource = `${snippet.slice(0, declarationEnd)}\nexport default synth;\n`;
  const modulePath = join(TEST_DIR, `.tmp-wave1-readme-${process.pid}-${Date.now()}.mjs`);
  try {
    writeFileSync(modulePath, moduleSource);
    const imported = await import(pathToFileURL(modulePath).href);
    assert.equal(imported.default.id, 'dub-keys');
  } finally {
    rmSync(modulePath, { force: true });
  }
});

function resolveRelativeImport(fromRel, specifier) {
  const base = posix.normalize(posix.join(posix.dirname(fromRel), specifier));
  const candidates = [base];
  if (!extname(base)) {
    candidates.push(`${base}.js`, `${base}/index.js`);
  }
  for (const candidate of candidates) {
    if (existsSync(join(PKG_ROOT, candidate))) return candidate;
  }
  return base;
}

function collectJsRelativeImports(source) {
  const specifiers = [];
  let ast = null;
  try {
    ast = parse(source, { ecmaVersion: 'latest', sourceType: 'module', allowHashBang: true });
  } catch {
    ast = null;
  }
  if (!ast) {
    for (const m of source.matchAll(
      /(?:from\s+|import\s*\(\s*|import\s+)['"](\.\.?\/[^'"]+)['"]/g,
    )) {
      specifiers.push(m[1]);
    }
    return specifiers;
  }
  const visit = (node) => {
    if (!node || typeof node !== 'object') return;
    if (Array.isArray(node)) {
      for (const child of node) visit(child);
      return;
    }
    if (
      (node.type === 'ImportDeclaration' ||
        node.type === 'ExportNamedDeclaration' ||
        node.type === 'ExportAllDeclaration') &&
      node.source &&
      typeof node.source.value === 'string' &&
      node.source.value.startsWith('.')
    ) {
      specifiers.push(node.source.value);
    }
    if (
      node.type === 'ImportExpression' &&
      node.source &&
      node.source.type === 'Literal' &&
      typeof node.source.value === 'string' &&
      node.source.value.startsWith('.')
    ) {
      specifiers.push(node.source.value);
    }
    for (const value of Object.values(node)) {
      if (value && typeof value === 'object') visit(value);
    }
  };
  visit(ast);
  return specifiers;
}

function collectDtsRelativeImports(source) {
  const specifiers = [];
  for (const m of source.matchAll(/(?:from\s+|import\s*\(\s*)['"](\.\.?\/[^'"]+)['"]/g)) {
    specifiers.push(m[1]);
  }
  return specifiers;
}

function collectCssRelativeImports(source) {
  const specifiers = [];
  for (const m of source.matchAll(/@import\s+(?:url\()?['"](\.\.?\/[^'"]+)['"]/g)) {
    specifiers.push(m[1]);
  }
  for (const m of source.matchAll(/url\(['"]?(\.\.?\/[^)'"]+)['"]?\)/g)) {
    specifiers.push(m[1]);
  }
  return specifiers;
}

function isCoveredByInclude(relPath, include) {
  return include.some((entry) => {
    const clean = entry.replace(/^\.\//, '').replace(/\/$/, '');
    return relPath === clean || relPath.startsWith(`${clean}/`);
  });
}

test('every file referenced by jsr.json exports is present and covered by publish.include', () => {
  const jsr = JSON.parse(readFileSync(join(PKG_ROOT, 'jsr.json'), 'utf8'));
  const pkg = JSON.parse(readFileSync(join(PKG_ROOT, 'package.json'), 'utf8'));
  const include = jsr.publish.include;
  assert.ok(include.includes('SKILL.md'), 'publish.include must include SKILL.md');
  assert.ok(
    isCoveredByInclude('ui/manifold-ui.css', include),
    'publish.include must cover ui/manifold-ui.css',
  );
  assert.ok(
    isCoveredByInclude('ui/project-view.css', include),
    'publish.include must cover ui/project-view.css',
  );
  for (const exportPath of ['./SKILL.md', './ui/manifold-ui.css', './ui/project-view.css']) {
    assert.equal(
      pkg.exports[exportPath],
      exportPath,
      `package.json exports should expose ${exportPath}`,
    );
    assert.equal(
      jsr.exports[exportPath],
      undefined,
      `jsr.json exports must not include non-JS/TS asset ${exportPath} (breaks deno publish)`,
    );
  }

  const roots = new Set(Object.values(jsr.exports).map((target) => target.replace(/^\.\//, '')));
  for (const target of Object.values(pkg.exports)) {
    if (typeof target === 'string') {
      roots.add(target.replace(/^\.\//, ''));
    } else {
      if (target.default) roots.add(target.default.replace(/^\.\//, ''));
      if (target.types) roots.add(target.types.replace(/^\.\//, ''));
    }
  }

  const seen = new Set();
  const queue = [...roots];
  while (queue.length) {
    const rel = queue.pop().replace(/^\.\//, '');
    if (seen.has(rel)) continue;
    seen.add(rel);
    const abs = join(PKG_ROOT, rel);
    assert.ok(existsSync(abs), `referenced package file is missing: ${rel}`);
    assert.ok(
      isCoveredByInclude(rel, include),
      `${rel} is referenced by an exported entrypoint but not covered by jsr.json publish.include`,
    );
    if (rel.endsWith('.js') || rel.endsWith('.mjs')) {
      const source = readFileSync(abs, 'utf8');
      for (const specifier of collectJsRelativeImports(source)) {
        queue.push(resolveRelativeImport(rel, specifier));
      }
    } else if (rel.endsWith('.d.ts')) {
      const source = readFileSync(abs, 'utf8');
      for (const specifier of collectDtsRelativeImports(source)) {
        queue.push(resolveRelativeImport(rel, specifier));
      }
    } else if (rel.endsWith('.css')) {
      const source = readFileSync(abs, 'utf8');
      for (const specifier of collectCssRelativeImports(source)) {
        queue.push(resolveRelativeImport(rel, specifier));
      }
    }
  }
  assert.ok(seen.size > 100, 'expected the export graph to cover the package entrypoints');
});
