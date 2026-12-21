// @ts-self-types="./custom-nodes.d.ts"
// Metadata only. DSP factories live in the host that prepares the graph.
import { PORT_CATALOG } from './catalog.generated.js';
import { NODE_METADATA } from './node-metadata.js';
import { WORKSPACE_TYPES, customWorkspaceType } from './workspace-types.js';

const definitions = new Map();
const identifier = (name) => typeof name === 'string' && /^[A-Za-z0-9_-]+$/.test(name);
const text = (s) => typeof s === 'string' && s.trim().length > 0;
const float = (n) => Number.isFinite(n) && Number.isFinite(Math.fround(n));
const invalid = (reason) => {
  throw new TypeError(`Invalid custom node: ${reason}`);
};
const unique = (values, field) => new Set(values.map((v) => v[field])).size === values.length;

function entries(items, field, validate) {
  if (!Array.isArray(items)) invalid(`expected ${field} array`);
  const result = Array.from(items, (item) => {
    if (!identifier(item?.name)) invalid(`invalid ${field} name`);
    return Object.freeze(validate(item));
  });
  if (!unique(result, 'name')) invalid(`duplicate ${field} name`);
  return Object.freeze(result);
}

function port({ name, signal }) {
  if (!['audio', 'control', 'midi', 'partials', 'ambisonics'].includes(signal))
    invalid(`signal for ${name}`);
  return { name, signal };
}

function parameter({ id, name, label, unit, min, max, default: initial, discrete }) {
  if (
    !Number.isInteger(id) ||
    id < 0 ||
    id > 0xffffffff ||
    !text(label) ||
    typeof unit !== 'string' ||
    typeof discrete !== 'boolean' ||
    ![min, max, initial].every(float) ||
    min > initial ||
    initial > max ||
    (discrete && !Number.isInteger(initial))
  )
    invalid(`parameter ${name}`);
  return { id, name, label, unit, min, max, default: initial, discrete };
}

export function validateCustomSpec(value) {
  const { schemaVersion, typeId, displayName, version } = value ?? {};
  if (
    schemaVersion !== 1 ||
    !text(typeId) ||
    !/^[A-Za-z0-9_.-]+(?:\/[A-Za-z0-9_.-]+)*$/.test(typeId) ||
    Object.hasOwn(PORT_CATALOG, typeId) ||
    !text(displayName) ||
    !text(version)
  ) {
    invalid('expected schemaVersion 1, unique typeId, displayName and version');
  }
  const inputs = entries(value.inputs, 'input', port);
  const outputs = entries(value.outputs, 'output', port);
  const parameters = entries(value.parameters, 'parameter', parameter);
  if (!unique(parameters, 'id')) invalid('duplicate parameter id');
  return Object.freeze({
    schemaVersion,
    typeId,
    displayName,
    version,
    inputs,
    outputs,
    parameters,
  });
}

// Rust serializes f32 bounds and defaults. Compare at their actual precision.
const signature = (spec) =>
  JSON.stringify(spec, (key, value) =>
    ['min', 'max', 'default'].includes(key) ? Math.fround(value) : value,
  );

export function assertCustomMatch(expected, spec) {
  if (signature(expected) !== signature(spec)) invalid(`conflicting spec for ${spec.typeId}`);
}

export function customConfig(value) {
  if (
    !value ||
    typeof value !== 'object' ||
    Array.isArray(value) ||
    ![Object.prototype, null].includes(Object.getPrototypeOf(value))
  )
    invalid('expected config object');
  for (const [key, number] of Object.entries(value)) {
    if (!identifier(key) || !Number.isFinite(number)) invalid(`config field ${key}`);
  }
  return { ...value };
}

export function registerCustomManifest(manifest) {
  if (manifest?.schemaVersion !== 1 || !Array.isArray(manifest.nodes))
    invalid('expected registry manifest v1');
  const specs = Array.from(manifest.nodes, validateCustomSpec);
  if (!unique(specs, 'typeId')) invalid('duplicate typeId in manifest');
  for (const spec of specs) {
    const existing = definitions.get(spec.typeId);
    if (existing) assertCustomMatch(existing.customSpec, spec);
  }
  return specs.map((spec) => {
    const type = spec.typeId;
    if (definitions.has(type)) return definitions.get(type);
    const workspace = customWorkspaceType(spec);
    const metadata = { category: workspace.category, description: workspace.description };
    const definition = Object.freeze({
      type,
      ...metadata,
      label: spec.displayName,
      customSpec: spec,
      parameters: spec.parameters,
      inputs: Object.freeze(
        workspace.inputs.map((signal, i) =>
          Object.freeze({
            name: workspace.inputNames[i],
            signal,
            ...(workspace.inputParameters[i] == null
              ? {}
              : { parameter: workspace.inputParameters[i] }),
          }),
        ),
      ),
      outputs: spec.outputs,
    });
    Object.defineProperty(NODE_METADATA, type, {
      value: Object.freeze(metadata),
      enumerable: true,
    });
    Object.defineProperty(WORKSPACE_TYPES, type, { value: workspace, enumerable: true });
    definitions.set(type, definition);
    return definition;
  });
}

export function registerCustomNode(spec) {
  return registerCustomManifest({ schemaVersion: 1, nodes: [spec] })[0];
}
export const defineCustomNode = registerCustomNode;
export const getCustomNode = (typeId) => definitions.get(typeId);
export const listCustomNodes = () => [...definitions.values()];
