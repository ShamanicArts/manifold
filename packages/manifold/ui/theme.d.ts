/**
 * Manifold House theme system with 28 built-in studio themes, semantic palettes, and custom theme registration.
 * @module
 */

/** Type definition for Manifold UI theme category. */
export type ThemeCategory = 'studio' | 'hardware' | 'editor' | 'editorial';

/** Type definition for Manifold UI theme id. */
export type ThemeId =
  | 'manifold-slate'
  | 'studio-charcoal'
  | 'eurorack'
  | 'daylight-lab'
  | 'phosphor'
  | 'tokyo-night'
  | 'synthwave'
  | 'dracula'
  | 'monokai'
  | 'gruvbox'
  | 'nord'
  | 'cyberpunk'
  | 'solarized-dark'
  | 'solarized-light'
  | 'palenight'
  | 'one-dark-pro'
  | 'kanagawa'
  | 'rose-pine'
  | 'ember'
  | 'everforest'
  | 'dub-plate'
  | 'mpc-cream'
  | 'neve-console'
  | 'vfd-rack'
  | 'braun-field'
  | 'risograph'
  | 'arrakis-sand'
  | 'stilltent-night'
  | (string & {});

/** Type definition for Manifold UI palette pair. */
export interface PalettePair {
  readonly colour: string;
  readonly bg: string;
  readonly ink: string;
  readonly text: string;
}

/** Type definition for Manifold UI theme surfaces. */
export interface ThemeSurfaces {
  readonly canvas: string;
  readonly panel: string;
  readonly panelAlt: string;
  readonly elevated: string;
  readonly disabled: string;
  readonly well: string;
  readonly wellControl: string;
  readonly wellBorder: string;
  readonly control: string;
  readonly controlHover: string;
  readonly controlActive: string;
  readonly border: string;
  readonly borderSubtle: string;
  readonly borderStrong: string;
  readonly grid: string;
}

/** Type definition for Manifold UI theme ink. */
export interface ThemeInk {
  readonly text: string;
  readonly muted: string;
  readonly dim: string;
  readonly disabled: string;
  readonly accentInk: string;
  readonly accentText: string;
  readonly wellText: string;
  readonly wellMuted: string;
  readonly wellDim: string;
  readonly wellDisabled: string;
  readonly wellAccent: string;
  readonly inverse: string;
}

/** Surface tier recognized by `data-mf-surface` and `resolveSurfaceInk`. */
export type SurfaceKind = 'well' | 'panel' | 'raised' | 'inset' | 'floating';

/** Resolved surface-context ink and control palette returned by `resolveSurfaceInk`. */
export interface ResolvedSurfaceInk {
  readonly surface: SurfaceKind;
  readonly text: string;
  readonly muted: string;
  readonly dim: string;
  readonly disabled: string;
  readonly accent: string;
  readonly cap: string;
  readonly capHover: string;
  readonly track: string;
  readonly border: string;
}

/** Resolved container-scoped accent returned by `resolveScopeAccent`. */
export interface ResolvedScopeAccent {
  readonly palette: string | null;
  readonly colour: string;
  readonly color: string;
  readonly fill: string;
  readonly soft: string;
  readonly ink: string;
  readonly text: string;
}

/** Options for `drawCanvasTag`. */
export interface CanvasTagOptions {
  readonly theme?: ManifoldTheme;
  readonly bg?: string;
  readonly border?: string;
  readonly color?: string;
  readonly align?: 'left' | 'right' | 'center';
  readonly baseline?: 'top' | 'middle' | 'bottom';
  readonly font?: string;
  readonly paddingX?: number;
  readonly paddingY?: number;
  readonly radius?: number;
  readonly alpha?: number;
}

/** Bounding rectangle returned by `drawCanvasTag`. */
export interface CanvasTagRect {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

/** Type definition for Manifold UI theme radii. */
export interface ThemeRadii {
  readonly card: number;
  readonly control: number;
  readonly well: number;
}

/** Type definition for Manifold UI theme spacing. */
export interface ThemeSpacing {
  readonly gutter: number;
  readonly cardPad: number;
  readonly controlGap: number;
  readonly controlHeight: number;
}

/** Type definition for Manifold UI theme renderers. */
export interface ThemeRenderers {
  readonly slider?: (ctx: CanvasRenderingContext2D, state: Record<string, unknown>) => void;
  readonly knob?: (ctx: CanvasRenderingContext2D, state: Record<string, unknown>) => void;
  readonly toggle?: (ctx: CanvasRenderingContext2D, state: Record<string, unknown>) => void;
  readonly button?: (ctx: CanvasRenderingContext2D, state: Record<string, unknown>) => void;
  readonly panelChrome?: (ctx: CanvasRenderingContext2D, width: number, height: number) => void;
}

/** Type definition for Manifold UI manifold theme. */
export interface ManifoldTheme {
  readonly id: ThemeId;
  readonly name: string;
  readonly category: ThemeCategory;
  readonly mode: 'dark' | 'light';
  readonly description: string;
  readonly surfaces: ThemeSurfaces;
  readonly ink: ThemeInk;
  readonly accent: string;
  readonly accentAlt: string;
  readonly status: {
    readonly live: string;
    readonly warn: string;
    readonly err: string;
  };
  readonly glow: number;
  readonly meter: {
    readonly low: string;
    readonly mid: string;
    readonly hot: string;
  };
  readonly bands: {
    readonly low: string;
    readonly mid: string;
    readonly high: string;
  };
  readonly radii: ThemeRadii;
  readonly spacing: ThemeSpacing;
  readonly typography: {
    readonly ui: string;
    readonly mono: string;
  };
  readonly trackStyle: 'tinted' | 'recessed' | 'grooved';
  readonly toggleStyle: 'led' | 'switch' | 'fill';
  readonly knobStyle: 'arc' | 'hardware';
  readonly palette: Readonly<Record<string, PalettePair>>;
  readonly renderers: ThemeRenderers;
}

/** Type definition for Manifold UI theme overrides. */
export type ThemeOverrides = {
  [K in keyof ManifoldTheme]?: K extends 'palette'
    ? Readonly<Record<string, string | Partial<PalettePair>>>
    : ManifoldTheme[K] extends object
      ? Partial<ManifoldTheme[K]>
      : ManifoldTheme[K];
};

/** Constant `THEME_PRESETS` defining theme presets for Manifold. */
export const THEME_PRESETS: Readonly<Record<string, ManifoldTheme>>;

/** Create a new Theme instance. */
export function createTheme(
  baseOrName?: ThemeId | ThemeOverrides,
  overrides?: ThemeOverrides,
): ManifoldTheme;
/** Register Theme with Manifold. */
export function registerTheme(
  id: string,
  spec: ThemeId | ThemeOverrides,
  overrides?: ThemeOverrides,
): ManifoldTheme;
/** List available Themes. */
export function listThemes(): ReadonlyArray<{
  readonly id: ThemeId;
  readonly name: string;
  readonly category: ThemeCategory;
  readonly mode: 'dark' | 'light';
  readonly description: string;
}>;
/** Update Default Theme in Manifold. */
export function setDefaultTheme(
  themeOrName: ThemeId | ThemeOverrides,
  overrides?: ThemeOverrides,
): ManifoldTheme;
/** Apply Theme to a target. */
export function applyTheme(
  element: HTMLElement | null | undefined,
  themeOrName: ThemeId | ThemeOverrides,
  overrides?: ThemeOverrides,
): ManifoldTheme;
/** Resolve Theme for a Manifold graph or package. */
export function resolveTheme(element?: HTMLElement | null): ManifoldTheme;
/** Manifold UI helper function `onThemeChange` (on theme change). */
export function onThemeChange(fn: () => void): () => void;
/** Observe element resize with requestAnimationFrame coalescing and safe cleanup. */
export function observeResize(element: Element | null | undefined, fn: () => void): () => void;
/** Write all Manifold `--mf-*` CSS custom properties for a theme onto an element. */
export function writeCssTokens(element: HTMLElement | null | undefined, theme: ManifoldTheme): void;
/** Resolve surface-context ink and control colors from nearest `[data-mf-surface]`. */
export function resolveSurfaceInk(
  element?: Element | null,
  theme?: ManifoldTheme,
): ResolvedSurfaceInk;
/** Resolve container-scoped palette accent from nearest `[data-mf-palette]` or `--mf-scope-accent`. */
export function resolveScopeAccent(
  element?: Element | null,
  theme?: ManifoldTheme,
): ResolvedScopeAccent;
/** Resolve Palette Pair for a Manifold graph or package. */
export function resolvePalettePair(
  theme: ManifoldTheme,
  key?: string | { readonly colour?: string; readonly color?: string; readonly bg?: string },
  surface?: SurfaceKind,
): PalettePair;
/** Draw a theme-aware solid rounded pill behind plot text on a 2D canvas and return its bounding rect. */
export function drawCanvasTag(
  ctx: CanvasRenderingContext2D | null | undefined,
  text: string,
  x: number,
  y: number,
  opts?: CanvasTagOptions,
): CanvasTagRect;
/** Manifold UI helper function `mixHex` (mix hex). */
export function mixHex(a: string, b: string, t: number): string;
/** Manifold UI helper function `withAlpha` (with alpha). */
export function withAlpha(hex: string, alpha: number): string;
/** Manifold UI helper function `relativeLuminance` (relative luminance). */
export function relativeLuminance(hex: string): number;
/** Manifold UI helper function `isLightColor` (is light color). */
export function isLightColor(hex: string): boolean;
/** Manifold UI helper function `contrastInk` (contrast ink). */
export function contrastInk(bgHex: string, theme?: ManifoldTheme): string;
