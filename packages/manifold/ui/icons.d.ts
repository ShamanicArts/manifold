/**
 * Inline crisp SVG icon primitives used across Manifold House UI controls.
 * @module
 */

/** Type definition for Manifold UI icon name. */
export type IconName =
  | 'play'
  | 'pause'
  | 'stop'
  | 'record'
  | 'loop'
  | 'metronome'
  | 'dice'
  | 'lock'
  | 'unlock'
  | 'snowflake'
  | 'sun'
  | 'moon'
  | 'sliders'
  | 'scissors'
  | 'headphones'
  | 'undo'
  | 'redo'
  | 'chevron-down'
  | 'chevron-up'
  | 'chevron-left'
  | 'chevron-right'
  | 'close'
  | 'settings'
  | 'power'
  | 'eye'
  | 'eye-off'
  | 'layers'
  | 'volume'
  | 'mute'
  | 'midi'
  | 'folder'
  | 'download'
  | 'upload'
  | 'plus'
  | 'minus'
  | 'grip'
  | 'maximize'
  | 'minimize'
  | 'collapse'
  | 'expand'
  | 'search'
  | 'waveform'
  | 'keyboard'
  | 'speaker'
  | 'check'
  | 'warning'
  | 'spark'
  | 'shuffle'
  | 'trash'
  | 'copy'
  | 'pin'
  | 'external';

/** Configuration options for Icon. */
export interface IconOptions {
  size?: number;
  strokeWidth?: number;
  className?: string;
  title?: string;
  ariaHidden?: boolean;
}

/** Constant `ICON_PATHS` defining icon paths for Manifold. */
export declare const ICON_PATHS: Readonly<Record<IconName, readonly string[]>>;
/** List available Icons. */
export declare function listIcons(): IconName[];
/** Manifold UI helper function `iconSvg` (icon svg). */
export declare function iconSvg(name: IconName | string, options?: IconOptions): string;
/** Create a new Icon instance. */
export declare function createIcon(name: IconName | string, options?: IconOptions): SVGSVGElement;
/** Manifold UI helper function `drawIcon` (draw icon). */
export declare function drawIcon(
  ctx: CanvasRenderingContext2D,
  name: IconName | string,
  x: number,
  y: number,
  size: number,
  color: string,
  strokeWidth?: number,
): boolean;
