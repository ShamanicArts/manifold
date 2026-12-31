// @ts-self-types="./morph-physics.d.ts"

/**
 * Deterministic 2D kinetic morph physics engine with 1:1 numerical parity with
 * Rust `crates/manifold-core/src/morph_physics.rs`.
 *
 * Pure zero-dependency ESM, PsychoScript-sandbox-safe, 100% headless (zero DOM/rAF).
 * Supports continuous physics modes (`none` | `interpolate` | `mass-spring` | `throw`),
 * per-site safe-zone deadbands, decaying mood impulses, negative repulsion fields,
 * and composable orbit/attractor trajectories (`circle`, `lissajous`, `lorenz`, `waypoints`).
 */

import { MAX_VORONOI_SITES, QUALITY_TIER, normalizeQualityTier } from './voronoi-morph.js';

export const MAX_MOOD_IMPULSES = 8;
export const MAX_ORBIT_WAYPOINTS = 16;

export const MORPH_PHYSICS_MODE = Object.freeze({
  NONE: 'none',
  INTERPOLATE: 'interpolate',
  MASS_SPRING: 'mass-spring',
  THROW: 'throw',
});

export const MORPH_ORBIT_KIND = Object.freeze({
  NONE: 'none',
  CIRCLE: 'circle',
  LISSAJOUS: 'lissajous',
  LORENZ: 'lorenz',
  WAYPOINTS: 'waypoints',
});

const MAX_SUBSTEP_DT = 1 / 120;
const MAX_TOTAL_DT = 0.5;
const GOLDEN_ANGLE_RAD = 2.399963229728653;
const TAU = Math.PI * 2;

function clampUnit(value) {
  const n = Number(value);
  if (!Number.isFinite(n)) return 0.5;
  return n < 0 ? 0 : n > 1 ? 1 : n;
}

function clampRange(value, min, max, fallback) {
  const n = Number(value);
  if (!Number.isFinite(n)) return fallback;
  return n < min ? min : n > max ? max : n;
}

function normalizeMode(mode) {
  if (mode === 0 || mode === 'none') return 'none';
  if (mode === 1 || mode === 'interpolate') return 'interpolate';
  if (mode === 3 || mode === 'throw') return 'throw';
  return 'mass-spring';
}

function normalizeOrbitKind(kind) {
  if (kind === 1 || kind === 'circle') return 'circle';
  if (kind === 2 || kind === 'lissajous') return 'lissajous';
  if (kind === 3 || kind === 'lorenz') return 'lorenz';
  if (kind === 4 || kind === 'waypoints' || kind === 'spline') return 'waypoints';
  return 'none';
}

function catmullRom(p0, p1, p2, p3, t) {
  const t2 = t * t;
  const t3 = t2 * t;
  return (
    0.5 *
    (2 * p1 +
      (-p0 + p2) * t +
      (2 * p0 - 5 * p1 + 4 * p2 - p3) * t2 +
      (-p0 + 3 * p1 - 3 * p2 + p3) * t3)
  );
}

/**
 * Create a headless, deterministic 2D kinetic morph physics engine bound to a VoronoiField.
 */
export function createMorphPhysics(field, options = {}) {
  if (!field || typeof field.getSites !== 'function' || typeof field.evaluate !== 'function') {
    throw new TypeError('createMorphPhysics requires a VoronoiField created by createVoronoiField');
  }

  let mode = normalizeMode(options.mode);
  let attraction = clampRange(options.attraction, 0, 500, 18.0);
  let friction = clampRange(options.friction, 0, 200, 6.0);
  let speed = clampRange(options.speed, 0, 100, 1.0);
  let bounce = clampRange(options.bounce, 0, 1, 0.72);
  let safeZoneRadius = clampRange(options.safeZoneRadius, 0, 0.5, 0.0);
  let repulsion = clampRange(options.repulsion, -500, 500, 0.0);
  let repulsionRadius = clampRange(options.repulsionRadius, 1e-4, 2.0, 0.28);
  let qualityTier = normalizeQualityTier(options.qualityTier ?? QUALITY_TIER.STUDIO);

  let x = clampUnit(options.x ?? options.holdX ?? 0.5);
  let y = clampUnit(options.y ?? options.holdY ?? 0.5);
  let vx = Number.isFinite(options.vx) ? Number(options.vx) : 0.0;
  let vy = Number.isFinite(options.vy) ? Number(options.vy) : 0.0;
  let holdX = clampUnit(options.holdX ?? x);
  let holdY = clampUnit(options.holdY ?? y);

  let orbitKind = 'none';
  let orbitCenterX = 0.5;
  let orbitCenterY = 0.5;
  let orbitRadiusX = 0.35;
  let orbitRadiusY = 0.35;
  let orbitFreqX = 1.0;
  let orbitFreqY = 1.0;
  let orbitPhaseOffset = Math.PI / 2;
  let orbitRateHz = 0.25;
  let orbitBars = 0.0;
  let orbitBeatsPerBar = 4.0;
  let orbitWaypoints = [];
  let orbitPhase = 0.0;
  let lorenzX = 0.1;
  let lorenzY = 0.0;
  let lorenzZ = 25.0;

  /** @type {Array<{ active: boolean, x: number, y: number, strength: number, decaySeconds: number }>} */
  const moods = Array.from({ length: MAX_MOOD_IMPULSES }, () => ({
    active: false,
    x: 0.5,
    y: 0.5,
    strength: 0,
    decaySeconds: 0.5,
  }));

  /** @type {Map<string, number>} */
  const siteSafeRadiiById = new Map();
  /** @type {Array<number | null>} */
  const siteSafeRadiiByIndex = new Array(MAX_VORONOI_SITES).fill(null);
  /** @type {Map<string, number>} */
  const siteRepulsionById = new Map();
  /** @type {Array<number | null>} */
  const siteRepulsionByIndex = new Array(MAX_VORONOI_SITES).fill(null);

  function resolveSiteTarget(ref) {
    const sites = field.getSites();
    if (typeof ref === 'number' && Number.isInteger(ref) && ref >= 0 && ref < sites.length) {
      return { index: ref, site: sites[ref] };
    }
    if (typeof ref === 'string') {
      const idx = sites.findIndex((s) => s.id === ref);
      if (idx >= 0) return { index: idx, site: sites[idx] };
    }
    return null;
  }

  function configure(patch = {}) {
    if (patch.mode !== undefined) mode = normalizeMode(patch.mode);
    if (patch.attraction !== undefined)
      attraction = clampRange(patch.attraction, 0, 500, attraction);
    if (patch.friction !== undefined) friction = clampRange(patch.friction, 0, 200, friction);
    if (patch.speed !== undefined) speed = clampRange(patch.speed, 0, 100, speed);
    if (patch.bounce !== undefined) bounce = clampRange(patch.bounce, 0, 1, bounce);
    if (patch.safeZoneRadius !== undefined) {
      safeZoneRadius = clampRange(patch.safeZoneRadius, 0, 0.5, safeZoneRadius);
    }
    if (patch.repulsion !== undefined)
      repulsion = clampRange(patch.repulsion, -500, 500, repulsion);
    if (patch.repulsionRadius !== undefined) {
      repulsionRadius = clampRange(patch.repulsionRadius, 1e-4, 2.0, repulsionRadius);
    }
    if (patch.qualityTier !== undefined) qualityTier = normalizeQualityTier(patch.qualityTier);
    if (patch.holdX !== undefined) holdX = clampUnit(patch.holdX);
    if (patch.holdY !== undefined) holdY = clampUnit(patch.holdY);
    return engine;
  }

  function setPosition(nx, ny) {
    x = clampUnit(nx);
    y = clampUnit(ny);
    return engine;
  }

  function setHold(nx, ny) {
    holdX = clampUnit(nx);
    holdY = clampUnit(ny);
    return engine;
  }

  function setVelocity(nvx, nvy) {
    vx = Number.isFinite(nvx) ? Number(nvx) : 0;
    vy = Number.isFinite(nvy) ? Number(nvy) : 0;
    return engine;
  }

  function flick(nvx, nvy) {
    if (Number.isFinite(nvx)) vx = Number(nvx);
    if (Number.isFinite(nvy)) vy = Number(nvy);
    return engine;
  }

  function setSiteSafeZone(siteIndexOrId, radius) {
    const val = radius == null ? null : clampRange(radius, 0, 0.5, 0);
    if (
      typeof siteIndexOrId === 'number' &&
      siteIndexOrId >= 0 &&
      siteIndexOrId < MAX_VORONOI_SITES
    ) {
      siteSafeRadiiByIndex[siteIndexOrId] = val;
    } else if (typeof siteIndexOrId === 'string') {
      if (val == null) siteSafeRadiiById.delete(siteIndexOrId);
      else siteSafeRadiiById.set(siteIndexOrId, val);
    }
    return engine;
  }

  function setSiteRepulsion(siteIndexOrId, strength) {
    const val = strength == null || !Number.isFinite(Number(strength)) ? null : Number(strength);
    if (
      typeof siteIndexOrId === 'number' &&
      siteIndexOrId >= 0 &&
      siteIndexOrId < MAX_VORONOI_SITES
    ) {
      siteRepulsionByIndex[siteIndexOrId] = val;
    } else if (typeof siteIndexOrId === 'string') {
      if (val == null) siteRepulsionById.delete(siteIndexOrId);
      else siteRepulsionById.set(siteIndexOrId, val);
    }
    return engine;
  }

  function injectMood(spec = {}) {
    let tx = spec.x;
    let ty = spec.y;
    if (spec.siteId !== undefined || spec.siteIndex !== undefined) {
      const resolved = resolveSiteTarget(spec.siteId ?? spec.siteIndex);
      if (!resolved) return false;
      tx = resolved.site.x;
      ty = resolved.site.y;
    }
    const strength = Number(spec.strength ?? 24.0);
    const decaySeconds = Number(spec.decaySeconds ?? 0.5);
    if (
      !Number.isFinite(tx) ||
      !Number.isFinite(ty) ||
      !Number.isFinite(strength) ||
      !Number.isFinite(decaySeconds) ||
      decaySeconds <= 0
    ) {
      return false;
    }
    let targetSlot = moods.findIndex((m) => !m.active);
    if (targetSlot < 0) {
      targetSlot = 0;
      let weakest = Math.abs(moods[0].strength);
      for (let i = 1; i < moods.length; i++) {
        const mag = Math.abs(moods[i].strength);
        if (mag < weakest) {
          weakest = mag;
          targetSlot = i;
        }
      }
    }
    moods[targetSlot] = {
      active: true,
      x: clampUnit(tx),
      y: clampUnit(ty),
      strength,
      decaySeconds: Math.max(1e-3, decaySeconds),
    };
    return true;
  }

  function clearMoods() {
    for (let i = 0; i < moods.length; i++) {
      moods[i].active = false;
      moods[i].strength = 0;
    }
    return engine;
  }

  function setOrbit(cfg = {}) {
    orbitKind = normalizeOrbitKind(cfg.kind);
    orbitCenterX = clampUnit(cfg.centerX ?? 0.5);
    orbitCenterY = clampUnit(cfg.centerY ?? 0.5);
    orbitRadiusX = clampRange(cfg.radiusX ?? cfg.radius ?? 0.35, 0, 1, 0.35);
    orbitRadiusY = clampRange(cfg.radiusY ?? cfg.radius ?? 0.35, 0, 1, 0.35);
    orbitFreqX = clampRange(cfg.freqX, 0.01, 64, 1.0);
    orbitFreqY = clampRange(cfg.freqY, 0.01, 64, 1.0);
    orbitPhaseOffset = Number.isFinite(cfg.phaseOffset) ? Number(cfg.phaseOffset) : Math.PI / 2;
    orbitRateHz = clampRange(cfg.rateHz, 0, 100, 0.25);
    orbitBars = clampRange(cfg.bars, 0, 256, 0.0);
    orbitBeatsPerBar = clampRange(cfg.beatsPerBar, 0.25, 64, 4.0);
    if (Array.isArray(cfg.waypoints)) {
      orbitWaypoints = cfg.waypoints.slice(0, MAX_ORBIT_WAYPOINTS).map((pt) => {
        if (Array.isArray(pt)) return { x: clampUnit(pt[0]), y: clampUnit(pt[1]) };
        return { x: clampUnit(pt?.x), y: clampUnit(pt?.y) };
      });
    } else if (orbitKind !== 'waypoints') {
      orbitWaypoints = [];
    }
    if (cfg.phase !== undefined && Number.isFinite(Number(cfg.phase))) {
      orbitPhase = ((Number(cfg.phase) % 1) + 1) % 1;
    }
    return engine;
  }

  function clearOrbit() {
    orbitKind = 'none';
    return engine;
  }

  function triggerCue(waypointIndex) {
    if (orbitKind !== 'waypoints' || orbitWaypoints.length === 0) return false;
    const idx =
      ((Math.trunc(waypointIndex) % orbitWaypoints.length) + orbitWaypoints.length) %
      orbitWaypoints.length;
    orbitPhase = idx / orbitWaypoints.length;
    holdX = orbitWaypoints[idx].x;
    holdY = orbitWaypoints[idx].y;
    return true;
  }

  function reset() {
    x = 0.5;
    y = 0.5;
    vx = 0.0;
    vy = 0.0;
    holdX = 0.5;
    holdY = 0.5;
    orbitPhase = 0.0;
    lorenzX = 0.1;
    lorenzY = 0.0;
    lorenzZ = 25.0;
    clearMoods();
    return engine;
  }

  function effectiveOrbitRateHz(bpm) {
    if (orbitBars > 0 && Number.isFinite(bpm) && bpm > 1) {
      return bpm / 60 / (orbitBars * Math.max(0.25, orbitBeatsPerBar));
    }
    return Math.max(0, orbitRateHz);
  }

  function advanceOrbit(h, bpm) {
    const rateHz = effectiveOrbitRateHz(bpm);
    if (orbitKind === 'none') return null;
    if (orbitKind === 'circle' || orbitKind === 'lissajous') {
      orbitPhase = (((orbitPhase + rateHz * h * speed) % 1) + 1) % 1;
      const angle = TAU * orbitPhase;
      const fx = orbitKind === 'circle' ? 1.0 : orbitFreqX;
      const fy = orbitKind === 'circle' ? 1.0 : orbitFreqY;
      return {
        x: clampUnit(orbitCenterX + orbitRadiusX * Math.sin(angle * fx + orbitPhaseOffset)),
        y: clampUnit(orbitCenterY + orbitRadiusY * Math.sin(angle * fy)),
      };
    }
    if (orbitKind === 'lorenz') {
      const dtL = h * speed * 0.65 * Math.max(0.25, rateHz);
      const sigma = 10.0;
      const rho = 28.0;
      const beta = 8.0 / 3.0;
      const dx1 = sigma * (lorenzY - lorenzX);
      const dy1 = lorenzX * (rho - lorenzZ) - lorenzY;
      const dz1 = lorenzX * lorenzY - beta * lorenzZ;
      const mx = lorenzX + 0.5 * dtL * dx1;
      const my = lorenzY + 0.5 * dtL * dy1;
      const mz = lorenzZ + 0.5 * dtL * dz1;
      const dx2 = sigma * (my - mx);
      const dy2 = mx * (rho - mz) - my;
      const dz2 = mx * my - beta * mz;
      lorenzX += dtL * dx2;
      lorenzY += dtL * dy2;
      lorenzZ += dtL * dz2;
      return {
        x: clampRange(lorenzX / 46.0 + 0.5, 0.04, 0.96, 0.5),
        y: clampRange((lorenzZ - 25.0) / 48.0 + 0.5, 0.04, 0.96, 0.5),
      };
    }
    if (orbitKind === 'waypoints') {
      const n = orbitWaypoints.length;
      if (n === 0) return null;
      if (n === 1) return { x: orbitWaypoints[0].x, y: orbitWaypoints[0].y };
      orbitPhase = (((orbitPhase + rateHz * h * speed) % 1) + 1) % 1;
      const u = orbitPhase * n;
      const i1 = Math.floor(u) % n;
      const t = u - Math.floor(u);
      const p0 = orbitWaypoints[(i1 + n - 1) % n];
      const p1 = orbitWaypoints[i1];
      const p2 = orbitWaypoints[(i1 + 1) % n];
      const p3 = orbitWaypoints[(i1 + 2) % n];
      return {
        x: clampUnit(catmullRom(p0.x, p1.x, p2.x, p3.x, t)),
        y: clampUnit(catmullRom(p0.y, p1.y, p2.y, p3.y, t)),
      };
    }
    return null;
  }

  function bounceBounds() {
    if (x < 0) {
      x = Math.min(1, -x);
      vx = Math.abs(vx) * bounce;
    } else if (x > 1) {
      x = Math.max(0, 2 - x);
      vx = -Math.abs(vx) * bounce;
    }
    if (y < 0) {
      y = Math.min(1, -y);
      vy = Math.abs(vy) * bounce;
    } else if (y > 1) {
      y = Math.max(0, 2 - y);
      vy = -Math.abs(vy) * bounce;
    }
  }

  function stepSubstep(sites, h, bpm) {
    const orbitTarget = advanceOrbit(h, bpm);
    if (orbitTarget) {
      holdX = orbitTarget.x;
      holdY = orbitTarget.y;
      if (mode === 'none') {
        x = orbitTarget.x;
        y = orbitTarget.y;
        vx = 0;
        vy = 0;
        return;
      }
    }

    let extFx = 0;
    let extFy = 0;

    for (let i = 0; i < moods.length; i++) {
      const m = moods[i];
      if (!m.active) continue;
      m.strength *= Math.exp(-h / Math.max(1e-3, m.decaySeconds));
      if (Math.abs(m.strength) < 1e-4) {
        m.active = false;
        continue;
      }
      extFx += (m.x - x) * m.strength * speed;
      extFy += (m.y - y) * m.strength * speed;
    }

    for (let i = 0; i < sites.length; i++) {
      const site = sites[i];
      const sRep = siteRepulsionById.get(site.id) ?? siteRepulsionByIndex[i] ?? repulsion;
      if (Math.abs(sRep) <= 1e-9) continue;
      const dx = x - site.x;
      const dy = y - site.y;
      const d = Math.hypot(dx, dy);
      if (d < repulsionRadius) {
        let ux;
        let uy;
        if (d > 1e-6) {
          ux = dx / d;
          uy = dy / d;
        } else {
          const a = i * GOLDEN_ANGLE_RAD;
          ux = Math.cos(a);
          uy = Math.sin(a);
        }
        const falloff = 1 - d / repulsionRadius;
        const mag = sRep * falloff * falloff * speed;
        extFx += ux * mag;
        extFy += uy * mag;
      }
    }

    if (mode === 'none') {
      vx = 0;
      vy = 0;
    } else if (mode === 'interpolate') {
      const tx = clampUnit(holdX + extFx * 0.02);
      const ty = clampUnit(holdY + extFy * 0.02);
      const rate = Math.max(0.01, attraction) * speed;
      const alpha = 1 - Math.exp(-rate * h);
      const dx = (tx - x) * alpha;
      const dy = (ty - y) * alpha;
      vx = dx / Math.max(1e-6, h);
      vy = dy / Math.max(1e-6, h);
      x = clampUnit(x + dx);
      y = clampUnit(y + dy);
    } else if (mode === 'mass-spring') {
      const fx = (holdX - x) * attraction * speed + extFx;
      const fy = (holdY - y) * attraction * speed + extFy;
      const damp = Math.exp(-Math.max(0, friction) * h);
      vx = (vx + fx * h) * damp;
      vy = (vy + fy * h) * damp;
      x += vx * h;
      y += vy * h;
      bounceBounds();
    } else if (mode === 'throw') {
      const damp = Math.exp(-Math.max(0, friction) * h);
      vx = (vx + extFx * h) * damp;
      vy = (vy + extFy * h) * damp;
      x += vx * h;
      y += vy * h;
      bounceBounds();
    }
  }

  function step(dtSeconds, transport = null) {
    const sites = field.getSites();
    const bpm =
      transport && Number.isFinite(Number(transport.bpm ?? transport.tempo))
        ? Number(transport.bpm ?? transport.tempo)
        : null;
    const tier =
      transport && transport.qualityTier !== undefined
        ? normalizeQualityTier(transport.qualityTier)
        : qualityTier;

    const rawDt = Number(dtSeconds);
    const clampedDt = Number.isFinite(rawDt) && rawDt > 0 ? Math.min(rawDt, MAX_TOTAL_DT) : 0;
    if (clampedDt > 0) {
      const steps = Math.max(1, Math.ceil(clampedDt / MAX_SUBSTEP_DT));
      const h = clampedDt / steps;
      for (let s = 0; s < steps; s++) {
        stepSubstep(sites, h, bpm);
      }
    }

    let snappedSiteIndex = -1;
    let snappedSiteId = null;
    let bestDist = Infinity;
    let evalX = x;
    let evalY = y;
    for (let i = 0; i < sites.length; i++) {
      const site = sites[i];
      const radius = Math.max(
        0,
        siteSafeRadiiById.get(site.id) ?? siteSafeRadiiByIndex[i] ?? safeZoneRadius,
      );
      if (radius <= 0) continue;
      const d = Math.hypot(x - site.x, y - site.y);
      if (d <= radius && d < bestDist) {
        bestDist = d;
        snappedSiteIndex = i;
        snappedSiteId = site.id;
        evalX = site.x;
        evalY = site.y;
      }
    }

    let activeMoods = 0;
    for (let i = 0; i < moods.length; i++) {
      if (moods[i].active) activeMoods += 1;
    }

    const weights = field.evaluate(evalX, evalY, tier);
    return Object.freeze({
      x,
      y,
      evalX,
      evalY,
      vx,
      vy,
      snappedSiteIndex,
      snappedSiteId,
      orbitPhase,
      activeMoods,
      weights,
    });
  }

  function getState() {
    let activeMoods = 0;
    for (let i = 0; i < moods.length; i++) {
      if (moods[i].active) activeMoods += 1;
    }
    return Object.freeze({
      mode,
      x,
      y,
      vx,
      vy,
      holdX,
      holdY,
      attraction,
      friction,
      speed,
      bounce,
      safeZoneRadius,
      repulsion,
      repulsionRadius,
      orbitKind,
      orbitPhase,
      activeMoods,
    });
  }

  const engine = Object.freeze({
    configure,
    setPosition,
    setHold,
    setVelocity,
    flick,
    setSiteSafeZone,
    setSiteRepulsion,
    injectMood,
    clearMoods,
    setOrbit,
    clearOrbit,
    triggerCue,
    reset,
    step,
    getState,
  });

  if (options.orbit) {
    setOrbit(options.orbit);
  }

  return engine;
}
