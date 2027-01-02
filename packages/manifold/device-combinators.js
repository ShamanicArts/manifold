import { PORT_CATALOG } from './catalog.generated.js';
import {
  attenuverterBias,
  controlValue,
  cvFeedback,
  cvMath,
  feedbackReturn,
  feedbackSend,
  gain,
  linearBlend,
  mixer,
  sum2,
  voiceAllocator,
} from './primitives.js';
import { resolveParameterValue } from './graph-workspace.js';
import {
  audio,
  autoKey,
  devices,
  fail,
  formatDidYouMean,
  midi,
  named,
  ownerOf,
  reference,
  references,
  suggestClosest,
} from './device-ports.js';
import { lowerDevice } from './device-lowering.js';
import { parseModRouteOptions } from './device-modulation.js';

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
export function declarePreset(device, state, name, values, options = {}) {
  if (typeof name !== 'string' || !name.trim() || name !== name.trim())
    fail('Give the preset a non-empty name');
  if (state.presets.some((preset) => preset.name === name)) fail(`Duplicate preset name: ${name}`);
  if (!values || typeof values !== 'object' || Array.isArray(values))
    fail(`Preset "${name}" expects { controlName: value }`);
  let rawModRoutes = options?.modRoutes;
  const resolved = {};
  const knownControlNames = [...state.controls.keys()];
  for (const [key, raw] of Object.entries(values)) {
    if (key === 'modRoutes' && !state.controls.has('modRoutes')) {
      rawModRoutes = raw;
      continue;
    }
    const found = resolveControlValue(device, state, key);
    if (!found) {
      const suggestions = suggestClosest(key, knownControlNames);
      fail(
        `Preset "${name}" references unknown control "${key}".${formatDidYouMean(suggestions)} Declare controls before presets.`,
        { suggestions, available: knownControlNames },
      );
    }
    const { path, control } = found;
    const number = resolveParameterValue(control, raw, `Preset "${name}" control "${key}"`);
    if (!Number.isFinite(number) || number < control.min || number > control.max)
      fail(
        `Preset "${name}" value ${raw} for "${key}" must be within [${control.min}, ${control.max}]`,
      );
    if (control.discrete && !Number.isInteger(number))
      fail(`Preset "${name}" value ${raw} for discrete control "${key}" must be an integer`);
    if (Array.isArray(control.choiceValues) && !control.choiceValues.includes(number))
      fail(
        `Preset "${name}" value ${raw} for "${key}" must be one of [${control.choiceValues.join(', ')}]${Array.isArray(control.choices) ? ` (${control.choices.map((c) => JSON.stringify(c)).join(', ')})` : ''}`,
      );
    resolved[path] = number;
  }
  let modRoutes;
  if (rawModRoutes !== undefined) {
    if (!Array.isArray(rawModRoutes))
      fail(`Preset "${name}" modRoutes must be an array of { src, dst, amount, ... }`);
    modRoutes = Object.freeze(
      rawModRoutes.map((route, idx) => {
        if (!route || typeof route !== 'object' || Array.isArray(route)) {
          fail(`Preset "${name}" modRoutes[${idx}] must be an object`);
        }
        const { src, dst, ...rest } = route;
        return Object.freeze(
          parseModRouteOptions(src, dst, rest, `Preset "${name}" modRoutes[${idx}]`),
        );
      }),
    );
  }
  state.presets.push(
    Object.freeze({
      name,
      values: Object.freeze(resolved),
      ...(modRoutes !== undefined ? { modRoutes } : {}),
    }),
  );
  return device;
}

/** Mix 2 or more audio stages through a configured mixer node. Optional key. */
export function addMix(device, state, keyOrStages, stagesOrOpts, maybeOpts = {}) {
  const hasKey = typeof keyOrStages === 'string';
  const key = hasKey ? named(keyOrStages) : autoKey(state, 'mix');
  const stages = hasKey ? stagesOrOpts : keyOrStages;
  const options = hasKey ? maybeOpts : (stagesOrOpts ?? {});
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

/** Parallel dry/wet blend around one or more wet stages. Optional key. */
export function addWetDry(device, state, keyOrSource, sourceOrWet, wetOrOpts, maybeOpts = {}) {
  const hasKey = typeof keyOrSource === 'string';
  const key = hasKey ? named(keyOrSource) : autoKey(state, 'wet-dry');
  const source = hasKey ? sourceOrWet : keyOrSource;
  const wetStages = hasKey ? wetOrOpts : sourceOrWet;
  const options = hasKey ? maybeOpts : (wetOrOpts ?? {});
  const chainStages = Array.isArray(wetStages) ? wetStages : [wetStages];
  if (!chainStages.length) fail('wetDry expects at least one wet stage');
  const blend = device.add(key, linearBlend, { mix: options.mix ?? 0.5 });
  device.connect(source, blend.inputs.a);
  device.chain(source, ...chainStages, blend.inputs.b);
  return blend;
}

/**
 * DAG-safe sample-accurate audio feedback loop around an arbitrary inner FX
 * subgraph. Lowers purely to `feedbackReturn` -> `gain` -> `sum2` -> `inner`
 * -> `feedbackSend` + `linearBlend` (block-size invariant, zero audio-thread JS).
 */
export function addFeedbackLoop(
  device,
  state,
  keyOrSource,
  sourceOrOpts,
  optsOrBuilder,
  maybeBuilder,
) {
  const hasKey = typeof keyOrSource === 'string';
  const key = hasKey ? named(keyOrSource) : autoKey(state, 'fb-loop');
  const source = hasKey ? sourceOrOpts : keyOrSource;
  let options = {};
  let buildInner = null;
  if (hasKey) {
    if (typeof optsOrBuilder === 'function') {
      buildInner = optsOrBuilder;
    } else {
      options = optsOrBuilder ?? {};
      buildInner = maybeBuilder ?? null;
    }
  } else if (typeof sourceOrOpts === 'function') {
    buildInner = sourceOrOpts;
  } else {
    options = sourceOrOpts ?? {};
    buildInner = optsOrBuilder ?? null;
  }
  if (buildInner !== null && typeof buildInner !== 'function') {
    fail('feedbackLoop inner builder must be a function (loopIn, device) => stage');
  }
  const busId = options.busId ?? (state.nextFeedbackBusId = (state.nextFeedbackBusId ?? 0) + 1) - 1;
  const delayMs = options.delayMs ?? 250;
  const delayRightMs = options.delayRightMs ?? 0;
  const maxDelayMs = options.maxDelayMs ?? Math.max(2000, Math.max(delayMs, delayRightMs) + 50);
  const feedback = options.feedback ?? 0.5;
  const cross = options.cross ?? 0.0;
  const drive = options.drive ?? 0.0;
  const freeze = options.freeze ?? 0;
  const dcBlock = options.dcBlock ?? 1;
  const mix = options.mix ?? 0.5;

  const ret = device.add(`${key}_ret`, feedbackReturn, {
    config: { busId, maxDelayMs },
    delayMs,
    delayRightMs,
    cross,
    gain: 1,
  });
  const fbGain = device.add(`${key}_fb`, gain, { level: feedback });
  const sum = device.add(`${key}_sum`, sum2);
  const send = device.add(`${key}_send`, feedbackSend, {
    config: { busId, maxDelayMs },
    gain: 1,
    drive,
    freeze,
    dcBlock,
  });
  const blend = device.add(`${key}_mix`, linearBlend, { mix });

  device.connect(source, sum.inputs.a);
  device.connect(ret, fbGain);
  device.connect(fbGain, sum.inputs.b);

  const innerOut = buildInner ? buildInner(sum, device) : sum;
  if (!innerOut) {
    fail(`feedbackLoop "${key}" builder must return an audio stage or output port`);
  }
  device.connect(innerOut, send);
  device.connect(source, blend.inputs.a);
  device.connect(ret, blend.inputs.b);

  return Object.freeze({
    busId,
    output: blend.outputs.out,
    wet: ret.outputs.out,
    send,
    ret,
    fbGain,
    sum,
    blend,
    parameters: Object.freeze({
      delayMs: ret.parameters.delayMs,
      delayRightMs: ret.parameters.delayRightMs,
      cross: ret.parameters.cross,
      feedback: fbGain.parameters.level,
      drive: send.parameters.drive,
      freeze: send.parameters.freeze,
      dcBlock: send.parameters.dcBlock,
      mix: blend.parameters.mix,
    }),
  });
}

/** Scale and bias a control signal into a modulation input. Optional key. */
export function resolveModulationPort(device, targetPort) {
  const ref = references.get(targetPort);
  if (!ref || ref.direction) return targetPort;
  // Allow modulating a processor parameter ref (`filt.parameters.cutoff`) or
  // a nested Device / poly() control ref (`inst.controls.cutoff`) directly!
  const raw = ownerOf(targetPort, device);
  const target = raw.target ?? raw;
  if (!target?.parameter || !target?.node) return targetPort;
  if (target.node.instance) {
    const inputPort = target.node.instance.inputs[target.parameter];
    if (!inputPort) {
      fail(`Parameter ${target.node.key}.${target.parameter} has no modulation input port`);
    }
    return inputPort;
  }
  if (target.node.device) {
    let curNode = target.node;
    let curParam = target.parameter;
    while (curNode.device) {
      const childState = devices.get(curNode.device);
      const childEntry = childState?.controls.get(curParam);
      if (!childEntry) {
        fail(`Control ${curNode.key}.${curParam} does not exist on nested Device`);
      }
      curNode = childEntry.target.node;
      curParam = childEntry.target.parameter;
    }
    if (!curNode?.instance?.inputs?.[curParam]) {
      fail(
        `Control ${target.node.key}.${target.parameter} has no underlying modulation input port`,
      );
    }
    return reference(
      { owner: device, direction: 'inputs', signal: 'control', controlTarget: target },
      { name: `${target.node.key}.${target.parameter}`, signal: 'control' },
    );
  }
  return targetPort;
}

export function addModulate(
  device,
  state,
  keyOrSource,
  sourceOrTarget,
  targetOrOpts,
  maybeOpts = {},
) {
  const hasKey = typeof keyOrSource === 'string';
  const key = hasKey ? named(keyOrSource) : autoKey(state, 'mod');
  const sourcePort = hasKey ? sourceOrTarget : keyOrSource;
  const rawTarget = hasKey ? targetOrOpts : sourceOrTarget;
  const targetPort = resolveModulationPort(device, rawTarget);
  const options = hasKey ? maybeOpts : (targetOrOpts ?? {});
  const amount = options.amount ?? 1;
  const bias = options.bias ?? 0;
  // Normalized [-1..1] modulation stays on compact attenuverterBias; engineering-unit
  // scaling (Hz, semitones, ms, dB) lowers cleanly through unbounded cvMath nodes.
  if (Math.abs(amount) <= 1 && Math.abs(bias) <= 1) {
    const shaper = device.add(key, attenuverterBias, { amount, bias });
    device.connect(sourcePort, shaper.inputs.cv);
    device.connect(shaper.outputs.out, targetPort);
    return shaper;
  }
  const mul = device.add(`${key}_scale`, cvMath, {
    operation: 'Multiply',
    constant: amount,
  });
  const add = device.add(`${key}_bias`, cvMath, {
    operation: 'Add',
    constant: bias,
  });
  device.connect(sourcePort, mul.inputs.a);
  device.connect(mul.outputs.out, add.inputs.a);
  device.connect(add.outputs.out, targetPort);
  return Object.freeze({
    key,
    inputs: mul.inputs,
    outputs: add.outputs,
    parameters: Object.freeze({
      amount: mul.parameters.constant,
      bias: add.parameters.constant,
    }),
  });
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

  function resolveMacroTarget(paramRef, index) {
    const raw = ownerOf(paramRef, device);
    const target = raw.target ?? raw;
    if (!target.parameter || !target.node) {
      fail(
        `Macro "${key}" target ${index} must be a processor parameter or Device control in this device`,
      );
    }
    if (target.node.instance) {
      const inputPort = target.node.instance.inputs[target.parameter];
      if (!inputPort)
        fail(`Parameter ${target.node.key}.${target.parameter} has no modulation input port`);
      return {
        label: `${target.node.key}.${target.parameter}`,
        inputPort,
        bounds: paramRef,
      };
    }
    if (target.node.device) {
      // Nested Device or poly() ganged control — walk child controls to verify leaf has a modulation port.
      let curNode = target.node;
      let curParam = target.parameter;
      while (curNode.device) {
        const childState = devices.get(curNode.device);
        const childEntry = childState?.controls.get(curParam);
        if (!childEntry) {
          fail(`Macro "${key}" target ${curNode.key}.${curParam} does not exist on nested Device`);
        }
        curNode = childEntry.target.node;
        curParam = childEntry.target.parameter;
      }
      if (!curNode?.instance?.inputs?.[curParam]) {
        fail(
          `Control ${target.node.key}.${target.parameter} has no underlying modulation input port`,
        );
      }
      const modPort = reference(
        { owner: device, direction: 'inputs', signal: 'control', controlTarget: target },
        { name: `${target.node.key}.${target.parameter}`, signal: 'control' },
      );
      return {
        label: `${target.node.key}.${target.parameter}`,
        inputPort: modPort,
        bounds: paramRef,
      };
    }
    fail(
      `Macro "${key}" target ${index} must be a processor parameter or Device control in this device`,
    );
  }

  targets.forEach((entry, index) => {
    const [paramRef, rawFrom, rawTo] = Array.isArray(entry)
      ? entry
      : [entry?.target, entry?.from, entry?.to];
    const { label, inputPort, bounds } = resolveMacroTarget(paramRef, index);
    const from = resolveParameterValue(bounds, rawFrom, `Macro "${key}" target ${index} from`);
    const to = resolveParameterValue(bounds, rawTo, `Macro "${key}" target ${index} to`);
    if (
      (Number.isFinite(bounds.min) && (from < bounds.min || to < bounds.min)) ||
      (Number.isFinite(bounds.max) && (from > bounds.max || to > bounds.max))
    )
      fail(
        `Macro "${key}" target ${label} range [${from}, ${to}] must stay within [${bounds.min}, ${bounds.max}]`,
      );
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
export function addPoly(
  device,
  state,
  createDevice,
  keyOrCount,
  countOrBuilder,
  builderOrOpts,
  maybeOpts = {},
) {
  const hasKey = typeof keyOrCount === 'string';
  const key = hasKey ? named(keyOrCount) : autoKey(state, 'poly');
  const voiceCount = hasKey ? countOrBuilder : keyOrCount;
  const buildVoice = hasKey ? builderOrOpts : countOrBuilder;
  const options = hasKey ? maybeOpts : (builderOrOpts ?? {});
  if (!Number.isInteger(voiceCount) || voiceCount < 1 || voiceCount > 32)
    fail(`poly("${key}") expects an integer voice count from 1 to 32`);
  if (typeof buildVoice !== 'function')
    fail(`poly("${key}") expects a voice builder function (voice, index) => void`);

  const poly = createDevice({
    id: `${state.id}-${key}`,
    name: options.name ?? key,
  });
  const polyState = devices.get(poly);
  polyState.polyVoiceCount = voiceCount;
  poly.input('midi', midi.events);

  let outputNames;
  if (options.outputs === undefined) {
    outputNames = ['audio'];
  } else {
    if (
      !Array.isArray(options.outputs) ||
      options.outputs.length < 1 ||
      options.outputs.length > 16
    ) {
      fail(`poly("${key}") options.outputs expects an array of 1 to 16 output bus names`);
    }
    const seenOutputs = new Set();
    outputNames = options.outputs.map((outName) => {
      const clean = named(outName);
      if (seenOutputs.has(clean)) {
        fail(`poly("${key}") duplicate output bus "${clean}"`);
      }
      seenOutputs.add(clean);
      return clean;
    });
  }
  for (const outName of outputNames) {
    poly.output(outName, audio.stereo);
  }

  const RESERVED_VOICE_INPUTS = new Set([
    'midi',
    'gate',
    'note',
    'pitch',
    'velocity',
    'pressure',
    'slide',
  ]);
  const extraInputs = {};
  const autoConnectInputs = [];
  if (options.inputs !== undefined) {
    const entries = Array.isArray(options.inputs)
      ? options.inputs.map((name) => [name, 'control'])
      : options.inputs && typeof options.inputs === 'object'
        ? Object.entries(options.inputs)
        : fail(
            `poly("${key}") options.inputs expects an array of names or { name: 'control' | port }`,
          );
    for (const [inputName, spec] of entries) {
      named(inputName);
      if (RESERVED_VOICE_INPUTS.has(inputName) || polyState.inputs.has(inputName)) {
        fail(`poly("${key}") external input "${inputName}" collides with a built-in voice input`);
      }
      const isAudioBus =
        !references.has(spec) &&
        spec &&
        typeof spec === 'object' &&
        spec.signal === 'audio' &&
        Number.isInteger(spec.channels) &&
        spec.channels >= 1;
      if (isAudioBus) {
        const boundaryRef = poly.input(inputName, spec);
        extraInputs[inputName] = boundaryRef;
        continue;
      }
      let signal = 'control';
      let audioBusSpec = null;
      if (spec === 'partials') {
        signal = 'partials';
      } else if (spec !== 'control') {
        const refData = references.get(spec);
        if (
          !refData ||
          (refData.signal !== 'control' &&
            refData.signal !== 'audio' &&
            refData.signal !== 'partials') ||
          refData.direction !== 'outputs'
        ) {
          fail(
            `poly("${key}") external input "${inputName}" must be 'control', 'partials', audio.stereo/audio.mono, or a control/audio/partials output port`,
          );
        }
        signal = refData.signal;
        if (signal === 'audio') {
          audioBusSpec =
            refData.channels === 1
              ? audio.mono
              : Number.isInteger(refData.channels) && refData.channels > 2
                ? audio.channels(refData.channels)
                : audio.stereo;
        }
        autoConnectInputs.push([spec, inputName]);
      }
      if (signal === 'audio') {
        const boundaryRef = poly.input(inputName, audioBusSpec);
        extraInputs[inputName] = boundaryRef;
        continue;
      }
      const boundaryRef = reference(
        {
          owner: poly,
          boundary: 'inputs',
          key: inputName,
          direction: 'outputs',
          signal,
        },
        { name: inputName, signal },
      );
      polyState.inputs.set(inputName, boundaryRef);
      extraInputs[inputName] = boundaryRef;
    }
  }

  const alloc = poly.add('allocator', voiceAllocator, {
    config: { voices: voiceCount },
    ...(options.bendRange !== undefined ? { bendRange: options.bendRange } : {}),
    ...(options.mpeMode !== undefined ? { mpeMode: options.mpeMode } : {}),
    ...(options.mpeBendRange !== undefined ? { mpeBendRange: options.mpeBendRange } : {}),
    ...(options.voiceMode !== undefined ? { voiceMode: options.voiceMode } : {}),
    ...(options.glideMs !== undefined ? { glideMs: options.glideMs } : {}),
  });
  poly.connect(poly.inputs.midi, alloc.inputs.midi);

  const defaultGain = Number((1 / Math.sqrt(voiceCount)).toFixed(4));
  const outputBuses = outputNames.map((outName) => {
    const busKey = outName === 'audio' ? 'mix' : `mix_${outName}`;
    const bus = poly.add(busKey, mixer, {
      config: { inputs: voiceCount },
      masterLevel: options.gain ?? defaultGain,
    });
    poly.connect(bus, poly.outputs[outName]);
    return [outName, bus];
  });

  const voiceControls = new Map();

  for (let i = 1; i <= voiceCount; i++) {
    const prefix = `v${i}_`;
    let levelWired = false;
    const voiceOutputs = {};
    for (const [outName, bus] of outputBuses) {
      voiceOutputs[outName] = bus.inputs[`in-${i}`];
    }
    const voice = Object.freeze({
      index: i - 1,
      number: i,
      voices: voiceCount,
      inputs: Object.freeze({
        ...extraInputs,
        gate: alloc.outputs[`gate-${i}`],
        note: alloc.outputs[`note-${i}`],
        pitch: alloc.outputs[`pitch-${i}`],
        velocity: alloc.outputs[`velocity-${i}`],
        pressure: alloc.outputs[`pressure-${i}`],
        slide: alloc.outputs[`slide-${i}`],
      }),
      outputs: Object.freeze(voiceOutputs),
      add: (nameOrDef, defOrOpts, opts) => {
        if (typeof nameOrDef === 'string') {
          return poly.add(`${prefix}${named(nameOrDef)}`, defOrOpts, opts);
        }
        const base = nameOrDef?.type ?? devices.get(nameOrDef)?.id ?? 'node';
        return poly.add(autoKey(polyState, `${prefix}${base}`), nameOrDef, defOrOpts);
      },
      connect: (from, to) => poly.connect(from, to),
      chain: (...stages) => poly.chain(...stages),
      mix: (nameOrStages, stagesOrOpts, opts) =>
        typeof nameOrStages === 'string'
          ? poly.mix(`${prefix}${named(nameOrStages)}`, stagesOrOpts, opts)
          : poly.mix(autoKey(polyState, `${prefix}mix`), nameOrStages, stagesOrOpts),
      wetDry: (nameOrSrc, srcOrWet, wetOrOpts, opts) =>
        typeof nameOrSrc === 'string'
          ? poly.wetDry(`${prefix}${named(nameOrSrc)}`, srcOrWet, wetOrOpts, opts)
          : poly.wetDry(autoKey(polyState, `${prefix}wet-dry`), nameOrSrc, srcOrWet, wetOrOpts),
      modulate: (nameOrSrc, srcOrDst, dstOrOpts, opts) =>
        typeof nameOrSrc === 'string'
          ? poly.modulate(`${prefix}${named(nameOrSrc)}`, srcOrDst, dstOrOpts, opts)
          : poly.modulate(autoKey(polyState, `${prefix}mod`), nameOrSrc, srcOrDst, dstOrOpts),
      modSource(srcName, outputPort, srcOpts = {}) {
        named(srcName);
        const ref = references.get(outputPort);
        if (!ref || ref.owner !== poly) {
          fail(`poly("${key}") voice.modSource("${srcName}") outputPort must belong to this voice`);
        }
        let port = outputPort;
        if (ref.direction !== 'outputs' && ref.node && ref.parameter === undefined && !ref.target) {
          const outs = Object.values(outputPort.outputs ?? {});
          const ctrlOuts = outs.filter((p) => p.signal === 'control');
          port = ctrlOuts.length === 1 ? ctrlOuts[0] : outs.length === 1 ? outs[0] : null;
        }
        if (!port || references.get(port)?.direction !== 'outputs') {
          fail(`poly("${key}") voice.modSource("${srcName}") expects an output port`);
        }
        let entry = polyState.polyModSources.get(srcName);
        if (!entry) {
          const colour = srcOpts.colour ?? srcOpts.color ?? undefined;
          entry = {
            key: srcName,
            label: srcOpts.label ?? srcName,
            bipolar: Boolean(srcOpts.bipolar),
            reduction: srcOpts.reduction ?? 'maxAbs',
            ...(colour !== undefined ? { colour } : {}),
            lanes: [],
          };
          polyState.polyModSources.set(srcName, entry);
        }
        entry.lanes.push({ voiceIndex: i - 1, outputPort: port });
        return Object.freeze({ key: `${srcName}#${i}`, voiceKey: srcName, voiceIndex: i - 1 });
      },
      modRoute(src, dst, routeOpts = {}) {
        const srcKey =
          typeof src === 'string'
            ? polyState.polyModSources.has(src)
              ? `${src}#${i}`
              : src
            : src?.key;
        return poly.modRoute(srcKey, dst, routeOpts);
      },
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
    const ctrlEntry = polyState.controls.get(ctrlName);
    if (ctrlEntry) {
      ctrlEntry.polyTargets = entries.map((entry) => ({
        voiceIndex: entry.voiceIndex,
        node: entry.target.node,
        parameter: entry.target.parameter,
      }));
    }
    for (const entry of entries) {
      const inputPort = entry.target.node.instance.inputs[entry.target.parameter];
      if (!inputPort)
        fail(
          `Voice parameter ${entry.target.node.key}.${entry.target.parameter} has no modulation input`,
        );
      poly.connect(cv.outputs.out, inputPort);
    }
  }

  if (options.voiceMode !== undefined && !voiceControls.has('voiceMode')) {
    poly.control('voiceMode', alloc.parameters.voiceMode, { label: 'Voice Mode' });
  }
  if (options.glideMs !== undefined && !voiceControls.has('glideMs')) {
    poly.control('glideMs', alloc.parameters.glideMs, { label: 'Glide' });
  }

  const instance = device.add(key, poly);
  for (const [srcPort, inputName] of autoConnectInputs) {
    device.connect(srcPort, instance.inputs[inputName]);
  }
  return instance;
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
  const nodesById = new Map(project.signal.nodes.map((node) => [node.id, node]));
  const drivenParams = new Set();
  for (const edge of project.signal.connections) {
    connectedIds.add(edge.from);
    connectedIds.add(edge.to);
    const targetNode = nodesById.get(edge.to);
    if (!targetNode) continue;
    const spec = targetNode.customSpec ?? PORT_CATALOG[targetNode.type];
    const port = spec?.inputs?.[edge.inputPort];
    if (port && port.parameter !== undefined) {
      drivenParams.add(`${edge.to}:${port.parameter}`);
    }
  }
  for (const src of project.modulation?.sources ?? []) {
    for (const lane of src.lanes ?? []) {
      connectedIds.add(lane.nodeId);
    }
  }
  const instanceById = new Map((project.instances ?? []).map((i) => [i.nodeId, i.path]));
  for (const node of project.signal.nodes) {
    if (
      node.type === 'input.raw' ||
      node.type === 'midi-input' ||
      node.type === 'midi-output' ||
      node.type === 'output'
    )
      continue;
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
    } else if (drivenParams.has(`${ep.nodeId}:${ep.id}`)) {
      warnings.push({
        code: 'control-overridden-by-wire',
        path: ep.path,
        nodeId: ep.nodeId,
        parameterId: ep.id,
        message: `Control ${ep.path} targets a parameter already driven by a control wire or macro (static/preset writes to ${ep.path} will be overridden)`,
      });
    }
  }

  // Surface 256-slot concrete modulation-route budget pressure early (poly() multiplies per-voice routes).
  const MAX_SLOTS = 256;
  const PRESSURE_THRESHOLD = 192;
  const concreteRoutes = project.modulation?.routes?.length ?? 0;
  if (concreteRoutes > MAX_SLOTS) {
    warnings.push({
      code: 'mod-route-budget-exceeded',
      used: concreteRoutes,
      limit: MAX_SLOTS,
      headroom: 0,
      message: `Device lowers to ${concreteRoutes} concrete modulation route slots, exceeding the ${MAX_SLOTS}-slot runtime table limit`,
    });
  } else if (concreteRoutes >= PRESSURE_THRESHOLD) {
    const headroom = MAX_SLOTS - concreteRoutes;
    warnings.push({
      code: 'mod-route-budget-pressure',
      used: concreteRoutes,
      limit: MAX_SLOTS,
      headroom,
      message: `Device uses ${concreteRoutes}/${MAX_SLOTS} concrete modulation route slots (${headroom} remaining for live/preset/MorphBank routes)`,
    });
  }

  return Object.freeze({
    valid: true,
    warnings: Object.freeze(warnings),
  });
}
