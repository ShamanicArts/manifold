/**
 * Exact 2D Voronoi / Sibson natural neighbor weight solver for N-site (`N = 2..16`)
 * patch morphing with morph-aware QualityTier pruning (`Studio` / `Live` / `Eco`).
 * @module
 */

export declare const MAX_VORONOI_SITES: 16;
export declare const VORONOI_DOMAIN_MIN: -0.5;
export declare const VORONOI_DOMAIN_MAX: 1.5;
export declare const VORONOI_SITE_EPSILON: 1e-6;
export declare const VORONOI_STUDIO_PRUNE_THRESHOLD: 0.01;
export declare const VORONOI_LIVE_PRUNE_THRESHOLD: 0.02;
export declare const VORONOI_ECO_PRUNE_THRESHOLD: 0.08;
export declare const VORONOI_ECO_MAX_ACTIVE: 2;

export declare const QUALITY_TIER: Readonly<{
  readonly STUDIO: 0;
  readonly LIVE: 1;
  readonly ECO: 2;
}>;

/** Numeric (`0 = Studio`, `1 = Live`, `2 = Eco`) or string quality tier input. */
export type VoronoiQualityTierInput = 0 | 1 | 2 | 'studio' | 'live' | 'eco';

/** Canonical numeric quality tier (`0 = Studio`, `1 = Live`, `2 = Eco`). */
export type VoronoiQualityTier = 0 | 1 | 2;

/** 2D point in the Voronoi plane. */
export interface VoronoiPoint {
  readonly x: number;
  readonly y: number;
}

/** Positioned Voronoi site in `[0, 1]^2`. */
export interface VoronoiSite {
  readonly id: string;
  readonly x: number;
  readonly y: number;
}

/** Result of evaluating Sibson natural-neighbor weights with quality-tier pruning. */
export interface VoronoiWeightResult {
  readonly weights: readonly number[];
  readonly siteIds: readonly string[];
  /** Bitmask where bit `i` is `1` iff site `i` has non-zero active weight. */
  readonly activeMask: number;
  /** Bitmask where bit `i` is `1` iff site `i` was a natural neighbor zeroed by Live/Eco pruning. */
  readonly prunedMask: number;
}

/** Stateful precomputed 2D Voronoi field for repeated queries and live site edits. */
export interface VoronoiField {
  setSites(sites: readonly VoronoiSite[]): VoronoiField;
  addSite(site: VoronoiSite): VoronoiField;
  moveSite(id: string, x: number, y: number): VoronoiField;
  removeSite(id: string): VoronoiField;
  getSites(): readonly VoronoiSite[];
  getCells(): readonly (readonly VoronoiPoint[])[];
  evaluateRaw(qx: number, qy: number): VoronoiWeightResult;
  evaluateWithRaw(
    qx: number,
    qy: number,
    qualityTier?: VoronoiQualityTierInput,
  ): Readonly<{
    readonly raw: VoronoiWeightResult;
    readonly pruned: VoronoiWeightResult;
  }>;
  evaluate(qx: number, qy: number, qualityTier?: VoronoiQualityTierInput): VoronoiWeightResult;
}

/** Normalize a numeric or string quality tier to `0 | 1 | 2`. */
export function normalizeQualityTier(tier?: VoronoiQualityTierInput | null): VoronoiQualityTier;

/** Exact Sutherland-Hodgman half-plane clip of `poly` against `dot(p - mid, norm) <= 0`. */
export function clipPolygonHalfPlane(
  poly: readonly VoronoiPoint[],
  midX: number,
  midY: number,
  normX: number,
  normY: number,
): VoronoiPoint[];

/** Unsigned shoelace area of a simple polygon. */
export function polygonArea(poly: readonly VoronoiPoint[]): number;

/** Compute clipped Voronoi cell polygons in `[-0.5, 1.5]^2` for `sites`. */
export function computeVoronoiCells(
  sites: readonly VoronoiSite[],
): readonly (readonly VoronoiPoint[])[];

/** Apply morph-aware QualityTier pruning (`Studio` / `Live` / `Eco`) and re-normalize weights. */
export function applyQualityPruning(
  rawResult: VoronoiWeightResult | readonly number[],
  sites: readonly VoronoiSite[],
  qx: number,
  qy: number,
  qualityTier?: VoronoiQualityTierInput,
): VoronoiWeightResult;

/** One-shot exact 2D Voronoi / Sibson natural neighbor weight solver. */
export function solveVoronoiWeights(
  sites: readonly VoronoiSite[],
  qx: number,
  qy: number,
  qualityTier?: VoronoiQualityTierInput,
): VoronoiWeightResult;

/** Create a stateful precomputed 2D Voronoi field supporting live site edits. */
export function createVoronoiField(initialSites?: readonly VoronoiSite[]): VoronoiField;

export {
  MAX_MOOD_IMPULSES,
  MAX_ORBIT_WAYPOINTS,
  MORPH_ORBIT_KIND,
  MORPH_PHYSICS_MODE,
  createMorphPhysics,
} from './morph-physics.js';
export type {
  MoodImpulseSpec,
  MorphOrbitKindName,
  MorphOrbitOptions,
  MorphPhysicsEngine,
  MorphPhysicsModeName,
  MorphPhysicsOptions,
  MorphPhysicsState,
  MorphPhysicsStepResult,
  MorphPhysicsTransport,
} from './morph-physics.js';
