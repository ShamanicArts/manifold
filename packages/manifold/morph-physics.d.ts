/**
 * Deterministic 2D kinetic morph physics engine (1:1 parity with Rust `manifold_core::morph_physics`).
 * @module
 */

import type {
  VoronoiField,
  VoronoiQualityTierInput,
  VoronoiWeightResult,
} from './voronoi-morph.js';

export const MAX_MOOD_IMPULSES: 8;
export const MAX_ORBIT_WAYPOINTS: 16;

export type MorphPhysicsModeName = 'none' | 'interpolate' | 'mass-spring' | 'throw';
export type MorphOrbitKindName = 'none' | 'circle' | 'lissajous' | 'lorenz' | 'waypoints';

export const MORPH_PHYSICS_MODE: Readonly<{
  NONE: 'none';
  INTERPOLATE: 'interpolate';
  MASS_SPRING: 'mass-spring';
  THROW: 'throw';
}>;

export const MORPH_ORBIT_KIND: Readonly<{
  NONE: 'none';
  CIRCLE: 'circle';
  LISSAJOUS: 'lissajous';
  LORENZ: 'lorenz';
  WAYPOINTS: 'waypoints';
}>;

export interface MorphOrbitOptions {
  kind?: MorphOrbitKindName | 'spline' | number;
  centerX?: number;
  centerY?: number;
  radius?: number;
  radiusX?: number;
  radiusY?: number;
  freqX?: number;
  freqY?: number;
  phaseOffset?: number;
  rateHz?: number;
  bars?: number;
  beatsPerBar?: number;
  waypoints?: ReadonlyArray<{ x: number; y: number } | readonly [number, number]>;
  phase?: number;
}

export interface MorphPhysicsOptions {
  mode?: MorphPhysicsModeName | number;
  x?: number;
  y?: number;
  vx?: number;
  vy?: number;
  holdX?: number;
  holdY?: number;
  attraction?: number;
  friction?: number;
  speed?: number;
  bounce?: number;
  safeZoneRadius?: number;
  repulsion?: number;
  repulsionRadius?: number;
  qualityTier?: VoronoiQualityTierInput;
  orbit?: MorphOrbitOptions;
}

export interface MoodImpulseSpec {
  x?: number;
  y?: number;
  siteIndex?: number;
  siteId?: string;
  strength?: number;
  decaySeconds?: number;
}

export interface MorphPhysicsTransport {
  bpm?: number;
  tempo?: number;
  qualityTier?: VoronoiQualityTierInput;
}

export interface MorphPhysicsStepResult {
  readonly x: number;
  readonly y: number;
  readonly evalX: number;
  readonly evalY: number;
  readonly vx: number;
  readonly vy: number;
  readonly snappedSiteIndex: number;
  readonly snappedSiteId: string | null;
  readonly orbitPhase: number;
  readonly activeMoods: number;
  readonly weights: VoronoiWeightResult;
}

export interface MorphPhysicsState {
  readonly mode: MorphPhysicsModeName;
  readonly x: number;
  readonly y: number;
  readonly vx: number;
  readonly vy: number;
  readonly holdX: number;
  readonly holdY: number;
  readonly attraction: number;
  readonly friction: number;
  readonly speed: number;
  readonly bounce: number;
  readonly safeZoneRadius: number;
  readonly repulsion: number;
  readonly repulsionRadius: number;
  readonly orbitKind: MorphOrbitKindName;
  readonly orbitPhase: number;
  readonly activeMoods: number;
}

export interface MorphPhysicsEngine {
  configure(patch: Partial<MorphPhysicsOptions>): MorphPhysicsEngine;
  setPosition(x: number, y: number): MorphPhysicsEngine;
  setHold(x: number, y: number): MorphPhysicsEngine;
  setVelocity(vx: number, vy: number): MorphPhysicsEngine;
  flick(vx: number, vy: number): MorphPhysicsEngine;
  setSiteSafeZone(siteIndexOrId: number | string, radius: number | null): MorphPhysicsEngine;
  setSiteRepulsion(siteIndexOrId: number | string, strength: number | null): MorphPhysicsEngine;
  injectMood(spec: MoodImpulseSpec): boolean;
  clearMoods(): MorphPhysicsEngine;
  setOrbit(config: MorphOrbitOptions): MorphPhysicsEngine;
  clearOrbit(): MorphPhysicsEngine;
  triggerCue(waypointIndex: number): boolean;
  reset(): MorphPhysicsEngine;
  step(dtSeconds: number, transport?: MorphPhysicsTransport | null): MorphPhysicsStepResult;
  getState(): MorphPhysicsState;
}

export function createMorphPhysics(
  field: VoronoiField,
  options?: MorphPhysicsOptions,
): MorphPhysicsEngine;
