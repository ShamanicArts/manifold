import test from 'node:test';
import assert from 'node:assert/strict';
import {
  extractReleaseSection,
  formatReleaseSection,
  groupCommits,
  parseCommitSubject,
  upsertChangelog,
} from '../../scripts/generate-changelog.mjs';

test('changelog parser groups conventional & breaking commits and skips release noise', () => {
  assert.equal(parseCommitSubject({ subject: 'release: v0.2.60' }), null);
  assert.equal(parseCommitSubject({ subject: 'Merge pull request #99 from foo/bar' }), null);

  const commits = [
    { hash: '11111111', shortHash: '11111111', subject: 'release: v0.2.61', body: '' },
    {
      hash: '22222222',
      shortHash: '22222222',
      subject: 'feat(ui)!: drop legacy macro-ring donut parameter widget',
      body: 'BREAKING CHANGE: Use encoder() or knob() for rotary controls.',
    },
    {
      hash: '33333333',
      shortHash: '33333333',
      subject: 'feat(ui,lint): add 360-deg rotary encoder mode on knobs',
      body: '',
    },
    {
      hash: '44444444',
      shortHash: '44444444',
      subject: 'perf(core): optimize modulation dispatch hot path',
      body: '',
    },
    {
      hash: '55555555',
      shortHash: '55555555',
      subject: 'fix(manifold-ui): log-scale wide Hz XY pad axes',
      body: '',
    },
    {
      hash: '66666666',
      shortHash: '66666666',
      subject: 'chore(wasm): rebuild Wasm runtimes',
      body: '',
    },
  ];

  const grouped = groupCommits(commits);
  assert.equal(grouped.breaking.length, 1);
  assert.equal(grouped.added.length, 1);
  assert.equal(grouped.performance.length, 1);
  assert.equal(grouped.fixed.length, 1);
  // Rebuild chore is suppressed when real user-facing commits are present.
  assert.equal(grouped.changed.length, 0);

  const section = formatReleaseSection({
    version: '0.2.61',
    date: '2026-12-25',
    cratesVersion: '0.2.61',
    previousTag: 'v0.2.60',
    commits,
  });

  assert.match(section, /^## \[v0\.2\.61\] - 2026-12-25/m);
  assert.match(section, /### Breaking Changes/);
  assert.match(section, /### Added/);
  assert.match(section, /### Performance/);
  assert.match(section, /### Fixed/);
  assert.match(section, /\*\*ui, lint:\*\* add 360-deg rotary encoder mode on knobs/);
  assert.match(section, /compare\/v0\.2\.60\.\.\.v0\.2\.61/);
});

test('upsertChangelog prepends new releases, updates existing ones idempotently, and extracts cleanly', () => {
  const sec60 = formatReleaseSection({
    version: '0.2.60',
    date: '2026-12-24',
    cratesVersion: '0.2.59',
    jsOnly: true,
    previousTag: 'v0.2.59',
    commits: [{ hash: 'aaaa', shortHash: 'aaaa', subject: 'fix(ui): scroll snap polish', body: '' }],
  });
  const sec61 = formatReleaseSection({
    version: '0.2.61',
    date: '2026-12-25',
    cratesVersion: '0.2.61',
    previousTag: 'v0.2.60',
    commits: [{ hash: 'bbbb', shortHash: 'bbbb', subject: 'feat(ui): encoder mode', body: '' }],
  });

  let doc = upsertChangelog('', '0.2.60', sec60);
  doc = upsertChangelog(doc, '0.2.61', sec61);
  assert.ok(doc.indexOf('## [v0.2.61]') < doc.indexOf('## [v0.2.60]'));

  // Re-running for 0.2.61 replaces instead of duplicating.
  const sec61Updated = formatReleaseSection({
    version: '0.2.61',
    date: '2026-12-25',
    cratesVersion: '0.2.61',
    previousTag: 'v0.2.60',
    commits: [
      { hash: 'bbbb', shortHash: 'bbbb', subject: 'feat(ui): encoder mode', body: '' },
      { hash: 'cccc', shortHash: 'cccc', subject: 'fix(manifold-ui): log scaling', body: '' },
    ],
  });
  const docUpdated = upsertChangelog(doc, '0.2.61', sec61Updated);
  assert.equal(docUpdated.match(/## \[v0\.2\.61\]/g)?.length, 1);

  const extracted = extractReleaseSection(docUpdated, 'v0.2.61');
  assert.ok(extracted);
  assert.match(extracted, /encoder mode/);
  assert.match(extracted, /log scaling/);
  assert.doesNotMatch(extracted, /scroll snap polish/);
});
