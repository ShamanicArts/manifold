// `manifold inspect` and `manifold render`: device summaries and headless renders.
import { existsSync, statSync } from 'node:fs';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { basename, dirname, join, resolve, sep } from 'node:path';
import { lowerDevice } from '../device.js';
import { analyzePitches, compareAudio, decodeWav, encodeWav, renderDevice } from '../headless.js';
import { inspectDeviceSource, inspectDeviceUi, inspectHtmlUi } from '../ui-perception.js';
import { proposeFaceplates } from '../ui-propose.js';
import { loadDeviceForCommand, parseCompares, parseControlAssignments } from './args.js';

function parseViewport(raw) {
  if (!raw || typeof raw !== 'string') return {};
  const m = raw.trim().match(/^(\d+)\s*[x×,]\s*(\d+)$/i);
  if (!m) return {};
  return { width: Number(m[1]), height: Number(m[2]) };
}

function printUiReport(label, report) {
  console.log(`\nUI Perception [${label}] (${report.source}, score ${report.score}/100):`);
  if (report.source === 'device-present') {
    const m = report.metrics;
    const a = m.areaPct;
    console.log(
      `  Geometry: ${m.viewport.width}x${m.contentHeight}px (${m.fitsViewport ? 'fits' : 'overflows'} ${m.viewport.height}px) · imbalance ${m.columnImbalanceRatio}x · controlsStartY=${m.controlsStartY ?? 'n/a'}`,
    );
    console.log(
      `  Area:     controls ${a.controls}% · deck ${a.deck}% · visualizers ${a.visualizers}% · header ${a.header}% · text ${a.text}% · deadVoid ${a.deadVoid}%`,
    );
  } else {
    const m = report.metrics;
    console.log(
      `  Static:   proseBlocks=${m.proseBlockCount} (${m.proseWordCount}w) · bulletLists=${m.bulletListCount} · footer=${m.hasFooter} · rawHtmlInputs=${m.rawHtmlControlCount}`,
    );
    const widgetSummary = Object.entries(m.mountedWidgets)
      .map(([k, v]) => `${k}×${v}`)
      .join(', ');
    if (widgetSummary) console.log(`  Widgets:  ${widgetSummary}`);
  }
  if (report.hints.length) {
    console.log(`  UI hints (${report.hints.length}, advisory):`);
    for (const h of report.hints) {
      console.log(`    ~ [${h.code}] ${h.message}`);
      console.log(`      -> ${h.suggestion}`);
    }
  } else {
    console.log('  UI hints: none');
  }
  console.log('  Compact SVG wireframe:');
  console.log(report.svg);
}

/** Static DSP optimization hints derived from a lowered project graph. */
export function analyzePerformanceHints(project) {
  const hints = [];
  const graph = project?.signal;
  if (!graph) return hints;
  const nodes = graph.nodes ?? [];
  const conns = graph.connections ?? [];
  const params = graph.initialParameters ?? [];
  const paramMap = new Map();
  for (const p of params) {
    let m = paramMap.get(p.nodeId);
    if (!m) {
      m = new Map();
      paramMap.set(p.nodeId, m);
    }
    m.set(p.id, p.value);
  }

  // 1. Polyphonic voice allocators missing level feedback (prevents post-release voice sleep)
  for (const node of nodes) {
    if (node.type !== 'voice-allocator') continue;
    const voices = Number(node.voices ?? node.config?.voices ?? 0);
    if (voices < 4) continue;
    const levelInputs = conns.filter((c) => c.to === node.id && (c.toPort ?? 0) >= 1).length;
    if (levelInputs === 0) {
      hints.push(
        `VoiceAllocator #${node.id} (${voices} voices) has no voice.level(...) feedback connected — released voices cannot sleep until retriggered.`,
      );
    }
  }

  // 2. Heavy stacked supersaw + high unison across many poly voices
  const supersawHighUnison = nodes.filter((n) => {
    if (n.type !== 'extended-oscillator') return false;
    const pm = paramMap.get(n.id);
    const wf = Math.round(pm?.get(0) ?? n.waveform ?? 0);
    const uni = Math.round(pm?.get(10) ?? 1);
    return wf === 7 && uni >= 5;
  });
  if (supersawHighUnison.length >= 6) {
    hints.push(
      `${supersawHighUnison.length} extended-oscillator nodes combine waveform="supersaw" (3 internal saws) with unisonVoices>=5 (15 PolyBLEP saws per voice). Using waveform="saw" with unisonVoices=5 keeps stereo width while cutting oscillator cost ~2x.`,
    );
  }

  // 3. Per-voice oversampling multiplied across polyphonic lanes
  const oversampledNodes = nodes.filter((n) => Number(n.config?.oversample ?? 1) > 1);
  if (oversampledNodes.length >= 4) {
    hints.push(
      `${oversampledNodes.length} nodes enable oversampling (>=2x). Move oversampled saturation/folding onto the post-voice bus rather than inside each poly voice to save CPU.`,
    );
  }

  // 4. Heavy modulation causing 32-sample sub-blocking across many pack nodes
  const packNodes = nodes.filter((n) => typeof n.type === 'string' && n.type.includes('/'));
  if (packNodes.length >= 10) {
    hints.push(
      `Graph uses ${packNodes.length} dynamic pack nodes; keep audio-rate/LFO parameter modulation minimal on shared buses so downstream FX run full 128-frame WASM blocks.`,
    );
  }
  return hints;
}

export async function cmdInspect(positionals, flags) {
  if (flags.help || !positionals[0]) {
    console.log(
      'Usage: manifold inspect <device.js | device.ts | index.html | dir> [options]\n' +
        '  Lower and validate a Device, listing buses, nodes, edges, controls, and warnings. Exits 2 on error.\n' +
        '  --ui               Run zero-browser UI perception: compact semantic SVG wireframe + advisory layout hints\n' +
        '  --ui-svg <file>    Write the compact SVG wireframe to a file (implies --ui)\n' +
        '  --viewport <WxH>   Target faceplate viewport for --ui (default: 1280x800)\n' +
        '  --propose-layouts  Generate 3-4 balanced device.present() layout candidates with scores, SVGs & code\n' +
        '  --confined         Run the file inside the PsychoScript sandbox instead of importing it\n' +
        '  --json             Output machine-readable JSON diagnostics',
    );
    return positionals[0] ? 0 : 2;
  }

  const targetAbs = resolve(positionals[0]);
  const wantUi = Boolean(flags.ui || flags['ui-svg'] || flags['propose-layouts']);
  const viewport = parseViewport(flags.viewport);

  async function inspectHtmlFile(htmlPath, viewport) {
    const html = await readFile(htmlPath, 'utf8');
    const baseDir = dirname(htmlPath);
    const cssParts = [];
    const jsParts = [];
    const tryReadLocal = async (rawRef) => {
      const clean = String(rawRef ?? '')
        .split(/[?#]/)[0]
        .trim();
      if (!clean || /^(?:https?:|data:|\/\/)/.test(clean) || clean.includes('node_modules'))
        return null;
      const candidate = resolve(baseDir, clean);
      const basePrefix = baseDir.endsWith(sep) ? baseDir : baseDir + sep;
      if (candidate !== baseDir && !candidate.startsWith(basePrefix)) return null;
      if (!existsSync(candidate)) return null;
      try {
        return await readFile(candidate, 'utf8');
      } catch {
        return null;
      }
    };
    for (const m of html.matchAll(
      /<link\b[^>]*rel=["']stylesheet["'][^>]*href=["']([^"']+)["'][^>]*>/gi,
    )) {
      const text = await tryReadLocal(m[1]);
      if (text) cssParts.push(text);
    }
    const seenJs = new Set();
    const collectLocalJs = async (entryPath, depth = 0) => {
      if (depth > 3 || seenJs.has(entryPath) || entryPath.includes('node_modules')) return;
      if (!existsSync(entryPath)) return;
      seenJs.add(entryPath);
      let text;
      try {
        text = await readFile(entryPath, 'utf8');
      } catch {
        return;
      }
      jsParts.push(text);
      const dir = dirname(entryPath);
      for (const imp of text.matchAll(
        /(?:import\s+(?:[^'"]*from\s+)?|import\s*\(\s*)['"](\.\.?\/[^'"]+\.(?:js|mjs))['"]/g,
      )) {
        const nextPath = resolve(dir, imp[1]);
        await collectLocalJs(nextPath, depth + 1);
      }
    };
    for (const m of html.matchAll(/<script\b[^>]*src=["']([^"']+)["'][^>]*>/gi)) {
      const clean = String(m[1] ?? '')
        .split(/[?#]/)[0]
        .trim();
      if (!clean || /^(?:https?:|data:|\/\/)/.test(clean) || clean.includes('node_modules'))
        continue;
      await collectLocalJs(resolve(baseDir, clean), 0);
    }
    return inspectHtmlUi(html, {
      ...viewport,
      extraCss: cssParts.join('\n'),
      extraJs: jsParts.join('\n'),
    });
  }

  // Direct standalone HTML faceplate inspection (`manifold inspect index.html --ui`)
  if (existsSync(targetAbs) && targetAbs.endsWith('.html')) {
    const htmlReport = await inspectHtmlFile(targetAbs, viewport);
    if (typeof flags['ui-svg'] === 'string') {
      await mkdir(dirname(resolve(flags['ui-svg'])), { recursive: true });
      await writeFile(resolve(flags['ui-svg']), htmlReport.svg, 'utf8');
    }
    if (flags.json) {
      console.log(JSON.stringify({ ok: true, file: targetAbs, ui: htmlReport }, null, 2));
      return 0;
    }
    printUiReport(basename(targetAbs), htmlReport);
    return 0;
  }

  // Directory inspection (`manifold inspect <dir> --ui`): inspect device.js and/or index.html
  let deviceTarget = positionals[0];
  let siblingHtmlPath = null;
  if (existsSync(targetAbs) && statSync(targetAbs).isDirectory()) {
    const candidateHtml = join(targetAbs, 'index.html');
    const candidateDevice = ['device.js', 'device.ts', 'index.js'].find((f) =>
      existsSync(join(targetAbs, f)),
    );
    if (existsSync(candidateHtml)) siblingHtmlPath = candidateHtml;
    if (!candidateDevice && siblingHtmlPath) {
      const htmlReport = await inspectHtmlFile(siblingHtmlPath, viewport);
      if (typeof flags['ui-svg'] === 'string') {
        await mkdir(dirname(resolve(flags['ui-svg'])), { recursive: true });
        await writeFile(resolve(flags['ui-svg']), htmlReport.svg, 'utf8');
      }
      if (flags.json) {
        console.log(JSON.stringify({ ok: true, file: siblingHtmlPath, ui: htmlReport }, null, 2));
        return 0;
      }
      printUiReport(basename(siblingHtmlPath), htmlReport);
      return 0;
    }
    if (candidateDevice) deviceTarget = join(targetAbs, candidateDevice);
  }

  const {
    abs,
    device,
    foreignDevice,
    project: rawProject,
    lowered: confinedLowered,
    confined,
  } = await loadDeviceForCommand(deviceTarget, flags);
  const lowered = confinedLowered ?? (device ? lowerDevice(device) : null);
  const project = lowered ? lowered.project : rawProject;
  const identity =
    lowered?.identity ??
    (foreignDevice
      ? { id: foreignDevice.id, name: foreignDevice.name }
      : { id: project.id ?? 'project', name: project.name ?? basename(abs) });
  const graph = project.signal;
  const warnings = [];

  // Static connectivity checks
  const outDegree = new Map();
  const inDegree = new Map();
  for (const e of graph.connections) {
    outDegree.set(e.from, (outDegree.get(e.from) ?? 0) + 1);
    inDegree.set(e.to, (inDegree.get(e.to) ?? 0) + 1);
  }
  const boundOutNodes = new Set(
    (graph.io?.outputBindings ?? []).filter(Boolean).map((b) => b.nodeId),
  );
  const boundInNodes = new Set(
    (graph.io?.inputBindings ?? []).filter((b) => b.channels?.some(Boolean)).map((b) => b.nodeId),
  );
  const TERMINAL_OBSERVATION_SINKS = new Set([
    'midi-output',
    'audio-tap',
    'spectrum-analyzer',
    'fft-spectrum',
    'loudness-meter',
    'tempo-inference',
    'retrospective-capture',
  ]);
  for (const node of graph.nodes) {
    if (['input.raw', 'input.sidechain', 'output'].includes(node.type)) continue;
    const hasOut = (outDegree.get(node.id) ?? 0) > 0 || boundOutNodes.has(node.id);
    const hasIn = (inDegree.get(node.id) ?? 0) > 0 || boundInNodes.has(node.id);
    if (!hasOut) {
      if (hasIn && TERMINAL_OBSERVATION_SINKS.has(node.type)) continue;
      warnings.push(`Node #${node.id} (${node.type}) has no downstream audio/control connection`);
    }
  }
  if (graph.io?.outputs?.length && (graph.io.outputBindings ?? []).every((b) => !b)) {
    warnings.push(
      'No audio source is connected to any declared output bus (output will be silent)',
    );
  }
  if (
    graph.io?.inputs?.length &&
    [...boundInNodes].every((id) => (outDegree.get(id) ?? 0) === 0 && !boundOutNodes.has(id))
  ) {
    warnings.push('Declared audio input bus is not connected to any processor or output');
  }

  const flatViewParams = [];
  const collectViewParams = (nodes) => {
    for (const v of nodes ?? []) {
      if (!v) continue;
      if (v.type === 'parameter' && v.path) flatViewParams.push(v);
      if (Array.isArray(v.children)) collectViewParams(v.children);
      if (Array.isArray(v.tabs)) {
        for (const tab of v.tabs) collectViewParams(tab?.children);
      }
    }
  };
  collectViewParams(lowered?.view);
  const viewOrder = new Map(flatViewParams.map((v, idx) => [v.path, idx]));
  const viewByPath = new Map(flatViewParams.map((v) => [v.path, v]));
  const controls = (project.endpoints ?? [])
    .map((e) => {
      const viewEntry = viewByPath.get(e.path);
      const initial = graph.initialParameters?.find(
        (p) => p.nodeId === e.nodeId && p.id === e.id,
      )?.value;
      return {
        path: e.path,
        label: viewEntry?.label ?? e.path.slice(1),
        group: viewEntry?.group ?? null,
        unit: viewEntry?.unit ?? null,
        min: e.min,
        max: e.max,
        default: e.default,
        initial,
        nodeId: e.nodeId,
        parameterId: e.id,
      };
    })
    .sort((a, b) => {
      const ia = viewOrder.get(a.path);
      const ib = viewOrder.get(b.path);
      if (ia !== undefined && ib !== undefined) return ia - ib;
      if (ia !== undefined) return -1;
      if (ib !== undefined) return 1;
      return a.path < b.path ? -1 : a.path > b.path ? 1 : 0;
    });

  let sourceLint = null;
  if (/\.(m?js)$/i.test(abs) && existsSync(abs)) {
    try {
      const sourceText = await readFile(abs, 'utf8');
      sourceLint = inspectDeviceSource(sourceText, { project, view: lowered?.view ?? [] });
    } catch {
      // Ignore non-module sources
    }
  }
  const uiReport = wantUi
    ? inspectDeviceUi(lowered ?? { project, identity, view: [] }, viewport)
    : null;
  const htmlReport =
    wantUi && siblingHtmlPath ? await inspectHtmlFile(siblingHtmlPath, viewport) : null;
  const proposals = flags['propose-layouts']
    ? proposeFaceplates(lowered ?? { project, identity, view: [] }, viewport)
    : null;

  if (typeof flags['ui-svg'] === 'string') {
    const svgOut = htmlReport?.svg ?? uiReport?.svg ?? '';
    if (svgOut) {
      await mkdir(dirname(resolve(flags['ui-svg'])), { recursive: true });
      await writeFile(resolve(flags['ui-svg']), svgOut, 'utf8');
    }
  }

  const summary = {
    ok: true,
    file: abs,
    identity,
    io: {
      inputs: graph.io?.inputs ?? [],
      outputs: graph.io?.outputs ?? [],
      midiInputs: graph.nodes.filter((n) => n.type === 'midi-input').length,
    },
    nodes: graph.nodes
      .filter(
        (n) =>
          !(
            ['input.raw', 'output'].includes(n.type) &&
            !boundInNodes.has(n.id) &&
            (outDegree.get(n.id) ?? 0) === 0 &&
            (inDegree.get(n.id) ?? 0) === 0
          ),
      )
      .map((n) => ({
        id: n.id,
        type: n.type,
        path: (project.instances ?? []).find((i) => i.nodeId === n.id)?.path ?? null,
      })),
    connections: graph.connections.length,
    controls,
    presets: project.presets ?? [],
    presentation: lowered?.view ?? [],
    warnings,
    performanceHints: analyzePerformanceHints(project),
    ...(sourceLint ? { sourceLint } : {}),
    ...(uiReport ? { ui: uiReport } : {}),
    ...(htmlReport ? { htmlUi: htmlReport } : {}),
    ...(proposals ? { layoutProposals: proposals } : {}),
    valid: true,
    ...(confined ? { confined: true, logs: confined.logs } : {}),
  };

  if (flags.json) {
    console.log(JSON.stringify(summary, null, 2));
    return 0;
  }

  const inputParts = summary.io.inputs.map(
    (b) => `${b.id}(${b.channels}ch${b.optional ? ', opt' : ''})`,
  );
  if (summary.io.midiInputs) inputParts.push('midi');
  console.log(
    `Device: ${summary.identity.name} (${summary.identity.id})${confined ? '  [confined]' : ''}`,
  );
  console.log(`  Inputs:  ${inputParts.join(', ') || 'none'}`);
  console.log(
    `  Outputs: ${summary.io.outputs.map((b) => `${b.id}(${b.channels}ch)`).join(', ') || 'none'}`,
  );
  console.log(`  Graph:   ${summary.nodes.length} nodes, ${summary.connections} connections`);
  for (const n of summary.nodes) {
    console.log(`    #${String(n.id).padEnd(3)} ${n.type.padEnd(20)} ${n.path ?? ''}`);
  }
  console.log(`  Controls (${controls.length}):`);
  for (const c of controls) {
    const grp = c.group ? `[${c.group}] ` : '';
    const unit = c.unit ? ` ${c.unit}` : '';
    console.log(
      `    ${c.path.padEnd(18)} ${grp}${c.label}  [${c.min}..${c.max}, def ${c.default}${unit}]`,
    );
  }
  if (summary.presets.length) {
    console.log(
      `  Presets (${summary.presets.length}): ${summary.presets.map((p) => p.name).join(', ')}`,
    );
  }
  if (warnings.length) {
    console.log(`  Warnings (${warnings.length}):`);
    for (const w of warnings) console.log(`    ! ${w}`);
  } else {
    console.log('  Status:  OK (0 warnings)');
  }
  if (summary.performanceHints.length) {
    console.log(`  Perf hints (${summary.performanceHints.length}):`);
    for (const h of summary.performanceHints) console.log(`    ~ ${h}`);
  }
  if (sourceLint && sourceLint.issues.length) {
    console.log(
      `  Source lint (${sourceLint.issues.length} issue${sourceLint.issues.length === 1 ? '' : 's'}, score ${sourceLint.score}/100):`,
    );
    for (const iss of sourceLint.issues) {
      console.log(`    [${iss.severity}:${iss.code}] L${iss.line}: ${iss.message}`);
      console.log(`      -> ${iss.suggestion}`);
    }
  }
  if (uiReport) {
    printUiReport(summary.identity.name, uiReport);
  }
  if (htmlReport) {
    printUiReport(basename(siblingHtmlPath), htmlReport);
  }
  if (proposals) {
    console.log(`\nProposed Faceplates (${proposals.candidates.length} balanced candidates):`);
    for (const c of proposals.candidates) {
      console.log(
        `\n  [${c.id}] ${c.name} — score ${c.score}/100 (${c.metrics.viewport.width}x${c.metrics.contentHeight}px, imbalance ${c.metrics.columnImbalanceRatio}x, void ${c.metrics.areaPct.deadVoid}%)`,
      );
      console.log(`  ${c.summary}`);
      console.log(c.svg);
    }
  }
  return 0;
}

export async function cmdRender(positionals, flags) {
  if (flags.help || !positionals[0]) {
    console.log(
      'Usage: manifold render <device.js | device.ts> [options]\n' +
        '  --confined            Build the Device inside the PsychoScript sandbox (untrusted code)\n' +
        '  --timeout <ms>        Confined build time budget (default: 2000)\n' +
        '  --input <chord|saw|sine|noise|impulse|silence|path.wav>  Test signal (default: chord)\n' +
        '  --seconds <n>         Duration in seconds (default: 1.5)\n' +
        '  --rate <hz>           Sample rate (default: 48000)\n' +
        '  --note <n[,n...]>     MIDI note(s) for instruments (e.g. 60,64,67)\n' +
        '  --score <file.json>   Timed notes and control automation in seconds (see guide headless)\n' +
        '  --preset <name>       Apply a declared Device preset before --set overrides\n' +
        '  --set <k=v,...>       Apply live control values before rendering\n' +
        '  --compare <k=a:b>     Compare two values of control k (repeatable or comma-separated)\n' +
        '  --analyze <pitches>   Run musical analysis (pitches: windowed dominant MIDI pitch sequence)\n' +
        '  --out <file.wav>      Write rendered stereo/multichannel WAV\n' +
        '  --json                Output machine-readable JSON diagnostics',
    );
    return positionals[0] ? 0 : 2;
  }

  const seconds = Number(flags.seconds ?? 1.5);
  if (!Number.isFinite(seconds) || seconds <= 0 || seconds > 3600) {
    console.error(
      `Invalid --seconds "${flags.seconds ?? 1.5}": expected a finite duration greater than 0 and at most 3600 seconds.`,
    );
    return 1;
  }
  const { device, project, confined } = await loadDeviceForCommand(positionals[0], flags);
  const target = device ?? project;
  let sampleRate = Number(flags.rate ?? 48000);
  if (!Number.isFinite(sampleRate) || sampleRate <= 0) {
    console.error(`Invalid --rate "${flags.rate}": expected a positive finite sample rate.`);
    return 1;
  }
  let input = flags.input ?? 'chord';
  if (typeof input === 'string' && input.endsWith('.wav')) {
    const decoded = decodeWav(await readFile(resolve(input)));
    sampleRate = decoded.sampleRate;
    input = decoded.channels;
  }
  const totalFrames = Math.max(128, Math.round(seconds * sampleRate));
  if (totalFrames > 200_000_000) {
    console.error(
      `Render is too large: ${seconds}s at ${sampleRate} Hz is ${totalFrames} frames (maximum 200000000). Reduce --seconds or --rate.`,
    );
    return 1;
  }
  const controls = parseControlAssignments(flags.set);
  if (flags.score !== undefined && flags.note !== undefined)
    throw new Error('Choose either --note or --score');
  let notes = null;
  let automation;
  if (flags.score !== undefined) {
    if (typeof flags.score !== 'string') throw new Error('Expected --score <file.json>');
    const score = JSON.parse(await readFile(resolve(flags.score), 'utf8'));
    if (!score || (score.notes === undefined && score.automation === undefined)) {
      throw new Error('A score needs a notes or automation array');
    }
    ({ notes = [], automation } = score);
    if (!Array.isArray(notes)) throw new TypeError('Expected a notes array');
    for (const [i, event] of notes.entries()) {
      const { note, velocity = 100, channel = 0, start = 0, duration = 0.5 } = event ?? {};
      if (
        !Number.isInteger(note) ||
        note < 0 ||
        note > 127 ||
        !Number.isInteger(velocity) ||
        velocity < 0 ||
        velocity > 127 ||
        !Number.isInteger(channel) ||
        channel < 0 ||
        channel > 15 ||
        !Number.isFinite(start) ||
        start < 0 ||
        !Number.isFinite(duration) ||
        duration <= 0
      ) {
        throw new RangeError(
          `Invalid score notes[${i}]. Use MIDI note and velocity 0–127, channel 0–15, nonnegative start and positive duration in seconds.`,
        );
      }
    }
  } else if (flags.note) {
    notes = String(flags.note)
      .split(',')
      .map((s) => ({
        note: Number(s.trim()),
        velocity: 100,
        start: 0.02,
        duration: Math.min(0.8, seconds * 0.55),
      }));
  }

  const modules = []
    .concat(flags.module ?? [])
    .filter((v) => typeof v === 'string' && v.trim())
    .map((p) => resolve(p));

  const preset = flags.preset ? String(flags.preset) : null;
  const t0 = performance.now();
  const options = { sampleRate, seconds, input, preset, controls, notes, automation, modules };
  const base = await renderDevice(target, options);
  const elapsedMs = +(performance.now() - t0).toFixed(1);

  const comparisons = [];
  for (const cmp of parseCompares(flags.compare)) {
    const takeA = await renderDevice(target, {
      ...options,
      controls: { ...controls, [cmp.key]: cmp.a },
    });
    const takeB = await renderDevice(target, {
      ...options,
      controls: { ...controls, [cmp.key]: cmp.b },
    });
    comparisons.push({
      control: cmp.key,
      valueA: cmp.a,
      valueB: cmp.b,
      ...compareAudio(takeA.outputs, takeB.outputs, sampleRate),
    });
  }

  let outPath = null;
  if (flags.out) {
    outPath = resolve(String(flags.out));
    await mkdir(dirname(outPath), { recursive: true });
    await writeFile(outPath, encodeWav(base.outputs, base.sampleRate));
  }

  const analyzeModes = flags.analyze
    ? String(flags.analyze)
        .split(',')
        .map((s) => s.trim().toLowerCase())
        .filter(Boolean)
    : [];
  const pitchAnalysis =
    analyzeModes.includes('pitches') || analyzeModes.includes('pitch')
      ? analyzePitches(base.outputs, base.sampleRate)
      : null;

  const perfHints = analyzePerformanceHints(device ? lowerDevice(device).project : project);
  if (base.perf && base.perf.cpuPctOfRealtime >= 15) {
    perfHints.push(
      `High WASM DSP load (${base.perf.cpuPctOfRealtime}% RT here, ~${base.perf.projectedLaptopCpuPct}% on a low-power laptop). Profile heavy poly voices, oversampling, or reverb stages before shipping to browser users.`,
    );
  }
  const unhealthy = base.stats.nanCount > 0 || base.stats.infCount > 0;
  const report = {
    ok: !unhealthy,
    renderMs: elapsedMs,
    perf: base.perf,
    ...(perfHints.length ? { performanceHints: perfHints } : {}),
    appliedControls: base.appliedControls,
    stats: base.stats,
    ...(pitchAnalysis ? { pitchAnalysis } : {}),
    ...(comparisons.length === 1 ? { compare: comparisons[0] } : {}),
    ...(comparisons.length > 0 ? { comparisons } : {}),
    ...(outPath ? { wav: outPath } : {}),
    ...(confined ? { confined: true } : {}),
  };

  if (flags.json) {
    console.log(JSON.stringify(report, null, 2));
    return unhealthy ? 2 : 0;
  }

  const s = base.stats;
  console.log(
    `Rendered ${s.durationSeconds}s @ ${s.sampleRate} Hz (${s.channels}ch) in ${elapsedMs}ms`,
  );
  if (base.perf) {
    console.log(
      `  DSP CPU: ${base.perf.cpuPctOfRealtime}% RT (${base.perf.dspMs}ms pure WASM, avg ${base.perf.avgBlockMs}ms / max ${base.perf.maxBlockMs}ms per ${base.perf.quantumMs}ms quantum, ~${base.perf.projectedLaptopCpuPct}% low-power laptop)`,
    );
  }
  console.log(
    `  RMS: ${s.rmsDb} dBFS   Peak: ${s.peakDb} dBFS   DC: ${s.dcOffset}   ZCR: ${s.zeroCrossingHz} Hz`,
  );
  if (s.stereoCorrelation !== null) console.log(`  Stereo correlation: ${s.stereoCorrelation}`);
  console.log(
    `  Health: ${unhealthy ? `FAIL (NaN=${s.nanCount}, Inf=${s.infCount})` : s.silent ? 'SILENT (peak < -120 dBFS)' : s.clippingSamples > 0 ? `CLIPPING (${s.clippingSamples} samples)` : 'OK (finite, non-silent, no clipping)'}`,
  );
  for (const h of perfHints) {
    console.log(`  Perf hint: ${h}`);
  }
  if (pitchAnalysis) {
    const seq = pitchAnalysis.pitchSequence.length
      ? pitchAnalysis.pitchSequence
          .map((m, idx) => `${m} (${pitchAnalysis.noteSequence[idx]})`)
          .join(' -> ')
      : '(no voiced pitches detected)';
    console.log(`  Pitches (${pitchAnalysis.windowMs}ms windows): ${seq}`);
  }
  for (const comparison of comparisons) {
    console.log(`  Compare ${comparison.control} (${comparison.valueA} vs ${comparison.valueB}):`);
    console.log(
      `    Diff RMS: ${comparison.diffRmsDb} dBFS   Max Δ: ${comparison.maxAbsDiff}   RMS Δ: ${comparison.rmsDeltaDb} dB   ZCR Δ: ${comparison.zeroCrossingDeltaHz} Hz   Audible: ${comparison.audibleDifference ? 'YES' : 'NO'}`,
    );
  }
  if (outPath) console.log(`  WAV: ${outPath}`);
  return unhealthy ? 2 : 0;
}
