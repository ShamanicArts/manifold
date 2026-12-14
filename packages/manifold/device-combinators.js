import {
  attenuverterBias,
  controlValue,
  cvFeedback,
  cvMath,
  linearBlend,
  mixer,
  voiceAllocator,
} from './primitives.js';
import { resolveParameterValue } from './graph-workspace.js';
import { audio, devices, fail, midi, named, ownerOf, references } from './device-ports.js';
import { lowerDevice } from './device-lowering.js';

// High-level authoring combinators on Device: every one lowers purely to flat
// graph primitives and endpoints — zero audio-thread JS and zero host magic.

function resolveControlValue(device, state, keyOrPath) {
  const name = keyOrPath.startsWith('/') ? keyOrPath.slice(1) : keyOrPath;
  const direct = state.controls.get(name);
  if (direct) return { path: direct.control.path, control: direct.control };
  // Walk nested Devices for paths like 'space/fxMix'.
  const parts = name.split('/');
  if (parts.length >= 2) {
    let curState = state;
    let prefix = '';
    for (let i = 0; i < parts.length - 1; i++) {
      const node = curState.nodes.get(parts[i]);
      if (!node?.device) return null;
      prefix += `/${parts[i]}`;
      curState = devices.get(node.device);
    }
    const leaf = curState.controls.get(parts.at(-1));
    if (leaf) return { path: `${prefix}/${parts.at(-1)}`, control: leaf.control };
  }
  return null;
}

/** Batch-expose controls, optionally under a shared group heading. */
export function exposeControls(device, mapOrGroup, maybeMap) {
  const group = typeof mapOrGroup === 'string' ? mapOrGroup : undefined;
  const map = group ? maybeMap : mapOrGroup;
  if (!map || typeof map !== 'object' || Array.isArray(map))
    fail('expose expects { name: paramRef } or expose(group, { name: paramRef })');
  const exposed = {};
  for (const [key, entry] of Object.entries(map)) {
    const [parameter, options = {}] = Array.isArray(entry) ? entry : [entry, {}];
    if (!options || typeof options !== 'object' || Array.isArray(options))
      fail(`expose entry "${key}" options must be an object`);
    const merged = group && options.group === undefined ? { ...options, group } : options;
    exposed[key] = device.control(key, parameter, merged);
  }
  return Object.freeze(exposed);
}

/** Declare a validated factory preset stored in Device.presets and project.json. */
export function declarePreset(device, state, name, values) {
  if (typeof name !== 'string' || !name.trim() || name !== name.trim())
    fail('Give the preset a non-empty name');
  if (state.presets.some((preset) => preset.name === name)) fail(`Duplicate preset name: ${name}`);
  if (!values || typeof values !== 'object' || Array.isArray(values))
    fail(`Preset "${name}" expects { controlName: value }`);
  const resolved = {};
  for (const [key, raw] of Object.entries(values)) {
    const found = resolveControlValue(device, state, key);
    if (!found)
      fail(
        `Preset "${name}" references unknown control "${key}". Declare controls before presets.`,
      );
    const { path, control } = found;
    const number = resolveParameterValue(control, raw, `Preset "${name}" control "${key}"`);
    if (!Number.isFinite(number) || number < control.min || number > control.max)
      fail(
        `Preset "${name}" value ${raw} for "${key}" must be within [${control.min}, ${control.max}]`,
      );
    resolved[path] = number;
  }
  state.presets.push(Object.freeze({ name, values: Object.freeze(resolved) }));
  return device;
}

/** Mix 2 or more audio stages through a configured mixer node. */
export function addMix(device, key, stages, options = {}) {
  named(key);
  if (!Array.isArray(stages) || stages.length < 2)
    fail('mix expects an array of at least two stages');
  const initial = {};
  if (options.masterLevel !== undefined) initial.masterLevel = options.masterLevel;
  const parsed = stages.map((entry, index) => {
    const slot = index + 1;
    if (Array.isArray(entry)) {
      const [stage, gain = 1, pan = 0] = entry;
      initial[`input${slot}Gain`] = gain;
      initial[`input${slot}Pan`] = pan;
      return stage;
    }
    if (entry && typeof entry === 'object' && 'stage' in entry && !references.has(entry)) {
      if (entry.gain !== undefined) initial[`input${slot}Gain`] = entry.gain;
      if (entry.pan !== undefined) initial[`input${slot}Pan`] = entry.pan;
      return entry.stage;
    }
    return entry;
  });
  const bus = device.add(key, mixer, { config: { inputs: parsed.length }, ...initial });
  parsed.forEach((stage, index) => {
    device.connect(stage, bus.inputs[`in-${index + 1}`]);
  });
  return bus;
}

/** Parallel dry/wet blend around one or more wet stages. */
export function addWetDry(device, key, source, wetStages, options = {}) {
  named(key);
  const chainStages = Array.isArray(wetStages) ? wetStages : [wetStages];
  if (!chainStages.length) fail('wetDry expects at least one wet stage');
  const blend = device.add(key, linearBlend, { mix: options.mix ?? 0.5 });
  device.connect(source, blend.inputs.a);
  device.chain(source, ...chainStages, blend.inputs.b);
  return blend;
}

/** Scale and bias a control signal into a modulation input. */
export function addModulate(device, key, sourcePort, targetPort, options = {}) {
  named(key);
  const shaper = device.add(key, attenuverterBias, {
    amount: options.amount ?? 1,
    bias: options.bias ?? 0,
  });
  device.connect(sourcePort, shaper.inputs.cv);
  device.connect(shaper.outputs.out, targetPort);
  return shaper;
}

/**
 * Multi-target macro control lowering purely to controlValue + cvMath +
 * block-rate parameter modulation inputs. Works identically in Wasm, headless,
 * CLAP and VST3 with zero audio-thread JS.
 */
export function declareMacro(device, state, key, targets, options = {}) {
  named(key);
  if (!Array.isArray(targets) || !targets.length)
    fail(`Macro "${key}" expects at least one [parameter, from, to] target`);
  const min = options.min ?? 0;
  const max = options.max ?? 1;
  const def = options.default ?? min;
  if (!Number.isFinite(min) || !Number.isFinite(max) || min >= max)
    fail(`Macro "${key}" requires finite min < max`);
  if (!Number.isFinite(def) || def < min || def > max)
    fail(`Macro "${key}" default ${def} must be within [${min}, ${max}]`);

  const macroNode = device.add(`__macro_${key}`, controlValue, { value: def });
  const control = device.control(key, macroNode.parameters.value, {
    label: options.label ?? key,
    min,
    max,
    default: def,
    ...(options.unit !== undefined ? { unit: options.unit } : {}),
    ...(options.group !== undefined ? { group: options.group } : {}),
    ...(options.style !== undefined ? { style: options.style } : {}),
    ...(options.scale !== undefined ? { scale: options.scale } : {}),
  });

  targets.forEach((entry, index) => {
    const [paramRef, rawFrom, rawTo] = Array.isArray(entry)
      ? entry
      : [entry?.target, entry?.from, entry?.to];
    const target = ownerOf(paramRef, device);
    if (!target.parameter || !target.node?.instance)
      fail(`Macro "${key}" target ${index} must be a processor parameter in this device`);
    const from = resolveParameterValue(paramRef, rawFrom, `Macro "${key}" target ${index} from`);
    const to = resolveParameterValue(paramRef, rawTo, `Macro "${key}" target ${index} to`);
    if (
      (Number.isFinite(paramRef.min) && (from < paramRef.min || to < paramRef.min)) ||
      (Number.isFinite(paramRef.max) && (from > paramRef.max || to > paramRef.max))
    )
      fail(
        `Macro "${key}" target ${target.node.key}.${target.parameter} range [${from}, ${to}] must stay within [${paramRef.min}, ${paramRef.max}]`,
      );
    const inputPort = target.node.instance.inputs[target.parameter];
    if (!inputPort)
      fail(`Parameter ${target.node.key}.${target.parameter} has no modulation input port`);
    if (from === min && to === max) {
      device.connect(macroNode.outputs.out, inputPort);
      return;
    }
    const span = (to - from) / (max - min);
    const offset = from - min * span;
    let signal = macroNode.outputs.out;
    if (Math.abs(span - 1) > 1e-12) {
      const mul = device.add(`__macro_${key}_m${index}`, cvMath, {
        operation: 'Multiply',
        constant: span,
      });
      device.connect(signal, mul.inputs.a);
      signal = mul.outputs.out;
    }
    if (Math.abs(offset) > 1e-12) {
      const add = device.add(`__macro_${key}_a${index}`, cvMath, {
        operation: 'Add',
        constant: offset,
      });
      device.connect(signal, add.inputs.a);
      signal = add.outputs.out;
    }
    device.connect(signal, inputPort);
  });

  return control;
}

/**
 * Stamp out an N-voice polyphonic sub-device driven by voiceAllocator and
 * summed through a mixer, ganging every voice-declared control into one
 * lock-free controlValue fan-out.
 */
export function addPoly(device, state, createDevice, key, voiceCount, buildVoice, options = {}) {
  named(key);
  if (!Number.isInteger(voiceCount) || voiceCount < 1 || voiceCount > 32)
    fail(`poly("${key}") expects an integer voice count from 1 to 32`);
  if (typeof buildVoice !== 'function')
    fail(`poly("${key}") expects a voice builder function (voice, index) => void`);

  const poly = createDevice({
    id: `${state.id}-${key}`,
    name: options.name ?? key,
  });
  poly.input('midi', midi.events);
  poly.output('audio', audio.stereo);

  const alloc = poly.add('allocator', voiceAllocator, {
    config: { voices: voiceCount },
    ...(options.bendRange !== undefined ? { bendRange: options.bendRange } : {}),
  });
  poly.connect(poly.inputs.midi, alloc.inputs.midi);

  const defaultGain = Number((1 / Math.sqrt(voiceCount)).toFixed(4));
  const bus = poly.add('mix', mixer, {
    config: { inputs: voiceCount },
    masterLevel: options.gain ?? defaultGain,
  });
  poly.connect(bus, poly.outputs.audio);

  const voiceControls = new Map();

  for (let i = 1; i <= voiceCount; i++) {
    const prefix = `v${i}_`;
    let levelWired = false;
    const voice = Object.freeze({
      index: i - 1,
      number: i,
      voices: voiceCount,
      inputs: Object.freeze({
        gate: alloc.outputs[`gate-${i}`],
        note: alloc.outputs[`note-${i}`],
        pitch: alloc.outputs[`pitch-${i}`],
        velocity: alloc.outputs[`velocity-${i}`],
      }),
      outputs: Object.freeze({
        audio: bus.inputs[`in-${i}`],
      }),
      add: (name, def, opts) => poly.add(`${prefix}${named(name)}`, def, opts),
      connect: (from, to) => poly.connect(from, to),
      chain: (...stages) => poly.chain(...stages),
      mix: (name, stages, opts) => poly.mix(`${prefix}${named(name)}`, stages, opts),
      wetDry: (name, src, wet, opts) => poly.wetDry(`${prefix}${named(name)}`, src, wet, opts),
      modulate: (name, src, dst, opts) => poly.modulate(`${prefix}${named(name)}`, src, dst, opts),
      level(envLevelPort) {
        if (levelWired) fail(`poly("${key}") voice ${i} level feedback already wired`);
        levelWired = true;
        const fb = poly.add(`${prefix}fb`, cvFeedback);
        poly.connect(envLevelPort, fb.inputs.cv);
        poly.connect(fb.outputs.out, alloc.inputs[`level-${i}`]);
        return fb;
      },
      control(ctrlName, paramRef, opts = {}) {
        named(ctrlName);
        const target = ownerOf(paramRef, poly);
        if (!target.parameter || !target.node?.instance)
          fail(`poly("${key}") control "${ctrlName}" must target a processor parameter`);
        const list = voiceControls.get(ctrlName) ?? [];
        list.push({ voiceIndex: i - 1, paramRef, target, opts });
        voiceControls.set(ctrlName, list);
        return paramRef;
      },
      expose(mapOrGroup, maybeMap) {
        const group = typeof mapOrGroup === 'string' ? mapOrGroup : undefined;
        const map = group ? maybeMap : mapOrGroup;
        if (!map || typeof map !== 'object' || Array.isArray(map))
          fail(
            'voice.expose expects { name: paramRef } or voice.expose(group, { name: paramRef })',
          );
        const out = {};
        for (const [ctrlName, entry] of Object.entries(map)) {
          const [paramRef, opts = {}] = Array.isArray(entry) ? entry : [entry, {}];
          const merged = group && opts.group === undefined ? { ...opts, group } : opts;
          out[ctrlName] = voice.control(ctrlName, paramRef, merged);
        }
        return Object.freeze(out);
      },
    });
    buildVoice(voice, i - 1);
  }

  for (const [ctrlName, entries] of voiceControls.entries()) {
    const first = entries[0];
    const p = first.paramRef;
    const opts = first.opts ?? {};
    const initialVal = Object.hasOwn(first.target.node.values, first.target.parameter)
      ? first.target.node.values[first.target.parameter]
      : p.default;
    const def =
      opts.default !== undefined ? resolveParameterValue(p, opts.default, ctrlName) : initialVal;
    const cv = poly.add(`__poly_${ctrlName}`, controlValue, { value: def });
    // Carry the underlying parameter's range, unit and discrete choices onto the ganged control.
    const cvData = references.get(cv.parameters.value);
    if (cvData) {
      cvData.polyMeta = {
        label: p.label ?? p.name,
        min: p.min,
        max: p.max,
        default: initialVal,
        ...(p.unit ? { unit: p.unit } : {}),
        discrete: Boolean(p.discrete),
        ...(p.choices ? { choices: p.choices, choiceValues: p.choiceValues } : {}),
      };
    }
    poly.control(ctrlName, cv.parameters.value, opts);
    for (const entry of entries) {
      const inputPort = entry.target.node.instance.inputs[entry.target.parameter];
      if (!inputPort)
        fail(
          `Voice parameter ${entry.target.node.key}.${entry.target.parameter} has no modulation input`,
        );
      poly.connect(cv.outputs.out, inputPort);
    }
  }

  return device.add(key, poly);
}

/** Validate a Device structurally and surface silent issues (disconnected nodes/controls). */
export function validateDevice(device) {
  let lowered;
  try {
    lowered = lowerDevice(device);
  } catch (error) {
    return Object.freeze({
      valid: false,
      error: error?.message ?? String(error),
      warnings: Object.freeze([]),
    });
  }
  const { project } = lowered;
  const warnings = [];
  const connectedIds = new Set();
  for (const edge of project.signal.connections) {
    connectedIds.add(edge.from);
    connectedIds.add(edge.to);
  }
  const instanceById = new Map((project.instances ?? []).map((i) => [i.nodeId, i.path]));
  for (const node of project.signal.nodes) {
    if (node.type === 'input.raw' || node.type === 'midi-input' || node.type === 'output') continue;
    if (!connectedIds.has(node.id)) {
      warnings.push({
        code: 'disconnected-node',
        nodeId: node.id,
        type: node.type,
        path: instanceById.get(node.id) ?? null,
        message: `Node #${node.id} (${node.type}) is not connected to any signal path`,
      });
    }
  }
  for (const ep of project.endpoints ?? []) {
    if (!connectedIds.has(ep.nodeId)) {
      warnings.push({
        code: 'disconnected-control',
        path: ep.path,
        nodeId: ep.nodeId,
        message: `Control ${ep.path} targets disconnected node #${ep.nodeId}`,
      });
    }
  }
  return Object.freeze({
    valid: true,
    warnings: Object.freeze(warnings),
  });
}
