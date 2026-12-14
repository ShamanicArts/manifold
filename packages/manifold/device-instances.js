import { GraphWorkspace, getPrimitive, resolveParameterValue } from './graph-workspace.js';
import {
  audioReference,
  devices,
  fail,
  named,
  ordered,
  reference,
  references,
} from './device-ports.js';

// A processor (rich primitive or custom node) added to a Device. Options are
// { config?: constructor configuration, ...initial parameter values }.
export function addInstance(device, state, key, definition, options = {}) {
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
  if (canonical.customSpec ? definition !== canonical : definition.code !== canonical.code)
    fail('Expected a known rich processor definition');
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
      ? Object.fromEntries(
          spec.parameters
            .filter((p) => Object.hasOwn(config, p.name))
            .map((p) => [p.name, config[p.name]]),
        )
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
          fail(
            `Unknown ${key} (${canonical.type}) parameter "${name}". Available parameters: ${available}; constructor options go in { config }`,
          );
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
  node.instance = instance;
  references.set(instance, { owner: device, node });
  state.nodes.set(key, node);
  return instance;
}

// Reusing a declaration creates independent DSP instances. References always belong
// to the parent instance; the child declaration is never mutated by configuration.
export function addDevice(owner, state, key, definition) {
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
        fail(
          `Configure ${key} using its declared controls: ${Object.keys(controls).join(', ') || 'none'}`,
        );
      const resolved = {};
      for (const [name, value] of Object.entries(values)) {
        const control = controls[name];
        const number = resolveParameterValue(control, value, `${key}.${name}`);
        if (!Number.isFinite(number) || number < control.min || number > control.max)
          fail(
            `Invalid initial value ${value} for ${name}; expected [${control.min}, ${control.max}]`,
          );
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
