/**
 * Decoupled control style registry and semantic surface-ink / scope-accent helpers for Manifold UI widgets.
 * @module
 */

import type { ManifoldTheme } from './theme.js';

/** Semantic surface ink tokens resolved from the nearest `[data-mf-surface]` context. */
export interface SurfaceInk {
  readonly surface: string;
  readonly text: string;
  readonly muted: string;
  readonly dim: string;
  readonly accent: string;
  readonly cap: string;
  readonly capHover: string;
  readonly track: string;
  readonly border: string;
}

/** Semantic accent tokens resolved from the nearest `[data-mf-palette]` scope. */
export interface ScopeAccent {
  readonly palette: string | null;
  readonly colour: string;
  readonly color: string;
  readonly fill: string;
  readonly soft: string;
  readonly ink: string;
}

/** Built-in knob size token keys. */
export type KnobSizeToken = 'xs' | 'sm' | 'md' | 'lg' | 'xl';

/** Tokenized knob diameter map (px). */
export const KNOB_SIZES: Readonly<Record<KnobSizeToken, number>>;

/** Built-in knob style variant names (extensible via `registerControlStyle`). */
export type KnobVariant =
  | 'default'
  | 'bevel-cap'
  | 'arc-pill'
  | 'mini-arc'
  | 'hero-ring'
  | (string & {});

/** Secondary ring specification for live gain reduction / modulation range. */
export interface KnobRing2Spec {
  readonly value: number;
  readonly from?: number;
  readonly color?: string;
  readonly colour?: string;
}

/** Normalized secondary ring value passed to knob style draw functions. */
export interface NormalizedKnobRing2 {
  readonly value: number;
  readonly from: number;
  readonly color: string;
}

/** Resolved CSS typography tokens for a control canvas. */
export interface ControlTypography {
  readonly labelFont: string;
  readonly valueFont: string;
  readonly labelSize: number;
  readonly valueSize: number;
  readonly uiFont: string;
  readonly monoFont: string;
}

/** State snapshot passed to a registered `'knob'` draw function. */
export interface KnobDrawState {
  readonly width: number;
  readonly height: number;
  readonly unit: number;
  readonly value: number;
  readonly min: number;
  readonly max: number;
  readonly colour: string;
  readonly color: string;
  readonly accent: string;
  readonly label: string;
  readonly rawLabel: string;
  readonly valueText: string;
  readonly hovered: boolean;
  readonly dragging: boolean;
  readonly disabled: boolean;
  readonly disabledStyle: 'dim' | 'muted' | 'outline';
  readonly variant: string;
  readonly mode?: 'pot' | 'encoder';
  readonly wrap?: boolean;
  readonly detents?: number;
  readonly turns?: number;
  readonly pointerAngle?: number;
  readonly size: KnobSizeToken | number | null;
  readonly diameter: number | null;
  readonly labelPosition: 'below' | 'above' | 'left' | 'none';
  readonly valuePosition: 'below' | 'inside' | 'pill' | 'none';
  readonly labelCase: 'none' | 'upper';
  readonly startAngle: number;
  readonly sweepAngle: number;
  readonly ring2: NormalizedKnobRing2 | null;
  readonly modRange: unknown;
  readonly modState: unknown;
  readonly modLive: unknown;
  readonly surfaceInk: SurfaceInk;
  readonly scopeAccent: ScopeAccent;
  readonly typography: ControlTypography;
  readonly theme: ManifoldTheme;
  readonly element: HTMLElement;
}

/** Canvas draw callback registered via `registerControlStyle` (lazy Canvas2D fallback). */
export type ControlStyleDrawFn<State = Record<string, unknown>> = (
  ctx: CanvasRenderingContext2D,
  state: State,
) => void;

/** Mounted instance returned by an SVG/DOM control skin descriptor. */
export interface SvgControlSkinInstance<State = Record<string, unknown>> {
  update(state: State): void;
  destroy?(): void;
}

/** Programmatic SVG/DOM control skin descriptor (recommended zero-canvas extension point). */
export interface SvgControlSkin<State = Record<string, unknown>> {
  readonly renderMode: 'svg';
  mount(host: HTMLElement, initialState: State): SvgControlSkinInstance<State>;
}

/** Register an SVG/DOM skin descriptor (recommended) or legacy Canvas2D draw function. */
export function registerControlStyle<State = KnobDrawState>(
  kind: string,
  name: string,
  drawOrSkin: ControlStyleDrawFn<State> | SvgControlSkin<State>,
): () => void;

/** Retrieve a registered SVG/DOM control skin descriptor, or `null` when unknown. */
export function getSvgControlStyle<State = KnobDrawState>(
  kind: string,
  name: string,
): SvgControlSkin<State> | null;

/** Retrieve a registered control style draw function or SVG skin, or `null` when unknown. */
export function getControlStyle<State = KnobDrawState>(
  kind: string,
  name: string,
): ControlStyleDrawFn<State> | SvgControlSkin<State> | null;

/** List all registered style variant names for a control kind. */
export function listControlStyles(kind: string): string[];

/** Read a CSS custom property from an element's computed/inline style chain. */
export function readCssToken(element: HTMLElement | null | undefined, tokenName: string): string;

/** Read a numeric pixel CSS custom property with fallback. */
export function readCssPxToken(
  element: HTMLElement | null | undefined,
  tokenName: string,
  fallback: number,
): number;

/** Resolve surface-aware ink, cap, track, and border tokens for a widget element. */
export function resolveWidgetSurfaceInk(
  element: HTMLElement | null | undefined,
  theme?: ManifoldTheme,
): SurfaceInk;

/** Resolve scope-aware palette accent tokens from ancestor `[data-mf-palette]`. */
export function resolveWidgetScopeAccent(
  element: HTMLElement | null | undefined,
  theme?: ManifoldTheme,
): ScopeAccent;

/** Resolve final widget accent color following explicit palette -> explicit color -> scope palette -> fallback. */
export function resolveWidgetAccentColour(
  element: HTMLElement | null | undefined,
  theme?: ManifoldTheme,
  options?: {
    readonly palette?: string | null;
    readonly colour?: string | null;
    readonly color?: string | null;
    readonly fallback?: string | null;
    readonly surfaceInk?: SurfaceInk | null;
  },
): string;

/** Resolve control typography tokens (`--mf-type-label`, `--mf-type-value`, `--mf-font-label`, `--mf-font-value`). */
export function resolveControlTypography(
  element: HTMLElement | null | undefined,
  theme?: ManifoldTheme,
  defaults?: { readonly labelPx?: number; readonly valuePx?: number },
): ControlTypography;

/** Convert a knob size token or numeric diameter into a clamped pixel diameter. */
export function resolveKnobDiameter(size?: KnobSizeToken | number | null): number | null;

/** Normalize a secondary ring input (`number | KnobRing2Spec | null`). */
export function normalizeKnobRing2(
  input: number | KnobRing2Spec | null | undefined,
  fallbackColor: string,
): NormalizedKnobRing2 | null;
