// @ts-self-types="./morph-compiler.d.ts"
import { fail } from './device-ports.js';
import {
  MAX_MOD_ROUTES,
  MORPH_BANK_SLOT_OWNER,
  buildModulationCatalog,
  preflightExplicitMorphBankSlots,
  preflightMorphBankRouteSlots,
} from './device-modulation.js';
import { resolveParameterValue } from './graph-workspace.js';
import { encodeModRouteCommand, encodeMorphBankPayload } from './wasm-bridge.js';
import { configuredWorkspaceType } from './workspace-types.js';

/**
 * Resolve a site ID or numeric index against an explicit `siteIds` array or `editorMeta` object.
 * Returns `-1` when not found.
 */
export function resolveMorphSiteIndex(idOrIndex, siteIdsOrMeta = null) {
  if (typeof idOrIndex === 'number') {
    const idx = Math.round(idOrIndex);
    return Number.isInteger(idx) && idx >= 0 ? idx : -1;
  }
  const key = String(idOrIndex);
  const siteIds = Array.isArray(siteIdsOrMeta)
    ? siteIdsOrMeta
    : Array.isArray(siteIdsOrMeta?.siteIds)
      ? siteIdsOrMeta.siteIds
      : Array.isArray(siteIdsOrMeta?.sites)
        ? siteIdsOrMeta.sites.map((s, i) =>
            typeof s?.id === 'string' && s.id.length > 0 ? s.id : `site-${i}`,
          )
        : [];
  return siteIds.indexOf(key);
}

/**
 * Build a `compileMorphBank` context from a live `pluginRuntime` / `custom-view` snapshot
 * (`snapshot.graph.endpoints`, `snapshot.graph.signal.{nodes,connections,initialParameters}`,
 * `snapshot.modulation.{sources,routes}`, and `snapshot.morphBankSlots`).
 *
 * Keeps shared `ControlValue` endpoints for base edits, axes, and locks while expanding
 * polyphonic destinations across all voices for modulation routes — identical to `BrowserDeviceHost`.
 */
export function createMorphCompileContextFromSnapshot(snapshot, options = {}) {
  const graph = snapshot?.graph ?? {};
  const endpoints = Array.isArray(graph.endpoints) ? graph.endpoints : [];
  const signal = graph.signal ?? {};
  const nodes = Array.isArray(signal.nodes) ? signal.nodes : [];
  const connections = Array.isArray(signal.connections) ? signal.connections : [];
  const initialParams = Array.isArray(signal.initialParameters) ? signal.initialParameters : [];
  const modulation = snapshot?.modulation ?? {};
  const rawSources = Array.isArray(modulation.sources) ? modulation.sources : [];
  const rawRoutes = Array.isArray(modulation.routes) ? modulation.routes : [];
  const maxModRoutes = Number.isInteger(options.maxModRoutes)
    ? Math.max(1, Math.min(MAX_MOD_ROUTES, options.maxModRoutes))
    : MAX_MOD_ROUTES;

  const currentByKey = new Map();
  for (const p of initialParams) {
    if (p && Number.isInteger(p.nodeId) && Number.isInteger(p.id) && Number.isFinite(p.value)) {
      currentByKey.set(`${p.nodeId}:${p.id}`, p.value);
    }
  }

  const viewByPath = new Map();
  const collectViewItems = (items) => {
    if (!Array.isArray(items)) return;
    for (const item of items) {
      if (!item || typeof item !== 'object') continue;
      if (typeof item.path === 'string' && item.path.length > 0 && !viewByPath.has(item.path)) {
        viewByPath.set(item.path, item);
      }
      if (Array.isArray(item.children)) collectViewItems(item.children);
      if (Array.isArray(item.tabs)) {
        for (const tab of item.tabs) {
          if (Array.isArray(tab?.children)) collectViewItems(tab.children);
        }
      }
    }
  };
  collectViewItems(snapshot?.view);

  const { polyTargetsByPath, modSources, modSourceByKey } = buildModulationCatalog(
    endpoints,
    nodes,
    connections,
    rawSources,
    configuredWorkspaceType,
  );

  const nodesById = new Map(nodes.map((n) => [n.id, n]));
  const byName = new Map();
  const byPath = new Map();
  for (const ep of endpoints) {
    if (!ep || !Number.isInteger(ep.nodeId)) continue;
    const paramId = Number.isInteger(ep.id) ? ep.id : 0;
    const path = typeof ep.path === 'string' && ep.path.length > 0 ? ep.path : `/${ep.nodeId}`;
    const name = path.replace(/^\//, '');
    const viewItem = viewByPath.get(path) ?? null;
    const fanout = polyTargetsByPath.get(path);
    const paramTarget = fanout?.[0] ?? { nodeId: ep.nodeId, paramId };
    const targetNode = nodesById.get(paramTarget.nodeId);
    const targetSpec = targetNode ? configuredWorkspaceType(targetNode) : null;
    const paramDesc = targetSpec?.parameters?.find((p) => p.id === paramTarget.paramId) ?? null;
    const min = Number.isFinite(ep.min) ? Number(ep.min) : 0;
    const max = Number.isFinite(ep.max) ? Number(ep.max) : 1;
    const defaultVal = Number.isFinite(ep.default) ? Number(ep.default) : min;
    const value = currentByKey.get(`${ep.nodeId}:${paramId}`) ?? defaultVal;
    const discrete = Boolean(viewItem?.discrete ?? ep.discrete ?? paramDesc?.discrete);
    const scale = viewItem?.scale === 'log' || ep.scale === 'log' ? 'log' : 'linear';
    const choices = Array.isArray(viewItem?.choices)
      ? viewItem.choices
      : Array.isArray(ep.choices)
        ? ep.choices
        : Array.isArray(paramDesc?.choices)
          ? paramDesc.choices
          : null;
    const entry = {
      name,
      path,
      endpoint: { nodeId: ep.nodeId, id: paramId, min, max, default: defaultVal },
      meta: {
        label: viewItem?.label ?? ep.label ?? name,
        path,
        min,
        max,
        default: defaultVal,
        discrete,
        scale,
        ...(choices ? { choices } : {}),
      },
      value,
    };
    byPath.set(path, entry);
    byName.set(name, entry);
    const shortName = name.includes('/') ? name.split('/').at(-1) : null;
    if (shortName && !byName.has(shortName)) {
      byName.set(shortName, entry);
    }
  }

  let slotOwners;
  if (Array.isArray(options.slotOwners)) {
    slotOwners = options.slotOwners;
  } else {
    slotOwners = new Array(maxModRoutes).fill(null);
    const bankSlotSet = new Set(
      Array.isArray(options.morphBankSlots)
        ? options.morphBankSlots
        : Array.isArray(snapshot?.morphBankSlots)
          ? snapshot.morphBankSlots
          : [],
    );
    for (let i = 0; i < rawRoutes.length; i++) {
      const r = rawRoutes[i];
      const slot = Number.isInteger(r?.slot) ? r.slot : i;
      if (slot < 0 || slot >= maxModRoutes) continue;
      if (bankSlotSet.has(slot)) continue;
      const id =
        r.id ??
        `${r.srcKey ?? r.srcSlot}->${(r.dstPath ?? `${r.dstNodeId}:${r.dstParamId}`).replace(/^\//, '')}`;
      slotOwners[slot] = id;
    }
    for (const slot of bankSlotSet) {
      if (Number.isInteger(slot) && slot >= 0 && slot < maxModRoutes) {
        slotOwners[slot] = MORPH_BANK_SLOT_OWNER;
      }
    }
  }

  const lookupControl = (selector) => {
    if (typeof selector !== 'string') return null;
    return selector.startsWith('/')
      ? (byPath.get(selector) ?? byName.get(selector.replace(/^\//, '')) ?? null)
      : (byName.get(selector) ?? byPath.get(`/${selector}`) ?? null);
  };

  return {
    maxModRoutes,
    slotOwners,
    resolveControl(selector, { required = false } = {}) {
      const found = lookupControl(selector);
      if (!found && required) {
        fail(
          `Unknown control ${JSON.stringify(selector)}. Controls: ${[...byName.keys()].join(', ') || 'none'}`,
        );
      }
      return found;
    },
    normalizeControlValue(entry, rawValue) {
      const number = resolveParameterValue(entry.meta, rawValue, entry.meta.label);
      if (!Number.isFinite(number) || number < entry.meta.min || number > entry.meta.max) {
        fail(
          `Invalid ${entry.name} value ${rawValue}; expected ${entry.meta.min} to ${entry.meta.max}`,
        );
      }
      return number;
    },
    resolveModSource(src) {
      const key =
        typeof src === 'string'
          ? src.trim().replace(/^\//, '')
          : src && typeof src === 'object' && typeof src.key === 'string'
            ? src.key.trim().replace(/^\//, '')
            : '';
      const found = modSourceByKey.get(key);
      if (!found) {
        const avail = modSources.map((s) => s.key).join(', ') || 'none';
        fail(`Unknown modulation source ${JSON.stringify(src)}. Sources: ${avail}`);
      }
      return found;
    },
    resolveModDestination(dst) {
      const entry = lookupControl(dst);
      if (!entry) {
        fail(`Unknown modulation destination ${JSON.stringify(dst)}`);
      }
      const polyTargets = polyTargetsByPath.get(entry.meta.path);
      return {
        name: entry.name,
        path: entry.meta.path,
        min: entry.meta.min,
        max: entry.meta.max,
        targets: polyTargets ?? [{ nodeId: entry.endpoint.nodeId, paramId: entry.endpoint.id }],
        isPoly: Boolean(polyTargets),
      };
    },
  };
}

/**
 * Pure, shared RT `MorphBank` compiler used by both `BrowserDeviceHost` and native
 * `mountCustomView` / WebView faces.
 *
 * - Resolves axes, locks, protected params, log scales, discrete flags, and `gateMap` links
 *   against the shared control endpoint catalog (never substituting a single poly voice node).
 * - Synthesizes & groups `sites[].modRoutes` with full polyphonic voice fanout.
 * - Atomically preflights concrete modulation route slots against `context.slotOwners`,
 *   preserving every permanent/live route and rejecting overflow without mutating state.
 * - Returns `{ mode, meta, data, siteIds, params, modRoutes, allocatedSlots, retiredSlots, editorMeta }`.
 */
export function compileMorphBank(spec, context) {
  if (!spec || typeof spec !== 'object') {
    fail('setMorphBank expects a morph bank specification object');
  }
  if (!context || typeof context !== 'object') {
    fail('compileMorphBank requires a compile context');
  }
  const sites = Array.isArray(spec.sites) ? spec.sites : [];
  if (sites.length === 0 || sites.length > 16) {
    fail('setMorphBank requires between 1 and 16 sites');
  }
  const mode = spec.mode ?? (sites.length === 2 ? '1d' : 'voronoi');
  const maxModRoutes = Number.isInteger(context.maxModRoutes)
    ? context.maxModRoutes
    : MAX_MOD_ROUTES;
  const slotOwners = Array.isArray(context.slotOwners)
    ? context.slotOwners
    : new Array(maxModRoutes).fill(null);

  const ownerTag =
    typeof context.ownerTag === 'string' && context.ownerTag.length > 0
      ? context.ownerTag
      : MORPH_BANK_SLOT_OWNER;
  const resolveAxis = (axis) => {
    if (axis == null) return null;
    if (typeof axis === 'object' && Number.isInteger(axis.nodeId)) {
      return {
        nodeId: axis.nodeId,
        paramId: axis.paramId ?? 0,
        min: axis.min ?? 0,
        max: axis.max ?? 1,
      };
    }
    const entry = context.resolveControl(axis, { required: true });
    return {
      nodeId: entry.endpoint.nodeId,
      paramId: entry.endpoint.id,
      min: entry.endpoint.min,
      max: entry.endpoint.max,
    };
  };
  const xAxis = resolveAxis(spec.axes?.x);
  const yAxis = resolveAxis(spec.axes?.y);

  const axisKeys = new Set();
  if (xAxis) axisKeys.add(`${xAxis.nodeId}:${xAxis.paramId}`);
  if (yAxis) axisKeys.add(`${yAxis.nodeId}:${yAxis.paramId}`);

  const lockedKeys = new Set();
  for (const sel of spec.locked ?? []) {
    const entry = context.resolveControl(sel, { required: true });
    lockedKeys.add(`${entry.endpoint.nodeId}:${entry.endpoint.id}`);
  }
  const protectedKeys = new Set();
  for (const sel of spec.protected ?? []) {
    const entry = context.resolveControl(sel, { required: true });
    protectedKeys.add(`${entry.endpoint.nodeId}:${entry.endpoint.id}`);
  }

  const gateMap = spec.gateMap && typeof spec.gateMap === 'object' ? spec.gateMap : null;

  let params;
  if (Array.isArray(spec.params)) {
    params = spec.params.map((p) => ({ ...p }));
  } else {
    const controlNames = new Set();
    for (const site of sites) {
      const vals = site?.values ?? site?.preset?.values ?? {};
      for (const key of Object.keys(vals)) controlNames.add(key);
      const sw = site?.switches ?? site?.preset?.switches ?? {};
      for (const key of Object.keys(sw)) controlNames.add(key);
    }
    params = [];
    for (const controlKey of controlNames) {
      const entry = context.resolveControl(controlKey, { required: false });
      if (!entry) continue;
      const targetKey = `${entry.endpoint.nodeId}:${entry.endpoint.id}`;
      if (axisKeys.has(targetKey)) continue;
      const initial = Number.isFinite(entry.value) ? entry.value : entry.endpoint.default;
      const siteValues = sites.map((site) => {
        const vals = site?.values ?? site?.preset?.values ?? {};
        const sw = site?.switches ?? site?.preset?.switches ?? {};
        const raw = Object.hasOwn(sw, controlKey)
          ? sw[controlKey]
          : Object.hasOwn(sw, entry.meta.path)
            ? sw[entry.meta.path]
            : Object.hasOwn(vals, controlKey)
              ? vals[controlKey]
              : Object.hasOwn(vals, entry.meta.path)
                ? vals[entry.meta.path]
                : initial;
        return context.normalizeControlValue(entry, raw);
      });
      const gateControl = gateMap
        ? (gateMap[controlKey] ?? gateMap[entry.name] ?? gateMap[entry.meta.path] ?? null)
        : null;
      params.push({
        nodeId: entry.endpoint.nodeId,
        paramId: entry.endpoint.id,
        discrete: entry.meta.discrete,
        log: !entry.meta.discrete && entry.meta.scale === 'log',
        locked: lockedKeys.has(targetKey),
        protected: protectedKeys.has(targetKey),
        min: entry.endpoint.min,
        max: entry.endpoint.max,
        initial,
        siteValues,
        ...(gateControl != null ? { gateControl } : {}),
      });
    }
  }

  // Resolve optional `gateControl` / `gateMap` links into packed `gateParamIndex` indices.
  if (params.length > 0) {
    const targetIndex = new Map();
    for (let i = 0; i < params.length; i++) {
      targetIndex.set(`${params[i].nodeId}:${params[i].paramId ?? params[i].localId ?? 0}`, i);
    }
    for (const p of params) {
      if (Number.isInteger(p.gateParamIndex)) continue;
      const gateSel = p.gateControl ?? null;
      if (gateSel == null) continue;
      const gateEntry = context.resolveControl(gateSel, { required: false });
      if (!gateEntry) continue;
      const idx = targetIndex.get(`${gateEntry.endpoint.nodeId}:${gateEntry.endpoint.id}`);
      if (idx !== undefined) {
        p.gateParamIndex = idx;
      }
    }
  }

  // Synthesize or validate concrete `modRoutes` with unified slot-budget preflight so
  // permanent and live/global route slots are preserved atomically and overflow fails cleanly.
  let modRoutes = [];
  let allocatedSlots = [];
  let retiredSlots = [];
  const hasExplicitRoutes = Array.isArray(spec.modRoutes) && spec.modRoutes.length > 0;

  if (hasExplicitRoutes) {
    const allHaveExplicitSlot = spec.modRoutes.every((r) => Number.isInteger(r?.slot));
    if (allHaveExplicitSlot) {
      const preflight = preflightExplicitMorphBankSlots(
        slotOwners,
        spec.modRoutes.map((r) => r.slot),
        maxModRoutes,
      );
      allocatedSlots = preflight.slots;
      retiredSlots = preflight.retiredSlots;
      modRoutes = spec.modRoutes.map((r, i) => {
        const slot = allocatedSlots[i];
        const baseCmd = Array.isArray(r.baseCmd)
          ? (() => {
              const copy = [...r.baseCmd];
              copy[0] = slot;
              return copy;
            })()
          : encodeModRouteCommand({ ...r, active: true, amount: 0 }, slot);
        return {
          ...r,
          slot,
          baseCmd,
        };
      });
    } else {
      const preflight = preflightMorphBankRouteSlots(
        slotOwners,
        spec.modRoutes.length,
        maxModRoutes,
      );
      allocatedSlots = preflight.slots;
      retiredSlots = preflight.retiredSlots;
      modRoutes = spec.modRoutes.map((r, i) => {
        const slot = allocatedSlots[i];
        const baseCmd = Array.isArray(r.baseCmd)
          ? (() => {
              const copy = [...r.baseCmd];
              copy[0] = slot;
              return copy;
            })()
          : encodeModRouteCommand({ ...r, active: true, amount: 0 }, slot);
        return {
          ...r,
          slot,
          baseCmd,
        };
      });
    }
  } else {
    const hasSiteRoutes = sites.some((s) => {
      const list = s?.modRoutes ?? s?.preset?.modRoutes;
      return Array.isArray(list) && list.length > 0;
    });
    if (hasSiteRoutes) {
      const grouped = new Map();
      for (let siteIdx = 0; siteIdx < sites.length; siteIdx++) {
        const list = sites[siteIdx]?.modRoutes ?? sites[siteIdx]?.preset?.modRoutes ?? [];
        if (!Array.isArray(list)) continue;
        for (const route of list) {
          if (!route || typeof route !== 'object' || route.bypass) continue;
          const amount = Number(route.amount ?? 0);
          if (!Number.isFinite(amount) || Math.abs(amount) < 1e-6) continue;
          let srcMeta;
          let dstMeta;
          let auxMeta = null;
          try {
            srcMeta = context.resolveModSource(route.src);
            dstMeta = context.resolveModDestination(route.dst);
            if (route.aux != null) auxMeta = context.resolveModSource(route.aux);
          } catch {
            continue;
          }
          const power = Number.isFinite(route.power) ? Number(route.power) : 0;
          const scale = route.scale === 'log' ? 'log' : 'linear';
          const bipolar = Boolean(route.bipolar);
          const stereo = Boolean(route.stereo);
          const min = Number.isFinite(route.min) ? Number(route.min) : dstMeta.min;
          const max = Number.isFinite(route.max) ? Number(route.max) : dstMeta.max;
          const auxAmount = Number.isFinite(route.auxAmount) ? Number(route.auxAmount) : 1;
          for (let tIdx = 0; tIdx < dstMeta.targets.length; tIdx++) {
            const target = dstMeta.targets[tIdx];
            const srcSlot =
              dstMeta.isPoly && srcMeta.voiceSlots && srcMeta.voiceSlots[tIdx] !== undefined
                ? srcMeta.voiceSlots[tIdx]
                : srcMeta.slot;
            const auxSrcSlot = auxMeta
              ? dstMeta.isPoly && auxMeta.voiceSlots && auxMeta.voiceSlots[tIdx] !== undefined
                ? auxMeta.voiceSlots[tIdx]
                : auxMeta.slot
              : undefined;
            const key = [
              srcSlot,
              target.nodeId,
              target.paramId,
              auxSrcSlot ?? -1,
              bipolar ? 1 : 0,
              stereo ? 1 : 0,
              scale,
              power,
              min,
              max,
              auxAmount,
            ].join('|');
            let entry = grouped.get(key);
            if (!entry) {
              entry = {
                srcSlot,
                dstNodeId: target.nodeId,
                dstParamId: target.paramId,
                bipolar,
                stereo,
                bypass: false,
                power,
                scale,
                min,
                max,
                ...(auxSrcSlot !== undefined ? { auxSrcSlot, auxAmount } : {}),
                siteDepths: new Array(sites.length).fill(0),
              };
              grouped.set(key, entry);
            }
            entry.siteDepths[siteIdx] = Math.max(-4, Math.min(4, amount));
          }
        }
      }
      const entries = [...grouped.values()];
      const preflight = preflightMorphBankRouteSlots(
        slotOwners,
        entries.length,
        maxModRoutes,
        ownerTag,
      );
      allocatedSlots = preflight.slots;
      retiredSlots = preflight.retiredSlots;
      modRoutes = entries.map((entry, idx) => {
        const slot = allocatedSlots[idx];
        return {
          slot,
          baseCmd: encodeModRouteCommand({ ...entry, active: true, amount: 0 }, slot),
          siteDepths: entry.siteDepths,
        };
      });
    } else {
      const preflight = preflightMorphBankRouteSlots(slotOwners, 0, maxModRoutes, ownerTag);
      allocatedSlots = preflight.slots;
      retiredSlots = preflight.retiredSlots;
      modRoutes = [];
    }
  }

  const encoded = encodeMorphBankPayload({
    mode,
    sites,
    params,
    modRoutes,
    smoothingMs: spec.smoothingMs,
    prewarm: spec.prewarm,
    axes: xAxis ? { x: xAxis, y: yAxis } : null,
  });

  const siteIds = sites.map((s, idx) =>
    typeof s?.id === 'string' && s.id.length > 0 ? s.id : `site-${idx}`,
  );

  let editorMeta = null;
  if (spec.editorMeta !== undefined && spec.editorMeta !== null) {
    if (typeof spec.editorMeta === 'object' && !Array.isArray(spec.editorMeta)) {
      editorMeta = {
        siteIds,
        ...spec.editorMeta,
      };
    } else {
      editorMeta = spec.editorMeta;
    }
  } else if (sites.some((s) => typeof s?.id === 'string' && s.id.length > 0)) {
    editorMeta = { siteIds };
  }

  return {
    mode,
    meta: encoded.meta,
    data: encoded.data,
    siteIds,
    params,
    modRoutes,
    allocatedSlots,
    retiredSlots,
    editorMeta,
  };
}
