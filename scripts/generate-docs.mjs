#!/usr/bin/env node
// Generates self-documenting Markdown references from the shared UI widget
// spec (packages/manifold/ui-spec.json) and the Rust-derived primitive port
// catalog (packages/manifold/catalog.generated.js).
import { mkdirSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { writeGeneratedFile } from './write-generated-file.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const SPEC_PATH = resolve(ROOT, 'packages/manifold/ui-spec.json');
const CATALOG_PATH = resolve(ROOT, 'packages/manifold/catalog.generated.js');
const UI_CONTROLS_OUT = resolve(ROOT, 'docs/reference/ui-controls.md');
const PRIMITIVES_OUT = resolve(ROOT, 'docs/reference/primitives.md');

const spec = JSON.parse(readFileSync(SPEC_PATH, 'utf8'));
const { PORT_CATALOG } = await import(pathToFileURL(CATALOG_PATH).href);

function escapeCell(value) {
  return String(value ?? '')
    .replaceAll('|', '\\|')
    .replace(/\r?\n/g, ' ')
    .trim();
}

function code(value) {
  return value ? `\`${String(value).replaceAll('`', '')}\`` : '—';
}

// ---------------------------------------------------------------------------
// UI controls reference
// ---------------------------------------------------------------------------

function widgetBucket(widget) {
  if (widget.kind === 'parameter' || widget.id === 'button') return 'standard';
  if (widget.kind === 'composed' || widget.kind === 'shell' || widget.kind === 'container') {
    return 'shell';
  }
  return 'canvas';
}

function emitUiControls() {
  const buckets = [
    {
      key: 'standard',
      title: 'Standard Parameter & Choice Controls — Zero-Canvas DOM+SVG',
    },
    {
      key: 'canvas',
      title: 'Signal, Analysis & Editor Canvases',
    },
    {
      key: 'shell',
      title: 'Host Shells & Composed Views',
    },
  ];
  const widgets = spec.widgets ?? [];
  const grouped = new Map(buckets.map((b) => [b.key, []]));
  for (const widget of widgets) {
    grouped.get(widgetBucket(widget)).push(widget);
  }

  const lines = [
    '<!-- GENERATED FILE — DO NOT EDIT DIRECTLY. -->',
    '# Manifold UI Controls Reference',
    '',
    '> Generated from `packages/manifold/ui-spec.json`.',
    '> Regenerate: `node scripts/generate-docs.mjs`',
    '> Verify parity: `node scripts/generate-docs.mjs --check`',
    '',
    `The shared UI spec currently declares **${widgets.length}** controls across three layers: standard parameter/choice controls, signal/analysis/editor canvases, and host shells/composed views. Every entry is available in JS via \`@shamanicarts/manifold/ui\` and in Rust via \`crates/manifold-ui\` (same metrics, palette, and widget metadata).`,
    '',
    '## UI Authoring Paths',
    '',
    'Manifold supports four UI paths that share the same lock-free engine and DAW parameter contract (see [`docs/ui-paths.md`](../ui-paths.md) for full tradeoffs):',
    '',
    '1. **Full Declarative (`device.present(ui)`)**: zero-WebView Rust `egui` / browser 1:1 rendering using typed `ui.*` primitives and standard controls.',
    '2. **Declarative + Portable Imperative Canvas (`ManifoldCanvas`)**: `ui.canvas({ commands })` / `mountManifoldCanvas` draw-command IR lowered to `egui::Painter` or Canvas2D.',
    '3. **Hybrid `egui` + Embedded WebView Leaf (`web-slot`)**: native accessible shell with a bounded OS child WebView sub-rect via `ui.webSlot(...)`.',
    '4. **Full WebView (`device.webView(...)`)**: arbitrary HTML/CSS/Canvas2D/WebGL using `@shamanicarts/manifold/ui` against the shared host protocol.',
    '',
    '### SVG Skinning',
    '',
    'Standard controls render as DOM + inline SVG with `--mf-*` CSS custom properties (zero per-control `<canvas>` allocations). Hosts and third parties can supply bespoke visuals without leaving the themed happy path by calling `registerControlStyle(kind, name, skin)` from `@shamanicarts/manifold/ui`:',
    '',
    '- **Primary skin descriptor:** `{ renderMode: \'svg\', mount(host, state) => { update(state), destroy?() } }` for deterministic SVG/DOM skins that inherit the active theme automatically.',
    '- **Legacy fallback:** Canvas2D `theme.renderers.*` entries and `(ctx, state) => void` functions remain supported lazily for backward compatibility.',
    '',
    '## Controls by Category',
    '',
  ];

  for (const bucket of buckets) {
    const entries = grouped.get(bucket.key);
    lines.push(`### ${bucket.title}`, '');
    lines.push('| ID | Mount Export | Declarative ui.* | Kind | Description |');
    lines.push('|---|---|---|---|---|');
    for (const widget of entries) {
      const mount = code(widget.mount);
      const declarative = code(widget.surfaceMethod ? `ui.${widget.surfaceMethod}` : '');
      lines.push(
        `| ${code(widget.id)} | ${mount} | ${declarative} | ${code(widget.kind)} | ${escapeCell(widget.description)} |`,
      );
    }
    lines.push('');
  }

  return `${lines.join('\n').trimEnd()}\n`;
}

// ---------------------------------------------------------------------------
// Primitives reference
// ---------------------------------------------------------------------------

const PACK_GROUPS = [
  {
    id: 'core',
    title: 'Core Primitives (manifold-core)',
    keys: null,
  },
  {
    id: 'fx',
    title: 'FX Pack (manifold-pack-fx)',
    keys: [
      'reverb',
      'shimmer',
      'fdn-tank',
      'diffuser',
      'early-reflections',
      'convolver',
      'multiband-dynamics',
      'chorus',
      'phaser',
      'analog-filter',
      'wavefolder',
      'modal-bank',
    ],
  },
  {
    id: 'synth',
    title: 'Synth Pack (manifold-pack-synth)',
    keys: [
      'wavetable-osc',
      'fm-operator',
      'plucked-string',
      'mseg',
      'bowed-string',
      'membrane-drum',
      'chaos-osc',
    ],
  },
  {
    id: 'spatial',
    title: 'Spatial Pack (manifold-pack-spatial)',
    keys: [
      'foa-encoder',
      'foa-rotator',
      'foa-binaural',
      'foa-decoder',
      'foa-mixer',
      'foa-reverb',
      'spatial-panner',
    ],
  },
  {
    id: 'daw',
    title: 'DAW Pack (manifold-pack-daw)',
    keys: [
      'channel-strip',
      'bus-mixer',
      'clip-player',
      'midi-clip',
      'automation-lane',
      'loudness-meter',
      'crossfade-router',
    ],
  },
  {
    id: 'compose',
    title: 'Compose Pack (manifold-pack-compose)',
    keys: [
      'euclidean-seq',
      'step-sequencer',
      'turing-machine',
      'chord-engine',
      'markov-melody',
      'microtonal-mapper',
    ],
  },
  {
    id: 'spectral',
    title: 'Spectral Pack (manifold-pack-spectral)',
    keys: [
      'eq8',
      'three-band-eq',
      'vocoder',
      'granulator',
      'spectrum-analyzer',
      'fft-spectrum',
      'phase-vocoder',
      'partial-set',
      'partial-shape',
      'partial-drive',
      'partial-morph',
      'temporal-resynth',
      'sine-bank',
    ],
  },
  {
    id: 'main',
    title: 'Main Voice Pack (manifold-pack-main)',
    keys: ['main-voice-bank'],
  },
  {
    id: 'sampler',
    title: 'Sampler Pack (manifold-pack-sampler)',
    keys: ['sample-region', 'sample-instrument', 'sample-slicer'],
  },
  {
    id: 'looper',
    title: 'Looper Pack (manifold-pack-looper)',
    keys: [
      'loop-capture',
      'retrospective-capture',
      'loop-layer',
      'playback-gate',
      'transport-state',
      'record-state',
      'record-mode-policy',
      'musical-quantizer',
      'tempo-inference',
      'forward-commit-scheduler',
    ],
  },
  {
    id: 'tape',
    title: 'Tape Pack (manifold-pack-tape)',
    keys: ['tape-deck'],
  },
];

const packOriginByKey = new Map();
for (const group of PACK_GROUPS) {
  if (!group.keys) continue;
  for (const key of group.keys) packOriginByKey.set(key, group.id);
}

function formatPorts(ports) {
  if (!Array.isArray(ports) || ports.length === 0) return '—';
  return ports.map((port) => `${code(port.name)} (${escapeCell(port.signal)})`).join(', ');
}

function formatParameters(parameters) {
  if (!Array.isArray(parameters) || parameters.length === 0) return '—';
  return parameters
    .map((param) => {
      const range = `${param.min}..${param.max}`;
      const discrete = param.discrete ? ', discrete' : '';
      return `#${param.id}: ${range} (default ${param.default}${discrete})`;
    })
    .join('; ');
}

function emitPrimitives() {
  const allKeys = Object.keys(PORT_CATALOG).sort();
  const grouped = new Map(PACK_GROUPS.map((g) => [g.id, []]));
  for (const key of allKeys) {
    const origin = packOriginByKey.get(key) ?? 'core';
    grouped.get(origin).push(key);
  }

  const nonEmptyGroups = PACK_GROUPS.filter((g) => grouped.get(g.id).length > 0);
  const lines = [
    '<!-- GENERATED FILE — DO NOT EDIT DIRECTLY. -->',
    '# Manifold Primitives Reference',
    '',
    '> Generated from `packages/manifold/catalog.generated.js` (`PORT_CATALOG`, derived from `manifold-core` graph metadata).',
    '> Regenerate: `node scripts/generate-docs.mjs`',
    '> Verify parity: `node scripts/generate-docs.mjs --check`',
    '',
    `Total primitives: **${allKeys.length}** across **${nonEmptyGroups.length}** origins/packs.`,
    '',
    '| Origin | Primitives |',
    '|---|---|',
    ...nonEmptyGroups.map((group) => `| ${group.title} | ${grouped.get(group.id).length} |`),
    '',
  ];

  for (const group of nonEmptyGroups) {
    const keys = grouped.get(group.id);
    lines.push(`## ${group.title}`, '');
    lines.push(`**${keys.length}** primitive${keys.length === 1 ? '' : 's'}.`, '');
    lines.push('| Primitive | Inputs | Outputs | Parameters |');
    lines.push('|---|---|---|---|');
    for (const key of keys) {
      const entry = PORT_CATALOG[key];
      lines.push(
        `| ${code(key)} | ${formatPorts(entry.inputs)} | ${formatPorts(entry.outputs)} | ${formatParameters(entry.parameters)} |`,
      );
    }
    lines.push('');
  }

  return `${lines.join('\n').trimEnd()}\n`;
}

// ---------------------------------------------------------------------------
// Write or check
// ---------------------------------------------------------------------------

const checkOnly = process.argv.includes('--check');
const outputs = [
  [UI_CONTROLS_OUT, emitUiControls(), 'node scripts/generate-docs.mjs'],
  [PRIMITIVES_OUT, emitPrimitives(), 'node scripts/generate-docs.mjs'],
];

if (checkOnly) {
  let ok = true;
  for (const [path, expected, command] of outputs) {
    let actual = '';
    try {
      actual = readFileSync(path, 'utf8');
    } catch {
      actual = '';
    }
    if (actual !== expected) {
      console.error(`Generated docs out of date: ${path} (run: ${command})`);
      ok = false;
    }
  }
  if (!ok) process.exit(1);
  console.log(
    'Docs reference parity check passed (ui-controls.md + primitives.md match generated sources).',
  );
} else {
  mkdirSync(dirname(UI_CONTROLS_OUT), { recursive: true });
  for (const [path, content] of outputs) {
    await writeGeneratedFile(path, content);
    console.log('Generated:', path);
  }
}
