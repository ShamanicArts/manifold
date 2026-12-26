// @ts-self-types="./patch-morph.d.ts"
import { isDevice } from './device.js';
import {
  controlValue,
  crossfadeRouter,
  partialMorph,
  partialSet,
  sineBank,
  temporalResynth,
} from './primitives.js';

const DEFAULT_HYSTERESIS_LOW = 0.45;
const DEFAULT_HYSTERESIS_HIGH = 0.55;
const SETTLE_EPSILON = 1e-5;
const ROUTE_ACTIVE_EPSILON = 1e-6;

function clamp01(value) {
  const n = Number(value);
  if (!Number.isFinite(n)) return 0;
  return n < 0 ? 0 : n > 1 ? 1 : n;
}

function isPlainObject(value) {
  return Boolean(value) && typeof value === 'object' && !Array.isArray(value);
}

function stripLeadingSlash(key) {
  return typeof key === 'string' && key.startsWith('/') ? key.slice(1) : String(key ?? '');
}

function normalizeControlMap(map) {
  const out = {};
  if (!isPlainObject(map)) return out;
  for (const [rawKey, rawVal] of Object.entries(map)) {
    const key = stripLeadingSlash(rawKey);
    if (typeof rawVal === 'boolean') {
      out[key] = rawVal ? 1 : 0;
    } else if (typeof rawVal === 'number' && Number.isFinite(rawVal)) {
      out[key] = rawVal;
    } else if (typeof rawVal === 'string') {
      out[key] = rawVal;
    }
  }
  return out;
}

function canonicalRouteKey(route) {
  if (typeof route.id === 'string' && route.id.trim()) return route.id.trim();
  const src = stripLeadingSlash(route.src ?? route.srcKey ?? '');
  const dst = stripLeadingSlash(route.dst ?? route.dstPath ?? '');
  return `${src}->${dst}`;
}

function normalizeModRoutes(routes) {
  if (!Array.isArray(routes)) return [];
  const byKey = new Map();
  for (const raw of routes) {
    if (!isPlainObject(raw)) continue;
    const src = stripLeadingSlash(raw.src ?? raw.srcKey ?? '');
    const dst = stripLeadingSlash(raw.dst ?? raw.dstPath ?? '');
    if (!src || !dst) continue;
    const id = canonicalRouteKey({ ...raw, src, dst });
    if (byKey.has(id)) continue;
    const amount = Number.isFinite(raw.amount) ? raw.amount : 0;
    byKey.set(id, {
      id,
      src,
      dst,
      amount: raw.bypass ? 0 : amount,
      bipolar: Boolean(raw.bipolar),
      stereo: Boolean(raw.stereo),
      bypass: false,
      power: Number.isFinite(raw.power) ? raw.power : 0,
      scale: raw.scale === 'log' ? 'log' : 'linear',
      ...(Number.isFinite(raw.min) ? { min: raw.min } : {}),
      ...(Number.isFinite(raw.max) ? { max: raw.max } : {}),
      ...(raw.aux != null ? { aux: stripLeadingSlash(raw.aux) } : {}),
      ...(Number.isFinite(raw.auxAmount) ? { auxAmount: raw.auxAmount } : {}),
    });
  }
  return [...byKey.values()];
}

function resolveCornerPreset(corner, presetsList, controlsMeta) {
  if (corner === null || corner === undefined) return null;
  let source = corner;
  if (typeof corner === 'string') {
    const trimmed = corner.trim();
    const lower = trimmed.toLowerCase();
    source =
      presetsList.find((p) => p?.name === trimmed) ??
      presetsList.find((p) => typeof p?.name === 'string' && p.name.toLowerCase() === lower);
    if (!source) {
      throw new RangeError(`Unknown morph corner preset "${corner}"`);
    }
  }
  if (!isPlainObject(source)) {
    throw new TypeError('Each morph corner must be a preset name, PresetV2, or control map');
  }

  const hasPresetShape =
    isPlainObject(source.values) ||
    source.schemaVersion === 2 ||
    isPlainObject(source.switches) ||
    Array.isArray(source.modRoutes);

  const rawValues = hasPresetShape
    ? normalizeControlMap(source.values)
    : normalizeControlMap(source);
  const rawSwitches = hasPresetShape ? normalizeControlMap(source.switches) : {};
  const values = {};
  const switches = { ...rawSwitches };

  for (const [key, val] of Object.entries(rawValues)) {
    const meta = controlsMeta[key];
    if (meta?.discrete || Object.hasOwn(switches, key)) {
      if (!Object.hasOwn(switches, key)) {
        switches[key] = val;
      }
    } else if (typeof val === 'number' && Number.isFinite(val)) {
      values[key] = val;
    } else if (typeof val === 'string') {
      switches[key] = val;
    }
  }

  return {
    name: typeof source.name === 'string' ? source.name : null,
    values,
    switches,
    modRoutes: normalizeModRoutes(source.modRoutes),
  };
}

function computeCornerWeights(mode, x, y) {
  if (mode === '1d') {
    return [1 - x, x];
  }
  const ix = 1 - x;
  const iy = 1 - y;
  return [ix * iy, x * iy, ix * y, x * y];
}

function resolveDiscreteSwitch(key, cornerList, weights, latchedState, hystLow, hystHigh, commit) {
  const weightByVal = new Map();
  for (let i = 0; i < cornerList.length; i++) {
    const corner = cornerList[i];
    const w = weights[i];
    if (Object.hasOwn(corner.switches, key)) {
      const val = corner.switches[key];
      weightByVal.set(val, (weightByVal.get(val) ?? 0) + w);
    } else if (Object.hasOwn(corner.values, key)) {
      const val = corner.values[key];
      weightByVal.set(val, (weightByVal.get(val) ?? 0) + w);
    }
  }

  if (weightByVal.size === 0) return undefined;
  if (weightByVal.size === 1) {
    const [only] = weightByVal.keys();
    if (commit) latchedState.set(key, only);
    return only;
  }

  const distinct = [...weightByVal.keys()];
  let current = latchedState.has(key) ? latchedState.get(key) : undefined;

  if (current === undefined || !weightByVal.has(current)) {
    // Initialize latch to the highest-weight value (breaking ties in corner order).
    let bestVal = distinct[0];
    let bestW = -1;
    for (const [val, w] of weightByVal.entries()) {
      if (w > bestW) {
        bestW = w;
        bestVal = val;
      }
    }
    if (commit) latchedState.set(key, bestVal);
    return bestVal;
  }

  // Binary 2-value switch: exact low/high deadband hysteresis (default 0.45 / 0.55).
  if (distinct.length === 2) {
    const [v0, v1] = distinct;
    const numericOrder = typeof v0 === 'number' && typeof v1 === 'number' ? v0 <= v1 : true;
    const offVal = numericOrder ? v0 : v1;
    const onVal = numericOrder ? v1 : v0;
    const onWeight = weightByVal.get(onVal) ?? 0;

    let next = current;
    if (current === offVal && onWeight >= hystHigh) {
      next = onVal;
    } else if (current === onVal && onWeight <= hystLow) {
      next = offVal;
    }
    if (commit) latchedState.set(key, next);
    return next;
  }

  // Multi-state discrete switch (>2 distinct corner choices): require margin >= (high - low).
  const margin = Math.max(0, hystHigh - hystLow);
  const currentW = weightByVal.get(current) ?? 0;
  let bestVal = current;
  let bestW = currentW;
  for (const [val, w] of weightByVal.entries()) {
    if (w > bestW) {
      bestW = w;
      bestVal = val;
    }
  }
  const next = bestVal !== current && bestW - currentW >= margin ? bestVal : current;
  if (commit) latchedState.set(key, next);
  return next;
}

/**
 * Tier 1 — Zero-Extra-Voice Playable Patch Morpher.
 *
 * Smoothly interpolates continuous controls (respecting `scale: 'log'`),
 * matched & unmatched `modRoutes`, and applies deadband hysteresis (`0.45 / 0.55`)
 * to discrete switches across 1D (`{ a, b }`) or 2D XY (`{ a, b, c, d }`) corners.
 */
export function createPatchMorpher(targetOrOptions, maybeOptions) {
  let target = targetOrOptions;
  let options = maybeOptions;
  if (
    options === undefined &&
    isPlainObject(targetOrOptions) &&
    typeof targetOrOptions.setControls !== 'function' &&
    typeof targetOrOptions.setControl !== 'function' &&
    ('corners' in targetOrOptions ||
      'a' in targetOrOptions ||
      'smoothingMs' in targetOrOptions ||
      'hysteresisLow' in targetOrOptions)
  ) {
    target = null;
    options = targetOrOptions;
  }
  options = options ?? {};

  const controlsMeta = {
    ...(isPlainObject(target?.controls) ? target.controls : {}),
    ...(isPlainObject(options.controls) ? options.controls : {}),
  };
  const presetsSource = () => [
    ...(Array.isArray(options.presets) ? options.presets : []),
    ...(Array.isArray(target?.presets) ? target.presets : []),
  ];

  const smoothingMs = Math.max(0, Number(options.smoothingMs ?? 0) || 0);
  const hysteresisLow = Number.isFinite(options.hysteresisLow)
    ? options.hysteresisLow
    : DEFAULT_HYSTERESIS_LOW;
  const hysteresisHigh = Number.isFinite(options.hysteresisHigh)
    ? options.hysteresisHigh
    : DEFAULT_HYSTERESIS_HIGH;
  if (hysteresisLow < 0 || hysteresisHigh > 1 || hysteresisLow > hysteresisHigh) {
    throw new RangeError(
      `Invalid hysteresis bounds [${hysteresisLow}, ${hysteresisHigh}]; expected 0 <= low <= high <= 1`,
    );
  }
  const autoApply = options.autoApply !== false;
  const autoTick =
    options.autoTick !== undefined
      ? Boolean(options.autoTick)
      : smoothingMs > 0 && typeof globalThis.requestAnimationFrame === 'function';

  let mode = '1d';
  let cornerList = [];
  let continuousKeys = [];
  let switchKeys = [];
  let routeKeys = [];
  let currentX = clamp01(options.initialX ?? options.initialMorph ?? 0);
  let currentY = clamp01(options.initialY ?? 0);
  let targetX = currentX;
  let targetY = currentY;
  let disposed = false;
  let rafId = null;
  let lastRafMs = null;
  const latchedSwitches = new Map();
  const activeRouteIds = new Set();

  function rebuildSchema() {
    const contSet = new Set();
    const swSet = new Set();
    const rSet = new Set();

    for (const corner of cornerList) {
      for (const key of Object.keys(corner.switches)) swSet.add(key);
    }
    for (const corner of cornerList) {
      for (const key of Object.keys(corner.values)) {
        if (controlsMeta[key]?.discrete || swSet.has(key)) {
          swSet.add(key);
        } else {
          contSet.add(key);
        }
      }
      for (const route of corner.modRoutes) {
        rSet.add(route.id);
      }
    }

    continuousKeys = [...contSet];
    switchKeys = [...swSet];
    routeKeys = [...rSet];
    // Drop latches for keys no longer present in active corners.
    for (const key of [...latchedSwitches.keys()]) {
      if (!swSet.has(key)) latchedSwitches.delete(key);
    }
  }

  function setCorners(corners) {
    if (!isPlainObject(corners)) {
      throw new TypeError('setCorners expects { a, b } or { a, b, c, d }');
    }
    const list = presetsSource();
    const a = resolveCornerPreset(corners.a, list, controlsMeta);
    const b = resolveCornerPreset(corners.b, list, controlsMeta);
    if (!a || !b) {
      throw new TypeError('setCorners requires at least corners a and b');
    }
    const hasC = corners.c !== undefined && corners.c !== null;
    const hasD = corners.d !== undefined && corners.d !== null;
    if (hasC !== hasD) {
      throw new TypeError('2D XY morphing requires all four corners { a, b, c, d }');
    }
    if (hasC && hasD) {
      const c = resolveCornerPreset(corners.c, list, controlsMeta);
      const d = resolveCornerPreset(corners.d, list, controlsMeta);
      mode = '2d';
      cornerList = [a, b, c, d];
    } else {
      mode = '1d';
      cornerList = [a, b];
    }
    latchedSwitches.clear();
    rebuildSchema();
    // Seed initial latches at current position without firing host I/O yet.
    computeSnapshot(currentX, currentY, true);
    return morpher;
  }

  function computeSnapshot(x, y, commitHysteresis) {
    const cx = clamp01(x);
    const cy = mode === '2d' ? clamp01(y) : 0;
    const weights = computeCornerWeights(mode, cx, cy);
    const values = {};
    const switches = {};
    const modRoutes = [];

    for (const key of continuousKeys) {
      const meta = controlsMeta[key];
      let fallback = Number.isFinite(meta?.default) ? meta.default : null;
      if (fallback === null) {
        for (const corner of cornerList) {
          if (Object.hasOwn(corner.values, key)) {
            fallback = corner.values[key];
            break;
          }
        }
      }
      fallback ??= 0;

      const cornerVals = cornerList.map((corner) =>
        Object.hasOwn(corner.values, key) ? corner.values[key] : fallback,
      );
      const useLog = meta?.scale === 'log' && cornerVals.every((v) => v > 0);
      let interp = 0;
      if (useLog) {
        let logSum = 0;
        for (let i = 0; i < cornerVals.length; i++) {
          logSum += weights[i] * Math.log(cornerVals[i]);
        }
        interp = Math.exp(logSum);
      } else {
        for (let i = 0; i < cornerVals.length; i++) {
          interp += weights[i] * cornerVals[i];
        }
      }
      if (Number.isFinite(meta?.min)) interp = Math.max(meta.min, interp);
      if (Number.isFinite(meta?.max)) interp = Math.min(meta.max, interp);
      values[key] = interp;
    }

    for (const key of switchKeys) {
      const resolved = resolveDiscreteSwitch(
        key,
        cornerList,
        weights,
        latchedSwitches,
        hysteresisLow,
        hysteresisHigh,
        commitHysteresis,
      );
      if (resolved !== undefined) {
        switches[key] = resolved;
      }
    }

    for (const routeId of routeKeys) {
      let amount = 0;
      let dominant = null;
      let dominantWeight = -1;
      let definedWeightSum = 0;
      let powerWeighted = 0;
      let auxAmountWeighted = 0;
      let hasAux = false;

      for (let i = 0; i < cornerList.length; i++) {
        const w = weights[i];
        const found = cornerList[i].modRoutes.find((r) => r.id === routeId);
        if (!found) continue;
        amount += w * found.amount;
        definedWeightSum += w;
        powerWeighted += w * (found.power ?? 0);
        if (found.aux != null) {
          hasAux = true;
          auxAmountWeighted += w * (found.auxAmount ?? 1);
        }
        if (w > dominantWeight || dominant === null) {
          dominantWeight = w;
          dominant = found;
        }
      }

      if (!dominant) continue;
      const power = definedWeightSum > 1e-9 ? powerWeighted / definedWeightSum : dominant.power;
      const auxAmount =
        hasAux && definedWeightSum > 1e-9
          ? auxAmountWeighted / definedWeightSum
          : dominant.auxAmount;
      modRoutes.push(
        Object.freeze({
          id: dominant.id,
          src: dominant.src,
          dst: dominant.dst,
          amount: Math.abs(amount) < 1e-12 ? 0 : amount,
          bipolar: dominant.bipolar,
          stereo: dominant.stereo,
          bypass: false,
          power,
          scale: dominant.scale,
          ...(dominant.min !== undefined ? { min: dominant.min } : {}),
          ...(dominant.max !== undefined ? { max: dominant.max } : {}),
          ...(dominant.aux !== undefined ? { aux: dominant.aux, auxAmount: auxAmount ?? 1 } : {}),
        }),
      );
    }

    const settled =
      Math.hypot(targetX - currentX, (mode === '2d' ? targetY : 0) - currentY) <= SETTLE_EPSILON;

    return Object.freeze({
      x: cx,
      y: cy,
      mode,
      settled,
      values: Object.freeze(values),
      switches: Object.freeze(switches),
      modRoutes: Object.freeze(modRoutes),
    });
  }

  function isLiveTargetReady() {
    if (!target || disposed) return false;
    if ('ready' in target && target.ready === false) return false;
    return typeof target.setControls === 'function' || typeof target.setControl === 'function';
  }

  async function applySnapshot(snapshot) {
    if (!isLiveTargetReady()) return snapshot;
    const merged = { ...snapshot.values, ...snapshot.switches };
    if (Object.keys(merged).length > 0) {
      if (typeof target.setControls === 'function') {
        await target.setControls(merged);
      } else if (typeof target.setControl === 'function') {
        await Promise.all(Object.entries(merged).map(([k, v]) => target.setControl(k, v)));
      }
    }

    if (typeof target.setModRoute === 'function' && snapshot.modRoutes.length > 0) {
      for (const route of snapshot.modRoutes) {
        if (Math.abs(route.amount) > ROUTE_ACTIVE_EPSILON) {
          await target.setModRoute(route);
          activeRouteIds.add(route.id);
        } else if (activeRouteIds.has(route.id) && typeof target.removeModRoute === 'function') {
          await target.removeModRoute(route.id);
          activeRouteIds.delete(route.id);
        }
      }
    }
    return snapshot;
  }

  function stopRaf() {
    if (rafId !== null && typeof globalThis.cancelAnimationFrame === 'function') {
      globalThis.cancelAnimationFrame(rafId);
    }
    rafId = null;
    lastRafMs = null;
  }

  function scheduleRaf() {
    if (disposed || !autoTick || rafId !== null) return;
    if (typeof globalThis.requestAnimationFrame !== 'function') return;
    rafId = globalThis.requestAnimationFrame((now) => {
      rafId = null;
      if (disposed) return;
      const dtMs = lastRafMs === null ? 16.667 : Math.max(0, now - lastRafMs);
      lastRafMs = now;
      const snap = step(dtMs);
      if (!snap.settled) {
        scheduleRaf();
      } else {
        lastRafMs = null;
      }
    });
  }

  function step(dtMs) {
    if (disposed) return computeSnapshot(currentX, currentY, false);
    const dt = Number(dtMs);
    if (!Number.isFinite(dt) || dt < 0) {
      throw new RangeError(`step(dtMs) expects a finite non-negative number (got ${dtMs})`);
    }
    const effTargetY = mode === '2d' ? targetY : 0;
    if (smoothingMs <= 0) {
      currentX = targetX;
      currentY = effTargetY;
    } else if (dt > 0) {
      const alpha = 1 - Math.exp(-dt / smoothingMs);
      currentX += (targetX - currentX) * alpha;
      currentY += (effTargetY - currentY) * alpha;
      if (Math.hypot(targetX - currentX, effTargetY - currentY) <= SETTLE_EPSILON) {
        currentX = targetX;
        currentY = effTargetY;
      }
    }
    const snap = computeSnapshot(currentX, currentY, true);
    if (autoApply && isLiveTargetReady()) {
      void applySnapshot(snap);
    }
    return snap;
  }

  function setMorphXY(x, y = 0) {
    if (disposed) return computeSnapshot(currentX, currentY, false);
    targetX = clamp01(x);
    targetY = mode === '2d' ? clamp01(y) : 0;
    if (smoothingMs <= 0) {
      currentX = targetX;
      currentY = targetY;
      const snap = computeSnapshot(currentX, currentY, true);
      if (autoApply && isLiveTargetReady()) {
        void applySnapshot(snap);
      }
      return snap;
    }
    scheduleRaf();
    return computeSnapshot(currentX, currentY, false);
  }

  function setMorph(t) {
    return setMorphXY(t, mode === '2d' ? targetY : 0);
  }

  function getPosition() {
    const effTargetY = mode === '2d' ? targetY : 0;
    return Object.freeze({
      x: currentX,
      y: currentY,
      targetX,
      targetY: effTargetY,
      mode,
      settled: Math.hypot(targetX - currentX, effTargetY - currentY) <= SETTLE_EPSILON,
    });
  }

  function evaluate(x, y) {
    if (x === undefined && y === undefined) {
      return computeSnapshot(currentX, currentY, false);
    }
    return computeSnapshot(x ?? currentX, y ?? (mode === '2d' ? currentY : 0), false);
  }

  async function apply() {
    if (disposed) return computeSnapshot(currentX, currentY, false);
    const snap = computeSnapshot(currentX, currentY, true);
    return applySnapshot(snap);
  }

  function dispose() {
    disposed = true;
    stopRaf();
    activeRouteIds.clear();
  }

  const morpher = Object.freeze({
    setCorners,
    setMorph,
    setMorphXY,
    step,
    getPosition,
    evaluate,
    apply,
    dispose,
  });

  if (options.corners) {
    setCorners(options.corners);
  } else if (options.a !== undefined && options.b !== undefined) {
    setCorners({
      a: options.a,
      b: options.b,
      ...(options.c !== undefined ? { c: options.c } : {}),
      ...(options.d !== undefined ? { d: options.d } : {}),
    });
  }

  return morpher;
}

function isPartialsStage(value) {
  if (!value || typeof value !== 'object') return false;
  if (value.signal === 'partials') return true;
  if (value.outputs && typeof value.outputs === 'object') {
    return Object.values(value.outputs).some((p) => p?.signal === 'partials');
  }
  return false;
}

function resolvePartialSource(device, baseKey, side, stageOrData, framesSpec) {
  if (stageOrData !== undefined && stageOrData !== null) {
    if (isPartialsStage(stageOrData)) {
      return { node: null, port: stageOrData };
    }
    if (
      isPlainObject(stageOrData) &&
      (stageOrData.fundamental !== undefined || stageOrData.partials || stageOrData.values)
    ) {
      const setNode = device.add(`${baseKey}_set_${side}`, partialSet);
      setNode.partials(stageOrData);
      return { node: setNode, port: setNode.outputs.out };
    }
    throw new TypeError(
      `createSpectralPatchMorph spectral ${side} expects a partials port/processor or partial-set data { fundamental, partials | values }`,
    );
  }

  if (framesSpec !== undefined && framesSpec !== null) {
    const spec = Array.isArray(framesSpec) ? { targets: framesSpec } : framesSpec;
    const targets = spec.targets ?? spec.frames;
    if (!Array.isArray(targets) || targets.length === 0) {
      throw new TypeError(
        `createSpectralPatchMorph frames${side.toUpperCase()} expects a non-empty array of partial targets`,
      );
    }
    const resynthNode = device.add(`${baseKey}_resynth_${side}`, temporalResynth, {
      smooth: spec.smooth ?? 1,
      contrast: spec.contrast ?? 1,
      speed: spec.speed ?? 1,
    });
    for (let i = 0; i < targets.length; i++) {
      const t = targets[i];
      resynthNode.partials(t.target === undefined ? { ...t, target: i } : t);
    }
    let posNode = null;
    if (spec.positionPort) {
      device.connect(spec.positionPort, resynthNode.inputs.position);
    } else {
      posNode = device.add(`${baseKey}_pos_${side}`, controlValue, {
        value: spec.position ?? 0.5,
      });
      device.connect(posNode.outputs.out, resynthNode.inputs.position);
    }
    return { node: resynthNode, positionNode: posNode, port: resynthNode.outputs.out };
  }

  throw new TypeError(
    `createSpectralPatchMorph mode "spectral" requires partials${side.toUpperCase()} / partialSet${side.toUpperCase()} / frames${side.toUpperCase()}`,
  );
}

/**
 * Tier 2 — Structural / Spectral Patch Morph Combinator for `Device` graphs.
 *
 * - `mode: 'crossfade'`: pairs `audioA` & `audioB` (optionally `audioC`, `audioD`)
 *   through an equal-power `crossfadeRouter` driven by a first-class automatable
 *   `morph` control (`0..1`, modulatable via `device.modRoute`).
 * - `mode: 'spectral'`: pairs two `SignalKind::Partials` streams (`partialSet` /
 *   `temporalResynth` / partials port) through `partialMorph` -> `sineBank` driven
 *   by a first-class automatable `morph` control (`0..1`, modulatable via `device.modRoute`).
 */
export function createSpectralPatchMorph(device, options = {}) {
  if (!isDevice(device)) {
    throw new TypeError('createSpectralPatchMorph expects a Manifold Device as its first argument');
  }
  if (!isPlainObject(options)) {
    throw new TypeError('createSpectralPatchMorph expects an options object');
  }

  const mode =
    options.mode ??
    (options.partialsA !== undefined ||
    options.partialsB !== undefined ||
    options.partialSetA !== undefined ||
    options.partialSetB !== undefined ||
    options.framesA !== undefined ||
    options.framesB !== undefined
      ? 'spectral'
      : 'crossfade');

  if (mode !== 'crossfade' && mode !== 'spectral') {
    throw new RangeError(
      `createSpectralPatchMorph mode must be "crossfade" or "spectral" (got "${mode}")`,
    );
  }

  const baseKey =
    typeof options.key === 'string' && options.key.trim() ? options.key.trim() : 'patch_morph';
  const controlName = options.controlName === undefined ? 'morph' : options.controlName;
  const label = options.label ?? 'Morph';
  const group = options.group;

  if (mode === 'crossfade') {
    const { audioA, audioB, audioC, audioD } = options;
    if (!audioA || !audioB) {
      throw new TypeError('createSpectralPatchMorph mode "crossfade" requires audioA and audioB');
    }
    const maxPos = audioD ? 3 : audioC ? 2 : 1;
    const initial = Math.max(0, Math.min(maxPos, Number(options.default ?? 0) || 0));
    const router = device.add(baseKey, crossfadeRouter, {
      position: initial,
      dim: 'Off',
      mono: 'Stereo',
      soloSide: 'Off',
      gainDb: options.gainDb ?? 0,
      mute: 'On',
    });
    device.connect(audioA, router.inputs.a);
    device.connect(audioB, router.inputs.b);
    if (audioC) device.connect(audioC, router.inputs.c);
    if (audioD) device.connect(audioD, router.inputs.d);

    let morphControl = null;
    if (controlName !== false) {
      morphControl = device.control(controlName, router.parameters.position, {
        label,
        min: 0,
        max: maxPos,
        default: initial,
        ...(group !== undefined ? { group } : {}),
      });
    }

    if (options.connectOutput === true) {
      if (!device.outputs.audio) {
        throw new Error('connectOutput: true requires device.outputs.audio');
      }
      device.connect(router.outputs.audio, device.outputs.audio);
    } else if (options.connectOutput) {
      device.connect(router.outputs.audio, options.connectOutput);
    }

    return Object.freeze({
      mode: 'crossfade',
      output: router.outputs.audio,
      control: morphControl,
      morph: morphControl,
      router,
      parameters: Object.freeze({
        morph: router.parameters.position,
      }),
      inputs: router.inputs,
      outputs: router.outputs,
    });
  }

  // mode === 'spectral'
  const srcA = resolvePartialSource(
    device,
    baseKey,
    'a',
    options.partialsA ?? options.partialSetA,
    options.framesA,
  );
  const srcB = resolvePartialSource(
    device,
    baseKey,
    'b',
    options.partialsB ?? options.partialSetB,
    options.framesB,
  );

  const initial = clamp01(options.default ?? 0);
  const morphNode = device.add(`${baseKey}_morph`, partialMorph, {
    position: initial,
    depth: options.depth ?? 1,
    curve: options.curve ?? 'Equal power',
  });

  device.connect(srcA.port, morphNode.inputs.a);
  device.connect(srcB.port, morphNode.inputs.b);

  let bank = null;
  if (options.resynth !== false) {
    bank = device.add(`${baseKey}_bank`, sineBank, {
      frequency: options.frequency ?? 220,
      amplitude: options.amplitude ?? 0.7,
      stereoSpread: options.stereoSpread ?? 0,
      unison: options.unison ?? 1,
      detuneCents: options.detuneCents ?? 0,
      drive: options.drive ?? 0,
    });
    device.connect(morphNode.outputs.out, bank.inputs.partials);
    if (options.pitch) {
      device.connect(options.pitch, bank.inputs.frequency);
    }
    if (options.sync) {
      device.connect(options.sync, bank.inputs.sync);
    }
  }

  let morphControl = null;
  if (controlName !== false) {
    morphControl = device.control(controlName, morphNode.parameters.position, {
      label,
      min: 0,
      max: 1,
      default: initial,
      ...(group !== undefined ? { group } : {}),
    });
  }

  const outPort = bank ? bank.outputs.out : morphNode.outputs.out;
  if (options.connectOutput === true) {
    if (!bank) {
      throw new Error('connectOutput: true requires resynth !== false (audio output)');
    }
    if (!device.outputs.audio) {
      throw new Error('connectOutput: true requires device.outputs.audio');
    }
    device.connect(bank.outputs.out, device.outputs.audio);
  } else if (options.connectOutput) {
    device.connect(outPort, options.connectOutput);
  }

  return Object.freeze({
    mode: 'spectral',
    output: outPort,
    partials: morphNode.outputs.out,
    control: morphControl,
    morph: morphControl,
    morphNode,
    sourceA: srcA.node,
    sourceB: srcB.node,
    bank,
    parameters: Object.freeze({
      morph: morphNode.parameters.position,
      depth: morphNode.parameters.depth,
      curve: morphNode.parameters.curve,
      ...(bank
        ? {
            frequency: bank.parameters.frequency,
            amplitude: bank.parameters.amplitude,
          }
        : {}),
    }),
  });
}
