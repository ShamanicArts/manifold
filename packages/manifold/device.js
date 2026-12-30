// @ts-self-types="./device.d.ts"
import { audioTap, svf, oscillator } from './primitives.js';
import {
  CHAINABLE,
  audio,
  audioReference,
  autoKey,
  devices,
  fail,
  isPrimary,
  midi,
  named,
  ownerOf,
  portLabel,
  reference,
  references,
  lanesOf,
} from './device-ports.js';
import { addInstance } from './device-instances.js';
import { declareControl } from './device-controls.js';
import {
  addFeedbackLoop,
  addMix,
  addModulate,
  addPoly,
  addWetDry,
  declareMacro,
  declarePreset,
  exposeControls,
  resolveModulationPort,
  validateDevice,
} from './device-combinators.js';
import { lowerDevice } from './device-lowering.js';
import { declareModRoute, declareModSource } from './device-modulation.js';
import { resolveParameterValue } from './graph-workspace.js';
import {
  PRESET_SCHEMA_VERSION,
  createPresetV2,
  createResourcePool,
  isResourcePool,
} from './preset-v2.js';

// Control-side declarations only. A lowered graph is always a detached draft.
export { audio, midi } from './device-ports.js';
export { lowerDevice } from './device-lowering.js';
export { deviceControlPath } from './device-live.js';

export const lowPassFilter = Object.freeze({
  ...svf,
  label: 'Low-pass filter',
  defaults: Object.freeze({ mode: 0 }),
});

// Named definitions use the same oscillator kernel and editable parameters.
export const sawOscillator = Object.freeze({
  ...oscillator,
  label: 'Saw oscillator',
  defaults: Object.freeze({ waveform: 1 }),
});
export const sineOscillator = Object.freeze({
  ...oscillator,
  label: 'Sine oscillator',
  defaults: Object.freeze({ waveform: 0 }),
});

/** Stable authored identity and display name are separate; neither is a plug-in export ID. */
export function createDevice({ id, name, idleSleep = false } = {}) {
  named(id);
  if (typeof name !== 'string' || !name.trim() || name !== name.trim())
    fail('Give the device a display name');
  const state = {
    id,
    name,
    idleSleep: Boolean(idleSleep),
    nodes: new Map(),
    inputs: new Map(),
    outputs: new Map(),
    controls: new Map(),
    presets: [],
    presetV2Meta: new Map(),
    presetResourcePool: createResourcePool(),
    connections: [],
    modSources: new Map(),
    polyModSources: new Map(),
    modRoutes: [],
    layout: [],
    groups: [],
    network: null,
    onNetwork: null,
    // The face in declaration order: controls and labels.
    face: [],
    paint: null,
    webView: null,
    theme: null,
  };
  const boundary = (direction, key, kind, options = {}) => {
    named(key);
    const isAudio =
      kind?.signal === 'audio' && Number.isInteger(kind.channels) && kind.channels >= 1;
    if (!isAudio && kind !== midi.events)
      fail(
        'Device boundaries are audio buses (audio.mono, audio.stereo, audio.channels(n)) or MIDI events',
      );
    const allowed = isAudio ? (direction === 'inputs' ? ['name', 'optional'] : ['name']) : [];
    if (
      !options ||
      typeof options !== 'object' ||
      Object.keys(options).some((k) => !allowed.includes(k))
    )
      fail(
        allowed.length ? `Bus options are ${allowed.join(' and ')}` : 'MIDI ports take no options',
      );
    if (options.name !== undefined && (typeof options.name !== 'string' || !options.name.trim()))
      fail('Give the bus a display name');
    if (options.optional !== undefined && typeof options.optional !== 'boolean')
      fail('optional is true or false');
    if (state[direction].has(key)) fail(`Duplicate ${direction} name: ${key}`);
    const data = {
      owner: device,
      boundary: direction,
      key,
      direction: direction === 'inputs' ? 'outputs' : 'inputs',
      signal: kind.signal,
      ...(isAudio
        ? {
            channels: kind.channels,
            label: options.name ?? key,
            optional: options.optional ?? false,
          }
        : {}),
    };
    const ref = isAudio
      ? audioReference(data, { name: key, ...kind })
      : reference(data, { name: key, ...kind });
    state[direction].set(key, ref);
    return ref;
  };
  // A stage's ports on one side: a port reference is itself; a processor or
  // nested Device offers all its ports of that direction.
  const stage = (value, direction) => {
    const data = references.get(value);
    if (!data || data.owner !== device) fail('References must belong to this device');
    if (data.direction)
      return {
        explicit: true,
        label: portLabel(value),
        ports: data.direction === direction ? [value] : [],
      };
    if (data.node && data.parameter === undefined && !data.target)
      return { explicit: false, label: data.node.key, ports: Object.values(value[direction]) };
    fail('Connect ports, processors or nested Devices');
  };
  const matchPorts = (from, to) => {
    const a = stage(from, 'outputs'),
      b = stage(to, 'inputs');
    if (!a.ports.length) fail(`${a.label} is an input; it can only receive a connection`);
    if (!b.ports.length) fail(`${b.label} is an output; it can only send a connection`);
    if (a.explicit && b.explicit) return [from, to];
    const usable = (port) => a.explicit || b.explicit || CHAINABLE.has(port.signal);
    const outs = a.ports.filter(usable),
      ins = b.ports.filter(usable);
    const signals = [...new Set(outs.map((port) => port.signal))].filter((signal) =>
      ins.some((port) => port.signal === signal),
    );
    const names = (ports) => ports.map((port) => port.name ?? portLabel(port)).join(', ');
    if (!signals.length) {
      const outSummary = outs.map((port) => ({
        name: port.name ?? portLabel(port),
        signal: port.signal,
      }));
      const inSummary = ins.map((port) => ({
        name: port.name ?? portLabel(port),
        signal: port.signal,
      }));
      fail(
        `Cannot connect ${a.label} to ${b.label}: no matching ${a.explicit || b.explicit ? '' : 'audio, MIDI or partials '}ports ` +
          `(outputs: ${names(outs) || 'none'}; inputs: ${names(ins) || 'none'})`,
        {
          from: a.label,
          to: b.label,
          outputs: outSummary,
          inputs: inSummary,
          ...(outs.length === 1 ? { actualSignal: outs[0].signal } : {}),
          ...(ins.length === 1 ? { expectedSignal: ins[0].signal } : {}),
        },
      );
    }
    if (signals.length > 1)
      fail(
        `Cannot connect ${a.label} to ${b.label}: both ${signals.join(' and ')} match; connect explicit ports`,
        { from: a.label, to: b.label, signals },
      );
    const [signal] = signals;
    const pick = (ports, direction) => {
      const all = ports.filter((port) => port.signal === signal);
      const primary = all.filter((port) => isPrimary(port, direction));
      return all.length > 1 && primary.length === 1 ? primary : all;
    };
    const o = pick(outs, 'outputs'),
      i = pick(ins, 'inputs');
    if (o.length !== 1 || i.length !== 1) {
      const side = o.length !== 1 ? [a, o, 'outputs'] : [b, i, 'inputs'];
      const validMembers = side[1].map((port) => port.name ?? portLabel(port));
      fail(
        `Cannot connect ${a.label} to ${b.label}: ${side[0].label} has ${side[1].length} ${signal} ${side[2]} (${names(side[1])}); ` +
          `connect an explicit port, e.g. ${side[0].label}.${side[2]}.${side[1][0].name}`,
        {
          from: a.label,
          to: b.label,
          node: side[0].label,
          direction: side[2],
          signal,
          validMembers,
        },
      );
    }
    return [o[0], i[0]];
  };
  const device = Object.freeze({
    id,
    name,
    get inputs() {
      return Object.freeze(Object.fromEntries(state.inputs));
    },
    get outputs() {
      return Object.freeze(Object.fromEntries(state.outputs));
    },
    get controls() {
      return Object.freeze(
        Object.fromEntries([...state.controls.entries()].map(([k, entry]) => [k, entry.control])),
      );
    },
    get presets() {
      if (state.presetV2Meta.size === 0) return Object.freeze([...state.presets]);
      return Object.freeze(
        state.presets.map((preset) => {
          const meta = state.presetV2Meta.get(preset.name);
          if (!meta) return preset;
          return Object.freeze({
            schemaVersion: PRESET_SCHEMA_VERSION,
            name: preset.name,
            ...(meta.category !== undefined ? { category: meta.category } : {}),
            ...(meta.tags !== undefined ? { tags: meta.tags } : {}),
            values: preset.values,
            ...(meta.switches !== undefined ? { switches: meta.switches } : {}),
            ...(preset.modRoutes !== undefined ? { modRoutes: preset.modRoutes } : {}),
            ...(meta.resources !== undefined ? { resources: meta.resources } : {}),
          });
        }),
      );
    },
    get resourcePool() {
      return state.presetResourcePool;
    },
    input: (key, kind, options) => boundary('inputs', key, kind, options),
    output: (key, kind, options) => boundary('outputs', key, kind, options),
    toPresentation() {
      const { view, webView, theme } = lowerDevice(device);
      return {
        view,
        ...(theme ? { theme } : {}),
        ...(webView ? { webView } : {}),
      };
    },
    toProject() {
      const { project } = lowerDevice(device);
      if (state.presetV2Meta.size === 0 && state.presetResourcePool.size === 0) {
        return project;
      }
      const enrichedPresets = (project.presets ?? []).map((preset) => {
        const meta = state.presetV2Meta.get(preset.name);
        if (!meta) return preset;
        return {
          schemaVersion: PRESET_SCHEMA_VERSION,
          name: preset.name,
          ...(meta.category !== undefined ? { category: meta.category } : {}),
          ...(meta.tags !== undefined ? { tags: meta.tags } : {}),
          values: preset.values,
          ...(meta.switches !== undefined ? { switches: meta.switches } : {}),
          ...(preset.modRoutes !== undefined ? { modRoutes: preset.modRoutes } : {}),
          ...(meta.resources !== undefined ? { resources: meta.resources } : {}),
        };
      });
      return {
        ...project,
        ...(enrichedPresets.length ? { presets: enrichedPresets } : {}),
        ...(state.presetResourcePool.size > 0
          ? { resourcePool: state.presetResourcePool.toJSON() }
          : {}),
      };
    },
    toProjectJson() {
      return JSON.stringify(device.toProject());
    },
    validate() {
      return validateDevice(device);
    },
    // options: { config?: constructor configuration, ...initial parameter values }.
    // Key may be omitted: add(extendedOscillator, { waveform: 'supersaw' }) auto-derives a stable key.
    add(keyOrDef, defOrOpts, maybeOpts = {}) {
      if (typeof keyOrDef === 'string') {
        return addInstance(device, state, keyOrDef, defOrOpts, maybeOpts);
      }
      if (keyOrDef && typeof keyOrDef === 'object') {
        const base = keyOrDef.type ?? devices.get(keyOrDef)?.id ?? 'node';
        return addInstance(device, state, autoKey(state, base), keyOrDef, defOrOpts ?? {});
      }
      return addInstance(device, state, keyOrDef, defOrOpts, maybeOpts);
    },
    control(key, parameter, options) {
      return declareControl(device, state, key, parameter, options);
    },
    expose(mapOrGroup, maybeMap) {
      return exposeControls(device, mapOrGroup, maybeMap);
    },
    macro(key, targets, options) {
      return declareMacro(device, state, key, targets, options);
    },
    preset(nameOrV2, valuesOrV2, options = {}) {
      let presetName = nameOrV2;
      let rawValues = valuesOrV2;
      let opts = options ?? {};
      let isV2 = false;
      let category;
      let tags;
      let rawSwitches;
      let rawResources;
      let rawModRoutes = opts?.modRoutes;
      let externalPool = opts?.pool ?? null;
      let inlineResourcePool = null;

      if (nameOrV2 && typeof nameOrV2 === 'object' && !Array.isArray(nameOrV2)) {
        opts = valuesOrV2 && typeof valuesOrV2 === 'object' ? valuesOrV2 : {};
        presetName = nameOrV2.name;
        rawValues = nameOrV2.values ?? {};
        rawModRoutes = nameOrV2.modRoutes ?? opts.modRoutes;
        rawSwitches = nameOrV2.switches ?? opts.switches;
        rawResources = nameOrV2.resources ?? opts.resources;
        category = nameOrV2.category ?? opts.category;
        tags = nameOrV2.tags ?? opts.tags;
        externalPool = opts.pool ?? null;
        inlineResourcePool = nameOrV2.resourcePool ?? null;
        isV2 = true;
      } else if (
        valuesOrV2 &&
        typeof valuesOrV2 === 'object' &&
        !Array.isArray(valuesOrV2) &&
        (valuesOrV2.schemaVersion === PRESET_SCHEMA_VERSION ||
          (valuesOrV2.values &&
            typeof valuesOrV2.values === 'object' &&
            !Array.isArray(valuesOrV2.values) &&
            !state.controls.has('values')))
      ) {
        rawValues = valuesOrV2.values ?? {};
        rawModRoutes = valuesOrV2.modRoutes ?? opts.modRoutes;
        rawSwitches = valuesOrV2.switches ?? opts.switches;
        rawResources = valuesOrV2.resources ?? opts.resources;
        category = valuesOrV2.category ?? opts.category;
        tags = valuesOrV2.tags ?? opts.tags;
        inlineResourcePool = valuesOrV2.resourcePool ?? null;
        isV2 = true;
      } else {
        rawSwitches = opts?.switches;
        rawResources = opts?.resources;
        category = opts?.category;
        tags = opts?.tags;
        if (valuesOrV2 && typeof valuesOrV2 === 'object' && !Array.isArray(valuesOrV2)) {
          const filtered = {};
          for (const [k, v] of Object.entries(valuesOrV2)) {
            if (k === 'switches' && !state.controls.has('switches')) {
              rawSwitches = v;
              continue;
            }
            if (k === 'resources' && !state.controls.has('resources')) {
              rawResources = v;
              continue;
            }
            if (k === 'category' && !state.controls.has('category')) {
              category = v;
              continue;
            }
            if (k === 'tags' && !state.controls.has('tags')) {
              tags = v;
              continue;
            }
            filtered[k] = v;
          }
          rawValues = filtered;
        }
      }

      if (
        rawSwitches !== undefined ||
        rawResources !== undefined ||
        category !== undefined ||
        tags !== undefined ||
        inlineResourcePool !== null
      ) {
        isV2 = true;
      }

      // Resolve declared controls for switches validation (root or nested device paths).
      const findControl = (keyOrPath) => {
        const clean = keyOrPath.startsWith('/') ? keyOrPath.slice(1) : keyOrPath;
        const direct = state.controls.get(clean);
        if (direct) return { path: direct.control.path, control: direct.control };
        const parts = clean.split('/');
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
      };

      let resolvedSwitches;
      if (rawSwitches !== undefined) {
        if (!rawSwitches || typeof rawSwitches !== 'object' || Array.isArray(rawSwitches)) {
          fail(`Preset "${presetName}" switches must be an object`);
        }
        const out = {};
        for (const [k, raw] of Object.entries(rawSwitches)) {
          const found = findControl(k);
          if (!found) {
            fail(`Preset "${presetName}" switch references unknown control "${k}"`);
          }
          const num = resolveParameterValue(
            found.control,
            raw,
            `Preset "${presetName}" switch "${k}"`,
          );
          if (!Number.isFinite(num) || num < found.control.min || num > found.control.max) {
            fail(
              `Preset "${presetName}" switch "${k}" value ${raw} must be within [${found.control.min}, ${found.control.max}]`,
            );
          }
          out[found.path] = num;
        }
        resolvedSwitches = Object.freeze(out);
      }

      const priorCount = state.presets.length;
      declarePreset(
        device,
        state,
        presetName,
        rawValues,
        rawModRoutes !== undefined ? { modRoutes: rawModRoutes } : {},
      );

      if (isV2) {
        const stored = state.presets[priorCount];
        try {
          if (externalPool) {
            if (!isResourcePool(externalPool)) {
              fail('Preset pool option must be created by createResourcePool()');
            }
            state.presetResourcePool.merge(externalPool);
          }
          if (inlineResourcePool) {
            state.presetResourcePool.merge(inlineResourcePool);
          }
          const v2 = createPresetV2(
            {
              name: stored.name,
              ...(category !== undefined ? { category } : {}),
              ...(tags !== undefined ? { tags } : {}),
              values: stored.values,
              ...(resolvedSwitches !== undefined ? { switches: resolvedSwitches } : {}),
              ...(rawResources !== undefined ? { resources: rawResources } : {}),
            },
            state.presetResourcePool,
          );
          state.presetV2Meta.set(
            stored.name,
            Object.freeze({
              schemaVersion: PRESET_SCHEMA_VERSION,
              ...(v2.category !== undefined ? { category: v2.category } : {}),
              ...(v2.tags !== undefined ? { tags: v2.tags } : {}),
              ...(v2.switches !== undefined ? { switches: v2.switches } : {}),
              ...(v2.resources !== undefined ? { resources: v2.resources } : {}),
            }),
          );
        } catch (error) {
          state.presets.length = priorCount;
          throw error;
        }
      }
      return device;
    },
    modSource(key, outputPort, options) {
      return declareModSource(device, state, key, outputPort, options);
    },
    modRoute(src, dst, options) {
      return declareModRoute(device, state, src, dst, options);
    },
    mix(keyOrStages, stagesOrOpts, maybeOpts) {
      return addMix(device, state, keyOrStages, stagesOrOpts, maybeOpts);
    },
    wetDry(keyOrSource, sourceOrWet, wetOrOpts, maybeOpts) {
      return addWetDry(device, state, keyOrSource, sourceOrWet, wetOrOpts, maybeOpts);
    },
    tap(key) {
      return key === undefined ? device.add(audioTap) : device.add(key, audioTap);
    },
    feedbackLoop(keyOrSource, sourceOrOpts, optsOrBuilder, maybeBuilder) {
      return addFeedbackLoop(device, state, keyOrSource, sourceOrOpts, optsOrBuilder, maybeBuilder);
    },
    modulate(keyOrSource, sourceOrTarget, targetOrOpts, maybeOpts) {
      return addModulate(device, state, keyOrSource, sourceOrTarget, targetOrOpts, maybeOpts);
    },
    poly(keyOrCount, countOrBuilder, builderOrOpts, maybeOpts) {
      return addPoly(
        device,
        state,
        createDevice,
        keyOrCount,
        countOrBuilder,
        builderOrOpts,
        maybeOpts,
      );
    },
    group(id, instances, { label } = {}) {
      named(id);
      if (
        !Array.isArray(instances) ||
        instances.length < 2 ||
        new Set(instances).size !== instances.length ||
        typeof label !== 'string' ||
        !label.trim() ||
        state.groups.some((group) => group.id === id)
      )
        fail('Group needs a unique name, label and at least two distinct processors');
      const keys = instances.map((instance) => ownerOf(instance, device).node?.key);
      if (keys.some((key) => !key)) fail('Group members must be processors in this Device');
      state.groups.push({ id, label, keys });
      return device;
    },
    place(instance, position) {
      const { node } = ownerOf(instance, device);
      if (
        !node ||
        !position ||
        ![position.x, position.y].every(Number.isFinite) ||
        Math.abs(position.x) > 1_000_000 ||
        Math.abs(position.y) > 1_000_000 ||
        (position.space !== undefined && position.space !== 'world')
      )
        fail('Place a processor with finite world coordinates');
      state.layout = [
        ...state.layout.filter((item) => item.key !== node.key),
        { key: node.key, ...position, space: 'world' },
      ];
      return device;
    },
    // Host networking this device needs: tcp, udp, osc, oscQuery addresses and
    // Link. The optional handler turns incoming messages into control changes:
    // (event, live) => ({ set: [[control, value], ...], reply }) or null.
    network(settings, onEvent) {
      if (!settings || Array.isArray(settings) || typeof settings !== 'object')
        fail('network expects host network settings');
      if (onEvent !== undefined && typeof onEvent !== 'function')
        fail('The network handler must be a function');
      state.network = structuredClone(settings);
      state.onNetwork = onEvent ?? null;
      return device;
    },
    // A heading or text on the device's face, placed among its controls.
    label(id, text, { group, fontSize, style } = {}) {
      named(id);
      if (typeof text !== 'string' || !text.trim()) fail('A label needs text');
      if (state.face.some((entry) => entry.label?.id === id) || state.controls.has(id))
        fail(`Duplicate face name: ${id}`);
      if (group !== undefined && (typeof group !== 'string' || !group.trim()))
        fail('Label groups must be non-empty text');
      if (fontSize !== undefined && !Number.isFinite(fontSize)) fail('fontSize must be a number');
      state.face.push({
        label: {
          id,
          text,
          ...(group ? { group } : {}),
          ...(fontSize !== undefined ? { fontSize } : {}),
          ...(style ? { style: Object.freeze({ ...style }) } : {}),
        },
      });
      return device;
    },
    // A face drawn every frame: (ui, live) => { ui.control(cutoff); ... }.
    present(paint) {
      if (typeof paint !== 'function') fail('present expects a paint function');
      state.paint = paint;
      return device;
    },
    // Default House UI theme (preset string or custom token override object)
    // applied identically by browser and native renderers.
    theme(themeOrOverrides) {
      if (typeof themeOrOverrides === 'string') {
        if (!themeOrOverrides.trim()) fail('theme expects a non-empty theme ID or token object');
        state.theme = themeOrOverrides.trim();
        return device;
      }
      if (
        themeOrOverrides &&
        typeof themeOrOverrides === 'object' &&
        !Array.isArray(themeOrOverrides)
      ) {
        state.theme = structuredClone(themeOrOverrides);
        return device;
      }
      fail('theme expects a theme ID string or custom theme token object');
    },
    // A custom web face: a module with a default createView export, its exact
    // dependency versions, height and optional layout.
    webView(view) {
      if (!view || typeof view !== 'object' || typeof view.source !== 'string')
        fail('webView expects { source, dependencies, height }');
      state.webView = { version: 1, ...view };
      return device;
    },
    // Each stage feeds the next: ports, processors and nested Devices, resolved
    // to their one matching audio, MIDI or partials port. All links or none.
    chain(...stages) {
      if (stages.length < 2) fail('chain expects at least two stages');
      const before = state.connections.length;
      try {
        for (let i = 1; i < stages.length; i++) device.connect(stages[i - 1], stages[i]);
      } catch (error) {
        state.connections.length = before;
        throw error;
      }
      return device;
    },
    connect(from, to) {
      to = resolveModulationPort(device, to);
      [from, to] = matchPorts(from, to);
      const source = ownerOf(from, device),
        target = ownerOf(to, device);
      if (
        source.direction !== 'outputs' ||
        target.direction !== 'inputs' ||
        source.signal !== target.signal
      )
        fail('Connect an output to an input of the same signal type', {
          from: portLabel(from),
          to: portLabel(to),
          node: target.node?.key ?? null,
          port: target.name ?? null,
          expectedSignal: target.signal,
          actualSignal: source.signal,
        });
      if (target.lanes && !target.lanes.every((l) => references.get(l.ref).boundary === 'outputs'))
        fail('Select channels of Device outputs; a processor input takes a whole stereo source', {
          from: portLabel(from),
          to: portLabel(to),
        });
      if (source.signal === 'audio') {
        const [a, b] = [lanesOf(from).length, lanesOf(to).length];
        if (a !== b)
          fail(
            `Connect ${a} channel${a === 1 ? '' : 's'} to ${b}; select or join channels to match`,
            { from: portLabel(from), to: portLabel(to), actualChannels: a, expectedChannels: b },
          );
        const targetLanes = lanesOf(to);
        const occupier = state.connections.find(
          (e) =>
            references.get(e.to).signal === 'audio' &&
            lanesOf(e.to).some((t) =>
              targetLanes.some((l) => t.ref === l.ref && t.channel === l.channel),
            ),
        );
        if (occupier)
          fail('Input is already connected', {
            from: portLabel(from),
            to: portLabel(to),
            node: target.node?.key ?? null,
            port: target.name ?? null,
            occupiedBy: portLabel(occupier.from),
          });
      } else {
        const occupier = state.connections.find((edge) => edge.to === to);
        if (occupier)
          fail('Input is already connected', {
            from: portLabel(from),
            to: portLabel(to),
            node: target.node?.key ?? null,
            port: target.name ?? null,
            occupiedBy: portLabel(occupier.from),
          });
      }
      state.connections.push({ from, to });
      return device;
    },
  });
  devices.set(device, state);
  return device;
}

export function createEffect(identity) {
  const device = createDevice(identity);
  device.input('audio', audio.stereo);
  device.output('audio', audio.stereo);
  return device;
}
export function createInstrument(identity) {
  const device = createDevice(identity);
  device.input('midi', midi.events);
  device.output('audio', audio.stereo);
  return device;
}
export const isDevice = (value) => devices.has(value);
