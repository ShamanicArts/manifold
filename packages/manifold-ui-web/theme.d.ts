export type ThemeId =
  | 'manifold-slate'
  | 'studio-charcoal'
  | 'eurorack'
  | 'daylight-lab'
  | 'phosphor'
  | (string & {});

export interface PalettePair {
  readonly colour: string;
  readonly bg: string;
}

export interface ThemeSurfaces {
  readonly canvas: string;
  readonly panel: string;
  readonly panelAlt: string;
  readonly well: string;
  readonly control: string;
  readonly controlHover: string;
  readonly controlActive: string;
  readonly border: string;
  readonly borderStrong: string;
  readonly grid: string;
}

export interface ThemeInk {
  readonly text: string;
  readonly muted: string;
  readonly dim: string;
  readonly accentInk: string;
}

export interface ThemeRadii {
  readonly card: number;
  readonly control: number;
  readonly well: number;
}

export interface ThemeSpacing {
  readonly gutter: number;
  readonly cardPad: number;
  readonly controlGap: number;
  readonly controlHeight: number;
}

export interface ThemeRenderers {
  readonly slider?: (ctx: CanvasRenderingContext2D, state: Record<string, unknown>) => void;
  readonly knob?: (ctx: CanvasRenderingContext2D, state: Record<string, unknown>) => void;
  readonly toggle?: (ctx: CanvasRenderingContext2D, state: Record<string, unknown>) => void;
  readonly button?: (ctx: CanvasRenderingContext2D, state: Record<string, unknown>) => void;
  readonly panelChrome?: (ctx: CanvasRenderingContext2D, width: number, height: number) => void;
}

export interface ManifoldTheme {
  readonly id: ThemeId;
  readonly name: string;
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

export type ThemeOverrides = {
  [K in keyof ManifoldTheme]?: ManifoldTheme[K] extends object
    ? Partial<ManifoldTheme[K]>
    : ManifoldTheme[K];
};

export const THEME_PRESETS: Readonly<{
  'manifold-slate': ManifoldTheme;
  'studio-charcoal': ManifoldTheme;
  eurorack: ManifoldTheme;
  'daylight-lab': ManifoldTheme;
  phosphor: ManifoldTheme;
}>;

export function createTheme(
  baseOrName?: ThemeId | ThemeOverrides,
  overrides?: ThemeOverrides,
): ManifoldTheme;
export function listThemes(): ReadonlyArray<{
  readonly id: ThemeId;
  readonly name: string;
  readonly mode: 'dark' | 'light';
  readonly description: string;
}>;
export function setDefaultTheme(
  themeOrName: ThemeId | ThemeOverrides,
  overrides?: ThemeOverrides,
): ManifoldTheme;
export function applyTheme(
  element: HTMLElement | null | undefined,
  themeOrName: ThemeId | ThemeOverrides,
  overrides?: ThemeOverrides,
): ManifoldTheme;
export function resolveTheme(element?: HTMLElement | null): ManifoldTheme;
export function onThemeChange(fn: () => void): () => void;
export function resolvePalettePair(
  theme: ManifoldTheme,
  key?: string | { readonly colour?: string; readonly color?: string; readonly bg?: string },
): PalettePair;
export function mixHex(a: string, b: string, t: number): string;
export function withAlpha(hex: string, alpha: number): string;
