// `manifold lint`: Blood-style static + graph-aware linter for Manifold
// devices and plugin UIs. Surfaces actionable rule IDs + fix hints in
// human-readable or machine-readable `--json` format.
import { readFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { parse } from 'acorn';
import { isDevice, lowerDevice } from '../device.js';
import { inspectDeviceSource } from '../source-lint.js';
import { loadDeviceForCommand } from './args.js';

const MAX_MOD_ROUTES = 256;

function findLineCol(source, index) {
  if (!source || index < 0) return { line: 1, column: 1 };
  let line = 1;
  let lastNl = -1;
  for (let i = 0; i < index && i < source.length; i++) {
    if (source.charCodeAt(i) === 10) {
      line++;
      lastNl = i;
    }
  }
  return { line, column: index - lastNl };
}

function walkAst(node, visitor) {
  if (!node || typeof node !== 'object') return;
  visitor(node);
  for (const key of Object.keys(node)) {
    if (key === 'loc' || key === 'start' || key === 'end') continue;
    const val = node[key];
    if (Array.isArray(val)) {
      for (const item of val) {
        if (item && typeof item.type === 'string') walkAst(item, visitor);
      }
    } else if (val && typeof val.type === 'string') {
      walkAst(val, visitor);
    }
  }
}

function resolveLintTarget(deviceOrProject, options) {
  if (options.lowered?.project?.signal) {
    return {
      project: options.lowered.project,
      view: options.lowered.view ?? null,
    };
  }
  if (isDevice(deviceOrProject)) {
    const lowered = lowerDevice(deviceOrProject);
    return { project: lowered.project, view: lowered.view ?? null };
  }
  if (deviceOrProject && typeof deviceOrProject === 'object') {
    if (isDevice(deviceOrProject.device)) {
      const lowered = lowerDevice(deviceOrProject.device);
      return { project: lowered.project, view: lowered.view ?? null };
    }
    const project = deviceOrProject.project ?? deviceOrProject.lowered?.project ?? deviceOrProject;
    if (project?.signal && Array.isArray(project.signal.nodes)) {
      return { project, view: deviceOrProject.lowered?.view ?? null };
    }
  }
  return { project: null, view: null };
}

function checkWheelListenersAst(source, diagnostics) {
  let tree;
  try {
    tree = parse(source, { ecmaVersion: 2022, sourceType: 'module', locations: true });
  } catch {
    return;
  }
  walkAst(tree, (node) => {
    if (node.type !== 'CallExpression') return;
    const callee = node.callee;
    if (
      callee?.type !== 'MemberExpression' ||
      callee.computed ||
      callee.property?.type !== 'Identifier' ||
      callee.property.name !== 'addEventListener'
    ) {
      return;
    }
    const eventArg = node.arguments?.[0];
    if (eventArg?.type !== 'Literal' || eventArg.value !== 'wheel') return;
    const optsArg = node.arguments?.[2];
    let hasPassiveFalse = false;
    if (optsArg?.type === 'ObjectExpression') {
      for (const prop of optsArg.properties ?? []) {
        if (prop.type !== 'Property' || prop.computed) continue;
        const name =
          prop.key?.type === 'Identifier'
            ? prop.key.name
            : prop.key?.type === 'Literal'
              ? String(prop.key.value)
              : null;
        if (name === 'passive' && prop.value?.type === 'Literal' && prop.value.value === false) {
          hasPassiveFalse = true;
          break;
        }
      }
    } else if (optsArg && optsArg.type !== 'Literal') {
      // Dynamic options variable/helper — cannot reliably classify, avoid false positive.
      return;
    }
    if (!hasPassiveFalse) {
      diagnostics.push({
        code: 'ui.passive-wheel-trap',
        severity: 'warning',
        line: node.loc?.start?.line ?? 1,
        column: (node.loc?.start?.column ?? 0) + 1,
        message:
          'wheel listener registered without { passive: false } — preventDefault() will be ignored in browsers/WebViews',
        suggestion:
          'Use createWheelController() from @shamanicarts/manifold/ui or pass { passive: false }.',
      });
    }
  });
}

/**
 * Run static source lint + compiled graph & UI trap rules against a device or lowered project.
 */
export function lintDevice(deviceOrProject, options = {}) {
  const source = typeof options.source === 'string' ? options.source : '';
  const { project, view } = resolveLintTarget(deviceOrProject, options);
  const file = options.file ?? '<device>';

  const diagnostics = [];
  if (!project?.signal?.nodes) {
    diagnostics.push({
      code: 'graph.missing',
      severity: 'error',
      line: 1,
      column: 1,
      message: 'No lowered Manifold device graph available to lint',
      suggestion: 'Pass a valid Device, lowered project JSON, or CLI loader result.',
    });
  }

  if (source) {
    const srcReport = inspectDeviceSource(source, { project, view });
    for (const issue of srcReport.issues ?? []) {
      diagnostics.push({
        code: issue.code,
        severity: issue.severity === 'error' ? 'error' : 'warning',
        line: issue.line ?? 1,
        column: issue.column ?? 1,
        message: issue.message,
        suggestion: issue.suggestion ?? '',
      });
    }
  }

  const graph = project?.signal;
  if (graph) {
    const nodes = graph.nodes ?? [];
    const conns = graph.connections ?? [];

    // 1. Missing idleSleep on non-trivial graphs
    if (nodes.length >= 12 && graph.idleSleep !== true) {
      diagnostics.push({
        code: 'dsp.missing-idle-sleep',
        severity: 'warning',
        line: 1,
        column: 1,
        message: `Graph has ${nodes.length} nodes without idleSleep enabled — idle DAW CPU will stay elevated`,
        suggestion:
          'Enable idle sleep on the device/host so silent voices and FX tails drop to near-zero idle CPU.',
      });
    }

    // 2. Polyphonic voice allocators missing level feedback
    for (const node of nodes) {
      if (node.type !== 'voice-allocator') continue;
      const voices = Number(node.voices ?? node.config?.voices ?? node.a ?? 0);
      if (voices < 4) continue;
      const levelInputs = conns.filter(
        (c) => c.to === node.id && (c.inputPort ?? c.toPort ?? 0) >= 1,
      ).length;
      if (levelInputs === 0) {
        diagnostics.push({
          code: 'dsp.voice-missing-level-feedback',
          severity: 'warning',
          line: 1,
          column: 1,
          message: `VoiceAllocator #${node.id} (${voices} voices) has no v.level(...) feedback connected`,
          suggestion:
            'Call v.level(env.outputs.level) inside poly() so released voices sleep cleanly instead of burning CPU.',
        });
      }
    }

    // 3. Exceeding 256-slot modulation table capacity
    const routes = project?.modulation?.routes ?? [];
    if (routes.length > MAX_MOD_ROUTES) {
      diagnostics.push({
        code: 'dsp.mod-route-capacity',
        severity: 'error',
        line: 1,
        column: 1,
        message: `Device declares ${routes.length} modulation routes (core ModulationTable capacity is ${MAX_MOD_ROUTES})`,
        suggestion:
          'Consolidate redundant per-voice modulation routes or use shared bus modulators to stay <= 256 routes.',
      });
    }

    // 3b. Look-back ring-buffer FX behind a zero-level send under idleSleep: true
    const initParams = graph.initialParameters ?? [];
    const initParamValue = (nodeId, paramId) =>
      initParams.find((p) => p.nodeId === nodeId && p.id === paramId)?.value;
    if (graph.idleSleep === true) {
      const nodeById = new Map(nodes.map((n) => [n.id, n]));
      for (const node of nodes) {
        if (!['reverse-delay', 'stutter', 'micro-looper'].includes(node.type)) continue;
        const warm =
          Boolean(node.config?.keepHistoryWarm) ||
          (node.type === 'micro-looper' ? Number(node.b ?? 0) >= 0.5 : Number(node.a ?? 0) >= 0.5);
        if (warm) continue;
        const outConns = conns.filter((c) => c.from === node.id);
        const gatedConsumer = outConns.find((c) => {
          const dst = nodeById.get(c.to);
          if (!dst) return false;
          const inPort = c.inputPort ?? c.toPort ?? 0;
          if (dst.type === 'gain') return (initParamValue(dst.id, 0) ?? dst.a ?? 1) === 0;
          if (dst.type === 'fixed-gain') return (dst.a ?? 1) === 0;
          if (dst.type === 'linear-blend') {
            const mix = initParamValue(dst.id, 0) ?? 0.5;
            return (inPort === 1 && mix === 0) || (inPort === 0 && mix === 1);
          }
          if (dst.type === 'mixer') {
            const gainId = inPort < 32 ? inPort + 1 : 67 + (inPort - 32) * 2;
            return (initParamValue(dst.id, gainId) ?? 1) === 0;
          }
          return false;
        });
        if (gatedConsumer) {
          diagnostics.push({
            code: 'dsp.lookback-fx-gated-idle-sleep',
            severity: 'warning',
            line: 1,
            column: 1,
            message: `Look-back FX "${node.type}" #${node.id} feeds a zero-level send under idleSleep: true without keepHistoryWarm — its ring buffer will sleep empty until the send opens`,
            suggestion: `Pass { config: { keepHistoryWarm: true } } on "${node.type}" so its input history stays warm behind muted parallel sends.`,
          });
        }
      }
    }

    // 3c. Multiple sample-slicers sharing a MIDI bus with overlapping 2 * sliceCount ranges
    const slicers = nodes
      .filter((n) => n.type === 'sample-slicer')
      .map((n) => {
        const rawCount = initParamValue(n.id, 5);
        const rawBase = initParamValue(n.id, 6);
        const sliceCount = Math.min(32, Math.max(1, Math.round(rawCount ?? 16)));
        const baseNote = Math.min(96, Math.max(0, Math.round(rawBase ?? 60)));
        const midiSources = new Set(
          conns
            .filter((c) => c.to === n.id && (c.inputPort ?? c.toPort ?? 0) === 0)
            .map((c) => `${c.from}:${c.outputPort ?? c.fromPort ?? 0}`),
        );
        return {
          id: n.id,
          sliceCount,
          baseNote,
          fwdHigh: Math.min(127, baseNote + sliceCount - 1),
          revLow: baseNote + sliceCount,
          revHigh: Math.min(127, baseNote + 2 * sliceCount - 1),
          midiSources,
        };
      });
    for (let i = 0; i < slicers.length; i++) {
      for (let j = i + 1; j < slicers.length; j++) {
        const a = slicers[i];
        const b = slicers[j];
        const sharesBus = [...a.midiSources].some((src) => b.midiSources.has(src));
        if (!sharesBus) continue;
        if (a.baseNote <= b.revHigh && b.baseNote <= a.revHigh) {
          const reverseCollision = a.fwdHigh < b.baseNote || b.fwdHigh < a.baseNote;
          diagnostics.push({
            code: 'dsp.sample-slicer-midi-overlap',
            severity: 'warning',
            line: 1,
            column: 1,
            message:
              `SampleSlicer #${a.id} (notes ${a.baseNote}..${a.revHigh}, rev ${a.revLow}..${a.revHigh}) and ` +
              `SampleSlicer #${b.id} (notes ${b.baseNote}..${b.revHigh}, rev ${b.revLow}..${b.revHigh}) share a MIDI source with overlapping ` +
              `${reverseCollision ? 'reverse-slice ' : ''}2 * sliceCount footprints`,
            suggestion:
              'Space sampleSlicer baseNote values by at least 2 * sliceCount semitones (or separate them with midiNoteFilter / distinct MIDI buses), because [baseNote + sliceCount .. baseNote + 2 * sliceCount - 1] triggers reverse slices.',
          });
        }
      }
    }
  }

  // 4. Source-level UI interaction & performance traps
  if (source) {
    // 4a. AST-based passive wheel listener check (no false positives on arrow functions)
    checkWheelListenersAst(source, diagnostics);

    // 4b. Multi-touch pointerdown trap (`isPrimary === false` drops second hand on touchscreens)
    const primaryRe = /\b(?:e|ev|evt|event)\.isPrimary\s*===\s*false\b/g;
    for (const m of source.matchAll(primaryRe)) {
      const loc = findLineCol(source, m.index ?? 0);
      diagnostics.push({
        code: 'ui.primary-pointer-multitouch-trap',
        severity: 'warning',
        ...loc,
        message: `Rejecting event.isPrimary === false blocks two-handed multi-touch on touchscreens`,
        suggestion:
          'Track per-control ownership with activePointerId instead of globally rejecting non-primary pointers.',
      });
    }

    // 4c. Canvas sprawl (many raw <canvas> elements instead of DOM+SVG controls + mountShaderSurface)
    const canvasMatches = source.match(/createElement\(\s*['"]canvas['"]\s*\)|<canvas\b/g) ?? [];
    if (canvasMatches.length >= 6) {
      diagnostics.push({
        code: 'ui.canvas-sprawl',
        severity: 'warning',
        line: 1,
        column: 1,
        message: `Source creates ${canvasMatches.length} <canvas> elements — risks WebView VRAM/context exhaustion`,
        suggestion:
          'Keep knobs/sliders/dropdowns as DOM+SVG controls and consolidate high-FPS visualizers onto mountShaderSurface().',
      });
    }
  }

  let errorCount = 0;
  let warningCount = 0;
  for (const d of diagnostics) {
    if (d.severity === 'error') errorCount++;
    else warningCount++;
  }
  const score = Math.max(0, 100 - errorCount * 25 - warningCount * 8);
  return {
    ok: errorCount === 0,
    schemaVersion: 1,
    file,
    device: project?.name ?? deviceOrProject?.name ?? 'device',
    score,
    errorCount,
    warningCount,
    diagnostics,
  };
}

export async function cmdLint(positionals, flags) {
  if (flags.help || !positionals[0]) {
    console.log(
      'Usage: manifold lint <device.js | device.ts> [options]\n' +
        '  Static + graph-aware linter for DSP, modulation, and UI interaction traps.\n' +
        '  --json       Emit machine-readable JSON diagnostics\n' +
        '  --strict     Exit 1 on warnings as well as errors\n' +
        '  --confined   Load the device inside the PsychoScript sandbox',
    );
    return flags.help ? 0 : 2;
  }

  const entry = resolve(positionals[0]);
  const source = await readFile(entry, 'utf8');
  const loaded = await loadDeviceForCommand(entry, { confined: Boolean(flags.confined) });
  const report = lintDevice(loaded, { source, file: positionals[0] });
  const passed = flags.strict ? report.errorCount === 0 && report.warningCount === 0 : report.ok;

  if (flags.json) {
    console.log(JSON.stringify({ ...report, ok: passed }, null, 2));
  } else {
    console.log(
      `manifold lint [${passed ? 'PASS' : 'FAIL'}] ${report.device} (score ${report.score}/100, ${report.errorCount} errors, ${report.warningCount} warnings)`,
    );
    for (const d of report.diagnostics) {
      console.log(
        `  [${d.severity.toUpperCase()}] ${d.code} (${d.line}:${d.column}): ${d.message}`,
      );
      if (d.suggestion) console.log(`    -> ${d.suggestion}`);
    }
  }
  return passed ? 0 : 1;
}
