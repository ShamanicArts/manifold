// `manifold verify`: Blood-style single-command verification gate for Manifold
// devices & plugins (preset sweep, multi-window runaway-feedback-tail detector,
// seeded audio/MIDI/control property fuzzer with deterministic --replay tokens,
// idle vs active RT CPU budget, and StateSnapshot cold round-trip).
import { resolve } from 'node:path';
import { isDevice, lowerDevice } from '../device.js';
import { StateSnapshot } from '../device-state-v1.js';
import { generateTestInput, renderDevice } from '../headless.js';
import { loadDeviceForCommand } from './args.js';

const DEFAULT_SEED = 1337;
const DEFAULT_TRIALS = 8;
const DEFAULT_RATE = 48000;
const DEFAULT_BUDGET_PCT = 80;
const DEFAULT_MAX_PRESETS = 64;

function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export function formatReplayToken(seed, trial) {
  return `v1:${seed >>> 0}:${Math.max(0, Math.floor(trial))}`;
}

export function parseReplayToken(raw) {
  if (typeof raw !== 'string') return null;
  const m = /^v1:(\d+):(\d+)$/.exec(raw.trim());
  if (!m) return null;
  const seed = Number(m[1]) >>> 0;
  const trial = Number(m[2]);
  if (!Number.isInteger(trial) || trial < 0) return null;
  return { seed, trial };
}

function formatReplayCommand(entryLabel, token, sampleRate, modules) {
  const parts = ['manifold', 'verify', entryLabel, '--replay', token];
  if (sampleRate !== DEFAULT_RATE) {
    parts.push('--rate', String(sampleRate));
  }
  for (const mod of modules ?? []) {
    parts.push('--module', String(mod));
  }
  return parts.join(' ');
}

function windowRms(channels, startFrame, endFrame) {
  if (!channels.length) return 0;
  const s = Math.max(0, Math.floor(startFrame));
  const e = Math.min(channels[0]?.length ?? 0, Math.floor(endFrame));
  if (e <= s) return 0;
  let sumSq = 0;
  let count = 0;
  for (const ch of channels) {
    for (let i = s; i < e; i++) {
      const v = ch[i];
      if (Number.isFinite(v)) {
        sumSq += v * v;
        count++;
      }
    }
  }
  return count > 0 ? Math.sqrt(sumSq / count) : 0;
}

function linToDb(v) {
  if (!(v > 0)) return -Infinity;
  return +(20 * Math.log10(v)).toFixed(2);
}

function buildExciteTailInput(totalFrames, exciteFrames, sampleRate, kind = 'chord') {
  const burst = generateTestInput(kind, Math.min(totalFrames, exciteFrames), sampleRate);
  const left = new Float32Array(totalFrames);
  const right = new Float32Array(totalFrames);
  left.set(burst[0], 0);
  right.set(burst[1], 0);
  return [left, right];
}

function isIntentionallyQuietName(name) {
  if (typeof name !== 'string') return false;
  return /\b(silent|silence|mute|muted|bypass|bypassed|off)\b/i.test(name);
}

function resolveVerifyInput(deviceOrProject) {
  if (isDevice(deviceOrProject)) {
    const lowered = lowerDevice(deviceOrProject);
    return { renderTarget: deviceOrProject, project: lowered.project, lowered };
  }
  if (deviceOrProject && typeof deviceOrProject === 'object') {
    if (isDevice(deviceOrProject.device)) {
      const lowered = lowerDevice(deviceOrProject.device);
      return { renderTarget: deviceOrProject.device, project: lowered.project, lowered };
    }
    const project = deviceOrProject.project ?? deviceOrProject.lowered?.project ?? deviceOrProject;
    if (project?.signal && Array.isArray(project.signal.nodes)) {
      return {
        renderTarget: project,
        project,
        lowered: deviceOrProject.lowered ?? { project, view: null },
      };
    }
  }
  throw new TypeError(
    'verifyDevice expects a Manifold Device, lowered project JSON, or CLI loader result',
  );
}

function extractControls(project) {
  const endpoints = project?.endpoints ?? [];
  const initMap = new Map();
  for (const p of project?.signal?.initialParameters ?? []) {
    initMap.set(`${p.nodeId}:${p.id}`, p.value);
  }
  return endpoints.map((ep) => {
    const name = ep.name ?? (typeof ep.path === 'string' ? ep.path.replace(/^\//, '') : '');
    const min = Number.isFinite(ep.min) ? ep.min : 0;
    const max = Number.isFinite(ep.max) ? ep.max : 1;
    const def = initMap.get(`${ep.nodeId}:${ep.id}`) ?? ep.default ?? min;
    const choices = Array.isArray(ep.choices) ? ep.choices : null;
    const discrete = Boolean(ep.discrete || choices?.length);
    return { name, path: ep.path, min, max, defaultValue: def, choices, discrete };
  });
}

function sampleControlValue(ctrl, rng) {
  if (ctrl.choices && ctrl.choices.length > 0) {
    const idx = Math.floor(rng() * ctrl.choices.length);
    return ctrl.choices[idx];
  }
  const min = Number.isFinite(ctrl.min) ? ctrl.min : 0;
  const max = Number.isFinite(ctrl.max) ? ctrl.max : 1;
  if (!(max > min)) return min;
  const pick = rng();
  let val;
  if (pick < 0.17) val = min;
  else if (pick < 0.34) val = max;
  else val = min + rng() * (max - min);
  return ctrl.discrete ? Math.round(val) : +val.toFixed(4);
}

function buildFuzzTrial(seed, trial, controls, isInstrument, seconds) {
  const trialSeed = (seed ^ Math.imul(trial + 1, 0x9e3779b1)) >>> 0;
  const rng = mulberry32(trialSeed);
  const controlValues = {};
  for (const ctrl of controls) {
    if (!ctrl.name) continue;
    controlValues[ctrl.name] = sampleControlValue(ctrl, rng);
  }
  const automation = [];
  if (controls.length > 0) {
    const autoCount = Math.min(6, Math.max(2, Math.floor(rng() * 5) + 2));
    for (let i = 0; i < autoCount; i++) {
      const ctrl = controls[Math.floor(rng() * controls.length)];
      if (!ctrl?.name) continue;
      automation.push({
        time: +(0.02 + rng() * Math.max(0.05, seconds - 0.08)).toFixed(4),
        control: ctrl.name,
        value: sampleControlValue(ctrl, rng),
      });
    }
    automation.sort((a, b) => a.time - b.time);
  }
  let notes;
  if (isInstrument) {
    const noteCount = 4 + Math.floor(rng() * 7);
    notes = [];
    for (let i = 0; i < noteCount; i++) {
      const start = i === 0 ? 0.01 : +(rng() * Math.max(0.05, seconds * 0.55)).toFixed(4);
      const duration = +(0.03 + rng() * Math.max(0.08, seconds * 0.35)).toFixed(4);
      notes.push({
        note: 24 + Math.floor(rng() * 84),
        velocity: 1 + Math.floor(rng() * 127),
        start,
        duration,
      });
    }
  }
  const kinds = ['chord', 'impulse', 'noise', 'saw'];
  const input = kinds[trial % kinds.length];
  return { controlValues, automation, notes, input };
}

/**
 * Inspect post-excitation audio for sustained non-decaying or growing tails.
 * Establishes the first significant tail arrival before checking decay across
 * multiple 200 ms windows so long feedback-free delays are never falsely flagged.
 */
function inspectTailDecay(outputs, sampleRate, exciteSec) {
  const totalFrames = outputs[0]?.length ?? 0;
  const winFrames = Math.max(1, Math.round(0.2 * sampleRate));
  const startFrame = Math.min(totalFrames, Math.round((exciteSec + 0.15) * sampleRate));
  const windows = [];
  for (let f = startFrame; f + winFrames <= totalFrames; f += winFrames) {
    windows.push(windowRms(outputs, f, f + winFrames));
  }
  if (windows.length < 3) {
    return { status: 'insufficient', firstDb: -Infinity, lastDb: -Infinity, needsExtend: false };
  }
  const firstLoudIdx = windows.findIndex((rms) => rms > 0.02);
  if (firstLoudIdx < 0) {
    return { status: 'clean', firstDb: -Infinity, lastDb: -Infinity, needsExtend: false };
  }
  const remaining = windows.length - firstLoudIdx;
  if (remaining < 4) {
    // Late echo arrived near end of observation horizon (e.g. long feedback-free delay).
    return {
      status: 'late-arrival',
      firstDb: linToDb(windows[firstLoudIdx]),
      lastDb: linToDb(windows[windows.length - 1]),
      needsExtend: true,
    };
  }
  const post = windows.slice(firstLoudIdx);
  const last = post[post.length - 1];
  const prev = post[post.length - 2];
  const prev2 = post[post.length - 3];
  const sustainedLoud = last > 0.05 && prev > 0.05 && prev2 > 0.05;
  const nonDecaying = last >= post[0] * 0.96 && last >= prev * 0.96;
  if (sustainedLoud && nonDecaying) {
    return {
      status: 'runaway',
      firstDb: linToDb(post[0]),
      lastDb: linToDb(last),
      needsExtend: false,
    };
  }
  return {
    status: 'clean',
    firstDb: linToDb(post[0]),
    lastDb: linToDb(last),
    needsExtend: false,
  };
}

/**
 * Run the full deterministic Manifold verification suite against a Device or lowered project.
 */
export async function verifyDevice(deviceOrProject, options = {}) {
  const sampleRate = Number(options.sampleRate ?? DEFAULT_RATE) || DEFAULT_RATE;
  const seconds = Math.max(0.8, Number(options.seconds ?? 1.6) || 1.6);
  const budgetPct = Math.max(
    1,
    Number(options.budgetPct ?? DEFAULT_BUDGET_PCT) || DEFAULT_BUDGET_PCT,
  );
  const maxPresets = Math.max(
    1,
    Number(options.maxPresets ?? DEFAULT_MAX_PRESETS) || DEFAULT_MAX_PRESETS,
  );
  const allowSilent = Boolean(options.allowSilent);
  const modules = options.modules ?? [];
  const entryLabel = options.entryLabel ?? '<device>';

  const replayParsed = options.replay ? parseReplayToken(options.replay) : null;
  if (options.replay && !replayParsed) {
    throw new RangeError(`Invalid --replay token "${options.replay}". Expected v1:<seed>:<trial>.`);
  }
  const seed = replayParsed ? replayParsed.seed : Number(options.seed ?? DEFAULT_SEED) >>> 0;
  const trials = replayParsed
    ? 1
    : Math.max(0, Math.min(100, Number(options.trials ?? DEFAULT_TRIALS)));

  const diagnostics = [];
  const checks = [];
  const pushDiag = (severity, code, stage, message, extra = {}) => {
    diagnostics.push({ severity, code, stage, message, ...extra });
  };

  // 1. Lower & validate graph contract (supports native Device, confined project, and foreign devices).
  const { renderTarget, project } = resolveVerifyInput(deviceOrProject);
  const graph = project.signal;
  const hasMidiInput = graph.nodes.some((n) => n.type === 'midi-input');
  const inputBusChannels = (project.io?.inputs ?? []).reduce(
    (sum, b) => sum + (b.channels ?? 0),
    0,
  );
  const inputNodeIds = new Set(
    graph.nodes.filter((n) => n.type === 'input.raw' || n.type === 'audio-input').map((n) => n.id),
  );
  const hasConnectedAudioInput = (graph.connections ?? []).some((c) => {
    const src =
      typeof c.from === 'number' ? c.from : (c.from?.nodeId ?? c.fromNode ?? c.srcNode ?? c.source);
    return inputNodeIds.has(src);
  });
  const hasAudioInput = hasConnectedAudioInput || inputBusChannels > 0;
  const deviceKind =
    hasMidiInput && hasAudioInput
      ? 'midi-effect'
      : hasMidiInput
        ? 'instrument'
        : hasAudioInput
          ? 'effect'
          : 'generator';
  const controls = extractControls(project);
  const presets = (project.presets ?? []).slice(0, maxPresets);
  checks.push({
    id: 'lower',
    ok: true,
    detail: {
      nodes: graph.nodes.length,
      connections: graph.connections.length,
      controls: controls.length,
      presets: presets.length,
      kind: deviceKind,
    },
  });

  // 2. Real cold state round-trip via production StateSnapshot (device-state-v1) before first process().
  let stateOk = true;
  let stateRestoredCount = 0;
  try {
    const nonDefaultParams = {};
    for (const c of controls) {
      if (!c.name) continue;
      if (c.choices && c.choices.length > 0) {
        const lastIdx = c.choices.length - 1;
        nonDefaultParams[c.name] = lastIdx;
      } else {
        const span = c.max - c.min;
        const target =
          span > 0
            ? Math.abs(c.defaultValue - c.min) < span * 0.25
              ? c.min + span * 0.75
              : c.min + span * 0.25
            : c.defaultValue;
        nonDefaultParams[c.name] = c.discrete ? Math.round(target) : +target.toFixed(5);
      }
    }
    const snap1 = await StateSnapshot.fromJson({
      format: 'manifold.state',
      schemaVersion: 1,
      deviceId: project.id ?? project.name ?? 'device',
      name: 'cold-roundtrip-probe',
      parameters: nonDefaultParams,
      modRoutes: (project.modulation?.routes ?? []).map((r, i) => ({
        id: r.id ?? `route_${i}`,
        source: String(r.srcSlot ?? r.source ?? '0'),
        target: `${r.dstNodeId ?? 0}:${r.dstParamId ?? 0}`,
        amount: Number(r.amount ?? 0),
        bipolar: Boolean(r.bipolar),
      })),
    });
    const zip1 = await snap1.toZipBytes();
    const unpacked1 = await StateSnapshot.fromZipBytes(zip1);
    const restored1 = unpacked1?.state ?? unpacked1;
    const zip2 = await restored1.toZipBytes();
    if (zip1.length !== zip2.length || !zip1.every((b, idx) => b === zip2[idx])) {
      stateOk = false;
      pushDiag(
        'error',
        'state.roundtrip_mismatch',
        'state',
        'StateSnapshot cold save -> load -> save bytes diverged before first audio process()',
      );
    }
    // Verify restored parameters actually apply cleanly onto a fresh cold Wasm instance.
    if (stateOk && Object.keys(restored1.parameters).length > 0) {
      const coldRender = await renderDevice(renderTarget, {
        sampleRate,
        seconds: 0.05,
        controls: restored1.parameters,
        input: 'silence',
        notes: [],
        modules,
      });
      for (const [k, expected] of Object.entries(restored1.parameters)) {
        const applied = coldRender.appliedControls?.[k];
        if (typeof applied === 'number' && Math.abs(applied - expected) > 1e-3) {
          stateOk = false;
          pushDiag(
            'error',
            'state.restore_value_mismatch',
            'state',
            `Restored StateSnapshot parameter "${k}" expected ${expected}, applied ${applied}`,
            { control: k, expected, applied },
          );
          break;
        }
        stateRestoredCount++;
      }
    }
  } catch (err) {
    stateOk = false;
    pushDiag('error', 'state.roundtrip_error', 'state', err?.message ?? String(err));
  }
  checks.push({
    id: 'state-roundtrip',
    ok: stateOk,
    coverage: 'device-state-v1-wasm',
    restoredParameters: stateRestoredCount,
    note: 'Exercises StateSnapshot ZIP serialization + cold Wasm parameter restoration; native CLAP/VST3 binary state requires native host validation.',
  });

  // 3. Preset sweep + NaN/Inf + DC + silence + multi-window runaway-feedback-tail check.
  const exciteSec = Math.min(0.35, seconds * 0.25);

  const renderForPreset = async (presetName, durSec) => {
    const frames = Math.round(durSec * sampleRate);
    const exciteFrames = Math.round(exciteSec * sampleRate);
    const renderOpts = {
      sampleRate,
      seconds: durSec,
      modules,
      ...(presetName !== undefined ? { preset: presetName } : {}),
    };
    if (hasMidiInput) {
      renderOpts.notes = [
        { note: 60, velocity: 100, start: 0.02, duration: exciteSec },
        { note: 64, velocity: 92, start: 0.02, duration: exciteSec },
        { note: 67, velocity: 96, start: 0.02, duration: exciteSec },
      ];
    }
    if (hasAudioInput) {
      renderOpts.input = buildExciteTailInput(frames, exciteFrames, sampleRate, 'chord');
    }
    return renderDevice(renderTarget, renderOpts);
  };

  const presetTargets = replayParsed
    ? []
    : [
        { name: '<default>', preset: undefined },
        ...presets.map((p) => ({ name: p.name, preset: p.name })),
      ];

  let presetsFailed = 0;
  const presetResults = [];
  for (const target of presetTargets) {
    let res;
    try {
      res = await renderForPreset(target.preset, seconds);
    } catch (err) {
      presetsFailed++;
      pushDiag(
        'error',
        'audio.render_error',
        'presets',
        `Preset "${target.name}" threw: ${err?.message ?? err}`,
        { preset: target.name },
      );
      presetResults.push({ name: target.name, ok: false, error: err?.message ?? String(err) });
      continue;
    }

    const { stats, outputs } = res;
    let presetOk = true;
    if ((stats.nanCount ?? 0) > 0 || (stats.infCount ?? 0) > 0) {
      presetOk = false;
      pushDiag(
        'error',
        'audio.non_finite',
        'presets',
        `Preset "${target.name}" produced non-finite samples (NaN=${stats.nanCount}, Inf=${stats.infCount})`,
        { preset: target.name, nanCount: stats.nanCount, infCount: stats.infCount },
      );
    }
    if (Number.isFinite(stats.peak) && stats.peak > 16.0) {
      presetOk = false;
      pushDiag(
        'error',
        'audio.extreme_peak',
        'presets',
        `Preset "${target.name}" exploded to peak ${stats.peak.toFixed(2)} (${linToDb(stats.peak)} dBFS)`,
        { preset: target.name, peak: stats.peak },
      );
    }
    if (Number.isFinite(stats.dcOffset) && Math.abs(stats.dcOffset) > 0.25) {
      presetOk = false;
      pushDiag(
        'error',
        'audio.dc_offset',
        'presets',
        `Preset "${target.name}" has severe DC offset (${stats.dcOffset.toFixed(3)})`,
        { preset: target.name, dcOffset: stats.dcOffset },
      );
    }
    if (
      !allowSilent &&
      !isIntentionallyQuietName(target.name) &&
      (!Number.isFinite(stats.peak) || stats.peak < 1e-6)
    ) {
      presetOk = false;
      pushDiag(
        'error',
        'audio.silent',
        'presets',
        `Preset "${target.name}" produced digital silence (peak=${stats.peak})`,
        { preset: target.name, peak: stats.peak },
      );
    }

    // Multi-window runaway tail check with automatic extended confirmation render
    // so long feedback-free delays and slow-bloom cathedral reverbs aren't falsely flagged.
    let tail = { status: 'skipped', firstDb: -Infinity, lastDb: -Infinity };
    if (hasMidiInput || hasAudioInput) {
      tail = inspectTailDecay(outputs, sampleRate, exciteSec);
      if ((tail.needsExtend || tail.status === 'runaway') && seconds < 4.5) {
        try {
          const extendedRes = await renderForPreset(
            target.preset,
            Math.min(6.0, Math.max(seconds * 3.2, 5.5)),
          );
          tail = inspectTailDecay(extendedRes.outputs, sampleRate, exciteSec);
        } catch {
          // Keep initial observation if extended render fails.
        }
      }
      if (tail.status === 'runaway') {
        presetOk = false;
        pushDiag(
          'error',
          'audio.runaway_tail',
          'presets',
          `Preset "${target.name}" has a non-decaying or runaway tail after release/silence (arrival=${tail.firstDb} dBFS -> late=${tail.lastDb} dBFS)`,
          {
            preset: target.name,
            arrivalTailDb: tail.firstDb,
            lateTailDb: tail.lastDb,
          },
        );
      }
    }
    if (!presetOk) presetsFailed++;
    presetResults.push({
      name: target.name,
      ok: presetOk,
      peakDb: linToDb(stats.peak),
      rmsDb: linToDb(stats.rms),
      tailStatus: tail.status,
      arrivalTailDb: tail.firstDb,
      lateTailDb: tail.lastDb,
    });
  }
  if (presetTargets.length > 0) {
    checks.push({
      id: 'presets',
      ok: presetsFailed === 0,
      checked: presetTargets.length,
      failed: presetsFailed,
      results: presetResults,
    });
  }

  // 4. Seeded Audio / MIDI / Control Property Fuzzer with deterministic --replay tokens.
  const fuzzSec = 0.45;
  const trialIndices = replayParsed
    ? [replayParsed.trial]
    : Array.from({ length: trials }, (_, i) => i);
  let fuzzPassed = 0;
  let fuzzFailed = 0;
  let firstReplayToken = null;

  for (const trial of trialIndices) {
    const token = formatReplayToken(seed, trial);
    const replayCommand = formatReplayCommand(entryLabel, token, sampleRate, modules);
    const spec = buildFuzzTrial(seed, trial, controls, hasMidiInput, fuzzSec);
    try {
      const res = await renderDevice(renderTarget, {
        sampleRate,
        seconds: fuzzSec,
        controls: spec.controlValues,
        automation: spec.automation,
        ...(hasMidiInput ? { notes: spec.notes } : {}),
        ...(hasAudioInput ? { input: spec.input } : {}),
        modules,
      });
      const { stats } = res;
      if ((stats.nanCount ?? 0) > 0 || (stats.infCount ?? 0) > 0) {
        fuzzFailed++;
        if (!firstReplayToken) firstReplayToken = token;
        pushDiag(
          'error',
          'fuzz.non_finite',
          'fuzz',
          `Fuzz trial ${trial} produced non-finite samples (NaN=${stats.nanCount}, Inf=${stats.infCount})`,
          { trial, replayToken: token, replayCommand },
        );
      } else if (Number.isFinite(stats.peak) && stats.peak > 32.0) {
        fuzzFailed++;
        if (!firstReplayToken) firstReplayToken = token;
        pushDiag(
          'error',
          'fuzz.extreme_peak',
          'fuzz',
          `Fuzz trial ${trial} blew up to peak ${stats.peak.toFixed(2)} (${linToDb(stats.peak)} dBFS)`,
          { trial, peak: stats.peak, replayToken: token, replayCommand },
        );
      } else {
        fuzzPassed++;
      }
    } catch (err) {
      fuzzFailed++;
      if (!firstReplayToken) firstReplayToken = token;
      pushDiag(
        'error',
        'fuzz.runtime_error',
        'fuzz',
        `Fuzz trial ${trial} threw: ${err?.message ?? err}`,
        { trial, replayToken: token, replayCommand },
      );
    }
  }
  checks.push({
    id: 'fuzz',
    ok: fuzzFailed === 0,
    seed,
    trials: trialIndices.length,
    passed: fuzzPassed,
    failed: fuzzFailed,
    ...(firstReplayToken ? { replayToken: firstReplayToken } : {}),
  });

  // 5. Idle vs Active RT CPU Budget check.
  let idleCpuPct = 0;
  let activeCpuPct = 0;
  let cpuOk = true;
  if (!replayParsed) {
    const idleRes = await renderDevice(renderTarget, {
      sampleRate,
      seconds: 0.4,
      input: 'silence',
      notes: [],
      modules,
    });
    const activeRes = await renderDevice(renderTarget, {
      sampleRate,
      seconds: 0.4,
      ...(hasMidiInput
        ? {
            notes: [
              { note: 60, velocity: 100, start: 0.01, duration: 0.35 },
              { note: 64, velocity: 95, start: 0.01, duration: 0.35 },
              { note: 67, velocity: 95, start: 0.01, duration: 0.35 },
            ],
          }
        : {}),
      ...(hasAudioInput ? { input: 'chord' } : {}),
      modules,
    });
    idleCpuPct = idleRes.perf?.cpuPctOfRealtime ?? 0;
    activeCpuPct = activeRes.perf?.cpuPctOfRealtime ?? 0;
    if (activeCpuPct > budgetPct) {
      cpuOk = false;
      pushDiag(
        'error',
        'cpu.over_budget',
        'cpu',
        `Active Wasm RT CPU ${activeCpuPct.toFixed(1)}% exceeded budget ${budgetPct}%`,
        { activeCpuPct, idleCpuPct, budgetPct },
      );
    }
    checks.push({
      id: 'cpu',
      ok: cpuOk,
      idleCpuPct,
      activeCpuPct,
      budgetPct,
      maxBlockMs: activeRes.perf?.maxBlockMs ?? 0,
      quantumMs: activeRes.perf?.quantumMs ?? 0,
    });
  }

  const failedChecks = checks.filter((c) => !c.ok).length;
  const ok = failedChecks === 0;
  return {
    ok,
    schemaVersion: 1,
    device: project.name ?? project.id ?? 'device',
    kind: deviceKind,
    seed,
    trials: trialIndices.length,
    sampleRate,
    ...(firstReplayToken
      ? {
          replayToken: firstReplayToken,
          replayCommand: formatReplayCommand(entryLabel, firstReplayToken, sampleRate, modules),
        }
      : {}),
    checks,
    diagnostics,
    summary: {
      passed: checks.length - failedChecks,
      failed: failedChecks,
      warnings: diagnostics.filter((d) => d.severity === 'warning').length,
      presetsChecked: presetTargets.length,
      fuzzTrialsPassed: fuzzPassed,
      idleCpuPct,
      activeCpuPct,
    },
  };
}

export async function cmdVerify(positionals, flags) {
  if (flags.help || !positionals[0]) {
    console.log(
      'Usage: manifold verify <device.js | device.ts> [options]\n' +
        '  Single-command verification gate: preset sweep, NaN/silence/DC/runaway-tail checks,\n' +
        '  seeded audio/MIDI/control fuzzer with deterministic --replay tokens, RT CPU budget,\n' +
        '  and StateSnapshot cold round-trip.\n' +
        '  --json              Emit machine-readable JSON verification report\n' +
        '  --seed <int>        PRNG seed for fuzz trials (default: 1337)\n' +
        '  --trials <int>      Number of fuzz trials (default: 8)\n' +
        '  --replay <token>    Deterministically replay one failing fuzz trial (v1:<seed>:<trial>)\n' +
        '  --budget-pct <num>  Max active Wasm CPU % of real time (default: 80)\n' +
        '  --rate <Hz>         Sample rate (default: 48000)\n' +
        '  --seconds <sec>     Preset sweep duration in seconds (default: 1.6)\n' +
        '  --max-presets <n>   Maximum presets to sweep (default: 64)\n' +
        '  --allow-silent      Allow silent presets without failing audio.silent\n' +
        '  --confined          Load the device inside the PsychoScript sandbox\n' +
        '  --module <wasm>     Load custom manifold-node-v1 Wasm module (repeatable)',
    );
    return flags.help ? 0 : 2;
  }

  const entry = positionals[0];
  const loaded = await loadDeviceForCommand(entry, { confined: Boolean(flags.confined) });
  const modules = Array.isArray(flags.module)
    ? flags.module.map((p) => resolve(p))
    : flags.module
      ? [resolve(flags.module)]
      : [];

  const report = await verifyDevice(loaded, {
    entryLabel: entry,
    seed: flags.seed !== undefined ? Number(flags.seed) : DEFAULT_SEED,
    trials: flags.trials !== undefined ? Number(flags.trials) : DEFAULT_TRIALS,
    replay: flags.replay,
    budgetPct: flags['budget-pct'] !== undefined ? Number(flags['budget-pct']) : DEFAULT_BUDGET_PCT,
    sampleRate: flags.rate !== undefined ? Number(flags.rate) : DEFAULT_RATE,
    seconds: flags.seconds !== undefined ? Number(flags.seconds) : 1.6,
    maxPresets:
      flags['max-presets'] !== undefined ? Number(flags['max-presets']) : DEFAULT_MAX_PRESETS,
    allowSilent: Boolean(flags['allow-silent']),
    modules,
  });

  if (flags.json) {
    console.log(JSON.stringify(report, null, 2));
  } else {
    const icon = report.ok ? 'PASS' : 'FAIL';
    console.log(
      `manifold verify [${icon}] ${report.device} (${report.kind}, seed=${report.seed}, trials=${report.trials})`,
    );
    for (const c of report.checks) {
      const mark = c.ok ? '✓' : '✗';
      if (c.id === 'presets') {
        console.log(`  ${mark} presets: ${c.checked - c.failed}/${c.checked} passed`);
      } else if (c.id === 'fuzz') {
        console.log(`  ${mark} fuzz: ${c.passed}/${c.trials} trials passed (seed=${c.seed})`);
      } else if (c.id === 'cpu') {
        console.log(
          `  ${mark} cpu: idle ${c.idleCpuPct.toFixed(1)}% · active ${c.activeCpuPct.toFixed(1)}% (budget ${c.budgetPct}%)`,
        );
      } else {
        console.log(`  ${mark} ${c.id}`);
      }
    }
    if (report.diagnostics.length > 0) {
      console.log('Diagnostics:');
      for (const d of report.diagnostics) {
        console.log(`  [${d.severity.toUpperCase()}] ${d.code}: ${d.message}`);
        if (d.replayCommand) console.log(`    replay: ${d.replayCommand}`);
      }
    }
  }
  return report.ok ? 0 : 1;
}
