import { devices, fail, named, ownerOf, references } from './device-ports.js';

export const MAX_MOD_ROUTES = 256;

/** Reserved slot-owner tag for concrete modulation routes driven by the RT `MorphBank`. */
export const MORPH_BANK_SLOT_OWNER = '__manifold_morph_bank__';

/**
 * Atomically preflight slot allocation for a batch of RT `MorphBank` concrete routes
 * against `slotOwners` without mutating `slotOwners`.
 *
 * - Preserves every slot owned by permanent or live/global routes (`owner !== null && owner !== ownerTag`).
 * - Reuses existing `ownerTag` slots first, then claims free (`null`) slots up to `maxSlots`.
 * - Rejects overflow cleanly by throwing before any state is mutated or any commands are sent.
 * - Returns `{ slots, retiredSlots }` where `retiredSlots` lists previously owned bank slots
 *   no longer needed by the replacement bank.
 */
export function preflightMorphBankRouteSlots(
  slotOwners,
  needed,
  maxSlots = slotOwners.length,
  ownerTag = MORPH_BANK_SLOT_OWNER,
) {
  const limit = Math.min(slotOwners.length, maxSlots);
  const existingBankSlots = [];
  const freeSlots = [];
  let nonBankCount = 0;
  for (let s = 0; s < limit; s++) {
    const owner = slotOwners[s];
    if (owner === ownerTag) existingBankSlots.push(s);
    else if (owner === null) freeSlots.push(s);
    else nonBankCount += 1;
  }
  const available = existingBankSlots.length + freeSlots.length;
  if (needed > available) {
    fail(
      `Exceeded the ${limit} active modulation route slots (MorphBank requires ${needed}, only ${available} available after preserving ${nonBankCount} permanent/live route slots)`,
    );
  }
  const slots = [];
  for (let i = 0; i < existingBankSlots.length && slots.length < needed; i++) {
    slots.push(existingBankSlots[i]);
  }
  for (let i = 0; i < freeSlots.length && slots.length < needed; i++) {
    slots.push(freeSlots[i]);
  }
  const assignedSet = new Set(slots);
  const retiredSlots = existingBankSlots.filter((s) => !assignedSet.has(s));
  return { slots, retiredSlots };
}

/**
 * Validate explicit slot assignments for a caller-supplied `MorphBank.modRoutes` array
 * against `slotOwners` without mutating `slotOwners`. Rejects out-of-range slots,
 * duplicates, and collisions with non-bank route owners.
 */
export function preflightExplicitMorphBankSlots(
  slotOwners,
  requestedSlots,
  maxSlots = slotOwners.length,
  ownerTag = MORPH_BANK_SLOT_OWNER,
) {
  const limit = Math.min(slotOwners.length, maxSlots);
  const seen = new Set();
  const slots = [];
  for (const rawSlot of requestedSlots) {
    if (!Number.isInteger(rawSlot) || rawSlot < 0 || rawSlot >= limit) {
      fail(`MorphBank modulation route slot ${rawSlot} is out of range [0, ${limit - 1}]`);
    }
    if (seen.has(rawSlot)) {
      fail(`MorphBank modulation route slot ${rawSlot} is duplicated`);
    }
    const owner = slotOwners[rawSlot];
    if (owner !== null && owner !== ownerTag) {
      fail(`MorphBank modulation route slot ${rawSlot} collides with active route "${owner}"`);
    }
    seen.add(rawSlot);
    slots.push(rawSlot);
  }
  const retiredSlots = [];
  for (let s = 0; s < limit; s++) {
    if (slotOwners[s] === ownerTag && !seen.has(s)) {
      retiredSlots.push(s);
    }
  }
  return { slots, retiredSlots };
}

/**
 * Build the shared modulation catalog (`polyTargetsByPath`, `modSources`, `modSourceByKey`)
 * from lowered/snapshot graph topology (`endpoints`, `nodes`, `connections`, `rawSources`).
 * Single source of truth shared between `BrowserDeviceHost` and custom-view `compileMorphBank`.
 */
export function buildModulationCatalog(
  endpoints,
  nodes,
  connections,
  rawSources,
  resolveWorkspaceType,
) {
  const polyTargetsByPath = new Map();
  const nodesById = new Map((nodes ?? []).map((n) => [n.id, n]));
  for (const ep of endpoints ?? []) {
    const node = nodesById.get(ep.nodeId);
    if (node?.type !== 'control-value') continue;
    const fanout = [];
    for (const edge of connections ?? []) {
      if (edge.from !== ep.nodeId) continue;
      const dstNode = nodesById.get(edge.to);
      if (!dstNode) continue;
      const spec = resolveWorkspaceType(dstNode);
      const paramId = spec?.inputParameters?.[edge.inputPort];
      if (Number.isInteger(paramId)) {
        fanout.push({ nodeId: edge.to, paramId });
      }
    }
    if (fanout.length > 0) {
      polyTargetsByPath.set(ep.path, fanout);
    }
  }

  const modSourceByKey = new Map();
  const logicalSources = [];
  const voiceChildSlots = new Map();
  for (const src of rawSources ?? []) {
    if (src.voiceScope && src.voiceScope.startsWith('voice-')) {
      const idx = Number(src.voiceScope.slice(6));
      const baseKey = src.key?.replace(/#\d+$/, '') ?? '';
      if (baseKey && Number.isInteger(idx)) {
        const arr = voiceChildSlots.get(baseKey) ?? [];
        arr[idx] = src.slot;
        voiceChildSlots.set(baseKey, arr);
      }
      modSourceByKey.set(src.key, Object.freeze({ ...src, voiceSlots: null }));
      continue;
    }
    logicalSources.push({ ...src });
  }
  const modSources = Object.freeze(
    logicalSources.map((src) => {
      const vs = voiceChildSlots.get(src.key) ?? null;
      const meta = Object.freeze({
        key: src.key,
        slot: src.slot,
        label: src.label ?? src.key,
        bipolar: Boolean(src.bipolar),
        reduction: src.reduction ?? 'first',
        ...(src.colour ? { colour: src.colour } : {}),
        ...(src.voiceScope ? { voiceScope: src.voiceScope } : {}),
        ...(vs ? { voiceSlots: Object.freeze([...vs]) } : {}),
      });
      modSourceByKey.set(meta.key, meta);
      const shortKey = meta.key.includes('/') ? meta.key.split('/').at(-1) : null;
      if (shortKey && !modSourceByKey.has(shortKey)) {
        modSourceByKey.set(shortKey, meta);
      }
      return meta;
    }),
  );

  return { polyTargetsByPath, modSources, modSourceByKey };
}

/**
 * Atomically preflight slot allocation for a logical modulation route without
 * mutating `slotOwners`. Reuses slots already owned by `id` first, then claims
 * free slots up to `maxSlots`. Throws if the expanded voice/target count would
 * exceed the available budget.
 */
export function preflightModRouteSlots(
  slotOwners,
  id,
  needed,
  reuseSlots = [],
  maxSlots = slotOwners.length,
) {
  const limit = Math.min(slotOwners.length, maxSlots);
  const slots = [];
  const seen = new Set();
  for (const s of reuseSlots) {
    if (
      slots.length < needed &&
      Number.isInteger(s) &&
      s >= 0 &&
      s < limit &&
      slotOwners[s] === id &&
      !seen.has(s)
    ) {
      slots.push(s);
      seen.add(s);
    }
  }
  for (let s = 0; s < limit && slots.length < needed; s++) {
    if (slotOwners[s] === null && !seen.has(s)) {
      slots.push(s);
      seen.add(s);
    }
  }
  if (slots.length < needed) {
    fail(
      `Exceeded the ${limit} active modulation route slots (route "${id}" requires ${needed}, only ${slots.length} available)`,
    );
  }
  return slots;
}

const VALID_REDUCTIONS = new Set([
  'first',
  'last',
  'newest',
  'maxAbs',
  'max-abs',
  'average',
  'avg',
  'max',
  'min',
]);
const VALID_SCALES = new Set(['linear', 'log']);

function resolveSourceOutputPort(device, outputPort, key) {
  const ref = references.get(outputPort);
  if (!ref || ref.owner !== device) {
    fail(`modSource("${key}") outputPort must belong to this Device`);
  }
  if (ref.direction === 'outputs') return outputPort;
  // Convenience: allow passing a processor with a single control (or single) output port.
  if (ref.node && ref.parameter === undefined && !ref.target) {
    const outs = Object.values(outputPort.outputs ?? {});
    const ctrlOuts = outs.filter((p) => p.signal === 'control');
    if (ctrlOuts.length === 1) return ctrlOuts[0];
    if (outs.length === 1) return outs[0];
  }
  fail(`modSource("${key}") expects an output port (e.g. lfo.outputs.out)`);
}

/** Register a named modulation source on a Device (keeps node live against dead-node pruning). */
export function declareModSource(device, state, key, outputPort, options = {}) {
  named(key);
  if (state.modSources.has(key)) fail(`Duplicate modulation source "${key}"`);
  if (!options || typeof options !== 'object' || Array.isArray(options)) {
    fail(`modSource("${key}") options must be an object`);
  }
  const port = resolveSourceOutputPort(device, outputPort, key);
  const reduction = options.reduction ?? 'first';
  if (typeof reduction !== 'string' || !VALID_REDUCTIONS.has(reduction)) {
    fail(
      `modSource("${key}") reduction must be one of first, last, newest, maxAbs, average, max, min`,
    );
  }
  const colour = options.colour ?? options.color ?? undefined;
  if (colour !== undefined && (typeof colour !== 'string' || !colour.trim())) {
    fail(`modSource("${key}") colour must be a non-empty string`);
  }
  const label = options.label ?? key;
  if (typeof label !== 'string' || !label.trim()) {
    fail(`modSource("${key}") label must be a non-empty string`);
  }
  const entry = {
    key,
    outputPort: port,
    label,
    bipolar: Boolean(options.bipolar),
    reduction,
    ...(colour !== undefined ? { colour } : {}),
  };
  state.modSources.set(key, entry);
  return Object.freeze({
    key,
    label,
    bipolar: entry.bipolar,
    reduction,
    ...(colour !== undefined ? { colour } : {}),
  });
}

function normalizeSourceKey(src, label) {
  if (typeof src === 'string' && src.trim()) return src.trim().replace(/^\//, '');
  if (src && typeof src === 'object' && typeof src.key === 'string' && src.key.trim()) {
    return src.key.trim().replace(/^\//, '');
  }
  fail(`${label} expects a modulation source key or descriptor returned by modSource()`);
}

/** Validate and normalize a logical modulation route descriptor. */
export function parseModRouteOptions(src, dst, options = {}, label = 'modRoute') {
  if (!options || typeof options !== 'object' || Array.isArray(options)) {
    fail(`${label} options must be an object`);
  }
  const srcKey = normalizeSourceKey(src, label);
  const amount = options.amount ?? 0;
  if (typeof amount !== 'number' || !Number.isFinite(amount) || Math.abs(amount) > 4) {
    fail(`${label} amount must be a finite number in [-4, 4]`);
  }
  const power = options.power ?? 0;
  if (typeof power !== 'number' || !Number.isFinite(power) || power < -4 || power > 4) {
    fail(`${label} power must be a finite number in [-4, 4]`);
  }
  const scale = options.scale ?? 'linear';
  if (typeof scale !== 'string' || !VALID_SCALES.has(scale)) {
    fail(`${label} scale must be "linear" or "log"`);
  }
  const auxKey =
    options.aux !== undefined && options.aux !== null
      ? normalizeSourceKey(options.aux, `${label}.aux`)
      : null;
  const auxAmount = options.auxAmount ?? 1;
  if (typeof auxAmount !== 'number' || !Number.isFinite(auxAmount) || Math.abs(auxAmount) > 4) {
    fail(`${label} auxAmount must be a finite number in [-4, 4]`);
  }
  if (
    options.min !== undefined &&
    (typeof options.min !== 'number' || !Number.isFinite(options.min))
  ) {
    fail(`${label} min must be a finite number`);
  }
  if (
    options.max !== undefined &&
    (typeof options.max !== 'number' || !Number.isFinite(options.max))
  ) {
    fail(`${label} max must be a finite number`);
  }
  return {
    id: typeof options.id === 'string' && options.id.trim() ? options.id.trim() : null,
    srcKey,
    dst,
    amount,
    bipolar: Boolean(options.bipolar),
    stereo: Boolean(options.stereo),
    bypass: Boolean(options.bypass),
    power,
    scale,
    min: options.min,
    max: options.max,
    auxKey,
    auxAmount,
  };
}

/** Declare an additive modulation route on a Device (lowered into core ModulationTable). */
export function declareModRoute(device, state, src, dst, options = {}) {
  const parsed = parseModRouteOptions(src, dst, options, 'modRoute');
  if (dst === undefined || dst === null) {
    fail('modRoute expects a destination parameter ref, DeviceControl, or control name');
  }
  if (typeof dst !== 'string') {
    const data = references.get(dst);
    if (!data || data.owner !== device) {
      fail('modRoute destination reference must belong to this Device');
    }
  }
  state.modRoutes.push(parsed);
  return device;
}

function contextControlPrefix(context, root) {
  if (context === root) return '';
  return context.path
    .slice(root.path.length)
    .replace(/^\/processors\//, '')
    .replace(/\/processors\//g, '/');
}

function resolveControlTarget(context, root, nameOrPath, parameterFn) {
  const clean = nameOrPath.replace(/^\//, '');
  // Search current context first, then root + nested devices.
  const search = (ctx, keyPath) => {
    const parts = keyPath.split('/');
    let cur = ctx;
    for (let i = 0; i < parts.length - 1; i++) {
      const node = cur.state.nodes.get(parts[i]);
      if (!node?.device) return null;
      cur = cur.children.get(node);
    }
    const ctrl = cur.state.controls.get(parts.at(-1));
    if (!ctrl) return null;
    return { ctx: cur, entry: ctrl, path: `/${keyPath}` };
  };
  const found = search(context, clean) ?? (context !== root ? search(root, clean) : null);
  if (!found) return null;
  const target = found.entry.target;
  let curCtx = found.ctx;
  let curEntry = found.entry;
  const seen = new Set([curEntry]);
  while (curEntry.target?.node?.device && curEntry.target?.parameter) {
    const childCtx = curCtx.children.get(curEntry.target.node);
    const nextEntry = childCtx?.state.controls.get(curEntry.target.parameter);
    if (!childCtx || !nextEntry || seen.has(nextEntry)) break;
    seen.add(nextEntry);
    curCtx = childCtx;
    curEntry = nextEntry;
  }
  const polyTargets = curEntry.polyTargets;
  if (Array.isArray(polyTargets) && polyTargets.length > 0) {
    return {
      path: found.path,
      min: found.entry.control.min ?? curEntry.control.min,
      max: found.entry.control.max ?? curEntry.control.max,
      polyTargets: polyTargets.map((pt) => {
        const p = parameterFn(curCtx, { node: pt.node, parameter: pt.parameter });
        return {
          voiceIndex: pt.voiceIndex,
          nodeId: p.node.id,
          paramId: p.description.id,
          min: p.description.min,
          max: p.description.max,
        };
      }),
    };
  }
  const p = parameterFn(found.ctx, target);
  return {
    path: found.path,
    min: found.entry.control.min ?? p.description.min,
    max: found.entry.control.max ?? p.description.max,
    targets: [
      {
        nodeId: p.node.id,
        paramId: p.description.id,
        min: p.description.min,
        max: p.description.max,
      },
    ],
  };
}

function resolveRouteDestination(context, root, dst, parameterFn) {
  if (typeof dst === 'string') {
    const found = resolveControlTarget(context, root, dst, parameterFn);
    if (!found) fail(`modRoute references unknown control "${dst}"`);
    return found;
  }
  const data = references.get(dst);
  if (!data) fail('modRoute destination is not a valid Device parameter or control reference');
  // DeviceControl reference (`device.controls.cutoff` or `voices.controls.cutoff`)
  const controlKey = data.key ?? (data.target && typeof dst?.id === 'string' ? dst.id : null);
  if (controlKey && (data.control || data.target)) {
    const ownerCtx =
      context.state.controls.get(controlKey)?.control === dst
        ? context
        : [...context.children.values()].find(
            (c) => c.state.controls.get(controlKey)?.control === dst,
          );
    if (ownerCtx) {
      const prefix = contextControlPrefix(ownerCtx, root);
      const fullPath = prefix ? `${prefix}/${controlKey}` : controlKey;
      const resolved = resolveControlTarget(ownerCtx, root, controlKey, parameterFn);
      if (resolved) return { ...resolved, path: `/${fullPath}` };
    }
  }
  // Nested Device control accessed via `voices.controls.cutoff` -> ownerOf returns { node, parameter }
  if (data.node?.device && data.parameter) {
    const child = context.children.get(data.node);
    const prefix = contextControlPrefix(child, root);
    const resolved = resolveControlTarget(child, root, data.parameter, parameterFn);
    if (resolved) return { ...resolved, path: `/${prefix ? `${prefix}/` : ''}${data.parameter}` };
  }
  // Direct processor parameter reference (`filt.parameters.cutoffHz`)
  if (data.node && data.parameter) {
    const p = parameterFn(context, data);
    const prefix = contextControlPrefix(context, root);
    const dstPath = `/${prefix ? `${prefix}/` : ''}${data.node.key}/${data.parameter}`;
    return {
      path: dstPath,
      min: p.description.min,
      max: p.description.max,
      targets: [
        {
          nodeId: p.node.id,
          paramId: p.description.id,
          min: p.description.min,
          max: p.description.max,
        },
      ],
    };
  }
  fail('modRoute destination must be a processor parameter, DeviceControl, or control name');
}

/**
 * Lower all Device/poly modulation sources, initial routes, and preset modRoutes
 * into flat `project.modulation` and slot-indexed preset `modRoutes`.
 */
export function lowerDeviceModulation(contexts, root, graph, { source, parameter }) {
  const sources = [];
  const sourceByKey = new Map();
  let nextSourceSlot = 0;

  const allocSource = (entry) => {
    if (nextSourceSlot >= 128) fail('Device exceeded the 128 modulation source slot limit');
    const slot = nextSourceSlot++;
    const record = { slot, ...entry };
    sources.push(record);
    return record;
  };

  for (const context of contexts) {
    const prefix = contextControlPrefix(context, root);
    const polySources = context.state.polyModSources;
    if (polySources && polySources.size > 0) {
      for (const [name, entry] of polySources.entries()) {
        const fullKey = prefix ? `${prefix}/${name}` : name;
        const voiceLanes = entry.lanes.map((lane) => {
          const out = source(context, lane.outputPort);
          if (!out) fail(`poly modSource("${fullKey}") voice ${lane.voiceIndex + 1} has no output`);
          return { voiceIndex: lane.voiceIndex, nodeId: out.nodeId, outputPort: out.index };
        });
        const summary = allocSource({
          key: fullKey,
          label: entry.label,
          bipolar: entry.bipolar,
          ...(entry.colour ? { colour: entry.colour } : {}),
          reduction: entry.reduction,
          voiceScope: 'poly',
          lanes: voiceLanes.map(({ nodeId, outputPort }) => ({ nodeId, outputPort })),
        });
        const voiceSlots = [];
        for (const lane of voiceLanes) {
          const voiceKey = `${fullKey}#${lane.voiceIndex + 1}`;
          const rec = allocSource({
            key: voiceKey,
            label: `${entry.label} #${lane.voiceIndex + 1}`,
            bipolar: entry.bipolar,
            ...(entry.colour ? { colour: entry.colour } : {}),
            reduction: 'first',
            voiceScope: `voice-${lane.voiceIndex}`,
            lanes: [{ nodeId: lane.nodeId, outputPort: lane.outputPort }],
          });
          voiceSlots[lane.voiceIndex] = rec.slot;
          sourceByKey.set(voiceKey, { ...rec, voiceSlots: null });
          if (prefix)
            sourceByKey.set(`${name}#${lane.voiceIndex + 1}`, { ...rec, voiceSlots: null });
        }
        const meta = { ...summary, voiceSlots };
        sourceByKey.set(fullKey, meta);
        if (prefix && !sourceByKey.has(name)) sourceByKey.set(name, meta);
      }
    }
    for (const [key, entry] of context.state.modSources.entries()) {
      const fullKey = prefix ? `${prefix}/${key}` : key;
      const out = source(context, entry.outputPort);
      if (!out) fail(`modSource("${fullKey}") has no output port`);
      const rec = allocSource({
        key: fullKey,
        label: entry.label,
        bipolar: entry.bipolar,
        ...(entry.colour ? { colour: entry.colour } : {}),
        reduction: entry.reduction,
        lanes: [{ nodeId: out.nodeId, outputPort: out.index }],
      });
      const meta = { ...rec, voiceSlots: null };
      sourceByKey.set(fullKey, meta);
      if (prefix && !sourceByKey.has(key)) sourceByKey.set(key, meta);
    }
  }

  const lookupSource = (context, srcKey) => {
    const prefix = contextControlPrefix(context, root);
    return (
      (prefix ? sourceByKey.get(`${prefix}/${srcKey}`) : null) ?? sourceByKey.get(srcKey) ?? null
    );
  };

  const expandRoutes = (context, rawRoutes) => {
    const lowered = [];
    let nextSlot = 0;
    for (let i = 0; i < rawRoutes.length; i++) {
      const route = rawRoutes[i];
      const srcMeta = lookupSource(context, route.srcKey);
      if (!srcMeta) {
        const available = [...new Set(sources.map((s) => s.key))].join(', ') || 'none';
        fail(`modRoute references unknown source "${route.srcKey}". Sources: ${available}`);
      }
      const auxMeta = route.auxKey ? lookupSource(context, route.auxKey) : null;
      if (route.auxKey && !auxMeta) {
        fail(`modRoute references unknown aux source "${route.auxKey}"`);
      }
      const dst = resolveRouteDestination(context, root, route.dst, parameter);
      const id = route.id ?? `${srcMeta.key}->${dst.path.replace(/^\//, '')}`;
      const min = route.min ?? dst.min;
      const max = route.max ?? dst.max;
      if (dst.polyTargets) {
        if (nextSlot + dst.polyTargets.length > MAX_MOD_ROUTES) {
          fail(
            `Device exceeded the ${MAX_MOD_ROUTES} modulation route slot limit (route "${id}" requires ${dst.polyTargets.length}, only ${MAX_MOD_ROUTES - nextSlot} available)`,
          );
        }
        for (const target of dst.polyTargets) {
          const srcSlot =
            srcMeta.voiceSlots && srcMeta.voiceSlots[target.voiceIndex] !== undefined
              ? srcMeta.voiceSlots[target.voiceIndex]
              : srcMeta.slot;
          const auxSrcSlot = auxMeta
            ? auxMeta.voiceSlots && auxMeta.voiceSlots[target.voiceIndex] !== undefined
              ? auxMeta.voiceSlots[target.voiceIndex]
              : auxMeta.slot
            : undefined;
          lowered.push({
            slot: nextSlot++,
            id,
            srcKey: srcMeta.key,
            dstPath: dst.path,
            srcSlot,
            dstNodeId: target.nodeId,
            dstParamId: target.paramId,
            amount: route.amount,
            bipolar: route.bipolar,
            stereo: route.stereo,
            bypass: route.bypass,
            power: route.power,
            scale: route.scale,
            min,
            max,
            ...(auxSrcSlot !== undefined ? { auxSrcSlot, auxAmount: route.auxAmount } : {}),
          });
        }
      } else {
        if (nextSlot + dst.targets.length > MAX_MOD_ROUTES) {
          fail(
            `Device exceeded the ${MAX_MOD_ROUTES} modulation route slot limit (route "${id}" requires ${dst.targets.length}, only ${MAX_MOD_ROUTES - nextSlot} available)`,
          );
        }
        for (const target of dst.targets) {
          lowered.push({
            slot: nextSlot++,
            id,
            srcKey: srcMeta.key,
            dstPath: dst.path,
            srcSlot: srcMeta.slot,
            dstNodeId: target.nodeId,
            dstParamId: target.paramId,
            amount: route.amount,
            bipolar: route.bipolar,
            stereo: route.stereo,
            bypass: route.bypass,
            power: route.power,
            scale: route.scale,
            min,
            max,
            ...(auxMeta ? { auxSrcSlot: auxMeta.slot, auxAmount: route.auxAmount } : {}),
          });
        }
      }
    }
    return lowered;
  };

  const allRoutes = [];
  for (const context of contexts) {
    if (context.state.modRoutes.length) {
      const batch = expandRoutes(context, context.state.modRoutes);
      if (allRoutes.length + batch.length > MAX_MOD_ROUTES) {
        fail(
          `Device exceeded the ${MAX_MOD_ROUTES} modulation route slot limit (${allRoutes.length + batch.length} requested)`,
        );
      }
      for (const r of batch) {
        r.slot = allRoutes.length;
        allRoutes.push(r);
      }
    }
  }

  if (sources.length || allRoutes.length) {
    graph.setModulation({ sources, routes: allRoutes });
  }

  // Lower preset modRoutes (if any preset specifies them).
  const loweredPresets = root.state.presets.map((preset) => {
    if (!preset.modRoutes) return preset;
    const loweredModRoutes = expandRoutes(root, preset.modRoutes);
    return {
      name: preset.name,
      values: preset.values,
      modRoutes: loweredModRoutes,
    };
  });

  return { loweredPresets };
}
