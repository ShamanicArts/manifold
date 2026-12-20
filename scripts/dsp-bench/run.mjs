#!/usr/bin/env node
// Unified CLI runner for the Manifold DSP Acoustic & Psychoacoustic Bench.
// Renders real Wasm DSP via @shamanicarts/manifold/headless, analyzes all 6 families
// with scipy/soundfile/pyloudnorm/pyroomacoustics/matplotlib/zimtohrli + ffmpeg,
// and emits a standalone self-contained HTML lab report (<outDir>/index.html).

import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { renderBenchSuite } from './render-bench.mjs';
import { buildHtmlReport } from './build-report.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));

function parseArgs(argv) {
  const opts = {
    outDir: null,
    only: null,
    breakWavPath: null,
    refPluginsDir: null,
    skipRender: false,
    skipAnalyze: false,
    targetLufs: -16.0,
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--out') opts.outDir = path.resolve(argv[++i]);
    else if (a === '--only')
      opts.only = argv[++i]
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
    else if (a === '--break-wav') opts.breakWavPath = path.resolve(argv[++i]);
    else if (a === '--ref-plugins') opts.refPluginsDir = path.resolve(argv[++i]);
    else if (a === '--target-lufs') opts.targetLufs = Number(argv[++i]);
    else if (a === '--skip-render') opts.skipRender = true;
    else if (a === '--skip-analyze') opts.skipAnalyze = true;
    else if (a === '--help' || a === '-h') {
      console.log(`Usage: node scripts/dsp-bench/run.mjs --out <dir> [options]

Options:
  --out <dir>           Output directory for index.html, metrics.json, plots/, audio/, raw/
  --only <list>         Comma-separated subset: nonlinear,reverb,filters,dynamics,spectral,synths
  --break-wav <path>    Optional real drum break WAV (defaults to deterministic synthesized break)
  --ref-plugins <dir>   Optional directory containing VST3 reference plugins (uses external uv pedalboard)
  --target-lufs <num>   Loudness matching target in LUFS (default: -16.0)
  --skip-render         Reuse existing raw/ WAVs and re-run analysis + HTML report
  --skip-analyze        Reuse existing metrics.json and rebuild index.html only
`);
      process.exit(0);
    }
  }
  if (!opts.outDir) {
    console.error('Error: --out <dir> is required. Run with --help for usage.');
    process.exit(2);
  }
  return opts;
}

function runChecked(cmd, args, label) {
  const res = spawnSync(cmd, args, { stdio: 'inherit' });
  if (res.status !== 0) {
    throw new Error(`${label} failed with exit code ${res.status}`);
  }
}

const opts = parseArgs(process.argv.slice(2));
fs.mkdirSync(opts.outDir, { recursive: true });

if (!opts.skipRender) {
  await renderBenchSuite({
    outDir: opts.outDir,
    families: opts.only,
    breakWavPath: opts.breakWavPath,
  });

  if (opts.refPluginsDir) {
    console.log(`[Ref VST3] Running optional reference plugins from ${opts.refPluginsDir}...`);
    runChecked(
      'uv',
      [
        'run',
        '--with',
        'pedalboard',
        '--with',
        'soundfile',
        '--with',
        'numpy',
        path.join(HERE, 'render-refs.py'),
        '--out',
        opts.outDir,
        '--ref-plugins',
        opts.refPluginsDir,
      ],
      'render-refs.py',
    );
  }
}

if (!opts.skipAnalyze) {
  console.log('[Analyze] Running off-the-shelf Python acoustic & psychoacoustic analysis...');
  runChecked(
    'uv',
    [
      'run',
      '--with',
      'scipy',
      '--with',
      'soundfile',
      '--with',
      'pyloudnorm',
      '--with',
      'pyroomacoustics',
      '--with',
      'matplotlib',
      '--with',
      'zimtohrli',
      path.join(HERE, 'analyze.py'),
      '--out',
      opts.outDir,
      '--target-lufs',
      String(opts.targetLufs),
    ],
    'analyze.py',
  );
}

buildHtmlReport(opts.outDir);
console.log(`\nDone! Open ${path.join(opts.outDir, 'index.html')} in any browser.`);
