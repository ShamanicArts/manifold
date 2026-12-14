// Turn an author's Device module (verbatim `.js` or erasable `.ts`) into a PsychoScript cell.
//
// PsychoScript programs have no module loader: `export` is a syntax error and `import` only
// binds host globals. Authors still write ordinary Manifold modules, so this rewrites the two
// module forms in place, keeping every line where it was so diagnostics point at the author's
// own text:
//   import { createEffect, svf as filter } from '@shamanicarts/manifold'
//     -> const { createEffect, svf: filter } = __manifoldExports;
//   export default effect;   -> return effect;
//   export const x = ...;    -> const x = ...;
// Both are found with PsychoScript's own parser (JS or TypeScript), never with a regex over
// the whole text, so strings, comments and template literals are left alone.

const MANIFOLD_MODULES = new Set(['@shamanicarts/manifold', 'manifold']);
const EXPORTS_UNAVAILABLE = "Exports aren't available";
const MAX_REWRITES = 256;

/** Offset of a 1-based line and column in `source`. */
function offsetOf(source, { line, column }) {
  let offset = 0;
  for (let current = 1; current < line; current++) {
    const next = source.indexOf('\n', offset);
    if (next < 0) return -1;
    offset = next + 1;
  }
  return offset + column - 1;
}

function locationOf(source, offset) {
  const before = source.slice(0, offset);
  const line = (before.match(/\n/g) ?? []).length + 1;
  return { line, column: offset - before.lastIndexOf('\n') };
}

// Spaces for everything except newlines, so line numbers stay where they were.
const blank = (text) => text.replace(/[^\n]/g, ' ');
const keepLines = (replacement, original) =>
  replacement + '\n'.repeat((original.match(/\n/g) ?? []).length);
const padTo = (replacement, original) =>
  original.includes('\n')
    ? keepLines(replacement, original)
    : replacement + ' '.repeat(Math.max(0, original.length - replacement.length));

function rewriteExportAt(source, offset) {
  const rest = source.slice(offset);
  const defaultMatch = /^export\s+default\b/.exec(rest);
  if (defaultMatch) {
    // `return` must stay on the line of its value, or ASI would return undefined.
    const replacement = defaultMatch[0].includes('\n')
      ? 'return '
      : padTo('return', defaultMatch[0]);
    return source.slice(0, offset) + replacement + rest.slice(defaultMatch[0].length);
  }
  const listMatch = /^export\s*\{([^}]*)\}\s*;?/.exec(rest);
  if (listMatch) {
    const defaultEntry = listMatch[1]
      .split(',')
      .map((entry) => entry.trim().split(/\s+as\s+/))
      .find(([, exported]) => exported === 'default');
    const replacement = defaultEntry
      ? padTo(`return ${defaultEntry[0]};`, listMatch[0])
      : blank(listMatch[0]);
    return source.slice(0, offset) + replacement + rest.slice(listMatch[0].length);
  }
  const declarationMatch = /^export(\s+)(?=const|let|var|function|async|class|interface|type)/.exec(
    rest,
  );
  if (declarationMatch) {
    return source.slice(0, offset) + blank('export') + rest.slice('export'.length);
  }
  return null;
}

function importReplacement(node) {
  const destructured = [];
  const whole = [];
  for (const specifier of node.specifiers) {
    if (specifier.type === 'ImportSpecifier') {
      const imported = specifier.imported.name ?? specifier.imported.value;
      const local = specifier.local.name;
      destructured.push(imported === local ? local : `${JSON.stringify(imported)}: ${local}`);
    } else {
      // `import * as M` and `import M` both see the whole authoring surface.
      whole.push(`const ${specifier.local.name} = __manifoldExports;`);
    }
  }
  const parts = [...whole];
  if (destructured.length)
    parts.unshift(`const { ${destructured.join(', ')} } = __manifoldExports;`);
  return parts.join(' ');
}

/**
 * Rewrite author source into the body of the confined author function.
 * Returns `{ ok: true, code }` or `{ ok: false, error }` with PsychoScript's own diagnostic
 * (kind, message with the source caret, location, suggestions).
 */
export function prepareAuthorSource(source, { parseProgram, typescript }) {
  let code = String(source);
  for (let attempt = 0; attempt <= MAX_REWRITES; attempt++) {
    const parsed = parseProgram(code, { typescript });
    if (parsed.ok) {
      const foreign = parsed.program.body.find(
        (node) => node.type === 'ImportDeclaration' && !MANIFOLD_MODULES.has(node.source.value),
      );
      if (foreign) {
        return {
          ok: false,
          error: {
            kind: 'UnsupportedImport',
            message:
              `Cannot import "${foreign.source.value}" in a confined Device: ` +
              'only @shamanicarts/manifold is available',
            location: locationOf(code, foreign.start),
            suggestions: ['@shamanicarts/manifold'],
          },
        };
      }
      const edits = parsed.program.body
        .filter(
          (node) => node.type === 'ImportDeclaration' && MANIFOLD_MODULES.has(node.source.value),
        )
        .map((node) => ({
          start: node.start,
          end: node.end,
          text: keepLines(importReplacement(node), code.slice(node.start, node.end)),
        }))
        .sort((a, b) => b.start - a.start);
      for (const edit of edits) {
        code = code.slice(0, edit.start) + edit.text + code.slice(edit.end);
      }
      return { ok: true, code };
    }
    const { error } = parsed;
    const atExport = error.message?.includes(EXPORTS_UNAVAILABLE) && error.location;
    const rewritten = atExport ? rewriteExportAt(code, offsetOf(code, error.location)) : null;
    if (rewritten === null) {
      // A real syntax error: report it against the author's original text.
      const original = parseProgram(String(source), { typescript });
      const reported = !original.ok && !original.error.message?.includes(EXPORTS_UNAVAILABLE);
      return { ok: false, error: reported ? original.error : error };
    }
    code = rewritten;
  }
  return {
    ok: false,
    error: { kind: 'UnsupportedSyntax', message: `More than ${MAX_REWRITES} export statements` },
  };
}
