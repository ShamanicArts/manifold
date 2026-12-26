/**
 * Portable imperative 2D draw-command surface (`manifold-canvas-v1`) shared 1:1
 * between HTML5 Canvas2D in browsers and `egui::Painter` in native plug-ins.
 * @module
 */

import type { ManifoldTheme } from './theme.js';

/** Semantic color string resolved against the active theme, or hex (`#rgb` / `#rrggbb` / `#rrggbbaa`). */
export type CanvasColorToken =
  | 'accent'
  | 'accentAlt'
  | 'accentInk'
  | 'accentText'
  | 'wellAccent'
  | 'text'
  | 'muted'
  | 'dim'
  | 'disabled'
  | 'well'
  | 'wellControl'
  | 'wellBorder'
  | 'wellText'
  | 'wellMuted'
  | 'wellDim'
  | 'wellDisabled'
  | 'canvas'
  | 'panel'
  | 'panelAlt'
  | 'elevated'
  | 'control'
  | 'border'
  | 'borderSubtle'
  | 'borderStrong'
  | 'grid'
  | 'live'
  | 'warn'
  | 'err'
  | 'scope'
  | 'palette'
  | `palette:${string}`
  | (string & {});

/** Path segment inside a `{ op: 'path', cmds }` command. */
export type CanvasPathCmd =
  | { readonly t: 'M'; readonly x: number; readonly y: number }
  | { readonly t: 'L'; readonly x: number; readonly y: number }
  | {
      readonly t: 'Q';
      readonly cpx: number;
      readonly cpy: number;
      readonly x: number;
      readonly y: number;
    }
  | {
      readonly t: 'C';
      readonly cp1x: number;
      readonly cp1y: number;
      readonly cp2x: number;
      readonly cp2y: number;
      readonly x: number;
      readonly y: number;
    }
  | { readonly t: 'Z' };

/** One JSON-serializable `manifold-canvas-v1` draw command. */
export type CanvasCommand =
  | { readonly op: 'clear'; readonly color?: CanvasColorToken }
  | {
      readonly op: 'rect';
      readonly x: number;
      readonly y: number;
      readonly w: number;
      readonly h: number;
      readonly fill?: CanvasColorToken;
      readonly stroke?: CanvasColorToken;
      readonly strokeWidth?: number;
      readonly radius?: number;
    }
  | {
      readonly op: 'circle';
      readonly cx: number;
      readonly cy: number;
      readonly r: number;
      readonly fill?: CanvasColorToken;
      readonly stroke?: CanvasColorToken;
      readonly strokeWidth?: number;
    }
  | {
      readonly op: 'line';
      readonly x1: number;
      readonly y1: number;
      readonly x2: number;
      readonly y2: number;
      readonly stroke: CanvasColorToken;
      readonly strokeWidth?: number;
    }
  | {
      readonly op: 'polyline';
      readonly points: readonly (readonly [number, number])[];
      readonly stroke?: CanvasColorToken;
      readonly strokeWidth?: number;
      readonly fill?: CanvasColorToken;
      readonly closed?: boolean;
    }
  | {
      readonly op: 'path';
      readonly cmds: readonly CanvasPathCmd[];
      readonly fill?: CanvasColorToken;
      readonly stroke?: CanvasColorToken;
      readonly strokeWidth?: number;
    }
  | {
      readonly op: 'grid';
      readonly x: number;
      readonly y: number;
      readonly w: number;
      readonly h: number;
      readonly cols: number;
      readonly rows: number;
      readonly stroke?: CanvasColorToken;
      readonly strokeWidth?: number;
    }
  | {
      readonly op: 'text';
      readonly x: number;
      readonly y: number;
      readonly text: string;
      readonly color?: CanvasColorToken;
      readonly size?: number;
      readonly align?: 'left' | 'center' | 'right';
      readonly baseline?: 'top' | 'middle' | 'bottom' | 'alphabetic';
      readonly mono?: boolean;
    }
  | {
      readonly op: 'tag';
      readonly x: number;
      readonly y: number;
      readonly text: string;
      readonly bg?: CanvasColorToken;
      readonly color?: CanvasColorToken;
      readonly border?: CanvasColorToken;
      readonly align?: 'left' | 'center' | 'right';
    }
  | {
      readonly op: 'clip';
      readonly x: number;
      readonly y: number;
      readonly w: number;
      readonly h: number;
    }
  | { readonly op: 'unclip' };

/** Fluent subpath builder passed to `CanvasBuilder.path((p) => ...)`. */
export interface CanvasPathBuilder {
  moveTo(x: number, y: number): CanvasPathBuilder;
  lineTo(x: number, y: number): CanvasPathBuilder;
  quadTo(cpx: number, cpy: number, x: number, y: number): CanvasPathBuilder;
  cubicTo(
    cp1x: number,
    cp1y: number,
    cp2x: number,
    cp2y: number,
    x: number,
    y: number,
  ): CanvasPathBuilder;
  close(): CanvasPathBuilder;
  build(): CanvasPathCmd[];
}

/** Fluent builder producing JSON-serializable `manifold-canvas-v1` command lists. */
export interface CanvasBuilder {
  clear(color?: CanvasColorToken): CanvasBuilder;
  rect(
    x: number,
    y: number,
    w: number,
    h: number,
    opts?: {
      readonly fill?: CanvasColorToken;
      readonly stroke?: CanvasColorToken;
      readonly strokeWidth?: number;
      readonly radius?: number;
    },
  ): CanvasBuilder;
  circle(
    cx: number,
    cy: number,
    r: number,
    opts?: {
      readonly fill?: CanvasColorToken;
      readonly stroke?: CanvasColorToken;
      readonly strokeWidth?: number;
    },
  ): CanvasBuilder;
  line(
    x1: number,
    y1: number,
    x2: number,
    y2: number,
    stroke?: CanvasColorToken,
    strokeWidth?: number,
  ): CanvasBuilder;
  polyline(
    points: readonly (readonly [number, number])[],
    opts?: {
      readonly stroke?: CanvasColorToken;
      readonly strokeWidth?: number;
      readonly fill?: CanvasColorToken;
      readonly closed?: boolean;
    },
  ): CanvasBuilder;
  path(
    cmdsOrFn: readonly CanvasPathCmd[] | ((path: CanvasPathBuilder) => void),
    opts?: {
      readonly fill?: CanvasColorToken;
      readonly stroke?: CanvasColorToken;
      readonly strokeWidth?: number;
    },
  ): CanvasBuilder;
  grid(
    x: number,
    y: number,
    w: number,
    h: number,
    cols: number,
    rows: number,
    opts?: {
      readonly stroke?: CanvasColorToken;
      readonly strokeWidth?: number;
    },
  ): CanvasBuilder;
  text(
    x: number,
    y: number,
    text: string,
    opts?: {
      readonly color?: CanvasColorToken;
      readonly size?: number;
      readonly align?: 'left' | 'center' | 'right';
      readonly baseline?: 'top' | 'middle' | 'bottom' | 'alphabetic';
      readonly mono?: boolean;
    },
  ): CanvasBuilder;
  tag(
    x: number,
    y: number,
    text: string,
    opts?: {
      readonly bg?: CanvasColorToken;
      readonly color?: CanvasColorToken;
      readonly border?: CanvasColorToken;
      readonly align?: 'left' | 'center' | 'right';
    },
  ): CanvasBuilder;
  clip(x: number, y: number, w: number, h: number): CanvasBuilder;
  unclip(): CanvasBuilder;
  push(cmd: CanvasCommand): CanvasBuilder;
  reset(): CanvasBuilder;
  readonly length: number;
  build(): CanvasCommand[];
  toCommands(): CanvasCommand[];
  toJSON(): CanvasCommand[];
}

export type CanvasCommandSource =
  | readonly CanvasCommand[]
  | CanvasBuilder
  | ((info: {
      readonly width: number;
      readonly height: number;
      readonly theme: ManifoldTheme;
      readonly palette: string | null;
      readonly builder: CanvasBuilder;
    }) => readonly CanvasCommand[] | CanvasBuilder | void);

export interface RenderManifoldCanvasOptions {
  readonly width?: number;
  readonly height?: number;
  readonly theme?: ManifoldTheme;
  readonly palette?: string | null;
}

export interface CanvasPointerInfo {
  readonly x: number;
  readonly y: number;
  readonly nx: number;
  readonly ny: number;
  readonly width: number;
  readonly height: number;
  readonly event: PointerEvent;
}

export interface ManifoldCanvasSpec {
  readonly commands?: CanvasCommandSource;
  readonly width?: number;
  readonly height?: number;
  readonly label?: string;
  readonly palette?: string | null;
  readonly theme?: ManifoldTheme | null;
  readonly background?: CanvasColorToken;
  readonly border?: CanvasColorToken;
  readonly onPointerDown?: (info: CanvasPointerInfo) => void;
  readonly onPointerMove?: (info: CanvasPointerInfo) => void;
  readonly onPointerUp?: (info: CanvasPointerInfo) => void;
  readonly onHover?: (info: CanvasPointerInfo) => void;
  readonly onLeave?: (info: CanvasPointerInfo) => void;
  readonly onMount?: (handle: ManifoldCanvasHandle) => void;
}

export interface ManifoldCanvasHandle {
  readonly element: HTMLElement;
  readonly canvas: HTMLCanvasElement;
  setCommands(commands: CanvasCommandSource): void;
  setPalette(palette: string | null | undefined): void;
  setTheme(theme: ManifoldTheme | null | undefined): void;
  getCommands(): CanvasCommand[];
  redraw(): void;
  paint(): void;
  destroy(): void;
}

/** Resolve a semantic theme color token or hex string for `ManifoldCanvas`. */
export function resolveCanvasColor(
  token: string | null | undefined,
  theme?: ManifoldTheme | null,
  palette?: string | null,
): string | null;

/** Create a fluent `manifold-canvas-v1` command builder. */
export function createCanvasBuilder(): CanvasBuilder;

/** Render a `manifold-canvas-v1` command list onto an HTML5 Canvas2D context. */
export function renderManifoldCanvas(
  ctx: CanvasRenderingContext2D,
  commands: CanvasCommandSource,
  options?: RenderManifoldCanvasOptions,
): void;

/** Mount a reactive HTML5 Canvas2D `ManifoldCanvas` surface inside `element`. */
export function mountManifoldCanvas(
  element: HTMLElement,
  spec?: ManifoldCanvasSpec,
): ManifoldCanvasHandle;
