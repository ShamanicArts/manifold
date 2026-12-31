// @ts-self-types="./voronoi-morph.d.ts"

/**
 * Exact 2D Voronoi / Sibson natural neighbor weight solver for N-site (N = 2..16)
 * patch morphing with morph-aware QualityTier pruning (Studio / Live / Eco).
 *
 * Pure zero-dependency ESM, PsychoScript-sandbox-safe (zero global symbol registry usage).
 * 1:1 numerical parity with Rust `crates/manifold-native/src/voronoi.rs`.
 */

export const MAX_VORONOI_SITES = 16;
export const VORONOI_DOMAIN_MIN = -0.5;
export const VORONOI_DOMAIN_MAX = 1.5;
export const VORONOI_SITE_EPSILON = 1e-6;
export const VORONOI_STUDIO_PRUNE_THRESHOLD = 0.01;
export const VORONOI_LIVE_PRUNE_THRESHOLD = 0.02;
export const VORONOI_ECO_PRUNE_THRESHOLD = 0.08;
export const VORONOI_ECO_MAX_ACTIVE = 2;

export const QUALITY_TIER = Object.freeze({
  STUDIO: 0,
  LIVE: 1,
  ECO: 2,
});

const SITE_EPSILON_SQ = VORONOI_SITE_EPSILON * VORONOI_SITE_EPSILON;
const VERTEX_DEDUP_EPS_SQ = 1e-24;
const BISECTOR_EPS_SQ = 1e-18;

function clampUnit(value) {
  const n = Number(value);
  if (!Number.isFinite(n)) return 0;
  return n < 0 ? 0 : n > 1 ? 1 : n;
}

function isPlainObject(value) {
  return Boolean(value) && typeof value === 'object' && !Array.isArray(value);
}

/** Normalize a numeric or string quality tier (`0 | 1 | 2 | 'studio' | 'live' | 'eco'`) to `0 | 1 | 2`. */
export function normalizeQualityTier(tier) {
  if (typeof tier === 'number' && Number.isFinite(tier)) {
    if (tier >= 2) return QUALITY_TIER.ECO;
    if (tier >= 1) return QUALITY_TIER.LIVE;
    return QUALITY_TIER.STUDIO;
  }
  if (typeof tier === 'string') {
    const lower = tier.trim().toLowerCase();
    if (lower === 'eco' || lower === '2') return QUALITY_TIER.ECO;
    if (lower === 'live' || lower === '1') return QUALITY_TIER.LIVE;
    if (lower === 'studio' || lower === '0') return QUALITY_TIER.STUDIO;
  }
  return QUALITY_TIER.STUDIO;
}

function normalizeSite(raw, index) {
  if (!isPlainObject(raw)) {
    throw new TypeError(`Voronoi site[${index}] must be an object { id, x, y }`);
  }
  const id =
    typeof raw.id === 'string' && raw.id.trim().length > 0 ? raw.id.trim() : `site-${index}`;
  const x = Number(raw.x);
  const y = Number(raw.y);
  if (!Number.isFinite(x) || !Number.isFinite(y)) {
    throw new RangeError(
      `Voronoi site "${id}" requires finite coordinates (got x=${raw.x}, y=${raw.y})`,
    );
  }
  return Object.freeze({
    id,
    x: clampUnit(x),
    y: clampUnit(y),
  });
}

function normalizeSiteList(sites) {
  if (!Array.isArray(sites)) {
    throw new TypeError('Voronoi sites must be an array of { id, x, y }');
  }
  if (sites.length > MAX_VORONOI_SITES) {
    throw new RangeError(
      `Voronoi morph supports at most ${MAX_VORONOI_SITES} sites (got ${sites.length})`,
    );
  }
  const out = [];
  const seen = new Set();
  for (let i = 0; i < sites.length; i++) {
    const site = normalizeSite(sites[i], i);
    if (seen.has(site.id)) {
      throw new RangeError(`Duplicate Voronoi site id "${site.id}"`);
    }
    seen.add(site.id);
    out.push(site);
  }
  return out;
}

function makeDomainBox() {
  return [
    { x: VORONOI_DOMAIN_MIN, y: VORONOI_DOMAIN_MIN },
    { x: VORONOI_DOMAIN_MAX, y: VORONOI_DOMAIN_MIN },
    { x: VORONOI_DOMAIN_MAX, y: VORONOI_DOMAIN_MAX },
    { x: VORONOI_DOMAIN_MIN, y: VORONOI_DOMAIN_MAX },
  ];
}

function distSq(ax, ay, bx, by) {
  const dx = ax - bx;
  const dy = ay - by;
  return dx * dx + dy * dy;
}

function pushDedup(out, x, y) {
  const len = out.length;
  if (len > 0 && distSq(out[len - 1].x, out[len - 1].y, x, y) <= VERTEX_DEDUP_EPS_SQ) {
    return;
  }
  out.push({ x, y });
}

/**
 * Exact Sutherland-Hodgman half-plane clip of a convex polygon `poly` against
 * `dot(p - (midX, midY), (normX, normY)) <= 0`.
 */
export function clipPolygonHalfPlane(poly, midX, midY, normX, normY) {
  const len = poly.length;
  if (len < 3) return [];
  const out = [];
  let prev = poly[len - 1];
  let prevD = (prev.x - midX) * normX + (prev.y - midY) * normY;

  for (let i = 0; i < len; i++) {
    const curr = poly[i];
    const currD = (curr.x - midX) * normX + (curr.y - midY) * normY;
    const prevIn = prevD <= 0;
    const currIn = currD <= 0;

    if (prevIn && currIn) {
      pushDedup(out, curr.x, curr.y);
    } else if (prevIn && !currIn) {
      const denom = prevD - currD;
      if (Math.abs(denom) > 1e-30) {
        const rawT = prevD / denom;
        const t = rawT < 0 ? 0 : rawT > 1 ? 1 : rawT;
        pushDedup(out, prev.x + (curr.x - prev.x) * t, prev.y + (curr.y - prev.y) * t);
      }
    } else if (!prevIn && currIn) {
      const denom = prevD - currD;
      if (Math.abs(denom) > 1e-30) {
        const rawT = prevD / denom;
        const t = rawT < 0 ? 0 : rawT > 1 ? 1 : rawT;
        pushDedup(out, prev.x + (curr.x - prev.x) * t, prev.y + (curr.y - prev.y) * t);
      }
      pushDedup(out, curr.x, curr.y);
    }

    prev = curr;
    prevD = currD;
  }

  if (
    out.length > 1 &&
    distSq(out[0].x, out[0].y, out[out.length - 1].x, out[out.length - 1].y) <= VERTEX_DEDUP_EPS_SQ
  ) {
    out.pop();
  }
  return out.length < 3 ? [] : out;
}

/** Unsigned area of a simple polygon via the shoelace formula. */
export function polygonArea(poly) {
  const len = poly.length;
  if (len < 3) return 0;
  let sum = 0;
  let prev = poly[len - 1];
  for (let i = 0; i < len; i++) {
    const curr = poly[i];
    sum += prev.x * curr.y - curr.x * prev.y;
    prev = curr;
  }
  return 0.5 * Math.abs(sum);
}

function buildVoronoiCellsInternal(normalizedSites) {
  const n = normalizedSites.length;
  const cells = new Array(n);
  for (let i = 0; i < n; i++) {
    let poly = makeDomainBox();
    const si = normalizedSites[i];
    for (let j = 0; j < n; j++) {
      if (i === j) continue;
      const sj = normalizedSites[j];
      const nx = sj.x - si.x;
      const ny = sj.y - si.y;
      if (nx * nx + ny * ny <= BISECTOR_EPS_SQ) continue;
      const mx = 0.5 * (si.x + sj.x);
      const my = 0.5 * (si.y + sj.y);
      poly = clipPolygonHalfPlane(poly, mx, my, nx, ny);
      if (poly.length < 3) break;
    }
    cells[i] = poly;
  }
  return cells;
}

/** Compute the clipped Voronoi cell polygons in `[-0.5, 1.5]^2` for `sites`. */
export function computeVoronoiCells(sites) {
  const normalized = normalizeSiteList(sites);
  const cells = buildVoronoiCellsInternal(normalized);
  return Object.freeze(
    cells.map((poly) => Object.freeze(poly.map((pt) => Object.freeze({ x: pt.x, y: pt.y })))),
  );
}

function evaluateRawFromCells(normalizedSites, cells, qx, qy) {
  const n = normalizedSites.length;
  const siteIds = normalizedSites.map((s) => s.id);
  const weights = new Array(n).fill(0);

  if (n === 0) {
    return Object.freeze({
      weights: Object.freeze(weights),
      siteIds: Object.freeze(siteIds),
      activeMask: 0,
      prunedMask: 0,
    });
  }
  if (n === 1) {
    weights[0] = 1;
    return Object.freeze({
      weights: Object.freeze(weights),
      siteIds: Object.freeze(siteIds),
      activeMask: 1,
      prunedMask: 0,
    });
  }

  const cx = clampUnit(qx);
  const cy = clampUnit(qy);

  // Exact site-center snap within VORONOI_SITE_EPSILON.
  let hitMask = 0;
  let hitCount = 0;
  for (let i = 0; i < n; i++) {
    if (distSq(cx, cy, normalizedSites[i].x, normalizedSites[i].y) <= SITE_EPSILON_SQ) {
      hitMask |= 1 << i;
      hitCount++;
    }
  }
  if (hitCount > 0) {
    const w = 1 / hitCount;
    for (let i = 0; i < n; i++) {
      if ((hitMask & (1 << i)) !== 0) {
        weights[i] = w;
      }
    }
    return Object.freeze({
      weights: Object.freeze(weights),
      siteIds: Object.freeze(siteIds),
      activeMask: hitMask >>> 0,
      prunedMask: 0,
    });
  }

  const stolen = new Array(n).fill(0);
  let totalArea = 0;
  for (let i = 0; i < n; i++) {
    const si = normalizedSites[i];
    const mx = 0.5 * (cx + si.x);
    const my = 0.5 * (cy + si.y);
    const nx = si.x - cx;
    const ny = si.y - cy;
    const clipped = clipPolygonHalfPlane(cells[i], mx, my, nx, ny);
    const area = polygonArea(clipped);
    if (area > 0) {
      stolen[i] = area;
      totalArea += area;
    }
  }

  let activeMask = 0;
  if (totalArea > 1e-18) {
    for (let i = 0; i < n; i++) {
      if (stolen[i] > 0) {
        const w = stolen[i] / totalArea;
        if (w > 0) {
          weights[i] = w;
          activeMask |= 1 << i;
        }
      }
    }
  } else {
    let bestIdx = 0;
    let bestD2 = Infinity;
    for (let i = 0; i < n; i++) {
      const d2 = distSq(cx, cy, normalizedSites[i].x, normalizedSites[i].y);
      if (d2 < bestD2) {
        bestD2 = d2;
        bestIdx = i;
      }
    }
    weights[bestIdx] = 1;
    activeMask = 1 << bestIdx;
  }

  return Object.freeze({
    weights: Object.freeze(weights),
    siteIds: Object.freeze(siteIds),
    activeMask: activeMask >>> 0,
    prunedMask: 0,
  });
}

/**
 * Apply morph-aware QualityTier pruning (`Studio = 0`, `Live = 1`, `Eco = 2`)
 * to raw Sibson weights and re-normalize active weights to sum to `1.0`.
 */
export function applyQualityPruning(rawResult, sites, qx, qy, qualityTier = QUALITY_TIER.STUDIO) {
  const tier = normalizeQualityTier(qualityTier);
  const rawWeights = Array.isArray(rawResult) ? rawResult : rawResult.weights;
  const n = rawWeights.length;
  const siteIds =
    !Array.isArray(rawResult) && Array.isArray(rawResult.siteIds)
      ? rawResult.siteIds
      : sites.map((s, i) => (typeof s?.id === 'string' && s.id ? s.id : `site-${i}`));

  if (n <= 1) {
    let activeMask = 0;
    for (let i = 0; i < n; i++) {
      if (rawWeights[i] > 0) activeMask |= 1 << i;
    }
    return Object.freeze({
      weights: Object.freeze(Array.from(rawWeights)),
      siteIds: Object.freeze(Array.from(siteIds)),
      activeMask: activeMask >>> 0,
      prunedMask: 0,
    });
  }

  const cx = clampUnit(qx);
  const cy = clampUnit(qy);
  const kept = new Array(n).fill(0);

  if (tier === QUALITY_TIER.STUDIO) {
    for (let i = 0; i < n; i++) {
      const w = rawWeights[i];
      if (w >= VORONOI_STUDIO_PRUNE_THRESHOLD) {
        kept[i] = w;
      }
    }
  } else if (tier === QUALITY_TIER.LIVE) {
    for (let i = 0; i < n; i++) {
      const w = rawWeights[i];
      if (w >= VORONOI_LIVE_PRUNE_THRESHOLD) {
        kept[i] = w;
      }
    }
  } else {
    // Eco: keep at most top-2 heaviest/nearest sites with weight >= 0.08.
    const d2s = new Array(n);
    const order = new Array(n);
    for (let i = 0; i < n; i++) {
      order[i] = i;
      const s = sites[i];
      d2s[i] = s ? distSq(cx, cy, clampUnit(s.x), clampUnit(s.y)) : Infinity;
    }
    order.sort((a, b) => {
      if (rawWeights[b] !== rawWeights[a]) return rawWeights[b] - rawWeights[a];
      if (d2s[a] !== d2s[b]) return d2s[a] - d2s[b];
      return a - b;
    });
    const topK = Math.min(n, VORONOI_ECO_MAX_ACTIVE);
    for (let k = 0; k < topK; k++) {
      const idx = order[k];
      const w = rawWeights[idx];
      if (w >= VORONOI_ECO_PRUNE_THRESHOLD) {
        kept[idx] = w;
      }
    }
  }

  let sum = 0;
  for (let i = 0; i < n; i++) sum += kept[i];

  if (sum <= 0) {
    let bestIdx = 0;
    let bestW = -1;
    let bestD2 = Infinity;
    for (let i = 0; i < n; i++) {
      const w = rawWeights[i];
      const s = sites[i];
      const d2 = s ? distSq(cx, cy, clampUnit(s.x), clampUnit(s.y)) : Infinity;
      if (w > bestW || (w === bestW && d2 < bestD2)) {
        bestW = w;
        bestD2 = d2;
        bestIdx = i;
      }
    }
    kept[bestIdx] = 1;
    sum = 1;
  }

  const weights = new Array(n).fill(0);
  let activeMask = 0;
  let prunedMask = 0;
  for (let i = 0; i < n; i++) {
    if (kept[i] > 0) {
      weights[i] = kept[i] / sum;
      activeMask |= 1 << i;
    } else if (rawWeights[i] > 0) {
      prunedMask |= 1 << i;
    }
  }

  return Object.freeze({
    weights: Object.freeze(weights),
    siteIds: Object.freeze(Array.from(siteIds)),
    activeMask: activeMask >>> 0,
    prunedMask: prunedMask >>> 0,
  });
}

/**
 * One-shot exact 2D Voronoi / Sibson natural neighbor weight solver with
 * optional QualityTier Eco pruning (`0 = Studio`, `1 = Live`, `2 = Eco`).
 */
export function solveVoronoiWeights(sites, qx, qy, qualityTier = QUALITY_TIER.STUDIO) {
  const normalized = normalizeSiteList(sites);
  const cells = buildVoronoiCellsInternal(normalized);
  const raw = evaluateRawFromCells(normalized, cells, qx, qy);
  return applyQualityPruning(raw, normalized, qx, qy, qualityTier);
}

/**
 * Create a stateful precomputed 2D Voronoi field supporting live site updates
 * (`setSites`, `addSite`, `moveSite`, `removeSite`) and fast per-query Sibson evaluation.
 */
export function createVoronoiField(initialSites = []) {
  let sites = normalizeSiteList(initialSites);
  let cells = buildVoronoiCellsInternal(sites);

  function setSites(nextSites) {
    sites = normalizeSiteList(nextSites);
    cells = buildVoronoiCellsInternal(sites);
    return field;
  }

  function addSite(site) {
    if (sites.length >= MAX_VORONOI_SITES) {
      throw new RangeError(`Voronoi field is full (max ${MAX_VORONOI_SITES} sites)`);
    }
    const normalized = normalizeSite(site, sites.length);
    if (sites.some((s) => s.id === normalized.id)) {
      throw new RangeError(`Duplicate Voronoi site id "${normalized.id}"`);
    }
    sites = [...sites, normalized];
    cells = buildVoronoiCellsInternal(sites);
    return field;
  }

  function moveSite(id, x, y) {
    const idx = sites.findIndex((s) => s.id === id);
    if (idx < 0) {
      throw new RangeError(`Unknown Voronoi site id "${id}"`);
    }
    const nx = Number(x);
    const ny = Number(y);
    if (!Number.isFinite(nx) || !Number.isFinite(ny)) {
      throw new RangeError(`moveSite("${id}") requires finite coordinates`);
    }
    sites = sites.map((s, i) =>
      i === idx ? Object.freeze({ id: s.id, x: clampUnit(nx), y: clampUnit(ny) }) : s,
    );
    cells = buildVoronoiCellsInternal(sites);
    return field;
  }

  function removeSite(id) {
    const idx = sites.findIndex((s) => s.id === id);
    if (idx < 0) {
      throw new RangeError(`Unknown Voronoi site id "${id}"`);
    }
    sites = sites.filter((_, i) => i !== idx);
    cells = buildVoronoiCellsInternal(sites);
    return field;
  }

  function getSites() {
    return Object.freeze(sites.map((s) => Object.freeze({ id: s.id, x: s.x, y: s.y })));
  }

  function getCells() {
    return Object.freeze(
      cells.map((poly) => Object.freeze(poly.map((pt) => Object.freeze({ x: pt.x, y: pt.y })))),
    );
  }

  function evaluateRaw(qx, qy) {
    return evaluateRawFromCells(sites, cells, qx, qy);
  }

  function evaluateWithRaw(qx, qy, qualityTier = QUALITY_TIER.STUDIO) {
    const raw = evaluateRawFromCells(sites, cells, qx, qy);
    const pruned = applyQualityPruning(raw, sites, qx, qy, qualityTier);
    return Object.freeze({ raw, pruned });
  }

  function evaluate(qx, qy, qualityTier = QUALITY_TIER.STUDIO) {
    const raw = evaluateRawFromCells(sites, cells, qx, qy);
    return applyQualityPruning(raw, sites, qx, qy, qualityTier);
  }

  const field = Object.freeze({
    setSites,
    addSite,
    moveSite,
    removeSite,
    getSites,
    getCells,
    evaluateRaw,
    evaluateWithRaw,
    evaluate,
  });

  return field;
}

export {
  MAX_MOOD_IMPULSES,
  MAX_ORBIT_WAYPOINTS,
  MORPH_ORBIT_KIND,
  MORPH_PHYSICS_MODE,
  createMorphPhysics,
} from './morph-physics.js';
