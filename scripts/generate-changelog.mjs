#!/usr/bin/env node
/**
 * Automatic changelog and GitHub Release notes generator for Manifold.
 *
 * Zero-dependency ESM script driven by git history & Conventional Commits.
 *
 * Usage:
 *   node scripts/generate-changelog.mjs --release 0.2.61 [--crates-version 0.2.61] [--js-only] [--write CHANGELOG.md] [--notes-out dist-release/RELEASE_NOTES.md]
 *   node scripts/generate-changelog.mjs --extract v0.2.61 [--changelog CHANGELOG.md] [--out dist-release/RELEASE_NOTES.md]
 *   node scripts/generate-changelog.mjs --backfill [--since v0.2.50] [--write CHANGELOG.md]
 */

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO_URL = 'https://github.com/ShamanicArts/manifold';
const CHANGELOG_HEADER = `# Changelog

All notable changes to **Manifold** (\`@shamanicarts/manifold\` and the Rust workspace crates) are documented in this file.
Release notes are generated automatically on every \`vX.Y.Z\` release via \`scripts/generate-changelog.mjs\`.
`;

const NOISE_SUBJECT_RE =
  /^(?:release(?:\([^)]+\))?:\s*v?\d+\.\d+\.\d+|merge\s+(?:pull request|branch)\b)/i;
const REBUILD_CHORE_RE = /^chore\((?:wasm|release|deps|generated)\):/i;
const CONVENTIONAL_RE = /^([a-z][a-z0-9_-]*)(?:\(([^)]+)\))?(!)?:\s+(.+)$/i;

function git(args, { allowFailure = false } = {}) {
  try {
    return execFileSync('git', args, {
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
      maxBuffer: 16 * 1024 * 1024,
    }).trimEnd();
  } catch (err) {
    if (allowFailure) return '';
    throw err;
  }
}

export function normalizeVersion(tagOrVer) {
  return String(tagOrVer || '').replace(/^v/i, '').trim();
}

export function isPrereleaseVersion(tagOrVer) {
  return /-/.test(normalizeVersion(tagOrVer));
}

export function listVersionTags() {
  const out = git(['tag', '--list', 'v*', '--sort=-v:refname'], { allowFailure: true });
  if (!out) return [];
  return out
    .split('\n')
    .map((s) => s.trim())
    .filter((s) => /^v\d+\.\d+\.\d+$/.test(s));
}

export function findPreviousTag(targetVer) {
  const targetTag = `v${normalizeVersion(targetVer)}`;
  const tags = listVersionTags();
  const idx = tags.indexOf(targetTag);
  if (idx >= 0) {
    return tags[idx + 1] ?? null;
  }
  return tags[0] ?? null;
}

export function readCommits(fromRef, toRef = 'HEAD') {
  const range = fromRef ? `${fromRef}..${toRef}` : toRef;
  const format = '%H%x1f%h%x1f%ad%x1f%s%x1f%b%x1e';
  const out = git(['log', '--no-merges', '--date=short', `--format=${format}`, range], {
    allowFailure: true,
  });
  if (!out) return [];
  return out
    .split('\x1e')
    .map((entry) => entry.trim())
    .filter(Boolean)
    .map((entry) => {
      const [hash = '', shortHash = '', date = '', subject = '', body = ''] = entry.split('\x1f');
      return {
        hash: hash.trim(),
        shortHash: shortHash.trim(),
        date: date.trim(),
        subject: subject.trim(),
        body: body.trim(),
      };
    })
    .filter((c) => c.subject.length > 0);
}

export function parseCommitSubject(commit) {
  const subject = String(commit.subject || '').trim();
  const body = String(commit.body || '');
  if (!subject || NOISE_SUBJECT_RE.test(subject)) {
    return null;
  }

  const breakingFooter = /^BREAKING[- ]CHANGE:\s*(.+)$/im.exec(body);
  const match = CONVENTIONAL_RE.exec(subject);

  if (match) {
    const rawType = match[1].toLowerCase();
    const scope = match[2]
      ? match[2]
          .split(',')
          .map((s) => s.trim())
          .filter(Boolean)
          .join(', ')
      : '';
    const breaking = Boolean(match[3]) || Boolean(breakingFooter);
    const description = match[4].trim();
    const isRebuildChore = REBUILD_CHORE_RE.test(subject);

    let category = 'changed';
    if (breaking) {
      category = 'breaking';
    } else if (rawType === 'feat' || rawType === 'ui') {
      category = 'added';
    } else if (rawType === 'perf') {
      category = 'performance';
    } else if (rawType === 'fix') {
      category = 'fixed';
    } else if (rawType === 'docs') {
      category = 'docs';
    } else {
      category = 'changed';
    }

    return {
      ...commit,
      type: rawType,
      scope,
      breaking,
      breakingNote: breakingFooter ? breakingFooter[1].trim() : '',
      description,
      category,
      isRebuildChore,
    };
  }

  const breaking = Boolean(breakingFooter);
  let category = 'changed';
  if (breaking) {
    category = 'breaking';
  } else if (/^add\b/i.test(subject)) {
    category = 'added';
  } else if (/^fix\b/i.test(subject)) {
    category = 'fixed';
  } else if (/^(?:optimi[sz]e|speed up|reduce)\b/i.test(subject)) {
    category = 'performance';
  } else if (/^docs?\b/i.test(subject)) {
    category = 'docs';
  }

  return {
    ...commit,
    type: 'other',
    scope: '',
    breaking,
    breakingNote: breakingFooter ? breakingFooter[1].trim() : '',
    description: subject,
    category,
    isRebuildChore: false,
  };
}

export function groupCommits(commits) {
  const parsed = commits.map(parseCommitSubject).filter(Boolean);
  const hasNonRebuild = parsed.some((c) => !c.isRebuildChore);
  const filtered = hasNonRebuild ? parsed.filter((c) => !c.isRebuildChore) : parsed;

  const groups = {
    breaking: [],
    added: [],
    performance: [],
    fixed: [],
    changed: [],
    docs: [],
  };

  for (const item of filtered) {
    groups[item.category].push(item);
  }
  return groups;
}

function formatCommitBullet(item, repoUrl = REPO_URL) {
  const scopePrefix = item.scope ? `**${item.scope}:** ` : '';
  const shaLink = item.shortHash
    ? ` ([\`${item.shortHash}\`](${repoUrl}/commit/${item.hash || item.shortHash}))`
    : '';
  const suffix = item.breakingNote ? ` — ${item.breakingNote}` : '';
  return `- ${scopePrefix}${item.description}${suffix}${shaLink}`;
}

export function formatReleaseSection({
  version,
  date,
  cratesVersion = null,
  jsOnly = false,
  previousTag = null,
  commits = [],
  repoUrl = REPO_URL,
}) {
  const ver = normalizeVersion(version);
  const tag = `v${ver}`;
  const releaseDate = date || new Date().toISOString().slice(0, 10);
  const groups = groupCommits(commits);

  const lines = [`## [${tag}] - ${releaseDate}`, ''];
  const prerelease = isPrereleaseVersion(ver);

  if (prerelease) {
    lines.push(
      '> [!WARNING]',
      `> **Nightly prerelease (\`${tag}\`)** — for fast internal iteration and testing only. Not a stable downstream release, not published to crates.io, and may contain \`@experimental\` APIs subject to breaking changes before stable promotion.`,
      '',
    );
  }

  if (cratesVersion) {
    const modeNote = prerelease
      ? 'nightly prerelease · crates.io skipped'
      : jsOnly || cratesVersion !== ver
        ? 'JS/CLI release'
        : 'lockstep Rust crates + JSR';
    lines.push(`> JS/JSR: \`${ver}\` · Rust crates: \`${cratesVersion}\` (${modeNote})`, '');
  }

  const sections = [
    ['Breaking Changes', groups.breaking],
    ['Added', groups.added],
    ['Performance', groups.performance],
    ['Fixed', groups.fixed],
    ['Changed', groups.changed],
    ['Documentation', groups.docs],
  ];

  let emittedAny = false;
  for (const [heading, items] of sections) {
    if (!items.length) continue;
    emittedAny = true;
    lines.push(`### ${heading}`, '');
    for (const item of items) {
      lines.push(formatCommitBullet(item, repoUrl));
    }
    lines.push('');
  }

  if (!emittedAny) {
    lines.push('- Maintenance and packaging release.', '');
  }

  if (previousTag) {
    lines.push(
      `**Full Changelog:** [\`${previousTag}...${tag}\`](${repoUrl}/compare/${previousTag}...${tag})`,
      '',
    );
  }

  return lines.join('\n').trimEnd() + '\n';
}

export function upsertChangelog(existingContent, version, sectionMarkdown) {
  const ver = normalizeVersion(version);
  const tag = `v${ver}`;
  const trimmedSection = sectionMarkdown.trim();

  if (!existingContent || !existingContent.trim()) {
    return `${CHANGELOG_HEADER}\n${trimmedSection}\n`;
  }

  const normalized = existingContent.replace(/\r\n/g, '\n');
  const headingRe = new RegExp(`^## \\[${tag.replace(/\./g, '\\.')}\\][^\\n]*$`, 'm');
  const match = headingRe.exec(normalized);

  if (match) {
    const start = match.index;
    const afterStart = normalized.slice(start + match[0].length);
    const nextHeading = /^## \[/m.exec(afterStart);
    const end = nextHeading ? start + match[0].length + nextHeading.index : normalized.length;
    const before = normalized.slice(0, start).trimEnd();
    const after = normalized.slice(end).trimStart();
    return after ? `${before}\n\n${trimmedSection}\n\n${after}` : `${before}\n\n${trimmedSection}\n`;
  }

  const firstRelease = /^## \[/m.exec(normalized);
  if (firstRelease) {
    const before = normalized.slice(0, firstRelease.index).trimEnd();
    const after = normalized.slice(firstRelease.index).trimStart();
    return `${before}\n\n${trimmedSection}\n\n${after}`;
  }

  return `${normalized.trimEnd()}\n\n${trimmedSection}\n`;
}

export function extractReleaseSection(changelogContent, tagOrVersion) {
  const ver = normalizeVersion(tagOrVersion);
  const tag = `v${ver}`;
  const normalized = String(changelogContent || '').replace(/\r\n/g, '\n');
  const headingRe = new RegExp(`^## \\[${tag.replace(/\./g, '\\.')}\\][^\\n]*\\n`, 'm');
  const match = headingRe.exec(normalized);
  if (!match) return null;

  const bodyStart = match.index + match[0].length;
  const rest = normalized.slice(bodyStart);
  const nextHeading = /^## \[/m.exec(rest);
  const body = (nextHeading ? rest.slice(0, nextHeading.index) : rest).trim();
  return body ? `${body}\n` : null;
}

function readTagMetadata(tag) {
  const date = git(['log', '-1', '--format=%ad', '--date=short', tag], { allowFailure: true });
  let cratesVersion = null;
  let jsOnly = false;
  const pkgRaw = git(['show', `${tag}:packages/manifold/package.json`], { allowFailure: true });
  if (pkgRaw) {
    try {
      const pkg = JSON.parse(pkgRaw);
      cratesVersion = pkg.manifoldCratesVersion || pkg.version || null;
      jsOnly = Boolean(cratesVersion && pkg.version && cratesVersion !== pkg.version);
    } catch {
      // Ignore parse issues on older tags
    }
  }
  return { date, cratesVersion, jsOnly };
}

function parseArgs(argv) {
  const opts = {
    release: null,
    extract: null,
    backfill: false,
    since: null,
    count: 15,
    cratesVersion: null,
    jsOnly: false,
    date: null,
    from: null,
    to: 'HEAD',
    write: null,
    notesOut: null,
    changelog: 'CHANGELOG.md',
    out: null,
  };

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--release') opts.release = argv[++i];
    else if (arg === '--extract') opts.extract = argv[++i];
    else if (arg === '--backfill') opts.backfill = true;
    else if (arg === '--since') opts.since = argv[++i];
    else if (arg === '--count') opts.count = Number(argv[++i]);
    else if (arg === '--crates-version') opts.cratesVersion = argv[++i];
    else if (arg === '--js-only') opts.jsOnly = true;
    else if (arg === '--date') opts.date = argv[++i];
    else if (arg === '--from') opts.from = argv[++i];
    else if (arg === '--to') opts.to = argv[++i];
    else if (arg === '--write') opts.write = argv[++i];
    else if (arg === '--notes-out') opts.notesOut = argv[++i];
    else if (arg === '--changelog') opts.changelog = argv[++i];
    else if (arg === '--out') opts.out = argv[++i];
    else if (arg === '-h' || arg === '--help') {
      console.log(
        [
          'Usage:',
          '  node scripts/generate-changelog.mjs --release <ver> [--crates-version <ver>] [--js-only] [--write CHANGELOG.md] [--notes-out FILE]',
          '  node scripts/generate-changelog.mjs --extract <vX.Y.Z> [--changelog CHANGELOG.md] [--out FILE]',
          '  node scripts/generate-changelog.mjs --backfill [--since v0.2.50 | --count 15] [--write CHANGELOG.md]',
        ].join('\n'),
      );
      process.exit(0);
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }
  return opts;
}

function main() {
  const opts = parseArgs(process.argv.slice(2));

  if (opts.extract) {
    const ver = normalizeVersion(opts.extract);
    const tag = `v${ver}`;
    let notes = null;

    if (fs.existsSync(opts.changelog)) {
      const content = fs.readFileSync(opts.changelog, 'utf8');
      notes = extractReleaseSection(content, tag);
    }

    if (!notes) {
      const prevTag = opts.from || findPreviousTag(ver);
      const ref = git(['rev-parse', '--verify', '--quiet', tag], { allowFailure: true })
        ? tag
        : opts.to;
      const meta = readTagMetadata(ref);
      const commits = readCommits(prevTag, ref);
      const section = formatReleaseSection({
        version: ver,
        date: opts.date || meta.date,
        cratesVersion: opts.cratesVersion || meta.cratesVersion,
        jsOnly: opts.jsOnly || meta.jsOnly,
        previousTag: prevTag,
        commits,
      });
      notes = extractReleaseSection(section, tag) || section;
    }

    if (opts.out) {
      fs.mkdirSync(path.dirname(path.resolve(opts.out)), { recursive: true });
      fs.writeFileSync(opts.out, notes, 'utf8');
    } else {
      process.stdout.write(notes);
    }
    return;
  }

  if (opts.backfill) {
    const allTags = listVersionTags();
    let selectedTags = allTags;
    if (opts.since) {
      const sinceTag = `v${normalizeVersion(opts.since)}`;
      const idx = allTags.indexOf(sinceTag);
      selectedTags = idx >= 0 ? allTags.slice(0, idx + 1) : allTags.slice(0, opts.count);
    } else {
      selectedTags = allTags.slice(0, Math.max(1, opts.count));
    }

    const sections = [];
    for (const tag of selectedTags) {
      const idx = allTags.indexOf(tag);
      const prevTag = allTags[idx + 1] ?? null;
      const meta = readTagMetadata(tag);
      const commits = readCommits(prevTag, tag);
      sections.push(
        formatReleaseSection({
          version: tag,
          date: meta.date,
          cratesVersion: meta.cratesVersion,
          jsOnly: meta.jsOnly,
          previousTag: prevTag,
          commits,
        }).trim(),
      );
    }

    const doc = `${CHANGELOG_HEADER}\n${sections.join('\n\n')}\n`;
    if (opts.write) {
      fs.writeFileSync(opts.write, doc, 'utf8');
    } else {
      process.stdout.write(doc);
    }
    return;
  }

  if (opts.release) {
    const ver = normalizeVersion(opts.release);
    const prevTag = opts.from ?? findPreviousTag(ver);
    const commits = readCommits(prevTag, opts.to);
    const section = formatReleaseSection({
      version: ver,
      date: opts.date,
      cratesVersion: opts.cratesVersion,
      jsOnly: opts.jsOnly,
      previousTag: prevTag,
      commits,
    });

    if (opts.write) {
      const existing = fs.existsSync(opts.write) ? fs.readFileSync(opts.write, 'utf8') : '';
      const updated = upsertChangelog(existing, ver, section);
      fs.writeFileSync(opts.write, updated, 'utf8');
    } else if (!opts.notesOut) {
      process.stdout.write(section);
    }

    if (opts.notesOut) {
      const body = extractReleaseSection(section, ver) || section;
      fs.mkdirSync(path.dirname(path.resolve(opts.notesOut)), { recursive: true });
      fs.writeFileSync(opts.notesOut, body, 'utf8');
    }
    return;
  }

  throw new Error('Specify one of --release <ver>, --extract <vX.Y.Z>, or --backfill');
}

const isEntrypoint =
  process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isEntrypoint) {
  main();
}
