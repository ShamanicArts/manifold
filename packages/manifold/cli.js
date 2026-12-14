#!/usr/bin/env node
import { execFileSync } from 'node:child_process';
import { createServer } from 'node:http';
import { existsSync } from 'node:fs';
import { chmod, copyFile, cp, mkdir, readFile, rm, stat, writeFile } from 'node:fs/promises';
import { basename, dirname, extname, join, relative, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { describePrimitive, listPrimitives } from './creative.js';
import { isDevice, lowerDevice } from './device.js';
import { analyzePitches, compareAudio, decodeWav, encodeWav, renderDevice } from './headless.js';
import { createDevicePackage, createPluginExportManifest, readProjectPackage } from './package.js';
import { PACK_MANIFEST } from './pack-manifest.js';

const PKG_DIR = dirname(fileURLToPath(import.meta.url));
const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.wasm': 'application/wasm',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.wav': 'audio/wav',
};

const HELP = `manifold — inspect, render, preview, package, export, and scaffold Manifold audio devices

Usage:
  manifold describe [primitive | list] [--json]
  manifold packs    [core | <pack-id>] [--json]
  manifold inspect  <device.js> [--json]
  manifold render   <device.js> [--input chord|saw|sine|noise|impulse|silence|<in.wav>]
                    [--seconds 1.5] [--rate 48000] [--note 60,64,67]
                    [--set key=val,...] [--compare key=a:b] [--analyze pitches]
                    [--module <node.wasm>] [--out out.wav] [--json]
  manifold preview  <device.js | dir> [--port 0] [--isolated]
  manifold package  <device.js> [--out <dir>] [--id <reverse.dns>] [--name <Name>]
                    [--vendor <Vendor>] [--plugin-version 0.1.0] [--category Fx|Instrument] [--json]
  manifold export   <device.js | export.json> [--out <dir>] [--format clap,vst3]
                    [--repo <manifold-checkout>] [--target <triple>] [--no-web-build] [--json]
  manifold init     <dir> [--effect | --instrument]

Run 'manifold <command> --help' for command options.`;

function parseArgs(argv) {
  const positionals = [];
  const flags = {};
  const repeatable = new Set(['compare', 'module']);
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
    if (arg === '--') { positionals.push(...argv.slice(i + 1)); break; }
    if (arg.startsWith('--')) {
      const eq = arg.indexOf('=');
      if (eq > 0) {
        setFlag(arg.slice(2, eq), arg.slice(eq + 1));
      } else {
        const key = arg.slice(2);
        const next = argv[i + 1];
        if (next !== undefined && !next.startsWith('--') && !['json', 'help', 'isolated', 'effect', 'instrument', 'no-web-build', 'no-editor'].includes(key)) {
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

async function loadDeviceModule(filePath) {
  const abs = resolve(filePath);
  if (!existsSync(abs)) throw new Error(`File not found: ${abs}`);
  if (abs.endsWith('.json')) {
    return { abs, device: null, project: JSON.parse(await readFile(abs, 'utf8')) };
  }
  const mod = await import(pathToFileURL(abs).href);
  const candidates = [mod.default, ...Object.values(mod)];
  for (const val of candidates) {
    if (isDevice(val)) return { abs, device: val, project: null };
  }
  // Support Devices created by a separate installed copy of @shamanicarts/manifold (e.g. global CLI vs local node_modules).
  for (const val of candidates) {
    if (val && typeof val === 'object' && typeof val.toProjectJson === 'function' && typeof val.id === 'string') {
      return { abs, device: null, foreignDevice: val, project: JSON.parse(val.toProjectJson()) };
    }
  }
  throw new Error(`${filePath} does not export a Manifold Device (export default device)`);
}

function parseCliControlValue(raw) {
  const trimmed = raw.trim();
  if (!trimmed) return NaN;
  if (trimmed === 'true') return true;
  if (trimmed === 'false') return false;
  const num = Number(trimmed);
  return Number.isFinite(num) ? num : trimmed;
}

function parseControlAssignments(str) {
  if (!str) return {};
  const result = {};
  for (const part of String(str).split(',').map((s) => s.trim()).filter(Boolean)) {
    const eq = part.indexOf('=');
    if (eq <= 0) throw new Error(`Invalid --set entry "${part}". Expected key=value`);
    const key = part.slice(0, eq).trim();
    const val = parseCliControlValue(part.slice(eq + 1));
    if (typeof val === 'number' && !Number.isFinite(val)) throw new Error(`Invalid value in --set "${part}"`);
    result[key] = val;
  }
  return result;
}

function parseCompares(raw) {
  if (!raw) return [];
  const entries = (Array.isArray(raw) ? raw : [raw])
    .flatMap((item) => String(item).split(','))
    .map((s) => s.trim())
    .filter(Boolean);
  return entries.map((str) => {
    const eq = str.indexOf('=');
    const colon = str.indexOf(':', eq + 1);
    if (eq <= 0 || colon <= eq + 1) {
      throw new Error(`Invalid --compare "${str}". Expected key=valA:valB (e.g. cutoff=300:8000 or mode=lowpass:highpass)`);
    }
    const key = str.slice(0, eq).trim();
    const a = parseCliControlValue(str.slice(eq + 1, colon));
    const b = parseCliControlValue(str.slice(colon + 1));
    if ((typeof a === 'number' && !Number.isFinite(a)) || (typeof b === 'number' && !Number.isFinite(b))) {
      throw new Error(`Invalid values in --compare "${str}"`);
    }
    return { key, a, b };
  });
}

function cmdDescribe(positionals, flags) {
  if (flags.help) {
    console.log('Usage: manifold describe [primitive | list] [--json]\n  Inspect exact ports, parameters, [min..max], defaults, and choices for any built-in primitive.');
    return 0;
  }
  const target = positionals[0] ?? 'list';
  if (target === 'list') {
    const all = listPrimitives();
    if (flags.json) {
      console.log(JSON.stringify(all.map((p) => ({
        type: p.type,
        exportName: p.exportName,
        label: p.label,
        inputs: p.inputs,
        outputs: p.outputs,
        parameters: p.parameters,
      })), null, 2));
      return 0;
    }
    console.log(`Manifold primitives (${all.length}):\n`);
    for (const p of all) {
      const ins = (p.inputs ?? []).map((i) => `${i.name}:${i.signal}`).join(', ') || 'none';
      const outs = (p.outputs ?? []).map((o) => `${o.name}:${o.signal}`).join(', ') || 'none';
      console.log(`  ${p.exportName.padEnd(24)} (${p.type.padEnd(22)})  in:[${ins}]  out:[${outs}]`);
    }
    console.log("\nRun 'manifold describe <name>' (e.g. 'manifold describe modulatedSvf') for parameter ranges.");
    return 0;
  }

  const spec = describePrimitive(target);
  if (flags.json) {
    console.log(JSON.stringify(spec, null, 2));
    return 0;
  }
  const signalInputs = (spec.inputs ?? []).filter((p) => p.parameter === undefined || p.parameter === null);
  const paramInputs = (spec.inputs ?? []).filter((p) => p.parameter !== undefined && p.parameter !== null);
  console.log(`${spec.label} — export: ${spec.exportName}  (type: '${spec.type}')`);
  console.log(`  Inputs:  ${signalInputs.map((p) => `${p.name} (${p.signal})`).join(', ') || 'none'}`);
  if (paramInputs.length) {
    console.log(`  Mod in:  ${paramInputs.map((p) => p.name).join(', ')} (control)`);
  }
  console.log(`  Outputs: ${(spec.outputs ?? []).map((p) => `${p.name} (${p.signal})`).join(', ') || 'none'}`);
  if (spec.configuration && Object.keys(spec.configuration).length) {
    console.log('  Config:');
    for (const [k, field] of Object.entries(spec.configuration)) {
      console.log(`    ${k}: min=${field.min}${field.max === undefined ? '' : ` max=${field.max}`} default=${field.default}`);
    }
  }
  console.log('  Parameters:');
  if (!(spec.parameters ?? []).length) {
    console.log('    (none)');
  } else {
    for (const p of spec.parameters) {
      const choices = p.choices
        ? `  choices=[${p.choices.map((c, i) => `${p.choiceValues?.[i] ?? i}:${c}`).join(', ')}]`
        : '';
      const kind = p.discrete ? 'int ' : '';
      console.log(`    ${(p.name ?? `#${p.id}`).padEnd(18)} [${kind}${p.min}..${p.max}, def ${p.default}]  ${p.label ?? ''}${choices}`);
    }
  }
  console.log(`\n  import { createEffect, ${spec.exportName} } from '@shamanicarts/manifold';`);
  return 0;
}

async function wasmSize(url) {
  try { return (await stat(fileURLToPath(url))).size; } catch { return null; }
}

function packPrimitive(p) {
  return {
    type: p.type,
    exportName: p.exportName,
    inputs: (p.inputs ?? []).filter((port) => port.parameter === undefined || port.parameter === null)
      .map((port) => ({ name: port.name, signal: port.signal })),
    outputs: (p.outputs ?? []).map((port) => ({ name: port.name, signal: port.signal })),
    parameterCount: (p.parameters ?? []).length,
  };
}

/** Core manifold.wasm + every manifold-node-v1 pack, with what each contributes. */
async function packInventory() {
  const primitives = listPrimitives();
  const packed = new Set(Object.values(PACK_MANIFEST).flatMap((pack) => Object.keys(pack.types)));
  const coreUrl = new URL('./runtime/manifold.wasm', import.meta.url);
  const entries = [{
    id: 'core',
    wasm: relative(PKG_DIR, fileURLToPath(coreUrl)),
    bytes: await wasmSize(coreUrl),
    primitives: primitives.filter((p) => !packed.has(p.type)).map(packPrimitive),
  }];
  for (const pack of Object.values(PACK_MANIFEST)) {
    entries.push({
      id: pack.id,
      wasm: relative(PKG_DIR, fileURLToPath(pack.url)),
      bytes: await wasmSize(pack.url),
      primitives: primitives.filter((p) => p.type in pack.types)
        .map((p) => ({ ...packPrimitive(p), typeId: pack.types[p.type] })),
    });
  }
  return entries;
}

const kib = (bytes) => (bytes === null ? 'missing' : `${(bytes / 1024).toFixed(1)} KiB`);

async function cmdPacks(positionals, flags) {
  if (flags.help) {
    console.log('Usage: manifold packs [core | <pack-id>] [--json]\n  List core manifold.wasm and the manifold-node-v1 .wasm packs loaded on demand, or every primitive in one of them.');
    return 0;
  }
  const inventory = await packInventory();
  const target = positionals[0];
  if (target === undefined) {
    if (flags.json) {
      console.log(JSON.stringify(inventory.map(({ primitives, ...entry }) => ({
        ...entry, primitiveCount: primitives.length,
        ...(entry.id === 'core' ? {} : { primitives: primitives.map((p) => p.exportName) }),
      })), null, 2));
      return 0;
    }
    for (const entry of inventory) {
      const label = entry.id === 'core'
        ? 'core (always loaded)'
        : entry.primitives.length
          ? `${entry.id} (loaded when a graph uses it)`
          : `${entry.id} (standalone pack module; load explicitly by URL)`;
      console.log(`${label}\n  ${entry.wasm}  ${kib(entry.bytes)}  ${entry.primitives.length} primitives`);
      if (entry.id !== 'core' && entry.primitives.length) {
        console.log(`  ${entry.primitives.map((p) => p.exportName).join(', ')}`);
      }
    }
    console.log("\nRun 'manifold packs <id>' (e.g. 'manifold packs manifold-fx' or 'manifold packs core') for ports.");
    return 0;
  }
  const entry = inventory.find((item) => item.id === target);
  if (!entry) {
    throw new Error(`Unknown pack '${target}'. Known: ${inventory.map((item) => item.id).join(', ')}`);
  }
  if (flags.json) {
    console.log(JSON.stringify(entry, null, 2));
    return 0;
  }
  console.log(`${entry.id} — ${entry.wasm}  ${kib(entry.bytes)}  ${entry.primitives.length} primitives\n`);
  for (const p of entry.primitives) {
    const ins = p.inputs.map((port) => `${port.name}:${port.signal}`).join(', ') || 'none';
    const outs = p.outputs.map((port) => `${port.name}:${port.signal}`).join(', ') || 'none';
    console.log(`  ${p.exportName.padEnd(24)} (${p.type.padEnd(22)})  in:[${ins}]  out:[${outs}]  params:${p.parameterCount}`);
  }
  return 0;
}

async function cmdInspect(positionals, flags) {
  if (flags.help || !positionals[0]) {
    console.log('Usage: manifold inspect <device.js> [--json]\n  Lower and validate a Device, listing buses, nodes, edges, controls, and warnings. Exits 2 on error.');
    return positionals[0] ? 0 : 2;
  }
  const { abs, device, foreignDevice, project: rawProject } = await loadDeviceModule(positionals[0]);
  const lowered = device ? lowerDevice(device) : null;
  const project = lowered ? lowered.project : rawProject;
  const identity = lowered?.identity
    ?? (foreignDevice ? { id: foreignDevice.id, name: foreignDevice.name } : { id: project.id ?? 'project', name: project.name ?? basename(abs) });
  const graph = project.signal;
  const warnings = [];

  // Static connectivity checks
  const outDegree = new Map();
  const inDegree = new Map();
  for (const e of graph.connections) {
    outDegree.set(e.from, (outDegree.get(e.from) ?? 0) + 1);
    inDegree.set(e.to, (inDegree.get(e.to) ?? 0) + 1);
  }
  const boundOutNodes = new Set((graph.io?.outputBindings ?? []).filter(Boolean).map((b) => b.nodeId));
  const boundInNodes = new Set(
    (graph.io?.inputBindings ?? []).filter((b) => b.channels?.some(Boolean)).map((b) => b.nodeId),
  );
  for (const node of graph.nodes) {
    if (['input.raw', 'input.sidechain', 'output'].includes(node.type)) continue;
    const hasOut = (outDegree.get(node.id) ?? 0) > 0 || boundOutNodes.has(node.id);
    if (!hasOut) {
      warnings.push(`Node #${node.id} (${node.type}) has no downstream audio/control connection`);
    }
  }
  if (graph.io?.outputs?.length && (graph.io.outputBindings ?? []).every((b) => !b)) {
    warnings.push('No audio source is connected to any declared output bus (output will be silent)');
  }
  if (graph.io?.inputs?.length && [...boundInNodes].every((id) => (outDegree.get(id) ?? 0) === 0 && !boundOutNodes.has(id))) {
    warnings.push('Declared audio input bus is not connected to any processor or output');
  }

  const viewOrder = new Map(
    (lowered?.view ?? [])
      .filter((v) => v.type === 'parameter')
      .map((v, idx) => [v.path, idx]),
  );
  const controls = (project.endpoints ?? [])
    .map((e) => {
      const viewEntry = lowered?.view?.find((v) => v.path === e.path);
      const initial = graph.initialParameters?.find((p) => p.nodeId === e.nodeId && p.id === e.id)?.value;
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

  const summary = {
    file: abs,
    identity,
    io: {
      inputs: graph.io?.inputs ?? [],
      outputs: graph.io?.outputs ?? [],
      midiInputs: graph.nodes.filter((n) => n.type === 'midi-input').length,
    },
    nodes: graph.nodes
      .filter((n) => !(['input.raw', 'output'].includes(n.type) && !boundInNodes.has(n.id) && (outDegree.get(n.id) ?? 0) === 0 && (inDegree.get(n.id) ?? 0) === 0))
      .map((n) => ({
        id: n.id,
        type: n.type,
        path: (project.instances ?? []).find((i) => i.nodeId === n.id)?.path ?? null,
      })),
    connections: graph.connections.length,
    controls,
    presentation: lowered?.view ?? [],
    warnings,
    valid: true,
  };

  if (flags.json) {
    console.log(JSON.stringify(summary, null, 2));
    return 0;
  }

  const inputParts = summary.io.inputs.map((b) => `${b.id}(${b.channels}ch${b.optional ? ', opt' : ''})`);
  if (summary.io.midiInputs) inputParts.push('midi');
  console.log(`Device: ${summary.identity.name} (${summary.identity.id})`);
  console.log(`  Inputs:  ${inputParts.join(', ') || 'none'}`);
  console.log(`  Outputs: ${summary.io.outputs.map((b) => `${b.id}(${b.channels}ch)`).join(', ') || 'none'}`);
  console.log(`  Graph:   ${summary.nodes.length} nodes, ${summary.connections} connections`);
  for (const n of summary.nodes) {
    console.log(`    #${String(n.id).padEnd(3)} ${n.type.padEnd(20)} ${n.path ?? ''}`);
  }
  console.log(`  Controls (${controls.length}):`);
  for (const c of controls) {
    const grp = c.group ? `[${c.group}] ` : '';
    const unit = c.unit ? ` ${c.unit}` : '';
    console.log(`    ${c.path.padEnd(18)} ${grp}${c.label}  [${c.min}..${c.max}, def ${c.default}${unit}]`);
  }
  if (warnings.length) {
    console.log(`  Warnings (${warnings.length}):`);
    for (const w of warnings) console.log(`    ! ${w}`);
  } else {
    console.log('  Status:  OK (0 warnings)');
  }
  return 0;
}

async function cmdRender(positionals, flags) {
  if (flags.help || !positionals[0]) {
    console.log(
      'Usage: manifold render <device.js> [options]\n'
      + '  --input <chord|saw|sine|noise|impulse|silence|path.wav>  Test signal (default: chord)\n'
      + '  --seconds <n>         Duration in seconds (default: 1.5)\n'
      + '  --rate <hz>           Sample rate (default: 48000)\n'
      + '  --note <n[,n...]>     MIDI note(s) for instruments (e.g. 60,64,67)\n'
      + '  --set <k=v,...>       Apply live control values before rendering\n'
      + '  --compare <k=a:b>     Compare two values of control k (repeatable or comma-separated)\n'
      + '  --analyze <pitches>   Run musical analysis (pitches: windowed dominant MIDI pitch sequence)\n'
      + '  --out <file.wav>      Write rendered stereo/multichannel WAV\n'
      + '  --json                Output machine-readable JSON diagnostics',
    );
    return positionals[0] ? 0 : 2;
  }

  const { device, project } = await loadDeviceModule(positionals[0]);
  const target = device ?? project;
  let sampleRate = Number(flags.rate ?? 48000);
  const seconds = Number(flags.seconds ?? 1.5);
  let input = flags.input ?? 'chord';
  if (typeof input === 'string' && input.endsWith('.wav')) {
    const decoded = decodeWav(await readFile(resolve(input)));
    sampleRate = decoded.sampleRate;
    input = decoded.channels;
  }
  const controls = parseControlAssignments(flags.set);
  const notes = flags.note
    ? String(flags.note).split(',').map((s) => ({
        note: Number(s.trim()),
        velocity: 100,
        start: 0.02,
        duration: Math.min(0.8, seconds * 0.55),
      }))
    : null;

  const modules = []
    .concat(flags.module ?? [])
    .filter((v) => typeof v === 'string' && v.trim())
    .map((p) => resolve(p));

  const t0 = performance.now();
  const base = await renderDevice(target, { sampleRate, seconds, input, controls, notes, modules });
  const elapsedMs = +(performance.now() - t0).toFixed(1);

  const comparisons = [];
  for (const cmp of parseCompares(flags.compare)) {
    const takeA = await renderDevice(target, {
      sampleRate, seconds, input, controls: { ...controls, [cmp.key]: cmp.a }, notes, modules,
    });
    const takeB = await renderDevice(target, {
      sampleRate, seconds, input, controls: { ...controls, [cmp.key]: cmp.b }, notes, modules,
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
    ? String(flags.analyze).split(',').map((s) => s.trim().toLowerCase()).filter(Boolean)
    : [];
  const pitchAnalysis = analyzeModes.includes('pitches') || analyzeModes.includes('pitch')
    ? analyzePitches(base.outputs, base.sampleRate)
    : null;

  const unhealthy = base.stats.nanCount > 0 || base.stats.infCount > 0;
  const report = {
    ok: !unhealthy,
    renderMs: elapsedMs,
    appliedControls: base.appliedControls,
    stats: base.stats,
    ...(pitchAnalysis ? { pitchAnalysis } : {}),
    ...(comparisons.length === 1 ? { compare: comparisons[0] } : {}),
    ...(comparisons.length > 0 ? { comparisons } : {}),
    ...(outPath ? { wav: outPath } : {}),
  };

  if (flags.json) {
    console.log(JSON.stringify(report, null, 2));
    return unhealthy ? 2 : 0;
  }

  const s = base.stats;
  console.log(`Rendered ${s.durationSeconds}s @ ${s.sampleRate} Hz (${s.channels}ch) in ${elapsedMs}ms`);
  console.log(`  RMS: ${s.rmsDb} dBFS   Peak: ${s.peakDb} dBFS   DC: ${s.dcOffset}   ZCR: ${s.zeroCrossingHz} Hz`);
  if (s.stereoCorrelation !== null) console.log(`  Stereo correlation: ${s.stereoCorrelation}`);
  console.log(`  Health: ${unhealthy ? `FAIL (NaN=${s.nanCount}, Inf=${s.infCount})` : s.silent ? 'SILENT (peak < -120 dBFS)' : s.clippingSamples > 0 ? `CLIPPING (${s.clippingSamples} samples)` : 'OK (finite, non-silent, no clipping)'}`);
  if (pitchAnalysis) {
    const seq = pitchAnalysis.pitchSequence.length
      ? pitchAnalysis.pitchSequence.map((m, idx) => `${m} (${pitchAnalysis.noteSequence[idx]})`).join(' -> ')
      : '(no voiced pitches detected)';
    console.log(`  Pitches (${pitchAnalysis.windowMs}ms windows): ${seq}`);
  }
  for (const comparison of comparisons) {
    console.log(`  Compare ${comparison.control} (${comparison.valueA} vs ${comparison.valueB}):`);
    console.log(`    Diff RMS: ${comparison.diffRmsDb} dBFS   Max Δ: ${comparison.maxAbsDiff}   RMS Δ: ${comparison.rmsDeltaDb} dB   ZCR Δ: ${comparison.zeroCrossingDeltaHz} Hz   Audible: ${comparison.audibleDifference ? 'YES' : 'NO'}`);
  }
  if (outPath) console.log(`  WAV: ${outPath}`);
  return unhealthy ? 2 : 0;
}

function previewHtmlForDevice(moduleRelUrl, device, hasUiWeb) {
  const isInst = device.inputs.midi?.signal === 'midi';
  const controls = Object.entries(device.controls ?? {}).map(([key, c]) => ({
    key, label: c.label, min: c.min, max: c.max, default: c.default, unit: c.unit ?? '', group: c.group ?? 'Controls',
  }));
  const importMap = {
    imports: {
      '@shamanicarts/manifold': '/__manifold/index.js',
      '@shamanicarts/manifold/browser': '/__manifold/browser.js',
      '@shamanicarts/manifold/catalog': '/__manifold/catalog.generated.js',
      ...(hasUiWeb ? { '@shamanicarts/manifold-ui-web/slider': '/__manifold_ui/compact-slider.js' } : {}),
    },
  };
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${device.name} — Manifold Preview</title>
<script type="importmap">${JSON.stringify(importMap)}</script>
<style>
  * { box-sizing: border-box; }
  body { margin: 0; font: 13px/1.4 ui-sans-serif, system-ui, sans-serif; background: #0b0e14; color: #e2e8f0; padding: 20px; }
  main { max-width: 760px; margin: 0 auto; display: grid; gap: 14px; }
  header { display: flex; justify-content: space-between; align-items: center; }
  h1 { margin: 0; font-size: 18px; letter-spacing: -0.01em; }
  .badge { font: 11px ui-monospace, monospace; color: #94a3b8; border: 1px solid #1e293b; padding: 4px 8px; border-radius: 999px; }
  .bar { display: flex; gap: 10px; align-items: center; }
  button { background: #38bdf8; color: #081018; border: 0; border-radius: 8px; padding: 8px 16px; font-weight: 700; cursor: pointer; }
  button.on { background: #f87171; color: #fff; }
  canvas#scope { width: 100%; height: 120px; display: block; background: #111622; border: 1px solid #1e293b; border-radius: 10px; }
  .grid { display: grid; gap: 8px; }
  .slot { height: 34px; border-radius: 6px; overflow: hidden; background: #141a26; position: relative; cursor: ew-resize; user-select: none; touch-action: none; }
  .fill { position: absolute; inset: 0 auto 0 0; background: #6366f1; opacity: 0.72; pointer-events: none; }
  .row { position: relative; z-index: 1; display: flex; justify-content: space-between; align-items: center; height: 100%; padding: 0 10px; font: 600 12px ui-monospace, monospace; pointer-events: none; }
  .keys { display: flex; gap: 6px; flex-wrap: wrap; }
  .key { background: #1e293b; color: #e2e8f0; border: 1px solid #334155; padding: 10px 14px; border-radius: 6px; }
  .key:active { background: #38bdf8; color: #081018; }
</style>
</head>
<body>
<main>
  <header>
    <h1>${device.name}</h1>
    <span class="badge" id="status">Idle · ${isInst ? 'Instrument' : 'Effect'}</span>
  </header>
  <div class="bar">
    <button id="toggle">Start</button>
    <span class="badge" id="mode"></span>
  </div>
  <canvas id="scope" width="760" height="120"></canvas>
  ${isInst ? '<div class="keys" id="keys"></div>' : ''}
  <div class="grid" id="controls"></div>
</main>
<script type="module">
import mod from ${JSON.stringify(moduleRelUrl)};
import { startEffect, startInstrument } from '@shamanicarts/manifold/browser';
const device = mod;
const specs = ${JSON.stringify(controls)};
const isInst = ${JSON.stringify(isInst)};
document.getElementById('mode').textContent = window.crossOriginIsolated ? 'prepared (SAB)' : 'worklet (no COOP/COEP)';
let ctx = null, player = null, analyser = null, stopSrc = null, raf = 0;
const state = Object.fromEntries(specs.map(s => [s.key, s.default]));
const controlsEl = document.getElementById('controls');

for (const s of specs) {
  const slot = document.createElement('div');
  slot.className = 'slot';
  const fill = document.createElement('div'); fill.className = 'fill';
  const row = document.createElement('div'); row.className = 'row';
  const name = document.createElement('span'); name.textContent = s.label;
  const val = document.createElement('span');
  row.append(name, val); slot.append(fill, row); controlsEl.append(slot);
  const paint = (v) => {
    const t = (v - s.min) / Math.max(1e-9, s.max - s.min);
    fill.style.width = (Math.max(0, Math.min(1, t)) * 100).toFixed(1) + '%';
    val.textContent = (Math.abs(v) >= 100 ? v.toFixed(0) : v.toFixed(2)) + (s.unit ? ' ' + s.unit : '');
  };
  paint(s.default);
  const setFrom = (e) => {
    const r = slot.getBoundingClientRect();
    const t = Math.max(0, Math.min(1, (e.clientX - r.left) / Math.max(1, r.width)));
    const v = s.min + t * (s.max - s.min);
    state[s.key] = v; paint(v);
    const ref = device.controls?.[s.key];
    if (player && ref) player.setControl(ref, v).catch(() => {});
  };
  slot.addEventListener('pointerdown', (e) => { slot.setPointerCapture(e.pointerId); setFrom(e); });
  slot.addEventListener('pointermove', (e) => { if (e.buttons & 1) setFrom(e); });
}

if (isInst) {
  const keysEl = document.getElementById('keys');
  for (const [label, note] of [['C4',60],['D4',62],['Eb4',63],['F4',65],['G4',67],['Ab4',68],['Bb4',70],['C5',72]]) {
    const b = document.createElement('button'); b.className = 'key'; b.textContent = label;
    b.onpointerdown = () => player?.noteOn(note, 100);
    b.onpointerup = () => player?.noteOff(note);
    b.onpointerleave = () => player?.noteOff(note);
    keysEl.append(b);
  }
}

function drawScope() {
  const canvas = document.getElementById('scope');
  const c2d = canvas.getContext('2d');
  c2d.fillStyle = '#111622'; c2d.fillRect(0, 0, canvas.width, canvas.height);
  if (analyser) {
    const data = new Float32Array(analyser.fftSize);
    analyser.getFloatTimeDomainData(data);
    c2d.strokeStyle = '#38bdf8'; c2d.lineWidth = 2; c2d.beginPath();
    for (let i = 0; i < data.length; i++) {
      const x = (i / (data.length - 1)) * canvas.width;
      const y = (0.5 - data[i] * 0.45) * canvas.height;
      i === 0 ? c2d.moveTo(x, y) : c2d.lineTo(x, y);
    }
    c2d.stroke();
  }
  raf = requestAnimationFrame(drawScope);
}

const toggle = document.getElementById('toggle');
const status = document.getElementById('status');
toggle.onclick = async () => {
  if (player) {
    cancelAnimationFrame(raf);
    stopSrc?.(); stopSrc = null;
    await player.close(); player = null;
    await ctx.close(); ctx = null; analyser = null;
    toggle.textContent = 'Start'; toggle.classList.remove('on');
    status.textContent = 'Stopped';
    return;
  }
  try {
    ctx = new AudioContext();
    analyser = ctx.createAnalyser(); analyser.fftSize = 1024;
    analyser.connect(ctx.destination);
    if (isInst) {
      player = await startInstrument(device, { context: ctx, output: analyser });
    } else {
      const bus = ctx.createGain(); bus.gain.value = 0.14;
      const oscs = [65.41, 98.0, 155.56, 233.08].map((f) => {
        const o = ctx.createOscillator(); o.type = 'sawtooth'; o.frequency.value = f; o.connect(bus); o.start(); return o;
      });
      stopSrc = () => oscs.forEach((o) => { try { o.stop(); } catch {} });
      player = await startEffect(device, { context: ctx, input: bus, output: analyser });
    }
    for (const s of specs) {
      const ref = device.controls?.[s.key];
      if (ref) await player.setControl(ref, state[s.key]);
    }
    toggle.textContent = 'Stop'; toggle.classList.add('on');
    status.textContent = 'Running @ ' + ctx.sampleRate + ' Hz';
    drawScope();
  } catch (err) {
    status.textContent = 'Error: ' + err.message;
  }
};
</script>
</body>
</html>`;
}

async function cmdPreview(positionals, flags) {
  if (flags.help || !positionals[0]) {
    console.log('Usage: manifold preview <device.js | dir> [--port 0] [--isolated]\n  Start a local static/audition server with application/wasm MIME and automatic free port.');
    return positionals[0] ? 0 : 2;
  }
  const target = resolve(positionals[0]);
  const info = await stat(target);
  const rootDir = info.isDirectory() ? target : dirname(target);
  let generatedHtml = null;
  if (!info.isDirectory()) {
    const { device, foreignDevice } = await loadDeviceModule(target);
    const previewDevice = device ?? foreignDevice;
    if (!previewDevice) throw new Error('manifold preview expects a directory or a JS module exporting a Device');
    const uiPkg = resolve(PKG_DIR, '../manifold-ui-web');
    const rel = '/' + relative(rootDir, target).replaceAll('\\', '/');
    generatedHtml = previewHtmlForDevice(rel, previewDevice, existsSync(uiPkg));
  }

  const uiDir = resolve(PKG_DIR, '../manifold-ui-web');
  const requestedPort = Number(flags.port ?? 0);
  const isolated = Boolean(flags.isolated);

  const server = createServer(async (req, res) => {
    try {
      const urlPath = decodeURIComponent((req.url || '/').split('?')[0]);
      const headers = {
        'Cache-Control': 'no-cache',
        'Access-Control-Allow-Origin': '*',
        'Cross-Origin-Resource-Policy': isolated ? 'same-origin' : 'cross-origin',
      };
      if (isolated) {
        headers['Cross-Origin-Opener-Policy'] = 'same-origin';
        headers['Cross-Origin-Embedder-Policy'] = 'require-corp';
      }
      if (generatedHtml && (urlPath === '/' || urlPath === '/index.html')) {
        res.writeHead(200, { ...headers, 'Content-Type': 'text/html; charset=utf-8' });
        res.end(generatedHtml);
        return;
      }
      let full;
      if (urlPath.startsWith('/__manifold/')) {
        full = resolve(PKG_DIR, urlPath.slice('/__manifold/'.length));
        if (!full.startsWith(PKG_DIR)) { res.writeHead(403); res.end('Forbidden'); return; }
      } else if (urlPath.startsWith('/__manifold_ui/')) {
        full = resolve(uiDir, urlPath.slice('/__manifold_ui/'.length));
        if (!full.startsWith(uiDir)) { res.writeHead(403); res.end('Forbidden'); return; }
      } else {
        const rel = urlPath === '/' ? 'index.html' : urlPath.replace(/^\/+/, '');
        full = resolve(rootDir, rel);
        if (!full.startsWith(rootDir)) { res.writeHead(403); res.end('Forbidden'); return; }
      }
      const st = await stat(full);
      const file = st.isDirectory() ? join(full, 'index.html') : full;
      const body = await readFile(file);
      res.writeHead(200, { ...headers, 'Content-Type': MIME[extname(file)] || 'application/octet-stream' });
      res.end(body);
    } catch {
      const urlPath = decodeURIComponent((req.url || '/').split('?')[0]);
      if (urlPath === '/favicon.ico') {
        res.writeHead(204);
        res.end();
        return;
      }
      console.error(`[preview] 404 ${urlPath}`);
      res.writeHead(404);
      res.end('Not found');
    }
  });

  await new Promise((resolveListen, rejectListen) => {
    server.once('error', rejectListen);
    server.listen(requestedPort, '127.0.0.1', resolveListen);
  });
  const { port } = server.address();
  console.log(`Manifold preview running at http://127.0.0.1:${port}/ (${isolated ? 'COOP/COEP isolated' : 'plain AudioWorklet'})`);
  console.log('Press Ctrl+C to stop.');
  await new Promise(() => {});
  return 0;
}

async function cmdInit(positionals, flags) {
  if (flags.help || !positionals[0]) {
    console.log('Usage: manifold init <dir> [--effect | --instrument]\n  Scaffold a minimal Manifold Device project ready for inspect, render, and preview.');
    return positionals[0] ? 0 : 2;
  }
  const dir = resolve(positionals[0]);
  const isInst = Boolean(flags.instrument);
  const name = basename(dir).replace(/[^A-Za-z0-9_-]/g, '-').toLowerCase() || 'manifold-device';
  await mkdir(dir, { recursive: true });

  const deviceFile = isInst ? 'instrument.js' : 'effect.js';
  const deviceCode = isInst
    ? `import { createInstrument, voiceSynth, lowPassFilter, stereoDelay } from '@shamanicarts/manifold';

const synth = createInstrument({ id: '${name}', name: '${name}' });
const voice = synth.add('voice', voiceSynth);
const filter = synth.add('filter', lowPassFilter);
const delay = synth.add('delay', stereoDelay);

voice.configure({ waveform: 1, attack: 0.01, decay: 0.25, sustain: 0.4, release: 0.35, level: 0.25 });
filter.configure({ cutoff: 2400, resonance: 0.5 });
delay.configure({ leftTimeMs: 250, rightTimeMs: 375, feedback: 0.35, mix: 0.28, pingPong: 1 });

export const cutoff = synth.control('cutoff', filter.parameters.cutoff, {
  label: 'Cutoff', min: 120, max: 12000, default: 2400, unit: 'Hz', group: 'Tone',
});
export const resonance = synth.control('resonance', filter.parameters.resonance, {
  label: 'Resonance', min: 0.1, max: 1.8, default: 0.5, group: 'Tone',
});
export const delayMix = synth.control('delayMix', delay.parameters.mix, {
  label: 'Delay', min: 0, max: 1, default: 0.28, group: 'Space',
});

synth.connect(synth.inputs.midi, voice.inputs.midi);
synth.connect(voice.outputs.out, filter.inputs.audio);
synth.connect(filter.outputs.out, delay.inputs.audio);
synth.connect(delay.outputs.out, synth.outputs.audio);

synth.present((ui, live) => {
  ui.label('Tone', { group: 'Tone' });
  ui.control(cutoff);
  ui.control(resonance);
  ui.label(\`\${Math.round(live.value(cutoff))} Hz\`, { group: 'Tone' });
  ui.control(delayMix);
});

export default synth;
`
    : `import { createEffect, distortion, modulatedSvf, lfo, crossfader } from '@shamanicarts/manifold';

const fx = createEffect({ id: '${name}', name: '${name}' });
const driveNode = fx.add('drive', distortion).configure({ drive: 3.5, wetMix: 1, output: 0.85 });
const filter = fx.add('filter', modulatedSvf).configure({ mode: 0, cutoff: 1400, resonance: 0.55, cvDepthHz: 1800 });
const mod = fx.add('lfo', lfo).configure({ waveform: 0, rate: 1.5 });
const blend = fx.add('blend', crossfader).configure({ position: 0.6, wetMix: 1 });

export const drive = fx.control('drive', driveNode.parameters.drive, { label: 'Drive', min: 1, max: 20, default: 3.5, group: 'Tone' });
export const cutoff = fx.control('cutoff', filter.parameters.cutoff, { label: 'Cutoff', min: 120, max: 12000, default: 1400, unit: 'Hz', group: 'Filter' });
export const resonance = fx.control('resonance', filter.parameters.resonance, { label: 'Resonance', min: 0.1, max: 0.95, default: 0.55, group: 'Filter' });
export const wobbleRate = fx.control('wobbleRate', mod.parameters.rate, { label: 'Wobble Rate', min: 0.1, max: 12, default: 1.5, unit: 'Hz', group: 'Motion' });
export const mix = fx.control('mix', blend.parameters.position, { label: 'Mix', min: -1, max: 1, default: 0.6, group: 'Output' });

fx.connect(fx.inputs.audio, driveNode.inputs.audio);
fx.connect(driveNode.outputs.out, filter.inputs.audio);
fx.connect(mod.outputs.out, filter.inputs.cv);
fx.connect(fx.inputs.audio, blend.inputs.a);
fx.connect(filter.outputs.out, blend.inputs.b);
fx.connect(blend.outputs.out, fx.outputs.audio);

fx.present((ui, live) => {
  ui.control(drive);
  ui.control(cutoff);
  ui.control(resonance);
  ui.control(wobbleRate);
  ui.control(mix);
  ui.label(\`\${Math.round(live.value(cutoff))} Hz · \${live.value(wobbleRate).toFixed(1)} Hz LFO\`, { group: 'Filter' });
});

export default fx;
`;

  const pkgJson = {
    name,
    private: true,
    type: 'module',
    scripts: {
      inspect: `manifold inspect ${deviceFile}`,
      render: `manifold render ${deviceFile}`,
      preview: `manifold preview ${deviceFile}`,
    },
    dependencies: {
      '@shamanicarts/manifold': '^0.1.0',
    },
  };

  await writeFile(join(dir, deviceFile), deviceCode);
  if (!existsSync(join(dir, 'package.json'))) {
    await writeFile(join(dir, 'package.json'), JSON.stringify(pkgJson, null, 2) + '\n');
  }
  console.log(`Scaffolded ${isInst ? 'instrument' : 'effect'} in ${dir}:`);
  console.log(`  - ${deviceFile}`);
  console.log(`  - package.json`);
  console.log(`\nNext:\n  npx manifold inspect ${join(dir, deviceFile)}\n  npx manifold render ${join(dir, deviceFile)} --compare cutoff=300:8000\n  npx manifold preview ${join(dir, deviceFile)}`);
  return 0;
}

async function writePackageFiles(devicePath, outDir, flags) {
  const { abs, device, foreignDevice, project: rawProject } = await loadDeviceModule(devicePath);
  const loaded = device ?? foreignDevice ?? rawProject;
  const lowered = device ? lowerDevice(device) : null;
  const project = lowered ? lowered.project : rawProject;
  const identity = lowered?.identity
    ?? (foreignDevice ? { id: foreignDevice.id, name: foreignDevice.name } : { id: project?.id ?? 'device', name: project?.name ?? basename(abs, extname(abs)) });

  const hasMidi = Boolean((project?.signal?.nodes ?? []).some((n) => n.type === 'midi-input'));
  const slug = String(identity.id || 'device').replace(/[^A-Za-z0-9._-]+/g, '-').replace(/^-+|-+$/g, '') || 'device';
  const name = String(flags.name ?? identity.name ?? slug).trim();
  const id = String(flags.id ?? `arts.shamanic.manifold.${slug}`).trim();
  const vendor = String(flags.vendor ?? 'Shamanic Arts').trim();
  const pluginVersion = String(flags['plugin-version'] ?? flags.version ?? '0.1.0').trim();
  const category = String(flags.category ?? (hasMidi ? 'Instrument' : 'Fx')).trim();

  const pkg = await createDevicePackage(loaded, { packageId: id, packageVersion: pluginVersion });
  const packageFile = 'project.package.json';
  const manifest = createPluginExportManifest({
    name,
    id,
    vendor,
    pluginVersion,
    category,
    package: packageFile,
  });

  await mkdir(outDir, { recursive: true });
  const packagePath = join(outDir, packageFile);
  const manifestPath = join(outDir, 'export.json');
  await writeFile(packagePath, JSON.stringify(pkg, null, 2) + '\n');
  await writeFile(manifestPath, JSON.stringify(manifest, null, 2) + '\n');
  return {
    outDir,
    packagePath,
    manifestPath,
    manifest,
    nodes: pkg.state.signal.nodes.length,
    connections: pkg.state.signal.connections.length,
    controls: (pkg.state.endpoints ?? []).length,
  };
}

function findManifoldRepo(explicitRepo) {
  const candidates = [];
  if (explicitRepo) candidates.push(resolve(String(explicitRepo)));
  if (process.env.MANIFOLD_REPO) candidates.push(resolve(process.env.MANIFOLD_REPO));
  // Walk up from installed package dir and current working directory
  for (let start of [PKG_DIR, process.cwd()]) {
    let cur = resolve(start);
    for (let depth = 0; depth < 6; depth++) {
      candidates.push(cur);
      const parent = dirname(cur);
      if (parent === cur) break;
      cur = parent;
    }
  }
  for (const dir of candidates) {
    if (
      existsSync(join(dir, 'Cargo.toml'))
      && existsSync(join(dir, 'build', 'plugin-export.rs'))
      && existsSync(join(dir, 'crates', 'manifold-clap', 'Cargo.toml'))
    ) {
      return dir;
    }
  }
  return null;
}

function plistXml(manifest, ext) {
  const esc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>${esc(manifest.name)}</string>
  <key>CFBundleIdentifier</key><string>${esc(manifest.id)}.${ext}</string>
  <key>CFBundleName</key><string>${esc(manifest.name)}</string>
  <key>CFBundlePackageType</key><string>BNDL</string>
  <key>CFBundleVersion</key><string>${esc(manifest.pluginVersion)}</string>
  <key>CFBundleShortVersionString</key><string>${esc(manifest.pluginVersion)}</string>
</dict>
</plist>
`;
}

async function cmdPackage(positionals, flags) {
  if (flags.help || !positionals[0]) {
    console.log(
      'Usage: manifold package <device.js> [options]\n'
      + '  Package a Device into a validated manifold.package + manifold.plugin-export manifest.\n'
      + '  --out <dir>               Output directory (default: ./manifold-package)\n'
      + '  --id <reverse.dns.id>     Permanent plug-in ID (default: arts.shamanic.manifold.<id>)\n'
      + '  --name <title>            Display name (default: device name)\n'
      + '  --vendor <vendor>         Vendor name (default: Shamanic Arts)\n'
      + '  --plugin-version <ver>    Plug-in version (default: 0.1.0)\n'
      + '  --category <Fx|Instrument> Override auto-detected category\n'
      + '  --json                    Machine-readable JSON output',
    );
    return positionals[0] ? 0 : 2;
  }
  const outDir = resolve(String(flags.out ?? 'manifold-package'));
  const result = await writePackageFiles(positionals[0], outDir, flags);
  if (flags.json) {
    console.log(JSON.stringify(result, null, 2));
    return 0;
  }
  console.log(`Packaged ${result.manifest.name} (${result.manifest.id}) [${result.manifest.category}]`);
  console.log(`  Graph:    ${result.nodes} nodes, ${result.connections} connections, ${result.controls} controls`);
  console.log(`  Package:  ${result.packagePath}`);
  console.log(`  Manifest: ${result.manifestPath}`);
  console.log(`\nNext: manifold export ${result.manifestPath} --out <dist-dir>`);
  return 0;
}

async function cmdExport(positionals, flags) {
  if (flags.help || !positionals[0]) {
    console.log(
      'Usage: manifold export <device.js | export.json> [options]\n'
      + '  Compile a Manifold Device into native CLAP and/or VST3 plug-in bundles.\n'
      + '  --out <dir>               Output directory (default: ./manifold-export)\n'
      + '  --format <clap,vst3>      Comma-separated formats to build (default: clap,vst3)\n'
      + '  --repo <dir>              Path to Manifold Rust source checkout (or set MANIFOLD_REPO)\n'
      + '  --target <triple>         Rust target triple (default: current host)\n'
      + '  --no-web-build            Skip rebuilding web/dist editor assets\n'
      + '  --no-editor               Skip building/bundling the native WebView editor\n'
      + '  --id / --name / --vendor / --plugin-version / --category  Override metadata when exporting a .js Device\n'
      + '  --json                    Machine-readable JSON output',
    );
    return positionals[0] ? 0 : 2;
  }

  const inputPath = resolve(positionals[0]);
  if (!existsSync(inputPath)) throw new Error(`File not found: ${inputPath}`);
  const outDir = resolve(String(flags.out ?? 'manifold-export'));
  await mkdir(outDir, { recursive: true });

  let manifestPath;
  let manifest;
  if (inputPath.endsWith('.json')) {
    manifestPath = inputPath;
    manifest = JSON.parse(await readFile(manifestPath, 'utf8'));
    if (manifest.format !== 'manifold.plugin-export' || manifest.version !== 1) {
      throw new Error(`Expected a manifold.plugin-export v1 JSON manifest at ${manifestPath}`);
    }
    const pkgPath = resolve(dirname(manifestPath), manifest.package);
    await readProjectPackage(await readFile(pkgPath, 'utf8'));
  } else {
    const packaged = await writePackageFiles(inputPath, outDir, flags);
    manifestPath = packaged.manifestPath;
    manifest = packaged.manifest;
  }

  const repoRoot = findManifoldRepo(flags.repo);
  if (!repoRoot) {
    throw new Error(
      `Manifest ready at ${manifestPath}, but no Manifold Rust workspace was found to compile native binaries. `
      + `Pass --repo /path/to/manifold (or set MANIFOLD_REPO).`,
    );
  }

  const formats = new Set(
    String(flags.format ?? 'clap,vst3').split(',').map((s) => s.trim().toLowerCase()).filter(Boolean),
  );
  for (const fmt of formats) {
    if (fmt !== 'clap' && fmt !== 'vst3') throw new Error(`Unsupported export format "${fmt}". Expected clap or vst3.`);
  }
  const wantClap = formats.has('clap');
  const wantVst3 = formats.has('vst3');

  const rustcInfo = execFileSync('rustc', ['-vV'], { encoding: 'utf8' });
  const hostLine = rustcInfo.split('\n').find((l) => l.startsWith('host: '));
  const hostTriple = hostLine ? hostLine.slice('host: '.length).trim() : 'x86_64-unknown-linux-gnu';
  const target = String(flags.target ?? hostTriple);
  const isLinux = target.includes('linux');
  const isApple = target.includes('apple');
  const isWindows = target.includes('windows');
  if (!isLinux && !isApple && !isWindows) {
    throw new Error(`Unsupported Rust target "${target}" for plug-in bundle layout`);
  }

  const includeEditor = !flags['no-editor'] && existsSync(join(repoRoot, 'crates', 'manifold-editor', 'Cargo.toml'));
  const webDist = join(repoRoot, 'web', 'dist');
  if (includeEditor && !flags['no-web-build']) {
    execFileSync('npm', ['--prefix', join(repoRoot, 'web'), 'run', 'build'], { stdio: flags.json ? 'pipe' : 'inherit' });
  }

  const cargoArgs = ['build', '--release', '--manifest-path', join(repoRoot, 'Cargo.toml')];
  if (wantClap) cargoArgs.push('-p', 'manifold-clap');
  if (wantVst3) cargoArgs.push('-p', 'manifold-vst3');
  if (includeEditor && isLinux) cargoArgs.push('-p', 'manifold-editor');
  if (target !== hostTriple) cargoArgs.push('--target', target);

  const t0 = performance.now();
  execFileSync('cargo', cargoArgs, {
    cwd: repoRoot,
    env: { ...process.env, MANIFOLD_EXPORT_CONFIG: manifestPath },
    stdio: flags.json ? 'pipe' : 'inherit',
  });
  const buildMs = +(performance.now() - t0).toFixed(1);

  const targetRoot = process.env.CARGO_TARGET_DIR ? resolve(process.env.CARGO_TARGET_DIR) : join(repoRoot, 'target');
  const buildDir = target === hostTriple ? join(targetRoot, 'release') : join(targetRoot, target, 'release');
  const safeName = manifest.name.replace(/[^A-Za-z0-9 _-]+/g, '').trim() || 'ManifoldPlugin';

  const artifacts = {};
  const assetDestinations = [];

  if (wantClap) {
    if (isLinux) {
      const dst = join(outDir, `${safeName}.clap`);
      await copyFile(join(buildDir, 'libmanifold_clap.so'), dst);
      artifacts.clap = dst;
      if (includeEditor) {
        const ed = join(outDir, 'manifold-editor');
        await copyFile(join(buildDir, 'manifold-editor'), ed);
        await chmod(ed, 0o755);
        assetDestinations.push(join(outDir, 'assets'));
      }
    } else if (isApple) {
      const bundle = join(outDir, `${safeName}.clap`);
      await mkdir(join(bundle, 'Contents', 'MacOS'), { recursive: true });
      await copyFile(join(buildDir, 'libmanifold_clap.dylib'), join(bundle, 'Contents', 'MacOS', safeName));
      await writeFile(join(bundle, 'Contents', 'Info.plist'), plistXml(manifest, 'clap'));
      artifacts.clap = bundle;
      if (includeEditor) assetDestinations.push(join(bundle, 'Contents', 'Resources', 'assets'));
    } else {
      const dst = join(outDir, `${safeName}.clap`);
      await copyFile(join(buildDir, 'manifold_clap.dll'), dst);
      artifacts.clap = dst;
      if (includeEditor) assetDestinations.push(join(outDir, 'assets'));
    }
  }

  if (wantVst3) {
    const vstBundle = join(outDir, `${safeName}.vst3`);
    const moduleDir = isLinux ? 'x86_64-linux' : isApple ? 'MacOS' : 'x86_64-win';
    const moduleFile = isLinux ? `${safeName}.so` : isApple ? safeName : `${safeName}.vst3`;
    const libName = isLinux ? 'libmanifold_vst3.so' : isApple ? 'libmanifold_vst3.dylib' : 'manifold_vst3.dll';
    const binDir = join(vstBundle, 'Contents', moduleDir);
    await mkdir(binDir, { recursive: true });
    await copyFile(join(buildDir, libName), join(binDir, moduleFile));
    if (isApple) {
      await writeFile(join(vstBundle, 'Contents', 'Info.plist'), plistXml(manifest, 'vst3'));
    }
    if (includeEditor && isLinux) {
      const ed = join(binDir, 'manifold-editor');
      await copyFile(join(buildDir, 'manifold-editor'), ed);
      await chmod(ed, 0o755);
    }
    if (includeEditor) assetDestinations.push(join(vstBundle, 'Contents', 'Resources', 'assets'));
    artifacts.vst3 = vstBundle;
  }

  // Copy clean web editor assets (index.html + assets/ + fonts/)
  if (includeEditor && existsSync(join(webDist, 'index.html'))) {
    const uniqueAssetDirs = [...new Set(assetDestinations)];
    for (const dst of uniqueAssetDirs) {
      await rm(dst, { recursive: true, force: true });
      await mkdir(dst, { recursive: true });
      await copyFile(join(webDist, 'index.html'), join(dst, 'index.html'));
      for (const sub of ['assets', 'fonts']) {
        if (existsSync(join(webDist, sub))) {
          await cp(join(webDist, sub), join(dst, sub), { recursive: true });
        }
      }
    }
  }

  const summary = {
    ok: true,
    name: manifest.name,
    id: manifest.id,
    category: manifest.category,
    target,
    buildMs,
    manifest: manifestPath,
    editorBundled: includeEditor && existsSync(join(webDist, 'index.html')),
    artifacts,
  };
  if (flags.json) {
    console.log(JSON.stringify(summary, null, 2));
    return 0;
  }
  console.log(`Exported ${summary.name} (${summary.id}) [${summary.category}] for ${target} in ${(buildMs / 1000).toFixed(1)}s`);
  if (artifacts.clap) console.log(`  CLAP:   ${artifacts.clap}`);
  if (artifacts.vst3) console.log(`  VST3:   ${artifacts.vst3}`);
  console.log(`  Editor: ${summary.editorBundled ? 'bundled (index.html + assets)' : 'omitted'}`);
  return 0;
}

async function main() {
  const [command, ...rest] = process.argv.slice(2);
  if (!command || command === '--help' || command === '-h' || command === 'help') {
    console.log(HELP);
    return 0;
  }
  const { positionals, flags } = parseArgs(rest);
  switch (command) {
    case 'describe': return cmdDescribe(positionals, flags);
    case 'packs': return await cmdPacks(positionals, flags);
    case 'inspect': return await cmdInspect(positionals, flags);
    case 'render': return await cmdRender(positionals, flags);
    case 'preview': return await cmdPreview(positionals, flags);
    case 'package': return await cmdPackage(positionals, flags);
    case 'export': return await cmdExport(positionals, flags);
    case 'init': return await cmdInit(positionals, flags);
    default:
      console.error(`Unknown manifold command: ${command}\n\n${HELP}`);
      return 2;
  }
}

main()
  .then((code) => { process.exitCode = code ?? 0; })
  .catch((err) => {
    const message = err?.message ?? String(err);
    if (process.argv.includes('--json')) {
      console.log(JSON.stringify({ ok: false, error: message }, null, 2));
    } else {
      console.error(message);
    }
    process.exitCode = 2;
  });
