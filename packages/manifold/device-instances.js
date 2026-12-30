import { GraphWorkspace, getPrimitive, resolveParameterValue } from './graph-workspace.js';
import {
  audioReference,
  devices,
  fail,
  formatDidYouMean,
  named,
  ordered,
  reference,
  references,
  suggestClosest,
} from './device-ports.js';

// Unambiguous cross-primitive synonyms resolved only when the alias is not
// already a native parameter on that primitive (never silently shadowed).
export const PARAMETER_ALIASES = Object.freeze({
  rate: ['rateHz'],
  rateHz: ['rate'],
  cutoff: ['cutoffHz'],
  cutoffHz: ['cutoff'],
  mix: ['wet', 'wetMix'],
  wet: ['mix', 'wetMix'],
  gain: ['level'],
  ceilingDb: ['thresholdDb'],
  time: ['timeMs'],
});

function resolveCanonicalParamName(parameters, name) {
  if (Object.hasOwn(parameters, name)) return name;
  const candidates = PARAMETER_ALIASES[name];
  if (candidates) {
    for (const target of candidates) {
      if (Object.hasOwn(parameters, target)) return target;
    }
  }
  return null;
}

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
  if (
    ['input.raw', 'input.sidechain', 'midi-input', 'midi-output', 'output'].includes(
      definition.type,
    )
  )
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
    resources: [],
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
      const canonicalEntries = [];
      const seenCanonical = new Map();
      const paramNames = Object.keys(parameters);
      for (const [rawName, value] of Object.entries(values)) {
        const canonicalName = resolveCanonicalParamName(parameters, rawName);
        if (!canonicalName) {
          const suggestions = suggestClosest(rawName, paramNames);
          const available = paramNames.join(', ') || 'none';
          fail(
            `Unknown ${key} (${canonical.type}) parameter "${rawName}".${formatDidYouMean(suggestions)} Available parameters: ${available}; constructor options go in { config }`,
            {
              node: key,
              nodeType: canonical.type,
              parameter: rawName,
              suggestions,
              validMembers: paramNames,
              available: paramNames,
            },
          );
        }
        if (seenCanonical.has(canonicalName)) {
          fail(
            `Conflicting ${key} (${canonical.type}) parameters "${seenCanonical.get(canonicalName)}" and "${rawName}" both set "${canonicalName}"`,
          );
        }
        seenCanonical.set(canonicalName, rawName);
        canonicalEntries.push([canonicalName, value]);
      }
      const resolved = Object.fromEntries(
        canonicalEntries.map(([name, value]) => [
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
    sample(source, options) {
      const pcm = source instanceof Float32Array ? source : source?.pcm;
      const { rate, label = '' } = options ?? source ?? {};
      if (!(pcm instanceof Float32Array) || !Number.isFinite(rate) || typeof label !== 'string')
        fail('sample expects interleaved stereo Float32Array PCM and { rate, label }');
      node.sample = { pcm: new Float32Array(pcm), rate, label };
      return instance;
    },
    // Generic typed float resource delivered to CustomNode::receive_resource.
    resource({ slot = 0, kind, meta = [], data }) {
      if (
        !Number.isInteger(slot) ||
        slot < 0 ||
        !Number.isInteger(kind) ||
        kind <= 0 ||
        (!Array.isArray(data) && !ArrayBuffer.isView(data))
      ) {
        fail('resource expects { slot?, kind, meta?, data }');
      }
      const metaNums = Array.from(meta ?? [], Number);
      const dataNums = Array.from(data, Number);
      if (metaNums.some((v) => !Number.isFinite(v)) || dataNums.some((v) => !Number.isFinite(v))) {
        fail('resource meta and data must contain finite numbers');
      }
      node.resources = [
        ...node.resources.filter((r) => !(r.slot === slot && r.kind === kind)),
        { slot, kind, meta: metaNums, data: dataNums },
      ];
      return instance;
    },
    // Convenience helper for earlyReflections custom stereo tap geometry (NODE_RESOURCE.TAP_TABLE = 6).
    tapTable(taps) {
      if (!Array.isArray(taps) || taps.length === 0 || taps.length > 16) {
        fail(
          'tapTable expects an array of 1..16 taps ({ leftMs, rightMs, gain } or [leftMs, rightMs, gain])',
        );
      }
      const packed = [];
      for (const tap of taps) {
        const [l, r, g] = Array.isArray(tap)
          ? tap
          : [tap?.leftMs ?? tap?.ms, tap?.rightMs ?? tap?.leftMs ?? tap?.ms, tap?.gain ?? 1];
        if (![l, r, g].every((v) => typeof v === 'number' && Number.isFinite(v))) {
          fail('Each tapTable entry must have finite leftMs, rightMs, and gain numbers');
        }
        packed.push(l, r, g);
      }
      return instance.resource({ slot: 0, kind: 6, meta: [], data: packed });
    },
    // Convenience helper for wavetableOsc custom 2D wavetables (NODE_RESOURCE.WAVETABLE = 7).
    wavetable(frames) {
      const list = Array.isArray(frames) ? frames : frames?.frames;
      if (!Array.isArray(list) || list.length === 0 || list.length > 256) {
        fail('wavetable expects 1..256 single-cycle frames (number[] or Float32Array[])');
      }
      const firstLen = list[0]?.length ?? 0;
      if (!Number.isInteger(firstLen) || firstLen < 8) {
        fail('Each wavetable frame must contain at least 8 samples');
      }
      const packed = [];
      for (const frame of list) {
        if ((!Array.isArray(frame) && !ArrayBuffer.isView(frame)) || frame.length !== firstLen) {
          fail(`Every wavetable frame must have identical length (${firstLen})`);
        }
        for (let i = 0; i < firstLen; i++) {
          const v = Number(frame[i]);
          if (!Number.isFinite(v)) fail('wavetable samples must be finite numbers');
          packed.push(v);
        }
      }
      return instance.resource({
        slot: 0,
        kind: 7,
        meta: [list.length, firstLen],
        data: packed,
      });
    },
    // Convenience helper for modalBank custom mode tables (NODE_RESOURCE.MODAL_TABLE = 8).
    modeTable(modes) {
      if (!Array.isArray(modes) || modes.length === 0 || modes.length > 16) {
        fail(
          'modeTable expects an array of 1..16 modes ({ ratio, decay?, amp? } or [ratio, decay, amp])',
        );
      }
      const packed = [];
      for (const mode of modes) {
        const [ratio, decay, amp] = Array.isArray(mode)
          ? [mode[0], mode[1] ?? 1, mode[2] ?? 1]
          : [mode?.ratio, mode?.decay ?? mode?.decayMult ?? 1, mode?.amp ?? mode?.amplitude ?? 1];
        if (![ratio, decay, amp].every((v) => typeof v === 'number' && Number.isFinite(v))) {
          fail('Each modeTable entry must have finite ratio, decay, and amp numbers');
        }
        packed.push(ratio, decay, amp);
      }
      return instance.resource({ slot: 0, kind: 8, meta: [], data: packed });
    },
    // Convenience helper for modMatrix initial target ranges, routes, and xmods (NODE_RESOURCE.OPAQUE_STATE = 10).
    modMatrix({ targets = [], routes = [], xmods = [] } = {}) {
      const targetTable = Array.from({ length: 16 }, (_, idx) => ({
        base: Number.isFinite(node.values[`base${idx + 1}`]) ? node.values[`base${idx + 1}`] : 0,
        span: 1,
        min: -1e6,
        max: 1e6,
      }));
      let hasExplicitBase = false;
      for (const entry of targets ?? []) {
        const [dst, span, min, max, base] = Array.isArray(entry)
          ? [entry[0], entry[1], entry[2], entry[3], entry[4]]
          : [entry?.dst, entry?.span, entry?.min, entry?.max, entry?.base];
        if (!Number.isInteger(dst) || dst < 0 || dst >= 16) {
          fail('Each modMatrix target must have integer dst in 0..15');
        }
        if (base !== undefined) {
          if (!Number.isFinite(base)) fail('modMatrix target base must be finite');
          hasExplicitBase = true;
          targetTable[dst].base = base;
        }
        if (span !== undefined) {
          if (!Number.isFinite(span)) fail('modMatrix target span must be finite');
          targetTable[dst].span = span;
        }
        if (min !== undefined || max !== undefined) {
          const lo = min ?? targetTable[dst].min;
          const hi = max ?? targetTable[dst].max;
          if (!Number.isFinite(lo) || !Number.isFinite(hi)) {
            fail('modMatrix target min/max must be finite');
          }
          targetTable[dst].min = Math.min(lo, hi);
          targetTable[dst].max = Math.max(lo, hi);
        }
      }
      const packed = [];
      for (const t of targetTable) packed.push(t.base, t.span, t.min, t.max);
      const routeList = [];
      for (const entry of routes ?? []) {
        const [src, dst, depth] = Array.isArray(entry)
          ? entry
          : [entry?.src, entry?.dst, entry?.depth];
        if (
          !Number.isInteger(src) ||
          src < 0 ||
          src >= 8 ||
          !Number.isInteger(dst) ||
          dst < 0 ||
          dst >= 16 ||
          !Number.isFinite(depth)
        ) {
          fail('Each modMatrix route must have src 0..7, dst 0..15, and finite depth');
        }
        routeList.push([src, dst, depth]);
        packed.push(src, dst, depth);
      }
      const xmodList = [];
      for (const entry of xmods ?? []) {
        const [a, b, depth] = Array.isArray(entry)
          ? entry
          : [entry?.srcA ?? entry?.a, entry?.srcB ?? entry?.b, entry?.depth];
        if (
          !Number.isInteger(a) ||
          a < 0 ||
          a >= 8 ||
          !Number.isInteger(b) ||
          b < 0 ||
          b >= 8 ||
          a === b ||
          !Number.isFinite(depth)
        ) {
          fail('Each modMatrix xmod must have distinct srcA/srcB in 0..7 and finite depth');
        }
        xmodList.push([a, b, depth]);
        packed.push(a, b, depth);
      }
      return instance.resource({
        slot: 0,
        kind: 10,
        meta: [1, 16, routeList.length, xmodList.length, hasExplicitBase ? 0 : 1],
        data: packed,
      });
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
  const polyHelpers =
    Number.isInteger(child.polyVoiceCount) && child.polyVoiceCount > 0
      ? {
          voiceCount: child.polyVoiceCount,
          voiceKey(index, processorName) {
            if (!Number.isInteger(index) || index < 0 || index >= child.polyVoiceCount) {
              fail(
                `voiceKey index ${index} out of range 0..${child.polyVoiceCount - 1} for ${key}`,
              );
            }
            return `${key}/v${index + 1}_${named(processorName)}`;
          },
          voiceKeys(processorName) {
            const suffix = named(processorName);
            return Array.from(
              { length: child.polyVoiceCount },
              (_, i) => `${key}/v${i + 1}_${suffix}`,
            );
          },
        }
      : {};
  const instance = Object.freeze({
    name: key,
    definition,
    inputs: ports('inputs'),
    outputs: ports('outputs'),
    controls,
    parameters: controls,
    ...polyHelpers,
    configure(values) {
      if (!values || Array.isArray(values) || typeof values !== 'object')
        fail(
          `Configure ${key} using its declared controls: ${Object.keys(controls).join(', ') || 'none'}`,
        );
      const controlNames = Object.keys(controls);
      for (const name of Object.keys(values)) {
        if (!Object.hasOwn(controls, name)) {
          const suggestions = suggestClosest(name, controlNames);
          fail(
            `Unknown ${key} control "${name}".${formatDidYouMean(suggestions)} Available controls: ${controlNames.join(', ') || 'none'}`,
            { suggestions, available: controlNames },
          );
        }
      }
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
