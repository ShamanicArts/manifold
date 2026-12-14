import { GraphWorkspace, GraphContractError, getPrimitive, parameterValue, resolveParameterValue } from './graph-workspace.js';
import { svf, oscillator } from './primitives.js';
import { graphCanvasId } from './audio-graphs.js';

// Control-side declarations only. A lowered graph is always a detached draft.
const devices = new WeakMap();
const references = new WeakMap();
const fail = (message) => {
  throw new GraphContractError('invalid-device', message);
};
const named = (value) => {
  if (typeof value !== 'string' || !/^[A-Za-z0-9_-]{1,64}$/.test(value))
    fail('Use a stable name containing letters, digits, underscores or hyphens');
  return value;
};
const ordered = (map) => [...map.entries()].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
const reference = (data, visible) => {
  const ref = Object.freeze(visible);
  references.set(ref, data);
  return ref;
};
const ownerOf = (ref, owner) => {
  const data = references.get(ref);
  if (!data || data.owner !== owner) fail('References must belong to this device');
  return data;
};
const audioKind = (channels) => Object.freeze({ signal: 'audio', channels });
const mono = audioKind(1),
  stereo = audioKind(2);
// An audio reference's channels, in order: [{ ref, channel }]. A bus has its
// declared width; a processor port is stereo; a selection or join lists its own.
const lanesOf = (ref) => {
  const data = references.get(ref);
  if (data.lanes) return data.lanes;
  const count = data.boundary ? data.channels : 2;
  return Array.from({ length: count }, (_, channel) => ({ ref, channel }));
};
// Channels picked from an audio reference, in the order given. Duplicating a
// mono channel or reordering a pair is an explicit choice: select(0, 0).
const select = (ref) => (...channels) => {
  const data = references.get(ref);
  const lanes = lanesOf(ref);
  if (!channels.length || channels.some((c) => !Number.isInteger(c) || c < 0 || c >= lanes.length))
    fail(`Select channels 0 to ${lanes.length - 1} of ${data.key ?? data.name}`);
  return audioReference(
    { owner: data.owner, direction: data.direction, signal: 'audio', lanes: channels.map((c) => lanes[c]) },
    { channels: channels.length },
  );
};
const audioReference = (data, visible) => {
  const ref = reference(data, { ...visible, select: (...channels) => select(ref)(...channels) });
  return ref;
};
const isInputLane = (lane) => references.get(lane.ref).boundary === 'inputs';
const isDefaultPair = (pair) =>
  pair[0] && pair[1] && pair[0].ref === pair[1].ref && pair[0].channel === 0 && pair[1].channel === 1 &&
  references.get(pair[0].ref).channels === 2;
// The input node carrying two selected Device input channels.
const inputNodeName = (pair) =>
  isDefaultPair(pair) ? references.get(pair[0].ref).key
    : pair.map((l) => (l ? `${references.get(l.ref).key}/${l.channel}` : 'silent')).join('/');
export const audio = Object.freeze({
  mono,
  stereo,
  /** A bus of any width; one and two channels are mono and stereo. */
  channels(count) {
    if (!Number.isInteger(count) || count < 1) fail('An audio bus has a whole number of channels, at least one');
    return count === 1 ? mono : count === 2 ? stereo : audioKind(count);
  },
  /** Channels of several sources as one source, for example a stereo pair from two mono buses. */
  join(...sources) {
    const datas = sources.map((ref) => references.get(ref));
    if (!datas.length || datas.some((d) => !d || d.signal !== 'audio' || d.direction !== 'outputs' || d.owner !== datas[0].owner))
      fail('Join audio sources of one Device');
    return audioReference(
      { owner: datas[0].owner, direction: 'outputs', signal: 'audio', lanes: sources.flatMap(lanesOf) },
      { channels: sources.reduce((n, ref) => n + lanesOf(ref).length, 0) },
    );
  },
});
export const midi = Object.freeze({ events: Object.freeze({ signal: 'midi' }) });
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

// Signals a chain follows when neither side names a port. Control inputs exist
// for every parameter, so control wiring always names its ports.
const CHAINABLE = new Set(['audio', 'midi', 'partials']);
// When a stage has several ports of one signal, the conventionally named one
// (inputs.audio / inputs.midi / outputs.out) is its main port.
const isPrimary = (port, direction) =>
  direction === 'outputs' ? port.name === 'out' || port.name === port.signal : port.name === port.signal || port.name === 'in';
const portLabel = (ref) => {
  const data = references.get(ref);
  if (data.lanes) return 'selected channels';
  if (data.boundary) return `device.${data.boundary}.${data.key}`;
  return `${data.node.key}.${data.direction}.${data.name}`;
};

/** Stable authored identity and display name are separate; neither is a plug-in export ID. */
export function createDevice({ id, name } = {}) {
  named(id);
  if (typeof name !== 'string' || !name.trim() || name !== name.trim())
    fail('Give the device a display name');
  const state = {
    id,
    name,
    nodes: new Map(),
    inputs: new Map(),
    outputs: new Map(),
    controls: new Map(),
    connections: [],
    layout: [],
    groups: [],
    network: null,
    onNetwork: null,
    // The face in declaration order: controls and labels.
    face: [],
    paint: null,
    webView: null,
  };
  const boundary = (direction, key, kind, options = {}) => {
    named(key);
    const isAudio = kind?.signal === 'audio' && Number.isInteger(kind.channels) && kind.channels >= 1;
    if (!isAudio && kind !== midi.events)
      fail('Device boundaries are audio buses (audio.mono, audio.stereo, audio.channels(n)) or MIDI events');
    if (direction === 'outputs' && !isAudio)
      fail('MIDI output lowering is not implemented');
    const allowed = isAudio ? (direction === 'inputs' ? ['name', 'optional'] : ['name']) : [];
    if (!options || typeof options !== 'object' || Object.keys(options).some((k) => !allowed.includes(k)))
      fail(allowed.length ? `Bus options are ${allowed.join(' and ')}` : 'MIDI inputs take no options');
    if (options.name !== undefined && (typeof options.name !== 'string' || !options.name.trim()))
      fail('Give the bus a display name');
    if (options.optional !== undefined && typeof options.optional !== 'boolean')
      fail('optional is true or false');
    if (state[direction].has(key)) fail(`Duplicate ${direction} name: ${key}`);
    if (kind === midi.events && [...state.inputs.values()].some((ref) => ref.signal === 'midi'))
      fail('The current host exposes one MIDI event input');
    const data = {
      owner: device,
      boundary: direction,
      key,
      direction: direction === 'inputs' ? 'outputs' : 'inputs',
      signal: kind.signal,
      ...(isAudio ? { channels: kind.channels, label: options.name ?? key, optional: options.optional ?? false } : {}),
    };
    const ref = isAudio ? audioReference(data, { name: key, ...kind }) : reference(data, { name: key, ...kind });
    state[direction].set(key, ref);
    return ref;
  };
  // A stage's ports on one side: a port reference is itself; a processor or
  // nested Device offers all its ports of that direction.
  const stage = (value, direction) => {
    const data = references.get(value);
    if (!data || data.owner !== device) fail('References must belong to this device');
    if (data.direction)
      return { explicit: true, label: portLabel(value), ports: data.direction === direction ? [value] : [] };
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
    if (!signals.length)
      fail(
        `Cannot connect ${a.label} to ${b.label}: no matching ${a.explicit || b.explicit ? '' : 'audio, MIDI or partials '}ports ` +
          `(outputs: ${names(outs) || 'none'}; inputs: ${names(ins) || 'none'})`,
      );
    if (signals.length > 1)
      fail(`Cannot connect ${a.label} to ${b.label}: both ${signals.join(' and ')} match; connect explicit ports`);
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
      fail(
        `Cannot connect ${a.label} to ${b.label}: ${side[0].label} has ${side[1].length} ${signal} ${side[2]} (${names(side[1])}); ` +
          `connect an explicit port, e.g. ${side[0].label}.${side[2]}.${side[1][0].name}`,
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
    input: (key, kind, options) => boundary('inputs', key, kind, options),
    output: (key, kind, options) => boundary('outputs', key, kind, options),
    toProjectJson() {
      return JSON.stringify(lowerDevice(device).project);
    },
    // options: { config?: constructor configuration, ...initial parameter values }.
    add(key, definition, options = {}) {
      named(key);
      if (state.nodes.has(key)) fail(`Duplicate processor name: ${key}`);
      if (!options || typeof options !== 'object' || Array.isArray(options))
        fail('add options are { config?, ...initial parameter values }');
      const { config: constructorConfig, ...initial } = options;
      if (devices.has(definition)) {
        if (constructorConfig !== undefined)
          fail('A nested Device has no constructor config; pass initial control values instead');
        const instance = addDevice(device, state, key, definition);
        try {
          return Object.keys(initial).length ? instance.configure(initial) : instance;
        } catch (error) {
          state.nodes.delete(key);
          throw error;
        }
      }
      if (!definition || typeof definition !== 'object' || typeof definition.type !== 'string')
        fail('Import a processor definition and pass it directly to add');
      const canonical = getPrimitive(definition.type);
      if (canonical.customSpec ? definition !== canonical : definition.code !== canonical.code) fail('Expected a known rich processor definition');
      if (['input.raw', 'input.sidechain', 'midi-input', 'output'].includes(definition.type))
        fail('Declare device boundaries with input/output');
      const config = constructorConfig ?? {};
      const described = new GraphWorkspace();
      const spec = described.describeNode(described.add(canonical.type, { id: 4, config }));
      const node = {
        key,
        definition: canonical,
        config: structuredClone(config),
        values: canonical.customSpec
          ? Object.fromEntries(spec.parameters.filter(p => Object.hasOwn(config, p.name)).map(p => [p.name, config[p.name]]))
          : { ...(definition.defaults ?? {}) },
        partials: [],
        sample: null,
      };
      const parameters = Object.fromEntries(
        (spec.parameters ?? [])
          .filter((p) => p.name)
          .map((p) => [p.name, reference({ owner: device, node, parameter: p.name }, { ...p })]),
      );
      const ports = (direction) =>
        Object.freeze(
          Object.fromEntries(
            spec[direction].map((port) => [
              port.name,
              (port.signal === 'audio' ? audioReference : reference)(
                { owner: device, node, direction, name: port.name, signal: port.signal },
                { ...port },
              ),
            ]),
          ),
        );
      const instance = Object.freeze({
        name: key,
        definition,
        parameters: Object.freeze(parameters),
        inputs: ports('inputs'),
        outputs: ports('outputs'),
        configure(values) {
          if (!values || Array.isArray(values) || typeof values !== 'object')
            fail('configure expects named initial parameter values');
          for (const name of Object.keys(values))
            if (!Object.hasOwn(parameters, name)) {
              const available = Object.keys(parameters).join(', ') || 'none';
              fail(`Unknown ${key} (${canonical.type}) parameter "${name}". Available parameters: ${available}; constructor options go in { config }`);
            }
          const resolved = Object.fromEntries(
            Object.entries(values).map(([name, value]) => [
              name,
              resolveParameterValue(parameters[name], value, `${key}.${name}`),
            ]),
          );
          node.values = { ...node.values, ...resolved };
          return instance;
        },
        // Authored data for partial-set and sine-bank processors; one entry per target.
        partials(set) {
          if (!set || Array.isArray(set) || typeof set !== 'object')
            fail('partials expects { fundamental, values } or { fundamental, partials }');
          const target = set.target ?? 0;
          node.partials = [
            ...node.partials.filter((entry) => (entry.target ?? 0) !== target),
            structuredClone(set),
          ];
          return instance;
        },
        // Stereo-interleaved PCM owned by this sample or loop processor.
        sample(pcm, { rate, label = '' } = {}) {
          if (!(pcm instanceof Float32Array) || !Number.isFinite(rate) || typeof label !== 'string')
            fail('sample expects interleaved stereo Float32Array PCM and { rate, label }');
          node.sample = { pcm: new Float32Array(pcm), rate, label };
          return instance;
        },
      });
      if (Object.keys(initial).length) instance.configure(initial);
      references.set(instance, { owner: device, node });
      state.nodes.set(key, node);
      return instance;
    },
    control(key, parameter, options) {
      named(key);
      if (state.controls.has(key)) fail(`Duplicate control name: ${key}`);
      const target = ownerOf(parameter, device);
      if (!target.parameter) fail('Controls target processor parameters');
      if (
        [...state.controls.values()].some(
          (c) => c.target.node === target.node && c.target.parameter === target.parameter,
        )
      )
        fail('Reuse the existing control reference for this parameter');
      if (options !== undefined && (!options || typeof options !== 'object' || Array.isArray(options)))
        fail('Control options must be an object');
      const allowedKeys = ['label', 'min', 'max', 'default', 'unit', 'group', 'style'];
      if (options && Object.keys(options).some((k) => !allowedKeys.includes(k)))
        fail('Unknown control option');
      const inherited = references.get(parameter)?.options;
      const paramSpec = inherited ?? parameter;
      const baseOptions = inherited
        ? Object.fromEntries(
            Object.entries(inherited).filter(([k, v]) => allowedKeys.includes(k) && v !== undefined),
          )
        : {
            label: parameter.label ?? parameter.name,
            min: parameter.min,
            max: parameter.max,
            default: Object.hasOwn(target.node.values, parameter.name)
              ? target.node.values[parameter.name]
              : parameter.default,
            ...(parameter.unit ? { unit: parameter.unit } : {}),
          };
      const merged = { ...baseOptions, ...(options ?? {}) };
      const isDiscrete = Boolean(paramSpec.discrete ?? paramSpec.parameter?.discrete);
      const choices = paramSpec.choices ?? paramSpec.parameter?.choices;
      const choiceValues = choices
        ? choices.map((_, index) => (paramSpec.choiceValues ?? paramSpec.parameter?.choiceValues)?.[index] ?? index)
        : null;
      const readable = { min: paramSpec.min, max: paramSpec.max, discrete: isDiscrete, choices, choiceValues };
      if (merged.default !== undefined && typeof merged.default !== 'number')
        merged.default = resolveParameterValue(readable, merged.default, `Control "${key}" default`);
      if (typeof merged.label !== 'string' || !merged.label.trim())
        fail('Give the control a label');
      if (merged.unit !== undefined && typeof merged.unit !== 'string')
        fail('Control units must be text');
      if (merged.group !== undefined && (typeof merged.group !== 'string' || !merged.group.trim()))
        fail('Control groups must be non-empty text');
      if (
        merged.style !== undefined &&
        (!merged.style ||
          typeof merged.style !== 'object' ||
          Array.isArray(merged.style) ||
          Object.entries(merged.style).some(
            ([k, value]) =>
              !['accent', 'background', 'text'].includes(k) ||
              typeof value !== 'string' ||
              !/^#[0-9a-f]{6}$/i.test(value),
          ))
      )
        fail('Style accepts accent, background and text as six-digit hex colors');
      const min = merged.min;
      const max = merged.max;
      const def = merged.default;
      const targetName = target.node.definition
        ? `${target.node.definition.type}.${target.parameter}`
        : `${target.node.key}.${target.parameter}`;
      if (!Number.isFinite(min) || !Number.isFinite(max) || min > max)
        fail(`Control "${key}" requires finite min <= max (got [${min}, ${max}])`);
      if (Number.isFinite(paramSpec.min) && Number.isFinite(paramSpec.max)) {
        if (min < paramSpec.min || max > paramSpec.max)
          fail(`Control "${key}" range [${min}, ${max}] must stay within ${targetName} allowed range [${paramSpec.min}, ${paramSpec.max}]`);
      }
      if (!Number.isFinite(def) || def < min || def > max)
        fail(`Control "${key}" default ${def} must be within [${min}, ${max}]`);
      if (isDiscrete && [min, max, def].some((value) => !Number.isInteger(value)))
        fail(`Control "${key}" targets discrete parameter ${targetName}; min, max, and default must be integers`);
      const normalized = {
        ...merged,
        ...(merged.style ? { style: Object.freeze({ ...merged.style }) } : {}),
      };
      const control = reference(
        { owner: device, target },
        {
          id: key,
          path: `/${key}`,
          parameter,
          ...normalized,
          discrete: isDiscrete,
          ...(choices ? { choices: Object.freeze([...choices]), choiceValues: Object.freeze(choiceValues) } : {}),
        },
      );
      state.controls.set(key, { target, control });
      state.face.push({ control: key });
      return control;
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
      [from, to] = matchPorts(from, to);
      const source = ownerOf(from, device),
        target = ownerOf(to, device);
      if (
        source.direction !== 'outputs' ||
        target.direction !== 'inputs' ||
        source.signal !== target.signal
      )
        fail('Connect an output to an input of the same signal type');
      if (target.lanes && !target.lanes.every((l) => references.get(l.ref).boundary === 'outputs'))
        fail('Select channels of Device outputs; a processor input takes a whole stereo source');
      if (source.signal === 'audio') {
        const [a, b] = [lanesOf(from).length, lanesOf(to).length];
        if (a !== b) fail(`Connect ${a} channel${a === 1 ? '' : 's'} to ${b}; select or join channels to match`);
        const taken = state.connections
          .filter((e) => references.get(e.to).signal === 'audio')
          .flatMap((e) => lanesOf(e.to));
        if (lanesOf(to).some((l) => taken.some((t) => t.ref === l.ref && t.channel === l.channel)))
          fail('Input is already connected');
      } else if (state.connections.some((edge) => edge.to === to)) fail('Input is already connected');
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

// Reusing a declaration creates independent DSP instances. References always belong
// to the parent instance; the child declaration is never mutated by configuration.
function addDevice(owner, state, key, definition) {
  const child = devices.get(definition);
  const node = { key, device: definition, values: {} };
  const ports = (direction) =>
    Object.freeze(
      Object.fromEntries(
        ordered(child[direction]).map(([name, ref]) => [
          name,
          reference(
            { owner, node, direction, name, signal: ref.signal },
            { name, signal: ref.signal },
          ),
        ]),
      ),
    );
  const controls = Object.freeze(
    Object.fromEntries(
      ordered(child.controls).map(([name, entry]) => {
        const data = { owner, node, parameter: name, options: entry.control };
        const parameter = reference(data, { name, ...entry.control });
        return [
          name,
          reference(
            { ...data, target: data },
            { ...entry.control, id: name, path: `/${key}/${name}`, parameter },
          ),
        ];
      }),
    ),
  );
  const instance = Object.freeze({
    name: key,
    definition,
    inputs: ports('inputs'),
    outputs: ports('outputs'),
    controls,
    parameters: controls,
    configure(values) {
      if (
        !values ||
        Array.isArray(values) ||
        typeof values !== 'object' ||
        Object.keys(values).some((name) => !Object.hasOwn(controls, name))
      )
        fail(`Configure ${key} using its declared controls: ${Object.keys(controls).join(', ') || 'none'}`);
      const resolved = {};
      for (const [name, value] of Object.entries(values)) {
        const control = controls[name];
        const number = resolveParameterValue(control, value, `${key}.${name}`);
        if (!Number.isFinite(number) || number < control.min || number > control.max)
          fail(`Invalid initial value ${value} for ${name}; expected [${control.min}, ${control.max}]`);
        resolved[name] = number;
      }
      Object.assign(node.values, resolved);
      return instance;
    },
  });
  references.set(instance, { owner, node });
  state.nodes.set(key, node);
  return instance;
}

// Host adapters resolve an actual authored reference, never a lookalike object.
export function deviceControlPath(device, control) {
  const state = devices.get(device);
  if (state && [...state.controls.values()].some((entry) => entry.control === control))
    return control.path;
  const ref = references.get(control);
  if (ref?.owner === device && ref.node?.device && ref.target) return control.path;
  fail('Use a control declared by the device prepared in this host');
}

/** Containers are authoring structure; the existing flat GraphWorkspace owns execution. */
export function lowerDevice(device, { previous } = {}) {
  const state = devices.get(device);
  if (!state) fail('Expected a Device declaration');
  if (previous) GraphWorkspace.fromProject(previous);
  const graph = new GraphWorkspace();
  const oldIds = new Map((previous?.instances ?? []).map((i) => [i.path, i.nodeId]));
  const occupied = new Set([1, 3, ...(previous?.signal.nodes ?? []).map((n) => n.id)]);
  let nextId = 4;
  const allocate = (path) => {
    if (oldIds.has(path)) return oldIds.get(path);
    while (occupied.has(nextId)) nextId++;
    const id = nextId++;
    if (id > 0xffffffff) fail('Device node identity capacity exceeded');
    occupied.add(id);
    return id;
  };
  const contexts = [],
    declarations = [],
    definitions = new Map();
  function expand(value, path, parent = null, instance = null, ancestors = []) {
    if (ancestors.includes(value)) fail('A Device cannot contain itself recursively');
    const state = devices.get(value);
    if (definitions.has(state.id) && definitions.get(state.id) !== value)
      fail('Different Device definitions need distinct IDs');
    definitions.set(state.id, value);
    const context = {
      state,
      path,
      parent,
      instance,
      children: new Map(),
      handles: new Map(),
      inputs: new Map(),
    };
    contexts.push(context);
    if (parent) {
      for (const ref of [...state.inputs.values(), ...state.outputs.values()])
        if (references.get(ref).signal === 'audio' && references.get(ref).channels !== 2)
          fail('A Device used inside another Device has stereo audio boundaries');
      if (state.connections.some((e) => references.get(e.from).lanes || references.get(e.to).lanes))
        fail('Select and join channels on the outer Device');
    }
    for (const [key, node] of ordered(state.nodes)) {
      if (node.device)
        context.children.set(
          node,
          expand(node.device, `${path}/processors/${key}`, context, node, [...ancestors, value]),
        );
      else
        declarations.push({
          context,
          node,
          path: `${path}/processors/${key}`,
          type: node.definition.type,
          config: node.definition.customSpec ? { ...node.config, ...node.values } : node.config,
        });
    }
    if (!parent)
      for (const [key, ref] of ordered(state.inputs))
        if (references.get(ref).signal !== 'audio' || references.get(ref).channels === 2)
          declarations.push({
          context,
          ref,
          path: `${path}/inputs/${key}`,
          type: ref.signal === 'audio' ? 'input.raw' : 'midi-input',
        });
    return context;
  }
  const root = expand(device, `/device/${state.id}`);
  // Device input channels reach processors and outputs through input nodes,
  // two channels each. A whole stereo input has its own; any other selection
  // gets one named after the channels it carries.
  const isRootOutput = (ref) => lanesOf(ref).every((l) => references.get(l.ref).boundary === 'outputs');
  const outputPairs = (lanes) => {
    const carried = lanes.filter(isInputLane), pairs = [];
    for (let i = 0; i < carried.length; i += 2) pairs.push([carried[i], carried[i + 1] ?? null]);
    return pairs;
  };
  const selected = new Map();
  const needInputNode = (pair) => {
    if (isDefaultPair(pair)) return;
    const name = inputNodeName(pair);
    if (!selected.has(name)) {
      selected.set(name, { pair, handle: null });
      declarations.push({ context: root, selection: name, path: `${root.path}/inputs/${name}`, type: 'input.raw' });
    }
  };
  for (const edge of root.state.connections) {
    if (references.get(edge.from).signal !== 'audio') continue;
    const lanes = lanesOf(edge.from);
    if (isRootOutput(edge.to)) outputPairs(lanes).forEach(needInputNode);
    else if (lanes.some(isInputLane)) {
      if (!lanes.every(isInputLane))
        fail('A processor input takes channels from Device inputs or one processor output, not both');
      needInputNode(lanes);
    }
  }
  const inputNode = (pair) =>
    isDefaultPair(pair) ? root.inputs.get(pair[0].ref) : selected.get(inputNodeName(pair)).handle;
  for (const declaration of declarations.sort((a, b) =>
    a.path < b.path ? -1 : a.path > b.path ? 1 : 0,
  )) {
    const handle = graph.add(declaration.type, {
      id: allocate(declaration.path),
      config: declaration.config ?? {},
    });
    graph.registerInstance(declaration.path, handle);
    if (declaration.node) {
      declaration.context.handles.set(declaration.node, handle);
      for (const [name, value] of Object.entries(declaration.node.values))
        handle.parameter(name).set(value);
      for (const set of declaration.node.partials) graph.partials(handle, set);
      if (declaration.node.sample) {
        const { pcm, rate, label } = declaration.node.sample;
        graph.setSampleAsset(handle, pcm, rate, label);
      }
    } else if (declaration.selection) selected.get(declaration.selection).handle = handle;
    else declaration.context.inputs.set(declaration.ref, handle);
  }
  const incoming = (context, ref) =>
    context.state.connections.find((edge) => edge.to === ref)?.from;
  function source(context, ref, visiting = new Set()) {
    if (!ref) return null;
    const token = context.path + ':' + context.state.connections.findIndex((e) => e.from === ref);
    if (visiting.has(token)) fail('Recursive Device boundary connection');
    const trail = new Set([...visiting, token]);
    const data = references.get(ref);
    if (data.lanes) {
      const [a, b] = data.lanes;
      if (data.lanes.every(isInputLane)) return inputNode(data.lanes).output('out');
      if (data.lanes.length === 2 && a.ref === b.ref && a.channel === 0 && b.channel === 1)
        return source(context, a.ref, trail);
      fail('Selected processor channels can feed Device outputs; a processor input takes a whole output');
    }
    if (data.boundary === 'inputs') {
      if (!context.parent) return context.inputs.get(ref).output('out');
      const edge = context.parent.state.connections.find((e) => {
        const to = references.get(e.to);
        return to.node === context.instance && to.name === data.key;
      });
      return source(context.parent, edge?.from, trail);
    }
    if (data.node?.device) {
      const child = context.children.get(data.node);
      return source(child, incoming(child, child.state.outputs.get(data.name)), trail);
    }
    return context.handles.get(data.node).output(data.name);
  }
  function parameter(context, target) {
    if (target.node.device) {
      const child = context.children.get(target.node);
      return parameter(child, child.state.controls.get(target.parameter).target);
    }
    return context.handles.get(target.node).parameter(target.parameter);
  }
  for (const context of contexts) {
    for (const edge of context.state.connections) {
      const to = references.get(edge.to);
      if (to.boundary || to.lanes || to.node.device) continue;
      const from = source(context, edge.from);
      if (from) graph.connect(from, context.handles.get(to.node).input(to.name));
    }
  }
  // Host buses come in the order the author declared them.
  const audioInputs = [...state.inputs].filter(([, ref]) => ref.signal === 'audio');
  const outputs = [...state.outputs];
  const busIndex = (ref) => audioInputs.findIndex(([, input]) => input === ref);
  const declared = (ref) => references.get(ref);
  // Every output channel names the processor channel it plays, or silence.
  const outputChannels = new Map(outputs.map(([, ref]) => [ref, Array(declared(ref).channels).fill(null)]));
  for (const edge of root.state.connections) {
    if (references.get(edge.from).signal !== 'audio' || !isRootOutput(edge.to)) continue;
    const lanes = lanesOf(edge.from), targets = lanesOf(edge.to), carried = new Map();
    for (const pair of outputPairs(lanes))
      pair.forEach((lane, channel) => lane && carried.set(lane, { node: inputNode(pair), channel }));
    lanes.forEach((lane, index) => {
      const target = targets[index];
      if (carried.has(lane)) {
        const { node, channel } = carried.get(lane);
        outputChannels.get(target.ref)[target.channel] = { nodeId: node.id, outputPort: 0, channel };
      } else {
        const from = source(root, lane.ref);
        outputChannels.get(target.ref)[target.channel] = from
          ? { nodeId: from.nodeId, outputPort: from.index, channel: lane.channel } : null;
      }
    });
  }
  graph.setIoLayout({
    version: 1,
    inputs: audioInputs.map(([id, ref]) => ({ id, name: declared(ref).label, channels: declared(ref).channels, optional: declared(ref).optional })),
    outputs: outputs.map(([id, ref]) => ({ id, name: declared(ref).label, channels: declared(ref).channels, optional: false })),
    inputBindings: [
      { nodeId: graph.input.id, channels: [null, null] },
      ...audioInputs.filter(([, ref]) => declared(ref).channels === 2).map(([, ref]) => ({
        nodeId: root.inputs.get(ref).id,
        channels: [0, 1].map((channel) => ({ bus: busIndex(ref), channel })),
      })),
      ...[...selected.values()].map(({ pair, handle }) => ({
        nodeId: handle.id,
        channels: pair.map((lane) => (lane ? { bus: busIndex(lane.ref), channel: lane.channel } : null)),
      })),
    ],
    outputBindings: outputs.flatMap(([, ref]) => outputChannels.get(ref)),
  });
  const assignments = new Map((previous?.hostAssignments ?? []).filter(a => a.path !== undefined).map(a => [a.path, a.slot]));
  for (const endpoint of previous?.endpoints ?? []) {
    const binding = previous.hostBindings?.find(b => b.nodeId === endpoint.nodeId && b.id === endpoint.id);
    if (binding && !assignments.has(endpoint.path)) assignments.set(endpoint.path, binding.slot);
  }
  const anonymousSlots = new Set((previous?.hostAssignments ?? []).filter(a => a.path === undefined).map(a => a.slot));
  for (const binding of previous?.hostBindings ?? []) if (![...assignments.values()].includes(binding.slot)) anonymousSlots.add(binding.slot);
  graph.reserveHostSlots([...assignments].map(([path, slot]) => ({slot, path})).concat([...anonymousSlots].map(slot => ({slot}))));
  const oldSlots = assignments;
  const usedSlots = new Set([...assignments.values(), ...anonymousSlots, ...(previous?.hostBindings ?? []).map(b => b.slot)]);
  const view = [],
    exposed = new Set();
  // Outer controls deliberately promote an inner parameter. Automatic inner
  // controls fill the remaining targets, without duplicate automation bindings.
  for (const context of contexts) {
    const controlPrefix =
      context === root ? '' : context.path.slice(root.path.length).replaceAll('/processors/', '/');
    for (const [key, { target, control }] of ordered(context.state.controls)) {
      const targetParameter = parameter(context, target);
      const targetKey = targetParameter.node.id + ':' + targetParameter.description.id;
      if (exposed.has(targetKey)) continue;
      exposed.add(targetKey);
      const initial = context.instance?.values[key] ?? control.default;
      const path = `${controlPrefix}/${key}`;
      const definition = { ...control, path, default: initial };
      targetParameter.expose(definition);
      const previousEndpoint = previous?.endpoints?.find(endpoint => endpoint.path === path);
      const intentionallyUnbound = previousEndpoint && Object.hasOwn(previous, 'hostBindings')
        && !previous.hostBindings.some(binding => binding.nodeId === previousEndpoint.nodeId && binding.id === previousEndpoint.id);
      let slot = oldSlots.get(path);
      if (slot === undefined) {
        slot = 0;
        while (usedSlots.has(slot)) slot++;
      }
      if (!intentionallyUnbound) {
        usedSlots.add(slot);
        graph.bindHostSlot(slot, targetParameter.node, targetParameter.description.id);
      }
      view.push({
        order: [contexts.indexOf(context), context.state.face.findIndex((entry) => entry.control === key)],
        id: controlPrefix ? path : control.id,
        type: 'parameter',
        path,
        label: control.label,
        ...(targetParameter.description.choices
          ? {
              choices: [...targetParameter.description.choices],
              choiceValues: targetParameter.description.choices.map((_, index) => targetParameter.description.choiceValues?.[index] ?? index),
              disabledChoices: targetParameter.description.choices.flatMap((_, index) => {
                const value = targetParameter.description.choiceValues?.[index] ?? index;
                return value < control.min || value > control.max ? [index] : [];
              }),
            }
          : {}),
        ...(control.unit ? { unit: control.unit } : {}),
        ...(control.group ? { group: control.group } : {}),
        ...(control.style ? { style: { ...control.style } } : {}),
      });
    }
  }
  root.state.face.forEach((entry, index) => {
    if (entry.label)
      view.push({ order: [0, index], ...entry.label, type: 'label', label: entry.label.text, text: undefined });
  });
  for (const entry of view) delete entry.text;
  // Host slots are allocated in stable key order above; the face follows the
  // order the author declared the controls and labels in.
  view.sort((a, b) => a.order[0] - b.order[0] || a.order[1] - b.order[1]);
  for (const entry of view) delete entry.order;
  for (const context of contexts)
    if (context !== root && context.state.network)
      fail('Declare networking on the outer Device');
  const project = graph.toProject();
  const layout = contexts.flatMap((context) =>
    context.state.layout.map(({ key, ...position }) => ({
      path: `${context.path}/processors/${key}`,
      ...position,
    })),
  );
  const hierarchy = contexts.map((context) => ({
    path: context.path,
    scope: context.parent?.path === root.path ? '' : (context.parent?.path ?? ''),
    root: context === root,
    definition: context.state.id,
    label: context.state.name,
    inputs: ordered(context.state.inputs).map(([name, ref]) => ({ name, signal: ref.signal })),
    outputs: ordered(context.state.outputs).map(([name, ref]) => ({ name, signal: ref.signal })),
    nodes: ordered(context.state.nodes).map(([key, node]) => ({
      key,
      path: `${context.path}/processors/${key}`,
      id: node.device
        ? graphCanvasId(`${context.path}/processors/${key}`)
        : context.handles.get(node).id,
      definition: node.device ? devices.get(node.device).id : null,
    })),
    edges: context.state.connections.map((edge) => {
      // Channel routes to Device outputs are drawn from the output bindings.
      const endpoint = (ref) => {
        const data = references.get(ref);
        if (data.lanes)
          return data.lanes.length === 2 && data.lanes.every(isInputLane)
            ? { boundary: 'inputs', name: inputNodeName(data.lanes) } : null;
        if (data.boundary) return data.channels === undefined || data.channels === 2 ? { boundary: data.boundary, name: data.key } : null;
        return { key: data.node.key, direction: data.direction, name: data.name };
      };
      return { from: endpoint(edge.from), to: endpoint(edge.to) };
    }).filter((edge) => edge.from && edge.to),
  }));
  // A device with a MIDI input is playable from Studio's on-screen keyboard;
  // its notes reach the device's midi-input node through event.send.
  if ([...root.state.inputs.values()].some((ref) => ref.signal === 'midi')) {
    view.push({ id: 'keyboard', type: 'keyboard', firstNote: 48, noteCount: 25, group: 'Play' });
  }
  return {
    graph,
    project,
    view,
    editorGraph: {
      deviceHierarchy: hierarchy,
      layout,
      groups: contexts.flatMap((context) =>
        context.state.groups.map(({ keys, ...group }) => ({
          ...group,
          id: context.path + '/' + group.id,
          paths: keys.map((key) => `${context.path}/processors/${key}`),
        })),
      ),
    },
    network: state.network ? structuredClone(state.network) : null,
    ...(state.onNetwork ? { onNetwork: networkHandler(device, state.onNetwork, view) } : {}),
    ...(state.paint ? { paint: presenter(device, state.paint, view) } : {}),
    ...(state.webView ? { webView: structuredClone(state.webView) } : {}),
    identity: Object.freeze({ id: state.id, name: state.name }),
  };
}

// What a presenter or handler reads: accepted control values, by reference.
function liveValues(device, view, snapshot) {
  const state = devices.get(device);
  const byPath = new Map([...state.controls.values()].map(({ control }) => [control.path, control]));
  return Object.freeze({
    value: (control) => parameterValue(snapshot.graph, deviceControlPath(device, control)),
    control: (path) => byPath.get(path) ?? null,
  });
}

// The drawing surface for present(): controls by reference, plus labels,
// curves and the keyboard.
function presenter(device, paint, view) {
  return (ui, snapshot) => {
    const drawn = new Set();
    const surface = Object.freeze({
      control(control, options = {}) {
        const path = deviceControlPath(device, control);
        const declared = view.find((component) => component.path === path) ?? {};
        drawn.add(path);
        ui.parameter(path, { ...declared, ...options });
      },
      label(text, options = {}) {
        if (typeof options === 'string') {
          fail(
            `ui.label(text, options?) takes text first and an optional { id, group, fontSize, style } object — did you mean ui.label(${JSON.stringify(options)}, { id: ${JSON.stringify(text)} })?`,
          );
        }
        const { id, ...rest } = options ?? {};
        return ui.label(text, id, rest);
      },
      curve: (options) => ui.curve(options),
      keyboard: (options = {}) => ui.keyboard(options),
      // The response of a filter whose controls are named type, cutoff and resonance.
      filterResponse: (id = 'response') => ui.filterResponse('', id),
    });
    const result = paint(surface, liveValues(device, view, snapshot));
    // Controls the presenter does not place (one exposed later in Studio, say)
    // still appear, after the drawn face.
    for (const component of view)
      if (component.type === 'parameter' && !drawn.has(component.path))
        ui.parameter(component.path, component);
    return result;
  };
}

function networkHandler(device, handler, view) {
  return (event, snapshot) => {
    const result = handler(event, liveValues(device, view, snapshot));
    if (!result) return null;
    if (result.then) fail('Network handlers must be synchronous');
    const edits = (result.set ?? []).map(([control, value]) => ({
      path: deviceControlPath(device, control),
      value,
    }));
    if (!edits.length) return null;
    return {
      command:
        edits.length === 1
          ? { operation: 'parameter.set', ...edits[0] }
          : { operation: 'parameter.batch', edits },
      ...(result.reply !== undefined ? { reply: result.reply } : {}),
    };
  };
}
