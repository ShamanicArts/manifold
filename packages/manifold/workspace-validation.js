// The shared graph contract on the JS side: error type, value resolution and
// validation of every saved-project section. GraphWorkspace and the Rust graph
// compiler enforce the same rules.
import { customConfig, getCustomNode } from './custom-nodes.js';
import { PORT_CATALOG } from './catalog.generated.js';
import { WORKSPACE_TYPES, configuredWorkspaceType, validMixerInputs } from './workspace-types.js';

export class GraphContractError extends Error {
  constructor(code, message, details = {}) {
    super(message);
    this.name = 'GraphContractError';
    this.code = code;
    this.details = details;
  }
}

export const fail = (code, message, details) => {
  throw new GraphContractError(code, message, details);
};
export const stable = (value) => {
  if (value && typeof value === 'object') {
    for (const child of Object.values(value)) stable(child);
    Object.freeze(value);
  }
  return value;
};
export const copy = (value) => structuredClone(value);
// Ports as authors address them: signal ports by their catalog name, then one
// control port per parameter named after the parameter it modulates.
const specPorts = (spec) => ({
  inputs: spec.inputNames.map((name, i) =>
    spec.inputParameters?.[i] == null
      ? { name, signal: spec.inputs[i] }
      : { name, signal: spec.inputs[i], parameter: spec.inputParameters[i] },
  ),
  outputs: spec.outputNames.map((name, i) => ({ name, signal: spec.outputs[i] })),
});
export const nodePorts = (node) => specPorts(configuredWorkspaceType(node));
export const nodeParameters = (node) => configuredWorkspaceType(node).parameters ?? [];
export const compareEdge = (a, b) => a.to - b.to || a.inputPort - b.inputPort;
export const record = (value) =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const utf8ByteLength = (value) => {
  let length = 0;
  for (const char of value) {
    const code = char.codePointAt(0);
    if (code >= 0xd800 && code <= 0xdfff) return Infinity;
    length += code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
  }
  return length;
};
export const exactKeys = (value, keys) =>
  record(value) &&
  Object.keys(value).length === keys.length &&
  keys.every((key) => Object.hasOwn(value, key));
const describe = (type, spec) =>
  getCustomNode(type) ?? stable({ type, ...copy(spec), ...specPorts(spec) });
const endpointPath = /^\/[A-Za-z0-9_-]+(?:\/[A-Za-z0-9_-]+)*$/;

// Readable discrete values: a choice name ('lowpass', 'Low pass', 'saw') or, for
// a two-state [0, 1] parameter, true/false. Numbers pass through unchanged and
// are still validated by whoever applies them.
const choiceKey = (text) =>
  String(text)
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '');
export function resolveParameterValue(
  description,
  value,
  label = description?.name ?? 'parameter',
) {
  if (typeof value === 'number') return value;
  const choices = description?.choices ?? null;
  const listed = choices
    ? ` Choices: ${choices.map((choice) => JSON.stringify(choice)).join(', ')}`
    : '';
  const bounds =
    Number.isFinite(description?.min) && Number.isFinite(description?.max)
      ? { min: description.min, max: description.max }
      : undefined;
  if (typeof value === 'boolean') {
    if (description?.discrete && description.min === 0 && description.max === 1)
      return value ? 1 : 0;
    fail(
      'invalid-parameter',
      `${label} is not an on/off parameter; true and false only set two-state [0, 1] parameters.${listed}`,
      {
        parameter: description?.name ?? label,
        value,
        ...(bounds ? { bounds } : {}),
        ...(choices?.length ? { choices: [...choices], validMembers: [...choices] } : {}),
      },
    );
  }
  if (typeof value === 'string') {
    if (!choices?.length) {
      fail(
        'invalid-choice',
        `${label} has no named choices; pass a number from ${description?.min} to ${description?.max}`,
        {
          parameter: description?.name ?? label,
          value,
          ...(bounds ? { bounds } : {}),
        },
      );
    }
    const values = description.choiceValues ?? choices.map((_, index) => index);
    let index = choices.findIndex((choice) => choice.toLowerCase() === value.toLowerCase());
    if (index < 0) {
      const matches = choices.flatMap((choice, i) =>
        choiceKey(choice) === choiceKey(value) ? [i] : [],
      );
      if (matches.length === 1) [index] = matches;
    }
    if (index < 0)
      fail('invalid-choice', `Unknown ${label} choice ${JSON.stringify(value)}.${listed}`, {
        parameter: description?.name ?? label,
        value,
        choices: [...choices],
        choiceValues: [...values],
        validMembers: [...choices],
        ...(bounds ? { bounds } : {}),
      });
    return values[index];
  }
  fail(
    'invalid-parameter',
    `${label} expects a number${choices ? ', a choice name' : ''}${description?.discrete && description.min === 0 && description.max === 1 ? ' or true/false' : ''}`,
    {
      parameter: description?.name ?? label,
      value,
      ...(bounds ? { bounds } : {}),
      ...(choices?.length ? { choices: [...choices], validMembers: [...choices] } : {}),
    },
  );
}
// Capabilities of a catalog/pack node or custom node, read from the Rust-exported
// catalog or custom spec rather than hardcoded type-name lists.
const EMPTY_CAPABILITIES = Object.freeze({});
export const nodeCapabilities = (nodeOrType) => {
  const type = typeof nodeOrType === 'string' ? nodeOrType : nodeOrType?.type;
  return (
    PORT_CATALOG[type]?.capabilities ??
    nodeOrType?.customSpec?.capabilities ??
    getCustomNode(type)?.customSpec?.capabilities ??
    EMPTY_CAPABILITIES
  );
};
// Custom nodes own their resources through receive_resource: they take PCM and
// partial sets in any slot the wire contract addresses unless they declare caps.
const isCustomNode = (node) => Boolean(node?.customSpec ?? getCustomNode(node?.type));
export const acceptsSampleAsset = (node) =>
  Boolean(nodeCapabilities(node).acceptsPcmAsset) || isCustomNode(node);
export const comparePath = (a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0);
export const validArguments = (type, node) =>
  Object.entries(PORT_CATALOG[type].args).every(([key, value]) => {
    const field = Object.values(PORT_CATALOG[type].configuration).find(
      (field) => field.argument === key,
    );
    return field
      ? Number.isFinite(node[key]) &&
          node[key] >= field.min &&
          node[key] <= (field.max ?? Infinity) &&
          (type !== 'granulator' || Number.isInteger(node[key])) &&
          (type !== 'mixer' || key !== 'a' || validMixerInputs(node[key])) &&
          (!nodeCapabilities(type).captureRing || key !== 'a' || node[key] > 0)
      : node[key] === value;
  });
export const configuredNode = (type, node, config) => {
  if (!record(config)) fail('invalid-configuration', 'Constructor configuration must be an object');
  if (node.customSpec) {
    try {
      return { ...node, config: { ...node.config, ...customConfig(config) } };
    } catch (error) {
      fail('invalid-configuration', error.message);
    }
  }
  const result = ['granulator', 'reverse-delay', 'stutter', 'micro-looper'].includes(type)
    ? { ...PORT_CATALOG[type].args, ...node }
    : { ...node };
  for (const [name, rawValue] of Object.entries(config)) {
    const field = PORT_CATALOG[type].configuration[name];
    const value =
      typeof rawValue === 'boolean' && field && field.min === 0 && field.max === 1
        ? rawValue
          ? 1
          : 0
        : rawValue;
    if (
      !Object.hasOwn(PORT_CATALOG[type].configuration, name) ||
      !Number.isFinite(value) ||
      value < field.min ||
      value > (field.max ?? Infinity) ||
      (type === 'granulator' && !Number.isInteger(value)) ||
      (type === 'mixer' && name === 'inputs' && !validMixerInputs(value)) ||
      (name === 'capacitySeconds' && value <= 0)
    )
      fail('invalid-configuration', `Invalid ${type} constructor field ${name}`);
    result[field.argument] = value;
  }
  return result;
};

/** Explicit host buses and channel routes, shared with the Rust graph contract. */
export function validateIoLayout(layout, nodes) {
  if (
    !exactKeys(layout, ['version', 'inputs', 'outputs', 'inputBindings', 'outputBindings']) ||
    layout.version !== 1
  ) {
    fail('invalid-io', 'Expected an I/O layout version 1');
  }
  const byId = new Map(nodes.map((node) => [node.id, node]));
  for (const [direction, buses] of [
    ['inputs', layout.inputs],
    ['outputs', layout.outputs],
  ]) {
    if (!Array.isArray(buses)) fail('invalid-io', 'Expected audio buses');
    const ids = new Set();
    let total = 0;
    for (const bus of buses) {
      if (
        !exactKeys(bus, ['id', 'name', 'channels', 'optional']) ||
        typeof bus.id !== 'string' ||
        !/^[A-Za-z0-9_-]+$/.test(bus.id) ||
        ids.has(bus.id) ||
        typeof bus.name !== 'string' ||
        !bus.name ||
        bus.name.trim() !== bus.name ||
        !Number.isFinite(utf8ByteLength(bus.name)) ||
        !Number.isSafeInteger(bus.channels) ||
        bus.channels < 1 ||
        typeof bus.optional !== 'boolean' ||
        (direction === 'outputs' && bus.optional)
      ) {
        fail('invalid-io', 'Invalid or duplicate bus declaration');
      }
      ids.add(bus.id);
      total += bus.channels;
    }
    if (!Number.isSafeInteger(total))
      fail('invalid-io', 'Channel count cannot be represented exactly');
  }
  if (
    !Array.isArray(layout.inputBindings) ||
    layout.inputBindings.length > nodes.length ||
    !Array.isArray(layout.outputBindings) ||
    layout.outputBindings.length !== layout.outputs.reduce((sum, bus) => sum + bus.channels, 0)
  ) {
    fail('invalid-io', 'I/O bindings do not match declared channels');
  }
  const bound = new Set();
  for (const binding of layout.inputBindings) {
    if (
      !exactKeys(binding, ['nodeId', 'channels']) ||
      !Number.isInteger(binding.nodeId) ||
      !['input.raw', 'input.sidechain', 'input.monitor'].includes(byId.get(binding.nodeId)?.type) ||
      bound.has(binding.nodeId) ||
      !Array.isArray(binding.channels) ||
      binding.channels.length !== 2
    ) {
      fail('invalid-io', 'Input binding needs two explicit kernel lanes');
    }
    bound.add(binding.nodeId);
    for (const route of binding.channels) {
      if (route === null) continue;
      if (
        !exactKeys(route, ['bus', 'channel']) ||
        !Number.isInteger(route.bus) ||
        route.bus < 0 ||
        !Number.isInteger(route.channel) ||
        route.channel < 0 ||
        !layout.inputs[route.bus] ||
        route.channel >= layout.inputs[route.bus].channels
      ) {
        fail('invalid-io', 'Input channel route is outside its declared bus');
      }
    }
  }
  for (const node of nodes)
    if (
      ['input.raw', 'input.sidechain', 'input.monitor'].includes(node.type) &&
      !bound.has(node.id)
    ) {
      fail('invalid-io', 'Every host input node needs an explicit binding, including silence');
    }
  for (const route of layout.outputBindings) {
    if (route === null) continue;
    if (
      !exactKeys(route, ['nodeId', 'outputPort', 'channel']) ||
      !Number.isInteger(route.nodeId) ||
      !Number.isInteger(route.outputPort) ||
      route.outputPort < 0 ||
      !Number.isInteger(route.channel) ||
      route.channel < 0 ||
      route.channel > 1 ||
      !byId.has(route.nodeId) ||
      configuredWorkspaceType(byId.get(route.nodeId))?.outputs[route.outputPort] !== 'audio'
    ) {
      fail('invalid-io', 'Output route needs an existing audio port and kernel lane');
    }
  }
  return stable(copy(layout));
}
export const CAPTURE_WINDOW_FIELDS = [
  'captureWindowSeconds',
  'captureWindowMode',
  'captureWindowBars',
  'captureTempoBpm',
  'captureTimeSignatureNumerator',
  'captureTimeSignatureDenominator',
];
export const validCaptureWindow = (settings) => {
  if (
    !record(settings) ||
    Object.keys(settings).some((key) => !CAPTURE_WINDOW_FIELDS.includes(key))
  )
    return false;
  const mode = settings.captureWindowMode ?? 'seconds';
  const seconds = settings.captureWindowSeconds;
  const bars = settings.captureWindowBars;
  const tempo = settings.captureTempoBpm;
  const numerator = settings.captureTimeSignatureNumerator;
  const denominator = settings.captureTimeSignatureDenominator;
  return (
    ['seconds', 'bars', 'free'].includes(mode) &&
    (seconds === undefined || (Number.isFinite(seconds) && seconds > 0)) &&
    (bars === undefined || (Number.isFinite(bars) && bars > 0)) &&
    (tempo === undefined || (Number.isFinite(tempo) && tempo >= 20 && tempo <= 300)) &&
    (mode !== 'bars' || (bars !== undefined && tempo !== undefined)) &&
    ((numerator === undefined && denominator === undefined) ||
      (Number.isInteger(numerator) &&
        numerator >= 1 &&
        numerator <= 128 &&
        Number.isInteger(denominator) &&
        denominator >= 1 &&
        denominator <= 128))
  );
};

/** Stable project paths for graph instances, independent of numeric host IDs. */
export function validateNamedInstances(signal, instances) {
  if (!Array.isArray(instances)) {
    fail('invalid-instances', 'Expected named instances');
  }
  const nodes = new Set(signal.nodes.map((node) => node.id));
  const paths = new Set();
  const targets = new Set();
  return stable(
    instances
      .map((entry) => {
        if (
          !exactKeys(entry, ['path', 'nodeId']) ||
          typeof entry.path !== 'string' ||
          !endpointPath.test(entry.path) ||
          !Number.isInteger(entry.nodeId) ||
          !nodes.has(entry.nodeId) ||
          paths.has(entry.path) ||
          targets.has(entry.nodeId)
        ) {
          fail('invalid-instance', 'Named instance must bind one unique path to one existing node');
        }
        paths.add(entry.path);
        targets.add(entry.nodeId);
        return copy(entry);
      })
      .sort(comparePath),
  );
}

/** Validate the authored path registry against the same numeric parameter catalog as the graph. */
export function validateParameterEndpoints(signal, endpoints) {
  if (!Array.isArray(endpoints)) {
    fail('invalid-endpoints', 'Expected parameter endpoints');
  }
  const nodes = new Map(signal.nodes.map((node) => [node.id, node]));
  const parameters = new Map(
    signal.initialParameters.map((entry) => [`${entry.nodeId}:${entry.id}`, entry.value]),
  );
  const paths = new Set();
  const targets = new Set();
  const result = [];
  for (const entry of endpoints) {
    if (
      !exactKeys(entry, ['path', 'kind', 'nodeId', 'id', 'min', 'max', 'default']) ||
      entry.kind !== 'parameter' ||
      typeof entry.path !== 'string' ||
      !endpointPath.test(entry.path) ||
      !Number.isInteger(entry.nodeId) ||
      !Number.isInteger(entry.id) ||
      !Number.isFinite(entry.min) ||
      !Number.isFinite(entry.max) ||
      !Number.isFinite(entry.default) ||
      Math.fround(entry.min) >= Math.fround(entry.max) ||
      entry.default < entry.min ||
      entry.default > entry.max
    ) {
      fail('invalid-endpoint', 'Parameter endpoint has an invalid path, shape, or range');
    }
    const target = `${entry.nodeId}:${entry.id}`;
    const node = nodes.get(entry.nodeId);
    const spec = node && nodeParameters(node).find((parameter) => parameter.id === entry.id);
    if (!spec || !parameters.has(target)) {
      fail(
        'invalid-endpoint-target',
        `Endpoint ${entry.path} targets missing parameter ${entry.nodeId}:${entry.id}`,
      );
    }
    if (entry.min < spec.min || entry.max > spec.max) {
      fail(
        'invalid-endpoint-target',
        `Endpoint ${entry.path} range [${entry.min}, ${entry.max}] is outside ${node.type}.${spec.name ?? spec.id} allowed range [${spec.min}, ${spec.max}]`,
      );
    }
    const current = parameters.get(target);
    if (
      Math.fround(current) < Math.fround(entry.min) ||
      Math.fround(current) > Math.fround(entry.max)
    ) {
      fail(
        'invalid-endpoint-target',
        `Endpoint ${entry.path} initial value ${current} is outside [${entry.min}, ${entry.max}]`,
      );
    }
    if (
      spec.discrete &&
      [entry.min, entry.max, entry.default].some((value) => !Number.isInteger(value))
    ) {
      fail(
        'invalid-endpoint-target',
        `Endpoint ${entry.path} targets discrete parameter ${node.type}.${spec.name ?? spec.id}; min, max, and default must be integers`,
      );
    }
    if (paths.has(entry.path) || targets.has(target)) {
      fail('duplicate-endpoint', 'Endpoint paths and parameter targets must be unique');
    }
    paths.add(entry.path);
    targets.add(target);
    result.push(copy(entry));
  }
  return stable(result.sort(comparePath));
}

/** Saved slot ownership remains after its control is removed. */
export function validateHostAssignments(assignments) {
  if (!Array.isArray(assignments)) fail('invalid-host-assignments', 'Expected host assignments');
  const slots = new Set(),
    paths = new Set();
  return stable(
    assignments
      .map((entry) => {
        if (
          (!exactKeys(entry, ['slot', 'path']) && !exactKeys(entry, ['slot'])) ||
          !Number.isInteger(entry.slot) ||
          entry.slot < 0 ||
          entry.slot > 0xffffffff - 0x01000000 ||
          (entry.path !== undefined &&
            (typeof entry.path !== 'string' ||
              !endpointPath.test(entry.path) ||
              paths.has(entry.path))) ||
          slots.has(entry.slot)
        ) {
          fail('invalid-host-assignment', 'Host assignments need unique slots and authored paths');
        }
        slots.add(entry.slot);
        if (entry.path !== undefined) paths.add(entry.path);
        return copy(entry);
      })
      .sort((a, b) => a.slot - b.slot),
  );
}

export function validateHostBindings(signal, bindings) {
  if (!Array.isArray(bindings)) {
    fail('invalid-host-bindings', 'Expected host bindings');
  }
  const parameters = new Set(
    signal.initialParameters.map((entry) => `${entry.nodeId}:${entry.id}`),
  );
  const slots = new Set();
  const targets = new Set();
  return stable(
    bindings
      .map((entry) => {
        if (
          !exactKeys(entry, ['slot', 'nodeId', 'id']) ||
          !Number.isInteger(entry.slot) ||
          entry.slot < 0 ||
          entry.slot > 0xffffffff - 0x01000000 ||
          !Number.isInteger(entry.nodeId) ||
          !Number.isInteger(entry.id)
        ) {
          fail('invalid-host-binding', 'Host binding has invalid fields');
        }
        const target = `${entry.nodeId}:${entry.id}`;
        if (!parameters.has(target) || slots.has(entry.slot) || targets.has(target)) {
          fail('invalid-host-binding', 'Host slot and graph parameter must each be unique');
        }
        slots.add(entry.slot);
        targets.add(target);
        return copy(entry);
      })
      .sort((a, b) => a.slot - b.slot),
  );
}

export function validateProjectControls(controls, endpoints = []) {
  if (!Array.isArray(controls)) {
    fail('invalid-controls', 'Expected project controls');
  }
  const paths = new Set(endpoints.map((entry) => entry.path));
  return stable(
    controls
      .map((entry) => {
        if (
          !exactKeys(entry, ['path', 'min', 'max', 'default', 'value', 'discrete']) ||
          typeof entry.path !== 'string' ||
          !endpointPath.test(entry.path) ||
          !Number.isFinite(entry.min) ||
          !Number.isFinite(entry.max) ||
          !Number.isFinite(entry.default) ||
          !Number.isFinite(entry.value) ||
          [entry.min, entry.max, entry.default, entry.value].some(
            (value) => Math.abs(value) > 3.4028234663852886e38,
          ) ||
          Math.fround(entry.min) >= Math.fround(entry.max) ||
          entry.default < entry.min ||
          entry.default > entry.max ||
          entry.value < entry.min ||
          entry.value > entry.max ||
          typeof entry.discrete !== 'boolean' ||
          (entry.discrete &&
            [entry.min, entry.max, entry.default, entry.value].some(
              (value) => !Number.isInteger(value),
            )) ||
          paths.has(entry.path)
        ) {
          fail('invalid-control', 'Project control has an invalid path, range, or value');
        }
        paths.add(entry.path);
        return copy(entry);
      })
      .sort(comparePath),
  );
}

export function listPrimitives() {
  return stable(Object.entries(WORKSPACE_TYPES).map(([type, spec]) => describe(type, spec)));
}

export function getPrimitive(type) {
  const spec = Object.hasOwn(WORKSPACE_TYPES, type) ? WORKSPACE_TYPES[type] : undefined;
  if (!spec) fail('unknown-type', `Unknown primitive: ${type}`, { type });
  return describe(type, spec);
}

/** Read accepted targets by public endpoint, without memorizing transport IDs. */
export function parameterValue(project, path) {
  const endpoint = project.endpoints?.find((entry) => entry.path === path);
  if (!endpoint) fail('missing-endpoint', `Unknown parameter ${path}`);
  const parameter = project.signal.initialParameters.find(
    (entry) => entry.nodeId === endpoint.nodeId && entry.id === endpoint.id,
  );
  if (!parameter) fail('missing-parameter', `No accepted value for ${path}`);
  return parameter.value;
}

export const MAX_TEMPORAL_FRAMES = 128;
export const MAX_PARTIALS = 32;

// A partial set is up to 32 (frequency Hz, amplitude, phase, decay) rows
// around a reference fundamental; the bank's frequency parameter transposes
// the rows by frequency / fundamental.
export function validatePartialTarget(node, entry) {
  const slots =
    nodeCapabilities(node).partialTargetSlots ?? (isCustomNode(node) ? MAX_TEMPORAL_FRAMES : 0);
  const target = entry?.target ?? 0;
  if (!slots) fail('invalid-target-node', `${node.type} does not play partial sets`);
  if (!Number.isInteger(target) || target < 0 || target >= slots)
    fail('invalid-target-node', `${node.type} has no partial target ${target}`);
  const fundamental = entry?.fundamental;
  if (!Number.isFinite(fundamental) || fundamental <= 0 || fundamental > 24000)
    fail('invalid-target', 'Partial fundamental must be 0–24000 Hz');
  const values = entry?.values;
  if (
    !Array.isArray(values) ||
    values.length === 0 ||
    values.length % 4 !== 0 ||
    values.length > MAX_PARTIALS * 4 ||
    values.some((value) => !Number.isFinite(value))
  )
    fail(
      'invalid-target',
      `Partial values are 1–${MAX_PARTIALS} finite (frequency, amplitude, phase, decay) rows`,
    );
  for (let row = 0; row < values.length; row += 4) {
    if (values[row] < 0 || values[row] > 24000 || values[row + 1] < 0 || values[row + 3] < 0)
      fail('invalid-target', 'Partial frequency 0–24000 Hz, amplitude and decay non-negative');
  }
  return Object.freeze({
    nodeId: node.id,
    target,
    fundamental,
    values: Object.freeze(values.map(Number)),
  });
}
